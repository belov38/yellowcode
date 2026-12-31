use super::accum::{field_by_md, service};
use super::refusal;
use crate::Application;
use crate::model::{FieldRole, ObjDef};
use crate::regread::acc::edhash::{EdHashValue, Unobserved, ed_hash};
use bsl_vm::HostError;
use ibschema::Numeric;
use ibschema::columns::ColType;
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::TableInfo;

pub(crate) fn dims(app: &Application, def: &ObjDef) -> Result<Option<Vec<usize>>, HostError> {
    let Some(table) =
        service(app, def, role::TOTALS).or_else(|| service(app, def, role::TURNOVERS))
    else {
        return Ok(None);
    };
    of_totals(app.store().storage().table(table), def)
}

pub(super) fn of_totals(info: &TableInfo, def: &ObjDef) -> Result<Option<Vec<usize>>, HostError> {
    let Some(hash) = info.field_by_std(StdField::DimHash) else {
        return Ok(None);
    };
    let name = &def.name;
    let key = info
        .indexes
        .iter()
        .find(|ix| !ix.absent && !ix.unique && ix.fields.contains(&hash))
        .ok_or_else(|| refusal(name, "нет индекса итогов с хешем измерений"))?;
    let mut out = Vec::new();
    for (n, f) in def
        .fields
        .iter()
        .filter(|f| f.role == FieldRole::Dimension && f.md.is_some())
        .enumerate()
    {
        let field =
            f.md.and_then(|md| field_by_md(info, md))
                .ok_or_else(|| refusal(name, &format!("измерение {} не в итогах", f.name)))?;
        if key.fields.contains(&field) {
            continue;
        }
        let fixed = info.field(field).is_some_and(|f| {
            info.columns
                .get(f.columns.clone())
                .is_some_and(|c| c.iter().any(|c| matches!(c.ty, ColType::NC(_))))
        });
        if fixed {
            return Err(refusal(name, "хеш измерений: строка фиксированной длины"));
        }
        out.push(n);
    }
    Ok(Some(out))
}

pub(crate) fn no_strings(
    app: &Application,
    def: &ObjDef,
    aggregates: bool,
) -> Result<(), HostError> {
    let Some(table) =
        service(app, def, role::TOTALS).or_else(|| service(app, def, role::TURNOVERS))
    else {
        return Ok(());
    };
    let info = app.store().storage().table(table);
    let Some(hashed) = of_totals(info, def)? else {
        return Ok(());
    };
    for (n, f) in def
        .fields
        .iter()
        .filter(|f| f.role == FieldRole::Dimension && f.md.is_some())
        .enumerate()
    {
        let columns =
            f.md.and_then(|md| field_by_md(info, md))
                .and_then(|id| info.field(id))
                .and_then(|f| info.columns.get(f.columns.clone()));
        let string = columns.is_some_and(|c| {
            c.iter().any(|c| {
                matches!(c.ty, ColType::NC(_) | ColType::NT)
                    || aggregates && matches!(c.ty, ColType::NVC(_))
            })
        });
        if string && !hashed.contains(&n) {
            return Err(refusal(
                &def.name,
                &format!(
                    "хеш измерений: строковое измерение {} в индексе итогов",
                    f.name
                ),
            ));
        }
    }
    Ok(())
}

pub(crate) fn value(
    name: &str,
    hashed: &[usize],
    values: &[FieldValue],
) -> Result<FieldValue, HostError> {
    let keys = hashed
        .iter()
        .map(|i| {
            EdHashValue::stored(values.get(*i))
                .ok_or_else(|| refusal(name, "хеш измерений: значение другого типа"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let hash = ed_hash(keys).map_err(|e| match e {
        Unobserved::Fraction => refusal(name, "хеш измерений: число с дробной частью"),
    })?;
    Ok(FieldValue::Number(Numeric::from_i64(i64::from(hash))))
}
