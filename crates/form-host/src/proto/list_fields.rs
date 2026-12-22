use std::sync::Arc;

use bsl_vm::{Arg, CallResult, Execution, HostError, Value};
use md_model::Configuration;

use super::xml::PROLOG;

const OWNER: &str = "ДоступныеПоляКомпоновкиДанных";
const NS_CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
const NS_ENT: &str = "http://v8.1c.ru/8.1/data/enterprise";

pub(crate) struct ListFields {
    pub(crate) cfg: Arc<Configuration>,
    pub(crate) main_table: String,
    pub(crate) manual: bool,
    pub(crate) query: String,
    pub(crate) params: Vec<String>,
}

fn refused(what: &str) -> bsl_vm::CallError {
    HostError::not_implemented(OWNER, what).into()
}

impl dcs_objects::FieldsHost for ListFields {
    fn level(
        &self,
        ex: &mut Execution,
        field_use: u8,
        parent: &str,
    ) -> CallResult<Vec<dcs_objects::HostField>> {
        let xml = if self.manual {
            super::report_fields::list_query_level(
                &self.cfg,
                &self.query,
                &self.params,
                field_use,
                parent,
            )
            .map_err(|e| {
                refused(&format!(
                    "доступные поля списка с произвольным запросом: {e:?}"
                ))
            })?
        } else {
            let t = super::dlist::main_table(&self.cfg, &self.main_table)
                .map_err(|e| refused(&format!("доступные поля: {e:?}")))?;
            super::dcs::list_level(&self.cfg, &t, field_use, parent)
                .map_err(|e| refused(&format!("доступные поля: {e:?}")))?
        };
        let text = xml.strip_prefix(PROLOG).unwrap_or(&xml);
        let doc = roxmltree::Document::parse(text)
            .map_err(|e| refused(&format!("доступные поля отбора: {e}")))?;
        let mut out = Vec::new();
        for it in doc
            .root_element()
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "item")
        {
            let kid = |name: &str| {
                it.children()
                    .find(|c| c.is_element() && c.tag_name().name() == name)
            };
            let text_of = |name: &str| kid(name).and_then(|n| n.text()).unwrap_or("").to_string();
            let int = text_of("dataPathInt");
            let rus = kid("dataPathRus")
                .and_then(|n| n.text())
                .map_or_else(|| int.clone(), str::to_string);
            let types = match kid("valueType") {
                Some(vt) => type_description(ex, vt)?,
                None => ex.construct_by_name("ОписаниеТипов", &mut [])?,
            };
            out.push(dcs_objects::HostField {
                int,
                rus,
                title: text_of("title"),
                folder: text_of("isFolder") == "true",
                table: text_of("isTable") == "true",
                types,
            });
        }
        Ok(out)
    }
}

fn type_description(ex: &mut Execution, vt: roxmltree::Node<'_, '_>) -> CallResult<Value> {
    let types = ex.construct_by_name("Массив", &mut [])?;
    let mut number = Value::Undefined;
    let mut string = Value::Undefined;
    let mut date = Value::Undefined;
    let q = |n: roxmltree::Node<'_, '_>, name: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
            .and_then(|c| c.text())
            .unwrap_or("")
            .to_string()
    };
    for c in vt.children().filter(roxmltree::Node::is_element) {
        match c.tag_name().name() {
            "Type" => {
                let qname = c.text().unwrap_or("").trim();
                let (ns, local) = match qname.split_once(':') {
                    Some((p, l)) => (c.lookup_namespace_uri(Some(p)).unwrap_or(""), l),
                    None => (c.lookup_namespace_uri(None).unwrap_or(""), qname),
                };
                let ns = if ns == NS_CFG { "" } else { ns };
                let t = if local == "PointOfTime" && ns == NS_ENT {
                    ex.call_global("Тип", &mut [Arg::Val(Value::from("МоментВремени"))])?
                } else {
                    ex.call_global(
                        "ИзXMLТипа",
                        &mut [Arg::Val(Value::from(local)), Arg::Val(Value::from(ns))],
                    )?
                };
                if matches!(t, Value::Undefined) {
                    return Err(refused(&format!("тип поля {qname}")));
                }
                ex.call_method(&types, "Добавить", &mut [Arg::Val(t)], false)?;
            }
            "NumberQualifiers" => {
                let sign = match q(c, "AllowedSign").as_str() {
                    "Nonnegative" => "Nonnegative",
                    _ => "Any",
                };
                let sign = crate::open::system_enum_value(ex, "ДопустимыйЗнак", sign)?;
                let digits: i64 = q(c, "Digits").parse().unwrap_or(0);
                let fraction: i64 = q(c, "FractionDigits").parse().unwrap_or(0);
                number = ex.construct_by_name(
                    "КвалификаторыЧисла",
                    &mut [
                        Arg::Val(Value::from(digits)),
                        Arg::Val(Value::from(fraction)),
                        Arg::Val(sign),
                    ],
                )?;
            }
            "StringQualifiers" => {
                let allowed = match q(c, "AllowedLength").as_str() {
                    "Fixed" => "Fixed",
                    _ => "Variable",
                };
                let allowed = crate::open::system_enum_value(ex, "ДопустимаяДлина", allowed)?;
                let length: i64 = q(c, "Length").parse().unwrap_or(0);
                string = ex.construct_by_name(
                    "КвалификаторыСтроки",
                    &mut [Arg::Val(Value::from(length)), Arg::Val(allowed)],
                )?;
            }
            "DateQualifiers" => {
                let parts = match q(c, "DateFractions").as_str() {
                    "Date" => "Date",
                    "Time" => "Time",
                    _ => "DateTime",
                };
                let parts = crate::open::system_enum_value(ex, "ЧастиДаты", parts)?;
                date = ex.construct_by_name("КвалификаторыДаты", &mut [Arg::Val(parts)])?;
            }
            other => return Err(refused(&format!("{other} типа поля"))),
        }
    }
    Ok(ex.construct_by_name(
        "ОписаниеТипов",
        &mut [
            Arg::Val(types),
            Arg::Val(number),
            Arg::Val(string),
            Arg::Val(date),
        ],
    )?)
}
