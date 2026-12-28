use crate::Application;
use crate::meta::{arg_value, member_name};
use crate::settings_desc::{Fields, as_description, new_description};
use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, FatalError, FatalKind, HostError, HostObject, MemberId,
    MemberKind, ModuleRef, Place, TypeId, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const HANDLER_WEIGHT: u32 = 1000;

pub const HANDLER_RAISED: &str = "an exception of a handler of a settings storage";

const EXPORT_BASE: u32 = 1 << 23;

pub(crate) fn manager(app: &Arc<Application>, name: &str) -> Option<Value> {
    let ty = app.types()?.storage_manager(name)?;
    Some(Value::Object(Rc::new(ConfigStorage {
        app: app.clone(),
        name: name.to_string(),
        ty,
    })))
}

pub(crate) fn named_by(app: &Application, prop: &str) -> Option<String> {
    use md_model::{MdKind, Value as Mv};
    let config = &app.model().config;
    let r = config.props.iter().find(|p| p.name == prop)?;
    let Mv::Ref(r) = &r.value else {
        return None;
    };
    let storages = || {
        config
            .objects
            .iter()
            .filter(|o| o.kind == MdKind::SettingsStorage)
    };
    if let Some(id) = r.id
        && let Some(o) = storages().find(|o| o.id == id)
    {
        return Some(o.name.clone());
    }
    let (word, name) = r.name.split_once('.')?;
    let word = fold_name(word);
    if word != fold_name("SettingsStorage") && word != fold_name("ХранилищеНастроек")
    {
        return None;
    }
    let name = fold_name(name);
    storages()
        .find(|o| fold_name(&o.name) == name)
        .map(|o| o.name.clone())
}

struct ConfigStorage {
    app: Arc<Application>,
    name: String,
    ty: TypeId,
}

const HANDLERS: [(&str, &str, &str); 4] = [
    ("Сохранить", "ОбработкаСохранения", "SaveProcessing"),
    ("Загрузить", "ОбработкаЗагрузки", "LoadProcessing"),
    (
        "ПолучитьОписание",
        "ОбработкаПолученияОписания",
        "GetDescriptionProcessing",
    ),
    (
        "УстановитьОписание",
        "ОбработкаУстановкиОписания",
        "SetDescriptionProcessing",
    ),
];

fn bad_param(n: usize) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec![n.to_string()],
        suffix: String::new(),
    });
    e
}

impl ConfigStorage {
    fn type_name(&self) -> String {
        format!("ХранилищеНастроекМенеджер.{}", self.name)
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(&self.type_name(), member)
    }

    fn module(&self) -> Option<ModuleRef> {
        self.app
            .modules()
            .module_ref(&format!("ХранилищеНастроек.{}.МодульМенеджера", self.name))
    }

    fn handler(&self, ex: &mut Execution, method: &str) -> CallResult<Option<(ModuleRef, String)>> {
        let Some(module) = self.module() else {
            return Ok(None);
        };
        let Some((_, ru, en)) = HANDLERS.iter().find(|h| h.0 == method) else {
            return Ok(None);
        };
        let compiled = self
            .app
            .modules()
            .compiled_or_fatal(module, ex.lang())
            .map_err(bsl_vm::CallError::Exc)?;
        let name = [*ru, *en]
            .iter()
            .find_map(|n| compiled.method(n).map(|(_, m)| m.name.name.to_string()));
        Ok(name.map(|n| (module, n)))
    }

    fn user(&self, ex: &mut Execution, args: &[Arg], at: usize) -> CallResult<Str> {
        match args.get(at) {
            None | Some(Arg::Omitted) => Ok(Str::new()),
            Some(_) => match arg_value(ex, args, at)? {
                Value::String(s) => Ok(s),
                _ => Err(bad_param(at + 1).into()),
            },
        }
    }

    fn key(ex: &mut Execution, args: &[Arg], at: usize) -> CallResult<Value> {
        match args.get(at) {
            None | Some(Arg::Omitted) => Ok(Value::Undefined),
            Some(_) => arg_value(ex, args, at),
        }
    }

    fn description(ex: &mut Execution, args: &[Arg], at: usize) -> CallResult<Value> {
        let v = Self::key(ex, args, at)?;
        if matches!(v, Value::Undefined) || as_description(&v).is_some() {
            Ok(v)
        } else {
            Err(bad_param(at + 1).into())
        }
    }

    fn run(&self, ex: &mut Execution, method: &str, args: &mut [Arg]) -> CallResult<bool> {
        let Some((module, name)) = self.handler(ex, method)? else {
            return Ok(false);
        };
        if matches!(
            ex.call_global("БезопасныйРежим", &mut [])?,
            Value::Bool(true) | Value::String(_)
        ) {
            return Err(self
                .refuse(&format!("{method}: обработчик в безопасном режиме"))
                .into());
        }
        let inst = self
            .app
            .instance_in_call(ex, module)
            .map_err(bsl_vm::CallError::Exc)?;
        match ex.call_weighted(&inst, &name, args, HANDLER_WEIGHT) {
            Ok(_) => Ok(true),
            Err(Exception::Fatal(f)) => Err(bsl_vm::CallError::Exc(Exception::Fatal(f))),
            Err(Exception::Catchable(info)) => {
                let text = format!(
                    "Не реализовано в реплике ({}.{method}: исключение в обработчике {name})",
                    self.type_name()
                );
                Err(bsl_vm::CallError::Exc(Exception::Fatal(Rc::new(
                    FatalError {
                        kind: FatalKind::Later {
                            what: HANDLER_RAISED,
                            stage: "settings storages of the configuration",
                        },
                        text,
                        cause: Some(info),
                    },
                ))))
            }
        }
    }

    fn save(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let object = Self::key(ex, args, 0)?;
        let settings = Self::key(ex, args, 1)?;
        let value = Self::key(ex, args, 2)?;
        let description = Self::description(ex, args, 3)?;
        let user = self.user(ex, args, 4)?;
        let mut call = [
            Arg::Place(Place::temp(object)),
            Arg::Place(Place::temp(settings)),
            Arg::Place(Place::temp(value)),
            Arg::Place(Place::temp(description)),
            Arg::Place(Place::temp(Value::String(user))),
        ];
        self.run(ex, "Сохранить", &mut call)?;
        Ok(Value::Undefined)
    }

    fn load(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let object = Self::key(ex, args, 0)?;
        let settings = Self::key(ex, args, 1)?;
        let description = Self::description(ex, args, 2)?;
        let user = self.user(ex, args, 3)?;
        let out = Place::temp(Value::Undefined);
        let mut call = [
            Arg::Place(Place::temp(object)),
            Arg::Place(Place::temp(settings)),
            Arg::Place(out.clone()),
            Arg::Place(Place::temp(description)),
            Arg::Place(Place::temp(Value::String(user))),
        ];
        self.run(ex, "Загрузить", &mut call)?;
        Ok(out.temp_value().unwrap_or(Value::Undefined))
    }

    fn get_description(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let object = Self::key(ex, args, 0)?;
        let settings = Self::key(ex, args, 1)?;
        let user = self.user(ex, args, 2)?;
        let description = new_description(Fields {
            object_key: object.clone(),
            settings_key: settings.clone(),
            presentation: Str::new(),
            user: user.clone(),
        })
        .ok_or_else(|| self.refuse("ПолучитьОписание: ОписаниеНастроек"))?;
        let mut call = [
            Arg::Place(Place::temp(object)),
            Arg::Place(Place::temp(settings)),
            Arg::Place(Place::temp(description.clone())),
            Arg::Place(Place::temp(Value::String(user))),
        ];
        self.run(ex, "ПолучитьОписание", &mut call)?;
        Ok(description)
    }

    fn set_description(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let object = Self::key(ex, args, 0)?;
        let settings = Self::key(ex, args, 1)?;
        let description = Self::key(ex, args, 2)?;
        if as_description(&description).is_none() {
            return Err(bad_param(1).into());
        }
        let user = self.user(ex, args, 3)?;
        let key = Place::temp(settings);
        let mut call = [
            Arg::Place(Place::temp(object)),
            Arg::Place(key.clone()),
            Arg::Place(Place::temp(description)),
            Arg::Place(Place::temp(Value::String(user))),
        ];
        self.run(ex, "УстановитьОписание", &mut call)?;
        Ok(key.temp_value().unwrap_or(Value::Undefined))
    }
}

impl HostObject for ConfigStorage {
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        visit.work(1)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.type_name().as_str())))
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.unmodeled(ex, m))
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(self.unmodeled(ex, m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if let Some(i) = m.0.checked_sub(EXPORT_BASE) {
            return self.call_export(ex, i, args);
        }
        match self.member(ex, m) {
            Some((true, "Сохранить")) => self.save(ex, args),
            Some((true, "Загрузить")) => self.load(ex, args),
            Some((true, "ПолучитьОписание")) => self.get_description(ex, args),
            Some((true, "УстановитьОписание")) => self.set_description(ex, args),
            _ => Err(self.unmodeled(ex, m)),
        }
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let (_, i, _) = self.export(name)?;
        EXPORT_BASE.checked_add(i).map(MemberId)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let module = self.module()?;
        let compiled = self.app.modules().compiled(module).ok()?;
        let code = compiled
            .methods
            .get(m.0.checked_sub(EXPORT_BASE)? as usize)?;
        let clamp = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        let required = code
            .params
            .iter()
            .rposition(|p| p.default.is_none())
            .map_or(0, |i| i + 1);
        Some(MemberKind::Method {
            is_function: code.kind == bsl_syntax::ast::MethodKind::Function,
            min_args: clamp(required),
            max_args: Some(clamp(code.params.len())),
        })
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(0x7363_0000 | (self.ty.0 & 0xffff) as i32)
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let same = |o: &ConfigStorage| Arc::ptr_eq(&o.app, &self.app) && o.name == self.name;
        Some(
            other
                .as_any()
                .downcast_ref::<ConfigStorage>()
                .is_some_and(same),
        )
    }
}

impl ConfigStorage {
    fn member(&self, ex: &Execution, m: MemberId) -> Option<(bool, &'static str)> {
        let t = ex.runtime().types().app_type(self.ty)?.template?;
        member_name(catalog(), t, m).map(|(method, ru, _)| (method, ru))
    }

    fn export(&self, name: &str) -> Option<(ModuleRef, u32, String)> {
        let module = self.module()?;
        let compiled = self.app.modules().compiled(module).ok()?;
        let (i, code) = compiled.method(name).filter(|(_, code)| code.export)?;
        Some((module, i, code.name.name.to_string()))
    }

    fn intercepted(&self, module: ModuleRef) -> bool {
        let mods = self.app.modules();
        (0..self.app.options().extensions.len()).any(|i| mods.layer_runs(i, module))
    }

    fn call_export(&self, ex: &mut Execution, i: u32, args: &mut [Arg]) -> CallResult<Value> {
        let module = self
            .module()
            .ok_or_else(|| crate::session::internal("no manager module of the settings storage"))?;
        let name = self
            .app
            .modules()
            .compiled(module)
            .ok()
            .and_then(|c| {
                c.methods
                    .get(i as usize)
                    .map(|code| code.name.name.to_string())
            })
            .ok_or_else(|| {
                crate::session::internal("no such method of the settings storage module")
            })?;
        if self.intercepted(module) {
            return Err(self
                .refuse(&format!("{name}: модуль менеджера перехвачен расширением"))
                .into());
        }
        let inst = self
            .app
            .instance_in_call(ex, module)
            .map_err(bsl_vm::CallError::Exc)?;
        ex.call_weighted(&inst, &name, args, crate::objects::EXPORT_CALL_WEIGHT)
            .map_err(bsl_vm::CallError::Exc)
    }

    fn unmodeled(&self, ex: &Execution, m: MemberId) -> bsl_vm::CallError {
        match self.member(ex, m) {
            Some((_, ru)) => self.refuse(ru).into(),
            None => crate::session::internal("unknown member of a settings storage manager").into(),
        }
    }
}
