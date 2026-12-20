use std::rc::Rc;

use crate::aggregate::{Acc, Agg};
use bsl_vm::{Arg, CallResult, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Merge, Sheet};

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
pub(crate) struct Level {
    pub fields: Vec<GroupColumn>,
    pub desc: Vec<bool>,
    pub joined: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct GroupPlan {
    pub levels: Vec<Level>,
    pub details: Option<Vec<GroupColumn>>,
    pub resources: Vec<GroupColumn>,
    pub aggs: Vec<Agg>,
    pub detail_order: Vec<(usize, bool)>,
    pub table: bool,
}

impl GroupPlan {
    pub(crate) fn columns_mut(&mut self) -> impl Iterator<Item = &mut GroupColumn> {
        self.levels
            .iter_mut()
            .flat_map(|l| l.fields.iter_mut())
            .chain(self.details.iter_mut().flatten())
    }

    pub(crate) fn paths(&self) -> Vec<String> {
        self.levels
            .iter()
            .flat_map(|l| l.fields.iter())
            .chain(self.details.iter().flatten())
            .map(|c| c.path.clone())
            .collect()
    }
}

pub(crate) struct DetailRow {
    pub details: Vec<String>,
    pub resources: Vec<String>,
}

pub(crate) struct GroupNode {
    pub texts: Vec<String>,
    pub totals: Vec<String>,
    pub children: Vec<GroupNode>,
    pub rows: Vec<DetailRow>,
}

pub(crate) struct Computed {
    pub groups: Vec<GroupNode>,
    pub grand_totals: Vec<String>,
    pub detail_is_num: Vec<bool>,
    pub level_is_num: Vec<Vec<bool>>,
}

pub(crate) fn is_group_tree(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionGroup") {
        return Ok(false);
    }
    for g in elements(ex, item, "ПоляГруппировки")? {
        if used(ex, &g)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn is_rows_table(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionTable") || !items_of(ex, item, "Колонки")?.is_empty() {
        return Ok(false);
    }
    let rows = items_of(ex, item, "Строки")?;
    let [row] = rows.as_slice() else {
        return Ok(false);
    };
    if !used(ex, row)? {
        return Ok(false);
    }
    for g in elements(ex, row, "ПоляГруппировки")? {
        if used(ex, &g)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_detail_group(ex: &mut Execution, item: &Value, table: bool) -> CallResult<bool> {
    if table {
        if !is(item, "DataCompositionTableGroup") {
            return Ok(false);
        }
        for g in elements(ex, item, "ПоляГруппировки")? {
            if used(ex, &g)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    crate::detail::is_detail(ex, item)
}

fn level_selection(ex: &mut Execution, item: &Value, cols: &[GroupColumn]) -> CallResult<bool> {
    let mut auto = false;
    let mut joined = false;
    for s in elements(ex, item, "Выбор")? {
        if !used(ex, &s)? {
            continue;
        }
        if is(&s, "DataCompositionAutoSelectedField") {
            auto = true;
            continue;
        }
        if !is(&s, "DataCompositionSelectedFieldGroup") {
            return Err(no("выбор группировки"));
        }
        let title = get(ex, &s, "Заголовок")?;
        if !ex.present(&title)?.to_string_lossy().is_empty() {
            return Err(no("папка выбора группировки с заголовком"));
        }
        let mut paths = Vec::new();
        for f in items_of(ex, &s, "Элементы")? {
            if !used(ex, &f)? {
                continue;
            }
            if !is(&f, "DataCompositionSelectedField") {
                return Err(no("папка выбора группировки не из полей"));
            }
            paths.push(path_of(&get(ex, &f, "Поле")?, Kind::Field).unwrap_or_default());
        }
        let of_level = |p: &String| cols.iter().any(|c| fold(&c.path) == fold(p));
        if !paths.iter().all(of_level) {
            return Err(no("папка выбора группировки не из её полей"));
        }
        match enum_name(&get(ex, &s, "Расположение")?) {
            Some("Auto") => {}
            Some("Together") => {
                let same = paths.len() == cols.len()
                    && paths
                        .iter()
                        .zip(cols)
                        .all(|(p, c)| fold(p) == fold(&c.path));
                if !same || joined {
                    return Err(no("папка Вместе выбора группировки не из всех её полей"));
                }
                joined = true;
            }
            other => return Err(no(&format!("папка выбора группировки {other:?}"))),
        }
    }
    if !auto {
        return Err(no("выбор группировки без автополя"));
    }
    Ok(joined)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_table(
    ex: &mut Execution,
    table: &Value,
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[String],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    skipped(table)?;
    if !matches!(
        selected_kind(ex, table)?,
        Selection::Auto | Selection::Empty
    ) {
        return Err(no("выбор таблицы строк"));
    }
    for p in elements(ex, table, "ПараметрыВывода")? {
        if used(ex, &p)? {
            return Err(no("параметры вывода таблицы строк"));
        }
    }
    for a in elements(ex, table, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление таблицы строк"));
        }
    }
    let rows = items_of(ex, table, "Строки")?;
    let [row] = rows.as_slice() else {
        return Err(no("таблица не из одной группировки строк"));
    };
    let gp = plan_of(
        ex,
        row,
        true,
        fields,
        totals,
        resources,
        top_selection,
        top_order,
    )?;
    let header_rows =
        gp.levels.len() + usize::from(gp.details.as_ref().is_some_and(|d| !d.is_empty()));
    if header_rows < 2 && !gp.resources.is_empty() {
        return Err(no("таблица строк с одной строкой шапки и ресурсами"));
    }
    Ok(gp)
}

fn children(ex: &mut Execution, item: &Value) -> CallResult<Vec<Value>> {
    let mut out = Vec::new();
    for c in items_of(ex, item, "Структура")? {
        if used(ex, &c)? {
            out.push(c);
        }
    }
    Ok(out)
}

fn plain_level(ex: &mut Execution, item: &Value, what: &str) -> CallResult<()> {
    if !matches!(selected_kind(ex, item)?, Selection::Auto | Selection::Empty) {
        return Err(no(&format!("выбор {what}")));
    }
    plain_rest(ex, item, what)
}

fn plain_rest(ex: &mut Execution, item: &Value, what: &str) -> CallResult<()> {
    skipped(item)?;
    for f in elements(ex, item, "Отбор")? {
        if used(ex, &f)? {
            return Err(no(&format!("отбор {what}")));
        }
    }
    for p in elements(ex, item, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let together = (fold(&name) == fold("РасположениеПолейГруппировки")
            || fold(&name) == fold("GroupFieldsPlacement"))
            && enum_name(&get(ex, &p, "Значение")?) == Some("Together");
        if !together {
            return Err(no(&format!("параметры вывода {what}")));
        }
    }
    for a in elements(ex, item, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no(&format!("условное оформление {what}")));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    ex: &mut Execution,
    item: &Value,
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[String],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    plan_of(
        ex,
        item,
        false,
        fields,
        totals,
        resources,
        top_selection,
        top_order,
    )
}

#[allow(clippy::too_many_arguments)]
fn plan_of(
    ex: &mut Execution,
    item: &Value,
    table: bool,
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[String],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    let field_of = |path: &str, what: &str| {
        fields
            .iter()
            .find(|f| fold(&f.path) == fold(path))
            .ok_or_else(|| no(&format!("{what} {path} вне набора")))
    };
    let mut levels: Vec<(Vec<GroupColumn>, Vec<OrderItem>, bool)> = Vec::new();
    let mut details_item = None;
    let mut cur = item.clone();
    loop {
        plain_rest(ex, &cur, "группировки")?;
        let mut cols = Vec::new();
        for g in elements(ex, &cur, "ПоляГруппировки")? {
            if !used(ex, &g)? {
                continue;
            }
            if !is(&g, "DataCompositionGroupField") {
                return Err(no("поле группировки не поле"));
            }
            if enum_name(&get(ex, &g, "ТипГруппировки")?) != Some("Items") {
                return Err(no("группировка с иерархией"));
            }
            let path = path_of(&get(ex, &g, "Поле")?, Kind::Field).unwrap_or_default();
            let f = field_of(&path, "поле группировки")?;
            cols.push(GroupColumn {
                path: f.path.clone(),
                title: crate::table::title_of(f),
                presentation: None,
            });
        }
        let mut order = Vec::new();
        for o in order_items_of(ex, &cur, "Порядок")? {
            match o {
                OrderItem::Auto => order.extend(top_order.iter().cloned()),
                o => order.push(o),
            }
        }
        if order.is_empty() {
            order.extend(top_order.iter().cloned());
        }
        let joined = match selected_kind(ex, &cur)? {
            Selection::Auto | Selection::Empty => false,
            Selection::Fields => level_selection(ex, &cur, &cols)?,
        };
        levels.push((cols, order, joined));
        let inner = children(ex, &cur)?;
        let next = match inner.as_slice() {
            [] => break,
            [c] => c.clone(),
            _ => return Err(no("несколько элементов структуры группировки")),
        };
        let kind = if table {
            "DataCompositionTableGroup"
        } else {
            "DataCompositionGroup"
        };
        if !is(&next, kind) {
            return Err(no("элемент структуры группировки не группировка"));
        }
        if is_detail_group(ex, &next, table)? {
            plain_level(ex, &next, "детальных записей")?;
            if !children(ex, &next)?.is_empty() {
                return Err(no("вложенная структура детальных записей"));
            }
            details_item = Some(next);
            break;
        }
        cur = next;
    }

    let in_levels = |p: &str| {
        levels
            .iter()
            .any(|(cols, _, _)| cols.iter().any(|c| fold(&c.path) == fold(p)))
    };
    let mut details = Vec::new();
    let mut res_cols = Vec::new();
    let mut aggs = Vec::new();
    for path in top_selection {
        let f = field_of(path, "поле выборки")?;
        if totals.iter().any(|t| fold(&t.path) == fold(&f.path)) {
            let i = resource_of(resources, totals, fields, &f.path)?;
            aggs.push(resources.get(i).map_or(Agg::Sum, |r| r.agg));
            res_cols.push(GroupColumn {
                path: f.path.clone(),
                title: crate::table::title_of(f),
                presentation: None,
            });
        } else if !in_levels(&f.path) {
            details.push(GroupColumn {
                path: f.path.clone(),
                title: crate::table::title_of(f),
                presentation: None,
            });
        }
    }

    let mut detail_order = Vec::new();
    if details_item.is_some()
        && let Some((_, order, _)) = levels.last()
    {
        for o in order {
            if let OrderItem::Field(p, desc) = o
                && let Some(idx) = details.iter().position(|c| fold(&c.path) == fold(p))
                && !detail_order.iter().any(|(i, _)| *i == idx)
            {
                detail_order.push((idx, *desc));
            }
        }
    }
    let levels = levels
        .into_iter()
        .map(|(cols, order, joined)| {
            let desc = cols
                .iter()
                .map(|c| {
                    order
                        .iter()
                        .any(|o| matches!(o, OrderItem::Field(p, true) if fold(p) == fold(&c.path)))
                })
                .collect();
            Level {
                fields: cols,
                desc,
                joined,
            }
        })
        .collect();
    Ok(GroupPlan {
        levels,
        details: details_item.map(|_| details),
        resources: res_cols,
        aggs,
        detail_order,
        table,
    })
}

struct RawNode {
    texts: Vec<String>,
    totals: Vec<Acc>,
    children: Vec<RawNode>,
    rows: Vec<(Vec<String>, Vec<Acc>)>,
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, gp: &GroupPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let columns = get(ex, &result, "Колонки")?;

    let mut level_scales = Vec::with_capacity(gp.levels.len());
    for l in &gp.levels {
        let mut s = Vec::with_capacity(l.fields.len());
        for c in &l.fields {
            s.push(column_scale(ex, &result, &columns, &c.path)?);
        }
        level_scales.push(s);
    }
    let detail_cols: &[GroupColumn] = gp.details.as_deref().unwrap_or_default();
    let mut detail_scales = Vec::with_capacity(detail_cols.len());
    for c in detail_cols {
        detail_scales.push(column_scale(ex, &result, &columns, &c.path)?);
    }
    let mut res_scales = Vec::with_capacity(gp.resources.len());
    for (c, agg) in gp.resources.iter().zip(&gp.aggs) {
        res_scales.push(match agg {
            Agg::Count | Agg::CountDistinct | Agg::Avg => None,
            _ => Some(column_scale(ex, &result, &columns, &c.path)?.unwrap_or(2)),
        });
    }
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut records = Vec::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut keys = Vec::with_capacity(gp.levels.len());
        for (l, scales) in gp.levels.iter().zip(&level_scales) {
            let mut k = Vec::with_capacity(l.fields.len());
            for (c, scale) in l.fields.iter().zip(scales) {
                let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.path))?;
                k.push(format_value(ex, &v, *scale)?);
            }
            if l.joined {
                k = vec![k.join(", ")];
            }
            keys.push(k);
        }
        let mut details = Vec::with_capacity(detail_cols.len());
        for (c, scale) in detail_cols.iter().zip(&detail_scales) {
            let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.path))?;
            details.push(format_value(ex, &v, *scale)?);
        }
        let mut values = Vec::with_capacity(gp.resources.len());
        for c in &gp.resources {
            values.push(ex.get_member(&sel, &c.path)?);
        }
        records.push(Record {
            keys,
            details,
            values,
        });
    }
    let mut c = build(ex, gp, &res_scales, records)?;
    c.detail_is_num = detail_scales.iter().map(|s| s.is_some()).collect();
    c.level_is_num = level_scales
        .iter()
        .zip(&gp.levels)
        .map(|(s, l)| match l.joined {
            true => vec![false],
            false => s.iter().map(|s| s.is_some()).collect(),
        })
        .collect();
    Ok(c)
}

pub(crate) struct Record {
    pub keys: Vec<Vec<String>>,
    pub details: Vec<String>,
    pub values: Vec<Value>,
}

pub(crate) fn build(
    ex: &mut Execution,
    gp: &GroupPlan,
    res_scales: &[Option<u32>],
    records: Vec<Record>,
) -> CallResult<Computed> {
    let new_accs = || -> Vec<Acc> { gp.aggs.iter().map(|a| Acc::new(*a)).collect() };
    let aggregated = !gp.resources.is_empty();
    let mut roots: Vec<RawNode> = Vec::new();
    let mut grand = new_accs();
    for rec in records {
        for (a, v) in grand.iter_mut().zip(&rec.values) {
            a.add(ex, v)?;
        }
        let node = descend(ex, &mut roots, &rec.keys, &rec.values, &new_accs)?;
        if gp.details.is_some() {
            let Some(n) = node else {
                return Err(no("группировка: детальные записи без группы"));
            };
            let at = if aggregated {
                n.rows.iter().position(|(t, _)| *t == rec.details)
            } else {
                None
            };
            let at = match at {
                Some(i) => i,
                None => {
                    n.rows.push((rec.details, new_accs()));
                    n.rows.len() - 1
                }
            };
            if let Some((_, accs)) = n.rows.get_mut(at) {
                for (a, v) in accs.iter_mut().zip(&rec.values) {
                    a.add(ex, v)?;
                }
            }
        }
    }
    let mut groups = Vec::with_capacity(roots.len());
    finish(ex, gp, res_scales, 0, roots, &mut groups)?;
    let mut grand_totals = Vec::with_capacity(grand.len());
    for (acc, scale) in grand.iter().zip(res_scales) {
        grand_totals.push(total_text(ex, acc, *scale)?);
    }
    Ok(Computed {
        groups,
        grand_totals,
        detail_is_num: Vec::new(),
        level_is_num: Vec::new(),
    })
}

fn descend<'a>(
    ex: &mut Execution,
    list: &'a mut Vec<RawNode>,
    keys: &[Vec<String>],
    vals: &[Value],
    new_accs: &dyn Fn() -> Vec<Acc>,
) -> CallResult<Option<&'a mut RawNode>> {
    let Some((k, rest)) = keys.split_first() else {
        return Ok(None);
    };
    let at = match list.iter().position(|n| n.texts == *k) {
        Some(i) => i,
        None => {
            list.push(RawNode {
                texts: k.clone(),
                totals: new_accs(),
                children: Vec::new(),
                rows: Vec::new(),
            });
            list.len() - 1
        }
    };
    let Some(n) = list.get_mut(at) else {
        return Ok(None);
    };
    for (a, v) in n.totals.iter_mut().zip(vals) {
        a.add(ex, v)?;
    }
    if rest.is_empty() {
        return Ok(Some(n));
    }
    descend(ex, &mut n.children, rest, vals, new_accs)
}

fn finish(
    ex: &mut Execution,
    gp: &GroupPlan,
    res_scales: &[Option<u32>],
    depth: usize,
    mut list: Vec<RawNode>,
    out: &mut Vec<GroupNode>,
) -> CallResult<()> {
    let desc: &[bool] = gp.levels.get(depth).map_or(&[], |l| l.desc.as_slice());
    list.sort_by(|a, b| {
        for (i, (x, y)) in a.texts.iter().zip(&b.texts).enumerate() {
            let ord = x.cmp(y);
            if ord != std::cmp::Ordering::Equal {
                return if desc.get(i).copied().unwrap_or(false) {
                    ord.reverse()
                } else {
                    ord
                };
            }
        }
        std::cmp::Ordering::Equal
    });
    for mut n in list {
        if !gp.detail_order.is_empty() {
            n.rows.sort_by(|a, c| {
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
        let mut totals = Vec::with_capacity(n.totals.len());
        for (acc, scale) in n.totals.iter().zip(res_scales) {
            totals.push(total_text(ex, acc, *scale)?);
        }
        let mut rows = Vec::with_capacity(n.rows.len());
        for (details, accs) in n.rows {
            let mut resources = Vec::with_capacity(accs.len());
            for (acc, scale) in accs.iter().zip(res_scales) {
                resources.push(total_text(ex, acc, *scale)?);
            }
            rows.push(DetailRow { details, resources });
        }
        let mut children = Vec::new();
        finish(ex, gp, res_scales, depth + 1, n.children, &mut children)?;
        out.push(GroupNode {
            texts: n.texts,
            totals,
            children,
            rows,
        });
    }
    Ok(())
}

struct Formats {
    header: Rc<sheet_doc::model::Format>,
    total_header: Rc<sheet_doc::model::Format>,
    total_label: Rc<sheet_doc::model::Format>,
    total_num: Rc<sheet_doc::model::Format>,
}

fn row_look(small: bool, indent: Option<u32>, placement: Option<&'static str>) -> Look {
    Look {
        small,
        placement,
        indent,
        ..Look::default()
    }
}

struct Out<'a> {
    sheet: Sheet,
    r: u32,
    width: usize,
    vgs: Vec<(u32, u32)>,
    depth_max: usize,
    c: &'a Computed,
}

impl Out<'_> {
    fn put(&mut self, col: usize, text: &str, fmt: &Rc<sheet_doc::model::Format>) {
        let cell = Cell {
            fmt: Some(Rc::clone(fmt)),
            text: vec![(String::new(), text.to_string())],
            ..Cell::default()
        };
        self.sheet
            .rows
            .entry(self.r)
            .or_default()
            .cells
            .insert(u32::try_from(col).unwrap_or(u32::MAX), cell);
    }

    fn merge_rest(&mut self, k: usize) {
        if k >= 1 && k < self.width {
            self.sheet.merges.push(Merge {
                row: Some(self.r),
                col: Some(u32::try_from(k - 1).unwrap_or(u32::MAX)),
                width: u32::try_from(self.width - k).unwrap_or(u32::MAX),
                height: 0,
            });
        }
    }

    fn numbers(&mut self, values: &[String], fmt: &Rc<sheet_doc::model::Format>) {
        for (j, v) in values.iter().enumerate() {
            self.put(self.width + j, v, fmt);
        }
    }

    fn group(&mut self, gp: &GroupPlan, depth: usize, g: &GroupNode) {
        let levels = gp.levels.len();
        let has_inner = depth + 1 < levels || gp.details.is_some();
        let small = has_inner && depth < 2;
        let indent = u32::try_from(2 * depth).unwrap_or(u32::MAX);
        let first = format_of(&row_look(small, Some(indent), Some("Wrap")));
        let other = format_of(&row_look(small, None, Some("Wrap")));
        let num = format_of(&Look {
            small,
            right: true,
            placement: Some("Block"),
            ..Look::default()
        });
        let is_num = self.c.level_is_num.get(depth).cloned().unwrap_or_default();
        for (i, t) in g.texts.iter().enumerate() {
            let f = if is_num.get(i).copied().unwrap_or(false) {
                &num
            } else if i == 0 {
                &first
            } else {
                &other
            };
            self.put(i, t, f);
        }
        self.merge_rest(g.texts.len());
        self.numbers(&g.totals, &num);
        let at = self.r;
        self.r += 1;
        if depth + 1 < levels {
            for ch in &g.children {
                self.group(gp, depth + 1, ch);
            }
        } else if gp.details.is_some() {
            self.details(gp, levels, &g.rows);
        }
        if self.r > at + 1 {
            self.vgs.push((at + 1, self.r - 1));
            self.depth_max = self.depth_max.max(depth + 1);
        }
    }

    fn details(&mut self, gp: &GroupPlan, levels: usize, rows: &[DetailRow]) {
        let fields = gp.details.as_ref().map_or(0, Vec::len);
        let indent = u32::try_from(2 * levels).unwrap_or(u32::MAX);
        let first = format_of(&row_look(true, Some(indent), Some("Wrap")));
        let empty = format_of(&row_look(true, Some(indent), None));
        let other = format_of(&row_look(true, None, Some("Wrap")));
        let num = format_of(&Look {
            small: true,
            right: true,
            placement: Some("Block"),
            ..Look::default()
        });
        for row in rows {
            if fields == 0 {
                self.put(0, "", &empty);
            }
            for (i, t) in row.details.iter().enumerate() {
                let f = if self.c.detail_is_num.get(i).copied().unwrap_or(false) {
                    &num
                } else if i == 0 {
                    &first
                } else {
                    &other
                };
                self.put(i, t, f);
            }
            self.merge_rest(fields.max(1));
            self.numbers(&row.resources, &num);
            self.r += 1;
        }
    }
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &Plan,
    gp: &GroupPlan,
    c: &Computed,
) -> CallResult<()> {
    let mut head_lines: Vec<(&str, String)> = Vec::new();
    for (title, val) in &plan.data_params {
        let s = crate::output::shown(ex, val)?;
        let label = if head_lines.is_empty() {
            "Параметры:"
        } else {
            ""
        };
        head_lines.push((label, format!("{title}: {s}")));
    }
    for line in filter_lines(ex, &plan.filters)? {
        head_lines.push(("Отбор:", line));
    }
    if !sheet_doc::set_sheet(doc, layout(gp, c, &head_lines)) {
        return Err(no("Вывести: не ТабличныйДокумент"));
    }
    Ok(())
}

pub(crate) fn layout(gp: &GroupPlan, c: &Computed, head_lines: &[(&str, String)]) -> Sheet {
    let f = Formats {
        header: format_of(&Look {
            font: true,
            placement: Some("Wrap"),
            quick_change: true,
            ..Look::default()
        }),
        total_header: format_of(&Look {
            font: true,
            quick_change: true,
            ..Look::default()
        }),
        total_label: format_of(&Look {
            font: true,
            ..Look::default()
        }),
        total_num: format_of(&Look {
            font: true,
            right: true,
            placement: Some("Block"),
            ..Look::default()
        }),
    };
    let plain = format_of(&row_look(true, Some(0), Some("Wrap")));
    let detail_fields = gp.details.as_ref().map_or(0, Vec::len);
    let width = gp
        .levels
        .iter()
        .map(|l| if l.joined { 1 } else { l.fields.len() })
        .chain(std::iter::once(detail_fields))
        .max()
        .unwrap_or(0)
        .max(1);
    let mut o = Out {
        sheet: Sheet::default(),
        r: 0,
        width,
        vgs: Vec::new(),
        depth_max: 0,
        c,
    };

    if !head_lines.is_empty() {
        o.r += 1;
        for (label, text) in head_lines {
            o.put(0, label, &plain);
            o.put(1, text, &plain);
            o.r += 1;
        }
        o.r += 1;
    }

    let header_top = o.r;
    let joined_titles: Vec<String> = gp
        .levels
        .iter()
        .map(|l| {
            l.fields
                .iter()
                .map(|c| c.title.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .collect();
    let mut header_rows: Vec<Vec<&str>> = gp
        .levels
        .iter()
        .zip(&joined_titles)
        .map(|(l, j)| match l.joined {
            true => vec![j.as_str()],
            false => l.fields.iter().map(|c| c.title.as_str()).collect(),
        })
        .collect();
    if detail_fields > 0 {
        header_rows.push(
            gp.details
                .iter()
                .flatten()
                .map(|c| c.title.as_str())
                .collect(),
        );
    }
    let n_header = u32::try_from(header_rows.len()).unwrap_or(u32::MAX);
    for (k, titles) in header_rows.iter().enumerate() {
        for (i, t) in titles.iter().enumerate() {
            o.put(i, t, &f.header);
        }
        o.merge_rest(titles.len());
        if gp.table {
            if k == 0 && !gp.resources.is_empty() {
                o.put(width, "Итого", &f.total_header);
                let w = u32::try_from(gp.resources.len() - 1).unwrap_or(u32::MAX);
                let h = n_header.saturating_sub(2);
                if w > 0 || h > 0 {
                    o.sheet.merges.push(Merge {
                        row: Some(o.r),
                        col: Some(u32::try_from(width).unwrap_or(u32::MAX)),
                        width: w,
                        height: h,
                    });
                }
            }
            if k + 1 == header_rows.len() {
                for (j, rc) in gp.resources.iter().enumerate() {
                    o.put(width + j, &rc.title, &f.header);
                }
            }
        } else if k == 0 {
            for (j, rc) in gp.resources.iter().enumerate() {
                o.put(width + j, &rc.title, &f.header);
                if n_header > 1 {
                    o.sheet.merges.push(Merge {
                        row: Some(o.r),
                        col: Some(u32::try_from(width + j).unwrap_or(u32::MAX)),
                        width: 0,
                        height: n_header - 1,
                    });
                }
            }
        }
        o.r += 1;
    }
    let _ = header_top;

    for g in &c.groups {
        o.group(gp, 0, g);
    }

    if !gp.resources.is_empty() || gp.table {
        o.put(0, "Итого", &f.total_label);
        o.merge_rest(1);
        let totals = c.grand_totals.clone();
        o.numbers(&totals, &f.total_num);
        o.r += 1;
    }

    let Out {
        mut sheet,
        r,
        vgs,
        depth_max,
        ..
    } = o;
    sheet.height = r;
    let total_cols = width + gp.resources.len();
    let mut columns = ColumnSet {
        size: u32::try_from(total_cols).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for col_idx in 0..total_cols {
        let col = u32::try_from(col_idx).unwrap_or(u32::MAX);
        let mut w = 0;
        for (ri, row) in &sheet.rows {
            let Some(cell) = row.cells.get(&col) else {
                continue;
            };
            let Some((_, t)) = cell.text.first() else {
                continue;
            };
            let merged = sheet
                .merges
                .iter()
                .any(|m| m.row == Some(*ri) && m.col == Some(col) && m.width > 0);
            if merged {
                continue;
            }
            let face = if *ri < n_header + header_top {
                title_width(Face::Arial10, t)
            } else {
                text_width(Face::Arial8, t)
            };
            w = w.max(face);
        }
        columns.items.insert(col, width_format(w.max(60)));
    }
    sheet.columns.push(columns);
    if !vgs.is_empty() {
        sheet.other.push((
            "vgLevels".to_string(),
            format!("<vgLevels>{depth_max}</vgLevels>"),
        ));
        for (b, e) in vgs_in_order(vgs) {
            let vg = if b == e {
                format!("<vg><b>{b}</b><g>Begin</g></vg>")
            } else {
                format!("<vg><b>{b}</b><e>{e}</e><g>Begin</g></vg>")
            };
            sheet.other.push(("vg".to_string(), vg));
        }
    }
    sheet
}

fn vgs_in_order(mut vgs: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    vgs.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    vgs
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

fn total_text(ex: &mut Execution, acc: &Acc, scale: Option<u32>) -> CallResult<String> {
    match acc.value()? {
        Value::Null => Ok(String::new()),
        v @ Value::Number(_) => match scale {
            Some(s) => format_value(ex, &v, Some(s)),
            None => number_text(ex, &v, Some("")),
        },
        v => Ok(ex.present(&v)?.to_string_lossy()),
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
