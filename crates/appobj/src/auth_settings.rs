use crate::meta::{arg_value, member_name};
use crate::open_change::{self, OpenChange};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use crate::txn::CallTxn;
use brace::Node;
use bsl_prim::{Number, Str};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const GLOBAL: &str = "Глобальный контекст";
const LOCK_MANAGER: &str = "МенеджерБлокировкиАутентификацииПользователейИнформационнойБазы";
const LOCK_SETTINGS: &str = "НастройкиБлокировкиАутентификацииПользователейИнформационнойБазы";
const MORE_MANAGER: &str = "МенеджерДополнительныхНастроекАутентификации";
const AUTOSAVE: &str = "НастройкиАвтоматическогоСохраненияАутентификации";
const DISCLOSE: &str = "НастройкиПроверкиРаскрытияПароля";
const ACTION: &str = "ДействиеПриНесоответствииПароляТребованиямПриАутентификации";

#[derive(Clone, Debug, Default, PartialEq)]
struct Params {
    min_length: Option<u32>,
    complexity: Option<bool>,
    lock_attempts: Option<Number>,
    lock_duration: Option<Number>,
    min_term: Option<u32>,
    max_term: Option<u32>,
    repeats: Option<u32>,
    warn_term: Option<u32>,
    disclosure: Option<bool>,
    action: Option<u8>,
    idle_warning: Option<u32>,
    idle_end: Option<u32>,
    more: More,
}

#[derive(Clone, Debug, PartialEq)]
struct More {
    allow_save: bool,
    save_default: bool,
    lifetime: u32,
    std_list: bool,
    given_list: bool,
    service: bool,
    address: String,
    timeout: u32,
    ignore_errors: bool,
}

impl Default for More {
    fn default() -> Self {
        Self {
            allow_save: false,
            save_default: false,
            lifetime: 432_000,
            std_list: true,
            given_list: false,
            service: false,
            address: String::new(),
            timeout: 1,
            ignore_errors: true,
        }
    }
}

impl More {
    fn of(f15: Option<&Node>) -> More {
        let parsed = || -> Option<More> {
            let l = f15?.as_list()?;
            if l.len() < 17 || matches!(l.len(), 19 | 20 | 22..=26 | 29..=31) {
                return None;
            }
            let mut m = More::default();
            if l.len() >= 21 {
                m.allow_save = l.get(18)?.as_bool()?;
                m.save_default = l.get(19)?.as_bool()?;
                m.lifetime = l.get(20)?.as_u32()?;
            }
            if l.len() >= 27 {
                m.std_list = l.get(21)?.as_bool()?;
                m.given_list = l.get(22)?.as_bool()?;
                m.service = l.get(23)?.as_bool()?;
                m.address = l.get(24)?.as_str()?.to_string();
                m.timeout = l.get(25)?.as_u32()?;
                m.ignore_errors = l.get(26)?.as_bool()?;
            }
            Some(m)
        };
        parsed().unwrap_or_default()
    }
}

impl Params {
    fn defaults() -> Params {
        Params {
            min_length: Some(0),
            complexity: Some(false),
            lock_attempts: Some(Number::from_u64(5)),
            lock_duration: Some(Number::from_u64(30)),
            min_term: Some(0),
            max_term: Some(0),
            repeats: Some(0),
            warn_term: Some(432_000),
            disclosure: Some(false),
            action: Some(2),
            idle_warning: Some(0),
            idle_end: Some(0),
            more: More::default(),
        }
    }

    fn parse(data: &[u8]) -> Option<Params> {
        let text = std::str::from_utf8(data).ok()?;
        let tree = brace::parse(text.trim_start_matches('\u{feff}')).ok()?;
        let f = tree.as_list()?;
        let flag = |i: usize| f.get(i).is_none_or(|n| n.as_bool().is_some());
        if f.len() < 4 || matches!(f.len(), 6 | 13) || !flag(17) || !flag(23) {
            return Some(Params::defaults());
        }
        let d = Params::defaults();
        let field = |i: usize, default: Option<u32>| match f.get(i) {
            Some(n) => n.as_u32(),
            None => default,
        };
        let number = |i: usize, default: Option<Number>| match f.get(i) {
            Some(n) => n.as_u32().map(|v| Number::from_u64(u64::from(v))),
            None => default,
        };
        let more = More::of(f.get(15));
        Some(Params {
            min_length: field(1, d.min_length),
            complexity: match field(2, Some(0)) {
                Some(0) => Some(false),
                Some(3) => Some(true),
                _ => None,
            },
            lock_attempts: number(12, d.lock_attempts),
            lock_duration: number(13, d.lock_duration),
            min_term: field(18, d.min_term),
            max_term: field(19, d.max_term),
            repeats: field(20, d.repeats),
            warn_term: field(21, d.warn_term),
            disclosure: match f.get(23) {
                Some(n) => n.as_bool(),
                None => d.disclosure,
            },
            action: match field(24, Some(2)) {
                Some(0) => Some(0),
                Some(2) => Some(2),
                _ => None,
            },
            idle_warning: field(25, d.idle_warning),
            idle_end: field(26, d.idle_end),
            more,
        })
    }
}

pub(crate) struct AuthState(Arc<OpenChange<Option<Params>>>);

impl AuthState {
    pub(crate) fn of_file(data: Option<&[u8]>) -> AuthState {
        AuthState(OpenChange::new(data.and_then(Params::parse)))
    }

    fn get(&self, ex: &mut Execution) -> Option<Params> {
        self.0.seen_by(CallTxn::of_call(ex).as_ref())
    }
}

fn refuse(owner: &str, what: &str) -> HostError {
    HostError::not_implemented(owner, what)
}

const MIN_LENGTH_RANGE: (&str, &str) = (
    "Минимальная длина паролей пользователей не должна быть меньше 0 и не должна превышать 99 символов",
    "Minimum user password length cannot be less than 0 and greater than 99 characters.",
);
const MAX_TERM_RANGE: (&str, &str) = (
    "Максимальный срок действия паролей пользователей не должен быть меньше 0 и не должен превышать 4294967295 секунд",
    "The maximum user password lifetime cannot be shorter than 0 seconds and longer than 4294967295 seconds",
);
const IDLE_END_RANGE: (&str, &str) = (
    "Значение времени завершения сеанса при бездействии должно быть целым числом в диапазоне от 0 до 4294967295",
    "Inactive session termination timeout must be an integer from 0 to 4294967295",
);

fn duration_range() -> HostError {
    HostError::text(
        "Численное значение поля 'ДлительностьБлокировки' должно быть целым числом в диапазоне от 1 до 999999999",
        "The 'ДлительностьБлокировки' field number must be an integer from 1 to 999999999",
    )
}

pub(crate) fn administration(ex: &mut Execution, refused: fn() -> HostError) -> CallResult<()> {
    let user = call_ctx(ex).ok_or_else(outside_call)?.sess.user().clone();
    if user.no_users {
        return Ok(());
    }
    let app = crate::session::application(ex).ok_or_else(outside_call)?;
    if crate::access_right::administers(ex, &app, &user) {
        return Ok(());
    }
    Err(refused().into())
}

fn params(ex: &mut Execution, state: &AuthState, owner: &str, what: &str) -> CallResult<Params> {
    state.get(ex).ok_or_else(|| {
        refuse(
            owner,
            &format!("{what}: параметры информационной базы не прочитаны"),
        )
        .into()
    })
}

fn seen<T>(v: Option<T>, owner: &str, what: &str) -> CallResult<T> {
    v.ok_or_else(|| refuse(owner, &format!("{what}: значение, которое не наблюдалось")).into())
}

fn set_in_transaction(
    ex: &mut Execution,
    state: &Arc<AuthState>,
    owner: &str,
    what: &str,
    change: impl FnOnce(&mut Params),
) -> CallResult<()> {
    let Some(mut new) = state.get(ex) else {
        return Err(refuse(
            owner,
            &format!("{what}: параметры информационной базы не прочитаны"),
        )
        .into());
    };
    let Some(txn) = CallTxn::of_call(ex) else {
        return Err(outside_call().into());
    };
    change(&mut new);
    if !open_change::change(&state.0, &txn, Some(new)) {
        return Err(refuse(owner, &format!("{what}: запись вне транзакции")).into());
    }
    txn.refuse_commit("параметры аутентификации информационной базы".to_string());
    Ok(())
}

fn count_arg(
    ex: &mut Execution,
    args: &[Arg],
    what: &str,
    lenient: bool,
    max: u64,
    range: Option<(&str, &str)>,
) -> CallResult<u32> {
    let v = arg_value(ex, args, 0)?;
    let n = match (&v, lenient) {
        (Value::Number(n), _) if n.is_integer() => n.clone(),
        (Value::Number(n), true) if !n.is_negative() => n.trunc(),
        (Value::String(s), true) => match Number::parse(s.to_string_lossy().trim()) {
            Some(n) if n.is_integer() => n,
            _ => return Err(refuse(GLOBAL, &format!("{what}: строка не числа")).into()),
        },
        (Value::Undefined, true) => Number::zero(),
        _ => return Err(refuse(GLOBAL, &format!("{what}: значение другого типа")).into()),
    };
    match n
        .to_i64()
        .and_then(|i| u64::try_from(i).ok())
        .filter(|&i| i <= max)
    {
        Some(i) => Ok(u32::try_from(i).unwrap_or(u32::MAX)),
        None => match range {
            Some((ru, en)) => Err(HostError::text(ru, en).into()),
            None => Err(refuse(GLOBAL, &format!("{what}: значение вне наблюдавшихся")).into()),
        },
    }
}

fn complexity_arg(ex: &mut Execution, args: &[Arg], what: &str) -> CallResult<bool> {
    match arg_value(ex, args, 0)? {
        Value::Bool(b) => Ok(b),
        Value::Number(n) if n.is_zero() => Ok(false),
        Value::Number(n) if n == Number::one() => Ok(true),
        Value::String(s) if s.to_string_lossy() == "Истина" => Ok(true),
        Value::Undefined => Err(bsl_stdlib::bind::type_mismatch(1).into()),
        _ => Err(refuse(GLOBAL, &format!("{what}: значение другого типа")).into()),
    }
}

fn enum_value(value: &str) -> CallResult<Value> {
    bsl_stdlib::api::system_enum_value(ACTION, value)
        .ok_or_else(|| refuse(GLOBAL, &format!("{ACTION}.{value}")).into())
}

fn is_enum(v: &Value, value: &str) -> bool {
    let (Some(want), Some(got)) = (
        bsl_stdlib::api::system_enum_value(ACTION, value),
        bsl_stdlib::enums::as_enum_value(v),
    ) else {
        return false;
    };
    bsl_stdlib::enums::as_enum_value(&want)
        .is_some_and(|w| w.type_idx() == got.type_idx() && w.index() == got.index())
}

fn num(v: u32) -> Value {
    Value::Number(Number::from_u64(u64::from(v)))
}

#[derive(Clone)]
struct LockData {
    duration: Number,
    attempts: Number,
}

struct LockSettings {
    ty: TypeIdx,
    data: RefCell<LockData>,
}

impl HostObject for LockSettings {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let d = self.data.borrow();
        match member_name(catalog(), self.ty, m) {
            Some((false, "ДлительностьБлокировки", _)) => {
                Ok(Value::Number(d.duration.clone()))
            }
            Some((false, "МаксимальноеКоличествоНеуспешныхПопыток", _)) => {
                Ok(Value::Number(d.attempts.clone()))
            }
            Some((false, "КодыДополненияИмениПользователя", _)) => {
                Ok(Value::String(Str::from("")))
            }
            Some((_, ru, _)) => Err(refuse(LOCK_SETTINGS, ru).into()),
            None => Err(refuse(LOCK_SETTINGS, &m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name = member_name(catalog(), self.ty, m);
        let mut d = self.data.borrow_mut();
        match (name, v) {
            (Some((false, "ДлительностьБлокировки", _)), Value::Number(n)) => {
                d.duration = n
            }
            (Some((false, "МаксимальноеКоличествоНеуспешныхПопыток", _)), Value::Number(n)) => {
                d.attempts = n
            }
            (
                Some((
                    false,
                    "ДлительностьБлокировки" | "МаксимальноеКоличествоНеуспешныхПопыток",
                    _,
                )),
                Value::String(_),
            ) => return Err(crate::session::type_mismatch().into()),
            (Some((false, ru, _)), _) => {
                return Err(refuse(LOCK_SETTINGS, &format!("{ru}: значение другого типа")).into());
            }
            (Some((_, ru, _)), _) => return Err(refuse(LOCK_SETTINGS, ru).into()),
            (None, _) => return Err(refuse(LOCK_SETTINGS, &m.0.to_string()).into()),
        }
        Ok(())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(LOCK_SETTINGS, &what).into())
    }
}

fn new_lock_settings(ty: TypeIdx, data: LockData) -> Value {
    Value::Object(Rc::new(LockSettings {
        ty,
        data: RefCell::new(data),
    }))
}

fn integer_in(n: &Number, lo: i64, hi: i64) -> Option<u32> {
    let n = if n.is_integer() {
        n.clone()
    } else if n.is_negative() {
        return None;
    } else {
        n.trunc()
    };
    n.to_i64()
        .filter(|i| (lo..=hi).contains(i))
        .and_then(|i| u32::try_from(i).ok())
}

struct LockManager {
    ty: TypeIdx,
    settings: TypeIdx,
    state: Arc<AuthState>,
}

impl HostObject for LockManager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(LOCK_MANAGER, &what).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(LOCK_MANAGER, &what).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((true, "ПолучитьНастройки", _)) => {
                let p = params(ex, &self.state, LOCK_MANAGER, "ПолучитьНастройки")?;
                let duration = seen(p.lock_duration, LOCK_MANAGER, "ПолучитьНастройки")?;
                let attempts = seen(p.lock_attempts, LOCK_MANAGER, "ПолучитьНастройки")?;
                Ok(new_lock_settings(
                    self.settings,
                    LockData { duration, attempts },
                ))
            }
            Some((true, "УстановитьНастройки", _)) => {
                let v = arg_value(ex, args, 0)?;
                let data = match &v {
                    Value::Undefined | Value::String(_) => return Ok(Value::Undefined),
                    Value::Object(o) => o
                        .as_any()
                        .downcast_ref::<LockSettings>()
                        .map(|s| s.data.borrow().clone()),
                    _ => None,
                };
                let Some(data) = data else {
                    return Err(
                        refuse(LOCK_MANAGER, "УстановитьНастройки: значение другого типа").into(),
                    );
                };
                let Some(duration) = integer_in(&data.duration, 1, 999_999_999) else {
                    return Err(duration_range().into());
                };
                let Some(attempts) = integer_in(&data.attempts, 0, 999_999_999) else {
                    return Err(refuse(
                        LOCK_MANAGER,
                        "УстановитьНастройки: МаксимальноеКоличествоНеуспешныхПопыток вне наблюдавшихся",
                    )
                    .into());
                };
                administration(ex, crate::ib_timezone::not_admin_error)?;
                set_in_transaction(
                    ex,
                    &self.state,
                    LOCK_MANAGER,
                    "УстановитьНастройки",
                    |p| {
                        p.lock_duration = Some(Number::from_u64(u64::from(duration)));
                        p.lock_attempts = Some(Number::from_u64(u64::from(attempts)));
                    },
                )?;
                Ok(Value::Undefined)
            }
            Some((_, ru, _)) => Err(refuse(LOCK_MANAGER, ru).into()),
            None => Err(refuse(LOCK_MANAGER, &m.0.to_string()).into()),
        }
    }
}

struct Fixed {
    ty: TypeIdx,
    owner: &'static str,
    values: Vec<(&'static str, Value)>,
}

impl HostObject for Fixed {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, ru, _)) => self
                .values
                .iter()
                .find(|(name, _)| *name == ru)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| refuse(self.owner, ru).into()),
            Some((true, ru, _)) => Err(refuse(self.owner, ru).into()),
            None => Err(refuse(self.owner, &m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(self.owner, &what).into())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(self.owner, &what).into())
    }
}

struct MoreManager {
    ty: TypeIdx,
    autosave: TypeIdx,
    disclose: TypeIdx,
    state: Arc<AuthState>,
}

impl HostObject for MoreManager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(MORE_MANAGER, &what).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let what =
            member_name(catalog(), self.ty, m).map_or_else(|| m.0.to_string(), |n| n.1.to_string());
        Err(refuse(MORE_MANAGER, &what).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let name = member_name(catalog(), self.ty, m);
        let what = match name {
            Some((
                true,
                w @ ("ПолучитьНастройкиАвтоматическогоСохраненияАутентификации"
                | "ПолучитьНастройкиПроверкиРаскрытияПароля"),
                _,
            )) => w,
            Some((_, ru, _)) => return Err(refuse(MORE_MANAGER, ru).into()),
            None => return Err(refuse(MORE_MANAGER, &m.0.to_string()).into()),
        };
        administration(ex, crate::users::access_denied)?;
        let p = params(ex, &self.state, MORE_MANAGER, what)?;
        let more = &p.more;
        let (ty, owner, values) = if what
            == "ПолучитьНастройкиАвтоматическогоСохраненияАутентификации"
        {
            (
                self.autosave,
                AUTOSAVE,
                vec![
                    ("ВремяЖизниСохраненнойАутентификации", num(more.lifetime)),
                    ("РазрешитьСохранение", Value::Bool(more.allow_save)),
                    ("СохранятьПоУмолчанию", Value::Bool(more.save_default)),
                ],
            )
        } else {
            (
                self.disclose,
                DISCLOSE,
                vec![
                    (
                        "АдресСервисаПроверкиРаскрытияПароля",
                        Value::String(Str::from(more.address.as_str())),
                    ),
                    (
                        "ИгнорироватьОшибкиСервисаПроверкиРаскрытияПароля",
                        Value::Bool(more.ignore_errors),
                    ),
                    (
                        "ИспользоватьЗаданныйСписокПроверкиРаскрытияПароля",
                        Value::Bool(more.given_list),
                    ),
                    (
                        "ИспользоватьСервисПроверкиРаскрытияПароля",
                        Value::Bool(more.service),
                    ),
                    (
                        "ИспользоватьСтандартныйСписокПроверкиРаскрытияПароля",
                        Value::Bool(more.std_list),
                    ),
                    (
                        "ТаймаутЗапросаСервисаПроверкиРаскрытияПароля",
                        num(more.timeout),
                    ),
                ],
            )
        };
        Ok(Value::Object(Rc::new(Fixed { ty, owner, values })))
    }
}

type Get = fn(&Params) -> Option<CallResult<Value>>;
type Set = fn(&mut Execution, &[Arg], &str) -> CallResult<Box<dyn FnOnce(&mut Params)>>;

fn get_count(v: Option<u32>) -> Option<CallResult<Value>> {
    v.map(|v| Ok(num(v)))
}

const GETTERS: &[(&str, Get)] = &[
    (
        "ПолучитьМинимальнуюДлинуПаролейПользователей",
        |p| get_count(p.min_length),
    ),
    (
        "ПолучитьПроверкуСложностиПаролейПользователей",
        |p| p.complexity.map(|b| Ok(Value::Bool(b))),
    ),
    (
        "ПолучитьПроверкуРаскрытияПаролейПользователей",
        |p| p.disclosure.map(|b| Ok(Value::Bool(b))),
    ),
    (
        "ПолучитьМаксимальныйСрокДействияПаролейПользователей",
        |p| get_count(p.max_term),
    ),
    (
        "ПолучитьМинимальныйСрокДействияПаролейПользователей",
        |p| get_count(p.min_term),
    ),
    (
        "ПолучитьОграничениеПовторенияПаролейПользователейСредиПоследних",
        |p| get_count(p.repeats),
    ),
    (
        "ПолучитьСрокПредупрежденияОбИстеченииСрокаДействияПаролейПользователей",
        |p| get_count(p.warn_term),
    ),
    (
        "ПолучитьДействиеПриНесоответствииПаролейПользователейТребованиямПриАутентификации",
        |p| {
            p.action.map(|code| {
                enum_value(if code == 0 {
                    "ПотребоватьСменуПароля"
                } else {
                    "Нет"
                })
            })
        },
    ),
    (
        "ПолучитьВремяЗавершенияСеансаПриБездействии",
        |p| get_count(p.idle_end),
    ),
    (
        "ПолучитьВремяПредупрежденияОЗавершенииСеансаПриБездействии",
        |p| get_count(p.idle_warning),
    ),
];

const SETTERS: &[(&str, Set)] = &[
    (
        "УстановитьМинимальнуюДлинуПаролейПользователей",
        |ex, a, w| {
            let v = count_arg(ex, a, w, true, 99, Some(MIN_LENGTH_RANGE))?;
            Ok(Box::new(move |p| p.min_length = Some(v)))
        },
    ),
    (
        "УстановитьПроверкуСложностиПаролейПользователей",
        |ex, a, w| {
            let v = complexity_arg(ex, a, w)?;
            Ok(Box::new(move |p| p.complexity = Some(v)))
        },
    ),
    (
        "УстановитьПроверкуРаскрытияПаролейПользователей",
        |ex, a, w| match arg_value(ex, a, 0)? {
            Value::Bool(v) => Ok(Box::new(move |p: &mut Params| p.disclosure = Some(v))),
            _ => Err(refuse(GLOBAL, &format!("{w}: значение другого типа")).into()),
        },
    ),
    (
        "УстановитьМаксимальныйСрокДействияПаролейПользователей",
        |ex, a, w| {
            let v = count_arg(ex, a, w, false, u64::from(u32::MAX), Some(MAX_TERM_RANGE))?;
            Ok(Box::new(move |p| p.max_term = Some(v)))
        },
    ),
    (
        "УстановитьМинимальныйСрокДействияПаролейПользователей",
        |ex, a, w| {
            let v = count_arg(ex, a, w, false, u64::from(u32::MAX), None)?;
            Ok(Box::new(move |p| p.min_term = Some(v)))
        },
    ),
    (
        "УстановитьОграничениеПовторенияПаролейПользователейСредиПоследних",
        |ex, a, w| {
            let v = count_arg(ex, a, w, false, 99, None)?;
            Ok(Box::new(move |p| p.repeats = Some(v)))
        },
    ),
    (
        "УстановитьСрокПредупрежденияОбИстеченииСрокаДействияПаролейПользователей",
        |ex, a, w| {
            let v = count_arg(ex, a, w, false, u64::from(u32::MAX), None)?;
            Ok(Box::new(move |p| p.warn_term = Some(v)))
        },
    ),
    (
        "УстановитьДействиеПриНесоответствииПаролейПользователейТребованиямПриАутентификации",
        |ex, a, w| {
            let v = arg_value(ex, a, 0)?;
            if matches!(v, Value::Undefined) {
                return Err(bsl_stdlib::bind::type_mismatch(1).into());
            }
            if is_enum(&v, "ПотребоватьСменуПароля") {
                return Ok(Box::new(|p: &mut Params| p.action = Some(0)));
            }
            Err(refuse(GLOBAL, &format!("{w}: значение, которое не наблюдалось")).into())
        },
    ),
    (
        "УстановитьВремяЗавершенияСеансаПриБездействии",
        |ex, a, w| {
            let v = count_arg(ex, a, w, true, u64::from(u32::MAX), Some(IDLE_END_RANGE))?;
            Ok(Box::new(move |p| p.idle_end = Some(v)))
        },
    ),
    (
        "УстановитьВремяПредупрежденияОЗавершенииСеансаПриБездействии",
        |ex, a, w| {
            let v = count_arg(ex, a, w, false, u64::from(u32::MAX), None)?;
            Ok(Box::new(move |p| p.idle_warning = Some(v)))
        },
    ),
];

fn en_name(ru: &str) -> &'static str {
    catalog()
        .find_global_method(ru)
        .map_or("", |m| m.info.name_en.as_str())
}

const STORED_PASSWORD: &str = "ВычислитьСохраняемоеЗначениеПароляПользователя";

fn upper_of_password(password: &str) -> String {
    let one = |c: char| {
        let mut up = c.to_uppercase();
        match (up.next(), up.next()) {
            (Some(u), None) if c.len_utf16() == 1 && u.len_utf16() == 1 => u,
            _ => c,
        }
    };
    password.chars().map(one).collect()
}

fn stored_password(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let refused = |what: &str| refuse(GLOBAL, &format!("{STORED_PASSWORD}{what}"));
    let password = match arg_value(ex, args, 0)? {
        Value::String(s) => s.to_string_lossy(),
        v @ (Value::Undefined | Value::Null | Value::Bool(_) | Value::Number(_)) => {
            crate::settings_storage::text_of(ex, v)?
        }
        _ => return Err(refused(": пароль другого типа").into()),
    };
    let algorithm = match arg_value(ex, args, 1)? {
        Value::Undefined => None,
        v => {
            let known = |name: &str| {
                bsl_stdlib::api::system_enum_value(
                    "ТипАлгоритмаХешированияПаролейПользователей",
                    name,
                )
                .is_some_and(|k| bsl_vm::ops::equal(&k, &v))
            };
            let number = ["SHA1", "SHA256", "SHA512", "PBKDF2SHA256"]
                .into_iter()
                .position(known)
                .and_then(|i| u8::try_from(i).ok());
            Some(number.ok_or_else(|| refused(": тип алгоритма"))?)
        }
    };
    let app = crate::session::application(ex).ok_or_else(outside_call)?;
    app.stored_password_of()
        .and_then(|make| make(&password, &upper_of_password(&password), algorithm))
        .map(|s| Value::from(s.as_str()))
        .ok_or_else(|| refused("").into())
}

pub(crate) fn register(app: &Arc<crate::Application>, reg: &mut Registry) {
    reg.global_fn(
        STORED_PASSWORD,
        en_name(STORED_PASSWORD),
        Arc::new(stored_password),
    );
    let state = app.auth_settings().clone();
    for &(ru, get) in GETTERS {
        let state = state.clone();
        reg.global_fn(
            ru,
            en_name(ru),
            Arc::new(move |ex, _| {
                let p = params(ex, &state, GLOBAL, ru)?;
                match get(&p) {
                    Some(v) => v,
                    None => Err(
                        refuse(GLOBAL, &format!("{ru}: значение, которое не наблюдалось")).into(),
                    ),
                }
            }),
        );
    }
    for &(ru, set) in SETTERS {
        let state = state.clone();
        reg.global_fn(
            ru,
            en_name(ru),
            Arc::new(move |ex, args| {
                let change = set(ex, args, ru)?;
                let stored = state.get(ex);
                let mut asked = stored.clone().unwrap_or_default();
                change(&mut asked);
                if stored.as_ref() == Some(&asked) {
                    return Ok(Value::Undefined);
                }
                administration(ex, crate::ib_timezone::not_admin_error)?;
                set_in_transaction(ex, &state, GLOBAL, ru, move |p| *p = asked)?;
                Ok(Value::Undefined)
            }),
        );
    }
    let cat = catalog();
    let (Some(lock), Some(settings), Some(more), Some(autosave), Some(disclose)) = (
        cat.find_type(LOCK_MANAGER),
        cat.find_type(LOCK_SETTINGS),
        cat.find_type(MORE_MANAGER),
        cat.find_type(AUTOSAVE),
        cat.find_type(DISCLOSE),
    ) else {
        return;
    };
    reg.type_impl(
        settings,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(new_lock_settings(
                    settings,
                    LockData {
                        duration: Number::zero(),
                        attempts: Number::zero(),
                    },
                ))
            })),
        },
    );
    let lock_state = state.clone();
    reg.global_prop(
        "БлокировкаАутентификации",
        "AuthenticationLock",
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(LockManager {
                ty: lock,
                settings,
                state: lock_state.clone(),
            })))
        }),
    );
    reg.global_prop(
        "ДополнительныеНастройкиАутентификации",
        "AdditionalAuthenticationSettings",
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(MoreManager {
                ty: more,
                autosave,
                disclose,
                state: state.clone(),
            })))
        }),
    );
}
