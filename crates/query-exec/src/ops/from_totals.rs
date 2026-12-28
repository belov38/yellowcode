use query_ir::ExecError;

use super::{BoxOp, Cx, Op};
use crate::source::Row;
use crate::vt_cache::VtKey;

pub struct FromTotals<'a> {
    fast: BoxOp<'a>,
    plain: BoxOp<'a>,
    key: Option<VtKey>,
    state: State,
}

enum State {
    Start,
    Fast,
    Plain,
}

impl<'a> FromTotals<'a> {
    pub(crate) fn new(fast: BoxOp<'a>, plain: BoxOp<'a>, key: Option<VtKey>) -> FromTotals<'a> {
        FromTotals {
            fast,
            plain,
            key,
            state: State::Start,
        }
    }
}

impl<'a> Op<'a> for FromTotals<'a> {
    fn close(&mut self, cx: &mut Cx<'a>) {
        self.fast.close(cx);
        self.plain.close(cx);
    }

    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if matches!(self.state, State::Start) {
            self.state = State::Plain;
            if !self.key.take().is_some_and(|key| key.is_kept(cx)) {
                let first = self.fast.next(cx);
                let refused = std::mem::take(&mut cx.totals_refused);
                let first = first?;
                if !refused {
                    self.state = State::Fast;
                    return Ok(first);
                }
                self.fast.close(cx);
            }
        }
        match self.state {
            State::Fast => self.fast.next(cx),
            State::Start | State::Plain => self.plain.next(cx),
        }
    }
}
