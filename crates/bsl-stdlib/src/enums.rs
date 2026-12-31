use crate::bind::msg;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind, Registry,
    SharedObject, SharedValue, TypeId, Value,
};
use platform_catalog::{Context, EnumValueInfo, TypeIdx, TypeInfo, TypeKind, catalog};
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const NOT_HERE: [&str; 8] = [
    "ErrorCategory",
    "Chars",
    "WebColors",
    "StyleColors",
    "StyleFonts",
    "WindowsFonts",
    "PaletteColors",
    "WindowsColors",
];

pub(crate) fn register(reg: &mut Registry) {
    let c = catalog();
    for (i, info) in c.types().iter().enumerate() {
        let Ok(i) = u16::try_from(i) else { break };
        if managed_here(info) {
            reg.system_enum(TypeIdx(i), manager(TypeIdx(i), enum_member));
        }
    }
}

pub fn register_client(reg: &mut Registry) {
    let c = catalog();
    for (i, info) in c.types().iter().enumerate() {
        let Ok(i) = u16::try_from(i) else { break };
        if client_only(info) {
            reg.system_enum(TypeIdx(i), manager(TypeIdx(i), enum_member));
        }
    }
}

fn client_only(info: &TypeInfo) -> bool {
    info.kind == TypeKind::Enum
        && info.avail.has(Context::ThinClient)
        && !info.values.is_empty()
        && !NOT_HERE.contains(&info.id.as_str())
        && !managed_here(info)
}

pub(crate) fn managed_here(info: &TypeInfo) -> bool {
    info.kind == TypeKind::Enum
        && (info.avail.has(Context::Server) || info.enum_global)
        && !info.values.is_empty()
        && !NOT_HERE.contains(&info.id.as_str())
}

fn member_fn(t: TypeIdx) -> Option<MemberValue> {
    let info = catalog().types().get(usize::from(t.0))?;
    if info.id == "Chars" {
        return Some(crate::symbols::char_member);
    }
    managed_here(info).then_some(enum_member as MemberValue)
}

pub(crate) fn type_by_id(id: &str) -> Option<TypeIdx> {
    static BY_ID: OnceLock<HashMap<&'static str, TypeIdx>> = OnceLock::new();
    let map = BY_ID.get_or_init(|| {
        let types = catalog().types();
        let mut map = HashMap::with_capacity(types.len());
        for (i, info) in types.iter().enumerate() {
            let Ok(idx) = u16::try_from(i) else { break };
            map.entry(info.id.as_str()).or_insert(TypeIdx(idx));
        }
        map
    });
    map.get(id).copied()
}

pub(crate) type MemberValue = fn(TypeIdx, usize) -> Option<Value>;

pub(crate) fn manager(t: TypeIdx, value: MemberValue) -> bsl_vm::GlobalProp {
    Arc::new(move |_| Ok(Value::Object(Rc::new(Manager { t, value }))))
}

fn enum_member(t: TypeIdx, i: usize) -> Option<Value> {
    let info = catalog().types().get(usize::from(t.0))?;
    let member = info.values.get(i)?;
    if member.ordinal.is_none() && info.values.iter().any(|v| v.ordinal.is_some()) {
        return None;
    }
    let index = u32::try_from(i).ok()?;
    Some(Value::Object(Rc::new(EnumValue { t, index })))
}

pub fn enum_value(t: TypeIdx, name: &str) -> Option<Value> {
    member_fn(t)?(t, find_value(t, name)?)
}

pub fn unfilled_value(t: TypeId) -> Option<Value> {
    static BY_TYPE: OnceLock<HashMap<TypeId, (TypeIdx, &'static str)>> = OnceLock::new();
    let (t, name) = BY_TYPE
        .get_or_init(|| {
            let mut map = HashMap::new();
            for (i, info) in catalog().types().iter().enumerate() {
                let Ok(i) = u16::try_from(i) else { break };
                let given = match info.name_en.as_str() {
                    "AccountType" => Some("АктивноПассивный"),
                    "FileNamesEncodingInArchiveFile" => Some("Авто"),
                    _ => None,
                };
                let first = info.values.iter().find(|v| match given {
                    Some(name) => v.name_ru == name,
                    None => v.ordinal == Some(0),
                });
                if let Some(v) = first {
                    let i = TypeIdx(i);
                    map.insert(TypeId::of_catalog(i), (i, v.name_ru.as_str()));
                }
            }
            map
        })
        .get(&t)?;
    enum_value(*t, name)
}

const OLD_NAMES: &[(&str, &str, &str, &str)] = &[
    (
        "UsualGroupRepresentation",
        "Линия",
        "Line",
        "WeakSeparation",
    ),
    (
        "UsualGroupRepresentation",
        "РамкаГруппы",
        "GroupBox",
        "StrongSeparation",
    ),
    (
        "UsualGroupRepresentation",
        "Отступ",
        "Margin",
        "NormalSeparation",
    ),
];

fn find_value(t: TypeIdx, name: &str) -> Option<usize> {
    if let Some(i) = catalog().find_enum_value(t, name) {
        return Some(i);
    }
    let ty = catalog().type_info(t).name_en.as_str();
    let folded = bsl_prim::fold_name(name);
    OLD_NAMES
        .iter()
        .find(|(e, ru, en, _)| {
            *e == ty && (bsl_prim::fold_name(ru) == folded || bsl_prim::fold_name(en) == folded)
        })
        .and_then(|(_, _, _, value)| catalog().find_enum_value(t, value))
}

pub fn client_enum_value(t: TypeIdx, name: &str) -> Option<Value> {
    let info = catalog().types().get(usize::from(t.0))?;
    if !client_only(info) {
        return None;
    }
    enum_member(t, catalog().find_enum_value(t, name)?)
}

pub fn as_enum_value(v: &Value) -> Option<&EnumValue> {
    v.as_object()?.as_any().downcast_ref::<EnumValue>()
}

pub struct EnumValue {
    t: TypeIdx,
    index: u32,
}

impl EnumValue {
    pub fn type_idx(&self) -> TypeIdx {
        self.t
    }

    pub fn index(&self) -> usize {
        self.index as usize
    }

    pub fn ordinal(&self) -> i32 {
        self.info()
            .and_then(|v| v.ordinal)
            .unwrap_or(self.index as i32)
    }

    fn info(&self) -> Option<&'static EnumValueInfo> {
        value_info(self.t, self.index())
    }

    pub fn name_ru(&self) -> &'static str {
        self.info().map_or("", |v| v.name_ru.as_str())
    }

    pub fn name_en(&self) -> &'static str {
        self.info().map_or("", |v| v.name_en.as_str())
    }
}

fn value_info(t: TypeIdx, i: usize) -> Option<&'static EnumValueInfo> {
    catalog().types().get(usize::from(t.0))?.values.get(i)
}

fn value_name(t: TypeIdx, i: usize) -> &'static str {
    value_info(t, i).map_or("", |v| v.name_ru.as_str())
}

fn no_field(name: &str) -> HostError {
    HostError::key(msg::PROP_NOT_FOUND).with_arg(name).raw()
}

fn member_name(t: TypeIdx, m: MemberId) -> &'static str {
    value_name(t, usize::try_from(m.0).unwrap_or(usize::MAX))
}

impl HostObject for EnumValue {
    fn session_edges(&self, _: &mut dyn bsl_vm::SessionEdges) -> bool {
        true
    }
    fn session_transfer_supported(&self) -> bool {
        true
    }
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn session_transfer(
        &self,
        out: &mut dyn bsl_vm::SessionExport,
    ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, Exception> {
        out.reserve(std::mem::size_of::<crate::session::Leaf<SharedEnum>>() as u64)?;
        Ok(Some(Box::new(crate::session::Leaf {
            value: SharedEnum {
                t: self.t,
                index: self.index,
            },
            restore_bytes: crate::collections::retained_rc_size::<Self>(),
        })))
    }
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(no_field(member_name(self.t, m)).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(no_field(member_name(self.t, m)).into())
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::key(msg::METHOD_NOT_FOUND)
            .with_arg(member_name(self.t, m))
            .raw()
            .into())
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        if let Some(i) = self.info()
            && !catalog().type_info(self.t).enum_global
            && i.presentation_ru.as_deref() == Some(self.name_ru())
            && i.presentation_en.as_deref() == Some(self.name_ru())
        {
            return Ok(Some(Str::from(match ex.script_variant() {
                platform_catalog::messages::Lang::Ru => self.name_ru(),
                platform_catalog::messages::Lang::En => self.name_en(),
            })));
        }
        if let Some(s) = self.info().and_then(|i| match ex.lang() {
            platform_catalog::messages::Lang::Ru => i.presentation_ru.as_deref(),
            platform_catalog::messages::Lang::En => i.presentation_en.as_deref(),
        }) {
            return Ok(Some(Str::from(s)));
        }
        if let Some(s) = crate::json::enum_presentation(self.t, self.name_en(), ex.lang()) {
            return Ok(Some(s));
        }
        if let Some(s) = crate::xml::enum_presentation(self.t, self.name_en(), ex.lang()) {
            return Ok(Some(s));
        }
        if let Some(s) = crate::binary::byte_order_presentation(self.t, self.name_en(), ex.lang()) {
            return Ok(Some(s));
        }
        if let Some(s) = crate::binary::function_presentation(self.t, self.name_en(), ex.lang()) {
            return Ok(Some(s));
        }
        if let Some(s) =
            crate::ui::enum_presentation(self.t, self.name_ru(), self.name_en(), ex.lang())
        {
            return Ok(Some(s));
        }
        Ok(Some(Str::from(match ex.script_variant() {
            platform_catalog::messages::Lang::Ru => self.name_ru(),
            platform_catalog::messages::Lang::En => self.name_en(),
        })))
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(self.ordinal())
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<EnumValue>()?;
        let guid = |t| catalog().type_info(t).guid;
        let same_type = o.t == self.t || guid(self.t).is_some_and(|g| Some(g) == guid(o.t));
        Some(same_type && o.ordinal() == self.ordinal())
    }

    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(SharedEnum {
            t: self.t,
            index: self.index,
        })))
    }
}

struct SharedEnum {
    t: TypeIdx,
    index: u32,
}

impl SharedObject for SharedEnum {
    fn to_value(&self, _ex: &mut Execution) -> Result<Value, Exception> {
        Ok(Value::Object(Rc::new(EnumValue {
            t: self.t,
            index: self.index,
        })))
    }
}

struct Manager {
    t: TypeIdx,
    value: MemberValue,
}

fn walk(t: TypeIdx) -> Option<&'static [usize]> {
    static WALK: OnceLock<HashMap<TypeIdx, Vec<usize>>> = OnceLock::new();
    let walk = WALK.get_or_init(|| {
        let lines: HashMap<&str, &str> = include_str!("enum_walk.txt")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once(' '))
            .collect();
        let mut map = HashMap::with_capacity(lines.len());
        for (i, info) in catalog().types().iter().enumerate() {
            let Ok(i) = u16::try_from(i) else { break };
            let Some(numbers) = lines.get(info.name_ru.as_str()) else {
                continue;
            };
            if info.kind != TypeKind::Enum {
                continue;
            }
            let order: Option<Vec<usize>> = numbers
                .split(',')
                .map(|n| {
                    let n = n.parse().ok()?;
                    info.values.iter().position(|v| v.ordinal == Some(n))
                })
                .collect();
            if let Some(order) = order {
                map.insert(TypeIdx(i), order);
            }
        }
        map
    });
    walk.get(&t).map(Vec::as_slice)
}

impl Manager {
    fn walk_refused(&self) -> bsl_vm::CallError {
        HostError::not_implemented(&catalog().type_info(self.t).name_ru, "Для Каждого").into()
    }

    fn member(&self, m: MemberId) -> CallResult<Value> {
        let i = usize::try_from(m.0).unwrap_or(usize::MAX);
        (self.value)(self.t, i).ok_or_else(|| no_field(value_name(self.t, i)).into())
    }
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.member(m)
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let name = value_name(self.t, usize::try_from(m.0).unwrap_or(usize::MAX));
        Err(HostError::key(msg::PROP_NOT_WRITABLE)
            .with_arg(name)
            .raw()
            .into())
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::key(msg::METHOD_NOT_FOUND)
            .with_arg(member_name(self.t, m))
            .raw()
            .into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let i = find_value(self.t, name)?;
        let info = catalog().type_info(self.t);
        if info.values.get(i)?.ordinal.is_none() && info.values.iter().any(|v| v.ordinal.is_some())
        {
            return None;
        }
        u32::try_from(i).ok().map(MemberId)
    }

    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let name = match key {
            Value::String(s) => s.to_string_lossy(),
            other => ex.present(other)?.to_string_lossy(),
        };
        match self.find_member(&name) {
            Some(m) => self.member(m),
            None => Err(no_field(&name).into()),
        }
    }

    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(walk(self.t).map_or(1, <[usize]>::len))
    }

    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        match walk(self.t).and_then(|w| w.get(i)) {
            Some(i) => self.member(MemberId(u32::try_from(*i).unwrap_or(u32::MAX))),
            None => Err(self.walk_refused()),
        }
    }

    fn iter_keys(&self, _ex: &mut Execution) -> CallResult<Option<Vec<Value>>> {
        match walk(self.t) {
            Some(_) => Ok(None),
            None => Err(self.walk_refused()),
        }
    }
}
