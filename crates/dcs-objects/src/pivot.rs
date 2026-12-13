use crate::compose::{
    OrderItem, Plan, Resource, Selection, SetField, elements, enum_name, fold, get, is, items_of,
    no, order_items_of, resource_of, selected_kind, skipped, used,
};
use crate::field::{Kind, path_of};
use crate::table::{
    Axis, Key, KeyIndex, Look, add, columns_id, format_of, fraction_digits, group_path,
    number_text, read_sel, result_column_indices, sorted, title_of, used_items, width_format,
    width_of,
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
pub(crate) struct Level {
    pub axis: Axis,
    pub not_empty: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct PivotPlan {
    pub rows: Vec<Level>,
    pub col: Axis,
    pub res: Vec<(usize, String, Agg)>,
    pub dims: Vec<String>,
    pub periods: Vec<String>,
}

pub(crate) fn applies(
    ex: &mut Execution,
    item: &Value,
    totals: &[(String, String)],
    top_selection: &[String],
) -> CallResult<bool> {
    let rows = used_items(ex, item, "Строки")?;
    let nested = match rows.as_slice() {
        [r] => !items_of(ex, r, "Структура")?.is_empty(),
        _ => false,
    };
    let resources = top_selection
        .iter()
        .filter(|p| totals.iter().any(|(t, _)| fold(t) == fold(p)))
        .count();
    Ok(nested || resources > 1)
}

fn field_title(f: &SetField) -> String {
    if !f.title.is_empty() {
        return f.title.clone();
    }
    for (suffix, t) in [
        ("НачальныйОстаток", "Начальный остаток"),
        ("КонечныйОстаток", "Конечный остаток"),
    ] {
        if let Some(base) = f.path.strip_suffix(suffix)
            && !base.is_empty()
        {
            return format!("{} {t}", crate::quick::title_of_name(base));
        }
    }
    title_of(f)
}

fn group_output(ex: &mut Execution, g: &Value) -> CallResult<Option<&'static str>> {
    let mut totals = None;
    for p in elements(ex, g, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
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
    for o in order_items_of(ex, g, "Порядок")? {
        match o {
            OrderItem::Auto => {}
            OrderItem::Field(p, false)
                if fold(&p) == fold(&path) || periods.iter().any(|x| fold(x) == fold(&p)) => {}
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
    totals: &[(String, String)],
    resources: &mut Vec<Resource>,
    top_selection: &[String],
    top_order: &[OrderItem],
) -> CallResult<PivotPlan> {
    skipped(item)?;
    if !top_order.is_empty() {
        return Err(no("порядок настроек над таблицей ресурсов"));
    }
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
    if col_totals != Some("None") {
        return Err(no("колонка общих итогов таблицы ресурсов"));
    }
    let (outer, outer_totals) = level(ex, row, fields, &periods)?;
    if outer_totals.is_some() || outer.not_empty {
        return Err(no("параметры или отбор внешней группировки строк"));
    }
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
    let mut res = Vec::new();
    for path in top_selection {
        if groups.iter().any(|g| fold(g) == fold(path)) {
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
        res.push((i, field_title(f), agg));
    }
    if res.is_empty() {
        return Err(no("таблица без ресурсов"));
    }
    if res.iter().any(|(_, _, a)| *a != Agg::Sum) && periods.is_empty() {
        return Err(no("остатки без поля периода"));
    }
    Ok(PivotPlan {
        rows: levels,
        col: col_level.axis,
        res,
        dims,
        periods,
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
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, t: &PivotPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let mut scales = Vec::new();
    for (i, _, _) in &t.res {
        let path = plan
            .resources
            .get(*i)
            .map(|r| r.path.clone())
            .unwrap_or_default();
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
        .map(|(i, _, _)| {
            let path = plan
                .resources
                .get(*i)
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
    let mut order = Vec::new();
    for (axis, list) in axes.iter().zip(&keys) {
        order.push(sorted(ex, list, axis)?);
    }
    Ok(Computed {
        keys,
        order,
        recs,
        scales,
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
    k: usize,
    set: &[usize],
) -> CallResult<Option<Value>> {
    let mut out: Option<Value> = None;
    match agg {
        Agg::Sum => {
            for i in set {
                if let Some(v) = c.recs.get(*i).and_then(|r| r.vals.get(k))
                    && !matches!(v, Value::Null | Value::Undefined)
                {
                    add(ex, &mut out, v)?;
                }
            }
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
                            .all(|(x, y)| bsl_vm::ops::equal(x, y))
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

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    t: &PivotPlan,
    c: &Computed,
    param: &str,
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
        indent: true,
        ..Look::default()
    });
    let empty: Vec<Rc<Format>> = c
        .scales
        .iter()
        .map(|s| {
            format_of(&Look {
                small: true,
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
                small: true,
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
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(width_format(72)),
        ..Sheet::default()
    };
    crate::output::params_block(ex, &mut sheet, param)?;
    let table_id = columns_id(ex)?;
    let width = 1 + ncols * nres;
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
        columns_id: Some(table_id.clone()),
        ..Row::default()
    };
    let _table = id();
    let mut header_ids = Vec::with_capacity(ncols);
    for _ in 0..ncols {
        let _group = id();
        header_ids.push(id());
    }
    let top = 3u32;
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
    for (j, &k) in col_order.iter().enumerate() {
        let text = c
            .keys
            .get(ncol_axis)
            .and_then(|l| l.get(k))
            .map(|k| k.text.clone())
            .unwrap_or_default();
        let first = 1 + j * nres;
        put(
            &mut h1,
            &mut texts,
            first,
            &text,
            &header,
            header_ids.get(j).copied().flatten(),
            false,
        );
        if nres > 1 {
            sheet.merges.push(Merge {
                row: Some(top),
                col: Some(u32::try_from(first).unwrap_or(u32::MAX)),
                width: u32::try_from(nres - 1).unwrap_or(u32::MAX),
                height: 0,
            });
        }
        for (r, (_, title, _)) in t.res.iter().enumerate() {
            put(&mut h2, &mut texts, first + r, title, &header, None, true);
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
    let mut came_all: Vec<usize> = Vec::new();
    let cells = |ex: &mut Execution,
                 row: &mut Row,
                 texts: &mut Vec<Vec<(String, bool, bool)>>,
                 set: &[usize],
                 total: Option<&[usize]>|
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
        let mut ids: Vec<Vec<Option<u32>>> = vec![vec![None; nres]; ncols];
        for k in &came {
            if let Some(j) = col_order.iter().position(|x| x == k)
                && let Some(slot) = ids.get_mut(j)
            {
                for s in slot.iter_mut() {
                    *s = id();
                }
            }
        }
        if !total {
            for (j, slot) in ids.iter_mut().enumerate() {
                let has = col_order.get(j).is_some_and(|k| came.contains(k));
                if !has {
                    for s in slot.iter_mut() {
                        *s = id();
                    }
                }
            }
        }
        for (j, k) in col_order.iter().enumerate() {
            let in_col: Vec<usize> = set
                .iter()
                .copied()
                .filter(|&i| c.recs.get(i).and_then(|r| r.keys.get(ncol_axis)) == Some(k))
                .collect();
            for (n, (_, _, agg)) in t.res.iter().enumerate() {
                let col = 1 + j * nres + n;
                let cid = ids.get(j).and_then(|s| s.get(n)).copied().flatten();
                if in_col.is_empty() {
                    if let Some(f) = empty.get(n) {
                        put(row, texts, col, "", f, cid, false);
                    }
                    continue;
                }
                let v = value(ex, c, *agg, n, &in_col)?;
                let scale = c.scales.get(n).copied().unwrap_or(0);
                let text = match &v {
                    Some(v) => number_text(ex, v, number(scale).as_deref())?,
                    None => String::new(),
                };
                let f = if total {
                    total_value.get(n)
                } else {
                    filled.get(n)
                };
                if let Some(f) = f {
                    put(row, texts, col, &text, f, cid, false);
                }
            }
        }
        Ok(came)
    };
    let all: Vec<usize> = (0..c.recs.len()).collect();
    for &k in &outer_order {
        let set: Vec<usize> = all
            .iter()
            .copied()
            .filter(|&i| c.recs.get(i).and_then(|r| r.keys.first()) == Some(&k))
            .collect();
        if let Some(inner) = t.rows.get(1) {
            let shown = set.iter().any(|&i| {
                c.recs.get(i).and_then(|r| r.keys.get(1)).is_some_and(|ik| {
                    c.keys.get(1).and_then(|l| l.get(*ik)).is_some_and(|key| {
                        !inner.not_empty || !matches!(key.value, Value::Null | Value::Undefined)
                    })
                })
            });
            if shown {
                return Err(no("вывод строк вложенной группировки таблицы"));
            }
        }
        let _group = id();
        if t.rows.len() > 1 {
            let _inner = id();
        }
        let name = c
            .keys
            .first()
            .and_then(|l| l.get(k))
            .map(|k| k.text.clone())
            .unwrap_or_default();
        let mut row = new_row();
        put(&mut row, &mut texts, 0, &name, &group, id(), false);
        for k in cells(ex, &mut row, &mut texts, &set, None)? {
            if !came_all.contains(&k) {
                came_all.push(k);
            }
        }
        sheet.rows.insert(r, row);
        r += 1;
    }
    let mut row = new_row();
    put(&mut row, &mut texts, 0, "Итого", &total_label, None, false);
    let _total = id();
    cells(ex, &mut row, &mut texts, &all, Some(&came_all))?;
    sheet.rows.insert(r, row);
    sheet.height = r + 1;
    let mut set = ColumnSet {
        id: Some(table_id),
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
    sheet
        .other
        .push(("vgLevels".to_string(), "<vgLevels>1</vgLevels>".to_string()));
    sheet.other.push((
        "vg".to_string(),
        "<vg><b>1</b><g>Begin</g></vg>".to_string(),
    ));
    sheet.other.push((
        "viewSettings".to_string(),
        format!(
            "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
<fixedColumn>1</fixedColumn><fixedColumnRow>{top}</fixedColumnRow><fixedRow>{}</fixedRow>\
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
