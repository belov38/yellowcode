use md_xmlout::codec::parts::misc::*;

use super::{
    Aggregate, AggregatePeriodicity, AggregateUse, ContentItem, MiscSource, R, Schedule, Style,
    count, fetch, fetch_brace, find_mut, miss, plain_path,
};
use crate::entries::EntryData;
use crate::load::LoadCtx;
use crate::{Configuration, MdKind, MdObject, MdRef, Result};
use brace::{Guid, Node};

fn num(s: &str) -> i64 {
    s.trim().parse().unwrap_or(0)
}

fn nums(v: &[String]) -> Vec<i64> {
    v.iter().filter_map(|s| s.trim().parse().ok()).collect()
}

fn typed_schedule(p: &Parsed, source: &Node) -> Schedule {
    let a = &p.attrs;
    let detailed = p
        .detailed
        .iter()
        .zip(&p.det_src)
        .map(|(d, n)| typed_schedule(d, n))
        .collect();
    Schedule {
        begin_date: a[0].clone(),
        end_date: a[1].clone(),
        begin_time: a[2].clone(),
        end_time: a[3].clone(),
        completion_time: a[4].clone(),
        completion_interval: num(&a[5]),
        repeat_period_in_day: num(&a[6]),
        repeat_pause: num(&a[7]),
        week_days: nums(&p.week_days),
        week_day_in_month: num(&a[8]),
        day_in_month: num(&a[9]),
        months: nums(&p.months),
        weeks_period: num(&a[10]),
        days_repeat_period: num(&a[11]),
        detailed,
        source: MiscSource::native(source.clone()),
    }
}

fn last_guid(s: &str) -> Option<Guid> {
    let b = s.as_bytes();
    (0..b.len().saturating_sub(35))
        .rev()
        .find_map(|i| s.get(i..i + 36).and_then(Guid::parse))
}

pub(crate) fn parse_aggregates(dims_of_register: &[Guid], t: &Node) -> R<Vec<Aggregate>> {
    let l = t.as_list().ok_or("shape")?;
    if atext(l, 0)? != "0" {
        return Err("version");
    }
    let body = at(l, 1)?.as_list().ok_or("shape")?;
    let cols = at(body, 1)?.as_list().ok_or("shape")?;
    let ncols = count(at(cols, 0)?)?;
    if ncols < 3 {
        return Err("columns");
    }
    let mut dims = Vec::new();
    for k in 3..ncols {
        let col = at(cols, k + 1)?.as_list().ok_or("column")?;
        let dim = last_guid(atext(col, 1)?).ok_or("column")?;
        if !dims_of_register.contains(&dim) {
            return Err("dimension");
        }
        dims.push(dim);
    }
    let table = at(body, 2)?.as_list().ok_or("shape")?;
    if count(at(table, 1)?)? != ncols {
        return Err("columns");
    }
    for k in 0..ncols {
        let (a, b) = (atext(table, 2 + 2 * k)?, atext(table, 3 + 2 * k)?);
        if a != b || count(at(table, 2 + 2 * k)?)? != k {
            return Err("column order");
        }
    }
    let rows = at(table, 2 + 2 * ncols)?.as_list().ok_or("rows")?;
    let n = count(at(rows, 1)?)?;
    let value = |row: &[Node], k: usize| -> R<String> {
        let v = at(row, 3 + k)?.as_list().ok_or("value")?;
        Ok(atext(v, 1)?.to_owned())
    };
    let mut out = Vec::new();
    for r in 0..n {
        let row = at(rows, 2 + r)?.as_list().ok_or("row")?;
        let id_node = at(row, 3)?.as_list().ok_or("row")?;
        let id = at(id_node, 2)?
            .as_list()
            .and_then(|x| x.get(1))
            .and_then(|x| x.text())
            .and_then(Guid::parse)
            .ok_or("aggregate")?;
        let use_ = match value(row, 1)?.as_str() {
            "0" => AggregateUse::Auto,
            "1" => AggregateUse::Always,
            _ => return Err("use"),
        };
        let periodicity =
            AggregatePeriodicity::from_code(num(&value(row, 2)?)).ok_or("periodicity")?;
        let mut dimensions = Vec::new();
        for (k, d) in dims.iter().enumerate() {
            match value(row, 3 + k)?.as_str() {
                "1" => dimensions.push(*d),
                "0" => {}
                _ => return Err("dimension flag"),
            }
        }
        dimensions.sort_by_key(|d| dims_of_register.iter().position(|x| x == d));
        out.push(Aggregate {
            id,
            use_,
            periodicity,
            dimensions,
        });
    }
    Ok(out)
}

pub(crate) fn parse_content(cfg: &Configuration, t: &Node) -> R<Vec<ContentItem>> {
    parse_content_stream(cfg, t).map(|(items, _)| items)
}

fn parse_content_stream(cfg: &Configuration, t: &Node) -> R<(Vec<ContentItem>, Vec<u32>)> {
    let l = t.as_list().ok_or("shape")?;
    let tail_allowed = match atext(l, 0)? {
        "2" => true,
        "1" => false,
        _ => return Err("version"),
    };
    let n = count(at(l, 1)?)?;
    let mut raw = Vec::new();
    for k in 0..n {
        let i = k
            .checked_mul(2)
            .and_then(|i| i.checked_add(2))
            .ok_or("number")?;
        raw.push((atext(l, i)?, atext(l, i + 1)?, k));
    }
    raw.sort();
    let mut stream = vec![0u32; n];
    let mut items = Vec::new();
    for (pos, (u, ar, k)) in raw.into_iter().enumerate() {
        *stream.get_mut(k).ok_or("number")? = u32::try_from(pos).map_err(|_| "number")?;
        let id = Guid::parse(u).ok_or("object")?;
        let name = cfg.full_name(id).ok_or("object")?;
        let auto_record = match ar {
            "1" => true,
            "0" => false,
            _ => return Err("auto_record"),
        };
        items.push(ContentItem {
            object: MdRef {
                id: Some(id),
                name: name.to_string(),
            },
            auto_record,
        });
    }
    let end = 2 + 2 * n;
    match l.get(end..).unwrap_or_default() {
        [] => {}
        [x] if tail_allowed && x.text() == Some("0") => {}
        _ => return Err("tail"),
    }
    Ok((items, stream))
}

fn plain_bytes(cx: &LoadCtx, name: &str) -> Result<Option<R<Vec<u8>>>> {
    Ok(match fetch(cx, name)?.as_deref() {
        None => None,
        Some(EntryData::Nested(_)) => Some(Err("container")),
        Some(_) => cx.entries.raw(name)?.map(|bytes| Ok(bytes.to_vec())),
    })
}

fn ids_of(cfg: &Configuration, kind: MdKind) -> Vec<Guid> {
    cfg.of_kind(kind).map(|o| o.id).collect()
}

fn all_ids(objs: &[MdObject], out: &mut Vec<(MdKind, Guid)>) {
    for o in objs {
        out.push((o.kind, o.id));
        all_ids(&o.subsystems, out);
    }
}

pub(crate) fn load(cx: &LoadCtx, cfg: &mut Configuration) -> Result<()> {
    for id in ids_of(cfg, MdKind::ScheduledJob) {
        let Some(node) = fetch_brace(cx, cfg, &format!("{id}.0"), &["misc", "sched"])? else {
            continue;
        };
        match parse_root(&node) {
            Ok(p) => {
                if let Some(o) = find_mut(&mut cfg.objects, id) {
                    o.parts.schedule = Some(typed_schedule(&p, &node));
                }
            }
            Err(why) => miss(cfg, &["misc", "sched", why]),
        }
    }
    for id in ids_of(cfg, MdKind::AccumulationRegister) {
        let Some(node) = fetch_brace(cx, cfg, &format!("{id}.3"), &["misc", "aggregates"])? else {
            continue;
        };
        let parsed =
            cfg.objects.iter().find(|o| o.id == id).map(|o| {
                parse_aggregates(&o.dimensions().map(|d| d.id).collect::<Vec<_>>(), &node)
            });
        match parsed {
            Some(Ok(list)) => {
                if let Some(o) = find_mut(&mut cfg.objects, id) {
                    o.parts.aggregates = Some(list);
                }
            }
            Some(Err(why)) => miss(cfg, &["misc", "aggregates", why]),
            None => {}
        }
    }
    let owners: Vec<(Guid, &str)> = cfg
        .objects
        .iter()
        .filter_map(|o| {
            Some((
                o.id,
                md_xmlout::codec::parts::additional_indexes::entry_suffix(o.kind)?,
            ))
        })
        .collect();
    for (id, suffix) in owners {
        let what = ["misc", "additional_indexes"];
        let Some(node) = fetch_brace(cx, cfg, &format!("{id}.{suffix}"), &what)? else {
            continue;
        };
        let parsed = cfg
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| super::parse_additional_indexes(o, &node));
        match parsed {
            Some(Ok(list)) => {
                if let Some(o) = find_mut(&mut cfg.objects, id) {
                    o.parts.additional_indexes = Some(list);
                }
            }
            Some(Err(why)) => miss(cfg, &["misc", "additional_indexes", why]),
            None => {}
        }
    }
    for id in ids_of(cfg, MdKind::ExchangePlan) {
        let Some(node) = fetch_brace(cx, cfg, &format!("{id}.1"), &["misc", "content"])? else {
            continue;
        };
        match parse_content_stream(cfg, &node) {
            Ok((items, stream)) => {
                if let Some(o) = find_mut(&mut cfg.objects, id) {
                    o.parts.exchange_content = Some(items);
                    o.parts.exchange_content_stream = Some(stream);
                }
            }
            Err(why) => miss(cfg, &["misc", "content", why]),
        }
    }
    for id in ids_of(cfg, MdKind::Style) {
        let Some(node) = fetch_brace(cx, cfg, &format!("{id}.0"), &["misc", "style"])? else {
            continue;
        };
        match convert_style(&node) {
            Ok(_) => {
                if let Some(o) = find_mut(&mut cfg.objects, id) {
                    o.parts.style = Some(Style {
                        source: MiscSource::native(node),
                    });
                }
            }
            Err(why) => miss(cfg, &["misc", "style", why]),
        }
    }
    let mut all = Vec::new();
    all_ids(&cfg.objects, &mut all);
    for (kind, id) in all {
        match kind {
            MdKind::WSReference => load_ws(cx, cfg, id)?,
            MdKind::XDTOPackage => match plain_bytes(cx, &format!("{id}.0"))? {
                Some(Ok(b)) => {
                    if let Some(o) = find_mut(&mut cfg.objects, id) {
                        o.parts.xdto_package = Some(b);
                    }
                }
                Some(Err(why)) => miss(cfg, &["misc", "xdto", why]),
                None => {}
            },
            _ => load_modules(cx, cfg, kind, id)?,
        }
    }
    let h = cfg.header_id;
    for (suffix, file) in [
        ("4", "ParentConfigurations.bin"),
        ("10", "MobileClientSignature.bin"),
    ] {
        match plain_bytes(cx, &format!("{h}.{suffix}"))? {
            Some(Ok(b)) => cfg.parts.binaries.push((file.to_string(), b)),
            Some(Err(why)) => miss(cfg, &["misc", "config_bin", why]),
            None => {}
        }
    }
    Ok(())
}

fn load_modules(cx: &LoadCtx, cfg: &mut Configuration, kind: MdKind, id: Guid) -> Result<()> {
    let mods = cx.schema.modules(kind.as_str());
    let mut want: Vec<(String, String)> = Vec::new();
    for (suffix, file) in mods {
        let name = format!("{id}.{suffix}");
        let Some(d) = fetch(cx, &name)? else { continue };
        let EntryData::Nested(items) = &*d else {
            continue;
        };
        if items.iter().any(|(n, _)| n == "text") || !items.iter().any(|(n, _)| n == "image") {
            continue;
        }
        let bin = format!("{}.bin", file.strip_suffix(".bsl").unwrap_or(file));
        want.push((name, bin));
    }
    want.sort();
    for (name, bin) in want {
        if let Some(b) = cx.entries.raw(&name)?
            && let Some(o) = find_mut(&mut cfg.objects, id)
        {
            o.parts.binary_modules.push((bin, b.to_vec()));
        }
    }
    Ok(())
}

fn load_ws(cx: &LoadCtx, cfg: &mut Configuration, id: Guid) -> Result<()> {
    let Some(d) = fetch(cx, &format!("{id}.0"))? else {
        return Ok(());
    };
    let EntryData::Nested(items) = &*d else {
        return Ok(());
    };
    let mut sorted: Vec<&(String, Vec<u8>)> = items.iter().collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut keyed: Vec<(String, Vec<u8>)> = Vec::with_capacity(sorted.len());
    for (n, data) in sorted {
        if n == "0.wsdl" {
            let mut b = Vec::new();
            if !data.starts_with(b"\xef\xbb\xbf") {
                b.extend_from_slice(b"\xef\xbb\xbf");
            }
            b.extend_from_slice(data);
            keyed.push(("WSDefinition.xml".to_string(), b));
        } else if plain_path(n) {
            keyed.push((n.clone(), data.clone()));
        } else {
            miss(cfg, &["misc", "ws", "path"]);
        }
    }
    if let Some(o) = find_mut(&mut cfg.objects, id) {
        o.parts.ws_definition = keyed;
    }
    Ok(())
}
