use std::any::Any;
use std::cell::RefCell;

use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, Value,
};
use roxmltree::Node;

use crate::names::same;

const TYPE: &str = "ОтображениеСостояния";
const UI: &str = "http://v8.1c.ru/8.1/data/ui";

const PROPS: [(&str, &str); 6] = [
    ("ВариантОтображения", "DisplayVariant"),
    ("Видимость", "Visible"),
    ("ДополнительныйРежимОтображения", "AdditionalShowMode"),
    ("ИмяКоманды", "CommandName"),
    ("Картинка", "Picture"),
    ("Текст", "Text"),
];
const VARIANT: u32 = 0;
const VISIBLE: u32 = 1;
const MODE: u32 = 2;
const COMMAND: u32 = 3;
const PICTURE: u32 = 4;
const TEXT: u32 = 5;

const KEPT: [&str; 7] = [
    "background",
    "text",
    "position",
    "picturePosition",
    "border",
    "buttonTitle",
    "buttonBackgroundColor",
];
const KEPT_LAST: &str = "buttonTextColor";

#[derive(Clone)]
enum Picture {
    None,
    Named { name: String, transparent: bool },
    Value(Value),
}

#[derive(Clone)]
struct State {
    text: String,
    picture: Picture,
    visible: bool,
    irrelevance: bool,
    initial: bool,
    button: String,
    kept: Vec<(String, String)>,
    command_id: Option<String>,
}

impl State {
    fn empty() -> Self {
        State {
            text: String::new(),
            picture: Picture::None,
            visible: false,
            irrelevance: false,
            initial: false,
            button: String::new(),
            kept: Vec::new(),
            command_id: None,
        }
    }
}

pub(crate) struct StateObject {
    state: RefCell<State>,
    touched: std::cell::Cell<bool>,
}

impl StateObject {
    pub(crate) fn from_client(shs: Option<Node>) -> Result<StateObject, String> {
        let mut s = State::empty();
        if let Some(n) = shs {
            for a in n.attributes() {
                match a.name() {
                    "txt" => s.text = a.value().to_string(),
                    "vis" => s.visible = flag(a.value(), "true", "false", "vis")?,
                    "adsm" => s.irrelevance = flag(a.value(), "Irrelevance", "DontUse", "adsm")?,
                    "pv" => s.initial = flag(a.value(), "InitialState", "CurrentState", "pv")?,
                    "button" => s.button = a.value().to_string(),
                    k if KEPT.contains(&k) || k == KEPT_LAST => {
                        s.kept.push((k.to_string(), a.value().to_string()))
                    }
                    other => return Err(format!("the attribute {other} of shs")),
                }
            }
            for c in n.children().filter(|c| c.is_element()) {
                match c.tag_name().name() {
                    "pic" => s.picture = client_picture(c)?,
                    "commandID" => s.command_id = Some(c.text().unwrap_or("").to_string()),
                    other => return Err(format!("the element {other} of shs")),
                }
            }
        }
        Ok(StateObject {
            state: RefCell::new(s),
            touched: std::cell::Cell::new(false),
        })
    }

    pub(crate) fn touched(&self) -> bool {
        self.touched.get()
    }

    pub(crate) fn write(&self, ex: &mut Execution) -> Result<String, String> {
        let s = self.state.borrow().clone();
        let pic = match &s.picture {
            Picture::None => None,
            Picture::Named { name, transparent } => Some((name.clone(), *transparent)),
            Picture::Value(v) => match crate::proto::picture_kind(ex, v) {
                crate::proto::PictureKind::Empty => None,
                crate::proto::PictureKind::Library { name, .. } => Some((name, false)),
                crate::proto::PictureKind::Other => {
                    return Err("a picture not of the library in ОтображениеСостояния".into());
                }
            },
        };
        let empty = s.text.is_empty()
            && pic.is_none()
            && !s.visible
            && !s.irrelevance
            && s.button.is_empty()
            && s.kept.is_empty()
            && s.command_id.is_none();
        if empty {
            return Ok(String::new());
        }
        let mut out = String::from("<shs");
        let attr = |out: &mut String, k: &str, v: &str| {
            out.push_str(&format!(" {k}=\""));
            escape(v, out);
            out.push('"');
        };
        if !s.text.is_empty() {
            attr(&mut out, "txt", &s.text);
        }
        if s.visible {
            attr(&mut out, "vis", "true");
        }
        if s.irrelevance {
            attr(&mut out, "adsm", "Irrelevance");
        }
        let kept = |k: &str| s.kept.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        for k in &KEPT[..5] {
            if let Some(v) = kept(k) {
                attr(&mut out, k, &v);
            }
        }
        if !s.button.is_empty() {
            attr(&mut out, "button", &s.button);
        }
        for k in KEPT[5..].iter().chain([KEPT_LAST].iter()) {
            if let Some(v) = kept(k) {
                attr(&mut out, k, &v);
            }
        }
        if s.initial {
            attr(&mut out, "pv", "InitialState");
        }
        if pic.is_none() && s.command_id.is_none() {
            out.push_str("/>");
            return Ok(out);
        }
        out.push('>');
        if let Some((name, transparent)) = pic {
            out.push_str(&format!("<pic xmlns:d5p1=\"{UI}\""));
            if !transparent {
                out.push_str(" t=\"false\"");
            }
            out.push_str(" ref=\"d5p1:");
            escape(&name, &mut out);
            out.push_str("\"/>");
        }
        if let Some(c) = &s.command_id {
            out.push_str("<commandID>");
            escape(c, &mut out);
            out.push_str("</commandID>");
        }
        out.push_str("</shs>");
        Ok(out)
    }
}

fn client_picture(n: Node) -> Result<Picture, String> {
    if let Some(a) = n.attributes().find(|a| !matches!(a.name(), "ref" | "t")) {
        return Err(format!("the attribute {} of a picture of shs", a.name()));
    }
    if n.children()
        .any(|c| c.is_element() || c.text().is_some_and(|x| !x.trim().is_empty()))
    {
        return Err("the content of a picture of shs".into());
    }
    let transparent = match n.attribute("t") {
        None | Some("true") => true,
        Some("false") => false,
        Some(v) => return Err(format!("t=\"{v}\" of a picture of shs")),
    };
    let Some(r) = n.attribute("ref") else {
        return Err("a picture of shs not of the library".into());
    };
    let name = r
        .strip_prefix(&format!("{{{UI}}}"))
        .or_else(|| {
            r.split_once(':')
                .filter(|(p, _)| n.lookup_namespace_uri(Some(p)) == Some(UI))
                .map(|(_, l)| l)
        })
        .ok_or_else(|| format!("the picture {r} of shs"))?;
    Ok(Picture::Named {
        name: name.to_string(),
        transparent,
    })
}

fn flag(v: &str, on: &str, off: &str, name: &str) -> Result<bool, String> {
    match v {
        _ if v == on => Ok(true),
        _ if v == off => Ok(false),
        _ => Err(format!("{name}=\"{v}\" of shs")),
    }
}

fn escape(v: &str, out: &mut String) {
    for c in v.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            '\n' => out.push_str("&#xA;"),
            '\t' => out.push_str("&#x9;"),
            c => out.push(c),
        }
    }
}

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

fn enum_value(ex: &mut Execution, ty: &str, name: &str) -> CallResult<Value> {
    crate::open::system_enum_value(ex, ty, name).map_err(Into::into)
}

impl HostObject for StateObject {
    fn type_id(&self) -> TypeId {
        crate::names::type_id(TYPE)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        PROPS
            .iter()
            .position(|(ru, en)| same(ru, name) || same(en, name))
            .map(|i| MemberId(i as u32))
    }
    fn writes_read_only(&self, m: MemberId) -> bool {
        (m.0 as usize) < PROPS.len()
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        ((m.0 as usize) < PROPS.len()).then_some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let s = self.state.borrow().clone();
        Ok(match m.0 {
            TEXT => Value::from(s.text.as_str()),
            PICTURE => match &s.picture {
                Picture::None => ex.construct_by_name("Картинка", &mut [])?,
                Picture::Value(v) => v.clone(),
                Picture::Named { name, .. } => {
                    let library = ex.global_property("БиблиотекаКартинок")?;
                    ex.get_member(&library, name)
                        .map_err(|_| refuse(&format!("Картинка ({name})")))?
                }
            },
            VISIBLE => Value::Bool(s.visible),
            MODE => enum_value(
                ex,
                "ДополнительныйРежимОтображения",
                if s.irrelevance {
                    "Irrelevance"
                } else {
                    "DontUse"
                },
            )?,
            VARIANT => enum_value(
                ex,
                "ВариантОтображенияСостояния",
                if s.initial {
                    "InitialState"
                } else {
                    "CurrentState"
                },
            )?,
            COMMAND => Value::from(s.button.as_str()),
            _ => return Err(refuse("свойство").into()),
        })
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.touched.set(true);
        let mismatch = |p: &str| -> bsl_vm::CallError {
            refuse(&format!("{p}: значение другого типа (не наблюдалось)")).into()
        };
        match m.0 {
            TEXT => match &v {
                Value::String(t) => self.state.borrow_mut().text = t.to_string_lossy(),
                _ => return Err(mismatch("Текст")),
            },
            PICTURE => {
                let p = match &v {
                    Value::Undefined => Picture::None,
                    _ if crate::proto::query::is_of(&v, "Картинка") => {
                        Picture::Value(v.clone())
                    }
                    _ => return Err(mismatch("Картинка")),
                };
                self.state.borrow_mut().picture = p;
            }
            VISIBLE => match v {
                Value::Bool(b) => self.state.borrow_mut().visible = b,
                _ => return Err(mismatch("Видимость")),
            },
            MODE => {
                let on = enum_value(ex, "ДополнительныйРежимОтображения", "Irrelevance")?;
                let off = enum_value(ex, "ДополнительныйРежимОтображения", "DontUse")?;
                let b = if bsl_vm::ops::equal(&v, &on) {
                    true
                } else if bsl_vm::ops::equal(&v, &off) {
                    false
                } else {
                    return Err(mismatch("ДополнительныйРежимОтображения"));
                };
                self.state.borrow_mut().irrelevance = b;
            }
            VARIANT => {
                let on = enum_value(ex, "ВариантОтображенияСостояния", "InitialState")?;
                let off = enum_value(ex, "ВариантОтображенияСостояния", "CurrentState")?;
                let b = if bsl_vm::ops::equal(&v, &on) {
                    true
                } else if bsl_vm::ops::equal(&v, &off) {
                    false
                } else {
                    return Err(mismatch("ВариантОтображения"));
                };
                self.state.borrow_mut().initial = b;
            }
            COMMAND => match &v {
                Value::String(t) => self.state.borrow_mut().button = t.to_string_lossy(),
                _ => return Err(mismatch("ИмяКоманды")),
            },
            _ => return Err(refuse("свойство").into()),
        }
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refuse("метод").into())
    }
}

pub(crate) fn with_state(dd: &str, id: i32, shs: &str) -> String {
    let open = format!("<f id=\"{id}\"");
    let Some(at) = find_tag(dd, &open) else {
        if shs.is_empty() {
            return dd.to_string();
        }
        let elem = format!("<f id=\"{id}\">{shs}</f>");
        let mut t = dd.to_string();
        let place = field_place(dd, id);
        t.insert_str(place, &elem);
        return t;
    };
    let gt = tag_end(dd, at).unwrap_or(dd.len() - 1);
    let (inner_start, end, self_closing) = if dd[..gt].ends_with('/') {
        (gt + 1, gt + 1, true)
    } else {
        let close = dd[gt..].find("</f>").map_or(dd.len(), |k| gt + k);
        (gt + 1, close, false)
    };
    let mut inner = if self_closing {
        String::new()
    } else {
        dd[inner_start..end].to_string()
    };
    let mut pos = None;
    if let Some(s) = find_tag(&inner, "<shs") {
        let sgt = tag_end(&inner, s).unwrap_or(inner.len() - 1);
        let send = if inner[..sgt].ends_with('/') {
            sgt + 1
        } else {
            inner[sgt..]
                .find("</shs>")
                .map_or(inner.len(), |k| sgt + k + "</shs>".len())
        };
        inner.replace_range(s..send, "");
        pos = Some(s);
    }
    inner.insert_str(pos.unwrap_or(inner.len()), shs);
    let head = if self_closing {
        dd[at..gt].trim_end_matches('/').to_string()
    } else {
        dd[at..gt].to_string()
    };
    let replacement = if inner.is_empty() && head == open {
        String::new()
    } else {
        format!("{head}>{inner}</f>")
    };
    let tail = if self_closing {
        end
    } else {
        end + "</f>".len()
    };
    format!("{}{replacement}{}", &dd[..at], &dd[tail.min(dd.len())..])
}

fn tag_end(text: &str, at: usize) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (k, c) in text[at..].char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(at + k),
            _ => {}
        }
    }
    None
}

fn find_tag(text: &str, tag: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(k) = text[from..].find(tag) {
        let at = from + k;
        match text[at + tag.len()..].chars().next() {
            Some(' ' | '>' | '/') => return Some(at),
            _ => from = at + tag.len(),
        }
    }
    None
}

fn field_place(dd: &str, id: i32) -> usize {
    let mut last_end = None;
    let mut from = 0;
    while let Some(k) = dd[from..].find("<f id=\"") {
        let at = from + k;
        let num: String = dd[at + 7..].chars().take_while(|c| *c != '"').collect();
        if num.parse::<i32>().is_ok_and(|n| n > id) {
            return at;
        }
        let gt = tag_end(dd, at).unwrap_or(dd.len() - 1);
        let end = if dd[..gt].ends_with('/') {
            gt + 1
        } else {
            dd[gt..].find("</f>").map_or(dd.len(), |e| gt + e + 4)
        };
        last_end = Some(end);
        from = end;
    }
    if let Some(e) = last_end {
        return e;
    }
    if let Some(m) = find_tag(dd, "<m") {
        let gt = tag_end(dd, m).unwrap_or(dd.len() - 1);
        return if dd[..gt].ends_with('/') {
            gt + 1
        } else {
            dd[gt..].find("</m>").map_or(dd.len(), |e| gt + e + 4)
        };
    }
    dd.find('>').map_or(0, |g| g + 1)
}
