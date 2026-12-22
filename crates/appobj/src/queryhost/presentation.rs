use crate::Application;
use crate::model::{ObjKind, StdAttr};
use crate::values::refs::RefValue;
use bsl_vm::Execution;
use ibschema::values::RefId;
use query_ir::host::PresentationInput;
use query_ir::{QStr, QValue, StdRole};

pub(super) fn text(app: &Application, ex: &mut Execution, p: &PresentationInput) -> Option<QStr> {
    let QValue::Ref { table, id } = &p.reference else {
        return None;
    };
    let obj = app.model().obj_of_ref_number(*table)?;
    let def = app.model().obj(obj);
    match def.kind {
        ObjKind::Enum => {
            let value = def
                .enum_values
                .iter()
                .find(|v| RefId::from_uuid(v.md) == RefId(*id))?;
            let lang = &app.model().lang_code;
            Some(QStr::from_str(&crate::types::synonym(
                &value.synonym,
                &value.name,
                lang,
            )))
        }
        ObjKind::ExchangePlan if def.behavior.present_by_code => None,
        ObjKind::ChartOfCharacteristicTypes
            if def.behavior.present_by_code || def.behavior.code_length == 0 =>
        {
            None
        }
        ObjKind::Catalog | ObjKind::ExchangePlan | ObjKind::ChartOfCharacteristicTypes => {
            if crate::present::has_handler(ex, app, obj) {
                return None;
            }
            let field = |role| p.fields.iter().find(|(r, _)| *r == role).map(|(_, v)| v);
            let by_code = field(StdRole::Description).is_none()
                || def.behavior.present_by_code && field(StdRole::Code).is_some();
            let role = if by_code {
                StdRole::Code
            } else {
                StdRole::Description
            };
            match field(role)? {
                QValue::String(s) if !by_code && s.is_empty() => Some(QStr::from_str("<>")),
                QValue::String(s) => Some(s.clone()),
                _ => None,
            }
        }
        ObjKind::Document => {
            if crate::present::has_handler(ex, app, obj) {
                return None;
            }
            let field = |role| p.fields.iter().find(|(r, _)| *r == role).map(|(_, v)| v);
            let number = match field(StdRole::Number)? {
                QValue::String(number) => number.clone(),
                n @ QValue::Number(_) => {
                    let n = super::to_value(app, n, None).ok()?;
                    QStr::from_str(&ex.present(&n).ok()?.to_string_lossy())
                }
                _ => return None,
            };
            let date = super::to_value(app, field(StdRole::Date)?, None).ok()?;
            let date = crate::present::date_text(ex, app, obj, &date).ok()?;
            let lang = &app.model().lang_code;
            let title = crate::types::localized(&def.object_presentation, lang).map_or_else(
                || crate::types::synonym(&def.synonym, &def.name, lang),
                str::to_string,
            );
            Some(QStr::from_str(&format!(
                "{title} {} от {}",
                number.to_string_lossy().trim_end_matches(' '),
                date.to_string_lossy()
            )))
        }
        _ => None,
    }
}

pub(super) fn with_handler(
    app: &Application,
    ex: &mut Execution,
    p: &PresentationInput,
) -> Option<bsl_vm::CallResult<QStr>> {
    let QValue::Ref { table, id } = &p.reference else {
        return None;
    };
    let obj = app.model().obj_of_ref_number(*table)?;
    if !served(app, obj) || !crate::present::has_handler(ex, app, obj) {
        return None;
    }
    let r = RefValue {
        obj,
        id: RefId(*id),
    };
    Some(
        crate::present::query_presentation(ex, app, r)
            .map(|s| QStr::from_str(&s.to_string_lossy())),
    )
}

fn served(app: &Application, obj: crate::model::ObjId) -> bool {
    let def = app.model().obj(obj);
    match def.kind {
        ObjKind::Enum | ObjKind::Task => false,
        ObjKind::Document | ObjKind::BusinessProcess => {
            def.fields.iter().any(|f| f.std == Some(StdAttr::Number))
        }
        _ => true,
    }
}

pub(super) fn missing(
    app: &Application,
    ex: &mut Execution,
    p: &PresentationInput,
) -> Option<Result<Option<QStr>, PresentationFailure>> {
    let QValue::Ref { table, id } = &p.reference else {
        return None;
    };
    let obj = app.model().obj_of_ref_number(*table)?;
    if app.model().obj(obj).kind == ObjKind::Enum || !crate::present::has_handler(ex, app, obj) {
        return None;
    }
    if !served(app, obj) {
        return Some(Err(PresentationFailure::Refused));
    }
    let r = RefValue {
        obj,
        id: RefId(*id),
    };
    Some(
        crate::present::query_presentation_missing(ex, app, r)
            .map(|s| s.map(|s| QStr::from_str(&s.to_string_lossy())))
            .map_err(PresentationFailure::Call),
    )
}

pub(super) enum PresentationFailure {
    Refused,
    Call(bsl_vm::CallError),
}
