use crate::Application;
use crate::access_right::{self, Whom};
use crate::meta::{MdKey, MdPath, arg_value, key_with_app, member_name};
use crate::model::{ObjId, ObjKind, StdAttr};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

fn refused(what: &str, member: &str) -> HostError {
    HostError::not_implemented(what, member)
}

fn text(ru: &str, en: &str) -> HostError {
    HostError::text(ru, en)
}

pub(crate) fn register(app: &Application, reg: &mut Registry) {
    reg.global_fn(
        "КонфигурацияИзменена",
        "ConfigurationChanged",
        Arc::new(|_, _| Ok(Value::Bool(false))),
    );
    for spec in &EXTERNAL {
        let Some(ty) = catalog().find_type(spec.manager) else {
            continue;
        };
        reg.global_prop(
            spec.ru,
            spec.en,
            Arc::new(move |_| Ok(Value::Object(Rc::new(ExternalManager { spec, ty })))),
        );
    }
    if let Some(ty) = catalog().find_type("ПараметрыДоступа") {
        let app = app.me();
        reg.global_fn(
            "ПараметрыДоступа",
            "AccessParameters",
            Arc::new(move |ex, args| {
                let Some(app) = app.upgrade() else {
                    return Err(outside_call().into());
                };
                access_parameters(&app, ex, args, ty)
            }),
        );
    }
}

struct ExternalSpec {
    ru: &'static str,
    en: &'static str,
    manager: &'static str,
}

const EXTERNAL: [ExternalSpec; 2] = [
    ExternalSpec {
        ru: "ВнешниеОтчеты",
        en: "ExternalReports",
        manager: "ВнешниеОтчетыМенеджер",
    },
    ExternalSpec {
        ru: "ВнешниеОбработки",
        en: "ExternalDataProcessors",
        manager: "ВнешниеОбработкиМенеджер",
    },
];

struct ExternalManager {
    spec: &'static ExternalSpec,
    ty: TypeIdx,
}

impl ExternalManager {
    fn connect(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        if args.is_empty() {
            return Err(text(
                "Недостаточно фактических параметров",
                "Not enough actual parameters",
            )
            .into());
        }
        let path = match arg_value(ex, args, 0)? {
            Value::Undefined => String::new(),
            Value::String(s) => s.to_string_lossy(),
            Value::Number(n) => n.to_string(),
            _ => return Err(refused(self.spec.manager, "Подключить: путь этого типа").into()),
        };
        if path.is_empty() {
            return Err(text("Неправильный путь к файлу", "Invalid file path").into());
        }
        if path.to_lowercase().starts_with("e1cib/tempstorage/") {
            return Err(
                refused(self.spec.manager, "Подключить: адрес временного хранилища").into(),
            );
        }
        Err(text(
            &format!("Неправильный путь к файлу '{path}'"),
            &format!("Invalid file path '{path}'"),
        )
        .into())
    }

    fn create(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        match arg_value(ex, args, 0)? {
            Value::String(s) if s.is_empty() => {
                Err(text("Каталог не обнаружен ''", "Directory not found ''").into())
            }
            _ => Err(refused(self.spec.manager, "Создать: файл").into()),
        }
    }
}

impl HostObject for ExternalManager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_name(catalog(), self.ty, m).map_or("член", |(_, ru, _)| ru);
        Err(refused(self.spec.manager, name).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_name(catalog(), self.ty, m).map_or("член", |(_, ru, _)| ru);
        Err(refused(self.spec.manager, name).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, _)) = member_name(catalog(), self.ty, m) else {
            return Err(refused(self.spec.manager, "член").into());
        };
        match ru {
            "Подключить" => self.connect(ex, args),
            "Создать" => self.create(ex, args),
            "ПолучитьФорму" => Err(text(
                "Интерактивные операции недоступны",
                "Interactive operations are not available",
            )
            .into()),
            other => Err(refused(self.spec.manager, other).into()),
        }
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<ExternalManager>()
                .is_some_and(|o| o.ty == self.ty),
        )
    }
}

const ACCESS: &str = "ПараметрыДоступа";

fn access_parameters(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &mut [Arg],
    ty: TypeIdx,
) -> CallResult<Value> {
    let ctx = call_ctx(ex).ok_or_else(outside_call)?;
    let user = ctx.sess.user().clone();
    let role = match arg_value(ex, args, 3)? {
        Value::Undefined => None,
        who => match access_right::third_parameter(&who) {
            Ok(Whom::Role(id, owner)) if Arc::ptr_eq(&owner, app) => Some(id),
            Ok(Whom::Role(..)) => return Err(refused(ACCESS, "роль другой конфигурации").into()),
            Ok(Whom::Session) if crate::users::user_value(&who).is_none() => None,
            Ok(Whom::Session | Whom::User(..) | Whom::NewUser) => {
                return Err(refused(ACCESS, "пользователь четвёртым параметром").into());
            }
            Ok(Whom::NoRole) => {
                return Err(refused(ACCESS, "объект метаданных четвёртым параметром").into());
            }
            Err(what) => return Err(refused(ACCESS, what).into()),
        },
    };
    let right = match arg_value(ex, args, 0)? {
        Value::Undefined => None,
        Value::String(s) => {
            let name = s.to_string_lossy();
            Some(access_right::known_right(&name).ok_or_else(|| {
                text(
                    &format!("Указанное право не существует: {name}"),
                    &format!("The right specified doesn't exist: {name}"),
                )
            })?)
        }
        _ => return Err(refused(ACCESS, "право не строка").into()),
    };
    let object = arg_value(ex, args, 1)?;
    let Some((key, owner)) = key_with_app(&object) else {
        return Err(bsl_stdlib::bind::type_mismatch(2).into());
    };
    let MdKey::Path(MdPath::Object(obj)) = key else {
        return Err(refused(ACCESS, "объект метаданных не объект конфигурации").into());
    };
    if !Arc::ptr_eq(owner, app) {
        return Err(refused(ACCESS, "объект другой конфигурации").into());
    }
    let kind = app.model().obj(obj).kind;
    if !matches!(
        kind,
        ObjKind::Catalog
            | ObjKind::Document
            | ObjKind::DocumentJournal
            | ObjKind::ExchangePlan
            | ObjKind::ChartOfCharacteristicTypes
            | ObjKind::InformationRegister
            | ObjKind::AccumulationRegister
            | ObjKind::BusinessProcess
            | ObjKind::Task
    ) {
        return Err(refused(
            ACCESS,
            &format!("вид «{}»", kind.name(platform_catalog::messages::Lang::Ru)),
        )
        .into());
    }
    let answer = |allowed, restricted| {
        Ok(Value::Object(Rc::new(AccessParameters {
            ty,
            allowed,
            restricted,
        })))
    };
    if role.is_none() && !user.no_users && ex.effective_flags().privileged {
        return answer(true, false);
    }
    let fields = match arg_value(ex, args, 2)? {
        Value::Undefined => false,
        Value::String(s) => {
            let names = s.to_string_lossy();
            check_fields(app, obj, &names)?;
            names.split(',').any(|n| !n.trim().is_empty())
        }
        Value::Object(o) if is_array(o.as_ref()) => {
            return Err(text(
                "Недопустимое значение параметра (параметр номер '3') (Массив)",
                "Invalid parameter value (parameter number '3') (Array)",
            )
            .into());
        }
        _ => return Err(refused(ACCESS, "поля не строка").into()),
    };
    let asked = match role {
        Some(id) => crate::SessionUser {
            roles: vec![id],
            no_users: false,
            ..user
        },
        None if user.no_users => return answer(true, false),
        None => user,
    };
    let Some(name) = right else {
        return Err(refused(ACCESS, "право не задано, сеанс с пользователями или роль").into());
    };
    if access_right::applies(kind.md_kind(), name) != Some(true) {
        return Err(refused(ACCESS, &format!("право {name} у этого вида")).into());
    }
    let right = md_model::parts::Right::from_name(name)
        .ok_or_else(|| refused(ACCESS, "право вне словаря"))?;
    let md = app.model().obj(obj).md;
    if !app.has_right(&asked, crate::RightTarget::Object(md), crate::Right(right)) {
        if !fields {
            return Err(refused(ACCESS, "право не дано, поля не названы").into());
        }
        return answer(false, true);
    }
    let restricted = fields
        && crate::records::any_condition(app, &asked, md, right)
        && !crate::records::given_plain(app, &asked, md, right);
    if restricted && crate::records::by_fields(app, &asked, md, right) {
        return Err(refused(ACCESS, "ограничение по полям").into());
    }
    answer(true, restricted)
}

fn is_array(o: &dyn HostObject) -> bool {
    catalog()
        .find_type("Массив")
        .is_some_and(|t| HostObject::type_id(o) == TypeId::of_catalog(t))
}

fn check_fields(app: &Application, obj: ObjId, fields: &str) -> CallResult<()> {
    let def = app.model().obj(obj);
    for name in fields.split(',').map(str::trim).filter(|n| !n.is_empty()) {
        let folded = fold_name(name);
        let std = crate::read::std_attr_named(name);
        let known = def
            .fields
            .iter()
            .any(|f| fold_name(&f.name) == folded || (std.is_some() && f.std == std));
        if known {
            continue;
        }
        let (section, field) = match folded.split_once('.') {
            Some((section, field)) => (section, Some(field)),
            None => (folded.as_str(), None),
        };
        let of_section = |field: &str| {
            [StdAttr::LineNumber, StdAttr::Ref].contains(
                &match crate::read::std_attr_named(field) {
                    Some(std) => std,
                    None => return false,
                },
            )
        };
        if def.tabular.iter().any(|t| {
            fold_name(&t.name) == section
                && field.is_none_or(|n| {
                    of_section(n) || t.fields.iter().any(|f| fold_name(&f.name) == n)
                })
        }) {
            continue;
        }
        return Err(text(
            &format!("Недопустимое значение параметра (параметр номер '3') ({name})"),
            &format!("Invalid parameter value (parameter number '3') ({name})"),
        )
        .into());
    }
    Ok(())
}

struct AccessParameters {
    ty: TypeIdx,
    allowed: bool,
    restricted: bool,
}

impl HostObject for AccessParameters {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, "Доступность", _)) => Ok(Value::Bool(self.allowed)),
            Some((false, "ОграничениеУсловием", _)) => {
                Ok(Value::Bool(self.restricted))
            }
            _ => Err(refused("ПараметрыДоступа", "член").into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_name(catalog(), self.ty, m).map_or("", |(_, ru, _)| ru);
        Err(text(
            &format!("Поле объекта недоступно для записи ({name})"),
            &format!("Object field is read-only ({name})"),
        )
        .into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let name = member_name(catalog(), self.ty, m).map_or("член", |(_, ru, _)| ru);
        Err(refused("ПараметрыДоступа", name).into())
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, _)) => Some(MemberKind::Property {
                readable: true,
                writable: false,
            }),
            _ => None,
        }
    }
}
