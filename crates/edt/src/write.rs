use crate::rules::{Owner, Rules};
use crate::{Error, Fail, Options, Translation};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

type Node<'a, 'i> = roxmltree::Node<'a, 'i>;
pub(crate) type Lines = Vec<String>;

const MD: &str = "http://v8.1c.ru/8.3/MDClasses";
const XR: &str = "http://v8.1c.ru/8.3/xcf/readable";
const V8: &str = "http://v8.1c.ru/8.1/data/core";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const PD: &str = "http://v8.1c.ru/8.3/xcf/predef";
const EP: &str = "http://v8.1c.ru/8.3/xcf/extrnprops";
const APP: &str = "http://v8.1c.ru/8.2/managed-application/core";

#[derive(Debug, Deserialize)]
pub(crate) struct WOwner {
    order: Vec<String>,
    props: BTreeMap<String, WProp>,
    #[serde(default)]
    extension: Option<String>,
    #[serde(default)]
    extension_order: Vec<String>,
    #[serde(default)]
    extension_empty: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct WProp {
    name: String,
    omit: Vec<String>,
    #[serde(default)]
    keep_empty: bool,
    #[serde(default)]
    values: Vec<String>,
}

pub(crate) type WRules = BTreeMap<String, WOwner>;

static WRITE_RULES: OnceLock<Result<WRules, String>> = OnceLock::new();

fn wrules() -> Result<&'static WRules, Error> {
    WRITE_RULES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../data/write.json")).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| Error::Rules(format!("write: {e}")))
}

fn fail(what: impl Into<String>) -> Fail {
    Fail::rule(what)
}

fn local<'a>(n: Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn kids<'a, 'i>(n: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(|c| c.is_element())
}

fn child<'a, 'i>(n: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    kids(n).find(|c| c.tag_name().namespace() == Some(ns) && local(*c) == name)
}

fn text_of<'a>(n: Node<'a, '_>, ns: &str, name: &str) -> &'a str {
    child(n, ns, name)
        .and_then(|c| c.text())
        .unwrap_or_default()
}

fn xsi<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attribute((XSI, name))
}

pub(crate) fn eesc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
}

fn clark(a: &roxmltree::Attribute) -> String {
    match a.namespace() {
        Some(ns) => format!("{{{ns}}}{}", a.name()),
        None => a.name().to_string(),
    }
}

fn attrs_text(n: Node) -> String {
    let mut a: Vec<(String, &str, &str)> = n
        .attributes()
        .map(|x| (clark(&x), x.name(), x.value()))
        .collect();
    a.sort();
    a.iter().map(|(_, k, v)| format!("@{k}={v}")).collect()
}

fn canon(x: Node) -> String {
    let mut parts = vec![local(x).to_string()];
    let mut a: Vec<(String, &str, &str)> = x
        .attributes()
        .map(|y| (clark(&y), y.name(), y.value()))
        .collect();
    a.sort();
    parts.extend(a.iter().map(|(_, k, v)| format!("@{k}={v}")));
    for z in x.descendants().filter(|z| z.is_element() && *z != x) {
        parts.push(format!(
            "{}={}{}",
            local(z),
            z.text().unwrap_or_default().trim(),
            attrs_text(z)
        ));
    }
    if kids(x).next().is_none() {
        parts.push(format!("={}", x.text().unwrap_or_default()));
    }
    parts.join("|")
}

#[derive(Clone, Copy)]
enum Prop<'a, 'i> {
    El(Node<'a, 'i>),
    Name(&'a str),
}

impl Prop<'_, '_> {
    fn canon(&self) -> String {
        match self {
            Prop::El(n) => canon(*n),
            Prop::Name(t) => format!("Name|={t}"),
        }
    }
}

struct Cx<'r> {
    w: &'r WRules,
    r: &'r Rules,
    root: &'r Path,
    used: std::cell::RefCell<BTreeSet<PathBuf>>,
    options: &'r Options,
    total: std::cell::Cell<u64>,
    extension: bool,
}

impl Cx<'_> {
    fn read(&self, path: &Path) -> Result<Option<String>, Fail> {
        let meta = match std::fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(_) => return Ok(None),
        };
        if !meta.is_file() || meta.len() > self.options.max_file_bytes {
            return Err(fail(format!(
                "file {}: not a file or too large",
                path.display()
            )));
        }
        self.total.set(self.total.get().saturating_add(meta.len()));
        if self.total.get() > self.options.max_total_bytes {
            return Err(fail("total byte limit"));
        }
        let bytes = std::fs::read(path).map_err(|e| fail(format!("{}: {e}", path.display())))?;
        let text = String::from_utf8(bytes).map_err(|_| fail("not UTF-8"))?;
        let text = text.trim_start_matches('\u{feff}').to_string();
        crate::depth_within(&text, crate::MAX_DEPTH).map_err(Fail)?;
        self.used.borrow_mut().insert(path.to_path_buf());
        Ok(Some(text))
    }
}

pub(crate) fn type_name(r: &Rules, c: Node) -> Result<String, Fail> {
    let el = format!("v8:{}", local(c));
    let mut v = c.text().unwrap_or_default().trim().to_string();
    if let Some((pre, rest)) = v.split_once(':')
        && pre.len() > 3
        && pre.starts_with('d')
        && pre.ends_with("p1")
        && pre[1..pre.len() - 2].bytes().all(|b| b.is_ascii_digit())
        && c.lookup_namespace_uri(Some(pre))
            == Some("http://v8.1c.ru/8.1/data/enterprise/current-config")
    {
        v = format!("cfg:{rest}");
    }
    let simple = [
        ("xs:string", "String"),
        ("xs:boolean", "Boolean"),
        ("xs:dateTime", "Date"),
        ("xs:decimal", "Number"),
    ];
    if el == "v8:Type"
        && let Some((_, n)) = simple.iter().find(|(k, _)| *k == v)
    {
        return Ok(n.to_string());
    }
    let inv = |e: &str, val: &str| {
        r.types
            .iter()
            .find(|(_, f)| f.split_once('|') == Some((e, val)))
            .map(|(k, _)| k.clone())
    };
    if let Some(k) = inv(&el, &v) {
        return Ok(k.strip_prefix("cat:").unwrap_or(&k).to_string());
    }
    if let Some((head, rest)) = v.split_once('.')
        && let Some(k) = inv(&el, head)
        && let Some(cat) = k.strip_prefix("cat:")
    {
        return Ok(format!("{cat}.{rest}"));
    }
    Err(fail(format!("type {el} {v}")))
}

fn type_lines(r: &Rules, n: &str, v: Node) -> Result<Lines, Fail> {
    type_lines_by(n, v, &|c| type_name(r, c))
}

pub(crate) fn type_lines_by(
    n: &str,
    v: Node,
    name_of: &dyn Fn(Node) -> Result<String, Fail>,
) -> Result<Lines, Fail> {
    let mut out = vec![format!("<{n}>")];
    let mut quals: Vec<(String, Lines)> = Vec::new();
    for c in kids(v) {
        if c.tag_name().namespace() != Some(V8) {
            return Err(fail("type part"));
        }
        match local(c) {
            "Type" | "TypeSet" => out.push(format!("  <types>{}</types>", eesc(&name_of(c)?))),
            t @ ("StringQualifiers" | "BinaryQualifiers") => {
                let ln = child(c, V8, "Length").and_then(|z| z.text()).unwrap_or("0");
                let al = child(c, V8, "AllowedLength")
                    .and_then(|z| z.text())
                    .unwrap_or("Variable");
                let mut body = Vec::new();
                if ln != "0" {
                    body.push(format!("    <length>{}</length>", eesc(ln)));
                }
                if al == "Fixed" {
                    body.push("    <fixed>true</fixed>".into());
                }
                let name = if t == "StringQualifiers" {
                    "stringQualifiers"
                } else {
                    "binaryQualifiers"
                };
                quals.push((name.into(), body));
            }
            "NumberQualifiers" => {
                let d = child(c, V8, "Digits").and_then(|z| z.text()).unwrap_or("0");
                let f = child(c, V8, "FractionDigits")
                    .and_then(|z| z.text())
                    .unwrap_or("0");
                let sign = child(c, V8, "AllowedSign")
                    .and_then(|z| z.text())
                    .unwrap_or("Any");
                let mut body = Vec::new();
                if d != "0" {
                    body.push(format!("    <precision>{}</precision>", eesc(d)));
                }
                if f != "0" {
                    body.push(format!("    <scale>{}</scale>", eesc(f)));
                }
                if sign == "Nonnegative" {
                    body.push("    <nonNegative>true</nonNegative>".into());
                }
                quals.push(("numberQualifiers".into(), body));
            }
            "DateQualifiers" => {
                let fr = child(c, V8, "DateFractions")
                    .and_then(|z| z.text())
                    .unwrap_or("DateTime");
                let body = if fr == "DateTime" {
                    Vec::new()
                } else {
                    vec![format!("    <dateFractions>{}</dateFractions>", eesc(fr))]
                };
                quals.push(("dateQualifiers".into(), body));
            }
            t => return Err(fail(format!("type part {t}"))),
        }
    }
    for (q, body) in quals {
        if body.is_empty() {
            out.push(format!("  <{q}/>"));
        } else {
            out.push(format!("  <{q}>"));
            out.extend(body);
            out.push(format!("  </{q}>"));
        }
    }
    if out.len() == 1 {
        return Ok(vec![format!("<{n}/>")]);
    }
    out.push(format!("</{n}>"));
    Ok(out)
}

const VALUE_INV: [(&str, &str, Option<&str>); 5] = [
    ("xs:string", "core:StringValue", Some("")),
    ("xs:decimal", "core:NumberValue", None),
    ("xs:boolean", "core:BooleanValue", Some("false")),
    ("xs:dateTime", "core:DateValue", None),
    ("xr:DesignTimeRef", "core:ReferenceValue", Some("")),
];

pub(crate) fn value_lines(n: &str, v: Node) -> Result<Lines, Fail> {
    if xsi(v, "nil") == Some("true") {
        return Ok(vec![format!("<{n} xsi:type=\"core:UndefinedValue\"/>")]);
    }
    let t = match xsi(v, "type") {
        Some("xr:MDObjectRef") => "xr:DesignTimeRef",
        Some(t) => t,
        None => return Err(fail("value without a type")),
    };
    let Some((_, edt, empty)) = VALUE_INV.iter().find(|(x, _, _)| *x == t) else {
        return Err(fail(format!("value type {t}")));
    };
    if kids(v).next().is_some() {
        return Err(fail("value shape"));
    }
    let text = v.text().unwrap_or_default();
    if Some(text) == *empty {
        return Ok(vec![format!("<{n} xsi:type=\"{edt}\"/>")]);
    }
    Ok(vec![
        format!("<{n} xsi:type=\"{edt}\">"),
        format!("  <value>{}</value>", eesc(text)),
        format!("</{n}>"),
    ])
}

fn indent(lines: Lines, tabs: &str) -> impl Iterator<Item = String> + '_ {
    lines.into_iter().map(move |l| format!("{tabs}{l}"))
}

fn wrap(n: &str, body: Lines) -> Lines {
    let mut out = vec![format!("<{n}>")];
    out.extend(indent(body, "  "));
    out.push(format!("</{n}>"));
    out
}

pub(crate) fn color_lines(text: &str) -> Result<Lines, Fail> {
    if let Some(hex) = text.strip_prefix('#')
        && hex.len() == 6
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let c = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or_default();
        let body: Lines = [("red", c(0)), ("green", c(2)), ("blue", c(4))]
            .iter()
            .filter(|(_, v)| *v != 0)
            .map(|(k, v)| format!("<{k}>{v}</{k}>"))
            .collect();
        if body.is_empty() {
            return Ok(vec!["<value xsi:type=\"core:ColorDef\"/>".into()]);
        }
        let mut out = vec!["<value xsi:type=\"core:ColorDef\">".to_string()];
        out.extend(indent(body, "  "));
        out.push("</value>".into());
        return Ok(out);
    }
    for (a, b) in [
        ("style:", "Style."),
        ("web:", "Web."),
        ("pal:", "Palette."),
        ("win:", "Windows."),
    ] {
        if let Some(rest) = text.strip_prefix(a) {
            return Ok(vec![
                "<value xsi:type=\"core:ColorRef\">".into(),
                format!("  <color>{}</color>", eesc(&format!("{b}{rest}"))),
                "</value>".into(),
            ]);
        }
    }
    Err(fail(format!("color {text}")))
}

pub(crate) fn font_lines(v: Node) -> Result<Lines, Fail> {
    let a = |k: &str| v.attribute(k);
    let kind = a("kind");
    let mut body = Vec::new();
    let style = match kind {
        Some("StyleItem") => {
            let r = a("ref")
                .and_then(|r| r.strip_prefix("style:"))
                .ok_or_else(|| fail("font ref"))?;
            if a("faceName").is_some() {
                return Err(fail("font face of a style font"));
            }
            body.push(format!("<font>Style.{}</font>", eesc(r)));
            true
        }
        Some("Absolute") => {
            if let Some(f) = a("faceName").filter(|f| !f.is_empty()) {
                body.push(format!("<faceName>{}</faceName>", eesc(f)));
            }
            false
        }
        _ => return Err(fail("font kind")),
    };
    if let Some(h) = a("height") {
        body.push(format!(
            "<height>{}</height>",
            eesc(&if h.contains('.') {
                h.to_string()
            } else {
                format!("{h}.0")
            })
        ));
    }
    for k in ["bold", "italic", "underline", "strikeout"] {
        if let Some(x) = a(k)
            && (style || x != "false")
        {
            body.push(format!("<{k}>{}</{k}>", eesc(x)));
        }
    }
    if let Some(x) = a("scale")
        && (style || x != "100")
    {
        body.push(format!("<scale>{}</scale>", eesc(x)));
    }
    if v.attributes().any(|x| {
        x.namespace().is_none()
            && !matches!(
                x.name(),
                "ref"
                    | "faceName"
                    | "height"
                    | "bold"
                    | "italic"
                    | "underline"
                    | "strikeout"
                    | "kind"
                    | "scale"
            )
    }) {
        return Err(fail("font attribute"));
    }
    let t = if style {
        "core:FontRef"
    } else {
        "core:FontDef"
    };
    let mut out = vec![format!("<value xsi:type=\"{t}\">")];
    out.extend(indent(body, "  "));
    out.push("</value>".into());
    Ok(out)
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn prop_lines(cx: &Cx, own: &str, p: &str, n: &str, v: Node) -> Result<Lines, Fail> {
    let fo: Option<&Owner> = cx.r.owners.get(own);
    if xsi(v, "nil") == Some("true") {
        return Ok(vec![format!("<{n} xsi:type=\"core:UndefinedValue\"/>")]);
    }
    let t = xsi(v, "type");
    if t == Some("v8ui:Color") {
        return Ok(wrap_typed(
            n,
            "core:ColorValue",
            color_lines(v.text().unwrap_or_default().trim())?,
        ));
    }
    if t == Some("v8ui:Font") {
        return Ok(wrap_typed(n, "core:FontValue", font_lines(v)?));
    }
    let ks: Vec<&str> = kids(v).map(local).collect();
    if own == "PaletteColor" && p == "Color" && ks.is_empty() {
        let mut lines = color_lines(v.text().unwrap_or_default().trim())?;
        if let Some(first) = lines.first_mut() {
            *first = first.replacen("<value", &format!("<{n}"), 1);
        }
        if let Some(last) = lines.last_mut()
            && last == "</value>"
        {
            *last = format!("</{n}>");
        }
        return Ok(lines);
    }
    match p {
        "Characteristics" => {
            let mut out = Vec::new();
            for ch in kids(v) {
                let ct = child(ch, XR, "CharacteristicTypes")
                    .ok_or_else(|| fail("characteristic shape"))?;
                let cv = child(ch, XR, "CharacteristicValues")
                    .ok_or_else(|| fail("characteristic shape"))?;
                let mut body = vec![format!(
                    "<characteristicTypes>{}</characteristicTypes>",
                    eesc(ct.attribute("from").unwrap_or_default())
                )];
                for f in ["KeyField", "TypesFilterField"] {
                    let e = lower_first(f);
                    body.push(format!("<{e}>{}</{e}>", eesc(text_of(ct, XR, f))));
                }
                if let Some(tv) =
                    child(ct, XR, "TypesFilterValue").filter(|tv| xsi(*tv, "nil") != Some("true"))
                {
                    body.extend(value_lines("typesFilterValue", tv)?);
                }
                for f in ["DataPathField", "MultipleValuesUseField"] {
                    let e = lower_first(f);
                    body.push(format!("<{e}>{}</{e}>", eesc(text_of(ct, XR, f))));
                }
                body.push(format!(
                    "<characteristicValues>{}</characteristicValues>",
                    eesc(cv.attribute("from").unwrap_or_default())
                ));
                for f in [
                    "ObjectField",
                    "TypeField",
                    "ValueField",
                    "MultipleValuesKeyField",
                    "MultipleValuesOrderField",
                ] {
                    let t = text_of(cv, XR, f);
                    if !t.is_empty() {
                        let e = lower_first(f);
                        body.push(format!("<{e}>{}</{e}>", eesc(t)));
                    }
                }
                out.extend(wrap(n, body));
            }
            return Ok(out);
        }
        "UsedMobileApplicationFunctionalities" => {
            let m = fo
                .and_then(|o| o.mobile.as_ref())
                .ok_or_else(|| fail("mobile functionalities"))?;
            let mut out = Vec::new();
            for f in kids(v) {
                if local(f) != "functionality" {
                    return Err(fail(format!("mobile functionalities part {}", local(f))));
                }
                let name = text_of(f, APP, "functionality");
                let usage = text_of(f, APP, "use");
                if m.default.get(name).map(String::as_str) == Some(usage) {
                    continue;
                }
                let mut body = Vec::new();
                if name != "Biometrics" {
                    body.push(format!("<functionality>{}</functionality>", eesc(name)));
                }
                if usage != "false" {
                    body.push(format!("<use>{}</use>", eesc(usage)));
                }
                out.extend(wrap("functionality", body));
            }
            return Ok(if out.is_empty() {
                Vec::new()
            } else {
                wrap(n, out)
            });
        }
        "XDTOPackages" => {
            let mut out = Vec::new();
            for it in kids(v) {
                let val = child(it, XR, "Value").ok_or_else(|| fail("xdto package shape"))?;
                out.extend(value_lines(n, val)?);
            }
            return Ok(out);
        }
        "Content" if own == "CommonAttribute" => {
            let mut out = Vec::new();
            for it in kids(v) {
                let mut body = vec![format!(
                    "<metadata>{}</metadata>",
                    eesc(text_of(it, XR, "Metadata"))
                )];
                let usage = child(it, XR, "Use")
                    .and_then(|z| z.text())
                    .unwrap_or("Auto");
                if usage != "Auto" {
                    body.push(format!("<use>{}</use>", eesc(usage)));
                }
                if child(it, XR, "ConditionalSeparation").is_some_and(|z| {
                    kids(z).next().is_some() || !z.text().unwrap_or_default().is_empty()
                }) {
                    return Err(fail("conditional separation"));
                }
                out.extend(wrap(n, body));
            }
            return Ok(out);
        }
        "ChoiceParameterLinks" => {
            let mut out = Vec::new();
            for ln in kids(v) {
                let mut body = vec![format!("<name>{}</name>", eesc(text_of(ln, XR, "Name")))];
                let ch = child(ln, XR, "ValueChange")
                    .and_then(|z| z.text())
                    .unwrap_or("Clear");
                if ch != "Clear" {
                    body.push(format!("<changeMode>{}</changeMode>", eesc(ch)));
                }
                body.push(format!(
                    "<field>{}</field>",
                    eesc(text_of(ln, XR, "DataPath"))
                ));
                out.extend(wrap(n, body));
            }
            return Ok(out);
        }
        "ChoiceParameters" => {
            let mut out = Vec::new();
            for it in kids(v) {
                let val = child(it, APP, "value").ok_or_else(|| fail("choice parameter shape"))?;
                let mut body = vec![format!(
                    "<name>{}</name>",
                    eesc(it.attribute("name").unwrap_or_default())
                )];
                body.extend(value_lines("value", val)?);
                out.extend(wrap(n, body));
            }
            return Ok(out);
        }
        _ => {}
    }
    if ks == ["Ref", "LoadTransparent"] && kids(v).all(|c| c.tag_name().namespace() == Some(XR)) {
        let r = text_of(v, XR, "Ref");
        let lt = text_of(v, XR, "LoadTransparent");
        let cat = r.split('.').next().unwrap_or_default();
        let learned = fo
            .and_then(|o| o.picture.get(p))
            .and_then(|m| m.get(cat))
            .map(String::as_str)
            .or(match cat {
                "StdPicture" => Some("true"),
                "CommonPicture" => Some("false"),
                _ => None,
            });
        let mut out = vec![
            format!("<{n} xsi:type=\"core:PictureRef\">"),
            format!("  <picture>{}</picture>", eesc(r)),
        ];
        if learned != Some(lt) {
            out.push(format!("  <loadTransparent>{}</loadTransparent>", eesc(lt)));
        }
        out.push(format!("</{n}>"));
        return Ok(out);
    }
    if t.is_some() && ks.is_empty() {
        return value_lines(n, v);
    }
    if !ks.is_empty() && kids(v).all(|c| c.tag_name().namespace() == Some(V8) && local(c) == "item")
    {
        let mut out = Vec::new();
        for it in kids(v) {
            out.push(format!("<{n}>"));
            out.push(format!("  <key>{}</key>", eesc(text_of(it, V8, "lang"))));
            out.push(format!(
                "  <value>{}</value>",
                eesc(text_of(it, V8, "content"))
            ));
            out.push(format!("</{n}>"));
        }
        return Ok(out);
    }
    if matches!(ks.first(), Some(&"Type" | &"TypeSet")) {
        return type_lines(cx.r, n, v);
    }
    if let Some(list) = fo.and_then(|o| o.lists.get(p))
        && kids(v).all(|c| kids(c).next().is_none())
    {
        return Ok(kids(v)
            .map(|c| {
                let t = c.text().unwrap_or_default();
                let t = list
                    .map
                    .iter()
                    .find(|(_, x)| x.as_str() == t)
                    .map(|(k, _)| k.as_str())
                    .unwrap_or(t);
                format!("<{n}>{}</{n}>", eesc(t))
            })
            .collect());
    }
    if ks.is_empty() && v.attributes().next().is_none() {
        let raw = v.text().unwrap_or_default();
        let versioned = matches!(
            p,
            "CompatibilityMode" | "ConfigurationExtensionCompatibilityMode"
        );
        let map = fo.and_then(|o| {
            o.maps.get(p).or_else(|| {
                (p == "ConfigurationExtensionCompatibilityMode")
                    .then(|| o.maps.get("CompatibilityMode"))
                    .flatten()
            })
        });
        let found = map.and_then(|m| {
            m.iter()
                .find(|(_, x)| x.as_str() == raw)
                .map(|(k, _)| k.to_string())
        });
        let version = |x: &str| -> Option<String> {
            let parts: Vec<&str> = x.strip_prefix("Version")?.split('_').collect();
            (parts.len() == 3
                && parts
                    .iter()
                    .all(|z| !z.is_empty() && z.bytes().all(|b| b.is_ascii_digit())))
            .then(|| parts.join("."))
        };
        let text_owned = match (found, map) {
            (Some(k), _) => k,
            (None, Some(m))
                if versioned
                    && !m.is_empty()
                    && m.iter()
                        .all(|(k, x)| version(x).as_deref() == Some(k.as_str()))
                    && version(raw).is_some() =>
            {
                version(raw).unwrap_or_default()
            }
            _ if versioned && raw.starts_with("Version") => {
                return Err(fail(format!("{own}.{p}: version {raw} not in the table")));
            }
            _ => raw.to_string(),
        };
        let text = text_owned.as_str();
        if p.starts_with("XDTO")
            && p.ends_with("ValueType")
            && let Some((pre, nm)) = text.split_once(':')
        {
            let uri = match pre {
                "xs" => "http://www.w3.org/2001/XMLSchema",
                "v8" => "http://v8.1c.ru/8.1/data/core",
                _ => return Err(fail(format!("xdto prefix {pre}"))),
            };
            return Ok(vec![
                format!("<{n}>"),
                format!("  <name>{}</name>", eesc(nm)),
                format!("  <nsUri>{uri}</nsUri>"),
                format!("</{n}>"),
            ]);
        }
        if text.is_empty() {
            return Ok(vec![format!("<{n}/>")]);
        }
        return Ok(vec![format!("<{n}>{}</{n}>", eesc(text))]);
    }
    Err(fail(format!("{own}.{p}: no writer")))
}

fn wrap_typed(n: &str, t: &str, body: Lines) -> Lines {
    let mut out = vec![format!("<{n} xsi:type=\"{t}\">")];
    out.extend(indent(body, "  "));
    out.push(format!("</{n}>"));
    out
}

fn predefined_item(cx: &Cx, own: &str, z: Node, tag: &str) -> Result<Lines, Fail> {
    let mut out = vec![
        format!(
            "<{tag} id=\"{}\">",
            eesc(z.attribute("id").unwrap_or_default())
        ),
        format!("  <name>{}</name>", eesc(text_of(z, PD, "Name"))),
    ];
    for c in kids(z) {
        if !matches!(
            local(c),
            "Name" | "Code" | "Description" | "Type" | "IsFolder" | "ChildItems"
        ) {
            return Err(fail(format!("predefined item {}", local(c))));
        }
    }
    let d = text_of(z, PD, "Description");
    if !d.is_empty() {
        out.push(format!("  <description>{}</description>", eesc(d)));
    }
    if let Some(code) = child(z, PD, "Code") {
        let t = code.text().unwrap_or_default();
        match xsi(code, "type") {
            Some("xs:decimal") => out.extend([
                "  <code xsi:type=\"core:NumberValue\">".into(),
                format!("    <value>{}</value>", eesc(t)),
                "  </code>".into(),
            ]),
            None if own == "Catalog" => out.extend([
                "  <code xsi:type=\"core:StringValue\">".into(),
                format!("    <value>{}</value>", eesc(t)),
                "  </code>".into(),
            ]),
            None if t.is_empty() => {}
            _ => return Err(fail("predefined code")),
        }
    }
    if let Some(ty) = child(z, PD, "Type") {
        out.extend(indent(type_lines(cx.r, "type", ty)?, "  "));
    }
    if text_of(z, PD, "IsFolder") == "true" {
        out.push("  <isFolder>true</isFolder>".into());
    }
    if let Some(ch) = child(z, PD, "ChildItems") {
        for c in kids(ch) {
            out.extend(indent(predefined_item(cx, own, c, "content")?, "  "));
        }
    }
    out.push(format!("</{tag}>"));
    Ok(out)
}

pub(crate) fn plain_name(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or_default().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit());
    !s.is_empty()
        && s != "."
        && s != ".."
        && !s.contains(['/', '\\', ':', '\0', '*', '?', '"', '<', '>', '|'])
        && !s.chars().any(char::is_control)
        && !s.ends_with(['.', ' '])
        && !device
}

fn dir_of(kind: &str) -> String {
    match kind {
        "FilterCriterion" => "FilterCriteria".into(),
        "BusinessProcess" => "BusinessProcesses".into(),
        k if k.starts_with("ChartOf") => format!("ChartsOf{}", &k["ChartOf".len()..]),
        k => format!("{k}s"),
    }
}

fn read_file(cx: &Cx, path: &Path) -> Result<Vec<u8>, Fail> {
    let meta = std::fs::symlink_metadata(path).map_err(|e| fail(e.to_string()))?;
    if !meta.is_file() || meta.len() > cx.options.max_file_bytes {
        return Err(fail("not a regular file or too large"));
    }
    cx.total.set(cx.total.get().saturating_add(meta.len()));
    if cx.total.get() > cx.options.max_total_bytes {
        return Err(fail("total byte limit"));
    }
    std::fs::read(path).map_err(|e| fail(e.to_string()))
}

fn props_checked<'a, 'i>(x: Node<'a, 'i>) -> Result<BTreeMap<String, Prop<'a, 'i>>, Fail> {
    let mut out = BTreeMap::new();
    if let Some(p) = child(x, MD, "Properties") {
        for c in kids(p) {
            if c.tag_name().namespace() != Some(MD)
                || out.insert(local(c).to_string(), Prop::El(c)).is_some()
            {
                return Err(fail(format!(
                    "property {} twice or of another namespace",
                    local(c)
                )));
            }
        }
    }
    Ok(out)
}

fn check_object(x: Node, own: &str) -> Result<(), Fail> {
    if x.attributes()
        .any(|a| a.name() != "uuid" || a.namespace().is_some())
    {
        return Err(fail(format!("{own}: attributes of the object element")));
    }
    for c in kids(x) {
        if c.tag_name().namespace() != Some(MD)
            || !matches!(local(c), "InternalInfo" | "Properties" | "ChildObjects")
        {
            return Err(fail(format!("{own}: element {}", local(c))));
        }
    }
    if let Some(ii) = child(x, MD, "InternalInfo") {
        let mut cats = BTreeSet::new();
        for c in kids(ii) {
            match (c.tag_name().namespace(), local(c)) {
                (Some(XR), "GeneratedType") => {
                    let cat = c
                        .attribute("category")
                        .ok_or_else(|| fail("generated type without a category"))?;
                    if !cats.insert(cat.to_string()) {
                        return Err(fail("generated type category twice"));
                    }
                }
                (Some(XR), "ContainedObject") => {}
                (Some(XR), "ThisNode") if own == "ExchangePlan" => {}
                (_, n) => return Err(fail(format!("{own}: internal info {n}"))),
            }
        }
    }
    Ok(())
}

fn nested_object<'a, 'i>(
    doc: &'a roxmltree::Document<'i>,
    kind: &str,
    name: &str,
) -> Result<Node<'a, 'i>, Fail> {
    let root = doc.root_element();
    let mut it = kids(root);
    let so = it.next().ok_or_else(|| fail("empty object file"))?;
    if it.next().is_some() || local(root) != "MetaDataObject" || local(so) != kind {
        return Err(fail(format!("an object file of another shape than {kind}")));
    }
    let n = child(so, MD, "Properties")
        .map(|p| text_of(p, MD, "Name"))
        .unwrap_or_default();
    if n.nfc().collect::<String>() != name.nfc().collect::<String>() {
        return Err(fail(format!("{kind} {name}: another name inside")));
    }
    check_object(so, kind)?;
    Ok(so)
}

fn obj_dir(path: &Path) -> PathBuf {
    path.with_extension("")
}

#[allow(clippy::too_many_arguments)]
fn write_el(
    cx: &Cx,
    own: &str,
    x: Option<Node>,
    tag: &str,
    path: &Path,
    attrs: &[(&str, String)],
    props: &BTreeMap<String, Prop>,
) -> Result<Lines, Fail> {
    let adopted =
        matches!(props.get("ObjectBelonging"), Some(Prop::El(v)) if v.text() == Some("Adopted"));
    if adopted && !cx.extension {
        return Err(fail(format!(
            "{own}: a borrowed element outside an extension"
        )));
    }
    let key = if adopted {
        format!("Adopted:{own}")
    } else {
        own.to_string()
    };
    let r = cx.w.get(&key).ok_or_else(|| fail(format!("owner {key}")))?;
    let fo = cx.r.owners.get(own);
    let mut attrs = attrs.to_vec();
    if adopted {
        match props.get("ExtendedConfigurationObject") {
            Some(Prop::El(v)) => attrs.insert(
                1.min(attrs.len()),
                (
                    "extendedConfigurationObject",
                    v.text().unwrap_or_default().to_string(),
                ),
            ),
            _ if own == "Configuration" => {}
            _ => {
                return Err(fail(format!(
                    "{own}: adopted without its object of the base"
                )));
            }
        }
    }
    let groups: BTreeMap<&str, &crate::rules::ChildGroup> = fo
        .and_then(|o| o.child_objects.as_ref())
        .map(|g| g.iter().map(|g| (g.edt.as_str(), g)).collect())
        .unwrap_or_default();
    let in_order = |n: &str| r.order.iter().any(|o| o == n);
    for (p, v) in props {
        if p == "StandardAttributes" && in_order("standardAttributes") {
            continue;
        }
        if adopted && matches!(p.as_str(), "ExtendedConfigurationObject" | "Type") {
            if p == "Type" && !r.extension_order.iter().any(|e| e == "typeExtension") {
                return Err(fail(format!(
                    "{own}: a controlled type not seen in the pairs"
                )));
            }
            continue;
        }
        if adopted
            && own != "Configuration"
            && !matches!(p.as_str(), "ObjectBelonging" | "Name" | "Comment")
            && !r
                .props
                .get(p)
                .is_some_and(|rp| r.extension_order.contains(&rp.name))
        {
            return Err(fail(format!(
                "{own}.{p}: a controlled property not seen in the pairs"
            )));
        }
        let rp = r
            .props
            .get(p)
            .ok_or_else(|| fail(format!("{own}.{p}: unknown property")))?;
        if !in_order(&rp.name) && !rp.omit.contains(&v.canon()) {
            return Err(fail(format!("{own}.{p}: no place in EDT")));
        }
    }
    if let Some(ii) = x.and_then(|x| child(x, MD, "InternalInfo")) {
        if kids(ii).any(|c| local(c) == "GeneratedType") && !in_order("producedTypes") {
            return Err(fail(format!(
                "{own}: generated types without a place in EDT"
            )));
        }
        if kids(ii).any(|c| local(c) == "ContainedObject") && !in_order("containedObjects") {
            return Err(fail(format!(
                "{own}: contained objects without a place in EDT"
            )));
        }
    }
    let co = x.and_then(|x| child(x, MD, "ChildObjects"));
    if let Some(co) = co {
        for c in kids(co) {
            if !groups
                .values()
                .any(|g| g.tag == local(c) && in_order(&g.edt))
            {
                return Err(fail(format!(
                    "{own}: child {} without a place in EDT",
                    local(c)
                )));
            }
        }
    }
    let by_name: BTreeMap<&str, &str> = r
        .props
        .iter()
        .map(|(p, v)| (v.name.as_str(), p.as_str()))
        .collect();
    let dir = if own == "Configuration" {
        cx.root.to_path_buf()
    } else {
        obj_dir(path)
    };
    let mut body: Lines = Vec::new();
    for n in &r.order {
        let n = n.as_str();
        match n {
            "extension" if adopted => {
                let t = r
                    .extension
                    .as_deref()
                    .ok_or_else(|| fail(format!("{own}: extension of no type")))?;
                let mut lines = Vec::new();
                for e in &r.extension_order {
                    match e.as_str() {
                        "extendedConfigurationObject" => {
                            if props.contains_key("ExtendedConfigurationObject") {
                                lines.push(format!("  <{e}>Checked</{e}>"));
                            }
                        }
                        "typeExtension" => {
                            if let Some(Prop::El(v)) = props.get("Type") {
                                if kids(*v).next().is_none()
                                    && r.extension_empty.iter().any(|z| z == e)
                                {
                                    lines.push(format!("  <{e}/>"));
                                } else {
                                    lines.extend(indent(type_extension(cx.r, *v)?, "  "));
                                }
                            }
                        }
                        _ => {
                            let controlled = r
                                .props
                                .iter()
                                .any(|(p, rp)| rp.name == *e && props.contains_key(p));
                            if controlled {
                                lines.push(format!("  <{e}>Checked</{e}>"));
                            } else if r.extension_empty.contains(e) {
                                lines.push(format!("  <{e}/>"));
                            } else if own == "Configuration" {
                                return Err(fail(format!(
                                    "{own}: controlled {e} without its value"
                                )));
                            }
                        }
                    }
                }
                if lines.is_empty() {
                    body.push(format!("<extension xsi:type=\"{t}\"/>"));
                } else {
                    body.push(format!("<extension xsi:type=\"{t}\">"));
                    body.extend(lines);
                    body.push("</extension>".into());
                }
                continue;
            }
            "producedTypes" => {
                let generated = fo.map(|o| o.generated.as_slice()).unwrap_or_default();
                let ii = x.and_then(|x| child(x, MD, "InternalInfo"));
                let gts: BTreeMap<&str, Node> = ii
                    .map(|ii| {
                        kids(ii)
                            .filter(|g| local(*g) == "GeneratedType")
                            .filter_map(|g| g.attribute("category").map(|c| (c, g)))
                            .collect()
                    })
                    .unwrap_or_default();
                let learned =
                    cx.w.get(&format!("{own}.producedTypes"))
                        .map(|o| o.order.clone());
                let order: Vec<String> = learned
                    .unwrap_or_else(|| generated.iter().filter_map(|g| g.edt.clone()).collect());
                let mut lines = Vec::new();
                for en in &order {
                    let Some(g) = generated.iter().find(|g| g.edt.as_deref() == Some(en)) else {
                        continue;
                    };
                    if let Some(gt) = g.category.as_deref().and_then(|c| gts.get(c)) {
                        lines.push(format!(
                            "  <{en} typeId=\"{}\" valueTypeId=\"{}\"/>",
                            eesc(text_of(*gt, XR, "TypeId")),
                            eesc(text_of(*gt, XR, "ValueId"))
                        ));
                    }
                }
                if gts.len() != lines.len() {
                    return Err(fail(format!("{own}: generated types without a place")));
                }
                if !lines.is_empty() {
                    body.push("<producedTypes>".into());
                    body.extend(lines);
                    body.push("</producedTypes>".into());
                }
                continue;
            }
            "parentSubsystem" => {
                let rel: Vec<String> = path
                    .strip_prefix(cx.root)
                    .unwrap_or(path)
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect();
                let chain: Vec<&String> = (0..rel.len().saturating_sub(2))
                    .step_by(2)
                    .filter(|i| rel[*i] == "Subsystems")
                    .map(|i| &rel[i + 1])
                    .collect();
                if !chain.is_empty() {
                    let s: Vec<String> = chain
                        .iter()
                        .map(|c| format!("Subsystem.{}", eesc(c)))
                        .collect();
                    body.push(format!(
                        "<parentSubsystem>{}</parentSubsystem>",
                        s.join(".")
                    ));
                }
                continue;
            }
            "containedObjects" => {
                if let Some(ii) = x.and_then(|x| child(x, MD, "InternalInfo")) {
                    for c in kids(ii).filter(|c| local(*c) == "ContainedObject") {
                        body.push(format!(
                            "<containedObjects classId=\"{}\" objectId=\"{}\"/>",
                            eesc(text_of(c, XR, "ClassId")),
                            eesc(text_of(c, XR, "ObjectId"))
                        ));
                    }
                }
                continue;
            }
            "content" if own == "ExchangePlan" => {
                if let Some(text) = cx.read(&dir.join("Ext").join("Content.xml"))? {
                    let doc = roxmltree::Document::parse(&text)
                        .map_err(|e| fail(format!("content: {e}")))?;
                    for it in kids(doc.root_element()) {
                        body.push("<content>".into());
                        body.push(format!(
                            "  <mdObject>{}</mdObject>",
                            eesc(text_of(it, EP, "Metadata"))
                        ));
                        let ar = child(it, EP, "AutoRecord")
                            .and_then(|z| z.text())
                            .unwrap_or("Deny");
                        if ar != "Deny" {
                            body.push(format!("  <autoRecord>{}</autoRecord>", eesc(ar)));
                        }
                        body.push("</content>".into());
                    }
                }
                continue;
            }
            "predefined" if matches!(own, "Catalog" | "ChartOfCharacteristicTypes") => {
                if let Some(text) = cx.read(&dir.join("Ext").join("Predefined.xml"))? {
                    let doc = roxmltree::Document::parse(&text)
                        .map_err(|e| fail(format!("predefined: {e}")))?;
                    let items: Vec<Node> = kids(doc.root_element())
                        .filter(|z| local(*z) == "Item")
                        .collect();
                    if !items.is_empty() {
                        body.push("<predefined>".into());
                        for z in items {
                            body.extend(indent(predefined_item(cx, own, z, "items")?, "  "));
                        }
                        body.push("</predefined>".into());
                    }
                }
                continue;
            }
            "mainSectionPicture" | "splash" if own == "Configuration" => {
                let file = if n == "splash" {
                    "Splash.xml"
                } else {
                    "MainSectionPicture.xml"
                };
                if cx.read(&cx.root.join("Ext").join(file))?.is_some() {
                    body.push(format!("<{n}/>"));
                }
                continue;
            }
            "help" => {
                if let Some(text) = cx.read(&dir.join("Ext").join("Help.xml"))? {
                    let doc = roxmltree::Document::parse(&text)
                        .map_err(|e| fail(format!("help: {e}")))?;
                    body.push("<help>".into());
                    for z in kids(doc.root_element()).filter(|z| local(*z) == "Page") {
                        body.push("  <pages>".into());
                        body.push(format!(
                            "    <lang>{}</lang>",
                            eesc(z.text().unwrap_or_default())
                        ));
                        body.push("  </pages>".into());
                    }
                    body.push("</help>".into());
                }
                continue;
            }
            "standardAttributes" => {
                if let Some(Prop::El(sa)) = props.get("StandardAttributes") {
                    for z in kids(*sa) {
                        let mut ps: BTreeMap<String, Prop> = kids(z)
                            .map(|c| (local(c).to_string(), Prop::El(c)))
                            .collect();
                        ps.insert(
                            "Name".into(),
                            Prop::Name(z.attribute("name").unwrap_or_default()),
                        );
                        body.extend(write_el(cx, &format!("{own}.SA"), None, n, path, &[], &ps)?);
                    }
                }
                continue;
            }
            _ => {}
        }
        if let Some(g) = groups.get(n) {
            for c in co.into_iter().flat_map(kids).filter(|c| local(*c) == g.tag) {
                let child_key = format!("{own}.{}", g.tag);
                if g.inline {
                    if c.attributes()
                        .any(|a| a.name() != "uuid" || a.namespace().is_some())
                    {
                        return Err(fail(format!("{own}: attributes of {}", g.tag)));
                    }
                    let ps = props_checked(c)?;
                    body.extend(write_el(
                        cx,
                        &child_key,
                        Some(c),
                        n,
                        path,
                        &[("uuid", c.attribute("uuid").unwrap_or_default().to_string())],
                        &ps,
                    )?);
                } else if own == "Configuration" && g.tag == "Language" {
                    let name = c.text().unwrap_or_default();
                    if !plain_name(name) {
                        return Err(fail("a language name that is not a file name"));
                    }
                    let sub = named(&cx.root.join("Languages"), &format!("{name}.xml"));
                    let text = cx
                        .read(&sub)?
                        .ok_or_else(|| fail("no file of a language"))?;
                    let doc = roxmltree::Document::parse(&text)
                        .map_err(|e| fail(format!("language: {e}")))?;
                    let so = nested_object(&doc, "Language", name)?;
                    let ps = props_checked(so)?;
                    body.extend(write_el(
                        cx,
                        "Language",
                        Some(so),
                        n,
                        &sub,
                        &[("uuid", so.attribute("uuid").unwrap_or_default().to_string())],
                        &ps,
                    )?);
                } else if own == "Configuration" {
                    body.push(format!(
                        "<{n}>{}.{}</{n}>",
                        eesc(&g.tag),
                        eesc(c.text().unwrap_or_default())
                    ));
                } else if own == "Subsystem" {
                    body.push(format!("<{n}>{}</{n}>", eesc(c.text().unwrap_or_default())));
                } else {
                    let name = c.text().unwrap_or_default();
                    if !plain_name(name) {
                        return Err(fail(format!(
                            "{own}: a {} name that is not a file name",
                            g.tag
                        )));
                    }
                    let sub = named(&dir.join(format!("{}s", g.tag)), &format!("{name}.xml"));
                    let text = cx
                        .read(&sub)?
                        .ok_or_else(|| fail(format!("{own}: no file of {}", g.tag)))?;
                    let doc = roxmltree::Document::parse(&text)
                        .map_err(|e| fail(format!("{}: {e}", g.tag)))?;
                    let so = nested_object(&doc, &g.tag, name)?;
                    let ps = props_checked(so)?;
                    body.extend(write_el(
                        cx,
                        &child_key,
                        Some(so),
                        n,
                        &sub,
                        &[("uuid", so.attribute("uuid").unwrap_or_default().to_string())],
                        &ps,
                    )?);
                }
            }
            continue;
        }
        let p = by_name
            .get(n)
            .ok_or_else(|| fail(format!("{own}: EDT element {n} without a source")))?;
        let Some(v) = props.get(*p) else { continue };
        let rp = &r.props[*p];
        let c = v.canon();
        if !rp.values.is_empty() && !rp.values.contains(&c) {
            return Err(fail(format!("{own}.{p}: a value not seen in the pairs")));
        }
        if rp.omit.contains(&c) || (c == format!("{p}|=") && !rp.keep_empty && *p != "Type") {
            continue;
        }
        body.extend(match v {
            Prop::El(v) => prop_lines(cx, own, p, n, *v)?,
            Prop::Name(t) => vec![format!("<{n}>{}</{n}>", eesc(t))],
        });
    }
    if own == "CommonPicture"
        && let Some(text) = cx.read(&dir.join("Ext").join("Picture.xml"))?
    {
        let doc = roxmltree::Document::parse(&text).map_err(|e| fail(format!("picture: {e}")))?;
        if let Some(px) = doc.descendants().find(|z| {
            z.is_element()
                && z.tag_name().namespace() == Some(XR)
                && local(*z) == "TransparentPixel"
        }) {
            let lines = vec![
                "<transparentPixel>".to_string(),
                format!("  <x>{}</x>", eesc(px.attribute("x").unwrap_or("0"))),
                format!("  <y>{}</y>", eesc(px.attribute("y").unwrap_or("0"))),
                "</transparentPixel>".to_string(),
            ];
            let at = body
                .iter()
                .rposition(|l| {
                    l.starts_with("</synonym>")
                        || l.starts_with("<comment")
                        || l.starts_with("<name>")
                })
                .map(|i| i + 1)
                .unwrap_or(body.len());
            body.splice(at..at, lines);
        }
    }
    let a: String = attrs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!(" {k}=\"{}\"", eesc(v)))
        .collect();
    if body.is_empty() {
        return Ok(vec![format!("<{tag}{a}/>")]);
    }
    let mut out = vec![format!("<{tag}{a}>")];
    out.extend(indent(body, "  "));
    out.push(format!("</{tag}>"));
    Ok(out)
}

fn write_object(cx: &Cx, own: &str, x: Node, path: &Path) -> Result<Vec<u8>, Fail> {
    let mut attrs = vec![("uuid", x.attribute("uuid").unwrap_or_default().to_string())];
    if let Some(n) = x
        .children()
        .find(|c| c.is_element() && local(*c) == "InternalInfo")
        .and_then(|ii| child(ii, XR, "ThisNode"))
    {
        attrs.push(("thisNode", n.text().unwrap_or_default().to_string()));
    }
    let props = props_checked(x)?;
    let lines = write_el(
        cx,
        own,
        Some(x),
        &format!("mdclass:{own}"),
        path,
        &attrs,
        &props,
    )?;
    let mut ns = String::new();
    let extension = lines.iter().any(|l| l.contains("\"mdclassExtension:"));
    if lines.iter().any(|l| l.contains("xsi:type")) {
        ns.push_str(" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"");
        if !extension || lines.iter().any(|l| l.contains("\"core:")) {
            ns.push_str(" xmlns:core=\"http://g5.1c.ru/v8/dt/mcore\"");
        }
    }
    ns.push_str(" xmlns:mdclass=\"http://g5.1c.ru/v8/dt/metadata/mdclass\"");
    if extension {
        ns.push_str(" xmlns:mdclassExtension=\"http://g5.1c.ru/v8/dt/metadata/mdclass/extension\"");
    }
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n");
    for (i, l) in lines.iter().enumerate() {
        if i == 0 {
            s.push_str(&l.replacen(
                &format!("<mdclass:{own}"),
                &format!("<mdclass:{own}{ns}"),
                1,
            ));
        } else {
            s.push_str(l);
        }
        s.push_str("\r\n");
    }
    Ok(s.into_bytes())
}

fn files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), Error> {
    let rd = std::fs::read_dir(dir).map_err(|source| Error::Io {
        path: dir.into(),
        source,
    })?;
    for e in rd {
        let e = e.map_err(|source| Error::Io {
            path: dir.into(),
            source,
        })?;
        let p = e.path();
        let ft = e.file_type().map_err(|source| Error::Io {
            path: p.clone(),
            source,
        })?;
        if ft.is_dir() {
            files(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

fn module_target(parts: &[String]) -> Option<String> {
    let n = parts.len();
    let file = parts.last()?;
    if !file.ends_with(".bsl")
        || n < 2
        || parts[n - 2] != "Ext"
        || !crate::MODULES.contains(&file.as_str())
    {
        return None;
    }
    if n == 2 {
        return Some(format!("src/Configuration/{file}"));
    }
    Some(format!("src/{}/{file}", parts[..n - 2].join("/")))
}

fn form_dir(parts: &[String], module: bool) -> Option<String> {
    let n = parts.len();
    let tail: &[&str] = if module {
        &["Ext", "Form", "Module.bsl"]
    } else {
        &["Ext", "Form.xml"]
    };
    if n < tail.len() + 2
        || !parts[n - tail.len()..]
            .iter()
            .zip(tail)
            .all(|(a, b)| a == b)
    {
        return None;
    }
    let dir = &parts[..n - tail.len()];
    let k = dir.len();
    let ok = (k == 2 && dir[0] == "CommonForms") || (k >= 4 && dir[k - 2] == "Forms");
    ok.then(|| dir.join("/"))
}

const RIGHTS_DUMP: &str = "<Rights xmlns=\"http://v8.1c.ru/8.2/roles\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"Rights\" version=\"2.21\">";
const RIGHTS_EDT: &str = "<Rights xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns=\"http://v8.1c.ru/8.2/roles\" xsi:type=\"Rights\">";

fn xml_beside(dir: &Path) -> PathBuf {
    let mut o = dir.as_os_str().to_os_string();
    o.push(".xml");
    PathBuf::from(o)
}

fn named(dir: &Path, file: &str) -> PathBuf {
    let p = dir.join(file);
    if p.exists() {
        return p;
    }
    let want: String = file.nfc().collect();
    let found: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().nfc().collect::<String>() == want)
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default();
    match found.as_slice() {
        [one] => one.clone(),
        _ => p,
    }
}

fn type_extension(r: &Rules, v: Node) -> Result<Lines, Fail> {
    let lines = type_lines(r, "typeExtension", v)?;
    if lines.len() == 1 {
        return Err(fail("an empty controlled type"));
    }
    let mut out = Vec::new();
    for l in lines {
        match l
            .strip_prefix("  <types>")
            .and_then(|t| t.strip_suffix("</types>"))
        {
            Some(t) => out.extend([
                "  <types>".to_string(),
                "    <state>Checked</state>".into(),
                format!("    <type>{t}</type>"),
                "  </types>".into(),
            ]),
            None => out.push(l),
        }
    }
    Ok(out)
}

fn module_text(bytes: &[u8]) -> Vec<u8> {
    let b = strip_bom(bytes);
    let mut m = Vec::with_capacity(b.len());
    for (i, c) in b.iter().enumerate() {
        if *c == b'\r' && b.get(i + 1) == Some(&b'\r') && b.get(i + 2) == Some(&b'\n') {
            continue;
        }
        m.push(*c);
    }
    m
}

fn strip_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)
}

fn crlf(t: &str) -> String {
    t.replace("\r\n", "\n").replace('\n', "\r\n")
}

fn utf8(b: &[u8]) -> Result<&str, Fail> {
    std::str::from_utf8(b).map_err(|_| fail("not UTF-8"))
}

fn part(cx: &Cx, parts: &[String], path: &Path) -> Option<Result<(String, Vec<u8>), Fail>> {
    let n = parts.len();
    let ext_at = parts.iter().position(|p| p == "Ext")?;
    let owner = parts[..ext_at].join("/");
    let src_owner = if ext_at == 0 {
        "src/Configuration".to_string()
    } else {
        format!("src/{owner}")
    };
    let rest: Vec<&str> = parts[ext_at + 1..].iter().map(String::as_str).collect();
    let read = || -> Result<Vec<u8>, Fail> {
        let meta = std::fs::symlink_metadata(path).map_err(|e| fail(e.to_string()))?;
        if !meta.is_file() || meta.len() > cx.options.max_file_bytes {
            return Err(fail("not a file or too large"));
        }
        cx.total.set(cx.total.get().saturating_add(meta.len()));
        if cx.total.get() > cx.options.max_total_bytes {
            return Err(fail("total byte limit"));
        }
        std::fs::read(path).map_err(|e| fail(e.to_string()))
    };
    let kind = parts.first().map(String::as_str).unwrap_or_default();
    if n <= ext_at + 1 {
        return None;
    }
    Some((|| -> Result<(String, Vec<u8>), Fail> {
        match rest.as_slice() {
            ["Rights.xml"] if kind == "Roles" && ext_at == 2 => {
                let b = read()?;
                let t = utf8(strip_bom(&b))?;
                crate::depth_within(t, crate::MAX_DEPTH).map_err(Fail)?;
                roxmltree::Document::parse(t).map_err(|e| fail(format!("rights: {e}")))?;
                let mut lines = t.splitn(3, "\r\n");
                let (decl, root, body) = (
                    lines.next().unwrap_or_default(),
                    lines.next().unwrap_or_default(),
                    lines.next().unwrap_or_default(),
                );
                if root != RIGHTS_DUMP {
                    return Err(fail("rights: root element of another shape"));
                }
                Ok((
                    format!("{src_owner}/Rights.rights"),
                    crlf(&format!("{decl}\n{RIGHTS_EDT}\n{body}\n")).into_bytes(),
                ))
            }
            ["Schedule.xml"] if kind == "ScheduledJobs" && ext_at == 2 => {
                let b = read()?;
                Ok((
                    format!("{src_owner}/Schedule.schedule"),
                    schedule(utf8(strip_bom(&b))?)?,
                ))
            }
            ["CommandInterface.xml"] if kind == "Subsystems" || ext_at == 0 => {
                let b = read()?;
                Ok((
                    format!("{src_owner}/CommandInterface.cmi"),
                    cmi(utf8(strip_bom(&b))?, false)?,
                ))
            }
            ["MainSectionCommandInterface.xml"] if ext_at == 0 => {
                let b = read()?;
                Ok((
                    format!("{src_owner}/MainSectionCommandInterface.cmi"),
                    cmi(utf8(strip_bom(&b))?, true)?,
                ))
            }
            ["Package.bin"] if kind == "XDTOPackages" && ext_at == 2 => {
                let b = read()?;
                Ok((format!("{src_owner}/Package.xdto"), strip_bom(&b).to_vec()))
            }
            ["Help", "_files", f @ ..] | ["Template", "_files", f @ ..]
                if !f.is_empty() && f.iter().all(|c| plain_name(c)) && ext_at >= 1 =>
            {
                let b = read()?;
                let base = if rest[0] == "Help" {
                    format!("{src_owner}/Help/_files")
                } else {
                    format!("{src_owner}/_files")
                };
                Ok((format!("{base}/{}", f.join("/")), b))
            }
            ["HomePageWorkArea.xml"] if ext_at == 0 => {
                let b = read()?;
                Ok((
                    "src/Configuration/HomePageWorkArea.hpwa".to_string(),
                    home_page(utf8(strip_bom(&b))?)?,
                ))
            }
            ["Help", f] if !f.contains('/') => {
                let b = read()?;
                let out = format!("{src_owner}/Help/{f}");
                if f.ends_with(".html") {
                    Ok((out, crlf(utf8(strip_bom(&b))?).into_bytes()))
                } else {
                    Ok((out, b))
                }
            }
            ["Picture", f]
                if kind == "CommonPictures" && ext_at == 2 && f.starts_with("Picture.") =>
            {
                Ok((format!("{src_owner}/{f}"), read()?))
            }
            ["MainSectionPicture" | "Splash", f] if ext_at == 0 && f.starts_with("Picture.") => {
                let ext = f.trim_start_matches("Picture.");
                Ok((format!("src/Configuration/{}.{ext}", rest[0]), read()?))
            }
            [f] if f.starts_with("Template.")
                && ext_at >= 2
                && (parts[ext_at - 2] == "Templates" || kind == "CommonTemplates") =>
            {
                let meta = path
                    .ancestors()
                    .nth(n - ext_at)
                    .map(xml_beside)
                    .ok_or_else(|| fail("a template without its description"))?;
                let text = cx
                    .read(&meta)?
                    .ok_or_else(|| fail("a template without its description"))?;
                let tt = text
                    .split("<TemplateType>")
                    .nth(1)
                    .and_then(|r| r.split('<').next())
                    .ok_or_else(|| fail("template type"))?
                    .to_string();
                let b = read()?;
                let (ext, bytes) = match tt.as_str() {
                    "SpreadsheetDocument"
                    | "DataCompositionSchema"
                    | "DataCompositionAppearanceTemplate" => {
                        let ext = match tt.as_str() {
                            "SpreadsheetDocument" => "mxlx",
                            "DataCompositionSchema" => "dcs",
                            _ => "dcsat",
                        };
                        let t = utf8(strip_bom(&b))?;
                        crate::depth_within(t, crate::MAX_DEPTH).map_err(Fail)?;
                        roxmltree::Document::parse(t)
                            .map_err(|e| fail(format!("template: {e}")))?;
                        (ext, any_ref(&crlf(t)).into_bytes())
                    }
                    "TextDocument" => ("txt", strip_bom(&b).to_vec()),
                    "BinaryData" => ("bin", b),
                    "AddIn" => ("addin", b),
                    "HTMLDocument" => {
                        let t = utf8(strip_bom(&b))?;
                        let doc = roxmltree::Document::parse(t)
                            .map_err(|e| fail(format!("html template: {e}")))?;
                        let mut out = String::from(
                            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<htmldoc:HtmlDocument xmlns:htmldoc=\"http://g5.1c.ru/v8/dt/html-document\">\r\n",
                        );
                        for pg in kids(doc.root_element()) {
                            if local(pg) != "Page" {
                                return Err(fail("html template shape"));
                            }
                            out.push_str(&format!(
                                "  <pages lang=\"{}\"/>\r\n",
                                eesc(pg.text().unwrap_or_default())
                            ));
                        }
                        out.push_str("</htmldoc:HtmlDocument>\r\n");
                        return Ok((format!("{src_owner}/Template.htmldoc"), out.into_bytes()));
                    }
                    other => return Err(fail(format!("template type {other}"))),
                };
                Ok((format!("{src_owner}/Template.{ext}"), bytes))
            }
            ["Template", f] if f.ends_with(".html") && ext_at >= 2 => {
                let b = read()?;
                Ok((
                    format!("{src_owner}/{f}"),
                    crlf(utf8(strip_bom(&b))?).into_bytes(),
                ))
            }
            _ => Err(fail("a part of a later stage of writing")),
        }
    })())
}

const ENT: &str = "http://v8.1c.ru/8.1/data/enterprise";

fn home_page(t: &str) -> Result<Vec<u8>, Fail> {
    crate::depth_within(t, crate::MAX_DEPTH).map_err(Fail)?;
    let doc = roxmltree::Document::parse(t).map_err(|e| fail(format!("home page: {e}")))?;
    let root = doc.root_element();
    if local(root) != "HomePageWorkArea" || root.tag_name().namespace() != Some(EP) {
        return Err(fail("home page root"));
    }
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<hpwa:HomePageWorkArea xmlns:hpwa=\"http://g5.1c.ru/v8/dt/hpwa\">\r\n",
    );
    let names: Vec<&str> = kids(root).map(local).collect();
    let template = match names.first() {
        Some(&"WorkingAreaTemplate") => {
            kids(root).next().and_then(|z| z.text()).unwrap_or_default()
        }
        _ => return Err(fail("home page template")),
    };
    if !template.starts_with("TwoColumns")
        || names.len() > 3
        || names[1..] != ["LeftColumn", "RightColumn"][..names.len() - 1]
    {
        return Err(fail("home page of an unobserved shape"));
    }
    out.push_str(&format!(
        "  <workingAreaTemplate>{}</workingAreaTemplate>\r\n",
        eesc(template)
    ));
    for col in kids(root).skip(1) {
        let items: Vec<Node> = kids(col).collect();
        if items.is_empty() || col.attributes().next().is_some() {
            return Err(fail("home page column of an unobserved shape"));
        }
        out.push_str("  <columns>\r\n");
        for it in items {
            let parts: Vec<&str> = kids(it).map(local).collect();
            if local(it) != "Item" || parts != ["Form", "Height", "Visibility"] {
                return Err(fail("home page item shape"));
            }
            let vis = child(it, EP, "Visibility").ok_or_else(|| fail("home page item shape"))?;
            let vparts: Vec<&str> = kids(vis).map(local).collect();
            if vparts != ["Common"] || text_of(vis, XR, "Common") != "true" {
                return Err(fail("home page visibility"));
            }
            out.push_str(&format!(
                "    <items>\r\n      <form>{}</form>\r\n      <height>{}</height>\r\n      <visibility>\r\n        <common>true</common>\r\n      </visibility>\r\n    </items>\r\n",
                eesc(text_of(it, EP, "Form")),
                eesc(text_of(it, EP, "Height"))
            ));
        }
        out.push_str("  </columns>\r\n");
    }
    out.push_str("</hpwa:HomePageWorkArea>\r\n");
    Ok(out.into_bytes())
}

fn cmi(t: &str, main_section: bool) -> Result<Vec<u8>, Fail> {
    crate::depth_within(t, crate::MAX_DEPTH).map_err(Fail)?;
    let doc = roxmltree::Document::parse(t).map_err(|e| fail(format!("command interface: {e}")))?;
    let root = doc.root_element();
    if local(root) != "CommandInterface" || root.tag_name().namespace() != Some(EP) {
        return Err(fail("command interface root"));
    }
    let mut out: Lines = Vec::new();
    let mut derived_groups: Vec<String> = Vec::new();
    for sec in kids(root) {
        match local(sec) {
            "CommandsVisibility" => {
                let mut body = Vec::new();
                for c in kids(sec) {
                    let vis = child(c, EP, "Visibility")
                        .ok_or_else(|| fail("command visibility shape"))?;
                    if kids(c).count() != 1 {
                        return Err(fail("command visibility shape"));
                    }
                    let mut v = Vec::new();
                    for x in kids(vis) {
                        match (x.tag_name().namespace(), local(x)) {
                            (Some(XR), "Common") => {
                                if x.text() == Some("true") {
                                    v.push("<common>true</common>".to_string());
                                }
                            }
                            (Some(XR), "Value") => {
                                let mut f = Vec::new();
                                if x.text() == Some("true") {
                                    f.push("  <value>true</value>".to_string());
                                }
                                f.push(format!(
                                    "  <role>{}</role>",
                                    eesc(x.attribute("name").unwrap_or_default())
                                ));
                                v.push("<for>".into());
                                v.extend(f);
                                v.push("</for>".into());
                            }
                            _ => return Err(fail("visibility element")),
                        }
                    }
                    let mut frag = vec![format!(
                        "<command>{}</command>",
                        eesc(c.attribute("name").unwrap_or_default())
                    )];
                    if v.is_empty() {
                        frag.push("<visible/>".into());
                    } else {
                        frag.extend(wrap("visible", v));
                    }
                    body.extend(wrap("visibilityFragments", frag));
                }
                out.extend(wrap("commandsVisibility", body));
            }
            s @ ("CommandsPlacement" | "CommandsOrder") => {
                let placement = s == "CommandsPlacement";
                let mut frags: Vec<(String, Lines)> = Vec::new();
                for c in kids(sec) {
                    let g = text_of(c, EP, "CommandGroup").to_string();
                    let mut cmd = vec![format!(
                        "<commands>{}</commands>",
                        eesc(c.attribute("name").unwrap_or_default())
                    )];
                    let allowed = if placement { 2 } else { 1 };
                    if kids(c).count() != allowed {
                        return Err(fail("command placement shape"));
                    }
                    if placement {
                        let p = text_of(c, EP, "Placement");
                        let default = if main_section { "Manual" } else { "Auto" };
                        if p != default {
                            cmd.push(format!("<placement>{}</placement>", eesc(p)));
                        }
                    } else if !derived_groups.contains(&g) {
                        derived_groups.push(g.clone());
                    }
                    match frags.last_mut() {
                        Some((lg, lines)) if *lg == g => lines.extend(cmd),
                        _ => frags.push((g, cmd)),
                    }
                }
                let mut body = Vec::new();
                for (g, lines) in frags {
                    let mut f = vec![format!("<group>{}</group>", eesc(&g))];
                    f.extend(lines);
                    body.extend(wrap(
                        if placement {
                            "placementFragments"
                        } else {
                            "orderFragments"
                        },
                        f,
                    ));
                }
                out.extend(wrap(
                    if placement {
                        "commandsPlacement"
                    } else {
                        "commandsOrder"
                    },
                    body,
                ));
            }
            "SubsystemsOrder" => {
                let body: Lines = kids(sec)
                    .map(|x| {
                        format!(
                            "<subsystems>{}</subsystems>",
                            eesc(x.text().unwrap_or_default())
                        )
                    })
                    .collect();
                out.extend(wrap("subsystemsOrder", body));
            }
            "GroupsOrder" => {
                let groups: Vec<&str> = kids(sec).map(|x| x.text().unwrap_or_default()).collect();
                if groups
                    != derived_groups
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                {
                    return Err(fail("groups order other than the order of commands"));
                }
            }
            other => return Err(fail(format!("command interface section {other}"))),
        }
    }
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<cmi:CommandInterface xmlns:cmi=\"http://g5.1c.ru/v8/dt/cmi\">\r\n",
    );
    for l in out {
        s.push_str("  ");
        s.push_str(&l);
        s.push_str("\r\n");
    }
    s.push_str("</cmi:CommandInterface>\r\n");
    Ok(s.into_bytes())
}

fn schedule_attrs(e: Node, daily: bool) -> Result<String, Fail> {
    const ORDER: [(&str, &str, Option<&str>); 8] = [
        ("BeginDate", "beginDate", None),
        ("EndDate", "endDate", None),
        ("DaysRepeatPeriod", "daysRepeatPeriod", Some("0")),
        ("BeginTime", "beginTime", None),
        ("EndTime", "endTime", None),
        ("CompletionTime", "completionTime", None),
        ("RepeatPeriodInDay", "repeatPeriodInDay", Some("0")),
        ("WeeksPeriod", "weeksPeriod", None),
    ];
    const FIXED: [(&str, &str); 4] = [
        ("CompletionInterval", "0"),
        ("RepeatPause", "0"),
        ("WeekDayInMonth", "0"),
        ("DayInMonth", "0"),
    ];
    for a in e.attributes() {
        let n = a.name();
        if a.namespace().is_some() {
            continue;
        }
        if let Some((_, d)) = FIXED.iter().find(|(x, _)| *x == n) {
            if a.value() != *d {
                return Err(fail(format!("schedule {n}")));
            }
        } else if !ORDER.iter().any(|(x, _, _)| *x == n) {
            return Err(fail(format!("schedule attribute {n}")));
        }
    }
    let mut out = String::new();
    for (x, n, omit) in ORDER {
        if daily && !matches!(x, "BeginTime" | "EndTime" | "CompletionTime") {
            if let Some(v) = e.attribute(x)
                && Some(v) != omit
                && !matches!(
                    (x, v),
                    ("BeginDate" | "EndDate", "0001-01-01") | ("WeeksPeriod", "1")
                )
            {
                return Err(fail(format!("daily schedule {x}")));
            }
            continue;
        }
        let v = e
            .attribute(x)
            .ok_or_else(|| fail(format!("schedule without {x}")))?;
        if Some(v) == omit {
            continue;
        }
        out.push_str(&format!(" {n}=\"{}\"", eesc(v)));
    }
    Ok(out)
}

fn schedule(t: &str) -> Result<Vec<u8>, Fail> {
    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    crate::depth_within(t, crate::MAX_DEPTH).map_err(Fail)?;
    let doc = roxmltree::Document::parse(t).map_err(|e| fail(format!("schedule: {e}")))?;
    let s = kids(doc.root_element())
        .next()
        .filter(|s| local(*s) == "Schedule" && kids(doc.root_element()).count() == 1)
        .ok_or_else(|| fail("schedule shape"))?;
    let names = |c: Node, list: &[&str]| -> Result<Vec<String>, Fail> {
        c.text()
            .unwrap_or_default()
            .split_whitespace()
            .map(|n| {
                n.parse::<usize>()
                    .ok()
                    .and_then(|i| list.get(i.wrapping_sub(1)))
                    .map(|x| x.to_string())
                    .ok_or_else(|| fail("schedule number"))
            })
            .collect()
    };
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\r\n<schedule:Schedule xmlns:schedule=\"http://g5.1c.ru/v8/dt/schedule\"{}>",
        schedule_attrs(s, false)?
    );
    let mut lines = Vec::new();
    for c in kids(s) {
        if c.tag_name().namespace() != Some(ENT) {
            return Err(fail("schedule element"));
        }
        match local(c) {
            "WeekDays" => lines.extend(
                names(c, &DAYS)?
                    .into_iter()
                    .map(|d| format!("  <weekDays>{d}</weekDays>")),
            ),
            "Months" => lines.extend(
                names(c, &MONTHS)?
                    .into_iter()
                    .map(|m| format!("  <months>{m}</months>")),
            ),
            "DetailedDailySchedules" => {
                for z in kids(c) {
                    if !matches!(local(z), "WeekDays" | "Months")
                        || kids(z).next().is_some()
                        || !z.text().unwrap_or_default().trim().is_empty()
                    {
                        return Err(fail("daily schedule with elements"));
                    }
                }
                lines.push(format!("  <dailySchedules{}/>", schedule_attrs(c, true)?));
            }
            other => return Err(fail(format!("schedule element {other}"))),
        }
    }
    if lines.is_empty() {
        out = out.trim_end_matches('>').to_string() + "/>\r\n";
        return Ok(out.into_bytes());
    }
    out.push_str("\r\n");
    for l in lines {
        out.push_str(&l);
        out.push_str("\r\n");
    }
    out.push_str("</schedule:Schedule>\r\n");
    Ok(out.into_bytes())
}

fn any_ref(t: &str) -> String {
    const CC: &str = "=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">";
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find(":AnyIBRef<") {
        let head = &rest[..i];
        let tag_at = head.rfind('<').unwrap_or(0);
        let tag = &head[tag_at..];
        let prefix = tag
            .strip_prefix("<v8:TypeSet xmlns:")
            .and_then(|x| x.split_once(CC));
        match prefix {
            Some((p, text)) if text == p => {
                out.push_str(head);
                out.push_str(":AnyRef<");
            }
            _ => {
                out.push_str(head);
                out.push_str(":AnyIBRef<");
            }
        }
        rest = &rest[i + ":AnyIBRef<".len()..];
    }
    out.push_str(rest);
    out
}

const PROJECT_FILE: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<projectDescription>\n\t<name>NAME</name>\n\t<comment></comment>\n\t<projects>\n\t</projects>\n\t<buildSpec>\n\t\t<buildCommand>\n\t\t\t<name>org.eclipse.xtext.ui.shared.xtextBuilder</name>\n\t\t\t<arguments>\n\t\t\t</arguments>\n\t\t</buildCommand>\n\t</buildSpec>\n\t<natures>\n\t\t<nature>com._1c.g5.v8.dt.core.V8ConfigurationNature</nature>\n\t\t<nature>org.eclipse.xtext.ui.shared.xtextNature</nature>\n\t</natures>\n</projectDescription>\n";

pub fn write_project(dump: &Path, name: &str, options: &Options) -> Result<Translation, Error> {
    let external = if dump.join("Configuration.xml").is_file() {
        None
    } else {
        let found = external_objects(dump, options);
        if found.is_empty() {
            return Err(Error::NotProject(dump.into()));
        }
        Some(found)
    };
    let virt_mapped = |p: &Path| -> (Vec<String>, bool) {
        let mut parts: Vec<String> = p
            .strip_prefix(dump)
            .unwrap_or(p)
            .components()
            .map(|c| c.as_os_str().to_string_lossy().nfc().collect())
            .collect();
        if let Some(m) = &external
            && let Some(first) = parts.first().cloned()
        {
            let (stem, xml) = match first.strip_suffix(".xml") {
                Some(s) => (s.to_string(), true),
                None => (first.clone(), false),
            };
            if let Some((d, obj)) = m.get(&stem) {
                parts[0] = if xml {
                    format!("{obj}.xml")
                } else {
                    obj.clone()
                };
                parts.insert(0, d.to_string());
                return (parts, true);
            }
            return (parts, false);
        }
        (parts, true)
    };
    let virt = |p: &Path| virt_mapped(p).0;
    let w = wrules()?;
    let r = crate::rules::rules()?;
    let extension = external.is_none() && is_extension_dump(dump);
    let cx = Cx {
        w,
        r,
        root: dump,
        used: Default::default(),
        options,
        total: std::cell::Cell::new(0),
        extension,
    };
    let mut t = Translation::default();
    let mut pmf = String::new();
    match (&options.base_project, extension) {
        (Some(b), true) => {
            let b: String = b.nfc().collect();
            let line = format!("Base-Project: {b}");
            if b.trim() != b || b.is_empty() || b.chars().any(char::is_control) || line.len() > 72 {
                t.refused.push((
                    "Configuration.xml".into(),
                    "the name of the base project: not a plain name of at most one manifest line"
                        .into(),
                ));
            } else {
                pmf.push_str(&format!("{line}\r\n"));
            }
        }
        (None, true) => t.refused.push((
            "Configuration.xml".into(),
            "an extension needs the name of the project of its base configuration".into(),
        )),
        (Some(_), false) => t.refused.push((
            "Configuration.xml".into(),
            "the name of a base project is given for a dump that is not an extension".into(),
        )),
        (None, false) => {}
    }
    pmf.push_str("Runtime-Version: 8.5.1\r\nManifest-Version: 1.0\r\n");
    t.files
        .insert("DT-INF/PROJECT.PMF".into(), pmf.into_bytes());
    t.files.insert(
        ".project".into(),
        PROJECT_FILE
            .replace("NAME", &eesc(name))
            .replace(
                "V8ConfigurationNature",
                if external.is_some() {
                    "V8ExternalObjectsNature"
                } else if extension {
                    "V8ExtensionNature"
                } else {
                    "V8ConfigurationNature"
                },
            )
            .replace('\n', "\r\n")
            .into_bytes(),
    );
    t.files.insert(
        ".settings/org.eclipse.core.resources.prefs".into(),
        b"eclipse.preferences.version=1\r\nencoding/<project>=UTF-8\r\n".to_vec(),
    );
    let mut all = Vec::new();
    files(dump, &mut all)?;
    all.sort_by_cached_key(|p| (!p.ends_with("Ext/Form.xml"), p.clone()));
    let mut done: BTreeSet<PathBuf> = BTreeSet::new();
    let mut refused_forms: BTreeSet<String> = BTreeSet::new();
    let copied: std::cell::RefCell<Vec<PathBuf>> = Default::default();
    let mut forms: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut later: Vec<(PathBuf, String)> = Vec::new();
    let mut outs: BTreeSet<String> = t.files.keys().map(|k| k.to_lowercase()).collect();
    let mut put = |t: &mut Translation, rel: &str, out: String, bytes: Vec<u8>| {
        if outs.insert(out.nfc().collect::<String>().to_lowercase()) {
            t.files.insert(out, bytes);
        } else {
            t.refused.push((
                rel.to_string(),
                format!("another file of the dump is written as {out}"),
            ));
        }
    };
    for p in &all {
        let (parts, placed) = virt_mapped(p);
        let rel = parts.join("/");
        let n = parts.len();
        if rel == "ConfigDumpInfo.xml" {
            done.insert(p.clone());
            continue;
        }
        if !placed {
            t.refused
                .push((rel, "not a part of an external object of the dump".into()));
            done.insert(p.clone());
            continue;
        }
        if let Some(dir) = form_dir(&parts, false) {
            let result = if p
                .ancestors()
                .nth(2)
                .map(xml_beside)
                .is_some_and(|d| d.is_file())
            {
                cx.read(p).and_then(|text| {
                    let text = text.ok_or_else(|| fail("a form file that is not there"))?;
                    let ext_form = p.with_extension("");
                    let read = |rel: &str| -> Result<Vec<u8>, Fail> {
                        let mut path = ext_form.clone();
                        for c in rel.split('/') {
                            path = named(&path, c);
                        }
                        let b = read_file(&cx, &path)?;
                        copied.borrow_mut().push(path);
                        Ok(b)
                    };
                    crate::wforms::form(cx.r, &text, &read)
                })
            } else {
                Err(fail("a form without its description"))
            };
            match result {
                Ok(files) => {
                    done.extend(copied.borrow_mut().drain(..));
                    for (f, bytes) in files {
                        let out = format!("src/{dir}/{f}");
                        forms
                            .entry(dir.clone())
                            .or_default()
                            .push((rel.clone(), out.clone()));
                        put(&mut t, &rel, out, bytes);
                    }
                }
                Err(Fail(what)) => {
                    copied.borrow_mut().clear();
                    t.refused.push((rel, what));
                    refused_forms.insert(dir);
                }
            }
            done.insert(p.clone());
            continue;
        }
        let form_module = form_dir(&parts, true);
        if let Some(dir) = &form_module {
            done.insert(p.clone());
            if refused_forms.contains(dir) || !forms.contains_key(dir) {
                t.refused
                    .push((rel, "the module of a form that is not written".into()));
                continue;
            }
            match read_file(&cx, p) {
                Ok(bytes) => {
                    let out = format!("src/{dir}/Module.bsl");
                    forms
                        .entry(dir.clone())
                        .or_default()
                        .push((rel.clone(), out.clone()));
                    put(&mut t, &rel, out, module_text(&bytes));
                }
                Err(Fail(what)) => t.refused.push((rel, what)),
            }
            continue;
        }
        if let Some(out) = module_target(&parts) {
            let owner = if n == 2 {
                Some(dump.join("Configuration.xml"))
            } else {
                p.ancestors().nth(n - 2).map(|d| {
                    let mut o = d.as_os_str().to_os_string();
                    o.push(".xml");
                    PathBuf::from(o)
                })
            };
            if !owner.is_some_and(|o| o.is_file()) {
                t.refused.push((rel, "a module without its object".into()));
                done.insert(p.clone());
                continue;
            }
            match read_file(&cx, p) {
                Ok(bytes) => put(&mut t, &rel, out, module_text(&bytes)),
                Err(Fail(what)) => t.refused.push((rel, what)),
            }
            done.insert(p.clone());
            continue;
        }
        if parts.iter().any(|x| x == "Ext") || !rel.ends_with(".xml") {
            match part(&cx, &parts, p) {
                Some(Ok((out, bytes))) => {
                    put(&mut t, &rel, out, bytes);
                    done.insert(p.clone());
                }
                Some(Err(Fail(what))) if what == "a part of a later stage of writing" => {
                    later.push((p.clone(), rel))
                }
                Some(Err(Fail(what))) => {
                    t.refused.push((rel, what));
                    done.insert(p.clone());
                }
                None => later.push((p.clone(), rel)),
            }
            continue;
        }
        if n == 2 && parts[0] == "Languages" {
            continue;
        }
        let parent_object = p.parent().and_then(Path::parent).map(|d| {
            let mut o = d.as_os_str().to_os_string();
            o.push(".xml");
            PathBuf::from(o)
        });
        if n >= 3
            && matches!(
                parts[n - 2].as_str(),
                "Forms" | "Templates" | "Recalculations"
            )
            && parent_object.is_some_and(|o| o.is_file())
        {
            continue;
        }
        let text = match cx.read(p) {
            Ok(Some(t)) => t,
            Ok(None) => continue,
            Err(Fail(what)) => {
                t.refused.push((rel, what));
                continue;
            }
        };
        let doc = match roxmltree::Document::parse(&text) {
            Ok(d) => d,
            Err(e) => {
                t.refused.push((rel, e.to_string()));
                continue;
            }
        };
        let root = doc.root_element();
        let mut objs = kids(root);
        let (Some(x), None) = (objs.next(), objs.next()) else {
            t.refused
                .push((rel, "an object file of another shape".into()));
            continue;
        };
        let own = local(x).to_string();
        let stem = parts[n - 1]
            .strip_suffix(".xml")
            .unwrap_or_default()
            .to_string();
        let name: String = child(x, MD, "Properties")
            .map(|p| text_of(p, MD, "Name"))
            .unwrap_or_default()
            .nfc()
            .collect();
        let placed = if rel == "Configuration.xml" {
            own == "Configuration"
        } else {
            n >= 2
                && parts[n - 2] == dir_of(&own)
                && name == stem
                && plain_name(&stem)
                && !own.contains('.')
                && (n == 2
                    || (own == "Subsystem" && parts.iter().step_by(2).all(|d| d == "Subsystems")))
        };
        if local(root) != "MetaDataObject" || root.tag_name().namespace() != Some(MD) || !placed {
            t.refused
                .push((rel, format!("{own} {name}: not the object of this file")));
            continue;
        }
        if let Err(Fail(what)) = check_object(x, &own) {
            t.refused.push((rel, what));
            continue;
        }
        let out = if rel == "Configuration.xml" {
            "src/Configuration/Configuration.mdo".to_string()
        } else {
            format!("src/{}/{stem}/{stem}.mdo", parts[..n - 1].join("/"))
        };
        match write_object(&cx, &own, x, p) {
            Ok(b) => {
                put(&mut t, &rel, out, b);
                done.insert(p.clone());
            }
            Err(Fail(what)) => t.refused.push((rel, what)),
        }
    }
    let used = cx.used.borrow();
    for p in &all {
        if done.contains(p) || used.contains(p) {
            continue;
        }
        let rel: String = virt(p).join("/");
        if t.refused.iter().any(|(r, _)| *r == rel) {
            continue;
        }
        let owner_refused = rel
            .split_once("/Ext/")
            .is_some_and(|(o, _)| t.refused.iter().any(|(r, _)| *r == format!("{o}.xml")));
        let nested = later.iter().any(|(q, _)| q == p) && !owner_refused;
        t.refused.push((
            rel,
            if nested {
                "a part of a later stage of writing".into()
            } else {
                "a part of an object that was not written".into()
            },
        ));
    }
    let refused: BTreeSet<String> = t.refused.iter().map(|(r, _)| r.clone()).collect();
    for (dir, files) in forms {
        let owner = dir
            .rsplitn(3, '/')
            .nth(2)
            .filter(|_| !dir.starts_with("CommonForms/"));
        let lost = [Some(dir.as_str()), owner]
            .into_iter()
            .flatten()
            .any(|d| refused.contains(&format!("{d}.xml")));
        if lost {
            for (rel, out) in files {
                t.files.remove(&out);
                if !t.refused.iter().any(|(r, _)| *r == rel) {
                    t.refused
                        .push((rel, "a form whose description is not written".into()));
                }
            }
        }
    }
    if let Some(m) = &external {
        for (r, _) in &mut t.refused {
            for (stem, (d, obj)) in m {
                let real = if let Some(rest) = r.strip_prefix(&format!("{d}/{obj}.xml")) {
                    Some(format!("{stem}.xml{rest}"))
                } else {
                    r.strip_prefix(&format!("{d}/{obj}/"))
                        .map(|rest| format!("{stem}/{rest}"))
                };
                if let Some(real) = real {
                    *r = real;
                    break;
                }
            }
        }
    }
    t.refused.sort();
    Ok(t)
}

fn read_limited(path: &Path, options: &Options) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > options.max_file_bytes {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim_start_matches('\u{feff}').to_string();
    crate::depth_within(&text, crate::MAX_DEPTH).ok()?;
    Some(text)
}

pub fn is_extension_dump(dump: &Path) -> bool {
    read_limited(&dump.join("Configuration.xml"), &Options::default()).is_some_and(|t| {
        roxmltree::Document::parse(&t).is_ok_and(|d| {
            let root = d.root_element();
            local(root) == "MetaDataObject"
                && kids(root)
                    .next()
                    .filter(|o| local(*o) == "Configuration")
                    .and_then(|o| child(o, MD, "Properties"))
                    .and_then(|p| child(p, MD, "ObjectBelonging"))
                    .is_some_and(|o| o.text() == Some("Adopted"))
        })
    })
}

pub fn is_external_dump(dump: &Path) -> bool {
    !dump.join("Configuration.xml").is_file()
        && !external_objects(dump, &Options::default()).is_empty()
}

fn external_objects(dump: &Path, options: &Options) -> BTreeMap<String, (&'static str, String)> {
    let mut out = BTreeMap::new();
    let Ok(rd) = std::fs::read_dir(dump) else {
        return out;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().nfc().collect::<String>();
        let Some(stem) = name.strip_suffix(".xml") else {
            continue;
        };
        let Some(text) = read_limited(&e.path(), options) else {
            continue;
        };
        let Ok(doc) = roxmltree::Document::parse(&text) else {
            continue;
        };
        let root = doc.root_element();
        let Some(obj) = kids(root).next() else {
            continue;
        };
        let dir = match local(obj) {
            "ExternalDataProcessor" => "ExternalDataProcessors",
            "ExternalReport" => "ExternalReports",
            _ => continue,
        };
        let name = child(obj, MD, "Properties")
            .map(|p| text_of(p, MD, "Name"))
            .unwrap_or_default()
            .nfc()
            .collect::<String>();
        if local(root) == "MetaDataObject" && plain_name(&name) {
            out.insert(stem.to_string(), (dir, name));
        }
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for (d, n) in out.values() {
        *seen.entry(format!("{d}/{}", n.to_lowercase())).or_default() += 1;
    }
    out.retain(|_, (d, n)| seen[&format!("{d}/{}", n.to_lowercase())] == 1);
    out
}
