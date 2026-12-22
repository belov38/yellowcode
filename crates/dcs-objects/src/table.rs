use crate::aggregate::Acc;
use crate::compose::{
    OrderItem, Plan, Resource, Selection, SetField, elements, enum_name, fold, get, is, items_of,
    no, order_items_of, resource_of, selected_kind, skipped, used,
};
use crate::field::{Kind, path_of};
use bsl_prim::{Number, Str, Strength};
use bsl_vm::{Arg, BinOp, CallResult, CmpOp, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Merge, Sheet};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(crate) struct Axis {
    pub path: String,
    pub title: String,
    pub presentation: Option<String>,
    pub desc: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Compare {
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    Equal,
    NotEqual,
}

#[derive(Clone, Debug)]
pub(crate) struct Appearance {
    pub fields: Vec<String>,
    pub filter: Option<(String, Compare, Value)>,
    pub text_color: String,
}

#[derive(Clone, Debug)]
pub(crate) struct TablePlan {
    pub row: Axis,
    pub col: Axis,
    pub no_columns: bool,
    pub resource: usize,
    pub resource_title: String,
    pub appearance: Vec<Appearance>,
}

pub(crate) fn title_of(f: &SetField) -> String {
    if f.title.is_empty() && !f.calc {
        crate::quick::title_of_name(&f.path)
    } else {
        f.title.clone()
    }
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
) -> CallResult<TablePlan> {
    skipped(item)?;
    let rows: Vec<Value> = used_items(ex, item, "Строки")?;
    let cols: Vec<Value> = used_items(ex, item, "Колонки")?;
    let (row, col, no_columns) = match (rows.as_slice(), cols.as_slice()) {
        ([row], [col]) => {
            let row_path = group_path(ex, row)?;
            let col_path = group_path(ex, col)?;
            (
                axis(ex, row, &row_path, &col_path, fields, top_order)?,
                axis(ex, col, &col_path, &row_path, fields, top_order)?,
                false,
            )
        }
        ([row], []) if !items_of(ex, item, "Колонки")?.is_empty() => {
            let row_path = group_path(ex, row)?;
            let unused = match items_of(ex, item, "Колонки")?.as_slice() {
                [c] => group_path(ex, c)?,
                _ => return Err(no("несколько неиспользуемых группировок колонок")),
            };
            let empty = Axis {
                path: unused.clone(),
                title: String::new(),
                presentation: None,
                desc: false,
            };
            (
                axis(ex, row, &row_path, &unused, fields, top_order)?,
                empty,
                true,
            )
        }
        _ => return Err(no("таблица не из одной группировки строк и одной колонок")),
    };
    if !matches!(selected_kind(ex, item)?, Selection::Auto | Selection::Empty) {
        return Err(no("выбор таблицы"));
    }
    let mut res = Vec::new();
    for path in top_selection {
        if fold(path) == fold(&row.path) || fold(path) == fold(&col.path) {
            continue;
        }
        res.push(resource_of(resources, totals, fields, path)?);
    }
    let [resource] = res.as_slice() else {
        return Err(no("таблица не с одним ресурсом"));
    };
    let resource_title = resources
        .get(*resource)
        .and_then(|r| fields.iter().find(|f| fold(&f.path) == fold(&r.path)))
        .map(title_of)
        .unwrap_or_default();
    let appearance = appearance(ex, settings)?;
    Ok(TablePlan {
        row,
        col,
        no_columns,
        resource: *resource,
        resource_title,
        appearance,
    })
}

pub(crate) fn used_items(ex: &mut Execution, v: &Value, name: &str) -> CallResult<Vec<Value>> {
    let mut out = Vec::new();
    for g in items_of(ex, v, name)? {
        if used(ex, &g)? {
            out.push(g);
        }
    }
    Ok(out)
}

pub(crate) fn group_path(ex: &mut Execution, g: &Value) -> CallResult<String> {
    skipped(g)?;
    let groups = elements(ex, g, "ПоляГруппировки")?;
    let [gf] = groups.as_slice() else {
        return Err(no("не одно поле группировки таблицы"));
    };
    if !is(gf, "DataCompositionGroupField") || !used(ex, gf)? {
        return Err(no("поле группировки таблицы"));
    }
    if enum_name(&get(ex, gf, "ТипГруппировки")?) != Some("Items") {
        return Err(no("группировка таблицы с иерархией"));
    }
    if enum_name(&get(ex, gf, "ТипДополнения")?) != Some("None") {
        return Err(no("дополнение периода в таблице"));
    }
    Ok(path_of(&get(ex, gf, "Поле")?, Kind::Field).unwrap_or_default())
}

fn axis(
    ex: &mut Execution,
    g: &Value,
    path: &str,
    other: &str,
    fields: &[SetField],
    top_order: &[OrderItem],
) -> CallResult<Axis> {
    if !items_of(ex, g, "Структура")?.is_empty() {
        return Err(no("вложенная группировка таблицы"));
    }
    for f in elements(ex, g, "Отбор")? {
        if used(ex, &f)? {
            return Err(no("отбор группировки таблицы"));
        }
    }
    if !matches!(selected_kind(ex, g)?, Selection::Auto | Selection::Empty) {
        return Err(no("выбор группировки таблицы"));
    }
    let field = fields
        .iter()
        .find(|f| fold(&f.path) == fold(path))
        .ok_or_else(|| no(&format!("поле группировки {path} вне набора")))?;
    if fold(&field.column) != fold(&field.path) {
        return Err(no(&format!("поле {path} не колонка запроса")));
    }
    let mut order: Vec<bool> = Vec::new();
    let by_field = |p: &str, d: bool, order: &mut Vec<bool>| -> CallResult<()> {
        if fold(p) == fold(path) {
            order.push(d);
            Ok(())
        } else if fold(p) == fold(other) {
            Ok(())
        } else {
            Err(no(&format!("порядок таблицы по полю {p}")))
        }
    };
    for o in order_items_of(ex, g, "Порядок")? {
        match o {
            OrderItem::Auto => {
                for o in top_order {
                    if let OrderItem::Field(p, d) = o {
                        by_field(p, *d, &mut order)?;
                    }
                }
            }
            OrderItem::Field(p, d) => {
                if fold(&p) != fold(path) {
                    return Err(no(&format!("порядок группировки по полю {p}")));
                }
                order.push(d);
            }
        }
    }
    Ok(Axis {
        path: field.path.clone(),
        title: title_of(field),
        presentation: None,
        desc: order.first().copied().unwrap_or(false),
    })
}

fn appearance(ex: &mut Execution, settings: &Value) -> CallResult<Vec<Appearance>> {
    let mut out = Vec::new();
    for a in elements(ex, settings, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        let mut fields = Vec::new();
        for f in elements(ex, &a, "Поля")? {
            if used(ex, &f)? {
                fields.push(path_of(&get(ex, &f, "Поле")?, Kind::Field).unwrap_or_default());
            }
        }
        if fields.is_empty() {
            return Err(no("условное оформление без полей"));
        }
        let mut filter = None;
        for f in elements(ex, &a, "Отбор")? {
            if !used(ex, &f)? {
                continue;
            }
            if filter.is_some() || !is(&f, "DataCompositionFilterItem") {
                return Err(no("отбор условного оформления не из одного сравнения"));
            }
            let left = get(ex, &f, "ЛевоеЗначение")?;
            let Some(left) = path_of(&left, Kind::Field) else {
                return Err(no("отбор условного оформления не по полю"));
            };
            let right = get(ex, &f, "ПравоеЗначение")?;
            if path_of(&right, Kind::Field).is_some() {
                return Err(no("отбор условного оформления с полем справа"));
            }
            let cmp = match enum_name(&get(ex, &f, "ВидСравнения")?) {
                Some("Less") => Compare::Less,
                Some("LessOrEqual") => Compare::LessOrEqual,
                Some("Greater") => Compare::Greater,
                Some("GreaterOrEqual") => Compare::GreaterOrEqual,
                Some("Equal") => Compare::Equal,
                Some("NotEqual") => Compare::NotEqual,
                other => {
                    return Err(no(&format!("вид сравнения условного оформления {other:?}")));
                }
            };
            filter = Some((left, cmp, right));
        }
        let mut text_color = None;
        for p in elements(ex, &a, "Оформление")? {
            if !used(ex, &p)? {
                continue;
            }
            let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
            if name != "ЦветТекста" {
                return Err(no(&format!("оформление {name}")));
            }
            let v = get(ex, &p, "Значение")?;
            text_color = Some(hex(ex, &v)?);
        }
        if let Some(text_color) = text_color {
            out.push(Appearance {
                fields,
                filter,
                text_color,
            });
        }
    }
    Ok(out)
}

fn hex(ex: &mut Execution, v: &Value) -> CallResult<String> {
    if !is(v, "Color") || enum_name(&get(ex, v, "Вид")?) != Some("Absolute") {
        return Err(no("цвет текста не абсолютный"));
    }
    let mut s = String::from("#");
    for c in ["Красный", "Зеленый", "Синий"] {
        let n = match get(ex, v, c)? {
            Value::Number(n) => n.to_i64().unwrap_or(0),
            _ => 0,
        };
        s.push_str(&format!("{:02X}", n.clamp(0, 255)));
    }
    Ok(s)
}

#[derive(Clone)]
pub(crate) struct Key {
    pub value: Value,
    pub text: String,
}

pub(crate) struct Computed {
    pub rows: Vec<Key>,
    pub cols: Vec<Key>,
    pub cells: Vec<Vec<Option<Value>>>,
    pub first: Vec<Vec<usize>>,
    pub row_totals: Vec<Option<Value>>,
    pub col_totals: Vec<Option<Value>>,
    pub total: Option<Value>,
    pub scale: u32,
}

pub(crate) fn add(ex: &mut Execution, slot: &mut Option<Value>, v: &Value) -> CallResult<()> {
    *slot = Some(match slot.take() {
        None => v.clone(),
        Some(s) => bsl_vm::ops::binary(ex, BinOp::Add, &s, v)?,
    });
    Ok(())
}

fn value_hash(v: &Value) -> Option<u64> {
    fn mix<H: Hash>(tag: u8, val: H) -> u64 {
        let mut h = DefaultHasher::new();
        tag.hash(&mut h);
        val.hash(&mut h);
        h.finish()
    }
    match v {
        Value::Undefined => Some(mix(0, 0u8)),
        Value::Null => Some(mix(1, 0u8)),
        Value::Bool(b) => Some(mix(2, i64::from(*b))),
        Value::Number(n) => {
            if *n == Number::from_i64(0) {
                Some(mix(2, 0i64))
            } else if *n == Number::from_i64(1) {
                Some(mix(2, 1i64))
            } else {
                Some(mix(3, n.to_xml_string()))
            }
        }
        Value::String(s) => Some(mix(4, s.units())),
        Value::Date(d) => Some(mix(5, d)),
        Value::Type(t) => Some(mix(6, t)),
        Value::Object(o) => o.boost_hash().map(|bh| mix(7, bh)),
    }
}

#[derive(Default)]
pub(crate) struct KeyIndex {
    keys: Vec<Key>,
    buckets: HashMap<u64, Vec<usize>>,
    unhashed: Vec<usize>,
}

impl KeyIndex {
    pub(crate) fn insert(&mut self, value: Value, text: String) -> usize {
        if let Some(h) = value_hash(&value) {
            if let Some(bucket) = self.buckets.get(&h) {
                for &idx in bucket {
                    if self
                        .keys
                        .get(idx)
                        .is_some_and(|k| bsl_vm::ops::equal(&k.value, &value))
                    {
                        return idx;
                    }
                }
            }
            let idx = self.keys.len();
            self.keys.push(Key { value, text });
            self.buckets.entry(h).or_default().push(idx);
            idx
        } else {
            for &idx in &self.unhashed {
                if self
                    .keys
                    .get(idx)
                    .is_some_and(|k| bsl_vm::ops::equal(&k.value, &value))
                {
                    return idx;
                }
            }
            let idx = self.keys.len();
            self.keys.push(Key { value, text });
            self.unhashed.push(idx);
            idx
        }
    }

    pub(crate) fn into_keys(self) -> Vec<Key> {
        self.keys
    }
}

pub(crate) fn result_column_indices(
    ex: &mut Execution,
    result: &Value,
) -> CallResult<HashMap<String, Value>> {
    let columns = get(ex, result, "Колонки")?;
    let ncols = match ex.call_method(&columns, "Количество", &mut [], true)? {
        Value::Number(n) => usize::try_from(n.to_i64().unwrap_or(0)).unwrap_or(0),
        _ => 0,
    };
    let mut map = HashMap::with_capacity(ncols);
    for j in 0..ncols {
        let col = ex.index_get(&columns, &Value::from(j as i64))?;
        if let Value::String(name) = get(ex, &col, "Имя")? {
            map.entry(fold(&name.to_string_lossy()))
                .or_insert_with(|| Value::from(j as i64));
        }
    }
    Ok(map)
}

pub(crate) fn read_sel(
    ex: &mut Execution,
    sel: &Value,
    idx: Option<&Value>,
    name: &str,
) -> CallResult<Value> {
    match idx {
        Some(i) => Ok(ex.index_get(sel, i)?),
        None => get(ex, sel, name),
    }
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, t: &TablePlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let resource = plan
        .resources
        .get(t.resource)
        .map(|r| r.path.clone())
        .unwrap_or_default();
    let agg = plan
        .resources
        .get(t.resource)
        .map_or(crate::aggregate::Agg::Sum, |r| r.agg);
    let scale = match agg {
        crate::aggregate::Agg::Count
        | crate::aggregate::Agg::CountDistinct
        | crate::aggregate::Agg::Avg => 0,
        _ => fraction_digits(ex, &result, &resource)?,
    };
    let col_idx = result_column_indices(ex, &result)?;
    let row_val_idx = col_idx.get(&fold(&t.row.path)).cloned();
    let row_pres_idx = t
        .row
        .presentation
        .as_deref()
        .and_then(|p| col_idx.get(&fold(p)).cloned());
    let col_val_idx = col_idx.get(&fold(&t.col.path)).cloned();
    let col_pres_idx = t
        .col
        .presentation
        .as_deref()
        .and_then(|p| col_idx.get(&fold(p)).cloned());
    let res_idx = col_idx.get(&fold(&resource)).cloned();
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut rows = KeyIndex::default();
    let mut cols = KeyIndex::default();
    let mut records: Vec<(usize, usize, Value)> = Vec::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut keys = [0usize; 2];
        for (k, (axis, v_idx, p_idx, list)) in [
            (
                &t.row,
                row_val_idx.as_ref(),
                row_pres_idx.as_ref(),
                &mut rows,
            ),
            (
                &t.col,
                col_val_idx.as_ref(),
                col_pres_idx.as_ref(),
                &mut cols,
            ),
        ]
        .into_iter()
        .enumerate()
        .take(if t.no_columns { 1 } else { 2 })
        {
            let value = read_sel(ex, &sel, v_idx, &axis.path)?;
            let shown = match &axis.presentation {
                Some(p) => read_sel(ex, &sel, p_idx, p)?,
                None => value.clone(),
            };
            let text = ex.present(&shown)?.to_string_lossy();
            if let Some(slot) = keys.get_mut(k) {
                *slot = list.insert(value, text);
            }
        }
        let v = read_sel(ex, &sel, res_idx.as_ref(), &resource)?;
        if matches!(v, Value::Null)
            || (agg == crate::aggregate::Agg::Sum && !matches!(v, Value::Number(_)))
        {
            continue;
        }
        records.push((keys[0], keys[1], v));
    }
    let rows = rows.into_keys();
    let cols = cols.into_keys();
    let row_order = sorted(ex, &rows, &t.row)?;
    let col_order = sorted(ex, &cols, &t.col)?;
    let row_at = position_map(&row_order, rows.len());
    let col_at = position_map(&col_order, cols.len());
    let (nr, nc) = (rows.len(), cols.len());
    let mut cells: Vec<Vec<Option<Acc>>> = vec![vec![None; nc]; nr];
    let mut first: Vec<Vec<usize>> = vec![Vec::new(); nr];
    let mut row_totals: Vec<Option<Acc>> = vec![None; nr];
    let mut col_totals: Vec<Option<Acc>> = vec![None; nc];
    let mut total: Option<Acc> = None;
    let add = |ex: &mut Execution, slot: &mut Option<Acc>, v: &Value| -> CallResult<()> {
        slot.get_or_insert_with(|| Acc::new(agg)).add(ex, v)
    };
    for (r, c, v) in &records {
        let Some(&r) = row_at.get(*r) else {
            continue;
        };
        let c = if t.no_columns {
            None
        } else {
            match col_at.get(*c) {
                Some(&c) => Some(c),
                None => continue,
            }
        };
        if let Some(c) = c {
            if let Some(slot) = cells.get_mut(r).and_then(|row| row.get_mut(c)) {
                add(ex, slot, v)?;
            }
            if let Some(f) = first.get_mut(r)
                && !f.contains(&c)
            {
                f.push(c);
            }
            if let Some(slot) = col_totals.get_mut(c) {
                add(ex, slot, v)?;
            }
        }
        if let Some(slot) = row_totals.get_mut(r) {
            add(ex, slot, v)?;
        }
        add(ex, &mut total, v)?;
    }
    let pick = |keys: &[Key], order: &[usize]| -> Vec<Key> {
        order.iter().filter_map(|i| keys.get(*i).cloned()).collect()
    };
    let done = |v: Vec<Option<Acc>>| -> CallResult<Vec<Option<Value>>> {
        v.into_iter()
            .map(|a| a.map(|a| a.value()).transpose())
            .collect()
    };
    let mut done_cells = Vec::with_capacity(cells.len());
    for row in cells {
        done_cells.push(done(row)?);
    }
    Ok(Computed {
        rows: pick(&rows, &row_order),
        cols: pick(&cols, &col_order),
        cells: done_cells,
        first,
        row_totals: done(row_totals)?,
        col_totals: done(col_totals)?,
        total: total.map(|a| a.value()).transpose()?,
        scale,
    })
}

fn position_map(order: &[usize], n: usize) -> Vec<usize> {
    let mut at = vec![0; n];
    for (new, old) in order.iter().enumerate() {
        if let Some(slot) = at.get_mut(*old) {
            *slot = new;
        }
    }
    at
}

pub(crate) fn merge_sort_indices<F>(n: usize, mut less: F) -> CallResult<Vec<usize>>
where
    F: FnMut(usize, usize) -> CallResult<bool>,
{
    let mut cur: Vec<usize> = (0..n).collect();
    if n <= 1 {
        return Ok(cur);
    }
    let mut buf: Vec<usize> = Vec::with_capacity(n);
    let mut width = 1usize;
    while width < n {
        buf.clear();
        let mut left = 0usize;
        while left < n {
            let mid = (left + width).min(n);
            let right = (mid + width).min(n);
            let (mut i, mut j) = (left, mid);
            while i < mid && j < right {
                let (Some(&ci), Some(&cj)) = (cur.get(i), cur.get(j)) else {
                    break;
                };
                if less(cj, ci)? {
                    buf.push(cj);
                    j += 1;
                } else {
                    buf.push(ci);
                    i += 1;
                }
            }
            if let Some(tail) = cur.get(i..mid) {
                buf.extend_from_slice(tail);
            }
            if let Some(tail) = cur.get(j..right) {
                buf.extend_from_slice(tail);
            }
            left = right;
        }
        std::mem::swap(&mut cur, &mut buf);
        width <<= 1;
    }
    Ok(cur)
}

pub(crate) fn merge_sort_by<T, F>(items: &mut [T], mut less: F) -> CallResult<()>
where
    F: FnMut(&T, &T) -> CallResult<bool>,
{
    let n = items.len();
    if n <= 1 {
        return Ok(());
    }
    let mut order = merge_sort_indices(n, |a, b| match (items.get(a), items.get(b)) {
        (Some(x), Some(y)) => less(x, y),
        _ => Ok(false),
    })?;
    for i in 0..n {
        if order.get(i) == Some(&i) {
            continue;
        }
        let mut cur = i;
        while let Some(&next) = order.get(cur) {
            if let Some(slot) = order.get_mut(cur) {
                *slot = cur;
            }
            if next == i {
                break;
            }
            items.swap(cur, next);
            cur = next;
        }
    }
    Ok(())
}

pub(crate) fn sorted(ex: &mut Execution, keys: &[Key], axis: &Axis) -> CallResult<Vec<usize>> {
    if keys.len() <= 1 {
        return Ok((0..keys.len()).collect());
    }
    let by_text = axis.presentation.is_some();
    if by_text {
        let mut sks: Vec<Vec<u8>> = Vec::with_capacity(keys.len());
        for k in keys {
            let s = Str::from(k.text.as_str());
            ex.charge(s.len().max(1) as u64)?;
            let sk = ex
                .env()
                .collation()
                .try_sort_key(Strength::Tertiary, s.units())
                .map_err(|e| ex.collation_error(e))?;
            sks.push(sk);
        }
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|&a, &b| {
            let (ka, kb) = (sks.get(a), sks.get(b));
            if axis.desc { kb.cmp(&ka) } else { ka.cmp(&kb) }
        });
        return Ok(order);
    }
    if keys
        .iter()
        .all(|k| matches!(k.value, Value::Null | Value::String(_)))
    {
        let mut sks: Vec<Option<Vec<u8>>> = Vec::with_capacity(keys.len());
        for k in keys {
            if let Value::String(s) = &k.value {
                ex.charge(s.len().max(1) as u64)?;
                let sk = ex
                    .env()
                    .collation()
                    .try_sort_key(Strength::Tertiary, s.units())
                    .map_err(|e| ex.collation_error(e))?;
                sks.push(Some(sk));
            } else {
                sks.push(None);
            }
        }
        let mut order: Vec<usize> = (0..keys.len()).collect();
        order.sort_by(|&a, &b| {
            let (ka, kb) = (sks.get(a), sks.get(b));
            if axis.desc { kb.cmp(&ka) } else { ka.cmp(&kb) }
        });
        return Ok(order);
    }
    merge_sort_indices(keys.len(), |b, a| {
        let (Some(ka), Some(kb)) = (keys.get(a), keys.get(b)) else {
            return Ok(false);
        };
        let (x, y) = if axis.desc {
            (&ka.value, &kb.value)
        } else {
            (&kb.value, &ka.value)
        };
        Ok(match (x, y) {
            _ if bsl_vm::ops::equal(x, y) => false,
            (Value::Null, _) => true,
            (_, Value::Null) => false,
            _ => bsl_vm::ops::compare(ex, CmpOp::Lt, x, y)?,
        })
    })
}

pub(crate) fn fraction_digits(ex: &mut Execution, result: &Value, name: &str) -> CallResult<u32> {
    if let Some(s) = query::dcs_format_scale(ex, result, name) {
        return s;
    }
    let columns = get(ex, result, "Колонки")?;
    let col = ex.call_method(&columns, "Найти", &mut [Arg::Val(Value::from(name))], true)?;
    if matches!(col, Value::Undefined) {
        return Err(no(&format!("колонка {name}")));
    }
    let td = get(ex, &col, "ТипЗначения")?;
    let q = get(ex, &td, "КвалификаторыЧисла")?;
    Ok(match get(ex, &q, "РазрядностьДробнойЧасти")? {
        Value::Number(n) => u32::try_from(n.to_i64().unwrap_or(0)).unwrap_or(0),
        _ => 0,
    })
}

const LINE: &str = "<line width=\"1\" gap=\"false\"><v8ui:style xsi:type=\"v8ui:SpreadsheetDocumentCellLineType\">Solid</v8ui:style></line>";
pub(crate) const FONT: &str = "<font faceName=\"Arial\" height=\"10\" bold=\"false\" italic=\"false\" underline=\"false\" strikeout=\"false\" kind=\"Absolute\" scale=\"100\"/>";

pub(crate) const FONT8: &str = "<font faceName=\"Arial\" height=\"8\" bold=\"false\" italic=\"false\" underline=\"false\" strikeout=\"false\" kind=\"Absolute\" scale=\"100\"/>";

#[derive(Default)]
pub(crate) struct Look {
    pub font: bool,
    pub small: bool,
    pub right: bool,
    pub color: Option<String>,
    pub placement: Option<&'static str>,
    pub indent: Option<u32>,
    pub format: Option<String>,
    pub mark_negatives: bool,
    pub quick_change: bool,
}

pub(crate) fn format_of(l: &Look) -> Rc<Format> {
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let mut items = Vec::new();
    if l.font {
        items.push(("font".to_string(), FormatItem::Font(FONT.to_string())));
    } else if l.small {
        items.push(("font".to_string(), FormatItem::Font(FONT8.to_string())));
    }
    items.push(("border".to_string(), FormatItem::Line(LINE.to_string())));
    items.push(raw("borderColor", "#E6E6E6"));
    if l.right {
        items.push(raw("horizontalAlignment", "Right"));
    }
    items.push(raw("verticalAlignment", "Top"));
    if let Some(c) = &l.color {
        items.push(raw("textColor", c));
    }
    if let Some(p) = l.placement {
        items.push(raw("textPlacement", p));
    }
    if let Some(n) = l.indent {
        items.push(raw("indent", &n.to_string()));
    }
    if let Some(f) = &l.format {
        items.push((
            "format".to_string(),
            FormatItem::Raw(format!(
                "<format><v8:item><v8:lang>#</v8:lang><v8:content>{}</v8:content></v8:item></format>",
                esc(f)
            )),
        ));
    }
    if l.mark_negatives {
        items.push(raw("markNegatives", "true"));
    }
    if l.quick_change {
        items.push(raw("columnSizeChange", "QuickChange"));
    }
    Rc::new(Format { items })
}

pub(crate) fn width_format(w: u32) -> Rc<Format> {
    Rc::new(Format {
        items: vec![(
            "width".to_string(),
            FormatItem::Raw(format!("<width>{w}</width>")),
        )],
    })
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(crate) fn width_of(texts: &[(String, bool, bool)]) -> u32 {
    texts
        .iter()
        .map(|(t, wrapped, big)| match (big, wrapped) {
            (true, true) => crate::widths::title_width(crate::widths::Face::Arial10, t),
            (true, false) => crate::widths::heading_width(t),
            (false, _) => crate::widths::text_width(crate::widths::Face::Arial8, t),
        })
        .max()
        .unwrap_or(0)
}

pub(crate) fn big_font(f: &Format) -> bool {
    f.items
        .iter()
        .any(|(n, i)| n == "font" && matches!(i, FormatItem::Font(s) if s == FONT))
}

fn cmp_holds(ex: &mut Execution, v: &Value, c: Compare, right: &Value) -> CallResult<bool> {
    let op = match c {
        Compare::Less => CmpOp::Lt,
        Compare::LessOrEqual => CmpOp::Le,
        Compare::Greater => CmpOp::Gt,
        Compare::GreaterOrEqual => CmpOp::Ge,
        Compare::Equal => return Ok(bsl_vm::ops::equal(v, right)),
        Compare::NotEqual => return Ok(!bsl_vm::ops::equal(v, right)),
    };
    Ok(bsl_vm::ops::compare(ex, op, v, right)?)
}

fn color_of(
    ex: &mut Execution,
    t: &TablePlan,
    resource: &str,
    v: &Value,
) -> CallResult<Option<String>> {
    let mut color = None;
    for a in &t.appearance {
        if !a.fields.iter().any(|f| fold(f) == fold(resource)) {
            continue;
        }
        let holds = match &a.filter {
            None => true,
            Some((field, c, right)) => {
                if fold(field) != fold(resource) {
                    return Err(no(&format!("отбор условного оформления по полю {field}")));
                }
                cmp_holds(ex, v, *c, right)?
            }
        };
        if holds {
            color = Some(a.text_color.clone());
        }
    }
    Ok(color)
}

pub(crate) fn number_text(
    ex: &mut Execution,
    v: &Value,
    format: Option<&str>,
) -> CallResult<String> {
    let s = match format {
        Some(f) => ex.call_global(
            "Формат",
            &mut [Arg::Val(v.clone()), Arg::Val(Value::from(f))],
        )?,
        None => v.clone(),
    };
    Ok(ex.present(&s)?.to_string_lossy())
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &Plan,
    t: &TablePlan,
    c: &Computed,
    details: Option<&crate::details::DetailsData>,
) -> CallResult<()> {
    let resource = plan
        .resources
        .get(t.resource)
        .map(|r| r.path.clone())
        .unwrap_or_default();
    let number_format = (c.scale > 0).then(|| format!("ЧДЦ={}", c.scale));
    let header = format_of(&Look {
        font: true,
        placement: Some("Wrap"),
        quick_change: true,
        ..Look::default()
    });
    let header_total = format_of(&Look {
        font: true,
        quick_change: true,
        ..Look::default()
    });
    let group = format_of(&Look {
        placement: Some("Wrap"),
        indent: Some(0),
        ..Look::default()
    });
    let empty = format_of(&Look {
        placement: Some("Block"),
        format: number_format.clone(),
        ..Look::default()
    });
    let total_label = format_of(&Look {
        font: true,
        ..Look::default()
    });
    let id = || -> Option<u32> { details.map(crate::details::DetailsData::new_number) };
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(width_format(72)),
        ..Sheet::default()
    };
    let nc = c.cols.len();
    let mut texts: Vec<Vec<(String, bool, bool)>> = vec![Vec::new(); nc + 2];
    let put = |sheet: &mut Sheet,
               texts: &mut Vec<Vec<(String, bool, bool)>>,
               r: u32,
               col: usize,
               text: &str,
               fmt: &Rc<Format>,
               id: Option<u32>,
               wrapped: bool| {
        if let Some(list) = texts.get_mut(col) {
            list.push((text.to_string(), wrapped, big_font(fmt)));
        }
        let cell = Cell {
            fmt: Some(fmt.clone()),
            text: vec![(String::new(), text.to_string())],
            details_id: id,
            ..Cell::default()
        };
        sheet
            .rows
            .entry(r)
            .or_default()
            .cells
            .insert(u32::try_from(col).unwrap_or(u32::MAX), cell);
    };
    let _table = id();
    put(
        &mut sheet,
        &mut texts,
        0,
        0,
        &t.row.title,
        &header,
        None,
        false,
    );
    let fv =
        |path: &str, title: &str, value: &Value, text: &str, kind| crate::details::FieldValue {
            path: path.to_string(),
            title: title.to_string(),
            value: value.clone(),
            text: text.to_string(),
            kind,
        };
    let group_kind = crate::details::FieldKind::Group;
    let resource_kind = crate::details::FieldKind::Resource;
    let mut header_ids = Vec::with_capacity(nc);
    for k in &c.cols {
        let col_group = id();
        let value_id = id();
        if let Some(d) = details {
            d.group(col_group, &[t.col.path.as_str()], &[]);
            d.values(
                value_id,
                vec![fv(&t.col.path, &t.col.title, &k.value, &k.text, group_kind)],
                &[col_group],
            );
        }
        header_ids.push(value_id);
    }
    if nc > 0 {
        let _ = (id(), id());
    }
    for (i, k) in c.cols.iter().enumerate() {
        put(
            &mut sheet,
            &mut texts,
            0,
            i + 1,
            &k.text,
            &header,
            header_ids.get(i).copied().flatten(),
            false,
        );
    }
    put(
        &mut sheet,
        &mut texts,
        0,
        nc + 1,
        "Итого",
        &header_total,
        None,
        false,
    );
    let header_marked = format_of(&Look {
        font: true,
        placement: Some("Wrap"),
        mark_negatives: true,
        quick_change: true,
        ..Look::default()
    });
    for i in 0..=nc {
        put(
            &mut sheet,
            &mut texts,
            1,
            i + 1,
            &t.resource_title,
            if t.no_columns {
                &header_marked
            } else {
                &header
            },
            None,
            true,
        );
    }
    let value_format = |ex: &mut Execution, v: &Value, font: bool| -> CallResult<Rc<Format>> {
        let color = color_of(ex, t, &resource, v)?;
        Ok(format_of(&Look {
            font,
            right: true,
            color,
            placement: Some("Block"),
            format: number_format.clone(),
            ..Look::default()
        }))
    };
    let mut r = 2u32;
    for (ri, k) in c.rows.iter().enumerate() {
        let row_group = id();
        let name_id = id();
        if let Some(d) = details {
            d.group(row_group, &[t.row.path.as_str()], &[]);
            d.values(
                name_id,
                vec![fv(&t.row.path, &t.row.title, &k.value, &k.text, group_kind)],
                &[row_group],
            );
        }
        put(
            &mut sheet, &mut texts, r, 0, &k.text, &group, name_id, false,
        );
        let mut ids: Vec<Option<u32>> = vec![None; nc];
        let row = c.cells.get(ri);
        for col in c.first.get(ri).into_iter().flatten() {
            if let Some(slot) = ids.get_mut(*col) {
                *slot = id();
            }
        }
        let total_id = id();
        for (ci, slot) in ids.iter_mut().enumerate() {
            let has = row.and_then(|row| row.get(ci)).is_some_and(Option::is_some);
            if !has {
                *slot = id();
            }
        }
        for ci in 0..nc {
            let sum = row.and_then(|row| row.get(ci)).cloned().flatten();
            let cell_id = ids.get(ci).copied().flatten();
            match sum {
                Some(v) => {
                    let text = number_text(ex, &v, number_format.as_deref())?;
                    let f = value_format(ex, &v, false)?;
                    if let Some(d) = details {
                        d.values(
                            cell_id,
                            vec![fv(&resource, &t.resource_title, &v, &text, resource_kind)],
                            &[name_id, header_ids.get(ci).copied().flatten()],
                        );
                    }
                    put(&mut sheet, &mut texts, r, ci + 1, &text, &f, cell_id, false);
                }
                None => put(
                    &mut sheet,
                    &mut texts,
                    r,
                    ci + 1,
                    "",
                    &empty,
                    cell_id,
                    false,
                ),
            }
        }
        match c.row_totals.get(ri).cloned().flatten() {
            Some(v) => {
                let text = number_text(ex, &v, number_format.as_deref())?;
                let f = value_format(ex, &v, false)?;
                if let Some(d) = details {
                    d.values(
                        total_id,
                        vec![fv(&resource, &t.resource_title, &v, &text, resource_kind)],
                        &[name_id],
                    );
                }
                put(
                    &mut sheet,
                    &mut texts,
                    r,
                    nc + 1,
                    &text,
                    &f,
                    total_id,
                    false,
                );
            }
            None => put(
                &mut sheet,
                &mut texts,
                r,
                nc + 1,
                "",
                &empty,
                total_id,
                false,
            ),
        }
        r += 1;
    }
    put(
        &mut sheet,
        &mut texts,
        r,
        0,
        "Итого",
        &total_label,
        None,
        false,
    );
    let totals: Vec<Option<Value>> = c
        .col_totals
        .iter()
        .cloned()
        .chain(std::iter::once(c.total.clone()))
        .collect();
    for (ci, v) in totals.into_iter().enumerate() {
        let cell_id = id();
        match v {
            Some(v) => {
                let text = number_text(ex, &v, number_format.as_deref())?;
                let f = value_format(ex, &v, true)?;
                put(&mut sheet, &mut texts, r, ci + 1, &text, &f, cell_id, false);
            }
            None => put(
                &mut sheet,
                &mut texts,
                r,
                ci + 1,
                "",
                &empty,
                cell_id,
                false,
            ),
        }
    }
    sheet.height = r + 1;
    sheet.merges.push(Merge {
        row: Some(0),
        col: Some(0),
        width: 0,
        height: 1,
    });
    let mut columns = ColumnSet {
        size: u32::try_from(nc + 2).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for (i, list) in texts.iter().enumerate() {
        columns.items.insert(
            u32::try_from(i).unwrap_or(u32::MAX),
            width_format(width_of(list)),
        );
    }
    let fixed = if plan.filters.is_empty() {
        sheet.columns.push(columns);
        "<fixedColumn>1</fixedColumn><fixedRow>2</fixedRow>".to_string()
    } else {
        let top = filter_block(ex, &mut sheet, &plan.filters, columns)?;
        format!(
            "<fixedColumn>1</fixedColumn><fixedColumnRow>{top}</fixedColumnRow><fixedRow>{}</fixedRow>",
            top + 2
        )
    };
    sheet.other.push((
        "viewSettings".to_string(),
        format!(
            "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
{fixed}<fixationPointColumn>0</fixationPointColumn>\
<fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
<topFixationPointRow>0</topFixationPointRow><screenBeginPointColumn>0</screenBeginPointColumn>\
<screenBeginPointRow>0</screenBeginPointRow><showNamedRowsAndColumns>false</showNamedRowsAndColumns>\
<showNamedRowsAndColumnsText>false</showNamedRowsAndColumnsText><currentLanguage/>\
<showComments>false</showComments></viewSettings>"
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

pub(crate) fn columns_id(ex: &mut Execution) -> CallResult<String> {
    let u = ex.construct_by_name("УникальныйИдентификатор", &mut [])?;
    Ok(ex.present(&u)?.to_string_lossy())
}

pub(crate) fn filter_lines(
    ex: &mut Execution,
    filters: &[crate::compose::FilterPlan],
) -> CallResult<Vec<String>> {
    let texts = filters
        .iter()
        .map(|f| filter_text(ex, f))
        .collect::<CallResult<Vec<String>>>()?;
    Ok(if texts.is_empty() {
        Vec::new()
    } else {
        vec![texts.join(" И\n")]
    })
}

fn filter_text(ex: &mut Execution, f: &crate::compose::FilterPlan) -> CallResult<String> {
    let kind = ex.present(&f.kind)?.to_string_lossy();
    Ok(format!(
        "{} {kind} {}",
        f.title,
        filter_value_text(ex, &f.value)?
    ))
}

fn filter_value_text(ex: &mut Execution, v: &Value) -> CallResult<String> {
    let text = match v {
        Value::Undefined | Value::Null => String::new(),
        Value::String(_) | Value::Bool(_) => ex.present(v)?.to_string_lossy(),
        Value::Number(_) | Value::Date(_) => {
            return Err(no("значение отбора число или дата"));
        }
        _ if crate::compose::is(v, "ValueList") => {
            let mut parts = Vec::new();
            for item in crate::compose::items(ex, v)? {
                let own = ex.get_member(&item, "Представление")?;
                let own = ex.present(&own)?.to_string_lossy();
                if !own.is_empty() {
                    parts.push(own);
                    continue;
                }
                let value = ex.get_member(&item, "Значение")?;
                parts.push(list_item_text(ex, &value)?);
            }
            parts.join("; ")
        }
        _ if ex.runtime().types().app_type(v.type_id()).is_some_and(|i| {
            i.name_ru
                .split_once('.')
                .is_some_and(|(k, _)| k.ends_with("Ссылка"))
        }) =>
        {
            ex.present(v)?.to_string_lossy()
        }
        _ => {
            let ty = ex
                .runtime()
                .types()
                .name(v.type_id(), bsl_vm::Lang::Ru)
                .to_string();
            return Err(no(&format!("значение отбора типа {ty}")));
        }
    };
    Ok(format!("\"{text}\""))
}

fn list_item_text(ex: &mut Execution, v: &Value) -> CallResult<String> {
    match v {
        Value::Undefined | Value::Null => Ok(String::new()),
        Value::Number(_) | Value::Date(_) => Err(no("значение списка отбора число или дата")),
        Value::String(_) | Value::Bool(_) => Ok(ex.present(v)?.to_string_lossy()),
        _ if ex.runtime().types().app_type(v.type_id()).is_some_and(|i| {
            i.name_ru
                .split_once('.')
                .is_some_and(|(k, _)| k.ends_with("Ссылка"))
        }) =>
        {
            Ok(ex.present(v)?.to_string_lossy())
        }
        _ => Err(no("значение списка отбора")),
    }
}

fn filter_block(
    ex: &mut Execution,
    sheet: &mut Sheet,
    filters: &[crate::compose::FilterPlan],
    mut table: ColumnSet,
) -> CallResult<u32> {
    let [f] = filters else {
        return Err(no("несколько элементов отбора в выводе"));
    };
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let tall = Rc::new(Format {
        items: vec![raw("height", "40")],
    });
    let top_only = Rc::new(Format {
        items: vec![raw("verticalAlignment", "Top")],
    });
    let label = Rc::new(Format {
        items: vec![
            ("font".to_string(), FormatItem::Font(FONT.to_string())),
            raw("verticalAlignment", "Top"),
        ],
    });
    let text = filter_text(ex, f)?;
    let block_id = columns_id(ex)?;
    let gap_id = columns_id(ex)?;
    let table_id = columns_id(ex)?;
    const TOP: u32 = 3;
    let rows = std::mem::take(&mut sheet.rows);
    for (r, mut row) in rows {
        row.columns_id = Some(table_id.clone());
        sheet.rows.insert(r + TOP, row);
    }
    for m in &mut sheet.merges {
        m.row = m.row.map(|r| r + TOP);
    }
    sheet.height += TOP;
    let cell = |fmt: &Rc<Format>, t: &str| Cell {
        fmt: Some(fmt.clone()),
        text: vec![(String::new(), t.to_string())],
        ..Cell::default()
    };
    let mut first = sheet_doc::model::Row {
        fmt: Some(tall.clone()),
        ..Default::default()
    };
    first.cells.insert(0, cell(&top_only, ""));
    sheet.rows.insert(0, first);
    let mut line = sheet_doc::model::Row {
        columns_id: Some(block_id.clone()),
        ..Default::default()
    };
    line.cells.insert(0, cell(&label, "Отбор:"));
    line.cells.insert(1, cell(&label, &text));
    sheet.rows.insert(1, line);
    let mut gap = sheet_doc::model::Row {
        columns_id: Some(gap_id.clone()),
        fmt: Some(tall),
        ..Default::default()
    };
    gap.cells.insert(0, cell(&top_only, ""));
    sheet.rows.insert(2, gap);
    sheet.columns.push(ColumnSet {
        size: 1,
        ..ColumnSet::default()
    });
    let mut block = ColumnSet {
        id: Some(block_id),
        size: 2,
        ..ColumnSet::default()
    };
    block.items.insert(
        0,
        width_format(width_of(&[("Отбор:".to_string(), false, true)])),
    );
    block
        .items
        .insert(1, width_format(width_of(&[(text, false, true)])));
    sheet.columns.push(block);
    sheet.columns.push(ColumnSet {
        id: Some(gap_id),
        size: 1,
        ..ColumnSet::default()
    });
    table.id = Some(table_id);
    sheet.columns.push(table);
    sheet
        .other
        .push(("vgLevels".to_string(), "<vgLevels>1</vgLevels>".to_string()));
    sheet.other.push((
        "vg".to_string(),
        "<vg><b>1</b><g>Begin</g></vg>".to_string(),
    ));
    Ok(TOP)
}
