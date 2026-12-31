mod available;
mod expr;
mod filter;
mod moves;
mod node;
mod temp;

pub use expr::QueryExpression;
pub(crate) use node::types;

use bsl_vm::{CallResult, Execution, HostError, Registry, TypeImpl, Value};
use query_builder::available::{self as available_tables, TableGroup};
use query_builder::ops::{self, Op, OpError};
use query_builder::{Ctx, OpenError, Schema, Stmt};
use query_ir::NoTempTables;
use query_ir::schema::SchemaOwner;
use query_syntax::{Lang, ParseMode, QueryError, ScriptVariant};
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use moves::Change;

pub trait QuerySchemaSource: Send + Sync {
    fn schema(&self, ex: &mut Execution) -> CallResult<SchemaOwner>;
    fn unlinked(&self, _: &mut Execution) -> CallResult<Arc<HashSet<[u8; 16]>>> {
        Ok(Arc::default())
    }
    fn type_description(&self, _: &mut Execution, _: &query_ir::QType) -> CallResult<Value> {
        Err(node::ni("ДоступноеПолеСхемыЗапроса", "ValueType"))
    }
}

struct HostSchema(Arc<dyn crate::QueryHostProvider>);

impl QuerySchemaSource for HostSchema {
    fn schema(&self, ex: &mut Execution) -> CallResult<SchemaOwner> {
        crate::manager::with_host(ex, &*self.0, |_, host| Ok(host.schema().clone()))
    }
    fn unlinked(&self, ex: &mut Execution) -> CallResult<Arc<HashSet<[u8; 16]>>> {
        crate::manager::with_host(ex, &*self.0, |_, host| Ok(host.several_defined_types()))
    }
    fn type_description(&self, ex: &mut Execution, ty: &query_ir::QType) -> CallResult<Value> {
        crate::manager::with_host(ex, &*self.0, |ex, host| {
            crate::columns::description(ex, host, ty)
        })
    }
}

pub(crate) fn register_with_host(reg: &mut Registry, provider: Arc<dyn crate::QueryHostProvider>) {
    register(reg, Arc::new(HostSchema(provider)));
}

pub fn register(reg: &mut Registry, source: Arc<dyn QuerySchemaSource>) {
    let t = types();
    if let Some(ty) = t.schema {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, _| Ok(node::new_schema(source.clone())))),
            },
        );
    }
    if let Some(ty) = t.expression {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| {
                    expr::QueryExpression::construct(ex, args, ty)
                })),
            },
        );
    }
}

pub(crate) struct AliasCell {
    at: Position,
    pub name: RefCell<String>,
}

impl std::ops::Deref for AliasCell {
    type Target = Position;
    fn deref(&self) -> &Position {
        &self.at
    }
}

pub(crate) struct Position(RefCell<Option<(ops::QueryRef, usize)>>);

impl Position {
    pub(crate) fn new(q: &ops::QueryRef, op: usize) -> Position {
        Position(RefCell::new(Some((q.clone(), op))))
    }

    pub(crate) fn is_gone(&self) -> bool {
        self.0.borrow().is_none()
    }

    pub(crate) fn is(&self, q: &ops::QueryRef, op: usize) -> bool {
        matches!(&*self.0.borrow(), Some((a, i)) if *i == op && moves::same_query(a, q))
    }

    pub(crate) fn q(&self) -> ops::QueryRef {
        self.0.borrow().as_ref().map_or(
            ops::QueryRef {
                stmt: usize::MAX,
                nested: Vec::new(),
            },
            |(q, _)| q.clone(),
        )
    }

    pub(crate) fn op(&self) -> usize {
        self.0.borrow().as_ref().map_or(usize::MAX, |(_, op)| *op)
    }

    fn follow(&self, c: &Change) {
        let mut at = self.0.borrow_mut();
        if let Some((q, op)) = at.as_mut()
            && !c.operator(q, op)
        {
            *at = None;
        }
    }
}

pub(crate) struct State {
    source: Arc<dyn QuerySchemaSource>,
    owner: RefCell<Option<SchemaOwner>>,
    pub model: RefCell<Schema>,
    aliases: RefCell<Vec<Weak<AliasCell>>>,
    changes: RefCell<Vec<Change>>,
    filters: RefCell<Vec<Weak<filter::FilterCell>>>,
    database: RefCell<Option<Rc<Vec<TableGroup>>>>,
    temp: RefCell<temp::Tables>,
}

impl State {
    fn new(source: Arc<dyn QuerySchemaSource>) -> Rc<State> {
        Rc::new(State {
            source,
            owner: RefCell::new(None),
            model: RefCell::new(Schema::new(ParseMode::Query)),
            aliases: RefCell::new(Vec::new()),
            changes: RefCell::new(Vec::new()),
            filters: RefCell::new(Vec::new()),
            database: RefCell::new(None),
            temp: RefCell::default(),
        })
    }

    fn owner(&self, ex: &mut Execution) -> CallResult<SchemaOwner> {
        if let Some(o) = self.owner.borrow().as_ref() {
            return Ok(o.clone());
        }
        let o = self.source.schema(ex)?;
        let unlinked = self.source.unlinked(ex)?;
        {
            let mut m = self.model.borrow_mut();
            m.script = o.as_schema().script();
            m.unlinked = unlinked;
        }
        *self.owner.borrow_mut() = Some(o.clone());
        Ok(o)
    }

    pub(crate) fn field_text(
        &self,
        q: &query_builder::ops::QueryRef,
        op: usize,
        column: usize,
    ) -> CallResult<String> {
        let m = self
            .model
            .try_borrow()
            .map_err(|_| HostError::text("Схема запроса занята", "Query schema is busy"))?;
        let it = query_builder::view::select_query(&m, q)
            .ok()
            .and_then(|sq| sq.operators.get(op)?.fields.get(column))
            .ok_or_else(node::range)?;
        let script = m.script;
        Ok(query_syntax::with_deep_stack(m.max_depth, move || {
            query_builder::view::item_text(it, script)
        }))
    }

    pub(crate) fn apply(&self, ex: &mut Execution, op: &Op, expr: Option<&str>) -> CallResult<()> {
        let owner = self.owner(ex)?;
        let ctx = Ctx {
            schema: owner.as_schema(),
            temp: &NoTempTables,
        };
        let r = {
            let mut m = self.model.try_borrow_mut().map_err(|_| busy())?;
            let changes = moves::changes(&m, op);
            let before = match op {
                Op::SetPlacement { q, table } if q.nested.is_empty() => {
                    let before = m.deep_clone();
                    if !temp::rename(&mut m, q.stmt, table.as_deref()) {
                        return Err(HostError::not_implemented(
                            "СхемаЗапроса",
                            "ТаблицаДляПомещения: имя таблицы, которую создают два запроса пакета",
                        )
                        .into());
                    }
                    Some(before)
                }
                _ => None,
            };
            let done = ops::apply_tracked(&mut m, op, &ctx);
            if let (Err(_), Some(before)) = (&done, before) {
                *m = before;
            }
            done.map(|t| {
                let mut changes = changes;
                if let (Some(q), Some(t)) = (query_of(op), t) {
                    let from = match op {
                        Op::RemoveSource { op, .. } => Some(*op),
                        _ => None,
                    };
                    changes.extend(moves::tracked(q, from, &t));
                }
                changes
            })
        };
        let r = r.map(|changes| self.follow(changes));
        r.map_err(|e| op_error(ex, e, expr, owner.as_schema().script()).into())
    }

    fn follow(&self, changes: Vec<Change>) {
        for c in &changes {
            for a in self.aliases.borrow().iter().filter_map(Weak::upgrade) {
                a.follow(c);
            }
            for f in self.filters.borrow().iter().filter_map(Weak::upgrade) {
                f.follow(c);
            }
        }
        self.changes.borrow_mut().extend(changes);
    }

    pub(crate) fn now(&self) -> usize {
        self.changes.borrow().len()
    }

    pub(crate) fn since(&self, since: usize, step: impl FnMut(&Change) -> bool) -> bool {
        self.changes.borrow().iter().skip(since).all(step)
    }

    pub(crate) fn copy_operator(
        self: &Rc<Self>,
        ex: &mut Execution,
        q: &ops::QueryRef,
        other: &Rc<State>,
        from: &ops::QueryRef,
        op: usize,
    ) -> CallResult<()> {
        let owner = self.owner(ex)?;
        let ctx = Ctx {
            schema: owner.as_schema(),
            temp: &NoTempTables,
        };
        let r = {
            let foreign = if Rc::ptr_eq(self, other) {
                None
            } else {
                Some(other.model.try_borrow().map_err(|_| busy())?)
            };
            let mut m = self.model.try_borrow_mut().map_err(|_| busy())?;
            ops::copy_operator(&mut m, q, foreign.as_deref(), from, op, &ctx)
        };
        let r = r.map(|t| self.follow(t.map_or_else(Vec::new, |t| moves::tracked(q, None, &t))));
        r.map_err(|e| op_error(ex, e, None, owner.as_schema().script()).into())
    }

    pub(crate) fn available(
        &self,
        ex: &mut Execution,
        stmt: usize,
    ) -> CallResult<Rc<Vec<TableGroup>>> {
        let owner = self.owner(ex)?;
        let schema = owner.as_schema();
        let cached = self.database.borrow().clone();
        let database = match cached {
            Some(d) => d,
            None => {
                let d = Rc::new(available_tables::database(schema));
                *self.database.borrow_mut() = Some(d.clone());
                d
            }
        };
        if stmt == 0 {
            return Ok(database);
        }
        let before = {
            let m = self
                .model
                .try_borrow()
                .map_err(|_| HostError::text("Схема запроса занята", "Query schema is busy"))?;
            let mut before = m.deep_clone();
            before.batch.truncate(stmt);
            before
        };
        let made = temp::made(&before, schema, &self.temp.borrow());
        self.temp.borrow_mut().learn(&made);
        let temp = temp::available(&made);
        if temp.is_empty() {
            return Ok(database);
        }
        let mut groups = (*database).clone();
        groups.push(TableGroup {
            presentation: match schema.script() {
                ScriptVariant::Russian => "Временные таблицы",
                ScriptVariant::English => "Temporary tables",
            }
            .to_owned(),
            tables: temp,
        });
        Ok(Rc::new(groups))
    }

    pub(crate) fn set_text(&self, ex: &mut Execution, text: &str) -> CallResult<()> {
        let owner = self.owner(ex)?;
        let ctx = Ctx {
            schema: owner.as_schema(),
            temp: &NoTempTables,
        };
        let mode = self.model.borrow().mode;
        match query_builder::open(text, mode, &ctx) {
            Ok(opened) => {
                let mut temp = temp::Tables::default();
                temp.learn(&temp::of_text(&opened));
                *self.temp.borrow_mut() = temp;
                let mut s = opened.schema;
                s.mode = mode;
                let (script, depth) = (s.script, s.max_depth);
                query_syntax::with_deep_stack(depth, || {
                    for st in &mut s.batch {
                        if let Stmt::Select(q) = st {
                            filter::name_loaded(q, mode, script, depth);
                        }
                    }
                });
                let mut m = self.model.borrow_mut();
                s.unlinked = m.unlinked.clone();
                *m = s;
                Ok(())
            }
            Err(e) => Err(open_error(ex, e, text, owner.as_schema().script()).into()),
        }
    }

    pub(crate) fn is_reference(
        &self,
        ex: &mut Execution,
        q: &ops::QueryRef,
        op: usize,
        e: &query_syntax::ast::Expr,
        text: &str,
    ) -> CallResult<bool> {
        let owner = self.owner(ex)?;
        let ctx = Ctx {
            schema: owner.as_schema(),
            temp: &NoTempTables,
        };
        let range = || HostError::key(bsl_stdlib::bind::msg::RANGE);
        let one = {
            let model = self.model.try_borrow().map_err(|_| busy())?;
            let m: &Schema = &model;
            query_syntax::with_deep_stack(m.max_depth, || {
                let sq = query_builder::view::select_query(m, q).ok()?;
                let sources = sq.operators.get(op)?.sources.clone();
                let field = query_syntax::ast::SelectItem {
                    kind: query_syntax::ast::ItemKind::Expr(e.clone()),
                    alias: None,
                    span: query_syntax::Span { start: 0, end: 0 },
                };
                let mut batch: Vec<Stmt> = m.batch.iter().take(q.stmt).cloned().collect();
                batch.push(Stmt::Select(query_builder::SelectQuery {
                    operators: vec![query_builder::Operator {
                        fields: vec![field],
                        sources,
                        ..query_builder::Operator::empty()
                    }],
                    names: vec![None],
                    ..query_builder::SelectQuery::empty()
                }));
                Some(Schema {
                    batch,
                    mode: m.mode,
                    script: m.script,
                    max_depth: m.max_depth,
                    unlinked: Default::default(),
                })
            })
            .ok_or_else(range)?
        };
        let last = one.batch.len() - 1;
        match query_builder::open(&one.to_text(), one.mode, &ctx) {
            Ok(o) => Ok(query_builder::available::columns(&o, last)
                .first()
                .and_then(|(_, t)| t.as_ref())
                .is_some_and(|t| !t.refs.is_empty())),
            Err(OpenError::Syntax(e) | OpenError::Semantic(e)) => {
                let script = owner.as_schema().script();
                Err(render(ex, &in_expression(e, text), text, script).into())
            }
            Err(OpenError::Shape { what, .. }) => Err(shape_error(what).into()),
        }
    }

    pub(crate) fn alias(&self, q: &ops::QueryRef, op: usize, name: &str) -> Rc<AliasCell> {
        let mut cells = self.aliases.borrow_mut();
        cells.retain(|w| w.strong_count() > 0);
        let key = bsl_prim::fold_name(name);
        for w in cells.iter() {
            if let Some(c) = w.upgrade()
                && c.is(q, op)
                && bsl_prim::fold_name(&c.name.borrow()) == key
            {
                return c;
            }
        }
        let c = Rc::new(AliasCell {
            at: Position::new(q, op),
            name: RefCell::new(name.to_owned()),
        });
        cells.push(Rc::downgrade(&c));
        c
    }

    pub(crate) fn renamed(&self, q: &ops::QueryRef, op: usize, from: &str, to: &str) {
        let key = bsl_prim::fold_name(from);
        for w in self.aliases.borrow().iter() {
            if let Some(c) = w.upgrade()
                && c.is(q, op)
                && bsl_prim::fold_name(&c.name.borrow()) == key
            {
                *c.name.borrow_mut() = to.to_owned();
            }
        }
    }
}

fn query_of(op: &Op) -> Option<&ops::QueryRef> {
    match op {
        Op::AddField { q, .. }
        | Op::RemoveField { q, .. }
        | Op::RemoveListed { q, .. }
        | Op::ClearFields { q, .. }
        | Op::MoveColumn { q, .. }
        | Op::AddOrder { q, .. }
        | Op::RemoveOrder { q, .. }
        | Op::AddOperator { q }
        | Op::RemoveOperator { q, .. }
        | Op::KeepLastOperator { q }
        | Op::RemoveSource { q, .. } => Some(q),
        _ => None,
    }
}

fn busy() -> HostError {
    HostError::text("Схема запроса занята", "Query schema is busy")
}

fn langs(ex: &Execution) -> Lang {
    match ex.lang() {
        bsl_vm::Lang::Ru => Lang::Ru,
        bsl_vm::Lang::En => Lang::En,
    }
}

fn text_error(text: &str) -> HostError {
    let mut e = HostError::text(text, text);
    e.categories = Some(bsl_vm::CategorySet::of(&[bsl_vm::Category::OtherError]));
    e
}

fn render(ex: &Execution, e: &QueryError, text: &str, script: ScriptVariant) -> HostError {
    text_error(&e.render(text, langs(ex), script))
}

fn op_error(ex: &Execution, e: OpError, expr: Option<&str>, script: ScriptVariant) -> HostError {
    let text = expr.unwrap_or("");
    match e {
        OpError::Expr(q) => render(ex, &q, text, script),
        OpError::Semantic(q) => render(ex, &in_expression(q, text), text, script),
        OpError::Shape(s) => shape_error(s),
        OpError::NoItem { .. }
        | OpError::NoStmt(_)
        | OpError::NoOperator(_)
        | OpError::NoSource(_) => HostError::key(bsl_stdlib::bind::msg::RANGE),
        OpError::NotSelect(_) => bsl_stdlib::bind::type_mismatch(1),
        OpError::LastOperator => {
            HostError::not_implemented("ОператорыСхемыЗапроса", "Удалить: последний оператор")
        }
        OpError::AliasTaken(_) => HostError::text(
            "Неверное или повторяющееся имя таблицы.",
            "Invalid or duplicate table name.",
        ),
        OpError::NotRoot(a) | OpError::Cycle(a) => HostError::not_implemented(
            "СоединенияИсточникаЗапросаСхемыЗапроса",
            &format!("Добавить: источник не корневой ({a})"),
        ),
        OpError::Unsupported(what) => HostError::not_implemented("СхемаЗапроса", what),
    }
}

fn in_expression(mut q: QueryError, expr: &str) -> QueryError {
    if expr.is_empty() || expr.contains('\n') {
        q.at = None;
        return q;
    }
    if let Some(at) = q.at.as_mut() {
        let col = at.pos.col.saturating_sub(1).max(1);
        let chars = usize::try_from(col - 1).unwrap_or(usize::MAX);
        let offset = expr
            .char_indices()
            .nth(chars)
            .map_or(expr.len(), |(i, _)| i);
        at.pos.line = 1;
        at.pos.col = col;
        at.offset = u32::try_from(offset).unwrap_or(u32::MAX);
    }
    q
}

fn open_error(ex: &Execution, e: OpenError, text: &str, script: ScriptVariant) -> HostError {
    match e {
        OpenError::Syntax(q) | OpenError::Semantic(q) => render(ex, &q, text, script),
        OpenError::Shape { what, .. } => shape_error(what),
    }
}

fn shape_error(s: query_builder::Shape) -> HostError {
    HostError::not_implemented("СхемаЗапроса", &format!("УстановитьТекстЗапроса: {s:?}"))
}
