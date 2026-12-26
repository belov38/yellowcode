use std::io::Write;
use std::path::PathBuf;

use yellowcode_core::plain::metadata::Format;
use yellowcode_core::plain::patch;

pub(crate) const AFTER_HELP: &str = "\
Накладывает правки из каталога в раскладке выгрузки XML конфигуратора на исходный файл `.cf` и записывает \
новый файл `.cf` без пересборки нетронутых объектов (их сжатые байты копируются один в один). Исходный файл \
только читается; существующий `--output` не перезаписывается. После записи результат повторно открывается и \
проверяется.

Поддерживаемая раскладка каталога `--from`:
  Модули конфигурации:
    Ext/ManagedApplicationModule.bsl
    Ext/SessionModule.bsl
    Ext/OrdinaryApplicationModule.bsl
    Ext/ExternalConnectionModule.bsl

  Модули объектов, команд, перерасчётов и форм:
    CommonModules/<Имя>/Ext/Module.bsl
    Documents/<Имя>/Ext/ObjectModule.bsl
    Documents/<Имя>/Ext/ManagerModule.bsl
    Catalogs/<Имя>/Ext/ObjectModule.bsl
    Catalogs/<Имя>/Ext/ManagerModule.bsl
    InformationRegisters/<Имя>/Ext/RecordSetModule.bsl
    InformationRegisters/<Имя>/Ext/ManagerModule.bsl
    AccumulationRegisters/<Имя>/Ext/RecordSetModule.bsl
    Constants/<Имя>/Ext/ValueManagerModule.bsl
    <Папка>/<Имя>/Commands/<Команда>/Ext/CommandModule.bsl
    CalculationRegisters/<Имя>/Recalculations/<Перерасчёт>/Ext/RecordSetModule.bsl
    CommonForms/<Форма>/Ext/Form/Module.bsl
    <Папка>/<Имя>/Forms/<Форма>/Ext/Form/Module.bsl

  Управляемые формы (определение формы + опционально модуль):
    CommonForms/<Форма>/Ext/Form.xml (+ опционально Ext/Form/Module.bsl)
    <Папка>/<Имя>/Forms/<Форма>/Ext/Form.xml (+ опционально Ext/Form/Module.bsl)

  Макеты (СКД, табличные, текстовые, HTML, двоичные, макет оформления):
    CommonTemplates/<Имя>/Ext/Template.* (и сопутствующие файлы в Ext/)
    <Папка>/<Имя>/Templates/<Макет>/Ext/Template.*

  Роли (обновление прав существующей роли и добавление новой роли):
    Roles/<Имя>/Ext/Rights.xml       — обновить права существующей роли
    Roles/<Имя>.xml                  — добавить новую роль (+ опционально Roles/<Имя>/Ext/Rights.xml)

  Объекты метаданных (обновление свойств/реквизитов и добавление новых объектов из XML):
    Catalogs/<Имя>.xml
    Documents/<Имя>.xml
    InformationRegisters/<Имя>.xml
    AccumulationRegisters/<Имя>.xml
    Enums/<Имя>.xml
    Constants/<Имя>.xml
    CommonModules/<Имя>.xml

Примеры:
  # Проверить правки без записи файла
  yellowcode config patch base.cf --from edits --dry-run

  # Собрать пропатченный .cf для «Сравнить, объединить с конфигурацией из файла...»
  yellowcode config patch base.cf --from edits --output patched.cf

  # Машиночитаемый отчёт в JSON
  yellowcode config patch base.cf --from edits --output patched.cf --format json";

#[derive(clap::Args)]
#[command(after_help = AFTER_HELP)]
pub(crate) struct Args {
    #[arg(value_name = "BASE.cf", help = "Исходный файл конфигурации (.cf)")]
    base: PathBuf,
    #[arg(
        long,
        value_name = "DIR",
        help = "Каталог с правками в раскладке выгрузки XML 1С"
    )]
    from: PathBuf,
    #[arg(
        long,
        value_name = "OUT.cf",
        required_unless_present = "dry_run",
        help = "Путь к новому файлу .cf (не должен существовать)"
    )]
    output: Option<PathBuf>,
    #[arg(
        long,
        help = "Проверить каталог правок и показать планируемые изменения без записи файла"
    )]
    dry_run: bool,
    #[arg(long, value_enum, default_value = "text", help = "Формат вывода")]
    format: Format,
}

pub(crate) fn run(args: Args, out: &mut dyn Write) -> yellowcode_core::Result<()> {
    patch::run(
        args.base,
        args.from,
        args.output,
        args.dry_run,
        args.format,
        out,
    )
}
