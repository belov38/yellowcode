use query_builder::available::{AvailableField, AvailableTable};
use query_builder::{Ctx, Opened, Schema, SelectQuery, Stmt, open};
use query_ir::temp::{TempColumn, TempSchema, TempSchemas};
use query_ir::{QuerySchema, TempOut};
use query_syntax::ast::{Expr, ExprKind, IntoKind, ItemKind, SelectItem};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Default)]
pub(super) struct Tables(HashMap<String, Arc<TempSchema>>);

impl TempSchemas for Tables {
    fn get(&self, name: &str) -> Option<Arc<TempSchema>> {
        self.0.get(&bsl_prim::fold_name(name)).cloned()
    }
}

impl Tables {
    fn put(&mut self, t: &Arc<TempSchema>) {
        self.0.insert(bsl_prim::fold_name(&t.name), t.clone());
    }

    fn without<'n>(&self, names: impl IntoIterator<Item = &'n str>) -> Tables {
        let mut rest = self.clone();
        for name in names {
            rest.0.remove(&bsl_prim::fold_name(name));
        }
        rest
    }

    pub(super) fn learn(&mut self, made: &[Arc<TempSchema>]) {
        made.iter().for_each(|t| self.put(t));
    }
}

fn makes(st: &Stmt) -> Option<&str> {
    match st {
        Stmt::Select(q) => q
            .into
            .as_ref()
            .filter(|p| p.kind == IntoKind::Put)
            .map(|p| &*p.table),
        Stmt::Drop(_) => None,
    }
}

fn add(made: &mut Vec<Arc<TempSchema>>, t: Arc<TempSchema>) {
    drop_table(made, &t.name);
    made.push(t);
}

fn drop_table(made: &mut Vec<Arc<TempSchema>>, name: &str) {
    let key = bsl_prim::fold_name(name);
    made.retain(|t| bsl_prim::fold_name(&t.name) != key);
}

pub(super) fn of_text(o: &Opened) -> Vec<Arc<TempSchema>> {
    o.compiled
        .iter()
        .filter_map(|c| match &c.temp_out {
            Some(TempOut::Put(t)) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

pub(super) fn made(batch: &Schema, schema: &QuerySchema, known: &Tables) -> Vec<Arc<TempSchema>> {
    let mut out = Vec::new();
    let others = known.without(batch.batch.iter().filter_map(makes));
    let ctx = Ctx {
        schema,
        temp: &others,
    };
    if let Ok(o) = open(&batch.to_text(), batch.mode, &ctx) {
        for c in &o.compiled {
            if let Some(d) = &c.drop {
                drop_table(&mut out, d);
            }
            if let Some(TempOut::Put(t)) = &c.temp_out {
                add(&mut out, t.clone());
            }
        }
        return out;
    }
    for (i, st) in batch.batch.iter().enumerate() {
        let q = match st {
            Stmt::Drop(name) => {
                drop_table(&mut out, name);
                continue;
            }
            Stmt::Select(q) => q,
        };
        let Some(into) = q.into.as_ref().filter(|p| p.kind == IntoKind::Put) else {
            continue;
        };
        let mut temp = known.clone();
        temp.learn(&out);
        let temp = temp.without(makes(st));
        let mut one = batch.deep_clone();
        one.batch.truncate(i + 1);
        one.batch.drain(..i);
        let ctx = Ctx {
            schema,
            temp: &temp,
        };
        let opened = open(&one.to_text(), one.mode, &ctx).ok().and_then(|o| {
            o.compiled.first().and_then(|c| match &c.temp_out {
                Some(TempOut::Put(t)) => Some(t.clone()),
                _ => None,
            })
        });
        add(
            &mut out,
            opened.unwrap_or_else(|| {
                Arc::new(TempSchema {
                    name: into.table.clone(),
                    columns: names(q)
                        .into_iter()
                        .map(|name| TempColumn {
                            name,
                            ty: None,
                            unknown: true,
                            stored: None,
                            balance: Default::default(),
                        })
                        .collect(),
                    open: false,
                })
            }),
        );
    }
    out
}

fn names(q: &SelectQuery) -> Vec<String> {
    let Some(first) = q.operators.first() else {
        return Vec::new();
    };
    let mut nameless = 0;
    let mut own = |item: &SelectItem| {
        if let Some(a) = &item.alias {
            return a.name.text.to_string();
        }
        if let ItemKind::Expr(Expr {
            kind: ExprKind::Path(p),
            ..
        }) = &item.kind
            && let Some(last) = p.parts.last()
        {
            return last.text.to_string();
        }
        nameless += 1;
        format!("Поле{nameless}")
    };
    first
        .fields
        .iter()
        .enumerate()
        .map(|(k, item)| {
            q.names
                .get(k)
                .cloned()
                .flatten()
                .unwrap_or_else(|| own(item))
        })
        .collect()
}

pub(super) fn available(made: &[Arc<TempSchema>]) -> Vec<AvailableTable> {
    made.iter()
        .map(|t| AvailableTable {
            name: t.name.clone(),
            id: None,
            params: Vec::new(),
            fields: t
                .columns
                .iter()
                .map(|c| AvailableField {
                    name: c.name.clone(),
                    ty: c.ty.clone(),
                    dimension: false,
                    resource: false,
                    nested: None,
                })
                .collect(),
            children: Vec::new(),
        })
        .collect()
}
