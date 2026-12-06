use super::{month_start, std_value};
use crate::Application;
use crate::model::ObjDef;
use crate::read::store_error;
use bsl_vm::HostError;
use ibschema::fields::FieldValue;
use ibschema::names::StdField;
use ibschema::store::ReadTxn;
use ibschema::totals::{OPT_PERIODICITY, USE_TOTALS_OFF};
use ibschema::{DateTime, Numeric};

use super::{Edit, TotalsPlan};

#[allow(clippy::too_many_arguments)]
pub(super) fn plan(
    app: &Application,
    view: &dyn ReadTxn,
    def: &ObjDef,
    purpose: &str,
    unobserved: Option<&str>,
    mut removed: impl Iterator<Item = DateTime>,
    added: impl Iterator<Item = DateTime>,
    refusal: &dyn Fn(&str) -> HostError,
) -> Result<Option<TotalsPlan>, HostError> {
    let Some(t) = super::service(app, def, purpose) else {
        return Ok(None);
    };
    let info = app.store().storage().table(t);
    let mut found = Vec::new();
    for r in view.scan(t).map_err(|e| store_error(&e))? {
        let (h, row) = r.map_err(|e| store_error(&e))?;
        if matches!(std_value(info, &row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == def.md)
        {
            found.push((h, row));
        }
    }
    let [(handle, row)] = found.as_slice() else {
        return Ok(None);
    };
    let off = Numeric::from_i64(i64::from(USE_TOTALS_OFF));
    if !matches!(std_value(info, row, StdField::UseTotals), Some(FieldValue::Number(n)) if n.eq_value(&off))
    {
        return Ok(None);
    }
    if let Some(what) = unobserved {
        return Err(refusal(&format!("итоги выключены: {what}")));
    }
    let month = Numeric::from_i64(i64::from(OPT_PERIODICITY));
    if !matches!(std_value(info, row, StdField::Periodicity), Some(FieldValue::Number(n)) if n.eq_value(&month))
    {
        return Err(refusal("итоги выключены: периодичность не месяц"));
    }
    if matches!(std_value(info, row, StdField::Period), Some(FieldValue::Date(d)) if *d != DateTime::EMPTY)
    {
        return Err(refusal("итоги выключены: период рассчитанных итогов"));
    }
    if matches!(std_value(info, row, StdField::MinCalculatedPeriod), Some(FieldValue::Date(d)) if *d != DateTime::EMPTY)
    {
        return Err(refusal("итоги выключены: первый рассчитанный период"));
    }
    if !matches!(
        std_value(info, row, StdField::ActualPeriod),
        Some(FieldValue::Bool(true))
    ) {
        return Err(refusal("итоги выключены: нет текущих итогов"));
    }
    let min = match std_value(info, row, StdField::MinPeriod) {
        Some(FieldValue::Date(d)) if *d != DateTime::EMPTY => *d,
        _ => return Err(refusal("итоги выключены: минимальный период не дата")),
    };
    if removed.next().is_some() {
        return Err(refusal("итоги выключены: снятие движения"));
    }
    let lowest = added.map(month_start).min();
    let mut plan = TotalsPlan::default();
    if let Some(m) = lowest.filter(|m| *m < min) {
        let field = info
            .field_by_std(StdField::MinPeriod)
            .ok_or_else(|| refusal("итоги выключены: нет поля минимального периода"))?;
        let mut values = row.clone();
        if let Some(slot) = values.get_mut(usize::from(field.0)) {
            *slot = FieldValue::Date(m);
        }
        plan.edits.push(Edit::Update {
            table: t,
            row: *handle,
            values,
        });
    }
    Ok(Some(plan))
}
