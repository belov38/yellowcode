use md_model::{Configuration, LocalString, MdKind, MdObject, Value as MdValue};
use std::collections::HashSet;

pub(super) const PAGE: &str = "038b5c85-fb1c-4082-9c4c-e69f8928bf3a";

fn ru(s: &LocalString) -> Option<String> {
    s.0.iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map(|(_, t)| t.clone())
}

fn prop_ru(v: Option<&MdValue>) -> Option<String> {
    match v? {
        MdValue::LStr(l) => ru(l),
        _ => None,
    }
}

fn prop_text(v: Option<&MdValue>) -> Option<&str> {
    match v? {
        MdValue::Text(t) => Some(t.trim()),
        _ => None,
    }
}

fn eq_1c(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn kind_of(word: &str) -> Option<MdKind> {
    match word.to_lowercase().as_str() {
        "справочник" => Some(MdKind::Catalog),
        "документ" => Some(MdKind::Document),
        "журналдокументов" => Some(MdKind::DocumentJournal),
        "перечисление" => Some(MdKind::Enum),
        "отчет" => Some(MdKind::Report),
        "обработка" => Some(MdKind::DataProcessor),
        "планвидовхарактеристик" => Some(MdKind::ChartOfCharacteristicTypes),
        "плансчетов" => Some(MdKind::ChartOfAccounts),
        "планвидоврасчета" => Some(MdKind::ChartOfCalculationTypes),
        "регистрсведений" => Some(MdKind::InformationRegister),
        "регистрнакопления" => Some(MdKind::AccumulationRegister),
        "регистрбухгалтерии" => Some(MdKind::AccountingRegister),
        "регистррасчета" => Some(MdKind::CalculationRegister),
        "бизнеспроцесс" => Some(MdKind::BusinessProcess),
        "задача" => Some(MdKind::Task),
        "планобмена" => Some(MdKind::ExchangePlan),
        "константа" => Some(MdKind::Constant),
        "общаяформа" => Some(MdKind::CommonForm),
        "критерийотбора" => Some(MdKind::FilterCriterion),
        "хранилищенастроек" => Some(MdKind::SettingsStorage),
        "внешнийисточникданных" => Some(MdKind::ExternalDataSource),
        "подсистема" => Some(MdKind::Subsystem),
        "общиймакет" => Some(MdKind::CommonTemplate),
        "общаякоманда" => Some(MdKind::CommonCommand),
        "сервисинтеграции" => Some(MdKind::IntegrationService),
        "бот" => Some(MdKind::Bot),
        _ => MdKind::all()
            .iter()
            .copied()
            .find(|k| k.as_str().eq_ignore_ascii_case(word)),
    }
}

fn help_ru(h: Option<&md_model::parts::Help>) -> Option<&[u8]> {
    h?.pages
        .iter()
        .find(|(lang, _)| lang == "ru")
        .map(|(_, html)| html.as_slice())
}

fn help_page(o: &MdObject) -> Option<&[u8]> {
    help_ru(o.parts.help.as_ref())
}

fn object_path(id: impl std::fmt::Display) -> String {
    format!("v8config/v8cfgHelp/mdobject/id{id}/{PAGE}")
}

pub(super) fn object_url(cfg: &Configuration, full: &str) -> String {
    let parts: Vec<&str> = full.split('.').collect();
    match parts.as_slice() {
        [w, n] => {
            let Some(kind) = kind_of(w) else {
                return String::new();
            };
            let Some(o) = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && eq_1c(&o.name, n))
            else {
                return String::new();
            };
            if help_page(o).is_some() {
                object_path(o.id)
            } else {
                String::new()
            }
        }
        [w, n, kw, f] if eq_1c(kw, "Форма") || kw.eq_ignore_ascii_case("Form") => {
            let Some(kind) = kind_of(w) else {
                return String::new();
            };
            let Some(o) = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && eq_1c(&o.name, n))
            else {
                return String::new();
            };
            let Some(form) = o.forms.iter().find(|s| eq_1c(&s.name, f)) else {
                return String::new();
            };
            let has_help = o
                .parts
                .form_help
                .iter()
                .find(|(g, _)| *g == form.id)
                .and_then(|(_, h)| help_ru(Some(h)))
                .is_some();
            if has_help {
                object_path(form.id)
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

#[derive(Clone, Debug)]
struct HelpNode {
    id: String,
    title: String,
    link: Option<String>,
    children: Vec<HelpNode>,
}

fn build_config_nodes(
    cfg: &Configuration,
    hidden: &HashSet<String>,
) -> Result<Vec<HelpNode>, String> {
    let name = prop_text(
        cfg.props
            .iter()
            .find(|p| p.name == "Name")
            .map(|p| &p.value),
    )
    .ok_or("the name of the configuration")?
    .to_string();
    let synonym = prop_ru(
        cfg.props
            .iter()
            .find(|p| p.name == "Synonym")
            .map(|p| &p.value),
    )
    .unwrap_or_else(|| name.clone());
    let cfg_included = !matches!(
        prop_text(
            cfg.props
                .iter()
                .find(|p| p.name == "IncludeHelpInContents")
                .map(|p| &p.value)
        ),
        Some("false")
    );
    let config_page = cfg_included
        && cfg
            .parts
            .help
            .as_ref()
            .is_some_and(|h| h.pages.iter().any(|(l, _)| l == "ru"));
    let mut nodes = vec![HelpNode {
        id: format!("/{name}"),
        title: synonym,
        link: config_page.then(|| object_path(cfg.id)),
        children: Vec::new(),
    }];
    for s in cfg.objects.iter().filter(|o| o.kind == MdKind::Subsystem) {
        if let Some(node) = build_subsystem_node(cfg, s, "", hidden) {
            nodes.push(node);
        }
    }
    Ok(nodes)
}

fn build_subsystem_node(
    cfg: &Configuration,
    sub: &MdObject,
    parent_path: &str,
    hidden: &HashSet<String>,
) -> Option<HelpNode> {
    let included = !matches!(prop_text(sub.prop("IncludeHelpInContents")), Some("false"));
    if !included {
        return None;
    }
    let own_link = help_page(sub).map(|_| object_path(sub.id));
    let node_id = format!("{parent_path}/{}", sub.name);
    let title = ru(&sub.synonym).unwrap_or_else(|| sub.name.clone());
    let mut children = Vec::new();
    if let Some(MdValue::RefList(refs)) = sub.prop("Content") {
        for r in refs {
            let obj =
                r.id.and_then(|id| cfg.objects.iter().find(|o| o.id == id))
                    .or_else(|| {
                        let (w, n) = r.name.split_once('.')?;
                        let kind = kind_of(w)?;
                        cfg.objects
                            .iter()
                            .find(|o| o.kind == kind && eq_1c(&o.name, n))
                    });
            let Some(o) = obj else { continue };
            let full_en = format!("{}.{}", o.kind.as_str(), o.name);
            if hidden.contains(&full_en) {
                continue;
            }
            let obj_included = !matches!(prop_text(o.prop("IncludeHelpInContents")), Some("false"));
            let obj_link = (obj_included && help_page(o).is_some()).then(|| object_path(o.id));
            let obj_id = format!("{node_id}/{}", o.name);
            let obj_title = prop_ru(o.prop("ListPresentation"))
                .or_else(|| ru(&o.synonym))
                .unwrap_or_else(|| o.name.clone());
            let mut form_children = Vec::new();
            for f in &o.forms {
                let form_included = !matches!(
                    prop_text(
                        f.props
                            .iter()
                            .find(|p| p.name == "IncludeHelpInContents")
                            .map(|p| &p.value)
                    ),
                    Some("false")
                );
                if !form_included {
                    continue;
                }
                let has_help = o
                    .parts
                    .form_help
                    .iter()
                    .find(|(g, _)| *g == f.id)
                    .and_then(|(_, h)| help_ru(Some(h)))
                    .is_some();
                if has_help {
                    let form_title = prop_ru(
                        f.props
                            .iter()
                            .find(|p| p.name == "Synonym")
                            .map(|p| &p.value),
                    )
                    .unwrap_or_else(|| f.name.clone());
                    form_children.push(HelpNode {
                        id: format!("{obj_id}/{}", f.name),
                        title: form_title,
                        link: Some(object_path(f.id)),
                        children: Vec::new(),
                    });
                }
            }
            if obj_link.is_some() || !form_children.is_empty() {
                children.push(HelpNode {
                    id: obj_id,
                    title: obj_title,
                    link: obj_link,
                    children: form_children,
                });
            }
        }
    }
    for nested in &sub.subsystems {
        if let Some(n) = build_subsystem_node(cfg, nested, &node_id, hidden) {
            children.push(n);
        }
    }
    if own_link.is_some() || !children.is_empty() {
        Some(HelpNode {
            id: node_id,
            title,
            link: own_link,
            children,
        })
    } else {
        None
    }
}

fn render_children(nodes: &[HelpNode]) -> Vec<(String, String, String, bool)> {
    let mut rows = Vec::with_capacity(nodes.len());
    for n in nodes {
        let link = n.link.clone().unwrap_or_default();
        let has_child = !n.children.is_empty();
        if link.is_empty() && !has_child && !n.id.starts_with('/') {
            continue;
        }
        rows.push((n.id.clone(), n.title.clone(), link, has_child));
    }
    rows
}

fn find_node_by_path<'a>(roots: &'a [HelpNode], segs: &[&str]) -> Option<&'a HelpNode> {
    let mut level = roots;
    let mut prefix = String::new();
    let mut found = None;
    for seg in segs {
        prefix.push('/');
        prefix.push_str(seg);
        let next = level.iter().find(|n| n.id == prefix)?;
        found = Some(next);
        level = &next.children;
    }
    found
}

fn find_config_link_path(nodes: &[HelpNode], topic: &str) -> Option<String> {
    for n in nodes {
        if let Some(u) = &n.link
            && u.eq_ignore_ascii_case(topic)
        {
            return Some(n.id.clone());
        }
        if let Some(p) = find_config_link_path(&n.children, topic) {
            return Some(p);
        }
    }
    None
}

pub(super) fn contents_at(
    cfg: &Configuration,
    node_path: &str,
    hidden: &HashSet<String>,
) -> Result<String, String> {
    let segs: Vec<&str> = node_path.split('/').filter(|s| !s.is_empty()).collect();
    if segs.first() == Some(&"1С:Предприятие") {
        return Ok(ucollection_xml(&[]));
    }
    let nodes = build_config_nodes(cfg, hidden)?;
    let rows = if segs.is_empty() {
        render_children(&nodes)
    } else if let Some(target) = find_node_by_path(&nodes, &segs) {
        render_children(&target.children)
    } else {
        render_children(&nodes)
    };
    Ok(ucollection_xml(&rows))
}

pub(super) fn topic_path(
    cfg: &Configuration,
    topic: &str,
    hidden: &HashSet<String>,
) -> Result<String, String> {
    let topic = topic.trim_start_matches('/');
    if topic.len() > "v8config/".len()
        && topic[.."v8config/".len()].eq_ignore_ascii_case("v8config/")
    {
        let cfg_nodes = build_config_nodes(cfg, hidden)?;
        return Ok(find_config_link_path(&cfg_nodes, topic).unwrap_or_default());
    }
    Ok(String::new())
}

pub(super) fn empty_ucollection_xml() -> String {
    ucollection_xml(&[])
}

pub(super) fn empty_find_xml() -> &'static str {
    "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"/>"
}

fn ucollection_xml(nodes: &[(String, String, String, bool)]) -> String {
    let mut out = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><ucollection xmlns=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"FormDataCollection\"><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" \
seqUo=\"0\"><structure name=\"helpNodeDescr\"><field id=\"0:32d0f883-2844-4ddc-b1b1-658e10dc843b\" name=\"nodeId\">\
<type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5</type></field><field id=\"0:95209239-c86a-4d9e-9b8e-c140ecbde025\" \
name=\"nodeTitle\"><type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5</type></field>\
<field id=\"0:f8584419-784c-4592-9524-fb45bb29df56\" name=\"nodeLink\"><type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5\
</type></field><field id=\"0:db2d16c5-bc53-4be8-ac0d-c966abaf6c1c\" name=\"hasChild\"><type>5d4125ad-f6e7-4313-be32-f71d0ab60915\
</type></field></structure><collection name=\"helpNodeListDescr\" maxCount=\"-1\" itemType=\"helpNodeDescr\"/></descriptions>\
<type>helpNodeListDescr</type>",
    );
    if nodes.is_empty() {
        out.push_str("<data count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"0\"/></ucollection>");
        return out;
    }
    out.push_str(&format!(
        "<data count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"0\">",
        nodes.len(),
        nodes.len() - 1
    ));
    for (i, (id, title, link, child)) in nodes.iter().enumerate() {
        out.push_str(&format!("<item index=\"{i}\" id=\"{i}\">"));
        for v in [id, title, link] {
            if v.is_empty() {
                out.push_str("<v/>");
            } else {
                out.push_str(&format!("<v>{}</v>", esc(v)));
            }
        }
        out.push_str(&format!("<v>{child}</v></item>"));
    }
    out.push_str("</data></ucollection>");
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn page(title: &str, body: &str, depth: usize, sysver: &str) -> String {
    let up = "../".repeat(depth);
    format!(
        "\u{feff}<!DOCTYPE html>\r\n<html>\r\n<head>\r\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\">\r\n\
<meta http-equiv=\"X-UA-Compatible\" content=\"IE=edge\" />\r\n<link rel=\"stylesheet\" type=\"text/css\" \
href=\"{up}v8help/service_book/service_style?sysver={sysver}\">\r\n</head>\r\n<body>\r\n<div id=\"V8TopicArea\">\r\n\
<div id=\"V8TopicString\">\r\n<h1 class=\"V8TopicText\">{title}</h1>\r\n</div>\r\n</div>\r\n\
<div id=\"V8TextArea\" valign=\"bottom\">\r\n{body}\r\n</div><br><br>\r\n</body>\r\n</html>"
    )
}

pub(super) fn missing_topic(sysver: &str) -> String {
    page(
        "Справочная информация",
        "<body>Указанный раздел справочной информации отсутствует</body>",
        2,
        sysver,
    )
}

pub(super) fn missing_style(sysver: &str) -> String {
    missing_topic(sysver)
}

const HIDDEN_BLOCKS: [&str; 2] = ["ENTERPRISE", "MOB_ENTERPRISE"];

fn serialize(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            out.push_str(&rest.replace("&nbsp;", "\u{a0}"));
            break;
        };
        out.push_str(&rest[..lt].replace("&nbsp;", "\u{a0}"));
        rest = &rest[lt..];
        if let Some(c) = rest.strip_prefix("<!--") {
            let end = c.find("-->").ok_or("a comment without its end")? + 4 + 3;
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let (tag, after) = tag_of(rest)?;
        rest = after;
        let close = tag.starts_with("</");
        let inner = tag
            .trim_start_matches('<')
            .trim_start_matches('/')
            .trim_end_matches('>')
            .trim_end_matches('/');
        let name_end = inner
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(inner.len());
        let name = inner[..name_end].to_ascii_lowercase();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(format!("the tag {tag}"));
        }
        if close {
            out.push_str(&format!("</{name}>"));
            continue;
        }
        let mut attrs = Vec::new();
        for (k, v) in attributes(&inner[name_end..])? {
            let k = k.to_ascii_lowercase();
            match v {
                None => attrs.push(k),
                Some(v) => {
                    let v = if matches!(k.as_str(), "href" | "src")
                        && v.len() >= "v8help://".len()
                        && v[.."v8help://".len()].eq_ignore_ascii_case("v8help://")
                    {
                        format!("../../v8help/{}", &v["v8help://".len()..])
                    } else {
                        v.to_string()
                    };
                    if v.contains('"') {
                        return Err(format!("the value of {k} with a quote"));
                    }
                    attrs.push(format!("{k}=\"{v}\""));
                }
            }
        }
        if name == "div"
            && attrs
                .iter()
                .any(|a| HIDDEN_BLOCKS.iter().any(|h| *a == format!("id=\"{h}\"")))
        {
            if attrs.iter().any(|a| a.starts_with("style=")) {
                return Err("a hidden block with its own style".into());
            }
            attrs.push("style=\"display: none;\"".into());
        }
        out.push('<');
        out.push_str(&name);
        for a in &attrs {
            out.push(' ');
            out.push_str(a);
        }
        out.push('>');
        if name == "img" {
            out.push_str("</img>");
        }
    }
    Ok(out)
}

fn tag_of(s: &str) -> Result<(&str, &str), String> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Ok((&s[..=i], &s[i + 1..])),
            _ => {}
        }
    }
    Err("a tag without its end".into())
}

fn attributes(s: &str) -> Result<Vec<(&str, Option<&str>)>, String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if name.is_empty() {
            return Err(format!("the attributes {s}"));
        }
        rest = rest[end..].trim_start();
        let Some(v) = rest.strip_prefix('=') else {
            out.push((name, None));
            continue;
        };
        let v = v.trim_start();
        let (value, after) = match v.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let z = v[1..]
                    .find(q)
                    .ok_or_else(|| format!("the attributes {s}"))?
                    + 1;
                (&v[1..z], &v[z + 1..])
            }
            _ => {
                let z = v.find(|c: char| c.is_ascii_whitespace()).unwrap_or(v.len());
                (&v[..z], &v[z..])
            }
        };
        out.push((name, Some(value)));
        rest = after.trim_start();
    }
    Ok(out)
}

fn find_h1(body: &str, up: &str) -> Option<(usize, usize, usize, usize)> {
    let mut from = 0;
    while let Some(rel) = up[from..].find("<H1") {
        let open_start = from + rel;
        let after_name = open_start + 3;
        let next = up.as_bytes().get(after_name).copied();
        if matches!(
            next,
            Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')
        ) {
            let (tag, _) = tag_of(&body[open_start..]).ok()?;
            let inner_start = open_start + tag.len();
            let inner_end = up[inner_start..].find("</H1>")? + inner_start;
            let close_end = inner_end + "</H1>".len();
            return Some((open_start, inner_start, inner_end, close_end));
        }
        from = after_name;
    }
    None
}

pub(super) fn object_page(
    cfg: &Configuration,
    topic: &str,
    sysver: &str,
) -> Option<Result<String, String>> {
    let rest = topic.strip_prefix("v8config/v8cfgHelp/mdobject/id")?;
    let (id, kind) = rest.split_once('/')?;
    if kind != PAGE {
        return None;
    }
    let found = cfg.objects.iter().find_map(|o| {
        if o.id.to_string().eq_ignore_ascii_case(id) {
            let title = prop_ru(o.prop("ListPresentation"))
                .or_else(|| ru(&o.synonym))
                .unwrap_or_else(|| o.name.clone());
            return Some((o.name.clone(), title, help_page(o)));
        }
        o.forms
            .iter()
            .find(|f| f.id.to_string().eq_ignore_ascii_case(id))
            .map(|f| {
                let title = prop_ru(
                    f.props
                        .iter()
                        .find(|p| p.name == "Synonym")
                        .map(|p| &p.value),
                )
                .unwrap_or_else(|| f.name.clone());
                let html = o
                    .parts
                    .form_help
                    .iter()
                    .find(|(g, _)| *g == f.id)
                    .and_then(|(_, h)| help_ru(Some(h)));
                (format!("{}.{}", o.name, f.name), title, html)
            })
    });
    let (label, fallback_title, html) = match found {
        Some(v) => v,
        None => return Some(Err(format!("the help page of {id}"))),
    };
    let Some(html) = html else {
        return Some(Err(format!("the help page of {label} without help")));
    };
    let html = String::from_utf8_lossy(html);
    let upper = html.to_ascii_uppercase();
    let Some(body_open) = upper.find("<BODY") else {
        return Some(Err(format!("the help page of {label} without its body")));
    };
    let Ok((open_tag, _)) = tag_of(&html[body_open..]) else {
        return Some(Err(format!("the help page of {label} without its body")));
    };
    let Some(body_end) = upper.rfind("</BODY>") else {
        return Some(Err(format!("the help page of {label} without its body")));
    };
    let inner_start = body_open + open_tag.len();
    if body_end < inner_start {
        return Some(Err(format!("the help page of {label} without its body")));
    }
    let inner = &html[inner_start..body_end];
    let inner_up = &upper[inner_start..body_end];
    if let Some((h1_start, h1_in, h1_out, h1_end)) = find_h1(inner, inner_up) {
        let title = match serialize(&inner[h1_in..h1_out]) {
            Ok(t) => t,
            Err(e) => return Some(Err(format!("the help page of {label}: {e}"))),
        };
        let after = inner[h1_end..].trim_start();
        let rest_html = match serialize(&format!("{}{after}", &inner[..h1_start])) {
            Ok(s) => s,
            Err(e) => return Some(Err(format!("the help page of {label}: {e}"))),
        };
        let normalized = rest_html.replace("\r\n", "\n").replace('\n', "\r\n");
        Some(Ok(page(
            &title,
            &format!("<body>\r\n{normalized}</body>"),
            4,
            sysver,
        )))
    } else {
        let body = &html[body_open..body_end + "</body>".len()];
        Some(Ok(page(&esc(&fallback_title), body, 4, sysver)))
    }
}
