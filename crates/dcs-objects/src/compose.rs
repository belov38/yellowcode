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
    pub records: Option<crate::records::RecordsPlan>,
    pub table: Option<crate::table::TablePlan>,
    pub detail: Option<crate::detail::DetailPlan>,
    pub pivot: Option<crate::pivot::PivotPlan>,
    pub grid: Option<crate::grid::GridPlan>,
    pub hier: Option<crate::hier::HierPlan>,
    pub group: Option<crate::group::GroupPlan>,
    pub filters: Vec<FilterPlan>,
}

#[derive(Clone, Debug)]
pub(crate) struct FilterPlan {
    pub path: String,
    pub title: String,
    pub param: String,
    pub value: Value,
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
        required(ex, &schema, &settings)?;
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

fn required(ex: &mut Execution, schema: &Value, settings: &Value) -> CallResult<()> {
    let params = items_of(ex, schema, "Параметры")?;
    if params.is_empty() {
        return Ok(());
    }
    let mut given: Vec<(String, Value)> = Vec::new();
    for p in elements(ex, settings, "ПараметрыДанных")? {
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        given.push((name, get(ex, &p, "Значение")?));
    }
    for p in params {
        if !matches!(
            get(ex, &p, "ЗапрещатьНезаполненныеЗначения")?,
            Value::Bool(true)
        ) || enum_name(&get(ex, &p, "Использование")?) != Some("Always")
        {
            continue;
        }
        let name = text(ex, &p, "Имя")?;
        let Some((_, value)) = given.iter().find(|(n, _)| fold(n) == fold(&name)) else {
            return Err(no(&format!(
                "параметр {name} с запретом незаполненных вне настроек"
            )));
        };
        let filled = ex
            .call_global("ЗначениеЗаполнено", &mut [Arg::Val(value.clone())])
            .map_err(CallError::Exc)?;
        if matches!(filled, Value::Bool(true)) {
            continue;
        }
        let title = text(ex, &p, "Заголовок")?;
        if title.is_empty() {
            return Err(no(&format!(
                "параметр {name} с запретом незаполненных без заголовка"
            )));
        }
        let cause = HostError::text(
            &format!("Не установлено значение параметра \"{title}\""),
            &format!("Parameter value not specified \"{title}\""),
        );
        return Err(
            HostError::text("Ошибка компоновки макета", "Error in template composition")
                .caused_by(bsl_vm::Cause::Host(Box::new(cause)))
                .into(),
        );
    }
    Ok(())
}

pub(crate) struct SetField {
    pub(crate) path: String,
    pub(crate) column: String,
    pub(crate) title: String,
    pub(crate) role: String,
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
            table: None,
            detail: None,
            pivot: None,
            grid: None,
            hier: None,
            group: None,
            filters: Vec::new(),
        });
    }
    let [set] = sets.as_slice() else {
        return Err(no("не один набор данных"));
    };
    if !is(set, "DataCompositionSchemaDataSetQuery") {
        return Err(no("набор данных не запрос"));
    }
    let query = text(ex, set, "Запрос")?;
    let query = drop_optional_conditions(ex, schema, settings, &query)?;
    let mut fields = Vec::new();
    for f in items_of(ex, set, "Поля")? {
        fields.push(SetField {
            path: text(ex, &f, "ПутьКДанным")?,
            column: text(ex, &f, "Поле")?,
            title: text(ex, &f, "Заголовок")?,
            role: match f
                .as_object()
                .and_then(crate::node::rc_of_obj)
                .and_then(|n| n.prop_value(crate::xml::ROLE))
            {
                Some(Value::String(s)) => s.to_string_lossy(),
                _ => String::new(),
            },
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
    let mut filter_items: Vec<(String, Value)> = Vec::new();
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
        let left = path_of(&get(ex, &f, "ЛевоеЗначение")?, Kind::Field)
            .ok_or_else(|| no("отбор настроек не по полю"))?;
        if enum_name(&get(ex, &f, "ВидСравнения")?) != Some("Equal") {
            return Err(no("вид сравнения отбора настроек"));
        }
        let right = get(ex, &f, "ПравоеЗначение")?;
        if path_of(&right, Kind::Field).is_some() {
            return Err(no("отбор настроек с полем справа"));
        }
        filter_items.push((left, right));
    }
    let top_selection = selected(ex, settings)?;
    let mut resources: Vec<Resource> = Vec::new();
    let top_order = order_items_of(ex, settings, "Порядок")?;
    let top_type = output_type(ex, settings, true)?;
    let appearance = appearance_template(ex, settings)?;
    let template = match appearance.as_deref() {
        Some("БезОформления") | None => None,
        Some(a) => Some(crate::appearance::by_name(a).map_err(|w| no(&w))?),
    };
    if template.is_some_and(|t| t.name == "Main") {
        return Err(no(&format!(
            "МакетОформления {}",
            appearance.as_deref().unwrap_or_default()
        )));
    }
    let mut charts: Vec<ChartPlan> = Vec::new();
    let mut table: Option<crate::table::TablePlan> = None;
    let mut detail: Option<crate::detail::DetailPlan> = None;
    let mut pivot: Option<crate::pivot::PivotPlan> = None;
    let mut grid: Option<crate::grid::GridPlan> = None;
    let mut hier: Option<crate::hier::HierPlan> = None;
    let mut group: Option<crate::group::GroupPlan> = None;
    for item in items_of(ex, settings, "Структура")? {
        if !used(ex, &item)? {
            continue;
        }
        if hier.is_some() {
            return Err(no("элемент структуры после группировки иерархии"));
        }
        if crate::hier::is_hier(ex, &item)? {
            let Some(t) = template else {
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
        if appearance.is_some() && crate::detail::is_detail(ex, &item)? {
            if charts.is_empty() {
                return Err(no("детальные записи без оформления не после диаграммы"));
            }
            grid = Some(crate::grid::plan(
                ex, schema, &item, settings, &query, &fields, &totals,
            )?);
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
        if crate::group::is_grouped_detail(ex, &item)? {
            if group.is_some()
                || detail.is_some()
                || table.is_some()
                || pivot.is_some()
                || !charts.is_empty()
            {
                return Err(no(
                    "группировка над детальными записями с другими элементами структуры",
                ));
            }
            group = Some(crate::group::plan(
                ex,
                &item,
                &fields,
                &totals,
                &mut resources,
                &top_selection,
                &top_order,
            )?);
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
        if crate::group::is_grouped_detail(ex, &item)? {
            if group.is_some()
                || detail.is_some()
                || table.is_some()
                || pivot.is_some()
                || !charts.is_empty()
            {
                return Err(no(
                    "группировка над детальными записями с другими элементами структуры",
                ));
            }
            group = Some(crate::group::plan(
                ex,
                &item,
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
    if template.is_some() && hier.is_none() {
        return Err(no(&format!(
            "МакетОформления {} не над группировкой иерархии",
            appearance.as_deref().unwrap_or_default()
        )));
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
    let (args, mut params, data_params) = parameters(ex, schema, settings)?;
    let mut filters = Vec::new();
    for (k, (path, value)) in filter_items.into_iter().enumerate() {
        let field = fields
            .iter()
            .find(|f| fold(&f.path) == fold(&path))
            .ok_or_else(|| no(&format!("поле отбора {path} вне набора")))?;
        if fold(&field.column) != fold(&field.path) {
            return Err(no(&format!("поле отбора {path} не колонка запроса")));
        }
        let n = args.len() + k + 1;
        let param = if n == 1 {
            "П".to_string()
        } else {
            format!("П{n}")
        };
        params.push((param.clone(), value.clone()));
        filters.push(FilterPlan {
            path: field.path.clone(),
            title: crate::table::title_of(field),
            param,
            value,
        });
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
        });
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
    if let Some(gp) = &group {
        groups.push(gp.group.path.clone());
        groups.extend(gp.details.iter().map(|c| c.path.clone()));
    }
    let mut used_columns: Vec<String> = groups
        .iter()
        .cloned()
        .chain(resources.iter().map(|r| r.path.clone()))
        .collect();
    if let Some(p) = &pivot {
        for f in p.dims.iter().chain(&p.periods) {
            if !used_columns.iter().any(|u| fold(u) == fold(f)) {
                used_columns.push(f.clone());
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
        gp.group.presentation = presentation(&gp.group.path);
        for c in &mut gp.details {
            c.presentation = presentation(&c.path);
        }
    }
    let conditions: Vec<(String, String)> = filters
        .iter()
        .map(|f| (f.path.clone(), f.param.clone()))
        .collect();
    let query = generate_with(
        &query,
        &used_columns,
        &refs,
        &args,
        &conditions,
        &or_filter,
        false,
    )?;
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
        table: None,
        detail: None,
        pivot: None,
        grid: None,
        hier: None,
        group: None,
        filters: Vec::new(),
    })
}

pub(crate) fn resource_of(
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
    for p in elements(ex, owner, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if template && name == "МакетОформления" {
            continue;
        }
        if template
            && name == "РасположениеРеквизитов"
            && enum_name(&get(ex, &p, "Значение")?) == Some("Separately")
        {
            continue;
        }
        if name == "ВыводитьОтбор" && enum_name(&get(ex, &p, "Значение")?) == Some("DontOutput")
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

fn drop_optional_conditions(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
    query: &str,
) -> CallResult<String> {
    let parsed = parse(query)?;
    let blocks: Vec<ast::DcsBlock> = parsed
        .batch
        .iter()
        .filter_map(|st| match st {
            query_builder::Stmt::Select(q) => Some(q),
            _ => None,
        })
        .flat_map(|q| q.operators.iter().flat_map(|o| o.dcs.iter().cloned()))
        .collect();
    if blocks.is_empty() {
        return Ok(query.to_string());
    }
    let mut in_settings: Vec<(String, bool)> = Vec::new();
    for p in elements(ex, settings, "ПараметрыДанных")? {
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let u = used(ex, &p)?;
        in_settings.push((name, u));
    }
    let not_used = |n: &str| in_settings.iter().any(|(s, u)| fold(s) == fold(n) && !u);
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
    let mut out = query.to_string();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for b in &blocks {
        let refuse = || no("необязательный блок запроса набора");
        if !matches!(b.kind, ast::DcsKind::Where(_)) {
            return Err(refuse());
        }
        let (start, end) = (b.span.start as usize, b.span.end as usize);
        let body = query.get(start..end).ok_or_else(refuse)?;
        let names = params_in(body);
        if names.is_empty() {
            return Err(refuse());
        }
        for n in &names {
            let expr = expressions
                .iter()
                .find(|(e, _)| fold(e) == fold(n))
                .map(|(_, x)| x.clone())
                .ok_or_else(refuse)?;
            let inner = params_in(&expr);
            if inner.is_empty()
                || !inner
                    .iter()
                    .all(|x| not_used(x.split('.').next().unwrap_or(x)))
            {
                return Err(no(
                    "условие необязательного блока с используемым параметром",
                ));
            }
        }
        spans.push((start, end));
    }
    spans.sort_unstable();
    for (start, end) in spans.into_iter().rev() {
        out.replace_range(start..end, "");
    }
    Ok(out)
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
    generate_with(query, used, refs, args, &[], &[], probe)
}

fn generate_with(
    query: &str,
    used: &[String],
    refs: &[String],
    args: &[(String, String)],
    conditions: &[(String, String)],
    or_conditions: &[(String, String)],
    probe: bool,
) -> CallResult<String> {
    let mut schema = parse(query)?;
    let script = schema.script;
    let op = one_select(&mut schema)?;
    let source_path = |op: &query_builder::Operator, field: &str| -> CallResult<String> {
        let item = op
            .fields
            .iter()
            .find(|i| alias_of(i).is_some_and(|a| fold(&a) == fold(field)))
            .ok_or_else(|| no(&format!("поле отбора {field} не в запросе набора")))?;
        let ast::ItemKind::Expr(e) = &item.kind else {
            return Err(no("поле отбора не выражение"));
        };
        let ast::ExprKind::Path(p) = &e.kind else {
            return Err(no("поле отбора не путь"));
        };
        Ok(p.parts
            .iter()
            .map(|i| i.text.to_string())
            .collect::<Vec<_>>()
            .join("."))
    };
    let mut texts: Vec<String> = Vec::new();
    for (field, param) in conditions {
        texts.push(format!("{} = &{param}", source_path(op, field)?));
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
        let c = one_select(&mut s)?
            .filter
            .pop()
            .ok_or_else(|| no("условие отбора"))?;
        op.filter.push(c);
    }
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
    if args.is_empty() && (op.sources.len() != 1 || op.sources.iter().any(|s| !s.joins.is_empty()))
    {
        if probe {
            op.top = Some("1".to_string());
        }
        if let Some(query_builder::Stmt::Select(q)) = schema.batch.first_mut() {
            q.names = q
                .operators
                .first()
                .map(|o| o.fields.iter().map(alias_of).collect())
                .unwrap_or_default();
        }
        let batch = query_builder::to_ast(&schema, query_builder::Conventions::OneC);
        return Ok(query_builder::pretty(&batch, ScriptVariant::Russian));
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
    if let Some(query_builder::Stmt::Select(q)) = schema.batch.first_mut() {
        q.names = q
            .operators
            .first()
            .map(|o| o.fields.iter().map(alias_of).collect())
            .unwrap_or_default();
    }
    let batch = query_builder::to_ast(&schema, query_builder::Conventions::OneC);
    let _ = script;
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
