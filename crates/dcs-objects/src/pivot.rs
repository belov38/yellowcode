use crate::compose::{
    OrderItem, Plan, Resource, Selection, SetField, elements, enum_name, fold, get, is, items_of,
    no, order_items_of, resource_of, selected_kind, skipped, used,
};
use crate::field::{Kind, path_of};
use crate::table::{
    Axis, Key, KeyIndex, Look, add, columns_id, format_of, fraction_digits, group_path,
    merge_sort_indices, read_sel, resource_text, result_column_indices, sorted, title_of,
    used_items, width_format, width_of,
};
use bsl_vm::{CallResult, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Format, Merge, Row, Sheet};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Agg {
    Sum,
    Opening,
    Closing,
}

#[derive(Clone, Debug)]
pub(crate) struct PivotRes {
    pub index: usize,
    pub title: String,
    pub agg: Agg,
    pub fun: crate::aggregate::Agg,
    pub balance_group: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Level {
    pub axis: Axis,
    pub not_empty: bool,
    pub order_by_periods: Vec<usize>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Totals {
    pub before: bool,
    pub after: bool,
}

impl Totals {
    fn of(place: Option<&str>) -> CallResult<Self> {
        let (before, after) = match place {
            None | Some("Auto" | "End") => (false, true),
            Some("Begin") => (true, false),
            Some("BeginAndEnd") => (true, true),
            Some("None") => (false, false),
            Some(v) => return Err(no(&format!("расположение общих итогов {v}"))),
        };
        Ok(Self { before, after })
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PivotPlan {
    pub rows: Vec<Level>,
    pub col: Axis,
    pub row_totals: Totals,
    pub col_totals: Totals,
    pub res: Vec<PivotRes>,
    pub dims: Vec<String>,
    pub periods: Vec<String>,
    pub period_roles: Vec<(u32, String)>,
}

pub(crate) fn applies(
    ex: &mut Execution,
    item: &Value,
    totals: &[crate::compose::Total],
    top_selection: &[String],
) -> CallResult<bool> {
    let rows = used_items(ex, item, "Строки")?;
    let nested = match rows.as_slice() {
        [r] => !items_of(ex, r, "Структура")?.is_empty(),
        _ => false,
    };
    let resources = top_selection
        .iter()
        .filter(|p| totals.iter().any(|t| fold(&t.path) == fold(p)))
        .count();
    Ok(nested || resources > 1)
}

fn field_title(f: &SetField) -> String {
    if !f.title.is_empty() {
        return f.title.clone();
    }
    if let Some((_, t)) = crate::BALANCE_PERIODS.iter().find(|(p, _)| *p == f.path) {
        return (*t).to_string();
    }
    title_of(f)
}

fn group_output(ex: &mut Execution, g: &Value) -> CallResult<Option<&'static str>> {
    let mut totals = None;
    crate::compose::no_title(ex, g)?;
    for p in elements(ex, g, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if crate::compose::no_op_output(ex, &p, &name)? {
            continue;
        }
        let value = enum_name(&get(ex, &p, "Значение")?);
        match (name.as_str(), value) {
            ("РасположениеОбщихИтогов", Some(v)) => totals = Some(v),
            ("ВыводитьОтбор", Some("DontOutput")) => {}
            _ => return Err(no(&format!("параметр вывода группировки таблицы {name}"))),
        }
    }
    Ok(totals)
}

fn level(
    ex: &mut Execution,
    g: &Value,
    fields: &[SetField],
    periods: &[String],
) -> CallResult<(Level, Option<&'static str>)> {
    let path = group_path(ex, g)?;
    let field = fields
        .iter()
        .find(|f| fold(&f.path) == fold(&path))
        .ok_or_else(|| no(&format!("поле группировки {path} вне набора")))?;
    if fold(&field.column) != fold(&field.path) {
        return Err(no(&format!("поле {path} не колонка запроса")));
    }
    if !matches!(selected_kind(ex, g)?, Selection::Auto | Selection::Empty) {
        return Err(no("выбор группировки таблицы"));
    }
    let mut not_empty = false;
    for f in elements(ex, g, "Отбор")? {
        if !used(ex, &f)? {
            continue;
        }
        let left = path_of(&get(ex, &f, "ЛевоеЗначение")?, Kind::Field).unwrap_or_default();
        let right = get(ex, &f, "ПравоеЗначение")?;
        if !is(&f, "DataCompositionFilterItem")
            || fold(&left) != fold(&path)
            || enum_name(&get(ex, &f, "ВидСравнения")?) != Some("NotEqual")
            || !matches!(right, Value::Undefined)
            || not_empty
        {
            return Err(no("отбор группировки таблицы"));
        }
        not_empty = true;
    }
    let mut order_by_periods = Vec::new();
    let mut saw_self = false;
    for o in order_items_of(ex, g, "Порядок")? {
        match o {
            OrderItem::Auto => {}
            OrderItem::Field(p, false) if fold(&p) == fold(&path) => {
                saw_self = true;
            }
            OrderItem::Field(p, false) => {
                if let Some(pi) = periods.iter().position(|x| fold(x) == fold(&p)) {
                    if !saw_self && !order_by_periods.contains(&pi) {
                        order_by_periods.push(pi);
                    }
                } else {
                    return Err(no(&format!("порядок группировки таблицы по полю {p}")));
                }
            }
            OrderItem::Field(p, _) => {
                return Err(no(&format!("порядок группировки таблицы по полю {p}")));
            }
        }
    }
    let totals = group_output(ex, g)?;
    Ok((
        Level {
            axis: Axis {
                path: field.path.clone(),
                title: field_title(field),
                presentation: None,
                desc: false,
            },
            not_empty,
            order_by_periods,
        },
        totals,
    ))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    ex: &mut Execution,
    item: &Value,
    settings: &Value,
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[String],
    top_order: &[OrderItem],
) -> CallResult<PivotPlan> {
    skipped(item)?;
    for a in elements(ex, settings, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление таблицы ресурсов"));
        }
    }
    if !matches!(selected_kind(ex, item)?, Selection::Auto | Selection::Empty) {
        return Err(no("выбор таблицы"));
    }
    let role = |f: &SetField, what: &str| f.role.split(';').any(|r| r.starts_with(what));
    let dims: Vec<String> = fields
        .iter()
        .filter(|f| role(f, "dimension"))
        .map(|f| f.path.clone())
        .collect();
    let mut main: Vec<(u32, String)> = fields
        .iter()
        .filter_map(|f| {
            f.role.split(';').find_map(|r| {
                let rest = r.strip_prefix("period:")?;
                let (n, t) = rest.split_once(':')?;
                (t == "Main").then(|| (n.parse().unwrap_or(u32::MAX), f.path.clone()))
            })
        })
        .collect();
    main.sort();
    let period_roles: Vec<(u32, String)> = main
        .iter()
        .map(|(n, p)| {
            let title = fields
                .iter()
                .find(|f| f.path == *p)
                .map(field_title)
                .unwrap_or_default();
            (*n, title)
        })
        .collect();
    let periods: Vec<String> = main.into_iter().map(|(_, p)| p).collect();
    let rows = used_items(ex, item, "Строки")?;
    let cols = used_items(ex, item, "Колонки")?;
    let ([row], [col]) = (rows.as_slice(), cols.as_slice()) else {
        return Err(no("таблица не из одной группировки строк и одной колонок"));
    };
    if !items_of(ex, col, "Структура")?.is_empty() {
        return Err(no("вложенная группировка колонок таблицы"));
    }
    let (col_level, col_totals) = level(ex, col, fields, &periods)?;
    if col_level.not_empty {
        return Err(no("отбор группировки колонок таблицы"));
    }
    let col_totals = Totals::of(col_totals)?;
    let (outer, outer_totals) = level(ex, row, fields, &periods)?;
    if outer.not_empty {
        return Err(no("отбор внешней группировки строк"));
    }
    let row_totals = Totals::of(outer_totals)?;
    let mut levels = vec![outer];
    let inner_items = items_of(ex, row, "Структура")?;
    match inner_items.as_slice() {
        [] => {}
        [inner] => {
            if !used(ex, inner)? {
                return Err(no("вложенная группировка строк не используется"));
            }
            if !items_of(ex, inner, "Структура")?.is_empty() {
                return Err(no("больше двух уровней группировки строк"));
            }
            let (l, t) = level(ex, inner, fields, &periods)?;
            if t.is_some() {
                return Err(no("параметр вывода вложенной группировки строк"));
            }
            levels.push(l);
        }
        _ => return Err(no("несколько вложенных группировок строк")),
    }
    let groups: Vec<String> = levels
        .iter()
        .map(|l| l.axis.path.clone())
        .chain(std::iter::once(col_level.axis.path.clone()))
        .collect();
    for o in top_order {
        match o {
            OrderItem::Auto => {}
            OrderItem::Field(p, false) if groups.iter().any(|g| fold(g) == fold(p)) => {}
            OrderItem::Field(p, _) => {
                return Err(no(&format!(
                    "порядок настроек над таблицей ресурсов по полю {p}"
                )));
            }
        }
    }
    let mut res = Vec::new();
    for path in top_selection {
        if groups.iter().any(|g| fold(g) == fold(path)) {
            continue;
        }
        if levels.len() == 1
            && matches!(
                crate::group::serial_of(path),
                Some((crate::group::Serial::All, _))
            )
        {
            continue;
        }
        let i = resource_of(resources, totals, fields, path)?;
        let f = fields
            .iter()
            .find(|f| fold(&f.path) == fold(path))
            .ok_or_else(|| no(&format!("ресурс {path} вне набора")))?;
        let agg = if f.role.contains("balance:OpeningBalance") {
            Agg::Opening
        } else if f.role.contains("balance:ClosingBalance") {
            Agg::Closing
        } else if role(f, "balance") {
            return Err(no(&format!("роль остатка ресурса {path}")));
        } else {
            Agg::Sum
        };
        let balance_group = f
            .role
            .split(';')
            .find_map(|r| {
                r.strip_prefix("balance:")?
                    .split_once(':')
                    .map(|(_, g)| g.to_string())
            })
            .unwrap_or_default();
        let fun = resources
            .get(i)
            .map_or(crate::aggregate::Agg::Sum, |r| r.agg);
        if agg != Agg::Sum && fun != crate::aggregate::Agg::Sum {
            return Err(no(&format!("ресурс остатка {path} не Сумма")));
        }
        res.push(PivotRes {
            index: i,
            title: field_title(f),
            agg,
            fun,
            balance_group,
        });
    }
    if res.is_empty() {
        return Err(no("таблица без ресурсов"));
    }
    if res.iter().any(|r| r.agg != Agg::Sum) && periods.is_empty() {
        return Err(no("остатки без поля периода"));
    }
    if (col_totals.before || col_totals.after) && res.iter().any(|r| r.agg != Agg::Sum) {
        return Err(no("колонка общих итогов остатка таблицы ресурсов"));
    }
    Ok(PivotPlan {
        rows: levels,
        col: col_level.axis,
        row_totals,
        col_totals,
        res,
        dims,
        periods,
        period_roles,
    })
}

struct Rec {
    keys: Vec<usize>,
    vals: Vec<Value>,
    dims: Vec<Value>,
    periods: Vec<Value>,
}

pub(crate) struct Computed {
    keys: Vec<Vec<Key>>,
    order: Vec<Vec<usize>>,
    recs: Vec<Rec>,
    scales: Vec<u32>,
    res_paths: Vec<String>,
}

fn carried_over_mixed(t: &PivotPlan, axes: &[&Axis], keys: &[Vec<Key>]) -> bool {
    let period = |a: &Axis| t.periods.iter().any(|p| fold(p) == fold(&a.path));
    let over = |i: usize| {
        period(&t.col)
            || axes.first().is_some_and(|a| period(a))
            || axes.iter().take(i.min(t.rows.len())).any(|a| period(a)) && i < t.rows.len()
    };
    axes.iter().zip(keys).enumerate().any(|(i, (a, list))| {
        let mut types = list
            .iter()
            .filter(|k| !matches!(k.value, Value::Null))
            .map(|k| k.value.type_id());
        let first = types.next();
        a.presentation.is_none() && types.any(|t| Some(t) != first) && over(i)
    })
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, t: &PivotPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let mut scales = Vec::new();
    for r in &t.res {
        let path = plan
            .resources
            .get(r.index)
            .map(|r| r.path.clone())
            .unwrap_or_default();
        if matches!(
            r.fun,
            crate::aggregate::Agg::Count
                | crate::aggregate::Agg::CountDistinct
                | crate::aggregate::Agg::Avg
        ) {
            scales.push(0);
            continue;
        }
        scales.push(fraction_digits(ex, &result, &path)?);
    }
    let col_idx = result_column_indices(ex, &result)?;
    let axes: Vec<&Axis> = t
        .rows
        .iter()
        .map(|l| &l.axis)
        .chain(std::iter::once(&t.col))
        .collect();
    let axis_indices: Vec<(Option<Value>, Option<Value>)> = axes
        .iter()
        .map(|a| {
            (
                col_idx.get(&fold(&a.path)).cloned(),
                a.presentation
                    .as_deref()
                    .and_then(|p| col_idx.get(&fold(p)).cloned()),
            )
        })
        .collect();
    let res_cols: Vec<(String, Option<Value>)> = t
        .res
        .iter()
        .map(|r| {
            let path = plan
                .resources
                .get(r.index)
                .map(|r| r.path.clone())
                .unwrap_or_default();
            let idx = col_idx.get(&fold(&path)).cloned();
            (path, idx)
        })
        .collect();
    let dim_cols: Vec<(&str, Option<Value>)> = t
        .dims
        .iter()
        .map(|d| (d.as_str(), col_idx.get(&fold(d)).cloned()))
        .collect();
    let period_cols: Vec<(&str, Option<Value>)> = t
        .periods
        .iter()
        .map(|p| (p.as_str(), col_idx.get(&fold(p)).cloned()))
        .collect();
    let mut key_indexes: Vec<KeyIndex> = (0..axes.len()).map(|_| KeyIndex::default()).collect();
    let mut recs = Vec::new();
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut ks = Vec::with_capacity(axes.len());
        for ((axis, (v_idx, p_idx)), list) in
            axes.iter().zip(&axis_indices).zip(key_indexes.iter_mut())
        {
            let value = read_sel(ex, &sel, v_idx.as_ref(), &axis.path)?;
            let shown = match &axis.presentation {
                Some(p) => read_sel(ex, &sel, p_idx.as_ref(), p)?,
                None => value.clone(),
            };
            let text = ex.present(&shown)?.to_string_lossy();
            ks.push(list.insert(value, text));
        }
        let mut vals = Vec::with_capacity(res_cols.len());
        for (path, idx) in &res_cols {
            vals.push(read_sel(ex, &sel, idx.as_ref(), path)?);
        }
        let mut dims = Vec::with_capacity(dim_cols.len());
        for (d, idx) in &dim_cols {
            dims.push(read_sel(ex, &sel, idx.as_ref(), d)?);
        }
        let mut periods = Vec::with_capacity(period_cols.len());
        for (p, idx) in &period_cols {
            periods.push(read_sel(ex, &sel, idx.as_ref(), p)?);
        }
        recs.push(Rec {
            keys: ks,
            vals,
            dims,
            periods,
        });
    }
    let keys: Vec<Vec<Key>> = key_indexes.into_iter().map(KeyIndex::into_keys).collect();
    if t.res
        .iter()
        .any(|r| matches!(r.agg, Agg::Opening | Agg::Closing))
        && carried_over_mixed(t, &axes, &keys)
    {
        return Err(no(
            "остатки таблицы по измерению разных типов с периодом в колонках или сверху",
        ));
    }
    let mut order = Vec::new();
    for (axis, list) in axes.iter().zip(&keys) {
        order.push(sorted(ex, list, axis)?);
    }
    let res_paths = t
        .res
        .iter()
        .map(|r| {
            plan.resources
                .get(r.index)
                .map(|x| x.path.clone())
                .unwrap_or_default()
        })
        .collect();
    Ok(Computed {
        keys,
        order,
        recs,
        scales,
        res_paths,
    })
}

fn earlier(ex: &mut Execution, a: &Rec, b: &Rec) -> CallResult<bool> {
    for (x, y) in a.periods.iter().zip(&b.periods) {
        if !matches!((x, y), (Value::Date(_), Value::Date(_))) || bsl_vm::ops::equal(x, y) {
            continue;
        }
        return Ok(bsl_vm::ops::compare(ex, bsl_vm::CmpOp::Lt, x, y)?);
    }
    Ok(false)
}

fn value(
    ex: &mut Execution,
    c: &Computed,
    agg: Agg,
    fun: crate::aggregate::Agg,
    k: usize,
    set: &[usize],
) -> CallResult<Option<Value>> {
    let mut out: Option<Value> = None;
    match agg {
        Agg::Sum if fun == crate::aggregate::Agg::Sum => {
            for i in set {
                if let Some(v) = c.recs.get(*i).and_then(|r| r.vals.get(k))
                    && !matches!(v, Value::Null | Value::Undefined)
                {
                    add(ex, &mut out, v)?;
                }
            }
        }
        Agg::Sum => {
            let mut acc = crate::aggregate::Acc::new(fun);
            let mut any = false;
            for i in set {
                if let Some(v) = c.recs.get(*i).and_then(|r| r.vals.get(k)) {
                    acc.add(ex, v)?;
                    any = true;
                }
            }
            out = match acc.value()? {
                Value::Null => None,
                v if any => Some(v),
                _ => None,
            };
        }
        Agg::Opening | Agg::Closing => {
            let mut picked: Vec<usize> = Vec::new();
            for &i in set {
                let Some(r) = c.recs.get(i) else { continue };
                let same = picked.iter().position(|&p| {
                    c.recs.get(p).is_some_and(|q| {
                        q.dims
                            .iter()
                            .zip(&r.dims)
                            .all(|(x, y)| crate::table::same_group(x, y))
                    })
                });
                match same {
                    None => picked.push(i),
                    Some(at) => {
                        let Some(&p) = picked.get(at) else { continue };
                        let Some(q) = c.recs.get(p) else { continue };
                        let replace = if agg == Agg::Opening {
                            earlier(ex, r, q)?
                        } else {
                            !earlier(ex, r, q)?
                        };
                        if replace && let Some(slot) = picked.get_mut(at) {
                            *slot = i;
                        }
                    }
                }
            }
            for p in picked {
                if let Some(v) = c.recs.get(p).and_then(|r| r.vals.get(k))
                    && !matches!(v, Value::Null | Value::Undefined)
                {
                    add(ex, &mut out, v)?;
                }
            }
        }
    }
    Ok(out)
}

fn non_zero(v: Option<&Value>) -> Option<Value> {
    let v = v?;
    match v {
        Value::Null | Value::Undefined => None,
        Value::Number(n) if n.is_zero() => None,
        _ => Some(v.clone()),
    }
}

struct BalanceGroups {
    open_res: Vec<Option<usize>>,
    close_res: Vec<Option<usize>>,
    res_group: Vec<Option<usize>>,
}

impl BalanceGroups {
    fn from_plan(t: &PivotPlan) -> Self {
        let mut names: Vec<String> = Vec::new();
        let mut open_res = Vec::new();
        let mut close_res = Vec::new();
        let mut res_group = Vec::with_capacity(t.res.len());
        for (i, r) in t.res.iter().enumerate() {
            if !matches!(r.agg, Agg::Opening | Agg::Closing) {
                res_group.push(None);
                continue;
            }
            let key = if r.balance_group.is_empty() {
                String::new()
            } else {
                fold(&r.balance_group)
            };
            let gi = match names.iter().position(|n| *n == key) {
                Some(gi) => gi,
                None => {
                    names.push(key);
                    open_res.push(None);
                    close_res.push(None);
                    names.len() - 1
                }
            };
            if r.agg == Agg::Opening
                && let Some(slot) = open_res.get_mut(gi)
            {
                *slot = Some(i);
            }
            if r.agg == Agg::Closing
                && let Some(slot) = close_res.get_mut(gi)
            {
                *slot = Some(i);
            }
            res_group.push(Some(gi));
        }
        Self {
            open_res,
            close_res,
            res_group,
        }
    }

    fn count(&self) -> usize {
        self.open_res.len()
    }
}

fn record_fields(
    ex: &mut Execution,
    t: &PivotPlan,
    path: &str,
    group: crate::details::FieldValue,
    first: Option<&Rec>,
) -> CallResult<Vec<crate::details::FieldValue>> {
    let mut out = vec![group];
    let own = t.periods.iter().position(|p| fold(p) == fold(path));
    if let (Some(own), Some(rec)) = (own, first) {
        let n = t.period_roles.get(own).map_or(u32::MAX, |r| r.0);
        for (j, p) in t.periods.iter().enumerate() {
            let Some((m, title)) = t.period_roles.get(j) else {
                continue;
            };
            if *m <= n || j == own {
                continue;
            }
            let value = rec.periods.get(j).cloned().unwrap_or(Value::Null);
            let text = ex.present(&value)?.to_string_lossy();
            out.push(crate::details::FieldValue {
                path: p.clone(),
                title: title.clone(),
                value,
                text,
                kind: crate::details::FieldKind::Group,
            });
        }
    }
    out.sort_by_key(|f| f.path.to_lowercase());
    Ok(out)
}

struct DimSlot {
    col: usize,
    dims: Vec<Value>,
    running: Vec<Option<Value>>,
}

fn init_dim_slots(
    ex: &mut Execution,
    c: &Computed,
    set: &[usize],
    ncol_axis: usize,
    bg: &BalanceGroups,
) -> CallResult<Vec<DimSlot>> {
    let mut slots: Vec<(usize, Vec<Value>, usize)> = Vec::new();
    for &i in set {
        let Some(rec) = c.recs.get(i) else { continue };
        let Some(&col) = rec.keys.get(ncol_axis) else {
            continue;
        };
        let found = slots.iter().position(|(sc, sd, _)| {
            *sc == col
                && sd.len() == rec.dims.len()
                && sd
                    .iter()
                    .zip(&rec.dims)
                    .all(|(x, y)| crate::table::same_group(x, y))
        });
        match found {
            None => slots.push((col, rec.dims.clone(), i)),
            Some(at) => {
                if let Some((_, _, first)) = slots.get_mut(at)
                    && let Some(q) = c.recs.get(*first)
                    && earlier(ex, rec, q)?
                {
                    *first = i;
                }
            }
        }
    }
    let mut out = Vec::with_capacity(slots.len());
    for (col, dims, first) in slots {
        let mut running = vec![None; bg.count()];
        if let Some(rec) = c.recs.get(first) {
            for (gi, oi) in bg.open_res.iter().enumerate() {
                if let Some(oi) = oi
                    && let Some(slot) = running.get_mut(gi)
                {
                    *slot = non_zero(rec.vals.get(*oi));
                }
            }
        }
        out.push(DimSlot { col, dims, running });
    }
    Ok(out)
}

fn sort_inner_groups(
    ex: &mut Execution,
    c: &Computed,
    inner: &Level,
    groups: &mut Vec<(usize, Vec<usize>, usize)>,
) -> CallResult<()> {
    if groups.len() <= 1 {
        return Ok(());
    }
    let perm = if !inner.order_by_periods.is_empty() {
        merge_sort_indices(groups.len(), |a, b| {
            let (Some(ga), Some(gb)) = (groups.get(a), groups.get(b)) else {
                return Ok(false);
            };
            let ra = ga.1.first().and_then(|&i| c.recs.get(i));
            let rb = gb.1.first().and_then(|&i| c.recs.get(i));
            if let (Some(ra), Some(rb)) = (ra, rb) {
                for &pi in &inner.order_by_periods {
                    let (Some(xa), Some(xb)) = (ra.periods.get(pi), rb.periods.get(pi)) else {
                        continue;
                    };
                    if !matches!((xa, xb), (Value::Date(_), Value::Date(_)))
                        || bsl_vm::ops::equal(xa, xb)
                    {
                        continue;
                    }
                    return Ok(bsl_vm::ops::compare(ex, bsl_vm::CmpOp::Lt, xa, xb)?);
                }
            }
            Ok(ga.2 < gb.2)
        })?
    } else {
        let axis_order = c.order.get(1).map(Vec::as_slice).unwrap_or(&[]);
        let mut pos = vec![usize::MAX; c.keys.get(1).map_or(0, Vec::len)];
        for (rank, &k) in axis_order.iter().enumerate() {
            if let Some(slot) = pos.get_mut(k) {
                *slot = rank;
            }
        }
        let mut idx: Vec<usize> = (0..groups.len()).collect();
        idx.sort_by_key(|&i| {
            groups
                .get(i)
                .and_then(|g| pos.get(g.0).copied())
                .unwrap_or(usize::MAX)
        });
        idx
    };
    let mut old = Vec::new();
    std::mem::swap(groups, &mut old);
    let mut slots: Vec<Option<(usize, Vec<usize>, usize)>> = old.into_iter().map(Some).collect();
    for i in perm {
        if let Some(item) = slots.get_mut(i).and_then(Option::take) {
            groups.push(item);
        }
    }
    Ok(())
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    t: &PivotPlan,
    c: &Computed,
    lines: &[(&str, String)],
    title: Option<&str>,
    details: Option<&crate::details::DetailsData>,
) -> CallResult<()> {
    let id = || -> Option<u32> { details.map(crate::details::DetailsData::new_number) };
    let ncol_axis = t.rows.len();
    let col_order = c.order.get(ncol_axis).cloned().unwrap_or_default();
    let outer_order = c.order.first().cloned().unwrap_or_default();
    let nres = t.res.len();
    let ncols = col_order.len();
    let number = |s: u32| (s > 0).then(|| format!("ЧДЦ={s}"));
    let header = format_of(&Look {
        font: true,
        placement: Some("Wrap"),
        quick_change: true,
        ..Look::default()
    });
    let group = format_of(&Look {
        placement: Some("Wrap"),
        indent: Some(0),
        ..Look::default()
    });
    let inner_group = format_of(&Look {
        placement: Some("Wrap"),
        indent: Some(2),
        ..Look::default()
    });
    let small = t.rows.len() > 1;
    let empty: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                small,
                placement: Some("Block"),
                format: number(*s),
                ..Look::default()
            })
        })
        .collect();
    let filled: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                small,
                right: true,
                placement: Some("Block"),
                format: number(*s),
                ..Look::default()
            })
        })
        .collect();
    let inner_empty: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                placement: Some("Block"),
                format: number(*s),
                ..Look::default()
            })
        })
        .collect();
    let inner_filled: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                right: true,
                placement: Some("Block"),
                format: number(*s),
                ..Look::default()
            })
        })
        .collect();
    let total_label = format_of(&Look {
        font: true,
        ..Look::default()
    });
    let total_value: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                font: true,
                right: true,
                placement: Some("Block"),
                format: number(*s),
                ..Look::default()
            })
        })
        .collect();
    let total_empty: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                font: true,
                placement: Some("Block"),
                format: number(*s),
                ..Look::default()
            })
        })
        .collect();
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(width_format(72)),
        ..Sheet::default()
    };
    let (top, table_id) = match (lines, title) {
        ([], None) => (0u32, None),
        _ => {
            let font = crate::appearance::Font {
                height: 10,
                ..crate::appearance::Font::default()
            };
            let top = crate::output::head_block(ex, &mut sheet, title, lines, Some(&font), true)?;
            (top, Some(columns_id(ex)?))
        }
    };
    let shift = if t.col_totals.before { 1 } else { 0 };
    let col_at = |j: usize| 1 + (j + shift) * nres;
    let total_cols: Vec<usize> = [
        t.col_totals.before.then_some(1),
        t.col_totals.after.then_some(col_at(ncols)),
    ]
    .into_iter()
    .flatten()
    .collect();
    let width = 1 + (ncols + total_cols.len()) * nres;
    let mut texts: Vec<Vec<(String, bool, bool)>> = vec![Vec::new(); width];
    let put = |row: &mut Row,
               texts: &mut Vec<Vec<(String, bool, bool)>>,
               col: usize,
               text: &str,
               fmt: &Rc<Format>,
               id: Option<u32>,
               wrapped: bool| {
        if let Some(list) = texts.get_mut(col) {
            list.push((text.to_string(), wrapped, crate::table::big_font(fmt)));
        }
        row.cells.insert(
            u32::try_from(col).unwrap_or(u32::MAX),
            Cell {
                fmt: Some(fmt.clone()),
                text: vec![(String::new(), text.to_string())],
                details_id: id,
                ..Cell::default()
            },
        );
    };
    let new_row = || Row {
        columns_id: table_id.clone(),
        ..Row::default()
    };
    let _table = id();
    let mut header_ids = Vec::with_capacity(ncols);
    let mut header_groups = Vec::with_capacity(ncols);
    for _ in 0..ncols {
        header_groups.push(id());
        header_ids.push(id());
    }
    if let Some(d) = details {
        for (j, &k) in col_order.iter().enumerate() {
            let group = header_groups.get(j).copied().flatten();
            d.group(group, &[t.col.path.as_str()], &[]);
            if let Some(key) = c.keys.get(ncol_axis).and_then(|l| l.get(k)) {
                d.values(
                    header_ids.get(j).copied().flatten(),
                    vec![crate::details::FieldValue {
                        path: t.col.path.clone(),
                        title: t.col.title.clone(),
                        value: key.value.clone(),
                        text: key.text.clone(),
                        kind: crate::details::FieldKind::Group,
                    }],
                    &[group],
                );
            }
        }
    }
    let mut h1 = new_row();
    let mut h2 = new_row();
    let outer_title = t
        .rows
        .first()
        .map(|l| l.axis.title.clone())
        .unwrap_or_default();
    put(&mut h1, &mut texts, 0, &outer_title, &header, None, false);
    let inner_title = t.rows.get(1).map(|l| l.axis.title.clone());
    if let Some(title) = &inner_title {
        put(&mut h2, &mut texts, 0, title, &header, None, false);
    }
    let total_header = format_of(&Look {
        font: true,
        quick_change: true,
        ..Look::default()
    });
    let mut heads: Vec<(usize, String, &Rc<Format>, Option<u32>)> = Vec::new();
    for (j, &k) in col_order.iter().enumerate() {
        let text = c
            .keys
            .get(ncol_axis)
            .and_then(|l| l.get(k))
            .map(|k| k.text.clone())
            .unwrap_or_default();
        heads.push((
            col_at(j),
            text,
            &header,
            header_ids.get(j).copied().flatten(),
        ));
    }
    for &first in &total_cols {
        heads.push((first, "Итого".to_string(), &total_header, None));
    }
    heads.sort_by_key(|h| h.0);
    for (first, text, fmt, hid) in heads {
        put(&mut h1, &mut texts, first, &text, fmt, hid, false);
        if nres > 1
            && let Some(list) = texts.get_mut(first)
        {
            list.pop();
        }
        if nres > 1 {
            sheet.merges.push(Merge {
                row: Some(top),
                col: Some(u32::try_from(first).unwrap_or(u32::MAX)),
                width: u32::try_from(nres - 1).unwrap_or(u32::MAX),
                height: 0,
            });
        }
        for (r, res) in t.res.iter().enumerate() {
            put(
                &mut h2,
                &mut texts,
                first + r,
                &res.title,
                &header,
                None,
                true,
            );
        }
    }
    if inner_title.is_none() {
        sheet.merges.push(Merge {
            row: Some(top),
            col: Some(0),
            width: 0,
            height: 1,
        });
    }
    sheet.rows.insert(top, h1);
    sheet.rows.insert(top + 1, h2);
    let mut r = top + 2;
    let mut vgs: Vec<String> = Vec::new();
    match lines.len() {
        0 => {}
        1 => vgs.push("<vg><b>1</b><g>Begin</g></vg>".to_string()),
        n => vgs.push(format!("<vg><b>1</b><e>{n}</e><g>Begin</g></vg>")),
    }
    let resource_details =
        |cid: Option<u32>, n: usize, v: &Value, text: &str, row: Option<u32>, j: Option<usize>| {
            if let Some(d) = details {
                d.values(
                    cid,
                    vec![crate::details::FieldValue {
                        path: c.res_paths.get(n).cloned().unwrap_or_default(),
                        title: t.res.get(n).map(|r| r.title.clone()).unwrap_or_default(),
                        value: v.clone(),
                        text: text.to_string(),
                        kind: crate::details::FieldKind::Resource,
                    }],
                    &match j {
                        Some(j) => vec![row, header_ids.get(j).copied().flatten()],
                        None => vec![row],
                    },
                );
            }
        };
    let cell_ids = |came: &[usize], rest: bool| {
        let block = || (0..nres).map(|_| id()).collect::<Vec<_>>();
        let mut ids: Vec<Vec<Option<u32>>> = vec![vec![None; nres]; ncols];
        let mut total_ids = Vec::new();
        if t.col_totals.before {
            total_ids.push(block());
        }
        for k in came {
            if let Some(j) = col_order.iter().position(|x| x == k)
                && let Some(slot) = ids.get_mut(j)
            {
                *slot = block();
            }
        }
        if t.col_totals.after {
            total_ids.push(block());
        }
        if rest {
            for (j, slot) in ids.iter_mut().enumerate() {
                if !col_order.get(j).is_some_and(|k| came.contains(k)) {
                    *slot = block();
                }
            }
        }
        (ids, total_ids)
    };
    let total_cells = |ex: &mut Execution,
                       row: &mut Row,
                       texts: &mut Vec<Vec<(String, bool, bool)>>,
                       set: &[usize],
                       ids: &[Vec<Option<u32>>],
                       formats: (&[Rc<Format>], &[Rc<Format>]),
                       parent: Option<u32>|
     -> CallResult<()> {
        for (first, ids) in total_cols.iter().zip(ids) {
            for (n, res) in t.res.iter().enumerate() {
                let cid = ids.get(n).copied().flatten();
                let v = value(ex, c, res.agg, res.fun, n, set)?;
                let scale = c.scales.get(n).copied().unwrap_or(0);
                let (text, f) = match &v {
                    Some(v) => {
                        let text = resource_text(ex, v, number(scale).as_deref())?;
                        resource_details(cid, n, v, &text, parent, None);
                        (text, formats.0.get(n))
                    }
                    None => (String::new(), formats.1.get(n)),
                };
                if let Some(f) = f {
                    put(row, texts, first + n, &text, f, cid, false);
                }
            }
        }
        Ok(())
    };
    let cells = |ex: &mut Execution,
                 row: &mut Row,
                 texts: &mut Vec<Vec<(String, bool, bool)>>,
                 set: &[usize],
                 total: Option<&[usize]>,
                 parent: Option<u32>|
     -> CallResult<Vec<usize>> {
        let mut came: Vec<usize> = Vec::new();
        match total {
            Some(order) => came.extend_from_slice(order),
            None => {
                for &i in set {
                    if let Some(k) = c.recs.get(i).and_then(|r| r.keys.get(ncol_axis))
                        && !came.contains(k)
                    {
                        came.push(*k);
                    }
                }
            }
        }
        let total = total.is_some();
        let (ids, total_ids) = cell_ids(&came, !total);
        for (j, k) in col_order.iter().enumerate() {
            let in_col: Vec<usize> = set
                .iter()
                .copied()
                .filter(|&i| c.recs.get(i).and_then(|r| r.keys.get(ncol_axis)) == Some(k))
                .collect();
            for (n, res) in t.res.iter().enumerate() {
                let col = col_at(j) + n;
                let cid = ids.get(j).and_then(|s| s.get(n)).copied().flatten();
                if in_col.is_empty() {
                    if let Some(f) = empty.get(n) {
                        put(row, texts, col, "", f, cid, false);
                    }
                    continue;
                }
                let v = value(ex, c, res.agg, res.fun, n, &in_col)?;
                let scale = c.scales.get(n).copied().unwrap_or(0);
                let text = match &v {
                    Some(v) => resource_text(ex, v, number(scale).as_deref())?,
                    None => String::new(),
                };
                let f = if total {
                    total_value.get(n)
                } else {
                    filled.get(n)
                };
                if let Some(v) = &v {
                    resource_details(cid, n, v, &text, parent, Some(j));
                }
                if let Some(f) = f {
                    put(row, texts, col, &text, f, cid, false);
                }
            }
        }
        let formats = if total {
            (&total_value[..], &total_empty[..])
        } else {
            (&filled[..], &empty[..])
        };
        total_cells(ex, row, texts, set, &total_ids, formats, parent)?;
        Ok(came)
    };
    let n_outer = c.keys.first().map_or(0, Vec::len);
    let mut by_outer: Vec<Vec<usize>> = vec![Vec::new(); n_outer];
    for (i, rec) in c.recs.iter().enumerate() {
        if let Some(&ok) = rec.keys.first()
            && let Some(bucket) = by_outer.get_mut(ok)
        {
            bucket.push(i);
        }
    }
    let bg = BalanceGroups::from_plan(t);
    let is_period_inner = t.rows.get(1).is_some_and(|inner| {
        bg.count() > 0 && t.periods.iter().any(|p| fold(p) == fold(&inner.axis.path))
    });
    let _outer_grouping = id();
    let mut came_all: Vec<usize> = Vec::new();
    for &k in &outer_order {
        for &i in by_outer.get(k).map(Vec::as_slice).unwrap_or(&[]) {
            if let Some(ck) = c.recs.get(i).and_then(|rec| rec.keys.get(ncol_axis))
                && !came_all.contains(ck)
            {
                came_all.push(*ck);
            }
        }
    }
    let all: Vec<usize> = (0..c.recs.len()).collect();
    if t.row_totals.before {
        let mut row = new_row();
        put(&mut row, &mut texts, 0, "Итого", &total_label, None, false);
        cells(ex, &mut row, &mut texts, &all, Some(&came_all), None)?;
        sheet.rows.insert(r, row);
        r += 1;
    }
    for &k in &outer_order {
        let set = by_outer.get(k).map(Vec::as_slice).unwrap_or(&[]);
        let outer_group = id();
        let outer_key = c.keys.first().and_then(|l| l.get(k));
        let name = outer_key.map(|k| k.text.clone()).unwrap_or_default();
        let mut row = new_row();
        let name_id = id();
        if let (Some(d), Some(level), Some(key)) = (details, t.rows.first(), outer_key) {
            d.group(outer_group, &[level.axis.path.as_str()], &[]);
            d.values(
                name_id,
                vec![crate::details::FieldValue {
                    path: level.axis.path.clone(),
                    title: level.axis.title.clone(),
                    value: key.value.clone(),
                    text: key.text.clone(),
                    kind: crate::details::FieldKind::Group,
                }],
                &[outer_group],
            );
        }
        put(&mut row, &mut texts, 0, &name, &group, name_id, false);
        let outer_came = cells(ex, &mut row, &mut texts, set, None, name_id)?;
        sheet.rows.insert(r, row);
        r += 1;
        if let Some(inner) = t.rows.get(1) {
            let inner_grouping = id();
            if let Some(d) = details {
                d.group(inner_grouping, &[inner.axis.path.as_str()], &[name_id]);
            }
            let mut inner_groups: Vec<(usize, Vec<usize>, usize)> = Vec::new();
            let mut inner_pos: Vec<Option<usize>> = vec![None; c.keys.get(1).map_or(0, Vec::len)];
            for (pos_in_set, &i) in set.iter().enumerate() {
                let Some(&ik) = c.recs.get(i).and_then(|rec| rec.keys.get(1)) else {
                    continue;
                };
                let keep = c.keys.get(1).and_then(|l| l.get(ik)).is_some_and(|key| {
                    !inner.not_empty || !matches!(key.value, Value::Null | Value::Undefined)
                });
                if !keep {
                    continue;
                }
                match inner_pos.get(ik).copied().flatten() {
                    Some(gi) => {
                        if let Some(g) = inner_groups.get_mut(gi) {
                            g.1.push(i);
                        }
                    }
                    None => {
                        let gi = inner_groups.len();
                        if let Some(slot) = inner_pos.get_mut(ik) {
                            *slot = Some(gi);
                        }
                        inner_groups.push((ik, vec![i], pos_in_set));
                    }
                }
            }
            if !inner_groups.is_empty() {
                sort_inner_groups(ex, c, inner, &mut inner_groups)?;
                let mut dim_slots = if is_period_inner {
                    init_dim_slots(ex, c, set, ncol_axis, &bg)?
                } else {
                    Vec::new()
                };
                let vg_begin = r;
                for (ik, inner_set, _) in inner_groups {
                    let inner_item = id();
                    let inner_key = c.keys.get(1).and_then(|l| l.get(ik));
                    let iname = inner_key.map(|key| key.text.clone()).unwrap_or_default();
                    let mut irow = new_row();
                    let iname_id = id();
                    if let (Some(d), Some(key)) = (details, inner_key) {
                        let value = crate::details::FieldValue {
                            path: inner.axis.path.clone(),
                            title: inner.axis.title.clone(),
                            value: key.value.clone(),
                            text: key.text.clone(),
                            kind: crate::details::FieldKind::Group,
                        };
                        let first = inner_set.first().and_then(|&i| c.recs.get(i));
                        let record = record_fields(ex, t, &inner.axis.path, value.clone(), first)?;
                        d.values(inner_item, record, &[inner_grouping]);
                        d.values(iname_id, vec![value], &[inner_item]);
                    }
                    put(
                        &mut irow,
                        &mut texts,
                        0,
                        &iname,
                        &inner_group,
                        iname_id,
                        false,
                    );
                    let mut came: Vec<usize> = Vec::new();
                    for &i in &inner_set {
                        if let Some(ck) = c.recs.get(i).and_then(|rec| rec.keys.get(ncol_axis))
                            && !came.contains(ck)
                        {
                            came.push(*ck);
                        }
                    }
                    let mut carried: Vec<(usize, Vec<Option<Value>>)> = Vec::new();
                    if is_period_inner {
                        for &ck in &outer_came {
                            if came.contains(&ck) {
                                continue;
                            }
                            let mut sums: Vec<Option<Value>> = vec![None; bg.count()];
                            for slot in &dim_slots {
                                if slot.col != ck {
                                    continue;
                                }
                                for (gi, rv) in slot.running.iter().enumerate() {
                                    if let Some(v) = rv
                                        && let Some(acc) = sums.get_mut(gi)
                                    {
                                        add(ex, acc, v)?;
                                    }
                                }
                            }
                            for acc in &mut sums {
                                *acc = non_zero(acc.as_ref());
                            }
                            if sums.iter().any(Option::is_some) {
                                came.push(ck);
                                carried.push((ck, sums));
                            }
                        }
                    }
                    let (ids, total_ids) = cell_ids(&came, true);
                    for (j, &ck) in col_order.iter().enumerate() {
                        let in_col: Vec<usize> = inner_set
                            .iter()
                            .copied()
                            .filter(|&i| {
                                c.recs.get(i).and_then(|rec| rec.keys.get(ncol_axis)) == Some(&ck)
                            })
                            .collect();
                        if !in_col.is_empty() {
                            let mut moved: Vec<(usize, usize)> = Vec::new();
                            if is_period_inner {
                                for &i in &in_col {
                                    let Some(rec) = c.recs.get(i) else { continue };
                                    let Some(si) = dim_slots.iter().position(|sl| {
                                        sl.col == ck
                                            && sl.dims.len() == rec.dims.len()
                                            && sl
                                                .dims
                                                .iter()
                                                .zip(&rec.dims)
                                                .all(|(x, y)| crate::table::same_group(x, y))
                                    }) else {
                                        continue;
                                    };
                                    match moved.iter().position(|(s, _)| *s == si) {
                                        None => moved.push((si, i)),
                                        Some(at) => {
                                            if let Some((_, last)) = moved.get_mut(at)
                                                && let Some(q) = c.recs.get(*last)
                                                && !earlier(ex, rec, q)?
                                            {
                                                *last = i;
                                            }
                                        }
                                    }
                                }
                            }
                            for (n, res) in t.res.iter().enumerate() {
                                let col = col_at(j) + n;
                                let cid = ids.get(j).and_then(|s| s.get(n)).copied().flatten();
                                let mut v = value(ex, c, res.agg, res.fun, n, &in_col)?;
                                if is_period_inner
                                    && matches!(res.agg, Agg::Opening | Agg::Closing)
                                    && let Some(gi) = bg.res_group.get(n).copied().flatten()
                                {
                                    for (si, slot) in dim_slots.iter().enumerate() {
                                        if slot.col == ck
                                            && !moved.iter().any(|(ms, _)| *ms == si)
                                            && let Some(rv) =
                                                slot.running.get(gi).and_then(Option::as_ref)
                                        {
                                            add(ex, &mut v, rv)?;
                                        }
                                    }
                                }
                                let scale = c.scales.get(n).copied().unwrap_or(0);
                                let text = match &v {
                                    Some(v) => resource_text(ex, v, number(scale).as_deref())?,
                                    None => String::new(),
                                };
                                if let Some(v) = &v {
                                    resource_details(cid, n, v, &text, inner_item, Some(j));
                                }
                                if let Some(f) = inner_filled.get(n) {
                                    put(&mut irow, &mut texts, col, &text, f, cid, false);
                                }
                            }
                            for (si, last_rec) in moved {
                                if let Some(rec) = c.recs.get(last_rec)
                                    && let Some(slot) = dim_slots.get_mut(si)
                                {
                                    for (gi, ci) in bg.close_res.iter().enumerate() {
                                        if let Some(ci) = ci
                                            && let Some(rslot) = slot.running.get_mut(gi)
                                        {
                                            *rslot = non_zero(rec.vals.get(*ci));
                                        }
                                    }
                                }
                            }
                        } else if let Some((_, sums)) = carried.iter().find(|(c_ck, _)| *c_ck == ck)
                        {
                            for (n, res) in t.res.iter().enumerate() {
                                let col = col_at(j) + n;
                                let cid = ids.get(j).and_then(|s| s.get(n)).copied().flatten();
                                let val = if matches!(res.agg, Agg::Opening | Agg::Closing) {
                                    bg.res_group
                                        .get(n)
                                        .copied()
                                        .flatten()
                                        .and_then(|gi| sums.get(gi).and_then(Option::as_ref))
                                } else {
                                    None
                                };
                                match val {
                                    Some(v) => {
                                        let scale = c.scales.get(n).copied().unwrap_or(0);
                                        let text = resource_text(ex, v, number(scale).as_deref())?;
                                        resource_details(cid, n, v, &text, inner_item, Some(j));
                                        if let Some(f) = inner_filled.get(n) {
                                            put(&mut irow, &mut texts, col, &text, f, cid, false);
                                        }
                                    }
                                    None => {
                                        if let Some(f) = inner_empty.get(n) {
                                            put(&mut irow, &mut texts, col, "", f, cid, false);
                                        }
                                    }
                                }
                            }
                        } else {
                            for n in 0..nres {
                                let col = col_at(j) + n;
                                let cid = ids.get(j).and_then(|s| s.get(n)).copied().flatten();
                                if let Some(f) = inner_empty.get(n) {
                                    put(&mut irow, &mut texts, col, "", f, cid, false);
                                }
                            }
                        }
                    }
                    total_cells(
                        ex,
                        &mut irow,
                        &mut texts,
                        &inner_set,
                        &total_ids,
                        (&inner_filled, &inner_empty),
                        inner_item,
                    )?;
                    sheet.rows.insert(r, irow);
                    r += 1;
                }
                let vg_end = r - 1;
                if vg_begin == vg_end {
                    vgs.push(format!("<vg><b>{vg_begin}</b><g>Begin</g></vg>"));
                } else {
                    vgs.push(format!(
                        "<vg><b>{vg_begin}</b><e>{vg_end}</e><g>Begin</g></vg>"
                    ));
                }
            }
        }
    }
    if t.row_totals.after {
        let mut row = new_row();
        put(&mut row, &mut texts, 0, "Итого", &total_label, None, false);
        cells(ex, &mut row, &mut texts, &all, Some(&came_all), None)?;
        sheet.rows.insert(r, row);
        r += 1;
    }
    sheet.height = r;
    let mut set = ColumnSet {
        id: table_id,
        size: u32::try_from(width).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for (i, list) in texts.iter().enumerate() {
        set.items.insert(
            u32::try_from(i).unwrap_or(u32::MAX),
            width_format(width_of(list)),
        );
    }
    sheet.columns.push(set);
    if !vgs.is_empty() {
        sheet
            .other
            .push(("vgLevels".to_string(), "<vgLevels>1</vgLevels>".to_string()));
        for vg in vgs {
            sheet.other.push(("vg".to_string(), vg));
        }
    }
    let fixed_col_row = if top > 0 {
        format!("<fixedColumnRow>{top}</fixedColumnRow>")
    } else {
        String::new()
    };
    sheet.other.push((
        "viewSettings".to_string(),
        format!(
            "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
<fixedColumn>1</fixedColumn>{fixed_col_row}<fixedRow>{}</fixedRow>\
<fixationPointColumn>0</fixationPointColumn>\
<fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
<topFixationPointRow>0</topFixationPointRow><screenBeginPointColumn>0</screenBeginPointColumn>\
<screenBeginPointRow>0</screenBeginPointRow><showNamedRowsAndColumns>false</showNamedRowsAndColumns>\
<showNamedRowsAndColumnsText>false</showNamedRowsAndColumnsText><currentLanguage/>\
<showComments>false</showComments></viewSettings>",
            top + 2
        ),
    ));
    sheet.other.push((
        "savedPicturesDensity".to_string(),
        "<savedPicturesDensity>High</savedPicturesDensity>".to_string(),
    ));
    if !sheet_doc::set_sheet(doc, sheet) {
        return Err(no("вывод таблицы не в табличный документ"));
    }
    Ok(())
}
