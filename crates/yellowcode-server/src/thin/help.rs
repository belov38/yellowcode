use md_model::{Configuration, LocalString, MdKind, MdObject, Value as MdValue};

pub(super) const PAGE: &str = "038b5c85-fb1c-4082-9c4c-e69f8928bf3a";

const PLATFORM_NODE: (&str, &str, &str) = (
    "/1С:Предприятие",
    "1С:Предприятие",
    "v8help/1cv8/Overview1CEnterpriseSystem",
);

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

fn kind_of(word: &str) -> Option<MdKind> {
    Some(match word {
        "Справочник" => MdKind::Catalog,
        "Документ" => MdKind::Document,
        "ЖурналДокументов" => MdKind::DocumentJournal,
        "Перечисление" => MdKind::Enum,
        "Отчет" => MdKind::Report,
        "Обработка" => MdKind::DataProcessor,
        "ПланВидовХарактеристик" => MdKind::ChartOfCharacteristicTypes,
        "ПланСчетов" => MdKind::ChartOfAccounts,
        "РегистрСведений" => MdKind::InformationRegister,
        "РегистрНакопления" => MdKind::AccumulationRegister,
        "РегистрБухгалтерии" => MdKind::AccountingRegister,
        "БизнесПроцесс" => MdKind::BusinessProcess,
        "Задача" => MdKind::Task,
        "ПланОбмена" => MdKind::ExchangePlan,
        "Константа" => MdKind::Constant,
        _ => return None,
    })
}

fn help_page(o: &MdObject) -> Option<&[u8]> {
    o.parts
        .help
        .as_ref()?
        .pages
        .iter()
        .find(|(lang, _)| lang == "ru")
        .map(|(_, html)| html.as_slice())
}

fn object_path(id: impl std::fmt::Display) -> String {
    format!("v8config/v8cfgHelp/mdobject/id{id}/{PAGE}")
}

pub(super) fn object_url(cfg: &Configuration, full: &str) -> Result<String, String> {
    let parts: Vec<&str> = full.split('.').collect();
    let (word, name, form) = match parts.as_slice() {
        [w, n] => (*w, *n, None),
        [w, n, "Форма", f] | [w, n, f] => (*w, *n, Some(*f)),
        _ => return Err(format!("the help of {full}")),
    };
    let kind = kind_of(word).ok_or_else(|| format!("the help of {full}"))?;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
        .ok_or_else(|| format!("the help of {full}"))?;
    match form {
        Some(f) => {
            let id = o.forms.iter().find(|s| s.name == f).map(|s| s.id);
            match id {
                Some(id) if o.parts.form_help.iter().any(|(g, _)| *g == id) => {
                    Err(format!("the help of its own of the form {full}"))
                }
                _ => Ok(String::new()),
            }
        }
        None if help_page(o).is_some() => Ok(object_path(o.id)),
        None => Ok(String::new()),
    }
}

pub(super) fn contents(cfg: &Configuration) -> Result<String, String> {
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
    let config_page = cfg
        .parts
        .help
        .as_ref()
        .is_some_and(|h| h.pages.iter().any(|(l, _)| l == "ru"));
    let mut nodes: Vec<(String, String, String, bool)> = vec![
        (
            PLATFORM_NODE.0.into(),
            PLATFORM_NODE.1.into(),
            PLATFORM_NODE.2.into(),
            true,
        ),
        (
            format!("/{name}"),
            synonym,
            if config_page {
                object_path(cfg.id)
            } else {
                String::new()
            },
            false,
        ),
    ];
    for s in cfg.objects.iter().filter(|o| o.kind == MdKind::Subsystem) {
        let included = !matches!(prop_text(s.prop("IncludeHelpInContents")), Some("false"));
        if !included {
            continue;
        }
        if help_page(s).is_some() {
            return Err(format!("the help of the subsystem {}", s.name));
        }
        let has_content = matches!(s.prop("Content"), Some(MdValue::RefList(l)) if !l.is_empty())
            || !s.subsystems.is_empty();
        if !has_content {
            return Err(format!(
                "the subsystem {} without objects in the help",
                s.name
            ));
        }
        let title = ru(&s.synonym).unwrap_or_else(|| s.name.clone());
        nodes.push((format!("/{}", s.name), title, String::new(), true));
    }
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
    Ok(out)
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

pub(super) fn missing_style(sysver: &str) -> String {
    page(
        "Справочная информация",
        "<body>Указанный раздел справочной информации отсутствует</body>",
        2,
        sysver,
    )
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
                    let v = match (k.as_str(), v.strip_prefix("v8help://")) {
                        ("href", Some(t)) => format!("../../v8help/{t}"),
                        _ => v.to_string(),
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

pub(super) fn platform_page(raw: &[u8], sysver: &str) -> Result<String, String> {
    let text = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw))
        .map_err(|_| "a page not in UTF-8")?;
    let upper = text.to_ascii_uppercase();
    let start = upper.find("<BODY>").ok_or("a page without its body")? + "<BODY>".len();
    let end = upper
        .rfind("</BODY>")
        .ok_or("a page without the end of its body")?;
    if end < start {
        return Err("a page without its body".into());
    }
    let body = &text[start..end];
    let up = &upper[start..end];
    let h1 = up.find("<H1>").ok_or("a page without its heading")?;
    let h1_end = up[h1..].find("</H1>").ok_or("a heading without its end")? + h1;
    let title = serialize(&body[h1 + "<H1>".len()..h1_end])?;
    let after = body[h1_end + "</H1>".len()..].trim_start();
    let text = serialize(&format!("{}{after}", &body[..h1]))?;
    Ok(page(&title, &format!("<body>\r\n{text}</body>"), 2, sysver))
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
    let o = match cfg
        .objects
        .iter()
        .find(|o| o.id.to_string().eq_ignore_ascii_case(id))
    {
        Some(o) => o,
        None => return Some(Err(format!("the help page of {id}"))),
    };
    let Some(html) = help_page(o) else {
        return Some(Err(format!("the help page of {} without help", o.name)));
    };
    let html = String::from_utf8_lossy(html);
    let Some(body) = html
        .find("<body")
        .and_then(|a| html.rfind("</body>").map(|z| &html[a..z + "</body>".len()]))
    else {
        return Some(Err(format!("the help page of {} without its body", o.name)));
    };
    let title = prop_ru(o.prop("ListPresentation"))
        .or_else(|| ru(&o.synonym))
        .unwrap_or_else(|| o.name.clone());
    Some(Ok(page(&esc(&title), body, 4, sysver)))
}
