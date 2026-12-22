use super::{NS_UI, SharedOf, data_bool, data_decimal, enum_val, prop, prop_text, types};
use crate::bind::{arg_str, arg_value, key_error, msg, type_mismatch};
use crate::collections::{
    ctor_not_implemented, method_name, not_implemented, property_name, property_ru,
};
use crate::fs::{fs, fs_error};
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use crate::serial::kind::guid_text;
use crate::values::{binary_data_arc, binary_data_bytes, new_binary_data_arc};
use crate::xdto::{XdtoCodec, XdtoCtx, XdtoData};
use brace::Node;
use bsl_lib::xdto::QName;
use bsl_vm::{
    Arg, CallResult, Category, CategorySet, Exception, Execution, HostError, HostObject, MemberId,
    ObjRef, SharedValue, TypeId, Value,
};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

pub(crate) struct Picture {
    data: Option<Arc<[u8]>>,
    transparent: bool,
    pixel: (i32, i32),
    library: Option<LibraryRef>,
    library_name: Option<Arc<str>>,
    library_source: Option<Arc<super::picture_lib::LibrarySource>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LibraryBytes {
    Bytes(Arc<[u8]>),
    Refused(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LibraryRef {
    Guid([u8; 16]),
    Id(i32),
}

pub fn picture_bytes(value: &Value) -> Option<(Option<Arc<[u8]>>, bool)> {
    picture_parts(value).map(|p| (p.data, p.transparent))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureParts {
    pub data: Option<Arc<[u8]>>,
    pub transparent: bool,
    pub pixel: (i32, i32),
}

pub fn picture_parts(value: &Value) -> Option<PictureParts> {
    let p = value.as_object()?.as_any().downcast_ref::<Picture>()?;
    if p.library.is_some() {
        return None;
    }
    Some(PictureParts {
        data: p.data.clone(),
        transparent: p.transparent,
        pixel: p.pixel,
    })
}

pub fn picture_of_parts(parts: PictureParts) -> Value {
    Value::Object(Rc::new(Picture {
        data: parts.data,
        transparent: parts.transparent,
        pixel: parts.pixel,
        library: None,
        library_name: None,
        library_source: None,
    }))
}

pub(super) fn comparison_resources(value: &Value) -> Option<(u64, u64)> {
    let picture = value.as_object()?.as_any().downcast_ref::<Picture>()?;
    Some((
        picture.data.as_ref().map_or(0, |b| b.len()) as u64 / 64 + 1,
        0,
    ))
}

type PictureData = (
    Option<Arc<[u8]>>,
    bool,
    (i32, i32),
    Option<LibraryRef>,
    Option<Arc<super::picture_lib::LibrarySource>>,
    Option<Arc<str>>,
);

const NO_PIXEL: (i32, i32) = (-1, -1);

fn new_picture(data: Option<Arc<[u8]>>, transparent: bool) -> Value {
    Value::Object(Rc::new(Picture {
        data,
        transparent,
        pixel: NO_PIXEL,
        library: None,
        library_name: None,
        library_source: None,
    }))
}

pub(crate) fn is_empty_picture(v: &Value) -> bool {
    v.as_object()
        .and_then(|o| o.as_any().downcast_ref::<Picture>())
        .is_some_and(|p| p.library.is_none() && p.data.is_none())
}

pub(crate) fn is_picture(v: &Value) -> bool {
    v.as_object()
        .is_some_and(|o| o.as_any().downcast_ref::<Picture>().is_some())
}

pub(super) fn library_ref(v: &Value) -> Option<LibraryRef> {
    v.as_object()?.as_any().downcast_ref::<Picture>()?.library
}

pub(super) fn library_picture(
    r: LibraryRef,
    name: Option<Arc<str>>,
    source: Option<Arc<super::picture_lib::LibrarySource>>,
) -> Value {
    Value::Object(Rc::new(Picture {
        data: None,
        transparent: false,
        pixel: NO_PIXEL,
        library: Some(r),
        library_name: name,
        library_source: source,
    }))
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.is_empty() {
        return Ok(new_picture(None, false));
    }
    if args.len() > 2 {
        return Err(ctor_not_implemented(types().picture).into());
    }
    let first = arg_value(ex, args.first())?;
    if matches!(first, Value::Undefined) {
        if args.len() > 1 {
            return Err(ctor_not_implemented(types().picture).into());
        }
        return Ok(new_picture(None, false));
    }
    let data = match &first {
        Value::String(_) => {
            let path = arg_str(ex, args.first())?.to_string_lossy();
            let f = fs(ex, &path)?;
            if let Some(st) = f.get().stat(&path).map_err(fs_error)? {
                crate::binary::guard_bytes(ex, st.size)?;
            }
            Arc::from(f.get().read(&path).map_err(fs_error)?)
        }
        v => match binary_data_arc(v) {
            Some(b) => b,
            None => return Err(type_mismatch(1).into()),
        },
    };
    let transparent = match arg_value(ex, args.get(1))? {
        Value::Undefined => false,
        Value::Bool(b) => b,
        _ => return Err(type_mismatch(2).into()),
    };
    Ok(new_picture(Some(data), transparent))
}

fn format_of(b: &[u8]) -> &'static str {
    let starts = |p: &[u8]| b.starts_with(p);
    if starts(b"\x89PNG\r\n\x1a\n") {
        "PNG"
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        "GIF"
    } else if starts(&[0xFF, 0xD8, 0xFF]) {
        "JPEG"
    } else if starts(b"BM") {
        "BMP"
    } else if starts(b"II*\0") || starts(b"MM\0*") {
        "TIFF"
    } else if starts(&[0, 0, 1, 0]) {
        "Icon"
    } else if starts(&[0xD7, 0xCD, 0xC6, 0x9A]) || starts(&[1, 0, 9, 0]) {
        "WMF"
    } else if b.get(40..44) == Some(b" EMF") {
        "EMF"
    } else if b.windows(4).take(512).any(|w| w == b"<svg") {
        "SVG"
    } else {
        "UnknownFormat"
    }
}

impl Picture {
    fn kind_name(&self) -> &'static str {
        if self.library.is_some() {
            "FromLib"
        } else if self.data.is_some() {
            "Absolute"
        } else {
            "Empty"
        }
    }
}

impl HostObject for Picture {
    fn retained_memory(&self, visit: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        if let Some(data) = &self.data {
            visit.allocation(
                Arc::as_ptr(data).cast::<()>() as usize,
                crate::session::shared_bytes(&**data),
            )?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().picture)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().picture;
        match property_name(t, m) {
            Some("Type") => Ok(enum_val(types().picture_type, self.kind_name())),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().picture;
        match property_ru(t, m) {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let t = types().picture;
        if let Some(library) = self.library {
            let name = method_name(t, m);
            let bytes = match (name, library, &self.library_source) {
                (Some("GetBinaryData" | "Format"), LibraryRef::Guid(g), Some(source)) => {
                    Some(source.bytes(ex, &g)?)
                }
                _ => None,
            };
            return match (name, &bytes) {
                (Some("GetBinaryData"), Some(LibraryBytes::Bytes(b))) => {
                    Ok(new_binary_data_arc(b.clone()))
                }
                (Some("Format"), Some(LibraryBytes::Bytes(b))) => {
                    Ok(enum_val(types().picture_format, format_of(b)))
                }
                (Some(member @ ("GetBinaryData" | "Format")), Some(LibraryBytes::Refused(why))) => {
                    let ru = if member == "Format" {
                        "Формат"
                    } else {
                        "ПолучитьДвоичныеДанные"
                    };
                    Err(not_implemented_member(&format!("{ru}: {why}")).into())
                }
                _ => Err(not_implemented(t, m).into()),
            };
        }
        match method_name(t, m) {
            Some("Format") => match &self.data {
                Some(b) => Ok(enum_val(types().picture_format, format_of(b))),
                None => {
                    ex.charge(1)?;
                    let mut e = key_error(msg::PICTURE_TYPE, Vec::new(), String::new());
                    e.categories = Some(CategorySet::of(&[
                        Category::AllErrors,
                        Category::ScriptRuntimeError,
                        Category::ScriptUseError,
                    ]));
                    Err(e.into())
                }
            },
            Some("GetBinaryData") => Ok(match &self.data {
                Some(b) => new_binary_data_arc(b.clone()),
                None => Value::Undefined,
            }),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<Picture>()?;
        if self.library.is_none() && o.library.is_none() && self.data.is_none() && o.data.is_none()
        {
            return Some(true);
        }
        Some(
            self.library == o.library
                && self.transparent == o.transparent
                && (!self.transparent || self.pixel == o.pixel)
                && self.data == o.data,
        )
    }

    fn boost_hash(&self) -> Option<i32> {
        match &self.library {
            Some(LibraryRef::Guid(g)) => return Some(bsl_prim::boost_hash::bytes(g)),
            Some(LibraryRef::Id(id)) => {
                return Some(bsl_prim::boost_hash::bytes(&id.to_le_bytes()));
            }
            None => {}
        }
        let h = bsl_prim::boost_hash::bytes(self.data.as_deref().unwrap_or(&[]));
        Some(h ^ i32::from(self.transparent))
    }

    fn to_shared(&self) -> Option<SharedValue> {
        let data: PictureData = (
            self.data.clone(),
            self.transparent,
            self.pixel,
            self.library,
            self.library_source.clone(),
            self.library_name.clone(),
        );
        Some(SharedValue::Object(Arc::new(SharedOf::new(data, |d| {
            Value::Object(Rc::new(Picture {
                data: d.0.clone(),
                transparent: d.1,
                pixel: d.2,
                library: d.3,
                library_name: d.5.clone(),
                library_source: d.4.clone(),
            }))
        }))))
    }
}

pub(super) struct PictureCodec;

fn not_implemented_member(what: &str) -> HostError {
    HostError::not_implemented(crate::collections::type_name_ru(types().picture), what)
}

fn picture_of(v: &ObjRef) -> Option<&Picture> {
    v.as_any().downcast_ref::<Picture>()
}

impl ValueCodec for PictureCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(p) = picture_of(v) else {
            return Ok(None);
        };
        let int = Node::int;
        if let Some(r) = &p.library {
            if w.is_storage() {
                return Err(ex.error(not_implemented_member("ХранилищеЗначения")));
            }
            w.account(ex, 80)?;
            let body = vec![
                int(4),
                int(1),
                match r {
                    LibraryRef::Guid(g) => Node::List(vec![int(0), Node::Atom(guid_text(g))]),
                    LibraryRef::Id(id) => Node::List(vec![int(i64::from(*id))]),
                },
                Node::str(""),
                int(i64::from(p.pixel.0)),
                int(i64::from(p.pixel.1)),
                int(i64::from(p.transparent)),
                int(0),
                Node::str(""),
            ];
            return Ok(Some(vec![Node::List(body)]));
        }
        let body = match &p.data {
            None => vec![
                int(4),
                int(0),
                Node::List(vec![int(0)]),
                Node::str(""),
                int(-1),
                int(-1),
                int(0),
                int(0),
                Node::str(""),
            ],
            Some(b) => {
                let data = if w.is_storage() {
                    ex.reserve(b.len() as u64)?;
                    int(w.attach(b.to_vec()).map_or(0, |n| n as i64))
                } else {
                    let text = (b.len() as u64).div_ceil(3).saturating_mul(4);
                    ex.reserve(text.saturating_mul(2))?;
                    w.account(ex, text + text / 32)?;
                    brace::base64_atom(b, brace::Newline::Lf, true)
                };
                vec![
                    int(4),
                    int(3),
                    Node::List(vec![int(0)]),
                    Node::str(""),
                    int(i64::from(p.pixel.0)),
                    int(i64::from(p.pixel.1)),
                    int(i64::from(p.transparent)),
                    Node::List(vec![Node::List(vec![data])]),
                    int(0),
                    Node::str(""),
                ]
            }
        };
        Ok(Some(vec![Node::List(body)]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let Some(b) = items.iter().find_map(Node::as_list) else {
            return Err(r.format_error(ex));
        };
        match b.get(1).and_then(Node::as_i64) {
            Some(0) => Ok(new_picture(None, false)),
            Some(3) => {
                let transparent = b.get(6).and_then(Node::as_i64) == Some(1);
                let coord = |i: usize| {
                    b.get(i)
                        .and_then(Node::as_i64)
                        .and_then(|v| i32::try_from(v).ok())
                        .unwrap_or(-1)
                };
                let pixel = (coord(4), coord(5));
                let made = |data: Vec<u8>| {
                    picture_of_parts(PictureParts {
                        data: Some(Arc::from(data)),
                        transparent,
                        pixel,
                    })
                };
                let atom = b
                    .get(7)
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .and_then(Node::as_list)
                    .and_then(|l| l.first())
                    .and_then(Node::as_atom);
                let Some(atom) = atom else {
                    return Err(r.format_error(ex));
                };
                if atom.starts_with("#base64:") {
                    ex.reserve((atom.len() as u64).saturating_mul(2))?;
                    return match Node::atom(atom).base64() {
                        Some(bytes) => Ok(made(bytes)),
                        None => Err(r.format_error(ex)),
                    };
                }
                match atom.parse::<usize>().ok().and_then(|n| r.stream(n)) {
                    Some(bytes) => {
                        ex.reserve(bytes.len() as u64)?;
                        Ok(made(bytes.to_vec()))
                    }
                    None if r.is_storage() && atom.parse::<usize>().is_ok() => Ok(made(Vec::new())),
                    None => Err(r.format_error(ex)),
                }
            }
            Some(1) => Err(ex.error(not_implemented_member("ЗначениеИзСтрокиВнутр"))),
            _ => Err(r.format_error(ex)),
        }
    }
}

fn ui_picture() -> QName {
    QName::new(NS_UI, "Picture")
}

fn library_of_xdto(
    ex: &mut Execution,
    r: &str,
    transparent: bool,
    pixel: (i32, i32),
) -> Result<Value, Exception> {
    let r = r.trim();
    let (prefix, local) = match r.strip_prefix('{') {
        Some(rest) => ("", rest.split_once('}').map_or(rest, |(_, l)| l)),
        None => r.rsplit_once(':').unwrap_or(("", r)),
    };
    let name_like = |t: &str| {
        t.chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
            && t.chars().all(|c| c.is_alphanumeric() || c == '_')
    };
    let prefix_ok = prefix.is_empty()
        || name_like(&prefix.replace(['-', '.'], "_")) && !prefix.starts_with(['-', '.']);
    if !prefix_ok || !name_like(local) {
        return Err(ex.error(not_implemented_member("XDTO (ref не именем)")));
    }
    let library = ex.global_property("БиблиотекаКартинок")?;
    let found = match library.as_object() {
        Some(o) => match o.find_member(local) {
            Some(m) => Some(o.get(ex, m).map_err(|e| ex.call_error(e))?),
            None => None,
        },
        None => return Err(ex.error(not_implemented_member("XDTO (ref)"))),
    };
    let Some(found) = found else {
        return Ok(new_picture(None, false));
    };
    let Some(p) = found
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<Picture>())
    else {
        return Err(ex.error(not_implemented_member("XDTO (ref)")));
    };
    Ok(Value::Object(Rc::new(Picture {
        data: None,
        transparent,
        pixel,
        library: p.library,
        library_name: p.library_name.clone(),
        library_source: p.library_source.clone(),
    })))
}

impl XdtoCodec for PictureCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(p) = picture_of(v) else {
            return Err(s.mismatch(ex));
        };
        let library_name = match (&p.library, &p.library_name) {
            (Some(_), Some(name)) => Some(name.clone()),
            (Some(_), None) => return Err(ex.error(not_implemented_member("XDTO"))),
            (None, _) => None,
        };
        let mut props = Vec::new();
        if !p.transparent {
            props.push(("t".to_string(), vec![data_bool(false)]));
        } else {
            for (name, v) in [("tx", p.pixel.0), ("ty", p.pixel.1)] {
                if v != -1 {
                    props.push((
                        name.to_string(),
                        vec![data_decimal(bsl_prim::Number::from_i64(i64::from(v)))],
                    ));
                }
            }
        }
        if let Some(name) = library_name {
            s.account(ex, name.len() as u64)?;
            props.push((
                "ref".to_string(),
                vec![super::data_text(
                    QName::new(NS_UI, "PictureRef"),
                    &QName::new(NS_UI, &name).clark(),
                )],
            ));
        }
        if let Some(b) = &p.data {
            let len = (b.len() as u64).div_ceil(3).saturating_mul(4);
            ex.reserve(len.saturating_mul(3))?;
            s.account(ex, len.saturating_mul(2))?;
            props.push((
                "__content".to_string(),
                vec![XdtoData::Value {
                    projection: None,
                    ty: QName::new(crate::xdto::XS, "base64Binary"),
                    lexical: crate::serial::xmlvalue::wrapped_base64(b),
                    value: new_binary_data_arc(b.clone()),
                }],
            ));
        }
        Ok(XdtoData::Object {
            ty: ui_picture(),
            props,
        })
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        let XdtoData::Object { props, .. } = d else {
            return Err(s.lexical_error(ex, "", &ui_picture()));
        };
        let transparent = prop_text(props, "t").is_none_or(|t| t == "true" || t == "1");
        let coord = |name: &str| {
            prop_text(props, name)
                .and_then(|t| t.trim().parse::<i32>().ok())
                .unwrap_or(-1)
        };
        let pixel = (coord("tx"), coord("ty"));
        if prop(props, "gx").is_some() || prop(props, "gy").is_some() {
            return Err(ex.error(not_implemented_member("XDTO (gx, gy)")));
        }
        if prop(props, "url").is_some() {
            return Err(ex.error(not_implemented_member("XDTO (url)")));
        }
        if let Some(r) = prop_text(props, "ref") {
            return library_of_xdto(ex, r, transparent, pixel);
        }
        let bytes = match prop(props, "__content") {
            Some(XdtoData::Value { lexical, value, .. }) => {
                if let Some(b) = binary_data_bytes(value) {
                    ex.reserve(b.len() as u64)?;
                    b.to_vec()
                } else {
                    ex.reserve((lexical.len() as u64).saturating_mul(2))?;
                    let units: Vec<u16> = lexical.encode_utf16().collect();
                    match bsl_lib::b64::base64_value(&units) {
                        Some(b) => b,
                        None => return Err(s.lexical_error(ex, lexical, &ui_picture())),
                    }
                }
            }
            _ => Vec::new(),
        };
        ex.reserve(bytes.len() as u64)?;
        Ok(if bytes.is_empty() {
            new_picture(None, false)
        } else {
            picture_of_parts(PictureParts {
                data: Some(Arc::from(bytes)),
                transparent,
                pixel,
            })
        })
    }

    fn xdto_type(&self) -> QName {
        ui_picture()
    }
}
