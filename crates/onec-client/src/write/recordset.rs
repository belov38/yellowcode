use roxmltree::Node;

use super::{
    Answer, Applied, Assign, Input, Outcome, RawForm, RawTable, RowEdit, TableEdit, Target,
    WriteMode, WriteRequest, WriteResult, raw_form_of, raw_table, read_answer, same_name,
    table_xml_from,
};
use crate::answer::NS_WS;
use crate::formdescr::{FormData, FormField, FormTable, NS_UO};
use crate::metadata::MdType;
use crate::object::{
    ObjectError, ObjectTable, cell, implied_type, main_of, parse_ref, uo_children,
};
use crate::record::{RecordAddress, manager_of, register_of};
use crate::session::{RandomSource, Session, SessionError};
use crate::value::Value;
use crate::xml;

const RECORD_SET: &str = "recordset";

const SET_PARAMS: &str = "<m:param xsi:type=\"v8:Structure\"/>";

#[derive(Debug, Clone, PartialEq)]
pub struct RecordSetAddress {
    pub register: String,
    pub form: String,
    pub filter: Vec<Assign>,
}

fn split_form(name: &str) -> Option<(&str, &str)> {
    [".Форма.", ".Form."].iter().find_map(|m| {
        let i = name.find(m)?;
        let (register, form) = (&name[..i], &name[i + m.len()..]);
        (register_of(register).is_some() && !form.is_empty() && !form.contains('.'))
            .then_some((register, form))
    })
}

impl RecordSetAddress {
    pub fn is_record_set(text: &str) -> bool {
        text.split_once('(')
            .is_some_and(|(name, _)| split_form(name.trim()).is_some())
    }

    pub fn parse(text: &str) -> Result<RecordSetAddress, String> {
        let bad = || {
            format!(
                "not a record set: {text:?} (<Вид>.<Имя>.Форма.<Форма>(<Поле>=<значение>; …), e.g. \
                 РегистрНакопления.Имя.Форма.ФормаНабора(Регистратор=Документ.Имя(<uuid>)))"
            )
        };
        let (name, rest) = text.split_once('(').ok_or_else(bad)?;
        let (register, _) = split_form(name.trim()).ok_or_else(bad)?;
        let filter = RecordAddress::parse(&format!("{register}({rest}"))
            .map_err(|e| {
                e.replace("a key", "a filter")
                    .replace("of the key", "of the filter")
            })?
            .key;
        Ok(RecordSetAddress {
            register: register.to_string(),
            form: name.trim().to_string(),
            filter,
        })
    }

    pub fn text(&self) -> String {
        RecordAddress {
            register: self.form.clone(),
            key: self.filter.clone(),
        }
        .text()
    }
}

fn filter_value(input: &Input) -> Result<Value, String> {
    let text = match input {
        Input::Value(v) => return Ok(v.clone()),
        Input::Text(t) => t.trim(),
        Input::Xml(_) => return Err("a filter takes a value, not XML".to_string()),
    };
    if let Ok(r) = parse_ref(text) {
        return Ok(Value::Ref(r));
    }
    let iso = |t: &str| {
        let b = t.as_bytes();
        (t.len() == 10 || t.len() == 19) && b[4] == b'-' && b[7] == b'-'
    };
    if iso(text)
        && let Ok(d) = super::date_text(text)
    {
        return Ok(Value::Date(d));
    }
    Ok(Value::String(text.to_string()))
}

fn filter_prms(filter: &[Assign]) -> Result<String, ObjectError> {
    let mut props = String::new();
    for a in filter {
        let v = filter_value(&a.input)
            .map_err(|e| ObjectError::Change(format!("the filter {}: {e}", a.name)))?;
        let x = super::value_xml(&v, true)?;
        let x = x
            .replacen("<uo:v", "<v8:Value", 1)
            .replace("</uo:v>", "</v8:Value>");
        props.push_str(&format!(
            "<v8:Property name=\"{}\">{x}</v8:Property>",
            xml::escape_attr(&a.name)
        ));
    }
    Ok(format!(
        "<prms><prm><name>Отбор</name><val xsi:type=\"v8:Structure\">{props}</val></prm></prms>"
    ))
}

#[derive(Debug, Clone, PartialEq)]
struct ShownFilter {
    used: bool,
    name: String,
    value: String,
}

fn set_parts<'a, 'i>(main: Node<'a, 'i>) -> Result<(Vec<ShownFilter>, Node<'a, 'i>), ObjectError> {
    let shape = |w: &str| ObjectError::Shape(format!("the record set of the form: {w}"));
    let is = |n: &Node, local: &str| {
        n.is_element() && n.tag_name().namespace() == Some(NS_UO) && n.tag_name().name() == local
    };
    let structure = main
        .children()
        .find(|n| is(n, "structure"))
        .ok_or_else(|| shape("no structure of the filter"))?;
    let records = main
        .children()
        .find(|n| is(n, "collection"))
        .ok_or_else(|| shape("no collection of the records"))?;
    let items = structure
        .descendants()
        .filter(|n| is(n, "collection"))
        .flat_map(|c| c.children().filter(|n| is(n, "item")).collect::<Vec<_>>());
    let mut filter = Vec::new();
    for item in items {
        let cells: Vec<Node> = uo_children(item).collect();
        let text = |i: usize| {
            cells
                .get(i)
                .and_then(|n| n.text())
                .unwrap_or("")
                .trim()
                .to_string()
        };
        filter.push(ShownFilter {
            used: text(0) == "true",
            name: text(1),
            value: text(3),
        });
    }
    Ok((filter, records))
}

fn filter_check(
    asked: &[Assign],
    shown: &[ShownFilter],
    data: &FormData,
) -> Result<(), ObjectError> {
    let same = |part: &str, item: &str| {
        same_name(part, item)
            || data.fields.iter().any(|f| {
                let names = [f.name.as_deref(), f.name_ru.as_deref()];
                names.iter().flatten().any(|n| same_name(n, part))
                    && names.iter().flatten().any(|n| same_name(n, item))
            })
    };
    for a in asked {
        let want = filter_value(&a.input).map_err(ObjectError::Change)?;
        let want = match &want {
            Value::Ref(r) => r.uuid().to_string(),
            v => v.lexical().unwrap_or_default(),
        };
        let item = shown
            .iter()
            .find(|s| s.used && same(&a.name, &s.name))
            .ok_or_else(|| {
                ObjectError::Change(format!(
                    "the form did not take the filter {}: no such field of the set, or its code set another filter",
                    a.name
                ))
            })?;
        if item.value != want {
            return Err(ObjectError::Change(format!(
                "the form took the filter {} = {:?}, not {want:?}",
                a.name, item.value
            )));
        }
    }
    if let Some(other) = shown
        .iter()
        .find(|s| s.used && !asked.iter().any(|a| same(&a.name, &s.name)))
    {
        return Err(ObjectError::Change(format!(
            "the form filters the set by {} too (its code): give that part of the filter as well",
            other.name
        )));
    }
    Ok(())
}

fn set_edit(w: &WriteRequest, data: &FormData) -> Result<TableEdit, ObjectError> {
    let change = |m: &str| ObjectError::Change(m.to_string());
    if !w.change.set.is_empty() {
        return Err(change(&format!(
            "a record set has records only: {}[N].Поле, {}[+N].Поле, --delete-row {}[N], --clear-table {}",
            data.object, data.object, data.object, data.object
        )));
    }
    let mut edit = match w.change.tables.as_slice() {
        [] => return Err(change("nothing to change")),
        [t] if same_name(&t.name, &data.object) => t.clone(),
        [t] => {
            return Err(change(&format!(
                "{}: the records of the set are {}[N]",
                t.name, data.object
            )));
        }
        _ => {
            return Err(change(&format!(
                "the records of the set are {}[N] only",
                data.object
            )));
        }
    };
    let active = data
        .fields
        .iter()
        .find(|f| f.name.as_deref() == Some("Active") && f.id.starts_with('-'));
    if let Some(active) = active {
        for r in &mut edit.rows {
            if let RowEdit::Add { cells } = r
                && !cells.iter().any(|c| super::named(active, &c.name))
            {
                cells.push(Assign {
                    name: "Active".to_string(),
                    input: Input::Value(Value::Bool(true)),
                });
            }
        }
    }
    Ok(edit)
}

fn read_records(
    raw: &RawForm,
    rows: &RawTable,
    table: &FormTable,
    types: &[MdType],
) -> Option<ObjectTable> {
    let ns: String = raw
        .namespaces
        .iter()
        .map(|(p, u)| format!(" xmlns:{p}=\"{}\"", xml::escape_attr(u)))
        .collect();
    let mut out = Vec::with_capacity(rows.rows.len());
    for r in &rows.rows {
        let mut cells = Vec::with_capacity(r.cells.len());
        for (c, f) in r.cells.iter().zip(&table.columns) {
            let text = format!("<r{ns}>{c}</r>");
            let doc = xml_tree::parse(&text).ok()?;
            let n = doc.root_element().first_element_child()?;
            cells.push(cell(n, f, implied_type(&f.ty, types).as_ref()).ok()?);
        }
        out.push(cells);
    }
    Some(ObjectTable {
        field: table.field.clone(),
        columns: table.columns.clone(),
        rows: out,
    })
}

fn written_count(body: &[u8]) -> Option<usize> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).ok()?;
    let pchs = doc.root_element().children().find(|c| {
        c.is_element() && c.tag_name().namespace() == Some(NS_WS) && c.tag_name().name() == "pchs"
    })?;
    let main = pchs
        .descendants()
        .find(|n| n.tag_name().namespace() == Some(NS_UO) && n.tag_name().name() == "v")?;
    main.children()
        .find(|n| n.is_element() && n.tag_name().name() == "collection")?
        .attribute("count")?
        .parse()
        .ok()
}

#[derive(Debug)]
struct SetPlan {
    body: String,
    changes: Vec<Applied>,
    title: Option<String>,
    form_id: String,
}

fn set_plan(
    answer: &[u8],
    data: &FormData,
    types: &[MdType],
    a: &RecordSetAddress,
    w: &WriteRequest,
) -> Result<SetPlan, ObjectError> {
    let (class, _) = manager_of(answer)?;
    if class != RECORD_SET {
        return Err(ObjectError::Change(format!(
            "{} is not a form of a record set (its main attribute is {class})",
            a.form
        )));
    }
    let edit = set_edit(w, data)?;
    let raw = raw_form_of(answer, None)?;
    let text = xml::value_text(answer);
    let doc = xml_tree::parse(&text).map_err(|e| ObjectError::Shape(e.to_string()))?;
    let root = doc.root_element();
    let ws = |n: &Node, local: &str| {
        n.is_element() && n.tag_name().namespace() == Some(NS_WS) && n.tag_name().name() == local
    };
    let properties: Vec<Node> = root.children().filter(|n| ws(n, "property")).collect();
    let props = root
        .children()
        .find(|n| ws(n, "props"))
        .ok_or_else(|| ObjectError::Shape("no props".to_string()))?;
    let read_only = root.children().filter(|n| ws(n, "elchs")).any(|e| {
        e.descendants().any(|n| {
            n.is_element()
                && n.tag_name().name() == "main"
                && n.attribute("readOnly") == Some("true")
        })
    });
    if read_only {
        return Err(ObjectError::Change(
            "the form is read only: closed by the rights of the user or by the code of the form"
                .to_string(),
        ));
    }
    let title = root
        .children()
        .find(|n| ws(n, "dd"))
        .and_then(|dd| {
            dd.descendants()
                .find(|n| n.is_element() && n.tag_name().name() == "attl")
        })
        .and_then(|n| n.text().map(str::to_string));
    let main = main_of(&properties, props)?;
    let (shown, records) = set_parts(main)?;
    filter_check(&a.filter, &shown, data)?;
    let rows = raw_table(&text, records)?;
    let table = FormTable {
        field: FormField {
            id: String::new(),
            name: Some(data.object.clone()),
            name_ru: None,
            ty: Default::default(),
            read_only: false,
            no_edit: false,
        },
        columns: data.fields.clone(),
        item: data.structure.clone(),
    };
    let state = (
        records.attribute("fullChanged") == Some("true"),
        records
            .attribute("firstAddedLine")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1),
    );
    let shown_records = read_records(&raw, &rows, &table, types);
    let (collection, ops, changes) = table_xml_from(
        &rows,
        state,
        &table,
        shown_records.as_ref(),
        Some(&edit),
        types,
    )?;
    let collection = collection
        .strip_prefix("<uo:v ")
        .and_then(|c| c.strip_suffix("</uo:v>"))
        .map(|c| format!("<uo:collection {c}</uo:collection>"))
        .ok_or_else(|| ObjectError::Shape("the records as a collection".to_string()))?;
    let body = raw.call_body(
        SET_PARAMS,
        ops,
        &format!("<uo:v><uo:structure fields=\"\"/>{collection}</uo:v>"),
    );
    Ok(SetPlan {
        body,
        changes,
        title,
        form_id: raw.form_id.clone(),
    })
}

impl<R: RandomSource> Session<R> {
    pub(crate) fn write_record_set(
        &mut self,
        a: &RecordSetAddress,
        w: &WriteRequest,
    ) -> Result<WriteResult, SessionError> {
        if w.mode != WriteMode::Default {
            return Err(ObjectError::Change(
                "a record set is not posted, started or executed".to_string(),
            )
            .into());
        }
        if w.delete {
            return Err(ObjectError::Change(
                "a record set is not deleted: write it without records (--clear-table)".to_string(),
            )
            .into());
        }
        if !matches!(w.target, Target::RecordSet(_)) {
            return Err(ObjectError::Change("not a record set".to_string()).into());
        }
        let conf = self.prologue(true)?.conf;
        let types = self.session_types("the types of the values of the records")?;
        let prms = filter_prms(&a.filter)?;
        let (fid, answer) = match self.open_record_form(&a.form, &prms) {
            Ok(f) => f,
            Err(SessionError::Step {
                status: 400,
                message,
                ..
            }) if message.starts_with("-34") => {
                return Err(ObjectError::Change(format!(
                    "{}: the form refused the filter ({message}): a set of a register subordinate to a recorder \
                     is given by Регистратор",
                    a.text()
                ))
                .into());
            }
            Err(e) => return Err(e),
        };
        let work = self.write_in_set_form(&conf, &answer, &types, a, w);
        match work {
            Ok(mut result) => {
                if let Err(e) = self.close_form(&fid) {
                    result
                        .warnings
                        .push(format!("the form was not closed: {e}"));
                }
                Ok(result)
            }
            Err(SessionError::Object(ObjectError::WriteSent(m))) => {
                let m = match self.close_form(&fid) {
                    Ok(()) => m,
                    Err(c) => format!("{m}; the form was not closed either: {c}"),
                };
                Err(ObjectError::WriteSent(m).into())
            }
            Err(e) => self.closing(&fid, Err(e)),
        }
    }

    fn write_in_set_form(
        &mut self,
        conf: &str,
        answer: &[u8],
        types: &[MdType],
        a: &RecordSetAddress,
        w: &WriteRequest,
    ) -> Result<WriteResult, SessionError> {
        let (data, _) = self.describe_form(conf, answer)?;
        let plan = set_plan(answer, &data, types, a, w)?;
        let body = plan.body;
        let mut result = WriteResult {
            form_id: plan.form_id,
            title: plan.title,
            document_mode: None,
            changes: plan.changes,
            outcome: Outcome::DryRun { body: body.clone() },
            not_applied: Vec::new(),
            messages: Vec::new(),
            warnings: Vec::new(),
        };
        if w.dry_run {
            return Ok(result);
        }
        let sent = |e: String| SessionError::from(ObjectError::WriteSent(e));
        let (status, decoded) = self.send_write(&body)?;
        let answer = read_answer(status, &decoded).map_err(|e| sent(e.to_string()))?;
        result.outcome = match answer {
            Answer::Exception { reason, text } => Outcome::Refused { reason, text },
            Answer::Done { ret: false, .. } => Outcome::Refused {
                reason: None,
                text: "the server did not write the record set (see the messages)".to_string(),
            },
            Answer::Done { ret: true, .. } => Outcome::RecordSetWritten {
                set: a.clone(),
                records: written_count(&decoded),
            },
        };
        match self.user_messages() {
            Ok(m) => result.messages = m,
            Err(e) => result
                .warnings
                .push(format!("the messages to the user were not read: {e}")),
        }
        Ok(result)
    }
}
