use appobj::Application;
use bsl_vm::{Arg, BslDate, Execution, Value};
use ibschema::Numeric;
use ibschema::fields::FieldValue;
use ibschema::storage::{TableId, TableInfo};
use ibschema::values::{RefId, Uuid16};
use onecd::DateTime;
use std::collections::HashMap;
use std::time::Duration;

use super::wire::esc;
use super::{
    decode_nav_ref_uuid, metadata_link_presentation, random, ref_type_of_nav_path, unescape_xml,
    xml_tag_text,
};

pub(super) const DEFAULT_USER_ID: &str = "071523a4-516f-4fce-ba4b-0d11ab7a1893";

pub(super) const DEFAULT_MAX_COUNT: usize = 400;

const KEPT_ROWS: usize = 399;

const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IncomingItem {
    pub(super) uuid: Option<Uuid16>,
    pub(super) url: String,
    pub(super) date_utc: Option<BslDate>,
    pub(super) ecs_activity: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StoredItem {
    pub(super) url: String,
    pub(super) date: DateTime,
    pub(super) ecs_activity: bool,
}

struct Columns {
    id: usize,
    user_id: usize,
    url: usize,
    date: usize,
    url_hash: usize,
    ecs_activity: Option<usize>,
    field_count: usize,
    separators: Vec<(usize, FieldValue)>,
}

impl Columns {
    fn of(table: &TableInfo) -> Result<Self, String> {
        let at = |name: &str| {
            table
                .field_by_name(name)
                .map(|f| usize::from(f.0))
                .ok_or_else(|| format!("UsersWorkHistory lacks column {name}"))
        };
        Ok(Self {
            id: at("ID")?,
            user_id: at("UserID")?,
            url: at("URL")?,
            date: at("Date")?,
            url_hash: at("URLHash")?,
            ecs_activity: at("ECSActivity").ok(),
            field_count: table.fields.len(),
            separators: Vec::new(),
        })
    }

    fn matches(&self, row: &[FieldValue], want_uuid: Uuid16, want_bytes: &[u8; 16]) -> bool {
        row_matches_user(row, self.user_id, want_uuid, want_bytes)
            && self
                .separators
                .iter()
                .all(|(at, v)| row.get(*at).is_some_and(|c| same_separator(c, v)))
    }
}

fn same_separator(cell: &FieldValue, want: &FieldValue) -> bool {
    match (cell, want) {
        (FieldValue::Number(a), FieldValue::Number(b)) => a.to_string() == b.to_string(),
        (FieldValue::String(a), FieldValue::String(b)) => a.trim_end() == b.trim_end(),
        (a, b) => a == b,
    }
}

fn separator_unused(table: &TableInfo, at: usize, use_on: bool) -> Result<FieldValue, String> {
    let f = table
        .fields
        .get(at)
        .ok_or_else(|| format!("UsersWorkHistory lacks column {at}"))?;
    if f.name.starts_with("DataSeparationUse") {
        return Ok(FieldValue::Bool(use_on));
    }
    let cols: Vec<_> = table
        .columns
        .get(f.columns.clone())
        .unwrap_or_default()
        .iter()
        .map(ibschema::fields::empty_value)
        .collect();
    let id = u16::try_from(at).map_err(|_| "UsersWorkHistory: column number".to_owned())?;
    ibschema::fields::decode(table, ibschema::storage::FieldId(id), &cols)
        .map_err(|e| format!("UsersWorkHistory: the empty value of {}: {e:?}", f.name))
}

pub(super) fn url_hash(url: &str) -> u32 {
    let mut h: u32 = 0;
    for cu in url.encode_utf16() {
        h = h.wrapping_mul(37).wrapping_add(u32::from(cu));
    }
    h
}

pub(super) fn parse_non_nil_uuid(s: &str) -> Option<Uuid16> {
    let g = Uuid16::parse(s.trim())?;
    (g != Uuid16::NIL).then_some(g)
}

pub(super) fn default_user_uuid() -> Uuid16 {
    Uuid16::parse(DEFAULT_USER_ID).unwrap_or(Uuid16::NIL)
}

pub(super) fn parse_iso_datetime(raw: &str) -> Option<BslDate> {
    let s = raw.trim();
    let (date_part, time_part) = s.split_once('T')?;
    let mut dp = date_part.split('-');
    let year: u16 = dp.next()?.parse().ok()?;
    let month: u8 = dp.next()?.parse().ok()?;
    let day: u8 = dp.next()?.parse().ok()?;
    if dp.next().is_some() {
        return None;
    }
    let time_core = time_part
        .trim_end_matches('Z')
        .split('.')
        .next()
        .unwrap_or(time_part);
    let mut tp = time_core.split(':');
    let hour: u8 = tp.next()?.parse().ok()?;
    let minute: u8 = tp.next()?.parse().ok()?;
    let second: u8 = tp.next()?.parse().ok()?;
    if tp.next().is_some() {
        return None;
    }
    if year <= 1 && month <= 1 && day <= 1 && hour == 0 && minute == 0 && second == 0 {
        return Some(BslDate::EMPTY);
    }
    BslDate::from_parts(
        u32::from(year),
        u32::from(month),
        u32::from(day),
        u32::from(hour),
        u32::from(minute),
        u32::from(second),
    )
}

pub(super) fn format_datetime(dt: DateTime) -> String {
    if dt.year == 0 {
        "0001-01-01T00:00:00".to_owned()
    } else {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second
        )
    }
}

fn bsl_to_datetime(d: BslDate) -> DateTime {
    if d == BslDate::EMPTY {
        return DateTime::EMPTY;
    }
    let p = d.parts();
    DateTime {
        year: u16::try_from(p.year).unwrap_or(0),
        month: u8::try_from(p.month).unwrap_or(0),
        day: u8::try_from(p.day).unwrap_or(0),
        hour: u8::try_from(p.hour).unwrap_or(0),
        minute: u8::try_from(p.minute).unwrap_or(0),
        second: u8::try_from(p.second).unwrap_or(0),
    }
}

fn datetime_key(dt: DateTime) -> (u16, u8, u8, u8, u8, u8) {
    (dt.year, dt.month, dt.day, dt.hour, dt.minute, dt.second)
}

fn calendar_day(dt: DateTime) -> (u16, u8, u8) {
    (dt.year, dt.month, dt.day)
}

fn parse_bool_tag(chunk: &str, tag: &str) -> bool {
    xml_tag_text(chunk, tag)
        .map(str::trim)
        .is_some_and(|v| v.eq_ignore_ascii_case("true") || v == "1")
}

fn parse_item_chunk(chunk: &str) -> Option<IncomingItem> {
    let url = xml_tag_text(chunk, "url")
        .map(|s| unescape_xml(s.trim()))
        .unwrap_or_default();
    if url.is_empty() {
        return None;
    }
    let uuid = xml_tag_text(chunk, "uuid").and_then(|s| parse_non_nil_uuid(&unescape_xml(s)));
    let date_utc = xml_tag_text(chunk, "date").and_then(|s| parse_iso_datetime(&unescape_xml(s)));
    let ecs_activity = parse_bool_tag(chunk, "ecsActivity");
    Some(IncomingItem {
        uuid,
        url,
        date_utc,
        ecs_activity,
    })
}

pub(super) fn parse_add_items(body: &[u8]) -> Vec<IncomingItem> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for chunk in text.split("<item>").skip(1) {
        let Some(item) = chunk.split("</item>").next() else {
            continue;
        };
        if let Some(parsed) = parse_item_chunk(item) {
            out.push(parsed);
        }
    }
    out
}

pub(super) fn parse_add_single(body: &[u8]) -> Option<IncomingItem> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return None;
    }
    if let Some((_, rest)) = text.split_once("<item>")
        && let Some((inner, _)) = rest.split_once("</item>")
    {
        return parse_item_chunk(inner);
    }
    parse_item_chunk(text)
}

pub(super) fn parse_get_request(body: &[u8]) -> (usize, Option<Uuid16>) {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').trim();
    let max_count = match xml_tag_text(text, "maxcount").and_then(|t| t.trim().parse::<i64>().ok())
    {
        Some(n) if n < 0 => 1,
        Some(0) | None => DEFAULT_MAX_COUNT,
        Some(n) => usize::try_from(n).unwrap_or(DEFAULT_MAX_COUNT),
    };
    let uuid = xml_tag_text(text, "uuid").and_then(|s| parse_non_nil_uuid(&unescape_xml(s)));
    (max_count, uuid)
}

pub(super) fn utc_to_server_local(ex: &mut Execution, utc: BslDate) -> BslDate {
    let tz = ex.env().time_zone().to_owned();
    let mut args = [
        Arg::Val(Value::Date(utc)),
        Arg::Val(Value::from(tz.as_str())),
    ];
    match ex.call_global("МестноеВремя", &mut args) {
        Ok(Value::Date(d)) => d,
        _ => utc,
    }
}

pub(super) fn resolve_item_date(ex: &mut Execution, date_utc: Option<BslDate>) -> DateTime {
    let local = match date_utc {
        Some(d) => {
            let converted = utc_to_server_local(ex, d);
            if converted == BslDate::EMPTY {
                bsl_stdlib::server_local_now(ex.env())
            } else {
                converted
            }
        }
        None => bsl_stdlib::server_local_now(ex.env()),
    };
    bsl_to_datetime(local)
}

fn history_table(app: &Application) -> Result<Option<(TableId, TableInfo, Columns)>, String> {
    let storage = app.store().storage();
    let Some(id) = storage.table_by_name("UsersWorkHistory") else {
        return Ok(None);
    };
    let table = storage.table(id).clone();
    let mut cols = Columns::of(&table)?;
    let options = app.options();
    let cond_off = options.data_area.is_some() && options.separator_params_fixed;
    let known = [
        Some(cols.id),
        Some(cols.user_id),
        Some(cols.url),
        Some(cols.date),
        Some(cols.url_hash),
        cols.ecs_activity,
    ];
    for at in (0..table.fields.len()).filter(|at| {
        !known.contains(&Some(*at))
            && !table
                .fields
                .get(*at)
                .is_some_and(ibschema::fields::is_version)
    }) {
        cols.separators
            .push((at, separator_unused(&table, at, cond_off)?));
    }
    if !cols.separators.is_empty() && app.options().data_area.is_some() && !cond_off {
        return Err("история работы пользователя в области данных".to_owned());
    }
    Ok(Some((id, table, cols)))
}

fn new_row_id() -> Result<Uuid16, String> {
    let mut b = random::<16>().map_err(|_| "no random source".to_owned())?;
    if let Some(x) = b.get_mut(6) {
        *x = (*x & 0x0f) | 0x40;
    }
    if let Some(x) = b.get_mut(8) {
        *x = (*x & 0x3f) | 0x80;
    }
    Ok(Uuid16::from_bytes(b))
}

fn cuts_now() -> Result<bool, String> {
    let b = random::<4>().map_err(|_| "no random source".to_owned())?;
    Ok(u32::from_le_bytes(b) % 20 == 0)
}

fn row_matches_user(
    row: &[FieldValue],
    user_col: usize,
    want_uuid: Uuid16,
    want_bytes: &[u8; 16],
) -> bool {
    match row.get(user_col) {
        Some(FieldValue::Uuid(u)) => *u == want_uuid,
        Some(FieldValue::Binary(b)) => b.as_slice() == want_bytes.as_slice(),
        _ => false,
    }
}

fn row_url(row: &[FieldValue], col: usize) -> &str {
    match row.get(col) {
        Some(FieldValue::String(s)) => s.as_str(),
        _ => "",
    }
}

fn row_date(row: &[FieldValue], col: usize) -> DateTime {
    match row.get(col) {
        Some(FieldValue::Date(d)) => *d,
        _ => DateTime::EMPTY,
    }
}

fn row_ecs(row: &[FieldValue], col: Option<usize>) -> bool {
    match col.and_then(|c| row.get(c)) {
        Some(FieldValue::Bool(b)) => *b,
        _ => false,
    }
}

fn row_hash_eq(row: &[FieldValue], col: usize, want: u32) -> bool {
    match row.get(col) {
        Some(FieldValue::Number(n)) => n.to_string() == want.to_string(),
        _ => false,
    }
}

pub(super) fn write_items(
    app: &Application,
    user_id: Uuid16,
    items: &[(String, DateTime, bool)],
) -> Result<(), String> {
    if items.is_empty() || app.options().read_only_scope.is_some() {
        return Ok(());
    }
    let Some((id, _, cols)) = history_table(app)? else {
        return Ok(());
    };
    let user_bytes = RefId::from_uuid(user_id).0;
    let mut w = app
        .store()
        .write(WRITE_TIMEOUT)
        .map_err(|e| format!("{e:?}"))?;

    let mut existing: Vec<(ibschema::store::RowHandle, Vec<FieldValue>)> = Vec::new();
    for entry in w.scan(id).map_err(|e| format!("{e:?}"))? {
        let (handle, row) = entry.map_err(|e| format!("{e:?}"))?;
        if cols.matches(&row, user_id, &user_bytes) {
            existing.push((handle, row));
        }
    }

    let mut to_insert: Vec<(String, DateTime, bool)> = Vec::new();
    for (url, dt, ecs) in items {
        let hash = url_hash(url);
        let day = calendar_day(*dt);
        let url_low = url.to_lowercase();
        let mut matched_any = false;
        for (handle, row) in &mut existing {
            if calendar_day(row_date(row, cols.date)) == day
                && row_hash_eq(row, cols.url_hash, hash)
                && row_url(row, cols.url).to_lowercase() == url_low
            {
                if let Some(slot) = row.get_mut(cols.date) {
                    *slot = FieldValue::Date(*dt);
                }
                if *ecs
                    && let Some(ec) = cols.ecs_activity
                    && let Some(slot) = row.get_mut(ec)
                {
                    *slot = FieldValue::Bool(true);
                }
                w.update(id, *handle, row).map_err(|e| format!("{e:?}"))?;
                matched_any = true;
            }
        }
        if !matched_any {
            if let Some(prev) = to_insert
                .iter_mut()
                .find(|(u, d, _)| calendar_day(*d) == day && u.to_lowercase() == url_low)
            {
                prev.1 = *dt;
                prev.2 |= *ecs;
            } else {
                to_insert.push((url.clone(), *dt, *ecs));
            }
        }
    }

    if existing.len() > KEPT_ROWS && cuts_now()? {
        existing.sort_by_key(|(_, r)| datetime_key(row_date(r, cols.date)));
        let surplus = existing.len().saturating_sub(KEPT_ROWS);
        for (handle, _) in existing.iter().take(surplus) {
            w.delete(id, *handle).map_err(|e| format!("{e:?}"))?;
        }
    }

    for (url, dt, ecs) in to_insert {
        let mut row = vec![FieldValue::Null; cols.field_count];
        for (at, v) in &cols.separators {
            if let Some(slot) = row.get_mut(*at) {
                *slot = v.clone();
            }
        }
        if let Some(slot) = row.get_mut(cols.id) {
            *slot = FieldValue::Uuid(new_row_id()?);
        }
        if let Some(slot) = row.get_mut(cols.user_id) {
            *slot = FieldValue::Uuid(user_id);
        }
        if let Some(slot) = row.get_mut(cols.url) {
            *slot = FieldValue::String(url.clone());
        }
        if let Some(slot) = row.get_mut(cols.date) {
            *slot = FieldValue::Date(dt);
        }
        if let Some(slot) = row.get_mut(cols.url_hash) {
            *slot = FieldValue::Number(Numeric::from_i64(i64::from(url_hash(&url))));
        }
        if let Some(ec) = cols.ecs_activity
            && let Some(slot) = row.get_mut(ec)
        {
            *slot = FieldValue::Bool(ecs);
        }
        w.insert(id, &row).map_err(|e| format!("{e:?}"))?;
    }

    w.commit().map_err(|e| format!("{e:?}"))?;
    Ok(())
}

pub(super) fn read_items(
    app: &Application,
    user_id: Uuid16,
    max_count: usize,
) -> Result<Vec<StoredItem>, String> {
    if max_count == 0 {
        return Ok(Vec::new());
    }
    let Some((id, _, cols)) = history_table(app)? else {
        return Ok(Vec::new());
    };
    let user_bytes = RefId::from_uuid(user_id).0;
    let txn = app.store().read().map_err(|e| format!("{e:?}"))?;
    let mut rows: Vec<StoredItem> = Vec::new();
    for entry in txn.scan(id).map_err(|e| format!("{e:?}"))? {
        let (_, row) = entry.map_err(|e| format!("{e:?}"))?;
        if !cols.matches(&row, user_id, &user_bytes) {
            continue;
        }
        rows.push(StoredItem {
            url: row_url(&row, cols.url).to_owned(),
            date: row_date(&row, cols.date),
            ecs_activity: row_ecs(&row, cols.ecs_activity),
        });
    }
    rows.sort_by_key(|a| std::cmp::Reverse(datetime_key(a.date)));

    let mut out: Vec<StoredItem> = Vec::new();
    let mut cur_day: Option<(u16, u8, u8)> = None;
    let mut seen_today: HashMap<String, usize> = HashMap::new();
    for item in rows {
        let day = calendar_day(item.date);
        if cur_day != Some(day) {
            cur_day = Some(day);
            seen_today.clear();
        }
        if let Some(&idx) = seen_today.get(&item.url) {
            if let Some(prev) = out.get_mut(idx) {
                prev.ecs_activity |= item.ecs_activity;
            }
        } else {
            let idx = out.len();
            seen_today.insert(item.url.clone(), idx);
            out.push(item);
            if out.len() >= max_count {
                break;
            }
        }
    }
    Ok(out)
}

pub(super) fn clear_user(app: &Application, user_id: Uuid16) -> Result<(), String> {
    if app.options().read_only_scope.is_some() {
        return Ok(());
    }
    let Some((id, _, cols)) = history_table(app)? else {
        return Ok(());
    };
    let user_bytes = RefId::from_uuid(user_id).0;
    let mut w = app
        .store()
        .write(WRITE_TIMEOUT)
        .map_err(|e| format!("{e:?}"))?;
    let mut handles = Vec::new();
    for entry in w.scan(id).map_err(|e| format!("{e:?}"))? {
        let (handle, row) = entry.map_err(|e| format!("{e:?}"))?;
        if cols.matches(&row, user_id, &user_bytes) {
            handles.push(handle);
        }
    }
    for h in handles {
        w.delete(id, h).map_err(|e| format!("{e:?}"))?;
    }
    w.commit().map_err(|e| format!("{e:?}"))?;
    Ok(())
}

pub(super) fn clear_all(app: &Application) -> Result<(), String> {
    if app.options().read_only_scope.is_some() {
        return Ok(());
    }
    let Some((id, _, _)) = history_table(app)? else {
        return Ok(());
    };
    let mut w = app
        .store()
        .write(WRITE_TIMEOUT)
        .map_err(|e| format!("{e:?}"))?;
    let mut handles = Vec::new();
    for entry in w.scan(id).map_err(|e| format!("{e:?}"))? {
        let (handle, _) = entry.map_err(|e| format!("{e:?}"))?;
        handles.push(handle);
    }
    for h in handles {
        w.delete(id, h).map_err(|e| format!("{e:?}"))?;
    }
    w.commit().map_err(|e| format!("{e:?}"))?;
    Ok(())
}

pub(super) fn resolve_presentations(
    config: &md_model::Configuration,
    items: &[StoredItem],
    ex: Option<&mut Execution>,
) -> Vec<Option<String>> {
    let mut out: Vec<Option<String>> = vec![None; items.len()];
    let mut data_refs: Vec<(usize, String, String)> = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        if item.url.is_empty() {
            continue;
        }
        if let Some(rest) = item.url.strip_prefix("e1cib/list/") {
            if let Some(pres) = metadata_link_presentation(config, rest, true)
                && let Some(slot) = out.get_mut(idx)
            {
                *slot = Some(pres);
            }
        } else if let Some(rest) = item.url.strip_prefix("e1cib/app/") {
            let obj_path = rest.split('.').take(2).collect::<Vec<_>>().join(".");
            if let Some(pres) = metadata_link_presentation(config, &obj_path, false)
                && let Some(slot) = out.get_mut(idx)
            {
                *slot = Some(pres);
            }
        } else if let Some(rest) = item.url.strip_prefix("e1cib/data/") {
            if let Some((obj_path, query)) = rest.split_once('?')
                && let Some(hex) = query.strip_prefix("ref=")
                && let Some(uuid) = decode_nav_ref_uuid(hex)
                && let Some(ref_type) = ref_type_of_nav_path(obj_path)
            {
                data_refs.push((idx, ref_type, uuid));
            }
        } else if (item.url.starts_with("e1cib/tempstorage/")
            || item.url.starts_with("e1cib/system/")
            || item.url.starts_with("e1cib/metadata/")
            || item.url.starts_with("e1cib/formpict/")
            || item.url.contains("://")
            || item.url.starts_with("mailto:"))
            && let Some(slot) = out.get_mut(idx)
        {
            *slot = Some(item.url.clone());
        }
    }
    if !data_refs.is_empty()
        && let Some(ex) = ex
    {
        for (idx, ref_type, uuid) in &data_refs {
            if let Some(t) = ex.runtime().types().by_name(ref_type)
                && let Ok(r) = bsl_stdlib::from_xml_string(ex, t, uuid)
                && let Ok(p) = ex.present(&r)
            {
                let s = p.to_string_lossy();
                if !s.is_empty()
                    && let Some(slot) = out.get_mut(*idx)
                {
                    *slot = Some(s);
                }
            }
        }
    }
    out
}

pub(super) fn format_get_response(
    head: &str,
    user_id: Uuid16,
    items: &[StoredItem],
    presentations: &[Option<String>],
) -> Option<String> {
    let user_str = user_id.to_string();
    let mut body = String::new();
    for (item, pres) in items.iter().zip(presentations.iter()) {
        let Some(pres) = pres else {
            continue;
        };
        body.push_str(&format!(
            "<item><uuid>{}</uuid><url>{}</url><date>{}</date><presentation>{}</presentation>",
            esc(&user_str),
            esc(&item.url),
            esc(&format_datetime(item.date)),
            esc(pres),
        ));
        if item.ecs_activity {
            body.push_str("<ecsActivity>true</ecsActivity>");
        }
        body.push_str("</item>");
    }
    if body.is_empty() {
        return None;
    }
    Some(format!(
        "{head}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{body}</response>"
    ))
}
