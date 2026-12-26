use super::call::{child, decode, positions, value_children};
use super::descr::{BOOLEAN, DATE, FieldType, NUMBER, STRING};
use super::query::QueryError;
use crate::data;
use bsl_vm::{Execution, HostError, Value};
use md_model::{Configuration, DateFractions};
use roxmltree::Node;

const DEPTH: usize = 8;

pub fn form_data_of_call_param(
    ex: &mut Execution,
    cfg: &Configuration,
    uo_v: &str,
) -> Result<Value, String> {
    let text = format!("<r xmlns:uo=\"{}\">{uo_v}</r>", super::xml::NS_UO);
    let doc = xml_tree::parse(&text).map_err(|e| e.to_string())?;
    let n = doc
        .root_element()
        .first_element_child()
        .ok_or("a parameter without its element")?;
    let part = |name: &str| child(n, name).ok_or_else(|| format!("no {name}"));
    let reader = Reader {
        cfg,
        descriptions: part("descriptions")?,
    };
    let name = part("type")?.text().unwrap_or("").trim();
    let data = part("data")?;
    reader.structure(ex, name, data, 0).map_err(|e| match e {
        QueryError::Request(t)
        | QueryError::Unobserved(t)
        | QueryError::Code(t)
        | QueryError::Rows(t)
        | QueryError::Raised(t) => t,
        QueryError::Cancelled => "Отказ".to_string(),
    })
}

struct Reader<'a, 'i> {
    cfg: &'a Configuration,
    descriptions: Node<'a, 'i>,
}

struct Described<'a> {
    name: &'a str,
    holds: Holds<'a>,
}

enum Holds<'a> {
    Value(FieldType),
    Object(&'a str),
}

fn unobserved(what: String) -> QueryError {
    QueryError::Unobserved(what)
}

impl<'a, 'i> Reader<'a, 'i> {
    fn described(&self, kind: &str, name: &str) -> Option<Node<'a, 'i>> {
        self.descriptions
            .children()
            .find(|n| n.tag_name().name() == kind && n.attribute("name") == Some(name))
    }

    fn fields(&self, of: &str) -> Result<Vec<Described<'a>>, QueryError> {
        let st = self
            .described("structure", of)
            .ok_or_else(|| unobserved(format!("structure {of}")))?;
        let mut out = Vec::new();
        for f in st.children().filter(|f| f.tag_name().name() == "field") {
            let name = f
                .attribute("nameRu")
                .or_else(|| f.attribute("name"))
                .ok_or_else(|| QueryError::Request(format!("a field of {of} without a name")))?;
            let ty = child(f, "type")
                .ok_or_else(|| QueryError::Request(format!("the field {name} without a type")))?;
            let holds = if ty.attribute("object") == Some("true") {
                Holds::Object(ty.attribute("name").unwrap_or(""))
            } else {
                Holds::Value(field_type(ty))
            };
            out.push(Described { name, holds });
        }
        Ok(out)
    }

    fn structure(
        &self,
        ex: &mut Execution,
        name: &str,
        n: Node,
        depth: usize,
    ) -> Result<Value, QueryError> {
        if depth > DEPTH {
            return Err(unobserved(format!("structure {name}: too deep")));
        }
        let fields = self.fields(name)?;
        let given = value_children(n);
        let at = positions(n, given.len());
        if at.len() != fields.len() || given.len() != fields.len() {
            return Err(unobserved(format!(
                "structure {name}: {} values of {} fields",
                given.len(),
                fields.len()
            )));
        }
        let mut values = Vec::with_capacity(fields.len());
        for (k, v) in at.into_iter().zip(given) {
            let f = fields
                .get(k)
                .ok_or_else(|| QueryError::Request(format!("no field {k} of {name}")))?;
            let value = match &f.holds {
                Holds::Value(ty) => decode(ex, self.cfg, ty, v)?,
                Holds::Object(of) if self.described("collection", of).is_some() => {
                    self.collection(ex, of, v)?
                }
                Holds::Object(of) if self.described("structure", of).is_some() => {
                    self.structure(ex, of, v, depth + 1)?
                }
                Holds::Object(of) => return Err(unobserved(format!("the data {of}"))),
            };
            values.push((f.name.to_string(), value));
        }
        let refusal = HostError::text(
            "Не реализовано в реплике (ДанныеФормыВЗначение данных формы, переданных серверному вызову)",
            "Not implemented in the replica (FormDataToValue of the data of a form given to a server call)",
        );
        Ok(Value::Object(data::given_struct(values, ex.error(refusal))))
    }

    fn collection(&self, ex: &mut Execution, name: &str, n: Node) -> Result<Value, QueryError> {
        let coll = self
            .described("collection", name)
            .ok_or_else(|| unobserved(format!("collection {name}")))?;
        let item = coll.attribute("itemType").unwrap_or("");
        let fields = self.fields(item)?;
        let own = |f: &&Described| !matches!(f.name, "НомерСтроки" | "ИсходныйНомерСтроки");
        let mut columns = Vec::new();
        let mut types = Vec::new();
        for f in fields.iter().filter(own) {
            let ty = match &f.holds {
                Holds::Value(ty) => description(ex, self.cfg, ty),
                Holds::Object(of) => {
                    return Err(unobserved(format!("the data {of} in a row of {name}")));
                }
            };
            let empty = match &ty {
                Some(t) => {
                    data::type_default(ex, t).map_err(|e| QueryError::Code(super::exc_text(&e)))?
                }
                None => Value::Undefined,
            };
            columns.push((f.name.to_string(), empty));
            types.extend(ty.map(|t| (f.name.to_string(), t)));
        }
        let made = data::new_coll_with(columns, false);
        if coll.attribute("lineNoFieldId").is_some() {
            made.mark_section();
        }
        made.set_column_types(types);
        for (k, row) in n
            .children()
            .filter(|c| c.tag_name().name() == "item")
            .enumerate()
        {
            let id = row
                .attribute("id")
                .and_then(|i| i.parse().ok())
                .ok_or_else(|| QueryError::Request(format!("a row of {name} without an id")))?;
            let given = value_children(row);
            if given.len() != fields.len() {
                return Err(unobserved(format!(
                    "a row of {name}: {} values of {} columns",
                    given.len(),
                    fields.len()
                )));
            }
            let to = made.add_with_id(k, id);
            for (f, v) in fields.iter().zip(given).filter(|(f, _)| own(f)) {
                if let Holds::Value(ty) = &f.holds {
                    to.put(f.name, decode(ex, self.cfg, ty, v)?);
                }
            }
        }
        if let Some(count) = n.attribute("count").and_then(|c| c.parse::<usize>().ok())
            && count != made.rows().len()
        {
            return Err(QueryError::Request(format!(
                "{name}: {} rows of {count}",
                made.rows().len()
            )));
        }
        Ok(Value::Object(made))
    }
}

fn field_type(n: Node) -> FieldType {
    let num = |a: &str| n.attribute(a).and_then(|v| v.parse::<u32>().ok());
    let yes = |a: &str| n.attribute(a) == Some("true");
    FieldType {
        ids: n
            .text()
            .unwrap_or("")
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        length: num("length"),
        fixed_length: yes("fixed"),
        number: Some((
            num("digits").unwrap_or(10),
            num("precision").unwrap_or(0),
            yes("unsigned"),
        )),
        date: match n.attribute("dateFraction") {
            Some("Date") => Some(DateFractions::Date),
            Some("Time") => Some(DateFractions::Time),
            _ => Some(DateFractions::DateTime),
        },
        ..FieldType::default()
    }
}

fn description(ex: &mut Execution, cfg: &Configuration, ty: &FieldType) -> Option<Value> {
    if ty.ids.is_empty() {
        return None;
    }
    let mut ids = Vec::with_capacity(ty.ids.len());
    for id in &ty.ids {
        let name = match id.as_str() {
            STRING => "Строка".to_string(),
            NUMBER => "Число".to_string(),
            BOOLEAN => "Булево".to_string(),
            DATE => "Дата".to_string(),
            id => super::call::ref_type_name(cfg, id)?,
        };
        ids.push(ex.runtime().types().by_name(&name)?);
    }
    let has = |id: &str| ty.ids.iter().any(|i| i == id);
    let number = ty
        .number
        .filter(|_| has(NUMBER))
        .map(
            |(digits, fraction, nonnegative)| bsl_stdlib::NumberQualifiers {
                digits,
                fraction,
                sign: if nonnegative {
                    bsl_stdlib::AllowedSign::Nonnegative
                } else {
                    bsl_stdlib::AllowedSign::Any
                },
            },
        );
    let string = has(STRING).then_some(bsl_stdlib::StringQualifiers {
        length: ty.length.unwrap_or(0),
        allowed: if ty.fixed_length {
            bsl_stdlib::AllowedLength::Fixed
        } else {
            bsl_stdlib::AllowedLength::Variable
        },
    });
    let date = has(DATE).then_some(bsl_stdlib::DateQualifiers {
        parts: match ty.date {
            Some(DateFractions::Date) => bsl_stdlib::DateParts::Date,
            Some(DateFractions::Time) => bsl_stdlib::DateParts::Time,
            _ => bsl_stdlib::DateParts::DateTime,
        },
    });
    let td = bsl_stdlib::TypeDescription::new(&ids, number, string, date, None, ex.runtime());
    Some(bsl_stdlib::new_type_description(td))
}
