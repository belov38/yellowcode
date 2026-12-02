use crate::process::SessionHandle;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub(super) struct Session {
    pub handle: SessionHandle,
    pub id: String,
    max_age: Duration,
    last: Mutex<Instant>,
    users: AtomicUsize,
    ended: AtomicBool,
    turn: Turn,
}

impl Session {
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
    fn idle(&self, now: Instant) -> bool {
        self.users.load(Ordering::SeqCst) == 0
            && now.saturating_duration_since(*lock(&self.last)) > self.max_age
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct AutoKey {
    pub service: appobj::model::Uuid16,
    pub authorization: Option<String>,
}

#[derive(Default)]
struct Table {
    by_id: HashMap<String, Arc<Session>>,
    auto: HashMap<AutoKey, Arc<Session>>,
}

#[derive(Default)]
pub(super) struct Sessions {
    table: Mutex<Table>,
    creating: Mutex<()>,
}

pub(super) struct Held {
    pub session: Arc<Session>,
}

impl Drop for Held {
    fn drop(&mut self) {
        *lock(&self.session.last) = Instant::now();
        self.session.turn.leave();
        self.session.users.fetch_sub(1, Ordering::SeqCst);
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Sessions {
    pub fn insert(
        &self,
        handle: SessionHandle,
        id: String,
        max_age: Duration,
        auto: Option<AutoKey>,
    ) -> Held {
        let session = Arc::new(Session {
            handle,
            id: id.clone(),
            max_age,
            last: Mutex::new(Instant::now()),
            users: AtomicUsize::new(1),
            ended: AtomicBool::new(false),
            turn: Turn::default(),
        });
        session.turn.enter();
        let mut table = lock(&self.table);
        table.by_id.insert(id, Arc::clone(&session));
        if let Some(key) = auto {
            table.auto.insert(key, Arc::clone(&session));
        }
        Held { session }
    }

    pub fn by_id(&self, id: &str) -> Option<Held> {
        let session = {
            let table = lock(&self.table);
            let session = table.by_id.get(id).cloned()?;
            session.users.fetch_add(1, Ordering::SeqCst);
            session
        };
        Self::hold(session)
    }

    pub fn auto<E>(
        &self,
        key: AutoKey,
        open: impl FnOnce() -> Result<(SessionHandle, String, Duration), E>,
    ) -> Result<Option<(Held, bool)>, E> {
        let creating = lock(&self.creating);
        let found = {
            let table = lock(&self.table);
            table.auto.get(&key).cloned().inspect(|s| {
                s.users.fetch_add(1, Ordering::SeqCst);
            })
        };
        if let Some(session) = found {
            drop(creating);
            return Ok(Self::hold(session).map(|held| (held, false)));
        }
        let (handle, id, max_age) = open()?;
        let held = self.insert(handle, id, max_age, Some(key));
        drop(creating);
        Ok(Some((held, true)))
    }

    fn hold(session: Arc<Session>) -> Option<Held> {
        session.turn.enter();
        let held = Held { session };
        (!held.session.ended()).then_some(held)
    }

    pub fn end(&self, session: &Session) {
        session.ended.store(true, Ordering::SeqCst);
        let mut table = lock(&self.table);
        table.by_id.remove(&session.id);
        table.auto.retain(|_, s| s.id != session.id);
    }

    pub fn expire(&self) -> Vec<SessionHandle> {
        let now = Instant::now();
        let mut table = lock(&self.table);
        let idle: Vec<Arc<Session>> = table
            .by_id
            .values()
            .filter(|s| s.idle(now))
            .cloned()
            .collect();
        for s in &idle {
            s.ended.store(true, Ordering::SeqCst);
            table.by_id.remove(&s.id);
        }
        table.auto.retain(|_, s| !s.ended());
        idle.iter().map(|s| s.handle).collect()
    }

    pub fn forget(&self, live: impl Fn(SessionHandle) -> bool) -> usize {
        let mut table = lock(&self.table);
        let gone: Vec<Arc<Session>> = table
            .by_id
            .values()
            .filter(|s| !live(s.handle))
            .cloned()
            .collect();
        for s in &gone {
            s.ended.store(true, Ordering::SeqCst);
            table.by_id.remove(&s.id);
        }
        table.auto.retain(|_, s| !s.ended());
        gone.len()
    }

    pub fn len(&self) -> usize {
        lock(&self.table).by_id.len()
    }
}

#[derive(Default)]
struct Turn {
    state: Mutex<(u64, u64)>,
    free: Condvar,
}

impl Turn {
    fn enter(&self) {
        let mut state = lock(&self.state);
        let ticket = state.0;
        state.0 = state.0.wrapping_add(1);
        while state.1 != ticket {
            state = self.free.wait(state).unwrap_or_else(|p| p.into_inner());
        }
    }
    fn leave(&self) {
        let mut state = lock(&self.state);
        state.1 = state.1.wrapping_add(1);
        drop(state);
        self.free.notify_all();
    }
}
