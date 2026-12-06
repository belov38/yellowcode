use super::cfg::{OP_LINE, ProcCfg};
use super::expr::{
    Eval, OP_ENDLOOP, OP_ENDTRY, OP_GOTO, OP_INC, OP_JMP, OP_LEAVE, OP_LOOP, OP_TRY, Stop,
};
use super::{BinOp, Branch, Expr, Stmt, StmtKind};
use crate::RestoreError;
use crate::image::Const;
use crate::ops::op_info;
use std::collections::{BTreeMap, BTreeSet};

struct Loop {
    cont: usize,
    brk: usize,
    tries: usize,
}

struct Structurer<'c, 'a> {
    cfg: &'c ProcCfg<'a>,
    pc: usize,
    loops: Vec<Loop>,
    tries: usize,
    labels: BTreeMap<usize, Vec<String>>,
    emitted: BTreeSet<String>,
    wanted: BTreeMap<usize, String>,
    fallbacks: usize,
}

pub(crate) fn proc_body(cfg: &ProcCfg<'_>) -> Result<(Vec<Stmt>, usize), RestoreError> {
    let mut labels: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for l in &cfg.proc.labels {
        labels.entry(l.addr).or_default().push(l.name.clone());
    }
    for _ in 0..3 {
        let mut s = Structurer {
            cfg,
            pc: cfg.start,
            loops: Vec::new(),
            tries: 0,
            labels: labels.clone(),
            emitted: BTreeSet::new(),
            wanted: BTreeMap::new(),
            fallbacks: 0,
        };
        let body = s.block(cfg.end)?;
        let missing: Vec<(usize, String)> = s
            .wanted
            .iter()
            .filter(|(a, n)| !labels.get(a).is_some_and(|v| v.contains(n)))
            .map(|(a, n)| (*a, n.clone()))
            .collect();
        if missing.is_empty() {
            for (addr, names) in &labels {
                if names.iter().any(|n| !s.emitted.contains(n)) {
                    return Err(RestoreError::ControlFlow {
                        addr: *addr,
                        op: "label inside a statement",
                    });
                }
            }
            return Ok((body, s.fallbacks));
        }
        for (a, n) in missing {
            labels.entry(a).or_default().push(n);
        }
    }
    Err(RestoreError::ControlFlow {
        addr: cfg.start,
        op: "fallback labels",
    })
}

impl Structurer<'_, '_> {
    fn block(&mut self, stop: usize) -> Result<Vec<Stmt>, RestoreError> {
        let mut out = Vec::new();
        let mut seg = self.pc;
        loop {
            self.labels_at(self.pc, &mut out);
            if self.pc >= stop {
                break;
            }
            if self.cfg.img.cmd[self.pc].op == OP_LINE {
                self.pc += 1;
                continue;
            }
            self.stmt(stop, seg, &mut out)?;
            seg = self.pc;
        }
        if self.pc != stop {
            return Err(self.flow(stop, "block end"));
        }
        Ok(out)
    }

    fn labels_at(&mut self, addr: usize, out: &mut Vec<Stmt>) {
        if let Some(names) = self.labels.get(&addr) {
            for n in names {
                if self.emitted.insert(n.clone()) {
                    out.push(Stmt {
                        addr,
                        kind: StmtKind::Label(n.clone()),
                    });
                }
            }
        }
    }

    fn stmt(&mut self, stop: usize, seg: usize, out: &mut Vec<Stmt>) -> Result<(), RestoreError> {
        let addr = self.pc;
        let ins = self.cfg.img.cmd[addr];
        let kind = match ins.op {
            OP_TRY => self.try_stmt(addr, stop)?,
            OP_GOTO => {
                let k = usize::try_from(ins.arg)
                    .ok()
                    .filter(|&k| k < self.cfg.proc.labels.len())
                    .ok_or_else(|| self.cfg.bad(addr, crate::ArgKind::Label, ins.arg))?;
                self.pc += 1;
                StmtKind::Goto(self.cfg.proc.labels[k].name.clone())
            }
            OP_LOOP => self.for_each(addr, stop)?,
            OP_JMP => self.jump(addr)?,
            OP_LEAVE => self.leave(addr, None)?,
            _ => {
                let mut ev = Eval::new(self.cfg, addr, stop, false);
                let r = ev.run()?;
                self.pc = ev.pc;
                match r {
                    Stop::Stmt(kind) => {
                        if let StmtKind::Assign { place, value } = &kind
                            && self.cfg.op(self.pc) == Some(OP_LOOP)
                            && let Some(kind) = self.for_loop(place, value, stop)?
                        {
                            kind
                        } else {
                            kind
                        }
                    }
                    Stop::Setres(v) => self.leave(self.pc, Some(v))?,
                    Stop::Cond(c) => self.cond(c, seg, addr, stop)?,
                    Stop::End => {
                        return Err(RestoreError::Stack {
                            addr: stop,
                            what: "values left at the end of the block",
                        });
                    }
                    Stop::Control => {
                        if self.pc != addr || !ev.stack.is_empty() {
                            return Err(RestoreError::Stack {
                                addr: self.pc,
                                what: "values left under a statement",
                            });
                        }
                        let op = op_info(ins.op).map_or("?", |i| i.name);
                        return Err(RestoreError::ControlFlow { addr, op });
                    }
                }
            }
        };
        out.push(Stmt { addr, kind });
        Ok(())
    }

    fn leave(&mut self, at: usize, value: Option<Expr>) -> Result<StmtKind, RestoreError> {
        let n = usize::try_from(self.cfg.img.cmd[at].arg).ok();
        let jmp = at + 1;
        if jmp > self.cfg.end || self.cfg.op(jmp) != Some(OP_JMP) {
            return Err(self.flow(at, "leave"));
        }
        let t = self.cfg.target(jmp)?;
        let kind = if let (None, Some(lp)) = (&value, self.loops.last())
            && n.is_some_and(|n| n > 0 && self.tries.checked_sub(lp.tries) == Some(n))
            && (t == lp.brk || t == lp.cont)
        {
            if t == lp.brk {
                StmtKind::Break
            } else {
                StmtKind::Continue
            }
        } else if self.cfg.returns_to_end(t) && n == Some(self.tries) {
            StmtKind::Return(value)
        } else {
            return Err(self.flow(at, "leave"));
        };
        self.pc = jmp + 1;
        Ok(kind)
    }

    fn jump(&mut self, at: usize) -> Result<StmtKind, RestoreError> {
        let t = self.cfg.target(at)?;
        self.pc = at + 1;
        if let Some(lp) = self.loops.last()
            && lp.tries == self.tries
        {
            if t == lp.brk {
                return Ok(StmtKind::Break);
            }
            if t == lp.cont {
                return Ok(StmtKind::Continue);
            }
        }
        Ok(self.fallback(t, None))
    }

    fn fallback(&mut self, target: usize, cond: Option<Expr>) -> StmtKind {
        self.fallbacks += 1;
        let label = self.made_up_label(target);
        StmtKind::Jump { label, cond }
    }

    fn made_up_label(&mut self, target: usize) -> String {
        if let Some(n) = self.wanted.get(&target) {
            return n.clone();
        }
        let mut name = format!("~Адрес{target}");
        while self
            .cfg
            .proc
            .labels
            .iter()
            .any(|l| l.name.to_lowercase() == name.to_lowercase())
        {
            name.push('_');
        }
        self.wanted.insert(target, name.clone());
        name
    }

    fn cond(
        &mut self,
        c: Expr,
        seg: usize,
        first: usize,
        stop: usize,
    ) -> Result<StmtKind, RestoreError> {
        let jz = self.pc;
        let e = self.cfg.target(jz)?;
        let back = (e > jz + 1 && e <= stop && self.cfg.op(e - 1) == Some(OP_JMP))
            .then(|| self.cfg.target(e - 1))
            .transpose()?;
        match back {
            Some(j) if (seg..=first).contains(&j) => {
                self.loops.push(Loop {
                    cont: j,
                    brk: e,
                    tries: self.tries,
                });
                self.pc = jz + 1;
                let body = self.block(e - 1);
                self.loops.pop();
                let body = body?;
                self.pc = e;
                Ok(StmtKind::While { cond: c, body })
            }
            Some(end) if end >= e && end <= stop => self.if_stmt(c, first, e, end),
            _ => {
                self.pc = jz + 1;
                Ok(self.fallback(e, Some(c)))
            }
        }
    }

    fn if_stmt(
        &mut self,
        cond: Expr,
        first: usize,
        e: usize,
        end: usize,
    ) -> Result<StmtKind, RestoreError> {
        self.pc += 1;
        let body = self.block(e - 1)?;
        self.pc = e;
        let mut branches = vec![Branch {
            addr: first,
            cond,
            body,
        }];
        let mut els = if e == end {
            Vec::new()
        } else {
            self.block(end)?
        };
        if let [
            Stmt {
                kind: StmtKind::If { end: inner_end, .. },
                ..
            },
        ] = els.as_slice()
            && *inner_end == end
            && let Some(Stmt {
                kind:
                    StmtKind::If {
                        branches: inner,
                        els: inner_els,
                        ..
                    },
                ..
            }) = els.pop()
        {
            branches.extend(inner);
            els = inner_els;
        }
        Ok(StmtKind::If { branches, els, end })
    }

    fn for_loop(
        &mut self,
        var: &Expr,
        from: &Expr,
        stop: usize,
    ) -> Result<Option<StmtKind>, RestoreError> {
        let at = self.pc;
        if !matches!(var, Expr::Local(_) | Expr::Global(_)) {
            return Ok(None);
        }
        let Some(Stop::Stmt(StmtKind::Assign {
            place: Expr::Slot,
            value: to,
        })) = self.header_stmt(at + 1, stop)?
        else {
            return Err(self.flow(at, "loop"));
        };
        if matches!(to, Expr::Iter(_)) {
            self.pc = at;
            return Ok(None);
        }
        let head = self.pc;
        let mut ev = Eval::new(self.cfg, head, stop, true);
        let Stop::Cond(Expr::Binary {
            op: BinOp::Ge,
            lhs,
            rhs,
        }) = ev.run()?
        else {
            return Err(self.flow(head, "loop"));
        };
        let jz = ev.pc;
        let exit = self.cfg.target(jz)?;
        let ok = *lhs == Expr::Slot
            && *rhs == *var
            && exit >= jz + 4
            && exit < stop
            && self
                .cfg
                .ins(exit)
                .is_some_and(|i| i.op == OP_ENDLOOP && i.arg == 1)
            && self.cfg.op(exit - 2) == Some(OP_INC)
            && self.cfg.op(exit - 1) == Some(OP_JMP)
            && (head..=jz).contains(&self.cfg.target(exit - 1)?);
        let cont = exit - 3;
        let step_var = Eval::new(self.cfg, cont, exit - 2, false).single();
        if !ok || step_var.as_ref() != Some(var) {
            return Err(self.flow(at, "loop"));
        }
        self.loops.push(Loop {
            cont,
            brk: exit,
            tries: self.tries,
        });
        self.pc = jz + 1;
        let body = self.block(cont);
        self.loops.pop();
        let body = body?;
        self.pc = exit + 1;
        Ok(Some(StmtKind::For {
            var: var.clone(),
            from: from.clone(),
            to,
            body,
        }))
    }

    fn for_each(&mut self, at: usize, stop: usize) -> Result<StmtKind, RestoreError> {
        let bad = |s: &Self| s.flow(at, "loop");
        let Some(Stop::Stmt(StmtKind::Assign {
            place: Expr::Slot,
            value: Expr::Iter(coll),
        })) = self.header_stmt(at + 1, stop)?
        else {
            return Err(bad(self));
        };
        let head = self.pc;
        while self.cfg.op(self.pc) == Some(OP_LINE) {
            self.pc += 1;
        }
        let first = self.pc;
        let Some(Stop::Stmt(StmtKind::Assign {
            place: hidden @ Expr::Local(h),
            value: Expr::Slot,
        })) = self.header_stmt(self.pc, stop)?
        else {
            return Err(bad(self));
        };
        let mut ev = Eval::new(self.cfg, self.pc, stop, true);
        let Stop::Cond(Expr::Next(next)) = ev.run()? else {
            return Err(bad(self));
        };
        let jz = ev.pc;
        let exit = self.cfg.target(jz)?;
        self.pc = jz + 1;
        let Some(Stop::Stmt(StmtKind::Assign { place: var, value })) =
            self.header_stmt(self.pc, stop)?
        else {
            return Err(bad(self));
        };
        let clear = Some(Stop::Stmt(StmtKind::Assign {
            place: hidden.clone(),
            value: Expr::Lit(Const::Undefined),
        }));
        let cleared = self.header_stmt(self.pc, stop)?;
        let ok = *next == hidden
            && value == hidden
            && matches!(var, Expr::Local(_) | Expr::Global(_))
            && var != hidden
            && same_stop(&cleared, &clear)
            && exit > self.pc
            && exit < stop
            && self
                .cfg
                .ins(exit)
                .is_some_and(|i| i.op == OP_ENDLOOP && i.arg == 1)
            && self.cfg.op(exit - 1) == Some(OP_JMP)
            && (head..=first).contains(&self.cfg.target(exit - 1)?);
        if !ok {
            return Err(bad(self));
        }
        self.loops.push(Loop {
            cont: exit - 1,
            brk: exit,
            tries: self.tries,
        });
        let body = self.block(exit - 1);
        self.loops.pop();
        let body = body?;
        self.pc = exit + 1;
        for _ in 0..2 {
            let cleared = self.header_stmt(self.pc, stop)?;
            if !same_stop(&cleared, &clear) {
                return Err(bad(self));
            }
        }
        Ok(StmtKind::ForEach {
            var,
            hidden: h,
            coll: *coll,
            body,
        })
    }

    fn header_stmt(&mut self, from: usize, stop: usize) -> Result<Option<Stop>, RestoreError> {
        let mut ev = Eval::new(self.cfg, from, stop, true);
        let r = ev.run()?;
        self.pc = ev.pc;
        Ok(matches!(r, Stop::Stmt(_)).then_some(r))
    }

    fn try_stmt(&mut self, at: usize, stop: usize) -> Result<StmtKind, RestoreError> {
        let h = self.cfg.target(at)?;
        let shape = h >= at + 3
            && h <= stop
            && self
                .cfg
                .ins(h - 2)
                .is_some_and(|i| i.op == OP_LEAVE && i.arg == 1)
            && self.cfg.op(h - 1) == Some(OP_JMP);
        let after = if shape { self.cfg.target(h - 1)? } else { 0 };
        if !shape || after <= h || after > stop || self.cfg.op(after - 1) != Some(OP_ENDTRY) {
            return Err(self.flow(at, "try"));
        }
        self.pc = at + 1;
        self.tries += 1;
        let body = self.block(h - 2);
        self.tries -= 1;
        let body = body?;
        self.pc = h;
        let handler = self.block(after - 1)?;
        self.pc = after;
        Ok(StmtKind::Try { body, handler })
    }

    fn flow(&self, addr: usize, op: &'static str) -> RestoreError {
        RestoreError::ControlFlow { addr, op }
    }
}

fn same_stop(a: &Option<Stop>, b: &Option<Stop>) -> bool {
    match (a, b) {
        (Some(Stop::Stmt(x)), Some(Stop::Stmt(y))) => x == y,
        _ => false,
    }
}

impl Eval<'_, '_> {
    fn single(mut self) -> Option<Expr> {
        match self.run() {
            Ok(Stop::End) if self.stack.len() == 1 => self.stack.pop(),
            _ => None,
        }
    }
}
