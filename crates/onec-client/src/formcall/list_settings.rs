use super::{FormRun, Opening};
use crate::body;
use crate::session::{RandomSource, Session, SessionError};

pub const LIST_SETTINGS_FORM: &str = "urn:form:md:21";

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_DL: &str = "http://v8.1c.ru/8.2/managed-application/dynamic-list";

const SETTINGS_PREFIXES: &[(&str, &str)] = &[
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
    ("dl", NS_DL),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSource {
    pub behaviour: String,
    pub kind: String,
    pub form_uuid: String,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListComposer {
    pub source: ListSource,
    pub settings: String,
    pub user_settings: String,
    pub fixed_settings: String,
}

fn element<'a>(s: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{tag}");
    let mut from = 0;
    loop {
        let at = from + s[from..].find(&open)?;
        let rest = &s[at + open.len()..];
        if !rest.starts_with([' ', '>', '/']) {
            from = at + open.len();
            continue;
        }
        let gt = rest.find('>')?;
        if rest[..gt].ends_with('/') {
            return Some((&rest[..gt - 1], ""));
        }
        let body = &rest[gt + 1..];
        let close = body.find(&format!("</{tag}>"))?;
        return Some((&rest[..gt], &body[..close]));
    }
}

fn attribute<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let at = attrs.find(&key)? + key.len();
    let end = attrs[at..].find('"')?;
    Some(&attrs[at..at + end])
}

fn without_item_ids(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find(" iID=\"") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 6..];
        rest = after.find('"').map_or("", |e| &after[e + 1..]);
    }
    out.push_str(rest);
    out
}

fn user_setting_kinds(user_settings: &str) -> Vec<&str> {
    let mut kinds = Vec::new();
    let mut depth = 0usize;
    let mut rest = user_settings;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let end = rest.find('>').unwrap_or(rest.len());
        let tag = &rest[..end];
        if let Some(name) = tag.strip_prefix('/') {
            if name.trim() == "dcsset:item" {
                depth = depth.saturating_sub(1);
            }
        } else if tag == "dcsset:item"
            || tag.starts_with("dcsset:item ")
            || tag.starts_with("dcsset:item/")
        {
            if depth == 0 {
                let ty = attribute(tag, "xsi:type").and_then(|t| t.strip_prefix("dcsset:"));
                kinds.push(ty.unwrap_or(""));
            }
            if !tag.ends_with('/') {
                depth += 1;
            }
        }
        rest = &rest[end.min(rest.len())..];
    }
    kinds
}

pub fn composer_of(raw: &str) -> Result<ListComposer, String> {
    let (_, composer) = element(raw, "dl:SettingsComposer")
        .ok_or("the value of the dynamic list has no settings composer")?;
    let (source_attrs, source) =
        element(composer, "dcsset:source").ok_or("the composer of the list has no source")?;
    let (id_attrs, id) =
        element(source, "dcsset:sourceID").ok_or("the source of the list has no id")?;
    let ty = attribute(id_attrs, "xsi:type").unwrap_or_default();
    if ty != "dl:ULSettingsSourceFormCreationParam" {
        return Err(format!(
            "the settings form of a list whose source is {ty:?} (not observed)"
        ));
    }
    let text = |tag: &str| {
        element(id, tag)
            .map(|(_, t)| t.to_string())
            .ok_or_else(|| format!("the source of the list has no {tag}"))
    };
    let part =
        |tag: &str| element(composer, tag).map_or_else(String::new, |(_, t)| without_item_ids(t));
    Ok(ListComposer {
        source: ListSource {
            behaviour: attribute(source_attrs, "behaviour")
                .unwrap_or("2")
                .to_string(),
            kind: text("dl:kind")?,
            form_uuid: text("dl:formUUID")?,
            data: text("dl:data")?,
        },
        settings: part("dcsset:settings"),
        user_settings: part("dcsset:userSettings"),
        fixed_settings: part("dcsset:fixedSettings"),
    })
}

impl ListComposer {
    pub fn field_uses(&self) -> Vec<u32> {
        user_setting_kinds(&self.user_settings)
            .into_iter()
            .filter_map(|k| match k {
                "Filter" => Some(2),
                "Order" => Some(5),
                "Selection" => Some(0),
                "SettingStructure" if self.source.behaviour == "2" => Some(1),
                _ => None,
            })
            .collect()
    }
}

fn settings_val(ty: &str, inner: &str) -> String {
    let mut decls = format!(" xmlns:dcsset=\"{NS_DCS_SETTINGS}\"");
    for (p, ns) in SETTINGS_PREFIXES {
        if inner.contains(&format!("{p}:")) {
            decls.push_str(&format!(" xmlns:{p}=\"{ns}\""));
        }
    }
    if inner.is_empty() {
        format!("<val{decls} xsi:type=\"dcsset:{ty}\"/>")
    } else {
        format!("<val{decls} xsi:type=\"dcsset:{ty}\">{inner}</val>")
    }
}

pub fn settings_form_request(c: &ListComposer) -> Vec<u8> {
    let s = &c.source;
    let source = format!(
        "<val xmlns:dcsset=\"{NS_DCS_SETTINGS}\" xsi:type=\"dcsset:AvailableSettingsSource\" behaviour=\"{}\">\
<dcsset:sourceID xmlns:dl=\"{NS_DL}\" xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>{}</dl:kind>\
<dl:formUUID>{}</dl:formUUID><dl:data>{}</dl:data></dcsset:sourceID></val>",
        s.behaviour, s.kind, s.form_uuid, s.data
    );
    let prms = [
        ("ИсточникДоступныхНастроек", source),
        ("Настройки", settings_val("Settings", &c.settings)),
        (
            "ПользовательскиеНастройки",
            settings_val("UserSettings", &c.user_settings),
        ),
        (
            "ФиксированныеНастройки",
            settings_val("Settings", &c.fixed_settings),
        ),
    ];
    let mut body = String::new();
    for (name, val) in prms {
        body.push_str(&format!("<prm><name>{name}</name>{val}</prm>"));
    }
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><id>{LIST_SETTINGS_FORM}</id><prms>{body}</prms><mw>0</mw>\
<mh>0</mh><pres>false</pres><trdata>false</trdata></request>"
    )
    .into_bytes()
}

fn composer_request(s: &ListSource, tail: &str) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><ulForm>\
<kind xmlns=\"{NS_DL}\">{}</kind><formUUID xmlns=\"{NS_DL}\">{}</formUUID><data xmlns=\"{NS_DL}\">{}</data></ulForm>\
<setupObjectPath/>{tail}</request>",
        s.kind, s.form_uuid, s.data
    )
    .into_bytes()
}

pub fn initial_info_request(s: &ListSource) -> Vec<u8> {
    composer_request(s, "")
}

pub fn child_fields_request(s: &ListSource, field_use: u32) -> Vec<u8> {
    composer_request(
        s,
        &format!(
            "<fieldUse>{field_use}</fieldUse><parentFieldPath/><levelCount>1</levelCount><orderType>1</orderType>\
<onlyWithUserAccess>true</onlyWithUserAccess><onlyWithFeatureAccess>true</onlyWithFeatureAccess>"
        ),
    )
}

const NS_CURRENT_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableField {
    pub path: String,
    pub title: String,
    pub types: Vec<String>,
}

fn top_items(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut at = 0usize;
    while let Some(lt) = s[at..].find('<') {
        let p = at + lt;
        let rest = &s[p + 1..];
        let gt = rest.find('>').map_or(s.len(), |g| p + 1 + g);
        let tag = &s[p + 1..gt.min(s.len())];
        if tag == "/item" {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                out.push(&s[start..p]);
            }
        } else if (tag == "item" || tag.starts_with("item ")) && !tag.ends_with('/') {
            if depth == 0 {
                start = gt + 1;
            }
            depth += 1;
        }
        at = gt.min(s.len());
        if at >= s.len() {
            break;
        }
    }
    out
}

pub fn child_fields_of(answer: &str) -> Vec<AvailableField> {
    let text = |item: &str, tag: &str| element(item, tag).map(|(_, t)| t.to_string());
    top_items(answer)
        .into_iter()
        .filter_map(|item| {
            let int = text(item, "dataPathInt")?;
            let path = text(item, "dataPathRus").unwrap_or(int);
            let title = text(item, "title").unwrap_or_else(|| path.clone());
            let mut types = Vec::new();
            if let Some((_, vt)) = element(item, "valueType") {
                let mut rest = vt;
                while let Some((attrs, ty)) = element(rest, "Type") {
                    let config = ty.split_once(':').filter(|(p, _)| {
                        attribute(attrs, &format!("xmlns:{p}")) == Some(NS_CURRENT_CONFIG)
                    });
                    types.push(match config {
                        Some((_, name)) => format!("cfg:{name}"),
                        None => ty.to_string(),
                    });
                    let end = rest.find("</Type>").map_or(rest.len(), |e| e + 7);
                    rest = &rest[end..];
                }
            }
            Some(AvailableField { path, title, types })
        })
        .collect()
}

fn field_use_of(kind: &str, behaviour: &str) -> Option<u32> {
    match kind {
        "Filter" => Some(2),
        "Order" => Some(5),
        "Selection" => Some(0),
        "SettingStructure" if behaviour == "2" => Some(1),
        _ => None,
    }
}

fn top_setting(us: &str, index: usize) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut seen = 0usize;
    let mut open = None;
    let mut at = 0usize;
    while let Some(lt) = us[at..].find('<') {
        let p = at + lt;
        let gt = p + us[p..].find('>')?;
        let tag = &us[p + 1..gt];
        if tag == "/dcsset:item" {
            depth = depth.saturating_sub(1);
            if depth == 0
                && let Some(s) = open.take()
            {
                return Some((s, p));
            }
        } else if tag == "dcsset:item" || tag == "dcsset:item/" || tag.starts_with("dcsset:item ") {
            if tag.ends_with('/') {
                if depth == 0 {
                    if seen == index {
                        return Some((gt + 1, gt + 1));
                    }
                    seen += 1;
                }
            } else {
                if depth == 0 {
                    if seen == index {
                        open = Some(gt + 1);
                    }
                    seen += 1;
                }
                depth += 1;
            }
        }
        at = gt + 1;
    }
    None
}

fn max_item_id(content: &str) -> u64 {
    let mut depth = 0usize;
    let mut max = 0u64;
    let mut at = 0usize;
    while let Some(lt) = content[at..].find('<') {
        let p = at + lt;
        let Some(g) = content[p..].find('>') else {
            break;
        };
        let tag = &content[p + 1..p + g];
        if tag == "/dcsset:item" {
            depth = depth.saturating_sub(1);
        } else if tag.starts_with("dcsset:item ") || tag == "dcsset:item" {
            if depth == 0
                && let Some(id) = attribute(tag, "iID").and_then(|v| v.parse().ok())
            {
                max = max.max(id);
            }
            if !tag.ends_with('/') {
                depth += 1;
            }
        }
        at = p + g + 1;
    }
    max
}

fn items_end(content: &str) -> usize {
    let mut depth = 0usize;
    let mut at = 0usize;
    while let Some(lt) = content[at..].find('<') {
        let p = at + lt;
        let Some(g) = content[p..].find('>') else {
            break;
        };
        let tag = &content[p + 1..p + g];
        if tag == "/dcsset:item" {
            depth = depth.saturating_sub(1);
        } else if tag.starts_with("dcsset:item ") || tag == "dcsset:item" {
            if !tag.ends_with('/') {
                depth += 1;
            }
        } else if depth == 0 && !tag.starts_with('/') {
            return p;
        }
        at = p + g + 1;
    }
    content.len()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddedItem {
    Order { title: String },
    Filter { title: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSettingsEdit {
    pub behaviour: String,
    pub user_settings: String,
    pub fields: Vec<(u32, Vec<AvailableField>)>,
    pub shown: Vec<usize>,
    pub current: Vec<(usize, usize)>,
    pub added: Vec<(usize, AddedItem)>,
    pub changed: bool,
    pub quick: bool,
}

pub type DrawnRows = Vec<(String, Vec<(&'static str, String)>)>;

pub const LIST_SETTINGS_COMPOSER: &str = "КомпоновщикНастроекПользовательскиеНастройки";

pub fn settings_element(name: &str, suffix: &str) -> Option<usize> {
    name.strip_prefix(LIST_SETTINGS_COMPOSER)?
        .strip_prefix("Элемент")?
        .strip_suffix(suffix)?
        .parse()
        .ok()
}

impl ListSettingsEdit {
    pub fn new(
        c: &ListComposer,
        user_settings: String,
        fields: Vec<(u32, Vec<AvailableField>)>,
    ) -> Self {
        ListSettingsEdit {
            behaviour: c.source.behaviour.clone(),
            user_settings,
            fields,
            shown: vec![0],
            current: Vec::new(),
            added: Vec::new(),
            changed: false,
            quick: false,
        }
    }

    fn kind(&self, element: usize) -> Option<&str> {
        user_setting_kinds(&self.user_settings)
            .get(element)
            .copied()
    }

    pub fn fields_of(&self, element: usize) -> Option<&[AvailableField]> {
        let u = field_use_of(self.kind(element)?, &self.behaviour)?;
        self.fields
            .iter()
            .find(|(k, _)| *k == u)
            .map(|(_, f)| f.as_slice())
    }

    pub fn show(&mut self, element: usize) {
        if !self.shown.contains(&element) {
            self.shown.push(element);
        }
    }

    pub fn pick(&mut self, element: usize, title: &str) -> Result<(), String> {
        let at = self
            .fields_of(element)
            .ok_or_else(|| {
                format!("the user setting {element} of the list has no available fields")
            })?
            .iter()
            .position(|f| f.title == title)
            .ok_or_else(|| format!("no available field {title:?}"))?;
        self.show(element);
        self.current.retain(|(e, _)| *e != element);
        self.current.push((element, at));
        Ok(())
    }

    pub fn current_field(&self, element: usize) -> Option<&AvailableField> {
        if !self.shown.contains(&element) {
            return None;
        }
        let at = self
            .current
            .iter()
            .find(|(e, _)| *e == element)
            .map_or(0, |(_, i)| *i);
        self.fields_of(element)?.get(at)
    }

    pub fn choose(&mut self, element: usize, new_id: &str) -> Result<Option<AddedItem>, String> {
        let Some(field) = self.current_field(element).cloned() else {
            return Ok(None);
        };
        let kind = self.kind(element).unwrap_or_default().to_string();
        let (start, end) = top_setting(&self.user_settings, element)
            .ok_or_else(|| format!("no user setting {element} of the list"))?;
        let content = &self.user_settings[start..end];
        let added = match kind.as_str() {
            "Order" => {
                let id = max_item_id(content) + 1;
                let item = format!(
                    "<dcsset:item xsi:type=\"dcsset:OrderItemField\" iID=\"{id}\"><dcsset:field>{}</dcsset:field>\
<dcsset:orderType>Asc</dcsset:orderType></dcsset:item>",
                    crate::xml::escape_text(&field.path)
                );
                let at = start + items_end(content);
                self.user_settings.insert_str(at, &item);
                AddedItem::Order { title: field.title }
            }
            "Filter" => {
                let ty = match field.types.as_slice() {
                    [t] if t.starts_with("cfg:") && t.contains("Ref.") => t.clone(),
                    other => {
                        return Err(format!(
                            "a field of the types {other:?} added to the filter of the list (its empty value: not observed)"
                        ));
                    }
                };
                let tail = items_end(content);
                if !content[tail..].contains("<dcsset:userSettingID>") {
                    return Err(
                        "a field added to a filter of the list without its own userSettingID (not observed)".into(),
                    );
                }
                let id = max_item_id(content) + 1;
                let item = format!(
                    "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"{id}\"><dcsset:left xsi:type=\"dcscor:Field\">\
{}</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType><dcsset:right xsi:type=\"{}\">\
00000000-0000-0000-0000-000000000000</dcsset:right><dcsset:userSettingID>{}</dcsset:userSettingID></dcsset:item>",
                    crate::xml::escape_text(&field.path),
                    crate::xml::escape_text(&ty),
                    crate::xml::escape_text(new_id)
                );
                self.user_settings.insert_str(start + tail, &item);
                self.quick = true;
                AddedItem::Filter { title: field.title }
            }
            other => {
                return Err(format!(
                    "a field of the available fields added to the user setting {other} of the list (not observed)"
                ));
            }
        };
        self.added.retain(|(e, _)| *e != element);
        self.added.push((element, added.clone()));
        self.changed = true;
        Ok(Some(added))
    }

    fn title_of(&self, element: usize, path: &str) -> String {
        self.fields_of(element)
            .and_then(|f| f.iter().find(|f| f.path == path))
            .map_or_else(|| path.to_string(), |f| f.title.clone())
    }

    pub fn rows(&self) -> DrawnRows {
        let mut out = Vec::new();
        for &e in &self.shown {
            let name = |suffix: &str| format!("{LIST_SETTINGS_COMPOSER}Элемент{e}{suffix}");
            if let Some(f) = self.current_field(e) {
                out.push((
                    name("ДоступныеПоляТаблица"),
                    vec![("Заголовок", f.title.clone())],
                ));
            }
            let added = self.added.iter().find(|(x, _)| *x == e).map(|(_, a)| a);
            match (self.kind(e), added) {
                (Some("Order"), Some(AddedItem::Order { title })) => {
                    out.push((name("Порядок"), order_row(title, "Asc", true)));
                }
                (Some("Order"), _) => {
                    let Some((s, end)) = top_setting(&self.user_settings, e) else {
                        continue;
                    };
                    let content = &self.user_settings[s..end];
                    if let Some(first) = top_items_dcsset(content).first() {
                        let field = element(first, "dcsset:field").map_or("", |(_, t)| t);
                        let dir = element(first, "dcsset:orderType").map_or("Asc", |(_, t)| t);
                        let used = element(first, "dcsset:use").is_none_or(|(_, t)| t != "false");
                        out.push((
                            name("Порядок"),
                            order_row(&self.title_of(e, field), dir, used),
                        ));
                    }
                }
                (Some("Filter"), Some(AddedItem::Filter { title })) => {
                    out.push((
                        name("Отбор"),
                        vec![
                            ("Использование", "Да".to_string()),
                            ("ЛевоеЗначение", title.clone()),
                            ("ВидСравнения", "Равно".to_string()),
                            ("Применение", "Обычное".to_string()),
                            ("РежимОтображения", "Быстрый доступ".to_string()),
                        ],
                    ));
                }
                (Some("Filter"), None) => {
                    out.push((name("Отбор"), vec![("Представление", "Отбор".to_string())]));
                }
                _ => {}
            }
        }
        out
    }
}

fn top_items_dcsset(content: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut open = 0usize;
    let mut at = 0usize;
    while let Some(lt) = content[at..].find('<') {
        let p = at + lt;
        let Some(g) = content[p..].find('>') else {
            break;
        };
        let end = p + g + 1;
        let tag = &content[p + 1..p + g];
        if tag == "/dcsset:item" {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                out.push(&content[open..end]);
            }
        } else if tag.starts_with("dcsset:item ") || tag == "dcsset:item" || tag == "dcsset:item/" {
            if tag.ends_with('/') {
                if depth == 0 {
                    out.push(&content[p..end]);
                }
            } else {
                if depth == 0 {
                    open = p;
                }
                depth += 1;
            }
        }
        at = end;
    }
    out
}

fn order_row(title: &str, dir: &str, used: bool) -> Vec<(&'static str, String)> {
    let dir = if dir == "Desc" {
        "По убыванию"
    } else {
        "По возрастанию"
    };
    vec![
        ("Использование", if used { "Да" } else { "Нет" }.to_string()),
        ("Поле", title.to_string()),
        ("ТипУпорядочивания", dir.to_string()),
    ]
}

pub fn unprefixed_user_settings(us: &str) -> Result<String, String> {
    if us.contains("<dcscor:") {
        return Err(
            "user settings with elements of dcscor in the changes of their composer (not observed)"
                .into(),
        );
    }
    let mut out = String::with_capacity(us.len());
    let mut rest = us;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let gt = rest[lt..].find('>').map_or(rest.len(), |g| lt + g + 1);
        let tag = &rest[lt..gt];
        let mut t = tag
            .replacen("</dcsset:", "</", 1)
            .replacen("<dcsset:", "<", 1)
            .replace("xsi:type=\"dcsset:", "xsi:type=\"");
        if !t.starts_with("</") && t.contains("\"dcscor:") {
            let name_end = t.find([' ', '>', '/']).unwrap_or(t.len());
            t.insert_str(
                name_end,
                " xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\"",
            );
        }
        if t.starts_with("<dcsset:") || t.starts_with("</dcsset:") {
            return Err(format!("the tag {tag} in user settings (not observed)"));
        }
        out.push_str(&t);
        rest = &rest[gt..];
    }
    out.push_str(rest);
    Ok(out)
}

fn composer_pchs(desc: u64, sin: u64, seq: u64, us: &str) -> String {
    format!(
        "<pchs sinDesc=\"{desc}\" sin=\"{sin}\" seq=\"{seq}\"><uo:structure><uo:v><SettingsComposer xmlns=\"{NS_DCS_SETTINGS}\">\
<userSettings>{us}</userSettings></SettingsComposer></uo:v></uo:structure></pchs>"
    )
}

const UNBOUND_PREFIXES: &[&str] = &["v8ui:", "pal:", "style:", "sys:", "web:", "win:"];

pub fn user_settings_of(raw: &str) -> Result<String, String> {
    let (_, composer) = element(raw, "dl:SettingsComposer")
        .ok_or("the value of the dynamic list has no settings composer")?;
    let inner = element(composer, "dcsset:userSettings").map_or("", |(_, t)| t);
    Ok(inner.to_string())
}

pub fn unbound_in_list_request(us: &str) -> Result<(), String> {
    match UNBOUND_PREFIXES.iter().find(|p| us.contains(**p)) {
        Some(p) => Err(format!(
            "the user settings of the list use the prefix {p} (its binding in the request of the list: not observed)"
        )),
        None => Ok(()),
    }
}

fn user_setting_items(s: &str) -> Vec<(std::ops::Range<usize>, String)> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut kind = String::new();
    let mut i = 0usize;
    while let Some(lt) = s[i..].find('<') {
        let at = i + lt;
        let Some(gt) = s[at..].find('>') else {
            break;
        };
        let tag = &s[at + 1..at + gt];
        let end = at + gt + 1;
        if tag == "/dcsset:item" {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                out.push((start..end, std::mem::take(&mut kind)));
            }
        } else if tag == "dcsset:item" || tag.starts_with("dcsset:item ") {
            let closed = tag.ends_with('/');
            if depth == 0 {
                start = at;
                kind = attribute(tag, "xsi:type").unwrap_or_default().to_string();
                if closed {
                    out.push((start..end, std::mem::take(&mut kind)));
                }
            }
            if !closed {
                depth += 1;
            }
        }
        i = end;
    }
    out
}

pub fn ordered_user_settings(user_settings: &str, field: &str) -> Result<String, String> {
    let items = user_setting_items(user_settings);
    let (range, _) = items
        .iter()
        .find(|(_, kind)| kind == "dcsset:Order")
        .ok_or("the order of a list whose user settings have no order: not observed")?;
    let order = &user_settings[range.clone()];
    let open_end = order.find('>').map_or(order.len(), |e| e + 1);
    if order[..open_end].ends_with("/>") {
        return Err(
            "the order of a list whose user settings have an empty order item: not observed".into(),
        );
    }
    let close = order.len() - "</dcsset:item>".len();
    let content = &order[open_end..close];
    let fields = user_setting_items(content);
    let same = |a: &str| a.to_lowercase() == field.to_lowercase();
    let mut old = None;
    for (r, kind) in &fields {
        let item = &content[r.clone()];
        if kind != "dcsset:OrderItemField" {
            return Err(format!(
                "the order of a list with an item {kind} changed by a click on a column: not observed"
            ));
        }
        if element(item, "dcsset:field").is_some_and(|(_, f)| same(f)) {
            old = element(item, "dcsset:orderType").map(|(_, t)| t.to_string());
        }
    }
    let ty = if old.as_deref() == Some("Asc") {
        "Desc"
    } else {
        "Asc"
    };
    let mut rest = String::new();
    let mut from = 0;
    for (r, _) in &fields {
        rest.push_str(&content[from..r.start]);
        from = r.end;
    }
    rest.push_str(&content[from..]);
    let new_order = format!(
        "{}<dcsset:item xsi:type=\"dcsset:OrderItemField\" iID=\"1\"><dcsset:field>{}</dcsset:field>\
<dcsset:orderType>{ty}</dcsset:orderType></dcsset:item>{rest}</dcsset:item>",
        &order[..open_end],
        crate::xml::escape_text(field)
    );
    Ok(format!(
        "{}{new_order}{}",
        &user_settings[..range.start],
        &user_settings[range.end..]
    ))
}

fn applied_pchs(desc: u64, sin: u64, seq: u64, version: u64) -> String {
    format!(
        "<pchs sinDesc=\"{desc}\" sin=\"{sin}\" seq=\"{seq}\"><uo:structure><uo:v><DynamicList xmlns=\"{NS_DL}\" \
ChangeState=\"0\"><SettingsComposer/><ChangesVersion>{version}</ChangesVersion></DynamicList></uo:v></uo:structure></pchs>"
    )
}

fn changed_pchs(desc: u64, sin: u64, seq: u64, user: &str, version: u64) -> Result<String, String> {
    let plain = unprefixed_user_settings(user)?;
    Ok(format!(
        "<pchs sinDesc=\"{desc}\" sin=\"{sin}\" seq=\"{seq}\"><uo:structure><uo:v><DynamicList xmlns=\"{NS_DL}\" \
ChangeState=\"1\"><SettingsComposer><userSettings xmlns=\"{NS_DCS_SETTINGS}\">{plain}</userSettings></SettingsComposer>\
<ChangesVersion>{version}</ChangesVersion></DynamicList></uo:v></uo:structure></pchs>"
    ))
}

fn with_user_settings(raw: &str, us: &str) -> Option<String> {
    let (open, close, inner) = if raw.contains("<dcsset:userSettings") {
        (
            "<dcsset:userSettings",
            "</dcsset:userSettings>",
            us.to_string(),
        )
    } else {
        (
            "<userSettings",
            "</userSettings>",
            unprefixed_user_settings(us).ok()?,
        )
    };
    let at = raw.find(open)?;
    let gt = at + raw[at..].find('>')?;
    if raw[..gt].ends_with('/') {
        return Some(format!(
            "{}>{inner}{close}{}",
            &raw[..gt - 1],
            &raw[gt + 1..]
        ));
    }
    let end = gt + raw[gt..].find(close)?;
    Some(format!("{}{inner}{}", &raw[..=gt], &raw[end..]))
}

impl FormRun {
    pub fn set_composer_user_settings(&mut self, us: &str) -> bool {
        self.set_composer_user_settings_over(None, us)
    }

    pub fn set_composer_user_settings_over(&mut self, before: Option<&str>, us: &str) -> bool {
        if let Some(old) = before {
            for a in &mut self.st.attrs {
                if let super::AttrValue::Other(raw) = &mut a.value
                    && raw.contains("<DynamicList")
                    && !raw.contains("userSettings")
                {
                    *raw = old.to_string();
                }
            }
        }
        let mut done = false;
        for a in &mut self.st.attrs {
            if let super::AttrValue::Other(raw) = &mut a.value
                && (raw.contains("<dcsset:userSettings") || raw.contains("<userSettings"))
                && let Some(new) = with_user_settings(raw, us)
            {
                *raw = new;
                done = true;
            }
        }
        done
    }
}

impl<R: RandomSource> Session<R> {
    pub fn new_setting_id(&mut self) -> Result<String, SessionError> {
        let mut b = self.rand::<16>()?;
        b[6] = (b[6] & 0x0f) | 0x40;
        b[8] = (b[8] & 0x3f) | 0x80;
        let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
        Ok(format!(
            "{}-{}-{}-{}-{}",
            &h[..8],
            &h[8..12],
            &h[12..16],
            &h[16..20],
            &h[20..]
        ))
    }

    pub fn form_list_settings_elements(
        &mut self,
        run: &mut FormRun,
        user_settings: &str,
    ) -> Result<usize, SessionError> {
        let us = unprefixed_user_settings(user_settings).map_err(super::FormError::Refused)?;
        let method = super::ServerMethod {
            name: "controller::updateUserSettingsFormElements".into(),
            function: false,
            params: 0,
            required: 0,
            place: super::MethodPlace::Server,
            export: false,
        };
        let pchs = composer_pchs(run.st.desc, run.st.sin, run.st.seq, &us);
        self.call_with_pchs(
            run,
            &crate::write::ObjectChange::default(),
            &method,
            &[],
            None,
            None,
            false,
            Some(pchs),
        )
    }

    pub fn form_list_settings_apply(
        &mut self,
        run: &mut FormRun,
        table: &str,
        settings_fid: &str,
        user_settings: &str,
        quick: Option<&ListSource>,
    ) -> Result<usize, SessionError> {
        let refused = |m: String| SessionError::from(super::FormError::Refused(m));
        let item = run
            .find_item(table)
            .map(|i| i.id)
            .ok_or_else(|| refused(format!("{table}: no table of the form")))?;
        if run.st.attrs.len() != 1 {
            return Err(refused(format!(
                "the settings of the list of a form of {} attributes applied (not observed)",
                run.st.attrs.len()
            )));
        }
        let form = run.list_form(item).ok_or_else(|| {
            refused(format!(
                "{table}: the table shows no dynamic list the form opened with"
            ))
        })?;
        let current = match run.current().table(item).and_then(|t| t.row.clone()) {
            Some(crate::value::Value::Ref(r)) => r,
            _ => {
                return Err(refused(format!(
                    "{table}: the settings of a list without a current row of a reference applied (not observed)"
                )));
            }
        };
        unbound_in_list_request(user_settings).map_err(refused)?;
        let types = run.list_type_index();
        let settings = format!("<dcsset:userSettings>{user_settings}</dcsset:userSettings>");
        let q = crate::dlist::DlistQuery {
            form: &form,
            forward: true,
            backward: false,
            page: 22,
            position: crate::dlist::Position::Applied(current),
            settings: Some((&settings, form.changes_version)),
            period: form.period.as_ref(),
            refresh: true,
            choice_mode: run.table_choice_mode(item),
        };
        let req = body::zstd_compress(&crate::dlist::dlist_query(&q));
        let h = self.headers("application/xml", true, true);
        let resp = self.step("dlist", "POST", "/e1cib/dlist?cmd=query", &h, &req, &[200])?;
        let portion = crate::dlist::parse_dlist_described(&Self::decoded(&resp)?, &types)?;
        run.replace_list_portion(item, &portion);
        let mut pchs = Some(applied_pchs(
            run.st.desc,
            run.st.sin,
            run.st.seq,
            form.changes_version,
        ));
        if let Some(source) = quick {
            let method = super::ServerMethod {
                name: format!("item::{table}::updateUserSettingsFormElements"),
                function: false,
                params: 0,
                required: 0,
                place: super::MethodPlace::Server,
                export: false,
            };
            self.call_with_pchs(
                run,
                &crate::write::ObjectChange::default(),
                &method,
                &[],
                None,
                None,
                false,
                pchs.take(),
            )?;
            self.list_settings_child_fields(source, 2)?;
        }
        let method = super::ServerMethod {
            name: format!("item::{table}::saveCurrentSelectedSettings"),
            function: false,
            params: 0,
            required: 0,
            place: super::MethodPlace::Server,
            export: false,
        };
        let raw = format!(
            "<m:pfc><m:id>{}</m:id></m:pfc>",
            crate::xml::escape_text(settings_fid)
        );
        self.call_with_pchs(
            run,
            &crate::write::ObjectChange::default(),
            &method,
            &[],
            Some(&raw),
            None,
            false,
            pchs,
        )
    }

    pub fn form_list_order(
        &mut self,
        run: &mut FormRun,
        table: &str,
        column: &str,
        step: &str,
    ) -> Result<usize, SessionError> {
        let refused = |m: String| SessionError::from(super::FormError::Refused(m));
        let item = run
            .find_item(table)
            .map(|i| i.id)
            .ok_or_else(|| refused(format!("{table}: no table of the form")))?;
        if run.st.attrs.len() != 1 {
            return Err(refused(format!(
                "the order of the list of a form of {} attributes changed (not observed)",
                run.st.attrs.len()
            )));
        }
        if run.list_dlp_attr(item, "pfni").is_some()
            || run.list_is_grouped(item)
            || run.list_is_tree(item)
        {
            return Err(refused(format!(
                "{table}: the order of a hierarchical, grouped or tree list changed by a click on a column (not observed)"
            )));
        }
        let form = run.list_form(item).ok_or_else(|| {
            refused(format!(
                "{table}: the table shows no dynamic list the form opened with"
            ))
        })?;
        let current = match run.current().table(item).and_then(|t| t.row.clone()) {
            Some(crate::value::Value::Ref(r)) if !r.is_empty() => Some(r),
            None => None,
            Some(other) => {
                return Err(refused(format!(
                    "{table}: the order of a list whose current row is {other:?} changed (not observed)"
                )));
            }
        };
        let want = step.to_lowercase();
        let field = form
            .descr
            .fields
            .iter()
            .find(|x| x.name_ru.to_lowercase() == want || x.name.to_lowercase() == want)
            .map(|x| {
                if x.name_ru.is_empty() {
                    x.name.clone()
                } else {
                    x.name_ru.clone()
                }
            })
            .ok_or_else(|| {
                refused(format!(
                    "{table}: the field {step} of the column {column} is not among the fields of the rows of the list"
                ))
            })?;
        let raw = run
            .list_raw_value(item)
            .ok_or_else(|| refused(format!("{table}: the list has no value of its settings")))?;
        let user = user_settings_of(raw).map_err(refused)?;
        let user = ordered_user_settings(&user, &field).map_err(refused)?;
        let version = form.changes_version + 5;
        let method = super::ServerMethod {
            name: format!("item::{table}::saveCurrentSelectedSettings"),
            function: false,
            params: 0,
            required: 0,
            place: super::MethodPlace::Server,
            export: false,
        };
        let Some(current) = current else {
            let pchs = changed_pchs(run.st.desc, run.st.sin, run.st.seq, &user, version)
                .map_err(refused)?;
            run.set_list_version(item, version);
            run.set_composer_user_settings(&user);
            run.set_list_order_unread(item);
            return self.call_with_pchs(
                run,
                &crate::write::ObjectChange::default(),
                &method,
                &[],
                None,
                None,
                false,
                Some(pchs),
            );
        };
        unbound_in_list_request(&user).map_err(refused)?;
        let types = run.list_type_index();
        let settings = format!("<dcsset:userSettings>{user}</dcsset:userSettings>");
        let q = crate::dlist::DlistQuery {
            form: &form,
            forward: true,
            backward: true,
            page: 22,
            position: crate::dlist::Position::Ordered(current, run.list_opened_from_start(item)),
            settings: Some((&settings, version)),
            period: form.period.as_ref(),
            refresh: true,
            choice_mode: run.table_choice_mode(item),
        };
        let req = body::zstd_compress(&crate::dlist::dlist_query(&q));
        let h = self.headers("application/xml", true, true);
        let resp = self.step("dlist", "POST", "/e1cib/dlist?cmd=query", &h, &req, &[200])?;
        let portion = crate::dlist::parse_dlist_described(&Self::decoded(&resp)?, &types)?;
        run.replace_list_portion(item, &portion);
        run.set_list_version(item, version);
        run.set_composer_user_settings(&user);
        run.current_mut().table_mut(item).column = Some(column.to_string());
        let pchs = applied_pchs(run.st.desc, run.st.sin, run.st.seq, version);
        self.call_with_pchs(
            run,
            &crate::write::ObjectChange::default(),
            &method,
            &[],
            None,
            None,
            false,
            Some(pchs),
        )
    }

    pub fn form_open_list_settings(
        &mut self,
        from: &FormRun,
        raw: &str,
    ) -> Result<(Opening, ListComposer), SessionError> {
        let c = composer_of(raw).map_err(super::FormError::Refused)?;
        let opening = self.form_open_request(from, &settings_form_request(&c))?;
        Ok((opening, c))
    }

    pub fn list_settings_fields(
        &mut self,
        s: &ListSource,
        field_uses: &[u32],
    ) -> Result<Vec<(u32, Vec<AvailableField>)>, SessionError> {
        let h = self.headers("application/xml", true, true);
        let req = body::zstd_compress(&initial_info_request(s));
        self.step(
            "dcs/getInitialInfo",
            "POST",
            "/e1cib/dcs?cmd=getInitialInfo",
            &h,
            &req,
            &[200],
        )?;
        let mut out = Vec::new();
        for u in field_uses {
            out.push((*u, self.list_settings_child_fields(s, *u)?));
        }
        Ok(out)
    }

    pub fn list_settings_child_fields(
        &mut self,
        s: &ListSource,
        field_use: u32,
    ) -> Result<Vec<AvailableField>, SessionError> {
        let h = self.headers("application/xml", true, true);
        let req = body::zstd_compress(&child_fields_request(s, field_use));
        let resp = self.step(
            "dcs/getChildFields",
            "POST",
            "/e1cib/dcs?cmd=getChildFields",
            &h,
            &req,
            &[200],
        )?;
        Ok(child_fields_of(&String::from_utf8_lossy(&Self::decoded(
            &resp,
        )?)))
    }
}
