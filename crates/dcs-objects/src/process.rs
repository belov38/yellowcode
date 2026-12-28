use crate::compose::{Plan, catalog_type, refuse, template_of};
use bsl_prim::{BslDate, Str};
use bsl_vm::{
    Arg, BinOp, CallResult, CmpOp, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx,
    Value,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const PROCESSOR: &str = "DataCompositionProcessor";

type Group = (Value, Option<Value>, Vec<Option<Value>>);
const TICKS_PER_DAY: i64 = 86_400 * BslDate::TICKS_PER_SECOND;

pub(crate) struct Point {
    pub value: Value,
    pub text: String,
    pub sums: Vec<Option<Value>>,
}

pub(crate) struct Computed {
    pub charts: Vec<Vec<Point>>,
    pub series: Vec<Option<(Value, String)>>,
    pub details: Value,
    pub records: Option<crate::records::Computed>,
    pub table: Option<crate::table::Computed>,
    pub detail: Option<crate::detail::Computed>,
    pub pivot: Option<crate::pivot::Computed>,
    pub grid: Option<crate::grid::Computed>,
    pub hier: Option<crate::hier::Computed>,
    pub group: Option<crate::group::Computed>,
    pub scales: Vec<u32>,
    pub parts: Vec<crate::group::Computed>,
}

pub(crate) struct Processor {
    ty: TypeIdx,
    pub(crate) state: RefCell<Option<(Value, Rc<Computed>)>>,
    pub(crate) vc: RefCell<Option<Value>>,
}

pub(crate) fn construct(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let ty = catalog_type(PROCESSOR).ok_or_else(|| refuse(PROCESSOR, "Новый"))?;
    Ok(Value::Object(Rc::new(Processor {
        ty,
        state: RefCell::new(None),
        vc: RefCell::new(None),
    })))
}

pub(crate) fn processor_of(v: &Value) -> Option<&Processor> {
    v.as_object()?.as_any().downcast_ref::<Processor>()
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

impl HostObject for Processor {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(PROCESSOR, member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(PROCESSOR, member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        if en != "Initialize" {
            return Err(refuse(PROCESSOR, en));
        }
        let template = bsl_stdlib::bind::arg_value(ex, args.first())?;
        let Some(t) = template_of(&template) else {
            return Err(bsl_stdlib::bind::type_mismatch(1).into());
        };
        let external = match args.get(1).filter(|a| !matches!(a, Arg::Omitted)) {
            Some(a) => bsl_stdlib::bind::arg_value(ex, Some(a))?,
            None => Value::Undefined,
        };
        if t.plan.records.is_none() && !matches!(external, Value::Undefined) {
            return Err(refuse(PROCESSOR, "Инициализировать: внешние наборы данных"));
        }
        let details = match args.get(2).filter(|a| !matches!(a, Arg::Omitted)) {
            Some(a) => bsl_stdlib::bind::arg_value(ex, Some(a))?,
            None => Value::Undefined,
        };
        if !matches!(details, Value::Undefined) && crate::details::of(&details).is_none() {
            return Err(bsl_stdlib::bind::type_mismatch(3).into());
        }
        if t.plan.vc {
            if t.plan.set_name.is_some() {
                return Err(refuse(
                    PROCESSOR,
                    "Инициализировать: макет коллекции значений с набором данных",
                ));
            }
            *self.state.borrow_mut() = None;
            *self.vc.borrow_mut() = Some(template.clone());
            return Ok(Value::Undefined);
        }
        *self.vc.borrow_mut() = None;
        if let Some(plan) = &t.plan.records {
            if matches!(external, Value::Undefined) {
                return Err(refuse(
                    PROCESSOR,
                    "Инициализировать: наборы-объекты без внешних наборов",
                ));
            }
            let records = crate::records::compute(ex, plan, &external)?;
            *self.state.borrow_mut() = Some((
                template.clone(),
                Rc::new(Computed {
                    charts: Vec::new(),
                    series: Vec::new(),
                    details,
                    records: Some(records),
                    table: None,
                    detail: None,
                    pivot: None,
                    grid: None,
                    hier: None,
                    group: None,
                    scales: Vec::new(),
                    parts: Vec::new(),
                }),
            ));
            return Ok(Value::Undefined);
        }
        if !t.plan.parts.is_empty() {
            let parts = crate::parts::compute(ex, &t.plan.parts)?;
            *self.state.borrow_mut() = Some((
                template.clone(),
                Rc::new(Computed {
                    charts: Vec::new(),
                    series: Vec::new(),
                    details,
                    records: None,
                    table: None,
                    detail: None,
                    pivot: None,
                    grid: None,
                    hier: None,
                    group: None,
                    scales: Vec::new(),
                    parts,
                }),
            ));
            return Ok(Value::Undefined);
        }
        if let Some(p) = &t.plan.pivot {
            let pivot = crate::pivot::compute(ex, &t.plan, p)?;
            *self.state.borrow_mut() = Some((
                template.clone(),
                Rc::new(Computed {
                    charts: Vec::new(),
                    series: Vec::new(),
                    details,
                    records: None,
                    table: None,
                    detail: None,
                    pivot: Some(pivot),
                    grid: None,
                    hier: None,
                    group: None,
                    scales: Vec::new(),
                    parts: Vec::new(),
                }),
            ));
            return Ok(Value::Undefined);
        }
        if let Some(h) = &t.plan.hier {
            let hier = crate::hier::compute(ex, &t.plan, h)?;
            *self.state.borrow_mut() = Some((
                template.clone(),
                Rc::new(Computed {
                    charts: Vec::new(),
                    series: Vec::new(),
                    details,
                    records: None,
                    table: None,
                    detail: None,
                    pivot: None,
                    grid: None,
                    hier: Some(hier),
                    group: None,
                    scales: Vec::new(),
                    parts: Vec::new(),
                }),
            ));
            return Ok(Value::Undefined);
        }
        if let Some(gp) = &t.plan.group {
            let group = crate::group::compute(ex, &t.plan, gp)?;
            *self.state.borrow_mut() = Some((
                template.clone(),
                Rc::new(Computed {
                    charts: Vec::new(),
                    series: Vec::new(),
                    details,
                    records: None,
                    table: None,
                    detail: None,
                    pivot: None,
                    grid: None,
                    hier: None,
                    group: Some(group),
                    scales: Vec::new(),
                    parts: Vec::new(),
                }),
            ));
            return Ok(Value::Undefined);
        }
        if let Some(d) = &t.plan.detail {
            let detail = crate::detail::compute(ex, &t.plan, d)?;
            *self.state.borrow_mut() = Some((
                template.clone(),
                Rc::new(Computed {
                    charts: Vec::new(),
                    series: Vec::new(),
                    details,
                    records: None,
                    table: None,
                    detail: Some(detail),
                    pivot: None,
                    grid: None,
                    hier: None,
                    group: None,
                    scales: Vec::new(),
                    parts: Vec::new(),
                }),
            ));
            return Ok(Value::Undefined);
        }
        let (charts, series, table, scales) = match &t.plan.table {
            Some(table) => (
                Vec::new(),
                Vec::new(),
                Some(crate::table::compute(ex, &t.plan, table)?),
                Vec::new(),
            ),
            None => {
                let (charts, series, scales) = compute(ex, &t.plan)?;
                (charts, series, None, scales)
            }
        };
        let grid = match &t.plan.grid {
            Some(g) => Some(crate::grid::compute(ex, &t.plan, g)?),
            None => None,
        };
        *self.state.borrow_mut() = Some((
            template.clone(),
            Rc::new(Computed {
                charts,
                series,
                details,
                records: None,
                table,
                detail: None,
                pivot: None,
                grid,
                hier: None,
                group: None,
                scales,
                parts: Vec::new(),
            }),
        ));
        Ok(Value::Undefined)
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

pub(crate) fn execute(ex: &mut Execution, plan: &Plan) -> CallResult<Value> {
    let text = plan.exec.as_deref().unwrap_or(&plan.query);
    let q = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(text))])?;
    for (name, v) in &plan.params {
        ex.call_method(
            &q,
            "УстановитьПараметр",
            &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v.clone())],
            false,
        )?;
    }
    Ok(crate::run_query(ex, &q)?)
}

type Charts = (Vec<Vec<Point>>, Vec<Option<(Value, String)>>, Vec<u32>);

fn compute(ex: &mut Execution, plan: &Plan) -> CallResult<Charts> {
    if plan.charts.is_empty() && plan.grid.is_none() && plan.query.trim().is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    let result = execute(ex, plan)?;
    let mut scales = Vec::with_capacity(plan.resources.len());
    for r in &plan.resources {
        scales.push(crate::table::fraction_digits(ex, &result, &r.path)?);
    }
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut columns: Vec<String> = Vec::new();
    for c in &plan.charts {
        columns.push(c.group.clone());
        if let Some(p) = &c.presentation {
            columns.push(p.clone());
        }
        if let Some((s, p)) = &c.series {
            columns.push(s.clone());
            if let Some(p) = p {
                columns.push(p.clone());
            }
        }
    }
    columns.extend(plan.resources.iter().map(|r| r.path.clone()));
    let mut records: Vec<Vec<Value>> = Vec::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut row = Vec::with_capacity(columns.len());
        for c in &columns {
            row.push(ex.get_member(&sel, c)?);
        }
        records.push(row);
    }
    let at = |name: &str| columns.iter().position(|c| c == name);
    let mut out = Vec::new();
    let mut series_out = Vec::new();
    for c in &plan.charts {
        let mut series_value: Option<(Value, String)> = None;
        if let Some((s, p)) = &c.series {
            let si = at(s).unwrap_or(0);
            let spi = p.as_deref().and_then(at);
            for row in &records {
                let v = row.get(si).cloned().unwrap_or(Value::Undefined);
                match &series_value {
                    Some((known, _)) if crate::table::same_group(known, &v) => {}
                    Some(_) => {
                        return Err(HostError::not_implemented(
                            "ПроцессорКомпоновкиДанных",
                            "Инициализировать: несколько серий диаграммы",
                        )
                        .into());
                    }
                    None => {
                        let shown = spi.and_then(|i| row.get(i).cloned()).unwrap_or(v.clone());
                        let text = ex.present(&shown)?.to_string_lossy();
                        series_value = Some((v, text));
                    }
                }
            }
        }
        series_out.push(series_value);
        let gi = at(&c.group).unwrap_or(0);
        let pi = c.presentation.as_deref().and_then(at);
        let ri: Vec<usize> = c
            .resources
            .iter()
            .filter_map(|r| plan.resources.get(*r).and_then(|r| at(&r.path)))
            .collect();
        let mut points: Vec<Group> = Vec::new();
        for row in &records {
            let g = row.get(gi).cloned().unwrap_or(Value::Undefined);
            let k = match points
                .iter()
                .position(|(v, _, _)| crate::table::same_group(v, &g))
            {
                Some(k) => k,
                None => {
                    let pres = pi.and_then(|i| row.get(i).cloned());
                    points.push((g, pres, vec![None; ri.len()]));
                    points.len() - 1
                }
            };
            for (j, i) in ri.iter().enumerate() {
                let v = row.get(*i).cloned().unwrap_or(Value::Null);
                if matches!(v, Value::Null | Value::Undefined) {
                    continue;
                }
                if let Some(slot) = points.get_mut(k).and_then(|p| p.2.get_mut(j)) {
                    *slot = Some(match slot.take() {
                        None => v,
                        Some(s) => bsl_vm::ops::binary(ex, BinOp::Add, &s, &v)?,
                    });
                }
            }
        }
        if c.day_addition {
            add_days(&mut points, ri.len());
        }
        sort(ex, &mut points, c, plan)?;
        let mut chart = Vec::new();
        for (value, pres, sums) in points {
            let text = match (&c.format, &pres) {
                (Some(f), _) => {
                    let s = ex.call_global(
                        "Формат",
                        &mut [Arg::Val(value.clone()), Arg::Val(Value::from(f.as_str()))],
                    )?;
                    ex.present(&s)?.to_string_lossy()
                }
                (None, Some(p)) => ex.present(p)?.to_string_lossy(),
                (None, None) => ex.present(&value)?.to_string_lossy(),
            };
            chart.push(Point { value, text, sums });
        }
        out.push(chart);
    }
    Ok((out, series_out, scales))
}

fn add_days(points: &mut Vec<Group>, n: usize) {
    let days: Vec<i64> = points
        .iter()
        .filter_map(|(v, _, _)| match v {
            Value::Date(d) => Some(d.ticks().div_euclid(TICKS_PER_DAY)),
            _ => None,
        })
        .collect();
    let (Some(first), Some(last)) = (days.iter().min(), days.iter().max()) else {
        return;
    };
    for day in *first..=*last {
        if days.contains(&day) {
            continue;
        }
        if let Some(d) = day.checked_mul(TICKS_PER_DAY).and_then(BslDate::from_ticks) {
            points.push((Value::Date(d), None, vec![None; n]));
        }
    }
}

fn sort(
    ex: &mut Execution,
    points: &mut [Group],
    c: &crate::compose::ChartPlan,
    plan: &Plan,
) -> CallResult<()> {
    let mut keys: Vec<(Option<usize>, bool)> = Vec::new();
    for (field, desc) in &c.order {
        let r = c.resources.iter().position(|i| {
            plan.resources
                .get(*i)
                .is_some_and(|r| bsl_prim::fold_name(&r.path) == bsl_prim::fold_name(field))
        });
        keys.push((r, *desc));
    }
    keys.push((None, false));
    crate::table::merge_sort_by(points, |a, b| less(ex, a, b, &keys))
}

fn key_value(p: &Group, k: Option<usize>) -> Value {
    match k {
        None => p.1.clone().unwrap_or_else(|| p.0.clone()),
        Some(i) => p.2.get(i).cloned().flatten().unwrap_or(Value::Null),
    }
}

fn less(
    ex: &mut Execution,
    a: &Group,
    b: &Group,
    keys: &[(Option<usize>, bool)],
) -> CallResult<bool> {
    for (k, desc) in keys {
        let (x, y) = (key_value(a, *k), key_value(b, *k));
        if bsl_vm::ops::equal(&x, &y) {
            continue;
        }
        let (x, y) = if *desc { (y, x) } else { (x, y) };
        return Ok(match (&x, &y) {
            (Value::Null, _) => true,
            (_, Value::Null) => false,
            _ => bsl_vm::ops::compare(ex, CmpOp::Lt, &x, &y)?,
        });
    }
    Ok(false)
}
