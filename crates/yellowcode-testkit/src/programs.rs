use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

static STATE: Mutex<(usize, bool)> = Mutex::new((0, false));
static CHANGED: Condvar = Condvar::new();

fn state() -> MutexGuard<'static, (usize, bool)> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
pub struct Bases(());

pub fn bases() -> Bases {
    let mut s = state();
    while s.1 {
        s = CHANGED.wait(s).unwrap_or_else(PoisonError::into_inner);
    }
    s.0 += 1;
    Bases(())
}

impl Drop for Bases {
    fn drop(&mut self) {
        state().0 -= 1;
        CHANGED.notify_all();
    }
}

pub fn start<T>(spawn: impl FnOnce() -> T) -> T {
    struct Starting;
    impl Drop for Starting {
        fn drop(&mut self) {
            state().1 = false;
            CHANGED.notify_all();
        }
    }
    let mut s = state();
    while s.0 > 0 || s.1 {
        s = CHANGED.wait(s).unwrap_or_else(PoisonError::into_inner);
    }
    s.1 = true;
    drop(s);
    let _starting = Starting;
    spawn()
}
