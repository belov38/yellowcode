mod coll;
pub(crate) mod constants;
mod enums;
pub(crate) mod object;
mod points;

use crate::Application;
use crate::model::{KINDS, ObjId, ObjKind};
use crate::session::call_ctx;
use bsl_prim::{Str, fold_name};
use bsl_vm::{CallError, Exception, Execution, HostError, ObjRef, Registry, TypeId, Value};
use platform_catalog::messages::Lang;
use std::rc::Rc;
use std::sync::Arc;

pub(super) fn not_indexed() -> HostError {
    HostError::key("bsl:IDS_RTE_NOTINDEXED").raw()
}

pub(super) fn index_off_bound() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::INDEX_OFFBOUND)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum MgrKey {
    Collection(ObjKind),
    Object(ObjId),
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let catalog = platform_catalog::catalog();
    for kind in KINDS {
        let (ru, en) = (kind.collection(Lang::Ru), kind.collection(Lang::En));
        if catalog.find_global_property(ru).is_none() {
            continue;
        }
        let app = app.clone();
        reg.global_prop(
            ru,
            en,
            Arc::new(move |ex| collection(&app, ex, kind).map_err(CallError::Exc)),
        );
    }
}

pub fn collection(
    app: &Arc<Application>,
    ex: &mut Execution,
    kind: ObjKind,
) -> Result<Value, Exception> {
    app.modules()
        .compile_managers(app.model(), kind, ex.lang())?;
    cached(ex, MgrKey::Collection(kind), || {
        coll::CollMgr::new(app, kind).map(|c| Rc::new(c) as ObjRef)
    })
}

pub fn of_object(
    app: &Arc<Application>,
    ex: &mut Execution,
    obj: ObjId,
) -> Result<Value, Exception> {
    app.modules()
        .compile_managers(app.model(), app.model().obj(obj).kind, ex.lang())?;
    cached(ex, MgrKey::Object(obj), || {
        object::ObjMgr::new(app, obj).map(|o| Rc::new(o) as ObjRef)
    })
}

pub(crate) struct SessionMgr {
    app: std::sync::Weak<Application>,
    key: MgrKey,
    restore_bytes: u64,
}

impl SessionMgr {
    pub(crate) fn export(
        app: &Arc<Application>,
        key: MgrKey,
        restore_bytes: u64,
        out: &mut dyn bsl_vm::SessionExport,
    ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, Exception> {
        out.reserve(std::mem::size_of::<SessionMgr>() as u64)?;
        Ok(Some(Box::new(SessionMgr {
            app: Arc::downgrade(app),
            key,
            restore_bytes,
        })))
    }
}

impl bsl_vm::SessionObject for SessionMgr {
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<(), Exception> {
        Ok(())
    }
    fn create(
        &self,
        ex: &mut Execution,
        _: &mut bsl_vm::SessionImports,
    ) -> Result<Value, Exception> {
        let Some(app) = self.app.upgrade() else {
            return Err(ex.error(HostError::not_implemented(
                "МенеджерПовторногоИспользования",
                "менеджер закрытого приложения",
            )));
        };
        match self.key {
            MgrKey::Collection(kind) => collection(&app, ex, kind),
            MgrKey::Object(obj) => of_object(&app, ex, obj),
        }
    }
    fn fill(&self, ex: &mut Execution, _: &Value, children: Vec<Value>) -> Result<(), Exception> {
        if children.is_empty() {
            Ok(())
        } else {
            Err(ex.out_of_memory())
        }
    }
    fn clear(&self, _: &Value) {}
    fn restore_bytes(&self, _: usize) -> u64 {
        self.restore_bytes
    }
}

fn cached(
    ex: &mut Execution,
    key: MgrKey,
    make: impl FnOnce() -> Result<ObjRef, bsl_vm::HostError>,
) -> Result<Value, Exception> {
    if let Some(o) = call_ctx(ex).and_then(|c| c.mgr_cache.get(&key).cloned()) {
        return Ok(Value::Object(o));
    }
    let o = make().map_err(|e| ex.error(e))?;
    if let Some(c) = call_ctx(ex) {
        c.mgr_cache.insert(key, o.clone());
    }
    Ok(Value::Object(o))
}

pub(crate) fn enum_value(
    app: &Application,
    obj: ObjId,
    name: &str,
) -> Result<Option<Value>, bsl_vm::HostError> {
    match enums::find(app, obj, name) {
        Some(i) => enums::value_at(app, obj, i),
        None => Ok(None),
    }
}

fn same_name(a: &str, b: &str) -> bool {
    fold_name(a) == fold_name(b)
}

pub(crate) fn kind_manager_string(ex: &Execution, ty: TypeId) -> Str {
    Str::from(ex.runtime().types().name(ty, ex.script_variant()))
}
