use crate::Result;
use crate::reason::{self, Reason};
use crate::viewer::source::{self, SourceKind};
use infobase::null_strings::{self, RepairError, Stage, Totals, ZeroedNulls};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct StaleSlice {
    pub register: String,
    pub first: bool,
    pub keys: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Slices {
    pub found: Vec<StaleSlice>,
    pub refused: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
pub struct Counted {
    pub tables: Vec<String>,
    pub refused: Vec<(String, String)>,
}

pub trait SliceSource {
    fn find(&mut self, database: &Path) -> std::result::Result<Slices, String>;
    fn repair(&mut self, copy: &Path) -> std::result::Result<Counted, String>;
}

#[derive(Default)]
struct SliceTotals {
    found: Vec<StaleSlice>,
    refused: Vec<(String, String)>,
    unchecked: Option<String>,
}

impl SliceTotals {
    fn of(source: &mut dyn SliceSource, database: &Path) -> Self {
        match source.find(database) {
            Ok(Slices { found, refused }) => SliceTotals {
                found,
                refused,
                unchecked: None,
            },
            Err(why) => SliceTotals {
                unchecked: Some(why),
                ..SliceTotals::default()
            },
        }
    }

    fn keys(&self) -> u64 {
        self.found.iter().map(|f| f.keys).sum()
    }
}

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

pub fn check(
    base: &Path,
    json: bool,
    slices: &mut dyn SliceSource,
    out: &mut dyn Write,
) -> Result<i32> {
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
    let totals = match damage.is_empty() {
        true => Some(SliceTotals::of(slices, &path)),
        false => None,
    };
    let stale = totals.as_ref().is_some_and(|t| t.keys() > 0);
    let status = match (damage.is_empty(), stale, zeroed) {
        (false, ..) => "damaged",
        (true, true, _) => "slice_totals",
        (true, false, true) => "null_strings",
        (true, false, false) => "ok",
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
            "sliceTotals": totals.as_ref().filter(|t| t.unchecked.is_none()).map(totals_json),
        });
        serde_json::to_writer(&mut *out, &report)?;
        writeln!(out)?;
    } else {
        write_text(&path, &report, found.as_ref(), totals.as_ref(), out)?;
    }
    if code != 0 {
        reason::note(Reason::new(match status {
            "damaged" => "ib.check.damaged",
            "slice_totals" => "ib.check.slice_totals",
            _ => "ib.check.null_strings",
        }));
    }
    Ok(code)
}

fn write_text(
    path: &Path,
    report: &onecd::VerifyReport,
    found: Option<&ZeroedNulls>,
    totals: Option<&SliceTotals>,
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
    if let Some(totals) = totals {
        write_totals(totals, out)?;
    }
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

fn write_differences(totals: &SliceTotals, out: &mut dyn Write) -> std::io::Result<()> {
    for f in &totals.found {
        writeln!(
            out,
            "  РегистрСведений.{}, {}: {}",
            f.register,
            side(f.first),
            f.keys
        )?;
    }
    Ok(())
}

fn side(first: bool) -> &'static str {
    if first {
        "первые"
    } else {
        "последние"
    }
}

fn totals_json(totals: &SliceTotals) -> serde_json::Value {
    let registers = totals.found.iter().map(|f| {
        let slice = if f.first { "first" } else { "last" };
        serde_json::json!({ "register": f.register, "slice": slice, "keys": f.keys })
    });
    let refused = (totals.refused.iter())
        .map(|(register, why)| serde_json::json!({ "register": register, "reason": why }));
    serde_json::json!({
        "keys": totals.keys(),
        "registers": registers.collect::<Vec<_>>(),
        "unchecked": refused.collect::<Vec<_>>(),
    })
}

fn write_totals(totals: &SliceTotals, out: &mut dyn Write) -> std::io::Result<()> {
    if let Some(why) = &totals.unchecked {
        return writeln!(
            out,
            "Итоги срезов регистров сведений не проверены: конфигурация базы не открылась ({why})."
        );
    }
    if !totals.refused.is_empty() {
        writeln!(out, "Итоги срезов этих регистров сведений не проверены:")?;
        for (register, why) in &totals.refused {
            writeln!(out, "  РегистрСведений.{register}: {why}")?;
        }
    }
    if totals.found.is_empty() {
        return Ok(());
    }
    writeln!(
        out,
        "\nИтоги срезов регистров сведений не совпадают с записями регистров, наборов измерений: {}",
        totals.keys()
    )?;
    write_differences(totals, out)?;
    writeln!(
        out,
        "\nЗаписи регистров целы, но срез последних и срез первых без даты берутся из итогов,\nпоэтому запрос может вернуть \
         старые значения или не найти их.\n\
         Исправьте одним из способов:\n  \
         yellowcode ib repair <база> --output <новый файл>.1CD\n  \
         или в Конфигураторе 1С: «Администрирование» — «Тестирование и исправление» — «Пересчет итогов»"
    )
}

pub fn repair(
    base: &Path,
    output: &Path,
    json: bool,
    slices: &mut dyn SliceSource,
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
    let mut totals = Repaired {
        source: slices,
        first: None,
    };
    let found = null_strings::repair(&path, output, &mut totals, &mut stage)
        .map_err(|e| failure(&path, output, e))?;
    let first = totals.first.unwrap_or_default();
    let nothing = found.is_empty() && first.found.is_empty();
    if json {
        let written = (!nothing).then(|| super::convert::display_path(output));
        let report = serde_json::json!({
            "schemaVersion": 1,
            "output": written,
            "nullStrings": fields_json(&found),
            "sliceTotals": first.unchecked.is_none().then(|| totals_json(&first)),
        });
        serde_json::to_writer(&mut *out, &report)?;
        writeln!(out)?;
        return Ok(0);
    }
    if nothing {
        let partly = first.unchecked.is_some() || !first.refused.is_empty();
        let good = if partly {
            "пустые строковые поля записаны правильно, в проверенных итогах срезов ошибок нет"
        } else {
            "пустые строковые поля и итоги срезов записаны правильно"
        };
        writeln!(out, "Исправлять нечего: {good}. Новый файл не создан.")?;
        if partly {
            write_totals(&first, out)?;
        }
        return Ok(0);
    }
    if !found.is_empty() {
        writeln!(out, "Исправлено строк: {}", found.rows)?;
        write_fields(&found, out)?;
    }
    if first.unchecked.is_some() {
        write_totals(&first, out)?;
    }
    for (register, why) in &first.refused {
        writeln!(out, "Не проверен РегистрСведений.{register}: {why}")?;
    }
    if !first.found.is_empty() {
        writeln!(
            out,
            "Пересчитаны итоги срезов регистров сведений, наборов измерений: {}",
            first.keys()
        )?;
        write_differences(&first, out)?;
    }
    writeln!(
        out,
        "Исправленная база: {}\nИсходный файл не изменён. Копия проверена, остальные данные те же.\n\
         Чтобы работать с ней, закройте базу, сохраните прежний файл 1Cv8.1CD и поставьте на его место новый.",
        output.display()
    )?;
    Ok(0)
}

struct Repaired<'a> {
    source: &'a mut dyn SliceSource,
    first: Option<SliceTotals>,
}

impl Repaired<'_> {
    fn lost<'a>(&self, refused: &'a [(String, String)]) -> Option<&'a (String, String)> {
        let known = self.first.as_ref().map_or(&[][..], |f| &f.refused);
        (refused.iter()).find(|(register, _)| !known.iter().any(|(k, _)| k == register))
    }
}

impl Totals for Repaired<'_> {
    fn find(&mut self, database: &Path) -> std::result::Result<u64, String> {
        let now = SliceTotals::of(self.source, database);
        let keys = now.keys();
        let Some(first) = &self.first else {
            self.first = Some(now);
            return Ok(keys);
        };
        if let Some(why) = now.unchecked.filter(|_| first.unchecked.is_none()) {
            return Err(format!(
                "конфигурация исправленной копии не открылась: {why}"
            ));
        }
        if let Some((register, why)) = self.lost(&now.refused) {
            return Err(format!(
                "РегистрСведений.{register} исправленной копии не проверен: {why}"
            ));
        }
        Ok(keys)
    }

    fn repair(&mut self, copy: &Path) -> std::result::Result<Vec<String>, String> {
        let counted = self.source.repair(copy)?;
        if let Some((register, why)) = self.lost(&counted.refused) {
            return Err(format!("РегистрСведений.{register} не пересчитан: {why}"));
        }
        Ok(counted.tables)
    }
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
