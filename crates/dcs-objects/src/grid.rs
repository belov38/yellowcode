use crate::compose::{
    OrderItem, SetField, elements, enum_name, fold, get, is, items_of, no, order_items_of, skipped,
    text, used,
};
use crate::field::{Kind, path_of};
use crate::table::{fraction_digits, number_text};
use bsl_vm::{Arg, CallResult, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Merge, Row, Sheet};
use std::rc::Rc;

const START_OF_DAY: &str = ".ДатыНачала.НачалоДня";
const MAX_WIDTH_UNIT: u32 = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub font: Option<String>,
    pub color: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct GridCell {
    pub title: String,
    pub path: String,
    pub presentation: Option<String>,
    pub start_of_day: bool,
    pub format: Option<String>,
    pub resource: bool,
    pub agg: crate::aggregate::Agg,
    pub head: Look,
    pub rec: Look,
}

#[derive(Clone, Debug)]
pub(crate) struct GridCol {
    pub cells: Vec<GridCell>,
    pub max_width: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct GridPlan {
    pub cols: Vec<GridCol>,
    pub height: usize,
}

impl GridPlan {
    pub(crate) fn paths(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in self.cols.iter().flat_map(|c| &c.cells) {
            if !out.iter().any(|p| fold(p) == fold(&c.path)) {
                out.push(c.path.clone());
            }
        }
        out
    }

    pub(crate) fn set_presentations(&mut self, f: impl Fn(&str) -> Option<String>) {
        for c in self.cols.iter_mut().flat_map(|c| &mut c.cells) {
            c.presentation = f(&c.path);
        }
    }

    fn has_total(&self) -> bool {
        self.cols.iter().flat_map(|c| &c.cells).any(|c| c.resource)
    }
}

struct Resolved {
    title: String,
    path: String,
    start_of_day: bool,
}

struct Appearance {
    fields: Vec<String>,
    in_group: bool,
    in_header: bool,
    in_overall: bool,
    font: Option<String>,
    color: Option<String>,
    format: Option<String>,
    max_width: Option<u32>,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    ex: &mut Execution,
    schema: &Value,
    item: &Value,
    settings: &Value,
    query: &str,
    fields: &[SetField],
    totals: &[crate::compose::Total],
) -> CallResult<GridPlan> {
    skipped(item)?;
    if !items_of(ex, item, "Структура")?.is_empty() {
        return Err(no("структура группы детальных записей"));
    }
    for (owner, what) in [(item, "группы детальных записей"), (settings, "настроек")]
    {
        for f in elements(ex, owner, "Отбор")? {
            if used(ex, &f)? {
                return Err(no(&format!("отбор {what}")));
            }
        }
        if order_items_of(ex, owner, "Порядок")?
            .iter()
            .any(|o| !matches!(o, OrderItem::Auto))
        {
            return Err(no(&format!("порядок {what}")));
        }
    }
    for a in elements(ex, item, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление группы детальных записей"));
        }
    }
    let user_fields = user_fields(settings)?;
    let appearance = appearance(ex, settings)?;
    let mut cols: Vec<GridCol> = Vec::new();
    for s in elements(ex, item, "Выбор")? {
        if !used(ex, &s)? {
            continue;
        }
        let stack: Vec<(Value, String)> = if is(&s, "DataCompositionSelectedField") {
            vec![(get(ex, &s, "Поле")?, text(ex, &s, "Заголовок")?)]
        } else if is(&s, "DataCompositionSelectedFieldGroup") {
            let placement = get(ex, &s, "Расположение")?;
            if bsl_stdlib::enums::as_enum_value(&placement).map(|e| e.name_en())
                != Some("Vertically")
            {
                return Err(no("группа выбранных полей не по вертикали"));
            }
            let mut out = Vec::new();
            for f in items_of(ex, &s, "Элементы")? {
                if !used(ex, &f)? {
                    continue;
                }
                if !is(&f, "DataCompositionSelectedField") {
                    return Err(no("группа в группе выбранных полей"));
                }
                out.push((get(ex, &f, "Поле")?, text(ex, &f, "Заголовок")?));
            }
            out
        } else {
            return Err(no("выбор группы детальных записей"));
        };
        if stack.is_empty() {
            continue;
        }
        let mut cells = Vec::new();
        let mut max_width = None;
        for (field, title) in stack {
            let selected = path_of(&field, Kind::Field).unwrap_or_default();
            let r = resolve(ex, &selected, &title, query, fields, &user_fields)?;
            let total = totals.iter().find(|t| fold(&t.path) == fold(&r.path));
            let resource = total.is_some();
            let agg = total.map_or(crate::aggregate::Agg::Sum, |t| t.agg);
            let mut cell = GridCell {
                title: r.title,
                path: r.path,
                presentation: None,
                start_of_day: r.start_of_day,
                format: r.start_of_day.then(|| "ДЛФ=D".to_string()),
                resource,
                agg,
                head: Look::default(),
                rec: Look::default(),
            };
            for a in appearance.iter().filter(|a| {
                a.fields.is_empty() || a.fields.iter().any(|f| fold(f) == fold(&selected))
            }) {
                if a.in_header {
                    cell.head.font = a.font.clone().or(cell.head.font.take());
                    cell.head.color = a.color.clone().or(cell.head.color.take());
                }
                if a.in_group {
                    cell.rec.font = a.font.clone().or(cell.rec.font.take());
                    cell.rec.color = a.color.clone().or(cell.rec.color.take());
                    if let Some(f) = &a.format {
                        if cell.format.is_some() {
                            return Err(no(&format!("формат поля {selected} дважды")));
                        }
                        cell.format = Some(f.clone());
                    }
                }
                if a.in_overall
                    && resource
                    && (a.font.is_some() || a.color.is_some() || a.format.is_some())
                {
                    return Err(no("условное оформление итога"));
                }
                if let Some(w) = a.max_width {
                    max_width = Some(w);
                }
            }
            crate::records::presentation_template(schema, &cell.path)?;
            cells.push(cell);
        }
        cols.push(GridCol { cells, max_width });
    }
    if cols.is_empty() {
        return Err(no("детальные записи без выбранных полей"));
    }
    let height = cols.iter().map(|c| c.cells.len()).max().unwrap_or(1);
    if cols
        .iter()
        .any(|c| c.cells.len() != 1 && c.cells.len() != height)
    {
        return Err(no("группа выбранных полей другой высоты"));
    }
    let plan = GridPlan { cols, height };
    if plan.has_total() {
        let first = plan
            .cols
            .iter()
            .position(|c| c.cells.iter().any(|x| x.resource))
            .unwrap_or(0);
        if first == 0 {
            return Err(no("ресурс в первой колонке"));
        }
        if plan
            .cols
            .iter()
            .any(|c| c.cells.len() > 1 && c.cells.iter().any(|x| x.resource))
        {
            return Err(no("ресурс в группе выбранных полей"));
        }
    }
    Ok(plan)
}

fn mark(v: &Value, name: &str) -> Option<String> {
    let node = v.as_object().and_then(crate::node::rc_of_obj)?;
    match node.prop_value(name) {
        Some(Value::String(s)) => Some(s.to_string_lossy()),
        _ => None,
    }
}

fn user_fields(settings: &Value) -> CallResult<Vec<(String, String, String)>> {
    let Some(xml) = mark(settings, crate::xml::USER_FIELDS) else {
        return Ok(Vec::new());
    };
    let doc = roxmltree::Document::parse(&xml).map_err(|_| no("XML пользовательских полей"))?;
    let child = |e: roxmltree::Node, n: &str| -> String {
        e.children()
            .find(|c| c.is_element() && c.tag_name().name() == n)
            .and_then(|c| c.text())
            .unwrap_or("")
            .trim()
            .to_string()
    };
    let mut out = Vec::new();
    for e in doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        let ty = e
            .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            .unwrap_or("");
        if !ty.ends_with("UserFieldExpression") {
            return Err(no("пользовательское поле не выражение"));
        }
        let title = e
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "title")
            .map(|t| {
                t.descendants()
                    .find(|d| d.is_element() && d.tag_name().name() == "content")
                    .and_then(|d| d.text())
                    .or_else(|| t.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        out.push((
            child(e, "dataPath"),
            title,
            format!(
                "{}\u{1}{}",
                child(e, "detailExpression"),
                child(e, "totalExpression")
            ),
        ));
    }
    Ok(out)
}

fn resolve(
    ex: &mut Execution,
    selected: &str,
    title: &str,
    query: &str,
    fields: &[SetField],
    user_fields: &[(String, String, String)],
) -> CallResult<Resolved> {
    let set_field = |p: &str| fields.iter().find(|f| fold(&f.path) == fold(p));
    let (path, start_of_day, own_title) = if let Some(base) = selected.strip_suffix(START_OF_DAY) {
        (base.to_string(), true, None)
    } else if let Some(u) = user_fields.iter().find(|u| fold(&u.0) == fold(selected)) {
        let (detail, total) = u.2.split_once('\u{1}').unwrap_or((u.2.as_str(), ""));
        if !total.is_empty() {
            return Err(no(&format!(
                "пользовательское поле {selected} с выражением итога"
            )));
        }
        if set_field(detail.trim()).is_none() {
            return Err(no(&format!("выражение пользовательского поля {selected}")));
        }
        (detail.trim().to_string(), false, Some(u.1.clone()))
    } else {
        (selected.to_string(), false, None)
    };
    let f = set_field(&path).ok_or_else(|| no(&format!("поле {selected} вне набора")))?;
    if fold(&f.column) != fold(&f.path) {
        return Err(no(&format!("поле {selected} не колонка запроса")));
    }
    let title = if !title.is_empty() {
        title.to_string()
    } else if let Some(t) = own_title.filter(|t| !t.is_empty()) {
        t
    } else if !f.title.is_empty() {
        f.title.clone()
    } else {
        match crate::detail::synonym(ex, query, &f.column)? {
            Some(t) => t,
            None => crate::quick::title_of_name(&f.path),
        }
    };
    Ok(Resolved {
        title,
        path: f.path.clone(),
        start_of_day,
    })
}

fn appearance(ex: &mut Execution, settings: &Value) -> CallResult<Vec<Appearance>> {
    let mut out = Vec::new();
    for a in elements(ex, settings, "УсловноеОформление")? {
        if !used(ex, &a)? {
            continue;
        }
        for f in elements(ex, &a, "Отбор")? {
            if used(ex, &f)? {
                return Err(no("условное оформление с отбором"));
            }
        }
        let mut fields = Vec::new();
        for f in elements(ex, &a, "Поля")? {
            if !used(ex, &f)? {
                continue;
            }
            fields.push(path_of(&get(ex, &f, "Поле")?, Kind::Field).unwrap_or_default());
        }
        let use_in = |ex: &mut Execution, name: &str| -> CallResult<bool> {
            Ok(enum_name(&get(ex, &a, name)?) != Some("DontUse"))
        };
        let mut x = Appearance {
            fields,
            in_group: use_in(ex, "UseInGroup")?,
            in_header: use_in(ex, "UseInFieldsHeader")?,
            in_overall: use_in(ex, "UseInOverall")?,
            font: None,
            color: None,
            format: None,
            max_width: None,
        };
        for p in elements(ex, &a, "Оформление")? {
            if !used(ex, &p)? {
                continue;
            }
            let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
            match name.as_str() {
                "ЦветТекста" => x.color = Some(web_color(&p)?),
                "Шрифт" => x.font = Some(font(&p)?),
                "Формат" => {
                    let v = get(ex, &p, "Значение")?;
                    x.format = Some(ex.present(&v)?.to_string_lossy());
                }
                "МаксимальнаяШирина" => {
                    let v = get(ex, &p, "Значение")?;
                    let Value::Number(n) = v else {
                        return Err(no("максимальная ширина не число"));
                    };
                    let n = u32::try_from(n.to_i64().unwrap_or(0)).unwrap_or(0);
                    x.max_width = Some(n.saturating_mul(MAX_WIDTH_UNIT));
                }
                other => return Err(no(&format!("условное оформление {other}"))),
            }
        }
        out.push(x);
    }
    Ok(out)
}

fn web_color(p: &Value) -> CallResult<String> {
    let raw = mark(p, crate::xml::VALUE_RAW).ok_or_else(|| no("цвет оформления"))?;
    let doc = roxmltree::Document::parse(&raw).map_err(|_| no("цвет оформления"))?;
    let el = doc.root_element();
    let t = el.text().unwrap_or("").trim();
    let (prefix, name) = t.split_once(':').ok_or_else(|| no("цвет оформления"))?;
    let web = "http://v8.1c.ru/8.1/data/ui/colors/web";
    if el.lookup_namespace_uri(Some(prefix)) != Some(web) {
        return Err(no("цвет оформления не web"));
    }
    Ok(format!(
        "<textColor xmlns:d8p1=\"{web}\">d8p1:{name}</textColor>"
    ))
}

fn font(p: &Value) -> CallResult<String> {
    let raw = mark(p, crate::xml::VALUE_RAW).ok_or_else(|| no("шрифт оформления"))?;
    let doc = roxmltree::Document::parse(&raw).map_err(|_| no("шрифт оформления"))?;
    let el = doc.root_element();
    let r = el.attribute("ref").unwrap_or("");
    let sys = r
        .split_once(':')
        .filter(|(pfx, _)| {
            el.lookup_namespace_uri(Some(pfx)) == Some("http://v8.1c.ru/8.1/data/ui/fonts/system")
        })
        .map(|(_, n)| n);
    let height = el.attribute("height").unwrap_or("");
    if sys != Some("DefaultGUIFont")
        || el.attribute("kind") != Some("WindowsFont")
        || height.is_empty()
    {
        return Err(no("шрифт оформления"));
    }
    let flag = |n: &str| el.attribute(n).unwrap_or("false");
    Ok(format!(
        "<font faceName=\"Arial\" height=\"{height}\" bold=\"{}\" italic=\"{}\" underline=\"{}\" strikeout=\"{}\" kind=\"Absolute\" scale=\"100\"/>",
        flag("bold"),
        flag("italic"),
        flag("underline"),
        flag("strikeout")
    ))
}

pub(crate) struct Computed {
    pub rows: Vec<Vec<String>>,
    pub values: Vec<Vec<Value>>,
    pub numbers: Vec<Option<Option<String>>>,
    pub totals: Vec<Option<String>>,
}

pub(crate) fn compute(
    ex: &mut Execution,
    plan: &crate::compose::Plan,
    g: &GridPlan,
) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let columns = get(ex, &result, "Колонки")?;
    let cells: Vec<&GridCell> = g.cols.iter().flat_map(|c| &c.cells).collect();
    let mut numbers = Vec::with_capacity(cells.len());
    for c in &cells {
        let col = ex.call_method(
            &columns,
            "Найти",
            &mut [Arg::Val(Value::from(c.path.as_str()))],
            true,
        )?;
        let td = get(ex, &col, "ТипЗначения")?;
        let types = bsl_stdlib::type_description_of(&td)
            .map(|t| t.types().to_vec())
            .unwrap_or_default();
        numbers.push(
            if types.contains(&bsl_vm::TypeId::NUMBER) && !c.start_of_day {
                let scale = fraction_digits(ex, &result, &c.path)?;
                Some((scale > 0).then(|| format!("ЧДЦ={scale}")))
            } else {
                None
            },
        );
    }
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut rows = Vec::new();
    let mut values = Vec::new();
    let mut sums: Vec<crate::aggregate::Acc> = cells
        .iter()
        .map(|c| crate::aggregate::Acc::new(c.agg))
        .collect();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut row = Vec::with_capacity(cells.len());
        let mut vals = Vec::with_capacity(cells.len());
        for (i, c) in cells.iter().enumerate() {
            let raw = ex.get_member(&sel, &c.path)?;
            if c.resource
                && let Some(slot) = sums.get_mut(i)
            {
                slot.add(ex, &raw)?;
            }
            let v = if c.start_of_day {
                ex.call_global("НачалоДня", &mut [Arg::Val(raw.clone())])?
            } else {
                raw.clone()
            };
            let text = match (&c.format, numbers.get(i).and_then(Option::as_ref)) {
                (Some(f), _) => number_text(ex, &v, Some(f))?,
                (None, Some(nf)) if matches!(v, Value::Number(_)) => {
                    number_text(ex, &v, nf.as_deref())?
                }
                _ => match &c.presentation {
                    Some(p) => {
                        let pv = ex.get_member(&sel, p)?;
                        ex.present(&pv)?.to_string_lossy()
                    }
                    None => ex.present(&v)?.to_string_lossy(),
                },
            };
            row.push(text);
            vals.push(v);
        }
        rows.push(row);
        values.push(vals);
    }
    let mut totals = Vec::with_capacity(cells.len());
    for (i, c) in cells.iter().enumerate() {
        totals.push(if c.resource {
            let v = match sums.get(i) {
                Some(a) => a.value()?,
                None => Value::Null,
            };
            let nf = match c.agg {
                crate::aggregate::Agg::Count
                | crate::aggregate::Agg::CountDistinct
                | crate::aggregate::Agg::Avg => Some(String::new()),
                _ => numbers.get(i).cloned().flatten().flatten(),
            };
            Some(match &v {
                Value::Number(_) => number_text(ex, &v, nf.as_deref())?,
                Value::Null => String::new(),
                _ => ex.present(&v)?.to_string_lossy(),
            })
        } else {
            None
        });
    }
    Ok(Computed {
        rows,
        values,
        numbers,
        totals,
    })
}

fn raw(n: &str, v: &str) -> (String, FormatItem) {
    (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")))
}

fn cell_format(
    look: &Look,
    right: bool,
    placement: Option<&str>,
    format: Option<&str>,
    indent: bool,
) -> Rc<Format> {
    let mut items = Vec::new();
    if let Some(f) = &look.font {
        items.push(("font".to_string(), FormatItem::Font(f.clone())));
    }
    if right {
        items.push(raw("horizontalAlignment", "Right"));
    }
    items.push(raw("verticalAlignment", "Top"));
    if let Some(c) = &look.color {
        items.push(("textColor".to_string(), FormatItem::Raw(c.clone())));
    }
    if let Some(p) = placement {
        items.push(raw("textPlacement", p));
    }
    if let Some(f) = format {
        items.push((
            "format".to_string(),
            FormatItem::Raw(format!(
                "<format><v8:item><v8:lang>#</v8:lang><v8:content>{}</v8:content></v8:item></format>",
                f.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
            )),
        ));
    }
    if indent {
        items.push(raw("indent", "0"));
    }
    Rc::new(Format { items })
}

fn face(font: Option<&str>) -> crate::widths::Face {
    match font {
        Some(f) if f.contains("height=\"10\"") => crate::widths::Face::Arial10,
        _ => crate::widths::Face::Arial8,
    }
}

pub(crate) fn write(
    ex: &mut Execution,
    sheet: &mut Sheet,
    top: u32,
    g: &GridPlan,
    c: &Computed,
    details: Option<&crate::details::DetailsData>,
) -> CallResult<u32> {
    let id = || -> Option<u32> { details.map(crate::details::DetailsData::new_number) };
    let put =
        |sheet: &mut Sheet, r: u32, col: usize, text: &str, fmt: Rc<Format>, id: Option<u32>| {
            let cell = Cell {
                fmt: Some(fmt),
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
    let sep_id = crate::table::columns_id(ex)?;
    let top_only = cell_format(&Look::default(), false, None, None, false);
    sheet.rows.insert(
        top,
        Row {
            columns_id: Some(sep_id.clone()),
            fmt: Some(Rc::new(Format {
                items: vec![raw("height", "40")],
            })),
            ..Row::default()
        },
    );
    put(sheet, top, 0, "", top_only.clone(), None);
    sheet.columns.push(ColumnSet {
        id: Some(sep_id),
        size: 1,
        ..ColumnSet::default()
    });
    let grid_id = crate::table::columns_id(ex)?;
    let h = u32::try_from(g.height).unwrap_or(1);
    let mut r = top + 1;
    let mut merges = Vec::new();
    let mark_row = |sheet: &mut Sheet, r: u32| {
        sheet.rows.entry(r).or_default().columns_id = Some(grid_id.clone());
    };
    for k in 0..h {
        mark_row(sheet, r + k);
    }
    for (ci, col) in g.cols.iter().enumerate() {
        for (k, cell) in col.cells.iter().enumerate() {
            let f = cell_format(&cell.head, false, Some("Wrap"), None, false);
            put(
                sheet,
                r + u32::try_from(k).unwrap_or(0),
                ci,
                &cell.title,
                f,
                None,
            );
        }
        if col.cells.len() == 1 && h > 1 {
            merges.push((r, ci, h - 1));
        }
    }
    r += h;
    let _group = id();
    let formats: Vec<Rc<Format>> = g
        .cols
        .iter()
        .enumerate()
        .flat_map(|(ci, col)| col.cells.iter().enumerate().map(move |(k, x)| (ci, k, x)))
        .zip(&c.numbers)
        .map(|((ci, k, x), n)| match n {
            Some(nf) => cell_format(
                &x.rec,
                true,
                Some("Block"),
                x.format.as_deref().or(nf.as_deref()),
                false,
            ),
            None => cell_format(
                &x.rec,
                false,
                Some("Wrap"),
                x.format.as_deref(),
                ci == 0 && k == 0,
            ),
        })
        .collect();
    for (ri, row) in c.rows.iter().enumerate() {
        for k in 0..h {
            mark_row(sheet, r + k);
        }
        let mut i = 0usize;
        for (ci, col) in g.cols.iter().enumerate() {
            for (k, cell) in col.cells.iter().enumerate() {
                let (Some(text), Some(fmt)) = (row.get(i), formats.get(i)) else {
                    continue;
                };
                let cell_id = id();
                if let (Some(d), Some(v)) = (details, c.values.get(ri).and_then(|vs| vs.get(i))) {
                    d.values(
                        cell_id,
                        vec![crate::details::FieldValue {
                            path: cell.path.clone(),
                            title: cell.title.clone(),
                            value: v.clone(),
                            text: text.clone(),
                            kind: if cell.resource {
                                crate::details::FieldKind::Resource
                            } else {
                                crate::details::FieldKind::Detail
                            },
                        }],
                        &[],
                    );
                }
                put(
                    sheet,
                    r + u32::try_from(k).unwrap_or(0),
                    ci,
                    text,
                    fmt.clone(),
                    cell_id,
                );
                i += 1;
            }
            if col.cells.len() == 1 && h > 1 {
                merges.push((r, ci, h - 1));
            }
        }
        r += h;
    }
    let mut total_merge = None;
    if g.has_total() {
        mark_row(sheet, r);
        put(sheet, r, 0, "Итого", top_only.clone(), None);
        let mut i = 0usize;
        let mut first = None;
        for (ci, col) in g.cols.iter().enumerate() {
            for _ in &col.cells {
                if let (Some(Some(t)), Some(fmt)) = (c.totals.get(i), formats.get(i)) {
                    first.get_or_insert(ci);
                    put(sheet, r, ci, t, fmt.clone(), id());
                }
                i += 1;
            }
        }
        total_merge = first.filter(|f| *f > 1).map(|first| Merge {
            row: Some(r),
            col: Some(0),
            width: u32::try_from(first - 1).unwrap_or(0),
            height: 0,
        });
        r += 1;
    }
    merges.sort_by_key(|(r, c, _)| (*r, *c));
    for (row, col, height) in merges {
        sheet.merges.push(Merge {
            row: Some(row),
            col: Some(u32::try_from(col).unwrap_or(0)),
            width: 0,
            height,
        });
    }
    sheet.merges.extend(total_merge);
    let mut set = ColumnSet {
        id: Some(grid_id),
        size: u32::try_from(g.cols.len()).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    let mut i = 0usize;
    let mut starts = Vec::new();
    for col in &g.cols {
        starts.push(i);
        i += col.cells.len();
    }
    for (ci, col) in g.cols.iter().enumerate() {
        let mut w = 0u32;
        for (k, cell) in col.cells.iter().enumerate() {
            w = w.max(crate::widths::title_width(
                face(cell.head.font.as_deref()),
                &cell.title,
            ));
            let at = starts.get(ci).copied().unwrap_or(0) + k;
            for row in &c.rows {
                if let Some(t) = row.get(at) {
                    w = w.max(crate::widths::text_width(face(cell.rec.font.as_deref()), t));
                }
            }
            if let Some(Some(t)) = c.totals.get(at) {
                w = w.max(crate::widths::text_width(crate::widths::Face::Arial8, t));
            }
        }
        if let Some(m) = col.max_width {
            w = w.min(m);
        }
        set.items.insert(
            u32::try_from(ci).unwrap_or(u32::MAX),
            crate::table::width_format(w),
        );
    }
    sheet.columns.push(set);
    Ok(r)
}
