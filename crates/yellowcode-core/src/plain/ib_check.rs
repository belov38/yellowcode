use crate::Result;
use crate::reason::{self, Reason};
use crate::viewer::source::{self, SourceKind};
use infobase::null_strings::{self, RepairError, Stage, ZeroedNulls};
use std::io::Write;
use std::path::{Path, PathBuf};

const FOUND: i32 = 1;
const LISTED: usize = 20;

fn refuse(code: &'static str, message: impl Into<crate::Error>) -> crate::Error {
    reason::note(Reason::new(code));
    message.into()
}

fn database(base: &Path) -> Result<PathBuf> {
    let path = source::resolve(base);
    if source::detect(&path)? != SourceKind::Infobase {
        return Err(refuse(
            "user.args",
            format!("{}: это не файловая база (1Cv8.1CD)", base.display()),
        ));
    }
    Ok(path)
}

fn busy(path: &Path) -> crate::Error {
    refuse(
        "user.source_busy",
        format!(
            "{}: база занята; закройте её в 1С и в других программах и повторите",
            path.display()
        ),
    )
}

fn engine(path: &Path, error: onecd::Error) -> crate::Error {
    match error {
        onecd::Error::Locked { .. } => busy(path),
        error => format!("{}: {error}", path.display()).into(),
    }
}

fn write_fields(found: &ZeroedNulls, out: &mut dyn Write) -> std::io::Result<()> {
    for f in &found.fields {
        writeln!(out, "  {}.{}: {}", f.table, f.field, f.rows)?;
    }
    Ok(())
}

fn fields_json(found: &ZeroedNulls) -> serde_json::Value {
    serde_json::json!({
        "rows": found.rows,
        "fields": found
            .fields
            .iter()
            .map(|f| serde_json::json!({ "table": f.table, "field": f.field, "rows": f.rows }))
            .collect::<Vec<_>>(),
    })
}

pub fn check(base: &Path, json: bool, out: &mut dyn Write) -> Result<i32> {
    let path = database(base)?;
    let db = null_strings::open(&path).map_err(|e| engine(&path, e))?;
    let report = null_strings::verify(&db).map_err(|e| engine(&path, e))?;
    let damage = &report.violations;
    let found = match null_strings::find(&db) {
        Ok(found) => Some(found),
        Err(_) if !damage.is_empty() => None,
        Err(e) => return Err(engine(&path, e)),
    };
    let zeroed = found.as_ref().is_some_and(|f| !f.is_empty());
    let status = match (damage.is_empty(), zeroed) {
        (false, _) => "damaged",
        (true, true) => "null_strings",
        (true, false) => "ok",
    };
    let code = if status == "ok" { 0 } else { FOUND };
    if json {
        let report = serde_json::json!({
            "schemaVersion": 1,
            "status": status,
            "tables": report.tables,
            "rows": report.live_rows,
            "damageCount": damage.len(),
            "damage": damage.iter().take(LISTED).map(ToString::to_string).collect::<Vec<_>>(),
            "nullStrings": found.as_ref().map(fields_json),
        });
        serde_json::to_writer(&mut *out, &report)?;
        writeln!(out)?;
    } else {
        write_text(&path, &report, found.as_ref(), out)?;
    }
    if code != 0 {
        reason::note(Reason::new(if damage.is_empty() {
            "ib.check.null_strings"
        } else {
            "ib.check.damaged"
        }));
    }
    Ok(code)
}

fn write_text(
    path: &Path,
    report: &onecd::VerifyReport,
    found: Option<&ZeroedNulls>,
    out: &mut dyn Write,
) -> std::io::Result<()> {
    let damage = &report.violations;
    writeln!(
        out,
        "База: {} (таблиц: {}, строк: {})",
        path.display(),
        report.tables,
        report.live_rows
    )?;
    if damage.is_empty() {
        writeln!(out, "Повреждений нет.")?;
    } else {
        writeln!(out, "База повреждена, нарушений: {}", damage.len())?;
        for v in damage.iter().take(LISTED) {
            writeln!(out, "  {v}")?;
        }
        if let Some(more) = damage.len().checked_sub(LISTED).filter(|n| *n > 0) {
            writeln!(out, "  … и ещё {more}")?;
        }
    }
    let Some(found) = found else {
        return writeln!(
            out,
            "Пустые строковые поля не проверены: таблицы читаются не полностью."
        );
    };
    if found.is_empty() {
        return Ok(());
    }
    writeln!(
        out,
        "\nПустые строковые поля (NULL) записаны не так, как это делает 1С, строк: {}",
        found.rows
    )?;
    write_fields(found, out)?;
    writeln!(
        out,
        "\nТак писали прежние версии Yellowcode. Данные целы, база открывается и работает, но утилита 1С chdbfl считает \
         эти строки\nповреждёнными и с флажком «Исправлять обнаруженные ошибки» УДАЛЯЕТ их."
    )?;
    if damage.is_empty() {
        writeln!(
            out,
            "Не запускайте chdbfl с этим флажком, пока не исправите базу:\n  \
             yellowcode ib repair <база> --output <новый файл>.1CD"
        )
    } else {
        writeln!(
            out,
            "Не запускайте chdbfl с этим флажком. yellowcode ib repair базу с другими повреждениями не исправляет: \
             восстановите её из копии."
        )
    }
}

pub fn repair(
    base: &Path,
    output: &Path,
    json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<i32> {
    let path = database(base)?;
    let mut stage = |stage: Stage| {
        let text = match stage {
            Stage::Check => "проверка исходной базы",
            Stage::Copy => "копирование",
            Stage::Write => "исправление копии",
            Stage::Verify => "проверка копии",
        };
        let _ = writeln!(err, "yellowcode: {text}");
    };
    let found =
        null_strings::repair(&path, output, &mut stage).map_err(|e| failure(&path, output, e))?;
    if json {
        let written = (!found.is_empty()).then(|| super::convert::display_path(output));
        let report = serde_json::json!({
            "schemaVersion": 1,
            "output": written,
            "nullStrings": fields_json(&found),
        });
        serde_json::to_writer(&mut *out, &report)?;
        writeln!(out)?;
        return Ok(0);
    }
    if found.is_empty() {
        writeln!(
            out,
            "Исправлять нечего: пустые строковые поля записаны правильно. Новый файл не создан."
        )?;
        return Ok(0);
    }
    writeln!(out, "Исправлено строк: {}", found.rows)?;
    write_fields(&found, out)?;
    writeln!(
        out,
        "Исправленная база: {}\nИсходный файл не изменён. Копия проверена: остальные байты те же, строк столько же.\n\
         Чтобы работать с ней, закройте базу, сохраните прежний файл 1Cv8.1CD и поставьте на его место новый.",
        output.display()
    )?;
    Ok(0)
}

fn failure(path: &Path, output: &Path, error: RepairError) -> crate::Error {
    let left = "новый файл не создан";
    match error {
        RepairError::Busy => busy(path),
        RepairError::OutputExists(p) => refuse(
            "user.output_exists",
            format!("{}: файл уже есть; укажите имя нового файла", p.display()),
        ),
        RepairError::Damaged { count, first } => refuse(
            "ib.repair.damaged",
            format!(
                "{}: в базе есть другие повреждения (нарушений: {count}, первое: {first}); такая база не исправляется, {left}. \
                 Подробнее: yellowcode ib check",
                path.display()
            ),
        ),
        RepairError::SourceChanged => refuse(
            "ib.repair.source_changed",
            format!(
                "{}: база изменилась во время чтения; закройте её в 1С и повторите, {left}",
                path.display()
            ),
        ),
        RepairError::Check(what) => refuse(
            "ib.repair.check",
            format!("проверка исправленной копии не прошла ({what}); {left}"),
        ),
        RepairError::Publish(what) => refuse(
            "ib.repair.write",
            format!("{}: {what}; {left}", output.display()),
        ),
        RepairError::Io(e) => refuse("ib.repair.io", format!("{e}; {left}")),
        RepairError::Engine(e) => refuse(
            "ib.repair.engine",
            format!("{}: {e}; {left}", path.display()),
        ),
    }
}
