use crate::compose::{
    Escape, Plan, Selection, column_names, condition_of, elements, enum_name, escaped, filled,
    fold, get, is, items_of, main_index, no, order_items_of, parse, required, selected,
    selected_kind, skipped, text, used,
};
use crate::compose::{OrderItem, one_select};
use crate::field::{Kind, path_of};
use bsl_vm::{CallError, CallResult, Execution, HostError, Value};
use query_builder::{Join, Operator, Source, Stmt, Table};
use query_syntax::ast::{self, BinOp, Expr, ExprKind, FuncArgs, InRhs, UnOp};
use query_syntax::{ScriptVariant, Span};

const SP: Span = Span { start: 0, end: 0 };
const UNSPLIT: Span = Span {
    start: u32::MAX,
    end: u32::MAX,
};
const PLACE: &str = "Ф";

pub(crate) fn vc_plan(ex: &mut Execution, schema: &Value, settings: &Value) -> CallResult<Plan> {
    skipped(settings)?;
    required(ex, schema, settings)?;
    let shown = shown_fields(ex, settings)?;
    let mut params = parameters(ex, schema, settings)?;
    let mut generated = Generated {
        taken: params.iter().map(|p| fold(&p.name)).collect(),
        made: Vec::new(),
        n: 0,
    };
    let filter = elements(ex, settings, "Отбор")?;
    let conds = conditions(ex, &filter, &mut generated)?;
    let set = if shown.is_empty() {
        None
    } else {
        let names: Vec<&str> = generated.made.iter().map(|(n, _)| n.as_str()).collect();
        data_set(ex, schema, &shown, &params, &conds, &names)?
    };
    if set.is_none() {
        filter_fields(ex, schema, &conds)?;
    }
    params.extend(generated.made.into_iter().map(|(name, value)| Param {
        name,
        value,
        live: Some(true),
    }));
    params.sort_by_cached_key(|p| fold(&p.name));
    let (set_name, query) = match set {
        Some((n, q)) => (Some(n), q),
        None => (None, String::new()),
    };
    Ok(Plan {
        query,
        params: params.into_iter().map(|p| (p.name, p.value)).collect(),
        resources: Vec::new(),
        charts: Vec::new(),
        data_params: Vec::new(),
        vc: true,
        set_name,
        records: None,
        table: None,
        detail: None,
        pivot: None,
        grid: None,
        hier: None,
        group: None,
        filters: Vec::new(),
        no_sets: false,
        exec: None,
        title: None,
    })
}

fn selects(ex: &mut Execution, v: &Value) -> CallResult<bool> {
    if !elements(ex, v, "Выбор")?.is_empty() {
        return Ok(true);
    }
    for item in items_of(ex, v, "Структура")? {
        if !is(&item, "DataCompositionGroup") {
            return Err(no(
                "генератор коллекции значений: элемент структуры не группировка",
            ));
        }
        if selects(ex, &item)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn shown_fields(ex: &mut Execution, settings: &Value) -> CallResult<Vec<String>> {
    if !selects(ex, settings)? {
        return Ok(Vec::new());
    }
    let top = selected(ex, settings)?;
    let mut shown: Option<Vec<String>> = None;
    for item in items_of(ex, settings, "Структура")? {
        if !used(ex, &item)? {
            continue;
        }
        if !is(&item, "DataCompositionGroup") {
            return Err(no(
                "генератор коллекции значений: элемент структуры не группировка",
            ));
        }
        for f in elements(ex, &item, "ПоляГруппировки")? {
            if used(ex, &f)? {
                return Err(no("генератор коллекции значений: поля группировки"));
            }
        }
        for i in items_of(ex, &item, "Структура")? {
            if used(ex, &i)? {
                return Err(no("генератор коллекции значений: вложенная структура"));
            }
        }
        skipped(&item)?;
        if selected_kind(ex, &item)? == Selection::Empty {
            continue;
        }
        let own = selected(ex, &item)?;
        let mut auto = false;
        for s in elements(ex, &item, "Выбор")? {
            auto |= used(ex, &s)? && is(&s, "DataCompositionAutoSelectedField");
        }
        let mut fields = if auto { top.clone() } else { Vec::new() };
        fields.extend(own);
        if fields.is_empty() {
            continue;
        }
        if shown.is_some() {
            return Err(no(
                "генератор коллекции значений: несколько элементов структуры",
            ));
        }
        for f in elements(ex, &item, "Отбор")? {
            if used(ex, &f)? {
                return Err(no("генератор коллекции значений: отбор группировки"));
            }
        }
        plain(ex, &item)?;
        shown = Some(fields);
    }
    if shown.is_some() {
        plain(ex, settings)?;
    }
    Ok(shown.unwrap_or_default())
}

fn plain(ex: &mut Execution, owner: &Value) -> CallResult<()> {
    for o in order_items_of(ex, owner, "Порядок")? {
        if let OrderItem::Field(f, _) = o {
            return Err(no(&format!("генератор коллекции значений: порядок по {f}")));
        }
    }
    for a in elements(ex, owner, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("генератор коллекции значений: условное оформление"));
        }
    }
    Ok(())
}

struct Param {
    name: String,
    value: Value,
    live: Option<bool>,
}

fn plain_value(ex: &mut Execution, v: Value) -> CallResult<Value> {
    if is(&v, "StandardBeginningDate") {
        return get(ex, &v, "Дата");
    }
    Ok(v)
}

struct SchemaParam {
    name: String,
    expr: String,
    restricted: bool,
    always: bool,
    value: Value,
}

fn parameters(ex: &mut Execution, schema: &Value, settings: &Value) -> CallResult<Vec<Param>> {
    let mut given: Vec<(String, Value, bool)> = Vec::new();
    for item in elements(ex, settings, "ПараметрыДанных")? {
        let u = used(ex, &item)?;
        let name = path_of(&get(ex, &item, "Параметр")?, Kind::Parameter).unwrap_or_default();
        let v = get(ex, &item, "Значение")?;
        given.push((name, plain_value(ex, v)?, u));
    }
    let mut own = Vec::new();
    for p in items_of(ex, schema, "Параметры")? {
        own.push(SchemaParam {
            name: text(ex, &p, "Имя")?,
            expr: text(ex, &p, "Выражение")?.trim().to_string(),
            restricted: matches!(get(ex, &p, "ОграничениеИспользования")?, Value::Bool(true)),
            always: enum_name(&get(ex, &p, "Использование")?) == Some("Always"),
            value: get(ex, &p, "Значение")?,
        });
    }
    let mut out = Vec::new();
    for p in &own {
        let set = given.iter().find(|(n, _, _)| fold(n) == fold(&p.name));
        let computed = match p.expr.as_str() {
            "" => None,
            e => expression(ex, e, &own, &given)?,
        };
        let (value, live) = if let Some(v) = computed {
            (v, Some(true))
        } else if let Some((_, v, true)) = set {
            (v.clone(), Some(true))
        } else if p.restricted {
            (p.value.clone(), (!p.always).then_some(false))
        } else if p.always {
            let v = set.map_or_else(|| p.value.clone(), |(_, v, _)| v.clone());
            (v, p.expr.is_empty().then_some(true))
        } else {
            continue;
        };
        out.push(Param {
            name: p.name.clone(),
            value,
            live,
        });
    }
    for (name, value, u) in given {
        if u && !own.iter().any(|p| fold(&p.name) == fold(&name)) {
            out.push(Param {
                name,
                value,
                live: Some(true),
            });
        }
    }
    Ok(out)
}

fn expression(
    ex: &mut Execution,
    expr: &str,
    own: &[SchemaParam],
    given: &[(String, Value, bool)],
) -> CallResult<Option<Value>> {
    let unknown = || {
        no(&format!(
            "генератор коллекции значений: выражение параметра {expr}"
        ))
    };
    let body = expr.strip_prefix('&').ok_or_else(unknown)?;
    let (name, part) = match body.split_once('.') {
        Some((n, p)) => (n, Some(fold(p))),
        None => (body, None),
    };
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(unknown());
    }
    let source = own.iter().find(|p| fold(&p.name) == fold(name));
    if source.is_some_and(|p| !p.expr.is_empty()) {
        return Err(unknown());
    }
    let set = given.iter().find(|(n, _, _)| fold(n) == fold(name));
    let always = source.is_some_and(|p| p.always);
    let data = match set {
        Some((_, v, u)) if *u || always => Some(v.clone()),
        _ if always => source.map(|p| p.value.clone()),
        _ => None,
    };
    let Some(part) = part else {
        return Ok(data.or_else(|| source.filter(|p| p.restricted).map(|p| p.value.clone())));
    };
    let member = if part == fold("ДатаНачала") {
        "ДатаНачала"
    } else if part == fold("ДатаОкончания") {
        "ДатаОкончания"
    } else {
        return Err(unknown());
    };
    let Some(period) = data else {
        return Ok(None);
    };
    if !is(&period, "StandardPeriod") {
        return Err(unknown());
    }
    let v = get(ex, &period, member)?;
    Ok(filled(&v).then_some(v))
}

struct Generated {
    taken: Vec<String>,
    made: Vec<(String, Value)>,
    n: usize,
}

impl Generated {
    fn name(&mut self, v: Value) -> String {
        if let Some((n, _)) = self
            .made
            .iter()
            .find(|(_, m)| m.type_id() == v.type_id() && bsl_vm::ops::equal(m, &v))
        {
            return n.clone();
        }
        loop {
            self.n += 1;
            let name = match self.n {
                1 => "П".to_string(),
                n => format!("П{n}"),
            };
            if !self.taken.contains(&fold(&name)) {
                self.made.push((name.clone(), v));
                return name;
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Logic {
    And,
    Or,
    Not,
}

enum Cond {
    Item(String, String),
    Group(Logic, Vec<Cond>),
}

fn conditions(
    ex: &mut Execution,
    items: &[Value],
    generated: &mut Generated,
) -> CallResult<Vec<Cond>> {
    let mut out = Vec::new();
    for f in items {
        if !used(ex, f)? {
            continue;
        }
        if is(f, "DataCompositionFilterItemGroup") {
            let logic = match enum_name(&get(ex, f, "ТипГруппы")?) {
                Some("AndGroup") => Logic::And,
                Some("OrGroup") => Logic::Or,
                Some("NotGroup") => Logic::Not,
                _ => return Err(no("генератор коллекции значений: тип группы отбора")),
            };
            let inner = items_of(ex, f, "Элементы")?;
            let inner = conditions(ex, &inner, generated)?;
            if !inner.is_empty() {
                out.push(Cond::Group(logic, inner));
            }
            continue;
        }
        if !is(f, "DataCompositionFilterItem") {
            return Err(no("генератор коллекции значений: элемент отбора"));
        }
        let left = path_of(&get(ex, f, "ЛевоеЗначение")?, Kind::Field)
            .ok_or_else(|| no("отбор настроек не по полю"))?;
        let right = get(ex, f, "ПравоеЗначение")?;
        if path_of(&right, Kind::Field).is_some() {
            return Err(no("отбор настроек с полем справа"));
        }
        let kind = get(ex, f, "ВидСравнения")?;
        let kind = enum_name(&kind).unwrap_or_default();
        let (_, escape): (String, Option<Escape>) = condition_of(kind, PLACE, "П")?;
        let right = plain_value(ex, right)?;
        let right = match escape {
            Some(e) => escaped(e, &right)?,
            None => right,
        };
        let name = generated.name(right);
        out.push(Cond::Item(left, condition_of(kind, PLACE, &name)?.0));
    }
    Ok(out)
}

struct Column {
    path: String,
    name: String,
    item: ast::SelectItem,
}

fn data_set(
    ex: &mut Execution,
    schema: &Value,
    shown: &[String],
    params: &[Param],
    conds: &[Cond],
    generated: &[&str],
) -> CallResult<Option<(String, String)>> {
    let sets = items_of(ex, schema, "НаборыДанных")?;
    let [set] = sets.as_slice() else {
        return Err(no("генератор коллекции значений: не один набор данных"));
    };
    if !is(set, "DataCompositionSchemaDataSetQuery") {
        return Err(no("генератор коллекции значений: набор данных не запрос"));
    }
    if !matches!(
        get(ex, set, "АвтоЗаполнениеДоступныхПолей")?,
        Value::Bool(true)
    ) {
        return Err(no(
            "генератор коллекции значений: набор без автозаполнения полей",
        ));
    }
    let query = text(ex, set, "Запрос")?;
    let mut tree = parse(&query)?;
    let main = main_index(&tree)?;
    let deciding =
        |s: &Stmt| matches!(s, Stmt::Select(q) if q.operators.iter().any(optional_parts));
    if tree
        .batch
        .iter()
        .enumerate()
        .any(|(i, s)| i != main && deciding(s))
    {
        return Err(no(
            "генератор коллекции значений: блок {…} до главного запроса пакета",
        ));
    }
    let analysed = column_names(ex, &query);
    let Some(Stmt::Select(q)) = tree.batch.get_mut(main) else {
        return Err(no("пакет запросов без запроса выборки"));
    };
    if !q.order.is_empty() || q.autoorder {
        return Err(no("генератор коллекции значений: порядок запроса набора"));
    }
    let derived = std::mem::take(&mut q.names);
    let [op] = q.operators.as_mut_slice() else {
        return Err(no("объединение в запросе набора"));
    };
    if op.group.is_some() || !op.having.is_empty() || op.for_update.is_some() {
        return Err(no(
            "генератор коллекции значений: СГРУППИРОВАТЬ ПО запроса набора",
        ));
    }
    let names: Vec<Option<String>> = match analysed {
        Some(n) if n.len() == op.fields.len() => n.into_iter().map(Some).collect(),
        _ => derived,
    };
    let mut columns = Vec::new();
    for (item, name) in std::mem::take(&mut op.fields).into_iter().zip(names) {
        let name = name.ok_or_else(|| no("поле запроса без имени"))?;
        columns.push(Column {
            path: name.clone(),
            name,
            item,
        });
    }
    let mut foreign = Vec::new();
    for f in items_of(ex, set, "Поля")? {
        let (path, field) = (text(ex, &f, "ПутьКДанным")?, text(ex, &f, "Поле")?);
        match columns.iter_mut().find(|c| fold(&c.name) == fold(&field)) {
            Some(c) => c.path = path,
            None => foreign.push(path),
        }
    }
    for (list, what) in [
        ("ВычисляемыеПоля", "вычисляемое поле"),
        ("ПоляИтога", "ресурс"),
    ] {
        for f in items_of(ex, schema, list)? {
            let path = text(ex, &f, "ПутьКДанным")?;
            if shown.iter().any(|s| under(s, &path)) || named(conds, &path) {
                return Err(no(&format!("генератор коллекции значений: {what} {path}")));
            }
        }
    }

    let mut kept = vec![false; columns.len()];
    for s in shown {
        special(s)?;
        if let Some(i) = columns.iter().position(|c| fold(&c.path) == fold(s)) {
            if let Some(k) = kept.get_mut(i) {
                *k = true;
            }
        } else if columns.iter().any(|c| under(s, &c.path)) || foreign.iter().any(|p| under(s, p)) {
            return Err(no(&format!(
                "генератор коллекции значений: выбрано поле {s}"
            )));
        }
    }
    if !kept.contains(&true) {
        return Ok(None);
    }

    for b in std::mem::take(&mut op.dcs) {
        let list = match b.kind {
            ast::DcsKind::Where(l) => l,
            ast::DcsKind::Select(_) => continue,
            _ => return Err(no("генератор коллекции значений: блок {…} запроса набора")),
        };
        if list.unresolved_tail.is_some() {
            return Err(no("необязательный блок запроса набора"));
        }
        for i in list.items {
            if i.star.is_some() || i.nested.is_some() || !i.dcs.is_empty() {
                return Err(no("генератор коллекции значений: поля в {ГДЕ …}"));
            }
            if optional_stays(&i.expr, params)? {
                let mut e = bare(i.expr);
                if let ExprKind::Chain { rest, .. } = &mut e.kind {
                    rest.iter_mut().for_each(|o| o.op_span = UNSPLIT);
                }
                op.filter.push(e);
            }
        }
    }
    let mut dotted = false;
    for c in conds {
        let e = condition(c, &columns, &foreign, &mut dotted)?;
        op.filter.push(e);
    }
    op.fields = columns
        .into_iter()
        .zip(&kept)
        .filter(|(_, k)| **k)
        .map(|(c, _)| {
            let mut item = c.item;
            if item.alias.is_none() {
                item.alias = Some(alias(&c.name));
            }
            item
        })
        .collect();
    let kept_names = op
        .fields
        .iter()
        .map(|i| i.alias.as_ref().map(|a| a.name.text.to_string()))
        .collect();
    drop_joins(op)?;
    q.names = kept_names;
    let mut out = query_builder::pretty(
        &query_builder::to_ast(&tree, query_builder::Conventions::OneC),
        ScriptVariant::Russian,
    );
    for name in generated {
        let list = format!("(&{name})");
        if !query.contains(&list) {
            for word in ["В", "В ИЕРАРХИИ"] {
                out = out.replace(&format!(" {word}{list}"), &format!(" {word} {list}"));
            }
        }
    }
    if dotted && column_names(ex, &query).is_some() && column_names(ex, &out).is_none() {
        return Err(no("генератор коллекции значений: поле отбора через точку"));
    }
    Ok(Some((text(ex, set, "Имя")?, out)))
}

fn not_found(path: &str) -> CallError {
    let cause = HostError::text(
        &format!("Поле не найдено \"{path}\""),
        &format!("Field not found \"{path}\""),
    );
    HostError::text("Ошибка компоновки макета", "Error in template composition")
        .caused_by(bsl_vm::Cause::Host(Box::new(cause)))
        .into()
}

fn filter_fields(ex: &mut Execution, schema: &Value, conds: &[Cond]) -> CallResult<()> {
    fn paths<'a>(conds: &'a [Cond], out: &mut Vec<&'a str>) {
        for c in conds {
            match c {
                Cond::Item(p, _) => out.push(p),
                Cond::Group(_, inner) => paths(inner, out),
            }
        }
    }
    let mut asked = Vec::new();
    paths(conds, &mut asked);
    if asked.is_empty() {
        return Ok(());
    }
    let mut known: Vec<String> = Vec::new();
    for list in ["ВычисляемыеПоля", "ПоляИтога"] {
        for f in items_of(ex, schema, list)? {
            known.push(text(ex, &f, "ПутьКДанным")?);
        }
    }
    let mut listed = true;
    for set in items_of(ex, schema, "НаборыДанных")? {
        if is(&set, "DataCompositionSchemaDataSetUnion") {
            listed = false;
            continue;
        }
        for f in items_of(ex, &set, "Поля")? {
            known.push(text(ex, &f, "ПутьКДанным")?);
        }
        if is(&set, "DataCompositionSchemaDataSetQuery") {
            let query = text(ex, &set, "Запрос")?;
            match column_names(ex, &query) {
                Some(n) => known.extend(n),
                None => {
                    let tree = parse(&query)?;
                    match tree.batch.get(main_index(&tree)?) {
                        Some(Stmt::Select(q)) => known.extend(q.names.iter().flatten().cloned()),
                        _ => listed = false,
                    }
                }
            }
        }
    }
    for p in asked {
        special(p)?;
        if !known.iter().any(|k| under(p, k)) {
            return Err(if listed {
                not_found(p)
            } else {
                no(&format!("генератор коллекции значений: отбор по {p}"))
            });
        }
    }
    Ok(())
}

fn alias(name: &str) -> ast::Alias {
    ast::Alias {
        name: ident(name),
        as_kw: Some(SP),
    }
}

fn ident(name: &str) -> ast::Ident {
    ast::Ident {
        text: name.into(),
        span: SP,
    }
}

fn under(p: &str, head: &str) -> bool {
    let (p, head) = (fold(p), fold(head));
    p.strip_prefix(head.as_str())
        .is_some_and(|r| r.is_empty() || r.starts_with('.'))
}

fn named(conds: &[Cond], path: &str) -> bool {
    conds.iter().any(|c| match c {
        Cond::Item(p, _) => under(p, path),
        Cond::Group(_, inner) => named(inner, path),
    })
}

fn special(path: &str) -> CallResult<()> {
    for head in [
        "ПользовательскиеПоля",
        "UserFields",
        "СистемныеПоля",
        "SystemFields",
        "ПараметрыДанных",
        "DataParameters",
    ] {
        if under(path, head) {
            return Err(no(&format!("генератор коллекции значений: поле {path}")));
        }
    }
    Ok(())
}

fn optional_stays(e: &Expr, params: &[Param]) -> CallResult<bool> {
    let mut names = Vec::new();
    walk(e, &mut |e| {
        if let ExprKind::Param(p) = &e.kind {
            names.push(fold(&p.name.text));
        }
    })?;
    let mut unknown = false;
    for p in params.iter().filter(|p| names.contains(&fold(&p.name))) {
        match p.live {
            Some(true) => return Ok(true),
            Some(false) => {}
            None => unknown = true,
        }
    }
    if unknown {
        return Err(no(
            "условие необязательного блока с параметром, используемым всегда",
        ));
    }
    Ok(false)
}

fn bare(mut e: Expr) -> Expr {
    while let ExprKind::Paren(inner) = e.kind {
        e = *inner;
    }
    e
}

fn paren(e: Expr) -> Expr {
    Expr {
        kind: ExprKind::Paren(Box::new(e)),
        span: SP,
    }
}

fn condition(
    c: &Cond,
    columns: &[Column],
    foreign: &[String],
    dotted: &mut bool,
) -> CallResult<Expr> {
    match c {
        Cond::Item(path, over) => {
            let mut s = parse(&format!("ВЫБРАТЬ 1 ГДЕ {over}"))?;
            let mut e = one_select(&mut s)?
                .filter
                .pop()
                .ok_or_else(|| no("условие отбора"))?;
            let comparison = matches!(e.kind, ExprKind::Compare { .. });
            let left = left_side(path, columns, foreign, comparison, dotted)?;
            place(&mut e, left);
            Ok(e)
        }
        Cond::Group(logic, inner) => {
            let mut list = Vec::with_capacity(inner.len());
            for c in inner {
                list.push(condition(c, columns, foreign, dotted)?);
            }
            let one = list.len() == 1;
            let op = if *logic == Logic::Or {
                BinOp::Or
            } else {
                BinOp::And
            };
            let mut list = list.into_iter();
            let first = list.next().ok_or_else(|| no("пустая группа отбора"))?;
            let joined = if one {
                first
            } else {
                Expr {
                    kind: ExprKind::Chain {
                        first: Box::new(first),
                        rest: list
                            .map(|expr| ast::ChainOp {
                                op,
                                op_span: UNSPLIT,
                                expr,
                            })
                            .collect(),
                    },
                    span: SP,
                }
            };
            if *logic != Logic::Not {
                return Ok(joined);
            }
            let joined = if matches!(joined.kind, ExprKind::Chain { .. }) {
                paren(joined)
            } else {
                joined
            };
            Ok(Expr {
                kind: ExprKind::Unary {
                    op: UnOp::Not,
                    op_span: SP,
                    expr: Box::new(joined),
                },
                span: SP,
            })
        }
    }
}

fn place(e: &mut Expr, left: Expr) {
    match &mut e.kind {
        ExprKind::Unary { expr, .. } | ExprKind::Paren(expr) => place(expr, left),
        ExprKind::Compare { l, .. } | ExprKind::In { l, .. } | ExprKind::Like { l, .. } => {
            **l = left;
        }
        _ => *e = left,
    }
}

fn left_side(
    path: &str,
    columns: &[Column],
    foreign: &[String],
    comparison: bool,
    dotted: &mut bool,
) -> CallResult<Expr> {
    special(path)?;
    if foreign.iter().any(|p| under(path, p)) {
        return Err(no(&format!(
            "генератор коллекции значений: отбор по {path}"
        )));
    }
    let found = columns
        .iter()
        .filter(|c| under(path, &c.path))
        .max_by_key(|c| c.path.chars().count());
    let Some(c) = found else {
        if columns.iter().any(|c| under(path, &c.name)) {
            return Err(no(&format!(
                "генератор коллекции значений: отбор по {path}"
            )));
        }
        return Err(not_found(path));
    };
    let ast::ItemKind::Expr(e) = &c.item.kind else {
        return Err(no("поле отбора не выражение"));
    };
    let e = bare(e.clone());
    let rest: Vec<ast::Ident> = path
        .split('.')
        .skip(c.path.split('.').count())
        .map(ident)
        .collect();
    if !rest.is_empty() {
        *dotted = true;
        if let ExprKind::Path(mut p) = e.kind {
            p.parts.extend(rest);
            return Ok(Expr {
                kind: ExprKind::Path(p),
                span: SP,
            });
        }
        return Ok(Expr {
            kind: ExprKind::Deref {
                expr: Box::new(paren(e)),
                deref: rest,
            },
            span: SP,
        });
    }
    let condition = match &e.kind {
        ExprKind::In { .. }
        | ExprKind::IsNull { .. }
        | ExprKind::Between { .. }
        | ExprKind::Like { .. }
        | ExprKind::Refs { .. } => true,
        ExprKind::Unary { op, .. } => *op == UnOp::Not,
        ExprKind::Chain { rest, .. } => rest
            .first()
            .is_some_and(|o| matches!(o.op, BinOp::And | BinOp::Or)),
        _ => false,
    };
    if !comparison && (condition || matches!(e.kind, ExprKind::Compare { .. })) {
        return Err(no(&format!(
            "генератор коллекции значений: вид сравнения отбора по условию {path}"
        )));
    }
    Ok(if condition || matches!(e.kind, ExprKind::Cast { .. }) {
        paren(e)
    } else {
        e
    })
}

fn walk(e: &Expr, f: &mut dyn FnMut(&Expr)) -> CallResult<()> {
    f(e);
    let query = || no("генератор коллекции значений: подзапрос в выражении запроса набора");
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Param(_)
        | ExprKind::Path(_)
        | ExprKind::TypeOf { .. }
        | ExprKind::Value { .. } => {}
        ExprKind::Dcs(_) => return Err(no("необязательный блок запроса набора")),
        ExprKind::Chain { first, rest } => {
            walk(first, f)?;
            for o in rest {
                walk(&o.expr, f)?;
            }
        }
        ExprKind::Unary { expr, .. }
        | ExprKind::Cast { expr, .. }
        | ExprKind::Deref { expr, .. }
        | ExprKind::Paren(expr) => walk(expr, f)?,
        ExprKind::Compare { l, r, .. } => {
            walk(l, f)?;
            walk(r, f)?;
        }
        ExprKind::In { l, rhs, .. } => {
            walk(l, f)?;
            match rhs {
                InRhs::List(v) => {
                    for x in v {
                        walk(x, f)?;
                    }
                }
                InRhs::Query(_) => return Err(query()),
            }
        }
        ExprKind::Between { l, lo, hi, .. } => {
            walk(l, f)?;
            walk(lo, f)?;
            walk(hi, f)?;
        }
        ExprKind::IsNull { l, .. } | ExprKind::Refs { l, .. } => walk(l, f)?,
        ExprKind::Like { l, pattern, .. } => {
            walk(l, f)?;
            walk(pattern, f)?;
        }
        ExprKind::Tuple(v) | ExprKind::DateTime { args: v, .. } => {
            for x in v {
                walk(x, f)?;
            }
        }
        ExprKind::Case {
            operand,
            whens,
            else_,
            ..
        } => {
            for x in operand.iter().chain(else_) {
                walk(x, f)?;
            }
            for w in whens {
                walk(&w.cond, f)?;
                walk(&w.then, f)?;
            }
        }
        ExprKind::Func { args, .. } => {
            if let FuncArgs::List(v) = args {
                for x in v {
                    walk(x, f)?;
                }
            }
        }
    }
    Ok(())
}

fn optional_parts(op: &Operator) -> bool {
    fn source(s: &Source) -> bool {
        s.joins.iter().any(|j| j.optional || source(&j.right))
            || matches!(&s.table, Table::Subquery(q)
                if !q.dcs.is_empty() || q.operators.iter().any(optional_parts))
    }
    !op.dcs.is_empty() || op.sources.iter().any(source)
}

fn alias_of(s: &Source) -> Option<String> {
    match (&s.alias, &s.table) {
        (Some(a), _) => Some(fold(&a.name.text)),
        (None, Table::Named { path, .. }) => path.parts.last().map(|p| fold(&p.text)),
        _ => None,
    }
}

fn aliases(s: &Source, out: &mut Vec<String>) {
    out.extend(alias_of(s));
    for j in &s.joins {
        aliases(&j.right, out);
    }
}

fn drop_joins(op: &mut Operator) -> CallResult<()> {
    let subquery = |s: &Source| {
        fn any(s: &Source) -> bool {
            matches!(&s.table, Table::Subquery(q)
                if !q.dcs.is_empty() || q.operators.iter().any(optional_parts))
                || s.joins.iter().any(|j| any(&j.right))
        }
        any(s)
    };
    if op.sources.iter().any(subquery) {
        return Err(no(
            "генератор коллекции значений: блок {…} во вложенном запросе",
        ));
    }
    if !optional_parts(op) {
        return Ok(());
    }
    let mut all = Vec::new();
    for s in &op.sources {
        aliases(s, &mut all);
    }
    let mut heads: Vec<Option<String>> = Vec::new();
    let mut note = |e: &Expr| {
        if let ExprKind::Path(p) = &e.kind {
            heads.push(
                p.parts
                    .first()
                    .filter(|_| p.parts.len() > 1)
                    .map(|i| fold(&i.text)),
            );
        }
    };
    for f in &op.fields {
        let ast::ItemKind::Expr(e) = &f.kind else {
            return Err(no("поле запроса набора не выражение"));
        };
        walk(e, &mut note)?;
    }
    for e in &op.filter {
        walk(e, &mut note)?;
    }
    let mut wanted = Vec::new();
    for h in heads {
        let h = h
            .filter(|h| all.contains(h))
            .ok_or_else(|| no("генератор коллекции значений: поле запроса без источника"))?;
        wanted.push(h);
    }
    for s in &mut op.sources {
        drop_in(s, &wanted);
    }
    let mut left = Vec::new();
    for s in &op.sources {
        aliases(s, &mut left);
    }
    let gone: Vec<String> = all.into_iter().filter(|a| !left.contains(a)).collect();
    if !gone.is_empty() {
        for s in &op.sources {
            conditions_stand(s, &gone)?;
        }
    }
    Ok(())
}

fn drop_in(s: &mut Source, wanted: &[String]) {
    let mut blocks: Vec<Vec<Join>> = Vec::new();
    for j in std::mem::take(&mut s.joins) {
        match blocks.last_mut() {
            Some(b) if j.same_block => b.push(j),
            _ => blocks.push(vec![j]),
        }
    }
    for b in blocks {
        let mut names = Vec::new();
        for j in &b {
            aliases(&j.right, &mut names);
        }
        let optional = b.iter().any(|j| j.optional);
        if optional && !names.iter().any(|n| wanted.contains(n)) {
            continue;
        }
        for mut j in b {
            j.optional = false;
            j.same_block = false;
            drop_in(&mut j.right, wanted);
            s.joins.push(j);
        }
    }
}

fn conditions_stand(s: &Source, gone: &[String]) -> CallResult<()> {
    for j in &s.joins {
        let mut hit = false;
        for c in &j.on {
            walk(&c.expr, &mut |e| {
                if let ExprKind::Path(p) = &e.kind {
                    hit |= p
                        .parts
                        .first()
                        .is_some_and(|i| gone.contains(&fold(&i.text)));
                }
            })?;
        }
        if hit {
            return Err(no(
                "генератор коллекции значений: соединение с выброшенной таблицей",
            ));
        }
        conditions_stand(&j.right, gone)?;
    }
    Ok(())
}
