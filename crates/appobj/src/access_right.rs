use crate::Application;
use crate::meta::{MdKey, MdPath, arg_value, full_name, key_with_app, type_idx};
use crate::model::{AccumRegType, AppModel, ObjKind, StdAttr, Uuid16};
use crate::rights::{MatrixTarget, Right};
use crate::session::{call_ctx, internal};
use crate::session_info::outside_call;
use crate::users::{UserValue, user_roles, user_value};
use bsl_prim::fold_name;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use md_model::MdKind;
use platform_catalog::catalog;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const NAMES: [(&str, &str); 70] = [
    ("Чтение", "Read"),
    ("Добавление", "Insert"),
    ("Изменение", "Update"),
    ("Удаление", "Delete"),
    ("Проведение", "Posting"),
    ("ОтменаПроведения", "UndoPosting"),
    ("Просмотр", "View"),
    ("ИнтерактивноеДобавление", "InteractiveInsert"),
    ("Редактирование", "Edit"),
    ("ИнтерактивноеУдаление", "InteractiveDelete"),
    ("ИнтерактивнаяПометкаУдаления", "InteractiveSetDeletionMark"),
    (
        "ИнтерактивноеСнятиеПометкиУдаления",
        "InteractiveClearDeletionMark",
    ),
    ("ИнтерактивноеУдалениеПомеченных", "InteractiveDeleteMarked"),
    ("ИнтерактивноеПроведение", "InteractivePosting"),
    (
        "ИнтерактивноеПроведениеНеОперативное",
        "InteractivePostingRegular",
    ),
    ("ИнтерактивнаяОтменаПроведения", "InteractiveUndoPosting"),
    (
        "ИнтерактивноеИзменениеПроведенных",
        "InteractiveChangeOfPosted",
    ),
    ("ВводПоСтроке", "InputByString"),
    ("УправлениеИтогами", "TotalsControl"),
    ("Использование", "Use"),
    ("Администрирование", "Administration"),
    ("АдминистрированиеДанных", "DataAdministration"),
    ("МонопольныйРежим", "ExclusiveMode"),
    ("АктивныеПользователи", "ActiveUsers"),
    ("ЖурналРегистрации", "EventLog"),
    ("ВнешнееСоединение", "ExternalConnection"),
    ("Automation", "Automation"),
    (
        "ИнтерактивноеОткрытиеВнешнихОбработок",
        "InteractiveOpenExtDataProcessors",
    ),
    (
        "ИнтерактивноеОткрытиеВнешнихОтчетов",
        "InteractiveOpenExtReports",
    ),
    ("Получение", "Get"),
    ("Установка", "Set"),
    ("ИнтерактивнаяАктивация", "InteractiveActivate"),
    ("Старт", "Start"),
    ("ИнтерактивныйСтарт", "InteractiveStart"),
    ("Выполнение", "Execute"),
    ("ИнтерактивноеВыполнение", "InteractiveExecute"),
    ("Вывод", "Output"),
    (
        "ОбновлениеКонфигурацииБазыДанных",
        "UpdateDataBaseConfiguration",
    ),
    ("ТонкийКлиент", "ThinClient"),
    ("ВебКлиент", "WebClient"),
    ("ТолстыйКлиент", "ThickClient"),
    ("РежимВсеФункции", "AllFunctionsMode"),
    ("СохранениеДанныхПользователя", "SaveUserData"),
    (
        "ИзменениеСтандартнойАутентификации",
        "StandardAuthenticationChange",
    ),
    (
        "ИзменениеСтандартнойАутентификацииСеанса",
        "SessionStandardAuthenticationChange",
    ),
    (
        "ИзменениеАутентификацииОССеанса",
        "SessionOSAuthenticationChange",
    ),
    (
        "ИнтерактивноеУдалениеПредопределенныхДанных",
        "InteractiveDeletePredefinedData",
    ),
    (
        "ИнтерактивнаяПометкаУдаленияПредопределенныхДанных",
        "InteractiveSetDeletionMarkPredefinedData",
    ),
    (
        "ИнтерактивноеСнятиеПометкиУдаленияПредопределенныхДанных",
        "InteractiveClearDeletionMarkPredefinedData",
    ),
    (
        "ИнтерактивноеУдалениеПомеченныхПредопределенныхДанных",
        "InteractiveDeleteMarkedPredefinedData",
    ),
    (
        "АдминистрированиеРасширенийКонфигурации",
        "ConfigurationExtensionsAdministration",
    ),
    ("ЧтениеИсторииДанных", "ReadDataHistory"),
    ("ПросмотрИсторииДанных", "ViewDataHistory"),
    (
        "ЧтениеИсторииДанныхОтсутствующихДанных",
        "ReadDataHistoryOfMissingData",
    ),
    ("ИзменениеИсторииДанных", "UpdateDataHistory"),
    (
        "ИзменениеИсторииДанныхОтсутствующихДанных",
        "UpdateDataHistoryOfMissingData",
    ),
    (
        "ИзменениеНастроекИсторииДанных",
        "UpdateDataHistorySettings",
    ),
    (
        "ИзменениеКомментарияВерсииИсторииДанных",
        "UpdateDataHistoryVersionComment",
    ),
    (
        "РедактированиеКомментарияВерсииИсторииДанных",
        "EditDataHistoryVersionComment",
    ),
    ("ПереходНаВерсиюИсторииДанных", "SwitchToDataHistoryVersion"),
    (
        "РегистрацияИнформационнойБазыСистемыВзаимодействия",
        "CollaborationSystemInfoBaseRegistration",
    ),
    ("МобильныйКлиент", "MobileClient"),
    ("РежимОсновногоОкнаОбычный", "MainWindowModeNormal"),
    ("РежимОсновногоОкнаРабочееМесто", "MainWindowModeWorkplace"),
    (
        "РежимОсновногоОкнаВстроенноеРабочееМесто",
        "MainWindowModeEmbeddedWorkplace",
    ),
    (
        "РежимОсновногоОкнаПолноэкранноеРабочееМесто",
        "MainWindowModeFullscreenWorkplace",
    ),
    ("РежимОсновногоОкнаКиоск", "MainWindowModeKiosk"),
    ("РежимТехническогоСпециалиста", "TechnicalSpecialistMode"),
    (
        "ЗавершениеМонопольногоРежимаПриНачалеСеанса",
        "ExclusiveModeTerminationAtSessionStart",
    ),
    ("КлиентСистемыАналитики", "AnalyticsSystemClient"),
];

fn vocabulary_name(en: &'static str) -> &'static str {
    if en == "AllFunctionsMode" {
        "TechnicalSpecialistMode"
    } else {
        en
    }
}

const ENUM_RIGHTS: [&str; 16] = [
    "Изменение",
    "Чтение",
    "Просмотр",
    "Добавление",
    "Удаление",
    "Редактирование",
    "ИнтерактивноеДобавление",
    "Проведение",
    "ИнтерактивноеУдаление",
    "Использование",
    "Администрирование",
    "ВводПоСтроке",
    "ИнтерактивнаяПометкаУдаления",
    "Получение",
    "Установка",
    "Старт",
];

pub(crate) fn known_right(name: &str) -> Option<&'static str> {
    static BY_NAME: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    BY_NAME
        .get_or_init(|| {
            NAMES
                .iter()
                .flat_map(|&(ru, en)| [(fold_name(ru), en), (fold_name(en), en)])
                .collect()
        })
        .get(&fold_name(name))
        .copied()
        .map(vocabulary_name)
}

pub(crate) fn applies(kind: MdKind, right: &str) -> Option<bool> {
    mdschema::static_rights_tables()
        .rights_by_kind()
        .find(|(name, _)| *name == kind.as_str())
        .map(|(_, rights)| rights.iter().any(|name| name == right))
}

fn vocabulary_kind(model: &AppModel, key: MdKey) -> Option<MdKind> {
    match key {
        MdKey::Path(MdPath::Configuration) => Some(MdKind::Configuration),
        MdKey::Path(MdPath::Object(id)) => Some(model.obj(id).kind.md_kind()),
        MdKey::Path(MdPath::SessionParam(_)) => Some(MdKind::SessionParameter),
        MdKey::Path(MdPath::Subsystem(_)) => Some(MdKind::Subsystem),
        MdKey::Path(MdPath::Other(i)) => model.config.objects.get(i).map(|o| o.kind),
        _ => None,
    }
}

fn rights_target(model: &AppModel, key: MdKey) -> Option<Option<Uuid16>> {
    match key {
        MdKey::Path(MdPath::Configuration) => Some(None),
        MdKey::Path(MdPath::Object(id)) => Some(Some(model.obj(id).md)),
        MdKey::Path(MdPath::SessionParam(i)) => model.session_params.get(i).map(|p| Some(p.md)),
        MdKey::Path(MdPath::Subsystem(k)) => model.subsystem(k).map(|o| Some(o.id)),
        MdKey::Path(MdPath::Other(i)) => model.config.objects.get(i).map(|o| Some(o.id)),
        _ => None,
    }
}

fn session_right(app: &Application, key: MdKey, right: &str) -> Option<bool> {
    let roles = app.rights.default_roles();
    if right == "Administration" || roles.is_empty() {
        return Some(true);
    }
    roles_right(app, roles, key, right)
}

fn roles_right(app: &Application, roles: &[Uuid16], key: MdKey, right: &str) -> Option<bool> {
    let target = rights_target(app.model(), key)?;
    let right = Right(md_model::parts::Right::from_name(right)?);
    Some(app.rights.any_role(roles, target.as_ref(), right))
}

pub(crate) fn is_admin(app: &Application, user: &crate::SessionUser) -> bool {
    let config = MdKey::Path(MdPath::Configuration);
    let admin = if user.no_users {
        session_right(app, config, "Administration")
    } else {
        roles_right(app, &user.roles, config, "Administration")
    };
    admin == Some(true)
}

pub(crate) fn administers(ex: &Execution, app: &Application, user: &crate::SessionUser) -> bool {
    ex.effective_flags().privileged || is_admin(app, user)
}

pub(crate) fn session_has_right(
    app: &Application,
    user: &crate::SessionUser,
    key: MdKey,
    right: &str,
) -> Option<bool> {
    if user.no_users {
        session_right(app, key, right)
    } else {
        roles_right(app, &user.roles, key, right)
    }
}

pub(crate) enum Whom {
    Session,
    Role(Uuid16, Arc<Application>),
    User(Vec<Uuid16>, Arc<Application>),
}

fn not_admin() -> HostError {
    let mut e = HostError::text(
        "Для выполнения операции необходимо наличие административных прав.",
        "You need administrative rights to perform operation.",
    );
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::ScriptRuntimeError,
        bsl_vm::Category::OtherError,
    ]));
    e
}

fn refused(what: &str) -> HostError {
    HostError::not_implemented("Глобальный контекст", &format!("ПравоДоступа: {what}"))
}

fn given(args: &[Arg], i: usize) -> bool {
    matches!(args.get(i), Some(Arg::Val(_) | Arg::Place(_)))
}

pub(crate) fn third_parameter(who: &Value) -> Result<Whom, &'static str> {
    match user_value(who) {
        Some(UserValue::Anonymous) => Ok(Whom::Session),
        Some(UserValue::OfSessionWithUsers) => user_roles(who)
            .map(|(roles, owner)| Whom::User(roles, owner))
            .ok_or("пользователь сеанса с пользователями"),
        Some(UserValue::Restored) => Err("пользователь из внутренней строки"),
        Some(UserValue::Created) => Err("новый пользователь"),
        None => key_with_app(who)
            .and_then(|(key, owner)| match key {
                MdKey::Path(MdPath::Other(i)) => owner
                    .model()
                    .config
                    .objects
                    .get(i)
                    .filter(|o| o.kind == MdKind::Role)
                    .map(|o| Whom::Role(o.id, owner.clone())),
                _ => None,
            })
            .ok_or(NEITHER),
    }
}

const NEITHER: &str = "пользователь или роль";

fn kind_label(app: &Application, key: MdKey) -> String {
    let Some(cx) = app.md_ctx() else {
        return String::new();
    };
    let ty = match key {
        MdKey::Path(path) => type_idx(&cx, path),
        MdKey::Std(..) => Some(cx.std.idx),
    };
    match (ty, key) {
        (Some(t), _) => catalog().type_info(t).name_ru.clone(),
        (None, MdKey::Path(MdPath::Other(i))) => cx
            .model()
            .config
            .objects
            .get(i)
            .map_or_else(String::new, |o| o.kind.as_str().to_string()),
        (None, _) => String::new(),
    }
}

fn type_mismatch_2() -> HostError {
    let mut e = HostError::key(bsl_stdlib::bind::msg::TYPE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: bsl_stdlib::bind::msg::TYPE_MISMATCH,
        args: vec!["2".to_string()],
        suffix: String::new(),
    });
    e
}

fn bad_attribute(ex: &mut Execution, number: usize, value: &Value) -> CallResult<HostError> {
    let shown = match value {
        Value::Null => String::new(),
        v if matches!(key_with_app(v), Some((MdKey::Std(..), _))) => {
            "ОписаниеСтандартногоРеквизита".to_string()
        }
        v => match ex.call_global("Строка", &mut [Arg::Val(v.clone())])? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        },
    };
    let shown = if shown.is_empty() {
        shown
    } else {
        format!(" ({shown})")
    };
    Ok(HostError::text(
        &format!("Недопустимое значение параметра (параметр номер '{number}'){shown}"),
        &format!("Invalid parameter value (parameter number '{number}'){shown}"),
    ))
}

fn attribute_names(def: &crate::model::ObjDef) -> Option<Vec<StdAttr>> {
    use StdAttr as S;
    Some(match def.kind {
        ObjKind::Catalog => vec![
            S::Ref,
            S::DeletionMark,
            S::Predefined,
            S::PredefinedDataName,
            S::Code,
            S::Description,
            S::Owner,
            S::Parent,
            S::IsFolder,
        ],
        ObjKind::Document => vec![S::Ref, S::DeletionMark, S::Date, S::Number, S::Posted],
        ObjKind::DocumentJournal => vec![
            S::Ref,
            S::DeletionMark,
            S::Date,
            S::Number,
            S::Posted,
            S::DocumentType,
        ],
        ObjKind::ChartOfCharacteristicTypes => vec![
            S::Ref,
            S::DeletionMark,
            S::Predefined,
            S::PredefinedDataName,
            S::Code,
            S::Description,
            S::Parent,
            S::IsFolder,
            S::ValueType,
        ],
        ObjKind::ChartOfAccounts => vec![
            S::Ref,
            S::DeletionMark,
            S::Predefined,
            S::PredefinedDataName,
            S::Code,
            S::Description,
            S::Parent,
            S::Order,
            S::AccountType,
            S::OffBalance,
        ],
        ObjKind::ChartOfCalculationTypes => vec![
            S::Ref,
            S::DeletionMark,
            S::Predefined,
            S::PredefinedDataName,
            S::Code,
            S::Description,
            S::ActionPeriodIsBasic,
        ],
        ObjKind::ExchangePlan => {
            let mut v = vec![
                S::Ref,
                S::DeletionMark,
                S::Code,
                S::Description,
                S::ThisNode,
                S::SentNo,
                S::ReceivedNo,
            ];
            if def.fields.iter().any(|f| f.std == Some(S::ExchangeDate)) {
                v.push(S::ExchangeDate);
            }
            v
        }
        ObjKind::InformationRegister => vec![S::Period, S::Recorder, S::LineNumber, S::Active],
        ObjKind::AccumulationRegister => {
            let mut v = vec![S::Period, S::Recorder, S::LineNumber, S::Active];
            if def.behavior.register_type != Some(AccumRegType::Turnovers) {
                v.push(S::RecordType);
            }
            v
        }
        ObjKind::AccountingRegister => {
            let mut v = vec![S::Period, S::Recorder, S::LineNumber, S::Active, S::Account];
            if !def.behavior.correspondence {
                v.push(S::RecordType);
            }
            v
        }
        ObjKind::CalculationRegister => vec![
            S::Recorder,
            S::LineNumber,
            S::Active,
            S::ActionPeriod,
            S::BegOfActionPeriod,
            S::EndOfActionPeriod,
            S::BegOfBasePeriod,
            S::EndOfBasePeriod,
            S::RegistrationPeriod,
            S::CalculationType,
            S::ReversingEntry,
        ],
        ObjKind::Task => vec![
            S::Ref,
            S::DeletionMark,
            S::Date,
            S::Number,
            S::Description,
            S::Executed,
            S::BusinessProcess,
            S::RoutePoint,
        ],
        ObjKind::BusinessProcess => vec![
            S::Ref,
            S::DeletionMark,
            S::Date,
            S::Number,
            S::Completed,
            S::Started,
            S::HeadTask,
        ],
        ObjKind::Enum | ObjKind::Constant => Vec::new(),
        ObjKind::Sequence | ObjKind::DataProcessor | ObjKind::Report => return None,
    })
}

fn standard_attribute_right(
    ex: &mut Execution,
    user: &crate::SessionUser,
    whom: &Whom,
    (key, owner): (MdKey, &Arc<Application>),
    (name, right): (&str, &'static str),
    (attribute, number): (&Value, usize),
) -> CallResult<Value> {
    let model = owner.model();
    if matches!(key, MdKey::Path(MdPath::Field(..))) {
        return Err(bad_attribute(ex, number, attribute)?.into());
    }
    let MdKey::Path(path @ MdPath::Object(id)) = key else {
        return Err(refused(&format!(
            "стандартный реквизит вида «{}»",
            kind_label(owner, key)
        ))
        .into());
    };
    let def = model.obj(id);
    let Some(names) = attribute_names(def) else {
        return Err(refused(&format!(
            "стандартный реквизит вида «{}»",
            kind_label(owner, key)
        ))
        .into());
    };
    let found = match attribute {
        Value::String(s) => {
            let wanted = fold_name(&s.to_string_lossy());
            names
                .iter()
                .map(|n| n.names())
                .find(|(ru, en)| fold_name(ru) == wanted || fold_name(en) == wanted)
        }
        _ => None,
    };
    let Some((_, attribute)) = found else {
        let numbered = |s: &str| {
            let word = s.trim_end_matches(|c: char| c.is_ascii_digit());
            word.len() < s.len()
                && [
                    "ВидСубконто",
                    "Субконто",
                    "ExtDimensionType",
                    "ExtDimension",
                ]
                .iter()
                .any(|w| fold_name(w) == fold_name(word))
        };
        if let Value::String(s) = attribute
            && def.kind == ObjKind::AccountingRegister
            && numbered(&s.to_string_lossy())
        {
            return Err(refused("стандартный реквизит субконто").into());
        }
        if let Value::String(s) = attribute {
            let sections: &[&str] = match def.kind {
                ObjKind::ChartOfAccounts => &["ВидыСубконто", "ExtDimensionTypes"],
                ObjKind::ChartOfCalculationTypes => &[
                    "ВедущиеВидыРасчета",
                    "LeadingCalculationTypes",
                    "ВытесняющиеВидыРасчета",
                    "DisplacingCalculationTypes",
                    "БазовыеВидыРасчета",
                    "BaseCalculationTypes",
                ],
                _ => &[],
            };
            let s = s.to_string_lossy();
            let first = fold_name(s.split('.').next().unwrap_or(&s));
            if sections.iter().any(|w| fold_name(w) == first) {
                return Err(refused("стандартная табличная часть").into());
            }
        }
        return Err(bad_attribute(ex, number, attribute)?.into());
    };
    if !matches!(right, "View" | "Edit") {
        let cx = owner
            .md_ctx()
            .ok_or_else(|| internal("the metadata context is gone"))?;
        return Err(inapplicable(name, &full_name(&cx, path)).into());
    }
    let right = md_model::parts::Right::from_name(right)
        .map(Right)
        .ok_or_else(|| internal("a right without a name"))?;
    let gives = |roles: &[Uuid16]| {
        let on = MatrixTarget::StandardAttribute {
            owner: def.md,
            name: attribute,
        };
        owner.rights.any_role_target(roles, on, right)
            && owner
                .rights
                .any_role_target(roles, MatrixTarget::Object(def.md), right)
    };
    whom_has((ex, false), owner, user, whom, gives)
}

fn whom_has(
    (ex, command): (&Execution, bool),
    owner: &Arc<Application>,
    user: &crate::SessionUser,
    whom: &Whom,
    gives: impl Fn(&[Uuid16]) -> bool,
) -> CallResult<Value> {
    let answer = match whom {
        Whom::Session if user.no_users => {
            let main = owner.rights.default_roles();
            main.is_empty() || gives(main)
        }
        Whom::Session if ex.effective_flags().privileged => {
            if command && !gives(&user.roles) {
                return Err(refused(
                    "привилегированный режим: право команды, которого нет без него",
                )
                .into());
            }
            true
        }
        Whom::Session => gives(&user.roles),
        Whom::Role(role, of) if Arc::ptr_eq(of, owner) => gives(std::slice::from_ref(role)),
        Whom::Role(..) => return Err(refused("роль другой конфигурации").into()),
        Whom::User(roles, of) => {
            if !Arc::ptr_eq(of, owner) {
                return Err(refused("пользователь другой конфигурации").into());
            }
            if !administers(ex, owner, user) {
                return Err(not_admin().into());
            }
            gives(roles)
        }
    };
    Ok(Value::Bool(answer))
}

fn access_right(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let no_users = call_ctx(ex).ok_or_else(outside_call)?.sess.user().no_users;
    let whom = if given(args, 2) {
        let who = arg_value(ex, args, 2)?;
        match third_parameter(&who) {
            Ok(w) => w,
            Err(NEITHER) if no_users && matches!(arg_value(ex, args, 3)?, Value::Undefined) => {
                if key_with_app(&who).is_some() {
                    return Ok(Value::Bool(false));
                }
                Whom::Session
            }
            Err(what) => return Err(refused(what).into()),
        }
    } else {
        Whom::Session
    };
    let third = !matches!(whom, Whom::Session);
    let attribute = arg_value(ex, args, 3)?;
    let attribute = (!matches!(attribute, Value::Undefined)).then_some(attribute);
    let user = call_ctx(ex).ok_or_else(outside_call)?.sess.user().clone();
    let object = arg_value(ex, args, 1)?;
    let named = matches!(arg_value(ex, args, 0)?, Value::String(_));
    if (user.no_users || matches!(object, Value::Undefined))
        && named
        && (!given(args, 2) || matches!(whom, Whom::Role(..)))
        && key_with_app(&object).is_none()
        && (matches!(
            object,
            Value::Undefined | Value::Null | Value::String(_) | Value::Number(_) | Value::Bool(_)
        ) || crate::recordset::is_structure(&object))
    {
        return Err(type_mismatch_2().into());
    }
    if ex.effective_flags().privileged && user.no_users && matches!(whom, Whom::User(..)) {
        return Err(refused("привилегированный режим с пользователем третьим параметром").into());
    }
    let Value::String(name) = arg_value(ex, args, 0)? else {
        return Err(refused("право не строка").into());
    };
    let name = name.to_string_lossy();
    let Some(right) = known_right(&name) else {
        if third && (attribute.is_none() || matches!(whom, Whom::User(..))) {
            return Err(refused(&format!("неизвестное право {name} с третьим параметром")).into());
        }
        return Err(HostError::text(
            &format!("Указанное право не существует: {name}"),
            &format!("The right specified doesn't exist: {name}"),
        )
        .into());
    };
    let Some((key, owner)) = key_with_app(&object) else {
        return Err(refused("объект не из Метаданные").into());
    };
    if let Some(attribute) = attribute {
        return standard_attribute_right(
            ex,
            &user,
            &whom,
            (key, owner),
            (&name, right),
            (&attribute, 4),
        );
    }
    if matches!(
        key,
        MdKey::Path(MdPath::Field(..) | MdPath::Tabular(..) | MdPath::Command(..))
    ) {
        return child_right(ex, owner, &user, &whom, key, (&name, right));
    }
    if matches!(key, MdKey::Std(..)) {
        return Err(type_mismatch_2().into());
    }
    if let MdKey::Path(MdPath::Object(id)) = key
        && owner.model().obj(id).kind == crate::model::ObjKind::Enum
        && ENUM_RIGHTS.iter().any(|r| known_right(r) == Some(right))
    {
        match &whom {
            Whom::Session if user.no_users => return Ok(Value::Bool(true)),
            Whom::Role(_, of) if Arc::ptr_eq(of, owner) => return Ok(Value::Bool(true)),
            _ => {}
        }
    }
    let verdict = vocabulary_kind(owner.model(), key).and_then(|kind| applies(kind, right));
    let unknown = || {
        refused(&format!(
            "право {name} для вида «{}»",
            kind_label(owner, key)
        ))
    };
    match (verdict, key) {
        (Some(true), _) => {
            let answer = match &whom {
                Whom::Session if user.no_users => session_right(owner, key, right),
                Whom::Session if ex.effective_flags().privileged => Some(true),
                Whom::Session => roles_right(owner, &user.roles, key, right),
                Whom::Role(role, of) => {
                    if !Arc::ptr_eq(of, owner) {
                        return Err(refused("роль другой конфигурации").into());
                    }
                    roles_right(owner, std::slice::from_ref(role), key, right)
                }
                Whom::User(roles, of) => {
                    if !Arc::ptr_eq(of, owner) {
                        return Err(refused("пользователь другой конфигурации").into());
                    }
                    if !administers(ex, owner, &user) {
                        return Err(not_admin().into());
                    }
                    roles_right(owner, roles, key, right)
                }
            };
            answer.map(Value::Bool).ok_or_else(|| unknown().into())
        }
        (Some(false), _) if third => Err(refused(&format!(
            "право {name} неприменимо к виду «{}» с третьим параметром",
            kind_label(owner, key)
        ))
        .into()),
        (Some(false), MdKey::Path(path)) => {
            let cx = owner
                .md_ctx()
                .ok_or_else(|| internal("the metadata context is gone"))?;
            let object = full_name(&cx, path);
            Err(inapplicable(&name, &object).into())
        }
        _ => Err(unknown().into()),
    }
}

fn inapplicable(name: &str, object: &str) -> HostError {
    HostError::text(
        &format!("Право {name} неприменимо к {object}"),
        &format!("Cannot apply the {name} right to {object}"),
    )
}

fn child_right(
    ex: &Execution,
    app: &Arc<Application>,
    user: &crate::SessionUser,
    whom: &Whom,
    key: MdKey,
    (name, right): (&str, &'static str),
) -> CallResult<Value> {
    let model = app.model();
    let MdKey::Path(path) = key else {
        return Err(type_mismatch_2().into());
    };
    let cx = app
        .md_ctx()
        .ok_or_else(|| internal("the metadata context is gone"))?;
    let (ids, rights): (Vec<Option<Uuid16>>, &[&str]) = match path {
        MdPath::Field(o, tab, i) => {
            let def = model.obj(o);
            let mut ids = vec![Some(def.md)];
            let fields = match tab {
                Some(t) => {
                    let section = def.tabular.get(t);
                    ids.push(section.map(|t| t.md));
                    section.map(|t| &t.fields)
                }
                None => Some(&def.fields),
            };
            ids.push(fields.and_then(|f| f.get(i)).and_then(|f| f.md));
            (ids, &["View", "Edit"])
        }
        MdPath::Tabular(o, t) => {
            let def = model.obj(o);
            let section = def.tabular.get(t).map(|t| t.md);
            (vec![Some(def.md), section], &["View", "Edit"])
        }
        MdPath::Command(o, i) => {
            let command = crate::meta::command_id(&cx, o, i);
            (vec![Some(model.obj(o).md), command], &["View"])
        }
        _ => return Err(type_mismatch_2().into()),
    };
    let ids: Vec<Uuid16> = ids
        .into_iter()
        .collect::<Option<_>>()
        .ok_or_else(|| refused("объект без идентификатора"))?;
    if !rights.contains(&right) {
        return Err(inapplicable(name, &full_name(&cx, path)).into());
    }
    let right = md_model::parts::Right::from_name(right)
        .map(Right)
        .ok_or_else(|| internal("a right without a name"))?;
    let command = matches!(key, MdKey::Path(MdPath::Command(..)));
    whom_has((ex, command), app, user, whom, |roles| {
        ids.iter().all(|target| {
            app.rights
                .any_role_target(roles, MatrixTarget::Object(*target), right)
        })
    })
}

fn verify_access_rights(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let refused_here = |what: &str| {
        HostError::not_implemented(
            "Глобальный контекст",
            &format!("ВыполнитьПроверкуПравДоступа: {what}"),
        )
    };
    let attribute = arg_value(ex, args, 2)?;
    let Value::String(name) = arg_value(ex, args, 0)? else {
        return Err(refused_here("право не строка").into());
    };
    let name = name.to_string_lossy();
    let Some(right) = known_right(&name) else {
        return Err(refused_here(&format!("неизвестное право {name}")).into());
    };
    let object = arg_value(ex, args, 1)?;
    let Some((key, owner)) = key_with_app(&object) else {
        return Err(refused_here("объект не из Метаданные").into());
    };
    if vocabulary_kind(owner.model(), key).and_then(|kind| applies(kind, right)) == Some(false) {
        return Err(refused_here(&format!(
            "право {name} неприменимо к виду «{}»",
            kind_label(owner, key)
        ))
        .into());
    }
    if !matches!(attribute, Value::Undefined) {
        let user = call_ctx(ex).ok_or_else(outside_call)?.sess.user().clone();
        if !matches!(right, "View" | "Edit") || (ex.effective_flags().privileged && !user.no_users)
        {
            return Err(refused_here(&format!("стандартный реквизит, право {name}")).into());
        }
        let asked = (name.as_str(), right);
        let on = (key, owner);
        return match standard_attribute_right(
            ex,
            &user,
            &Whom::Session,
            on,
            asked,
            (&attribute, 3),
        )? {
            Value::Bool(true) => Ok(Value::Undefined),
            _ => Err(crate::rights::access_violation().into()),
        };
    }
    let mut two = [
        Arg::Val(Value::String(bsl_prim::Str::from(name.as_str()))),
        Arg::Val(object),
    ];
    match access_right(ex, &mut two)? {
        Value::Bool(true) => Ok(Value::Undefined),
        Value::Bool(false) => Err(crate::rights::access_violation().into()),
        _ => Err(internal("ПравоДоступа answered no Boolean").into()),
    }
}

pub fn unhindered(ex: &mut Execution, md: &Value, name: &str) -> CallResult<bool> {
    if let (Some((key, owner)), Some(right)) = (key_with_app(md), known_right(name))
        && vocabulary_kind(owner.model(), key).and_then(|kind| applies(kind, right)) == Some(false)
    {
        return Ok(true);
    }
    match access_right(ex, &mut [Arg::Val(Value::from(name)), Arg::Val(md.clone())])? {
        Value::Bool(given) => Ok(given),
        _ => Err(internal("ПравоДоступа answered no Boolean").into()),
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.global_fn("ПравоДоступа", "AccessRight", Arc::new(access_right));
    reg.global_fn(
        "ВыполнитьПроверкуПравДоступа",
        "VerifyAccessRights",
        Arc::new(verify_access_rights),
    );
}
