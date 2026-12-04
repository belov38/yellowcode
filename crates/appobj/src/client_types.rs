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

const CLIENT_SETTINGS_PROPS: Props = &[
    ("ShowNavigationAndActionsPanels", None),
    ("ShowSectionsPanel", None),
    (
        "ApplicationFormsOpenningMode",
        Some("ApplicationFormsOpenningMode"),
    ),
    (
        "ClientApplicationInterfaceVariant",
        Some("ClientApplicationInterfaceVariant"),
    ),
];

struct Kept {
    ty: TypeIdx,
    props: Props,
    numbers_to_bool: bool,
    values: RefCell<BTreeMap<&'static str, Value>>,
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
    defaults: Vec<(&'static str, Value)>,
) -> Value {
    Value::Object(Rc::new(Kept {
        ty,
        props,
        numbers_to_bool,
        values: RefCell::new(defaults.into_iter().collect()),
    }))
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
                    Ok(new_kept(
                        ty,
                        BATCH_PROPS,
                        true,
                        vec![("Collate", Value::Bool(false))],
                    ))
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
                    let (Some(mode), Some(variant)) = (
                        enum_value("ApplicationFormsOpenningMode", "Tabs"),
                        enum_value("ClientApplicationInterfaceVariant", "Version8_2"),
                    ) else {
                        return Err(not_implemented(ty, "Новый").into());
                    };
                    Ok(new_kept(
                        ty,
                        CLIENT_SETTINGS_PROPS,
                        false,
                        vec![
                            ("ShowNavigationAndActionsPanels", Value::Bool(true)),
                            ("ShowSectionsPanel", Value::Bool(true)),
                            ("ApplicationFormsOpenningMode", mode),
                            ("ClientApplicationInterfaceVariant", variant),
                        ],
                    ))
                })),
            },
        );
    }
}
