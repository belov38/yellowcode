use super::{
    MdCtx, MdKey, MdPath, arg_value, fold, key_with_app, member_name, no_field, not_implemented,
    value_of,
};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, RetainedMemory, TypeId,
    Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

pub(super) fn content(cx: &Arc<MdCtx>, at: usize) -> CallResult<Value> {
    let refuse = || not_implemented("Состав");
    let (Some(ty), Some(item_ty)) = (
        catalog().find_type("СоставФункциональнойОпции"),
        catalog().find_type("ЭлементСоставаФункциональнойОпции"),
    ) else {
        return Err(refuse().into());
    };
    let option = cx.model().config.objects.get(at).ok_or_else(refuse)?;
    let items = match option.prop("Content") {
        None => Vec::new(),
        Some(md_model::Value::RefList(refs)) => refs
            .iter()
            .map(|r| match super::props::resolve_ref(cx, r) {
                Some(path) => Some(Some(path)),
                None if r
                    .id
                    .is_some_and(|g| r.name.eq_ignore_ascii_case(&g.to_string())) =>
                {
                    Some(None)
                }
                None => None,
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(refuse)?,
        Some(_) => return Err(refuse().into()),
    };
    Ok(Value::Object(Rc::new(FoContent {
        cx: cx.clone(),
        items,
        ty,
        item_ty,
    })))
}

fn type_name(cx: &MdCtx, ty: TypeIdx, ex: &Execution) -> bsl_prim::Str {
    let info = cx.catalog.type_info(ty);
    bsl_prim::Str::from(match ex.lang() {
        platform_catalog::messages::Lang::Ru => info.name_ru.as_str(),
        platform_catalog::messages::Lang::En => info.name_en.as_str(),
    })
}

struct FoContent {
    cx: Arc<MdCtx>,
    items: Vec<Option<MdPath>>,
    ty: TypeIdx,
    item_ty: TypeIdx,
}

impl FoContent {
    fn item(&self, i: usize) -> Option<Value> {
        let path = *self.items.get(i)?;
        Some(Value::Object(Rc::new(FoItem {
            cx: self.cx.clone(),
            path,
            ty: self.item_ty,
        })))
    }

    fn position(&self, v: &Value) -> CallResult<Option<usize>> {
        let (key, app) = key_with_app(v)
            .filter(|(key, _)| *key != MdKey::Path(MdPath::Configuration))
            .ok_or_else(|| super::props::type_mismatch(1))?;
        Ok(if Arc::ptr_eq(app, &self.cx.app) {
            self.items
                .iter()
                .position(|p| p.is_some_and(|p| MdKey::Path(p) == key))
        } else {
            None
        })
    }

    fn whole(n: &Value) -> Option<Option<usize>> {
        let Value::Number(n) = n else { return None };
        if !n.is_integer() {
            return None;
        }
        Some(n.to_i64().and_then(|i| usize::try_from(i).ok()))
    }

    fn call_method(&self, ex: &mut Execution, ru: &str, args: &[Arg]) -> CallResult<Value> {
        match fold(ru).as_str() {
            "количество" => Ok(Value::from(
                i64::try_from(self.items.len()).unwrap_or(i64::MAX),
            )),
            "получить" => {
                let v = arg_value(ex, args, 0)?;
                Self::whole(&v)
                    .flatten()
                    .and_then(|i| self.item(i))
                    .ok_or_else(|| not_implemented("Состав.Получить: индекс вне состава").into())
            }
            "найти" => {
                let v = arg_value(ex, args, 0)?;
                Ok(self
                    .position(&v)?
                    .and_then(|i| self.item(i))
                    .unwrap_or(Value::Undefined))
            }
            "содержит" => {
                let v = arg_value(ex, args, 0)?;
                Ok(Value::Bool(self.position(&v)?.is_some()))
            }
            _ => Err(not_implemented(&format!("Состав.{ru}")).into()),
        }
    }
}

pub(super) fn has(v: &dyn std::any::Any) -> bool {
    v.is::<FoContent>() || v.is::<FoItem>()
}

impl HostObject for FoContent {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.bytes(self.items.len() as u64 * std::mem::size_of::<Option<MdPath>>() as u64)?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(type_name(&self.cx, self.ty, ex)))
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
    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        match Self::whole(key) {
            Some(Some(i)) if i < self.items.len() => self
                .item(i)
                .ok_or_else(|| not_implemented("Состав[]").into()),
            Some(_) => Err(HostError::key(bsl_stdlib::bind::msg::INDEX_OFFBOUND).into()),
            None => Err(not_implemented("Состав[]: индекс не целое число").into()),
        }
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i)
            .ok_or_else(|| not_implemented("Состав: обход").into())
    }
}

struct FoItem {
    cx: Arc<MdCtx>,
    path: Option<MdPath>,
    ty: TypeIdx,
}

impl HostObject for FoItem {
    fn retained_memory(&self, _: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(type_name(&self.cx, self.ty, ex)))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some((false, ru, _)) = member_name(self.cx.catalog, self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        match fold(ru).as_str() {
            "объект" => Ok(match self.path {
                Some(path) => value_of(&self.cx, ex, MdKey::Path(path)),
                None => Value::Undefined,
            }),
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
