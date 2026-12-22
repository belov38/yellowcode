use super::{
    MdCtx, MdKey, MdPath, arg_value, fold, member_name, member_of, no_field, not_implemented,
    props, value_of,
};
use crate::model::{FieldDef, FieldRole, ObjId, ObjKind, StdAttr};
use bsl_prim::{Number, Str};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, Value,
};
use md_model::{Child, LocalString, MdKind, MdObject, Prop};
use platform_catalog::{TypeIdx, messages::Lang};
use std::any::Any;
use std::sync::Arc;

const ROOT_FULL_NAME: u32 = u32::MAX;
const ROOT_EXTENSION: u32 = u32::MAX - 1;
const ROOT_PRESENTATION: u32 = u32::MAX - 2;
const ROOT_PARENT: u32 = u32::MAX - 3;

const NOT_INDEXED: &str = "bsl:IDS_RTE_NOTINDEXED";

pub(super) fn read_only(name: &str) -> HostError {
    HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
        .with_arg(name)
        .raw()
}

macro_rules! reusable {
    () => {
        fn retained_memory(
            &self,
            _: &mut dyn bsl_vm::RetainedMemory,
        ) -> Result<bool, bsl_vm::Exception> {
            Ok(true)
        }
        fn session_edges(&self, _: &mut dyn bsl_vm::SessionEdges) -> bool {
            true
        }
        fn session_transfer_supported(&self) -> bool {
            true
        }
        fn session_transfer(
            &self,
            out: &mut dyn bsl_vm::SessionExport,
        ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, bsl_vm::Exception> {
            super::transfer::export(&self.cx, self.md_key(), out)
        }
    };
}

pub(crate) struct Info<'a> {
    pub name: &'a str,
    pub synonym: Option<&'a LocalString>,
    pub comment: &'a str,
    pub props: &'a [Prop],
}

fn md_of(cx: &MdCtx, md: crate::model::Uuid16) -> Option<&MdObject> {
    cx.cfg_index
        .get(&md)
        .and_then(|i| cx.model().config.objects.get(*i))
}

fn child_of(
    md: &MdObject,
    tab: Option<crate::model::Uuid16>,
    id: crate::model::Uuid16,
) -> Option<&Child> {
    match tab {
        None => md.children.iter().find(|c| c.id == id),
        Some(t) => md
            .children
            .iter()
            .find(|c| c.id == t)
            .and_then(|c| c.children.iter().find(|c| c.id == id)),
    }
}

pub(crate) fn field(cx: &MdCtx, obj: ObjId, tab: Option<usize>, i: usize) -> Option<&FieldDef> {
    let def = cx.model().obj(obj);
    match tab {
        None => def.fields.get(i),
        Some(t) => def.tabular.get(t)?.fields.get(i),
    }
}

pub(crate) fn info<'a>(cx: &'a MdCtx, p: MdPath) -> Option<Info<'a>> {
    let model = cx.model();
    let none: &[Prop] = &[];
    match p {
        MdPath::Object(id) => {
            let def = model.obj(id);
            Some(Info {
                name: &def.name,
                synonym: Some(&def.synonym),
                comment: &def.comment,
                props: md_of(cx, def.md).map_or(none, |m| m.props.as_slice()),
            })
        }
        MdPath::Field(o, tab, i) => {
            let def = model.obj(o);
            let fd = field(cx, o, tab, i)?;
            let md = md_of(cx, def.md);
            let tab_id = tab.and_then(|t| def.tabular.get(t)).map(|t| t.md);
            let child = fd
                .md
                .and_then(|id| md.and_then(|m| child_of(m, tab_id, id)));
            Some(Info {
                name: &fd.name,
                synonym: Some(&fd.synonym),
                comment: child.map_or("", |c| c.comment.as_str()),
                props: child.map_or(none, |c| c.props.as_slice()),
            })
        }
        MdPath::Tabular(o, t) => {
            let def = model.obj(o);
            let td = def.tabular.get(t)?;
            let child = md_of(cx, def.md).and_then(|m| child_of(m, None, td.md));
            Some(Info {
                name: &td.name,
                synonym: Some(&td.synonym),
                comment: child.map_or("", |c| c.comment.as_str()),
                props: child.map_or(none, |c| c.props.as_slice()),
            })
        }
        MdPath::EnumValue(o, i) => {
            let def = model.obj(o);
            let ev = def.enum_values.get(i)?;
            let child = md_of(cx, def.md).and_then(|m| child_of(m, None, ev.md));
            Some(Info {
                name: &ev.name,
                synonym: Some(&ev.synonym),
                comment: child.map_or("", |c| c.comment.as_str()),
                props: child.map_or(none, |c| c.props.as_slice()),
            })
        }
        MdPath::Form(o, i) => {
            let sub = md_of(cx, model.obj(o).md)?.forms.get(i)?;
            let syn = sub.props.iter().find_map(|p| match &p.value {
                md_model::Value::LStr(s) if p.name == "Synonym" => Some(s),
                _ => None,
            });
            let comment = sub.props.iter().find_map(|p| match &p.value {
                md_model::Value::Text(t) if p.name == "Comment" => Some(t.as_str()),
                _ => None,
            });
            Some(Info {
                name: &sub.name,
                synonym: syn,
                comment: comment.unwrap_or(""),
                props: &sub.props,
            })
        }
        MdPath::Command(o, i) => {
            let command = super::children::command(cx, o, i)?;
            Some(Info {
                name: &command.name,
                synonym: Some(&command.synonym),
                comment: &command.comment,
                props: &command.props,
            })
        }
        MdPath::Column(o, i) => {
            let column = super::children::column(cx, o, i)?;
            Some(Info {
                name: &column.name,
                synonym: Some(&column.synonym),
                comment: &column.comment,
                props: &column.props,
            })
        }
        MdPath::Flag(o, i) => {
            let flag = super::children::flag(cx, o, i)?;
            Some(Info {
                name: &flag.name,
                synonym: Some(&flag.synonym),
                comment: &flag.comment,
                props: &flag.props,
            })
        }
        MdPath::HttpUrlTemplate(..) | MdPath::HttpMethod(..) => {
            let child = super::http::child(cx, p)?;
            Some(Info {
                name: &child.name,
                synonym: Some(&child.synonym),
                comment: &child.comment,
                props: &child.props,
            })
        }
        MdPath::WebOperation(..) | MdPath::WebParameter(..) => {
            let child = super::web::child(cx, p)?;
            Some(Info {
                name: &child.name,
                synonym: Some(&child.synonym),
                comment: &child.comment,
                props: &child.props,
            })
        }
        MdPath::Template(o, i) => {
            let template = super::children::template(cx, o, i)?;
            Some(Info {
                name: &template.name,
                synonym: template.props.iter().find_map(|p| match &p.value {
                    md_model::Value::LStr(s) if p.name == "Synonym" => Some(s),
                    _ => None,
                }),
                comment: template
                    .props
                    .iter()
                    .find_map(|p| match &p.value {
                        md_model::Value::Text(s) if p.name == "Comment" => Some(s.as_str()),
                        _ => None,
                    })
                    .unwrap_or(""),
                props: &template.props,
            })
        }
        MdPath::CommonModule(i) => {
            let def = model.common_modules.get(i)?;
            let md = md_of(cx, def.md);
            Some(Info {
                name: &def.name,
                synonym: md.map(|m| &m.synonym),
                comment: md.map_or("", |m| m.comment.as_str()),
                props: md.map_or(none, |m| m.props.as_slice()),
            })
        }
        MdPath::SessionParam(i) => {
            let def = model.session_params.get(i)?;
            let md = md_of(cx, def.md);
            Some(Info {
                name: &def.name,
                synonym: Some(&def.synonym),
                comment: md.map_or("", |m| m.comment.as_str()),
                props: md.map_or(none, |m| m.props.as_slice()),
            })
        }
        MdPath::Subscription(i) => {
            let def = model.subscriptions.get(i)?;
            let md = md_of(cx, def.md);
            Some(Info {
                name: &def.name,
                synonym: md.map(|m| &m.synonym),
                comment: md.map_or("", |m| m.comment.as_str()),
                props: md.map_or(none, |m| m.props.as_slice()),
            })
        }
        MdPath::Other(i) => {
            let md = model.config.objects.get(i)?;
            Some(Info {
                name: &md.name,
                synonym: Some(&md.synonym),
                comment: &md.comment,
                props: &md.props,
            })
        }
        MdPath::Subsystem(k) => {
            let md = model.subsystem(k)?;
            Some(Info {
                name: &md.name,
                synonym: Some(&md.synonym),
                comment: &md.comment,
                props: &md.props,
            })
        }
        MdPath::Configuration | MdPath::ConfigurationObject => None,
    }
}

pub(crate) fn synonym_text(s: &LocalString, code: &str) -> String {
    s.0.iter()
        .find(|(l, t)| l == code && !t.is_empty())
        .map_or_else(String::new, |(_, t)| t.clone())
}

pub(crate) fn name_of(cx: &MdCtx, p: MdPath) -> String {
    match p {
        MdPath::Configuration | MdPath::ConfigurationObject => root_text(cx, "Name"),
        _ => info(cx, p).map_or_else(String::new, |i| i.name.to_string()),
    }
}

fn presentation_of(cx: &MdCtx, p: MdPath) -> Result<String, HostError> {
    if matches!(p, MdPath::WebOperation(..) | MdPath::WebParameter(..)) {
        let syn = super::web::synonym(cx, p)?;
        return Ok(if syn.is_empty() { name_of(cx, p) } else { syn });
    }
    let inf = info(cx, p);
    if matches!(
        p,
        MdPath::Template(..) | MdPath::HttpUrlTemplate(..) | MdPath::HttpMethod(..)
    ) && inf.as_ref().is_none_or(|i| {
        !i.props
            .iter()
            .any(|p| p.name == "Synonym" && matches!(&p.value, md_model::Value::LStr(_)))
    }) {
        return Err(not_implemented("Синоним"));
    }
    let syn = inf
        .and_then(|i| i.synonym.map(|s| synonym_text(s, &cx.model().lang_code)))
        .unwrap_or_default();
    Ok(if syn.is_empty() { name_of(cx, p) } else { syn })
}

fn configuration_by_name(cx: &MdCtx, full: &str) -> Option<bool> {
    let (word, rest) = match full.split_once('.') {
        Some((w, r)) => (w, Some(r)),
        None => (full, None),
    };
    if !matches!(fold(word).as_str(), "конфигурация" | "configuration") {
        return None;
    }
    Some(rest.is_none_or(|r| fold(r) == fold(&root_text(cx, "Name"))))
}

pub(crate) fn root_text(cx: &MdCtx, name: &str) -> String {
    match cx
        .model()
        .config
        .props
        .iter()
        .find(|p| p.name == name)
        .map(|p| &p.value)
    {
        Some(md_model::Value::Text(t)) => t.clone(),
        _ => String::new(),
    }
}

fn words(cx: &MdCtx, p: MdPath) -> Vec<String> {
    let lang = cx.script_lang();
    let pick = |ru: &str, en: &str| -> String {
        match lang {
            Lang::Ru => ru.to_string(),
            Lang::En => en.to_string(),
        }
    };
    let model = cx.model();
    let role_word = |r: FieldRole| match r {
        FieldRole::Dimension => pick("Измерение", "Dimension"),
        FieldRole::Resource => pick("Ресурс", "Resource"),
        FieldRole::AddressingAttribute => pick("РеквизитАдресации", "AddressingAttribute"),
        _ => pick("Реквизит", "Attribute"),
    };
    match p {
        MdPath::Configuration | MdPath::ConfigurationObject => {
            vec![pick("Конфигурация", "Configuration"), name_of(cx, p)]
        }
        MdPath::Object(id) => {
            let def = model.obj(id);
            vec![def.kind.name(lang).to_string(), def.name.clone()]
        }
        MdPath::Field(o, tab, i) => {
            let mut w = match tab {
                None => words(cx, MdPath::Object(o)),
                Some(t) => words(cx, MdPath::Tabular(o, t)),
            };
            let (role, name) = field(cx, o, tab, i)
                .map_or((FieldRole::Attribute, String::new()), |f| {
                    (f.role, f.name.clone())
                });
            w.push(role_word(role));
            w.push(name);
            w
        }
        MdPath::Tabular(o, _) => {
            let mut w = words(cx, MdPath::Object(o));
            w.push(pick("ТабличнаяЧасть", "TabularSection"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::EnumValue(o, _) => {
            let mut w = words(cx, MdPath::Object(o));
            w.push(pick("ЗначениеПеречисления", "EnumValue"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::Form(o, _) => {
            let mut w = words(cx, MdPath::Object(o));
            w.push(pick("Форма", "Form"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::Command(o, _)
        | MdPath::Template(o, _)
        | MdPath::Column(o, _)
        | MdPath::Flag(o, _) => {
            let mut w = words(cx, MdPath::Object(o));
            w.push(match p {
                MdPath::Command(..) => pick("Команда", "Command"),
                MdPath::Column(..) => pick("Графа", "Column"),
                MdPath::Flag(o, i)
                    if flag_tag(cx, o, i)
                        == Some(md_model::ChildTag::ExtDimensionAccountingFlag) =>
                {
                    pick("ПризнакУчетаСубконто", "ExtDimensionAccountingFlag")
                }
                MdPath::Flag(..) => pick("ПризнакУчета", "AccountingFlag"),
                _ => pick("Макет", "Template"),
            });
            w.push(name_of(cx, p));
            w
        }
        MdPath::HttpUrlTemplate(s, _) => {
            let mut w = words(cx, MdPath::Other(s));
            w.push(pick("ШаблонURL", "URLTemplate"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::HttpMethod(s, u, _) => {
            let mut w = words(cx, MdPath::HttpUrlTemplate(s, u));
            w.push(pick("Метод", "Method"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::WebOperation(s, _) => {
            let mut w = words(cx, MdPath::Other(s));
            w.push(pick("Операция", "Operation"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::WebParameter(s, o, _) => {
            let mut w = words(cx, MdPath::WebOperation(s, o));
            w.push(pick("Параметр", "Parameter"));
            w.push(name_of(cx, p));
            w
        }
        MdPath::CommonModule(_) => vec![pick("ОбщийМодуль", "CommonModule"), name_of(cx, p)],
        MdPath::SessionParam(_) => vec![pick("ПараметрСеанса", "SessionParameter"), name_of(cx, p)],
        MdPath::Subscription(_) => {
            vec![
                pick("ПодпискаНаСобытие", "EventSubscription"),
                name_of(cx, p),
            ]
        }
        MdPath::Subsystem(k) => {
            let mut chain = Vec::new();
            let mut at = Some(k);
            while let Some(i) = at {
                chain.push(i);
                at = model.subsystems.get(i).and_then(|d| d.parent);
            }
            let mut w = Vec::with_capacity(chain.len() * 2);
            for &i in chain.iter().rev() {
                w.push(pick("Подсистема", "Subsystem"));
                w.push(name_of(cx, MdPath::Subsystem(i)));
            }
            w
        }
        MdPath::Other(i) => {
            let kind = model.config.objects.get(i).map(|o| o.kind);
            let ru = kind
                .and_then(|k| {
                    cx.catalog
                        .find_type(&format!("MetadataObject: {}", k.as_str()))
                })
                .and_then(|t| {
                    cx.catalog
                        .type_info(t)
                        .name_ru
                        .strip_prefix("ОбъектМетаданных: ")
                        .map(str::to_string)
                })
                .or_else(|| {
                    kind.and_then(super::shared_type)
                        .map(|(_, word)| word.to_string())
                });
            let en = kind.map_or("", MdKind::as_str);
            vec![pick(ru.as_deref().unwrap_or(en), en), name_of(cx, p)]
        }
    }
}

pub(crate) fn full_name(cx: &MdCtx, p: MdPath) -> String {
    words(cx, p).join(".")
}

fn parent_of(cx: &MdCtx, p: MdPath) -> MdPath {
    match p {
        MdPath::Subsystem(k) => cx
            .model()
            .subsystems
            .get(k)
            .and_then(|d| d.parent)
            .map_or(MdPath::Configuration, MdPath::Subsystem),
        MdPath::Field(o, None, _)
        | MdPath::Tabular(o, _)
        | MdPath::EnumValue(o, _)
        | MdPath::Form(o, _)
        | MdPath::Command(o, _)
        | MdPath::Column(o, _)
        | MdPath::Flag(o, _)
        | MdPath::Template(o, _) => MdPath::Object(o),
        MdPath::Field(o, Some(t), _) => MdPath::Tabular(o, t),
        MdPath::WebOperation(s, _) => MdPath::Other(s),
        MdPath::WebParameter(s, o, _) => MdPath::WebOperation(s, o),
        MdPath::HttpUrlTemplate(s, _) => MdPath::Other(s),
        MdPath::HttpMethod(s, u, _) => MdPath::HttpUrlTemplate(s, u),
        _ => MdPath::Configuration,
    }
}

pub(crate) fn type_idx(cx: &MdCtx, p: MdPath) -> Option<TypeIdx> {
    let en = match p {
        MdPath::Object(id) => cx.model().obj(id).kind.md_kind().as_str(),
        MdPath::Field(o, tab, i) => match field(cx, o, tab, i)?.role {
            FieldRole::Dimension => "Dimension",
            FieldRole::Resource => "Resource",
            FieldRole::AddressingAttribute => "AddressingAttribute",
            _ => "Attribute",
        },
        MdPath::Tabular(..) => "TabularSection",
        MdPath::EnumValue(..) => "EnumValue",
        MdPath::Form(..) => "Form",
        MdPath::Command(..) => "Command",
        MdPath::Column(..) => "Graph",
        MdPath::Flag(o, i) => match flag_tag(cx, o, i)? {
            md_model::ChildTag::ExtDimensionAccountingFlag => "ExtDimensionAccountingFlag",
            _ => "AccountingFlag",
        },
        MdPath::Template(..) => "Template",
        MdPath::HttpUrlTemplate(..) => "HTTPServiceURLTemplate",
        MdPath::HttpMethod(..) => "HttpServiceMethod",
        MdPath::WebOperation(..) => "WebServiceOperation",
        MdPath::WebParameter(..) => "WebServiceParameter",
        MdPath::CommonModule(_) => "CommonModule",
        MdPath::SessionParam(_) => "SessionParameter",
        MdPath::Subscription(_) => "EventSubscription",
        MdPath::Subsystem(_) => "Subsystem",
        MdPath::Other(i) => {
            let kind = cx.model().config.objects.get(i)?.kind;
            super::shared_type(kind).map_or(kind.as_str(), |(catalog_kind, _)| catalog_kind)
        }
        MdPath::Configuration => return None,
        MdPath::ConfigurationObject => return Some(cx.root.idx),
    };
    cx.catalog.find_type(&format!("MetadataObject: {en}"))
}

fn md_id(cx: &MdCtx, path: MdPath) -> Option<crate::model::Uuid16> {
    let model = cx.model();
    match path {
        MdPath::Object(o) => Some(model.obj(o).md),
        MdPath::CommonModule(i) => model.common_modules.get(i).map(|m| m.md),
        MdPath::SessionParam(i) => model.session_params.get(i).map(|p| p.md),
        MdPath::Subscription(i) => model.subscriptions.get(i).map(|s| s.md),
        MdPath::Subsystem(k) => model.subsystem(k).map(|o| o.id),
        MdPath::Other(i) => model.config.objects.get(i).map(|o| o.id),
        MdPath::Field(o, tab, i) => field(cx, o, tab, i).and_then(|f| f.md),
        MdPath::Tabular(o, t) => model.obj(o).tabular.get(t).map(|t| t.md),
        MdPath::Form(o, i) => md_of(cx, model.obj(o).md)?.forms.get(i).map(|f| f.id),
        MdPath::Template(o, i) => super::children::template(cx, o, i).map(|t| t.id),
        _ => None,
    }
}

fn is_top(path: MdPath) -> bool {
    matches!(
        path,
        MdPath::Object(_)
            | MdPath::CommonModule(_)
            | MdPath::SessionParam(_)
            | MdPath::Subscription(_)
            | MdPath::Subsystem(_)
            | MdPath::Other(_)
    )
}

fn extension_refusal(member: &str, why: &str) -> bsl_vm::CallError {
    not_implemented(&format!("{member}: {why}")).into()
}

fn object_extension(cx: &MdCtx, path: MdPath, ru: &str) -> CallResult<Value> {
    let facts =
        crate::extensions::metadata_facts(&cx.app).map_err(|why| extension_refusal(ru, &why))?;
    let (Some(facts), Some(id)) = (facts, md_id(cx, path)) else {
        return Ok(Value::Undefined);
    };
    match facts.iter().find(|(_, s)| s.own.contains(&id)) {
        Some((e, _)) => crate::extensions::extension_value(e),
        None => Ok(Value::Undefined),
    }
}

fn lost_borrowed(
    cx: &MdCtx,
    facts: &[(&crate::ExtensionFacts, &crate::ExtensionStructure)],
) -> Option<String> {
    facts
        .iter()
        .flat_map(|(_, s)| &s.changed)
        .find_map(|(k, n)| {
            let found = cx
                .model()
                .config
                .objects
                .iter()
                .any(|o| o.kind.as_str() == k.as_str() && fold(&o.name) == fold(n));
            (!found).then(|| format!("заимствованный объект {k}.{n} не найден в конфигурации"))
        })
}

fn root_changed(cx: &MdCtx, ru: &str) -> CallResult<Value> {
    let Some(facts) =
        crate::extensions::metadata_facts(&cx.app).map_err(|why| extension_refusal(ru, &why))?
    else {
        return Ok(Value::Bool(false));
    };
    if let Some(why) = lost_borrowed(cx, &facts) {
        return Err(extension_refusal(ru, &why));
    }
    if facts.iter().any(|(_, s)| !s.changed.is_empty()) {
        Ok(Value::Bool(true))
    } else {
        Err(extension_refusal(
            ru,
            "расширения без изменений объектов конфигурации",
        ))
    }
}

fn object_changed(cx: &MdCtx, path: MdPath, ru: &str) -> CallResult<Value> {
    let Some(facts) =
        crate::extensions::metadata_facts(&cx.app).map_err(|why| extension_refusal(ru, &why))?
    else {
        return Ok(Value::Bool(false));
    };
    let Some(id) = md_id(cx, path) else {
        return Err(extension_refusal(ru, "объект без идентификатора"));
    };
    let own = facts.iter().any(|(_, s)| s.own.contains(&id));
    match (is_top(path), own, path) {
        (true, false, _) => {
            if let Some(why) = lost_borrowed(cx, &facts) {
                return Err(extension_refusal(ru, &why));
            }
            let object = md_of(cx, id).ok_or_else(|| extension_refusal(ru, "объект не найден"))?;
            let (kind, name) = (object.kind.as_str(), fold(&object.name));
            Ok(Value::Bool(facts.iter().any(|(_, s)| {
                s.changed.iter().any(|(k, n)| k == kind && fold(n) == name)
            })))
        }
        (false, true, MdPath::Field(..)) => Ok(Value::Bool(true)),
        (true, true, _) => Err(extension_refusal(ru, "собственный объект расширения")),
        _ => Err(extension_refusal(
            ru,
            "подчиненный объект в базе с расширениями",
        )),
    }
}

pub(crate) struct MdRoot {
    pub cx: Arc<MdCtx>,
}

impl MdRoot {
    fn md_key(&self) -> MdKey {
        MdKey::Path(MdPath::Configuration)
    }
}

impl HostObject for MdRoot {
    reusable!();
    fn type_id(&self) -> TypeId {
        self.cx.root.id
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(self.cx.catalog, self.cx.root.idx, m) {
            Some((false, ru, en)) => props::root_get(&self.cx, ex, ru, en),
            Some((_, ru, _)) => Err(not_implemented(ru).into()),
            None => Err(no_field(&m.0.to_string()).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_name(self.cx.catalog, self.cx.root.idx, m).map_or("", |n| n.1);
        Err(read_only(name).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m.0 == ROOT_FULL_NAME {
            return Ok(Value::from(
                full_name(&self.cx, MdPath::Configuration).as_str(),
            ));
        }
        if m.0 == ROOT_EXTENSION || m.0 == ROOT_PARENT {
            return Ok(Value::Undefined);
        }
        if m.0 == ROOT_PRESENTATION {
            let synonym = props::root_get(&self.cx, ex, "Синоним", "Synonym")?;
            return Ok(match &synonym {
                Value::String(s) if !s.is_empty() => synonym,
                _ => Value::from(root_text(&self.cx, "Name").as_str()),
            });
        }
        match member_name(self.cx.catalog, self.cx.root.idx, m) {
            Some((true, ru, _)) => match fold(ru).as_str() {
                "найтипополномуимени" => {
                    let v = arg_value(ex, args, 0)?;
                    if matches!(v, Value::Undefined) {
                        return Ok(Value::Undefined);
                    }
                    let Value::String(s) = &v else {
                        return Err(props::type_mismatch(1).into());
                    };
                    let name = s.to_string_lossy();
                    if let Some(found) = configuration_by_name(&self.cx, &name) {
                        return Ok(if found {
                            value_of(&self.cx, ex, MdKey::Path(MdPath::ConfigurationObject))
                        } else {
                            Value::Undefined
                        });
                    }
                    Ok(match props::resolve_full(&self.cx, &name) {
                        Some(p) => {
                            super::children::admit(&self.cx, p)?;
                            value_of(&self.cx, ex, MdKey::Path(p))
                        }
                        None => Value::Undefined,
                    })
                }
                "найтипотипу" => {
                    let v = arg_value(ex, args, 0)?;
                    let Value::Type(t) = v else {
                        return Err(props::type_mismatch(1).into());
                    };
                    Ok(match props::find_by_type(&self.cx, t) {
                        Some(p) => value_of(&self.cx, ex, MdKey::Path(p)),
                        None => Value::Undefined,
                    })
                }
                "естьизменениярасширениямиконфигурации" => {
                    root_changed(&self.cx, ru)
                }
                _ => Err(not_implemented(ru).into()),
            },
            _ => Err(no_field(&format!("{}", m.0)).into()),
        }
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        match fold(name).as_str() {
            "полноеимя" | "fullname" => Some(MemberId(ROOT_FULL_NAME)),
            "расширениеконфигурации" | "configurationextension" => {
                Some(MemberId(ROOT_EXTENSION))
            }
            "представление" | "presentation" => Some(MemberId(ROOT_PRESENTATION)),
            "родитель" | "parent" => Some(MemberId(ROOT_PARENT)),
            _ => None,
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        matches!(
            m.0,
            ROOT_FULL_NAME | ROOT_EXTENSION | ROOT_PRESENTATION | ROOT_PARENT
        )
        .then_some(MemberKind::Method {
            is_function: true,
            min_args: 0,
            max_args: Some(0),
        })
    }
    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        props::root_index(&self.cx, key)
    }
    fn index_set(&self, _: &mut Execution, _: &Value, _: Value) -> CallResult<()> {
        Err(not_implemented("[запись по индексу]").into())
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let info = self.cx.catalog.type_info(self.cx.root.idx);
        Ok(Some(Str::from(match ex.lang() {
            Lang::Ru => info.name_ru.as_str(),
            Lang::En => info.name_en.as_str(),
        })))
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(MdKey::Path(MdPath::Configuration).hash32())
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<MdRoot>()
                .is_some_and(|o| Arc::ptr_eq(&o.cx.app, &self.cx.app)),
        )
    }
}

pub(crate) struct MdObj {
    pub cx: Arc<MdCtx>,
    pub path: MdPath,
}

impl MdObj {
    fn tidx(&self) -> Option<TypeIdx> {
        type_idx(&self.cx, self.path)
    }

    fn member_source(&self, m: MemberId) -> Option<(TypeIdx, MemberId)> {
        if matches!(self.path, MdPath::HttpMethod(..)) && m.0 >= super::http::COMMON_BASE {
            return super::http::common_source(&self.cx, m);
        }
        self.tidx().map(|t| (t, m))
    }
}

impl MdObj {
    fn md_key(&self) -> MdKey {
        MdKey::Path(self.path)
    }
}

impl HostObject for MdObj {
    reusable!();
    fn type_id(&self) -> TypeId {
        self.cx.t_obj
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        super::children::admit(&self.cx, self.path)?;
        let (t, m) = self.member_source(m).ok_or_else(|| no_field(""))?;
        match member_name(self.cx.catalog, t, m) {
            Some((false, ru, _)) if self.path == MdPath::ConfigurationObject => {
                match fold(ru).as_str() {
                    "имя" => Ok(Value::from(root_text(&self.cx, "Name").as_str())),
                    "синоним" => props::root_get(&self.cx, ex, "Синоним", "Synonym"),
                    _ => Err(
                        not_implemented(&format!("Конфигурация как объект метаданных.{ru}")).into(),
                    ),
                }
            }
            Some((false, ru, en)) => props::obj_get(&self.cx, ex, self.path, ru, en),
            _ => Err(no_field(&m.0.to_string()).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = self
            .member_source(m)
            .and_then(|(t, m)| member_name(self.cx.catalog, t, m))
            .map_or("", |n| n.1);
        Err(read_only(name).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        super::children::admit(&self.cx, self.path)?;
        if self.path == MdPath::ConfigurationObject && m.0 == ROOT_FULL_NAME {
            return Ok(Value::from(full_name(&self.cx, self.path).as_str()));
        }
        let (t, m) = self.member_source(m).ok_or_else(|| no_field(""))?;
        let Some((true, ru, _)) = member_name(self.cx.catalog, t, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        if self.path == MdPath::ConfigurationObject && fold(ru) != "полноеимя" {
            return Err(
                not_implemented(&format!("Конфигурация как объект метаданных.{ru}")).into(),
            );
        }
        match fold(ru).as_str() {
            "полноеимя" => Ok(Value::from(full_name(&self.cx, self.path).as_str())),
            "представление" => {
                Ok(Value::from(presentation_of(&self.cx, self.path)?.as_str()))
            }
            "родитель" => Ok(value_of(
                &self.cx,
                ex,
                MdKey::Path(parent_of(&self.cx, self.path)),
            )),
            "получитьименапредопределенных" => {
                props::predefined_names(&self.cx, ex, self.path)
            }
            "расширениеконфигурации" => {
                object_extension(&self.cx, self.path, ru)
            }
            "естьизменениярасширениямиконфигурации" => {
                object_changed(&self.cx, self.path, ru)
            }
            _ => Err(not_implemented(ru).into()),
        }
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        if self.path == MdPath::ConfigurationObject
            && matches!(fold(name).as_str(), "полноеимя" | "fullname")
        {
            return Some(MemberId(ROOT_FULL_NAME));
        }
        let t = self.tidx()?;
        member_of(self.cx.catalog, t, name)
            .or_else(|| {
                if matches!(self.path, MdPath::HttpMethod(..)) {
                    super::http::common_member(&self.cx, name)
                } else {
                    None
                }
            })
            .map(|(id, _)| id)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if self.path == MdPath::ConfigurationObject && m.0 == ROOT_FULL_NAME {
            return Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            });
        }
        let (t, m) = self.member_source(m)?;
        let (_, ru, _) = member_name(self.cx.catalog, t, m)?;
        member_of(self.cx.catalog, t, ru).map(|k| k.1)
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        super::children::admit(&self.cx, self.path)?;
        if self.path == MdPath::ConfigurationObject {
            return Ok(Some(Str::from("")));
        }
        Ok(Some(Str::from(
            presentation_of(&self.cx, self.path)?.as_str(),
        )))
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let Value::String(name) = key else {
            return match key {
                Value::Number(_) | Value::Bool(_) | Value::Undefined => {
                    Err(HostError::key(NOT_INDEXED).raw().into())
                }
                _ => Err(not_implemented("[ключ не строка]").into()),
            };
        };
        let name = name.to_string_lossy();
        match self.find_member(&name) {
            Some(m) if matches!(self.member_kind(m), Some(MemberKind::Property { .. })) => {
                self.get(ex, m)
            }
            _ => Err(no_field(&name).into()),
        }
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(MdKey::Path(self.path).hash32())
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<MdObj>()
                .is_some_and(|o| Arc::ptr_eq(&o.cx.app, &self.cx.app) && o.path == self.path),
        )
    }
}

pub(crate) struct MdStd {
    pub cx: Arc<MdCtx>,
    pub obj: ObjId,
    pub tab: Option<usize>,
    pub idx: usize,
}

impl MdStd {
    fn def(&self) -> Option<&FieldDef> {
        field(&self.cx, self.obj, self.tab, self.idx)
    }

    fn presentation_text(&self, ex: &Execution, fd: &FieldDef) -> CallResult<String> {
        let syn = props::std_synonym(&self.cx, self.obj, fd);
        if !syn.is_empty() {
            return Ok(syn);
        }
        let kind = self.cx.model().obj(self.obj).kind;
        match fd.std.and_then(|std| default_std_presentation(kind, std)) {
            Some(_) if ex.lang() != platform_catalog::messages::Lang::Ru => {
                Err(not_implemented("Представление: язык интерфейса не русский").into())
            }
            Some(text) => Ok(text.to_string()),
            None => Ok(fd.name.clone()),
        }
    }
}

fn default_std_presentation(kind: ObjKind, std: StdAttr) -> Option<&'static str> {
    use ObjKind as K;
    use StdAttr as S;
    Some(match (kind, std) {
        (K::Catalog | K::ChartOfCharacteristicTypes, S::PredefinedDataName) => {
            "Имя предопределенных данных"
        }
        (K::Catalog | K::ChartOfCharacteristicTypes, S::Predefined) => "Предопределенный",
        (K::Catalog | K::ChartOfCharacteristicTypes, S::IsFolder) => "Это группа",
        (
            K::Catalog
            | K::Document
            | K::ExchangePlan
            | K::ChartOfCharacteristicTypes
            | K::BusinessProcess
            | K::Task,
            S::Ref,
        ) => "Ссылка",
        (
            K::Catalog
            | K::Document
            | K::ExchangePlan
            | K::ChartOfCharacteristicTypes
            | K::BusinessProcess
            | K::Task,
            S::DeletionMark,
        ) => "Пометка удаления",
        (K::Catalog | K::ExchangePlan | K::ChartOfCharacteristicTypes, S::Description) => {
            "Наименование"
        }
        (K::Catalog | K::ExchangePlan | K::ChartOfCharacteristicTypes, S::Code) => "Код",
        (K::Document, S::Posted) => "Проведен",
        (K::Document | K::BusinessProcess, S::Date) => "Дата",
        (K::Document | K::BusinessProcess | K::Task, S::Number) => "Номер",
        (K::ExchangePlan, S::ExchangeDate) => "Дата актуальности",
        (K::ExchangePlan, S::ThisNode) => "Этот узел",
        (K::ExchangePlan, S::ReceivedNo) => "Номер принятого сообщения",
        (K::ExchangePlan, S::SentNo) => "Номер отправленного сообщения",
        (K::ChartOfCharacteristicTypes, S::ValueType) => "Тип значения",
        (K::BusinessProcess, S::Started) => "Стартован",
        (K::BusinessProcess, S::HeadTask) => "Ведущая задача",
        (K::Task, S::RoutePoint) => "Точка маршрута",
        (K::Task, S::BusinessProcess) => "Бизнес-процесс",
        (K::InformationRegister, S::Period) => "Период",
        (K::InformationRegister, S::Active) => "Активность",
        (K::InformationRegister, S::LineNumber) => "N",
        (K::InformationRegister, S::Recorder) => "Регистратор",
        _ => return None,
    })
}

impl MdStd {
    fn md_key(&self) -> MdKey {
        MdKey::Std(self.obj, self.tab, self.idx)
    }
}

impl HostObject for MdStd {
    reusable!();
    fn type_id(&self) -> TypeId {
        self.cx.std.id
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let fd = self.def().ok_or_else(|| no_field(""))?;
        match member_name(self.cx.catalog, self.cx.std.idx, m) {
            Some((false, ru, en)) => props::std_get(&self.cx, ex, (self.obj, self.tab), fd, ru, en),
            _ => Err(no_field(&m.0.to_string()).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_name(self.cx.catalog, self.cx.std.idx, m).map_or("", |n| n.1);
        Err(read_only(name).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let fd = self.def().ok_or_else(|| no_field(""))?;
        match member_name(self.cx.catalog, self.cx.std.idx, m) {
            Some((true, ru, _)) if fold(ru) == "представление" => {
                Ok(Value::from(self.presentation_text(ex, fd)?.as_str()))
            }
            Some((true, ru, _)) => Err(not_implemented(ru).into()),
            _ => Err(no_field(&m.0.to_string()).into()),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let Some(fd) = self.def() else {
            return Ok(None);
        };
        Ok(Some(Str::from(self.presentation_text(ex, fd)?.as_str())))
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(MdKey::Std(self.obj, self.tab, self.idx).hash32())
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<MdStd>().is_some_and(|o| {
            Arc::ptr_eq(&o.cx.app, &self.cx.app)
                && (o.obj, o.tab, o.idx) == (self.obj, self.tab, self.idx)
        }))
    }
}

pub(crate) fn number(n: usize) -> Value {
    Value::Number(Number::from_i64(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn flag_tag(cx: &MdCtx, o: crate::model::ObjId, i: usize) -> Option<md_model::ChildTag> {
    super::children::flag(cx, o, i).map(|c| c.tag)
}
