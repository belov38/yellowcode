use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use query_ir::QValue;

use super::{MemBudget, OwnedCharge};
use crate::key::Key;

const LIMIT: u64 = 4 << 20;
const TRIAL: u64 = 1024;
const ENTRY: u64 = 256;

pub(crate) type CellAt = (usize, u16);

pub(crate) fn cell_of<'v>(
    (level, col): CellAt,
    outer: &'v [super::Row],
    row: &'v [QValue],
) -> Option<&'v QValue> {
    let of = match level.cmp(&outer.len()) {
        std::cmp::Ordering::Less => outer.get(level)?.as_slice(),
        std::cmp::Ordering::Equal => row,
        std::cmp::Ordering::Greater => return None,
    };
    of.get(usize::from(col))
}

#[derive(Default)]
pub(crate) struct Reads(RefCell<BTreeSet<CellAt>>);

impl Reads {
    pub(crate) fn note(&self, at: CellAt) {
        let mut cells = self.0.borrow_mut();
        if !cells.contains(&at) {
            cells.insert(at);
        }
    }

    fn take(&self) -> BTreeSet<CellAt> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
}

#[derive(PartialEq, Eq, Hash)]
enum Cell {
    Null,
    Undefined,
    Bool(bool),
    Number(bsl_prim::Number),
    Text(query_ir::value::QStr),
    Date(i64),
    Uuid([u8; 16]),
    Ref(u32, [u8; 16]),
}

impl Cell {
    fn of(v: &QValue) -> Option<Cell> {
        Some(match v {
            QValue::Null => Cell::Null,
            QValue::Undefined => Cell::Undefined,
            QValue::Bool(b) => Cell::Bool(*b),
            QValue::Number(n) => Cell::Number(n.clone()),
            QValue::String(s) => Cell::Text(s.clone()),
            QValue::Date(d) => Cell::Date(d.ticks()),
            QValue::Uuid(u) => Cell::Uuid(*u),
            QValue::Ref { table, id } => Cell::Ref(*table, *id),
            _ => return None,
        })
    }

    fn bytes(&self) -> u64 {
        let heap = match self {
            Cell::Text(s) => 2 * s.len_utf16() as u64,
            Cell::Number(n) => 8 * n.size_hint_limbs(),
            _ => 0,
        };
        heap + std::mem::size_of::<Cell>() as u64
    }
}

#[derive(PartialEq, Eq, Hash)]
pub(crate) struct Asked {
    left: Vec<Key>,
    cells: Vec<Cell>,
}

#[derive(Default)]
pub(crate) struct Memo {
    read: BTreeSet<CellAt>,
    answers: HashMap<Asked, Option<bool>>,
    paid: Vec<OwnedCharge>,
    bytes: u64,
    runs: u64,
    recalls: u64,
    full: bool,
    off: bool,
}

impl Memo {
    fn asked<'v>(&self, left: &[Key], at: impl Fn(CellAt) -> Option<&'v QValue>) -> Option<Asked> {
        let cells = (self.read.iter())
            .map(|c| at(*c).and_then(Cell::of))
            .collect::<Option<Vec<_>>>()?;
        Some(Asked {
            left: left.to_vec(),
            cells,
        })
    }

    pub(crate) fn recall<'v>(
        &mut self,
        left: &[Key],
        at: impl Fn(CellAt) -> Option<&'v QValue>,
        level: usize,
        around: Option<&Reads>,
    ) -> Option<Option<bool>> {
        if self.off || self.answers.is_empty() {
            return None;
        }
        let found = *self.answers.get(&self.asked(left, at)?)?;
        self.recalls += 1;
        tell(&self.read, level, around);
        Some(found)
    }

    pub(crate) fn keep<'v>(
        &mut self,
        left: &[Key],
        at: impl Fn(CellAt) -> Option<&'v QValue>,
        reads: &Rc<Reads>,
        answer: Option<bool>,
        (level, around): (usize, Option<&Reads>),
        mem: &MemBudget<'_>,
    ) {
        let read = reads.take();
        tell(&read, level, around);
        if self.off {
            return;
        }
        self.runs += 1;
        if self.runs >= TRIAL && self.recalls < self.runs / 8 {
            self.stop();
            return;
        }
        if !read.is_subset(&self.read) {
            self.read.extend(read);
            self.forget();
        }
        if self.full {
            return;
        }
        let Some(asked) = self.asked(left, at) else {
            return;
        };
        let bytes = ENTRY
            + (asked.left.iter())
                .map(|k| k.0.len() as u64 + std::mem::size_of::<Key>() as u64)
                .sum::<u64>()
            + asked.cells.iter().map(Cell::bytes).sum::<u64>();
        let paid = self.paid.len() as u64 * STEP;
        if self.bytes + bytes > paid {
            let more = paid + STEP <= LIMIT && bytes <= STEP && mem.spares(STEP);
            let Some(charge) = more.then(|| mem.hold_owned(STEP).ok()).flatten() else {
                self.full = true;
                return;
            };
            self.paid.push(charge);
        }
        self.bytes += bytes;
        self.answers.insert(asked, answer);
    }

    fn forget(&mut self) {
        self.answers = HashMap::new();
        self.bytes = 0;
        self.paid.clear();
        self.full = false;
    }

    fn stop(&mut self) {
        self.off = true;
        self.forget();
    }
}

const STEP: u64 = 64 << 10;

fn tell(read: &BTreeSet<CellAt>, level: usize, around: Option<&Reads>) {
    if let Some(around) = around {
        for cell in read.iter().filter(|c| c.0 < level) {
            around.note(*cell);
        }
    }
}
