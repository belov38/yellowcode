use crate::meta::member_name;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry,
    RetainedMemory, TypeId, TypeIdx, TypeImpl, UserMessage, Value, creation_number,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "СообщениеПользователю";

#[derive(Default)]
struct State {
    text: Option<Value>,
    field: Option<Value>,
    data_path: Option<Value>,
    data_key: Option<Value>,
    data: Option<Value>,
}

struct Message {
    ty: TypeIdx,
    state: RefCell<State>,
    hash: i32,
}

impl Message {
    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(TYPE, member)
    }

    fn name(&self, m: MemberId) -> Option<(bool, &'static str, &'static str)> {
        member_name(catalog(), self.ty, m)
    }
}

fn string_property(ex: &mut Execution, en: &str, v: &Value) -> CallResult<Str> {
    let s = ex.present(v)?;
    if en != "Field" {
        return Ok(s);
    }
    let text = s.to_string_lossy();
    Ok(if text.contains(' ') {
        Str::from(text.replace(' ', "").as_str())
    } else {
        s
    })
}

fn data_key(m: &Message, ru: &str, v: Value) -> CallResult<Value> {
    if matches!(v, Value::Undefined) || crate::values::refs::as_ref(&v).is_some() {
        return Ok(v);
    }
    let record_key = v.as_object().and_then(|o| {
        o.as_any()
            .downcast_ref::<crate::recordset::RecordKey>()
            .map(|k| k.of_information_register())
    });
    match record_key {
        Some(true) => Ok(v),
        Some(false) => Err(m.refuse(&format!("{ru}: ключ записи")).into()),
        None => Err(crate::session::type_mismatch().into()),
    }
}

fn text_of(v: &Option<Value>) -> Value {
    v.clone().unwrap_or_else(|| Value::String(Str::from("")))
}

impl HostObject for Message {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }

    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        let st = self.state.borrow();
        for v in [&st.text, &st.field, &st.data_path, &st.data_key, &st.data]
            .into_iter()
            .flatten()
        {
            visit.value(v)?;
        }
        Ok(true)
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let st = self.state.borrow();
        match self.name(m) {
            Some((false, _, "Text")) => Ok(text_of(&st.text)),
            Some((false, _, "Field")) => Ok(text_of(&st.field)),
            Some((false, _, "DataPath")) => Ok(text_of(&st.data_path)),
            Some((false, _, "DataKey")) => Ok(st.data_key.clone().unwrap_or(Value::Undefined)),
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name = self.name(m);
        let converted = match name {
            Some((false, _, en @ ("Text" | "Field" | "DataPath"))) => {
                Some(Value::String(string_property(ex, en, &v)?))
            }
            _ => None,
        };
        let mut st = self.state.borrow_mut();
        match (name, converted) {
            (Some((false, _, "Text")), Some(s)) => st.text = Some(s),
            (Some((false, _, "Field")), Some(s)) => st.field = Some(s),
            (Some((false, _, "DataPath")), Some(s)) => st.data_path = Some(s),
            (Some((false, ru, "DataKey")), _) => st.data_key = Some(data_key(self, ru, v)?),
            (Some((_, ru, _)), _) => return Err(self.refuse(ru).into()),
            (None, _) => return Err(self.refuse(&m.0.to_string()).into()),
        }
        Ok(())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match self.name(m) {
            Some((true, _, "SetData")) => {
                let v = crate::meta::arg_value(ex, args, 0)?;
                self.state.borrow_mut().data = Some(v);
                Ok(Value::Undefined)
            }
            Some((true, _, "Message")) => {
                let (text, field) = {
                    let st = self.state.borrow();
                    let text = match text_of(&st.text) {
                        Value::String(s) => s.to_string_lossy(),
                        _ => String::new(),
                    };
                    let field = match text_of(&st.field) {
                        Value::String(s) => s.to_string_lossy(),
                        _ => String::new(),
                    };
                    (text, field)
                };
                if crate::events::in_fill_check() {
                    crate::events::fail_fill_check();
                }
                if let Some(job) = crate::session::call_ctx(ex).and_then(|c| c.sess.job.clone()) {
                    crate::bgjobs::run::move_messages(ex, &job);
                    job.add_messages([crate::bgjobs::record::SentMessage { text, field }]);
                    return Ok(Value::Undefined);
                }
                let (data_path, data_key, data) = {
                    let st = self.state.borrow();
                    let path = match text_of(&st.data_path) {
                        Value::String(s) => s.to_string_lossy(),
                        _ => String::new(),
                    };
                    (path, st.data_key.clone(), st.data.clone())
                };
                let about = data
                    .and_then(|d| ex.get_member(&d, "Ссылка").ok())
                    .filter(|r| !matches!(r, Value::Undefined | Value::Null))
                    .or_else(|| data_key.clone());
                send_about(ex, text, field, data_path, data_key, about);
                Ok(Value::Undefined)
            }
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }
}

pub(crate) struct Sent {
    text: String,
    field: String,
    data_path: String,
    data_key: Option<Value>,
    about: Option<Value>,
}

#[derive(Clone)]
pub struct TakenMessage {
    pub text: String,
    pub field: String,
    pub data_path: String,
    pub about: Option<Value>,
    pub data_key: Option<Value>,
}

pub fn take_messages(ex: &mut Execution) -> Vec<TakenMessage> {
    let (kept, _) = ex.take_messages();
    let sent = crate::session::call_ctx(ex)
        .map(|c| std::mem::take(&mut c.sent))
        .unwrap_or_default();
    let mut used = vec![false; sent.len()];
    let mut out = Vec::with_capacity(kept.len());
    for m in kept {
        let found = sent
            .iter()
            .zip(used.iter_mut())
            .find(|(s, u)| !**u && s.text == m.text);
        let (field, data_path, about, data_key) = match found {
            Some((s, u)) => {
                *u = true;
                (
                    s.field.clone(),
                    s.data_path.clone(),
                    s.about.clone(),
                    s.data_key.clone(),
                )
            }
            None => (String::new(), String::new(), None, None),
        };
        out.push(TakenMessage {
            text: m.text,
            field,
            data_path,
            about,
            data_key,
        });
    }
    out
}

pub(crate) fn send(
    ex: &mut Execution,
    text: String,
    field: String,
    data_path: String,
    data_key: Option<Value>,
) {
    send_about(ex, text, field, data_path, data_key, None);
}

pub(crate) fn send_about(
    ex: &mut Execution,
    text: String,
    field: String,
    data_path: String,
    data_key: Option<Value>,
    about: Option<Value>,
) {
    if let Some(ctx) = crate::session::call_ctx(ex) {
        ctx.sent.push(Sent {
            text: text.clone(),
            field,
            data_path,
            data_key,
            about,
        });
    }
    ex.push_message(UserMessage { text, status: None });
}

fn refuse_global(what: &str) -> bsl_vm::CallError {
    HostError::not_implemented(
        "Глобальный контекст",
        &format!("ПолучитьСообщенияПользователю: {what}"),
    )
    .into()
}

fn get_user_messages(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let remove = if matches!(args.first(), None | Some(Arg::Omitted)) {
        false
    } else {
        match crate::meta::arg_value(ex, args, 0)? {
            Value::Bool(b) => b,
            _ => return Err(refuse_global("параметр не Булево")),
        }
    };
    if crate::session::call_ctx(ex).is_some_and(|c| c.sess.job.is_some()) {
        return Err(refuse_global("в фоновом задании"));
    }
    let (kept, dropped) = ex.take_messages();
    let mut sent = crate::session::call_ctx(ex)
        .map(|c| std::mem::take(&mut c.sent))
        .unwrap_or_default();
    if dropped > 0 {
        for m in kept {
            ex.push_message(m);
        }
        if let Some(c) = crate::session::call_ctx(ex) {
            c.sent = sent;
        }
        return Err(refuse_global("сообщений больше предела исполнения"));
    }
    let mut used = vec![false; sent.len()];
    let mut items = Vec::with_capacity(kept.len());
    for m in &kept {
        ex.charge(1)?;
        let found = sent
            .iter()
            .zip(used.iter_mut())
            .find(|(s, u)| !**u && s.text == m.text);
        let state = match found {
            Some((s, u)) => {
                *u = true;
                State {
                    text: Some(Value::from(s.text.as_str())),
                    field: (!s.field.is_empty()).then(|| Value::from(s.field.as_str())),
                    data_path: (!s.data_path.is_empty()).then(|| Value::from(s.data_path.as_str())),
                    data_key: s.data_key.clone(),
                    data: None,
                }
            }
            None => State {
                text: Some(Value::from(m.text.as_str())),
                ..State::default()
            },
        };
        items.push(new_message(state).ok_or_else(|| refuse_global("СообщениеПользователю"))?);
    }
    if remove {
        sent.clear();
    } else {
        for m in kept {
            ex.push_message(m);
        }
    }
    if let Some(c) = crate::session::call_ctx(ex) {
        c.sent = sent;
    }
    let array = bsl_stdlib::new_array(items);
    Ok(bsl_stdlib::api::new_fixed_array(ex, &array)?)
}

fn new_message(state: State) -> Option<Value> {
    let ty = catalog().find_type(TYPE)?;
    Some(Value::Object(Rc::new(Message {
        ty,
        state: RefCell::new(state),
        hash: creation_number() as i32,
    })))
}

pub(crate) fn with_text(text: &str, field: &str) -> Option<Value> {
    let ty = catalog().find_type(TYPE)?;
    Some(Value::Object(Rc::new(Message {
        ty,
        state: RefCell::new(State {
            text: Some(Value::from(text)),
            field: (!field.is_empty()).then(|| Value::from(field)),
            ..State::default()
        }),
        hash: creation_number() as i32,
    })))
}

pub(crate) fn register(reg: &mut Registry) {
    reg.global_fn(
        "ПолучитьСообщенияПользователю",
        "GetUserMessages",
        Arc::new(get_user_messages),
    );
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(Value::Object(Rc::new(Message {
                    ty,
                    state: RefCell::new(State::default()),
                    hash: creation_number() as i32,
                })))
            })),
        },
    );
}
