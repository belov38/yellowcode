use appobj::Application;
use bsl_vm::{Arg, Execution, Place, Value};
use md_model::{Configuration, MdKind};
use roxmltree::Node;

use super::descr::{BOOLEAN, DATE, Descr, FieldKind, FieldType, NUMBER, STRING};
use super::query::{
    Opened, QueryError, SetAnswer, SetFilter, cell_of, coll_of, field_of, value_text,
    write_field_value, write_value,
};
use super::xml::{escape, leaf, open};
use crate::data::FormColl;
use crate::items::ItemsObject;
use form_model::{Item, ItemKind};

const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_MODULES: &str = "http://v8.1c.ru/8.2/managed-application/modules";

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn code(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}

fn raised(o: &Opened, e: &bsl_vm::Exception) -> QueryError {
    raised_in(&o.form_id, &o.source, e)
}

pub(crate) fn raised_in(form_id: &str, source: &[u8], e: &bsl_vm::Exception) -> QueryError {
    let bsl_vm::Exception::Catchable(i) = e else {
        return code(e.clone());
    };
    let module = i.module_name.to_string_lossy();
    if module.is_empty() || i.line == 0 {
        return code(e.clone());
    }
    let form_uuid = form_id.rsplit(':').next().unwrap_or("");
    let form_module = module.ends_with(".Форма") || module.ends_with(".Form");
    let id_of = |m: &str| {
        (form_module && m == module).then(|| super::session::form_module_id(form_uuid, source, "1"))
    };
    let text = i.description.to_string_lossy();
    let line = i.line.to_string();
    let mut out = String::from(super::xml::PROLOG);
    out.push_str("<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:d1p1=\"http://v8.1c.ru/8.2/bsl\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"d1p1:RuntimeException\" clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"36\" module=\"");
    escape(&module, &mut out);
    out.push_str(&format!(
        "\" line=\"{line}\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">"
    ));
    escape(&format!("{{{module}({line})}}: {text}"), &mut out);
    out.push_str("</descr>");
    if let Some(id) = id_of(&module) {
        leaf(&mut out, "d1p1:moduleId", &[], &id);
    }
    leaf(
        &mut out,
        "d1p1:source",
        &[],
        &i.source_line.to_string_lossy(),
    );
    leaf(&mut out, "d1p1:message", &[], &text);
    let frames: Vec<(String, u32, String)> = if i.stack.is_empty() {
        vec![(module.clone(), i.line, i.source_line.to_string_lossy())]
    } else {
        i.stack
            .iter()
            .map(|f| {
                (
                    f.module_name.to_string_lossy(),
                    f.line,
                    f.source_line.to_string_lossy(),
                )
            })
            .collect()
    };
    for (m, l, src) in frames {
        let l = l.to_string();
        open(
            &mut out,
            "d1p1:stackTraceElement",
            &[("module", &m), ("line", &l)],
            false,
        );
        if let Some(id) = id_of(&m) {
            leaf(&mut out, "d1p1:moduleId", &[], &id);
        }
        leaf(&mut out, "d1p1:source", &[], &src);
        out.push_str("</d1p1:stackTraceElement>");
    }
    out.push_str("<d1p1:code/><d1p1:additionalInfo/></exception>");
    QueryError::Raised(out)
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.tag_name().name() == name)
}

fn text_of(n: Node) -> String {
    n.text().unwrap_or("").to_string()
}

fn is_nil(n: Node) -> bool {
    n.attribute((NS_XSI, "nil")) == Some("true")
}

pub(crate) fn ref_type_name(cfg: &Configuration, clsid: &str) -> Option<String> {
    let o = cfg.objects.iter().find(|o| {
        o.generated_types
            .iter()
            .any(|g| g.category == "Ref" && g.type_id.to_string() == clsid)
    })?;
    let word = match o.kind {
        MdKind::Catalog => "СправочникСсылка",
        MdKind::Document => "ДокументСсылка",
        MdKind::Enum => "ПеречислениеСсылка",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристикСсылка",
        MdKind::ChartOfAccounts => "ПланСчетовСсылка",
        MdKind::ChartOfCalculationTypes => "ПланВидовРасчетаСсылка",
        MdKind::ExchangePlan => "ПланОбменаСсылка",
        MdKind::BusinessProcess => "БизнесПроцессСсылка",
        MdKind::Task => "ЗадачаСсылка",
        _ => return None,
    };
    Some(format!("{word}.{}", o.name))
}

pub(crate) fn xml_value(
    ex: &mut Execution,
    type_name: &str,
    text: &str,
) -> Result<Value, QueryError> {
    let t = ex
        .call_global("Тип", &mut [Arg::Val(Value::from(type_name))])
        .map_err(code)?;
    ex.call_global(
        "XMLЗначение",
        &mut [Arg::Val(t), Arg::Val(Value::from(text))],
    )
    .map_err(code)
}

fn decode(
    ex: &mut Execution,
    cfg: &Configuration,
    ty: &FieldType,
    n: Node,
) -> Result<Value, QueryError> {
    if is_nil(n) {
        return Ok(Value::Undefined);
    }
    if super::descr::is_planner(ty) {
        let leaves = std::rc::Rc::new(yellowcode_core::remote::planner::VmLeaves);
        return Ok(yellowcode_core::remote::planner::from_xml(leaves, n));
    }
    if ty.ids.len() != 1 || n.attribute((NS_XSI, "type")).is_some() {
        return Err(unobserved(
            "a value of a composite type in the changes of a call",
        ));
    }
    let t = text_of(n);
    Ok(match ty.ids[0].as_str() {
        STRING => Value::from(t.as_str()),
        BOOLEAN => Value::Bool(t == "true"),
        NUMBER => xml_value(ex, "Число", if t.is_empty() { "0" } else { &t })?,
        DATE => xml_value(
            ex,
            "Дата",
            if t.is_empty() {
                "0001-01-01T00:00:00"
            } else {
                &t
            },
        )?,
        clsid => {
            let name = ref_type_name(cfg, clsid).ok_or_else(|| {
                unobserved(format!(
                    "a value of the type {clsid} in the changes of a call"
                ))
            })?;
            xml_value(ex, &name, &t)?
        }
    })
}

fn positions(n: Node, count: usize) -> Vec<usize> {
    match n.attribute("fields") {
        Some(f) => f
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect(),
        None => (0..count).collect(),
    }
}

fn value_children<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children()
        .filter(|c| {
            c.is_element()
                && c.tag_name().name() == "v"
                && c.tag_name().namespace() == Some(super::xml::NS_UO)
        })
        .collect()
}

fn apply_structure(
    ex: &mut Execution,
    cfg: &Configuration,
    d: &Descr,
    path: &str,
    s: &Value,
    n: Node,
) -> Result<(), QueryError> {
    let st = d
        .structure(path)
        .ok_or_else(|| unobserved(format!("structure {path}")))?;
    let vals = value_children(n);
    for (k, p) in positions(n, vals.len()).into_iter().enumerate() {
        let (Some(f), Some(v)) = (st.fields.get(p), vals.get(k)) else {
            return Err(QueryError::Request(format!("pchs: no field {p} of {path}")));
        };
        let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
            continue;
        };
        match &f.ty {
            FieldKind::Object(sub) if d.collection(sub).is_some() && d.structure(sub).is_some() => {
                return Err(unobserved(format!(
                    "the record set {sub} changed on the client"
                )));
            }
            FieldKind::Object(sub) if d.collection(sub).is_some() => {
                let c = field_of(ex, s, name)?;
                apply_collection(ex, cfg, d, sub, &c, *v)?;
            }
            FieldKind::Object(sub) => {
                let c = field_of(ex, s, name)?;
                apply_structure(ex, cfg, d, sub, &c, *v)?;
            }
            FieldKind::Value(ty) => {
                if matches!(name, "ВерсияДанных" | "Ссылка") {
                    continue;
                }
                let val = decode(ex, cfg, ty, *v)?;
                ex.set_member(s, name, val).map_err(code)?;
            }
        }
    }
    Ok(())
}

fn apply_collection(
    ex: &mut Execution,
    cfg: &Configuration,
    d: &Descr,
    path: &str,
    c: &Value,
    n: Node,
) -> Result<(), QueryError> {
    if d.is_tree(path) {
        return Err(unobserved("a value tree changed on the client in a call"));
    }
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let fc = coll_of(c, path)?;
    let num = |op: Node, a: &str| -> Result<i64, QueryError> {
        op.attribute(a)
            .and_then(|v| v.parse().ok())
            .ok_or_else(|| QueryError::Request(format!("pchs: an operation without {a}")))
    };
    if let Some(ops) = child(n, "operations") {
        for op in ops.children().filter(|o| o.is_element()) {
            let ok = match op.tag_name().name() {
                "add" => {
                    fc.add_with_id(num(op, "index")? as usize, num(op, "id")?);
                    true
                }
                "remove" => fc.remove_at(num(op, "index")? as usize),
                "move" => fc.move_row(num(op, "index")? as usize, num(op, "delta")?),
                "swap" => fc.swap_rows(num(op, "index1")? as usize, num(op, "index2")? as usize),
                "clear" => {
                    fc.clear();
                    true
                }
                other => return Err(unobserved(format!("the operation {other} of a collection"))),
            };
            if !ok {
                return Err(QueryError::Request(format!(
                    "pchs: the operation {} out of the rows",
                    op.tag_name().name()
                )));
            }
        }
    }
    if let Some(items) = child(n, "items") {
        for it in items
            .children()
            .filter(|o| o.is_element() && o.tag_name().name() == "item")
        {
            let id: i64 = num(it, "id")?;
            let (_, row) = fc
                .find_id(id)
                .ok_or_else(|| QueryError::Request(format!("pchs: no row {id}")))?;
            let Some(s) = child(it, "structure") else {
                continue;
            };
            let vals = value_children(s);
            for (k, p) in positions(s, vals.len()).into_iter().enumerate() {
                let (Some(f), Some(v)) = (item.fields.get(p), vals.get(k)) else {
                    continue;
                };
                let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
                    continue;
                };
                if matches!(name, "НомерСтроки" | "ИсходныйНомерСтроки")
                {
                    continue;
                }
                let FieldKind::Value(ty) = &f.ty else {
                    return Err(unobserved("a nested value in a row changed on the client"));
                };
                let val = decode(ex, cfg, ty, *v)?;
                row.put(name, val);
            }
        }
    }
    Ok(())
}

#[derive(Default)]
struct Before {
    colls: Vec<(String, Vec<(i64, String)>)>,
    sets: Vec<(String, usize)>,
}

fn row_text(
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
) -> Result<Vec<(i64, String)>, QueryError> {
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let mut out = Vec::new();
    for (k, r) in c.rows().iter().enumerate() {
        let mut t = String::new();
        for f in &item.fields {
            let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
            let v = cell_of(r, name, k, path)?;
            match &f.ty {
                FieldKind::Value(ty) => write_field_value(&mut t, ex, ty, &v)?,
                FieldKind::Object(_) => write_value(&mut t, ex, &v)?,
            }
        }
        out.push((r.id(), t));
    }
    Ok(out)
}

fn set_filter(o: &Opened, name: &str) -> SetFilter {
    SetFilter::of(&o.form.form, o.main.as_deref(), name, o.writes.get())
}

struct Snapshot {
    fields: Vec<String>,
    rows: Before,
}

fn snapshot(ex: &mut Execution, o: &Opened) -> Result<Snapshot, QueryError> {
    let d = &o.descr;
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let mut rows = Before::default();
    let mut fields = Vec::new();
    let mut counters = (0, 0);
    for f in &root.fields {
        let name = f.name.clone().unwrap_or_default();
        let v = o
            .form
            .form
            .attribute(&name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        let mut t = String::new();
        let set = (set_filter(o, &name), false);
        write_field(
            &mut t,
            ex,
            d,
            &f.ty,
            &v,
            None,
            &mut rows,
            &mut counters,
            set,
        )?;
        fields.push(t);
    }
    Ok(Snapshot { fields, rows })
}

fn write_data(
    out: &mut String,
    ex: &mut Execution,
    o: &Opened,
    before: &Snapshot,
    after: &Snapshot,
    counters: &mut (u64, u64),
    write: bool,
) -> Result<(), QueryError> {
    let d = &o.descr;
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let mut shown = Vec::new();
    for (k, f) in root.fields.iter().enumerate() {
        let object = matches!(f.ty, FieldKind::Object(_));
        if !object || before.fields.get(k) != after.fields.get(k) {
            shown.push(k);
        }
    }
    if shown.len() == root.fields.len() {
        out.push_str("<uo:structure>");
    } else {
        let list: Vec<String> = shown.iter().map(|k| k.to_string()).collect();
        out.push_str(&format!("<uo:structure fields=\"{}\">", list.join(" ")));
    }
    let mut record = Before::default();
    for k in shown {
        let f = &root.fields[k];
        let name = f.name.clone().unwrap_or_default();
        let v = o
            .form
            .form
            .attribute(&name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        write_field(
            out,
            ex,
            d,
            &f.ty,
            &v,
            Some(&before.rows),
            &mut record,
            counters,
            (set_filter(o, &name), write),
        )?;
    }
    out.push_str("</uo:structure>");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn write_field(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    ty: &FieldKind,
    v: &Value,
    before: Option<&Before>,
    record: &mut Before,
    counters: &mut (u64, u64),
    set: (SetFilter, bool),
) -> Result<(), QueryError> {
    match ty {
        FieldKind::Object(path) if d.collection(path).is_some() && d.structure(path).is_some() => {
            let (filter, write) = set;
            let count = super::query::record_rows(ex, v)?.len();
            let Some(b) = before else {
                record.sets.push((path.clone(), count));
                return super::query::write_record_set(
                    out,
                    ex,
                    d,
                    path,
                    v,
                    filter,
                    SetAnswer::Snapshot,
                );
            };
            if !write {
                return Err(unobserved(format!(
                    "the record set {path} in the answer of a call"
                )));
            }
            let was = b.sets.iter().find(|(p, _)| p == path).map(|(_, n)| *n);
            if was != Some(count) {
                return Err(unobserved(format!(
                    "the record set {path} whose records a write added or removed"
                )));
            }
            super::query::write_record_set(out, ex, d, path, v, filter, SetAnswer::Write)
        }
        FieldKind::Object(path) if d.collection(path).is_some() => {
            let c = coll_of(v, path)?;
            if c.is_tree() {
                let mut t = String::new();
                super::query::write_collection(&mut t, ex, d, path, v)?;
                record.colls.push((path.clone(), vec![(-1, t.clone())]));
                if let Some(b) = before {
                    let old = b
                        .colls
                        .iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, r)| r.clone());
                    if old.as_deref() != Some(&[(-1, t.clone())][..]) {
                        return Err(unobserved("a value tree changed by a call"));
                    }
                }
                out.push_str(&t);
                return Ok(());
            }
            let now = row_text(ex, d, path, c)?;
            record.colls.push((path.clone(), now.clone()));
            match before {
                None => {
                    for (id, t) in &now {
                        out.push_str(&format!("<r id=\"{id}\">{t}</r>"));
                    }
                }
                Some(b) => {
                    let old = b
                        .colls
                        .iter()
                        .find(|(p, _)| p == path)
                        .map(|(_, r)| r.clone())
                        .unwrap_or_default();
                    write_diff(out, ex, d, path, c, &old, &now, counters)?;
                }
            }
            Ok(())
        }
        FieldKind::Object(path) => {
            let st = d
                .structure(path)
                .ok_or_else(|| unobserved(format!("structure {path}")))?;
            out.push_str("<uo:v>");
            for f in &st.fields {
                let Some(name) = f.name_ru.as_deref().or(f.name.as_deref()) else {
                    out.push_str("<uo:v>00000000-0000-0000-0000-000000000000</uo:v>");
                    continue;
                };
                let fv = if name == "ВерсияДанных" {
                    match field_of(ex, v, name) {
                        Ok(x) => x,
                        Err(_) => match crate::data::from_form(ex, v) {
                            Ok(Some(obj)) => ex
                                .get_member(&obj, name)
                                .unwrap_or_else(|_| Value::from("")),
                            _ => Value::from(""),
                        },
                    }
                } else {
                    field_of(ex, v, name)?
                };
                write_field(out, ex, d, &f.ty, &fv, before, record, counters, set)?;
            }
            out.push_str("</uo:v>");
            Ok(())
        }
        FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST] => {
            out.push_str(
                "<uo:v><DynamicList xmlns=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\" \
ChangeState=\"0\"><SettingsComposer/><ChangesVersion>34</ChangesVersion></DynamicList></uo:v>",
            );
            Ok(())
        }
        FieldKind::Value(t)
            if t.ids == [super::descr::VALUE_LIST] || t.ids == [super::descr::STANDARD_PERIOD] =>
        {
            super::query::write_xdto(out, ex, v)
        }
        FieldKind::Value(t)
            if super::descr::settings_composer_type_id().is_some_and(|c| t.ids == [c]) =>
        {
            super::query::write_composer(
                out,
                ex,
                v,
                yellowcode_core::remote::planner::REQUEST_PREFIXES,
            )
        }
        FieldKind::Value(t) if super::descr::is_planner(t) => super::query::write_planner(
            out,
            ex,
            v,
            yellowcode_core::remote::planner::REQUEST_PREFIXES,
        ),
        FieldKind::Value(t) => write_field_value(out, ex, t, v),
    }
}

#[allow(clippy::too_many_arguments)]
fn write_diff(
    out: &mut String,
    ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
    old: &[(i64, String)],
    now: &[(i64, String)],
    counters: &mut (u64, u64),
) -> Result<(), QueryError> {
    let mut ops: Vec<String> = Vec::new();
    let mut cur: Vec<i64> = old.iter().map(|(id, _)| *id).collect();
    let ids_now: Vec<i64> = now.iter().map(|(id, _)| *id).collect();
    for i in (0..cur.len()).rev() {
        if !ids_now.contains(&cur[i]) {
            ops.push(format!("<uo:remove index=\"{i}\"/>"));
            cur.remove(i);
        }
    }
    for (i, id) in ids_now.iter().enumerate() {
        if !cur.contains(id) {
            let at = i.min(cur.len());
            ops.push(format!("<uo:add index=\"{at}\" id=\"{id}\"/>"));
            cur.insert(at, *id);
        }
    }
    let mut changed = true;
    while changed {
        changed = false;
        for i in 0..cur.len().saturating_sub(1) {
            let a = ids_now.iter().position(|x| *x == cur[i]).unwrap_or(0);
            let b = ids_now.iter().position(|x| *x == cur[i + 1]).unwrap_or(0);
            if a > b {
                ops.push(format!("<uo:swap index1=\"{i}\" index2=\"{}\"/>", i + 1));
                cur.swap(i, i + 1);
                changed = true;
            }
        }
    }
    let mut items = String::new();
    for (k, (id, t)) in now.iter().enumerate() {
        let was = old.iter().find(|(o, _)| o == id).map(|(_, t)| t);
        if was != Some(t) {
            items.push_str(&format!(
                "<uo:item index=\"{k}\" id=\"{id}\"><uo:structure>{t}</uo:structure></uo:item>"
            ));
        }
    }
    let first = if now.is_empty() { -1 } else { 0 };
    out.push_str(&format!(
        "<uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"{first}\">",
        now.len(),
        c.last_id()
    ));
    if !ops.is_empty() {
        out.push_str("<uo:operations>");
        for o in &ops {
            out.push_str(o);
        }
        out.push_str("</uo:operations>");
    }
    if items.is_empty() {
        out.push_str("<uo:items/>");
    } else {
        out.push_str("<uo:items>");
        out.push_str(&items);
        out.push_str("</uo:items>");
    }
    totals(out, ex, d, path, c)?;
    out.push_str("</uo:v>");
    counters.1 += ops.len() as u64;
    if !ops.is_empty() {
        counters.0 = 1;
    }
    Ok(())
}

fn totals(
    out: &mut String,
    _ex: &mut Execution,
    d: &Descr,
    path: &str,
    c: &FormColl,
) -> Result<(), QueryError> {
    let coll = d
        .collection(path)
        .ok_or_else(|| unobserved(format!("collection {path}")))?;
    let item = d
        .structure(&coll.item)
        .ok_or_else(|| unobserved(format!("structure {}", coll.item)))?;
    let rows = c.rows();
    for f in &item.fields {
        let FieldKind::Value(t) = &f.ty else { continue };
        if t.ids.len() != 1 || t.number.is_none() {
            continue;
        }
        let name = f.name_ru.as_deref().or(f.name.as_deref()).unwrap_or("");
        let service = name == "НомерСтроки" || name == "ИсходныйНомерСтроки";
        let mut total = bsl_prim::Number::from_i64(0);
        if !service {
            for (k, r) in rows.iter().enumerate() {
                if let Value::Number(n) = cell_of(r, name, k, path)? {
                    total = total.add(&n);
                }
            }
        }
        out.push_str(&format!("<uo:column id=\"{}\" total=\"{}\"/>", f.id, total));
    }
    Ok(())
}

fn param_value(ex: &mut Execution, n: Node) -> Result<Value, QueryError> {
    if is_nil(n) {
        return Ok(Value::Undefined);
    }
    let t = text_of(n);
    Ok(match n.attribute((NS_XSI, "type")).unwrap_or("") {
        "v8:Array" => array_param(ex, n, 1)?,
        "v8:Structure" => structure_param(ex, n, 1)?,
        "xs:string" => Value::from(t.as_str()),
        "xs:boolean" => Value::Bool(t == "true"),
        "xs:decimal" => xml_value(ex, "Число", &t)?,
        "xs:dateTime" => xml_value(ex, "Дата", &t)?,
        other => match config_type(ex, other)? {
            Some(ty) => ex
                .call_global(
                    "XMLЗначение",
                    &mut [Arg::Val(ty), Arg::Val(Value::from(t.as_str()))],
                )
                .map_err(code)?,
            None => {
                return Err(unobserved(format!(
                    "a parameter of the type {other} of a call"
                )));
            }
        },
    })
}

fn param_arg(ex: &mut Execution, n: Node) -> Result<Arg, QueryError> {
    Ok(Arg::Place(Place::temp(param_value(ex, n)?)))
}

fn array_param(ex: &mut Execution, n: Node, depth: usize) -> Result<Value, QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a parameter array nested this deep"));
    }
    let mut items = Vec::new();
    for c in n.children().filter(|c| c.is_element()) {
        if c.tag_name().name() != "Value" {
            return Err(QueryError::Request(format!(
                "an element {} in an array parameter",
                c.tag_name().name()
            )));
        }
        items.push(collection_value(ex, c, depth)?);
    }
    Ok(bsl_stdlib::new_array(items))
}

fn collection_value(ex: &mut Execution, c: Node, depth: usize) -> Result<Value, QueryError> {
    if is_nil(c) {
        return Ok(Value::Undefined);
    }
    Ok(match c.attribute((NS_XSI, "type")) {
        None => Value::from(text_of(c).as_str()),
        Some("v8:Null") => Value::Null,
        Some("v8:UUID") => xml_value(ex, "УникальныйИдентификатор", &text_of(c))?,
        Some("v8:Array") => array_param(ex, c, depth + 1)?,
        Some("v8:Structure") => structure_param(ex, c, depth + 1)?,
        Some(t @ ("v8:FixedArray" | "v8:FixedStructure" | "v8:Map" | "v8:FixedMap")) => {
            return Err(unobserved(format!("a parameter of the type {t} of a call")));
        }
        Some(_) => param_value(ex, c)?,
    })
}

fn structure_param(ex: &mut Execution, n: Node, depth: usize) -> Result<Value, QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a parameter structure nested this deep"));
    }
    let mut fields: Vec<(String, Value)> = Vec::new();
    for p in n.children().filter(|c| c.is_element()) {
        if p.tag_name().name() != "Property" {
            return Err(QueryError::Request(format!(
                "an element {} in a structure parameter",
                p.tag_name().name()
            )));
        }
        let Some(name) = p.attribute("name").filter(|k| is_name(k)) else {
            return Ok(bsl_stdlib::new_structure(Vec::new()));
        };
        let v = match p
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "Value")
        {
            Some(c) => collection_value(ex, c, depth)?,
            None => Value::Undefined,
        };
        fields.push((name.to_string(), v));
    }
    Ok(bsl_stdlib::new_structure(
        fields
            .iter()
            .map(|(k, v)| (k.as_str(), v.clone()))
            .collect(),
    ))
}

fn is_name(k: &str) -> bool {
    let mut c = k.chars();
    c.next().is_some_and(|f| f.is_alphabetic() || f == '_')
        && c.all(|x| x.is_alphanumeric() || x == '_')
}

fn config_type(ex: &mut Execution, xsi: &str) -> Result<Option<Value>, QueryError> {
    let Some(name) = xsi.strip_prefix("cfg:") else {
        return Ok(None);
    };
    let t = ex
        .call_global(
            "ИзXMLТипа",
            &mut [Arg::Val(Value::from(name)), Arg::Val(Value::from(""))],
        )
        .map_err(code)?;
    Ok((!matches!(t, Value::Undefined)).then_some(t))
}

fn config_xml_type(ex: &mut Execution, v: &Value) -> Result<Option<String>, QueryError> {
    let t = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .map_err(code)?;
    if matches!(t, Value::Undefined) {
        return Ok(None);
    }
    let uri = ex.get_member(&t, "URIПространстваИмен").map_err(code)?;
    let name = ex.get_member(&t, "ИмяТипа").map_err(code)?;
    match (uri, name) {
        (Value::String(u), Value::String(n)) if u.is_empty() => {
            Ok(Some(format!("cfg:{}", n.to_string_lossy())))
        }
        _ => Ok(None),
    }
}

fn write_ret(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> Result<(), QueryError> {
    if matches!(v, Value::Undefined) {
        return Ok(());
    }
    write_typed(out, ex, cfg, "m:ret", v, 2)
}

const RET_DEPTH: usize = 64;

fn write_typed(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    tag: &str,
    v: &Value,
    depth: usize,
) -> Result<(), QueryError> {
    if depth > RET_DEPTH {
        return Err(unobserved("a return value nested this deep"));
    }
    match v {
        Value::Undefined => {
            open(out, tag, &[("xsi:nil", "true")], true);
            return Ok(());
        }
        Value::Null => {
            open(out, tag, &[("xsi:type", "v8:Null")], true);
            return Ok(());
        }
        _ => {}
    }
    if let Some(items) = bsl_stdlib::array_items(v) {
        let ty = if bsl_stdlib::is_fixed_array(v) {
            "v8:FixedArray"
        } else {
            "v8:Array"
        };
        open(out, tag, &[("xsi:type", ty)], items.is_empty());
        if !items.is_empty() {
            for x in &items {
                write_typed(out, ex, cfg, "v8:Value", x, depth + 1)?;
            }
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        let ty = if bsl_stdlib::is_fixed_structure(v) {
            "v8:FixedStructure"
        } else {
            "v8:Structure"
        };
        open(out, tag, &[("xsi:type", ty)], fields.is_empty());
        if !fields.is_empty() {
            for (k, x) in &fields {
                open(out, "v8:Property", &[("name", k)], false);
                write_typed(out, ex, cfg, "v8:Value", x, depth + 2)?;
                out.push_str("</v8:Property>");
            }
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    if super::query::is_of(v, "Картинка") {
        let name = library_picture(ex, cfg, v)?;
        let p = format!("d{depth}p1");
        open(
            out,
            tag,
            &[
                (&format!("xmlns:{p}"), "http://v8.1c.ru/8.1/data/ui"),
                ("xsi:type", &format!("{p}:Picture")),
                ("t", "false"),
                ("ref", &format!("{p}:{name}")),
            ],
            true,
        );
        return Ok(());
    }
    if let Some(bytes) = bsl_stdlib::values::binary_data_bytes(v) {
        let text = super::dlist::base64_lines(bytes);
        open(
            out,
            tag,
            &[("xsi:type", "xs:base64Binary")],
            text.is_empty(),
        );
        if !text.is_empty() {
            escape(&text, out);
            out.push_str(&format!("</{tag}>"));
        }
        return Ok(());
    }
    let ty = match v {
        Value::String(_) => "xs:string".to_string(),
        Value::Number(_) => "xs:decimal".to_string(),
        Value::Bool(_) => "xs:boolean".to_string(),
        Value::Date(_) => "xs:dateTime".to_string(),
        _ if bsl_stdlib::values::uuid_bytes(v).is_some() => "v8:UUID".to_string(),
        _ => config_xml_type(ex, v)?
            .ok_or_else(|| unobserved("a return value of a call of this type"))?,
    };
    let t = value_text(ex, v)?.unwrap_or_default();
    open(out, tag, &[("xsi:type", &ty)], t.is_empty());
    if !t.is_empty() {
        escape(&t, out);
        out.push_str(&format!("</{tag}>"));
    }
    Ok(())
}

fn library_picture(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> Result<String, QueryError> {
    let refuse = |what: &str| unobserved(format!("a return value (Картинка): {what}"));
    let text = match ex
        .call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
        .map_err(|e| refuse(&crate::proto::exc_text(&e)))?
    {
        Value::String(s) => s.to_string_lossy(),
        _ => return Err(refuse("no internal text")),
    };
    let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let guid = flat
        .split_once("{4,1,{0,")
        .and_then(|(_, r)| r.split_once('}'))
        .map(|(g, _)| g.trim().to_lowercase())
        .ok_or_else(|| refuse("not a picture of the library"))?;
    cfg.of_kind(MdKind::CommonPicture)
        .find(|o| o.id.to_string() == guid)
        .map(|o| o.name.clone())
        .ok_or_else(|| refuse(&format!("no common picture {guid}")))
}

fn write_params(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    prm: Node,
    args: &[Arg],
) -> Result<(), QueryError> {
    for (k, p) in prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .enumerate()
    {
        let ty = p.attribute((NS_XSI, "type")).unwrap_or("");
        if ty == "v8:Array" || ty == "v8:Structure" {
            let v = match args.get(k) {
                Some(Arg::Place(pl)) => pl.temp_value().unwrap_or(Value::Undefined),
                Some(Arg::Val(v)) => v.clone(),
                _ => Value::Undefined,
            };
            write_typed(out, ex, cfg, "m:param", &v, 2)?;
            continue;
        }
        if let Some(Arg::Place(pl)) = args.get(k)
            && let Some(after) = pl.temp_value()
            && param_value(ex, p)
                .ok()
                .is_some_and(|given| !bsl_vm::ops::equal(&given, &after))
        {
            write_typed(out, ex, cfg, "m:param", &after, 2)?;
            continue;
        }
        let mut a: Vec<(&str, &str)> = Vec::new();
        if !ty.is_empty() {
            a.push(("xsi:type", ty));
        }
        if is_nil(p) {
            a.push(("xsi:nil", "true"));
        }
        leaf(out, "m:param", &a, p.text().unwrap_or(""));
    }
    Ok(())
}

const REQUEST_NS: &str = "xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

fn parse(body: &[u8]) -> Result<String, QueryError> {
    Ok(std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}')
        .to_string())
}

pub(crate) fn call_fid(body: &[u8]) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    Ok(child(r, "fid")
        .map(text_of)
        .or_else(|| r.attribute("fid").map(str::to_string))
        .unwrap_or_default()
        .to_lowercase())
}

const ITEM_PROPS: &[(&str, &str)] = &[
    ("Видимость", "visible"),
    ("Доступность", "enabled"),
    ("ТолькоПросмотр", "readOnly"),
    ("Пометка", "check"),
    ("Заголовок", ""),
];

fn item_tag(kind: &ItemKind) -> Option<(&'static str, Option<&'static str>)> {
    use ItemKind as K;
    Some(match kind {
        K::UsualGroup
        | K::Pages
        | K::Page
        | K::ColumnGroup
        | K::ButtonGroup
        | K::CommandBar
        | K::Popup => ("lf:group", None),
        K::InputField => ("lf:field", Some("lf:inputData")),
        K::LabelField => ("lf:field", Some("lf:textData")),
        K::CheckBoxField => ("lf:field", Some("lf:checkData")),
        K::PictureField => ("lf:field", Some("lf:imageData")),
        K::Table => ("lf:table", None),
        K::LabelDecoration => ("lf:decoration", None),
        K::Button => ("lf:button", None),
        _ => return None,
    })
}

fn observed_attr(tag: &str, attr: &str) -> bool {
    match tag {
        "lf:field" => matches!(attr, "visible" | "enabled" | "readOnly"),
        "lf:button" => matches!(attr, "visible" | "enabled" | "check"),
        "lf:group" => matches!(attr, "visible" | "enabled"),
        "lf:table" => attr == "visible",
        _ => false,
    }
}

fn flat_items(items: &[Item], out: &mut Vec<(i32, String, ItemKind)>) {
    for i in items {
        if i.id > 0 {
            out.push((i.id, i.name.clone(), i.kind.clone()));
        }
        flat_items(&i.children, out);
        flat_items(&i.parts, out);
    }
}

fn items_of(o: &Opened) -> Option<&ItemsObject> {
    o.form
        .form
        .items()
        .as_object()?
        .as_any()
        .downcast_ref::<ItemsObject>()
}

fn item_state(o: &Opened, flat: &[(i32, String, ItemKind)]) -> Vec<(i32, &'static str, Value)> {
    let mut out = Vec::new();
    let Some(all) = items_of(o) else { return out };
    for (id, name, _) in flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        for (p, _) in ITEM_PROPS {
            if let Some(v) = it.property(p) {
                out.push((*id, *p, v));
            }
        }
    }
    out
}

fn choice_list_parts(
    ex: &mut Execution,
    cfg: &Configuration,
    all: &ItemsObject,
    flat: &[(i32, String, ItemKind)],
) -> Result<Vec<(i32, String)>, QueryError> {
    let mut out = Vec::new();
    for (id, name, kind) in flat {
        let Some(value) = all.by_name(name).and_then(|it| it.property("СписокВыбора"))
        else {
            continue;
        };
        let Some(list) = bsl_stdlib::value_list_items(&value) else {
            continue;
        };
        if list.is_empty() {
            continue;
        }
        if item_tag(kind) != Some(("lf:field", Some("lf:inputData"))) {
            return Err(unobserved(format!(
                "the choice list of the item {name} of the kind {kind:?} filled on the server"
            )));
        }
        let types = ex
            .get_member(&value, "ТипЗначения")
            .and_then(|t| ex.call_method(&t, "Типы", &mut [], true))
            .and_then(|a| ex.call_method(&a, "Количество", &mut [], true))
            .map_err(code)?;
        if !matches!(&types, Value::Number(n) if *n == bsl_prim::Number::from_i64(0)) {
            return Err(unobserved(format!(
                "the choice list of {name} with a value type filled on the server"
            )));
        }
        for k in 0..list.len() {
            let index = Value::Number(bsl_prim::Number::from_i64(k as i64));
            let picture = ex
                .call_method(&value, "Получить", &mut [Arg::Val(index)], true)
                .and_then(|item| ex.get_member(&item, "Картинка"))
                .map_err(code)?;
            if !matches!(picture, Value::Undefined) {
                return Err(unobserved(format!(
                    "a value with a picture in the choice list of {name} filled on the server"
                )));
            }
        }
        if list.iter().any(|(_, _, check)| *check) {
            return Err(unobserved(format!(
                "a checked value of the choice list of {name} filled on the server"
            )));
        }
        let mut part = format!(
            "<lf:elemcs type=\"3\" id=\"{id}\"><lf:field><lf:inputData><lf:valList><v8:valueType/>\
<v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
            list.len() - 1
        );
        for (k, (value, shown, _)) in list.iter().enumerate() {
            part.push_str("<v8:item>");
            write_typed(&mut part, ex, cfg, "v8:value", value, 6)?;
            if !shown.is_empty() {
                leaf(&mut part, "v8:presentation", &[], shown);
            }
            part.push_str(&format!(
                "<v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
            ));
        }
        part.push_str("</lf:valList></lf:inputData></lf:field></lf:elemcs>");
        out.push((*id, part));
    }
    Ok(out)
}

fn changed_choice_lists(
    flat: &[(i32, String, ItemKind)],
    before: &[(i32, String)],
    after: &[(i32, String)],
) -> Result<String, QueryError> {
    if let Some((id, _)) = before
        .iter()
        .find(|(id, _)| !after.iter().any(|(a, _)| a == id))
    {
        let name = flat
            .iter()
            .find(|(i, _, _)| i == id)
            .map_or("", |(_, n, _)| n.as_str());
        return Err(unobserved(format!(
            "the choice list of {name} emptied by a call"
        )));
    }
    Ok(after
        .iter()
        .filter(|p| !before.contains(p))
        .map(|(_, part)| part.as_str())
        .collect())
}

pub(crate) fn opening_choice_lists(
    ex: &mut Execution,
    cfg: &Configuration,
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<String, QueryError> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(String::new());
    };
    Ok(choice_list_parts(ex, cfg, all, &flat)?
        .into_iter()
        .map(|(_, part)| part)
        .collect())
}

const SELECTED_ROWS: &str = "ВыделенныеСтроки";

fn apply_selected(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    r: Node,
) -> Result<Vec<(String, Vec<String>)>, QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(Vec::new());
    };
    let given: Vec<(i32, Node)> = child(r, "dd")
        .into_iter()
        .flat_map(|dd| dd.children())
        .filter(|c| c.is_element() && c.tag_name().name() == "t")
        .filter_map(|t| Some((t.attribute("id")?.parse().ok()?, t)))
        .collect();
    let mut out = Vec::new();
    for (id, name, kind) in flat {
        if !matches!(kind, ItemKind::Table) {
            continue;
        }
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let mut rows = Vec::new();
        let mut unread = None;
        if let Some(srs) = given
            .iter()
            .find(|(i, _)| i == id)
            .and_then(|(_, t)| child(*t, "srs"))
        {
            for v in srs.children().filter(|c| c.is_element()) {
                let ty = v
                    .attributes()
                    .find(|a| a.name() == "type")
                    .map(|a| a.value())
                    .unwrap_or("");
                match (ty == "xs:decimal")
                    .then(|| bsl_prim::Number::parse(text_of(v).trim()))
                    .flatten()
                {
                    Some(n) => rows.push(Value::Number(n)),
                    None => unread = Some(format!("a selected row of the type {ty}")),
                }
            }
        }
        if let Some(what) = unread {
            let mark = format!("{}{what}", crate::items::UNREAD_ROWS);
            it.put(SELECTED_ROWS, Value::from(mark.as_str()));
            continue;
        }
        let shown = rows.iter().map(number_text).collect();
        it.put(SELECTED_ROWS, bsl_stdlib::collections::new_array(rows));
        out.push((name.clone(), shown));
    }
    Ok(out)
}

fn check_selected(o: &Opened, selected: &[(String, Vec<String>)]) -> Result<(), QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(());
    };
    for (name, given) in selected {
        let now = all
            .by_name(name)
            .and_then(|it| it.property(SELECTED_ROWS))
            .and_then(|v| bsl_stdlib::collections::array_items(&v))
            .unwrap_or_default();
        let now: Vec<String> = now.iter().map(number_text).collect();
        if &now != given {
            return Err(unobserved(format!(
                "{SELECTED_ROWS} of the table {name} changed by the server code"
            )));
        }
    }
    Ok(())
}

fn number_text(v: &Value) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        _ => "<not a number>".to_string(),
    }
}

fn apply_elchs(
    o: &Opened,
    flat: &[(i32, String, ItemKind)],
    elchs: Node,
) -> Result<(), QueryError> {
    let Some(all) = items_of(o) else {
        return Ok(());
    };
    for e in elchs
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "elemcs")
    {
        if e.attribute("type") != Some("3") {
            return Err(unobserved("an item added or removed on the client"));
        }
        let id: i32 = e.attribute("id").and_then(|v| v.parse().ok()).unwrap_or(-1);
        let Some((_, name, _)) = flat.iter().find(|(i, _, _)| *i == id) else {
            return Err(QueryError::Request(format!("elchs: no item {id}")));
        };
        let Some(it) = all.by_name(name) else {
            continue;
        };
        let Some(body) = e.children().find(|c| c.is_element()) else {
            continue;
        };
        for (p, a) in ITEM_PROPS {
            if a.is_empty() {
                continue;
            }
            if let Some(v) = body.attribute(*a) {
                it.put(p, Value::Bool(v == "true"));
            }
        }
        for c in body.children().filter(|c| c.is_element()) {
            match c.tag_name().name() {
                "title" => {
                    let t = child(c, "str").map(text_of).unwrap_or_else(|| text_of(c));
                    it.put("Заголовок", Value::from(t.as_str()));
                }
                "inputData" | "textData" | "addProps" => {}
                other => {
                    return Err(unobserved(format!(
                        "the change {other} of an item on the client"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn bool_text(v: &Value) -> &'static str {
    if matches!(v, Value::Bool(true)) {
        "true"
    } else {
        "false"
    }
}

fn write_elchs(
    out: &mut String,
    ex: &mut Execution,
    flat: &[(i32, String, ItemKind)],
    before: &[(i32, &'static str, Value)],
    after: &[(i32, &'static str, Value)],
    lists: &str,
) -> Result<(), QueryError> {
    let mut parts = String::new();
    for (id, p, v) in after {
        let old = before
            .iter()
            .find(|(i, q, _)| i == id && q == p)
            .map(|(_, _, v)| v);
        let same_text = match old {
            Some(o) => value_text(ex, o)? == value_text(ex, v)?,
            None => false,
        };
        if same_text {
            continue;
        }
        let Some((_, name, kind)) = flat.iter().find(|(i, _, _)| i == id) else {
            continue;
        };
        let (tag, data) = item_tag(kind).ok_or_else(|| {
            unobserved(format!(
                "a change of the item {name} of the kind {kind:?} by a call"
            ))
        })?;
        let attr = ITEM_PROPS
            .iter()
            .find(|(q, _)| q == p)
            .map(|(_, a)| *a)
            .unwrap_or("");
        if attr.is_empty() {
            if tag != "lf:decoration" && tag != "lf:field" {
                return Err(unobserved(format!(
                    "a title of the item {name} changed by a call"
                )));
            }
        } else if !observed_attr(tag, attr) {
            return Err(unobserved(format!(
                "the property {p} of the item {name} changed by a call"
            )));
        }
        parts.push_str(&format!("<lf:elemcs type=\"3\" id=\"{id}\">"));
        let a = [(attr, bool_text(v))];
        let attrs: &[(&str, &str)] = if attr.is_empty() { &[] } else { &a };
        if tag == "lf:decoration" {
            let t = value_text(ex, v)?.unwrap_or_default();
            parts.push_str("<lf:decoration><lf:title><lf:str>");
            escape(&t, &mut parts);
            parts.push_str("</lf:str></lf:title><lf:textData/></lf:decoration>");
        } else if let Some(data) = data {
            open(&mut parts, tag, attrs, false);
            if attr.is_empty() {
                let t = value_text(ex, v)?.unwrap_or_default();
                leaf(&mut parts, "lf:title", &[], &t);
            }
            parts.push_str(&format!("<{data}/></{tag}>"));
        } else {
            open(&mut parts, tag, attrs, true);
        }
        parts.push_str("</lf:elemcs>");
    }
    parts.push_str(lists);
    if !parts.is_empty() {
        out.push_str("<elchs>");
        out.push_str(&parts);
        out.push_str("</elchs>");
    }
    Ok(())
}

pub(crate) fn opening_item_changes(
    ex: &mut Execution,
    form: &crate::ServerForm,
    items: &[Item],
) -> Result<String, QueryError> {
    let mut flat = Vec::new();
    flat_items(items, &mut flat);
    let Some(all) = form
        .form
        .items()
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<ItemsObject>())
    else {
        return Ok(String::new());
    };
    let mut before = Vec::new();
    let mut after = Vec::new();
    fn described(items: &[Item], out: &mut Vec<(i32, &'static str, Value)>) {
        for i in items {
            if i.id > 0 {
                out.push((
                    i.id,
                    "Видимость",
                    Value::Bool(i.props.visible.unwrap_or(true)),
                ));
                out.push((
                    i.id,
                    "Доступность",
                    Value::Bool(i.props.enabled.unwrap_or(true)),
                ));
                out.push((
                    i.id,
                    "ТолькоПросмотр",
                    Value::Bool(i.props.read_only.unwrap_or(false)),
                ));
                out.push((i.id, "Пометка", Value::Bool(false)));
                if let Some(t) = i.props.title.as_ref().and_then(|t| t.any()) {
                    out.push((i.id, "Заголовок", Value::from(t)));
                }
            }
            described(&i.children, out);
            described(&i.parts, out);
        }
    }
    described(items, &mut before);
    for (id, name, _) in &flat {
        let Some(it) = all.by_name(name) else {
            continue;
        };
        for (p, _) in ITEM_PROPS {
            if let Some(v) = it.property(p) {
                after.push((*id, *p, v));
            }
        }
    }
    after.retain(|(_, p, _)| *p != "Заголовок");
    let flat: Vec<_> = flat
        .into_iter()
        .filter(|(_, _, k)| item_tag(k).is_some())
        .collect();
    after.retain(|(id, _, _)| flat.iter().any(|(i, _, _)| i == id));
    let mut out = String::new();
    write_elchs(&mut out, ex, &flat, &before, &after, "")?;
    Ok(out
        .strip_prefix("<elchs>")
        .and_then(|r| r.strip_suffix("</elchs>"))
        .unwrap_or("")
        .to_string())
}

const WRITE: &str = "controller::write";

fn write_mode(prm: Node) -> Option<String> {
    let p = prm
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "param")?;
    p.descendants()
        .find(|n| n.tag_name().name() == "Property" && n.attribute("name") == Some("РежимЗаписи"))
        .and_then(|n| n.children().find(|c| c.is_element()))
        .map(text_of)
}

fn write(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    r: Node,
    prm: Node,
    flat: &[(i32, String, ItemKind)],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("controller::write of a form without a main attribute"))?;
    let mode = write_mode(prm);
    let constants = o.constants;
    let new_object = o
        .form
        .form
        .attribute(&main)
        .and_then(|data| ex.get_member(&data, "Ссылка").ok())
        .and_then(|r| ex.call_method(&r, "Пустая", &mut [], true).ok())
        .is_some_and(|v| matches!(v, Value::Bool(true)));
    let before = snapshot(ex, o)?;
    let items_before = item_state(o, flat);
    let lists_before = match items_of(o) {
        Some(all) => choice_list_parts(ex, cfg, all, flat)?,
        None => Vec::new(),
    };
    let ev = crate::WriteEvents { events: &o.events };
    let outcome = o
        .form
        .write(ex, &main, mode.as_deref(), &ev)
        .map_err(|e| QueryError::Code(format!("Не удалось записать: {}", super::exc_text(&e))))?;
    let (ret, object) = match outcome {
        crate::WriteOutcome::Written(obj) => {
            o.form.form.main_changed(true);
            o.writes.set(o.writes.get().saturating_add(1));
            (true, Some(obj))
        }
        crate::WriteOutcome::NotFilled => (false, None),
        crate::WriteOutcome::Cancelled => {
            return Err(QueryError::Code("Не удалось записать".into()));
        }
    };
    let after = snapshot(ex, o)?;
    let items_after = item_state(o, flat);
    let lists = match items_of(o) {
        Some(all) => {
            changed_choice_lists(flat, &lists_before, &choice_list_parts(ex, cfg, all, flat)?)?
        }
        None => String::new(),
    };
    let reference = match &object {
        Some(_) if constants => None,
        Some(obj) => Some(ex.get_member(obj, "Ссылка").map_err(code)?),
        None => None,
    };
    let shown = match &reference {
        Some(r) => super::query::presentation(ex, r),
        None => String::new(),
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(&format!("<request {REQUEST_NS}>"));
    for tag in ["id", "fid", "fover"] {
        if let Some(n) = child(r, tag) {
            leaf(&mut out, tag, &[], &text_of(n));
        }
    }
    open(
        &mut out,
        "prm",
        &[("xmlns:m", NS_MODULES), ("name", WRITE)],
        false,
    );
    leaf(
        &mut out,
        "m:ret",
        &[("xsi:type", "xs:boolean")],
        if ret { "true" } else { "false" },
    );
    let params: Vec<Node> = prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
        .collect();
    for (k, p) in params.iter().enumerate() {
        if k == 0 && mode.is_some() && ret {
            let mut inner = String::new();
            super::dlist::write_xml(*p, &mut inner);
            let close = inner.rfind("</m:param>").unwrap_or(inner.len());
            out.push_str(&inner[..close]);
            out.push_str(
                "<v8:Property name=\"РежимПроведения\"><v8:Value xmlns:d5p1=\"http://v8.1c.ru/8.1/data/enterprise\" \
xsi:type=\"d5p1:DocumentPostingMode\">Regular</v8:Value></v8:Property></m:param>",
            );
        } else if k + 1 == params.len() && ret && !constants {
            leaf(&mut out, "m:param", &[("xsi:type", "xs:string")], &shown);
        } else {
            super::dlist::write_xml(*p, &mut out);
        }
    }
    out.push_str("</prm>");
    write_elchs(&mut out, ex, flat, &items_before, &items_after, &lists)?;
    if before.fields == after.fields && !constants {
        out.push_str("<pchs/>");
    } else {
        let mut data = String::new();
        let mut c = (0u64, 0u64);
        write_data(&mut data, ex, o, &before, &after, &mut c, true)?;
        counters.add(c)?;
        let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
        open(
            &mut out,
            "pchs",
            &[("sinDesc", "0"), ("sin", &sin), ("seq", &seq)],
            false,
        );
        out.push_str(&data);
        out.push_str("</pchs>");
    }
    if let Some(p) = child(r, "prms") {
        let mut t = String::new();
        super::dlist::write_xml(p, &mut t);
        if let Some(rf) = &reference {
            let id = value_text(ex, rf)?.unwrap_or_default();
            if let Some(a) = t.find("<data>") {
                let from = a + "<data>".len();
                let end = if t[from..].starts_with("<uo:v/>") {
                    from + "<uo:v/>".len()
                } else {
                    t[from..]
                        .find("</uo:v>")
                        .map_or(from, |e| from + e + "</uo:v>".len())
                };
                t = format!("{}<uo:v>{id}</uo:v>{}", &t[..from], &t[end..]);
            }
        }
        out.push_str(&t);
    }
    if let Some(dd) = child(r, "dd") {
        let mut t = String::new();
        super::dlist::write_xml(dd, &mut t);
        if ret && constants {
            t = t.replacen(" mdf=\"true\"", "", 1);
        } else if ret {
            let owner = o
                .owner
                .and_then(|id| cfg.objects.iter().find(|x| x.id == id));
            let title = match owner {
                Some(x) if x.kind == MdKind::Document => shown.clone(),
                Some(x) => format!("{shown} ({})", super::query::object_presentation(x)),
                None => shown.clone(),
            };
            if let (Some(a), Some(b)) = (t.find("<attl>"), t.find("</attl>")) {
                let mut esc = String::new();
                escape(&title, &mut esc);
                t = format!("{}<attl>{esc}{}", &t[..a], &t[b..]);
            }
            let marked = dd
                .children()
                .any(|m| m.tag_name().name() == "m" && m.attribute("dl").is_some());
            if new_object && !marked {
                t = t
                    .replacen("<m ", "<m dl=\"true\" ", 1)
                    .replacen("<m>", "<m dl=\"true\">", 1);
            }
        }
        out.push_str(&t);
    }
    out.push_str("</request>");
    Ok(out)
}

#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Counters {
    pub(crate) sin: u64,
    pub(crate) seq: u64,
}

impl Counters {
    fn add(&mut self, c: (u64, u64)) -> Result<(), QueryError> {
        match (self.sin.checked_add(c.0), self.seq.checked_add(c.1)) {
            (Some(sin), Some(seq)) => {
                self.sin = sin;
                self.seq = seq;
                Ok(())
            }
            _ => Err(QueryError::Request(
                "the counters of the changes (sin, seq) overflow".into(),
            )),
        }
    }
}

pub(crate) fn call(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    counters: &mut Counters,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let prm = child(r, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    let method = prm
        .attribute("name")
        .ok_or_else(|| QueryError::Request("call: no method name".into()))?
        .to_string();
    if method != WRITE && method != READ && method != SET_FO_PARAMS && !o.declares(&method, true) {
        return Err(QueryError::Request(format!(
            "call: {method} is not a server method of the form"
        )));
    }
    let mut flat = Vec::new();
    flat_items(&o.spec_items, &mut flat);
    if let Some(e) = child(r, "elchs") {
        apply_elchs(o, &flat, e)?;
    }
    let selected = apply_selected(o, &flat, r)?;
    if let Some(p) = child(r, "pchs") {
        if let Some(seq) = p.attribute("seq").and_then(|v| v.parse::<u64>().ok()) {
            counters.seq = counters.seq.max(seq);
        }
        if let Some(sin) = p.attribute("sin").and_then(|v| v.parse::<u64>().ok()) {
            counters.sin = counters.sin.max(sin);
        }
        if let Some(s) = child(p, "structure") {
            let d = &o.descr;
            let root = d
                .structure("root")
                .ok_or_else(|| unobserved("the root of the description"))?;
            let vals = value_children(s);
            for (k, pos) in positions(s, vals.len()).into_iter().enumerate() {
                let (Some(f), Some(v)) = (root.fields.get(pos), vals.get(k)) else {
                    return Err(QueryError::Request(format!("pchs: no attribute {pos}")));
                };
                let name = f.name.clone().unwrap_or_default();
                let cur = o
                    .form
                    .form
                    .attribute(&name)
                    .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
                match &f.ty {
                    FieldKind::Object(path) if d.collection(path).is_some() => {
                        apply_collection(ex, cfg, d, path, &cur, *v)?
                    }
                    FieldKind::Object(path) => {
                        apply_structure(ex, cfg, d, path, &cur, *v)?;
                        if o.main.as_deref() == Some(name.as_str()) {
                            o.form.form.main_changed(false);
                        }
                    }
                    FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST] => {
                        let changed = v
                            .descendants()
                            .find(|n| n.tag_name().name() == "DynamicList")
                            .and_then(|n| n.attribute("ChangeState"))
                            .is_some_and(|s| s != "0");
                        if changed {
                            return Err(unobserved(
                                "the settings of a dynamic list changed in a call",
                            ));
                        }
                    }
                    FieldKind::Value(t)
                        if t.ids == [super::descr::VALUE_LIST]
                            || t.ids == [super::descr::STANDARD_PERIOD] =>
                    {
                        return Err(unobserved(
                            "a value list or a standard period changed on the client",
                        ));
                    }
                    FieldKind::Value(t) => {
                        let val = decode(ex, cfg, t, *v)?;
                        o.form.form.set_attribute(&name, val);
                    }
                }
            }
        }
    }
    if method == WRITE {
        return write(app, ex, o, counters, r, prm, &flat);
    }
    let mut args = Vec::new();
    for p in prm
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(param_arg(ex, p)?);
    }
    let before = snapshot(ex, o)?;
    let items_before = item_state(o, &flat);
    let lists_before = match items_of(o) {
        Some(all) => choice_list_parts(ex, cfg, all, &flat)?,
        None => Vec::new(),
    };
    let hidden_before = super::fo::hidden(cfg, ex, &o.form_id, &o.form.form.fo_params());
    let ret = if method == SET_FO_PARAMS {
        let params = fo_params_of(ex, &args)?;
        o.form.form.set_fo_params(params);
        Value::Undefined
    } else if method == READ {
        reread(ex, o)?;
        Value::Undefined
    } else {
        o.form
            .call(ex, &method, &mut args)
            .map_err(|e| raised(o, &e))?
    };
    check_selected(o, &selected)?;
    let after = snapshot(ex, o)?;
    let items_after = item_state(o, &flat);
    let lists = match items_of(o) {
        Some(all) => changed_choice_lists(
            &flat,
            &lists_before,
            &choice_list_parts(ex, cfg, all, &flat)?,
        )?,
        None => String::new(),
    };
    let fo_params = o.form.form.fo_params();
    let hidden_after = super::fo::hidden(cfg, ex, &o.form_id, &fo_params);
    let fop = super::fo::fop_of(cfg, ex, &fo_params);
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(&format!("<request {REQUEST_NS}>"));
    for tag in ["id", "fid"] {
        if let Some(n) = child(r, tag) {
            leaf(&mut out, tag, &[], &text_of(n));
        }
    }
    super::fo::write_fop(&mut out, &fop);
    if let Some(n) = child(r, "fover") {
        leaf(&mut out, "fover", &[], &text_of(n));
    }
    open(
        &mut out,
        "prm",
        &[("xmlns:m", NS_MODULES), ("name", &method)],
        false,
    );
    if method == READ {
        out.push_str("<m:ret xsi:nil=\"true\"/>");
    } else {
        write_ret(&mut out, ex, cfg, &ret)?;
    }
    write_params(&mut out, ex, cfg, prm, &args)?;
    out.push_str("</prm>");
    write_elchs(&mut out, ex, &flat, &items_before, &items_after, &lists)?;
    if before.fields == after.fields {
        out.push_str("<pchs/>");
    } else {
        let mut data = String::new();
        let mut c = (0u64, 0u64);
        write_data(&mut data, ex, o, &before, &after, &mut c, false)?;
        counters.add(c)?;
        let (sin, seq) = (counters.sin.to_string(), counters.seq.to_string());
        open(
            &mut out,
            "pchs",
            &[("sinDesc", "0"), ("sin", &sin), ("seq", &seq)],
            false,
        );
        out.push_str(&data);
        out.push_str("</pchs>");
    }
    if let Some(dd) = child(r, "dd") {
        let mut t = String::new();
        super::dlist::write_xml(dd, &mut t);
        out.push_str(&t);
        *o.dd.borrow_mut() = t;
    }
    out.push_str(&super::fo::call_changes(
        cfg,
        &o.form_id,
        &hidden_before,
        &hidden_after,
    ));
    out.push_str("</request>");
    Ok(out)
}

const SET_FO_PARAMS: &str = "form::setFuncOptionsParams";
const FORCE_LOCK: &str = "form::forceLockProperties";

const READ: &str = "controller::read";

fn reread(ex: &mut Execution, o: &Opened) -> Result<(), QueryError> {
    let main = o
        .main
        .clone()
        .ok_or_else(|| unobserved("controller::read of a form without a main attribute"))?;
    let data = o
        .form
        .form
        .attribute(&main)
        .ok_or_else(|| unobserved(format!("the attribute {main}")))?;
    let object = crate::data::from_form(ex, &data)
        .map_err(code)?
        .ok_or_else(|| unobserved("controller::read: the main attribute is no object"))?;
    let reference = ex.get_member(&object, "Ссылка").map_err(code)?;
    if matches!(
        ex.call_method(&reference, "Пустая", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        return Err(unobserved("controller::read of a new object"));
    }
    let read = ex
        .call_method(&reference, "ПолучитьОбъект", &mut [], true)
        .map_err(code)?;
    if matches!(read, Value::Undefined | Value::Null) {
        return Err(unobserved("controller::read of an object not in the base"));
    }
    crate::data::fill_form(ex, &read, &data).map_err(code)?;
    o.form.form.main_changed(true);
    if let Some((_, h)) = o.events.iter().find(|(e, _)| e == "OnReadAtServer") {
        o.form
            .call(ex, h, &mut [Arg::Val(read)])
            .map_err(|e| raised(o, &e))?;
    }
    Ok(())
}

fn fo_pairs(vals: &[Value]) -> Result<Vec<(Value, Value)>, QueryError> {
    let count = |v: Option<&Value>| match v {
        Some(Value::Number(n)) => n.to_string().parse::<usize>().ok(),
        _ => None,
    };
    let n =
        count(vals.first()).ok_or_else(|| unobserved("form::setFuncOptionsParams: no count"))?;
    if vals.len() != n * 2 + 2 || count(vals.last()) != Some(0) {
        return Err(unobserved(
            "form::setFuncOptionsParams: the parameters to reset",
        ));
    }
    Ok(vals[1..=n * 2]
        .chunks(2)
        .map(|p| (p[0].clone(), p[1].clone()))
        .collect())
}

fn fo_params_of(ex: &mut Execution, args: &[Arg]) -> Result<Value, QueryError> {
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            Arg::Val(v) => v.clone(),
            Arg::Place(p) => p.temp_value().unwrap_or_default(),
            _ => Value::Undefined,
        })
        .collect();
    let s = ex.construct_by_name("Структура", &mut []).map_err(code)?;
    for (name, value) in fo_pairs(&vals)? {
        ex.call_method(
            &s,
            "Вставить",
            &mut [Arg::Val(name), Arg::Val(value)],
            false,
        )
        .map_err(code)?;
    }
    Ok(s)
}

pub(crate) fn call_without_context(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
    body: &[u8],
) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let g = child(doc.root_element(), "generic")
        .ok_or_else(|| QueryError::Request("callWOContext: no generic".into()))?;
    let method = g
        .attribute("name")
        .ok_or_else(|| QueryError::Request("callWOContext: no method name".into()))?
        .to_string();
    if method != FORCE_LOCK && !o.declares(&method, false) {
        return Err(QueryError::Request(format!(
            "callWOContext: {method} is not a server method of the form without its context"
        )));
    }
    let mut args = Vec::new();
    for p in g
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(param_arg(ex, p)?);
    }
    let ret = if method == FORCE_LOCK {
        Value::Number(bsl_prim::Number::from(0i64))
    } else {
        o.form
            .call(ex, &method, &mut args)
            .map_err(|e| raised(o, &e))?
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"",
    );
    escape(&method, &mut out);
    out.push_str("\">");
    write_ret(&mut out, ex, &app.model().config, &ret)?;
    write_params(&mut out, ex, &app.model().config, g, &args)?;
    out.push_str("</response>");
    Ok(out)
}

pub fn messages_body(kept: &[String]) -> Option<String> {
    if kept.is_empty() {
        return None;
    }
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for (k, t) in kept.iter().enumerate() {
        let marker = (k + 1).to_string();
        open(
            &mut out,
            "message",
            &[
                ("xmlns", "http://v8.1c.ru/8.1/data/enterprise"),
                ("MessageMarker", &marker),
            ],
            false,
        );
        leaf(&mut out, "Text", &[], t);
        out.push_str("<Ref xsi:nil=\"true\"/><pic xsi:nil=\"true\"/></message>");
    }
    out.push_str("</response>");
    Some(out)
}

pub(crate) fn close_fids(body: &[u8]) -> Vec<String> {
    let Ok(text) = parse(body) else {
        return Vec::new();
    };
    let Ok(doc) = roxmltree::Document::parse(&text) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "id")
        .map(|c| text_of(c).trim().to_lowercase())
        .collect()
}

pub(crate) fn module_call(
    app: &Application,
    ex: &mut Execution,
    id: &str,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let uuid = id
        .strip_prefix("urn:module:md:")
        .and_then(|r| r.split('@').next())
        .ok_or_else(|| QueryError::Request(format!("modules/call: the module id {id}")))?;
    let module = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::CommonModule && o.id.to_string() == uuid)
        .ok_or_else(|| {
            unobserved(format!(
                "modules/call of the module {uuid} (not a common module)"
            ))
        })?;
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let method = r
        .attribute("name")
        .ok_or_else(|| QueryError::Request("modules/call: no method name".into()))?
        .to_string();
    let mut args = Vec::new();
    for p in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(param_arg(ex, p)?);
    }
    let mref = app
        .modules()
        .module_ref(&format!("ОбщийМодуль.{}.Модуль", module.name))
        .or_else(|| {
            app.modules()
                .module_ref(&format!("ОбщийМодуль.{}", module.name))
        })
        .or_else(|| app.modules().module_ref(&module.name))
        .ok_or_else(|| unobserved(format!("modules/call: no compiled module {}", module.name)))?;
    call_answer(ex, cfg, mref, r, &method, args)
}

pub(crate) fn command_call(
    app: &Application,
    ex: &mut Execution,
    id: &str,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let (module, text) = super::cmi::command_module(cfg, id)
        .ok_or_else(|| QueryError::Request(format!("cmi/command: no command {id}")))?;
    let methods = super::cmi::server_methods(&text).map_err(unobserved)?;
    let xml = parse(body)?;
    let doc = roxmltree::Document::parse(&xml).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = doc.root_element();
    let method = r
        .attribute("name")
        .ok_or_else(|| QueryError::Request("cmi/command: no method name".into()))?
        .to_string();
    if !methods
        .iter()
        .any(|m| m.name.to_lowercase() == method.to_lowercase())
    {
        return Err(QueryError::Request(format!(
            "cmi/command: {method} is not a server method of {module}"
        )));
    }
    let mut args = Vec::new();
    for p in r
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "param")
    {
        args.push(param_arg(ex, p)?);
    }
    let mref = app
        .modules()
        .module_ref(&module)
        .ok_or_else(|| unobserved(format!("cmi/command: no compiled module {module}")))?;
    let app_rt = ex.runtime().app().clone();
    let inst = app_rt.module(ex, mref).map_err(code)?;
    let ret = ex.call(&inst, &method, &mut args).map_err(code)?;
    answer_of(ex, cfg, r, &method, &args, &ret)
}

fn call_answer(
    ex: &mut Execution,
    cfg: &Configuration,
    mref: bsl_vm::ModuleRef,
    r: Node,
    method: &str,
    mut args: Vec<Arg>,
) -> Result<String, QueryError> {
    let m = ex.module_value(mref).map_err(code)?;
    let ret = ex.call_method(&m, method, &mut args, false).map_err(code)?;
    answer_of(ex, cfg, r, method, &args, &ret)
}

fn answer_of(
    ex: &mut Execution,
    cfg: &Configuration,
    r: Node,
    method: &str,
    args: &[Arg],
    ret: &Value,
) -> Result<String, QueryError> {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"",
    );
    escape(method, &mut out);
    out.push_str("\">");
    write_ret(&mut out, ex, cfg, ret)?;
    write_params(&mut out, ex, cfg, r, args)?;
    out.push_str("</response>");
    Ok(out)
}

const NS_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

fn reference_of(ex: &mut Execution, n: Node) -> Result<Value, QueryError> {
    let ty = n
        .attribute((NS_XSI, "type"))
        .ok_or_else(|| QueryError::Request("a reference without xsi:type".into()))?;
    let (prefix, local) = ty.split_once(':').unwrap_or(("", ty));
    let ns = n.lookup_namespace_uri((!prefix.is_empty()).then_some(prefix));
    if ns != Some(NS_CONFIG) {
        return Err(unobserved(format!("a reference of the type {ty}")));
    }
    let t = config_type(ex, &format!("cfg:{local}"))?
        .ok_or_else(|| unobserved(format!("a reference of the type {ty}")))?;
    ex.call_global(
        "XMLЗначение",
        &mut [Arg::Val(t), Arg::Val(Value::from(text_of(n).as_str()))],
    )
    .map_err(code)
}

pub(crate) fn mark_now(ex: &mut Execution, body: &[u8]) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let r = reference_of(ex, doc.root_element())?;
    let mark = matches!(
        ex.get_member(&r, "ПометкаУдаления").map_err(code)?,
        Value::Bool(true)
    );
    Ok(format!(
        "{}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"xs:boolean\">{mark}</response>",
        super::xml::PROLOG
    ))
}

pub(crate) fn mark(ex: &mut Execution, body: &[u8]) -> Result<String, QueryError> {
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let root = doc.root_element();
    let flag = |name: &str| child(root, name).map(text_of);
    if flag("mark").as_deref() != Some("true") {
        return Err(unobserved(
            "misc?cmd=delete of an object (a delete, not a mark)",
        ));
    }
    if flag("needBlock").as_deref() != Some("false") {
        return Err(unobserved("misc?cmd=delete with a lock"));
    }
    let new = match flag("newMark").as_deref() {
        Some("true") => true,
        Some("false") => false,
        other => {
            return Err(QueryError::Request(format!(
                "misc?cmd=delete: newMark {other:?}"
            )));
        }
    };
    let current = child(root, "current")
        .ok_or_else(|| QueryError::Request("misc?cmd=delete: no current".into()))?;
    let r = reference_of(ex, current)?;
    let object = ex
        .call_method(&r, "ПолучитьОбъект", &mut [], true)
        .map_err(code)?;
    if matches!(object, Value::Undefined | Value::Null) {
        return Err(unobserved("misc?cmd=delete of an object not in the base"));
    }
    ex.call_method(
        &object,
        "УстановитьПометкуУдаления",
        &mut [Arg::Val(Value::Bool(new))],
        false,
    )
    .map_err(code)?;
    let link = ex
        .call_global("ПолучитьНавигационнуюСсылку", &mut [Arg::Val(r)])
        .map_err(code)?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    let link = value_text(ex, &link)?.unwrap_or_default();
    leaf(&mut out, "item", &[], &link);
    out.push_str("</request>");
    Ok(out)
}

pub(crate) fn refs(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let text = parse(body)?;
    let doc = roxmltree::Document::parse(&text).map_err(|e| QueryError::Request(e.to_string()))?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><refs>",
    );
    for item in doc.descendants().filter(|n| n.tag_name().name() == "item") {
        let ty = item.attribute("typeId").unwrap_or("");
        let name = ref_type_name(cfg, ty)
            .ok_or_else(|| unobserved(format!("misc?cmd=refs of the type {ty}")))?;
        open(&mut out, "item", &[("typeId", ty)], false);
        for r in item.children().filter(|c| c.tag_name().name() == "ref") {
            let id = r.attribute("id").unwrap_or("");
            let v = xml_value(ex, &name, id)?;
            let object = ex
                .call_method(&v, "ПолучитьОбъект", &mut [], true)
                .map_err(code)?;
            let valid = !matches!(object, Value::Undefined);
            let shown = super::query::presentation(ex, &v);
            open(
                &mut out,
                "ref",
                &[("id", id), ("valid", if valid { "true" } else { "false" })],
                false,
            );
            escape(&shown, &mut out);
            out.push_str("</ref>");
        }
        out.push_str("</item>");
    }
    out.push_str("</refs></response>");
    Ok(out)
}

pub(crate) fn enum_values(cfg: &Configuration, clsid: &str) -> Option<String> {
    let o = cfg.objects.iter().find(|o| {
        o.kind == MdKind::Enum
            && o.generated_types
                .iter()
                .any(|g| g.type_id.to_string() == clsid)
    })?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for v in o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::EnumValue)
    {
        let text = v
            .synonym
            .0
            .iter()
            .find(|(l, _)| l == "ru")
            .or_else(|| v.synonym.0.first())
            .map(|(_, t)| t.as_str())
            .unwrap_or(&v.name);
        leaf(&mut out, "app:val", &[], text);
    }
    out.push_str("</response>");
    Some(out)
}

pub(crate) fn synch_key(body: &[u8]) -> Option<String> {
    let text = parse(body).ok()?;
    let doc = roxmltree::Document::parse(&text).ok()?;
    child(doc.root_element(), "key").map(|k| text_of(k).trim().to_lowercase())
}

pub(crate) fn synch(
    app: &Application,
    ex: &mut Execution,
    o: &Opened,
) -> Result<String, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let d = &o.descr;
    let root = d
        .structure("root")
        .ok_or_else(|| unobserved("the root of the description"))?;
    let described = super::descr::describe(cfg, &o.form_id, true)
        .map_err(|_| unobserved("synchException: the description of the form"))?;
    let inner = match (described.find("<descr"), described.rfind("</descr>")) {
        (Some(a), Some(b)) => {
            let start = described[a..].find('>').map_or(a, |k| a + k + 1);
            described[start..b].to_string()
        }
        _ => return Err(unobserved("synchException: the description of the form")),
    };
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    let (sin, seq) = (o.counters.sin.to_string(), o.counters.seq.to_string());
    open(
        &mut out,
        "descriptions",
        &[
            ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
            ("remoteKey", &o.fid.to_uppercase()),
            ("trackChanges", "true"),
            ("sinDe", "0"),
            ("seqDe", "0"),
            ("sinUo", &sin),
            ("seqUo", &seq),
        ],
        false,
    );
    out.push_str(&inner);
    out.push_str(
        "</descriptions><type>root</type><props xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\">",
    );
    for f in &root.fields {
        let name = f.name.clone().unwrap_or_default();
        let v = o
            .form
            .form
            .attribute(&name)
            .ok_or_else(|| unobserved(format!("the attribute {name}")))?;
        match &f.ty {
            FieldKind::Value(t) if t.ids == [super::descr::DYNAMIC_LIST] => {
                return Err(unobserved("synchException of a form with a dynamic list"));
            }
            FieldKind::Object(path) if d.collection(path).is_some() => {
                super::query::write_collection(&mut out, ex, d, path, &v)?
            }
            FieldKind::Value(t)
                if t.ids == [super::descr::VALUE_LIST]
                    || t.ids == [super::descr::STANDARD_PERIOD] =>
            {
                super::query::write_xdto(&mut out, ex, &v)?
            }
            FieldKind::Object(path) => super::query::write_structure(
                &mut out,
                ex,
                d,
                path,
                &v,
                None,
                set_filter(o, &name),
            )?,
            FieldKind::Value(t) => write_field_value(&mut out, ex, t, &v)?,
        }
    }
    out.push_str("</props>");
    if let Ok(els) = super::elements::elements(cfg, &o.form_id)
        && let (Some(a), Some(b)) = (els.find("<response"), els.rfind("</response>"))
    {
        let start = els[a..].find('>').map_or(a, |k| a + k + 1);
        out.push_str("<els xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" clearEvents=\"true\">");
        out.push_str(&els[start..b]);
        out.push_str("</els>");
    }
    out.push_str("<hasdd>true</hasdd>");
    out.push_str(&o.dd.borrow());
    out.push_str("</response>");
    Ok(out)
}
