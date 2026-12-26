pub(crate) mod deletion;
mod object;
mod old_read;

use crate::Application;
use crate::errors::{self, keys};
use crate::model::{ObjId, ObjKind};
use crate::types::Category;
use crate::values::refs::{RefObject, RefValue, ref_value};
use bsl_vm::{
    AppSerializer, AppXdto, Exception, Execution, HostError, HostObject, ObjRef, TypeId, Value,
};
use ibschema::values::RefId;
use platform_catalog::XdtoName;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

pub(crate) struct AppSerializerImpl {
    app: Arc<Application>,
    by_type: OnceLock<HashMap<[u8; 16], ObjId>>,
    by_value: OnceLock<HashMap<[u8; 16], ObjId>>,
    xdto_packages: OnceLock<Arc<[Arc<str>]>>,
}

impl AppSerializerImpl {
    pub(crate) fn new(app: Arc<Application>) -> AppSerializerImpl {
        AppSerializerImpl {
            app,
            by_type: OnceLock::new(),
            by_value: OnceLock::new(),
            xdto_packages: OnceLock::new(),
        }
    }

    fn ref_guids(&self, value: bool) -> HashMap<[u8; 16], ObjId> {
        let mut map = HashMap::new();
        for def in &self.app.model().objects {
            if !def.kind.is_reference() && def.kind != ObjKind::Enum {
                continue;
            }
            for g in def.generated.iter().filter(|g| g.category == "Ref") {
                let id = if value { g.value_id } else { g.type_id };
                map.entry(*id.as_bytes()).or_insert(def.id);
            }
        }
        map
    }

    fn obj_of_type(&self, g: &[u8; 16]) -> Option<ObjId> {
        let map = self.by_type.get_or_init(|| self.ref_guids(false));
        map.get(g).copied()
    }

    fn as_ref_obj(v: &ObjRef) -> Option<&RefObject> {
        v.as_any().downcast_ref::<RefObject>()
    }

    fn value_of(&self, ex: &mut Execution, r: RefValue) -> Result<Value, Exception> {
        ref_value(&self.app, r).map_err(|e| ex.error(e))
    }
}

fn platform_error(key: &str) -> HostError {
    match errors::msg(key) {
        Some(m) => HostError::text(m.ru, m.en),
        None => HostError::text(key, key),
    }
}

fn format_error() -> HostError {
    platform_error(keys::LIST_STREAM_ERROR)
}

fn xml_conversion_error() -> HostError {
    platform_error(keys::XML_DATA_CONVERSION)
}

fn ref_text(table: Option<u32>, id: &RefId) -> String {
    format!("{}:{}", table.unwrap_or(0), hex(&id.0))
}

fn hex(bytes: &[u8; 16]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn unhex(s: &str) -> Option<RefId> {
    if s.len() != 32 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(RefId(out))
}

impl AppSerializer for AppSerializerImpl {
    fn xdto_type(&self, t: TypeId) -> Option<XdtoName> {
        if deletion::type_idx().is_some_and(|d| TypeId::of_catalog(d) == t) {
            return Some(XdtoName {
                namespace: deletion::NS_DATA.into(),
                name: "ObjectDeletion".into(),
            });
        }
        self.app.types()?.xdto_name(t)
    }

    fn xdto_packages(&self) -> Arc<[Arc<str>]> {
        self.xdto_packages
            .get_or_init(|| {
                self.app
                    .model()
                    .config
                    .objects
                    .iter()
                    .filter(|o| o.kind == md_model::MdKind::XDTOPackage)
                    .filter_map(|o| o.parts.xdto_package.as_deref())
                    .map(|b| Arc::from(String::from_utf8_lossy(b).as_ref()))
                    .collect()
            })
            .clone()
    }

    fn internal_write(
        &self,
        _ex: &mut Execution,
        v: &ObjRef,
    ) -> Result<Option<Vec<brace::Node>>, Exception> {
        if let Some(o) = Self::as_ref_obj(v) {
            let text = ref_text(o.table_number(), &o.r.id);
            return Ok(Some(vec![brace::Node::Atom(text)]));
        }
        let is_object = self
            .app
            .types()
            .and_then(|t| t.describe(HostObject::type_id(&**v)))
            .is_some_and(|(_, cat)| cat == Category::Object);
        Ok(is_object.then(Vec::new))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        type_guid: &[u8; 16],
        items: &[brace::Node],
    ) -> Result<Option<Value>, Exception> {
        let Some(obj) = self.obj_of_type(type_guid) else {
            return Ok(None);
        };
        let text = match items.first() {
            Some(brace::Node::Atom(s) | brace::Node::Str(s)) => s.as_str(),
            _ => return Err(ex.error(format_error())),
        };
        let id = text
            .split_once(':')
            .and_then(|(_, h)| unhex(h))
            .ok_or_else(|| ex.error(format_error()))?;
        self.value_of(ex, RefValue { obj, id }).map(Some)
    }

    fn type_set_guid(&self, local: &str) -> Option<[u8; 16]> {
        crate::values::typedesc::set_guid(&self.app, local)
    }

    fn type_set_by_guid(&self, g: &[u8; 16]) -> Option<String> {
        crate::values::typedesc::set_by_guid(&self.app, g)
    }

    fn value_guid(&self, t: TypeId) -> Option<[u8; 16]> {
        let (obj, cat) = self.app.types()?.describe(t)?;
        if cat != Category::Ref {
            return None;
        }
        let def = self.app.model().obj(obj);
        def.generated
            .iter()
            .find(|g| g.category == "Ref")
            .map(|g| *g.value_id.as_bytes())
    }

    fn type_by_value_guid(&self, g: &[u8; 16]) -> Option<TypeId> {
        let map = self.by_value.get_or_init(|| self.ref_guids(true));
        let obj = *map.get(g)?;
        self.app.types()?.type_of(obj, Category::Ref)
    }

    fn xdto_write(&self, ex: &mut Execution, v: &ObjRef) -> Result<Option<AppXdto>, Exception> {
        if let Some(set) = v.as_any().downcast_ref::<crate::recordset::RecordSet>() {
            return Ok(record_set_xdto(ex, set)?.ok().map(AppXdto::Object));
        }
        if let Some(o) = object::catalog_object(&self.app, v) {
            return Ok(
                object::object_props(ex, &self.app, o, object::Writer::Xdto)?
                    .ok()
                    .map(AppXdto::Object),
            );
        }
        let Some(o) = Self::as_ref_obj(v) else {
            return Ok(None);
        };
        let def = self.app.model().obj(o.r.obj);
        if def.kind == ObjKind::Enum {
            let name = def
                .enum_values
                .iter()
                .find(|e| RefId::from_uuid(e.md) == o.r.id)
                .map_or("", |e| e.name.as_str());
            return Ok(Some(AppXdto::Text(name.to_string())));
        }
        Ok(Some(AppXdto::Text(o.r.id.to_uuid().to_string())))
    }

    fn xdto_types(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        root: &XdtoName,
    ) -> Result<Option<Vec<bsl_vm::host::AppXdtoTypeDef>>, Exception> {
        if let Some(set) = v.as_any().downcast_ref::<crate::recordset::RecordSet>() {
            return match record_set_xdto(ex, set)? {
                Ok(_) => Ok(record_set_types(&self.app, set, root)),
                Err(e) => Err(ex.error(e)),
            };
        }
        match object::catalog_object(&self.app, v) {
            Some(o) => object::object_types(ex, &self.app, o, root),
            None => Ok(None),
        }
    }

    fn xdto_types_of(
        &self,
        _ex: &mut Execution,
        t: TypeId,
        root: &XdtoName,
    ) -> Result<Option<Vec<bsl_vm::host::AppXdtoTypeDef>>, Exception> {
        if let Some((obj, Category::Ref)) = self.app.types().and_then(|ty| ty.describe(t))
            && root.namespace == NS_CONFIG
        {
            let base = if self.app.model().obj(obj).kind == ObjKind::Enum {
                "AnyMDEnum"
            } else {
                "AnyDBRef"
            };
            return Ok(Some(vec![bsl_vm::host::AppXdtoTypeDef::Value {
                name: root.clone(),
                base: xdto_name(NS_ENTERPRISE, base),
            }]));
        }
        Ok(record_set_types_of(&self.app, t, root))
    }

    fn old_xml_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
    ) -> Result<Option<Vec<bsl_vm::AppXdtoProp>>, Exception> {
        if let Some(d) = v.as_any().downcast_ref::<deletion::ObjectDeletion>() {
            return Ok(Some(d.old_xml()));
        }
        if let Some(set) = v.as_any().downcast_ref::<crate::recordset::RecordSet>() {
            return match record_set_props(ex, set)? {
                Ok(props) => Ok(Some(props)),
                Err(e) => Err(ex.error(e)),
            };
        }
        let props = if let Some(o) = object::catalog_object(&self.app, v) {
            object::object_props(ex, &self.app, o, object::Writer::Old)?
        } else if let Some(o) = object::document_object(&self.app, v) {
            object::document_props_old(ex, &self.app, o)?
        } else {
            return Ok(None);
        };
        match props {
            Ok(props) => Ok(Some(props)),
            Err(e) => Err(ex.error(e)),
        }
    }

    fn old_xml_read(
        &self,
        ex: &mut Execution,
        t: TypeId,
        read: &mut dyn FnMut(&mut Execution) -> bsl_vm::CallResult<Vec<bsl_vm::AppXdtoProp>>,
    ) -> bsl_vm::CallResult<Option<Value>> {
        if deletion::type_idx().is_some_and(|d| TypeId::of_catalog(d) == t) {
            let props = read(ex)?;
            return deletion::from_old_xml(&self.app, props).map(Some);
        }
        match self.app.types().and_then(|ty| ty.describe(t)) {
            Some((obj, Category::Object)) => {
                let props = read(ex)?;
                old_read::read(ex, &self.app, obj, props).map(Some)
            }
            Some((obj, Category::RecordSet)) => {
                let name = &self.app.model().obj(obj).name;
                Err(
                    HostError::not_implemented("ПрочитатьXML", &format!("набор записей {name}"))
                        .into(),
                )
            }
            _ => Ok(None),
        }
    }

    fn xdto_read(&self, ex: &mut Execution, t: TypeId, data: AppXdto) -> Result<Value, Exception> {
        let described = self.app.types().and_then(|ty| ty.describe(t));
        if let (Some((obj, Category::RecordSet)), AppXdto::Object(props)) = (described, &data) {
            return record_set_read(ex, &self.app, obj, props);
        }
        let (Some((obj, Category::Ref)), AppXdto::Text(s)) = (described, &data) else {
            return Err(ex.error(HostError::not_implemented(
                "СериализаторXDTO",
                "ПрочитатьXML",
            )));
        };
        let def = self.app.model().obj(obj);
        let id = if s.is_empty() {
            RefId::NIL
        } else if def.kind == ObjKind::Enum {
            def.enum_values
                .iter()
                .find(|e| e.name == *s)
                .map(|e| RefId::from_uuid(e.md))
                .ok_or_else(|| ex.error(xml_conversion_error()))?
        } else {
            brace::Guid::parse(s)
                .map(RefId::from_uuid)
                .ok_or_else(|| ex.error(xml_conversion_error()))?
        };
        self.value_of(ex, RefValue { obj, id })
    }
}

fn record_set_props(
    ex: &mut Execution,
    set: &crate::recordset::RecordSet,
) -> Result<Result<Vec<bsl_vm::AppXdtoProp>, HostError>, Exception> {
    let def = set.core.def();
    let refused = |what: &str| {
        HostError::not_implemented(
            &format!("РегистрСведенийНаборЗаписей.{}", def.name),
            &format!("XML: {what}"),
        )
    };
    if def.kind != ObjKind::InformationRegister {
        return Ok(Err(refused("набор записей этого вида")));
    }
    if !set.records().is_empty() {
        return Ok(Err(refused("набор с записями")));
    }
    let filter = set.filter(ex).map_err(|e| match e {
        bsl_vm::CallError::Host(h) => ex.error(h),
        bsl_vm::CallError::Exc(x) => x,
    })?;
    let mut items = Vec::new();
    for item in &filter.items {
        if item.use_unknown() {
            return Ok(Err(refused("Использование элемента отбора не задано")));
        }
        let Some(value) = item.used_value() else {
            continue;
        };
        if item.is_standard() {
            return Ok(Err(refused(&format!("отбор по полю «{}»", item.name()))));
        }
        items.push(bsl_vm::AppXdtoProp {
            name: item.name().to_string(),
            ns: None,
            value: bsl_vm::AppXdtoValue::Value {
                value,
                typed: false,
            },
        });
    }
    Ok(Ok(vec![
        bsl_vm::AppXdtoProp {
            name: "Filter".into(),
            ns: None,
            value: bsl_vm::AppXdtoValue::Object(items),
        },
        bsl_vm::AppXdtoProp {
            name: "Records".into(),
            ns: None,
            value: bsl_vm::AppXdtoValue::Object(Vec::new()),
        },
    ]))
}

const NS_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
const NS_ENTERPRISE: &str = "http://v8.1c.ru/8.1/data/enterprise";

fn xdto_name(ns: &str, name: &str) -> XdtoName {
    XdtoName {
        namespace: ns.into(),
        name: name.into(),
    }
}

fn record_set_types(
    app: &Application,
    set: &crate::recordset::RecordSet,
    root: &XdtoName,
) -> Option<Vec<bsl_vm::host::AppXdtoTypeDef>> {
    record_set_types_of(app, HostObject::type_id(set), root)
}

fn record_set_types_of(
    app: &Application,
    t: TypeId,
    root: &XdtoName,
) -> Option<Vec<bsl_vm::host::AppXdtoTypeDef>> {
    use bsl_vm::host::{AppXdtoPropDef, AppXdtoTypeDef};
    let types = app.types()?;
    let (obj, Category::RecordSet) = types.describe(t)? else {
        return None;
    };
    let own = types.xdto_name(t)?;
    if own != *root || root.namespace != NS_CONFIG {
        return None;
    }
    let def = app.model().obj(obj);
    if def.kind != ObjKind::InformationRegister {
        return None;
    }
    let prop = |name: &str, ty: XdtoName, lower: u32, upper: i64, nillable: bool| AppXdtoPropDef {
        name: name.into(),
        ty,
        lower,
        upper,
        nillable,
    };
    let mut properties = vec![prop(
        "Filter",
        xdto_name(NS_ENTERPRISE, "Filter"),
        1,
        1,
        false,
    )];
    let mut more: Vec<AppXdtoTypeDef> = Vec::new();
    if let Ok(fields) = record_fields(app, def) {
        let record = xdto_name(
            NS_CONFIG,
            &format!("InformationRegisterRecord.{}", def.name),
        );
        let mut record_props = Vec::new();
        for f in fields {
            let (ty, nillable, value) = object::property_type(app, def, &f.name, &f.types).ok()?;
            if let Some(v) = value
                && !more.iter().any(|t| format!("{t:?}") == format!("{v:?}"))
            {
                more.push(v);
            }
            record_props.push(prop(&f.name, ty, 1, 1, nillable));
        }
        properties.push(prop("Record", record.clone(), 0, -1, false));
        more.insert(
            0,
            AppXdtoTypeDef::Object {
                name: record,
                properties: record_props,
            },
        );
    }
    let mut out = vec![AppXdtoTypeDef::Object {
        name: own,
        properties,
    }];
    out.extend(more);
    Some(out)
}

fn record_set_xdto(
    ex: &mut Execution,
    set: &crate::recordset::RecordSet,
) -> Result<Result<Vec<bsl_vm::AppXdtoProp>, HostError>, Exception> {
    let def = set.core.def();
    let refused = |what: &str| {
        HostError::not_implemented(
            &format!("РегистрСведенийНаборЗаписей.{}", def.name),
            &format!("XDTO: {what}"),
        )
    };
    if def.kind != ObjKind::InformationRegister {
        return Ok(Err(refused("набор записей этого вида")));
    }
    let filter = set.filter(ex).map_err(|e| match e {
        bsl_vm::CallError::Host(h) => ex.error(h),
        bsl_vm::CallError::Exc(x) => x,
    })?;
    let mut items = Vec::new();
    for item in &filter.items {
        if item.use_unknown() {
            return Ok(Err(refused("Использование элемента отбора не задано")));
        }
        let Some(value) = item.used_value() else {
            continue;
        };
        if item.is_standard() {
            return Ok(Err(refused(&format!("отбор по полю «{}»", item.name()))));
        }
        if bsl_stdlib::values::uuid_bytes(&value).is_none() {
            return Ok(Err(refused(&format!(
                "значение отбора «{}» не УникальныйИдентификатор",
                item.name()
            ))));
        }
        let typed = |value: Value| bsl_vm::AppXdtoValue::Value { value, typed: true };
        items.push(bsl_vm::AppXdtoProp {
            name: "FilterItem".into(),
            ns: Some(NS_ENTERPRISE.into()),
            value: bsl_vm::AppXdtoValue::Object(vec![
                bsl_vm::AppXdtoProp {
                    name: "Name".into(),
                    ns: None,
                    value: typed(Value::from(item.name())),
                },
                bsl_vm::AppXdtoProp {
                    name: "Value".into(),
                    ns: None,
                    value: typed(value),
                },
            ]),
        });
    }
    if items.len() != 1 {
        return Ok(Err(refused("отбор не из одного элемента")));
    }
    let mut out = vec![bsl_vm::AppXdtoProp {
        name: "Filter".into(),
        ns: None,
        value: bsl_vm::AppXdtoValue::Object(items),
    }];
    let fields = match record_fields(&set.core.app, def) {
        Ok(f) => f,
        Err(why) => return Ok(Err(refused(&why))),
    };
    let records = set.records();
    if records.len() > 1 {
        return Ok(Err(refused("набор из нескольких записей")));
    }
    for r in &records {
        ex.charge(
            (fields.len() as u64)
                .saturating_mul(r.cols.len() as u64)
                .saturating_add(1),
        )?;
        let mut props = Vec::with_capacity(fields.len());
        for f in &fields {
            let Some(i) = r
                .cols
                .iter()
                .position(|c| set.core.field(c).is_some_and(|d| d.md == f.md))
            else {
                return Ok(Err(refused(&format!("нет колонки поля «{}»", f.name))));
            };
            let value = match r.value(i) {
                Ok(v) => v,
                Err(e) => return Err(ex.error(e)),
            };
            if object::composite(&f.types) && !matches!(value, Value::Bool(_)) {
                return Ok(Err(refused(&format!(
                    "составное поле «{}» со значением не Булево",
                    f.name
                ))));
            }
            match object::attribute_value(def, &f.name, &f.types, value, object::Writer::Xdto) {
                Ok(v) => props.push(bsl_vm::AppXdtoProp {
                    name: f.name.clone(),
                    ns: None,
                    value: v,
                }),
                Err(e) => return Ok(Err(e)),
            }
        }
        out.push(bsl_vm::AppXdtoProp {
            name: "Record".into(),
            ns: None,
            value: bsl_vm::AppXdtoValue::Object(props),
        });
    }
    Ok(Ok(out))
}

fn record_set_read(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    props: &[bsl_vm::AppXdtoProp],
) -> Result<Value, Exception> {
    use crate::model::TypeAtom;
    use bsl_vm::AppXdtoValue as V;
    let def = app.model().obj(obj);
    let refused = |ex: &mut Execution, what: &str| {
        ex.error(HostError::not_implemented(
            &format!("РегистрСведенийНаборЗаписей.{}", def.name),
            &format!("ПрочитатьXML: {what}"),
        ))
    };
    if def.kind != ObjKind::InformationRegister {
        return Err(refused(ex, "набор записей этого вида"));
    }
    let fields = match record_fields(app, def) {
        Ok(f) => f,
        Err(why) => return Err(refused(ex, &why)),
    };
    let (Some(filter), records) = (props.first(), props.get(1..).unwrap_or_default()) else {
        return Err(refused(ex, "без отбора"));
    };
    let item = match (&filter.name[..], &filter.value) {
        ("Filter", V::Object(items)) => match items.as_slice() {
            [one] => one,
            _ => return Err(refused(ex, "отбор не из одного элемента")),
        },
        _ => return Err(refused(ex, "отбор не из одного элемента")),
    };
    let (name, value) = match (&item.name[..], &item.value) {
        ("FilterItem", V::Object(nv)) => match nv.as_slice() {
            [
                bsl_vm::AppXdtoProp {
                    name: n,
                    value:
                        V::Value {
                            value: Value::String(name),
                            ..
                        },
                    ..
                },
                bsl_vm::AppXdtoProp {
                    name: v,
                    value: V::Value { value, .. },
                    ..
                },
            ] if n == "Name" && v == "Value" => (name.to_string_lossy(), value.clone()),
            _ => return Err(refused(ex, "элемент отбора")),
        },
        _ => return Err(refused(ex, "элемент отбора")),
    };
    let dimension = def.fields.iter().any(|f| {
        f.role == crate::model::FieldRole::Dimension
            && f.name == name
            && matches!(f.types.atoms.as_slice(), [TypeAtom::Uuid])
    });
    if !dimension || bsl_stdlib::values::uuid_bytes(&value).is_none() {
        return Err(refused(ex, &format!("отбор по «{name}»")));
    }
    if records.len() > 1 {
        return Err(refused(ex, "набор из нескольких записей"));
    }
    let set = crate::recordset::create_set(ex, app, obj).map_err(|e| ex.call_error(e))?;
    let f = ex.get_member(&set, "Отбор")?;
    let it = ex.get_member(&f, &name)?;
    ex.call_method(&it, "Установить", &mut [bsl_vm::Arg::Val(value)], false)?;
    for r in records {
        let V::Object(values) = &r.value else {
            return Err(refused(ex, "запись"));
        };
        if r.name != "Record" || values.len() != fields.len() {
            return Err(refused(ex, "запись"));
        }
        ex.charge(fields.len() as u64 + 1)?;
        let rec = ex.call_method(&set, "Добавить", &mut [], true)?;
        for (fd, p) in fields.iter().zip(values) {
            if p.name != fd.name {
                return Err(refused(ex, &format!("поле «{}» не по порядку", p.name)));
            }
            let v = match (&p.value, fd.types.atoms.as_slice()) {
                (
                    V::Value {
                        value: Value::Bool(b),
                        typed: true,
                    },
                    _,
                ) if object::composite(&fd.types) && fd.types.atoms.contains(&TypeAtom::Bool) => {
                    Value::Bool(*b)
                }
                (V::Text(t), [TypeAtom::Uuid]) => {
                    let units: Vec<u16> = t.trim().encode_utf16().collect();
                    match bsl_stdlib::values::parse_uuid(&units) {
                        Some(b) => bsl_stdlib::values::new_uuid(b),
                        None => return Err(ex.error(xml_conversion_error())),
                    }
                }
                (V::Text(t), [TypeAtom::String]) => {
                    bsl_stdlib::from_xml_string(ex, TypeId::STRING, t)?
                }
                (V::Text(t), [TypeAtom::Bool]) => bsl_stdlib::from_xml_string(ex, TypeId::BOOL, t)?,
                (V::Text(t), [TypeAtom::Ref(target)]) => {
                    let Some(rt) = app
                        .types()
                        .and_then(|ty| ty.type_of(*target, Category::Ref))
                    else {
                        return Err(refused(ex, &format!("тип поля «{}»", fd.name)));
                    };
                    bsl_stdlib::from_xml_string(ex, rt, t)?
                }
                _ => return Err(refused(ex, &format!("значение поля «{}»", fd.name))),
            };
            ex.set_member(&rec, &fd.name, v)?;
        }
    }
    if let Some(rs) = set
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<crate::recordset::RecordSet>())
    {
        rs.core.modified.set(!records.is_empty());
    }
    Ok(set)
}

fn record_fields<'d>(
    app: &Application,
    def: &'d crate::model::ObjDef,
) -> Result<Vec<&'d crate::model::FieldDef>, String> {
    use crate::model::{FieldRole, TypeAtom};
    let mut out = Vec::with_capacity(def.fields.len());
    for role in [
        FieldRole::Dimension,
        FieldRole::Resource,
        FieldRole::Attribute,
    ] {
        out.extend(def.fields.iter().filter(|f| f.role == role));
    }
    if def.fields.len() != out.len() {
        return Err("поле записи другого вида".into());
    }
    for f in &out {
        if object::composite(&f.types) {
            continue;
        }
        let seen = match f.types.atoms.as_slice() {
            [TypeAtom::Uuid | TypeAtom::String | TypeAtom::Bool] => true,
            [TypeAtom::Ref(o)] => {
                matches!(app.model().obj(*o).kind, ObjKind::Catalog | ObjKind::Enum)
            }
            _ => false,
        };
        if !seen {
            return Err(format!("тип поля «{}» в записи", f.name));
        }
    }
    Ok(out)
}
