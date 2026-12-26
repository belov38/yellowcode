use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use onec_client::session::SessionError;
use onec_client::transport::Response;
use onec_client::value::Uuid;

use crate::scenario::JobSign;

const LONGEST: Duration = Duration::from_secs(60);
const NEAR: usize = 400;

#[derive(Debug)]
pub(super) struct RunningJobs {
    sign: JobSign,
    running: Vec<(String, Instant)>,
}

fn uuid_after(answer: &str, at: usize) -> Option<String> {
    let id = answer.get(at..)?.split('>').take(4).find_map(|t| {
        let t = t.split('<').next()?;
        Uuid::parse(t).ok()
    })?;
    Some(id.to_string())
}

impl RunningJobs {
    pub(super) fn new(sign: JobSign) -> Self {
        Self {
            sign,
            running: Vec::new(),
        }
    }

    fn note_answer(&mut self, answer: &[u8], now: Instant) {
        let id_of = format!("name=\"{}\"", self.sign.id);
        if !contains(answer, &id_of) {
            return;
        }
        let status_of = format!("name=\"{}\"", self.sign.status);
        let runs = format!(">{}<", self.sign.running);
        let answer = String::from_utf8_lossy(answer);
        for (at, _) in answer.match_indices(&id_of) {
            let Some(id) = uuid_after(&answer, at) else {
                continue;
            };
            let mut from = at.saturating_sub(NEAR);
            while !answer.is_char_boundary(from) {
                from += 1;
            }
            let before = answer.get(from..at).unwrap_or_default();
            let Some(status) = before.rfind(&status_of).and_then(|p| before.get(p..)) else {
                continue;
            };
            self.running.retain(|(x, _)| *x != id);
            if status.contains(&runs) {
                self.running.push((id, now));
            }
        }
    }

    fn note_notification(&mut self, body: &[u8]) {
        if !contains(body, &self.sign.running) {
            self.running.retain(|(id, _)| !contains(body, id));
        }
    }

    pub(super) fn any(&self, now: Instant) -> bool {
        self.running
            .iter()
            .any(|(_, from)| now.saturating_duration_since(*from) < LONGEST)
    }
}

pub(super) type Jobs = Arc<Mutex<RunningJobs>>;

pub(super) fn locked(jobs: &Jobs) -> MutexGuard<'_, RunningJobs> {
    jobs.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) struct Watched<W> {
    pub(super) inner: W,
    pub(super) jobs: Option<Jobs>,
}

impl<W> Watched<W> {
    fn note(&self, path: &str, r: Response) -> Response {
        let Some(jobs) = &self.jobs else { return r };
        let poll = path.contains("/cn?cmd=poll");
        if r.status != 200 || !(poll || path.contains("cmd=call") || path.contains("modules/call"))
        {
            return r;
        }
        if let Ok(body) = onec_client::body::decode(&r.body, r.header("content-encoding")) {
            let mut jobs = locked(jobs);
            if poll {
                jobs.note_notification(&body);
            } else {
                jobs.note_answer(&body, Instant::now());
            }
        }
        r
    }
}

impl<W: onec_client::Wire> onec_client::Wire for Watched<W> {
    fn exchange(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        let r = self.inner.exchange(method, path, headers, body)?;
        Ok(self.note(path, r))
    }

    fn exchange_once(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        let r = self.inner.exchange_once(method, path, headers, body)?;
        Ok(self.note(path, r))
    }

    fn exchange_call(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        let r = self.inner.exchange_call(method, path, headers, body)?;
        Ok(self.note(path, r))
    }

    fn set_answer_timeout(&mut self, timeout: Option<Duration>) {
        self.inner.set_answer_timeout(timeout)
    }

    fn set_version(&mut self, build: &str) {
        self.inner.set_version(build)
    }

    fn connect_build(&mut self) -> Result<Option<String>, SessionError> {
        self.inner.connect_build()
    }

    fn keyless(&self) -> bool {
        self.inner.keyless()
    }

    fn base_location(&self) -> Option<&str> {
        self.inner.base_location()
    }

    fn second(&self) -> Option<Box<dyn onec_client::Wire>> {
        Some(Box::new(Watched {
            inner: self.inner.second()?,
            jobs: self.jobs.clone(),
        }))
    }
}

fn contains(text: &[u8], what: &str) -> bool {
    text.windows(what.len()).any(|w| w == what.as_bytes())
}
