use query_builder::available::{AvailableField, AvailableTable};
use query_builder::{Ctx, Opened, Schema, SelectQuery, Source, Stmt, Table, open};
use query_ir::temp::{TempColumn, TempSchema, TempSchemas};
use query_ir::{QuerySchema, TempOut};
use query_syntax::Span;
use query_syntax::ast::{Alias, Expr, ExprKind, Ident, IntoKind, ItemKind, SelectItem};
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

struct Reader<'m> {
    table: &'m mut Table,
    alias: &'m mut Option<Alias>,
}

fn readers<'m>(st: &'m mut Stmt, key: &str) -> Vec<Reader<'m>> {
    let mut out = Vec::new();
    let Stmt::Select(q) = st else {
        return out;
    };
    let mut stack: Vec<&mut Source> = sources(q).collect();
    while let Some(s) = stack.pop() {
        let reads = s.table.is_temp()
            && matches!(&s.table, Table::Named { path, .. }
                if path.parts.iter().any(|p| bsl_prim::fold_name(&p.text) == key));
        let Source {
            table,
            alias,
            joins,
        } = s;
        stack.extend(joins.iter_mut().map(|j| &mut j.right));
        if reads {
            out.push(Reader { table, alias });
        } else if let Table::Subquery(q) = table {
            stack.extend(sources(q));
        }
    }
    out
}

fn sources(q: &mut SelectQuery) -> impl Iterator<Item = &mut Source> {
    q.operators.iter_mut().flat_map(|o| &mut o.sources)
}

fn ambiguous(batch: &mut Schema, stmt: usize, key: &str) -> bool {
    let named = |t: &str| bsl_prim::fold_name(t) == key;
    let mut from = None;
    for (i, st) in batch.batch.iter().enumerate() {
        if i == stmt || !makes(st).is_some_and(named) {
            continue;
        }
        let (first, last) = (i.min(stmt), i.max(stmt));
        let dropped = (batch.batch.iter().take(last).skip(first))
            .any(|st| matches!(st, Stmt::Drop(t) if named(t)));
        if !dropped {
            from = Some(from.map_or(last, |f: usize| f.min(last)));
        }
    }
    from.is_some_and(|from| {
        (batch.batch.iter_mut().skip(from + 1)).any(|st| !readers(st, key).is_empty())
    })
}

#[must_use]
pub(super) fn rename(batch: &mut Schema, stmt: usize, to: Option<&str>) -> bool {
    let old = batch.batch.get(stmt).and_then(makes);
    let Some(key) = old.map(bsl_prim::fold_name) else {
        return true;
    };
    if ambiguous(batch, stmt, &key) {
        return false;
    }
    let Some(to) = to else {
        return true;
    };
    let span = Span { start: 0, end: 0 };
    for st in batch.batch.iter_mut().skip(stmt + 1) {
        let last = makes(st).is_some_and(|t| bsl_prim::fold_name(t) == key);
        for r in readers(st, &key) {
            let Table::Named { path, .. } = r.table else {
                continue;
            };
            for p in &mut path.parts {
                let was = std::mem::replace(&mut p.text, to.into());
                r.alias.get_or_insert(Alias {
                    name: Ident { text: was, span },
                    as_kw: Some(span),
                });
            }
        }
        if last {
            break;
        }
    }
    true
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
                            role: None,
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
