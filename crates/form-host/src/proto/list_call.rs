use super::query::{Opened, QueryError, with_list_wire};
use super::rows::ListRef;
use crate::items::ListOps;
use appobj::Application;
use bsl_vm::{Execution, Value};
use md_model::Configuration;

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

const COMPOSER: u32 = 0x01;
const KNOWN: u32 = 0x02;
const DATA_PATHS: u32 = 0x08;
const ADDITIONAL: u32 = 0x20;

pub(crate) struct Before(Vec<ListBefore>);

struct ListBefore {
    name: String,
    ops: ListOps,
    notified: u32,
    filtered: Option<String>,
    others: Option<Vec<(String, String)>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Light,
    Appearance,
    Full,
}

fn list_of<'a>(o: &'a Opened, name: &str) -> Option<&'a ListRef> {
    o.lists.iter().find(|l| l.attr.eq_ignore_ascii_case(name))
}

fn names(o: &Opened) -> Vec<String> {
    super::query::open_list_context(o)
        .map(|c| c.lists.into_iter().map(|e| e.name).collect())
        .unwrap_or_default()
}

fn notifications(v: &Value) -> u32 {
    crate::items::list_composer(v).map_or(0, |c| dcs_objects::composer_notifications(&c))
}

pub(crate) fn begin(ex: &mut Execution, o: &Opened) -> Before {
    let mut out = Vec::new();
    for name in names(o) {
        let Some(v) = o.form.form.attribute(&name) else {
            continue;
        };
        let Some(ops) = crate::items::list_ops(&v) else {
            continue;
        };
        if let Some(c) = crate::items::list_composer(&v) {
            dcs_objects::reset_composer_changes(&c);
        }
        let filtered = filter_state(ex, &v);
        let others = crate::items::list_composer(&v)
            .and_then(|c| super::query::settings_beyond_filter(ex, &c).ok())
            .map(|(others, _)| others);
        out.push(ListBefore {
            name,
            ops,
            notified: notifications(&v),
            filtered,
            others,
        });
    }
    Before(out)
}

pub(crate) type AssignedRow = Option<(String, String)>;

pub(crate) fn seed_rows(
    ex: &mut Execution,
    o: &Opened,
    items: &crate::items::ItemsObject,
    flat: &[(i32, String, form_model::ItemKind)],
    r: roxmltree::Node,
) -> Vec<(i32, String, Value)> {
    let mut out = Vec::new();
    for l in &o.lists {
        let Some((id, name, _)) = flat.iter().find(|(id, _, _)| *id == l.table) else {
            continue;
        };
        let given = match super::call::current_row_of(r, *id) {
            None => Value::Undefined,
            Some((ty, text)) => match super::query::param_value(ex, &ty, &text) {
                Ok(v) => v,
                Err(_) => {
                    if let Some(it) = items.by_name(name) {
                        it.put(super::call::CURRENT_ROW, crate::items::unread_current_row());
                    }
                    continue;
                }
            },
        };
        if let Some(it) = items.by_name(name) {
            it.put(super::call::CURRENT_ROW, given.clone());
            out.push((*id, name.clone(), given));
        }
    }
    out
}

pub(crate) fn assigned_rows(
    ex: &mut Execution,
    items: &crate::items::ItemsObject,
    given: &[(i32, String, Value)],
) -> Vec<(i32, AssignedRow)> {
    let mut out = Vec::new();
    for (id, name, was) in given {
        let Some(now) = items
            .by_name(name)
            .and_then(|it| it.property(super::call::CURRENT_ROW))
        else {
            continue;
        };
        if bsl_vm::ops::equal(&now, was) {
            continue;
        }
        if matches!(now, Value::Undefined) {
            out.push((*id, None));
            continue;
        }
        let mut xml = String::new();
        if super::query::write_value(&mut xml, ex, &now).is_ok()
            && let Some(row) = typed_text(&xml)
        {
            out.push((*id, Some(row)));
        }
    }
    out
}

fn typed_text(xml: &str) -> AssignedRow {
    let ty = xml.split_once(" xsi:type=\"")?.1.split_once('"')?.0;
    let from = xml.find('>')? + 1;
    let to = xml.rfind("</")?;
    (from <= to).then(|| (ty.to_string(), xml[from..to].to_string()))
}

pub(crate) fn with_assigned_row(dd: &str, id: i32, row: &AssignedRow, v85: bool) -> String {
    let open_t = format!("<t id=\"{id}\">");
    let Some(at) = dd.find(&open_t).map(|a| a + open_t.len()) else {
        return match row {
            Some((ty, text)) if dd.ends_with("</dd>") => {
                let t = format!("{open_t}<cr xsi:type=\"{ty}\">{text}</cr></t></dd>");
                format!("{}{t}", &dd[..dd.len() - "</dd>".len()])
            }
            _ => dd.to_string(),
        };
    };
    let Some(end) = dd[at..].find("</t>").map(|e| at + e) else {
        return dd.to_string();
    };
    let mut body = dd[at..end].to_string();
    let kept: &[(&str, &str)] = &[("<cr ", "</cr>"), ("<srs>", "</srs>")];
    for (o, c) in kept.iter().take(if v85 { 1 } else { 2 }) {
        if let Some(x) = body.find(o)
            && let Some(y) = body[x..].find(c).map(|y| x + y + c.len())
        {
            body.replace_range(x..y, "");
        }
    }
    if let Some((ty, text)) = row {
        if !v85 {
            let srs = format!("<srs><v8:Value xsi:type=\"{ty}\">{text}</v8:Value></srs>");
            let after_cf = body.find("</cf>").map_or(0, |k| k + "</cf>".len());
            body.insert_str(after_cf, &srs);
        }
        body.insert_str(0, &format!("<cr xsi:type=\"{ty}\">{text}</cr>"));
    }
    format!("{}{body}{}", &dd[..at], &dd[end..])
}

pub(crate) fn refreshed(o: &Opened, before: &Before) -> bool {
    before.0.iter().any(|ListBefore { name, ops, .. }| {
        o.form
            .form
            .attribute(name)
            .and_then(|v| crate::items::list_ops(&v))
            .is_some_and(|now| now.refresh != ops.refresh)
    })
}

pub(crate) fn written_state(xml: &str) -> (u32, Vec<(String, u32)>) {
    let between = |a: &str, b: &str| {
        let from = xml.rfind(a)? + a.len();
        let to = from + xml[from..].find(b)?;
        Some(&xml[from..to])
    };
    let version = between("<dl:ChangesVersion>", "<")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let known = xml
        .split("<dl:UsedField ID=\"")
        .skip(1)
        .filter_map(|p| {
            let (id, rest) = p.split_once("\" Name=\"")?;
            Some((rest.split_once('"')?.0.to_string(), id.parse().ok()?))
        })
        .collect();
    (version, known)
}

pub(crate) fn value_of(o: &Opened, name: &str) -> String {
    let (pending, version) =
        with_list_wire(o, name, |w| (w.pending.take(), w.version)).unwrap_or((None, 34));
    pending.unwrap_or_else(|| {
        format!(
            "<DynamicList xmlns=\"{NS_DL}\" ChangeState=\"0\"><SettingsComposer/>\
<ChangesVersion>{version}</ChangesVersion></DynamicList>"
        )
    })
}

pub(crate) fn note_version(o: &Opened, name: &str, value: roxmltree::Node) {
    let given = value
        .descendants()
        .find(|n| n.tag_name().name() == "ChangesVersion")
        .and_then(|n| n.text())
        .and_then(|t| t.trim().parse().ok());
    if let Some(v) = given {
        with_list_wire(o, name, |w| w.version = v);
    }
}

pub(crate) fn list_of_source(o: &Opened, data: &str) -> Option<String> {
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let data = bare(data);
    names(o).into_iter().find(|name| {
        let token = with_list_wire(o, name, |w| w.source.clone()).flatten();
        let token = token
            .unwrap_or_else(|| super::session::uuid_of(source_key(&o.fid, name, 0).as_bytes()));
        bare(&super::dlist::source_data(&o.fid, &token)) == data
    })
}

fn source_key(fid: &str, name: &str, n: u32) -> String {
    match n {
        0 => format!("dl-source:{fid}:{name}"),
        n => format!("dl-source:{fid}:{name}:{n}"),
    }
}

const NS_DL: &str = "http://v8.1c.ru/8.2/managed-application/dynamic-list";

struct Parts {
    data_paths: String,
    additional: String,
    cache: Option<String>,
}

fn parts_of(xml: &str) -> Result<Parts, QueryError> {
    let text = format!("<r {}>{xml}</r>", super::call::REQUEST_NS);
    let doc = xml_tree::parse(&text)
        .map_err(|e| unobserved(format!("the value of a dynamic list: {e}")))?;
    let find = |tag: &str| {
        doc.descendants()
            .filter(|n| n.is_element() && n.tag_name().name() == tag)
            .collect::<Vec<_>>()
    };
    let data_paths = find("DataPaths")
        .into_iter()
        .map(|p| {
            let ids: String = p
                .children()
                .filter(|c| c.is_element())
                .map(|c| format!("<id>{}</id>", c.text().unwrap_or_default()))
                .collect();
            format!("<DataPaths>{ids}</DataPaths>")
        })
        .collect();
    let additional = find("AdditionalData")
        .first()
        .and_then(|n| n.first_child())
        .map_or(String::new(), |c| text[c.range()].to_string());
    let cache = find("availableSettingsCache").first().map(|n| {
        let inner: String = n
            .children()
            .filter(|c| c.is_element())
            .map(|c| &text[c.range()])
            .collect();
        with_prefix(&inner, "mng")
    });
    Ok(Parts {
        data_paths,
        additional,
        cache,
    })
}

fn with_prefix(xml: &str, p: &str) -> String {
    let mut out = String::with_capacity(xml.len() * 2);
    let mut rest = xml;
    while let Some(a) = rest.find('<') {
        let slash = usize::from(rest[a + 1..].starts_with('/'));
        let from = a + 1 + slash;
        let end = rest[from..]
            .find([' ', '>', '/'])
            .map_or(rest.len(), |e| from + e);
        out.push_str(&rest[..from]);
        if !rest[from..end].contains(':') {
            out.push_str(p);
            out.push(':');
        }
        out.push_str(&rest[from..end]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn finish(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    before: &Before,
    way: Way,
    request: roxmltree::Node,
    assigned: &[(i32, AssignedRow)],
) -> Result<Answer, QueryError> {
    let mut answer = Answer::default();
    if before.0.is_empty() {
        return Ok(answer);
    }
    let fo_hidden = super::fo::hidden(cfg, ex, &o.form_id, &o.form.form.fo_params());
    let user_hidden = super::elements::user_hidden_with(cfg, &o.form_id, &o.rights);
    let mut rows: std::collections::BTreeMap<i32, String> = Default::default();
    let mut flat = Vec::new();
    super::call::flat_items(&o.spec_items, &mut flat);
    for ListBefore {
        name,
        ops,
        notified,
        filtered,
        others,
    } in &before.0
    {
        let Some(v) = o.form.form.attribute(name) else {
            continue;
        };
        let now = crate::items::list_ops(&v).unwrap_or_default();
        let composer = crate::items::list_composer(&v);
        let c = Change {
            ops: now.since(ops),
            notified: notifications(&v).saturating_sub(*notified),
            parts: composer
                .as_ref()
                .and_then(dcs_objects::composer_changes)
                .unwrap_or_default(),
        };
        if let Some(composer) = &composer {
            dcs_objects::reset_composer_changes(composer);
        }
        let connected = super::dlist::table_connected(
            &o.spec_items,
            Some(o.form.form.items()),
            &fo_hidden,
            &user_hidden,
            &o.rights,
            name,
        );
        let connect = connected && way != Way::Light;
        if !c.touched() && c.ops.refresh == 0 && !connect {
            continue;
        }
        let l = list_of(o, name);
        let visible = connected
            && super::dlist::table_visible_for_dsfd(
                &o.spec_items,
                Some(o.form.form.items()),
                &fo_hidden,
                &user_hidden,
                &o.rights,
                name,
            )
            && !super::dlist::on_hidden_page(&o.spec_items, o.form.form.items(), name);
        let give_rows = c.touched() || c.ops.refresh > 0 || (connect && way == Way::Full);
        let kept = l.map(Kept::of);
        let table = l
            .and_then(|l| flat.iter().find(|(id, _, _)| *id == l.table))
            .map_or(name.as_str(), |(_, n, _)| n.as_str());
        let value = match change(ex, cfg, o, name, l, &v, &c, others, connect, way) {
            Ok(value) => value,
            Err(QueryError::Unobserved(why) | QueryError::Code(why) | QueryError::Rows(why)) => {
                if let (Some(l), Some(kept)) = (l, kept) {
                    kept.back(l);
                }
                eprintln!(
                    "yellowcode: {}: the change of the dynamic list {name} is not given to the client: {why}",
                    o.form_id
                );
                if c.composer() && filter_state(ex, &v) != *filtered {
                    return Err(QueryError::Unobserved(format!(
                        "the settings of the dynamic list {name} changed by a call: {why}"
                    )));
                }
                super::query::note_list_without_rows(&o.form_id, table, &why);
                continue;
            }
            Err(e) => return Err(e),
        };
        let give_value = || {
            if let Some(w) = value {
                answer.changed = true;
                with_list_wire(o, name, |wire| *wire = w);
            }
        };
        let Some(l) = l.filter(|_| give_rows) else {
            give_value();
            continue;
        };
        let set = assigned.iter().find(|(id, _)| *id == l.table);
        let current = match set {
            _ if c.core() => None,
            Some((_, row)) => row.clone(),
            None => super::call::current_row_of(request, l.table),
        };
        let mut part = portion(app, ex, cfg, o, l, visible, current.as_ref());
        if matches!(part, Err(QueryError::Unobserved(_)))
            && current.is_some()
            && matches!(
                portion(app, ex, cfg, o, l, visible, None),
                Ok(_) | Err(QueryError::Rows(_))
            )
        {
            let mut out = String::new();
            super::dlist::write_dsfd_not_shown(&mut out, l.table);
            part = Ok(super::rows::with_ent(&out));
        }
        let part = match part {
            Err(QueryError::Unobserved(why)) => {
                eprintln!(
                    "yellowcode: {}: the rows of the dynamic list {name} are not given in a call: {why}",
                    o.form_id
                );
                if let Some(kept) = kept {
                    kept.back(l);
                }
                if c.composer() && filter_state(ex, &v) != *filtered {
                    return Err(QueryError::Unobserved(format!(
                        "the rows of the dynamic list {name} changed by a call: {why}"
                    )));
                }
                super::query::note_list_without_rows(&o.form_id, table, &why);
                continue;
            }
            Err(QueryError::Code(why) | QueryError::Rows(why)) => {
                eprintln!(
                    "yellowcode: {}: the rows of the dynamic list {name} are not given in a call: {why}",
                    o.form_id
                );
                super::query::note_list_without_rows(&o.form_id, table, &why);
                let mut out = String::new();
                super::dlist::write_dsfd_not_shown(&mut out, l.table);
                super::rows::with_ent(&out)
            }
            part => part?,
        };
        give_value();
        rows.insert(l.table, part);
    }
    answer.rows = rows.into_values().collect();
    Ok(answer)
}

fn filter_state(ex: &mut Execution, list: &Value) -> Option<String> {
    fn items(ex: &mut Execution, filter: &Value, out: &mut String) -> Option<()> {
        let all = ex.get_member(filter, "Элементы").ok()?;
        let n = match ex.call_method(&all, "Количество", &mut [], true).ok()? {
            Value::Number(n) => n.to_string().parse::<i64>().ok()?,
            _ => return None,
        };
        for i in 0..n {
            let arg = &mut [bsl_vm::Arg::Val(Value::from(i))];
            let item = ex.call_method(&all, "Получить", arg, true).ok()?;
            if !matches!(ex.get_member(&item, "Использование"), Ok(Value::Bool(true)))
            {
                continue;
            }
            let mut text = |ex: &mut Execution, m: &str| -> Option<()> {
                let v = ex.get_member(&item, m).ok()?;
                out.push_str(&ex.present(&v).ok()?.to_string_lossy());
                out.push('\n');
                Some(())
            };
            if text(ex, "ТипГруппы").is_some() {
                out.push('(');
                items(ex, &item, out)?;
                out.push(')');
                continue;
            }
            text(ex, "ЛевоеЗначение")?;
            text(ex, "ВидСравнения")?;
            let right = ex.get_member(&item, "ПравоеЗначение").ok()?;
            if super::dlist::write_param_value_xml(out, ex, &right).is_err() {
                out.push_str(&ex.present(&right).ok()?.to_string_lossy());
            }
        }
        Some(())
    }
    let composer = crate::items::list_composer(list)?;
    let mut out = String::new();
    for part in ["ФиксированныеНастройки", "Настройки"] {
        let settings = ex.get_member(&composer, part).ok()?;
        let filter = ex.get_member(&settings, "Отбор").ok()?;
        out.push('|');
        items(ex, &filter, &mut out)?;
    }
    Some(out)
}

#[derive(Default)]
pub(crate) struct Answer {
    pub(crate) changed: bool,
    pub(crate) rows: String,
}

struct Change {
    ops: ListOps,
    notified: u32,
    parts: dcs_objects::ComposerChanges,
}

impl Change {
    fn touched(&self) -> bool {
        self.ops.of_list() || self.composer()
    }

    fn composer(&self) -> bool {
        let p = &self.parts;
        self.notified > 0 || p.settings || p.user_settings || p.fixed_settings || p.source.is_some()
    }

    fn core(&self) -> bool {
        self.ops.query_text > 0
    }

    fn source(&self) -> bool {
        self.ops.query_text > 0 || self.ops.restrictions > 0 || self.ops.autofill > 0
    }
}

struct Kept {
    code_query: Option<String>,
    no_auto_fill: bool,
    used: Vec<super::dlist::ListField>,
    hidden: Vec<u32>,
    filter: Vec<super::rows::FilterNode>,
}

impl Kept {
    fn of(l: &ListRef) -> Kept {
        Kept {
            code_query: l.code_query.borrow().clone(),
            no_auto_fill: l.no_auto_fill.get(),
            used: l.used.borrow().clone(),
            hidden: l.hidden.borrow().clone(),
            filter: l.user_filter.borrow().clone(),
        }
    }

    fn back(self, l: &ListRef) {
        *l.code_query.borrow_mut() = self.code_query;
        l.no_auto_fill.set(self.no_auto_fill);
        *l.used.borrow_mut() = self.used;
        *l.hidden.borrow_mut() = self.hidden;
        *l.user_filter.borrow_mut() = self.filter;
    }
}

#[allow(clippy::too_many_arguments)]
fn change(
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    name: &str,
    l: Option<&ListRef>,
    v: &Value,
    c: &Change,
    others: &Option<Vec<(String, String)>>,
    connect: bool,
    way: Way,
) -> Result<Option<super::query::ListWire>, QueryError> {
    if !c.touched() && !connect {
        return Ok(None);
    }
    if l.is_none() && super::dlist::find_table(&o.spec_items, name).is_some() {
        return Err(unobserved(
            "a list whose rows are not read changed by a call",
        ));
    }
    if c.ops.main_table > 0 || c.ops.manual_query > 0 || c.ops.other > 0 {
        return Err(unobserved(
            "the main table, the kind of the query or the reading of a dynamic list changed by a call",
        ));
    }
    if c.parts.source.is_some() {
        return Err(unobserved(
            "the source of the settings of a dynamic list changed by the code of a call",
        ));
    }
    let ctx = super::query::open_list_context(o)
        .ok_or_else(|| unobserved("a dynamic list without its opening"))?;
    let read_by_code = l.is_some_and(|l| l.manual.is_some())
        && match super::dlist::list_attr(&ctx.form_text, name).main_table {
            Some(main) => super::dlist::main_table(cfg, &main)?.hierarchical,
            None => false,
        };
    if c.composer() {
        let settings = crate::items::list_composer(v)
            .ok_or_else(|| unobserved("a dynamic list without its composer"))?;
        let (now, appearance) = super::query::settings_beyond_filter(ex, &settings)?;
        let had = others.as_deref().unwrap_or_default();
        let changed: std::collections::BTreeSet<&str> = now
            .iter()
            .filter(|p| !had.contains(p))
            .chain(had.iter().filter(|p| !now.contains(p)))
            .map(|(part, _)| part.as_str())
            .collect();
        if !changed.is_empty() {
            let changed: Vec<&str> = changed.into_iter().collect();
            return Err(unobserved(format!(
                "the {} of a dynamic list changed by the code of a call",
                changed.join(", ")
            )));
        }
        if appearance && !read_by_code {
            eprintln!(
                "yellowcode: {}: the conditional appearance the code set to the dynamic list {name} is not given",
                o.form_id
            );
        }
    }
    let entry = ctx
        .lists
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| unobserved("a dynamic list without its opening"))?;
    let mut wire = entry.wire.clone();
    let mut bits = 0;
    let mut renamed: Option<Vec<(String, u32)>> = None;
    if l.is_some_and(|l| l.code_query.borrow().is_some())
        && super::descr::stored_field_map(cfg, ctx.form_guid, name)?.is_some()
    {
        renamed = Some(wire.known.clone());
    }
    let mut version = c.notified * 2 + c.ops.direct;
    if c.ops.autofill > 0
        && let Some(l) = l
        && let Ok(Value::Bool(on)) = ex.get_member(v, "АвтоЗаполнениеДоступныхПолей")
    {
        l.no_auto_fill.set(!on);
    }
    if c.composer() {
        bits |= COMPOSER;
    }
    if c.core() {
        let l = l.ok_or_else(|| unobserved("the query of a list no table shows"))?;
        if l.manual.is_some() {
            return Err(unobserved(
                "the query of a list of a catalog with a query of its own changed by a call",
            ));
        }
        let attr = super::dlist::list_attr(&ctx.form_text, name);
        if !attr.table_own {
            return Err(unobserved(
                "the query of a dynamic list without a query of its own changed by a call",
            ));
        }
        let own = super::dlist::with_runtime_text(ex, &attr, Some(v));
        let mut t = super::dlist::main_table(cfg, &l.main)?;
        super::dlist::with_own_query(ex, &mut t, &own)?;
        let known = super::dlist::known_by_query(cfg, &t, wire.known.clone());
        let stored = super::descr::stored_field_map(cfg, ctx.form_guid, name)?.is_some();
        let fields = super::query::list_fields(
            cfg,
            &t,
            &attr,
            &ctx.desc.items,
            &ctx.form_text,
            ctx.form_guid,
            name,
            !ctx.generated,
            &o.rights,
            stored.then_some(known.as_slice()),
        )?;
        renamed = stored.then(|| known.clone());
        if known != wire.known {
            bits |= KNOWN;
            version += 1;
            wire.known = known;
        }
        l.no_auto_fill.set(own.no_auto_fill);
        *l.code_query.borrow_mut() = own.named_query();
        *l.used.borrow_mut() = fields.used;
        *l.hidden.borrow_mut() = fields.hidden;
    }
    if c.source() {
        bits |= COMPOSER;
        version += 4;
        wire.sources += 1;
        let key = source_key(&o.fid, name, wire.sources);
        wire.source = Some(super::session::uuid_of(key.as_bytes()));
    }
    let mut full = String::new();
    super::call::write_synch_dynamic_list(&mut full, ex, cfg, o, name, v, renamed.as_deref())?;
    let parts = parts_of(&full)?;
    if connect || (c.ops.direct > 0 && l.is_some()) {
        bits |= ADDITIONAL;
        version += if connect { 2 } else { c.ops.direct };
    }
    if connect && !parts.data_paths.is_empty() {
        bits |= DATA_PATHS;
        version += 2;
    }
    let mut composer = String::new();
    if c.parts.settings {
        composer.push_str(&super::query::call_settings_part(&full, "settings")?);
    }
    if c.source() {
        let token = wire.source.as_deref().unwrap_or_default();
        composer.push_str(&format!(
            "<source xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" behaviour=\"2\">\
<sourceID xmlns:dl=\"{NS_DL}\" xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>0</dl:kind>\
<dl:formUUID>{}</dl:formUUID><dl:data>{}</dl:data>",
            o.fid,
            super::dlist::source_data(&o.fid, token)
        ));
        if let Some(cache) = parts.cache.filter(|_| way != Way::Light) {
            composer.push_str(&format!(
                "<dl:availableSettingsCache xmlns:mng=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xsi:type=\"mng:DCSAvailableSettingsInfoCache\">{cache}</dl:availableSettingsCache>"
            ));
        }
        composer.push_str("</sourceID></source>");
    }
    if c.parts.user_settings {
        composer.push_str(&super::query::call_settings_part(&full, "userSettings")?);
    }
    if c.parts.fixed_settings {
        let settings = crate::items::list_composer(v)
            .ok_or_else(|| unobserved("a dynamic list without its composer"))?;
        super::query::write_list_fixed_settings(
            &mut composer,
            ex,
            &settings,
            &entry.open_filter,
            read_by_code,
        )?;
    }
    let mut value = format!("<DynamicList xmlns=\"{NS_DL}\" ChangeState=\"{bits}\">");
    if bits & KNOWN != 0 {
        for (n, id) in &wire.known {
            let id = id.to_string();
            super::xml::leaf(&mut value, "UsedField", &[("ID", &id), ("Name", n)], "");
        }
    }
    if bits & DATA_PATHS != 0 {
        value.push_str(&parts.data_paths);
    }
    if composer.is_empty() {
        value.push_str("<SettingsComposer/>");
    } else {
        value.push_str(&format!("<SettingsComposer>{composer}</SettingsComposer>"));
    }
    if bits & ADDITIONAL != 0 {
        value.push_str(&format!(
            "<AdditionalData>{}</AdditionalData>",
            parts.additional
        ));
    }
    wire.version += version;
    value.push_str(&format!(
        "<ChangesVersion>{}</ChangesVersion></DynamicList>",
        wire.version
    ));
    if c.parts.fixed_settings
        && let Some(l) = l
    {
        super::rows::take_fixed_filter(l, &value)?;
    }
    if (c.parts.settings || c.parts.user_settings)
        && let Some(l) = l
    {
        let f = super::query::list_code_filter(ex, v, 0, &[])?;
        super::rows::take_settings_filter(l, f.settings_nodes);
    }
    wire.pending = Some(value);
    Ok(Some(wire))
}

fn portion(
    app: &Application,
    ex: &mut Execution,
    cfg: &Configuration,
    o: &Opened,
    l: &ListRef,
    visible: bool,
    current: Option<&(String, String)>,
) -> Result<String, QueryError> {
    let mut out = String::new();
    if !visible {
        super::dlist::write_dsfd_not_shown(&mut out, l.table);
    } else if let Some(m) = &l.manual {
        if current.is_some() {
            return Err(unobserved(
                "the rows around the current row of a list with a query of its own in a call",
            ));
        }
        let v = o
            .form
            .form
            .attribute(&l.attr)
            .ok_or_else(|| unobserved("a list with a query of its own without its value"))?;
        let form_text = super::descr::form_xml_text(cfg, m.form).unwrap_or_default();
        let items = super::created::with_added_columns(&o.form, &o.spec_items);
        let mut list = super::dlist::manual_list(ex, cfg, &items, &form_text, &l.attr, Some(&v))?;
        list.set_map(
            super::descr::stored_field_map(cfg, m.form, &l.attr)?,
            || {
                Ok(
                    super::dlist::manual_list(ex, cfg, &o.spec_items, &form_text, &l.attr, None)?
                        .ids(),
                )
            },
        )?;
        super::rows::write_dsfd_manual(&mut out, app, ex, &list, l.table, None, None)?;
    } else if current.is_none()
        && l.opened_tree
        && !l.flat_without_owner(cfg, &super::dlist::main_table(cfg, &l.main)?)?
    {
        super::rows::write_dsfd_tree_empty(&mut out, l.table);
    } else {
        let current = current.map(|(t, k)| (t.as_str(), k.as_str()));
        match super::rows::call_dsfd(app, ex, l, &o.fid, current, &o.form, &o.spec_items) {
            Err(QueryError::Rows(why)) => {
                eprintln!(
                    "yellowcode: {}: the first portion of the dynamic list {} is empty in a call, its query failed: {why}",
                    o.form_id, l.attr
                );
                super::query::note_list_without_rows(&o.form_id, &l.attr, &why);
                super::dlist::write_dsfd_not_shown(&mut out, l.table);
            }
            Err(QueryError::Code(e)) => {
                let attr = super::descr::form_xml_text(cfg, l.form)
                    .map(|text| super::dlist::list_attr(&text, &l.attr))
                    .filter(|a| a.table_own);
                let unset = match (attr, o.form.form.attribute(&l.attr)) {
                    (Some(a), Some(v)) => {
                        let a = super::dlist::with_runtime_text(ex, &a, Some(&v));
                        super::dlist::keyless::parameter_not_set(ex, &a, &v)?
                    }
                    _ => false,
                };
                if !unset {
                    return Err(QueryError::Code(e));
                }
                super::dlist::write_dsfd_not_shown(&mut out, l.table);
            }
            other => return other,
        }
    }
    Ok(super::rows::with_ent(&out))
}
