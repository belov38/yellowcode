use crate::model::Uuid16;
use bsl_vm::{BslDate, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(crate) const FINISHED_CAP: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobState {
    Active,
    Completed,
    Failed,
    Canceled,
}

impl JobState {
    pub(crate) fn value_name(self) -> &'static str {
        match self {
            JobState::Active => "Активно",
            JobState::Completed => "Завершено",
            JobState::Failed => "ЗавершеноАварийно",
            JobState::Canceled => "Отменено",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SentError {
    pub description: String,
    pub module_name: String,
    pub line: u32,
    pub source_line: String,
    pub code: String,
    pub additional: String,
    pub categories: u32,
    pub key: Option<&'static str>,
    pub stack: Vec<(String, u32, String)>,
    pub cause: Option<Box<SentError>>,
}

impl SentError {
    pub(crate) fn of(info: &bsl_vm::ErrorInfo) -> SentError {
        SentError {
            description: info.description.to_string_lossy(),
            module_name: info.module_name.to_string_lossy(),
            line: info.line,
            source_line: info.source_line.to_string_lossy(),
            code: info.code.to_string_lossy(),
            additional: match &info.additional {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            },
            categories: info.categories.0,
            key: info.key,
            stack: info
                .stack
                .iter()
                .map(|s| {
                    (
                        s.module_name.to_string_lossy(),
                        s.line,
                        s.source_line.to_string_lossy(),
                    )
                })
                .collect(),
            cause: info.cause.as_deref().map(|c| Box::new(SentError::of(c))),
        }
    }

    pub(crate) fn text(description: &str) -> SentError {
        SentError {
            description: description.to_owned(),
            module_name: String::new(),
            line: 0,
            source_line: String::new(),
            code: String::new(),
            additional: String::new(),
            categories: 0,
            key: None,
            stack: Vec::new(),
            cause: None,
        }
    }

    pub(crate) fn to_info(&self) -> bsl_vm::ErrorInfo {
        let mut info = bsl_vm::ErrorInfo::new(
            self.description.as_str().into(),
            bsl_vm::CategorySet(self.categories),
        );
        info.module_name = self.module_name.as_str().into();
        info.line = self.line;
        info.source_line = self.source_line.as_str().into();
        info.code = self.code.as_str().into();
        info.additional = Value::from(self.additional.as_str());
        info.key = self.key;
        info.stack = self
            .stack
            .iter()
            .map(|(m, l, s)| bsl_vm::StackEntry {
                module_name: m.as_str().into(),
                line: *l,
                source_line: s.as_str().into(),
            })
            .collect();
        info.cause = self.cause.as_deref().map(|c| std::rc::Rc::new(c.to_info()));
        info
    }

    pub(crate) fn to_value(&self) -> Value {
        bsl_vm::error_info_value(std::rc::Rc::new(self.to_info()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SentMessage {
    pub text: String,
    pub field: String,
}

#[derive(Clone, Debug)]
pub(crate) struct Live {
    pub state: JobState,
    pub begin: BslDate,
    pub end: BslDate,
    pub error: Option<SentError>,
    pub messages: Vec<SentMessage>,
}

pub(crate) struct JobRecord {
    pub id: Uuid16,
    pub key: String,
    pub description: String,
    pub method: String,
    pub owner: Uuid16,
    pub parent_session: u32,
    pub scheduled: Option<Uuid16>,
    #[allow(dead_code)]
    pub location: String,
    pub separated: bool,
    pub area: Option<Vec<u8>>,
    pub cancel: Arc<AtomicBool>,
    pub(crate) not_taken: AtomicBool,
    live: Mutex<Live>,
    changed: Condvar,
}

pub(crate) struct NewJob {
    pub id: Uuid16,
    pub key: String,
    pub description: String,
    pub method: String,
    pub owner: Uuid16,
    pub parent_session: u32,
    pub scheduled: Option<Uuid16>,
    pub location: String,
    pub begin: BslDate,
    pub separated: bool,
    pub area: Option<Vec<u8>>,
}

impl JobRecord {
    pub(crate) fn new(n: NewJob) -> JobRecord {
        JobRecord {
            id: n.id,
            key: n.key,
            description: n.description,
            method: n.method,
            owner: n.owner,
            parent_session: n.parent_session,
            scheduled: n.scheduled,
            location: n.location,
            separated: n.separated,
            area: n.area,
            cancel: Arc::new(AtomicBool::new(false)),
            not_taken: AtomicBool::new(false),
            live: Mutex::new(Live {
                state: JobState::Active,
                begin: n.begin,
                end: BslDate::EMPTY,
                error: None,
                messages: Vec::new(),
            }),
            changed: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn live(&self) -> Live {
        self.lock().clone()
    }

    pub(crate) fn state(&self) -> JobState {
        self.lock().state
    }

    pub(crate) fn is_running(&self) -> bool {
        !self.not_taken.load(Ordering::SeqCst) && self.state() == JobState::Active
    }

    pub(crate) fn add_messages(&self, m: impl IntoIterator<Item = SentMessage>) {
        self.lock().messages.extend(m);
    }

    pub(crate) fn messages(&self, remove: bool) -> Vec<SentMessage> {
        let mut l = self.lock();
        if remove {
            std::mem::take(&mut l.messages)
        } else {
            l.messages.clone()
        }
    }

    pub(crate) fn finish(&self, state: JobState, end: BslDate, error: Option<SentError>) -> bool {
        {
            let mut l = self.lock();
            if l.state != JobState::Active {
                return false;
            }
            l.state = state;
            l.end = end;
            l.error = error;
        }
        self.changed.notify_all();
        true
    }

    pub(crate) fn wait(&self, timeout: Option<Duration>) -> Live {
        let deadline = timeout.map(|t| Instant::now() + t);
        if self.not_taken.load(Ordering::SeqCst) {
            return self.live();
        }
        let mut l = self.lock();
        while l.state == JobState::Active {
            match deadline {
                None => {
                    l = self.changed.wait(l).unwrap_or_else(|p| p.into_inner());
                }
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        break;
                    }
                    l = self
                        .changed
                        .wait_timeout(l, d - now)
                        .unwrap_or_else(|p| p.into_inner())
                        .0;
                }
            }
        }
        l.clone()
    }
}

#[derive(Default)]
pub(crate) struct Jobs {
    all: Mutex<Vec<Arc<JobRecord>>>,
    any_changed: Condvar,
    any_lock: Mutex<u64>,
}

impl Jobs {
    fn lock(&self) -> MutexGuard<'_, Vec<Arc<JobRecord>>> {
        self.all.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub(crate) fn add(&self, r: Arc<JobRecord>) {
        Jobs::push(&mut self.lock(), r);
    }

    pub(crate) fn add_unless_active(&self, r: &Arc<JobRecord>) -> bool {
        let fold = |r: &JobRecord| {
            let names = (bsl_prim::fold_name(&r.key), bsl_prim::fold_name(&r.method));
            (names, r.area.clone())
        };
        let mut all = self.lock();
        if !r.key.is_empty() && r.area.is_some() {
            let own = fold(r);
            if all
                .iter()
                .any(|o| o.scheduled.is_none() && o.state() == JobState::Active && fold(o) == own)
            {
                r.not_taken.store(true, Ordering::SeqCst);
                return false;
            }
        }
        Jobs::push(&mut all, r.clone());
        true
    }

    fn push(all: &mut Vec<Arc<JobRecord>>, r: Arc<JobRecord>) {
        all.push(r);
        let finished = all.iter().filter(|r| r.state() != JobState::Active).count();
        if finished > FINISHED_CAP
            && let Some(i) = all.iter().position(|r| r.state() != JobState::Active)
        {
            all.remove(i);
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<Arc<JobRecord>> {
        self.lock().clone()
    }

    pub(crate) fn find(&self, id: &Uuid16) -> Option<Arc<JobRecord>> {
        self.lock().iter().find(|r| r.id == *id).cloned()
    }

    pub(crate) fn notify(&self) {
        let mut n = self.any_lock.lock().unwrap_or_else(|p| p.into_inner());
        *n = n.wrapping_add(1);
        drop(n);
        self.any_changed.notify_all();
    }

    pub(crate) fn wait_any(&self, timeout: Option<Duration>, mut done: impl FnMut() -> bool) {
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut n = self.any_lock.lock().unwrap_or_else(|p| p.into_inner());
        while !done() {
            match deadline {
                None => n = self.any_changed.wait(n).unwrap_or_else(|p| p.into_inner()),
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        return;
                    }
                    n = self
                        .any_changed
                        .wait_timeout(n, d - now)
                        .unwrap_or_else(|p| p.into_inner())
                        .0;
                }
            }
        }
    }
}
