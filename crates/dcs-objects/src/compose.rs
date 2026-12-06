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
}

#[derive(Clone, Debug)]
pub(crate) struct ChartPlan {
    pub group: String,
    pub presentation: Option<String>,
    pub day_addition: bool,
    pub format: Option<String>,
    pub order: Vec<(String, bool)>,
    pub chart_type: Value,
    pub resources: Vec<usize>,
}

#[derive(Debug)]
pub(crate) struct Plan {
    pub query: String,
    pub params: Vec<(String, Value)>,
    pub resources: Vec<Resource>,
    pub charts: Vec<ChartPlan>,
    pub data_params: Vec<(String, Value)>,
    pub vc: bool,
    pub records: Option<crate::records::RecordsPlan>,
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
            let plan = vc_plan(ex, &schema, &settings)?;
            let ty = catalog_type(TEMPLATE).ok_or_else(|| refuse(TEMPLATE, "Новый"))?;
            return Ok(Value::Object(Rc::new(Template { ty, plan })));
        }
        let plan = plan(ex, &schema, &settings)?;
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

struct SetField {
    path: String,
    column: String,
    title: String,
}

fn plan(ex: &mut Execution, schema: &Value, settings: &Value) -> CallResult<Plan> {
    let sets = items_of(ex, schema, "НаборыДанных")?;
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
        });
    }
    let [set] = sets.as_slice() else {
        return Err(no("не один набор данных"));
    };
    if !is(set, "DataCompositionSchemaDataSetQuery") {
        return Err(no("набор данных не запрос"));
    }
    let query = text(ex, set, "Запрос")?;
    let mut fields = Vec::new();
    for f in items_of(ex, set, "Поля")? {
        fields.push(SetField {
            path: text(ex, &f, "ПутьКДанным")?,
            column: text(ex, &f, "Поле")?,
            title: text(ex, &f, "Заголовок")?,
        });
    }
    if !items_of(ex, schema, "ВычисляемыеПоля")?.is_empty() {
        return Err(no("вычисляемые поля"));
    }
    let mut totals: Vec<(String, String)> = Vec::new();
    for t in items_of(ex, schema, "ПоляИтога")? {
        let path = text(ex, &t, "ПутьКДанным")?;
        let expr = text(ex, &t, "Выражение")?;
        let inner = expr
            .trim()
            .split_once('(')
            .filter(|(f, _)| fold(f.trim()) == fold("Сумма"))
            .and_then(|(_, r)| r.trim().strip_suffix(')'))
            .map(|s| s.trim().to_string())
            .ok_or_else(|| no(&format!("ресурс {expr}")))?;
        totals.push((path, inner));
    }
    skipped(settings)?;
    if !elements(ex, settings, "Отбор")?.is_empty() {
        return Err(no("отбор настроек"));
    }
    let top_selection = selected(ex, settings)?;
    let mut resources: Vec<Resource> = Vec::new();
    let top_order = order_items_of(ex, settings, "Порядок")?;
    let top_type = output_type(ex, settings)?;
    let mut charts: Vec<ChartPlan> = Vec::new();
    for item in items_of(ex, settings, "Структура")? {
        if !used(ex, &item)? {
            continue;
        }
        if !is(&item, "DataCompositionChart") {
            return Err(no("элемент структуры не диаграмма"));
        }
        if !items_of(ex, &item, "Серии")?.is_empty() {
            return Err(no("серии диаграммы"));
        }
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
        let format = point_format(ex, point)?;
        let chart_type = match output_type(ex, &item)? {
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
            order,
            chart_type,
            resources: res,
        });
    }
    let (args, mut params, data_params) = parameters(ex, schema, settings)?;
    let used_columns: Vec<String> = charts
        .iter()
        .map(|c| c.group.clone())
        .chain(resources.iter().map(|r| r.path.clone()))
        .collect();
    let refs = reference_columns(ex, &query, &used_columns, &charts, &args, &params)?;
    for c in &mut charts {
        if refs.iter().any(|r| fold(r) == fold(&c.group)) {
            c.presentation = Some(format!("{}Представление", c.group));
        }
    }
    let query = generate(&query, &used_columns, &refs, &args, false)?;
    params.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(Plan {
        query,
        params,
        resources,
        charts,
        data_params,
        vc: false,
        records: None,
    })
}

fn type_named(name: &str) -> Option<TypeId> {
    catalog_type(name).map(TypeId::of_catalog)
}

fn selects(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    if !elements(ex, v, "Выбор")?.is_empty() {
        return Ok(true);
    }
    for item in items_of(ex, v, "Структура")? {
        if !is(&item, "DataCompositionGroup") {
            return Err(no(
                "генератор коллекции значений: элемент структуры не группировка",
            ));
        }
        if selects(ex, &item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn vc_plan(ex: &mut Execution, schema: &Value, settings: &Value) -> CallResult<Plan> {
    skipped(settings)?;
    if selects(ex, settings)? {
        return Err(no("генератор коллекции значений: выбранные поля"));
    }
    let mut data: Vec<(String, Value)> = Vec::new();
    for item in elements(ex, settings, "ПараметрыДанных")? {
        if used(ex, &item)? {
            let p = get(ex, &item, "Параметр")?;
            let name = path_of(&p, Kind::Parameter).unwrap_or_default();
            data.push((name, get(ex, &item, "Значение")?));
        }
    }
    let mut params: Vec<(String, Value)> = Vec::new();
    for p in items_of(ex, schema, "Параметры")? {
        let name = text(ex, &p, "Имя")?;
        let v = match data.iter().position(|(n, _)| fold(n) == fold(&name)) {
            Some(i) => data.remove(i).1,
            None => get(ex, &p, "Значение")?,
        };
        params.push((name, v));
    }
    params.extend(data);
    let mut n = 0usize;
    for item in elements(ex, settings, "Отбор")? {
        if !is(&item, "DataCompositionFilterItem") {
            return Err(no("генератор коллекции значений: группа отбора"));
        }
        if !used(ex, &item)? {
            continue;
        }
        n += 1;
        let name = if n == 1 {
            "П".to_string()
        } else {
            format!("П{n}")
        };
        params.push((name, get(ex, &item, "ПравоеЗначение")?));
    }
    Ok(Plan {
        query: String::new(),
        params,
        resources: Vec::new(),
        charts: Vec::new(),
        data_params: Vec::new(),
        vc: true,
        records: None,
    })
}

fn resource_of(
    resources: &mut Vec<Resource>,
    totals: &[(String, String)],
    fields: &[SetField],
    path: &str,
) -> CallResult<usize> {
    if let Some(i) = resources.iter().position(|r| fold(&r.path) == fold(path)) {
        return Ok(i);
    }
    let (_, col) = totals
        .iter()
        .find(|(p, _)| fold(p) == fold(path))
        .ok_or_else(|| no(&format!("выбрано поле {path}, не ресурс")))?;
    let f = fields
        .iter()
        .find(|f| fold(&f.path) == fold(col))
        .ok_or_else(|| no(&format!("ресурс по полю {col} вне набора")))?;
    if fold(&f.column) != fold(&f.path) || fold(col) != fold(path) {
        return Err(no(&format!("ресурс {path} по другому полю")));
    }
    resources.push(Resource {
        path: f.path.clone(),
        title: if f.title.is_empty() {
            f.path.clone()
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

#[derive(PartialEq)]
enum Selection {
    Empty,
    Auto,
    Fields,
}

fn selected_kind(ex: &mut Execution, owner: &Value) -> CallResult<Selection> {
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

fn selected(ex: &mut Execution, owner: &Value) -> CallResult<Vec<String>> {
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

fn output_type(ex: &mut Execution, owner: &Value) -> CallResult<Option<Value>> {
    let mut found = None;
    for p in elements(ex, owner, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if name != "ТипДиаграммы" {
            return Err(no(&format!("параметр вывода {name}")));
        }
        found = Some(get(ex, &p, "Значение")?);
    }
    Ok(found)
}

fn point_format(ex: &mut Execution, point: &Value) -> CallResult<Option<String>> {
    let mut format = None;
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
                continue;
            }
            if name != "Формат" {
                return Err(no(&format!("оформление {name}")));
            }
            format = Some(shown);
        }
    }
    Ok(format)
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
    for p in elements(ex, settings, "ПараметрыДанных")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        given.push((name, get(ex, &p, "Значение")?));
    }
    let mut values: Vec<(String, Value)> = Vec::new();
    let mut by_name: Vec<(String, Value)> = Vec::new();
    let mut titles: Vec<(String, String)> = Vec::new();
    for p in items_of(ex, schema, "Параметры")? {
        let name = text(ex, &p, "Имя")?;
        let title = text(ex, &p, "Заголовок")?;
        titles.push((
            name.clone(),
            if title.is_empty() {
                name.clone()
            } else {
                title
            },
        ));
        let expr = text(ex, &p, "Выражение")?;
        let expr = expr.trim();
        if expr.is_empty() {
            if let Some((_, v)) = given.iter().find(|(n, _)| fold(n) == fold(&name)) {
                let v = v.clone();
                if filled_period(ex, &v)? {
                    values.push((name.clone(), v.clone()));
                    by_name.push((name, v));
                }
            }
            continue;
        }
        let source = expr
            .strip_prefix('&')
            .ok_or_else(|| no(&format!("выражение параметра {expr}")))?;
        let (src, part) = match source.split_once('.') {
            Some((s, p)) => (s, Some(p)),
            None => (source, None),
        };
        let base = given
            .iter()
            .find(|(n, _)| fold(n) == fold(src))
            .map(|(_, v)| v.clone());
        let v = match (base, part) {
            (None, _) => Value::Date(BslDate::EMPTY),
            (Some(v), None) => v,
            (Some(v), Some(m))
                if fold(m) == fold("ДатаНачала") || fold(m) == fold("ДатаОкончания") =>
            {
                get(ex, &v, m)?
            }
            (Some(_), Some(m)) => return Err(no(&format!("выражение параметра {expr} ({m})"))),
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
        data_params.push((title, v.clone()));
    }
    Ok((args, values, data_params))
}

fn filled_period(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    if is(v, "StandardPeriod") {
        let b = get(ex, v, "ДатаНачала")?;
        let e = get(ex, v, "ДатаОкончания")?;
        return Ok(filled(&b) || filled(&e));
    }
    Ok(filled(v))
}

fn parse(query: &str) -> CallResult<query_builder::Schema> {
    query_builder::parse(query, ParseMode::Dcs)
        .map_err(|e| no(&format!("текст запроса набора: {e:?}")))
}

fn one_select(schema: &mut query_builder::Schema) -> CallResult<&mut query_builder::Operator> {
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

fn alias_of(item: &ast::SelectItem) -> Option<String> {
    if let Some(a) = &item.alias {
        return Some(a.name.text.to_string());
    }
    match &item.kind {
        ast::ItemKind::Expr(e) => match &e.kind {
            ast::ExprKind::Path(p) => p.parts.last().map(|i| i.text.to_string()),
            _ => None,
        },
        _ => None,
    }
}

fn item_of(text: &str) -> CallResult<ast::SelectItem> {
    let mut s = parse(&format!("ВЫБРАТЬ {text}"))?;
    let op = one_select(&mut s)?;
    op.fields.pop().ok_or_else(|| no("поле"))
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
    used: &[String],
    refs: &[String],
    args: &[(String, String)],
    probe: bool,
) -> CallResult<String> {
    let mut schema = parse(query)?;
    let script = schema.script;
    let op = one_select(&mut schema)?;
    if op.distinct
        || op.top.is_some()
        || op.group.is_some()
        || !op.having.is_empty()
        || !op.dcs.is_empty()
    {
        return Err(no("запрос набора с группировкой, ПЕРВЫЕ или блоками"));
    }
    let mut kept = Vec::new();
    for item in std::mem::take(&mut op.fields) {
        let Some(alias) = alias_of(&item) else {
            return Err(no("поле запроса без имени"));
        };
        if used.iter().any(|u| fold(u) == fold(&alias)) {
            kept.push((alias, item));
        }
    }
    for u in used {
        if !kept.iter().any(|(a, _)| fold(a) == fold(u)) {
            return Err(no(&format!("поле {u} не в запросе набора")));
        }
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
    op.fields = fields;
    let [source] = op.sources.as_mut_slice() else {
        return Err(no("не один источник в запросе набора"));
    };
    if !source.joins.is_empty() {
        return Err(no("соединения в запросе набора"));
    }
    if let query_builder::Table::Named { path, args: vt } = &mut source.table {
        let last = path.parts.last().map(|i| fold(&i.text)).unwrap_or_default();
        let register = path
            .parts
            .first()
            .map(|i| fold(&i.text))
            .unwrap_or_default();
        let turnovers = last == fold("Обороты") && register == fold("РегистрНакопления");
        match vt {
            Some(list) if turnovers => {
                for (i, name) in args {
                    let i: usize = i.parse().unwrap_or(usize::MAX);
                    match list.get_mut(i) {
                        Some(slot @ None) => *slot = Some(arg_of(name)?),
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
    } else {
        return Err(no("источник запроса набора не таблица"));
    }
    if probe {
        op.top = Some("1".to_string());
    }
    let batch = query_builder::to_ast(&schema, query_builder::Conventions::OneC);
    let _ = script;
    Ok(query_builder::pretty(&batch, ScriptVariant::Russian))
}

fn reference_columns(
    ex: &mut Execution,
    query: &str,
    used: &[String],
    charts: &[ChartPlan],
    args: &[(String, String)],
    params: &[(String, Value)],
) -> CallResult<Vec<String>> {
    let text = generate(query, used, &[], args, true)?;
    let q = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])?;
    for (name, v) in params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v.clone())],
            false,
        )?;
    }
    let result = ex.call_method(&q, "Выполнить", &mut [], true)?;
    let columns = get(ex, &result, "Колонки")?;
    let mut out = Vec::new();
    for c in charts {
        let col = ex.call_method(
            &columns,
            "Найти",
            &mut [Arg::Val(Value::from(c.group.as_str()))],
            true,
        )?;
        if matches!(col, Value::Undefined) {
            return Err(no(&format!("колонка {}", c.group)));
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
            out.push(c.group.clone());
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
            "DataSets" if self.plan.vc => {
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
                        props: vec![("Query", Value::from(self.plan.query.as_str()))],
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
}

impl HostObject for List {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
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
            _ => Err(refuse(self.id, en)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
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
