use std::io::Read;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("SQL support check I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid SQL support check output: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported SQL system data: {0}")]
    Unsupported(&'static str),
    #[error("{}", .0.join("; "))]
    Found(Vec<String>),
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Flags {
    pub(crate) users: u8,
    pub(crate) legacy_users: u8,
    pub(crate) policies: u8,
    pub(crate) compromised: u8,
    pub(crate) auth_keys: u8,
    pub(crate) storage_content: u8,
    pub(crate) storage_version: u8,
    pub(crate) external_stores: u8,
    pub(crate) external_blobs: u8,
    pub(crate) config_cas: u8,
    pub(crate) config_cas_save: u8,
    pub(crate) schema_unstable: u8,
    pub(crate) version_unverified: u8,
    #[serde(default)]
    pub(crate) ib_version_rows: Option<i64>,
    #[serde(default)]
    pub(crate) ib_version: Option<i64>,
    #[serde(default)]
    pub(crate) platform_version_req: Option<i64>,
}

pub const VERIFIED_IB_VERSION: (i64, i64) = (7, 80313);

pub const PUBLIC_IB_VERSIONS: &[(i64, i64)] = &[
    (0, 80214),
    (2, 80306),
    (3, 80308),
    (4, 80310),
    (5, 80311),
    (6, 80312),
    VERIFIED_IB_VERSION,
];

pub fn public_ib_version(rows: i64, version: Option<i64>, required: Option<i64>) -> bool {
    rows == 1
        && PUBLIC_IB_VERSIONS
            .iter()
            .any(|&(v, r)| version == Some(v) && required == Some(r))
}

fn version_text(flags: &Flags, accepted: &[(i64, i64)]) -> String {
    let Some(rows) = flags.ib_version_rows else {
        return "infobase version is not verified".to_owned();
    };
    let value = |v: Option<i64>| v.map_or_else(|| "NULL".to_owned(), |v| v.to_string());
    let found = match rows {
        0 => "таблица IBVersion базы пуста".to_owned(),
        1 => format!(
            "в таблице IBVersion базы IBVersion = {}, PlatformVersionReq = {}",
            value(flags.ib_version),
            value(flags.platform_version_req)
        ),
        rows => format!(
            "в таблице IBVersion базы строк: {rows} (первая: IBVersion = {}, PlatformVersionReq = {})",
            value(flags.ib_version),
            value(flags.platform_version_req)
        ),
    };
    if let [(version, required)] = accepted {
        return format!(
            "{found}, а поддерживается только одна строка \
с IBVersion = {version} и PlatformVersionReq = {required}: так у всех проверенных копий, и все они записаны платформой 8.5.1. \
По названиям полей это версия формата хранения базы и наименьшая версия платформы, которая её откроет \
(80313 = 8.3.13); что значат другие значения, не установлено. Копии с платформы 8.3.x пока не проверены, \
с другими значениями IBVersion они не поддерживаются"
        );
    }
    let pairs: Vec<String> = accepted
        .iter()
        .map(|(version, required)| format!("{version}/{required}"))
        .collect();
    format!(
        "{found}, а поддерживается только одна строка, и только с теми парами IBVersion/PlatformVersionReq, \
для которых DT сверен с нативной выгрузкой базы: {}. По названиям полей это версия формата хранения базы и \
наименьшая версия платформы, которая её откроет (80306 = 8.3.6); с другими значениями DT не проверен",
        pairs.join(", ")
    )
}

pub fn read_support(input: impl Read) -> Result<(), Error> {
    let flags = read_support_for_separated_users(input)?;
    if flags.users_present {
        return Err(Error::Unsupported("users"));
    }
    if flags.legacy_users_present {
        return Err(Error::Unsupported("legacy users.usr"));
    }
    Ok(())
}

pub struct UsersPresence {
    pub users_present: bool,
    pub legacy_users_present: bool,
}

pub struct PublicSupportPresence {
    pub users_present: bool,
    pub legacy_users_present: bool,
    pub config_cas_present: bool,
    pub password_policies_present: bool,
    pub legacy_column_types: bool,
    pub format_82: bool,
}

pub const FORMAT_82_IB_VERSION: i64 = 0;

pub const LEGACY_TYPES_IB_VERSION: i64 = 2;

pub fn read_support_findings(input: impl Read) -> Result<Result<UsersPresence, Error>, Error> {
    found_as_value(read_support_for_separated_users(input))
}

pub fn read_support_findings_public(
    input: impl Read,
    has_extension_storage: bool,
) -> Result<Result<PublicSupportPresence, Error>, Error> {
    found_as_value(read_support_public(input, has_extension_storage))
}

pub fn read_extensions_ngs(
    input: impl Read,
    expected_tables: &[&str],
) -> Result<Vec<String>, Error> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Row {
        name: String,
        ngs_nonempty: u8,
    }
    let mut bytes = Vec::new();
    input.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err(Error::Unsupported(
            "extension state check output limit exceeded",
        ));
    }
    bytes.retain(|&b| b != b'\r' && b != b'\n');
    let rows: Vec<Row> = serde_json::from_slice(&bytes)?;
    if rows.len() != expected_tables.len() {
        return Err(Error::Unsupported("unexpected extension state row count"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut nonempty = Vec::new();
    for row in rows {
        if row.ngs_nonempty > 1 {
            return Err(Error::Unsupported("invalid extension state flag"));
        }
        let folded = row.name.to_ascii_lowercase();
        if !expected_tables
            .iter()
            .any(|expected| expected.eq_ignore_ascii_case(&row.name))
            || !seen.insert(folded)
        {
            return Err(Error::Unsupported("unexpected extension state table"));
        }
        if row.ngs_nonempty != 0 {
            nonempty.push(row.name);
        }
    }
    nonempty.sort_unstable_by_key(|s| s.to_ascii_lowercase());
    Ok(nonempty)
}

fn found_as_value<T>(result: Result<T, Error>) -> Result<Result<T, Error>, Error> {
    match result {
        Ok(value) => Ok(Ok(value)),
        Err(found @ Error::Found(_)) => Ok(Err(found)),
        Err(other) => Err(other),
    }
}

pub fn read_user_email_count(input: impl Read) -> Result<u64, Error> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Email {
        addresses: u64,
    }
    let mut bytes = Vec::new();
    input.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err(Error::Unsupported("email check output limit exceeded"));
    }
    bytes.retain(|&b| b != b'\r' && b != b'\n');
    let email: Email = serde_json::from_slice(&bytes)?;
    Ok(email.addresses)
}

fn read_flags(input: impl Read) -> Result<Flags, Error> {
    let mut bytes = Vec::new();
    input.take(8193).read_to_end(&mut bytes)?;
    if bytes.len() > 8192 {
        return Err(Error::Unsupported("support output limit exceeded"));
    }
    bytes.retain(|&b| b != b'\r' && b != b'\n');
    let flags: Flags = serde_json::from_slice(&bytes)?;
    if flags.users > 1 || flags.legacy_users > 1 {
        return Err(Error::Unsupported("invalid user presence flags"));
    }
    Ok(flags)
}

fn common_findings(flags: &Flags, public: bool) -> Vec<String> {
    let mut found = Vec::new();
    for (text, flag) in [
        (
            "в базе заданы политики паролей (таблица V8USERPWDPLCS не пуста)",
            if public { 0 } else { flags.policies },
        ),
        (
            "в базе есть список скомпрометированных паролей (таблица V8CMSDPWDS не пуста)",
            flags.compromised,
        ),
        (
            "в базе есть ключи сопоставления пользователей (таблица V8USERSMATKEYS не пуста)",
            flags.auth_keys,
        ),
        (
            "в базе есть данные хранилища двоичных данных (таблица BinaryDataStorageContent не пуста)",
            if public { 0 } else { flags.storage_content },
        ),
        (
            "в базе есть версии хранилища двоичных данных (таблица BinaryDataStorageVersion не пуста)",
            if public { 0 } else { flags.storage_version },
        ),
        (
            "в базе описаны внешние хранилища двоичных данных (таблица ExternalBinDataStrgsList не пуста)",
            flags.external_stores,
        ),
        (
            "в базе есть объекты внешних хранилищ двоичных данных (таблица ExternalBinDataStrgsBList не пуста)",
            flags.external_blobs,
        ),
    ] {
        if flag != 0 {
            found.push(text.to_owned());
        }
    }
    found
}

fn read_support_public(
    input: impl Read,
    has_extension_storage: bool,
) -> Result<PublicSupportPresence, Error> {
    support_public(read_flags(input)?, has_extension_storage)
}

pub(crate) fn support_findings_public(
    flags: Flags,
    has_extension_storage: bool,
) -> Result<Result<PublicSupportPresence, Error>, Error> {
    if flags.users > 1 || flags.legacy_users > 1 {
        return Err(Error::Unsupported("invalid user presence flags"));
    }
    found_as_value(support_public(flags, has_extension_storage))
}

fn support_public(
    flags: Flags,
    has_extension_storage: bool,
) -> Result<PublicSupportPresence, Error> {
    if flags.config_cas > 1 || flags.config_cas_save > 1 {
        return Err(Error::Unsupported("invalid extension presence flags"));
    }
    if flags.policies > 1 {
        return Err(Error::Unsupported("invalid password policy presence flag"));
    }
    let mut found = common_findings(&flags, true);
    if has_extension_storage && flags.config_cas == 0 {
        found.push(
            "в базе есть схема хранения расширений (SchemaStorage SchemaID 1), но таблица ConfigCAS пуста"
                .to_owned(),
        );
    }
    if !has_extension_storage && flags.schema_unstable != 0 {
        found.push(
            "служебная схема базы не в том состоянии, что у проверенных копий (там в SchemaStorage одна строка \
с SchemaID 0 и Status 100, её схема равна единственной строке DBSchema, списки нового поколения пусты)"
                .to_owned(),
        );
    }
    let version_unverified = match flags.ib_version_rows {
        Some(rows) => !public_ib_version(rows, flags.ib_version, flags.platform_version_req),
        None => flags.version_unverified != 0,
    };
    if version_unverified {
        found.push(version_text(&flags, PUBLIC_IB_VERSIONS));
    }
    if let Some(last) = found.last_mut() {
        last.push_str("; DT для такой базы пока не поддерживается");
        return Err(Error::Found(found));
    }
    Ok(PublicSupportPresence {
        users_present: flags.users != 0,
        legacy_users_present: flags.legacy_users != 0,
        config_cas_present: flags.config_cas != 0,
        password_policies_present: flags.policies != 0,
        legacy_column_types: flags.ib_version == Some(LEGACY_TYPES_IB_VERSION),
        format_82: flags.ib_version == Some(FORMAT_82_IB_VERSION),
    })
}

pub fn read_support_for_separated_users(input: impl Read) -> Result<UsersPresence, Error> {
    let flags = read_flags(input)?;
    let mut found = common_findings(&flags, false);
    match (flags.config_cas != 0, flags.config_cas_save != 0) {
        (false, false) => {}
        (cas, save) => found.push(format!(
            "в базе есть расширения конфигурации (не пусты таблицы: {})",
            match (cas, save) {
                (true, true) => "ConfigCAS, ConfigCASSave",
                (true, false) => "ConfigCAS",
                _ => "ConfigCASSave",
            }
        )),
    }
    if flags.schema_unstable != 0 {
        found.push(
            "служебная схема базы не в том состоянии, что у проверенных копий (там в SchemaStorage одна строка \
с SchemaID 0 и Status 100, её схема равна единственной строке DBSchema, списки нового поколения пусты)"
                .to_owned(),
        );
    }
    if flags.version_unverified != 0 {
        found.push(version_text(&flags, &[VERIFIED_IB_VERSION]));
    }
    if let Some(last) = found.last_mut() {
        last.push_str("; DT для такой базы пока не поддерживается");
        return Err(Error::Found(found));
    }
    Ok(UsersPresence {
        users_present: flags.users != 0,
        legacy_users_present: flags.legacy_users != 0,
    })
}
