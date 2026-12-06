use crate::compose::{catalog_type, refuse, template_of};
use crate::process::processor_of;
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, TypeId, TypeIdx, Value};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const OUTPUT: &str = "DataCompositionResultSpreadsheetDocumentOutputProcessor";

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

fn shown(ex: &mut Execution, v: &Value) -> CallResult<String> {
    if !crate::compose::is(v, "StandardPeriod") {
        return Ok(ex.present(v)?.to_string_lossy());
    }
    let variant = ex.get_member(v, "Вариант")?;
    if crate::compose::enum_name(&variant) != Some("Custom") {
        return Err(refuse(OUTPUT, "Вывести: период не произвольный"));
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
                match (&t.plan.records, &computed.records) {
                    (Some(plan), Some(records)) => crate::records::write(ex, &doc, plan, records)?,
                    _ => write(ex, &doc, &t.plan, &computed)?,
                }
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
        let series_set = ex.get_member(&chart, "Серии")?;
        let mut series = Vec::new();
        for r in &c.resources {
            let title = plan
                .resources
                .get(*r)
                .map_or(String::new(), |r| r.title.clone());
            let s = call(
                ex,
                &series_set,
                "Добавить",
                vec![Value::from(title.as_str())],
            )?;
            set(ex, &s, "Значение", Value::from(title.as_str()))?;
            set(ex, &s, "Расшифровка", Value::Undefined)?;
            series.push(s);
        }
        let point_set = ex.get_member(&chart, "Точки")?;
        for p in points {
            let point = call(
                ex,
                &point_set,
                "Добавить",
                vec![Value::from(p.text.as_str())],
            )?;
            set(ex, &point, "Значение", p.value.clone())?;
            if let Some(d) = details {
                set(ex, &point, "Расшифровка", d.new_id())?;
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
    }
    Ok(())
}
