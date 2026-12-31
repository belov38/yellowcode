use bsl_vm::BslDate;

const PAGE: usize = 512;

pub(super) fn part_name(n: usize) -> String {
    format!("f{n:010}")
}

pub(super) fn split_parts(node: &mut brace::Node, parts: &mut Vec<Vec<u8>>) -> Result<(), String> {
    match node {
        brace::Node::List(items) => {
            for item in items {
                split_parts(item, parts)?;
            }
            Ok(())
        }
        brace::Node::Atom(a) if a.starts_with("#base64:") => {
            let bytes = node.base64().ok_or("двоичная часть")?;
            parts.push(bytes);
            *node = brace::Node::atom(format!("#file:{}", part_name(parts.len())));
            Ok(())
        }
        _ => Ok(()),
    }
}

pub(super) fn join_parts(
    node: &mut brace::Node,
    file: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<(), ()> {
    match node {
        brace::Node::List(items) => items.iter_mut().try_for_each(|i| join_parts(i, file)),
        brace::Node::Atom(a) => {
            if let Some(name) = a.strip_prefix("#file:") {
                let bytes = file(name).ok_or(())?;
                *node = brace::base64_atom(&bytes, brace::Newline::Lf, true);
            }
            Ok(())
        }
        brace::Node::Str(_) => Ok(()),
    }
}

pub(super) fn build(text: &str, parts: &[Vec<u8>], now: BslDate) -> Result<Vec<u8>, String> {
    let p = now.parts();
    let time = v8cont::V8Time::from_civil(
        i32::try_from(p.year).map_err(|_| "время записи")?,
        p.month,
        p.day,
        p.hour,
        p.minute,
        p.second,
    )
    .ok_or("время записи")?;
    let mut stream = vec![0xef, 0xbb, 0xbf];
    stream.extend_from_slice(super::to_stream(text).as_bytes());
    let files = 1 + parts.len();
    let block = |out: &mut Vec<u8>, len: usize, page: usize| {
        out.extend_from_slice(format!("\r\n{len:08x} {page:08x} 7fffffff \r\n").as_bytes());
    };
    let addr = |a: usize| {
        u32::try_from(a)
            .map(u32::to_le_bytes)
            .map_err(|_| "адрес".to_string())
    };
    let header = |out: &mut Vec<u8>, name: &str| {
        let len = 8 + 8 + 4 + 2 * name.encode_utf16().count() + 4;
        block(out, len, len);
        out.extend_from_slice(&time.0.to_le_bytes());
        out.extend_from_slice(&time.0.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for u in name.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&[0; 4]);
    };
    let data = |out: &mut Vec<u8>, bytes: &[u8]| {
        let page = bytes.len().max(PAGE);
        block(out, bytes.len(), page);
        let end = out.len() + page;
        out.extend_from_slice(bytes);
        out.resize(end, 0);
    };
    let total: usize = parts.iter().map(|b| b.len().max(PAGE) + 120).sum();
    let mut out = Vec::with_capacity(1200 + stream.len().max(PAGE) + total);
    out.extend_from_slice(&[0xff, 0xff, 0xff, 0x7f, 0x00, 0x02, 0x00, 0x00]);
    out.extend_from_slice(
        &u32::try_from(files)
            .map_err(|_| "число файлов")?
            .to_le_bytes(),
    );
    out.extend_from_slice(&0u32.to_le_bytes());
    let toc_at = out.len() + 31;
    block(&mut out, 12 * files, PAGE);
    out.resize(toc_at + PAGE, 0);
    let mut toc = Vec::with_capacity(files);
    let stream_header = out.len();
    header(&mut out, "$Stream$");
    for (i, bytes) in parts.iter().enumerate() {
        let h = out.len();
        header(&mut out, &part_name(i + 1));
        let d = out.len();
        data(&mut out, bytes);
        toc.push((h, d));
    }
    let stream_data = out.len();
    data(&mut out, &stream);
    toc.insert(0, (stream_header, stream_data));
    let mut at = toc_at;
    for (h, d) in toc {
        for word in [addr(h)?, addr(d)?, 0x7fff_ffffu32.to_le_bytes()] {
            out.get_mut(at..at + 4)
                .ok_or("оглавление")?
                .copy_from_slice(&word);
            at += 4;
        }
    }
    Ok(out)
}
