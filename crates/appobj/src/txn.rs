use crate::Application;
use crate::errors::{self, keys};
use crate::locks::{Conflict, Held, LockControl, LockMode, LockTable};
use crate::session::call_ctx;
use bsl_vm::{CallError, Category, CategorySet, Execution, HostError};
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::storage::{FieldId, IndexId, StorageMap, TableId};
use ibschema::store::{
    Direction, IndexAccess, IndexPosition, PositionedRows, ReadSeek, ReadTxn, RowHandle, RowIter,
    StoreError, StoreResult, WriteTxn,
};
use memory_budget::{Limits, MemoryBudget};
use platform_catalog::messages::Lang;
use std::cell::{Cell, Ref, RefCell, RefMut};
use std::ops::Bound;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub trait TxnEnv {
    fn txn_writer(&self) -> StoreResult<Box<dyn WriteTxn>>;
    fn txn_reader(&self) -> StoreResult<Box<dyn ReadTxn + Send>>;
    fn txn_data_changed(&self);
}

impl TxnEnv for Application {
    fn txn_writer(&self) -> StoreResult<Box<dyn WriteTxn>> {
        let wait: Duration = self.options().lock_timeout;
        self.store().write(wait)
    }
    fn txn_reader(&self) -> StoreResult<Box<dyn ReadTxn + Send>> {
        self.store().read()
    }
    fn txn_data_changed(&self) {
        self.bump_write_epoch();
    }
}

#[derive(Debug)]
pub enum TxnError {
    NotActive,
    Poisoned,
    InUse,
    Store(StoreError),
    Unsupported(String),
}

impl std::fmt::Display for TxnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TxnError::NotActive => {
                f.write_str(&errors::render(keys::TRANSACTION_NOT_ACTIVE, &[], Lang::Ru))
            }
            TxnError::Poisoned => {
                f.write_str(&errors::render(keys::TRANSACTION_POISONED, &[], Lang::Ru))
            }
            TxnError::InUse => f.write_str("the write transaction of the call is in use"),
            TxnError::Store(e) => write!(f, "{e}"),
            TxnError::Unsupported(what) => write!(f, "commit refused: {what}"),
        }
    }
}

impl std::error::Error for TxnError {}

fn l5(key: &'static str) -> HostError {
    HostError::text(
        &errors::render(key, &[], Lang::Ru),
        &errors::render(key, &[], Lang::En),
    )
}

pub(crate) fn lock_conflict() -> HostError {
    let mut e = l5(keys::DB_LOCKING);
    e.categories = Some(CategorySet::default());
    e
}

impl TxnError {
    pub fn host(&self) -> HostError {
        match self {
            TxnError::NotActive => l5(keys::TRANSACTION_NOT_ACTIVE),
            TxnError::Poisoned => {
                let mut e = l5(keys::TRANSACTION_POISONED);
                e.categories = Some(CategorySet::of(&[Category::OtherError]));
                e
            }
            TxnError::InUse => {
                let t = "internal: the write transaction of the call is in use";
                HostError::text(t, t)
            }
            TxnError::Store(StoreError::WriterBusy) => lock_conflict(),
            TxnError::Store(e) => crate::read::store_error(e),
            TxnError::Unsupported(what) => HostError::not_implemented("Фиксация транзакции", what),
        }
    }

    pub(crate) fn call_error(self, ex: &Execution) -> CallError {
        match self {
            TxnError::Store(e @ StoreError::Memory(_)) => crate::read::store_call_error(ex, e),
            other => other.host().into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commit {
    Inner,
    Committed,
    RolledBack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rollback {
    Inner,
    Ended,
}

thread_local! {
    static WRITERS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn thread_holds_writer() -> bool {
    WRITERS.with(|w| w.get() > 0)
}

fn writer_opened() {
    WRITERS.with(|w| w.set(w.get().saturating_add(1)));
}

fn writer_closed() {
    WRITERS.with(|w| w.set(w.get().saturating_sub(1)));
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Level {
    Write,
    Form,
    FormByCode,
    Script,
}

#[derive(Default)]
pub struct CallTxn {
    depth: Cell<u32>,
    platform: Cell<bool>,
    levels: RefCell<Vec<Level>>,
    poisoned: Cell<bool>,
    first_error: RefCell<Option<String>>,
    undone: RefCell<Option<String>>,
    id: Cell<u64>,
    last_id: Cell<u64>,
    rolled_back: RefCell<Vec<(u64, u64)>>,
    clean_rollbacks: RefCell<Vec<(u64, u64)>>,
    writer: RefCell<Option<Box<dyn WriteTxn>>>,
    undo: RefCell<Vec<Box<dyn FnOnce()>>>,
    held: RefCell<Option<Held>>,
    control: Cell<Option<LockControl>>,
    refused_commit: RefCell<Option<String>>,
    options_changed: Cell<bool>,
    option_keys: RefCell<Vec<crate::fo_version::Written>>,
    serial: Cell<u64>,
    log: RefCell<Option<TxnLog>>,
    log_serial: Cell<u64>,
    wrote: Cell<bool>,
    data_logged: Cell<bool>,
    begun_logged: Cell<bool>,
    unlogged: Cell<bool>,
}

pub(crate) struct TxnLog {
    pub(crate) sink: Arc<dyn evlog::EventSink>,
    pub(crate) base: evlog::Event,
    pub(crate) begun: std::time::Instant,
    pub(crate) fraction: Duration,
}

static SERIALS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl TxnLog {
    fn event(&self, name: &str) -> evlog::Event {
        let passed = self.begun.elapsed().saturating_add(self.fraction).as_secs();
        evlog::Event {
            time: self
                .base
                .time
                .add_seconds(&bsl_prim::Number::from(i64::try_from(passed).unwrap_or(0))),
            event: name.to_string(),
            level: evlog::Level::Information,
            server: String::new(),
            ..self.base.clone()
        }
    }
}

impl Drop for CallTxn {
    fn drop(&mut self) {
        if self.writer.get_mut().take().is_some() {
            writer_closed();
        }
        for undo in std::mem::take(self.undo.get_mut()).into_iter().rev() {
            undo();
        }
    }
}

impl CallTxn {
    pub fn of_call(ex: &mut Execution) -> Option<Rc<CallTxn>> {
        call_ctx(ex).map(|c| c.txn.clone())
    }

    pub(crate) fn set_log(&self, log: TxnLog) {
        *self.log.borrow_mut() = Some(log);
    }

    pub(crate) fn log_token(&self) -> Option<evlog::TxnToken> {
        self.data_logged.set(true);
        self.event_token()
    }

    pub(crate) fn no_data_event(&self) {
        self.data_logged.set(true);
    }

    pub(crate) fn event_token(&self) -> Option<evlog::TxnToken> {
        (self.depth.get() > 0 && self.log.borrow().is_some())
            .then(|| evlog::TxnToken(self.log_serial.get()))
    }

    pub fn active(&self) -> bool {
        self.depth.get() > 0
    }

    pub fn depth(&self) -> u32 {
        self.depth.get()
    }

    pub fn poisoned(&self) -> bool {
        self.depth.get() > 0 && self.poisoned.get()
    }

    pub fn id(&self) -> Option<u64> {
        (self.depth.get() > 0).then(|| self.id.get())
    }

    pub(crate) fn serial(&self) -> Option<u64> {
        (self.depth.get() > 0).then(|| self.serial.get())
    }

    pub fn was_rolled_back(&self, id: u64) -> bool {
        holds(&self.rolled_back, id)
    }

    pub fn was_rolled_back_clean(&self, id: u64) -> bool {
        holds(&self.clean_rollbacks, id)
    }

    pub fn has_writer(&self) -> bool {
        match self.writer.try_borrow() {
            Ok(w) => w.is_some(),
            Err(_) => true,
        }
    }

    pub fn begin(&self) {
        let depth = self.depth.get();
        if depth == 0 {
            let id = self.last_id.get().saturating_add(1);
            self.last_id.set(id);
            self.id.set(id);
            self.poisoned.set(false);
            self.first_error.borrow_mut().take();
            self.serial.set(
                SERIALS
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                    .saturating_add(1),
            );
            self.log_serial.set(self.serial.get());
            self.wrote.set(false);
            self.data_logged.set(false);
            if let Some(log) = &*self.log.borrow() {
                self.begun_logged.set(true);
                log.sink.begin_txn(
                    evlog::TxnToken(self.serial.get()),
                    log.event("_$Transaction$_.Begin"),
                );
            }
        }
        self.depth.set(depth.saturating_add(1));
        self.levels.borrow_mut().push(Level::Write);
    }

    pub(crate) fn begin_unlogged(&self) {
        let outermost = self.depth.get() == 0;
        let log = if outermost {
            self.log.borrow_mut().take()
        } else {
            None
        };
        self.begin();
        if let Some(log) = log {
            *self.log.borrow_mut() = Some(log);
        }
        self.unlogged.set(true);
    }

    pub(crate) fn end_unlogged(&self) {
        self.unlogged.set(false);
    }

    pub fn begin_with(&self, control: Option<LockControl>) {
        if self.depth.get() == 0 {
            self.control.set(control);
        }
        self.begin();
    }

    pub fn begin_explicit(&self, control: Option<LockControl>) {
        self.begin_with(control);
        self.name_level(Level::Script);
    }

    pub(crate) fn begin_form(&self, by_client: bool) {
        self.begin();
        self.name_level(if by_client {
            Level::Form
        } else {
            Level::FormByCode
        });
    }

    fn name_level(&self, level: Level) {
        if let Some(top) = self.levels.borrow_mut().last_mut() {
            *top = level;
        }
    }

    pub fn innermost_explicit(&self) -> bool {
        self.depth.get() > 0
            && matches!(
                self.levels.borrow().last(),
                Some(Level::Script | Level::Form | Level::FormByCode)
            )
    }

    pub(crate) fn of_platform(&self) -> bool {
        let levels = self.levels.borrow();
        self.depth.get() > 0
            && !levels.contains(&Level::Script)
            && (self.platform.get() || levels.contains(&Level::Form))
    }

    pub(crate) fn set_platform(&self, on: bool) -> bool {
        self.platform.replace(on)
    }

    pub fn control(&self) -> Option<LockControl> {
        if self.depth.get() > 0 {
            self.control.get()
        } else {
            None
        }
    }

    pub fn lock(
        &self,
        table: &Arc<LockTable>,
        key: &str,
        mode: LockMode,
        wait: Duration,
    ) -> Result<(), Conflict> {
        let owner = {
            let mut held = self.held.try_borrow_mut().map_err(|_| Conflict)?;
            held.get_or_insert_with(|| table.new_owner()).owner()
        };
        table.acquire(owner, key, mode, wait)
    }

    pub fn lock_owner(&self) -> Option<crate::locks::OwnerId> {
        self.held
            .try_borrow()
            .ok()
            .and_then(|held| held.as_ref().map(crate::locks::Held::owner))
    }

    pub fn holds_locks(&self) -> bool {
        self.held
            .try_borrow()
            .is_ok_and(|held| held.as_ref().is_some_and(Held::holds_any))
    }

    pub fn commit(&self, env: &(impl TxnEnv + ?Sized)) -> Result<Commit, TxnError> {
        let depth = self.depth.get();
        if depth == 0 {
            return Err(TxnError::NotActive);
        }
        if depth > 1 {
            self.depth.set(depth - 1);
            self.levels.borrow_mut().pop();
            return Ok(Commit::Inner);
        }
        let writer = self.take_writer()?;
        let id = self.id.get();
        let poisoned = self.poisoned.get();
        let first_error = self.first_error.borrow_mut().take();
        let mut refused = self.refused_commit.borrow_mut().take();
        if self.options_changed.get() && refused.is_none() {
            refused = Some("версия функциональных опций не записана".into());
        }
        self.reset();
        if poisoned {
            let wrote = writer.is_some();
            drop(writer);
            let why = first_error.unwrap_or_else(|| "not noted".to_string());
            eprintln!(
                "yellowcode: a transaction with an error in it is rolled back at its commit, the first error: {why}"
            );
            self.undone.replace(Some(why));
            self.mark_rolled_back(id);
            self.ended(true);
            if wrote {
                env.txn_data_changed();
            }
            return Ok(Commit::RolledBack);
        }
        if let Some(what) = refused {
            let wrote = writer.is_some();
            drop(writer);
            self.mark_rolled_back(id);
            self.ended(true);
            if wrote {
                env.txn_data_changed();
            }
            return Err(TxnError::Unsupported(what));
        }
        self.undone.take();
        let Some(writer) = writer else {
            self.ended(false);
            return Ok(Commit::Committed);
        };
        match writer.commit() {
            Ok(()) => {
                env.txn_data_changed();
                self.ended(false);
                Ok(Commit::Committed)
            }
            Err(e) => {
                self.mark_rolled_back(id);
                self.ended(true);
                env.txn_data_changed();
                Err(TxnError::Store(e))
            }
        }
    }

    pub fn rollback(&self, env: &(impl TxnEnv + ?Sized)) -> Result<Rollback, TxnError> {
        self.end_in_rollback(env, false)
    }

    pub fn rollback_by_script(&self, env: &(impl TxnEnv + ?Sized)) -> Result<Rollback, TxnError> {
        self.end_in_rollback(env, true)
    }

    fn end_in_rollback(
        &self,
        env: &(impl TxnEnv + ?Sized),
        script: bool,
    ) -> Result<Rollback, TxnError> {
        let depth = self.depth.get();
        if depth == 0 {
            return Err(TxnError::NotActive);
        }
        if depth > 1 {
            self.depth.set(depth - 1);
            self.levels.borrow_mut().pop();
            self.poisoned.set(true);
            return Ok(Rollback::Inner);
        }
        let writer = self.take_writer()?;
        let id = self.id.get();
        let poisoned = self.poisoned.get();
        self.reset();
        self.mark_rolled_back(id);
        if script && !poisoned {
            mark(&self.clean_rollbacks, id);
        }
        let wrote = writer.is_some();
        drop(writer);
        self.ended(true);
        if wrote {
            env.txn_data_changed();
        }
        Ok(Rollback::Ended)
    }

    pub fn on_rollback(&self, undo: impl FnOnce() + 'static) -> bool {
        if self.depth.get() == 0 {
            return false;
        }
        match self.undo.try_borrow_mut() {
            Ok(mut registered) => {
                registered.push(Box::new(undo));
                true
            }
            Err(_) => false,
        }
    }

    pub fn poison(&self) {
        if self.depth.get() > 0 {
            self.poisoned.set(true);
        }
    }

    pub fn note_error(&self, text: impl FnOnce() -> String) {
        if self.depth.get() == 0 || self.first_error.borrow().is_some() {
            return;
        }
        let text = text();
        self.first_error.replace(Some(text));
    }

    pub fn take_undone(&self) -> Option<String> {
        self.undone.take()
    }

    pub(crate) fn note_failure(&self, ex: &mut bsl_vm::Execution, e: &bsl_vm::CallError) {
        self.note_error(|| crate::errors::told(ex, e));
    }

    pub fn failure(&self) -> Option<String> {
        self.poisoned().then(|| {
            self.first_error
                .borrow()
                .clone()
                .unwrap_or_else(|| "причина не отмечена".to_string())
        })
    }

    pub fn refuse_commit(&self, what: String) {
        if self.depth.get() == 0 {
            return;
        }
        if let Ok(mut slot) = self.refused_commit.try_borrow_mut()
            && slot.is_none()
        {
            *slot = Some(what);
        }
    }

    pub(crate) fn options_changed_in(&self, key: crate::fo_version::Written) {
        if self.depth.get() > 0 {
            self.options_changed.set(true);
            let mut keys = self.option_keys.borrow_mut();
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }

    pub(crate) fn option_keys(&self) -> Vec<crate::fo_version::Written> {
        self.option_keys.borrow().clone()
    }

    pub(crate) fn options_pending(&self) -> bool {
        self.depth.get() > 0 && self.options_changed.get()
    }

    pub(crate) fn options_written(&self) {
        self.options_changed.set(false);
        self.option_keys.borrow_mut().clear();
    }

    pub fn check(&self) -> Result<(), TxnError> {
        if self.poisoned() {
            Err(TxnError::Poisoned)
        } else {
            Ok(())
        }
    }

    pub fn with_write<R>(
        &self,
        env: &(impl TxnEnv + ?Sized),
        f: impl FnOnce(&mut dyn WriteTxn) -> StoreResult<R>,
    ) -> Result<R, TxnError> {
        if self.depth.get() == 0 {
            return Err(TxnError::NotActive);
        }
        self.check()?;
        if !self.unlogged.get() {
            self.wrote.set(true);
        }
        let mut slot = self.writer.try_borrow_mut().map_err(|_| TxnError::InUse)?;
        if slot.is_none() {
            match env.txn_writer() {
                Ok(w) => {
                    writer_opened();
                    *slot = Some(w);
                }
                Err(e) => {
                    drop(slot);
                    if matches!(e, StoreError::WriterBusy) {
                        self.poison();
                    }
                    return Err(TxnError::Store(e));
                }
            }
        }
        let Some(w) = slot.as_mut() else {
            return Err(TxnError::InUse);
        };
        let result = f(&mut **w);
        drop(slot);
        env.txn_data_changed();
        result.map_err(TxnError::Store)
    }

    pub(crate) fn finish(&self, env: &(impl TxnEnv + ?Sized)) -> u32 {
        let open = self.depth.get();
        let id = self.id.get();
        let writer = self.take_writer().unwrap_or(None);
        self.reset();
        let wrote = writer.is_some();
        drop(writer);
        if open > 0 {
            if wrote {
                eprintln!(
                    "yellowcode: the call ended with a transaction of its code open, what was written in it is rolled back"
                );
            }
            self.mark_rolled_back(id);
            self.ended(true);
        } else {
            self.ended(false);
        }
        if wrote {
            env.txn_data_changed();
        }
        open
    }

    pub(crate) fn view(&self, env: &(impl TxnEnv + ?Sized)) -> Result<View<'_>, TxnError> {
        self.check()?;
        match self.writer.try_borrow_mut() {
            Ok(guard) => {
                if let Ok(own) = RefMut::filter_map(guard, Option::as_mut) {
                    return Ok(View::Own(own));
                }
            }
            Err(_) => {
                return self
                    .writer_ref()
                    .map(|w| View::Lent(Lent(w)))
                    .ok_or(TxnError::InUse);
            }
        }
        env.txn_reader()
            .map(View::Snapshot)
            .map_err(TxnError::Store)
    }

    pub(crate) fn writer_ref(&self) -> Option<Ref<'_, Box<dyn WriteTxn>>> {
        Ref::filter_map(self.writer.try_borrow().ok()?, Option::as_ref).ok()
    }

    fn take_writer(&self) -> Result<Option<Box<dyn WriteTxn>>, TxnError> {
        let mut slot = self.writer.try_borrow_mut().map_err(|_| TxnError::InUse)?;
        let writer = slot.take();
        if writer.is_some() {
            writer_closed();
        }
        Ok(writer)
    }

    fn reset(&self) {
        if let Ok(mut slot) = self.refused_commit.try_borrow_mut() {
            *slot = None;
        }
        self.depth.set(0);
        self.levels.borrow_mut().clear();
        self.poisoned.set(false);
        self.first_error.borrow_mut().take();
        self.id.set(0);
        self.control.set(None);
        self.options_changed.set(false);
        self.option_keys.borrow_mut().clear();
        self.serial.set(0);
    }

    fn ended(&self, rolled_back: bool) {
        if let Some(log) = &*self.log.borrow()
            && self.begun_logged.replace(false)
        {
            let token = evlog::TxnToken(self.log_serial.get());
            if self.wrote.get() && !self.data_logged.get() {
                eprintln!(
                    "yellowcode: a transaction wrote the base without an event in the event log, of a kind not compared with 1C"
                );
            }
            let (status, name) = if rolled_back {
                (evlog::TxStatus::RolledBack, "_$Transaction$_.Rollback")
            } else {
                (evlog::TxStatus::Committed, "_$Transaction$_.Commit")
            };
            log.sink.end_txn(token, status, log.event(name));
        }
        if rolled_back {
            self.run_undo();
        } else {
            self.forget_undo();
        }
        if let Ok(mut held) = self.held.try_borrow_mut() {
            drop(held.take());
        }
    }

    fn run_undo(&self) {
        let undo = self
            .undo
            .try_borrow_mut()
            .map(|mut registered| std::mem::take(&mut *registered))
            .unwrap_or_default();
        for undo in undo.into_iter().rev() {
            undo();
        }
    }

    fn forget_undo(&self) {
        if let Ok(mut registered) = self.undo.try_borrow_mut() {
            registered.clear();
        }
    }

    fn mark_rolled_back(&self, id: u64) {
        mark(&self.rolled_back, id);
    }
}

fn mark(ranges: &RefCell<Vec<(u64, u64)>>, id: u64) {
    if id == 0 {
        return;
    }
    let Ok(mut ranges) = ranges.try_borrow_mut() else {
        return;
    };
    match ranges.last_mut() {
        Some((_, last)) if last.checked_add(1) == Some(id) => *last = id,
        _ => ranges.push((id, id)),
    }
}

fn holds(ranges: &RefCell<Vec<(u64, u64)>>, id: u64) -> bool {
    ranges.try_borrow().is_ok_and(|ranges| {
        let at = ranges.partition_point(|&(_, last)| last < id);
        ranges.get(at).is_some_and(|&(first, _)| first <= id)
    })
}

pub(crate) enum View<'a> {
    Snapshot(Box<dyn ReadTxn + Send>),
    Own(RefMut<'a, Box<dyn WriteTxn>>),
    Lent(Lent<'a>),
}

pub(crate) struct Lent<'a>(Ref<'a, Box<dyn WriteTxn>>);

impl ReadTxn for Lent<'_> {
    fn enforces_unique(&self, t: TableId, i: IndexId) -> StoreResult<bool> {
        self.0.enforces_unique(t, i)
    }
    fn collated_indexes(&self) -> bool {
        self.0.collated_indexes()
    }
    fn scan(&self, t: TableId) -> StoreResult<RowIter<'_>> {
        self.0.scan(t)
    }
    fn scan_after(&self, t: TableId, after: RowHandle) -> StoreResult<RowIter<'_>> {
        self.0.scan_after(t, after)
    }
    fn range(
        &self,
        t: TableId,
        i: IndexId,
        lo: Bound<&[FieldValue]>,
        hi: Bound<&[FieldValue]>,
        dir: Direction,
    ) -> StoreResult<RowIter<'_>> {
        self.0.range(t, i, lo, hi, dir)
    }
    fn indexes(&self, t: TableId) -> StoreResult<Vec<IndexAccess>> {
        self.0.indexes(t)
    }
    fn index_named(&self, t: TableId, name: &str) -> StoreResult<Option<IndexAccess>> {
        self.0.index_named(t, name)
    }
    fn range_after(
        &self,
        t: TableId,
        i: IndexId,
        lo: Bound<&[FieldValue]>,
        hi: Bound<&[FieldValue]>,
        dir: Direction,
        after: Option<&IndexPosition>,
    ) -> StoreResult<PositionedRows<'_>> {
        self.0.range_after(t, i, lo, hi, dir, after)
    }
    fn get(&self, t: TableId, h: RowHandle) -> StoreResult<Row> {
        self.0.get(t, h)
    }
    fn scan_fields(
        &self,
        t: TableId,
        fields: &[FieldId],
        after: Option<RowHandle>,
    ) -> StoreResult<RowIter<'_>> {
        self.0.scan_fields(t, fields, after)
    }
    fn range_fields(
        &self,
        t: TableId,
        i: IndexId,
        lo: Bound<&[FieldValue]>,
        hi: Bound<&[FieldValue]>,
        dir: Direction,
        fields: &[FieldId],
    ) -> StoreResult<RowIter<'_>> {
        self.0.range_fields(t, i, lo, hi, dir, fields)
    }
    fn get_fields(&self, t: TableId, h: RowHandle, fields: &[FieldId]) -> StoreResult<Row> {
        self.0.get_fields(t, h, fields)
    }
    fn range_after_fields(
        &self,
        t: TableId,
        i: IndexId,
        lo: Bound<&[FieldValue]>,
        hi: Bound<&[FieldValue]>,
        dir: Direction,
        after: Option<&IndexPosition>,
        fields: &[FieldId],
    ) -> StoreResult<PositionedRows<'_>> {
        self.0.range_after_fields(t, i, lo, hi, dir, after, fields)
    }
    fn open_blob(
        &self,
        t: TableId,
        h: RowHandle,
        f: FieldId,
    ) -> StoreResult<Box<dyn ReadSeek + '_>> {
        self.0.open_blob(t, h, f)
    }
    fn row_count_estimate(&self, t: TableId) -> StoreResult<u64> {
        self.0.row_count_estimate(t)
    }
    fn storage_map(&self) -> Option<&StorageMap> {
        self.0.storage_map()
    }
    fn scan_end(&self, t: TableId) -> StoreResult<RowHandle> {
        self.0.scan_end(t)
    }
}

impl View<'_> {
    pub(crate) fn read_memory(&mut self, limit: u64) -> StoreResult<MemoryBudget> {
        match self {
            View::Snapshot(t) => t.read_memory(limit),
            View::Own(_) | View::Lent(_) => {
                MemoryBudget::try_new(Limits::new(limit)).map_err(StoreError::from_budget)
            }
        }
    }

    pub(crate) fn txn(&mut self) -> &mut dyn ReadTxn {
        match self {
            View::Snapshot(t) => {
                let r: &mut dyn ReadTxn = &mut **t;
                r
            }
            View::Own(w) => {
                let r: &mut dyn ReadTxn = &mut ***w;
                r
            }
            View::Lent(w) => w,
        }
    }

    pub(crate) fn is_own(&self) -> bool {
        matches!(self, View::Own(_) | View::Lent(_))
    }

    pub(crate) fn into_snapshot(self) -> Option<Box<dyn ReadTxn + Send>> {
        match self {
            View::Snapshot(t) => Some(t),
            View::Own(_) | View::Lent(_) => None,
        }
    }
}
