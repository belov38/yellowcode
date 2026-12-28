use crate::Result;
use std::{io::Write, path::Path};

mod staging;

pub use mssql_backup::config_cf::{CfOptions, CfView};
pub use mssql_backup::sqlcmd::{DtOptions, Interrupt, Request as SqlConvertRequest};
pub use mssql_backup::sqlcmd::{failure_kind, failure_refusal};

fn watch_interrupts(err: &mut dyn Write) -> Option<mssql_backup::sqlcmd::InterruptWatch> {
    match mssql_backup::sqlcmd::watch_interrupts() {
        Ok(watch) => Some(watch),
        Err(error) => {
            let _ = writeln!(
                err,
                "yellowcode: cannot watch for interrupts ({error}); an interrupt would not remove the temporary database"
            );
            None
        }
    }
}

fn watch_interrupts_direct(err: &mut dyn Write) -> Option<mssql_backup::sqlcmd::InterruptWatch> {
    match mssql_backup::sqlcmd::watch_interrupts() {
        Ok(watch) => Some(watch),
        Err(error) => {
            let _ = writeln!(
                err,
                "yellowcode: cannot watch for interrupts ({error}); an interrupt would leave the temporary files beside the output"
            );
            None
        }
    }
}

pub fn end_process(interrupt: Interrupt) -> ! {
    mssql_backup::sqlcmd::end_process(interrupt)
}

pub fn interrupted(error: &crate::Error) -> Option<Interrupt> {
    error
        .downcast_ref::<mssql_backup::sqlcmd::Error>()?
        .interrupted()
}

pub fn convert(request: SqlConvertRequest, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    convert_with_backup_set(request, 1, out, err)
}

pub fn convert_with_backup_set(
    request: SqlConvertRequest,
    backup_set: u32,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    let _watch = watch_interrupts(err);
    let report = mssql_backup::sqlcmd::convert_cf_with_backup_set(&request, backup_set, err)?;
    publish(&request.output, &report, None, out, err)
}

pub fn dynamic_update_notice(summary: &mssql_backup::dynamic_update::Summary) -> String {
    format!(
        "динамические обновления конфигурации применены: {} (операций: замен {}, добавлений {}, удалений {}); --raw — как хранится",
        summary.generations, summary.replaced, summary.added, summary.deleted,
    )
}

pub fn users_email_notice(count: u64) -> String {
    format!(
        "адреса электронной почты пользователей не перенесены (в DT нет такого поля, выгрузка платформы их тоже не переносит): пользователей с адресом {count}"
    )
}

fn note_users_email(count: u64, status: &mut serde_json::Value, err: &mut dyn Write) {
    if count == 0 {
        return;
    }
    let _ = writeln!(err, "{}", users_email_notice(count));
    if let Some(fields) = status.as_object_mut() {
        fields.insert("usersWithEmail".into(), count.into());
    }
}

const UNREFERENCED_STORAGE_ROWS: &str = "unreferenced_storage_rows";

pub fn unreferenced_storage_notice(count: u64) -> String {
    format!(
        "строки двоичного хранилища (BinaryData), на которые не ссылается ни одно значение базы, пропущены (выгрузка платформы их тоже не переносит): {count} [{UNREFERENCED_STORAGE_ROWS}]"
    )
}

fn note_unreferenced_storage(count: u64, status: &mut serde_json::Value, err: &mut dyn Write) {
    if count == 0 {
        return;
    }
    let notice = unreferenced_storage_notice(count);
    let _ = writeln!(err, "{notice}");
    let Some(fields) = status.as_object_mut() else {
        return;
    };
    let of_the_load = fields
        .get("warningCount")
        .and_then(serde_json::Value::as_u64);
    let warning = if let Some(known) = of_the_load {
        fields.insert("warningCount".into(), (known + 1).into());
        serde_json::json!({"kind": UNREFERENCED_STORAGE_ROWS, "items": count})
    } else {
        serde_json::json!({"code": UNREFERENCED_STORAGE_ROWS, "detail": notice})
    };
    if let Some(warnings) = fields
        .entry("warnings")
        .or_insert_with(|| Vec::<serde_json::Value>::new().into())
        .as_array_mut()
    {
        warnings.push(warning);
    }
}

pub fn extra_tables_notice(tables: &[String]) -> String {
    let shown: Vec<&str> = tables
        .iter()
        .take(mssql_backup::sql_inventory::SHOWN_NAMES)
        .map(String::as_str)
        .collect();
    let more = tables.len().saturating_sub(shown.len());
    let suffix = if more > 0 {
        format!(" (и ещё {more})")
    } else {
        String::new()
    };
    format!(
        "сторонние таблицы SQL в схеме dbo пропущены (--ignore-extra-tables): {} ({}{suffix})",
        tables.len(),
        shown.join(", ")
    )
}

fn note_extension_tables(count: usize, status: &mut serde_json::Value) {
    if count == 0 {
        return;
    }
    if let Some(fields) = status.as_object_mut() {
        fields.insert("extensionTables".into(), count.into());
    }
}

fn note_ignored_extra_tables(
    tables: &[String],
    status: &mut serde_json::Value,
    err: &mut dyn Write,
) {
    if tables.is_empty() {
        return;
    }
    let _ = writeln!(err, "{}", extra_tables_notice(tables));
    if let Some(fields) = status.as_object_mut() {
        fields.insert("ignoredExtraTables".into(), tables.len().into());
    }
}

pub(super) fn dynamic_update_counts(
    summary: &mssql_backup::dynamic_update::Summary,
) -> serde_json::Value {
    serde_json::json!({
        "generations": summary.generations,
        "replaced": summary.replaced,
        "added": summary.added,
        "deleted": summary.deleted,
    })
}

fn cf_status(output: &Path, report: &mssql_backup::sqlcmd::Report) -> serde_json::Value {
    let mut status = serde_json::json!({"schemaVersion": 1, "output": output, "format": "cf", "rows": report.rows, "complete": true});
    if let (Some(summary), Some(fields)) = (&report.dynamic_update, status.as_object_mut()) {
        fields.insert("dynamicUpdate".into(), dynamic_update_counts(summary));
    }
    status
}

pub fn convert_with_options(
    request: SqlConvertRequest,
    backup_set: u32,
    options: &CfOptions,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    let _watch = watch_interrupts(err);
    let report = mssql_backup::sqlcmd::convert_cf_with_options(&request, backup_set, options, err)?;
    publish(&request.output, &report, None, out, err)
}

pub fn convert_direct(
    source: &Path,
    output: &Path,
    options: &CfOptions,
    strict: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    let _ = writeln!(
        err,
        "yellowcode: direct reading of the backup, without SQL Server"
    );
    let mode = if strict {
        mssql_backup::bak_idle::Mode::Strict
    } else {
        mssql_backup::bak_idle::Mode::Warn
    };
    let _watch = watch_interrupts_direct(err);
    let mut log_not_applied = false;
    let converted = staging::publish_staged(output, |staged| {
        mssql_backup::bak_idle::convert_cf_detailed(
            source,
            staged,
            *options,
            mode,
            cf_replay_limits(),
        )
        .map_err(|refused| {
            log_not_applied = refused.log_not_applied;
            refused.error.into()
        })
    });
    let outcome = match converted {
        Ok(outcome) => outcome,
        Err(refused) => {
            if log_not_applied
                && let Some(records) = mssql_backup::bak_idle::unapplied_log_records(source)
            {
                let _ = writeln!(err, "yellowcode: {}", unapplied_log_line(records));
            }
            advise_another_copy(Some(&refused), err);
            return Err(refused);
        }
    };
    if let Some(replay) = &outcome.replay {
        let _ = writeln!(err, "yellowcode: {}", replay_line(replay));
    }
    let damage = if outcome.proven {
        None
    } else {
        Damage::of_warnings(&outcome.warnings).or_else(|| Damage::of_frames(source))
    };
    if let Some(damage) = &damage {
        let _ = writeln!(err, "yellowcode: {}", damage.line());
    }
    if !outcome.warnings.is_empty() {
        let _ = writeln!(err, "yellowcode: {}", direct_warning_line(&outcome));
    }
    let report = mssql_backup::sqlcmd::Report {
        rows: outcome.report.rows,
        dynamic_update: outcome.report.dynamic_update,
    };
    publish(
        output,
        &report,
        Some(direct_status_fields(&outcome, damage.as_ref())),
        out,
        err,
    )
}

fn plural(count: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    if (11..=14).contains(&(count % 100)) {
        return many;
    }
    match count % 10 {
        1 => one,
        2..=4 => few,
        _ => many,
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Damage {
    place: String,
    detail: String,
}

impl Damage {
    const CODE: &'static str = "backup_damaged";

    fn of_warnings(warnings: &[mssql_backup::bak_direct::Scope]) -> Option<Damage> {
        use mssql_backup::bak_direct::Scope;
        warnings.iter().find_map(|scope| match scope {
            Scope::LogReplay { what, .. } | Scope::LogNotProven { what } => Damage::of_words(what),
            Scope::CompressedDamaged { what } => Some(Damage::of_a_frame(what.clone())),
            _ => None,
        })
    }

    fn of_words(what: &str) -> Option<Damage> {
        let at = ["fails its checksum", "fails its integrity check"]
            .iter()
            .filter_map(|words| what.find(*words))
            .min()?;
        let subject = what.get(..at)?;
        let page: String = subject
            .rsplit_once("page ")
            .map_or_else(String::new, |(_, rest)| {
                rest.chars().take_while(char::is_ascii_digit).collect()
            });
        let place = if !page.is_empty() {
            format!("страницы {page}")
        } else if subject.contains("log ") {
            "журнала транзакций".to_owned()
        } else {
            "части файла".to_owned()
        };
        Some(Damage {
            place,
            detail: what.to_owned(),
        })
    }

    fn of_frames(source: &Path) -> Option<Damage> {
        let backup = mssql_backup::bak_compressed::Backup::open(source).ok()?;
        let found = backup.damage_probe().ok()?.find()?;
        Some(Damage::of_a_frame(found))
    }

    fn of_a_frame(detail: String) -> Damage {
        Damage {
            place: "сжатого кадра".to_owned(),
            detail,
        }
    }

    fn line(&self) -> String {
        format!(
            "файл копии повреждён: не сходится контрольная сумма {} [{}]; CF записан без повреждённого места, но другие данные копии могут быть потеряны — проверьте носитель и возьмите целую копию",
            self.place,
            Damage::CODE
        )
    }
}

fn replay_line(replay: &mssql_backup::bak_replay::Report) -> String {
    let records = |n: u64| {
        plural(
            usize::try_from(n).unwrap_or(usize::MAX),
            "запись",
            "записи",
            "записей",
        )
    };
    format!(
        "в базу писали во время копирования, журнал транзакций копии применён без SQL Server: повторено {} {}, откачено {} {} незавершённых транзакций",
        replay.redone_records,
        records(replay.redone_records),
        replay.undone_records,
        records(replay.undone_records)
    )
}

const ANOTHER_COPY: &str = "эту копию нельзя прочитать без SQL Server: снимите копию ещё раз, когда в базе не работают, или укажите --server; если её не восстановит и SQL Server, поможет только новая копия";

fn advise_another_copy(refusal: Option<&crate::Error>, err: &mut dyn Write) {
    use mssql_backup::bak_direct::{Error, Scope};
    let of_the_log = match refusal.and_then(|refusal| refusal.downcast_ref::<Error>()) {
        Some(Error::Scope(Scope::LogReplay { what, .. } | Scope::LogNotProven { what }))
        | Some(Error::NotProven { what }) => Damage::of_words(what).is_none(),
        Some(Error::Scope(Scope::LogWindowNotIdle { .. })) => true,
        _ => false,
    };
    if of_the_log {
        let _ = writeln!(err, "yellowcode: {ANOTHER_COPY}");
    }
}

fn unapplied_log_line(records: u64) -> String {
    format!(
        "журнал транзакций копии не применён ({records} {}): отказ может быть следствием незавершённых изменений; точный вид — с --server",
        plural(
            usize::try_from(records).unwrap_or(usize::MAX),
            "запись",
            "записи",
            "записей"
        )
    )
}

fn sql_server_name(major: u8) -> String {
    match major {
        12 => "SQL Server 2014".to_owned(),
        13 => "SQL Server 2016".to_owned(),
        14 => "SQL Server 2017".to_owned(),
        15 => "SQL Server 2019".to_owned(),
        16 => "SQL Server 2022".to_owned(),
        17 => "SQL Server 2025".to_owned(),
        other => format!("SQL Server версии {other}"),
    }
}

fn warning_reason(
    scope: &mssql_backup::bak_direct::Scope,
    outcome: &mssql_backup::bak_idle::Outcome,
) -> String {
    use mssql_backup::bak_direct::Scope;
    let records = |records: Option<u64>| match records {
        Some(n) => format!(
            " ({n} {})",
            plural(
                usize::try_from(n).unwrap_or(usize::MAX),
                "запись",
                "записи",
                "записей"
            )
        ),
        None => String::new(),
    };
    match scope {
        Scope::LogWindowNotIdle { .. } => format!(
            "в базу писали во время копирования, журнал транзакций копии не применён{}",
            records(outcome.log_records)
        ),
        Scope::LogNotProven { .. } => match outcome.log_records {
            Some(_) => format!(
                "журнал транзакций копии не применён и не подтверждает прочитанное{}",
                records(outcome.log_records)
            ),
            None => "журнал транзакций копии не применён и не разобран (сколько в нём записей, неизвестно), в базу могли писать во время копирования".to_owned(),
        },
        Scope::LogWindowLimit { .. } => {
            "в базу писали во время копирования, журнал транзакций копии больше, чем разбирает прямое чтение, и не применён".to_owned()
        }
        Scope::LogReplay { code, .. } => format!(
            "в базу писали во время копирования, журнал транзакций копии не применён: прямое чтение не смогло его повторить [{code}]{}",
            records(outcome.log_records)
        ),
        Scope::NoLogBlockChecksums => {
            "у блоков журнала нет контрольных сумм, журнал проверен только по структуре".to_owned()
        }
        Scope::Adr => {
            let records = outcome.report.config.unreleased_rows;
            let base = "в базе включено ускоренное восстановление (ADR): строки откаченных транзакций могут остаться в результате, а удалённые ими — пропасть";
            if records > 0 {
                format!(
                    "{base} ({records} {} с неосвобождённой версией прочитано как на странице)",
                    plural(usize::try_from(records).unwrap_or(usize::MAX), "запись", "записи", "записей")
                )
            } else {
                base.to_owned()
            }
        }
        Scope::ServerVersion {
            found: Some((major, _)),
            ..
        } => format!(
            "копию сделал {}, прямое чтение проверено только на SQL Server 2014, 2019, 2022 и 2025",
            sql_server_name(*major)
        ),
        Scope::ServerVersion { found: None, .. } => {
            "копия не называет версию SQL Server, прямое чтение проверено только на SQL Server 2014, 2019, 2022 и 2025"
                .to_owned()
        }
        Scope::ServerVersionsDiffer { configured, logged } => format!(
            "два заголовка копии называют разные версии: {} и {}",
            sql_server_name(*configured),
            sql_server_name(*logged)
        ),
        Scope::FrameSums { mismatched, read } => format!(
            "у {mismatched} из {read} прочитанных кадров сжатой копии не сходится сумма: её правило проверено только на копиях SQL Server 2019, 2022 и 2025, поэтому копия повреждена либо её сервер считает сумму иначе"
        ),
        other => other.to_string(),
    }
}

fn direct_warning_line(outcome: &mssql_backup::bak_idle::Outcome) -> String {
    let reasons: Vec<String> = outcome
        .warnings
        .iter()
        .map(|scope| warning_reason(scope, outcome))
        .collect();
    format!(
        "предупреждение: CF прочитан без SQL Server и может отличаться от восстановленного SQL Server: {}; точный вид — с --server",
        reasons.join("; ")
    )
}

fn warning_detail(scope: &mssql_backup::bak_direct::Scope) -> String {
    use mssql_backup::bak_direct::Scope;
    match scope {
        Scope::LogWindowNotIdle { what }
        | Scope::LogNotProven { what }
        | Scope::LogWindowLimit { what }
        | Scope::LogReplay { what, .. } => what.clone(),
        Scope::NoLogBlockChecksums => "the log blocks of the backup carry no checksums".to_owned(),
        Scope::Adr => "the database has accelerated database recovery on".to_owned(),
        Scope::ServerVersion {
            found: Some((major, build)),
            ..
        } => format!("made by SQL Server of major version {major} (build {build})"),
        Scope::ServerVersion { found: None, .. } => {
            "the backup does not state the version of the SQL Server that made it".to_owned()
        }
        other => other.to_string(),
    }
}

fn direct_status_fields(
    outcome: &mssql_backup::bak_idle::Outcome,
    damage: Option<&Damage>,
) -> serde_json::Map<String, serde_json::Value> {
    let mut warnings: Vec<serde_json::Value> = outcome
        .warnings
        .iter()
        .map(|scope| serde_json::json!({"code": scope.code(), "detail": warning_detail(scope)}))
        .collect();
    warnings.extend(
        damage.map(|damage| serde_json::json!({"code": Damage::CODE, "detail": damage.detail})),
    );
    let mut fields = serde_json::Map::new();
    fields.insert("reader".into(), "direct".into());
    fields.insert("logRecords".into(), outcome.log_records.into());
    insert_replay_fields(&mut fields, outcome.replay.as_ref());
    fields.insert("proven".into(), outcome.proven.into());
    fields.insert("warnings".into(), warnings.into());
    fields
}

fn insert_replay_fields(
    fields: &mut serde_json::Map<String, serde_json::Value>,
    replay: Option<&mssql_backup::bak_replay::Report>,
) {
    fields.insert("logApplied".into(), replay.is_some().into());
    fields.insert(
        "logRedone".into(),
        replay.map_or(0, |replay| replay.redone_records).into(),
    );
    fields.insert(
        "logUndone".into(),
        replay.map_or(0, |replay| replay.undone_records).into(),
    );
}

fn publish(
    output: &Path,
    report: &mssql_backup::sqlcmd::Report,
    extra: Option<serde_json::Map<String, serde_json::Value>>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    if let Some(summary) = &report.dynamic_update {
        let _ = writeln!(err, "{}", dynamic_update_notice(summary));
    }
    let mut status = cf_status(output, report);
    if let (Some(extra), Some(fields)) = (extra, status.as_object_mut()) {
        fields.extend(extra);
    }
    if let Err(error) = serde_json::to_writer(&mut *out, &status) {
        return if error.io_error_kind() == Some(std::io::ErrorKind::BrokenPipe) {
            Ok(())
        } else {
            Err(error.into())
        };
    }
    match writeln!(out) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

pub fn convert_dt(
    request: SqlConvertRequest,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    convert_dt_with_backup_set(request, 1, out, err)
}

pub fn convert_dt_with_backup_set(
    request: SqlConvertRequest,
    backup_set: u32,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    convert_dt_with_options(request, backup_set, DtOptions::default(), out, err)
}

pub fn convert_dt_with_options(
    request: SqlConvertRequest,
    backup_set: u32,
    options: DtOptions,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    convert_dt_with_memory(request, None, backup_set, options, out, err)
}

fn sql_memory(memory_limit: Option<String>) -> Result<mssql_backup::sqlcmd::SqlMemory> {
    let (context, _reserve) =
        crate::service::memory::Settings::memory_only(memory_limit).resolve()?;
    let (budget, mode, ledger) = context.restore_budget();
    Ok(mssql_backup::sqlcmd::SqlMemory {
        ledger,
        budget,
        fallback: mode == "fallback",
    })
}

fn cf_replay_limits() -> mssql_backup::bak_replay::Limits {
    use mssql_backup::bak_replay::Limits;
    sql_memory(None).map_or(Limits::DEFAULT, |memory| {
        let mut limits = Limits::within_memory(memory.budget);
        if memory.fallback {
            limits = limits.at_least(&Limits::DEFAULT);
        }
        limits.budget = None;
        limits
    })
}

pub fn convert_dt_with_memory(
    request: SqlConvertRequest,
    memory_limit: Option<String>,
    backup_set: u32,
    options: DtOptions,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    mssql_backup::sql_server::validate_backup_set(backup_set)?;
    let memory = sql_memory(memory_limit)?;
    let _watch = watch_interrupts(err);
    let report =
        mssql_backup::sqlcmd::convert_dt_with_memory(&request, backup_set, options, &memory, err)?;
    let status = serde_json::json!({"schemaVersion": 1, "output": request.output, "format": "dt", "tables": report.tables, "rows": report.rows, "files": report.files, "complete": true, "experimental": true});
    finish_dt_status(status, &report, None, out, err)
}

fn finish_dt_status(
    mut status: serde_json::Value,
    report: &mssql_backup::sqlcmd::DtReport,
    extra: Option<serde_json::Map<String, serde_json::Value>>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    if status.get("format").is_none_or(|format| format != "1cd") {
        note_users_email(report.users_with_email, &mut status, err);
    }
    note_extension_tables(report.extension_tables, &mut status);
    note_ignored_extra_tables(&report.ignored_extra_tables, &mut status, err);
    if let (Some(extra), Some(fields)) = (extra, status.as_object_mut()) {
        fields.extend(extra);
    }
    note_unreferenced_storage(report.unreferenced_storage_rows, &mut status, err);
    if let Err(error) = serde_json::to_writer(&mut *out, &status) {
        return if error.io_error_kind() == Some(std::io::ErrorKind::BrokenPipe) {
            Ok(())
        } else {
            Err(error.into())
        };
    }
    match writeln!(out) {
        Err(error) if error.kind() != std::io::ErrorKind::BrokenPipe => Err(error.into()),
        _ => Ok(()),
    }
}

fn say_direct(err: &mut dyn Write) {
    let _ = writeln!(
        err,
        "yellowcode: direct reading of the backup, without SQL Server"
    );
}

fn direct_dt_fields(
    report: &mssql_backup::bak_dt::DirectDtReport,
) -> serde_json::Map<String, serde_json::Value> {
    let mut fields = serde_json::Map::new();
    fields.insert("reader".into(), "direct".into());
    fields.insert(
        "logRecords".into(),
        report
            .gate
            .as_ref()
            .map(|proof| proof.window.scan.records)
            .into(),
    );
    insert_replay_fields(&mut fields, report.replay.as_ref());
    fields.insert("proven".into(), true.into());
    fields.insert("warnings".into(), Vec::<serde_json::Value>::new().into());
    fields
}

const fn direct_dt_experimental(replayed: bool) -> bool {
    replayed
}

pub fn convert_dt_direct(
    source: &Path,
    output: &Path,
    memory_limit: Option<String>,
    options: DtOptions,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    let memory = sql_memory(memory_limit)?;
    say_direct(err);
    let _watch = watch_interrupts_direct(err);
    let report = staging::publish_staged(output, |staged| {
        Ok(mssql_backup::bak_dt::convert_dt_direct(
            source, staged, options, &memory,
        )?)
    });
    advise_another_copy(report.as_ref().err(), err);
    let report = report?;
    if let Some(replay) = &report.replay {
        let _ = writeln!(err, "yellowcode: {}", replay_line(replay));
    }
    let status = serde_json::json!({"schemaVersion": 1, "output": output, "format": "dt", "tables": report.dt.tables, "rows": report.dt.rows, "files": report.dt.files, "complete": true, "experimental": direct_dt_experimental(report.replay.is_some())});
    finish_dt_status(
        status,
        &report.dt,
        Some(direct_dt_fields(&report)),
        out,
        err,
    )
}

pub fn convert_onecd(
    request: SqlConvertRequest,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    convert_onecd_with_memory(request, None, out, err)
}

pub fn convert_onecd_with_memory(
    request: SqlConvertRequest,
    memory_limit: Option<String>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    convert_onecd_with_memory_and_backup_set(request, memory_limit, 1, out, err)
}

pub fn convert_onecd_with_memory_and_backup_set(
    request: SqlConvertRequest,
    memory_limit: Option<String>,
    backup_set: u32,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    convert_onecd_with_options(
        request,
        memory_limit,
        backup_set,
        DtOptions::default(),
        out,
        err,
    )
}

pub fn convert_onecd_with_options(
    mut request: SqlConvertRequest,
    memory_limit: Option<String>,
    backup_set: u32,
    options: DtOptions,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    mssql_backup::sql_server::validate_backup_set(backup_set)?;
    let memory = sql_memory(memory_limit.clone())?;
    let target = request.output.clone();
    let (status, report, extra) = convert_onecd_staged(
        &target,
        memory_limit,
        |staged, err| {
            request.output = staged.to_path_buf();
            let _watch = watch_interrupts(err);
            let report = mssql_backup::sqlcmd::convert_dt_with_memory(
                &request, backup_set, options, &memory, err,
            )?;
            drop(memory);
            Ok((report, None))
        },
        err,
    )?;
    finish_dt_status(status, &report, extra, out, err)
}

pub fn convert_onecd_direct(
    source: &Path,
    output: &Path,
    memory_limit: Option<String>,
    options: DtOptions,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    let memory = sql_memory(memory_limit.clone())?;
    say_direct(err);
    let _watch = watch_interrupts_direct(err);
    let loaded = staging::publish_staged(output, |target| {
        convert_onecd_staged(
            target,
            memory_limit,
            |staged, err| {
                let report =
                    mssql_backup::bak_dt::convert_dt_direct(source, staged, options, &memory)?;
                if let Some(replay) = &report.replay {
                    let _ = writeln!(err, "yellowcode: {}", replay_line(replay));
                }
                drop(memory);
                let mut fields = direct_dt_fields(&report);
                fields.remove("warnings");
                Ok((report.dt, Some(fields)))
            },
            &mut *err,
        )
    });
    advise_another_copy(loaded.as_ref().err(), err);
    let (mut status, report, extra) = loaded?;
    if let Some(fields) = status.as_object_mut() {
        fields.insert("output".into(), serde_json::json!(output));
    }
    finish_dt_status(status, &report, extra, out, err)
}

type LoadedOnecd = (
    serde_json::Value,
    mssql_backup::sqlcmd::DtReport,
    Option<serde_json::Map<String, serde_json::Value>>,
);

fn staging_refusal(target: &Path, error: &std::io::Error) -> String {
    let directory = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let why = match error.kind() {
        std::io::ErrorKind::NotFound => "the directory does not exist".to_owned(),
        std::io::ErrorKind::PermissionDenied => "no permission to write there".to_owned(),
        _ => error.to_string(),
    };
    format!(
        "cannot write the result into the directory {}: {why}",
        directory.display()
    )
}

fn convert_onecd_staged(
    target: &Path,
    memory_limit: Option<String>,
    export: impl FnOnce(
        &Path,
        &mut dyn Write,
    ) -> Result<(
        mssql_backup::sqlcmd::DtReport,
        Option<serde_json::Map<String, serde_json::Value>>,
    )>,
    err: &mut dyn Write,
) -> Result<LoadedOnecd> {
    match std::fs::symlink_metadata(target) {
        Ok(_) => return Err("output already exists".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = tempfile::Builder::new()
        .prefix(".yellowcode-")
        .tempdir_in(parent)
        .map_err(|error| staging_refusal(target, &error))?;
    let staged = staging.path().join("source.dt");
    let (report, extra) = export(&staged, err)?;
    let mut result = Vec::new();
    let code = crate::plain::convert::run(
        crate::plain::convert::Request {
            source: staged,
            to: crate::plain::convert::Format::Infobase,
            output: target.to_path_buf(),
            users_layout: None,
            memory_limit,
            without_users: false,
        },
        &mut result,
        err,
    )?;
    if code != 0 {
        return Err("1CD conversion failed".into());
    }
    let mut status: serde_json::Value = serde_json::from_slice(&result)?;
    label_onecd_status(&mut status, onecd_experimental(extra.as_ref()));
    Ok((status, report, extra))
}

fn onecd_experimental(direct: Option<&serde_json::Map<String, serde_json::Value>>) -> bool {
    direct.is_none_or(|fields| {
        direct_dt_experimental(fields.get("logApplied") != Some(&serde_json::Value::Bool(false)))
    })
}

fn label_onecd_status(status: &mut serde_json::Value, experimental: bool) {
    if let Some(fields) = status.as_object_mut() {
        if let Some(hash) = fields.remove("sourceSha256") {
            fields.insert("intermediateDtSha256".into(), hash);
        }
        fields.insert("format".into(), "1cd".into());
        fields.insert("experimental".into(), experimental.into());
    }
}

pub fn inspect(path: &Path, out: &mut dyn Write) -> Result<()> {
    let mut backup = mssql_backup::bak_compressed::Backup::open(path)?;
    let media = mssql_backup::media::inspect(&mut backup)?;
    let pages = media.regions.iter().try_fold(0_u64, |sum, region| {
        sum.checked_add(region.pages)
            .ok_or("SQL page count overflow")
    })?;
    match backup.compressed() {
        Some(summary) => {
            writeln!(out, "Размер файла: {} байт", summary.file_bytes)?;
            let algorithm = match summary.algorithm {
                mssql_backup::bak_compressed::Algorithm::Zstd => "ZSTD",
                _ => "MS_XPRESS",
            };
            writeln!(
                out,
                "Сжатая копия ({algorithm}): кадров {}, после распаковки {} байт",
                summary.frames, summary.stream_bytes
            )?;
        }
        None => writeln!(out, "Размер файла: {} байт", media.file_bytes)?,
    }
    writeln!(out, "Областей данных: {}", media.regions.len())?;
    writeln!(out, "Страниц SQL: {pages}")?;
    writeln!(out, "Не воспроизведённый журнал: {} байт", media.log_bytes)?;
    writeln!(
        out,
        "Проверена только структура носителя; данные и возможность восстановления не проверены"
    )?;
    writeln!(
        out,
        "Тип копии (полная или разностная), шифрование TDE и число файлов набора без SQL Server не определяются: их проверяет `bak convert` до восстановления"
    )?;
    Ok(())
}
