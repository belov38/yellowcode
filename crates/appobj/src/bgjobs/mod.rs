pub(crate) mod object;
pub(crate) mod planner;
pub(crate) mod record;
pub(crate) mod run;

pub use planner::{FIRST_LOOK_MS, Planner};
pub use run::{JobHost, JobStart, ThreadJobHost, local_now, run_job};

use crate::Application;
use crate::errors::{self, keys};
use crate::meta::{arg_value, member_name, no_field};
use crate::session::call_ctx;
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Category, CategorySet, Execution, HostError, HostObject, MemberId, Registry,
    SharedValue, TypeId, TypeIdx, Value,
};
use object::{job_value, job_value_with, record_of, timeout_arg};
use platform_catalog::catalog;
use platform_catalog::messages::Lang;
use record::{JobRecord, JobState, NewJob};
use std::any::Any;
use std::rc::Rc;
use std::sync::{Arc, Weak};

const MANAGER: &str = "ФоновыеЗадания";

type Test = Box<dyn Fn(&JobRecord, &record::Live) -> bool>;

const NOT_SERIALIZABLE: &str = "Параметр фонового задания не поддерживает сериализацию ";

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let c = catalog();
    let (Some(manager), Some(state)) = (
        c.find_type("МенеджерФоновыхЗаданий"),
        c.find_type("СостояниеФоновогоЗадания"),
    ) else {
        return;
    };
    let app = app.clone();
    reg.global_prop(
        MANAGER,
        "BackgroundJobs",
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(Manager {
                app: app.clone(),
                ty: manager,
                state,
            })))
        }),
    );
}

pub(crate) fn execute(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &[Arg],
    member: &str,
) -> CallResult<Value> {
    let c = catalog();
    let (Some(ty), Some(state)) = (
        c.find_type("МенеджерФоновыхЗаданий"),
        c.find_type("СостояниеФоновогоЗадания"),
    ) else {
        return Err(HostError::not_implemented(MANAGER, member).into());
    };
    let manager = Manager {
        app: app.clone(),
        ty,
        state,
    };
    manager.execute(ex, args, member)
}

impl Application {
    pub fn install_job_host(&self, host: &Arc<dyn JobHost>) {
        *self.job_host.lock().unwrap_or_else(|p| p.into_inner()) = Some(Arc::downgrade(host));
    }

    pub(crate) fn job_host(&self) -> Option<Arc<dyn JobHost>> {
        self.job_host
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .and_then(Weak::upgrade)
    }

    pub fn active_background_jobs(&self) -> usize {
        self.bg_jobs
            .snapshot()
            .iter()
            .filter(|r| r.state() == JobState::Active)
            .count()
    }

    pub fn cancel_background_jobs(&self) {
        for r in self.bg_jobs.snapshot() {
            r.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

pub(crate) fn separated(app: &Application) -> bool {
    app.model().config.objects.iter().any(|o| {
        o.kind == md_model::MdKind::CommonAttribute
            && matches!(o.prop("DataSeparation"), Some(md_model::Value::Text(t)) if t == "Separate")
    })
}

struct Manager {
    app: Arc<Application>,
    ty: TypeIdx,
    state: TypeIdx,
}

struct Target {
    module: String,
    method: String,
}

impl Manager {
    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(MANAGER, what)
    }

    fn visible(&self, ex: &mut Execution) -> impl Fn(&JobRecord) -> bool + use<> {
        let (all, me) = match call_ctx(ex) {
            Some(c) => {
                let u = c.sess.user().clone();
                let all = u.no_users || crate::access_right::is_admin(&self.app, &u);
                (all, u.uuid)
            }
            None => (true, crate::model::Uuid16::default()),
        };
        move |r: &JobRecord| all || r.owner == me
    }

    fn get_jobs(&self, ex: &mut Execution, args: &[Arg], member: &str) -> CallResult<Value> {
        let filter = if matches!(args.first(), None | Some(Arg::Omitted)) {
            Vec::new()
        } else {
            let v = arg_value(ex, args, 0)?;
            if !crate::recordset::is_structure(&v) {
                return Err(self.refuse(&format!("{member}: Отбор не Структура")).into());
            }
            bsl_stdlib::structure_fields(&v)
                .ok_or_else(|| self.refuse(&format!("{member}: Отбор не Структура")))?
        };
        let mut tests: Vec<Test> = Vec::new();
        for (key, value) in filter {
            tests.push(self.filter_test(ex, &key, value, member)?);
        }
        let visible = self.visible(ex);
        let mut out = Vec::new();
        for r in self.app.bg_jobs.snapshot() {
            if !visible(&r) {
                continue;
            }
            let live = r.live();
            if tests.iter().all(|t| t(&r, &live)) {
                out.push(job_value_with(&r, live)?);
            }
        }
        Ok(bsl_stdlib::new_array(out))
    }

    fn filter_test(
        &self,
        ex: &Execution,
        key: &str,
        value: Value,
        member: &str,
    ) -> CallResult<Test> {
        let bad = || -> CallResult<Test> {
            Err(self
                .refuse(&format!("{member}: Отбор.{key}: значение"))
                .into())
        };
        let text = |v: &Value| match v {
            Value::String(s) => Some(fold_name(&s.to_string_lossy())),
            _ => None,
        };
        Ok(match fold_name(key).as_str() {
            "состояние" | "state" => {
                let state = self.state;
                if bsl_stdlib::array_items(&value).is_some() {
                    return Ok(Box::new(|_, _| false));
                }
                let Some(e) =
                    bsl_stdlib::enums::as_enum_value(&value).filter(|e| e.type_idx() == state)
                else {
                    return bad();
                };
                let Some(s) = [
                    JobState::Active,
                    JobState::Completed,
                    JobState::Failed,
                    JobState::Canceled,
                ]
                .into_iter()
                .find(|s| catalog().find_enum_value(state, s.value_name()) == Some(e.index())) else {
                    return bad();
                };
                Box::new(move |_, l| l.state == s)
            }
            "ключ" | "key" => match (text(&value), &value) {
                (Some(t), _) => Box::new(move |r, _| fold_name(&r.key) == t),
                (None, Value::Undefined) => Box::new(|r, _| r.key.is_empty()),
                (None, _) => return bad(),
            },
            "наименование" | "description" => match text(&value) {
                Some(t) => Box::new(move |r, _| fold_name(&r.description) == t),
                None => return bad(),
            },
            "имяметода" | "methodname" => match text(&value) {
                Some(t) => Box::new(move |r, _| fold_name(&r.method) == t),
                None => return bad(),
            },
            "уникальныйидентификатор" | "uuid" => {
                match bsl_stdlib::values::uuid_bytes(&value) {
                    Some(b) => {
                        let id = crate::model::Uuid16::from_bytes(b);
                        Box::new(move |r, _| r.id == id)
                    }
                    None => return bad(),
                }
            }
            "начало" | "begin" => match value {
                Value::Date(d) => {
                    let d = bsl_stdlib::api::session_to_server(ex, d);
                    Box::new(move |_, l| l.begin >= d)
                }
                _ => return bad(),
            },
            "конец" | "end" => match value {
                Value::Date(_) => Box::new(|_, _| true),
                _ => return bad(),
            },
            "регламентноезадание" | "scheduledjob" => {
                match (&value, crate::sched::job::job_id_of(&value)) {
                    (_, Some(id)) => Box::new(move |r, _| r.scheduled == Some(id)),
                    (Value::Undefined, _) => Box::new(|_, _| false),
                    _ => return bad(),
                }
            }
            _ => Box::new(|_, _| true),
        })
    }

    fn find_by_id(&self, ex: &mut Execution, args: &[Arg], member: &str) -> CallResult<Value> {
        let v = arg_value(ex, args, 0)?;
        if matches!(v, Value::String(_) | Value::Undefined) {
            return Err(crate::meta::type_mismatch(1).into());
        }
        let Some(b) = bsl_stdlib::values::uuid_bytes(&v) else {
            return Err(self
                .refuse(&format!("{member}: значение не УникальныйИдентификатор"))
                .into());
        };
        let visible = self.visible(ex);
        match self.app.bg_jobs.find(&crate::model::Uuid16::from_bytes(b)) {
            Some(r) if visible(&r) => job_value(&r),
            _ => Ok(Value::Undefined),
        }
    }

    fn execute(&self, ex: &mut Execution, args: &[Arg], member: &str) -> CallResult<Value> {
        let Some(host) = self.app.job_host() else {
            return Err(self
                .refuse(&format!("{member}: нет исполнителя фоновых заданий"))
                .into());
        };
        let name = match arg_value(ex, args, 0)? {
            Value::String(s) => s.to_string_lossy(),
            _ => {
                return Err(self
                    .refuse(&format!("{member}: ИмяМетода не Строка"))
                    .into());
            }
        };
        let target = self.target(&name)?;
        let params = self.params(ex, args, member)?;
        let key = self.text_arg(ex, args, 2, member, "Ключ")?;
        let description = self.text_arg(ex, args, 3, member, "Наименование")?;
        let (user, parent, parent_temp) = match call_ctx(ex) {
            Some(c) => (
                c.sess.user().clone(),
                c.sess.number(),
                c.sess.temp.job_side(),
            ),
            None => return Err(crate::session_info::outside_call().into()),
        };
        let begin = run::local_now(ex).ok_or_else(|| self.refuse("ТекущаяДата"))?;
        let area_zone = crate::ib_timezone::of_area(&self.app, ex)?;
        let area = if key.is_empty() {
            None
        } else {
            crate::fo_version::session_area(ex, &self.app)?
        };
        let record = Arc::new(JobRecord::new(NewJob {
            id: crate::history::random_v4(),
            key,
            description,
            method: name,
            owner: user.uuid,
            parent_session: parent,
            scheduled: None,
            location: String::new(),
            begin,
            separated: separated(&self.app),
            area,
        }));
        if !self.app.bg_jobs.add_unless_active(&record) {
            return job_value(&record);
        }
        let start = JobStart {
            record: record.clone(),
            user,
            module: target.module,
            method: target.method,
            args: params,
            parent_temp: Some(parent_temp),
            safe_mode: ex.effective_flags().safe_mode,
            area_zone,
        };
        if let Err(e) = host.start(start) {
            record.finish(
                JobState::Failed,
                begin,
                Some(record::SentError::text(&format!("internal: {e}"))),
            );
            return Err(self
                .refuse(&format!("{member}: задание не запущено"))
                .into());
        }
        job_value(&record)
    }

    fn target(&self, name: &str) -> CallResult<Target> {
        let Some((module, method)) = name.split_once('.') else {
            let mut text = errors::render(keys::PARAMETER_VALUE_MISMATCH, &["1"], Lang::Ru);
            if !name.is_empty() {
                text = format!("{text} ({name})");
            }
            let mut e = HostError::text(&text, &text);
            e.categories = Some(CategorySet::of(&[Category::ScriptUseError]));
            return Err(e.into());
        };
        let not_found = || -> CallResult<Target> {
            let text = format!("Метод задания не найден:  {module}:{method}");
            let mut e = HostError::text(&text, &text);
            e.categories = Some(CategorySet::default());
            Err(e.into())
        };
        let Some(flags) = self.app.names().common_flags(module) else {
            return not_found();
        };
        if flags.global {
            return Err(self
                .refuse(&format!("Выполнить: глобальный модуль «{module}»"))
                .into());
        }
        if !flags.server {
            return not_found();
        }
        let Some(m) = self
            .app
            .modules()
            .module_ref(&format!("ОбщийМодуль.{module}.Модуль"))
        else {
            return not_found();
        };
        let Ok(compiled) = self.app.modules().compiled(m) else {
            return Err(self
                .refuse(&format!("Выполнить: модуль «{module}» не компилируется"))
                .into());
        };
        match compiled.method(method) {
            Some((_, code)) if code.export => Ok(Target {
                module: module.to_owned(),
                method: method.to_owned(),
            }),
            _ => not_found(),
        }
    }

    fn params(
        &self,
        ex: &mut Execution,
        args: &[Arg],
        member: &str,
    ) -> CallResult<Vec<SharedValue>> {
        if matches!(args.get(1), None | Some(Arg::Omitted)) {
            return Ok(Vec::new());
        }
        let v = arg_value(ex, args, 1)?;
        if matches!(v, Value::Undefined) {
            return Ok(Vec::new());
        }
        let Some(items) = is_plain_array(&v)
            .then(|| bsl_stdlib::array_items(&v))
            .flatten()
        else {
            return Err(crate::meta::type_mismatch(2).into());
        };
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            if let Some(t) = platform_type(ex, item)
                && !t.serializable
            {
                return Err(HostError::text(NOT_SERIALIZABLE, NOT_SERIALIZABLE).into());
            }
            match crate::transfer::shared_copy(ex, item)? {
                Some(s) => out.push(s),
                None => {
                    let name = platform_type(ex, item)
                        .map_or("прикладной", |t| t.name_ru.as_str());
                    return Err(self
                        .refuse(&format!("{member}: параметр типа {name}"))
                        .into());
                }
            }
        }
        Ok(out)
    }

    fn text_arg(
        &self,
        ex: &mut Execution,
        args: &[Arg],
        i: usize,
        member: &str,
        what: &str,
    ) -> CallResult<String> {
        if matches!(args.get(i), None | Some(Arg::Omitted)) {
            return Ok(String::new());
        }
        match arg_value(ex, args, i)? {
            Value::String(s) => Ok(s.to_string_lossy()),
            Value::Undefined => Ok(String::new()),
            v => match ex.call_global("Строка", &mut [Arg::Val(v)])? {
                Value::String(s) => Ok(s.to_string_lossy()),
                _ => Err(self.refuse(&format!("{member}: {what}")).into()),
            },
        }
    }

    fn wait_execution(&self, ex: &mut Execution, args: &[Arg], member: &str) -> CallResult<Value> {
        let records = self.job_array(ex, args, member)?;
        let timeout = timeout_arg(ex, args, 1, member)?;
        let before: Vec<JobState> = records.iter().map(|r| r.state()).collect();
        if records.iter().any(|r| r.is_running()) {
            self.app.bg_jobs.wait_any(timeout, || {
                records.iter().zip(&before).any(|(r, b)| r.state() != *b)
            });
        }
        let mut out = Vec::with_capacity(records.len());
        for r in &records {
            out.push(job_value(r)?);
        }
        Ok(bsl_stdlib::new_array(out))
    }

    fn job_array(
        &self,
        ex: &mut Execution,
        args: &[Arg],
        member: &str,
    ) -> CallResult<Vec<Arc<JobRecord>>> {
        let v = arg_value(ex, args, 0)?;
        let Some(items) = is_plain_array(&v)
            .then(|| bsl_stdlib::array_items(&v))
            .flatten()
        else {
            return Err(self
                .refuse(&format!("{member}: ФоновыеЗадания не Массив"))
                .into());
        };
        items
            .iter()
            .map(|v| {
                record_of(v).ok_or_else(|| {
                    self.refuse(&format!("{member}: элемент не ФоновоеЗадание"))
                        .into()
                })
            })
            .collect()
    }
}

fn is_plain_array(v: &Value) -> bool {
    catalog()
        .find_type("Массив")
        .is_some_and(|idx| v.type_id() == TypeId::of_catalog(idx))
}

fn platform_type(ex: &Execution, v: &Value) -> Option<&'static platform_catalog::TypeInfo> {
    let Value::Object(_) = v else {
        return None;
    };
    let types = ex.runtime().types();
    if types.app_type(v.type_id()).is_some() {
        return None;
    }
    let idx = types.catalog_type(v.type_id())?;
    catalog().types().get(usize::from(idx.0))
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(no_field(&m.0.to_string()).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(no_field(&m.0.to_string()).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        match en {
            "GetBackgroundJobs" => self.get_jobs(ex, args, ru),
            "FindByUUID" => self.find_by_id(ex, args, ru),
            "Execute" => self.execute(ex, args, ru),
            "WaitForExecutionCompletion" => self.wait_execution(ex, args, ru),
            "WaitForCompletion" => self.wait_execution(ex, args, ru).map(|_| Value::Undefined),
            _ => Err(self.refuse(ru).into()),
        }
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(0x6267_6a00 | i32::from(self.ty.0 as u8))
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Manager>()
                .is_some_and(|o| Arc::ptr_eq(&o.app, &self.app)),
        )
    }
}
