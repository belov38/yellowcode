use crate::Fail;
use crate::values::{self, DEPTH, Lines};
use crate::xml::{El, esc, kid, kids, local, xsi_type};
use std::collections::BTreeMap;

const CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

fn item(e: El, kind: &str, types: &BTreeMap<String, String>) -> Result<Lines, Fail> {
    for c in kids(e) {
        if !matches!(
            local(c),
            "name" | "description" | "code" | "type" | "isFolder" | "content"
        ) {
            return Err(Fail::rule(format!("predefined item element {}", local(c))));
        }
    }
    let id = e
        .attribute("id")
        .ok_or_else(|| Fail::rule("predefined item without id"))?;
    let mut out = vec![format!("<Item id=\"{}\">", crate::xml::esc_attr(id))];
    out.push(format!(
        "\t<Name>{}</Name>",
        kid(e, "name").unwrap_or_default()
    ));
    let code = kids(e).find(|c| local(*c) == "code");
    out.push(match code {
        None => "\t<Code/>".into(),
        Some(c) => {
            let text = match xsi_type(c) {
                Some(_) => kid(c, "value").unwrap_or_default(),
                None => esc(c.text().unwrap_or_default()),
            };
            match xsi_type(c) {
                Some("core:NumberValue") => {
                    format!("\t<Code xsi:type=\"xs:decimal\">{text}</Code>")
                }
                None | Some("core:StringValue") if text.is_empty() => "\t<Code/>".into(),
                None | Some("core:StringValue") => format!("\t<Code>{text}</Code>"),
                Some(other) => return Err(Fail::rule(format!("predefined code {other}"))),
            }
        }
    });
    let d = kid(e, "description").unwrap_or_default();
    out.push(if d.is_empty() {
        "\t<Description/>".into()
    } else {
        format!("\t<Description>{d}</Description>")
    });
    if kind == "ChartOfCharacteristicTypes" {
        let t = kids(e)
            .find(|c| local(*c) == "type")
            .ok_or_else(|| Fail::rule("predefined item without a type"))?;
        for l in values::type_desc("Type", t, types)? {
            let l = match l.strip_prefix("\t<v8:Type>cfg:") {
                Some(rest) => format!("\t<v8:Type xmlns:d{DEPTH}p1=\"{CFG}\">d{DEPTH}p1:{rest}"),
                None if l.contains("cfg:") => return Err(Fail::rule("predefined type set")),
                None => l,
            };
            out.push(format!("\t{l}"));
        }
    } else if kids(e).any(|c| local(c) == "type") {
        return Err(Fail::rule("predefined type of this kind"));
    }
    out.push(format!(
        "\t<IsFolder>{}</IsFolder>",
        kid(e, "isFolder").unwrap_or_else(|| "false".into())
    ));
    let children: Vec<El> = kids(e).filter(|c| local(*c) == "content").collect();
    if !children.is_empty() {
        out.push("\t<ChildItems>".into());
        for c in children {
            out.extend(
                item(c, kind, types)?
                    .into_iter()
                    .map(|l| format!("\t\t{l}")),
            );
        }
        out.push("\t</ChildItems>".into());
    }
    out.push("</Item>".into());
    Ok(out)
}

pub(crate) fn file(
    kind: &str,
    predefined: El,
    types: &BTreeMap<String, String>,
) -> Result<Vec<u8>, Fail> {
    let xsi = match kind {
        "Catalog" => "CatalogPredefinedItems",
        "ChartOfCharacteristicTypes" => "PlanOfCharacteristicKindPredefinedItems",
        other => return Err(Fail::rule(format!("predefined data of {other}"))),
    };
    let mut s = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<PredefinedData xmlns=\"http://v8.1c.ru/8.3/xcf/predef\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"{xsi}\" version=\"2.21\">\r\n"
    );
    for e in kids(predefined) {
        if local(e) != "items" {
            return Err(Fail::rule(format!("predefined element {}", local(e))));
        }
        for l in item(e, kind, types)? {
            let tabs = l.len() - l.trim_start_matches('\t').len() + 1;
            s.push('\t');
            s.push_str(&l.replace(DEPTH, &(tabs + 1).to_string()));
            s.push_str("\r\n");
        }
    }
    s.push_str("</PredefinedData>");
    Ok(s.into_bytes())
}

pub(crate) fn exchange_content(items: &[El]) -> Result<Vec<u8>, Fail> {
    let mut s = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<ExchangePlanContent xmlns=\"http://v8.1c.ru/8.3/xcf/extrnprops\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">\r\n",
    );
    for e in items {
        if kids(*e).any(|c| !matches!(local(c), "mdObject" | "autoRecord")) {
            return Err(Fail::rule("exchange plan content shape"));
        }
        let auto = kid(*e, "autoRecord").unwrap_or_else(|| "Deny".into());
        if !matches!(auto.as_str(), "Allow" | "Deny") {
            return Err(Fail::rule("exchange plan auto record"));
        }
        s.push_str(&format!(
            "\t<Item>\r\n\t\t<Metadata>{}</Metadata>\r\n\t\t<AutoRecord>{auto}</AutoRecord>\r\n\t</Item>\r\n",
            kid(*e, "mdObject").unwrap_or_default()
        ));
    }
    s.push_str("</ExchangePlanContent>");
    Ok(s.into_bytes())
}
