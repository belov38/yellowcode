use crate::meta::{arg_value, member_name};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx,
    TypeImpl, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

type Props = &'static [(&'static str, Option<&'static str>)];

const BATCH_PROPS: Props = &[("Collate", None)];

struct Kept {
    ty: TypeIdx,
    props: Props,
    numbers_to_bool: bool,
    mismatch_other: bool,
    values: RefCell<BTreeMap<&'static str, Value>>,
    content: Option<Value>,
}

impl Kept {
    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented(&catalog().type_info(self.ty).name_ru, member)
    }

    fn prop(&self, en: &str) -> Option<(&'static str, Option<&'static str>)> {
        self.props.iter().copied().find(|(name, _)| *name == en)
    }
}

impl HostObject for Kept {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "Content")) if self.content.is_some() => {
                Ok(self.content.clone().unwrap_or(Value::Undefined))
            }
            Some((false, ru, en)) => match self.prop(en) {
                Some((name, _)) => self
                    .values
                    .borrow()
                    .get(name)
                    .cloned()
                    .ok_or_else(|| self.refuse(ru).into()),
                None => Err(self.refuse(ru).into()),
            },
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(self.refuse(&m.0.to_string()).into());
        };
        let Some((name, enumeration)) = self.prop(en) else {
            return Err(self.refuse(ru).into());
        };
        let kept = match (enumeration, v) {
            (None, v @ Value::Bool(_)) => v,
            (None, Value::Number(n)) if self.numbers_to_bool => Value::Bool(!n.is_zero()),
            (Some(e), v) if is_value_of(&v, e) => v,
            _ if self.mismatch_other => return Err(crate::session::type_mismatch().into()),
            _ => return Err(self.refuse(&format!("{ru}: значение другого типа")).into()),
        };
        self.values.borrow_mut().insert(name, kept);
        Ok(())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }
}

fn is_value_of(v: &Value, enumeration: &str) -> bool {
    match (catalog().find_type(enumeration), v) {
        (Some(t), Value::Object(o)) => HostObject::type_id(o.as_ref()) == TypeId::of_catalog(t),
        _ => false,
    }
}

fn enum_value(enumeration: &str, value: &str) -> Option<Value> {
    bsl_stdlib::api::system_enum_value(enumeration, value)
}

fn new_kept(
    ty: TypeIdx,
    props: Props,
    numbers_to_bool: bool,
    mismatch_other: bool,
    defaults: Vec<(&'static str, Value)>,
) -> Value {
    Value::Object(Rc::new(Kept {
        ty,
        props,
        numbers_to_bool,
        mismatch_other,
        values: RefCell::new(defaults.into_iter().collect()),
        content: None,
    }))
}

struct BatchItems {
    ty: TypeIdx,
    item_ty: TypeIdx,
    items: RefCell<Vec<Value>>,
}

impl HostObject for BatchItems {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_member(self.ty, m).into())
    }

    fn call(&self, _: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((true, _, "Add")) if args.is_empty() => {
                let item = Value::Object(Rc::new(BatchItem {
                    ty: self.item_ty,
                    data: RefCell::new(None),
                }));
                self.items.borrow_mut().push(item.clone());
                Ok(item)
            }
            Some((_, ru, _)) => Err(not_implemented(self.ty, ru).into()),
            None => Err(refuse_member(self.ty, m).into()),
        }
    }
}

struct BatchItem {
    ty: TypeIdx,
    data: RefCell<Option<Value>>,
}

impl HostObject for BatchItem {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, ru, "Data")) => self
                .data
                .borrow()
                .clone()
                .ok_or_else(|| not_implemented(self.ty, ru).into()),
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "Data")) => {
                *self.data.borrow_mut() = Some(v);
                Ok(())
            }
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }
}

fn not_implemented(ty: TypeIdx, what: &str) -> HostError {
    HostError::not_implemented(&catalog().type_info(ty).name_ru, what)
}

pub(crate) fn register(reg: &mut Registry) {
    if let Some(ty) = catalog().find_type("ProcessingPicture") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| {
                    if matches!(arg_value(ex, args, 0)?, Value::Undefined) && !args.is_empty() {
                        return Err(bsl_stdlib::bind::type_mismatch(1).into());
                    }
                    Err(not_implemented(ty, "Новый").into())
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("RepresentableDocumentBatch") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    if !args.is_empty() {
                        return Err(not_implemented(ty, "Новый: параметры").into());
                    }
                    let content = match (
                        catalog().find_type("RepresentableDocumentBatchItems"),
                        catalog().find_type("RepresentableDocumentBatchItem"),
                    ) {
                        (Some(items), Some(item)) => Some(Value::Object(Rc::new(BatchItems {
                            ty: items,
                            item_ty: item,
                            items: RefCell::new(Vec::new()),
                        }))),
                        _ => None,
                    };
                    Ok(Value::Object(Rc::new(Kept {
                        ty,
                        props: BATCH_PROPS,
                        numbers_to_bool: true,
                        mismatch_other: false,
                        values: RefCell::new(
                            [("Collate", Value::Bool(false))].into_iter().collect(),
                        ),
                        content,
                    })))
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("ClientSettings") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    if !args.is_empty() {
                        return Err(not_implemented(ty, "Новый: параметры").into());
                    }
                    Ok(new_client_settings(ty, CLIENT_SETTINGS_NEW))
                })),
            },
        );
    }
    register_interface(reg);
}

const PANEL_NAMES: &[&str] = &["ПанельРазделов"];

struct PanelItem {
    ty: TypeIdx,
    name: String,
}

struct PanelGroup {
    ty: TypeIdx,
    entries: RefCell<Vec<Value>>,
}

struct Content {
    ty: TypeIdx,
    sides: [Value; 4],
}

struct InterfaceSettings {
    ty: TypeIdx,
    content: RefCell<Option<Shape>>,
}

type Shape = [Vec<Vec<String>>; 4];

const SIDES: [&str; 4] = ["Top", "Left", "Bottom", "Right"];

fn refuse_member(ty: TypeIdx, m: MemberId) -> HostError {
    match member_name(catalog(), ty, m) {
        Some((_, ru, _)) => not_implemented(ty, ru),
        None => not_implemented(ty, &m.0.to_string()),
    }
}

macro_rules! host_basics {
    () => {
        fn type_id(&self) -> TypeId {
            TypeId::of_catalog(self.ty)
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    };
}

impl HostObject for PanelItem {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "Name")) => Ok(Value::from(self.name.as_str())),
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_member(self.ty, m).into())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }
}

impl HostObject for PanelGroup {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_member(self.ty, m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(refuse_member(self.ty, m).into());
        };
        match en {
            "Add" if args.len() == 1 => {
                let v = arg_value(ex, args, 0)?;
                if as_item(&v).is_none() && as_group(&v).is_none() {
                    return Err(
                        not_implemented(self.ty, &format!("{ru}: не элемент и не группа")).into(),
                    );
                }
                ex.charge(1)?;
                let mut entries = self.entries.borrow_mut();
                entries.push(v);
                Ok(Value::from((entries.len() - 1) as i64))
            }
            "Count" if args.is_empty() => Ok(Value::from(self.entries.borrow().len() as i64)),
            "Get" if args.len() == 1 => {
                let index = match arg_value(ex, args, 0)? {
                    Value::Number(n) => n.to_i64(),
                    _ => None,
                };
                index
                    .and_then(|i| usize::try_from(i).ok())
                    .and_then(|i| self.entries.borrow().get(i).cloned())
                    .ok_or_else(|| not_implemented(self.ty, &format!("{ru}: индекс")).into())
            }
            _ => Err(not_implemented(self.ty, ru).into()),
        }
    }
}

impl HostObject for Content {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, en)) => match SIDES.iter().position(|s| *s == en) {
                Some(i) => self
                    .sides
                    .get(i)
                    .cloned()
                    .ok_or_else(|| refuse_member(self.ty, m).into()),
                None => Err(refuse_member(self.ty, m).into()),
            },
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((false, ru, en)) if SIDES.contains(&en) => {
                Err(crate::objtab::not_writable(ru).into())
            }
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }
}

impl HostObject for InterfaceSettings {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_member(self.ty, m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(refuse_member(self.ty, m).into());
        };
        match en {
            "SetContent" if args.len() == 1 => {
                let v = arg_value(ex, args, 0)?;
                let Some(content) = as_content(&v) else {
                    return Err(not_implemented(self.ty, &format!("{ru}: не состав")).into());
                };
                let shape = shape_of(content).ok_or_else(|| {
                    not_implemented(self.ty, &format!("{ru}: состав другого вида"))
                })?;
                ex.charge(1)?;
                *self.content.borrow_mut() = Some(shape);
                Ok(Value::Undefined)
            }
            "GetContent" if args.is_empty() => {
                let shape = self.content.borrow().clone();
                let Some(shape) = shape else {
                    return Err(
                        not_implemented(self.ty, &format!("{ru}: состав по умолчанию")).into(),
                    );
                };
                if shape.iter().flatten().any(|names| names.len() != 1) {
                    return Err(not_implemented(
                        self.ty,
                        &format!("{ru}: группа не из одного элемента"),
                    )
                    .into());
                }
                new_content(|side| {
                    shape
                        .get(side)?
                        .iter()
                        .map(|names| new_item(names.first()?))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or_else(|| not_implemented(self.ty, ru).into())
            }
            _ => Err(not_implemented(self.ty, ru).into()),
        }
    }
}

fn as_item(v: &Value) -> Option<&PanelItem> {
    v.as_object()?.as_any().downcast_ref::<PanelItem>()
}

fn as_group(v: &Value) -> Option<&PanelGroup> {
    v.as_object()?.as_any().downcast_ref::<PanelGroup>()
}

fn as_content(v: &Value) -> Option<&Content> {
    v.as_object()?.as_any().downcast_ref::<Content>()
}

fn shape_of(content: &Content) -> Option<Shape> {
    let mut shape: Shape = Default::default();
    for (i, side) in content.sides.iter().enumerate() {
        for entry in as_group(side)?.entries.borrow().iter() {
            let names = if let Some(item) = as_item(entry) {
                vec![item.name.clone()]
            } else {
                as_group(entry)?
                    .entries
                    .borrow()
                    .iter()
                    .map(|e| as_item(e).map(|i| i.name.clone()))
                    .collect::<Option<Vec<_>>>()?
            };
            shape.get_mut(i)?.push(names);
        }
    }
    Some(shape)
}

fn new_item(name: &str) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceContentSettingsItem")?;
    PANEL_NAMES.contains(&name).then(|| {
        Value::Object(Rc::new(PanelItem {
            ty,
            name: name.to_owned(),
        }))
    })
}

fn new_group(entries: Vec<Value>) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceContentSettingsGroup")?;
    Some(Value::Object(Rc::new(PanelGroup {
        ty,
        entries: RefCell::new(entries),
    })))
}

fn new_content(mut side: impl FnMut(usize) -> Option<Vec<Value>>) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceContentSettings")?;
    let sides = [
        new_group(side(0)?)?,
        new_group(side(1)?)?,
        new_group(side(2)?)?,
        new_group(side(3)?)?,
    ];
    Some(Value::Object(Rc::new(Content { ty, sides })))
}

fn new_interface_settings(shape: Option<Shape>) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceSettings")?;
    Some(Value::Object(Rc::new(InterfaceSettings {
        ty,
        content: RefCell::new(shape),
    })))
}

fn no_parameters(ty: TypeIdx, args: &[Arg]) -> CallResult<()> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(not_implemented(ty, "Новый: параметры").into())
    }
}

fn register_interface(reg: &mut Registry) {
    if let Some(ty) = catalog().find_type("CommandInterfaceSettings") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    let Some(shown) = enum_value("SectionsPanelRepresentation", "PictureAndText")
                    else {
                        return Err(not_implemented(ty, "Новый").into());
                    };
                    Ok(new_kept(
                        ty,
                        COMMAND_INTERFACE_PROPS,
                        false,
                        true,
                        vec![("SectionsPanelRepresentation", shown)],
                    ))
                })),
            },
        );
        bsl_stdlib::register_codec(ty, Arc::new(CommandInterfaceCodec));
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceSettings") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    new_interface_settings(None).ok_or_else(|| not_implemented(ty, "Новый").into())
                })),
            },
        );
        bsl_stdlib::register_codec(ty, Arc::new(InterfaceCodec));
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceContentSettings") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    new_content(|_| Some(Vec::new()))
                        .ok_or_else(|| not_implemented(ty, "Новый").into())
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceContentSettingsGroup") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    new_group(Vec::new()).ok_or_else(|| not_implemented(ty, "Новый").into())
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceContentSettingsItem") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| {
                    let name = match (args.len(), arg_value(ex, args, 0)?) {
                        (1, Value::String(s)) => s.to_string_lossy(),
                        _ => return Err(not_implemented(ty, "Новый: параметры").into()),
                    };
                    new_item(&name).ok_or_else(|| {
                        not_implemented(ty, &format!("Новый: имя панели {name}")).into()
                    })
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("ClientSettings") {
        bsl_stdlib::register_codec(ty, Arc::new(ClientSettingsCodec));
    }
}

const COMMAND_INTERFACE_PROPS: Props = &[(
    "SectionsPanelRepresentation",
    Some("SectionsPanelRepresentation"),
)];

fn is_enum(v: &Value, enumeration: &str, value: &str) -> bool {
    let (Some(a), Some(b)) = (
        bsl_stdlib::enums::as_enum_value(v),
        enum_value(enumeration, value),
    ) else {
        return false;
    };
    bsl_stdlib::enums::as_enum_value(&b)
        .is_some_and(|b| a.type_idx() == b.type_idx() && a.index() == b.index())
}

fn items_of(body: &str) -> Vec<brace::Node> {
    let text = format!("{{{body}}}");
    match brace::parse(&text) {
        Ok(brace::Node::List(items)) => items,
        _ => Vec::new(),
    }
}

const COMMAND_INTERFACE_TEXT: &str = "\n{5,0,\n{0},2,1,2,0}\n";
const INTERFACE_EMPTY_TEXT: &str = "\n{0,\n{0},\n{0},\n{0},\n{0}\n}\n";
const INTERFACE_LEFT_PANEL_TEXT: &str = "\n{0,\n{0},\n{1,b2735bd3-d822-4430-ba59-c9e869693b24},\n{1,\n{\n{0,00000000-0000-0000-0000-000000000000,b553047f-c9aa-4157-978d-448ecad24248,2,0}\n},3,1,0,0},\n{0}\n}\n";

fn refused(ex: &mut Execution, ty: &str, what: &str) -> bsl_vm::Exception {
    ex.error(HostError::not_implemented(ty, what))
}

struct CommandInterfaceCodec;

impl bsl_stdlib::ValueCodec for CommandInterfaceCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &bsl_vm::ObjRef,
        w: &mut bsl_stdlib::InternalWriter,
    ) -> Result<Option<Vec<brace::Node>>, bsl_vm::Exception> {
        let kept = v.as_any().downcast_ref::<Kept>();
        let shown = kept.and_then(|k| {
            k.values
                .borrow()
                .get("SectionsPanelRepresentation")
                .cloned()
        });
        if !shown.is_some_and(|s| is_enum(&s, "SectionsPanelRepresentation", "PictureAndText")) {
            return Err(refused(
                ex,
                "НастройкиКомандногоИнтерфейса",
                "ЗначениеВСтрокуВнутр: другое отображение",
            ));
        }
        w.account(ex, COMMAND_INTERFACE_TEXT.len() as u64)?;
        Ok(Some(items_of(COMMAND_INTERFACE_TEXT)))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[brace::Node],
        r: &mut bsl_stdlib::InternalReader,
    ) -> Result<Value, bsl_vm::Exception> {
        if items != items_of(COMMAND_INTERFACE_TEXT).as_slice() {
            return Err(r.format_error(ex));
        }
        ex.construct_by_name("НастройкиКомандногоИнтерфейса", &mut [])
    }
}

fn left_panel_shape() -> Shape {
    let mut shape: Shape = Default::default();
    if let (Some(left), Some(name)) = (shape.get_mut(1), PANEL_NAMES.first()) {
        *left = vec![vec![(*name).to_owned()]];
    }
    shape
}

struct InterfaceCodec;

impl bsl_stdlib::ValueCodec for InterfaceCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &bsl_vm::ObjRef,
        w: &mut bsl_stdlib::InternalWriter,
    ) -> Result<Option<Vec<brace::Node>>, bsl_vm::Exception> {
        let shape = v
            .as_any()
            .downcast_ref::<InterfaceSettings>()
            .map(|s| s.content.borrow().clone());
        let text = match shape {
            Some(None) => INTERFACE_EMPTY_TEXT,
            Some(Some(shape)) if shape == left_panel_shape() => INTERFACE_LEFT_PANEL_TEXT,
            _ => {
                return Err(refused(
                    ex,
                    "НастройкиИнтерфейсаКлиентскогоПриложения",
                    "ЗначениеВСтрокуВнутр: состав другого вида",
                ));
            }
        };
        w.account(ex, text.len() as u64)?;
        Ok(Some(items_of(text)))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[brace::Node],
        r: &mut bsl_stdlib::InternalReader,
    ) -> Result<Value, bsl_vm::Exception> {
        let shape = if items == items_of(INTERFACE_EMPTY_TEXT).as_slice() {
            None
        } else if items == items_of(INTERFACE_LEFT_PANEL_TEXT).as_slice() {
            Some(left_panel_shape())
        } else {
            return Err(r.format_error(ex));
        };
        new_interface_settings(shape).ok_or_else(|| {
            refused(
                ex,
                "НастройкиИнтерфейсаКлиентскогоПриложения",
                "ЗначениеИзСтрокиВнутр",
            )
        })
    }
}

struct Field {
    prop: &'static str,
    enumeration: Option<&'static str>,
    mask: u32,
    values: &'static [(&'static str, u32)],
    zero: Option<&'static str>,
}

const CLIENT_SETTINGS_FIELDS: &[Field] = &[
    Field {
        prop: "ClientConnectionSpeed",
        enumeration: Some("ClientConnectionSpeed"),
        mask: 0x4,
        values: &[("Normal", 0), ("Low", 0x4)],
        zero: None,
    },
    Field {
        prop: "ApplicationFormsOpenningMode",
        enumeration: Some("ApplicationFormsOpenningMode"),
        mask: 0x10,
        values: &[("SingleWindows", 0), ("Tabs", 0x10)],
        zero: None,
    },
    Field {
        prop: "ShowNavigationAndActionsPanels",
        enumeration: None,
        mask: 0x20,
        values: &[("true", 0), ("false", 0x20)],
        zero: None,
    },
    Field {
        prop: "ShowSectionsPanel",
        enumeration: None,
        mask: 0x40,
        values: &[("true", 0), ("false", 0x40)],
        zero: None,
    },
    Field {
        prop: "ClientApplicationInterfaceVariant",
        enumeration: Some("ClientApplicationInterfaceVariant"),
        mask: 0x2080,
        values: &[("Version8_2", 0), ("Taxi", 0x80), ("Version8_5", 0x2000)],
        zero: None,
    },
    Field {
        prop: "ClientApplicationFormScaleVariant",
        enumeration: Some("ClientApplicationFormScaleVariant"),
        mask: 0x600,
        values: &[
            ("Auto", 0),
            ("Normal", 0x200),
            ("Compact", 0x600),
            ("NormalIfPossible", 0x600),
        ],
        zero: None,
    },
    Field {
        prop: "ClientApplicationTheme",
        enumeration: Some("ClientApplicationTheme"),
        mask: 0xC000,
        values: &[("Auto", 0), ("Light", 0x4000), ("Dark", 0xC000)],
        zero: None,
    },
    Field {
        prop: "MainClientApplicationWindowInterfaceVariant",
        enumeration: Some("MainClientApplicationWindowInterfaceVariant"),
        mask: 0x3_0000,
        values: &[("NavigationLeft", 0x2_0000), ("NavigationTop", 0x3_0000)],
        zero: Some("NavigationLeft"),
    },
    Field {
        prop: "ClientApplicationWindowsOpenVariant",
        enumeration: Some("ClientApplicationWindowsOpenVariant"),
        mask: 0xC_0000,
        values: &[
            ("OpenDataInDialogs", 0x8_0000),
            ("OpenDataInTabs", 0xC_0000),
        ],
        zero: Some("OpenDataInDialogs"),
    },
    Field {
        prop: "ClientApplicationScaleVariant",
        enumeration: Some("ClientApplicationScaleVariant"),
        mask: 0x30_0000,
        values: &[("Auto", 0), ("Normal", 0x10_0000), ("Compact", 0x30_0000)],
        zero: None,
    },
];

const CLIENT_SETTINGS_NEW: u32 = 16;

impl Field {
    fn read(&self, code: u32) -> Option<&'static str> {
        let bits = code & self.mask;
        self.values
            .iter()
            .find(|(_, b)| *b == bits)
            .map(|(name, _)| *name)
            .or(if bits == 0 { self.zero } else { None })
    }

    fn value(&self, name: &str) -> Option<Value> {
        match self.enumeration {
            None => Some(Value::Bool(name == "true")),
            Some(e) => enum_value(e, name),
        }
    }

    fn bits(&self, v: &Value) -> Option<u32> {
        let name = match (self.enumeration, v) {
            (None, Value::Bool(b)) => {
                if *b {
                    "true"
                } else {
                    "false"
                }
            }
            (None, _) => return None,
            (Some(e), v) => {
                let (ty, value) = bsl_stdlib::api::system_enum_names(v)?;
                if ty != e {
                    return None;
                }
                value
            }
        };
        self.values
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, b)| *b)
    }
}

fn known_client_code(code: u32) -> bool {
    let mask = CLIENT_SETTINGS_FIELDS.iter().fold(0, |m, f| m | f.mask);
    code & !mask == 0
        && CLIENT_SETTINGS_FIELDS
            .iter()
            .all(|f| f.read(code).is_some())
}

fn client_settings_text(code: u32) -> String {
    format!("\n{{2,{code},\"\",\n{{0}}\n}}\n")
}

struct ClientSettings {
    ty: TypeIdx,
    code: std::cell::Cell<u32>,
}

fn new_client_settings(ty: TypeIdx, code: u32) -> Value {
    Value::Object(Rc::new(ClientSettings {
        ty,
        code: std::cell::Cell::new(code),
    }))
}

impl ClientSettings {
    fn field(&self, m: MemberId) -> Result<&'static Field, HostError> {
        match member_name(catalog(), self.ty, m) {
            Some((false, ru, en)) => CLIENT_SETTINGS_FIELDS
                .iter()
                .find(|f| f.prop == en)
                .ok_or_else(|| not_implemented(self.ty, ru)),
            _ => Err(refuse_member(self.ty, m)),
        }
    }
}

impl HostObject for ClientSettings {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let field = self.field(m)?;
        field
            .read(self.code.get())
            .and_then(|name| field.value(name))
            .ok_or_else(|| refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let field = self.field(m)?;
        let Some(bits) = field.bits(&v) else {
            let ru = member_name(catalog(), self.ty, m).map_or("", |(_, ru, _)| ru);
            return Err(not_implemented(self.ty, &format!("{ru}: значение другого типа")).into());
        };
        self.code.set(self.code.get() & !field.mask | bits);
        Ok(())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }
}

struct ClientSettingsCodec;

impl bsl_stdlib::ValueCodec for ClientSettingsCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &bsl_vm::ObjRef,
        w: &mut bsl_stdlib::InternalWriter,
    ) -> Result<Option<Vec<brace::Node>>, bsl_vm::Exception> {
        let Some(settings) = v.as_any().downcast_ref::<ClientSettings>() else {
            return Err(refused(
                ex,
                "НастройкиКлиентскогоПриложения",
                "ЗначениеВСтрокуВнутр",
            ));
        };
        let text = client_settings_text(settings.code.get());
        w.account(ex, text.len() as u64)?;
        Ok(Some(items_of(&text)))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[brace::Node],
        r: &mut bsl_stdlib::InternalReader,
    ) -> Result<Value, bsl_vm::Exception> {
        let code = match items.first() {
            Some(brace::Node::List(inner)) => match inner.get(1) {
                Some(brace::Node::Atom(a)) if a.bytes().all(|b| b.is_ascii_digit()) => {
                    a.parse::<u32>().ok()
                }
                _ => None,
            },
            _ => None,
        };
        let Some(code) = code.filter(|c| items == items_of(&client_settings_text(*c)).as_slice())
        else {
            return Err(r.format_error(ex));
        };
        if !known_client_code(code) {
            return Err(refused(
                ex,
                "НастройкиКлиентскогоПриложения",
                &format!("ЗначениеИзСтрокиВнутр: код {code}"),
            ));
        }
        let ty = catalog().find_type("ClientSettings").ok_or_else(|| {
            refused(
                ex,
                "НастройкиКлиентскогоПриложения",
                "ЗначениеИзСтрокиВнутр",
            )
        })?;
        Ok(new_client_settings(ty, code))
    }
}
