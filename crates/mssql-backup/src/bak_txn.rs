use std::collections::HashMap;

use crate::{
    bak_logrec::{COMPENSATION, LogRecord, Payload, TransactionKind},
    bak_logscan::{Context, Operation, TransactionId},
    media::Lsn,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_open: usize,
    pub max_records: usize,
    pub max_ended: usize,
}

impl Limits {
    pub const DEFAULT: Limits = Limits {
        max_open: 100_000,
        max_records: 4_000_000,
        max_ended: 4_000_000,
    };

    pub fn within_memory(bytes: usize) -> Limits {
        let half = bytes / 2;
        Limits {
            max_open: Limits::DEFAULT.max_open,
            max_records: half / LINK_COST,
            max_ended: half / ENDED_COST,
        }
    }
}

impl Default for Limits {
    fn default() -> Limits {
        Limits::DEFAULT
    }
}

pub(crate) const LINK_COST: usize = 2 * size_of::<Link>();
pub(crate) const ENDED_COST: usize = 2 * size_of::<(TransactionId, Lsn)>();

pub(crate) const LIMIT_RECORDS: &str = "records of open transactions";
pub(crate) const LIMIT_ENDED: &str = "transactions that ended in the window";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    #[error("the log record {lsn} comes after {previous}: the records are not in order")]
    OutOfOrder { lsn: Lsn, previous: Lsn },
    #[error(
        "the log record {lsn} of the transaction {transaction} names {found} as its previous record, and the transaction's previous record is {expected}"
    )]
    ChainBroken {
        lsn: Lsn,
        transaction: TransactionId,
        expected: Lsn,
        found: Lsn,
    },
    #[error(
        "the end of the transaction {transaction} at {lsn} does not name its beginning {begin} (it names {found})"
    )]
    EndNotAtBegin {
        lsn: Lsn,
        transaction: TransactionId,
        begin: Lsn,
        found: Lsn,
    },
    #[error("the transaction {transaction} begins again at {lsn}")]
    BeginTwice {
        lsn: Lsn,
        transaction: TransactionId,
    },
    #[error("the log record {lsn} belongs to the transaction {transaction}, which ended at {end}")]
    AfterEnd {
        lsn: Lsn,
        transaction: TransactionId,
        end: Lsn,
    },
    #[error("the log record {lsn} ({}) of the transaction {transaction} comes after it was prepared", operation.name())]
    AfterPrepare {
        lsn: Lsn,
        transaction: TransactionId,
        operation: Operation,
    },
    #[error(
        "the compensation {lsn} of the transaction {transaction} names {found} as the record undo goes on with, and the record it undoes leads to {expected}"
    )]
    CompensationOutOfOrder {
        lsn: Lsn,
        transaction: TransactionId,
        expected: Lsn,
        found: Lsn,
    },
    #[error(
        "the compensation {lsn} ({}) of the transaction {transaction} undoes {undone} ({}), which is not a pair that was seen",
        operation.name(), undone_operation.name()
    )]
    Compensation {
        lsn: Lsn,
        transaction: TransactionId,
        operation: Operation,
        undone: Lsn,
        undone_operation: Operation,
    },
    #[error("the compensation {lsn} of the transaction {transaction} has nothing left to undo")]
    NothingToCompensate {
        lsn: Lsn,
        transaction: TransactionId,
    },
    #[error("the window holds more than the transactions or records kept: {0}")]
    Limit(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Active,
    Prepared(Lsn),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Link {
    lsn: Lsn,
    previous: Lsn,
    operation: Operation,
    compensation: bool,
    in_rollback: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndoStep {
    pub lsn: Lsn,
    pub operation: Operation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub id: TransactionId,
    pub begin: Option<Lsn>,
    pub kind: Option<TransactionKind>,
    pub parent: Option<TransactionId>,
    pub name: Option<String>,
    pub state: State,
    pub first: Lsn,
    pub last: Lsn,
    pub records: u64,
    pub compensations: u64,
    pub undo_next: Option<Lsn>,
    links: Vec<Link>,
    rolling_back: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenTransaction {
    pub transaction: Transaction,
    pub undo: Vec<UndoStep>,
    pub undo_complete: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Window {
    pub open: Vec<OpenTransaction>,
    pub committed: u64,
    pub aborted: u64,
    pub begun_before_window: u64,
    pub system_transactions: u64,
    pub compensations: u64,
    pub compensations_unchecked: u64,
    pub savepoints: u64,
}

impl Window {
    pub fn in_doubt(&self) -> impl Iterator<Item = &OpenTransaction> {
        self.open
            .iter()
            .filter(|open| matches!(open.transaction.state, State::Prepared(_)))
    }
}

#[derive(Debug, Default)]
pub struct Transactions {
    limits: Limits,
    live: HashMap<TransactionId, Transaction>,
    ended: HashMap<TransactionId, Lsn>,
    kept: usize,
    last: Option<Lsn>,
    window: Window,
}

fn compensated_by(operation: Operation) -> Result<Option<Operation>, ()> {
    use Operation::{
        BulkExtAllocation, CreateAllocChain, DeleteRows, FormatPage, HobtDdl, HobtDelta,
        InsertRows, InvalidateCache, LockXact, MarkSavepoint, ModifyColumns, ModifyRow, PrepXact,
        RootChange, SetBits, ShrinkNoop,
    };
    match operation {
        InsertRows => Ok(Some(DeleteRows)),
        DeleteRows => Ok(Some(InsertRows)),
        ModifyRow => Ok(Some(ModifyRow)),
        ModifyColumns => Ok(Some(ModifyColumns)),
        HobtDelta => Ok(Some(HobtDelta)),
        MarkSavepoint => Ok(Some(LockXact)),
        SetBits => Ok(Some(SetBits)),
        RootChange => Ok(Some(RootChange)),
        HobtDdl => Ok(Some(HobtDdl)),
        InvalidateCache => Ok(Some(InvalidateCache)),
        FormatPage | PrepXact | CreateAllocChain | LockXact | ShrinkNoop | BulkExtAllocation => {
            Ok(None)
        }
        _ => Err(()),
    }
}

impl Transaction {
    fn new(id: TransactionId, at: Lsn) -> Transaction {
        Transaction {
            id,
            begin: None,
            kind: None,
            parent: None,
            name: None,
            state: State::Active,
            first: at,
            last: at,
            records: 0,
            compensations: 0,
            undo_next: None,
            links: Vec::new(),
            rolling_back: false,
        }
    }

    fn link(&self, lsn: Lsn) -> Option<&Link> {
        self.links
            .binary_search_by_key(&lsn, |link| link.lsn)
            .ok()
            .and_then(|index| self.links.get(index))
    }

    fn next_to_undo(&self, compensation: &LogRecord<'_>) -> Result<Option<Link>, Error> {
        let nothing = || Error::NothingToCompensate {
            lsn: compensation.lsn,
            transaction: self.id,
        };
        let outside = || {
            if self.begin.is_none() {
                Ok(None)
            } else {
                Err(nothing())
            }
        };
        let mut at = self.undo_next;
        loop {
            let Some(lsn) = at else {
                return outside();
            };
            let Some(link) = self.link(lsn).copied() else {
                return outside();
            };
            if link.operation == Operation::BeginXact {
                return Err(nothing());
            }
            if link.compensation {
                at = Some(link.previous);
                continue;
            }
            if (link.in_rollback
                || matches!(
                    link.operation,
                    Operation::InvalidateCache | Operation::MarkSavepoint
                ))
                && (compensated_by(link.operation) != Ok(Some(compensation.operation))
                    || compensation.previous != link.previous)
            {
                at = Some(link.previous);
                continue;
            }
            match compensated_by(link.operation) {
                Ok(None) => at = Some(link.previous),
                Ok(Some(_)) => return Ok(Some(link)),
                Err(()) => {
                    return Err(Error::Compensation {
                        lsn: compensation.lsn,
                        transaction: self.id,
                        operation: compensation.operation,
                        undone: link.lsn,
                        undone_operation: link.operation,
                    });
                }
            }
        }
    }

    fn undo_plan(&self) -> (Vec<UndoStep>, bool) {
        let mut steps = Vec::new();
        let mut at = self.undo_next;
        while let Some(lsn) = at {
            let Some(link) = self.link(lsn) else {
                return (steps, false);
            };
            if link.operation == Operation::BeginXact {
                return (steps, true);
            }
            if link.in_rollback {
                return (steps, false);
            }
            if !link.compensation && matches!(compensated_by(link.operation), Ok(Some(_)) | Err(()))
            {
                steps.push(UndoStep {
                    lsn: link.lsn,
                    operation: link.operation,
                });
            }
            at = Some(link.previous);
        }
        (steps, self.begin.is_some())
    }
}

impl Transactions {
    pub fn new() -> Transactions {
        Transactions::default()
    }

    pub fn within(limits: Limits) -> Transactions {
        Transactions {
            limits,
            ..Transactions::default()
        }
    }

    pub fn record(&mut self, record: &LogRecord<'_>) -> Result<Option<Lsn>, Error> {
        if let Some(previous) = self.last
            && record.lsn <= previous
        {
            return Err(Error::OutOfOrder {
                lsn: record.lsn,
                previous,
            });
        }
        self.last = Some(record.lsn);
        let id = record.transaction;
        if id.is_none() {
            return Ok(None);
        }
        let mut taken_back = None;
        if let Some(end) = self.ended.get(&id) {
            return Err(Error::AfterEnd {
                lsn: record.lsn,
                transaction: id,
                end: *end,
            });
        }
        let operation = record.operation;
        if !self.live.contains_key(&id) {
            if self.live.len() >= self.limits.max_open {
                return Err(Error::Limit("transactions open at once"));
            }
            self.live.insert(id, Transaction::new(id, record.lsn));
            if operation != Operation::BeginXact {
                self.window.begun_before_window += 1;
            }
        }
        let Some(transaction) = self.live.get_mut(&id) else {
            return Err(Error::Limit("transactions open at once"));
        };
        let compensation = record.flag_bits & COMPENSATION != 0;
        let first = transaction.records == 0;
        if operation != Operation::BeginXact && record.previous >= record.lsn {
            return Err(Error::ChainBroken {
                lsn: record.lsn,
                transaction: id,
                expected: transaction.last,
                found: record.previous,
            });
        }
        if let State::Prepared(_) = transaction.state
            && !matches!(operation, Operation::CommitXact | Operation::AbortXact)
        {
            return Err(Error::AfterPrepare {
                lsn: record.lsn,
                transaction: id,
                operation,
            });
        }
        match operation {
            Operation::BeginXact => {
                if !first {
                    return Err(Error::BeginTwice {
                        lsn: record.lsn,
                        transaction: id,
                    });
                }
                transaction.begin = Some(record.lsn);
                if let Payload::BeginXact(begin) = &record.payload {
                    transaction.kind = Some(begin.kind);
                    transaction.parent = begin.parent;
                    transaction.name = Some(begin.name());
                    if begin.kind == TransactionKind::System {
                        self.window.system_transactions += 1;
                    }
                }
            }
            Operation::CommitXact | Operation::AbortXact => {
                let named = match &record.payload {
                    Payload::EndXact(end) => Some(end.begin),
                    _ => None,
                };
                if let Some(begin) = transaction.begin
                    && (record.previous != begin || named != Some(begin))
                {
                    return Err(Error::EndNotAtBegin {
                        lsn: record.lsn,
                        transaction: id,
                        begin,
                        found: if record.previous == begin {
                            named.unwrap_or(record.previous)
                        } else {
                            record.previous
                        },
                    });
                }
                if operation == Operation::CommitXact {
                    self.window.committed += 1;
                } else {
                    self.window.aborted += 1;
                }
                self.kept = self.kept.saturating_sub(transaction.links.len());
                self.live.remove(&id);
                if self.ended.len() >= self.limits.max_ended {
                    return Err(Error::Limit(LIMIT_ENDED));
                }
                self.ended.insert(id, record.lsn);
                return Ok(None);
            }
            _ => {
                if !first && !compensation && record.previous != transaction.last {
                    return Err(Error::ChainBroken {
                        lsn: record.lsn,
                        transaction: id,
                        expected: transaction.last,
                        found: record.previous,
                    });
                }
                if compensation {
                    self.window.compensations += 1;
                    transaction.compensations += 1;
                    match transaction.next_to_undo(record)? {
                        Some(undone) => {
                            if compensated_by(undone.operation) != Ok(Some(operation)) {
                                return Err(Error::Compensation {
                                    lsn: record.lsn,
                                    transaction: id,
                                    operation,
                                    undone: undone.lsn,
                                    undone_operation: undone.operation,
                                });
                            }
                            if record.previous != undone.previous {
                                return Err(Error::CompensationOutOfOrder {
                                    lsn: record.lsn,
                                    transaction: id,
                                    expected: undone.previous,
                                    found: record.previous,
                                });
                            }
                            taken_back = Some(undone.lsn);
                        }
                        None => self.window.compensations_unchecked += 1,
                    }
                }
                if operation == Operation::MarkSavepoint {
                    self.window.savepoints += 1;
                }
                if let Payload::PrepXact(prepare) = &record.payload {
                    if let Some(begin) = transaction.begin
                        && prepare.begin != begin
                    {
                        return Err(Error::EndNotAtBegin {
                            lsn: record.lsn,
                            transaction: id,
                            begin,
                            found: prepare.begin,
                        });
                    }
                    transaction.state = State::Prepared(record.lsn);
                }
            }
        }
        if self.kept >= self.limits.max_records {
            return Err(Error::Limit(LIMIT_RECORDS));
        }
        self.kept += 1;
        let of_pages = matches!(operation, Operation::ModifyRow | Operation::SetBits)
            && matches!(record.context, Context::Pfs | Context::Iam);
        let in_rollback = !compensation && transaction.rolling_back && of_pages;
        transaction.rolling_back = compensation
            || transaction.rolling_back && (of_pages || operation == Operation::InvalidateCache);
        transaction.links.push(Link {
            lsn: record.lsn,
            previous: record.previous,
            operation,
            compensation,
            in_rollback,
        });
        transaction.records += 1;
        transaction.last = record.lsn;
        transaction.undo_next = Some(if compensation {
            record.previous
        } else {
            record.lsn
        });
        Ok(taken_back)
    }

    pub fn finish(mut self) -> Window {
        let mut open: Vec<Transaction> = self.live.into_values().collect();
        open.sort_unstable_by_key(|transaction| transaction.first);
        self.window.open = open
            .into_iter()
            .map(|transaction| {
                let (undo, undo_complete) = transaction.undo_plan();
                OpenTransaction {
                    transaction,
                    undo,
                    undo_complete,
                }
            })
            .collect();
        self.window
    }
}
