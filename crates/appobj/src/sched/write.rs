use super::job::{Job, TYPE, Values};
use super::store::{JobRow, column};
use super::{Read, read_rows, refusal};
use crate::Application;
use crate::session::call_ctx;
use crate::txn::CallTxn;
use bsl_vm::{BslDate, CallError, CallResult, Execution, HostError, Value};
use ibschema::fields::FieldValue as FV;
use ibschema::names::field as f;
use ibschema::storage::TableInfo;
use ibschema::values::{RefId, Uuid16};
use ibschema::{DateTime, Numeric};
use std::rc::Rc;
use std::sync::Arc;

const COMMIT: &str = "запись регламентного задания";

const PAGE: usize = 512;

fn refuse(what: &str) -> CallError {
    refusal(TYPE, what).into()
}

fn transaction(
    ex: &mut Execution,
    member: &str,
    plain_use: bool,
) -> CallResult<(Rc<CallTxn>, bool)> {
    if !call_ctx(ex).is_some_and(|c| c.sess.user().no_users) {
        return Err(refuse(&format!("{member}: сеанс с пользователями")));
    }
    match CallTxn::of_call(ex) {
        Some(txn) if txn.innermost_explicit() => {
            txn.check().map_err(|e| e.call_error(ex))?;
            Ok((txn, false))
        }
        Some(txn) if plain_use && !txn.active() => {
            txn.check().map_err(|e| e.call_error(ex))?;
            Ok((txn, true))
        }
        _ => Err(refuse(&format!("{member}: вне транзакции"))),
    }
}

fn plain_use(job: &Job) -> bool {
    let e = job.edit.borrow();
    job.stored().is_some_and(|r| r.predefined)
        && e.user_name.is_none()
        && e.description.is_none()
        && e.key.is_none()
        && e.restart_count.is_none()
        && e.restart_period.is_none()
        && e.schedule.is_none()
        && !e.parameters_empty
        && !job.parameters_assigned()
}

fn rows(ex: &mut Execution, app: &Arc<Application>, member: &str) -> CallResult<Vec<JobRow>> {
    read_rows(ex, app).map_err(|e| match e {
        Read::Call(e) => e,
        Read::Refused(why) => refuse(&format!("{member}: {why}")),
    })
}

pub(crate) fn write(ex: &mut Execution, job: &Job) -> CallResult<()> {
    const MEMBER: &str = "Записать";
    if job.deleted.get() {
        return Err(refuse("Записать после Удалить: не наблюдалось"));
    }
    let plain = plain_use(job);
    let (txn, own) = transaction(ex, MEMBER, plain)?;
    let app = job.app.clone();
    if own && app.options().read_only_scope.is_some() {
        return Err(refuse(
            "Записать: приложение только для чтения (read_scope)",
        ));
    }
    let values = job.values()?;
    let now = now(ex)?;
    let all = rows(ex, &app, MEMBER)?;
    let (table, handle, row) = match job.stored() {
        Some(r) => {
            let cur = all
                .iter()
                .find(|c| c.id == r.id)
                .ok_or_else(|| refuse("Записать: строки задания нет в базе"))?;
            if cur.version != r.version {
                return Err(refuse(
                    "Записать: строка записана другим объектом после чтения",
                ));
            }
            let ti = app.store().storage().table(cur.at.table).clone();
            let mut fields = cur.at.fields.clone();
            let row = forget_last_run(&ti, &mut fields)
                .and_then(|()| fill(&ti, fields, &values, Some(cur.version), now))
                .map_err(|why| refuse(&format!("Записать: {why}")))?;
            (cur.at.table, Some(cur.at.handle), row)
        }
        None => {
            let md = job.md();
            let (table, mut fields) = match all.iter().find(|r| r.md == md && r.predefined) {
                Some(form) => (form.at.table, form.at.fields.clone()),
                None => {
                    let t = app
                        .store()
                        .storage()
                        .scheduled_job_table(md)
                        .ok_or_else(|| refuse("Записать: нет таблицы задания объекта"))?;
                    let ti = app.store().storage().table(t).clone();
                    let mut fields = crate::predefined::blank_row(&app, &ti, &[]);
                    set(&ti, &mut fields, f::METADATA_ID, |old| uuid_like(old, md))
                        .map_err(|why| refuse(&format!("Записать: {why}")))?;
                    (t, fields)
                }
            };
            let ti = app.store().storage().table(table).clone();
            let id = job.id();
            set(&ti, &mut fields, f::ID, |old| uuid_like(old, id))
                .and_then(|()| set(&ti, &mut fields, f::PREDEFINED, |_| FV::Bool(false)))
                .and_then(|()| set(&ti, &mut fields, f::RESTART_ATTEMPT_NUMBER, |_| number(0)))
                .and_then(|()| forget_last_run(&ti, &mut fields))
                .map_err(|why| refuse(&format!("Записать: {why}")))?;
            let row = fill(&ti, fields, &values, None, now)
                .map_err(|why| refuse(&format!("Записать: {why}")))?;
            (table, None, row)
        }
    };
    if own {
        txn.begin();
    }
    let written = txn.with_write(&*app, |w| match handle {
        Some(h) => w.update(table, h, &row),
        None => w.insert(table, &row).map(|_| ()),
    });
    if let Err(e) = written {
        if own {
            let _ = txn.rollback(&*app);
        } else {
            txn.poison();
        }
        return Err(e.call_error(ex));
    }
    let event = if handle.is_none() {
        "_$Data$_.New"
    } else {
        "_$Data$_.Update"
    };
    log(ex, &app, job, event, &values.description)?;
    if own {
        txn.commit(&*app).map_err(|e| e.call_error(ex))?;
    } else if !plain {
        txn.refuse_commit(COMMIT.to_string());
    }
    let id = job.id();
    let fresh = rows(ex, &app, MEMBER)?
        .into_iter()
        .find(|r| r.id == id)
        .ok_or_else(|| refuse("Записать: записанной строки нет"))?;
    *job.origin.borrow_mut() = super::job::Origin::Stored(Box::new(fresh));
    *job.edit.borrow_mut() = Default::default();
    Ok(())
}

fn log(
    ex: &mut Execution,
    app: &Application,
    job: &Job,
    event: &str,
    description: &str,
) -> CallResult<()> {
    let Some(name) = job.md_object().map(|o| o.name.clone()) else {
        return Ok(());
    };
    crate::event_log::job_written(ex, app, job.md(), &name, event, description)
}

pub(crate) fn delete(ex: &mut Execution, job: &Job) -> CallResult<()> {
    const MEMBER: &str = "Удалить";
    if job.deleted.get() {
        return Err(refuse("Удалить после Удалить: не наблюдалось"));
    }
    let Some(r) = job.stored() else {
        return Err(refuse("Удалить: новое задание не записано"));
    };
    let (txn, _) = transaction(ex, MEMBER, false)?;
    if r.predefined {
        return Err(predefined_deletion(&job.values()?.description));
    }
    let app = job.app.clone();
    let cur = rows(ex, &app, MEMBER)?
        .into_iter()
        .find(|c| c.id == r.id)
        .ok_or_else(|| refuse("Удалить: строки задания нет в базе"))?;
    if cur.version != r.version {
        return Err(refuse(
            "Удалить: строка записана другим объектом после чтения",
        ));
    }
    let removed = txn.with_write(&*app, |w| w.delete(cur.at.table, cur.at.handle));
    if let Err(e) = removed {
        txn.poison();
        return Err(e.call_error(ex));
    }
    log(ex, &app, job, "_$Data$_.Delete", &r.description)?;
    txn.refuse_commit(COMMIT.to_string());
    job.deleted.set(true);
    Ok(())
}

fn predefined_deletion(description: &str) -> CallError {
    if !description.is_empty() {
        return refuse("Удалить: предопределенное задание с наименованием");
    }
    HostError::text(
        "Нельзя удалить предопределенное регламентное задание ",
        "Cannot delete a predefined scheduled job ",
    )
    .into()
}

fn now(ex: &mut Execution) -> CallResult<BslDate> {
    match ex.call_global("ТекущаяДата", &mut [])? {
        Value::Date(d) => Ok(d),
        _ => Err(HostError::text("internal: ТекущаяДата", "internal: ТекущаяДата").into()),
    }
}

fn number(n: i64) -> FV {
    FV::Number(Numeric::from_i64(n))
}

fn uuid_like(old: &FV, id: Uuid16) -> FV {
    match old {
        FV::Binary(_) => FV::Binary(RefId::from_uuid(id).0.to_vec()),
        _ => FV::Uuid(id),
    }
}

fn bytes_like(old: &FV, b: Vec<u8>) -> FV {
    match old {
        FV::Binary(_) => FV::Binary(b),
        _ => FV::Storage(b),
    }
}

fn set(
    ti: &TableInfo,
    fields: &mut [FV],
    name: &str,
    value: impl FnOnce(&FV) -> FV,
) -> Result<(), String> {
    let at = column(ti, name)?;
    let slot = fields
        .get_mut(at)
        .ok_or_else(|| format!("нет поля {name} в строке"))?;
    *slot = value(slot);
    Ok(())
}

fn forget_last_run(ti: &TableInfo, fields: &mut [FV]) -> Result<(), String> {
    set(ti, fields, f::STATE, |_| number(0))?;
    set(ti, fields, f::START_TIME, |_| FV::Date(DateTime::EMPTY))?;
    set(ti, fields, f::FINISH_TIME, |_| FV::Date(DateTime::EMPTY))
}

fn fill(
    ti: &TableInfo,
    mut fields: Vec<FV>,
    v: &Values,
    previous: Option<i64>,
    now: BslDate,
) -> Result<Vec<FV>, String> {
    let text = v
        .schedule
        .to_internal()
        .map_err(|why| format!("Расписание: {why}"))?;
    let container = activation(&text, now)?;
    let restart_count = v.restart_count;
    let restart_period = v.restart_period;
    set(ti, &mut fields, f::DESCRIPTION, |_| {
        FV::String(v.description.clone())
    })?;
    set(ti, &mut fields, f::JOB_KEY, |_| FV::String(v.key.clone()))?;
    set(ti, &mut fields, f::USER_NAME, |_| {
        FV::String(v.user_name.clone())
    })?;
    set(ti, &mut fields, f::USE, |_| FV::Bool(v.use_))?;
    set(ti, &mut fields, f::RESTART_COUNT, |_| number(restart_count))?;
    set(ti, &mut fields, f::RESTART_PERIOD, |_| {
        number(restart_period)
    })?;
    set(ti, &mut fields, f::PARAMETERS, |old| {
        bytes_like(old, v.parameters.clone())
    })?;
    set(ti, &mut fields, f::ACTIVATION_CONDITION, |old| {
        bytes_like(old, container)
    })?;
    set(ti, &mut fields, f::VERSION, |_| {
        number(next_version(previous))
    })?;
    Ok(fields)
}

fn next_version(previous: Option<i64>) -> i64 {
    previous.map_or(1, |v| v + 1)
}

pub(crate) fn activation(text: &str, now: BslDate) -> Result<Vec<u8>, String> {
    let p = now.parts();
    let time = v8cont::V8Time::from_civil(
        i32::try_from(p.year).map_err(|_| "время записи")?,
        p.month,
        p.day,
        p.hour,
        p.minute,
        p.second,
    )
    .ok_or("время записи")?;
    let mut data = vec![0xef, 0xbb, 0xbf];
    data.extend_from_slice(text.as_bytes());
    let block = |out: &mut Vec<u8>, len: usize, page: usize| {
        out.extend_from_slice(format!("\r\n{len:08x} {page:08x} 7fffffff \r\n").as_bytes());
    };
    let mut out = Vec::with_capacity(1200 + data.len());
    out.extend_from_slice(&[0xff, 0xff, 0xff, 0x7f, 0x00, 0x02, 0x00, 0x00]);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let toc_at = out.len();
    let header_at = toc_at + 31 + PAGE;
    let header_len = 8 + 8 + 4 + 16 + 4;
    let data_at = header_at + 31 + header_len;
    block(&mut out, 12, PAGE);
    let addr = |a: usize| u32::try_from(a).map(u32::to_le_bytes).map_err(|_| "адрес");
    out.extend_from_slice(&addr(header_at)?);
    out.extend_from_slice(&addr(data_at)?);
    out.extend_from_slice(&0x7fff_ffffu32.to_le_bytes());
    out.resize(header_at, 0);
    block(&mut out, header_len, header_len);
    out.extend_from_slice(&time.0.to_le_bytes());
    out.extend_from_slice(&time.0.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for u in "$Stream$".encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out.extend_from_slice(&[0; 4]);
    let page = data.len().max(PAGE);
    block(&mut out, data.len(), page);
    let end = out.len() + page;
    out.extend_from_slice(&data);
    out.resize(end, 0);
    Ok(out)
}
