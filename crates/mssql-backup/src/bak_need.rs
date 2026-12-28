use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek},
};

use crate::{
    bak_checksum::PAGE_SIZE,
    bak_footprint::{self, Class, Treatment, Units},
    bak_logrec::{self, LogRecord},
    bak_logscan::{self, Context, End, Operation, TransactionId},
    bak_read::{PageBytes, PageSource},
    bak_redo::{self, Kept},
    bak_txn, bak_undo,
    media::{Lsn, MediaInfo},
};

const STEP: u64 = 256 << 20;

pub(crate) fn as_limit(bytes: u64) -> String {
    let with_room = bytes.saturating_add(bytes / 10);
    format!("{}MiB", with_room.div_ceil(STEP).max(1) * (STEP >> 20))
}

struct Page {
    held: Option<Lsn>,
    kept: usize,
    formats: u32,
}

struct Done {
    lsn: Lsn,
    page: u32,
    length: u32,
    kept: Option<u32>,
}

#[derive(Default)]
struct Live {
    undo: usize,
    links: usize,
    done: Vec<Done>,
    put: (u32, usize),
}

#[derive(Default)]
struct Tally {
    named: HashSet<u32>,
    pages: HashMap<u32, Page>,
    early: HashSet<u32>,
    live: HashMap<TransactionId, Live>,
    ended: usize,
    redo: usize,
    most_redo: usize,
    undo: usize,
    most_undo: usize,
    links: usize,
    most_links: usize,
}

impl Tally {
    fn record(
        &mut self,
        record: &LogRecord<'_>,
        units: &Units,
        in_window: bool,
        held: &mut dyn FnMut(u32) -> Option<Lsn>,
    ) {
        let id = record.transaction;
        if matches!(
            record.operation,
            Operation::CommitXact | Operation::AbortXact
        ) {
            let live = self.live.remove(&id).unwrap_or_default();
            self.undo = self.undo.saturating_sub(live.undo);
            self.links = self.links.saturating_sub(live.links);
            self.ended += 1;
            return;
        }
        let mut back: Vec<Done> = Vec::new();
        if record.is_compensation()
            && let Some(live) = self.live.get_mut(&id)
        {
            while live
                .done
                .last()
                .is_some_and(|done| done.lsn > record.previous)
            {
                back.extend(live.done.pop());
            }
        }
        let kept = if in_window {
            self.page(record, units, &back, held)
        } else {
            None
        };
        if id.is_none() {
            return;
        }
        let carries_page = record.operation.carries_page();
        let cost = if carries_page {
            bak_undo::entry_cost(record, units)
        } else {
            0
        };
        let page = record.page.map(|target| target.page.page);
        if let Some(page) = page.filter(|_| !in_window && cost > 0) {
            self.early.insert(page);
        }
        let live = self.live.entry(id).or_default();
        live.undo += cost;
        live.links += 1;
        if let Some(page) = page.filter(|_| carries_page && !record.is_compensation()) {
            live.done.push(Done {
                lsn: record.lsn,
                page,
                length: u32::try_from(record.length).unwrap_or(u32::MAX),
                kept,
            });
        }
        self.undo += cost;
        self.links += 1;
        self.most_undo = self.most_undo.max(self.undo);
        self.most_links = self.most_links.max(self.links);
    }

    fn page(
        &mut self,
        record: &LogRecord<'_>,
        units: &Units,
        back: &[Done],
        held: &mut dyn FnMut(u32) -> Option<Lsn>,
    ) -> Option<u32> {
        let page = record
            .page
            .map(|target| target.page)
            .filter(|page| page.file == bak_footprint::DATA_FILE)?;
        if self.named.insert(page.page) {
            self.redo += bak_redo::NAMED_COST;
        }
        let moved = self.moved(record);
        let mut kept = None;
        let treatment = bak_footprint::treatment(record, units);
        if matches!(treatment, Treatment::Outside(_))
            && record.operation == Operation::FormatPage
            && let Some(state) = self.pages.get_mut(&page.page)
        {
            let gone = std::mem::take(&mut state.kept);
            self.redo = self.redo.saturating_sub(gone) + bak_redo::PLANNED_COST;
            state.formats += 1;
        }
        if let Treatment::Redo(class) = treatment {
            let redo = &mut self.redo;
            let state = self.pages.entry(page.page).or_insert_with(|| {
                *redo += bak_redo::PLANNED_COST;
                Page {
                    held: held(page.page),
                    kept: 0,
                    formats: 0,
                }
            });
            if state.held.is_none_or(|lsn| record.lsn > lsn) {
                if record.operation == Operation::FormatPage {
                    *redo = redo.saturating_sub(std::mem::take(&mut state.kept));
                    state.formats += 1;
                }
                let mut cost = Kept::cost_of(record.length) + moved;
                for done in back {
                    let shared = done.page == page.page && done.kept == Some(state.formats);
                    let length = usize::try_from(done.length).unwrap_or(usize::MAX);
                    cost += Kept::cost_of(if shared { 0 } else { length });
                }
                state.kept += cost;
                *redo += cost;
                kept = Some(state.formats);
            } else if class == Class::Pfs {
                *redo += bak_redo::dropped_cost(record);
            }
        }
        self.most_redo = self.most_redo.max(self.redo);
        kept
    }

    fn moved(&mut self, record: &LogRecord<'_>) -> usize {
        if record.transaction.is_none() || record.context != Context::Clustered {
            return 0;
        }
        let page = record.page.map_or(0, |target| target.page.page);
        match record.operation {
            Operation::InsertRows if !record.is_compensation() => {
                let live = self.live.entry(record.transaction).or_default();
                let (of, cost) = &mut live.put;
                if *of != page {
                    (*of, *cost) = (page, 0);
                }
                *cost += bak_redo::rows_cost(record);
                0
            }
            Operation::DeleteSplit => self
                .live
                .get_mut(&record.transaction)
                .map_or(0, |live| std::mem::take(&mut live.put).1),
            _ => 0,
        }
    }

    fn budget(&self) -> u64 {
        let bytes = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
        let transactions =
            (self.most_links * bak_txn::LINK_COST).max(self.ended * bak_txn::ENDED_COST);
        [
            (self.most_redo, 4),
            ((self.pages.len() + self.early.len()) * PAGE_SIZE, 4),
            (self.most_undo, 8),
            (transactions, 16),
        ]
        .into_iter()
        .map(|(part, share)| bytes(part).saturating_mul(share))
        .max()
        .unwrap_or_default()
    }
}

pub(crate) fn budget_of_window<R: Read + Seek, S: PageSource>(
    log: &mut R,
    media: &MediaInfo,
    units: &Units,
    source: &mut S,
    limits: bak_logscan::Limits,
) -> Option<u64> {
    let header = media.header.as_ref()?;
    let mut tally = Tally::default();
    let mut copy: Box<PageBytes> = Box::new([0; PAGE_SIZE]);
    bak_logscan::scan_window(
        log,
        &media.log_regions,
        header.first_lsn,
        header.last_lsn,
        limits,
        End::AtLastLsnOrFileEnd,
        |record| {
            let Ok(parsed) = bak_logrec::parse(record) else {
                return;
            };
            let in_window = record.lsn >= header.first_lsn;
            tally.record(&parsed, units, in_window, &mut |page| {
                bak_redo::held_lsn(source, page, &mut copy)
                    .ok()
                    .flatten()
                    .filter(|lsn| *lsn <= header.last_lsn)
            });
        },
    )
    .ok()?;
    Some(tally.budget())
}
