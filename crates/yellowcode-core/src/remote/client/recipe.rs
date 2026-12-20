use std::collections::{HashMap, HashSet};

use bsl_compiler::ExecContext;
use bsl_syntax::ast::{
    Arg, BinOp, Expr, ExprKind, Literal, Method, RaiseForm, Stmt, StmtKind, UnOp,
};
use bsl_syntax::{ParseMode, ParseOptions, SourceText, fold_ident};
use onec_client::{
    AttrValue, Cell, Decimal, FormAttr, FormRun, MethodPlace, Recipe, RecipePoll, ServerMethod,
    Value,
};

const DEPTH: usize = 3;

fn attaches(name: &str) -> bool {
    matches!(
        fold_ident(name).as_str(),
        "подключитьобработчикожидания" | "attachidlehandler"
    )
}

struct Code<'a> {
    src: SourceText,
    methods: HashMap<String, Method>,
    server: &'a [ServerMethod],
    module_vars: HashMap<String, Result<Value, String>>,
}

struct Scope<'r> {
    attrs: Attributes<'r>,
    module_vars: &'r HashMap<String, Result<Value, String>>,
    locals: &'r HashSet<String>,
}

type Held<'a, 'e> = (&'a ServerMethod, &'e [Arg], u32, HashSet<String>);

struct Start<'e> {
    function: String,
    args: &'e [Arg],
    idle: String,
    line: u32,
    depth: usize,
    args_text: Vec<String>,
    locals: HashSet<String>,
}

type Attributes<'r> = &'r dyn Fn(&str, Option<&str>) -> Result<Value, String>;

pub(crate) fn find(run: &FormRun) -> Result<Recipe, String> {
    let text = run
        .client_module()
        .ok_or("the client module of the form was not read")?;
    let commands: Vec<(&str, &[String])> = run
        .view()
        .commands
        .iter()
        .map(|c| (c.name.as_str(), c.handlers.as_slice()))
        .collect();
    find_in(
        run.module_name().unwrap_or("the form module"),
        text,
        &run.view().methods,
        &commands,
        &|name, field| {
            attribute(run.attributes(), name, field, &|raw, f| {
                run.structure_field(raw, f)
            })
        },
        true,
    )
}

fn find_in(
    module: &str,
    text: &str,
    server: &[ServerMethod],
    commands: &[(&str, &[String])],
    attrs: Attributes,
    lenient: bool,
) -> Result<Recipe, String> {
    let code = Code::parse(module, text, server);
    let mut found: Vec<(String, String, Start)> = Vec::new();
    for (name, handlers) in commands {
        let [handler] = handlers else {
            continue;
        };
        let Some(m) = code.method(handler) else {
            continue;
        };
        if let Some(s) = code.start_in(&m.body, &mut HashMap::new(), 0, &mut own_names(m)) {
            found.push((name.to_string(), m.name.name.clone(), s));
        }
    }
    let Some((command, handler, start)) = found.iter().min_by_key(|(_, _, s)| s.depth) else {
        return Err(
            "no command of the form calls a server function of the form and attaches an idle handler when it \
             returns Истина"
                .to_string(),
        );
    };
    if let Some((other, _, s)) = found.iter().find(|(_, _, s)| {
        s.function != start.function || s.idle != start.idle || s.args_text != start.args_text
    }) {
        return Err(format!(
            "the commands {command} and {other} start the generation differently ({}({}) and {}({}))",
            start.function,
            start.args_text.join(", "),
            s.function,
            s.args_text.join(", ")
        ));
    }
    let scope = Scope {
        attrs,
        module_vars: &code.module_vars,
        locals: &start.locals,
    };
    let poll = code.poll_of(&start.idle)?;
    let params = start
        .args
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let at = |why: String| {
                format!(
                    "parameter {} of {} ({module}, line {}): {why}",
                    i + 1,
                    start.function,
                    start.line
                )
            };
            match &a.value {
                Some(e) => eval(e, &scope).map_err(at),
                None => Err(at("omitted".to_string())),
            }
        })
        .collect::<Result<Vec<_>, _>>();
    let (params, unknown) = match params {
        Ok(p) => (p, None),
        Err(why) if lenient => (Vec::new(), Some(why)),
        Err(why) => return Err(why),
    };
    Ok(Recipe {
        command: command.clone(),
        handler: handler.clone(),
        start: start.function.clone(),
        params,
        poll,
        unknown,
    })
}

impl<'a> Code<'a> {
    fn parse(module: &str, text: &str, server: &'a [ServerMethod]) -> Code<'a> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let src = SourceText::from_module_str(module, text);
        let builtins = bsl_compiler::CatalogBuiltins(platform_catalog::catalog());
        let out = bsl_syntax::parse(
            &src,
            &ParseOptions {
                mode: ParseMode::Module,
                context: ExecContext::ThinClient,
                methods_only: false,
                extension: false,
                builtins: &builtins,
            },
        );
        let methods: HashMap<String, Method> = out
            .module
            .methods
            .into_iter()
            .filter(|m| !m.incomplete)
            .map(|m| (fold_ident(&m.name.name), m))
            .collect();
        let mut module_vars: HashMap<String, Result<Value, String>> = out
            .module
            .vars
            .iter()
            .flat_map(|d| &d.items)
            .map(|i| (fold_ident(&i.name.name), Ok(Value::Undefined)))
            .collect();
        for st in &out.module.body {
            let literal_of = match &st.kind {
                StmtKind::Assign { target, value } => match (&target.kind, &value.kind) {
                    (ExprKind::Name(v), ExprKind::Lit(l)) => {
                        Some((fold_ident(&v.name), literal(l)))
                    }
                    _ => None,
                },
                _ => None,
            };
            match literal_of {
                Some((name, value)) => {
                    if let Some(slot) = module_vars.get_mut(&name) {
                        *slot = value;
                    }
                }
                None => {
                    for n in set_by(&methods, std::slice::from_ref(st)) {
                        if let Some(slot) = module_vars.get_mut(&n) {
                            *slot = Err("its code computes the value (the code is not run here)"
                                .to_string());
                        }
                    }
                }
            }
        }
        Code {
            src,
            methods,
            server,
            module_vars,
        }
    }

    fn method(&self, name: &str) -> Option<&Method> {
        self.methods.get(&fold_ident(name))
    }

    fn set_by(&self, stmts: &[Stmt]) -> HashSet<String> {
        set_by(&self.methods, stmts)
    }

    fn set_by_exprs(&self, exprs: &[&Expr]) -> HashSet<String> {
        let (calls, args) = calls_of(exprs.to_vec());
        follow(&self.methods, HashSet::new(), args, calls)
    }

    fn text(&self, span: bsl_syntax::source::Span) -> String {
        let units = self.src.units();
        let part = units
            .get(span.start as usize..span.end as usize)
            .unwrap_or_default();
        String::from_utf16_lossy(part).trim().to_string()
    }

    fn line(&self, e: &Expr) -> u32 {
        self.src.pos(e.span.start).line
    }

    fn server_call<'e>(&self, e: &'e Expr) -> Option<(&'a ServerMethod, &'e [Arg])> {
        let ExprKind::Call { callee, args } = &unparen(e).kind else {
            return None;
        };
        let ExprKind::Name(n) = &callee.kind else {
            return None;
        };
        let folded = fold_ident(&n.name);
        self.server
            .iter()
            .find(|m| m.function && m.place == MethodPlace::Server && fold_ident(&m.name) == folded)
            .map(|m| (m, args.as_slice()))
    }

    fn start_in<'e>(
        &'e self,
        stmts: &'e [Stmt],
        vars: &mut HashMap<String, Held<'a, 'e>>,
        depth: usize,
        locals: &mut HashSet<String>,
    ) -> Option<Start<'e>> {
        for st in stmts {
            match &st.kind {
                StmtKind::Assign { target, value } => {
                    if let ExprKind::Name(v) = &target.kind {
                        let key = fold_ident(&v.name);
                        match self.server_call(value) {
                            Some((m, args)) => {
                                vars.insert(key, (m, args, self.line(value), locals.clone()));
                            }
                            None => {
                                vars.remove(&key);
                            }
                        }
                    }
                }
                StmtKind::If {
                    arms, else_body, ..
                } => {
                    let mut passed = locals.clone();
                    for (cond, body) in arms {
                        let set_by_cond = self.set_by_exprs(&[cond]);
                        let starter = match &unparen(cond).kind {
                            ExprKind::Name(v) => vars.get(&fold_ident(&v.name)).cloned(),
                            _ => self
                                .server_call(cond)
                                .map(|(m, args)| (m, args, self.line(cond), passed.clone())),
                        };
                        passed.extend(set_by_cond);
                        if let (Some((m, args, line, set)), Some(idle)) = (starter, attached(body))
                        {
                            return Some(Start {
                                function: m.name.clone(),
                                args,
                                idle,
                                line,
                                depth,
                                args_text: args.iter().map(|a| self.text(a.span)).collect(),
                                locals: set,
                            });
                        }
                        if let Some(s) = self.start_in(body, vars, depth, &mut passed.clone()) {
                            return Some(s);
                        }
                    }
                    if let Some(s) = else_body
                        .as_deref()
                        .and_then(|b| self.start_in(b, vars, depth, &mut passed.clone()))
                    {
                        return Some(s);
                    }
                }
                StmtKind::Try { body, .. } => {
                    if let Some(s) = self.start_in(body, vars, depth, &mut locals.clone()) {
                        return Some(s);
                    }
                }
                StmtKind::Call(e) if depth < DEPTH => {
                    if let ExprKind::Call { callee, args } = &e.kind
                        && let ExprKind::Name(n) = &callee.kind
                        && let Some(m) = self.method(&n.name)
                    {
                        let values: Vec<&Expr> =
                            args.iter().filter_map(|a| a.value.as_ref()).collect();
                        let mut inner = locals.clone();
                        inner.extend(self.set_by_exprs(&values));
                        inner.extend(values.iter().filter_map(|v| match &unparen(v).kind {
                            ExprKind::Name(a) => Some(fold_ident(&a.name)),
                            _ => None,
                        }));
                        inner.extend(own_names(m));
                        if let Some(s) =
                            self.start_in(&m.body, &mut HashMap::new(), depth + 1, &mut inner)
                        {
                            return Some(s);
                        }
                    }
                }
                _ => {}
            }
            locals.extend(self.set_by(std::slice::from_ref(st)));
        }
        None
    }

    fn poll_of(&self, idle: &str) -> Result<RecipePoll, String> {
        let m = self.method(idle).ok_or_else(|| {
            format!("the idle handler {idle} is not a client procedure of the form module")
        })?;
        self.poll_in(&m.body, idle, &mut HashMap::new())
            .map(|(procedure, running)| RecipePoll {
                procedure,
                running,
                idle_handler: m.name.name.clone(),
            })
            .ok_or_else(|| {
                format!(
                    "the idle handler {idle} does not call a server function of the form without parameters and \
                     attach itself again while it runs"
                )
            })
    }

    fn poll_in(
        &self,
        stmts: &[Stmt],
        idle: &str,
        vars: &mut HashMap<String, &'a ServerMethod>,
    ) -> Option<(String, Option<String>)> {
        let poll = |e: &Expr| {
            self.server_call(e)
                .filter(|(m, args)| m.required == 0 && args.is_empty())
                .map(|(m, _)| m)
        };
        for st in stmts {
            match &st.kind {
                StmtKind::Assign { target, value } => {
                    if let ExprKind::Name(v) = &target.kind {
                        let key = fold_ident(&v.name);
                        match poll(value) {
                            Some(m) => {
                                vars.insert(key, m);
                            }
                            None => {
                                vars.remove(&key);
                            }
                        }
                    }
                }
                StmtKind::If {
                    arms, else_body, ..
                } => {
                    for (cond, body) in arms {
                        let again =
                            attached(body).is_some_and(|a| fold_ident(&a) == fold_ident(idle));
                        let found = match &unparen(cond).kind {
                            ExprKind::Member { object, name } => match &unparen(object).kind {
                                ExprKind::Name(v) => vars
                                    .get(&fold_ident(&v.name))
                                    .map(|m| (m.name.clone(), Some(name.name.clone()))),
                                _ => None,
                            },
                            ExprKind::Name(v) => vars
                                .get(&fold_ident(&v.name))
                                .map(|m| (m.name.clone(), None)),
                            _ => poll(cond).map(|m| (m.name.clone(), None)),
                        };
                        if let (true, Some(f)) = (again, found) {
                            return Some(f);
                        }
                        if let Some(f) = self.poll_in(body, idle, vars) {
                            return Some(f);
                        }
                    }
                    if let Some(f) = else_body
                        .as_deref()
                        .and_then(|b| self.poll_in(b, idle, vars))
                    {
                        return Some(f);
                    }
                }
                StmtKind::Try { body, .. } => {
                    if let Some(f) = self.poll_in(body, idle, vars) {
                        return Some(f);
                    }
                }
                _ => {}
            }
        }
        None
    }
}

fn own_names(m: &Method) -> HashSet<String> {
    m.params
        .iter()
        .map(|p| fold_ident(&p.name.name))
        .chain(
            m.vars
                .iter()
                .flat_map(|d| &d.items)
                .map(|i| fold_ident(&i.name.name)),
        )
        .collect()
}

fn set_by(methods: &HashMap<String, Method>, stmts: &[Stmt]) -> HashSet<String> {
    let (calls, args) = calls_in(stmts);
    follow(methods, assigned_in(stmts), args, calls)
}

fn follow(
    methods: &HashMap<String, Method>,
    mut out: HashSet<String>,
    args: HashSet<String>,
    calls: Vec<String>,
) -> HashSet<String> {
    out.extend(args);
    let mut seen: HashSet<String> = HashSet::new();
    let mut todo = calls;
    while let Some(name) = todo.pop() {
        let Some(callee) = methods.get(&name) else {
            continue;
        };
        if !seen.insert(name) {
            continue;
        }
        let own = own_names(callee);
        let params: HashSet<String> = callee
            .params
            .iter()
            .map(|p| fold_ident(&p.name.name))
            .collect();
        let (more, args) = calls_in(&callee.body);
        for (root, field) in targets_in(&callee.body) {
            match field {
                Some(f) if params.contains(&root) || is_self(&root) => {
                    out.insert(f);
                }
                _ if !own.contains(&root) => {
                    out.insert(root);
                }
                _ => {}
            }
        }
        out.extend(args.into_iter().filter(|n| !own.contains(n)));
        todo.extend(more);
    }
    out
}

fn is_self(folded: &str) -> bool {
    matches!(
        folded,
        "этотобъект" | "этаформа" | "thisobject" | "thisform"
    )
}

fn exprs_in(stmts: &[Stmt]) -> Vec<&Expr> {
    let mut out = Vec::new();
    for st in stmts {
        match &st.kind {
            StmtKind::Assign { target, value } => out.extend([target, value]),
            StmtKind::Call(e) | StmtKind::Execute(e) | StmtKind::Await(e) | StmtKind::Value(e) => {
                out.push(e)
            }
            StmtKind::Return(Some(e)) => out.push(e),
            StmtKind::Raise(RaiseForm::Expr(e)) => out.push(e),
            StmtKind::Raise(RaiseForm::Call(args)) => {
                out.extend(args.iter().filter_map(|a| a.value.as_ref()))
            }
            StmtKind::AddHandler { event, handler }
            | StmtKind::RemoveHandler { event, handler } => out.extend([event, handler]),
            StmtKind::If {
                arms, else_body, ..
            } => {
                for (c, b) in arms {
                    out.push(c);
                    out.extend(exprs_in(b));
                }
                if let Some(b) = else_body {
                    out.extend(exprs_in(b));
                }
            }
            StmtKind::While { cond, body } => {
                out.push(cond);
                out.extend(exprs_in(body));
            }
            StmtKind::For { from, to, body, .. } => {
                out.extend([from, to]);
                out.extend(exprs_in(body));
            }
            StmtKind::ForEach {
                collection, body, ..
            } => {
                out.push(collection);
                out.extend(exprs_in(body));
            }
            StmtKind::Try { body, handler } => {
                out.extend(exprs_in(body));
                out.extend(exprs_in(handler));
            }
            _ => {}
        }
    }
    out
}

fn calls_in(stmts: &[Stmt]) -> (Vec<String>, HashSet<String>) {
    calls_of(exprs_in(stmts))
}

fn calls_of(mut stack: Vec<&Expr>) -> (Vec<String>, HashSet<String>) {
    let (mut calls, mut args) = (Vec::new(), HashSet::new());
    while let Some(e) = stack.pop() {
        match &e.kind {
            ExprKind::Call { callee, args: a } => {
                if let ExprKind::Name(n) = &callee.kind {
                    calls.push(fold_ident(&n.name));
                } else {
                    stack.push(callee);
                }
                for v in a.iter().filter_map(|a| a.value.as_ref()) {
                    if let ExprKind::Name(n) = &unparen(v).kind {
                        args.insert(fold_ident(&n.name));
                    }
                    stack.push(v);
                }
            }
            ExprKind::Member { object, .. } => stack.push(object),
            ExprKind::Index { object, index } => stack.extend([&**object, &**index]),
            ExprKind::Unary { operand, .. }
            | ExprKind::Paren(operand)
            | ExprKind::Await(operand) => stack.push(operand),
            ExprKind::Binary { lhs, rhs, .. } => stack.extend([&**lhs, &**rhs]),
            ExprKind::Ternary {
                cond,
                then,
                otherwise,
            } => stack.extend([&**cond, &**then, &**otherwise]),
            ExprKind::New { args: Some(a), .. } | ExprKind::NewDynamic { args: a } => {
                stack.extend(a.iter().filter_map(|a| a.value.as_ref()))
            }
            _ => {}
        }
    }
    (calls, args)
}

fn target_of(mut e: &Expr) -> Option<(String, Option<String>)> {
    let mut field = None;
    loop {
        match &e.kind {
            ExprKind::Name(n) => return Some((fold_ident(&n.name), field)),
            ExprKind::Member { object, name } => {
                field = Some(fold_ident(&name.name));
                e = object;
            }
            ExprKind::Index { object, .. } => {
                field = None;
                e = object;
            }
            _ => return None,
        }
    }
}

fn targets_in(stmts: &[Stmt]) -> Vec<(String, Option<String>)> {
    let mut out = Vec::new();
    for st in stmts {
        match &st.kind {
            StmtKind::Assign { target, .. } => out.extend(target_of(target)),
            StmtKind::If {
                arms, else_body, ..
            } => {
                for (_, b) in arms {
                    out.extend(targets_in(b));
                }
                if let Some(b) = else_body {
                    out.extend(targets_in(b));
                }
            }
            StmtKind::While { body, .. } => out.extend(targets_in(body)),
            StmtKind::Try { body, handler } => {
                out.extend(targets_in(body));
                out.extend(targets_in(handler));
            }
            StmtKind::For { var, body, .. } | StmtKind::ForEach { var, body, .. } => {
                out.push((fold_ident(&var.name), None));
                out.extend(targets_in(body));
            }
            _ => {}
        }
    }
    out
}

fn assigned_in(stmts: &[Stmt]) -> HashSet<String> {
    targets_in(stmts)
        .into_iter()
        .map(|(root, field)| match field {
            Some(f) if is_self(&root) => f,
            _ => root,
        })
        .collect()
}

fn unparen(mut e: &Expr) -> &Expr {
    while let ExprKind::Paren(inner) = &e.kind {
        e = inner;
    }
    e
}

fn attached(stmts: &[Stmt]) -> Option<String> {
    for st in stmts {
        let found = match &st.kind {
            StmtKind::Call(e) => match &e.kind {
                ExprKind::Call { callee, args } => match (&callee.kind, args.first()) {
                    (ExprKind::Name(n), Some(Arg { value: Some(v), .. })) if attaches(&n.name) => {
                        match &v.kind {
                            ExprKind::Lit(Literal::Str(s)) => Some(String::from_utf16_lossy(s)),
                            _ => None,
                        }
                    }
                    _ => None,
                },
                _ => None,
            },
            StmtKind::If {
                arms, else_body, ..
            } => arms
                .iter()
                .find_map(|(_, b)| attached(b))
                .or_else(|| else_body.as_deref().and_then(attached)),
            StmtKind::Try { body, .. } => attached(body),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn literal(l: &Literal) -> Result<Value, String> {
    match l {
        Literal::Bool(b) => Ok(Value::Bool(*b)),
        Literal::Number(t) => Decimal::parse(t)
            .map(Value::Number)
            .map_err(|e| e.to_string()),
        Literal::Str(s) => Ok(Value::String(String::from_utf16_lossy(s))),
        Literal::Undefined => Ok(Value::Undefined),
        Literal::Null => Ok(Value::Null),
        Literal::Date(_) => {
            Err("a date literal is not computed here (not implemented)".to_string())
        }
    }
}

const EVAL_DEPTH: usize = 64;

fn eval(e: &Expr, scope: &Scope) -> Result<Value, String> {
    eval_at(e, scope, 0)
}

fn eval_at(e: &Expr, scope: &Scope, depth: usize) -> Result<Value, String> {
    if depth > EVAL_DEPTH {
        return Err(format!(
            "the expression is deeper than {EVAL_DEPTH} levels (not computed here)"
        ));
    }
    let eval = |e: &Expr, scope: &Scope| eval_at(e, scope, depth + 1);
    match &e.kind {
        ExprKind::Paren(inner) => eval(inner, scope),
        ExprKind::Lit(l) => literal(l),
        ExprKind::Name(n) => {
            let key = fold_ident(&n.name);
            if scope.locals.contains(&key) {
                return Err(format!(
                    "{} is set by the client code before the start (the code is not run here)",
                    n.name
                ));
            }
            match scope.module_vars.get(&key) {
                Some(Ok(v)) => Ok(v.clone()),
                Some(Err(why)) => Err(format!("the variable of the module {}: {why}", n.name)),
                None => (scope.attrs)(&n.name, None),
            }
        }
        ExprKind::Member { object, name } => {
            if let ExprKind::Name(a) = &unparen(object).kind {
                let key = fold_ident(&a.name);
                if !scope.locals.contains(&key) && !scope.module_vars.contains_key(&key) {
                    return (scope.attrs)(&a.name, Some(&name.name));
                }
            }
            field_of(eval(object, scope)?, &name.name)
        }
        ExprKind::Unary {
            op: UnOp::Not,
            operand,
        } => Ok(Value::Bool(!boolean(&eval(operand, scope)?)?)),
        ExprKind::Binary {
            op: op @ (BinOp::Or | BinOp::And),
            lhs,
            rhs,
        } => {
            let l = boolean(&eval(lhs, scope)?)?;
            Ok(Value::Bool(match op {
                BinOp::Or => l || boolean(&eval(rhs, scope)?)?,
                _ => l && boolean(&eval(rhs, scope)?)?,
            }))
        }
        _ => Err(
            "only literals, attributes of the form, their fields, variables of the module, Не, И and Или are \
             computed without running the client code"
                .to_string(),
        ),
    }
}

fn field_of(v: Value, name: &str) -> Result<Value, String> {
    match v {
        Value::Structure(st) => st
            .get(name)
            .cloned()
            .ok_or_else(|| format!("the structure has no field {name}")),
        v => Err(format!(
            "{name} of a value that is not a structure ({})",
            type_text(&v)
        )),
    }
}

fn boolean(v: &Value) -> Result<bool, String> {
    match v {
        Value::Bool(b) => Ok(*b),
        v => Err(format!("a Булево is expected, not {}", type_text(v))),
    }
}

fn type_text(v: &Value) -> String {
    v.type_name()
        .map_or_else(|| "Неопределено".to_string(), |t| t.to_string())
}

fn attribute(
    attributes: &[FormAttr],
    name: &str,
    field: Option<&str>,
    raw_field: &dyn Fn(&str, &str) -> Result<Value, String>,
) -> Result<Value, String> {
    let folded = fold_ident(name);
    let a = attributes
        .iter()
        .find(|a| {
            let f = &a.attribute.field;
            [f.name.as_deref(), f.name_ru.as_deref()]
                .into_iter()
                .flatten()
                .any(|n| fold_ident(n) == folded)
        })
        .ok_or_else(|| format!("{name} is not an attribute of the form"))?;
    match (&a.value, field) {
        (AttrValue::Cell(Cell::Value(v)), None) => Ok(v.clone()),
        (AttrValue::Cell(Cell::Value(v)), Some(f)) => field_of(v.clone(), f),
        (AttrValue::Other(raw), Some(f)) => raw_field(raw, f),
        (AttrValue::Cell(Cell::Raw(_)), _) => Err(format!(
            "the value of the attribute {name} is not read by this client"
        )),
        _ => Err(format!(
            "the attribute {name} is not a value of the language"
        )),
    }
}
