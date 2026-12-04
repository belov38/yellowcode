use crate::bind::{arg_value, is_given, type_mismatch, value_mismatch};
use crate::collections::{
    ctor_not_implemented, method_name, new_array, not_implemented, property_name, type_name,
};
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use brace::Node;
use bsl_prim::{Number, Str};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    RetainedMemory, TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "ИнтернетПрокси";

const PROTOCOLS: [(&str, u32); 3] = [("http", 80), ("https", 443), ("ftp", 21)];

const ALL: [&str; 5] = ["", "http", "https", "ftp", "ftps"];

#[derive(Clone)]
struct Entry {
    protocol: &'static str,
    server: Str,
    port: u32,
    user: Str,
    password: Str,
    os: bool,
}

impl Entry {
    fn empty(protocol: &'static str) -> Entry {
        Entry {
            protocol,
            server: Str::new(),
            port: 0,
            user: Str::new(),
            password: Str::new(),
            os: true,
        }
    }
}

pub(crate) struct InternetProxy {
    ty: TypeIdx,
    entries: RefCell<Vec<Entry>>,
    from_properties: Cell<bool>,
    bypass_local: Cell<bool>,
    bypass: RefCell<Value>,
}

impl InternetProxy {
    pub(crate) fn take_bypass(&self) -> Value {
        self.bypass.replace(Value::Undefined)
    }
}

impl Drop for InternetProxy {
    fn drop(&mut self) {
        let value = std::mem::take(self.bypass.get_mut());
        crate::collections::release(vec![value]);
    }
}

fn refuse(what: &str) -> HostError {
    HostError::not_implemented(TYPE, what)
}

fn ctor(ty: TypeIdx, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 1 {
        return Err(ctor_not_implemented(ty).into());
    }
    if is_given(args.first()) {
        match arg_value(ex, args.first())? {
            Value::Bool(_) => (),
            Value::String(_) | Value::Number(_) => return Err(type_mismatch(1).into()),
            _ => return Err(refuse("Новый: аргумент не Булево").into()),
        }
    }
    Ok(Value::Object(Rc::new(InternetProxy {
        ty,
        entries: RefCell::new(Vec::new()),
        from_properties: Cell::new(false),
        bypass_local: Cell::new(false),
        bypass: RefCell::new(new_array(Vec::new())),
    })))
}

fn known_protocol(s: &Str) -> Option<&'static str> {
    let units = s.units();
    ALL.iter().copied().find(|p| {
        p.len() == units.len()
            && p.bytes()
                .zip(units)
                .all(|(b, &u)| u < 128 && (u as u8).eq_ignore_ascii_case(&b))
    })
}

fn protocol_of(
    ex: &mut Execution,
    a: Option<&Arg>,
    member: &str,
) -> CallResult<Option<&'static str>> {
    if !is_given(a) {
        return Ok(Some(""));
    }
    match arg_value(ex, a)? {
        Value::String(s) => Ok(known_protocol(&s)),
        Value::Undefined | Value::Number(_) => Err(type_mismatch(1).into()),
        _ => Err(refuse(&format!("{member}: протокол не строкой")).into()),
    }
}

fn string_arg(ex: &mut Execution, a: Option<&Arg>, param: usize) -> CallResult<Str> {
    if !is_given(a) {
        return Ok(Str::new());
    }
    match arg_value(ex, a)? {
        Value::String(s) => Ok(s),
        Value::Number(_) if param == 4 => Err(type_mismatch(param).into()),
        _ => Err(refuse("Установить: пользователь или пароль не строкой").into()),
    }
}

fn port_of(n: &Number) -> Option<u32> {
    if *n < Number::from_i64(-(1i64 << 31)) || *n > Number::from_i64((1i64 << 32) - 1) {
        return None;
    }
    Some(n.trunc_to_i64_saturating() as u32)
}

impl InternetProxy {
    fn set_entry(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let protocol = match arg_value(ex, args.first())? {
            Value::String(s) => known_protocol(&s),
            _ => return Err(refuse("Установить: протокол не строкой").into()),
        };
        if protocol == Some("ftps") {
            return Err(refuse("Установить: протокол ftps").into());
        }
        let Some(&(protocol, default)) = PROTOCOLS.iter().find(|(p, _)| Some(*p) == protocol)
        else {
            return Err(value_mismatch(1).into());
        };
        let server = match arg_value(ex, args.get(1))? {
            Value::String(s) => s,
            Value::Number(_) => return Err(type_mismatch(2).into()),
            _ => return Err(refuse("Установить: сервер не строкой").into()),
        };
        let port = if is_given(args.get(2)) {
            match arg_value(ex, args.get(2))? {
                Value::Undefined => default,
                Value::Number(n) => {
                    port_of(&n).ok_or_else(|| refuse("Установить: порт вне −2³¹…2³²−1"))?
                }
                Value::String(_) => return Err(type_mismatch(3).into()),
                _ => return Err(refuse("Установить: порт не числом").into()),
            }
        } else {
            default
        };
        let user = string_arg(ex, args.get(3), 4)?;
        let password = string_arg(ex, args.get(4), 5)?;
        let os = if is_given(args.get(5)) {
            match arg_value(ex, args.get(5))? {
                Value::Bool(b) => b,
                Value::Number(_) => return Err(type_mismatch(6).into()),
                _ => return Err(refuse("Установить: аутентификация ОС не Булево").into()),
            }
        } else {
            true
        };
        let entry = Entry {
            protocol,
            server,
            port,
            user,
            password,
            os,
        };
        self.from_properties.set(false);
        let mut entries = self.entries.borrow_mut();
        match entries.iter_mut().find(|e| e.protocol == entry.protocol) {
            Some(e) => *e = entry,
            None => entries.push(entry),
        }
        Ok(Value::Undefined)
    }

    fn entry(&self, protocol: Option<&str>) -> Entry {
        protocol
            .and_then(|p| {
                self.entries
                    .borrow()
                    .iter()
                    .find(|e| e.protocol == p)
                    .cloned()
            })
            .unwrap_or_else(|| Entry::empty(""))
    }

    fn shared(&self, field: fn(&Entry) -> &Str) -> Str {
        let entries = self.entries.borrow();
        match entries.first() {
            Some(first) if entries.iter().all(|e| field(e) == field(first)) => field(first).clone(),
            _ => Str::new(),
        }
    }

    fn set_shared(
        &self,
        v: Value,
        number: bool,
        field: fn(&mut Entry) -> &mut Str,
    ) -> CallResult<()> {
        let text = match v {
            Value::String(s) => s,
            Value::Number(n) if number && n == Number::from_u64(1) => Str::from("1"),
            _ => return Err(refuse("Пользователь, Пароль: значение не строкой").into()),
        };
        let mut entries = self.entries.borrow_mut();
        if entries.is_empty() {
            entries.extend(ALL.iter().map(|p| Entry::empty(p)));
            self.from_properties.set(true);
        } else if entries.len() != 1 && !self.from_properties.get() {
            return Err(refuse("Пользователь, Пароль: запись при нескольких протоколах").into());
        }
        for e in entries.iter_mut() {
            *field(e) = text.clone();
        }
        Ok(())
    }

    fn name(&self, m: MemberId) -> Option<&'static str> {
        method_name(self.ty, m).or_else(|| property_name(self.ty, m))
    }
}

impl HostObject for InternetProxy {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match property_name(self.ty, m) {
            Some("User") => Ok(Value::String(self.shared(|e| &e.user))),
            Some("Password") => Ok(Value::String(self.shared(|e| &e.password))),
            Some("BypassProxyOnLocal") => Ok(Value::Bool(self.bypass_local.get())),
            Some("BypassProxyOnAddresses") => Ok(self.bypass.borrow().clone()),
            _ => Err(not_implemented(self.ty, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match property_name(self.ty, m) {
            Some("User") => self.set_shared(v, true, |e| &mut e.user),
            Some("Password") => self.set_shared(v, false, |e| &mut e.password),
            Some("BypassProxyOnLocal") => {
                let b = match v {
                    Value::Bool(b) => b,
                    Value::Number(n) if n == Number::from_u64(1) => true,
                    _ => {
                        return Err(refuse(
                            "НеИспользоватьПроксиДляЛокальныхАдресов: значение не Булево",
                        )
                        .into());
                    }
                };
                self.bypass_local.set(b);
                Ok(())
            }
            _ => Err(not_implemented(self.ty, m).into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match self.name(m) {
            Some("Set") => self.set_entry(ex, args),
            Some("Server") => {
                let p = protocol_of(ex, args.first(), "Сервер")?;
                Ok(Value::String(self.entry(p).server))
            }
            Some("Port") => {
                let p = protocol_of(ex, args.first(), "Порт")?;
                Ok(Value::Number(Number::from_u64(u64::from(
                    self.entry(p).port,
                ))))
            }
            Some("User") => {
                let p = protocol_of(ex, args.first(), "Пользователь")?;
                Ok(Value::String(self.entry(p).user))
            }
            Some("Password") => {
                let p = protocol_of(ex, args.first(), "Пароль")?;
                Ok(Value::String(self.entry(p).password))
            }
            Some("UseOSAuthentication") => {
                let p = protocol_of(ex, args.first(), "ИспользоватьАутентификациюОС")?;
                Ok(Value::Bool(self.entry(p).os))
            }
            _ => Err(not_implemented(self.ty, m).into()),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.ty)))
    }
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.mutable();
        let entries = self.entries.borrow();
        visit.bytes(
            (entries.capacity() as u64).saturating_mul(std::mem::size_of::<Entry>() as u64),
        )?;
        for e in entries.iter() {
            visit.string(&e.server)?;
            visit.string(&e.user)?;
            visit.string(&e.password)?;
        }
        drop(entries);
        visit.value(&self.bypass.borrow())?;
        Ok(true)
    }
}

struct ProxyCodec;

impl ValueCodec for ProxyCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        _: &ObjRef,
        _: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        Err(ex.error(refuse("внутреннее представление")))
    }
    fn internal_read(
        &self,
        ex: &mut Execution,
        _: &[Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(ex.error(refuse("внутреннее представление")))
    }
}

pub(crate) fn codec() -> Option<(TypeIdx, Arc<dyn ValueCodec>)> {
    Some((
        catalog().find_type(TYPE)?,
        Arc::new(ProxyCodec) as Arc<dyn ValueCodec>,
    ))
}

pub(crate) fn register(reg: &mut Registry) {
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| ctor(ty, ex, args))),
        },
    );
}
