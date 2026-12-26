use super::expr::{FieldAt, FieldPlace, QueryExpression, arg_text, has_aggregate};
use super::filter::{self, FilterCell, Place};
use super::{AliasCell, QuerySchemaSource, State};
use crate::query_obj::member;
use bsl_prim::{Str, fold_name};
use bsl_stdlib::bind::{arg_bool, arg_i64, arg_str, arg_value, msg, type_mismatch};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use query_builder::model::{Listed, SelectQuery, Source, Stmt, Table};
use query_builder::ops::{Direction, JoinType, Op, OpError, QueryRef};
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
    pub column_fields: Option<TypeIdx>,
    pub dcs_filters: Option<TypeIdx>,
    pub dcs_filter: Option<TypeIdx>,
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
            column_fields: f("QuerySchemaColumnFields"),
            dcs_filters: f("QuerySchemaDataCompositionFilterExpressions"),
            dcs_filter: f("QuerySchemaDataCompositionFilterExpression"),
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
    ColumnFields(QueryRef, usize),
    Order(QueryRef),
    OrderItem(QueryRef, usize),
    ForUpdate(QueryRef, usize),
    DcsFilters(QueryRef, usize),
    DcsFilter(Rc<FilterCell>),
    Gone,
}

#[derive(Clone)]
pub(crate) struct Node {
    state: Rc<State>,
    kind: Kind,
    since: usize,
}

pub(crate) fn new_schema(source: Arc<dyn QuerySchemaSource>) -> Value {
    Value::Object(Rc::new(Node {
        state: State::new(source),
        kind: Kind::Schema,
        since: 0,
    }))
}

const DROP_PLACEHOLDER: &str = "ВременнаяТаблица";

fn value_mismatch(param: u32) -> HostError {
    let mut e = HostError::key(msg::VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: msg::VALUE_MISMATCH,
        args: vec![param.to_string()],
        suffix: String::new(),
    });
    e
}

pub(super) fn range() -> HostError {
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

fn leads_with(e: &ast::Expr, key: &str) -> bool {
    match &e.kind {
        ast::ExprKind::Path(p) => p.parts.first().is_some_and(|f| fold_name(&f.text) == key),
        ast::ExprKind::Paren(x) => leads_with(x, key),
        _ => false,
    }
}

const MAX_NESTED: usize = 100;

fn nested_levels(batch: &[Stmt]) -> usize {
    let mut most = 0;
    let mut stack: Vec<(&SelectQuery, usize)> = batch
        .iter()
        .filter_map(|s| match s {
            Stmt::Select(q) => Some((q, 0)),
            Stmt::Drop(_) => None,
        })
        .collect();
    while let Some((q, level)) = stack.pop() {
        most = most.max(level);
        let mut sources: Vec<&Source> = q.operators.iter().flat_map(|o| &o.sources).collect();
        while let Some(s) = sources.pop() {
            sources.extend(s.joins.iter().map(|j| &j.right));
            if let Table::Subquery(inner) = &s.table {
                stack.push((inner, level + 1));
            }
        }
    }
    most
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

fn node_of(v: &Value) -> Option<Node> {
    Some(v.as_object()?.as_any().downcast_ref::<Node>()?.current())
}

impl Node {
    fn child(&self, kind: Kind) -> Value {
        Value::Object(Rc::new(Node {
            state: self.state.clone(),
            kind,
            since: self.state.now(),
        }))
    }

    fn current(&self) -> Node {
        let mut n = self.clone();
        n.since = self.state.now();
        let here = match &mut n.kind {
            Kind::Schema | Kind::Batch | Kind::Gone => true,
            Kind::Source(c) | Kind::Table(c) | Kind::Joins(c) | Kind::Join(c, ..) => !c.is_gone(),
            Kind::DcsFilter(c) => !c.is_gone(),
            kind => self.state.since(self.since, |c| match kind {
                Kind::Drop(stmt) => {
                    let mut q = stmt_ref(*stmt);
                    let here = c.query(&mut q);
                    *stmt = q.stmt;
                    here
                }
                Kind::Select(q) | Kind::Operators(q) | Kind::Columns(q) | Kind::Order(q) => {
                    c.query(q)
                }
                Kind::Operator(q, op)
                | Kind::Sources(q, op)
                | Kind::Expressions(q, op, _)
                | Kind::ForUpdate(q, op)
                | Kind::DcsFilters(q, op) => c.operator(q, op),
                Kind::Column(q, i) | Kind::ColumnFields(q, i) => c.column(q, i),
                Kind::OrderItem(q, i) => c.order(q, i),
                _ => true,
            }),
        };
        if !here {
            n.kind = Kind::Gone;
        }
        n
    }

    fn now(&self) -> CallResult<Node> {
        let n = self.current();
        if matches!(n.kind, Kind::Gone) {
            return Err(ni(self.type_name(), "обращение к удалённому элементу"));
        }
        Ok(n)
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
                    let sq = view::select_query(&m, &c.q()).ok()?;
                    let op = sq.operators.get(c.op())?;
                    let s = find(&op.sources, &c.name.borrow())?;
                    Some(match &s.table {
                        Table::Subquery(_) => t.nested,
                        Table::Param(_) => t.temp,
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
            Kind::ColumnFields(..) => t.column_fields,
            Kind::DcsFilters(..) => t.dcs_filters,
            Kind::DcsFilter(_) => t.dcs_filter,
            Kind::Gone => None,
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
                let rights = self.query(&c.q(), |sq| {
                    let o = sq.operators.get(c.op())?;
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
                        let cell = self.state.alias(&c.q(), c.op(), r);
                        (0..*n).map(move |k| (cell.clone(), k))
                    })
                    .map(|(cell, k)| self.child(Kind::Join(c.clone(), cell, k)))
                    .collect())
            }
            Kind::Expressions(q, op, list) => {
                let rows = self.read(|m| {
                    let o = view::select_query(m, q).ok()?.operators.get(*op)?;
                    let script = m.script;
                    Some(query_syntax::with_deep_stack(m.max_depth, || match list {
                        List::Fields => o
                            .listed()
                            .iter()
                            .filter_map(|l| {
                                let (it, column) = match l {
                                    Listed::Column(c) => (o.fields.get(*c)?, Some(*c)),
                                    Listed::Displaced(it) => (it, None),
                                };
                                let agg =
                                    matches!(&it.kind, ast::ItemKind::Expr(e) if has_aggregate(e));
                                Some((view::item_text(it, script), Some(agg), column))
                            })
                            .collect::<Vec<_>>(),
                        List::Filter => o
                            .filter
                            .iter()
                            .chain(&o.having)
                            .map(|e| {
                                let mut text = view::expr_text(e, script);
                                if is_or(e) && !text.starts_with('(') {
                                    text = format!("({text})");
                                }
                                (text, Some(has_aggregate(e)), None)
                            })
                            .collect(),
                        List::Group => view::group_texts(o.group.as_ref(), script)
                            .into_iter()
                            .map(|(_, text)| (text, None, None))
                            .collect(),
                    }))
                })?;
                Ok(rows
                    .into_iter()
                    .map(|(text, agg, column)| {
                        let place =
                            (*list == List::Fields).then(|| self.field_place(q, *op, column));
                        QueryExpression::placed(&text, agg, place)
                    })
                    .collect())
            }
            Kind::Columns(q) => {
                let n = self.query(q, |sq| Some(sq.operators.first()?.fields.len()))?;
                Ok((0..n)
                    .map(|i| self.child(Kind::Column(q.clone(), i)))
                    .collect())
            }
            Kind::ColumnFields(q, i) => self.column_fields(q, *i),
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
            Kind::DcsFilters(q, op) => {
                let n = self.query(q, |sq| Some(filter::items(sq.operators.get(*op)?).count()))?;
                Ok((0..n)
                    .map(|i| self.child(Kind::DcsFilter(self.state.filter_cell(q, *op, i))))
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
                | Kind::DcsFilters(..)
                | Kind::ColumnFields(..)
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
        if let (Kind::Expressions(_, _, List::Fields) | Kind::ColumnFields(..), Value::Object(o)) =
            (&self.kind, &v)
            && let Some(p) = o
                .as_any()
                .downcast_ref::<QueryExpression>()
                .and_then(QueryExpression::place)
        {
            let pos = if Rc::ptr_eq(&p.state, &self.state) {
                self.field_index(p)?
            } else {
                None
            };
            return Ok(Value::from(
                pos.and_then(|p| i64::try_from(p).ok()).unwrap_or(-1),
            ));
        }
        if let Kind::DcsFilters(q, op) = &self.kind {
            let n = node_of(&v);
            let at = match n.as_ref().map(|n| &n.kind) {
                Some(Kind::DcsFilter(c)) => match &*c.place.borrow() {
                    Place::At(i) if c.is(q, *op) => i64::try_from(*i).ok(),
                    _ => None,
                },
                Some(Kind::Gone) => None,
                _ => return Err(type_mismatch(1).into()),
            };
            let here = n.is_some_and(|n| self.same_state(&n));
            return Ok(Value::from(at.filter(|_| here).unwrap_or(-1)));
        }
        let items = self.items()?;
        let pos = match node_of(&v) {
            Some(n) if self.same_state(&n) => items
                .iter()
                .position(|it| node_of(it).is_some_and(|x| x.same_place(&n))),
            _ => None,
        };
        Ok(Value::from(
            pos.and_then(|p| i64::try_from(p).ok()).unwrap_or(-1),
        ))
    }

    fn order_of(&self, q: &QueryRef, text: &str) -> CallResult<Option<usize>> {
        let mode = self.read(|m| Some(m.mode))?;
        let Ok(tree) = query_syntax::parse_expr(text, mode) else {
            return Ok(None);
        };
        self.read(|m| {
            let sq = view::select_query(m, q).ok()?;
            let depth = m.max_depth.max(tree.max_depth);
            Some(query_syntax::with_deep_stack(depth, || {
                let key = |e: &ast::Expr| fold_name(&view::expr_text(e, m.script));
                let want = key(&tree.expr);
                sq.order.iter().position(|o| key(&o.expr) == want)
            }))
        })
    }

    fn check_renamed(&self, q: &QueryRef, column: usize, to: &str) -> CallResult<()> {
        let old = self
            .view(q, 0)?
            .tabs
            .fields
            .get(column)
            .and_then(|f| f.alias.clone());
        let Some(key) = old.map(|o| fold_name(&o)).filter(|o| *o != fold_name(to)) else {
            return Ok(());
        };
        let named = self.read(|m| {
            let sq = view::select_query(m, q).ok()?;
            Some(query_syntax::with_deep_stack(m.max_depth, || {
                let is = |a: &Option<ast::Alias>| {
                    a.as_ref().is_some_and(|a| fold_name(&a.name.text) == key)
                };
                let totals = sq.totals.as_ref().is_some_and(|t| {
                    t.items.iter().any(|i| is(&i.alias))
                        || t.points.iter().any(|p| match p {
                            ast::ControlPoint::Overall(_) => false,
                            ast::ControlPoint::Field { expr, alias, .. } => {
                                is(alias) || leads_with(expr, &key)
                            }
                        })
                });
                let blocks = sq
                    .dcs
                    .iter()
                    .chain(sq.operators.iter().flat_map(|o| &o.dcs))
                    .filter_map(|b| match &b.kind {
                        ast::DcsKind::Select(l)
                        | ast::DcsKind::OrderBy(l)
                        | ast::DcsKind::GroupBy(l)
                        | ast::DcsKind::Totals(l) => Some(l),
                        ast::DcsKind::Where(_) | ast::DcsKind::Characteristics(_) => None,
                    })
                    .flat_map(|l| &l.items)
                    .any(|i| is(&i.alias) || leads_with(&i.expr, &key));
                totals || blocks
            }))
        })?;
        if named {
            return Err(ni(
                self.type_name(),
                "Псевдоним: колонка названа в контрольной точке итогов или в блоке {…}",
            ));
        }
        Ok(())
    }

    fn field_index(&self, p: &FieldPlace) -> CallResult<Option<usize>> {
        let (q, op, column) = match p.now() {
            FieldAt::Column(q, op, column) => (q, op, column),
            FieldAt::Gone => return Ok(None),
            FieldAt::Displaced => {
                return Err(ni(
                    self.type_name(),
                    "Индекс: поле, место которого в колонке заняло другое",
                ));
            }
        };
        match &self.kind {
            Kind::Expressions(at, oi, _) if *at == q && *oi == op => self.query(&q, |sq| {
                let listed = sq.operators.get(op)?.listed();
                Some(listed.iter().position(|l| *l == Listed::Column(column)))
            }),
            Kind::ColumnFields(at, i) if *at == q && *i == column => Ok(Some(op)),
            _ => Ok(None),
        }
    }

    fn same_place(&self, o: &Node) -> bool {
        let alias_eq = |a: &AliasCell, b: &AliasCell| {
            b.is(&a.q(), a.op()) && fold_name(&a.name.borrow()) == fold_name(&b.name.borrow())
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

    fn column_fields(&self, q: &QueryRef, i: usize) -> CallResult<Vec<Value>> {
        let depth = self.read(|m| Some(m.max_depth))?;
        let marks = self.query(q, |sq| {
            sq.operators
                .iter()
                .map(|o| {
                    let it = o.fields.get(i)?;
                    Some(match &it.kind {
                        ast::ItemKind::Expr(e) => {
                            let agg = query_syntax::with_deep_stack(depth, || has_aggregate(e));
                            Some((o.sets(i), agg))
                        }
                        _ => None,
                    })
                })
                .collect::<Option<Vec<_>>>()
        })?;
        let mut out = Vec::with_capacity(marks.len());
        for (op, mark) in marks.into_iter().enumerate() {
            let (set, aggregate) =
                mark.ok_or_else(|| ni("КолонкаСхемыЗапроса", "Поля: вложенная таблица"))?;
            out.push(if set {
                QueryExpression::placed(
                    &self.field_text(q, op, i)?,
                    Some(aggregate),
                    Some(self.field_place(q, op, Some(i))),
                )
            } else {
                Value::Undefined
            });
        }
        Ok(out)
    }

    fn set_column_field(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let Kind::ColumnFields(q, column) = &self.kind else {
            return Err(ni(self.type_name(), "Set"));
        };
        let number = arg_value(ex, args.first())?;
        if !matches!(number, Value::Number(_)) {
            return Err(type_mismatch(1).into());
        }
        let number = arg_i64(ex, Some(&Arg::Val(number)), 1)?;
        let (mut from, mut expr) = (None, None);
        match arg_value(ex, args.get(1))? {
            Value::Undefined => {}
            Value::Object(o) => {
                let Some(e) = o.as_any().downcast_ref::<QueryExpression>() else {
                    return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into());
                };
                if let Some(p) = e.place() {
                    let own = Rc::ptr_eq(&p.state, &self.state);
                    match p.now() {
                        FieldAt::Column(of, op, c)
                            if own && of == *q && i64::try_from(op) == Ok(number) =>
                        {
                            from = Some(c);
                        }
                        FieldAt::Column(of, op, c) => expr = Some(p.state.field_text(&of, op, c)?),
                        FieldAt::Displaced => {
                            return Err(ni(
                                self.type_name(),
                                "Установить: поле, место которого в колонке заняло другое",
                            ));
                        }
                        FieldAt::Gone => expr = Some(e.text()),
                    }
                }
            }
            _ => return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()),
        }
        let Some(op) = usize::try_from(number)
            .ok()
            .filter(|n| self.items().is_ok_and(|l| *n < l.len()))
        else {
            return Ok(Value::Undefined);
        };
        let set = Op::SetCell {
            q: top(q),
            op,
            column: *column,
            from,
            expr: expr.clone(),
        };
        self.apply(ex, set, expr.as_deref())?;
        Ok(Value::Undefined)
    }

    fn field_text(&self, q: &QueryRef, op: usize, column: usize) -> CallResult<String> {
        self.state.field_text(q, op, column)
    }

    fn field_place(&self, q: &QueryRef, op: usize, column: Option<usize>) -> FieldPlace {
        FieldPlace {
            state: self.state.clone(),
            query: q.clone(),
            op,
            column,
            since: self.state.now(),
        }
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
        if matches!(self.kind, Kind::ColumnFields(..)) {
            return match name {
                "Count" => self.count(),
                "Get" => {
                    let v = arg_value(ex, args.first())?;
                    if !matches!(v, Value::Number(_)) {
                        return Err(type_mismatch(1).into());
                    }
                    let i = usize::try_from(arg_i64(ex, Some(&Arg::Val(v)), 1)?).ok();
                    Ok(i.and_then(|i| self.items().ok()?.into_iter().nth(i))
                        .unwrap_or_default())
                }
                "IndexOf" => self.index_of(ex, args.first()),
                "Set" => self.set_column_field(ex, args),
                _ => Err(ni(self.type_name(), name)),
            };
        }
        match name {
            "Count" => return self.count(),
            "Get" if matches!(self.kind, Kind::DcsFilters(..)) => {
                let i = index_arg(ex, args.first(), 1)?;
                return Ok(self.items()?.into_iter().nth(i).unwrap_or(Value::Undefined));
            }
            "Get" => return self.get_item(ex, args.first()),
            "IndexOf" => return self.index_of(ex, args.first()),
            _ => {}
        }
        match (&self.kind, name) {
            (
                Kind::Sources(..)
                | Kind::Joins(_)
                | Kind::Expressions(_, _, List::Filter | List::Group)
                | Kind::Columns(_)
                | Kind::Order(_),
                "Clear",
            ) => {
                let mut left = self.items()?.len();
                while left > 0 {
                    self.call_collection(ex, "Delete", &mut [Arg::Val(Value::from(0i64))])?;
                    let now = self.items()?.len();
                    if now >= left {
                        return Err(ni(self.type_name(), "Очистить: поле выборки без агрегата"));
                    }
                    left = now;
                }
                if let Kind::Sources(q, op) = &self.kind {
                    let filter = Node {
                        kind: Kind::Expressions(q.clone(), *op, List::Filter),
                        ..self.clone()
                    };
                    for _ in 0..filter.items()?.len() {
                        let first = Op::RemoveCondition {
                            q: top(q),
                            op: *op,
                            index: 0,
                        };
                        self.apply(ex, first, None)?;
                    }
                    self.apply(ex, Op::ClearFields { q: top(q), op: *op }, None)?;
                }
                if let Kind::Columns(q) = &self.kind {
                    let operators = Node {
                        kind: Kind::Operators(q.clone()),
                        ..self.clone()
                    };
                    for op in 0..operators.items()?.len() {
                        self.apply(ex, Op::ClearFields { q: top(q), op }, None)?;
                    }
                }
                Ok(Value::Undefined)
            }
            (Kind::Batch, "Clear") => {
                let old = self.items()?.len();
                self.apply(ex, Op::AddSelect { at: None }, None)?;
                for _ in 0..old {
                    self.apply(ex, Op::RemoveStmt { stmt: 0 }, None)?;
                }
                Ok(Value::Undefined)
            }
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
                let source = match args.first() {
                    None => Value::Undefined,
                    Some(a) => arg_value(ex, Some(a))?,
                };
                match (&source, node_of(&source)) {
                    (_, Some(n)) if matches!(n.kind, Kind::Gone) => {
                        return Err(ni(self.type_name(), "Добавить: удалённый оператор"));
                    }
                    (Value::Undefined, _) => {
                        self.apply(ex, Op::AddOperator { q: top(q) }, None)?;
                    }
                    (_, Some(n)) if matches!(n.kind, Kind::Operator(..)) => {
                        if let Kind::Operator(from, op) = &n.kind {
                            self.state
                                .copy_operator(ex, &top(q), &n.state, &top(from), *op)?;
                        }
                    }
                    _ => return Err(type_mismatch(1).into()),
                }
                self.items()?.pop().ok_or_else(|| range().into())
            }
            (Kind::Operators(q), "Clear") => {
                if self.items()?.len() > 1 {
                    self.apply(ex, Op::KeepLastOperator { q: top(q) }, None)?;
                }
                Ok(Value::Undefined)
            }
            (Kind::Operators(q), "Move" | "MoveTo") => {
                let i = self.element_index(ex, args.first(), 1)?;
                let to = if name == "Move" {
                    let off = arg_i64(ex, args.get(1), 2)?;
                    i64::try_from(i)
                        .ok()
                        .and_then(|i| i.checked_add(off))
                        .and_then(|t| usize::try_from(t).ok())
                        .ok_or_else(|| value_mismatch(2))?
                } else {
                    index_arg(ex, args.get(1), 2)?
                };
                if to >= self.items()?.len() {
                    return Err(value_mismatch(2).into());
                }
                self.apply(
                    ex,
                    Op::MoveOperator {
                        q: top(q),
                        op: i,
                        to,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::Operators(q), "Delete") => {
                let i = self.element_index(ex, args.first(), 1)?;
                let n = self.items()?.len();
                if n == 1 || i >= n {
                    return Ok(Value::Undefined);
                }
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
                        if i >= items.len() {
                            return Ok(Value::Undefined);
                        }
                        match items.get(i).and_then(node_of).map(|n| n.kind) {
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
                let right = match (&v, node_of(&v).map(|n| n.kind)) {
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
                        q: c.q(),
                        op: c.op(),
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
                let right = match items.get(i).and_then(node_of).map(|n| n.kind) {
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
                        q: c.q(),
                        op: c.op(),
                        right,
                    },
                    None,
                )?;
                Ok(Value::Undefined)
            }
            (Kind::Expressions(q, op, list), "Add") => {
                if *list == List::Fields
                    && let Value::Object(o) = arg_value(ex, args.first())?
                    && o.as_any().is::<QueryExpression>()
                {
                    return Err(type_mismatch(1).into());
                }
                let text = arg_text(ex, args.first(), 1)?;
                let column = match (list, args.get(1)) {
                    (_, None | Some(Arg::Omitted)) => None,
                    (List::Fields, Some(a)) => {
                        let v = arg_value(ex, Some(a))?;
                        if !matches!(v, Value::Number(_)) {
                            return Err(type_mismatch(2).into());
                        }
                        match arg_i64(ex, Some(&Arg::Val(v)), 2)? {
                            -1 => None,
                            n => Some(usize::try_from(n).map_err(|_| {
                                ni("ВыраженияСхемыЗапроса", "Добавить: номер колонки меньше -1")
                            })?),
                        }
                    }
                    _ => return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").into()),
                };
                let (qr, q, op) = (q, top(q), *op);
                let o = match list {
                    List::Fields => Op::AddField {
                        q,
                        op,
                        expr: text.clone(),
                        alias: None,
                        column,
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
                if *list != List::Fields {
                    return Ok(Value::Undefined);
                }
                let column =
                    self.query(qr, |sq| match sq.operators.get(op)?.listed().last()? {
                        Listed::Column(c) => Some(*c),
                        Listed::Displaced(_) => None,
                    })?;
                Ok(QueryExpression::placed(
                    &self.field_text(qr, op, column)?,
                    None,
                    Some(self.field_place(qr, op, Some(column))),
                ))
            }
            (Kind::Expressions(q, op, list), "Set") => {
                let i = index_arg(ex, args.first(), 1)?;
                let text = arg_text(ex, args.get(1), 2)?;
                let (q, op) = (top(q), *op);
                let o = match list {
                    List::Fields => Op::SetListed {
                        q,
                        op,
                        index: i,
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
                if *list == List::Fields && i >= self.items()?.len() {
                    return Ok(Value::Undefined);
                }
                let (q, op) = (top(q), *op);
                let o = match list {
                    List::Fields => Op::RemoveListed { q, op, index: i },
                    List::Filter => Op::RemoveCondition { q, op, index: i },
                    List::Group => Op::RemoveGroup { q, op, index: i },
                };
                self.apply(ex, o, None)?;
                Ok(Value::Undefined)
            }
            (Kind::Expressions(q, op, List::Fields), "Clear") => {
                self.apply(ex, Op::ClearFields { q: top(q), op: *op }, None)?;
                Ok(Value::Undefined)
            }
            (Kind::DcsFilters(q, op), "Add") => self.add_dcs_filter(ex, q, *op, args),
            (Kind::DcsFilters(q, op), "Delete") => {
                let i = index_arg(ex, args.first(), 1)?;
                self.state.remove_filter_item(q, *op, i)?;
                Ok(Value::Undefined)
            }
            (Kind::DcsFilters(q, op), "Clear") => {
                for _ in 0..self.items()?.len() {
                    self.state.remove_filter_item(q, *op, 0)?;
                }
                Ok(Value::Undefined)
            }
            (Kind::DcsFilters(..), "Find") => {
                let v = arg_value(ex, args.first())?;
                if !matches!(v, Value::String(_)) {
                    return Err(type_mismatch(1).into());
                }
                let sought = arg_str(ex, Some(&Arg::Val(v)))?.to_string_lossy();
                let (mode, script) = self.read(|m| Some((m.mode, m.script)))?;
                let Ok(tree) = query_syntax::parse_expr(&sought, mode) else {
                    return Ok(Value::Undefined);
                };
                let depth = tree.max_depth;
                let want = query_syntax::with_deep_stack(depth, move || {
                    let it = filter::item(tree.expr.clone(), false, None);
                    drop(tree);
                    fold_name(&filter::text(&it, script, depth))
                });
                for it in self.items()? {
                    if let Some(Kind::DcsFilter(c)) = node_of(&it).map(|n| n.kind)
                        && fold_name(&self.state.filter_item(&c, filter::text)?) == want
                    {
                        return Ok(it);
                    }
                }
                Ok(Value::Undefined)
            }
            (Kind::Columns(q), "Find") => {
                if let Value::Object(o) = arg_value(ex, args.first())?
                    && let Some(e) = o.as_any().downcast_ref::<QueryExpression>()
                {
                    let at = e
                        .place()
                        .filter(|p| Rc::ptr_eq(&p.state, &self.state))
                        .map(FieldPlace::now);
                    let column = match at {
                        Some(FieldAt::Column(of, _, i)) => (of == *q).then_some(i),
                        Some(FieldAt::Displaced) => {
                            return Err(ni(
                                self.type_name(),
                                "Найти: поле, место которого в колонке заняло другое",
                            ));
                        }
                        Some(FieldAt::Gone) | None => None,
                    };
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
                let before = self.query(q, |sq| Some(sq.order.len()))?;
                self.apply(
                    ex,
                    Op::AddOrder {
                        q: top(q),
                        expr: text.clone(),
                        dir: None,
                    },
                    Some(&text),
                )?;
                let after = self.query(q, |sq| Some(sq.order.len()))?;
                let at = if after > before {
                    after.checked_sub(1)
                } else {
                    self.order_of(q, &text)?
                };
                let at = at.ok_or_else(|| {
                    ni(
                        self.type_name(),
                        "Добавить: элемент порядка с этим выражением не найден",
                    )
                })?;
                Ok(self.child(Kind::OrderItem(q.clone(), at)))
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

    fn add_dcs_filter(
        &self,
        ex: &mut Execution,
        q: &QueryRef,
        op: usize,
        args: &mut [Arg],
    ) -> CallResult<Value> {
        let text = arg_text(ex, args.first(), 1)?;
        if text.is_empty() {
            return Ok(Value::Undefined);
        }
        let mode = self.read(|m| Some(m.mode))?;
        let script = self.read(|m| Some(m.script))?;
        let mut tree = query_syntax::parse_expr(&text, mode)
            .map_err(|e| super::op_error(ex, OpError::Expr(e), Some(&text), script))?;
        let added = tree.max_depth;
        let null = ast::Expr {
            kind: ast::ExprKind::Lit(ast::Lit::Null),
            span: query_syntax::Span { start: 0, end: 0 },
        };
        let e = std::mem::replace(&mut tree.expr, null);
        let e = query_syntax::with_deep_stack(added, || filter::without_aggregate(e));
        if let ast::ExprKind::Path(p) = &e.kind
            && let [one] = p.parts.as_slice()
            && self.query(q, |sq| {
                let key = fold_name(&one.text);
                Some(sq.names.iter().flatten().any(|n| fold_name(n) == key))
            })?
        {
            return Err(ni(self.type_name(), "Добавить: имя колонки запроса"));
        }
        let star = self.state.is_reference(ex, q, op, &e, &text)?;
        let i = self.query(q, |sq| Some(filter::items(sq.operators.get(op)?).count()))?;
        {
            let mut m = self
                .state
                .model
                .try_borrow_mut()
                .map_err(|_| super::busy())?;
            m.max_depth = m.max_depth.max(added);
            let o = query_builder::ops::operator_mut(&mut m, q, op).map_err(|_| range())?;
            let name = filter::new_name(o, &e, script);
            filter::push(o, filter::item(e, star, name));
        }
        Ok(self.child(Kind::DcsFilter(self.state.filter_cell(q, op, i))))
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
        let temp = matches!(&first, Value::Type(ty) if Some(*ty) == t.temp.map(TypeId::of_catalog));
        if !temp && args.get(2).is_some_and(|a| !matches!(a, Arg::Omitted)) {
            return Err(ni("ИсточникиСхемыЗапроса", "Добавить: третий параметр"));
        }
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
            (Kind::Operator(q, op), "DataCompositionFilterExpressions") => {
                Ok(self.child(Kind::DcsFilters(q.clone(), *op)))
            }
            (Kind::DcsFilter(c), "Expression") => {
                let text = self.state.filter_item(c, filter::text)?;
                Ok(QueryExpression::value(&text, None))
            }
            (Kind::DcsFilter(c), "Alias") => {
                let name = self.state.filter_item(c, |it, _, _| {
                    it.alias.as_ref().map(|a| a.name.text.to_string())
                })?;
                Ok(Value::from(name.unwrap_or_default().as_str()))
            }
            (Kind::DcsFilter(c), "UseAttributes") => Ok(Value::Bool(
                self.state.filter_item(c, |it, _, _| it.star.is_some())?,
            )),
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
                let a = self.query(&c.q(), |sq| {
                    find(&sq.operators.get(c.op())?.sources, &c.name.borrow()).map(shown_alias)
                })?;
                Ok(Value::from(a.as_str()))
            }
            (Kind::Table(c), "TableName") => {
                let t = self.query(&c.q(), |sq| {
                    match &find(&sq.operators.get(c.op())?.sources, &c.name.borrow())?.table {
                        Table::Named { path, .. } => Some(path_text(path)),
                        Table::Param(p) => Some(format!("&{}", p.name.text)),
                        Table::Subquery(_) => None,
                    }
                })?;
                Ok(Value::from(t.as_str()))
            }
            (Kind::Table(c), "AvailableFields") => {
                let table = self.query(&c.q(), |sq| {
                    let source = find(&sq.operators.get(c.op())?.sources, &c.name.borrow())?;
                    match &source.table {
                        Table::Named { path, args: None } => {
                            Some(Some((path_text(path), shown_alias(source).to_string())))
                        }
                        _ => Some(None),
                    }
                })?;
                let fields = match table {
                    Some((table, alias)) => super::available::source_fields(
                        ex,
                        &self.state,
                        c.q().stmt,
                        &table,
                        &alias,
                    )?,
                    None => None,
                };
                fields.ok_or_else(|| ni(self.type_name(), name))
            }
            (Kind::Table(c), "Query") => {
                let mut q = c.q();
                q.nested.push((c.op(), c.name.borrow().clone()));
                self.query(&q, |_| Some(()))?;
                Ok(self.child(Kind::Select(q)))
            }
            (Kind::Join(l, r, _), "RequiredJoin") => {
                let optional = self.query(&l.q(), |sq| {
                    let s = find(&sq.operators.get(l.op())?.sources, &l.name.borrow())?;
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
                let text = self.read(|m| {
                    let sq = view::select_query(m, &l.q()).ok()?;
                    let left = find(&sq.operators.get(l.op())?.sources, &l.name.borrow())?;
                    let rk = fold_name(&r.name.borrow());
                    let join = left
                        .joins
                        .iter()
                        .find(|j| fold_name(&shown_alias(&j.right)) == rk)?;
                    Some(query_syntax::with_deep_stack(m.max_depth, || {
                        join.on
                            .get(*k)
                            .map(|c| view::expr_text(&c.expr, m.script))
                            .unwrap_or_default()
                    }))
                })?;
                Ok(QueryExpression::value(&text, None))
            }
            (Kind::Join(l, r, _), "JoinType") => {
                let kind = self.query(&l.q(), |sq| {
                    let s = find(&sq.operators.get(l.op())?.sources, &l.name.borrow())?;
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
            (Kind::Column(q, i), "Fields") => Ok(self.child(Kind::ColumnFields(q.clone(), *i))),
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
                let text = self.read(|m| {
                    let it = view::select_query(m, q).ok()?.order.get(*i)?;
                    Some(query_syntax::with_deep_stack(m.max_depth, || {
                        view::expr_text(&it.expr, m.script)
                    }))
                })?;
                Ok(QueryExpression::value(&text, None))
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
                        q: c.q(),
                        op: c.op(),
                        alias: from.clone(),
                        to: to.clone(),
                    },
                    None,
                )?;
                self.state.renamed(&c.q(), c.op(), &from, &to);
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
                        q: l.q(),
                        op: l.op(),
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
                        q: l.q(),
                        op: l.op(),
                        right: r.name.borrow().clone(),
                        kind: Some(kind),
                        on: None,
                    },
                    None,
                )
            }
            (Kind::DcsFilter(c), "Alias") => {
                let Value::String(name) = &v else {
                    return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into());
                };
                let name = name.to_string_lossy();
                self.state.edit_filter_item(c, |it| {
                    it.alias = (!name.is_empty()).then(|| filter::alias_of(name));
                })
            }
            (Kind::DcsFilter(c), "UseAttributes") => {
                let mut on = arg_bool(ex, Some(&arg))?;
                if on {
                    let (e, text) = self.state.filter_item(c, |it, script, depth| {
                        (it.expr.clone(), filter::text(it, script, depth))
                    })?;
                    on = self.state.is_reference(ex, &c.q(), c.op(), &e, &text)?;
                }
                self.state.edit_filter_item(c, |it| {
                    it.star = on.then_some(query_syntax::Span { start: 0, end: 0 });
                })
            }
            (Kind::Column(q, i), "Alias") => {
                let alias = arg_str(ex, Some(&arg))?.to_string_lossy();
                self.check_renamed(q, *i, &alias)?;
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
                            unlinked: Default::default(),
                        };
                        one.to_text()
                    }))
                })?;
                Ok(Value::from(text.as_str()))
            }
            "SetQueryText" => {
                let text = arg_str(ex, args.first())?.to_string_lossy();
                let mode = self.read(|m| Some(m.mode))?;
                let parsed = query_builder::parse(&text, mode).ok();
                if let Some(p) = &parsed
                    && q.nested.len() + nested_levels(&p.batch) > MAX_NESTED
                {
                    return Err(ni(
                        "ЗапросВыбораСхемыЗапроса",
                        "УстановитьТекстЗапроса: вложенность запросов больше 100",
                    ));
                }
                if let Some(p) = &parsed
                    && !matches!(p.batch.as_slice(), [Stmt::Select(_)])
                {
                    return Err(HostError::text(
                        "Ожидается запрос выбора",
                        "Query for selection is expected",
                    )
                    .into());
                }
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
        self.now()?.get_prop(ex, name)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name = self.member_name(m, false);
        if name.is_empty() {
            return Err(self.unavailable(m, false));
        }
        self.now()?.set_prop(ex, name, v)
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let name = self.member_name(m, true);
        if name.is_empty() {
            return Err(self.unavailable(m, true));
        }
        let n = self.now()?;
        match &n.kind {
            Kind::Schema => n.call_schema(ex, name, args),
            Kind::Select(q) => {
                let q = q.clone();
                n.call_select(ex, &q, name, args)
            }
            _ => n.call_collection(ex, name, args),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if !self.is_collection() {
            return Err(HostError::key(msg::INDEX_OFFBOUND).raw().into());
        }
        let n = self.now()?;
        if let (Kind::DcsFilters(..), Value::Number(_)) = (&self.kind, key) {
            let i = arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?;
            return usize::try_from(i)
                .ok()
                .and_then(|i| n.items().ok()?.into_iter().nth(i))
                .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).raw().into());
        }
        if matches!(self.kind, Kind::ColumnFields(..)) {
            let i = match key {
                Value::Number(_) => arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?,
                _ => return Err(ni(self.type_name(), "[ключ не число]")),
            };
            return usize::try_from(i)
                .ok()
                .and_then(|i| n.items().ok()?.into_iter().nth(i))
                .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).raw().into());
        }
        n.get_item(ex, Some(&Arg::Val(key.clone())))
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        if !self.is_collection() {
            return None;
        }
        self.now().ok()?.items().ok().map(|v| v.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.now()?
            .items()?
            .into_iter()
            .nth(i)
            .ok_or_else(|| range().into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}
