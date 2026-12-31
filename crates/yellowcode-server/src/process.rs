use crate::service::{
    wire::Unimplemented,
    ws::{self, WsError},
};
use crate::users::{Credentials, UserDirectory};
use appobj::{
    AppKind, AppOpen, Application, CallOptions, Right, RightTarget, SessionError, SessionHooks,
    SessionStart, SessionState, SessionUser,
};
use bsl_vm::{ExecOptions, Execution, Registry, Runtime, SessionEnv};
use rand::{TryRngCore, rngs::OsRng};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

pub const NATIVE_VERSION: u16 = 1;

const FIRST_LOGGED_SESSION: u32 = 4;

#[derive(Clone, Debug)]
pub struct NativeContext {
    pub version: u16,
    pub process_id: [u8; 16],
    pub epoch: [u8; 16],
    pub correlation_id: [u8; 16],
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionHandle([u8; 16]);
impl std::fmt::Debug for SessionHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SessionHandle(<redacted>)")
    }
}

#[derive(Clone, Copy)]
pub struct HttpMethod<'a> {
    pub service: appobj::model::Uuid16,
    pub template: &'a str,
    pub method: &'a str,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reuse {
    Keep,
    Close,
}

pub struct ProcessConfig {
    pub env: Arc<dyn SessionEnv>,
    pub exec: ExecOptions,
    pub idle_timeout: Duration,
    pub computer: String,
    pub schedule_jobs: Option<Duration>,
}

enum Principal<'a> {
    Login(Option<Credentials<'a>>),
    Session,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProcessError {
    #[error("cannot initialize the application runtime")]
    Open,
    #[error("invalid native request context")]
    Context,
    #[error("invalid credentials or session owner")]
    Unauthorized,
    #[error("method use is forbidden")]
    Forbidden,
    #[error("session is unavailable")]
    Gone,
    #[error("session is busy")]
    Busy,
    #[error("process is stopped")]
    Stopped,
    #[error("application call failed")]
    Call,
    #[error("instruction budget exhausted")]
    InstructionBudget,
    #[error("Внутренняя ошибка реплики")]
    Internal,
}
impl ProcessError {
    pub fn status(&self) -> u16 {
        match self {
            Self::Context => 400,
            Self::Unauthorized => 401,
            Self::Forbidden => 403,
            Self::Gone => 404,
            Self::Busy => 409,
            Self::Stopped => 503,
            Self::Open | Self::Call | Self::InstructionBudget | Self::Internal => 500,
        }
    }
}
impl From<bsl_vm::Exception> for ProcessError {
    fn from(error: bsl_vm::Exception) -> Self {
        match error {
            bsl_vm::Exception::Fatal(fatal) if fatal.kind == bsl_vm::FatalKind::Budget => {
                Self::InstructionBudget
            }
            bsl_vm::Exception::Fatal(fatal) => {
                let cause = fatal.cause.as_deref().map(exception_chain);
                match cause {
                    Some(cause) => {
                        eprintln!(
                            "yellowcode: an application call failed: {} <- {cause}",
                            fatal.text
                        )
                    }
                    None => eprintln!("yellowcode: an application call failed: {}", fatal.text),
                }
                Self::Call
            }
            bsl_vm::Exception::Catchable(info) => {
                eprintln!(
                    "yellowcode: an application call failed: {}",
                    exception_chain(&info)
                );
                Self::Call
            }
        }
    }
}

fn exception_chain(info: &bsl_vm::ErrorInfo) -> String {
    let mut parts = Vec::new();
    let mut cur = Some(info);
    while let Some(i) = cur {
        let module = i.module_name.to_string_lossy();
        let text = i.description.to_string_lossy().replace(['\r', '\n'], " ");
        parts.push(if module.is_empty() {
            text
        } else {
            format!("{text} {{{module}({})}}", i.line)
        });
        cur = i.cause.as_deref();
    }
    parts.join(" <- ")
}

#[derive(Debug)]
pub enum StartError<R> {
    Process(ProcessError),
    Raised(R),
}

#[derive(Debug)]
enum Started {
    Process(ProcessError),
    Session(SessionError),
}

impl From<ProcessError> for Started {
    fn from(error: ProcessError) -> Self {
        Self::Process(error)
    }
}

impl From<appobj::SessionError> for ProcessError {
    fn from(error: appobj::SessionError) -> Self {
        match error {
            appobj::SessionError::GlobalModule(error)
            | appobj::SessionError::SessionModule(error) => error.into(),
            appobj::SessionError::Hook(_) => Self::Call,
        }
    }
}

enum Outcome {
    Answer(Vec<u8>),
    Fault(String),
}

struct Slot {
    user: SessionUser,
    number: u32,
    last_used: Instant,
    last_used_offset_ns: u64,
    state: Option<SessionState>,
    _notices: NoticesOnClose,
}

struct NoticesOnClose {
    app: Arc<Application>,
    number: u32,
}

impl Drop for NoticesOnClose {
    fn drop(&mut self) {
        self.app.close_notifications(self.number);
    }
}
struct Sessions {
    accepting: bool,
    slots: HashMap<SessionHandle, Slot>,
}

pub struct RuntimeProcess {
    app: Arc<Application>,
    services: crate::service::ServiceTable,
    ws: crate::service::ws::WsTable,
    runtime: Runtime,
    directory: UserDirectory,
    config: ProcessConfig,
    process_id: [u8; 16],
    epoch: [u8; 16],
    sessions: Mutex<Sessions>,
    numbers: Arc<AtomicU32>,
    _jobs: Arc<dyn appobj::JobHost>,
    planner: Mutex<
        Option<(
            Arc<std::sync::atomic::AtomicBool>,
            std::thread::JoinHandle<()>,
        )>,
    >,
    notice: OnceLock<Notice>,
    told_roles: Mutex<std::collections::HashSet<brace::Guid>>,
    told_lost_rights: Mutex<std::collections::HashSet<brace::Guid>>,
    idle_clock_offset_ns: std::sync::atomic::AtomicU64,
    separation: OnceLock<LogSeparation>,
    extension_logic: yellowcode_core::service::thin::ExtensionLogic,
}

struct LogSeparation {
    separators: Vec<appobj::LogSeparator>,
    sink: Arc<crate::thin::evlog::SeparatingSink>,
}

pub type Notice = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Copy)]
enum Login {
    Rehashed,
    WebService,
}

const REHASH_WAIT: Duration = Duration::from_secs(1);

fn opaque_id() -> Result<[u8; 16], ProcessError> {
    let mut bytes = [0; 16];
    OsRng
        .try_fill_bytes(&mut bytes)
        .map_err(|_| ProcessError::Internal)?;
    if bytes == [0; 16] {
        return Err(ProcessError::Internal);
    }
    Ok(bytes)
}

impl RuntimeProcess {
    pub fn refuse_web_services(&mut self, names: Vec<String>) {
        self.ws.extension = names;
    }

    pub fn set_extension_logic(&mut self, logic: yellowcode_core::service::thin::ExtensionLogic) {
        self.app.set_lost_role_rights(&logic.lost_role_rights());
        self.extension_logic = logic;
    }

    pub(crate) fn extension_logic(&self) -> &yellowcode_core::service::thin::ExtensionLogic {
        &self.extension_logic
    }

    pub fn open(
        open: AppOpen,
        directory: UserDirectory,
        config: ProcessConfig,
    ) -> Result<Self, ProcessError> {
        Self::open_with(open, directory, config, |_| {})
    }

    pub fn open_with(
        open: AppOpen,
        directory: UserDirectory,
        config: ProcessConfig,
        extend: impl FnOnce(&mut Registry),
    ) -> Result<Self, ProcessError> {
        catch_unwind(AssertUnwindSafe(|| {
            let mut open = open;
            open.options.server_name = config.computer.clone();
            let catalog = open.catalog;
            let services = crate::service::ServiceTable::from_config(&open.config)?;
            let ws = crate::service::ws::WsTable::from_config(&open.config);
            let app = Application::open(open).map_err(|_| ProcessError::Open)?;
            let mut config = config;
            config.env = in_mode(config.env, app.modules().compat());
            directory.with_cards(app.event_sink().enabled());
            app.install_users(directory.cards(), directory.name_key())
                .map_err(|_| ProcessError::Open)?;
            app.install_stored_password(directory.stored_password_of());
            let mut registry = Registry::new(catalog);
            bsl_stdlib::register(&mut registry);
            app.register(&mut registry)
                .map_err(|_| ProcessError::Open)?;
            crate::service::objects::register(&mut registry);
            form_host::register(&mut registry);
            extend(&mut registry);
            let runtime = Runtime::new(catalog, registry, app.host());
            let numbers = Arc::new(AtomicU32::new(FIRST_LOGGED_SESSION));
            let jobs: Arc<dyn appobj::JobHost> = Arc::new(appobj::ThreadJobHost::new(
                runtime.clone(),
                &app,
                config.env.clone(),
                config.exec.clone(),
                {
                    let numbers = numbers.clone();
                    Arc::new(move || numbers.fetch_add(1, Ordering::SeqCst))
                },
            ));
            app.install_job_host(&jobs);
            let planner = match config.schedule_jobs {
                Some(first) => Some(
                    start_planner(&app, &runtime, &config, first)
                        .map_err(|_| ProcessError::Open)?,
                ),
                None => None,
            };
            Ok(Self {
                app,
                services,
                ws,
                runtime,
                directory,
                config,
                process_id: opaque_id()?,
                epoch: opaque_id()?,
                sessions: Mutex::new(Sessions {
                    accepting: true,
                    slots: HashMap::new(),
                }),
                numbers,
                _jobs: jobs,
                planner: Mutex::new(planner),
                notice: OnceLock::new(),
                told_roles: Mutex::default(),
                told_lost_rights: Mutex::default(),
                idle_clock_offset_ns: std::sync::atomic::AtomicU64::new(0),
                separation: OnceLock::new(),
                extension_logic: yellowcode_core::service::thin::ExtensionLogic::default(),
            })
        }))
        .unwrap_or(Err(ProcessError::Internal))
    }

    pub fn application(&self) -> &Arc<Application> {
        &self.app
    }

    pub fn context(&self, correlation_id: [u8; 16]) -> NativeContext {
        NativeContext {
            version: NATIVE_VERSION,
            process_id: self.process_id,
            epoch: self.epoch,
            correlation_id,
        }
    }

    fn lock(&self) -> MutexGuard<'_, Sessions> {
        self.sessions.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn on_notice(&self, notice: Notice) {
        let _ = self.notice.set(notice);
    }

    fn admit(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
    ) -> Result<SessionUser, ProcessError> {
        self.admit_context(context)?;
        self.directory
            .authenticate(credentials)
            .map_err(|_| ProcessError::Unauthorized)
    }

    fn rehash(&self, credentials: Credentials<'_>, login: Login, number: u32, app: AppKind) {
        let result = catch_unwind(AssertUnwindSafe(|| match login {
            Login::Rehashed => self
                .directory
                .rehash_after_login(credentials, REHASH_WAIT, || {
                    let mut ex = self
                        .runtime
                        .execution(self.config.env.clone(), self.config.exec.clone());
                    appobj::local_now(&mut ex)
                }),
            Login::WebService => self
                .directory
                .refuse_rehash(credentials, "the record ibsrv writes after a login by /ws"),
        }));
        let refusal = match result {
            Ok(Ok(crate::users::Rehash::Rewritten(_, Some(card)))) => {
                let mut e = self.record(app, number, None, "_$User$_.Update");
                e.data = card.0;
                self.app.event_sink().write(e);
                return;
            }
            Ok(Ok(_)) => return,
            Ok(Err(e)) => e.to_string(),
            Err(_) => "internal error".to_owned(),
        };
        if let Some(notice) = self.notice.get() {
            notice(&format!(
                "the password rehash at a login is not done: {refusal}"
            ));
        }
    }

    fn admit_context(&self, context: &NativeContext) -> Result<(), ProcessError> {
        if context.version != NATIVE_VERSION
            || context.process_id != self.process_id
            || context.epoch != self.epoch
            || context.correlation_id == [0; 16]
        {
            return Err(ProcessError::Context);
        }
        if !self.lock().accepting {
            return Err(ProcessError::Stopped);
        }
        Ok(())
    }

    fn next_number(&self) -> Result<u32, ProcessError> {
        let sessions = self.lock();
        if !sessions.accepting {
            return Err(ProcessError::Stopped);
        }
        let number = self.numbers.fetch_add(1, Ordering::SeqCst);
        if number == u32::MAX {
            return Err(ProcessError::Internal);
        }
        Ok(number)
    }

    fn local_now(&self) -> bsl_vm::BslDate {
        bsl_stdlib::server_local_now(&*self.config.env)
    }

    fn record(
        &self,
        app: AppKind,
        number: u32,
        user: Option<evlog::UserRef>,
        event: &str,
    ) -> evlog::Event {
        evlog::Event {
            time: self.local_now(),
            level: evlog::Level::Information,
            status: evlog::TxStatus::None,
            txn: None,
            user,
            computer: self.config.computer.clone(),
            app: appobj::log_events::app_name(app).to_owned(),
            connection: number,
            session: number,
            event: event.to_owned(),
            comment: String::new(),
            metadata: evlog::Meta::None,
            data: evlog::data::undefined(),
            data_presentation: String::new(),
            server: self.config.computer.clone(),
            main_port: 0,
            aux_port: 0,
            separators: Vec::new(),
        }
    }

    pub fn log_start(&self) -> Result<(), ProcessError> {
        if let Some(sep) = self.separation.get() {
            let number = FIRST_LOGGED_SESSION - 1;
            sep.sink.startup_session(number);
            for mut e in self.zone_records(&sep.separators, AppKind::BackgroundJob, number) {
                e.app = "ImplAppID".to_owned();
                self.app.event_sink().write(e);
            }
            let number = self.next_number()?;
            sep.sink.startup_session(number);
            for e in self.zone_records(&sep.separators, AppKind::BackgroundJob, number) {
                self.app.event_sink().write(e);
            }
            let e = self.record(
                AppKind::BackgroundJob,
                number,
                Some(evlog::UserRef::nobody()),
                "_$Session$_.Start",
            );
            self.app.event_sink().write(e);
            return Ok(());
        }
        let number = self.next_number()?;
        let e = self.record(
            AppKind::BackgroundJob,
            number,
            Some(evlog::UserRef::nobody()),
            "_$Session$_.Start",
        );
        self.app.event_sink().write(e);
        Ok(())
    }

    fn zone_records(
        &self,
        separators: &[appobj::LogSeparator],
        app: AppKind,
        number: u32,
    ) -> Vec<evlog::Event> {
        zone_changes(separators, || {
            self.record(app, number, Some(evlog::UserRef::nobody()), "")
        })
    }

    pub(crate) fn set_log_separation(
        &self,
        separators: Vec<appobj::LogSeparator>,
        sink: Arc<crate::thin::evlog::SeparatingSink>,
    ) {
        sink.set_separators(&separators);
        let _ = self.separation.set(LogSeparation { separators, sink });
    }

    pub fn with_execution<T>(&self, run: impl FnOnce(&Application, &mut Execution) -> T) -> T {
        let mut ex = self
            .runtime
            .execution(self.config.env.clone(), self.config.exec.clone());
        run(&self.app, &mut ex)
    }

    pub fn log_authentication_error(&self, name: &str, app: AppKind) -> Result<(), ProcessError> {
        let number = self.next_number()?;
        let mut e = self.record(app, number, None, "_$Session$_.AuthenticationError");
        e.data = evlog::data::authentication(name, "АутентификацияСтандартная");
        self.app.event_sink().write(e);
        Ok(())
    }

    pub fn log_client_event(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        event: &str,
        level: evlog::Level,
        comment: &str,
    ) -> Result<(), ProcessError> {
        self.admit_context(context)?;
        let (user, number) = {
            let sessions = self.lock();
            let slot = sessions.slots.get(&handle).ok_or(ProcessError::Gone)?;
            (slot.user.clone(), slot.number)
        };
        let mut e = self.record(
            AppKind::ThinClient,
            number,
            Some(evlog::UserRef {
                uuid: user.uuid,
                name: user.name,
            }),
            event,
        );
        e.level = level;
        e.comment = comment.to_owned();
        self.app.event_sink().write(e);
        Ok(())
    }

    pub fn open_session(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
    ) -> Result<SessionHandle, ProcessError> {
        self.open_session_of(context, credentials, AppKind::HttpService, Login::Rehashed)
    }

    pub fn open_client_session(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
    ) -> Result<SessionHandle, ProcessError> {
        self.open_client_session_raising(context, credentials, |_| ())
            .map_err(|e| match e {
                StartError::Process(e) => e,
                StartError::Raised(()) => ProcessError::Call,
            })
    }

    pub fn open_client_session_raising<R: Send>(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
        raised: impl FnOnce(&bsl_vm::Exception) -> R,
    ) -> Result<SessionHandle, StartError<R>> {
        match self.open_session_raising(context, credentials, AppKind::ThinClient, Login::Rehashed)
        {
            Ok(handle) => Ok(handle),
            Err(Started::Process(e)) => Err(StartError::Process(e)),
            Err(Started::Session(
                SessionError::GlobalModule(e) | SessionError::SessionModule(e),
            )) if matches!(&e, bsl_vm::Exception::Catchable(_))
                || matches!(&e, bsl_vm::Exception::Fatal(f) if f.kind == bsl_vm::FatalKind::ModuleInit) =>
            {
                Err(StartError::Raised(raised(&e)))
            }
            Err(Started::Session(e)) => Err(StartError::Process(e.into())),
        }
    }

    fn open_session_of(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
        app: AppKind,
        login: Login,
    ) -> Result<SessionHandle, ProcessError> {
        self.open_session_raising(context, credentials, app, login)
            .map_err(|e| match e {
                Started::Process(e) => e,
                Started::Session(e) => e.into(),
            })
    }

    fn open_session_raising(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
        app: AppKind,
        login: Login,
    ) -> Result<SessionHandle, Started> {
        let user = self.admit(context, credentials)?;
        let number = self.next_number()?;
        if let Some(credentials) = credentials
            && self.app.serves(&user)
        {
            self.rehash(credentials, login, number, app);
        }
        let handle = SessionHandle(opaque_id()?);
        let mut execution = None;
        let started = catch_unwind(AssertUnwindSafe(|| {
            self.initialize_session(&mut execution, user.clone(), number, app)
        }));
        let cleanup = self.cleanup(&mut execution);
        let disposed = catch_unwind(AssertUnwindSafe(|| drop(execution)));
        let state = match (started, cleanup, disposed) {
            (Ok(Ok(state)), Ok(None), Ok(()))
                if state.number() == number && state.user() == &user =>
            {
                state
            }
            (Ok(Err(error)), Ok(None), Ok(())) => return Err(error),
            _ => return Err(ProcessError::Internal.into()),
        };
        let outside = self.app.roles_outside(&user);
        if !outside.is_empty()
            && let Some(notice) = self.notice.get()
            && self
                .told_roles
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(user.uuid)
        {
            let ids: Vec<String> = outside.iter().map(ToString::to_string).collect();
            notice(&format!(
                "the user {} has roles the configuration does not have, they give it no rights: {}",
                user.name,
                ids.join(", ")
            ));
        }
        let lost = self.app.lost_role_rights();
        if !lost.is_empty()
            && !user.no_users
            && self.app.is_full(&user)
            && let Some(notice) = self.notice.get()
            && self
                .told_lost_rights
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(user.uuid)
        {
            for (_, role, extension) in lost {
                notice(&format!(
                    "the administrator {} entered a base whose extension {extension:?} gives rights to the role {role:?}: they are \
not applied, its users without a role of full rights are refused",
                    user.name
                ));
            }
        }
        let mut sessions = self.lock();
        if !sessions.accepting {
            return Err(ProcessError::Stopped.into());
        }
        if sessions.slots.contains_key(&handle) {
            return Err(ProcessError::Internal.into());
        }
        sessions.slots.insert(
            handle,
            Slot {
                user,
                number,
                last_used: Instant::now(),
                last_used_offset_ns: self.idle_clock_offset(),
                state: Some(state),
                _notices: NoticesOnClose {
                    app: self.app.clone(),
                    number,
                },
            },
        );
        Ok(handle)
    }

    fn initialize_session(
        &self,
        execution: &mut Option<Execution>,
        user: SessionUser,
        number: u32,
        app: AppKind,
    ) -> Result<SessionState, Started> {
        let mut init_options = self.config.exec.clone();
        init_options.safe_mode_disabled = false;
        *execution = Some(
            self.runtime
                .execution(self.config.env.clone(), init_options),
        );
        let ex = execution
            .as_mut()
            .ok_or(Started::Process(ProcessError::Internal))?;
        let start = SessionStart {
            user,
            number,
            app,
            computer: self.config.computer.clone(),
            started_at: self.config.env.now_utc(),
        };
        self.app
            .start_session(ex, start, &mut SessionEvents { process: self })
            .map_err(Started::Session)
    }

    pub fn call<T: Send>(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        credentials: Option<Credentials<'_>>,
        method: HttpMethod<'_>,
        reuse: Reuse,
        run: impl FnOnce(&Application, &mut Execution) -> Result<T, ProcessError>,
    ) -> Result<T, ProcessError> {
        self.call_as(
            context,
            handle,
            Principal::Login(credentials),
            Some(RightTarget::HttpMethod {
                service: method.service,
                template: method.template,
                method: method.method,
            }),
            reuse,
            run,
        )
    }

    pub fn client_call<T: Send>(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        run: impl FnOnce(&Application, &mut Execution) -> Result<T, ProcessError>,
    ) -> Result<T, ProcessError> {
        self.call_as(context, handle, Principal::Session, None, Reuse::Keep, run)
    }

    pub fn interface_language(&self) -> bsl_vm::Lang {
        self.config.env.interface_language()
    }

    pub fn client_call_in<T: Send>(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        lang: Option<bsl_vm::Lang>,
        run: impl FnOnce(&Application, &mut Execution) -> Result<T, ProcessError>,
    ) -> Result<T, ProcessError> {
        self.call_as_in(
            context,
            handle,
            Principal::Session,
            None,
            Reuse::Keep,
            lang,
            run,
        )
    }

    pub fn touch_client_session(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
    ) -> Result<(), ProcessError> {
        self.admit_context(context)?;
        let mut sessions = self.lock();
        if !sessions.accepting {
            return Err(ProcessError::Stopped);
        }
        let slot = sessions.slots.get_mut(&handle).ok_or(ProcessError::Gone)?;
        if self.slot_is_idle(slot) {
            let removed = sessions.slots.remove(&handle);
            drop(sessions);
            drop(removed);
            return Err(ProcessError::Gone);
        }
        slot.last_used = Instant::now();
        slot.last_used_offset_ns = self.idle_clock_offset();
        Ok(())
    }

    pub fn close_client_session(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
    ) -> Result<(), ProcessError> {
        self.admit_context(context)?;
        let mut sessions = self.lock();
        let removed = sessions.slots.remove(&handle).ok_or(ProcessError::Gone)?;
        drop(sessions);
        drop(removed);
        Ok(())
    }

    fn call_as<T: Send>(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        principal: Principal<'_>,
        target: Option<RightTarget<'_>>,
        reuse: Reuse,
        run: impl FnOnce(&Application, &mut Execution) -> Result<T, ProcessError>,
    ) -> Result<T, ProcessError> {
        self.call_as_in(context, handle, principal, target, reuse, None, run)
    }

    #[allow(clippy::too_many_arguments)]
    fn call_as_in<T: Send>(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        principal: Principal<'_>,
        target: Option<RightTarget<'_>>,
        reuse: Reuse,
        lang: Option<bsl_vm::Lang>,
        run: impl FnOnce(&Application, &mut Execution) -> Result<T, ProcessError>,
    ) -> Result<T, ProcessError> {
        let login = match principal {
            Principal::Login(credentials) => Some(self.admit(context, credentials)?),
            Principal::Session => {
                self.admit_context(context)?;
                None
            }
        };
        let (state, number, user) = {
            let mut sessions = self.lock();
            if !sessions.accepting {
                return Err(ProcessError::Stopped);
            }
            let slot = sessions.slots.get_mut(&handle).ok_or(ProcessError::Gone)?;
            if login.as_ref().is_some_and(|u| slot.user != *u) {
                return Err(ProcessError::Unauthorized);
            }
            let user = login.unwrap_or_else(|| slot.user.clone());
            if self.slot_is_idle(slot) {
                let removed = sessions.slots.remove(&handle);
                drop(sessions);
                drop(removed);
                return Err(ProcessError::Gone);
            }
            if let Some(target) = target {
                let use_right =
                    md_model::parts::Right::from_name("Use").ok_or(ProcessError::Internal)?;
                if !self.app.has_right(&user, target, Right(use_right)) {
                    return Err(ProcessError::Forbidden);
                }
            }
            (
                slot.state.take().ok_or(ProcessError::Busy)?,
                slot.number,
                user,
            )
        };
        let mut execution = None;
        let result = catch_unwind(AssertUnwindSafe(|| {
            let env = match lang {
                Some(lang) if lang != self.config.env.interface_language() => {
                    Arc::new(ErrorLanguage {
                        inner: self.config.env.clone(),
                        lang,
                    }) as Arc<dyn SessionEnv>
                }
                _ => self.config.env.clone(),
            };
            execution = Some(self.runtime.execution(env, self.config.exec.clone()));
            let ex = execution.as_mut().ok_or(ProcessError::Internal)?;
            self.app.begin_call(
                ex,
                state,
                CallOptions {
                    safe_mode_disabled: self.config.exec.safe_mode_disabled,
                    job: None,
                },
            );
            run(&self.app, ex)
        }));
        let cleanup = self.cleanup(&mut execution);
        let disposed = catch_unwind(AssertUnwindSafe(|| drop(execution)));
        let (result, state) = match (result, cleanup, disposed) {
            (Ok(result), Ok(Some(state)), Ok(()))
                if state.number() == number && state.user() == &user =>
            {
                (result, Some(state))
            }
            _ => (Err(ProcessError::Internal), None),
        };
        let completion = self.complete(handle, &user, number, state, reuse);
        if result.as_ref().err() == Some(&ProcessError::Internal) {
            return result;
        }
        completion?;
        result
    }

    pub fn service_call_fresh(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
        request: &crate::service::RequestData,
    ) -> Result<crate::service::ResponseData, crate::service::ServiceError> {
        self.services.service(&request.path)?;
        let handle = self.open_session(context, credentials)?;
        let result = self.service_call(context, handle, credentials, Reuse::Keep, request);
        let closed = self.close_session(context, handle, credentials);
        match result {
            Ok(response) => {
                closed?;
                Ok(response)
            }
            Err(error) => Err(error),
        }
    }

    pub fn service_call(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        credentials: Option<Credentials<'_>>,
        reuse: Reuse,
        request: &crate::service::RequestData,
    ) -> Result<crate::service::ResponseData, crate::service::ServiceError> {
        self.services.service(&request.path)?;
        self.admit(context, credentials)?;
        self.service_call_as(
            context,
            handle,
            Principal::Login(credentials),
            reuse,
            request,
        )
    }

    pub fn service_call_in_session(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        reuse: Reuse,
        request: &crate::service::RequestData,
    ) -> Result<crate::service::ResponseData, crate::service::ServiceError> {
        self.services.service(&request.path)?;
        self.admit_context(context)?;
        self.service_call_as(context, handle, Principal::Session, reuse, request)
    }

    pub fn http_service(
        &self,
        path: &str,
    ) -> Result<&crate::service::ServiceDef, crate::service::RouteError> {
        self.services.service(path)
    }

    fn service_call_as(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        principal: Principal<'_>,
        reuse: Reuse,
        request: &crate::service::RequestData,
    ) -> Result<crate::service::ResponseData, crate::service::ServiceError> {
        let route = self.services.route(&request.method, &request.path)?;
        self.call_as(
            context,
            handle,
            principal,
            Some(RightTarget::HttpMethod {
                service: route.service.id,
                template: &route.template.name,
                method: &route.method.name,
            }),
            reuse,
            |app, ex| {
                let input = crate::service::objects::request(
                    ex,
                    request,
                    &request.base_url,
                    &route.relative_url,
                    &route.params,
                )?;
                let instance =
                    app.module_instance(ex, appobj::ModuleTarget::HttpService(route.service.id))?;
                let result = ex.call(
                    &instance,
                    &route.method.handler,
                    &mut [bsl_vm::Arg::Val(input)],
                )?;
                crate::service::objects::response(ex, &result)
            },
        )
        .map_err(Into::into)
    }

    pub fn ws_call_fresh(
        &self,
        context: &NativeContext,
        credentials: Option<Credentials<'_>>,
        request: &crate::service::RequestData,
    ) -> Result<crate::service::ResponseData, WsError> {
        let service = self.ws.service(&request.path)?;
        if request.method == "GET" {
            let user = self.admit(context, credentials)?;
            if !self.app.serves(&user) {
                return Err(ProcessError::Unauthorized.into());
            }
            return Ok(ws::page(request)?);
        }
        if service.reuse != "DontUse" {
            return Err(
                Unimplemented("a web service with ReuseSessions other than DontUse").into(),
            );
        }
        let handle = self.open_session_of(
            context,
            credentials,
            AppKind::HttpService,
            Login::WebService,
        )?;
        let result = self.ws_in_session(context, handle, credentials, Reuse::Keep, request);
        let closed = self.close_session(context, handle, credentials);
        match result {
            Ok(response) => {
                closed?;
                Ok(response)
            }
            Err(error) => Err(error),
        }
    }

    fn ws_in_session(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        credentials: Option<Credentials<'_>>,
        reuse: Reuse,
        request: &crate::service::RequestData,
    ) -> Result<crate::service::ResponseData, WsError> {
        let service = self.ws.service(&request.path)?;
        self.admit(context, credentials)?;
        if request.method != "POST" {
            return Err(Unimplemented("a web service request other than GET and POST").into());
        }
        if !request.query.is_empty() {
            return Err(Unimplemented("a query in the target of a SOAP call").into());
        }
        let version = ws::soap::check_content_type(&request.headers)?;
        let v11 = version == ws::soap::Version::V11;
        let answer = |status: u16, body: Vec<u8>| crate::service::ResponseData {
            status,
            headers: vec![(
                "Content-Type".to_owned(),
                ws::soap::content_type(version).to_owned(),
            )],
            body,
        };
        let envelope = match ws::soap::parse(&request.body)? {
            Ok(envelope) => envelope,
            Err((envelope_version, text)) => {
                if envelope_version != version {
                    return Err(Unimplemented(
                        "a SOAP envelope of another version than the Content-Type of the request",
                    )
                    .into());
                }
                if !v11 {
                    return Err(Unimplemented(
                        "the SOAP 1.2 Fault of a request body that is not well-formed XML",
                    )
                    .into());
                }
                crate::service::wire::russian(crate::service::wire::Call::of(
                    &request.method,
                    &request.headers,
                ))?;
                return Ok(answer(500, ws::soap::fault(&text)?));
            }
        };
        if envelope.version != version {
            return Err(Unimplemented(
                "a SOAP envelope of another version than the Content-Type of the request",
            )
            .into());
        }
        let (op, params) = match ws::soap::bind(service, envelope)? {
            ws::soap::Bound::Call(op, params) => (op, params),
            ws::soap::Bound::Fault(text) => return Ok(answer(500, ws::soap::fault(text)?)),
            ws::soap::Bound::TooFew(op) => {
                return match self.call_as(
                    context,
                    handle,
                    Principal::Login(credentials),
                    Some(RightTarget::Object(op.id)),
                    reuse,
                    |_, _| Ok(()),
                ) {
                    Ok(()) => Ok(answer(
                        500,
                        ws::soap::fault(&ws::soap::too_few_parameters())?,
                    )),
                    Err(ProcessError::Forbidden) => Err(Unimplemented(
                        "missing SOAP parameters of an operation without Use",
                    )
                    .into()),
                    Err(error) => Err(error.into()),
                };
            }
        };
        crate::service::wire::russian(crate::service::wire::Call::of(
            &request.method,
            &request.headers,
        ))?;
        let result = self.call_as(
            context,
            handle,
            Principal::Login(credentials),
            Some(RightTarget::Object(op.id)),
            reuse,
            |app, ex| {
                if let Err(refusal) = ws::admit_operation(op) {
                    return Ok(Err(refusal));
                }
                let mut args = Vec::with_capacity(params.len());
                for (p, sent) in op.parameters.iter().zip(&params) {
                    match ws::values::argument(ex, &p.xdto, p.nillable, sent)? {
                        Ok(value) => args.push(bsl_vm::Arg::Val(value)),
                        Err(refusal) => return Ok(Err(refusal)),
                    }
                }
                let instance =
                    app.module_instance(ex, appobj::ModuleTarget::WebService(service.id))?;
                let value = match ex.call(&instance, &op.procedure, &mut args) {
                    Ok(value) => value,
                    Err(error @ bsl_vm::Exception::Fatal(_)) => return Err(error.into()),
                    Err(bsl_vm::Exception::Catchable(info)) => {
                        if let Err(refusal) = ws::soap::admit_exception(&info) {
                            return Ok(Err(refusal));
                        }
                        return Ok(Ok(Outcome::Fault(ws::soap::exception_text(&info))));
                    }
                };
                Ok(match ws::values::answer(ex, &op.returns, &value)? {
                    Ok(text) => ws::soap::response(service, op, &text).map(Outcome::Answer),
                    Err(refusal) => Err(refusal),
                })
            },
        );
        match result {
            Ok(Ok(Outcome::Answer(_))) if !v11 => {
                Err(Unimplemented("a SOAP 1.2 answer other than the Fault of an exception").into())
            }
            Ok(Ok(Outcome::Answer(body))) => Ok(answer(200, body)),
            Ok(Ok(Outcome::Fault(text))) => {
                Ok(answer(500, ws::soap::exception_fault(version, &text)?))
            }
            Ok(Err(refusal)) => Err(refusal.into()),
            Err(ProcessError::Forbidden) if !v11 => {
                Err(Unimplemented("the SOAP 1.2 Fault of an operation without Use").into())
            }
            Err(ProcessError::Forbidden) => Ok(answer(500, ws::soap::rights_fault(service, op)?)),
            Err(error) => Err(error.into()),
        }
    }

    fn cleanup(
        &self,
        execution: &mut Option<Execution>,
    ) -> Result<Option<SessionState>, ProcessError> {
        catch_unwind(AssertUnwindSafe(|| {
            let ex = execution.as_mut()?;
            ex.host_data_ref()?;
            Some(self.app.end_call(ex).0)
        }))
        .map_err(|_| ProcessError::Internal)
    }

    fn complete(
        &self,
        handle: SessionHandle,
        user: &SessionUser,
        number: u32,
        state: Option<SessionState>,
        reuse: Reuse,
    ) -> Result<(), ProcessError> {
        let mut sessions = self.lock();
        if !sessions.accepting {
            return Err(ProcessError::Stopped);
        }
        let slot = sessions.slots.get_mut(&handle).ok_or(ProcessError::Gone)?;
        if slot.number != number || &slot.user != user || slot.state.is_some() {
            return Err(ProcessError::Internal);
        }
        if reuse == Reuse::Keep && state.is_some() {
            slot.state = state;
            slot.last_used = Instant::now();
            slot.last_used_offset_ns = self.idle_clock_offset();
        } else {
            let removed = sessions.slots.remove(&handle);
            drop(sessions);
            drop(removed);
        }
        Ok(())
    }

    pub fn close_session(
        &self,
        context: &NativeContext,
        handle: SessionHandle,
        credentials: Option<Credentials<'_>>,
    ) -> Result<(), ProcessError> {
        let user = self.admit(context, credentials)?;
        let mut sessions = self.lock();
        let slot = sessions.slots.get(&handle).ok_or(ProcessError::Gone)?;
        if slot.user != user {
            return Err(ProcessError::Unauthorized);
        }
        let removed = sessions.slots.remove(&handle);
        drop(sessions);
        drop(removed);
        Ok(())
    }

    pub fn has_users(&self) -> bool {
        self.directory.has_users()
    }

    pub fn login_record(&self, name: &str) -> Option<crate::users::LoginRecord> {
        self.directory.login_record(name)
    }

    pub fn session_number(&self, handle: SessionHandle) -> Option<u32> {
        self.lock().slots.get(&handle).map(|s| s.number)
    }

    pub fn set_client_connection_speed(
        &self,
        handle: SessionHandle,
        speed: appobj::ClientConnectionSpeed,
    ) -> Result<(), ProcessError> {
        let mut sessions = self.lock();
        let slot = sessions.slots.get_mut(&handle).ok_or(ProcessError::Gone)?;
        let state = slot.state.as_mut().ok_or(ProcessError::Busy)?;
        state.set_client_connection_speed(speed);
        Ok(())
    }

    pub fn set_client_id(
        &self,
        handle: SessionHandle,
        id: Option<[u8; 16]>,
    ) -> Result<(), ProcessError> {
        let mut sessions = self.lock();
        let slot = sessions.slots.get_mut(&handle).ok_or(ProcessError::Gone)?;
        let state = slot.state.as_mut().ok_or(ProcessError::Busy)?;
        state.set_client_id(id);
        Ok(())
    }

    pub fn set_temp_token(&self, handle: SessionHandle, token: &str) -> Result<(), ProcessError> {
        let mut sessions = self.lock();
        let slot = sessions.slots.get_mut(&handle).ok_or(ProcessError::Gone)?;
        let state = slot.state.as_mut().ok_or(ProcessError::Busy)?;
        state.set_temp_token(token);
        Ok(())
    }

    pub fn session_user(&self, handle: SessionHandle) -> Option<SessionUser> {
        self.lock().slots.get(&handle).map(|s| s.user.clone())
    }

    pub fn idle_timeout(&self) -> Duration {
        self.config.idle_timeout
    }

    fn idle_clock_offset(&self) -> u64 {
        self.idle_clock_offset_ns.load(Ordering::Acquire)
    }

    fn slot_is_idle(&self, slot: &Slot) -> bool {
        if slot.state.is_none() {
            return false;
        }
        let extra = Duration::from_nanos(
            self.idle_clock_offset()
                .saturating_sub(slot.last_used_offset_ns),
        );
        slot.last_used.elapsed().saturating_add(extra) >= self.config.idle_timeout
    }

    #[doc(hidden)]
    pub fn advance_idle_clock(&self, delta: Duration) {
        let ns = u64::try_from(delta.as_nanos()).unwrap_or(u64::MAX);
        let _ = self
            .idle_clock_offset_ns
            .try_update(Ordering::Release, Ordering::Relaxed, |cur| {
                Some(cur.saturating_add(ns))
            });
    }

    pub fn expire_idle(&self) -> usize {
        let mut sessions = self.lock();
        let expired: Vec<_> = sessions
            .slots
            .iter()
            .filter(|(_, s)| self.slot_is_idle(s))
            .map(|(h, _)| *h)
            .collect();
        let removed: Vec<_> = expired
            .iter()
            .filter_map(|h| sessions.slots.remove(h))
            .collect();
        drop(sessions);
        drop(removed);
        expired.len()
    }

    pub fn stop(&self) {
        self.stop_planner();
        self.app.cancel_background_jobs();
        let mut sessions = self.lock();
        sessions.accepting = false;
        let removed = std::mem::take(&mut sessions.slots);
        drop(sessions);
        drop(removed);
    }
}

impl RuntimeProcess {
    pub fn run_scheduled_job(
        &self,
        id: appobj::model::Uuid16,
    ) -> Result<appobj::model::Uuid16, String> {
        let mut ex = self
            .runtime
            .execution(self.config.env.clone(), self.config.exec.clone());
        let now = appobj::local_now(&mut ex).ok_or("local time")?;
        self.app.run_scheduled_job(id, now)
    }

    fn stop_planner(&self) {
        let taken = self
            .planner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some((stop, handle)) = taken {
            stop.store(true, Ordering::SeqCst);
            let _ = handle.join();
        }
    }
}

impl Drop for RuntimeProcess {
    fn drop(&mut self) {
        self.stop_planner();
    }
}

const PLANNER_STEP: Duration = Duration::from_millis(100);

fn start_planner(
    app: &Arc<Application>,
    runtime: &Runtime,
    config: &ProcessConfig,
    first: Duration,
) -> std::io::Result<(
    Arc<std::sync::atomic::AtomicBool>,
    std::thread::JoinHandle<()>,
)> {
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (app, runtime, env, exec) = (
        app.clone(),
        runtime.clone(),
        config.env.clone(),
        config.exec.clone(),
    );
    let flag = stop.clone();
    let handle = std::thread::Builder::new()
        .name("scheduled jobs".into())
        .spawn(move || {
            let sleep = |d: Duration| {
                let end = Instant::now() + d;
                while !flag.load(Ordering::SeqCst) && Instant::now() < end {
                    std::thread::sleep(
                        PLANNER_STEP.min(end.saturating_duration_since(Instant::now())),
                    );
                }
            };
            sleep(first);
            let mut planner = appobj::Planner::new();
            while !flag.load(Ordering::SeqCst) {
                let looked = catch_unwind(AssertUnwindSafe(|| {
                    let mut ex = runtime.execution(env.clone(), exec.clone());
                    if let Some(now) = appobj::local_now(&mut ex) {
                        planner.tick(&app, now);
                    }
                }));
                if looked.is_err() {
                    return;
                }
                sleep(Duration::from_secs(1));
            }
        })?;
    Ok((stop, handle))
}

struct SessionEvents<'a> {
    process: &'a RuntimeProcess,
}
impl SessionHooks for SessionEvents<'_> {
    fn zones_set(&mut self, state: &SessionState) -> Result<(), SessionError> {
        if let Some(sep) = self.process.separation.get() {
            let now = self.process.local_now();
            for e in zone_changes(&sep.separators, || {
                appobj::log_events::session_event(&self.process.app, state, now, "")
            }) {
                self.process.app.event_sink().write(e);
            }
        }
        if state.user().no_users {
            return Ok(());
        }
        for event in ["_$Session$_.Start", "_$Session$_.Authentication"] {
            let mut e = appobj::log_events::session_event(
                &self.process.app,
                state,
                self.process.local_now(),
                event,
            );
            if event == "_$Session$_.Authentication" {
                e.data = evlog::data::authentication(&state.user().name, "АутентификацияОС");
            }
            self.process.app.event_sink().write(e);
        }
        Ok(())
    }
}

fn in_mode(env: Arc<dyn SessionEnv>, mode: bsl_vm::CompatMode) -> Arc<dyn SessionEnv> {
    if env.compat() == mode {
        env
    } else {
        Arc::new(InMode { inner: env, mode })
    }
}

struct InMode {
    inner: Arc<dyn SessionEnv>,
    mode: bsl_vm::CompatMode,
}

impl SessionEnv for InMode {
    fn reuse_clock(&self) -> Duration {
        self.inner.reuse_clock()
    }
    fn locale(&self) -> &str {
        self.inner.locale()
    }
    fn ib_locale(&self) -> &str {
        self.inner.ib_locale()
    }
    fn collation(&self) -> &dyn bsl_vm::Collation {
        self.inner.collation()
    }
    fn interface_language(&self) -> bsl_vm::Lang {
        self.inner.interface_language()
    }
    fn presentation_language(&self) -> bsl_vm::Lang {
        self.inner.presentation_language()
    }
    fn config_language(&self) -> &str {
        self.inner.config_language()
    }
    fn ib_regional_settings(&self) -> Option<Arc<bsl_vm::IbRegionalSettings>> {
        self.inner.ib_regional_settings()
    }
    fn time_zone(&self) -> &str {
        self.inner.time_zone()
    }
    fn now_utc(&self) -> bsl_vm::BslDate {
        self.inner.now_utc()
    }
    fn compat(&self) -> bsl_vm::CompatMode {
        self.mode
    }
    fn code_pages(&self) -> [&str; 3] {
        self.inner.code_pages()
    }
}

struct ErrorLanguage {
    inner: Arc<dyn SessionEnv>,
    lang: bsl_vm::Lang,
}

impl SessionEnv for ErrorLanguage {
    fn reuse_clock(&self) -> Duration {
        self.inner.reuse_clock()
    }
    fn locale(&self) -> &str {
        self.inner.locale()
    }
    fn ib_locale(&self) -> &str {
        self.inner.ib_locale()
    }
    fn collation(&self) -> &dyn bsl_vm::Collation {
        self.inner.collation()
    }
    fn interface_language(&self) -> bsl_vm::Lang {
        self.lang
    }
    fn presentation_language(&self) -> bsl_vm::Lang {
        self.inner.presentation_language()
    }
    fn config_language(&self) -> &str {
        self.inner.config_language()
    }
    fn ib_regional_settings(&self) -> Option<Arc<bsl_vm::IbRegionalSettings>> {
        self.inner.ib_regional_settings()
    }
    fn time_zone(&self) -> &str {
        self.inner.time_zone()
    }
    fn now_utc(&self) -> bsl_vm::BslDate {
        self.inner.now_utc()
    }
    fn compat(&self) -> bsl_vm::CompatMode {
        self.inner.compat()
    }
    fn code_pages(&self) -> [&str; 3] {
        self.inner.code_pages()
    }
}

fn zone_changes(
    separators: &[appobj::LogSeparator],
    base: impl Fn() -> evlog::Event,
) -> Vec<evlog::Event> {
    let mut out = Vec::with_capacity(separators.len() * 2);
    for s in separators {
        for (param, data) in [
            (&s.usage, evlog::data::boolean(false)),
            (&s.value, evlog::data::number("0")),
        ] {
            let mut e = base();
            e.event = "_$Session$_.DataZoneChange".to_owned();
            e.metadata = evlog::Meta::One(evlog::MetaRef {
                uuid: param.0,
                name: format!("ПараметрСеанса.{}", param.1),
            });
            e.data = data;
            out.push(e);
        }
    }
    out
}
