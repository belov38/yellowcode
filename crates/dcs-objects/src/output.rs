use crate::compose::{catalog_type, refuse, template_of};
use crate::process::processor_of;
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, TypeId, TypeIdx, Value};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const OUTPUT: &str = "DataCompositionResultSpreadsheetDocumentOutputProcessor";
const PIE_COLORS: &[&str] = &["#4CC8FF", "#FF8779", "#FFC000", "#5FC26E"];

pub(crate) struct Output {
    ty: TypeIdx,
    doc: RefCell<Option<Value>>,
}

pub(crate) fn construct(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let ty = catalog_type(OUTPUT).ok_or_else(|| refuse(OUTPUT, "Новый"))?;
    Ok(Value::Object(Rc::new(Output {
        ty,
        doc: RefCell::new(None),
    })))
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = platform_catalog::catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_en.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_en.as_str())
    }
}

fn set(ex: &mut Execution, obj: &Value, name: &str, v: Value) -> CallResult<()> {
    ex.set_member(obj, name, v)?;
    Ok(())
}

fn call(ex: &mut Execution, obj: &Value, name: &str, args: Vec<Value>) -> CallResult<Value> {
    let mut args: Vec<Arg> = args.into_iter().map(Arg::Val).collect();
    Ok(ex.call_method(obj, name, &mut args, true)?)
}

fn run(ex: &mut Execution, obj: &Value, name: &str, args: Vec<Value>) -> CallResult<()> {
    let mut args: Vec<Arg> = args.into_iter().map(Arg::Val).collect();
    ex.call_method(obj, name, &mut args, false)?;
    Ok(())
}

pub(crate) fn shown(ex: &mut Execution, v: &Value) -> CallResult<String> {
    if matches!(v, Value::Date(d) if *d == bsl_prim::BslDate::EMPTY) {
        return Ok(String::new());
    }
    if !crate::compose::is(v, "StandardPeriod") {
        return Ok(ex.present(v)?.to_string_lossy());
    }
    let variant = ex.get_member(v, "Вариант")?;
    if crate::compose::enum_name(&variant) == Some("Month") {
        return Err(refuse(OUTPUT, "Вывести: вариант периода Месяц"));
    }
    let begin = ex.get_member(v, "ДатаНачала")?;
    let end = ex.get_member(v, "ДатаОкончания")?;
    let empty = |d: &Value| matches!(d, Value::Date(d) if *d == bsl_prim::BslDate::EMPTY);
    if empty(&begin) && empty(&end) {
        return Ok(String::new());
    }
    let mut parts = Vec::new();
    for d in [begin, end] {
        let s = ex.call_global(
            "Формат",
            &mut [Arg::Val(d), Arg::Val(Value::from("ДФ=dd.MM.yyyy"))],
        )?;
        parts.push(ex.present(&s)?.to_string_lossy());
    }
    Ok(parts.join(" - "))
}

fn repeated_areas(ex: &Execution, doc: &Value) {
    if !crate::compose::before(ex.env().compat(), (8, 3, 22)) {
        return;
    }
    if let Some(mut sheet) = sheet_doc::sheet_of(doc) {
        crate::widths::count_characters(&mut sheet);
        sheet_doc::set_sheet(doc, sheet);
    }
}

impl HostObject for Output {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(OUTPUT, member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(OUTPUT, member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "SetDocument" => {
                let d = bsl_stdlib::bind::arg_value(ex, args.first())?;
                if !crate::compose::is(&d, "SpreadsheetDocument") {
                    return Err(bsl_stdlib::bind::type_mismatch(1).into());
                }
                *self.doc.borrow_mut() = Some(d);
                Ok(Value::Undefined)
            }
            "Output" => {
                if args.iter().skip(1).any(|a| !matches!(a, Arg::Omitted)) {
                    return Err(refuse(OUTPUT, "Вывести: параметры после процессора"));
                }
                let p = bsl_stdlib::bind::arg_value(ex, args.first())?;
                let Some(proc) = processor_of(&p) else {
                    return Err(bsl_stdlib::bind::type_mismatch(1).into());
                };
                let Some((template, computed)) = proc.state.borrow().clone() else {
                    return Err(refuse(OUTPUT, "Вывести: процессор не инициализирован"));
                };
                let doc = self
                    .doc
                    .borrow()
                    .clone()
                    .ok_or_else(|| refuse(OUTPUT, "Вывести без документа"))?;
                let Some(t) = template_of(&template) else {
                    return Err(refuse(OUTPUT, "Вывести: макет"));
                };
                let titled = t.plan.pivot.is_some()
                    || t.plan.hier.is_none() && (t.plan.group.is_some() || t.plan.detail.is_some());
                if t.plan.title.is_some()
                    && t.plan.records.is_none()
                    && !titled
                    && t.plan.parts.is_empty()
                {
                    return Err(refuse(
                        OUTPUT,
                        "Вывести: заголовок настроек над этим результатом",
                    ));
                }
                if !t.plan.parts.is_empty() {
                    crate::parts::write(ex, &doc, &t.plan, &computed.parts)?;
                    repeated_areas(ex, &doc);
                    return Ok(doc);
                }
                match (
                    &t.plan.records,
                    &computed.records,
                    &t.plan.table,
                    &computed.table,
                ) {
                    (Some(plan), Some(records), _, _) => {
                        crate::records::write(ex, &doc, plan, records)?;
                    }
                    _ if t.plan.pivot.is_some() => {
                        let (Some(p), Some(c)) = (&t.plan.pivot, &computed.pivot) else {
                            return Err(refuse(OUTPUT, "Вывести: таблица ресурсов"));
                        };
                        let param = match t.plan.data_params.as_slice() {
                            [] => None,
                            [(title, v)] => Some(format!("{title}: {}", shown(ex, v)?)),
                            _ => {
                                return Err(refuse(
                                    OUTPUT,
                                    "Вывести: таблица ресурсов с несколькими параметрами данных",
                                ));
                            }
                        };
                        let mut lines: Vec<(&str, String)> =
                            param.into_iter().map(|t| ("Параметры:", t)).collect();
                        for f in crate::table::filter_lines(ex, &t.plan.filters)? {
                            lines.push(("Отбор:", f));
                        }
                        let details = crate::details::of(&computed.details);
                        crate::pivot::write(
                            ex,
                            &doc,
                            p,
                            c,
                            &lines,
                            t.plan.title.as_deref(),
                            details,
                        )?;
                    }
                    _ if t.plan.hier.is_some() => {
                        let (Some(h), Some(c)) = (&t.plan.hier, &computed.hier) else {
                            return Err(refuse(OUTPUT, "Вывести: группировка иерархии"));
                        };
                        let [(title, v)] = t.plan.data_params.as_slice() else {
                            return Err(refuse(
                                OUTPUT,
                                "Вывести: группировка иерархии не под одним параметром данных",
                            ));
                        };
                        let text = format!("{title}: {}", shown(ex, v)?);
                        let details = crate::details::of(&computed.details);
                        crate::hier::write(ex, &doc, h, c, &text, details)?;
                    }
                    _ if t.plan.group.is_some() => {
                        let (Some(gp), Some(c)) = (&t.plan.group, &computed.group) else {
                            return Err(refuse(
                                OUTPUT,
                                "Вывести: группировка над детальными записями",
                            ));
                        };
                        crate::group::write(ex, &doc, &t.plan, gp, c)?;
                    }
                    _ if t.plan.detail.is_some() => {
                        let (Some(d), Some(c)) = (&t.plan.detail, &computed.detail) else {
                            return Err(refuse(OUTPUT, "Вывести: детальные записи"));
                        };
                        if !t.plan.data_params.is_empty() {
                            return Err(refuse(
                                OUTPUT,
                                "Вывести: параметры данных над детальными записями",
                            ));
                        }
                        let details = crate::details::of(&computed.details);
                        crate::detail::write(ex, &doc, d, c, t.plan.title.as_deref(), details)?;
                    }
                    (_, _, Some(table), Some(c)) => {
                        if !t.plan.data_params.is_empty() {
                            return Err(refuse(OUTPUT, "Вывести: параметры данных над таблицей"));
                        }
                        let details = crate::details::of(&computed.details);
                        crate::table::write(ex, &doc, &t.plan, table, c, details)?;
                    }
                    _ => write(ex, &doc, &t.plan, &computed)?,
                }
                repeated_areas(ex, &doc);
                Ok(doc)
            }
            _ => Err(refuse(OUTPUT, en)),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &crate::compose::Plan,
    computed: &crate::process::Computed,
) -> CallResult<()> {
    match plan.data_params.as_slice() {
        [] => {}
        [(title, v)] => {
            let shown = shown(ex, v)?;
            for (col, text) in [
                (1i64, "Параметры:".to_string()),
                (2i64, format!("{title}: {shown}")),
            ] {
                let area = call(
                    ex,
                    doc,
                    "Область",
                    vec![
                        Value::from(2i64),
                        Value::from(col),
                        Value::from(2i64),
                        Value::from(col),
                    ],
                )?;
                set(ex, &area, "Текст", Value::from(text.as_str()))?;
            }
        }
        _ => return Err(refuse(OUTPUT, "Вывести: несколько параметров данных")),
    }
    let details = crate::details::of(&computed.details);
    let kind = bsl_stdlib::api::system_enum_value("ТипРисункаТабличногоДокумента", "Диаграмма")
        .unwrap_or(Value::Undefined);
    for (i, (c, points)) in plan.charts.iter().zip(&computed.charts).enumerate() {
        let drawings = ex.get_member(doc, "Рисунки")?;
        let drawing = call(ex, &drawings, "Добавить", vec![kind.clone()])?;
        set(
            ex,
            &drawing,
            "Имя",
            Value::from(format!("D{}", i + 1).as_str()),
        )?;
        set(ex, &drawing, "Расшифровка", Value::Undefined)?;
        let chart = ex.get_member(&drawing, "Объект")?;
        set(ex, &chart, "ТипДиаграммы", c.chart_type.clone())?;
        set(ex, &chart, "ПрозрачныйФон", Value::Bool(true))?;
        let plot = ex.get_member(&chart, "ОбластьПостроения")?;
        set(ex, &plot, "ПрозрачныйФон", Value::Bool(true))?;
        crate::charts::remember(
            &chart,
            crate::charts::ChartScales {
                points: c.points_scale.clone(),
                values: c.values_scale.clone(),
                spline: c.spline.map(str::to_string),
                marker: c.marker.map(str::to_string),
                trendlines: c.trendlines.clone(),
                series_color: c.save_colors.then(|| "#4CC8FF".to_string()),
                palette: c.palette.map(str::to_string),
                values_title: (crate::compose::enum_name(&c.chart_type) == Some("Scatter")
                    && c.values_scale.is_none())
                .then(|| {
                    c.resources
                        .first()
                        .and_then(|r| plan.resources.get(*r))
                        .map(|r| r.title.clone())
                })
                .flatten(),
                ..crate::charts::ChartScales::default()
            },
        );
        match c.legend {
            None => {}
            Some(l @ ("None" | "Top")) => {
                let legend = ex.get_member(&chart, "ОбластьЛегенды")?;
                let name = if l == "None" { "Нет" } else { "Верх" };
                let v = bsl_stdlib::api::system_enum_value("РасположениеЛегендыДиаграммы", name)
                    .unwrap_or(Value::Undefined);
                set(ex, &legend, "Расположение", v)?;
            }
            Some(other) => {
                return Err(refuse(
                    OUTPUT,
                    &format!("Вывести: расположение легенды {other}"),
                ));
            }
        }
        if crate::compose::enum_name(&c.chart_type) == Some("Pie") && c.series.is_none() {
            let [r] = c.resources.as_slice() else {
                return Err(refuse(
                    OUTPUT,
                    "Вывести: круговая диаграмма не одного ресурса",
                ));
            };
            if points.len() > PIE_COLORS.len() {
                return Err(refuse(
                    OUTPUT,
                    "Вывести: круговая диаграмма с цветами палитры дальше четвертого",
                ));
            }
            let title = plan
                .resources
                .get(*r)
                .map_or(String::new(), |r| r.title.clone());
            if let Some(d) = details {
                let _chart = d.new_id();
                let _resource = d.new_id();
            }
            let point_set = ex.get_member(&chart, "Точки")?;
            let point = call(
                ex,
                &point_set,
                "Добавить",
                vec![Value::from(title.as_str())],
            )?;
            set(ex, &point, "Значение", Value::from(title.as_str()))?;
            set(ex, &point, "Расшифровка", Value::Undefined)?;
            let series_set = ex.get_member(&chart, "Серии")?;
            for p in points {
                let s = call(
                    ex,
                    &series_set,
                    "Добавить",
                    vec![Value::from(p.text.as_str())],
                )?;
                set(ex, &s, "Значение", p.value.clone())?;
                let (sid, vid) = match details {
                    Some(d) => {
                        let _point = d.new_id();
                        (d.new_id(), d.new_id())
                    }
                    None => (Value::Undefined, Value::Undefined),
                };
                set(ex, &s, "Расшифровка", sid)?;
                if let Some(Some(sum)) = p.sums.first() {
                    run(
                        ex,
                        &chart,
                        "УстановитьЗначение",
                        vec![point.clone(), s.clone(), sum.clone(), vid],
                    )?;
                }
            }
            if c.save_colors {
                crate::charts::remember(
                    &chart,
                    crate::charts::ChartScales {
                        series_colors: PIE_COLORS
                            .iter()
                            .take(points.len())
                            .map(|c| (*c).to_string())
                            .collect(),
                        values_title: Some(title.clone()),
                        ..crate::charts::chart_scales(&chart).unwrap_or_default()
                    },
                );
            }
            continue;
        }
        let series_set = ex.get_member(&chart, "Серии")?;
        let mut series = Vec::new();
        let grouped = computed.series.get(i).cloned().flatten();
        for r in &c.resources {
            let (title, key) = match &grouped {
                Some((v, t)) => (t.clone(), v.clone()),
                None => {
                    let t = plan
                        .resources
                        .get(*r)
                        .map_or(String::new(), |r| r.title.clone());
                    let v = Value::from(t.as_str());
                    (t, v)
                }
            };
            let s = call(
                ex,
                &series_set,
                "Добавить",
                vec![Value::from(title.as_str())],
            )?;
            set(ex, &s, "Значение", key)?;
            set(ex, &s, "Расшифровка", Value::Undefined)?;
            let scale = computed.scales.get(*r).copied().unwrap_or(0);
            if scale > 0 {
                let f = Value::from(format!("ЧДЦ={scale}").as_str());
                set(ex, &s, "ФорматЗначенийВПодписях", f.clone())?;
                set(ex, &s, "ФорматВТаблицеДанных", f)?;
            }
            series.push(s);
        }
        if let Some(d) = details {
            let _chart = d.new_id();
            for _ in &series {
                let _series = d.new_id();
            }
        }
        let point_set = ex.get_member(&chart, "Точки")?;
        let mut values: Vec<(Value, Vec<Option<Value>>)> = Vec::new();
        for p in points {
            let point = call(
                ex,
                &point_set,
                "Добавить",
                vec![Value::from(p.text.as_str())],
            )?;
            set(ex, &point, "Значение", p.value.clone())?;
            if c.color_priority {
                set(ex, &point, "ПриоритетЦвета", Value::Bool(true))?;
            }
            if let Some(d) = details {
                set(ex, &point, "Расшифровка", d.new_id())?;
            }
            if grouped.is_some() {
                if let Some(d) = details {
                    let _group = d.new_id();
                }
                values.push((point, p.sums.clone()));
                continue;
            }
            for (s, sum) in series.iter().zip(&p.sums) {
                let Some(sum) = sum else { continue };
                let id = details.map_or(Value::Undefined, |d| d.new_id());
                run(
                    ex,
                    &chart,
                    "УстановитьЗначение",
                    vec![point.clone(), s.clone(), sum.clone(), id],
                )?;
            }
        }
        if grouped.is_some() {
            if let Some(d) = details {
                let _group = d.new_id();
                for s in &series {
                    set(ex, s, "Расшифровка", d.new_id())?;
                }
            }
            for (point, sums) in values {
                for (s, sum) in series.iter().zip(&sums) {
                    let Some(sum) = sum else { continue };
                    let id = details.map_or(Value::Undefined, |d| d.new_id());
                    run(
                        ex,
                        &chart,
                        "УстановитьЗначение",
                        vec![point.clone(), s.clone(), sum.clone(), id],
                    )?;
                }
            }
        }
    }
    match (plan.charts.as_slice(), plan.data_params.as_slice()) {
        ([_], [(title, v)]) => {
            let text = format!("{title}: {}", shown(ex, v)?);
            if plan.grid.is_some() {
                return Err(refuse(
                    OUTPUT,
                    "Вывести: детальные записи под параметром данных",
                ));
            }
            let mut lines = vec![("Параметры:", text)];
            for f in crate::table::filter_lines(ex, &plan.filters)? {
                lines.push(("Отбор:", f));
            }
            chart_layout(ex, doc, &lines, None)?;
        }
        ([_], []) => {
            let grid = match (&plan.grid, &computed.grid) {
                (Some(g), Some(c)) => Some((g, c, details)),
                (None, None) => None,
                _ => return Err(refuse(OUTPUT, "Вывести: детальные записи")),
            };
            if plan.filters.iter().any(|f| f.shown) {
                return Err(refuse(
                    OUTPUT,
                    "Вывести: отбор над диаграммой без параметра данных",
                ));
            }
            chart_layout(ex, doc, &[], grid)?;
        }
        _ if plan.grid.is_some() => {
            return Err(refuse(
                OUTPUT,
                "Вывести: детальные записи не после одной диаграммы",
            ));
        }
        ([], params) if plan.query.is_empty() => {
            let mut lines = Vec::new();
            for (i, (title, v)) in params.iter().enumerate() {
                let label = if i == 0 { "Параметры:" } else { "" };
                lines.push((label, format!("{title}: {}", shown(ex, v)?)));
            }
            for f in crate::table::filter_lines(ex, &plan.filters)? {
                lines.push(("Отбор:", f));
            }
            if !lines.is_empty() {
                heading_layout(ex, doc, &lines)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn heading_layout(ex: &mut Execution, doc: &Value, lines: &[(&str, String)]) -> CallResult<()> {
    use sheet_doc::model::Sheet;
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(crate::table::width_format(72)),
        height: u32::try_from(lines.len())
            .unwrap_or(u32::MAX)
            .saturating_add(2),
        ..Sheet::default()
    };
    let font = crate::appearance::Font {
        height: 10,
        ..crate::appearance::Font::default()
    };
    info_block_font(ex, &mut sheet, lines, Some(&font))?;
    sheet
        .other
        .push(("vgLevels".to_string(), "<vgLevels>1</vgLevels>".to_string()));
    sheet.other.push((
        "vg".to_string(),
        match lines.len() {
            0 | 1 => "<vg><b>1</b><g>Begin</g></vg>".to_string(),
            n => format!("<vg><b>1</b><e>{n}</e><g>Begin</g></vg>"),
        },
    ));
    sheet.other.push((
        "viewSettings".to_string(),
        "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
<fixationPointColumn>0</fixationPointColumn><fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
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
        return Err(refuse(OUTPUT, "Вывести: не табличный документ"));
    }
    Ok(())
}

pub(crate) fn params_block_font(
    ex: &mut Execution,
    sheet: &mut sheet_doc::model::Sheet,
    text: &str,
    font: Option<&crate::appearance::Font>,
) -> CallResult<()> {
    info_block_font(ex, sheet, &[("Параметры:", text.to_string())], font)
}

pub(crate) fn info_block_font(
    ex: &mut Execution,
    sheet: &mut sheet_doc::model::Sheet,
    lines: &[(&str, String)],
    font: Option<&crate::appearance::Font>,
) -> CallResult<()> {
    use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Row};
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let fmt = |items| Rc::new(Format { items });
    let tall = fmt(vec![raw("height", "40")]);
    let top = fmt(vec![raw("verticalAlignment", "Top")]);
    let label = match font {
        Some(f) => fmt(vec![
            ("font".to_string(), FormatItem::Font(f.xml())),
            raw("verticalAlignment", "Top"),
        ]),
        None => top.clone(),
    };
    let width = |t: &str| match font {
        Some(f) if f.height >= 10 => crate::widths::text_width(crate::widths::Face::Arial10, t),
        _ => crate::widths::text_width(crate::widths::Face::Arial8, t).saturating_sub(1),
    };
    let block_id = crate::table::columns_id(ex)?;
    let gap_id = crate::table::columns_id(ex)?;
    let cell = |f: &Rc<Format>, t: &str| Cell {
        fmt: Some(f.clone()),
        text: vec![(String::new(), t.to_string())],
        ..Cell::default()
    };
    let mut first = Row {
        fmt: Some(tall.clone()),
        ..Row::default()
    };
    first.cells.insert(0, cell(&top, ""));
    sheet.rows.insert(0, first);
    for (i, (head, text)) in lines.iter().enumerate() {
        let mut line = Row {
            columns_id: Some(block_id.clone()),
            ..Row::default()
        };
        line.cells.insert(0, cell(&label, head));
        line.cells.insert(1, cell(&label, text));
        sheet.rows.insert(1 + i as u32, line);
    }
    let old = before_8_3_14(ex.env().compat());
    let mut gap = Row {
        columns_id: Some(if old {
            block_id.clone()
        } else {
            gap_id.clone()
        }),
        fmt: Some(tall),
        ..Row::default()
    };
    if old {
        gap.cells.insert(0, cell(&label, ""));
        gap.cells.insert(
            1,
            Cell {
                fmt: Some(label.clone()),
                ..Cell::default()
            },
        );
    } else {
        gap.cells.insert(0, cell(&top, ""));
    }
    sheet.rows.insert(1 + lines.len() as u32, gap);
    sheet.columns.push(ColumnSet {
        size: 1,
        ..ColumnSet::default()
    });
    let mut block = ColumnSet {
        id: Some(block_id),
        size: 2,
        ..ColumnSet::default()
    };
    let widest = |f: &dyn Fn(&(&str, String)) -> u32| lines.iter().map(f).max().unwrap_or(0);
    block
        .items
        .insert(0, crate::table::width_format(widest(&|l| width(l.0))));
    block
        .items
        .insert(1, crate::table::width_format(widest(&|l| width(&l.1))));
    sheet.columns.push(block);
    if !old {
        sheet.columns.push(ColumnSet {
            id: Some(gap_id),
            size: 1,
            ..ColumnSet::default()
        });
    }
    Ok(())
}

pub(crate) fn title_width(text: &str) -> u32 {
    let w = crate::widths::text_width(crate::widths::Face::Arial10Bold, text);
    (w * 18).div_ceil(10).min(480)
}

pub(crate) fn head_block(
    ex: &mut Execution,
    sheet: &mut sheet_doc::model::Sheet,
    title: Option<&str>,
    lines: &[(&str, String)],
    font: Option<&crate::appearance::Font>,
    default_set: bool,
) -> CallResult<u32> {
    head_block_styled(ex, sheet, title, lines, font, default_set, None)
}

pub(crate) fn head_block_styled(
    ex: &mut Execution,
    sheet: &mut sheet_doc::model::Sheet,
    title: Option<&str>,
    lines: &[(&str, String)],
    font: Option<&crate::appearance::Font>,
    default_set: bool,
    title_style: Option<&crate::appearance::Style>,
) -> CallResult<u32> {
    use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Row};
    let Some(title) = title else {
        if lines.is_empty() {
            return Ok(0);
        }
        info_block_font(ex, sheet, lines, font)?;
        if !default_set {
            if let Some(i) = sheet.columns.iter().position(|c| c.id.is_none()) {
                sheet.columns.remove(i);
            }
        }
        return Ok(2 + lines.len() as u32);
    };
    let old = before_8_3_14(ex.env().compat());
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let fmt = |items| Rc::new(Format { items });
    let tall = fmt(vec![raw("height", "40")]);
    let top = fmt(vec![raw("verticalAlignment", "Top")]);
    let big = crate::appearance::Font {
        height: 18,
        bold: true,
        ..crate::appearance::Font::default()
    };
    let title_font = match title_style {
        None => Some(&big),
        Some(s) => s.font.as_ref(),
    };
    let mut title_items: Vec<_> = title_font
        .map(|f| ("font".to_string(), FormatItem::Font(f.xml())))
        .into_iter()
        .collect();
    title_items.push(raw("verticalAlignment", "Top"));
    if let Some(c) = title_style.and_then(|s| s.text.as_deref()) {
        title_items.push(raw("textColor", c));
    }
    let title_fmt = fmt(title_items);
    let label = match font {
        Some(f) => fmt(vec![
            ("font".to_string(), FormatItem::Font(f.xml())),
            raw("verticalAlignment", "Top"),
        ]),
        None => top.clone(),
    };
    let width = |t: &str| match font {
        Some(f) if f.height >= 10 => crate::widths::text_width(crate::widths::Face::Arial10, t),
        _ => crate::widths::text_width(crate::widths::Face::Arial8, t).saturating_sub(1),
    };
    let cell = |f: &Rc<Format>, t: Option<&str>| Cell {
        fmt: Some(f.clone()),
        text: t
            .map(|t| vec![(String::new(), t.to_string())])
            .unwrap_or_default(),
        ..Cell::default()
    };
    let row = |id: Option<&String>, tall_row: bool, cells: Vec<Cell>| {
        let mut r = Row {
            columns_id: id.cloned(),
            fmt: tall_row.then(|| tall.clone()),
            ..Row::default()
        };
        for (i, c) in cells.into_iter().enumerate() {
            r.cells.insert(u32::try_from(i).unwrap_or(u32::MAX), c);
        }
        r
    };
    if default_set {
        sheet.columns.push(ColumnSet {
            size: 1,
            ..ColumnSet::default()
        });
    }
    sheet
        .rows
        .insert(0, row(None, true, vec![cell(&top, Some(""))]));
    let title_id = crate::table::columns_id(ex)?;
    sheet.rows.insert(
        1,
        row(Some(&title_id), false, vec![cell(&title_fmt, Some(title))]),
    );
    let mut title_set = ColumnSet {
        id: Some(title_id.clone()),
        size: 1,
        ..ColumnSet::default()
    };
    if !title.is_empty() {
        title_set.items.insert(
            0,
            crate::table::width_format(match title_font {
                Some(_) => title_width(title),
                None => {
                    crate::widths::text_width(crate::widths::Face::Arial8, title).saturating_sub(1)
                }
            }),
        );
    }
    sheet.columns.push(title_set);
    let own_gap =
        |ex: &mut Execution, sheet: &mut sheet_doc::model::Sheet, at: u32| -> CallResult<()> {
            let id = crate::table::columns_id(ex)?;
            sheet
                .rows
                .insert(at, row(Some(&id), true, vec![cell(&top, Some(""))]));
            sheet.columns.push(ColumnSet {
                id: Some(id),
                size: 1,
                ..ColumnSet::default()
            });
            Ok(())
        };
    if lines.is_empty() {
        if old {
            sheet.rows.insert(
                2,
                row(Some(&title_id), true, vec![cell(&title_fmt, Some(""))]),
            );
        } else {
            own_gap(ex, sheet, 2)?;
        }
        return Ok(3);
    }
    own_gap(ex, sheet, 2)?;
    let block_id = crate::table::columns_id(ex)?;
    let n = lines.len() as u32;
    for (i, (head, text)) in lines.iter().enumerate() {
        sheet.rows.insert(
            3 + i as u32,
            row(
                Some(&block_id),
                false,
                vec![cell(&label, Some(head)), cell(&label, Some(text))],
            ),
        );
    }
    let mut block = ColumnSet {
        id: Some(block_id.clone()),
        size: 2,
        ..ColumnSet::default()
    };
    let widest = |f: &dyn Fn(&(&str, String)) -> u32| lines.iter().map(f).max().unwrap_or(0);
    block
        .items
        .insert(0, crate::table::width_format(widest(&|l| width(l.0))));
    block
        .items
        .insert(1, crate::table::width_format(widest(&|l| width(&l.1))));
    sheet.columns.push(block);
    if old {
        sheet.rows.insert(
            3 + n,
            row(
                Some(&block_id),
                true,
                vec![cell(&label, Some("")), cell(&label, None)],
            ),
        );
    } else {
        own_gap(ex, sheet, 3 + n)?;
    }
    Ok(4 + n)
}

pub(crate) fn before_8_3_14(c: bsl_prim::CompatMode) -> bool {
    match c {
        bsl_prim::CompatMode::Version(a, b, d) => (a, b, d) < (8, 3, 14),
        _ => false,
    }
}

fn chart_layout(
    ex: &mut Execution,
    doc: &Value,
    lines: &[(&str, String)],
    grid: Option<(
        &crate::grid::GridPlan,
        &crate::grid::Computed,
        Option<&crate::details::DetailsData>,
    )>,
) -> CallResult<()> {
    use sheet_doc::model::{ColumnSet, DrawingPlace, Format, FormatItem, Row, Sheet};
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let fmt = |items| Rc::new(Format { items });
    let area_row = fmt(vec![raw("width", "2")]);
    let auto = fmt(vec![raw("autoWidthCalculation", "true")]);
    let drawing = fmt(vec![
        (
            "drawingBorder".to_string(),
            FormatItem::Line(
                "<line width=\"0\" gap=\"false\"><v8ui:style xsi:type=\"v8ui:SpreadsheetDocumentDrawingLineType\">None</v8ui:style></line>"
                    .to_string(),
            ),
        ),
        raw("verticalAlignment", "Top"),
        raw("backColor", "style:FieldBackColor"),
    ]);
    let mut sheet = Sheet {
        composed: true,
        default_format: Some(crate::table::width_format(72)),
        height: if lines.is_empty() {
            31
        } else {
            33 + lines.len() as u32
        },
        ..Sheet::default()
    };
    let top: u32 = match lines {
        [_, ..] => {
            let font = crate::appearance::Font {
                height: 10,
                ..crate::appearance::Font::default()
            };
            info_block_font(ex, &mut sheet, lines, Some(&font))?;
            2 + lines.len() as u32
        }
        [] => {
            sheet.columns.push(ColumnSet {
                size: if grid.is_some() { 0 } else { 1 },
                ..ColumnSet::default()
            });
            0
        }
    };
    let area_id = crate::table::columns_id(ex)?;
    for r in top..top + 30 {
        sheet.rows.insert(
            r,
            Row {
                columns_id: Some(area_id.clone()),
                fmt: Some(area_row.clone()),
                ..Row::default()
            },
        );
    }
    sheet.rows.insert(
        top + 30,
        Row {
            columns_id: Some(area_id.clone()),
            ..Row::default()
        },
    );
    let mut area = ColumnSet {
        id: Some(area_id),
        size: 5,
        ..ColumnSet::default()
    };
    for c in 0..5 {
        area.items.insert(c, auto.clone());
    }
    sheet.columns.push(area);
    if let Some((g, c, details)) = grid {
        sheet.height = crate::grid::write(ex, &mut sheet, top + 31, g, c, details)?;
    }
    sheet.drawing_places.push(DrawingPlace {
        begin_row: top,
        begin_row_offset: 8,
        end_row: top + 30,
        end_row_offset: 0,
        begin_col: 0,
        begin_col_offset: 8,
        end_col: 5,
        end_col_offset: 0,
        fmt: Some(drawing),
    });
    if !lines.is_empty() {
        sheet
            .other
            .push(("vgLevels".to_string(), "<vgLevels>1</vgLevels>".to_string()));
        let end = match lines.len() {
            1 => String::new(),
            n => format!("<e>{n}</e>"),
        };
        sheet.other.push((
            "vg".to_string(),
            format!("<vg><b>1</b>{end}<g>Begin</g></vg>"),
        ));
    }
    sheet.other.push((
        "viewSettings".to_string(),
        "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
<fixationPointColumn>0</fixationPointColumn><fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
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
        return Err(refuse(OUTPUT, "Вывести: не табличный документ"));
    }
    Ok(())
}
