use roxmltree::{Document, Error};

pub const MAX_DEPTH: usize = 640;

#[allow(clippy::disallowed_methods)]
pub fn parse(text: &str) -> Result<Document<'_>, Error> {
    if deeper_than(text.as_bytes(), MAX_DEPTH) {
        return Err(Error::NodesLimitReached);
    }
    Document::parse(text)
}

pub fn deeper_than(text: &[u8], max: usize) -> bool {
    let mut depth = 0usize;
    let mut rest = after(text, b"<");
    while let Some(tag) = rest {
        let end = if let Some(comment) = tag.strip_prefix(b"!--") {
            after(comment, b"-->")
        } else if let Some(data) = tag.strip_prefix(b"![CDATA[") {
            after(data, b"]]>")
        } else if let Some(instruction) = tag.strip_prefix(b"?") {
            after(instruction, b"?>")
        } else if tag.starts_with(b"!") {
            Some(tag)
        } else if tag.starts_with(b"/") {
            depth = depth.saturating_sub(1);
            Some(tag)
        } else {
            depth += 1;
            if depth > max {
                return true;
            }
            let (end, empty) = tag_end(tag);
            if empty {
                depth -= 1;
            }
            Some(end)
        };
        rest = end.and_then(|end| after(end, b"<"));
    }
    false
}

fn after<'a>(text: &'a [u8], mark: &[u8]) -> Option<&'a [u8]> {
    let first = mark.first()?;
    let mut rest = text;
    loop {
        rest = rest.get(rest.iter().position(|b| b == first)?..)?;
        if let Some(end) = rest.strip_prefix(mark) {
            return Some(end);
        }
        rest = rest.get(1..)?;
    }
}

fn tag_end(text: &[u8]) -> (&[u8], bool) {
    let from = |i: usize| text.get(i..).unwrap_or_default();
    let mut last = 0u8;
    let mut bytes = text.iter().enumerate();
    while let Some((i, b)) = bytes.next() {
        match b {
            b'>' => return (from(i + 1), last == b'/'),
            b'<' => return (from(i), false),
            b'"' | b'\'' if !bytes.any(|(_, x)| x == b) => return (&[], false),
            _ => {}
        }
        last = *b;
    }
    (&[], false)
}
