use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use crate::error::{ErrorInfo, Exception, FatalKind};
use crate::exec::{self, Frame, MethodRef};
use crate::object::{CallResult, HostObject};
use crate::place::Arg;
use crate::runtime::Execution;
use crate::types::{MemberId, TypeId};
use crate::value::Value;
use crate::{HostError, Str};

const TYPE_NAME: &str = "Обещание";

#[derive(Clone)]
enum State {
    Pending,
    Done(Value),
    Failed(Rc<ErrorInfo>),
}

pub type Outcome = Result<Value, Rc<ErrorInfo>>;

pub struct Promise {
    state: RefCell<State>,
    ty: TypeId,
}

impl Promise {
    fn pending(ty: TypeId) -> Rc<Promise> {
        Rc::new(Promise {
            state: RefCell::new(State::Pending),
            ty,
        })
    }

    fn outcome(&self) -> Option<Outcome> {
        match &*self.state.borrow() {
            State::Pending => None,
            State::Done(v) => Some(Ok(v.clone())),
            State::Failed(e) => Some(Err(e.clone())),
        }
    }
}

impl HostObject for Promise {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(HostError::key("bsl:IDS_RTE_VALPROP_NOTFOUND").into())
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::key("bsl:IDS_RTE_VALPROP_NOTFOUND").into())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::key("bsl:IDS_RTE_VALPROP_NOTFOUND").into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

fn promise_of(v: &Value) -> Option<Rc<Promise>> {
    let Value::Object(o) = v else {
        return None;
    };
    let any: Rc<dyn Any> = o.clone();
    any.downcast::<Promise>().ok()
}

fn value_of(p: &Rc<Promise>) -> Value {
    Value::Object(p.clone())
}

pub(crate) struct Suspended {
    waits: Rc<Promise>,
    frame: Frame,
    stack: Vec<Value>,
}

pub struct Resumable {
    waits: Rc<Promise>,
    frame: Frame,
    stack: Vec<Value>,
    outcome: Outcome,
}

fn method_of(frame: &Frame) -> (String, String) {
    let name = match frame.method {
        MethodRef::Method(i) => frame
            .module
            .methods
            .get(i as usize)
            .map_or_else(String::new, |m| m.name.name.to_string()),
        MethodRef::Body | MethodRef::Fragment => String::new(),
    };
    (frame.module.name.clone(), name)
}

impl Resumable {
    pub fn method(&self) -> (String, String) {
        method_of(&self.frame)
    }
}

#[derive(Default)]
pub(crate) struct Waiting {
    suspended: Vec<Suspended>,
    ready: VecDeque<Resumable>,
}

fn promise_type(ex: &Execution) -> TypeId {
    ex.runtime()
        .registry()
        .catalog
        .find_type(TYPE_NAME)
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

pub(crate) fn for_frame(ex: &Execution) -> Rc<Promise> {
    Promise::pending(promise_type(ex))
}

pub(crate) fn settle(ex: &mut Execution, p: &Rc<Promise>, outcome: Outcome) -> bool {
    {
        let mut s = p.state.borrow_mut();
        if !matches!(*s, State::Pending) {
            return false;
        }
        *s = match &outcome {
            Ok(v) => State::Done(v.clone()),
            Err(e) => State::Failed(e.clone()),
        };
    }
    wake(ex, p, &outcome);
    true
}

fn wake(ex: &mut Execution, p: &Rc<Promise>, outcome: &Outcome) {
    let w = &mut ex.exec.waiting;
    let mut i = 0;
    while i < w.suspended.len() {
        if Rc::ptr_eq(&w.suspended[i].waits, p) {
            let s = w.suspended.remove(i);
            w.ready.push_back(Resumable {
                waits: s.waits,
                frame: s.frame,
                stack: s.stack,
                outcome: outcome.clone(),
            });
        } else {
            i += 1;
        }
    }
}

pub(crate) fn settled_value(ex: &mut Execution, p: Rc<Promise>, outcome: Outcome) -> Value {
    settle(ex, &p, outcome);
    value_of(&p)
}

pub(crate) enum Awaited {
    Value(Value),
    Suspend(Rc<Promise>),
}

pub(crate) fn await_value(v: Value) -> Awaited {
    match promise_of(&v) {
        Some(p) => Awaited::Suspend(p),
        None => Awaited::Value(v),
    }
}

pub(crate) fn suspend(ex: &mut Execution, waits: Rc<Promise>) -> Result<Value, Exception> {
    let Some(top) = ex.exec.frames.last() else {
        return Err(exec::internal("no frame"));
    };
    if top.promise.is_none() {
        return Err(exec::internal(
            "Ждать of a pending promise outside of an Асинх method",
        ));
    }
    if top.reuse.is_some() || matches!(top.method, MethodRef::Fragment) {
        return Err(exec::fatal(
            FatalKind::Later {
                what: "Ждать in a reused method or a fragment",
                stage: "client asynchronous methods",
            },
            "Ждать of a pending promise in a method whose result is reused, or in Выполнить, is not supported"
                .into(),
        ));
    }
    let base = ex.exec.frames.last().map_or(0, |f| f.base);
    if ex
        .exec
        .stack
        .get(base..)
        .unwrap_or_default()
        .iter()
        .any(exec::refers_to_slot)
    {
        return Err(exec::fatal(
            FatalKind::Later {
                what: "Ждать inside the arguments of a call by reference",
                stage: "client asynchronous methods",
            },
            "Ждать inside the arguments of a call that takes a variable by reference is not supported".into(),
        ));
    }
    let Some(mut frame) = ex.exec.frames.pop() else {
        return Err(exec::internal("no frame"));
    };
    let Some(own) = frame.promise.clone() else {
        return Err(exec::internal("no promise"));
    };
    let stack = ex.exec.stack.split_off(base);
    frame.sp_base -= frame.base;
    frame.base = 0;
    let settled = waits.outcome();
    ex.exec.waiting.suspended.push(Suspended {
        waits: waits.clone(),
        frame,
        stack,
    });
    if let Some(o) = settled {
        wake(ex, &waits, &o);
    }
    Ok(value_of(&own))
}

impl Execution {
    pub fn new_promise(&mut self) -> Value {
        value_of(&Promise::pending(promise_type(self)))
    }

    pub fn settle_promise(&mut self, v: &Value, outcome: Outcome) -> bool {
        match promise_of(v) {
            Some(p) => settle(self, &p, outcome),
            None => false,
        }
    }

    pub fn is_promise(v: &Value) -> bool {
        promise_of(v).is_some()
    }

    pub fn promise_outcome(v: &Value) -> Option<Outcome> {
        promise_of(v).and_then(|p| p.outcome())
    }

    pub fn take_ready(&mut self) -> Option<Resumable> {
        self.exec.waiting.ready.pop_front()
    }

    pub fn suspended_frames(&self) -> usize {
        self.exec.waiting.suspended.len()
    }

    pub fn suspended_methods(&self) -> Vec<(String, String)> {
        self.exec
            .waiting
            .suspended
            .iter()
            .map(|s| method_of(&s.frame))
            .collect()
    }

    fn awaited(&self, p: &Rc<Promise>) -> bool {
        let w = &self.exec.waiting;
        w.suspended.iter().any(|s| Rc::ptr_eq(&s.waits, p))
            || w.ready.iter().any(|r| Rc::ptr_eq(&r.waits, p))
    }

    pub fn drop_suspended(&mut self) {
        let w = std::mem::take(&mut self.exec.waiting);
        crate::teardown(|| drop(w));
    }

    pub fn resume(&mut self, r: Resumable) -> Result<Option<Rc<ErrorInfo>>, Exception> {
        let Resumable {
            waits: _,
            mut frame,
            stack,
            outcome,
        } = r;
        let own = frame.promise.clone();
        let floor = self.exec.frames.len();
        let base = self.exec.stack.len();
        let used =
            self.exec.frames.last().map_or(0, |f| f.used) + u64::from(self.opts.weights.call);
        if used > self.opts.stack_limit || floor >= self.opts.max_depth as usize {
            return Err(self.stack_overflow());
        }
        frame.base = base;
        frame.sp_base += base;
        frame.used = used;
        self.exec.stack.extend(stack);
        self.exec.frames.push(frame);
        match outcome {
            Ok(v) => {
                self.exec.stack.push(v);
                if let Some(f) = self.exec.frames.last_mut() {
                    f.pc += 1;
                }
            }
            Err(info) => match exec::catch_from(self, floor, &info) {
                exec::Caught::Handler => {}
                exec::Caught::Returned(_) => return Ok(self.unseen(own)),
                exec::Caught::No => return Err(Exception::Catchable(info)),
            },
        }
        exec::run_until_return(self, floor)?;
        Ok(self.unseen(own))
    }

    fn unseen(&self, own: Option<Rc<Promise>>) -> Option<Rc<ErrorInfo>> {
        let p = own?;
        match p.outcome() {
            Some(Err(e)) if !self.awaited(&p) => Some(e),
            _ => None,
        }
    }
}
