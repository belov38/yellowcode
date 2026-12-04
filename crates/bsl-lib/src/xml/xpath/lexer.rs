use super::{XPathError, XPathErrorKind};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Tok {
    LParen,
    RParen,
    LBracket,
    RBracket,
    Dot,
    DotDot,
    At,
    Comma,
    ColonColon,
    Slash,
    SlashSlash,
    Pipe,
    Plus,
    Minus,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Mul,
    And,
    Or,
    Mod,
    Div,
    Literal(String),
    Number(f64),
    Var(String, String),
    Name(String, String),
    Call(String, String),
    Axis(String),
}

fn is_name_start(c: char) -> bool {
    c != ':' && crate::xml::is_name_start(c)
}

fn is_name_char(c: char) -> bool {
    c != ':' && crate::xml::is_name_char(c)
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

pub(super) fn tokens(text: &str) -> Result<Vec<Tok>, XPathError> {
    let mut out: Vec<Tok> = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    let operator_position = |out: &[Tok]| {
        out.last().is_some_and(|t| {
            !matches!(
                t,
                Tok::At
                    | Tok::ColonColon
                    | Tok::LParen
                    | Tok::LBracket
                    | Tok::Comma
                    | Tok::Slash
                    | Tok::SlashSlash
                    | Tok::Pipe
                    | Tok::Plus
                    | Tok::Minus
                    | Tok::Eq
                    | Tok::Ne
                    | Tok::Lt
                    | Tok::Le
                    | Tok::Gt
                    | Tok::Ge
                    | Tok::Mul
                    | Tok::And
                    | Tok::Or
                    | Tok::Mod
                    | Tok::Div
            )
        })
    };
    let at = |i: usize| chars.get(i).map(|(_, c)| *c);
    let byte = |i: usize| chars.get(i).map_or(text.len(), |(b, _)| *b);
    let name = |i: &mut usize| -> String {
        let start = byte(*i);
        while at(*i).is_some_and(is_name_char) {
            *i += 1;
        }
        text[start..byte(*i)].to_string()
    };
    while let Some(c) = at(i) {
        if is_space(c) {
            i += 1;
            continue;
        }
        let two = (c, at(i + 1));
        let tok = match two {
            ('(', _) => Tok::LParen,
            (')', _) => Tok::RParen,
            ('[', _) => Tok::LBracket,
            (']', _) => Tok::RBracket,
            ('.', Some('.')) => {
                i += 1;
                Tok::DotDot
            }
            ('.', Some(d)) if d.is_ascii_digit() => {
                let mut b = byte(i);
                let n = super::number::lex_number(text, &mut b).ok_or_else(XPathError::invalid)?;
                while byte(i) < b {
                    i += 1;
                }
                out.push(Tok::Number(n));
                continue;
            }
            ('.', _) => Tok::Dot,
            ('@', _) => Tok::At,
            (',', _) => Tok::Comma,
            (':', Some(':')) => {
                i += 1;
                Tok::ColonColon
            }
            ('/', Some('/')) => {
                i += 1;
                Tok::SlashSlash
            }
            ('/', _) => Tok::Slash,
            ('|', _) => Tok::Pipe,
            ('+', _) => Tok::Plus,
            ('-', _) => Tok::Minus,
            ('=', _) => Tok::Eq,
            ('!', Some('=')) => {
                i += 1;
                Tok::Ne
            }
            ('<', Some('=')) => {
                i += 1;
                Tok::Le
            }
            ('<', _) => Tok::Lt,
            ('>', Some('=')) => {
                i += 1;
                Tok::Ge
            }
            ('>', _) => Tok::Gt,
            ('*', _) if operator_position(&out) => Tok::Mul,
            ('*', _) => Tok::Name(String::new(), "*".into()),
            ('"' | '\'', _) => {
                let start = byte(i + 1);
                let mut j = i + 1;
                while at(j).is_some_and(|d| d != c) {
                    j += 1;
                }
                if at(j).is_none() {
                    return Err(XPathError::new(XPathErrorKind::UnfinishedLiteral));
                }
                let s = text[start..byte(j)].to_string();
                i = j + 1;
                out.push(Tok::Literal(s));
                continue;
            }
            ('$', _) => {
                i += 1;
                if !at(i).is_some_and(is_name_start) {
                    return Err(XPathError::new(XPathErrorKind::VariableRef));
                }
                let first = name(&mut i);
                let (prefix, local) = if at(i) == Some(':') && at(i + 1).is_some_and(is_name_start)
                {
                    i += 1;
                    (first, name(&mut i))
                } else {
                    (String::new(), first)
                };
                out.push(Tok::Var(prefix, local));
                continue;
            }
            (d, _) if d.is_ascii_digit() => {
                let mut b = byte(i);
                let n = super::number::lex_number(text, &mut b).ok_or_else(XPathError::invalid)?;
                while byte(i) < b {
                    i += 1;
                }
                out.push(Tok::Number(n));
                continue;
            }
            (d, _) if is_name_start(d) && operator_position(&out) => {
                let rest = &text[byte(i)..];
                let (tok, len) = if rest.starts_with("and") {
                    (Tok::And, 3)
                } else if rest.starts_with("or") {
                    (Tok::Or, 2)
                } else if rest.starts_with("div") {
                    (Tok::Div, 3)
                } else if rest.starts_with("mod") {
                    (Tok::Mod, 3)
                } else {
                    return Err(XPathError::invalid());
                };
                i += len;
                out.push(tok);
                continue;
            }
            (d, _) if is_name_start(d) => {
                let first = name(&mut i);
                let mut c = i;
                while at(c).is_some_and(is_space) {
                    c += 1;
                }
                let blank = c > i;
                let after_axis = matches!(out.last(), Some(Tok::At | Tok::ColonColon));
                let joins = at(c) == Some(':') && at(c + 1) != Some(':') && !(blank && after_axis);
                let (prefix, local) = if joins && at(c + 1) == Some('*') {
                    i = c + 2;
                    (first, "*".to_string())
                } else if joins && at(c + 1).is_some_and(is_name_start) {
                    i = c + 1;
                    (first, name(&mut i))
                } else {
                    (String::new(), first)
                };
                if blank && !prefix.is_empty() {
                    let mut k = i;
                    while at(k).is_some_and(is_space) {
                        k += 1;
                    }
                    if at(k) == Some('(') {
                        return Err(XPathError::invalid());
                    }
                }
                let mut j = i;
                while at(j).is_some_and(is_space) {
                    j += 1;
                }
                let tok = if local != "*" && at(j) == Some('(') {
                    Tok::Call(prefix, local)
                } else if prefix.is_empty() && at(j) == Some(':') && at(j + 1) == Some(':') {
                    Tok::Axis(local)
                } else {
                    Tok::Name(prefix, local)
                };
                out.push(tok);
                continue;
            }
            _ => return Err(XPathError::invalid()),
        };
        out.push(tok);
        i += 1;
    }
    Ok(out)
}
