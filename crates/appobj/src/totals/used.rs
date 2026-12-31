use super::{service, std_value};
use crate::Application;
use crate::model::{ObjDef, ObjKind};
use bsl_vm::HostError;
use ibschema::Numeric;
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::TableId;
use ibschema::store::ReadTxn;
use ibschema::totals::USE_TOTALS_OFF;

pub(crate) fn options_table(app: &Application, def: &ObjDef) -> Option<TableId> {
    let purpose = match def.kind {
        ObjKind::AccountingRegister => role::ACCOUNT_REGISTER_TOTALS_OPTIONS,
        _ => role::ACCUMULATION_REGISTER_TOTALS_OPTIONS,
    };
    service(app, def, purpose)
}

pub(crate) fn totals_used(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    refusal: &dyn Fn(&str) -> HostError,
) -> Result<bool, HostError> {
    let t = options_table(app, def).ok_or_else(|| refusal("нет таблицы настроек итогов"))?;
    let Some((_, row)) = super::accum::settings_row(app, view, def, t, refusal)? else {
        return Ok(true);
    };
    match std_value(app.store().storage().table(t), &row, StdField::UseTotals) {
        Some(FieldValue::Number(n)) => {
            Ok(!n.eq_value(&Numeric::from_i64(i64::from(USE_TOTALS_OFF))))
        }
        _ => Err(refusal("поле UseTotals настроек итогов")),
    }
}
