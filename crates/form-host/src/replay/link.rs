use appobj::model::ObjKind;
use md_model::{Configuration, MdKind};
use platform_catalog::messages::Lang;

fn kind_of_word(word: &str) -> Option<MdKind> {
    ObjKind::from_word(word).map(ObjKind::md_kind)
}

fn ref_type_local(kind: MdKind, name: &str) -> Option<String> {
    let k = ObjKind::from_word(match kind {
        MdKind::Catalog => "Catalog",
        MdKind::Document => "Document",
        MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypes",
        MdKind::ExchangePlan => "ExchangePlan",
        MdKind::ChartOfAccounts => "ChartOfAccounts",
        _ => return None,
    })?;
    Some(format!("{}Ref.{name}", k.name(Lang::En)))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkTarget {
    Form(String),
    Object { ref_type: String, uuid: [u8; 16] },
}

impl LinkTarget {
    pub fn into_form_target(self) -> onec_client::FormTarget {
        match self {
            LinkTarget::Form(k) => onec_client::FormTarget::Form(k),
            LinkTarget::Object { ref_type, uuid } => {
                let ty = onec_client::value::TypeName::parse(&format!("cfg:{ref_type}"));
                match ty.and_then(|t| {
                    onec_client::Ref::new(t, onec_client::Uuid::from_bytes(uuid)).ok()
                }) {
                    Some(reference) => onec_client::FormTarget::Object {
                        reference,
                        key: None,
                    },
                    None => onec_client::FormTarget::Form(String::new()),
                }
            }
        }
    }
}

fn uuid_of_idrref(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 {
        return None;
    }
    let mut h = [0u8; 16];
    for (i, b) in h.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    let mut u = [0u8; 16];
    u[..4].copy_from_slice(&h[12..]);
    u[4..6].copy_from_slice(&h[10..12]);
    u[6..8].copy_from_slice(&h[8..10]);
    u[8..].copy_from_slice(&h[..8]);
    Some(u)
}

pub fn link_target(cfg: &Configuration, link: &str) -> Result<LinkTarget, String> {
    let refuse = || format!("the link {link} is not implemented in the replica");
    let (path, query) = link.split_once('?').unwrap_or((link, ""));
    let (verb, name) = path
        .strip_prefix("e1cib/")
        .and_then(|p| p.split_once('/'))
        .ok_or_else(refuse)?;
    let parts: Vec<&str> = name.split('.').collect();
    let kind = parts.first().and_then(|w| kind_of_word(w));
    match verb {
        "app" => {
            if parts.len() >= 4 || parts.first() == Some(&"ОбщаяФорма") {
                return Ok(LinkTarget::Form(name.to_string()));
            }
            kind.ok_or_else(refuse)?;
            Ok(LinkTarget::Form(format!("{name}.Форма")))
        }
        "list" if parts.len() == 2 => Ok(LinkTarget::Form(format!("{name}.ФормаСписка"))),
        "data" if parts.len() == 2 => {
            let kind = kind.ok_or_else(refuse)?;
            let hex = query.split('&').find_map(|kv| kv.strip_prefix("ref="));
            match hex {
                Some(h) => {
                    let uuid = uuid_of_idrref(h).ok_or_else(refuse)?;
                    let local = ref_type_local(kind, parts[1]).ok_or_else(refuse)?;
                    let _ = cfg;
                    Ok(LinkTarget::Object {
                        ref_type: local,
                        uuid,
                    })
                }
                None => {
                    let word = match kind {
                        MdKind::InformationRegister => "ФормаЗаписи",
                        _ => "ФормаОбъекта",
                    };
                    Ok(LinkTarget::Form(format!("{name}.{word}")))
                }
            }
        }
        _ => Err(refuse()),
    }
}
