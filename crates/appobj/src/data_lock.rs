use crate::Application;
use crate::errors::{self, keys};
use crate::locks::{Conflict, LockControl, LockMode};
use crate::meta::{arg_value, member_name, member_of, type_mismatch};
use crate::model::{AppModel, InfoRegWriteMode, ObjDef, ObjKind};
use crate::read_budget::slots;
use crate::txn::{CallTxn, TxnError};
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeIdx, TypeImpl, Value,
};
use ibschema::storage::TableId;
use ibschema::store::StoreError;
use md_model::DataLockControlMode;
use platform_catalog::{Catalog, catalog, messages::Lang};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const LOCK: &str = "БлокировкаДанных";
const ITEM: &str = "ЭлементБлокировкиДанных";

struct Ids {
    lock: TypeIdx,
    add: MemberId,
    lock_it: MemberId,
    count: MemberId,
    get: MemberId,
    item: TypeIdx,
    data_source: MemberId,
    region: MemberId,
    fields: MemberId,
    mode: MemberId,
    set_value: MemberId,
    use_from_source: MemberId,
    fields_type: TypeIdx,
    fields_count: MemberId,
    fields_get: MemberId,
    field_type: TypeIdx,
    field_field: MemberId,
    field_value: MemberId,
    field_column: MemberId,
    mode_enum: TypeIdx,
    control_enum: TypeIdx,
}

impl Ids {
    fn build(c: &Catalog) -> Option<Ids> {
        let lock = c.find_type(LOCK)?;
        let item = c.find_type(ITEM)?;
        let fields_type = c.find_type("ПоляЭлементаБлокировкиДанных")?;
        let field_type = c.find_type("ПолеЭлементаБлокировкиДанных")?;
        let member = |t: TypeIdx, name: &str| member_of(c, t, name).map(|(m, _)| m);
        Some(Ids {
            lock,
            add: member(lock, "Добавить")?,
            lock_it: member(lock, "Заблокировать")?,
            count: member(lock, "Количество")?,
            get: member(lock, "Получить")?,
            item,
            data_source: member(item, "ИсточникДанных")?,
            region: member(item, "Область")?,
            fields: member(item, "Поля")?,
            mode: member(item, "Режим")?,
            set_value: member(item, "УстановитьЗначение")?,
            use_from_source: member(item, "ИспользоватьИзИсточникаДанных")?,
            fields_type,
            fields_count: member(fields_type, "Количество")?,
            fields_get: member(fields_type, "Получить")?,
            field_type,
            field_field: member(field_type, "Поле")?,
            field_value: member(field_type, "Значение")?,
            field_column: member(field_type, "КолонкаИсточникаДанных")?,
            mode_enum: c.find_type("РежимБлокировкиДанных")?,
            control_enum: c.find_type("РежимУправленияБлокировкойДанных")?,
        })
    }
}

fn ids() -> Option<&'static Ids> {
    static IDS: OnceLock<Option<Ids>> = OnceLock::new();
    IDS.get_or_init(|| Ids::build(catalog())).as_ref()
}

fn l5_text(key: &'static str) -> HostError {
    HostError::text(
        &errors::render(key, &[], Lang::Ru),
        &errors::render(key, &[], Lang::En),
    )
}

fn bad_namespace(text: &str) -> HostError {
    let both = |lang: Lang| {
        format!(
            "{} ({}{})",
            errors::render(keys::PARAMETER_VALUE_MISMATCH, &["1"], lang),
            errors::render(keys::BAD_LOCK_NAMESPACE, &[], lang),
            text
        )
    };
    HostError::text(&both(Lang::Ru), &both(Lang::En))
}

pub(crate) fn conflict() -> HostError {
    TxnError::Store(StoreError::WriterBusy).host()
}

fn internal(text: &str) -> HostError {
    let t = format!("internal: {text}");
    HostError::text(&t, &t)
}

fn other(t: TypeIdx, ru_type: &str, m: MemberId) -> HostError {
    match member_name(catalog(), t, m) {
        Some((_, ru, _)) => HostError::not_implemented(ru_type, ru),
        None => internal("a member that the type does not have"),
    }
}

fn off_bound(by_method: bool) -> HostError {
    HostError::key(if by_method {
        bsl_stdlib::bind::msg::RANGE
    } else {
        bsl_stdlib::bind::msg::INDEX_OFFBOUND
    })
}

fn number_index(v: &Value) -> Option<usize> {
    match v {
        Value::Number(n) => usize::try_from(n.trunc_to_i64_saturating()).ok(),
        _ => None,
    }
}

fn lockable(kind: ObjKind) -> bool {
    !matches!(
        kind,
        ObjKind::DocumentJournal | ObjKind::Enum | ObjKind::DataProcessor | ObjKind::Report
    )
}

fn space_key(def: &ObjDef) -> String {
    format!("{}.{}", def.kind.name(Lang::Ru), def.name)
}

struct Space {
    text: String,
    key: String,
    obj: crate::model::ObjId,
    records: bool,
}

enum Refused {
    Name,
    Later(&'static str),
}

fn records_suffix(def: &ObjDef, word: &str) -> Option<&'static str> {
    let suffix = match fold_name(word).as_str() {
        "наборзаписей" | "recordset" => ".НаборЗаписей",
        "записи" | "records" if def.kind == ObjKind::Sequence => ".Записи",
        _ => return None,
    };
    let fits = match def.kind {
        ObjKind::InformationRegister => {
            def.behavior.write_mode == Some(InfoRegWriteMode::RecorderSubordinate)
        }
        ObjKind::AccumulationRegister
        | ObjKind::AccountingRegister
        | ObjKind::CalculationRegister
        | ObjKind::Sequence => true,
        _ => false,
    };
    fits.then_some(suffix)
}

fn parse_space(model: &AppModel, text: &str) -> Result<Space, Refused> {
    let mut parts = text.split('.');
    let word = parts.next().unwrap_or_default();
    match fold_name(word).as_str() {
        "перерасчет" | "recalculation" => return Err(Refused::Later("Перерасчет")),
        "внешнийисточникданных" | "externaldatasource" => {
            return Err(Refused::Later("ВнешнийИсточникДанных"));
        }
        _ => {}
    }
    let kind = ObjKind::from_word(word)
        .filter(|k| lockable(*k))
        .ok_or(Refused::Name)?;
    let name = parts.next().ok_or(Refused::Name)?;
    let def = model.obj(model.find(kind, name).ok_or(Refused::Name)?);
    let rest: Vec<&str> = parts.collect();
    let suffix = match rest.as_slice() {
        [] => "",
        [word] => records_suffix(def, word).ok_or(Refused::Name)?,
        _ => return Err(Refused::Name),
    };
    Ok(Space {
        text: text.to_owned(),
        key: format!("{}{suffix}", space_key(def)),
        obj: def.id,
        records: !suffix.is_empty(),
    })
}

struct SpaceField<'a> {
    name: &'a str,
    en: Option<&'a str>,
    types: std::borrow::Cow<'a, crate::model::TypeSet>,
    observed: bool,
}

fn space_fields<'a>(app: &'a Application, item: &Item) -> Option<(Vec<SpaceField<'a>>, bool)> {
    use crate::model::{TypeAtom, TypeSet};
    let def = app.model().obj(item.space.obj);
    if item.space.records {
        return None;
    }
    match def.kind {
        ObjKind::InformationRegister
            if def.behavior.write_mode == Some(InfoRegWriteMode::Independent) =>
        {
            let mut out: Vec<SpaceField<'a>> = def
                .fields
                .iter()
                .filter(|f| f.role == crate::model::FieldRole::Dimension)
                .map(|f| SpaceField {
                    name: f.name.as_str(),
                    en: None,
                    types: std::borrow::Cow::Borrowed(&f.types),
                    observed: true,
                })
                .collect();
            if def
                .behavior
                .periodicity
                .is_some_and(|p| p != crate::model::Periodicity::Nonperiodical)
            {
                out.push(SpaceField {
                    name: "Период",
                    en: Some("Period"),
                    types: std::borrow::Cow::Owned(TypeSet::of_atom(TypeAtom::Date)),
                    observed: true,
                });
            }
            Some((out, false))
        }
        ObjKind::Catalog | ObjKind::Document | ObjKind::Task => {
            let mut out = vec![SpaceField {
                name: "Ссылка",
                en: Some("Ref"),
                types: std::borrow::Cow::Owned(TypeSet::of_atom(TypeAtom::Ref(def.id))),
                observed: true,
            }];
            if def.kind == ObjKind::Task {
                return Some((out, true));
            }
            let listed = app
                .model()
                .config
                .object(def.md)
                .and_then(|o| match o.prop("DataLockFields") {
                    Some(md_model::Value::FieldList(names)) => Some(names.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            for full in &listed {
                let mut parts = full.rsplitn(2, '.');
                let (Some(last), Some(rest)) = (parts.next(), parts.next()) else {
                    continue;
                };
                let standard = rest.ends_with(".StandardAttribute");
                let found = def.fields.iter().find(|f| match f.std {
                    Some(a) if standard => a.names().1 == last,
                    None if !standard => f.name == last,
                    _ => false,
                });
                if let Some(f) = found {
                    out.push(SpaceField {
                        name: f.name.as_str(),
                        en: f.std.map(|a| a.names().1),
                        types: std::borrow::Cow::Borrowed(&f.types),
                        observed: def.kind == ObjKind::Catalog,
                    });
                }
            }
            Some((out, false))
        }
        _ => None,
    }
}

fn fits(app: &Application, types: &crate::model::TypeSet, v: &Value) -> Option<bool> {
    use crate::model::TypeAtom;
    let has = |want: fn(&TypeAtom) -> bool| types.atoms.iter().any(want);
    Some(match v {
        Value::Undefined => types.atoms.len() > 1 || has(|a| matches!(a, TypeAtom::Undefined)),
        Value::Null if types.atoms.len() > 1 => return None,
        Value::Null => has(|a| matches!(a, TypeAtom::Null)),
        Value::Bool(_) => has(|a| matches!(a, TypeAtom::Bool)),
        Value::Number(_) => has(|a| matches!(a, TypeAtom::Number)),
        Value::String(_) => has(|a| matches!(a, TypeAtom::String)),
        Value::Date(_) => has(|a| matches!(a, TypeAtom::Date)),
        Value::Object(_) if bsl_stdlib::values::range_bounds(v).is_some() => {
            let (start, end) = bsl_stdlib::values::range_bounds(v)?;
            for b in [start, end] {
                if matches!(b, Value::Undefined) {
                    continue;
                }
                if !fits(app, types, &b)? {
                    return Some(false);
                }
            }
            true
        }
        Value::Object(_) => match (
            bsl_stdlib::values::uuid_bytes(v),
            crate::values::refs::as_ref(v),
        ) {
            (Some(_), _) => has(|a| matches!(a, TypeAtom::Uuid)),
            (None, Some(r)) => types.atoms.iter().any(|a| match a {
                TypeAtom::Ref(o) => *o == r.obj,
                TypeAtom::AnyRef(kind) => kind.is_none_or(|k| app.model().obj(r.obj).kind == k),
                _ => false,
            }),
            (None, None) => crate::recordset::accepts_key_value(app, types, v),
        },
        _ => return None,
    })
}

fn has_range(item: &Item) -> bool {
    item.entries.borrow().iter().any(|e| {
        e.value
            .as_ref()
            .is_some_and(|v| bsl_stdlib::values::range_bounds(v).is_some())
    })
}

fn check_source(ex: &mut Execution, item: &Item) -> CallResult<()> {
    let columns: Vec<String> = item
        .entries
        .borrow()
        .iter()
        .filter_map(|e| e.column.clone())
        .collect();
    let Some(first) = columns.first() else {
        return Ok(());
    };
    let source = item.source.borrow().clone();
    if matches!(source, Value::Undefined) {
        let args = [first.as_str()];
        return Err(HostError::text(
            &errors::render(keys::DATALOCK_SOURCE_FIELD_NOT_FOUND, &args, Lang::Ru),
            &errors::render(keys::DATALOCK_SOURCE_FIELD_NOT_FOUND, &args, Lang::En),
        )
        .into());
    }
    let Ok(table_columns) = ex.get_member(&source, "Колонки") else {
        return Ok(());
    };
    for c in &columns {
        let found = ex.call_method(
            &table_columns,
            "Найти",
            &mut [Arg::Val(Value::from(c.as_str()))],
            true,
        )?;
        if matches!(found, Value::Undefined) {
            let rows = ex.call_method(&source, "Количество", &mut [], true)?;
            if !bsl_vm::ops::equal(&rows, &Value::from(0)) {
                return Err(HostError::not_implemented(
                    ITEM,
                    &format!("Заблокировать: в таблице источника нет колонки {c}"),
                )
                .into());
            }
        }
    }
    Ok(())
}

fn check_fields(ex: &mut Execution, app: &Arc<Application>, item: &Item) -> CallResult<()> {
    let known = space_fields(app, item);
    let separators = Separators::of(app, item);
    if known.is_none() && separators.all.is_empty() {
        return Ok(());
    }
    let others = known.is_none();
    let (fields, open) = known.unwrap_or_default();
    let entries = item.entries.borrow().clone();
    let space = item.space.key.as_str();
    let refuse = |what: &str| -> bsl_vm::CallError {
        HostError::not_implemented(ITEM, &format!("Заблокировать: {what}")).into()
    };
    let mut refused = None;
    let mut areas: Vec<(&Separator, String, Value)> = Vec::new();
    let mut wrong: Vec<(bool, String, String)> = Vec::new();
    for e in &entries {
        let Value::String(given) = &e.field else {
            continue;
        };
        let given = given.to_string_lossy();
        let folded = fold_name(&given);
        let of_object = fields
            .iter()
            .any(|f| fold_name(f.name) == folded || f.en.is_some_and(|en| fold_name(en) == folded));
        let separator = separators.all.iter().find(|s| s.folded == folded);
        if let Some(sep) = separator.filter(|_| !of_object) {
            let not_set = match sep.set {
                Set::Value => None,
                Set::Closed => Some(keys::LOCK_FIELD_DISABLED),
                Set::Absent => Some(keys::LOCK_FIELD_NOT_FOUND),
            };
            if let Some(key) = not_set {
                refused.get_or_insert_with(|| use_error(key, &[space, &given]));
                continue;
            }
            match (&e.value, &e.column) {
                (Some(Value::Undefined | Value::Null), _) => wrong.push((false, folded, given)),
                (Some(value), _) => areas.push((sep, given, value.clone())),
                (None, Some(column)) => {
                    for value in source_values(ex, item, column)? {
                        source_type(sep, space, &value)?;
                    }
                }
                (None, None) => {}
            }
            continue;
        }
        let Some(value) = &e.value else {
            continue;
        };
        if others {
            continue;
        }
        let Some((field, shown)) = fields.iter().find_map(|f| {
            if fold_name(f.name) == folded {
                Some((f, given.clone()))
            } else if f.en.is_some_and(|en| fold_name(en) == folded) {
                Some((f, f.name.to_string()))
            } else {
                None
            }
        }) else {
            if open {
                return Err(refuse(&format!("поле {given} пространства задачи")));
            }
            refused.get_or_insert_with(|| use_error(keys::LOCK_FIELD_NOT_FOUND, &[space, &given]));
            continue;
        };
        if !field.observed {
            return Err(refuse(&format!("поле блокировки данных {given} документа")));
        }
        match fits(app, &field.types, value) {
            Some(true) => {}
            Some(false) => wrong.push((field.name == "Период", fold_name(&shown), shown)),
            None => return Err(refuse("значение поля блокировки")),
        }
    }
    if let Some(e) = refused {
        return Err(e.into());
    }
    if let Some((_, _, name)) = wrong.iter().min_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1))) {
        return Err(use_error(keys::LOCK_WRONG_VALUE_TYPE, &[space, name]).into());
    }
    for (sep, name, value) in &areas {
        let off = crate::separation_mode::condition_is_off(app, ex, sep.attribute)?;
        if !off && !crate::fo_version::separator_used(ex, app, sep.attribute)? {
            continue;
        }
        let own = crate::fo_version::separator_value(ex, app, sep.attribute, off)?
            .map_err(|why| refuse(&why))?;
        if bsl_vm::ops::equal(&own, value) {
            continue;
        }
        let (Some(given), Some(own)) = (written(value), written(&own)) else {
            return Err(refuse(&format!("значение разделителя {name}")));
        };
        return Err(wrong_area(space, &given, &own).into());
    }
    Ok(())
}

enum Set {
    Value,
    Closed,
    Absent,
}

struct Separator<'a> {
    attribute: &'a md_model::MdObject,
    folded: String,
    set: Set,
}

struct Separators<'a> {
    all: Vec<Separator<'a>>,
}

impl<'a> Separators<'a> {
    fn of(app: &'a Application, item: &Item) -> Separators<'a> {
        let model = app.model();
        let table = model
            .storage_of(item.space.obj)
            .and_then(|st| app.store().storage().try_table(st.main));
        let all = (model.config.objects.iter())
            .filter(|o| o.kind == md_model::MdKind::CommonAttribute)
            .filter(|o| crate::recordset::text(o, "DataSeparation") == Some("Separate"))
            .map(|attribute| {
                let of_space = table.is_some_and(|t| {
                    t.separators
                        .iter()
                        .any(|s| s.common_attribute == attribute.id)
                });
                let simultaneous = crate::recordset::text(attribute, "SeparatedDataUse")
                    == Some("IndependentlyAndSimultaneously");
                Separator {
                    attribute,
                    folded: fold_name(&attribute.name),
                    set: match (of_space, simultaneous && !item.space.records) {
                        (false, _) => Set::Absent,
                        (true, true) => Set::Value,
                        (true, false) => Set::Closed,
                    },
                }
            })
            .collect();
        Separators { all }
    }
}

fn source_values(ex: &mut Execution, item: &Item, column: &str) -> CallResult<Vec<Value>> {
    let source = item.source.borrow().clone();
    let table =
        ex.get_member(&source, "Колонки").is_ok() && ex.get_member(&source, "Индексы").is_ok();
    if !table {
        return Err(HostError::not_implemented(
            ITEM,
            &format!(
                "Заблокировать: разделитель {column} из источника, который не таблица значений"
            ),
        )
        .into());
    }
    let mut out = Vec::new();
    let n = match ex.call_method(&source, "Количество", &mut [], true)? {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    for i in 0..n {
        let at = Value::from(i as i64);
        let row = ex.call_method(&source, "Получить", &mut [Arg::Val(at)], true)?;
        out.push(ex.get_member(&row, column)?);
    }
    Ok(out)
}

fn source_type(sep: &Separator, space: &str, value: &Value) -> CallResult<()> {
    let of_string = (sep.attribute.prop("Type")).is_some_and(|t| match t {
        md_model::Value::Type(t) => t.string.is_some(),
        _ => false,
    });
    match value {
        Value::String(_) if !of_string => {
            let text = |lang: Lang| {
                let head = errors::render(keys::LOCK_WRONG_TABLE_VALUES, &[], lang);
                let ty = match lang {
                    Lang::Ru => "Строка",
                    Lang::En => "String",
                };
                format!("{head}{space}.{} - {ty}", sep.attribute.name)
            };
            Err(HostError::text(&text(Lang::Ru), &text(Lang::En)).into())
        }
        Value::String(_) | Value::Number(_) => Ok(()),
        _ => Err(HostError::not_implemented(
            ITEM,
            &format!(
                "Заблокировать: значение разделителя {} из источника",
                sep.attribute.name
            ),
        )
        .into()),
    }
}

fn written(v: &Value) -> Option<String> {
    Some(match v {
        Value::Number(n) => format!("{{\"N\",{n}}}"),
        Value::String(s) => format!("{{\"S\",\"{}\"}}", s.to_string_lossy().replace('"', "\"\"")),
        Value::Bool(b) => format!("{{\"B\",{}}}", i32::from(*b)),
        _ => return None,
    })
}

fn wrong_area(space: &str, given: &str, own: &str) -> HostError {
    let text = |lang: Lang| {
        let object = match lang {
            Lang::Ru => "объект",
            Lang::En => "object",
        };
        format!(
            "{}\n{object}: '{space}' = {given}{}{own}",
            errors::render(keys::WRONG_SEPARATORS, &[], lang),
            errors::render(keys::WRONG_SEPARATORS_VALUES, &[], lang)
        )
    };
    HostError::text(&text(Lang::Ru), &text(Lang::En))
}

fn use_error(key: &'static str, args: &[&str]) -> HostError {
    let mut e = HostError::text(
        &errors::render(key, args, Lang::Ru),
        &errors::render(key, args, Lang::En),
    );
    e.categories = Some(bsl_vm::CategorySet::of(&[bsl_vm::Category::ScriptUseError]));
    e
}

fn mode_value(mode: LockMode) -> Option<Value> {
    let name = match mode {
        LockMode::Exclusive => "Exclusive",
        LockMode::Shared => "Shared",
    };
    bsl_stdlib::enums::enum_value(ids()?.mode_enum, name)
}

fn mode_of(v: &Value) -> Option<LockMode> {
    let want = ids()?.mode_enum;
    let e = bsl_stdlib::enums::as_enum_value(v).filter(|e| e.type_idx() == want)?;
    match e.name_en() {
        "Exclusive" => Some(LockMode::Exclusive),
        "Shared" => Some(LockMode::Shared),
        _ => None,
    }
}

pub(crate) fn control_of(v: &Value) -> Option<LockControl> {
    let want = ids()?.control_enum;
    let e = bsl_stdlib::enums::as_enum_value(v).filter(|e| e.type_idx() == want)?;
    match e.name_en() {
        "Automatic" => Some(LockControl::Automatic),
        "Managed" => Some(LockControl::Managed),
        _ => None,
    }
}

pub(crate) fn managed_locks(app: &Application, txn: &CallTxn) -> bool {
    match app.model().config.data_lock_control_mode() {
        DataLockControlMode::Managed => true,
        DataLockControlMode::Automatic => false,
        DataLockControlMode::AutomaticAndManaged => txn.control() == Some(LockControl::Managed),
    }
}

#[derive(Clone)]
struct Entry {
    field: Value,
    value: Option<Value>,
    column: Option<String>,
}

fn entry_bytes(e: &Entry, visit: &mut dyn RetainedMemory) -> Result<(), Exception> {
    visit.value(&e.field)?;
    if let Some(v) = &e.value {
        visit.value(v)?;
    }
    if let Some(c) = &e.column {
        visit.bytes(c.capacity() as u64)?;
    }
    Ok(())
}

fn entries_census(
    entries: &Rc<RefCell<Vec<Entry>>>,
    visit: &mut dyn RetainedMemory,
) -> Result<(), Exception> {
    let list = entries.borrow();
    let bytes = slots::<Entry>(list.capacity());
    if visit.allocation(Rc::as_ptr(entries) as usize, bytes)? {
        for e in list.iter() {
            entry_bytes(e, visit)?;
        }
    }
    Ok(())
}

struct Item {
    ids: &'static Ids,
    space: Space,
    mode: Cell<LockMode>,
    source: RefCell<Value>,
    entries: Rc<RefCell<Vec<Entry>>>,
}

impl Item {
    fn new(ids: &'static Ids, space: Space) -> Item {
        Item {
            ids,
            space,
            mode: Cell::new(LockMode::Exclusive),
            source: RefCell::new(Value::Undefined),
            entries: Rc::default(),
        }
    }

    fn put(&self, entry: Entry) {
        let Ok(mut entries) = self.entries.try_borrow_mut() else {
            return;
        };
        let name = |e: &Entry| match &e.field {
            Value::String(s) => Some(fold_name(&s.to_string_lossy())),
            _ => None,
        };
        let new = name(&entry);
        let at = new
            .as_ref()
            .and_then(|n| entries.iter().position(|e| name(e).as_ref() == Some(n)));
        match at.and_then(|i| entries.get_mut(i)) {
            Some(slot) => {
                slot.value = entry.value;
                slot.column = entry.column;
            }
            None => entries.push(entry),
        }
    }

    fn other(&self, m: MemberId) -> HostError {
        other(self.ids.item, ITEM, m)
    }
}

fn field_arg(ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
    match arg_value(ex, args, 0)? {
        v @ (Value::String(_) | Value::Object(_)) => Ok(v),
        _ => Err(type_mismatch(1).into()),
    }
}

impl HostObject for Item {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.bytes((self.space.text.capacity() + self.space.key.capacity()) as u64)?;
        visit.value(&self.source.borrow())?;
        entries_census(&self.entries, visit)?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ids.item)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let ids = self.ids;
        if m == ids.data_source {
            Ok(self.source.borrow().clone())
        } else if m == ids.region {
            Ok(Value::from(self.space.text.as_str()))
        } else if m == ids.fields {
            Ok(Value::Object(Rc::new(Fields {
                ids,
                entries: self.entries.clone(),
            })))
        } else if m == ids.mode {
            mode_value(self.mode.get())
                .ok_or_else(|| internal("the mode of a lock has no value").into())
        } else {
            Err(self.other(m).into())
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if m == self.ids.mode {
            let mode = mode_of(&v).ok_or_else(crate::session::type_mismatch)?;
            self.mode.set(mode);
            Ok(())
        } else if m == self.ids.data_source {
            match v {
                Value::Object(_) | Value::Undefined => {
                    *self.source.borrow_mut() = v;
                    Ok(())
                }
                _ => Err(crate::session::type_mismatch().into()),
            }
        } else {
            Err(self.other(m).into())
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m == self.ids.set_value {
            let field = field_arg(ex, args)?;
            let value = arg_value(ex, args, 1)?;
            self.put(Entry {
                field,
                value: Some(value),
                column: None,
            });
            Ok(Value::Undefined)
        } else if m == self.ids.use_from_source {
            let field = field_arg(ex, args)?;
            let Value::String(column) = arg_value(ex, args, 1)? else {
                return Err(type_mismatch(2).into());
            };
            self.put(Entry {
                field,
                value: None,
                column: Some(column.to_string_lossy()),
            });
            Ok(Value::Undefined)
        } else {
            Err(self.other(m).into())
        }
    }
}

struct Fields {
    ids: &'static Ids,
    entries: Rc<RefCell<Vec<Entry>>>,
}

impl Fields {
    fn view(&self, i: usize) -> Option<Value> {
        let entry = self.entries.borrow().get(i).cloned()?;
        Some(Value::Object(Rc::new(FieldView {
            ids: self.ids,
            entry,
        })))
    }
}

impl HostObject for Fields {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        entries_census(&self.entries, visit)?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ids.fields_type)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(other(self.ids.fields_type, "ПоляЭлементаБлокировкиДанных", m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(other(self.ids.fields_type, "ПоляЭлементаБлокировкиДанных", m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m == self.ids.fields_count {
            Ok(Value::from(
                i64::try_from(self.entries.borrow().len()).unwrap_or(i64::MAX),
            ))
        } else if m == self.ids.fields_get {
            let at = number_index(&arg_value(ex, args, 0)?);
            at.and_then(|i| self.view(i))
                .ok_or_else(|| off_bound(true).into())
        } else {
            Err(other(self.ids.fields_type, "ПоляЭлементаБлокировкиДанных", m).into())
        }
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.entries.borrow().len())
    }

    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.view(i).ok_or_else(|| off_bound(true).into())
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        number_index(key)
            .and_then(|i| self.view(i))
            .ok_or_else(|| off_bound(false).into())
    }
}

struct FieldView {
    ids: &'static Ids,
    entry: Entry,
}

impl HostObject for FieldView {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        entry_bytes(&self.entry, visit)?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ids.field_type)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let ids = self.ids;
        if m == ids.field_field {
            Ok(self.entry.field.clone())
        } else if m == ids.field_value {
            Ok(self.entry.value.clone().unwrap_or(Value::Undefined))
        } else if m == ids.field_column {
            Ok(self
                .entry
                .column
                .as_deref()
                .map_or(Value::Undefined, Value::from))
        } else {
            Err(other(ids.field_type, "ПолеЭлементаБлокировкиДанных", m).into())
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(other(self.ids.field_type, "ПолеЭлементаБлокировкиДанных", m).into())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(other(self.ids.field_type, "ПолеЭлементаБлокировкиДанных", m).into())
    }
}

struct DataLock {
    app: Arc<Application>,
    ids: &'static Ids,
    items: RefCell<Vec<Rc<Item>>>,
}

impl DataLock {
    fn item(&self, i: usize) -> Option<Value> {
        let item = self.items.borrow().get(i).cloned()?;
        Some(Value::Object(item))
    }

    fn add(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let Value::String(text) = arg_value(ex, args, 0)? else {
            return Err(type_mismatch(1).into());
        };
        let text = text.to_string_lossy();
        let space = match parse_space(self.app.model(), &text) {
            Ok(space) => space,
            Err(Refused::Name) => return Err(bad_namespace(&text).into()),
            Err(Refused::Later(what)) => {
                return Err(HostError::not_implemented(LOCK, &format!("Добавить: {what}")).into());
            }
        };
        let item = Rc::new(Item::new(self.ids, space));
        self.items.borrow_mut().push(item.clone());
        Ok(Value::Object(item))
    }

    fn lock(&self, ex: &mut Execution) -> CallResult<Value> {
        let txn = CallTxn::of_call(ex).ok_or_else(|| internal("a data lock outside of a call"))?;
        if !txn.active() || !managed_locks(&self.app, &txn) {
            return Err(l5_text(keys::DATALOCK_OUTSIDE_TRANSACTION).into());
        }
        txn.check().map_err(|e| e.host())?;
        let items: Vec<Rc<Item>> = self.items.borrow().clone();
        for item in &items {
            check_source(ex, item)?;
            check_fields(ex, &self.app, item)?;
        }
        let wait = self.app.options().lock_timeout;
        for item in items {
            if has_range(&item) {
                let own = txn.lock_owner();
                let mine = item.mode.get();
                if self
                    .app
                    .locks()
                    .holders(&item.space.key)
                    .iter()
                    .any(|(owner, mode)| {
                        Some(*owner) != own
                            && (mine == LockMode::Exclusive || *mode == LockMode::Exclusive)
                    })
                {
                    return Err(HostError::not_implemented(
                        ITEM,
                        "Заблокировать: диапазон при блокировке другого сеанса",
                    )
                    .into());
                }
            }
            if txn
                .lock(self.app.locks(), &item.space.key, item.mode.get(), wait)
                .is_err()
            {
                let e = conflict().into();
                txn.note_failure(ex, &e);
                txn.poison();
                return Err(e);
            }
        }
        Ok(Value::Undefined)
    }

    fn other(&self, m: MemberId) -> HostError {
        other(self.ids.lock, LOCK, m)
    }
}

impl HostObject for DataLock {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        let items = self.items.borrow();
        visit.bytes(slots::<Rc<Item>>(items.capacity()))?;
        for item in items.iter() {
            visit.value(&Value::Object(item.clone()))?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ids.lock)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.other(m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(self.other(m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m == self.ids.add {
            self.add(ex, args)
        } else if m == self.ids.lock_it {
            self.lock(ex)
        } else if m == self.ids.count {
            Ok(Value::from(
                i64::try_from(self.items.borrow().len()).unwrap_or(i64::MAX),
            ))
        } else if m == self.ids.get {
            let at = number_index(&arg_value(ex, args, 0)?);
            at.and_then(|i| self.item(i))
                .ok_or_else(|| off_bound(true).into())
        } else {
            Err(self.other(m).into())
        }
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.borrow().len())
    }

    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i).ok_or_else(|| off_bound(true).into())
    }

    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        number_index(key)
            .and_then(|i| self.item(i))
            .ok_or_else(|| off_bound(false).into())
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    crate::object_locks::register(app, reg);
    let Some(ids) = ids() else {
        return;
    };
    let app = app.clone();
    reg.type_impl(
        ids.lock,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(Value::Object(Rc::new(DataLock {
                    app: app.clone(),
                    ids,
                    items: RefCell::default(),
                })))
            })),
        },
    );
}

pub(crate) fn lock_for_write(
    app: &Application,
    txn: &CallTxn,
    def: &ObjDef,
) -> Result<(), Conflict> {
    txn.lock(
        app.locks(),
        &space_key(def),
        LockMode::Exclusive,
        app.options().lock_timeout,
    )
}

fn object_of(app: &Application, table: TableId) -> Option<&ObjDef> {
    let map = app.store().storage();
    let mut info = map.try_table(table)?;
    while let Some(owner) = info.owner {
        info = map.try_table(owner)?;
    }
    let def = app.model().obj(app.model().by_uuid(info.md?)?);
    lockable(def.kind).then_some(def)
}

pub(crate) fn lock_tables(
    app: &Application,
    txn: &CallTxn,
    tables: &[TableId],
    for_update: bool,
) -> Result<(), Conflict> {
    if !txn.active() {
        return Ok(());
    }
    let wait = app.options().lock_timeout;
    let mode = if for_update && !managed_locks(app, txn) {
        LockMode::Exclusive
    } else {
        LockMode::Shared
    };
    for &table in tables {
        let Some(def) = object_of(app, table) else {
            continue;
        };
        txn.lock(app.locks(), &space_key(def), mode, wait)?;
    }
    Ok(())
}
