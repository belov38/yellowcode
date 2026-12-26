use super::*;
use crate::events::{Event, Owner, Param};
use bsl_vm::{MemberKind, ModuleContext, ModuleInstanceRef, Place};
use std::rc::Weak;

pub(super) fn instance<T: HostObject>(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    set: &Rc<T>,
    ty: TypeId,
) -> CallResult<Option<ModuleInstanceRef>> {
    let Some(m) = app
        .modules()
        .of_object(obj, md_model::ModuleKind::RecordSetModule)
    else {
        return Ok(None);
    };
    let compiled = app
        .modules()
        .compiled_or_fatal(m, ex.lang())
        .map_err(bsl_vm::CallError::Exc)?;
    let ctx: bsl_vm::ObjRef = Rc::new(SetCtx {
        set: Rc::downgrade(set),
        ty,
    });
    let mi = ex
        .instantiate_weighted(
            &compiled,
            ModuleContext::Object(ctx.clone()),
            crate::objects::BODY_WEIGHT,
        )
        .map_err(bsl_vm::CallError::Exc)?;
    app.modules()
        .attach_layers(ex, m, &mi, &ModuleContext::Object(ctx))
        .map_err(bsl_vm::CallError::Exc)?;
    Ok(Some(mi))
}

pub(super) fn run(
    ex: &mut Execution,
    owner: &Owner<'_>,
    event: Event,
    replacing: &Place,
    writing: &Cell<bool>,
) -> CallResult<()> {
    let was = writing.replace(true);
    let ran = handlers(ex, owner, event, replacing);
    writing.set(was);
    if ran? {
        return Err(cancelled(owner.app, owner.def).into());
    }
    Ok(())
}

fn handlers(
    ex: &mut Execution,
    owner: &Owner<'_>,
    event: Event,
    replacing: &Place,
) -> CallResult<bool> {
    let cancel = Place::temp(Value::Bool(false));
    let copy = Place::temp(replacing.temp_value().unwrap_or(Value::Undefined));
    let params = [Param::Ref(cancel.clone()), Param::Ref(copy)];
    if crate::events::run_module(ex, owner, event, &params, Some(&cancel))? {
        return Ok(true);
    }
    let subscriptions = Owner {
        app: owner.app,
        def: owner.def,
        module: None,
        source: owner.source.clone(),
        category: owner.category,
    };
    let params = [Param::Ref(cancel.clone()), Param::Ref(replacing.clone())];
    crate::events::run_for(ex, &subscriptions, event, &params, Some(&cancel))
}

fn cancelled(app: &Application, def: &ObjDef) -> HostError {
    use platform_catalog::messages::Lang;
    let synonym = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
    let text = |lang| {
        format!(
            "{}: \"{synonym}\"!",
            crate::errors::render(crate::errors::keys::INFOREG_CANT_SAVE, &[], lang)
        )
    };
    let mut e = HostError::text(&text(Lang::Ru), &text(Lang::En));
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::StoredDataError,
        bsl_vm::Category::OtherError,
    ]));
    e
}

struct SetCtx<T> {
    set: Weak<T>,
    ty: TypeId,
}

impl<T: HostObject> SetCtx<T> {
    fn target(&self) -> Result<Rc<T>, HostError> {
        self.set
            .upgrade()
            .ok_or_else(|| internal("the record set is gone"))
    }
}

impl<T: HostObject> HostObject for SetCtx<T> {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.target()?.get(ex, m)
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.target()?.set(ex, m, v)
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.set.upgrade()?.find_member(name)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        self.set.upgrade()?.member_kind(m)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        self.target()?.call(ex, m, args)
    }

    fn iter_len(&self, ex: &mut Execution) -> Option<usize> {
        self.set.upgrade()?.iter_len(ex)
    }

    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.target()?.iter_get(ex, i)
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.target()?.index_get(ex, key)
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let set = self.set.upgrade()?;
        let any = other.as_any();
        Some(
            any.downcast_ref::<T>()
                .is_some_and(|o| std::ptr::eq(o, &*set))
                || any
                    .downcast_ref::<SetCtx<T>>()
                    .is_some_and(|o| Weak::ptr_eq(&o.set, &self.set)),
        )
    }
}
