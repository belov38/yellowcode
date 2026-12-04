use crate::node::Node;
use crate::spec::Init;
use crate::xml::{Src, read_into};
use bsl_lib::xdto::{Model, QName, TypeDef};
use bsl_stdlib::{XdtoCodec, XdtoCtx, XdtoData};
use bsl_vm::{CallResult, Exception, Execution, ObjRef, Value};
use std::cell::RefCell;
use std::rc::Rc;

pub(crate) const SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const DCSCOR: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const XS: &str = "http://www.w3.org/2001/XMLSchema";
const V8UI: &str = "http://v8.1c.ru/8.1/data/ui";

const ROOT_NAMESPACES: &[(&str, &str)] = &[
    ("dcscor", DCSCOR),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("v8", "http://v8.1c.ru/8.1/data/core"),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
    ("xs", XS),
    ("xsi", "http://www.w3.org/2001/XMLSchema-instance"),
];

const ITEM_TYPES: &[(&str, &str)] = &[
    ("DataCompositionFilterItem", "FilterItemComparison"),
    ("DataCompositionFilterItemGroup", "FilterItemGroup"),
    ("DataCompositionOrderItem", "OrderItemField"),
    ("DataCompositionAutoOrderItem", "OrderItemAuto"),
    ("DataCompositionSelectedField", "SelectedItemField"),
    ("DataCompositionSelectedFieldGroup", "SelectedItemFolder"),
    ("DataCompositionAutoSelectedField", "SelectedItemAuto"),
    (
        "DataCompositionConditionalAppearanceItem",
        "ConditionalAppearanceItem",
    ),
    ("DataCompositionAppearanceField", "AppearanceField"),
    ("DataCompositionGroup", "StructureItemGroup"),
    ("DataCompositionChart", "StructureItemChart"),
    ("DataCompositionTable", "StructureItemTable"),
    ("DataCompositionGroupField", "GroupItemField"),
    ("DataCompositionAutoGroupField", "GroupItemAuto"),
    (
        "DataCompositionSettingsParameterValue",
        "SettingsParameterValue",
    ),
    ("DataCompositionParameterValue", "SettingsParameterValue"),
];

pub(crate) struct SettingsCodec;

#[derive(Clone, Copy)]
struct D<'a, 'b> {
    name: &'a str,
    data: &'a XdtoData,
    ctx: &'a RefCell<&'b mut XdtoCtx>,
}

impl Src for D<'_, '_> {
    fn name(self) -> String {
        self.name.to_owned()
    }
    fn xsi(self) -> Option<(String, String)> {
        match self.data {
            XdtoData::Value { ty, .. } | XdtoData::Object { ty, .. } => {
                Some((ty.ns.clone(), ty.name.clone()))
            }
            XdtoData::Nil => None,
        }
    }
    fn kids(self) -> Vec<Self> {
        match self.data {
            XdtoData::Object { props, .. } => props
                .iter()
                .flat_map(|(n, items)| {
                    items.iter().map(move |d| D {
                        name: n.as_str(),
                        data: d,
                        ctx: self.ctx,
                    })
                })
                .collect(),
            _ => Vec::new(),
        }
    }
    fn text(self) -> String {
        match self.data {
            XdtoData::Value { lexical, .. } => lexical.clone(),
            _ => String::new(),
        }
    }
    fn nil(self) -> bool {
        matches!(self.data, XdtoData::Nil)
    }
    fn object_value(self, ex: &mut Execution) -> CallResult<Value> {
        Ok(self.ctx.borrow_mut().from_data(ex, self.data)?)
    }
}

fn q(ns: &str, name: &str) -> QName {
    QName::new(ns, name)
}

fn props_of(m: &Model, ty: &QName) -> Vec<(String, QName, bool)> {
    let mut chain = Vec::new();
    let mut cur = Some(ty.clone());
    while let Some(t) = cur {
        let Some(TypeDef::Object(o)) = m.type_def(&t) else {
            break;
        };
        chain.push(
            o.properties
                .iter()
                .map(|p| (p.name.clone(), p.ty.clone(), p.lower > 0))
                .collect::<Vec<_>>(),
        );
        cur = o.base.clone();
        if chain.len() > 16 {
            break;
        }
    }
    chain.into_iter().rev().flatten().collect()
}

fn scalar(
    ex: &mut Execution,
    s: &mut XdtoCtx,
    v: &Value,
    declared: &QName,
    init: &Init,
    required: bool,
) -> Result<Option<XdtoData>, Exception> {
    let default = match init {
        Init::Bool(b) | Init::Flag(b) => matches!(v, Value::Bool(x) if x == b),
        Init::Types => matches!(v, Value::Undefined),
        Init::Str(d) => matches!(v, Value::String(x) if x.to_string_lossy() == *d),
        Init::Undef => matches!(v, Value::Undefined),
        Init::Field => crate::field::field_path(v).is_some_and(|p| p.is_empty()),
        Init::Param => {
            crate::field::path_of(v, crate::field::Kind::Parameter).is_some_and(|p| p.is_empty())
        }
        Init::Enum(_, d) => bsl_stdlib::enums::as_enum_value(v).is_some_and(|e| e.name_en() == *d),
        Init::Num(_) | Init::Child(_) | Init::Structure => false,
    };
    if default && !required {
        return Ok(None);
    }
    Ok(Some(value_data(ex, s, v, Some(declared))?))
}

fn value_data(
    ex: &mut Execution,
    s: &mut XdtoCtx,
    v: &Value,
    declared: Option<&QName>,
) -> Result<XdtoData, Exception> {
    if let Some(p) = crate::field::field_path(v) {
        return Ok(XdtoData::Value {
            projection: None,
            ty: q(DCSCOR, "Field"),
            lexical: p.clone(),
            value: Value::from(p.as_str()),
        });
    }
    if let Some(p) = crate::field::path_of(v, crate::field::Kind::Parameter) {
        return Ok(XdtoData::Value {
            projection: None,
            ty: q(DCSCOR, "Parameter"),
            lexical: p.clone(),
            value: Value::from(p.as_str()),
        });
    }
    if let Some(e) = bsl_stdlib::enums::as_enum_value(v)
        && crate::compose::is(v, "ChartType")
    {
        return Ok(XdtoData::Value {
            projection: None,
            ty: q(V8UI, "ChartType"),
            lexical: e.name_en().to_owned(),
            value: Value::from(e.name_en()),
        });
    }
    if let Some(e) = bsl_stdlib::enums::as_enum_value(v)
        && let Some(d) = declared.filter(|d| d.ns != XS)
    {
        return Ok(XdtoData::Value {
            projection: None,
            ty: d.clone(),
            lexical: e.name_en().to_owned(),
            value: Value::from(e.name_en()),
        });
    }
    s.to_data(ex, v)
}

fn item_type(key: &str) -> Option<QName> {
    ITEM_TYPES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, t)| q(SETTINGS, t))
}

fn write(
    ex: &mut Execution,
    s: &mut XdtoCtx,
    node: &Rc<Node>,
    ty: &QName,
) -> Result<Option<XdtoData>, Exception> {
    if let Some(Value::String(skipped)) = node.prop_value(crate::xml::SKIPPED)
        && !skipped.is_empty()
    {
        return Err(ex.error(bsl_vm::HostError::not_implemented(
            "НастройкиКомпоновкиДанных",
            &format!("XDTO: элементы структуры {}", skipped.to_string_lossy()),
        )));
    }
    let props = props_of(s.model(), ty);
    let mut out: Vec<(String, Vec<XdtoData>)> = Vec::new();
    let key = node.key();
    for (name, pty, required) in props {
        if name == "item" {
            let coll = crate::xml::items_of(node);
            let mut list = Vec::new();
            let params = node.spec_methods().contains(&"SetParameterValue");
            for it in coll {
                let Some(t) = item_type(it.key()) else {
                    if it.key().starts_with("DataCompositionChart")
                        || it.key().starts_with("DataCompositionTable")
                        || it.key() == "DataCompositionGroup"
                    {
                        return Err(ex.error(bsl_vm::HostError::not_implemented(
                            "НастройкиКомпоновкиДанных",
                            &format!("XDTO: элемент структуры {}", it.key()),
                        )));
                    }
                    continue;
                };
                if params
                    && !it
                        .prop_value("Use")
                        .is_some_and(|v| matches!(v, Value::Bool(true)))
                {
                    continue;
                }
                if let Some(d) = write(ex, s, &it, &t)? {
                    list.push(d);
                } else if !params {
                    list.push(XdtoData::Object {
                        ty: t,
                        props: Vec::new(),
                    });
                }
            }
            if !list.is_empty() {
                out.push((name, list));
            }
            continue;
        }
        let table_part = key == "DataCompositionTable" && (name == "column" || name == "row");
        if (key == "DataCompositionChart" && (name == "point" || name == "series")) || table_part {
            let coll = match name.as_str() {
                "point" => "Points",
                "series" => "Series",
                "column" => "Columns",
                _ => "Rows",
            };
            let mut list = Vec::new();
            for it in node.child(coll).map(|c| c.items_rc()).unwrap_or_default() {
                list.push(write(ex, s, &it, &pty)?.unwrap_or(XdtoData::Object {
                    ty: pty.clone(),
                    props: Vec::new(),
                }));
            }
            if !list.is_empty() {
                out.push((name, list));
            }
            continue;
        }
        let Some(en) = crate::xml::prop_name_of(key, &name) else {
            continue;
        };
        let Some(prop) = node.spec_prop(en) else {
            continue;
        };
        let Some(v) = node.prop_value(en) else {
            continue;
        };
        match &prop.init {
            Init::Child(_) => {
                if let Some(child) = node.child(en)
                    && let Some(d) = write(ex, s, &child, &pty)?
                {
                    out.push((name, vec![d]));
                }
            }
            Init::Structure => {}
            init => {
                if en == "RightValue"
                    && let Some(items) =
                        crate::xml::list_items(ex, &v).map_err(|e| ex.call_error(e))?
                {
                    let mut list = Vec::new();
                    for x in items {
                        list.push(value_data(ex, s, &x, None)?);
                    }
                    out.push((name, list));
                    continue;
                }
                if en == "Use" && matches!(v, Value::Bool(true)) {
                    continue;
                }
                let group_field = key == "DataCompositionGroupField"
                    && matches!(
                        name.as_str(),
                        "groupType"
                            | "periodAdditionType"
                            | "periodAdditionBegin"
                            | "periodAdditionEnd"
                    );
                let v = match v {
                    Value::Undefined
                        if group_field
                            && matches!(
                                name.as_str(),
                                "periodAdditionBegin" | "periodAdditionEnd"
                            ) =>
                    {
                        Value::Date(bsl_prim::BslDate::EMPTY)
                    }
                    v => v,
                };
                if let Some(d) = scalar(ex, s, &v, &pty, init, required || group_field)? {
                    out.push((name, vec![d]));
                }
            }
        }
    }
    if out.is_empty() && !node.is_element() {
        return Ok(None);
    }
    Ok(Some(XdtoData::Object {
        ty: ty.clone(),
        props: out,
    }))
}

impl XdtoCodec for SettingsCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(node) = crate::node::rc_of_obj(v).filter(|n| n.key() == "DataCompositionSettings")
        else {
            return Err(s.mismatch(ex));
        };
        let ty = q(SETTINGS, "Settings");
        Ok(write(ex, s, &node, &ty)?.unwrap_or(XdtoData::Object {
            ty,
            props: Vec::new(),
        }))
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        let node = Node::new_rc("DataCompositionSettings").ok_or_else(|| s.mismatch(ex))?;
        let ctx = RefCell::new(s);
        let root = D {
            name: "Settings",
            data: d,
            ctx: &ctx,
        };
        read_into(ex, root, &node).map_err(|e| ex.call_error(e))?;
        Ok(node.into_value())
    }

    fn xdto_type(&self) -> QName {
        q(SETTINGS, "Settings")
    }

    fn root_namespaces(&self) -> &'static [(&'static str, &'static str)] {
        ROOT_NAMESPACES
    }
}
