use super::record::{JobRecord, JobState, NewJob};
use crate::Application;
use crate::model::Uuid16;
use crate::session::SessionUser;
use bsl_vm::BslDate;
use std::collections::HashMap;
use std::sync::Arc;

pub const FIRST_LOOK_MS: u64 = 57_700;

struct Last {
    start: i64,
    record: Arc<JobRecord>,
    restarts: i64,
}

#[derive(Default)]
pub struct Planner {
    last: HashMap<Uuid16, Last>,
}

impl Planner {
    pub fn new() -> Planner {
        Planner::default()
    }

    pub fn tick(&mut self, app: &Arc<Application>, now: BslDate) -> Vec<String> {
        let mut notes = Vec::new();
        let rows = match app
            .store()
            .read()
            .map_err(|e| e.to_string())
            .and_then(|t| crate::sched::store::read_all(app, t.as_ref()))
        {
            Ok(r) => r,
            Err(e) => return vec![format!("регламентные задания: {e}")],
        };
        let check = now.whole_seconds();
        for row in rows.iter().filter(|r| r.use_) {
            let Ok(schedule) = &row.schedule else {
                continue;
            };
            let Ok(plain) = schedule
                .plain(false)
                .and_then(|p| crate::sched::present::unseen_combination(&p).map(|()| p))
            else {
                continue;
            };
            let prev = self.last.get(&row.id);
            let (last, end, state, restarts) = match prev {
                Some(l) => {
                    let live = l.record.live();
                    let end = (live.state != JobState::Active && live.end != BslDate::EMPTY)
                        .then(|| live.end.whole_seconds());
                    (Some(l.start), end, live.state, l.restarts)
                }
                None => (None, None, JobState::Completed, 0),
            };
            let retry = state == JobState::Failed
                && restarts < row.restart_count
                && end.is_some_and(|e| check - e >= row.restart_period);
            let due = crate::sched::due::required(&plain, check, last, end);
            if !(due || retry) {
                continue;
            }
            match start_scheduled(app, row, now) {
                Ok(record) => {
                    let restarts = if retry && !due { restarts + 1 } else { 0 };
                    self.last.insert(
                        row.id,
                        Last {
                            start: check,
                            record,
                            restarts,
                        },
                    );
                }
                Err(e) => notes.push(format!("{}: {e}", row.id)),
            }
        }
        notes
    }
}

pub(crate) fn start_scheduled(
    app: &Arc<Application>,
    row: &crate::sched::store::JobRow,
    now: BslDate,
) -> Result<Arc<JobRecord>, String> {
    if !row.parameters_empty {
        return Err("параметры в строке: форма хранения не наблюдалась".into());
    }
    let user = scheduled_user(app, &row.user_name)?;
    let method = method_of(app, &row.md)?;
    let (module, name) = method
        .split_once('.')
        .ok_or_else(|| format!("имя метода «{method}»"))?;
    let flags = app
        .names()
        .common_flags(module)
        .ok_or_else(|| format!("нет общего модуля «{module}»"))?;
    if flags.global || !flags.server {
        return Err(format!("модуль «{module}» не неглобальный серверный"));
    }
    let host = app.job_host().ok_or("нет исполнителя фоновых заданий")?;
    let record = Arc::new(JobRecord::new(NewJob {
        id: crate::history::random_v4(),
        key: row.key.clone(),
        description: row.description.clone(),
        method: method.clone(),
        owner: user.uuid,
        parent_session: 0,
        scheduled: Some(row.id),
        location: String::new(),
        begin: now,
        separated: super::separated(app),
        area: None,
    }));
    app.bg_jobs.add(record.clone());
    let start = super::JobStart {
        record: record.clone(),
        user,
        module: module.to_owned(),
        method: name.to_owned(),
        args: Vec::new(),
        parent_temp: None,
        safe_mode: false,
        area_zone: None,
    };
    if let Err(e) = host.start(start) {
        record.finish(
            JobState::Failed,
            now,
            Some(super::record::SentError::text(&format!("internal: {e}"))),
        );
        app.bg_jobs.notify();
        return Err(format!("задание не запущено: {e}"));
    }
    Ok(record)
}

fn method_of(app: &Application, md: &Uuid16) -> Result<String, String> {
    let o = app
        .model()
        .config
        .objects
        .iter()
        .find(|o| o.kind == md_model::MdKind::ScheduledJob && o.id == *md)
        .ok_or("объект метаданных задания")?;
    match o.prop("MethodName") {
        Some(md_model::Value::Text(t)) => t
            .strip_prefix("CommonModule.")
            .map(str::to_owned)
            .ok_or_else(|| format!("имя метода «{t}»")),
        _ => Err("имя метода".into()),
    }
}

fn scheduled_user(app: &Application, name: &str) -> Result<SessionUser, String> {
    let has_users = app.users().is_some_and(|u| u.cards().next().is_some());
    if !name.is_empty() || has_users {
        return Err("пользователь задания: не наблюдалось".into());
    }
    Ok(SessionUser {
        uuid: Uuid16::default(),
        name: String::new(),
        full_name: String::new(),
        roles: Vec::new(),
        no_users: true,
    })
}

impl Application {
    pub fn run_scheduled_job(self: &Arc<Self>, id: Uuid16, now: BslDate) -> Result<Uuid16, String> {
        let txn = self.store().read().map_err(|e| e.to_string())?;
        let rows = crate::sched::store::read_all(self, txn.as_ref())?;
        let row = rows
            .iter()
            .find(|r| r.id == id)
            .ok_or("нет такого регламентного задания")?;
        start_scheduled(self, row, now).map(|r| r.id)
    }
}
