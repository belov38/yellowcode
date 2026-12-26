use std::{io::Write, path::PathBuf};
use yellowcode_core::plain::export;
use yellowcode_core::plain::metadata::Format;

use crate::scope::ScopeFlags;

const PATH_HELP: &str = "Объект и всё под ним, например Справочник.Номенклатура, или один модуль по адресу из `yellowcode config module list`, например Справочник.Номенклатура.МодульОбъекта; флаг можно повторять";

pub(crate) const AFTER_HELP: &str = "\
Файлы лежат как в выгрузке конфигуратора: `Catalogs/Имя/Ext/ObjectModule.bsl`, `Catalogs/Имя/Forms/Форма/Ext/Form/Module.bsl`, \
`Catalogs/Имя/Templates/Макет/Ext/Template.*`; байты — как хранятся в источнике (BOM, CRLF). Модуль обычной формы пишется туда же, \
где модуль управляемой (`Forms/Форма/Ext/Form/Module.bsl`), хотя конфигуратор держит его внутри `Form.bin`. Модуль без исходного \
текста пишется скомпилированным образом рядом, как у конфигуратора (`Ext/ObjectModule.bin`), с `withoutText: true` в манифесте. \
С `--restore` рядом с образом пишется текст, восстановленный из него (`Ext/ObjectModule.bsl`, BOM и CRLF); в манифесте у \
этого файла `restored: true` и `roundtrip` — статус круговой сверки (`equal`, `differ`, `empty`, `refused` по отчёту \
`--roundtrip-report`, `empty` для образа без кода, иначе `unknown`); такой текст не считается отдельным модулем. Пометка «восстановлено» — только в манифесте: строка-пометка \
в файле сдвинула бы номера строк и сломала бы круговую сверку. Образ, из которого \
текст не восстанавливается, остаётся один, с `restored: false` и `refusal` (вид отказа) в манифесте и строкой в stderr; \
выгрузка при этом успешна. Каталог `--output` создаётся или \
должен быть пуст; в непустой каталог и поверх файла выгрузка не пишется. Последним пишется `manifest.json` (источник, область, \
числа и список файлов с размерами): он есть только у полной выгрузки. Если выгрузка оборвалась, stderr говорит об этом, код 1, \
манифеста нет. Пустая область — успех с пустым списком файлов. Описания объектов (XML) по умолчанию не выгружаются; с `--with-xml` дополнительно выгружаются XML-файлы объектов \
метаданных (`Catalogs/Имя.xml`, `Documents/Имя.xml` и др.) и права ролей (`Roles/Имя/Ext/Rights.xml`), пригодные для \
последующей правки и сборки через `yellowcode config patch`. Внешние источники \
данных выгружаются, только когда в области объект `ExternalDataSource.Имя` целиком. Код возврата: 0 — успех, 1 — ошибка \
источника, области или каталога, 2 — ошибка аргументов.

Примеры:
  # Модули и макеты подсистемы «Пользователи» для поиска обычными средствами
  yellowcode config export configuration.cf --subsystem СтандартныеПодсистемы.Пользователи --output users-src
  rg -n 'ПроверитьПрава' users-src

  # Все документы
  yellowcode config export base --kind Документ --output docs-src";

#[derive(clap::Args)]
#[command(
    after_help = AFTER_HELP,
    mut_arg("path", |a| a.help(PATH_HELP))
)]
pub(crate) struct Args {
    #[arg(help = "Конфигурация: CF, DT, файл 1Cv8.1CD или каталог базы")]
    source: PathBuf,
    #[arg(
        long,
        value_name = "DIR",
        help = "Каталог выгрузки: создаётся или должен быть пуст"
    )]
    output: PathBuf,
    #[arg(
        long,
        allow_hyphen_values = true,
        help = super::DT_MEMORY_LIMIT_HELP
    )]
    memory_limit: Option<String>,
    #[command(flatten)]
    scope: ScopeFlags,
    #[arg(long, value_enum, default_value = "text", help = "Формат вывода")]
    format: Format,
    #[arg(
        long,
        help = "Выгрузить также описания объектов метаданных (XML) и права ролей (Rights.xml)"
    )]
    with_xml: bool,
    #[arg(
        long,
        help = "Для модулей, поставленных без исходного текста, писать рядом с образом текст, восстановленный из него"
    )]
    restore: bool,
    #[arg(
        long,
        value_name = "FILE",
        requires = "restore",
        help = crate::config::module::REPORT_HELP
    )]
    roundtrip_report: Option<PathBuf>,
}

pub(crate) fn run(
    args: Args,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> yellowcode_core::Result<()> {
    let restore = if args.restore {
        let report = args
            .roundtrip_report
            .as_deref()
            .map(yellowcode_core::plain::restored::RoundtripReport::read)
            .transpose()?;
        Some(export::RestoreOptions { report })
    } else {
        None
    };
    export::run_with_memory_limit_and_xml(
        args.source,
        args.scope.into(),
        args.output,
        args.format,
        args.memory_limit,
        restore,
        args.with_xml,
        out,
        err,
    )
}
