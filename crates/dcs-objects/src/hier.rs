use crate::appearance::{Style, Template};
use crate::compose::{
    OrderItem, Plan, SetField, elements, enum_name, fold, get, is, items_of, no, order_items_of,
    skipped, text, used,
};
use crate::field::{Kind, path_of};
use crate::table::{fraction_digits, number_text, width_format};
use crate::widths::{Face, text_width, title_width};
use bsl_vm::{Arg, CallResult, Execution, Value, ops::CmpOp};
use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Merge, Row, Sheet};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(crate) struct HierColumn {
    pub path: String,
    pub title: String,
    pub presentation: Option<String>,
    pub right: bool,
    pub fixed: Option<u32>,
    pub expr: Option<(String, String)>,
    pub pic_center: bool,
    pub chrc: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct HierPlan {
    pub group: String,
    pub group_title: String,
    pub columns: Vec<HierColumn>,
    pub template: std::sync::Arc<Template>,
}

pub(crate) fn is_hier(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionGroup") {
        return Ok(false);
    }
    for g in elements(ex, item, "ПоляГруппировки")? {
        if used(ex, &g)? && enum_name(&get(ex, &g, "ТипГруппировки")?) == Some("HierarchyOnly")
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn auto_order_only(ex: &mut Execution, item: &Value, what: &str) -> CallResult<()> {
    if order_items_of(ex, item, "Порядок")?
        .iter()
        .any(|o| !matches!(o, OrderItem::Auto))
    {
        return Err(no(&format!("порядок {what}")));
    }
    for f in elements(ex, item, "Отбор")? {
        if used(ex, &f)? {
            return Err(no(&format!("отбор {what}")));
        }
    }
    for a in elements(ex, item, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no(&format!("условное оформление {what}")));
        }
    }
    for p in elements(ex, item, "ПараметрыВывода")? {
        if used(ex, &p)? {
            return Err(no(&format!("параметры вывода {what}")));
        }
    }
    Ok(())
}

fn set_field(ex: &mut Execution, schema: &Value, path: &str) -> CallResult<Option<Value>> {
    let sets = items_of(ex, schema, "НаборыДанных")?;
    let Some(set) = sets.first() else {
        return Ok(None);
    };
    for f in items_of(ex, set, "Поля")? {
        if fold(&text(ex, &f, "ПутьКДанным")?) == fold(path) {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

fn module_call(e: &str, path: &str) -> Option<(String, String)> {
    let (call, rest) = e.split_once('(')?;
    let arg = rest.strip_suffix(')')?.trim();
    if fold(arg) != fold(path) {
        return None;
    }
    let (module, function) = call.trim().split_once('.')?;
    let ok = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_');
    (ok(module) && ok(function)).then(|| (module.to_string(), function.to_string()))
}

fn number(v: &Value) -> Option<u32> {
    match v {
        Value::Number(n) => n.to_i64().and_then(|n| u32::try_from(n).ok()),
        _ => None,
    }
}

pub(crate) fn plan(
    ex: &mut Execution,
    schema: &Value,
    item: &Value,
    settings: &Value,
    fields: &[SetField],
    template: std::sync::Arc<Template>,
) -> CallResult<HierPlan> {
    if template.name != "Antique" {
        return Err(no(&format!(
            "группировка иерархии в оформлении {}",
            template.name
        )));
    }
    skipped(item)?;
    auto_order_only(ex, item, "группировки иерархии")?;
    if !order_items_of(ex, settings, "Порядок")?.is_empty() {
        return Err(no("порядок настроек над группировкой иерархии"));
    }
    for a in elements(ex, settings, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление настроек над группировкой иерархии"));
        }
    }
    let mut group = None;
    for g in elements(ex, item, "ПоляГруппировки")? {
        if !used(ex, &g)? {
            continue;
        }
        if group.is_some() {
            return Err(no("группировка иерархии не по одному полю"));
        }
        if enum_name(&get(ex, &g, "ТипГруппировки")?) != Some("HierarchyOnly") {
            return Err(no("группировка иерархии с полем другого типа"));
        }
        let path = path_of(&get(ex, &g, "Поле")?, Kind::Field)
            .ok_or_else(|| no("группировка иерархии не по полю"))?;
        group = Some(path);
    }
    let group = group.ok_or_else(|| no("группировка иерархии без поля"))?;
    let group_field = fields
        .iter()
        .find(|f| fold(&f.path) == fold(&group))
        .ok_or_else(|| no(&format!("поле группировки {group} вне набора")))?;
    if fold(&group_field.column) != fold(&group_field.path) {
        return Err(no(&format!("поле группировки {group} не колонка запроса")));
    }
    let group_title = crate::table::title_of(group_field);
    let children = items_of(ex, item, "Структура")?;
    let [records] = children.as_slice() else {
        return Err(no("группировка иерархии не над одной группой записей"));
    };
    if !crate::detail::is_detail(ex, records)? {
        return Err(no("группировка иерархии над группировкой"));
    }
    skipped(records)?;
    auto_order_only(ex, records, "записей группировки иерархии")?;
    if !items_of(ex, records, "Структура")?.is_empty() {
        return Err(no("структура записей группировки иерархии"));
    }
    let paths = crate::compose::selected(ex, records)?;
    if paths.is_empty() {
        return Err(no("записи группировки иерархии без выбранных полей"));
    }
    let mut columns = Vec::new();
    for path in paths {
        if let Some((base, rest)) = path.split_once(".[") {
            let id = rest
                .strip_suffix(']')
                .filter(|id| brace::Guid::parse(id).is_some())
                .ok_or_else(|| no(&format!("поле {path}")))?;
            if fold(base) != fold(&group_field.path) {
                return Err(no(&format!("характеристика {path} не поля группировки")));
            }
            columns.push(HierColumn {
                path: path.clone(),
                title: group_title.clone(),
                presentation: None,
                right: false,
                fixed: None,
                expr: None,
                pic_center: false,
                chrc: Some(id.to_string()),
            });
            continue;
        }
        let f = fields
            .iter()
            .find(|f| fold(&f.path) == fold(&path))
            .ok_or_else(|| no(&format!("поле {path} вне набора")))?;
        if fold(&f.column) != fold(&f.path) {
            return Err(no(&format!("поле {path} не колонка запроса")));
        }
        let mut right = false;
        let (mut min, mut max) = (None, None);
        let mut expr = None;
        let mut pic_center = false;
        if let Some(sf) = set_field(ex, schema, &path)? {
            let e = text(ex, &sf, "ВыражениеПредставления")?;
            let e = e.trim();
            if !e.is_empty() {
                expr = Some(
                    module_call(e, &path)
                        .ok_or_else(|| no(&format!("выражение представления поля {path}: {e}")))?,
                );
            }
            for p in elements(ex, &sf, "Оформление")? {
                if !used(ex, &p)? {
                    continue;
                }
                let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
                let v = get(ex, &p, "Значение")?;
                match name.as_str() {
                    "ГоризонтальноеПоложение" if enum_name(&v) == Some("Right") => {
                        right = true
                    }
                    "ГоризонтальноеПоложениеКартинки" if enum_name(&v) == Some("Center") =>
                    {
                        pic_center = true;
                    }
                    "МинимальнаяШирина" => min = number(&v),
                    "МаксимальнаяШирина" => max = number(&v),
                    other => {
                        return Err(no(&format!("оформление {other} поля {path}")));
                    }
                }
            }
        }
        let fixed = match (min, max) {
            (None, None) => None,
            (Some(a), Some(b)) if a == b => Some(a),
            _ => return Err(no(&format!("ширина поля {path}"))),
        };
        columns.push(HierColumn {
            path: f.path.clone(),
            title: crate::table::title_of(f),
            presentation: None,
            right,
            fixed,
            expr,
            pic_center,
            chrc: None,
        });
    }
    Ok(HierPlan {
        group: group_field.path.clone(),
        group_title,
        columns,
        template,
    })
}

#[derive(Debug, Default)]
pub(crate) struct Group {
    pub name: String,
    pub records: Vec<Vec<Shown>>,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Shown {
    pub text: String,
    pub markup: Option<String>,
    pub picture: Option<Option<std::sync::Arc<[u8]>>>,
}

pub(crate) struct Computed {
    pub roots: Vec<Group>,
    pub numbers: Vec<Option<u32>>,
    pub titles: Vec<Option<String>>,
    pub formats: Vec<Option<String>>,
}

struct Chrc {
    kind: Value,
    query: Value,
    title: String,
    format: Option<String>,
}

fn chrc_of(ex: &mut Execution, v: &Value, id: &str, base: &str) -> CallResult<Chrc> {
    let md = ex.global_property("Метаданные")?;
    let ty = ex.call_global("ТипЗнч", &mut [Arg::Val(v.clone())])?;
    let obj = ex.call_method(&md, "НайтиПоТипу", &mut [Arg::Val(ty)], true)?;
    if matches!(obj, Value::Undefined) {
        return Err(no(&format!("характеристика {id} не ссылки")));
    }
    let descs = get(ex, &obj, "Характеристики")?;
    let count = ex.call_method(&descs, "Количество", &mut [], true)?;
    if !matches!(&count, Value::Number(n) if n.trunc_to_i64_saturating() == 1) {
        return Err(no(&format!(
            "характеристика {id}: описаний характеристик не одно"
        )));
    }
    let d = ex.call_method(
        &descs,
        "Получить",
        &mut [Arg::Val(Value::from(0_i64))],
        true,
    )?;
    let kinds = get(ex, &d, "ВидыХарактеристик")?;
    let kinds_name = text(ex, &kinds, "Имя")?;
    let charts = ex.global_property("ПланыВидовХарактеристик")?;
    let manager = ex.get_member(&charts, &kinds_name)?;
    let uuid = ex.construct_by_name("УникальныйИдентификатор", &mut [Arg::Val(Value::from(id))])?;
    let kind = ex.call_method(&manager, "ПолучитьСсылку", &mut [Arg::Val(uuid)], true)?;
    if matches!(
        ex.call_method(&kind, "ПолучитьОбъект", &mut [], true)?,
        Value::Undefined
    ) {
        return Err(no(&format!("вид характеристики {id} не найден")));
    }
    let types = get(ex, &kinds, "Тип")?;
    let date = ex.call_global("Тип", &mut [Arg::Val(Value::from("Дата"))])?;
    let format = if matches!(
        ex.call_method(&types, "СодержитТип", &mut [Arg::Val(date)], true)?,
        Value::Bool(true)
    ) {
        let q = get(ex, &types, "КвалификаторыДаты")?;
        let parts = get(ex, &q, "ЧастиДаты")?;
        if enum_name(&parts) != Some("Date") {
            return Err(no(&format!("части даты вида характеристики {id}")));
        }
        Some("ДЛФ=D".to_string())
    } else {
        None
    };
    let table = {
        let t = get(ex, &d, "ЗначенияХарактеристик")?;
        let full = ex.call_method(&t, "ПолноеИмя", &mut [], true)?;
        ex.present(&full)?.to_string_lossy()
    };
    let name = |ex: &mut Execution, field: &str| -> CallResult<String> {
        let f = get(ex, &d, field)?;
        text(ex, &f, "Имя")
    };
    let (object, of_kind, value, order) = (
        name(ex, "ПолеОбъекта")?,
        name(ex, "ПолеВида")?,
        name(ex, "ПолеЗначения")?,
        name(ex, "ПолеПорядкаМножественныхЗначений")?,
    );
    let q = format!(
        "ВЫБРАТЬ Т.{value} КАК Значение ИЗ {table} КАК Т ГДЕ Т.{object} = &Объект И Т.{of_kind} = &Вид \
         УПОРЯДОЧИТЬ ПО Т.{order}"
    );
    let query = ex.construct_by_name("Запрос", &mut [Arg::Val(Value::from(q.as_str()))])?;
    let shown = ex.present(&kind)?.to_string_lossy();
    Ok(Chrc {
        kind,
        query,
        title: format!("{base}.{shown}"),
        format,
    })
}

fn chrc_values(ex: &mut Execution, c: &Chrc, v: &Value) -> CallResult<String> {
    ex.call_method(
        &c.query,
        "УстановитьПараметр",
        &mut [Arg::Val(Value::from("Объект")), Arg::Val(v.clone())],
        false,
    )?;
    ex.call_method(
        &c.query,
        "УстановитьПараметр",
        &mut [Arg::Val(Value::from("Вид")), Arg::Val(c.kind.clone())],
        false,
    )?;
    let result = ex.call_method(&c.query, "Выполнить", &mut [], true)?;
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut out = String::new();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let x = ex.get_member(&sel, "Значение")?;
        let t = ex.present(&x)?.to_string_lossy();
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(&t);
    }
    Ok(out)
}

struct Node {
    key: Value,
    name: String,
    parent: Option<usize>,
    records: Vec<Vec<Shown>>,
}

fn less(ex: &mut Execution, a: &str, b: &str) -> CallResult<bool> {
    let v = bsl_vm::ops::compare(ex, CmpOp::Lt, &Value::from(a), &Value::from(b))?;
    Ok(v)
}

fn sort_by_name(ex: &mut Execution, items: &mut [Group]) -> CallResult<()> {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 {
            let (Some(a), Some(b)) = (items.get(j), items.get(j - 1)) else {
                break;
            };
            if !less(ex, &a.name, &b.name)? {
                break;
            }
            items.swap(j - 1, j);
            j -= 1;
        }
    }
    Ok(())
}

fn filled(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    Ok(matches!(
        ex.call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
            .map_err(bsl_vm::CallError::Exc)?,
        Value::Bool(true)
    ))
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, h: &HierPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let columns = get(ex, &result, "Колонки")?;
    let mut numbers = Vec::with_capacity(h.columns.len());
    for c in &h.columns {
        if c.chrc.is_some() {
            numbers.push(None);
            continue;
        }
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
        numbers.push(if types.contains(&bsl_vm::TypeId::NUMBER) {
            Some(fraction_digits(ex, &result, &c.path)?)
        } else {
            None
        });
    }
    let mut nodes: Vec<Node> = Vec::new();
    let mut chrcs: Vec<Option<Chrc>> = h.columns.iter().map(|_| None).collect();
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut row = Vec::with_capacity(h.columns.len());
        for (i, (c, n)) in h.columns.iter().zip(&numbers).enumerate() {
            if let Some(id) = &c.chrc {
                let base = ex.get_member(&sel, &h.group)?;
                if chrcs.get(i).is_some_and(Option::is_none) {
                    let r = chrc_of(ex, &base, id, &c.title)?;
                    if let Some(slot) = chrcs.get_mut(i) {
                        *slot = Some(r);
                    }
                }
                let text = match chrcs.get(i).and_then(Option::as_ref) {
                    Some(r) => chrc_values(ex, r, &base)?,
                    None => String::new(),
                };
                row.push(Shown {
                    text,
                    ..Shown::default()
                });
                continue;
            }
            let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.path))?;
            if c.pic_center && matches!(v, Value::Null | Value::Undefined) {
                row.push(Shown {
                    picture: Some(None),
                    ..Shown::default()
                });
                continue;
            }
            if is(&v, "ValueStorage") {
                let held = ex.call_method(&v, "Получить", &mut [], true)?;
                let data = if matches!(held, Value::Undefined) {
                    None
                } else if let Some(b) = bsl_stdlib::values::binary_data_bytes(&held) {
                    ex.reserve(b.len() as u64)?;
                    Some(std::sync::Arc::<[u8]>::from(b))
                } else {
                    match bsl_stdlib::picture_bytes(&held) {
                        Some((data, _)) => data,
                        None => {
                            return Err(no(&format!(
                                "значение хранилища поля {} не картинка",
                                c.path
                            )));
                        }
                    }
                };
                row.push(Shown {
                    picture: Some(data),
                    ..Shown::default()
                });
                continue;
            }
            if let Some((m, f)) = &c.expr {
                let app = ex.runtime().app().clone();
                let Some(r) = app.module_ref(m) else {
                    return Err(no(&format!("общий модуль {m} выражения представления")));
                };
                let module = ex.module_value(r)?;
                let shown = ex.call_method(&module, f, &mut [Arg::Val(v)], true)?;
                let markup = bsl_stdlib::formatted_string_markup(&shown).map(str::to_string);
                let text = ex.present(&shown)?.to_string_lossy();
                row.push(Shown {
                    text,
                    markup,
                    picture: None,
                });
                continue;
            }
            let t = match n {
                Some(scale) if matches!(v, Value::Number(_)) => {
                    let f = (*scale > 0).then(|| format!("ЧДЦ={scale}"));
                    number_text(ex, &v, f.as_deref())?
                }
                _ => ex.present(&v)?.to_string_lossy(),
            };
            row.push(Shown {
                text: t,
                ..Shown::default()
            });
        }
        let value = ex.get_member(&sel, &h.group)?;
        let parent = ex.get_member(&value, "Родитель")?;
        if !filled(ex, &parent)? {
            return Err(no(&format!("запись без группы иерархии {}", h.group)));
        }
        let at = node_of(ex, &mut nodes, &parent)?;
        if let Some(n) = nodes.get_mut(at) {
            n.records.push(row);
        }
    }
    let depth = |mut i: usize| {
        let mut d = 0usize;
        while let Some(p) = nodes.get(i).and_then(|n| n.parent) {
            d += 1;
            i = p;
        }
        d
    };
    let mut built: Vec<Option<Group>> = nodes
        .iter()
        .map(|n| {
            Some(Group {
                name: n.name.clone(),
                records: n.records.iter().rev().cloned().collect(),
                groups: Vec::new(),
            })
        })
        .collect();
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(depth(i)));
    let mut roots = Vec::new();
    for i in order {
        let Some(mut g) = built.get_mut(i).and_then(Option::take) else {
            continue;
        };
        sort_by_name(ex, &mut g.groups)?;
        match nodes.get(i).and_then(|n| n.parent) {
            Some(p) => {
                if let Some(pg) = built.get_mut(p).and_then(Option::as_mut) {
                    pg.groups.push(g);
                }
            }
            None => roots.push(g),
        }
    }
    sort_by_name(ex, &mut roots)?;
    if h.columns
        .iter()
        .zip(&chrcs)
        .any(|(c, r)| c.chrc.is_some() && r.is_none())
    {
        return Err(no("характеристика без записей"));
    }
    let titles = chrcs
        .iter()
        .map(|r| r.as_ref().map(|r| r.title.clone()))
        .collect();
    let formats = chrcs
        .iter()
        .map(|r| r.as_ref().and_then(|r| r.format.clone()))
        .collect();
    Ok(Computed {
        roots,
        numbers,
        titles,
        formats,
    })
}

fn node_of(ex: &mut Execution, nodes: &mut Vec<Node>, g: &Value) -> CallResult<usize> {
    if let Some(i) = nodes.iter().position(|n| bsl_vm::ops::equal(&n.key, g)) {
        return Ok(i);
    }
    let parent = ex.get_member(g, "Родитель")?;
    let parent_at = if filled(ex, &parent)? {
        Some(node_of(ex, nodes, &parent)?)
    } else {
        None
    };
    let name = ex.present(g)?.to_string_lossy();
    nodes.push(Node {
        key: g.clone(),
        name,
        parent: parent_at,
        records: Vec::new(),
    });
    Ok(nodes.len() - 1)
}

const LINE: &str = "<line width=\"1\" gap=\"false\"><v8ui:style xsi:type=\"v8ui:SpreadsheetDocumentCellLineType\">Solid</v8ui:style></line>";

#[derive(Default)]
struct Extra {
    right: bool,
    indent: Option<u32>,
    format: Option<String>,
    pic_center: bool,
}

fn styled(s: &Style, e: &Extra) -> Rc<Format> {
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let mut items = Vec::new();
    if let Some(f) = &s.font {
        items.push(("font".to_string(), FormatItem::Font(f.xml())));
    }
    if s.line > 0 {
        items.push(("border".to_string(), FormatItem::Line(LINE.to_string())));
    }
    if let Some(c) = &s.border {
        items.push(raw("borderColor", c));
    }
    if e.right {
        items.push(raw("horizontalAlignment", "Right"));
    }
    items.push(raw("verticalAlignment", "Top"));
    if let Some(c) = &s.text {
        items.push(raw("textColor", c));
    }
    if let Some(c) = &s.back {
        items.push(raw("backColor", c));
    }
    items.push(raw("textPlacement", "Wrap"));
    if let Some(i) = e.indent {
        items.push(raw("indent", &i.to_string()));
    }
    if let Some(f) = &e.format {
        items.push((
            "format".to_string(),
            FormatItem::Raw(format!(
                "<format><v8:item><v8:lang>#</v8:lang><v8:content>{f}</v8:content></v8:item></format>"
            )),
        ));
    }
    if s.quick {
        items.push(raw("columnSizeChange", "QuickChange"));
    }
    if e.pic_center {
        items.push(raw("picHorizontalAlignment", "Center"));
    }
    Rc::new(Format { items })
}

fn with_picture(f: &Rc<Format>, n: usize) -> Rc<Format> {
    let mut items = f.items.clone();
    let at = items
        .iter()
        .position(|(k, _)| k == "picHorizontalAlignment")
        .unwrap_or(items.len());
    items.insert(
        at,
        (
            "picIndex".to_string(),
            FormatItem::Raw(format!("<picIndex>{n}</picIndex>")),
        ),
    );
    Rc::new(Format { items })
}

fn face(s: &Style) -> Face {
    match &s.font {
        Some(f) if f.bold => Face::Arial10Bold,
        Some(f) if f.height >= 10 => Face::Arial10,
        _ => Face::Arial8,
    }
}

struct Out<'a> {
    sheet: Sheet,
    set_id: String,
    texts: Vec<Vec<(String, Face, bool)>>,
    details: Option<&'a crate::details::DetailsData>,
    vgs: Vec<(u32, u32, u32)>,
    merge_w: u32,
    pictures: Vec<std::sync::Arc<[u8]>>,
}

impl Out<'_> {
    fn id(&self) -> Option<u32> {
        self.details.map(crate::details::DetailsData::new_number)
    }

    #[allow(clippy::too_many_arguments)]
    fn put(
        &mut self,
        r: u32,
        col: usize,
        text: &str,
        fmt: &Rc<Format>,
        face: Face,
        wrap: bool,
        id: Option<u32>,
    ) {
        if let Some(list) = self.texts.get_mut(col) {
            list.push((text.to_string(), face, wrap));
        }
        let set_id = self.set_id.clone();
        let row = self.sheet.rows.entry(r).or_insert_with(|| Row {
            columns_id: Some(set_id),
            ..Row::default()
        });
        row.cells.insert(
            u32::try_from(col).unwrap_or(u32::MAX),
            Cell {
                fmt: Some(Rc::clone(fmt)),
                text: vec![(String::new(), text.to_string())],
                details_id: id,
                ..Cell::default()
            },
        );
    }

    fn put_shown(
        &mut self,
        r: u32,
        col: usize,
        shown: &Shown,
        fmt: &Rc<Format>,
        face: Face,
        id: Option<u32>,
    ) {
        self.put(r, col, &shown.text, fmt, face, false, id);
        let Some(cell) = self
            .sheet
            .rows
            .get_mut(&r)
            .and_then(|row| row.cells.get_mut(&u32::try_from(col).unwrap_or(u32::MAX)))
        else {
            return;
        };
        if let Some(m) = &shown.markup {
            cell.markup = Some(m.clone());
        }
        if shown.picture.is_some() {
            cell.text.clear();
        }
    }

    fn merge(&mut self, r: u32) {
        self.sheet.merges.push(Merge {
            row: Some(r),
            col: Some(0),
            width: self.merge_w,
            height: 0,
        });
    }
}

struct Styles {
    group: Style,
    record: Style,
}

fn walk(
    o: &mut Out,
    g: &Group,
    depth: u32,
    r: &mut u32,
    s: &Styles,
    records: &dyn Fn(u32) -> Vec<Rc<Format>>,
) {
    let f = styled(
        &s.group,
        &Extra {
            indent: Some(2 * depth),
            ..Extra::default()
        },
    );
    let id = o.id();
    o.put(*r, 0, &g.name, &f, face(&s.group), true, id);
    o.merge(*r);
    let _ = o.id();
    let start = *r + 1;
    *r += 1;
    if !g.records.is_empty() {
        let _ = (o.id(), o.id());
        let formats = records(depth);
        for rec in &g.records {
            let appearance = rec.len() + rec.iter().filter(|s| s.picture.is_some()).count();
            let mut texts = 0usize;
            for (i, shown) in rec.iter().enumerate() {
                let Some(f) = formats.get(i) else { continue };
                let named;
                let shown = if shown.picture.is_none() {
                    let n = appearance + texts;
                    texts += 1;
                    if shown.markup.as_deref() == Some("") {
                        named = Shown {
                            text: format!("p{n}"),
                            markup: Some(format!("p{n}")),
                            picture: None,
                        };
                        &named
                    } else {
                        shown
                    }
                } else {
                    shown
                };
                let id = o.id();
                if let Some(Some(data)) = &shown.picture {
                    o.pictures.push(data.clone());
                    let f = with_picture(f, o.pictures.len());
                    o.put_shown(*r, i, shown, &f, face(&s.record), id);
                } else {
                    o.put_shown(*r, i, shown, f, face(&s.record), id);
                }
            }
            *r += 1;
        }
        let _ = o.id();
    }
    for sub in &g.groups {
        walk(o, sub, depth + 1, r, s, records);
    }
    if *r > start {
        o.vgs.push((start, *r - 1, depth + 1));
    }
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    h: &HierPlan,
    c: &Computed,
    param: &str,
    details: Option<&crate::details::DetailsData>,
) -> CallResult<()> {
    let t = &h.template;
    let need = |area: &str, level: u32| {
        t.style(area, level)
            .cloned()
            .ok_or_else(|| no(&format!("область {area} оформления {}", t.name)))
    };
    let head = need("TableHeader", 0)?;
    let styles = Styles {
        group: need("HierarchicalGroupHeader", 1)?,
        record: need("Detail", 0)?,
    };
    let n = h.columns.len();
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(width_format(72)),
        ..Sheet::default()
    };
    let label_font = t.style("Information", 0).and_then(|s| s.font.clone());
    crate::output::params_block_font(ex, &mut sheet, param, label_font.as_ref())?;
    let mut o = Out {
        sheet,
        set_id: crate::table::columns_id(ex)?,
        texts: vec![Vec::new(); n],
        details,
        vgs: vec![(1, 1, 1)],
        merge_w: u32::try_from(n.saturating_sub(1)).unwrap_or(0),
        pictures: Vec::new(),
    };
    let _ = (o.id(), o.id());
    let header = styled(&head, &Extra::default());
    let header_right = styled(
        &head,
        &Extra {
            right: true,
            ..Extra::default()
        },
    );
    let mut r = 3u32;
    o.put(r, 0, &h.group_title, &header, face(&head), true, None);
    o.merge(r);
    r += 1;
    for (i, col) in h.columns.iter().enumerate() {
        let right = col.right || c.numbers.get(i).is_some_and(Option::is_some);
        let f = if col.pic_center {
            styled(
                &head,
                &Extra {
                    right,
                    pic_center: true,
                    ..Extra::default()
                },
            )
        } else if right {
            header_right.clone()
        } else {
            header.clone()
        };
        let title = c.titles.get(i).cloned().flatten();
        o.put(
            r,
            i,
            title.as_deref().unwrap_or(&col.title),
            &f,
            face(&head),
            true,
            None,
        );
    }
    r += 1;
    let fixed_rows = r;
    let record = styles.record.clone();
    let records = |depth: u32| -> Vec<Rc<Format>> {
        h.columns
            .iter()
            .enumerate()
            .map(|(i, col)| {
                let number = c.numbers.get(i).copied().flatten();
                styled(
                    &record,
                    &Extra {
                        right: col.right || number.is_some(),
                        indent: (i == 0).then_some(2 * depth + 2),
                        format: c
                            .formats
                            .get(i)
                            .cloned()
                            .flatten()
                            .or_else(|| number.filter(|s| *s > 0).map(|s| format!("ЧДЦ={s}"))),
                        pic_center: col.pic_center,
                    },
                )
            })
            .collect()
    };
    for g in &c.roots {
        walk(&mut o, g, 0, &mut r, &styles, &records);
    }
    let Out {
        mut sheet,
        set_id,
        texts,
        mut vgs,
        pictures,
        ..
    } = o;
    sheet.height = r;
    let mut set = ColumnSet {
        id: Some(set_id),
        size: u32::try_from(n).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for (i, list) in texts.iter().enumerate() {
        let w = match h.columns.get(i).and_then(|c| c.fixed) {
            Some(f) => f * 8,
            None => list
                .iter()
                .map(|(t, f, wrap)| {
                    if *wrap {
                        title_width(*f, t)
                    } else {
                        text_width(*f, t)
                    }
                })
                .max()
                .unwrap_or(0),
        };
        set.items
            .insert(u32::try_from(i).unwrap_or(u32::MAX), width_format(w));
    }
    sheet.columns.push(set);
    vgs.sort_by_key(|v| (v.0, std::cmp::Reverse(v.1)));
    let levels = vgs.iter().map(|v| v.2).max().unwrap_or(1);
    sheet.other.push((
        "vgLevels".to_string(),
        format!("<vgLevels>{levels}</vgLevels>"),
    ));
    for (b, e, _) in &vgs {
        let end = if e > b {
            format!("<e>{e}</e>")
        } else {
            String::new()
        };
        sheet.other.push((
            "vg".to_string(),
            format!("<vg><b>{b}</b>{end}<g>Begin</g></vg>"),
        ));
    }
    sheet.other.push((
        "viewSettings".to_string(),
        format!(
            "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
<fixedRow>{fixed_rows}</fixedRow><fixationPointColumn>0</fixationPointColumn>\
<fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
<topFixationPointRow>0</topFixationPointRow><screenBeginPointColumn>0</screenBeginPointColumn>\
<screenBeginPointRow>0</screenBeginPointRow><showNamedRowsAndColumns>false</showNamedRowsAndColumns>\
<showNamedRowsAndColumnsText>false</showNamedRowsAndColumnsText><currentLanguage/>\
<showComments>false</showComments></viewSettings>"
        ),
    ));
    ex.reserve(
        pictures
            .iter()
            .fold(0u64, |t, b| t.saturating_add(b.len() as u64))
            .saturating_mul(4),
    )?;
    for (i, data) in pictures.iter().enumerate() {
        sheet.other.push((
            "picture".to_string(),
            format!(
                "<picture><index>{i}</index><picture>{}</picture></picture>",
                sheet_doc::wrapped_base64(data)
            ),
        ));
    }
    sheet.other.push((
        "savedPicturesDensity".to_string(),
        "<savedPicturesDensity>High</savedPicturesDensity>".to_string(),
    ));
    if !sheet_doc::set_sheet(doc, sheet) {
        return Err(no("вывод группировки иерархии не в табличный документ"));
    }
    Ok(())
}
