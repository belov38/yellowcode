use crate::Application;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

pub(crate) fn path_separator() -> &'static str {
    if cfg!(windows) { "\\" } else { "/" }
}

pub(crate) fn platform_type() -> &'static str {
    platform_type_of(std::env::consts::OS, std::env::consts::ARCH)
}

fn platform_type_of(os: &str, arch: &str) -> &'static str {
    match (os, arch) {
        ("windows", "x86") => "Windows_x86",
        ("windows", _) => "Windows_x86_64",
        ("macos", _) => "MacOS_x86_64",
        ("linux", "aarch64") => "Linux_ARM64",
        ("linux", "x86") => "Linux_x86",
        _ => "Linux_x86_64",
    }
}

const LOCALE_CODES: &str = include_str!("server_env_locales.txt");

const LOCALE_NAMES_RU: &str = include_str!("server_env_locale_names.txt");

fn locale_code_presentation(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    const WHAT: &str = "ПредставлениеКодаЛокализации";
    let refuse = |what: &str| HostError::not_implemented("Глобальный контекст", what);
    let language = ex.env().locale().split('_').next().unwrap_or_default();
    if !language.eq_ignore_ascii_case("ru") {
        return Err(refuse("ПредставлениеКодаЛокализации (язык сеанса не русский)").into());
    }
    let v = crate::meta::arg_value(ex, args, 0)?;
    if let Value::String(s) = &v {
        let code = s.to_string_lossy();
        if let Some(name) = LOCALE_CODES
            .lines()
            .zip(LOCALE_NAMES_RU.lines())
            .find_map(|(c, n)| c.eq_ignore_ascii_case(&code).then_some(n))
        {
            return Ok(Value::from(name));
        }
    } else if !matches!(
        v,
        Value::Undefined | Value::Null | Value::Number(_) | Value::Bool(_) | Value::Date(_)
    ) {
        return Err(refuse(&format!("{WHAT}: значение другого типа")).into());
    }
    let text = bsl_stdlib::present::present(ex, &v)?.to_string_lossy();
    let (ru, en) = ("Ошибочное имя локализации", "Incorrect localization name");
    Err(if text.is_empty() {
        HostError::text(ru, en)
    } else {
        HostError::text(&format!("{ru} '{text}'"), &format!("{en} '{text}'"))
    }
    .into())
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    reg.global_fn(
        "ПолучитьРазделительПути",
        "GetPathSeparator",
        Arc::new(|_, _| Ok(Value::from(path_separator()))),
    );
    reg.global_fn(
        "ПолучитьРазделительПутиСервера",
        "GetServerPathSeparator",
        Arc::new(|_, _| Ok(Value::from(path_separator()))),
    );
    reg.global_fn(
        "КонфигурацияБазыДанныхИзмененаДинамически",
        "DataBaseConfigurationChangedDynamically",
        Arc::new(|_, _| Ok(Value::Bool(false))),
    );
    let machine = app.options().machine.clone();
    let bin_dir = machine.bin_dir.clone();
    reg.global_fn(
        "КаталогПрограммы",
        "BinDir",
        Arc::new(move |_, _| match &bin_dir {
            Some(dir) => Ok(Value::from(dir.as_str())),
            None => {
                Err(HostError::not_implemented("Глобальный контекст", "КаталогПрограммы").into())
            }
        }),
    );
    let url = machine.infobase_url;
    reg.global_fn(
        "ПолучитьНавигационнуюСсылкуИнформационнойБазы",
        "GetInfoBaseURL",
        Arc::new(move |_, _| match &url {
            Some(url) => Ok(Value::from(url.as_str())),
            None => Err(HostError::not_implemented(
                "Глобальный контекст",
                "ПолучитьНавигационнуюСсылкуИнформационнойБазы",
            )
            .into()),
        }),
    );
    reg.global_fn(
        "ПолучитьДопустимыеКодыЛокализации",
        "GetAvailableLocaleCodes",
        Arc::new(|ex, _| {
            ex.reserve((LOCALE_CODES.len() as u64).saturating_mul(4))?;
            let codes: Vec<Value> = LOCALE_CODES.lines().map(Value::from).collect();
            Ok(bsl_stdlib::new_array(codes))
        }),
    );
    reg.global_fn(
        "ПредставлениеКодаЛокализации",
        "LocaleCodePresentation",
        Arc::new(locale_code_presentation),
    );
    register_com_object(reg, &app.options().machine.com_classes);
    let computer = app.options().computer_name.clone();
    reg.global_fn(
        "ИмяКомпьютера",
        "ComputerName",
        Arc::new(move |_, _| match &computer {
            Some(name) => Ok(Value::from(name.as_str())),
            None => Err(HostError::not_implemented("Глобальный контекст", "ИмяКомпьютера").into()),
        }),
    );
}

fn register_com_object(reg: &mut Registry, classes: &[String]) {
    let Some(ty) = catalog().find_type("COMObject") else {
        return;
    };
    let classes: Vec<String> = classes.iter().map(|c| c.to_lowercase()).collect();
    reg.replace_type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| {
                let prog_id = match args.first() {
                    Some(Arg::Val(Value::String(s))) => Some(s.to_string_lossy()),
                    Some(Arg::Place(p)) => match p.get(ex)? {
                        Value::String(s) => Some(s.to_string_lossy()),
                        _ => None,
                    },
                    _ => None,
                };
                match prog_id {
                    Some(id) if args.len() == 1 && classes.contains(&id.to_lowercase()) => {
                        Ok(Value::Object(Rc::new(ComStub {
                            ty,
                            names: std::cell::RefCell::new(Vec::new()),
                        })))
                    }
                    _ => Err(HostError::not_implemented("COMОбъект", "Новый").into()),
                }
            })),
        },
    );
}

struct ComStub {
    ty: TypeIdx,
    names: std::cell::RefCell<Vec<String>>,
}

impl ComStub {
    fn refusal(&self, m: MemberId) -> HostError {
        let name = usize::try_from(m.0)
            .ok()
            .and_then(|i| self.names.borrow().get(i).cloned())
            .unwrap_or_else(|| m.0.to_string());
        HostError::not_implemented("COMОбъект", &name)
    }
}

impl HostObject for ComStub {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from("COMОбъект")))
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let mut names = self.names.borrow_mut();
        let i = match names.iter().position(|n| n == name) {
            Some(i) => i,
            None => {
                names.push(name.to_string());
                names.len() - 1
            }
        };
        u32::try_from(i).ok().map(MemberId)
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(self.refusal(m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(self.refusal(m).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(self.refusal(m).into())
    }
}
