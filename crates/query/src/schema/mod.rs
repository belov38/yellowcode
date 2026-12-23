mod available;
mod expr;
mod node;

pub use expr::QueryExpression;
pub(crate) use node::types;

use bsl_vm::{CallResult, Execution, HostError, Registry, TypeImpl};
use query_builder::available::{self as available_tables, TableGroup};
use query_builder::ops::{self, Op, OpError};
use query_builder::{Ctx, OpenError, Schema};
use query_ir::NoTempTables;
use query_ir::schema::SchemaOwner;
use query_syntax::{Lang, ParseMode, QueryError, ScriptVariant};
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

pub trait QuerySchemaSource: Send + Sync {
    fn schema(&self, ex: &mut Execution) -> CallResult<SchemaOwner>;
}

struct HostSchema(Arc<dyn crate::QueryHostProvider>);

impl QuerySchemaSource for HostSchema {
    fn schema(&self, ex: &mut Execution) -> CallResult<SchemaOwner> {
        crate::manager::with_host(ex, &*self.0, |_, host| Ok(host.schema().clone()))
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
    pub q: ops::QueryRef,
    pub op: usize,
    pub name: RefCell<String>,
}

pub(crate) struct State {
    source: Arc<dyn QuerySchemaSource>,
    owner: RefCell<Option<SchemaOwner>>,
    pub model: RefCell<Schema>,
    aliases: RefCell<Vec<Weak<AliasCell>>>,
    database: RefCell<Option<Rc<Vec<TableGroup>>>>,
}

impl State {
    fn new(source: Arc<dyn QuerySchemaSource>) -> Rc<State> {
        Rc::new(State {
            source,
            owner: RefCell::new(None),
            model: RefCell::new(Schema::new(ParseMode::Query)),
            aliases: RefCell::new(Vec::new()),
            database: RefCell::new(None),
        })
    }

    fn owner(&self, ex: &mut Execution) -> CallResult<SchemaOwner> {
        if let Some(o) = self.owner.borrow().as_ref() {
            return Ok(o.clone());
        }
        let o = self.source.schema(ex)?;
        self.model.borrow_mut().script = o.as_schema().script();
        *self.owner.borrow_mut() = Some(o.clone());
        Ok(o)
    }

    pub(crate) fn apply(&self, ex: &mut Execution, op: &Op, expr: Option<&str>) -> CallResult<()> {
        let owner = self.owner(ex)?;
        let ctx = Ctx {
            schema: owner.as_schema(),
            temp: &NoTempTables,
        };
        let r = {
            let mut m = self
                .model
                .try_borrow_mut()
                .map_err(|_| HostError::text("Схема запроса занята", "Query schema is busy"))?;
            ops::apply(&mut m, op, &ctx)
        };
        r.map_err(|e| op_error(ex, e, expr, owner.as_schema().script()).into())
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
        let (text, mode) = {
            let m = self
                .model
                .try_borrow()
                .map_err(|_| HostError::text("Схема запроса занята", "Query schema is busy"))?;
            (m.to_text(), m.mode)
        };
        let ctx = Ctx {
            schema,
            temp: &NoTempTables,
        };
        let temp = match query_builder::open(&text, mode, &ctx) {
            Ok(o) => available_tables::temp_tables(&o, stmt),
            Err(_) => {
                return Err(HostError::not_implemented(
                    "ЗапросВыбораСхемыЗапроса",
                    "ДоступныеТаблицы: незавершённый пакет",
                )
                .into());
            }
        };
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
                let mut s = opened.schema;
                s.mode = mode;
                *self.model.borrow_mut() = s;
                Ok(())
            }
            Err(e) => Err(open_error(ex, e, text, owner.as_schema().script()).into()),
        }
    }

    pub(crate) fn alias(&self, q: &ops::QueryRef, op: usize, name: &str) -> Rc<AliasCell> {
        let mut cells = self.aliases.borrow_mut();
        cells.retain(|w| w.strong_count() > 0);
        let key = bsl_prim::fold_name(name);
        for w in cells.iter() {
            if let Some(c) = w.upgrade()
                && c.q == *q
                && c.op == op
                && bsl_prim::fold_name(&c.name.borrow()) == key
            {
                return c;
            }
        }
        let c = Rc::new(AliasCell {
            q: q.clone(),
            op,
            name: RefCell::new(name.to_owned()),
        });
        cells.push(Rc::downgrade(&c));
        c
    }

    pub(crate) fn renamed(&self, q: &ops::QueryRef, op: usize, from: &str, to: &str) {
        let key = bsl_prim::fold_name(from);
        for w in self.aliases.borrow().iter() {
            if let Some(c) = w.upgrade()
                && c.q == *q
                && c.op == op
                && bsl_prim::fold_name(&c.name.borrow()) == key
            {
                *c.name.borrow_mut() = to.to_owned();
            }
        }
    }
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
