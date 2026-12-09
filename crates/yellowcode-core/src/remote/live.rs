use onec_client::{FormTarget, FormView, Session, SessionError};

use super::client::{
    ClientOptions, ClientState, Coverage, Live, StartMode, change_live, close_live,
    command_link_live, command_live, document_complete_live, drop_live, global_search_live,
    html_click_live, list_choose_live, mark_now_live, notify_live, object_command_live, open_live,
    page_live, planner_live, post_list_live, reread_live, row_live, set_mark_live,
    start_choice_live, start_live, write_live,
};
use super::client::{CloseNotify, CloseResult, NotifyCall, NotifyExtra};
pub use super::client::{FieldChange, FormOwner, ListChosen, RowAction};
use super::client::{
    after_write_live, before_write_live, create_value_live, show_in_list_live, write_choice_live,
};

const SHOW_IN_LIST: &str = "0:3a17e914-ec6a-4280-b4df-78914f40522b";
const SEARCH_BY_CURRENT_VALUE: &str = "0:b520ca45-d8db-4982-b128-bb42a6afd911";
const CANCEL_SEARCH: &str = "0:96e0bc70-f8ff-4732-8119-060923203629";
const TABLE_MOVE_UP: &str = "37740564-9e86-44a0-bea9-3f485a5a3f91";
const TABLE_MOVE_DOWN: &str = "fa51b106-eae6-44c7-8054-76cbb3100603";

pub struct Opened {
    pub index: usize,
    pub shown: bool,
    pub failed: Option<onec_client::ClientOutcome>,
}

pub type InputFilter = std::sync::Arc<dyn Fn(&onec_client::FormView) -> Vec<i64> + Send + Sync>;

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
    close_notify: Vec<(usize, usize, CloseNotify)>,
    code_modal: Vec<usize>,
    opened_by: Vec<(usize, usize)>,
    created: Vec<usize>,
    selecting: bool,
}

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
            code_modal: Vec::new(),
            opened_by: Vec::new(),
            created: Vec::new(),
            selecting: false,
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

    pub fn path_separator(&self) -> &str {
        &self.opts.answers.profile.path_separator
    }

    pub fn start(&mut self) -> Result<(), String> {
        self.opts.start = StartMode::On;
        let clock = self.state.take_clock();
        let filter = self.state.take_input_filter();
        self.state = ClientState::new(StartMode::On, self.opts.connection.clone());
        if let Some(c) = clock {
            self.state.set_clock(c);
        }
        if let Some(f) = filter {
            self.state.set_input_filter(f);
        }
        let session = self.take().map_err(|e| e.to_string())?;
        let (session, r) = start_live(session, &self.opts, &mut self.state);
        self.session = Some(session);
        r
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

    pub fn session_mut(&mut self) -> Option<&mut Session> {
        self.session.as_mut()
    }

    fn take(&mut self) -> Result<Session, SessionError> {
        self.session
            .take()
            .ok_or_else(|| SessionError::Protocol("the session of the client is lost".into()))
    }

    pub fn open(&mut self, target: &FormTarget) -> Result<Opened, SessionError> {
        self.open_with(target, &[])
    }

    pub fn open_with(
        &mut self,
        target: &FormTarget,
        params: &[(String, onec_client::Value)],
    ) -> Result<Opened, SessionError> {
        let session = self.take()?;
        let (session, live) = open_live(session, target, params, &self.opts, &mut self.state);
        self.session = Some(session);
        let live = live?;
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

    fn with_live(
        &mut self,
        k: usize,
        f: impl FnOnce(Session, Live) -> (Session, Live, Result<(), String>),
    ) -> Result<(), String> {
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

    pub fn command(&mut self, k: usize, name: &str) -> Result<(), String> {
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

    fn notify_closed(
        &mut self,
        k: usize,
        result: CloseResult,
        deferred: bool,
    ) -> Result<(), String> {
        let Some(at) = self.close_notify.iter().position(|(f, _, _)| *f == k) else {
            return Ok(());
        };
        let (_, owner, notify) = self.close_notify.remove(at);
        if self.forms.get(owner).and_then(Option::as_ref).is_none() {
            return Ok(());
        }
        let mut held = None;
        let context = match notify.extra {
            NotifyExtra::Value(_) => None,
            NotifyExtra::Form if deferred => self.deferred.pop(),
            NotifyExtra::Form => self.forms.get_mut(k).and_then(Option::take).map(|l| {
                let Live {
                    run,
                    pending,
                    shown,
                    failed,
                    modified,
                } = l;
                held = Some((pending, shown, failed, modified));
                run
            }),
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
        let call = NotifyCall {
            notify,
            result,
            args: None,
        };
        let mut state = std::mem::take(&mut self.state);
        state.notify_context = context;
        let r = self.with_live(owner, |s, l| notify_live(s, l, &call, &opts, &mut state));
        let back = state.notify_context.take();
        self.adopt(&mut state, &opts, Some(owner));
        self.state = state;
        match (deferred, back) {
            (true, Some(run)) => self.deferred.push(run),
            (false, Some(run)) => {
                if let (Some((pending, shown, failed, modified)), Some(slot)) =
                    (held, self.forms.get_mut(k))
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
                    extra: NotifyExtra::Value(onec_client::Value::Undefined.into()),
                },
                result: CloseResult::Undefined,
                args: Some(args),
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
        let Some(live) = self.forms.get_mut(k).and_then(Option::take) else {
            return;
        };
        self.deferred.push(live.run);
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
        let (session, r) = command_link_live(session, link, &opts, &mut state);
        self.session = Some(session);
        state.keep_opened = false;
        self.adopt(&mut state, &opts, None);
        self.state = state;
        r
    }

    pub fn object_command_of(&self, k: usize, item: &str) -> Option<String> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let it = run.find_item(item).filter(|i| i.tag == "button")?;
        it.command.clone().filter(|c| c.starts_with("0:"))
    }

    pub fn table_command_of(&self, k: usize, item: &str) -> Option<(String, &'static str)> {
        let run = &self.forms.get(k)?.as_ref()?.run;
        let it = run.find_item(item).filter(|i| i.tag == "button")?;
        let (id_str, uuid) = it.command.as_deref()?.split_once(':')?;
        let cmd = match uuid {
            TABLE_MOVE_UP => "MoveUp",
            TABLE_MOVE_DOWN => "MoveDown",
            _ => return None,
        };
        let tid: i64 = id_str.parse().ok()?;
        let table = run.item(tid).filter(|i| i.tag == "table")?;
        Some((table.name.clone(), cmd))
    }

    pub fn object_command(&mut self, k: usize, item: &str, id: &str) -> Result<(), String> {
        if id == SHOW_IN_LIST {
            return self.show_in_list(k);
        }
        if id == SEARCH_BY_CURRENT_VALUE || id == CANCEL_SEARCH {
            return self.with_live(k, |mut s, mut l| {
                let r = list_search(&mut s, &mut l.run, id == CANCEL_SEARCH);
                (s, l, r)
            });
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
                    _ => {
                        return Err(format!(
                            "the parameter {path} of the command of {item}: the table has no current row of a \
                             reference (not implemented, not observed)"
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

    fn show_in_list(&mut self, k: usize) -> Result<(), String> {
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
            let (s, l, r) = show_in_list_live(s, l, &opts, &mut state);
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
        let modal = std::mem::take(&mut state.kept_modal);
        for (m, live) in std::mem::take(&mut state.kept).into_iter().enumerate() {
            if modal.get(m).copied().unwrap_or(false) {
                self.code_modal.push(self.forms.len());
            }
            if let Some(r) = run {
                self.opened_by.push((self.forms.len(), r));
            }
            if let (Some(Some(n)), Some(r)) = (notifies.get(m), run) {
                self.close_notify.push((self.forms.len(), r, n.clone()));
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

    pub fn opened_modal(&self, k: usize) -> bool {
        self.code_modal.contains(&k)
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
        if self.before_write(k)? {
            return Ok(false);
        }
        self.with_live(k, |s, l| write_live(s, l, document, None))?;
        let ok = !self.last_write_refused(k);
        if ok {
            self.after_write(k)?;
        }
        Ok(ok)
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
        if self.before_write(k)? {
            return Ok(false);
        }
        self.with_live(k, |s, l| write_live(s, l, true, Some(mode)))?;
        let ok = !self.last_write_refused(k);
        if ok {
            self.after_write(k)?;
        }
        Ok(ok)
    }

    pub fn row(&mut self, k: usize, table: &str, action: RowAction) -> Result<(), String> {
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

    pub fn view(&self, k: usize) -> Option<FormView> {
        self.forms.get(k)?.as_ref().map(|l| {
            let mut v = l.run.snapshot_with(&l.pending);
            v.modified = l.modified;
            if l.modified {
                v.title = v.title.map(|t| format!("{t} *"));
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
            self.notify_closed(k, result, false)?;
        }
        Ok(closed)
    }

    pub fn close(&mut self, k: usize) {
        self.left.retain(|x| *x != k);
        let Some(live) = self.forms.get_mut(k).and_then(Option::take) else {
            return;
        };
        let mut runs = std::mem::take(&mut self.deferred);
        runs.push(live.run);
        if let Some(s) = self.session.as_mut() {
            let _ = s.forms_close_at_once(runs);
        }
    }
}

impl Drop for LiveForms {
    fn drop(&mut self) {
        let runs = std::mem::take(&mut self.deferred);
        if let (false, Some(s)) = (runs.is_empty(), self.session.as_mut()) {
            let _ = s.forms_close_at_once(runs);
        }
    }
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

fn list_search(
    session: &mut Session,
    run: &mut onec_client::FormRun,
    cancel: bool,
) -> Result<(), String> {
    use onec_client::dlist::{Position, Search};
    let table = run
        .current()
        .item
        .filter(|t| run.item(*t).is_some_and(|i| i.tag == "table") && run.list_rows(*t).is_some())
        .ok_or(
            "the search by the current value: the current item of the form is no dynamic list",
        )?;
    let at = match run.current().table(table).and_then(|c| c.row.clone()) {
        Some(onec_client::Value::Ref(r)) => r,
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
        Some(run.list_parent(table).ok_or_else(|| {
            format!(
                "the search by the current value at the top of the list of {kind}: not implemented (not observed)"
            )
        })?)
    };
    if cancel {
        let group = parent.ok_or_else(|| {
            format!("the cancel of the search in the flat list of {kind}: not implemented (not observed)")
        })?;
        session
            .form_list_search(run, table, Position::Current(at))
            .map_err(|e| e.to_string())?;
        session
            .form_list_search(run, table, Position::GroupAround(group))
            .map_err(|e| e.to_string())?;
        run.view_mut().searching.retain(|t| *t != table);
        return Ok(());
    }
    let column = run
        .current()
        .table(table)
        .and_then(|c| c.column.clone())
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
    if cell.en.is_ascii() && cell.en != "Description" {
        return Err(format!(
            "the search by the current value of the standard field {}: not implemented (not observed)",
            cell.en
        ));
    }
    let value = cell.value.clone().ok_or_else(|| {
        format!(
            "the search by the current value: the value of {} is not read",
            cell.en
        )
    })?;
    let column_title = run
        .find_item(&column)
        .and_then(|i| i.title.clone())
        .unwrap_or_else(|| column.clone());
    let text = match &value {
        onec_client::Value::String(s) => s.clone(),
        onec_client::Value::Ref(_) => cell.text.clone().ok_or_else(|| {
            format!(
                "the search by the current value: the presentation of the value of {} is not known",
                cell.en
            )
        })?,
        _ => {
            return Err(format!(
                "the search by the current value of {}: a value of that type not implemented (not observed)",
                cell.en
            ));
        }
    };
    let text = if text.chars().count() > 20 {
        format!("{}…", text.chars().take(20).collect::<String>())
    } else {
        text
    };
    let position = Position::Search(Box::new(Search {
        at,
        parent,
        path: cell.en.clone(),
        value,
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
