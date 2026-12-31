#[rustfmt::skip]
mod msg_gen;

use platform_catalog::messages::Lang;

pub use msg_gen::keys;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct L5Msg {
    pub key: &'static str,
    pub ru: &'static str,
    pub en: &'static str,
}

pub fn msg(key: &str) -> Option<&'static L5Msg> {
    let table = msg_gen::MESSAGES;
    table
        .binary_search_by(|m| m.key.cmp(key))
        .ok()
        .and_then(|i| table.get(i))
}

pub fn type_presentation_key(kind_en: &str, category: &str) -> Option<&'static str> {
    let table = msg_gen::TYPE_PRESENTATIONS;
    table
        .binary_search_by(|(k, c, _)| (*k, *c).cmp(&(kind_en, category)))
        .ok()
        .and_then(|i| table.get(i))
        .map(|(_, _, key)| *key)
}

pub fn render(key: &str, args: &[&str], lang: Lang) -> String {
    let Some(m) = msg(key) else {
        return key.to_string();
    };
    let tpl = match lang {
        Lang::Ru => m.ru,
        Lang::En => m.en,
    };
    let mut out = String::with_capacity(tpl.len());
    let mut next = 0usize;
    let mut it = tpl.chars().peekable();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let (arg, positional) = match it.peek() {
            Some('s' | 'd' | 'i') => {
                let a = args.get(next).copied();
                next += 1;
                (a, false)
            }
            Some(d @ '1'..='9') => (
                args.get(d.to_digit(10).unwrap_or(1) as usize - 1).copied(),
                true,
            ),
            _ => {
                out.push('%');
                continue;
            }
        };
        match arg {
            Some(a) => {
                it.next();
                if positional && matches!(it.peek(), Some('s' | 'd' | 'i')) {
                    it.next();
                }
                out.push_str(a);
            }
            None => out.push('%'),
        }
    }
    out
}

pub(crate) fn told(ex: &mut bsl_vm::Execution, e: &bsl_vm::CallError) -> String {
    use bsl_vm::{CallError, Cause, Exception, HostError, MsgRef};
    use platform_catalog::messages::{Lang, render_key};
    let host = |h: &HostError| {
        let mut out = String::new();
        let mut next = Some(h);
        while let Some(h) = next.take() {
            if !out.is_empty() {
                out.push_str(": ");
            }
            match &h.msg {
                MsgRef::Text { ru, .. } => out.push_str(ru),
                MsgRef::Key(k) => out.push_str(
                    &render_key(k.key, &k.args, &k.suffix, Lang::Ru)
                        .unwrap_or_else(|| k.key.into()),
                ),
            }
            if let Some(a) = h.arg.as_deref().filter(|a| !a.is_empty()) {
                out.push_str(&format!(" ({a})"));
            }
            match &h.cause {
                Some(Cause::Host(c)) => next = Some(c),
                Some(Cause::Bsl(i)) => {
                    out.push_str(": ");
                    out.push_str(&i.description_text(Lang::Ru));
                }
                None => {}
            }
        }
        out
    };
    let text = match e {
        CallError::Exc(Exception::Catchable(i)) => i.description_text(Lang::Ru),
        CallError::Exc(_) => "неперехватываемая ошибка".to_string(),
        CallError::Host(h) => {
            let text = host(h);
            match ex.error(HostError::text(&text, &text)) {
                Exception::Catchable(i) => i.description_text(Lang::Ru),
                _ => text,
            }
        }
    };
    text.replace(['\r', '\n'], " ")
}
