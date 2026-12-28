use std::{io::Write, path::PathBuf};
use yellowcode_core::plain::ib_check;

#[derive(Clone, Copy, clap::ValueEnum)]
enum Format {
    Text,
    Json,
}

fn json(format: Option<Format>, tty: bool) -> bool {
    matches!(
        format.unwrap_or(if tty { Format::Text } else { Format::Json }),
        Format::Json
    )
}

#[derive(clap::Args)]
#[command(after_help = "\
Команда только читает базу и находит три вида проблем:
  - повреждения файла: страницы, записи, индексы;
  - пустые строковые поля (NULL), которые прежние версии Yellowcode записали не так, как 1С. Данные при этом целы,
    база открывается и работает, но утилита 1С chdbfl с флажком «Исправлять обнаруженные ошибки» удаляет такие строки.
    Исправляет их yellowcode ib repair;
  - итоги срезов регистров сведений, которые не совпадают с записями. Записи регистров при этом целы, но срез
    последних и срез первых без даты берутся из итогов. Исправляет yellowcode ib repair или пересчёт итогов в 1С.

База должна быть закрыта в 1С. Проверка читает весь файл: на больших базах это минуты.

Коды выхода: 0 — проблем нет, 1 — проблемы найдены или проверить не удалось.
Если проверить не удалось только итоги срезов (всех регистров или части), отчёт называет их и причину, а код
остаётся 0: в JSON это sliceTotals.unchecked или пустой sliceTotals.

Примеры:
  # Проверить базу
  yellowcode ib check base

  # То же для разбора программой: status — ok, null_strings, slice_totals или damaged
  yellowcode ib check base --format json")]
pub(crate) struct CheckArgs {
    #[arg(
        help = "Каталог информационной базы или её файл 1Cv8.1CD (открывается только для чтения)"
    )]
    base: PathBuf,
    #[arg(
        long,
        value_enum,
        help = "Формат результата; по умолчанию text на терминале и json при перенаправлении"
    )]
    format: Option<Format>,
}

#[derive(clap::Args)]
#[command(after_help = "\
Исправляет две вещи. Первая — пустые строковые поля (NULL), которые прежние версии Yellowcode записали нулями, а не пробелами, как 1С.
Из-за этого утилита 1С chdbfl с флажком «Исправлять обнаруженные ошибки» удаляет строки. Вторая — итоги
срезов регистров сведений, которые не совпадают с записями: они пересчитываются по записям, как при
пересчёте итогов в 1С. Что из этого есть в базе, показывает yellowcode ib check.

Исходный файл не меняется: результат — новый файл --output. Меняются только эти поля и таблицы этих итогов, остальные
данные те же, копия после записи проверяется. Если исправлять нечего, новый файл не создаётся.
База с другими повреждениями не исправляется. База должна быть закрыта в 1С; рядом с --output нужно место под копию.

Пример:
  # Исправить базу; затем сохранить прежний 1Cv8.1CD и поставить на его место новый файл
  yellowcode ib repair base --output repaired.1CD")]
pub(crate) struct RepairArgs {
    #[arg(help = "Каталог информационной базы или её файл 1Cv8.1CD (не меняется)")]
    base: PathBuf,
    #[arg(
        long,
        help = "Путь к новому файлу 1CD; каталог должен существовать, существующий файл не заменяется"
    )]
    output: PathBuf,
    #[arg(
        long,
        value_enum,
        help = "Формат результата; по умолчанию text на терминале и json при перенаправлении"
    )]
    format: Option<Format>,
}

pub(crate) fn check(
    args: CheckArgs,
    out: &mut dyn Write,
    tty: bool,
) -> yellowcode_core::Result<i32> {
    ib_check::check(
        &args.base,
        json(args.format, tty),
        &mut super::slices::Registers,
        out,
    )
}

pub(crate) fn repair(
    args: RepairArgs,
    out: &mut dyn Write,
    err: &mut dyn Write,
    tty: bool,
) -> yellowcode_core::Result<i32> {
    ib_check::repair(
        &args.base,
        &args.output,
        json(args.format, tty),
        &mut super::slices::Registers,
        out,
        err,
    )
}
