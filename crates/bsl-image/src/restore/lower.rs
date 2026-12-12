use super::cfg::{OP_LINE, ProcCfg};
use super::expr::{
    BUILTINS, OMITTED_DEFAULTS, OP_AND, OP_ARGC, OP_ASSIGN, OP_AWAIT, OP_BOOL, OP_CALL, OP_ENDLOOP,
    OP_ENDTRY, OP_GOTO, OP_INC, OP_ITER, OP_JMP, OP_JZ, OP_LEAVE, OP_LOOP, OP_MCALL, OP_MCALLF,
    OP_NEXT, OP_OR, OP_RESULT, OP_SETRES, OP_SLOT, OP_TRY,
};
use super::text::RAISE_METHOD;
use super::{Anchor, BinOp, Expr, HandlerTarget, LogicOp, OP_END, Role, Stmt, StmtKind, UnOp};
use crate::RestoreError;
use crate::image::Const;
use std::collections::BTreeMap;

pub(crate) type Lines = BTreeMap<Anchor, (u32, usize)>;

pub(crate) struct Checked {
    pub lines: Lines,
    pub consts: Vec<(Const, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Int(i64),
    Const(Const),
    Name(String),
    Proc(String),
    Var(String),
    Label(String),
    Sym(usize),
    Line(Anchor),
}

struct Loop {
    cont: usize,
    brk: usize,
    tries: usize,
}

struct Lowerer {
    out: Vec<(u16, Arg)>,
    syms: Vec<Option<usize>>,
    labels: BTreeMap<String, usize>,
    label_syms: BTreeMap<String, usize>,
    mentions: Vec<String>,
    texts: Vec<Const>,
    loops: Vec<Loop>,
    tries: usize,
    ret: usize,
}

pub(crate) fn check(cfg: &ProcCfg<'_>, body: &[Stmt]) -> Result<Checked, RestoreError> {
    let mut l = Lowerer {
        out: Vec::new(),
        syms: Vec::new(),
        labels: BTreeMap::new(),
        label_syms: BTreeMap::new(),
        mentions: Vec::new(),
        texts: Vec::new(),
        loops: Vec::new(),
        tries: 0,
        ret: 0,
    };
    l.ret = l.sym();
    l.block(body)?;
    l.def(l.ret);
    l.emit(OP_LINE, Arg::Line(Anchor::proc_end()));
    l.emit(OP_END, Arg::Int(0));
    let relower = |addr| RestoreError::Relower { addr };
    for (name, &s) in &l.label_syms {
        let pos = l.syms[s].ok_or(relower(cfg.end))?;
        if l.labels.get(name) != Some(&pos) {
            return Err(relower(cfg.end));
        }
    }
    let own: Vec<&str> = cfg.proc.labels.iter().map(|lb| lb.name.as_str()).collect();
    if l.mentions
        .iter()
        .map(String::as_str)
        .ne(own.iter().copied())
    {
        return Err(relower(cfg.start));
    }
    let orig = &cfg.img.cmd[cfg.start..=cfg.end];
    if orig.len() != l.out.len() {
        let k = orig
            .iter()
            .zip(&l.out)
            .position(|(i, o)| i.op != o.0)
            .unwrap_or(orig.len().min(l.out.len()));
        return Err(relower(cfg.start + k));
    }
    let img = cfg.img;
    let mut lines = Lines::new();
    for (k, (ins, (op, arg))) in orig.iter().zip(&l.out).enumerate() {
        let addr = cfg.start + k;
        let ok = ins.op == *op
            && match arg {
                Arg::Int(v) => ins.arg == *v,
                Arg::Const(c) => {
                    usize::try_from(ins.arg)
                        .ok()
                        .and_then(|i| img.consts.get(i))
                        == Some(c)
                }
                Arg::Name(s) => usize::try_from(ins.arg)
                    .ok()
                    .and_then(|i| img.consts.get(i))
                    .is_some_and(|c| matches!(c, Const::Str(n) if n == s)),
                Arg::Proc(s) => usize::try_from(ins.arg)
                    .ok()
                    .and_then(|i| img.procs.get(i))
                    .is_some_and(|p| p.name == *s),
                Arg::Var(s) => usize::try_from(ins.arg)
                    .ok()
                    .and_then(|i| img.module_vars.get(i))
                    .is_some_and(|v| v.name == *s),
                Arg::Label(s) => usize::try_from(ins.arg)
                    .ok()
                    .and_then(|i| cfg.proc.labels.get(i))
                    .is_some_and(|lb| lb.name == *s),
                Arg::Sym(s) => l.syms[*s].map(|p| p + cfg.start) == usize::try_from(ins.arg).ok(),
                Arg::Line(a) => match u32::try_from(ins.arg) {
                    Ok(line) => match lines.get(a) {
                        Some(&(seen, _)) if seen != line => {
                            return Err(RestoreError::Placement { addr });
                        }
                        Some(_) => true,
                        None => {
                            lines.insert(*a, (line, addr));
                            true
                        }
                    },
                    Err(_) => false,
                },
            };
        if !ok {
            return Err(relower(addr));
        }
    }
    for lb in &cfg.proc.labels {
        if l.labels.get(&lb.name).map(|p| p + cfg.start) != Some(lb.addr) {
            return Err(relower(lb.addr));
        }
    }
    let mut consts = Vec::with_capacity(l.texts.len());
    for c in l.texts {
        let k = l
            .out
            .iter()
            .position(|(_, a)| match a {
                Arg::Const(x) => *x == c,
                Arg::Name(n) => matches!(&c, Const::Str(s) if s == n),
                _ => false,
            })
            .ok_or(relower(cfg.end))?;
        consts.push((c, cfg.start + k));
    }
    Ok(Checked { lines, consts })
}

impl Lowerer {
    fn emit(&mut self, op: u16, arg: Arg) {
        match &arg {
            Arg::Const(c) => self.texts.push(c.clone()),
            Arg::Name(n) => self.texts.push(Const::Str(n.clone())),
            _ => {}
        }
        self.out.push((op, arg));
    }

    fn emit_named(&mut self, op: u16, name: &str) {
        self.out.push((op, Arg::Name(name.to_owned())));
    }

    fn named(&mut self, name: &str) {
        self.texts.push(Const::Str(name.to_owned()));
    }

    fn op(&mut self, op: u16) {
        self.emit(op, Arg::Int(0));
    }

    fn sym(&mut self) -> usize {
        self.syms.push(None);
        self.syms.len() - 1
    }

    fn def(&mut self, s: usize) {
        self.syms[s] = Some(self.out.len());
    }

    fn line(&mut self, a: Anchor) {
        self.emit(OP_LINE, Arg::Line(a));
    }

    fn mention(&mut self, name: &str) {
        if !self.mentions.iter().any(|m| m == name) {
            self.mentions.push(name.to_owned());
        }
    }

    fn label_sym(&mut self, name: &str) -> usize {
        if let Some(&s) = self.label_syms.get(name) {
            return s;
        }
        let s = self.sym();
        self.label_syms.insert(name.to_owned(), s);
        s
    }

    fn block(&mut self, body: &[Stmt]) -> Result<(), RestoreError> {
        body.iter().try_for_each(|s| self.stmt(s))
    }

    fn stmt(&mut self, s: &Stmt) -> Result<(), RestoreError> {
        let bad = RestoreError::Relower { addr: s.addr };
        let start = Anchor::of(s, Role::Start);
        let end = Anchor::of(s, Role::End);
        let cycle = Anchor::of(s, Role::Cycle);
        match &s.kind {
            StmtKind::Assign { place, value } => {
                self.line(start);
                self.expr(place);
                self.expr(value);
                self.op(OP_ASSIGN);
            }
            StmtKind::Call(e) => {
                self.line(start);
                match e {
                    Expr::Call { name, args } => {
                        self.args(args, true);
                        self.emit(OP_CALL, Arg::Proc(name.clone()));
                        if name != RAISE_METHOD {
                            self.line(Anchor::of(e, Role::Call));
                        }
                    }
                    Expr::MethodCall { obj, name, args } => {
                        self.expr(obj);
                        self.named(name);
                        self.args(args, true);
                        self.emit_named(OP_MCALL, name);
                        self.line(Anchor::of(e, Role::Call));
                    }
                    _ => return Err(bad),
                }
            }
            StmtKind::Return(v) => {
                self.line(start);
                if let Some(v) = v {
                    self.expr(v);
                    self.op(OP_SETRES);
                }
                self.leave(self.tries);
                self.emit(OP_JMP, Arg::Sym(self.ret));
            }
            StmtKind::Raise(v) => {
                self.line(start);
                if let Some(v) = v {
                    self.expr(v);
                }
                self.emit(47, Arg::Int(i64::from(v.is_some())));
            }
            StmtKind::Execute(v) => {
                self.line(start);
                self.expr(v);
                self.op(52);
            }
            StmtKind::Await(v) => {
                self.line(start);
                self.expr(v);
                self.op(OP_SETRES);
                self.op(OP_AWAIT);
            }
            StmtKind::Handler {
                add,
                event,
                handler,
            } => {
                let Expr::Prop { obj, name } = event else {
                    return Err(bad);
                };
                self.line(start);
                self.expr(obj);
                self.emit(4, Arg::Const(Const::Str(name.clone())));
                match handler {
                    HandlerTarget::Proc(proc_name) => {
                        self.emit(if *add { 123 } else { 125 }, Arg::Proc(proc_name.clone()));
                    }
                    HandlerTarget::Method {
                        obj: target,
                        name: method,
                    } => {
                        self.expr(target);
                        self.emit(4, Arg::Const(Const::Str(method.clone())));
                        self.op(if *add { 124 } else { 126 });
                    }
                }
            }
            StmtKind::If { branches, els, .. } => {
                let exit = self.sym();
                for (i, b) in branches.iter().enumerate() {
                    let next = self.sym();
                    self.line(if i == 0 {
                        start
                    } else {
                        Anchor::of(b, Role::ElseIf)
                    });
                    self.expr(&b.cond);
                    self.emit(OP_JZ, Arg::Sym(next));
                    self.block(&b.body)?;
                    self.emit(OP_JMP, Arg::Sym(exit));
                    self.def(next);
                }
                self.block(els)?;
                self.def(exit);
                self.line(end);
            }
            StmtKind::While { cond, body } => {
                let (head, exit) = (self.sym(), self.sym());
                self.def(head);
                self.line(start);
                self.expr(cond);
                self.line(cycle);
                self.emit(OP_JZ, Arg::Sym(exit));
                self.looped(head, exit, body)?;
                self.line(end);
                self.emit(OP_JMP, Arg::Sym(head));
                self.def(exit);
            }
            StmtKind::For {
                var,
                from,
                to,
                body,
            } => {
                let (head, cont, exit) = (self.sym(), self.sym(), self.sym());
                self.line(start);
                self.expr(var);
                self.expr(from);
                self.op(OP_ASSIGN);
                self.op(OP_LOOP);
                self.op(OP_SLOT);
                self.expr(to);
                self.op(OP_ASSIGN);
                self.def(head);
                self.line(cycle);
                self.op(OP_SLOT);
                self.expr(var);
                self.op(37);
                self.emit(OP_JZ, Arg::Sym(exit));
                self.looped(cont, exit, body)?;
                self.line(end);
                self.def(cont);
                self.expr(var);
                self.op(OP_INC);
                self.emit(OP_JMP, Arg::Sym(head));
                self.def(exit);
                self.emit(OP_ENDLOOP, Arg::Int(1));
            }
            StmtKind::ForEach {
                var,
                hidden,
                coll,
                body,
            } => {
                let (head, cont, exit) = (self.sym(), self.sym(), self.sym());
                let h = Expr::Local(*hidden);
                let undef = Expr::Lit(Const::Undefined);
                self.line(start);
                self.op(OP_LOOP);
                self.op(OP_SLOT);
                self.expr(coll);
                self.op(OP_ITER);
                self.op(OP_ASSIGN);
                self.def(head);
                self.line(cycle);
                self.expr(&h);
                self.op(OP_SLOT);
                self.op(OP_ASSIGN);
                self.expr(&h);
                self.op(OP_NEXT);
                self.emit(OP_JZ, Arg::Sym(exit));
                self.assign(var, &h);
                self.assign(&h, &undef);
                self.looped(cont, exit, body)?;
                self.line(end);
                self.def(cont);
                self.emit(OP_JMP, Arg::Sym(head));
                self.def(exit);
                self.emit(OP_ENDLOOP, Arg::Int(1));
                self.assign(&h, &undef);
                self.assign(&h, &undef);
            }
            StmtKind::Try { body, handler } => {
                let (h, after) = (self.sym(), self.sym());
                self.emit(OP_TRY, Arg::Sym(h));
                self.tries += 1;
                let r = self.block(body);
                self.tries -= 1;
                r?;
                self.line(end);
                self.emit(OP_LEAVE, Arg::Int(1));
                self.emit(OP_JMP, Arg::Sym(after));
                self.def(h);
                self.block(handler)?;
                self.line(end);
                self.op(OP_ENDTRY);
                self.def(after);
            }
            StmtKind::Break | StmtKind::Continue => {
                let lp = self.loops.last().ok_or(bad)?;
                let (n, t) = (
                    self.tries - lp.tries,
                    if s.kind == StmtKind::Break {
                        lp.brk
                    } else {
                        lp.cont
                    },
                );
                self.line(start);
                if n > 0 {
                    self.leave(n);
                }
                self.emit(OP_JMP, Arg::Sym(t));
            }
            StmtKind::Goto(name) => {
                self.line(start);
                self.mention(name);
                self.emit(OP_GOTO, Arg::Label(name.clone()));
            }
            StmtKind::Label(name) => {
                self.mention(name);
                let s = self.label_sym(name);
                self.def(s);
                self.labels.insert(name.clone(), self.out.len());
            }
            StmtKind::Jump { label, cond } => {
                self.mention(label);
                self.line(start);
                match cond {
                    Some(c) => {
                        let exit = self.sym();
                        self.expr(c);
                        self.op(29);
                        self.emit(OP_JZ, Arg::Sym(exit));
                        self.line(start);
                        self.emit(OP_GOTO, Arg::Label(label.clone()));
                        self.emit(OP_JMP, Arg::Sym(exit));
                        self.def(exit);
                        self.line(start);
                    }
                    None => self.emit(OP_GOTO, Arg::Label(label.clone())),
                }
            }
        }
        Ok(())
    }

    fn looped(&mut self, cont: usize, brk: usize, body: &[Stmt]) -> Result<(), RestoreError> {
        self.loops.push(Loop {
            cont,
            brk,
            tries: self.tries,
        });
        let r = self.block(body);
        self.loops.pop();
        r
    }

    fn leave(&mut self, n: usize) {
        self.emit(OP_LEAVE, Arg::Int(i64::try_from(n).unwrap_or(i64::MAX)));
    }

    fn assign(&mut self, place: &Expr, value: &Expr) {
        self.expr(place);
        self.expr(value);
        self.op(OP_ASSIGN);
    }

    fn args(&mut self, args: &[Expr], argc: bool) {
        for a in args {
            self.expr(a);
        }
        if argc {
            self.emit(
                OP_ARGC,
                Arg::Int(i64::try_from(args.len()).unwrap_or(i64::MAX)),
            );
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Lit(c) => match c {
                Const::Bool(false) => self.op(6),
                Const::Bool(true) => self.op(7),
                Const::Undefined => self.op(8),
                Const::Null => self.op(9),
                _ => self.emit(4, Arg::Const(c.clone())),
            },
            Expr::Missing => self.op(10),
            Expr::Local(k) => self.emit(3, Arg::Int(i64::try_from(*k).unwrap_or(i64::MAX))),
            Expr::Global(n) => self.emit(2, Arg::Var(n.clone())),
            Expr::Prop { obj, name } => {
                self.expr(obj);
                self.emit(12, Arg::Name(name.clone()));
            }
            Expr::Index { obj, index } => {
                self.expr(obj);
                self.expr(index);
                self.op(13);
            }
            Expr::Call { name, args } => {
                self.args(args, true);
                self.emit(OP_CALL, Arg::Proc(name.clone()));
                self.op(OP_RESULT);
                self.line(Anchor::of(e, Role::Call));
            }
            Expr::MethodCall { obj, name, args } => {
                self.expr(obj);
                self.named(name);
                self.args(args, true);
                self.emit_named(OP_MCALLF, name);
                self.op(OP_RESULT);
                self.line(Anchor::of(e, Role::Call));
            }
            Expr::Builtin { code, args, .. } => {
                let arity = BUILTINS.iter().find(|b| b.0 == *code).and_then(|b| b.2);
                self.args(args, arity.is_none());
                if let Some(&(_, default)) = OMITTED_DEFAULTS.iter().find(|d| d.0 == *code)
                    && arity == Some(args.len() + 1)
                {
                    self.emit(4, Arg::Const(Const::Num(default.to_owned())));
                }
                self.op(*code);
            }
            Expr::New { type_name, args } => {
                self.args(args, true);
                self.emit(51, Arg::Name(type_name.clone()));
            }
            Expr::NewDyn { type_expr, params } => {
                self.expr(type_expr);
                match params {
                    Some(p) => self.expr(p),
                    None => self.op(8),
                }
                self.op(111);
            }
            Expr::Unary { op, operand } => {
                self.expr(operand);
                self.op(match op {
                    UnOp::Neg => 23,
                    UnOp::Not => 29,
                });
            }
            Expr::Binary { op, lhs, rhs } => {
                self.expr(lhs);
                self.expr(rhs);
                self.op(match op {
                    BinOp::Add => 24,
                    BinOp::Sub => 25,
                    BinOp::Mul => 26,
                    BinOp::Div => 27,
                    BinOp::Mod => 28,
                    BinOp::Eq => 33,
                    BinOp::Ne => 34,
                    BinOp::Gt => 35,
                    BinOp::Lt => 36,
                    BinOp::Ge => 37,
                    BinOp::Le => 38,
                });
            }
            Expr::Logic { op, lhs, rhs } => {
                let t = self.sym();
                self.expr(lhs);
                let code = match op {
                    LogicOp::And => OP_AND,
                    LogicOp::Or => OP_OR,
                };
                self.emit(code, Arg::Sym(t));
                self.expr(rhs);
                self.op(OP_BOOL);
                self.def(t);
            }
            Expr::Cond { cond, then, els } => {
                let (e, j) = (self.sym(), self.sym());
                self.expr(cond);
                self.emit(OP_JZ, Arg::Sym(e));
                self.expr(then);
                self.emit(OP_JMP, Arg::Sym(j));
                self.def(e);
                self.expr(els);
                self.def(j);
            }
            Expr::Await(v) => {
                self.expr(v);
                self.op(OP_SETRES);
                self.op(OP_AWAIT);
                self.op(OP_RESULT);
            }
            Expr::Slot => self.op(OP_SLOT),
            Expr::Iter(v) => {
                self.expr(v);
                self.op(OP_ITER);
            }
            Expr::Next(v) => {
                self.expr(v);
                self.op(OP_NEXT);
            }
        }
    }
}
