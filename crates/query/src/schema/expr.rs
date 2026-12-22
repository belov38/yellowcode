use super::types;
use crate::query_obj::member;
use bsl_prim::Str;
use bsl_stdlib::bind::arg_str;
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use query_syntax::ast::{Expr, ExprKind, FuncArgs};
use std::any::Any;
use std::rc::Rc;

pub struct QueryExpression {
    ty: TypeIdx,
    text: Str,
    aggregate: Option<bool>,
    place: Option<FieldPlace>,
}

#[derive(Clone)]
pub(crate) struct FieldPlace {
    pub state: Rc<super::State>,
    pub query: query_builder::ops::QueryRef,
    pub op: usize,
    pub column: usize,
}

impl QueryExpression {
    pub(crate) fn construct(
        ex: &mut Execution,
        args: &mut [Arg],
        ty: TypeIdx,
    ) -> CallResult<Value> {
        let text = arg_str(ex, args.first())?;
        Ok(Value::Object(Rc::new(Self {
            ty,
            text,
            aggregate: None,
            place: None,
        })))
    }

    pub(crate) fn value(text: &str, aggregate: Option<bool>) -> Value {
        Self::placed(text, aggregate, None)
    }

    pub(crate) fn placed(text: &str, aggregate: Option<bool>, place: Option<FieldPlace>) -> Value {
        match types().expression {
            Some(ty) => Value::Object(Rc::new(Self {
                ty,
                text: Str::from(text),
                aggregate,
                place,
            })),
            None => Value::from(text),
        }
    }

    pub(crate) fn place(&self) -> Option<&FieldPlace> {
        self.place.as_ref()
    }

    pub fn text(&self) -> String {
        self.text.to_string_lossy()
    }
}

pub(crate) fn arg_text(ex: &mut Execution, a: Option<&Arg>, param: usize) -> CallResult<String> {
    let v = bsl_stdlib::bind::arg_value(ex, a)?;
    match &v {
        Value::String(s) => Ok(s.to_string_lossy()),
        Value::Object(o) => match o.as_any().downcast_ref::<QueryExpression>() {
            Some(e) => Ok(e.text()),
            None => Err(HostError::not_implemented(
                "ВыражениеСхемыЗапроса",
                "значение этого типа как выражение (доступное поле)",
            )
            .into()),
        },
        _ => Err(bsl_stdlib::bind::type_mismatch(param).into()),
    }
}

pub(crate) fn has_aggregate(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Func { func, args, .. } => {
            func.is_aggregate() || matches!(args, FuncArgs::List(a) if a.iter().any(has_aggregate))
        }
        ExprKind::Paren(x)
        | ExprKind::Unary { expr: x, .. }
        | ExprKind::Cast { expr: x, .. }
        | ExprKind::Deref { expr: x, .. } => has_aggregate(x),
        ExprKind::Chain { first, rest } => {
            has_aggregate(first) || rest.iter().any(|o| has_aggregate(&o.expr))
        }
        ExprKind::Compare { l, r, .. } => has_aggregate(l) || has_aggregate(r),
        ExprKind::In { l, .. } | ExprKind::IsNull { l, .. } | ExprKind::Refs { l, .. } => {
            has_aggregate(l)
        }
        ExprKind::Between { l, lo, hi, .. } => {
            has_aggregate(l) || has_aggregate(lo) || has_aggregate(hi)
        }
        ExprKind::Like { l, pattern, .. } => has_aggregate(l) || has_aggregate(pattern),
        ExprKind::Case {
            operand,
            whens,
            else_,
            ..
        } => {
            operand.as_deref().is_some_and(has_aggregate)
                || whens
                    .iter()
                    .any(|w| has_aggregate(&w.cond) || has_aggregate(&w.then))
                || else_.as_deref().is_some_and(has_aggregate)
        }
        _ => false,
    }
}

impl HostObject for QueryExpression {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(HostError::not_implemented("ВыражениеСхемыЗапроса", member(self.ty, m, false)).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(HostError::not_implemented("ВыражениеСхемыЗапроса", member(self.ty, m, false)).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member(self.ty, m, true) {
            "ContainsAggregateFunction" => {
                let agg = match self.aggregate {
                    Some(a) => a,
                    None => {
                        let text = self.text();
                        match query_syntax::parse_expr(&text, query_syntax::ParseMode::Query) {
                            Ok(t) => query_syntax::with_deep_stack(t.max_depth, move || {
                                let r = has_aggregate(&t.expr);
                                drop(t);
                                r
                            }),
                            Err(_) => false,
                        }
                    }
                };
                Ok(Value::Bool(agg))
            }
            name => Err(HostError::not_implemented("ВыражениеСхемыЗапроса", name).into()),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(self.text.clone()))
    }
}
