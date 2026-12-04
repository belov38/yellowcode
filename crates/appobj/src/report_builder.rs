use crate::meta::member_name;
use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId,
    TypeIdx, TypeImpl, Value,
};
use platform_catalog::catalog;
use query_syntax::ast::{self, DcsKind, ExprKind, Stmt};
use query_syntax::lang::{Lang, ScriptVariant};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

const BUILDER: &str = "ПостроительОтчета";
const FILTER: &str = "Отбор";
const ITEM: &str = "ЭлементОтбора";
const BAD_VALUE_KIND: (&str, &str) = ("Неверный тип значения", "Bad value type");

fn refuse(ty: &str, member: &str) -> CallError {
    HostError::not_implemented(ty, member).into()
}

fn ru(t: TypeIdx, m: MemberId) -> String {
    member_name(catalog(), t, m).map_or_else(|| m.0.to_string(), |(_, r, _)| r.to_string())
}

fn en(t: TypeIdx, m: MemberId) -> &'static str {
    member_name(catalog(), t, m).map_or("", |(_, _, e)| e)
}

#[derive(Clone)]
struct Field {
    expr: String,
    name: String,
    star: bool,
}

#[derive(Clone, Default)]
struct Parsed {
    text: String,
    where_at: usize,
    has_where: bool,
    fields: Vec<Field>,
    sources: Vec<(String, Vec<String>)>,
}

fn add_sources(src: &ast::Source, out: &mut Vec<(String, Vec<String>)>) {
    if let ast::TableRef::Named { path, .. } = &src.table {
        let parts: Vec<String> = path.parts.iter().map(|p| p.text.to_string()).collect();
        let alias = src
            .alias
            .as_ref()
            .map(|a| a.name.text.to_string())
            .or_else(|| parts.last().cloned())
            .unwrap_or_default();
        out.push((fold_name(&alias), parts));
    }
    for j in &src.joins {
        add_sources(&j.right, out);
    }
}

fn parse(text: &str) -> CallResult<Parsed> {
    if text.trim().is_empty() {
        return Err(syntax(
            text,
            query_syntax::parse_batch(text, query_syntax::ParseMode::Dcs).err(),
        ));
    }
    let batch = query_syntax::parse_batch(text, query_syntax::ParseMode::Dcs)
        .map_err(|e| syntax(text, Some(e)))?;
    let [Stmt::Query(q)] = batch.stmts.as_slice() else {
        return Err(refuse(BUILDER, "Текст: не один запрос"));
    };
    let q = &q.query;
    let [sel] = q.parts.as_slice() else {
        return Err(refuse(BUILDER, "Текст: объединение"));
    };
    if !q.dcs.is_empty() {
        return Err(refuse(BUILDER, "Текст: блок уровня запроса"));
    }
    if sel.into.is_some() {
        return Err(refuse(BUILDER, "Текст: ПОМЕСТИТЬ"));
    }
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let mut fields = Vec::new();
    for b in &sel.dcs {
        let DcsKind::Where(list) = &b.kind else {
            return Err(refuse(BUILDER, "Текст: блок кроме {ГДЕ}"));
        };
        for it in &list.items {
            if it.nested.is_some() || !it.dcs.is_empty() || it.dir.is_some() {
                return Err(refuse(BUILDER, "Текст: элемент {ГДЕ}"));
            }
            let expr = it.expr.span.text(text).to_string();
            let name = match (&it.alias, &it.expr.kind) {
                (Some(a), _) => a.name.text.to_string(),
                (None, ExprKind::Path(p)) => p
                    .parts
                    .last()
                    .map(|i| i.text.to_string())
                    .unwrap_or_default(),
                _ => return Err(refuse(BUILDER, "Текст: элемент {ГДЕ} без имени")),
            };
            fields.push(Field {
                expr,
                name,
                star: it.star.is_some(),
            });
        }
        cuts.push((b.span.start as usize, b.span.end as usize));
    }
    let (where_at, has_where) = match &sel.where_ {
        Some(w) => (w.expr.span.end as usize, true),
        None => {
            let next = [
                sel.group_by.as_ref().map(|g| g.kw.start as usize),
                sel.having.as_ref().map(|h| h.kw.start as usize),
            ]
            .into_iter()
            .flatten()
            .min();
            if next.is_some()
                || sel.into.is_some()
                || sel.for_update.is_some()
                || sel.index_by.is_some()
            {
                return Err(refuse(
                    BUILDER,
                    "Текст: условие без ГДЕ перед другими частями",
                ));
            }
            (q.span.end as usize, false)
        }
    };
    let mut out = String::with_capacity(text.len());
    let mut at = 0usize;
    let shift = |pos: usize, cuts: &[(usize, usize)]| -> usize {
        pos - cuts
            .iter()
            .filter(|(s, e)| *e <= pos && *s < pos)
            .map(|(s, e)| e - s)
            .sum::<usize>()
    };
    for (s, e) in &cuts {
        out.push_str(text.get(at..*s).unwrap_or(""));
        at = *e;
    }
    out.push_str(text.get(at..).unwrap_or(""));
    let where_at = shift(where_at.min(text.len()), &cuts).min(out.trim_end().len());
    let mut sources = Vec::new();
    for src in sel.from.iter().flat_map(|f| f.sources.iter()) {
        add_sources(src, &mut sources);
    }
    Ok(Parsed {
        sources,
        where_at,
        has_where,
        fields,
        text: out,
    })
}

fn syntax(text: &str, e: Option<query_syntax::diag::SyntaxError>) -> CallError {
    match e {
        Some(e) => HostError::text(
            &e.render(text, Lang::Ru, ScriptVariant::Russian),
            &e.render(text, Lang::En, ScriptVariant::English),
        )
        .into(),
        None => refuse(BUILDER, "Текст: пустой"),
    }
}

pub(crate) struct Builder {
    ty: TypeIdx,
    text: RefCell<String>,
    parsed: RefCell<Option<Parsed>>,
    filter: Rc<Filter>,
}

pub(crate) struct Filter {
    ty: TypeIdx,
    app: std::sync::Weak<crate::Application>,
    items: RefCell<Vec<Rc<Item>>>,
    parsed: RefCell<Option<Parsed>>,
}

pub(crate) struct Item {
    ty: TypeIdx,
    name: String,
    path: String,
    expr: String,
    used: Cell<bool>,
    kind: RefCell<Value>,
    value: RefCell<Value>,
    types: Value,
}

fn comparison(name: &str) -> Value {
    catalog()
        .find_type("ComparisonType")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, name))
        .unwrap_or(Value::Undefined)
}

fn comparison_name(v: &Value) -> Option<&'static str> {
    bsl_stdlib::enums::as_enum_value(v).map(|e| e.name_en())
}

impl HostObject for Builder {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match en(self.ty, m) {
            "Text" => Ok(Value::from(self.text.borrow().as_str())),
            "Filter" => Ok(Value::Object(self.filter.clone())),
            _ => Err(refuse(BUILDER, &ru(self.ty, m))),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        if en(self.ty, m) != "Text" {
            return Err(refuse(BUILDER, &ru(self.ty, m)));
        }
        let Value::String(s) = &v else {
            return Err(refuse(BUILDER, "Текст: не строка"));
        };
        let text = s.to_string_lossy();
        let parsed = parse(&text)?;
        *self.text.borrow_mut() = text;
        *self.parsed.borrow_mut() = Some(parsed.clone());
        *self.filter.parsed.borrow_mut() = Some(parsed);
        self.filter.items.borrow_mut().clear();
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match en(self.ty, m) {
            "FillSettings" => {
                if !self.filter.items.borrow().is_empty() {
                    return Err(refuse(BUILDER, "ЗаполнитьНастройки: отбор не пуст"));
                }
                Ok(Value::Undefined)
            }
            "GetQuery" => self.query(ex),
            _ => Err(refuse(BUILDER, &ru(self.ty, m))),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

impl Builder {
    fn query(&self, ex: &mut Execution) -> CallResult<Value> {
        let parsed = match self.parsed.borrow().clone() {
            Some(p) => p,
            None => parse(&self.text.borrow())?,
        };
        let mut conds = Vec::new();
        let mut params = Vec::new();
        for it in self.filter.items.borrow().iter().filter(|i| i.used.get()) {
            let n = params.len() + 1;
            let cond = match comparison_name(&it.kind.borrow()) {
                Some("Equal") => format!("{} = &Параметр{n}", it.expr),
                Some("InList") => format!("{} В (&Параметр{n})", it.expr),
                _ => return Err(refuse(ITEM, "ВидСравнения: кроме Равно и ВСписке")),
            };
            conds.push(cond);
            params.push((format!("Параметр{n}"), it.value.borrow().clone()));
        }
        let mut text = parsed.text.clone();
        if !conds.is_empty() {
            let add = if parsed.has_where {
                format!("\n\tИ {}", conds.join("\n\tИ "))
            } else {
                format!("\nГДЕ\n\t{}", conds.join("\n\tИ "))
            };
            text.insert_str(parsed.where_at.min(text.len()), &add);
        }
        let mut text = formatted(ex, &text)?;
        for (n, it) in self
            .filter
            .items
            .borrow()
            .iter()
            .filter(|i| i.used.get())
            .enumerate()
        {
            if comparison_name(&it.kind.borrow()) == Some("InList") {
                let n = n + 1;
                text = text.replace(
                    &format!("{} В(&Параметр{n})", it.expr),
                    &format!("{} В (&Параметр{n})", it.expr),
                );
            }
        }
        let q = ex
            .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])
            .map_err(CallError::Exc)?;
        for (name, v) in params {
            ex.call_method(
                &q,
                "УстановитьПараметр",
                &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
                false,
            )?;
        }
        Ok(q)
    }
}

fn formatted(ex: &mut Execution, text: &str) -> CallResult<String> {
    let schema = ex
        .construct_by_name("СхемаЗапроса", &mut [])
        .map_err(CallError::Exc)?;
    ex.call_method(
        &schema,
        "УстановитьТекстЗапроса",
        &mut [Arg::Val(Value::from(text))],
        false,
    )?;
    match ex.call_method(&schema, "ПолучитьТекстЗапроса", &mut [], true)? {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Err(refuse(BUILDER, "ПолучитьЗапрос: текст схемы запроса")),
    }
}

impl HostObject for Filter {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(FILTER, &ru(self.ty, m)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(FILTER, &ru(self.ty, m)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match en(self.ty, m) {
            "Count" => Ok(Value::from(
                i64::try_from(self.items.borrow().len()).unwrap_or(i64::MAX),
            )),
            "Find" => {
                let want = match bsl_stdlib::bind::arg_value(ex, args.first())? {
                    Value::String(s) => fold_name(&s.to_string_lossy()),
                    _ => return Err(refuse(FILTER, "Найти: не строка")),
                };
                Ok(self
                    .items
                    .borrow()
                    .iter()
                    .find(|i| fold_name(&i.name) == want)
                    .map_or(Value::Undefined, |i| Value::Object(i.clone())))
            }
            "Add" => self.add(ex, args),
            _ => Err(refuse(FILTER, &ru(self.ty, m))),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = bsl_stdlib::bind::arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?;
        usize::try_from(i)
            .ok()
            .and_then(|i| self.items.borrow().get(i).cloned())
            .map(|i| Value::Object(i))
            .ok_or_else(|| HostError::key("bsl:IDS_RTE_INDEX_OFFBOUND").into())
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.borrow().len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.items
            .borrow()
            .get(i)
            .cloned()
            .map(|i| Value::Object(i))
            .ok_or_else(|| HostError::key("bsl:IDS_RTE_INDEX_OFFBOUND").into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

impl Filter {
    fn add(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let path = match bsl_stdlib::bind::arg_value(ex, args.first())? {
            Value::String(s) => s.to_string_lossy(),
            _ => return Err(refuse(FILTER, "Добавить: путь не строкой")),
        };
        let name = match args.get(1) {
            Some(a) if !matches!(a, Arg::Omitted) => {
                match bsl_stdlib::bind::arg_value(ex, Some(a))? {
                    Value::String(s) => s.to_string_lossy(),
                    _ => return Err(refuse(FILTER, "Добавить: имя не строкой")),
                }
            }
            _ => path.replace('.', ""),
        };
        if args.len() > 2 {
            return Err(refuse(FILTER, "Добавить: представление"));
        }
        let parsed = self
            .parsed
            .borrow()
            .clone()
            .ok_or_else(|| refuse(FILTER, "Добавить: без текста построителя"))?;
        let (head, rest) = match path.split_once('.') {
            Some((h, r)) => (h, Some(r)),
            None => (path.as_str(), None),
        };
        let field = parsed
            .fields
            .iter()
            .find(|f| fold_name(&f.name) == fold_name(head) && (rest.is_none() || f.star))
            .ok_or_else(|| CallError::from(value_mismatch_1()))?;
        let expr = match rest {
            Some(r) => format!("{}.{r}", field.expr),
            None => field.expr.clone(),
        };
        let app = self
            .app
            .upgrade()
            .ok_or_else(|| refuse(FILTER, "Добавить: приложение закрыто"))?;
        let types = field_type(ex, &app, &parsed, &expr)?;
        let ty = catalog()
            .find_type("FilterItem")
            .ok_or_else(|| refuse(ITEM, "Новый"))?;
        let item = Rc::new(Item {
            ty,
            name,
            path,
            expr,
            used: Cell::new(false),
            kind: RefCell::new(comparison("Equal")),
            value: RefCell::new(Value::Undefined),
            types,
        });
        self.items.borrow_mut().push(item.clone());
        Ok(Value::Object(item))
    }
}

fn value_mismatch_1() -> HostError {
    let key = bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(key);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key,
        args: vec!["1".to_string()],
        suffix: String::new(),
    });
    e
}

fn field_type(
    ex: &mut Execution,
    app: &crate::Application,
    parsed: &Parsed,
    expr: &str,
) -> CallResult<Value> {
    let ctx = app.query_ctx().map_err(CallError::from)?;
    let schema = ctx.schema.as_schema();
    let unknown = || refuse(ITEM, "ТипЗначения: поле не в схеме запроса");
    let mut parts = expr.split('.').map(str::trim);
    let alias = fold_name(parts.next().unwrap_or(""));
    let (_, path) = parsed
        .sources
        .iter()
        .find(|(a, _)| *a == alias)
        .ok_or_else(unknown)?;
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    let mut tables = vec![schema.find_table(&path).ok_or_else(unknown)?];
    let mut ty: Option<query_ir::QType> = None;
    for part in parts {
        if let Some(t) = ty.take() {
            tables = t
                .refs
                .iter()
                .filter_map(|r| schema.object_table(schema.ref_info(*r).object))
                .collect();
        }
        let key = fold_name(part);
        let mut found: Option<query_ir::QType> = None;
        for t in &tables {
            let Some(f) = schema
                .find_field_folded(*t, &key)
                .and_then(|f| schema.field(*t, f))
            else {
                continue;
            };
            found = Some(match found {
                None => f.ty.clone(),
                Some(mut acc) => {
                    acc.refs.extend(f.ty.refs.iter().copied());
                    acc.refs.sort_unstable();
                    acc.refs.dedup();
                    acc
                }
            });
        }
        ty = Some(found.ok_or_else(unknown)?);
    }
    let ty = ty.ok_or_else(unknown)?;
    let mut names: Vec<String> = Vec::new();
    if ty.boolean {
        names.push("Булево".into());
    }
    if ty.number.is_some() {
        names.push("Число".into());
    }
    if ty.string.is_some() {
        names.push("Строка".into());
    }
    if ty.date.is_some() {
        names.push("Дата".into());
    }
    if !ty.others.is_empty() {
        return Err(refuse(
            ITEM,
            "ТипЗначения: тип поля кроме примитивов и ссылок",
        ));
    }
    names.extend(ty.refs.iter().map(|r| schema.ref_info(*r).xml_name.clone()));
    let array = ex
        .construct_by_name("Массив", &mut [])
        .map_err(CallError::Exc)?;
    for n in names {
        let t = ex
            .call_global("Тип", &mut [Arg::Val(Value::from(n.as_str()))])
            .map_err(CallError::Exc)?;
        ex.call_method(&array, "Добавить", &mut [Arg::Val(t)], false)?;
    }
    ex.construct_by_name("ОписаниеТипов", &mut [Arg::Val(array)])
        .map_err(CallError::Exc)
}

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match en(self.ty, m) {
            "Name" => Ok(Value::from(self.name.as_str())),
            "DataPath" => Ok(Value::from(self.path.as_str())),
            "Use" => Ok(Value::Bool(self.used.get())),
            "ComparisonType" => Ok(self.kind.borrow().clone()),
            "Value" => Ok(self.value.borrow().clone()),
            "ValueType" => Ok(self.types.clone()),
            _ => Err(refuse(ITEM, &ru(self.ty, m))),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match en(self.ty, m) {
            "Use" => {
                self.used
                    .set(bsl_stdlib::bind::arg_bool(ex, Some(&Arg::Val(v)))?);
                Ok(())
            }
            "ComparisonType" => match comparison_name(&v) {
                Some("Equal" | "InList") => {
                    *self.kind.borrow_mut() = v;
                    Ok(())
                }
                _ => Err(refuse(ITEM, "ВидСравнения: кроме Равно и ВСписке")),
            },
            "Value" => {
                self.check(ex, &v)?;
                *self.value.borrow_mut() = v;
                Ok(())
            }
            _ => Err(refuse(ITEM, &ru(self.ty, m))),
        }
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(ITEM, &ru(self.ty, m)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

impl Item {
    fn check(&self, ex: &mut Execution, v: &Value) -> CallResult<()> {
        let ty = ex
            .call_global("ТипЗнч", &mut [Arg::Val(v.clone())])
            .map_err(CallError::Exc)?;
        let list = catalog().find_type("ValueList").map(TypeId::of_catalog);
        let is_list = v
            .as_object()
            .is_some_and(|o| Some(HostObject::type_id(o.as_ref())) == list);
        let ok = match comparison_name(&self.kind.borrow()) {
            Some("InList") if is_list => true,
            Some("InList") => return Err(refuse(ITEM, "Значение: ВСписке не списком")),
            _ if is_list => false,
            _ => bsl_vm::ops::equal(
                &ex.call_method(&self.types, "СодержитТип", &mut [Arg::Val(ty)], true)?,
                &Value::Bool(true),
            ),
        };
        if ok {
            Ok(())
        } else {
            Err(HostError::text(BAD_VALUE_KIND.0, BAD_VALUE_KIND.1).into())
        }
    }
}

pub(crate) fn register(app: &std::sync::Arc<crate::Application>, reg: &mut Registry) {
    let weak = std::sync::Arc::downgrade(app);
    let (Some(ty), Some(fty)) = (
        catalog().find_type("ReportBuilder"),
        catalog().find_type("Filter"),
    ) else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| {
                let b = Rc::new(Builder {
                    ty,
                    text: RefCell::new(String::new()),
                    parsed: RefCell::new(None),
                    filter: Rc::new(Filter {
                        ty: fty,
                        app: weak.clone(),
                        items: RefCell::new(Vec::new()),
                        parsed: RefCell::new(None),
                    }),
                });
                if let Some(a) = args.first().filter(|a| !matches!(a, Arg::Omitted)) {
                    let v = bsl_stdlib::bind::arg_value(ex, Some(a))?;
                    let text_member = catalog()
                        .type_info(ty)
                        .properties
                        .iter()
                        .position(|p| p.name_en == "Text")
                        .and_then(|i| u32::try_from(i).ok())
                        .map(MemberId)
                        .ok_or_else(|| refuse(BUILDER, "Текст"))?;
                    b.set(ex, text_member, v)?;
                }
                Ok(Value::Object(b))
            })),
        },
    );
}
