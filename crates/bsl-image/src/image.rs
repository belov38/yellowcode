use crate::ImageError;
use brace::Node;

const NO_ENTRY: u64 = 4_294_967_295;

const PROC_FUNC: i64 = 1;
const PROC_ASYNC: i64 = 2;
const PROC_EXPORT: i64 = 16;
const PROC_EXTERNAL: i64 = 32;
const VAR_BY_VAL: i64 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instr {
    pub op: u16,
    pub arg: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Const {
    Str(String),
    Num(String),
    Date(String),
    Bool(bool),
    Undefined,
    Null,
    Other(Node),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VarDecl {
    pub name: String,
    pub flags: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    pub name: String,
    pub addr: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Annotation {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamImage {
    pub name: String,
    pub by_val: bool,
    pub default: Option<Const>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcImage {
    pub name: String,
    pub is_func: bool,
    pub export: bool,
    pub is_async: bool,
    pub value_used: bool,
    pub external: bool,
    pub flags: i64,
    pub param_count: usize,
    pub params: Vec<ParamImage>,
    pub start: usize,
    pub locals: Vec<VarDecl>,
    pub labels: Vec<Label>,
    pub annotations: Vec<Annotation>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleImage {
    pub cmd: Vec<Instr>,
    pub entry: Option<usize>,
    pub consts: Vec<Const>,
    pub module_vars: Vec<VarDecl>,
    pub procs: Vec<ProcImage>,
    pub labels: Vec<Label>,
}

fn err(name: &'static str, what: impl Into<String>) -> ImageError {
    ImageError::Section {
        name,
        what: what.into(),
    }
}

fn int(name: &'static str, n: &Node, role: &str) -> Result<i64, ImageError> {
    n.as_atom()
        .and_then(|a| a.parse::<i64>().ok())
        .ok_or_else(|| err(name, format!("{role}: integer expected")))
}

fn index(name: &'static str, n: &Node, role: &str) -> Result<usize, ImageError> {
    usize::try_from(int(name, n, role)?).map_err(|_| err(name, format!("{role}: negative")))
}

fn text<'a>(name: &'static str, n: &'a Node, role: &str) -> Result<&'a str, ImageError> {
    n.as_str()
        .ok_or_else(|| err(name, format!("{role}: string expected")))
}

fn list<'a>(name: &'static str, n: &'a Node, role: &str) -> Result<&'a [Node], ImageError> {
    n.as_list()
        .ok_or_else(|| err(name, format!("{role}: list expected")))
}

fn counted<'a>(name: &'static str, n: &'a Node, skip: usize) -> Result<&'a [Node], ImageError> {
    let items = list(name, n, "section")?;
    let count = items.get(1).ok_or_else(|| err(name, "no count"))?;
    index(name, count, "count")?;
    let body = items
        .get(2 + skip..)
        .ok_or_else(|| err(name, "truncated header"))?;
    Ok(body)
}

fn parse_cmd(n: &Node) -> Result<(Vec<Instr>, Option<usize>), ImageError> {
    const NAME: &str = "Cmd";
    let items = list(NAME, n, "section")?;
    let count = index(
        NAME,
        items.get(1).ok_or_else(|| err(NAME, "no count"))?,
        "count",
    )?;
    let entry = items.get(2).ok_or_else(|| err(NAME, "no entry"))?;
    let entry = entry
        .as_atom()
        .and_then(|a| a.parse::<u64>().ok())
        .ok_or_else(|| err(NAME, "entry: integer expected"))?;
    let entry = if entry == NO_ENTRY {
        None
    } else {
        Some(usize::try_from(entry).map_err(|_| err(NAME, "entry out of range"))?)
    };
    let body = &items[3..];
    let mut cmd = Vec::with_capacity(count.min(body.len()));
    for i in body {
        let pair = list(NAME, i, "instruction")?;
        let [op, arg] = pair else {
            return Err(err(NAME, "instruction is not a pair"));
        };
        let op = u16::try_from(int(NAME, op, "op")?).map_err(|_| err(NAME, "op out of range"))?;
        cmd.push(Instr {
            op,
            arg: int(NAME, arg, "arg")?,
        });
    }
    Ok((cmd, entry))
}

fn parse_const(name: &'static str, n: &Node) -> Result<Const, ImageError> {
    let items = list(name, n, "constant")?;
    let tag = items.first().and_then(Node::as_str);
    let value = items.get(1);
    Ok(match (tag, items.len(), value) {
        (Some("S"), 2, Some(Node::Str(s))) => Const::Str(s.clone()),
        (Some("N"), 2, Some(Node::Atom(a))) if !a.is_empty() => Const::Num(a.clone()),
        (Some("D"), 2, Some(Node::Atom(a))) if !a.is_empty() => Const::Date(a.clone()),
        (Some("B"), 2, Some(Node::Atom(a))) if a == "0" || a == "1" => Const::Bool(a == "1"),
        (Some("U"), 1, _) => Const::Undefined,
        (Some("L"), 1, _) => Const::Null,
        (Some("S" | "N" | "D" | "B" | "U" | "L"), _, _) => {
            return Err(err(name, "malformed typed constant"));
        }
        (Some(_), _, _) => Const::Other(n.clone()),
        _ => return Err(err(name, "constant without a type tag")),
    })
}

fn parse_consts(n: &Node) -> Result<Vec<Const>, ImageError> {
    counted("Const", n, 0)?
        .iter()
        .map(|c| parse_const("Const", c))
        .collect()
}

fn parse_vars(n: &Node) -> Result<Vec<VarDecl>, ImageError> {
    const NAME: &str = "Var";
    counted(NAME, n, 0)?
        .iter()
        .map(|v| {
            let f = list(NAME, v, "variable")?;
            let (Some(name), Some(flags)) = (f.first(), f.get(1)) else {
                return Err(err(NAME, "variable needs a name and flags"));
            };
            Ok(VarDecl {
                name: text(NAME, name, "name")?.to_owned(),
                flags: int(NAME, flags, "flags")?,
            })
        })
        .collect()
}

fn parse_labels(n: &Node) -> Result<Vec<Label>, ImageError> {
    const NAME: &str = "Lbl";
    counted(NAME, n, 0)?
        .iter()
        .map(|l| {
            let f = list(NAME, l, "label")?;
            let [name, addr] = f else {
                return Err(err(NAME, "label is not a pair"));
            };
            Ok(Label {
                name: text(NAME, name, "name")?.to_owned(),
                addr: index(NAME, addr, "addr")?,
            })
        })
        .collect()
}

fn parse_annotations(n: &Node) -> Result<Vec<Annotation>, ImageError> {
    const NAME: &str = "Annot";
    counted(NAME, n, 0)?
        .iter()
        .map(|a| {
            let f = list(NAME, a, "annotation")?;
            let [name, attrs] = f else {
                return Err(err(
                    NAME,
                    "annotation is not a name and an attribute section",
                ));
            };
            if section_name(attrs) != Some("AnnotAttr") {
                return Err(err(NAME, "AnnotAttr expected"));
            }
            let [attr] = counted("AnnotAttr", attrs, 0)? else {
                return Err(err("AnnotAttr", "exactly one attribute expected"));
            };
            let [pname, value] = list("AnnotAttr", attr, "attribute")? else {
                return Err(err("AnnotAttr", "attribute is not a name and a value"));
            };
            if text("AnnotAttr", pname, "name")? != "value" {
                return Err(err("AnnotAttr", "attribute name `value` expected"));
            }
            let Const::Str(value) = parse_const("AnnotAttr", value)? else {
                return Err(err("AnnotAttr", "string value expected"));
            };
            Ok(Annotation {
                name: text(NAME, name, "name")?.to_owned(),
                value,
            })
        })
        .collect()
}

fn section_name(n: &Node) -> Option<&str> {
    n.as_list()?.first()?.as_str()
}

fn parse_proc(n: &Node) -> Result<ProcImage, ImageError> {
    const NAME: &str = "Proc";
    let f = list(NAME, n, "procedure")?;
    let [name, flags, nparams, start, sections @ ..] = f else {
        return Err(err(NAME, "procedure header is too short"));
    };
    let name = text(NAME, name, "name")?.to_owned();
    let flags = int(NAME, flags, "flags")?;
    let nparams = index(NAME, nparams, "parameter count")?;
    let start = index(NAME, start, "start")?;
    let (mut vars, mut defaults, mut labels, mut annots) = (None, None, None, None);
    for s in sections {
        let slot = match section_name(s) {
            Some("Var") => &mut vars,
            Some("DefPrm") => &mut defaults,
            Some("Lbl") => &mut labels,
            Some("Annot") => &mut annots,
            _ => return Err(err(NAME, format!("{name}: unknown nested section"))),
        };
        if slot.replace(s).is_some() {
            return Err(err(NAME, format!("{name}: repeated nested section")));
        }
    }
    let vars = vars.map(parse_vars).transpose()?.unwrap_or_default();
    let defaults = match defaults {
        Some(d) => counted("DefPrm", d, 0)?
            .iter()
            .map(|c| match c.as_list() {
                Some([Node::Str(a)]) if a.is_empty() => Ok(None),
                _ => parse_const("DefPrm", c).map(Some),
            })
            .collect::<Result<Vec<_>, _>>()?,
        None => Vec::new(),
    };
    let external = flags & PROC_EXTERNAL != 0;
    let nparams_checked = if external { 0 } else { nparams };
    if vars.len() < nparams_checked {
        return Err(err(
            NAME,
            format!("{name}: {nparams} parameters, {} variables", vars.len()),
        ));
    }
    if defaults.len() != nparams_checked {
        return Err(err(
            NAME,
            format!("{name}: {nparams} parameters, {} defaults", defaults.len()),
        ));
    }
    let mut vars = vars.into_iter();
    let params = vars
        .by_ref()
        .take(nparams_checked)
        .zip(defaults)
        .map(|(v, default)| ParamImage {
            by_val: v.flags & VAR_BY_VAL != 0,
            name: v.name,
            default,
        })
        .collect();
    Ok(ProcImage {
        is_func: !external && flags & PROC_FUNC != 0,
        export: flags & PROC_EXPORT != 0,
        is_async: !external && flags & PROC_ASYNC != 0,
        value_used: external && flags & PROC_FUNC != 0,
        external,
        param_count: nparams,
        name,
        flags,
        params,
        start,
        locals: vars.collect(),
        labels: labels.map(parse_labels).transpose()?.unwrap_or_default(),
        annotations: annots
            .map(parse_annotations)
            .transpose()?
            .unwrap_or_default(),
    })
}

fn parse_procs(n: &Node) -> Result<Vec<ProcImage>, ImageError> {
    counted("Proc", n, 0)?.iter().map(parse_proc).collect()
}

pub fn parse_image(bytes: &[u8]) -> Result<ModuleImage, ImageError> {
    const NAME: &str = "image";
    let decoded;
    let bytes = if bytes.starts_with(&crate::scsu::SIGNATURE) {
        decoded = crate::scsu::decode(bytes).map_err(|e| err(NAME, e))?;
        decoded.as_bytes()
    } else {
        bytes
    };
    let root = brace::parse_bytes(bytes)?;
    let items = list(NAME, &root, "frame")?;
    let (version, sections) = items
        .split_first()
        .ok_or_else(|| err(NAME, "empty frame"))?;
    if version.as_atom() != Some("1") {
        return Err(err(NAME, "unsupported image version"));
    }
    let mut cmd = None;
    let mut image = ModuleImage {
        cmd: Vec::new(),
        entry: None,
        consts: Vec::new(),
        module_vars: Vec::new(),
        procs: Vec::new(),
        labels: Vec::new(),
    };
    let mut seen: Vec<&str> = Vec::new();
    for s in sections {
        let name = section_name(s).ok_or_else(|| err(NAME, "section without a name"))?;
        if seen.contains(&name) {
            return Err(err(NAME, format!("repeated section {name}")));
        }
        seen.push(name);
        let is = |known: &str| name.eq_ignore_ascii_case(known);
        if is("Cmd") {
            cmd = Some(parse_cmd(s)?);
        } else if is("Const") {
            image.consts = parse_consts(s)?;
        } else if is("Var") {
            image.module_vars = parse_vars(s)?;
        } else if is("Proc") {
            image.procs = parse_procs(s)?;
        } else if is("Lbl") {
            image.labels = parse_labels(s)?;
        }
    }
    let (instrs, entry) = cmd.ok_or_else(|| err(NAME, "no Cmd section"))?;
    image.cmd = instrs;
    image.entry = entry;
    let proc_labels: Vec<Label> = image
        .procs
        .iter()
        .flat_map(|p| p.labels.iter().cloned())
        .collect();
    image.labels.extend(proc_labels);
    Ok(image)
}
