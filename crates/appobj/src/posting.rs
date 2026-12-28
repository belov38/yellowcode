use crate::model::{Posting, RecordsDeletion};
use crate::objects::ObjectInstance;
use crate::values::refs::RefValue;
use bsl_vm::{CallResult, Execution, HostError, Value};
use platform_catalog::messages::Lang;
use std::rc::Rc;

pub(crate) fn posting_disabled() -> HostError {
    HostError::text(
        &crate::errors::render(crate::errors::keys::DOC_POSTING_DISABLED, &[], Lang::Ru),
        &crate::errors::render(crate::errors::keys::DOC_POSTING_DISABLED, &[], Lang::En),
    )
}

pub(crate) fn check(inst: &ObjectInstance) -> CallResult<()> {
    let def = inst.app.model().obj(inst.obj);
    if def.behavior.posting == Posting::Deny {
        return Err(posting_disabled().into());
    }
    Ok(())
}

pub(crate) fn post(
    ex: &mut Execution,
    inst: &Rc<ObjectInstance>,
    mode: &Value,
    r: RefValue,
    new: bool,
) -> CallResult<Vec<Value>> {
    let privileged = inst
        .app
        .model()
        .obj(inst.obj)
        .behavior
        .post_in_privileged_mode;
    let movements = inst.movements_of(ex)?;
    let auto_delete = !new
        && inst
            .app
            .model()
            .obj(inst.obj)
            .behavior
            .register_records_deletion
            == RecordsDeletion::AutoDelete;
    if auto_delete {
        let txn = crate::txn::CallTxn::of_call(ex).ok_or_else(|| {
            HostError::not_implemented(&inst.type_name(), "Записать: проведение вне вызова")
        })?;
        unpost(ex, inst, &txn, r, privileged)?;
    }
    crate::regread::posting_begin(ex, inst, &movements, r, auto_delete)?;
    let handled = crate::events::posting(ex, inst, mode, privileged, new);
    crate::regread::posting_end(&movements);
    handled?;
    crate::regread::posting_finish(ex, &movements)
}

fn refuse_in(inst: &ObjectInstance, method: &str, what: &str) -> bsl_vm::CallError {
    HostError::not_implemented(&inst.type_name(), &format!("{method}: {what}")).into()
}

pub(crate) fn undo_check(inst: &ObjectInstance, method: &str) -> CallResult<()> {
    let app = inst.app.clone();
    let def = app.model().obj(inst.obj);
    let refuse = |what: &str| refuse_in(inst, method, what);
    let model = app.model();
    for md in &def.behavior.register_records {
        let reg = model
            .by_uuid(*md)
            .map(|o| model.obj(o).kind)
            .unwrap_or(crate::model::ObjKind::Catalog);
        match reg {
            crate::model::ObjKind::AccumulationRegister
            | crate::model::ObjKind::AccountingRegister => {}
            crate::model::ObjKind::InformationRegister => {
                let obj = model
                    .by_uuid(*md)
                    .ok_or_else(|| refuse("регистр движений"))?;
                let d = model.obj(obj);
                if d.behavior.write_mode
                    != Some(crate::model::InfoRegWriteMode::RecorderSubordinate)
                {
                    return Err(refuse("движения в независимом регистре сведений"));
                }
            }
            _ => return Err(refuse("движения документа не в регистре накопления")),
        }
    }
    if inst.loading() && method == "Удалить" {
        return Err(refuse("ОбменДанными.Загрузка документа"));
    }
    Ok(())
}

pub(crate) fn unpost_check(inst: &ObjectInstance) -> CallResult<()> {
    if inst.app.model().obj(inst.obj).behavior.posting == Posting::Deny {
        return Err(posting_disabled().into());
    }
    if inst.state.borrow().is_new {
        return Err(refuse_in(
            inst,
            "Записать",
            "отмена проведения нового документа",
        ));
    }
    undo_check(inst, "Записать")
}

pub(crate) fn unpost(
    ex: &mut Execution,
    inst: &ObjectInstance,
    txn: &Rc<crate::txn::CallTxn>,
    r: RefValue,
    privileged: bool,
) -> CallResult<()> {
    let app = inst.app.clone();
    if app.model().obj(inst.obj).behavior.register_records_deletion
        == RecordsDeletion::AutoDeleteOff
    {
        return Ok(());
    }
    let regs: Vec<crate::model::ObjId> = {
        let model = app.model();
        model
            .obj(inst.obj)
            .behavior
            .register_records
            .iter()
            .filter_map(|md| model.by_uuid(*md))
            .collect()
    };
    for reg in regs {
        crate::regread::remove_own_records(ex, inst, txn, reg, r, privileged)?;
    }
    Ok(())
}
