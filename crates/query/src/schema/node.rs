use super::expr::{FieldPlace, QueryExpression, arg_text, has_aggregate};
use super::{AliasCell, QuerySchemaSource, State};
use crate::query_obj::member;
use bsl_prim::{Str, fold_name};
use bsl_stdlib::bind::{arg_bool, arg_i64, arg_str, arg_value, msg, type_mismatch};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use query_builder::model::{SelectQuery, Source, Stmt, Table};
use query_builder::ops::{Direction, JoinType, Op, QueryRef};
use query_builder::view::{self, View};
use query_syntax::ast;
use std::any::Any;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

pub(crate) struct Types {
    pub schema: Option<TypeIdx>,
    pub batch: Option<TypeIdx>,
    pub select: Option<TypeIdx>,
    pub drop: Option<TypeIdx>,
    pub operators: Option<TypeIdx>,
    pub operator: Option<TypeIdx>,
    pub sources: Option<TypeIdx>,
    pub source: Option<TypeIdx>,
    pub table: Option<TypeIdx>,
    pub nested: Option<TypeIdx>,
    pub temp: Option<TypeIdx>,
    pub joins: Option<TypeIdx>,
    pub join: Option<TypeIdx>,
    pub expressions: Option<TypeIdx>,
    pub expression: Option<TypeIdx>,
    pub columns: Option<TypeIdx>,
    pub column: Option<TypeIdx>,
    pub order: Option<TypeIdx>,
    pub order_item: Option<TypeIdx>,
    pub for_update: Option<TypeIdx>,
    pub join_type: Option<TypeIdx>,
    pub union_type: Option<TypeIdx>,
    pub order_direction: Option<TypeIdx>,
    pub available_tables: Option<TypeIdx>,
    pub available_group: Option<TypeIdx>,
    pub available_table: Option<TypeIdx>,
    pub available_nested: Option<TypeIdx>,
    pub available_fields: Option<TypeIdx>,
    pub available_field: Option<TypeIdx>,
}

pub(crate) fn types() -> &'static Types {
    static T: OnceLock<Types> = OnceLock::new();
    T.get_or_init(|| {
        let c = platform_catalog::catalog();
        let f = |id: &str| c.find_type(id);
        Types {
            schema: f("QuerySchema"),
            batch: f("QuerySchemaQueryBatch"),
            select: f("QuerySchemaSelectQuery"),
            drop: f("QuerySchemaTableDropQuery"),
            operators: f("QuerySchemaOperators"),
            operator: f("QuerySchemaSelectOperator"),
            sources: f("QuerySchemaSources"),
            source: f("QuerySchemaSource"),
            table: f("QuerySchemaTable"),
            nested: f("QuerySchemaNestedQuery"),
            temp: f("QuerySchemaTempTableDescription"),
            joins: f("QuerySchemaQuerySourceJoins"),
            join: f("QuerySchemaQuerySourceJoin"),
            expressions: f("QuerySchemaExpressions"),
            expression: f("QuerySchemaExpression"),
            columns: f("QuerySchemaColumns"),
            column: f("QuerySchemaColumn"),
            order: f("QuerySchemaOrderExpressions"),
            order_item: f("QuerySchemaOrderExpression"),
            for_update: f("QuerySchemaTablesForUpdate"),
            join_type: f("QuerySchemaJoinType"),
            union_type: f("QuerySchemaUnionType"),
            order_direction: f("QuerySchemaOrderDirection"),
            available_tables: f("QuerySchemaAvailableTables"),
            available_group: f("QuerySchemaAvailableTablesGroup"),
            available_table: f("QuerySchemaAvailableTable"),
            available_nested: f("QuerySchemaAvailableNestedTable"),
            available_fields: f("QuerySchemaAvailableFields"),
            available_field: f("QuerySchemaAvailableField"),
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum List {
    Fields,
    Filter,
    Group,
}

#[derive(Clone)]
pub(crate) enum Kind {
    Schema,
    Batch,
    Select(QueryRef),
    Drop(usize),
    Operators(QueryRef),
    Operator(QueryRef, usize),
    Sources(QueryRef, usize),
    Source(Rc<AliasCell>),
    Table(Rc<AliasCell>),
    Joins(Rc<AliasCell>),
    Join(Rc<AliasCell>, Rc<AliasCell>, usize),
    Expressions(QueryRef, usize, List),
    Columns(QueryRef),
    Column(QueryRef, usize),
    Order(QueryRef),
    OrderItem(QueryRef, usize),
    ForUpdate(QueryRef, usize),
}

pub(crate) struct Node {
    state: Rc<State>,
    kind: Kind,
}

pub(crate) fn new_schema(source: Arc<dyn QuerySchemaSource>) -> Value {
    Value::Object(Rc::new(Node {
        state: State::new(source),
        kind: Kind::Schema,
    }))
}

const DROP_PLACEHOLDER: &str = "ВременнаяТаблица";

fn range() -> HostError {
    HostError::key(msg::RANGE)
}

pub(super) fn ni(ty: &str, what: &str) -> bsl_vm::CallError {
    HostError::not_implemented(ty, what).into()
}

fn top(q: &QueryRef) -> QueryRef {
    q.clone()
}

fn stmt_ref(i: usize) -> QueryRef {
    QueryRef {
        stmt: i,
        nested: Vec::new(),
    }
}

fn shown_alias(s: &Source) -> String {
    if let Some(a) = &s.alias {
        return a.name.text.to_string();
    }
    match &s.table {
        Table::Named { path, .. } => path
            .parts
            .last()
            .map(|p| p.text.to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

fn path_text(p: &ast::Path) -> String {
    p.parts
        .iter()
        .map(|x| x.text.to_string())
        .collect::<Vec<_>>()
        .join(".")
}

fn flat(sources: &[Source]) -> Vec<&Source> {
    let mut out = Vec::new();
    fn walk<'a>(s: &'a Source, out: &mut Vec<&'a Source>) {
        out.push(s);
        for j in &s.joins {
            walk(&j.right, out);
        }
    }
    for s in sources {
        walk(s, &mut out);
    }
    out
}

fn find<'a>(sources: &'a [Source], alias: &str) -> Option<&'a Source> {
    let key = fold_name(alias);
    flat(sources)
        .into_iter()
        .find(|s| fold_name(&shown_alias(s)) == key)
}

fn is_null_filler(it: &ast::SelectItem) -> bool {
    it.alias.is_none()
        && matches!(&it.kind, ast::ItemKind::Expr(e) if matches!(e.kind, ast::ExprKind::Lit(ast::Lit::Null)))
}

fn is_or(e: &ast::Expr) -> bool {
    match &e.kind {
        ast::ExprKind::Chain { rest, .. } => rest.iter().any(|r| r.op == ast::BinOp::Or),
        ast::ExprKind::Paren(x) => is_or(x),
        _ => false,
    }
}

pub(super) fn index_arg(ex: &mut Execution, a: Option<&Arg>, param: usize) -> CallResult<usize> {
    let v = arg_value(ex, a)?;
    if !matches!(v, Value::Number(_)) {
        return Err(type_mismatch(param).into());
    }
    usize::try_from(arg_i64(ex, Some(&Arg::Val(v)), param)?).map_err(|_| range().into())
}

fn node_of(v: &Value) -> Option<&Node> {
    v.as_object()?.as_any().downcast_ref::<Node>()
}

impl Node {
    fn child(&self, kind: Kind) -> Value {
        Value::Object(Rc::new(Node {
            state: self.state.clone(),
            kind,
        }))
    }

    fn same_state(&self, other: &Node) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    fn read<R>(&self, f: impl FnOnce(&query_builder::Schema) -> Option<R>) -> CallResult<R> {
        let m = self
            .state
            .model
            .try_borrow()
            .map_err(|_| HostError::text("Схема запроса занята", "Query schema is busy"))?;
        f(&m).ok_or_else(|| range().into())
    }

    fn query<R>(&self, q: &QueryRef, f: impl FnOnce(&SelectQuery) -> Option<R>) -> CallResult<R> {
        self.read(|m| view::select_query(m, q).ok().and_then(f))
    }

    fn view(&self, q: &QueryRef, op: usize) -> CallResult<View> {
        self.read(|m| view::view(m, q, op).ok())
    }

    fn apply(&self, ex: &mut Execution, op: Op, expr: Option<&str>) -> CallResult<()> {
        self.state.apply(ex, &op, expr)
    }

    fn source_value(&self, q: &QueryRef, op: usize, alias: &str) -> Value {
        self.child(Kind::Source(self.state.alias(q, op, alias)))
    }

    fn type_idx(&self) -> Option<TypeIdx> {
        let t = types();
        match &self.kind {
            Kind::Schema => t.schema,
            Kind::Batch => t.batch,
            Kind::Select(_) => t.select,
            Kind::Drop(_) => t.drop,
            Kind::Operators(_) => t.operators,
            Kind::Operator(..) => t.operator,
            Kind::Sources(..) => t.sources,
            Kind::Source(_) => t.source,
            Kind::Table(c) => {
                let table = self.state.model.try_borrow().ok().and_then(|m| {
                    let sq = view::select_query(&m, &c.q).ok()?;
                    let op = sq.operators.get(c.op)?;
                    let s = find(&op.sources, &c.name.borrow())?;
                    Some(match &s.table {
                        Table::Subquery(_) => t.nested,
                        t2 if t2.is_temp() => t.temp,
                        _ => t.table,
                    })
                });
                table.unwrap_or(t.table)
            }
            Kind::Joins(_) => t.joins,
            Kind::Join(..) => t.join,
            Kind::Expressions(..) => t.expressions,
            Kind::Columns(_) => t.columns,
            Kind::Column(..) => t.column,
            Kind::Order(_) => t.order,
            Kind::OrderItem(..) => t.order_item,
            Kind::ForUpdate(..) => t.for_update,
        }
    }

    fn type_name(&self) -> &'static str {
        self.type_idx().map_or("СхемаЗапроса", |t| {
            platform_catalog::catalog().type_info(t).name_ru.as_str()
        })
    }

    fn unavailable(&self, m: MemberId, method: bool) -> bsl_vm::CallError {
        let name = self.type_idx().map_or("", |t| member(t, m, method));
        ni(self.type_name(), name)
    }

    fn member_name(&self, m: MemberId, method: bool) -> &'static str {
        self.type_idx().map_or("", |t| member(t, m, method))
    }

    fn items(&self) -> CallResult<Vec<Value>> {
        match &self.kind {
            Kind::Batch => {
                let kinds = self.read(|m| {
                    Some(
                        m.batch
                            .iter()
                            .map(|s| matches!(s, Stmt::Drop(_)))
                            .collect::<Vec<_>>(),
                    )
                })?;
                Ok(kinds
                    .into_iter()
                    .enumerate()
                    .map(|(i, drop)| {
                        self.child(if drop {
                            Kind::Drop(i)
                        } else {
                            Kind::Select(stmt_ref(i))
                        })
                    })
                    .collect())
            }
            Kind::Operators(q) => {
                let n = self.query(q, |sq| Some(sq.operators.len()))?;
                Ok((0..n)
                    .map(|i| self.child(Kind::Operator(q.clone(), i)))
                    .collect())
            }
            Kind::Sources(q, op) => {
                let aliases = self.query(q, |sq| {
                    let o = sq.operators.get(*op)?;
                    Some(
                        flat(&o.sources)
                            .into_iter()
                            .map(shown_alias)
                            .collect::<Vec<_>>(),
                    )
                })?;
                Ok(aliases
                    .iter()
                    .map(|a| self.source_value(q, *op, a))
                    .collect())
            }
            Kind::Joins(c) => {
                let rights = self.query(&c.q, |sq| {
                    let o = sq.operators.get(c.op)?;
                    let s = find(&o.sources, &c.name.borrow())?;
                    Some(
                        s.joins
                            .iter()
                            .map(|j| (shown_alias(&j.right), j.on.len().max(1)))
                            .collect::<Vec<_>>(),
                    )
                })?;
                Ok(rights
                    .iter()
                    .flat_map(|(r, n)| {
                        let cell = self.state.alias(&c.q, c.op, r);
                        (0..*n).map(move |k| (cell.clone(), k))
                    })
                    .map(|(cell, k)| self.child(Kind::Join(c.clone(), cell, k)))
                    .collect())
            }
            Kind::Expressions(q, op, list) => {
                let v = self.view(q, *op)?;
                let columns = self.field_columns(q, *op)?;
                let model = self.state.model.try_borrow().ok();
                let depth = model.as_ref().map_or(0, |m| m.max_depth);
                let aggs: (Vec<bool>, Vec<bool>) = model
                    .as_ref()
                    .and_then(|m| {
                        let sq = view::select_query(m, q).ok()?;
                        let o = sq.operators.get(*op)?;
                        Some(query_syntax::with_deep_stack(depth, || match list {
                            List::Fields => o
                                .fields
                                .iter()
                                .map(|it| match &it.kind {
                                    ast::ItemKind::Expr(e) => has_aggregate(e),
                                    _ => false,
                                })
                                .collect(),
                            List::Filter => o
                                .filter
                                .iter()
                                .chain(o.having.iter())
                                .map(has_aggregate)
                                .collect(),
                            List::Group => Vec::new(),
                        }))
                        .map(|a: Vec<bool>| {
                            (
                                a,
                                o.filter
                                    .iter()
                                    .chain(o.having.iter())
                                    .map(is_or)
                                    .collect::<Vec<_>>(),
                            )
                        })
                    })
                    .unwrap_or_default();
                let (aggs, ors) = aggs;
                drop(model);
                let items: Vec<(String, Option<bool>)> = match list {
                    List::Fields => columns
                        .iter()
                        .filter_map(|&c| {
                            let r = v.tabs.fields.get(c)?;
                            Some((r.expr_text.clone(), aggs.get(c).copied()))
                        })
                        .collect(),
                    List::Filter => v
                        .tabs
                        .conditions
                        .filter
                        .into_iter()
                        .chain(v.tabs.conditions.having)
                        .enumerate()
                        .map(|(i, r)| {
                            let text = if ors.get(i).copied().unwrap_or(false)
                                && !r.text.starts_with('(')
                            {
                                format!("({})", r.text)
                            } else {
                                r.text
                            };
                            (text, aggs.get(i).copied())
                        })
                        .collect(),
                    List::Group => v
                        .tabs
                        .group
                        .rows
                        .into_iter()
                        .map(|r| (r.text, None))
                        .collect(),
                };
                Ok(items
                    .iter()
                    .enumerate()
                    .map(|(i, (t, a))| {
                        let column = columns.get(i).filter(|_| *list == List::Fields);
                        QueryExpression::placed(t, *a, column.map(|c| self.field_place(q, *op, *c)))
                    })
                    .collect())
            }
            Kind::Columns(q) => {
                let n = self.query(q, |sq| Some(sq.operators.first()?.fields.len()))?;
                Ok((0..n)
                    .map(|i| self.child(Kind::Column(q.clone(), i)))
                    .collect())
            }
            Kind::Order(q) => {
                let n = self.query(q, |sq| Some(sq.order.len()))?;
                Ok((0..n)
                    .map(|i| self.child(Kind::OrderItem(q.clone(), i)))
                    .collect())
            }
            Kind::ForUpdate(q, op) => {
                let v = self.view(q, *op)?;
                Ok(v.for_update
                    .iter()
                    .map(|t| Value::from(t.as_str()))
                    .collect())
            }
            _ => Err(ni(self.type_name(), "Для Каждого")),
        }
    }

    fn is_collection(&self) -> bool {
        matches!(
            self.kind,
            Kind::Batch
                | Kind::Operators(_)
                | Kind::Sources(..)
                | Kind::Joins(_)
                | Kind::Expressions(..)
                | Kind::Columns(_)
                | Kind::Order(_)
                | Kind::ForUpdate(..)
        )
    }

    fn get_item(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<Value> {
        let i = index_arg(ex, a, 1)?;
        self.items()?
            .into_iter()
            .nth(i)
            .ok_or_else(|| range().into())
    }

    fn index_of(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<Value> {
        let v = arg_value(ex, a)?;
        if let (Kind::Expressions(q, op, List::Fields), Value::Object(o)) = (&self.kind, &v)
            && let Some(p) = o
                .as_any()
                .downcast_ref::<QueryExpression>()
                .and_then(QueryExpression::place)
        {
            let here = Rc::ptr_eq(&p.state, &self.state) && p.query == *q && p.op == *op;
            let pos = self
                .field_columns(q, *op)?
                .iter()
                .position(|c| *c == p.column);
            return Ok(Value::from(
                pos.filter(|_| here)
                    .and_then(|p| i64::try_from(p).ok())
                    .unwrap_or(-1),
            ));
        }
        let items = self.items()?;
        let pos = match node_of(&v) {
            Some(n) if self.same_state(n) => items
                .iter()
                .position(|it| node_of(it).is_some_and(|x| x.same_place(n))),
            _ => None,
        };
        Ok(Value::from(
            pos.and_then(|p| i64::try_from(p).ok()).unwrap_or(-1),
        ))
    }

    fn same_place(&self, o: &Node) -> bool {
        let alias_eq = |a: &AliasCell, b: &AliasCell| {
            a.q == b.q && a.op == b.op && fold_name(&a.name.borrow()) == fold_name(&b.name.borrow())
        };
        match (&self.kind, &o.kind) {
            (Kind::Select(a), Kind::Select(b)) => a == b,
            (Kind::Drop(a), Kind::Drop(b)) => a == b,
            (Kind::Operator(a, i), Kind::Operator(b, j)) => a == b && i == j,
            (Kind::Source(a), Kind::Source(b)) | (Kind::Table(a), Kind::Table(b)) => alias_eq(a, b),
            (Kind::Join(a, r, k), Kind::Join(b, s, m)) => {
                alias_eq(a, b) && alias_eq(r, s) && k == m
            }
            (Kind::Column(a, i), Kind::Column(b, j))
            | (Kind::OrderItem(a, i), Kind::OrderItem(b, j)) => a == b && i == j,
            _ => false,
        }
    }

    fn element_index(
        &self,
        ex: &mut Execution,
        a: Option<&Arg>,
        param: usize,
    ) -> CallResult<usize> {
        let v = arg_value(ex, a)?;
        if matches!(v, Value::Number(_)) {
            return index_arg(ex, Some(&Arg::Val(v)), param);
        }
        if node_of(&v).is_none() {
            return Err(type_mismatch(param).into());
        }
        match self.index_of(ex, Some(&Arg::Val(v)))? {
            Value::Number(n) => {
                usize::try_from(n.trunc_to_i64_saturating()).map_err(|_| range().into())
            }
            _ => Err(range().into()),
        }
    }

    fn field_columns(&self, q: &QueryRef, op: usize) -> CallResult<Vec<usize>> {
        self.query(q, |sq| {
            let o = sq.operators.get(op)?;
            Some(
                o.fields
                    .iter()
                    .enumerate()
                    .filter(|(_, it)| !is_null_filler(it))
                    .map(|(i, _)| i)
                    .collect(),
            )
        })
    }

    fn field_place(&self, q: &QueryRef, op: usize, column: usize) -> FieldPlace {
        FieldPlace {
            state: self.state.clone(),
            query: q.clone(),
            op,
            column,
        }
    }

    fn field_column(&self, q: &QueryRef, op: usize, i: usize) -> CallResult<usize> {
        self.field_columns(q, op)?
            .get(i)
            .copied()
            .ok_or_else(|| range().into())
    }

    fn count(&self) -> CallResult<Value> {
        let n = self.items()?.len();
        Ok(Value::from(i64::try_from(n).unwrap_or(i64::MAX)))
    }

    fn call_schema(&self, ex: &mut Execution, name: &str, args: &mut [Arg]) -> CallResult<Value> {
        match name {
            "SetQueryText" => {
                let text = arg_str(ex, args.first())?.to_string_lossy();
                self.state.set_text(ex, &text)?;
                Ok(Value::Undefined)
            }
            "GetQueryText" => {
                let text = self.read(|m| Some(m.to_text()))?;
                Ok(Value::from(text.as_str()))
            }
            _ => Err(ni("СхемаЗапроса", name)),
        }
    }

    fn call_collection(
        &self,
        ex: &mut Execution,
        name: &str,
        args: &mut [Arg],
    ) -> CallResult<Value> {
        match name {
            "Count" => return self.count(),
            "Get" => return self.get_item(ex, args.first()),
            "IndexOf" => return self.index_of(ex, args.first()),
            _ => {}
        }
        match (&self.kind, name) {
            (Kind::Batch, "Add") => {
                let drop = match args.first() {
                    None => false,
                    Some(a) => match arg_value(ex, Some(a))? {
                        Value::Undefined => false,
                        Value::Type(t) if Some(t) == types().drop.map(TypeId::of_catalog) => true,
                        Value::Type(t) if Some(t) == types().select.map(TypeId::of_catalog) => {
                            false
                        }
                        _ => return Err(type_mismatch(1).into()),
                    },
                };
                let op = if drop {
                    Op::AddDrop {
                        table: DROP_PLACEHOLDER.to_owned(),
                        at: None,
                    }
                } else {
                    Op::AddSelect { at: None }
                };
                self.apply(ex, op, None)?;
                self.items()?.pop().ok_or_else(|| range().into())
            }
            (Kind::Batch, "AddCopy") => {
                let i = index_arg(ex, args.first(), 1)?;
                self.apply(ex, Op::CopyStmt { stmt: i }, None)?;
                self.items()?.pop().ok_or_else(|| range().into())
            }
            (Kind::Batch, "Delete") => {
                let i = self.element_index(ex, args.first(), 1)?;
                self.apply(ex, Op::RemoveStmt { stmt: i }, None)?;
                Ok(Value::Undefined)
            }
            (Kind::Batch, "Move" | "MoveTo") => {
                let i = self.element_index(ex, args.first(), 1)?;
                let to = if name == "Move" {
                    let off = arg_i64(ex, args.get(1), 2)?;
                    i64::try_from(i)
                        .ok()
                        .and_then(|i| i.checked_add(off))
                        .and_then(|t| usize::try_from(t).ok())
                        .ok_or_else(range)?
                } else {
                    index_arg(ex, args.get(1), 2)?
                };
                self.apply(ex, Op::MoveStmt { stmt: i, to }, None)?;
                Ok(Value::Undefined)
            }
            (Kind::Operators(q), "Add") => {
                self.apply(ex, Op::AddOperator { q: top(q) }, None)?;
                self.items()?.pop().ok_or_else(|| range().into())
            }
            (Kind::Operators(q), "Delete") => {
                let i = self.element_index(ex, args.first(), 1)?;
                self.apply(ex, Op::RemoveOperator { q: top(q), op: i }, None)?;
                Ok(Value::Undefined)
            }
            (Kind::Sources(q, op), "Add") => self.add_source(ex, q, *op, args),
            (Kind::Sources(q, op), "Delete") => {
                let v = arg_value(ex, args.first())?;
                let alias = match &v {
                    Value::String(s) => s.to_string_lossy(),
                    _ => {
                        let i = self.element_index(ex, Some(&Arg::Val(v)), 1)?;
                        let items = self.items()?;
                        match items.get(i).and_then(node_of).map(|n| &n.kind) {
                            Some(Kind::Source(c)) => c.name.borrow().clone(),
                            _ => return Err(range().into()),
                        }
                    }
                };
                self.apply(
                    ex,
                    Op::RemoveSource {
                        q: top(q),
                        op: *op,
                        alias,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::Sources(q, op), "FindByAlias") => {
                let alias = arg_str(ex, args.first())?.to_string_lossy();
                let found = self.query(q, |sq| {
                    Some(find(&sq.operators.get(*op)?.sources, &alias).map(shown_alias))
                })?;
                Ok(found.map_or(Value::Undefined, |a| self.source_value(q, *op, &a)))
            }
            (Kind::Sources(q, op), "FindByName") => {
                let name = arg_str(ex, args.first())?.to_string_lossy();
                let key = fold_name(&name);
                let found = self.query(q, |sq| {
                    let o = sq.operators.get(*op)?;
                    Some(flat(&o.sources).into_iter().find_map(|s| match &s.table {
                        Table::Named { path, .. } if fold_name(&path_text(path)) == key => {
                            Some(shown_alias(s))
                        }
                        _ => None,
                    }))
                })?;
                Ok(found.map_or(Value::Undefined, |a| self.source_value(q, *op, &a)))
            }
            (Kind::Sources(..), "Replace") => match arg_value(ex, args.get(1))? {
                Value::String(_) | Value::Number(_) | Value::Bool(_) | Value::Undefined => {
                    Err(type_mismatch(2).into())
                }
                _ => Err(ni("ИсточникиСхемыЗапроса", "Заменить")),
            },
            (Kind::Joins(c), "Add") => {
                let v = arg_value(ex, args.first())?;
                let right = match (&v, node_of(&v).map(|n| &n.kind)) {
                    (Value::String(s), _) => s.to_string_lossy(),
                    (_, Some(Kind::Source(r) | Kind::Table(r))) => r.name.borrow().clone(),
                    _ => return Err(type_mismatch(1).into()),
                };
                let on = match args.get(1) {
                    Some(a) if !matches!(arg_value(ex, Some(a))?, Value::Undefined) => {
                        Some(arg_text(ex, Some(a), 2)?)
                    }
                    _ => None,
                };
                let Some(on) = on else {
                    return Err(ni(
                        "СоединенияИсточникаЗапросаСхемыЗапроса",
                        "Добавить без условия",
                    ));
                };
                let left = c.name.borrow().clone();
                self.apply(
                    ex,
                    Op::AddJoin {
                        q: c.q.clone(),
                        op: c.op,
                        left,
                        right: right.clone(),
                        kind: JoinType::Left,
                        on: on.clone(),
                    },
                    Some(&on),
                )?;
                Ok(Value::Bool(true))
            }
            (Kind::Joins(c), "Delete") => {
                let i = self.element_index(ex, args.first(), 1)?;
                let items = self.items()?;
                let right = match items.get(i).and_then(node_of).map(|n| &n.kind) {
                    Some(Kind::Join(_, r, _)) => r.name.borrow().clone(),
                    _ => return Err(range().into()),
                };
                let parts = items
                    .iter()
                    .filter_map(node_of)
                    .filter(|n| matches!(&n.kind, Kind::Join(_, r, _) if fold_name(&r.name.borrow()) == fold_name(&right)))
                    .count();
                if parts > 1 {
                    return Err(ni(
                        "СоединенияИсточникаЗапросаСхемыЗапроса",
                        "Удалить: соединение одного из нескольких условий",
                    ));
                }
                self.apply(
                    ex,
                    Op::RemoveJoin {
                        q: c.q.clone(),
                        op: c.op,
                        right,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::Expressions(q, op, list), "Add") => {
                let text = arg_text(ex, args.first(), 1)?;
                let place = match list {
                    List::Fields => {
                        let column = self.query(q, |sq| {
                            let fields = &sq.operators.get(*op)?.fields;
                            Some(
                                fields
                                    .iter()
                                    .position(is_null_filler)
                                    .unwrap_or(fields.len()),
                            )
                        })?;
                        Some(self.field_place(q, *op, column))
                    }
                    List::Filter | List::Group => None,
                };
                let (q, op) = (top(q), *op);
                let o = match list {
                    List::Fields => Op::AddField {
                        q,
                        op,
                        expr: text.clone(),
                        alias: None,
                    },
                    List::Filter => Op::AddCondition {
                        q,
                        op,
                        expr: text.clone(),
                    },
                    List::Group => Op::AddGroup {
                        q,
                        op,
                        expr: text.clone(),
                    },
                };
                self.apply(ex, o, Some(&text))?;
                let Some(place) = place else {
                    return Ok(Value::Undefined);
                };
                let shown = self
                    .view(&place.query, place.op)?
                    .tabs
                    .fields
                    .get(place.column)
                    .map(|r| r.expr_text.clone());
                Ok(QueryExpression::placed(
                    &shown.unwrap_or(text),
                    None,
                    Some(place),
                ))
            }
            (Kind::Expressions(q, op, list), "Set") => {
                let i = index_arg(ex, args.first(), 1)?;
                let text = arg_text(ex, args.get(1), 2)?;
                let (q, op) = (top(q), *op);
                let o = match list {
                    List::Fields => Op::SetField {
                        q: q.clone(),
                        op,
                        column: self.field_column(&q, op, i)?,
                        expr: text.clone(),
                    },
                    List::Filter => Op::SetCondition {
                        q,
                        op,
                        index: i,
                        expr: text.clone(),
                    },
                    List::Group => {
                        return Err(ni("ВыраженияСхемыЗапроса", "Установить: группировка"));
                    }
                };
                self.apply(ex, o, Some(&text))?;
                Ok(Value::Undefined)
            }
            (Kind::Expressions(q, op, list), "Delete") => {
                let i = index_arg(ex, args.first(), 1)?;
                let (q, op) = (top(q), *op);
                let o = match list {
                    List::Fields => Op::RemoveField {
                        column: self.field_column(&q, op, i)?,
                        q,
                        op,
                    },
                    List::Filter => Op::RemoveCondition { q, op, index: i },
                    List::Group => Op::RemoveGroup { q, op, index: i },
                };
                self.apply(ex, o, None)?;
                Ok(Value::Undefined)
            }
            (Kind::Columns(q), "Find") => {
                if let Value::Object(o) = arg_value(ex, args.first())?
                    && let Some(e) = o.as_any().downcast_ref::<QueryExpression>()
                {
                    let column = e
                        .place()
                        .filter(|p| Rc::ptr_eq(&p.state, &self.state) && p.query == *q)
                        .map(|p| p.column);
                    return Ok(
                        column.map_or(Value::Undefined, |i| self.child(Kind::Column(q.clone(), i)))
                    );
                }
                let alias = arg_str(ex, args.first())?.to_string_lossy();
                let key = fold_name(&alias);
                let v = self.view(q, 0)?;
                let pos = v
                    .tabs
                    .fields
                    .iter()
                    .position(|r| r.alias.as_deref().is_some_and(|a| fold_name(a) == key));
                Ok(pos.map_or(Value::Undefined, |i| self.child(Kind::Column(q.clone(), i))))
            }
            (Kind::Columns(q), "Move" | "MoveTo") => {
                let i = self.element_index(ex, args.first(), 1)?;
                let to = if name == "Move" {
                    let off = arg_i64(ex, args.get(1), 2)?;
                    i64::try_from(i)
                        .ok()
                        .and_then(|i| i.checked_add(off))
                        .and_then(|t| usize::try_from(t).ok())
                        .ok_or_else(range)?
                } else {
                    index_arg(ex, args.get(1), 2)?
                };
                self.apply(
                    ex,
                    Op::MoveColumn {
                        q: top(q),
                        column: i,
                        to,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::Columns(q), "Delete") => {
                let i = self.element_index(ex, args.first(), 1)?;
                self.apply(
                    ex,
                    Op::RemoveField {
                        q: top(q),
                        op: 0,
                        column: i,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::Order(q), "Add") => {
                let text = arg_text(ex, args.first(), 1)?;
                self.apply(
                    ex,
                    Op::AddOrder {
                        q: top(q),
                        expr: text.clone(),
                        dir: None,
                    },
                    Some(&text),
                )?;
                self.items()?.pop().ok_or_else(|| range().into())
            }
            (Kind::Order(q), "Delete") => {
                let i = self.element_index(ex, args.first(), 1)?;
                self.apply(
                    ex,
                    Op::RemoveOrder {
                        q: top(q),
                        index: i,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::ForUpdate(q, op), "Add") => {
                let table = arg_str(ex, args.first())?.to_string_lossy();
                self.apply(
                    ex,
                    Op::AddTableForUpdate {
                        q: top(q),
                        op: *op,
                        table: table.clone(),
                    },
                    Some(&table),
                )?;
                Ok(Value::Undefined)
            }
            _ => Err(ni(self.type_name(), name)),
        }
    }

    fn add_source(
        &self,
        ex: &mut Execution,
        q: &QueryRef,
        op: usize,
        args: &mut [Arg],
    ) -> CallResult<Value> {
        let first = arg_value(ex, args.first())?;
        let opt_str = |ex: &mut Execution, a: Option<&Arg>| -> CallResult<Option<String>> {
            match a {
                None => Ok(None),
                Some(a) => match arg_value(ex, Some(a))? {
                    Value::Undefined => Ok(None),
                    v => Ok(Some(arg_str(ex, Some(&Arg::Val(v)))?.to_string_lossy())),
                },
            }
        };
        let t = types();
        let (o, expr) = match &first {
            Value::String(s) => {
                let table = s.to_string_lossy();
                let alias = opt_str(ex, args.get(1))?;
                (
                    Op::AddTable {
                        q: top(q),
                        op,
                        table: table.clone(),
                        alias,
                    },
                    Some(table),
                )
            }
            Value::Type(ty) if Some(*ty) == t.nested.map(TypeId::of_catalog) => {
                let alias = opt_str(ex, args.get(1))?;
                (
                    Op::AddSubquery {
                        q: top(q),
                        op,
                        alias,
                    },
                    None,
                )
            }
            Value::Type(ty) if Some(*ty) == t.temp.map(TypeId::of_catalog) => {
                let table = opt_str(ex, args.get(1))?.ok_or_else(|| type_mismatch(2))?;
                let alias = opt_str(ex, args.get(2))?;
                (
                    Op::AddTable {
                        q: top(q),
                        op,
                        table: table.clone(),
                        alias,
                    },
                    Some(table),
                )
            }
            Value::Type(_) => return Err(type_mismatch(1).into()),
            v if super::available::table_name(v).is_some() => {
                let table = super::available::table_name(v).unwrap_or_default();
                let alias = opt_str(ex, args.get(1))?;
                (
                    Op::AddTable {
                        q: top(q),
                        op,
                        table: table.clone(),
                        alias,
                    },
                    Some(table),
                )
            }
            _ => return Err(type_mismatch(1).into()),
        };
        let before = self.query(q, |sq| {
            Some(
                flat(&sq.operators.get(op)?.sources)
                    .into_iter()
                    .map(shown_alias)
                    .collect::<Vec<_>>(),
            )
        })?;
        self.apply(ex, o, expr.as_deref())?;
        let after = self.query(q, |sq| {
            Some(
                flat(&sq.operators.get(op)?.sources)
                    .into_iter()
                    .map(shown_alias)
                    .collect::<Vec<_>>(),
            )
        })?;
        let added = after
            .into_iter()
            .find(|a| !before.iter().any(|b| fold_name(b) == fold_name(a)))
            .ok_or_else(range)?;
        Ok(self.source_value(q, op, &added))
    }

    fn get_prop(&self, ex: &mut Execution, name: &str) -> CallResult<Value> {
        match (&self.kind, name) {
            (Kind::Schema, "QueryBatch") => Ok(self.child(Kind::Batch)),
            (Kind::Schema, "DataCompositionMode") => Ok(Value::Bool(
                self.read(|m| Some(m.mode == query_syntax::ParseMode::Dcs))?,
            )),
            (Kind::Select(q), "Operators") => Ok(self.child(Kind::Operators(q.clone()))),
            (Kind::Select(q), "Columns") => Ok(self.child(Kind::Columns(q.clone()))),
            (Kind::Select(q), "Order") => Ok(self.child(Kind::Order(q.clone()))),
            (Kind::Select(q), "AvailableTables") => {
                super::available::tables(ex, &self.state, q.stmt)
            }
            (Kind::Select(q), "SelectAllowed") => {
                Ok(Value::Bool(self.query(q, |sq| Some(sq.allowed))?))
            }
            (Kind::Select(q), "AutoOrder") => {
                Ok(Value::Bool(self.query(q, |sq| Some(sq.autoorder))?))
            }
            (Kind::Select(q), "PlacementTable" | "TableToAdd") => {
                let want = if name == "PlacementTable" {
                    ast::IntoKind::Put
                } else {
                    ast::IntoKind::Add
                };
                let t = self.query(q, |sq| {
                    Some(
                        sq.into
                            .as_ref()
                            .filter(|p| p.kind == want)
                            .map(|p| p.table.clone())
                            .unwrap_or_default(),
                    )
                })?;
                Ok(Value::from(t.as_str()))
            }
            (Kind::Drop(i), "TableName") => {
                let t = self.read(|m| match m.batch.get(*i)? {
                    Stmt::Drop(t) => Some(t.clone()),
                    Stmt::Select(_) => None,
                })?;
                Ok(Value::from(t.as_str()))
            }
            (Kind::Operator(q, op), "Sources") => Ok(self.child(Kind::Sources(q.clone(), *op))),
            (Kind::Operator(q, op), "SelectedFields") => {
                Ok(self.child(Kind::Expressions(q.clone(), *op, List::Fields)))
            }
            (Kind::Operator(q, op), "Filter") => {
                Ok(self.child(Kind::Expressions(q.clone(), *op, List::Filter)))
            }
            (Kind::Operator(q, op), "Group") => {
                Ok(self.child(Kind::Expressions(q.clone(), *op, List::Group)))
            }
            (Kind::Operator(q, op), "TablesForUpdate") => {
                Ok(self.child(Kind::ForUpdate(q.clone(), *op)))
            }
            (Kind::Operator(q, op), "SelectDistinct") => Ok(Value::Bool(
                self.query(q, |sq| Some(sq.operators.get(*op)?.distinct))?,
            )),
            (Kind::Operator(q, op), "SelectForUpdate") => {
                Ok(Value::Bool(self.query(q, |sq| {
                    Some(sq.operators.get(*op)?.for_update.is_some())
                })?))
            }
            (Kind::Operator(q, op), "RetrievedRecordsCount") => {
                let top = self.query(q, |sq| Some(sq.operators.get(*op)?.top.clone()))?;
                match top {
                    None => Ok(Value::Undefined),
                    Some(t) => match t.trim().parse::<i64>() {
                        Ok(n) => Ok(Value::from(n)),
                        Err(_) => Err(ni(
                            "ОператорВыбратьСхемыЗапроса",
                            "КоличествоПолучаемыхЗаписей: параметр",
                        )),
                    },
                }
            }
            (Kind::Operator(q, op), "UnionType") => {
                let all = self.query(q, |sq| Some(sq.operators.get(*op)?.union_all))?;
                enum_value(types().union_type, if all { "UnionAll" } else { "Union" })
            }
            (Kind::Source(c), "Source") => Ok(self.child(Kind::Table(c.clone()))),
            (Kind::Source(c), "Joins") => Ok(self.child(Kind::Joins(c.clone()))),
            (Kind::Table(c), "Alias") => {
                let a = self.query(&c.q, |sq| {
                    find(&sq.operators.get(c.op)?.sources, &c.name.borrow()).map(shown_alias)
                })?;
                Ok(Value::from(a.as_str()))
            }
            (Kind::Table(c), "TableName") => {
                let t = self.query(&c.q, |sq| {
                    match &find(&sq.operators.get(c.op)?.sources, &c.name.borrow())?.table {
                        Table::Named { path, .. } => Some(path_text(path)),
                        _ => None,
                    }
                })?;
                Ok(Value::from(t.as_str()))
            }
            (Kind::Table(c), "Query") => {
                let mut q = c.q.clone();
                q.nested.push((c.op, c.name.borrow().clone()));
                self.query(&q, |_| Some(()))?;
                Ok(self.child(Kind::Select(q)))
            }
            (Kind::Join(l, r, _), "RequiredJoin") => {
                let optional = self.query(&l.q, |sq| {
                    let s = find(&sq.operators.get(l.op)?.sources, &l.name.borrow())?;
                    let rk = fold_name(&r.name.borrow());
                    s.joins
                        .iter()
                        .find(|j| fold_name(&shown_alias(&j.right)) == rk)
                        .map(|j| j.optional)
                })?;
                Ok(Value::Bool(!optional))
            }
            (Kind::Join(_, r, _), "Source") => Ok(self.child(Kind::Source(r.clone()))),
            (Kind::Join(l, r, k), "Condition") => {
                let v = self.view(&l.q, l.op)?;
                let rk = fold_name(&r.name.borrow());
                let lk = fold_name(&l.name.borrow());
                let row = v
                    .tabs
                    .links
                    .iter()
                    .find(|x| fold_name(&x.right) == rk && fold_name(&x.left) == lk)
                    .ok_or_else(range)?;
                let text = row.on.get(*k).cloned().unwrap_or_default();
                Ok(QueryExpression::value(&text, None))
            }
            (Kind::Join(l, r, _), "JoinType") => {
                let kind = self.query(&l.q, |sq| {
                    let s = find(&sq.operators.get(l.op)?.sources, &l.name.borrow())?;
                    let rk = fold_name(&r.name.borrow());
                    s.joins
                        .iter()
                        .find(|j| fold_name(&shown_alias(&j.right)) == rk)
                        .map(|j| j.kind)
                })?;
                let name = match kind {
                    ast::JoinKind::Inner => "Inner",
                    ast::JoinKind::Left => "LeftOuter",
                    ast::JoinKind::Right => "RightOuter",
                    ast::JoinKind::Full => "FullOuter",
                };
                enum_value(types().join_type, name)
            }
            (Kind::Column(q, i), "Alias") => {
                let v = self.view(q, 0)?;
                let a = v
                    .tabs
                    .fields
                    .get(*i)
                    .ok_or_else(range)?
                    .alias
                    .clone()
                    .unwrap_or_default();
                Ok(Value::from(a.as_str()))
            }
            (Kind::OrderItem(q, i), "Direction") => {
                let v = self.view(q, 0)?;
                let row = v.tabs.order.rows.get(*i).ok_or_else(range)?;
                let name = match row.dir {
                    "desc" => "Descending",
                    "hierarchy" => "HierarchyAscending",
                    "hierarchy_desc" => "HierarchyDescending",
                    _ => "Ascending",
                };
                enum_value(types().order_direction, name)
            }
            (Kind::OrderItem(q, i), "Item") => {
                let v = self.view(q, 0)?;
                let row = v.tabs.order.rows.get(*i).ok_or_else(range)?;
                Ok(QueryExpression::value(&row.expr_text, None))
            }
            _ => Err(ni(self.type_name(), name)),
        }
    }

    fn set_prop(&self, ex: &mut Execution, name: &str, v: Value) -> CallResult<()> {
        let arg = Arg::Val(v.clone());
        match (&self.kind, name) {
            (Kind::Schema, "DataCompositionMode") => {
                let on = arg_bool(ex, Some(&arg))?;
                self.state.model.borrow_mut().mode = if on {
                    query_syntax::ParseMode::Dcs
                } else {
                    query_syntax::ParseMode::Query
                };
                Ok(())
            }
            (Kind::Select(q), "SelectAllowed") => {
                let on = arg_bool(ex, Some(&arg))?;
                self.apply(ex, Op::SetAllowed { q: top(q), on }, None)
            }
            (Kind::Select(q), "AutoOrder") => {
                let on = arg_bool(ex, Some(&arg))?;
                self.apply(ex, Op::SetAutoorder { q: top(q), on }, None)
            }
            (Kind::Select(q), "Overall") => {
                let on = arg_bool(ex, Some(&arg))?;
                self.apply(ex, Op::SetOverall { q: top(q), on }, None)
            }
            (Kind::Select(q), "PlacementTable") => {
                let t = arg_str(ex, Some(&arg))?.to_string_lossy();
                let table = (!t.is_empty()).then_some(t);
                self.apply(ex, Op::SetPlacement { q: top(q), table }, None)
            }
            (Kind::Drop(i), "TableName") => {
                let table = arg_str(ex, Some(&arg))?.to_string_lossy();
                self.apply(ex, Op::SetDropTable { stmt: *i, table }, None)
            }
            (Kind::Operator(q, op), "SelectForUpdate") => {
                let on = arg_bool(ex, Some(&arg))?;
                self.apply(
                    ex,
                    Op::SetForUpdate {
                        q: top(q),
                        op: *op,
                        on,
                    },
                    None,
                )
            }
            (Kind::Operator(q, op), "RetrievedRecordsCount") => {
                let n = match v {
                    Value::Undefined => None,
                    Value::Number(_) => {
                        let n = arg_i64(ex, Some(&arg), 1)?;
                        Some(
                            u64::try_from(n)
                                .map_err(|_| HostError::key(msg::PROPERTY_TYPE_MISMATCH))?,
                        )
                    }
                    _ => return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()),
                };
                self.apply(
                    ex,
                    Op::SetTop {
                        q: top(q),
                        op: *op,
                        n,
                    },
                    None,
                )
            }
            (Kind::Operator(q, op), "UnionType") => {
                let all = match bsl_stdlib::enums::as_enum_value(&v) {
                    Some(e) if Some(e.type_idx()) == types().union_type => {
                        e.name_en() == "UnionAll"
                    }
                    _ => return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()),
                };
                self.apply(
                    ex,
                    Op::SetUnionAll {
                        q: top(q),
                        op: *op,
                        all,
                    },
                    None,
                )
            }
            (Kind::Table(c), "Alias") => {
                let to = arg_str(ex, Some(&arg))?.to_string_lossy();
                let from = c.name.borrow().clone();
                self.apply(
                    ex,
                    Op::SetSourceAlias {
                        q: c.q.clone(),
                        op: c.op,
                        alias: from.clone(),
                        to: to.clone(),
                    },
                    None,
                )?;
                self.state.renamed(&c.q, c.op, &from, &to);
                Ok(())
            }
            (Kind::Join(..), "RequiredJoin") => {
                let on = arg_bool(ex, Some(&arg))?;
                if matches!(self.get_prop(ex, name)?, Value::Bool(now) if now == on) {
                    return Ok(());
                }
                Err(ni(
                    self.type_name(),
                    "ОбязательноеСоединение: другое значение",
                ))
            }
            (Kind::Join(_, _, k), "Condition") if *k > 0 => Err(ni(
                "СоединениеИсточникаЗапросаСхемыЗапроса",
                "Условие: не первое условие соединения",
            )),
            (Kind::Join(l, r, _), "Condition") => {
                let text = arg_text(ex, Some(&arg), 1)?;
                self.apply(
                    ex,
                    Op::SetJoin {
                        q: l.q.clone(),
                        op: l.op,
                        right: r.name.borrow().clone(),
                        kind: None,
                        on: Some(text.clone()),
                    },
                    Some(&text),
                )
            }
            (Kind::Join(l, r, _), "JoinType") => {
                let kind = match bsl_stdlib::enums::as_enum_value(&v) {
                    Some(e) if Some(e.type_idx()) == types().join_type => match e.name_en() {
                        "Inner" => JoinType::Inner,
                        "RightOuter" => JoinType::Right,
                        "FullOuter" => JoinType::Full,
                        _ => JoinType::Left,
                    },
                    _ => return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()),
                };
                self.apply(
                    ex,
                    Op::SetJoin {
                        q: l.q.clone(),
                        op: l.op,
                        right: r.name.borrow().clone(),
                        kind: Some(kind),
                        on: None,
                    },
                    None,
                )
            }
            (Kind::Column(q, i), "Alias") => {
                let alias = arg_str(ex, Some(&arg))?.to_string_lossy();
                self.apply(
                    ex,
                    Op::SetAlias {
                        q: top(q),
                        column: *i,
                        alias,
                    },
                    None,
                )
            }
            (Kind::OrderItem(q, i), "Direction") => {
                let dir = match bsl_stdlib::enums::as_enum_value(&v) {
                    Some(e) if Some(e.type_idx()) == types().order_direction => match e.name_en() {
                        "Descending" => Direction::Desc,
                        "HierarchyAscending" => Direction::Hierarchy,
                        "HierarchyDescending" => Direction::HierarchyDesc,
                        _ => Direction::Asc,
                    },
                    _ => return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()),
                };
                self.apply(
                    ex,
                    Op::SetOrderDir {
                        q: top(q),
                        index: *i,
                        dir,
                    },
                    None,
                )
            }
            _ => Err(ni(self.type_name(), name)),
        }
    }

    fn call_select(
        &self,
        ex: &mut Execution,
        q: &QueryRef,
        name: &str,
        args: &mut [Arg],
    ) -> CallResult<Value> {
        match name {
            "GetQueryText" => {
                let text = self.read(|m| {
                    let sq = view::select_query(m, q).ok()?;
                    let (mode, script, depth) = (m.mode, m.script, m.max_depth);
                    Some(query_syntax::with_deep_stack(depth, || {
                        let one = query_builder::Schema {
                            batch: vec![Stmt::Select(sq.clone())],
                            mode,
                            script,
                            max_depth: depth,
                        };
                        one.to_text()
                    }))
                })?;
                Ok(Value::from(text.as_str()))
            }
            "SetQueryText" => {
                let text = arg_str(ex, args.first())?.to_string_lossy();
                self.apply(
                    ex,
                    Op::SetQueryText {
                        q: top(q),
                        text: text.clone(),
                    },
                    Some(&text),
                )?;
                Ok(Value::Undefined)
            }
            _ => Err(ni("ЗапросВыбораСхемыЗапроса", name)),
        }
    }
}

fn enum_value(t: Option<TypeIdx>, name: &str) -> CallResult<Value> {
    t.and_then(|t| bsl_stdlib::enums::enum_value(t, name))
        .ok_or_else(|| ni("СхемаЗапроса", name))
}

impl HostObject for Node {
    fn type_id(&self) -> TypeId {
        self.type_idx()
            .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = self.member_name(m, false);
        if name.is_empty() {
            return Err(self.unavailable(m, false));
        }
        self.get_prop(ex, name)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name = self.member_name(m, false);
        if name.is_empty() {
            return Err(self.unavailable(m, false));
        }
        self.set_prop(ex, name, v)
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let name = self.member_name(m, true);
        if name.is_empty() {
            return Err(self.unavailable(m, true));
        }
        match &self.kind {
            Kind::Schema => self.call_schema(ex, name, args),
            Kind::Select(q) => {
                let q = q.clone();
                self.call_select(ex, &q, name, args)
            }
            _ => self.call_collection(ex, name, args),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if !self.is_collection() {
            return Err(HostError::key(msg::INDEX_OFFBOUND).raw().into());
        }
        self.get_item(ex, Some(&Arg::Val(key.clone())))
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        if !self.is_collection() {
            return None;
        }
        self.items().ok().map(|v| v.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.items()?
            .into_iter()
            .nth(i)
            .ok_or_else(|| range().into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}
