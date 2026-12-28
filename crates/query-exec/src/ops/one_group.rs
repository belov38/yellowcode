use query_ir::{ExecError, PExpr, QValue};

use super::{BoxOp, Cx, Op, eval, row_bytes};
use crate::source::Row;

pub struct OneGroup<'a> {
    row: BoxOp<'a>,
    input: BoxOp<'a>,
    values: Vec<PExpr>,
    on: PExpr,
    plain: BoxOp<'a>,
    state: State,
}

enum State {
    Start,
    Group(Row, u64),
    Plain,
    Done,
}

impl<'a> OneGroup<'a> {
    pub fn new(
        row: BoxOp<'a>,
        input: BoxOp<'a>,
        values: Vec<PExpr>,
        on: PExpr,
        plain: BoxOp<'a>,
    ) -> OneGroup<'a> {
        OneGroup {
            row,
            input,
            values,
            on,
            plain,
            state: State::Start,
        }
    }

    fn start(&mut self, cx: &mut Cx<'a>) -> Result<State, ExecError> {
        let first = self.row.next(cx)?;
        let more = match &first {
            Some(_) => self.row.next(cx)?.is_some(),
            None => false,
        };
        self.row.close(cx);
        let Some(row) = first else {
            return Ok(State::Done);
        };
        if more {
            return Ok(State::Plain);
        }
        for value in &self.values {
            match eval(value, &row, cx)? {
                QValue::Null => return Ok(State::Done),
                QValue::Ref { .. } | QValue::Bool(_) | QValue::Date(_) => {}
                _ => return Ok(State::Plain),
            }
        }
        let bytes = row_bytes(&row);
        cx.mem.grow(bytes)?;
        Ok(State::Group(row, bytes))
    }
}

impl<'a> Op<'a> for OneGroup<'a> {
    fn close(&mut self, cx: &mut Cx<'a>) {
        if let State::Group(_, bytes) = std::mem::replace(&mut self.state, State::Done) {
            cx.mem.shrink(bytes);
        }
        self.row.close(cx);
        self.input.close(cx);
        self.plain.close(cx);
    }

    fn next(&mut self, cx: &mut Cx<'a>) -> Result<Option<Row>, ExecError> {
        if matches!(self.state, State::Start) {
            self.state = self.start(cx)?;
        }
        match &mut self.state {
            State::Group(row, _) => {
                while let Some(mut found) = self.input.next(cx)? {
                    cx.tick()?;
                    found.extend_from_slice(row);
                    if matches!(eval(&self.on, &found, cx)?, QValue::Bool(true)) {
                        return Ok(Some(found));
                    }
                }
                Ok(None)
            }
            State::Plain => self.plain.next(cx),
            State::Start | State::Done => Ok(None),
        }
    }
}
