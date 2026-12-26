use super::record::{JobRecord, JobState, Live};
use crate::meta::{arg_value, member_name, no_field};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use platform_catalog::catalog;
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub(crate) const TYPE: &str = "ФоновоеЗадание";

pub(crate) struct JobObject {
    ty: TypeIdx,
    pub(crate) record: Arc<JobRecord>,
    live: Live,
}

pub(crate) fn job_value(record: &Arc<JobRecord>) -> CallResult<Value> {
    let live = record.live();
    job_value_with(record, live)
}

pub(crate) fn job_value_with(record: &Arc<JobRecord>, live: Live) -> CallResult<Value> {
    let ty = catalog()
        .find_type(TYPE)
        .ok_or_else(|| HostError::not_implemented(TYPE, "тип"))?;
    Ok(Value::Object(Rc::new(JobObject {
        ty,
        record: record.clone(),
        live,
    })))
}

pub(crate) fn record_of(v: &Value) -> Option<Arc<JobRecord>> {
    match v {
        Value::Object(o) => o
            .as_any()
            .downcast_ref::<JobObject>()
            .map(|j| j.record.clone()),
        _ => None,
    }
}

pub(crate) fn state_value(s: JobState) -> CallResult<Value> {
    catalog()
        .find_type("СостояниеФоновогоЗадания")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, s.value_name()))
        .ok_or_else(|| HostError::not_implemented(TYPE, "Состояние").into())
}

pub(crate) fn timeout_arg(
    ex: &mut Execution,
    args: &[Arg],
    i: usize,
    member: &str,
) -> CallResult<Option<Duration>> {
    if matches!(args.get(i), None | Some(Arg::Omitted)) {
        return Ok(None);
    }
    match arg_value(ex, args, i)? {
        Value::Undefined => Ok(None),
        Value::Number(n) => {
            let s = n.to_f64();
            if !(s.is_finite()) || s < 0.0 {
                return Err(
                    HostError::not_implemented(TYPE, &format!("{member}: таймаут {s}")).into(),
                );
            }
            Ok(Some(Duration::from_secs_f64(s)))
        }
        _ => Err(HostError::not_implemented(TYPE, &format!("{member}: таймаут не Число")).into()),
    }
}

impl JobObject {
    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(TYPE, what)
    }

    fn property(&self, ex: &mut Execution, en: &str, ru: &str) -> CallResult<Value> {
        let r = &self.record;
        if let ("ScheduledJob", Some(id)) = (en, r.scheduled) {
            let manager = ex.global_property("РегламентныеЗадания")?;
            let id = bsl_stdlib::values::new_uuid(*id.as_bytes());
            return Ok(ex.call_method(
                &manager,
                "НайтиПоУникальномуИдентификатору",
                &mut [Arg::Val(id)],
                true,
            )?);
        }
        Ok(match en {
            "UUID" => bsl_stdlib::values::new_uuid(*r.id.as_bytes()),
            "Key" => Value::from(r.key.as_str()),
            "Description" => Value::from(r.description.as_str()),
            "MethodName" => Value::from(r.method.as_str()),
            "State" => return state_value(self.live.state),
            "Begin" => Value::Date(bsl_stdlib::api::server_to_session(ex, self.live.begin)),
            "End" if self.live.state == JobState::Active => Value::Undefined,
            "End" => Value::Date(bsl_stdlib::api::server_to_session(ex, self.live.end)),
            "Location" => Value::from(""),
            "DataSeparation" if !r.separated => bsl_stdlib::new_structure(Vec::new()),
            "ErrorInfo" => match &self.live.error {
                Some(e) => e.to_value(),
                None => Value::Undefined,
            },
            "ParentSessionNumber" => {
                Value::Number(bsl_prim::Number::from_i64(i64::from(r.parent_session)))
            }
            "ScheduledJob" if r.scheduled.is_none() => Value::Undefined,
            _ => return Err(self.refuse(ru).into()),
        })
    }

    fn wait_execution(&self, ex: &mut Execution, args: &[Arg], ru: &str) -> CallResult<Value> {
        let timeout = timeout_arg(ex, args, 0, ru)?;
        let live = self.record.wait(timeout);
        job_value_with(&self.record, live)
    }

    fn messages(&self, ex: &mut Execution, args: &[Arg], ru: &str) -> CallResult<Value> {
        let remove = if matches!(args.first(), None | Some(Arg::Omitted)) {
            false
        } else {
            match arg_value(ex, args, 0)? {
                Value::Bool(b) => b,
                _ => return Err(self.refuse(&format!("{ru}: параметр не Булево")).into()),
            }
        };
        let mut items = Vec::new();
        for m in self.record.messages(remove) {
            items.push(
                crate::user_message::with_text(&m.text, &m.field)
                    .ok_or_else(|| self.refuse("СообщениеПользователю"))?,
            );
        }
        let array = bsl_stdlib::new_array(items);
        Ok(bsl_stdlib::api::new_fixed_array(ex, &array)?)
    }

    fn wait_old(&self, ex: &mut Execution, args: &[Arg], ru: &str) -> CallResult<Value> {
        let timeout = timeout_arg(ex, args, 0, ru)?;
        self.record.wait(timeout);
        Ok(Value::Undefined)
    }

    fn cancel(&self) -> CallResult<Value> {
        self.record
            .cancel
            .store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(Value::Undefined)
    }
}

impl HostObject for JobObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some((false, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        self.property(ex, en, ru)
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let Some((false, ru, _)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
            .with_arg(ru)
            .raw()
            .into())
    }

    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from("ФоновоеЗадание")))
    }

    fn filled_check(&self) -> Option<HostError> {
        let mut e = HostError::text(
            "Проверка мутабельных значений на заполненность не поддерживается",
            "Mutable values filling check is unavailable",
        );
        e.categories = Some(bsl_vm::CategorySet::of(&[bsl_vm::Category::OtherError]));
        Some(e)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        match en {
            "WaitForExecutionCompletion" => self.wait_execution(ex, args, ru),
            "GetUserMessages" => self.messages(ex, args, ru),
            "Cancel" => self.cancel(),
            "WaitForCompletion" => self.wait_old(ex, args, ru),
            _ => Err(self.refuse(ru).into()),
        }
    }
}
