use roxmltree::{Document, Node};

use super::xml::escape;

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Customization {
    pub form_id: String,
    pub usver: String,
    pub hidden: Vec<String>,
    pub order: Vec<(String, Vec<String>)>,
    pub shown: Vec<String>,
    pub skipped: Vec<String>,
    pub source: Option<String>,
}

pub fn version(form_id: &str, n: u64) -> String {
    let fnv = |seed: u64| {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ seed;
        for b in form_id.bytes().chain(n.to_le_bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    };
    let (a, b) = (fnv(0), fnv(0x9e37_79b9_7f4a_7c15));
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xffff,
        b >> 48,
        b & 0xffff_ffff_ffff
    )
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub id: String,
    pub fid: String,
    pub fover: Option<String>,
    pub cur_elm: Option<String>,
    pub web_form_height: Option<String>,
    pub cacheformid: Option<String>,
    pub dd: Option<String>,
}

fn child_text(root: Node, name: &str) -> Option<String> {
    root.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .map(|c| c.text().unwrap_or("").to_string())
}

pub fn read(body: &str, usver: &str) -> Result<(Request, Option<Customization>), String> {
    let doc = Document::parse(body.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the request: {e}"))?;
    let root = doc.root_element();
    let id = child_text(root, "id").ok_or("a request without the form")?;
    let req = Request {
        fid: child_text(root, "fid").unwrap_or_default(),
        fover: child_text(root, "fover"),
        cur_elm: child_text(root, "curElm"),
        web_form_height: child_text(root, "webFormHeight"),
        cacheformid: child_text(root, "cacheformid"),
        dd: root
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "dd")
            .map(|c| doc.input_text()[c.range()].to_string()),
        id: id.clone(),
    };
    let Some(ce) = root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "ce")
    else {
        return Ok((req, None));
    };
    let mut c = Customization {
        form_id: id,
        usver: usver.to_string(),
        ..Default::default()
    };
    for n in ce.descendants().filter(|n| n.is_element()) {
        let Some(name) = n.attribute("name") else {
            continue;
        };
        if n.attribute("userVisible") == Some("false") {
            c.hidden.push(name.to_string());
        }
        let kids: Vec<String> = n
            .children()
            .filter(|k| k.is_element())
            .filter_map(|k| k.attribute("name").map(str::to_string))
            .collect();
        if kids.len() > 1 {
            c.order.push((name.to_string(), kids));
        }
    }
    Ok((req, Some(c)))
}

const STORED_TYPE: &str = "26dd7966-73e2-493e-b3f2-ceedf6b9f0c9";

pub fn stored(form_id: &str, usver: &str, text: &str) -> Result<Customization, String> {
    let root = brace::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the stored settings: {e:?}"))?;
    let top = root.as_list().ok_or("the stored settings: not a value")?;
    match top {
        [kind, ty, _] if kind.as_str() == Some("#") && ty.text() == Some(STORED_TYPE) => {}
        _ => return Err("the stored settings: another type".into()),
    }
    let body = top[2].as_list().ok_or("the stored settings: no body")?;
    let id = body.get(1);
    let kind = id.and_then(|f| f.at(0)).and_then(|k| k.as_atom());
    let uuid = id.and_then(|f| f.at(1)).and_then(|u| u.text());
    let mut own = form_id.rsplit(':');
    let (own_uuid, own_kind) = (own.next(), own.next());
    let same = matches!((uuid, own_uuid), (Some(f), Some(o)) if f.eq_ignore_ascii_case(o))
        && kind.is_some()
        && kind == own_kind;
    if !same {
        return Err("the stored settings of another form".into());
    }
    let n = body
        .get(4)
        .and_then(|n| n.as_u32())
        .ok_or("the stored settings: no records of the items")? as usize;
    let records = body
        .get(5..)
        .filter(|r| r.len() == n)
        .ok_or("the stored settings: the count of the records of the items")?;
    let mut c = Customization {
        form_id: form_id.to_string(),
        usver: usver.to_string(),
        ..Default::default()
    };
    for r in records {
        let (Some(name), Some(rec)) = (
            r.at(0).and_then(|n| n.as_str()),
            r.at(1).and_then(|n| n.as_list()),
        ) else {
            return Err("the stored settings: a record of an item".into());
        };
        if let Err(why) = stored_record(&mut c, name, rec) {
            c.skipped.push(why);
        }
    }
    if !c.skipped.is_empty() {
        c.source = Some(text.to_string());
    }
    Ok(c)
}

pub(crate) fn applied(name: &str, rec: &[brace::Node]) -> bool {
    stored_record(&mut Customization::default(), name, rec).is_ok()
}

fn stored_record(c: &mut Customization, name: &str, rec: &[brace::Node]) -> Result<(), String> {
    match rec.first() {
        Some(props) if props.is_list() => {
            if props.at(0).and_then(|m| m.as_atom()) != Some("0") {
                return Err(format!("the properties of {name} changed"));
            }
            let order = rec
                .get(1)
                .and_then(|o| o.as_list())
                .ok_or_else(|| format!("the order of {name}"))?;
            let order = stored_order(name, order)?;
            c.order.push((name.to_string(), order));
            Ok(())
        }
        Some(mask) => {
            let mask = mask
                .as_atom()
                .and_then(|m| m.parse::<u64>().ok())
                .ok_or_else(|| format!("the changes of {name}"))?;
            if rec.get(1).and_then(|a| a.as_atom()) != Some("0") {
                return Err(format!("{name} added by the user"));
            }
            if mask & 1 != 0 {
                match rec.get(2).and_then(|v| v.as_atom()) {
                    Some("0") => c.hidden.push(name.to_string()),
                    Some("1") => c.shown.push(name.to_string()),
                    _ => return Err(format!("the visibility of {name}")),
                }
            }
            if mask & !1 != 0 {
                return Err(format!("the changes {mask} of {name}"));
            }
            Ok(())
        }
        None => Err(format!("a record of {name}")),
    }
}

fn stored_order(name: &str, order: &[brace::Node]) -> Result<Vec<String>, String> {
    let bad = || format!("the stored settings: the order of {name}");
    let [moves, standard] = order else {
        return Err(bad());
    };
    let names = |l: &[brace::Node]| -> Option<Vec<String>> {
        l.iter().map(|n| n.as_str().map(str::to_string)).collect()
    };
    let standard = standard.as_list().ok_or_else(bad)?;
    let count = standard.first().and_then(|n| n.as_u32()).ok_or_else(bad)? as usize;
    let mut items = names(&standard[1..])
        .filter(|l| l.len() == count)
        .ok_or_else(bad)?;
    match moves.as_list().ok_or_else(bad)? {
        [k, item, place] if k.as_atom() == Some("1") => {
            let item = item.as_str().ok_or_else(bad)?;
            let place = place.as_u32().ok_or_else(bad)? as usize;
            let at = items
                .iter()
                .position(|i| i == item)
                .ok_or_else(|| format!("the stored settings: {item} added by the user"))?;
            let moved = items.remove(at);
            if place > items.len() {
                return Err(bad());
            }
            items.insert(place, moved);
        }
        [k, ..] if k.as_atom() == Some("0") => {}
        _ => return Err(format!("the stored settings: several moves in {name}")),
    }
    Ok(items)
}

pub fn apply(elements: &str, c: &Customization) -> Result<String, String> {
    let marked = mark_hidden(elements.trim_start_matches('\u{feff}'), c)?;
    reorder(&marked, c)
}

fn edit(text: &str, mut edits: Vec<(std::ops::Range<usize>, String)>) -> String {
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = text.to_string();
    for (r, s) in edits {
        out.replace_range(r, &s);
    }
    out
}

fn mark_hidden(text: &str, c: &Customization) -> Result<String, String> {
    let doc = Document::parse(text).map_err(|e| format!("the items of the form: {e}"))?;
    let mut edits = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(name) = n.attribute("name") else {
            continue;
        };
        if c.shown.iter().any(|h| h == name)
            && n.tag_name().namespace() == Some(NS_LF)
            && n.attribute("userVisible") == Some("false")
        {
            let start = n.range().start;
            let head = &text[start..start + text[start..].find('>').ok_or("an unclosed tag")?];
            if let Some(at) = head.find(" userVisible=\"false\"") {
                let at = start + at;
                edits.push((at..at + " userVisible=\"false\"".len(), String::new()));
            }
            continue;
        }
        if !c.hidden.iter().any(|h| h == name)
            || n.tag_name().namespace() != Some(NS_LF)
            || n.attribute("userVisible") == Some("false")
        {
            continue;
        }
        let start = n.range().start;
        let head = &text[start..start + text[start..].find('>').ok_or("an unclosed tag")?];
        let at = match head.find(" kind=\"") {
            Some(k) => {
                let v = k + " kind=\"".len();
                start + v + head[v..].find('"').ok_or("an unclosed kind")? + 1
            }
            None => start + head.find(' ').unwrap_or(head.len()),
        };
        edits.push((at..at, " userVisible=\"false\"".to_string()));
    }
    Ok(edit(text, edits))
}

fn reorder(text: &str, c: &Customization) -> Result<String, String> {
    let doc = Document::parse(text).map_err(|e| format!("the items of the form: {e}"))?;
    let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(name) = n.attribute("name") else {
            continue;
        };
        let Some((_, order)) = c.order.iter().find(|(p, _)| p == name) else {
            continue;
        };
        let kids: Vec<Node> = n
            .children()
            .filter(|k| k.is_element() && k.attribute("name").is_some())
            .collect();
        let rank = |k: &Node| {
            order
                .iter()
                .position(|o| Some(o.as_str()) == k.attribute("name"))
        };
        let mut named: Vec<Node> = kids.iter().copied().filter(|k| rank(k).is_some()).collect();
        named.sort_by_key(|k| rank(k));
        let mut it = named.into_iter();
        for slot in &kids {
            if rank(slot).is_none() {
                continue;
            }
            let Some(item) = it.next() else {
                break;
            };
            if item.id() != slot.id() {
                if edits
                    .iter()
                    .any(|(r, _)| r.start <= slot.range().start && slot.range().end <= r.end)
                {
                    return Err(format!("the items of {name} moved inside a moved item"));
                }
                edits.push((slot.range(), text[item.range()].to_string()));
            }
        }
    }
    Ok(edit(text, edits))
}

fn layout_parts(layout: &str) -> Result<(String, &str), String> {
    let text = layout.trim_start_matches('\u{feff}');
    let open_end = text
        .find("<response")
        .and_then(|s| text[s..].find('>').map(|e| s + e))
        .ok_or("the layout without its root")?;
    let head = &text[text.find("<response").unwrap_or(0)..open_end];
    let ns: String = head
        .split(' ')
        .skip(1)
        .filter(|a| a.starts_with("xmlns"))
        .map(|a| format!(" {}", a.trim_end_matches('/')))
        .collect();
    let close = text
        .rfind("</response>")
        .ok_or("the layout without its end")?;
    Ok((ns, &text[open_end + 1..close]))
}

fn leaf(out: &mut String, name: &str, value: &str) {
    out.push_str(&format!("<{name}>"));
    escape(value, out);
    out.push_str(&format!("</{name}>"));
}

pub fn delta(
    elements: &str,
    prev: Option<&Customization>,
    new: &Customization,
    layout: &str,
) -> Result<(String, String), String> {
    let doc = Document::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the items of the form: {e}"))?;
    let was_hidden = |name: &str| {
        prev.is_some_and(|p| p.hidden.iter().any(|h| h == name))
            || doc.descendants().any(|n| {
                n.is_element()
                    && n.attribute("name") == Some(name)
                    && n.attribute("userVisible") == Some("false")
            })
    };
    let mut out = String::new();
    let mut post = String::new();
    let in_form = |name: &str| {
        doc.descendants()
            .any(|n| n.is_element() && n.attribute("name") == Some(name))
    };
    for n in prev
        .into_iter()
        .flat_map(|p| p.hidden.iter())
        .filter(|h| !new.hidden.contains(h) && in_form(h))
    {
        let (pre, p) = created(layout, n)?;
        out.push_str(&pre);
        post.push_str(&p);
    }
    for h in new.hidden.iter().filter(|h| !was_hidden(h)) {
        out.push_str("<hlfl:item name=\"");
        escape(h, &mut out);
        out.push_str("\" remove=\"true\"/>");
    }
    for (parent, order) in &new.order {
        let Some(p) = doc
            .descendants()
            .find(|n| n.is_element() && n.attribute("name") == Some(parent.as_str()))
        else {
            continue;
        };
        let shown = |n: &str| !new.hidden.iter().any(|h| h == n);
        let mut cur: Vec<&str> = p
            .children()
            .filter(|k| k.is_element())
            .filter_map(|k| k.attribute("name"))
            .filter(|n| order.iter().any(|o| o == n) && shown(n))
            .collect();
        let want: Vec<&str> = order
            .iter()
            .map(String::as_str)
            .filter(|n| cur.contains(n))
            .collect();
        for (i, w) in want.iter().enumerate() {
            if cur[i] != *w {
                let Some(from) = cur.iter().position(|c| c == w) else {
                    return Err(format!("the item {w} not among the items of {parent}"));
                };
                let item = cur.remove(from);
                cur.insert(i, item);
                out.push_str("<hlfl:item name=\"");
                escape(w, &mut out);
                out.push_str(&format!("\" index=\"{i}\"/>"));
            }
        }
    }
    Ok((out, post))
}

fn created(layout: &str, name: &str) -> Result<(String, String), String> {
    const NS_HL: &str = "http://v8.1c.ru/8.3/managed-application/logform/hippo";
    let text = layout.trim_start_matches('\u{feff}');
    let doc = Document::parse(text).map_err(|e| format!("the layout: {e}"))?;
    let hippo = doc
        .descendants()
        .find(|n| n.tag_name().name() == "hippo")
        .ok_or("the layout without hippo")?;
    let items: Vec<Node> = hippo
        .children()
        .filter(|n| n.has_tag_name((NS_HL, "item")))
        .collect();
    let by_name = |n: &str| {
        items
            .iter()
            .find(|i| i.attribute("name") == Some(n))
            .copied()
    };
    let item =
        by_name(name).ok_or_else(|| format!("the item {name} shown again not in the layout"))?;
    let parent_of = |i: &Node| {
        i.children()
            .find(|c| c.has_tag_name((NS_HL, "parent")))
            .and_then(|c| c.text())
            .map(str::to_string)
    };
    let parent = parent_of(&item);
    let index = items
        .iter()
        .filter(|i| parent.is_some() && parent_of(i) == parent)
        .position(|i| i.id() == item.id())
        .ok_or_else(|| format!("the place of the item {name}"))?;
    let elem = item.children().find(|c| c.has_tag_name((NS_HL, "elem")));
    let e = elem.and_then(|el| el.children().find(|c| c.has_tag_name((NS_HL, "e"))));
    let read_only = e.is_some_and(|e| e.attribute("readOnly") == Some("true"));
    let mut whole = text[item.range()].to_string();
    whole = whole.replacen(
        "create=\"true\"",
        &format!("create=\"true\" index=\"{index}\""),
        1,
    );
    if read_only {
        whole = whole.replacen(" readOnly=\"true\"", "", 1);
    }
    let mut pre = whole;
    for cm in item
        .descendants()
        .filter(|c| c.has_tag_name((NS_HL, "cm")))
        .filter_map(|c| c.text())
    {
        if let Some(m) = by_name(cm) {
            pre.push_str(&text[m.range()]);
        }
    }
    let mut post = String::new();
    if read_only {
        let ty = elem
            .and_then(|el| el.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")))
            .unwrap_or("");
        post.push_str("<hlfl:item name=\"");
        escape(name, &mut post);
        post.push_str(&format!(
            "\"><hlfl:elem xsi:type=\"hlfl:{}\"><hlfl:e readOnly=\"true\"/></hlfl:elem></hlfl:item>",
            ty.rsplit(':').next().unwrap_or(ty)
        ));
    }
    Ok((pre, post))
}

pub fn delta_key(usver: &str, n: u64) -> String {
    format!(
        "{}{:02X}00000000000000",
        usver.replace('-', "").to_uppercase(),
        n & 0xff
    )
}

pub fn query_layouter_answer(
    req: &Request,
    usver: Option<&str>,
    props: &str,
    key: &str,
    pre: &str,
    post: &str,
) -> String {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    leaf(&mut out, "id", &req.id);
    leaf(&mut out, "fid", &req.fid);
    if let Some(f) = &req.fover {
        leaf(&mut out, "fover", f);
    }
    if let Some(u) = usver {
        leaf(&mut out, "usver", u);
    }
    out.push_str(&format!(
        "<props sinDesc=\"0\" sin=\"0\" seq=\"0\"><uo:structure>{props}</uo:structure></props>"
    ));
    if let Some(dd) = &req.dd {
        out.push_str(&with_row_pictures(dd));
    }
    if let Some(c) = &req.cur_elm {
        leaf(&mut out, "curElm", c);
    }
    out.push_str("<ucDsc/><hippo>");
    leaf(&mut out, "key", key);
    out.push_str(&format!("<pre>{pre}</pre>"));
    if !post.is_empty() {
        out.push_str(&format!("<post>{post}</post>"));
    }
    out.push_str("</hippo></request>");
    out
}

pub fn with_row_pictures(dd: &str) -> String {
    let mut out = dd.to_string();
    for folders in [false, true] {
        let whole = super::rows::first_row_picture(folders);
        let Some(end) = whole.find("<item ") else {
            continue;
        };
        let head = &whole[..end];
        let short = format!("<rpm>{head}</rpm>");
        out = out.replace(&short, &format!("<rpm>{whole}</rpm>"));
    }
    out
}

pub fn clear_answer(req: &Request, props: &str, layout: &str) -> Result<String, String> {
    let (ns, parts) = layout_parts(layout)?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(&format!("<request{ns}>"));
    leaf(&mut out, "id", &req.id);
    leaf(&mut out, "fid", &req.fid);
    out.push_str(&format!(
        "<props xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" sinDesc=\"0\" sin=\"0\" seq=\"0\"><uo:structure>{props}\
</uo:structure></props>"
    ));
    if let Some(dd) = &req.dd {
        out.push_str(&with_row_pictures(dd));
    }
    out.push_str(parts);
    if let Some(h) = &req.web_form_height {
        leaf(&mut out, "webFormHeight", h);
    }
    if let Some(c) = &req.cacheformid {
        leaf(&mut out, "cacheformid", c);
    }
    out.push_str("</request>");
    Ok(out)
}

pub fn with_usver(body: &str, usver: &str) -> String {
    match body.find("</fover>") {
        Some(at) => {
            let at = at + "</fover>".len();
            format!("{}<usver>{usver}</usver>{}", &body[..at], &body[at..])
        }
        None => body.to_string(),
    }
}

pub fn answer_form_id(body: &str) -> Option<&str> {
    let s = body.find("<id>")? + "<id>".len();
    let e = s + body[s..].find("</id>")?;
    Some(&body[s..e])
}
