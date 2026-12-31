use crate::host::AppHostImpl;
use crate::model::{AppModel, Uuid16};
use crate::modules::{CompileCache, Modules, internal_error};
use crate::names::AppNamesImpl;
use crate::rights::{Right, RightTarget, RightsMatrix};
use crate::session::{
    CallContext, CallOptions, CallOutcome, HANDLER, ParamSlot, SessionError, SessionHooks,
    SessionStart, SessionState, SessionUser, call_ctx, session_params_value,
};
use crate::types::AppTypes;
use crate::values::uuid1::{SystemClock, Uuid1Gen};
use crate::{AppError, Result};
use bsl_compiler::CompileOptions;
use bsl_prim::CompatMode;
use bsl_syntax::ExecContext;
use bsl_vm::{Arg, Exception, Execution, ModuleInstanceRef, ModuleRef, SharedValue, TypeId, Value};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

pub struct AppOpen {
    pub store: Arc<dyn ibschema::store::Store>,
    pub config: Arc<md_model::Configuration>,
    pub catalog: &'static platform_catalog::Catalog,
    pub event_sink: Arc<dyn evlog::EventSink>,
    pub options: AppOptions,
}

#[derive(Clone)]
pub struct AppOptions {
    pub read_only_scope: Option<crate::ReadOnlyScope>,
    pub unrestored_modules: Vec<String>,
    pub data_area: Option<crate::DataArea>,
    pub lock_timeout: Duration,
    pub compile_cache: Option<Arc<CompileCache>>,
    pub uuid_node: Option<[u8; 6]>,
    pub extensions: Vec<ExtensionFacts>,
    pub extension_objects: Vec<(String, String)>,
    pub query_mem_limit: u64,
    pub memory_budget: Option<memory_budget::MemoryBudget>,
    pub locale: String,
    pub file_system: Option<Arc<dyn bsl_vm::FileSystem>>,
    pub connection_string: Option<String>,
    pub event_log_level: Option<u32>,
    pub ibparams: Option<Vec<u8>>,
    pub params_source: Option<Arc<dyn crate::ParamsSource>>,
    pub password_policies: Option<Vec<Vec<u8>>>,
    pub extension_model: ExtensionModel,
    pub templates: Option<Arc<dyn crate::TemplateSource>>,
    pub platform_type: Option<String>,
    pub computer_name: Option<String>,
    pub machine: ServerMachine,
    pub server_name: String,
    pub separator_params_fixed: bool,
    pub unstored_objects: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerMachine {
    pub bin_dir: Option<String>,
    pub os_version: Option<String>,
    pub processor: Option<String>,
    pub ram_mb: Option<u64>,
    pub infobase_url: Option<String>,
    pub com_classes: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ExtensionModel {
    #[default]
    Unknown,
    None,
    Composed,
    NotComposed(String),
}

impl ExtensionModel {
    pub fn of_open(raw: bool, refusal: Option<&str>, has_extensions: bool) -> ExtensionModel {
        match (raw, refusal) {
            (true, _) => ExtensionModel::Unknown,
            (false, Some(why)) => ExtensionModel::NotComposed(why.to_string()),
            (false, None) if has_extensions => ExtensionModel::Composed,
            (false, None) => ExtensionModel::None,
        }
    }

    pub fn refusal(&self) -> Option<String> {
        match self {
            ExtensionModel::None | ExtensionModel::Composed => None,
            ExtensionModel::Unknown => {
                Some("открыватель базы не сообщил, собрана ли модель с расширениями".to_string())
            }
            ExtensionModel::NotComposed(why) => Some(format!("модель без расширений: {why}")),
        }
    }
}

impl Default for AppOptions {
    fn default() -> AppOptions {
        AppOptions {
            read_only_scope: None,
            unrestored_modules: Vec::new(),
            data_area: None,
            lock_timeout: Duration::from_secs(20),
            compile_cache: None,
            uuid_node: None,
            extensions: Vec::new(),
            extension_objects: Vec::new(),
            query_mem_limit: 1 << 30,
            memory_budget: None,
            locale: "ru_RU".to_string(),
            file_system: None,
            connection_string: None,
            event_log_level: None,
            ibparams: None,
            params_source: None,
            password_policies: None,
            extension_model: ExtensionModel::Unknown,
            templates: None,
            platform_type: None,
            computer_name: None,
            machine: ServerMachine::default(),
            server_name: String::new(),
            separator_params_fixed: false,
            unstored_objects: Vec::new(),
        }
    }
}

impl AppOptions {
    pub(crate) fn area(&self) -> Option<&crate::ReadOnlyScope> {
        self.read_only_scope
            .as_ref()
            .or_else(|| self.data_area.as_ref().map(crate::DataArea::scope))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoBaseUserCard {
    pub user: SessionUser,
    pub standard_auth: bool,
    pub password_set: bool,
    pub show_in_list: bool,
    pub properties: Option<UserProperties>,
    pub secrets: Option<UserSecrets>,
}

#[derive(Clone, PartialEq)]
pub struct UserSecrets {
    pub text: Option<Arc<brace::Node>>,
    pub stored_password: Arc<str>,
}

impl Eq for UserSecrets {}

impl std::fmt::Debug for UserSecrets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UserSecrets(<redacted>)")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UserProperties {
    pub of_data_area: bool,
    pub os_auth: bool,
    pub openid_auth: bool,
    pub openid_connect_auth: bool,
    pub access_token_auth: bool,
    pub qr_code_auth: bool,
    pub email_auth: bool,
    pub cannot_change_password: bool,
    pub cannot_recover_password: bool,
    pub password_does_not_satisfy_requirements: bool,
    pub unsafe_operation_protection: bool,
    pub no_email: bool,
    pub no_language: bool,
    pub language: Option<Uuid16>,
    pub no_interface: bool,
    pub no_password_policy: bool,
    pub no_os_user: bool,
    pub run_mode: Option<&'static str>,
    pub sha1_password: bool,
    pub no_second_factor: bool,
    pub second_factor: bool,
    pub password_set_utc: Option<bsl_prim::BslDate>,
}

pub type UserNameKey = Arc<dyn Fn(&str) -> Option<Vec<u8>> + Send + Sync>;

pub type StoredPasswordOf = Arc<dyn Fn(&str, &str, Option<u8>) -> Option<String> + Send + Sync>;

pub(crate) struct InfoBaseUsers {
    cards: Vec<(Vec<u8>, InfoBaseUserCard)>,
    key: UserNameKey,
}

impl InfoBaseUsers {
    pub(crate) fn cards(&self) -> impl Iterator<Item = &InfoBaseUserCard> {
        self.cards.iter().map(|(_, c)| c)
    }

    pub(crate) fn by_name(&self, name: &str) -> std::result::Result<Option<&InfoBaseUserCard>, ()> {
        let key = (self.key)(name).ok_or(())?;
        Ok(self
            .cards
            .binary_search_by(|(k, _)| k.as_slice().cmp(key.as_slice()))
            .ok()
            .and_then(|i| self.cards.get(i))
            .map(|(_, c)| c))
    }

    pub(crate) fn by_uuid(&self, uuid: &Uuid16) -> Option<&InfoBaseUserCard> {
        self.cards().find(|c| c.user.uuid == *uuid)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExtensionFacts {
    pub name: String,
    pub intercepts: Vec<ExtensionIntercept>,
    pub subscriptions: Vec<String>,
    pub unreadable: Option<String>,
    pub row: std::result::Result<ExtensionRow, String>,
    pub info: std::result::Result<ExtensionInfo, String>,
    pub version: std::result::Result<String, String>,
    pub structure: std::result::Result<ExtensionStructure, String>,
    pub managers: std::result::Result<Vec<ExtensionManagerModule>, String>,
    pub modules: std::result::Result<Vec<ExtensionModule>, String>,
    pub data: std::result::Result<Arc<[u8]>, String>,
}

impl std::fmt::Debug for ExtensionFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionFacts")
            .field("name", &self.name)
            .field("intercepts", &self.intercepts)
            .field("subscriptions", &self.subscriptions)
            .field("unreadable", &self.unreadable)
            .field("row", &self.row)
            .field("info", &self.info)
            .field("version", &self.version)
            .field("structure", &self.structure)
            .field("managers", &self.managers)
            .field("modules", &self.modules)
            .field(
                "data",
                &self
                    .data
                    .as_ref()
                    .map(|bytes| format!("{} bytes", bytes.len())),
            )
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExtensionManagerModule {
    pub kind: String,
    pub object: String,
    pub borrowed: bool,
    pub text: Arc<str>,
}

impl std::fmt::Debug for ExtensionManagerModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionManagerModule")
            .field("kind", &self.kind)
            .field("object", &self.object)
            .field("borrowed", &self.borrowed)
            .field("text", &format_args!("{} bytes", self.text.len()))
            .finish()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ExtensionModule {
    pub kind: String,
    pub object: String,
    pub module: String,
    pub text: Arc<str>,
}

impl std::fmt::Debug for ExtensionModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionModule")
            .field("kind", &self.kind)
            .field("object", &self.object)
            .field("module", &self.module)
            .field("text", &format_args!("{} bytes", self.text.len()))
            .finish()
    }
}

impl Default for ExtensionFacts {
    fn default() -> Self {
        fn not_given<T>() -> std::result::Result<T, String> {
            Err("не передано".to_string())
        }
        ExtensionFacts {
            name: String::new(),
            intercepts: Vec::new(),
            subscriptions: Vec::new(),
            unreadable: None,
            row: not_given(),
            info: not_given(),
            version: not_given(),
            structure: not_given(),
            managers: not_given(),
            modules: not_given(),
            data: not_given(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtensionRow {
    pub id: Uuid16,
    pub order: i64,
    pub purpose_code: i64,
    pub scope_code: i64,
    pub distributed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionInfo {
    pub hash: [u8; 20],
    pub unsafe_action_warnings: bool,
    pub safe_mode: bool,
    pub security_profile: String,
    pub synonym: Vec<(String, String)>,
    pub active: bool,
    pub main_roles: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtensionStructure {
    pub own: Vec<Uuid16>,
    pub changed: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionIntercept {
    pub module: String,
    pub annotation: String,
    pub method: String,
    pub target: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModuleTarget {
    Common(String),
    HttpService(Uuid16),
    WebService(Uuid16),
    Session,
    Command(String),
}

pub struct Application {
    model: Arc<AppModel>,
    store: Arc<dyn ibschema::store::Store>,
    unscoped_store: Arc<dyn ibschema::store::Store>,
    extensions: OnceLock<crate::extensions::Presence>,
    pub(crate) extension_refusals: crate::extensions::Refusals,
    names: Arc<AppNamesImpl>,
    modules: Modules,
    types: OnceLock<AppTypes>,
    pub(crate) rights: RightsMatrix,
    sink: Arc<dyn evlog::EventSink>,
    options: AppOptions,
    catalog: &'static platform_catalog::Catalog,
    uuid1: Uuid1Gen,
    me: Weak<Application>,
    md: Mutex<Weak<crate::meta::MdCtx>>,
    write_epoch: AtomicU64,
    vt_cache: Arc<query_exec::vt_cache::VtCache>,
    pub(crate) section_types: crate::readtab::SectionTypes,
    exclusive: Arc<crate::exclusive::ExclusiveState>,
    session_lock: Arc<crate::session_lock::SessionLockState>,
    auth_settings: Arc<crate::auth_settings::AuthState>,
    ib_timezone: Arc<crate::ib_timezone::IbTimeZoneState>,
    password_policies: crate::password_policies::Policies,
    written_users: crate::users::WrittenUsers,
    edit_locks: Arc<crate::object_locks::EditLocks>,
    event_usages: crate::event_use::EventUsages,
    query: OnceLock<std::result::Result<Arc<QueryCtx>, String>>,
    streams: Arc<AtomicUsize>,
    predefined: crate::predefined::Predefined,
    numerator: Arc<crate::numerator::Numerator>,
    locks: Arc<crate::locks::LockTable>,
    real_time_marks: Mutex<std::collections::HashMap<String, bsl_prim::BslDate>>,
    poisoned_constants: Arc<Mutex<std::collections::HashSet<crate::model::ObjId>>>,
    users: OnceLock<InfoBaseUsers>,
    stored_password_of: OnceLock<StoredPasswordOf>,
    lost_role_rights: OnceLock<Vec<(Uuid16, String, String)>>,
    pub(crate) bg_jobs: crate::bgjobs::record::Jobs,
    pub(crate) job_host: Mutex<Option<Weak<dyn crate::bgjobs::JobHost>>>,
    pub(crate) notices: crate::notices::Notices,
    module_ids: std::sync::OnceLock<std::collections::HashMap<String, String>>,
    closed_by_roles: std::sync::Mutex<std::collections::HashMap<Vec<Uuid16>, bool>>,
}

pub(crate) struct QueryCtx {
    pub schema: query_ir::schema::SchemaOwner,
    pub binding: query_ir::StorageBinding,
    pub map: Arc<ibschema::storage::StorageMap>,
    pub collation: Arc<dyn bsl_prim::Collation>,
    pub several_defined: std::sync::OnceLock<Arc<std::collections::HashSet<[u8; 16]>>>,
    _metadata: memory_budget::Reservation,
}

struct NoEviction;

impl memory_budget::Evictor for NoEviction {
    fn evict_clean(&self) {}
}

impl Application {
    pub fn open(mut o: AppOpen) -> Result<Arc<Application>> {
        let unscoped_store = o.store.clone();
        if o.options.read_only_scope.is_some() && o.options.data_area.is_some() {
            return Err(AppError::Unsupported(
                "an application has a read-only scope or a data area to write in, not both".into(),
            ));
        }
        if let Some(scope) = &o.options.read_only_scope {
            o.store = scope.bind(o.store)?;
        } else if let Some(area) = &o.options.data_area {
            o.store = area.bind(o.store)?;
        }
        let mut model = AppModel::build(o.config)?;
        for what in &model.unknown_words {
            eprintln!("yellowcode: {what}: the object is not written");
        }
        if let Some(why) =
            crate::extensions::whole_refusal(&o.options.extensions, &model.subscriptions)
        {
            o.store = Arc::new(crate::extensions::RefusingStore {
                inner: o.store,
                why,
            });
        }
        model.bind_leaving(o.store.storage(), &o.options.unstored_objects)?;
        let compat = compat_of(&model)?;
        let rights = RightsMatrix::build(&model.config);
        let model = Arc::new(model);
        let names = AppNamesImpl::new(model.clone()).with_extension_commons(
            o.options
                .extension_objects
                .iter()
                .filter(|(k, _)| k == "CommonModule")
                .map(|(_, n)| n.clone()),
        );
        let names = if crate::extensions::session_intercepted(&o.options.extensions) {
            names.with_extension_session()
        } else {
            names
        };
        let names = Arc::new(names);
        let cache = o.options.compile_cache.clone().unwrap_or_default();
        let modules = Modules::new(names.clone(), cache, compat)
            .with_unrestored(&model, &o.options.unrestored_modules)
            .with_extensions(&model, &o.options.extensions);
        let uuid1 = Uuid1Gen::new(o.options.uuid_node, Arc::new(SystemClock));
        let auth_settings = Arc::new(crate::auth_settings::AuthState::of_file(
            o.options.ibparams.as_deref(),
        ));
        let ib_timezone = Arc::new(crate::ib_timezone::IbTimeZoneState::new(
            o.options.ibparams.as_deref(),
            o.options.params_source.clone(),
        ));
        let password_policies =
            crate::password_policies::Policies::of_rows(o.options.password_policies.as_deref());
        Ok(Arc::new_cyclic(|me| Application {
            model,
            store: o.store,
            unscoped_store,
            extensions: OnceLock::new(),
            extension_refusals: Default::default(),
            names,
            modules,
            types: OnceLock::new(),
            rights,
            sink: o.event_sink,
            options: o.options,
            catalog: o.catalog,
            uuid1,
            me: me.clone(),
            md: Mutex::new(Weak::new()),
            write_epoch: AtomicU64::new(0),
            stored_password_of: OnceLock::new(),
            lost_role_rights: OnceLock::new(),
            vt_cache: Default::default(),
            section_types: Default::default(),
            event_usages: Default::default(),
            exclusive: Default::default(),
            session_lock: Default::default(),
            auth_settings,
            ib_timezone,
            password_policies,
            written_users: Default::default(),
            edit_locks: Default::default(),
            query: OnceLock::new(),
            streams: Arc::new(AtomicUsize::new(0)),
            predefined: crate::predefined::Predefined::default(),
            numerator: Arc::default(),
            locks: Arc::default(),
            real_time_marks: Mutex::default(),
            poisoned_constants: Arc::default(),
            users: OnceLock::new(),
            bg_jobs: Default::default(),
            notices: Default::default(),
            module_ids: Default::default(),
            closed_by_roles: Default::default(),
            job_host: Mutex::new(None),
        }))
    }

    pub fn arc(&self) -> Option<Arc<Application>> {
        self.me.upgrade()
    }

    pub fn write_epoch(&self) -> u64 {
        self.write_epoch.load(Ordering::Acquire)
    }

    pub fn vt_cache(&self) -> &Arc<query_exec::vt_cache::VtCache> {
        &self.vt_cache
    }

    pub fn bump_write_epoch(&self) {
        self.write_epoch.fetch_add(1, Ordering::AcqRel);
    }

    pub(crate) fn query_ctx(&self) -> std::result::Result<&Arc<QueryCtx>, bsl_vm::HostError> {
        self.query_ctx_text().map_err(|e| {
            let t = format!("internal: {e}");
            bsl_vm::HostError::text(&t, &t)
        })
    }

    pub(crate) fn query_ctx_text(&self) -> std::result::Result<&Arc<QueryCtx>, &str> {
        let built = self.query.get_or_init(|| {
            let budget = match &self.options.memory_budget {
                Some(budget) => budget.clone(),
                None => memory_budget::MemoryBudget::try_new(memory_budget::Limits::new(
                    self.options.query_mem_limit,
                ))
                .map_err(|e| format!("query schema memory: {e}"))?,
            };
            let metadata = budget
                .try_reserve(memory_budget::Category::Metadata, 0)
                .map_err(|e| format!("query schema memory: {e}"))?;
            let evictor: Weak<dyn memory_budget::Evictor + Send> = Weak::<NoEviction>::new();
            let schema = query_ir::QuerySchema::build_admitted(
                &self.model.config,
                self.catalog,
                &metadata,
                evictor,
            )
            .map_err(|e| format!("query schema memory: {e}"))?
            .map_err(|e| format!("query schema: {e}"))?;
            let map = self.store.storage();
            let binding = schema
                .bind_storage(map)
                .map_err(|e| format!("query storage binding: {e}"))?;
            Ok(Arc::new(QueryCtx {
                schema: query_ir::schema::SchemaOwner::from_legacy(schema),
                binding,
                map: Arc::new(map.clone()),
                collation: Arc::new(bsl_prim::IcuCollation::new(&self.options.locale)),
                several_defined: std::sync::OnceLock::new(),
                _metadata: metadata,
            }))
        });
        built.as_ref().map_err(String::as_str)
    }

    pub(crate) fn live_streams(&self) -> &Arc<AtomicUsize> {
        &self.streams
    }

    pub(crate) fn touch_table(
        &self,
        t: ibschema::storage::TableId,
    ) -> std::result::Result<(), query_ir::HostError> {
        self.predefined
            .touch(self, t)
            .map_err(|e| crate::predefined::engine_error(&e))
    }

    #[doc(hidden)]
    pub fn predefined_item_names(&self, obj: crate::model::ObjId) -> Vec<([u8; 16], String)> {
        self.predefined.names(self, obj)
    }

    pub(crate) fn predefined(&self) -> &crate::predefined::Predefined {
        &self.predefined
    }

    pub(crate) fn numerator(&self) -> &Arc<crate::numerator::Numerator> {
        &self.numerator
    }

    pub(crate) fn last_real_time_mark(&self, zone: &str) -> Option<bsl_prim::BslDate> {
        self.real_time_marks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(zone)
            .copied()
    }

    pub(crate) fn poisoned_constants(
        &self,
    ) -> &Arc<Mutex<std::collections::HashSet<crate::model::ObjId>>> {
        &self.poisoned_constants
    }

    pub(crate) fn take_real_time_mark(
        &self,
        zone: &str,
        now: bsl_prim::BslDate,
    ) -> bsl_prim::BslDate {
        let mut marks = self
            .real_time_marks
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let now = now.trunc_seconds();
        let taken = match marks.get(zone) {
            Some(last) if now <= *last => last.add_seconds(&bsl_prim::Number::from(1)),
            _ => now,
        };
        marks.insert(zone.to_string(), taken);
        taken
    }

    #[doc(hidden)]
    pub fn reserved_codes(&self) -> (usize, usize) {
        (self.numerator.runs(), self.numerator.series())
    }

    pub fn locks(&self) -> &Arc<crate::locks::LockTable> {
        &self.locks
    }

    pub fn uuid1(&self) -> &Uuid1Gen {
        &self.uuid1
    }

    pub(crate) fn set_md_ctx(&self, cx: &Arc<crate::meta::MdCtx>) {
        *self.md.lock().unwrap_or_else(|e| e.into_inner()) = Arc::downgrade(cx);
    }

    pub(crate) fn md_ctx(&self) -> Option<Arc<crate::meta::MdCtx>> {
        self.md.lock().unwrap_or_else(|e| e.into_inner()).upgrade()
    }

    pub fn model(&self) -> &Arc<AppModel> {
        &self.model
    }

    pub fn store(&self) -> &Arc<dyn ibschema::store::Store> {
        &self.store
    }

    pub(crate) fn extensions(&self) -> &crate::extensions::Presence {
        self.extensions
            .get_or_init(|| crate::extensions::presence(self.unscoped_store.as_ref()))
    }

    pub(crate) fn unscoped_store(&self) -> &dyn ibschema::store::Store {
        self.unscoped_store.as_ref()
    }

    pub fn names(&self) -> &Arc<AppNamesImpl> {
        &self.names
    }

    pub fn modules(&self) -> &Modules {
        &self.modules
    }

    pub fn install_stored_password(&self, make: StoredPasswordOf) {
        let _ = self.stored_password_of.set(make);
    }

    pub(crate) fn stored_password_of(&self) -> Option<&StoredPasswordOf> {
        self.stored_password_of.get()
    }

    pub fn install_users(&self, cards: Vec<InfoBaseUserCard>, key: UserNameKey) -> Result<()> {
        let mut keyed = Vec::with_capacity(cards.len());
        for card in cards {
            if card.user.no_users || card.user.name.is_empty() {
                return Err(AppError::Unsupported(
                    "a user of the table without a name".into(),
                ));
            }
            let k = key(&card.user.name).ok_or_else(|| {
                AppError::Unsupported("a user name without a comparison key".into())
            })?;
            keyed.push((k, card));
        }
        keyed.sort_by(|a, b| a.0.cmp(&b.0));
        let twice = keyed.windows(2).any(|w| match w {
            [a, b] => a.0 == b.0,
            _ => false,
        });
        let mut ids: Vec<Uuid16> = keyed.iter().map(|(_, c)| c.user.uuid).collect();
        ids.sort_unstable_by_key(|u| *u.as_bytes());
        if twice || ids.windows(2).any(|w| w.first() == w.get(1)) {
            return Err(AppError::Unsupported(
                "two users with the same name or identifier".into(),
            ));
        }
        self.users
            .set(InfoBaseUsers { cards: keyed, key })
            .map_err(|_| {
                AppError::Unsupported("the users of the base are installed already".into())
            })
    }

    pub(crate) fn users(&self) -> Option<&InfoBaseUsers> {
        self.users.get()
    }

    pub fn release_form_locks(&self, session: u32, form: [u8; 16]) {
        self.edit_locks.release_form(session, form);
    }

    pub(crate) fn me(&self) -> std::sync::Weak<Application> {
        self.me.clone()
    }

    pub(crate) fn live_session_records(&self) -> Vec<crate::exclusive::LiveSessionRecord> {
        self.exclusive.live_records()
    }

    pub(crate) fn session_lock(&self) -> &Arc<crate::session_lock::SessionLockState> {
        &self.session_lock
    }

    pub(crate) fn auth_settings(&self) -> &Arc<crate::auth_settings::AuthState> {
        &self.auth_settings
    }

    pub(crate) fn master_node_file(&self) -> std::result::Result<Option<Vec<u8>>, String> {
        let source = self
            .options
            .params_source
            .as_ref()
            .ok_or_else(|| "PARAMS базы не читаются".to_string())?;
        source.read("master.inf")
    }

    pub(crate) fn ib_timezone(&self) -> &Arc<crate::ib_timezone::IbTimeZoneState> {
        &self.ib_timezone
    }

    pub(crate) fn password_policies(&self) -> &crate::password_policies::Policies {
        &self.password_policies
    }

    pub(crate) fn written_users(&self) -> &crate::users::WrittenUsers {
        &self.written_users
    }

    pub(crate) fn edit_locks(&self) -> &Arc<crate::object_locks::EditLocks> {
        &self.edit_locks
    }

    pub(crate) fn event_usages(&self) -> &crate::event_use::EventUsages {
        &self.event_usages
    }

    pub fn types(&self) -> Option<&AppTypes> {
        self.types.get()
    }

    pub fn log_server_start(&self, time: bsl_prim::BslDate, host: &str) {
        crate::event_log::server_started(self, time, host);
    }

    pub fn log_client_error(
        &self,
        time: bsl_prim::BslDate,
        host: &str,
        session: u32,
        comment: &str,
    ) {
        crate::event_log::client_error(self, time, host, session, comment);
    }

    pub fn set_module_ids(&self, ids: std::collections::HashMap<String, String>) {
        let _ = self.module_ids.set(ids);
    }

    pub fn module_id(&self, name: &str) -> Option<String> {
        self.module_ids.get()?.get(name).cloned()
    }

    pub fn event_sink(&self) -> &Arc<dyn evlog::EventSink> {
        &self.sink
    }

    pub fn options(&self) -> &AppOptions {
        &self.options
    }

    pub fn extension_object(&self, kind: &str, name: &str) -> Option<bsl_vm::HostError> {
        let folded = bsl_prim::fold_name(name);
        let (_, own) = self
            .options
            .extension_objects
            .iter()
            .find(|(k, n)| k == kind && bsl_prim::fold_name(n) == folded)?;
        let why = self
            .options
            .extension_model
            .refusal()
            .unwrap_or_else(|| "модель без расширений".to_string());
        Some(bsl_vm::HostError::not_implemented(
            &format!("объект расширения {own}"),
            &why,
        ))
    }

    pub fn extension_model(&self) -> &ExtensionModel {
        &self.options.extension_model
    }

    pub fn register(self: &Arc<Self>, reg: &mut bsl_vm::Registry) -> Result<()> {
        let query = Arc::new(crate::CallQueryProvider::new(self.clone())?);
        let platform_type = self
            .options
            .platform_type
            .clone()
            .unwrap_or_else(|| crate::server_env::platform_type().to_string());
        let machine = self.options.machine.clone();
        bsl_stdlib::values::register_system_info(
            reg,
            Some(Arc::new(move |ex, name| match name {
                "AppVariant" | "UserAgentInformation" => Some(bsl_vm::Value::from("")),
                "ClientID" => Some(bsl_stdlib::values::new_uuid(
                    crate::session::call_ctx(ex)
                        .and_then(|c| c.sess.client_id)
                        .unwrap_or([0; 16]),
                )),
                "PlatformType" => {
                    bsl_stdlib::api::system_enum_value("ТипПлатформы", &platform_type)
                }
                "OSVersion" => machine.os_version.as_deref().map(bsl_vm::Value::from),
                "Processor" => machine.processor.as_deref().map(bsl_vm::Value::from),
                "RAM" => machine.ram_mb.map(|mb| {
                    bsl_vm::Value::Number(bsl_prim::Number::from_i64(
                        i64::try_from(mb).unwrap_or(i64::MAX),
                    ))
                }),
                _ => None,
            })),
        );
        let types = AppTypes::register_with(&self.model, reg, Some(Arc::downgrade(self)))?;
        if let Err(second) = self.types.set(types) {
            debug_assert!(
                self.types.get().is_some_and(|t| t.same_ids(&second)),
                "a second registry of one Application got different type ids"
            );
        }
        let ty = self
            .catalog
            .find_type("ПараметрыСеанса")
            .map(TypeId::of_catalog)
            .ok_or_else(|| {
                AppError::Unsupported("the catalog has no type ПараметрыСеанса".into())
            })?;
        let app = self.clone();
        reg.global_prop(
            "ПараметрыСеанса",
            "SessionParameters",
            Arc::new(move |_| Ok(session_params_value(&app, ty))),
        );
        crate::meta::register(self, reg)?;
        crate::current_language::register(self, reg);
        crate::managers::register(self, reg);
        crate::kind_managers::register(self, reg);
        crate::xml_strings::register(reg);
        crate::platform_values::register(reg);
        crate::user_message::register(reg);
        crate::serial::deletion::register(self, reg);
        crate::rights::register(self, reg);
        crate::access_right::register(reg);
        crate::odata::register(self, reg);
        crate::functional_option::register(self, reg);
        crate::navlink::register(self, reg);
        crate::home_page::register(self, reg);
        crate::find_refs::register(self, reg);
        crate::users::register(self, reg)?;
        crate::session_info::register(self, reg);
        crate::temp_storage::register(reg);
        crate::exclusive::register(self, reg);
        crate::session_lock::register(self, reg);
        crate::auth_settings::register(self, reg);
        crate::ib_timezone::register(self, reg);
        crate::password_policies::register(self, reg);
        crate::server_env::register(self, reg);
        crate::misc_globals::register(self, reg);
        crate::client_env::register(self, reg);
        crate::client_types::register(reg);
        crate::client_iface::register(self, reg);
        crate::separation_mode::register(self, reg);
        crate::txn_globals::register(self, reg);
        crate::event_log::register(self, reg);
        crate::event_log_read::register(self, reg);
        crate::event_use::register(self, reg);
        crate::delete::register(self, reg);
        crate::data_lock::register(self, reg);
        crate::settings_storage::register(self, reg);
        crate::settings_desc::register(reg);
        crate::report_builder::register(self, reg);
        crate::query_builder::register(self, reg);
        crate::extensions::register(self, reg);
        crate::predefined::register(self, reg);
        crate::style::register(self, reg);
        crate::sched::register(self, reg);
        crate::bgjobs::register(self, reg);
        crate::notices::register(self, reg);
        bsl_stdlib::collab::register(reg);
        crate::fts::register(reg);
        crate::history::register(self, reg);
        crate::picture_lib::register(self, reg);
        crate::templates::register(self, reg);
        crate::addin::register(self, reg);
        crate::new_object::register(self, reg);
        query::register(reg, query);
        dcs_objects::register(reg);
        dcs_objects::register_library(reg, crate::templates::appearance_templates(self));
        sheet_doc::register(reg);
        Ok(())
    }

    pub fn has_right(&self, user: &SessionUser, target: RightTarget<'_>, right: Right) -> bool {
        let roles = if user.no_users {
            let main = self.rights.default_roles();
            if main.is_empty() || right.0.name() == "Administration" {
                return true;
            }
            main
        } else {
            user.roles.as_slice()
        };
        self.roles_have_right(roles, target, right)
    }

    fn roles_have_right(&self, roles: &[Uuid16], target: RightTarget<'_>, right: Right) -> bool {
        use crate::rights::MatrixTarget;
        match target {
            RightTarget::Configuration => {
                self.rights
                    .any_role_target(roles, MatrixTarget::Configuration, right)
            }
            RightTarget::Object(id) => {
                self.rights
                    .any_role_target(roles, MatrixTarget::Object(id), right)
            }
            RightTarget::StandardAttribute { owner, name } => self.rights.any_role_target(
                roles,
                MatrixTarget::StandardAttribute { owner, name },
                right,
            ),
            RightTarget::HttpMethod {
                service,
                template,
                method,
            } => self
                .http_method_id(service, template, method)
                .is_some_and(|id| {
                    self.rights
                        .any_role_target(roles, MatrixTarget::Object(id), right)
                }),
        }
    }

    pub fn form_roles(&self, ex: &mut Execution) -> Vec<Uuid16> {
        let Some(ctx) = crate::session::call_ctx(ex) else {
            return self.rights.default_roles().to_vec();
        };
        let user = ctx.sess.user();
        if user.no_users {
            self.rights.default_roles().to_vec()
        } else {
            user.roles.clone()
        }
    }

    pub fn cmi_roles_for_user(&self, user: &SessionUser) -> Option<Vec<Uuid16>> {
        if user.no_users {
            let main = self.rights.default_roles();
            (!main.is_empty()).then(|| main.to_vec())
        } else {
            Some(user.roles.clone())
        }
    }

    pub fn cmi_roles(&self, ex: &mut Execution) -> Option<Vec<Uuid16>> {
        let ctx = crate::session::call_ctx(ex)?;
        self.cmi_roles_for_user(ctx.sess.user())
    }

    pub fn cmi_has_right(
        &self,
        roles: Option<&[Uuid16]>,
        target: RightTarget<'_>,
        right: Right,
    ) -> bool {
        match roles {
            None => true,
            Some(rs) => self.roles_have_right(rs, target, right),
        }
    }

    pub fn session_md_right(
        &self,
        ex: &mut Execution,
        target: RightTarget<'_>,
        right: Right,
    ) -> bool {
        if ex.effective_flags().privileged {
            return true;
        }
        let Some(ctx) = crate::session::call_ctx(ex) else {
            return true;
        };
        self.has_right(ctx.sess.user(), target, right)
    }

    pub(crate) fn closed_to_session(
        &self,
        ex: &mut Execution,
        closes: impl FnOnce(&mut Execution) -> bool,
    ) -> bool {
        if ex.effective_flags().privileged {
            return false;
        }
        let Some(ctx) = crate::session::call_ctx(ex) else {
            return false;
        };
        let user = ctx.sess.user();
        let mut roles = if user.no_users {
            self.rights.default_roles().to_vec()
        } else {
            user.roles.clone()
        };
        roles.sort_unstable();
        let known = |known: &std::sync::Mutex<std::collections::HashMap<Vec<Uuid16>, bool>>| {
            let known = known
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            known.get(&roles).copied()
        };
        if let Some(closed) = known(&self.closed_by_roles) {
            return closed;
        }
        let closed = closes(ex);
        self.closed_by_roles
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(roles, closed);
        closed
    }

    pub fn session_has_role_restrictions(&self, ex: &mut Execution) -> bool {
        let Some(ctx) = crate::session::call_ctx(ex) else {
            return false;
        };
        let user = ctx.sess.user();
        !user.no_users || !self.rights.default_roles().is_empty()
    }

    fn http_method_id(&self, service: Uuid16, template: &str, method: &str) -> Option<Uuid16> {
        use md_model::ChildTag;
        let svc = self.model.config.object(service)?;
        let t = svc
            .children
            .iter()
            .find(|c| c.tag == ChildTag::URLTemplate && c.name == template)?;
        t.children
            .iter()
            .find(|c| c.tag == ChildTag::Method && c.name == method)
            .map(|c| c.id)
    }

    pub fn host(self: &Arc<Self>) -> Arc<dyn bsl_vm::AppHost> {
        Arc::new(AppHostImpl::new(self.clone()))
    }

    pub fn start_session(
        &self,
        ex: &mut Execution,
        start: SessionStart,
        hooks: &mut dyn SessionHooks,
    ) -> std::result::Result<SessionState, SessionError> {
        self.start_session_of(ex, start, None, hooks)
    }

    fn unread_role(&self, user: &SessionUser) -> Option<(String, Option<String>)> {
        if user.no_users {
            return None;
        }
        let config = &self.model.config;
        let missed = config
            .diagnostics
            .misses
            .keys()
            .any(|k| k.starts_with("rights:"));
        let without_extensions = matches!(self.extension_model(), ExtensionModel::NotComposed(_));
        user.roles.iter().find_map(|id| match config.object(*id) {
            None => without_extensions.then(|| (id.to_string(), None)),
            Some(role) if missed && role.rights().is_none() => {
                let of_role = format!("rights:unread:{id}:");
                let object = config
                    .diagnostics
                    .misses
                    .keys()
                    .find_map(|k| k.strip_prefix(&of_role));
                Some((role.name.clone(), object.map(str::to_owned)))
            }
            Some(_) => None,
        })
    }

    pub fn set_lost_role_rights(&self, lost: &[(String, String)]) {
        let config = &self.model.config;
        let found = lost
            .iter()
            .filter_map(|(extension, role)| {
                let name = bsl_prim::fold_name(role);
                let role = config
                    .of_kind(md_model::MdKind::Role)
                    .find(|o| bsl_prim::fold_name(&o.name) == name)?;
                Some((role.id, role.name.clone(), extension.clone()))
            })
            .collect();
        let _ = self.lost_role_rights.set(found);
    }

    pub fn lost_role_rights(&self) -> &[(Uuid16, String, String)] {
        self.lost_role_rights.get().map_or(&[], Vec::as_slice)
    }

    pub fn is_full(&self, user: &SessionUser) -> bool {
        use md_model::parts::{Right, RightTarget};
        let Some(administration) = Right::from_name("Administration") else {
            return false;
        };
        let data: Vec<Right> = ["Read", "Insert", "Update", "Delete"]
            .iter()
            .filter_map(|n| Right::from_name(n))
            .collect();
        let config = &self.model.config;
        user.roles
            .iter()
            .filter(|id| {
                !self
                    .lost_role_rights()
                    .iter()
                    .any(|(lost, _, _)| lost == *id)
            })
            .filter_map(|id| config.object(*id)?.rights())
            .any(|r| {
                r.set_for_new_objects
                    && r.set_for_attributes_by_default
                    && r.value(&RightTarget::Configuration, administration)
                    && !r.objects.iter().any(|o| {
                        o.rights.iter().any(|v| {
                            (!v.value && data.contains(&v.right))
                                || v.restrictions
                                    .iter()
                                    .any(|c| !c.condition.trim().is_empty() || !c.fields.is_empty())
                        })
                    })
            })
    }

    fn login_refusal(&self, user: &SessionUser) -> Option<(&'static str, String)> {
        let of_data_area = !user.no_users
            && self.users().is_some_and(|users| {
                users.cards().any(|c| {
                    c.user.uuid == user.uuid && c.properties.is_some_and(|p| p.of_data_area)
                })
            });
        if of_data_area {
            return Some((
                "Пользователь",
                format!("вход пользователя области данных {}", user.name),
            ));
        }
        let second_factor = !user.no_users
            && self.users().is_some_and(|users| {
                users.cards().any(|c| {
                    c.user.uuid == user.uuid && c.properties.is_some_and(|p| p.second_factor)
                })
            });
        if second_factor {
            return Some((
                "Пользователь",
                format!(
                    "вход пользователя {} со вторым фактором аутентификации",
                    user.name
                ),
            ));
        }
        let lost = self
            .lost_role_rights()
            .iter()
            .find(|(id, _, _)| !user.no_users && user.roles.contains(id));
        if let Some((_, role, extension)) = lost
            && !self.is_full(user)
        {
            return Some((
                "Роль",
                format!(
                    "права роли {role} из расширения {extension}: вход пользователя {}",
                    user.name
                ),
            ));
        }
        self.unread_role(user).map(|(role, object)| {
            let object = object.map_or(String::new(), |id| format!(": не разобран объект {id}"));
            (
                "Роль",
                format!("права роли {role} пользователя не прочитаны{object}"),
            )
        })
    }

    pub fn roles_outside(&self, user: &SessionUser) -> Vec<Uuid16> {
        if user.no_users {
            return Vec::new();
        }
        let config = &self.model.config;
        user.roles
            .iter()
            .filter(|id| config.object(**id).is_none())
            .copied()
            .collect()
    }

    pub fn serves(&self, user: &SessionUser) -> bool {
        self.login_refusal(user).is_none()
    }

    pub(crate) fn start_session_of(
        &self,
        ex: &mut Execution,
        start: SessionStart,
        job: Option<(Arc<crate::bgjobs::record::JobRecord>, Option<String>)>,
        hooks: &mut dyn SessionHooks,
    ) -> std::result::Result<SessionState, SessionError> {
        if let Some((what, why)) = self.login_refusal(&start.user) {
            return Err(SessionError::SessionModule(
                ex.error(bsl_vm::HostError::not_implemented(what, &why)),
            ));
        }
        let (job, area_zone) = job.map_or((None, None), |(record, zone)| (Some(record), zone));
        let record = crate::exclusive::LiveSessionRecord {
            number: start.number,
            app: start.app,
            user: start.user.clone(),
            started_at: start.started_at,
            job: job.clone(),
            computer: start.computer.clone(),
        };
        let mut state = SessionState::new(start, self.model.session_params.len());
        state.job = job;
        let presence = crate::exclusive::SessionPresence::new(&self.exclusive, record);
        if presence.blocked() {
            return Err(SessionError::Hook(
                "Не реализовано в реплике (Глобальный контекст.УстановитьМонопольныйРежим: начало сеанса при монопольном режиме другого сеанса)"
                    .into(),
            ));
        }
        state.presence = Some(presence);
        hooks.zones_set(&state)?;
        self.modules
            .initialize_globals(ex.lang())
            .map_err(SessionError::GlobalModule)?;
        self.begin_call(ex, state, CallOptions::default());
        let r = match crate::ib_timezone::of_new_session(self, ex, area_zone) {
            Ok(zone) => {
                if let Some(zone) = zone {
                    ex.set_session_time_zone(zone);
                }
                self.run_session_module(ex)
            }
            Err(e) => Err(ex.call_error(e)),
        };
        let (mut state, _) = self.end_call(ex);
        state.safe_mode_disabled = false;
        r.map(|()| state).map_err(SessionError::SessionModule)
    }

    pub fn bare_session(&self, start: SessionStart) -> SessionState {
        SessionState::new(start, self.model.session_params.len())
    }

    fn run_session_module(&self, ex: &mut Execution) -> std::result::Result<(), Exception> {
        let Some(m) = self.modules.session_module() else {
            return Ok(());
        };
        let inst = self.instance_in_call(ex, m)?;
        if inst.module().method(HANDLER).is_none() {
            return Ok(());
        }
        ex.call_privileged(&inst, HANDLER, &mut [Arg::Val(Value::Undefined)])
            .map(drop)
    }

    pub fn begin_call(&self, ex: &mut Execution, mut sess: SessionState, opts: CallOptions) {
        self.edit_locks.call_begins(sess.number());
        sess.presentations.forget_texts();
        let shared = std::mem::take(&mut sess.params);
        let reuse = std::mem::take(&mut sess.reuse);
        let mut params: Vec<ParamSlot> = shared
            .iter()
            .map(|s| match s {
                Some(sv) => sv.to_value(ex).map_or(ParamSlot::Unset, ParamSlot::Set),
                None => ParamSlot::Unset,
            })
            .collect();
        params.resize(self.model.session_params.len(), ParamSlot::Unset);
        debug_assert!(
            call_ctx(ex).is_none(),
            "begin_call over an existing call context"
        );
        ex.attach_reuse(reuse);
        let zone = match sess.time_zone.take() {
            Some(zone) => zone,
            None => ex.env().time_zone().to_owned(),
        };
        ex.set_session_time_zone(zone);
        let txn = Rc::new(crate::txn::CallTxn::default());
        let log_txn = txn.clone();
        ex.set_host_data(Box::new(CallContext {
            query: crate::queryhost::QueryCallState::new(self.me.clone(), txn.clone()),
            txn,
            sess,
            params,
            common: HashMap::new(),
            md_cache: HashMap::new(),
            mgr_cache: HashMap::new(),
            read_cache: HashMap::new(),
            presenting: false,
            selections: Vec::new(),
            opts,
            handler_modes: Vec::new(),
            temp: Default::default(),
            sent: Vec::new(),
            work_history: Vec::new(),
            options_without_rows: false,
        }));
        if let Ok(base) =
            crate::event_log::new_event(self, ex, evlog::Level::Information, String::new())
        {
            log_txn.set_log(crate::txn::TxnLog {
                sink: self.sink.clone(),
                base,
                begun: std::time::Instant::now(),
                fraction: std::time::Duration::from_micros(
                    u64::from(ex.env().now_utc().frac_ticks()) * 1_000_000
                        / bsl_prim::BslDate::TICKS_PER_SECOND.unsigned_abs(),
                ),
            });
        }
    }

    pub fn end_call(&self, ex: &mut Execution) -> (SessionState, CallOutcome) {
        let reuse = ex.detach_reuse();
        let ctx = ex
            .take_host_data()
            .and_then(|b| b.downcast::<CallContext>().ok());
        let Some(ctx) = ctx else {
            return (SessionState::detached(), CallOutcome::default());
        };
        let mut ctx = *ctx;
        ctx.query.end();
        for s in ctx.selections.drain(..) {
            if let Some(s) = s.upgrade() {
                s.release();
            }
        }
        let CallContext {
            mut sess,
            params,
            txn,
            temp,
            ..
        } = ctx;
        crate::temp_storage::end_call(ex, temp, &mut sess);
        let zone = ex.session_time_zone();
        sess.time_zone = (zone != ex.env().time_zone()).then(|| zone.to_owned());
        self.edit_locks.call_ends(sess.number());
        let rolled_back = txn.finish(self);
        sess.params = params
            .iter()
            .map(|s| match s {
                ParamSlot::Set(v) => SharedValue::from_value(v),
                ParamSlot::Unset | ParamSlot::Running => None,
            })
            .collect();
        sess.reuse = reuse;
        (sess, CallOutcome { rolled_back })
    }

    pub(crate) fn instance_in_call(
        &self,
        ex: &mut Execution,
        m: ModuleRef,
    ) -> std::result::Result<ModuleInstanceRef, Exception> {
        if let Some(i) = call_ctx(ex).and_then(|c| c.common.get(&m).cloned()) {
            return Ok(i);
        }
        let ctx = self.module_context(ex, m)?;
        let inst = self.modules.instance_with(ex, m, ctx)?;
        Ok(match call_ctx(ex) {
            Some(c) => c.common.entry(m).or_insert(inst).clone(),
            None => inst,
        })
    }

    fn module_context(
        &self,
        ex: &mut Execution,
        m: ModuleRef,
    ) -> std::result::Result<bsl_vm::ModuleContext, Exception> {
        if let (Some(storage), Some(app)) = (
            self.modules
                .name_of(m)
                .and_then(|n| n.strip_prefix("ХранилищеНастроек."))
                .and_then(|n| n.strip_suffix(".МодульМенеджера")),
            self.arc(),
        ) {
            return Ok(match crate::settings_cfg::manager(&app, storage) {
                Some(Value::Object(o)) => bsl_vm::ModuleContext::Object(o),
                _ => bsl_vm::ModuleContext::None,
            });
        }
        let (Some(obj), Some(app)) = (self.modules.manager_of(m), self.arc()) else {
            return Ok(bsl_vm::ModuleContext::None);
        };
        Ok(match crate::managers::of_object(&app, ex, obj)? {
            Value::Object(o) => bsl_vm::ModuleContext::Object(o),
            _ => bsl_vm::ModuleContext::None,
        })
    }

    pub fn module_instance(
        &self,
        ex: &mut Execution,
        m: ModuleTarget,
    ) -> std::result::Result<ModuleInstanceRef, Exception> {
        let name = match &m {
            ModuleTarget::Common(n) => format!("ОбщийМодуль.{n}.Модуль"),
            ModuleTarget::HttpService(id) => {
                self.service_module("HTTPСервис", md_model::MdKind::HTTPService, id)
            }
            ModuleTarget::WebService(id) => {
                self.service_module("WebСервис", md_model::MdKind::WebService, id)
            }
            ModuleTarget::Command(n) => n.clone(),
            ModuleTarget::Session => {
                let r = self.modules.session_module().ok_or_else(|| {
                    internal_error("internal: the configuration has no session module".into())
                })?;
                return self.instance_in_call(ex, r);
            }
        };
        let r = self
            .modules
            .module_ref(&name)
            .ok_or_else(|| internal_error(format!("internal: no module {name}")))?;
        self.instance_in_call(ex, r)
    }

    fn service_module(&self, prefix: &str, kind: md_model::MdKind, id: &Uuid16) -> String {
        let name = self
            .model
            .config
            .objects
            .iter()
            .find(|o| o.kind == kind && o.id == *id)
            .map_or_else(String::new, |o| o.name.clone());
        format!("{prefix}.{name}.Модуль")
    }

    pub fn compile_options<'a>(
        &'a self,
        name: &'a str,
        kind: bsl_compiler::ModuleKind,
    ) -> CompileOptions<'a> {
        CompileOptions {
            module_name: name,
            kind,
            context: ExecContext::Server,
            compat: self.modules.compat(),
            catalog: self.catalog,
            app: &*self.names,
            extension: None,
        }
    }
}

fn compat_of(model: &AppModel) -> Result<CompatMode> {
    let name = model.config.compatibility_mode().xml_name();
    CompatMode::from_xml_name(&name)
        .map_err(|e| AppError::Unsupported(format!("compatibility mode {}", e.0)))
}
