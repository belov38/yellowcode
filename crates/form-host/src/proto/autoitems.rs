use md_model::{Configuration, MdKind, MdObject, Value};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AutoItem {
    pub name: String,
    pub kind: &'static str,
    pub title: String,
    pub command: Option<String>,
    pub param: Option<String>,
    pub param_type: Option<String>,
    pub children: Vec<AutoItem>,
    pub tooltip: Option<&'static str>,
    pub cmd_groups: Option<std::borrow::Cow<'static, str>>,
    pub picture: Option<&'static str>,
    pub picture_offset: bool,
    pub default_button: bool,
    pub search: bool,
    pub untitled: bool,
    pub hidden: bool,
    pub invisible: bool,
    pub compact: bool,
    pub auto_cmds: bool,
    pub data_path: Option<String>,
    pub current_data: Option<(String, i32)>,
    pub user_hidden: bool,
    pub text_menu: bool,
    pub location: Option<&'static str>,
    pub repres: Option<&'static str>,
    pub picture_ref: Option<PictureRef>,
    pub own_tooltip: Option<String>,
    pub after_tail: bool,
    pub degeneratable: bool,
}

pub(crate) const CURRENT_DATA: &str = "02023637-7868-4a5f-8576-835a76e0c9ba";

const BASED_ON_GROUPS: &str = "0:dc2ade0f-383e-4c78-85f2-c0dabc0e2dc0";

#[derive(Debug, Clone, Copy, PartialEq)]
enum Main {
    Object,
    List,
    Processor,
}

const STANDARD: &[(&str, Option<Main>, &str)] = &[
    (
        "ЗаписатьИЗакрыть",
        Some(Main::Object),
        "32df4349-2607-4c2b-a4b9-bca4a1a28bd7",
    ),
    (
        "Записать",
        Some(Main::Object),
        "fe558fde-99b3-45d0-a060-9fc2905309f6",
    ),
    (
        "ПровестиИЗакрыть",
        Some(Main::Object),
        "87317f86-057f-477e-9045-2da4e4980199",
    ),
    (
        "Перечитать",
        Some(Main::Object),
        "1f317795-c420-4a30-b594-c492abc55f7a",
    ),
    (
        "Скопировать",
        Some(Main::Object),
        "68baa1bc-edd1-4d9b-ad80-1d53fb8a7988",
    ),
    (
        "УстановитьПометкуУдаления",
        Some(Main::Object),
        "827b541d-30c1-4f06-aecf-92aa496a0835",
    ),
    (
        "Удалить",
        Some(Main::Object),
        "c32d43de-b820-49d0-bf7a-d70829f48f40",
    ),
    (
        "Провести",
        Some(Main::Object),
        "3b8cedbc-8e74-4017-b901-d14b09f32f7a",
    ),
    (
        "ОтменаПроведения",
        Some(Main::Object),
        "389ef1f1-97ce-4326-adf5-886b2dead75c",
    ),
    ("ПоказатьВСписке", Some(Main::Object), SHOW_IN_LIST),
    (
        "ИсторияИзменений",
        Some(Main::Object),
        "174e58ce-82ad-4787-b956-9367937f7971",
    ),
    (
        "Выбрать",
        Some(Main::List),
        "8e2b82cf-d1ea-46b2-afdf-a8d64e66ea2b",
    ),
    (
        "Создать",
        Some(Main::List),
        "4f834c38-add1-45e4-a9f3-cefe3efac5c9",
    ),
    (
        "СоздатьГруппу",
        Some(Main::List),
        "d8772fd1-a3bf-417d-8334-c49968dbb45e",
    ),
    (
        "РедактироватьСписок",
        Some(Main::List),
        "a781782f-46c4-49e7-8ad0-16a17e179c58",
    ),
    (
        "Скопировать",
        Some(Main::List),
        "342c531d-dc73-458a-8ac4-6a746916a33b",
    ),
    (
        "Изменить",
        Some(Main::List),
        "6886601d-276c-4d3f-af0a-05c586025608",
    ),
    (
        "УстановитьПометкуУдаления",
        Some(Main::List),
        "2e86453d-8958-4c9a-a1b4-b15215eedc2e",
    ),
    (
        "Удалить",
        Some(Main::List),
        "3dd3bd8a-ac1e-44d6-ac83-e7802642a5e2",
    ),
    (
        "Обновить",
        Some(Main::List),
        "fd8f031f-c168-4e1b-8b0c-15eb3057e688",
    ),
    (
        "ИерархическийСписок",
        Some(Main::List),
        "ffc5e8d5-40a7-4893-a590-49bd588f9466",
    ),
    (
        "Список",
        Some(Main::List),
        "a2b927a1-35af-43e3-af73-4af22ac2c0fa",
    ),
    (
        "Дерево",
        Some(Main::List),
        "0b83270d-7f95-4cdd-93c3-342d7991fed5",
    ),
    (
        "ПеренестиЭлемент",
        Some(Main::List),
        "39c6a2fb-45cc-41b1-853f-967fb68aa1df",
    ),
    (
        "УровеньВниз",
        Some(Main::List),
        "aa042316-63ba-4f10-8d39-3935474562d0",
    ),
    (
        "УровеньВверх",
        Some(Main::List),
        "e44f9b41-bf53-4837-b4d4-f0ff9cdf0feb",
    ),
    (
        "УстановитьИнтервал",
        Some(Main::List),
        "eb880cb2-a91f-4ad6-afb7-f0e6d7a1b111",
    ),
    (
        "Провести",
        Some(Main::List),
        "4c569466-1af5-4fc1-9b63-7bf6493097bf",
    ),
    (
        "ОтменаПроведения",
        Some(Main::List),
        "441362c1-0c86-4f73-bf50-6e1048a2db73",
    ),
    (
        "ПоискПоТекущемуЗначению",
        Some(Main::List),
        "b520ca45-d8db-4982-b128-bb42a6afd911",
    ),
    (
        "Найти",
        Some(Main::List),
        "bdefa701-6685-453e-a02a-3683d0cc16d3",
    ),
    (
        "ОтменитьПоиск",
        Some(Main::List),
        "96e0bc70-f8ff-4732-8119-060923203629",
    ),
    (
        "ИсторияИзменений",
        Some(Main::List),
        "c9abb6b0-eafd-4505-8312-9a7b6888cbf3",
    ),
    (
        "ПолучитьНавигационнуюСсылку",
        Some(Main::List),
        "9885f4b6-d830-435f-a0e3-6b70ffe0f85c",
    ),
    (
        "НастройкаСписка",
        Some(Main::List),
        "1c00edb8-a826-4855-9bde-94dbc5f620e5",
    ),
    (
        "ЗагрузитьНастройкиДинамическогоСписка",
        Some(Main::List),
        "952c2984-9955-415a-8235-5c710aabe732",
    ),
    (
        "СохранитьНастройкиДинамическогоСписка",
        Some(Main::List),
        "d5c3842d-7252-4370-9174-756a6cc553e5",
    ),
    (
        "СтандартныеНастройкиДинамическогоСписка",
        Some(Main::List),
        "d603a249-6eb3-4e38-bb2d-a8a86a8ab156",
    ),
    (
        "ВывестиСписок",
        Some(Main::List),
        "9758d344-4b1d-4dc9-80bd-81060bc18b2a",
    ),
    (
        "ИзменитьФорму",
        None,
        "198ea630-fda2-4cda-8a23-f999f4c67ee6",
    ),
    ("Справка", None, "39bb0fe9-771d-4dd5-8a6e-2d16984523af"),
];

const SHOW_IN_LIST: &str = "3a17e914-ec6a-4280-b4df-78914f40522b";

fn commands(items: &mut [AutoItem], main: Main) {
    for a in items {
        if a.is_group() {
            commands(&mut a.children, main);
            continue;
        }
        if a.command.is_some() {
            continue;
        }
        let Some(short) = a.name.strip_prefix("Форма") else {
            continue;
        };
        a.command = STANDARD
            .iter()
            .find(|(n, m, _)| *n == short && m.is_none_or(|m| m == main))
            .map(|(_, _, uuid)| format!("0:{uuid}"));
    }
}

pub(crate) const FORMATTED_DOCUMENT_GROUPS: &str = "02023637-7868-4a5f-8576-835a76e0c9ba";

pub(crate) const FORM_GROUPS: &str = FORMATTED_DOCUMENT_GROUPS;

type FormattedCommand = (
    Option<(&'static str, &'static str)>,
    &'static str,
    &'static str,
);

const FORMATTED_DOCUMENT_COMMANDS: &[FormattedCommand] = &[
    (
        Some(("Редактирование", "Редактирование")),
        "ВырезатьВБуферОбмена",
        "83670388-2e45-439e-9968-587eca6c7f8d",
    ),
    (
        Some(("Редактирование", "Редактирование")),
        "КопироватьВБуферОбмена",
        "7a294bdc-b86b-4b73-abc4-df9c811f61ef",
    ),
    (
        Some(("Редактирование", "Редактирование")),
        "ВставитьИзБуфераОбмена",
        "905692d2-c3e7-4433-8f10-8d2ce35f652b",
    ),
    (
        Some(("Редактирование", "Редактирование")),
        "НайтиВезде",
        "6e2f7ea0-a346-4c78-96d9-a0f512000910",
    ),
    (None, "Отменить", "f5814962-2bef-43dd-b633-a193d4b0970e"),
    (None, "Вернуть", "6f1ea963-0807-4de8-b544-b5666f500b05"),
    (
        Some(("Шрифт", "Шрифт")),
        "Шрифт1",
        "a8f6b59e-b712-4d3e-a974-55a3be4eb295",
    ),
    (
        Some(("Шрифт", "Шрифт")),
        "УвеличитьРазмерШрифта",
        "0bdc43a3-79f0-48d6-bce4-1142542e1a59",
    ),
    (
        Some(("Шрифт", "Шрифт")),
        "УменьшитьРазмерШрифта",
        "ec647dcc-2be7-486c-9046-d8b371f9909e",
    ),
    (
        Some(("АтрибутыШрифта", "Атрибуты шрифта")),
        "Полужирный",
        "f20eefc2-f819-4ab1-be67-87b3ca2e26e6",
    ),
    (
        Some(("АтрибутыШрифта", "Атрибуты шрифта")),
        "Наклонный",
        "a8631f01-318a-4da2-80a9-9075c7524463",
    ),
    (
        Some(("АтрибутыШрифта", "Атрибуты шрифта")),
        "Подчеркивание",
        "85bd789b-0047-46f9-9b2e-845907fc1b1d",
    ),
    (
        Some(("АтрибутыШрифта", "Атрибуты шрифта")),
        "Зачеркивание",
        "db1cd9b3-bdf4-43f5-abd6-c2e4bd85d709",
    ),
    (
        Some(("Цвета", "Цвета")),
        "ЦветФона",
        "17724105-6e59-4d52-8a42-cf0fb4838037",
    ),
    (
        Some(("Цвета", "Цвета")),
        "ЦветТекста",
        "71007f7d-1995-44aa-9125-9926e70a35b5",
    ),
    (
        Some(("Вставить", "Вставить")),
        "Гиперссылка",
        "6d83186a-5838-40a5-95e7-8990193adf0a",
    ),
    (
        Some(("Вставить", "Вставить")),
        "Картинка",
        "9d8a3915-de52-4227-91cd-2fce22e09972",
    ),
    (
        Some(("Вставить", "Вставить")),
        "Символ",
        "871100d5-049d-4b22-a46a-fabf54bd64c3",
    ),
    (
        Some(("Списки", "Списки")),
        "МаркированныйСписок",
        "a0033f06-56f7-4855-b901-7ac66fe1bb99",
    ),
    (
        Some(("Списки", "Списки")),
        "НумерованныйСписок",
        "2b5d0007-b74c-4786-a904-37e64bda8414",
    ),
    (
        Some(("Выравнивание", "Выравнивание")),
        "ВыровнятьВлево",
        "87ecfbdd-8e2b-4ba2-a315-0897020f382f",
    ),
    (
        Some(("Выравнивание", "Выравнивание")),
        "ВыровнятьПоЦентру",
        "ab0ebc39-68ee-4034-b2f4-43eee55bd651",
    ),
    (
        Some(("Выравнивание", "Выравнивание")),
        "ВыровнятьВправо",
        "e428af27-c4f7-4577-b80e-95a79f94322d",
    ),
    (
        Some(("Выравнивание", "Выравнивание")),
        "ВыровнятьПоШирине",
        "56ae90b6-588f-406e-919c-cc5cc7f86297",
    ),
    (
        Some(("Отступ", "Отступ")),
        "УвеличитьОтступ",
        "d0a4d953-115b-4059-a6cb-6e67f903a4f3",
    ),
    (
        Some(("Отступ", "Отступ")),
        "УменьшитьОтступ",
        "39f6b9f1-7aa1-4a03-a01b-e127d51bc228",
    ),
    (
        None,
        "МеждустрочныйИнтервал",
        "408f351e-0536-46be-8916-a891db9bfbe6",
    ),
];

pub(crate) fn formatted_document_command(uuid: &str) -> Option<&'static str> {
    FORMATTED_DOCUMENT_COMMANDS
        .iter()
        .find(|(_, _, u)| *u == uuid)
        .map(|(_, name, _)| *name)
}

pub(crate) fn formatted_document_bar(field: &str, field_id: i32) -> Vec<AutoItem> {
    let mut out: Vec<AutoItem> = Vec::new();
    for (group, cmd, uuid) in FORMATTED_DOCUMENT_COMMANDS {
        let mut b = AutoItem::button(format!("{field}{cmd}"), "");
        b.command = Some(format!("{field_id}:{uuid}"));
        match group {
            None => out.push(b),
            Some((name, title)) => {
                let name = format!("{field}{name}");
                match out.last_mut().filter(|g| g.name == name) {
                    Some(g) => g.children.push(b),
                    None => {
                        let mut g = AutoItem::group(name, "ButtonGroup", title, vec![b]);
                        g.compact = true;
                        out.push(g);
                    }
                }
            }
        }
    }
    out
}

type SheetRow = (
    u8,
    &'static str,
    &'static str,
    &'static str,
    bool,
    &'static str,
);

const SPREADSHEET_DOCUMENT_BAR: &[SheetRow] = &[
    (0, "КомандыПечать", "ButtonGroup", "Печать", false, ""),
    (0, "КомандыПрочее", "ButtonGroup", "Прочее", false, ""),
    (0, "КомандыВид", "Popup", "Вид", false, ""),
    (
        1,
        "ЗафиксироватьТаблицу",
        "",
        "",
        false,
        "b34f83ab-1cd7-41b1-89bd-dd0804a47b26",
    ),
    (
        1,
        "ОтображатьСетку",
        "",
        "",
        false,
        "83c3121e-60cc-4b47-a296-0c1976f0d766",
    ),
    (
        1,
        "ОтображатьЗаголовки",
        "",
        "",
        false,
        "4a9ec98e-c814-47b6-911f-694effc10fc5",
    ),
    (
        1,
        "ОтображатьГруппировки",
        "",
        "",
        false,
        "b55ad06a-ee91-4435-a747-6f51884772d9",
    ),
    (
        1,
        "Редактирование",
        "",
        "",
        false,
        "5c52ec51-6000-4190-b8c8-bd6201a271f5",
    ),
    (
        1,
        "ОтображатьПримечания",
        "",
        "",
        false,
        "95dbc17e-d11e-4008-b9a9-24d5f5b1d061",
    ),
    (
        1,
        "ЧерноБелыйПросмотр",
        "",
        "",
        false,
        "9e525e9b-99ed-4d89-9f02-2bf449ba65e6",
    ),
    (
        1,
        "РежимПросмотраСтраниц",
        "",
        "",
        false,
        "1c7e6bb5-54ac-4ebf-8823-e92b3cf629da",
    ),
    (
        0,
        "КомандыФорматирование",
        "Popup",
        "Форматирование",
        false,
        "",
    ),
    (1, "КомандыШрифт", "ButtonGroup", "Шрифт", true, ""),
    (
        2,
        "Шрифт",
        "",
        "",
        false,
        "05e95a55-947e-4dde-a657-16ec11750a2f",
    ),
    (
        2,
        "ФорматированнаяСтрока",
        "",
        "",
        false,
        "96a49a89-ccb4-4b16-8e6e-1b0e678f67a1",
    ),
    (
        2,
        "Жирный",
        "",
        "",
        false,
        "f20eefc2-f819-4ab1-be67-87b3ca2e26e6",
    ),
    (
        2,
        "Наклонный",
        "",
        "",
        false,
        "a8631f01-318a-4da2-80a9-9075c7524463",
    ),
    (
        2,
        "Подчеркивание",
        "",
        "",
        false,
        "85bd789b-0047-46f9-9b2e-845907fc1b1d",
    ),
    (1, "КомандыГраницы", "Popup", "Границы", false, ""),
    (
        2,
        "ГраницаСлева",
        "",
        "",
        false,
        "635136cc-3a47-43d1-8893-d7d536bf37c4",
    ),
    (
        2,
        "ГраницаСверху",
        "",
        "",
        false,
        "81be7ad1-a93f-4936-92d0-d59c10213f28",
    ),
    (
        2,
        "ГраницаСправа",
        "",
        "",
        false,
        "e05dddd1-40ad-44a2-8ae7-0a551f0b1809",
    ),
    (
        2,
        "ГраницаСнизу",
        "",
        "",
        false,
        "5ff37d88-ba18-428c-bf49-9ccde4c46268",
    ),
    (
        2,
        "ГраницаВезде",
        "",
        "",
        false,
        "4efdcc95-9f24-4652-a5ed-febfaa51f135",
    ),
    (
        2,
        "ГраницаВокруг",
        "",
        "",
        false,
        "05183b65-aa1f-401c-ac34-d99a6ff4ff60",
    ),
    (
        2,
        "ГраницаВнутри",
        "",
        "",
        false,
        "c4713141-07d1-411f-8804-172d4b8c4f01",
    ),
    (
        2,
        "ТолстаяГраницаВокруг",
        "",
        "",
        false,
        "08872d94-c57a-470f-a050-0d4d81765df2",
    ),
    (
        2,
        "ТолстаяГраницаСверху",
        "",
        "",
        false,
        "a01654df-d7f1-4ec5-8b03-258d953de2e7",
    ),
    (
        2,
        "ТолстаяГраницаСнизу",
        "",
        "",
        false,
        "65ee8b9b-8a0a-4de8-9a71-3a7a8c43c4ba",
    ),
    (
        2,
        "НетГраницы",
        "",
        "",
        false,
        "1177792e-7da2-4755-81a9-997f2d0e3dce",
    ),
    (
        1,
        "ЦветТекста",
        "",
        "",
        false,
        "71007f7d-1995-44aa-9125-9926e70a35b5",
    ),
    (
        1,
        "ЦветФона",
        "",
        "",
        false,
        "17724105-6e59-4d52-8a42-cf0fb4838037",
    ),
    (
        1,
        "ЦветГраницы",
        "",
        "",
        false,
        "c1c95e8a-37b4-477c-9df1-7bc0fdbc1bd3",
    ),
    (
        1,
        "КомандыВыравнивание",
        "ButtonGroup",
        "Выравнивание",
        true,
        "",
    ),
    (
        2,
        "ВыровнятьВлево",
        "",
        "",
        false,
        "87ecfbdd-8e2b-4ba2-a315-0897020f382f",
    ),
    (
        2,
        "ВыровнятьПоЦентру",
        "",
        "",
        false,
        "ab0ebc39-68ee-4034-b2f4-43eee55bd651",
    ),
    (
        2,
        "ВыровнятьВправо",
        "",
        "",
        false,
        "e428af27-c4f7-4577-b80e-95a79f94322d",
    ),
    (
        2,
        "ВыровнятьПоШирине",
        "",
        "",
        false,
        "56ae90b6-588f-406e-919c-cc5cc7f86297",
    ),
    (0, "КомандыГруппы", "Popup", "Группы", false, ""),
    (
        1,
        "ОбъединитьВГруппу",
        "",
        "",
        false,
        "4402cb7a-f68e-44cd-9478-52a695b18a25",
    ),
    (
        1,
        "ИсключитьИзГруппы",
        "",
        "",
        false,
        "69333d9f-28d1-446b-bd9a-cf8f85cf1704",
    ),
    (0, "КомандыИмена", "Popup", "Имена", false, ""),
    (
        1,
        "Имена",
        "",
        "",
        false,
        "feb51db7-bc1f-4b9f-a6e6-db24d5f812ab",
    ),
    (
        1,
        "ОтображатьИменаСтрокИКолонок",
        "",
        "",
        false,
        "08fdfb5b-192a-41a9-b57a-9781cd3ef7b6",
    ),
    (
        1,
        "ОтображатьИменаЯчеек",
        "",
        "",
        false,
        "0c66c888-7512-402c-941d-96bec0e5749a",
    ),
    (
        1,
        "НазначитьИмя",
        "",
        "",
        false,
        "5ce7de77-4796-41a0-beb3-7dc420053639",
    ),
    (
        1,
        "УбратьИмя",
        "",
        "",
        false,
        "adc3d2d0-4d84-4038-a453-ab5d693a60bd",
    ),
    (
        0,
        "КомандыНастройкиПечати",
        "Popup",
        "Настройки печати",
        false,
        "",
    ),
    (
        1,
        "Колонтитулы",
        "",
        "",
        false,
        "2da58c85-ae4d-403f-b0e2-c50027a5467f",
    ),
    (
        1,
        "УстановитьОбластьПечати",
        "",
        "",
        false,
        "6728e5c7-8f67-4b0d-bd6f-90b728218fe3",
    ),
    (
        1,
        "УдалитьОбластьПечати",
        "",
        "",
        false,
        "41f3fbde-476a-4984-bd12-b32e990af811",
    ),
    (
        1,
        "ПовторятьНаКаждомЛисте",
        "",
        "",
        false,
        "c50fd6b2-51a1-47e0-8cd3-84b16823287c",
    ),
    (
        1,
        "УдалитьПовторение",
        "",
        "",
        false,
        "0e8c7cb4-f146-4208-af36-b3f8c7d71b66",
    ),
    (
        1,
        "ВставитьРазрывСтраницы",
        "",
        "",
        false,
        "952af05e-0771-4c26-adb6-a3418a262e4a",
    ),
    (
        1,
        "УдалитьРазрывСтраницы",
        "",
        "",
        false,
        "3a7ef674-f589-4734-9b22-954ea64dc79f",
    ),
    (0, "КомандыРисунки", "Popup", "Рисунки", false, ""),
    (
        1,
        "Картинка",
        "",
        "",
        false,
        "a97ea34e-7af2-412c-aa9d-b3393b1914ac",
    ),
    (
        1,
        "Текст",
        "",
        "",
        false,
        "80455469-5f1c-4817-a992-756dfee9138f",
    ),
    (
        1,
        "Прямоугольник",
        "",
        "",
        false,
        "852f0fba-4338-4c43-a2da-851fcffd07bb",
    ),
    (
        1,
        "Прямая",
        "",
        "",
        false,
        "c9b9e671-7c9b-44b5-97e9-dd1ee51a1bfd",
    ),
    (
        1,
        "Эллипс",
        "",
        "",
        false,
        "93d90e38-02a4-42f8-828a-2798f51c4500",
    ),
    (
        1,
        "Сгруппировать",
        "",
        "",
        false,
        "e406e2a0-f06b-4402-b8c3-9017c95df44c",
    ),
    (
        1,
        "Разгруппировать",
        "",
        "",
        false,
        "88a56d46-abff-4925-91a2-6592a4664912",
    ),
    (
        0,
        "КомандыВыравниваниеРисунков",
        "Popup",
        "Выравнивание",
        false,
        "",
    ),
    (
        1,
        "ВыровнятьРисунокВлево",
        "",
        "",
        false,
        "ee0aab77-fd5f-4594-9c5e-e989a953642f",
    ),
    (
        1,
        "ВыровнятьРисунокПоЦентру",
        "",
        "",
        false,
        "f2b6b156-d929-4be2-af5b-9c9b792524bb",
    ),
    (
        1,
        "ВыровнятьРисунокВправо",
        "",
        "",
        false,
        "80a0b41c-24df-40e4-8269-683fb557214d",
    ),
    (
        1,
        "ВыровнятьРисунокВверх",
        "",
        "",
        false,
        "f9395bfa-9301-4cec-8c1e-e2b62fb3abd6",
    ),
    (
        1,
        "ВыровнятьРисунокПоСередине",
        "",
        "",
        false,
        "719daaab-c2d0-473d-b373-faf18ebe7d9d",
    ),
    (
        1,
        "ВыровнятьРисунокВниз",
        "",
        "",
        false,
        "9f71febd-8c22-4471-8410-31f455bb3c57",
    ),
    (0, "КомандыРазмер", "Popup", "Размер", false, ""),
    (
        1,
        "ОдинаковаяШиринаРисунков",
        "",
        "",
        false,
        "5ccf1fce-3fab-4fb6-ac04-a9b2cf689cee",
    ),
    (
        1,
        "ОдинаковаяВысотаРисунков",
        "",
        "",
        false,
        "f5773ab5-4036-49ca-8286-7a4ea2c354d7",
    ),
    (
        1,
        "ОдинаковыйРазмерРисунков",
        "",
        "",
        false,
        "fd523437-4160-4a52-a70b-9166c7eebcf0",
    ),
    (0, "КомандыРаспределить", "Popup", "Распределить", false, ""),
    (
        1,
        "РаспределитьПоВертикалиРисунки",
        "",
        "",
        false,
        "7f3f496d-506c-4239-98fb-58e1ea6ba54a",
    ),
    (
        1,
        "РаспределитьПоГоризонталиРисунки",
        "",
        "",
        false,
        "60abcc40-dc62-4d03-833b-7b8ab8232d2c",
    ),
    (0, "КомандыПорядок", "Popup", "Порядок", false, ""),
    (
        1,
        "ПереместитьВпередРисунок",
        "",
        "",
        false,
        "49a22a23-d2cf-4f84-97ae-66f94f863145",
    ),
    (
        1,
        "ПереместитьНазадРисунок",
        "",
        "",
        false,
        "7e79f8d3-6cab-49d5-aac0-43f5056ed958",
    ),
    (
        1,
        "ПереместитьНаПереднийПланРисунок",
        "",
        "",
        false,
        "b383fa5a-2324-4e7e-a166-aabb5d64aea3",
    ),
    (
        1,
        "ПереместитьНаЗаднийПланРисунок",
        "",
        "",
        false,
        "14bd1c58-da9d-41db-a515-75f8b39fdc52",
    ),
    (0, "КомандыПримечания", "Popup", "Примечания", false, ""),
    (
        1,
        "ВставитьПримечание",
        "",
        "",
        false,
        "ed6630f2-c296-43dd-b408-d370513fcebc",
    ),
    (
        1,
        "УдалитьПримечание",
        "",
        "",
        false,
        "531b9a9b-e4b3-4fe2-9562-1ff678c6d73d",
    ),
    (
        1,
        "ПредыдущееПримечание",
        "",
        "",
        false,
        "e1ae173a-22c3-4909-a72c-5454b64c6446",
    ),
    (
        1,
        "СледующееПримечание",
        "",
        "",
        false,
        "3e15759b-551a-46c4-8d24-8d6df22a1a64",
    ),
    (0, "КомандыЯчейки", "Popup", "Ячейки", false, ""),
    (
        1,
        "ПерейтиКЯчейке",
        "",
        "",
        false,
        "25d773e7-9961-49fc-a9c8-527079090143",
    ),
    (
        1,
        "КомандыОбъединение",
        "ButtonGroup",
        "Объединение",
        false,
        "",
    ),
    (
        2,
        "Объединить",
        "",
        "",
        false,
        "f4df676f-eefb-48bd-9117-83ee6c207cb5",
    ),
    (1, "КомандыВставить", "ButtonGroup", "Вставить", false, ""),
    (
        2,
        "Раздвинуть",
        "",
        "",
        false,
        "e5c3a5a6-695d-41bf-9c88-4367fd2a2a6e",
    ),
    (
        2,
        "РазбитьЯчейку",
        "",
        "",
        false,
        "02bdf755-7bc7-4e41-a199-f65cef10e6bc",
    ),
    (
        1,
        "КомандыВставкаСтрок",
        "ButtonGroup",
        "Вставка строк",
        false,
        "",
    ),
    (
        2,
        "ВставитьСтрокиСверху",
        "",
        "",
        false,
        "4ecc8cf1-2a26-446f-9fb6-93db4ffee068",
    ),
    (
        2,
        "ВставитьСтрокиСнизу",
        "",
        "",
        false,
        "1d6dbce7-a813-437b-89b8-450319ed13bd",
    ),
    (
        2,
        "УдалитьСтроки",
        "",
        "",
        false,
        "7b63d2c2-5b6b-472e-8f6c-7438d952be73",
    ),
    (
        1,
        "КомандыВставкаКолонок",
        "ButtonGroup",
        "Вставка колонок",
        false,
        "",
    ),
    (
        2,
        "ВставитьКолонкиСлева",
        "",
        "",
        false,
        "468dca2b-17be-4657-bae8-64b94fcf6187",
    ),
    (
        2,
        "ВставитьКолонкиСправа",
        "",
        "",
        false,
        "0a2d962b-5178-4fce-983b-19068b919f41",
    ),
    (
        2,
        "УдалитьКолонки",
        "",
        "",
        false,
        "202efa3a-32e6-482c-8bc9-1a596bdd57f4",
    ),
    (1, "КомандыОчистка", "ButtonGroup", "Очистка", false, ""),
    (
        2,
        "ОчиститьВсе",
        "",
        "",
        false,
        "59e67a77-8141-42cf-b062-7cb92e210b6d",
    ),
    (
        2,
        "ОчиститьСодержимое",
        "",
        "",
        false,
        "7eae9c22-db31-4f27-a56a-b4dd62d21a2c",
    ),
    (
        1,
        "КомандыОтобразитьСкрытьЯчейки",
        "ButtonGroup",
        "Скрытие/отображение ячеек",
        false,
        "",
    ),
    (
        2,
        "Скрыть",
        "",
        "",
        false,
        "b573b54a-ce87-4078-bd21-4f06709157c6",
    ),
    (
        2,
        "Отобразить",
        "",
        "",
        false,
        "1b680da5-a5ca-4ea7-8db9-df079de39b61",
    ),
    (1, "КомандыРазмеры", "ButtonGroup", "Размеры", false, ""),
    (
        2,
        "ВысотаСтрок",
        "",
        "",
        false,
        "17b9f6bb-74b3-439d-b719-eb236b2fe001",
    ),
    (
        2,
        "ШиринаКолонок",
        "",
        "",
        false,
        "97407339-2c9f-400b-bd5b-3d97b6d00c21",
    ),
    (
        0,
        "КомандыПрочееОткат",
        "ButtonGroup",
        "Прочее: откат",
        false,
        "",
    ),
    (
        1,
        "Отменить",
        "",
        "",
        false,
        "f5814962-2bef-43dd-b633-a193d4b0970e",
    ),
    (
        1,
        "Вернуть",
        "",
        "",
        false,
        "6f1ea963-0807-4de8-b544-b5666f500b05",
    ),
    (
        0,
        "КомандыПрочееБуферОбмена",
        "ButtonGroup",
        "Прочее: буфер обмена",
        false,
        "",
    ),
    (
        1,
        "КопироватьВБуферОбмена",
        "",
        "",
        false,
        "1ba33890-92e9-42a3-95bd-a5c783f46d55",
    ),
    (
        1,
        "ВставитьИзБуфераОбмена",
        "",
        "",
        false,
        "edf14e37-e755-4d1c-970c-48ed776e3a0e",
    ),
    (
        1,
        "НайтиВезде",
        "",
        "",
        false,
        "ff533ae0-46a9-4e1d-aa3a-6dffa27e076b",
    ),
    (
        0,
        "КомандыПрочееСвойства",
        "ButtonGroup",
        "Прочее: свойства",
        false,
        "",
    ),
    (
        1,
        "Свойства",
        "",
        "",
        false,
        "be8800c3-8ccf-444a-bbf0-8f3078ff0ded",
    ),
];

pub(crate) fn spreadsheet_document_bar(field: &str, field_id: i32) -> Vec<AutoItem> {
    fn place(level: &mut Vec<AutoItem>, depth: u8, item: AutoItem) {
        match depth {
            0 => level.push(item),
            _ => match level.last_mut() {
                Some(g) => place(&mut g.children, depth - 1, item),
                None => level.push(item),
            },
        }
    }
    let mut out = Vec::new();
    for (depth, name, kind, title, compact, uuid) in SPREADSHEET_DOCUMENT_BAR {
        let item = if kind.is_empty() {
            let mut b = AutoItem::button(format!("{field}{name}"), "");
            b.command = Some(format!("{field_id}:{uuid}"));
            b
        } else {
            let mut g = AutoItem::group(format!("{field}{name}"), kind, title, Vec::new());
            g.compact = *compact;
            g
        };
        place(&mut out, *depth, item);
    }
    out
}

impl AutoItem {
    pub(crate) fn button(name: String, title: &str) -> AutoItem {
        AutoItem {
            name,
            kind: "CommandBarButton",
            title: title.to_string(),
            command: None,
            param: None,
            param_type: None,
            children: Vec::new(),
            tooltip: None,
            cmd_groups: None,
            picture: None,
            picture_offset: false,
            default_button: false,
            search: false,
            untitled: false,
            hidden: false,
            invisible: false,
            compact: false,
            auto_cmds: false,
            data_path: None,
            current_data: None,
            text_menu: false,
            user_hidden: false,
            location: None,
            repres: None,
            picture_ref: None,
            own_tooltip: None,
            after_tail: false,
            degeneratable: false,
        }
    }
    pub(crate) fn group(
        name: String,
        kind: &'static str,
        title: &str,
        children: Vec<AutoItem>,
    ) -> AutoItem {
        AutoItem {
            name,
            kind,
            title: title.to_string(),
            command: None,
            param: None,
            param_type: None,
            children,
            tooltip: None,
            cmd_groups: None,
            picture: None,
            picture_offset: false,
            default_button: false,
            search: false,
            untitled: false,
            hidden: false,
            invisible: false,
            compact: false,
            auto_cmds: false,
            data_path: None,
            current_data: None,
            text_menu: false,
            user_hidden: false,
            location: None,
            repres: None,
            picture_ref: None,
            own_tooltip: None,
            after_tail: false,
            degeneratable: false,
        }
    }
    fn hidden(name: String) -> AutoItem {
        AutoItem {
            hidden: true,
            ..AutoItem::button(name, "")
        }
    }
    fn based_on_menu(mut self) -> AutoItem {
        self.tooltip = Some("Создать на основании");
        self.cmd_groups = Some(BASED_ON_GROUPS.into());
        self
    }
    fn show_in_list(mut self, id: String) -> AutoItem {
        self.command = Some(format!("0:{SHOW_IN_LIST}"));
        self.param = Some(id);
        self
    }
    pub fn is_group(&self) -> bool {
        self.kind != "CommandBarButton"
    }
}

pub(super) fn ru(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::LStr(l)) => {
            l.0.iter()
                .find(|(lang, s)| lang == "ru" && !s.is_empty())
                .map(|(_, s)| s.clone())
        }
        _ => None,
    }
}

pub(super) fn synonym(o: &MdObject) -> String {
    ru_or(&o.synonym, &o.name)
}

fn ru_or(s: &md_model::LocalString, name: &str) -> String {
    s.0.iter()
        .find(|(l, t)| l == "ru" && !t.trim().is_empty())
        .map_or_else(|| name.to_string(), |(_, t)| t.clone())
}

fn ref_type_prefix(kind: MdKind) -> Option<&'static str> {
    match kind {
        MdKind::Catalog => Some("CatalogRef"),
        MdKind::Document => Some("DocumentRef"),
        MdKind::ChartOfCharacteristicTypes => Some("ChartOfCharacteristicTypesRef"),
        MdKind::ExchangePlan => Some("ExchangePlanRef"),
        MdKind::ChartOfAccounts => Some("ChartOfAccountsRef"),
        MdKind::BusinessProcess => Some("BusinessProcessRef"),
        MdKind::Task => Some("TaskRef"),
        MdKind::ChartOfCalculationTypes => Some("ChartOfCalculationTypesRef"),
        _ => None,
    }
}

fn command_takes_ref(cfg: &Configuration, param_type: Option<&Value>, o: &MdObject) -> bool {
    let Some(word) = ref_type_prefix(o.kind) else {
        return false;
    };
    let me = bsl_prim::fold_name(&format!("{word}.{}", o.name));
    let matches_td = |td: &md_model::TypeDescription| -> bool {
        if td.types.is_empty() {
            return false;
        }
        let expanded = cfg.expand_type(td);
        expanded.types.iter().any(|r| {
            let Some(local) = r.name.fixed_local(md_model::FixedNamespace::Cfg) else {
                return false;
            };
            if r.set && (local == "AnyRef" || local == word) {
                return true;
            }
            bsl_prim::fold_name(local) == me
        })
    };
    match param_type {
        Some(Value::Type(td)) => matches_td(td),
        Some(Value::Xml(x)) => x.children.iter().any(|c| {
            let tag = c.name.rsplit(':').next().unwrap_or(&c.name);
            let set = match tag {
                "TypeSet" => true,
                "Type" => false,
                _ => return false,
            };
            let Some(text) = c.text.as_deref().map(str::trim) else {
                return false;
            };
            let local = text.split_once(':').map_or(text, |(_, l)| l);
            if set && (local == "AnyRef" || local == word) {
                return true;
            }
            if set
                && (local.starts_with("DefinedType.") || local.starts_with("Characteristic."))
                && let Some(name) = md_model::XmlTypeName::from_qname(&format!("cfg:{local}"))
            {
                let td = md_model::TypeDescription {
                    types: vec![md_model::TypeRef {
                        name,
                        set: true,
                        type_id: None,
                    }],
                    ..Default::default()
                };
                return matches_td(&td);
            }
            !set && bsl_prim::fold_name(local) == me
        }),
        _ => false,
    }
}

fn nocase_utf16(t: &str) -> Vec<u16> {
    t.chars()
        .flat_map(char::to_lowercase)
        .collect::<String>()
        .encode_utf16()
        .collect()
}

#[derive(Clone)]
struct ParamCmd {
    cmd_ref: String,
    comp_id: String,
    item: AutoItem,
}

fn param_commands(
    cfg: &Configuration,
    o: &MdObject,
    prefix: &str,
    group_key: &str,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
) -> Vec<ParamCmd> {
    if ref_type_prefix(o.kind).is_none() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for x in &cfg.objects {
        if x.kind == MdKind::CommonCommand {
            if cmd_denied.contains(&x.id)
                || !matches!(x.prop("Group"), Some(Value::Text(g)) if g == group_key)
                || !command_takes_ref(cfg, x.prop("CommandParameterType"), o)
            {
                continue;
            }
            out.push(ParamCmd {
                cmd_ref: format!("CommonCommand.{}", x.name),
                comp_id: format!("0:{}", x.id),
                item: AutoItem::button(
                    format!("{prefix}ОбщаяКоманда{}", x.name),
                    &ru_or(&x.synonym, &x.name),
                ),
            });
            continue;
        }
        let kind_ru = kind_word(x);
        if kind_ru.is_empty() {
            continue;
        }
        for c in &x.children {
            if c.tag != md_model::ChildTag::Command
                || cmd_denied.contains(&c.id)
                || !matches!(c.prop("Group"), Some(Value::Text(g)) if g == group_key)
                || !command_takes_ref(cfg, c.prop("CommandParameterType"), o)
            {
                continue;
            }
            out.push(ParamCmd {
                cmd_ref: format!("{}.{}.Command.{}", x.kind.as_str(), x.name, c.name),
                comp_id: format!("0:{}", c.id),
                item: AutoItem::button(
                    format!("{prefix}{kind_ru}{}{}", x.name, c.name),
                    &ru_or(&c.synonym, &c.name),
                ),
            });
        }
    }
    out.sort_by_cached_key(|c| (nocase_utf16(&c.item.title), c.comp_id.clone()));
    out
}

pub(crate) fn navigation_goto_commands(
    cfg: &Configuration,
    o: &MdObject,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    entries: &[AddedCommand],
) -> Vec<(String, String, String, AutoItem)> {
    param_commands(cfg, o, "", GO_TO, cmd_denied)
        .into_iter()
        .filter(|c| {
            auto_entry_group(entries, &c.cmd_ref).is_none_or(|g| g.is_empty() || g == GO_TO)
        })
        .chain(
            navigation_pool(cfg, o, GO_TO, cmd_denied, entries)
                .into_iter()
                .filter(|c| auto_entry_group(entries, &c.cmd_ref) == Some(GO_TO)),
        )
        .map(|c| {
            let mut item = c.item;
            item.name.push_str("Navigator");
            (c.cmd_ref, item.title.clone(), c.comp_id, item)
        })
        .collect()
}

pub(crate) fn goto_by_entries(
    mut rest: Vec<(String, AutoItem)>,
    entries: &[AddedCommand],
) -> Vec<AutoItem> {
    let mut placed: std::collections::BTreeMap<usize, &AddedCommand> = Default::default();
    for a in entries.iter().filter(|a| a.group == GO_TO) {
        if let Some(lost) = placed.insert(a.index, a) {
            rest.retain(|(cmd_ref, _)| *cmd_ref != lost.command);
        }
    }
    let mut ordered = Vec::with_capacity(rest.len());
    for a in placed.values() {
        if let Some(at) = rest.iter().position(|(cmd_ref, _)| *cmd_ref == a.command) {
            ordered.push(rest.remove(at).1);
        }
    }
    ordered.extend(rest.into_iter().map(|(_, item)| item));
    ordered
}

const GO_TO: &str = "FormNavigationPanelGoTo";

const NAVIGATION_GROUPS: [&str; 3] = [
    "FormNavigationPanelImportant",
    GO_TO,
    "FormNavigationPanelSeeAlso",
];

fn navigation_pool(
    cfg: &Configuration,
    o: &MdObject,
    group_key: &str,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    entries: &[AddedCommand],
) -> Vec<ParamCmd> {
    if !entries.iter().any(|a| a.auto && a.group == group_key) {
        return Vec::new();
    }
    let configured = (cfg.objects.iter())
        .filter(|g| g.kind == MdKind::CommandGroup)
        .filter(
            |g| matches!(g.prop("Category"), Some(Value::Text(c)) if c == "FormNavigationPanel"),
        )
        .map(|g| format!("CommandGroup.{}", g.name));
    NAVIGATION_GROUPS
        .iter()
        .map(|g| g.to_string())
        .chain(configured)
        .filter(|g| g != group_key)
        .flat_map(|g| param_commands(cfg, o, "", &g, cmd_denied))
        .collect()
}

pub(crate) fn navigator_buttons(
    cfg: &Configuration,
    ref_obj: Option<&MdObject>,
    group_key: &str,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    entries: &[AddedCommand],
    decorate: &dyn Fn(&mut AutoItem, &str),
) -> Vec<AutoItem> {
    let Some(o) = ref_obj else {
        return Vec::new();
    };
    let pool = navigation_pool(cfg, o, group_key, cmd_denied, entries);
    let rest = param_commands(cfg, o, "", group_key, cmd_denied);
    by_form_entries(rest, &pool, entries, group_key)
        .into_iter()
        .map(|c| {
            let mut b = c.item;
            b.name.push_str("Navigator");
            b.command = Some(c.comp_id);
            b.title = String::new();
            b.auto_cmds = true;
            decorate(&mut b, &c.cmd_ref);
            b
        })
        .collect()
}

pub(crate) fn navigator_cfg_groups(
    cfg: &Configuration,
    ref_obj: Option<&MdObject>,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    entries: &[AddedCommand],
    decorate: &dyn Fn(&mut AutoItem, &str),
) -> Vec<AutoItem> {
    let mut out = Vec::new();
    for g in cfg.objects.iter().filter(|g| {
        g.kind == MdKind::CommandGroup
            && matches!(g.prop("Category"), Some(Value::Text(c)) if c == "FormNavigationPanel")
    }) {
        let key = format!("CommandGroup.{}", g.name);
        let children = navigator_buttons(cfg, ref_obj, &key, cmd_denied, entries, decorate);
        let mut menu = AutoItem::group(
            format!("{}Navigator", g.name),
            "Popup",
            &synonym(g),
            children,
        );
        menu.cmd_groups = Some(format!("0:{}", g.id).into());
        menu.picture_ref = group_picture(g);
        menu.own_tooltip = match g.prop("ToolTip") {
            Some(Value::LStr(l)) => Some(ru_or(l, "")).filter(|t| !t.is_empty()),
            _ => None,
        };
        out.push(menu);
    }
    out
}

pub(crate) fn list_command_title(o: &MdObject) -> String {
    ru(o.prop("ListPresentation"))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| synonym(o))
}

pub(crate) fn title_key(t: &str) -> Vec<u16> {
    nocase_utf16(t)
}

pub(super) fn refs(o: &MdObject, prop: &str) -> Vec<String> {
    match o.prop(prop) {
        Some(Value::RefList(l)) => l.iter().map(|r| r.name.clone()).collect(),
        _ => Vec::new(),
    }
}

fn full_name_en(o: &MdObject) -> String {
    format!("{}.{}", o.kind.as_str(), o.name)
}

fn object_name_en(o: &MdObject) -> String {
    let word = match o.kind {
        MdKind::Catalog => "Catalog",
        MdKind::Document => "Document",
        MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypes",
        MdKind::ExchangePlan => "ExchangePlan",
        MdKind::ChartOfAccounts => "ChartOfAccounts",
        MdKind::BusinessProcess => "BusinessProcess",
        MdKind::Task => "Task",
        MdKind::ChartOfCalculationTypes => "ChartOfCalculationTypes",
        _ => "",
    };
    format!("{word}.{}", o.name)
}

fn text_is(o: &MdObject, prop: &str, value: &str) -> bool {
    matches!(o.prop(prop), Some(Value::Text(t)) if t == value)
}

fn history(cfg: &Configuration, o: &MdObject) -> bool {
    if o.kind == MdKind::FilterCriterion {
        let docs: Vec<String> = refs(o, "Content")
            .iter()
            .filter_map(|r| r.split(".Attribute.").next().map(str::to_string))
            .collect();
        return cfg
            .objects
            .iter()
            .filter(|d| docs.contains(&full_name_en(d)))
            .any(|d| text_is(d, "DataHistory", "Use"));
    }
    if o.kind == MdKind::DocumentJournal {
        let docs = refs(o, "RegisteredDocuments");
        return cfg
            .objects
            .iter()
            .filter(|d| docs.contains(&full_name_en(d)))
            .any(|d| text_is(d, "DataHistory", "Use"));
    }
    text_is(o, "DataHistory", "Use")
}

fn important(
    cfg: &Configuration,
    o: &MdObject,
    rights: &super::rights::FormRights,
    added: &[AddedCommand],
) -> Vec<AutoItem> {
    by_form_entries(
        param_commands(cfg, o, "Форма", IMPORTANT_GROUP, &rights.cmd_denied),
        &form_bar_pool(cfg, o, "Форма", &rights.cmd_denied, added),
        added,
        IMPORTANT_GROUP,
    )
    .into_iter()
    .map(|c| c.item)
    .collect()
}

pub(crate) fn kind_word(o: &MdObject) -> &'static str {
    match o.kind {
        MdKind::Catalog => "Справочник",
        MdKind::Document => "Документ",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристик",
        MdKind::ExchangePlan => "ПланОбмена",
        MdKind::ChartOfAccounts => "ПланСчетов",
        MdKind::BusinessProcess => "БизнесПроцесс",
        MdKind::Task => "Задача",
        MdKind::ChartOfCalculationTypes => "ПланВидовРасчета",
        MdKind::Report => "Отчет",
        MdKind::DataProcessor => "Обработка",
        MdKind::InformationRegister => "РегистрСведений",
        MdKind::AccumulationRegister => "РегистрНакопления",
        MdKind::AccountingRegister => "РегистрБухгалтерии",
        MdKind::DocumentJournal => "ЖурналДокументов",
        MdKind::Enum => "Перечисление",
        MdKind::FilterCriterion => "КритерийОтбора",
        _ => "",
    }
}

pub(crate) fn based_on_cmd_index(kind: MdKind) -> &'static str {
    match kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes | MdKind::ChartOfAccounts => "3",
        _ => "2",
    }
}

fn based_on(
    cfg: &Configuration,
    o: &MdObject,
    prefix: &str,
    denied: &std::collections::HashSet<brace::Guid>,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    added: &[AddedCommand],
) -> AutoItem {
    let title = |x: &MdObject| {
        format!(
            "{}: создать на основании",
            ru(x.prop("ObjectPresentation")).unwrap_or_else(|| synonym(x))
        )
    };
    let mut rest: Vec<ParamCmd> = based_on_objects(cfg, o)
        .filter(|x| !denied.contains(&x.id))
        .map(|x| {
            let t = title(x);
            ParamCmd {
                cmd_ref: format!("{}.StandardCommand.CreateBasedOn", object_name_en(x)),
                comp_id: format!("{}:{}", based_on_cmd_index(x.kind), x.id),
                item: AutoItem::button(
                    format!("{prefix}{}{}СоздатьНаОсновании", kind_word(x), x.name),
                    &t,
                ),
            }
        })
        .collect();
    rest.extend(param_commands(
        cfg,
        o,
        prefix,
        "FormCommandBarCreateBasedOn",
        cmd_denied,
    ));
    let pool = form_bar_pool(cfg, o, prefix, cmd_denied, added);
    let ordered = by_form_entries(rest, &pool, added, "FormCommandBarCreateBasedOn");
    let children = ordered.into_iter().map(|c| c.item).collect();
    AutoItem::group(
        format!("{prefix}СоздатьНаОсновании"),
        "Popup",
        "Создать на основании",
        children,
    )
    .based_on_menu()
}

fn form_bar_pool(
    cfg: &Configuration,
    o: &MdObject,
    prefix: &str,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    added: &[AddedCommand],
) -> Vec<ParamCmd> {
    if !added.iter().any(|a| a.auto && !a.group.is_empty()) {
        return Vec::new();
    }
    let mut groups = vec![
        IMPORTANT_GROUP.to_string(),
        "FormCommandBarCreateBasedOn".to_string(),
    ];
    groups.extend(
        cfg.objects
            .iter()
            .filter(|g| g.kind == MdKind::CommandGroup)
            .filter(|g| matches!(g.prop("Category"), Some(Value::Text(c)) if c == "FormCommandBar"))
            .map(|g| format!("CommandGroup.{}", g.name)),
    );
    groups
        .iter()
        .flat_map(|g| param_commands(cfg, o, prefix, g, cmd_denied))
        .collect()
}

fn auto_entry_group<'a>(added: &'a [AddedCommand], cmd_ref: &str) -> Option<&'a str> {
    added
        .iter()
        .rev()
        .find(|a| a.auto && a.command == cmd_ref)
        .map(|a| a.group.as_str())
}

fn by_form_entries(
    mut rest: Vec<ParamCmd>,
    pool: &[ParamCmd],
    added: &[AddedCommand],
    group: &str,
) -> Vec<ParamCmd> {
    let mut placed: Vec<&AddedCommand> = Vec::new();
    for a in added.iter().filter(|a| a.group == group) {
        if let Some(k) = placed.iter().position(|p| p.index == a.index) {
            let lost = placed.remove(k);
            rest.retain(|c| c.cmd_ref != lost.command);
        }
        placed.push(a);
    }
    placed.sort_by_key(|a| a.index);
    let mut ordered = Vec::new();
    for a in placed {
        if let Some(at) = rest.iter().position(|c| a.command == c.cmd_ref) {
            ordered.push(rest.remove(at));
        } else if a.auto
            && let Some(c) = pool.iter().find(|c| a.command == c.cmd_ref)
            && !ordered.iter().any(|o: &ParamCmd| o.cmd_ref == c.cmd_ref)
        {
            ordered.push(c.clone());
        }
    }
    rest.retain(|c| auto_entry_group(added, &c.cmd_ref).is_none_or(|g| g.is_empty() || g == group));
    rest.sort_by_cached_key(|c| (nocase_utf16(&c.item.title), c.comp_id.clone()));
    ordered.extend(rest);
    for c in &mut ordered {
        if let Some(v) = added
            .iter()
            .filter(|a| a.command == c.cmd_ref && (a.group.is_empty() || a.group == group))
            .find_map(|a| a.visible)
        {
            c.item.user_hidden = !v;
        }
    }
    ordered
}

pub(crate) fn based_on_refs(o: &MdObject) -> Vec<String> {
    refs(o, "BasedOn")
}

fn based_on_objects<'c>(
    cfg: &'c Configuration,
    o: &MdObject,
) -> impl Iterator<Item = &'c MdObject> {
    let me: Vec<String> = if o.kind == MdKind::DocumentJournal {
        refs(o, "RegisteredDocuments")
    } else {
        vec![full_name_en(o)]
    };
    cfg.objects
        .iter()
        .filter(|x| {
            matches!(
                x.kind,
                MdKind::Document
                    | MdKind::Catalog
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ExchangePlan
                    | MdKind::ChartOfAccounts
                    | MdKind::BusinessProcess
                    | MdKind::Task
                    | MdKind::ChartOfCalculationTypes
            )
        })
        .filter(|x| !matches!(x.prop("UseStandardCommands"), Some(Value::Bool(false))))
        .filter(move |x| refs(x, "BasedOn").iter().any(|r| me.contains(r)))
}

pub(crate) fn based_on_candidates(cfg: &Configuration, o: &MdObject) -> Vec<brace::Guid> {
    based_on_objects(cfg, o).map(|x| x.id).collect()
}

pub(crate) fn based_on_target(cfg: &Configuration, form: &str, item: &str) -> Option<String> {
    let (kind, name) = form.split(".Форма.").next()?.split_once('.')?;
    let kind = appobj::model::ObjKind::from_word(kind)?.md_kind();
    let o = cfg
        .objects
        .iter()
        .find(|x| x.kind == kind && x.name == name)?;
    based_on_objects(cfg, o)
        .find(|x| format!("Форма{}{}СоздатьНаОсновании", kind_word(x), x.name) == item)
        .map(|x| format!("{}.{}", kind_word(x), x.name))
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AddedCommand {
    pub command: String,
    pub group: String,
    pub index: usize,
    pub title: String,
    pub form_id: Option<String>,
    pub auto: bool,
    pub visible: Option<bool>,
}

fn group_menus(
    cfg: &Configuration,
    owner: Option<&MdObject>,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    let p = "Форма";
    cfg.objects
        .iter()
        .filter(|g| g.kind == MdKind::CommandGroup)
        .filter(|g| matches!(g.prop("Category"), Some(Value::Text(c)) if c == "FormCommandBar"))
        .map(|g| {
            let key = format!("CommandGroup.{}", g.name);
            let mut children: Vec<AutoItem> = match owner {
                Some(o) => by_form_entries(
                    param_commands(cfg, o, p, &key, &rights.cmd_denied),
                    &form_bar_pool(cfg, o, p, &rights.cmd_denied, added),
                    added,
                    &key,
                )
                .into_iter()
                .map(|c| c.item)
                .collect(),
                None => Vec::new(),
            };
            let mut own: Vec<&AddedCommand> =
                added.iter().filter(|a| a.group == key && !a.auto).collect();
            own.sort_by_key(|a| a.index);
            for a in own {
                let Some(name) = a.command.strip_prefix("Form.Command.") else {
                    continue;
                };
                if rights.is_form_cmd_denied(name) {
                    continue;
                }
                let at = a.index.min(children.len());
                let mut b = AutoItem::button(format!("{p}{name}"), &a.title);
                if let Some(id) = &a.form_id {
                    b.command = Some(format!("{id}:{}", super::elements::COMMAND_CLASS));
                    b.auto_cmds = true;
                }
                children.insert(at, b);
            }
            let mut menu =
                AutoItem::group(format!("{p}{}", g.name), "Popup", &synonym(g), children);
            menu.cmd_groups = Some(format!("0:{}", g.id).into());
            menu.picture_ref = group_picture(g);
            menu.own_tooltip = match g.prop("ToolTip") {
                Some(Value::LStr(l)) => Some(ru_or(l, "")).filter(|t| !t.is_empty()),
                _ => None,
            };
            menu
        })
        .collect()
}

pub(crate) fn object_form_bar(
    cfg: &Configuration,
    o: &MdObject,
    own: bool,
    added: &[AddedCommand],
    main: Option<&str>,
    folder: bool,
    rights: &super::rights::FormRights,
) -> Option<Vec<AutoItem>> {
    let p = "Форма";
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    let mut out = Vec::new();
    match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes | MdKind::ChartOfAccounts => {
            out.push(AutoItem {
                default_button: true,
                ..b("ЗаписатьИЗакрыть", "Записать и закрыть")
            });
            out.extend([
                b("Записать", "Записать"),
                b("Перечитать", "Перечитать"),
                b("Скопировать", "Скопировать"),
                b(
                    "УстановитьПометкуУдаления",
                    "Пометить на удаление / Снять пометку",
                ),
                b("Удалить", "Удалить"),
                b("ПоказатьВСписке", "Показать в списке"),
            ]);
        }
        MdKind::Document => {
            let posted = matches!(o.prop("Posting"), Some(Value::Text(t)) if t == "Allow");
            let close = if posted {
                b("ПровестиИЗакрыть", "Провести и закрыть")
            } else {
                b("ЗаписатьИЗакрыть", "Записать и закрыть")
            };
            out.push(AutoItem {
                default_button: true,
                ..close
            });
            out.extend([
                b("Записать", "Записать"),
                b("Перечитать", "Перечитать"),
                b("Скопировать", "Скопировать"),
                b(
                    "УстановитьПометкуУдаления",
                    "Пометить на удаление / Снять пометку",
                ),
                b("Удалить", "Удалить"),
            ]);
            let posting = if posted {
                vec![
                    b("Провести", "Провести"),
                    b("ОтменаПроведения", "Отменить проведение"),
                ]
            } else {
                Vec::new()
            };
            out.push(AutoItem::group(
                format!("{p}Проведение"),
                "ButtonGroup",
                "Проведение",
                posting,
            ));
            let me = full_name_en(o);
            let journals: Vec<AutoItem> = cfg
                .objects
                .iter()
                .filter(|x| x.kind == MdKind::DocumentJournal)
                .filter(|j| refs(j, "RegisteredDocuments").iter().any(|r| r == &me))
                .map(|j| {
                    let title = ru(j.prop("ListPresentation")).unwrap_or_else(|| synonym(j));
                    b(&format!("ПоказатьВСписке{}", j.name), &title).show_in_list(j.id.to_string())
                })
                .collect();
            let own_title = if journals.is_empty() {
                "Показать в списке".to_string()
            } else {
                ru(o.prop("ListPresentation")).unwrap_or_else(|| synonym(o))
            };
            let own = b(&format!("ПоказатьВСписке{}", o.name), &own_title);
            let own = if journals.is_empty() {
                AutoItem {
                    command: Some(format!("0:{SHOW_IN_LIST}")),
                    ..own
                }
            } else {
                own.show_in_list(o.id.to_string())
            };
            let mut lists = vec![own];
            lists.extend(journals);
            out.push(AutoItem {
                picture: Some("v8res://mngcore/_gridArrowNext.zip"),
                degeneratable: true,
                ..AutoItem::group(
                    format!("{p}ПоказатьВСписке"),
                    "Popup",
                    "Показать в списке",
                    lists,
                )
            });
        }
        MdKind::InformationRegister => {
            out.push(AutoItem {
                default_button: true,
                ..b("ЗаписатьИЗакрыть", "Записать и закрыть")
            });
            out.extend([
                b("Записать", "Записать"),
                b("Скопировать", "Скопировать"),
                b("Перечитать", "Перечитать"),
                b("Удалить", "Удалить"),
            ]);
        }
        _ => return None,
    }
    for a in &mut out {
        let denied = rights.object_denied.iter().any(|c| {
            a.name
                == match *c {
                    "Copy" => "ФормаСкопировать",
                    "SetDeletionMark" => "ФормаУстановитьПометкуУдаления",
                    "Delete" => "ФормаУдалить",
                    _ => return false,
                }
        });
        if denied {
            *a = AutoItem::hidden(std::mem::take(&mut a.name));
        }
    }
    if history(cfg, o) {
        out.push(b("ИсторияИзменений", "История изменений"));
    } else if matches!(
        o.kind,
        MdKind::Catalog
            | MdKind::ChartOfCharacteristicTypes
            | MdKind::ChartOfAccounts
            | MdKind::Document
    ) {
        out.push(AutoItem::hidden(format!("{p}ИсторияИзменений")));
    }
    let mut important = important(cfg, o, rights, added);
    important.extend(common_important(cfg, added, rights));
    out.extend(menus_and_tail(
        important,
        based_on(
            cfg,
            o,
            "Форма",
            &rights.based_on_denied,
            &rights.cmd_denied,
            added,
        ),
        group_menus(cfg, Some(o), added, rights),
        own,
    ));
    commands(&mut out, Main::Object);
    if let Some(main) = main {
        let path = format!("{main}.Ссылка");
        object_commands(&mut out, cfg, o, "Форма", &|a| {
            a.data_path = Some(path.clone())
        });
    }
    if folder {
        fn prune(items: &mut Vec<AutoItem>, based: &str) {
            items.retain(|a| a.is_group() || a.data_path.is_none());
            for a in items.iter_mut() {
                if a.name == based {
                    a.children.clear();
                }
                prune(&mut a.children, based);
            }
        }
        prune(&mut out, &format!("{p}СоздатьНаОсновании"));
    }
    Some(out)
}

fn object_commands(
    items: &mut [AutoItem],
    cfg: &Configuration,
    o: &MdObject,
    prefix: &str,
    param: &dyn Fn(&mut AutoItem),
) {
    let has_ref = ref_type_prefix(o.kind).is_some();
    if !has_ref && o.kind != MdKind::DocumentJournal {
        return;
    }
    let mut ids: Vec<(String, String)> = Vec::new();
    if has_ref {
        for x in &cfg.objects {
            if x.kind == MdKind::CommonCommand {
                if command_takes_ref(cfg, x.prop("CommandParameterType"), o) {
                    ids.push((
                        format!("{prefix}ОбщаяКоманда{}", x.name),
                        format!("0:{}", x.id),
                    ));
                }
                continue;
            }
            let kind_ru = kind_word(x);
            if kind_ru.is_empty() {
                continue;
            }
            for c in x
                .children
                .iter()
                .filter(|c| c.tag == md_model::ChildTag::Command)
            {
                if command_takes_ref(cfg, c.prop("CommandParameterType"), o) {
                    ids.push((
                        format!("{prefix}{kind_ru}{}{}", x.name, c.name),
                        format!("0:{}", c.id),
                    ));
                }
            }
        }
    }
    for x in based_on_objects(cfg, o) {
        ids.push((
            format!("{prefix}{}{}СоздатьНаОсновании", kind_word(x), x.name),
            format!("{}:{}", based_on_cmd_index(x.kind), x.id),
        ));
    }
    fn walk(items: &mut [AutoItem], ids: &[(String, String)], param: &dyn Fn(&mut AutoItem)) {
        for a in items {
            if a.is_group() {
                walk(&mut a.children, ids, param);
                continue;
            }
            if a.command.is_some() {
                continue;
            }
            if let Some((_, command)) = ids.iter().find(|(n, _)| *n == a.name) {
                a.command = Some(command.clone());
                a.auto_cmds = true;
                param(a);
            }
        }
    }
    walk(items, &ids, param);
}

pub(crate) const IMPORTANT_GROUP: &str = "FormCommandBarImportant";

pub(crate) const COMMON_COMMAND: &str = "CommonCommand.";

fn common_important(
    cfg: &Configuration,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    let mut own: Vec<&AddedCommand> = added
        .iter()
        .filter(|a| a.group == IMPORTANT_GROUP && a.command.starts_with(COMMON_COMMAND) && !a.auto)
        .collect();
    own.sort_by_key(|a| a.index);
    own.iter()
        .filter_map(|a| a.command.strip_prefix(COMMON_COMMAND))
        .filter_map(|name| {
            let obj = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::CommonCommand && o.name == name);
            if obj.is_some_and(|o| rights.is_cmd_denied(o.id)) {
                return None;
            }
            let id = obj.map(|o| o.id.to_string());
            Some(AutoItem {
                command: id.map(|id| format!("0:{id}")),
                auto_cmds: true,
                ..AutoItem::button(format!("ФормаОбщаяКоманда{name}"), "")
            })
        })
        .collect()
}

pub(crate) fn free_list_form_bar(
    cfg: &Configuration,
    own: bool,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    let p = "Форма";
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    let mut out = vec![b("Обновить", "Обновить")];
    out.extend(search(p));
    out.push(settings(p));
    out.push(b("ВывестиСписок", "Вывести список..."));
    out.extend(menus_and_tail(
        Vec::new(),
        empty_based_on(),
        group_menus(cfg, None, added, rights),
        own,
    ));
    commands(&mut out, Main::List);
    out
}

fn search(p: &str) -> [AutoItem; 3] {
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    [
        b("ПоискПоТекущемуЗначению", "Найти по текущему значению"),
        b("Найти", "Расширенный поиск"),
        b("ОтменитьПоиск", "Отменить поиск"),
    ]
}

fn settings(p: &str) -> AutoItem {
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    AutoItem::group(
        format!("{p}Настройки"),
        "ButtonGroup",
        "Настройки",
        vec![
            b("НастройкаСписка", "Настроить список..."),
            b(
                "ЗагрузитьНастройкиДинамическогоСписка",
                "Выбрать настройки...",
            ),
            b(
                "СохранитьНастройкиДинамическогоСписка",
                "Сохранить настройки...",
            ),
            b(
                "СтандартныеНастройкиДинамическогоСписка",
                "Установить стандартные настройки",
            ),
        ],
    )
}

fn empty_based_on() -> AutoItem {
    AutoItem::group(
        "ФормаСоздатьНаОсновании".to_string(),
        "Popup",
        "Создать на основании",
        Vec::new(),
    )
    .based_on_menu()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn is_ordinary_run_mode(cfg: &Configuration) -> bool {
    matches!(
        cfg.props
            .iter()
            .find(|p| p.name == "DefaultRunMode")
            .map(|p| &p.value),
        Some(Value::Text(t)) if t != "ManagedApplication"
    )
}

pub(crate) fn has_managed_form_prop(cfg: &Configuration, o: &MdObject, props: &[&str]) -> bool {
    props.iter().any(|prop| {
        let Some(Value::Ref(r)) = o.prop(prop) else {
            return false;
        };
        if r.id.is_none() && r.name.is_empty() {
            return false;
        }
        let sub =
            r.id.and_then(|id| {
                o.forms
                    .iter()
                    .find(|c| c.kind == md_model::SubKind::Form && c.id == id)
            })
            .or_else(|| {
                let tail = r.name.rsplit('.').next().unwrap_or(&r.name);
                (!tail.is_empty() && !r.name.starts_with("CommonForm.")).then(|| {
                    o.forms
                        .iter()
                        .find(|c| c.kind == md_model::SubKind::Form && c.name == tail)
                })?
            });
        if let Some(f) = sub {
            return !super::query::is_ordinary_sub_form(f);
        }
        let common =
            r.id.and_then(|id| {
                cfg.objects
                    .iter()
                    .find(|c| c.kind == MdKind::CommonForm && c.id == id)
            })
            .or_else(|| {
                let name = r.name.strip_prefix("CommonForm.")?;
                cfg.objects
                    .iter()
                    .find(|c| c.kind == MdKind::CommonForm && c.name == name)
            });
        common.is_some_and(|c| !super::query::is_ordinary_common_form(c))
    })
}

pub(crate) fn autoform_create_caps(
    cfg: &Configuration,
    o: &MdObject,
    autoform: bool,
    folders: bool,
) -> (bool, bool, bool) {
    if !autoform || !is_ordinary_run_mode(cfg) {
        return (true, folders, true);
    }
    let can_item = match o.kind {
        MdKind::Catalog
        | MdKind::ChartOfCharacteristicTypes
        | MdKind::Document
        | MdKind::ChartOfAccounts
        | MdKind::ChartOfCalculationTypes
        | MdKind::BusinessProcess
        | MdKind::Task
        | MdKind::ExchangePlan => {
            has_managed_form_prop(cfg, o, &["DefaultObjectForm", "AuxiliaryObjectForm"])
        }
        MdKind::InformationRegister => {
            has_managed_form_prop(cfg, o, &["DefaultRecordForm", "AuxiliaryRecordForm"])
        }
        MdKind::DocumentJournal => {
            let docs = refs(o, "RegisteredDocuments");
            journal_documents_by_name(cfg, &docs).into_iter().any(|d| {
                has_managed_form_prop(cfg, d, &["DefaultObjectForm", "AuxiliaryObjectForm"])
            })
        }
        _ => true,
    };
    let can_folder =
        if folders && matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCharacteristicTypes) {
            has_managed_form_prop(cfg, o, &["DefaultFolderForm", "AuxiliaryFolderForm"])
        } else {
            false
        };
    let can_copy = can_item || can_folder;
    (can_item, can_folder, can_copy)
}

#[allow(
    clippy::too_many_arguments,
    reason = "list form bar needs configuration, object, form mode, table and rights"
)]
pub(crate) fn list_form_bar(
    cfg: &Configuration,
    o: &MdObject,
    choice: bool,
    own: bool,
    added: &[AddedCommand],
    table: Option<(&str, i32)>,
    choose_folders: bool,
    rights: &super::rights::FormRights,
) -> Option<Vec<AutoItem>> {
    let p = "Форма";
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    let chart = o.kind == MdKind::ChartOfCharacteristicTypes;
    let coa = o.kind == MdKind::ChartOfAccounts;
    let catalog = o.kind == MdKind::Catalog || chart;
    let hierarchical =
        coa || (catalog && matches!(o.prop("Hierarchical"), Some(Value::Bool(true))));
    let folders = !coa && hierarchical && !text_is(o, "HierarchyType", "HierarchyOfItems");
    let (editable, marked, dated, posting) = match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes | MdKind::ChartOfAccounts => {
            (true, true, false, false)
        }
        MdKind::Document => (true, true, true, text_is(o, "Posting", "Allow")),
        MdKind::DocumentJournal => (true, true, true, true),
        MdKind::InformationRegister if text_is(o, "WriteMode", "RecorderSubordinate") => {
            return None;
        }
        MdKind::InformationRegister => (
            true,
            false,
            !text_is(o, "InformationRegisterPeriodicity", "Nonperiodical"),
            false,
        ),
        MdKind::AccumulationRegister | MdKind::AccountingRegister => (false, false, true, false),
        MdKind::Task => (true, true, true, false),
        MdKind::FilterCriterion => (false, false, false, false),
        _ => return None,
    };
    let mut out = Vec::new();
    if choice {
        out.push(AutoItem {
            default_button: true,
            ..b("Выбрать", "Выбрать")
        });
    }
    if editable {
        let (can_item, can_folder, can_copy) = autoform_create_caps(cfg, o, !own, folders);
        if can_item {
            let docs = refs(o, "RegisteredDocuments");
            if o.kind == MdKind::DocumentJournal && docs.len() > 1 {
                let mut jdocs = journal_documents_by_name(cfg, &docs);
                if !own && is_ordinary_run_mode(cfg) {
                    jdocs.retain(|d| {
                        has_managed_form_prop(cfg, d, &["DefaultObjectForm", "AuxiliaryObjectForm"])
                    });
                }
                let children = jdocs
                    .into_iter()
                    .map(|d| AutoItem {
                        command: Some(format!("0:{FORM_CREATE_BY_PARAM}")),
                        param_type: Some(format!("cfg:DocumentRef.{}", d.name)),
                        ..b(&format!("СоздатьПоПараметру{}", d.name), &synonym(d))
                    })
                    .collect();
                out.push(AutoItem {
                    picture: Some("v8res://core/_plus.zip"),
                    degeneratable: true,
                    text_menu: super::session::client_interface_variant(cfg) == "Taxi",
                    ..AutoItem::group(format!("{p}Создать"), "Popup", "Создать", children)
                });
            } else if choose_folders {
                out.push(AutoItem::hidden(format!("{p}Создать")));
            } else {
                out.push(b("Создать", "Создать"));
            }
        }
        if can_folder {
            out.push(b("СоздатьГруппу", "Создать группу"));
        }
        if can_copy {
            out.push(b("Скопировать", "Скопировать"));
        }
    }
    out.push(b("Изменить", "Изменить"));
    if marked {
        out.push(b(
            "УстановитьПометкуУдаления",
            "Пометить на удаление / Снять пометку",
        ));
    }
    if editable {
        out.push(b("Удалить", "Удалить"));
    }
    out.push(b("Обновить", "Обновить"));
    if catalog
        || coa
        || matches!(
            o.kind,
            MdKind::InformationRegister
                | MdKind::AccumulationRegister
                | MdKind::AccountingRegister
                | MdKind::Document
                | MdKind::DocumentJournal
                | MdKind::Task
                | MdKind::FilterCriterion
        )
    {
        out.push(AutoItem::hidden(format!("{p}ОбновитьСкрытая")));
    }
    if hierarchical {
        out.push(AutoItem {
            picture: Some("v8res://basic/_lineItemFolderFill.zip"),
            ..AutoItem::group(
                format!("{p}РежимПросмотра"),
                "Popup",
                "Режим просмотра",
                vec![
                    b("ИерархическийСписок", "Иерархический список"),
                    b("Список", "Список"),
                    b("Дерево", "Дерево"),
                ],
            )
        });
        out.extend([
            b("ПеренестиЭлемент", "Переместить в группу"),
            b("УровеньВниз", "Перейти на уровень ниже"),
            b("УровеньВверх", "Перейти на уровень выше"),
        ]);
    }
    if dated {
        out.push(AutoItem::group(
            format!("{p}Интервал"),
            "ButtonGroup",
            "Период данных",
            vec![b("УстановитьИнтервал", "Установить период...")],
        ));
    }
    if posting {
        out.push(AutoItem::group(
            format!("{p}Проведение"),
            "ButtonGroup",
            "Проведение",
            vec![
                b("Провести", "Провести"),
                b("ОтменаПроведения", "Отменить проведение"),
            ],
        ));
    }
    out.extend(search(p));
    if history(cfg, o) {
        out.push(b("ИсторияИзменений", "История изменений"));
    }
    out.push(b("ПолучитьНавигационнуюСсылку", "Получить ссылку..."));
    out.push(settings(p));
    out.push(b("ВывестиСписок", "Вывести список..."));
    let owner = ref_type_prefix(o.kind).is_some().then_some(o);
    out.extend(menus_and_tail(
        important(cfg, o, rights, added),
        based_on(
            cfg,
            o,
            "Форма",
            &rights.based_on_denied,
            &rights.cmd_denied,
            added,
        ),
        group_menus(cfg, owner, added, rights),
        own,
    ));
    commands(&mut out, Main::List);
    if let Some((t, id)) = table {
        object_commands(&mut out, cfg, o, "Форма", &|a| {
            a.current_data = Some((t.to_string(), id));
        });
    }
    if o.kind == MdKind::InformationRegister {
        if let Some(d) = out.iter_mut().find(|a| a.name == "ФормаУдалить") {
            d.command = Some("0:1cc781aa-f32b-4dc7-996a-6c38c3deda5c".to_string());
        }
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn list_form_bar_85(
    cfg: &Configuration,
    o: Option<&MdObject>,
    choice: bool,
    own: bool,
    added: &[AddedCommand],
    choose_folders: bool,
    explicit: &[String],
    full_global: bool,
    rights: &super::rights::FormRights,
) -> Result<Vec<AutoItem>, String> {
    let p = "Форма";
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    let has_explicit = |name: &str| explicit.iter().any(|c| c == name);
    let (editable, journal) = match o {
        None => (false, None),
        Some(o) => match o.kind {
            MdKind::Catalog
            | MdKind::ChartOfCharacteristicTypes
            | MdKind::ChartOfAccounts
            | MdKind::ChartOfCalculationTypes
            | MdKind::Document
            | MdKind::BusinessProcess
            | MdKind::Task
            | MdKind::ExchangePlan => (true, None),
            MdKind::DocumentJournal => {
                let docs = refs(o, "RegisteredDocuments");
                let count = journal_documents_by_name(cfg, &docs).len();
                match count {
                    0 => (false, None),
                    1 => (true, None),
                    _ => (true, Some(o)),
                }
            }
            MdKind::InformationRegister if !text_is(o, "WriteMode", "RecorderSubordinate") => {
                (true, None)
            }
            MdKind::InformationRegister
            | MdKind::AccumulationRegister
            | MdKind::AccountingRegister
            | MdKind::CalculationRegister
            | MdKind::FilterCriterion => (false, None),
            _ => return Err(format!("a list of {}", full_name_en(o))),
        },
    };
    let can_create = o
        .map(|o| autoform_create_caps(cfg, o, !own, false).0)
        .unwrap_or(true);
    let create = editable && can_create && !has_explicit("Create");
    let mut out = Vec::new();
    if choice && !has_explicit("Choose") {
        out.push(AutoItem {
            default_button: true,
            ..b("Выбрать", "Выбрать")
        });
    }
    if let Some(o) = journal.filter(|_| create) {
        let docs = refs(o, "RegisteredDocuments");
        let mut jdocs = journal_documents_by_name(cfg, &docs);
        if !own && is_ordinary_run_mode(cfg) {
            jdocs.retain(|d| {
                has_managed_form_prop(cfg, d, &["DefaultObjectForm", "AuxiliaryObjectForm"])
            });
        }
        let children = jdocs
            .into_iter()
            .map(|d| AutoItem {
                command: Some(format!("0:{FORM_CREATE_BY_PARAM}")),
                param_type: Some(format!("cfg:DocumentRef.{}", d.name)),
                ..b(&format!("СоздатьПоПараметру{}", d.name), &synonym(d))
            })
            .collect();
        out.push(AutoItem {
            picture: Some("v8res://core/_plus.zip"),
            degeneratable: true,
            ..AutoItem::group(format!("{p}Создать"), "Popup", "Создать", children)
        });
    } else if create {
        let create_btn = if choose_folders {
            AutoItem::hidden(format!("{p}Создать"))
        } else {
            AutoItem {
                location: Some("InCommandBar"),
                ..b("Создать", "Создать")
            }
        };
        out.push(AutoItem {
            untitled: true,
            ..AutoItem::group(
                format!("{p}ГруппаКомандТаблица"),
                "ButtonGroup",
                "",
                vec![create_btn],
            )
        });
    }
    if choice && !has_explicit("EditList") {
        out.push(AutoItem {
            untitled: true,
            ..AutoItem::group(
                format!("{p}ГруппаКомандОбновить"),
                "ButtonGroup",
                "",
                vec![b("РедактироватьСписок", "Редактировать список")],
            )
        });
    }
    let (imp, based, groups) = if full_global {
        let owner = o.filter(|o| ref_type_prefix(o.kind).is_some());
        let imp = match o {
            Some(o) => important(cfg, o, rights, added),
            None => Vec::new(),
        };
        let based = match o {
            Some(o) => based_on(
                cfg,
                o,
                p,
                &rights.based_on_denied,
                &rights.cmd_denied,
                added,
            ),
            None => empty_based_on(),
        };
        (imp, based, group_menus(cfg, owner, added, rights))
    } else {
        let mut imp_own: Vec<&AddedCommand> = added
            .iter()
            .filter(|a| a.group == IMPORTANT_GROUP && !a.auto)
            .collect();
        imp_own.sort_by_key(|a| a.index);
        let mut imp = Vec::new();
        for a in imp_own {
            let Some(name) = a.command.strip_prefix("Form.Command.") else {
                continue;
            };
            if rights.is_form_cmd_denied(name) {
                continue;
            }
            let mut item = AutoItem::button(format!("{p}{name}"), &a.title);
            if let Some(id) = &a.form_id {
                item.command = Some(format!("{id}:{}", super::elements::COMMAND_CLASS));
                item.auto_cmds = true;
            }
            imp.push(item);
        }
        (imp, empty_based_on(), group_menus(cfg, None, added, rights))
    };
    let tail_and_menus = menus_and_tail(imp, based, groups, own)
        .into_iter()
        .filter(|a| full_global || a.name != "ФормаСоздатьНаОсновании")
        .filter(|a| !(a.name == "ФормаИзменитьФорму" && has_explicit("CustomizeForm")))
        .filter(|a| !(a.name == "ФормаСправка" && has_explicit("Help")));
    out.extend(tail_and_menus);
    commands(&mut out, Main::List);
    Ok(out)
}

const EXPLICIT_STANDARD: &[(&str, &str)] = &[
    ("Create", "ФормаСоздать"),
    ("Copy", "ФормаСкопировать"),
    ("Choose", "ФормаВыбрать"),
    ("EditList", "ФормаРедактироватьСписок"),
    ("SaveValues", "ФормаСохранитьЗначения"),
    ("RestoreValues", "ФормаВосстановитьЗначения"),
    ("Help", "ФормаСправка"),
    ("CustomizeForm", "ФормаИзменитьФорму"),
    ("Cancel", "ФормаОтмена"),
    ("OK", "ФормаОК"),
];

pub(crate) fn object_bar_without_explicit(
    mut items: Vec<AutoItem>,
    explicit: &[String],
) -> Vec<AutoItem> {
    without_explicit_globals(&mut items, explicit);
    items
}

pub(crate) fn without_explicit_commands(
    items: Vec<AutoItem>,
    explicit_cmds: &[String],
) -> Vec<AutoItem> {
    if explicit_cmds.is_empty() {
        return items;
    }
    let mut out = Vec::with_capacity(items.len());
    for mut item in items {
        if item.kind.is_empty() {
            out.push(item);
            continue;
        }
        if item.kind == "CommandBarButton" {
            if item
                .command
                .as_deref()
                .is_some_and(|c| explicit_cmds.iter().any(|e| e == c))
            {
                continue;
            }
            out.push(item);
        } else if item.kind == "ButtonGroup" {
            let had_children = !item.children.is_empty();
            item.children = without_explicit_commands(item.children, explicit_cmds);
            if had_children && item.children.is_empty() {
                continue;
            }
            out.push(item);
        } else {
            out.push(item);
        }
    }
    out
}

pub(crate) fn without_explicit_globals(items: &mut Vec<AutoItem>, explicit: &[String]) {
    items.retain(|a| {
        a.is_group()
            || !a
                .command
                .as_deref()
                .is_some_and(|c| explicit.iter().any(|e| e == c))
    });
    for a in items.iter_mut() {
        without_explicit_globals(&mut a.children, explicit);
    }
}

pub(crate) fn without_global_menus(items: Vec<AutoItem>) -> Vec<AutoItem> {
    items
        .into_iter()
        .filter(|a| !a.after_tail && a.kind != "Popup")
        .collect()
}

pub(crate) fn global_form_bar(
    cfg: &Configuration,
    own: bool,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    let mut menus = vec![empty_based_on()];
    menus.extend(group_menus(cfg, None, added, rights));
    if own {
        menus.push(AutoItem::group(String::new(), "", "", Vec::new()));
    }
    menus
}

pub(crate) fn dedup_names(items: &mut [AutoItem], taken: &mut std::collections::HashSet<String>) {
    for a in items {
        if !a.name.is_empty() {
            let folded = bsl_prim::fold_name(&a.name);
            if taken.contains(&folded) {
                let base = a.name.clone();
                let mut n = 1usize;
                loop {
                    let cand = format!("{base}{n}");
                    let cf = bsl_prim::fold_name(&cand);
                    if !taken.contains(&cf) {
                        a.name = cand;
                        taken.insert(cf);
                        break;
                    }
                    n += 1;
                }
            } else {
                taken.insert(folded);
            }
        }
        dedup_names(&mut a.children, taken);
    }
}

pub(crate) fn has_default_button(items: &[AutoItem]) -> bool {
    items
        .iter()
        .any(|a| a.default_button || has_default_button(&a.children))
}

pub(crate) fn clear_default_button(items: &mut [AutoItem]) {
    for a in items {
        a.default_button = false;
        clear_default_button(&mut a.children);
    }
}

pub(crate) fn without_explicit(
    items: Vec<AutoItem>,
    explicit: &[String],
) -> Result<Vec<AutoItem>, String> {
    let mut drop = Vec::new();
    for c in explicit {
        match EXPLICIT_STANDARD.iter().find(|(n, _)| n == c) {
            Some((_, name)) => drop.push(*name),
            None => return Err(c.clone()),
        }
    }
    Ok(items
        .into_iter()
        .filter(|a| !drop.contains(&a.name.as_str()))
        .collect())
}

pub(crate) fn form_group(bar: Vec<AutoItem>, explicit: &[String]) -> Result<Vec<AutoItem>, String> {
    Ok(without_explicit(bar, explicit)?
        .into_iter()
        .map(|mut a| {
            if a.name == "ФормаНайти" {
                a.title = "Найти...".to_string();
            }
            a
        })
        .collect())
}

pub(crate) fn with_save_values(items: &mut Vec<AutoItem>, list: bool) {
    if !list {
        return;
    }
    let Some(at) = items.iter().position(|a| a.name == "ФормаИзменитьФорму")
    else {
        return;
    };
    items.splice(at..at, save_values_buttons());
}

fn save_values_buttons() -> [AutoItem; 2] {
    let b = |n: &str, t: &str, c: &str| AutoItem {
        command: Some(format!("0:{c}")),
        ..AutoItem::button(format!("Форма{n}"), t)
    };
    [
        b(
            "СохранитьЗначения",
            "Сохранить значения...",
            "239f0103-8de9-4fdf-b485-eb5531da7e51",
        ),
        b(
            "ВосстановитьЗначения",
            "Восстановить значения...",
            "71e0226e-ebb2-4e33-8745-0a94a01bbf15",
        ),
    ]
}

fn menus_and_tail(
    important: Vec<AutoItem>,
    based_on: AutoItem,
    groups: Vec<AutoItem>,
    own: bool,
) -> Vec<AutoItem> {
    let p = "Форма";
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    let tail = vec![
        b("ИзменитьФорму", "Изменить форму..."),
        b("Справка", "Справка"),
    ];
    let mut menus = important;
    menus.push(based_on);
    menus.extend(groups);
    let mut out = Vec::new();
    if own {
        out.extend(menus.into_iter().map(|mut m| {
            m.after_tail = true;
            m
        }));
        out.push(AutoItem::group(String::new(), "", "", Vec::new()));
        out.extend(tail);
    } else {
        out.extend(tail);
        out.extend(menus);
    }
    out
}

pub(crate) fn processor_form_bar(
    cfg: &Configuration,
    own: bool,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
    save_values: bool,
) -> Vec<AutoItem> {
    let mut out = menus_and_tail(
        Vec::new(),
        empty_based_on(),
        group_menus(cfg, None, added, rights),
        own,
    );
    if save_values {
        out.splice(0..0, save_values_buttons());
    }
    commands(&mut out, Main::Processor);
    out
}

type ReportCommand = (
    Option<(&'static str, &'static str)>,
    &'static str,
    &'static str,
    Option<&'static str>,
);

const IN_SUBMENU: Option<&str> = Some("InAdditionalSubmenu");
const IN_BAR: Option<&str> = Some("InCommandBar");
const IN_BAR_AND_SUBMENU: Option<&str> = Some("InCommandBarAndInAdditionalSubmenu");

const REPORT_COMMANDS: &[ReportCommand] = &[
    (
        None,
        "Сформировать",
        "0:b5e6da6b-cec4-450c-876a-6a5f0837f6cc",
        None,
    ),
    (
        Some(("Варианты", "Варианты")),
        "ИзменитьВариант",
        "0:fb9d7977-258a-440a-9b59-0a650c86f6a2",
        IN_SUBMENU,
    ),
    (
        Some(("Варианты", "Варианты")),
        "ЗагрузитьВариант",
        "0:b08b7a35-583a-4756-b814-0436ff9139c0",
        IN_BAR_AND_SUBMENU,
    ),
    (
        Some(("Варианты", "Варианты")),
        "СохранитьВариант",
        "0:9bffcf73-7b1d-4a8d-bf23-5e051af3ee29",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "НастройкиОтчета",
        "0:0fb774df-ec1c-4e23-9ed1-e089974f74bf",
        None,
    ),
    (
        Some(("Настройки", "Настройки")),
        "ЗагрузитьНастройкиОтчета",
        "0:b0c9afb6-320c-4e36-be21-8f6d48116415",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "СохранитьНастройкиОтчета",
        "0:7910bb04-ddcc-4e5d-89f0-104c6ad0f187",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "СтандартныеНастройки",
        "0:c8f1bd8c-b4d1-46d5-97b3-929b5606b6c3",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "ОчиститьОформлениеДиаграмм",
        "0:77fe7401-0b78-44e2-be82-9a5b2b760070",
        None,
    ),
    (
        Some(("Поиск", "Поиск")),
        "Найти",
        "RESULT:0cf34151-92d3-42fd-954f-5938433908a4",
        None,
    ),
    (
        Some(("Поиск", "Поиск")),
        "НайтиСледующий",
        "RESULT:29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb",
        None,
    ),
    (
        Some(("Поиск", "Поиск")),
        "НайтиПредыдущий",
        "RESULT:474180f3-c5bd-49bf-bfd4-fddb03918295",
        None,
    ),
    (
        None,
        "НовоеОкно",
        "0:03df6ee5-883c-4cc6-b319-d886d1a9b2c8",
        IN_SUBMENU,
    ),
    (
        None,
        "Сохранить",
        "0:a6d73055-3730-42e7-8934-3145ee987141",
        IN_SUBMENU,
    ),
    (
        None,
        "Печать",
        "0:a11fe36e-0b45-4c07-80b3-2346b660a51e",
        IN_SUBMENU,
    ),
    (
        None,
        "КомпактныйРежимОтображения",
        "0:45bea91e-d9e5-4756-b5e6-375ab84b6903",
        None,
    ),
];

const REPORT_COMMANDS_85: &[ReportCommand] = &[
    (
        Some(("КомандыОсновные", "Основная")),
        "Сформировать",
        "0:b5e6da6b-cec4-450c-876a-6a5f0837f6cc",
        None,
    ),
    (
        Some(("КомандыОсновные", "Основная")),
        "ЗагрузитьВариант",
        "0:b08b7a35-583a-4756-b814-0436ff9139c0",
        IN_BAR,
    ),
    (
        Some(("КомандыОсновные", "Основная")),
        "НастройкиОтчета",
        "0:0fb774df-ec1c-4e23-9ed1-e089974f74bf",
        None,
    ),
    (
        Some(("Варианты", "Варианты")),
        "ИзменитьВариант",
        "0:fb9d7977-258a-440a-9b59-0a650c86f6a2",
        IN_SUBMENU,
    ),
    (
        Some(("Варианты", "Варианты")),
        "СохранитьВариант",
        "0:9bffcf73-7b1d-4a8d-bf23-5e051af3ee29",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "ЗагрузитьНастройкиОтчета",
        "0:b0c9afb6-320c-4e36-be21-8f6d48116415",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "СохранитьНастройкиОтчета",
        "0:7910bb04-ddcc-4e5d-89f0-104c6ad0f187",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "СтандартныеНастройки",
        "0:c8f1bd8c-b4d1-46d5-97b3-929b5606b6c3",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "ИзменитьСоставНастроек",
        "0:3ea8bf45-5f33-4545-a3bb-29f80666b627",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "ОчиститьОформлениеДиаграмм",
        "0:77fe7401-0b78-44e2-be82-9a5b2b760070",
        None,
    ),
    (
        Some(("Поиск", "Поиск")),
        "Найти",
        "RESULT:0cf34151-92d3-42fd-954f-5938433908a4",
        None,
    ),
    (
        Some(("Поиск", "Поиск")),
        "НайтиСледующий",
        "RESULT:29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb",
        None,
    ),
    (
        Some(("Поиск", "Поиск")),
        "НайтиПредыдущий",
        "RESULT:474180f3-c5bd-49bf-bfd4-fddb03918295",
        None,
    ),
    (
        None,
        "НовоеОкно",
        "0:03df6ee5-883c-4cc6-b319-d886d1a9b2c8",
        IN_SUBMENU,
    ),
    (
        None,
        "Сохранить",
        "0:a6d73055-3730-42e7-8934-3145ee987141",
        IN_SUBMENU,
    ),
    (
        None,
        "Печать",
        "0:a11fe36e-0b45-4c07-80b3-2346b660a51e",
        IN_SUBMENU,
    ),
    (
        None,
        "ПредварительныйПросмотр",
        "0:1ba5803f-cfd6-4fd4-b31f-8f98015de04d",
        IN_SUBMENU,
    ),
    (
        None,
        "КомпактныйРежимОтображения",
        "0:45bea91e-d9e5-4756-b5e6-375ab84b6903",
        None,
    ),
];

const RESULT_COMMANDS: &[&str] = &[
    "Сформировать",
    "Найти",
    "НайтиСледующий",
    "НайтиПредыдущий",
    "Сохранить",
    "Печать",
    "ПредварительныйПросмотр",
    "КомпактныйРежимОтображения",
];

const RESULT_SEARCH_COMMANDS: &[&str] = &["Найти", "НайтиСледующий", "НайтиПредыдущий"];

const REPORT_DEFAULT_CAPABLE: &[&str] = &[
    "Сформировать",
    "ИзменитьВариант",
    "ЗагрузитьВариант",
    "СохранитьВариант",
    "ЗагрузитьНастройкиОтчета",
    "СохранитьНастройкиОтчета",
    "СтандартныеНастройки",
];

pub(crate) fn report_form_bar_with(
    cfg: &Configuration,
    result: Option<i32>,
    own: bool,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
    explicit_cmds: &[String],
    need_default: bool,
) -> Vec<AutoItem> {
    let p = "Форма";
    let v85 = super::generated::is_version_85(cfg);
    let compat = super::session::compat_code(cfg);
    let result_field = result;
    let mut out: Vec<AutoItem> = Vec::new();
    if v85 {
        out.push(AutoItem::group(
            format!("{p}КомандыОсновные"),
            "ButtonGroup",
            "Основная",
            Vec::new(),
        ));
    }
    let mut placed_default = !need_default || v85;
    let table = if v85 {
        REPORT_COMMANDS_85
    } else {
        REPORT_COMMANDS
    };
    for (group, name, command, location) in table {
        let has_result = if RESULT_SEARCH_COMMANDS.contains(name) {
            result
        } else if RESULT_COMMANDS.contains(name) {
            result.or_else(|| (compat <= 80314).then_some(0))
        } else {
            Some(result.unwrap_or(0))
        };
        let Some(result) = has_result else {
            continue;
        };
        let cmd_id = command.replace("RESULT", &result.to_string());
        if explicit_cmds.iter().any(|e| e == &cmd_id) {
            continue;
        }
        let mut b = AutoItem::button(format!("{p}{name}"), "");
        b.command = Some(cmd_id);
        b.location = if v85 && *name == "ЗагрузитьВариант" && compat <= 80214 {
            IN_SUBMENU
        } else {
            *location
        };
        let can_def = if v85 || (explicit_cmds.is_empty() && result_field.is_none() && own) {
            false
        } else {
            REPORT_DEFAULT_CAPABLE.contains(name)
        };
        if !placed_default && can_def {
            b.default_button = true;
            placed_default = true;
        }
        match group {
            Some((g, title)) => {
                let gname = format!("{p}{g}");
                match out.iter_mut().find(|a| a.name == gname) {
                    Some(at) => at.children.push(b),
                    None => out.push(AutoItem::group(gname, "ButtonGroup", title, vec![b])),
                }
            }
            None => out.push(b),
        }
    }
    let mut tail = menus_and_tail(
        Vec::new(),
        empty_based_on(),
        group_menus(cfg, None, added, rights),
        own,
    );
    commands(&mut tail, Main::Processor);
    let tail = without_explicit_commands(tail, explicit_cmds);
    let mut tail = tail;
    let taken = item_names(&out);
    numbered(&mut tail, &taken);
    out.extend(tail);
    out
}

const SETTINGS_COMMANDS: &[ReportCommand] = &[
    (
        Some((
            "ЗавершениеРедактированияНастроек",
            "Завершение редактирования",
        )),
        "ЗакончитьРедактирование",
        "0:74c1abd6-b274-4654-baf0-7b8418b792ea",
        None,
    ),
    (
        Some((
            "ЗавершениеРедактированияНастроек",
            "Завершение редактирования",
        )),
        "ОтменитьРедактирование",
        "0:8149a06a-dbf3-4d4d-a275-5385a4196fc7",
        None,
    ),
    (
        Some(("Настройки", "Настройки")),
        "СтандартныеНастройки",
        "0:c8f1bd8c-b4d1-46d5-97b3-929b5606b6c3",
        IN_SUBMENU,
    ),
    (
        Some(("Настройки", "Настройки")),
        "ИзменитьСоставНастроек",
        "0:3ea8bf45-5f33-4545-a3bb-29f80666b627",
        IN_SUBMENU,
    ),
];

pub(crate) fn report_settings_form_bar(
    cfg: &Configuration,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    if super::generated::is_version_85(cfg) {
        editing_bar(cfg, &SETTINGS_COMMANDS[..1], added, rights)
    } else {
        editing_bar(cfg, SETTINGS_COMMANDS, added, rights)
    }
}

pub(crate) fn settings_form_bar(
    cfg: &Configuration,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    editing_bar(cfg, SETTINGS_COMMANDS, added, rights)
}

pub(crate) fn variant_form_bar(
    cfg: &Configuration,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    editing_bar(cfg, &SETTINGS_COMMANDS[..2], added, rights)
}

fn editing_bar(
    cfg: &Configuration,
    list: &[ReportCommand],
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    let p = "Форма";
    let mut out: Vec<AutoItem> = Vec::new();
    for (group, name, command, location) in list {
        let mut b = AutoItem::button(format!("{p}{name}"), "");
        b.command = Some((*command).to_string());
        b.location = *location;
        b.default_button = *name == "ЗакончитьРедактирование";
        match group {
            Some((g, title)) => {
                let gname = format!("{p}{g}");
                match out.iter_mut().find(|a| a.name == gname) {
                    Some(at) => at.children.push(b),
                    None => out.push(AutoItem::group(gname, "ButtonGroup", title, vec![b])),
                }
            }
            None => out.push(b),
        }
    }
    let mut tail = menus_and_tail(
        Vec::new(),
        empty_based_on(),
        group_menus(cfg, None, added, rights),
        false,
    );
    commands(&mut tail, Main::Processor);
    let taken = item_names(&out);
    numbered(&mut tail, &taken);
    out.extend(tail);
    out
}

pub(crate) fn constants_form_bar(
    cfg: &Configuration,
    own: bool,
    added: &[AddedCommand],
    rights: &super::rights::FormRights,
) -> Vec<AutoItem> {
    let p = "Форма";
    let b = |n: &str, t: &str| AutoItem::button(format!("{p}{n}"), t);
    let mut out = vec![
        AutoItem {
            default_button: true,
            ..b("ЗаписатьИЗакрыть", "Записать и закрыть")
        },
        b("Записать", "Записать"),
        b("ИсторияИзменений", "История изменений"),
    ];
    out.extend(menus_and_tail(
        Vec::new(),
        empty_based_on(),
        group_menus(cfg, None, added, rights),
        own,
    ));
    commands(&mut out, Main::Object);
    out
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct TableItems {
    pub context_menu: Vec<AutoItem>,
    pub bar: Vec<AutoItem>,
    pub search_control: Vec<AutoItem>,
    pub no_std_bar: bool,
    pub force_bar_fill: bool,
    pub excluded: Vec<&'static str>,
    pub refused: Option<String>,
    pub source_bar: Vec<AutoItem>,
    pub source_group: Option<String>,
    pub source_first: bool,
    pub menu_groups: Vec<(String, Vec<AutoItem>)>,
    pub menu_globals: Vec<(String, Vec<AutoItem>)>,
}

impl TableItems {
    pub fn all(&self) -> impl Iterator<Item = &AutoItem> {
        fn flat<'a>(items: &'a [AutoItem], out: &mut Vec<&'a AutoItem>) {
            for a in items {
                out.push(a);
                flat(&a.children, out);
            }
        }
        let mut out = Vec::new();
        flat(&self.context_menu, &mut out);
        flat(&self.bar, &mut out);
        flat(&self.search_control, &mut out);
        out.into_iter()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TableData {
    Section,
    RecordSet,
    ValueTable,
    ValueTree,
    ValueList,
    DynamicList { object: Option<usize>, main: bool },
}

pub(crate) const LIST_COMMANDS: &[(&str, &str)] = &[
    ("Create", "0f8d6d98-2f8b-405a-b8b3-0538e9d95da5"),
    ("CreateFolder", "d82ca05c-2966-4d77-9a39-a1eea087bfa7"),
    ("Copy", "0ae4bea5-23be-42a7-b69e-97b11b29c453"),
    ("Change", "b41f5bbc-ba5d-4888-8cd1-db246a371418"),
    ("SetDeletionMark", "a2f737a8-0114-4e86-a214-45e5c213fa65"),
    ("MoveItem", "27bd521a-51c6-4fe7-846d-a98f988774b5"),
    ("LevelUp", "0e9b637d-cf6e-4330-8a8f-cd44842e34bb"),
    ("LevelDown", "dc118d99-b351-4e30-9310-e864f2e53ec0"),
    ("FindByCurrentValue", "714d44cc-63da-4431-b33a-428e398d2a08"),
    ("Find", "c0519548-2a9a-44de-a25e-faf01e089d4d"),
    ("CancelSearch", "44ad3ec9-f3c2-4913-9224-5f9fb6418743"),
    ("SearchHistory", "d96b0c03-b209-4d01-a3fc-17a14f873b64"),
    ("GetURL", "0e36114c-5b59-4005-9426-374a6c067e4a"),
    ("CopyToClipboard", "88078230-1f6b-415f-99e4-ad2ff73810cf"),
    ("SearchEverywhere", "7b683784-b474-441a-ba63-3d757bd0ffd4"),
    ("SetDateInterval", "daa306cd-a78a-4e74-a14c-739daba624cb"),
    ("Post", "e3dd8850-fc3c-41b1-bbb3-7c66af082608"),
    ("UndoPosting", "04ac7211-e74f-4776-9749-35a9282b1d52"),
    ("DeleteRecord", "8d772f97-c0ef-47c0-9cb0-efea28c61341"),
    ("ChangeHistory", "11761e12-cf32-4826-a175-b23213e3b229"),
    ("Choose", "8969c93a-23e5-4bef-941d-aaef315858d2"),
    ("EditList", "ef1f648a-27f6-46f1-bd7b-9f8c00775ba7"),
    ("WriteChanges", "47e5fcad-79e8-401f-a58d-a1ce409b5399"),
    ("ReadChanges", "6577d007-771a-48b6-a2ec-66b7c926ceef"),
    ("CreateInitialImage", "e86afc8e-47c8-4cfd-8c92-2e10b2f67f53"),
    ("Delete", "ec576e13-1e76-4c33-98aa-a33204514227"),
    ("Refresh", "403bc6e6-b98e-4181-9f43-9c75cbbf82cf"),
    ("HierarchicalList", "01833a5a-6553-4c49-b445-095018107bb5"),
    ("List", "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc"),
    ("Tree", "05468165-f954-45a5-84f2-6641c51f9f23"),
    ("ListSettings", "14559f7c-853c-42a4-9ea1-01546107747b"),
    (
        "LoadDynamicListSettings",
        "182a793b-22a5-4625-b316-6a5be7f88078",
    ),
    (
        "SaveDynamicListSettings",
        "95b4bc12-2ece-4d7a-b3e2-6f9293620a06",
    ),
    (
        "DynamicListStandardSettings",
        "33b7b9cd-6979-4435-8c58-d9bc8250edec",
    ),
    ("OutputList", "825c1c15-ef8f-47ab-b002-e6b84b3e5b10"),
];

const CREATE_BY_PARAM: &str = "b59f3c87-e213-4947-abae-9dbaffaef147";

const FORM_CREATE_BY_PARAM: &str = "0ce53bd5-a3c5-43e0-b051-54c835a87be5";

fn journal_documents_by_name<'c>(cfg: &'c Configuration, docs: &[String]) -> Vec<&'c MdObject> {
    let mut out: Vec<&MdObject> = cfg
        .objects
        .iter()
        .filter(|d| docs.contains(&full_name_en(d)))
        .collect();
    out.sort_by_key(|d| super::dlist::collation_key(&synonym(d)));
    out
}

fn journal_create_popup(
    cfg: &Configuration,
    o: &MdObject,
    prefix: &str,
    id: i32,
    excluded: &[String],
) -> AutoItem {
    let docs = refs(o, "RegisteredDocuments");
    let off = excluded.iter().any(|e| e == "CreateByParameter");
    let children = journal_documents_by_name(cfg, &docs)
        .into_iter()
        .map(|d| {
            let name = format!("{prefix}СоздатьПоПараметру{}", d.name);
            if off {
                return AutoItem::hidden(name);
            }
            AutoItem {
                command: Some(format!("{id}:{CREATE_BY_PARAM}")),
                param_type: Some(format!("cfg:DocumentRef.{}", d.name)),
                ..AutoItem::button(name, "")
            }
        })
        .collect();
    AutoItem {
        picture: Some("v8res://core/_plus.zip"),
        ..AutoItem::group(format!("{prefix}Создать"), "Popup", "Создать", children)
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "list table bar needs configuration, object, table identity, mode and exclusions"
)]
fn list_table_bar(
    cfg: &Configuration,
    o: &MdObject,
    name: &str,
    id: i32,
    choice: bool,
    excluded: &[String],
    keep: bool,
    autoform: bool,
    multi_row: bool,
) -> Option<Vec<AutoItem>> {
    let is_excluded = |command: &str| {
        excluded
            .iter()
            .any(|e| e == command || (command == "DeleteRecord" && e == "Delete"))
    };
    let b = |suffix: &str, command: &str| -> Option<AutoItem> {
        if is_excluded(command) {
            return keep.then(|| AutoItem::hidden(format!("{name}{suffix}")));
        }
        let uuid = LIST_COMMANDS
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, u)| *u)?;
        Some(AutoItem {
            command: Some(format!("{id}:{uuid}")),
            ..AutoItem::button(format!("{name}{suffix}"), "")
        })
    };
    let g = |suffix: &str, kind: &'static str, title: &str, children: Vec<Option<AutoItem>>| {
        Some(AutoItem::group(
            format!("{name}{suffix}"),
            kind,
            title,
            children.into_iter().flatten().collect(),
        ))
    };
    let chart = o.kind == MdKind::ChartOfCharacteristicTypes;
    let coa = o.kind == MdKind::ChartOfAccounts;
    let hierarchical = coa || matches!(o.prop("Hierarchical"), Some(Value::Bool(true)));
    let catalog = o.kind == MdKind::Catalog || chart;
    let folders = catalog && hierarchical && !text_is(o, "HierarchyType", "HierarchyOfItems");
    let (editable, marked, dated, posting) = match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes | MdKind::ChartOfAccounts => {
            (true, true, false, false)
        }
        MdKind::Document => (true, true, true, text_is(o, "Posting", "Allow")),
        MdKind::DocumentJournal => (true, true, true, true),
        MdKind::InformationRegister if text_is(o, "WriteMode", "RecorderSubordinate") => {
            return None;
        }
        MdKind::InformationRegister => (
            true,
            false,
            !text_is(o, "InformationRegisterPeriodicity", "Nonperiodical"),
            false,
        ),
        MdKind::AccumulationRegister | MdKind::AccountingRegister => (false, false, true, false),
        MdKind::Task => (true, true, true, false),
        MdKind::FilterCriterion => (false, false, false, false),
        _ => return None,
    };
    let register = o.kind == MdKind::InformationRegister;
    let mut out = Vec::new();
    if choice {
        out.push(b("Выбрать", "Choose"));
    }
    if editable {
        let (can_item, can_folder, can_copy) = autoform_create_caps(cfg, o, autoform, folders);
        if can_item {
            if o.kind == MdKind::DocumentJournal && refs(o, "RegisteredDocuments").len() > 1 {
                out.push(Some(AutoItem {
                    degeneratable: true,
                    text_menu: super::session::client_interface_variant(cfg) == "Taxi",
                    ..journal_create_popup(cfg, o, name, id, excluded)
                }));
            } else {
                out.push(b("Создать", "Create"));
            }
        }
        if can_folder {
            out.push(b("СоздатьГруппу", "CreateFolder"));
        }
        if can_copy {
            out.push(b("Скопировать", "Copy"));
        }
    }
    out.push(b("Изменить", "Change"));
    if marked {
        out.push(b("УстановитьПометкуУдаления", "SetDeletionMark"));
    }
    if editable {
        out.push(b(
            "Удалить",
            if register { "DeleteRecord" } else { "Delete" },
        ));
    }
    out.push(b("Обновить", "Refresh"));
    if multi_row {
        out.push(Some(AutoItem::hidden(format!("{name}ОбновитьСкрытая"))));
    }
    if (catalog || coa) && hierarchical {
        out.push(
            g(
                "РежимПросмотра",
                "Popup",
                "Режим просмотра",
                vec![
                    b("ИерархическийСписок", "HierarchicalList"),
                    b("Список", "List"),
                    b("Дерево", "Tree"),
                ],
            )
            .map(|a| AutoItem {
                picture: Some("v8res://basic/_lineItemFolderFill.zip"),
                ..a
            }),
        );
        out.extend([
            b("ПеренестиЭлемент", "MoveItem"),
            b("УровеньВниз", "LevelDown"),
            b("УровеньВверх", "LevelUp"),
        ]);
    }
    if dated {
        out.push(g(
            "Интервал",
            "ButtonGroup",
            "Период данных",
            vec![b("УстановитьИнтервал", "SetDateInterval")],
        ));
    }
    if posting {
        out.push(g(
            "Проведение",
            "ButtonGroup",
            "Проведение",
            vec![b("Провести", "Post"), b("ОтменаПроведения", "UndoPosting")],
        ));
    }
    out.extend([
        b("ПоискПоТекущемуЗначению", "FindByCurrentValue"),
        b("Найти", "Find"),
        b("ОтменитьПоиск", "CancelSearch"),
    ]);
    if history(cfg, o) {
        out.push(b("ИсторияИзменений", "ChangeHistory"));
    }
    out.push(b("ПолучитьНавигационнуюСсылку", "GetURL"));
    out.push(g(
        "Настройки",
        "ButtonGroup",
        "Настройки",
        vec![
            b("НастройкаСписка", "ListSettings"),
            b(
                "ЗагрузитьНастройкиДинамическогоСписка",
                "LoadDynamicListSettings",
            ),
            b(
                "СохранитьНастройкиДинамическогоСписка",
                "SaveDynamicListSettings",
            ),
            b(
                "СтандартныеНастройкиДинамическогоСписка",
                "DynamicListStandardSettings",
            ),
        ],
    ));
    out.push(b("ВывестиСписок", "OutputList"));
    Some(out.into_iter().flatten().collect())
}

fn item_names(items: &[AutoItem]) -> Vec<String> {
    let mut out = Vec::new();
    for a in items {
        out.push(a.name.clone());
        out.extend(item_names(&a.children));
    }
    out
}

pub(crate) fn each_item(a: &AutoItem, f: &mut dyn FnMut(&AutoItem)) {
    f(a);
    for c in &a.children {
        each_item(c, f);
    }
}

pub(crate) fn each_item_mut(a: &mut AutoItem, f: &mut dyn FnMut(&mut AutoItem)) {
    f(a);
    for c in &mut a.children {
        each_item_mut(c, f);
    }
}

fn numbered(items: &mut [AutoItem], taken: &[String]) {
    for a in items {
        if taken.contains(&a.name) {
            a.name.push('1');
        }
    }
}

#[allow(clippy::too_many_arguments, reason = "the shape of the table")]
fn list_table_items(
    cfg: &Configuration,
    o: &MdObject,
    name: &str,
    id: i32,
    choice: bool,
    main: bool,
    excluded: &[String],
    bar_fill: bool,
    search_first: bool,
    folders: bool,
    keep: bool,
    based_on_denied: &std::collections::HashSet<brace::Guid>,
    cmd_denied: &std::collections::HashSet<brace::Guid>,
    added: &[AddedCommand],
    autoform: bool,
    multi_row: bool,
) -> TableItems {
    let is_excluded = |command: &str| {
        excluded
            .iter()
            .any(|e| e == command || (command == "DeleteRecord" && e == "Delete"))
    };
    let b = |suffix: &str, command: &str, search: bool| -> Option<AutoItem> {
        if is_excluded(command) {
            return keep.then(|| AutoItem::hidden(format!("{name}{suffix}")));
        }
        let uuid = LIST_COMMANDS
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, u)| *u)?;
        Some(AutoItem {
            command: Some(format!("{id}:{uuid}")),
            search,
            ..AutoItem::button(format!("{name}{suffix}"), "")
        })
    };
    let hierarchical = matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCharacteristicTypes)
        && matches!(o.prop("Hierarchical"), Some(Value::Bool(true)))
        && !text_is(o, "HierarchyType", "HierarchyOfItems");
    let document = o.kind == MdKind::Document;
    let journal = o.kind == MdKind::DocumentJournal;
    let register = o.kind == MdKind::InformationRegister;
    let accum = matches!(
        o.kind,
        MdKind::AccumulationRegister | MdKind::AccountingRegister
    );
    let task = o.kind == MdKind::Task;
    let criterion = o.kind == MdKind::FilterCriterion;
    let dated = document
        || journal
        || accum
        || task
        || (register && !text_is(o, "InformationRegisterPeriodicity", "Nonperiodical"));
    let mut menu = Vec::new();
    if choice {
        menu.push(b("КонтекстноеМенюВыбрать", "Choose", false));
    }
    if !accum && !criterion {
        let (can_item, can_folder, can_copy) = autoform_create_caps(cfg, o, autoform, hierarchical);
        if can_item {
            if journal && refs(o, "RegisteredDocuments").len() > 1 {
                menu.push(Some(AutoItem {
                    degeneratable: true,
                    ..journal_create_popup(cfg, o, &format!("{name}КонтекстноеМеню"), id, excluded)
                }));
            } else if folders {
                menu.push(Some(AutoItem::hidden(format!(
                    "{name}КонтекстноеМенюСоздать"
                ))));
            } else {
                menu.push(b("КонтекстноеМенюСоздать", "Create", false));
            }
        }
        if can_folder {
            menu.push(b("КонтекстноеМенюСоздатьГруппу", "CreateFolder", false));
        }
        if can_copy {
            menu.push(b("КонтекстноеМенюСкопировать", "Copy", false));
        }
    }
    menu.push(b("КонтекстноеМенюИзменить", "Change", false));
    if register {
        menu.push(b("КонтекстноеМенюУдалить", "DeleteRecord", false));
    } else if !accum && !criterion {
        menu.push(b(
            "КонтекстноеМенюУстановитьПометкуУдаления",
            "SetDeletionMark",
            false,
        ));
    }
    let any_hierarchy = o.kind == MdKind::ChartOfAccounts
        || (matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCharacteristicTypes)
            && matches!(o.prop("Hierarchical"), Some(Value::Bool(true))));
    if any_hierarchy {
        menu.push(b("КонтекстноеМенюПеренестиЭлемент", "MoveItem", false));
        menu.push(b("КонтекстноеМенюУровеньВверх", "LevelUp", false));
        menu.push(b("КонтекстноеМенюУровеньВниз", "LevelDown", false));
    }
    if dated {
        menu.push(Some(AutoItem::group(
            format!("{name}КонтекстноеМенюИнтервал"),
            "ButtonGroup",
            "Период данных",
            b(
                "КонтекстноеМенюУстановитьИнтервал",
                "SetDateInterval",
                false,
            )
            .into_iter()
            .collect(),
        )));
    }
    if (document && text_is(o, "Posting", "Allow")) || journal {
        menu.push(Some(AutoItem::group(
            format!("{name}КонтекстноеМенюПроведение"),
            "ButtonGroup",
            "Проведение",
            [
                b("КонтекстноеМенюПровести", "Post", false),
                b("КонтекстноеМенюОтменаПроведения", "UndoPosting", false),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )));
    }
    menu.push(b(
        "КонтекстноеМенюПоискПоТекущемуЗначению",
        "FindByCurrentValue",
        false,
    ));
    menu.push(b("КонтекстноеМенюНайти", "Find", false));
    menu.push(b("КонтекстноеМенюОтменитьПоиск", "CancelSearch", false));
    if history(cfg, o) {
        menu.push(b("КонтекстноеМенюИсторияИзменений", "ChangeHistory", false));
    }
    menu.push(b(
        "КонтекстноеМенюПолучитьНавигационнуюСсылку",
        "GetURL",
        false,
    ));
    let mut copying = AutoItem::group(
        format!("{name}КонтекстноеМенюКопированиеИВыделение"),
        "ButtonGroup",
        "Копирование и выделение",
        [
            b(
                "КонтекстноеМенюКопироватьВБуферОбмена",
                "CopyToClipboard",
                false,
            ),
            b("КонтекстноеМенюНайтиВезде", "SearchEverywhere", false),
        ]
        .into_iter()
        .flatten()
        .collect(),
    );
    copying.untitled = true;
    menu.push(Some(copying));
    if main {
        let prefix = format!("{name}КонтекстноеМеню");
        let mut based = based_on(cfg, o, &prefix, based_on_denied, cmd_denied, added);
        object_commands(std::slice::from_mut(&mut based), cfg, o, &prefix, &|a| {
            a.current_data = Some((name.to_string(), id));
        });
        menu.push(Some(based));
    }
    let dated_list = dated
        || matches!(
            o.kind,
            MdKind::DocumentJournal | MdKind::AccumulationRegister
        );
    let search = vec![
        if dated_list {
            b("УстановитьИнтервал", "SetDateInterval", true)
        } else {
            None
        },
        b("ПоискПоТекущемуЗначению", "FindByCurrentValue", true),
        b("Найти", "Find", true),
        Some(AutoItem::group(
            format!("{name}Интервал"),
            "ButtonGroup",
            "Период данных",
            b("ИсторияПоиска", "SearchHistory", true)
                .into_iter()
                .collect(),
        )),
        b("ОтменитьПоиск", "CancelSearch", true),
    ];
    let mut search: Vec<AutoItem> = search.into_iter().flatten().collect();
    let mut bar = if bar_fill {
        list_table_bar(
            cfg, o, name, id, choice, excluded, keep, autoform, multi_row,
        )
    } else {
        None
    };
    if let Some(bar) = &mut bar {
        if search_first {
            numbered(bar, &item_names(&search));
        } else {
            numbered(&mut search, &item_names(bar));
        }
    }
    TableItems {
        excluded: Vec::new(),
        context_menu: menu.into_iter().flatten().collect(),
        no_std_bar: bar.is_none(),
        force_bar_fill: false,
        bar: bar.unwrap_or_default(),
        search_control: search,
        refused: None,
        source_bar: Vec::new(),
        menu_groups: Vec::new(),
        menu_globals: Vec::new(),
        source_group: None,
        source_first: false,
    }
}

struct ListCaps85<'c> {
    has_main_table: bool,
    editable: bool,
    marked: bool,
    delete_ref: bool,
    delete_reg: bool,
    can_change: bool,
    hierarchical: bool,
    folders: bool,
    dated: bool,
    posting: bool,
    exchange: bool,
    has_history: bool,
    has_get_url: bool,
    journal_docs: Vec<&'c MdObject>,
}

fn list_caps_85<'c>(cfg: &'c Configuration, o: Option<&'c MdObject>) -> ListCaps85<'c> {
    let base = ListCaps85 {
        has_main_table: false,
        editable: false,
        marked: false,
        delete_ref: false,
        delete_reg: false,
        can_change: false,
        hierarchical: false,
        folders: false,
        dated: false,
        posting: false,
        exchange: false,
        has_history: false,
        has_get_url: false,
        journal_docs: Vec::new(),
    };
    let Some(o) = o else {
        return base;
    };
    match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes => {
            let hierarchical = matches!(o.prop("Hierarchical"), Some(Value::Bool(true)));
            let folders = hierarchical && !text_is(o, "HierarchyType", "HierarchyOfItems");
            ListCaps85 {
                has_main_table: true,
                editable: true,
                marked: true,
                delete_ref: true,
                can_change: true,
                hierarchical,
                folders,
                has_history: history(cfg, o),
                has_get_url: true,
                ..base
            }
        }
        MdKind::ChartOfAccounts => ListCaps85 {
            has_main_table: true,
            editable: true,
            marked: true,
            delete_ref: true,
            can_change: true,
            hierarchical: true,
            has_history: history(cfg, o),
            has_get_url: true,
            ..base
        },
        MdKind::ChartOfCalculationTypes | MdKind::BusinessProcess => ListCaps85 {
            has_main_table: true,
            editable: true,
            marked: true,
            delete_ref: true,
            can_change: true,
            has_history: history(cfg, o),
            has_get_url: true,
            ..base
        },
        MdKind::Task => ListCaps85 {
            has_main_table: true,
            editable: true,
            marked: true,
            delete_ref: true,
            can_change: true,
            dated: true,
            has_history: history(cfg, o),
            has_get_url: true,
            ..base
        },
        MdKind::ExchangePlan => ListCaps85 {
            has_main_table: true,
            editable: true,
            marked: true,
            delete_ref: true,
            can_change: true,
            exchange: matches!(o.prop("DistributedInfoBase"), Some(Value::Bool(true))),
            has_history: history(cfg, o),
            has_get_url: true,
            ..base
        },
        MdKind::Document => ListCaps85 {
            has_main_table: true,
            editable: true,
            marked: true,
            delete_ref: true,
            can_change: true,
            dated: true,
            posting: text_is(o, "Posting", "Allow"),
            has_history: history(cfg, o),
            has_get_url: true,
            ..base
        },
        MdKind::DocumentJournal => {
            let reg_docs = refs(o, "RegisteredDocuments");
            let docs = journal_documents_by_name(cfg, &reg_docs);
            if docs.is_empty() {
                return base;
            }
            let posting = docs.iter().any(|d| text_is(d, "Posting", "Allow"));
            let has_history = docs.iter().any(|d| history(cfg, d));
            ListCaps85 {
                has_main_table: true,
                editable: true,
                marked: true,
                delete_ref: true,
                can_change: true,
                dated: true,
                posting,
                has_history,
                has_get_url: true,
                journal_docs: docs,
                ..base
            }
        }
        MdKind::InformationRegister => {
            let recorder_sub = text_is(o, "WriteMode", "RecorderSubordinate");
            let periodic = !text_is(o, "InformationRegisterPeriodicity", "Nonperiodical");
            ListCaps85 {
                has_main_table: true,
                editable: !recorder_sub,
                delete_reg: !recorder_sub,
                can_change: true,
                dated: periodic,
                has_history: history(cfg, o),
                has_get_url: true,
                ..base
            }
        }
        MdKind::AccumulationRegister | MdKind::AccountingRegister | MdKind::CalculationRegister => {
            ListCaps85 {
                has_main_table: true,
                can_change: true,
                dated: true,
                has_get_url: true,
                ..base
            }
        }
        MdKind::FilterCriterion => {
            let non_empty = matches!(o.prop("Content"), Some(Value::RefList(l)) if !l.is_empty());
            ListCaps85 {
                has_main_table: non_empty,
                can_change: non_empty,
                has_get_url: non_empty,
                ..base
            }
        }
        _ => base,
    }
}

#[allow(clippy::too_many_arguments, reason = "the shape of the table")]
fn list_table_items_85(
    cfg: &Configuration,
    o: Option<&MdObject>,
    name: &str,
    id: i32,
    s: &TableShape,
    main: bool,
) -> TableItems {
    let mut caps = list_caps_85(cfg, o);
    let (can_item_85, can_folder_85, can_copy_85) = match o {
        Some(o) if caps.editable => autoform_create_caps(cfg, o, s.autoform, caps.folders),
        _ => (caps.editable, caps.folders, caps.editable),
    };
    if s.autoform && is_ordinary_run_mode(cfg) && !caps.journal_docs.is_empty() {
        caps.journal_docs.retain(|d| {
            has_managed_form_prop(cfg, d, &["DefaultObjectForm", "AuxiliaryObjectForm"])
        });
    }
    let is_excluded = |command: &str| {
        s.excluded
            .iter()
            .any(|e| e == command || (command == "DeleteRecord" && e == "Delete"))
    };
    let cmd = |suffix: &str,
               command: &str,
               location: Option<&'static str>,
               in_menu: bool|
     -> Option<AutoItem> {
        if s.denied.contains(&command) {
            return None;
        }
        if command == "Delete" && s.delete_right == Some(false) {
            return None;
        }
        if !s.change_row_set && FIXED_ROWS.contains(&command) {
            return None;
        }
        if in_menu && s.menu_own.iter().any(|m| m == command) {
            return None;
        }
        if !in_menu && s.bar_own.iter().any(|m| m == command) {
            return None;
        }
        if is_excluded(command) {
            return Some(AutoItem::hidden(format!("{name}{suffix}")));
        }
        let uuid = LIST_COMMANDS
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, u)| *u)?;
        Some(AutoItem {
            command: Some(format!("{id}:{uuid}")),
            location,
            ..AutoItem::button(format!("{name}{suffix}"), "")
        })
    };
    let select_all = |suffix: &str, in_menu: bool| -> Option<AutoItem> {
        if in_menu && s.menu_own.iter().any(|m| m == "SelectAll") {
            return None;
        }
        if !in_menu && s.bar_own.iter().any(|m| m == "SelectAll") {
            return None;
        }
        if s.excluded.iter().any(|e| e == "SelectAll") {
            return Some(AutoItem::hidden(format!("{name}{suffix}")));
        }
        Some(AutoItem {
            command: Some(format!("{id}:{}", table_command("SelectAll"))),
            ..AutoItem::button(format!("{name}{suffix}"), "")
        })
    };
    let clear_marks = |suffix: &str| -> Option<AutoItem> {
        if !caps.has_main_table {
            return None;
        }
        if s.excluded.iter().any(|e| e == "ClearTableMarksAppearance") {
            return Some(AutoItem::hidden(format!("{name}{suffix}")));
        }
        Some(AutoItem {
            command: Some(format!("{id}:{}", table_command("ClearMarks"))),
            location: Some(MORE),
            ..AutoItem::button(format!("{name}{suffix}"), "")
        })
    };
    let group = |suffix: &str, title: &str, children: Vec<Option<AutoItem>>| -> Option<AutoItem> {
        let children: Vec<AutoItem> = children.into_iter().flatten().collect();
        if children.is_empty() {
            return None;
        }
        let mut g = AutoItem::group(format!("{name}{suffix}"), "ButtonGroup", title, children);
        g.untitled = title.is_empty();
        Some(g)
    };
    let popup = |suffix: &str,
                 title: &str,
                 picture: Option<&'static str>,
                 degeneratable: bool,
                 children: Vec<Option<AutoItem>>|
     -> Option<AutoItem> {
        let children: Vec<AutoItem> = children.into_iter().flatten().collect();
        if children.is_empty() {
            return None;
        }
        Some(AutoItem {
            picture,
            degeneratable,
            ..AutoItem::group(format!("{name}{suffix}"), "Popup", title, children)
        })
    };
    let tail = |prefix: &str,
                based_on_denied: &std::collections::HashSet<brace::Guid>,
                cmd_denied: &std::collections::HashSet<brace::Guid>|
     -> Vec<AutoItem> {
        let ref_obj = o.filter(|o| ref_type_prefix(o.kind).is_some());
        let mut out: Vec<AutoItem> = if let Some(ro) = ref_obj {
            param_commands(cfg, ro, prefix, IMPORTANT_GROUP, cmd_denied)
                .into_iter()
                .map(|c| c.item)
                .collect()
        } else {
            Vec::new()
        };
        out.push(if let Some(ro) = ref_obj {
            based_on(cfg, ro, prefix, based_on_denied, cmd_denied, &s.added)
        } else {
            AutoItem::group(
                format!("{prefix}СоздатьНаОсновании"),
                "Popup",
                "Создать на основании",
                Vec::new(),
            )
            .based_on_menu()
        });
        for g in cfg.objects.iter().filter(|g| {
            g.kind == MdKind::CommandGroup
                && matches!(g.prop("Category"), Some(Value::Text(c)) if c == "FormCommandBar")
        }) {
            let key = format!("CommandGroup.{}", g.name);
            let children: Vec<AutoItem> = if let Some(ro) = ref_obj {
                param_commands(cfg, ro, prefix, &key, cmd_denied)
                    .into_iter()
                    .map(|c| c.item)
                    .collect()
            } else {
                Vec::new()
            };
            let mut menu = AutoItem::group(
                format!("{prefix}{}", g.name),
                "Popup",
                &synonym(g),
                children,
            );
            menu.cmd_groups = Some(format!("0:{}", g.id).into());
            menu.picture_ref = group_picture(g);
            menu.own_tooltip = match g.prop("ToolTip") {
                Some(Value::LStr(l)) => Some(ru_or(l, "")).filter(|t| !t.is_empty()),
                _ => None,
            };
            out.push(menu);
        }
        if let Some(ro) = ref_obj {
            object_commands(&mut out, cfg, ro, prefix, &|a| {
                a.current_data = Some((name.to_string(), id));
            });
        }
        out
    };

    let mut context_menu: Vec<AutoItem> = Vec::new();
    if s.menu {
        let m = |suffix: &str| format!("КонтекстноеМеню{suffix}");
        let mut menu: Vec<Option<AutoItem>> = Vec::new();
        if s.choice {
            menu.push(cmd(&m("Выбрать"), "Choose", None, true));
        }
        if caps.editable && can_copy_85 {
            menu.push(cmd(&m("Скопировать"), "Copy", None, true));
        }
        if caps.can_change {
            menu.push(cmd(&m("Изменить"), "Change", None, true));
        }
        menu.push(cmd(
            &m("КопироватьВБуферОбмена"),
            "CopyToClipboard",
            None,
            true,
        ));
        if caps.marked {
            menu.push(cmd(
                &m("УстановитьПометкуУдаления"),
                "SetDeletionMark",
                None,
                true,
            ));
        }
        if caps.delete_reg {
            menu.push(cmd(&m("Удалить"), "DeleteRecord", None, true));
        }
        if caps.delete_ref {
            menu.push(cmd(&m("Удалить"), "Delete", None, true));
        }
        if caps.hierarchical {
            menu.push(group(
                &m("Группы"),
                "",
                vec![
                    cmd(&m("УровеньВверх"), "LevelUp", None, true),
                    cmd(&m("УровеньВниз"), "LevelDown", None, true),
                ],
            ));
        }
        if caps.dated {
            menu.push(group(
                &m("Интервал"),
                "Период данных",
                vec![cmd(&m("УстановитьИнтервал"), "SetDateInterval", None, true)],
            ));
        }
        if caps.hierarchical {
            menu.push(group(
                &m("Переместить"),
                "",
                vec![cmd(&m("ПеренестиЭлемент"), "MoveItem", None, true)],
            ));
        }
        if caps.posting {
            menu.push(group(
                &m("Проведение"),
                "Проведение",
                vec![
                    cmd(&m("Провести"), "Post", None, true),
                    cmd(&m("ОтменаПроведения"), "UndoPosting", None, true),
                ],
            ));
        }
        menu.push(group(
            &m("Поиск"),
            "",
            vec![
                cmd(
                    &m("ПоискПоТекущемуЗначению"),
                    "FindByCurrentValue",
                    None,
                    true,
                ),
                cmd(&m("НайтиВезде"), "SearchEverywhere", None, true),
                cmd(&m("ОтменитьПоиск"), "CancelSearch", None, true),
            ],
        ));
        menu.push(group(
            &m("Прочее"),
            "",
            vec![
                if caps.has_history {
                    cmd(&m("ИсторияИзменений"), "ChangeHistory", None, true)
                } else {
                    None
                },
                if caps.has_get_url {
                    cmd(&m("ПолучитьНавигационнуюСсылку"), "GetURL", None, true)
                } else {
                    None
                },
                select_all(&m("ВыделитьВсе"), true),
                cmd(&m("ВывестиСписок"), "OutputList", None, true),
            ],
        ));
        if caps.exchange {
            menu.push(group(
                &m("ОбменДанными"),
                "Обмен данными",
                vec![
                    cmd(&m("ЗаписатьИзменения"), "WriteChanges", None, true),
                    cmd(&m("ПрочитатьИзменения"), "ReadChanges", None, true),
                    cmd(
                        &m("СоздатьНачальныйОбраз"),
                        "CreateInitialImage",
                        None,
                        true,
                    ),
                ],
            ));
        }
        if main {
            menu.extend(
                tail(
                    &format!("{name}КонтекстноеМеню"),
                    &s.based_on_denied,
                    &s.cmd_denied,
                )
                .into_iter()
                .map(Some),
            );
        }
        context_menu = menu.into_iter().flatten().collect();
    }

    let mut bar_out: Vec<AutoItem> = Vec::new();
    if s.bar {
        let mut bar: Vec<Option<AutoItem>> = Vec::new();
        if s.choice {
            bar.push(cmd("Выбрать", "Choose", None, false));
        }
        if caps.editable && can_item_85 && caps.journal_docs.len() >= 2 {
            if s.change_row_set && !s.denied.contains(&"Create") {
                let excl = is_excluded("CreateByParameter") || is_excluded("Create");
                let children: Vec<Option<AutoItem>> = caps
                    .journal_docs
                    .iter()
                    .map(|d| {
                        let bname = format!("{name}СоздатьПоПараметру{}", d.name);
                        Some(if excl {
                            AutoItem::hidden(bname)
                        } else {
                            AutoItem {
                                command: Some(format!("{id}:{CREATE_BY_PARAM}")),
                                param_type: Some(format!("cfg:DocumentRef.{}", d.name)),
                                ..AutoItem::button(bname, "")
                            }
                        })
                    })
                    .collect();
                bar.push(popup(
                    "Создать",
                    "Создать",
                    Some("v8res://core/_plus.zip"),
                    true,
                    children,
                ));
            }
        } else if caps.editable && (can_item_85 || can_folder_85) {
            let create_btn = if !can_item_85 {
                None
            } else if s.folders {
                (s.change_row_set && !s.denied.contains(&"Create"))
                    .then(|| AutoItem::hidden(format!("{name}Создать")))
            } else {
                cmd("Создать", "Create", Some(BAR), false)
            };
            bar.push(group(
                "ГруппаКомандТаблица",
                "",
                vec![
                    create_btn,
                    if can_folder_85 {
                        cmd("СоздатьГруппу", "CreateFolder", Some(BAR), false)
                    } else {
                        None
                    },
                ],
            ));
        }
        if caps.editable && can_copy_85 {
            bar.push(group(
                "ГруппаКомандСтрока",
                "",
                vec![cmd("Скопировать", "Copy", Some(BAR), false).map(|mut a| {
                    if !a.hidden {
                        a.repres = Some("Picture");
                    }
                    a
                })],
            ));
        }
        if caps.hierarchical {
            bar.push(popup(
                "РежимПросмотра",
                "Режим просмотра",
                Some("v8res://basic/_lineItemFolderFill.zip"),
                false,
                vec![
                    cmd("ИерархическийСписок", "HierarchicalList", Some(MORE), false),
                    cmd("Список", "List", Some(MORE), false),
                    cmd("Дерево", "Tree", Some(MORE), false),
                ],
            ));
            bar.push(group(
                "ГруппаКомандУровни",
                "",
                vec![
                    cmd("УровеньВниз", "LevelDown", Some(MORE), false),
                    cmd("УровеньВверх", "LevelUp", Some(MORE), false),
                ],
            ));
        }
        bar.push(group(
            "ГруппаКомандНастройкиИВывод",
            "",
            vec![
                popup(
                    "Настройки",
                    "Настройки списка",
                    None,
                    false,
                    vec![
                        cmd("НастройкаСписка", "ListSettings", Some(MORE), false),
                        cmd(
                            "ЗагрузитьНастройкиДинамическогоСписка",
                            "LoadDynamicListSettings",
                            Some(MORE),
                            false,
                        ),
                        cmd(
                            "СохранитьНастройкиДинамическогоСписка",
                            "SaveDynamicListSettings",
                            Some(MORE),
                            false,
                        ),
                        cmd(
                            "СтандартныеНастройкиДинамическогоСписка",
                            "DynamicListStandardSettings",
                            Some(MORE),
                            false,
                        ),
                        clear_marks("ОчиститьОформлениеОтметокТаблицы"),
                    ],
                ),
                cmd("ВывестиСписок", "OutputList", Some(MORE), false),
            ],
        ));
        bar.push(group(
            "ГруппаКомандОбновить",
            "",
            vec![
                if s.choice {
                    cmd("РедактироватьСписок", "EditList", None, false)
                } else {
                    None
                },
                cmd("Обновить", "Refresh", Some(MORE), false),
            ],
        ));
        bar.push(group(
            "Редактирование",
            "",
            vec![
                if caps.can_change {
                    cmd("Изменить", "Change", Some(MORE), false)
                } else {
                    None
                },
                cmd(
                    "КопироватьВБуферОбмена",
                    "CopyToClipboard",
                    Some(MORE),
                    false,
                ),
                if caps.marked {
                    cmd(
                        "УстановитьПометкуУдаления",
                        "SetDeletionMark",
                        Some(MORE),
                        false,
                    )
                } else {
                    None
                },
                if caps.delete_reg {
                    cmd("Удалить", "DeleteRecord", Some(MORE), false)
                } else {
                    None
                },
                if caps.delete_ref {
                    cmd("Удалить", "Delete", Some(MORE), false)
                } else {
                    None
                },
            ],
        ));
        if caps.hierarchical {
            bar.push(group(
                "Переместить",
                "",
                vec![cmd("ПеренестиЭлемент", "MoveItem", Some(MORE), false)],
            ));
        }
        if caps.posting {
            bar.push(group(
                "Проведение",
                "",
                vec![
                    cmd("Провести", "Post", Some(MORE), false),
                    cmd("ОтменаПроведения", "UndoPosting", Some(MORE), false),
                ],
            ));
        }
        if caps.has_get_url {
            bar.push(group(
                "Прочее",
                "",
                vec![cmd(
                    "ПолучитьНавигационнуюСсылку",
                    "GetURL",
                    Some(MORE),
                    false,
                )],
            ));
        }
        if caps.exchange {
            bar.push(group(
                "ОбменДанными",
                "Обмен данными",
                vec![
                    cmd("ЗаписатьИзменения", "WriteChanges", None, false),
                    cmd("ПрочитатьИзменения", "ReadChanges", None, false),
                    cmd("СоздатьНачальныйОбраз", "CreateInitialImage", None, false),
                ],
            ));
        }
        bar.push(select_all("ВыделитьВсе", false));
        if main {
            bar.extend(
                tail(name, &s.bar_based_on_denied, &s.bar_cmd_denied)
                    .into_iter()
                    .map(Some),
            );
        }
        bar_out = bar.into_iter().flatten().collect();
    }

    let search = vec![
        if caps.dated {
            cmd("УстановитьИнтервал", "SetDateInterval", Some(BAR), false)
        } else {
            None
        },
        cmd(
            "ПоискПоТекущемуЗначению",
            "FindByCurrentValue",
            Some(BAR),
            false,
        ),
        cmd("НайтиВезде", "SearchEverywhere", Some(BAR), false),
        cmd("Найти", "Find", Some(BAR), false),
        group(
            "Интервал",
            "Период данных",
            vec![cmd("ИсторияПоиска", "SearchHistory", Some(BAR), false)],
        ),
        cmd("ОтменитьПоиск", "CancelSearch", Some(BAR), false),
    ];
    TableItems {
        excluded: Vec::new(),
        context_menu,
        no_std_bar: false,
        force_bar_fill: false,
        bar: bar_out,
        search_control: search.into_iter().flatten().collect(),
        refused: None,
        source_bar: Vec::new(),
        menu_groups: Vec::new(),
        menu_globals: Vec::new(),
        source_group: None,
        source_first: false,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PictureRef {
    pub name: String,
    pub opaque: bool,
    pub tx: Option<i32>,
    pub ty: Option<i32>,
}

fn group_picture(g: &MdObject) -> Option<PictureRef> {
    let Some(Value::Xml(x)) = g.prop("Picture") else {
        return None;
    };
    let child_elem = |n: &str| {
        x.children
            .iter()
            .find(|c| c.name.rsplit(':').next() == Some(n))
    };
    let child = |n: &str| child_elem(n).and_then(|c| c.text.as_deref()).map(str::trim);
    let r = child("Ref")?;
    let (name, opaque) = if let Some(n) = r.strip_prefix("CommonPicture.") {
        (n.to_string(), child("LoadTransparent") == Some("false"))
    } else {
        (r.strip_prefix("StdPicture.")?.to_string(), false)
    };
    let (tx, ty) = child_elem("TransparentPixel").map_or((None, None), |p| {
        let attr = |k: &str| {
            p.attrs
                .iter()
                .find(|(n, _)| n == k)
                .and_then(|(_, v)| v.trim().parse::<i32>().ok())
        };
        (attr("x"), attr("y"))
    });
    Some(PictureRef {
        name,
        opaque,
        tx,
        ty,
    })
}

const BAR: &str = "InCommandBar";
const MORE: &str = "InAdditionalSubmenu";

fn table_command(command: &str) -> &'static str {
    TABLE_COMMANDS
        .iter()
        .find(|(c, _)| *c == command)
        .map_or("", |(_, u)| *u)
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TableShape {
    pub data: TableData,
    pub menu: bool,
    pub bar: bool,
    pub change_row_set: bool,
    pub change_row_order: bool,
    pub single_row: bool,
    pub check: bool,
    pub excluded: Vec<String>,
    pub menu_own: Vec<String>,
    pub bar_own: Vec<String>,
    pub sc_own: Vec<String>,
    pub choice: bool,
    pub folders: bool,
    pub search_first: bool,
    pub platform: bool,
    pub platform_read_only: bool,
    pub v85: bool,
    pub delete_right: Option<bool>,
    pub denied: Vec<&'static str>,
    pub form_group: bool,
    pub autoform: bool,
    pub based_on_denied: std::collections::HashSet<brace::Guid>,
    pub added: Vec<AddedCommand>,
    pub cmd_denied: std::collections::HashSet<brace::Guid>,
    pub bar_based_on_denied: std::collections::HashSet<brace::Guid>,
    pub bar_cmd_denied: std::collections::HashSet<brace::Guid>,
    pub taken_names: std::collections::HashSet<String>,
    pub sc_low: bool,
    pub source_own: Option<Vec<String>>,
    pub source_first: bool,
    pub menu_groups: Vec<String>,
}

const TABLE_COMMANDS: &[(&str, &str)] = &[
    ("Choose", "8969c93a-23e5-4bef-941d-aaef315858d2"),
    ("Add", "b0016a68-ec64-4e6d-b905-c71fd62efc4c"),
    ("Copy", "0ae4bea5-23be-42a7-b69e-97b11b29c453"),
    ("Change", "b41f5bbc-ba5d-4888-8cd1-db246a371418"),
    ("Delete", "8d772f97-c0ef-47c0-9cb0-efea28c61341"),
    ("EndEdit", "9ef79140-3de6-436a-8dda-610bb963f5db"),
    ("CheckAll", "18248aa8-e621-4e19-a611-54fb8923644c"),
    ("UncheckAll", "5048cc44-702b-44e3-8445-9af75c02724d"),
    ("FindByCurrentValue", "714d44cc-63da-4431-b33a-428e398d2a08"),
    ("Find", "c0519548-2a9a-44de-a25e-faf01e089d4d"),
    ("CancelSearch", "44ad3ec9-f3c2-4913-9224-5f9fb6418743"),
    ("MoveUp", "37740564-9e86-44a0-bea9-3f485a5a3f91"),
    ("MoveDown", "fa51b106-eae6-44c7-8054-76cbb3100603"),
    ("Pickup", "59b4387d-f5be-4658-901f-bd3068217469"),
    ("CopyToClipboard", "88078230-1f6b-415f-99e4-ad2ff73810cf"),
    ("SelectAll", "51c99108-107c-43e1-8918-e48835bf2495"),
    ("SearchEverywhere", "7b683784-b474-441a-ba63-3d757bd0ffd4"),
    ("SortListAsc", "2bbe4e12-06d2-409b-a972-eea585125d83"),
    ("SortListDesc", "58b2a785-23f6-4b0e-a324-9a1323285595"),
    ("ClearMarks", "daf40cdf-c477-48c5-9627-57d5450e1f3d"),
    ("OutputList", "49602716-fea6-497f-8047-726404038857"),
    ("List", "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc"),
    ("HierarchicalList", "01833a5a-6553-4c49-b445-095018107bb5"),
    ("Tree", "05468165-f954-45a5-84f2-6641c51f9f23"),
];

pub(crate) fn read_only_list_commands() -> Vec<&'static str> {
    let mut ids: Vec<&str> = TABLE_COMMANDS
        .iter()
        .filter(|(c, _)| {
            matches!(
                *c,
                "Add"
                    | "Copy"
                    | "Change"
                    | "Delete"
                    | "EndEdit"
                    | "CheckAll"
                    | "UncheckAll"
                    | "MoveUp"
                    | "MoveDown"
                    | "Pickup"
                    | "CopyToClipboard"
                    | "SortListAsc"
                    | "SortListDesc"
            )
        })
        .map(|(_, u)| *u)
        .collect();
    ids.sort_unstable();
    ids
}

fn read_only_list_items(
    name: &str,
    b: Button,
    g: Group,
    search: impl Fn(&str, bool, &'static str) -> Vec<Option<AutoItem>>,
    compact: impl Fn(Option<AutoItem>) -> Option<AutoItem>,
) -> TableItems {
    let hidden = |suffix: &str| Some(AutoItem::hidden(format!("{name}{suffix}")));
    let mut menu = search("", true, "Найти...");
    menu.push(compact(g(
        "КонтекстноеМенюПереместить",
        "Переместить",
        Vec::new(),
    )));
    menu.push(hidden("КонтекстноеМенюПодбор"));
    menu.push(g(
        "КонтекстноеМенюКопированиеИВыделение",
        "Копирование и выделение",
        vec![
            hidden("КонтекстноеМенюКопироватьВБуферОбмена"),
            b(
                "КонтекстноеМенюНайтиВезде",
                "Искать везде",
                "SearchEverywhere",
            ),
        ],
    ));
    menu.push(hidden("КонтекстноеМенюСкрытая1"));
    menu.push(hidden("КонтекстноеМенюСкрытая2"));
    let mut bar = search("1", true, "Найти...");
    bar.push(compact(g("Переместить", "Переместить", Vec::new())));
    bar.push(g("Сортировка", "Сортировка", vec![hidden("ВывестиСписок")]));
    let mut control = search("2", false, "");
    control.insert(2, hidden("ПоискСкрытая3"));
    TableItems {
        context_menu: menu.into_iter().flatten().collect(),
        bar: bar.into_iter().flatten().collect(),
        search_control: control.into_iter().flatten().collect(),
        ..TableItems::default()
    }
}

type Button<'a> = &'a dyn Fn(&str, &str, &str) -> Option<AutoItem>;
type Group<'a> = &'a dyn Fn(&str, &str, Vec<Option<AutoItem>>) -> Option<AutoItem>;

fn record_set_items(
    s: &TableShape,
    b: Button<'_>,
    g: Group<'_>,
    menu_moves: Vec<Option<AutoItem>>,
    copying: Option<AutoItem>,
) -> TableItems {
    let mut out = TableItems::default();
    if s.menu {
        out.context_menu = [
            b("КонтекстноеМенюДобавить", "Добавить", "Add"),
            b("КонтекстноеМенюСкопировать", "Скопировать", "Copy"),
            b("КонтекстноеМенюИзменить", "Изменить", "Change"),
            b("КонтекстноеМенюУдалить", "Удалить", "Delete"),
            g("КонтекстноеМенюПереместить", "Переместить", menu_moves),
            copying,
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    let bar = |n: &str, titled: bool| -> Vec<AutoItem> {
        let t = |x: &'static str| if titled { x } else { "" };
        let moves = if s.change_row_order {
            vec![
                b(
                    &format!("ПереместитьВверх{n}"),
                    t("Переместить вверх"),
                    "MoveUp",
                ),
                b(
                    &format!("ПереместитьВниз{n}"),
                    t("Переместить вниз"),
                    "MoveDown",
                ),
            ]
        } else {
            Vec::new()
        };
        [
            b(&format!("Добавить{n}"), t("Добавить"), "Add"),
            b(&format!("Скопировать{n}"), t("Скопировать"), "Copy"),
            b(&format!("Изменить{n}"), t("Изменить"), "Change"),
            b(&format!("Удалить{n}"), t("Удалить"), "Delete"),
            b(
                &format!("ЗакончитьРедактирование{n}"),
                t("Закончить редактирование"),
                "EndEdit",
            ),
            b(&format!("Найти{n}"), t("Расширенный поиск"), "Find"),
            b(
                &format!("ОтменитьПоиск{n}"),
                t("Отменить поиск"),
                "CancelSearch",
            ),
            g(&format!("Переместить{n}"), "Переместить", moves),
            g(
                &format!("Сортировка{n}"),
                "Сортировка",
                vec![
                    b(
                        &format!("СортироватьСписокПоВозрастанию{n}"),
                        t("Сортировать по возрастанию"),
                        "SortListAsc",
                    ),
                    b(
                        &format!("СортироватьСписокПоУбыванию{n}"),
                        t("Сортировать по убыванию"),
                        "SortListDesc",
                    ),
                    b(
                        &format!("ВывестиСписок{n}"),
                        t("Вывести список..."),
                        "OutputList",
                    ),
                ],
            ),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    if s.bar {
        out.bar = bar("", true);
    }
    out.search_control = bar("1", false);
    out
}

pub(crate) fn table_items(cfg: &Configuration, name: &str, id: i32, s: &TableShape) -> TableItems {
    let mut items = table_items_of(cfg, name, id, s);
    let named_85 = s.v85
        && matches!(
            s.data,
            TableData::Section
                | TableData::ValueTable
                | TableData::ValueTree
                | TableData::ValueList
        );
    if !s.platform && !named_85 && !matches!(s.data, TableData::DynamicList { .. }) {
        unique_names(&mut items, &s.taken_names);
    }
    let prefixes = [name.to_string(), format!("{name}КонтекстноеМеню")];
    if !s.denied.is_empty() {
        drop_denied(&mut items.context_menu, &prefixes, &s.denied);
        drop_denied(&mut items.bar, &prefixes, &s.denied);
    }
    if matches!(s.data, TableData::DynamicList { .. }) && !s.change_row_set {
        drop_denied(&mut items.context_menu, &prefixes, FIXED_ROWS);
        drop_denied(&mut items.bar, &prefixes, FIXED_ROWS);
    }
    if s.source_first && !items.source_bar.is_empty() {
        if s.search_first {
            items.refused = Some(format!(
                "a group with the command source Item.{name} and a search control before the table"
            ));
        }
        let mut taken = std::collections::HashSet::new();
        uniquify(&mut items.source_bar, &mut taken);
        uniquify(&mut items.bar, &mut taken);
        uniquify(&mut items.search_control, &mut taken);
    }
    let commands: &[(&str, &str)] = if matches!(s.data, TableData::DynamicList { .. }) {
        LIST_COMMANDS
    } else {
        TABLE_COMMANDS
    };
    let dlist_obj = match s.data {
        TableData::DynamicList { object, .. } => object.and_then(|i| cfg.objects.get(i)),
        _ => None,
    };
    let mut excluded: Vec<&'static str> = s
        .excluded
        .iter()
        .filter_map(|e| {
            if matches!(s.data, TableData::DynamicList { .. }) && e == "Delete" {
                let o = dlist_obj?;
                return match o.kind {
                    MdKind::InformationRegister
                        if !text_is(o, "WriteMode", "RecorderSubordinate") =>
                    {
                        Some("8d772f97-c0ef-47c0-9cb0-efea28c61341")
                    }
                    MdKind::Catalog
                    | MdKind::Document
                    | MdKind::DocumentJournal
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ExchangePlan
                    | MdKind::ChartOfAccounts
                    | MdKind::BusinessProcess
                    | MdKind::Task
                    | MdKind::ChartOfCalculationTypes => {
                        Some("ec576e13-1e76-4c33-98aa-a33204514227")
                    }
                    _ => None,
                };
            }
            if e == "CancelEdit" {
                return Some("8149a06a-c6a7-46c6-9c2d-07a0b6c6a244");
            }
            if matches!(s.data, TableData::DynamicList { .. }) && e == "CreateByParameter" {
                return Some(CREATE_BY_PARAM);
            }
            commands
                .iter()
                .chain(
                    [
                        (
                            "ShowRowRearrangement",
                            "8af6ebff-cd02-4bfe-a984-44a292623708",
                        ),
                        (
                            "ClearTableMarksAppearance",
                            "daf40cdf-c477-48c5-9627-57d5450e1f3d",
                        ),
                        ("Choose", "8969c93a-23e5-4bef-941d-aaef315858d2"),
                    ]
                    .iter(),
                )
                .find(|(c, _)| c == e)
                .map(|(_, u)| *u)
        })
        .collect();
    excluded.sort_unstable();
    excluded.dedup();
    items.excluded = excluded;
    items
}

fn uniquify(list: &mut [AutoItem], taken: &mut std::collections::HashSet<String>) {
    for a in list {
        if !a.name.is_empty() {
            let base = a
                .name
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .to_string();
            let mut cand = base.clone();
            let mut n = 0usize;
            while !taken.insert(bsl_prim::fold_name(&cand)) {
                n += 1;
                cand = format!("{base}{n}");
            }
            a.name = cand;
        }
        uniquify(&mut a.children, taken);
    }
}

fn unique_names(items: &mut TableItems, taken: &std::collections::HashSet<String>) {
    fn walk(list: &mut [AutoItem], taken: &mut std::collections::HashSet<String>) {
        for a in list {
            if !a.name.is_empty() {
                let base = a
                    .name
                    .trim_end_matches(|c: char| c.is_ascii_digit())
                    .to_string();
                let mut cand = base.clone();
                let mut n = 0usize;
                while !taken.insert(bsl_prim::fold_name(&cand)) {
                    n += 1;
                    cand = format!("{base}{n}");
                }
                a.name = cand;
            }
            walk(&mut a.children, taken);
        }
    }
    let mut taken = taken.clone();
    walk(&mut items.context_menu, &mut taken);
    walk(&mut items.bar, &mut taken);
    walk(&mut items.search_control, &mut taken);
}

fn table_items_of(cfg: &Configuration, name: &str, id: i32, s: &TableShape) -> TableItems {
    if let TableData::DynamicList { object, main } = s.data {
        let o = object.and_then(|i| cfg.objects.get(i));
        if s.v85 && (!s.platform || o.is_none()) {
            return list_table_items_85(cfg, o, name, id, s, main);
        }
        if let Some(o) = o {
            let mut items = list_table_items(
                cfg,
                o,
                name,
                id,
                s.choice,
                main,
                &s.excluded,
                s.bar,
                s.search_first,
                s.folders,
                true,
                &s.based_on_denied,
                &s.cmd_denied,
                &s.added,
                s.autoform,
                !s.single_row,
            );
            if !s.menu_groups.is_empty() {
                if s.menu {
                    items.refused = Some(format!(
                        "a group with the command source Item.{name} in a context menu that fills itself"
                    ));
                }
                let commands: Vec<String> = s
                    .menu_own
                    .iter()
                    .filter_map(|m| LIST_COMMANDS.iter().find(|(n, _)| n == m))
                    .map(|(_, u)| format!("{id}:{u}"))
                    .collect();
                fn keep(items: &mut Vec<AutoItem>, commands: &[String]) {
                    items.retain(|a| a.cmd_groups.as_deref() != Some(BASED_ON_GROUPS));
                    items.retain(|a| !a.command.as_ref().is_some_and(|c| commands.contains(c)));
                    for a in items.iter_mut() {
                        keep(&mut a.children, commands);
                    }
                    items.retain(|a| a.command.is_some() || !a.children.is_empty());
                }
                let mut menu = items.context_menu.clone();
                keep(&mut menu, &commands);
                let mut taken: std::collections::HashSet<String> = std::collections::HashSet::new();
                for g in &s.menu_groups {
                    let mut copy = menu.clone();
                    uniquify(&mut copy, &mut taken);
                    items.menu_groups.push((g.clone(), copy));
                }
            }
            if !s.menu {
                items.context_menu.clear();
            }
            drop_own_commands(&mut items.context_menu, id, &s.menu_own);
            if let Some(own) = &s.source_own {
                let mut b = list_table_bar(
                    cfg,
                    o,
                    name,
                    id,
                    s.choice,
                    &s.excluded,
                    true,
                    s.autoform,
                    !s.single_row,
                )
                .unwrap_or_default();
                numbered(&mut b, &item_names(&items.search_control));
                let commands: Vec<String> = own
                    .iter()
                    .filter_map(|m| LIST_COMMANDS.iter().find(|(n, _)| n == m))
                    .map(|(_, u)| format!("{id}:{u}"))
                    .collect();
                b.retain(|a| !a.command.as_ref().is_some_and(|c| commands.contains(c)));
                if s.delete_right == Some(false) {
                    let delete = format!("{name}Удалить");
                    b.retain(|a| a.name != delete);
                }
                items.source_bar = b;
            }
            if s.delete_right == Some(false) {
                let delete = format!("{name}Удалить");
                items.bar.retain(|a| a.name != delete);
            }
            return items;
        }
    }
    let b = |suffix: &str, title: &str, command: &str| -> Option<AutoItem> {
        if s.excluded.iter().any(|e| e == command) {
            return Some(AutoItem::hidden(format!("{name}{suffix}")));
        }
        let uuid = TABLE_COMMANDS
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, u)| *u)?;
        Some(AutoItem {
            command: Some(format!("{id}:{uuid}")),
            ..AutoItem::button(format!("{name}{suffix}"), title)
        })
    };
    let g = |suffix: &str, title: &str, children: Vec<Option<AutoItem>>| {
        Some(AutoItem::group(
            format!("{name}{suffix}"),
            "ButtonGroup",
            title,
            children.into_iter().flatten().collect(),
        ))
    };
    let section = s.data == TableData::Section && s.change_row_set;
    let search = |n: &str, title: bool, find: &'static str| {
        let t = |x: &'static str| if title { x } else { "" };
        let placed = |a: Option<AutoItem>| {
            a.map(|a| {
                if n == "1" {
                    AutoItem {
                        location: Some("InAdditionalSubmenu"),
                        ..a
                    }
                } else {
                    AutoItem { search: true, ..a }
                }
            })
        };
        vec![
            placed(b(
                &format!("ПоискПоТекущемуЗначению{n}"),
                t("Найти по текущему значению"),
                "FindByCurrentValue",
            )),
            placed(b(&format!("Найти{n}"), t(find), "Find")),
            placed(b(
                &format!("ОтменитьПоиск{n}"),
                t("Отменить поиск"),
                "CancelSearch",
            )),
        ]
    };
    let compact = |a: Option<AutoItem>| a.map(|a| AutoItem { compact: true, ..a });
    let moves = |prefix: &str| {
        if s.change_row_order {
            vec![
                b(
                    &format!("{prefix}ПереместитьВверх"),
                    "Переместить вверх",
                    "MoveUp",
                ),
                b(
                    &format!("{prefix}ПереместитьВниз"),
                    "Переместить вниз",
                    "MoveDown",
                ),
            ]
        } else {
            Vec::new()
        }
    };
    let copying = g(
        "КонтекстноеМенюКопированиеИВыделение",
        "Копирование и выделение",
        vec![
            b(
                "КонтекстноеМенюКопироватьВБуферОбмена",
                "Копировать",
                "CopyToClipboard",
            ),
            if s.single_row {
                None
            } else {
                b("КонтекстноеМенюВыделитьВсе", "Выделить все", "SelectAll")
            },
            b(
                "КонтекстноеМенюНайтиВезде",
                "Искать везде",
                "SearchEverywhere",
            ),
        ],
    );
    if s.data == TableData::RecordSet {
        return record_set_items(s, &b, &g, moves("КонтекстноеМеню"), copying);
    }
    if s.v85
        && !s.platform
        && matches!(
            s.data,
            TableData::Section
                | TableData::ValueTable
                | TableData::ValueTree
                | TableData::ValueList
        )
    {
        return non_dlist_table_items_85(name, id, s);
    }
    if s.platform_read_only && s.data == TableData::ValueList && !s.change_row_set {
        return read_only_list_items(name, &b, &g, search, compact);
    }
    let mut menu: Vec<Option<AutoItem>> = Vec::new();
    if s.choice && !s.platform && matches!(s.data, TableData::ValueTable | TableData::ValueTree) {
        menu.push(b("КонтекстноеМенюВыбрать", "Выбрать", "Choose"));
        if super::session::client_interface_variant(cfg) == "Version8_2" {
            for i in 1..=2 {
                menu.push(Some(AutoItem::hidden(format!("{name}ВыборСкрытая{i}"))));
            }
        }
    }
    if s.change_row_set {
        menu.push(b("КонтекстноеМенюДобавить", "Добавить", "Add"));
        menu.push(b("КонтекстноеМенюСкопировать", "Скопировать", "Copy"));
    }
    let no_change =
        s.platform && !s.change_row_set && (s.platform_read_only || s.data == TableData::ValueList);
    if !section && !no_change {
        menu.push(b("КонтекстноеМенюИзменить", "Изменить", "Change"));
    }
    if s.change_row_set {
        menu.push(b("КонтекстноеМенюУдалить", "Удалить", "Delete"));
    }
    if s.check {
        menu.push(g(
            "КонтекстноеМенюФлажки",
            "Флажки",
            vec![
                b(
                    "КонтекстноеМенюУстановитьФлажки",
                    "Установить пометки",
                    "CheckAll",
                ),
                b("КонтекстноеМенюСнятьФлажки", "Снять пометки", "UncheckAll"),
            ],
        ));
    }
    if section {
        menu.push(g(
            "КонтекстноеМенюПоиск",
            "Поиск",
            search("", true, "Расширенный поиск"),
        ));
    } else {
        menu.extend(search("", true, "Найти..."));
    }
    menu.push(compact(g(
        "КонтекстноеМенюПереместить",
        "Переместить",
        moves("КонтекстноеМеню"),
    )));
    if (!s.change_row_set || s.platform && s.data == TableData::ValueList)
        && matches!(s.data, TableData::ValueList | TableData::Section)
    {
        menu.push(b("КонтекстноеМенюПодбор", "Подбор", "Pickup"));
    }
    menu.push(copying);
    let mut out = TableItems::default();
    if s.menu {
        out.context_menu = menu.into_iter().flatten().collect();
        drop_own_commands(&mut out.context_menu, id, &s.menu_own);
    }
    if s.bar && section {
        out.bar = [
            b("Добавить", "Добавить", "Add"),
            b("Скопировать", "Скопировать", "Copy"),
            b("Изменить", "Изменить", "Change"),
            b("Удалить", "Удалить", "Delete"),
            b(
                "ЗакончитьРедактирование",
                "Закончить редактирование",
                "EndEdit",
            ),
            Some(AutoItem::hidden(format!("{name}ПоискСкрытая1"))),
            Some(AutoItem::hidden(format!("{name}ПоискСкрытая2"))),
            g("Поиск", "Поиск", search("1", true, "Расширенный поиск")),
            compact(g("Переместить", "Переместить", moves(""))),
            g(
                "Сортировка",
                "Сортировка",
                vec![
                    b(
                        "СортироватьСписокПоВозрастанию",
                        "Сортировать по возрастанию",
                        "SortListAsc",
                    ),
                    b(
                        "СортироватьСписокПоУбыванию",
                        "Сортировать по убыванию",
                        "SortListDesc",
                    ),
                    b(
                        "ОчиститьОформлениеОтметокТаблицы",
                        "Очистить оформление отметок таблицы",
                        "ClearMarks",
                    ),
                    b("ВывестиСписок", "Вывести список...", "OutputList"),
                ],
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    let bar_filled = s.bar && s.platform && !section && s.data == TableData::ValueList;
    let bar_n = if s.menu { "1" } else { "" };
    if bar_filled {
        let submenu = |a: Option<AutoItem>| {
            a.map(|a| AutoItem {
                location: Some("InAdditionalSubmenu"),
                ..a
            })
        };
        out.bar = [
            b("Добавить", "Добавить", "Add"),
            b("Скопировать", "Скопировать", "Copy"),
            b("Изменить", "Изменить", "Change"),
            b("Удалить", "Удалить", "Delete"),
            b(
                "ЗакончитьРедактирование",
                "Закончить редактирование",
                "EndEdit",
            ),
            submenu(b(
                &format!("ПоискПоТекущемуЗначению{bar_n}"),
                "Найти по текущему значению",
                "FindByCurrentValue",
            )),
            submenu(b(&format!("Найти{bar_n}"), "Найти...", "Find")),
            submenu(b(
                &format!("ОтменитьПоиск{bar_n}"),
                "Отменить поиск",
                "CancelSearch",
            )),
            Some(AutoItem::hidden(format!("{name}ПоискСкрытая"))),
            compact(g("Переместить", "Переместить", moves(""))),
            g(
                "Сортировка",
                "Сортировка",
                vec![
                    b(
                        "СортироватьСписокПоВозрастанию",
                        "Сортировать по возрастанию",
                        "SortListAsc",
                    ),
                    b(
                        "СортироватьСписокПоУбыванию",
                        "Сортировать по убыванию",
                        "SortListDesc",
                    ),
                    Some(AutoItem::hidden(format!("{name}СортировкаСкрытая"))),
                ],
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    if !s.platform && !section && matches!(s.data, TableData::ValueTable | TableData::ValueTree) {
        value_table_taxi(name, id, s, &b, &g, &mut out);
    }
    if s.platform && s.bar && !section && !bar_filled {
        let n = if s.menu { "1" } else { "" };
        let in_submenu = |a: Option<AutoItem>| {
            a.map(|a| AutoItem {
                location: Some("InAdditionalSubmenu"),
                ..a
            })
        };
        out.bar = [
            b(&format!("Добавить{n}"), "Добавить", "Add"),
            b(&format!("Скопировать{n}"), "Скопировать", "Copy"),
            b(&format!("Изменить{n}"), "Изменить", "Change"),
            b(&format!("Удалить{n}"), "Удалить", "Delete"),
            b(
                &format!("ЗакончитьРедактирование{n}"),
                "Закончить редактирование",
                "EndEdit",
            ),
            in_submenu(b(
                &format!("ПоискПоТекущемуЗначению{n}"),
                "Найти по текущему значению",
                "FindByCurrentValue",
            )),
            in_submenu(b(&format!("Найти{n}"), "Найти...", "Find")),
            in_submenu(b(
                &format!("ОтменитьПоиск{n}"),
                "Отменить поиск",
                "CancelSearch",
            )),
            Some(AutoItem::hidden(format!("{name}НайтиВезде{n}"))),
            compact(g("Переместить", "Переместить", moves(""))),
            g(
                "Сортировка",
                "Сортировка",
                vec![
                    b(
                        "СортироватьСписокПоВозрастанию",
                        "Сортировать по возрастанию",
                        "SortListAsc",
                    ),
                    b(
                        "СортироватьСписокПоУбыванию",
                        "Сортировать по убыванию",
                        "SortListDesc",
                    ),
                    b("ВывестиСписок", "Вывести список...", "OutputList"),
                ],
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    if s.platform && !section {
        let placed = |a: Option<AutoItem>| a.map(|a| AutoItem { search: true, ..a });
        let filled = [s.menu, s.bar].iter().filter(|f| **f).count();
        let n = if filled == 0 {
            String::new()
        } else {
            filled.to_string()
        };
        let everywhere = Some(AutoItem::hidden(format!("{name}НайтиВезде{n}")));
        out.search_control = [
            placed(b(
                &format!("ПоискПоТекущемуЗначению{n}"),
                "",
                "FindByCurrentValue",
            )),
            placed(b(&format!("Найти{n}"), "", "Find")),
            everywhere,
            placed(b(&format!("ОтменитьПоиск{n}"), "", "CancelSearch")),
        ]
        .into_iter()
        .flatten()
        .collect();
    }
    if section {
        let mut control = search("2", false, "");
        control.insert(2, Some(AutoItem::hidden(format!("{name}ПоискСкрытая3"))));
        out.search_control = if s.sc_low {
            section_search_control_low(name, &b, &g, control, moves(""))
        } else {
            control.into_iter().flatten().collect()
        };
    }
    drop_own_commands(&mut out.bar, id, &s.bar_own);
    drop_own_commands(&mut out.search_control, id, &s.sc_own);
    out
}

fn drop_own_commands(items: &mut Vec<AutoItem>, id: i32, own: &[String]) {
    if own.is_empty() {
        return;
    }
    let commands: Vec<String> = own
        .iter()
        .filter_map(|m| TABLE_COMMANDS.iter().find(|(n, _)| n == m))
        .map(|(_, u)| format!("{id}:{u}"))
        .collect();
    fn walk(items: &mut Vec<AutoItem>, commands: &[String]) {
        items.retain(|a| !a.command.as_ref().is_some_and(|c| commands.contains(c)));
        for a in items.iter_mut() {
            walk(&mut a.children, commands);
        }
    }
    walk(items, &commands);
}

type GroupMaker<'a> = &'a dyn Fn(&str, &str, Vec<Option<AutoItem>>) -> Option<AutoItem>;

fn value_table_taxi(
    name: &str,
    id: i32,
    s: &TableShape,
    b: &dyn Fn(&str, &str, &str) -> Option<AutoItem>,
    g: GroupMaker<'_>,
    out: &mut TableItems,
) {
    const CHOOSE: &str = "8969c93a-23e5-4bef-941d-aaef315858d2";
    let multi_row = !s.single_row;
    let bar_like = |n: &str, low: bool, search_n: &str, in_bar: bool| -> Vec<AutoItem> {
        let hide = |a: Option<AutoItem>| {
            a.map(|a| AutoItem {
                invisible: low,
                ..a
            })
        };
        let hb =
            |base: &str, title: &str, command: &str| hide(b(&format!("{base}{n}"), title, command));
        let mut items: Vec<Option<AutoItem>> = Vec::new();
        if s.choice && !s.excluded.iter().any(|e| e == "Choose") {
            items.push(hide(Some(AutoItem {
                command: Some(format!("{id}:{CHOOSE}")),
                ..AutoItem::button(format!("{name}Выбрать{n}"), "Выбрать")
            })));
        }
        if s.change_row_set {
            items.push(hb("Добавить", "Добавить", "Add"));
            items.push(hb("Скопировать", "Скопировать", "Copy"));
        }
        items.push(hb("Изменить", "Изменить", "Change"));
        if s.change_row_set {
            items.push(hb("Удалить", "Удалить", "Delete"));
        }
        items.push(hb(
            "ЗакончитьРедактирование",
            "Закончить редактирование",
            "EndEdit",
        ));
        items.extend(value_table_search(name, b, search_n, in_bar));
        if multi_row {
            items.push(Some(AutoItem::hidden(format!(
                "{name}ПоказатьМножественныйВыбор{n}"
            ))));
        }
        if s.change_row_order {
            items.push(Some(AutoItem::hidden(format!(
                "{name}ПоказатьПеретаскиваниеСтрок{n}"
            ))));
        }
        let moves = if s.change_row_order {
            vec![
                hb("ПереместитьВверх", "Переместить вверх", "MoveUp"),
                hb("ПереместитьВниз", "Переместить вниз", "MoveDown"),
            ]
        } else {
            Vec::new()
        };
        let mut moves_group = g(&format!("Переместить{n}"), "Переместить", moves);
        if let Some(m) = moves_group.as_mut() {
            m.compact = true;
        }
        items.push(moves_group);
        let mut sorting = Vec::new();
        if s.change_row_order {
            sorting.push(hb(
                "СортироватьСписокПоВозрастанию",
                "Сортировать по возрастанию",
                "SortListAsc",
            ));
            sorting.push(hb(
                "СортироватьСписокПоУбыванию",
                "Сортировать по убыванию",
                "SortListDesc",
            ));
        }
        sorting.push(hb("ВывестиСписок", "Вывести список...", "OutputList"));
        items.push(g(&format!("Сортировка{n}"), "Сортировка", sorting));
        if s.data == TableData::ValueTree {
            let views = [
                hb("Список", "Список", "List"),
                hb(
                    "ИерархическийСписок",
                    "Иерархический список",
                    "HierarchicalList",
                ),
                hb("Дерево", "Дерево", "Tree"),
            ];
            items.push(Some(AutoItem {
                picture: Some("v8res://basic/_lineItemFolderFill.zip"),
                ..AutoItem::group(
                    format!("{name}РежимПросмотра{n}"),
                    "Popup",
                    "Режим просмотра",
                    views.into_iter().flatten().collect(),
                )
            }));
        }
        items.into_iter().flatten().collect()
    };
    let search_suffix = |filled: usize| {
        if filled == 0 {
            String::new()
        } else {
            filled.to_string()
        }
    };
    let filled_menu = usize::from(s.menu);
    if s.bar {
        out.bar = bar_like("", false, &search_suffix(filled_menu), true);
    }
    let bar_n = if s.bar { "1" } else { "" };
    let sc_n = search_suffix(filled_menu + usize::from(s.bar));
    out.search_control = if s.sc_low {
        bar_like(bar_n, true, &sc_n, false)
    } else {
        value_table_search(name, b, &sc_n, false)
            .into_iter()
            .flatten()
            .collect()
    };
}

fn value_table_search(
    name: &str,
    b: &dyn Fn(&str, &str, &str) -> Option<AutoItem>,
    n: &str,
    in_bar: bool,
) -> Vec<Option<AutoItem>> {
    let t = |x: &'static str| if in_bar { x } else { "" };
    let placed = |a: Option<AutoItem>| {
        a.map(|a| {
            if in_bar {
                AutoItem {
                    location: Some("InAdditionalSubmenu"),
                    ..a
                }
            } else {
                AutoItem {
                    search: true,
                    invisible: false,
                    ..a
                }
            }
        })
    };
    let mut v = vec![
        placed(b(
            &format!("ПоискПоТекущемуЗначению{n}"),
            t("Найти по текущему значению"),
            "FindByCurrentValue",
        )),
        placed(b(&format!("Найти{n}"), t("Расширенный поиск"), "Find")),
    ];
    if !in_bar {
        v.push(Some(AutoItem::hidden(format!("{name}ИсторияПоиска{n}"))));
    }
    v.push(placed(b(
        &format!("ОтменитьПоиск{n}"),
        t("Отменить поиск"),
        "CancelSearch",
    )));
    v
}

fn section_search_control_low(
    name: &str,
    b: &dyn Fn(&str, &str, &str) -> Option<AutoItem>,
    g: GroupMaker<'_>,
    search: Vec<Option<AutoItem>>,
    moves: Vec<Option<AutoItem>>,
) -> Vec<AutoItem> {
    fn hide(a: Option<AutoItem>) -> Option<AutoItem> {
        a.map(|a| AutoItem {
            invisible: true,
            ..a
        })
    }
    let renamed = |a: Option<AutoItem>| {
        a.map(|mut a| {
            a.name.push('1');
            a
        })
    };
    let hb = |n: &str, t: &str, c: &str| hide(b(&format!("{n}1"), t, c));
    let mut out = vec![
        hb("Добавить", "Добавить", "Add"),
        hb("Скопировать", "Скопировать", "Copy"),
        hb("Изменить", "Изменить", "Change"),
        hb("Удалить", "Удалить", "Delete"),
        hb(
            "ЗакончитьРедактирование",
            "Закончить редактирование",
            "EndEdit",
        ),
        Some(AutoItem::hidden(format!("{name}ПоискСкрытая4"))),
        Some(AutoItem::hidden(format!("{name}ПоискСкрытая5"))),
        g("Поиск1", "Поиск", search),
    ];
    let mut moves_group = g(
        "Переместить1",
        "Переместить",
        moves.into_iter().map(|a| hide(renamed(a))).collect(),
    );
    if let Some(m) = moves_group.as_mut() {
        m.compact = true;
    }
    out.push(moves_group);
    out.push(g(
        "Сортировка1",
        "Сортировка",
        vec![
            hb(
                "СортироватьСписокПоВозрастанию",
                "Сортировать по возрастанию",
                "SortListAsc",
            ),
            hb(
                "СортироватьСписокПоУбыванию",
                "Сортировать по убыванию",
                "SortListDesc",
            ),
            hb(
                "ОчиститьОформлениеОтметокТаблицы",
                "Очистить оформление отметок таблицы",
                "ClearMarks",
            ),
            hb("ВывестиСписок", "Вывести список...", "OutputList"),
        ],
    ));
    out.into_iter().flatten().collect()
}

fn non_dlist_table_items_85(name: &str, id: i32, s: &TableShape) -> TableItems {
    const BAR: &str = "InCommandBar";
    const MORE: &str = "InAdditionalSubmenu";

    let mut taken = s.taken_names.clone();
    let uniquify = |taken: &mut std::collections::HashSet<String>, base: String| -> String {
        let folded = bsl_prim::fold_name(&base);
        if taken.insert(folded) {
            return base;
        }
        let mut n = 1usize;
        loop {
            let cand = format!("{base}{n}");
            if taken.insert(bsl_prim::fold_name(&cand)) {
                return cand;
            }
            n += 1;
        }
    };

    let is_excluded = |cmd: &str| {
        s.excluded
            .iter()
            .any(|e| e == cmd || (cmd == "ClearMarks" && e == "ClearTableMarksAppearance"))
    };

    let cmd_uuid = |cmd: &str| -> Option<&'static str> {
        TABLE_COMMANDS
            .iter()
            .find(|(c, _)| *c == cmd)
            .map(|(_, u)| *u)
            .or(match cmd {
                "Choose" => Some("8969c93a-23e5-4bef-941d-aaef315858d2"),
                "List" => Some("0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc"),
                "HierarchicalList" => Some("01833a5a-6553-4c49-b445-095018107bb5"),
                "Tree" => Some("05468165-f954-45a5-84f2-6641c51f9f23"),
                _ => None,
            })
    };

    #[allow(clippy::too_many_arguments)]
    let btn = |taken: &mut std::collections::HashSet<String>,
               own: &[String],
               add_ctx: bool,
               ru_name: &str,
               title: &str,
               cmd: &str,
               loc: Option<&'static str>,
               p3_drop: bool|
     -> Option<AutoItem> {
        if own
            .iter()
            .any(|m| m == cmd || (cmd == "ClearMarks" && m == "ClearTableMarksAppearance"))
        {
            return None;
        }
        let base = if add_ctx {
            format!("{name}КонтекстноеМеню{ru_name}")
        } else {
            format!("{name}{ru_name}")
        };
        let nm = uniquify(taken, base);
        if p3_drop || is_excluded(cmd) {
            return Some(AutoItem::hidden(nm));
        }
        let uuid = cmd_uuid(cmd)?;
        Some(AutoItem {
            command: Some(format!("{id}:{uuid}")),
            location: loc,
            ..AutoItem::button(nm, title)
        })
    };

    let grp = |taken: &mut std::collections::HashSet<String>,
               add_ctx: bool,
               ru_name: &str,
               title: &str,
               compact: bool,
               children: Vec<Option<AutoItem>>|
     -> AutoItem {
        let base = if add_ctx {
            format!("{name}КонтекстноеМеню{ru_name}")
        } else {
            format!("{name}{ru_name}")
        };
        let nm = uniquify(taken, base);
        AutoItem {
            compact,
            ..AutoItem::group(
                nm,
                "ButtonGroup",
                title,
                children.into_iter().flatten().collect(),
            )
        }
    };

    let find_title = match s.data {
        TableData::Section | TableData::ValueTable => "Расширенный поиск",
        _ => "Найти...",
    };

    let fill_search = |mode: u8,
                       taken: &mut std::collections::HashSet<String>,
                       own: &[String]|
     -> Vec<Option<AutoItem>> {
        let mut out = Vec::new();
        let loc = if mode == 0 { Some(MORE) } else { Some(BAR) };
        if mode != 0 {
            out.push(btn(
                taken,
                own,
                false,
                "ПоискПоТекущемуЗначению",
                if mode == 2 {
                    ""
                } else {
                    "Найти по текущему значению"
                },
                "FindByCurrentValue",
                loc,
                false,
            ));
        }
        if mode != 1 {
            out.push(btn(
                taken,
                own,
                false,
                "Найти",
                if mode == 2 { "" } else { find_title },
                "Find",
                loc,
                false,
            ));
        }
        if mode == 2 {
            out.push(btn(
                taken,
                own,
                false,
                "ИсторияПоиска",
                "",
                "SearchHistory",
                loc,
                true,
            ));
        }
        out.push(btn(
            taken,
            own,
            false,
            "ОтменитьПоиск",
            if mode == 2 {
                ""
            } else {
                "Отменить поиск"
            },
            "CancelSearch",
            loc,
            false,
        ));
        out
    };

    let mut out = TableItems::default();
    let multi = !s.single_row;
    let crs = s.change_row_set;
    let cro = s.change_row_order;

    if s.menu {
        let own = &s.menu_own;
        let mut menu: Vec<Option<AutoItem>> = Vec::new();
        if s.choice {
            menu.push(btn(
                &mut taken,
                own,
                true,
                "Выбрать",
                "Выбрать",
                "Choose",
                None,
                false,
            ));
        }
        if crs {
            menu.push(btn(
                &mut taken,
                own,
                true,
                "Скопировать",
                "Скопировать",
                "Copy",
                None,
                false,
            ));
        }
        menu.push(btn(
            &mut taken,
            own,
            true,
            "Изменить",
            "Изменить",
            "Change",
            None,
            false,
        ));
        menu.push(btn(
            &mut taken,
            own,
            true,
            "КопироватьВБуферОбмена",
            "Копировать",
            "CopyToClipboard",
            None,
            false,
        ));
        if crs {
            menu.push(btn(
                &mut taken,
                own,
                true,
                "Удалить",
                "Удалить",
                "Delete",
                None,
                false,
            ));
        }

        match s.data {
            TableData::Section => {
                let mut ch = Vec::new();
                if cro {
                    ch.push(btn(
                        &mut taken,
                        own,
                        true,
                        "ПереместитьВверх",
                        "Переместить вверх",
                        "MoveUp",
                        None,
                        false,
                    ));
                    ch.push(btn(
                        &mut taken,
                        own,
                        true,
                        "ПереместитьВниз",
                        "Переместить вниз",
                        "MoveDown",
                        None,
                        false,
                    ));
                }
                menu.push(Some(grp(
                    &mut taken,
                    true,
                    "Переместить",
                    "Переместить",
                    true,
                    ch,
                )));
            }
            TableData::ValueTable => {
                let ch = vec![
                    btn(
                        &mut taken,
                        own,
                        false,
                        "ПеренестиЭлемент",
                        "",
                        "MoveItem",
                        Some(MORE),
                        true,
                    ),
                    btn(
                        &mut taken,
                        own,
                        false,
                        "ПереместитьВверх",
                        "Переместить вверх",
                        "MoveUp",
                        Some(MORE),
                        false,
                    ),
                    btn(
                        &mut taken,
                        own,
                        false,
                        "ПереместитьВниз",
                        "Переместить вниз",
                        "MoveDown",
                        Some(MORE),
                        false,
                    ),
                ];
                menu.push(Some(grp(
                    &mut taken,
                    false,
                    "Переместить",
                    "Переместить",
                    true,
                    ch,
                )));
            }
            TableData::ValueTree => {
                if cro {
                    let ch = vec![
                        btn(
                            &mut taken,
                            own,
                            true,
                            "ПереместитьВверх",
                            "Переместить вверх",
                            "MoveUp",
                            Some(MORE),
                            false,
                        ),
                        btn(
                            &mut taken,
                            own,
                            true,
                            "ПереместитьВниз",
                            "Переместить вниз",
                            "MoveDown",
                            Some(MORE),
                            false,
                        ),
                    ];
                    menu.push(Some(grp(
                        &mut taken,
                        true,
                        "Переместить",
                        "Переместить",
                        true,
                        ch,
                    )));
                }
            }
            TableData::ValueList => {
                let mut ch = Vec::new();
                if !s.choice {
                    ch.push(btn(
                        &mut taken,
                        own,
                        true,
                        "Подбор",
                        "Подбор",
                        "Pickup",
                        None,
                        false,
                    ));
                }
                ch.push(btn(
                    &mut taken,
                    own,
                    false,
                    "ПереместитьВверх",
                    "Переместить вверх",
                    "MoveUp",
                    Some(MORE),
                    false,
                ));
                ch.push(btn(
                    &mut taken,
                    own,
                    false,
                    "ПереместитьВниз",
                    "Переместить вниз",
                    "MoveDown",
                    Some(MORE),
                    false,
                ));
                menu.push(Some(grp(
                    &mut taken,
                    false,
                    "Переместить",
                    "Переместить",
                    true,
                    ch,
                )));
                if s.check {
                    let checks = vec![
                        btn(
                            &mut taken,
                            own,
                            true,
                            "УстановитьФлажки",
                            "Установить пометки",
                            "CheckAll",
                            None,
                            false,
                        ),
                        btn(
                            &mut taken,
                            own,
                            true,
                            "СнятьФлажки",
                            "Снять пометки",
                            "UncheckAll",
                            None,
                            false,
                        ),
                    ];
                    menu.push(Some(grp(
                        &mut taken,
                        true,
                        "Флажки",
                        "Флажки",
                        false,
                        checks,
                    )));
                }
            }
            _ => {}
        }

        let mut search_ch = fill_search(1, &mut taken, own);
        search_ch.push(btn(
            &mut taken,
            own,
            true,
            "НайтиВезде",
            "Искать везде",
            "SearchEverywhere",
            None,
            false,
        ));
        menu.push(Some(grp(
            &mut taken,
            false,
            "Поиск",
            "Поиск",
            false,
            search_ch,
        )));

        let mut others_ch = Vec::new();
        if multi {
            others_ch.push(btn(
                &mut taken,
                own,
                true,
                "ВыделитьВсе",
                "Выделить все",
                "SelectAll",
                None,
                false,
            ));
        }
        if s.data != TableData::ValueList {
            others_ch.push(btn(
                &mut taken,
                own,
                false,
                "ВывестиСписок",
                "Вывести список...",
                "OutputList",
                Some(MORE),
                false,
            ));
        }
        menu.push(Some(grp(
            &mut taken,
            true,
            "Прочее",
            "Прочее",
            false,
            others_ch,
        )));

        out.context_menu = menu.into_iter().flatten().collect();
    }

    if s.bar {
        let own = &s.bar_own;
        let mut bar: Vec<Option<AutoItem>> = Vec::new();

        match s.data {
            TableData::Section => {
                if s.choice {
                    bar.push(btn(
                        &mut taken,
                        own,
                        false,
                        "Выбрать",
                        "Выбрать",
                        "Choose",
                        None,
                        false,
                    ));
                }
            }
            TableData::ValueTable => {
                let mut sch = fill_search(0, &mut taken, own);
                sch.push(btn(
                    &mut taken,
                    own,
                    true,
                    "НайтиВезде",
                    "Искать везде",
                    "SearchEverywhere",
                    None,
                    false,
                ));
                bar.push(Some(grp(&mut taken, false, "Поиск", "Поиск", false, sch)));
            }
            TableData::ValueTree | TableData::ValueList => {
                bar.extend(fill_search(0, &mut taken, own));
            }
            _ => {}
        }

        let add_loc = if s.data == TableData::ValueList {
            None
        } else {
            Some(BAR)
        };
        let add_ch = if crs {
            vec![btn(
                &mut taken,
                own,
                false,
                "Добавить",
                "Добавить",
                "Add",
                add_loc,
                false,
            )]
        } else {
            Vec::new()
        };
        bar.push(Some(grp(
            &mut taken,
            false,
            "ГруппаКомандТаблица",
            "Редактирование",
            false,
            add_ch,
        )));

        if s.data == TableData::ValueList && !s.choice {
            bar.push(btn(
                &mut taken,
                own,
                false,
                "Подбор",
                "Подбор",
                "Pickup",
                None,
                false,
            ));
        }

        let move_ch = if cro {
            vec![
                btn(
                    &mut taken,
                    own,
                    false,
                    "ПеренестиЭлемент",
                    "",
                    "MoveItem",
                    Some(BAR),
                    true,
                ),
                btn(
                    &mut taken,
                    own,
                    false,
                    "ПереместитьВверх",
                    "Переместить вверх",
                    "MoveUp",
                    Some(BAR),
                    false,
                ),
                btn(
                    &mut taken,
                    own,
                    false,
                    "ПереместитьВниз",
                    "Переместить вниз",
                    "MoveDown",
                    Some(BAR),
                    false,
                ),
            ]
        } else {
            Vec::new()
        };
        bar.push(Some(grp(
            &mut taken,
            false,
            "Переместить",
            "Переместить",
            true,
            move_ch,
        )));

        if s.data == TableData::ValueTree {
            let vm_nm = uniquify(&mut taken, format!("{name}РежимПросмотра"));
            let vm_ch: Vec<AutoItem> = [
                btn(
                    &mut taken,
                    own,
                    false,
                    "Список",
                    "Список",
                    "List",
                    None,
                    false,
                ),
                btn(
                    &mut taken,
                    own,
                    false,
                    "ИерархическийСписок",
                    "Иерархический список",
                    "HierarchicalList",
                    None,
                    false,
                ),
                btn(
                    &mut taken,
                    own,
                    false,
                    "Дерево",
                    "Дерево",
                    "Tree",
                    None,
                    false,
                ),
            ]
            .into_iter()
            .flatten()
            .collect();
            bar.push(Some(AutoItem {
                picture: Some("v8res://basic/_lineItemFolderFill.zip"),
                ..AutoItem::group(vm_nm, "Popup", "Режим просмотра", vm_ch)
            }));
        }

        let sort_loc = match s.data {
            TableData::Section | TableData::ValueList => Some(MORE),
            _ => None,
        };
        let out_loc = if s.data == TableData::Section {
            Some(MORE)
        } else {
            None
        };
        let emit_output = |taken: &mut std::collections::HashSet<String>| {
            let ch = vec![btn(
                taken,
                own,
                false,
                "ВывестиСписок",
                "Вывести список...",
                "OutputList",
                out_loc,
                false,
            )];
            grp(
                taken,
                false,
                "ГруппаКомандНастройкиИВывод",
                "Редактирование",
                false,
                ch,
            )
        };
        let emit_sorting = |taken: &mut std::collections::HashSet<String>| {
            let ch = if cro {
                vec![
                    btn(
                        taken,
                        own,
                        false,
                        "СортироватьСписокПоВозрастанию",
                        "Сортировать по возрастанию",
                        "SortListAsc",
                        sort_loc,
                        false,
                    ),
                    btn(
                        taken,
                        own,
                        false,
                        "СортироватьСписокПоУбыванию",
                        "Сортировать по убыванию",
                        "SortListDesc",
                        sort_loc,
                        false,
                    ),
                ]
            } else {
                Vec::new()
            };
            grp(taken, false, "Сортировка", "Сортировка", false, ch)
        };
        match s.data {
            TableData::Section | TableData::ValueTable => {
                bar.push(Some(emit_output(&mut taken)));
                bar.push(Some(emit_sorting(&mut taken)));
            }
            TableData::ValueTree => {
                bar.push(Some(emit_sorting(&mut taken)));
                bar.push(Some(emit_output(&mut taken)));
            }
            TableData::ValueList => {
                bar.push(Some(emit_sorting(&mut taken)));
            }
            _ => {}
        }

        let mut edit_ch = Vec::new();
        if crs {
            edit_ch.push(btn(
                &mut taken,
                own,
                false,
                "Скопировать",
                "Скопировать",
                "Copy",
                Some(MORE),
                false,
            ));
        }
        edit_ch.push(btn(
            &mut taken,
            own,
            false,
            "Изменить",
            "Изменить",
            "Change",
            Some(MORE),
            false,
        ));
        edit_ch.push(btn(
            &mut taken,
            own,
            false,
            "КопироватьВБуферОбмена",
            "Копировать",
            "CopyToClipboard",
            Some(MORE),
            false,
        ));
        if crs {
            edit_ch.push(btn(
                &mut taken,
                own,
                false,
                "Удалить",
                "Удалить",
                "Delete",
                Some(MORE),
                false,
            ));
        }
        edit_ch.push(btn(
            &mut taken,
            own,
            false,
            "ЗакончитьРедактирование",
            "Закончить редактирование",
            "EndEdit",
            Some(MORE),
            false,
        ));
        bar.push(Some(grp(
            &mut taken,
            false,
            "Редактирование",
            "Редактирование",
            false,
            edit_ch,
        )));

        if s.data == TableData::ValueList && s.check {
            let checks = vec![
                btn(
                    &mut taken,
                    own,
                    false,
                    "УстановитьФлажки",
                    "Установить пометки",
                    "CheckAll",
                    Some(MORE),
                    false,
                ),
                btn(
                    &mut taken,
                    own,
                    false,
                    "СнятьФлажки",
                    "Снять пометки",
                    "UncheckAll",
                    Some(MORE),
                    false,
                ),
            ];
            bar.push(Some(grp(
                &mut taken,
                false,
                "Флажки",
                "Флажки",
                false,
                checks,
            )));
        }

        if multi {
            bar.push(btn(
                &mut taken,
                own,
                false,
                "ПоказатьМножественноеВыделение",
                "",
                "ShowMultipleSelection",
                None,
                true,
            ));
        }
        if cro {
            bar.push(btn(
                &mut taken,
                own,
                false,
                "ПоказатьПеремещениеСтрок",
                "",
                "ShowRowRearrangement",
                None,
                true,
            ));
        }

        if s.data == TableData::Section {
            bar.extend(fill_search(0, &mut taken, own));
        }

        if s.data != TableData::ValueList {
            let clear_ch = vec![btn(
                &mut taken,
                own,
                false,
                "ОчиститьОформлениеОтметокТаблицы",
                "Очистить оформление отметок таблицы",
                "ClearMarks",
                None,
                false,
            )];
            bar.push(Some(grp(
                &mut taken,
                false,
                "КомандыОчистка",
                "Редактирование",
                false,
                clear_ch,
            )));
        }

        if multi {
            let sel_loc = if s.data == TableData::Section {
                Some(MORE)
            } else {
                None
            };
            let sel_ch = vec![btn(
                &mut taken,
                own,
                false,
                "ВыделитьВсе",
                "Выделить все",
                "SelectAll",
                sel_loc,
                false,
            )];
            bar.push(Some(grp(
                &mut taken,
                true,
                "Прочее",
                "Прочее",
                false,
                sel_ch,
            )));
        }

        out.bar = bar.into_iter().flatten().collect();
    }

    let sc_own = &s.sc_own;
    if s.data == TableData::ValueTable {
        let mut sch = fill_search(2, &mut taken, sc_own);
        sch.push(btn(
            &mut taken,
            sc_own,
            true,
            "НайтиВезде",
            "Искать везде",
            "SearchEverywhere",
            None,
            false,
        ));
        out.search_control = vec![grp(&mut taken, false, "Поиск", "Поиск", false, sch)];
    } else {
        out.search_control = fill_search(2, &mut taken, sc_own)
            .into_iter()
            .flatten()
            .collect();
    }

    out
}

pub(crate) struct CommandRights {
    pub command: &'static str,
    pub button: &'static str,
    pub rights: &'static [&'static str],
    pub any: bool,
    pub configuration: bool,
    pub condition: Option<(&'static str, bool)>,
}

const fn cr(
    command: &'static str,
    button: &'static str,
    rights: &'static [&'static str],
) -> CommandRights {
    CommandRights {
        command,
        button,
        rights,
        any: false,
        configuration: false,
        condition: None,
    }
}

pub(crate) const FIXED_ROWS: &[&str] = &[
    "Create",
    "CreateFolder",
    "Copy",
    "SetDeletionMark",
    "Delete",
    "DeleteRecord",
    "MoveItem",
];

pub(crate) const LIST_COMMAND_RIGHTS: &[CommandRights] = &[
    cr("Create", "Создать", &["InteractiveInsert", "Update"]),
    cr("CreateFolder", "СоздатьГруппу", &["InteractiveInsert"]),
    cr("Copy", "Скопировать", &["InteractiveInsert", "Update"]),
    cr("Change", "Изменить", &["View"]),
    CommandRights {
        any: true,
        condition: Some(("InteractiveSetDeletionMark", true)),
        ..cr(
            "SetDeletionMark",
            "УстановитьПометкуУдаления",
            &["InteractiveSetDeletionMark", "InteractiveClearDeletionMark"],
        )
    },
    CommandRights {
        condition: Some(("InteractiveSetDeletionMark", true)),
        ..cr("Delete", "Удалить", &["InteractiveDelete"])
    },
    CommandRights {
        condition: Some(("InteractiveSetDeletionMark", false)),
        ..cr("DeleteRecord", "Удалить", &["InteractiveDelete", "Update"])
    },
    cr("MoveItem", "ПеренестиЭлемент", &["Update"]),
    cr("Post", "Провести", &["InteractivePosting"]),
    cr(
        "UndoPosting",
        "ОтменаПроведения",
        &["InteractiveUndoPosting"],
    ),
    cr("ChangeHistory", "ИсторияИзменений", &["ViewDataHistory"]),
    CommandRights {
        configuration: true,
        ..cr(
            "LoadDynamicListSettings",
            "ЗагрузитьНастройкиДинамическогоСписка",
            &["SaveUserData"],
        )
    },
    CommandRights {
        configuration: true,
        ..cr(
            "SaveDynamicListSettings",
            "СохранитьНастройкиДинамическогоСписка",
            &["SaveUserData"],
        )
    },
    CommandRights {
        configuration: true,
        ..cr("OutputList", "ВывестиСписок", &["Output"])
    },
];

pub(crate) fn command_allowed(
    c: &CommandRights,
    kind: MdKind,
    has: &mut dyn FnMut(&str, bool) -> bool,
) -> bool {
    let applicable =
        |name: &str| md_model::parts::Right::from_name(name).is_some_and(|r| r.is_applicable(kind));
    if let Some((right, wanted)) = c.condition
        && applicable(right) != wanted
    {
        return true;
    }
    if c.any {
        return c.rights.iter().any(|r| has(r, c.configuration));
    }
    match c.rights.iter().find(|r| c.configuration || applicable(r)) {
        Some(r) => has(r, c.configuration),
        None => true,
    }
}

pub(crate) fn drop_denied(items: &mut Vec<AutoItem>, prefixes: &[String], denied: &[&'static str]) {
    let names: Vec<String> = LIST_COMMAND_RIGHTS
        .iter()
        .filter(|c| denied.contains(&c.command))
        .flat_map(|c| prefixes.iter().map(move |p| format!("{p}{}", c.button)))
        .collect();
    items.retain_mut(|a| {
        if names.contains(&a.name) {
            return false;
        }
        if !a.children.is_empty() {
            drop_denied(&mut a.children, prefixes, denied);
            return !a.children.is_empty();
        }
        true
    });
}
