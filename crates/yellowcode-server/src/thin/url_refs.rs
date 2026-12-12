use md_model::{ChildTag, Configuration, MdKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct KeyField {
    pub(super) name: String,
    pub(super) type_name: String,
    pub(super) xml: String,
    pub(super) xsi: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RecordLink {
    pub(super) url: String,
    pub(super) register: String,
    pub(super) fields: Vec<KeyField>,
}

fn link_ref(h: &str) -> Option<String> {
    if h.len() != 32 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &h[24..32],
        &h[20..24],
        &h[16..20],
        &h[0..4],
        &h[4..16]
    ))
}

fn link_date(t: &str) -> Option<String> {
    if t.len() != 14 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}T{}:{}:{}",
        &t[0..4],
        &t[4..6],
        &t[6..8],
        &t[8..10],
        &t[10..12],
        &t[12..14]
    ))
}

fn decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let pair = [bytes.clone().next(), bytes.clone().nth(1)];
            if let [Some(h), Some(l)] = pair
                && let Some(v) = std::str::from_utf8(&[h, l])
                    .ok()
                    .and_then(|t| u8::from_str_radix(t, 16).ok())
            {
                out.push(v);
                bytes.nth(1);
                continue;
            }
        }
        out.push(b);
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(super) fn record_link(cfg: &Configuration, url: &str) -> Result<RecordLink, String> {
    let rest = url
        .strip_prefix("e1cib/data/РегистрСведений.")
        .ok_or_else(|| format!("the link {url}"))?;
    let (register, query) = rest.split_once('?').unwrap_or((rest, ""));
    let register = decode(register);
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::InformationRegister && o.name == register)
        .ok_or_else(|| format!("the link {url}: no register {register}"))?;
    let mut fields = Vec::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let (k, v) = (decode(k), decode(v));
        if k == "Период" {
            let xml = link_date(&v).ok_or_else(|| format!("the link {url}: the period {v}"))?;
            fields.push(KeyField {
                name: "Period".into(),
                type_name: "Дата".into(),
                xml,
                xsi: None,
            });
            continue;
        }
        let dim = o
            .children
            .iter()
            .find(|c| c.tag == ChildTag::Dimension && c.name == k)
            .ok_or_else(|| format!("the link {url}: the field {k}"))?;
        let types: Vec<String> = dim
            .type_desc()
            .map(|t| t.types.iter().map(|x| x.name.to_string()).collect())
            .unwrap_or_default();
        let field = match types.as_slice() {
            [only] if only == "xs:decimal" => {
                if v.is_empty()
                    || !v
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-')
                {
                    return Err(format!("the link {url}: the number {v}"));
                }
                KeyField {
                    name: k,
                    type_name: "Число".into(),
                    xml: v,
                    xsi: None,
                }
            }
            [only] => {
                let ru = ref_word(only).ok_or_else(|| {
                    format!("the link {url}: the dimension {k} of the type {only}")
                })?;
                let xml =
                    link_ref(&v).ok_or_else(|| format!("the link {url}: the reference {v}"))?;
                KeyField {
                    name: k,
                    type_name: ru,
                    xml,
                    xsi: None,
                }
            }
            [_, _, ..] => {
                let (ty, h) = v
                    .split_once(':')
                    .ok_or_else(|| format!("the link {url}: the value {v} of {k}"))?;
                let cfg_ty = types
                    .iter()
                    .find(|t| ref_word(t).as_deref() == Some(ty))
                    .ok_or_else(|| format!("the link {url}: the type {ty} of {k}"))?;
                let xml =
                    link_ref(h).ok_or_else(|| format!("the link {url}: the reference {h}"))?;
                KeyField {
                    name: k,
                    type_name: ty.to_string(),
                    xml,
                    xsi: Some(cfg_ty.clone()),
                }
            }
            [] => {
                return Err(format!(
                    "the link {url}: the dimension {k} without its type"
                ));
            }
        };
        fields.push(field);
    }
    let answer_url = if fields.iter().any(|f| f.xsi.is_some()) {
        let (head, q) = url.split_once('?').unwrap_or((url, ""));
        let pairs: Vec<String> = q
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|pair| {
                let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
                let composite = fields
                    .iter()
                    .any(|f| f.xsi.is_some() && f.name == decode(k));
                if composite {
                    format!("{k}={}", url_component(&decode(v)))
                } else {
                    pair.to_string()
                }
            })
            .collect();
        format!("{head}?{}", pairs.join("&"))
    } else {
        url.to_string()
    };
    Ok(RecordLink {
        url: answer_url,
        register,
        fields,
    })
}

fn ref_word(cfg_type: &str) -> Option<String> {
    let (kind, name) = cfg_type.strip_prefix("cfg:")?.split_once('.')?;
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

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

pub(super) fn item(l: &RecordLink, valid: bool) -> String {
    let mut out = format!(
        "<item><url>{}</url><val xsi:type=\"cfg:InformationRegisterRecordKey.{}\">",
        esc(&l.url),
        esc(&l.register)
    );
    for f in &l.fields {
        match &f.xsi {
            Some(t) => out.push_str(&format!(
                "<cfg:{0} xsi:type=\"{2}\">{1}</cfg:{0}>",
                esc(&f.name),
                esc(&f.xml),
                esc(t)
            )),
            None => out.push_str(&format!(
                "<cfg:{0}>{1}</cfg:{0}>",
                esc(&f.name),
                esc(&f.xml)
            )),
        }
    }
    out.push_str(&format!("</val><valid>{valid}</valid></item>"));
    out
}
