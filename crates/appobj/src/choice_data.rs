use crate::Application;
use crate::meta::arg_value;
use crate::model::{CodeType, ObjId, ObjKind};
use bsl_prim::Str;
use bsl_vm::{Arg, CallError, CallResult, Execution, HostError, Place, Value};

const HANDLER: &str = "ОбработкаПолученияДанныхВыбора";
const HANDLER_EN: &str = "ChoiceDataGetProcessing";
const METHOD: &str = "ПолучитьДанныеВыбора";

fn refusal(app: &Application, obj: ObjId, why: &str) -> HostError {
    let def = app.model().obj(obj);
    HostError::not_implemented(
        &format!("{}Менеджер", def.kind.name(bsl_vm::Lang::Ru)),
        &format!("{METHOD}: {why}"),
    )
}

pub(crate) fn get(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    args: &mut [Arg],
) -> CallResult<Value> {
    let params = arg_value(ex, args, 0)?;
    if bsl_stdlib::structure_fields(&params).is_none() {
        return Err(crate::meta::type_mismatch(1).into());
    }
    if crate::session::call_ctx(ex).is_none() {
        return Err(refusal(app, obj, "вне вызова").into());
    }
    if let Some(why) = extension(app, obj).or_else(|| subscription(app, obj)) {
        return Err(refusal(app, obj, &why).into());
    }
    let Some(module) = app
        .modules()
        .of_object(obj, md_model::ModuleKind::ManagerModule)
    else {
        return standard(ex, app, obj, &params);
    };
    let compiled = app
        .modules()
        .compiled_or_fatal(module, ex.lang())
        .map_err(CallError::Exc)?;
    let Some(name) = [HANDLER, HANDLER_EN]
        .iter()
        .find_map(|n| compiled.method(n).map(|(_, m)| m.name.name.to_string()))
    else {
        return standard(ex, app, obj, &params);
    };
    let inst = app.instance_in_call(ex, module).map_err(CallError::Exc)?;
    let data = Place::temp(Value::Undefined);
    let keep_standard = Place::temp(Value::Bool(true));
    let mut call_args = [
        Arg::Place(data.clone()),
        Arg::Val(params.clone()),
        Arg::Place(keep_standard.clone()),
    ];
    ex.call(&inst, &name, &mut call_args)
        .map_err(CallError::Exc)?;
    if !matches!(keep_standard.temp_value(), Some(Value::Bool(false))) {
        return standard(ex, app, obj, &params);
    }
    match data.temp_value() {
        Some(v) if bsl_stdlib::value_list_items(&v).is_some() => Ok(v),
        _ => Err(refusal(app, obj, "ДанныеВыбора не список значений").into()),
    }
}

fn subscription(app: &Application, obj: ObjId) -> Option<String> {
    crate::events::has_manager_subscription(app, app.model().obj(obj), HANDLER_EN)
        .then(|| format!("подписка на {HANDLER}"))
}

pub fn has_handler(ex: &Execution, app: &Application, obj: ObjId) -> bool {
    if subscription(app, obj).is_some() {
        return true;
    }
    let Some(module) = app
        .modules()
        .of_object(obj, md_model::ModuleKind::ManagerModule)
    else {
        return false;
    };
    app.modules()
        .compiled_or_fatal(module, ex.lang())
        .is_ok_and(|c| [HANDLER, HANDLER_EN].iter().any(|n| c.method(n).is_some()))
}

pub struct FieldRequest {
    pub search: Option<String>,
    pub limit_text: Option<bool>,
    pub pick: Pick,
    pub filter: Vec<(String, Value)>,
    pub extra: Vec<(String, Value)>,
    pub way: Option<Mode>,
}

pub enum FieldChoice {
    List(Value),
    Nothing,
    Standard {
        search: Option<String>,
        pick: Pick,
        filter: Vec<(String, Value)>,
        way: Option<Mode>,
    },
}

pub fn for_field(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    request: FieldRequest,
) -> CallResult<Result<FieldChoice, String>> {
    if crate::session::call_ctx(ex).is_none() {
        return Ok(Err("вне вызова".to_string()));
    }
    if let Some(why) = extension(app, obj).or_else(|| subscription(app, obj)) {
        return Ok(Err(why));
    }
    let FieldRequest {
        search,
        limit_text,
        pick,
        filter,
        extra,
        way: asked_way,
    } = request;
    let module = app
        .modules()
        .of_object(obj, md_model::ModuleKind::ManagerModule);
    let handler = match module {
        Some(module) => {
            let compiled = app
                .modules()
                .compiled_or_fatal(module, ex.lang())
                .map_err(CallError::Exc)?;
            [HANDLER, HANDLER_EN]
                .iter()
                .find_map(|n| compiled.method(n).map(|(_, m)| m.name.name.to_string()))
                .map(|name| (module, name))
        }
        None => None,
    };
    let Some((module, name)) = handler else {
        return Ok(
            known_fields(app, obj, filter).map(|filter| FieldChoice::Standard {
                search,
                pick,
                filter,
                way: asked_way,
            }),
        );
    };
    let structure = |ex: &mut Execution, items: Vec<(String, Value)>| -> CallResult<Value> {
        let of = ex.construct_by_name("Структура", &mut [])?;
        for (key, v) in items.into_iter().filter(|(key, _)| is_name(key)) {
            ex.call_method(
                &of,
                "Вставить",
                &mut [Arg::Val(Value::from(key.as_str())), Arg::Val(v)],
                false,
            )?;
        }
        Ok(of)
    };
    let mut items = extra;
    let of_filter = structure(ex, filter.clone())?;
    items.push(("Отбор".into(), of_filter));
    items.push((
        "СтрокаПоиска".into(),
        search.as_deref().map(Value::from).unwrap_or_default(),
    ));
    let asked = asked_way.and_then(|w| {
        let name = match w {
            Mode::Begin => "Начало",
            Mode::AnyPart => "ЛюбаяЧасть",
        };
        bsl_stdlib::api::system_enum_value("СпособПоискаСтрокиПриВводеПоСтроке", name)
    });
    items.push(("СпособПоискаСтроки".into(), asked.unwrap_or_default()));
    items.push(("ПолнотекстовыйПоиск".into(), Value::Undefined));
    if search.is_some() {
        items.push((
            "ОграничиватьСтрокуПоиска".into(),
            Value::Bool(limit_text.unwrap_or(true)),
        ));
        let b = &app.model().obj(obj).behavior;
        if b.hierarchical && b.hierarchy_folders {
            let v = match pick {
                Pick::Folders => "Группы",
                Pick::Items => "Элементы",
                Pick::FoldersAndItems => "ГруппыИЭлементы",
            };
            let e = bsl_stdlib::api::system_enum_value("ИспользованиеГруппИЭлементов", v)
                .unwrap_or(Value::Undefined);
            items.push(("ВыборГруппИЭлементов".into(), e));
        }
    }
    let params = structure(ex, items)?;
    let inst = app.instance_in_call(ex, module).map_err(CallError::Exc)?;
    let data = Place::temp(Value::Undefined);
    let keep_standard = Place::temp(Value::Bool(true));
    let mut call_args = [
        Arg::Place(data.clone()),
        Arg::Val(params.clone()),
        Arg::Place(keep_standard.clone()),
    ];
    ex.call(&inst, &name, &mut call_args)
        .map_err(CallError::Exc)?;
    if matches!(keep_standard.temp_value(), Some(Value::Bool(false))) {
        return Ok(Ok(match data.temp_value() {
            Some(v) if bsl_stdlib::value_list_items(&v).is_some_and(|l| !l.is_empty()) => {
                FieldChoice::List(v)
            }
            _ => FieldChoice::Nothing,
        }));
    }
    let left = |key: &str| {
        bsl_stdlib::structure_fields(&params)
            .unwrap_or_default()
            .into_iter()
            .find(|(k, _)| bsl_prim::fold_name(k) == bsl_prim::fold_name(key))
            .map(|(_, v)| v)
            .unwrap_or_default()
    };
    let of_handler = left("Отбор");
    let filter = bsl_stdlib::structure_fields(&of_handler)
        .filter(|_| !bsl_stdlib::is_fixed_structure(&of_handler))
        .unwrap_or(filter);
    Ok(
        known_fields(app, obj, filter).map(|filter| FieldChoice::Standard {
            search: match left("СтрокаПоиска") {
                Value::String(s) => Some(s.to_string_lossy()),
                _ => search.map(|_| String::new()),
            },
            pick: picked(&left("ВыборГруппИЭлементов")).unwrap_or(pick),
            filter,
            way: way(&left("СпособПоискаСтроки")),
        }),
    )
}

fn is_name(key: &str) -> bool {
    !key.starts_with(|c: char| c.is_numeric())
        && !key.is_empty()
        && key.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn known_fields(
    app: &Application,
    obj: ObjId,
    filter: Vec<(String, Value)>,
) -> Result<Vec<(String, Value)>, String> {
    let of = app.model().obj(obj);
    let find = |fields: &[crate::model::FieldDef], name: &str| {
        let name = bsl_prim::fold_name(name);
        fields
            .iter()
            .find(|f| {
                let std = f.std.map(crate::model::StdAttr::names);
                bsl_prim::fold_name(&f.name) == name
                    || std.is_some_and(|(ru, en)| {
                        [ru, en].iter().any(|n| bsl_prim::fold_name(n) == name)
                    })
            })
            .map(|f| f.name.clone())
    };
    let mut out = Vec::with_capacity(filter.len());
    for (name, v) in filter {
        let predefined = crate::model::StdAttr::PredefinedDataName.names();
        if [predefined.0, predefined.1]
            .iter()
            .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
        {
            return Err(format!("отбор по полю {name}"));
        }
        if let Some(own) = find(&of.fields, &name) {
            let v = match bsl_stdlib::value_list_items(&v) {
                Some(l) => bsl_stdlib::new_array(l.into_iter().map(|(v, _, _)| v).collect()),
                None => v,
            };
            out.push((own, v));
        } else if ["ВерсияДанных", "DataVersion"]
            .iter()
            .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
        {
            return Err(format!("отбор по полю {name}"));
        } else if find(&of.common, &name).is_some() {
            return Err(format!("отбор по общему реквизиту {name}"));
        }
    }
    Ok(out)
}

fn picked(v: &Value) -> Option<Pick> {
    let is = |name: &str| {
        bsl_stdlib::api::system_enum_value("ИспользованиеГруппИЭлементов", name)
            .is_some_and(|e| bsl_vm::ops::equal(&e, v))
    };
    if is("Группы") {
        Some(Pick::Folders)
    } else if is("Элементы") {
        Some(Pick::Items)
    } else if is("ГруппыИЭлементы") {
        Some(Pick::FoldersAndItems)
    } else {
        None
    }
}

pub fn filter_condition(filter: &[(String, Value)]) -> (String, Vec<(String, Value)>) {
    let mut cond = String::new();
    let mut params = Vec::with_capacity(filter.len());
    for (k, (field, v)) in filter.iter().enumerate() {
        if bsl_stdlib::array_items(v).is_some() {
            cond.push_str(&format!(" И Т.{field} В (&Отбор{k})"));
        } else {
            cond.push_str(&format!(" И Т.{field} = &Отбор{k}"));
        }
        params.push((format!("Отбор{k}"), v.clone()));
    }
    (cond, params)
}

pub(crate) fn standard(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    params: &Value,
) -> CallResult<Value> {
    let asked = params_of(app, obj, params)?;
    let found = match &asked.text {
        Some(text) => {
            let hits = by_string(ex, app, obj, text, asked.way, asked.pick, &asked.filter, 10)?;
            let mut found = Vec::with_capacity(hits.len());
            for h in hits {
                let shown = formatted(ex, &h.markup)?;
                found.push((h.value, shown, h.marked));
            }
            found
        }
        None => whole(ex, app, obj, asked.pick, &asked.filter)?,
    };
    let list = ex.construct_by_name("СписокЗначений", &mut [])?;
    for (value, shown, marked) in found {
        let value = if marked {
            let of = ex.construct_by_name("Структура", &mut [])?;
            for (key, v) in [("Значение", value), ("ПометкаУдаления", Value::Bool(true))]
            {
                ex.call_method(
                    &of,
                    "Вставить",
                    &mut [Arg::Val(Value::from(key)), Arg::Val(v)],
                    false,
                )?;
            }
            of
        } else {
            value
        };
        ex.call_method(
            &list,
            "Добавить",
            &mut [Arg::Val(value), Arg::Val(shown)],
            false,
        )?;
    }
    Ok(list)
}

struct Asked {
    text: Option<String>,
    pick: Pick,
    filter: Vec<(String, Value)>,
    way: Option<Mode>,
}

fn params_of(app: &Application, obj: ObjId, params: &Value) -> CallResult<Asked> {
    let fields =
        bsl_stdlib::structure_fields(params).ok_or_else(|| crate::meta::type_mismatch(1))?;
    let mut asked = Asked {
        text: None,
        pick: Pick::FoldersAndItems,
        filter: Vec::new(),
        way: None,
    };
    let is = |key: &str, name: &str| bsl_prim::fold_name(key) == bsl_prim::fold_name(name);
    for (key, v) in fields {
        if is(&key, "СтрокаПоиска") {
            asked.text = match &v {
                Value::String(s) => Some(s.to_string_lossy()),
                Value::Undefined => None,
                _ => {
                    return Err(
                        refusal(app, obj, "стандартная обработка: СтрокаПоиска не строка").into(),
                    );
                }
            };
        } else if is(&key, "Отбор") {
            if matches!(v, Value::Undefined) {
                continue;
            }
            let Some(items) = bsl_stdlib::structure_fields(&v) else {
                return Err(refusal(app, obj, "стандартная обработка: Отбор не структура").into());
            };
            asked.filter = known_fields(app, obj, items)
                .map_err(|why| refusal(app, obj, &format!("стандартная обработка: {why}")))?;
        } else if is(&key, "ВыборГруппИЭлементов") {
            asked.pick = picked(&v).unwrap_or(Pick::FoldersAndItems);
        } else if is(&key, "СпособПоискаСтроки") {
            asked.way = way(&v);
        }
    }
    Ok(asked)
}

fn whole(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    pick: Pick,
    filter: &[(String, Value)],
) -> CallResult<Vec<(Value, Value, bool)>> {
    let model = app.model();
    let def = model.obj(obj);
    if def.kind != ObjKind::Catalog {
        return Err(refuse("не справочник").into());
    }
    if crate::rights::read_is_denied(ex, app, def.md)? {
        return Ok(Vec::new());
    }
    let b = &def.behavior;
    let by_code = model
        .config
        .objects
        .iter()
        .find(|o| o.id == def.md)
        .and_then(|o| match o.prop("DefaultPresentation") {
            Some(md_model::Value::Text(t)) => Some(t == "AsCode"),
            _ => None,
        })
        .unwrap_or(false);
    let order = if b.description_length > 0 && !(by_code && b.code_length > 0) {
        "Т.Наименование, "
    } else if b.code_length > 0 {
        "Т.Код, "
    } else {
        ""
    };
    let groups = groups(b.hierarchical, b.hierarchy_folders, pick)?;
    let (cond, params) = filter_condition(filter);
    let q = format!(
        "ВЫБРАТЬ РАЗРЕШЕННЫЕ Т.Ссылка КАК Ссылка, Т.ПометкаУдаления КАК ПометкаУдаления ИЗ Справочник.{} КАК Т \
         ГДЕ ИСТИНА{groups}{cond} УПОРЯДОЧИТЬ ПО {order}Т.Ссылка",
        def.name
    );
    let result = crate::regread::catalog_choice_data(ex, &q, params)?;
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut out = Vec::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        ex.charge(1)?;
        let value = ex.get_member(&sel, "Ссылка")?;
        let marked = matches!(ex.get_member(&sel, "ПометкаУдаления")?, Value::Bool(true));
        let shown = Value::String(ex.present(&value)?);
        out.push((value, shown, marked));
    }
    Ok(out)
}

fn groups(hierarchical: bool, folders: bool, pick: Pick) -> Result<&'static str, HostError> {
    Ok(match (hierarchical, pick) {
        (false, _) | (true, Pick::FoldersAndItems) => "",
        (true, Pick::Folders) if folders => " И Т.ЭтоГруппа",
        (true, Pick::Items) if folders => " И НЕ Т.ЭтоГруппа",
        (true, Pick::Items) => "",
        _ => return Err(refuse("выбор групп в иерархии элементов")),
    })
}

fn extension(app: &Application, obj: ObjId) -> Option<String> {
    if !app.modules().extension_managers(obj).is_empty() {
        return Some("модуль менеджера расширения".to_string());
    }
    let def = app.model().obj(obj);
    let module = bsl_prim::fold_name(&format!(
        "{}.{}.ManagerModule",
        def.kind.md_kind().as_str(),
        def.name
    ));
    app.options()
        .extensions
        .iter()
        .find(|e| {
            e.intercepts
                .iter()
                .any(|x| bsl_prim::fold_name(&x.module) == module)
        })
        .map(|e| format!("расширение «{}» перехватывает модуль менеджера", e.name))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Folders,
    Items,
    FoldersAndItems,
}

#[derive(Clone, Debug)]
pub struct ChoiceItem {
    pub value: Value,
    pub markup: String,
    pub marked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Begin,
    AnyPart,
}

fn way(v: &Value) -> Option<Mode> {
    let is = |name: &str| {
        bsl_stdlib::api::system_enum_value("СпособПоискаСтрокиПриВводеПоСтроке", name)
            .is_some_and(|e| bsl_vm::ops::equal(&e, v))
    };
    if is("Начало") {
        Some(Mode::Begin)
    } else if is("ЛюбаяЧасть") {
        Some(Mode::AnyPart)
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Field {
    Description,
    Code,
    Attribute(String),
}

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(
        "СправочникМенеджер",
        &format!("{METHOD}: стандартная обработка: {what}"),
    )
}

fn fields(list: &[String], name: &str) -> Result<Vec<Field>, HostError> {
    let prefix = format!("Catalog.{name}.");
    list.iter()
        .map(|f| match f.strip_prefix(&prefix) {
            Some("StandardAttribute.Description") => Ok(Field::Description),
            Some("StandardAttribute.Code") => Ok(Field::Code),
            Some(a) if a.starts_with("Attribute.") => {
                Ok(Field::Attribute(a["Attribute.".len()..].to_string()))
            }
            _ => Err(refuse(&format!("поле ввода по строке {f}"))),
        })
        .collect()
}

fn like_escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '%' | '_' | '[' | ']' | '~') {
            out.push('~');
        }
        out.push(c);
    }
    out
}

fn escaped(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("<<"),
            '>' => out.push_str(">>"),
            c => out.push(c),
        }
    }
}

fn marks(value: &str, text: &str, mode: Mode) -> Option<Vec<(usize, usize)>> {
    let v: Vec<char> = value.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let fold = |c: char| -> Option<char> {
        let mut l = c.to_lowercase();
        let f = l.next()?;
        l.next().is_none().then_some(f)
    };
    let fv: Vec<char> = v.iter().map(|c| fold(*c)).collect::<Option<_>>()?;
    let ft: Vec<char> = t.iter().map(|c| fold(*c)).collect::<Option<_>>()?;
    if ft.is_empty() || ft.len() > fv.len() {
        return Some(Vec::new());
    }
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i + ft.len() <= fv.len() {
        if fv.get(i..i + ft.len()) == Some(ft.as_slice()) {
            match spans.last_mut() {
                Some(last) if last.1 == i => last.1 = i + ft.len(),
                _ => spans.push((i, i + ft.len())),
            }
            if mode == Mode::Begin {
                break;
            }
            i += ft.len();
        } else if mode == Mode::Begin {
            break;
        } else {
            i += 1;
        }
    }
    Some(spans)
}

fn word_marks(value: &str, text: &str) -> Option<Vec<(usize, usize)>> {
    let mut found = Vec::new();
    for word in text.split_whitespace() {
        found.extend(marks(value, word, Mode::AnyPart)?);
    }
    found.sort_unstable();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for (from, to) in found {
        match spans.last_mut() {
            Some(last) if last.1 >= from => last.1 = last.1.max(to),
            _ => spans.push((from, to)),
        }
    }
    Some(spans)
}

fn markup(value: &str, other: &str, text: &str, mode: Mode) -> Result<String, HostError> {
    let (value, other) = (value.trim_end(), other.trim_end());
    let spans = if text.trim().is_empty() {
        Some(Vec::new())
    } else if mode == Mode::AnyPart {
        word_marks(value, text)
    } else {
        marks(value, text, mode)
    }
    .ok_or_else(|| refuse("регистр знака меняет длину"))?;
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    let part = |from: usize, to: usize| -> String {
        chars.get(from..to).unwrap_or_default().iter().collect()
    };
    for (b, e) in spans {
        escaped(&part(at, b), &mut out);
        out.push_str("<b><colorstyle -46>");
        escaped(&part(b, e), &mut out);
        out.push_str("</></>");
        at = e;
    }
    escaped(&part(at, chars.len()), &mut out);
    if !other.is_empty() {
        out.push_str(" (");
        out.push_str(other);
        out.push(')');
    }
    Ok(out)
}

fn text_of(ex: &mut Execution, sel: &Value, name: &str) -> CallResult<String> {
    Ok(match ex.get_member(sel, name)? {
        Value::String(s) => s.to_string_lossy(),
        v => ex.present(&v)?.to_string_lossy(),
    })
}

const MAX_CHARS: usize = 1000;
const MAX_WORDS: usize = 32;

struct Pass<'a> {
    fields: Vec<&'a Field>,
    patterns: Vec<String>,
    inner: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn by_string(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    text: &str,
    way: Option<Mode>,
    pick: Pick,
    filter: &[(String, Value)],
    limit: usize,
) -> CallResult<Vec<ChoiceItem>> {
    let model = app.model();
    let def = model.obj(obj);
    if def.kind != ObjKind::Catalog {
        return Err(refuse("не справочник").into());
    }
    if crate::rights::read_is_denied(ex, app, def.md)? {
        return Ok(Vec::new());
    }
    let b = &def.behavior;
    let (coded, named) = (b.code_length > 0, b.description_length > 0);
    let numeric = coded && b.code_type != CodeType::String;
    let md = model
        .config
        .objects
        .iter()
        .find(|o| o.id == def.md)
        .ok_or_else(|| refuse("метаданные справочника"))?;
    let list = match md.prop("InputByString") {
        Some(md_model::Value::FieldList(l)) => l.clone(),
        _ => return Err(refuse("ввод по строке без полей").into()),
    };
    let fields = fields(&list, &def.name)?;
    let mode = match (way, md.prop("SearchStringModeOnInputByString")) {
        (Some(way), _) => way,
        (None, Some(md_model::Value::Text(t))) if t == "Begin" => Mode::Begin,
        (None, Some(md_model::Value::Text(t))) if t == "AnyPart" => Mode::AnyPart,
        _ => return Err(refuse("способ поиска строки").into()),
    };
    let groups = groups(b.hierarchical, b.hierarchy_folders, pick)?;
    if text.encode_utf16().count() > MAX_CHARS
        || mode == Mode::AnyPart && text.split_whitespace().count() > MAX_WORDS
    {
        return Err(HostError::text(
            "Слишком сложный поисковый запрос.",
            "The search request is too complicated.",
        )
        .into());
    }
    let words: Vec<String> = text.split_whitespace().map(like_escaped).collect();
    let column = |field: &Field| match field {
        Field::Description => "Наименование".to_string(),
        Field::Code => "Код".to_string(),
        Field::Attribute(a) => a.clone(),
    };
    let texts = || fields.iter().filter(|f| !(numeric && **f == Field::Code));
    let each = |pattern: String, inner: bool| {
        texts()
            .map(|f| Pass {
                fields: vec![f],
                patterns: vec![pattern.clone()],
                inner,
            })
            .collect::<Vec<_>>()
    };
    let passes: Vec<Pass> = match (mode, words.as_slice()) {
        (Mode::Begin, _) => each(format!("{}%", like_escaped(text)), false),
        (Mode::AnyPart, []) => each("%".to_string(), false),
        (Mode::AnyPart, [word]) => {
            let mut passes = each(format!("{word}%"), false);
            passes.extend(each(format!("_%{word}%"), true));
            passes
        }
        (Mode::AnyPart, words) => vec![Pass {
            fields: texts().collect(),
            patterns: words.iter().map(|w| format!("%{w}%")).collect(),
            inner: false,
        }],
    };
    let (cond, of_filter) = filter_condition(filter);
    if numeric && fields.contains(&Field::Code) {
        let numbers: Vec<&str> = match mode {
            Mode::Begin => vec![text.trim()],
            Mode::AnyPart => text.split_whitespace().collect(),
        };
        for digits in numbers {
            if !(1..=38).contains(&digits.len()) || !digits.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let q = format!(
                "ВЫБРАТЬ РАЗРЕШЕННЫЕ ПЕРВЫЕ 1 Т.Ссылка КАК Ссылка ИЗ Справочник.{} КАК Т ГДЕ Т.Код = {digits}{groups}{cond}",
                def.name
            );
            let result = crate::regread::catalog_choice_data(ex, &q, of_filter.clone())?;
            if !matches!(
                ex.call_method(&result, "Пустой", &mut [], true)?,
                Value::Bool(true)
            ) {
                return Err(refuse("найден по числовому коду").into());
            }
        }
    }
    let (mut starting, mut inside): (Vec<ChoiceItem>, Vec<ChoiceItem>) = Default::default();
    for Pass {
        fields: pass,
        patterns,
        inner,
    } in &passes
    {
        let enough = if *inner {
            inside.len() >= limit
        } else {
            mode == Mode::Begin && starting.len() >= limit
        };
        if enough {
            continue;
        }
        let Some(first) = pass.first() else {
            continue;
        };
        let mut params: Vec<(String, Value)> = patterns
            .iter()
            .enumerate()
            .map(|(k, p)| (format!("Строка{k}"), Value::String(Str::from(p.as_str()))))
            .collect();
        params.extend(of_filter.iter().cloned());
        let like = (0..patterns.len())
            .map(|k| {
                let any: Vec<String> = pass
                    .iter()
                    .map(|f| format!("Т.{} ПОДОБНО &Строка{k} СПЕЦСИМВОЛ \"~\"", column(f)))
                    .collect();
                format!("({})", any.join(" ИЛИ "))
            })
            .collect::<Vec<_>>()
            .join(" И ");
        let found: String = pass
            .iter()
            .enumerate()
            .map(|(k, f)| format!("Т.{} КАК Найдено{k}, ", column(f)))
            .collect();
        let q = format!(
            "ВЫБРАТЬ РАЗРЕШЕННЫЕ ПЕРВЫЕ {} Т.Ссылка КАК Ссылка, {found}{name}{code}\
             Т.ПометкаУдаления КАК ПометкаУдаления ИЗ Справочник.{} КАК Т ГДЕ {like}{groups}{cond} \
             УПОРЯДОЧИТЬ ПО Т.{order}",
            limit,
            def.name,
            name = if named {
                "Т.Наименование КАК Наименование, "
            } else {
                ""
            },
            code = if coded {
                "Т.Код КАК Код, "
            } else {
                ""
            },
            order = if patterns.len() > 1 {
                "Ссылка".to_string()
            } else {
                column(first)
            },
        );
        let result = crate::regread::catalog_choice_data(ex, &q, params)?;
        let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
        while matches!(
            ex.call_method(&sel, "Следующий", &mut [], true)?,
            Value::Bool(true)
        ) {
            let value = ex.get_member(&sel, "Ссылка")?;
            if starting
                .iter()
                .chain(&inside)
                .any(|h| bsl_vm::ops::equal(&h.value, &value))
            {
                continue;
            }
            let marked = matches!(ex.get_member(&sel, "ПометкаУдаления")?, Value::Bool(true));
            let name = if named {
                text_of(ex, &sel, "Наименование")?
            } else {
                String::new()
            };
            let code = if coded {
                text_of(ex, &sel, "Код")?
            } else {
                String::new()
            };
            let mut shown: Option<(&Field, String)> = None;
            for (k, field) in pass.iter().enumerate() {
                let found = text_of(ex, &sel, &format!("Найдено{k}"))?;
                let has = pass.len() == 1
                    || !word_marks(&found, text)
                        .ok_or_else(|| refuse("регистр знака меняет длину"))?
                        .is_empty();
                if has || shown.is_none() {
                    shown = Some((*field, found));
                }
                if has {
                    break;
                }
            }
            let Some((field, found)) = shown else {
                continue;
            };
            let other = match field {
                Field::Description => &code,
                Field::Code => &name,
                Field::Attribute(_) if named => &name,
                Field::Attribute(_) => &code,
            };
            let markup = markup(&found, other, text, mode)?;
            if *inner { &mut inside } else { &mut starting }.push(ChoiceItem {
                value,
                markup,
                marked,
            });
        }
    }
    starting.truncate(limit.saturating_sub(inside.len()).max(limit.div_ceil(2)));
    starting.extend(inside);
    starting.truncate(limit);
    Ok(starting)
}

pub fn formatted(ex: &mut Execution, markup: &str) -> CallResult<Value> {
    let t = platform_catalog::catalog()
        .find_type("ФорматированнаяСтрока")
        .and_then(|t| platform_catalog::catalog().type_info(t).guid)
        .ok_or_else(|| refuse("тип ФорматированнаяСтрока"))?;
    let guid = bsl_stdlib::values::uuid_string(&t);
    let text = format!("{{\"#\",{guid},1,\"{}\"}}", markup.replace('"', "\"\""));
    Ok(ex.call_global(
        "ЗначениеИзСтрокиВнутр",
        &mut [Arg::Val(Value::from(text.as_str()))],
    )?)
}
