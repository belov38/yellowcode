use super::color::{Color, ColorKind, web_hex};
use super::font::font_data;
use super::style;
use super::{NS_UI, SharedOf, data_text, types};
use crate::bind::{arg_value, type_mismatch, value_mismatch};
use crate::collections::{ctor_not_implemented, not_implemented};
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use crate::serial::internal::text::{decode_str, encode_str};
use crate::xdto::{XdtoCodec, XdtoCtx, XdtoData};
use brace::Node;
use bsl_lib::xdto::QName;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostObject, MemberId, ObjRef, SharedValue, TypeId, Value,
};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const MAX_DEPTH: usize = 32;

pub(crate) struct Formatted {
    markup: String,
}

pub(super) fn presentation_input_len(value: &Value) -> Option<u64> {
    let formatted = value.as_object()?.as_any().downcast_ref::<Formatted>()?;
    Some(formatted.markup.len() as u64)
}

pub(crate) fn new_formatted(markup: String) -> Value {
    Value::Object(Rc::new(Formatted { markup }))
}

pub(crate) fn plain_text(v: &Value) -> Option<Option<String>> {
    let f = formatted_of(v)?;
    let mut chars = f.markup.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' | '>' if chars.peek() == Some(&c) => {
                chars.next();
            }
            '<' => return Some(None),
            _ => {}
        }
    }
    Some(Some(text_of(&f.markup)))
}

pub fn markup_of(v: &Value) -> Option<&str> {
    formatted_of(v).map(|f| f.markup.as_str())
}

fn formatted_of(v: &Value) -> Option<&Formatted> {
    v.as_object()?.as_any().downcast_ref::<Formatted>()
}

fn unsupported() -> bsl_vm::CallError {
    ctor_not_implemented(types().formatted).into()
}

pub(crate) fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        match c {
            '<' => out.push_str("<<"),
            '>' => out.push_str(">>"),
            _ => out.push(c),
        }
    }
}

fn text_of(markup: &str) -> String {
    let mut out = String::new();
    let mut chars = markup.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' if chars.peek() == Some(&'<') => {
                chars.next();
                out.push('<');
            }
            '>' if chars.peek() == Some(&'>') => {
                chars.next();
                out.push('>');
            }
            '<' => {
                let mut tag = String::new();
                for t in chars.by_ref() {
                    if t == '>' {
                        break;
                    }
                    tag.push(t);
                }
                if tag.starts_with("img ") {
                    out.push(' ');
                }
            }
            _ => out.push(c),
        }
    }
    out
}

fn push_part(
    ex: &mut Execution,
    v: &Value,
    single: bool,
    depth: usize,
    out: &mut String,
) -> CallResult<Option<()>> {
    match v {
        Value::String(s) => {
            let text = s.to_string_lossy();
            ex.reserve((out.len() + text.len() * 2) as u64 * 3)?;
            escape(&text, out);
            Ok(Some(()))
        }
        Value::Object(_) => {
            if let Some(f) = formatted_of(v) {
                ex.reserve((out.len() + f.markup.len()) as u64 * 3)?;
                out.push_str(&f.markup);
                return Ok(Some(()));
            }
            if let Some(r) = super::picture::library_ref(v) {
                let Some(img) = image_tag(r) else {
                    return Ok(None);
                };
                ex.reserve((out.len() + img.len()) as u64 * 3)?;
                out.push_str(&img);
                return Ok(Some(()));
            }
            let Some(items) = crate::collections::array_items(v) else {
                return Ok(None);
            };
            if depth >= MAX_DEPTH {
                return Ok(None);
            }
            for item in &items {
                match item {
                    Value::String(_) | Value::Object(_) => {}
                    Value::Number(_) | Value::Undefined | Value::Bool(_)
                        if single && depth == 0 =>
                    {
                        return Err(value_mismatch(1).into());
                    }
                    _ => return Ok(None),
                }
                if push_part(ex, item, single, depth + 1, out)?.is_none() {
                    return Ok(None);
                }
            }
            Ok(Some(()))
        }
        _ => Ok(None),
    }
}

fn image_tag(r: super::picture::LibraryRef) -> Option<String> {
    match r {
        super::picture::LibraryRef::Guid(g) => {
            Some(format!("<img 0:{}/>", crate::serial::kind::guid_text(&g)))
        }
        super::picture::LibraryRef::Id(_) => None,
    }
}

fn hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn style_ref(ex: &Execution, kind: &ColorKind) -> Option<String> {
    match kind {
        ColorKind::Style { id, .. } => id.map(|id| id.to_string()),
        ColorKind::Item(k) => style::item_uuid(ex, *k).map(|u| format!("0:{u}")),
        _ => None,
    }
}

fn text_color_tag(ex: &Execution, v: &Value) -> Option<String> {
    let c = v.as_object()?.as_any().downcast_ref::<Color>()?;
    match &c.kind {
        ColorKind::Abs(r, g, b) => Some(format!("color {}", hex(*r, *g, *b))),
        ColorKind::Auto => Some("color #000000".to_string()),
        ColorKind::Web(n) => web_hex(n).map(|h| format!("color #{h:06x}")),
        k @ ColorKind::Style { .. } => Some(format!("colorstyle {}", style_ref(ex, k)?)),
        k @ ColorKind::Item(_) => Some(format!("colorstyle {}", style_ref(ex, k)?)),
        ColorKind::Palette(_) => None,
    }
}

fn back_color_tag(v: &Value) -> Option<String> {
    let c = v.as_object()?.as_any().downcast_ref::<Color>()?;
    match &c.kind {
        ColorKind::Abs(r, g, b) => Some(format!("bgcolor {}", hex(*r, *g, *b))),
        ColorKind::Style { id: Some(id), .. } => Some(format!("bgcolorstyle {id}")),
        _ => None,
    }
}

fn link_tag(link: &str) -> Option<String> {
    let plain = !link
        .chars()
        .any(|c| c == '<' || c == '>' || c.is_whitespace() || c.is_control());
    plain.then(|| format!("link {link}"))
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let mut vals = Vec::with_capacity(args.len());
    for i in 0..args.len() {
        vals.push(arg_value(ex, args.get(i))?);
    }
    if vals.is_empty() {
        return Err(unsupported());
    }
    let none = |v: &Value| matches!(v, Value::Undefined);
    let at = |i: usize| vals.get(i).cloned().unwrap_or(Value::Undefined);
    let described = vals.len() <= 5
        && (none(&at(1)) || font_data(&at(1)).is_some())
        && (none(&at(4)) || matches!(at(4), Value::String(_)));
    if described {
        return described_form(ex, &vals);
    }
    let mut markup = String::new();
    for v in &vals {
        let part = matches!(v, Value::String(_)) || formatted_of(v).is_some();
        if !part || push_part(ex, v, false, 0, &mut markup)?.is_none() {
            return Err(unsupported());
        }
    }
    Ok(new_formatted(markup))
}

fn described_form(ex: &mut Execution, vals: &[Value]) -> CallResult<Value> {
    let at = |i: usize| vals.get(i).cloned().unwrap_or(Value::Undefined);
    let font = at(1);
    let color = at(2);
    let back = at(3);
    let link = match at(4) {
        Value::String(s) => Some(s.to_string_lossy()).filter(|l| !l.is_empty()),
        _ => None,
    };
    let mut tags: Vec<String> = Vec::new();
    let mut kinds: Vec<char> = Vec::new();
    if let Some(f) = font_data(&font) {
        let Some(font_tags) = f.formatted_tags(ex) else {
            return Err(unsupported());
        };
        tags.extend(font_tags);
        kinds.push('f');
    }
    if crate::collections::array_items(&color).is_some() {
        return Err(type_mismatch(2).into());
    }
    if !matches!(color, Value::Undefined) {
        tags.push(text_color_tag(ex, &color).ok_or_else(unsupported)?);
        kinds.push('c');
    }
    if !matches!(back, Value::Undefined) {
        tags.push(back_color_tag(&back).ok_or_else(unsupported)?);
        kinds.push('b');
    }
    if let Some(l) = &link {
        tags.push(link_tag(l).ok_or_else(unsupported)?);
        kinds.push('l');
    }
    let known = matches!(
        kinds.as_slice(),
        [] | [_] | ['f', 'c'] | ['c', 'b'] | ['c', 'l']
    );
    if !known {
        return Err(unsupported());
    }
    let first = at(0);
    if let (['l'], Some(r)) = (kinds.as_slice(), super::picture::library_ref(&first)) {
        let img = image_tag(r).ok_or_else(unsupported)?;
        let tag = tags.first().ok_or_else(unsupported)?;
        ex.reserve((tag.len() + img.len() + 5) as u64 * 3)?;
        return Ok(new_formatted(format!("<{tag}>{img}</>")));
    }
    if tags.is_empty() {
        let mut markup = String::new();
        if push_part(ex, &first, vals.len() == 1, 0, &mut markup)?.is_none() {
            return Err(unsupported());
        }
        return Ok(new_formatted(markup));
    }
    let Value::String(s) = &first else {
        return Err(unsupported());
    };
    let text = s.to_string_lossy();
    if text.is_empty() {
        return Err(unsupported());
    }
    let tag_len: usize = tags.iter().map(|t| t.len() + 5).sum();
    ex.reserve((text.len() * 2 + tag_len) as u64 * 3)?;
    let mut markup = String::new();
    for t in &tags {
        markup.push('<');
        markup.push_str(t);
        markup.push('>');
    }
    escape(&text, &mut markup);
    for _ in &tags {
        markup.push_str("</>");
    }
    Ok(new_formatted(markup))
}

impl HostObject for Formatted {
    fn retained_memory(&self, visit: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        visit.bytes(self.markup.capacity() as u64)?;
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().formatted)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(types().formatted, m).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(not_implemented(types().formatted, m).into())
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(types().formatted, m).into())
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        ex.reserve(self.markup.len() as u64 * 2)?;
        Ok(Some(Str::from(text_of(&self.markup).as_str())))
    }

    fn is_empty_value(&self) -> bool {
        self.markup.is_empty()
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<Formatted>()?;
        Some(o.markup == self.markup)
    }

    fn boost_hash(&self) -> Option<i32> {
        let u: Vec<u16> = self.markup.encode_utf16().collect();
        Some(bsl_prim::boost_hash::string(&u))
    }

    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(SharedOf::new(
            self.markup.clone(),
            |m| new_formatted(m.clone()),
        ))))
    }
}

pub(super) struct FormattedCodec;

impl ValueCodec for FormattedCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(f) = v.as_any().downcast_ref::<Formatted>() else {
            return Ok(None);
        };
        w.account(ex, f.markup.len() as u64 * 3)?;
        let u: Vec<u16> = f.markup.encode_utf16().collect();
        Ok(Some(vec![Node::int(1), encode_str(&u)]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        if let Some(text) = items.get(1).and_then(Node::as_str) {
            ex.reserve((text.len() as u64).saturating_mul(4))?;
        }
        match items.get(1).and_then(decode_str) {
            Some(u) => Ok(new_formatted(String::from_utf16_lossy(&u))),
            None => Err(r.format_error(ex)),
        }
    }
}

fn ui_type() -> QName {
    QName::new(NS_UI, "FormattedString")
}

impl XdtoCodec for FormattedCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(f) = v.as_any().downcast_ref::<Formatted>() else {
            return Err(s.mismatch(ex));
        };
        s.account(ex, f.markup.len() as u64)?;
        Ok(data_text(ui_type(), &f.markup))
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        match d {
            XdtoData::Value { lexical, .. } => {
                ex.reserve(lexical.len() as u64 * 2)?;
                Ok(new_formatted(lexical.clone()))
            }
            _ => Err(s.lexical_error(ex, "", &ui_type())),
        }
    }

    fn xdto_type(&self) -> QName {
        ui_type()
    }
}

pub(crate) fn find_and_highlight(ex: &mut Execution, a: &mut [Arg]) -> CallResult<Value> {
    let what = |s: &str| -> bsl_vm::CallError {
        bsl_vm::HostError::not_implemented(
            "Глобальный контекст",
            &format!("СтрНайтиИВыделитьОформлением ({s})"),
        )
        .into()
    };
    let text = match arg_value(ex, a.first())? {
        Value::String(t) => t,
        v if formatted_of(&v).is_some() => return Err(what("a formatted string searched in")),
        _ => return Err(what("a value searched in that is not a string")),
    };
    let needles: Vec<String> = match arg_value(ex, a.get(1))? {
        Value::String(s) => vec![s.to_string_lossy()],
        v => match crate::collections::array_items(&v) {
            Some(items) => items
                .iter()
                .map(|i| match i {
                    Value::String(s) => Ok(s.to_string_lossy()),
                    _ => Err(what("an array of other values")),
                })
                .collect::<Result<_, _>>()?,
            None => return Err(what("another value searched")),
        },
    };
    match highlight(&text.to_string_lossy(), &needles) {
        Ok(Some(markup)) => Ok(new_formatted(markup)),
        Ok(None) => Ok(Value::Undefined),
        Err(w) => Err(what(w)),
    }
}

const SEPARATORS: &[char] = &[
    ' ', '\t', '\n', '\u{a0}', '.', ':', ',', ';', '!', '?', '"', '\'', '«', '»', '-', '_', '/',
    '\\', '(', ')', '№', '#',
];

fn unobserved_letters(s: &str) -> bool {
    s.chars()
        .any(|c| matches!(c, 'ё' | 'Ё') || ('\u{300}'..='\u{36f}').contains(&c))
}

fn highlight(text: &str, needles: &[String]) -> Result<Option<String>, &'static str> {
    if needles.is_empty() {
        return Err("an empty array searched");
    }
    let mut words = Vec::new();
    for n in needles {
        let n = n.to_lowercase();
        let digits = n.chars().all(|c| c.is_ascii_digit());
        let letters = n.chars().all(char::is_alphabetic);
        if n.is_empty() || !(digits || letters) {
            return Err("a searched string of several words");
        }
        if unobserved_letters(&n) {
            return Err("ё or a combining mark searched");
        }
        words.push(n);
    }
    let zeros = |x: &str| x.trim_start_matches('0').to_owned();
    let mut found = vec![false; words.len()];
    let mut out = String::new();
    let mut rest = text;
    let mut joined: Option<bool> = None;
    let mut before: Option<char> = None;
    while let Some(c) = rest.chars().next() {
        let digit = c.is_ascii_digit();
        let end = if digit {
            rest.find(|x: char| !x.is_ascii_digit())
                .unwrap_or(rest.len())
        } else if c.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(&c) {
            rest.find(|x: char| !(x.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(&x)))
                .unwrap_or(rest.len())
        } else {
            let n = c.len_utf8();
            escape(&rest[..n], &mut out);
            rest = &rest[n..];
            joined = None;
            before = Some(c);
            continue;
        };
        let word = &rest[..end];
        let inside = joined.is_some_and(|d| d != digit);
        let lower = word.to_lowercase();
        if lower.chars().count() != word.chars().count() {
            return Err("a word whose lower case has another length");
        }
        let mut hits = 0;
        let mut best: Option<usize> = None;
        for (w, f) in words.iter().zip(found.iter_mut()) {
            if !lower.starts_with(w.as_str())
                && digit
                && w.chars().all(|x| x.is_ascii_digit())
                && !zeros(w).is_empty()
                && (lower.starts_with('0') && zeros(&lower).starts_with(&zeros(w))
                    || w.starts_with('0') && zeros(&lower) == zeros(w))
            {
                return Err("digits found past leading zeros");
            }
            if unobserved_letters(&lower) {
                let plain: String = lower
                    .chars()
                    .filter(|x| !('\u{300}'..='\u{36f}').contains(x))
                    .map(|x| if x == 'ё' { 'е' } else { x })
                    .collect();
                if plain.starts_with(w.as_str()) || lower.starts_with(w.as_str()) {
                    return Err("ё or a combining mark in a word searched in");
                }
            }
            if lower.starts_with(w.as_str()) {
                if inside {
                    return Err("a run found inside a word of letters and digits");
                }
                if before.is_some_and(|b| !SEPARATORS.contains(&b)) {
                    return Err("a word found right after a character not seen separating words");
                }
                *f = true;
                hits += 1;
                best = Some(w.chars().count());
            }
        }
        if hits > 1 {
            return Err("two searched strings beginning one word");
        }
        match best {
            Some(n) => {
                let cut = word.char_indices().nth(n).map_or(word.len(), |(i, _)| i);
                out.push_str("<b><colorstyle -46>");
                escape(&word[..cut], &mut out);
                out.push_str("</></>");
                escape(&word[cut..], &mut out);
            }
            None => escape(word, &mut out),
        }
        rest = &rest[end..];
        joined = Some(digit);
        before = None;
    }
    Ok(found.iter().all(|f| *f).then_some(out))
}
