use dtfile::container::DtVersion;
use mdconf::{
    EntryMeta, ManagedEntries, ManagedEntrySource,
    startup::{ManagedIndex, ManagedObjects, ManagedPredefined, ManagedSettings},
};
use memory_budget::{
    BudgetError, BudgetedVec, Category, Charged, Limits, MemoryBudget, Reservation,
};
use std::{cell::RefCell, io::Read};

use crate::{config_cf, sql_config::SqlConfig};

#[derive(Debug, thiserror::Error)]
#[error("cannot read SQL configuration compatibility: {message}")]
pub struct Error {
    message: String,
    limit: bool,
}

impl Error {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            limit: false,
        }
    }

    fn budget(error: impl Into<BudgetError>) -> Self {
        let error = error.into();
        Self {
            limit: matches!(error, BudgetError::Limit(_)),
            message: error.to_string(),
        }
    }

    fn managed(error: &(dyn std::error::Error + 'static)) -> Self {
        let mut limit = false;
        let mut current = Some(error);
        while let Some(at) = current {
            limit |= at
                .downcast_ref::<BudgetError>()
                .is_some_and(|e| matches!(e, BudgetError::Limit(_)))
                || at.downcast_ref::<memory_budget::MemoryLimit>().is_some()
                || at.downcast_ref::<Error>().is_some_and(|e| e.limit);
            current = at.source();
        }
        Self {
            message: error.to_string(),
            limit,
        }
    }
}

pub fn compatibility_staged(
    spool: &mut crate::sql_config_spool::Spool,
    budget_bytes: u64,
) -> Result<u32, Error> {
    compatibility_from_source(&StagedSource::new(spool, budget_bytes)?)
}

pub fn inspect_staged_separation_facts(
    spool: &mut crate::sql_config_spool::Spool,
    budget_bytes: u64,
) -> Result<SeparationFacts, Error> {
    separation_facts_from_source(&StagedSource::new(spool, budget_bytes)?)
}

struct StagedSource<'a> {
    spool: RefCell<&'a mut crate::sql_config_spool::Spool>,
    entries: BudgetedVec<EntryMeta>,
    data: BudgetedVec<usize>,
    _names: Reservation,
    budget: MemoryBudget,
}

impl<'a> StagedSource<'a> {
    fn new(
        spool: &'a mut crate::sql_config_spool::Spool,
        budget_bytes: u64,
    ) -> Result<Self, Error> {
        let applied = spool
            .plan_applied_view()
            .map_err(|e| Error::new(e.to_string()))?;
        Self::with_view(spool, applied, budget_bytes)
    }

    fn with_view(
        spool: &'a mut crate::sql_config_spool::Spool,
        applied: Option<config_rows::dynamic_update::Applied>,
        budget_bytes: u64,
    ) -> Result<Self, Error> {
        let rows = spool.rows();
        let mut files: Vec<(&str, usize)> = Vec::new();
        files
            .try_reserve_exact(applied.as_ref().map_or(rows.len(), |a| a.entries.len()))
            .map_err(|_| Error::new("name allocation failed"))?;
        match &applied {
            None => files.extend(rows.iter().enumerate().map(|(i, r)| (r.name.as_str(), i))),
            Some(applied) => {
                for file in &applied.entries {
                    let name = match &file.name {
                        Some(name) => name.as_str(),
                        None => rows
                            .get(file.meta)
                            .ok_or_else(|| Error::new("missing staged entry"))?
                            .name
                            .as_str(),
                    };
                    files.push((name, file.data));
                }
            }
        }
        let budget = MemoryBudget::new(Limits::new(budget_bytes));
        let names_bytes = files.iter().try_fold(0_u64, |sum, (name, _)| {
            let len = u64::try_from(name.len()).map_err(|_| Error::new("name size overflow"))?;
            sum.checked_add(len)
                .ok_or_else(|| Error::new("name size overflow"))
        })?;
        let names = budget
            .try_reserve(Category::Metadata, names_bytes)
            .map_err(Error::budget)?;
        let mut entries = BudgetedVec::try_with_capacity(&budget, Category::Metadata, files.len())
            .map_err(Error::budget)?;
        let mut data = BudgetedVec::try_with_capacity(&budget, Category::Metadata, files.len())
            .map_err(Error::budget)?;
        for (stored, row) in files {
            let mut name = String::new();
            name.try_reserve_exact(stored.len())
                .map_err(|_| Error::new("name allocation failed"))?;
            let extra = name.capacity().saturating_sub(stored.len());
            if extra != 0 {
                names
                    .try_grow(u64::try_from(extra).map_err(|_| Error::new("name size overflow"))?)
                    .map_err(Error::budget)?;
            }
            name.push_str(stored);
            data.try_push(row).map_err(Error::budget)?;
            entries
                .try_push(EntryMeta {
                    name,
                    ctime: Default::default(),
                    mtime: Default::default(),
                    attrs: 0,
                })
                .map_err(Error::budget)?;
        }
        Ok(Self {
            spool: RefCell::new(spool),
            entries,
            data,
            _names: names,
            budget,
        })
    }
}

impl ManagedEntrySource for StagedSource<'_> {
    type Error = Error;
    fn list(&self) -> &[EntryMeta] {
        self.entries.as_slice()
    }
    fn memory_budget(&self) -> &MemoryBudget {
        &self.budget
    }
    fn stored(&self, name: &str) -> Result<Option<Charged<Vec<u8>>>, Error> {
        self.stored_bounded(name, usize::MAX)
    }
    fn stored_bounded(&self, name: &str, limit: usize) -> Result<Option<Charged<Vec<u8>>>, Error> {
        let mut spool = self
            .spool
            .try_borrow_mut()
            .map_err(|_| Error::new("staged entry already borrowed"))?;
        let entries = self.entries.as_slice();
        let Ok(at) = entries.binary_search_by(|entry| entry.name.as_str().cmp(name)) else {
            return Ok(None);
        };
        let index = *self
            .data
            .as_slice()
            .get(at)
            .ok_or_else(|| Error::new("missing staged entry"))?;
        let size = spool
            .rows()
            .get(index)
            .ok_or_else(|| Error::new("missing staged entry"))?
            .stored_size;
        let size = usize::try_from(size).map_err(|_| Error::new("staged entry size overflow"))?;
        if size > limit {
            return Err(Error::new("stored entry exceeds limit"));
        }
        let mut data = BudgetedVec::try_with_capacity(&self.budget, Category::Metadata, size)
            .map_err(Error::budget)?;
        data.try_resize(size, 0).map_err(Error::budget)?;
        spool
            .reader(index)
            .map_err(|e| Error::new(e.to_string()))?
            .read_exact(data.as_mut_slice())
            .map_err(|e| Error::new(e.to_string()))?;
        Ok(Some(data.into_charged_vec()))
    }
}

struct ConfigSource<'a> {
    config: &'a SqlConfig,
    entries: Vec<EntryMeta>,
    budget: MemoryBudget,
}

impl ManagedEntrySource for ConfigSource<'_> {
    type Error = Error;

    fn list(&self) -> &[EntryMeta] {
        &self.entries
    }
    fn memory_budget(&self) -> &MemoryBudget {
        &self.budget
    }

    fn stored(&self, name: &str) -> Result<Option<Charged<Vec<u8>>>, Error> {
        self.stored_bounded(name, usize::MAX)
    }

    fn stored_bounded(&self, name: &str, limit: usize) -> Result<Option<Charged<Vec<u8>>>, Error> {
        let Some(index) = self.entries.iter().position(|entry| entry.name == name) else {
            return Ok(None);
        };
        let bytes = self
            .config
            .payloads
            .get(index)
            .ok_or_else(|| Error::new("missing payload"))?;
        if bytes.len() > limit {
            return Err(Error::new("stored entry exceeds limit"));
        }
        let mut copy =
            BudgetedVec::try_with_capacity(&self.budget, Category::Metadata, bytes.len())
                .map_err(Error::budget)?;
        copy.try_extend_from_slice(bytes).map_err(Error::budget)?;
        Ok(Some(copy.into_charged_vec()))
    }
}

fn source(config: &SqlConfig, budget_bytes: u64) -> Result<ConfigSource<'_>, Error> {
    if config.rows.len() != config.payloads.len() {
        return Err(Error::new("payload count mismatch"));
    }
    config_cf::write_config(
        &config.rows,
        config.year_offset,
        &mut v8cont::VecData(&config.payloads),
        &mut std::io::sink(),
    )
    .map_err(|e| Error::new(e.to_string()))?;
    Ok(ConfigSource {
        config,
        entries: config
            .rows
            .iter()
            .map(|row| EntryMeta {
                name: row.name.clone(),
                ctime: Default::default(),
                mtime: Default::default(),
                attrs: 0,
            })
            .collect(),
        budget: MemoryBudget::new(Limits::new(budget_bytes)),
    })
}

pub fn compatibility(config: &SqlConfig, budget_bytes: u64) -> Result<u32, Error> {
    let source = source(config, budget_bytes)?;
    compatibility_from_source(&source)
}

fn compatibility_from_source<S: ManagedEntrySource<Error = Error>>(
    source: &S,
) -> Result<u32, Error> {
    let entries = ManagedEntries::new(source).map_err(|e| Error::new(e.to_string()))?;
    let index = ManagedIndex::build(&entries).map_err(|e| Error::new(e.to_string()))?;
    if index
        .objs
        .iter()
        .any(|(_, (kind, _))| *kind == mdconf::MdKind::CommonAttribute)
    {
        return Err(Error::new(
            "common attributes require a verified users layout",
        ));
    }
    let settings =
        ManagedSettings::read(&entries, &index).map_err(|e| Error::new(e.to_string()))?;
    let value = settings.compatibility_mode.0;
    if value <= 80214 {
        return Err(Error::new("F2 compatibility is unsupported"));
    }
    Ok(value)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsersLayout {
    Users8,
    UsersSpr11,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SeparationFacts {
    pub compatibility: u32,
    pub data_lock_control_mode: mdconf::DataLockControlMode,
    pub common_attributes: usize,
    pub data_separated: usize,
    pub users_separated: usize,
    pub authentication_separated: usize,
    pub users_and_authentication_separated: usize,
}

pub fn inspect_separation_facts(
    config: &SqlConfig,
    budget_bytes: u64,
) -> Result<SeparationFacts, Error> {
    let source = source(config, budget_bytes)?;
    separation_facts_from_source(&source)
}

fn separation_facts_from_source<S: ManagedEntrySource<Error = Error>>(
    source: &S,
) -> Result<SeparationFacts, Error> {
    let entries = ManagedEntries::new(source).map_err(|e| Error::new(e.to_string()))?;
    let index = ManagedIndex::build(&entries).map_err(|e| Error::new(e.to_string()))?;
    let settings =
        ManagedSettings::read(&entries, &index).map_err(|e| Error::new(e.to_string()))?;
    let count = index
        .objs
        .iter()
        .filter(|(_, (kind, _))| *kind == mdconf::MdKind::CommonAttribute)
        .count();
    let mut facts = SeparationFacts {
        compatibility: settings.compatibility_mode.0,
        data_lock_control_mode: settings.data_lock_control_mode,
        common_attributes: count,
        data_separated: 0,
        users_separated: 0,
        authentication_separated: 0,
        users_and_authentication_separated: 0,
    };
    if count == 0 {
        return Ok(facts);
    }
    let predefined =
        ManagedPredefined::build(&entries, &index).map_err(|e| Error::new(e.to_string()))?;
    let objects = ManagedObjects::shells(&index)
        .map_err(|e| Error::new(e.to_string()))?
        .decode(&entries, &index, &predefined, false)
        .map_err(|e| Error::new(e.to_string()))?;
    let mut seen = 0;
    for attr in objects
        .objects
        .as_slice()
        .iter()
        .filter(|o| o.kind == mdconf::MdKind::CommonAttribute)
    {
        let separated = |name: &str| -> Result<bool, Error> {
            let mut values = attr.props.iter().filter(|p| p.name == name);
            let prop = values
                .next()
                .ok_or_else(|| Error::new("missing separation property"))?;
            if values.next().is_some() || prop.codec != mdconf::Codec::Enum {
                return Err(Error::new("invalid separation property"));
            }
            match &prop.value {
                mdconf::Value::Text(value) if value == "Separate" => Ok(true),
                mdconf::Value::Text(value) if value == "DontUse" => Ok(false),
                _ => Err(Error::new("unknown separation value")),
            }
        };
        let data = separated("DataSeparation")?;
        let users = separated("UsersSeparation")?;
        let auth = separated("AuthenticationSeparation")?;
        facts.data_separated += usize::from(data);
        facts.users_separated += usize::from(users);
        facts.authentication_separated += usize::from(auth);
        facts.users_and_authentication_separated += usize::from(users && auth);
        seen += 1;
    }
    if seen != count {
        return Err(Error::new("incomplete common attributes"));
    }
    Ok(facts)
}

pub fn users_layout(config: &SqlConfig, budget_bytes: u64) -> Result<UsersLayout, Error> {
    let source = source(config, budget_bytes)?;
    users_layout_from_source(&source)
}

fn users_layout_from_source<S: ManagedEntrySource<Error = Error>>(
    source: &S,
) -> Result<UsersLayout, Error> {
    let entries = ManagedEntries::new(source).map_err(|e| Error::new(e.to_string()))?;
    let index = ManagedIndex::build(&entries).map_err(|e| Error::new(e.to_string()))?;
    let settings =
        ManagedSettings::read(&entries, &index).map_err(|e| Error::new(e.to_string()))?;
    if settings.compatibility_mode.0 <= 80214 {
        return Err(Error::new("F2 compatibility is unsupported"));
    }
    let count = index
        .objs
        .iter()
        .filter(|(_, (kind, _))| *kind == mdconf::MdKind::CommonAttribute)
        .count();
    if count == 0 {
        return Ok(UsersLayout::Users8);
    }
    if count != 1 {
        return Err(Error::new("unverified number of common attributes"));
    }
    if settings.compatibility_mode.0 != 80501 {
        return Err(Error::new("unverified separated users compatibility"));
    }
    let predefined =
        ManagedPredefined::build(&entries, &index).map_err(|e| Error::new(e.to_string()))?;
    let objects = ManagedObjects::shells(&index)
        .map_err(|e| Error::new(e.to_string()))?
        .decode(&entries, &index, &predefined, false)
        .map_err(|e| Error::new(e.to_string()))?;
    let mut attrs = objects
        .objects
        .as_slice()
        .iter()
        .filter(|o| o.kind == mdconf::MdKind::CommonAttribute);
    let attr = attrs
        .next()
        .ok_or_else(|| Error::new("missing common attribute"))?;
    if attrs.next().is_some() {
        return Err(Error::new("ambiguous common attributes"));
    }
    let separated = |name: &str| -> Result<bool, Error> {
        let mut values = attr.props.iter().filter(|p| p.name == name);
        let prop = values
            .next()
            .ok_or_else(|| Error::new("missing separation property"))?;
        if values.next().is_some() || prop.codec != mdconf::Codec::Enum {
            return Err(Error::new("invalid separation property"));
        }
        match &prop.value {
            mdconf::Value::Text(value) if value == "Separate" => Ok(true),
            mdconf::Value::Text(value) if value == "DontUse" => Ok(false),
            _ => Err(Error::new("unknown separation value")),
        }
    };
    if !separated("DataSeparation")? {
        return Err(Error::new("unverified data separation"));
    }
    let users = separated("UsersSeparation")?;
    let authentication = separated("AuthenticationSeparation")?;
    Ok(if users || authentication {
        UsersLayout::UsersSpr11
    } else {
        UsersLayout::Users8
    })
}

pub const SEPARATED_COMPATIBILITY: std::ops::RangeInclusive<u32> = 80306..=80501;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DtProfile {
    pub layout: UsersLayout,
    pub compatibility: u32,
    pub version: DtVersion,
    pub dt_compatibility: i64,
    pub index_compatibility: bool,
    pub use_mvcc: bool,
    pub peak_bytes: u64,
}

impl DtProfile {
    pub const WITHOUT_CONFIGURATION: DtProfile = DtProfile {
        layout: UsersLayout::Users8,
        compatibility: 80501,
        version: DtVersion::F3,
        dt_compatibility: 80501,
        index_compatibility: true,
        use_mvcc: true,
        peak_bytes: 0,
    };

    pub fn of(
        layout: UsersLayout,
        compatibility: u32,
        lock: mdconf::DataLockControlMode,
        peak_bytes: u64,
    ) -> DtProfile {
        let f2 = compatibility <= 80214;
        DtProfile {
            layout,
            compatibility,
            version: if f2 { DtVersion::F2 } else { DtVersion::F3 },
            dt_compatibility: dt_compatibility(compatibility),
            index_compatibility: !f2,
            use_mvcc: !f2 && lock == mdconf::DataLockControlMode::Managed,
            peak_bytes,
        }
    }
}

pub const F2_COMPATIBILITY: &[u32] = &[2, 0];

pub fn dt_compatibility(compatibility: u32) -> i64 {
    match compatibility {
        0 => 80214,
        code => i64::from(code),
    }
}

pub fn compatibility_name(code: u32) -> String {
    match code {
        0 => "8.2.16".to_owned(),
        1 => "8.1".to_owned(),
        2 => "8.2.13".to_owned(),
        code => version(code),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileRefusal {
    OldCompatibility { found: u32 },
    UnverifiedCompatibility { found: u32 },
    SeparatorWithoutData,
    PartialSeparatorCompatibility { found: u32 },
    UnreadableAttribute { listed: usize, read: usize },
    MemoryLimit { budget_bytes: u64 },
    OldRootFormat { version: u32 },
}

impl ProfileRefusal {
    pub fn code(&self) -> &'static str {
        match self {
            Self::OldCompatibility { .. } => "compatibility_old",
            Self::UnverifiedCompatibility { .. } => "compatibility_unverified",
            Self::SeparatorWithoutData => "separator_without_data",
            Self::PartialSeparatorCompatibility { .. } => "partial_separator_compatibility",
            Self::UnreadableAttribute { .. } => "unreadable_attribute",
            Self::MemoryLimit { .. } => "memory_limit",
            Self::OldRootFormat { .. } => "root_format_old",
        }
    }
}

pub const PROFILE_REFUSAL_CODES: &[&str] = &[
    "compatibility_old",
    "compatibility_unverified",
    "separator_without_data",
    "partial_separator_compatibility",
    "unreadable_attribute",
    "memory_limit",
    "root_format_old",
];

pub const PROFILE_REFUSAL_START: &str = "DT profile of the configuration is refused [";

fn version(code: u32) -> String {
    format!("{}.{}.{}", code / 10000, code / 100 % 100, code % 100)
}

impl std::fmt::Display for ProfileRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{PROFILE_REFUSAL_START}{}]: ", self.code())?;
        match self {
            Self::OldCompatibility { found } => write!(
                f,
                "режим совместимости конфигурации {}; из режимов 8.2 и ниже DT пишется только для 8.2.13 и 8.2.16, с другими он не сверен",
                compatibility_name(*found)
            ),
            Self::UnverifiedCompatibility { found } => write!(
                f,
                "в конфигурации есть общие реквизиты, а её режим совместимости {} вне проверенного диапазона {}–{}; DT для такой базы пока не поддерживается",
                compatibility_name(*found),
                version(*SEPARATED_COMPATIBILITY.start()),
                version(*SEPARATED_COMPATIBILITY.end())
            ),
            Self::SeparatorWithoutData => f.write_str(
                "общий реквизит разделяет пользователей или аутентификацию, но не разделяет данные; такая конфигурация не проверена",
            ),
            Self::PartialSeparatorCompatibility { found } => write!(
                f,
                "общие реквизиты разделяют только пользователей или только аутентификацию, а режим совместимости {}; такой случай проверен только при 8.5.1",
                compatibility_name(*found)
            ),
            Self::UnreadableAttribute { listed, read } => write!(
                f,
                "конфигурация перечисляет общих реквизитов: {listed}, а прочитано: {read}; запись реквизита в CONFIG отсутствует или не читается"
            ),
            Self::MemoryLimit { budget_bytes } => write!(
                f,
                "проверке профиля конфигурации не хватило {} МиБ памяти",
                budget_bytes / (1024 * 1024)
            ),
            Self::OldRootFormat { version } => write!(
                f,
                "объект конфигурации сохранён в старом формате (версия {version}, режима совместимости в нём нет); такая конфигурация не проверена, пересохраните её в Конфигураторе"
            ),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProfileError {
    #[error("{0}")]
    Refused(ProfileRefusal),
    #[error("{}", dynamic_update_text(.0))]
    DynamicUpdate(config_rows::dynamic_update::Error),
    #[error("{0}")]
    Read(#[from] Error),
}

fn dynamic_update_text(error: &config_rows::dynamic_update::Error) -> String {
    use config_rows::dynamic_update::Error as E;
    match error {
        E::Refused { refusal, detail } => format!(
            "dynamic-update leftovers of the CONFIG cannot be applied [{}]: {detail}",
            refusal.code()
        ),
        E::Io(_) | E::Duplicate => error.to_string(),
    }
}

pub const PROFILE_BUDGET_BYTES: u64 = 512 * 1024 * 1024;

pub fn dt_profile_staged(
    spool: &mut crate::sql_config_spool::Spool,
    budget_bytes: u64,
) -> Result<DtProfile, ProfileError> {
    let refuse_memory = |error: Error| profile_error(error, budget_bytes);
    let applied = spool.plan_applied_view().map_err(|e| match e {
        crate::sql_config_spool::Error::DynamicUpdate(e) => ProfileError::DynamicUpdate(e),
        e => ProfileError::Read(Error::new(e.to_string())),
    })?;
    let source = StagedSource::with_view(spool, applied, budget_bytes).map_err(refuse_memory)?;
    let budget = source.budget.clone();
    let read = (|| {
        let reservation = budget
            .try_reserve(Category::Metadata, 0)
            .map_err(Error::budget)?;
        let source = memory_budget::Shared::try_new(source, reservation).map_err(Error::budget)?;
        let context =
            mdconf::startup::ManagedViewerContext::build(source).map_err(|e| Error::managed(&e))?;
        let settings = context.settings();
        let attributes = context
            .index()
            .order
            .iter()
            .filter(|id| {
                context
                    .index()
                    .objs
                    .get(id)
                    .is_some_and(|(kind, _)| *kind == mdconf::MdKind::CommonAttribute)
            })
            .copied()
            .collect::<Vec<_>>();
        let version = root_format_version(&context)?;
        if version < ROOT_FORMAT_WITH_COMPATIBILITY {
            return Ok(Err(ProfileRefusal::OldRootFormat { version }));
        }
        let listed = listed_attributes(&context)?;
        if listed.iter().any(|id| !attributes.contains(id)) {
            return Ok(Err(ProfileRefusal::UnreadableAttribute {
                listed: listed.len(),
                read: attributes.len(),
            }));
        }
        let mut separations = Vec::new();
        for id in &attributes {
            let selected = context
                .read_object(*id)
                .map_err(|e| Error::managed(&e))?
                .ok_or_else(|| Error::new("missing common attribute"))?;
            separations.push(attribute_separation(&selected.object.props)?);
        }
        Ok(Ok((
            stored_compatibility(settings.compatibility_mode.0, version),
            settings.data_lock_control_mode,
            separations,
        )))
    })();
    let (compatibility, lock, separations) = read
        .map_err(refuse_memory)?
        .map_err(ProfileError::Refused)?;
    let layout = classify(compatibility, &separations).map_err(ProfileError::Refused)?;
    Ok(DtProfile::of(
        layout,
        compatibility,
        lock,
        budget.snapshot().peak,
    ))
}

pub const ROOT_FORMAT_WITH_COMPATIBILITY: u32 = 0x20;

pub const ROOT_FORMAT_WITH_8_2_16: u32 = 0x23;

pub fn stored_compatibility(stored: u32, version: u32) -> u32 {
    if stored == 0 && version < ROOT_FORMAT_WITH_8_2_16 {
        2
    } else {
        stored
    }
}

fn root_format_version<S: ManagedEntrySource<Error = Error>>(
    context: &mdconf::startup::ManagedViewerContext<S>,
) -> Result<u32, Error> {
    let entries = context.entries().map_err(|e| Error::managed(&e))?;
    let data = entries
        .doc(&context.index().cfg_id.to_string())
        .map_err(|e| Error::managed(&e))?
        .ok_or_else(|| Error::new("missing configuration document"))?;
    let mdconf::EntryData::Brace(doc) = &*data else {
        return Err(Error::new("configuration document is not brace"));
    };
    fn item(node: &brace::Node, index: usize) -> Option<&brace::Node> {
        match node {
            brace::Node::List(items) => items.get(index),
            _ => None,
        }
    }
    let version = item(&doc.root, 3)
        .and_then(|node| item(node, 1))
        .and_then(|node| item(node, 1))
        .and_then(|node| item(node, 0));
    match version {
        Some(brace::Node::Atom(text)) => text
            .trim()
            .parse::<u32>()
            .map_err(|_| Error::new("invalid configuration format version")),
        _ => Err(Error::new("missing configuration format version")),
    }
}

const COMMON_ATTRIBUTE_CLASS: &str = "15794563-ccec-41f6-a83c-ec5f7b9a5bc1";

fn listed_attributes<S: ManagedEntrySource<Error = Error>>(
    context: &mdconf::startup::ManagedViewerContext<S>,
) -> Result<Vec<brace::Guid>, Error> {
    let entries = context.entries().map_err(|e| Error::managed(&e))?;
    let data = entries
        .doc(&context.index().cfg_id.to_string())
        .map_err(|e| Error::managed(&e))?
        .ok_or_else(|| Error::new("missing configuration document"))?;
    let mdconf::EntryData::Brace(doc) = &*data else {
        return Err(Error::new("configuration document is not brace"));
    };
    let text = |node: &brace::Node| match node {
        brace::Node::Atom(text) | brace::Node::Str(text) => Some(text.trim().to_owned()),
        brace::Node::List(_) => None,
    };
    let mut listed = Vec::new();
    let mut stack = vec![&doc.root];
    while let Some(node) = stack.pop() {
        let brace::Node::List(items) = node else {
            continue;
        };
        let class = items.first().and_then(text);
        let count = items
            .get(1)
            .and_then(text)
            .and_then(|count| count.parse::<usize>().ok());
        if let (Some(class), Some(count)) = (class, count)
            && class == COMMON_ATTRIBUTE_CLASS
        {
            for item in items.iter().skip(2).take(count) {
                listed.push(
                    text(item)
                        .and_then(|id| brace::Guid::parse(&id))
                        .ok_or_else(|| Error::new("invalid common attribute id"))?,
                );
            }
            continue;
        }
        stack.extend(items.iter().rev());
    }
    listed.sort_unstable();
    listed.dedup();
    Ok(listed)
}

fn profile_error(error: Error, budget_bytes: u64) -> ProfileError {
    if error.limit {
        ProfileError::Refused(ProfileRefusal::MemoryLimit { budget_bytes })
    } else {
        ProfileError::Read(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Separation {
    pub data: bool,
    pub users: bool,
    pub authentication: bool,
}

fn attribute_separation(props: &[mdconf::Prop]) -> Result<Separation, Error> {
    let separated = |name: &str| -> Result<bool, Error> {
        let mut values = props.iter().filter(|p| p.name == name);
        let prop = values
            .next()
            .ok_or_else(|| Error::new("missing separation property"))?;
        if values.next().is_some() || prop.codec != mdconf::Codec::Enum {
            return Err(Error::new("invalid separation property"));
        }
        match &prop.value {
            mdconf::Value::Text(value) if value == "Separate" => Ok(true),
            mdconf::Value::Text(value) if value == "DontUse" => Ok(false),
            _ => Err(Error::new("unknown separation value")),
        }
    };
    Ok(Separation {
        data: separated("DataSeparation")?,
        users: separated("UsersSeparation")?,
        authentication: separated("AuthenticationSeparation")?,
    })
}

pub fn classify(
    compatibility: u32,
    attributes: &[Separation],
) -> Result<UsersLayout, ProfileRefusal> {
    if compatibility <= 80214 && !F2_COMPATIBILITY.contains(&compatibility) {
        return Err(ProfileRefusal::OldCompatibility {
            found: compatibility,
        });
    }
    if attributes.is_empty() {
        return Ok(UsersLayout::Users8);
    }
    if !SEPARATED_COMPATIBILITY.contains(&compatibility) {
        return Err(ProfileRefusal::UnverifiedCompatibility {
            found: compatibility,
        });
    }
    let separators: Vec<&Separation> = attributes
        .iter()
        .filter(|a| a.users || a.authentication)
        .collect();
    if separators.is_empty() {
        return Ok(UsersLayout::Users8);
    }
    if separators.iter().any(|a| !a.data) {
        return Err(ProfileRefusal::SeparatorWithoutData);
    }
    let users = separators.iter().any(|a| a.users);
    let authentication = separators.iter().any(|a| a.authentication);
    if !(users && authentication) && compatibility != 80501 {
        return Err(ProfileRefusal::PartialSeparatorCompatibility {
            found: compatibility,
        });
    }
    Ok(UsersLayout::UsersSpr11)
}
