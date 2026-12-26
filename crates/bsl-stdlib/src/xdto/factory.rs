use super::data::{
    DataObject, DataValue, Factory, FactoryRef, Walk, XdtoData, XdtoWriteFlags, data_to_value,
    object_to_data,
};
use super::io_json::{read_json, write_json};
use super::io_xml::{read_xml, write_xml};
use super::types::{PackagesColl, type_name_of, type_value};
use super::{args_error, is_any, object_type, types, value_type};
use crate::bind::{arg_str, arg_value, is_given, msg, type_mismatch};
use crate::collections::{ctor_not_implemented, method_name, not_implemented, property_name};
use crate::enums::as_enum_value;
use crate::xml::{xml_reader, xml_writer};
use bsl_lib::xdto::{Model, QName, parse_xdto_model, platform_model};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use std::any::Any;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

fn platform() -> Arc<Model> {
    static M: OnceLock<Arc<Model>> = OnceLock::new();
    M.get_or_init(|| Arc::new(platform_model().clone())).clone()
}

type GlobalModels = Vec<(Weak<[Arc<str>]>, Arc<Model>)>;

fn global_models() -> std::sync::MutexGuard<'static, GlobalModels> {
    static M: Mutex<GlobalModels> = Mutex::new(Vec::new());
    M.lock().unwrap_or_else(PoisonError::into_inner)
}

fn global_model(ex: &mut Execution) -> CallResult<Arc<Model>> {
    let app = ex.runtime().app().clone();
    let Some(serializer) = app.serializer() else {
        return Ok(platform());
    };
    let texts = serializer.xdto_packages();
    if texts.is_empty() {
        return Ok(platform());
    }
    let found = global_models()
        .iter()
        .find(|(w, _)| std::ptr::addr_eq(w.as_ptr(), Arc::as_ptr(&texts)))
        .map(|(_, m)| m.clone());
    if let Some(m) = found {
        return Ok(m);
    }
    let bytes: u64 = texts.iter().map(|t| t.len() as u64).sum();
    ex.reserve(bytes.saturating_mul(8))?;
    let m = Arc::new(platform().with(readable_packages(&texts)));
    let mut models = global_models();
    models.retain(|(w, _)| w.strong_count() > 0);
    models.push((Arc::downgrade(&texts), m.clone()));
    Ok(m)
}

fn readable_packages(texts: &[Arc<str>]) -> Vec<bsl_lib::xdto::Package> {
    if let Ok(p) = parse_xdto_model(&model_text(texts)) {
        return p;
    }
    let alone: Vec<Result<(), String>> = texts
        .iter()
        .map(|t| {
            parse_xdto_model(&model_text(std::slice::from_ref(t)))
                .map(|_| ())
                .map_err(|e| e.message)
        })
        .collect();
    let keep = |unresolved: bool| -> Vec<Arc<str>> {
        texts
            .iter()
            .zip(&alone)
            .filter(|(_, r)| match r {
                Ok(()) => true,
                Err(m) => unresolved && m.contains("unresolved property reference"),
            })
            .map(|(t, _)| t.clone())
            .collect()
    };
    for unresolved in [true, false] {
        if let Ok(p) = parse_xdto_model(&model_text(&keep(unresolved))) {
            return p;
        }
    }
    Vec::new()
}

fn model_text(texts: &[Arc<str>]) -> String {
    let mut s = String::from("<model xmlns=\"http://v8.1c.ru/8.1/xdto\">");
    for t in texts {
        let mut t = t.trim_start_matches('\u{feff}').trim_start();
        if t.starts_with("<?xml")
            && let Some((_, rest)) = t.split_once("?>")
        {
            t = rest;
        }
        s.push_str(t);
    }
    s.push_str("</model>");
    s
}

pub(super) fn is_platform_model(model: &Arc<Model>) -> bool {
    Arc::ptr_eq(model, &platform()) || global_models().iter().any(|(_, m)| Arc::ptr_eq(m, model))
}

pub(crate) fn factory_value(f: FactoryRef) -> Value {
    Value::Object(Rc::new(FactoryObject { f }))
}

struct FactoryObject {
    f: FactoryRef,
}

pub(super) fn factory_ref(v: &Value) -> Option<FactoryRef> {
    v.as_object()?
        .as_any()
        .downcast_ref::<FactoryObject>()
        .map(|o| o.f.clone())
}

pub(super) fn platform_factory() -> (FactoryRef, Value) {
    let f = Rc::new(Factory::new(platform()));
    (f.clone(), factory_value(f))
}

pub(super) fn data_of(ex: &mut Execution, v: &Value, param: usize) -> CallResult<XdtoData> {
    let Some(o) = v.as_object() else {
        return Err(type_mismatch(param).into());
    };
    if let Some(obj) = o.as_any().downcast_ref::<DataObject>() {
        let rc = obj.rc().ok_or_else(|| type_mismatch(param))?;
        let mut walk = Walk::new();
        return Ok(object_to_data(ex, &rc, &mut walk)?);
    }
    if let Some(dv) = o.as_any().downcast_ref::<DataValue>() {
        return Ok(XdtoData::Value {
            projection: None,
            ty: dv.ty.clone(),
            lexical: dv.lexical.clone(),
            value: dv.value.clone(),
        });
    }
    Err(type_mismatch(param).into())
}

pub(super) fn explicit_arg(ex: &mut Execution, a: Option<&Arg>) -> CallResult<bool> {
    let v = arg_value(ex, a)?;
    Ok(as_enum_value(&v).is_some_and(|e| {
        e.type_idx() == crate::xml::types().assignment && e.name_en() == "Explicit"
    }))
}

impl FactoryObject {
    fn type_arg(&self, ex: &mut Execution, a: Option<&Arg>, param: usize) -> CallResult<QName> {
        let v = arg_value(ex, a)?;
        type_name_of(&v).ok_or_else(|| type_mismatch(param).into())
    }

    fn create(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let q = self.type_arg(ex, args.first(), 1)?;
        let m = &self.f.model;
        if object_type(m, &q).is_some() && !is_any(&q) {
            if m.type_def(&q)
                .is_some_and(|d| matches!(d, bsl_lib::xdto::TypeDef::Object(o) if o.abstract_))
            {
                return Err(args_error(msg::XDTO_ABSTRACT, vec![q.name.clone()]).into());
            }
            return Ok(Value::Object(DataObject::new(ex, self.f.clone(), q)?));
        }
        if value_type(m, &q).is_none() {
            return Err(type_mismatch(1).into());
        }
        let v = arg_value(ex, args.get(1))?;
        let mut d = match &v {
            Value::Object(o) if o.as_any().is::<DataValue>() => data_of(ex, &v, 2)?,
            _ => super::data::value_to_data(ex, m, &q, &v)?,
        };
        let Some((_, lexical, value)) = d.take_value() else {
            return Err(type_mismatch(2).into());
        };
        Ok(Value::Object(Rc::new(DataValue {
            factory: self.f.clone(),
            ty: q,
            lexical,
            value,
        })))
    }

    fn read_xml(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let rv = arg_value(ex, args.first())?;
        let expect = match arg_value(ex, args.get(1))? {
            Value::Undefined => None,
            _ => Some(self.type_arg(ex, args.get(1), 2)?),
        };
        let mut st = xml_reader(ex, &rv)?;
        let d = read_xml(ex, &self.f.model, &mut st, expect.as_ref())?;
        Ok(data_to_value(ex, &self.f, d)?)
    }

    fn write_xml(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let wv = arg_value(ex, args.first())?;
        let item = arg_value(ex, args.get(1))?;
        let local = match arg_value(ex, args.get(2))? {
            Value::Undefined => None,
            _ => Some(arg_str(ex, args.get(2))?.to_string_lossy()),
        };
        let ns = match arg_value(ex, args.get(3))? {
            Value::Undefined => None,
            _ => Some(arg_str(ex, args.get(3))?.to_string_lossy()),
        };
        let form = arg_value(ex, args.get(4))?;
        let form = match (&form, as_enum_value(&form)) {
            (Value::Undefined, _) => "Element",
            (_, Some(e)) if e.type_idx() == types().form => e.name_en(),
            _ => return Err(type_mismatch(5).into()),
        };
        let explicit = explicit_arg(ex, args.get(5))?;
        let mut st = xml_writer(ex, &wv)?;
        let d = match &item {
            Value::Undefined => XdtoData::Nil,
            _ => data_of(ex, &item, 2)?,
        };
        let root = {
            let own = match &d {
                XdtoData::Value { ty, .. } | XdtoData::Object { ty, .. } => Some(ty),
                XdtoData::Nil => None,
            };
            let name = local
                .or_else(|| own.map(|t| t.name.clone()))
                .filter(|n| !n.is_empty())
                .ok_or_else(|| crate::bind::value_mismatch(3))?;
            let ns = ns.unwrap_or_else(|| own.map(|t| t.ns.clone()).unwrap_or_default());
            QName::new(&ns, &name)
        };
        if form != "Element" {
            return match &d {
                XdtoData::Value { lexical, .. } if form == "Text" => {
                    st.text(ex, lexical)?;
                    Ok(Value::Undefined)
                }
                XdtoData::Value { lexical, .. } => {
                    st.attribute(ex, &root.name, Some(&root.ns), lexical)?;
                    Ok(Value::Undefined)
                }
                XdtoData::Object { .. } => {
                    let body = match ex.lang() {
                        platform_catalog::messages::Lang::Ru => {
                            "Объект XDTO может быть записан только в форме элемента XML"
                        }
                        platform_catalog::messages::Lang::En => {
                            "XDTO object can only be written in XML item form"
                        }
                    };
                    Err(super::headed(msg::XDTO_SERIALIZATION, body).into())
                }
                XdtoData::Nil => Err(super::unsupported(
                    "ЗаписатьXML: Неопределено атрибутом или текстом",
                )
                .into()),
            };
        }
        write_xml(
            ex,
            &self.f.model,
            &mut st,
            Some(&root),
            &d,
            XdtoWriteFlags {
                explicit_type: explicit,
                untyped: false,
            },
        )?;
        Ok(Value::Undefined)
    }

    fn write_json(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let wv = arg_value(ex, args.first())?;
        let item = arg_value(ex, args.get(1))?;
        let explicit = explicit_arg(ex, args.get(2))?;
        drop(crate::json::json_writer(ex, &wv)?);
        let d = data_of(ex, &item, 2)?;
        write_json(
            ex,
            &self.f.model,
            &wv,
            &d,
            XdtoWriteFlags {
                explicit_type: explicit,
                untyped: false,
            },
        )?;
        Ok(Value::Undefined)
    }

    fn read_json(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let rv = arg_value(ex, args.first())?;
        let expect = match arg_value(ex, args.get(1))? {
            Value::Undefined => None,
            _ => Some(self.type_arg(ex, args.get(1), 2)?),
        };
        drop(crate::json::json_reader(ex, &rv)?);
        let d = read_json(ex, &self.f.model, &rv, expect.as_ref())?;
        Ok(data_to_value(ex, &self.f, d)?)
    }

    fn type_of(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        if args.len() == 1 {
            let v = arg_value(ex, args.first())?;
            let q = crate::values::xml_type::XmlDataType::of(&v).ok_or_else(|| type_mismatch(1))?;
            return Ok(type_value(&self.f, &QName::new(&q.uri, &q.name)));
        }
        let ns = arg_str(ex, args.first())?.to_string_lossy();
        let name = arg_str(ex, args.get(1))?.to_string_lossy();
        Ok(type_value(&self.f, &QName::new(&ns, &name)))
    }

    fn export_schema(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let ns = arg_str(ex, args.first())?.to_string_lossy();
        let Some(i) = self.f.model.packages.iter().position(|p| p.ns == ns) else {
            return Err(args_error(msg::XDTO_TYPE_NOT_FOUND, vec![ns]).into());
        };
        Ok(crate::xml::export_schema_set(
            self.f.model.packages[i].clone(),
        ))
    }
}

impl HostObject for FactoryObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().factory)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().factory;
        match property_name(t, m) {
            Some("Packages") => Ok(Value::Object(Rc::new(PackagesColl { f: self.f.clone() }))),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().factory;
        match crate::collections::property_ru(t, m) {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().factory;
        let args: &[Arg] = args;
        match method_name(t, m) {
            Some("Create") => self.create(ex, args),
            Some("Type") => self.type_of(ex, args),
            Some("ReadXML") => self.read_xml(ex, args),
            Some("WriteXML") => self.write_xml(ex, args),
            Some("WriteJSON") => self.write_json(ex, args),
            Some("ReadJSON") => self.read_json(ex, args),
            Some("ExportXMLSchema") => self.export_schema(ex, args),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let args: &[Arg] = args;
    let model = match args.first() {
        None => platform(),
        Some(_) => {
            let set = arg_value(ex, args.first())?;
            if !is_given(args.first()) || matches!(set, Value::Undefined) {
                platform()
            } else if args.len() > 1 {
                return Err(ctor_not_implemented(types().factory).into());
            } else {
                let packages = crate::xml::schema_set_packages(ex, &set)?;
                ex.reserve((packages.len() as u64).saturating_mul(1 << 12))?;
                let xs = platform()
                    .package(super::XS)
                    .cloned()
                    .ok_or_else(|| type_mismatch(1))?;
                Arc::new(Model::new(vec![xs]).with(packages))
            }
        }
    };
    Ok(factory_value(Rc::new(Factory::new(model))))
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        types().factory,
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
    reg.global_prop(
        "ФабрикаXDTO",
        "XDTOFactory",
        Arc::new(|ex| Ok(factory_value(Rc::new(Factory::new(global_model(ex)?))))),
    );
}
