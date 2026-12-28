use bsl_prim::fold_name;
use query_ir::tir::{Col, Deref, From, Item, Query, Select, Source, TExpr, TKind};
use query_ir::{QFieldId, QTableId};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SourceField {
    pub table: QTableId,
    pub field: QFieldId,
    pub derefs: Vec<Vec<(QTableId, QFieldId)>>,
}

#[derive(Default)]
pub struct Lineage {
    temps: HashMap<String, Vec<Vec<SourceField>>>,
    of_steps: bool,
}

impl Lineage {
    pub fn of_steps() -> Lineage {
        Lineage {
            of_steps: true,
            ..Lineage::default()
        }
    }

    fn stepped(
        &self,
        inner: Vec<SourceField>,
        steps: &[Vec<(QTableId, QFieldId)>],
    ) -> Vec<SourceField> {
        if inner.is_empty()
            && self.of_steps
            && let Some((first, rest)) = steps.split_first()
        {
            return (first.iter())
                .map(|(table, field)| SourceField {
                    table: *table,
                    field: *field,
                    derefs: rest.to_vec(),
                })
                .collect();
        }
        inner.iter().map(|s| with_steps(s, steps)).collect()
    }

    pub fn put(&mut self, name: &str, q: &Query) {
        let cols = self.query(q);
        self.temps.insert(fold_name(name), cols);
    }

    pub fn add(&mut self, name: &str, q: &Query) {
        let more = self.query(q);
        let cols = self.temps.entry(fold_name(name)).or_default();
        for (k, fields) in more.into_iter().enumerate() {
            match cols.get_mut(k) {
                Some(c) => c.extend(fields),
                None => cols.push(fields),
            }
        }
    }

    pub fn query(&self, q: &Query) -> Vec<Vec<SourceField>> {
        let mut out: Vec<Vec<SourceField>> = Vec::new();
        for part in &q.parts {
            for (i, it) in part.items.iter().enumerate() {
                let mut v = Vec::new();
                self.item(part, it, &mut v);
                match out.get_mut(i) {
                    Some(o) => {
                        for s in v {
                            if !o.contains(&s) {
                                o.push(s);
                            }
                        }
                    }
                    None => out.push(v),
                }
            }
        }
        out
    }

    pub fn last_part(&self, q: &Query) -> Vec<Vec<SourceField>> {
        let Some(part) = q.parts.last() else {
            return Vec::new();
        };
        (part.items.iter())
            .map(|it| {
                let mut v = Vec::new();
                self.item(part, it, &mut v);
                v
            })
            .collect()
    }

    fn item(&self, sel: &Select, it: &Item, out: &mut Vec<SourceField>) {
        self.expr(sel, &it.expr, out);
    }

    fn source_at(sel: &Select, n: u16) -> Option<&Source> {
        fn walk<'a>(s: &'a Source, n: &mut u16, want: u16) -> Option<&'a Source> {
            if *n == want {
                return Some(s);
            }
            *n += 1;
            for j in &s.joins {
                if let Some(r) = walk(&j.right, n, want) {
                    return Some(r);
                }
            }
            None
        }
        let mut k = 0u16;
        for s in &sel.sources {
            if let Some(r) = walk(s, &mut k, n) {
                return Some(r);
            }
        }
        None
    }

    fn expr(&self, sel: &Select, e: &TExpr, out: &mut Vec<SourceField>) {
        let push = |s: SourceField, out: &mut Vec<SourceField>| {
            if !out.contains(&s) {
                out.push(s);
            }
        };
        match &e.kind {
            TKind::Const(_) | TKind::Value(_) | TKind::Param(_) | TKind::Unit(_) => {}
            TKind::Field {
                level,
                source,
                col,
                derefs,
            } => {
                if *level != 0 {
                    return;
                }
                let Some(src) = Self::source_at(sel, *source) else {
                    return;
                };
                let steps = steps(derefs);
                match (&src.from, col) {
                    (From::Table { id, .. }, Col::Field(f)) => push(
                        SourceField {
                            table: *id,
                            field: *f,
                            derefs: steps,
                        },
                        out,
                    ),
                    (From::Table { id, breakdown, .. }, Col::Column(i)) => {
                        if let Some(f) = breakdown.get(*i as usize) {
                            push(
                                SourceField {
                                    table: *id,
                                    field: *f,
                                    derefs: steps,
                                },
                                out,
                            );
                        }
                    }
                    (From::Temp(t), Col::Column(i)) => {
                        if let Some(c) = self
                            .temps
                            .get(&fold_name(&t.name))
                            .and_then(|c| c.get(*i as usize))
                        {
                            for s in self.stepped(c.clone(), &steps) {
                                push(s, out);
                            }
                        }
                    }
                    (From::Subquery(q), Col::Column(i)) => {
                        if let Some(c) = self.query(q).get(*i as usize) {
                            for s in self.stepped(c.clone(), &steps) {
                                push(s, out);
                            }
                        }
                    }
                    _ => {
                        for s in self.stepped(Vec::new(), &steps) {
                            push(s, out);
                        }
                    }
                }
            }
            TKind::Neg(x) | TKind::Not(x) => self.expr(sel, x, out),
            TKind::Arith { first, steps } => {
                self.expr(sel, first, out);
                for s in steps {
                    self.expr(sel, &s.rhs, out);
                }
            }
            TKind::And(v) | TKind::Or(v) => v.iter().for_each(|x| self.expr(sel, x, out)),
            TKind::Compare(..)
            | TKind::InList { .. }
            | TKind::InQuery { .. }
            | TKind::Between { .. }
            | TKind::IsNull { .. }
            | TKind::Refs { .. }
            | TKind::Like { .. } => {}
            TKind::Case { whens, else_, .. } => {
                for (_, then) in whens {
                    self.expr(sel, then, out);
                }
                if let Some(x) = else_ {
                    self.expr(sel, x, out);
                }
            }
            TKind::Cast { e, derefs, .. } => {
                let mut inner = Vec::new();
                self.expr(sel, e, &mut inner);
                let steps = steps(derefs);
                for s in self.stepped(inner, &steps) {
                    push(s, out);
                }
            }
            TKind::Func { args, .. } => args.iter().for_each(|x| self.expr(sel, x, out)),
            TKind::Agg { arg, .. } => {
                if let Some(x) = arg {
                    self.expr(sel, x, out);
                }
            }
        }
    }
}

fn steps(derefs: &[Deref]) -> Vec<Vec<(QTableId, QFieldId)>> {
    derefs.iter().map(|d| d.targets.clone()).collect()
}

fn with_steps(s: &SourceField, more: &[Vec<(QTableId, QFieldId)>]) -> SourceField {
    let mut s = s.clone();
    s.derefs.extend(more.iter().cloned());
    s
}
