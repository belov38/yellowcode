use crate::ir::{uniform_union_autoorder, union_autoorder_col_orderable};
use crate::schema::{FieldRole, QuerySchema, StdRole};
use crate::sema::CompiledStmt;
use crate::tir::{ControlPoint, From, Item, Query, Select, Source, StmtKind, TExpr, TKind};
use crate::types::QType;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StmtStats {
    pub nodes: u64,
    pub drcr_dependencies: u64,
    pub drcr_wildcard_targets: u64,
    pub drcr_wildcard_fields: u64,
    pub drcr_nested_nodes: u64,
    pub accounting_sources: u64,
    pub accounting_slots: u64,
    pub accounting_dependencies: u64,
    pub accounting_wildcard_targets: u64,
    pub accounting_wildcard_fields: u64,
    pub accounting_nested_nodes: u64,
    pub columns: u64,
    pub fanout_sum: u64,
    pub joins: u64,
    pub subqueries: u64,
    pub sources: u64,
    pub type_refs: u64,
    pub criterion_members: u64,
    pub key_nodes: u64,
    pub key_type_refs: u64,
    pub key_targets: u64,
    pub key_queries: u64,
}

const CRITERION_USE: usize = 4;

fn more(count: &mut u64, weight: u64, n: usize) {
    *count = count.saturating_add(weight.saturating_mul(n as u64));
}

fn atoms(ty: &QType) -> usize {
    ty.refs.len() + ty.others.len()
}

fn copies(refs: usize) -> u64 {
    refs as u64 * 6 + 3
}

struct Todo<'a> {
    stack: Vec<(Node<'a>, u64)>,
    weight: u64,
}

impl<'a> Todo<'a> {
    fn push(&mut self, node: Node<'a>) {
        self.stack.push((node, self.weight));
    }

    fn extend(&mut self, nodes: impl IntoIterator<Item = Node<'a>>) {
        let weight = self.weight;
        self.stack.extend(nodes.into_iter().map(|n| (n, weight)));
    }

    fn pop(&mut self) -> Option<Node<'a>> {
        let (node, weight) = self.stack.pop()?;
        self.weight = weight;
        Some(node)
    }
}

impl StmtStats {
    fn automatic_branches(&mut self, weight: u64, refs: usize) {
        more(&mut self.key_nodes, weight, refs * 11);
        more(&mut self.key_targets, weight, refs * 3);
    }

    fn automatic_column(&mut self, weight: u64, ty: &QType) {
        if !ty.refs.is_empty() {
            self.automatic_branches(weight, ty.refs.len());
            let weight = weight.saturating_mul(copies(ty.refs.len()));
            more(&mut self.key_nodes, weight, 1);
            more(&mut self.key_type_refs, weight, atoms(ty));
        }
    }

    fn automatic_expr<'a>(&mut self, e: &'a TExpr, todo: &mut Todo<'a>) {
        if !e.ty.refs.is_empty() {
            self.automatic_branches(todo.weight, e.ty.refs.len());
            let weight = todo.weight.saturating_mul(copies(e.ty.refs.len()));
            todo.stack.push((Node::Expr(e), weight));
        }
    }

    fn automatic_order<'a>(&mut self, q: &'a Query, schema: &QuerySchema, todo: &mut Todo<'a>) {
        if q.parts.len() > 1 {
            return self.automatic_union(q, schema, todo);
        }
        for key in &q.order {
            self.automatic_expr(&key.expr, todo);
        }
        let Some(part) = q.parts.first().filter(|_| q.order.is_empty()) else {
            return;
        };
        for e in part.group.iter().flatten().flatten() {
            self.automatic_expr(e, todo);
        }
        if part.group.is_none()
            && let Some(From::Table { id, .. }) = part.sources.first().map(|s| &s.from)
        {
            for field in &schema.table(*id).fields {
                if matches!(
                    field.role,
                    FieldRole::Dimension | FieldRole::Std(StdRole::Ref | StdRole::Recorder)
                ) {
                    self.automatic_column(todo.weight, &field.ty);
                }
            }
        }
    }

    fn automatic_union<'a>(&mut self, q: &'a Query, schema: &QuerySchema, todo: &mut Todo<'a>) {
        if uniform_union_autoorder(q, schema).is_some() {
            for item in q.parts.iter().filter_map(|part| part.items.first()) {
                self.automatic_expr(&item.expr, todo);
            }
            return;
        }
        let column = |col: usize| {
            let mut items = q.parts.iter().filter_map(|part| part.items.get(col));
            let first = items.next()?;
            let ty = items.fold(first.expr.ty.clone(), |ty, item| ty.merge(&item.expr.ty));
            first.nested.is_none().then_some(ty)
        };
        for col in q.order.iter().filter_map(|key| key.col) {
            if let Some(ty) = column(col) {
                self.automatic_column(todo.weight, &ty);
            }
        }
        if q.order.is_empty() {
            for col in 0..q.parts.first().map_or(0, |part| part.items.len()) {
                if let Some(ty) = column(col).filter(union_autoorder_col_orderable) {
                    self.automatic_column(todo.weight, &ty);
                }
            }
        }
    }
}

fn columns(cols: &[crate::ColumnInfo]) -> u64 {
    cols.iter()
        .map(|c| 1 + c.nested.as_ref().map_or(0, |n| columns(n)))
        .sum()
}

fn column_refs(cols: &[crate::ColumnInfo]) -> u64 {
    cols.iter()
        .map(|c| {
            (c.ty.refs.len() + c.ty.others.len()) as u64
                + c.nested.as_ref().map_or(0, |n| column_refs(n))
        })
        .sum()
}

enum Node<'a> {
    Query(&'a Query),
    Select(&'a Select),
    Item(&'a Item),
    Source(&'a Source),
    Expr(&'a TExpr),
    Dependency(&'a crate::tir::DrCrArgDependency, bool),
}

pub fn stats(c: &CompiledStmt, schema: &QuerySchema) -> StmtStats {
    walk(c, Some(schema), &mut |_| {})
}

pub(crate) fn visit_table_sources(c: &CompiledStmt, f: &mut dyn FnMut(&From)) {
    walk(c, None, f);
}

fn walk(
    c: &CompiledStmt,
    schema: Option<&QuerySchema>,
    source: &mut dyn FnMut(&From),
) -> StmtStats {
    let s = StmtStats {
        columns: columns(&c.columns),
        type_refs: column_refs(&c.columns),
        ..StmtStats::default()
    };
    let StmtKind::Query(q) = &c.typed.kind else {
        return s;
    };
    walk_nodes(s, vec![Node::Query(q)], schema, source)
}

pub(crate) fn predicate_stats(p: &crate::access::PredicateForm, schema: &QuerySchema) -> StmtStats {
    let node = match p {
        crate::access::PredicateForm::Short(e) => Node::Expr(e),
        crate::access::PredicateForm::Full { query, .. } => Node::Select(query),
    };
    walk_nodes(StmtStats::default(), vec![node], Some(schema), &mut |_| {})
}

fn walk_nodes(
    mut s: StmtStats,
    nodes: Vec<Node<'_>>,
    schema: Option<&QuerySchema>,
    source: &mut dyn FnMut(&From),
) -> StmtStats {
    let mut todo = Todo {
        stack: nodes.into_iter().map(|n| (n, 1)).collect(),
        weight: 1,
    };
    while let Some(node) = todo.pop() {
        let weight = todo.weight;
        let key = weight > 1;
        match node {
            Node::Query(q) => {
                if let Some(schema) = schema.filter(|_| q.autoorder) {
                    s.automatic_order(q, schema, &mut todo);
                }
                todo.extend(q.parts.iter().map(Node::Select));
                todo.extend(q.order.iter().map(|k| Node::Expr(&k.expr)));
                if let Some(t) = &q.totals {
                    todo.extend(t.items.iter().map(|(e, _)| Node::Expr(e)));
                    for p in &t.points {
                        if let ControlPoint::Field(f) = p {
                            todo.push(Node::Expr(&f.expr));
                            if let Some(p) = &f.periods {
                                todo.extend(p.begin.iter().map(Node::Expr));
                                todo.extend(p.end.iter().map(Node::Expr));
                            }
                        }
                    }
                }
            }
            Node::Select(sel) => {
                todo.extend(sel.items.iter().map(Node::Item));
                todo.extend(sel.sources.iter().map(Node::Source));
                todo.extend(sel.where_.iter().map(Node::Expr));
                todo.extend(sel.having.iter().map(Node::Expr));
                if let Some(g) = &sel.group {
                    todo.extend(g.iter().flatten().map(Node::Expr));
                }
            }
            Node::Item(it) => {
                todo.push(Node::Expr(&it.expr));
                if let Some(n) = &it.nested {
                    todo.extend(n.iter().map(Node::Item));
                }
            }
            Node::Source(src) => {
                let joins = if key {
                    &mut s.key_queries
                } else {
                    &mut s.joins
                };
                more(joins, weight, src.joins.len());
                for j in &src.joins {
                    todo.push(Node::Source(&j.right));
                    todo.push(Node::Expr(&j.on));
                }
                match &src.from {
                    From::Table {
                        id,
                        args,
                        drcr,
                        accounting_dependencies,
                        ..
                    } => {
                        if key {
                            more(&mut s.key_queries, weight, 1);
                        } else {
                            source(&src.from);
                            s.sources += 1;
                        }
                        if let Some(criterion) = schema
                            .and_then(|schema| schema.meta(*id))
                            .and_then(|meta| meta.criterion.as_ref())
                        {
                            more(
                                &mut s.criterion_members,
                                weight,
                                criterion.members.len() + CRITERION_USE,
                            );
                        }
                        todo.extend(args.iter().flatten().map(Node::Expr));
                        if let Some(drcr) = drcr {
                            todo.extend(
                                drcr.dependencies.iter().map(|d| Node::Dependency(d, false)),
                            );
                        }
                        if let Some(capture) = accounting_dependencies {
                            more(&mut s.accounting_sources, weight, 1);
                            more(&mut s.accounting_slots, weight, capture.supplied.len());
                            todo.extend(
                                capture
                                    .dependencies
                                    .iter()
                                    .map(|d| Node::Dependency(d, true)),
                            );
                        }
                    }
                    From::Temp(_) | From::Param { .. } => {
                        let sources = if key {
                            &mut s.key_queries
                        } else {
                            &mut s.sources
                        };
                        more(sources, weight, 1);
                    }
                    From::Subquery(q) => {
                        more(
                            if key {
                                &mut s.key_queries
                            } else {
                                &mut s.subqueries
                            },
                            weight,
                            1,
                        );
                        todo.push(Node::Query(q));
                    }
                }
            }
            Node::Dependency(d, ordinary) => {
                use crate::tir::DrCrArgRead;
                if ordinary {
                    more(&mut s.accounting_dependencies, weight, 1);
                } else {
                    more(&mut s.drcr_dependencies, weight, 1);
                }
                match &d.read {
                    DrCrArgRead::Expression(e) => todo.push(Node::Expr(e)),
                    DrCrArgRead::Wildcard(w) => {
                        todo.push(Node::Expr(&w.base));
                        if ordinary {
                            more(&mut s.accounting_wildcard_targets, weight, w.targets.len());
                        } else {
                            more(&mut s.drcr_wildcard_targets, weight, w.targets.len());
                        }
                        for target in &w.targets {
                            if ordinary {
                                more(
                                    &mut s.accounting_wildcard_fields,
                                    weight,
                                    target.fields.len(),
                                );
                            } else {
                                more(&mut s.drcr_wildcard_fields, weight, target.fields.len());
                            }
                            more(
                                if key { &mut s.key_nodes } else { &mut s.nodes },
                                weight,
                                target.path.len(),
                            );
                            more(
                                if key {
                                    &mut s.key_targets
                                } else {
                                    &mut s.fanout_sum
                                },
                                weight,
                                target.path.iter().map(|d| d.targets.len()).sum(),
                            );
                        }
                    }
                    DrCrArgRead::Nested(n) => {
                        if ordinary {
                            more(&mut s.accounting_nested_nodes, weight, 1);
                        } else {
                            more(&mut s.drcr_nested_nodes, weight, 1);
                        }
                        todo.push(Node::Expr(&n.base));
                        todo.extend(n.dependencies.iter().map(|d| Node::Dependency(d, ordinary)));
                    }
                }
            }
            Node::Expr(e) => {
                let (nodes, type_refs) = if key {
                    (&mut s.key_nodes, &mut s.key_type_refs)
                } else {
                    (&mut s.nodes, &mut s.type_refs)
                };
                more(nodes, weight, 1);
                more(type_refs, weight, atoms(&e.ty));
                match &e.kind {
                    TKind::Const(_) | TKind::Value(_) | TKind::Param(_) | TKind::Unit(_) => {}
                    TKind::Field { derefs, .. } => {
                        more(
                            if key {
                                &mut s.key_targets
                            } else {
                                &mut s.fanout_sum
                            },
                            weight,
                            derefs.iter().map(|d| d.targets.len()).sum(),
                        );
                    }
                    TKind::Neg(x) | TKind::Not(x) => todo.push(Node::Expr(x)),
                    TKind::Arith { first, steps } => {
                        todo.push(Node::Expr(first));
                        todo.extend(steps.iter().map(|st| Node::Expr(&st.rhs)));
                    }
                    TKind::And(xs) | TKind::Or(xs) => todo.extend(xs.iter().map(Node::Expr)),
                    TKind::Compare(_, a, b) => {
                        todo.push(Node::Expr(a));
                        todo.push(Node::Expr(b));
                    }
                    TKind::InList { l, rhs, .. } => {
                        todo.extend(l.iter().chain(rhs).map(Node::Expr));
                    }
                    TKind::InQuery { l, q, .. } => {
                        more(
                            if key {
                                &mut s.key_queries
                            } else {
                                &mut s.subqueries
                            },
                            weight,
                            1,
                        );
                        todo.extend(l.iter().map(Node::Expr));
                        todo.push(Node::Query(q));
                    }
                    TKind::Between { l, lo, hi, .. } => {
                        todo.push(Node::Expr(l));
                        todo.push(Node::Expr(lo));
                        todo.push(Node::Expr(hi));
                    }
                    TKind::IsNull { l, .. } | TKind::Refs { l, .. } => todo.push(Node::Expr(l)),
                    TKind::Like { l, pattern, .. } => {
                        todo.push(Node::Expr(l));
                        todo.push(Node::Expr(pattern));
                    }
                    TKind::Case {
                        operand,
                        whens,
                        else_,
                    } => {
                        todo.extend(operand.iter().map(|x| Node::Expr(x)));
                        for (w, t) in whens {
                            todo.push(Node::Expr(w));
                            todo.push(Node::Expr(t));
                        }
                        todo.extend(else_.iter().map(|x| Node::Expr(x)));
                    }
                    TKind::Cast { e, derefs, .. } => {
                        more(
                            if key {
                                &mut s.key_targets
                            } else {
                                &mut s.fanout_sum
                            },
                            weight,
                            derefs.iter().map(|d| d.targets.len()).sum(),
                        );
                        todo.push(Node::Expr(e));
                    }
                    TKind::Func { args, .. } => todo.extend(args.iter().map(Node::Expr)),
                    TKind::Agg { arg, .. } => todo.extend(arg.iter().map(|x| Node::Expr(x))),
                }
            }
        }
    }
    s
}
