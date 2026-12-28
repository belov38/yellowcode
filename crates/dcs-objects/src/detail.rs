use crate::compose::{
    OrderItem, Plan, Selection, SetField, elements, fold, get, is, items_of, no, order_items_of,
    selected_kind, skipped, used,
};
use crate::table::{Look, format_of, fraction_digits, number_text, width_format};
use bsl_vm::{Arg, CallResult, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Sheet};
use std::rc::Rc;

#[derive(Clone, Debug)]
pub(crate) struct DetailColumn {
    pub path: String,
    pub title: String,
    pub presentation: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct DetailPlan {
    pub columns: Vec<DetailColumn>,
    pub no_fix_top: bool,
    pub template: Option<std::sync::Arc<crate::appearance::Template>>,
}

pub(crate) fn is_detail(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionGroup") {
        return Ok(false);
    }
    for g in elements(ex, item, "ПоляГруппировки")? {
        if used(ex, &g)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn plan(
    ex: &mut Execution,
    item: &Value,
    settings: &Value,
    query: &str,
    fields: &[SetField],
    totals: &[crate::compose::Total],
    top_selection: &[String],
) -> CallResult<DetailPlan> {
    skipped(item)?;
    if !items_of(ex, item, "Структура")?.is_empty() {
        return Err(no("структура группы детальных записей"));
    }
    for f in elements(ex, item, "Отбор")? {
        if used(ex, &f)? {
            return Err(no("отбор группы детальных записей"));
        }
    }
    if !matches!(selected_kind(ex, item)?, Selection::Auto | Selection::Empty) {
        return Err(no("выбор группы детальных записей"));
    }
    if order_items_of(ex, item, "Порядок")?
        .iter()
        .any(|o| !matches!(o, OrderItem::Auto))
    {
        return Err(no("порядок группы детальных записей"));
    }
    if !order_items_of(ex, settings, "Порядок")?.is_empty() {
        return Err(no("порядок настроек над детальными записями"));
    }
    for a in elements(ex, settings, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление детальных записей"));
        }
    }
    if top_selection.is_empty() {
        return Err(no("детальные записи без выбранных полей"));
    }
    let mut columns = Vec::new();
    for path in top_selection {
        if totals.iter().any(|t| fold(&t.path) == fold(path)) {
            return Err(no(&format!("ресурс {path} в детальных записях")));
        }
        let f = fields
            .iter()
            .find(|f| fold(&f.path) == fold(path))
            .ok_or_else(|| no(&format!("поле {path} вне набора")))?;
        if fold(&f.column) != fold(&f.path) {
            return Err(no(&format!("поле {path} не колонка запроса")));
        }
        let title = if f.title.is_empty() && !f.calc {
            match synonym(ex, query, &f.column)? {
                Some(t) => t,
                None => crate::quick::title_of_name(&f.path),
            }
        } else {
            f.title.clone()
        };
        columns.push(DetailColumn {
            path: f.path.clone(),
            title,
            presentation: None,
        });
    }
    Ok(DetailPlan {
        columns,
        no_fix_top: false,
        template: None,
    })
}

pub(crate) fn synonym(ex: &mut Execution, query: &str, column: &str) -> CallResult<Option<String>> {
    let Some((table, steps)) = column_path(query, column) else {
        return Ok(None);
    };
    let Ok(md) = ex.global_property("Метаданные") else {
        return Ok(None);
    };
    path_title(ex, &md, &table, &steps)
}

fn column_path(query: &str, column: &str) -> Option<(Vec<String>, Vec<String>)> {
    let schema = query_builder::parse(query, query_syntax::ParseMode::Dcs).ok()?;
    let [query_builder::Stmt::Select(q)] = schema.batch.as_slice() else {
        return None;
    };
    let op = q.operators.first()?;
    let sources = sources_of(&op.sources);
    let by_ref = |item: &query_syntax::ast::SelectItem| -> bool {
        if item.alias.is_some() {
            return false;
        }
        let query_syntax::ast::ItemKind::Expr(e) = &item.kind else {
            return false;
        };
        let query_syntax::ast::ExprKind::Path(p) = &e.kind else {
            return false;
        };
        let parts: Vec<String> = p.parts.iter().map(|i| i.text.to_string()).collect();
        let rest = match sources
            .iter()
            .find(|(alias, _)| parts.first().is_some_and(|f| fold(f) == fold(alias)))
        {
            Some(_) => parts.get(1..).unwrap_or_default(),
            None => parts.as_slice(),
        };
        match rest.split_first() {
            Some((h, tail)) if fold(h) == fold("Ссылка") && !tail.is_empty() => {
                fold(&tail.concat()) == fold(column)
            }
            _ => false,
        }
    };
    let (item, name) = op
        .fields
        .iter()
        .zip(&q.names)
        .find(|(_, n)| n.as_deref().is_some_and(|n| fold(n) == fold(column)))
        .or_else(|| op.fields.iter().zip(&q.names).find(|(i, _)| by_ref(i)))?;
    let query_syntax::ast::ItemKind::Expr(e) = &item.kind else {
        return None;
    };
    let p = match &e.kind {
        query_syntax::ast::ExprKind::Path(p) => p,
        query_syntax::ast::ExprKind::Func {
            func:
                query_syntax::kw::Func::Sum
                | query_syntax::kw::Func::Count
                | query_syntax::kw::Func::Min
                | query_syntax::kw::Func::Max
                | query_syntax::kw::Func::Avg,
            args: query_syntax::ast::FuncArgs::List(args),
            ..
        } => match args.as_slice() {
            [a] => match &a.kind {
                query_syntax::ast::ExprKind::Path(p) => p,
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    };
    let parts: Vec<String> = p.parts.iter().map(|i| i.text.to_string()).collect();
    let (table, steps): (Vec<String>, Vec<String>) = match sources
        .iter()
        .find(|(alias, _)| parts.first().is_some_and(|f| fold(f) == fold(alias)))
    {
        Some((_, t)) if parts.len() > 1 => (t.clone(), parts.get(1..)?.to_vec()),
        _ => match sources.as_slice() {
            [(_, t)] => (t.clone(), parts.clone()),
            _ => return None,
        },
    };
    if item.alias.is_some() {
        let derived = steps.concat();
        let without_ref = match steps.split_first() {
            Some((h, rest)) if fold(h) == fold("Ссылка") && !rest.is_empty() => rest.concat(),
            _ => derived.clone(),
        };
        let n = name.as_deref().unwrap_or_default();
        if fold(n) != fold(&derived) && fold(n) != fold(&without_ref) {
            return None;
        }
    }
    Some((table, steps))
}

fn sources_of(sources: &[query_builder::Source]) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    for s in sources {
        if let query_builder::Table::Named { path, .. } = &s.table {
            let names: Vec<String> = path.parts.iter().map(|i| i.text.to_string()).collect();
            let own = match &s.alias {
                Some(a) => a.name.text.to_string(),
                None => names.last().cloned().unwrap_or_default(),
            };
            out.push((own, names));
        }
        let rights: Vec<query_builder::Source> = s.joins.iter().map(|j| j.right.clone()).collect();
        out.extend(sources_of(&rights));
    }
    out
}

const OBJECTS: [&str; 9] = [
    "Справочник",
    "Документ",
    "ПланВидовХарактеристик",
    "ПланСчетов",
    "ПланВидовРасчета",
    "ПланОбмена",
    "БизнесПроцесс",
    "Задача",
    "Перечисление",
];

const ACCUMULATION_COLUMNS: [(&str, &str); 6] = [
    ("НачальныйОстаток", "Начальный остаток"),
    ("КонечныйОстаток", "Конечный остаток"),
    ("Остаток", "Остаток"),
    ("Оборот", "Оборот"),
    ("Приход", "Приход"),
    ("Расход", "Расход"),
];

fn path_title(
    ex: &mut Execution,
    md: &Value,
    table: &[String],
    steps: &[String],
) -> CallResult<Option<String>> {
    let Some(kind) = table.first() else {
        return Ok(None);
    };
    let full = match table.get(..2) {
        Some([k, n]) => format!("{k}.{n}"),
        _ => return Ok(None),
    };
    let mut object = ex.call_method(
        md,
        "НайтиПоПолномуИмени",
        &mut [Arg::Val(Value::from(full.as_str()))],
        true,
    )?;
    if matches!(object, Value::Undefined) {
        return Ok(None);
    }
    let mut steps = steps;
    let mut titles = Vec::new();
    if OBJECTS.iter().any(|o| fold(o) == fold(kind)) {
        match table.get(2) {
            None => {}
            Some(ts) => {
                let Some((first, rest)) = steps.split_first() else {
                    return Ok(None);
                };
                if fold(first) == fold("Ссылка") {
                    if !rest.is_empty() {
                        steps = rest;
                    } else {
                        return Ok(Some("Ссылка".to_string()));
                    }
                } else {
                    let sections = get(ex, &object, "ТабличныеЧасти")?;
                    let section = ex.call_method(
                        &sections,
                        "Найти",
                        &mut [Arg::Val(Value::from(ts.as_str()))],
                        true,
                    )?;
                    if matches!(section, Value::Undefined) {
                        return Ok(None);
                    }
                    let Some((title, next)) = field_of(ex, md, &section, first, &["Реквизиты"])?
                    else {
                        return Ok(None);
                    };
                    titles.push(title);
                    steps = rest;
                    match next {
                        Some(o) => object = o,
                        None if steps.is_empty() => return Ok(Some(titles.join("."))),
                        None => return Ok(None),
                    }
                }
            }
        }
    } else if fold(kind) == fold("ЖурналДокументов") {
        let [first] = steps else {
            return Ok(None);
        };
        return Ok(field_of(ex, md, &object, first, &["Графы"])?.map(|(t, _)| t));
    } else if REGISTERS.iter().any(|r| fold(r) == fold(kind)) {
        let [first] = steps else {
            return register_path(ex, md, &object, steps);
        };
        if table.len() == 3
            && ["РегистрНакопления", "РегистрБухгалтерии"]
                .iter()
                .any(|r| fold(r) == fold(kind))
            && let Some(t) = period_title(first)
        {
            return Ok(Some(t.to_string()));
        }
        if fold(kind) == fold("РегистрНакопления") && table.len() == 3 {
            let resources = get(ex, &object, "Ресурсы")?;
            for (suffix, text) in ACCUMULATION_COLUMNS {
                let Some(base) = strip_suffix_fold(first, suffix) else {
                    continue;
                };
                let r = ex.call_method(
                    &resources,
                    "Найти",
                    &mut [Arg::Val(Value::from(base))],
                    true,
                )?;
                if !matches!(r, Value::Undefined) {
                    let p = presentation(ex, &r)?;
                    return Ok(Some(format!("{p} {text}")));
                }
            }
        }
        return register_path(ex, md, &object, steps);
    } else {
        return Ok(None);
    }
    if titles.is_empty()
        && let Some((first, rest)) = steps.split_first()
        && fold(first) == fold("Ссылка")
        && !rest.is_empty()
    {
        steps = rest;
    }
    object_path(ex, md, object, steps, titles)
}

fn period_title(field: &str) -> Option<&'static str> {
    crate::BALANCE_PERIODS
        .iter()
        .find(|(name, _)| fold(name) == fold(field))
        .map(|(_, title)| *title)
}

fn register_path(
    ex: &mut Execution,
    md: &Value,
    object: &Value,
    steps: &[String],
) -> CallResult<Option<String>> {
    let Some((first, rest)) = steps.split_first() else {
        return Ok(None);
    };
    let Some((title, next)) = field_of(
        ex,
        md,
        object,
        first,
        &["Измерения", "Ресурсы", "Реквизиты"],
    )?
    else {
        return Ok(None);
    };
    match next {
        Some(o) => object_path(ex, md, o, rest, vec![title]),
        None if rest.is_empty() => Ok(Some(title)),
        None if fold(first) == fold("Регистратор") => {
            let mut found: Option<String> = None;
            for d in recorders(ex, md, object)? {
                let Some(t) = object_path(ex, md, d, rest, vec![title.clone()])? else {
                    continue;
                };
                if found.as_ref().is_some_and(|f| *f != t) {
                    return Ok(None);
                }
                found = Some(t);
            }
            Ok(found)
        }
        None => Ok(None),
    }
}

fn recorders(ex: &mut Execution, md: &Value, register: &Value) -> CallResult<Vec<Value>> {
    let mut out = Vec::new();
    for d in crate::compose::items_of(ex, md, "Документы")? {
        let moves = get(ex, &d, "Движения")?;
        let mut of = [Arg::Val(register.clone())];
        let has = ex.call_method(&moves, "Содержит", &mut of, true)?;
        if matches!(has, Value::Bool(true)) {
            out.push(d);
        }
    }
    Ok(out)
}

fn object_path(
    ex: &mut Execution,
    md: &Value,
    mut object: Value,
    steps: &[String],
    mut titles: Vec<String>,
) -> CallResult<Option<String>> {
    for (i, step) in steps.iter().enumerate() {
        let Some((title, next)) = field_of(ex, md, &object, step, &["Реквизиты"])? else {
            return Ok(None);
        };
        titles.push(title);
        match next {
            Some(o) => object = o,
            None if i + 1 == steps.len() => {}
            None => return Ok(None),
        }
    }
    Ok((!titles.is_empty()).then(|| titles.join(".")))
}

fn field_of(
    ex: &mut Execution,
    md: &Value,
    object: &Value,
    name: &str,
    collections: &[&str],
) -> CallResult<Option<(String, Option<Value>)>> {
    for c in collections {
        let Ok(attrs) = ex.get_member(object, c) else {
            continue;
        };
        let a = ex.call_method(&attrs, "Найти", &mut [Arg::Val(Value::from(name))], true)?;
        if matches!(a, Value::Undefined) {
            continue;
        }
        let title = presentation(ex, &a)?;
        let next = match ex.get_member(&a, "Тип") {
            Ok(td) => {
                let types = bsl_stdlib::type_description_of(&td)
                    .map(|t| t.types().to_vec())
                    .unwrap_or_default();
                match types.as_slice() {
                    [t] => {
                        let o = ex.call_method(
                            md,
                            "НайтиПоТипу",
                            &mut [Arg::Val(Value::Type(*t))],
                            true,
                        )?;
                        (!matches!(o, Value::Undefined)).then_some(o)
                    }
                    _ => None,
                }
            }
            Err(_) => None,
        };
        return Ok(Some((title, next)));
    }
    if STANDARD.iter().any(|s| fold(s) == fold(name)) {
        let next = (fold(name) == fold("Ссылка")).then(|| object.clone());
        return Ok(Some((crate::quick::title_of_name(name), next)));
    }
    Ok(None)
}

const STANDARD: [&str; 16] = [
    "Ссылка",
    "Дата",
    "Номер",
    "Наименование",
    "Код",
    "Проведен",
    "ПометкаУдаления",
    "Владелец",
    "Родитель",
    "ЭтоГруппа",
    "НомерСтроки",
    "Период",
    "Регистратор",
    "ВидДвижения",
    "Активность",
    "Предопределенный",
];

fn presentation(ex: &mut Execution, o: &Value) -> CallResult<String> {
    let s = get(ex, o, "Синоним")?;
    let s = ex.present(&s)?.to_string_lossy();
    if !s.trim().is_empty() {
        return Ok(s);
    }
    let n = get(ex, o, "Имя")?;
    Ok(ex.present(&n)?.to_string_lossy())
}

fn strip_suffix_fold<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let n = s.chars().count();
    let m = suffix.chars().count();
    if n <= m {
        return None;
    }
    let cut = s.char_indices().nth(n - m).map(|(i, _)| i)?;
    let (base, end) = s.split_at(cut);
    (fold(end) == fold(suffix)).then_some(base)
}

const REGISTERS: [&str; 4] = [
    "РегистрСведений",
    "РегистрНакопления",
    "РегистрБухгалтерии",
    "РегистрРасчета",
];

pub(crate) struct Computed {
    pub rows: Vec<Vec<String>>,
    pub numbers: Vec<Option<u32>>,
    pub values: Vec<Vec<Value>>,
    pub resources: Vec<bool>,
}

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, d: &DetailPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let columns = get(ex, &result, "Колонки")?;
    let mut numbers = Vec::with_capacity(d.columns.len());
    for c in &d.columns {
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
        let number = types.contains(&bsl_vm::TypeId::NUMBER);
        numbers.push(if number {
            Some(fraction_digits(ex, &result, &c.path)?)
        } else {
            None
        });
    }
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut rows = Vec::new();
    let mut values = Vec::new();
    let resources: Vec<bool> = d
        .columns
        .iter()
        .map(|c| plan.resources.iter().any(|r| r.path == c.path))
        .collect();
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut row = Vec::with_capacity(d.columns.len());
        let mut vals = Vec::with_capacity(d.columns.len());
        for (c, number) in d.columns.iter().zip(&numbers) {
            vals.push(ex.get_member(&sel, &c.path)?);
            let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.path))?;
            let text = match number {
                Some(scale) if matches!(v, Value::Number(_)) => {
                    let f = (*scale > 0).then(|| format!("ЧДЦ={scale}"));
                    number_text(ex, &v, f.as_deref())?
                }
                _ => ex.present(&v)?.to_string_lossy(),
            };
            row.push(text);
        }
        rows.push(row);
        values.push(vals);
    }
    Ok(Computed {
        rows,
        numbers,
        values,
        resources,
    })
}

fn width_in<'a>(
    head: crate::widths::Face,
    title: &str,
    texts: impl Iterator<Item = &'a str>,
) -> u32 {
    let text = texts
        .map(|t| crate::widths::text_width(crate::widths::Face::Arial8, t))
        .max()
        .unwrap_or(0);
    crate::widths::title_width(head, title).max(text)
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    d: &DetailPlan,
    c: &Computed,
    title: Option<&str>,
    details: Option<&crate::details::DetailsData>,
) -> CallResult<()> {
    let id = || -> Option<u32> { details.map(crate::details::DetailsData::new_number) };
    let header = match d.template.as_deref() {
        Some(t) => crate::appearance::format(
            t.area("TableHeader", 0),
            &crate::appearance::Cut {
                placement: Some("Wrap"),
                ..Default::default()
            },
        ),
        None => format_of(&Look {
            font: true,
            placement: Some("Wrap"),
            quick_change: true,
            ..Look::default()
        }),
    };
    let looks: Vec<Rc<sheet_doc::model::Format>> = c
        .numbers
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let format = n.filter(|s| *s > 0).map(|s| format!("ЧДЦ={s}"));
            match d.template.as_deref() {
                Some(t) => crate::appearance::format(
                    t.area("Detail", 0),
                    &crate::appearance::Cut {
                        right: n.is_some(),
                        placement: Some("Wrap"),
                        indent: (i == 0).then_some(0),
                        format,
                    },
                ),
                None => format_of(&Look {
                    small: true,
                    right: n.is_some(),
                    placement: Some("Wrap"),
                    indent: (i == 0).then_some(0),
                    format,
                    ..Look::default()
                }),
            }
        })
        .collect();
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(width_format(72)),
        ..Sheet::default()
    };
    let put = |sheet: &mut Sheet, r: u32, col: usize, text: &str, fmt: &Rc<_>, id| {
        let cell = Cell {
            fmt: Some(Rc::clone(fmt)),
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
    let title_style = d
        .template
        .as_deref()
        .map(|t| t.area("Title", 1).cloned().unwrap_or_default());
    let top = crate::output::head_block_styled(
        ex,
        &mut sheet,
        title,
        &[],
        None,
        false,
        title_style.as_ref(),
    )?;
    let _group = id();
    for (i, col) in d.columns.iter().enumerate() {
        put(&mut sheet, top, i, &col.title, &header, None);
    }
    let mut r = top + 1;
    for (ri, row) in c.rows.iter().enumerate() {
        for (i, text) in row.iter().enumerate() {
            let Some(fmt) = looks.get(i) else { continue };
            let cell_id = id();
            if let (Some(det), Some(col), Some(v)) = (
                details,
                d.columns.get(i),
                c.values.get(ri).and_then(|vs| vs.get(i)),
            ) {
                det.values(
                    cell_id,
                    vec![crate::details::FieldValue {
                        path: col.path.clone(),
                        title: col.title.clone(),
                        value: v.clone(),
                        text: text.clone(),
                        kind: if c.resources.get(i).copied().unwrap_or(false) {
                            crate::details::FieldKind::Resource
                        } else {
                            crate::details::FieldKind::Detail
                        },
                    }],
                    &[],
                );
            }
            put(&mut sheet, r, i, text, fmt, cell_id);
        }
        r += 1;
    }
    sheet.height = r;
    let head_face = match d.template.as_deref() {
        Some(t) => crate::appearance::face(t.area("TableHeader", 0)),
        None => crate::widths::Face::Arial10,
    };
    let mut columns = ColumnSet {
        size: u32::try_from(d.columns.len()).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for (i, col) in d.columns.iter().enumerate() {
        let texts = c.rows.iter().filter_map(|r| r.get(i).map(String::as_str));
        columns.items.insert(
            u32::try_from(i).unwrap_or(u32::MAX),
            width_format(width_in(head_face, &col.title, texts)),
        );
    }
    sheet.columns.push(columns);
    sheet.other.push((
        "viewSettings".to_string(),
        crate::group::view_settings(if d.no_fix_top { 0 } else { top + 1 }),
    ));
    sheet.other.push((
        "savedPicturesDensity".to_string(),
        "<savedPicturesDensity>High</savedPicturesDensity>".to_string(),
    ));
    if !sheet_doc::set_sheet(doc, sheet) {
        return Err(no("вывод детальных записей не в табличный документ"));
    }
    Ok(())
}
