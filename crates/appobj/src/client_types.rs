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

struct Field {
    prop: &'static str,
    enumeration: Option<&'static str>,
    names: &'static [&'static str],
    get: fn(u32) -> &'static str,
    set: fn(u32, &str) -> u32,
}

fn with(code: u32, bit: u32, on: bool) -> u32 {
    if on { code | bit } else { code & !bit }
}

const CLIENT_SETTINGS_FIELDS: &[Field] = &[
    Field {
        prop: "ClientConnectionSpeed",
        enumeration: Some("ClientConnectionSpeed"),
        names: &["Normal", "Low"],
        get: |c| if c & 0x4 != 0 { "Low" } else { "Normal" },
        set: |c, v| with(c, 0x4, v == "Low"),
    },
    Field {
        prop: "ApplicationFormsOpenningMode",
        enumeration: Some("ApplicationFormsOpenningMode"),
        names: &["SingleWindows", "Tabs"],
        get: |c| {
            if c & 0x10 != 0 {
                "Tabs"
            } else {
                "SingleWindows"
            }
        },
        set: |c, v| with(c, 0x10, v == "Tabs"),
    },
    Field {
        prop: "ShowSectionsPanel",
        enumeration: None,
        names: &["true", "false"],
        get: |c| if c & 0x40 != 0 { "false" } else { "true" },
        set: |c, v| with(c, 0x40, v == "false"),
    },
    Field {
        prop: "ShowNavigationAndActionsPanels",
        enumeration: None,
        names: &["true", "false"],
        get: |c| if c & 0x20 != 0 { "false" } else { "true" },
        set: |c, v| with(c, 0x20, v == "false"),
    },
    Field {
        prop: "ClientApplicationInterfaceVariant",
        enumeration: Some("ClientApplicationInterfaceVariant"),
        names: &["Version8_2", "Taxi", "Version8_5"],
        get: |c| {
            if c & 0x80 != 0 {
                "Taxi"
            } else if c & 0x2000 != 0 {
                "Version8_5"
            } else {
                "Version8_2"
            }
        },
        set: |c, v| {
            let c = c & !(0x80 | 0x2000 | 0x100);
            match v {
                "Taxi" => c | 0x80,
                "Version8_5" => c | 0x2000,
                _ => c,
            }
        },
    },
    Field {
        prop: "ClientApplicationFormScaleVariant",
        enumeration: Some("ClientApplicationFormScaleVariant"),
        names: &["Auto", "Normal", "Compact", "NormalIfPossible"],
        get: |c| match (c & 0x200 != 0, c & 0x400 != 0) {
            (false, _) => "Auto",
            (true, true) => "Compact",
            (true, false) => "Normal",
        },
        set: |c, v| match v {
            "Auto" => c & !0x200,
            "Normal" => (c | 0x200) & !0x400,
            _ => c | 0x600,
        },
    },
    Field {
        prop: "ClientApplicationTheme",
        enumeration: Some("ClientApplicationTheme"),
        names: &["Auto", "Light", "Dark"],
        get: |c| match (c & 0x4000 != 0, c & 0x8000 != 0) {
            (false, _) => "Auto",
            (true, true) => "Dark",
            (true, false) => "Light",
        },
        set: |c, v| match v {
            "Auto" => c & !0x4000,
            "Light" => (c | 0x4000) & !0x8000,
            _ => c | 0xC000,
        },
    },
    Field {
        prop: "MainClientApplicationWindowInterfaceVariant",
        enumeration: Some("MainClientApplicationWindowInterfaceVariant"),
        names: &["NavigationLeft", "NavigationTop"],
        get: |c| {
            if c & 0x1_0000 != 0 {
                "NavigationTop"
            } else {
                "NavigationLeft"
            }
        },
        set: |c, v| with(c, 0x1_0000, v == "NavigationTop") | 0x2_0000,
    },
    Field {
        prop: "ClientApplicationWindowsOpenVariant",
        enumeration: Some("ClientApplicationWindowsOpenVariant"),
        names: &["OpenDataInDialogs", "OpenDataInTabs"],
        get: |c| {
            if c & 0x4_0000 != 0 {
                "OpenDataInTabs"
            } else {
                "OpenDataInDialogs"
            }
        },
        set: |c, v| with(c, 0x4_0000, v == "OpenDataInTabs") | 0x8_0000,
    },
    Field {
        prop: "ClientApplicationScaleVariant",
        enumeration: Some("ClientApplicationScaleVariant"),
        names: &["Auto", "Normal", "Compact"],
        get: |c| match (c & 0x10_0000 != 0, c & 0x20_0000 != 0) {
            (false, _) => "Auto",
            (true, true) => "Compact",
            (true, false) => "Normal",
        },
        set: |c, v| match v {
            "Auto" => c & !0x10_0000,
            "Normal" => (c | 0x10_0000) & !0x20_0000,
            _ => c | 0x30_0000,
        },
    },
];

const CLIENT_SETTINGS_NEW: u32 = 16;

impl Field {
    fn value(&self, name: &str) -> Option<Value> {
        match self.enumeration {
            None => Some(Value::Bool(name == "true")),
            Some(e) => enum_value(e, name),
        }
    }

    fn name_of(&self, v: &Value) -> Option<&'static str> {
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
        self.names.iter().copied().find(|n| *n == name)
    }
}

struct ClientSettings {
    ty: TypeIdx,
    code: std::cell::Cell<u32>,
    debug: String,
    style: brace::Node,
}

fn new_client_settings(ty: TypeIdx, code: u32) -> Value {
    with_rest(ty, code, String::new(), auto_style())
}

fn with_rest(ty: TypeIdx, code: u32, debug: String, style: brace::Node) -> Value {
    Value::Object(Rc::new(ClientSettings {
        ty,
        code: std::cell::Cell::new(code),
        debug,
        style,
    }))
}

fn auto_style() -> brace::Node {
    brace::Node::List(vec![brace::Node::int(0)])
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
            .value((field.get)(self.code.get()))
            .ok_or_else(|| refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let field = self.field(m)?;
        let Some(name) = field.name_of(&v) else {
            let ru = member_name(catalog(), self.ty, m).map_or("", |(_, ru, _)| ru);
            return Err(not_implemented(self.ty, &format!("{ru}: значение другого типа")).into());
        };
        self.code.set((field.set)(self.code.get(), name));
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
        w.account(ex, settings.debug.len() as u64 + 32)?;
        Ok(Some(vec![brace::Node::List(vec![
            brace::Node::int(2),
            brace::Node::int(i64::from(settings.code.get())),
            brace::Node::str(settings.debug.clone()),
            settings.style.clone(),
        ])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[brace::Node],
        r: &mut bsl_stdlib::InternalReader,
    ) -> Result<Value, bsl_vm::Exception> {
        let parsed = (|| {
            let [brace::Node::List(inner)] = items else {
                return None;
            };
            let version = inner.first()?.as_i64()?;
            let code = match inner.get(1)? {
                brace::Node::Atom(a) if a.bytes().all(|b| b.is_ascii_digit()) => {
                    a.parse::<u32>().ok()?
                }
                _ => return None,
            };
            let debug = if version >= 1 {
                match inner.get(2)? {
                    brace::Node::Str(s) => s.clone(),
                    _ => return None,
                }
            } else {
                String::new()
            };
            let style = if version >= 2 {
                inner
                    .get(3)?
                    .as_list()
                    .map(|l| brace::Node::List(l.to_vec()))?
            } else {
                auto_style()
            };
            Some((code, debug, style))
        })();
        let Some((code, debug, style)) = parsed else {
            return Err(r.format_error(ex));
        };
        let ty = catalog().find_type("ClientSettings").ok_or_else(|| {
            refused(
                ex,
                "НастройкиКлиентскогоПриложения",
                "ЗначениеИзСтрокиВнутр",
            )
        })?;
        Ok(with_rest(ty, code, debug, style))
    }
}
