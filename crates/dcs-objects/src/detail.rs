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
        let title = if f.title.is_empty() {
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
    Ok(DetailPlan { columns })
}

pub(crate) fn synonym(ex: &mut Execution, query: &str, column: &str) -> CallResult<Option<String>> {
    let Ok(schema) = query_builder::parse(query, query_syntax::ParseMode::Dcs) else {
        return Ok(None);
    };
    let [query_builder::Stmt::Select(q)] = schema.batch.as_slice() else {
        return Ok(None);
    };
    let [op] = q.operators.as_slice() else {
        return Ok(None);
    };
    let Some(parts) = op.fields.iter().zip(&q.names).find_map(|(item, name)| {
        let query_syntax::ast::ItemKind::Expr(e) = &item.kind else {
            return None;
        };
        let p = match &e.kind {
            query_syntax::ast::ExprKind::Path(p) => p,
            query_syntax::ast::ExprKind::Func {
                func,
                args: query_syntax::ast::FuncArgs::List(args),
                ..
            } if *func == query_syntax::kw::Func::Sum => match args.as_slice() {
                [a] => match &a.kind {
                    query_syntax::ast::ExprKind::Path(p) => p,
                    _ => return None,
                },
                _ => return None,
            },
            _ => return None,
        };
        let parts: Vec<String> = p.parts.iter().map(|i| i.text.to_string()).collect();
        (fold(name.as_deref()?) == fold(column)).then_some(parts)
    }) else {
        return Ok(None);
    };
    let [alias, attr] = parts.as_slice() else {
        return Ok(None);
    };
    let Some(table) = op.sources.iter().find_map(|s| {
        let query_builder::Table::Named { path, args } = &s.table else {
            return None;
        };
        if args.is_some() && path.parts.len() != 3 {
            return None;
        }
        let names: Vec<String> = path.parts.iter().map(|i| i.text.to_string()).collect();
        let own = match &s.alias {
            Some(a) => a.name.text.to_string(),
            None => names.last().cloned().unwrap_or_default(),
        };
        (fold(&own) == fold(alias)).then_some(names)
    }) else {
        return Ok(None);
    };
    let (kind, name, collections): (&String, &String, &[&str]) = match table.as_slice() {
        [kind, name] if fold(kind) == fold("Документ") || fold(kind) == fold("Справочник") => {
            (kind, name, &["Реквизиты"])
        }
        [kind, name] | [kind, name, _] if REGISTERS.iter().any(|r| fold(kind) == fold(r)) => {
            (kind, name, &["Измерения", "Ресурсы", "Реквизиты"])
        }
        _ => return Ok(None),
    };
    let Ok(md) = ex.global_property("Метаданные") else {
        return Ok(None);
    };
    let full = format!("{kind}.{name}");
    let object = ex.call_method(
        &md,
        "НайтиПоПолномуИмени",
        &mut [Arg::Val(Value::from(full.as_str()))],
        true,
    )?;
    if matches!(object, Value::Undefined) {
        return Ok(None);
    }
    let mut a = Value::Undefined;
    for c in collections {
        let Ok(attrs) = ex.get_member(&object, c) else {
            continue;
        };
        a = ex.call_method(
            &attrs,
            "Найти",
            &mut [Arg::Val(Value::from(attr.as_str()))],
            true,
        )?;
        if !matches!(a, Value::Undefined) {
            break;
        }
    }
    if matches!(a, Value::Undefined) {
        return Ok(None);
    }
    let s = get(ex, &a, "Синоним")?;
    let s = ex.present(&s)?.to_string_lossy();
    Ok((!s.is_empty()).then_some(s))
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

fn width_of<'a>(title: &str, texts: impl Iterator<Item = &'a str>) -> u32 {
    let text = texts
        .map(|t| crate::widths::text_width(crate::widths::Face::Arial8, t))
        .max()
        .unwrap_or(0);
    crate::widths::title_width(crate::widths::Face::Arial10, title).max(text)
}

pub(crate) fn write(
    doc: &Value,
    d: &DetailPlan,
    c: &Computed,
    details: Option<&crate::details::DetailsData>,
) -> CallResult<()> {
    let id = || -> Option<u32> { details.map(crate::details::DetailsData::new_number) };
    let header = format_of(&Look {
        font: true,
        placement: Some("Wrap"),
        quick_change: true,
        ..Look::default()
    });
    let looks: Vec<Rc<sheet_doc::model::Format>> = c
        .numbers
        .iter()
        .enumerate()
        .map(|(i, n)| {
            format_of(&Look {
                small: true,
                right: n.is_some(),
                placement: Some("Wrap"),
                indent: (i == 0).then_some(0),
                format: n.filter(|s| *s > 0).map(|s| format!("ЧДЦ={s}")),
                ..Look::default()
            })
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
    let _group = id();
    for (i, col) in d.columns.iter().enumerate() {
        put(&mut sheet, 0, i, &col.title, &header, None);
    }
    let mut r = 1u32;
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
    let mut columns = ColumnSet {
        size: u32::try_from(d.columns.len()).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for (i, col) in d.columns.iter().enumerate() {
        let texts = c.rows.iter().filter_map(|r| r.get(i).map(String::as_str));
        columns.items.insert(
            u32::try_from(i).unwrap_or(u32::MAX),
            width_format(width_of(&col.title, texts)),
        );
    }
    sheet.columns.push(columns);
    sheet.other.push((
        "viewSettings".to_string(),
        "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
<fixedRow>1</fixedRow><fixationPointColumn>0</fixationPointColumn>\
<fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
<topFixationPointRow>0</topFixationPointRow><screenBeginPointColumn>0</screenBeginPointColumn>\
<screenBeginPointRow>0</screenBeginPointRow><showNamedRowsAndColumns>false</showNamedRowsAndColumns>\
<showNamedRowsAndColumnsText>false</showNamedRowsAndColumnsText><currentLanguage/>\
<showComments>false</showComments></viewSettings>"
            .to_string(),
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
