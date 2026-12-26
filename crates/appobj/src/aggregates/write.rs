use super::{Failure, Reg, not_filled};
use crate::totals::{self, Change, Movement};
use crate::txn::CallTxn;
use bsl_vm::{CallResult, Execution};
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::{TableId, TableInfo};
use ibschema::store::{ReadTxn, WriteTxn};
use ibschema::{DateTime, Row};

type Step = Result<Option<String>, Failure>;

pub(super) fn own_level(
    ex: &mut Execution,
    reg: &Reg<'_>,
    inner: bool,
    f: impl FnOnce(&mut dyn WriteTxn) -> Step,
) -> CallResult<()> {
    let txn =
        CallTxn::of_call(ex).ok_or_else(|| crate::read::internal("aggregates outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    if txn.active() && !inner {
        return Err(reg.refuse("в транзакции").into());
    }
    if reg.app.options().read_only_scope.is_some() {
        return Err(reg
            .refuse("приложение только для чтения (read_scope)")
            .into());
    }
    txn.begin();
    let app = &**reg.app;
    match txn.with_write(app, |w| Ok(f(w))) {
        Ok(Ok(refusal)) => {
            if let Some(why) = refusal {
                txn.refuse_commit(why);
            }
            txn.commit(app).map_err(|e| e.call_error(ex))?;
            Ok(())
        }
        Ok(Err(e)) => {
            let _ = txn.rollback(app);
            Err(e.call(ex))
        }
        Err(e) => {
            let _ = txn.rollback(app);
            Err(e.call_error(ex))
        }
    }
}

pub(super) fn set_mode(ex: &mut Execution, reg: &Reg<'_>, on: bool) -> CallResult<()> {
    reg.metadata()?;
    own_level(ex, reg, false, |w| {
        let s = reg.state(&*w)?;
        if !s.enable_use {
            return Err(reg.refuse("использование агрегатов выключено").into());
        }
        if s.agg_mode == on {
            let what = if on {
                "режим агрегатов уже включен"
            } else {
                "режим агрегатов уже выключен"
            };
            return Err(reg.refuse(what).into());
        }
        let turnovers = reg
            .app
            .model()
            .storage_of(reg.def.id)
            .and_then(|s| s.service.iter().find(|(r, _)| r == role::TURNOVERS))
            .map(|(_, t)| *t)
            .ok_or_else(|| reg.refuse("нет таблицы оборотов"))?;
        if on {
            let (first, last) = movement_range(reg, &*w)?;
            let (h, mut row) = s.opt;
            let info = reg.info(reg.opt);
            put(info, &mut row, StdField::AggMode, FieldValue::Bool(true))?;
            put(
                info,
                &mut row,
                StdField::FillStartDate,
                FieldValue::Date(first),
            )?;
            put(
                info,
                &mut row,
                StdField::FillEndDate,
                FieldValue::Date(last),
            )?;
            w.update(reg.opt, h, &row)?;
            empty(w, turnovers)?;
            return Ok(None);
        }
        for r in [
            role::ACCUMULATION_REGISTER_AGGREGATE,
            role::ACCUMULATION_REGISTER_DIMENSION_DICTIONARY,
            role::QUERY_STATISTICS,
            role::NEW_TURNOVERS,
            role::TURNOVERS_BUFFER,
        ] {
            for t in reg.tables(r) {
                empty(w, t)?;
            }
        }
        let (h, mut row) = s.opt;
        let info = reg.info(reg.opt);
        put(info, &mut row, StdField::AggMode, FieldValue::Bool(false))?;
        put(
            info,
            &mut row,
            StdField::FillStartDate,
            FieldValue::Date(DateTime::EMPTY),
        )?;
        put(
            info,
            &mut row,
            StdField::FillEndDate,
            FieldValue::Date(DateTime::EMPTY),
        )?;
        w.update(reg.opt, h, &row)?;
        let ginfo = reg.info(reg.grid);
        for (h, mut row) in s.grid {
            put(ginfo, &mut row, StdField::Use, FieldValue::Bool(false))?;
            put(
                ginfo,
                &mut row,
                StdField::PrdBeg,
                FieldValue::Date(not_filled()),
            )?;
            put(
                ginfo,
                &mut row,
                StdField::PrdEnd,
                FieldValue::Date(not_filled()),
            )?;
            w.update(reg.grid, h, &row)?;
        }
        if w.scan(turnovers)?.next().is_some() {
            return Err(reg.refuse("строки оборотов в режиме агрегатов").into());
        }
        let movements = movements(reg, &*w)?;
        let plan = totals::plan(
            reg.app,
            &*w,
            &Change {
                reg: reg.obj,
                removed: &[],
                added: &movements,
                over: false,
            },
        )?;
        let refusal = if plan.edits.len() > 1 {
            Some(format!(
                "итоги {}: порядок строк итогов при выключении режима агрегатов",
                reg.def.name
            ))
        } else {
            plan.commit_refusal.clone()
        };
        totals::write(w, &plan)?;
        Ok(refusal)
    })
}

pub(super) fn set_use(ex: &mut Execution, reg: &Reg<'_>, on: bool) -> CallResult<()> {
    own_level(ex, reg, false, |w| {
        let s = reg.state(&*w)?;
        if !s.agg_mode {
            return Err(reg.refuse("режим итогов").into());
        }
        if s.enable_use == on {
            let what = if on {
                "использование агрегатов уже включено"
            } else {
                "использование агрегатов уже выключено"
            };
            return Err(reg.refuse(what).into());
        }
        let (h, mut row) = s.opt;
        let info = reg.info(reg.opt);
        put(info, &mut row, StdField::EnableUse, FieldValue::Bool(on))?;
        if on {
            let (first, last) = movement_range(reg, &*w)?;
            put(
                info,
                &mut row,
                StdField::FillStartDate,
                FieldValue::Date(first),
            )?;
            put(
                info,
                &mut row,
                StdField::FillEndDate,
                FieldValue::Date(last),
            )?;
        }
        w.update(reg.opt, h, &row)?;
        Ok(None)
    })
}

pub(super) fn clear(ex: &mut Execution, reg: &Reg<'_>) -> CallResult<()> {
    own_level(ex, reg, false, |w| {
        let s = reg.state(&*w)?;
        if !s.agg_mode {
            return Err(reg.refuse("режим итогов").into());
        }
        if !s.enable_use {
            return Err(reg.refuse("использование агрегатов выключено").into());
        }
        for t in reg.tables(role::NEW_TURNOVERS) {
            if w.scan(t)?.next().is_some() {
                return Err(reg.refuse("новые обороты не перенесены в агрегаты").into());
            }
        }
        for r in [
            role::ACCUMULATION_REGISTER_AGGREGATE,
            role::ACCUMULATION_REGISTER_DIMENSION_DICTIONARY,
        ] {
            for t in reg.tables(r) {
                empty(w, t)?;
            }
        }
        let ginfo = reg.info(reg.grid);
        for (h, mut row) in s.grid {
            put(
                ginfo,
                &mut row,
                StdField::PrdBeg,
                FieldValue::Date(not_filled()),
            )?;
            put(
                ginfo,
                &mut row,
                StdField::PrdEnd,
                FieldValue::Date(not_filled()),
            )?;
            w.update(reg.grid, h, &row)?;
        }
        let (first, last) = movement_range(reg, &*w)?;
        let (h, mut row) = s.opt;
        let info = reg.info(reg.opt);
        put(
            info,
            &mut row,
            StdField::FillStartDate,
            FieldValue::Date(first),
        )?;
        put(
            info,
            &mut row,
            StdField::FillEndDate,
            FieldValue::Date(last),
        )?;
        w.update(reg.opt, h, &row)?;
        Ok(None)
    })
}

fn put(info: &TableInfo, row: &mut Row, std: StdField, v: FieldValue) -> Result<(), Failure> {
    let f = info
        .field_by_std(std)
        .ok_or_else(|| crate::read::internal(&format!("no field {std:?} in {}", info.logical)))?;
    let slot = row
        .get_mut(usize::from(f.0))
        .ok_or_else(|| crate::read::internal("a short row"))?;
    *slot = v;
    Ok(())
}

fn empty(w: &mut dyn WriteTxn, t: TableId) -> Result<(), Failure> {
    let handles = w
        .scan(t)?
        .map(|r| r.map(|(h, _)| h))
        .collect::<Result<Vec<_>, _>>()?;
    for h in handles {
        w.delete(t, h)?;
    }
    Ok(())
}

fn movements(reg: &Reg<'_>, txn: &dyn ReadTxn) -> Result<Vec<Movement>, Failure> {
    let st = reg
        .app
        .model()
        .storage_of(reg.obj)
        .ok_or_else(|| reg.refuse("регистр без хранения"))?;
    let mut out = Vec::new();
    for r in txn.scan(st.main)? {
        let (_, row) = r?;
        let m = Movement::of_row(reg.app, reg.obj, &row)?;
        if !m.active {
            return Err(reg.refuse("неактивное движение").into());
        }
        out.push(m);
    }
    Ok(out)
}

fn movement_range(reg: &Reg<'_>, txn: &dyn ReadTxn) -> Result<(DateTime, DateTime), Failure> {
    let all = movements(reg, txn)?;
    let first = all.iter().map(|m| m.period).min();
    let last = all.iter().map(|m| m.period).max();
    match (first, last) {
        (Some(a), Some(b)) => Ok((a, b)),
        _ => Err(reg.refuse("у регистра нет движений").into()),
    }
}

pub(super) fn update(ex: &mut Execution, reg: &Reg<'_>) -> CallResult<()> {
    let s = reg.read(ex)?;
    if !s.agg_mode {
        return Err(super::platform_error(crate::errors::keys::AGG_IN_TOTALS_MODE).into());
    }
    if !s.enable_use {
        return Err(reg.refuse("использование агрегатов выключено").into());
    }
    let info = reg.info(reg.grid);
    if s.grid.iter().any(|(_, row)| {
        !matches!(
            crate::totals::std_value(info, row, StdField::Use),
            Some(FieldValue::Bool(false))
        )
    }) {
        return Err(reg.refuse("заполнение данных агрегатов").into());
    }
    let call_txn = crate::txn::CallTxn::of_call(ex);
    let mut view = crate::read::read_view(ex, call_txn.as_deref(), reg.app)?;
    let txn: &mut dyn ReadTxn = view.txn();
    for t in reg.tables(role::NEW_TURNOVERS) {
        if txn
            .scan(t)
            .map_err(|e| crate::read::store_call_error(ex, e))?
            .next()
            .is_some()
        {
            return Err(reg.refuse("перенос новых оборотов в агрегаты").into());
        }
    }
    Ok(())
}
