use crate::field::{Kind, path_of};
use bsl_prim::{BslDate, Str};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value,
};
use query_syntax::{ParseMode, ScriptVariant, ast};
use std::any::Any;
use std::rc::Rc;

const COMPOSER: &str = "DataCompositionTemplateComposer";
const GENERATOR: &str = "ГенераторМакетаКомпоновкиДанных";
const VC_GENERATOR: &str = "ГенераторМакетаКомпоновкиДанныхДляКоллекцииЗначений";
const TEMPLATE: &str = "DataCompositionTemplate";
const DATA_SETS: &str = "DataCompositionTemplateDataSets";
const DATA_SET: &str = "DataCompositionTemplateDataSetQuery";
const PARAMS: &str = "DataCompositionTemplateParameterValues";
const PARAM: &str = "DataCompositionTemplateParameterValue";

pub(crate) fn catalog_type(id: &str) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(id)
}

fn type_name(id: &str) -> &'static str {
    catalog_type(id).map_or("", |t| {
        platform_catalog::catalog().type_info(t).name_ru.as_str()
    })
}

pub(crate) fn refuse(id: &str, what: &str) -> CallError {
    HostError::not_implemented(type_name(id), what).into()
}

pub(crate) fn no(what: &str) -> CallError {
    refuse(COMPOSER, &format!("Выполнить: {what}"))
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = platform_catalog::catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_en.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_en.as_str())
    }
}

pub(crate) fn is(v: &Value, id: &str) -> bool {
    catalog_type(id).is_some_and(|t| v.type_id() == TypeId::of_catalog(t))
}

pub(crate) fn items(ex: &mut Execution, v: &Value) -> CallResult<Vec<Value>> {
    let Value::Object(o) = v else {
        return Ok(Vec::new());
    };
    let n = o.iter_len(ex).unwrap_or(0);
    (0..n).map(|i| o.iter_get(ex, i)).collect()
}

pub(crate) fn items_of(ex: &mut Execution, v: &Value, name: &str) -> CallResult<Vec<Value>> {
    let c = get(ex, v, name)?;
    items(ex, &c)
}

pub(crate) fn elements(ex: &mut Execution, v: &Value, name: &str) -> CallResult<Vec<Value>> {
    let c = get(ex, v, name)?;
    items_of(ex, &c, "Элементы")
}

pub(crate) fn get(ex: &mut Execution, v: &Value, name: &str) -> CallResult<Value> {
    Ok(ex.get_member(v, name)?)
}

pub(crate) fn text(ex: &mut Execution, v: &Value, name: &str) -> CallResult<String> {
    Ok(match get(ex, v, name)? {
        Value::String(s) => s.to_string_lossy(),
        other => ex.present(&other)?.to_string_lossy(),
    })
}

pub(crate) fn used(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    Ok(matches!(get(ex, v, "Использование")?, Value::Bool(true)))
}

pub(crate) fn enum_name(v: &Value) -> Option<&'static str> {
    v.as_object()?
        .as_any()
        .downcast_ref::<bsl_stdlib::enums::EnumValue>()
        .map(|e| e.name_en())
}

pub(crate) fn fold(s: &str) -> String {
    bsl_prim::fold_name(s)
}

#[derive(Clone, Debug)]
pub(crate) struct Resource {
    pub path: String,
    pub title: String,
    pub agg: crate::aggregate::Agg,
}

#[derive(Clone, Debug)]
pub(crate) struct Total {
    pub path: String,
    pub arg: String,
    pub agg: crate::aggregate::Agg,
    pub groups: Option<Vec<String>>,
}

#[derive(Clone, Debug)]
pub(crate) struct ChartPlan {
    pub group: String,
    pub presentation: Option<String>,
    pub day_addition: bool,
    pub format: Option<String>,
    pub color_priority: bool,
    pub legend: Option<&'static str>,
    pub points_scale: Option<String>,
    pub values_scale: Option<String>,
    pub spline: Option<&'static str>,
    pub save_colors: bool,
    pub marker: Option<&'static str>,
    pub trendlines: Option<String>,
    pub order: Vec<(String, bool)>,
    pub chart_type: Value,
    pub resources: Vec<usize>,
    pub series: Option<(String, Option<String>)>,
    pub palette: Option<&'static str>,
}

#[derive(Debug)]
pub(crate) struct Plan {
    pub query: String,
    pub params: Vec<(String, Value)>,
    pub resources: Vec<Resource>,
    pub charts: Vec<ChartPlan>,
    pub data_params: Vec<(String, Value)>,
    pub vc: bool,
    pub set_name: Option<String>,
    pub records: Option<crate::records::RecordsPlan>,
    pub table: Option<crate::table::TablePlan>,
    pub detail: Option<crate::detail::DetailPlan>,
    pub pivot: Option<crate::pivot::PivotPlan>,
    pub grid: Option<crate::grid::GridPlan>,
    pub hier: Option<crate::hier::HierPlan>,
    pub group: Option<crate::group::GroupPlan>,
    pub filters: Vec<FilterPlan>,
    pub no_sets: bool,
    pub exec: Option<String>,
    pub title: Option<String>,
    pub parts: Vec<crate::parts::Part>,
}

#[derive(Clone, Debug)]
pub(crate) struct FilterPlan {
    pub path: String,
    pub title: String,
    pub kind: Value,
    pub column: String,
    pub param: String,
    pub value: Value,
    pub format: Option<ValueFormat>,
    pub own: String,
    pub shown: bool,
    pub of_level: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ValueFormat {
    pub digits: u32,
    pub date: Option<&'static str>,
}

impl ValueFormat {
    fn of(ex: &mut Execution, schema: &Value, path: &str, value: &Value) -> CallResult<Self> {
        let plain = |v: &Value| matches!(v, Value::Number(_) | Value::Date(_));
        let needed = plain(value)
            || bsl_stdlib::value_list_items(value)
                .is_some_and(|l| l.iter().any(|(v, _, _)| plain(v)));
        if !needed || before(ex.env().compat(), (8, 3, 12)) {
            return Ok(Self::default());
        }
        let refuse = || no(&format!("значение отбора поля {path}: тип поля"));
        let node = crate::node::rc_of(schema).ok_or_else(refuse)?;
        let field = crate::avail::find_field(ex, &node, crate::avail::Use::Filter, path)?;
        if matches!(field, Value::Undefined) {
            return Err(refuse());
        }
        let types = get(ex, &field, "ТипЗначения")?;
        let of = bsl_stdlib::type_description_of(&types).ok_or_else(refuse)?;
        let mut out = Self::default();
        if of.types().contains(&bsl_vm::TypeId::NUMBER) {
            let q = get(ex, &types, "КвалификаторыЧисла")?;
            if let Value::Number(n) = get(ex, &q, "РазрядностьДробнойЧасти")?
            {
                out.digits = u32::try_from(n.to_i64().unwrap_or(0)).unwrap_or(0);
            }
        }
        if of.types().contains(&bsl_vm::TypeId::DATE) {
            let q = get(ex, &types, "КвалификаторыДаты")?;
            out.date = Some(match enum_name(&get(ex, &q, "ЧастиДаты")?) {
                Some("DateTime") => "",
                Some("Date") => "ДЛФ=D",
                Some("Time") => "ДЛФ=T",
                _ => return Err(refuse()),
            });
        }
        Ok(out)
    }

    pub(crate) fn text(&self, ex: &mut Execution, v: &Value) -> CallResult<String> {
        let format = match (v, self.date) {
            (Value::Number(n), _) if self.digits > 0 && !n.is_zero() => {
                format!("ЧДЦ={}", self.digits)
            }
            (Value::Date(d), Some(_)) if *d == BslDate::EMPTY => return Ok(String::new()),
            (Value::Date(_), Some(f)) if !f.is_empty() => f.to_string(),
            _ => return Ok(ex.present(v)?.to_string_lossy()),
        };
        let mut args = [Arg::Val(v.clone()), Arg::Val(Value::from(format.as_str()))];
        let shown = ex.call_global("Формат", &mut args)?;
        Ok(ex.present(&shown)?.to_string_lossy())
    }
}

pub(crate) fn condition_of(
    kind: &str,
    src: &str,
    param: &str,
) -> CallResult<(String, Option<Escape>)> {
    let like = |not: bool| {
        let n = if not { "НЕ " } else { "" };
        format!("{n}{src} ПОДОБНО &{param} СПЕЦСИМВОЛ \"/\"")
    };
    Ok(match kind {
        "Equal" => (format!("{src} = &{param}"), None),
        "NotEqual" => (format!("{src} <> &{param}"), None),
        "Less" => (format!("{src} < &{param}"), None),
        "LessOrEqual" => (format!("{src} <= &{param}"), None),
        "Greater" => (format!("{src} > &{param}"), None),
        "GreaterOrEqual" => (format!("{src} >= &{param}"), None),
        "InList" => (format!("{src} В (&{param})"), None),
        "NotInList" => (format!("НЕ {src} В (&{param})"), None),
        "InHierarchy" | "InListByHierarchy" => (format!("{src} В ИЕРАРХИИ (&{param})"), None),
        "NotInHierarchy" | "NotInListByHierarchy" => {
            (format!("НЕ {src} В ИЕРАРХИИ (&{param})"), None)
        }
        "Contains" => (like(false), Some(Escape::Contains)),
        "NotContains" => (like(true), Some(Escape::Contains)),
        "BeginsWith" => (like(false), Some(Escape::BeginsWith)),
        "NotBeginsWith" => (like(true), Some(Escape::BeginsWith)),
        "Filled" if param.is_empty() => (format!("{src} ЕСТЬ НЕ NULL"), None),
        "Filled" => (format!("{src} <> {param} И {src} ЕСТЬ НЕ NULL"), None),
        "NotFilled" if param.is_empty() => (format!("{src} ЕСТЬ NULL"), None),
        "NotFilled" => (format!("({src} = {param} ИЛИ {src} ЕСТЬ NULL)"), None),
        "Like" => (like(false), None),
        "NotLike" => (like(true), None),
        other => return Err(no(&format!("вид сравнения отбора настроек {other}"))),
    })
}

fn title_through(
    ex: &mut Execution,
    schema: &Value,
    path: &str,
    use_: crate::avail::Use,
) -> CallResult<Option<String>> {
    let node = crate::node::rc_of(schema).ok_or_else(|| no("поле через точку: схема не узел"))?;
    let mut title = None;
    let parts: Vec<&str> = path.split('.').collect();
    for n in 2..=parts.len() {
        let prefix = parts.get(..n).unwrap_or_default().join(".");
        let f = crate::avail::find_field(ex, &node, use_, &prefix)?;
        if matches!(f, Value::Undefined) || matches!(get(ex, &f, "Папка")?, Value::Bool(true))
        {
            return Ok(None);
        }
        title = Some(text(ex, &f, "Заголовок")?);
    }
    Ok(title)
}

fn paths_through(ex: &mut Execution, item: &Value, out: &mut Vec<String>) -> CallResult<()> {
    let mut found: Vec<String> = Vec::new();
    for s in crate::folders::flat(ex, item).unwrap_or_default() {
        if s.used && is(&s.item, "DataCompositionSelectedField") {
            found.push(path_of(&get(ex, &s.item, "Поле")?, Kind::Field).unwrap_or_default());
        }
    }
    for o in order_items_of(ex, item, "Порядок").unwrap_or_default() {
        if let OrderItem::Field(p, _) = o {
            found.push(p);
        }
    }
    if !is(item, "DataCompositionTable") {
        for g in elements(ex, item, "ПоляГруппировки").unwrap_or_default() {
            if used(ex, &g)? && is(&g, "DataCompositionGroupField") {
                found.push(path_of(&get(ex, &g, "Поле")?, Kind::Field).unwrap_or_default());
            }
        }
    }
    for p in found {
        if p.contains('.') && !out.iter().any(|o| fold(o) == fold(&p)) {
            out.push(p);
        }
    }
    let below = if is(item, "DataCompositionTable") {
        "Строки"
    } else if is(item, "DataCompositionGroup") || is(item, "DataCompositionTableGroup") {
        "Структура"
    } else {
        return Ok(());
    };
    for i in items_of(ex, item, below)? {
        if used(ex, &i)? {
            paths_through(ex, &i, out)?;
        }
    }
    Ok(())
}

fn selects_in_braces(query: &str) -> bool {
    query.split('{').skip(1).any(|t| {
        let word: String = t
            .trim_start()
            .chars()
            .take_while(|c| c.is_alphabetic())
            .collect();
        [fold("ВЫБРАТЬ"), fold("SELECT")].contains(&fold(&word))
    })
}

fn field_through<'f, 'p>(fields: &'f [SetField], path: &'p str) -> Option<(&'f SetField, &'p str)> {
    let mut end = path.len();
    while let Some(at) = path.get(..end)?.rfind('.') {
        let head = fold(path.get(..at)?);
        if let Some(f) = fields.iter().find(|f| fold(&f.path) == head) {
            return Some((f, path.get(at + 1..)?));
        }
        end = at;
    }
    None
}

fn with_attributes(
    ex: &mut Execution,
    schema: &Value,
    query: &str,
    settings: &Value,
    root: &Value,
    fields: &mut Vec<SetField>,
) -> CallResult<String> {
    let mut paths = Vec::new();
    paths_through(ex, settings, &mut paths)?;
    if std::ptr::eq(root, settings) {
        for i in items_of(ex, settings, "Структура")? {
            if used(ex, &i)? {
                paths_through(ex, &i, &mut paths)?;
            }
        }
    } else {
        paths_through(ex, root, &mut paths)?;
    }
    for p in crate::looks::filter_paths(ex, settings)? {
        if p.contains('.') && !paths.iter().any(|o| fold(o) == fold(&p)) {
            paths.push(p);
        }
    }
    paths.retain(|p| !p.contains('['));
    paths.retain(|p| {
        field_through(fields, p).is_some() && !fields.iter().any(|f| fold(&f.path) == fold(p))
    });
    if paths.is_empty() {
        return Ok(query.to_string());
    }
    let names = column_names(ex, query);
    let mut parsed = parse(query)?;
    let main = main_index(&parsed)?;
    let Some(query_builder::Stmt::Select(q)) = parsed.batch.get_mut(main) else {
        return Ok(query.to_string());
    };
    let columns: Vec<Option<String>> = match names {
        Some(n) if n.len() == q.names.len() => n.into_iter().map(Some).collect(),
        _ => q.names.clone(),
    };
    let [op] = q.operators.as_mut_slice() else {
        return Ok(query.to_string());
    };
    if op.distinct || op.group.is_some() {
        return Ok(query.to_string());
    }
    let mut changed = false;
    for path in paths {
        let Some((field, rest)) = field_through(fields, &path) else {
            continue;
        };
        let rest = rest.to_string();
        let at = columns
            .iter()
            .position(|n| n.as_ref().is_some_and(|n| fold(n) == fold(&field.column)));
        let source = at
            .and_then(|i| op.fields.get(i))
            .and_then(|i| match &i.kind {
                ast::ItemKind::Expr(e) => match &e.kind {
                    ast::ExprKind::Path(p) => Some(
                        p.parts
                            .iter()
                            .map(|i| i.text.to_string())
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                },
                _ => None,
            });
        let Some(source) = source else {
            continue;
        };
        let Some(title) = title_through(ex, schema, &path, crate::avail::Use::Selection)? else {
            continue;
        };
        let mut alias = path.replace('.', "");
        while columns.iter().flatten().any(|c| fold(c) == fold(&alias))
            || fields.iter().any(|f| fold(&f.column) == fold(&alias))
        {
            alias.push('1');
        }
        let mut one = parse(&format!("ВЫБРАТЬ {}.{rest} КАК {alias}", source.join(".")))?;
        let made = one_select(&mut one)?
            .fields
            .pop()
            .ok_or_else(|| no("поле через точку"))?;
        op.fields.push(made);
        q.names.push(Some(alias.clone()));
        fields.push(SetField {
            path,
            column: alias,
            title,
            role: String::new(),
            calc: false,
        });
        changed = true;
    }
    Ok(match changed {
        true => crate::optional::printed(&parsed),
        false => query.to_string(),
    })
}

fn n_param(n: usize) -> String {
    match n {
        1 => "П".to_string(),
        n => format!("П{n}"),
    }
}

pub(crate) fn of_blank(kind: &str) -> bool {
    matches!(kind, "Filled" | "NotFilled")
}

fn blank_of(
    ex: &mut Execution,
    schema: &Value,
    path: &str,
    param: &str,
) -> CallResult<(String, Option<Value>)> {
    let refuse = || no(&format!("Заполнено поля {path}: тип поля"));
    let node = crate::node::rc_of(schema).ok_or_else(refuse)?;
    let field = crate::avail::find_field(ex, &node, crate::avail::Use::Filter, path)?;
    if matches!(field, Value::Undefined) {
        return Err(refuse());
    }
    let types = get(ex, &field, "ТипЗначения")?;
    let one = bsl_stdlib::type_description_of(&types).and_then(|d| match d.types() {
        [t] => Some(*t),
        _ => None,
    });
    let Some(one) = one else {
        return Err(no(&format!("Заполнено поля {path} составного типа")));
    };
    let text = match one {
        bsl_vm::TypeId::NUMBER => "0",
        bsl_vm::TypeId::STRING => "\"\"",
        bsl_vm::TypeId::DATE => "ДАТАВРЕМЯ(1, 1, 1)",
        bsl_vm::TypeId::BOOL => "",
        _ => {
            let empty = ex.call_method(&types, "ПривестиЗначение", &mut [], true)?;
            if !matches!(empty, Value::Object(_)) {
                return Err(refuse());
            }
            return Ok((format!("&{param}"), Some(empty)));
        }
    };
    Ok((text.to_string(), None))
}

#[derive(Clone, Copy)]
pub(crate) enum Escape {
    Contains,
    BeginsWith,
}

pub(crate) fn escaped(kind: Escape, v: &Value) -> CallResult<Value> {
    let Value::String(s) = v else {
        return Err(no("отбор Содержит или НачинаетсяС не по строке"));
    };
    let mut out = String::new();
    if matches!(kind, Escape::Contains) {
        out.push('%');
    }
    for c in s.to_string_lossy().chars() {
        if matches!(c, '%' | '_' | '[' | '/') {
            out.push('/');
        }
        out.push(c);
    }
    out.push('%');
    Ok(Value::from(out.as_str()))
}

pub(crate) fn construct_composer(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let ty = catalog_type(COMPOSER).ok_or_else(|| refuse(COMPOSER, "Новый"))?;
    Ok(Value::Object(Rc::new(Composer { ty })))
}

struct Composer {
    ty: TypeIdx,
}

impl HostObject for Composer {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(COMPOSER, member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(COMPOSER, member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        if en != "Execute" {
            return Err(refuse(COMPOSER, en));
        }
        let schema = bsl_stdlib::bind::arg_value(ex, args.first())?;
        let settings = bsl_stdlib::bind::arg_value(ex, args.get(1))?;
        if !is(&schema, "DataCompositionSchema") {
            return Err(bsl_stdlib::bind::type_mismatch(1).into());
        }
        if !is(&settings, "DataCompositionSettings") {
            return Err(bsl_stdlib::bind::type_mismatch(2).into());
        }
        if crate::node::too_deep(&schema) || crate::node::too_deep(&settings) {
            return Err(no("вложенность схемы или настроек больше предела"));
        }
        let settings = crate::node::without_deleted_groups(&settings);
        let settings = crate::node::without_fields_off(ex, &schema, settings)?;
        let generator = match args.get(4).filter(|a| !matches!(a, Arg::Omitted)) {
            None => None,
            Some(a) => match bsl_stdlib::bind::arg_value(ex, Some(a))? {
                Value::Type(t) => Some(t),
                _ => return Err(bsl_stdlib::bind::type_mismatch(5).into()),
            },
        };
        let vc = match generator {
            None => false,
            Some(t) if Some(t) == type_named(VC_GENERATOR) => true,
            Some(t) if Some(t) == type_named(GENERATOR) => false,
            Some(_) => return Err(no("тип генератора макета")),
        };
        if args
            .iter()
            .enumerate()
            .any(|(i, a)| (i == 3 || i > 4) && !matches!(a, Arg::Omitted))
        {
            return Err(no("параметры после ДанныеРасшифровки"));
        }
        let details = args.get(2).filter(|a| !matches!(a, Arg::Omitted));
        if vc {
            if details.is_some() {
                return Err(no("ДанныеРасшифровки с генератором для коллекции значений"));
            }
            let plan = crate::vc_compose::vc_plan(ex, &schema, &settings)?;
            let ty = catalog_type(TEMPLATE).ok_or_else(|| refuse(TEMPLATE, "Новый"))?;
            return Ok(Value::Object(Rc::new(Template { ty, plan })));
        }
        required(ex, &schema, &settings)?;
        let plan = match crate::parts::plan(ex, &schema, &settings)? {
            Some(p) => p,
            None => plan(ex, &schema, &settings, None)?,
        };
        let ty = catalog_type(TEMPLATE).ok_or_else(|| refuse(TEMPLATE, "Новый"))?;
        if let Some(Arg::Place(p)) = details {
            let d = crate::details::construct(ex, &mut [])?;
            p.set(ex, d)?;
        }
        Ok(Value::Object(Rc::new(Template { ty, plan })))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(type_name(COMPOSER))))
    }
}

pub(crate) fn none_given(v: &Value) -> bool {
    match v {
        Value::Undefined | Value::Null | Value::Bool(false) => true,
        Value::Number(n) => n.is_zero(),
        Value::String(s) => s.is_empty(),
        Value::Date(d) => *d == BslDate::EMPTY,
        Value::Object(o) => match bsl_stdlib::value_list_items(v) {
            Some(items) => items
                .first()
                .is_none_or(|(v, _, _)| bsl_stdlib::value_list_items(v).is_some() || none_given(v)),
            None => o.is_empty_value(),
        },
        _ => false,
    }
}

pub(crate) fn required(ex: &mut Execution, schema: &Value, settings: &Value) -> CallResult<()> {
    let params = items_of(ex, schema, "Параметры")?;
    if params.is_empty() {
        return Ok(());
    }
    let mut given: Vec<(String, Value, bool)> = Vec::new();
    for p in elements(ex, settings, "ПараметрыДанных")? {
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let live = used(ex, &p)?;
        given.push((name, get(ex, &p, "Значение")?, live));
    }
    for p in params {
        if !matches!(
            get(ex, &p, "ЗапрещатьНезаполненныеЗначения")?,
            Value::Bool(true)
        ) {
            continue;
        }
        let always = enum_name(&get(ex, &p, "Использование")?) == Some("Always");
        let name = text(ex, &p, "Имя")?;
        let item = given.iter().find(|(n, _, _)| fold(n) == fold(&name));
        let value = match item {
            Some((_, v, live)) if always || *live => v,
            None if always => {
                return Err(no(&format!(
                    "параметр {name} с запретом незаполненных вне настроек"
                )));
            }
            _ => continue,
        };
        if matches!(get(ex, &p, "ДоступенСписокЗначений")?, Value::Bool(true))
        {
            if crate::node::has_source(settings)
                || bsl_stdlib::value_list_items(value).is_some()
                || !none_given(value)
            {
                continue;
            }
            return Err(no(&format!(
                "параметр {name} со списком и запретом незаполненных без значения"
            )));
        }
        if !none_given(value) {
            continue;
        }
        let title = text(ex, &p, "Заголовок")?;
        let shown = match title.is_empty() {
            true => String::new(),
            false => format!(" \"{title}\""),
        };
        let cause = HostError::text(
            &format!("Не установлено значение параметра{shown}"),
            &format!("Parameter value not specified{shown}"),
        );
        return Err(
            HostError::text("Ошибка компоновки макета", "Error in template composition")
                .caused_by(bsl_vm::Cause::Host(Box::new(cause)))
                .into(),
        );
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct SetField {
    pub(crate) path: String,
    pub(crate) column: String,
    pub(crate) title: String,
    pub(crate) role: String,
    pub(crate) calc: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Calc {
    pub(crate) path: String,
    pub(crate) expr: String,
    pub(crate) columns: Vec<String>,
}

pub(crate) fn plan(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
    part: Option<&crate::parts::Item>,
) -> CallResult<Plan> {
    let sets = match part {
        Some(p) => vec![p.set.clone()],
        None => items_of(ex, schema, "НаборыДанных")?,
    };
    if !sets.is_empty()
        && sets
            .iter()
            .all(|s| is(s, "DataCompositionSchemaDataSetObject"))
    {
        let records = crate::records::plan(ex, schema, settings, &sets)?;
        return Ok(Plan {
            query: String::new(),
            params: Vec::new(),
            resources: Vec::new(),
            charts: Vec::new(),
            data_params: Vec::new(),
            vc: false,
            records: Some(records),
            table: None,
            detail: None,
            pivot: None,
            grid: None,
            hier: None,
            group: None,
            filters: Vec::new(),
            no_sets: false,
            exec: None,
            title: None,
            set_name: None,
            parts: Vec::new(),
        });
    }
    let [set] = sets.as_slice() else {
        return Err(no("не один набор данных"));
    };
    if !is(set, "DataCompositionSchemaDataSetQuery") {
        return Err(no("набор данных не запрос"));
    }
    let query = text(ex, set, "Запрос")?;
    let mut refs = SettingsRefs::default();
    let constants = constant_fields(ex, schema, set, settings, &query, &mut refs)?;
    let no_sets = constants.is_some();
    let query = match &constants {
        Some(c) => c.query.clone(),
        None => drop_optional_conditions(ex, schema, settings, &query)?,
    };
    let mut fields = Vec::new();
    for f in constants.as_ref().map_or(&[][..], |c| &c.fields[..]) {
        fields.push(f.clone());
    }
    let set_fields = match constants {
        Some(_) => Vec::new(),
        None => items_of(ex, set, "Поля")?,
    };
    let mut formats = Vec::new();
    for f in set_fields {
        if let Some(format) = schema_format(ex, &f)? {
            formats.push((fold(&text(ex, &f, "ПутьКДанным")?), format));
        }
        let column = text(ex, &f, "Поле")?;
        let title = match text(ex, &f, "Заголовок")? {
            t if t.is_empty() && fold(&text(ex, &f, "ПутьКДанным")?) == fold(&column) => {
                crate::detail::synonym(ex, &query, &column)?.unwrap_or_default()
            }
            t => t,
        };
        fields.push(SetField {
            path: text(ex, &f, "ПутьКДанным")?,
            column,
            title,
            role: match f
                .as_object()
                .and_then(crate::node::rc_of_obj)
                .and_then(|n| n.prop_value(crate::xml::ROLE))
            {
                Some(Value::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            },
            calc: false,
        });
    }
    if !no_sets
        && matches!(
            get(ex, set, "АвтоЗаполнениеДоступныхПолей")?,
            Value::Bool(false)
        )
        && !selects_in_braces(&text(ex, set, "Запрос")?)
    {
        return Err(no("набор данных без автозаполнения полей и без {ВЫБРАТЬ}"));
    }
    if !no_sets
        && matches!(
            get(ex, set, "АвтоЗаполнениеДоступныхПолей")?,
            Value::Bool(true)
        )
    {
        for column in column_names(ex, &query).unwrap_or_default() {
            let same =
                |f: &SetField| fold(&f.path) == fold(&column) || fold(&f.column) == fold(&column);
            if fields.iter().any(same) || !refs.mention(ex, settings, &column)? {
                continue;
            }
            fields.push(SetField {
                title: crate::detail::synonym(ex, &query, &column)?.unwrap_or_default(),
                path: column.clone(),
                column,
                role: String::new(),
                calc: false,
            });
        }
    }
    let root = part.map_or(settings, |p| &p.item);
    let query = with_attributes(ex, schema, &query, settings, root, &mut fields)?;
    crate::balance::check(&fields)?;
    let mut calcs: Vec<Calc> = Vec::new();
    let set = fields.clone();
    let known = known_parameters(ex, schema, settings)?;
    let mut summed: Vec<(String, String)> = Vec::new();
    for c in items_of(ex, schema, "ВычисляемыеПоля")? {
        let path = text(ex, &c, "ПутьКДанным")?;
        if !refs.mention(ex, settings, &path)? || part.is_some_and(|p| p.foreign(&path)) {
            continue;
        }
        if no_sets {
            if set.iter().any(|f| fold(&f.path) == fold(&path)) {
                continue;
            }
            return Err(no("вычисляемые поля"));
        }
        let written = text(ex, &c, "Выражение")?;
        let written = crate::calc::prepared(ex, &written)?;
        let place = set.iter().position(|f| fold(&f.path) == fold(&path));
        let expr = match place {
            Some(_) => crate::calc::chosen(&written, &|name, number| {
                let (_, v) = known.iter().find(|(n, _)| fold(n) == fold(name))?;
                let n: i64 = number.parse().ok()?;
                Some(matches!(v, Value::Number(_)) && bsl_vm::ops::equal(v, &Value::from(n)))
            }),
            None => written.clone(),
        };
        if let Some((i, f)) = place.and_then(|i| Some((i, set.get(i)?))) {
            let own = |e: &str| fold(crate::calc::bare(e)) == fold(&path);
            if !own(&written) && crate::balance::any(&set, std::slice::from_ref(&path)) {
                summed.push((
                    path.clone(),
                    format!("вычисляемое поле {path} вместо остатка"),
                ));
            }
            let title = text(ex, &c, "Заголовок")?;
            if own(&expr) {
                if let Some(x) = fields.get_mut(i) {
                    x.title = title;
                    x.calc = true;
                }
                continue;
            }
            if fold(&f.column) != fold(&f.path) {
                return Err(no(&format!(
                    "вычисляемое поле {path} вместо поля набора не с именем колонки"
                )));
            }
        }
        let named =
            crate::calc::fields_of(&expr, &|n| set.iter().any(|f| fold(&f.path) == fold(n)))
                .map_err(|w| no(&format!("вычисляемое поле {path}: {w}")))?;
        let mut columns = Vec::new();
        for n in named {
            let f = set
                .iter()
                .find(|f| fold(&f.path) == fold(&n))
                .ok_or_else(|| no(&format!("вычисляемое поле {path}: поле {n}")))?;
            if fold(&f.column) != fold(&f.path)
                && crate::balance::any(&set, std::slice::from_ref(&f.path))
            {
                return Err(no(&format!(
                    "вычисляемое поле {path}: остаток {n} не с именем колонки"
                )));
            }
            columns.push(f.column.clone());
        }
        let expr = match set.iter().any(|f| fold(&f.column) != fold(&f.path)) {
            false => expr,
            true => {
                let column = |n: &str| {
                    let f = set.iter().find(|f| fold(&f.path) == fold(n))?;
                    Some(f.column.clone())
                };
                crate::calc::query_text(&expr, &column)
                    .map_err(|w| no(&format!("вычисляемое поле {path}: {w}")))?
            }
        };
        let value_type = get(ex, &c, "ТипЗначения")?;
        if !crate::calc::untyped(ex, &value_type)? {
            return Err(no(&format!("вычисляемое поле {path}: ТипЗначения")));
        }
        if let Some(format) = schema_format(ex, &c)? {
            formats.push((fold(&path), format));
        }
        let made = SetField {
            path: path.clone(),
            column: path.clone(),
            title: text(ex, &c, "Заголовок")?,
            role: String::new(),
            calc: true,
        };
        match place.and_then(|i| fields.get_mut(i)) {
            Some(f) => *f = made,
            None => fields.push(made),
        }
        calcs.push(Calc {
            path,
            expr,
            columns,
        });
    }
    if let Some(c) = calcs
        .iter()
        .find(|c| crate::balance::any(&set, std::slice::from_ref(&c.path)))
        && crate::balance::check(&fields).is_err()
    {
        return Err(no(&format!("вычисляемое поле {} вместо остатка", c.path)));
    }
    let mut totals: Vec<Total> = Vec::new();
    for t in items_of(ex, schema, "ПоляИтога")? {
        let path = text(ex, &t, "ПутьКДанным")?;
        let expr = text(ex, &t, "Выражение")?;
        let groups: Option<Vec<String>> = t
            .as_object()
            .and_then(crate::node::rc_of_obj)
            .and_then(|n| match n.prop_value(crate::xml::TOTAL_GROUPS) {
                Some(Value::String(s)) => Some(s.to_string_lossy()),
                _ => None,
            })
            .map(|s| s.lines().map(|l| l.trim().to_string()).collect());
        let own_groups = groups.is_some();
        match crate::aggregate::parse(&expr) {
            Some((agg, _))
                if agg != crate::aggregate::Agg::Sum
                    && own_groups
                    && refs.mention(ex, settings, &path)? =>
            {
                return Err(no(&format!("ресурс {expr} для группировок")));
            }
            Some((agg, arg)) => {
                if totals.iter().any(|t| fold(&t.path) == fold(&path))
                    && refs.mention(ex, settings, &path)?
                {
                    return Err(no(&format!("несколько ресурсов {path}")));
                }
                totals.push(Total {
                    path,
                    arg,
                    agg,
                    groups,
                })
            }
            None if refs.mention(ex, settings, &path)? => {
                return Err(no(&format!("ресурс {expr}")));
            }
            None => {}
        }
    }
    skipped(settings)?;
    let mut filter_items: Vec<FilterItem> = Vec::new();
    let mut or_filter: Vec<(String, String)> = Vec::new();
    for f in elements(ex, settings, "Отбор")? {
        if !used(ex, &f)? {
            continue;
        }
        if is(&f, "DataCompositionFilterItemGroup") {
            if enum_name(&get(ex, &f, "ТипГруппы")?) != Some("OrGroup") || !or_filter.is_empty()
            {
                return Err(no("группа отбора настроек"));
            }
            for it in items_of(ex, &f, "Элементы")? {
                if !used(ex, &it)? {
                    continue;
                }
                if !is(&it, "DataCompositionFilterItem") {
                    return Err(no("вложенная группа отбора настроек"));
                }
                let left = path_of(&get(ex, &it, "ЛевоеЗначение")?, Kind::Field)
                    .ok_or_else(|| no("отбор группы не по полю"))?;
                let right = get(ex, &it, "ПравоеЗначение")?;
                match enum_name(&get(ex, &it, "ВидСравнения")?) {
                    Some("Equal") => {
                        let param = path_of(&right, Kind::Field)
                            .and_then(|p| p.strip_prefix("ПараметрыДанных.").map(str::to_string))
                            .ok_or_else(|| no("отбор группы не с параметром данных справа"))?;
                        if calcs.iter().any(|c| fold(&c.path) == fold(&left)) {
                            return Err(no(&format!("отбор по вычисляемому полю {left}")));
                        }
                        or_filter.push((left, param));
                    }
                    Some("InList")
                        if crate::xml::list_items(ex, &right)?.is_some_and(|l| l.is_empty()) => {}
                    _ => return Err(no("вид сравнения отбора группы")),
                }
            }
            if or_filter.is_empty() {
                return Err(no("группа отбора настроек без условий"));
            }
            continue;
        }
        if !is(&f, "DataCompositionFilterItem") {
            return Err(no("группа отбора настроек"));
        }
        let one = filter_item(ex, &f)?;
        if part.is_some_and(|p| p.foreign(&one.0)) {
            continue;
        }
        filter_items.push(one);
    }
    let mut picked = crate::folders::chosen(ex, settings)?;
    picked.retain(|c| !part.is_some_and(|p| p.foreign(&c.path)));
    let top_selection: Vec<String> = picked.iter().map(|c| c.path.clone()).collect();
    let titles: Vec<(String, String)> = picked
        .iter()
        .filter(|c| !c.title.is_empty())
        .map(|c| (c.path.clone(), c.title.clone()))
        .collect();
    let folders = has_folder(ex, settings)?;
    let mut resources: Vec<Resource> = Vec::new();
    let mut top_order = order_items_of(ex, settings, "Порядок")?;
    if no_sets {
        top_order.retain(|o| match o {
            OrderItem::Field(p, _) => fields.iter().any(|f| fold(&f.path) == fold(p)),
            OrderItem::Auto => true,
        });
    }
    top_order = known_order(ex, schema, part, top_order, &fields, &totals)?;
    let top_type = output_type(ex, settings, true)?;
    let title = match part {
        Some(_) => None,
        None => settings_title(ex, settings)?,
    };
    let mut appearance = appearance_template(ex, settings)?;
    let template = match appearance.as_deref() {
        Some("БезОформления" | "None") | None => None,
        Some(a) => crate::appearance::by_name(ex, a)?,
    };
    let default_named = template.is_none()
        && appearance
            .as_deref()
            .is_some_and(|a| !matches!(a, "БезОформления" | "None"));
    if default_named {
        appearance = None;
    }
    let mut charts: Vec<ChartPlan> = Vec::new();
    let mut table: Option<crate::table::TablePlan> = None;
    let mut detail: Option<crate::detail::DetailPlan> = None;
    let mut pivot: Option<crate::pivot::PivotPlan> = None;
    let mut grid: Option<crate::grid::GridPlan> = None;
    let mut hier: Option<crate::hier::HierPlan> = None;
    let mut group: Option<crate::group::GroupPlan> = None;
    let structure = match part {
        Some(p) => vec![p.item.clone()],
        None => items_of(ex, settings, "Структура")?,
    };
    for item in structure {
        if !used(ex, &item)? {
            continue;
        }
        if top_selection.is_empty() && shows_nothing(ex, &item)? {
            continue;
        }
        if hier.is_some() {
            return Err(no("элемент структуры после группировки иерархии"));
        }
        if crate::hier::is_hier(ex, &item)? {
            let Some(t) = template.clone() else {
                if default_named {
                    return Err(no("МакетОформления Основной над группировкой иерархии"));
                }
                return Err(no("группировка иерархии без оформления Antique"));
            };
            if !charts.is_empty() || table.is_some() || detail.is_some() || pivot.is_some() {
                return Err(no("группировка иерархии с другими элементами структуры"));
            }
            hier = Some(crate::hier::plan(ex, schema, &item, settings, &fields, t)?);
            continue;
        }
        if grid.is_some() {
            return Err(no(
                "элемент структуры после детальных записей без оформления",
            ));
        }
        if appearance.is_some() && template.is_none() && crate::detail::is_detail(ex, &item)? {
            if charts.is_empty() {
                return Err(no("детальные записи без оформления не после диаграммы"));
            }
            grid = Some(crate::grid::plan(
                ex, schema, &item, settings, &query, &fields, &totals,
            )?);
            continue;
        }
        if group.is_none()
            && detail.is_none()
            && table.is_none()
            && pivot.is_none()
            && charts.is_empty()
            && crate::detail::is_detail(ex, &item)?
            && (folders
                || !filter_items.is_empty()
                || !top_order.is_empty()
                || order_items_of(ex, &item, "Порядок")?
                    .iter()
                    .any(|o| !matches!(o, OrderItem::Auto))
                || selected_kind(ex, &item)? == Selection::Fields
                || top_selection.iter().any(|p| {
                    crate::group::serial_of(p).is_some()
                        || totals.iter().any(|t| fold(&t.path) == fold(p))
                }))
        {
            group = Some(titled(
                crate::group::plan(
                    ex,
                    &item,
                    &crate::xml::settings_user_field_expressions(settings),
                    &fields,
                    &totals,
                    &mut resources,
                    &picked,
                    &top_order,
                )?,
                &titles,
            ));
            continue;
        }
        if crate::detail::is_detail(ex, &item)? {
            if detail.is_some() {
                return Err(no("несколько групп детальных записей"));
            }
            detail = Some(crate::detail::plan(
                ex,
                &item,
                settings,
                &query,
                &fields,
                &totals,
                &top_selection,
            )?);
            continue;
        }
        if group.is_none()
            && detail.is_none()
            && table.is_none()
            && pivot.is_none()
            && charts.is_empty()
            && crate::group::is_group_tree(ex, &item)?
        {
            group = Some(titled(
                crate::group::plan(
                    ex,
                    &item,
                    &crate::xml::settings_user_field_expressions(settings),
                    &fields,
                    &totals,
                    &mut resources,
                    &picked,
                    &top_order,
                )?,
                &titles,
            ));
            continue;
        }
        if group.is_none()
            && detail.is_none()
            && table.is_none()
            && pivot.is_none()
            && charts.is_empty()
            && crate::group::is_rows_table(ex, &item)?
        {
            group = Some(titled(
                crate::group::plan_table(
                    ex,
                    &item,
                    &crate::xml::settings_user_field_expressions(settings),
                    &fields,
                    &totals,
                    &mut resources,
                    &picked,
                    &top_order,
                )?,
                &titles,
            ));
            continue;
        }
        if is(&item, "DataCompositionTable")
            && crate::pivot::applies(ex, &item, &totals, &top_selection)?
        {
            if table.is_some() || pivot.is_some() {
                return Err(no("несколько таблиц"));
            }
            pivot = Some(crate::pivot::plan(
                ex,
                &item,
                settings,
                &fields,
                &totals,
                &mut resources,
                &top_selection,
                &top_order,
            )?);
            continue;
        }
        if is(&item, "DataCompositionTable") {
            if table.is_some() || pivot.is_some() {
                return Err(no("несколько таблиц"));
            }
            table = Some(crate::table::plan(
                ex,
                &item,
                settings,
                &fields,
                &totals,
                &mut resources,
                &top_selection,
                &top_order,
            )?);
            continue;
        }
        if !is(&item, "DataCompositionChart") {
            return Err(no("элемент структуры не диаграмма"));
        }
        let series = match items_of(ex, &item, "Серии")?.as_slice() {
            [] => None,
            [s] => {
                skipped(s)?;
                if !items_of(ex, s, "Структура")?.is_empty() {
                    return Err(no("вложенная группировка серий"));
                }
                for f in elements(ex, s, "Отбор")? {
                    if used(ex, &f)? {
                        return Err(no("отбор группировки серий"));
                    }
                }
                if !matches!(selected_kind(ex, s)?, Selection::Auto | Selection::Empty)
                    || order_items_of(ex, s, "Порядок")?
                        .iter()
                        .any(|o| !matches!(o, OrderItem::Auto))
                {
                    return Err(no("выбор или порядок группировки серий"));
                }
                let groups = elements(ex, s, "ПоляГруппировки")?;
                let [g] = groups.as_slice() else {
                    return Err(no("не одно поле группировки серий"));
                };
                if !is(g, "DataCompositionGroupField")
                    || !used(ex, g)?
                    || enum_name(&get(ex, g, "ТипГруппировки")?) != Some("Items")
                    || enum_name(&get(ex, g, "ТипДополнения")?) != Some("None")
                {
                    return Err(no("поле группировки серий"));
                }
                let path = path_of(&get(ex, g, "Поле")?, Kind::Field).unwrap_or_default();
                let field = fields
                    .iter()
                    .find(|f| fold(&f.path) == fold(&path))
                    .ok_or_else(|| no(&format!("поле серий {path} вне набора")))?;
                if fold(&field.column) != fold(&field.path) {
                    return Err(no(&format!("поле {path} не колонка запроса")));
                }
                Some((field.path.clone(), None))
            }
            _ => return Err(no("несколько группировок серий")),
        };
        let points = items_of(ex, &item, "Точки")?;
        let [point] = points.as_slice() else {
            return Err(no("не одна группировка точек"));
        };
        skipped(&item)?;
        skipped(point)?;
        if !items_of(ex, point, "Структура")?.is_empty() {
            return Err(no("вложенная группировка точек"));
        }
        if !elements(ex, point, "Отбор")?.is_empty() {
            return Err(no("отбор группировки"));
        }
        let groups = elements(ex, point, "ПоляГруппировки")?;
        let [g] = groups.as_slice() else {
            return Err(no("не одно поле группировки"));
        };
        if !is(g, "DataCompositionGroupField") || !used(ex, g)? {
            return Err(no("поле группировки"));
        }
        let group = path_of(&get(ex, g, "Поле")?, Kind::Field).unwrap_or_default();
        if enum_name(&get(ex, g, "ТипГруппировки")?) != Some("Items") {
            return Err(no("группировка с иерархией"));
        }
        let day_addition = match enum_name(&get(ex, g, "ТипДополнения")?) {
            Some("None") => false,
            Some("Day") => {
                let empty = |v: &Value| matches!(v, Value::Date(d) if *d == BslDate::EMPTY);
                if !empty(&get(ex, g, "НачалоПериода")?) || !empty(&get(ex, g, "КонецПериода")?)
                {
                    return Err(no("дополнение периода с границами"));
                }
                true
            }
            other => return Err(no(&format!("дополнение периода {other:?}"))),
        };
        let field = fields
            .iter()
            .find(|f| fold(&f.path) == fold(&group))
            .ok_or_else(|| no(&format!("поле группировки {group} вне набора")))?;
        if fold(&field.column) != fold(&field.path) {
            return Err(no(&format!("поле {group} не колонка запроса")));
        }
        let mut sel = selected(ex, &item)?;
        if sel.is_empty() {
            sel = top_selection.clone();
        }
        let mut res = Vec::new();
        for path in &sel {
            res.push(resource_of(&mut resources, &totals, &fields, path)?);
        }
        if !matches!(
            selected_kind(ex, point)?,
            Selection::Auto | Selection::Empty
        ) {
            return Err(no("выбор группировки"));
        }
        let mut order: Vec<(String, bool)> = Vec::new();
        let known = |p: &str, res: &[usize], resources: &[Resource]| {
            fold(p) == fold(&group)
                || res
                    .iter()
                    .any(|i| resources.get(*i).is_some_and(|r| fold(&r.path) == fold(p)))
        };
        for o in order_items_of(ex, point, "Порядок")? {
            match o {
                OrderItem::Auto => {
                    for o in &top_order {
                        if let OrderItem::Field(p, d) = o
                            && known(p, &res, &resources)
                        {
                            order.push((p.clone(), *d));
                        }
                    }
                }
                OrderItem::Field(p, d) => {
                    if !known(&p, &res, &resources) {
                        return Err(no(&format!("порядок по полю {p}")));
                    }
                    order.push((p, d));
                }
            }
        }
        let (format, color_priority) = point_format(ex, point)?;
        let legend = match nested_enum(ex, &item, "ТипДиаграммы.РасположениеЛегенды")?
        {
            Some(l) => Some(l),
            None => nested_enum(ex, settings, "ТипДиаграммы.РасположениеЛегенды")?,
        };
        let points_scale = match nested_raw(ex, &item, "ТипДиаграммы.ШкалаТочек")?
        {
            Some(x) => Some(x),
            None => nested_raw(ex, settings, "ТипДиаграммы.ШкалаТочек")?,
        };
        let values_scale = match nested_raw(ex, &item, "ТипДиаграммы.ШкалаЗначений")?
        {
            Some(x) => Some(x),
            None => nested_raw(ex, settings, "ТипДиаграммы.ШкалаЗначений")?,
        };
        let nested = |ex: &mut Execution, name: &str| -> CallResult<Option<&'static str>> {
            Ok(match nested_enum(ex, &item, name)? {
                Some(v) => Some(v),
                None => nested_enum(ex, settings, name)?,
            })
        };
        let spline = nested(ex, "ТипДиаграммы.РежимСглаживания")?.filter(|s| *s != "None");
        let save_colors = nested(ex, "ТипДиаграммы.СохранениеЦветов")? != Some("DontUse");
        let palette = nested(ex, "ТипДиаграммы.ПалитраЦветов")?;
        if series.is_some() && res.len() != 1 {
            return Err(no("серии диаграммы не с одним ресурсом"));
        }
        let (mut marker, mut trendlines) = chart_appearance(ex, settings)?;
        let (m, t) = chart_appearance(ex, &item)?;
        crate::looks::no_texts(ex, &item, &|_| false)?;
        marker = m.or(marker);
        trendlines = t.or(trendlines);
        let chart_type = match output_type(ex, &item, false)? {
            Some(t) => t,
            None => match &top_type {
                Some(t) => t.clone(),
                None => bsl_stdlib::api::system_enum_value("ТипДиаграммы", "Гистограмма")
                    .unwrap_or(Value::Undefined),
            },
        };
        if enum_name(&chart_type).is_none() {
            return Err(no("ТипДиаграммы не значение перечисления"));
        }
        charts.push(ChartPlan {
            group: field.path.clone(),
            presentation: None,
            day_addition,
            format,
            color_priority,
            legend,
            points_scale,
            values_scale,
            spline,
            save_colors,
            marker,
            trendlines,
            order,
            chart_type,
            resources: res,
            series,
            palette,
        });
    }
    if folders
        && (!charts.is_empty()
            || table.is_some()
            || detail.is_some()
            || pivot.is_some()
            || grid.is_some()
            || hier.is_some())
    {
        return Err(no("группа выбранных полей"));
    }
    if group.is_some()
        && (detail.is_some() || table.is_some() || pivot.is_some() || !charts.is_empty())
    {
        return Err(no("группировка с другими элементами структуры"));
    }
    if !or_filter.is_empty() && (charts.is_empty() || table.is_some() || detail.is_some()) {
        return Err(no("группа отбора настроек не над диаграммой"));
    }
    if table.is_some() && !charts.is_empty() {
        return Err(no("таблица и диаграммы в одной структуре"));
    }
    if pivot.is_some() && (!charts.is_empty() || detail.is_some()) {
        return Err(no(
            "таблица ресурсов с другими элементами структуры или с отбором",
        ));
    }
    if detail.is_some() && (table.is_some() || !charts.is_empty()) {
        return Err(no("детальные записи с другими элементами структуры"));
    }
    if hier.is_none() && attributes_separately(ex, settings)? {
        return Err(no("параметр вывода РасположениеРеквизитов"));
    }
    if template.is_some()
        && hier.is_none()
        && (group.is_none() || !charts.is_empty() || pivot.is_some() || table.is_some())
        && (detail.is_none() || !charts.is_empty() || pivot.is_some() || table.is_some())
    {
        return Err(no(&format!(
            "МакетОформления {} не над группировкой иерархии, деревом группировок или детальными записями",
            appearance.as_deref().unwrap_or_default()
        )));
    }
    if let Some(t) = template.as_ref().filter(|_| hier.is_none()) {
        if let Some(g) = &mut group {
            g.template = Some(t.clone());
        }
        if let Some(d) = &mut detail {
            d.template = Some(t.clone());
        }
    }
    if hier.is_some() && !filter_items.is_empty() {
        return Err(no("группировка иерархии с отбором настроек"));
    }
    if appearance.is_some() && template.is_none() && grid.is_none() {
        return Err(no("МакетОформления БезОформления без детальных записей"));
    }
    if grid.is_some()
        && (table.is_some() || pivot.is_some() || detail.is_some() || !filter_items.is_empty())
    {
        return Err(no(
            "детальные записи без оформления с другими элементами структуры",
        ));
    }
    if detail.is_some() && !filter_items.is_empty() {
        return Err(no("отбор настроек над детальными записями"));
    }
    if table.is_none()
        && charts.len() != 1
        && pivot.is_none()
        && group.is_none()
        && !filter_items.is_empty()
    {
        return Err(no("отбор настроек"));
    }
    let (args, mut params, mut data_params) = parameters(ex, schema, settings)?;
    let filter_output = output_mode(ex, settings, "ВыводитьОтбор")?;
    if !or_filter.is_empty() && filter_output != Some("DontOutput") {
        return Err(no("вывод группы отбора настроек"));
    }
    if filter_output == Some("Output") && filter_items.is_empty() {
        match &mut group {
            Some(g) => g.empty_filter = true,
            None => return Err(no("параметр вывода ВыводитьОтбор Выводить без отбора")),
        }
    }
    match output_mode(ex, settings, "ВыводитьПараметрыДанных")? {
        Some("DontOutput") => data_params.clear(),
        Some("Output") if data_params.is_empty() => {
            return Err(no(
                "параметр вывода ВыводитьПараметрыДанных Выводить без параметров",
            ));
        }
        _ => {}
    }
    let of_settings = filter_items.len();
    if let Some(g) = &mut group
        && !g.level_filter.is_empty()
    {
        if !g.resources.is_empty() {
            return Err(no("отбор группировки с ресурсами"));
        }
        if part.is_some_and(|p| g.level_filter.iter().any(|f| p.foreign(&f.0))) {
            return Err(no("отбор группировки нескольких наборов данных"));
        }
        filter_items.append(&mut g.level_filter);
    }
    let mut filters = Vec::new();
    let mut taken = args.len();
    for (n_filter, (path, kind, value, own)) in filter_items.into_iter().enumerate() {
        let (head, rest) = match fields.iter().find(|f| fold(&f.path) == fold(&path)) {
            Some(_) => (path.as_str(), None),
            None => match path.split_once('.') {
                Some((h, r)) => (h, Some(r)),
                None => (path.as_str(), None),
            },
        };
        let field = fields
            .iter()
            .find(|f| fold(&f.path) == fold(head))
            .ok_or_else(|| no(&format!("поле отбора {path} вне набора")))?;
        if calcs.iter().any(|c| fold(&c.path) == fold(head)) {
            return Err(no(&format!("отбор по вычисляемому полю {head}")));
        }
        let title = match rest {
            None => crate::table::title_of(field),
            Some(_) => title_through(ex, schema, &path, crate::avail::Use::Filter)?
                .ok_or_else(|| no(&format!("поле отбора {path} не реквизит")))?,
        };
        let n = taken + 1;
        let param = n_param(n);
        let name = enum_name(&kind).unwrap_or_default();
        let (param, arg) = if of_blank(name) {
            blank_of(ex, schema, &path, &param)?
        } else {
            let arg = match condition_of(name, "Т.Поле", &param)?.1 {
                Some(e) => escaped(e, &value)?,
                None => value.clone(),
            };
            (param, Some(arg))
        };
        if let Some(arg) = arg {
            params.push((n_param(n), arg));
            taken = n;
        }
        let format = ValueFormat::of(ex, schema, &path, &value).ok();
        filters.push(FilterPlan {
            format,
            own,
            path: match rest {
                None => field.path.clone(),
                Some(r) => format!("{}.{r}", field.path),
            },
            column: match rest {
                None => field.column.clone(),
                Some(r) => format!("{}.{r}", field.column),
            },
            title,
            kind,
            param,
            value,
            of_level: n_filter >= of_settings,
            shown: n_filter < of_settings && filter_output != Some("DontOutput"),
        });
    }
    if let Some(c) = settings_text_color(ex, settings)? {
        match &mut group {
            Some(g)
                if charts.is_empty()
                    && table.is_none()
                    && pivot.is_none()
                    && grid.is_none()
                    && hier.is_none()
                    && g.template.is_none() =>
            {
                g.text_color = Some(c);
            }
            _ => return Err(no("ЦветТекста условного оформления настроек")),
        }
    }
    if fix_top_off(ex, settings)? {
        if !charts.is_empty()
            || table.is_some()
            || pivot.is_some()
            || grid.is_some()
            || hier.is_some()
        {
            return Err(no("ФиксацияСверху НеИспользовать"));
        }
        if let Some(g) = &mut group {
            g.no_fix_top = true;
        }
        if let Some(d) = &mut detail {
            d.no_fix_top = true;
        }
    }
    if let Some(at) = vertical_totals(ex, settings)? {
        match &mut group {
            Some(g)
                if !g.table
                    && charts.is_empty()
                    && table.is_none()
                    && detail.is_none()
                    && pivot.is_none()
                    && grid.is_none()
                    && hier.is_none() =>
            {
                g.grand_at = at;
            }
            _ => {
                return Err(no(
                    "параметр вывода ВертикальноеРасположениеОбщихИтогов не у дерева группировок",
                ));
            }
        }
    }
    if charts.is_empty()
        && table.is_none()
        && detail.is_none()
        && pivot.is_none()
        && grid.is_none()
        && hier.is_none()
        && group.is_none()
    {
        params.sort_by(|a, b| a.0.cmp(&b.0));
        return Ok(Plan {
            query: String::new(),
            params,
            resources,
            charts,
            data_params,
            vc: false,
            records: None,
            table,
            detail,
            pivot,
            grid,
            hier,
            group,
            filters,
            no_sets: false,
            exec: None,
            title,
            set_name: None,
            parts: Vec::new(),
        });
    }
    if let Some(gp) = &group
        && gp.resources.iter().any(|c| {
            totals
                .iter()
                .any(|t| fold(&t.path) == fold(&c.path) && t.groups.is_some())
        })
        && filters.iter().any(|f| enum_name(&f.kind) == Some("Equal"))
    {
        return Err(no("ресурс для группировок при отборе Равно"));
    }
    let mut groups: Vec<String> = charts.iter().map(|c| c.group.clone()).collect();
    groups.extend(
        charts
            .iter()
            .filter_map(|c| c.series.as_ref().map(|(p, _)| p.clone())),
    );
    if let Some(t) = &table {
        groups.push(t.row.path.clone());
        if !t.no_columns {
            groups.push(t.col.path.clone());
        }
    }
    if let Some(d) = &detail {
        groups.extend(d.columns.iter().map(|c| c.path.clone()));
    }
    if let Some(g) = &grid {
        for p in g.paths() {
            if !groups.iter().any(|x| fold(x) == fold(&p)) {
                groups.push(p);
            }
        }
    }
    if let Some(h) = &hier {
        let columns = h.columns.iter().filter(|c| c.chrc.is_none());
        for p in std::iter::once(&h.group).chain(columns.map(|c| &c.path)) {
            if !groups.iter().any(|x| fold(x) == fold(p)) {
                groups.push(p.clone());
            }
        }
    }
    if let Some(p) = &pivot {
        groups.extend(p.rows.iter().map(|l| l.axis.path.clone()));
        groups.push(p.col.path.clone());
    }
    if !charts.is_empty() && grid.is_none() {
        let shown = |p: &str| {
            charts.iter().any(|c| {
                fold(&c.group) == fold(p)
                    || c.series.as_ref().is_some_and(|(s, _)| fold(s) == fold(p))
                    || c.resources
                        .iter()
                        .filter_map(|i| resources.get(*i))
                        .any(|r| fold(&r.path) == fold(p))
            })
        };
        crate::looks::no_texts(ex, settings, &|p| !shown(p))?;
    }
    if let Some(gp) = &mut group {
        let foreign = |p: &str| part.is_some_and(|i| i.foreign(p));
        if gp.template.is_none() && gp.table_template().is_none() && gp.detail_look.is_none() {
            gp.set_looks(ex, settings, &fields, &foreign)?;
        } else {
            crate::looks::no_texts(ex, settings, &foreign)?;
        }
    }
    if let Some(gp) = &group {
        let column = |p: &String| {
            let f = fields.iter().find(|f| fold(&f.path) == fold(p));
            f.map_or_else(|| p.clone(), |f| f.column.clone())
        };
        let others: Vec<String> = part
            .map(|p| p.shared.iter().map(column).collect())
            .unwrap_or_default();
        for p in gp.paths().into_iter().chain(others) {
            if !groups.iter().any(|x| fold(x) == fold(&p)) {
                groups.push(p);
            }
        }
    }
    for c in &calcs {
        if let Some(b) = crate::balance::same_as(&set, &c.expr) {
            summed.push((b, format!("вычисляемое поле {} над остатком", c.path)));
        }
    }
    if !summed.is_empty() {
        let mut used = groups.clone();
        for f in &set {
            if crate::balance::role_of(&f.path, &f.role)?.required {
                used.push(f.path.clone());
            }
        }
        for (path, refusal) in &summed {
            if crate::balance::counts(&set, std::slice::from_ref(path), &used, false)? {
                return Err(no(refusal));
            }
        }
    }
    let older = before(ex.env().compat(), (8, 3, 21));
    let reads_order = !before_8_3_16(ex.env().compat());
    if let Some(gp) = &mut group {
        let by: Vec<String> = filters.iter().map(|f| f.path.clone()).collect();
        gp.balance = crate::balance::plan(&fields, gp, &by, older)?;
        gp.null_skips = crate::balance::null_skips(&fields, gp)?;
        gp.query_order = reads_order && gp.sorted_by_query();
        gp.processor_order = before(ex.env().compat(), (8, 3, 13));
        gp.formats = formats.clone();
        if gp.balance.is_some() {
            if gp.supplement {
                return Err(no("дополнение периодов с остатками"));
            }
            if let Some(c) = calcs.iter().find(|c| {
                gp.resources.iter().any(|r| fold(&r.path) == fold(&c.path))
                    && crate::balance::is_balance(&fields, &c.expr)
            }) {
                return Err(no(&format!("вычисляемое поле {} над остатком", c.path)));
            }
        }
    }
    let shown: Vec<String> = resources
        .iter()
        .map(|r| r.path.clone())
        .chain(
            hier.iter()
                .flat_map(|h| h.columns.iter().map(|c| c.path.clone())),
        )
        .collect();
    if group.is_none() && crate::balance::counts(&fields, &shown, &groups, pivot.is_some())? {
        return Err(no(
            "остатки с периодом или по видам счетов не в дереве группировок",
        ));
    }
    let mut used_columns: Vec<String> = groups
        .iter()
        .cloned()
        .chain(resources.iter().map(|r| r.path.clone()))
        .collect();
    let used_calcs: Vec<&Calc> = calcs
        .iter()
        .filter(|c| used_columns.iter().any(|u| fold(u) == fold(&c.path)))
        .collect();
    let expand = |list: &[String]| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for u in list {
            let names: Vec<String> = match calcs.iter().find(|c| fold(&c.path) == fold(u)) {
                Some(c) => c.columns.clone(),
                None => vec![u.clone()],
            };
            for n in names {
                if !out.iter().any(|o| fold(o) == fold(&n)) {
                    out.push(n);
                }
            }
        }
        out
    };
    used_columns = expand(&used_columns);
    let groups = expand(&groups);
    if let Some(p) = &pivot {
        for f in p.dims.iter().chain(&p.periods) {
            if !used_columns.iter().any(|u| fold(u) == fold(f)) {
                used_columns.push(f.clone());
            }
        }
    }
    if let Some(b) = group.as_ref().and_then(|gp| gp.balance.as_ref()) {
        for f in b.columns() {
            if !used_columns.iter().any(|u| fold(u) == fold(f)) {
                used_columns.push(f.clone());
            }
        }
    }
    let names = column_names(ex, &query);
    let only_details = detail.is_some()
        && charts.is_empty()
        && table.is_none()
        && pivot.is_none()
        && grid.is_none()
        && hier.is_none()
        && group.is_none();
    let compat = ex.env().compat();
    if !only_details && before_8_3_16(compat) && !before(compat, (8, 3, 13)) {
        let probe = generate(&query, names.as_deref(), &used_columns, &[], &args, true)?;
        let by = set_order_columns(&probe)?;
        if !by.is_empty() {
            match &mut group {
                Some(gp) if !gp.table => gp.set_order = by,
                _ => {
                    return Err(no(
                        "порядок запроса набора при режиме совместимости до 8.3.16",
                    ));
                }
            }
        }
    }
    let refs = reference_columns(ex, &query, &used_columns, &groups, &args, &params)?;
    let presentation = |g: &str| {
        refs.iter()
            .any(|r| fold(r) == fold(g))
            .then(|| format!("{g}Представление"))
    };
    for c in &mut charts {
        c.presentation = presentation(&c.group);
        if let Some((p, pres)) = &mut c.series {
            *pres = presentation(p);
        }
    }
    if let Some(t) = &mut table {
        t.row.presentation = presentation(&t.row.path);
        if !t.no_columns {
            t.col.presentation = presentation(&t.col.path);
        }
    }
    if let Some(d) = &mut detail {
        for c in &mut d.columns {
            c.presentation = presentation(&c.path);
        }
    }
    if let Some(g) = &mut grid {
        g.set_presentations(presentation);
    }
    if let Some(h) = &mut hier {
        for c in h.columns.iter_mut().filter(|c| c.chrc.is_none()) {
            c.presentation = presentation(&c.path);
        }
    }
    if let Some(p) = &mut pivot {
        for l in &mut p.rows {
            l.axis.presentation = presentation(&l.axis.path);
        }
        p.col.presentation = presentation(&p.col.path);
    }
    if let Some(gp) = &mut group {
        gp.set_presentations(presentation);
        gp.typed_format = !fields.is_empty() || !resources.is_empty();
        gp.table_total = !before(ex.env().compat(), (8, 3, 12));
    }
    let mut conditions: Vec<(String, &'static str, String)> = Vec::new();
    let mut of_table: Vec<(String, &'static str, String)> = Vec::new();
    for f in &filters {
        let condition = (
            f.column.clone(),
            enum_name(&f.kind).unwrap_or_default(),
            f.param.clone(),
        );
        match dimension_not_selected(ex, &query, names.as_deref(), &f.column)? {
            true => of_table.push(condition),
            false => conditions.push(condition),
        }
    }
    for (field, _) in &or_filter {
        if dimension_not_selected(ex, &query, names.as_deref(), field)? {
            return Err(no(&format!(
                "группа отбора настроек по измерению {field} вне запроса набора"
            )));
        }
    }
    let shape = SetShape {
        top: only_details,
        grouped: !resources.is_empty() && !crate::balance::any(&fields, &shown),
    };
    let template = generate_with(
        &query,
        names.as_deref(),
        &used_columns,
        &refs,
        &args,
        &conditions,
        &of_table,
        &or_filter,
        &[],
        false,
        shape,
    )?;
    let exec = match used_calcs.is_empty() {
        true => None,
        false => Some(generate_with(
            &query,
            names.as_deref(),
            &used_columns,
            &refs,
            &args,
            &conditions,
            &of_table,
            &or_filter,
            &used_calcs,
            false,
            shape,
        )?),
    };
    let query = template;
    params.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Plan {
        query,
        params,
        resources,
        charts,
        data_params,
        vc: false,
        records: None,
        table,
        detail,
        pivot,
        grid,
        hier,
        group,
        filters,
        no_sets,
        exec,
        title,
        set_name: None,
        parts: Vec::new(),
    })
}

fn known_parameters(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
) -> CallResult<Vec<(String, Value)>> {
    let mut own = crate::param_expr::schema_params(ex, schema)?;
    let mut out: Vec<(String, Value)> = Vec::new();
    for p in elements(ex, settings, "ПараметрыДанных")? {
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let live = used(ex, &p)?;
        crate::param_expr::mark_unknown(&mut own, &name, &p, live);
        let schema_param = own.iter().find(|p| fold(&p.name) == fold(&name));
        if schema_param.is_some_and(|p| !p.expr.is_empty() || p.unknown)
            || !(live || schema_param.is_some_and(|p| p.always))
        {
            continue;
        }
        let v = get(ex, &p, "Значение")?;
        let v = crate::param_expr::held(settings, &own, &name, v);
        out.push((name, v));
    }
    for p in own {
        if p.always
            && p.expr.is_empty()
            && !p.unknown
            && !out.iter().any(|(n, _)| fold(n) == fold(&p.name))
        {
            out.push((p.name, p.value));
        }
    }
    Ok(out)
}

#[derive(Default)]
pub(crate) struct SettingsRefs {
    xml: Option<String>,
    unordered: Option<String>,
}

fn without_orders(xml: &str) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    loop {
        let start = rest.match_indices('<').find(|(i, _)| {
            let tag = rest.get(i + 1..).unwrap_or_default();
            let name = tag.split(['>', ' ', '/']).next().unwrap_or_default();
            let local = name.rsplit(':').next().unwrap_or_default();
            local == "order" && tag.get(name.len()..).is_some_and(|t| t.starts_with('>'))
        });
        let Some((i, _)) = start else {
            out.push_str(rest);
            return out;
        };
        out.push_str(rest.get(..i).unwrap_or_default());
        let after = rest.get(i..).unwrap_or_default();
        let name = after
            .get(1..)
            .unwrap_or_default()
            .split('>')
            .next()
            .unwrap_or_default();
        let end = format!("</{name}>");
        match after.find(&end) {
            Some(j) => rest = after.get(j + end.len()..).unwrap_or_default(),
            None => return out,
        }
    }
}

impl SettingsRefs {
    pub(crate) fn mention(
        &mut self,
        ex: &mut Execution,
        settings: &Value,
        path: &str,
    ) -> CallResult<bool> {
        if self.xml.is_none() {
            self.xml = Some(fold(&settings_xml(ex, settings)?));
        }
        let xml = self.xml.as_deref().unwrap_or_default();
        let p = fold(path.trim());
        if p.is_empty() {
            return Ok(false);
        }
        Ok([
            format!(">{p}<"),
            format!(">{p}."),
            format!("[{p}]"),
            format!("[{p}."),
        ]
        .iter()
        .any(|n| xml.contains(n.as_str())))
    }

    pub(crate) fn mention_outside_order(
        &mut self,
        ex: &mut Execution,
        settings: &Value,
        path: &str,
    ) -> CallResult<bool> {
        if self.unordered.is_none() {
            self.mention(ex, settings, "")?;
            self.unordered = Some(without_orders(self.xml.as_deref().unwrap_or_default()));
        }
        let xml = self.unordered.as_deref().unwrap_or_default();
        let p = fold(path.trim());
        if p.is_empty() {
            return Ok(false);
        }
        Ok([
            format!(">{p}<"),
            format!(">{p}."),
            format!("[{p}]"),
            format!("[{p}."),
        ]
        .iter()
        .any(|n| xml.contains(n.as_str())))
    }
}

struct Constants {
    query: String,
    fields: Vec<SetField>,
}

fn constant_fields(
    ex: &mut Execution,
    schema: &Value,
    set: &Value,
    settings: &Value,
    query: &str,
    refs: &mut SettingsRefs,
) -> CallResult<Option<Constants>> {
    let mut set_paths: Vec<String> = Vec::new();
    for f in items_of(ex, set, "Поля")? {
        set_paths.push(text(ex, &f, "ПутьКДанным")?);
    }
    let calculated = items_of(ex, schema, "ВычисляемыеПоля")?;
    if calculated.is_empty() {
        return Ok(None);
    }
    for p in &set_paths {
        if refs.mention_outside_order(ex, settings, p)? {
            return Ok(None);
        }
    }
    let mut consts: Vec<(String, String, String)> = Vec::new();
    for c in calculated {
        let path = text(ex, &c, "ПутьКДанным")?;
        if !refs.mention(ex, settings, &path)? {
            continue;
        }
        let Some(value) = constant_text(&text(ex, &c, "Выражение")?) else {
            return Ok(None);
        };
        consts.push((path, value, text(ex, &c, "Заголовок")?));
    }
    if consts.is_empty() {
        return Ok(None);
    }
    for n in column_names(ex, query).unwrap_or_default() {
        if !set_paths.iter().any(|p| fold(p) == fold(&n))
            && refs.mention_outside_order(ex, settings, &n)?
        {
            return Ok(None);
        }
    }
    let query = format!(
        "ВЫБРАТЬ {}",
        consts
            .iter()
            .map(|(p, v, _)| format!("{v} КАК {p}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let fields = consts
        .into_iter()
        .map(|(path, _, title)| SetField {
            column: path.clone(),
            title: if title.is_empty() {
                path.clone()
            } else {
                title
            },
            path,
            role: String::new(),
            calc: false,
        })
        .collect();
    Ok(Some(Constants { query, fields }))
}

fn constant_text(expr: &str) -> Option<String> {
    let e = expr.trim();
    let number = {
        let digits = e.strip_prefix('-').unwrap_or(e);
        !digits.is_empty()
            && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
            && digits.chars().filter(|c| *c == '.').count() <= 1
            && !digits.starts_with('.')
            && !digits.ends_with('.')
    };
    let string = e.len() >= 2
        && e.starts_with('"')
        && e.ends_with('"')
        && !e[1..e.len() - 1].replace("\"\"", "").contains('"');
    let boolean = ["истина", "ложь", "true", "false"].contains(&fold(e).as_str());
    (number || string || boolean).then(|| e.to_string())
}

fn settings_xml(ex: &mut Execution, settings: &Value) -> CallResult<String> {
    let writer_ty = catalog_type("XMLWriter").ok_or_else(|| no("запись XML настроек"))?;
    let writer = ex.construct(writer_ty, &mut [])?;
    ex.call_method(&writer, "УстановитьСтроку", &mut [], false)?;
    let xdto = ex.global_property("СериализаторXDTO")?;
    ex.call_method(
        &xdto,
        "ЗаписатьXML",
        &mut [Arg::Val(writer.clone()), Arg::Val(settings.clone())],
        false,
    )?;
    let v = ex.call_method(&writer, "Закрыть", &mut [], true)?;
    Ok(match v {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    })
}

fn type_named(name: &str) -> Option<TypeId> {
    catalog_type(name).map(TypeId::of_catalog)
}

pub(crate) fn resource_of(
    resources: &mut Vec<Resource>,
    totals: &[crate::compose::Total],
    fields: &[SetField],
    path: &str,
) -> CallResult<usize> {
    if let Some(i) = resources.iter().position(|r| fold(&r.path) == fold(path)) {
        return Ok(i);
    }
    let t = totals
        .iter()
        .find(|t| fold(&t.path) == fold(path))
        .ok_or_else(|| no(&format!("выбрано поле {path}, не ресурс")))?;
    let col = &t.arg;
    let f = fields
        .iter()
        .find(|f| fold(&f.path) == fold(col))
        .ok_or_else(|| no(&format!("ресурс по полю {col} вне набора")))?;
    if fold(&f.column) != fold(&f.path) || fold(col) != fold(path) {
        return Err(no(&format!("ресурс {path} по другому полю")));
    }
    resources.push(Resource {
        agg: t.agg,
        path: f.path.clone(),
        title: if f.title.is_empty() {
            crate::quick::title_of_name(&f.path)
        } else {
            f.title.clone()
        },
    });
    Ok(resources.len() - 1)
}

pub(crate) fn skipped(v: &Value) -> CallResult<()> {
    let Value::Object(o) = v else { return Ok(()) };
    let Some(node) = crate::node::rc_of_obj(o) else {
        return Ok(());
    };
    match node.prop_value(crate::xml::SKIPPED) {
        Some(Value::String(s)) if !s.is_empty() => {
            Err(no(&format!("элементы структуры {}", s.to_string_lossy())))
        }
        _ => Ok(()),
    }
}

#[derive(Clone, Debug)]
pub(crate) enum OrderItem {
    Auto,
    Field(String, bool),
}

pub(crate) fn order_items_of(
    ex: &mut Execution,
    v: &Value,
    name: &str,
) -> CallResult<Vec<OrderItem>> {
    let order = get(ex, v, name)?;
    order_items(ex, &order)
}

fn order_items(ex: &mut Execution, order: &Value) -> CallResult<Vec<OrderItem>> {
    let mut out = Vec::new();
    for o in items_of(ex, order, "Элементы")? {
        if !used(ex, &o)? {
            continue;
        }
        if is(&o, "DataCompositionAutoOrderItem") {
            out.push(OrderItem::Auto);
            continue;
        }
        let field = path_of(&get(ex, &o, "Поле")?, Kind::Field).unwrap_or_default();
        let desc = enum_name(&get(ex, &o, "ТипУпорядочивания")?) == Some("Desc");
        out.push(OrderItem::Field(field, desc));
    }
    Ok(out)
}

fn shows_nothing(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    let records = |ex: &mut Execution, g: &Value| -> CallResult<bool> {
        for f in elements(ex, g, "ПоляГруппировки")? {
            if used(ex, &f)? {
                return Ok(false);
            }
        }
        Ok(selected_kind(ex, g)? != Selection::Fields && items_of(ex, g, "Структура")?.is_empty())
    };
    if is(item, "DataCompositionGroup") {
        return records(ex, item);
    }
    if !is(item, "DataCompositionTable") || selected_kind(ex, item)? == Selection::Fields {
        return Ok(false);
    }
    let mut rows = 0;
    for c in items_of(ex, item, "Колонки")? {
        if used(ex, &c)? {
            return Ok(false);
        }
    }
    for r in items_of(ex, item, "Строки")? {
        if !used(ex, &r)? {
            continue;
        }
        if !records(ex, &r)? {
            return Ok(false);
        }
        rows += 1;
    }
    Ok(rows > 0)
}

#[derive(PartialEq)]
pub(crate) enum Selection {
    Empty,
    Auto,
    Fields,
}

pub(crate) fn selected_kind(ex: &mut Execution, owner: &Value) -> CallResult<Selection> {
    let mut kind = Selection::Empty;
    for s in elements(ex, owner, "Выбор")? {
        if !used(ex, &s)? {
            continue;
        }
        if is(&s, "DataCompositionAutoSelectedField") {
            if kind == Selection::Empty {
                kind = Selection::Auto;
            }
        } else {
            kind = Selection::Fields;
        }
    }
    Ok(kind)
}

pub(crate) fn selected(ex: &mut Execution, owner: &Value) -> CallResult<Vec<String>> {
    let mut out = Vec::new();
    for s in elements(ex, owner, "Выбор")? {
        if !used(ex, &s)? || is(&s, "DataCompositionAutoSelectedField") {
            continue;
        }
        if !is(&s, "DataCompositionSelectedField") {
            return Err(no("группа выбранных полей"));
        }
        out.push(path_of(&get(ex, &s, "Поле")?, Kind::Field).unwrap_or_default());
    }
    Ok(out)
}

fn has_folder(ex: &mut Execution, owner: &Value) -> CallResult<bool> {
    for s in elements(ex, owner, "Выбор")? {
        if used(ex, &s)? && is(&s, "DataCompositionSelectedFieldGroup") {
            return Ok(true);
        }
    }
    Ok(false)
}

fn titled(mut gp: crate::group::GroupPlan, titles: &[(String, String)]) -> crate::group::GroupPlan {
    let retitle = |c: &mut crate::group::GroupColumn| {
        if let Some((_, t)) = titles.iter().find(|(p, _)| fold(p) == fold(&c.path)) {
            c.title = t.clone();
        }
    };
    gp.details.iter_mut().flatten().for_each(retitle);
    gp.resources.iter_mut().for_each(retitle);
    gp
}

fn appearance_template(ex: &mut Execution, settings: &Value) -> CallResult<Option<String>> {
    for p in elements(ex, settings, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if name == "МакетОформления" {
            let v = get(ex, &p, "Значение")?;
            return Ok(Some(ex.present(&v)?.to_string_lossy()));
        }
    }
    Ok(None)
}

fn attributes_separately(ex: &mut Execution, settings: &Value) -> CallResult<bool> {
    for p in elements(ex, settings, "ПараметрыВывода")? {
        if used(ex, &p)?
            && path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).as_deref()
                == Some("РасположениеРеквизитов")
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn output_type(ex: &mut Execution, owner: &Value, template: bool) -> CallResult<Option<Value>> {
    let mut found = None;
    if !template {
        no_title(ex, owner)?;
    }
    for p in elements(ex, owner, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if template && name == "МакетОформления" {
            continue;
        }
        if no_op_output(ex, &p, &name)? {
            continue;
        }
        if template
            && name == "РасположениеРеквизитов"
            && enum_name(&get(ex, &p, "Значение")?) == Some("Separately")
        {
            continue;
        }
        if name == "ВыводитьОтбор"
            && (template || enum_name(&get(ex, &p, "Значение")?) == Some("DontOutput"))
        {
            continue;
        }
        if template && name == "ВертикальноеРасположениеОбщихИтогов"
        {
            continue;
        }
        if template
            && name == "ФиксацияСверху"
            && matches!(
                enum_name(&get(ex, &p, "Значение")?),
                Some("Auto" | "DontUse")
            )
        {
            continue;
        }
        if name != "ТипДиаграммы" {
            return Err(no(&format!("параметр вывода {name}")));
        }
        found = Some(get(ex, &p, "Значение")?);
    }
    Ok(found)
}

pub(crate) fn no_op_output(ex: &mut Execution, p: &Value, name: &str) -> CallResult<bool> {
    Ok(match name {
        "Заголовок" | "ВыводитьЗаголовок" | "ВыводитьПараметрыДанных" => {
            true
        }
        "РасположениеПолейГруппировки" => {
            enum_name(&get(ex, p, "Значение")?) == Some("Together")
        }
        _ => false,
    })
}

fn settings_text_color(ex: &mut Execution, settings: &Value) -> CallResult<Option<String>> {
    let mut out = None;
    for a in elements(ex, settings, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        let mut narrowed = false;
        for f in elements(ex, &a, "Поля")? {
            narrowed |= used(ex, &f)?;
        }
        for f in elements(ex, &a, "Отбор")? {
            narrowed |= used(ex, &f)?;
        }
        if narrowed {
            continue;
        }
        for p in elements(ex, &a, "Оформление")? {
            if !used(ex, &p)? {
                continue;
            }
            if path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).as_deref() != Some("ЦветТекста")
            {
                continue;
            }
            let v = get(ex, &p, "Значение")?;
            out = Some(color_text(ex, &p, &v)?);
        }
    }
    Ok(out)
}

pub(crate) fn color_element(
    ex: &mut Execution,
    item: &Value,
    v: &Value,
    name: &str,
) -> CallResult<Option<String>> {
    if let Ok(t) = color_text(ex, item, v) {
        return Ok(Some(format!("<{name}>{t}</{name}>")));
    }
    if !is(v, "Color") || enum_name(&get(ex, v, "Вид")?) != Some("WebColor") {
        return Ok(None);
    }
    let raw = item
        .as_object()
        .and_then(crate::node::rc_of_obj)
        .and_then(|n| match n.prop_value(crate::xml::VALUE_RAW) {
            Some(Value::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        })
        .unwrap_or_default();
    let web = xml_tree::parse(&raw)
        .ok()
        .and_then(|d| d.root_element().text().map(|t| t.trim().to_string()))
        .and_then(|t| t.split_once(':').map(|(_, n)| n.to_string()));
    Ok(web
        .filter(|n| !n.is_empty() && n.chars().all(char::is_alphanumeric))
        .map(|n| {
            format!(
                "<{name} xmlns:d8p1=\"http://v8.1c.ru/8.1/data/ui/colors/web\">d8p1:{n}</{name}>"
            )
        }))
}

fn color_text(ex: &mut Execution, item: &Value, v: &Value) -> CallResult<String> {
    if is(v, "Color") && enum_name(&get(ex, v, "Вид")?) == Some("Absolute") {
        let mut s = String::from("#");
        for c in ["Красный", "Зеленый", "Синий"] {
            let n = match get(ex, v, c)? {
                Value::Number(n) => n.to_i64().unwrap_or(0),
                _ => 0,
            };
            s.push_str(&format!("{:02X}", n.clamp(0, 255)));
        }
        return Ok(s);
    }
    let raw = item
        .as_object()
        .and_then(crate::node::rc_of_obj)
        .and_then(|n| match n.prop_value(crate::xml::VALUE_RAW) {
            Some(Value::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        })
        .unwrap_or_default();
    let text = xml_tree::parse(&raw)
        .ok()
        .and_then(|d| d.root_element().text().map(|t| t.trim().to_string()))
        .unwrap_or_default();
    match text.strip_prefix("style:") {
        Some(name) if !name.is_empty() && !name.contains([':', '<', '&']) => Ok(text),
        _ => Err(no("ЦветТекста условного оформления настроек не стиля")),
    }
}

fn fix_top_off(ex: &mut Execution, settings: &Value) -> CallResult<bool> {
    for p in elements(ex, settings, "ПараметрыВывода")? {
        if used(ex, &p)?
            && path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).as_deref()
                == Some("ФиксацияСверху")
        {
            return Ok(enum_name(&get(ex, &p, "Значение")?) == Some("DontUse"));
        }
    }
    Ok(false)
}

fn vertical_totals(
    ex: &mut Execution,
    settings: &Value,
) -> CallResult<Option<crate::group::GrandAt>> {
    for p in elements(ex, settings, "ПараметрыВывода")? {
        if used(ex, &p)?
            && path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).as_deref()
                == Some("ВертикальноеРасположениеОбщихИтогов")
        {
            let (begin, end) = match enum_name(&get(ex, &p, "Значение")?) {
                Some("Auto" | "End") => return Ok(None),
                Some("Begin") => (true, false),
                Some("BeginAndEnd") => (true, true),
                Some("None") => (false, false),
                other => {
                    return Err(no(&format!(
                        "ВертикальноеРасположениеОбщихИтогов {}",
                        other.unwrap_or_default()
                    )));
                }
            };
            return Ok(Some(crate::group::GrandAt { begin, end }));
        }
    }
    Ok(None)
}

fn output_mode(
    ex: &mut Execution,
    settings: &Value,
    name: &str,
) -> CallResult<Option<&'static str>> {
    for p in elements(ex, settings, "ПараметрыВывода")? {
        if used(ex, &p)?
            && path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).as_deref() == Some(name)
        {
            return Ok(enum_name(&get(ex, &p, "Значение")?));
        }
    }
    Ok(None)
}

pub(crate) fn title_of(
    ex: &mut Execution,
    owner: &Value,
    settings: bool,
) -> CallResult<Option<String>> {
    let mut mode: Option<&'static str> = None;
    let mut title = String::new();
    for p in elements(ex, owner, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        match path_of(&get(ex, &p, "Параметр")?, Kind::Parameter)
            .unwrap_or_default()
            .as_str()
        {
            "ВыводитьЗаголовок" => mode = enum_name(&get(ex, &p, "Значение")?),
            "Заголовок" => {
                let v = get(ex, &p, "Значение")?;
                title = ex.present(&v)?.to_string_lossy();
            }
            _ => {}
        }
    }
    let output = match mode {
        Some("DontOutput") => false,
        Some("Output") => true,
        Some("OutputFilled") if !settings => false,
        _ => !title.trim().is_empty(),
    };
    Ok(output.then_some(title))
}

pub(crate) fn settings_title(ex: &mut Execution, settings: &Value) -> CallResult<Option<String>> {
    title_of(ex, settings, true)
}

pub(crate) fn no_title(ex: &mut Execution, owner: &Value) -> CallResult<()> {
    if title_of(ex, owner, false)?.is_some() {
        return Err(no("параметр вывода Заголовок группировки"));
    }
    Ok(())
}

fn nested_enum(ex: &mut Execution, owner: &Value, name: &str) -> CallResult<Option<&'static str>> {
    for p in elements(ex, owner, "ПараметрыВывода")? {
        let pname = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if pname != "ТипДиаграммы" {
            continue;
        }
        let Value::Object(o) = &p else { continue };
        let Some(node) = crate::node::rc_of_obj(o) else {
            continue;
        };
        let Some(coll) = node.child(crate::node::NESTED_VALUES) else {
            continue;
        };
        for item in coll.items_rc() {
            if !matches!(item.prop_value("Use"), Some(Value::Bool(true))) {
                continue;
            }
            let n = item
                .prop_value("Parameter")
                .and_then(|v| path_of(&v, Kind::Parameter))
                .unwrap_or_default();
            if n == name {
                return Ok(match item.prop_value("Value") {
                    Some(Value::String(t)) => match t.to_string_lossy().as_str() {
                        "DontUse" => Some("DontUse"),
                        "Use" => Some("Use"),
                        _ => None,
                    },
                    Some(v) => enum_name(&v),
                    None => None,
                });
            }
        }
    }
    Ok(None)
}

fn chart_appearance(
    ex: &mut Execution,
    owner: &Value,
) -> CallResult<(Option<&'static str>, Option<String>)> {
    let mut marker = None;
    let mut trendlines = None;
    for a in elements(ex, owner, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        if !elements(ex, &a, "Поля")?.is_empty() || !elements(ex, &a, "Отбор")?.is_empty()
        {
            continue;
        }
        for p in elements(ex, &a, "Оформление")? {
            if !used(ex, &p)? {
                continue;
            }
            let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
            let v = get(ex, &p, "Значение")?;
            match name.as_str() {
                "МаркерВДиаграмме" => marker = enum_name(&v),
                "ЛинииТрендаВДиаграмме" if is(&v, "XDTODataObject") => {
                    let w = ex.construct_by_name("ЗаписьXML", &mut [])?;
                    ex.call_method(&w, "УстановитьСтроку", &mut [], false)?;
                    let factory = ex.global_property("ФабрикаXDTO")?;
                    ex.call_method(
                        &factory,
                        "ЗаписатьXML",
                        &mut [
                            Arg::Val(w.clone()),
                            Arg::Val(v),
                            Arg::Val(Value::from("value")),
                            Arg::Val(Value::from("")),
                        ],
                        false,
                    )?;
                    let text = ex.call_method(&w, "Закрыть", &mut [], true)?;
                    trendlines = Some(ex.present(&text)?.to_string_lossy());
                }
                _ => {}
            }
        }
    }
    Ok((marker, trendlines))
}

fn nested_raw(ex: &mut Execution, owner: &Value, name: &str) -> CallResult<Option<String>> {
    for p in elements(ex, owner, "ПараметрыВывода")? {
        let pname = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if pname != "ТипДиаграммы" {
            continue;
        }
        let Value::Object(o) = &p else { continue };
        let Some(node) = crate::node::rc_of_obj(o) else {
            continue;
        };
        let Some(Value::String(all)) = node.prop_value(crate::node::NESTED_RAW) else {
            continue;
        };
        let all = all.to_string_lossy();
        for part in all.split('\u{2}') {
            if let Some((n, raw)) = part.split_once('\u{1}')
                && n == name
            {
                return Ok(Some(raw.to_string()));
            }
        }
    }
    Ok(None)
}

fn point_format(ex: &mut Execution, point: &Value) -> CallResult<(Option<String>, bool)> {
    let mut format = None;
    let mut color_priority = false;
    for a in elements(ex, point, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        let fields = elements(ex, &a, "Поля")?;
        let filter = elements(ex, &a, "Отбор")?;
        if !fields.is_empty() || !filter.is_empty() {
            return Err(no("условное оформление с полями или отбором"));
        }
        for p in elements(ex, &a, "Оформление")? {
            if !used(ex, &p)? {
                continue;
            }
            let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
            let v = get(ex, &p, "Значение")?;
            let shown = ex.present(&v)?.to_string_lossy();
            if name == "ЦветВДиаграмме"
                && is(&v, "Color")
                && enum_name(&get(ex, &v, "Вид")?) == Some("AutoColor")
            {
                color_priority = true;
                continue;
            }
            if name != "Формат" {
                return Err(no(&format!("оформление {name}")));
            }
            format = Some(shown);
        }
    }
    Ok((format, color_priority))
}

pub(crate) fn filled(v: &Value) -> bool {
    match v {
        Value::Undefined | Value::Null => false,
        Value::Date(d) => *d != BslDate::EMPTY,
        _ => true,
    }
}

#[allow(clippy::type_complexity)]
fn parameters(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
) -> CallResult<(
    Vec<(String, String)>,
    Vec<(String, Value)>,
    Vec<(String, Value)>,
)> {
    let mut given: Vec<(String, Value)> = Vec::new();
    let mut set: Vec<(String, Value, bool)> = Vec::new();
    let mut own = crate::param_expr::schema_params(ex, schema)?;
    for p in elements(ex, settings, "ПараметрыДанных")? {
        let live = used(ex, &p)?;
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        crate::param_expr::mark_unknown(&mut own, &name, &p, live);
        let mut v = get(ex, &p, "Значение")?;
        if is(&v, "StandardBeginningDate") {
            v = get(ex, &v, "Дата")?;
        }
        if is(&v, "StandardPeriod")
            && !matches!(
                enum_name(&get(ex, &v, "Вариант")?),
                Some("Custom" | "Month")
            )
        {
            let (from, to) = (get(ex, &v, "ДатаНачала")?, get(ex, &v, "ДатаОкончания")?);
            v = ex.construct_by_name("СтандартныйПериод", &mut [Arg::Val(from), Arg::Val(to)])?;
        }
        let v = crate::param_expr::held(settings, &own, &name, v);
        set.push((name.clone(), v.clone(), live));
        if live {
            given.push((name, v));
        }
    }
    let own = crate::param_expr::schema_params(ex, schema)?;
    let mut values: Vec<(String, Value)> = Vec::new();
    let mut by_name: Vec<(String, Value)> = Vec::new();
    let mut titles: Vec<(String, String)> = Vec::new();
    let mut dates: Vec<String> = Vec::new();
    let mut beginnings: Vec<String> = Vec::new();
    for p in items_of(ex, schema, "Параметры")? {
        let name = text(ex, &p, "Имя")?;
        let title = text(ex, &p, "Заголовок")?;
        if date_only(ex, &p)? {
            dates.push(name.clone());
        }
        if beginning_only(ex, &p)? {
            beginnings.push(name.clone());
        }
        titles.push((
            name.clone(),
            if title.is_empty() {
                crate::quick::title_of_name(&name)
            } else {
                title
            },
        ));
        let expr = text(ex, &p, "Выражение")?;
        let expr = expr.trim();
        if expr.is_empty() {
            if own
                .iter()
                .any(|p| p.unknown && fold(&p.name) == fold(&name))
            {
                if mentioned(ex, schema, &name)? {
                    return Err(crate::param_expr::no_empty(&name));
                }
                continue;
            }
            let always = own.iter().any(|p| p.always && fold(&p.name) == fold(&name));
            let mine = set
                .iter()
                .find(|(n, _, u)| fold(n) == fold(&name) && (*u || always));
            if let Some((_, v, _)) = mine {
                let v = v.clone();
                if filled_period(ex, &v)? {
                    values.push((name.clone(), v.clone()));
                    by_name.push((name, v));
                } else if !is(&v, "StandardPeriod") {
                    values.push((name, v));
                }
            } else {
                if always
                    || own
                        .iter()
                        .any(|p| p.restricted && fold(&p.name) == fold(&name))
                {
                    values.push((name, get(ex, &p, "Значение")?));
                }
            }
            continue;
        }
        let computed = match crate::param_expr::value_of(ex, expr, &own, &set)? {
            Ok(v) => v,
            Err(e) => {
                if mentioned(ex, schema, &name)? {
                    return Err(e);
                }
                continue;
            }
        };
        if computed.is_none()
            && own
                .iter()
                .any(|p| p.unknown && fold(&p.name) == fold(&name))
        {
            if mentioned(ex, schema, &name)? {
                return Err(crate::param_expr::no_empty(&name));
            }
            continue;
        }
        let v = computed.or_else(|| {
            let p = own.iter().find(|p| fold(&p.name) == fold(&name))?;
            let mine = set
                .iter()
                .find(|(n, _, u)| fold(n) == fold(&name) && (*u || p.always))
                .map(|(_, v, _)| v.clone());
            mine.or_else(|| (p.always || p.restricted).then(|| p.value.clone()))
        });
        let Some(v) = v else {
            continue;
        };
        values.push((name.clone(), v.clone()));
        if filled(&v) {
            by_name.push((name, v));
        }
    }
    let mut args = Vec::new();
    for (i, name) in ["НачалоПериода", "КонецПериода"].iter().enumerate() {
        if let Some((_, v)) = by_name.iter().find(|(n, _)| fold(n) == fold(name)) {
            let generated = if args.is_empty() {
                "П".to_string()
            } else {
                format!("П{}", args.len() + 1)
            };
            args.push((i.to_string(), generated.clone()));
            values.push((generated, v.clone()));
        }
    }
    let mut data_params = Vec::new();
    for (name, v) in &given {
        let title = titles
            .iter()
            .find(|(n, _)| fold(n) == fold(name))
            .map_or(name.clone(), |(_, t)| t.clone());
        let shown = match v {
            Value::Date(_) if beginnings.iter().any(|n| fold(n) == fold(name)) => {
                let empty = ex.present(&Value::Date(BslDate::EMPTY))?;
                Value::from(empty.to_string_lossy().as_str())
            }
            Value::Date(d)
                if *d != BslDate::EMPTY && dates.iter().any(|n| fold(n) == fold(name)) =>
            {
                ex.call_global(
                    "Формат",
                    &mut [Arg::Val(v.clone()), Arg::Val(Value::from("ДЛФ=D"))],
                )?
            }
            _ => v.clone(),
        };
        data_params.push((title, shown));
    }
    Ok((args, values, data_params))
}

fn date_only(ex: &mut Execution, p: &Value) -> CallResult<bool> {
    let ty = get(ex, p, "ТипЗначения")?;
    if !is(&ty, "TypeDescription") {
        return Ok(false);
    }
    let q = get(ex, &ty, "КвалификаторыДаты")?;
    Ok(enum_name(&get(ex, &q, "ЧастиДаты")?) == Some("Date"))
}

fn beginning_only(ex: &mut Execution, p: &Value) -> CallResult<bool> {
    let ty = get(ex, p, "ТипЗначения")?;
    let types = bsl_stdlib::type_description_of(&ty)
        .map(|t| t.types().to_vec())
        .unwrap_or_default();
    Ok(match types.as_slice() {
        [t] => ex.runtime().types().name(*t, bsl_vm::Lang::Ru) == "СтандартнаяДатаНачала",
        _ => false,
    })
}

fn mentioned(ex: &mut Execution, schema: &Value, name: &str) -> CallResult<bool> {
    let mut texts = Vec::new();
    for set in items_of(ex, schema, "НаборыДанных")? {
        if is(&set, "DataCompositionSchemaDataSetQuery") {
            texts.push(text(ex, &set, "Запрос")?);
        } else {
            return Ok(true);
        }
    }
    let period = ["НачалоПериода", "КонецПериода"]
        .iter()
        .any(|n| fold(n) == fold(name));
    if period
        && texts.iter().any(|t| {
            let t = fold(t);
            [".остатки", ".обороты", ".остаткииобороты"]
                .iter()
                .any(|v| t.contains(v))
        })
    {
        return Ok(true);
    }
    for (list, member) in [
        ("ВычисляемыеПоля", "Выражение"),
        ("ПоляИтога", "Выражение"),
        ("Параметры", "Выражение"),
    ] {
        for i in items_of(ex, schema, list)? {
            texts.push(text(ex, &i, member)?);
        }
    }
    let want = format!("&{}", name.to_lowercase());
    Ok(texts.iter().any(|t| {
        let t = t.to_lowercase();
        t.match_indices(&want).any(|(i, m)| {
            t.get(i + m.len()..)
                .and_then(|rest| rest.chars().next())
                .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
        })
    }))
}

fn filled_period(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    if is(v, "StandardPeriod") {
        let b = get(ex, v, "ДатаНачала")?;
        let e = get(ex, v, "ДатаОкончания")?;
        return Ok(filled(&b) || filled(&e));
    }
    Ok(filled(v))
}

fn drop_optional_conditions(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
    query: &str,
) -> CallResult<String> {
    let parsed = parse(query)?;
    let operators: Vec<(bool, Vec<ast::DcsBlock>)> = parsed
        .batch
        .iter()
        .filter_map(|st| match st {
            query_builder::Stmt::Select(q) => Some(q),
            _ => None,
        })
        .flat_map(|q| {
            q.operators
                .iter()
                .map(|o| (!o.filter.is_empty(), o.dcs.clone()))
        })
        .collect();
    if operators.iter().all(|(_, b)| b.is_empty()) {
        return Ok(query.to_string());
    }
    let own = crate::param_expr::schema_params(ex, schema)?;
    let mut in_settings: Vec<(String, bool, bool)> = Vec::new();
    for p in elements(ex, settings, "ПараметрыДанных")? {
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let u = used(ex, &p)?;
        let v = get(ex, &p, "Значение")?;
        let param = own.iter().find(|p| fold(&p.name) == fold(&name));
        let f = !is(&v, "StandardPeriod") || filled_period(ex, &v)?;
        let u = u || param.is_some_and(|p| p.always);
        in_settings.push((name, u, f));
    }
    let setting = |n: &str| in_settings.iter().find(|(s, _, _)| fold(s) == fold(n));
    let not_used = |n: &str| setting(n).is_some_and(|(_, u, _)| !u);
    let mut expressions: Vec<(String, String)> = Vec::new();
    for p in items_of(ex, schema, "Параметры")? {
        expressions.push((text(ex, &p, "Имя")?, text(ex, &p, "Выражение")?));
    }
    let params_in = |t: &str| -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = t;
        while let Some(i) = rest.find('&') {
            let tail = rest.get(i + 1..).unwrap_or("");
            let n: String = tail
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            rest = tail.get(n.len()..).unwrap_or("");
            if !n.is_empty() {
                out.push(n);
            }
        }
        out
    };
    let in_template = |n: &str| -> Option<bool> {
        let expr = expressions
            .iter()
            .find(|(e, _)| fold(e) == fold(n))
            .map(|(_, x)| x.trim().to_string())
            .filter(|x| !x.is_empty());
        if let Some(expr) = expr {
            let inner = params_in(&expr);
            if !inner.is_empty()
                && inner
                    .iter()
                    .all(|x| not_used(x.split('.').next().unwrap_or(x)))
            {
                return match setting(n) {
                    Some((_, true, true)) => Some(true),
                    Some((_, true, false)) => None,
                    _ => Some(false),
                };
            }
            return None;
        }
        match setting(n) {
            Some((_, true, true)) => Some(true),
            Some((_, false, _)) => Some(false),
            _ => None,
        }
    };
    let mut out = query.to_string();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    for (has_where, blocks) in &operators {
        let mut has_where = *has_where;
        for b in blocks {
            let refuse = || no("необязательный блок запроса набора");
            let ast::DcsKind::Where(list) = &b.kind else {
                return Err(refuse());
            };
            if list.unresolved_tail.is_some() {
                return Err(refuse());
            }
            let (start, end) = (b.span.start as usize, b.span.end as usize);
            let mut kept: Vec<String> = Vec::new();
            for item in &list.items {
                if item.star.is_some() || item.nested.is_some() || !item.dcs.is_empty() {
                    return Err(refuse());
                }
                let sp = item.expr.span;
                let body = query
                    .get(sp.start as usize..sp.end as usize)
                    .ok_or_else(refuse)?;
                let names = params_in(body);
                if names.is_empty() {
                    return Err(refuse());
                }
                let fates: Vec<Option<bool>> = names.iter().map(|n| in_template(n)).collect();
                if fates.contains(&Some(true)) {
                    kept.push(body.trim().to_string());
                } else if fates.iter().all(|f| *f == Some(false)) {
                } else {
                    return Err(no(
                        "условие необязательного блока с используемым параметром",
                    ));
                }
            }
            let text = if kept.is_empty() {
                String::new()
            } else {
                let joined = kept
                    .iter()
                    .map(|c| format!("({c})"))
                    .collect::<Vec<_>>()
                    .join(" И ");
                let t = if has_where {
                    format!(" И {joined} ")
                } else {
                    format!(" ГДЕ {joined} ")
                };
                has_where = true;
                t
            };
            edits.push((start, end, text));
        }
    }
    edits.sort_by_key(|(s, _, _)| *s);
    for (start, end, text) in edits.into_iter().rev() {
        out.replace_range(start..end, &text);
    }
    parse(&out).map_err(|_| no("необязательное условие запроса набора не на месте ГДЕ"))?;
    Ok(out)
}

pub(crate) fn parse(query: &str) -> CallResult<query_builder::Schema> {
    query_builder::parse(query, ParseMode::Dcs)
        .map_err(|e| no(&format!("текст запроса набора: {e:?}")))
}

pub(crate) fn one_select(
    schema: &mut query_builder::Schema,
) -> CallResult<&mut query_builder::Operator> {
    let [query_builder::Stmt::Select(q)] = schema.batch.as_mut_slice() else {
        return Err(no("пакет запросов в наборе"));
    };
    if !q.order.is_empty() || q.totals.is_some() || q.into.is_some() || !q.dcs.is_empty() {
        return Err(no("запрос набора с порядком, итогами или блоками"));
    }
    let [op] = q.operators.as_mut_slice() else {
        return Err(no("объединение в запросе набора"));
    };
    Ok(op)
}

pub(crate) fn main_index(schema: &query_builder::Schema) -> CallResult<usize> {
    let i = schema
        .batch
        .iter()
        .rposition(|s| matches!(s, query_builder::Stmt::Select(q) if q.into.is_none()))
        .ok_or_else(|| no("пакет запросов без запроса выборки"))?;
    let Some(query_builder::Stmt::Select(q)) = schema.batch.get(i) else {
        return Err(no("пакет запросов без запроса выборки"));
    };
    if q.totals.is_some() {
        return Err(no("ИТОГИ в запросе набора"));
    }
    if !q.dcs.is_empty() {
        return Err(no("блок {…} всего запроса набора"));
    }
    Ok(i)
}

fn schema_format(ex: &mut Execution, field: &Value) -> CallResult<Option<String>> {
    let mut format = None;
    for p in elements(ex, field, "Оформление")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if fold(&name) == fold("Формат") || fold(&name) == fold("Format") {
            let v = get(ex, &p, "Значение")?;
            format = Some(ex.present(&v)?.to_string_lossy());
        }
    }
    Ok(format)
}

pub(crate) type FilterItem = (String, Value, Value, String);

pub(crate) fn filter_item(ex: &mut Execution, f: &Value) -> CallResult<FilterItem> {
    if !is(f, "DataCompositionFilterItem") {
        return Err(no("группа отбора настроек"));
    }
    let left = path_of(&get(ex, f, "ЛевоеЗначение")?, Kind::Field)
        .ok_or_else(|| no("отбор настроек не по полю"))?;
    let kind = get(ex, f, "ВидСравнения")?;
    condition_of(enum_name(&kind).unwrap_or_default(), "Т.Поле", "П")?;
    let right = get(ex, f, "ПравоеЗначение")?;
    if path_of(&right, Kind::Field).is_some() {
        return Err(no("отбор настроек с полем справа"));
    }
    let right = match is(&right, "StandardBeginningDate") {
        true => get(ex, &right, "Дата")?,
        false => right,
    };
    let own = text(ex, f, "Представление")?;
    Ok((left, kind, right, own))
}

pub(crate) fn before(c: bsl_prim::CompatMode, v: (u32, u32, u32)) -> bool {
    match c {
        bsl_prim::CompatMode::Version(a, b, c) => (u32::from(a), u32::from(b), u32::from(c)) < v,
        bsl_prim::CompatMode::DontUse => false,
    }
}

pub(crate) fn before_8_3_16(c: bsl_prim::CompatMode) -> bool {
    match c {
        bsl_prim::CompatMode::Version(a, b, c) => (a, b, c) < (8, 3, 16),
        bsl_prim::CompatMode::DontUse => false,
    }
}

fn set_order_columns(query: &str) -> CallResult<Vec<String>> {
    let schema = parse(query)?;
    let i = main_index(&schema)?;
    let Some(query_builder::Stmt::Select(q)) = schema.batch.get(i) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(q.order.len());
    for item in &q.order {
        let alias = match &item.expr.kind {
            ast::ExprKind::Path(p) if p.parts.len() == 1 => p.parts.first().and_then(|n| {
                q.names
                    .iter()
                    .flatten()
                    .find(|c| fold(c) == fold(&n.text))
                    .cloned()
            }),
            _ => None,
        };
        match alias {
            Some(a) => out.push(a),
            None => {
                return Err(no(
                    "выражение порядка запроса набора при режиме совместимости до 8.3.16",
                ));
            }
        }
    }
    Ok(out)
}

enum SetOrderItem {
    Column(usize),
    Expression,
}

fn set_order_item(item: &ast::OrderItem, columns: &[Option<String>]) -> SetOrderItem {
    match &item.expr.kind {
        ast::ExprKind::Path(p) if p.parts.len() == 1 => {
            let name = p.parts.first().map(|i| fold(&i.text)).unwrap_or_default();
            match columns
                .iter()
                .position(|c| c.as_deref().is_some_and(|c| fold(c) == name))
            {
                Some(i) => SetOrderItem::Column(i),
                None => SetOrderItem::Expression,
            }
        }
        ast::ExprKind::Lit(ast::Lit::Number(n)) => match n.digits.parse::<usize>() {
            Ok(k) if k >= 1 && k <= columns.len() => SetOrderItem::Column(k - 1),
            _ => SetOrderItem::Expression,
        },
        _ => SetOrderItem::Expression,
    }
}

fn set_order(
    order: &mut Vec<ast::OrderItem>,
    columns: &[Option<String>],
    kept: &[String],
    grouped: bool,
) -> CallResult<()> {
    let mut out = Vec::new();
    for mut item in std::mem::take(order) {
        match set_order_item(&item, columns) {
            SetOrderItem::Expression => {
                if grouped {
                    return Err(no("выражение порядка набора при ресурсах"));
                }
                out.push(item);
            }
            SetOrderItem::Column(i) => {
                let Some(alias) = columns.get(i).cloned().flatten() else {
                    return Err(no("порядок набора по колонке без имени"));
                };
                if !kept.iter().any(|k| fold(k) == fold(&alias)) {
                    continue;
                }
                if !matches!(&item.expr.kind, ast::ExprKind::Path(_)) {
                    let mut s = parse(&format!("ВЫБРАТЬ 1 КАК {alias} УПОРЯДОЧИТЬ ПО {alias}"))?;
                    let by = match s.batch.as_mut_slice() {
                        [query_builder::Stmt::Select(q)] => q.order.pop(),
                        _ => None,
                    };
                    item.expr = by
                        .ok_or_else(|| no("порядок набора по номеру колонки"))?
                        .expr;
                }
                out.push(item);
            }
        }
    }
    *order = out;
    Ok(())
}

fn over_balances(s: &query_builder::Source) -> bool {
    let own = match &s.table {
        query_builder::Table::Named { path, .. } => path.parts.last().is_some_and(|i| {
            let last = fold(&i.text);
            last == fold("Остатки") || last == fold("ОстаткиИОбороты")
        }),
        _ => false,
    };
    own || s.joins.iter().any(|j| over_balances(&j.right))
}

fn expr_text(query: &str, e: &ast::Expr) -> String {
    let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
    let raw = query
        .get(at(e.span.start)..at(e.span.end))
        .unwrap_or_default();
    fold(&raw.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn alias_named(name: &str) -> CallResult<ast::Alias> {
    item_of(&format!("1 КАК {name}"))?
        .alias
        .ok_or_else(|| no("имя поля"))
}

type ColumnExpression<'a> = dyn Fn(&str) -> Option<String> + 'a;

fn keep_order(
    order: &mut Vec<ast::OrderItem>,
    columns: &[Option<String>],
    query: &str,
    path: &str,
    source: Option<&ColumnExpression<'_>>,
) -> CallResult<()> {
    let refuse = || {
        no(&format!(
            "порядок запроса набора по полю {path}, место которого заняло вычисляемое"
        ))
    };
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
            .map(fold)
            .collect()
    };
    let bare = |text: &str| {
        let words = words(text);
        columns.iter().flatten().any(|n| words.contains(&fold(n)))
    };
    for mut o in std::mem::take(order) {
        match set_order_item(&o, columns) {
            SetOrderItem::Column(i) => {
                let own = columns.get(i).and_then(Option::as_ref);
                if own.is_some_and(|n| fold(n) == fold(path)) {
                    let Some(source) = source else {
                        continue;
                    };
                    let text = source(path).filter(|t| !bare(t)).ok_or_else(refuse)?;
                    let ast::ItemKind::Expr(e) = item_of(&text)?.kind else {
                        return Err(refuse());
                    };
                    o.expr = e;
                }
            }
            SetOrderItem::Expression => {
                if words(&expr_text(query, &o.expr)).contains(&fold(path)) {
                    return Err(refuse());
                }
            }
        }
        order.push(o);
    }
    Ok(())
}

fn item_of(text: &str) -> CallResult<ast::SelectItem> {
    let mut s = parse(&format!("ВЫБРАТЬ {text}"))?;
    let op = one_select(&mut s)?;
    op.fields.pop().ok_or_else(|| no("поле"))
}

fn condition_place(table: &str) -> Option<usize> {
    let t = fold(table);
    [
        ("Остатки", 1),
        ("Обороты", 3),
        ("ОстаткиИОбороты", 4),
        ("СрезПоследних", 1),
        ("СрезПервых", 1),
    ]
    .iter()
    .find(|(n, _)| fold(n) == t)
    .map(|(_, i)| *i)
}

fn dimension_not_selected(
    ex: &mut Execution,
    query: &str,
    names: Option<&[String]>,
    field: &str,
) -> CallResult<bool> {
    let head = field.split('.').next().unwrap_or(field);
    let mut schema = parse(query)?;
    let main = main_index(&schema)?;
    let Some(query_builder::Stmt::Select(q)) = schema.batch.get_mut(main) else {
        return Ok(false);
    };
    let count = q.operators.first().map_or(0, |o| o.fields.len());
    let selected = match names {
        Some(n) if n.len() == count => n.iter().any(|n| fold(n) == fold(head)),
        _ => q.names.iter().flatten().any(|n| fold(n) == fold(head)),
    };
    let [op] = q.operators.as_slice() else {
        return Ok(false);
    };
    let [source] = op.sources.as_slice() else {
        return Ok(false);
    };
    let query_builder::Table::Named { path, .. } = &source.table else {
        return Ok(false);
    };
    let parts: Vec<&str> = path.parts.iter().map(|p| p.text.as_ref()).collect();
    let [kind, register, table] = parts.as_slice() else {
        return Ok(false);
    };
    let kind = fold(kind);
    let collection = if kind == fold("РегистрНакопления") {
        "РегистрыНакопления"
    } else if kind == fold("РегистрСведений") {
        "РегистрыСведений"
    } else {
        return Ok(false);
    };
    if selected || !source.joins.is_empty() || condition_place(table).is_none() {
        return Ok(false);
    }
    let md = ex.global_property("Метаданные")?;
    let registers = ex.get_member(&md, collection)?;
    let find = |ex: &mut Execution, of: &Value, name: &str| {
        ex.call_method(of, "Найти", &mut [Arg::Val(Value::from(name))], true)
    };
    let register = find(ex, &registers, register)?;
    if matches!(register, Value::Undefined) {
        return Ok(false);
    }
    let dimensions = ex.get_member(&register, "Измерения")?;
    Ok(!matches!(find(ex, &dimensions, head)?, Value::Undefined))
}

fn condition_arg(text: &str) -> CallResult<ast::VtArg> {
    let mut s = parse(&format!(
        "ВЫБРАТЬ 1 ИЗ РегистрНакопления.Р.Остатки(, {text}) КАК Т"
    ))?;
    match one_select(&mut s)?.sources.pop().map(|s| s.table) {
        Some(query_builder::Table::Named {
            args: Some(mut a), ..
        }) => a.pop().flatten().ok_or_else(|| no("условие таблицы")),
        _ => Err(no("условие таблицы")),
    }
}

fn names_period_param(a: &ast::VtArg, i: usize) -> bool {
    let name = match i {
        0 => "НачалоПериода",
        1 => "КонецПериода",
        _ => return false,
    };
    a.dir.is_none()
        && a.dcs.is_empty()
        && matches!(&a.expr.kind, ast::ExprKind::Param(p) if fold(&p.name.text) == fold(name))
}

fn arg_of(name: &str) -> CallResult<ast::VtArg> {
    let mut s = parse(&format!(
        "ВЫБРАТЬ 1 ИЗ РегистрНакопления.Р.Обороты(&{name}) КАК Т"
    ))?;
    let op = one_select(&mut s)?;
    match op.sources.pop().map(|s| s.table) {
        Some(query_builder::Table::Named {
            args: Some(mut a), ..
        }) => a.pop().flatten().ok_or_else(|| no("аргумент")),
        _ => Err(no("аргумент")),
    }
}

fn generate(
    query: &str,
    names: Option<&[String]>,
    used: &[String],
    refs: &[String],
    args: &[(String, String)],
    probe: bool,
) -> CallResult<String> {
    let shape = SetShape {
        top: true,
        grouped: false,
    };
    generate_with(
        query,
        names,
        used,
        refs,
        args,
        &[],
        &[],
        &[],
        &[],
        probe,
        shape,
    )
}

fn known_order(
    ex: &mut Execution,
    schema: &Value,
    part: Option<&crate::parts::Item>,
    order: Vec<OrderItem>,
    fields: &[SetField],
    totals: &[Total],
) -> CallResult<Vec<OrderItem>> {
    if !order.iter().any(|o| matches!(o, OrderItem::Field(..))) {
        return Ok(order);
    }
    const SERVICE: [&str; 6] = [
        "СистемныеПоля",
        "SystemFields",
        "ПараметрыДанных",
        "DataParameters",
        "ПользовательскиеПоля",
        "UserFields",
    ];
    let mut known: Vec<String> = SERVICE.iter().map(|s| fold(s)).collect();
    known.extend(fields.iter().map(|f| fold(&f.path)));
    for c in items_of(ex, schema, "ВычисляемыеПоля")? {
        known.push(fold(&text(ex, &c, "ПутьКДанным")?));
    }
    known.extend(totals.iter().map(|t| fold(&t.path)));
    let mut unread = false;
    for set in items_of(ex, schema, "НаборыДанных")? {
        let (mut paths, mut names) = (Vec::new(), Vec::new());
        for f in items_of(ex, &set, "Поля")? {
            paths.push(fold(&text(ex, &f, "ПутьКДанным")?));
            names.push(fold(&text(ex, &f, "Поле")?));
        }
        let query = is(&set, "DataCompositionSchemaDataSetQuery")
            && matches!(
                get(ex, &set, "АвтоЗаполнениеДоступныхПолей")?,
                Value::Bool(true)
            );
        let columns = match query {
            true => {
                let query = text(ex, &set, "Запрос")?;
                column_names(ex, &query)
            }
            false => None,
        };
        match columns {
            Some(c) => known.extend(c.iter().map(|c| fold(c)).filter(|c| !names.contains(c))),
            None => unread = true,
        }
        known.extend(paths);
    }
    let mut left = Vec::new();
    for o in order {
        if let OrderItem::Field(p, _) = &o {
            let mut head = fold(p);
            let mut found = known.contains(&head);
            while !found && let Some((h, _)) = head.rsplit_once('.') {
                head = h.to_string();
                found = known.contains(&head);
            }
            if part.is_some_and(|i| i.foreign(p)) || (!found && !unread) {
                eprintln!(
                    "yellowcode: warning: a report: the order by {p} is left out: no data set knows the field"
                );
                continue;
            }
        }
        left.push(o);
    }
    Ok(left)
}

pub(crate) fn column_names(ex: &mut Execution, query: &str) -> Option<Vec<String>> {
    let q = ex.construct_by_name("Запрос", &mut []).ok()?;
    let shape = query::dcs_query_shape(ex, &q, query)?.ok()?;
    let names: Vec<String> = shape.columns.into_iter().map(|(n, _)| n).collect();
    (!names.is_empty()).then_some(names)
}

#[derive(Clone, Copy)]
struct SetShape {
    top: bool,
    grouped: bool,
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the generated text are independent inputs"
)]
fn generate_with(
    query: &str,
    names: Option<&[String]>,
    used: &[String],
    refs: &[String],
    args: &[(String, String)],
    conditions: &[(String, &'static str, String)],
    of_table: &[(String, &'static str, String)],
    or_conditions: &[(String, String)],
    calcs: &[&Calc],
    probe: bool,
    shape: SetShape,
) -> CallResult<String> {
    let mut schema = parse(query)?;
    let script = schema.script;
    let main = main_index(&schema)?;
    let Some(query_builder::Stmt::Select(q)) = schema.batch.get_mut(main) else {
        return Err(no("пакет запросов без запроса выборки"));
    };
    let count = q.operators.first().map_or(0, |o| o.fields.len());
    let columns: Vec<Option<String>> = match names {
        Some(n) if n.len() == count => n.iter().cloned().map(Some).collect(),
        _ => q.names.clone(),
    };
    let [op] = q.operators.as_mut_slice() else {
        return Err(no("объединение в запросе набора"));
    };
    let source_path = |op: &query_builder::Operator, field: &str| -> CallResult<String> {
        let (field, rest) = match columns
            .iter()
            .any(|n| n.as_ref().is_some_and(|a| fold(a) == fold(field)))
        {
            true => (field, None),
            false => match field.split_once('.') {
                Some((h, r)) => (h, Some(r)),
                None => (field, None),
            },
        };
        let item = op
            .fields
            .iter()
            .zip(&columns)
            .find(|(_, n)| n.as_ref().is_some_and(|a| fold(a) == fold(field)))
            .map(|(i, _)| i)
            .ok_or_else(|| no(&format!("поле отбора {field} не в запросе набора")))?;
        let ast::ItemKind::Expr(e) = &item.kind else {
            return Err(no("поле отбора не выражение"));
        };
        let ast::ExprKind::Path(p) = &e.kind else {
            if rest.is_some() || op.group.is_some() {
                return Err(no("поле отбора не путь"));
            }
            let at = |n: u32| usize::try_from(n).unwrap_or(usize::MAX);
            let text = query
                .get(at(e.span.start)..at(e.span.end))
                .ok_or_else(|| no("выражение поля отбора"))?
                .to_string();
            return Ok(match &e.kind {
                ast::ExprKind::Case { .. }
                | ast::ExprKind::Lit(_)
                | ast::ExprKind::Func { .. }
                | ast::ExprKind::DateTime { .. }
                | ast::ExprKind::Paren(_)
                | ast::ExprKind::Cast { .. } => text,
                ast::ExprKind::Chain { rest, .. }
                    if !rest
                        .iter()
                        .any(|o| matches!(o.op, ast::BinOp::And | ast::BinOp::Or)) =>
                {
                    text
                }
                _ => format!("({text})"),
            });
        };
        let mut parts: Vec<String> = p.parts.iter().map(|i| i.text.to_string()).collect();
        parts.extend(rest.map(str::to_string));
        Ok(parts.join("."))
    };
    let mut texts: Vec<String> = Vec::new();
    for (field, kind, param) in conditions {
        texts.push(condition_of(kind, &source_path(op, field)?, param)?.0);
    }
    if !or_conditions.is_empty() {
        let mut parts = Vec::new();
        for (field, param) in or_conditions {
            parts.push(format!("{} = &{param}", source_path(op, field)?));
        }
        texts.push(if parts.len() == 1 {
            parts.remove(0)
        } else {
            format!("({})", parts.join(" ИЛИ "))
        });
    }
    for t in texts {
        let mut s = parse(&format!("ВЫБРАТЬ 1 ГДЕ {t}"))?;
        let made = std::mem::take(&mut one_select(&mut s)?.filter);
        let c = crate::vc_compose::one_condition(made).ok_or_else(|| no("условие отбора"))?;
        op.filter.push(c);
    }
    if op.distinct
        || (op.top.is_some() && !shape.top)
        || !op.having.is_empty()
        || !op.dcs.is_empty()
    {
        return Err(no("запрос набора с ПЕРВЫЕ, РАЗЛИЧНЫЕ, ИМЕЮЩИЕ или блоками"));
    }
    let grouping: Option<Vec<(String, ast::Expr)>> = match op.group.take() {
        None => None,
        Some(ast::GroupKind::Exprs(list)) => Some(
            list.into_iter()
                .map(|e| (expr_text(query, &e), e))
                .collect(),
        ),
        Some(ast::GroupKind::Sets(_)) => {
            return Err(no("запрос набора с ГРУППИРУЮЩИМ НАБОРАМ"));
        }
    };
    let field_texts: Vec<Option<String>> = op
        .fields
        .iter()
        .map(|i| match &i.kind {
            ast::ItemKind::Expr(e) => Some(expr_text(query, e)),
            _ => None,
        })
        .collect();
    let sources: Vec<(String, String)> = op
        .fields
        .iter()
        .zip(&columns)
        .filter_map(|(i, n)| match (&i.kind, n) {
            (ast::ItemKind::Expr(e), Some(n)) => {
                let at = |x: u32| usize::try_from(x).unwrap_or(usize::MAX);
                query
                    .get(at(e.span.start)..at(e.span.end))
                    .map(|t| (n.clone(), t.to_string()))
            }
            _ => None,
        })
        .collect();
    let mut kept = Vec::new();
    for (mut item, name) in std::mem::take(&mut op.fields).into_iter().zip(&columns) {
        let Some(alias) = name.clone() else {
            return Err(no("поле запроса без имени"));
        };
        if used.iter().any(|u| fold(u) == fold(&alias)) {
            if item.alias.is_none() {
                item.alias = Some(alias_named(&alias)?);
            }
            kept.push((alias, item));
        }
    }
    for u in used {
        if !kept.iter().any(|(a, _)| fold(a) == fold(u)) {
            return Err(no(&format!("поле {u} не в запросе набора")));
        }
    }
    if let Some(list) = grouping {
        let kept_texts: Vec<String> = kept
            .iter()
            .filter_map(|(_, i)| match &i.kind {
                ast::ItemKind::Expr(e) => Some(expr_text(query, e)),
                _ => None,
            })
            .collect();
        let mut out = Vec::new();
        let mut kept_field = false;
        for (t, e) in list {
            if kept_texts.contains(&t) {
                kept_field = true;
                out.push(e);
            } else if !field_texts.iter().flatten().any(|f| *f == t) {
                out.push(e);
            }
        }
        if !kept_field {
            return Err(no("СГРУППИРОВАТЬ ПО запроса набора без используемых полей"));
        }
        op.group = Some(ast::GroupKind::Exprs(out));
    }
    let mut fields: Vec<ast::SelectItem> = Vec::new();
    let mut presentations = Vec::new();
    for (alias, item) in kept {
        if !probe && refs.iter().any(|r| fold(r) == fold(&alias)) {
            let ast::ItemKind::Expr(e) = &item.kind else {
                return Err(no("поле-ссылка не выражение"));
            };
            let ast::ExprKind::Path(p) = &e.kind else {
                return Err(no("поле-ссылка не путь"));
            };
            let path: Vec<String> = p.parts.iter().map(|i| i.text.to_string()).collect();
            presentations.push(item_of(&format!(
                "ПРЕДСТАВЛЕНИЕССЫЛКИ({}) КАК {alias}Представление",
                path.join(".")
            ))?);
        }
        fields.push(item);
    }
    fields.extend(presentations);
    for c in calcs {
        let source = |n: &str| {
            sources
                .iter()
                .find(|(a, _)| fold(a) == fold(n))
                .map(|(_, t)| t.clone())
        };
        let text = crate::calc::query_text(&c.expr, &source)
            .map_err(|w| no(&format!("вычисляемое поле {}: {w}", c.path)))?;
        let item = item_of(&format!("{text} КАК {}", c.path))?;
        let same = |i: &ast::SelectItem| {
            let alias = i.alias.as_ref();
            alias.is_some_and(|a| fold(&a.name.text) == fold(&c.path))
        };
        match fields.iter_mut().find(|i| same(i)) {
            Some(_) if refs.iter().any(|r| fold(r) == fold(&c.path)) => {
                return Err(no(&format!("вычисляемое поле {} вместо ссылки", c.path)));
            }
            Some(i) => {
                *i = item;
                keep_order(&mut q.order, &columns, query, &c.path, Some(&source))?;
            }
            None => {
                fields.push(item);
                if columns.iter().flatten().any(|n| fold(n) == fold(&c.path)) {
                    keep_order(&mut q.order, &columns, query, &c.path, None)?;
                }
            }
        }
    }
    op.fields = fields;
    let not_table =
        |s: &query_builder::Source| !matches!(s.table, query_builder::Table::Named { .. });
    if args.is_empty()
        && of_table.is_empty()
        && (op.sources.len() != 1
            || op
                .sources
                .iter()
                .any(|s| !s.joins.is_empty() || not_table(s)))
    {
        if probe {
            if op.sources.iter().any(over_balances) {
                let mut s = parse("ВЫБРАТЬ 1 ГДЕ ЛОЖЬ")?;
                let none = one_select(&mut s)?
                    .filter
                    .pop()
                    .ok_or_else(|| no("условие"))?;
                op.filter.push(none);
            } else {
                op.top = Some("1".to_string());
            }
        }
        return finish(schema, main, &columns, shape);
    }
    let [source] = op.sources.as_mut_slice() else {
        return Err(no("не один источник в запросе набора"));
    };
    if !source.joins.is_empty() {
        return Err(no("соединения в запросе набора"));
    }
    let balance;
    if let query_builder::Table::Named { path, args: vt } = &mut source.table {
        let last = path.parts.last().map(|i| fold(&i.text)).unwrap_or_default();
        balance = last == fold("Остатки") || last == fold("ОстаткиИОбороты");
        let register = path
            .parts
            .first()
            .map(|i| fold(&i.text))
            .unwrap_or_default();
        let turnovers = (last == fold("Обороты") || last == fold("ОстаткиИОбороты"))
            && register == fold("РегистрНакопления");
        if turnovers && vt.is_none() && !args.is_empty() {
            let n = if last == fold("Обороты") { 4 } else { 5 };
            *vt = Some(std::iter::repeat_with(|| None).take(n).collect());
        }
        match vt {
            Some(list) if turnovers => {
                for (i, name) in args {
                    let i: usize = i.parse().unwrap_or(usize::MAX);
                    match list.get_mut(i) {
                        Some(slot @ None) => *slot = Some(arg_of(name)?),
                        Some(Some(a)) if names_period_param(a, i) => {}
                        Some(Some(_)) => return Err(no("параметр периода уже задан в запросе")),
                        None => return Err(no("аргумент виртуальной таблицы")),
                    }
                }
            }
            Some(_) if !args.is_empty() => return Err(no("параметры другой виртуальной таблицы")),
            None if !args.is_empty() => {
                return Err(no("параметры периода без виртуальной таблицы"));
            }
            _ => {}
        }
        if !of_table.is_empty() {
            let table = path.parts.last().map(|i| i.text.to_string());
            let at = table.and_then(|t| condition_place(&t));
            let at = at.ok_or_else(|| no("отбор по измерению этой таблицы"))?;
            let list = vt.get_or_insert_with(Vec::new);
            while list.len() <= at {
                list.push(None);
            }
            let slot = list
                .get_mut(at)
                .ok_or_else(|| no("условие виртуальной таблицы"))?;
            if slot.is_some() {
                return Err(no("отбор по измерению таблицы со своим условием"));
            }
            let mut texts = Vec::with_capacity(of_table.len());
            for (field, kind, param) in of_table {
                texts.push(condition_of(kind, &format!("({field})"), param)?.0);
            }
            *slot = Some(condition_arg(&texts.join(" И "))?);
        }
    } else {
        return Err(no("источник запроса набора не таблица"));
    }
    if probe {
        if balance {
            let mut s = parse("ВЫБРАТЬ 1 ГДЕ ЛОЖЬ")?;
            let none = one_select(&mut s)?
                .filter
                .pop()
                .ok_or_else(|| no("условие"))?;
            op.filter.push(none);
        } else {
            op.top = Some("1".to_string());
        }
    }
    let _ = script;
    finish(schema, main, &columns, shape)
}

fn finish(
    mut schema: query_builder::Schema,
    main: usize,
    columns: &[Option<String>],
    shape: SetShape,
) -> CallResult<String> {
    if let Some(query_builder::Stmt::Select(q)) = schema.batch.get_mut(main) {
        q.names = q
            .operators
            .first()
            .map(|o| {
                o.fields
                    .iter()
                    .map(|i| i.alias.as_ref().map(|a| a.name.text.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let kept: Vec<String> = q.names.iter().flatten().cloned().collect();
        set_order(&mut q.order, columns, &kept, shape.grouped)?;
    }
    let batch = query_builder::to_ast(&schema, query_builder::Conventions::OneC);
    Ok(query_builder::pretty(&batch, ScriptVariant::Russian))
}

fn reference_columns(
    ex: &mut Execution,
    query: &str,
    used: &[String],
    groups: &[String],
    args: &[(String, String)],
    params: &[(String, Value)],
) -> CallResult<Vec<String>> {
    let names = column_names(ex, query);
    let text = generate(query, names.as_deref(), used, &[], args, true)?;
    let q = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])?;
    for (name, v) in params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v.clone())],
            false,
        )?;
    }
    let result = crate::run_query(ex, &q)?;
    let columns = get(ex, &result, "Колонки")?;
    let mut out = Vec::new();
    for g in groups {
        let col = ex.call_method(
            &columns,
            "Найти",
            &mut [Arg::Val(Value::from(g.as_str()))],
            true,
        )?;
        if matches!(col, Value::Undefined) {
            return Err(no(&format!("колонка {g}")));
        }
        let td = get(ex, &col, "ТипЗначения")?;
        let types = bsl_stdlib::type_description_of(&td)
            .map(|t| t.types().to_vec())
            .unwrap_or_default();
        let is_ref = types.iter().any(|t| {
            ex.runtime().types().app_type(*t).is_some_and(|i| {
                i.name_ru
                    .split_once('.')
                    .is_some_and(|(k, _)| k.ends_with("Ссылка"))
            })
        });
        if is_ref {
            out.push(g.clone());
        }
    }
    Ok(out)
}

pub(crate) struct Template {
    ty: TypeIdx,
    pub(crate) plan: Plan,
}

pub(crate) fn template_of(v: &Value) -> Option<&Template> {
    v.as_object()?.as_any().downcast_ref::<Template>()
}

impl HostObject for Template {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        match en {
            _ if self.plan.records.is_some() => Err(refuse(TEMPLATE, en)),
            _ if !self.plan.parts.is_empty() => Err(refuse(TEMPLATE, en)),
            "DataSets" if (self.plan.vc && self.plan.set_name.is_none()) || self.plan.no_sets => {
                let ty = catalog_type(DATA_SETS).ok_or_else(|| refuse(TEMPLATE, en))?;
                Ok(list(ty, DATA_SETS, Vec::new()))
            }
            "DataSets" => {
                let ty = catalog_type(DATA_SETS).ok_or_else(|| refuse(TEMPLATE, en))?;
                let set = catalog_type(DATA_SET).ok_or_else(|| refuse(TEMPLATE, en))?;
                Ok(list(
                    ty,
                    DATA_SETS,
                    vec![Value::Object(Rc::new(Record {
                        ty: set,
                        id: DATA_SET,
                        props: match &self.plan.set_name {
                            Some(n) => vec![
                                ("Name", Value::from(n.as_str())),
                                ("Query", Value::from(self.plan.query.as_str())),
                            ],
                            None => vec![("Query", Value::from(self.plan.query.as_str()))],
                        },
                    }))],
                ))
            }
            "ParameterValues" => {
                let ty = catalog_type(PARAMS).ok_or_else(|| refuse(TEMPLATE, en))?;
                let p = catalog_type(PARAM).ok_or_else(|| refuse(TEMPLATE, en))?;
                let items = self
                    .plan
                    .params
                    .iter()
                    .map(|(n, v)| {
                        Value::Object(Rc::new(Record {
                            ty: p,
                            id: PARAM,
                            props: vec![("Name", Value::from(n.as_str())), ("Value", v.clone())],
                        }))
                    })
                    .collect();
                Ok(list(ty, PARAMS, items))
            }
            _ => Err(refuse(TEMPLATE, en)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(TEMPLATE, member(self.ty, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(TEMPLATE, member(self.ty, m, true)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(type_name(TEMPLATE))))
    }
}

fn list(ty: TypeIdx, id: &'static str, items: Vec<Value>) -> Value {
    Value::Object(Rc::new(List { ty, id, items }))
}

const NAMED_BASE: u32 = 0x4000_0000;

struct List {
    ty: TypeIdx,
    id: &'static str,
    items: Vec<Value>,
}

impl List {
    fn at(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = bsl_stdlib::bind::arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?;
        usize::try_from(i)
            .ok()
            .and_then(|i| self.items.get(i).cloned())
            .ok_or_else(|| HostError::key(bsl_stdlib::bind::msg::RANGE).into())
    }
    fn named(&self, name: &str) -> Option<usize> {
        let want = fold(name);
        self.items.iter().position(|v| {
            v.as_object()
                .and_then(|o| o.as_any().downcast_ref::<Record>())
                .and_then(|r| r.props.iter().find(|(n, _)| *n == "Name"))
                .is_some_and(
                    |(_, v)| matches!(v, Value::String(s) if fold(&s.to_string_lossy()) == want),
                )
        })
    }
}

impl HostObject for List {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        u32::try_from(self.named(name)?)
            .ok()
            .and_then(|i| NAMED_BASE.checked_add(i))
            .map(MemberId)
    }
    fn member_kind(&self, m: MemberId) -> Option<bsl_vm::MemberKind> {
        (m.0 >= NAMED_BASE).then_some(bsl_vm::MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(v) =
            m.0.checked_sub(NAMED_BASE)
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| self.items.get(i))
        {
            return Ok(v.clone());
        }
        Err(refuse(self.id, member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(self.id, member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "Count" => Ok(Value::from(
                i64::try_from(self.items.len()).unwrap_or(i64::MAX),
            )),
            "Get" => {
                let key = bsl_stdlib::bind::arg_value(ex, args.first())?;
                self.at(ex, &key)
            }
            "Find" => {
                let key = bsl_stdlib::bind::arg_value(ex, args.first())?;
                let Value::String(s) = &key else {
                    return Err(refuse(self.id, "Найти: не строка"));
                };
                Ok(self
                    .named(&s.to_string_lossy())
                    .and_then(|i| self.items.get(i).cloned())
                    .unwrap_or(Value::Undefined))
            }
            _ => Err(refuse(self.id, en)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        if let Value::String(s) = key {
            return self
                .named(&s.to_string_lossy())
                .and_then(|i| self.items.get(i).cloned())
                .ok_or_else(|| refuse(self.id, "элемент по неизвестному имени"));
        }
        self.at(ex, key)
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.items
            .get(i)
            .cloned()
            .ok_or_else(|| HostError::key(bsl_stdlib::bind::msg::RANGE).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(type_name(self.id))))
    }
}

struct Record {
    ty: TypeIdx,
    id: &'static str,
    props: Vec<(&'static str, Value)>,
}

impl HostObject for Record {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        self.props
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, v)| v.clone())
            .ok_or_else(|| refuse(self.id, en))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(self.id, member(self.ty, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(self.id, member(self.ty, m, true)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(type_name(self.id))))
    }
}
