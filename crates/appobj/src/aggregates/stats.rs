use super::{Reg, platform_error};
use crate::Application;
use crate::model::{FieldRole, ObjKind};
use crate::txn::CallTxn;
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::store::WriteTxn;
use ibschema::{DateTime, Numeric, Row};
use query_ir::ExecError;
use query_syntax::ast::{
    Batch, Expr, ExprKind, FuncArgs, GroupKind, ItemKind, Query, Select, Stmt, TableRef,
};
use std::sync::Arc;

struct Read {
    mask: u32,
    periodicity: u32,
}

fn refusal(what: &str) -> ExecError {
    ExecError::Host(query_ir::HostError::new(format!(
        "Не реализовано в реплике (Запрос.Выполнить: обороты в режиме агрегатов: {what})"
    )))
}

fn host(e: bsl_vm::HostError) -> ExecError {
    let text = match &e.msg {
        bsl_vm::MsgRef::Text { ru, .. } => ru.clone(),
        bsl_vm::MsgRef::Key(k) => k.key.to_string(),
    };
    let text = match &e.arg {
        Some(a) => format!("{text} ({a})"),
        None => text,
    };
    ExecError::Host(query_ir::HostError::new(text))
}

pub(crate) fn admit(
    app: &Arc<Application>,
    txn: Option<&CallTxn>,
    day: Option<DateTime>,
    batch: &Batch,
) -> Result<(), ExecError> {
    let mut found: Vec<(crate::model::ObjId, Option<Read>)> = Vec::new();
    for stmt in &batch.stmts {
        let Stmt::Query(stmt) = stmt else {
            continue;
        };
        query(app, &stmt.query, true, &mut found)?;
    }
    let mut in_mode = Vec::new();
    for (obj, read) in found {
        let def = app.model().obj(obj);
        let Some(opt) =
            crate::totals::service(app, def, role::ACCUMULATION_REGISTERS_AGGREGATES_OPTIONS)
        else {
            continue;
        };
        let snapshot = app
            .store()
            .read()
            .map_err(|e| ExecError::Fatal(format!("aggregates statistics: {e}")))?;
        let opt_info = app.store().storage().table(opt);
        let mut agg_row = false;
        for r in snapshot
            .scan(opt)
            .map_err(|e| ExecError::Fatal(format!("aggregates statistics: {e}")))?
        {
            let (_, row) =
                r.map_err(|e| ExecError::Fatal(format!("aggregates statistics: {e}")))?;
            agg_row |= matches!(crate::totals::std_value(opt_info, &row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == def.md)
                && !matches!(
                    crate::totals::std_value(opt_info, &row, StdField::AggMode),
                    Some(FieldValue::Bool(false))
                );
        }
        if !agg_row {
            continue;
        }
        let reg =
            Reg::new(app, obj, "Запрос").map_err(|_| refusal("таблицы агрегатов регистра"))?;
        let state = reg.state(&*snapshot).map_err(|e| match e {
            super::Failure::Host(h) => host(h),
            super::Failure::Store(e) => ExecError::Fatal(format!("aggregates statistics: {e}")),
        })?;
        drop(snapshot);
        if state.agg_mode {
            in_mode.push((reg, state, read));
        }
    }
    if in_mode.len() > 1 {
        return Err(refusal("несколько виртуальных таблиц оборотов в пакете"));
    }
    let Some((reg, state, read)) = in_mode.pop() else {
        return Ok(());
    };
    if !state.enable_use {
        return Err(host(platform_error(crate::errors::keys::AGG_USE_OFF)));
    }
    let read = read.ok_or_else(|| refusal("форма запроса не наблюдалась"))?;
    let info = reg.info(reg.grid);
    let filled = state.grid.iter().any(|(_, row)| {
        matches!(crate::totals::std_value(info, row, StdField::Use), Some(FieldValue::Bool(true)))
            && matches!(crate::totals::std_value(info, row, StdField::PrdBeg), Some(FieldValue::Date(d)) if *d == DateTime::EMPTY)
    });
    if filled {
        return Err(refusal("агрегаты заполнены"));
    }
    let day = day.ok_or_else(|| refusal("нет даты сеанса"))?;
    let txn = txn.ok_or_else(|| refusal("запрос вне вызова"))?;
    if txn.active() {
        return Err(refusal("в транзакции"));
    }
    write(app, &reg, txn, day, &read)
}

fn query(
    app: &Application,
    q: &Query,
    top: bool,
    found: &mut Vec<(crate::model::ObjId, Option<Read>)>,
) -> Result<(), ExecError> {
    let shape_ok = top && q.parts.len() == 1 && q.totals.is_none() && q.dcs.is_empty();
    for s in &q.parts {
        let Some(from) = &s.from else {
            continue;
        };
        let single = from.sources.len() == 1;
        for source in &from.sources {
            let mut tables = vec![(&source.table, source.alias.as_ref())];
            tables.extend(
                source
                    .joins
                    .iter()
                    .map(|j| (&j.right.table, j.right.alias.as_ref())),
            );
            let lone = single && source.joins.is_empty();
            for (table, alias) in tables {
                match table {
                    TableRef::Subquery { query: sub, .. } => query(app, sub, false, found)?,
                    TableRef::Named { path, args } => {
                        let Some(obj) = turnovers_of(app, path) else {
                            continue;
                        };
                        let read = if shape_ok && lone {
                            alias.and_then(|a| shape(app, obj, q, s, &a.name.text, args.as_ref()))
                        } else {
                            None
                        };
                        found.push((obj, read));
                    }
                    TableRef::Param(_) => {}
                }
            }
        }
    }
    Ok(())
}

fn turnovers_of(app: &Application, path: &query_syntax::ast::Path) -> Option<crate::model::ObjId> {
    let [kind, name, vt] = path.parts.as_slice() else {
        return None;
    };
    let kind = kind.text.to_lowercase();
    let vt = vt.text.to_lowercase();
    if !matches!(kind.as_str(), "регистрнакопления" | "accumulationregister")
        || !matches!(vt.as_str(), "обороты" | "turnovers")
    {
        return None;
    }
    app.model().find(ObjKind::AccumulationRegister, &name.text)
}

fn shape(
    app: &Application,
    obj: crate::model::ObjId,
    q: &Query,
    s: &Select,
    alias: &str,
    args: Option<&query_syntax::ast::VtArgs>,
) -> Option<Read> {
    if s.where_.is_some()
        || s.having.is_some()
        || s.into.is_some()
        || s.top.is_some()
        || s.distinct.is_some()
    {
        return None;
    }
    let args = args?;
    let [None, None, Some(per), rest @ ..] = args.args.as_slice() else {
        return None;
    };
    if rest.iter().any(Option::is_some) || per.dir.is_some() || !per.dcs.is_empty() {
        return None;
    }
    let periodicity = match &per.expr.kind {
        ExprKind::Path(p) if p.parts.len() == 1 => {
            match p.parts.first()?.text.to_lowercase().as_str() {
                "день" | "day" => 2,
                "месяц" | "month" => 3,
                _ => return None,
            }
        }
        _ => return None,
    };
    let def = app.model().obj(obj);
    let dims: Vec<String> = def
        .fields
        .iter()
        .filter(|f| f.role == FieldRole::Dimension)
        .map(|f| f.name.to_lowercase())
        .collect();
    let turnovers: Vec<String> = def
        .fields
        .iter()
        .filter(|f| f.role == FieldRole::Resource)
        .flat_map(|f| [format!("{}оборот", f.name), format!("{}turnover", f.name)])
        .map(|n| n.to_lowercase())
        .collect();
    let alias = alias.to_lowercase();
    let item_aliases: Vec<String> = s
        .items
        .iter()
        .filter_map(|i| i.alias.as_ref().map(|a| a.name.text.to_lowercase()))
        .collect();
    let mut mask = 1u32;
    let mut field = |e: &Expr| -> Option<()> {
        let ExprKind::Path(p) = &e.kind else {
            return None;
        };
        let [a, f] = p.parts.as_slice() else {
            return None;
        };
        if a.text.to_lowercase() != alias {
            return None;
        }
        let f = f.text.to_lowercase();
        if let Some(i) = dims.iter().position(|d| *d == f) {
            mask |= 1u32.checked_shl(u32::try_from(i + 1).ok()?)?;
            return Some(());
        }
        (f == "период" || f == "period" || turnovers.contains(&f)).then_some(())
    };
    let begin_of_period = |list: &[Expr]| -> bool {
        matches!(list, [first, unit]
                if matches!(&unit.kind, ExprKind::Path(u) if u.parts.len() == 1)
                    && matches!(&first.kind, ExprKind::Path(p) if matches!(p.parts.as_slice(), [a, f]
                        if a.text.to_lowercase() == alias
                            && matches!(f.text.to_lowercase().as_str(), "период" | "period"))))
    };
    let mut expr = |e: &Expr, in_items: bool| -> Option<()> {
        match &e.kind {
            ExprKind::Path(_) => field(e),
            ExprKind::Func {
                func: query_syntax::kw::Func::BeginOfPeriod,
                args: FuncArgs::List(list),
                distinct: None,
                ..
            } => begin_of_period(list).then_some(()),
            ExprKind::Func {
                func: query_syntax::kw::Func::Sum,
                args: FuncArgs::List(list),
                distinct: None,
                ..
            } if in_items => match list.as_slice() {
                [arg] => field(arg),
                _ => None,
            },
            _ => None,
        }
    };
    for item in &s.items {
        let ItemKind::Expr(e) = &item.kind else {
            return None;
        };
        expr(e, true)?;
    }
    if let Some(g) = &s.group_by {
        let GroupKind::Exprs(list) = &g.kind else {
            return None;
        };
        for e in list {
            expr(e, false)?;
        }
    }
    if let Some(o) = &q.order_by {
        for item in &o.items {
            let by_alias = matches!(&item.expr.kind, ExprKind::Path(p)
                if p.parts.len() == 1
                    && p.parts.first().is_some_and(|x| item_aliases.contains(&x.text.to_lowercase())));
            if !by_alias {
                expr(&item.expr, false)?;
            }
        }
    }
    (mask != 1).then_some(Read { mask, periodicity })
}

fn write(
    app: &Arc<Application>,
    reg: &Reg<'_>,
    txn: &CallTxn,
    day: DateTime,
    read: &Read,
) -> Result<(), ExecError> {
    let table = reg
        .tables(role::QUERY_STATISTICS)
        .into_iter()
        .next()
        .ok_or_else(|| refusal("нет таблицы статистики запросов"))?;
    let info = reg.info(table).clone();
    if !info.separators.is_empty() {
        return Err(refusal("разделённая таблица статистики"));
    }
    let mut id = read.mask.to_le_bytes().to_vec();
    id.extend_from_slice(&read.periodicity.to_le_bytes());
    let dims_map = Numeric::parse(&format!("{:b}", read.mask)).ok_or_else(|| {
        ExecError::Fatal("aggregates statistics: the map of the dimensions".into())
    })?;
    let at = |std: StdField| {
        info.field_by_std(std)
            .map(|f| usize::from(f.0))
            .ok_or_else(|| ExecError::Fatal(format!("aggregates statistics: no {std:?}")))
    };
    let (f_id, f_period, f_splitter, f_beg, f_end, f_map, f_cnt) = (
        at(StdField::Id)?,
        at(StdField::Period)?,
        at(StdField::Splitter)?,
        at(StdField::PrdBeg)?,
        at(StdField::PrdEnd)?,
        at(StdField::DimsMap)?,
        at(StdField::UseCnt)?,
    );
    let zero = Numeric::from_i64(0);
    let two = Numeric::from_i64(2);
    txn.begin();
    let result = txn.with_write(&**app, |w: &mut dyn WriteTxn| {
        let mut hit = None;
        for r in w.scan(table)? {
            let (h, row) = r?;
            let same = row.get(f_id) == Some(&FieldValue::Binary(id.clone()))
                && row.get(f_period) == Some(&FieldValue::Date(day))
                && matches!(row.get(f_splitter), Some(FieldValue::Number(n)) if n.eq_value(&zero));
            if same {
                hit = Some((h, row));
                break;
            }
        }
        match hit {
            Some((h, mut row)) => {
                let count = match row.get(f_cnt) {
                    Some(FieldValue::Number(n)) => n
                        .to_string()
                        .parse::<i128>()
                        .ok()
                        .and_then(|v| v.checked_add(2))
                        .and_then(|v| Numeric::parse(&v.to_string())),
                    _ => None,
                };
                let Some(count) = count else {
                    return Ok(Err(refusal("счётчик статистики")));
                };
                if let Some(slot) = row.get_mut(f_cnt) {
                    *slot = FieldValue::Number(count);
                }
                w.update(table, h, &row)?;
            }
            None => {
                let mut row: Row = crate::predefined::blank_row(app, &info, &[]);
                let mut set = |i: usize, v: FieldValue| {
                    if let Some(slot) = row.get_mut(i) {
                        *slot = v;
                    }
                };
                set(f_id, FieldValue::Binary(id.clone()));
                set(f_period, FieldValue::Date(day));
                set(f_splitter, FieldValue::Number(zero.clone()));
                set(f_beg, FieldValue::Date(DateTime::EMPTY));
                set(f_end, FieldValue::Date(DateTime::EMPTY));
                set(f_map, FieldValue::Number(dims_map.clone()));
                set(f_cnt, FieldValue::Number(two.clone()));
                w.insert(table, &row)?;
            }
        }
        Ok(Ok(()))
    });
    match result {
        Ok(Ok(())) => txn
            .commit(&**app)
            .map(drop)
            .map_err(|e| ExecError::Fatal(format!("aggregates statistics: {e:?}"))),
        Ok(Err(e)) => {
            let _ = txn.rollback(&**app);
            Err(e)
        }
        Err(e) => {
            let _ = txn.rollback(&**app);
            Err(ExecError::Fatal(format!("aggregates statistics: {e:?}")))
        }
    }
}

pub(crate) fn session_day(ex: &mut bsl_vm::Execution) -> Option<DateTime> {
    let p = crate::bgjobs::local_now(ex)?.parts();
    DateTime::new(
        u16::try_from(p.year).ok()?,
        u8::try_from(p.month).ok()?,
        u8::try_from(p.day).ok()?,
        0,
        0,
        0,
    )
}
