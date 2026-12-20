use crate::value::{TypeName, Value};

use super::FormError;

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_DCS_CORE: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const MARK: &str = ".SETTINGSCOMPOSER.USERSETTINGS[";

const WRAP: &str = "<w xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Use,
    Value,
}

pub(crate) fn parse_path(path: &str) -> Option<(&str, usize, Part)> {
    let upper = path.to_uppercase();
    let at = upper.find(MARK)?;
    let rest = &upper[at + MARK.len()..];
    let (index, part) = rest.split_once("].")?;
    let part = match part {
        "USE" => Part::Use,
        "VALUE" => Part::Value,
        _ => return None,
    };
    let head = path
        .char_indices()
        .nth(upper[..at].chars().count())
        .map_or(path.len(), |(i, _)| i);
    Some((&path[..head], index.parse().ok()?, part))
}

fn named(n: &roxmltree::Node, local: &str) -> bool {
    n.is_element() && n.tag_name().name() == local
}

fn read<T>(
    raw: &str,
    f: impl FnOnce(&str, roxmltree::Node) -> Result<T, String>,
) -> Result<T, String> {
    let text = format!("{WRAP}{raw}</w>");
    let doc = roxmltree::Document::parse(&text).map_err(|e| format!("the composer: {e}"))?;
    let user = doc
        .descendants()
        .find(|n| named(n, "userSettings"))
        .ok_or("the composer has no user settings")?;
    f(&text, user)
}

fn items<'a, 'i>(user: roxmltree::Node<'a, 'i>) -> Vec<roxmltree::Node<'a, 'i>> {
    let top: Vec<_> = user.children().filter(|n| named(n, "item")).collect();
    let inner: Vec<_> = top
        .iter()
        .flat_map(|t| {
            t.descendants()
                .skip(1)
                .filter(|n| named(n, "item") && n.children().any(|c| named(&c, "userSettingID")))
        })
        .collect();
    top.into_iter().chain(inner).collect()
}

fn value_name(item: &roxmltree::Node) -> Result<&'static str, String> {
    match item
        .attribute((NS_XSI, "type"))
        .map(|t| t.rsplit(':').next().unwrap_or(t))
    {
        Some("SettingsParameterValue") => Ok("value"),
        Some("FilterItemComparison") => Ok("right"),
        other => Err(format!(
            "the value of a user setting of the kind {} (not observed)",
            other.unwrap_or("?")
        )),
    }
}

pub(crate) fn current(raw: &str, index: usize, part: Part) -> Option<Value> {
    read(raw, |_, user| {
        let item = *items(user).get(index).ok_or("no item")?;
        Ok(match part {
            Part::Use => Some(Value::Bool(
                item.children()
                    .find(|n| named(n, "use"))
                    .and_then(|u| u.text())
                    != Some("false"),
            )),
            Part::Value => {
                let name = value_name(&item).unwrap_or("value");
                item.children().find(|n| named(n, name)).and_then(|v| {
                    let ty = TypeName::parse(v.attribute((NS_XSI, "type"))?)?;
                    let uuid = crate::value::Uuid::parse(v.text()?.trim()).ok()?;
                    crate::value::Ref::new(ty, uuid).ok().map(Value::Ref)
                })
            }
        })
    })
    .ok()
    .flatten()
}

fn span<'t>(text: &'t str, n: &roxmltree::Node) -> &'t str {
    &text[n.range()]
}

fn start_tag<'t>(text: &'t str, n: &roxmltree::Node) -> (&'t str, &'t str) {
    let all = span(text, n);
    let end = all.find('>').map_or(all.len(), |e| e + 1);
    let tag = &all[..end];
    let name = tag[1..]
        .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .next()
        .unwrap_or_default();
    (tag, name)
}

fn edited(text: &str, item: roxmltree::Node, part: Part, value: &Value) -> Result<String, String> {
    let all = span(text, &item);
    let base = item.range().start;
    let local = |n: &roxmltree::Node| {
        let r = n.range();
        (r.start - base, r.end - base)
    };
    let (used, new_value) = match (part, value) {
        (Part::Use, Value::Bool(b)) => (*b, None),
        (Part::Use, other) => {
            return Err(format!("the use of a user setting is not {other:?}"));
        }
        (Part::Value, v) => (true, Some(v)),
    };
    let core_use = item
        .attribute((NS_XSI, "type"))
        .is_some_and(|t| t.ends_with("SettingsParameterValue"));
    let elements: Vec<roxmltree::Node> = item.children().filter(|n| n.is_element()).collect();
    let (tag, qname) = start_tag(text, &item);
    let mut out = String::from(tag);
    if !used {
        out.push_str(if core_use {
            "<use xmlns=\"http://v8.1c.ru/8.1/data-composition-system/core\">false</use>"
        } else {
            "<use>false</use>"
        });
    }
    let value_el = value_name(&item).ok();
    let mut put_value = false;
    for c in &elements {
        if named(c, "use") {
            continue;
        }
        if let (Some(v), Some(name)) = (new_value, value_el)
            && named(c, name)
        {
            out.push_str(&value_xml(start_tag(text, c).1, v)?);
            put_value = true;
            continue;
        }
        let (s, e) = local(c);
        out.push_str(&all[s..e]);
    }
    if new_value.is_some() && !put_value {
        return Err("the user setting has no element of its value (not observed)".into());
    }
    out.push_str(&format!("</{qname}>"));
    Ok(out)
}

fn value_xml(qname: &str, v: &Value) -> Result<String, String> {
    let ty = v
        .type_name()
        .filter(|t| t.known_prefix().is_some())
        .ok_or_else(|| format!("a value of a user setting of an unknown type: {v:?}"))?;
    let text = v
        .lexical()
        .ok_or_else(|| format!("a value of a user setting without a text: {v:?}"))?;
    Ok(format!(
        "<{qname} xsi:type=\"{}\">{}</{qname}>",
        crate::xml::escape_attr(&ty.to_string()),
        crate::xml::escape_text(&text)
    ))
}

pub(crate) fn composer_with(raw: &str, edits: &[(usize, Part, Value)]) -> Result<String, String> {
    read(raw, |text, user| {
        let list: Vec<_> = user.children().filter(|n| named(n, "item")).collect();
        if let Some((i, _, _)) = edits.iter().find(|(i, _, _)| *i >= list.len()) {
            return Err(format!("no user setting {i} of the composer"));
        }
        let (tag, _) = start_tag(text, &user);
        let mut open = tag.trim_end_matches('>').trim_end_matches('/').to_string();
        if !open.contains("xmlns=") {
            open.push_str(&format!(" xmlns=\"{NS_DCS_SETTINGS}\""));
        }
        for (p, ns) in [
            ("xsi", NS_XSI),
            ("dcscor", NS_DCS_CORE),
            ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
        ] {
            if !open.contains(&format!("xmlns:{p}=")) {
                open.push_str(&format!(" xmlns:{p}=\"{ns}\""));
            }
        }
        let mut parts = String::new();
        for (i, item) in list.iter().enumerate() {
            let mut x = span(text, item).to_string();
            for (_, part, v) in edits.iter().filter(|(j, _, _)| *j == i) {
                let one = format!("{WRAP}{open}>{x}</userSettings></w>");
                let doc = roxmltree::Document::parse(&one).map_err(|e| format!("the item: {e}"))?;
                let it = doc
                    .descendants()
                    .find(|n| named(n, "item"))
                    .ok_or("the item")?;
                x = edited(&one, it, *part, v)?;
            }
            parts.push_str(&x);
        }
        Ok(format!(
            "<SettingsComposer xmlns=\"{NS_DCS_SETTINGS}\">{open}>{parts}</userSettings></SettingsComposer>"
        ))
    })
}

pub fn user_setting_value(view: &super::FormView, path: &str) -> Option<Value> {
    let (head, i, part) = parse_path(path)?;
    let a = view
        .attributes
        .iter()
        .find(|a| crate::write::named(&a.attribute.field, head))?;
    let super::AttrValue::Object { fields, .. } = &a.value else {
        return None;
    };
    let raw = fields.iter().find_map(|(f, c)| {
        let composer = f.name.as_deref() == Some("SettingsComposer")
            || f.name_ru.as_deref() == Some("КомпоновщикНастроек");
        match c {
            crate::object::Cell::Raw(s) if composer => Some(s.as_str()),
            _ => None,
        }
    })?;
    current(raw, i, part)
}

pub(crate) fn refused(path: &str, what: impl std::fmt::Display) -> FormError {
    super::refused(format!("{path}: {what}"))
}
