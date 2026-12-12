use super::types;
use crate::bind::{arg_str, arg_value, msg, type_mismatch, with_other};
use crate::collections::{ctor_not_implemented, not_implemented, property_name, property_ru};
use crate::enums::{as_enum_value, enum_value};
use bsl_prim::Str;
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, Value};
use std::any::Any;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadSettings {
    pub version: String,
    pub lang: String,
    pub space: &'static str,
    pub validation: &'static str,
    pub ignore_decl: bool,
    pub ignore_doctype: bool,
    pub ignore_pi: bool,
    pub ignore_comments: bool,
    pub ignore_whitespace: bool,
    pub cdata_as_text: bool,
    pub use_ignorable_whitespace: bool,
}

impl Default for ReadSettings {
    fn default() -> ReadSettings {
        ReadSettings {
            version: "1.0".into(),
            lang: String::new(),
            space: "Default",
            validation: "NoValidate",
            ignore_decl: true,
            ignore_doctype: true,
            ignore_pi: false,
            ignore_comments: false,
            ignore_whitespace: true,
            cdata_as_text: false,
            use_ignorable_whitespace: false,
        }
    }
}

impl ReadSettings {
    pub(crate) fn of_source() -> ReadSettings {
        ReadSettings {
            ignore_comments: true,
            cdata_as_text: true,
            ..ReadSettings::default()
        }
    }
}

pub(crate) struct ReadSettingsObject(pub ReadSettings);

impl ReadSettingsObject {
    pub(crate) fn of(v: &Value) -> Option<&ReadSettings> {
        v.as_object()?
            .as_any()
            .downcast_ref::<ReadSettingsObject>()
            .map(|s| &s.0)
    }

    pub(crate) fn new_value(ex: &mut Execution, s: ReadSettings) -> CallResult<Value> {
        ex.reserve(
            (std::mem::size_of::<ReadSettingsObject>() as u64)
                .saturating_add(s.version.len() as u64)
                .saturating_add(s.lang.len() as u64),
        )?;
        Ok(Value::Object(Rc::new(ReadSettingsObject(s))))
    }
}

fn bool_param(
    ex: &mut Execution,
    a: Option<&Arg>,
    param: usize,
    default: bool,
) -> CallResult<bool> {
    match arg_value(ex, a)? {
        Value::Undefined => Ok(default),
        Value::Bool(b) => Ok(b),
        _ => Err(with_other(type_mismatch(param), true).into()),
    }
}

fn enum_param(
    ex: &mut Execution,
    a: Option<&Arg>,
    t: platform_catalog::TypeIdx,
    param: usize,
    default: &'static str,
) -> CallResult<&'static str> {
    let v = arg_value(ex, a)?;
    if matches!(v, Value::Undefined) {
        return Ok(default);
    }
    match as_enum_value(&v) {
        Some(e) if e.type_idx() == t => Ok(e.name_en()),
        _ => Err(with_other(type_mismatch(param), true).into()),
    }
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 11 {
        return Err(ctor_not_implemented(types().reader_settings).into());
    }
    let d = ReadSettings::default();
    let text = |ex: &mut Execution, a: Option<&Arg>, default: &str| -> CallResult<String> {
        Ok(match arg_value(ex, a)? {
            Value::Undefined => default.to_string(),
            _ => arg_str(ex, a)?.to_string_lossy(),
        })
    };
    let s = ReadSettings {
        version: text(ex, args.first(), &d.version)?,
        lang: text(ex, args.get(1), &d.lang)?,
        space: enum_param(ex, args.get(2), types().space, 3, d.space)?,
        validation: enum_param(ex, args.get(3), types().validation, 4, d.validation)?,
        ignore_decl: bool_param(ex, args.get(4), 5, d.ignore_decl)?,
        ignore_doctype: bool_param(ex, args.get(5), 6, d.ignore_doctype)?,
        ignore_pi: bool_param(ex, args.get(6), 7, d.ignore_pi)?,
        ignore_comments: bool_param(ex, args.get(7), 8, d.ignore_comments)?,
        ignore_whitespace: bool_param(ex, args.get(8), 9, d.ignore_whitespace)?,
        cdata_as_text: bool_param(ex, args.get(9), 10, d.cdata_as_text)?,
        use_ignorable_whitespace: bool_param(ex, args.get(10), 11, d.use_ignorable_whitespace)?,
    };
    ReadSettingsObject::new_value(ex, s)
}

impl HostObject for ReadSettingsObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().reader_settings)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("ПараметрыЧтенияXML")))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().reader_settings;
        let s = &self.0;
        match property_name(t, m) {
            Some("Version") => Some(Value::from(s.version.as_str())),
            Some("Lang") => Some(Value::from(s.lang.as_str())),
            Some("Space") => enum_value(types().space, s.space),
            Some("ValidationType") => enum_value(types().validation, s.validation),
            Some("IgnoreXMLDeclaration") => Some(Value::Bool(s.ignore_decl)),
            Some("IgnoreDocumentType") => Some(Value::Bool(s.ignore_doctype)),
            Some("IgnoreProcessingInstructions") => Some(Value::Bool(s.ignore_pi)),
            Some("IgnoreComments") => Some(Value::Bool(s.ignore_comments)),
            Some("IgnoreWhitespace") => Some(Value::Bool(s.ignore_whitespace)),
            Some("CDATASectionAsText") => Some(Value::Bool(s.cdata_as_text)),
            Some("UseIgnorableWhitespace") => Some(Value::Bool(s.use_ignorable_whitespace)),
            _ => None,
        }
        .ok_or_else(|| not_implemented(t, m).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().reader_settings;
        Err(match property_name(t, m) {
            Some(_) => HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(property_ru(t, m))
                .raw()
                .into(),
            None => not_implemented(t, m).into(),
        })
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(types().reader_settings, m).into())
    }
}
