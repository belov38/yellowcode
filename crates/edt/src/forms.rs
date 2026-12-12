use crate::Fail;
use crate::values::{self, DEPTH, Lines};
use crate::xml::{El, esc, esc_attr, kids, local, xsi_type};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

type Table = Vec<(Option<String>, Option<String>)>;

#[derive(Debug, Deserialize)]
pub(crate) struct FormRules {
    scalars: BTreeMap<String, BTreeMap<String, Scalar>>,
    order: BTreeMap<String, Vec<String>>,
    item_class: BTreeMap<String, String>,
    lstr_attrs: BTreeMap<String, Vec<(String, String)>>,
    form_types: BTreeMap<String, String>,
    transparency: BTreeMap<String, BTreeMap<String, u64>>,
    omitted: BTreeMap<String, Vec<String>>,
    seen: BTreeMap<String, Vec<String>>,
    events: BTreeMap<String, Vec<String>>,
    always: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Deserialize)]
struct Scalar {
    source: String,
    #[serde(default)]
    table: Table,
    #[serde(rename = "else")]
    else_source: Option<String>,
    #[serde(default)]
    else_table: Table,
}

impl FormRules {
    pub(crate) fn form_types(&self) -> &BTreeMap<String, String> {
        &self.form_types
    }
}

static FORM_RULES: OnceLock<Result<FormRules, String>> = OnceLock::new();

pub(crate) fn rules() -> Result<&'static FormRules, crate::Error> {
    FORM_RULES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../data/forms.json")).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| crate::Error::Rules(format!("forms: {e}")))
}

const FORM_HEADER: &str = "<Form xmlns=\"http://v8.1c.ru/8.3/xcf/logform\" xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:dcssch=\"http://v8.1c.ru/8.1/data-composition-system/schema\" xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" version=\"2.21\">";

const NESTED: [(&str, &str); 6] = [
    ("extendedTooltip", "ExtendedTooltip"),
    ("contextMenu", "ContextMenu"),
    ("autoCommandBar", "AutoCommandBar"),
    ("searchStringAddition", "SearchStringAddition"),
    ("viewStatusAddition", "ViewStatusAddition"),
    ("searchControlAddition", "SearchControlAddition"),
];

const FLAGS: [(&str, &str); 4] = [
    ("UserVisible", "userVisible"),
    ("View", "view"),
    ("Edit", "edit"),
    ("Use", "use"),
];

const LISTS: [(&str, &str, &str); 3] = [
    ("Attributes", "attributes", "Attribute"),
    ("Commands", "formCommands", "Command"),
    ("Parameters", "parameters", "Parameter"),
];

const ADDITION: [(&str, &str); 3] = [
    ("SearchStringAddition", "SearchStringRepresentation"),
    ("ViewStatusAddition", "ViewStatusRepresentation"),
    ("SearchControlAddition", "SearchControl"),
];

const HANDLED: [&str; 5] = ["name", "id", "type", "extinfo", "displayimportance"];

const STRUCTURAL: [(&str, &str); 19] = [
    ("items", "ChildItems"),
    ("handlers", "Events"),
    ("attributes", "Attributes"),
    ("formcommands", "Commands"),
    ("parameters", "Parameters"),
    ("columns", "Columns"),
    ("additionalcolumns", "Columns"),
    ("commandinterface", "CommandInterface"),
    ("rowfilter", "RowFilter"),
    ("associatedtableelementid", "AssociatedTableElementId"),
    ("excludedcommands", "CommandSet"),
    ("functionaloptions", "FunctionalOptions"),
    ("valuetype", "Type"),
    ("source", "AdditionSource"),
    ("period", "Period"),
    ("notdefaultusealwaysattributes", "UseAlways"),
    ("settingssaveddata", "Save"),
    ("itemvaluetype", "Settings"),
    ("formatted", "Title"),
];

const NS_URI: [(&str, &str); 2] = [
    ("mxl", "http://v8.1c.ru/8.2/data/spreadsheet"),
    ("fd", "http://v8.1c.ru/8.2/data/formatted-document"),
];
const D_URI: [(&str, &str); 3] = [
    ("Chart", "http://v8.1c.ru/8.2/data/chart"),
    (
        "FlowchartContextType",
        "http://v8.1c.ru/8.2/data/graphscheme",
    ),
    ("TextDocument", "http://v8.1c.ru/8.1/data/txtedt"),
];

const EXTERNAL_TYPES: [(&str, &str); 2] = [
    (
        "cat:ExternalDataProcessor",
        "v8:Type|cfg:ExternalDataProcessorObject",
    ),
    ("cat:ExternalReport", "v8:Type|cfg:ExternalReportObject"),
];

const SIMPLE: [(&str, &str); 4] = [
    ("String", "xs:string"),
    ("Boolean", "xs:boolean"),
    ("Date", "xs:dateTime"),
    ("Number", "xs:decimal"),
];

const COLOR: [(&str, &str); 4] = [
    ("Style.", "style:"),
    ("Web.", "web:"),
    ("Palette.", "pal:"),
    ("Windows.", "win:"),
];

struct Cx<'r, 'a, 'i> {
    r: &'r FormRules,
    types: &'r BTreeMap<String, String>,
    form: El<'a, 'i>,
    dcss: &'r BTreeMap<String, Vec<u8>>,
    used: std::cell::RefCell<BTreeSet<String>>,
}

fn fail(what: impl Into<String>) -> Fail {
    Fail::rule(what)
}

fn child<'a, 'i>(e: El<'a, 'i>, name: &str) -> Option<El<'a, 'i>> {
    kids(e).find(|c| local(*c) == name)
}

fn all<'a, 'i>(e: El<'a, 'i>, name: &'a str) -> impl Iterator<Item = El<'a, 'i>> + 'a
where
    'i: 'a,
{
    kids(e).filter(move |c| local(*c) == name)
}

fn raw<'a>(e: El<'a, '_>, name: &str) -> Option<&'a str> {
    child(e, name).map(|c| c.text().unwrap_or_default())
}

fn n_kids(e: El) -> usize {
    kids(e).count()
}

fn ext<'a, 'i>(e: El<'a, 'i>) -> Option<El<'a, 'i>> {
    child(e, "extInfo")
}

fn edt_child<'a, 'i>(e: El<'a, 'i>, name: &str) -> Option<El<'a, 'i>> {
    kids(e)
        .find(|c| local(*c).eq_ignore_ascii_case(name))
        .or_else(|| ext(e).and_then(|x| kids(x).find(|c| local(*c).eq_ignore_ascii_case(name))))
}

fn indent(lines: Lines, tabs: &str) -> impl Iterator<Item = String> + '_ {
    lines.into_iter().map(move |l| format!("{tabs}{l}"))
}

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn last_segment(src: &str) -> &str {
    src.rsplit('/').next().unwrap_or(src)
}

fn canon(c: El) -> String {
    let leaves: Vec<String> = c
        .descendants()
        .filter(|z| z.is_element() && *z != c)
        .map(|z| format!("{}={}", local(z), z.text().unwrap_or_default().trim()))
        .collect();
    format!("{}|{}", xsi_type(c).unwrap_or_default(), leaves.join(";"))
}

fn value_key(c: El) -> String {
    if n_kids(c) > 0 || xsi_type(c).is_some() {
        canon(c)
    } else {
        c.text().unwrap_or_default().trim().to_string()
    }
}

fn identity(t: &Table) -> bool {
    t.iter()
        .filter_map(|(k, v)| k.as_ref().map(|k| (k, v)))
        .all(|(k, v)| v.as_ref() == Some(k))
}

fn lookup<'t>(t: &'t Table, k: Option<&str>) -> Option<&'t Option<String>> {
    t.iter().find(|(kk, _)| kk.as_deref() == k).map(|(_, v)| v)
}

fn scalar_one(src: &str, table: &Table, e: El) -> Result<Option<String>, Fail> {
    if src == "extInfo@type" {
        let k = ext(e).map(|x| xsi_type(x).unwrap_or_default());
        return lookup(table, k)
            .map(|v| v.as_deref().map(esc))
            .ok_or_else(|| fail(format!("value {k:?} of {src}")));
    }
    let c = match src.strip_prefix("extInfo/") {
        Some(n) => ext(e).and_then(|x| child(x, n)),
        None => child(e, src),
    };
    let k = match c {
        Some(c) if n_kids(c) == 0 && xsi_type(c).is_none() => {
            Some(c.text().unwrap_or_default().trim())
        }
        _ => None,
    };
    if let Some(v) = lookup(table, k) {
        return Ok(v.as_deref().map(esc));
    }
    if let Some(k) = k
        && table
            .iter()
            .filter_map(|(kk, v)| kk.as_ref().map(|kk| (kk, v)))
            .all(|(kk, v)| v.is_none() || v.as_ref() == Some(kk))
    {
        return Ok(Some(esc(k)));
    }
    Err(fail(format!("value {k:?} of {src}")))
}

fn scalar_value(rule: &Scalar, e: El) -> Result<Option<String>, Fail> {
    match &rule.else_source {
        Some(other) if edt_child(e, last_segment(&rule.source)).is_none() => {
            scalar_one(other, &rule.else_table, e)
        }
        _ => scalar_one(&rule.source, &rule.table, e),
    }
}

fn lstr(tag: &str, attrs: &[(String, String)], els: &[El]) -> Lines {
    let a: String = attrs.iter().map(|(k, v)| format!(" {k}=\"{v}\"")).collect();
    let mut out = vec![format!("<{tag}{a}>")];
    for e in els {
        let lang = raw(*e, "key").map(esc).unwrap_or_default();
        let content = raw(*e, "value").map(esc).unwrap_or_default();
        out.push("\t<v8:item>".into());
        out.push(if lang.is_empty() {
            "\t\t<v8:lang/>".into()
        } else {
            format!("\t\t<v8:lang>{lang}</v8:lang>")
        });
        out.push(if content.is_empty() {
            "\t\t<v8:content/>".into()
        } else {
            format!("\t\t<v8:content>{content}</v8:content>")
        });
        out.push("\t</v8:item>".into());
    }
    out.push(format!("</{tag}>"));
    out
}

fn is_lstr(e: El) -> bool {
    kids(e).map(local).eq(["key", "value"])
}

fn color_text(e: El) -> Result<String, Fail> {
    let allowed: &[&str] = match xsi_type(e) {
        Some("core:ColorRef") => &["color"],
        _ => &["red", "green", "blue"],
    };
    if kids(e).any(|z| !allowed.contains(&local(z))) {
        return Err(fail("color shape"));
    }
    match xsi_type(e) {
        Some("core:ColorRef") => {
            let c = raw(e, "color").unwrap_or_default();
            for (a, b) in COLOR {
                if let Some(rest) = c.strip_prefix(a) {
                    return Ok(format!("{b}{}", esc(rest)));
                }
            }
            Err(fail("color ref"))
        }
        Some("core:ColorDef") => {
            let part = |k: &str| -> Result<u8, Fail> {
                raw(e, k)
                    .unwrap_or("0")
                    .trim()
                    .parse::<u8>()
                    .map_err(|_| fail("color component"))
            };
            Ok(format!(
                "#{:02X}{:02X}{:02X}",
                part("red")?,
                part("green")?,
                part("blue")?
            ))
        }
        other => Err(fail(format!("color {}", other.unwrap_or_default()))),
    }
}

fn flag(tag: &str, c: El) -> Result<Option<Lines>, Fail> {
    if kids(c).any(|z| !matches!(local(z), "common" | "for")) {
        return Err(fail("flag shape"));
    }
    let common = raw(c, "common").map(esc).unwrap_or_else(|| "false".into());
    let mut roles = Vec::new();
    for f in all(c, "for") {
        if kids(f).any(|z| !matches!(local(z), "role" | "value")) || all(f, "role").next().is_none()
        {
            return Err(fail("flag for something else than roles"));
        }
        let value = raw(f, "value")
            .filter(|v| !v.is_empty())
            .map(esc)
            .unwrap_or_else(|| "false".into());
        for r in all(f, "role") {
            roles.push(format!(
                "\t<xr:Value name=\"{}\">{value}</xr:Value>",
                esc_attr(r.text().unwrap_or_default())
            ));
        }
    }
    if common == "true" && roles.is_empty() {
        return Ok(None);
    }
    let mut out = vec![
        format!("<{tag}>"),
        format!("\t<xr:Common>{common}</xr:Common>"),
    ];
    out.extend(roles);
    out.push(format!("</{tag}>"));
    Ok(Some(out))
}

fn type_desc(cx: &Cx, tag: &str, e: El) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{tag}>")];
    let mut quals: BTreeMap<&str, El> = BTreeMap::new();
    for t in kids(e) {
        let n = local(t);
        if n == "types" {
            let v = t.text().unwrap_or_default();
            let key = match v.split_once('.') {
                Some((cat, _)) => format!("cat:{cat}"),
                None => v.to_string(),
            };
            if let Some(form) =
                cx.r.form_types
                    .get(&key)
                    .or_else(|| cx.types.get(&key))
                    .map(String::as_str)
                    .or_else(|| {
                        EXTERNAL_TYPES
                            .iter()
                            .find(|(k, _)| *k == key)
                            .map(|(_, v)| *v)
                    })
            {
                let (el, val) = form
                    .split_once('|')
                    .ok_or_else(|| fail("type table entry"))?;
                let mut val = val.to_string();
                if let Some((_, rest)) = v.split_once('.') {
                    val = format!("{val}.{}", esc(rest));
                }
                let (pre, loc) = val
                    .split_once(':')
                    .ok_or_else(|| fail("type without a prefix"))?;
                if let Some((_, uri)) = NS_URI.iter().find(|(p, _)| *p == pre) {
                    out.push(format!("\t<{el} xmlns:{pre}=\"{uri}\">{val}</{el}>"));
                } else if pre.starts_with('d')
                    && pre.ends_with("p1")
                    && pre[1..pre.len() - 2].chars().all(|c| c.is_ascii_digit())
                    && pre.len() > 3
                {
                    let uri = D_URI
                        .iter()
                        .find(|(l, _)| *l == loc)
                        .map(|(_, u)| *u)
                        .ok_or_else(|| fail(format!("type namespace {loc}")))?;
                    out.push(format!(
                        "\t<{el} xmlns:d{DEPTH}p1=\"{uri}\">d{DEPTH}p1:{loc}</{el}>"
                    ));
                } else {
                    out.push(format!("\t<{el}>{val}</{el}>"));
                }
            } else if let Some((_, x)) = SIMPLE.iter().find(|(k, _)| *k == v) {
                out.push(format!("\t<v8:Type>{x}</v8:Type>"));
            } else {
                return Err(fail(format!("type name {key}")));
            }
        } else if n.ends_with("Qualifiers") {
            let keys: &[&str] = match n {
                "numberQualifiers" => &["precision", "scale", "nonNegative"],
                "stringQualifiers" | "binaryQualifiers" => &["length", "fixed"],
                "dateQualifiers" => &["dateFractions"],
                _ => &[],
            };
            if kids(t).any(|z| !keys.contains(&local(z))) {
                return Err(fail(format!("type qualifier of {n}")));
            }
            quals.insert(n, t);
        } else {
            return Err(fail(format!("type part {n}")));
        }
    }
    let q = |q: El, k: &str, d: &str| raw(q, k).map(esc).unwrap_or_else(|| d.to_string());
    let yes = |q: El, k: &str| raw(q, k) == Some("true");
    if let Some(&x) = quals.get("numberQualifiers") {
        out.push("\t<v8:NumberQualifiers>".into());
        out.push(format!(
            "\t\t<v8:Digits>{}</v8:Digits>",
            q(x, "precision", "0")
        ));
        out.push(format!(
            "\t\t<v8:FractionDigits>{}</v8:FractionDigits>",
            q(x, "scale", "0")
        ));
        let sign = if yes(x, "nonNegative") {
            "Nonnegative"
        } else {
            "Any"
        };
        out.push(format!("\t\t<v8:AllowedSign>{sign}</v8:AllowedSign>"));
        out.push("\t</v8:NumberQualifiers>".into());
    }
    for (name, tag2) in [
        ("stringQualifiers", "StringQualifiers"),
        ("dateQualifiers", "DateQualifiers"),
        ("binaryQualifiers", "BinaryQualifiers"),
    ] {
        let Some(&x) = quals.get(name) else { continue };
        out.push(format!("\t<v8:{tag2}>"));
        if name == "dateQualifiers" {
            out.push(format!(
                "\t\t<v8:DateFractions>{}</v8:DateFractions>",
                q(x, "dateFractions", "DateTime")
            ));
        } else {
            out.push(format!(
                "\t\t<v8:Length>{}</v8:Length>",
                q(x, "length", "0")
            ));
            let fixed = if yes(x, "fixed") { "Fixed" } else { "Variable" };
            out.push(format!("\t\t<v8:AllowedLength>{fixed}</v8:AllowedLength>"));
        }
        out.push(format!("\t</v8:{tag2}>"));
    }
    if quals.keys().any(|k| {
        !matches!(
            *k,
            "numberQualifiers" | "stringQualifiers" | "dateQualifiers" | "binaryQualifiers"
        )
    }) {
        return Err(fail("type qualifiers"));
    }
    if out.len() == 1 {
        return Ok(vec![format!("<{tag}/>")]);
    }
    out.push(format!("</{tag}>"));
    Ok(out)
}

fn font(tag: &str, v: El) -> Result<String, Fail> {
    let is_ref = xsi_type(v) == Some("core:FontRef");
    if kids(v).any(|c| {
        !matches!(
            local(c),
            "font"
                | "faceName"
                | "height"
                | "bold"
                | "italic"
                | "underline"
                | "strikeout"
                | "scale"
        )
    }) {
        return Err(fail("font shape"));
    }
    let mut attrs = if is_ref {
        let f = raw(v, "font").unwrap_or_default();
        let rest = f.strip_prefix("Style.").ok_or_else(|| fail("font ref"))?;
        let mut a = format!(" ref=\"style:{}\"", esc_attr(rest));
        if let Some(f) = raw(v, "faceName") {
            a.push_str(&format!(" faceName=\"{}\"", esc_attr(f)));
        }
        a
    } else {
        format!(
            " faceName=\"{}\"",
            esc_attr(raw(v, "faceName").unwrap_or_default())
        )
    };
    if let Some(h) = raw(v, "height") {
        attrs.push_str(&format!(
            " height=\"{}\"",
            esc_attr(h.strip_suffix(".0").unwrap_or(h))
        ));
    }
    for a in ["bold", "italic", "underline", "strikeout"] {
        let x = raw(v, a);
        if x.is_some() || !is_ref {
            let x = x.filter(|x| !x.is_empty()).unwrap_or("false");
            attrs.push_str(&format!(" {a}=\"{}\"", esc_attr(x)));
        }
    }
    attrs.push_str(if is_ref {
        " kind=\"StyleItem\""
    } else {
        " kind=\"Absolute\""
    });
    let sc = raw(v, "scale");
    if sc.is_some() || !is_ref {
        let sc = sc.filter(|x| !x.is_empty()).unwrap_or("100");
        attrs.push_str(&format!(" scale=\"{}\"", esc_attr(sc)));
    }
    Ok(format!("<{tag}{attrs}/>"))
}

fn form_cmi(c: El) -> Result<Option<Lines>, Fail> {
    if kids(c).any(|z| !matches!(local(z), "navigationPanel" | "commandBar")) {
        return Err(fail("form command interface shape"));
    }
    let mut out = Vec::new();
    for (sec, tag) in [
        ("navigationPanel", "NavigationPanel"),
        ("commandBar", "CommandBar"),
    ] {
        let recs: Vec<El> = child(c, sec).map(|x| kids(x).collect()).unwrap_or_default();
        if recs.is_empty() {
            continue;
        }
        out.push(format!("\t<{tag}>"));
        for r in recs {
            if local(r) != "cmiFragmentRecord"
                || kids(r)
                    .any(|z| !matches!(local(z), "command" | "group" | "index" | "userVisible"))
            {
                return Err(fail("form command interface record"));
            }
            out.push("\t\t<Item>".into());
            out.push(format!(
                "\t\t\t<Command>{}</Command>",
                esc(raw(r, "command").unwrap_or_default())
            ));
            out.push("\t\t\t<Type>Auto</Type>".into());
            if let Some(g) = raw(r, "group").filter(|g| !g.is_empty()) {
                out.push(format!("\t\t\t<CommandGroup>{}</CommandGroup>", esc(g)));
            }
            if let Some(i) = raw(r, "index").filter(|i| !i.is_empty() && *i != "0") {
                out.push(format!("\t\t\t<Index>{}</Index>", esc(i)));
            }
            if let Some(uv) = child(r, "userVisible") {
                out.push("\t\t\t<DefaultVisible>false</DefaultVisible>".into());
                if kids(uv).any(|z| local(z) != "common") {
                    return Err(fail("form command interface visibility by roles"));
                }
                if raw(uv, "common") != Some("true") {
                    out.push("\t\t\t<Visible>".into());
                    out.push("\t\t\t\t<xr:Common>false</xr:Common>".into());
                    out.push("\t\t\t</Visible>".into());
                }
            }
            out.push("\t\t</Item>".into());
        }
        out.push(format!("\t</{tag}>"));
    }
    if out.is_empty() {
        return Ok(None);
    }
    let mut lines = vec!["<CommandInterface>".to_string()];
    lines.extend(out);
    lines.push("</CommandInterface>".into());
    Ok(Some(lines))
}

fn item_class<'r>(cx: &'r Cx, e: El) -> Result<&'r str, Fail> {
    let key = format!(
        "{}|{}",
        xsi_type(e).unwrap_or("None"),
        raw(e, "type").unwrap_or("None")
    );
    cx.r.item_class
        .get(&key)
        .map(String::as_str)
        .ok_or_else(|| fail(format!("item class {key}")))
}

fn event_key(cls: &str, e: El) -> String {
    format!("{cls}|{}", ext(e).and_then(xsi_type).unwrap_or_default())
}

fn events(cx: &Cx, cls: &str, e: El) -> Result<Option<Lines>, Fail> {
    let mut hs: Vec<El> = all(e, "handlers").collect();
    if let Some(x) = ext(e) {
        hs.extend(all(x, "handlers"));
    }
    if hs.is_empty() {
        return Ok(None);
    }
    if hs.len() > 1 {
        let key = event_key(cls, e);
        let order =
            cx.r.events
                .get(&key)
                .ok_or_else(|| fail(format!("event order {key}")))?;
        let pos = |h: &El| raw(*h, "event").and_then(|n| order.iter().position(|o| o == n));
        if hs.iter().any(|h| pos(h).is_none()) {
            return Err(fail(format!("event order {key}")));
        }
        hs.sort_by_key(|h| pos(h));
    }
    if let Some(h) = hs
        .iter()
        .find(|h| kids(**h).any(|z| !matches!(local(z), "event" | "name")))
    {
        return Err(fail(format!(
            "event handler shape {}",
            raw(*h, "event").unwrap_or_default()
        )));
    }
    let mut out = vec!["<Events>".to_string()];
    for h in hs {
        out.push(format!(
            "\t<Event name=\"{}\">{}</Event>",
            esc_attr(raw(h, "event").unwrap_or_default()),
            esc(raw(h, "name").unwrap_or_default())
        ));
    }
    out.push("</Events>".into());
    Ok(Some(out))
}

fn presentation(els: &[El]) -> Result<Lines, Fail> {
    if els.iter().any(|e| !is_lstr(*e)) {
        return Err(fail("presentation shape"));
    }
    Ok(if els.is_empty() {
        vec!["<Presentation/>".into()]
    } else {
        lstr("Presentation", &[], els)
    })
}

fn des_time_value(tag: &str, v: El) -> Result<Lines, Fail> {
    if kids(v).any(|z| !matches!(local(z), "presentation" | "value")) {
        return Err(fail("design time value shape"));
    }
    let pres: Vec<El> = all(v, "presentation").collect();
    let mut out = vec![format!("<{tag} xsi:type=\"FormChoiceListDesTimeValue\">")];
    out.extend(indent(presentation(&pres)?, "\t"));
    match child(v, "value") {
        Some(inner) => out.extend(indent(values::value("Value", inner)?, "\t")),
        None => out.push("\t<Value xsi:nil=\"true\"/>".into()),
    }
    out.push(format!("</{tag}>"));
    Ok(out)
}

fn choice_list(tag: &str, els: &[El]) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{tag}>")];
    for e in els {
        if kids(*e).any(|z| !matches!(local(z), "presentation" | "value")) {
            return Err(fail("choice list item shape"));
        }
        let pres: Vec<El> = all(*e, "presentation").collect();
        out.push("\t<xr:Item>".into());
        out.push("\t\t<xr:Presentation/>".into());
        out.push("\t\t<xr:CheckState>0</xr:CheckState>".into());
        out.push("\t\t<xr:Value xsi:type=\"FormChoiceListDesTimeValue\">".into());
        out.extend(indent(presentation(&pres)?, "\t\t\t"));
        match child(*e, "value") {
            Some(v) => out.extend(indent(values::value("Value", v)?, "\t\t\t")),
            None => out.push("\t\t\t<Value xsi:nil=\"true\"/>".into()),
        }
        out.push("\t\t</xr:Value>".into());
        out.push("\t</xr:Item>".into());
    }
    out.push(format!("</{tag}>"));
    Ok(out)
}

fn data_path(c: Option<El>) -> Result<String, Fail> {
    let Some(dp) = c else {
        return Ok(String::new());
    };
    if kids(dp).any(|z| local(z) != "segments") {
        return Err(fail("data path shape"));
    }
    Ok(all(dp, "segments")
        .map(|z| z.text().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("."))
}

fn unresolved_default_picture(cx: &Cx, path: &str) -> bool {
    let Some((head, "DefaultPicture")) = path.split_once('.') else {
        return false;
    };
    all(cx.form, "attributes")
        .find(|a| raw(*a, "name") == Some(head))
        .and_then(ext)
        .is_some_and(|x| {
            xsi_type(x) == Some("form:DynamicListExtInfo") && child(x, "mainTable").is_none()
        })
}

fn dcs_lstr(tag: &str, c: El) -> Result<Lines, Fail> {
    let lv = child(c, "localValue").ok_or_else(|| fail("dcs title shape"))?;
    if kids(c).any(|z| local(z) != "localValue") || kids(lv).any(|z| local(z) != "content") {
        return Err(fail("dcs title shape"));
    }
    let items: Vec<El> = kids(lv).collect();
    if items.is_empty() {
        return Ok(vec![format!("<{tag} xsi:type=\"v8:LocalStringType\"/>")]);
    }
    Ok(lstr(
        tag,
        &[("xsi:type".into(), "v8:LocalStringType".into())],
        &items,
    ))
}

fn dcs_restriction(tag: &str, c: El) -> Result<Lines, Fail> {
    const KEYS: [&str; 4] = ["field", "condition", "group", "order"];
    if kids(c).any(|z| !KEYS.contains(&local(z))) {
        return Err(fail("dcs restriction shape"));
    }
    let mut out = vec![format!("<{tag}>")];
    for k in KEYS {
        if let Some(v) = raw(c, k) {
            out.push(format!("\t<dcssch:{k}>{}</dcssch:{k}>", esc(v)));
        }
    }
    out.push(format!("</{tag}>"));
    Ok(out)
}

fn dcs_field(c: El) -> Result<Lines, Fail> {
    let t = xsi_type(c).unwrap_or_default();
    if t != "schema:DataCompositionSchemaDataSetField" {
        return Err(fail(format!("dynamic list field {t}")));
    }
    let mut out = vec!["<Field xsi:type=\"dcssch:DataSetFieldField\">".to_string()];
    for z in kids(c) {
        match local(z) {
            n @ ("dataPath" | "field") => out.push(format!(
                "\t<dcssch:{n}>{}</dcssch:{n}>",
                esc(z.text().unwrap_or_default())
            )),
            "title" => out.extend(indent(dcs_lstr("dcssch:title", z)?, "\t")),
            n @ ("useRestriction" | "attributeUseRestriction") => {
                out.extend(indent(dcs_restriction(&format!("dcssch:{n}"), z)?, "\t"))
            }
            n => return Err(fail(format!("dynamic list field part {n}"))),
        }
    }
    out.push("</Field>".into());
    Ok(out)
}

fn dcs_parameter(cx: &Cx, c: El) -> Result<Lines, Fail> {
    const PARTS: [&str; 7] = [
        "name",
        "title",
        "valueType",
        "values",
        "useRestriction",
        "valueListAllowed",
        "availableAsField",
    ];
    if kids(c).any(|z| !PARTS.contains(&local(z))) {
        return Err(fail("dynamic list parameter shape"));
    }
    let mut out = vec![
        "<Parameter>".to_string(),
        format!(
            "\t<dcssch:name>{}</dcssch:name>",
            esc(raw(c, "name").unwrap_or_default())
        ),
    ];
    if let Some(t) = child(c, "title") {
        out.extend(indent(dcs_lstr("dcssch:title", t)?, "\t"));
    }
    if let Some(vt) = child(c, "valueType") {
        out.extend(indent(type_desc(cx, "dcssch:valueType", vt)?, "\t"));
    }
    let vs: Vec<El> = all(c, "values").collect();
    if vs.len() > 1 {
        return Err(fail("dynamic list parameter values"));
    }
    if let Some(v) = vs.first() {
        let lines = if xsi_type(*v) == Some("core:UuidValue") {
            let u = raw(*v, "value")
                .filter(|u| !u.is_empty())
                .unwrap_or("00000000-0000-0000-0000-000000000000");
            vec![format!(
                "<dcssch:value xsi:type=\"v8:UUID\">{}</dcssch:value>",
                esc(u)
            )]
        } else {
            values::value("dcssch:value", *v)?
        };
        out.extend(indent(lines, "\t"));
    }
    out.push(format!(
        "\t<dcssch:useRestriction>{}</dcssch:useRestriction>",
        esc(raw(c, "useRestriction").unwrap_or("false"))
    ));
    for k in ["valueListAllowed", "availableAsField"] {
        if let Some(v) = raw(c, k) {
            out.push(format!("\t<dcssch:{k}>{}</dcssch:{k}>", esc(v)));
        }
    }
    out.push("</Parameter>".into());
    Ok(out)
}

const DCSS_NS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const DCSS_ROOT: &str = "<Settings xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">";

fn is_name_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '-')
}

fn own_prefix(p: &str) -> Option<String> {
    let digits = p.strip_prefix('d')?.strip_suffix("p1")?;
    (!digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()))
        .then(|| format!("d{DEPTH}p1"))
}

fn dcsset_markup(m: &str) -> Result<String, Fail> {
    let inner = m
        .strip_prefix('<')
        .and_then(|x| x.strip_suffix('>'))
        .ok_or_else(|| fail("dcss markup"))?;
    let (slash, inner) = match inner.strip_prefix('/') {
        Some(rest) => ("/", rest),
        None => ("", inner),
    };
    let end = inner
        .find(|c: char| !(is_name_char(c) || c == ':'))
        .unwrap_or(inner.len());
    let (name, rest) = inner.split_at(end);
    if !name.starts_with(is_name_start) {
        return Err(fail("dcss markup"));
    }
    let name = match name.split_once(':') {
        None => format!("dcsset:{name}"),
        Some((p, l)) => match own_prefix(p) {
            Some(q) => format!("{q}:{l}"),
            None => name.to_string(),
        },
    };
    let mut out = format!("<{slash}{name}");
    let mut r = rest;
    loop {
        let t = r.trim_start_matches([' ', '\t']);
        let ws = &r[..r.len() - t.len()];
        if t.is_empty() || t == "/" {
            out.push_str(ws);
            out.push_str(t);
            break;
        }
        let eq = t.find("=\"").ok_or_else(|| fail("dcss attribute"))?;
        let aname = &t[..eq];
        let after = &t[eq + 2..];
        let close = after.find('"').ok_or_else(|| fail("dcss attribute"))?;
        let value = &after[..close];
        let aname = match aname.strip_prefix("xmlns:").and_then(own_prefix) {
            Some(q) => format!("xmlns:{q}"),
            None if aname.starts_with("xmlns") => return Err(fail("dcss namespace declaration")),
            None => aname.to_string(),
        };
        let value = if aname == "xsi:type" {
            match value.split_once(':') {
                None if value.starts_with(is_name_start) && value.chars().all(is_name_char) => {
                    format!("dcsset:{value}")
                }
                Some((p, l)) => match own_prefix(p) {
                    Some(q) => format!("{q}:{l}"),
                    None => value.to_string(),
                },
                None => return Err(fail("dcss xsi:type")),
            }
        } else {
            value.to_string()
        };
        out.push_str(&format!("{ws}{aname}=\"{value}\""));
        r = &after[close + 1..];
    }
    out.push('>');
    Ok(out)
}

fn dcsset_line(l: &str) -> Result<String, Fail> {
    let mut out = String::with_capacity(l.len() + 16);
    let mut rest = l;
    while !rest.is_empty() {
        match rest.find('<') {
            Some(0) => {
                let end = rest
                    .find('>')
                    .ok_or_else(|| fail("dcss markup over lines"))?;
                out.push_str(&dcsset_markup(&rest[..=end])?);
                rest = &rest[end + 1..];
            }
            next => {
                let end = next.unwrap_or(rest.len());
                let text = &rest[..end];
                match text
                    .split_once(':')
                    .and_then(|(p, n)| own_prefix(p).map(|q| (q, n)))
                {
                    Some((q, n)) if n.chars().all(is_name_char) => {
                        out.push_str(&format!("{q}:{n}"))
                    }
                    _ => out.push_str(text),
                }
                rest = &rest[end..];
            }
        }
    }
    Ok(out)
}

fn dcss_lines(bytes: &[u8]) -> Result<Lines, Fail> {
    let text = std::str::from_utf8(bytes).map_err(|_| fail("dcss: not UTF-8"))?;
    crate::depth_within(text, crate::MAX_DEPTH).map_err(Fail)?;
    if text.contains("<![CDATA[") || text.contains("<!--") {
        return Err(fail("dcss: CDATA or comment"));
    }
    let doc = roxmltree::Document::parse(text).map_err(|e| fail(format!("dcss: {e}")))?;
    let root = doc.root_element();
    if local(root) != "Settings" || root.tag_name().namespace() != Some(DCSS_NS) {
        return Err(fail("dcss root"));
    }
    for n in doc.descendants() {
        if n.is_pi() || n.is_comment() {
            return Err(fail("dcss: processing instruction or comment"));
        }
        if n.is_text()
            && n.text()
                .is_some_and(|t| t.contains('\n') && !t.trim().is_empty())
        {
            return Err(fail("dcss: multi-line text"));
        }
    }
    let norm = text.replace("\r\n", "\n");
    let lines: Vec<&str> = norm.split('\n').collect();
    let n = lines.len();
    if n < 4
        || lines[0] != "<?xml version=\"1.0\" encoding=\"UTF-8\"?>"
        || lines[1] != DCSS_ROOT
        || !lines[n - 1].is_empty()
        || lines[n - 2] != "</Settings>"
    {
        return Err(fail("dcss shape"));
    }
    let mut out = Vec::new();
    for l in &lines[2..n - 2] {
        let l = l.strip_prefix('\t').ok_or_else(|| fail("dcss indent"))?;
        let body = l.trim_start_matches('\t');
        if !body.starts_with('<') {
            return Err(fail("dcss line"));
        }
        out.push(dcsset_line(l)?);
    }
    Ok(out)
}

fn dynamic_list(cx: &Cx, attr: El, x: El) -> Result<Lines, Fail> {
    const KNOWN: [&str; 11] = [
        "queryText",
        "mainTable",
        "customQuery",
        "dynamicDataRead",
        "autoFillAvailableFields",
        "autoSaveUserSettings",
        "getInvisibleFieldPresentations",
        "keyField",
        "fields",
        "parameters",
        "calculatedFields",
    ];
    if let Some(c) = kids(x).find(|c| !KNOWN.contains(&local(*c))) {
        return Err(fail(format!("dynamic list {}", local(c))));
    }
    if raw(x, "getInvisibleFieldPresentations").is_some_and(|v| v != "true") {
        return Err(fail("dynamic list getInvisibleFieldPresentations"));
    }
    let order =
        cx.r.order
            .get("DynamicList")
            .ok_or_else(|| fail("class DynamicList"))?;
    let sc = cx.r.scalars.get("DynamicList");
    let mut body: Lines = Vec::new();
    for tag in order {
        match tag.as_str() {
            "ManualQuery" => body.push(format!(
                "<ManualQuery>{}</ManualQuery>",
                esc(raw(x, "customQuery")
                    .filter(|v| !v.is_empty())
                    .unwrap_or("false"))
            )),
            "QueryText" => {
                if let Some(q) = raw(x, "queryText") {
                    body.push(format!("<QueryText>{}</QueryText>", esc(q)));
                }
            }
            "MainTable" | "KeyField" => {
                let src = if tag == "MainTable" {
                    "mainTable"
                } else {
                    "keyField"
                };
                if let Some(v) = raw(x, src) {
                    body.push(format!("<{tag}>{}</{tag}>", esc(v)));
                }
            }
            "Field" => {
                for c in all(x, "fields") {
                    body.extend(dcs_field(c)?);
                }
            }
            "Parameter" => {
                for c in all(x, "parameters") {
                    body.extend(dcs_parameter(cx, c)?);
                }
            }
            "CalculatedField" => {
                if child(x, "calculatedFields").is_some() {
                    return Err(fail("calculated field"));
                }
            }
            "ListSettings" => {
                let name: String = raw(attr, "name").unwrap_or_default().nfc().collect();
                cx.used.borrow_mut().insert(name.clone());
                let inner = match cx.dcss.get(&name) {
                    Some(b) => dcss_lines(b)?,
                    None => Vec::new(),
                };
                if inner.is_empty() {
                    body.push("<ListSettings/>".into());
                } else {
                    body.push("<ListSettings>".into());
                    body.extend(indent(inner, "\t"));
                    body.push("</ListSettings>".into());
                }
            }
            t => match sc.and_then(|s| s.get(t)) {
                Some(rule) => {
                    if let Some(v) = scalar_value(rule, x)? {
                        body.push(format!("<{t}>{v}</{t}>"));
                    }
                }
                None => return Err(fail(format!("dynamic list {t}"))),
            },
        }
    }
    let mut out = vec!["<Settings xsi:type=\"DynamicList\">".to_string()];
    out.extend(indent(body, "\t"));
    out.push("</Settings>".into());
    Ok(out)
}

fn known_names(cx: &Cx, cls: &str) -> BTreeSet<String> {
    let mut k: BTreeSet<String> = HANDLED.iter().map(|s| s.to_string()).collect();
    let order = cx.r.order.get(cls);
    let has = |tag: &str| order.is_some_and(|o| o.iter().any(|t| t == tag));
    k.extend(
        NESTED
            .iter()
            .filter(|(_, t)| has(t))
            .map(|(n, _)| n.to_lowercase()),
    );
    k.extend(
        FLAGS
            .iter()
            .filter(|(t, _)| has(t))
            .map(|(_, n)| n.to_lowercase()),
    );
    k.extend(
        STRUCTURAL
            .iter()
            .filter(|(n, t)| {
                has(t) && (*n != "valuetype" || matches!(cls, "Attribute" | "Parameter" | "Column"))
            })
            .map(|(n, _)| n.to_string()),
    );
    if let Some(o) = order {
        k.extend(o.iter().map(|t| t.to_lowercase()));
    }
    for r in cx.r.scalars.get(cls).into_iter().flat_map(|m| m.values()) {
        k.insert(last_segment(&r.source).to_lowercase());
        if let Some(s) = &r.else_source {
            k.insert(last_segment(s).to_lowercase());
        }
    }
    k
}

fn named_sources(cx: &Cx, cls: &str) -> BTreeSet<String> {
    cx.r.scalars
        .get(cls)
        .into_iter()
        .flat_map(|m| m.iter())
        .filter(|(p, r)| norm(last_segment(&r.source)) == norm(p) || identity(&r.table))
        .map(|(_, r)| last_segment(&r.source).to_lowercase())
        .collect()
}

fn check_children(cx: &Cx, cls: &str, e: El) -> Result<(), Fail> {
    let x = ext(e);
    let mut here: BTreeSet<&str> = kids(e).map(local).collect();
    if let Some(x) = x {
        here.extend(kids(x).map(local));
    }
    for n in cx.r.always.get(cls).into_iter().flatten() {
        if !here.contains(n.as_str()) {
            return Err(fail(format!("absent {cls}.{n}")));
        }
    }
    let known = known_names(cx, cls);
    let named = named_sources(cx, cls);
    let own_ext = cls == "Attribute"
        && x.and_then(xsi_type)
            .is_some_and(|t| matches!(t, "form:DynamicListExtInfo" | "form:ValueListExtInfo"));
    let mut cs: Vec<El> = kids(e).collect();
    if let Some(x) = x.filter(|_| !own_ext) {
        cs.extend(kids(x));
    }
    if let Some(c) = cs
        .iter()
        .find(|c| local(**c).starts_with(|ch: char| !ch.is_ascii_lowercase()))
    {
        return Err(fail(format!("name case {cls}.{}", local(*c))));
    }
    if edt_child(e, "formatted").is_some()
        && !cx
            .r
            .lstr_attrs
            .get(&format!("{cls}|Title"))
            .is_some_and(|a| a.iter().any(|(k, _)| k == "formatted"))
    {
        return Err(fail(format!("{cls}.formatted")));
    }
    for c in cs {
        let n = local(c).to_lowercase();
        let seen = cx.r.seen.get(&format!("{cls}|{n}"));
        let v = value_key(c);
        let in_seen = seen.is_some_and(|s| s.contains(&v));
        if seen.is_some()
            && n_kids(c) == 0
            && xsi_type(c).is_none()
            && !named.contains(&n)
            && !HANDLED.contains(&n.as_str())
            && !STRUCTURAL.iter().any(|(s, _)| *s == n)
            && !in_seen
        {
            return Err(fail(format!("unseen value {cls}.{}", local(c))));
        }
        if !known.contains(&n) && !in_seen {
            return Err(fail(format!("unused {cls}.{}", local(c))));
        }
    }
    Ok(())
}

fn list_of(cx: &Cx, tag: &str, item: &str, its: &[El]) -> Result<Lines, Fail> {
    let mut lines = vec![format!("<{tag}>")];
    for c in its {
        lines.extend(indent(element(cx, item, *c)?, "\t"));
    }
    lines.push(format!("</{tag}>"));
    Ok(lines)
}

fn columns(cx: &Cx, e: El) -> Result<Option<Lines>, Fail> {
    let its: Vec<El> = all(e, "columns").collect();
    let adds: Vec<El> = all(e, "additionalColumns").collect();
    if its.is_empty() && adds.is_empty() {
        return Ok(None);
    }
    let mut lines = vec!["<Columns>".to_string()];
    for c in its {
        lines.extend(indent(element(cx, "Column", c)?, "\t"));
    }
    for a in adds {
        if kids(a).any(|z| !matches!(local(z), "tablePath" | "columns")) {
            return Err(fail("additional columns shape"));
        }
        let table = esc_attr(&data_path(child(a, "tablePath"))?);
        let cols: Vec<El> = all(a, "columns").collect();
        if cols.is_empty() {
            lines.push(format!("\t<AdditionalColumns table=\"{table}\"/>"));
            continue;
        }
        lines.push(format!("\t<AdditionalColumns table=\"{table}\">"));
        for c in cols {
            lines.extend(indent(element(cx, "Column", c)?, "\t\t"));
        }
        lines.push("\t</AdditionalColumns>".into());
    }
    lines.push("</Columns>".into());
    Ok(Some(lines))
}

fn attribute_settings(cx: &Cx, e: El) -> Result<Option<Lines>, Fail> {
    let Some(x) = ext(e) else { return Ok(None) };
    match xsi_type(x) {
        Some("form:ValueListExtInfo") => {
            let mut lines = match child(x, "itemValueType") {
                Some(c) => type_desc(cx, "Settings", c)?,
                None => vec!["<Settings/>".into()],
            };
            lines[0] =
                lines[0].replacen("<Settings", "<Settings xsi:type=\"v8:TypeDescription\"", 1);
            Ok(Some(lines))
        }
        Some("form:DynamicListExtInfo") => Ok(Some(dynamic_list(cx, e, x)?)),
        t => {
            let other_attrs = x
                .attributes()
                .any(|a| !(a.name() == "type" && a.namespace().is_some()));
            if t.is_some() && (n_kids(x) > 0 || other_attrs) {
                return Err(fail(format!(
                    "attribute settings {}",
                    t.unwrap_or_default()
                )));
            }
            Ok(None)
        }
    }
}

fn by_value(cx: &Cx, cls: &str, tag: &str, e: El, c: El) -> Result<Option<Lines>, Fail> {
    let key = format!("{cls}|{tag}");
    if xsi_type(c).is_some()
        && cx
            .r
            .omitted
            .get(&key)
            .is_some_and(|o| o.contains(&canon(c)))
    {
        return Ok(None);
    }
    let parent = match c.parent_element() {
        Some(p) if p == e => e,
        _ => ext(e).ok_or_else(|| fail("element parent"))?,
    };
    let same: Vec<El> = all(parent, local(c)).collect();
    let t = xsi_type(c);
    let lines = if same.iter().all(|x| is_lstr(*x)) {
        let mut attrs = cx.r.lstr_attrs.get(&key).cloned().unwrap_or_default();
        if tag == "Title"
            && let Some(fm) = edt_child(e, "formatted")
        {
            let f = esc_attr(fm.text().unwrap_or_default());
            for (k, v) in attrs.iter_mut() {
                if k == "formatted" {
                    *v = f.clone();
                }
            }
        }
        lstr(tag, &attrs, &same)
    } else if tag == "Action" && t == Some("form:FormCommandHandlerContainer") {
        if kids(c).any(|z| local(z) != "handler")
            || child(c, "handler").is_some_and(|h| kids(h).any(|z| local(z) != "name"))
        {
            return Err(fail("command handler shape"));
        }
        let name = child(c, "handler")
            .and_then(|h| raw(h, "name"))
            .unwrap_or_default();
        vec![format!("<Action>{}</Action>", esc(name))]
    } else if t == Some("core:PictureRef") {
        if kids(c).any(|z| !matches!(local(z), "picture" | "loadTransparent")) {
            return Err(fail("picture shape"));
        }
        let r = raw(c, "picture").unwrap_or_default();
        let lt = match raw(c, "loadTransparent") {
            Some(lt) => lt.to_string(),
            None => {
                let cat = r.split('.').next().unwrap_or_default();
                let seen = cx.r.transparency.get(cat);
                match seen.map(|s| s.keys().collect::<Vec<_>>()).as_deref() {
                    Some([one]) => (*one).clone(),
                    _ => return Err(fail(format!("picture transparency {cat}"))),
                }
            }
        };
        vec![
            format!("<{tag}>"),
            format!("\t<xr:Ref>{}</xr:Ref>", esc(r)),
            format!("\t<xr:LoadTransparent>{}</xr:LoadTransparent>", esc(&lt)),
            format!("</{tag}>"),
        ]
    } else if t == Some("core:UndefinedValue") && n_kids(c) == 0 {
        vec![format!("<{tag} xsi:nil=\"true\"/>")]
    } else if t == Some("core:BorderDef") {
        if kids(c).any(|z| !matches!(local(z), "style" | "width")) {
            return Err(fail("border shape"));
        }
        vec![
            format!(
                "<{tag} width=\"{}\">",
                esc_attr(raw(c, "width").filter(|w| !w.is_empty()).unwrap_or("0"))
            ),
            format!(
                "\t<v8ui:style xsi:type=\"v8ui:ControlBorderType\">{}</v8ui:style>",
                esc(raw(c, "style")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("WithoutBorder"))
            ),
            format!("</{tag}>"),
        ]
    } else if tag == "MobileDeviceCommandBarContent" {
        let vals: Vec<El> = same.iter().flat_map(|x| kids(*x)).collect();
        if vals.iter().any(|z| local(*z) != "value") {
            return Err(fail("mobile command bar content shape"));
        }
        values::value_list(tag, &vals)?
    } else if tag == "ChoiceParameters" {
        let mut lines = vec![format!("<{tag}>")];
        for x in &same {
            if kids(*x).any(|z| !matches!(local(z), "name" | "value")) {
                return Err(fail("choice parameter shape"));
            }
            let v = child(*x, "value")
                .filter(|v| xsi_type(*v) == Some("form:FormChoiceListDesTimeValue"))
                .ok_or_else(|| fail("choice parameter value"))?;
            lines.push(format!(
                "\t<app:item name=\"{}\">",
                esc_attr(raw(*x, "name").unwrap_or_default())
            ));
            lines.extend(indent(des_time_value("app:value", v)?, "\t\t"));
            lines.push("\t</app:item>".into());
        }
        lines.push(format!("</{tag}>"));
        lines
    } else if tag == "ChoiceParameterLinks" {
        let mut lines = vec![format!("<{tag}>")];
        for x in &same {
            if kids(*x).any(|z| !matches!(local(z), "name" | "datapath" | "changeMode")) {
                return Err(fail("choice parameter link shape"));
            }
            lines.push("\t<xr:Link>".into());
            lines.push(format!(
                "\t\t<xr:Name>{}</xr:Name>",
                esc(raw(*x, "name").unwrap_or_default())
            ));
            lines.push(format!(
                "\t\t<xr:DataPath xsi:type=\"xs:string\">{}</xr:DataPath>",
                esc(&data_path(child(*x, "datapath"))?)
            ));
            lines.push(format!(
                "\t\t<xr:ValueChange>{}</xr:ValueChange>",
                esc(raw(*x, "changeMode")
                    .filter(|m| !m.is_empty())
                    .unwrap_or("Clear"))
            ));
            lines.push("\t</xr:Link>".into());
        }
        lines.push(format!("</{tag}>"));
        lines
    } else if tag == "AvailableTypes" {
        type_desc(cx, tag, c)?
    } else if tag == "TypeLink" {
        if kids(c).any(|z| !matches!(local(z), "datapath" | "linkItem")) {
            return Err(fail("type link shape"));
        }
        vec![
            format!("<{tag}>"),
            format!(
                "\t<xr:DataPath>{}</xr:DataPath>",
                esc(&data_path(child(c, "datapath"))?)
            ),
            format!(
                "\t<xr:LinkItem>{}</xr:LinkItem>",
                esc(raw(c, "linkItem").filter(|v| !v.is_empty()).unwrap_or("0"))
            ),
            format!("</{tag}>"),
        ]
    } else if tag == "ChoiceList" {
        choice_list(tag, &same)?
    } else if matches!(tag, "MinValue" | "MaxValue") {
        values::value(tag, c)?
    } else if matches!(t, Some("core:FontRef" | "core:FontDef")) {
        vec![font(tag, c)?]
    } else if tag.ends_with("Color") {
        vec![format!("<{tag}>{}</{tag}>", color_text(c)?)]
    } else if tag.ends_with("DataPath") {
        let mut path = data_path(Some(c))?;
        if tag == "RowPictureDataPath" && unresolved_default_picture(cx, &path) {
            path.insert(0, '~');
        }
        vec![format!("<{tag}>{}</{tag}>", esc(&path))]
    } else {
        return Err(fail(format!("{cls}.{tag}")));
    };
    Ok(Some(lines))
}

fn element(cx: &Cx, cls: &str, e: El) -> Result<Lines, Fail> {
    let order =
        cx.r.order
            .get(cls)
            .ok_or_else(|| fail(format!("class {cls}")))?;
    let sc = cx.r.scalars.get(cls);
    let mut body: Lines = Vec::new();
    for tag in order {
        let tag = tag.as_str();
        let lines: Option<Lines> = if let Some((n, _)) = NESTED.iter().find(|(_, t)| *t == tag) {
            match child(e, n) {
                Some(c) => Some(element(cx, tag, c)?),
                None => None,
            }
        } else if tag == "ChildItems" {
            let items: Vec<El> = all(e, "items").collect();
            if items.is_empty() {
                None
            } else {
                let mut lines = vec!["<ChildItems>".to_string()];
                for c in items {
                    lines.extend(indent(element(cx, item_class(cx, c)?, c)?, "\t"));
                }
                lines.push("</ChildItems>".into());
                Some(lines)
            }
        } else if tag == "Events" {
            events(cx, cls, e)?
        } else if let (Some((_, src, item)), "Form") =
            (LISTS.iter().find(|(t, _, _)| *t == tag), cls)
        {
            let its: Vec<El> = all(e, src).collect();
            if !its.is_empty() {
                Some(list_of(cx, tag, item, &its)?)
            } else if tag == "Attributes" {
                Some(vec!["<Attributes/>".into()])
            } else {
                None
            }
        } else if tag == "Columns" && cls == "Attribute" {
            columns(cx, e)?
        } else if tag == "CommandInterface" && cls == "Form" {
            match child(e, "commandInterface") {
                Some(c) => form_cmi(c)?,
                None => None,
            }
        } else if tag == "AdditionSource" {
            match raw(e, "source") {
                Some(src) => {
                    let ty = ADDITION
                        .iter()
                        .find(|(c, _)| *c == cls)
                        .map(|(_, t)| *t)
                        .ok_or_else(|| fail(format!("addition source of {cls}")))?;
                    Some(vec![
                        "<AdditionSource>".into(),
                        format!("\t<Item>{}</Item>", esc(src)),
                        format!("\t<Type>{ty}</Type>"),
                        "</AdditionSource>".into(),
                    ])
                }
                None => None,
            }
        } else if tag == "Period" {
            match edt_child(e, "period") {
                Some(c) => {
                    if kids(c).any(|z| !matches!(local(z), "variant" | "startDate" | "endDate")) {
                        return Err(fail("period shape"));
                    }
                    let mut lines = vec![
                        "<Period>".to_string(),
                        format!(
                            "\t<v8:variant xsi:type=\"v8:StandardPeriodVariant\">{}</v8:variant>",
                            esc(raw(c, "variant")
                                .filter(|v| !v.is_empty())
                                .unwrap_or("Custom"))
                        ),
                    ];
                    for d in ["startDate", "endDate"] {
                        let v = raw(c, d)
                            .filter(|v| !v.is_empty())
                            .unwrap_or("0001-01-01T00:00:00");
                        lines.push(format!("\t<v8:{d}>{}</v8:{d}>", esc(v)));
                    }
                    lines.push("</Period>".into());
                    Some(lines)
                }
                None => None,
            }
        } else if tag == "Settings" && cls == "Attribute" {
            attribute_settings(cx, e)?
        } else if matches!(tag, "UseAlways" | "Save") {
            let src = if tag == "UseAlways" {
                "notDefaultUseAlwaysAttributes"
            } else {
                "settingsSavedData"
            };
            let its: Vec<El> = all(e, src).collect();
            if its.is_empty() {
                None
            } else {
                let mut lines = vec![format!("<{tag}>")];
                for c in its {
                    let mut path = data_path(Some(c))?;
                    if unresolved_default_picture(cx, &path) {
                        path.insert(0, '~');
                    }
                    lines.push(format!("\t<Field>{}</Field>", esc(&path)));
                }
                lines.push(format!("</{tag}>"));
                Some(lines)
            }
        } else if tag == "RowFilter" {
            match child(e, "rowFilter") {
                Some(c) => {
                    if xsi_type(c) != Some("core:UndefinedValue") || n_kids(c) > 0 {
                        return Err(fail("row filter value"));
                    }
                    Some(vec!["<RowFilter xsi:nil=\"true\"/>".into()])
                }
                None => None,
            }
        } else if tag == "AssociatedTableElementId" {
            match child(e, "associatedTableElementId") {
                Some(c) => {
                    if xsi_type(c) != Some("core:StringValue") {
                        return Err(fail("associated table element"));
                    }
                    Some(vec![format!(
                        "<{tag} xsi:type=\"xs:string\">{}</{tag}>",
                        esc(raw(c, "value").unwrap_or_default())
                    )])
                }
                None => None,
            }
        } else if tag == "CommandSet" {
            let its: Vec<El> = all(e, "excludedCommands").collect();
            if its.is_empty() {
                None
            } else {
                let mut lines = vec!["<CommandSet>".to_string()];
                for c in its {
                    lines.push(format!(
                        "\t<ExcludedCommand>{}</ExcludedCommand>",
                        esc(c.text().unwrap_or_default())
                    ));
                }
                lines.push("</CommandSet>".into());
                Some(lines)
            }
        } else if tag == "FunctionalOptions" {
            let its: Vec<El> = all(e, "functionalOptions").collect();
            if its.is_empty() {
                None
            } else {
                let mut lines = vec!["<FunctionalOptions>".to_string()];
                for c in its {
                    lines.push(format!(
                        "\t<Item>{}</Item>",
                        esc(c.text().unwrap_or_default())
                    ));
                }
                lines.push("</FunctionalOptions>".into());
                Some(lines)
            }
        } else if let Some((_, n)) = FLAGS.iter().find(|(t, _)| *t == tag) {
            match edt_child(e, n) {
                Some(c) => flag(tag, c)?,
                None => None,
            }
        } else if tag == "Type" && matches!(cls, "Attribute" | "Parameter" | "Column") {
            Some(match child(e, "valueType") {
                Some(c) => type_desc(cx, tag, c)?,
                None => vec!["<Type/>".into()],
            })
        } else if let Some(rule) = sc.and_then(|s| s.get(tag)) {
            scalar_value(rule, e)?.map(|v| {
                vec![if v.is_empty() {
                    format!("<{tag}/>")
                } else {
                    format!("<{tag}>{v}</{tag}>")
                }]
            })
        } else {
            match edt_child(e, tag) {
                Some(c) => by_value(cx, cls, tag, e, c)?,
                None => {
                    if tag == "Title" && raw(e, "formatted") == Some("true") {
                        Some(vec!["<Title formatted=\"true\"/>".into()])
                    } else {
                        None
                    }
                }
            }
        };
        if let Some(l) = lines {
            body.extend(l);
        }
    }
    check_children(cx, cls, e)?;
    let mut attrs = String::new();
    if let Some(name) = raw(e, "name") {
        attrs.push_str(&format!(" name=\"{}\"", esc_attr(name)));
    }
    if cls != "Form"
        && let Some(id) = raw(e, "id")
    {
        attrs.push_str(&format!(" id=\"{}\"", esc_attr(id)));
    }
    if let Some(di) = child(e, "displayImportance") {
        if n_kids(di) > 0 {
            return Err(fail("adaptive display importance"));
        }
        attrs.push_str(&format!(
            " DisplayImportance=\"{}\"",
            esc_attr(di.text().unwrap_or_default())
        ));
    }
    if cls == "Form" {
        return Ok(body);
    }
    if body.is_empty() {
        return Ok(vec![format!("<{cls}{attrs}/>")]);
    }
    let mut out = vec![format!("<{cls}{attrs}>")];
    out.extend(indent(body, "\t"));
    out.push(format!("</{cls}>"));
    Ok(out)
}

pub(crate) fn form_with(
    r: &FormRules,
    root: El,
    types: &BTreeMap<String, String>,
    dcss: &BTreeMap<String, Vec<u8>>,
    schema_ns: bool,
) -> Result<Vec<u8>, Fail> {
    if local(root) != "Form" {
        return Err(fail(format!("form root {}", local(root))));
    }
    if root.descendants().any(|n| n.is_comment() || n.is_pi()) {
        return Err(fail("form: comment or processing instruction"));
    }
    let cx = Cx {
        r,
        types,
        form: root,
        dcss,
        used: Default::default(),
    };
    let body = element(&cx, "Form", root)?;
    if let Some(n) = dcss.keys().find(|k| !cx.used.borrow().contains(*k)) {
        return Err(fail(format!(
            "list settings of {n}: no dynamic list of that name"
        )));
    }
    if !schema_ns && body.iter().any(|l| l.contains("dcssch:")) {
        return Err(fail(
            "form: composition schema fields under a compatibility without them",
        ));
    }
    let mut s = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n");
    if schema_ns {
        s.push_str(FORM_HEADER);
    } else {
        s.push_str(&FORM_HEADER.replace(
            " xmlns:dcssch=\"http://v8.1c.ru/8.1/data-composition-system/schema\"",
            "",
        ));
    }
    s.push_str("\r\n");
    for l in body {
        let l = format!("\t{l}");
        let tabs = l.len() - l.trim_start_matches('\t').len();
        s.push_str(&l.replace(DEPTH, &(tabs + 1).to_string()));
        s.push_str("\r\n");
    }
    s.push_str("</Form>");
    Ok(s.into_bytes())
}
