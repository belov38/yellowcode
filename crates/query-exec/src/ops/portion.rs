use std::cmp::Ordering;

use query_ir::{ExecError, PExpr};

use super::sort::{SKey, desc_flags};
use super::{BoxOp, Cx, Op, row_bytes};
use crate::source::Row;

pub struct Portion<'a> {
    fast: BoxOp<'a>,
    slow: BoxOp<'a>,
    keys: Vec<(PExpr, bool)>,
    n: usize,
    state: State,
    held: u64,
}

enum State {
    Start,
    Checked(std::vec::IntoIter<(Row, u64)>),
    Slow(usize),
}

impl<'a> Portion<'a> {
    pub fn new(
        fast: BoxOp<'a>,
        slow: BoxOp<'a>,
        keys: Vec<(PExpr, bool)>,
        n: usize,
    ) -> Portion<'a> {
        Portion {
            fast,
            slow,
            keys,
            n,
            state: State::Start,
            held: 0,
        }
    }

    fn check(&mut self, cx: &mut Cx<'a>) -> Result<Option<Vec<(Row, u64)>>, ExecError> {
        let desc = desc_flags(&self.keys);
        let mut rows = Vec::new();
        let mut last: Option<SKey> = None;
        let mut distinct = true;
        while rows.len() <= self.n
            && let Some(row) = self.fast.next(cx)?
        {
            cx.tick()?;
            let key = SKey::of(&self.keys, &desc, &row, cx)?;
            if last.as_ref().map(|l| l.cmp(&key)) == Some(Ordering::Equal) {
                distinct = false;
                break;
            }
            let bytes = row_bytes(&row);
            cx.mem.grow(bytes)?;
            self.held += bytes;
            last = Some(key);
            rows.push((row, bytes));
        }
        self.fast.close(cx);
        if !distinct {
            cx.mem.shrink(std::mem::take(&mut self.held));
            return Ok(None);
        }
        for (_, bytes) in rows.drain(self.n.min(rows.len())..) {
            cx.mem.shrink(bytes);
            self.held = self.held.saturating_sub(bytes);
        }
        Ok(Some(rows))
    }
}

impl<'a> Op<'a> for Portion<'a> {
    fn close(&mut self, cx: &mut Cx<'a>) {
        cx.mem.shrink(std::mem::take(&mut self.held));
        self.fast.close(cx);
        self.slow.close(cx);
    }

    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if let State::Start = self.state {
            self.state = match self.check(cx)? {
                Some(rows) => State::Checked(rows.into_iter()),
                None => State::Slow(0),
            };
        }
        match &mut self.state {
            State::Checked(rows) => Ok(rows.next().map(|(row, bytes)| {
                cx.mem.shrink(bytes);
                self.held = self.held.saturating_sub(bytes);
                row
            })),
            State::Slow(given) if *given < self.n => {
                *given += 1;
                self.slow.next(cx)
            }
            _ => Ok(None),
        }
    }
}
