use crate::bind::{arg_number, arg_value, is_given, key_error, msg};
use crate::collections::{ctor_not_implemented, method_name, not_implemented, type_name};
use bsl_lib::random::Generator;
use bsl_prim::{Number, Str};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

struct RandomNumberGenerator {
    ty: TypeIdx,
    hash: i32,
    g: RefCell<Generator>,
}

fn entropy() -> [u8; 32] {
    rand::random()
}

fn seed_of(n: &Number) -> Option<u32> {
    let t = n.trunc_to_i64_saturating();
    if t == i64::MAX || t == i64::MIN {
        return None;
    }
    Some(t as u32)
}

fn ctor(ty: TypeIdx, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 1 {
        return Err(ctor_not_implemented(ty).into());
    }
    let g = if is_given(args.first()) {
        let Value::Number(n) = arg_value(ex, args.first())? else {
            return Err(HostError::not_implemented(
                "ГенераторСлучайныхЧисел",
                "начальное значение не числом",
            )
            .into());
        };
        match seed_of(&n) {
            Some(seed) => Generator::seeded(seed),
            None => {
                return Err(HostError::not_implemented(
                    "ГенераторСлучайныхЧисел",
                    "начальное значение вне 64-битного целого",
                )
                .into());
            }
        }
    } else {
        Generator::from_entropy(entropy(), rand::random())
    };
    Ok(Value::Object(Rc::new(RandomNumberGenerator {
        ty,
        hash: bsl_vm::creation_number() as i32,
        g: RefCell::new(g),
    })))
}

fn bound(
    ex: &mut Execution,
    a: Option<&Arg>,
    param: usize,
    field: &str,
    default: u32,
) -> CallResult<u32> {
    if !is_given(a) {
        return Ok(default);
    }
    let n = arg_number(ex, a, param)?;
    if n.is_negative() || n > Number::from_u64(u64::from(u32::MAX)) {
        return Err(key_error(msg::RANDOM_BOUND, vec![field.to_string()], String::new()).into());
    }
    Ok(n.trunc_to_i64_saturating() as u32)
}

impl RandomNumberGenerator {
    fn random_number(
        &self,
        ex: &mut Execution,
        member: MemberId,
        args: &[Arg],
    ) -> CallResult<Value> {
        if args.len() > 2 {
            return Err(not_implemented(self.ty, member).into());
        }
        let en = matches!(ex.env().interface_language(), bsl_vm::Lang::En);
        let lo = bound(
            ex,
            args.first(),
            1,
            if en {
                "BottomRange"
            } else {
                "НижняяГраница"
            },
            0,
        )?;
        let hi = bound(
            ex,
            args.get(1),
            2,
            if en {
                "UpperRange"
            } else {
                "ВерхняяГраница"
            },
            u32::MAX,
        )?;
        let n = self.g.borrow_mut().number(lo, hi, entropy);
        Ok(Value::Number(Number::from_u64(u64::from(n))))
    }
}

impl HostObject for RandomNumberGenerator {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, member: MemberId) -> CallResult<Value> {
        Err(not_implemented(self.ty, member).raw().into())
    }
    fn set(&self, _: &mut Execution, member: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(self.ty, member).raw().into())
    }
    fn call(&self, ex: &mut Execution, member: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match method_name(self.ty, member) {
            Some("RandomNumber") => self.random_number(ex, member, args),
            _ => Err(not_implemented(self.ty, member).into()),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.ty)))
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }
}

pub(crate) fn register(reg: &mut Registry) {
    let Some(ty) = catalog().find_type("RandomNumberGenerator") else {
        return;
    };
    reg.type_impl(
        ty,
        TypeImpl {
            ctor: Some(Arc::new(move |ex, args| ctor(ty, ex, args))),
        },
    );
}
