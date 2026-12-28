use super::{
    ObjectRights, Restriction, Right, RightTarget, RightValue, Rights, fetch, int, miss, slice,
    uint,
};
use crate::entries::EntryData;
use crate::load::LoadCtx;
use crate::{Configuration, MdKind, Result};
use brace::{Guid, Node};
use mdschema::Schema;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Miss {
    Unresolved,
    UnknownRight(String),
    UnresolvedField,
    Malformed,
}

const NOT_BRACE: &str = "rights:not_brace";

pub(crate) const STANDARD_SECTION: &str = "28db313d-dbc2-4b83-8c4a-d2aeee708062";

impl Miss {
    fn key(&self) -> String {
        match self {
            Miss::Unresolved => "rights:unresolved_object".into(),
            Miss::UnknownRight(g) => format!("rights:unknown_right:{g}"),
            Miss::UnresolvedField => "rights:unresolved_field".into(),
            Miss::Malformed => "rights:malformed".into(),
        }
    }
}

type Decoded<T> = std::result::Result<T, Miss>;

fn object_id(objref: Option<&Node>) -> Option<Guid> {
    objref?.at(1)?.text().and_then(Guid::parse)
}

pub(crate) fn unresolved_ids(tree: &Node, known: impl Fn(Guid) -> bool) -> Vec<Guid> {
    let mut out = Vec::new();
    let Some(objects) = tree.at(1).and_then(Node::as_list) else {
        return out;
    };
    for object in objects.iter().skip(1) {
        if let Some(id) = object_id(object.at(0))
            && !known(id)
            && !out.contains(&id)
        {
            out.push(id);
        }
    }
    out
}

fn is_header(bytes: &[u8], at: usize, len: usize) -> bool {
    let named = bytes
        .get(at + len..)
        .and_then(|b| b.strip_prefix(b"}"))
        .map(<[u8]>::trim_ascii_start)
        .and_then(|b| b.strip_prefix(b","))
        .is_some_and(|b| b.trim_ascii_start().starts_with(b"\""));
    named || bytes.get(..at).is_some_and(|b| b.ends_with(b"{1,0,"))
}

pub(crate) fn defined(bytes: &[u8], ids: &[Guid]) -> Vec<Guid> {
    ids.iter()
        .copied()
        .filter(|id| {
            let lower = id.to_string();
            let upper = lower.to_ascii_uppercase();
            *id != Guid::NIL
                && [lower, upper].iter().any(|t| {
                    memchr::memmem::find_iter(bytes, t.as_bytes())
                        .any(|at| is_header(bytes, at, t.len()))
                })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum VendorEntries {
    Named(Vec<String>),
    Shaped(String),
}

impl VendorEntries {
    pub(crate) fn of(cfg_id: Guid, parents: Option<&[u8]>) -> Self {
        match parents.and_then(parent_guids) {
            Some(guids) => {
                VendorEntries::Named(guids.iter().map(|g| format!("{cfg_id}.{g}")).collect())
            }
            None => VendorEntries::Shaped(format!("{cfg_id}.")),
        }
    }

    pub(crate) fn contains(&self, name: &str) -> bool {
        match self {
            VendorEntries::Named(names) => names.iter().any(|n| n == name),
            VendorEntries::Shaped(prefix) => name
                .strip_prefix(prefix.as_str())
                .is_some_and(|rest| Guid::parse(rest).is_some()),
        }
    }
}

fn parent_guids(bytes: &[u8]) -> Option<Vec<Guid>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let head = String::from_utf8_lossy(bytes.get(..bytes.len().min(256))?);
    let mut fields = head
        .trim_start()
        .strip_prefix('{')?
        .split(',')
        .map(str::trim);
    if fields.next()? != "6" {
        return None;
    }
    fields.next()?;
    match fields.next()?.parse::<u32>().ok()? {
        0 => Some(Vec::new()),
        1 => Some(vec![Guid::parse(fields.next()?)?]),
        _ => None,
    }
}

pub(crate) fn defined_in<'n, B, E>(
    names: impl IntoIterator<Item = &'n str>,
    skip: impl Fn(&str) -> bool,
    vendor: &VendorEntries,
    ids: &[Guid],
    mut raw: impl FnMut(&str) -> std::result::Result<Option<B>, E>,
) -> std::result::Result<HashSet<Guid>, E>
where
    B: std::ops::Deref<Target = Vec<u8>>,
{
    let mut seen = HashSet::new();
    if ids.is_empty() {
        return Ok(seen);
    }
    for name in names {
        if skip(name) || vendor.contains(name) {
            continue;
        }
        seen.extend(Guid::parse(name).filter(|id| ids.contains(id)));
        if let Some(bytes) = raw(name)? {
            seen.extend(defined(&bytes, ids));
        }
        if seen.len() == ids.len() {
            break;
        }
    }
    Ok(seen)
}

fn list(n: Option<&Node>) -> Decoded<&[Node]> {
    n.and_then(Node::as_list).ok_or(Miss::Malformed)
}

fn counted<'a>(l: &'a [Node], from: usize, count: Option<&Node>) -> Decoded<&'a [Node]> {
    let n = count.and_then(uint).ok_or(Miss::Malformed)?;
    Ok(slice(l, from, n))
}

fn bool3(n: Option<&Node>) -> Decoded<bool> {
    match n.and_then(Node::text) {
        Some("1") => Ok(true),
        Some("-1" | "4294967295" | "0") => Ok(false),
        _ => Err(Miss::Malformed),
    }
}

fn brace_text(n: Option<&Node>) -> Decoded<String> {
    Ok(n.and_then(Node::text)
        .ok_or(Miss::Malformed)?
        .replace("\r\n", "\n"))
}

pub(crate) fn part_attribute(r: &[Node]) -> (i32, String) {
    let part = |k: usize| {
        let n = r.get(k)?;
        let index: i32 = n.at(0).and_then(Node::text)?.trim().parse().ok()?;
        Some((index, n.at(1).and_then(Node::text)?))
    };
    part(3)
        .zip(part(4))
        .and_then(|(a, b)| md_model::parts::part_attribute(a, b))
        .unwrap_or_else(|| (i32::MIN, md_model::parts::UNKNOWN_PART.to_string()))
}

pub(crate) fn unknown_parts(r: &Rights) -> Vec<&str> {
    let mut owners: Vec<&str> = (r.objects.iter())
        .filter(|o| o.target.owner_of_unknown_part().is_some())
        .filter_map(|o| o.full_name.strip_suffix(md_model::parts::UNKNOWN_PART))
        .map(|owner| owner.trim_end_matches('.'))
        .collect();
    owners.sort_unstable();
    owners.dedup();
    owners
}

struct Resolved {
    target: RightTarget,
    full_name: String,
}

fn resolve(
    cfg: &Configuration,
    schema: &Schema,
    cfg_full: &str,
    objref: Option<&Node>,
) -> Decoded<Resolved> {
    let r = list(objref)?;
    let id = r
        .get(1)
        .ok_or(Miss::Malformed)?
        .text()
        .and_then(Guid::parse);
    let form = r.get(2).ok_or(Miss::Malformed)?.text();
    let sa = form == Some("1");
    let id = id.ok_or(Miss::Unresolved)?;
    let own = if id == cfg.id {
        cfg_full
    } else {
        cfg.full_name(id).ok_or(Miss::Unresolved)?
    };
    if form == Some("2") {
        let (sid, name) = part_attribute(r);
        return Ok(Resolved {
            target: RightTarget::StandardAttribute { owner: id, id: sid },
            full_name: format!("{own}.{name}"),
        });
    }
    if sa {
        let kind = if own.split('.').count() >= 4 {
            own.rsplit('.').nth(1)
        } else {
            own.split('.').next()
        };
        let sid = r
            .get(3)
            .and_then(|n| n.at(0))
            .and_then(Node::text)
            .ok_or(Miss::Malformed)?;
        let class = r.get(3).and_then(|n| n.at(1)).and_then(Node::text);
        let (word, nm) = if class == Some(STANDARD_SECTION) {
            let nm = kind.and_then(|k| crate::objects::overlay::std_section(k, sid));
            ("StandardTabularSection", nm)
        } else {
            (
                "StandardAttribute",
                kind.and_then(|k| schema.std_attr(k, sid)),
            )
        };
        let nm = nm.ok_or(Miss::Unresolved)?;
        let sid: i32 = sid.trim().parse().map_err(|_| Miss::Malformed)?;
        return Ok(Resolved {
            target: RightTarget::StandardAttribute { owner: id, id: sid },
            full_name: format!("{own}.{word}.{nm}"),
        });
    }
    let target = if id == cfg.id {
        RightTarget::Configuration
    } else if cfg.index.objs.contains_key(&id) {
        RightTarget::Object(id)
    } else {
        RightTarget::Child {
            id,
            field: r.get(3).and_then(Node::text) == Some("1"),
        }
    };
    Ok(Resolved {
        target,
        full_name: own.to_string(),
    })
}

struct RawRls<'a> {
    cond: &'a str,
    fields: &'a [Node],
}

fn pairs(prs: &[Node]) -> Vec<(&Node, &Node)> {
    prs.as_chunks::<2>()
        .0
        .iter()
        .filter_map(|c| Some((c.first()?, c.get(1)?)))
        .collect()
}

type RightList<'a> = (Vec<(&'a Node, &'a Node)>, HashMap<&'a str, Vec<RawRls<'a>>>);

fn parse_rightlist(rl: Option<&Node>) -> Decoded<RightList<'_>> {
    let l = list(rl)?;
    if l.first().ok_or(Miss::Malformed)?.text() == Some("0") {
        return Ok((pairs(l.get(1..).unwrap_or_default()), HashMap::new()));
    }
    let n = l
        .get(1)
        .and_then(int)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or(Miss::Malformed)?;
    let end = n
        .checked_mul(2)
        .and_then(|x| x.checked_add(2))
        .ok_or(Miss::Malformed)?;
    let prs = l.get(2..end).ok_or(Miss::Malformed)?;
    let mut restr = HashMap::new();
    let rest = l.get(end..).unwrap_or_default();
    if !rest.is_empty() {
        for r in counted(rest, 1, rest.first())? {
            let r = list(Some(r))?;
            let key = r.first().and_then(Node::text).ok_or(Miss::Malformed)?;
            let lst = list(r.get(1))?;
            let mut items = Vec::new();
            let listed = counted(lst, 1, lst.first())?;
            if listed.is_empty() {
                items.push(RawRls {
                    cond: "",
                    fields: &[],
                });
            }
            for rls in listed {
                let rls = list(Some(rls))?;
                let nf = match rls.get(2) {
                    Some(n) => uint(n).ok_or(Miss::Malformed)?,
                    None => 0,
                };
                let cond = rls.get(1).and_then(Node::text).ok_or(Miss::Malformed)?;
                items.push(RawRls {
                    cond,
                    fields: slice(rls, 3, nf),
                });
            }
            restr.insert(key, items);
        }
    }
    Ok((pairs(prs), restr))
}

fn rls_field(cfg: &Configuration, schema: &Schema, f: &Node, objname: &str) -> Decoded<String> {
    let r = match f.at(1) {
        Some(n) if n.is_list() => n,
        _ => f,
    };
    let first = r.at(0).and_then(Node::text).ok_or(Miss::Malformed)?;
    if let (true, Some(u)) = (first == "0", r.at(1)) {
        return u
            .text()
            .and_then(Guid::parse)
            .and_then(|id| cfg.full_name(id))
            .map(str::to_string)
            .ok_or(Miss::UnresolvedField);
    }
    let kind = objname.split('.').next().unwrap_or_default();
    let nm = schema.std_attr(kind, first).ok_or(Miss::UnresolvedField)?;
    Ok(format!("{objname}.StandardAttribute.{nm}"))
}

fn restriction(
    cfg: &Configuration,
    schema: &Schema,
    objname: &str,
    it: &RawRls,
) -> Decoded<Restriction> {
    let condition = it.cond.replace("\r\n", "\n");
    if it.cond.is_empty() && it.fields.is_empty() {
        return Ok(Restriction {
            condition,
            fields: Vec::new(),
        });
    }
    let mut regular = Vec::new();
    let mut standard = Vec::new();
    for f in it.fields {
        match f.get(&[1, 0]).and_then(Node::text) {
            Some("0") => regular.push(f),
            Some(_) => standard.push(f),
            None => return Err(Miss::Malformed),
        }
    }
    let fields = regular
        .into_iter()
        .chain(standard)
        .map(|f| rls_field(cfg, schema, f, objname))
        .collect::<Decoded<Vec<_>>>()?;
    Ok(Restriction { condition, fields })
}

fn object_rights(
    cfg: &Configuration,
    schema: &Schema,
    res: &Resolved,
    rl: &Node,
    default: bool,
) -> Decoded<Vec<RightValue>> {
    let (pairs, restr) = parse_rightlist(Some(rl))?;
    let mut keyed = Vec::with_capacity(pairs.len());
    for (g, v) in pairs {
        keyed.push((g.text().ok_or(Miss::Malformed)?, v.text() == Some("1")));
    }
    let dropped: HashSet<&str> = keyed
        .iter()
        .filter(|(g, v)| *v == default && !restr.contains_key(g))
        .map(|(g, _)| *g)
        .collect();
    let mut out = Vec::with_capacity(keyed.len());
    for (g, value) in keyed {
        let right = Guid::parse(g).and_then(Right::from_guid);
        if dropped.contains(g) {
            if let Some(right) = right {
                out.push(RightValue {
                    right,
                    value,
                    restrictions: Vec::new(),
                });
            }
            continue;
        }
        let right = right.ok_or_else(|| Miss::UnknownRight(g.to_string()))?;
        let restrictions = match restr.get(g) {
            Some(items) => items
                .iter()
                .map(|it| restriction(cfg, schema, &res.full_name, it))
                .collect::<Decoded<Vec<_>>>()?,
            None => Vec::new(),
        };
        out.push(RightValue {
            right,
            value,
            restrictions,
        });
    }
    Ok(out)
}

fn decode(
    cfg: &Configuration,
    t: &Node,
    keep_source: bool,
    dangling: &HashSet<Guid>,
) -> Decoded<Rights> {
    let schema = mdschema::schema().map_err(|_| Miss::Malformed)?;
    let cfg_full = format!("Configuration.{}", cfg.settings.name);
    let set_for_new_objects = bool3(t.at(3))?;
    let set_for_attributes_by_default = bool3(t.at(4))?;
    let independent_rights_of_child_objects = bool3(t.at(5))?;
    let lst = list(t.at(1))?;
    let mut resolved = Vec::new();
    for o in counted(lst, 1, lst.first())? {
        let o = list(Some(o))?;
        let res = match resolve(cfg, schema, &cfg_full, o.first()) {
            Ok(res) => res,
            Err(Miss::Unresolved)
                if object_id(o.first()).is_some_and(|id| dangling.contains(&id)) =>
            {
                continue;
            }
            Err(m) => return Err(m),
        };
        resolved.push((res, o.get(1).ok_or(Miss::Malformed)?));
    }
    let mut order: Vec<((Guid, u8, i32), usize)> = resolved
        .iter()
        .enumerate()
        .map(|(i, (res, _))| (res.target.sort_key(cfg.id), i))
        .collect();
    order.sort_by_key(|(k, _)| *k);
    let mut rights: Vec<Vec<RightValue>> = vec![Vec::new(); resolved.len()];
    for (_, i) in order {
        let (Some((res, rl)), Some(slot)) = (resolved.get(i), rights.get_mut(i)) else {
            continue;
        };
        let default = if res.target.is_field() {
            set_for_attributes_by_default
        } else {
            set_for_new_objects
        };
        *slot = object_rights(cfg, schema, res, rl, default)?;
    }
    let objects = resolved
        .into_iter()
        .zip(rights)
        .map(|((res, _), rights)| ObjectRights {
            target: res.target,
            full_name: res.full_name,
            rights,
        })
        .collect();
    let tl = list(t.at(2))?;
    let mut templates = Vec::new();
    for it in counted(tl, 1, tl.first())? {
        let it = list(Some(it))?;
        templates.push((brace_text(it.first())?, brace_text(it.get(1))?));
    }
    Ok(Rights {
        set_for_new_objects,
        set_for_attributes_by_default,
        independent_rights_of_child_objects,
        objects,
        templates,
        source: if keep_source {
            t.clone()
        } else {
            Node::empty()
        },
    })
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn decode_rights(cfg: &Configuration, entry: &Node) -> Option<Rights> {
    decode(cfg, entry, true, &HashSet::new()).ok()
}

pub(crate) fn load(cx: &LoadCtx, cfg: &mut Configuration) -> Result<()> {
    let mut pending: Vec<(usize, Vec<Guid>)> = Vec::new();
    for i in 0..cfg.objects.len() {
        let Some(role) = cfg.objects.get(i).filter(|o| o.kind == MdKind::Role) else {
            continue;
        };
        let name = format!("{}.0", role.id);
        let res = match fetch(cx, &name)?.as_deref() {
            Some(EntryData::Brace(doc)) => {
                let first = decode(cfg, &doc.root, cx.opts.keep_source, &HashSet::new());
                if first == Err(Miss::Unresolved) {
                    let ids =
                        unresolved_ids(&doc.root, |id| id == cfg.id || cfg.full_name(id).is_some());
                    pending.push((i, ids));
                    continue;
                }
                first
            }
            _ if !cx.entries.contains(&name) => continue,
            _ => {
                miss(cfg, &[NOT_BRACE]);
                continue;
            }
        };
        store(cfg, i, res);
    }
    if pending.is_empty() {
        return Ok(());
    }
    let removed = removed_objects(cx, cfg, &pending)?;
    for (i, ids) in pending {
        let Some(role) = cfg.objects.get(i) else {
            continue;
        };
        let role = role.id;
        let name = format!("{role}.0");
        let there = ids.iter().copied().find(|id| !removed.contains(id));
        let dangling: HashSet<Guid> = ids.into_iter().filter(|id| removed.contains(id)).collect();
        let res = if dangling.is_empty() {
            Err(Miss::Unresolved)
        } else {
            match fetch(cx, &name)?.as_deref() {
                Some(EntryData::Brace(doc)) => {
                    decode(cfg, &doc.root, cx.opts.keep_source, &dangling)
                }
                _ => {
                    miss(cfg, &[NOT_BRACE]);
                    continue;
                }
            }
        };
        if let (Err(Miss::Unresolved), Some(id)) = (&res, there) {
            miss(cfg, &[&format!("rights:unread:{role}:{id}")]);
        }
        store(cfg, i, res);
    }
    Ok(())
}

fn store(cfg: &mut Configuration, i: usize, res: Decoded<Rights>) {
    match res {
        Ok(r) => {
            let role = cfg.objects.get(i).map_or("?", |o| &o.name);
            let unknown: Vec<String> = (unknown_parts(&r).iter())
                .map(|owner| format!("role_field:unknown_form:{role}:{owner}"))
                .collect();
            for key in &unknown {
                miss(cfg, &[key.as_str()]);
            }
            if let Some(o) = cfg.objects.get_mut(i) {
                o.parts.rights = Some(r);
            }
        }
        Err(m) => miss(cfg, &[&m.key()]),
    }
}

fn removed_objects(
    cx: &LoadCtx,
    cfg: &Configuration,
    pending: &[(usize, Vec<Guid>)],
) -> Result<HashSet<Guid>> {
    let mut ids: Vec<Guid> = Vec::new();
    for id in pending.iter().flat_map(|(_, ids)| ids) {
        if !ids.contains(id) {
            ids.push(*id);
        }
    }
    let rights_entries: HashSet<String> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Role)
        .map(|o| format!("{}.0", o.id))
        .collect();
    let parents = cx.entries.raw(&format!("{}.4", cfg.header_id))?;
    let vendor = VendorEntries::of(cfg.id, parents.as_deref().map(Vec::as_slice));
    drop(parents);
    let seen = defined_in(
        cx.entries.list().iter().map(|m| m.name.as_str()),
        |name| rights_entries.contains(name),
        &vendor,
        &ids,
        |name| cx.entries.raw(name).map_err(scan_error),
    )?;
    Ok(ids
        .into_iter()
        .filter(|id| !seen.contains(id) && !cfg.index.missing.contains(id))
        .collect())
}

fn scan_error(error: crate::Error) -> crate::Error {
    match error {
        crate::Error::Io(e) => {
            crate::Error::Io(std::io::Error::new(e.kind(), format!("rights scan: {e}")))
        }
        other => other,
    }
}
