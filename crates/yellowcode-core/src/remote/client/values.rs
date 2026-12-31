use std::any::Any;
use std::rc::Rc;

use bsl_prim::{BslDate, Number, Str};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostObject, MemberId, TypeId,
    Value as VmValue,
};
use onec_client::{Array, Date, Decimal, Map, RawValue, Structure, Value};

pub(super) const SERVER_VALUE_RU: &str = "ЗначениеСервера";
pub(super) const SERVER_VALUE_EN: &str = "ServerValue";

pub(super) struct ServerValue {
    pub(super) ty: TypeId,
    pub(super) value: Option<Value>,
    pub(super) what: String,
}

fn not_here(ex: &mut Execution, what: &str, member: &str) -> Exception {
    let t = format!(
        "{what}.{member}: a value of the server is not looked into on this client (not implemented)"
    );
    super::stop(ex, &t, false)
}

const IS_EMPTY: u32 = 0;
const REF_UUID: u32 = 1;

const MAX_DEPTH: usize = 64;

struct SessionServerValue {
    ty: TypeId,
    value: Option<Value>,
    what: String,
}

impl bsl_vm::SessionObject for SessionServerValue {
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<(), Exception> {
        Ok(())
    }
    fn create(
        &self,
        _: &mut Execution,
        _: &mut bsl_vm::SessionImports,
    ) -> Result<VmValue, Exception> {
        Ok(server_value(self.ty, self.value.clone(), &self.what))
    }
    fn fill(&self, _: &mut Execution, _: &VmValue, _: Vec<VmValue>) -> Result<(), Exception> {
        Ok(())
    }
    fn clear(&self, _: &VmValue) {}
    fn restore_bytes(&self, _: usize) -> u64 {
        64
    }
}

impl HostObject for ServerValue {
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
        out.reserve(64)?;
        Ok(Some(Box::new(SessionServerValue {
            ty: self.ty,
            value: self.value.clone(),
            what: self.what.clone(),
        })))
    }
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }
    fn reuse_reference_key(&self) -> Option<[u8; 16]> {
        self.key()
    }
    fn boost_hash(&self) -> Option<i32> {
        self.key()
            .map(|k| i32::from_le_bytes([k[0], k[1], k[2], k[3]]))
    }
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let n = bsl_prim::fold_name(name);
        if matches!(self.value, Some(Value::Ref(_))) && (n == "пустая" || n == "isempty") {
            return Ok(Some(MemberId(IS_EMPTY)));
        }
        if matches!(self.value, Some(Value::Ref(_)))
            && (n == "уникальныйидентификатор" || n == "uuid")
        {
            return Ok(Some(MemberId(REF_UUID)));
        }
        Err(not_here(ex, &self.what, name))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(CallError::Exc(not_here(ex, &self.what, "?")))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(CallError::Exc(not_here(ex, &self.what, "?")))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        match (&self.value, m.0) {
            (Some(Value::Ref(r)), IS_EMPTY) => Ok(VmValue::Bool(r.is_empty())),
            (Some(Value::Ref(r)), REF_UUID) => {
                let units: Vec<u16> = r.uuid().to_string().encode_utf16().collect();
                match bsl_stdlib::values::parse_uuid(&units) {
                    Some(u) => Ok(bsl_stdlib::values::new_uuid(u)),
                    None => Err(CallError::Exc(not_here(
                        ex,
                        &self.what,
                        "УникальныйИдентификатор",
                    ))),
                }
            }
            _ => Err(CallError::Exc(not_here(ex, &self.what, "?"))),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        if let Some(Value::Ref(r)) = &self.value
            && r.is_empty()
        {
            return Ok(Some(Str::from("")));
        }
        if let Some(Value::Ref(r)) = &self.value
            && let Some(t) = presented(ex, r)
        {
            return Ok(Some(Str::from(t.as_str())));
        }
        Ok(Some(Str::from(self.what.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<ServerValue>()?;
        Some(self.value.is_some() && self.value == other.value)
    }
}

impl ServerValue {
    fn key(&self) -> Option<[u8; 16]> {
        match self.value.as_ref()? {
            Value::Ref(r) => {
                let t = r.type_name();
                Some(keyed(&[
                    t.ns().as_bytes(),
                    t.local().as_bytes(),
                    &r.uuid().bytes(),
                ]))
            }
            Value::EnumRef(e) => {
                let t = e.type_name();
                Some(keyed(&[
                    t.ns().as_bytes(),
                    t.local().as_bytes(),
                    e.name().as_bytes(),
                ]))
            }
            _ => None,
        }
    }
}

fn keyed(parts: &[&[u8]]) -> [u8; 16] {
    let half = |seed: u64| {
        let mut h = seed;
        for b in parts.iter().flat_map(|p| p.iter().copied().chain([0])) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
        h.to_le_bytes()
    };
    let (a, b) = (half(0xcbf2_9ce4_8422_2325), half(0x8422_2325_cbf2_9ce4));
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&a);
    out[8..].copy_from_slice(&b);
    out
}

fn presented(ex: &mut Execution, r: &onec_client::Ref) -> Option<String> {
    let d = super::host_data(ex)?;
    let mut b = d.bridge.borrow_mut();
    if let Some(t) = b.run.presented(r) {
        return Some(t.to_string());
    }
    let mut refs = b.run.data_refs();
    if !refs.contains(r) {
        refs.push(r.clone());
    }
    let super::Bridge { session, run, .. } = &mut *b;
    let p = session.presentations(&refs).ok()?;
    run.remember(&p);
    run.presented(r).map(str::to_string)
}

pub(super) fn has_text(ex: &mut Execution, v: &VmValue) -> bool {
    let VmValue::Object(o) = v else {
        return true;
    };
    match o.as_any().downcast_ref::<ServerValue>() {
        None => true,
        Some(s) => match &s.value {
            Some(Value::Ref(r)) => r.is_empty() || presented(ex, r).is_some(),
            _ => false,
        },
    }
}

fn what_of(v: &Value) -> String {
    v.type_name()
        .map_or_else(|| "Неопределено".to_string(), |t| t.to_string())
}

pub(super) struct SourceKeyValue {
    pub(super) ty: TypeId,
    pub(super) register: String,
    pub(super) raw: String,
}

const KEY_IS_EMPTY: MemberId = MemberId(0);

impl HostObject for SourceKeyValue {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        matches!(&*bsl_prim::fold_name(name), "пустой" | "isempty").then_some(KEY_IS_EMPTY)
    }
    fn member_kind(&self, _m: MemberId) -> Option<bsl_vm::MemberKind> {
        Some(bsl_vm::MemberKind::Method {
            is_function: true,
            min_args: 0,
            max_args: Some(0),
        })
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Ok(VmValue::Bool(self.raw.is_empty()))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(CallError::Exc(not_here(ex, "КлючЗаписи", "?")))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(CallError::Exc(not_here(ex, "КлючЗаписи", "?")))
    }
    fn is_empty_value(&self) -> bool {
        self.raw.is_empty()
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            format!("РегистрСведенийКлючЗаписи.{}", self.register).as_str(),
        )))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<SourceKeyValue>()?;
        Some(self.register == other.register && self.raw == other.raw)
    }
}

pub(super) struct RecordKeyValue {
    pub(super) ty: TypeId,
    pub(super) key: onec_client::dlist::RecordKey,
}

impl HostObject for RecordKeyValue {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        Err(not_here(ex, "КлючЗаписи", name))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(CallError::Exc(not_here(ex, "КлючЗаписи", "?")))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(CallError::Exc(not_here(ex, "КлючЗаписи", "?")))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(CallError::Exc(not_here(ex, "КлючЗаписи", "?")))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<RecordKeyValue>()?;
        Some(self.key == other.key)
    }
}

pub(super) fn record_key_of(v: &VmValue) -> Option<&onec_client::dlist::RecordKey> {
    match v {
        VmValue::Object(o) => o.as_any().downcast_ref::<RecordKeyValue>().map(|r| &r.key),
        _ => None,
    }
}

pub(super) fn server_value(ty: TypeId, value: Option<Value>, what: &str) -> VmValue {
    VmValue::Object(Rc::new(ServerValue {
        ty,
        value,
        what: what.to_string(),
    }))
}

fn date_to_vm(d: &Date) -> VmValue {
    let t = d.to_string();
    let part = |a: usize, b: usize| t.get(a..b).and_then(|p| p.parse::<u32>().ok());
    let parts = (
        part(0, 4),
        part(5, 7),
        part(8, 10),
        part(11, 13),
        part(14, 16),
        part(17, 19),
    );
    match parts {
        (Some(y), Some(mo), Some(da), Some(h), Some(mi), Some(s)) => {
            VmValue::Date(BslDate::from_parts(y, mo, da, h, mi, s).unwrap_or(BslDate::EMPTY))
        }
        _ => VmValue::Date(BslDate::EMPTY),
    }
}

pub(super) fn to_vm(ex: &Execution, v: &Value, server: TypeId) -> VmValue {
    match v {
        Value::Undefined => VmValue::Undefined,
        Value::Null => VmValue::Null,
        Value::Bool(b) => VmValue::Bool(*b),
        Value::Number(n) => match Number::parse(n.as_str()) {
            Some(n) => VmValue::Number(n),
            None => server_value(server, Some(v.clone()), "Число"),
        },
        Value::String(s) => VmValue::String(Str::from(s.as_str())),
        Value::Date(d) => date_to_vm(d),
        Value::Uuid(u) => bsl_stdlib::values::new_uuid(u.bytes()),
        Value::Array(a) => {
            let items = a.items.iter().map(|x| to_vm(ex, x, server)).collect();
            if a.fixed {
                bsl_stdlib::new_fixed_array_of(items)
            } else {
                bsl_stdlib::new_array(items)
            }
        }
        Value::Structure(s) => {
            let fields = s
                .props()
                .iter()
                .map(|(k, x)| (k.as_str(), to_vm(ex, x, server)))
                .collect();
            if s.is_fixed() {
                bsl_stdlib::new_fixed_structure_of(fields)
            } else {
                bsl_stdlib::new_structure(fields)
            }
        }
        Value::Map(m) => {
            let pairs = m
                .pairs()
                .iter()
                .map(|(k, x)| (to_vm(ex, k, server), to_vm(ex, x, server)))
                .collect();
            if m.is_fixed() {
                bsl_stdlib::new_fixed_map(ex, pairs)
            } else {
                bsl_stdlib::new_map_of(ex, pairs)
            }
        }
        Value::Ref(r) => {
            let ty = ex
                .host_data_ref()
                .and_then(|d| d.downcast_ref::<super::HostData>())
                .and_then(|d| {
                    d.ref_types
                        .iter()
                        .find(|(n, _)| n == r.type_name().local())
                        .map(|(_, t)| *t)
                })
                .unwrap_or(server);
            server_value(ty, Some(v.clone()), &what_of(v))
        }
        Value::SysEnum(t, name) => bsl_stdlib::api::system_enum_value(t.local(), name)
            .unwrap_or_else(|| server_value(server, Some(v.clone()), &what_of(v))),
        Value::ErrorInfo(Some(x)) => super::host::error_info_of_server(ex, x)
            .unwrap_or_else(|| server_value(server, Some(v.clone()), &what_of(v))),
        Value::ValueList(_) => {
            super::value_list::list_value(v, server).unwrap_or(VmValue::Undefined)
        }
        other => server_value(server, Some(other.clone()), &what_of(other)),
    }
}

pub(super) fn raw_to_vm(ex: &Execution, v: &RawValue, server: TypeId) -> VmValue {
    match v {
        RawValue::Value(v) => to_vm(ex, v, server),
        RawValue::Structure { fixed, fields } => {
            let fields = fields
                .iter()
                .map(|(k, x)| (k.as_str(), raw_to_vm(ex, x, server)))
                .collect();
            if *fixed {
                bsl_stdlib::new_fixed_structure_of(fields)
            } else {
                bsl_stdlib::new_structure(fields)
            }
        }
        RawValue::Array { fixed, items } => {
            let items = items.iter().map(|x| raw_to_vm(ex, x, server)).collect();
            if *fixed {
                bsl_stdlib::new_fixed_array_of(items)
            } else {
                bsl_stdlib::new_array(items)
            }
        }
        RawValue::Map { fixed, pairs } => {
            let pairs = pairs
                .iter()
                .map(|(k, x)| (raw_to_vm(ex, k, server), raw_to_vm(ex, x, server)))
                .collect();
            if *fixed {
                bsl_stdlib::new_fixed_map(ex, pairs)
            } else {
                bsl_stdlib::new_map_of(ex, pairs)
            }
        }
        RawValue::SpreadsheetDocument(v) => sheet_doc::from_form_xml(v)
            .map(super::sheet_show::shown_document)
            .unwrap_or_else(|e| {
                server_value(
                    server,
                    None,
                    &format!("ТабличныйДокумент (not read: {})", e.0),
                )
            }),
        RawValue::DcsId(id) => super::composer::dcs_id(id, server),
        RawValue::Other(t) => {
            let what = if t.is_empty() {
                "значение"
            } else {
                t.as_str()
            };
            server_value(server, None, what)
        }
    }
}

pub(super) fn no_wire(ex: &mut Execution, v: &VmValue) -> String {
    let t = ex
        .runtime()
        .types()
        .presentation(v.type_id(), bsl_vm::Lang::Ru)
        .to_string();
    format!("a value of the type {t} is not sent to the server by this client (not implemented)")
}

pub(super) fn from_vm(ex: &mut Execution, v: &VmValue) -> Result<Value, String> {
    from_vm_at(ex, v, 0)
}

fn from_vm_at(ex: &mut Execution, v: &VmValue, depth: usize) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err(format!(
            "the collections are nested deeper than {MAX_DEPTH} (a collection inside itself?)"
        ));
    }
    let from_vm = |ex: &mut Execution, x: &VmValue| from_vm_at(ex, x, depth + 1);
    Ok(match v {
        VmValue::Undefined => Value::Undefined,
        VmValue::Null => Value::Null,
        VmValue::Bool(b) => Value::Bool(*b),
        VmValue::Number(n) => {
            Value::Number(Decimal::parse(&n.to_xml_string()).map_err(|e| e.to_string())?)
        }
        VmValue::String(s) => Value::String(s.to_string_lossy()),
        VmValue::Date(d) => {
            let t = d.to_xml_string();
            Value::Date(Date::parse(&t).map_err(|e| e.to_string())?)
        }
        VmValue::Object(o) => {
            if let Some(l) = super::value_list::list_of(o.as_ref()) {
                return Ok(l);
            }
            if let Some(items) = bsl_stdlib::value_list_items(v) {
                return client_list(ex, v, items, depth);
            }
            if let Some(s) = o.as_any().downcast_ref::<ServerValue>() {
                return s.value.clone().ok_or_else(|| {
                    format!(
                        "{}: a value the client did not read is not sent to the server",
                        s.what
                    )
                });
            }
            if let Some(b) = bsl_stdlib::values::uuid_bytes(v) {
                return Ok(Value::Uuid(onec_client::Uuid::from_bytes(b)));
            }
            if let Some(x) = super::host::server_text_of(ex, v) {
                return Ok(Value::ErrorInfo(Some(x)));
            }
            if let Some((local, attrs, text)) = bsl_stdlib::api::ui_wire_parts(v) {
                let part = |p: bsl_stdlib::api::WirePart| match p {
                    bsl_stdlib::api::WirePart::Plain(t) => onec_client::UiPart::Plain(t),
                    bsl_stdlib::api::WirePart::Name(ns, local) => onec_client::UiPart::Name {
                        ns: ns.to_string(),
                        local: local.to_string(),
                    },
                };
                return Ok(Value::Ui {
                    local: local.to_string(),
                    attrs: attrs
                        .into_iter()
                        .map(|(k, p)| (k.to_string(), part(p)))
                        .collect(),
                    text: text.map(part),
                });
            }
            if let Some((ty, name)) = bsl_stdlib::api::system_enum_names(v) {
                return match onec_client::xml::call_enum(ty, name) {
                    Some(t) => Ok(Value::SysEnum(t, name.to_owned())),
                    None => Err(format!(
                        "a value of the system enumeration {ty} is not sent to the server by this client"
                    )),
                };
            }
            if let Some(items) = bsl_stdlib::array_items(v) {
                let items = items
                    .iter()
                    .map(|x| from_vm(ex, x))
                    .collect::<Result<Vec<_>, _>>()?;
                return Ok(Value::Array(if bsl_stdlib::is_fixed_array(v) {
                    Array::fixed(items)
                } else {
                    Array::new(items)
                }));
            }
            if let Some(fields) = bsl_stdlib::structure_fields(v) {
                let mut s = if bsl_stdlib::is_fixed_structure(v) {
                    Structure::new_fixed()
                } else {
                    Structure::new()
                };
                for (k, x) in fields {
                    let x = from_vm(ex, &x)?;
                    s.insert(&k, x).map_err(|e| e.to_string())?;
                }
                return Ok(Value::Structure(s));
            }
            if let Some(pairs) = bsl_stdlib::map_pairs(v) {
                let mut m = if bsl_stdlib::is_fixed_map(v) {
                    Map::new_fixed()
                } else {
                    Map::new()
                };
                for (k, x) in pairs {
                    let (k, x) = (from_vm(ex, &k)?, from_vm(ex, &x)?);
                    m.insert(k, x).map_err(|e| e.to_string())?;
                }
                return Ok(Value::Map(m));
            }
            return Err(no_wire(ex, v));
        }
        VmValue::Type(_) => return Err(no_wire(ex, v)),
    })
}

pub(super) fn arg_value(ex: &mut Execution, a: &Arg) -> Result<VmValue, bsl_vm::Exception> {
    match a {
        Arg::Val(v) => Ok(v.clone()),
        Arg::Place(p) => p.clone().get(ex),
        Arg::Omitted => Ok(VmValue::Undefined),
    }
}

fn client_list(
    ex: &mut Execution,
    v: &VmValue,
    items: Vec<(VmValue, String, bool)>,
    depth: usize,
) -> Result<Value, String> {
    let refused = || {
        "a value list with a value type or pictures is not sent to the server by this client (not implemented)"
            .to_string()
    };
    fn e<E: std::fmt::Debug>(x: E) -> String {
        format!("{x:?}")
    }
    let ty = ex.get_member(v, "ТипЗначения").map_err(e)?;
    let types = ex.call_method(&ty, "Типы", &mut [], true).map_err(e)?;
    if bsl_stdlib::array_items(&types).is_some_and(|t| !t.is_empty()) {
        return Err(refused());
    }
    let mut list = onec_client::ValueList::default();
    let mut last: i64 = -1;
    for (i, (x, presentation, check)) in items.into_iter().enumerate() {
        let item = ex
            .call_method(
                v,
                "Получить",
                &mut [Arg::Val(VmValue::from(i as i64))],
                true,
            )
            .map_err(e)?;
        if !matches!(
            ex.get_member(&item, "Картинка").map_err(e)?,
            VmValue::Undefined
        ) {
            return Err(refused());
        }
        let id = match ex
            .call_method(&item, "ПолучитьИдентификатор", &mut [], true)
            .map_err(e)?
        {
            VmValue::Number(n) => n
                .to_xml_string()
                .parse::<u64>()
                .map_err(|x| x.to_string())?,
            _ => return Err(refused()),
        };
        last = last.max(i64::try_from(id).map_err(|x| x.to_string())?);
        let mut li = onec_client::ListItem::new(from_vm_at(ex, &x, depth + 1)?);
        li.presentation = presentation;
        li.check = check;
        list.push_with_id(li, id).map_err(|x| x.to_string())?;
    }
    list.set_last_id(last).map_err(|x| x.to_string())?;
    Ok(Value::ValueList(list))
}
