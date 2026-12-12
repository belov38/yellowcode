use crate::Fail;
use crate::xml::{El, esc, kid, kids, local, quote, xsi_type};
use std::collections::BTreeMap;

pub(crate) type Lines = Vec<String>;

fn empty_or(name: &str, text: &str) -> String {
    if text.is_empty() {
        format!("<{name}/>")
    } else {
        format!("<{name}>{text}</{name}>")
    }
}

pub(crate) fn is_lstr(els: &[El]) -> bool {
    els.iter().all(|e| {
        let k: Vec<&str> = kids(*e).map(local).collect();
        k == ["key", "value"]
    })
}

pub(crate) fn lstr(name: &str, els: &[El]) -> Lines {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        out.push("\t<v8:item>".into());
        out.push(format!(
            "\t\t{}",
            empty_or("v8:lang", &kid(*e, "key").unwrap_or_default())
        ));
        out.push(format!(
            "\t\t{}",
            empty_or("v8:content", &kid(*e, "value").unwrap_or_default())
        ));
        out.push("\t</v8:item>".into());
    }
    out.push(format!("</{name}>"));
    out
}

const SIMPLE: [(&str, &str); 4] = [
    ("String", "xs:string"),
    ("Boolean", "xs:boolean"),
    ("Date", "xs:dateTime"),
    ("Number", "xs:decimal"),
];

pub(crate) fn is_type(e: El) -> bool {
    kids(e).next().is_some_and(|c| {
        matches!(
            local(c),
            "types"
                | "stringQualifiers"
                | "numberQualifiers"
                | "dateQualifiers"
                | "binaryQualifiers"
        )
    })
}

pub(crate) fn type_desc(
    name: &str,
    e: El,
    types: &BTreeMap<String, String>,
) -> Result<Lines, Fail> {
    let mut names = Vec::new();
    let mut quals = Vec::new();
    for c in kids(e) {
        match local(c) {
            "types" => names.push(c.text().unwrap_or_default().to_string()),
            "numberQualifiers" | "stringQualifiers" | "dateQualifiers" | "binaryQualifiers" => {
                quals.push(c)
            }
            other => return Err(Fail::rule(format!("type part {other}"))),
        }
    }
    type_desc_of(name, &names, &quals, types)
}

pub(crate) fn type_desc_of(
    name: &str,
    names: &[String],
    qual_els: &[El],
    types: &BTreeMap<String, String>,
) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{name}>")];
    let mut quals: BTreeMap<&str, El> = BTreeMap::new();
    for c in qual_els {
        quals.insert(local(*c), *c);
    }
    for v in names {
        let v = v.as_str();
        {
            {
                let key = match v.split_once('.') {
                    Some((cat, _)) => format!("cat:{cat}"),
                    None => v.to_string(),
                };
                if let Some(form) = types.get(&key) {
                    let (el, mut val) = form
                        .split_once('|')
                        .map(|(a, b)| (a.to_string(), b.to_string()))
                        .ok_or_else(|| Fail::rule("type table entry"))?;
                    if let Some((_, rest)) = v.split_once('.') {
                        val = format!("{val}.{}", esc(rest));
                    }
                    out.push(format!("\t<{el}>{val}</{el}>"));
                } else if let Some((_, x)) = SIMPLE.iter().find(|(k, _)| *k == v) {
                    out.push(format!("\t<v8:Type>{x}</v8:Type>"));
                } else {
                    return Err(Fail::rule(format!("type name {key}")));
                }
            }
        }
    }
    let flag = |q: El, k: &str| kid(q, k).as_deref() == Some("true");
    if let Some(q) = quals.get("numberQualifiers") {
        out.push("\t<v8:NumberQualifiers>".into());
        out.push(format!(
            "\t\t<v8:Digits>{}</v8:Digits>",
            kid(*q, "precision").unwrap_or_else(|| "0".into())
        ));
        out.push(format!(
            "\t\t<v8:FractionDigits>{}</v8:FractionDigits>",
            kid(*q, "scale").unwrap_or_else(|| "0".into())
        ));
        let sign = if flag(*q, "nonNegative") {
            "Nonnegative"
        } else {
            "Any"
        };
        out.push(format!("\t\t<v8:AllowedSign>{sign}</v8:AllowedSign>"));
        out.push("\t</v8:NumberQualifiers>".into());
    }
    if let Some(q) = quals.get("stringQualifiers") {
        out.push("\t<v8:StringQualifiers>".into());
        out.push(format!(
            "\t\t<v8:Length>{}</v8:Length>",
            kid(*q, "length").unwrap_or_else(|| "0".into())
        ));
        let fixed = if flag(*q, "fixed") {
            "Fixed"
        } else {
            "Variable"
        };
        out.push(format!("\t\t<v8:AllowedLength>{fixed}</v8:AllowedLength>"));
        out.push("\t</v8:StringQualifiers>".into());
    }
    if let Some(q) = quals.get("dateQualifiers") {
        out.push("\t<v8:DateQualifiers>".into());
        let f = kid(*q, "dateFractions").unwrap_or_else(|| "DateTime".into());
        out.push(format!("\t\t<v8:DateFractions>{f}</v8:DateFractions>"));
        out.push("\t</v8:DateQualifiers>".into());
    }
    if let Some(q) = quals.get("binaryQualifiers") {
        out.push("\t<v8:BinaryQualifiers>".into());
        out.push(format!(
            "\t\t<v8:Length>{}</v8:Length>",
            kid(*q, "length").unwrap_or_else(|| "0".into())
        ));
        let fixed = if flag(*q, "fixed") {
            "Fixed"
        } else {
            "Variable"
        };
        out.push(format!("\t\t<v8:AllowedLength>{fixed}</v8:AllowedLength>"));
        out.push("\t</v8:BinaryQualifiers>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

pub(crate) fn value(name: &str, e: El) -> Result<Lines, Fail> {
    let t = xsi_type(e).unwrap_or_default();
    if t == "core:UndefinedValue" {
        return Ok(vec![format!("<{name} xsi:nil=\"true\"/>")]);
    }
    let (xt, empty) = match t {
        "core:StringValue" => ("xs:string", Some("")),
        "core:NumberValue" => ("xs:decimal", Some("0")),
        "core:BooleanValue" => ("xs:boolean", Some("false")),
        "core:ReferenceValue" => ("xr:DesignTimeRef", Some("")),
        "core:DateValue" => ("xs:dateTime", None),
        other => return Err(Fail::rule(format!("value type {other}"))),
    };
    let text = match kid(e, "value") {
        Some(v) if !v.is_empty() => v,
        _ => empty
            .ok_or_else(|| Fail::rule(format!("empty {t}")))?
            .to_string(),
    };
    Ok(vec![if text.is_empty() {
        format!("<{name} xsi:type=\"{xt}\"/>")
    } else {
        format!("<{name} xsi:type=\"{xt}\">{text}</{name}>")
    }])
}

pub(crate) fn is_value(e: El) -> bool {
    xsi_type(e).is_some_and(|t| t.starts_with("core:") && t.ends_with("Value"))
}

pub(crate) fn scalar(name: &str, e: El, map: Option<&BTreeMap<String, String>>) -> String {
    let t = esc(e.text().unwrap_or_default());
    let v = map.and_then(|m| m.get(&t)).cloned().unwrap_or_else(|| {
        let version = t.split('.').count() == 3
            && t.split('.')
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
        if name.ends_with("CompatibilityMode") && version {
            format!("Version{}", t.replace('.', "_"))
        } else {
            t
        }
    });
    empty_or(name, &v)
}

pub(crate) fn choice_links(name: &str, els: &[El]) -> Lines {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        out.push("\t<xr:Link>".into());
        out.push(format!(
            "\t\t<xr:Name>{}</xr:Name>",
            kid(*e, "name").unwrap_or_default()
        ));
        out.push(format!(
            "\t\t<xr:DataPath xsi:type=\"xs:string\">{}</xr:DataPath>",
            kid(*e, "field").unwrap_or_default()
        ));
        let change = kid(*e, "changeMode").unwrap_or_else(|| "Clear".into());
        out.push(format!("\t\t<xr:ValueChange>{change}</xr:ValueChange>"));
        out.push("\t</xr:Link>".into());
    }
    out.push(format!("</{name}>"));
    out
}

pub(crate) fn choice_params(name: &str, els: &[El]) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        if kids(*e).any(|c| !matches!(local(c), "name" | "value")) {
            return Err(Fail::rule("choice parameter shape"));
        }
        let v = kids(*e)
            .find(|c| local(*c) == "value")
            .ok_or_else(|| Fail::rule("choice parameter value"))?;
        out.push(format!(
            "\t<app:item name=\"{}\">",
            quote(&kid(*e, "name").unwrap_or_default())
        ));
        out.extend(
            value("app:value", v)?
                .into_iter()
                .map(|l| format!("\t\t{l}")),
        );
        out.push("\t</app:item>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

pub(crate) fn picture(
    name: &str,
    e: El,
    learned: Option<&BTreeMap<String, String>>,
) -> Result<Lines, Fail> {
    if xsi_type(e) != Some("core:PictureRef") {
        return Err(Fail::rule("picture kind"));
    }
    let r = kid(e, "picture").unwrap_or_default();
    let lt = match kid(e, "loadTransparent") {
        Some(v) => v,
        None => {
            let cat = r.split('.').next().unwrap_or_default();
            learned
                .and_then(|m| m.get(cat))
                .cloned()
                .ok_or_else(|| Fail::rule(format!("picture transparency of {cat}")))?
        }
    };
    Ok(vec![
        format!("<{name}>"),
        format!("\t<xr:Ref>{}</xr:Ref>", r),
        format!("\t<xr:LoadTransparent>{lt}</xr:LoadTransparent>"),
        format!("</{name}>"),
    ])
}

fn color(v: El) -> Result<String, Fail> {
    match xsi_type(v) {
        Some("core:ColorDef") => {
            if kids(v).any(|c| !matches!(local(c), "red" | "green" | "blue")) {
                return Err(Fail::rule("color shape"));
            }
            let c = |k: &str| -> Result<u8, Fail> {
                kid(v, k)
                    .unwrap_or_else(|| "0".into())
                    .parse()
                    .map_err(|_| Fail::rule("color component"))
            };
            Ok(format!(
                "#{:02X}{:02X}{:02X}",
                c("red")?,
                c("green")?,
                c("blue")?
            ))
        }
        Some("core:ColorRef") => {
            let c = kid(v, "color").unwrap_or_default();
            for (pre, xp) in [
                ("Style.", "style:"),
                ("Web.", "web:"),
                ("Palette.", "pal:"),
                ("Windows.", "win:"),
            ] {
                if let Some(rest) = c.strip_prefix(pre) {
                    return Ok(format!("{xp}{rest}"));
                }
            }
            Err(Fail::rule("color reference"))
        }
        other => Err(Fail::rule(format!("color {}", other.unwrap_or_default()))),
    }
}

fn num(t: &str) -> &str {
    t.strip_suffix(".0").unwrap_or(t)
}

pub(crate) fn style_value(name: &str, e: El) -> Result<Lines, Fail> {
    let v = kids(e).find(|c| local(*c) == "value");
    match (xsi_type(e), v) {
        (Some("core:ColorValue"), Some(v)) => Ok(vec![format!(
            "<{name} xsi:type=\"v8ui:Color\">{}</{name}>",
            color(v)?
        )]),
        (Some("core:FontValue"), Some(v)) => {
            let reference = match xsi_type(v) {
                Some("core:FontRef") => true,
                Some("core:FontDef") => false,
                _ => return Err(Fail::rule("font kind")),
            };
            const KNOWN: [&str; 8] = [
                "font",
                "faceName",
                "height",
                "bold",
                "italic",
                "underline",
                "strikeout",
                "scale",
            ];
            if kids(v).any(|c| !KNOWN.contains(&local(c))) {
                return Err(Fail::rule("font shape"));
            }
            let mut attrs = if reference {
                let f = kid(v, "font").unwrap_or_default();
                let s = f
                    .strip_prefix("Style.")
                    .ok_or_else(|| Fail::rule("font reference"))?;
                format!(" ref=\"style:{}\"", quote(s))
            } else {
                format!(
                    " faceName=\"{}\"",
                    quote(&kid(v, "faceName").unwrap_or_default())
                )
            };
            if let Some(h) = kid(v, "height") {
                attrs.push_str(&format!(" height=\"{}\"", quote(num(&h))));
            }
            for a in ["bold", "italic", "underline", "strikeout"] {
                match kid(v, a) {
                    Some(x) => attrs.push_str(&format!(" {a}=\"{}\"", quote(&x))),
                    None if !reference => attrs.push_str(&format!(" {a}=\"false\"")),
                    None => {}
                }
            }
            attrs.push_str(if reference {
                " kind=\"StyleItem\""
            } else {
                " kind=\"Absolute\""
            });
            match kid(v, "scale") {
                Some(x) => attrs.push_str(&format!(" scale=\"{}\"", quote(&x))),
                None if !reference => attrs.push_str(" scale=\"100\""),
                None => {}
            }
            Ok(vec![format!("<{name} xsi:type=\"v8ui:Font\"{attrs}/>")])
        }
        (Some("core:BorderValue"), Some(v)) if kids(v).next().is_none() => Ok(vec![
            format!("<{name} xsi:type=\"v8ui:Border\" width=\"0\">"),
            "\t<v8ui:style xsi:type=\"v8ui:ControlBorderType\">WithoutBorder</v8ui:style>".into(),
            format!("</{name}>"),
        ]),
        _ => Err(Fail::rule(format!(
            "style value {}",
            xsi_type(e).unwrap_or_default()
        ))),
    }
}

pub(crate) fn plain_color(name: &str, e: El) -> Result<Lines, Fail> {
    Ok(vec![format!("<{name}>{}</{name}>", color(e)?)])
}

pub(crate) fn characteristics(name: &str, els: &[El]) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        let k = |n: &str| kid(*e, n).unwrap_or_default();
        out.push("\t<xr:Characteristic>".into());
        out.push(format!(
            "\t\t<xr:CharacteristicTypes from=\"{}\">",
            quote(&k("characteristicTypes"))
        ));
        out.push(format!(
            "\t\t\t<xr:KeyField>{}</xr:KeyField>",
            k("keyField")
        ));
        out.push(format!(
            "\t\t\t<xr:TypesFilterField>{}</xr:TypesFilterField>",
            k("typesFilterField")
        ));
        match kids(*e).find(|c| local(*c) == "typesFilterValue") {
            Some(v) => out.extend(
                value("xr:TypesFilterValue", v)?
                    .into_iter()
                    .map(|l| format!("\t\t\t{l}")),
            ),
            None => out.push("\t\t\t<xr:TypesFilterValue xsi:nil=\"true\"/>".into()),
        }
        out.push(format!(
            "\t\t\t<xr:DataPathField>{}</xr:DataPathField>",
            k("dataPathField")
        ));
        out.push(format!(
            "\t\t\t<xr:MultipleValuesUseField>{}</xr:MultipleValuesUseField>",
            k("multipleValuesUseField")
        ));
        out.push("\t\t</xr:CharacteristicTypes>".into());
        out.push(format!(
            "\t\t<xr:CharacteristicValues from=\"{}\">",
            quote(&k("characteristicValues"))
        ));
        for f in [
            "objectField",
            "typeField",
            "valueField",
            "multipleValuesKeyField",
            "multipleValuesOrderField",
        ] {
            let tag = format!("xr:{}{}", f[..1].to_uppercase(), &f[1..]);
            out.push(format!("\t\t\t{}", empty_or(&tag, &k(f))));
        }
        out.push("\t\t</xr:CharacteristicValues>".into());
        out.push("\t</xr:Characteristic>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

pub(crate) fn link_by_type(name: &str, e: El) -> Result<Lines, Fail> {
    if kids(e).any(|c| !matches!(local(c), "field" | "linkItem")) {
        return Err(Fail::rule("link by type shape"));
    }
    Ok(vec![
        format!("<{name}>"),
        format!(
            "\t<xr:DataPath>{}</xr:DataPath>",
            kid(e, "field").unwrap_or_default()
        ),
        format!(
            "\t<xr:LinkItem>{}</xr:LinkItem>",
            kid(e, "linkItem").unwrap_or_else(|| "0".into())
        ),
        format!("</{name}>"),
    ])
}

pub(crate) fn share_types(name: &str, els: &[El]) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        if kids(*e).any(|c| {
            !matches!(
                local(c),
                "mime" | "uti" | "ext" | "processingVariant" | "isCustom"
            )
        }) {
            return Err(Fail::rule("share request type shape"));
        }
        let pv = match kid(*e, "processingVariant").as_deref() {
            Some("Edit") => "1",
            other => {
                return Err(Fail::rule(format!(
                    "share request processing {}",
                    other.unwrap_or_default()
                )));
            }
        };
        out.push("\t<v8:Value xsi:type=\"app:AllowedIncomingShareRequestType\">".into());
        for f in ["mime", "uti", "ext"] {
            out.push(format!(
                "\t\t{}",
                empty_or(&format!("app:{f}"), &kid(*e, f).unwrap_or_default())
            ));
        }
        out.push(format!(
            "\t\t<app:processingVariant xsi:type=\"xs:decimal\">{pv}</app:processingVariant>"
        ));
        out.push(format!(
            "\t\t<app:isCustom>{}</app:isCustom>",
            kid(*e, "isCustom").unwrap_or_else(|| "false".into())
        ));
        out.push("\t</v8:Value>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

pub(crate) fn xdto_type(name: &str, e: El) -> Result<Lines, Fail> {
    if kids(e).any(|c| !matches!(local(c), "name" | "nsUri")) {
        return Err(Fail::rule("xdto type shape"));
    }
    let n = kid(e, "name").unwrap_or_default();
    let uri = kid(e, "nsUri").unwrap_or_default();
    Ok(vec![match uri.as_str() {
        "http://www.w3.org/2001/XMLSchema" => format!("<{name}>xs:{n}</{name}>"),
        "http://v8.1c.ru/8.1/data/core" => format!("<{name}>v8:{n}</{name}>"),
        "http://v8.1c.ru/8.2/data/spreadsheet" => {
            format!("<{name} xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\">mxl:{n}</{name}>")
        }
        _ => format!(
            "<{name} xmlns:d{DEPTH}p1=\"{}\">d{DEPTH}p1:{n}</{name}>",
            quote(&uri)
        ),
    }])
}

pub(crate) const DEPTH: char = '\u{0}';

pub(crate) fn value_list(name: &str, els: &[El]) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        let v = kid(*e, "value").unwrap_or_default();
        let val = match xsi_type(*e) {
            Some("core:ReferenceValue") => {
                format!("<xr:Value xsi:type=\"xr:MDObjectRef\">{v}</xr:Value>")
            }
            Some("core:StringValue") if v.is_empty() => "<xr:Value xsi:type=\"xs:string\"/>".into(),
            Some("core:StringValue") => format!("<xr:Value xsi:type=\"xs:string\">{v}</xr:Value>"),
            other => {
                return Err(Fail::rule(format!(
                    "value list item {}",
                    other.unwrap_or_default()
                )));
            }
        };
        out.push("\t<xr:Item>".into());
        out.push("\t\t<xr:Presentation/>".into());
        out.push("\t\t<xr:CheckState>0</xr:CheckState>".into());
        out.push(format!("\t\t{val}"));
        out.push("\t</xr:Item>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

pub(crate) fn common_content(name: &str, els: &[El]) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        if kids(*e).any(|c| !matches!(local(c), "metadata" | "use")) {
            return Err(Fail::rule("common attribute content shape"));
        }
        out.push("\t<xr:Item>".into());
        out.push(format!(
            "\t\t<xr:Metadata>{}</xr:Metadata>",
            kid(*e, "metadata").unwrap_or_default()
        ));
        out.push(format!(
            "\t\t<xr:Use>{}</xr:Use>",
            kid(*e, "use").unwrap_or_else(|| "Auto".into())
        ));
        out.push("\t\t<xr:ConditionalSeparation/>".into());
        out.push("\t</xr:Item>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

pub(crate) fn list(name: &str, els: &[El], rule: &crate::rules::ListRule) -> Lines {
    let mut out = vec![format!("<{name}>")];
    for e in els {
        let t = esc(e.text().unwrap_or_default());
        let v = rule.map.get(&t).cloned().unwrap_or(t);
        out.push(format!("\t{}{v}{}", rule.pre, rule.post));
    }
    out.push(format!("</{name}>"));
    out
}
