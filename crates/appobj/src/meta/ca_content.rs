use super::{
    MdCtx, MdKey, MdPath, arg_value, fold, key_with_app, member_name, no_field, not_implemented,
    value_of,
};
use crate::model::{ObjId, ObjKind};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, RetainedMemory, TypeId,
    Value,
};
use md_model::MdObject;
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

fn member(kind: ObjKind, separator: bool) -> bool {
    match kind {
        ObjKind::Catalog
        | ObjKind::Document
        | ObjKind::ChartOfCharacteristicTypes
        | ObjKind::ChartOfAccounts
        | ObjKind::ChartOfCalculationTypes
        | ObjKind::ExchangePlan
        | ObjKind::InformationRegister
        | ObjKind::AccumulationRegister
        | ObjKind::AccountingRegister
        | ObjKind::CalculationRegister
        | ObjKind::BusinessProcess
        | ObjKind::Task => true,
        ObjKind::Constant => separator,
        ObjKind::Sequence | ObjKind::DocumentJournal => !separator,
        ObjKind::Enum | ObjKind::DataProcessor | ObjKind::Report => false,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Data(ObjId),
    Job(usize),
}

#[derive(Clone, Copy)]
struct Item {
    obj: Target,
    usage: &'static str,
    conditional: bool,
}

fn usage_of(ca: &MdObject, full: &str) -> (&'static str, bool) {
    let Some(md_model::Value::Xml(content)) = ca.prop("Content") else {
        return ("Auto", false);
    };
    for item in content.children.iter().filter(|c| c.name == "xr:Item") {
        let part = |name: &str| item.children.iter().find(|c| c.name == name);
        if part("xr:Metadata").and_then(|c| c.text.as_deref()) != Some(full) {
            continue;
        }
        let usage = match part("xr:Use").and_then(|c| c.text.as_deref()) {
            Some("Use") => "Use",
            Some("DontUse") => "DontUse",
            _ => "Auto",
        };
        let conditional = part("xr:ConditionalSeparation").is_some_and(|c| {
            c.text.as_deref().is_some_and(|t| !t.trim().is_empty()) || !c.children.is_empty()
        });
        return (usage, conditional);
    }
    ("Auto", false)
}

pub(super) fn content(cx: &Arc<MdCtx>, at: usize) -> CallResult<Value> {
    let (Some(ty), Some(item_ty)) = (
        catalog().find_type("СоставОбщегоРеквизита"),
        catalog().find_type("ЭлементСоставаОбщегоРеквизита"),
    ) else {
        return Err(not_implemented("Состав").into());
    };
    let model = cx.model();
    let Some(ca) = model.config.objects.get(at) else {
        return Err(not_implemented("Состав").into());
    };
    let separator =
        matches!(ca.prop("DataSeparation"), Some(md_model::Value::Text(t)) if t == "Separate");
    let mut items = Vec::new();
    for (i, def) in model.objects.iter().enumerate() {
        let Ok(id) = u32::try_from(i) else { break };
        if !member(def.kind, separator) {
            continue;
        }
        let Some(md) = cx
            .cfg_index
            .get(&def.md)
            .and_then(|j| model.config.objects.get(*j))
        else {
            continue;
        };
        let (usage, conditional) = usage_of(ca, &format!("{}.{}", md.kind.as_str(), md.name));
        items.push((
            md.id,
            Item {
                obj: Target::Data(ObjId(id)),
                usage,
                conditional,
            },
        ));
    }
    if separator {
        for (j, md) in model.config.objects.iter().enumerate() {
            if md.kind != md_model::MdKind::ScheduledJob {
                continue;
            }
            let (usage, conditional) = usage_of(ca, &format!("{}.{}", md.kind.as_str(), md.name));
            items.push((
                md.id,
                Item {
                    obj: Target::Job(j),
                    usage,
                    conditional,
                },
            ));
        }
    }
    items.sort_by_key(|(guid, _)| *guid);
    Ok(Value::Object(Rc::new(Content {
        cx: cx.clone(),
        items: items.into_iter().map(|(_, item)| item).collect(),
        ty,
        item_ty,
    })))
}

struct Content {
    cx: Arc<MdCtx>,
    items: Vec<Item>,
    ty: TypeIdx,
    item_ty: TypeIdx,
}

impl Content {
    fn refuse(what: &str) -> HostError {
        not_implemented(&format!("Состав: {what}"))
    }

    fn find(&self, v: &Value) -> CallResult<Option<Item>> {
        let model = self.cx.model();
        let is_job = |j: usize| {
            model
                .config
                .objects
                .get(j)
                .is_some_and(|o| o.kind == md_model::MdKind::ScheduledJob)
        };
        let obj = match v {
            Value::String(s) => {
                let name = fold(&s.to_string_lossy());
                let named: Vec<(usize, &MdObject)> = model
                    .config
                    .objects
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| fold(&o.name) == name)
                    .collect();
                match named.as_slice() {
                    [] => return Ok(None),
                    [(j, _)] if is_job(*j) => Target::Job(*j),
                    [(_, one)] => match model.by_uuid(one.id) {
                        Some(o) => Target::Data(o),
                        None => return Err(Self::refuse("поиск по имени не объекта данных").into()),
                    },
                    _ => return Err(Self::refuse("поиск по имени нескольких объектов").into()),
                }
            }
            _ => {
                let (key, app) = key_with_app(v)
                    .filter(|(key, _)| *key != MdKey::Path(MdPath::Configuration))
                    .ok_or_else(|| super::props::type_mismatch(1))?;
                if !Arc::ptr_eq(app, &self.cx.app) {
                    return Ok(None);
                }
                match key {
                    MdKey::Path(MdPath::Object(o)) => Target::Data(o),
                    MdKey::Path(MdPath::Other(j)) if is_job(j) => Target::Job(j),
                    _ => return Err(Self::refuse("поиск не объекта данных").into()),
                }
            }
        };
        Ok(self.items.iter().find(|i| i.obj == obj).copied())
    }

    fn item_value(&self, item: Item) -> Value {
        Value::Object(Rc::new(ContentItem {
            cx: self.cx.clone(),
            item,
            ty: self.item_ty,
        }))
    }

    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match fold(ru).as_str() {
            "количество" => Ok(Value::from(
                i64::try_from(self.items.len()).unwrap_or(i64::MAX),
            )),
            "найти" => {
                let v = arg_value(ex, args, 0)?;
                Ok(self
                    .find(&v)?
                    .map_or(Value::Undefined, |i| self.item_value(i)))
            }
            "содержит" => {
                let v = arg_value(ex, args, 0)?;
                Ok(Value::Bool(self.find(&v)?.is_some()))
            }
            _ => Err(not_implemented(&format!("Состав.{ru}")).into()),
        }
    }
}

fn type_name(ty: TypeIdx, ex: &mut Execution) -> Option<bsl_prim::Str> {
    let info = catalog().type_info(ty);
    Some(bsl_prim::Str::from(match ex.lang() {
        platform_catalog::messages::Lang::Ru => info.name_ru.as_str(),
        platform_catalog::messages::Lang::En => info.name_en.as_str(),
    }))
}

pub(super) fn has(v: &dyn std::any::Any) -> bool {
    v.is::<Content>() || v.is::<ContentItem>()
}

impl HostObject for Content {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.bytes(self.items.len() as u64 * std::mem::size_of::<Item>() as u64)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(type_name(self.ty, ex))
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(no_field(&m.0.to_string()).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(no_field(&m.0.to_string()).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(self.cx.catalog, self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        let wrapped = match self.cx.script_lang() {
            platform_catalog::messages::Lang::Ru => ru,
            platform_catalog::messages::Lang::En => en,
        };
        self.call_method(ex, ru, args).map_err(|e| match e {
            bsl_vm::CallError::Host(h) => crate::session::wrap_method(wrapped, h).into(),
            e => e,
        })
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.len())
    }
    fn iter_get(&self, _: &mut Execution, at: usize) -> CallResult<Value> {
        self.items
            .get(at)
            .map(|item| self.item_value(*item))
            .ok_or_else(|| Self::refuse("обход").into())
    }
}

struct ContentItem {
    cx: Arc<MdCtx>,
    item: Item,
    ty: TypeIdx,
}

impl HostObject for ContentItem {
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(type_name(self.ty, ex))
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some((false, ru, _)) = member_name(self.cx.catalog, self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        match fold(ru).as_str() {
            "метаданные" => Ok(value_of(
                &self.cx,
                ex,
                MdKey::Path(match self.item.obj {
                    Target::Data(o) => MdPath::Object(o),
                    Target::Job(j) => MdPath::Other(j),
                }),
            )),
            "использование"
                if matches!(self.item.obj, Target::Job(_))
                    && !matches!(self.item.usage, "DontUse" | "Auto") =>
            {
                Err(not_implemented("Состав.Использование регламентного задания").into())
            }
            "использование" => catalog()
                .find_type("ИспользованиеОбщегоРеквизита")
                .and_then(|t| bsl_stdlib::enums::enum_value(t, self.item.usage))
                .ok_or_else(|| not_implemented("Состав.Использование").into()),
            "условноеразделение" => {
                if self.item.conditional {
                    Err(not_implemented("Состав.УсловноеРазделение").into())
                } else {
                    Ok(Value::Undefined)
                }
            }
            _ => Err(no_field(ru).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = member_name(self.cx.catalog, self.ty, m)
            .map_or_else(String::new, |(_, ru, _)| ru.to_string());
        Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
            .with_arg(name)
            .raw()
            .into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(no_field(&m.0.to_string()).into())
    }
}
