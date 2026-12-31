use onec_client::{FormTarget, FormView, Session, SessionError};

use super::client::{
    ClientOptions, ClientState, Coverage, IdleOwner, Live, StartMode, change_live, close_live,
    command_link_live, command_live, compose_report_live, document_complete_live, drop_live,
    global_search_live, html_click_live, idle_form_live, idle_global_live, list_choose_live,
    mark_list_now_live, mark_now_live, notify_live, notify_module_live, object_command_live,
    open_live, page_live, planner_live, post_list_live, reread_live, row_live, set_list_mark_live,
    set_mark_live, start_choice_live, start_live, write_live,
};
use super::client::{CloseNotify, CloseNotifyTarget, CloseResult, NotifyCall, NotifyExtra};
pub use super::client::{CodeWindowMode, FieldChange, FormOwner, ListChosen, RowAction};
use super::client::{
    after_write_live, before_write_live, create_value_live, list_settings_live, open_help_live,
    refresh_help_live, show_in_list_live, write_choice_live, write_params_of,
};

const SHOW_IN_LIST: &str = "0:3a17e914-ec6a-4280-b4df-78914f40522b";
const SEARCH_BY_CURRENT_VALUE: &str = "0:b520ca45-d8db-4982-b128-bb42a6afd911";
const CANCEL_SEARCH: &str = "0:96e0bc70-f8ff-4732-8119-060923203629";
const LIST_LEVEL_UP: &str = "0:e44f9b41-bf53-4837-b4d4-f0ff9cdf0feb";
const LIST_LEVEL_DOWN: &str = "0:aa042316-63ba-4f10-8d39-3935474562d0";
const LIST_VIEW_TREE: &str = "0:0b83270d-7f95-4cdd-93c3-342d7991fed5";
const LIST_VIEW_LIST: &str = "0:a2b927a1-35af-43e3-af73-4af22ac2c0fa";
const LIST_VIEW_HIERARCHICAL: &str = "0:ffc5e8d5-40a7-4893-a590-49bd588f9466";
const LIST_SETTINGS: &str = "0:1c00edb8-a826-4855-9bde-94dbc5f620e5";
const HELP: &str = "0:39bb0fe9-771d-4dd5-8a6e-2d16984523af";
const REPORT_STANDARD_SETTINGS: &str = "0:c8f1bd8c-b4d1-46d5-97b3-929b5606b6c3";
const REPORT_COMPACT_VIEW_MODE: &str = "0:45bea91e-d9e5-4756-b5e6-375ab84b6903";
const REPORT_CLEAR_CHART_APPEARANCE: &str = "0:77fe7401-0b78-44e2-be82-9a5b2b760070";
const LOAD_SETTINGS: &str = "0:952c2984-9955-415a-8235-5c710aabe732";
const REPORT_SAVE_SETTINGS: &str = "0:7910bb04-ddcc-4e5d-89f0-104c6ad0f187";
const REPORT_LOAD_SETTINGS: &str = "0:b0c9afb6-320c-4e36-be21-8f6d48116415";
const REPORT_SAVE_VARIANT: &str = "0:9bffcf73-7b1d-4a8d-bf23-5e051af3ee29";
const REPORT_LOAD_VARIANT: &str = "0:b08b7a35-583a-4756-b814-0436ff9139c0";
const REPORT_SETTINGS: &str = "0:0fb774df-ec1c-4e23-9ed1-e089974f74bf";
const REPORT_CHANGE_VARIANT: &str = "0:fb9d7977-258a-440a-9b59-0a650c86f6a2";
pub const REPORT_NEW_WINDOW: &str = "0:03df6ee5-883c-4cc6-b319-d886d1a9b2c8";
const SAVE_SETTINGS: &str = "0:d5c3842d-7252-4370-9174-756a6cc553e5";
const GET_URL: &str = "0:9885f4b6-d830-435f-a0e3-6b70ffe0f85c";
const OBJECT_DATA_HISTORY: &str = "0:174e58ce-82ad-4787-b956-9367937f7971";

pub struct PlatformTarget {
    pub target: String,
    pub params: Vec<(String, onec_client::Value)>,
    pub raw: Vec<String>,
    pub modal: bool,
    pub source_table: Option<i64>,
}

const PLATFORM_FORMS: [(&str, &str); 3] = [
    (
        "0:bdefa701-6685-453e-a02a-3683d0cc16d3",
        "sysForm:UniversalListFindExtForm",
    ),
    (
        "0:9758d344-4b1d-4dc9-80bd-81060bc18b2a",
        "sysForm:UniversalListOutput",
    ),
    (
        "0:eb880cb2-a91f-4ad6-afb7-f0e6d7a1b111",
        "sysForm:PeriodList",
    ),
];
const CREATE_BY_TYPE: &str = "0:0ce53bd5-a3c5-43e0-b051-54c835a87be5";
const DATA_HISTORY: &str = "0:c9abb6b0-eafd-4505-8312-9a7b6888cbf3";
const TREE_ROOT_NOOPS: [&str; 3] = [
    "0:39c6a2fb-45cc-41b1-853f-967fb68aa1df",
    "0:e44f9b41-bf53-4837-b4d4-f0ff9cdf0feb",
    "0:c9abb6b0-eafd-4505-8312-9a7b6888cbf3",
];
const TABLE_MOVE_UP: &str = "37740564-9e86-44a0-bea9-3f485a5a3f91";
const TABLE_MOVE_DOWN: &str = "fa51b106-eae6-44c7-8054-76cbb3100603";
const TABLE_SORT_ASC: &str = "2bbe4e12-06d2-409b-a972-eea585125d83";
const TABLE_SORT_DESC: &str = "58b2a785-23f6-4b0e-a324-9a1323285595";
const TABLE_LEVEL_UP: &str = "0e9b637d-cf6e-4330-8a8f-cd44842e34bb";
const TABLE_LEVEL_DOWN: &str = "dc118d99-b351-4e30-9310-e864f2e53ec0";
const TABLE_VIEW_TREE: &str = "05468165-f954-45a5-84f2-6641c51f9f23";
const TABLE_VIEW_LIST: &str = "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc";
const TABLE_VIEW_HIERARCHICAL: &str = "01833a5a-6553-4c49-b445-095018107bb5";
const TABLE_ADD: &str = "b0016a68-ec64-4e6d-b905-c71fd62efc4c";
const TABLE_CLEAR_MARKS: &str = "daf40cdf-c477-48c5-9627-57d5450e1f3d";
const TABLE_FIND: &str = "c0519548-2a9a-44de-a25e-faf01e089d4d";
const TABLE_OUTPUT_LIST: &str = "49602716-fea6-497f-8047-726404038857";
const DLIST_OUTPUT_LIST: &str = "825c1c15-ef8f-47ab-b002-e6b84b3e5b10";
const DLIST_SET_DATE_INTERVAL: &str = "daa306cd-a78a-4e74-a14c-739daba624cb";

#[derive(Default)]
pub struct IdleRun {
    pub ran: bool,
    pub errors: Vec<(String, String, u32)>,
    pub events: Vec<onec_client::ClientEvent>,
    pub touched_forms: Vec<(usize, usize)>,
}

impl IdleRun {
    fn end(&mut self, outcome: onec_client::ClientOutcome) -> Result<(), String> {
        match outcome {
            onec_client::ClientOutcome::Done | onec_client::ClientOutcome::NeedsAnswer { .. } => {
                Ok(())
            }
            onec_client::ClientOutcome::Failed {
                text, module, line, ..
            } => {
                self.errors.push((text, module, line));
                Ok(())
            }
            onec_client::ClientOutcome::Refused { text, .. }
            | onec_client::ClientOutcome::Unsupported { text, .. }
            | onec_client::ClientOutcome::Unknown(text) => Err(text),
        }
    }
}

pub struct Opened {
    pub index: usize,
    pub shown: bool,
    pub failed: Option<onec_client::ClientOutcome>,
}

pub type InputFilter = std::sync::Arc<dyn Fn(&onec_client::FormView) -> Vec<i64> + Send + Sync>;

#[derive(Debug, Clone)]
enum CloseTarget {
    Form(usize),
    FormFid(String),
    Module,
}

pub struct LiveForms {
    session: Option<Session>,
    forms: Vec<Option<Live>>,
    opts: ClientOptions,
    state: ClientState,
    left: Vec<usize>,
    refused_read_only: Option<(usize, i64)>,
    adopted: Vec<Opened>,
    owners: Vec<FormOwner>,
    closed: Vec<usize>,
    for_choice: Vec<usize>,
    deferred: Vec<onec_client::FormRun>,
    close_notify: Vec<(usize, CloseTarget, CloseNotify)>,
    closed_owners: std::collections::HashMap<usize, Live>,
    code_mode: Vec<(usize, CodeWindowMode)>,
    opened_by: Vec<(usize, usize)>,
    created: Vec<usize>,
    selecting: bool,
    search_history: Vec<(String, String, String)>,
    report_std_settings: Vec<String>,
    report_storage_forms: Vec<usize>,
    view_modes: Vec<(usize, String, onec_client::dlist::ListViewMode)>,
    command_events: Vec<onec_client::ClientEvent>,
    command_outcome: Option<onec_client::ClientOutcome>,
    list_edits: Vec<(usize, onec_client::ListSettingsEdit)>,
    drawn: bool,
}

pub type CopyTarget = (String, Vec<(String, onec_client::Value)>);

impl LiveForms {
    pub fn new(
        session: Session,
        coverage: Option<std::sync::Arc<bsl_vm::CoverageSink>>,
    ) -> LiveForms {
        LiveForms {
            session: Some(session),
            forms: Vec::new(),
            opts: ClientOptions {
                answers: super::client::Answers {
                    unanswered: super::client::Unanswered::Wait,
                    files: super::client::FileDialogs::Refused,
                    ..Default::default()
                },
                in_form: Vec::new(),
                selections: Vec::new(),
                idle: Default::default(),
                coverage: Coverage(coverage),
                observe: true,
                start: StartMode::Off,
                connection: String::new(),
                documents: false,
            },
            state: ClientState::new(StartMode::Off, String::new()),
            left: Vec::new(),
            refused_read_only: None,
            adopted: Vec::new(),
            owners: Vec::new(),
            closed: Vec::new(),
            for_choice: Vec::new(),
            deferred: Vec::new(),
            close_notify: Vec::new(),
            closed_owners: std::collections::HashMap::new(),
            code_mode: Vec::new(),
            opened_by: Vec::new(),
            created: Vec::new(),
            selecting: false,
            search_history: Vec::new(),
            report_std_settings: Vec::new(),
            report_storage_forms: Vec::new(),
            view_modes: Vec::new(),
            command_events: Vec::new(),
            command_outcome: None,
            list_edits: Vec::new(),
            drawn: false,
        }
    }

    pub fn set_clock(&mut self, env: std::sync::Arc<dyn bsl_vm::SessionEnv>) {
        self.state.set_clock(env);
    }

    pub fn set_input_filter(&mut self, filter: InputFilter) {
        self.state.set_input_filter(filter);
    }

    pub fn set_answers(&mut self, answers: Vec<String>) {
        self.opts.answers.queue = answers;
    }

    pub fn set_files(&mut self, files: Option<Vec<String>>) {
        self.opts.answers.files = match files {
            Some(f) => super::client::FileDialogs::Chosen(f),
            None => super::client::FileDialogs::Refused,
        };
    }

    pub fn set_connection(&mut self, base: &str) {
        let c = super::client::connection_of(base);
        self.opts.connection = c.clone();
        self.state.set_connection(c);
    }

    pub fn set_client_machine(&mut self, machine: super::client::ClientMachine) {
        self.opts.answers.profile.machine = machine;
    }

    pub fn set_home_forms(&mut self, forms: Vec<super::client::HomeForm>) {
        self.state.home_forms = Some(forms);
    }

    pub fn home_form_of(&self, k: usize) -> Option<super::client::HomeForm> {
        let live = self.forms.get(k)?.as_ref()?;
        let v = live.run.view();
        let id = live.run.opened_form().id.rsplit(':').next()?.to_string();
        Some(super::client::HomeForm {
            name: v.names.last().cloned().unwrap_or_default(),
            id,
            title: Some(v.title.clone().unwrap_or_default()),
        })
    }

    pub fn set_persist_idle(&mut self, on: bool) {
        self.state.persist_idle = on;
    }

    pub fn set_step_clock(&mut self, clock: super::client::StepClock) {
        self.opts.idle.step_clock = Some(clock);
    }

    pub fn step_now(&self) -> std::time::Instant {
        self.opts.idle.instant()
    }

    pub fn step_wait_until(&self, t: std::time::Instant) {
        match &self.opts.idle.step_clock {
            Some(clock) => clock.wait_until(t),
            None => std::thread::sleep(t.saturating_duration_since(std::time::Instant::now())),
        }
    }

    pub fn next_idle_due(&self) -> Option<std::time::Instant> {
        self.state
            .idle_handlers
            .iter()
            .filter(|h| match &h.owner {
                IdleOwner::Global => true,
                IdleOwner::Form(fid) => self
                    .forms
                    .iter()
                    .any(|f| f.as_ref().is_some_and(|l| l.run.instance_id() == fid)),
            })
            .filter_map(|h| h.due_at)
            .min()
    }

    fn remove_form_idle(&mut self, fid: &str) {
        if fid.is_empty() {
            return;
        }
        self.state
            .idle_handlers
            .retain(|h| !matches!(&h.owner, IdleOwner::Form(id) if id == fid));
        self.state.notification_handlers.retain(|h| {
            super::client::notify::owner_form(&h.notify).is_none_or(|(id, _)| id != fid)
        });
    }

    pub fn take_notification_errors(&mut self) -> Vec<super::client::NotificationError> {
        std::mem::take(&mut self.state.notification_errors)
    }

    pub fn run_due_idle(&mut self, now: std::time::Instant) -> Result<IdleRun, String> {
        let mut out = IdleRun::default();
        let opts = self.idle_options();
        for _ in 0..64 {
            self.state.idle_handlers.retain(|h| match &h.owner {
                IdleOwner::Global => true,
                IdleOwner::Form(fid) => self
                    .forms
                    .iter()
                    .any(|f| f.as_ref().is_some_and(|l| l.run.instance_id() == fid)),
            });
            let next = self
                .state
                .idle_handlers
                .iter()
                .enumerate()
                .filter_map(|(pos, h)| {
                    let due = h.due_at?;
                    if due > now {
                        return None;
                    }
                    let key = match &h.owner {
                        IdleOwner::Global => (0usize, 0usize, h.seq),
                        IdleOwner::Form(fid) => {
                            let fk = self.forms.iter().position(|f| {
                                f.as_ref().is_some_and(|l| l.run.instance_id() == fid)
                            })?;
                            (1usize, fk, h.seq)
                        }
                    };
                    Some((pos, key))
                })
                .min_by_key(|(_, key)| *key);
            let Some((pos, (kind, fk, _))) = next else {
                break;
            };
            let Some((name, once)) = self.state.idle_handlers.get_mut(pos).map(|h| {
                let name = h.name.clone();
                let once = h.once;
                if !once {
                    h.due_at = now.checked_add(h.interval);
                }
                (name, once)
            }) else {
                break;
            };
            if once {
                self.state.idle_handlers.remove(pos);
            }
            out.ran = true;
            let outcome = if kind == 0 {
                self.run_global(&name, &opts, &mut out)?
            } else {
                let before_clients = self
                    .forms
                    .get(fk)
                    .and_then(Option::as_ref)
                    .map_or(0, |l| l.run.view().clients.len());
                let mut state = std::mem::take(&mut self.state);
                state.keep_opened = true;
                state.closed_by_code = false;
                let mut outcome = onec_client::ClientOutcome::Done;
                self.with_live(fk, |s, l| {
                    let (s, l, o) = idle_form_live(s, l, &name, &opts, &mut state);
                    outcome = o;
                    (s, l, Ok(()))
                })?;
                state.keep_opened = false;
                let closed_by_code = std::mem::take(&mut state.closed_by_code);
                let closed_result = std::mem::take(&mut state.closed_result);
                self.adopt(&mut state, &opts, Some(fk));
                self.state = state;
                out.touched_forms.push((fk, before_clients));
                if closed_by_code {
                    self.closed_by_code(fk);
                    self.notify_closed(fk, closed_result, true)?;
                }
                outcome
            };
            out.end(outcome)?;
        }
        Ok(out)
    }

    fn run_global(
        &mut self,
        handler: &str,
        opts: &ClientOptions,
        out: &mut IdleRun,
    ) -> Result<onec_client::ClientOutcome, String> {
        self.note_windows(None);
        let mut state = std::mem::take(&mut self.state);
        state.keep_opened = true;
        state.host_closed_indices.clear();
        state.host_open_forms.clear();
        for (i, slot) in self.forms.iter_mut().enumerate() {
            if let Some(live) = slot.take() {
                state.host_open_forms.push((i, live));
            }
        }
        let session = self.take().map_err(|e| e.to_string())?;
        let (session, outcome, events) = idle_global_live(session, handler, opts, &mut state);
        self.session = Some(session);
        for (i, live) in std::mem::take(&mut state.host_open_forms) {
            if let Some(slot) = self.forms.get_mut(i) {
                *slot = Some(live);
            }
        }
        let closed_indices = std::mem::take(&mut state.host_closed_indices);
        state.keep_opened = false;
        self.adopt(&mut state, opts, None);
        self.state = state;
        for ck in closed_indices {
            self.closed_by_code(ck);
        }
        out.events.extend(events);
        Ok(outcome)
    }

    pub fn notified(&self, wait: std::time::Duration) -> bool {
        !self.state.late_notifications.is_empty()
            || self
                .session
                .as_ref()
                .is_some_and(|s| s.client_notification_came(wait))
    }

    pub fn subscribed(&self) -> bool {
        !self.state.notification_handlers.is_empty()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.client_notifications_registered())
    }

    pub fn step_wait_or_notified(&self, t: std::time::Instant) -> bool {
        let left = t.saturating_duration_since(self.step_now());
        if self.opts.idle.step_clock.is_none()
            && !left.is_zero()
            && self
                .session
                .as_ref()
                .is_some_and(|s| s.waits_in_background())
        {
            return self.notified(left);
        }
        self.step_wait_until(t);
        self.notified(std::time::Duration::ZERO)
    }

    pub fn run_notifications(&mut self) -> Result<IdleRun, String> {
        let mut out = IdleRun::default();
        if !self.notified(std::time::Duration::ZERO) {
            return Ok(out);
        }
        out.ran = true;
        let opts = self.idle_options();
        let outcome = self.run_global("", &opts, &mut out)?;
        self.state.late_notifications.clear();
        out.end(outcome)?;
        Ok(out)
    }

    fn idle_options(&self) -> ClientOptions {
        ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        }
    }

    fn note_windows(&mut self, current: Option<usize>) {
        self.state.open_fids = self
            .forms
            .iter()
            .filter_map(|f| f.as_ref().map(|l| l.run.instance_id().to_string()))
            .filter(|id| !id.is_empty())
            .collect();
        self.state.windows = self
            .forms
            .iter()
            .enumerate()
            .filter_map(|(i, f)| {
                let live = f.as_ref()?;
                if !live.shown {
                    return None;
                }
                let v = live.run.view();
                Some(super::client::WindowInfo {
                    title: v.title.clone().unwrap_or_default(),
                    name: v.names.last().cloned().unwrap_or_default(),
                    current: Some(i) == current,
                })
            })
            .collect();
    }

    pub fn path_separator(&self) -> &str {
        &self.opts.answers.profile.path_separator
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.opts.start = StartMode::On;
        let clock = self.state.take_clock();
        let filter = self.state.take_input_filter();
        let persist_idle = self.state.persist_idle;
        self.state = ClientState::new(StartMode::On, self.opts.connection.clone());
        self.state.persist_idle = persist_idle;
        if let Some(c) = clock {
            self.state.set_clock(c);
        }
        if let Some(f) = filter {
            self.state.set_input_filter(f);
        }
        self.state.keep_opened = true;
        let mut session = self.take().map_err(|e| e.to_string())?;
        session.defer_form_closes();
        let (session, events, r) = start_live(session, &self.opts, &mut self.state);
        self.session = Some(session);
        self.state.keep_opened = false;
        let opts = self.opts.clone();
        let mut state = std::mem::take(&mut self.state);
        self.adopt(&mut state, &opts, None);
        self.state = state;
        self.command_events = events;
        r
    }

    pub fn app_title(&self) -> &str {
        self.state.app_title.as_deref().unwrap_or_default()
    }

    pub fn error_display(
        &mut self,
        description: &str,
        module: &str,
        line: u32,
    ) -> Result<(), String> {
        let shown = super::client::ErrorShown {
            description: description.to_string(),
            module: module.to_string(),
            line,
        };
        let session = self.take().map_err(|e| e.to_string())?;
        let (session, r) =
            super::client::error_display_live(session, &self.opts, &mut self.state, &shown);
        self.session = Some(session);
        r
    }

    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }

    pub fn session_mut(&mut self) -> Option<&mut Session> {
        self.session.as_mut()
    }

    pub fn take_stray_messages(&mut self) -> Vec<onec_client::write::UserMessage> {
        self.session
            .as_mut()
            .map(Session::take_stray_messages)
            .unwrap_or_default()
    }

    pub fn last_exception(&self) -> Option<onec_client::ExceptionInfo> {
        self.session
            .as_ref()
            .and_then(|s| s.last_exception())
            .cloned()
    }

    fn take(&mut self) -> Result<Session, SessionError> {
        self.session
            .take()
            .ok_or_else(|| SessionError::Protocol("the session of the client is lost".into()))
    }

    pub fn sheet_documents(&mut self, k: usize) -> Vec<onec_client::session::ReportSheet> {
        let Some(Some(live)) = self.forms.get_mut(k) else {
            return Vec::new();
        };
        if let Some(session) = self.session.as_mut() {
            session.form_documents(&mut live.run, onec_client::spreadsheet::DEFAULT_LIMITS);
        }
        live.run.view().documents.clone()
    }

    pub fn upload_external(
        &mut self,
        kind: onec_client::extmd::ExternalFileKind,
        local_path: &str,
        bytes: &[u8],
    ) -> Result<onec_client::extmd::ExternalUpload, SessionError> {
        let mut session = self.take()?;
        let r = session.upload_external(kind, local_path, bytes);
        self.session = Some(session);
        r
    }

    pub fn allow_opersec(&mut self, sign: &str, oper: u32) -> Result<(), SessionError> {
        let mut session = self.take()?;
        let r = session.allow_opersec(sign, oper);
        self.session = Some(session);
        r
    }

    pub fn open(&mut self, target: &FormTarget) -> Result<Opened, SessionError> {
        self.open_with(target, &[])
    }

    pub fn open_with(
        &mut self,
        target: &FormTarget,
        params: &[(String, onec_client::Value)],
    ) -> Result<Opened, SessionError> {
        self.idle_tick();
        let session = self.take()?;
        self.note_windows(None);
        let (session, live) = open_live(session, target, params, &self.opts, &mut self.state);
        self.session = Some(session);
        let live = live?;
        if !live.shown {
            let fid = live.run.instance_id().to_string();
            self.remove_form_idle(&fid);
        }
        let opened = Opened {
            index: self.forms.len(),
            shown: live.shown,
            failed: live.failed.clone(),
        };
        if params.iter().any(|(n, v)| {
            matches!(n.as_str(), "РежимВыбора" | "ChoiceMode")
                && *v == onec_client::Value::Bool(true)
        }) {
            self.for_choice.push(opened.index);
        }
        self.forms.push(Some(live));
        self.owners.push(FormOwner::Scenario);
        Ok(opened)
    }

    pub fn set_next_form_params(&mut self, raw: Vec<String>) {
        if let Some(s) = self.session.as_mut() {
            s.set_next_form_params(raw);
        }
    }

    pub fn current_record(&self, k: usize, table: &str) -> Option<onec_client::dlist::RecordKey> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let id = run.find_item(table).filter(|i| i.tag == "table")?.id;
        run.current().table(id)?.record.clone()
    }

    pub fn current_list_ref(&self, k: usize, table: &str) -> Option<(onec_client::Ref, bool)> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let id = run.find_item(table).filter(|i| i.tag == "table")?.id;
        let rows = run.list_rows(id)?;
        let cur = match run.current().table(id).and_then(|t| t.row.as_ref()) {
            Some(onec_client::Value::Ref(r)) => r.clone(),
            _ => return None,
        };
        let folder = rows
            .iter()
            .find(|r| matches!(&r.key, Some(onec_client::Value::Ref(x)) if x.uuid() == cur.uuid()))
            .is_some_and(|r| r.folder);
        Some((cur, folder))
    }

    pub fn list_parent(&self, k: usize, table: &str) -> Option<onec_client::Ref> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let id = run.find_item(table).filter(|i| i.tag == "table")?.id;
        run.list_parent(id)
    }

    pub fn main_list_table(&self, k: usize) -> Option<String> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        run.items()
            .iter()
            .find(|i| {
                i.tag == "table" && (run.list_rows(i.id).is_some() || run.tree_root(i.id).is_some())
            })
            .map(|i| i.name.clone())
    }

    pub fn tree_root_ref(&self, k: usize, table: &str) -> Option<onec_client::Ref> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        tree_root_ref(run, table)
    }

    pub fn list_order_unread(&self, k: usize, table: &str) -> bool {
        let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run) else {
            return false;
        };
        run.find_item(table)
            .filter(|i| i.tag == "table")
            .is_some_and(|i| run.list_order_unread(i.id))
    }

    pub fn is_list_table(&self, k: usize, table: &str) -> bool {
        let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run) else {
            return false;
        };
        run.find_item(table)
            .filter(|i| i.tag == "table")
            .is_some_and(|i| run.list_rows(i.id).is_some())
    }

    pub fn nav(&mut self, k: usize, title: &str) -> Result<Opened, String> {
        let (target, params) = {
            let run = &self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .ok_or_else(|| format!("no opened form {k}"))?
                .run;
            let session = self
                .session
                .as_mut()
                .ok_or("the session of the client is lost")?;
            super::nav::nav_target(session, run, title)?
        };
        self.open_with(&target, &params).map_err(|e| e.to_string())
    }

    fn idle_tick(&mut self) {
        if let Some(s) = self.session.as_mut() {
            let _ = s.forms_close_tick(std::time::Instant::now());
        }
    }

    fn with_live(
        &mut self,
        k: usize,
        f: impl FnOnce(Session, Live) -> (Session, Live, Result<(), String>),
    ) -> Result<(), String> {
        self.note_windows(Some(k));
        self.idle_tick();
        let live = self
            .forms
            .get_mut(k)
            .and_then(Option::take)
            .ok_or_else(|| format!("no opened form {k}"))?;
        let session = self.take().map_err(|e| e.to_string())?;
        let (session, mut live, r) = f(session, live);
        live.modified = live.run.view().modified;
        self.session = Some(session);
        if let Some(slot) = self.forms.get_mut(k) {
            *slot = Some(live);
        }
        r
    }

    fn end_row_edit(&mut self, k: usize, name: &str) -> Result<(), String> {
        if let Some((table, typed)) = self.forms.get(k).and_then(Option::as_ref).and_then(|l| {
            let run = &l.run;
            let current = run.current().item?;
            let it = run.item(current).filter(|i| i.tag == "table")?;
            run.view()
                .editing
                .iter()
                .find(|(t, c, _)| *t == it.name && !c.is_empty())
                .map(|(t, _, typed)| (t.clone(), typed.is_some()))
        }) {
            if typed {
                return Err(format!(
                    "{name}: the end of the edit of a row of {table} with a text its column did not take is not implemented in the replica"
                ));
            }
            self.row(k, &table, RowAction::EndEdit { cancel: false })?;
        }
        Ok(())
    }

    pub fn before_standard_command(&mut self, k: usize, command: &str) -> Result<(), String> {
        self.end_row_edit(k, command)?;
        if !LOCKING_STANDARD_COMMANDS.contains(&command) {
            return Ok(());
        }
        let closed = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .is_some_and(|l| l.run.view().read_only);
        if closed && command != "Copy" {
            return Err(format!(
                "the command {command} is not available: the form is read only"
            ));
        }
        self.with_live(k, |mut s, mut l| {
            let r = if l.run.main_reference().is_none_or(|r| r.is_empty())
                || super::client::form_locked(&l.run)
            {
                Ok(())
            } else {
                s.form_lock(&mut l.run).map_err(|e| e.to_string())
            };
            (s, l, r)
        })
    }

    pub fn command(&mut self, k: usize, name: &str) -> Result<(), String> {
        self.end_row_edit(k, name)?;
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let owner = match self.owner(k) {
            FormOwner::Form(n) => self.forms.get(n).and_then(Option::as_ref).map(|l| {
                let exports = self
                    .state
                    .form_exports
                    .get(l.run.instance_id())
                    .cloned()
                    .unwrap_or_default();
                (n, exports)
            }),
            _ => None,
        };
        let mut state = std::mem::take(&mut self.state);
        state.keep_opened = true;
        state.closed_by_code = false;
        state.run_owner = owner.as_ref().map(|(_, e)| e.clone());
        let r = self.with_live(k, |s, l| command_live(s, l, name, &opts, &mut state));
        state.keep_opened = false;
        state.run_owner = None;
        let closed_by_code = std::mem::take(&mut state.closed_by_code);
        let calls = std::mem::take(&mut state.owner_calls);
        self.adopt(&mut state, &opts, Some(k));
        self.state = state;
        if let Some((n, _)) = owner {
            self.run_owner_calls(n, calls, &opts)?;
        }
        r?;
        let r = self.deliver_choice(k);
        let result = std::mem::take(&mut self.state.closed_result);
        if closed_by_code {
            self.closed_by_code(k);
            r?;
            return self.notify_closed(k, result, true);
        }
        r
    }

    fn has_close_notify_for(&self, k: usize, fid: &str) -> bool {
        self.close_notify.iter().any(|(f, target, _)| {
            *f != k
                && match target {
                    CloseTarget::Form(owner) => *owner == k,
                    CloseTarget::FormFid(target_fid) => !fid.is_empty() && target_fid == fid,
                    CloseTarget::Module => false,
                }
        })
    }

    fn notify_closed(
        &mut self,
        k: usize,
        result: CloseResult,
        deferred: bool,
    ) -> Result<(), String> {
        let Some(at) = self.close_notify.iter().position(|(f, _, _)| *f == k) else {
            return Ok(());
        };
        let (_, target, notify) = self.close_notify.remove(at);
        let mut held_live = if deferred {
            None
        } else {
            self.forms.get_mut(k).and_then(Option::take)
        };
        let mut held_parts = None;
        let context = match notify.extra {
            NotifyExtra::Form if deferred => self.deferred.pop(),
            NotifyExtra::Form => held_live.take().map(|l| {
                let Live {
                    run,
                    pending,
                    shown,
                    failed,
                    modified,
                } = l;
                held_parts = Some((pending, shown, failed, modified));
                run
            }),
            NotifyExtra::Vm(_) => None,
        };
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let (r, back) = match target {
            CloseTarget::Module => {
                self.note_windows(None);
                let call = NotifyCall {
                    notify,
                    result,
                    args: None,
                    owner_closed: false,
                };
                let mut state = std::mem::take(&mut self.state);
                state.keep_opened = true;
                state.notify_context = context;
                let res = match self.take() {
                    Ok(session) => {
                        let (session, events, outcome) =
                            notify_module_live(session, &call, &opts, &mut state);
                        self.session = Some(session);
                        self.command_events.extend(events);
                        match outcome {
                            onec_client::ClientOutcome::Done
                            | onec_client::ClientOutcome::NeedsAnswer { .. } => Ok(()),
                            onec_client::ClientOutcome::Failed {
                                text, module, line, ..
                            } => {
                                if module.is_empty() {
                                    Err(text)
                                } else {
                                    Err(format!("{{{module}({line})}}: {text}"))
                                }
                            }
                            onec_client::ClientOutcome::Refused { text, .. }
                            | onec_client::ClientOutcome::Unsupported { text, .. }
                            | onec_client::ClientOutcome::Unknown(text) => Err(text),
                        }
                    }
                    Err(e) => Err(e.to_string()),
                };
                state.keep_opened = false;
                let back = state.notify_context.take();
                self.adopt(&mut state, &opts, None);
                self.state = state;
                (res, back)
            }
            CloseTarget::Form(_) | CloseTarget::FormFid(_) => {
                let resolved = match &target {
                    CloseTarget::Form(owner) => Some(*owner),
                    CloseTarget::FormFid(fid) => self
                        .forms
                        .iter()
                        .position(|f| f.as_ref().is_some_and(|l| l.run.instance_id() == fid))
                        .or_else(|| {
                            self.closed_owners
                                .iter()
                                .find(|(_, l)| l.run.instance_id() == fid)
                                .map(|(idx, _)| *idx)
                        }),
                    CloseTarget::Module => None,
                };
                if let Some(owner) = resolved {
                    if self.forms.get(owner).and_then(Option::as_ref).is_some() {
                        let call = NotifyCall {
                            notify,
                            result,
                            args: None,
                            owner_closed: false,
                        };
                        let mut state = std::mem::take(&mut self.state);
                        state.keep_opened = true;
                        state.notify_context = context;
                        let r = self
                            .with_live(owner, |s, l| notify_live(s, l, &call, &opts, &mut state));
                        state.keep_opened = false;
                        let back = state.notify_context.take();
                        self.adopt(&mut state, &opts, Some(owner));
                        self.state = state;
                        (r, back)
                    } else if let Some(closed_live) = self.closed_owners.remove(&owner) {
                        self.note_windows(None);
                        let call = NotifyCall {
                            notify,
                            result,
                            args: None,
                            owner_closed: true,
                        };
                        let mut state = std::mem::take(&mut self.state);
                        state.keep_opened = true;
                        state.notify_context = context;
                        let (res, returned_live) = match self.take() {
                            Ok(session) => {
                                let (session, live, r) =
                                    notify_live(session, closed_live, &call, &opts, &mut state);
                                self.session = Some(session);
                                (r, live)
                            }
                            Err(e) => (Err(e.to_string()), closed_live),
                        };
                        state.keep_opened = false;
                        let back = state.notify_context.take();
                        self.adopt(&mut state, &opts, None);
                        self.state = state;
                        let owner_fid = returned_live.run.instance_id().to_string();
                        if self.has_close_notify_for(owner, &owner_fid) {
                            self.closed_owners.insert(owner, returned_live);
                        } else {
                            self.deferred.push(super::client::run_for_close(
                                returned_live.run,
                                &returned_live.pending,
                            ));
                        }
                        (res, back)
                    } else {
                        (Ok(()), context)
                    }
                } else if let CloseTarget::FormFid(fid) = &target
                    && let Some(self_live) = held_live.take_if(|l| l.run.instance_id() == fid)
                {
                    self.note_windows(None);
                    let call = NotifyCall {
                        notify,
                        result,
                        args: None,
                        owner_closed: true,
                    };
                    let mut state = std::mem::take(&mut self.state);
                    state.keep_opened = true;
                    state.notify_context = context;
                    let (res, returned_live) = match self.take() {
                        Ok(session) => {
                            let (session, live, r) =
                                notify_live(session, self_live, &call, &opts, &mut state);
                            self.session = Some(session);
                            (r, live)
                        }
                        Err(e) => (Err(e.to_string()), self_live),
                    };
                    state.keep_opened = false;
                    let back = state.notify_context.take();
                    self.adopt(&mut state, &opts, None);
                    self.state = state;
                    held_live = Some(returned_live);
                    (res, back)
                } else {
                    (Ok(()), context)
                }
            }
        };
        if let Some(live) = held_live
            && let Some(slot) = self.forms.get_mut(k)
        {
            *slot = Some(live);
        }
        match (deferred, back) {
            (true, Some(run)) => self.deferred.push(run),
            (false, Some(run)) => {
                if let (Some((pending, shown, failed, modified)), Some(slot)) =
                    (held_parts, self.forms.get_mut(k))
                {
                    *slot = Some(Live {
                        run,
                        pending,
                        shown,
                        failed,
                        modified,
                    });
                }
            }
            _ => {}
        }
        r
    }

    fn run_owner_calls(
        &mut self,
        n: usize,
        calls: Vec<(String, Vec<onec_client::Value>)>,
        opts: &ClientOptions,
    ) -> Result<(), String> {
        for (procedure, args) in calls {
            let call = NotifyCall {
                notify: CloseNotify {
                    procedure,
                    target: CloseNotifyTarget::RunForm,
                    extra: NotifyExtra::Vm(bsl_vm::Value::Undefined),
                },
                result: CloseResult::Undefined,
                args: Some(args),
                owner_closed: false,
            };
            let mut state = std::mem::take(&mut self.state);
            let r = self.with_live(n, |s, l| notify_live(s, l, &call, opts, &mut state));
            self.adopt(&mut state, opts, Some(n));
            self.state = state;
            r?;
        }
        Ok(())
    }

    fn closed_by_code(&mut self, k: usize) {
        self.left.retain(|x| *x != k);
        if self.report_storage_forms.contains(&k)
            && let FormOwner::Form(owner) = self.owner(k)
            && let Some(l) = self.forms.get_mut(owner).and_then(Option::as_mut)
        {
            l.run.view_mut().warnings.push(
                "a choice in the form of the settings or variants of the report: what the report does with it is \
                 not implemented"
                    .into(),
            );
        }
        self.report_storage_forms.retain(|x| *x != k);
        let Some(mut live) = self.forms.get_mut(k).and_then(Option::take) else {
            return;
        };
        let fid = live.run.instance_id().to_string();
        self.remove_form_idle(&fid);
        if self.has_close_notify_for(k, &fid) {
            live.shown = false;
            self.closed_owners.insert(k, live);
        } else {
            self.deferred
                .push(super::client::run_for_close(live.run, &live.pending));
        }
        self.closed.push(k);
    }

    pub fn button_clicked(&mut self, k: usize, item: &str) {
        if let Some((f, field)) = self.refused_read_only.take()
            && f == k
            && let Some(run) = self
                .forms
                .get_mut(k)
                .and_then(Option::as_mut)
                .map(|l| &mut l.run)
            && run.current().item == Some(field)
            && let Some(bar) = command_bar_of(&run.snapshot().item_states, item)
        {
            run.current_mut().item = Some(bar);
        }
    }

    pub fn click(&mut self, k: usize, item: &str, name: &str) -> Result<(), String> {
        self.show_clicked_pages(k, item);
        if let Some(run) = self
            .forms
            .get_mut(k)
            .and_then(Option::as_mut)
            .map(|l| &mut l.run)
            && let Some(id) = run.clicked_current(item)
        {
            run.current_mut().item = Some(id);
        }
        self.command(k, name)
    }

    pub fn show_clicked_pages(&mut self, k: usize, item: &str) {
        if let Some(run) = self
            .forms
            .get_mut(k)
            .and_then(Option::as_mut)
            .map(|l| &mut l.run)
            && let Some(shown) = run.clicked_pages(item)
        {
            for (group, page) in shown.pages {
                run.current_mut().set_page(group, page);
            }
            if let Some(group) = shown.current {
                run.current_mut().item = Some(group);
            }
        }
    }

    pub fn start_choice(&mut self, k: usize, item: &str) -> Result<Option<Opened>, String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let mut opened = None;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = start_choice_live(s, l, item, &opts, &mut state);
            match r {
                Ok(x) => {
                    opened = Some(x);
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r?;
        let Some((id, live)) = opened.ok_or("the start of the choice gave nothing")? else {
            return Ok(None);
        };
        let o = Opened {
            index: self.forms.len(),
            shown: live.shown,
            failed: live.failed.clone(),
        };
        self.forms.push(Some(live));
        self.owners.push(FormOwner::Item { form: k, item: id });
        Ok(Some(o))
    }

    pub fn create_value(&mut self, k: usize, item: &str, text: &str) -> Result<Opened, String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let mut opened = None;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = create_value_live(s, l, item, text, &opts, &mut state);
            match r {
                Ok(x) => {
                    opened = Some(x);
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r?;
        let (id, live) = opened.ok_or("the form of a new object was not opened")?;
        let o = Opened {
            index: self.forms.len(),
            shown: live.shown,
            failed: live.failed.clone(),
        };
        self.forms.push(Some(live));
        self.owners.push(FormOwner::Item { form: k, item: id });
        self.created.push(o.index);
        Ok(o)
    }

    pub fn is_created(&self, k: usize) -> bool {
        self.created.contains(&k)
    }

    pub fn write_created(&mut self, k: usize) -> Result<(), String> {
        self.with_live(k, write_choice_live)?;
        if self.last_write_refused(k) {
            return Ok(());
        }
        let written = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.main_reference())
            .filter(|r| !r.is_empty())
            .ok_or("the written object of the form has no reference")?;
        self.state.chosen = Some(onec_client::Value::Ref(written));
        self.deliver_choice(k)
    }

    fn deliver_choice(&mut self, k: usize) -> Result<(), String> {
        let Some(value) = self.state.chosen.take() else {
            return Ok(());
        };
        let FormOwner::Item { form, item } = self.owner(k) else {
            if self.close_notify.iter().any(|(f, _, _)| *f == k) {
                self.closed_by_code(k);
                return self.notify_closed(k, CloseResult::Value(value), true);
            }
            return Ok(());
        };
        let name = self
            .forms
            .get(form)
            .and_then(Option::as_ref)
            .and_then(|l| {
                l.run
                    .snapshot()
                    .item_states
                    .iter()
                    .find(|i| i.id == item)
                    .map(|i| i.name.clone())
            })
            .ok_or_else(|| format!("the field {item} that owns the choice form is gone"))?;
        if let Some(owner) = self.forms.get_mut(form).and_then(Option::as_mut) {
            owner.run.current_mut().item = Some(item);
        }
        let r = self.change(form, &name, &FieldChange::Value(value));
        self.close(k);
        self.closed.push(k);
        r
    }

    pub fn short_title(&self) -> &str {
        &self.state.short_title
    }

    pub fn take_interface_refreshed(&mut self) -> bool {
        std::mem::take(&mut self.state.interface_refreshed)
    }

    pub fn take_closed(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.closed)
    }

    pub fn html_click(
        &mut self,
        k: usize,
        item: &str,
        link: Option<&str>,
        index: Option<u32>,
    ) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        state.keep_opened = true;
        let r = self.with_live(k, |s, l| {
            html_click_live(s, l, item, link, index, &opts, &mut state)
        });
        state.keep_opened = false;
        self.adopt(&mut state, &opts, Some(k));
        self.state = state;
        r
    }

    pub fn command_link(&mut self, link: &str) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        state.keep_opened = true;
        let session = match self.take() {
            Ok(s) => s,
            Err(e) => {
                self.state = state;
                return Err(e.to_string());
            }
        };
        let (session, events, outcome, r) = command_link_live(session, link, &opts, &mut state);
        self.session = Some(session);
        state.keep_opened = false;
        self.adopt(&mut state, &opts, None);
        self.state = state;
        self.command_events = events;
        self.command_outcome = outcome;
        r
    }

    pub fn take_command_events(&mut self) -> Vec<onec_client::ClientEvent> {
        std::mem::take(&mut self.command_events)
    }

    pub fn take_command_outcome(&mut self) -> Option<onec_client::ClientOutcome> {
        self.command_outcome.take()
    }

    pub fn load_cmi(&mut self) -> Result<Vec<onec_client::metadata::MdSection>, String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = session.load_cmi().map_err(|e| e.to_string());
        self.session = Some(session);
        r
    }

    pub fn standard_command(
        &mut self,
        link: &str,
    ) -> Result<Option<onec_client::navcmd::CommandForm>, String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = (|| {
            let c = session.command_by_url(link).map_err(|e| e.to_string())?;
            let form = session
                .standard_command_form(&c.id)
                .map_err(|e| e.to_string())?;
            if form.is_some() && !c.param.is_empty() {
                return Err(format!(
                    "the standard command {link} takes a parameter ({}): its run by a link is not implemented (not \
                     observed)",
                    c.param.join(", ")
                ));
            }
            Ok(form)
        })();
        self.session = Some(session);
        r
    }

    pub fn section_func_menu(
        &mut self,
        fragment: &str,
    ) -> Result<Vec<onec_client::navcmd::FuncCommand>, String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = session
            .section_func_menu(fragment)
            .map_err(|e| e.to_string());
        self.session = Some(session);
        r
    }

    pub fn based_on_form(&mut self, id: &str) -> Result<String, String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = (|| {
            let f = session.command_form(id).map_err(|e| e.to_string())?;
            session.command_description(id).map_err(|e| e.to_string())?;
            session
                .standard_command_form(id)
                .map_err(|e| e.to_string())?;
            Ok(f.form_id)
        })();
        self.session = Some(session);
        r
    }

    pub fn list_copy_target(
        &mut self,
        k: usize,
        table: &str,
    ) -> Result<Option<CopyTarget>, String> {
        let Some(r) = self.list_current_ref(k, table) else {
            return Ok(None);
        };
        if !r.type_name().local().starts_with("CatalogRef.") {
            return Ok(None);
        }
        let folder = {
            let run = &self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .ok_or("the form is closed")?
                .run;
            let tid = run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id)
                .ok_or_else(|| format!("{table}: no table"))?;
            run.list_rows(tid)
                .unwrap_or_default()
                .iter()
                .find(|row| matches!(&row.key, Some(onec_client::Value::Ref(x)) if x.uuid() == r.uuid()))
                .map(|row| row.folder)
                .ok_or_else(|| format!("{table}: the current row is not in the portion of the list"))?
        };
        let mut session = self.take().map_err(|e| e.to_string())?;
        let id = session
            .catalog_form_id(&r, u32::from(folder))
            .map_err(|e| e.to_string());
        self.session = Some(session);
        let params = vec![
            (
                "ЗначениеКопирования".to_string(),
                onec_client::Value::Ref(r),
            ),
            ("ЭтоГруппа".to_string(), onec_client::Value::Bool(folder)),
        ];
        Ok(Some((id?, params)))
    }

    pub fn form_of_type(&mut self, id: &str, kind: u32) -> Result<String, String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = session.form_of_type(id, kind).map_err(|e| e.to_string());
        self.session = Some(session);
        r
    }

    pub fn create_by_type_target(
        &mut self,
        k: usize,
        item: &str,
    ) -> Result<Option<CopyTarget>, String> {
        let Some(ty) = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.find_item(item))
            .filter(|i| i.command.as_deref() == Some(CREATE_BY_TYPE))
            .and_then(|i| i.command_type.clone())
        else {
            return Ok(None);
        };
        let mut session = self.take().map_err(|e| e.to_string())?;
        let id = session.new_object_form(&ty).map_err(|e| e.to_string());
        self.session = Some(session);
        let empty = || onec_client::Value::Structure(onec_client::Structure::new());
        let params = vec![
            ("ДополнительныеПараметры".to_string(), empty()),
            ("ЗначенияЗаполнения".to_string(), empty()),
            ("ПараметрыВыбора".to_string(), empty()),
            ("ЭтоГруппа".to_string(), onec_client::Value::Bool(false)),
        ];
        Ok(Some((id?, params)))
    }

    pub fn load_table_marks_appearances(&mut self) -> Result<(), String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = session
            .load_table_marks_appearances()
            .map_err(|e| e.to_string());
        self.session = Some(session);
        r
    }

    pub fn list_current_ref(&self, k: usize, table: &str) -> Option<onec_client::Ref> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let tid = run.find_item(table).filter(|i| i.tag == "table")?.id;
        match run.current().table(tid).and_then(|t| t.row.clone()) {
            Some(onec_client::Value::Ref(r)) if !r.is_empty() => Some(r),
            _ => None,
        }
    }

    pub fn list_current_index(&self, k: usize, table: &str) -> Option<usize> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let tid = run.find_item(table).filter(|i| i.tag == "table")?.id;
        let current = run.current().table(tid)?.clone();
        let rows = run.list_rows(tid)?;
        if let Some(record) = current.record.as_ref() {
            return rows.iter().position(|r| r.record.as_ref() == Some(record));
        }
        let key = current.row.as_ref()?;
        rows.iter().position(|r| r.key.as_ref() == Some(key))
    }

    pub fn command_form(&mut self, id: &str) -> Result<onec_client::navcmd::CommandForm, String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = session.command_form(id).map_err(|e| e.to_string());
        self.session = Some(session);
        r
    }

    pub fn list_mark_now(
        &mut self,
        k: usize,
        table: &str,
    ) -> Result<(onec_client::Ref, bool, String), String> {
        let mut out = None;
        self.with_live(k, |s, l| mark_list_now_live(s, l, table, &mut out))?;
        out.ok_or_else(|| format!("{table}: deletion mark gave nothing"))
    }

    fn list_showing_current(&self, k: usize, item: &str) -> bool {
        let Some(live) = self.forms.get(k).and_then(Option::as_ref) else {
            return false;
        };
        let target = live
            .run
            .find_item(item)
            .and_then(|i| i.command_param.clone())
            .map(|p| p.to_lowercase());
        let Some(r) = live.run.main_reference().filter(|r| !r.is_empty()) else {
            return false;
        };
        let prefixes: Vec<String> = live
            .run
            .view()
            .names
            .iter()
            .filter_map(|n| {
                let mut p = n.split('.');
                Some(format!("{}.{}.", p.next()?, p.next()?))
            })
            .collect();
        self.forms.iter().enumerate().any(|(j, slot)| {
            let Some(l) = slot.as_ref().filter(|_| j != k) else {
                return false;
            };
            let names = &l.run.view().names;
            let is_list = match &target {
                Some(t) => l.run.attributes().iter().any(|a| match &a.value {
                    onec_client::AttrValue::Other(raw) => {
                        raw.to_lowercase().contains(&format!("maintable=\"{t}\""))
                    }
                    _ => false,
                }),
                None => names.iter().any(|n| {
                    prefixes.iter().any(|p| n.starts_with(p.as_str())) && n.ends_with("ФормаСписка")
                }),
            };
            is_list
                && l.run.items().iter().filter(|i| i.tag == "table").any(|t| {
                    matches!(
                        l.run.current().table(t.id).and_then(|c| c.row.as_ref()),
                        Some(onec_client::Value::Ref(x)) if x.uuid() == r.uuid()
                    )
                })
        })
    }

    pub fn list_standard_settings(&mut self, k: usize, table: &str) -> Result<(), String> {
        self.with_live(k, |mut s, mut l| {
            let r = (|| {
                let tid = l
                    .run
                    .find_item(table)
                    .filter(|i| i.tag == "table")
                    .map(|i| i.id)
                    .ok_or_else(|| format!("{table}: no table"))?;
                let cur = standard_settings_read(
                    table,
                    l.run
                        .current()
                        .table(tid)
                        .map(|t| (t.row.clone(), t.record.clone())),
                )?;
                for name in ["standardSettings", "deleteCurrentUserSettings"] {
                    let method = onec_client::ServerMethod {
                        name: format!("item::{table}::{name}"),
                        function: true,
                        params: 0,
                        required: 0,
                        place: onec_client::MethodPlace::Server,
                        export: false,
                    };
                    let at = s
                        .form_method_call(
                            &mut l.run,
                            &onec_client::ObjectChange::default(),
                            &method,
                            &[],
                            None,
                            false,
                        )
                        .map_err(|e| e.to_string())?;
                    match l.run.view().calls.get(at).map(|c| &c.outcome) {
                        Some(onec_client::CallOutcome::Done { .. }) => {}
                        other => return Err(format!("item::{table}::{name}: {other:?}")),
                    }
                    if name == "standardSettings" {
                        match &cur {
                            Some(Ok(r)) => s.form_list_refresh(&mut l.run, tid, r),
                            Some(Err(key)) => s.form_list_refresh_record(&mut l.run, tid, key),
                            None => Ok(()),
                        }
                        .map_err(|e| e.to_string())?;
                    }
                }
                Ok(())
            })();
            (s, l, r)
        })
    }

    pub fn list_current_is_group(&self, k: usize, table: &str) -> bool {
        let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run) else {
            return false;
        };
        let Some(tid) = run
            .find_item(table)
            .filter(|i| i.tag == "table")
            .map(|i| i.id)
        else {
            return false;
        };
        run.current()
            .table(tid)
            .is_some_and(|t| t.row.is_none() && t.record.is_none() && t.group.is_some())
    }

    pub fn based_on_group(&mut self, id: &str) -> Result<(), String> {
        let mut session = self.take().map_err(|e| e.to_string())?;
        let r = (|| {
            session.command_form(id).map_err(|e| e.to_string())?;
            session.command_description(id).map_err(|e| e.to_string())?;
            Ok(())
        })();
        self.session = Some(session);
        r
    }

    pub fn focus_after_bar_click(&mut self, k: usize, item: &str) {
        let Some(run) = self
            .forms
            .get_mut(k)
            .and_then(Option::as_mut)
            .map(|l| &mut l.run)
        else {
            return;
        };
        let Some(button) = run.find_item(item).filter(|i| i.tag == "button") else {
            return;
        };
        let mut at = button.parent;
        let mut in_bar = false;
        for _ in 0..run.items().len() {
            match at {
                Some(-1) => {
                    in_bar = true;
                    break;
                }
                Some(id) => at = run.item(id).and_then(|i| i.parent),
                None => break,
            }
        }
        if !in_bar {
            return;
        }
        let Some(search) = run.items().iter().find_map(|t| {
            if t.tag != "table" || t.skip_on_input_off || !run.list_read_only(t.id) {
                return None;
            }
            run.items()
                .iter()
                .find(|s| s.tag == "searchStringRepresentationRef" && s.parent == Some(t.id))
                .map(|s| s.id)
        }) else {
            return;
        };
        run.current_mut().item = Some(search);
    }

    pub fn platform_form_target(
        &mut self,
        k: usize,
        item: &str,
    ) -> Result<Option<PlatformTarget>, String> {
        let Some(command) = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.find_item(item))
            .and_then(|i| i.command.clone())
        else {
            return Ok(None);
        };
        let is_v85 = self
            .session()
            .is_some_and(onec_client::Session::is_interface_85);
        if let Some((_, key)) = PLATFORM_FORMS.iter().find(|(c, _)| *c == command) {
            let target = if *key == "sysForm:PeriodList" && is_v85 {
                "sysForm:PeriodList85"
            } else {
                *key
            };
            return Ok(Some(PlatformTarget {
                target: target.to_string(),
                params: Vec::new(),
                raw: Vec::new(),
                modal: true,
                source_table: None,
            }));
        }
        if let Some((id_str, uuid)) = command.split_once(':')
            && let Ok(tid) = id_str.parse::<i64>()
            && self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .and_then(|l| l.run.item(tid))
                .is_some_and(|i| i.tag == "table")
        {
            let target = match uuid {
                TABLE_FIND => Some("sysForm:UniversalListFindExtForm"),
                TABLE_OUTPUT_LIST | DLIST_OUTPUT_LIST => Some("sysForm:UniversalListOutput"),
                DLIST_SET_DATE_INTERVAL => Some(if is_v85 {
                    "sysForm:PeriodList85"
                } else {
                    "sysForm:PeriodList"
                }),
                _ => None,
            };
            if let Some(target) = target {
                return Ok(Some(PlatformTarget {
                    target: target.to_string(),
                    params: Vec::new(),
                    raw: Vec::new(),
                    modal: true,
                    source_table: Some(tid),
                }));
            }
        }
        let refused = |what: &str| format!("{what} of {item} (not observed)");
        match command.as_str() {
            LOAD_SETTINGS | SAVE_SETTINGS => {
                let table = self
                    .main_list_table(k)
                    .ok_or_else(|| refused("the settings of a form without a list"))?;
                let run = &self
                    .forms
                    .get(k)
                    .and_then(Option::as_ref)
                    .ok_or("the form is closed")?
                    .run;
                let tid = run.find_item(&table).map(|i| i.id).ok_or("no table")?;
                let load = command == LOAD_SETTINGS;
                let form = run
                    .list_dlp_attr(tid, if load { "lsfid" } else { "ssfid" })
                    .ok_or_else(|| refused("the form of the settings of a list without it"))?;
                let key = run
                    .list_dlp_attr(tid, "objk")
                    .ok_or_else(|| refused("the settings of a list without its key"))?;
                let mut raw = vec![
                    format!(
                        "<prm><name>КлючОбъекта</name><val xsi:type=\"xs:string\">{}</val></prm>",
                        onec_client::xml::escape_text(&key)
                    ),
                    "<prm><name>КлючТекущихНастроек</name><val xsi:nil=\"true\"/></prm>"
                        .to_string(),
                ];
                if load {
                    raw.push(
                        "<prm><name>СтандартныеНастройки</name><val xsi:nil=\"true\"/></prm>"
                            .to_string(),
                    );
                }
                Ok(Some(PlatformTarget {
                    target: form,
                    params: Vec::new(),
                    raw,
                    modal: true,
                    source_table: None,
                }))
            }
            REPORT_SETTINGS | REPORT_CHANGE_VARIANT => {
                let (form, raw) =
                    self.report_form_target(k, if command == REPORT_SETTINGS { 0 } else { 4 })?;
                Ok(Some(PlatformTarget {
                    target: form,
                    params: Vec::new(),
                    raw,
                    modal: true,
                    source_table: None,
                }))
            }
            REPORT_SAVE_SETTINGS | REPORT_LOAD_SETTINGS | REPORT_SAVE_VARIANT
            | REPORT_LOAD_VARIANT => {
                let run = &self
                    .forms
                    .get(k)
                    .and_then(Option::as_ref)
                    .ok_or("the form is closed")?
                    .run;
                report_storage_target(run, &command).map(Some)
            }
            GET_URL => {
                let table = self
                    .main_list_table(k)
                    .ok_or_else(|| refused("the link of a form without a list"))?;
                let record = {
                    let run = &self
                        .forms
                        .get(k)
                        .and_then(Option::as_ref)
                        .ok_or("the form is closed")?
                        .run;
                    run.find_item(&table)
                        .map(|i| i.id)
                        .filter(|t| run.current().table(*t).is_some_and(|c| c.record.is_some()))
                };
                let (text, variant) = if let Some(tid) = record {
                    let mut session = self.take().map_err(|e| e.to_string())?;
                    let r = match self.forms.get(k).and_then(Option::as_ref) {
                        Some(l) => session.list_record_link(&l.run, tid),
                        None => Ok(Err("the form is closed".to_string())),
                    };
                    self.session = Some(session);
                    (r.map_err(|e| e.to_string())??, "ListCurrentRowRecord")
                } else {
                    (self.list_current_text(k, &table)?, "ListCurrentRowObject")
                };
                let raw = vec![
                    "<prm><name>AskUserPresentation</name><val xsi:type=\"xs:boolean\">false</val></prm>"
                        .to_string(),
                    format!(
                        "<prm><name>URLKey</name><val xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" \
                         xsi:type=\"lf:FormStandardURLVariant\">{variant}</val></prm>"
                    ),
                    format!(
                        "<prm><name>URLPresentation</name><val xsi:type=\"xs:string\">{}</val></prm>",
                        onec_client::xml::escape_text(&text)
                    ),
                ];
                Ok(Some(PlatformTarget {
                    target: "sysForm:GetURLForm".into(),
                    params: Vec::new(),
                    raw,
                    modal: true,
                    source_table: None,
                }))
            }
            DATA_HISTORY | OBJECT_DATA_HISTORY => {
                self.history_target(k, command == OBJECT_DATA_HISTORY)
            }
            _ => Ok(None),
        }
    }

    pub fn report_form_target(&self, k: usize, kind: u8) -> Result<(String, Vec<String>), String> {
        let run = &self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("no opened form {k}"))?
            .run;
        let compat = self
            .session
            .as_ref()
            .and_then(|s| s.login_info())
            .and_then(|i| i.compatibility_mode)
            .unwrap_or(0);
        run.report_form_open(kind, compat)
    }

    pub fn note_report_storage_form(&mut self, k: usize) {
        if !self.report_storage_forms.contains(&k) {
            self.report_storage_forms.push(k);
        }
    }

    pub fn is_report_storage_command(&self, k: usize, item: &str) -> bool {
        self.forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.find_item(item))
            .and_then(|i| i.command.as_deref())
            .is_some_and(|c| {
                matches!(
                    c,
                    REPORT_SAVE_SETTINGS
                        | REPORT_LOAD_SETTINGS
                        | REPORT_SAVE_VARIANT
                        | REPORT_LOAD_VARIANT
                )
            })
    }

    pub fn table_platform_target(
        &self,
        k: usize,
        table: &str,
        cmd: &str,
    ) -> Option<PlatformTarget> {
        let target = match cmd {
            "Find" => "sysForm:UniversalListFindExtForm",
            "OutputList" => "sysForm:UniversalListOutput",
            _ => return None,
        };
        let tid = self
            .forms
            .get(k)?
            .as_ref()?
            .run
            .find_item(table)
            .filter(|i| i.tag == "table")
            .map(|i| i.id)?;
        Some(PlatformTarget {
            target: target.to_string(),
            params: Vec::new(),
            raw: Vec::new(),
            modal: true,
            source_table: Some(tid),
        })
    }

    pub fn history_target(
        &mut self,
        k: usize,
        object: bool,
    ) -> Result<Option<PlatformTarget>, String> {
        let reference = if object {
            self.forms
                .get(k)
                .and_then(Option::as_ref)
                .and_then(|l| l.run.main_reference())
                .filter(|r| !r.is_empty())
        } else {
            self.main_list_table(k)
                .and_then(|t| self.list_current_ref(k, &t))
        };
        let Some(reference) = reference else {
            return Ok(None);
        };
        let mut session = self.take().map_err(|e| e.to_string())?;
        let id = session
            .ref_form_id(&reference, 23)
            .map_err(|e| e.to_string());
        self.session = Some(session);
        Ok(Some(PlatformTarget {
            target: id?,
            params: vec![("Данные".to_string(), onec_client::Value::Ref(reference))],
            raw: Vec::new(),
            modal: false,
            source_table: None,
        }))
    }

    pub fn history_record(
        &self,
        k: usize,
        item: &str,
        object: Option<&onec_client::dlist::RecordKey>,
    ) -> Option<onec_client::dlist::RecordKey> {
        let command = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.find_item(item))
            .and_then(|i| i.command.clone())?;
        match command.as_str() {
            OBJECT_DATA_HISTORY => object.cloned(),
            DATA_HISTORY => {
                let table = self.main_list_table(k)?;
                self.current_record(k, &table)
            }
            _ => None,
        }
    }

    pub fn fill_output_form(
        &mut self,
        k: usize,
        output: usize,
        source_table: Option<i64>,
    ) -> Result<(), String> {
        let tid = source_table.or_else(|| {
            let table = self.main_list_table(k)?;
            self.forms
                .get(k)
                .and_then(Option::as_ref)?
                .run
                .find_item(&table)
                .map(|i| i.id)
        });
        let (show_only_selected, show_with_children) = tid
            .and_then(|tid| {
                let run = &self.forms.get(k).and_then(Option::as_ref)?.run;
                let tbl = run.item(tid)?;
                let is_dlist = run.has_dynamic_list(tid);
                let is_tree = !is_dlist && table_is_tree(run, tbl);
                Some(output_form_options(
                    is_dlist,
                    is_tree,
                    tbl.single_row,
                    if is_dlist && run.list_is_tree(tid) {
                        Some("Tree")
                    } else {
                        tbl.representation.as_deref()
                    },
                    run.list_is_searching(tid),
                    run.list_is_grouped(tid),
                    run.list_dlp_attr(tid, "pfni").is_some(),
                ))
            })
            .unwrap_or((true, false));
        let options_visible = show_only_selected || show_with_children;
        let run = &mut self
            .forms
            .get_mut(output)
            .and_then(Option::as_mut)
            .ok_or("the form «Вывести список» is closed")?
            .run;
        run.set_attr_local(
            "DocumentTypeString",
            onec_client::Value::String("Табличный документ".into()),
        )?;
        let _ = run.set_item_local(
            "OptionsControlGroup",
            onec_client::ItemProp::Visible,
            onec_client::PropValue::Bool(options_visible),
        );
        let _ = run.set_item_local(
            "OptionsControlGroup",
            onec_client::ItemProp::Enabled,
            onec_client::PropValue::Bool(false),
        );
        for (item, on) in [
            ("OnlySelectedElement", show_only_selected),
            ("WithChildrenElement", show_with_children),
            ("AvailableColumnsElementCommandsV85", false),
        ] {
            for p in [
                onec_client::ItemProp::Visible,
                onec_client::ItemProp::Enabled,
            ] {
                let _ = run.set_item_local(item, p, onec_client::PropValue::Bool(on));
            }
        }
        Ok(())
    }

    pub fn fill_find_form(
        &mut self,
        k: usize,
        found: usize,
        source_table: Option<i64>,
    ) -> Result<(), String> {
        let tid = source_table.or_else(|| {
            let table = self.main_list_table(k)?;
            self.forms
                .get(k)
                .and_then(Option::as_ref)?
                .run
                .find_item(&table)
                .map(|i| i.id)
        });
        let Some(tid) = tid else {
            return Ok(());
        };
        let fill = {
            let run = &self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .ok_or("the form is closed")?
                .run;
            if run.has_dynamic_list(tid) {
                fill_find_dlist(run, self.session.as_ref(), tid)?
            } else {
                fill_find_table(run, tid)?
            }
        };
        let run = &mut self
            .forms
            .get_mut(found)
            .and_then(Option::as_mut)
            .ok_or("the form «Найти» is closed")?
            .run;
        run.set_attr_local("Pattern", fill.pattern)?;
        run.set_attr_local(
            "CompareType",
            onec_client::Value::Number(onec_client::Decimal::from_i64(fill.compare)),
        )?;
        run.set_attr_local(
            "FieldIndex",
            onec_client::Value::Number(onec_client::Decimal::from_i64(
                i64::try_from(fill.index).unwrap_or(0),
            )),
        )?;
        run.set_attr_local("HaveHierarchy", onec_client::Value::Bool(fill.hierarchy))?;
        if let Some(group_text) = fill.current_group {
            run.set_attr_local("CurrentGroup", onec_client::Value::String(group_text))?;
        }
        let set =
            |run: &mut onec_client::FormRun, item: &str, p: onec_client::ItemProp, v: bool| {
                let _ = run.set_item_local(item, p, onec_client::PropValue::Bool(v));
            };
        set(run, "Pattern", onec_client::ItemProp::Enabled, true);
        if let Some(pid) = run.find_item("Pattern").map(|i| i.id) {
            run.current_mut().item = Some(pid);
        }
        set(
            run,
            "CompareType",
            onec_client::ItemProp::Enabled,
            fill.compare_open,
        );
        if fill.hide_current_group {
            set(run, "CurrentGroup", onec_client::ItemProp::Visible, false);
        }
        if let Some(options) = run.find_item("HierarchyOptions").map(|i| i.id) {
            run.current_mut().set_page(
                options,
                if fill.hierarchy {
                    "HierNormal"
                } else {
                    "HierNone"
                }
                .to_string(),
            );
        }
        Ok(())
    }

    pub fn list_has_current_row(&self, k: usize, table: &str) -> bool {
        let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run) else {
            return false;
        };
        let Some(tid) = run
            .find_item(table)
            .filter(|i| i.tag == "table")
            .map(|i| i.id)
        else {
            return false;
        };
        run.current()
            .table(tid)
            .is_some_and(|t| t.row.is_some() || t.record.is_some())
    }

    pub fn list_current_text(&self, k: usize, table: &str) -> Result<String, String> {
        let run = &self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .ok_or("the form is closed")?
            .run;
        let tid = run
            .find_item(table)
            .filter(|i| i.tag == "table")
            .map(|i| i.id)
            .ok_or_else(|| format!("{table}: no table"))?;
        run.list_current_presentation(tid)
            .map(|(_, t)| t)
            .ok_or_else(|| {
                format!("{table}: the list has no current reference row of a known presentation")
            })
    }

    pub fn refresh_list(&mut self, k: usize, table: &str) -> Result<(), String> {
        self.with_live(k, |mut s, mut l| {
            let r = (|| {
                let tid = l
                    .run
                    .find_item(table)
                    .filter(|i| i.tag == "table")
                    .map(|i| i.id)
                    .ok_or_else(|| format!("{table}: no table"))?;
                let current = l.run.current().table(tid).cloned();
                if let Some(key) = current.as_ref().and_then(|t| t.record.clone()) {
                    return s
                        .form_list_refresh_record(&mut l.run, tid, &key)
                        .map_err(|e| e.to_string());
                }
                let cur = match current.as_ref().and_then(|t| t.row.clone()) {
                    Some(onec_client::Value::Ref(r)) => r,
                    None if current.as_ref().is_none_or(|t| t.record.is_none()) => return Ok(()),
                    _ => {
                        return Err(format!(
                            "«Обновить» of the list {table} without a current reference row is not implemented (not \
                             observed)"
                        ));
                    }
                };
                s.form_list_refresh(&mut l.run, tid, &cur)
                    .map_err(|e| e.to_string())
            })();
            (s, l, r)
        })
    }

    pub fn set_list_mark(
        &mut self,
        k: usize,
        table: &str,
        r: &onec_client::Ref,
        new: bool,
    ) -> Result<(), String> {
        self.with_live(k, |s, l| set_list_mark_live(s, l, table, r, new))
    }

    fn list_level_down(&mut self, k: usize, table: &str) -> Result<(), String> {
        if let Some(root) = self.tree_root_ref(k, table) {
            return self.with_live(k, |mut s, mut l| {
                let r = match l.run.find_item(table).map(|i| i.id) {
                    Some(tid) => s
                        .form_list_expand_root(&mut l.run, tid, &root)
                        .map_err(|e| e.to_string()),
                    None => Err(format!("{table}: no table")),
                };
                (s, l, r)
            });
        }
        let (hierarchical, grouped, tree) = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .map(|l| &l.run)
            .and_then(|run| run.find_item(table).map(|i| (run, i.id)))
            .map_or((false, false, false), |(run, tid)| {
                (
                    run.list_dlp_attr(tid, "pfni").is_some(),
                    run.list_is_grouped(tid),
                    run.list_is_tree(tid),
                )
            });
        if grouped || (hierarchical && tree) {
            return Err(format!(
                "«Уровень вниз» of {table} not on the root of a tree is not implemented (not observed with 1cv8c)"
            ));
        }
        if !hierarchical {
            return Ok(());
        }
        self.with_live(k, |mut s, mut l| {
            let r = list_level_down_hier(&mut s, &mut l.run, table);
            (s, l, r)
        })
    }

    pub fn list_order(&mut self, k: usize, table: &str, title: &str) -> Result<(), String> {
        self.with_live(k, |mut s, mut l| {
            let r = list_order_live(&mut s, &mut l.run, table, title);
            (s, l, r)
        })
    }

    pub fn list_view_command(&mut self, k: usize, table: &str, cmd: &str) -> Result<(), String> {
        if cmd == "LevelUp" && self.tree_root_ref(k, table).is_some() {
            return Ok(());
        }
        if cmd == "LevelDown" {
            return self.list_level_down(k, table);
        }
        self.with_live(k, |mut s, mut l| {
            let tid = l
                .run
                .find_item(table)
                .filter(|i| i.tag == "table")
                .map(|i| i.id);
            let r = match cmd {
                "LevelUp" => list_level_up(&mut s, &mut l.run, tid),
                "Tree" => list_view_mode(
                    &mut s,
                    &mut l.run,
                    tid,
                    onec_client::dlist::ListViewMode::Tree,
                ),
                "List" => list_view_mode(
                    &mut s,
                    &mut l.run,
                    tid,
                    onec_client::dlist::ListViewMode::List,
                ),
                "HierarchicalList" => list_view_mode(
                    &mut s,
                    &mut l.run,
                    tid,
                    onec_client::dlist::ListViewMode::HierarchicalList,
                ),
                other => Err(format!("unsupported list command {other}")),
            };
            (s, l, r)
        })?;
        let mode = match cmd {
            "Tree" => Some(onec_client::dlist::ListViewMode::Tree),
            "List" => Some(onec_client::dlist::ListViewMode::List),
            "HierarchicalList" => Some(onec_client::dlist::ListViewMode::HierarchicalList),
            _ => None,
        };
        if let Some(mode) = mode {
            self.note_view_mode(k, table.to_string(), mode);
        }
        Ok(())
    }

    pub fn report_standard_settings(&mut self, k: usize) -> Result<(), String> {
        self.with_live(k, |mut s, mut l| {
            let method = onec_client::ServerMethod {
                name: "controller::standardSettings".into(),
                function: false,
                params: 0,
                required: 0,
                place: onec_client::MethodPlace::Server,
                export: false,
            };
            let r = s
                .form_method_call(
                    &mut l.run,
                    &onec_client::ObjectChange::default(),
                    &method,
                    &[],
                    None,
                    false,
                )
                .map_err(|e| e.to_string())
                .and_then(|at| match l.run.view().calls.get(at).map(|c| &c.outcome) {
                    Some(onec_client::CallOutcome::Done { .. }) => Ok(()),
                    other => Err(format!("controller::standardSettings: {other:?}")),
                });
            (s, l, r)
        })?;
        if let Some(fid) = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .map(|l| l.run.instance_id().to_string())
            && !self.report_std_settings.contains(&fid)
        {
            self.report_std_settings.push(fid);
        }
        Ok(())
    }

    pub fn report_compact_view_mode(&mut self, k: usize) -> Result<(), String> {
        self.with_live(k, |mut s, mut l| {
            let method = onec_client::ServerMethod {
                name: "controller::compactViewMode".into(),
                function: false,
                params: 0,
                required: 0,
                place: onec_client::MethodPlace::Server,
                export: false,
            };
            let r = s
                .form_method_call(
                    &mut l.run,
                    &onec_client::ObjectChange::default(),
                    &method,
                    &[],
                    None,
                    false,
                )
                .map_err(|e| e.to_string())
                .and_then(|at| match l.run.view().calls.get(at).map(|c| &c.outcome) {
                    Some(onec_client::CallOutcome::Done { .. }) => Ok(()),
                    other => Err(format!("controller::compactViewMode: {other:?}")),
                });
            if r.is_ok() {
                l.run.set_main_add_prop(16, onec_client::Value::Bool(true));
            }
            (s, l, r)
        })
    }

    fn report_save_on_close(&mut self, k: usize) -> Result<(), String> {
        let Some(live) = self.forms.get(k).and_then(Option::as_ref) else {
            return Ok(());
        };
        if !live.run.is_main_report_form() {
            return Ok(());
        }
        let fid = live.run.instance_id().to_string();
        let Some(session) = self.session.as_ref() else {
            return Ok(());
        };
        if !session.allows_save_user_data() {
            return Ok(());
        }
        if live.run.variant_modified() {
            return Err(
                "the close of a report form with its variant modified (the question of saving the variant) is not \
                 implemented"
                    .into(),
            );
        }
        if !live.run.user_settings_modified() {
            return Ok(());
        }
        let compat = session
            .login_info()
            .and_then(|i| i.compatibility_mode)
            .unwrap_or(0);
        let delete = self.report_std_settings.contains(&fid) && compat >= 80312;
        let name = if delete {
            "controller::deleteCurrentUserSettings"
        } else {
            "controller::saveCurrentSelectedSettings"
        };
        self.with_live(k, |mut s, mut l| {
            let method = onec_client::ServerMethod {
                name: name.into(),
                function: false,
                params: 0,
                required: 0,
                place: onec_client::MethodPlace::Server,
                export: false,
            };
            let r = s
                .form_method_call(
                    &mut l.run,
                    &onec_client::ObjectChange::default(),
                    &method,
                    &[],
                    None,
                    false,
                )
                .map_err(|e| e.to_string())
                .and_then(|at| match l.run.view().calls.get(at).map(|c| &c.outcome) {
                    Some(onec_client::CallOutcome::Done { .. }) => Ok(()),
                    other => Err(format!("{name}: {other:?}")),
                });
            (s, l, r)
        })?;
        self.report_std_settings.retain(|f| *f != fid);
        Ok(())
    }

    pub fn report_clear_chart_appearance(&mut self, k: usize) -> Result<(), String> {
        {
            let run = &self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .ok_or_else(|| format!("no opened form {k}"))?
                .run;
            if run.report_has_chart() == Some(false) {
                return Err(
                    "the item «Очистить оформление диаграмм» is not available: no chart in the settings".into(),
                );
            }
            if run
                .handler_of(onec_client::FormEvent::OnSettingsChange)
                .is_some()
            {
                return Err("«Очистить оформление диаграмм»: the handler ПриИзмененииНастроек of the form after \
                            clearChartsSavedAppearance is not implemented"
                    .into());
            }
            if run
                .view()
                .calls
                .iter()
                .any(|c| c.method == "controller::composeResult")
            {
                return Err("«Очистить оформление диаграмм» of a formed report: the result marked irrelevant or \
                            formed again is not implemented"
                    .into());
            }
        }
        self.with_live(k, |mut s, mut l| {
            let method = onec_client::ServerMethod {
                name: "controller::clearChartsSavedAppearance".into(),
                function: false,
                params: 0,
                required: 0,
                place: onec_client::MethodPlace::Server,
                export: false,
            };
            let r = s
                .form_method_call(
                    &mut l.run,
                    &onec_client::ObjectChange::default(),
                    &method,
                    &[],
                    None,
                    false,
                )
                .map_err(|e| e.to_string())
                .and_then(|at| match l.run.view().calls.get(at).map(|c| &c.outcome) {
                    Some(onec_client::CallOutcome::Done { .. }) => Ok(()),
                    other => Err(format!("controller::clearChartsSavedAppearance: {other:?}")),
                });
            (s, l, r)
        })
    }

    pub fn report_result_size(&self, k: usize) -> Result<(u32, u32), String> {
        let run = &self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("no opened form {k}"))?
            .run;
        let mut fields = run
            .items()
            .iter()
            .filter(|i| i.kind.as_deref() == Some("SpreadsheetDocumentField"));
        let (Some(field), None) = (fields.next(), fields.next()) else {
            return Err("the report form has not one spreadsheet document field".into());
        };
        let path = field
            .data_path
            .as_deref()
            .ok_or("the spreadsheet document field of the report form has no data path")?;
        let at = run
            .sheet_attribute(path)
            .ok_or_else(|| format!("{path}: the document of the result is not known"))?;
        run.sheet_size(at)
    }

    pub fn compose_report(&mut self, k: usize) -> Result<(), String> {
        self.with_live(k, compose_report_live)
    }

    pub fn object_command_of(&self, k: usize, item: &str) -> Option<String> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let it = run.find_item(item).filter(|i| i.tag == "button")?;
        it.command.clone().filter(|c| c.starts_with("0:"))
    }

    pub fn table_command_of(&self, k: usize, item: &str) -> Option<(String, &'static str)> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let it = run.find_item(item).filter(|i| i.tag == "button")?;
        let command = match it.command.as_deref() {
            Some(c) => c,
            None => run
                .items()
                .iter()
                .filter(|t| t.tag == "table")
                .find_map(|t| {
                    let rest = item.strip_prefix(t.name.as_str())?;
                    run.find_item(&format!("{}КонтекстноеМеню{rest}", t.name))
                        .filter(|i| i.tag == "button")?
                        .command
                        .as_deref()
                })?,
        };
        let (id_str, uuid) = command.split_once(':')?;
        let cmd = match uuid {
            TABLE_MOVE_UP => "MoveUp",
            TABLE_MOVE_DOWN => "MoveDown",
            TABLE_SORT_ASC => "SortListAsc",
            TABLE_SORT_DESC => "SortListDesc",
            TABLE_LEVEL_UP => "LevelUp",
            TABLE_LEVEL_DOWN => "LevelDown",
            TABLE_VIEW_TREE => "Tree",
            TABLE_VIEW_LIST => "List",
            TABLE_VIEW_HIERARCHICAL => "HierarchicalList",
            TABLE_ADD => "Add",
            TABLE_CLEAR_MARKS => "ClearMarks",
            _ => return None,
        };
        let tid: i64 = id_str.parse().ok()?;
        let table = run.item(tid).filter(|i| i.tag == "table")?;
        Some((table.name.clone(), cmd))
    }

    pub fn object_command(&mut self, k: usize, item: &str, id: &str) -> Result<(), String> {
        if TREE_ROOT_NOOPS.contains(&id)
            && let Some(table) = self.main_list_table(k)
            && self.tree_root_ref(k, &table).is_some()
        {
            return Ok(());
        }
        if id == DATA_HISTORY
            && let Some(table) = self.main_list_table(k)
            && self.list_current_is_group(k, &table)
        {
            return Ok(());
        }
        if id == SHOW_IN_LIST {
            return self.show_in_list(k, item);
        }
        if id == LIST_SETTINGS {
            return self.list_settings(k);
        }
        if id == HELP {
            return self.open_help(k);
        }
        if id == REPORT_STANDARD_SETTINGS {
            return self.report_standard_settings(k);
        }
        if id == REPORT_COMPACT_VIEW_MODE {
            return self.report_compact_view_mode(k);
        }
        if id == REPORT_CLEAR_CHART_APPEARANCE {
            return self.report_clear_chart_appearance(k);
        }
        if id == SEARCH_BY_CURRENT_VALUE || id == CANCEL_SEARCH {
            self.with_live(k, |mut s, mut l| {
                let r = list_search(&mut s, &mut l.run, id == CANCEL_SEARCH);
                (s, l, r)
            })?;
            self.remember_searches(k);
            return Ok(());
        }
        if id == LIST_LEVEL_DOWN {
            return match self.main_list_table(k) {
                Some(table) => self.list_level_down(k, &table),
                None => Ok(()),
            };
        }
        if id == LIST_LEVEL_UP {
            return self.with_live(k, |mut s, mut l| {
                let r = list_level_up(&mut s, &mut l.run, None);
                (s, l, r)
            });
        }
        if let Some(mode) = match id {
            LIST_VIEW_TREE => Some(onec_client::dlist::ListViewMode::Tree),
            LIST_VIEW_LIST => Some(onec_client::dlist::ListViewMode::List),
            LIST_VIEW_HIERARCHICAL => Some(onec_client::dlist::ListViewMode::HierarchicalList),
            _ => None,
        } {
            self.with_live(k, |mut s, mut l| {
                let r = list_view_mode(&mut s, &mut l.run, None, mode);
                (s, l, r)
            })?;
            if let Some(table) = self.main_list_table(k) {
                self.note_view_mode(k, table, mode);
            }
            return Ok(());
        }
        let param = {
            let run = &self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .ok_or_else(|| format!("no opened form {k}"))?
                .run;
            let path = run
                .find_item(item)
                .and_then(|i| i.data_path.clone())
                .unwrap_or_default();
            let table = path
                .strip_prefix("ITEMS.")
                .and_then(|r| r.strip_suffix(".CURRENTDATA"));
            let reference = if path == "ОБЪЕКТ.REF" {
                run.main_reference()
                    .ok_or("the form has no reference of its object")?
            } else if let Some(table) = table {
                let t = run
                    .items()
                    .iter()
                    .find(|i| i.tag == "table" && i.name.to_uppercase() == table)
                    .ok_or_else(|| {
                        format!("the parameter {path} of the command of {item}: no table")
                    })?;
                match run.current().table(t.id).and_then(|c| c.row.clone()) {
                    Some(onec_client::Value::Ref(r)) => r,
                    Some(onec_client::Value::Undefined)
                        if let Some(r) = tree_root_ref(run, &t.name) =>
                    {
                        r
                    }
                    _ => {
                        return Err(format!(
                            "the parameter {path} of the command of {item}: the table has no current row of a \
                             reference (not implemented, not observed)"
                        ));
                    }
                }
            } else if path.starts_with("ОБЪЕКТ.") {
                match run.value_of(&path) {
                    Some(onec_client::Value::Ref(r)) if !r.is_empty() => r,
                    _ => {
                        return Err(format!(
                            "the parameter {path} of the command of {item}: a value that is no filled reference \
                             (not implemented, not observed)"
                        ));
                    }
                }
            } else {
                return Err(format!(
                    "the parameter {path} of the command of {item}: not implemented (not observed)"
                ));
            };
            onec_client::Value::Array(onec_client::value::Array::new(vec![
                onec_client::Value::Ref(reference),
            ]))
        };
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        state.keep_opened = true;
        let r = self.with_live(k, |s, l| {
            object_command_live(s, l, id, param, &opts, &mut state)
        });
        state.keep_opened = false;
        self.adopt(&mut state, &opts, Some(k));
        self.state = state;
        r
    }

    fn show_in_list(&mut self, k: usize, item: &str) -> Result<(), String> {
        if self.list_showing_current(k, item) {
            return Ok(());
        }
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let object = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.find_item(item))
            .and_then(|i| i.command_param.clone());
        let mut state = std::mem::take(&mut self.state);
        let mut opened = None;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = show_in_list_live(s, l, object.as_deref(), &opts, &mut state);
            match r {
                Ok(x) => {
                    opened = Some(x);
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r?;
        let live = opened.ok_or("the list form was not opened")?;
        self.adopted.push(Opened {
            index: self.forms.len(),
            shown: live.shown,
            failed: live.failed.clone(),
        });
        self.forms.push(Some(live));
        self.owners.push(FormOwner::Scenario);
        Ok(())
    }

    fn list_settings(&mut self, k: usize) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let mut opened = None;
        let mut edit = None;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = list_settings_live(s, l, &opts, &mut state);
            let r = r.map(|(x, e)| {
                edit = Some(e);
                x
            });
            match r {
                Ok(x) => {
                    opened = Some(x);
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r?;
        let live = opened.ok_or("the settings form of the list was not opened")?;
        self.adopted.push(Opened {
            index: self.forms.len(),
            shown: live.shown,
            failed: live.failed.clone(),
        });
        let at = self.forms.len();
        self.forms.push(Some(live));
        self.owners.push(FormOwner::Form(k));
        if let Some(e) = edit {
            self.list_edits.retain(|(f, _)| *f != at);
            self.list_edits.push((at, e));
        }
        Ok(())
    }

    pub fn set_drawn(&mut self, drawn: bool) {
        self.drawn = drawn;
    }

    fn list_edit(&mut self, k: usize) -> Option<&mut onec_client::ListSettingsEdit> {
        self.list_edits
            .iter_mut()
            .find(|(f, _)| *f == k)
            .map(|(_, e)| e)
    }

    fn list_settings_page(&self, k: usize) -> usize {
        let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run) else {
            return 0;
        };
        let of = |name: &str| -> Option<usize> {
            let r = name
                .strip_prefix(onec_client::LIST_SETTINGS_COMPOSER)?
                .strip_prefix("Элемент")?;
            let d: String = r.chars().take_while(char::is_ascii_digit).collect();
            (d.len() == r.len()).then_some(())?;
            d.parse().ok()
        };
        run.current()
            .pages
            .iter()
            .rev()
            .find_map(|(_, p)| of(p))
            .unwrap_or(0)
    }

    pub fn activate(&mut self, k: usize, item: &str) {
        if let Some(run) = self
            .forms
            .get_mut(k)
            .and_then(Option::as_mut)
            .map(|l| &mut l.run)
            && let Some(id) = run.find_item(item).map(|i| i.id)
        {
            run.current_mut().item = Some(id);
        }
    }

    pub fn list_settings_pick(&mut self, k: usize, title: &str) -> Result<(), String> {
        let element = self.list_settings_page(k);
        let edit = self
            .list_edit(k)
            .ok_or("the settings form of a list the client did not open")?;
        edit.pick(element, title)?;
        let table = format!(
            "{}Элемент{element}ДоступныеПоляТаблица",
            onec_client::LIST_SETTINGS_COMPOSER
        );
        let run = &mut self
            .forms
            .get_mut(k)
            .and_then(Option::as_mut)
            .ok_or_else(|| format!("no opened form {k}"))?
            .run;
        let id = run
            .find_item(&table)
            .map(|i| i.id)
            .ok_or_else(|| format!("{table}: no table of the form"))?;
        run.current_mut().item = Some(id);
        Ok(())
    }

    pub fn list_settings_choose(&mut self, k: usize, item: &str) -> Result<(), String> {
        let element = onec_client::settings_element(item, "ДоступныеПоляВыбрать");
        let drawn = self.drawn;
        let shown_before = element.is_some_and(|e| {
            self.list_edits
                .iter()
                .any(|(f, ed)| *f == k && ed.shown.contains(&e))
        });
        self.show_clicked_pages(k, item);
        let (Some(element), Some(edit)) = (element, self.list_edit(k)) else {
            return Ok(());
        };
        if !drawn {
            return Ok(());
        }
        edit.show(element);
        if !shown_before {
            return Ok(());
        }
        let id = self
            .session
            .as_mut()
            .ok_or("the session of the client did not start")?
            .new_setting_id()
            .map_err(|e| e.to_string())?;
        let Some(edit) = self.list_edit(k) else {
            return Ok(());
        };
        let added = edit.choose(element, &id)?;
        let user_settings = edit.user_settings.clone();
        if added.is_some()
            && let Some(l) = self.forms.get_mut(k).and_then(Option::as_mut)
        {
            l.run.set_composer_user_settings(&user_settings);
        }
        if matches!(added, Some(onec_client::AddedItem::Filter { .. })) {
            self.with_live(k, |mut s, mut l| {
                let r = s
                    .form_list_settings_elements(&mut l.run, &user_settings)
                    .map_err(|e| e.to_string())
                    .and_then(|at| match l.run.view().calls.get(at).map(|c| &c.outcome) {
                        Some(onec_client::CallOutcome::Done { .. }) => Ok(()),
                        other => Err(format!("updateUserSettingsFormElements: {other:?}")),
                    });
                (s, l, r)
            })?;
        }
        Ok(())
    }

    pub fn list_settings_rows(&self, k: usize) -> Option<onec_client::DrawnRows> {
        if !self.drawn {
            return None;
        }
        self.list_edits
            .iter()
            .find(|(f, _)| *f == k)
            .map(|(_, e)| e.rows())
    }

    pub fn list_settings_apply(
        &mut self,
        k: usize,
        user_settings: Option<&str>,
    ) -> Result<(), String> {
        let FormOwner::Form(list) = self.owner(k) else {
            return Err("the settings form of a list without its list form".into());
        };
        let edited = self
            .list_edits
            .iter()
            .find(|(f, _)| *f == k)
            .map(|(_, e)| e.user_settings.clone());
        let quick = self.list_edits.iter().any(|(f, e)| *f == k && e.quick);
        let source = if quick {
            Some(self.list_source(list)?)
        } else {
            None
        };
        let settings = match (user_settings, edited) {
            (Some(s), _) => s.to_string(),
            (None, Some(e)) => e,
            (None, None) => self.list_user_settings(list)?,
        };
        let table = self
            .main_list_table(list)
            .ok_or("the list form of the settings form shows no dynamic list")?;
        let fid = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .map(|l| l.run.instance_id().to_string())
            .ok_or_else(|| format!("no opened form {k}"))?;
        self.with_live(list, |mut s, mut l| {
            let before = super::client::list_raw(&l.run).ok().map(str::to_string);
            let r = s
                .form_list_settings_apply(&mut l.run, &table, &fid, &settings, source.as_ref())
                .inspect(|_| {
                    l.run
                        .set_composer_user_settings_over(before.as_deref(), &settings);
                })
                .map_err(|e| e.to_string())
                .and_then(|at| match l.run.view().calls.get(at).map(|c| &c.outcome) {
                    Some(onec_client::CallOutcome::Done { .. }) => Ok(()),
                    other => Err(format!("saveCurrentSelectedSettings: {other:?}")),
                });
            (s, l, r)
        })?;
        self.list_edits.retain(|(f, _)| *f != k);
        self.save_view_modes(k);
        self.left.retain(|x| *x != k);
        if let Some(live) = self.forms.get_mut(k).and_then(Option::take) {
            let fid = live.run.instance_id().to_string();
            self.remove_form_idle(&fid);
        }
        Ok(())
    }

    fn list_source(&self, k: usize) -> Result<onec_client::ListSource, String> {
        let run = &self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("no opened form {k}"))?
            .run;
        let raw = super::client::list_raw(run)?;
        onec_client::composer_of(raw).map(|c| c.source)
    }

    pub fn list_user_settings(&self, k: usize) -> Result<String, String> {
        let run = &self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .ok_or_else(|| format!("no opened form {k}"))?
            .run;
        super::client::list_user_settings(run)
    }

    pub fn open_help(&mut self, k: usize) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let existing = self.forms.iter().position(|f| {
            f.as_ref().is_some_and(|l| {
                l.run
                    .opened_form()
                    .names
                    .last()
                    .is_some_and(|n| n == "Help")
            })
        });
        if let Some(h) = existing {
            let source_opened = self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .ok_or("the form is closed")?
                .run
                .opened_form()
                .clone();
            let mut state = std::mem::take(&mut self.state);
            let r = self.with_live(h, |s, l| {
                refresh_help_live(s, &source_opened, l, &opts, &mut state)
            });
            self.state = state;
            return r;
        }
        let mut state = std::mem::take(&mut self.state);
        let mut opened = None;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = open_help_live(s, l, &opts, &mut state);
            match r {
                Ok(x) => {
                    opened = Some(x);
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r?;
        let live = opened.ok_or("the help form was not opened")?;
        self.adopted.push(Opened {
            index: self.forms.len(),
            shown: live.shown,
            failed: live.failed.clone(),
        });
        self.forms.push(Some(live));
        self.owners.push(FormOwner::Scenario);
        Ok(())
    }

    pub fn global_search(&mut self, text: &str) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        state.keep_opened = true;
        let session = match self.take() {
            Ok(s) => s,
            Err(e) => {
                self.state = state;
                return Err(e.to_string());
            }
        };
        let (session, r) = global_search_live(session, text, &opts, &mut state);
        self.session = Some(session);
        state.keep_opened = false;
        self.adopt(&mut state, &opts, None);
        self.state = state;
        r
    }

    fn adopt(&mut self, state: &mut ClientState, opts: &ClientOptions, run: Option<usize>) {
        let base = self.forms.len();
        let owners = std::mem::take(&mut state.kept_owners);
        let notifies = std::mem::take(&mut state.kept_notify);
        let modes = std::mem::take(&mut state.kept_mode);
        for (m, live) in std::mem::take(&mut state.kept).into_iter().enumerate() {
            let mode = modes.get(m).copied().unwrap_or_default();
            if mode != CodeWindowMode::Default {
                self.code_mode.push((self.forms.len(), mode));
            }
            if let Some(r) = run {
                self.opened_by.push((self.forms.len(), r));
            }
            if let Some(Some(n)) = notifies.get(m) {
                let target = match &n.target {
                    CloseNotifyTarget::RunForm => run.map(CloseTarget::Form),
                    CloseNotifyTarget::FormFid(fid) => Some(CloseTarget::FormFid(fid.clone())),
                    CloseNotifyTarget::Module(_) => Some(CloseTarget::Module),
                };
                if let Some(target) = target {
                    self.close_notify
                        .push((self.forms.len(), target, n.clone()));
                }
            }
            let owner = match owners.get(m).copied().unwrap_or(FormOwner::Other) {
                FormOwner::Run => run.map_or(FormOwner::Other, FormOwner::Form),
                FormOwner::Kept(p) => FormOwner::Form(base + p),
                o => o,
            };
            let live = match self.session.take() {
                Some(s) => {
                    let (s, l) = document_complete_live(s, live, opts, state);
                    self.session = Some(s);
                    l
                }
                None => live,
            };
            self.adopted.push(Opened {
                index: self.forms.len(),
                shown: live.shown,
                failed: live.failed.clone(),
            });
            self.forms.push(Some(live));
            self.owners.push(owner);
        }
    }

    pub fn opened_by(&self, k: usize) -> Option<usize> {
        self.opened_by
            .iter()
            .find(|(f, _)| *f == k)
            .map(|(_, r)| *r)
    }

    pub fn lock_mode(&self, k: usize) -> Option<String> {
        self.forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.lock_mode().map(str::to_string))
    }

    pub fn opened_mode(&self, k: usize) -> CodeWindowMode {
        self.code_mode
            .iter()
            .find(|(f, _)| *f == k)
            .map_or(CodeWindowMode::Default, |(_, m)| *m)
    }

    pub fn opened_modal(&self, k: usize) -> bool {
        self.opened_mode(k) == CodeWindowMode::LockWholeInterface
    }

    pub fn owner(&self, k: usize) -> FormOwner {
        self.owners.get(k).copied().unwrap_or_default()
    }

    pub fn set_owner(&mut self, k: usize, owner: FormOwner) {
        if let Some(o) = self.owners.get_mut(k) {
            *o = owner;
        }
    }

    pub fn take_adopted(&mut self) -> Vec<Opened> {
        std::mem::take(&mut self.adopted)
    }

    pub fn select(
        &mut self,
        k: usize,
        item: &str,
        value: onec_client::Value,
    ) -> Result<(), String> {
        self.selecting = true;
        let r = self.change(k, item, &FieldChange::Value(value));
        self.selecting = false;
        r
    }

    pub fn quick_select(&mut self, k: usize, item: &str) -> Result<(), String> {
        self.with_live(k, |s, l| super::client::quick_select_live(s, l, item))
    }

    pub fn change(&mut self, k: usize, item: &str, change: &FieldChange) -> Result<(), String> {
        let radio = std::mem::take(&mut self.selecting);
        if (radio
            || matches!(
                change,
                FieldChange::Toggle | FieldChange::Text(_) | FieldChange::Clear
            ))
            && let Some(run) = self
                .forms
                .get_mut(k)
                .and_then(Option::as_mut)
                .map(|l| &mut l.run)
            && let Some((id, pages)) = run.changed_current(item)
        {
            if let FieldChange::Text(text) = change
                && let Some(path) = run.find_item(item).and_then(|i| i.data_path.clone())
                && matches!(
                    run.typed(&onec_client::Assign {
                        name: path,
                        input: onec_client::Input::Text(text.clone()),
                    }),
                    Ok((_, onec_client::Value::String(_)))
                )
            {
                run.set_typed_text(id, text);
            }
            let cur = run.current_mut();
            cur.item = Some(id);
            for (group, page) in pages {
                match cur.pages.iter_mut().find(|(g, _)| *g == group) {
                    Some(x) => x.1 = page,
                    None => cur.pages.push((group, page)),
                }
            }
        }
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let r = self.with_live(k, |s, l| change_live(s, l, item, change, &opts, &mut state));
        let left = std::mem::take(&mut state.text_left);
        self.state = state;
        self.mark_left(k, left);
        self.refused_read_only = None;
        if r.is_err()
            && let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run)
            && let Some(id) = run
                .snapshot()
                .item_states
                .iter()
                .find(|i| i.name == item && i.read_only)
                .map(|i| i.id)
            && run.current().item == Some(id)
        {
            self.refused_read_only = Some((k, id));
        }
        r
    }

    fn mark_left(&mut self, k: usize, left: bool) {
        self.left.retain(|x| *x != k);
        if left {
            self.left.push(k);
        }
    }

    pub fn text_left(&self, k: usize) -> bool {
        self.left.contains(&k)
    }

    pub fn pick(&mut self, k: usize, item: &str, text: &str, choice: &str) -> Result<(), String> {
        let folders = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| {
                l.run
                    .snapshot()
                    .item_states
                    .iter()
                    .find(|i| i.name == item)
                    .map(|i| i.choice_folders)
            })
            .unwrap_or(false);
        if !folders {
            self.change(k, item, &FieldChange::Text(text.to_string()))?;
        }
        let mut left = false;
        let r = self.with_live(k, |s, l| {
            super::client::pick_live(s, l, item, text, choice, &mut left)
        });
        self.mark_left(k, left);
        r
    }

    pub fn planner_command(&mut self, k: usize, item: &str, command: &str) -> Result<(), String> {
        let Some(command) = super::client::planner_command(command) else {
            return Err(format!(
                "the standard command {command} of a planner is not implemented in the replica"
            ));
        };
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let r = self.with_live(k, |s, l| {
            planner_live(s, l, item, command, &opts, &mut state)
        });
        self.state = state;
        r
    }

    pub fn page(&mut self, k: usize, page: &str) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let r = self.with_live(k, |s, l| page_live(s, l, page, &opts, &mut state));
        self.state = state;
        r
    }

    pub fn write(&mut self, k: usize, document: bool) -> Result<bool, String> {
        self.give_write_params(k, document, None);
        if self.before_write(k)? {
            return Ok(false);
        }
        let was_new = self.is_new_object(k);
        let params = self.state.write_params();
        self.with_live(k, |s, l| write_live(s, l, document, None, params))?;
        if self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .is_some_and(|l| l.run.current().item.is_some())
        {
            self.state.searched_into.clear();
        }
        let ok = !self.last_write_refused(k);
        if ok {
            self.after_write(k)?;
            self.refresh_lists_after_write(k, was_new);
        }
        Ok(ok)
    }

    fn give_write_params(&mut self, k: usize, document: bool, mode: Option<&'static str>) {
        let live = self.forms.get(k).and_then(Option::as_ref);
        let params = live.map(|l| write_params_of(l, document, mode));
        self.state.give_write_params(params);
    }

    fn after_write(&mut self, k: usize) -> Result<(), String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let r = self.with_live(k, |s, l| after_write_live(s, l, &opts, &mut state));
        self.state = state;
        r
    }

    fn before_write(&mut self, k: usize) -> Result<bool, String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let mut refused = false;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = before_write_live(s, l, &opts, &mut state);
            match r {
                Ok(c) => {
                    refused = c;
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r.map(|()| refused)
    }

    fn last_write_refused(&self, k: usize) -> bool {
        self.forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| {
                l.run
                    .view()
                    .calls
                    .iter()
                    .rev()
                    .find(|c| c.method == "controller::write")
                    .map(|c| super::client::write_refused(&c.outcome))
            })
            .unwrap_or(false)
    }

    pub fn write_document(&mut self, k: usize, mode: &'static str) -> Result<bool, String> {
        self.give_write_params(k, true, Some(mode));
        if self.before_write(k)? {
            return Ok(false);
        }
        let was_new = self.is_new_object(k);
        let params = self.state.write_params();
        self.with_live(k, |s, l| write_live(s, l, true, Some(mode), params))?;
        let ok = !self.last_write_refused(k);
        if ok {
            self.after_write(k)?;
            self.refresh_lists_after_write(k, was_new);
        }
        Ok(ok)
    }

    fn is_new_object(&self, k: usize) -> bool {
        let nil = onec_client::Uuid::from_bytes([0; 16]);
        self.forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.main_reference())
            .is_none_or(|r| r.uuid() == nil)
    }

    fn refresh_lists_after_write(&mut self, k: usize, was_new: bool) {
        let nil = onec_client::Uuid::from_bytes([0; 16]);
        let Some(written_ref) = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .and_then(|l| l.run.main_reference())
            .filter(|r| r.uuid() != nil)
        else {
            return;
        };
        let owner_form = match self.owner(k) {
            FormOwner::Form(o) => Some(o),
            _ => None,
        };
        let mut targets = Vec::new();
        for (j, slot) in self.forms.iter().enumerate() {
            if j == k {
                continue;
            }
            if let Some(l) = slot.as_ref() {
                for t in l.run.list_tables_of_type(written_ref.type_name()) {
                    targets.push((j, t));
                }
            }
        }
        for (j, table) in targets {
            let cur = self.forms.get(j).and_then(Option::as_ref).and_then(|l| {
                match l.run.current().table(table).and_then(|t| t.row.as_ref()) {
                    Some(onec_client::Value::Ref(r)) => Some(r.clone()),
                    _ => None,
                }
            });
            let reposition = owner_form == Some(j)
                || was_new
                || cur.as_ref().is_none_or(|r| r.uuid() == written_ref.uuid());
            let anchor = if reposition {
                written_ref.clone()
            } else {
                cur.unwrap_or_else(|| written_ref.clone())
            };
            let _ = self.with_live(j, |mut s, mut l| {
                let r = s
                    .form_list_refresh(&mut l.run, table, &anchor)
                    .map_err(|e| e.to_string());
                if r.is_ok() && reposition && l.run.list_has_ref(table, &written_ref) {
                    let t = l.run.current_mut().table_mut(table);
                    t.row = Some(onec_client::Value::Ref(written_ref.clone()));
                    t.group = None;
                }
                (s, l, r)
            });
        }
    }

    pub fn row(&mut self, k: usize, table: &str, action: RowAction) -> Result<(), String> {
        if let RowAction::Sort { asc } = action {
            let available = self
                .forms
                .get(k)
                .and_then(Option::as_ref)
                .is_none_or(|l| super::client::sort_available(&l.run, table));
            if !available {
                return Err(format!(
                    "the sort of {table}: the item is not available (no current row or column to sort by)"
                ));
            }
            self.end_row_edit(k, if asc { "SortListAsc" } else { "SortListDesc" })?;
            let still_editing = self.forms.get(k).and_then(Option::as_ref).is_some_and(|l| {
                l.run
                    .current()
                    .item
                    .and_then(|id| l.run.item(id))
                    .is_some_and(|it| {
                        it.tag == "table"
                            && l.run
                                .view()
                                .editing
                                .iter()
                                .any(|(t, c, _)| *t == it.name && !c.is_empty())
                    })
            });
            if still_editing {
                return Ok(());
            }
        }
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let choose = action == RowAction::Choose;
        state.keep_opened = choose;
        let r = self.with_live(k, |s, l| row_live(s, l, table, action, &opts, &mut state));
        state.keep_opened = false;
        if choose {
            self.adopt(&mut state, &opts, Some(k));
        }
        self.state = state;
        r
    }

    pub fn drop_files(&mut self, k: usize, table: &str) -> Result<(), String> {
        let super::client::FileDialogs::Chosen(paths) = self.opts.answers.files.clone() else {
            return Err("drop_files without files".into());
        };
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        let r = self.with_live(k, |s, l| drop_live(s, l, table, &paths, &opts, &mut state));
        self.state = state;
        r
    }

    pub fn choose_row(&mut self, k: usize, table: &str) -> Result<ListChosen, String> {
        let for_choice =
            !matches!(self.owner(k), FormOwner::Scenario) || self.for_choice.contains(&k);
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        let mut state = std::mem::take(&mut self.state);
        state.choice_by_field = matches!(self.owner(k), FormOwner::Item { .. })
            || self.close_notify.iter().any(|(f, _, _)| *f == k);
        let mut out = None;
        let r = self.with_live(k, |s, l| {
            list_choose_live(s, l, table, for_choice, &opts, &mut state, &mut out)
        });
        state.choice_by_field = false;
        self.state = state;
        r?;
        self.deliver_choice(k)?;
        Ok(out.unwrap_or(ListChosen::NotList))
    }

    pub fn deletion_mark(&mut self, k: usize) -> Result<(bool, String), String> {
        let mut out = None;
        self.with_live(k, |s, l| mark_now_live(s, l, &mut out))?;
        out.ok_or_else(|| "no deletion mark was read".to_string())
    }

    pub fn set_deletion_mark(&mut self, k: usize, new: bool) -> Result<(), String> {
        self.with_live(k, |s, l| set_mark_live(s, l, new))
    }

    pub fn post_list_document(&mut self, k: usize, post: bool) -> Result<(), String> {
        self.with_live(k, |s, l| post_list_live(s, l, post))
    }

    pub fn reread(&mut self, k: usize) -> Result<(), String> {
        self.with_live(k, reread_live)
    }

    pub fn table_rows(&self, k: usize, table: &str) -> Option<usize> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let item = run.find_item(table).filter(|i| i.tag == "table")?;
        if let Some(rows) = run.list_rows(item.id) {
            return Some(rows.len());
        }
        match run.value_of(item.data_path.as_deref()?)? {
            onec_client::Value::ValueList(l) => Some(l.items().len()),
            _ => None,
        }
    }

    fn note_view_mode(&mut self, k: usize, table: String, mode: onec_client::dlist::ListViewMode) {
        self.view_modes
            .retain(|(f, t, _)| !(*f == k && *t == table));
        self.view_modes.push((k, table, mode));
    }

    fn save_view_modes(&mut self, k: usize) {
        let modes: Vec<(String, onec_client::dlist::ListViewMode)> = self
            .view_modes
            .iter()
            .filter(|(f, _, _)| *f == k)
            .map(|(_, t, m)| (t.clone(), *m))
            .collect();
        self.view_modes.retain(|(f, _, _)| *f != k);
        if modes.is_empty() {
            return;
        }
        let Some(form_id) = self
            .forms
            .get(k)
            .and_then(Option::as_ref)
            .map(|l| l.run.view().form_id.clone())
        else {
            return;
        };
        if let Some(s) = self.session.as_mut() {
            for (table, mode) in modes {
                let _ = s.save_element_settings(&form_id, &table, mode);
            }
        }
    }

    fn remember_searches(&mut self, k: usize) {
        let Some(run) = self.forms.get(k).and_then(Option::as_ref).map(|l| &l.run) else {
            return;
        };
        let view = run.view();
        let form = view.names.join("|");
        let found: Vec<(String, String)> = view
            .searches
            .iter()
            .filter_map(|(t, title)| {
                run.items()
                    .iter()
                    .find(|i| i.id == *t)
                    .map(|i| (i.name.clone(), title.clone()))
            })
            .collect();
        for (table, title) in found {
            self.search_history
                .retain(|(f, t, _)| !(f == &form && t == &table));
            self.search_history.push((form.clone(), table, title));
        }
    }

    pub fn view(&self, k: usize) -> Option<FormView> {
        let is_v85 = self
            .session
            .as_ref()
            .is_some_and(onec_client::Session::is_interface_85);
        self.forms.get(k)?.as_ref().map(|l| {
            let mut v = l.run.snapshot_with(&l.pending);
            v.modified = l.modified;
            if l.modified && !is_v85 {
                v.title = v.title.map(|t| format!("{t} *"));
            }
            for (f, table, title) in &self.search_history {
                if *f != v.names.join("|") {
                    continue;
                }
                let Some(id) = v
                    .item_states
                    .iter()
                    .find(|i| &i.name == table)
                    .map(|i| i.id)
                else {
                    continue;
                };
                if !v.searches.iter().any(|(t, _)| *t == id) {
                    v.searches.push((id, title.clone()));
                }
            }
            v
        })
    }

    pub fn close_by_user(&mut self, k: usize, all: bool) -> Result<bool, String> {
        self.close_by_user_with(k, all, CloseResult::Undefined)
    }

    pub fn cancel_by_user(&mut self, k: usize) -> Result<bool, String> {
        let result = match platform_catalog::catalog().find_type("КодВозвратаДиалога")
        {
            Some(t) => CloseResult::SystemEnum(t, "Отмена"),
            None => CloseResult::Unsupported("КодВозвратаДиалога".into()),
        };
        self.close_by_user_with(k, false, result)
    }

    fn close_by_user_with(
        &mut self,
        k: usize,
        all: bool,
        result: CloseResult,
    ) -> Result<bool, String> {
        let opts = ClientOptions {
            answers: self.opts.answers.clone(),
            in_form: Vec::new(),
            selections: Vec::new(),
            idle: self.opts.idle.clone(),
            coverage: self.opts.coverage.clone(),
            observe: true,
            start: self.opts.start,
            connection: self.opts.connection.clone(),
            documents: false,
        };
        self.save_view_modes(k);
        let mut state = std::mem::take(&mut self.state);
        let mut closed = false;
        let r = self.with_live(k, |s, l| {
            let (s, l, r) = close_live(s, l, all, &opts, &mut state);
            match r {
                Ok(c) => {
                    closed = c;
                    (s, l, Ok(()))
                }
                Err(e) => (s, l, Err(e)),
            }
        });
        self.state = state;
        r?;
        if closed {
            self.report_save_on_close(k)?;
            self.notify_closed(k, result, false)?;
        }
        Ok(closed)
    }

    pub fn close(&mut self, k: usize) {
        self.save_view_modes(k);
        self.left.retain(|x| *x != k);
        let Some(mut live) = self.forms.get_mut(k).and_then(Option::take) else {
            return;
        };
        let fid = live.run.instance_id().to_string();
        self.remove_form_idle(&fid);
        let mut runs = std::mem::take(&mut self.deferred);
        if self.has_close_notify_for(k, &fid) {
            live.shown = false;
            self.closed_owners.insert(k, live);
        } else {
            runs.push(super::client::run_for_close(live.run, &live.pending));
        }
        if let (false, Some(s)) = (runs.is_empty(), self.session.as_mut()) {
            let _ = s.forms_close_deferring(runs);
        }
    }
}

impl Drop for LiveForms {
    fn drop(&mut self) {
        let mut runs = std::mem::take(&mut self.deferred);
        runs.extend(
            self.closed_owners
                .drain()
                .map(|(_, l)| super::client::run_for_close(l.run, &l.pending)),
        );
        if let (false, Some(s)) = (runs.is_empty(), self.session.as_mut()) {
            let _ = s.forms_close_at_once(runs);
        }
    }
}

fn report_storage_target(
    run: &onec_client::FormRun,
    command: &str,
) -> Result<PlatformTarget, String> {
    use onec_client::Value;
    let (prop, settings, load) = match command {
        REPORT_SAVE_SETTINGS => (8, true, false),
        REPORT_LOAD_SETTINGS => (9, true, true),
        REPORT_SAVE_VARIANT => (10, false, false),
        _ => (11, false, true),
    };
    let text = |id: u32| match run.main_add_prop(id) {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let form = text(prop).ok_or_else(|| {
        format!("the report form gives no form of its settings or variants (property {prop})")
    })?;
    let object = text(12).ok_or("the report form gives no key of its report (property 12)")?;
    let variant = text(13);
    let val = |v: Option<&Value>| -> Result<String, String> {
        match v {
            None | Some(Value::Undefined | Value::Null) => Ok("<val xsi:nil=\"true\"/>".into()),
            Some(v) => onec_client::xml::value_element("val", v).map_err(|e| e.to_string()),
        }
    };
    let prm = |name: &str, v: String| format!("<prm><name>{name}</name>{v}</prm>");
    let (key, current) = if settings {
        let variant = variant.ok_or("the report form gives no key of its variant (property 13)")?;
        (
            format!("{object}/{variant}"),
            run.main_add_prop(15).cloned(),
        )
    } else {
        (object, variant.map(Value::String))
    };
    let mut raw = vec![
        prm("КлючОбъекта", val(Some(&Value::String(key)))?),
        prm("КлючТекущихНастроек", val(current.as_ref())?),
    ];
    if load {
        let standard = if settings {
            None
        } else {
            run.main_add_prop(17).cloned()
        };
        raw.push(prm("СтандартныеНастройки", val(standard.as_ref())?));
    }
    Ok(PlatformTarget {
        target: form,
        params: Vec::new(),
        raw,
        modal: true,
        source_table: None,
    })
}

fn command_bar_of(items: &[onec_client::FormItem], item: &str) -> Option<i64> {
    let button = items.iter().find(|i| i.name == item && i.tag == "button")?;
    let mut up = button.parent;
    for _ in 0..=items.len() {
        let p = items.iter().find(|i| Some(i.id) == up)?;
        if p.tag == "autoCommandBar" && p.parent.is_none() {
            return Some(p.id);
        }
        up = p.parent;
    }
    None
}

fn target_list_table(run: &onec_client::FormRun, explicit: Option<i64>) -> Result<i64, String> {
    if let Some(t) = explicit
        && run.list_rows(t).is_some()
    {
        return Ok(t);
    }
    run.current()
        .item
        .filter(|t| run.item(*t).is_some_and(|i| i.tag == "table") && run.list_rows(*t).is_some())
        .or_else(|| {
            run.items()
                .iter()
                .find(|i| i.tag == "table" && run.list_rows(i.id).is_some())
                .map(|i| i.id)
        })
        .ok_or_else(|| "the form has no dynamic list table".to_string())
}

fn list_level_up(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    explicit: Option<i64>,
) -> Result<(), String> {
    let table = target_list_table(run, explicit)?;
    let Some(left_group) = run.list_up(table) else {
        return Ok(());
    };
    let has_saved_rows = run
        .list_rows(table)
        .is_some_and(|rows| rows.iter().any(|r| !r.up));
    if !has_saved_rows {
        session
            .form_list_refresh(run, table, &left_group)
            .map_err(|e| e.to_string())?;
    }
    run.current_mut().table_mut(table).row = Some(onec_client::Value::Ref(left_group));
    Ok(())
}

fn list_view_mode(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    explicit: Option<i64>,
    mode: onec_client::dlist::ListViewMode,
) -> Result<(), String> {
    let table = target_list_table(run, explicit)?;
    let parent = run.list_parent(table);
    let was_tree_root = matches!(
        run.current().table(table).and_then(|c| c.row.as_ref()),
        Some(onec_client::Value::Undefined)
    );
    let cur = run
        .current()
        .table(table)
        .and_then(|c| match c.row.as_ref() {
            Some(onec_client::Value::Ref(r)) => Some(r.clone()),
            _ => None,
        });
    let anchor = match cur.clone() {
        Some(r) => r,
        None => {
            let ty = run
                .list_any_ref_type(table)
                .ok_or("cannot determine reference type of the dynamic list")?;
            onec_client::Ref::new(ty, onec_client::Uuid::from_bytes([0; 16]))
                .map_err(|e| e.to_string())?
        }
    };
    let check_cp = if mode == onec_client::dlist::ListViewMode::List {
        parent
    } else {
        None
    };
    session
        .form_list_view_mode(run, table, mode, &anchor, check_cp)
        .map_err(|e| e.to_string())?;
    run.set_list_view_checked(mode);
    let kept = cur.as_ref().is_some_and(|r| run.list_has_ref(table, r));
    if !kept {
        if was_tree_root && mode == onec_client::dlist::ListViewMode::List {
            run.current_mut().table_mut(table).row = None;
        } else {
            let first_ref = run.list_rows(table).and_then(|rows| {
                rows.into_iter().find_map(|r| match r.key {
                    Some(onec_client::Value::Ref(k)) => Some(k),
                    _ => None,
                })
            });
            run.current_mut().table_mut(table).row = first_ref.map(onec_client::Value::Ref);
        }
    }
    Ok(())
}

fn list_search_record(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    table: i64,
    key: onec_client::dlist::RecordKey,
) -> Result<(), String> {
    use onec_client::dlist::{Position, Search};
    let column = run
        .current()
        .table(table)
        .and_then(|c| c.column.clone())
        .or_else(|| {
            run.items()
                .iter()
                .find(|i| {
                    i.parent == Some(table) && i.tag == "field" && i.visible && i.data_path.is_some()
                })
                .map(|i| i.name.clone())
        })
        .ok_or("the search by the current value without a column activated: not implemented (not observed)")?;
    let path = run
        .find_item(&column)
        .and_then(|i| i.data_path.clone())
        .ok_or_else(|| format!("the column {column} shows no field of the list"))?;
    let field = path.rsplit('.').next().unwrap_or(&path).to_uppercase();
    let cells = run.record_cells(table, &key).ok_or(
        "the search by the current value: the current record is not in the portion of the list",
    )?;
    let cell = cells
        .iter()
        .find(|c| c.en.to_uppercase() == field || c.ru.to_uppercase() == field)
        .ok_or_else(|| format!("the search by the current value: no field {field} in the row"))?;
    let value = cell
        .value
        .clone()
        .ok_or("the search by the current value: an empty value (not observed)")?;
    empty_search_value(&value)?;
    let raw_text = search_text(cell, &value)?;
    let en = cell.en.clone();
    if run.find_item(&column).is_some_and(|i| i.title.is_none()) {
        session.form_layout(run);
    }
    let column_title = run
        .find_item(&column)
        .and_then(|i| {
            i.title.clone().or_else(|| {
                run.view()
                    .layout
                    .as_ref()
                    .and_then(|l| l.titles.get(&i.name).cloned())
            })
        })
        .unwrap_or_else(|| column.clone());
    let position = Position::Search(Box::new(Search {
        at: None,
        parent: None,
        path: en.clone(),
        value,
        type_value: None,
        record: Some(key),
    }));
    session
        .form_list_search(run, table, position)
        .map_err(|e| e.to_string())?;
    let view = run.view_mut();
    view.searches.retain(|(t, _)| *t != table);
    view.searches.push((
        table,
        format!("{column_title} - {}", search_history_text(raw_text)),
    ));
    if !view.searching.contains(&table) {
        view.searching.push(table);
    }
    Ok(())
}

fn list_order_live(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    table: &str,
    title: &str,
) -> Result<(), String> {
    session.form_items(run).map_err(|e| e.to_string())?;
    let tbl = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .cloned()
        .ok_or_else(|| format!("{table}: no table"))?;
    let under = |run: &onec_client::FormRun, it: &onec_client::FormItem| {
        let mut up = it.parent;
        while let Some(id) = up {
            if id == tbl.id {
                return true;
            }
            up = run.item(id).and_then(|p| p.parent);
        }
        false
    };
    if run
        .items()
        .iter()
        .any(|i| i.tag == "field" && under(run, i) && i.title.is_none())
    {
        session.form_layout(run);
    }
    let layout = run.view().layout.as_ref();
    let want = title.to_lowercase();
    let column = run
        .items()
        .iter()
        .filter(|i| i.tag == "field" && under(run, i))
        .find(|i| {
            i.title
                .clone()
                .or_else(|| layout.and_then(|l| l.titles.get(&i.name).cloned()))
                .is_some_and(|t| t.to_lowercase() == want)
        })
        .cloned()
        .ok_or_else(|| format!("{table}: no column titled {title}"))?;
    let prefix = format!("{}.", tbl.data_path.as_deref().unwrap_or_default());
    let step = column
        .data_path
        .as_deref()
        .and_then(|p| p.strip_prefix(prefix.as_str()))
        .filter(|f| !f.is_empty() && !f.contains('.'))
        .ok_or_else(|| {
            format!(
                "{table}: the order by the column {title} of the path {:?} is not implemented in the replica",
                column.data_path
            )
        })?
        .to_lowercase();
    session
        .form_list_order(run, table, &column.name, &step)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn list_level_down_hier(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    table: &str,
) -> Result<(), String> {
    let tid = run
        .find_item(table)
        .filter(|i| i.tag == "table")
        .map(|i| i.id)
        .ok_or_else(|| format!("{table}: no table"))?;
    let rows = run.list_rows(tid).unwrap_or_default();
    let group = match run.current().table(tid).and_then(|t| t.row.clone()) {
        Some(onec_client::Value::Ref(r)) => {
            match rows
                .iter()
                .find(|x| matches!(&x.key, Some(onec_client::Value::Ref(k)) if *k == r))
            {
                Some(row) if row.folder && !row.up => r,
                _ => return Ok(()),
            }
        }
        _ => match rows
            .iter()
            .find(|x| x.folder && !x.up)
            .and_then(|x| x.key.clone())
        {
            Some(onec_client::Value::Ref(r)) => r,
            _ => return Ok(()),
        },
    };
    let level = run.list_level(tid);
    let choice = run.table_choice_mode(tid);
    session
        .form_list_enter(run, tid, &group, level, choice)
        .map_err(|e| e.to_string())?;
    let first = run
        .list_rows(tid)
        .and_then(|rows| rows.into_iter().find(|r| !r.up))
        .and_then(|r| r.key);
    let current = match first {
        Some(onec_client::Value::Ref(f)) => f,
        _ => group,
    };
    let t = run.current_mut().table_mut(tid);
    t.row = Some(onec_client::Value::Ref(current));
    t.record = None;
    t.group = None;
    Ok(())
}

fn tree_root_ref(run: &onec_client::FormRun, table: &str) -> Option<onec_client::Ref> {
    let tid = run.find_item(table).filter(|i| i.tag == "table")?.id;
    if run.current().table(tid)?.row != Some(onec_client::Value::Undefined)
        || run.tree_root(tid).is_none()
    {
        return None;
    }
    let catalog = run.view().names.iter().find_map(|n| {
        n.strip_prefix("Catalog.")
            .or_else(|| n.strip_prefix("Справочник."))
            .and_then(|r| r.split('.').next())
    })?;
    onec_client::Ref::new(
        onec_client::value::TypeName::config(&format!("CatalogRef.{catalog}")),
        onec_client::value::Uuid::from_bytes([0; 16]),
    )
    .ok()
}

fn search_text(
    cell: &onec_client::formcall::RowCell,
    value: &onec_client::Value,
) -> Result<String, String> {
    Ok(match value {
        onec_client::Value::String(s) => s.clone(),
        onec_client::Value::Ref(_) => cell.text.clone().ok_or_else(|| {
            format!(
                "the search by the current value: the presentation of the value of {} is not known",
                cell.en
            )
        })?,
        onec_client::Value::Number(d) => d.to_string(),
        onec_client::Value::Bool(b) => if *b { "Да" } else { "Нет" }.to_string(),
        onec_client::Value::Date(d) => {
            let iso = d.to_string();
            match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
                (Some(y), Some(m), Some(day)) => format!("{day}.{m}.{y} 0:00:00"),
                _ => iso,
            }
        }
        onec_client::Value::EnumRef(e) => cell.text.clone().unwrap_or_else(|| e.name().to_string()),
        _ => {
            return Err(format!(
                "the search by the current value of {}: a value of that type not implemented (not observed)",
                cell.en
            ));
        }
    })
}

fn standard_settings_read(
    table: &str,
    current: Option<(
        Option<onec_client::Value>,
        Option<onec_client::dlist::RecordKey>,
    )>,
) -> Result<Option<Result<onec_client::Ref, onec_client::dlist::RecordKey>>, String> {
    Ok(match current {
        Some((Some(onec_client::Value::Ref(r)), _)) => Some(Ok(r)),
        Some((None, Some(key))) => Some(Err(key)),
        Some((Some(onec_client::Value::Undefined), _)) => None,
        Some((Some(_), _)) => {
            return Err(format!(
                "«Установить стандартные настройки» of the list {table} whose current row is no reference \
                 is not implemented (not observed)"
            ));
        }
        _ => None,
    })
}

fn empty_search_value(value: &onec_client::Value) -> Result<(), String> {
    let empty = match value {
        onec_client::Value::String(s) => s.is_empty(),
        onec_client::Value::Ref(r) => r.is_empty(),
        _ => false,
    };
    if empty {
        return Err(
            "the search by the current value of an empty value: the item is not available".into(),
        );
    }
    Ok(())
}

fn search_history_text(raw: String) -> String {
    if raw.chars().count() > 20 {
        format!("{}…", raw.chars().take(20).collect::<String>())
    } else {
        raw
    }
}

fn list_search(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    cancel: bool,
) -> Result<(), String> {
    use onec_client::dlist::{Position, Search};
    let table = target_list_table(run, None).map_err(|_| {
        "the search by the current value: the current item of the form is no dynamic list"
            .to_string()
    })?;
    let at = match run.current().table(table).and_then(|c| c.row.clone()) {
        Some(onec_client::Value::Ref(r)) => r,
        None if !cancel => {
            if let Some(key) = run.current().table(table).and_then(|c| c.record.clone()) {
                return list_search_record(session, run, table, key);
            }
            return Err(
                "the search by the current value: the list has no current row of a reference"
                    .into(),
            );
        }
        _ => {
            return Err(
                "the search by the current value: the list has no current row of a reference"
                    .into(),
            );
        }
    };
    let kind = at.type_name().local().to_string();
    let parent = if kind.starts_with("DocumentRef.") {
        None
    } else {
        run.list_parent(table)
    };
    if cancel && !run.view().searching.contains(&table) {
        return Err(
            "the cancel of the search of a list not searched: the item is not available".into(),
        );
    }
    if cancel {
        if let Some(group) = parent {
            session
                .form_list_search(run, table, Position::Current(at))
                .map_err(|e| e.to_string())?;
            session
                .form_list_search(run, table, Position::GroupAround(group))
                .map_err(|e| e.to_string())?;
        } else if !kind.starts_with("DocumentRef.") {
            session
                .form_list_search(run, table, Position::Current(at))
                .map_err(|e| e.to_string())?;
        } else {
            session
                .form_list_search(run, table, Position::CancelFlat(at))
                .map_err(|e| e.to_string())?;
        }
        run.view_mut().searching.retain(|t| *t != table);
        return Ok(());
    }
    let column = run
        .current()
        .table(table)
        .and_then(|c| c.column.clone())
        .or_else(|| {
            run.items()
                .iter()
                .find(|i| {
                    i.parent == Some(table)
                        && i.tag == "field"
                        && i.visible
                        && i.data_path.is_some()
                })
                .map(|i| i.name.clone())
        })
        .ok_or("the search by the current value without a column activated: not implemented (not observed)")?;
    let path = run
        .find_item(&column)
        .and_then(|i| i.data_path.clone())
        .ok_or_else(|| format!("the column {column} shows no field of the list"))?;
    let field = path.rsplit('.').next().unwrap_or(&path).to_uppercase();
    let cells = run
        .row_cells(table, &onec_client::Value::Ref(at.clone()))
        .ok_or(
            "the search by the current value: the current row is not in the portion of the list",
        )?;
    let cell = cells
        .iter()
        .find(|c| c.en.to_uppercase() == field || c.ru.to_uppercase() == field)
        .ok_or_else(|| format!("the search by the current value: no field {field} in the row"))?;
    let (value, type_value, raw_text) = if cell.en == "Type" {
        let ty = at.type_name().clone();
        let t = cell.text.clone().unwrap_or_else(|| ty.local().to_string());
        (onec_client::Value::Undefined, Some(ty), t)
    } else {
        let value = cell.value.clone().ok_or_else(|| {
            format!(
                "the search by the current value: the value of {} is not read",
                cell.en
            )
        })?;
        empty_search_value(&value)?;
        let t = search_text(cell, &value)?;
        (value, None, t)
    };
    if run.find_item(&column).is_some_and(|i| i.title.is_none()) {
        session.form_layout(run);
    }
    let column_title = run
        .find_item(&column)
        .and_then(|i| {
            i.title.clone().or_else(|| {
                run.view()
                    .layout
                    .as_ref()
                    .and_then(|l| l.titles.get(&i.name).cloned())
            })
        })
        .unwrap_or_else(|| column.clone());
    let text = if type_value.is_none() {
        search_history_text(raw_text)
    } else {
        raw_text
    };
    let position = Position::Search(Box::new(Search {
        at: Some(at),
        parent,
        path: cell.en.clone(),
        value,
        type_value,
        record: None,
    }));
    session
        .form_list_search(run, table, position)
        .map_err(|e| e.to_string())?;
    let view = run.view_mut();
    view.searches.retain(|(t, _)| *t != table);
    view.searches
        .push((table, format!("{column_title} - {text}")));
    if !view.searching.contains(&table) {
        view.searching.push(table);
    }
    Ok(())
}

struct FindFill {
    pattern: onec_client::Value,
    compare: i64,
    index: usize,
    compare_open: bool,
    hierarchy: bool,
    current_group: Option<String>,
    hide_current_group: bool,
}

fn output_form_options(
    is_dlist: bool,
    is_tree: bool,
    single_row: bool,
    repres: Option<&str>,
    searching: bool,
    grouped: bool,
    has_pfni: bool,
) -> (bool, bool) {
    let show_only_selected = !single_row;
    let show_with_children = if is_dlist {
        !searching && (grouped || (has_pfni && repres != Some("List")))
    } else if is_tree {
        repres != Some("List")
    } else {
        false
    };
    (show_only_selected, show_with_children)
}

fn table_is_tree(run: &onec_client::FormRun, tbl: &onec_client::FormItem) -> bool {
    if let Some(path) = tbl.data_path.as_deref()
        && let Some(c) = run.collection_named(path)
    {
        return run.coll_is_tree(c);
    }
    tbl.tdp_types.iter().any(|t| {
        matches!(
            t.rsplit(':').next().unwrap_or(t),
            "FormDataTree" | "ValueTree"
        )
    })
}

fn table_is_value_list(run: &onec_client::FormRun, tbl: &onec_client::FormItem) -> bool {
    if let Some(path) = tbl.data_path.as_deref()
        && matches!(run.value_of(path), Some(onec_client::Value::ValueList(_)))
    {
        return true;
    }
    tbl.tdp_types.iter().any(|t| {
        matches!(
            t.rsplit(':').next().unwrap_or(t),
            "ValueListType" | "ValueList"
        )
    })
}

fn date_beg_of_day(d: onec_client::Date) -> onec_client::Date {
    let iso = d.to_string();
    let n = |r: std::ops::Range<usize>| iso.get(r).and_then(|t| t.parse::<u32>().ok());
    match (n(0..4), n(5..7), n(8..10)) {
        (Some(y), Some(m), Some(day)) => onec_client::Date::new(y, m, day, 0, 0, 0).unwrap_or(d),
        _ => d,
    }
}

fn is_undef_or_null_type(ty: &str) -> bool {
    matches!(
        ty.rsplit(':').next().unwrap_or(ty),
        "Undefined" | "Null" | "nil"
    )
}

fn is_ref_type_name(ty: &str) -> bool {
    ty.starts_with("cfg:") && ty.contains("Ref.") && !ty.starts_with("cfg:EnumRef.")
}

fn table_visible_fields(run: &onec_client::FormRun, tid: i64) -> Vec<&onec_client::FormItem> {
    let items = run.items();
    let under_table = |mut parent: Option<i64>| -> bool {
        while let Some(pid) = parent {
            if pid == tid {
                return true;
            }
            let Some(p) = items.iter().find(|i| i.id == pid) else {
                return false;
            };
            if p.tag != "group" || !p.visible {
                return false;
            }
            parent = p.parent;
        }
        false
    };
    items
        .iter()
        .filter(|i| i.tag == "field" && i.visible && i.data_path.is_some() && under_table(i.parent))
        .collect()
}

fn fill_find_dlist(
    run: &onec_client::FormRun,
    session: Option<&Session>,
    tid: i64,
) -> Result<FindFill, String> {
    let fields: Vec<&onec_client::FormItem> = run
        .items()
        .iter()
        .filter(|i| i.parent == Some(tid) && i.tag == "field" && i.data_path.is_some())
        .collect();
    let current = run.current().table(tid).cloned();
    let column = current
        .as_ref()
        .and_then(|c| c.column.clone())
        .or_else(|| fields.iter().find(|f| f.visible).map(|f| f.name.clone()))
        .ok_or("the list has no column")?;
    let index = fields.iter().position(|f| f.name == column).unwrap_or(0);
    let col_item = run.find_item(&column);
    let path = col_item
        .and_then(|i| i.data_path.clone())
        .unwrap_or_default();
    let field = path.rsplit('.').next().unwrap_or(&path).to_string();
    let is_group_row = current.as_ref().is_some_and(|c| {
        c.row
            .as_ref()
            .is_some_and(|r| run.list_row_is_group(tid, r))
    });
    let cells = if is_group_row {
        None
    } else {
        current.as_ref().and_then(|c| match (&c.row, &c.record) {
            (Some(onec_client::Value::Undefined), _) => None,
            (Some(r), _) => run.row_cells(tid, r),
            (None, Some(k)) => run.record_cells(tid, k),
            _ => None,
        })
    };
    let cell = cells.as_ref().and_then(|cs| {
        cs.iter()
            .find(|c| {
                bsl_prim::fold_name(&c.en) == bsl_prim::fold_name(&field)
                    || bsl_prim::fold_name(&c.ru) == bsl_prim::fold_name(&field)
            })
            .cloned()
    });
    let col_tdp = col_item.map_or(&[][..], |i| i.tdp_types.as_slice());
    let tdp_single = match col_tdp {
        [one] => Some(one.as_str()),
        _ => None,
    };
    let ty = run
        .list_field_type(tid, &field)
        .or_else(|| match tdp_single? {
            "xs:dateTime" | "xs:date" => Some(onec_client::dlist::FieldType::Date),
            "xs:decimal" => Some(onec_client::dlist::FieldType::Number),
            "xs:boolean" => Some(onec_client::dlist::FieldType::Bool),
            "xs:string" => Some(onec_client::dlist::FieldType::String),
            other => Some(onec_client::dlist::FieldType::Other(other.to_string())),
        });
    let cell_type_name = cell.as_ref().and_then(|c| match &c.type_info {
        Some(onec_client::dlist::CellTypeInfo::Type(t)) => Some(t),
        _ => None,
    });
    let typed = tdp_single == Some("v8:Type") || cell_type_name.is_some();
    let empty_of = |ty: &Option<onec_client::dlist::FieldType>| match ty {
        Some(onec_client::dlist::FieldType::Date) => onec_client::Date::new(1, 1, 1, 0, 0, 0)
            .map_or(onec_client::Value::Undefined, onec_client::Value::Date),
        Some(onec_client::dlist::FieldType::Number) => {
            onec_client::Value::Number(onec_client::Decimal::from_i64(0))
        }
        Some(onec_client::dlist::FieldType::Bool) => onec_client::Value::Bool(false),
        _ => onec_client::Value::String(String::new()),
    };
    let pattern = if let Some(type_name) = cell_type_name {
        let pres = session
            .and_then(|s| s.cached_type_clsid(type_name.local()))
            .and_then(|clsid| run.list_dlp_doc_presentation(tid, &clsid))
            .or_else(|| cell.as_ref().and_then(|c| c.text.clone()))
            .unwrap_or_default();
        onec_client::Value::String(pres)
    } else {
        match cell.as_ref().and_then(|c| c.value.clone()) {
            Some(onec_client::Value::Date(d)) => onec_client::Value::Date(date_beg_of_day(d)),
            Some(v) => v,
            None => empty_of(&ty),
        }
    };
    let is_string_pattern = !typed
        && match cell.as_ref().and_then(|c| c.value.as_ref()) {
            Some(v) => matches!(v, onec_client::Value::String(_)),
            None => matches!(ty, Some(onec_client::dlist::FieldType::String)),
        };
    let is_ref_pattern = !typed
        && match cell.as_ref().and_then(|c| c.value.as_ref()) {
            Some(v) => matches!(v, onec_client::Value::Ref(_)),
            None => {
                matches!(ty, Some(onec_client::dlist::FieldType::Ref(_)))
                    || tdp_single.is_some_and(is_ref_type_name)
            }
        };
    let compare_open = !typed
        && (is_string_pattern
            || is_ref_pattern
            || (cell.is_some() && matches!(ty, Some(onec_client::dlist::FieldType::Other(_)))));
    let hierarchy = run.list_dlp_attr(tid, "pfni").is_some()
        && !run.list_has_grouping(tid)
        && (run.list_is_tree(tid)
            || run.item(tid).and_then(|t| t.representation.as_deref()) != Some("List"));
    let at_root = run.list_parent(tid).is_none();
    Ok(FindFill {
        pattern,
        compare: if is_string_pattern { 1 } else { 2 },
        index,
        compare_open,
        hierarchy,
        current_group: (hierarchy && at_root).then(|| "Корневая группа".into()),
        hide_current_group: false,
    })
}

fn table_find_pattern_and_compare(
    cell: Option<onec_client::Value>,
    tdp: &[String],
) -> (onec_client::Value, i64, bool) {
    let single = match tdp {
        [one] => Some(one.as_str()),
        _ => None,
    };
    let pattern = match cell {
        Some(onec_client::Value::Date(d)) => onec_client::Value::Date(date_beg_of_day(d)),
        Some(v) if !matches!(v, onec_client::Value::Undefined) => v,
        _ => match single {
            Some("xs:decimal") => onec_client::Value::Number(onec_client::Decimal::from_i64(0)),
            Some("xs:boolean") => onec_client::Value::Bool(false),
            Some("xs:dateTime" | "xs:date") => onec_client::Date::new(1, 1, 1, 0, 0, 0)
                .map_or(onec_client::Value::Undefined, onec_client::Value::Date),
            Some("xs:string") => onec_client::Value::String(String::new()),
            Some(_) => onec_client::Value::String(String::new()),
            None => onec_client::Value::Undefined,
        },
    };
    let is_string = match &pattern {
        onec_client::Value::String(_) => single.is_none() || single == Some("xs:string"),
        _ => false,
    };
    let is_ref = match &pattern {
        onec_client::Value::Ref(_) => true,
        onec_client::Value::String(_) => single.is_some_and(is_ref_type_name),
        _ => false,
    };
    let compare = if is_string { 1 } else { 2 };
    let compare_open = is_string || is_ref;
    (pattern, compare, compare_open)
}

fn field_matches_name(f: &onec_client::FormField, name: &str) -> bool {
    let want = bsl_prim::fold_name(name);
    f.name
        .as_deref()
        .is_some_and(|n| bsl_prim::fold_name(n) == want)
        || f.name_ru
            .as_deref()
            .is_some_and(|n| bsl_prim::fold_name(n) == want)
}

fn fill_find_table(run: &onec_client::FormRun, tid: i64) -> Result<FindFill, String> {
    let tbl = run.item(tid).ok_or("no table")?;
    let is_tree = table_is_tree(run, tbl);
    let is_value_list = !is_tree && table_is_value_list(run, tbl);
    let coll = tbl
        .data_path
        .as_deref()
        .and_then(|p| run.collection_named(p));
    let coll_cols = coll.map(|c| run.coll_columns(c)).unwrap_or_default();

    let visible = table_visible_fields(run, tid);
    let mut available: Vec<(&onec_client::FormItem, String, Vec<String>)> = Vec::new();
    for col in visible {
        let path = col.data_path.as_deref().unwrap_or("");
        let field = path.rsplit('.').next().unwrap_or(path).to_string();
        let mut tdp = col.tdp_types.clone();
        if tdp.is_empty()
            && let Some(cf) = coll_cols.iter().find(|f| field_matches_name(f, &field))
        {
            tdp = cf.ty.ids.clone();
        }
        if !is_tree && !is_value_list {
            tdp.retain(|t| !is_undef_or_null_type(t));
            if tdp.is_empty() {
                continue;
            }
        } else if is_tree {
            if tdp.is_empty() {
                continue;
            }
        } else {
            let is_val_col =
                bsl_prim::fold_name(&field) == "value" || bsl_prim::fold_name(&field) == "значение";
            if tdp.is_empty() && !is_val_col {
                continue;
            }
        }
        available.push((col, field, tdp));
    }

    let current = run.current().table(tid).cloned();
    let matched_idx = current
        .as_ref()
        .and_then(|c| c.column.as_deref())
        .and_then(|col_name| {
            available.iter().rposition(|(c, _, _)| {
                bsl_prim::fold_name(&c.name) == bsl_prim::fold_name(col_name)
            })
        });
    let index = matched_idx.unwrap_or(0);
    let cell = if let Some(idx) = matched_idx
        && let Some((_, field, _)) = available.get(idx)
        && let Some(row_val) = current.as_ref().and_then(|c| c.row.as_ref())
        && let onec_client::Value::Number(row_num) = row_val
        && let Ok(row_id) = row_num.to_string().parse::<i64>()
    {
        if let Some(c) = coll {
            coll_cols
                .iter()
                .position(|f| field_matches_name(f, field))
                .and_then(|ci| run.coll_cell(c, row_id, ci).ok())
                .and_then(|cell| match cell {
                    onec_client::Cell::Value(v) => Some(v),
                    onec_client::Cell::Raw(_) => None,
                })
        } else if is_value_list {
            tbl.data_path
                .as_deref()
                .and_then(|p| run.value_of(p))
                .and_then(|v| match v {
                    onec_client::Value::ValueList(vl) => {
                        let item = usize::try_from(row_id)
                            .ok()
                            .and_then(|i| vl.items().get(i))?;
                        match bsl_prim::fold_name(field).as_str() {
                            "value" | "значение" => Some(item.value.clone()),
                            "presentation" | "представление" => {
                                Some(onec_client::Value::String(item.presentation.clone()))
                            }
                            "check" | "пометка" => {
                                Some(onec_client::Value::Bool(item.check))
                            }
                            _ => None,
                        }
                    }
                    _ => None,
                })
        } else {
            None
        }
    } else {
        None
    };

    let tdp = available
        .get(index)
        .map_or(&[][..], |(_, _, tdp)| tdp.as_slice());
    let (pattern, compare, compare_open) = table_find_pattern_and_compare(cell, tdp);
    let hierarchy = is_tree && tbl.representation.as_deref() != Some("List");
    Ok(FindFill {
        pattern,
        compare,
        index,
        compare_open,
        hierarchy,
        current_group: hierarchy.then(|| " ".into()),
        hide_current_group: hierarchy,
    })
}

const LOCKING_STANDARD_COMMANDS: &[&str] = &[
    "Write",
    "WriteAndClose",
    "Post",
    "PostAndClose",
    "UndoPosting",
    "SetDeletionMark",
    "Delete",
    "Copy",
    "Create",
    "CreateByParameter",
    "CreateFolder",
    "MoveItem",
];
