use super::print::Out;
use super::{Anchor, BinOp, Expr, HandlerTarget, LogicOp, Role, Stmt, StmtKind, UnOp};
use crate::RestoreError;
use crate::image::{Const, ProcImage};
use std::cell::Cell;

pub(crate) const RAISE_METHOD: &str = "rt$raise";

const PREC_OR: u8 = 1;
const PREC_AND: u8 = 2;
const PREC_NOT: u8 = 3;
const PREC_CMP: u8 = 4;
const PREC_NEG: u8 = 7;
const PREC_PRIMARY: u8 = 8;
const PREC_CHAIN: u8 = 9;

fn bin_prec(op: BinOp) -> u8 {
    match op {
        BinOp::Eq | BinOp::Ne | BinOp::Gt | BinOp::Lt | BinOp::Ge | BinOp::Le => PREC_CMP,
        BinOp::Add | BinOp::Sub => 5,
        BinOp::Mul | BinOp::Div | BinOp::Mod => 6,
    }
}

fn bin_text(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Eq => "=",
        BinOp::Ne => "<>",
        BinOp::Gt => ">",
        BinOp::Lt => "<",
        BinOp::Ge => ">=",
        BinOp::Le => "<=",
    }
}

fn prec(e: &Expr) -> u8 {
    match e {
        Expr::Binary { op, .. } => bin_prec(*op),
        Expr::Unary { op: UnOp::Not, .. } => PREC_NOT,
        Expr::Unary { op: UnOp::Neg, .. } => PREC_NEG,
        Expr::Logic {
            op: LogicOp::Or, ..
        } => PREC_OR,
        Expr::Logic {
            op: LogicOp::And, ..
        } => PREC_AND,
        Expr::Lit(_)
        | Expr::New { .. }
        | Expr::NewDyn { .. }
        | Expr::Await(_)
        | Expr::Slot
        | Expr::Iter(_)
        | Expr::Next(_) => PREC_PRIMARY,
        Expr::Missing
        | Expr::Local(_)
        | Expr::Global(_)
        | Expr::Prop { .. }
        | Expr::Index { .. }
        | Expr::Call { .. }
        | Expr::MethodCall { .. }
        | Expr::Builtin { .. }
        | Expr::Cond { .. } => PREC_CHAIN,
    }
}

pub(crate) fn literal(c: &Const) -> Option<String> {
    Some(match c {
        Const::Str(s) => format!("\"{}\"", s.replace('"', "\"\"").replace("\r\n", "\n|")),
        Const::Num(n) => n.clone(),
        Const::Date(d) => format!("'{d}'"),
        Const::Bool(true) => "Истина".to_owned(),
        Const::Bool(false) => "Ложь".to_owned(),
        Const::Undefined => "Неопределено".to_owned(),
        Const::Null => "Null".to_owned(),
        Const::Other(_) => return None,
    })
}

struct Names<'a> {
    names: Vec<&'a str>,
    hidden: Vec<usize>,
    func: bool,
    bad: Cell<Option<&'static str>>,
}

impl Names<'_> {
    fn bad(&self, what: &'static str) {
        if self.bad.get().is_none() {
            self.bad.set(Some(what));
        }
    }

    fn expr(&self, e: &Expr, min: u8, out: &mut Out) {
        if matches!(e, Expr::Call { .. } | Expr::MethodCall { .. }) {
            out.mark(Anchor::of(e, Role::Call));
        }
        let wrap = prec(e) < min;
        if wrap {
            out.push("(");
        }
        match e {
            Expr::Lit(c) => out.push(&literal(c).unwrap_or_default()),
            Expr::Missing => {}
            Expr::Local(k) => {
                if self.hidden.contains(k) {
                    self.bad("hidden loop variable in an expression");
                }
                out.push(self.names.get(*k).copied().unwrap_or_default());
            }
            Expr::Global(n) => out.push(n),
            Expr::Prop { obj, name } => {
                self.expr(obj, PREC_CHAIN, out);
                out.push(".");
                out.push(name);
            }
            Expr::Index { obj, index } => {
                if matches!(**obj, Expr::Cond { .. }) {
                    self.bad("index of ?(...)");
                }
                self.expr(obj, PREC_CHAIN, out);
                out.push("[");
                self.expr(index, 0, out);
                out.push("]");
            }
            Expr::Call { name, args } => {
                if name == RAISE_METHOD {
                    self.bad("ВызватьИсключение(...) in an expression");
                }
                out.push(name);
                self.args(args, out);
            }
            Expr::Builtin { name, args, .. } => {
                out.push(name);
                self.args(args, out);
            }
            Expr::MethodCall { obj, name, args } => {
                self.expr(obj, PREC_CHAIN, out);
                out.push(".");
                out.push(name);
                self.args(args, out);
            }
            Expr::New { type_name, args } => {
                out.push("Новый ");
                out.push(type_name);
                if !args.is_empty() {
                    self.args(args, out);
                }
            }
            Expr::NewDyn { type_expr, params } => {
                out.push("Новый(");
                self.expr(type_expr, 0, out);
                if let Some(p) = params {
                    out.push(", ");
                    self.expr(p, 0, out);
                }
                out.push(")");
            }
            Expr::Unary { op, operand } => {
                let (sign, min) = match op {
                    UnOp::Neg => ("-", PREC_PRIMARY),
                    UnOp::Not => ("НЕ ", PREC_CMP),
                };
                out.push(sign);
                self.expr(operand, min, out);
            }
            Expr::Binary { op, lhs, rhs } => {
                let p = bin_prec(*op);
                self.expr(lhs, p, out);
                out.push(" ");
                out.push(bin_text(*op));
                out.push(" ");
                self.expr(rhs, p + 1, out);
            }
            Expr::Await(v) => {
                out.push("Ждать ");
                self.expr(v, PREC_PRIMARY, out);
            }
            Expr::Logic { op, lhs, rhs } => {
                let p = prec(e);
                self.expr(lhs, p, out);
                out.push(match op {
                    LogicOp::And => " И ",
                    LogicOp::Or => " ИЛИ ",
                });
                self.expr(rhs, p + 1, out);
            }
            Expr::Cond { cond, then, els } => {
                out.push("?(");
                self.expr(cond, 0, out);
                out.push(", ");
                self.expr(then, 0, out);
                out.push(", ");
                self.expr(els, 0, out);
                out.push(")");
            }
            Expr::Slot | Expr::Iter(_) | Expr::Next(_) => {
                self.bad("loop slot in an expression");
            }
        }
        if wrap {
            out.push(")");
        }
    }

    fn args(&self, args: &[Expr], out: &mut Out) {
        out.push("(");
        for (i, a) in args.iter().enumerate() {
            if i > 0 {
                out.push(", ");
            }
            self.expr(a, 0, out);
        }
        out.push(")");
    }

    fn block(&self, body: &[Stmt], depth: usize, out: &mut Out) {
        for s in body {
            self.stmt(s, depth, out);
        }
    }

    fn stmt(&self, s: &Stmt, depth: usize, out: &mut Out) {
        if let StmtKind::Call(e) | StmtKind::Assign { place: e, .. } = &s.kind
            && matches!(chain_root(e), Expr::Cond { .. })
        {
            self.bad("statement starting with ?(...)");
        }
        let start = Some(Anchor::of(s, Role::Start));
        let end = Some(Anchor::of(s, Role::End));
        let cycle = Some(Anchor::of(s, Role::Cycle));
        match &s.kind {
            StmtKind::Label(name) => {
                out.free(format!("{name}:"), depth, false, false);
                return;
            }
            StmtKind::If { branches, els, .. } => {
                for (i, b) in branches.iter().enumerate() {
                    if i == 0 {
                        out.head(depth, start);
                        out.push("Если ");
                    } else {
                        out.head(depth, Some(Anchor::of(b, Role::ElseIf)));
                        out.push("ИначеЕсли ");
                    }
                    self.expr(&b.cond, 0, out);
                    out.keyword("Тогда", None);
                    self.block(&b.body, depth + 1, out);
                }
                if !els.is_empty() {
                    out.free("Иначе".to_owned(), depth, false, false);
                    self.block(els, depth + 1, out);
                }
                out.head(depth, end);
                out.push("КонецЕсли;");
                return;
            }
            StmtKind::While { cond, body } => {
                out.head(depth, start);
                out.push("Пока ");
                self.expr(cond, 0, out);
                out.keyword("Цикл", cycle);
                self.block(body, depth + 1, out);
                out.head(depth, end);
                out.push("КонецЦикла;");
                return;
            }
            StmtKind::For {
                var,
                from,
                to,
                body,
            } => {
                out.head(depth, start);
                out.push("Для ");
                self.expr(var, PREC_CHAIN, out);
                out.push(" = ");
                self.expr(from, 0, out);
                out.push(" По ");
                self.expr(to, 0, out);
                out.keyword("Цикл", cycle);
                self.block(body, depth + 1, out);
                out.head(depth, end);
                out.push("КонецЦикла;");
                return;
            }
            StmtKind::ForEach {
                var, coll, body, ..
            } => {
                out.head(depth, start);
                out.push("Для Каждого ");
                self.expr(var, PREC_CHAIN, out);
                out.push(" Из ");
                self.expr(coll, 0, out);
                out.keyword("Цикл", cycle);
                self.block(body, depth + 1, out);
                out.head(depth, end);
                out.push("КонецЦикла;");
                return;
            }
            StmtKind::Try { body, handler } => {
                out.free("Попытка".to_owned(), depth, false, false);
                self.block(body, depth + 1, out);
                out.free("Исключение".to_owned(), depth, false, false);
                self.block(handler, depth + 1, out);
                out.head(depth, end);
                out.push("КонецПопытки;");
                return;
            }
            _ => {}
        }
        out.head(depth, start);
        match &s.kind {
            StmtKind::Assign { place, value } => {
                self.expr(place, PREC_CHAIN, out);
                out.push(" = ");
                self.expr(value, 0, out);
            }
            StmtKind::Call(Expr::Call { name, args }) if name == RAISE_METHOD => {
                if args.len() < 2 {
                    self.bad("ВызватьИсключение(...) with fewer than two arguments");
                }
                out.push("ВызватьИсключение");
                self.args(args, out);
            }
            StmtKind::Call(e) => self.expr(e, 0, out),
            StmtKind::Return(v) => {
                out.push("Возврат");
                match v {
                    Some(v) => {
                        out.push(" ");
                        self.expr(v, 0, out);
                    }
                    None if self.func => self.bad("Возврат without a value in a function"),
                    None => {}
                }
            }
            StmtKind::Raise(v) => {
                out.push("ВызватьИсключение");
                if let Some(v) = v {
                    out.push(" ");
                    self.expr(v, 0, out);
                }
            }
            StmtKind::Execute(v) => {
                out.push("Выполнить(");
                self.expr(v, 0, out);
                out.push(")");
            }
            StmtKind::Await(v) => {
                out.push("Ждать ");
                self.expr(v, PREC_PRIMARY, out);
            }
            StmtKind::Handler {
                add,
                event,
                handler,
            } => {
                out.push(if *add {
                    "ДобавитьОбработчик "
                } else {
                    "УдалитьОбработчик "
                });
                self.expr(event, PREC_CHAIN, out);
                out.push(", ");
                match handler {
                    HandlerTarget::Proc(name) => out.push(name),
                    HandlerTarget::Method { obj, name } => {
                        self.expr(obj, PREC_CHAIN, out);
                        out.push(".");
                        out.push(name);
                    }
                }
            }
            StmtKind::Break => out.push("Прервать"),
            StmtKind::Continue => out.push("Продолжить"),
            StmtKind::Goto(name) => {
                out.push("Перейти ");
                out.push(name);
            }
            StmtKind::Jump { label, cond } => match cond {
                None => out.push(&format!("Перейти {label}")),
                Some(c) => {
                    let not = Expr::Unary {
                        op: UnOp::Not,
                        operand: Box::new(c.clone()),
                    };
                    out.push("Если ");
                    self.expr(&not, 0, out);
                    out.push(&format!(" Тогда Перейти {label}; КонецЕсли"));
                }
            },
            StmtKind::Label(_)
            | StmtKind::If { .. }
            | StmtKind::While { .. }
            | StmtKind::For { .. }
            | StmtKind::ForEach { .. }
            | StmtKind::Try { .. } => {}
        }
        out.push(";");
    }
}

fn chain_root(e: &Expr) -> &Expr {
    match e {
        Expr::Prop { obj, .. } | Expr::Index { obj, .. } | Expr::MethodCall { obj, .. } => {
            chain_root(obj)
        }
        _ => e,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mention {
    Def,
    Use,
}

#[derive(Default)]
struct Mentions(Vec<(usize, Mention)>);

impl Mentions {
    fn note(&mut self, k: usize, m: Mention) {
        if !self.0.iter().any(|f| f.0 == k) {
            self.0.push((k, m));
        }
    }

    fn place(&mut self, e: &Expr) {
        match e {
            Expr::Local(k) => self.note(*k, Mention::Def),
            _ => self.expr(e),
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Local(k) => self.note(*k, Mention::Use),
            Expr::Lit(_) | Expr::Missing | Expr::Global(_) | Expr::Slot => {}
            Expr::Prop { obj, .. } | Expr::Await(obj) | Expr::Iter(obj) | Expr::Next(obj) => {
                self.expr(obj);
            }
            Expr::Unary { operand, .. } => self.expr(operand),
            Expr::Index { obj, index } => {
                self.expr(obj);
                self.expr(index);
            }
            Expr::Binary { lhs, rhs, .. } | Expr::Logic { lhs, rhs, .. } => {
                self.expr(lhs);
                self.expr(rhs);
            }
            Expr::Cond { cond, then, els } => {
                self.expr(cond);
                self.expr(then);
                self.expr(els);
            }
            Expr::Call { args, .. } | Expr::Builtin { args, .. } | Expr::New { args, .. } => {
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::MethodCall { obj, args, .. } => {
                self.expr(obj);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::NewDyn { type_expr, params } => {
                self.expr(type_expr);
                if let Some(p) = params {
                    self.expr(p);
                }
            }
        }
    }

    fn block(&mut self, stmts: &[Stmt]) {
        for s in stmts {
            match &s.kind {
                StmtKind::Assign { place, value } => {
                    self.place(place);
                    self.expr(value);
                }
                StmtKind::Call(e) | StmtKind::Execute(e) | StmtKind::Await(e) => self.expr(e),
                StmtKind::Return(v) | StmtKind::Raise(v) => {
                    if let Some(v) = v {
                        self.expr(v);
                    }
                }
                StmtKind::Handler { event, handler, .. } => {
                    self.expr(event);
                    if let HandlerTarget::Method { obj, .. } = handler {
                        self.expr(obj);
                    }
                }
                StmtKind::If { branches, els, .. } => {
                    for b in branches {
                        self.expr(&b.cond);
                        self.block(&b.body);
                    }
                    self.block(els);
                }
                StmtKind::While { cond, body } => {
                    self.expr(cond);
                    self.block(body);
                }
                StmtKind::For {
                    var,
                    from,
                    to,
                    body,
                } => {
                    self.place(var);
                    self.expr(from);
                    self.expr(to);
                    self.block(body);
                }
                StmtKind::ForEach {
                    var,
                    hidden,
                    coll,
                    body,
                } => {
                    self.place(var);
                    self.note(*hidden, Mention::Def);
                    self.expr(coll);
                    self.block(body);
                }
                StmtKind::Try { body, handler } => {
                    self.block(body);
                    self.block(handler);
                }
                StmtKind::Jump { cond, .. } => {
                    if let Some(c) = cond {
                        self.expr(c);
                    }
                }
                StmtKind::Break | StmtKind::Continue | StmtKind::Goto(_) | StmtKind::Label(_) => {}
            }
        }
    }
}

fn declared_prefix(nparams: usize, nlocals: usize, stmts: &[Stmt]) -> usize {
    let mut first = Mentions::default();
    first.block(stmts);
    let locals: Vec<(usize, Mention)> = first
        .0
        .into_iter()
        .filter(|f| f.0 >= nparams)
        .map(|(k, m)| (k - nparams, m))
        .collect();
    (0..=nlocals)
        .find(|&p| {
            let rest: Vec<&(usize, Mention)> = locals.iter().filter(|f| f.0 >= p).collect();
            rest.len() == nlocals - p
                && rest
                    .iter()
                    .enumerate()
                    .all(|(i, f)| f.0 == p + i && f.1 == Mention::Def)
        })
        .unwrap_or(nlocals)
}

fn is_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

fn hidden_locals(stmts: &[Stmt], out: &mut Vec<usize>) {
    for s in stmts {
        match &s.kind {
            StmtKind::ForEach { hidden, body, .. } => {
                out.push(*hidden);
                hidden_locals(body, out);
            }
            StmtKind::If { branches, els, .. } => {
                branches.iter().for_each(|b| hidden_locals(&b.body, out));
                hidden_locals(els, out);
            }
            StmtKind::While { body, .. } | StmtKind::For { body, .. } => hidden_locals(body, out),
            StmtKind::Try { body, handler } => {
                hidden_locals(body, out);
                hidden_locals(handler, out);
            }
            _ => {}
        }
    }
}

pub(crate) fn proc_segments(p: &ProcImage, stmts: &[Stmt]) -> Result<Out, RestoreError> {
    let unrepresentable = |what| RestoreError::Unrepresentable { addr: 0, what };
    let names: Vec<&str> = p
        .params
        .iter()
        .map(|a| a.name.as_str())
        .chain(p.locals.iter().map(|v| v.name.as_str()))
        .collect();
    let mut hidden = Vec::new();
    hidden_locals(stmts, &mut hidden);
    if !names
        .iter()
        .enumerate()
        .all(|(k, n)| is_ident(n) || hidden.contains(&k))
    {
        return Err(unrepresentable("variable name that is not an identifier"));
    }
    let names = Names {
        names,
        hidden,
        func: p.is_func,
        bad: Cell::new(None),
    };
    let mut out = Out::default();
    for a in &p.annotations {
        let value = literal(&Const::Str(a.value.clone())).unwrap_or_default();
        out.free(format!("&{}({value})", a.name), 0, false, true);
    }
    let mut h = String::new();
    if p.is_async {
        h.push_str("Асинх ");
    }
    h.push_str(if p.is_func {
        "Функция "
    } else {
        "Процедура "
    });
    h.push_str(&p.name);
    h.push('(');
    for (i, a) in p.params.iter().enumerate() {
        if i > 0 {
            h.push_str(", ");
        }
        if a.by_val && !p.is_async {
            h.push_str("Знач ");
        }
        h.push_str(&a.name);
        if let Some(d) = &a.default {
            let d = literal(d).ok_or_else(|| unrepresentable("unknown default value record"))?;
            h.push_str(" = ");
            h.push_str(&d);
        }
    }
    h.push(')');
    if p.export {
        h.push_str(" Экспорт");
    }
    out.free(h, 0, false, false);
    let declared = declared_prefix(p.params.len(), p.locals.len(), stmts);
    for (k, v) in p.locals.iter().enumerate().take(declared) {
        if names.hidden.contains(&(p.params.len() + k)) {
            return Err(unrepresentable("hidden loop variable declared with Перем"));
        }
        out.free(format!("Перем {};", v.name), 1, true, false);
    }
    names.block(stmts, 1, &mut out);
    if let Some(what) = names.bad.get() {
        return Err(unrepresentable(what));
    }
    out.head(0, Some(Anchor::proc_end()));
    out.push(if p.is_func {
        "КонецФункции"
    } else {
        "КонецПроцедуры"
    });
    Ok(out)
}
