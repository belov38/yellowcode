use std::sync::OnceLock;

use super::index::Index;

#[derive(Debug, Clone, Default)]
pub(crate) struct Code {
    pub(crate) text: String,
    strings: Vec<(usize, String)>,
    index: OnceLock<Index>,
}

impl PartialEq for Code {
    fn eq(&self, other: &Code) -> bool {
        self.text == other.text && self.strings == other.strings
    }
}

impl Eq for Code {}

impl Code {
    pub(crate) fn of(src: &str) -> Code {
        let (stripped, strings) = strip(src);
        let text = thin_client(&stripped);
        let strings = strings
            .into_iter()
            .filter(|(at, _)| text.as_bytes().get(*at) == Some(&b'"'))
            .collect();
        Code {
            text,
            strings,
            index: OnceLock::new(),
        }
    }

    pub(super) fn index(&self) -> &Index {
        self.index.get_or_init(|| Index::of(&self.text))
    }

    pub(super) fn body(&self, name: &str) -> Option<&str> {
        let index = self.index();
        let (from, to) = index.body(index.proc(&name.to_lowercase())?)?;
        self.text.get(from..to)
    }

    pub(crate) fn string_at(&self, at: usize) -> Option<&str> {
        self.strings
            .binary_search_by_key(&at, |(p, _)| *p)
            .ok()
            .map(|i| self.strings[i].1.as_str())
    }

    pub(crate) fn strings_in(&self, from: usize, to: usize) -> impl Iterator<Item = (usize, &str)> {
        let start = self.strings.partition_point(|(p, _)| *p < from);
        self.strings[start..]
            .iter()
            .take_while(move |(p, _)| *p < to)
            .map(|(p, t)| (*p, t.as_str()))
    }
}

fn strip(src: &str) -> (String, Vec<(usize, String)>) {
    let mut out = String::with_capacity(src.len());
    let mut strings = Vec::new();
    let mut chars = src.chars().peekable();
    let mut string: Option<(usize, Option<String>)> = None;
    while let Some(c) = chars.next() {
        if let Some((at, lit)) = string.as_mut() {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    if let Some(l) = lit.as_mut() {
                        l.push('"');
                    }
                }
                '"' => {
                    if let Some(l) = lit.take() {
                        strings.push((*at, l));
                    }
                    string = None;
                    out.push('"');
                }
                '\n' => {
                    *lit = None;
                    out.push('\n');
                    loop {
                        while chars.peek().is_some_and(|c| *c == ' ' || *c == '\t') {
                            chars.next();
                        }
                        let mut ahead = chars.clone();
                        if !(ahead.next() == Some('/') && ahead.next() == Some('/')) {
                            break;
                        }
                        for d in chars.by_ref() {
                            if d == '\n' {
                                out.push('\n');
                                break;
                            }
                        }
                    }
                }
                c => {
                    if let Some(l) = lit.as_mut() {
                        l.push(c);
                    }
                }
            }
            continue;
        }
        match c {
            '"' => {
                string = Some((out.len(), Some(String::new())));
                out.push('"');
            }
            '/' if chars.peek() == Some(&'/') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    (out, strings)
}

fn directive_words(line: &str) -> Option<Vec<String>> {
    let rest = line.trim_start().strip_prefix('#')?;
    let mut words = Vec::new();
    let mut word = String::new();
    for c in rest.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            words.push(std::mem::take(&mut word).to_lowercase());
        }
        if c == '(' || c == ')' {
            words.push(c.to_string());
        }
    }
    if !word.is_empty() {
        words.push(word.to_lowercase());
    }
    Some(words)
}

fn thin_client_symbol(w: &str) -> bool {
    matches!(
        w,
        "клиент" | "client" | "наклиенте" | "atclient" | "тонкийклиент" | "thinclient"
    )
}

fn condition(w: &[String]) -> bool {
    const MAX_DEPTH: usize = 64;
    struct P<'a> {
        w: &'a [String],
        at: usize,
        depth: usize,
        too_deep: bool,
    }
    impl<'a> P<'a> {
        fn peek(&self) -> Option<&'a str> {
            self.w.get(self.at).map(String::as_str)
        }
        fn or(&mut self) -> bool {
            let mut v = self.and();
            while matches!(self.peek(), Some("или" | "or")) {
                self.at += 1;
                v |= self.and();
            }
            v
        }
        fn and(&mut self) -> bool {
            let mut v = self.not();
            while matches!(self.peek(), Some("и" | "and")) {
                self.at += 1;
                v &= self.not();
            }
            v
        }
        fn not(&mut self) -> bool {
            let mut negated = false;
            while matches!(self.peek(), Some("не" | "not")) {
                self.at += 1;
                negated = !negated;
            }
            negated != self.primary()
        }
        fn primary(&mut self) -> bool {
            match self.peek() {
                Some("(") if self.depth == MAX_DEPTH => {
                    self.at = self.w.len();
                    self.too_deep = true;
                    false
                }
                Some("(") => {
                    self.at += 1;
                    self.depth += 1;
                    let v = self.or();
                    self.depth -= 1;
                    if self.peek() == Some(")") {
                        self.at += 1;
                    }
                    v
                }
                Some(w) => {
                    self.at += 1;
                    thin_client_symbol(w)
                }
                None => false,
            }
        }
    }
    let mut p = P {
        w,
        at: 0,
        depth: 0,
        too_deep: false,
    };
    let on = p.or();
    on && !p.too_deep
}

fn thin_client(code: &str) -> String {
    struct Frame {
        on: bool,
        taken: bool,
    }
    let mut frames: Vec<Frame> = Vec::new();
    let mut deleting = 0usize;
    let mut out = String::with_capacity(code.len());
    let keep = |frames: &[Frame], deleting: usize| deleting == 0 && frames.iter().all(|f| f.on);
    for line in code.split_inclusive('\n') {
        let end = if line.ends_with("\r\n") {
            "\r\n"
        } else if line.ends_with('\n') {
            "\n"
        } else {
            ""
        };
        if let Some(w) = directive_words(line) {
            let first = w.first().map(String::as_str).unwrap_or("");
            let cond = |w: &[String]| condition(&w[1..]);
            let handled = match first {
                "если" | "if" => {
                    let on = cond(&w);
                    frames.push(Frame { on, taken: on });
                    true
                }
                "иначеесли" | "elsif" => {
                    if let Some(f) = frames.last_mut() {
                        let on = !f.taken && cond(&w);
                        f.on = on;
                        f.taken |= on;
                    }
                    true
                }
                "иначе" | "else" => {
                    if let Some(f) = frames.last_mut() {
                        f.on = !f.taken;
                        f.taken = true;
                    }
                    true
                }
                "конецесли" | "endif" => {
                    frames.pop();
                    true
                }
                "удаление" | "delete" => {
                    deleting += 1;
                    true
                }
                "конецудаления" | "enddelete" => {
                    deleting = deleting.saturating_sub(1);
                    true
                }
                _ => false,
            };
            if handled {
                blank(&mut out, line, end);
                continue;
            }
        }
        if keep(&frames, deleting) {
            out.push_str(line);
        } else {
            blank(&mut out, line, end);
        }
    }
    out
}

fn blank(out: &mut String, line: &str, end: &str) {
    out.extend(std::iter::repeat_n(' ', line.len() - end.len()));
    out.push_str(end);
}
