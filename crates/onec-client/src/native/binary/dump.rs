use std::io::{Read, Write};

use super::call::{Answer, Request, ValueReply};
use super::wire::{self, Atom, Budget, Item, Lexer, Limits, Token};
use super::{T_FILE, guid};
use crate::native::NativeError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Streamed {
    pub answer: Answer,
    pub written: u64,
    pub chunks: u64,
}

impl Streamed {
    pub fn into_value(self, req: &Request) -> Result<ValueReply, NativeError> {
        self.answer.into_value(req)
    }
}

fn malformed(what: impl Into<String>) -> NativeError {
    NativeError::Malformed(what.into())
}

fn next<R: Read>(lx: &mut Lexer<R>) -> Result<Token, NativeError> {
    let at = lx.offset();
    lx.next_token()?.ok_or(NativeError::Codec {
        offset: at,
        what: "unexpected end of the dump answer".into(),
    })
}

pub fn read_answer<R: Read, W: Write + ?Sized>(
    src: R,
    sink: &mut W,
    limits: Limits,
) -> Result<Streamed, NativeError> {
    let mut lx = Lexer::new(src, limits);
    let limits = lx.limits();
    let mut budget = Budget::default();
    let file = guid(T_FILE);
    let Token::Open { comma } = next(&mut lx)? else {
        return Err(malformed("the dump answer does not start with a list"));
    };
    let mut frame: Vec<Item> = Vec::new();
    let (mut written, mut chunks, mut files) = (0u64, 0u64, 0u32);
    let mut listed = false;
    loop {
        match next(&mut lx)? {
            Token::Close => break,
            Token::Atom { comma, atom } => {
                budget.charge(&limits, Some(&atom), lx.offset())?;
                frame.push(Item::atom(comma, atom));
            }
            Token::Narrow { .. } => return Err(malformed("unexpected raw token")),
            Token::Open { comma: c } => {
                let mut head = Vec::new();
                let Some(first) = element(&mut lx, &mut budget)? else {
                    frame.push(Item::list(c, head));
                    continue;
                };
                let marked = first.as_atom().and_then(Atom::as_str).as_deref() == Some("#");
                head.push(first);
                if marked {
                    let at = lx.offset();
                    match next(&mut lx)? {
                        Token::Atom { comma, atom } if atom.as_guid() == Some(file) => {
                            files += 1;
                            if files > 1 {
                                return Err(malformed("more than one file value in the answer"));
                            }
                            budget.charge(&limits, Some(&atom), at)?;
                            head.push(Item::atom(comma, atom));
                            let (w, n) =
                                stream_file(&mut lx, sink, &mut head, &mut budget, &mut listed)?;
                            written += w;
                            chunks += n;
                            frame.push(Item::list(c, head));
                            continue;
                        }
                        t => match element_of(&mut lx, t, &mut budget, at)? {
                            None => {
                                frame.push(Item::list(c, head));
                                continue;
                            }
                            Some(second) => head.push(second),
                        },
                    }
                }
                frame.push(wire::finish_list(&mut lx, c, head, &mut budget)?);
            }
        }
    }
    let after = wire::read_all(&mut lx, &mut budget)?;
    if lx.strays() > 0 {
        return Err(malformed("an unbalanced dump answer"));
    }
    let mut top = vec![Item::list(comma, frame)];
    top.extend(after);
    let answer = Answer::decode_with(&wire::encode(&top), limits)?;
    if !matches!(answer.reply, super::call::Reply::Exception(_)) {
        if files == 0 {
            return Err(malformed("the dump answer has no file value"));
        }
        if !listed {
            return Err(malformed(
                "the file value of the dump answer has no chunk list",
            ));
        }
    }
    Ok(Streamed {
        answer,
        written,
        chunks,
    })
}

fn element<R: Read>(lx: &mut Lexer<R>, budget: &mut Budget) -> Result<Option<Item>, NativeError> {
    let at = lx.offset();
    let t = next(lx)?;
    element_of(lx, t, budget, at)
}

fn element_of<R: Read>(
    lx: &mut Lexer<R>,
    t: Token,
    budget: &mut Budget,
    at: u64,
) -> Result<Option<Item>, NativeError> {
    let limits = lx.limits();
    match t {
        Token::Close => Ok(None),
        Token::Atom { comma, atom } => {
            budget.charge(&limits, Some(&atom), at)?;
            Ok(Some(Item::atom(comma, atom)))
        }
        Token::Open { comma } => {
            budget.charge(&limits, None, at)?;
            wire::finish_list(lx, comma, Vec::new(), budget).map(Some)
        }
        Token::Narrow { .. } => Err(malformed("unexpected raw token")),
    }
}

fn stream_file<R: Read, W: Write + ?Sized>(
    lx: &mut Lexer<R>,
    sink: &mut W,
    value: &mut Vec<Item>,
    budget: &mut Budget,
    listed: &mut bool,
) -> Result<(u64, u64), NativeError> {
    let limits = lx.limits();
    let (mut written, mut chunks) = (0u64, 0u64);
    loop {
        let at = lx.offset();
        match next(lx)? {
            Token::Atom { comma, atom } => {
                budget.charge(&limits, Some(&atom), at)?;
                value.push(Item::atom(comma, atom));
            }
            Token::Close => return Ok((written, chunks)),
            Token::Narrow { .. } => return Err(malformed("unexpected raw token")),
            Token::Open { comma } => {
                loop {
                    let at = lx.offset();
                    match lx
                        .next_raw()?
                        .ok_or_else(|| malformed("end of stream in the file chunks"))?
                    {
                        Token::Narrow { .. } => {
                            written += lx.copy_payload(sink)?;
                            chunks += 1;
                        }
                        Token::Atom { atom, .. } => {
                            let b = atom.as_bytes().ok_or(NativeError::Codec {
                                offset: at,
                                what: "a file chunk is not bytes".into(),
                            })?;
                            sink.write_all(&b).map_err(NativeError::Io)?;
                            written += b.len() as u64;
                            chunks += 1;
                        }
                        Token::Close => break,
                        Token::Open { .. } => {
                            return Err(malformed("a list among the file chunks"));
                        }
                    }
                }
                value.push(Item::list(comma, Vec::new()));
                *listed = true;
                return match next(lx)? {
                    Token::Close => Ok((written, chunks)),
                    _ => Err(malformed("elements after the file chunks")),
                };
            }
        }
    }
}
