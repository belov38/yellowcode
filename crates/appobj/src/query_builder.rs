use crate::report_builder::{
    BAD_VALUE_KIND, FILTER, FieldKind, ITEM, Parsed, comparison, comparison_name, compose,
    field_qtype, field_types, parse, refuse, ru, value_mismatch_1,
};
use crate::types::Category;
use bsl_prim::{Str, fold_name};
use bsl_stdlib::{
    AllowedLength, AllowedSign, DateParts, DateQualifiers, NumberQualifiers, StringQualifiers,
    TypeDescription, cast_value,
};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId,
    TypeIdx, TypeImpl, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Weak};

const BUILDER: &str = "ПостроительЗапроса";
const SOURCE: &str = "ОписаниеИсточникаДанных";
const BAD_COMPARISON: (&str, &str) = ("Недопустимый тип сравнения", "Bad comparison type");
const NOT_WITH_SOURCE: (&str, &str) = (
    "Метод недоступен при работе с источником данных",
    "Method unavailable while working with data source",
);

fn named(t: TypeIdx) -> CallResult<Option<Str>> {
    Ok(Some(Str::from(catalog().type_info(t).name_ru.as_str())))
}

fn text_error((ru, en): (&str, &str)) -> CallError {
    HostError::text(ru, en).into()
}

fn arg_string(
    ex: &mut Execution,
    a: Option<&Arg>,
    ty: &str,
    what: &str,
) -> CallResult<Option<String>> {
    match a {
        None | Some(Arg::Omitted) => Ok(None),
        a => match bsl_stdlib::bind::arg_value(ex, a)? {
            Value::String(s) => Ok(Some(s.to_string_lossy())),
            _ => Err(refuse(ty, what)),
        },
    }
}

#[derive(Clone)]
struct Column {
    name: String,
    types: TypeDescription,
    at: usize,
}

fn same_types(a: &TypeDescription, b: &TypeDescription) -> bool {
    a.types() == b.types()
        && a.number() == b.number()
        && a.string() == b.string()
        && a.date() == b.date()
}

fn table_columns(ex: &mut Execution, table: &Value) -> CallResult<Vec<Column>> {
    let columns = ex.get_member(table, "Колонки")?;
    let object = columns
        .as_object()
        .ok_or_else(|| refuse(SOURCE, "Колонки"))?;
    let n = object
        .iter_len(ex)
        .ok_or_else(|| refuse(SOURCE, "Колонки"))?;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        ex.charge(1)?;
        let c = object.iter_get(ex, i)?;
        let Value::String(name) = ex.get_member(&c, "Имя")? else {
            return Err(refuse(SOURCE, "Колонки"));
        };
        let types = ex.get_member(&c, "ТипЗначения")?;
        let types = bsl_stdlib::type_description_of(&types)
            .ok_or_else(|| refuse(SOURCE, "Колонки.ТипЗначения"))?;
        out.push(Column {
            name: name.to_string_lossy(),
            types,
            at: i,
        });
    }
    Ok(out)
}

fn area_name(text: &str) -> CallResult<String> {
    let text = text.trim_matches([' ', '\t', '\r', '\n']);
    if text.starts_with('\u{a0}') || text.ends_with('\u{a0}') {
        return Err(refuse(
            SOURCE,
            "имя колонки области: неразрывный пробел с краю",
        ));
    }
    let mut out = String::with_capacity(text.len());
    let mut capital = true;
    for (i, ch) in text.chars().enumerate() {
        let known = match ch {
            ' ' | '\t' | '\r' | '\n' | '\u{a0}' => true,
            '\u{300}'..='\u{36f}' => false,
            _ => {
                ch.is_alphabetic()
                    || ch.is_ascii_digit()
                    || !(ch.is_alphanumeric() || ch.is_whitespace())
            }
        };
        if !known || ch.len_utf16() > 1 {
            return Err(refuse(SOURCE, "имя колонки области: символ"));
        }
        if ch == ' ' {
            capital = true;
            continue;
        }
        if ch.is_alphabetic() && capital {
            let mut up = ch.to_uppercase();
            match (up.next(), up.next()) {
                (Some(u), None) => out.push(u),
                _ => out.push(ch),
            }
        } else if ch.is_alphabetic() || ch == '_' || (ch.is_ascii_digit() && i > 0) {
            out.push(ch);
        } else {
            out.push('_');
        }
        capital = false;
    }
    Ok(out)
}

fn name_repeated(columns: &mut [Column]) -> CallResult<()> {
    let keys: Vec<String> = columns.iter().map(|c| fold_name(&c.name)).collect();
    let bases: Vec<Column> = columns.to_vec();
    for (i, c) in columns.iter_mut().enumerate() {
        let same: Vec<usize> = (0..keys.len())
            .filter(|j| keys.get(*j) == keys.get(i))
            .collect();
        let Some(first) = same.first().and_then(|f| bases.get(*f)) else {
            continue;
        };
        if same.len() == 1 {
            continue;
        }
        let numbered = |k: &String| {
            keys.get(i)
                .and_then(|own| k.strip_prefix(own.as_str()))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        };
        if first.name != c.name || keys.iter().any(numbered) {
            return Err(refuse(SOURCE, "повторные имена колонок области"));
        }
        c.at = first.at;
        c.types = first.types.clone();
        if same.last() != Some(&i) {
            let n = same.iter().take_while(|j| **j <= i).count();
            c.name = format!("{}{n}", c.name);
        }
    }
    Ok(())
}

fn area_rows(ex: &mut Execution, area: &Value) -> CallResult<Option<Vec<Vec<String>>>> {
    match sheet_doc::area_texts(ex, area)? {
        None => Ok(None),
        Some(Ok(a)) => Ok(Some(a.rows)),
        Some(Err(what)) => Err(refuse(SOURCE, what)),
    }
}

fn area_columns(ex: &Execution, rows: &[Vec<String>]) -> CallResult<Vec<Column>> {
    let Some((head, body)) = rows.split_first() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (at, text) in head.iter().enumerate() {
        let name = area_name(text)?;
        if name.is_empty() {
            continue;
        }
        let length = body
            .iter()
            .filter_map(|r| r.get(at))
            .map(|t| t.encode_utf16().count())
            .max()
            .unwrap_or(0)
            .max(1);
        let types: &[TypeId] = if body.is_empty() {
            &[]
        } else {
            &[TypeId::STRING]
        };
        out.push(Column {
            name,
            types: TypeDescription::new(
                types,
                None,
                Some(StringQualifiers {
                    length: u32::try_from(length).unwrap_or(u32::MAX),
                    allowed: AllowedLength::Variable,
                }),
                None,
                None,
                ex.runtime(),
            ),
            at,
        });
    }
    name_repeated(&mut out)?;
    Ok(out)
}

struct DataSource {
    ty: TypeIdx,
    data: Rc<SourceData>,
}

struct SourceData {
    table: Value,
    area: bool,
    columns: Vec<Column>,
}

impl HostObject for DataSource {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match ru(self.ty, m).as_str() {
            "ИсточникДанных" => Ok(self.data.table.clone()),
            other => Err(refuse(SOURCE, other)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(SOURCE, &ru(self.ty, m)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(SOURCE, &ru(self.ty, m)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        named(self.ty)
    }
}

impl DataSource {
    fn construct(ex: &mut Execution, ty: TypeIdx, args: &mut [Arg]) -> CallResult<Value> {
        let mut area = None;
        let table = match args.first() {
            None | Some(Arg::Omitted) => Value::Undefined,
            a => match bsl_stdlib::bind::arg_value(ex, a)? {
                Value::Undefined => return Err(refuse(SOURCE, "Новый: Неопределено")),
                Value::Object(o) if o.as_any().is::<bsl_stdlib::collections::ValueTable>() => {
                    Value::Object(o)
                }
                v if sheet_doc::is_document(&v) => {
                    return Err(bsl_stdlib::bind::type_mismatch(1).into());
                }
                v @ Value::Object(_) => {
                    area = area_rows(ex, &v)?;
                    if area.is_none() {
                        return Err(refuse(
                            SOURCE,
                            "Новый: источник не ТаблицаЗначений и не область ячеек",
                        ));
                    }
                    v
                }
                _ => return Err(bsl_stdlib::bind::type_mismatch(1).into()),
            },
        };
        let columns = match (&area, &table) {
            (Some(rows), _) => area_columns(ex, rows)?,
            (None, Value::Undefined) => Vec::new(),
            (None, t) => table_columns(ex, t)?,
        };
        let area = area.is_some();
        Ok(Value::Object(Rc::new(DataSource {
            ty,
            data: Rc::new(SourceData {
                table,
                area,
                columns,
            }),
        })))
    }
}

impl SourceData {
    fn check_columns(&self, ex: &mut Execution) -> CallResult<()> {
        if self.columns.is_empty() || self.area {
            return Ok(());
        }
        let now = table_columns(ex, &self.table)?;
        let kept = self.columns.iter().all(|c| {
            now.iter()
                .any(|n| n.name == c.name && same_types(&n.types, &c.types))
        });
        if kept {
            Ok(())
        } else {
            Err(refuse(SOURCE, "колонка таблицы удалена или изменена"))
        }
    }

    fn rows(&self, ex: &mut Execution) -> CallResult<Value> {
        if !self.area {
            return Ok(self.table.clone());
        }
        let mut rows = area_rows(ex, &self.table)?.ok_or_else(|| refuse(SOURCE, "область"))?;
        rows.resize(rows.len().max(2), Vec::new());
        let out = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let columns = ex.get_member(&out, "Колонки")?;
        for c in &self.columns {
            ex.call_method(
                &columns,
                "Добавить",
                &mut [
                    Arg::Val(Value::from(c.name.as_str())),
                    Arg::Val(bsl_stdlib::new_type_description(c.types.clone())),
                ],
                false,
            )?;
        }
        let table = out
            .as_object()
            .and_then(|o| {
                o.as_any()
                    .downcast_ref::<bsl_stdlib::collections::ValueTable>()
            })
            .ok_or_else(|| refuse(SOURCE, "ТаблицаЗначений"))?;
        for row in rows.iter().skip(1) {
            let mut cells = Vec::with_capacity(self.columns.len());
            for c in &self.columns {
                let text = row.get(c.at).map_or("", String::as_str);
                cells.push(cast_value(ex, &c.types, Value::from(text))?);
            }
            table.add_row(ex, &cells)?;
        }
        Ok(out)
    }
}

struct State {
    app: Weak<crate::Application>,
    text: RefCell<String>,
    parsed: RefCell<Option<Parsed>>,
    filled: Cell<bool>,
    source: RefCell<Option<(Value, Rc<SourceData>)>>,
    items: RefCell<Vec<Rc<Item>>>,
    result: RefCell<Option<Value>>,
}

impl State {
    fn app(&self) -> CallResult<Arc<crate::Application>> {
        self.app
            .upgrade()
            .ok_or_else(|| refuse(BUILDER, "приложение закрыто"))
    }
    fn changed(&self) {
        *self.result.borrow_mut() = None;
    }

    fn known_types(&self, ex: &Execution, c: &Column) -> CallResult<TypeDescription> {
        let app = self.app()?;
        let kept: Vec<TypeId> = c
            .types
            .types()
            .iter()
            .copied()
            .filter(|t| *t != TypeId::NULL)
            .collect();
        let known = |t: &TypeId| {
            [TypeId::BOOL, TypeId::NUMBER, TypeId::STRING, TypeId::DATE].contains(t)
                || app
                    .types()
                    .and_then(|ty| ty.describe(*t))
                    .is_some_and(|(_, cat)| cat == Category::Ref)
        };
        if kept.is_empty() {
            return Err(refuse(BUILDER, "ИсточникДанных: колонка без типа"));
        }
        if !kept.iter().all(known) {
            return Err(refuse(
                BUILDER,
                "ИсточникДанных: колонка не примитивного типа и не ссылки",
            ));
        }
        Ok(TypeDescription::new(
            &kept,
            Some(c.types.number()),
            Some(c.types.string()),
            Some(c.types.date()),
            None,
            ex.runtime(),
        ))
    }
}

struct Builder {
    ty: TypeIdx,
    state: Rc<State>,
    filter: Rc<Filter>,
    params: Value,
}

struct Filter {
    ty: TypeIdx,
    state: Rc<State>,
}

struct Item {
    ty: TypeIdx,
    state: std::rc::Weak<State>,
    name: String,
    path: String,
    expr: String,
    types: TypeDescription,
    used: Cell<bool>,
    list: Cell<bool>,
    value: RefCell<Value>,
    given: Cell<bool>,
}

fn is_list(v: &Value) -> bool {
    bsl_stdlib::value_list_items(v).is_some()
}

impl Item {
    fn has(&self, t: TypeId) -> bool {
        self.types.types().contains(&t)
    }
    fn single(&self) -> bool {
        self.types.types().len() == 1
    }
    fn unlimited(&self) -> bool {
        self.has(TypeId::STRING) && self.types.string().length == 0
    }
    fn changed(&self) {
        if let Some(s) = self.state.upgrade() {
            s.changed();
        }
    }
    fn typed(&self, ex: &mut Execution, list: &Value) -> CallResult<()> {
        ex.set_member(
            list,
            "ТипЗначения",
            bsl_stdlib::new_type_description(self.types.clone()),
        )?;
        Ok(())
    }

    fn set_kind(&self, ex: &mut Execution, v: &Value) -> CallResult<()> {
        let list = match comparison_name(v) {
            Some("Equal") => false,
            Some("InList") => true,
            _ => return Err(refuse(ITEM, "ВидСравнения: кроме Равно и ВСписке")),
        };
        if self.single() && (self.unlimited() || (list && self.has(TypeId::BOOL))) {
            return Err(text_error(BAD_COMPARISON));
        }
        if list && self.has(TypeId::BOOL) {
            return Err(refuse(
                ITEM,
                "ВидСравнения: ВСписке, составной тип с Булево",
            ));
        }
        if list == self.list.get() {
            return Ok(());
        }
        let old = self.value.borrow().clone();
        let new = if list {
            let mut items = Vec::new();
            if self.given.get() {
                let empty = cast_value(ex, &self.types, Value::Undefined)?;
                if bsl_vm::ops::equal(&old, &empty) {
                    return Err(refuse(ITEM, "ВидСравнения: ВСписке после пустого значения"));
                }
                items.push((old, String::new(), false));
            }
            let new = bsl_stdlib::new_value_list(items);
            self.typed(ex, &new)?;
            new
        } else {
            let items = bsl_stdlib::value_list_items(&old).unwrap_or_default();
            let Some((first, _, _)) = items.into_iter().next() else {
                return Err(refuse(ITEM, "ВидСравнения: Равно после пустого списка"));
            };
            self.given.set(true);
            first
        };
        *self.value.borrow_mut() = new;
        self.list.set(list);
        self.changed();
        Ok(())
    }

    fn set_value(&self, ex: &mut Execution, v: Value) -> CallResult<()> {
        let v = if self.list.get() {
            if !is_list(&v) {
                return Err(text_error(BAD_VALUE_KIND));
            }
            self.typed(ex, &v)?;
            v
        } else {
            let ty = match &v {
                Value::Object(o) => HostObject::type_id(o.as_ref()),
                other => other.type_id(),
            };
            if !self.types.contains(ty) {
                return Err(text_error(BAD_VALUE_KIND));
            }
            cast_value(ex, &self.types, v)?
        };
        *self.value.borrow_mut() = v;
        self.given.set(true);
        self.changed();
        Ok(())
    }
}

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match ru(self.ty, m).as_str() {
            "Имя" => Ok(Value::from(self.name.as_str())),
            "ПутьКДанным" => Ok(Value::from(self.path.as_str())),
            "Представление" if self.name == self.path => {
                Ok(Value::from(self.path.as_str()))
            }
            "Использование" => Ok(Value::Bool(self.used.get())),
            "ВидСравнения" if self.single() && self.unlimited() => {
                Err(refuse(ITEM, "ВидСравнения: строка неограниченной длины"))
            }
            "ВидСравнения" => {
                Ok(comparison(if self.list.get() { "InList" } else { "Equal" }))
            }
            "Значение" => Ok(self.value.borrow().clone()),
            "ТипЗначения" => Ok(bsl_stdlib::new_type_description(self.types.clone())),
            other => Err(refuse(ITEM, other)),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match ru(self.ty, m).as_str() {
            "Использование" => {
                self.used
                    .set(bsl_stdlib::bind::arg_bool(ex, Some(&Arg::Val(v)))?);
                self.changed();
                Ok(())
            }
            "ВидСравнения" => self.set_kind(ex, &v),
            "Значение" => self.set_value(ex, v),
            other => Err(refuse(ITEM, other)),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match ru(self.ty, m).as_str() {
            "Установить" if args.len() == 1 && !self.list.get() => {
                let v = bsl_stdlib::bind::arg_value(ex, args.first())?;
                self.set_value(ex, v)?;
                self.used.set(true);
                Ok(Value::Undefined)
            }
            other => Err(refuse(ITEM, other)),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        named(self.ty)
    }
}

impl HostObject for Filter {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(FILTER, &ru(self.ty, m)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(FILTER, &ru(self.ty, m)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match ru(self.ty, m).as_str() {
            "Количество" => Ok(Value::from(
                i64::try_from(self.state.items.borrow().len()).unwrap_or(i64::MAX),
            )),
            "Найти" => {
                let name = arg_string(ex, args.first(), FILTER, "Найти: не строка")?
                    .ok_or_else(|| refuse(FILTER, "Найти: без имени"))?;
                Ok(self
                    .named(&name)
                    .map_or(Value::Undefined, |i| Value::Object(i)))
            }
            "Добавить" => self.add(ex, args),
            "Удалить" => {
                let i = match bsl_stdlib::bind::arg_value(ex, args.first())? {
                    v @ Value::Number(_) => bsl_stdlib::bind::arg_i64(ex, Some(&Arg::Val(v)), 1)?,
                    _ => return Err(refuse(FILTER, "Удалить: не индекс")),
                };
                let mut items = self.state.items.borrow_mut();
                match usize::try_from(i).ok().filter(|i| *i < items.len()) {
                    Some(i) => {
                        items.remove(i);
                    }
                    None => return Err(refuse(FILTER, "Удалить: индекс вне границ")),
                }
                drop(items);
                self.state.changed();
                Ok(Value::Undefined)
            }
            other => Err(refuse(FILTER, other)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if let Value::String(name) = key {
            return self
                .named(&name.to_string_lossy())
                .map(|i| Value::Object(i))
                .ok_or_else(|| refuse(FILTER, "[]: нет элемента с таким именем"));
        }
        let i = bsl_stdlib::bind::arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?;
        self.at(usize::try_from(i).ok())
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.state.items.borrow().len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.at(Some(i))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        named(self.ty)
    }
}

impl Filter {
    fn at(&self, i: Option<usize>) -> CallResult<Value> {
        i.and_then(|i| self.state.items.borrow().get(i).cloned())
            .map(|i| Value::Object(i))
            .ok_or_else(|| HostError::key("bsl:IDS_RTE_INDEX_OFFBOUND").into())
    }
    fn named(&self, name: &str) -> Option<Rc<Item>> {
        let want = fold_name(name);
        self.state
            .items
            .borrow()
            .iter()
            .find(|i| fold_name(&i.name) == want)
            .cloned()
    }

    fn field(
        &self,
        ex: &mut Execution,
        path: &str,
    ) -> CallResult<(String, String, TypeDescription)> {
        let want = fold_name(path);
        if let Some((_, source)) = self.state.source.borrow().clone() {
            let column = source
                .columns
                .iter()
                .find(|c| fold_name(&c.name) == want && !c.types.types().is_empty())
                .ok_or_else(|| CallError::from(value_mismatch_1()))?;
            let types = self.state.known_types(ex, column)?;
            return Ok((column.name.clone(), String::new(), types));
        }
        let parsed = self.state.parsed.borrow().clone().unwrap_or_default();
        let find = |fields: &[crate::report_builder::Field]| {
            fields.iter().find(|f| fold_name(&f.name) == want).cloned()
        };
        let field = match find(&parsed.fields) {
            Some(f) => f,
            None if self.state.filled.get() => match &parsed.selected {
                Some(fields) if parsed.fields.is_empty() => {
                    find(fields).ok_or_else(|| CallError::from(value_mismatch_1()))?
                }
                _ => return Err(refuse(FILTER, "Добавить: поле после ЗаполнитьНастройки")),
            },
            None => return Err(value_mismatch_1().into()),
        };
        let types = match field.kind {
            FieldKind::Text(length) => TypeDescription::new(
                &[TypeId::STRING],
                None,
                Some(StringQualifiers {
                    length,
                    allowed: AllowedLength::Variable,
                }),
                None,
                None,
                ex.runtime(),
            ),
            FieldKind::Path => {
                let app = self.state.app()?;
                let ty = field_qtype(&app, &parsed, &field.expr)?;
                let ids: Vec<TypeId> = field_types(ex, &app, &ty)?
                    .into_iter()
                    .filter_map(|t| match t {
                        Value::Type(t) => Some(t),
                        _ => None,
                    })
                    .collect();
                TypeDescription::new(
                    &ids,
                    ty.number.map(|n| NumberQualifiers {
                        digits: u32::from(n.digits),
                        fraction: u32::from(n.scale),
                        sign: if n.nonneg {
                            AllowedSign::Nonnegative
                        } else {
                            AllowedSign::Any
                        },
                    }),
                    ty.string.map(|s| StringQualifiers {
                        length: s.len,
                        allowed: if s.fixed {
                            AllowedLength::Fixed
                        } else {
                            AllowedLength::Variable
                        },
                    }),
                    ty.date.map(|d| DateQualifiers {
                        parts: match d {
                            query_ir::DateQ::Date => DateParts::Date,
                            query_ir::DateQ::Time => DateParts::Time,
                            query_ir::DateQ::DateTime => DateParts::DateTime,
                        },
                    }),
                    None,
                    ex.runtime(),
                )
            }
            FieldKind::Other => {
                return Err(refuse(FILTER, "Добавить: поле-выражение"));
            }
        };
        Ok((field.name, field.expr, types))
    }

    fn add(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let path = arg_string(ex, args.first(), FILTER, "Добавить: путь не строкой")?
            .ok_or_else(|| refuse(FILTER, "Добавить: без пути"))?;
        let given = arg_string(ex, args.get(1), FILTER, "Добавить: имя не строкой")?;
        if args.len() > 2 {
            return Err(refuse(FILTER, "Добавить: представление"));
        }
        if path.contains('.') {
            return Err(refuse(FILTER, "Добавить: путь через точку"));
        }
        let (column, expr, types) = self.field(ex, &path)?;
        let name = match given {
            Some(n) if self.named(&n).is_some() => {
                return Err(refuse(FILTER, "Добавить: имя занято"));
            }
            Some(n) => n,
            None if self.named(&path).is_none() => path,
            None => {
                let second = format!("{path}2");
                if self.named(&second).is_some() {
                    return Err(refuse(FILTER, "Добавить: третий элемент поля"));
                }
                second
            }
        };
        let ty = catalog()
            .find_type("FilterItem")
            .ok_or_else(|| refuse(ITEM, "Новый"))?;
        let value = cast_value(ex, &types, Value::Undefined)?;
        let item = Rc::new(Item {
            ty,
            state: Rc::downgrade(&self.state),
            name,
            path: column,
            expr,
            types,
            used: Cell::new(false),
            list: Cell::new(false),
            value: RefCell::new(value),
            given: Cell::new(false),
        });
        self.state.items.borrow_mut().push(item.clone());
        self.state.changed();
        Ok(Value::Object(item))
    }
}

fn ends_with_space(v: &Value) -> bool {
    matches!(v, Value::String(s) if s.to_string_lossy().ends_with(' '))
}

fn column_ends_with_space(
    ex: &mut Execution,
    source: &SourceData,
    column: &str,
) -> CallResult<bool> {
    let rows = source
        .table
        .as_object()
        .ok_or_else(|| refuse(SOURCE, "строки"))?;
    for i in 0..rows.iter_len(ex).unwrap_or(0) {
        ex.charge(1)?;
        let row = rows.iter_get(ex, i)?;
        if ends_with_space(&ex.get_member(&row, column)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn new_query(ex: &mut Execution, text: &str, params: Vec<(String, Value)>) -> CallResult<Value> {
    let q = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(text))])?;
    for (name, v) in params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
            false,
        )?;
    }
    Ok(q)
}

fn run(ex: &mut Execution, q: &Value) -> CallResult<Value> {
    Ok(ex.call_method(q, "Выполнить", &mut [], true)?)
}

impl Builder {
    fn set_text(&self, v: &Value) -> CallResult<()> {
        let Value::String(s) = v else {
            return Err(refuse(BUILDER, "Текст: не строка"));
        };
        if self.state.source.borrow().is_some() {
            return Err(refuse(BUILDER, "Текст: после ИсточникДанных"));
        }
        if !self.state.items.borrow().is_empty() {
            return Err(refuse(BUILDER, "Текст: отбор не пуст"));
        }
        let text = s.to_string_lossy();
        let parsed = parse(&text)?;
        *self.state.text.borrow_mut() = text;
        *self.state.parsed.borrow_mut() = Some(parsed);
        self.state.filled.set(false);
        self.state.changed();
        Ok(())
    }

    fn set_source(&self, ex: &mut Execution, v: &Value) -> CallResult<()> {
        let mismatch = || {
            CallError::from(HostError::key(
                bsl_stdlib::bind::msg::PROPERTY_TYPE_MISMATCH,
            ))
        };
        let source = match v {
            Value::Undefined => None,
            Value::Object(o) => match o.as_any().downcast_ref::<DataSource>() {
                Some(d) => {
                    d.data.check_columns(ex)?;
                    Some((v.clone(), d.data.clone()))
                }
                None => return Err(mismatch()),
            },
            _ => return Err(mismatch()),
        };
        if self.state.parsed.borrow().is_some() {
            return Err(refuse(BUILDER, "ИсточникДанных: после Текст"));
        }
        *self.state.source.borrow_mut() = source;
        self.state.changed();
        Ok(())
    }

    fn query(&self, ex: &mut Execution) -> CallResult<Value> {
        if self.state.source.borrow().is_some() {
            return Err(text_error(NOT_WITH_SOURCE));
        }
        let parsed = match self.state.parsed.borrow().clone() {
            Some(p) => p,
            None => parse("")?,
        };
        let used: Vec<Rc<Item>> = self.used();
        let mut conds = Vec::new();
        let mut params = Vec::new();
        for it in &used {
            if it.unlimited() {
                return Err(refuse(FILTER, "строка неограниченной длины"));
            }
            conds.push((it.expr.clone(), it.list.get()));
            params.push((
                format!("Параметр{}", params.len() + 1),
                it.value.borrow().clone(),
            ));
        }
        let own = bsl_stdlib::structure_fields(&self.params)
            .ok_or_else(|| refuse(BUILDER, "Параметры"))?;
        for (name, v) in own {
            let name = name.to_string();
            if params.iter().any(|(n, _)| fold_name(n) == fold_name(&name)) {
                return Err(refuse(BUILDER, "Параметры: имя параметра отбора"));
            }
            params.push((name, v));
        }
        let text = compose(ex, &parsed, &conds)?;
        new_query(ex, &text, params)
    }

    fn used(&self) -> Vec<Rc<Item>> {
        self.state
            .items
            .borrow()
            .iter()
            .filter(|i| i.used.get())
            .cloned()
            .collect()
    }

    fn select(&self, ex: &mut Execution, source: &SourceData) -> CallResult<Value> {
        if source.columns.is_empty() {
            parse("")?;
            return Err(refuse(BUILDER, "Результат: таблица без колонок"));
        }
        for c in &source.columns {
            self.state.known_types(ex, c)?;
        }
        let mut conds = Vec::new();
        let mut params = Vec::new();
        for it in self.used() {
            let Some(c) = source.columns.iter().find(|c| c.name == it.path) else {
                continue;
            };
            if !same_types(&self.state.known_types(ex, c)?, &it.types) {
                return Err(refuse(FILTER, "тип колонки нового источника другой"));
            }
            if source.area && it.list.get() {
                return Err(refuse(FILTER, "ВСписке по области табличного документа"));
            }
            if it.unlimited() {
                if it.single() {
                    return Err(refuse(FILTER, "строка неограниченной длины"));
                }
                if it.list.get() {
                    continue;
                }
            }
            let n = params.len() + 1;
            let mut value = it.value.borrow().clone();
            let mut field = format!("{SOURCE}.{}", it.path);
            if it.list.get() && it.has(TypeId::STRING) {
                let items = bsl_stdlib::value_list_items(&value).unwrap_or_default();
                if it.single() {
                    field.push_str(" + \"|\"");
                    let marked = items.into_iter().map(|(v, p, c)| match v {
                        Value::String(s) => (
                            Value::from(format!("{}|", s.to_string_lossy()).as_str()),
                            p,
                            c,
                        ),
                        v => (v, p, c),
                    });
                    value = bsl_stdlib::new_value_list(marked.collect());
                } else if items.iter().any(|(v, _, _)| ends_with_space(v))
                    || column_ends_with_space(ex, source, &it.path)?
                {
                    return Err(refuse(
                        FILTER,
                        "ВСписке: пробелы в конце строк составной колонки",
                    ));
                }
            }
            conds.push(if it.list.get() {
                format!("{field} В (&Параметр{n})")
            } else {
                format!("{field} = &Параметр{n}")
            });
            params.push((format!("Параметр{n}"), value));
        }
        let fields: Vec<String> = source
            .columns
            .iter()
            .map(|c| format!("\t{SOURCE}.{0} КАК {0}", c.name))
            .collect();
        let fields = fields.join(",\n");
        let mut text = format!("ВЫБРАТЬ\n{fields}\nИЗ\n\t{SOURCE} КАК {SOURCE}");
        if !conds.is_empty() {
            text.push_str("\nГДЕ\n\t");
            text.push_str(&conds.join("\n\tИ "));
        }
        parse(&text)?;
        source.check_columns(ex)?;
        let tables = ex.construct_by_name("МенеджерВременныхТаблиц", &mut [])?;
        let put = format!("ВЫБРАТЬ\n{fields}\nПОМЕСТИТЬ {SOURCE}\nИЗ\n\t&Таблица КАК {SOURCE}");
        let table = source.rows(ex)?;
        let q = new_query(ex, &put, vec![("Таблица".to_string(), table)])?;
        ex.set_member(&q, "МенеджерВременныхТаблиц", tables.clone())?;
        run(ex, &q)?;
        let q = new_query(ex, &text, params)?;
        ex.set_member(&q, "МенеджерВременныхТаблиц", tables)?;
        run(ex, &q)
    }

    fn result(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(r) = self.state.result.borrow().clone() {
            return Ok(r);
        }
        let source = self.state.source.borrow().clone();
        let result = match source {
            Some((_, s)) => self.select(ex, &s),
            None => self.query(ex).and_then(|q| run(ex, &q)),
        };
        *self.state.result.borrow_mut() = result.as_ref().ok().cloned();
        result
    }
}

impl HostObject for Builder {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match ru(self.ty, m).as_str() {
            "Текст" => Ok(Value::from(self.state.text.borrow().as_str())),
            "Отбор" => Ok(Value::Object(self.filter.clone())),
            "Параметры" => Ok(self.params.clone()),
            "ИсточникДанных" => Ok(self
                .state
                .source
                .borrow()
                .clone()
                .map_or(Value::Undefined, |(v, _)| v)),
            "Результат" => self.result(ex),
            other => Err(refuse(BUILDER, other)),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match ru(self.ty, m).as_str() {
            "Текст" => self.set_text(&v),
            "ИсточникДанных" => self.set_source(ex, &v),
            other => Err(refuse(BUILDER, other)),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match ru(self.ty, m).as_str() {
            "Выполнить" if args.iter().all(|a| matches!(a, Arg::Omitted)) => {
                self.state.changed();
                Ok(Value::Undefined)
            }
            "ЗаполнитьНастройки" => {
                if self.state.source.borrow().is_none() {
                    if !self.state.items.borrow().is_empty() {
                        return Err(refuse(BUILDER, "ЗаполнитьНастройки: отбор не пуст"));
                    }
                    self.state.filled.set(true);
                }
                Ok(Value::Undefined)
            }
            "ПолучитьЗапрос" => self.query(ex),
            other => Err(refuse(BUILDER, other)),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        named(self.ty)
    }
}

pub(crate) fn register(app: &Arc<crate::Application>, reg: &mut Registry) {
    let weak = Arc::downgrade(app);
    let (Some(ty), Some(filter_ty), Some(source_ty)) = (
        catalog().find_type(BUILDER),
        catalog().find_type("Filter"),
        catalog().find_type(SOURCE),
    ) else {
        return;
    };
    reg.type_impl(
        source_ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| {
                DataSource::construct(ex, source_ty, args)
            })),
        },
    );
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| {
                let state = Rc::new(State {
                    app: weak.clone(),
                    text: RefCell::new(String::new()),
                    parsed: RefCell::new(None),
                    filled: Cell::new(false),
                    source: RefCell::new(None),
                    items: RefCell::new(Vec::new()),
                    result: RefCell::new(None),
                });
                let b = Builder {
                    ty,
                    filter: Rc::new(Filter {
                        ty: filter_ty,
                        state: state.clone(),
                    }),
                    state,
                    params: bsl_stdlib::new_structure(vec![]),
                };
                if let Some(a) = args.first().filter(|a| !matches!(a, Arg::Omitted)) {
                    let v = bsl_stdlib::bind::arg_value(ex, Some(a))?;
                    b.set_text(&v)?;
                }
                Ok(Value::Object(Rc::new(b)))
            })),
        },
    );
}
