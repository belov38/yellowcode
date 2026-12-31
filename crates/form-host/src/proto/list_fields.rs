use std::sync::Arc;

use bsl_vm::{Arg, CallResult, Execution, HostError, Value};
use md_model::Configuration;

use super::xml::PROLOG;

const OWNER: &str = "ДоступныеПоляКомпоновкиДанных";
const NS_CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
const NS_CORE: &str = "http://v8.1c.ru/8.1/data/core";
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

impl ListFields {
    fn level_xml(&self, manual: bool, field_use: u8, parent: &str) -> CallResult<String> {
        let xml = if manual {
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
        Ok(xml)
    }

    pub(crate) fn filters_by(&self, path: &str) -> CallResult<bool> {
        let named = self.knows(path);
        let rest = path.split_once('.');
        if named && rest.is_none() {
            return Ok(true);
        }
        let found = |r: CallResult<bool>| if named { Ok(r.unwrap_or(true)) } else { r };
        if found(self.has_field(self.manual, path))? {
            return Ok(true);
        }
        Ok(self.manual && !self.main_table.is_empty() && found(self.has_field(false, path))?)
    }

    pub(crate) fn knows(&self, path: &str) -> bool {
        let first = path.split('.').next().unwrap_or(path);
        let same = |n: &str| super::dlist::same_word(n, first);
        self.manual && super::dlist::query_has_column(&self.query, first)
            || super::dlist::main_table(&self.cfg, &self.main_table).is_ok_and(|t| {
                t.fields
                    .iter()
                    .any(|f| f.en.is_some_and(same) || same(&f.ru))
                    || t.standard.iter().any(|(en, ru)| same(en) || same(ru))
            })
    }

    fn has_field(&self, manual: bool, path: &str) -> CallResult<bool> {
        let mut parent = String::new();
        let mut asked = String::new();
        for segment in path.split('.') {
            if !asked.is_empty() {
                asked.push('.');
            }
            asked.push_str(segment);
            let last = |full: &str| full.rsplit('.').next().unwrap_or("").to_lowercase();
            let xml = self.level_xml(manual, 2, &parent)?;
            let text = xml.strip_prefix(PROLOG).unwrap_or(&xml);
            let doc = xml_tree::parse(text)
                .map_err(|e| refused(&format!("доступные поля отбора: {e}")))?;
            let found = doc
                .root_element()
                .children()
                .filter(|n| n.is_element() && n.tag_name().name() == "item")
                .find_map(|it| {
                    let kid = |name: &str| {
                        it.children()
                            .find(|c| c.is_element() && c.tag_name().name() == name)
                            .and_then(|n| n.text())
                    };
                    let int = kid("dataPathInt")?;
                    [Some(int), kid("dataPathRus")]
                        .into_iter()
                        .flatten()
                        .any(|n| last(n) == segment.to_lowercase())
                        .then(|| int.to_string())
                });
            match found {
                Some(int) => parent = int,
                None => return Ok(false),
            }
        }
        Ok(true)
    }
}

impl dcs_objects::FieldsHost for ListFields {
    fn level(
        &self,
        ex: &mut Execution,
        field_use: u8,
        parent: &str,
    ) -> CallResult<Vec<dcs_objects::HostField>> {
        let xml = self.level_xml(self.manual, field_use, parent)?;
        let text = xml.strip_prefix(PROLOG).unwrap_or(&xml);
        let doc =
            xml_tree::parse(text).map_err(|e| refused(&format!("доступные поля отбора: {e}")))?;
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
    if vt
        .children()
        .any(|c| c.is_element() && c.tag_name().name() == "TypeSet")
    {
        return type_description_of_sets(ex, vt);
    }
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
                } else if local == "Type" && ns == NS_CORE {
                    ex.call_global("Тип", &mut [Arg::Val(Value::from("Тип"))])?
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

fn type_description_of_sets(ex: &mut Execution, vt: roxmltree::Node<'_, '_>) -> CallResult<Value> {
    const CORE: &str = NS_CORE;
    let mut xml = format!(
        "<TypeDescription xmlns=\"{CORE}\" xmlns:v8=\"{CORE}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"v8:TypeDescription\">"
    );
    for c in vt.children().filter(roxmltree::Node::is_element) {
        match c.tag_name().name() {
            tag @ ("Type" | "TypeSet") => {
                let name = c.text().unwrap_or("").trim();
                let (prefix, local) = name.split_once(':').unwrap_or(("", name));
                let ns = c.lookup_namespace_uri(Some(prefix)).unwrap_or("");
                let prefix = match ns {
                    NS_CFG => "cfg",
                    "http://www.w3.org/2001/XMLSchema" => "xs",
                    _ => return Err(refused(&format!("тип поля {name}"))),
                };
                xml.push_str(&format!("<{tag}>{prefix}:"));
                super::xml::escape(local, &mut xml);
                xml.push_str(&format!("</{tag}>"));
            }
            tag => {
                xml.push_str(&format!("<{tag}>"));
                for q in c.children().filter(roxmltree::Node::is_element) {
                    let q_tag = q.tag_name().name();
                    xml.push_str(&format!("<{q_tag}>"));
                    super::xml::escape(q.text().unwrap_or(""), &mut xml);
                    xml.push_str(&format!("</{q_tag}>"));
                }
                xml.push_str(&format!("</{tag}>"));
            }
        }
    }
    xml.push_str("</TypeDescription>");
    let reader = ex.construct_by_name("ЧтениеXML", &mut [])?;
    ex.call_method(
        &reader,
        "УстановитьСтроку",
        &mut [Arg::Val(Value::from(xml.as_str()))],
        false,
    )?;
    let serializer = ex.global_property("СериализаторXDTO")?;
    Ok(ex.call_method(&serializer, "ПрочитатьXML", &mut [Arg::Val(reader)], true)?)
}
