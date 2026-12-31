use crate::Application;
use crate::model::Uuid16;
use crate::rls::{Names, Param, Refused, Scalar, Source};
use crate::session::call_ctx;
use crate::values::refs::RefValue;
use bsl_prim::fold_name;
use bsl_vm::{Execution, HostError, Value};
use md_model::parts::{Right as MdRight, RightTarget as MdTarget, Rights};
use platform_catalog::messages::Lang;
use query_ir::{AccessPredicate, QStr, QValue};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub(crate) enum Records {
    Free,
    Conditions(Vec<Arc<AccessPredicate>>),
    Restricted(String),
    Unset(String),
}

impl Records {
    pub(crate) fn refusal(self) -> Option<String> {
        match self {
            Records::Free => None,
            Records::Conditions(_) => Some("условие".into()),
            Records::Restricted(why) => Some(why),
            Records::Unset(name) => Some(format!("параметр сеанса {name} не прочитан")),
        }
    }
}

pub(crate) type Options = HashMap<String, Option<Scalar>>;

#[derive(Default)]
pub(crate) struct View {
    options: Options,
    params: HashMap<String, Option<Scalar>>,
    seen: Mutex<HashMap<(Uuid16, Uuid16, MdRight, bool), Outcome>>,
}

#[derive(Clone, Debug)]
enum Outcome {
    Passes,
    Condition(Arc<AccessPredicate>),
    Refused(String),
    Unset(String),
}

struct ViewNames<'a> {
    app: &'a Application,
    view: &'a View,
    unset: Option<String>,
}

const ITEM: &str = "__";

fn item_of(name: &str) -> Option<(&str, usize)> {
    let (of, n) = name.rsplit_once(ITEM)?;
    Some((of, n.parse().ok()?))
}

impl Names for ViewNames<'_> {
    fn param(&mut self, name: &str) -> Param {
        if self.app.model().session_param(name).is_none() {
            if !crate::functional_option::is_of_constant(self.app, name) {
                return Param::Refused(format!(
                    "&{name} не параметр сеанса и не опция в константе"
                ));
            }
            return match self.view.options.get(&fold_name(name)) {
                Some(Some(v)) => Param::Value(v.clone()),
                Some(None) => Param::Refused(format!("значение функциональной опции {name}")),
                None => {
                    self.unset = Some(name.to_string());
                    Param::Refused(format!("функциональная опция {name} не прочитана"))
                }
            };
        }
        match self.view.params.get(&fold_name(name)) {
            Some(Some(v)) => Param::Value(v.clone()),
            Some(None) => Param::Refused(format!("значение параметра сеанса {name}")),
            None => {
                self.unset = Some(name.to_string());
                Param::Refused(format!("параметр сеанса {name} не инициализирован"))
            }
        }
    }

    fn empty_ref(&mut self, path: &str) -> Option<RefValue> {
        let mut parts = path.split('.');
        let (kind, name, last) = (parts.next()?, parts.next()?, parts.next()?);
        let last = fold_name(last);
        if parts.next().is_some()
            || (last != fold_name("ПустаяСсылка") && last != fold_name("EmptyRef"))
        {
            return None;
        }
        let kind = crate::model::ObjKind::from_word(kind)?;
        let obj = self.app.model().find(kind, name)?;
        Some(RefValue {
            obj,
            id: Default::default(),
        })
    }
}

impl View {
    pub(crate) fn of_call(ex: &mut Execution, app: &Application) -> Option<Arc<View>> {
        let known: Vec<String> = (call_ctx(ex)?.sess.record_options.keys().cloned()).collect();
        for name in known {
            read_option(ex, app, &name);
        }
        let ctx = call_ctx(ex)?;
        if let Some(view) = &ctx.sess.records {
            return Some(view.clone());
        }
        let params = app
            .model()
            .session_params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| Some((fold_name(&p.name), scalar(ctx.param_set(i)?))))
            .collect();
        let view = Arc::new(View {
            options: ctx.sess.record_options.clone(),
            params,
            seen: Mutex::default(),
        });
        ctx.sess.records = Some(view.clone());
        Some(view)
    }

    pub(crate) fn value(&self, app: &Application, name: &str) -> Option<QValue> {
        let set = |name: &str| self.params.get(&fold_name(name))?.as_ref();
        let item = item_of(name).and_then(|(of, n)| match set(of)? {
            Scalar::Array(items) => items.get(n),
            _ => None,
        });
        let value = match item {
            Some(item) => item,
            None if app.model().session_param(name).is_some() => set(name)?,
            None => self.options.get(&fold_name(name))?.as_ref()?,
        };
        Some(match value {
            Scalar::Array(_) => return None,
            Scalar::Undefined => QValue::Undefined,
            Scalar::Null => QValue::Null,
            Scalar::Bool(b) => QValue::Bool(*b),
            Scalar::Number(n) => QValue::Number(n.clone()),
            Scalar::Date(d) => QValue::Date(*d),
            Scalar::Text(s) => QValue::String(QStr::from_str(s)),
            Scalar::Ref(r) => QValue::Ref {
                table: app.model().storage_of(r.obj)?.ref_number?,
                id: r.id.0,
            },
        })
    }

    pub(crate) fn records(
        &self,
        app: &Application,
        user: &crate::SessionUser,
        object: Uuid16,
        right: MdRight,
        named: bool,
    ) -> Records {
        let model = app.model();
        let target = MdTarget::Object(object);
        let roles = || {
            user.roles
                .iter()
                .filter_map(|id| model.object_of(*id))
                .filter_map(|role| Some((role.id, role.rights()?)))
        };
        let conditional = |rights: &Rights| is_conditional(rights, &target, right);
        let gives = |rights: &Rights| rights.value(&target, right) && !conditional(rights);
        if !roles().any(|(_, r)| conditional(r)) {
            return Records::Free;
        }
        for (role, rights) in roles() {
            if gives(rights) {
                break;
            }
            if conditional(rights)
                && rights.value(&target, right)
                && let Outcome::Unset(name) = self.outcome(app, role, rights, object, right, named)
            {
                return Records::Unset(name);
            }
        }
        if roles().any(|(_, r)| gives(r)) {
            return Records::Free;
        }
        let mut free = false;
        let mut conditions = Vec::new();
        for (role, rights) in roles().filter(|(_, r)| conditional(r)) {
            if !rights.value(&target, right) {
                continue;
            }
            match self.outcome(app, role, rights, object, right, named) {
                Outcome::Passes => free = true,
                Outcome::Condition(p) => conditions.push(p),
                Outcome::Refused(why) => return Records::Restricted(why),
                Outcome::Unset(name) => return Records::Unset(name),
            }
        }
        if free {
            Records::Free
        } else {
            Records::Conditions(conditions)
        }
    }

    fn listed(&self, text: &str, declared: &dyn Fn(&str) -> bool) -> Result<String, Refused> {
        let array = |name: &str| match self.params.get(&fold_name(name)) {
            Some(Some(Scalar::Array(items))) => Some(items),
            _ => None,
        };
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(found) = crate::rls::next_param(rest) {
            let name = found.name;
            if item_of(name).is_some_and(|(of, _)| array(of).is_some()) {
                return Err(Refused(format!("имя параметра {name}")));
            }
            let after = rest.get(found.at + 1 + name.len()..).unwrap_or_default();
            if let Some(items) = array(name) {
                if !found.in_list || items.is_empty() {
                    return Err(Refused(format!("массив параметра сеанса {name}")));
                }
                let names: Vec<_> = (0..items.len())
                    .map(|i| format!("{name}{ITEM}{i}"))
                    .collect();
                if let Some(taken) = names.iter().find(|n| declared(n)) {
                    return Err(Refused(format!("имя параметра {taken}")));
                }
                out.push_str(rest.get(..found.at).unwrap_or_default());
                out.push('&');
                out.push_str(&names.join(", &"));
            } else {
                out.push_str(rest.get(..rest.len() - after.len()).unwrap_or_default());
            }
            rest = after;
        }
        out.push_str(rest);
        Ok(out)
    }

    fn outcome(
        &self,
        app: &Application,
        role: Uuid16,
        rights: &Rights,
        object: Uuid16,
        right: MdRight,
        named: bool,
    ) -> Outcome {
        let key = (role, object, right, named);
        let seen = || self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(o) = seen().get(&key) {
            return o.clone();
        }
        let o = self.read(app, rights, object, right, named);
        seen().insert(key, o.clone());
        o
    }

    fn read(
        &self,
        app: &Application,
        rights: &Rights,
        object: Uuid16,
        right: MdRight,
        named: bool,
    ) -> Outcome {
        let refused = |why: &str| Outcome::Refused(why.to_string());
        let [restriction] = rights.restrictions(&MdTarget::Object(object), right) else {
            return refused("несколько условий одной роли");
        };
        if !restriction.fields.is_empty() {
            return refused("ограничение по полям");
        }
        if app.model().config.script_variant() != md_model::ScriptVariant::Russian {
            return refused("ограничение в конфигурации с английским вариантом языка");
        }
        let word = match right.name() {
            "Read" => "Чтение",
            "Insert" => "Добавление",
            "Update" => "Изменение",
            "Delete" => "Удаление",
            other => return refused(&format!("ограничение права {other}")),
        };
        let table = app
            .model()
            .by_uuid(object)
            .filter(|_| named)
            .map(|id| app.model().obj(id))
            .map(|def| format!("{}.{}", def.kind.name(Lang::Ru), def.name));
        let source = Source {
            condition: &restriction.condition,
            templates: &rights.templates,
            table: table.as_deref(),
            right: word,
        };
        let mut names = ViewNames {
            app,
            view: self,
            unset: None,
        };
        let text = crate::rls::expand(&source, &mut names);
        if let Some(name) = names.unset {
            return Outcome::Unset(name);
        }
        let text = match text {
            Ok(text) => text,
            Err(Refused(why)) => return Outcome::Refused(why),
        };
        if crate::rls::is_free(&text) {
            return Outcome::Passes;
        }
        let declared = |name: &str| app.model().session_param(name).is_some();
        let text = match self.listed(&text, &declared) {
            Ok(text) => text,
            Err(Refused(why)) => return Outcome::Refused(why),
        };
        for name in crate::rls::params_of(&text) {
            if app.model().session_param(name).is_none() && self.value(app, name).is_some() {
                continue;
            }
            if let Param::Refused(why) = names.param(name) {
                return match names.unset {
                    Some(name) => Outcome::Unset(name),
                    None => Outcome::Refused(why),
                };
            }
        }
        let ctx = match app.query_ctx_text() {
            Ok(ctx) => ctx,
            Err(why) => return refused(why),
        };
        let Some(table) = ctx.schema.object_table(object) else {
            return refused("таблица объекта");
        };
        let unseen = app.model().by_uuid(object).is_some_and(|id| {
            use crate::model::ObjKind::{AccountingRegister, CalculationRegister};
            matches!(
                app.model().obj(id).kind,
                AccountingRegister | CalculationRegister
            )
        });
        if unseen
            && let Ok(parsed) = query_syntax::parse_access_condition(&text)
            && matches!(parsed.form, query_syntax::ast::AccessForm::Full { .. })
        {
            return refused("ИЗ в условии на регистр бухгалтерии или расчёта");
        }
        let context = format!("{} {word}", source.table.unwrap_or_default());
        match query_exec::access::compile_restriction(
            &ctx.schema,
            table,
            &text,
            &context,
            query_syntax::Lang::Ru,
        ) {
            Ok(p) => Outcome::Condition(Arc::new(p)),
            Err(e) => Outcome::Refused(format!("ошибка условия: {}", deepest(&e))),
        }
    }
}

fn deepest(e: &query_ir::HostError) -> String {
    let mut e = e;
    while let Some(cause) = e.cause.as_deref() {
        e = cause;
    }
    e.message.clone()
}

pub(crate) fn is_conditional(rights: &Rights, object: &MdTarget, right: MdRight) -> bool {
    rights
        .restrictions(object, right)
        .iter()
        .any(|r| !r.condition.trim().is_empty() || !r.fields.is_empty())
}

pub(crate) fn any_condition(
    app: &Application,
    user: &crate::SessionUser,
    object: Uuid16,
    right: MdRight,
) -> bool {
    let model = app.model();
    user.roles
        .iter()
        .filter_map(|id| model.object_of(*id))
        .filter_map(|role| role.rights())
        .any(|r| is_conditional(r, &MdTarget::Object(object), right))
}

pub(crate) fn by_fields(
    app: &Application,
    user: &crate::SessionUser,
    object: Uuid16,
    right: MdRight,
) -> bool {
    let model = app.model();
    user.roles
        .iter()
        .filter_map(|id| model.object_of(*id))
        .filter_map(|role| role.rights())
        .flat_map(|r| r.restrictions(&MdTarget::Object(object), right))
        .any(|r| !r.fields.is_empty())
}

pub(crate) fn given_plain(
    app: &Application,
    user: &crate::SessionUser,
    object: Uuid16,
    right: MdRight,
) -> bool {
    let model = app.model();
    let target = MdTarget::Object(object);
    user.roles
        .iter()
        .filter_map(|id| model.object_of(*id))
        .filter_map(|role| role.rights())
        .any(|r| r.value(&target, right) && !is_conditional(r, &target, right))
}

fn scalar(v: &Value) -> Option<Scalar> {
    Some(match v {
        Value::Undefined => Scalar::Undefined,
        Value::Null => Scalar::Null,
        Value::Bool(b) => Scalar::Bool(*b),
        Value::Number(n) => Scalar::Number(n.clone()),
        Value::Date(d) => Scalar::Date(*d),
        Value::String(s) => Scalar::Text(s.to_string_lossy()),
        v if bsl_stdlib::is_fixed_array(v) => Scalar::Array(
            bsl_stdlib::array_items(v)?
                .iter()
                .map(|item| scalar(item).filter(|s| !matches!(s, Scalar::Array(_))))
                .collect::<Option<_>>()?,
        ),
        v => Scalar::Ref(crate::values::refs::as_ref(v)?),
    })
}

fn read_option(ex: &mut Execution, app: &Application, name: &str) {
    let key = fold_name(name);
    let pending = call_ctx(ex).is_some_and(|c| c.txn.options_pending());
    let value = if !pending {
        crate::functional_option::for_condition(app, ex, name).ok()
    } else if call_ctx(ex).is_some_and(|c| c.sess.record_options.contains_key(&key)) {
        return;
    } else if crate::functional_option::is_privileged(app, name) {
        None
    } else {
        crate::functional_option::for_condition(app, ex, name).ok()
    };
    let value = value.and_then(|v| scalar(&v));
    if let Some(ctx) = call_ctx(ex)
        && ctx.sess.record_options.get(&key) != Some(&value)
    {
        ctx.sess.record_options.insert(key, value);
        ctx.sess.records = None;
    }
}

pub(crate) fn in_call(
    ex: &mut Execution,
    app: &Application,
    user: &crate::SessionUser,
    object: Uuid16,
    right: MdRight,
) -> Result<Records, HostError> {
    if !any_condition(app, user, object, right) {
        return Ok(Records::Free);
    }
    let mut asked: Vec<String> = Vec::new();
    loop {
        let Some(view) = View::of_call(ex, app) else {
            return Err(HostError::not_implemented("P6", "ограничение вне вызова"));
        };
        let name = match view.records(app, user, object, right, true) {
            Records::Unset(name) => name,
            found => return Ok(found),
        };
        let unset = || Records::Restricted(format!("параметр сеанса {name} не инициализирован"));
        if asked.contains(&name) {
            return Ok(unset());
        }
        if app.model().session_param(&name).is_none() {
            read_option(ex, app, &name);
            asked.push(name);
            continue;
        }
        let Some(app) = app.me().upgrade() else {
            return Ok(unset());
        };
        if !matches!(
            crate::session::read_session_param(&app, ex, &name),
            Ok(Some(_))
        ) {
            return Ok(unset());
        }
        asked.push(name);
    }
}
