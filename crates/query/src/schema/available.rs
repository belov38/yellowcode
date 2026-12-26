use super::State;
use super::node::{index_arg, ni, types};
use bsl_prim::{Str, fold_name};
use bsl_stdlib::bind::{arg_value, msg, type_mismatch};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use query_builder::available::{AvailableField, AvailableTable, TableGroup};
use query_ir::{QTable, QuerySchema, TableKind};
use std::any::Any;
use std::rc::Rc;

#[derive(Clone)]
enum Kind {
    Groups(Rc<Vec<TableGroup>>),
    Tables(Rc<Vec<TableGroup>>, usize),
    Group(Rc<Vec<TableGroup>>, usize),
    Table(AvailableTable),
    Nested(AvailableTable),
    Fields(Rc<Vec<AvailableField>>, Option<Rc<str>>),
    Field(AvailableField, Option<Rc<str>>),
    NestedField(AvailableField),
}

pub(crate) struct Available {
    state: Rc<State>,
    kind: Kind,
}

pub(crate) fn tables(ex: &mut Execution, state: &Rc<State>, stmt: usize) -> CallResult<Value> {
    let groups = state.available(ex, stmt)?;
    Ok(value(state, Kind::Groups(groups)))
}

pub(crate) fn source_fields(
    ex: &mut Execution,
    state: &Rc<State>,
    stmt: usize,
    table: &str,
    alias: &str,
) -> CallResult<Option<Value>> {
    let groups = state.available(ex, stmt)?;
    let owner = state.owner(ex)?;
    let key = fold_name(table);
    let found = groups
        .iter()
        .rev()
        .find_map(|g| find_in(owner.as_schema(), &g.tables, &key));
    Ok(found.map(|t| {
        value(
            state,
            Kind::Fields(Rc::new(t.fields), Some(Rc::from(alias))),
        )
    }))
}

pub(crate) fn table_name(v: &Value) -> Option<String> {
    match &v.as_object()?.as_any().downcast_ref::<Available>()?.kind {
        Kind::Table(t) => Some(t.name.clone()),
        _ => None,
    }
}

pub(crate) fn field_path(v: &Value) -> Option<String> {
    match &v.as_object()?.as_any().downcast_ref::<Available>()?.kind {
        Kind::Field(f, Some(of)) => Some(format!("{of}.{}", f.name)),
        _ => None,
    }
}

fn value(state: &Rc<State>, kind: Kind) -> Value {
    Value::Object(Rc::new(Available {
        state: state.clone(),
        kind,
    }))
}

fn is_section(schema: &QuerySchema, t: &AvailableTable) -> bool {
    t.id.is_some_and(|id| schema.table(id).kind == TableKind::Tabular)
}

fn named(t: &QTable, key: &str) -> bool {
    fold_name(&t.name_ru) == key || fold_name(&t.name_en) == key
}

fn find_in(schema: &QuerySchema, tables: &[AvailableTable], key: &str) -> Option<AvailableTable> {
    tables.iter().find_map(|t| {
        let here = match t.id {
            Some(id) => named(schema.table(id), key),
            None => fold_name(&t.name) == key,
        };
        if here {
            Some(t.clone())
        } else {
            find_in(schema, &t.children, key)
        }
    })
}

impl Available {
    fn type_idx(&self) -> Option<TypeIdx> {
        let t = types();
        match &self.kind {
            Kind::Groups(_) | Kind::Tables(..) => t.available_tables,
            Kind::Group(..) => t.available_group,
            Kind::Table(_) => t.available_table,
            Kind::Nested(_) | Kind::NestedField(_) => t.available_nested,
            Kind::Fields(..) => t.available_fields,
            Kind::Field(..) => t.available_field,
        }
    }

    fn type_name(&self) -> &'static str {
        self.type_idx().map_or("СхемаЗапроса", |t| {
            platform_catalog::catalog().type_info(t).name_ru.as_str()
        })
    }

    fn name(&self, m: MemberId, method: bool) -> &'static str {
        self.type_idx()
            .map_or("", |t| crate::query_obj::member(t, m, method))
    }

    fn len(&self) -> Option<usize> {
        match &self.kind {
            Kind::Groups(g) => Some(g.len()),
            Kind::Tables(g, i) => g.get(*i).map(|g| g.tables.len()),
            Kind::Fields(f, _) => Some(f.len()),
            _ => None,
        }
    }

    fn item(&self, i: usize) -> Option<Value> {
        let kind = match &self.kind {
            Kind::Groups(g) => (i < g.len()).then(|| Kind::Group(g.clone(), i)),
            Kind::Tables(g, k) => g.get(*k)?.tables.get(i).cloned().map(Kind::Table),
            Kind::Fields(f, of) => f.get(i).cloned().map(|f| field_kind(f, of)),
            _ => None,
        };
        Some(value(&self.state, kind?))
    }

    fn position(&self, v: &Value) -> i64 {
        let other = v
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<Available>());
        match (&self.kind, other.map(|o| &o.kind)) {
            (Kind::Groups(a), Some(Kind::Group(b, i))) if Rc::ptr_eq(a, b) => {
                i64::try_from(*i).unwrap_or(-1)
            }
            _ => -1,
        }
    }

    fn fields_of(&self, t: &AvailableTable) -> Value {
        value(&self.state, Kind::Fields(Rc::new(t.fields.clone()), None))
    }
}

fn field_kind(f: AvailableField, of: &Option<Rc<str>>) -> Kind {
    if f.nested.is_some() {
        Kind::NestedField(f)
    } else {
        Kind::Field(f, of.clone())
    }
}

fn name_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<String> {
    match arg_value(ex, a)? {
        Value::String(s) => Ok(fold_name(&s.to_string_lossy())),
        _ => Err(type_mismatch(1).into()),
    }
}

impl HostObject for Available {
    fn type_id(&self) -> TypeId {
        self.type_idx()
            .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = self.name(m, false);
        match (&self.kind, name) {
            (Kind::Group(g, i), "Presentation") => Ok(Value::from(
                g.get(*i).map_or("", |g| g.presentation.as_str()),
            )),
            (Kind::Group(g, i), "Content") => Ok(value(&self.state, Kind::Tables(g.clone(), *i))),
            (Kind::Table(t) | Kind::Nested(t), "Name") => Ok(Value::from(t.name.as_str())),
            (Kind::Table(t) | Kind::Nested(t), "Fields") => Ok(self.fields_of(t)),
            (Kind::Field(f, _) | Kind::NestedField(f), "Name") => Ok(Value::from(f.name.as_str())),
            (Kind::Field(f, _), "ValueType") => {
                let ty = f.ty.clone().unwrap_or_default();
                self.state.source.type_description(ex, &ty)
            }
            _ => Err(ni(self.type_name(), name)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(ni(self.type_name(), self.name(m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let name = self.name(m, true);
        match (name, &self.kind) {
            ("Count", _) if self.len().is_some() => Ok(Value::from(
                i64::try_from(self.len().unwrap_or(0)).unwrap_or(i64::MAX),
            )),
            ("Get", _) if self.len().is_some() => {
                let i = index_arg(ex, args.first(), 1)?;
                self.item(i)
                    .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).into())
            }
            ("IndexOf", Kind::Groups(_)) => {
                let v = arg_value(ex, args.first())?;
                Ok(Value::from(self.position(&v)))
            }
            ("Find", Kind::Groups(g)) => {
                let key = name_arg(ex, args.first())?;
                let owner = self.state.owner(ex)?;
                let schema = owner.as_schema();
                let found = g.iter().find_map(|g| find_in(schema, &g.tables, &key));
                Ok(found.map_or(Value::Undefined, |t| {
                    let section = is_section(schema, &t);
                    value(
                        &self.state,
                        if section {
                            Kind::Nested(t)
                        } else {
                            Kind::Table(t)
                        },
                    )
                }))
            }
            ("Find", Kind::Fields(f, of)) => {
                let key = name_arg(ex, args.first())?;
                Ok(f.iter()
                    .find(|f| fold_name(&f.name) == key)
                    .map_or(Value::Undefined, |f| {
                        value(&self.state, field_kind(f.clone(), of))
                    }))
            }
            _ => Err(ni(self.type_name(), name)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = index_arg(ex, Some(&Arg::Val(key.clone())), 1)?;
        self.item(i)
            .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).into())
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        self.len()
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i)
            .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.type_name())))
    }
}
