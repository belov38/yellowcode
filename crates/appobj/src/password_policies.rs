use crate::meta::{arg_value, fold, member_name};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use crate::txn::CallTxn;
use brace::Node;
use bsl_prim::{Number, Str};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

const GLOBAL: &str = "Глобальный контекст";
const MANAGER: &str = "МенеджерПолитикПаролейПользователей";
const POLICY: &str = "ПолитикаПаролейПользователей";
const ACTION: &str = "ДействиеПриНесоответствииПароляТребованиямПриАутентификации";

#[derive(Clone, Debug, PartialEq)]
struct Policy {
    name: String,
    complexity: bool,
    min_length: u32,
    min_term: u32,
    max_term: u32,
    repeats: u32,
    warn_term: u32,
    disclosure: bool,
    action: u8,
}

impl Policy {
    fn parse(data: &[u8]) -> Option<Policy> {
        let text = std::str::from_utf8(data).ok()?;
        let tree = brace::parse(text.trim_start_matches('\u{feff}')).ok()?;
        let f = tree.as_list()?;
        if f.len() != 9 {
            return None;
        }
        let n = |i: usize| f.get(i).and_then(Node::as_u32);
        let b = |i: usize| f.get(i).and_then(Node::as_bool);
        Some(Policy {
            name: f.first()?.as_str()?.to_string(),
            complexity: b(1)?,
            min_length: n(2)?,
            min_term: n(3)?,
            max_term: n(4)?,
            repeats: n(5)?,
            warn_term: n(6)?,
            disclosure: b(7)?,
            action: n(8)
                .filter(|&a| a <= 2)
                .and_then(|a| u8::try_from(a).ok())?,
        })
    }
}

#[derive(Default)]
pub(crate) struct Policies(Mutex<Option<Vec<Policy>>>);

impl Policies {
    pub(crate) fn of_rows(rows: Option<&[Vec<u8>]>) -> Policies {
        Policies(Mutex::new(rows.and_then(|rows| {
            rows.iter().map(|r| Policy::parse(r)).collect()
        })))
    }

    fn get(&self) -> Option<Vec<Policy>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn put(&self, all: Vec<Policy>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(all);
    }
}

fn refuse(owner: &str, what: &str) -> HostError {
    HostError::not_implemented(owner, what)
}

fn admit(ex: &mut Execution, what: &str) -> CallResult<()> {
    let ctx = call_ctx(ex).ok_or_else(outside_call)?;
    if ctx.sess.user().no_users {
        return Ok(());
    }
    Err(refuse(GLOBAL, &format!("{what}: сеанс с пользователями")).into())
}

fn num(v: u32) -> Value {
    Value::Number(Number::from_u64(u64::from(v)))
}

fn member_text(ty: TypeIdx, m: MemberId) -> String {
    member_name(catalog(), ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string())
}

fn not_read(owner: &str, what: &str) -> CallError {
    refuse(
        owner,
        &format!("{what}: политики информационной базы не прочитаны"),
    )
    .into()
}

fn write_in_transaction(
    ex: &mut Execution,
    app: &Arc<crate::Application>,
    what: &str,
    change: impl FnOnce(&mut Vec<Policy>) -> CallResult<()>,
) -> CallResult<()> {
    let Some(old) = app.password_policies().get() else {
        return Err(not_read(POLICY, what));
    };
    let mut new = old.clone();
    change(&mut new)?;
    let Some(txn) = CallTxn::of_call(ex) else {
        return Err(outside_call().into());
    };
    let back = app.clone();
    if !txn.on_rollback(move || back.password_policies().put(old)) {
        return Err(refuse(POLICY, &format!("{what}: запись вне транзакции")).into());
    }
    txn.refuse_commit("политики паролей пользователей".to_string());
    app.password_policies().put(new);
    Ok(())
}

fn count_of(v: Value, ru: &str) -> CallResult<u32> {
    match v {
        Value::Number(n) if n.is_integer() && !n.is_negative() => n
            .to_i64()
            .and_then(|i| u32::try_from(i).ok())
            .ok_or_else(|| refuse(POLICY, &format!("{ru}: значение вне наблюдавшихся")).into()),
        Value::String(_) if ru == "МинимальнаяДлинаПаролей" => {
            Err(crate::session::type_mismatch().into())
        }
        _ => Err(refuse(POLICY, &format!("{ru}: значение другого типа")).into()),
    }
}

fn action_of(v: &Value) -> Option<u8> {
    let (Some(got), Some(t)) = (
        bsl_stdlib::enums::as_enum_value(v),
        catalog().find_type(ACTION),
    ) else {
        return None;
    };
    if got.type_idx() != t {
        return None;
    }
    ["ПотребоватьСменуПароля", "ПредложитьСменуПароля", "Нет"]
        .iter()
        .position(|name| {
            bsl_stdlib::api::system_enum_value(ACTION, name)
                .and_then(|w| bsl_stdlib::enums::as_enum_value(&w).map(|w| w.index()))
                == Some(got.index())
        })
        .and_then(|i| u8::try_from(i).ok())
}

struct PolicyObject {
    ty: TypeIdx,
    p: RefCell<Policy>,
    stored: RefCell<Option<String>>,
    app: Arc<crate::Application>,
}

impl HostObject for PolicyObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let p = self.p.borrow();
        match member_name(catalog(), self.ty, m) {
            Some((false, "Имя", _)) => Ok(Value::String(Str::from(p.name.as_str()))),
            Some((false, "ПроверкаСложностиПаролей", _)) => {
                Ok(Value::Bool(p.complexity))
            }
            Some((false, "МинимальнаяДлинаПаролей", _)) => {
                Ok(num(p.min_length))
            }
            Some((false, "МинимальныйСрокДействияПаролей", _)) => {
                Ok(num(p.min_term))
            }
            Some((false, "МаксимальныйСрокДействияПаролей", _)) => {
                Ok(num(p.max_term))
            }
            Some((false, "ОграничениеПовторенияПаролейСредиПоследних", _)) => {
                Ok(num(p.repeats))
            }
            Some((false, "СрокПредупрежденияОбИстеченииСрокаДействияПаролей", _)) => {
                Ok(num(p.warn_term))
            }
            Some((false, "ПроверкаРаскрытияПаролей", _)) => {
                Ok(Value::Bool(p.disclosure))
            }
            Some((false, "ДействиеПриНесоответствииПаролейТребованиямПриАутентификации", _)) =>
            {
                let value = match p.action {
                    0 => "ПотребоватьСменуПароля",
                    1 => "ПредложитьСменуПароля",
                    _ => "Нет",
                };
                bsl_stdlib::api::system_enum_value(ACTION, value)
                    .ok_or_else(|| refuse(POLICY, &format!("{ACTION}.{value}")).into())
            }
            Some((_, ru, _)) => Err(refuse(POLICY, ru).into()),
            None => Err(refuse(POLICY, &m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, ru, _)) = member_name(catalog(), self.ty, m) else {
            return Err(refuse(POLICY, &member_text(self.ty, m)).into());
        };
        let mut p = self.p.borrow_mut();
        match ru {
            "Имя" => {
                p.name = match v {
                    Value::String(s) => s.to_string_lossy(),
                    Value::Number(n) if n.is_integer() => n.to_xml_string(),
                    _ => return Err(refuse(POLICY, "Имя: значение другого типа").into()),
                }
            }
            "ПроверкаСложностиПаролей" | "ПроверкаРаскрытияПаролей" =>
            {
                let Value::Bool(b) = v else {
                    return Err(refuse(POLICY, &format!("{ru}: значение другого типа")).into());
                };
                if ru == "ПроверкаСложностиПаролей" {
                    p.complexity = b;
                } else {
                    p.disclosure = b;
                }
            }
            "МинимальнаяДлинаПаролей" => p.min_length = count_of(v, ru)?,
            "МинимальныйСрокДействияПаролей" => {
                p.min_term = count_of(v, ru)?
            }
            "МаксимальныйСрокДействияПаролей" => {
                p.max_term = count_of(v, ru)?
            }
            "ОграничениеПовторенияПаролейСредиПоследних" => {
                p.repeats = count_of(v, ru)?
            }
            "СрокПредупрежденияОбИстеченииСрокаДействияПаролей" => {
                p.warn_term = count_of(v, ru)?
            }
            "ДействиеПриНесоответствииПаролейТребованиямПриАутентификации" =>
            {
                p.action = action_of(&v)
                    .ok_or_else(|| refuse(POLICY, &format!("{ru}: значение другого типа")))?;
            }
            _ => return Err(refuse(POLICY, ru).into()),
        }
        Ok(())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((true, "Записать", _)) => {
                admit(ex, "ПолитикаПаролейПользователей.Записать")?;
                let p = self.p.borrow().clone();
                if p.name.is_empty() {
                    return Err(HostError::text(
                        "Свойство 'Имя' не заполнено.",
                        "The 'Имя' property is not filled.",
                    )
                    .into());
                }
                let stored = self.stored.borrow().clone();
                write_in_transaction(ex, &self.app, "Записать", |all| {
                    let key = fold(&p.name);
                    match &stored {
                        None => {
                            if all.iter().any(|q| fold(&q.name) == key) {
                                if all.iter().any(|q| q.name == p.name) {
                                    return Err(HostError::text(
                                        &format!("Политика с именем '{}' уже существует", p.name),
                                        &format!("Policy with name '{}' already exists", p.name),
                                    )
                                    .into());
                                }
                                return Err(refuse(POLICY, "Записать: имя другого регистра").into());
                            }
                            all.push(p.clone());
                        }
                        Some(old) if fold(old) == key => {
                            match all.iter_mut().find(|q| fold(&q.name) == key) {
                                Some(q) => *q = p.clone(),
                                None => return Err(refuse(POLICY, "Записать: политики нет").into()),
                            }
                        }
                        Some(_) => return Err(refuse(POLICY, "Записать: другое имя").into()),
                    }
                    Ok(())
                })?;
                *self.stored.borrow_mut() = Some(p.name);
                Ok(Value::Undefined)
            }
            Some((true, "Удалить", _)) => {
                admit(ex, "ПолитикаПаролейПользователей.Удалить")?;
                let Some(stored) = self.stored.borrow().clone() else {
                    return Ok(Value::Undefined);
                };
                write_in_transaction(ex, &self.app, "Удалить", |all| {
                    let key = fold(&stored);
                    let before = all.len();
                    all.retain(|q| fold(&q.name) != key);
                    if all.len() == before {
                        return Err(refuse(POLICY, "Удалить: политики нет").into());
                    }
                    Ok(())
                })?;
                *self.stored.borrow_mut() = None;
                Ok(Value::Undefined)
            }
            Some((_, ru, _)) => Err(refuse(POLICY, ru).into()),
            None => Err(refuse(POLICY, &m.0.to_string()).into()),
        }
    }
}

struct Manager {
    ty: TypeIdx,
    policy: TypeIdx,
    app: Arc<crate::Application>,
}

impl Manager {
    fn all(&self, what: &str) -> CallResult<Vec<Policy>> {
        self.app
            .password_policies()
            .get()
            .ok_or_else(|| not_read(MANAGER, what))
    }

    fn admit_search(&self, ex: &mut Execution) -> CallResult<()> {
        let user = call_ctx(ex).ok_or_else(outside_call)?.sess.user().clone();
        if user.no_users || crate::access_right::administers(ex, &self.app, &user) {
            return Ok(());
        }
        Err(crate::users::access_denied().into())
    }

    fn object(&self, p: Policy, stored: bool) -> Value {
        let name = stored.then(|| p.name.clone());
        Value::Object(Rc::new(PolicyObject {
            ty: self.policy,
            p: RefCell::new(p),
            stored: RefCell::new(name),
            app: self.app.clone(),
        }))
    }
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(MANAGER, &member_text(self.ty, m)).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(MANAGER, &member_text(self.ty, m)).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((true, "НайтиПоИмени", _)) => {
                self.admit_search(ex)?;
                let name = match arg_value(ex, args, 0)? {
                    Value::Undefined => return Ok(Value::Undefined),
                    Value::String(s) => s.to_string_lossy(),
                    _ => return Err(refuse(MANAGER, "НайтиПоИмени: значение другого типа").into()),
                };
                let key = fold(&name);
                Ok(self
                    .all("НайтиПоИмени")?
                    .into_iter()
                    .find(|p| fold(&p.name) == key)
                    .map_or(Value::Undefined, |p| self.object(p, true)))
            }
            Some((true, "ПолучитьПолитики", _)) => {
                admit(ex, "ПолитикиПаролейПользователей.ПолучитьПолитики")?;
                let mut list = self.all("ПолучитьПолитики")?;
                list.sort_by_cached_key(|p| fold(&p.name));
                Ok(bsl_stdlib::new_array(
                    list.into_iter().map(|p| self.object(p, true)).collect(),
                ))
            }
            Some((true, "СоздатьПолитику", _)) => {
                admit(ex, "ПолитикиПаролейПользователей.СоздатьПолитику")?;
                Ok(self.object(
                    Policy {
                        name: String::new(),
                        complexity: false,
                        min_length: 0,
                        min_term: 0,
                        max_term: 0,
                        repeats: 0,
                        warn_term: 432_000,
                        disclosure: false,
                        action: 2,
                    },
                    false,
                ))
            }
            Some((_, ru, _)) => Err(refuse(MANAGER, ru).into()),
            None => Err(refuse(MANAGER, &m.0.to_string()).into()),
        }
    }
}

pub(crate) fn register(app: &Arc<crate::Application>, reg: &mut Registry) {
    let (Some(ty), Some(policy)) = (catalog().find_type(MANAGER), catalog().find_type(POLICY))
    else {
        return;
    };
    let app = app.clone();
    reg.global_prop(
        "ПолитикиПаролейПользователей",
        "UserPasswordPolicies",
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(Manager {
                ty,
                policy,
                app: app.clone(),
            })))
        }),
    );
}
