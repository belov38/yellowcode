use std::rc::Rc;

use bsl_prim::Number;
use bsl_vm::{Arg, Exception, Execution, HostError, Value as VmValue};
use onec_client::{Assign, Input};

use super::super::planner::{self, Leaf, Leaves, REQUEST_PREFIXES, X, XText};
use super::{Shared, host_data};

const NS_CORE: &str = "http://v8.1c.ru/8.1/data/core";
const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(super) struct ClientLeaves;

fn not_here(ex: &mut Execution, what: &str) -> Exception {
    ex.error(HostError::not_implemented("Планировщик", what))
}

fn component(ex: &mut Execution, v: &VmValue, name: &str) -> Result<Option<i64>, Exception> {
    Ok(match ex.get_member(v, name)? {
        VmValue::Number(n) => n.to_i64().filter(|c| *c >= 0),
        _ => None,
    })
}

fn read_any(ex: &mut Execution, x: &X) -> Result<VmValue, Exception> {
    if x.xsi("nil").is_some_and(|n| n.plain() == "true") {
        return Ok(VmValue::Undefined);
    }
    let text = x.text.plain();
    match x.xsi("type") {
        Some(XText::QName(ns, t)) if ns == NS_XS => Ok(match t.as_str() {
            "string" => VmValue::from(text),
            "decimal" => {
                VmValue::Number(Number::parse(text).unwrap_or_else(|| Number::from_i64(0)))
            }
            "boolean" => VmValue::Bool(text == "true"),
            "dateTime" => {
                let t = ex.call_global("Тип", &mut [Arg::Val(VmValue::from("Дата"))])?;
                ex.call_global(
                    "XMLЗначение",
                    &mut [Arg::Val(t), Arg::Val(VmValue::from(text))],
                )?
            }
            _ => return Err(not_here(ex, &format!("Значение типа xs:{t}"))),
        }),
        Some(t) => Err(not_here(ex, &format!("Значение типа {}", t.plain()))),
        None => Ok(VmValue::from(text)),
    }
}

fn write_any(ex: &mut Execution, v: &VmValue) -> Result<X, Exception> {
    let typed = |t: &str, text: &str| {
        let mut x = X::with_text("", "value", text);
        x.attrs.push((
            NS_XSI.into(),
            "type".into(),
            XText::QName(NS_XS.into(), t.into()),
        ));
        x
    };
    Ok(match v {
        VmValue::Undefined => {
            let mut x = X::new("", "value");
            x.attrs
                .push((NS_XSI.into(), "nil".into(), XText::Plain("true".into())));
            x
        }
        VmValue::String(s) => typed("string", &s.to_string_lossy()),
        VmValue::Number(n) => typed("decimal", &n.to_string()),
        VmValue::Bool(b) => typed("boolean", &b.to_string()),
        VmValue::Date(d) => typed("dateTime", &d.to_xml_string()),
        _ => return Err(not_here(ex, "Значение (not a primitive)")),
    })
}

impl Leaves for ClientLeaves {
    fn read(&self, ex: &mut Execution, kind: Leaf, x: &X) -> Result<VmValue, Exception> {
        match kind {
            Leaf::Any => read_any(ex, x),
            Leaf::Color => {
                let t = x.text.plain();
                if t == "auto" {
                    return ex.construct_by_name("Цвет", &mut []);
                }
                let rgb = t
                    .strip_prefix('#')
                    .filter(|h| h.len() == 6)
                    .and_then(|h| u32::from_str_radix(h, 16).ok());
                match rgb {
                    Some(c) => {
                        let part = |s: u32| Arg::Val(VmValue::from(i64::from((c >> s) & 0xFF)));
                        ex.construct_by_name("Цвет", &mut [part(16), part(8), part(0)])
                    }
                    None => Err(not_here(ex, &format!("Цвет {t}"))),
                }
            }
            Leaf::Map => {
                let m = ex.construct_by_name("Соответствие", &mut [])?;
                for pair in x.kids.iter().filter(|k| k.name == "pair") {
                    let (Some(k), Some(v)) = (pair.kid("Key"), pair.kid("Value")) else {
                        continue;
                    };
                    let (k, v) = (read_any(ex, k)?, read_any(ex, v)?);
                    ex.call_method(&m, "Вставить", &mut [Arg::Val(k), Arg::Val(v)], false)?;
                }
                ex.construct_by_name("ФиксированноеСоответствие", &mut [Arg::Val(m)])
            }
            _ => Err(not_here(ex, &format!("{kind:?}"))),
        }
    }

    fn write(&self, ex: &mut Execution, kind: Leaf, v: &VmValue) -> Result<X, Exception> {
        match kind {
            Leaf::Any => write_any(ex, v),
            Leaf::Color => {
                let rgb = (
                    component(ex, v, "Красный")?,
                    component(ex, v, "Зеленый")?,
                    component(ex, v, "Синий")?,
                );
                let text = match rgb {
                    (Some(r), Some(g), Some(b)) => format!("#{r:02X}{g:02X}{b:02X}"),
                    _ => "auto".to_string(),
                };
                Ok(X::with_text("", "color", &text))
            }
            Leaf::Map => {
                let mut x = X::new("", "map");
                let Some(o) = v.as_object() else {
                    return Err(not_here(ex, "ЗначенияИзмерений"));
                };
                let len = o.iter_len(ex).unwrap_or(0);
                for i in 0..len {
                    let kv = o.iter_get(ex, i).map_err(|e| match e {
                        bsl_vm::CallError::Exc(e) => e,
                        bsl_vm::CallError::Host(h) => ex.error(h),
                    })?;
                    let key = ex.get_member(&kv, "Ключ")?;
                    let value = ex.get_member(&kv, "Значение")?;
                    let mut pair = X::new(NS_CORE, "pair");
                    pair.kids.push(write_any(ex, &key)?.renamed(NS_CORE, "Key"));
                    pair.kids
                        .push(write_any(ex, &value)?.renamed(NS_CORE, "Value"));
                    x.kids.push(pair);
                }
                Ok(x)
            }
            _ => Err(not_here(ex, &format!("{kind:?}"))),
        }
    }
}

pub(super) fn is_planner_field(f: &onec_client::FormField) -> bool {
    matches!(f.ty.ids.as_slice(), [id] if planner::type_guid().is_some_and(|g| g.eq_ignore_ascii_case(id)))
}

pub(super) fn of_raw(raw: &str) -> Option<VmValue> {
    let text = planner::xml::wrapped(raw, &[]);
    let doc = onec_client::roxmltree::Document::parse(&text).ok()?;
    let v = doc.root_element().first_element_child()?;
    Some(planner::from_xml(Rc::new(ClientLeaves), v))
}

pub(super) fn changes(
    ex: &mut Execution,
    bridge: &Shared,
    k: usize,
) -> Result<Vec<Assign>, Exception> {
    let kept: Vec<(usize, VmValue)> = host_data(ex)
        .map(|d| {
            d.attr_values
                .iter()
                .filter(|((f, _), _, v)| *f == k && planner::is_planner(v))
                .map(|((_, a), _, v)| (*a, v.clone()))
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    for (at, v) in kept {
        if !planner::take_changed(&v) {
            continue;
        }
        let name = bridge
            .borrow()
            .run_at(k)
            .and_then(|r| r.attributes().get(at))
            .map(|a| a.attribute.field.display_name().to_string());
        let (Some(name), Some(xml)) = (name, planner::write(ex, &v, REQUEST_PREFIXES)?) else {
            continue;
        };
        out.push(Assign {
            name,
            input: Input::Xml(xml),
        });
    }
    Ok(out)
}

pub(super) fn kept_changes(ex: &mut Execution) {
    let Some(d) = host_data(ex) else {
        return;
    };
    let values: Vec<((usize, usize), VmValue)> = d
        .attr_values
        .iter()
        .filter(|(_, _, v)| planner::is_planner(v))
        .map(|(at, _, v)| (*at, v.clone()))
        .collect();
    let bridge = d.bridge.clone();
    for ((k, place), v) in values {
        let Some(form) = bridge.borrow().form_id_at(k) else {
            continue;
        };
        let key = (form, place);
        let kept = if planner::is_changed(&v) {
            match planner::write(ex, &v, planner::ANSWER_PREFIXES) {
                Ok(Some(xml)) => Some(format!("<uo:v>{xml}</uo:v>")),
                _ => None,
            }
        } else {
            None
        };
        if let Some(d) = host_data(ex) {
            d.planners.retain(|(k, _)| *k != key);
            if let Some(raw) = kept {
                d.planners.push((key, raw));
            }
        }
    }
}

pub(super) fn kept_raw(
    ex: &mut Execution,
    bridge: &Shared,
    k: usize,
    place: usize,
) -> Option<String> {
    let form = bridge.borrow().form_id_at(k)?;
    host_data(ex)?
        .planners
        .iter()
        .find(|(key, _)| key.0 == form && key.1 == place)
        .map(|(_, raw)| raw.clone())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StandardCommand {
    Back,
    Today,
    Forward,
}

impl StandardCommand {
    pub(crate) fn of(name: &str) -> Option<StandardCommand> {
        match name {
            "Back" => Some(StandardCommand::Back),
            "Today" => Some(StandardCommand::Today),
            "Forward" => Some(StandardCommand::Forward),
            _ => None,
        }
    }
}

fn date_of(ex: &mut Execution, v: &VmValue, name: &str) -> Result<bsl_prim::BslDate, Exception> {
    match ex.get_member(v, name)? {
        VmValue::Date(d) => Ok(d),
        _ => Err(not_here(ex, &format!("{name} of a period that is no date"))),
    }
}

fn moved(
    ex: &mut Execution,
    periods: &VmValue,
    command: StandardCommand,
    today: bsl_prim::BslDate,
) -> Result<Vec<(bsl_prim::BslDate, bsl_prim::BslDate)>, Exception> {
    let count = match ex.call_method(periods, "Количество", &mut [], true)? {
        VmValue::Number(n) => n.to_i64().unwrap_or(0),
        _ => 0,
    };
    let mut out = Vec::new();
    for i in 0..count {
        let p = ex.call_method(periods, "Получить", &mut [Arg::Val(VmValue::from(i))], true)?;
        let (begin, end) = (date_of(ex, &p, "Начало")?, date_of(ex, &p, "Конец")?);
        let length = end.sub_date(begin).add(&Number::from_i64(1));
        let start = match command {
            StandardCommand::Back => begin.add_seconds(&Number::from_i64(0).sub(&length)),
            StandardCommand::Forward => begin.add_seconds(&length),
            StandardCommand::Today => {
                let d = today.parts();
                bsl_prim::BslDate::from_parts(d.year, d.month, d.day, 0, 0, 0).unwrap_or(today)
            }
        };
        let last = start.add_seconds(&length.sub(&Number::from_i64(1)));
        out.push((start, last));
    }
    Ok(out)
}

fn fill(
    ex: &mut Execution,
    periods: &VmValue,
    with: &[(bsl_prim::BslDate, bsl_prim::BslDate)],
) -> Result<(), Exception> {
    ex.call_method(periods, "Очистить", &mut [], false)?;
    for (b, e) in with {
        ex.call_method(
            periods,
            "Добавить",
            &mut [Arg::Val(VmValue::Date(*b)), Arg::Val(VmValue::Date(*e))],
            false,
        )?;
    }
    Ok(())
}

pub(crate) fn standard_command(
    ex: &mut Execution,
    inst: &bsl_vm::ModuleInstanceRef,
    main: &VmValue,
    attr: &str,
    item: VmValue,
    handler: &str,
    command: StandardCommand,
) -> Result<VmValue, Exception> {
    let planner = ex.get_member(main, attr)?;
    let periods = ex.get_member(&planner, "ТекущиеПериодыОтображения")?;
    let today = match ex.call_global("ТекущаяДата", &mut [])? {
        VmValue::Date(d) => d,
        _ => bsl_prim::BslDate::EMPTY,
    };
    let new = moved(ex, &periods, command, today)?;
    let standard = bsl_vm::Place::temp(VmValue::Bool(true));
    let mut result = VmValue::Undefined;
    if !handler.is_empty() {
        let given = ex.construct_by_name("Планировщик", &mut [])?;
        let given = ex.get_member(&given, "ТекущиеПериодыОтображения")?;
        fill(ex, &given, &new)?;
        let params = inst
            .module()
            .method(handler)
            .map_or(0, |(_, m)| m.params.len());
        let mut args: Vec<Arg> = vec![
            Arg::Val(item),
            Arg::Val(given),
            Arg::Place(standard.clone()),
        ];
        args.truncate(params);
        result = ex.call(inst, handler, &mut args)?;
    }
    if matches!(standard.temp_value(), Some(VmValue::Bool(true))) {
        fill(ex, &periods, &new)?;
    }
    Ok(result)
}
