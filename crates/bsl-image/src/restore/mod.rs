mod cfg;
mod expr;
mod lower;
mod print;
mod structure;
mod text;

use crate::RestoreError;
use crate::image::{Const, ModuleImage};
use std::collections::HashSet;

const OP_END: u16 = 22;
pub(crate) const MAX_LINE: u32 = i32::MAX as u32;
const MODULE_VAR_GLOBAL: i64 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Gt,
    Lt,
    Ge,
    Le,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogicOp {
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Expr {
    Lit(Const),
    Missing,
    Local(usize),
    Global(String),
    Prop {
        obj: Box<Expr>,
        name: String,
    },
    Index {
        obj: Box<Expr>,
        index: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    MethodCall {
        obj: Box<Expr>,
        name: String,
        args: Vec<Expr>,
    },
    Builtin {
        code: u16,
        name: &'static str,
        args: Vec<Expr>,
    },
    New {
        type_name: String,
        args: Vec<Expr>,
    },
    NewDyn {
        type_expr: Box<Expr>,
        params: Option<Box<Expr>>,
    },
    Unary {
        op: UnOp,
        operand: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Logic {
        op: LogicOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Cond {
        cond: Box<Expr>,
        then: Box<Expr>,
        els: Box<Expr>,
    },
    Await(Box<Expr>),
    Slot,
    Iter(Box<Expr>),
    Next(Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Branch {
    pub addr: usize,
    pub cond: Expr,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HandlerTarget {
    Proc(String),
    Method { obj: Expr, name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StmtKind {
    Assign {
        place: Expr,
        value: Expr,
    },
    Call(Expr),
    Return(Option<Expr>),
    Raise(Option<Expr>),
    Execute(Expr),
    Await(Expr),
    Handler {
        add: bool,
        event: Expr,
        handler: HandlerTarget,
    },
    If {
        branches: Vec<Branch>,
        els: Vec<Stmt>,
        end: usize,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    For {
        var: Expr,
        from: Expr,
        to: Expr,
        body: Vec<Stmt>,
    },
    ForEach {
        var: Expr,
        hidden: usize,
        coll: Expr,
        body: Vec<Stmt>,
    },
    Try {
        body: Vec<Stmt>,
        handler: Vec<Stmt>,
    },
    Break,
    Continue,
    Goto(String),
    Label(String),
    Jump {
        label: String,
        cond: Option<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stmt {
    pub addr: usize,
    pub kind: StmtKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Role {
    Start,
    Cycle,
    End,
    ElseIf,
    Call,
    ProcEnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Anchor {
    node: usize,
    role: Role,
}

impl Anchor {
    pub(crate) fn of<T>(node: &T, role: Role) -> Self {
        Anchor {
            node: std::ptr::from_ref(node).addr(),
            role,
        }
    }

    pub(crate) fn proc_end() -> Self {
        Anchor {
            node: 0,
            role: Role::ProcEnd,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProcStats {
    pub fallback_jumps: usize,
}

impl std::ops::AddAssign for ProcStats {
    fn add_assign(&mut self, rhs: Self) {
        self.fallback_jumps += rhs.fallback_jumps;
    }
}

pub fn restore_proc(img: &ModuleImage, index: usize) -> Result<String, RestoreError> {
    restore_proc_with_stats(img, index).map(|(text, _)| text + "\n")
}

pub fn restore_proc_with_stats(
    img: &ModuleImage,
    index: usize,
) -> Result<(String, ProcStats), RestoreError> {
    check_image(img)?;
    proc_text(img, index).map(|(text, stats, _)| (text, stats))
}

fn check_image(img: &ModuleImage) -> Result<(), RestoreError> {
    crate::listing::validate(img)?;
    for (addr, ins) in img.cmd.iter().enumerate() {
        let line = crate::op_info(ins.op).is_some_and(|i| i.arg == crate::ArgKind::Line);
        if line && u32::try_from(ins.arg).is_ok_and(|l| l > MAX_LINE) {
            return Err(RestoreError::Unrepresentable {
                addr,
                what: "line number",
            });
        }
    }
    Ok(())
}

type ProcText = (String, ProcStats, Vec<(Const, usize)>);

fn proc_text(img: &ModuleImage, index: usize) -> Result<ProcText, RestoreError> {
    let cfg = cfg::ProcCfg::new(img, index)?;
    let (body, fallback_jumps) = structure::proc_body(&cfg)?;
    let lower::Checked {
        lines: wanted,
        consts,
    } = lower::check(&cfg, &body)?;
    let segs = text::proc_segments(cfg.proc, &body)?;
    let (text, actual) = print::layout(&segs.segs, &wanted, print::start_of(img, index)?)?;
    for (anchor, &(line, addr)) in &wanted {
        if actual.get(anchor) != Some(&line) {
            return Err(RestoreError::Placement { addr });
        }
    }
    if actual.keys().any(|a| !wanted.contains_key(a)) {
        return Err(RestoreError::Placement { addr: cfg.start });
    }
    Ok((text, ProcStats { fallback_jumps }, consts))
}

pub fn restore(img: &ModuleImage) -> Result<String, RestoreError> {
    restore_with_stats(img).map(|(text, _)| text)
}

pub fn restore_with_stats(img: &ModuleImage) -> Result<(String, ProcStats), RestoreError> {
    check_image(img)?;
    if img.module_vars.iter().any(|v| v.flags != MODULE_VAR_GLOBAL) {
        return Err(RestoreError::Unsupported {
            what: "module variable",
        });
    }
    let mut text = String::new();
    let mut stats = ProcStats::default();
    let mut seen: HashSet<Const> = HashSet::new();
    for i in code_order(img)? {
        let (t, s, consts) = proc_text(img, i)?;
        text.push_str(&t);
        stats += s;
        for (c, addr) in consts {
            if !seen.contains(&c) {
                if img.consts.get(seen.len()) != Some(&c) {
                    return Err(RestoreError::ConstOrder { addr });
                }
                seen.insert(c);
            }
        }
    }
    if seen.len() != img.consts.len() {
        return Err(RestoreError::ConstOrder {
            addr: img.cmd.len().saturating_sub(1),
        });
    }
    if !text.is_empty() {
        text.push('\n');
    }
    Ok((text, stats))
}

fn code_order(img: &ModuleImage) -> Result<Vec<usize>, RestoreError> {
    let mut order: Vec<usize> = (0..img.procs.len())
        .filter(|&i| !img.procs[i].external)
        .collect();
    order.sort_by_key(|&i| img.procs[i].start);
    let mut next = 0;
    for &i in &order {
        if img.procs[i].start != next {
            return Err(RestoreError::Unsupported {
                what: "instructions outside procedures",
            });
        }
        next = img.cmd[next..]
            .iter()
            .position(|i| i.op == OP_END)
            .map(|k| next + k + 1)
            .ok_or(RestoreError::Unsupported {
                what: "procedure without end",
            })?;
    }
    if let Some(e) = img.entry {
        if e != next || img.cmd.get(e).is_none_or(|i| i.op != OP_END) {
            return Err(RestoreError::Unsupported {
                what: "module body",
            });
        }
        next += 1;
    }
    if img.cmd.len() != next + 1 || img.cmd[next].op != OP_END {
        return Err(RestoreError::Unsupported {
            what: "instructions outside procedures",
        });
    }
    Ok(order)
}
