pub type Text = (&'static str, &'static str);

pub const ROOT_SECTION: Text = ("backend:IDS_ROOT_ITEM83_TEXT", "Главное");
pub const DESKTOP: Text = ("backend:IDS_ROOT_ITEM_TEXT", "Рабочий стол");
pub const LICENSE_NOT_CHECKED: Text = (
    "backbas:IDS_LICENSEBASECFG_ABOUT_CONFIG_NOTCHECKED",
    "Проверка лицензионного использования не выполнялась",
);
pub const COMPRESS_ZSTD: Text = ("mngcore:IDS_TRAFFIC_CMPS_LEVEL_ZSTD", "сжатие: ZSTD");
pub const COMPRESS_DEFLATE: Text = ("mngcore:IDS_TRAFFIC_CMPS_LEVEL_DEFLATE", "сжатие: обычное");
pub const COMPRESS_NONE: Text = ("mngcore:IDS_TRAFFIC_CMPS_LEVEL_NONE", "без сжатия");

pub const NAVIGATOR_GROUP: Text = ("mngcore:IDS_CMD_USUAL", "Обычное");
pub const TOOLS_GROUP: Text = ("frame:IDS_CATEGORY_TOOLS", "Сервис");
pub const IMPORTANT_GROUP: Text = (
    "mngcore:IDS_MNGGROUP_NAVIGATOR_IMPORTANT",
    "Важное\nВажное\nВажное",
);
pub const SEE_ALSO_GROUP: Text = (
    "mngcore:IDS_MNGGROUP_NAVIGATOR_SEEALSO",
    "См. также\nСмотри также\nСмотри также",
);
pub const CREATE_GROUP: Text = (
    "mngcore:IDS_MNGGROUP_ACTIONPANEL_ADD",
    "Создать\nСоздать\nСоздать",
);
pub const REPORTS_GROUP: Text = (
    "mngcore:IDS_MNGGROUP_ACTIONPANEL_REPORTS",
    "Отчеты\nОтчеты\nОтчеты",
);
pub const CREATE_COMMAND: Text = (
    "basic:IDS_MNGCMD_REFERENCEMDCLASS_OPENFORMNEWITEM",
    "%s: создать\n%s",
);

pub const AUTH_FAILED: Text = (
    "vrscore:IDS_ERR_PAYMENTREQUIRED",
    "Неверно указан пользователь или пароль",
);
pub const SESSION_ERROR: Text = ("vrscore:IDS_ERR_SESSION_ERROR", "Ошибка работы сеанса");
pub const SEANCE_NOT_FOUND: Text = (
    "backbas:IDS_ERROR_SEANCENOTFOUND",
    "Сеанс отсутствует или удален",
);
pub const REQUEST_FAILED: Text = (
    "vrscore:IDS_ERR_DEFAULT_2",
    "Ошибка при выполнении запроса %s к ресурсу %s:",
);

pub const ALL: [Text; 17] = [
    ROOT_SECTION,
    DESKTOP,
    NAVIGATOR_GROUP,
    TOOLS_GROUP,
    IMPORTANT_GROUP,
    SEE_ALSO_GROUP,
    CREATE_GROUP,
    REPORTS_GROUP,
    CREATE_COMMAND,
    LICENSE_NOT_CHECKED,
    COMPRESS_ZSTD,
    COMPRESS_DEFLATE,
    COMPRESS_NONE,
    AUTH_FAILED,
    SESSION_ERROR,
    SEANCE_NOT_FOUND,
    REQUEST_FAILED,
];

pub fn request_failed(method: &str, path: &str) -> String {
    text(REQUEST_FAILED)
        .replacen("%s", method, 1)
        .replacen("%s", path, 1)
}

pub fn text(t: Text) -> &'static str {
    t.1
}

pub fn line(t: Text, n: usize) -> &'static str {
    t.1.split('\n')
        .nth(n)
        .or_else(|| t.1.split('\n').next())
        .unwrap_or_default()
}

pub const MAIN_SECTION_ZIP: &[u8] = include_bytes!("../../data/thin/_mainSection.zip");
