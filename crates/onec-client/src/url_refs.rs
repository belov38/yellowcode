use crate::dlist::RecordKey;
use crate::metadata::{MdKind, MdType};
use crate::value::{Ref, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordLink {
    pub url: String,
    pub presentation: String,
}

fn link_ref(r: &Ref) -> String {
    let text = r.uuid().to_string();
    let g: Vec<&str> = text.split('-').collect();
    match g.as_slice() {
        [a, b, c, d, e] => format!("{d}{e}{c}{b}{a}"),
        _ => text.replace('-', ""),
    }
}

fn ref_word(r: &Ref) -> Option<String> {
    let t = r.type_name();
    let (kind, name) = t.local().split_once('.')?;
    let word = match kind {
        "CatalogRef" => "СправочникСсылка",
        "DocumentRef" => "ДокументСсылка",
        "ChartOfCharacteristicTypesRef" => "ПланВидовХарактеристикСсылка",
        "ChartOfAccountsRef" => "ПланСчетовСсылка",
        "ExchangePlanRef" => "ПланОбменаСсылка",
        _ => return None,
    };
    Some(format!("{word}.{name}"))
}

fn url_component(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

pub fn record_link(
    key: &RecordKey,
    reg: &MdType,
    ref_text: impl Fn(&Ref) -> Option<String>,
) -> Result<RecordLink, String> {
    if reg.kind != MdKind::InformationRegister {
        return Err(format!(
            "the link of a record of {}.{} is not implemented (not observed)",
            reg.kind.en(),
            reg.name
        ));
    }
    let present = reg.present.clone().ok_or_else(|| {
        format!(
            "the register {} has no presentation of its record",
            reg.name
        )
    })?;
    let mut fields = Vec::new();
    let mut shown = Vec::new();
    for part in &key.parts {
        let name = part
            .name
            .as_deref()
            .ok_or("a field of the key of the record without its name")?;
        let unobserved = || {
            format!(
                "the field {name} of the link of a record of {}: not implemented (not observed)",
                reg.name
            )
        };
        if name == "Period" {
            let Value::Date(d) = &part.value else {
                return Err(unobserved());
            };
            let (y, mo, da, h, mi, s) = d.parts();
            if (h, mi, s) != (0, 0, 0) {
                return Err(unobserved());
            }
            fields.push(format!("Период={y:04}{mo:02}{da:02}000000"));
            shown.push(format!("{da:02}.{mo:02}.{y:04}"));
            continue;
        }
        let dim = reg
            .dims
            .iter()
            .find(|d| d.name == name)
            .ok_or_else(unobserved)?;
        match &part.value {
            Value::Ref(r) if !r.is_empty() => {
                let text = ref_text(r).ok_or_else(|| {
                    format!("the field {name} of the link of a record of {}: the list has no presentation of it", reg.name)
                })?;
                let value = if dim.type_name.is_some() {
                    link_ref(r)
                } else {
                    let word = ref_word(r).ok_or_else(unobserved)?;
                    url_component(&format!("{word}:{}", link_ref(r)))
                };
                fields.push(format!("{name}={value}"));
                shown.push(text);
            }
            Value::Number(n)
                if n.as_str().len() <= 3 && n.as_str().bytes().all(|b| b.is_ascii_digit()) =>
            {
                fields.push(format!("{name}={}", n.as_str()));
                shown.push(n.as_str().to_string());
            }
            _ => return Err(unobserved()),
        }
    }
    Ok(RecordLink {
        url: format!(
            "e1cib/data/РегистрСведений.{}?{}",
            reg.name,
            fields.join("&")
        ),
        presentation: format!("{present}: {}", shown.join(", ")),
    })
}

pub(crate) fn build_request(url: &str) -> Vec<u8> {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
         <urlRefs><item><url>{}</url></item></urlRefs></request>",
        crate::xml::escape_text(url)
    )
    .into_bytes()
}

pub(crate) fn answer_valid(body: &[u8]) -> bool {
    let text = String::from_utf8_lossy(body);
    text.contains("<valid>true</valid>")
}

impl crate::session::Session {
    pub fn list_record_link(
        &mut self,
        run: &crate::formcall::FormRun,
        table: i64,
    ) -> Result<Result<String, String>, crate::session::SessionError> {
        let Some(key) = run.current().table(table).and_then(|t| t.record.clone()) else {
            return Ok(Err("the list has no current record".into()));
        };
        let Some(name) = key
            .type_name
            .as_deref()
            .and_then(|t| t.split_once('.'))
            .map(|(_, n)| n.to_string())
        else {
            return Ok(Err("the record of the list has no type".into()));
        };
        let types = self.session_types("the link of a record")?;
        let Some(reg) = types.iter().find(|t| {
            t.name == name
                && matches!(
                    t.kind,
                    MdKind::InformationRegister | MdKind::AccumulationRegister
                )
        }) else {
            return Ok(Err(format!(
                "the register {name} is not in the types of the session"
            )));
        };
        let link = match record_link(&key, reg, |r| run.list_ref_text(table, r)) {
            Ok(l) => l,
            Err(e) => return Ok(Err(e)),
        };
        let req = crate::body::zstd_compress(&build_request(&link.url));
        let h = self.headers("application/xml", true, true);
        let resp = self.step("refs", "POST", "/e1cib/misc?cmd=refs", &h, &req, &[200])?;
        if !answer_valid(&Self::decoded(&resp)?) {
            return Ok(Err(format!(
                "the server does not know the link {} (not observed)",
                link.url
            )));
        }
        Ok(Ok(link.presentation))
    }
}
