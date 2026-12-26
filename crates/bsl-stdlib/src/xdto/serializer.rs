use super::data::{Factory, FactoryRef, XdtoData, XdtoWriteFlags, data_to_value};
use super::factory::{data_of, explicit_arg, factory_ref, is_platform_model, platform_factory};
use super::io_json::{read_json_mode, read_serializer_json, write_serializer_json};
use super::io_xml::{ReadMode, read_serializer_xml, write_serializer_xml};
use super::value_map::{XdtoCtx, root_xml_of, type_qname};
use super::{is_any, types};
use crate::bind::{arg_value, is_given, msg, type_mismatch};
use crate::collections::{method_name, not_implemented, property_name};
use crate::enums::as_enum_value;
use crate::xml::{NS_XSI, XmlWriterState, xml_reader, xml_writer};
use bsl_lib::xdto::{
    Facets, Form, ObjectType, Package, Property, QName, TypeDef, ValueType, Variety,
};
use bsl_lib::xml::{XmlEvent, XmlReader};
use bsl_prim::Str;
use bsl_vm::host::AppXdtoTypeDef;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeImpl, Value,
};
use platform_catalog::XdtoName;
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

struct Serializer {
    factory: Value,
    f: super::data::FactoryRef,
}

fn serializer_value(factory: Value, f: super::data::FactoryRef) -> Value {
    Value::Object(Rc::new(Serializer { factory, f }))
}

fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let args: &[Arg] = args;
    if args.len() > 1 {
        return Err(crate::collections::ctor_not_implemented(types().serializer).into());
    }
    if !is_given(args.first()) {
        let (f, v) = platform_factory();
        return Ok(serializer_value(v, f));
    }
    let v = arg_value(ex, args.first())?;
    match factory_ref(&v) {
        Some(f) => Ok(serializer_value(v, f)),
        None => Err(type_mismatch(1).into()),
    }
}

fn root_xml_nodes(ex: &mut Execution, ty: &QName, text: &str) -> CallResult<Option<Vec<XmlEvent>>> {
    let len = text.len() as u64;
    ex.reserve(len.saturating_mul(6))?;
    let mut r = XmlReader::new(text.to_string());
    let mut nodes = Vec::new();
    let mut depth = 0u64;
    let mut roots = 0u32;
    let mut leaf_space = false;
    loop {
        let ev = match r.next() {
            Ok(Some(ev)) => ev,
            Ok(None) => break,
            Err(_) => return Ok(None),
        };
        ex.charge(1)?;
        let after_start = matches!(nodes.last(), Some(XmlEvent::Start { .. }));
        match &ev {
            XmlEvent::Declaration { .. } => continue,
            XmlEvent::Whitespace(_) => {
                leaf_space = after_start;
                continue;
            }
            XmlEvent::End { .. } if leaf_space => return Ok(None),
            XmlEvent::Start { ns, attrs, .. } if depth == 0 => {
                roots += 1;
                let declared = |p: &str, uri: &str| {
                    attrs
                        .iter()
                        .any(|a| a.prefix == "xmlns" && a.local == p && a.value == uri)
                };
                let only_declarations = attrs
                    .iter()
                    .all(|a| a.qname == "xmlns" || a.prefix == "xmlns");
                let default_ns = attrs
                    .iter()
                    .find(|a| a.qname == "xmlns")
                    .map(|a| a.value.as_str());
                if roots > 1
                    || *ns != ty.ns
                    || default_ns != Some(ty.ns.as_str())
                    || !only_declarations
                    || !declared("xsi", NS_XSI)
                {
                    return Ok(None);
                }
                depth += 1;
            }
            XmlEvent::Start { attrs, .. } => {
                if attrs
                    .iter()
                    .any(|a| a.qname == "xmlns" || a.prefix == "xmlns")
                {
                    return Ok(None);
                }
                depth += 1;
            }
            XmlEvent::End { .. } => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return Ok(None),
            },
            XmlEvent::Text(s)
                if (after_start || matches!(nodes.last(), Some(XmlEvent::Text(_))))
                    && !s.contains('\r') => {}
            _ => return Ok(None),
        }
        leaf_space = false;
        nodes.push(ev);
    }
    let per_node = std::mem::size_of::<XmlEvent>() as u64;
    ex.reserve(
        len.saturating_mul(6)
            .saturating_add((nodes.len() as u64).saturating_mul(per_node)),
    )?;
    Ok((roots == 1 && depth == 0).then_some(nodes))
}

fn write_root_xml(
    ex: &mut Execution,
    st: &mut XmlWriterState,
    ty: &QName,
    nodes: &[XmlEvent],
) -> CallResult<()> {
    let mut depth = 0u64;
    for ev in nodes {
        ex.charge(1)?;
        match ev {
            XmlEvent::Start {
                local, ns, attrs, ..
            } => {
                if depth == 0 {
                    st.start_element(ex, &ty.name, Some(&ty.ns))?;
                    st.namespace(ex, "", &ty.ns)?;
                    for a in attrs.iter().filter(|a| a.prefix == "xmlns") {
                        st.namespace(ex, &a.local, &a.value)?;
                    }
                    st.attribute_full(ex, "xsi:type", &ty.name)?;
                } else {
                    st.start_element(ex, local, (!ns.is_empty()).then_some(ns.as_str()))?;
                    for a in attrs {
                        st.attribute_full(ex, &a.qname, &a.value)?;
                    }
                }
                depth += 1;
            }
            XmlEvent::End { .. } => {
                st.end_element(ex)?;
                depth = depth.saturating_sub(1);
            }
            XmlEvent::Text(s) => st.text(ex, s)?,
            _ => {}
        }
    }
    Ok(())
}

struct WriteArgs {
    root: Option<QName>,
    explicit: bool,
    form: &'static str,
}

impl Serializer {
    fn model(&self) -> &bsl_lib::xdto::Model {
        &self.f.model
    }

    fn write_args(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<WriteArgs> {
        let value = |ex: &mut Execution, i: usize| arg_value(ex, args.get(i));
        let third = value(ex, 2)?;
        let name = match &third {
            Value::String(n) => Some(n.to_string_lossy()),
            Value::Undefined if args.len() > 3 => Some(String::new()),
            _ => None,
        };
        let (root, first_enum) = match name {
            Some(n) => match value(ex, 3)? {
                Value::String(u) => (Some(QName::new(&u.to_string_lossy(), &n)), 4),
                _ => (Some(QName::new("", &n)), 3),
            },
            None => (None, 2),
        };
        let root = root.filter(|q| !q.name.is_empty());
        let enum_at = |ex: &mut Execution,
                       i: usize,
                       t: platform_catalog::TypeIdx|
         -> CallResult<Option<&'static str>> {
            let x = arg_value(ex, args.get(i))?;
            match (&x, as_enum_value(&x)) {
                (Value::Undefined, _) => Ok(None),
                (_, Some(e)) if e.type_idx() == t => Ok(Some(e.name_en())),
                _ => Err(type_mismatch(i + 1).into()),
            }
        };
        let explicit = enum_at(ex, first_enum, crate::xml::types().assignment)? == Some("Explicit");
        let form = enum_at(ex, first_enum + 1, types().form)?.unwrap_or("Element");
        Ok(WriteArgs {
            root,
            explicit,
            form,
        })
    }

    fn host_root(&self, ex: &Execution, o: &bsl_vm::ObjRef) -> Option<XdtoName> {
        let root = ex
            .runtime()
            .types()
            .app_type(HostObject::type_id(&**o))
            .and_then(|a| a.xdto.clone())?;
        self.model()
            .type_def(&QName::new(&root.namespace, &root.name))
            .is_none()
            .then_some(root)
    }

    fn host_objects(&self, ex: &Execution, item: &Value) -> Vec<(bsl_vm::ObjRef, XdtoName)> {
        let Some(o) = item.as_object() else {
            return Vec::new();
        };
        if let Some(root) = self.host_root(ex, o) {
            return vec![(o.clone(), root)];
        }
        if crate::collections::is_fixed_array(item) {
            return Vec::new();
        }
        let Some(items) = crate::collections::array_items(item) else {
            return Vec::new();
        };
        if items.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(items.len());
        for v in &items {
            match v
                .as_object()
                .and_then(|o| Some((o.clone(), self.host_root(ex, o)?)))
            {
                Some((o, root)) if root.name.starts_with("InformationRegisterRecordSet.") => {
                    out.push((o, root));
                }
                _ => return Vec::new(),
            }
        }
        out
    }

    fn write_factory(
        &self,
        ex: &mut Execution,
        item: &Value,
        param: usize,
    ) -> CallResult<FactoryRef> {
        if !is_platform_model(&self.f.model) {
            return Ok(self.f.clone());
        }
        let objects = self.host_objects(ex, item);
        if objects.is_empty() {
            return Ok(self.f.clone());
        }
        let app = ex.runtime().app().clone();
        let Some(serializer) = app.serializer() else {
            return Ok(self.f.clone());
        };
        let mut defs: Vec<Vec<AppXdtoTypeDef>> = Vec::new();
        let mut roots: Vec<XdtoName> = Vec::new();
        for (o, root) in &objects {
            ex.charge(1)?;
            let Some(mine) = serializer.xdto_types(ex, o, root)? else {
                return Ok(self.f.clone());
            };
            if roots.contains(root) {
                continue;
            }
            roots.push(root.clone());
            ex.reserve(package_bytes(&mine))?;
            defs.push(mine);
        }
        let types = self
            .model()
            .packages
            .iter()
            .fold(0u64, |n, p| n.saturating_add(p.types.len() as u64));
        ex.charge(types)?;
        ex.reserve(
            defs.iter()
                .fold(0u64, |n, d| n.saturating_add(package_bytes(d)))
                .saturating_add(types.saturating_mul(std::mem::size_of::<usize>() as u64)),
        )?;
        let packages =
            host_packages(self.model(), &roots, defs).ok_or_else(|| type_mismatch(param))?;
        Ok(Rc::new(Factory::new(Arc::new(self.model().with(packages)))))
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "writer accounting is scoped to this invocation"
    )]
    fn data(
        &self,
        ex: &mut Execution,
        f: &FactoryRef,
        v: &Value,
        param: usize,
        xml_write: bool,
        json_write: bool,
        json_prefix: u64,
        xml_table_writer: Option<&Value>,
    ) -> CallResult<(XdtoData, u64, bool)> {
        let mut ctx = XdtoCtx::new(f.clone(), param);
        ctx.xml_write(xml_write);
        ctx.json_write(json_write, json_prefix);
        if let Some(writer) = xml_table_writer {
            let table = v
                .as_object()
                .is_some_and(|o| o.as_any().is::<crate::collections::ValueTable>());
            if table {
                ctx.xml_prefix(json_prefix, writer);
            } else {
                ctx.xml_late_writer(writer);
            }
        }
        match ctx.to_data(ex, v) {
            Ok(d) => {
                if let XdtoData::Value { ty, .. } | XdtoData::Object { ty, .. } = &d
                    && ty.ns == super::value_map::NS_CORE
                    && f.model.type_def(ty).is_none()
                {
                    let e = ctx.mismatch(ex);
                    return Err(ctx.call_error(e));
                }
                let wrote_table = ctx.wrote_table();
                let live = if wrote_table {
                    ctx.output_scratch()
                } else {
                    ctx.read_scratch(0).saturating_sub(json_prefix)
                };
                Ok((d, live, wrote_table))
            }
            Err(e) => Err(ctx.call_error(e)),
        }
    }

    fn value(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        wire: bool,
        xml: bool,
        json_input: Option<(Value, u64)>,
    ) -> CallResult<Value> {
        self.value_over(ex, self.f.clone(), d, wire, xml, json_input)
    }

    fn value_over(
        &self,
        ex: &mut Execution,
        f: FactoryRef,
        d: &XdtoData,
        wire: bool,
        xml: bool,
        json_input: Option<(Value, u64)>,
    ) -> CallResult<Value> {
        let mut ctx = XdtoCtx::new(f, 1);
        if wire {
            ctx.wire_read();
        }
        ctx.xml_read(xml && is_platform_model(&self.f.model));
        if let Some((reader, projection)) = json_input {
            ctx.json_read(reader, projection);
        }
        match ctx.from_data(ex, d) {
            Ok(v) => Ok(v),
            Err(e) => Err(ctx.call_error(e)),
        }
    }

    fn value_xml_table(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        reader: Value,
    ) -> CallResult<Value> {
        let projection = crate::serial::valuetable_xml_reader::projection_bytes(ex, d)?;
        let source =
            crate::xml::reader_live_bytes(ex, &reader)?.ok_or_else(|| ex.out_of_memory())?;
        ex.reserve(
            projection
                .checked_add(source)
                .ok_or_else(|| ex.out_of_memory())?,
        )?;
        let mut ctx = XdtoCtx::new(self.f.clone(), 1);
        ctx.wire_read();
        ctx.xml_read(true);
        ctx.xml_table_read(reader, projection);
        match ctx.read_xml_table(ex, d) {
            Ok(v) => Ok(v),
            Err(e) => Err(ctx.call_error(e)),
        }
    }

    fn write_xml(&self, ex: &mut Execution, args: &[Arg], m: MemberId) -> CallResult<Value> {
        let wv = arg_value(ex, args.first())?;
        let item = arg_value(ex, args.get(1))?;
        let a = self.write_args(ex, args)?;
        if a.form != "Element" {
            return self.write_simple_form(ex, &wv, &item, &a, m);
        }
        if a.explicit
            && a.root.is_none()
            && let Some((ty, text)) = root_xml_of(ex, &item)
        {
            let mut st = xml_writer(ex, &wv)?;
            if st.depth() == 0 {
                let nodes = root_xml_nodes(ex, &ty, &text)?
                    .ok_or_else(|| not_implemented(types().serializer, m))?;
                write_root_xml(ex, &mut st, &ty, &nodes)?;
                return Ok(Value::Undefined);
            }
        }
        let table = item
            .as_object()
            .is_some_and(|o| o.as_any().is::<crate::collections::ValueTable>());
        let prefix = {
            let st = xml_writer(ex, &wv)?;
            if table {
                st.retained_prefix_bytes(ex)?
            } else {
                0
            }
        };
        let f = self.write_factory(ex, &item, 2)?;
        let (d, live, table) = self.data(ex, &f, &item, 2, true, false, prefix, Some(&wv))?;
        let mut st = xml_writer(ex, &wv)?;
        if table {
            let current = st.retained_prefix_bytes(ex)?;
            ex.reserve(current.saturating_add(live))?;
        }
        write_serializer_xml(
            ex,
            &f.model,
            &mut st,
            a.root.as_ref(),
            &d,
            XdtoWriteFlags {
                explicit_type: a.explicit,
                untyped: false,
            },
            table,
        )?;
        Ok(Value::Undefined)
    }

    fn write_simple_form(
        &self,
        ex: &mut Execution,
        wv: &Value,
        item: &Value,
        a: &WriteArgs,
        m: MemberId,
    ) -> CallResult<Value> {
        drop(xml_writer(ex, wv)?);
        let f = self.write_factory(ex, item, 2)?;
        let (d, _, _) = self.data(ex, &f, item, 2, true, false, 0, Some(wv))?;
        let XdtoData::Value { ty, lexical, .. } = &d else {
            return Err(not_implemented(types().serializer, m).into());
        };
        if a.root.is_some() {
            return Err(not_implemented(types().serializer, m).into());
        }
        let mut st = xml_writer(ex, wv)?;
        if a.form == "Text" {
            st.text(ex, lexical)?;
        } else {
            st.attribute(ex, &ty.name, Some(&ty.ns), lexical)?;
        }
        Ok(Value::Undefined)
    }

    fn write_json(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let wv = arg_value(ex, args.first())?;
        let item = arg_value(ex, args.get(1))?;
        let explicit = explicit_arg(ex, args.get(2))?;
        drop(crate::json::json_writer(ex, &wv)?);
        let platform = is_platform_model(&self.f.model);
        let prefix = if platform {
            crate::json::json_prefix_bytes(&wv)?
        } else {
            0
        };
        let (d, live, _) = self.data(ex, &self.f, &item, 2, false, platform, prefix, None)?;
        let live = if platform {
            crate::serial::valuelist_json::data_envelope(ex, &item, &d, live, prefix)?
        } else {
            None
        };
        write_serializer_json(
            ex,
            self.model(),
            &wv,
            &d,
            live.is_some(),
            live.unwrap_or(0),
            XdtoWriteFlags {
                explicit_type: explicit,
                untyped: false,
            },
        )?;
        Ok(Value::Undefined)
    }

    fn expected(&self, ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<QName>> {
        match arg_value(ex, a)? {
            Value::Undefined => Ok(None),
            Value::Type(t) => Ok(Some(super::value_map::expected_type_qname(
                ex,
                self.model(),
                t,
            ))),
            _ => Err(type_mismatch(2).into()),
        }
    }

    fn read_xml(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let rv = arg_value(ex, args.first())?;
        let expect = self.expected(ex, args.get(1))?;
        let platform = is_platform_model(&self.f.model);
        let mut st = xml_reader(ex, &rv)?;
        let mut roots: Vec<(XdtoName, Vec<AppXdtoTypeDef>)> = Vec::new();
        let mut extended: Option<Arc<bsl_lib::xdto::Model>> = None;
        let d = if platform {
            let base = self.model();
            let mut extend = |ex: &mut Execution, _: &bsl_lib::xdto::Model, q: &QName| {
                let m = read_model(ex, base, &mut roots, q)?;
                if let Some(m) = &m {
                    extended = Some(m.clone());
                }
                Ok(m)
            };
            read_serializer_xml(
                ex,
                base,
                &mut st,
                expect.as_ref(),
                platform,
                Some(&mut extend),
            )?
        } else {
            read_serializer_xml(ex, self.model(), &mut st, expect.as_ref(), platform, None)?
        };
        if let Some(m) = extended {
            return self.value_over(ex, Rc::new(Factory::new(m)), &d, true, true, None);
        }
        if platform
            && crate::serial::valuetable_xml_reader::is_root(&d)
            && !super::value_map::has_codec(&super::value_map::core("ValueTable"))
        {
            drop(st);
            return self.value_xml_table(ex, &d, rv);
        }
        self.value(ex, &d, true, true, None)
    }

    fn read_json(&self, ex: &mut Execution, args: &[Arg], m: MemberId) -> CallResult<Value> {
        if args.iter().skip(2).any(|a| is_given(Some(a))) {
            return Err(not_implemented(types().serializer, m).into());
        }
        let rv = arg_value(ex, args.first())?;
        let expect = self.expected(ex, args.get(1))?;
        drop(crate::json::json_reader(ex, &rv)?);
        if is_platform_model(&self.f.model) {
            let (d, projection) = read_serializer_json(ex, self.model(), &rv, expect.as_ref())?;
            self.value(ex, &d, true, false, Some((rv, projection)))
        } else {
            let d = read_json_mode(ex, self.model(), &rv, expect.as_ref(), ReadMode::Values)?;
            self.value(ex, &d, true, false, None)
        }
    }

    fn write_xdto(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let v = arg_value(ex, args.first())?;
        let f = self.write_factory(ex, &v, 1)?;
        let (d, _, _) = match self.data(ex, &f, &v, 1, false, false, 0, None) {
            Err(bsl_vm::CallError::Host(e)) if matches!(&e.msg, bsl_vm::MsgRef::Key(k) if k.key == msg::TYPE_MISMATCH) =>
            {
                let name = type_qname(ex, v.type_id()).name;
                let detail = super::text_for(ex, msg::XDTO_MAPPING_MISSING, &[name]);
                return Err(super::headed(msg::XDTO_TYPE_MAPPING, &detail).into());
            }
            result => result?,
        };
        Ok(data_to_value(ex, &f, d)?)
    }

    fn xml_string(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let v = arg_value(ex, args.first())?;
        match &v {
            Value::Undefined => return Err(missing_mapping(ex, TypeId::UNDEFINED).into()),
            Value::Type(t) if *t == TypeId::STRING => {
                return Ok(Value::from(
                    QName::new(super::XS, "string").clark().as_str(),
                ));
            }
            _ => {}
        }
        if let Some(name) = super::value_map::enum_xml_string(self.model(), &v) {
            return Ok(Value::from(name));
        }
        match crate::convert::xml_string(ex, args) {
            Err(bsl_vm::CallError::Host(e))
                if matches!(v, Value::Object(_))
                    && matches!(&e.msg, bsl_vm::MsgRef::Key(k) if k.key == msg::XML_CONVERSION) =>
            {
                let name = ex.runtime().types().name(v.type_id(), ex.script_variant());
                let detail = super::text_for(ex, msg::XDTO_MAPPING_MISSING, &[name.to_string()]);
                Err(super::headed(msg::XDTO_TYPE_MAPPING, &detail).into())
            }
            result => result,
        }
    }

    fn read_xdto(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let v = arg_value(ex, args.first())?;
        let d = data_of(ex, &v, 1)?;
        if let XdtoData::Value { ty, .. } | XdtoData::Object { ty, .. } = &d
            && self.model().type_def(ty).is_none()
        {
            let detail = format!(
                "{}\n{}",
                super::text_for(ex, msg::XDTO_TYPE_NOT_FOUND, &[ty.clark()]),
                super::text_for(ex, msg::XDTO_UNKNOWN_PACKAGE, &[])
            );
            return Err(super::headed(msg::XDTO_TYPE_MISMATCH, &detail).into());
        }
        self.value(ex, &d, false, false, None)
    }

    fn can_read(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let rv = arg_value(ex, args.first())?;
        let st = xml_reader(ex, &rv)?;
        if !st.at_start() {
            return Ok(Value::Bool(false));
        }
        if st.is_nil() {
            return Ok(Value::Bool(true));
        }
        let m = self.model();
        let known = match st.xsi_type() {
            Some((ns, local)) => {
                let q = QName::new(&ns, &local);
                is_any(&q) || m.type_def(&q).is_some()
            }
            None => match st.node() {
                Some(bsl_lib::xml::XmlEvent::Start { ns, local, .. }) => {
                    m.type_def(&QName::new(ns, local)).is_some()
                        || m.package(ns)
                            .is_some_and(|p| p.globals.iter().any(|g| g.name == *local))
                }
                _ => false,
            },
        };
        Ok(Value::Bool(known))
    }

    fn get_type(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let rv = arg_value(ex, args.first())?;
        let st = xml_reader(ex, &rv)?;
        if let Some((ns, local)) = st.xsi_type() {
            return Ok(crate::values::new_xml_data_type(&ns, &local));
        }
        Ok(match st.node() {
            Some(bsl_lib::xml::XmlEvent::Start { ns, local, .. }) => {
                crate::values::new_xml_data_type(ns, local)
            }
            _ => Value::Undefined,
        })
    }
}

fn package_bytes(defs: &[AppXdtoTypeDef]) -> u64 {
    let name = |n: &XdtoName| (n.namespace.len() + n.name.len()) as u64;
    defs.iter().fold(0u64, |bytes, def| {
        bytes.saturating_add(match def {
            AppXdtoTypeDef::Object {
                name: n,
                properties,
            } => properties.iter().fold(
                name(n).saturating_add(std::mem::size_of::<TypeDef>() as u64),
                |b, p| {
                    b.saturating_add(p.name.len() as u64)
                        .saturating_add(name(&p.ty))
                        .saturating_add(std::mem::size_of::<Property>() as u64)
                },
            ),
            AppXdtoTypeDef::Value { name: n, base } => name(n)
                .saturating_add(name(base))
                .saturating_add(std::mem::size_of::<TypeDef>() as u64),
        })
    })
}

fn read_model(
    ex: &mut Execution,
    base: &bsl_lib::xdto::Model,
    roots: &mut Vec<(XdtoName, Vec<AppXdtoTypeDef>)>,
    q: &QName,
) -> CallResult<Option<Arc<bsl_lib::xdto::Model>>> {
    let Some(t) = super::value_map::applied_type_from_qname(ex, &q.ns, &q.name) else {
        return Ok(None);
    };
    let app = ex.runtime().app().clone();
    let Some(serializer) = app.serializer() else {
        return Ok(None);
    };
    let root = XdtoName {
        namespace: q.ns.clone(),
        name: q.name.clone(),
    };
    if roots.iter().any(|(r, _)| *r == root) {
        return Ok(None);
    }
    ex.charge(1)?;
    let Some(mine) = serializer.xdto_types_of(ex, t, &root)? else {
        return Ok(None);
    };
    ex.reserve(package_bytes(&mine))?;
    roots.push((root, mine));
    let types = base
        .packages
        .iter()
        .fold(0u64, |n, p| n.saturating_add(p.types.len() as u64));
    ex.charge(types)?;
    let names: Vec<XdtoName> = roots.iter().map(|(r, _)| r.clone()).collect();
    let defs: Vec<Vec<AppXdtoTypeDef>> = roots.iter().map(|(_, d)| d.clone()).collect();
    let Some(packages) = host_packages(base, &names, defs) else {
        return Ok(None);
    };
    Ok(Some(Arc::new(base.with(packages))))
}

fn host_packages(
    model: &bsl_lib::xdto::Model,
    roots: &[XdtoName],
    defs: Vec<Vec<AppXdtoTypeDef>>,
) -> Option<Vec<Package>> {
    let qname = |n: &XdtoName| QName::new(&n.namespace, &n.name);
    let def_name = |d: &AppXdtoTypeDef| match d {
        AppXdtoTypeDef::Object { name, .. } | AppXdtoTypeDef::Value { name, .. } => name.clone(),
    };
    if roots.len() != defs.len() {
        return None;
    }
    for (root, mine) in roots.iter().zip(&defs) {
        match mine.first() {
            Some(AppXdtoTypeDef::Object { name, .. } | AppXdtoTypeDef::Value { name, .. })
                if name == root => {}
            _ => return None,
        }
        let names: Vec<XdtoName> = mine.iter().map(def_name).collect();
        if names
            .iter()
            .enumerate()
            .any(|(i, n)| names[..i].contains(n))
        {
            return None;
        }
    }
    let ns = roots.first()?.namespace.clone();
    if roots.iter().any(|r| r.namespace != ns) {
        return None;
    }
    let mut types: Vec<TypeDef> = Vec::new();
    for def in defs.into_iter().flatten() {
        let name = match &def {
            AppXdtoTypeDef::Object { name, .. } | AppXdtoTypeDef::Value { name, .. } => {
                name.clone()
            }
        };
        if name.namespace != ns || model.type_def(&qname(&name)).is_some() {
            return None;
        }
        let typedef = match def {
            AppXdtoTypeDef::Object { name, properties } => TypeDef::Object(ObjectType {
                name: qname(&name),
                base: None,
                open: false,
                abstract_: false,
                mixed: false,
                sequenced: false,
                ordered: true,
                properties: properties
                    .into_iter()
                    .map(|p| Property {
                        name: p.name,
                        ty: qname(&p.ty),
                        lower: p.lower,
                        upper: p.upper,
                        nillable: p.nillable,
                        form: Form::Element,
                        qualified: true,
                        default: None,
                        local_name: None,
                        fixed: None,
                    })
                    .collect(),
            }),
            AppXdtoTypeDef::Value { name, base } => TypeDef::Value(ValueType {
                name: qname(&name),
                base: Some(qname(&base)),
                variety: Variety::Atomic,
                facets: Facets::default(),
            }),
        };
        match types.iter().find(|t| t.name().name == name.name) {
            Some(seen) if format!("{seen:?}") == format!("{typedef:?}") => {}
            Some(_) => return None,
            None => types.push(typedef),
        }
    }
    Some(vec![Package {
        ns,
        element_qualified: true,
        attribute_qualified: false,
        types,
        anonymous_types: Vec::new(),
        from_schema: false,
        globals: Vec::new(),
    }])
}

impl HostObject for Serializer {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().serializer)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().serializer;
        match property_name(t, m) {
            Some("Factory") => Ok(self.factory.clone()),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().serializer;
        match crate::collections::property_ru(t, m) {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(crate::bind::msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let t = types().serializer;
        match method_name(t, m) {
            Some("WriteXML") => self.write_xml(ex, args, m),
            Some("ReadXML") => self.read_xml(ex, args),
            Some("WriteJSON") => self.write_json(ex, args),
            Some("ReadJSON") => self.read_json(ex, args, m),
            Some("WriteXDTO") => self.write_xdto(ex, args),
            Some("ReadXDTO") => self.read_xdto(ex, args),
            Some("CanReadXML") => self.can_read(ex, args),
            Some("GetXMLType") => self.get_type(ex, args),
            Some("XMLString") => self.xml_string(ex, args),
            Some("XMLValue") => {
                let first = arg_value(ex, args.first())?;
                if matches!(first, Value::Type(TypeId::UNDEFINED)) {
                    return Err(missing_mapping(ex, TypeId::UNDEFINED).into());
                }
                if let Value::Type(ty) = first
                    && let Value::String(s) = arg_value(ex, args.get(1))?
                    && let Some(res) =
                        super::value_map::enum_xml_value(ex, self.model(), ty, &s.to_string_lossy())
                {
                    return res.map_err(Into::into);
                }
                crate::convert::xml_value(ex, args)
            }
            Some("XMLType") => crate::values::xml_type(ex, args),
            Some("XMLTypeOf") => crate::values::xml_type_of_value(ex, args),
            Some("FromXMLType") => crate::values::from_xml_type(ex, args),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

pub(super) fn register(reg: &mut Registry) {
    reg.type_impl(
        types().serializer,
        TypeImpl {
            ctor: Some(Arc::new(ctor)),
        },
    );
    reg.global_prop(
        "СериализаторXDTO",
        "XDTOSerializer",
        Arc::new(|_| {
            let (f, v) = platform_factory();
            Ok(serializer_value(v, f))
        }),
    );
}

fn missing_mapping(ex: &Execution, t: TypeId) -> bsl_vm::HostError {
    let name = ex.runtime().types().name(t, ex.script_variant());
    let detail = super::text_for(ex, msg::XDTO_MAPPING_MISSING, &[name.to_string()]);
    super::headed(msg::XDTO_TYPE_MAPPING, &detail)
}
