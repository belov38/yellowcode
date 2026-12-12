use crate::Fail;
use crate::rules::{Owner, Rules};
use crate::values::{self, Lines};
use crate::xml::{self, El, attr, esc, kid, kids, local, quote, xsi_type};
use std::collections::BTreeMap;

fn by_name<'a, 'i>(e: El<'a, 'i>) -> BTreeMap<String, Vec<El<'a, 'i>>> {
    let mut m: BTreeMap<String, Vec<El>> = BTreeMap::new();
    for c in kids(e) {
        m.entry(local(c).to_lowercase()).or_default().push(c);
    }
    m
}

fn owner<'r>(rules: &'r Rules, keys: &[String]) -> Result<&'r Owner, Fail> {
    keys.iter()
        .find_map(|k| rules.owners.get(k))
        .ok_or_else(|| Fail::rule(format!("{}: unknown owner", keys[0])))
}

fn default<'r>(rules: &'r Rules, keys: &[String], name: &str) -> Option<&'r str> {
    for k in keys {
        if let Some(o) = rules.owners.get(k) {
            if o.ambiguous.iter().any(|a| a == name) {
                continue;
            }
            if let Some(d) = o.defaults.get(name) {
                return Some(d);
            }
        }
    }
    None
}

fn indent(lines: Lines, tabs: &str) -> impl Iterator<Item = String> + '_ {
    lines.into_iter().map(move |l| format!("{tabs}{l}"))
}

fn refuse_unknown(o: &Owner, owner_name: &str, e: El, extra: &[&str]) -> Result<(), Fail> {
    for c in kids(e) {
        let n = local(c);
        let help = n == "help"
            && kids(c).all(|p| {
                local(p) == "pages"
                    && kids(p).all(|l| local(l) == "lang" && kids(l).next().is_none())
            });
        let picture = matches!(n, "mainSectionPicture" | "splash")
            && owner_name == "Configuration"
            && kids(c).next().is_none()
            && c.text().unwrap_or_default().trim().is_empty();
        let known = help
            || picture
            || o.order.iter().any(|p| p.eq_ignore_ascii_case(n))
            || extra.iter().any(|x| x.eq_ignore_ascii_case(n))
            || o.child_objects
                .iter()
                .flatten()
                .any(|g| g.edt.eq_ignore_ascii_case(n));
        if !known {
            let later = match n {
                "predefined" if !matches!(owner_name, "Catalog" | "ChartOfCharacteristicTypes") => {
                    Some("predefined data of this kind")
                }
                "content" if owner_name == "ExchangePlan" => {
                    Some("exchange plan content (stage E2)")
                }
                "help" => Some("help (stage E4)"),
                "mainSectionPicture" | "splash" => Some("pictures (stage E4)"),
                _ => None,
            };
            return Err(Fail::rule(match later {
                Some(what) => format!("{owner_name}: {what}"),
                None => format!("{owner_name}: element {n} without a rule"),
            }));
        }
    }
    Ok(())
}

pub(crate) fn props(rules: &Rules, keys: &[String], e: El) -> Result<Lines, Fail> {
    props_of(rules, keys, e, None)
}

fn props_of(
    rules: &Rules,
    keys: &[String],
    e: El,
    only: Option<&BTreeMap<String, Lines>>,
) -> Result<Lines, Fail> {
    let o = owner(rules, keys)?;
    let owner_name = keys[0].as_str();
    let kind = owner_name.rsplit('.').next().unwrap_or(owner_name);
    let ep = by_name(e);
    let mut out = Lines::new();
    for name in &o.order {
        if let Some(only) = only {
            match only.get(&name.to_lowercase()) {
                None => continue,
                Some(lines) if !lines.is_empty() => {
                    out.extend(lines.iter().cloned());
                    continue;
                }
                Some(_) => {}
            }
        }
        let Some(el) = ep.get(&name.to_lowercase()) else {
            let frag = default(rules, keys, name)
                .ok_or_else(|| Fail::rule(format!("{owner_name}.{name}: no default")))?;
            if !frag.is_empty() {
                out.extend(frag.split("\r\n").map(str::to_string));
            } else if only.is_some() {
                out.push(format!("<{name}/>"));
            }
            continue;
        };
        let one = (el.len() == 1).then(|| el[0]);
        let lines = match name.as_str() {
            "StandardAttributes" => standard(
                rules,
                owner_name,
                el,
                "StandardAttributes",
                "xr:StandardAttribute",
                "SA",
            )?,
            "StandardTabularSections" => standard(
                rules,
                owner_name,
                el,
                "StandardTabularSections",
                "xr:StandardTabularSection",
                "STS",
            )?,
            "ChoiceParameterLinks" => values::choice_links(name, el),
            "ChoiceParameters" => values::choice_params(name, el)?,
            "Characteristics" => values::characteristics(name, el)?,
            "UsedMobileApplicationFunctionalities" => {
                mobile(o, name, one.ok_or_else(|| Fail::rule("mobile"))?)?
            }
            "LinkByType" => {
                values::link_by_type(name, one.ok_or_else(|| Fail::rule("link by type"))?)?
            }
            "AllowedIncomingShareRequestTypes" => values::share_types(name, el)?,
            "XDTOPackages" => values::value_list(name, el)?,
            "XDTOReturningValueType" | "XDTOValueType" => {
                values::xdto_type(name, one.ok_or_else(|| Fail::rule("xdto type"))?)?
            }
            "Content" if kind == "CommonAttribute" => values::common_content(name, el)?,
            _ => match one {
                Some(x) if xsi_type(x) == Some("core:PictureRef") => {
                    values::picture(name, x, o.picture.get(name))?
                }
                Some(x)
                    if matches!(
                        xsi_type(x),
                        Some("core:ColorValue" | "core:FontValue" | "core:BorderValue")
                    ) =>
                {
                    values::style_value(name, x)?
                }
                Some(x) if matches!(xsi_type(x), Some("core:ColorDef" | "core:ColorRef")) => {
                    values::plain_color(name, x)?
                }
                _ if values::is_lstr(el) => values::lstr(name, el),
                Some(x) if values::is_type(x) => values::type_desc(name, x, &rules.types)?,
                Some(x) if values::is_value(x) => values::value(name, x)?,
                _ if o.lists.contains_key(name) && el.iter().all(|x| kids(*x).next().is_none()) => {
                    values::list(name, el, &o.lists[name])
                }
                Some(x) if kids(x).next().is_none() && xsi_type(x).is_none() => {
                    vec![values::scalar(name, x, o.maps.get(name))]
                }
                _ => return Err(Fail::rule(format!("{owner_name}.{name}: no converter"))),
            },
        };
        out.extend(lines);
    }
    Ok(out)
}

fn standard(
    rules: &Rules,
    owner_name: &str,
    el: &[El],
    list: &str,
    item: &str,
    base: &str,
) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{list}>")];
    for e in el {
        let nm = kid(*e, "name").unwrap_or_default();
        let keys = [
            format!("{owner_name}.{base}.{nm}"),
            format!("{base}.{nm}"),
            base.to_string(),
        ];
        refuse_unknown(owner(rules, &keys)?, &keys[0], *e, &["name"])?;
        let body = props(rules, &keys, *e)?;
        out.push(format!("\t<{item} name=\"{}\">", quote(&nm)));
        for l in body {
            out.push(format!("\t\t{}", xr_prefixed(&l)));
        }
        out.push(format!("\t</{item}>"));
    }
    out.push(format!("</{list}>"));
    Ok(out)
}

fn xr_prefixed(line: &str) -> String {
    let tabs = line.len() - line.trim_start_matches('\t').len();
    let (lead, rest) = line.split_at(tabs);
    let fix = |s: &str| -> String {
        let (open, name) = if let Some(n) = s.strip_prefix("</") {
            ("</", n)
        } else if let Some(n) = s.strip_prefix('<') {
            ("<", n)
        } else {
            return s.to_string();
        };
        if name.starts_with("v8:") || name.starts_with("xr:") || name.starts_with("app:") {
            s.to_string()
        } else {
            format!("{open}xr:{name}")
        }
    };
    let mut s = fix(rest);
    if let Some(pos) = s.rfind("</")
        && pos > 0
    {
        let (a, b) = s.split_at(pos);
        s = format!("{a}{}", fix(b));
    }
    format!("{lead}{s}")
}

fn mobile(o: &Owner, name: &str, e: El) -> Result<Lines, Fail> {
    let m = o
        .mobile
        .as_ref()
        .ok_or_else(|| Fail::rule("mobile functionalities"))?;
    let mut listed: BTreeMap<String, String> = BTreeMap::new();
    for x in kids(e) {
        match local(x) {
            "functionality" => {
                listed.insert(
                    kid(x, "functionality").unwrap_or_else(|| "Biometrics".into()),
                    kid(x, "use").unwrap_or_else(|| "false".into()),
                );
            }
            "permissionMessage" => {}
            other => return Err(Fail::rule(format!("mobile functionalities part {other}"))),
        }
    }
    let mut out = vec![format!("<{name}>")];
    for n in &m.order {
        let u = match listed.get(n) {
            Some(u) => u.clone(),
            None => m
                .default
                .get(n)
                .cloned()
                .ok_or_else(|| Fail::rule(format!("mobile functionality {n}")))?,
        };
        out.push("\t<app:functionality>".into());
        out.push(format!("\t\t<app:functionality>{n}</app:functionality>"));
        out.push(format!("\t\t<app:use>{u}</app:use>"));
        out.push("\t</app:functionality>".into());
    }
    for x in kids(e).filter(|x| local(*x) == "permissionMessage") {
        out.push("\t<app:permissionMessage>".into());
        out.push(format!(
            "\t\t<app:permission>{}</app:permission>",
            kid(x, "permission").unwrap_or_default()
        ));
        let d: Vec<El> = kids(x).filter(|c| local(*c) == "description").collect();
        out.extend(indent(values::lstr("app:description", &d), "\t\t"));
        out.push("\t</app:permissionMessage>".into());
    }
    out.push(format!("</{name}>"));
    Ok(out)
}

fn child_name(x: El) -> String {
    if let Some(n) = kid(x, "name") {
        return n;
    }
    let t = x.text().unwrap_or_default();
    esc(t.split_once('.').map_or(t, |(_, n)| n))
}

const ADOPTED_WITH_TYPE: [(&str, &str); 2] = [
    ("AccountingRegister.Resource", "Balance"),
    ("FilterCriterion", "Content"),
];

fn adopted_props(rules: &Rules, owner_key: &str, o: &Owner, e: El) -> Result<Lines, Fail> {
    let ext = kids(e)
        .find(|c| local(*c) == "extension")
        .ok_or_else(|| Fail::rule(format!("{owner_key}: adopted without its extension")))?;
    let mut only: BTreeMap<String, Lines> = BTreeMap::new();
    let mut origin = false;
    for c in kids(ext) {
        let n = local(c);
        let text = c.text().unwrap_or_default().trim();
        match (n, text) {
            ("extendedConfigurationObject", "Checked") => origin = true,
            ("typeExtension", _) => {
                if !o.order.iter().any(|p| p == "Type") || only.contains_key("type") {
                    return Err(Fail::rule(format!(
                        "{owner_key}: type extension of no type"
                    )));
                }
                if kids(e).any(|z| local(z) == "type") {
                    return Err(Fail::rule(format!(
                        "{owner_key}: a type besides its extension"
                    )));
                }
                let mut names = Vec::new();
                let mut quals = Vec::new();
                for t in kids(c) {
                    match local(t) {
                        "types" => {
                            let parts: Vec<&str> = kids(t).map(local).collect();
                            if parts != ["state", "type"]
                                || kid(t, "state").as_deref() != Some("Checked")
                            {
                                return Err(Fail::rule(format!(
                                    "{owner_key}: type extension shape"
                                )));
                            }
                            names.push(
                                kids(t)
                                    .find(|z| local(*z) == "type")
                                    .and_then(|z| z.text())
                                    .unwrap_or_default()
                                    .to_string(),
                            );
                        }
                        q @ ("numberQualifiers" | "stringQualifiers" | "dateQualifiers"
                        | "binaryQualifiers")
                            if !quals.iter().any(|x: &El| local(*x) == q) =>
                        {
                            quals.push(t)
                        }
                        other => {
                            return Err(Fail::rule(format!("{owner_key}: type extension {other}")));
                        }
                    }
                }
                let lines = if names.is_empty() && quals.is_empty() {
                    vec!["<Type/>".to_string()]
                } else if names.is_empty() {
                    return Err(Fail::rule(format!("{owner_key}: qualifiers without types")));
                } else {
                    values::type_desc_of("Type", &names, &quals, &rules.types)?
                };
                only.insert("type".into(), lines);
                if let Some((_, implied)) = ADOPTED_WITH_TYPE.iter().find(|(o, _)| *o == owner_key)
                {
                    return Err(Fail::rule(format!(
                        "{owner_key}: {implied} of an adopted object comes from the base configuration"
                    )));
                }
            }
            (_, "Checked")
                if !matches!(n, "name" | "comment" | "objectBelonging")
                    && o.order.iter().any(|p| p.eq_ignore_ascii_case(n)) =>
            {
                only.entry(n.to_lowercase()).or_default();
            }
            _ => {
                return Err(Fail::rule(format!(
                    "{owner_key}: adopted property {n} {text}"
                )));
            }
        }
    }
    if !origin {
        return Err(Fail::rule(format!(
            "{owner_key}: adopted object not checked"
        )));
    }
    for c in kids(e) {
        let n = local(c);
        let known = matches!(
            n,
            "name" | "objectBelonging" | "extension" | "comment" | "producedTypes"
        ) || only.contains_key(&n.to_lowercase())
            || o.child_objects
                .iter()
                .flatten()
                .any(|g| g.edt.eq_ignore_ascii_case(n));
        if !known {
            return Err(Fail::rule(format!("{owner_key}: adopted element {n}")));
        }
    }
    let origin_id = e
        .attribute("extendedConfigurationObject")
        .map(xml::esc_attr)
        .ok_or_else(|| Fail::rule(format!("{owner_key}: no extended object")))?;
    let comment = kid(e, "comment").unwrap_or_default();
    let mut out = vec![
        "<ObjectBelonging>Adopted</ObjectBelonging>".to_string(),
        format!("<Name>{}</Name>", kid(e, "name").unwrap_or_default()),
        if comment.is_empty() {
            "<Comment/>".into()
        } else {
            format!("<Comment>{comment}</Comment>")
        },
        format!("<ExtendedConfigurationObject>{origin_id}</ExtendedConfigurationObject>"),
    ];
    out.extend(props_of(rules, &[owner_key.to_string()], e, Some(&only))?);
    Ok(out)
}

pub(crate) fn object(
    rules: &Rules,
    owner_key: &str,
    tag: &str,
    e: El,
    names: &[String],
) -> Result<Lines, Fail> {
    let extension_root = owner_key == "Configuration"
        && kids(e).any(|c| local(c) == "objectBelonging" && c.text() == Some("Adopted"));
    let owner_key = if extension_root {
        "ExtensionConfiguration"
    } else {
        owner_key
    };
    let o = owner(rules, &[owner_key.to_string()])?;
    let extra: &[&str] = if owner_key == "Subsystem" {
        &["producedTypes", "containedObjects", "parentSubsystem"]
    } else {
        &["producedTypes", "containedObjects"]
    };
    let mut extra = extra.to_vec();
    if matches!(owner_key, "Catalog" | "ChartOfCharacteristicTypes") {
        extra.push("predefined");
    }
    if owner_key == "ExchangePlan" {
        extra.push("content");
    }
    if owner_key == "CommonPicture" {
        extra.push("transparentPixel");
    }
    if extension_root {
        let ext = kids(e).find(|c| local(*c) == "extension");
        if let Some(c) = ext.into_iter().flat_map(kids).find(|c| {
            c.text().map(str::trim) != Some("Checked")
                || !o.order.iter().any(|p| p.eq_ignore_ascii_case(local(*c)))
        }) {
            return Err(Fail::rule(format!("extension: controlled {}", local(c))));
        }
        extra.push("objectBelonging");
        extra.push("extension");
    }
    let adopted = !extension_root
        && owner_key != "Configuration"
        && kids(e).any(|c| local(c) == "objectBelonging" && c.text() == Some("Adopted"));
    let body = if adopted {
        adopted_props(rules, owner_key, o, e)?
    } else {
        refuse_unknown(o, owner_key, e, &extra)?;
        props(rules, &[owner_key.to_string()], e)?
    };
    let mut names = names.to_vec();
    names.push(kid(e, "name").unwrap_or_default());
    let uuid = e
        .attribute("uuid")
        .map(xml::esc_attr)
        .ok_or_else(|| Fail::rule(format!("{owner_key}: no uuid")))?;
    let mut out = vec![format!("<{tag} uuid=\"{uuid}\">")];
    if adopted && o.generated.is_empty() {
        out.push("\t<InternalInfo/>".into());
    }
    if !o.generated.is_empty() {
        let produced: BTreeMap<&str, El> = kids(e)
            .find(|c| local(*c) == "producedTypes")
            .map(|p| kids(p).map(|c| (local(c), c)).collect())
            .unwrap_or_default();
        out.push("\t<InternalInfo>".into());
        for g in &o.generated {
            match (&g.raw, &g.type_name, &g.edt) {
                (Some(raw), _, _) if raw == "xr:ThisNode" => {
                    if let Some(n) = e.attribute("thisNode").map(xml::esc_attr) {
                        out.push(format!("\t\t<xr:ThisNode>{n}</xr:ThisNode>"));
                    }
                }
                (Some(raw), _, _) if raw == "xr:ContainedObject" => {
                    for c in kids(e).filter(|c| local(*c) == "containedObjects") {
                        out.push("\t\t<xr:ContainedObject>".into());
                        out.push(format!(
                            "\t\t\t<xr:ClassId>{}</xr:ClassId>",
                            attr(c, "classId")
                        ));
                        out.push(format!(
                            "\t\t\t<xr:ObjectId>{}</xr:ObjectId>",
                            attr(c, "objectId")
                        ));
                        out.push("\t\t</xr:ContainedObject>".into());
                    }
                }
                (Some(raw), _, _) => {
                    return Err(Fail::rule(format!("{owner_key}: InternalInfo {raw}")));
                }
                (None, Some(t), Some(edt)) => {
                    let c = produced
                        .get(edt.as_str())
                        .ok_or_else(|| Fail::rule(format!("{owner_key}: no {edt}")))?;
                    out.push(format!(
                        "\t\t<xr:GeneratedType name=\"{t}.{}\" category=\"{}\">",
                        quote(&names.join(".")),
                        g.category.as_deref().unwrap_or_default()
                    ));
                    out.push(format!(
                        "\t\t\t<xr:TypeId>{}</xr:TypeId>",
                        attr(*c, "typeId")
                    ));
                    out.push(format!(
                        "\t\t\t<xr:ValueId>{}</xr:ValueId>",
                        attr(*c, "valueTypeId")
                    ));
                    out.push("\t\t</xr:GeneratedType>".into());
                }
                _ => return Err(Fail::rule(format!("{owner_key}: generated type pattern"))),
            }
        }
        out.push("\t</InternalInfo>".into());
    }
    out.push("\t<Properties>".into());
    out.extend(indent(body, "\t\t"));
    out.push("\t</Properties>".into());
    if let Some(groups) = &o.child_objects {
        let ch = by_name(e);
        let mut items = Lines::new();
        for g in groups {
            for c in ch
                .get(&g.edt.to_lowercase())
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                let child_key = format!("{owner_key}.{}", g.tag);
                if g.inline {
                    items.extend(object(rules, &child_key, &g.tag, *c, &names)?);
                } else {
                    items.push(format!("<{0}>{1}</{0}>", g.tag, child_name(*c)));
                }
            }
        }
        if items.is_empty() {
            out.push("\t<ChildObjects/>".into());
        } else {
            out.push("\t<ChildObjects>".into());
            out.extend(indent(items, "\t\t"));
            out.push("\t</ChildObjects>".into());
        }
    }
    out.push(format!("</{tag}>"));
    Ok(out)
}
