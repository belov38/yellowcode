use super::coll::{self, CollTy};
use super::object::{info, root_text, synonym_text};
use super::{MdCtx, MdKey, MdPath, fold, no_field, not_implemented, root_kind, value_of};
use crate::model::{FieldDef, FieldRole, ObjId};
use bsl_prim::{BslDate, Number, fold_name};
use bsl_vm::{CallResult, Execution, HostError, TypeId, Value};
use md_model::{Codec, MdKind, MdRef, Prop, TypedValue, Value as Mv};
use platform_catalog::{Member, TypeIdx, TypeKind, messages::Lang};
use std::sync::Arc;

pub(crate) fn type_mismatch(n: usize) -> HostError {
    let mut e = HostError::key(bsl_stdlib::bind::msg::TYPE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: bsl_stdlib::bind::msg::TYPE_MISMATCH,
        args: vec![n.to_string()],
        suffix: String::new(),
    });
    e
}

fn prop_of<'a>(props: &'a [Prop], name: &str) -> Option<&'a Prop> {
    let xml = XML_NAMES
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(name))
        .map_or(name, |(_, x)| *x);
    props.iter().find(|p| p.name.eq_ignore_ascii_case(xml))
}

const XML_NAMES: [(&str, &str); 5] = [
    ("FillingValue", "FillValue"),
    ("ActionsWritingOnPost", "RegisterRecordsWritingOnPost"),
    ("PrivilegedPostingMode", "PostInPrivilegedMode"),
    ("PrivilegedUnpostingMode", "UnpostInPrivilegedMode"),
    ("ParameterUsageMode", "ParameterUseMode"),
];

fn is_undefined_prop(f: &str) -> bool {
    f.starts_with("модуль") || matches!(f, "справка" | "макет" | "предопределенные")
}

fn is_unmodeled_collection(f: &str) -> bool {
    matches!(
        f,
        "характеристики"
            | "агрегаты"
            | "признакиучета"
            | "признакиучетасубконто"
            | "колонки"
            | "операции"
            | "параметры"
            | "каналы"
            | "стандартныетабличныечасти"
            | "дополнительныеиндексы"
    )
}

pub(crate) fn obj_get(
    cx: &Arc<MdCtx>,
    ex: &mut Execution,
    path: MdPath,
    ru: &str,
    en: &str,
) -> CallResult<Value> {
    if matches!(path, MdPath::WebOperation(..) | MdPath::WebParameter(..)) {
        return super::web::get(cx, path, ru, en);
    }
    let f = fold(ru);
    let inf = info(cx, path).ok_or_else(|| no_field(ru))?;
    let (obj, tab) = match path {
        MdPath::Object(o) => (Some(o), None),
        MdPath::Tabular(o, t) => (Some(o), Some(t)),
        _ => (None, None),
    };
    let model = cx.model();
    if matches!(
        path,
        MdPath::Template(..) | MdPath::HttpUrlTemplate(..) | MdPath::HttpMethod(..)
    ) {
        let property = prop_of(inf.props, en);
        let value = property.map(|p| &p.value);
        let url_template = matches!(path, MdPath::HttpUrlTemplate(..)) && en == "Template";
        if (en == "Synonym" && !matches!(value, Some(Mv::LStr(_))))
            || ((en == "Comment" || url_template) && !matches!(value, Some(Mv::Text(_))))
            || (url_template && !property.is_some_and(|p| p.codec == Codec::Str))
        {
            return Err(not_implemented(ru).into());
        }
    }
    if let MdPath::Subsystem(k) = path {
        match f.as_str() {
            "подсистемы" => return super::subsystems::nested(cx, k),
            "состав" => return super::subsystems::content(cx, k),
            _ if super::subsystems::is_refused(&f) => return Err(not_implemented(ru).into()),
            _ => {}
        }
    }
    if let MdPath::Other(i) = path
        && f == "состав"
        && model
            .config
            .objects
            .get(i)
            .is_some_and(|o| o.kind == md_model::MdKind::CommonAttribute)
    {
        return super::ca_content::content(cx, i);
    }
    if let MdPath::Other(i) = path
        && f == "состав"
        && model
            .config
            .objects
            .get(i)
            .is_some_and(|o| o.kind == md_model::MdKind::FunctionalOption)
    {
        return super::fo_content::content(cx, i);
    }
    if let MdPath::Object(o) = path
        && f == "состав"
        && model.obj(o).kind == crate::model::ObjKind::ExchangePlan
    {
        return super::plan_content::content(cx, o);
    }
    match f.as_str() {
        "имя" => return Ok(Value::from(inf.name)),
        "синоним" => {
            let s = inf
                .synonym
                .map(|s| synonym_text(s, &cx.model().lang_code))
                .unwrap_or_default();
            return Ok(Value::from(s.as_str()));
        }
        "комментарий" => return Ok(Value::from(inf.comment)),
        "стандартныереквизиты" => {
            return Ok(match obj {
                Some(o) => coll::std_coll(cx, o, tab),
                None => coll::new_coll(cx, CollTy::Std, Vec::new()),
            });
        }
        "реквизиты" | "измерения" | "ресурсы" | "реквизитыадресации" =>
        {
            let role = match f.as_str() {
                "измерения" => FieldRole::Dimension,
                "ресурсы" => FieldRole::Resource,
                "реквизитыадресации" => FieldRole::AddressingAttribute,
                _ => FieldRole::Attribute,
            };
            return Ok(match obj {
                Some(o) => coll::fields_coll(cx, o, tab, role),
                None => coll::new_coll(cx, CollTy::Objects, Vec::new()),
            });
        }
        "табличныечасти" => {
            return Ok(match (obj, tab) {
                (Some(o), None) => coll::tabular_coll(cx, o),
                _ => coll::new_coll(cx, CollTy::Objects, Vec::new()),
            });
        }
        "значенияперечисления" => {
            return Ok(match (obj, tab) {
                (Some(o), None) => coll::enum_values_coll(cx, o),
                _ => coll::new_coll(cx, CollTy::Objects, Vec::new()),
            });
        }
        "стандартныетабличныечасти"
            if obj.is_some_and(|o| {
                tab.is_none() && model.obj(o).kind == crate::model::ObjKind::ChartOfCalculationTypes
            }) =>
        {
            return Ok(super::stdtab::tabs(cx));
        }
        "формы" => {
            return Ok(match (obj, tab) {
                (Some(o), None) => coll::forms_coll(cx, o),
                _ => coll::new_coll(cx, CollTy::Objects, Vec::new()),
            });
        }
        "команды" | "макеты" => {
            let Some(o) = obj.filter(|_| tab.is_none()) else {
                return Err(not_implemented(ru).into());
            };
            return if f == "команды" {
                coll::commands_coll(cx, o)
            } else {
                coll::templates_coll(cx, o)
            };
        }
        "признакиучета" | "признакиучетасубконто" => {
            return match obj.filter(|o| {
                tab.is_none() && model.obj(*o).kind == crate::model::ObjKind::ChartOfAccounts
            }) {
                Some(o) => coll::flags_coll(cx, o, f == "признакиучетасубконто"),
                None => Err(not_implemented(ru).into()),
            };
        }
        "графы" => {
            return match obj.filter(|o| {
                tab.is_none() && model.obj(*o).kind == crate::model::ObjKind::DocumentJournal
            }) {
                Some(o) => coll::columns_coll(cx, o),
                None => Err(not_implemented(ru).into()),
            };
        }
        "операции" if matches!(path, MdPath::Other(s) if model.config.objects.get(s).is_some_and(|o| o.kind == MdKind::WebService)) =>
        {
            let MdPath::Other(s) = path else {
                return Err(not_implemented(ru).into());
            };
            return super::web::operations(cx, s);
        }
        "шаблоныurl" => {
            let MdPath::Other(s) = path else {
                return Err(not_implemented(ru).into());
            };
            return super::http::urls(cx, s);
        }
        "методы" => {
            let MdPath::HttpUrlTemplate(s, u) = path else {
                return Err(not_implemented(ru).into());
            };
            return super::http::methods(cx, s, u);
        }
        "характеристики" if tab.is_none() => {
            return super::chars::characteristics(cx, path, ru);
        }
        s if is_undefined_prop(s) => return Ok(Value::Undefined),
        s if is_unmodeled_collection(s) => return Err(not_implemented(ru).into()),
        _ => {}
    }
    if let MdPath::Subscription(i) = path
        && let Some(def) = model.subscriptions.get(i)
    {
        match f.as_str() {
            "событие" => return Ok(Value::from(event_ru(&def.event).as_str())),
            "обработчик" => {
                let h = format!("{}.{}", def.handler.0, def.handler.1);
                return Ok(Value::from(h.as_str()));
            }
            _ => {}
        }
    }
    if en == "MethodName"
        && let MdPath::Other(i) = path
        && model
            .config
            .objects
            .get(i)
            .is_some_and(|o| o.kind == MdKind::ScheduledJob)
    {
        return match prop_of(inf.props, en).map(|p| &p.value) {
            Some(Mv::Text(t)) => t
                .strip_prefix("CommonModule.")
                .map(Value::from)
                .ok_or_else(|| not_implemented(ru).into()),
            _ => Err(not_implemented(ru).into()),
        };
    }
    if matches!(path, MdPath::Command(..)) && matches!(en, "Group" | "Shortcut" | "Picture") {
        return Err(not_implemented(ru).into());
    }
    if matches!(path, MdPath::Column(..)) && en == "References" {
        return column_references(cx, prop_of(inf.props, en).map(|p| &p.value), ru);
    }
    if matches!(path, MdPath::Column(..))
        && en == "Indexing"
        && !matches!(
            prop_of(inf.props, en).map(|p| &p.value),
            Some(Mv::Text(t)) if t == "Index" || t == "DontIndex"
        )
    {
        return Err(not_implemented(ru).into());
    }
    if matches!(path, MdPath::HttpMethod(..)) && matches!(en, "HTTPMethod" | "Handler") {
        return Err(not_implemented(ru).into());
    }
    let kind = match path {
        MdPath::Object(o) => Some(model.obj(o).kind.name(Lang::Ru)),
        MdPath::Command(..) => Some("Команда"),
        MdPath::Column(..) => Some("Графа"),
        _ => None,
    };
    let owner = match path {
        MdPath::Field(o, t, _) => Some((o, t)),
        _ => None,
    };
    if let Some(v) = super::choice::property(cx, ex, owner, en, ru, prop_of(inf.props, en)) {
        return v;
    }
    let Some(p) = prop_of(inf.props, en) else {
        if f == "принадлежностьобъекта" {
            return enum_by_name(cx, "ПринадлежностьОбъекта", "Native")
                .ok_or_else(|| not_implemented(ru).into());
        }
        return Err(not_implemented(ru).into());
    };
    convert(cx, ex, kind, ru, p)
}

pub(crate) fn predefined_names(
    cx: &Arc<MdCtx>,
    ex: &mut Execution,
    path: MdPath,
) -> CallResult<Value> {
    let names: Vec<Value> = match path {
        MdPath::Object(o) => cx
            .cfg_index
            .get(&cx.model().obj(o).md)
            .and_then(|i| cx.model().config.objects.get(*i))
            .and_then(|m| m.predefined())
            .map(|p| p.iter().map(|i| Value::from(i.name.as_str())).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let array = bsl_stdlib::new_array(names);
    let mut args = [bsl_vm::Arg::Val(array)];
    Ok(ex.construct_by_name("ФиксированныйМассив", &mut args)?)
}

fn event_ru(xml: &str) -> String {
    let ru = match xml {
        "BeforeWrite" => "ПередЗаписью",
        "OnWrite" => "ПриЗаписи",
        "BeforeDelete" => "ПередУдалением",
        "Posting" => "ОбработкаПроведения",
        "UndoPosting" => "ОбработкаУдаленияПроведения",
        "Filling" => "ОбработкаЗаполнения",
        "FillCheckProcessing" => "ОбработкаПроверкиЗаполнения",
        "OnCopy" => "ПриКопировании",
        "OnSetNewNumber" => "ПриУстановкеНовогоНомера",
        "OnSetNewCode" => "ПриУстановкеНовогоКода",
        other => other,
    };
    ru.to_string()
}

pub(crate) fn root_get(
    cx: &Arc<MdCtx>,
    ex: &mut Execution,
    ru: &str,
    en: &str,
) -> CallResult<Value> {
    let f = fold(ru);
    if let Some(kind) = root_kind(en) {
        return Ok(coll::root_coll(cx, kind));
    }
    if is_undefined_prop(&f) {
        return Ok(Value::Undefined);
    }
    let props = &cx.model().config.props;
    match f.as_str() {
        "свойстваобъектов" => return super::objprops::root(cx),
        "имя" => return Ok(Value::from(root_text(cx, "Name").as_str())),
        "синоним" => {
            return Ok(match prop_of(props, "Synonym").map(|p| &p.value) {
                Some(Mv::LStr(s)) => Value::from(synonym_text(s, &cx.model().lang_code).as_str()),
                _ => Value::from(""),
            });
        }
        _ => {}
    }
    let p = prop_of(props, en).ok_or_else(|| no_field(ru))?;
    convert(cx, ex, Some(ROOT_KIND), ru, p)
}

pub(crate) fn root_index(cx: &Arc<MdCtx>, key: &Value) -> CallResult<Value> {
    let Value::String(s) = key else {
        return Err(not_implemented("[ключ не строка]").into());
    };
    let name = s.to_string_lossy();
    let kind = match cx.catalog.find_member(cx.root.idx, &name) {
        Some(Member::Property(p)) => root_kind(&p.name_en),
        _ => None,
    };
    match kind {
        Some(kind) => Ok(coll::root_coll(cx, kind)),
        None => Err(not_implemented(&format!("{name}[не коллекция]")).into()),
    }
}

pub(crate) fn std_synonym(cx: &Arc<MdCtx>, obj: ObjId, fd: &FieldDef) -> String {
    let def = cx.model().obj(obj);
    let declared = cx
        .cfg_index
        .get(&def.md)
        .and_then(|i| cx.model().config.objects.get(*i))
        .and_then(|m| {
            let want = fd.std.map(|s| fold_name(s.names().1))?;
            m.standard_attributes()
                .iter()
                .find(|a| fold_name(&a.name) == want)
        })
        .and_then(|a| prop_of(&a.props, "Synonym"));
    match declared.map(|p| &p.value) {
        Some(Mv::LStr(s)) => synonym_text(s, &cx.model().lang_code),
        _ => synonym_text(&fd.synonym, &cx.model().lang_code),
    }
}

pub(crate) fn std_get(
    cx: &Arc<MdCtx>,
    ex: &mut Execution,
    owner: super::choice::Owner,
    fd: &FieldDef,
    ru: &str,
    en: &str,
) -> CallResult<Value> {
    let f = fold(ru);
    let declared = super::choice::std_property(cx, owner, fd.std, en);
    if let Some(v) = super::choice::property(cx, ex, Some(owner), en, ru, declared) {
        return v;
    }
    let obj = owner.0;
    let def = cx.model().obj(obj);
    let sa = cx
        .cfg_index
        .get(&def.md)
        .and_then(|i| cx.model().config.objects.get(*i))
        .and_then(|m| {
            let want = fd.std.map(|s| fold_name(s.names().1))?;
            m.standard_attributes()
                .iter()
                .find(|a| fold_name(&a.name) == want)
        });
    let xml = sa.and_then(|a| prop_of(&a.props, en));
    match f.as_str() {
        "имя" => Ok(Value::from(fd.name.as_str())),
        "синоним" => Ok(Value::from(std_synonym(cx, obj, fd).as_str())),
        "комментарий" => Ok(Value::from(match xml.map(|p| &p.value) {
            Some(Mv::Text(t)) => t.as_str(),
            _ => "",
        })),
        "тип" => crate::values::typedesc::from_standard(&cx.app, ex, &fd.types),
        "проверказаполнения" => {
            let lit = match xml.map(|p| &p.value) {
                Some(Mv::Text(t)) => t.as_str(),
                _ if fd.fill_check => "ShowError",
                _ => "DontCheck",
            };
            enum_by_name(cx, "ПроверкаЗаполнения", lit).ok_or_else(|| not_implemented(ru).into())
        }
        _ => match xml {
            Some(p) => convert(cx, ex, None, ru, p),
            None => Err(not_implemented(ru).into()),
        },
    }
}

fn enum_by_name(cx: &MdCtx, type_ru: &str, literal: &str) -> Option<Value> {
    let t = cx.catalog.find_type(type_ru)?;
    bsl_stdlib::enums::enum_value(t, literal)
}

const ROOT_KIND: &str = "Корень";

const ENUM_TYPES: [(&str, &str, &str); 39] = [
    (
        "РежимИспользованияПараметра",
        "Команда",
        "РежимИспользованияПараметраКоманды",
    ),
    ("Отображение", "Команда", "ОтображениеКнопки"),
    ("ТипКода", "Справочник", "ТипКодаСправочника"),
    ("ТипКода", "ПланВидовРасчета", "ТипКодаПланаВидовРасчета"),
    (
        "ТипКода",
        "ПланВидовХарактеристик",
        "ТипКодаПланаВидовХарактеристик",
    ),
    ("ТипКода", "ПланСчетов", "ТипКодаПланаСчетов"),
    ("ТипНомера", "Документ", "ТипНомераДокумента"),
    ("ТипНомера", "БизнесПроцесс", "ТипНомераБизнесПроцесса"),
    ("ТипНомера", "Задача", "ТипНомераЗадачи"),
    (
        "ПериодичностьНомера",
        "Документ",
        "ПериодичностьНомераДокумента",
    ),
    (
        "ПериодичностьНомера",
        "БизнесПроцесс",
        "ПериодичностьНомераБизнесПроцесса",
    ),
    ("СерииКодов", "Справочник", "СерииКодовСправочника"),
    ("СерииКодов", "ПланСчетов", "СерииКодовПланаСчетов"),
    (
        "СерииКодов",
        "ПланВидовХарактеристик",
        "СерииКодовПланаВидовХарактеристик",
    ),
    ("ДопустимаяДлинаКода", "", "ДопустимаяДлина"),
    ("ДопустимаяДлинаНомера", "", "ДопустимаяДлина"),
    (
        "ОсновноеПредставление",
        "Справочник",
        "ОсновноеПредставлениеСправочника",
    ),
    (
        "ОсновноеПредставление",
        "ПланВидовХарактеристик",
        "ОсновноеПредставлениеВидаХарактеристики",
    ),
    (
        "ОсновноеПредставление",
        "ПланВидовРасчета",
        "ОсновноеПредставлениеВидаРасчета",
    ),
    (
        "ОсновноеПредставление",
        "ПланСчетов",
        "ОсновноеПредставлениеСчета",
    ),
    (
        "ОсновноеПредставление",
        "Задача",
        "ОсновноеПредставлениеЗадачи",
    ),
    (
        "ОсновноеПредставление",
        "ПланОбмена",
        "ОсновноеПредставлениеПланаОбмена",
    ),
    ("Использование", "", "ИспользованиеРеквизита"),
    ("ВидРегистра", "", "ВидРегистраНакопления"),
    (
        "Периодичность",
        "РегистрСведений",
        "ПериодичностьРегистраСведений",
    ),
    (
        "Периодичность",
        "РегистрРасчета",
        "ПериодичностьРегистраРасчета",
    ),
    ("РежимЗаписи", "", "РежимЗаписиРегистра"),
    (
        "ЗаписьДвиженийПриПроведении",
        "",
        "ЗаписьДвиженийПриПроведении",
    ),
    (
        "УдалениеДвижений",
        "",
        "УдалениеДвиженийПриОтменеПроведения",
    ),
    (
        "РежимУправленияБлокировкойДанных",
        ROOT_KIND,
        "РежимУправленияБлокировкойДанныхПоУмолчанию",
    ),
    (
        "РежимУправленияБлокировкойДанных",
        "",
        "РежимУправленияБлокировкойДанных",
    ),
    ("ИспользованиеПодчинения", "", "ИспользованиеПодчинения"),
    ("ВидИерархии", "", "ВидИерархии"),
    ("ИсторияДанных", "", "ИспользованиеИсторииДанных"),
    (
        "ПолнотекстовыйПоиск",
        "",
        "ИспользованиеПолнотекстовогоПоиска",
    ),
    ("БыстрыйВыбор", "", "ИспользованиеБыстрогоВыбора"),
    ("ВыборГруппИЭлементов", "", "ГруппыИЭлементы"),
    (
        "ПовторноеИспользованиеСеансов",
        "",
        "РежимПовторногоИспользованияСеансов",
    ),
    (
        "ОсновнойРежимЗапуска",
        "",
        "РежимЗапускаКлиентскогоПриложения",
    ),
];

const DECLARED_TYPES: [(&str, &str); 7] = [
    ("АвтоИспользование", "АвтоИспользованиеОбщегоРеквизита"),
    (
        "ИспользованиеРазделяемыхДанных",
        "ИспользованиеРазделяемыхДанныхОбщегоРеквизита",
    ),
    (
        "РазделениеАутентификации",
        "РазделениеАутентификацииОбщегоРеквизита",
    ),
    ("РазделениеДанных", "РазделениеДанныхОбщегоРеквизита"),
    (
        "РазделениеПользователей",
        "РазделениеПользователейОбщегоРеквизита",
    ),
    (
        "РазделениеРасширенийКонфигурации",
        "РазделениеРасширенийКонфигурацииОбщегоРеквизита",
    ),
    (
        "ЗависимостьОтВидовРасчета",
        "ИспользованиеБазыПланаВидовРасчета",
    ),
];

fn enum_type(cx: &MdCtx, kind: Option<&str>, ru: &str, literal: &str) -> Option<TypeIdx> {
    let ok = |t: TypeIdx| {
        cx.catalog.type_info(t).kind == TypeKind::Enum
            && cx.catalog.find_enum_value(t, literal).is_some()
    };
    for (prop, k, en) in ENUM_TYPES {
        if prop == ru
            && (k.is_empty() || Some(k) == kind)
            && let Some(t) = cx.catalog.find_type(en).filter(|t| ok(*t))
        {
            return Some(t);
        }
    }
    for (prop, en) in DECLARED_TYPES {
        if prop == ru
            && let Some(t) = cx.catalog.find_type(en).filter(|t| ok(*t))
        {
            return Some(t);
        }
    }
    cx.catalog.find_type(ru).filter(|t| ok(*t))
}

const CURRENT_VERSION: &str = "Version8_5_1";

fn number_of(text: &str) -> Value {
    match Number::parse(text) {
        Some(n) => Value::Number(n),
        None => Value::from(text),
    }
}

pub(crate) fn convert(
    cx: &Arc<MdCtx>,
    ex: &mut Execution,
    kind: Option<&str>,
    ru: &str,
    p: &Prop,
) -> CallResult<Value> {
    if p.codec == Codec::StyleValue {
        return match &p.value {
            Mv::Xml(e) => crate::style::value(ex, e),
            other => {
                let shape: String = format!("{other:?}").chars().take(200).collect();
                Err(not_implemented(&format!("{ru}: {shape}")).into())
            }
        };
    }
    match &p.value {
        Mv::Bool(b) => Ok(Value::Bool(*b)),
        Mv::LStr(s) => Ok(Value::from(synonym_text(s, &cx.model().lang_code).as_str())),
        Mv::Text(t) => match p.codec {
            Codec::Enum => {
                let lit = if t == CURRENT_VERSION {
                    "DontUse"
                } else {
                    t.as_str()
                };
                enum_type(cx, kind, ru, lit)
                    .and_then(|ty| bsl_stdlib::enums::enum_value(ty, lit))
                    .ok_or_else(|| not_implemented(ru).into())
            }
            Codec::Int => Number::parse(t)
                .map(Value::Number)
                .ok_or_else(|| not_implemented(ru).into()),
            Codec::Event => Ok(Value::from(event_ru(t).as_str())),
            Codec::Str | Codec::Method | Codec::Color | Codec::Shortcut | Codec::CmdGroup => {
                Ok(Value::from(t.as_str()))
            }
            _ => Err(not_implemented(ru).into()),
        },
        Mv::Ref(r) => Ok(match resolve_ref(cx, r) {
            Some(path) => value_of(cx, ex, MdKey::Path(path)),
            None => Value::Undefined,
        }),
        Mv::RefList(list) => {
            let items = list
                .iter()
                .filter_map(|r| resolve_ref(cx, r))
                .map(MdKey::Path)
                .collect();
            Ok(coll::new_coll(cx, CollTy::Values, items))
        }
        Mv::Typed(t) => typed(cx, ex, t, ru),
        Mv::Type(t) => crate::values::typedesc::from_metadata(&cx.app, ex, t),
        Mv::FieldList(_) | Mv::StandardAttributes(_) | Mv::Xml(_) => {
            Err(not_implemented(ru).into())
        }
    }
}

fn typed(cx: &MdCtx, ex: &mut Execution, t: &TypedValue, ru: &str) -> CallResult<Value> {
    Ok(match t {
        TypedValue::Nil => Value::Undefined,
        TypedValue::Str(s) => Value::from(s.as_str()),
        TypedValue::Number(s) => number_of(s),
        TypedValue::Bool(b) => Value::Bool(*b),
        TypedValue::Date(s) => parse_date(s).ok_or_else(|| not_implemented(ru))?,
        TypedValue::DesignTimeRef(s) => {
            design_time_ref(&cx.app, ex, s)?.ok_or_else(|| not_implemented(ru))?
        }
        TypedValue::EmptyTypeDescription => crate::values::typedesc::from_metadata(
            &cx.app,
            ex,
            &md_model::TypeDescription::default(),
        )?,
        TypedValue::FixedArray(_) => {
            return Err(not_implemented(ru).into());
        }
    })
}

pub(super) fn design_time_ref(
    app: &Arc<crate::Application>,
    ex: &mut Execution,
    text: &str,
) -> CallResult<Option<Value>> {
    let seg: Vec<&str> = text.split('.').collect();
    let (Some(head), Some(rest)) = (seg.get(..2), seg.get(2..)) else {
        return Ok(None);
    };
    let Some(MdPath::Object(obj)) = app.model().find_full_name(&head.join(".")) else {
        return Ok(None);
    };
    Ok(match rest {
        [e] if e.eq_ignore_ascii_case("EmptyRef") => {
            Some(crate::values::refs::empty_ref(app, obj)?)
        }
        [v, item] if v.eq_ignore_ascii_case("EnumValue") => {
            crate::managers::enum_value(app, obj, item)?
        }
        [item] => {
            let want = fold_name(item);
            if !app
                .predefined_item_names(obj)
                .iter()
                .any(|(_, n)| fold_name(n) == want)
            {
                return Ok(None);
            }
            crate::read::admit_data_read(ex)?;
            let own = crate::txn::CallTxn::of_call(ex);
            let r = app.predefined().by_name(
                app,
                obj,
                &crate::predefined::AreaKey::default(),
                item,
                own.as_deref(),
            )?;
            Some(crate::values::refs::ref_value(app, r)?)
        }
        _ => None,
    })
}

pub(crate) fn predefined_of(app: &crate::Application, text: &str) -> Option<(ObjId, String)> {
    let seg: Vec<&str> = text.split('.').collect();
    let (head, [item]) = (seg.get(..2)?, seg.get(2..)?) else {
        return None;
    };
    if item.eq_ignore_ascii_case("EmptyRef") {
        return None;
    }
    let MdPath::Object(obj) = app.model().find_full_name(&head.join("."))? else {
        return None;
    };
    let want = fold_name(item);
    let names = app.predefined_item_names(obj);
    let known = names.iter().any(|(_, n)| fold_name(n) == want);
    known.then(|| (obj, (*item).to_string()))
}

pub(crate) fn design_time_value(
    app: &Arc<crate::Application>,
    ex: &mut Execution,
    text: &str,
) -> CallResult<Option<Value>> {
    if text.is_empty() {
        return Ok(Some(Value::Undefined));
    }
    let seg: Vec<&str> = text.split('.').collect();
    let (Some(head), Some(rest)) = (seg.get(..2), seg.get(2..)) else {
        return Ok(None);
    };
    if app.model().find_full_name(&head.join(".")).is_none() {
        return Ok(Some(Value::Undefined));
    }
    if matches!(rest, [item] if !item.eq_ignore_ascii_case("EmptyRef"))
        && app.modules().compat() < bsl_prim::CompatMode::Version(8, 3, 3)
    {
        return Ok(None);
    }
    design_time_ref(app, ex, text)
}

pub(crate) fn parse_date(s: &str) -> Option<Value> {
    let (d, t) = s.split_once('T')?;
    let mut dp = d.split('-').map(|x| x.parse::<u32>().ok());
    let mut tp = t.split(':').map(|x| x.parse::<u32>().ok());
    let (y, mo, da) = (dp.next()??, dp.next()??, dp.next()??);
    let (h, mi, se) = (tp.next()??, tp.next()??, tp.next()??);
    BslDate::from_parts(y, mo, da, h, mi, se).map(Value::Date)
}

pub(super) fn resolve_ref(cx: &MdCtx, r: &MdRef) -> Option<MdPath> {
    let model = cx.model();
    if let Some(id) = r.id {
        if let Some(o) = model.by_uuid(id) {
            return Some(MdPath::Object(o));
        }
        if let Some(i) = model.common_modules.iter().position(|m| m.md == id) {
            return Some(MdPath::CommonModule(i));
        }
        if let Some(i) = model.session_params.iter().position(|m| m.md == id) {
            return Some(MdPath::SessionParam(i));
        }
        if let Some(i) = model.subscriptions.iter().position(|m| m.md == id) {
            return Some(MdPath::Subscription(i));
        }
        if let Some(k) = model.subsystem_by_uuid(id) {
            return Some(MdPath::Subsystem(k));
        }
        if let Some(i) = cx.cfg_index.get(&id) {
            return Some(MdPath::Other(*i));
        }
    }
    if r.name.is_empty() {
        return None;
    }
    resolve_full(cx, &r.name)
}

fn column_references(cx: &Arc<MdCtx>, value: Option<&Mv>, ru: &str) -> CallResult<Value> {
    let Some(Mv::RefList(list)) = value else {
        return Err(not_implemented(ru).into());
    };
    let model = cx.model();
    let attribute = |p: MdPath| match p {
        MdPath::Field(o, None, i) => {
            let def = model.obj(o);
            def.kind == crate::model::ObjKind::Document
                && def
                    .fields
                    .get(i)
                    .is_some_and(|f| f.std.is_none() && f.role == FieldRole::Attribute)
        }
        _ => false,
    };
    let by_id = |id: crate::model::Uuid16| {
        model.objects.iter().enumerate().find_map(|(o, def)| {
            (def.kind == crate::model::ObjKind::Document)
                .then(|| def.fields.iter().position(|f| f.md == Some(id)))
                .flatten()
                .map(|i| MdPath::Field(ObjId(o as u32), None, i))
        })
    };
    let mut items = Vec::with_capacity(list.len());
    for r in list {
        let path = (!r.name.is_empty())
            .then(|| resolve_full(cx, &r.name))
            .flatten()
            .or_else(|| r.id.and_then(by_id));
        match path {
            Some(p) if attribute(p) => items.push(MdKey::Path(p)),
            _ => return Err(not_implemented(ru).into()),
        }
    }
    Ok(coll::new_coll(cx, CollTy::Values, items))
}

pub(crate) fn resolve_full(cx: &MdCtx, full: &str) -> Option<MdPath> {
    if let Some(p) = cx.model().find_full_name(full) {
        return Some(p);
    }
    let seg: Vec<&str> = full.split('.').collect();
    let [word, name] = seg.as_slice() else {
        return None;
    };
    let w = fold_name(word);
    let kind = MdKind::all().iter().copied().find(|k| {
        fold_name(k.as_str()) == w
            || super::shared_type(*k).is_some_and(|(_, word)| fold_name(word) == w)
            || cx
                .catalog
                .find_type(&format!("MetadataObject: {}", k.as_str()))
                .and_then(|t| {
                    cx.catalog
                        .type_info(t)
                        .name_ru
                        .strip_prefix("ОбъектМетаданных: ")
                        .map(fold_name)
                })
                .is_some_and(|ru| ru == w)
    })?;
    if kind == MdKind::Subsystem {
        return None;
    }
    let n = fold_name(name);
    cx.model()
        .config
        .objects
        .iter()
        .position(|o| o.kind == kind && fold_name(&o.name) == n)
        .map(MdPath::Other)
}

pub(crate) fn find_by_type(cx: &MdCtx, t: TypeId) -> Option<MdPath> {
    let types = cx.app.types()?;
    if let Some((o, tab, _)) = types.describe_tabular(t) {
        return Some(MdPath::Tabular(o, tab));
    }
    types.describe(t).map(|(o, _)| MdPath::Object(o))
}
