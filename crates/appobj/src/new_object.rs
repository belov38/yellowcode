use crate::Application;
use crate::model::ObjKind;
use crate::types::Category;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, TypeId, Value};
use std::sync::Arc;

fn construct(
    ex: &mut Execution,
    app: &Arc<Application>,
    t: TypeId,
    args: &[Arg],
) -> Option<CallResult<Value>> {
    let types = app.types()?;
    if let Some((kind, name)) = types.unmodeled_manager(t) {
        return args.is_empty().then(|| {
            let made = match kind {
                md_model::MdKind::FilterCriterion => crate::regread::criterion_manager(app, name)?,
                _ => crate::settings_cfg::manager(app, name),
            };
            made.ok_or_else(|| refuse(ex, t))
        });
    }
    let (obj, category) = types.describe(t)?;
    let kind = app.model().obj(obj).kind;
    match category {
        Category::Selection
            if matches!(
                kind,
                ObjKind::Catalog
                    | ObjKind::Document
                    | ObjKind::DocumentJournal
                    | ObjKind::ChartOfCharacteristicTypes
                    | ObjKind::ChartOfAccounts
                    | ObjKind::ChartOfCalculationTypes
                    | ObjKind::BusinessProcess
                    | ObjKind::Task
            ) =>
        {
            None
        }
        Category::RecordKey if kind == ObjKind::InformationRegister && args.len() < 2 => {
            Some(crate::recordset::construct_key(ex, app, obj, args))
        }
        Category::RecordKey if !args.is_empty() => None,
        Category::Ref if args.len() >= 2 || (kind == ObjKind::Enum && !args.is_empty()) => None,
        Category::Object | Category::Manager if !args.is_empty() => None,
        Category::Manager => {
            Some(crate::managers::of_object(app, ex, obj).map_err(bsl_vm::CallError::Exc))
        }
        Category::Object => {
            let made = match kind {
                ObjKind::Catalog | ObjKind::ChartOfCharacteristicTypes => {
                    crate::objects::create_item(ex, app, obj)
                }
                ObjKind::Document => crate::objects::create_document(ex, app, obj),
                ObjKind::Task => crate::objects::create_task(ex, app, obj),
                ObjKind::ExchangePlan => crate::objects::create_node(ex, app, obj),
                ObjKind::DataProcessor | ObjKind::Report => {
                    if crate::rights::usable(ex, app, obj) {
                        crate::objects::create_processor(ex, app, obj)
                    } else {
                        Err(HostError::not_implemented(
                            "Новый",
                            "объект обработки или отчёта без права Использование",
                        )
                        .into())
                    }
                }
                _ => return Some(Err(refuse(ex, t))),
            };
            Some(made)
        }
        _ => Some(Err(refuse(ex, t))),
    }
}

fn refuse(ex: &Execution, t: TypeId) -> bsl_vm::CallError {
    let name = ex
        .runtime()
        .types()
        .name(t, platform_catalog::messages::Lang::Ru)
        .to_owned();
    HostError::not_implemented(&name, "Новый").into()
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let app = Arc::downgrade(app);
    reg.set_app_ctor(Arc::new(move |ex, t, args| {
        let app = app.upgrade()?;
        construct(ex, &app, t, args)
    }));
}
