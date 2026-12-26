use crate::Application;
use crate::model::{ObjKind, StdAttr};
use crate::values::refs::RefValue;
use bsl_vm::Execution;
use ibschema::values::RefId;
use query_exec::MissingPresentation;
use query_ir::host::PresentationInput;
use query_ir::{QStr, QValue, StdRole};

pub(super) fn text(app: &Application, ex: &mut Execution, p: &PresentationInput) -> Option<QStr> {
    if let QValue::SysEnum(..) = &p.reference {
        let v = super::to_value(app, &p.reference, None).ok()?;
        return Some(QStr::from_str(&ex.present(&v).ok()?.to_string_lossy()));
    }
    let QValue::Ref { table, id } = &p.reference else {
        return None;
    };
    let obj = app.model().obj_of_ref_number(*table)?;
    let def = app.model().obj(obj);
    if def.kind == ObjKind::Enum {
        let value = def
            .enum_values
            .iter()
            .find(|v| RefId::from_uuid(v.md) == RefId(*id))?;
        let lang = &app.model().lang_code;
        return Some(QStr::from_str(&crate::types::synonym(
            &value.synonym,
            &value.name,
            lang,
        )));
    }
    if crate::present::has_handler(ex, app, obj) {
        return None;
    }
    let field = |role| p.fields.iter().find(|(r, _)| *r == role).map(|(_, v)| v);
    let text = |ex: &mut Execution, v: &QValue| match v {
        QValue::String(s) => Some(s.clone()),
        QValue::Number(_) => {
            let n = super::to_value(app, v, None).ok()?;
            Some(QStr::from_str(&ex.present(&n).ok()?.to_string_lossy()))
        }
        _ => None,
    };
    match def.kind {
        ObjKind::Catalog
        | ObjKind::ExchangePlan
        | ObjKind::ChartOfCharacteristicTypes
        | ObjKind::ChartOfAccounts
        | ObjKind::ChartOfCalculationTypes => {
            let role = match crate::present::coded_attr(def) {
                StdAttr::Code => StdRole::Code,
                _ => StdRole::Description,
            };
            let stored = match field(role) {
                Some(v) => text(ex, v)?,
                None => QStr::from_str(""),
            };
            Some(if stored.to_string_lossy().trim().is_empty() {
                QStr::from_str("<>")
            } else {
                stored
            })
        }
        ObjKind::Document | ObjKind::BusinessProcess => {
            let number = match field(StdRole::Number).filter(|_| crate::present::numbered(def)) {
                Some(v) => Some(text(ex, v)?.to_string_lossy()),
                None => None,
            };
            let date = super::to_value(app, field(StdRole::Date)?, None).ok()?;
            let date = crate::present::date_text(ex, app, obj, &date).ok()?;
            Some(QStr::from_str(&crate::present::numbered_text(
                &crate::present::title(app, obj),
                number.as_deref(),
                &date.to_string_lossy(),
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
    let kind = app.model().obj(obj).kind;
    if kind == ObjKind::Enum || kind != ObjKind::Task && !crate::present::has_handler(ex, app, obj)
    {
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

pub(super) fn missing(
    app: &Application,
    ex: &mut Execution,
    p: &PresentationInput,
) -> Option<bsl_vm::CallResult<Option<MissingPresentation>>> {
    let QValue::Ref { table, id } = &p.reference else {
        return None;
    };
    let obj = app.model().obj_of_ref_number(*table)?;
    let def = app.model().obj(obj);
    if def.kind == ObjKind::Enum {
        return None;
    }
    if !crate::present::has_handler(ex, app, obj) {
        let coded = !def.fields.iter().any(|f| f.std == Some(StdAttr::Date));
        let attr = crate::present::coded_attr(def);
        let stored = def.fields.iter().any(|f| f.std == Some(attr));
        return (coded && !stored && *id != [0; 16])
            .then(|| Ok(Some(MissingPresentation::Text(QStr::from_str("<>")))));
    }
    let r = RefValue {
        obj,
        id: RefId(*id),
    };
    Some(crate::present::query_presentation_missing(ex, app, r))
}
