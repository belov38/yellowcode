use super::cfg::{OP_LINE, ProcCfg};
use super::{BinOp, Expr, HandlerTarget, LogicOp, StmtKind, UnOp};
use crate::RestoreError;
use crate::image::{Const, Instr};
use crate::ops::ArgKind;

pub(crate) const BUILTINS: &[(u16, &str, Option<usize>)] = &[
    (53, "СтрДлина", Some(1)),
    (54, "СокрЛ", Some(1)),
    (55, "СокрП", Some(1)),
    (56, "СокрЛП", Some(1)),
    (57, "Лев", Some(2)),
    (58, "Прав", Some(2)),
    (59, "Сред", Some(3)),
    (60, "Найти", Some(2)),
    (61, "ВРег", Some(1)),
    (62, "НРег", Some(1)),
    (63, "Символ", Some(1)),
    (64, "КодСимвола", Some(2)),
    (65, "ПустаяСтрока", Some(1)),
    (66, "Цел", Some(1)),
    (67, "Окр", Some(2)),
    (68, "Окр", Some(3)),
    (69, "Булево", Some(1)),
    (70, "Число", Some(1)),
    (71, "Строка", Some(1)),
    (72, "Дата", Some(1)),
    (73, "Дата", Some(3)),
    (74, "Дата", Some(6)),
    (75, "ДобавитьМесяц", Some(2)),
    (76, "НачалоМесяца", Some(1)),
    (77, "КонецМесяца", Some(1)),
    (78, "НачалоКвартала", Some(1)),
    (79, "КонецКвартала", Some(1)),
    (80, "НачалоГода", Some(1)),
    (81, "КонецГода", Some(1)),
    (82, "Год", Some(1)),
    (83, "Месяц", Some(1)),
    (84, "День", Some(1)),
    (85, "Час", Some(1)),
    (86, "Минута", Some(1)),
    (87, "Секунда", Some(1)),
    (88, "ДеньГода", Some(1)),
    (89, "НеделяГода", Some(1)),
    (90, "ДеньНедели", Some(1)),
    (91, "НачалоНедели", Some(1)),
    (92, "КонецНедели", Some(1)),
    (93, "НачалоДня", Some(1)),
    (94, "КонецДня", Some(1)),
    (95, "НачалоЧаса", Some(1)),
    (96, "КонецЧаса", Some(1)),
    (97, "НачалоМинуты", Some(1)),
    (98, "КонецМинуты", Some(1)),
    (99, "ТекущаяДата", Some(0)),
    (100, "СтрЗаменить", Some(3)),
    (101, "СтрЧислоСтрок", Some(1)),
    (102, "СтрПолучитьСтроку", Some(2)),
    (103, "Мин", None),
    (104, "Макс", None),
    (105, "СтрЧислоВхождений", Some(2)),
    (106, "ОписаниеОшибки", Some(0)),
    (107, "ТипЗнч", Some(1)),
    (108, "Тип", Some(1)),
    (109, "Вычислить", Some(1)),
    (110, "Формат", Some(2)),
    (112, "ACos", Some(1)),
    (113, "ASin", Some(1)),
    (114, "ATan", Some(1)),
    (115, "Cos", Some(1)),
    (116, "Exp", Some(1)),
    (117, "Log", Some(1)),
    (118, "Log10", Some(1)),
    (119, "Pow", Some(2)),
    (120, "Sin", Some(1)),
    (121, "Sqrt", Some(1)),
    (122, "Tan", Some(1)),
    (127, "ТРег", Some(1)),
    (128, "ИнформацияОбОшибке", Some(0)),
];

pub(crate) const OMITTED_DEFAULTS: &[(u16, &str)] = &[(59, "-1"), (64, "1"), (67, "0")];

pub(crate) const OP_RESULT: u16 = 5;
pub(crate) const OP_ITER: u16 = 14;
pub(crate) const OP_NEXT: u16 = 15;
pub(crate) const OP_ASSIGN: u16 = 16;
pub(crate) const OP_SETRES: u16 = 17;
pub(crate) const OP_ARGC: u16 = 18;
pub(crate) const OP_CALL: u16 = 19;
pub(crate) const OP_MCALL: u16 = 20;
pub(crate) const OP_MCALLF: u16 = 21;
pub(crate) const OP_AND: u16 = 30;
pub(crate) const OP_OR: u16 = 31;
pub(crate) const OP_JMP: u16 = 39;
pub(crate) const OP_JZ: u16 = 40;
pub(crate) const OP_GOTO: u16 = 42;
pub(crate) const OP_INC: u16 = 43;
pub(crate) const OP_TRY: u16 = 44;
pub(crate) const OP_LEAVE: u16 = 45;
pub(crate) const OP_ENDTRY: u16 = 46;
pub(crate) const OP_LOOP: u16 = 48;
pub(crate) const OP_SLOT: u16 = 49;
pub(crate) const OP_ENDLOOP: u16 = 50;
pub(crate) const OP_BOOL: u16 = 69;
pub(crate) const OP_AWAIT: u16 = 129;
const OP_MID: u16 = 59;

#[derive(Debug)]
pub(crate) enum Stop {
    End,
    Stmt(StmtKind),
    Setres(Expr),
    Cond(Expr),
    Control,
}

pub(crate) struct Eval<'c, 'a> {
    cfg: &'c ProcCfg<'a>,
    pub pc: usize,
    stop: usize,
    pub stack: Vec<Expr>,
    argc: Option<i64>,
    header: bool,
}

impl<'c, 'a> Eval<'c, 'a> {
    pub(crate) fn new(cfg: &'c ProcCfg<'a>, pc: usize, stop: usize, header: bool) -> Self {
        Eval {
            cfg,
            pc,
            stop,
            stack: Vec::new(),
            argc: None,
            header,
        }
    }

    pub(crate) fn run(&mut self) -> Result<Stop, RestoreError> {
        while self.pc < self.stop {
            let addr = self.pc;
            let ins = self.cfg.img.cmd[addr];
            if let Some(stop) = self.step(addr, ins)? {
                return Ok(stop);
            }
        }
        Ok(Stop::End)
    }

    fn sub_value(&mut self, from: usize, to: usize) -> Result<Expr, RestoreError> {
        let mut sub = Eval::new(self.cfg, from, to, false);
        match sub.run()? {
            Stop::End if sub.stack.len() == 1 && sub.argc.is_none() => {}
            _ => return Err(self.stack_err(from, "not one value")),
        }
        sub.value(to)
    }

    fn step(&mut self, addr: usize, ins: Instr) -> Result<Option<Stop>, RestoreError> {
        let arg = ins.arg;
        let img = self.cfg.img;
        self.pc += 1;
        match ins.op {
            OP_LINE => {}
            2 => {
                let v = self.index(addr, ArgKind::Var, arg, img.module_vars.len())?;
                self.stack
                    .push(Expr::Global(img.module_vars[v].name.clone()));
            }
            3 => {
                let p = self.cfg.proc;
                let k = self.index(addr, ArgKind::Local, arg, p.params.len() + p.locals.len())?;
                self.stack.push(Expr::Local(k));
            }
            4 => {
                let c = self.constant(addr, arg)?;
                let lit = self.literal(addr, c)?;
                self.stack.push(lit);
            }
            OP_RESULT => return Err(self.stack_err(addr, "result register read without a call")),
            6 => self.stack.push(Expr::Lit(Const::Bool(false))),
            7 => self.stack.push(Expr::Lit(Const::Bool(true))),
            8 => self.stack.push(Expr::Lit(Const::Undefined)),
            9 => self.stack.push(Expr::Lit(Const::Null)),
            10 => self.stack.push(Expr::Missing),
            12 => {
                let name = self.const_str(addr, arg)?;
                let obj = self.value(addr)?;
                self.stack.push(Expr::Prop {
                    obj: Box::new(obj),
                    name,
                });
            }
            13 => {
                let index = self.value(addr)?;
                let obj = self.value(addr)?;
                self.stack.push(Expr::Index {
                    obj: Box::new(obj),
                    index: Box::new(index),
                });
            }
            OP_ITER | OP_NEXT if self.header => {
                let v = Box::new(self.value(addr)?);
                self.stack.push(if ins.op == OP_ITER {
                    Expr::Iter(v)
                } else {
                    Expr::Next(v)
                });
            }
            OP_SLOT if self.header => self.stack.push(Expr::Slot),
            OP_ASSIGN => {
                let value = self.value(addr)?;
                let place = self.value(addr)?;
                if !matches!(
                    place,
                    Expr::Local(_)
                        | Expr::Global(_)
                        | Expr::Prop { .. }
                        | Expr::Index { .. }
                        | Expr::Slot
                ) {
                    return Err(self.stack_err(addr, "assignment to a value"));
                }
                return self.stmt(addr, StmtKind::Assign { place, value }).map(Some);
            }
            OP_SETRES => {
                let v = self.value(addr)?;
                return self.after_setres(addr, v);
            }
            OP_ARGC => self.argc = Some(arg),
            OP_CALL => {
                let k = self.index(addr, ArgKind::Method, arg, img.procs.len())?;
                let args = self.args(addr)?;
                let call = Expr::Call {
                    name: img.procs[k].name.clone(),
                    args,
                };
                return self.call_value(addr, call, false);
            }
            OP_MCALL | OP_MCALLF => {
                let name = self.const_str(addr, arg)?;
                let args = self.args(addr)?;
                let obj = self.value(addr)?;
                let call = Expr::MethodCall {
                    obj: Box::new(obj),
                    name,
                    args,
                };
                return self.call_value(addr, call, ins.op == OP_MCALLF);
            }
            23 | 29 => {
                let operand = self.value(addr)?;
                let op = if ins.op == 23 { UnOp::Neg } else { UnOp::Not };
                self.stack.push(Expr::Unary {
                    op,
                    operand: Box::new(operand),
                });
            }
            24..=28 | 33..=38 => {
                let op = match ins.op {
                    24 => BinOp::Add,
                    25 => BinOp::Sub,
                    26 => BinOp::Mul,
                    27 => BinOp::Div,
                    28 => BinOp::Mod,
                    33 => BinOp::Eq,
                    34 => BinOp::Ne,
                    35 => BinOp::Gt,
                    36 => BinOp::Lt,
                    37 => BinOp::Ge,
                    _ => BinOp::Le,
                };
                let rhs = self.value(addr)?;
                let lhs = self.value(addr)?;
                self.stack.push(Expr::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                });
            }
            OP_AND | OP_OR => self.logic(addr, ins.op)?,
            OP_JZ => return self.cond(addr),
            47 => {
                let value = match arg {
                    0 => None,
                    1 => Some(self.value(addr)?),
                    _ => return Err(self.cfg.bad(addr, ArgKind::Count, arg)),
                };
                return self.stmt(addr, StmtKind::Raise(value)).map(Some);
            }
            51 => {
                let type_name = self.const_str(addr, arg)?;
                let args = self.args(addr)?;
                self.stack.push(Expr::New { type_name, args });
            }
            52 => {
                let v = self.value(addr)?;
                return self.stmt(addr, StmtKind::Execute(v)).map(Some);
            }
            111 => {
                let params = self.value(addr)?;
                let type_expr = self.value(addr)?;
                let params = (params != Expr::Lit(Const::Undefined)).then(|| Box::new(params));
                self.stack.push(Expr::NewDyn {
                    type_expr: Box::new(type_expr),
                    params,
                });
            }
            123 | 125 => {
                let k = self.index(addr, ArgKind::Method, arg, img.procs.len())?;
                let Expr::Lit(Const::Str(event)) = self.value(addr)? else {
                    return Err(self.stack_err(addr, "event name is not a string constant"));
                };
                let obj = self.value(addr)?;
                let kind = StmtKind::Handler {
                    add: ins.op == 123,
                    event: Expr::Prop {
                        obj: Box::new(obj),
                        name: event,
                    },
                    handler: HandlerTarget::Proc(img.procs[k].name.clone()),
                };
                return self.stmt(addr, kind).map(Some);
            }
            124 | 126 => {
                let Expr::Lit(Const::Str(method)) = self.value(addr)? else {
                    return Err(
                        self.stack_err(addr, "handler method name is not a string constant")
                    );
                };
                let target = self.value(addr)?;
                let Expr::Lit(Const::Str(event)) = self.value(addr)? else {
                    return Err(self.stack_err(addr, "event name is not a string constant"));
                };
                let obj = self.value(addr)?;
                let kind = StmtKind::Handler {
                    add: ins.op == 124,
                    event: Expr::Prop {
                        obj: Box::new(obj),
                        name: event,
                    },
                    handler: HandlerTarget::Method {
                        obj: target,
                        name: method,
                    },
                };
                return self.stmt(addr, kind).map(Some);
            }
            code => {
                if let Some(&(_, name, arity)) = BUILTINS.iter().find(|b| b.0 == code) {
                    self.builtin(addr, code, name, arity)?;
                } else {
                    self.pc = addr;
                    return Ok(Some(Stop::Control));
                }
            }
        }
        Ok(None)
    }

    fn logic(&mut self, addr: usize, op: u16) -> Result<(), RestoreError> {
        let lhs = self.value(addr)?;
        let t = self.cfg.target(addr)?;
        if t <= addr + 1 || t > self.stop || self.cfg.op(t - 1) != Some(OP_BOOL) {
            return Err(RestoreError::ControlFlow {
                addr,
                op: if op == OP_AND { "and" } else { "or" },
            });
        }
        let rhs = self.sub_value(addr + 1, t - 1)?;
        self.pc = t;
        self.stack.push(Expr::Logic {
            op: if op == OP_AND {
                LogicOp::And
            } else {
                LogicOp::Or
            },
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        });
        Ok(())
    }

    fn cond(&mut self, addr: usize) -> Result<Option<Stop>, RestoreError> {
        let cond = self.value(addr)?;
        if let Some((then, els, j)) = self.ternary(addr) {
            self.pc = j;
            self.stack.push(Expr::Cond {
                cond: Box::new(cond),
                then: Box::new(then),
                els: Box::new(els),
            });
            return Ok(None);
        }
        if !self.stack.is_empty() || self.argc.is_some() {
            return Err(RestoreError::ControlFlow { addr, op: "jz" });
        }
        self.pc = addr;
        Ok(Some(Stop::Cond(cond)))
    }

    fn ternary(&mut self, addr: usize) -> Option<(Expr, Expr, usize)> {
        let e = self.cfg.target(addr).ok()?;
        if e <= addr + 2 || e > self.stop {
            return None;
        }
        let jmp = self.cfg.ins(e - 1)?;
        if jmp.op != OP_JMP {
            return None;
        }
        let j = self.cfg.target(e - 1).ok()?;
        if j <= e || j > self.stop {
            return None;
        }
        let then = self.sub_value(addr + 1, e - 1).ok()?;
        let els = self.sub_value(e, j).ok()?;
        Some((then, els, j))
    }

    fn after_setres(&mut self, addr: usize, v: Expr) -> Result<Option<Stop>, RestoreError> {
        match self.peek() {
            Some(OP_AWAIT) => {
                self.pc += 1;
                if self.peek() == Some(OP_RESULT) {
                    self.pc += 1;
                    self.stack.push(Expr::Await(Box::new(v)));
                    Ok(None)
                } else {
                    self.stmt(addr, StmtKind::Await(v)).map(Some)
                }
            }
            Some(OP_LEAVE) => {
                self.check_empty(addr)?;
                Ok(Some(Stop::Setres(v)))
            }
            _ => Err(self.stack_err(addr, "result register set without Возврат or Ждать")),
        }
    }

    fn call_value(
        &mut self,
        addr: usize,
        call: Expr,
        func: bool,
    ) -> Result<Option<Stop>, RestoreError> {
        if self.peek() == Some(OP_RESULT) {
            self.pc += 1;
            self.stack.push(call);
            Ok(None)
        } else if func {
            Err(RestoreError::Unrepresentable {
                addr,
                what: "method called as a function without its value",
            })
        } else {
            self.stmt(addr, StmtKind::Call(call)).map(Some)
        }
    }

    fn builtin(
        &mut self,
        addr: usize,
        code: u16,
        name: &'static str,
        arity: Option<usize>,
    ) -> Result<(), RestoreError> {
        let mut args = match arity {
            Some(n) => self.pop_n(addr, n)?,
            None => self.args(addr)?,
        };
        if args.contains(&Expr::Missing) {
            return Err(self.stack_err(addr, "skipped argument of a built-in function"));
        }
        if let Some(&(_, default)) = OMITTED_DEFAULTS.iter().find(|d| d.0 == code)
            && args.last() == Some(&Expr::Lit(Const::Num(default.to_owned())))
        {
            args.pop();
        }
        self.stack.push(Expr::Builtin { code, name, args });
        Ok(())
    }

    fn stmt(&mut self, addr: usize, kind: StmtKind) -> Result<Stop, RestoreError> {
        self.check_empty(addr)?;
        Ok(Stop::Stmt(kind))
    }

    fn check_empty(&self, addr: usize) -> Result<(), RestoreError> {
        if !self.stack.is_empty() || self.argc.is_some() {
            return Err(self.stack_err(addr, "values left under a statement"));
        }
        Ok(())
    }

    fn peek(&self) -> Option<u16> {
        (self.pc < self.stop).then(|| self.cfg.img.cmd[self.pc].op)
    }

    fn args(&mut self, addr: usize) -> Result<Vec<Expr>, RestoreError> {
        let n = self
            .argc
            .take()
            .ok_or_else(|| self.stack_err(addr, "call without argc"))?;
        let n = usize::try_from(n).map_err(|_| self.cfg.bad(addr, ArgKind::Count, n))?;
        self.pop_n(addr, n)
    }

    fn pop_n(&mut self, addr: usize, n: usize) -> Result<Vec<Expr>, RestoreError> {
        let at = self
            .stack
            .len()
            .checked_sub(n)
            .ok_or_else(|| self.stack_err(addr, "underflow"))?;
        Ok(self.stack.split_off(at))
    }

    pub(crate) fn value(&mut self, addr: usize) -> Result<Expr, RestoreError> {
        match self.stack.pop() {
            None => Err(self.stack_err(addr, "underflow")),
            Some(Expr::Missing) => Err(self.stack_err(addr, "skipped argument outside a call")),
            Some(e) => Ok(e),
        }
    }

    fn index(
        &self,
        addr: usize,
        kind: ArgKind,
        arg: i64,
        len: usize,
    ) -> Result<usize, RestoreError> {
        usize::try_from(arg)
            .ok()
            .filter(|&i| i < len)
            .ok_or_else(|| self.cfg.bad(addr, kind, arg))
    }

    fn constant(&self, addr: usize, arg: i64) -> Result<&'a Const, RestoreError> {
        let img = self.cfg.img;
        let k = self.index(addr, ArgKind::Const, arg, img.consts.len())?;
        Ok(&img.consts[k])
    }

    fn const_str(&self, addr: usize, arg: i64) -> Result<String, RestoreError> {
        match self.constant(addr, arg)? {
            Const::Str(s) => Ok(s.clone()),
            _ => Err(RestoreError::Unrepresentable {
                addr,
                what: "name that is not a string constant",
            }),
        }
    }

    fn literal(&self, addr: usize, c: &Const) -> Result<Expr, RestoreError> {
        let unrepresentable = |what| RestoreError::Unrepresentable { addr, what };
        match c {
            Const::Str(s) => {
                if s.replace("\r\n", "").contains(['\r', '\n']) {
                    return Err(unrepresentable("line break other than CRLF in a string"));
                }
            }
            Const::Num(n) if n.starts_with('-') => {
                if !(n == "-1" && self.peek() == Some(OP_MID)) {
                    return Err(unrepresentable("negative number constant"));
                }
            }
            Const::Num(_) | Const::Date(_) => {}
            Const::Bool(_) | Const::Undefined | Const::Null => {
                return Err(unrepresentable("constant record of a keyword value"));
            }
            Const::Other(_) => return Err(unrepresentable("unknown constant record")),
        }
        Ok(Expr::Lit(c.clone()))
    }

    fn stack_err(&self, addr: usize, what: &'static str) -> RestoreError {
        RestoreError::Stack { addr, what }
    }
}
