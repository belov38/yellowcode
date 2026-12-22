use super::{of_object, same_name};
use crate::Application;
use crate::meta::{member_name, no_field};
use crate::model::{ObjId, ObjKind};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value,
};
use platform_catalog::{TypeIdx, messages::Lang};
use std::any::Any;
use std::sync::Arc;

const EXTENSION_MEMBERS: u32 = 1 << 30;

pub(crate) struct CollMgr {
    app: Arc<Application>,
    kind: ObjKind,
    ty: TypeId,
    tidx: TypeIdx,
}

impl CollMgr {
    pub fn new(app: &Arc<Application>, kind: ObjKind) -> Result<CollMgr, HostError> {
        let name = format!("{}Менеджер", kind.collection(Lang::Ru));
        let tidx = platform_catalog::catalog().find_type(&name);
        let ty = app.types().and_then(|t| t.collection_manager(kind));
        match (tidx, ty) {
            (Some(tidx), Some(ty)) => Ok(CollMgr {
                app: app.clone(),
                kind,
                ty,
                tidx,
            }),
            _ => Err(HostError::text(
                &format!("internal: no type {name}"),
                &format!("internal: no type {name}"),
            )),
        }
    }

    fn ids(&self) -> impl Iterator<Item = ObjId> + '_ {
        self.app.model().of_kind(self.kind).map(|o| o.id)
    }

    fn at(&self, i: usize) -> Option<ObjId> {
        self.ids().nth(i)
    }

    fn extension_member(&self, name: &str) -> Option<MemberId> {
        let kind = self.kind.md_kind();
        let i = self
            .app
            .options()
            .extension_objects
            .iter()
            .position(|(k, n)| k == kind.as_str() && same_name(n, name))?;
        u32::try_from(i)
            .ok()
            .map(|i| MemberId(EXTENSION_MEMBERS + i))
    }

    fn extension_refusal(&self, m: MemberId) -> Option<HostError> {
        let i = m.0.checked_sub(EXTENSION_MEMBERS)? as usize;
        let (kind, name) = self.app.options().extension_objects.get(i)?;
        self.app.extension_object(kind, name)
    }

    fn position(&self, name: &str) -> Option<usize> {
        self.app
            .model()
            .of_kind(self.kind)
            .position(|o| same_name(&o.name, name))
    }

    fn object(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        let id = self.at(i).ok_or_else(|| no_field(&i.to_string()))?;
        of_object(&self.app, ex, id).map_err(CallError::Exc)
    }

    fn may_have_master_node(&self) -> bool {
        let model = self.app.model();
        model.config.of_kind(self.kind.md_kind()).any(|plan| {
            !matches!(
                plan.prop("DistributedInfoBase"),
                Some(md_model::Value::Bool(false))
            )
        })
    }
}

impl HostObject for CollMgr {
    fn session_edges(&self, _: &mut dyn bsl_vm::SessionEdges) -> bool {
        true
    }
    fn session_transfer_supported(&self) -> bool {
        true
    }
    fn retained_changes_watched(&self) -> bool {
        true
    }
    fn retained_memory(
        &self,
        _: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        Ok(true)
    }
    fn session_transfer(
        &self,
        out: &mut dyn bsl_vm::SessionExport,
    ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, bsl_vm::Exception> {
        super::SessionMgr::export(
            &self.app,
            super::MgrKey::Collection(self.kind),
            bsl_stdlib::collections::retained_rc_size::<Self>(),
            out,
        )
    }
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(super::kind_manager_string(ex, self.ty)))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(refusal) = self.extension_refusal(m) {
            return Err(refusal.into());
        }
        self.object(ex, m.0 as usize)
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        let name = self
            .at(m.0 as usize)
            .map_or_else(String::new, |o| self.app.model().obj(o).name.clone());
        Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
            .with_arg(name)
            .raw()
            .into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let platform = platform_catalog::catalog();
        let (_, ru, en) = member_name(platform, self.tidx, m).unwrap_or((false, "", ""));
        match (ru, self.kind) {
            ("СоздатьНабор", ObjKind::Constant) => {
                return super::constants::ConstSet::create(ex, &self.app, args);
            }
            ("ЗарегистрироватьИзменения", ObjKind::ExchangePlan) => {
                return crate::changes::manager_call(ex, &self.app, true, args);
            }
            ("УдалитьРегистрациюИзменений", ObjKind::ExchangePlan) => {
                return crate::changes::manager_call(ex, &self.app, false, args);
            }
            ("ИзменениеЗарегистрировано", ObjKind::ExchangePlan) => {
                return crate::changes::registered_call(ex, &self.app, args);
            }
            ("СоздатьЗаписьСообщения", ObjKind::ExchangePlan) => {
                return crate::exchange_msg::create_writer(&self.app);
            }
            ("СоздатьЧтениеСообщения", ObjKind::ExchangePlan) => {
                return crate::exchange_msg::create_reader(&self.app);
            }
            ("ВыбратьИзменения", ObjKind::ExchangePlan) => {
                return crate::exchange_msg::select_changes(ex, &self.app, args);
            }
            ("ЗаписатьИзменения", ObjKind::ExchangePlan) => {
                return crate::exchange_msg::write_changes(ex, &self.app, args);
            }
            _ => {}
        }
        match (en, self.kind) {
            ("AllRefsType", _) => crate::values::typedesc::all_refs(&self.app, ex, self.kind),
            ("RoutePointsAllRefsType", ObjKind::BusinessProcess) => {
                crate::values::typedesc::all_route_points(&self.app, ex)
            }
            ("MasterNode", ObjKind::ExchangePlan) if !self.may_have_master_node() => {
                Ok(Value::Undefined)
            }
            ("MasterNode", ObjKind::ExchangePlan) => match self.app.master_node_file() {
                Ok(None) => Ok(Value::Undefined),
                Ok(Some(bytes)) if master_node_is_nil(&bytes) => Ok(Value::Undefined),
                Ok(Some(_)) => Err(HostError::not_implemented(
                    platform.type_info(self.tidx).name_ru.as_str(),
                    &format!("{ru}: главный узел записан (master.inf)"),
                )
                .into()),
                Err(why) => Err(HostError::not_implemented(
                    platform.type_info(self.tidx).name_ru.as_str(),
                    &format!("{ru}: {why}"),
                )
                .into()),
            },
            _ => {
                let type_name = platform.type_info(self.tidx).name_ru.as_str();
                Err(HostError::not_implemented(type_name, ru).into())
            }
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.position(name)
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId)
            .or_else(|| self.extension_member(name))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (self.at(m.0 as usize).is_some() || self.extension_refusal(m).is_some()).then_some(
            MemberKind::Property {
                readable: true,
                writable: false,
            },
        )
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let Value::String(s) = key else {
            return Err(super::not_indexed().into());
        };
        let name = s.to_string_lossy();
        match self.position(&name) {
            Some(i) => self.object(ex, i),
            None => match self
                .extension_member(&name)
                .and_then(|m| self.extension_refusal(m))
            {
                Some(refusal) => Err(refusal.into()),
                None => Err(no_field(&name).into()),
            },
        }
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.ids().count())
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.object(ex, i)
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<CollMgr>()
                .is_some_and(|o| o.kind == self.kind),
        )
    }

    fn boost_hash(&self) -> Option<i32> {
        platform_catalog::catalog()
            .types()
            .get(usize::from(self.tidx.0))?
            .guid
            .map(|g| bsl_prim::boost_hash::uuid(&g))
    }
}

fn master_node_is_nil(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}').trim();
    let Some(inner) = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')) else {
        return false;
    };
    let Some((code, id)) = inner.trim().split_once(':') else {
        return false;
    };
    code.trim().parse::<i64>().is_ok()
        && id.trim().len() == 32
        && id.trim().chars().all(|c| c == '0')
}
