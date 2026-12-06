use crate::ListingError;
use crate::image::{Const, ModuleImage, ProcImage};
use crate::ops::{ArgKind, op_info};
use std::fmt::Write as _;

pub(crate) fn const_text(c: &Const) -> String {
    match c {
        Const::Str(s) => {
            let body = s
                .replace('"', "\"\"")
                .replace("\r\n", "\\n")
                .replace('\n', "\\n")
                .replace('\r', "\\r");
            format!("\"{body}\"")
        }
        Const::Num(n) => n.clone(),
        Const::Date(d) => format!("'{d}'"),
        Const::Bool(true) => "Истина".to_owned(),
        Const::Bool(false) => "Ложь".to_owned(),
        Const::Undefined => "Неопределено".to_owned(),
        Const::Null => "Null".to_owned(),
        Const::Other(_) => "<other>".to_owned(),
    }
}

fn proc_header(p: &ProcImage) -> String {
    let params: Vec<String> = p
        .params
        .iter()
        .map(|a| {
            let mut s = String::new();
            if a.by_val {
                s.push_str("Знач ");
            }
            s.push_str(&a.name);
            if let Some(d) = &a.default {
                s.push_str(" = ");
                s.push_str(&const_text(d));
            }
            s
        })
        .collect();
    let kind = if p.is_func {
        "Функция"
    } else {
        "Процедура"
    };
    let export = if p.export { " Экспорт" } else { "" };
    let asynch = if p.is_async { "Асинх " } else { "" };
    let mut out = String::new();
    for a in &p.annotations {
        let value = const_text(&Const::Str(a.value.clone()));
        let _ = writeln!(out, "; &{}({value})", a.name);
    }
    let _ = write!(
        out,
        "; {asynch}{kind} {}({}){export}",
        p.name,
        params.join(", ")
    );
    out
}

fn local_name(p: &ProcImage, k: usize) -> Option<&str> {
    match p.params.get(k) {
        Some(a) => Some(&a.name),
        None => p.locals.get(k - p.params.len()).map(|v| v.name.as_str()),
    }
}

pub(crate) struct Regions<'a> {
    starts: Vec<(usize, Option<&'a ProcImage>)>,
}

impl<'a> Regions<'a> {
    pub(crate) fn new(img: &'a ModuleImage) -> Result<Self, ListingError> {
        let len = img.cmd.len();
        let mut starts = Vec::new();
        for p in img.procs.iter().filter(|p| !p.external) {
            if p.start >= len {
                return Err(ListingError::BadProcStart {
                    name: p.name.clone(),
                    start: p.start,
                });
            }
            starts.push((p.start, Some(p)));
        }
        if let Some(e) = img.entry {
            if e >= len {
                return Err(ListingError::BadEntry { entry: e });
            }
            starts.push((e, None));
        }
        starts.sort_by_key(|s| s.0);
        Ok(Regions { starts })
    }

    pub(crate) fn proc_at(&self, addr: usize) -> Option<&'a ProcImage> {
        let i = self.starts.partition_point(|s| s.0 <= addr);
        i.checked_sub(1)
            .and_then(|i| self.starts.get(i))
            .and_then(|s| s.1)
    }
}

pub fn print_listing(img: &ModuleImage) -> Result<String, ListingError> {
    let mut out = String::new();
    listing(img, &mut out)?;
    Ok(out)
}

pub(crate) fn validate(img: &ModuleImage) -> Result<(), ListingError> {
    struct Sink;
    impl std::fmt::Write for Sink {
        fn write_str(&mut self, _: &str) -> std::fmt::Result {
            Ok(())
        }
    }
    listing(img, &mut Sink)
}

fn listing(img: &ModuleImage, out: &mut impl std::fmt::Write) -> Result<(), ListingError> {
    let len = img.cmd.len();
    let regions = Regions::new(img)?;
    for l in &img.labels {
        if l.addr >= len {
            return Err(ListingError::BadLabel {
                name: l.name.clone(),
                addr: l.addr,
            });
        }
    }
    let _ = writeln!(
        out,
        "; cmd {len}, const {}, var {}, proc {}, entry {}",
        img.consts.len(),
        img.module_vars.len(),
        img.procs.len(),
        img.entry.map_or_else(|| "-".to_owned(), |e| e.to_string())
    );
    for (i, v) in img.module_vars.iter().enumerate() {
        let _ = writeln!(out, "; var {i} {} ({})", v.name, v.flags);
    }
    for (i, p) in img.procs.iter().enumerate().filter(|(_, p)| p.external) {
        let _ = writeln!(out, "; extern {i} {}/{}", p.name, p.param_count);
    }
    for (addr, ins) in img.cmd.iter().enumerate() {
        for (start, p) in regions.starts.iter().filter(|s| s.0 == addr) {
            match p {
                Some(p) => {
                    let _ = writeln!(out, "{}", proc_header(p));
                    if !p.locals.is_empty() {
                        let names: Vec<&str> = p.locals.iter().map(|v| v.name.as_str()).collect();
                        let _ = writeln!(out, "; locals: {}", names.join(", "));
                    }
                }
                None => {
                    let _ = writeln!(out, "; module body at {start}");
                }
            }
        }
        for l in img.labels.iter().filter(|l| l.addr == addr) {
            let _ = writeln!(out, "{}:", l.name);
        }
        let info = op_info(ins.op).ok_or(ListingError::UnknownOp { code: ins.op, addr })?;
        let _ = write!(out, "{addr:05} {}", info.name);
        let bad = |kind| ListingError::BadIndex {
            addr,
            kind,
            index: ins.arg,
        };
        let idx = usize::try_from(ins.arg).ok();
        match info.arg {
            ArgKind::None => {
                if ins.arg != 0 {
                    let _ = write!(out, " {}", ins.arg);
                }
            }
            ArgKind::Line | ArgKind::Count => {
                let _ = write!(out, " {}", ins.arg);
            }
            ArgKind::Const => {
                let c = idx
                    .and_then(|i| img.consts.get(i))
                    .ok_or_else(|| bad(ArgKind::Const))?;
                let _ = write!(out, " {} ; {}", ins.arg, const_text(c));
            }
            ArgKind::Var => {
                let v = idx
                    .and_then(|i| img.module_vars.get(i))
                    .ok_or_else(|| bad(ArgKind::Var))?;
                let _ = write!(out, " {} ; {}", ins.arg, v.name);
            }
            ArgKind::Local => {
                let name = idx
                    .zip(regions.proc_at(addr))
                    .and_then(|(i, p)| local_name(p, i))
                    .ok_or_else(|| bad(ArgKind::Local))?;
                let _ = write!(out, " {} ; {name}", ins.arg);
            }
            ArgKind::Method => {
                let p = idx
                    .and_then(|i| img.procs.get(i))
                    .ok_or_else(|| bad(ArgKind::Method))?;
                let _ = write!(out, " {} ; {}", ins.arg, p.name);
            }
            ArgKind::Label => {
                let l = idx
                    .zip(regions.proc_at(addr))
                    .and_then(|(i, p)| p.labels.get(i))
                    .ok_or_else(|| bad(ArgKind::Label))?;
                let _ = write!(out, " {} ; {}", ins.arg, l.name);
            }
            ArgKind::Addr => {
                let target = idx.filter(|&t| t < len).ok_or(ListingError::BadTarget {
                    addr,
                    target: ins.arg,
                })?;
                let _ = write!(out, " {}", ins.arg);
                let names: Vec<&str> = img
                    .labels
                    .iter()
                    .filter(|l| l.addr == target)
                    .map(|l| l.name.as_str())
                    .collect();
                if !names.is_empty() {
                    let _ = write!(out, " ; {}", names.join(" "));
                }
            }
        }
        let _ = out.write_char('\n');
    }
    Ok(())
}
