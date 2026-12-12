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
        None => Err(format!("the help of the object without help {full}")),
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
