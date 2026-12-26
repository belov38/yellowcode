use std::sync::Arc;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;

use crate::session::SessionError;
use crate::wire::Wire;

const WAIT_MS: u64 = 60_000;
const ANSWER_MARGIN: Duration = Duration::from_secs(30);

const PAUSE: Duration = Duration::from_secs(60);
const FAREWELL: Duration = Duration::from_secs(2);

#[derive(Debug, PartialEq, Eq)]
pub enum Received {
    Notification(Vec<u8>),
    Failed(String),
}

pub(crate) struct NotificationPoll {
    got: Receiver<Received>,
    came: std::cell::RefCell<std::collections::VecDeque<Received>>,
    seance: Arc<Mutex<String>>,
    going: Option<Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn headers() -> Vec<(String, String)> {
    [
        ("User-Agent", "1CV8C"),
        ("Accept", "application/xml"),
        ("1C-ApplicationName", "1CV8C"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .to_vec()
}

fn wait_once(wire: &mut dyn Wire, seance: &str) -> Result<Option<Vec<u8>>, SessionError> {
    let path = format!("/e1csys/cn?cmd=poll&timeout={WAIT_MS}&seance={seance}");
    let resp = wire.exchange("GET", &path, &headers(), &[])?;
    match resp.status {
        204 => Ok(None),
        200 => {
            let body = crate::body::decode(&resp.body, resp.header("content-encoding"))
                .map_err(|e| SessionError::Protocol(format!("cn?cmd=poll: {e}")))?;
            Ok(Some(body))
        }
        s => Err(SessionError::Protocol(format!("cn?cmd=poll: HTTP {s}"))),
    }
}

fn ended(going: &Receiver<()>, wait: Duration) -> bool {
    matches!(
        going.recv_timeout(wait),
        Err(RecvTimeoutError::Disconnected)
    )
}

fn run(
    mut wire: Box<dyn Wire>,
    seance: &Mutex<String>,
    going: &Receiver<()>,
    to: &Sender<Received>,
    pause: Duration,
) {
    while !ended(going, Duration::ZERO) {
        let id = seance
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let got = match wait_once(wire.as_mut(), &id) {
            Ok(None) => continue,
            Ok(Some(body)) => Received::Notification(body),
            Err(e) => {
                if ended(going, Duration::ZERO) {
                    return;
                }
                if to.send(Received::Failed(e.to_string())).is_err() || ended(going, pause) {
                    return;
                }
                continue;
            }
        };
        if to.send(got).is_err() {
            return;
        }
    }
}

impl NotificationPoll {
    pub(crate) fn open(wire: Box<dyn Wire>, seance: String) -> Result<Self, SessionError> {
        Self::open_with(wire, seance, PAUSE)
    }

    fn open_with(
        mut wire: Box<dyn Wire>,
        seance: String,
        pause: Duration,
    ) -> Result<Self, SessionError> {
        wire.set_answer_timeout(Some(Duration::from_millis(WAIT_MS) + ANSWER_MARGIN));
        let (to, got) = channel();
        let (going, goes) = channel();
        let seance = Arc::new(Mutex::new(seance));
        let id = Arc::clone(&seance);
        let thread = std::thread::Builder::new()
            .name("client-notifications".into())
            .spawn(move || run(wire, &id, &goes, &to, pause))
            .map_err(|e| SessionError::Protocol(format!("cn?cmd=poll: {e}")))?;
        Ok(Self {
            got,
            came: Default::default(),
            seance,
            going: Some(going),
            thread: Some(thread),
        })
    }

    pub(crate) fn set_seance(&self, seance: String) {
        *self
            .seance
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = seance;
    }

    pub(crate) fn take(&self, wait: Duration) -> Option<Received> {
        if let Some(r) = self.came.borrow_mut().pop_front() {
            return Some(r);
        }
        if wait.is_zero() {
            self.got.try_recv().ok()
        } else {
            self.got.recv_timeout(wait).ok()
        }
    }

    pub(crate) fn wait(&self, wait: Duration) -> bool {
        let Some(r) = self.take(wait) else {
            return false;
        };
        self.came.borrow_mut().push_front(r);
        true
    }

    pub(crate) fn ask_to_stop(&mut self) {
        self.going = None;
    }

    pub(crate) fn finish(mut self) {
        self.ask_to_stop();
        let Some(t) = self.thread.take() else { return };
        let until = std::time::Instant::now() + FAREWELL;
        while !t.is_finished() && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        if t.is_finished() {
            let _ = t.join();
        }
    }
}
