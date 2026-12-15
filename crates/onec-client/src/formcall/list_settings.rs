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

impl<R: RandomSource> Session<R> {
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
    ) -> Result<(), SessionError> {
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
        for u in field_uses {
            let h = self.headers("application/xml", true, true);
            let req = body::zstd_compress(&child_fields_request(s, *u));
            self.step(
                "dcs/getChildFields",
                "POST",
                "/e1cib/dcs?cmd=getChildFields",
                &h,
                &req,
                &[200],
            )?;
        }
        Ok(())
    }
}
