use crate::compose::{
    OrderItem, Plan, Resource, Selection, SetField, elements, enum_name, fold, get, is, items_of,
    no, order_items_of, resource_of, selected_kind, skipped, used,
};
use crate::field::{Kind, path_of};
use bsl_vm::{Arg, BinOp, CallResult, CmpOp, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Merge, Sheet};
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
    if f.title.is_empty() {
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
    totals: &[(String, String)],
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

pub(crate) fn key_of(keys: &mut Vec<Key>, value: Value, text: String) -> usize {
    match keys
        .iter()
        .position(|k| bsl_vm::ops::equal(&k.value, &value))
    {
        Some(i) => i,
        None => {
            keys.push(Key { value, text });
            keys.len() - 1
        }
    }
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, t: &TablePlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let resource = plan
        .resources
        .get(t.resource)
        .map(|r| r.path.clone())
        .unwrap_or_default();
    let scale = fraction_digits(ex, &result, &resource)?;
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut rows: Vec<Key> = Vec::new();
    let mut cols: Vec<Key> = Vec::new();
    let mut records: Vec<(usize, usize, Value)> = Vec::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut keys = [0usize; 2];
        for (k, (axis, list)) in [(&t.row, &mut rows), (&t.col, &mut cols)]
            .into_iter()
            .enumerate()
            .take(if t.no_columns { 1 } else { 2 })
        {
            let value = ex.get_member(&sel, &axis.path)?;
            let shown = match &axis.presentation {
                Some(p) => ex.get_member(&sel, p)?,
                None => value.clone(),
            };
            let text = ex.present(&shown)?.to_string_lossy();
            if let Some(slot) = keys.get_mut(k) {
                *slot = key_of(list, value, text);
            }
        }
        let v = ex.get_member(&sel, &resource)?;
        if matches!(v, Value::Null | Value::Undefined) {
            continue;
        }
        records.push((keys[0], keys[1], v));
    }
    let row_order = sorted(ex, &rows, &t.row)?;
    let col_order = sorted(ex, &cols, &t.col)?;
    let row_at = position_map(&row_order, rows.len());
    let col_at = position_map(&col_order, cols.len());
    let (nr, nc) = (rows.len(), cols.len());
    let mut cells = vec![vec![None; nc]; nr];
    let mut first: Vec<Vec<usize>> = vec![Vec::new(); nr];
    let mut row_totals = vec![None; nr];
    let mut col_totals = vec![None; nc];
    let mut total = None;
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
    Ok(Computed {
        rows: pick(&rows, &row_order),
        cols: pick(&cols, &col_order),
        cells,
        first,
        row_totals,
        col_totals,
        total,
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

pub(crate) fn sorted(ex: &mut Execution, keys: &[Key], axis: &Axis) -> CallResult<Vec<usize>> {
    let by_text = axis.presentation.is_some();
    let key = |k: &Key| {
        if by_text {
            Value::from(k.text.as_str())
        } else {
            k.value.clone()
        }
    };
    let mut order: Vec<usize> = (0..keys.len()).collect();
    for i in 1..order.len() {
        let mut j = i;
        while j > 0 {
            let (Some(a), Some(b)) = (
                order.get(j - 1).and_then(|i| keys.get(*i)),
                order.get(j).and_then(|i| keys.get(*i)),
            ) else {
                break;
            };
            let (x, y) = (key(a), key(b));
            let (x, y) = if axis.desc { (x, y) } else { (y, x) };
            let before = match (&x, &y) {
                _ if bsl_vm::ops::equal(&x, &y) => false,
                (Value::Null, _) => true,
                (_, Value::Null) => false,
                _ => bsl_vm::ops::compare(ex, CmpOp::Lt, &x, &y)?,
            };
            if !before {
                break;
            }
            order.swap(j - 1, j);
            j -= 1;
        }
    }
    Ok(order)
}

pub(crate) fn fraction_digits(ex: &mut Execution, result: &Value, name: &str) -> CallResult<u32> {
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
    pub indent: bool,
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
    if l.indent {
        items.push(raw("indent", "0"));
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

pub(crate) fn width_of(texts: &[(String, bool)]) -> u32 {
    let mut chars = 0usize;
    for (t, wrapped) in texts {
        let n = if *wrapped {
            t.split(' ').map(|w| w.chars().count()).max().unwrap_or(0)
        } else {
            t.chars().count()
        };
        chars = chars.max(n);
    }
    let w = u32::try_from(chars).unwrap_or(u32::MAX).saturating_mul(89) / 10;
    w.max(53)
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
        indent: true,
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
    let mut texts: Vec<Vec<(String, bool)>> = vec![Vec::new(); nc + 2];
    let put = |sheet: &mut Sheet,
               texts: &mut Vec<Vec<(String, bool)>>,
               r: u32,
               col: usize,
               text: &str,
               fmt: &Rc<Format>,
               id: Option<u32>,
               wrapped: bool| {
        if let Some(list) = texts.get_mut(col) {
            list.push((text.to_string(), wrapped));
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
    let mut header_ids = Vec::with_capacity(nc);
    for _ in 0..nc {
        let _group = id();
        header_ids.push(id());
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
        let _group = id();
        let name_id = id();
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

fn filter_value_text(ex: &mut Execution, v: &Value) -> CallResult<String> {
    let quoted = matches!(v, Value::String(_))
        || ex.runtime().types().app_type(v.type_id()).is_some_and(|i| {
            i.name_ru
                .split_once('.')
                .is_some_and(|(k, _)| k.ends_with("Ссылка"))
        });
    if !quoted {
        return Err(no("значение отбора не ссылка и не строка"));
    }
    Ok(format!("\"{}\"", ex.present(v)?.to_string_lossy()))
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
    let text = format!("{} Равно {}", f.title, filter_value_text(ex, &f.value)?);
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
    block
        .items
        .insert(0, width_format(width_of(&[("Отбор:".to_string(), false)])));
    block
        .items
        .insert(1, width_format(width_of(&[(text, false)])));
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
