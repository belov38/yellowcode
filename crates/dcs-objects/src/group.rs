use std::rc::Rc;

use bsl_prim::Number;
use bsl_vm::{Arg, CallResult, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Sheet};

use crate::compose::{
    OrderItem, Plan, Resource, Selection, SetField, elements, enum_name, fold, get, is, items_of,
    no, order_items_of, resource_of, selected_kind, skipped, used,
};
use crate::field::{Kind, path_of};
use crate::table::{Look, filter_lines, format_of, fraction_digits, number_text, width_format};
use crate::widths::{Face, text_width, title_width};

#[derive(Clone, Debug)]
pub(crate) struct GroupColumn {
    pub path: String,
    pub title: String,
    pub presentation: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct GroupPlan {
    pub group: GroupColumn,
    pub group_desc: bool,
    pub details: Vec<GroupColumn>,
    pub resources: Vec<GroupColumn>,
    pub detail_order: Vec<(usize, bool)>,
}

pub(crate) struct DetailRow {
    pub details: Vec<String>,
    pub resources: Vec<String>,
}

pub(crate) struct GroupBucket {
    pub text: String,
    pub totals: Vec<String>,
    pub rows: Vec<DetailRow>,
}

pub(crate) struct Computed {
    pub groups: Vec<GroupBucket>,
    pub grand_totals: Vec<String>,
    pub detail_is_num: Vec<bool>,
}

pub(crate) fn is_grouped_detail(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionGroup") {
        return Ok(false);
    }
    let mut active_fields = 0usize;
    for g in elements(ex, item, "ПоляГруппировки")? {
        if !used(ex, &g)? {
            continue;
        }
        if !is(&g, "DataCompositionGroupField") {
            return Ok(false);
        }
        if enum_name(&get(ex, &g, "ТипГруппировки")?) != Some("Items") {
            return Ok(false);
        }
        active_fields += 1;
    }
    if active_fields != 1 {
        return Ok(false);
    }
    let children: Vec<Value> = items_of(ex, item, "Структура")?
        .into_iter()
        .filter(|c| used(ex, c).unwrap_or(false))
        .collect();
    if children.len() != 1 {
        return Ok(false);
    }
    let Some(child) = children.first() else {
        return Ok(false);
    };
    crate::detail::is_detail(ex, child)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    ex: &mut Execution,
    item: &Value,
    fields: &[SetField],
    totals: &[(String, String)],
    resources: &mut Vec<Resource>,
    top_selection: &[String],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    skipped(item)?;
    let mut group_path = None;
    for g in elements(ex, item, "ПоляГруппировки")? {
        if !used(ex, &g)? {
            continue;
        }
        if let Some(p) = path_of(&get(ex, &g, "Поле")?, Kind::Field) {
            group_path = Some(p);
        }
    }
    let Some(group_path) = group_path else {
        return Err(no("группировка без поля группировки"));
    };
    let group_field = fields
        .iter()
        .find(|f| fold(&f.path) == fold(&group_path))
        .ok_or_else(|| no(&format!("поле группировки {group_path} вне набора")))?;
    if !matches!(selected_kind(ex, item)?, Selection::Auto | Selection::Empty) {
        return Err(no("выбор группировки"));
    }

    let children: Vec<Value> = items_of(ex, item, "Структура")?
        .into_iter()
        .filter(|c| used(ex, c).unwrap_or(false))
        .collect();
    let Some(child) = children.first() else {
        return Err(no("группировка без детальных записей"));
    };
    skipped(child)?;
    if !items_of(ex, child, "Структура")?.is_empty() {
        return Err(no("вложенная структура детальных записей"));
    }

    let mut details = Vec::new();
    let mut res_cols = Vec::new();
    for path in top_selection {
        if fold(path) == fold(&group_field.path) {
            continue;
        }
        let f = fields
            .iter()
            .find(|sf| fold(&sf.path) == fold(path))
            .ok_or_else(|| no(&format!("поле выборки {path} вне набора")))?;
        let is_resource = totals.iter().any(|(tp, _)| fold(tp) == fold(&f.path));
        if is_resource {
            let _ = resource_of(resources, totals, fields, &f.path)?;
            res_cols.push(GroupColumn {
                path: f.path.clone(),
                title: crate::table::title_of(f),
                presentation: None,
            });
        } else {
            details.push(GroupColumn {
                path: f.path.clone(),
                title: crate::table::title_of(f),
                presentation: None,
            });
        }
    }

    let mut group_desc = false;
    let mut detail_order = Vec::new();
    let mut all_order = Vec::new();
    for o in order_items_of(ex, item, "Порядок")? {
        match o {
            OrderItem::Auto => all_order.extend(top_order.iter().cloned()),
            OrderItem::Field(p, d) => all_order.push(OrderItem::Field(p, d)),
        }
    }
    if all_order.is_empty() {
        all_order.extend(top_order.iter().cloned());
    }
    for o in &all_order {
        if let OrderItem::Field(p, desc) = o {
            if fold(p) == fold(&group_field.path) {
                group_desc = *desc;
            } else if let Some(idx) = details.iter().position(|c| fold(&c.path) == fold(p))
                && !detail_order.iter().any(|(i, _)| *i == idx)
            {
                detail_order.push((idx, *desc));
            }
        }
    }

    Ok(GroupPlan {
        group: GroupColumn {
            path: group_field.path.clone(),
            title: crate::table::title_of(group_field),
            presentation: None,
        },
        group_desc,
        details,
        resources: res_cols,
        detail_order,
    })
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, gp: &GroupPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let columns = get(ex, &result, "Колонки")?;

    let mut detail_scales = Vec::with_capacity(gp.details.len());
    for c in &gp.details {
        detail_scales.push(column_scale(ex, &result, &columns, &c.path)?);
    }
    let mut res_scales = Vec::with_capacity(gp.resources.len());
    for c in &gp.resources {
        res_scales.push(column_scale(ex, &result, &columns, &c.path)?.unwrap_or(2));
    }

    struct RawBucket {
        text: String,
        totals: Vec<Number>,
        rows: Vec<(Vec<String>, Vec<String>)>,
    }

    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut buckets: Vec<RawBucket> = Vec::new();
    let mut grand_totals = vec![Number::from(0); gp.resources.len()];

    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let gv = ex.get_member(
            &sel,
            gp.group.presentation.as_deref().unwrap_or(&gp.group.path),
        )?;
        let gtext = ex.present(&gv)?.to_string_lossy();

        let mut det_texts = Vec::with_capacity(gp.details.len());
        for (c, scale) in gp.details.iter().zip(&detail_scales) {
            let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.path))?;
            det_texts.push(format_value(ex, &v, *scale)?);
        }

        let mut res_nums = Vec::with_capacity(gp.resources.len());
        let mut res_texts = Vec::with_capacity(gp.resources.len());
        for (c, &scale) in gp.resources.iter().zip(&res_scales) {
            let v = ex.get_member(&sel, &c.path)?;
            let n = match &v {
                Value::Number(num) => num.clone(),
                _ => Number::from(0),
            };
            res_nums.push(n);
            res_texts.push(format_value(ex, &v, Some(scale))?);
        }

        for (gt, n) in grand_totals.iter_mut().zip(&res_nums) {
            *gt = gt.add(n);
        }

        if let Some(b) = buckets.iter_mut().find(|b| b.text == gtext) {
            for (bt, n) in b.totals.iter_mut().zip(&res_nums) {
                *bt = bt.add(n);
            }
            b.rows.push((det_texts, res_texts));
        } else {
            buckets.push(RawBucket {
                text: gtext,
                totals: res_nums,
                rows: vec![(det_texts, res_texts)],
            });
        }
    }

    buckets.sort_by(|a, b| {
        let ord = a.text.cmp(&b.text);
        if gp.group_desc { ord.reverse() } else { ord }
    });

    let mut groups = Vec::with_capacity(buckets.len());
    for mut b in buckets {
        if !gp.detail_order.is_empty() {
            b.rows.sort_by(|a, c| {
                for &(idx, desc) in &gp.detail_order {
                    let av = a.0.get(idx).map(String::as_str).unwrap_or("");
                    let cv = c.0.get(idx).map(String::as_str).unwrap_or("");
                    let ord = av.cmp(cv);
                    if ord != std::cmp::Ordering::Equal {
                        return if desc { ord.reverse() } else { ord };
                    }
                }
                std::cmp::Ordering::Equal
            });
        }
        let mut totals = Vec::with_capacity(b.totals.len());
        for (n, &scale) in b.totals.iter().zip(&res_scales) {
            totals.push(format_value(ex, &Value::Number(n.clone()), Some(scale))?);
        }
        let rows = b
            .rows
            .into_iter()
            .map(|(details, resources)| DetailRow { details, resources })
            .collect();
        groups.push(GroupBucket {
            text: b.text,
            totals,
            rows,
        });
    }

    let mut grand_texts = Vec::with_capacity(grand_totals.len());
    for (n, &scale) in grand_totals.iter().zip(&res_scales) {
        grand_texts.push(format_value(ex, &Value::Number(n.clone()), Some(scale))?);
    }

    Ok(Computed {
        groups,
        grand_totals: grand_texts,
        detail_is_num: detail_scales.iter().map(|s| s.is_some()).collect(),
    })
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &Plan,
    gp: &GroupPlan,
    c: &Computed,
) -> CallResult<()> {
    let mut sheet = Sheet::default();
    let header_fmt = format_of(&Look {
        font: true,
        placement: Some("Wrap"),
        quick_change: true,
        ..Look::default()
    });
    let group_fmt = format_of(&Look {
        small: true,
        placement: Some("Wrap"),
        indent: Some(0),
        ..Look::default()
    });
    let plain_fmt = format_of(&Look {
        small: true,
        placement: Some("Wrap"),
        indent: Some(0),
        ..Look::default()
    });
    let num_fmt = format_of(&Look {
        small: true,
        right: true,
        placement: Some("Wrap"),
        ..Look::default()
    });
    let total_fmt = format_of(&Look {
        font: true,
        right: true,
        placement: Some("Wrap"),
        ..Look::default()
    });

    let put = |sheet: &mut Sheet, r: u32, col: usize, text: &str, fmt: &Rc<_>| {
        let cell = Cell {
            fmt: Some(Rc::clone(fmt)),
            text: vec![(String::new(), text.to_string())],
            ..Cell::default()
        };
        sheet
            .rows
            .entry(r)
            .or_default()
            .cells
            .insert(u32::try_from(col).unwrap_or(u32::MAX), cell);
    };

    let mut r = 0u32;

    let mut head_lines: Vec<(&str, String)> = Vec::new();
    for (title, val) in &plan.data_params {
        let s = ex.present(val)?.to_string_lossy();
        head_lines.push(("Параметры:", format!("{title}: {s}")));
    }
    for line in filter_lines(ex, &plan.filters)? {
        head_lines.push(("Отбор:", line));
    }
    if !head_lines.is_empty() {
        r += 1;
        for (label, text) in &head_lines {
            put(&mut sheet, r, 0, label, &plain_fmt);
            put(&mut sheet, r, 1, text, &plain_fmt);
            r += 1;
        }
        r += 1;
    }

    let detail_cols = gp.details.len().max(1);
    let total_cols = detail_cols + gp.resources.len();

    put(&mut sheet, r, 0, &gp.group.title, &header_fmt);
    for (j, rc) in gp.resources.iter().enumerate() {
        put(&mut sheet, r, detail_cols + j, &rc.title, &header_fmt);
    }
    r += 1;

    for (i, dc) in gp.details.iter().enumerate() {
        put(&mut sheet, r, i, &dc.title, &header_fmt);
    }
    r += 1;

    for g in &c.groups {
        put(&mut sheet, r, 0, &g.text, &group_fmt);
        for (j, val) in g.totals.iter().enumerate() {
            put(&mut sheet, r, detail_cols + j, val, &num_fmt);
        }
        r += 1;

        for row in &g.rows {
            for (i, val) in row.details.iter().enumerate() {
                let fmt = if c.detail_is_num.get(i).copied().unwrap_or(false) {
                    &num_fmt
                } else {
                    &plain_fmt
                };
                put(&mut sheet, r, i, val, fmt);
            }
            for (j, val) in row.resources.iter().enumerate() {
                put(&mut sheet, r, detail_cols + j, val, &num_fmt);
            }
            r += 1;
        }
    }

    if !gp.resources.is_empty() && !c.groups.is_empty() {
        put(&mut sheet, r, 0, "Итого", &total_fmt);
        for (j, val) in c.grand_totals.iter().enumerate() {
            put(&mut sheet, r, detail_cols + j, val, &total_fmt);
        }
        r += 1;
    }

    sheet.height = r;
    let mut columns = ColumnSet {
        size: u32::try_from(total_cols).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for col_idx in 0..total_cols {
        let title = if col_idx == 0 {
            gp.group.title.as_str()
        } else if col_idx < gp.details.len() {
            gp.details
                .get(col_idx)
                .map(|d| d.title.as_str())
                .unwrap_or("")
        } else {
            gp.resources
                .get(col_idx - detail_cols)
                .map(|rc| rc.title.as_str())
                .unwrap_or("")
        };
        let mut w = title_width(Face::Arial10, title);
        for row in sheet.rows.values() {
            if let Some(cell) = row.cells.get(&(col_idx as u32))
                && let Some((_, t)) = cell.text.first()
            {
                w = w.max(text_width(Face::Arial8, t));
            }
        }
        columns.items.insert(
            u32::try_from(col_idx).unwrap_or(u32::MAX),
            width_format(w.max(60)),
        );
    }
    sheet.columns.push(columns);

    if !sheet_doc::set_sheet(doc, sheet) {
        return Err(no("Вывести: не ТабличныйДокумент"));
    }
    Ok(())
}

fn column_scale(
    ex: &mut Execution,
    result: &Value,
    columns: &Value,
    path: &str,
) -> CallResult<Option<u32>> {
    let col = ex.call_method(columns, "Найти", &mut [Arg::Val(Value::from(path))], true)?;
    if matches!(col, Value::Undefined) {
        return Ok(None);
    }
    let td = get(ex, &col, "ТипЗначения")?;
    let types = bsl_stdlib::type_description_of(&td)
        .map(|t| t.types().to_vec())
        .unwrap_or_default();
    if types.contains(&bsl_vm::TypeId::NUMBER) {
        Ok(Some(fraction_digits(ex, result, path)?))
    } else {
        Ok(None)
    }
}

fn format_value(ex: &mut Execution, v: &Value, scale: Option<u32>) -> CallResult<String> {
    match scale {
        Some(s) if matches!(v, Value::Number(_)) => {
            let f = (s > 0).then(|| format!("ЧДЦ={s}"));
            number_text(ex, v, f.as_deref())
        }
        _ => Ok(ex.present(v)?.to_string_lossy()),
    }
}
