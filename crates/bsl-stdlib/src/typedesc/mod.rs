mod cast;
mod order;
mod qualifiers;
mod xdto;
use crate::bind::{arg_value, type_mismatch, value_mismatch};
use crate::collections::{method_name, not_implemented, property_name};
use crate::enums::type_by_id;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, Registry, Runtime,
    SharedObject, SharedValue, TypeId, TypeIdx, TypeImpl, Value,
};
pub use cast::cast_value;
pub(crate) use cast::{lazy_instance, new_instance};
use qualifiers::Qualifier;
pub use qualifiers::{
    AllowedLength, AllowedSign, BinaryQualifiers, DateParts, DateQualifiers, NumberQualifiers,
    StringQualifiers,
};
use std::{any::Any, rc::Rc, sync::Arc};
pub(crate) use xdto::codecs as xdto_codecs;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeDescription {
    types: Vec<TypeId>,
    keeps_undefined: bool,
    number: Option<NumberQualifiers>,
    string: Option<StringQualifiers>,
    date: Option<DateQualifiers>,
    binary: Option<BinaryQualifiers>,
    sets: Vec<String>,
}
impl TypeDescription {
    pub(crate) fn session_copy(&self) -> Result<Self, std::collections::TryReserveError> {
        Ok(Self {
            types: crate::session::copy(&self.types)?,
            keeps_undefined: self.keeps_undefined,
            number: self.number,
            string: self.string,
            date: self.date,
            binary: self.binary,
            sets: self.sets.clone(),
        })
    }

    pub(crate) fn with_sets(mut self, sets: Vec<String>) -> Self {
        self.sets = sets;
        self
    }

    pub(crate) fn sets(&self) -> &[String] {
        &self.sets
    }
    pub(crate) fn backing_bytes(&self) -> u64 {
        (self.types.capacity() as u64)
            .saturating_mul(std::mem::size_of::<TypeId>() as u64)
            .saturating_add(self.sets.iter().map(|s| s.capacity() as u64).sum::<u64>())
    }
    pub fn new(
        types: &[TypeId],
        number: Option<NumberQualifiers>,
        string: Option<StringQualifiers>,
        date: Option<DateQualifiers>,
        binary: Option<BinaryQualifiers>,
        rt: &Runtime,
    ) -> Self {
        let mut types: Vec<_> = types
            .iter()
            .copied()
            .filter(|t| *t != TypeId::UNDEFINED)
            .collect();
        order::sort(&mut types, rt);
        types.dedup();
        let mut td = Self {
            types,
            keeps_undefined: false,
            number,
            string,
            date,
            binary,
            sets: Vec::new(),
        };
        td.normalize();
        td
    }

    pub fn from_type_array(
        types: &[TypeId],
        number: Option<NumberQualifiers>,
        string: Option<StringQualifiers>,
        date: Option<DateQualifiers>,
        binary: Option<BinaryQualifiers>,
        rt: &Runtime,
    ) -> Self {
        let mut td = Self::new(types, number, string, date, binary, rt);
        td.keeps_undefined = true;
        td
    }

    fn normalize(&mut self) {
        if !self.contains(TypeId::NUMBER) || self.number == Some(NumberQualifiers::default()) {
            self.number = None;
        }
        if !self.contains(TypeId::STRING) || self.string == Some(StringQualifiers::default()) {
            self.string = None;
        }
        if !self.contains(TypeId::DATE) || self.date == Some(DateQualifiers::default()) {
            self.date = None;
        }
        if !self.contains(TypeId::of_catalog(idx("BinaryData")))
            || self.binary == Some(BinaryQualifiers::default())
        {
            self.binary = None;
        }
    }
    pub fn types(&self) -> &[TypeId] {
        &self.types
    }
    pub fn contains(&self, t: TypeId) -> bool {
        self.types.contains(&t) || (t == TypeId::UNDEFINED && self.types.len() >= 2)
    }
    pub fn number(&self) -> NumberQualifiers {
        self.number.unwrap_or_default()
    }
    pub fn string(&self) -> StringQualifiers {
        self.string.unwrap_or_default()
    }
    pub fn date(&self) -> DateQualifiers {
        self.date.unwrap_or_default()
    }
    pub fn binary(&self) -> BinaryQualifiers {
        self.binary.unwrap_or_default()
    }
}

#[allow(
    clippy::expect_used,
    reason = "standard types are an embedded catalog invariant"
)]
pub(crate) fn idx(id: &str) -> TypeIdx {
    type_by_id(id).expect("standard type in the embedded catalog")
}

pub fn new_type_description(td: TypeDescription) -> Value {
    Value::Object(Rc::new(td))
}
pub fn type_description_of(v: &Value) -> Option<TypeDescription> {
    Some(
        v.as_object()?
            .as_any()
            .downcast_ref::<TypeDescription>()?
            .clone(),
    )
}

impl HostObject for TypeDescription {
    fn session_edges(&self, _: &mut dyn bsl_vm::SessionEdges) -> bool {
        true
    }
    fn session_transfer_supported(&self) -> bool {
        true
    }
    fn session_transfer(
        &self,
        out: &mut dyn bsl_vm::SessionExport,
    ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, Exception> {
        out.reserve(
            self.backing_bytes()
                .saturating_add(std::mem::size_of::<Self>() as u64),
        )?;
        Ok(Some(Box::new(SessionType(
            self.session_copy().map_err(|_| out.memory_error())?,
        ))))
    }
    fn retained_changes_watched(&self) -> bool {
        true
    }
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        visit.bytes(self.backing_bytes())?;
        Ok(true)
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(idx("TypeDescription"))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Ok(match property_name(idx("TypeDescription"), m) {
            Some("NumberQualifiers") => Qualifier::Number(self.number()).value(),
            Some("StringQualifiers") => Qualifier::String(self.string()).value(),
            Some("DateQualifiers") => Qualifier::Date(self.date()).value(),
            Some("BinaryDataQualifiers") => Qualifier::Binary(self.binary()).value(),
            _ => return Err(not_implemented(idx("TypeDescription"), m).into()),
        })
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(idx("TypeDescription"), m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match method_name(idx("TypeDescription"), m) {
            Some("Types") => {
                ex.reserve(self.types.len() as u64 * 32)?;
                Ok(crate::new_array(
                    self.types.iter().copied().map(Value::Type).collect(),
                ))
            }
            Some("ContainsType") => {
                let Value::Type(t) = arg_value(ex, args.first())? else {
                    return Err(type_mismatch(1).into());
                };
                Ok(Value::Bool(self.contains(t)))
            }
            Some("AdjustValue") => {
                let v = arg_value(ex, args.first())?;
                Ok(cast_value(ex, self, v)?)
            }
            _ => Err(not_implemented(idx("TypeDescription"), m).into()),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let mut parts = Vec::new();
        for t in &self.types {
            parts.push(ex.present(&Value::Type(*t))?.to_string_lossy());
        }
        let text = parts.join(", ");
        ex.reserve(text.len() as u64 * 2)?;
        Ok(Some(Str::from(text)))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Self>()
                .is_some_and(|o| o == self),
        )
    }
    fn boost_hash(&self) -> Option<i32> {
        Some(
            self.types
                .iter()
                .fold(0i32, |h, t| h.wrapping_mul(37).wrapping_add(t.0 as i32)),
        )
    }
    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(self.clone())))
    }
}

struct SessionType(TypeDescription);
impl bsl_vm::SessionObject for SessionType {
    fn retained_memory(&self, visit: &mut dyn bsl_vm::RetainedMemory) -> Result<(), Exception> {
        visit.bytes(self.0.backing_bytes())
    }
    fn create(
        &self,
        ex: &mut Execution,
        _: &mut bsl_vm::SessionImports,
    ) -> Result<Value, Exception> {
        Ok(new_type_description(
            self.0.session_copy().map_err(|_| ex.out_of_memory())?,
        ))
    }
    fn fill(&self, _: &mut Execution, _: &Value, _: Vec<Value>) -> Result<(), Exception> {
        Ok(())
    }
    fn clear(&self, _: &Value) {}
    fn restore_bytes(&self, _: usize) -> u64 {
        self.0
            .backing_bytes()
            .saturating_add(bsl_vm::session_shared_bytes::<TypeDescription>())
    }
}
impl SharedObject for TypeDescription {
    fn to_value(&self, _: &mut Execution) -> Result<Value, Exception> {
        Ok(new_type_description(self.clone()))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    reg.type_impl(
        idx("TypeDescription"),
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
    qualifiers::register(reg);
}

fn type_list(ex: &mut Execution, v: &Value, param: usize) -> CallResult<Vec<TypeId>> {
    match v {
        Value::Undefined => Ok(Vec::new()),
        Value::String(s) => {
            let mut out = Vec::new();
            for name in s
                .to_string_lossy()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let types = ex.runtime().types();
                let known = types.by_name(name).filter(|t| {
                    types.app_type(*t).is_some()
                        || types.catalog_type(*t).is_some_and(|i| {
                            let info = platform_catalog::catalog().type_info(i);
                            info.accepts_type_name(name).unwrap_or_else(|| {
                                info.avail.has(platform_catalog::Context::Server)
                            })
                        })
                });
                let Some(t) = known else {
                    return Err(value_mismatch(param).with_arg(name).into());
                };
                out.push(t);
            }
            Ok(out)
        }
        _ => {
            if let Some(td) = type_description_of(v) {
                return Ok(td.types);
            }
            let Some(items) = crate::array_items(v) else {
                return Err(type_mismatch(param).into());
            };
            let types = items
                .into_iter()
                .map(|v| {
                    if let Value::Type(t) = v {
                        Ok(t)
                    } else {
                        Err(type_mismatch(param))
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(types)
        }
    }
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 7 {
        return Err(
            HostError::not_implemented("ОписаниеТипов", "Новый: больше семи параметров").into(),
        );
    }
    let first = arg_value(ex, args.first())?;
    let base = type_description_of(&first);
    let mut types = type_list(ex, &first, 1)?;
    let start = if base.is_some() {
        let add = arg_value(ex, args.get(1))?;
        let sub = arg_value(ex, args.get(2))?;
        let add = type_list(ex, &add, 2)?;
        let sub = type_list(ex, &sub, 3)?;
        types.extend(add);
        types.retain(|t| !sub.contains(t));
        3
    } else {
        1
    };
    let mut td =
        base.unwrap_or_else(|| TypeDescription::new(&[], None, None, None, None, ex.runtime()));
    td.types = types;
    td.sets = Vec::new();
    td.types.retain(|t| *t != TypeId::UNDEFINED);
    order::sort(&mut td.types, ex.runtime());
    td.types.dedup();
    for (index, arg) in args.iter().enumerate().skip(start) {
        let v = arg_value(ex, Some(arg))?;
        if matches!(v, Value::Undefined) {
            continue;
        }
        let Some(q) = Qualifier::of(&v) else {
            return Err(type_mismatch(index + 1).into());
        };
        match q {
            Qualifier::Number(n) => td.number = Some(*n),
            Qualifier::String(s) => td.string = Some(*s),
            Qualifier::Date(d) => td.date = Some(*d),
            Qualifier::Binary(b) => td.binary = Some(*b),
        }
    }
    td.normalize();
    Ok(new_type_description(td))
}

impl TypeDescription {
    pub(crate) fn retained(
        &self,
        a: &mut impl crate::collections::accounting::Charge,
    ) -> crate::collections::accounting::Result<()> {
        a.vector(&self.types)
    }
}
