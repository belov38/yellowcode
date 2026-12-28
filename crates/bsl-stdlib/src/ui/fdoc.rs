use crate::bind::{arg_value, type_mismatch, value_mismatch};
use crate::collections::not_implemented;
use crate::typedesc::idx;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    RetainedMemory, TypeId, TypeIdx, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const TYPE: &str = "ФорматированныйДокумент";

pub(super) fn type_idx() -> TypeIdx {
    idx("FormattedDocument")
}

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

pub(crate) struct Document {
    text: RefCell<String>,
    paras: RefCell<Option<Vec<Paragraph>>>,
    plain: std::cell::Cell<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
}

pub type Paragraph = Vec<Run>;

pub const BREAK: &str = "\n";

impl Run {
    fn plain(text: &str) -> Run {
        Run {
            text: text.to_string(),
            bold: false,
        }
    }

    pub fn is_break(&self) -> bool {
        self.text == BREAK
    }
}

pub fn paragraphs_bytes(paras: &[Paragraph]) -> u64 {
    paras
        .iter()
        .flatten()
        .map(|r| r.text.len() as u64 + 16)
        .sum::<u64>()
        + paras.len() as u64 * 24
}

pub fn text_of_paragraphs(paras: &[Paragraph]) -> String {
    let mut out = String::new();
    for (i, p) in paras.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for r in p {
            out.push_str(&r.text);
        }
    }
    out
}

pub fn html_of_paragraphs(paras: &[Paragraph]) -> String {
    let mut out = String::from(
        "<!DOCTYPE html>\n<html dir=\"ltr\">\n<head>\n\
<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\" />\n\
<meta http-equiv=\"X-UA-Compatible\" content=\"IE=Edge\" />\n\
<meta name=\"format-detection\" content=\"telephone=no\" />\n\
<style type=\"text/css\">\nbody{margin:0;padding:8px;}\n\
p{line-height:1.15;margin:0;white-space:pre-wrap;}\nol,ul{margin-top:0;margin-bottom:0;}\n\
img{border:none;}\nli>p{display:inline;}\n</style>\n</head>\n<body>\n",
    );
    for p in paras {
        out.push_str("<p>");
        if p.is_empty() {
            out.push_str("<br>");
        }
        for r in p {
            if r.is_break() {
                out.push_str("<br>");
                continue;
            }
            if r.bold {
                out.push_str("<span style=\"font-weight: bold;\">");
            }
            for c in r.text.chars() {
                match c {
                    '&' => out.push_str("&amp;"),
                    '<' => out.push_str("&lt;"),
                    '>' => out.push_str("&gt;"),
                    '"' => out.push_str("&quot;"),
                    c => out.push(c),
                }
            }
            if r.bold {
                out.push_str("</span>");
            }
        }
        out.push_str("</p>\n");
    }
    out.push_str("</body>\n</html>");
    out
}

pub fn paragraphs_of_html(html: &str) -> Result<Vec<Paragraph>, String> {
    if is_text_without_tags(html) {
        return Ok(vec![vec![Run {
            text: plain_text(html)?,
            bold: false,
        }]]);
    }
    Parser { s: html, at: 0 }.document()
}

pub fn is_text_without_tags(html: &str) -> bool {
    !html.contains('<') && !html.chars().all(|c| c.is_ascii_whitespace())
}

fn plain_text(t: &str) -> Result<String, String> {
    if let Some(c) = t.chars().find(|c| matches!(c, '\r' | '\t' | '&' | '>')) {
        return Err(format!("HTML: текст без тегов с {c:?}"));
    }
    if t.starts_with(|c: char| c.is_whitespace()) || t.ends_with(|c: char| c.is_whitespace()) {
        return Err(
            "HTML: текст без тегов с пробелом или переводом строки в начале или в конце".into(),
        );
    }
    Ok(t.replace('\n', " "))
}

struct Parser<'a> {
    s: &'a str,
    at: usize,
}

enum Token<'a> {
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(&'a str),
    End,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    fn token(&mut self) -> Result<Token<'a>, String> {
        let rest = self.rest();
        if rest.is_empty() {
            return Ok(Token::End);
        }
        if let Some(tag) = rest.strip_prefix('<') {
            let end = tag
                .find('>')
                .ok_or_else(|| "HTML: тег без конца".to_string())?;
            let inner = &tag[..end];
            self.at += end + 2;
            if let Some(name) = inner.strip_prefix('/') {
                return Ok(Token::Close(name));
            }
            if inner.starts_with('!') || inner.starts_with('?') {
                return Err(format!("HTML: <{inner}>"));
            }
            let (name, attrs) = inner.split_once(' ').unwrap_or((inner, ""));
            if !name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            {
                return Err(format!("HTML: тег <{name}>"));
            }
            return Ok(Token::Open(name, attrs));
        }
        let end = rest.find('<').unwrap_or(rest.len());
        self.at += end;
        Ok(Token::Text(&rest[..end]))
    }

    fn document(&mut self) -> Result<Vec<Paragraph>, String> {
        let head = self.rest().trim_start();
        if head
            .get(..9)
            .is_some_and(|h| h.eq_ignore_ascii_case("<!doctype"))
        {
            let skip = self.s.len() - head.len();
            let end = head.find('>').ok_or("HTML: <!DOCTYPE без конца")?;
            self.at = skip + end + 1;
        }
        let mut paras = Vec::new();
        let mut open: Vec<&str> = Vec::new();
        let mut body = false;
        loop {
            match self.token()? {
                Token::End => break,
                Token::Text(t) if t.chars().all(|c| c.is_ascii_whitespace()) => {}
                Token::Text(t) => return Err(format!("HTML: текст вне абзаца «{t}»")),
                Token::Open("html", "" | "dir=\"ltr\"") if open.is_empty() => open.push("html"),
                Token::Open("body", "") if open.len() <= 1 => {
                    body = true;
                    open.push("body");
                }
                Token::Open("head", "") if open == ["html"] => self.skip_head()?,
                Token::Open("p", "") => paras.push(self.paragraph()?),
                Token::Close(name) if open.last() == Some(&name) => {
                    open.pop();
                }
                Token::Open(name, attrs) => {
                    return Err(format!(
                        "HTML: <{name}{}{attrs}>",
                        if attrs.is_empty() { "" } else { " " }
                    ));
                }
                Token::Close(name) => return Err(format!("HTML: </{name}>")),
            }
        }
        if !open.is_empty() {
            return Err(format!("HTML: не закрыт <{}>", open.join("><")));
        }
        if paras.is_empty() && !body {
            return Err("HTML: нет абзацев".into());
        }
        Ok(paras)
    }

    fn skip_head(&mut self) -> Result<(), String> {
        let mut inside: Option<&str> = None;
        loop {
            match self.token()? {
                Token::End => return Err("HTML: <head> без конца".into()),
                Token::Close("head") if inside.is_none() => return Ok(()),
                Token::Open(name @ ("title" | "style"), _) if inside.is_none() => {
                    inside = Some(name)
                }
                Token::Open("meta", _) if inside.is_none() => {}
                Token::Close("meta") if inside.is_none() => {}
                Token::Close(name) if inside == Some(name) => inside = None,
                Token::Text(t) if inside == Some("style") && t.contains("font") => {
                    return Err("HTML: стиль шрифта в <style>".into());
                }
                Token::Text(t)
                    if inside.is_some() || t.chars().all(|c| c.is_ascii_whitespace()) => {}
                Token::Open(name, _) => return Err(format!("HTML: <{name}> в <head>")),
                Token::Close(name) => return Err(format!("HTML: </{name}> в <head>")),
                Token::Text(t) => return Err(format!("HTML: текст «{t}» в <head>")),
            }
        }
    }

    fn paragraph(&mut self) -> Result<Paragraph, String> {
        let mut runs: Paragraph = Vec::new();
        loop {
            match self.token()? {
                Token::Text(t) => runs.push(Run {
                    text: text(t)?,
                    bold: false,
                }),
                Token::Open("br", "") => runs.push(Run::plain(BREAK)),
                Token::Open("span", style) if is_bold(style) => {
                    let t = match self.token()? {
                        Token::Text(t) => text(t)?,
                        _ => return Err("HTML: <span> не с текстом".into()),
                    };
                    match self.token()? {
                        Token::Close("span") => runs.push(Run {
                            text: t,
                            bold: true,
                        }),
                        _ => return Err("HTML: <span> не с текстом".into()),
                    }
                }
                Token::Close("p") => {
                    if let [before @ .., last] = runs.as_slice()
                        && last.is_break()
                        && before.last().is_none_or(Run::is_break)
                    {
                        runs.pop();
                    }
                    return Ok(runs);
                }
                Token::Open(name, attrs) => {
                    return Err(format!(
                        "HTML: <{name}{}{attrs}> в абзаце",
                        if attrs.is_empty() { "" } else { " " }
                    ));
                }
                Token::Close(name) => return Err(format!("HTML: </{name}> в абзаце")),
                Token::End => return Err("HTML: <p> без конца".into()),
            }
        }
    }
}

fn is_bold(attrs: &str) -> bool {
    let Some(v) = attrs
        .trim()
        .strip_prefix("style=\"")
        .and_then(|v| v.strip_suffix('"'))
    else {
        return false;
    };
    let v = v.trim();
    let v = v.strip_suffix(';').unwrap_or(v);
    v.split_once(':')
        .is_some_and(|(k, w)| k.trim() == "font-weight" && w.trim() == "bold")
}

fn text(t: &str) -> Result<String, String> {
    if t.is_empty() {
        return Err("HTML: пустой текст".into());
    }
    if t.contains(['\n', '\r']) {
        return Err("HTML: перевод строки в тексте абзаца".into());
    }
    let t = t.replace('\t', " ");
    let t = t.as_str();
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(';').ok_or_else(|| format!("HTML: «{tail}»"))?;
        out.push(match &tail[..=end] {
            "&amp;" => '&',
            "&lt;" => '<',
            "&gt;" => '>',
            "&nbsp;" => '\u{a0}',
            "&quot;" => '"',
            "&#39;" => '\'',
            e => return Err(format!("HTML: сущность {e}")),
        });
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

pub fn set_html_args(
    ex: &mut Execution,
    args: &[Arg],
) -> CallResult<(Option<Vec<Paragraph>>, bool)> {
    if args.len() > 2 {
        return Err(refuse("УстановитьHTML: больше двух параметров").into());
    }
    let mut plain = false;
    let paras = match arg_value(ex, args.first())? {
        Value::Undefined => None,
        Value::String(s) if s.is_empty() => None,
        Value::String(s) => {
            ex.reserve((s.len() as u64).saturating_mul(2))?;
            let html = s.to_string_lossy();
            plain = is_text_without_tags(&html) && html.contains('\n');
            let paras =
                paragraphs_of_html(&html).map_err(|e| refuse(&format!("УстановитьHTML: {e}")))?;
            ex.reserve(paragraphs_bytes(&paras))?;
            Some(paras)
        }
        _ => return Err(refuse("УстановитьHTML: HTML не строка").into()),
    };
    let pictures = arg_value(ex, args.get(1))?;
    if !crate::structure_fields(&pictures).is_some_and(|f| f.is_empty()) {
        return Err(refuse("УстановитьHTML: картинки не пустая Структура").into());
    }
    Ok((paras, plain))
}

pub fn get_html_args(ex: &mut Execution, args: &[Arg], paras: &[Paragraph]) -> CallResult<Value> {
    let [text, pictures] = args else {
        return Err(refuse("ПолучитьHTML: не два параметра").into());
    };
    let (Arg::Place(text), Arg::Place(pictures)) = (text, pictures) else {
        return Err(refuse("ПолучитьHTML: параметр не переменная").into());
    };
    let html = html_of_paragraphs(paras);
    ex.reserve((html.len() as u64).saturating_mul(2))?;
    text.set(ex, Value::String(Str::from(html.as_str())))?;
    pictures.set(ex, crate::new_structure(Vec::new()))?;
    Ok(Value::Undefined)
}

pub fn is_made_by_code(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.as_any().downcast_ref::<Document>().is_some())
}

pub(super) fn ctor(_: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(refuse("Новый: параметры").into());
    }
    Ok(Value::Object(Rc::new(Document {
        text: RefCell::new(String::new()),
        paras: RefCell::new(None),
        plain: std::cell::Cell::new(false),
    })))
}

pub fn add_args(
    ex: &mut Execution,
    args: &[Arg],
    paras: &RefCell<Option<Vec<Paragraph>>>,
) -> CallResult<Value> {
    if args.is_empty() {
        return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").raw().into());
    }
    let kind = match arg_value(ex, args.get(1))? {
        Value::Undefined => None,
        v => Some(added_kind(&v)?),
    };
    if kind == Some(Added::Break) {
        ex.reserve(64)?;
        last_paragraph(&mut paras.borrow_mut(), |p| p.push(Run::plain(BREAK)));
        return Ok(Value::Object(Rc::new(TextItem)));
    }
    let text = match arg_value(ex, args.first())? {
        Value::Undefined => String::new(),
        v => ex.present(&v)?.to_string_lossy(),
    };
    ex.reserve((text.len() as u64).saturating_mul(4).saturating_add(64))?;
    add_text(&mut paras.borrow_mut(), &text);
    Ok(Value::Object(Rc::new(TextItem)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Added {
    Text,
    Break,
}

fn added_kind(v: &Value) -> CallResult<Added> {
    let is = |t: &TypeId, name: &str| *t == TypeId::of_catalog(idx(name));
    match v {
        Value::Type(t) if is(t, "FormattedDocumentText") => Ok(Added::Text),
        Value::Type(t) if is(t, "FormattedDocumentLinefeed") => Ok(Added::Break),
        Value::Type(t) if is(t, "FormattedDocumentPicture") => {
            Err(refuse("Добавить: картинка").into())
        }
        Value::Type(_) => Err(value_mismatch(2).into()),
        _ => Err(refuse("Добавить: второй параметр не тип").into()),
    }
}

fn last_paragraph(paras: &mut Option<Vec<Paragraph>>, add: impl FnOnce(&mut Paragraph)) {
    let list = paras.get_or_insert_with(Vec::new);
    if list.is_empty() {
        list.push(Vec::new());
    }
    if let Some(p) = list.last_mut() {
        add(p);
    }
}

fn add_text(paras: &mut Option<Vec<Paragraph>>, text: &str) {
    for (i, part) in text.replace("\r\n", "\r").split('\r').enumerate() {
        if i > 0 {
            paras.get_or_insert_with(Vec::new).push(Vec::new());
        }
        last_paragraph(paras, |p| {
            for (j, line) in part.split('\n').enumerate() {
                if j > 0 {
                    p.push(Run::plain(BREAK));
                }
                if !line.is_empty() {
                    p.push(Run::plain(line));
                }
            }
        });
    }
}

fn member(t: TypeIdx, m: MemberId) -> Option<(bool, &'static str)> {
    let info = catalog().types().get(usize::from(t.0))?;
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info.properties.get(k).map(|p| (false, p.name_ru.as_str())),
        Some(j) => info.methods.get(j).map(|x| (true, x.name_ru.as_str())),
    }
}

impl Document {
    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match ru {
            "УстановитьHTML" => {
                let (paras, plain) = set_html_args(ex, args)?;
                let text = paras.as_deref().map(text_of_paragraphs).unwrap_or_default();
                ex.reserve((text.len() as u64).saturating_mul(2))?;
                *self.text.borrow_mut() = text;
                *self.paras.borrow_mut() = paras;
                self.plain.set(plain);
                Ok(Value::Undefined)
            }
            "ПолучитьHTML" if self.plain.get() => {
                Err(refuse("ПолучитьHTML: документ из строк текста без тегов").into())
            }
            "ПолучитьHTML" => {
                let paras = self.paras.borrow().clone();
                match paras {
                    Some(paras) => get_html_args(ex, args, &paras),
                    None if self.text.borrow().is_empty() => get_html_args(ex, args, &[]),
                    None => Err(refuse("ПолучитьHTML: документ не из HTML").into()),
                }
            }
            "УстановитьФорматированнуюСтроку" => {
                if args.len() > 1 {
                    return Err(
                        refuse("УстановитьФорматированнуюСтроку: больше одного параметра").into(),
                    );
                }
                let v = arg_value(ex, args.first())?;
                match super::formatted::plain_text(&v) {
                    None => Err(type_mismatch(1).into()),
                    Some(None) => {
                        Err(refuse("УстановитьФорматированнуюСтроку: строка с оформлением").into())
                    }
                    Some(Some(text)) => {
                        ex.reserve((text.len() as u64).saturating_mul(2))?;
                        *self.text.borrow_mut() = text;
                        *self.paras.borrow_mut() = None;
                        self.plain.set(false);
                        Ok(Value::Undefined)
                    }
                }
            }
            "Добавить" => {
                if self.paras.borrow().is_none() && !self.text.borrow().is_empty() {
                    return Err(refuse("Добавить: документ из форматированной строки").into());
                }
                let added = add_args(ex, args, &self.paras)?;
                let text = text_of_paragraphs(self.paras.borrow().as_deref().unwrap_or_default());
                ex.reserve((text.len() as u64).saturating_mul(2))?;
                *self.text.borrow_mut() = text;
                Ok(added)
            }
            "Удалить" if args.iter().all(|a| matches!(a, Arg::Omitted)) => {
                self.text.borrow_mut().clear();
                *self.paras.borrow_mut() = Some(Vec::new());
                self.plain.set(false);
                Ok(Value::Undefined)
            }
            "ПолучитьТекст" if args.iter().all(|a| matches!(a, Arg::Omitted)) => {
                Ok(Value::String(Str::from(self.text.borrow().as_str())))
            }
            _ => Err(refuse(ru).into()),
        }
    }
}

impl HostObject for Document {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.bytes(self.text.borrow().capacity() as u64)?;
        if let Some(paras) = self.paras.borrow().as_deref() {
            visit.bytes(paragraphs_bytes(paras))?;
        }
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(TYPE)))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(type_idx(), m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(type_idx(), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(type_idx(), m) {
            Some((true, ru)) => self.call_method(ex, ru, args),
            _ => Err(not_implemented(type_idx(), m).into()),
        }
    }
}

pub type SharedParagraphs = Rc<RefCell<Option<Vec<Paragraph>>>>;

pub type UnseenHtml = Rc<std::cell::Cell<(Option<&'static str>, u64)>>;

pub fn new_epoch(unseen: &UnseenHtml, reason: Option<&'static str>) {
    let (_, epoch) = unseen.get();
    unseen.set((reason, epoch.wrapping_add(1)));
}

pub const ITEMS_HTML: &str = "из абзацев кода";

pub fn paragraph_items(paras: SharedParagraphs, unseen: UnseenHtml) -> Value {
    Value::Object(Rc::new(Items { paras, unseen }))
}

const ITEMS: &str = "ЭлементыФорматированногоДокумента";
const PARAGRAPH: &str = "ПараграфФорматированногоДокумента";
const TEXT_ITEM: &str = "ТекстФорматированногоДокумента";

fn named(
    ex: &mut Execution,
    name: &str,
    names: &[(&str, &str)],
    owner: &str,
) -> Result<Option<MemberId>, Exception> {
    let n = bsl_prim::fold_name(name);
    match names
        .iter()
        .position(|(ru, en)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
    {
        Some(i) => Ok(u32::try_from(i).ok().map(MemberId)),
        None => Err(ex.error(HostError::not_implemented(owner, name))),
    }
}

struct Items {
    paras: SharedParagraphs,
    unseen: UnseenHtml,
}

impl HostObject for Items {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(false)
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Err(HostError::not_implemented(ITEMS, "представление").into())
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        named(ex, name, &[("Добавить", "Add")], ITEMS)
    }
    fn member_kind(&self, _: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Method {
            is_function: true,
            min_args: 0,
            max_args: Some(0),
        })
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented(ITEMS, "свойство").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented(ITEMS, "свойство").into())
    }
    fn call(&self, ex: &mut Execution, _: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if !args.is_empty() {
            return Err(HostError::not_implemented(ITEMS, "Добавить с параметрами").into());
        }
        ex.reserve(64)?;
        let index = {
            let mut paras = self.paras.borrow_mut();
            let list = paras.get_or_insert_with(Vec::new);
            list.push(Vec::new());
            list.len() - 1
        };
        let (_, epoch) = self.unseen.get();
        self.unseen.set((Some(ITEMS_HTML), epoch));
        Ok(Value::Object(Rc::new(ParagraphItem {
            paras: self.paras.clone(),
            unseen: self.unseen.clone(),
            epoch,
            index,
        })))
    }
}

struct ParagraphItem {
    paras: SharedParagraphs,
    unseen: UnseenHtml,
    epoch: u64,
    index: usize,
}

impl HostObject for ParagraphItem {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(false)
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Err(HostError::not_implemented(PARAGRAPH, "представление").into())
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        named(ex, name, &[("Элементы", "Items")], PARAGRAPH)
    }
    fn member_kind(&self, _: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Ok(Value::Object(Rc::new(ParagraphTexts {
            paras: self.paras.clone(),
            unseen: self.unseen.clone(),
            epoch: self.epoch,
            index: self.index,
        })))
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented(PARAGRAPH, "Элементы: присваивание").into())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::not_implemented(PARAGRAPH, "метод").into())
    }
}

struct ParagraphTexts {
    paras: SharedParagraphs,
    unseen: UnseenHtml,
    epoch: u64,
    index: usize,
}

impl HostObject for ParagraphTexts {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(false)
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Err(HostError::not_implemented(ITEMS, "представление").into())
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        named(ex, name, &[("Добавить", "Add")], ITEMS)
    }
    fn member_kind(&self, _: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Method {
            is_function: true,
            min_args: 1,
            max_args: Some(1),
        })
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented(ITEMS, "свойство").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented(ITEMS, "свойство").into())
    }
    fn call(&self, ex: &mut Execution, _: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let text = match arg_value(ex, args.first())? {
            Value::String(s) => s.to_string_lossy(),
            _ => return Err(HostError::not_implemented(ITEMS, "Добавить не строки").into()),
        };
        if text.is_empty() || text.contains(['\n', '\r', '\t']) {
            return Err(HostError::not_implemented(
                ITEMS,
                "Добавить пустой или многострочной строки",
            )
            .into());
        }
        ex.reserve((text.len() as u64).saturating_mul(2).saturating_add(64))?;
        let mut paras = self.paras.borrow_mut();
        let current = self.unseen.get().1 == self.epoch;
        let Some(p) = paras
            .as_mut()
            .filter(|_| current)
            .and_then(|l| l.get_mut(self.index))
        else {
            return Err(HostError::not_implemented(
                ITEMS,
                "Добавить в абзац, которого нет в документе",
            )
            .into());
        };
        p.push(Run { text, bold: false });
        drop(paras);
        Ok(Value::Object(Rc::new(TextItem)))
    }
}

struct TextItem;

impl HostObject for TextItem {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(type_idx())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(false)
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Err(HostError::not_implemented(TEXT_ITEM, "представление").into())
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        Err(ex.error(HostError::not_implemented(TEXT_ITEM, name)))
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented(TEXT_ITEM, "свойство").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented(TEXT_ITEM, "свойство").into())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::not_implemented(TEXT_ITEM, "метод").into())
    }
}
