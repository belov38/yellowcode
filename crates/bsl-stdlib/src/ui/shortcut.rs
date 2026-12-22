use super::{SharedOf, data_bool, data_text, enum_val, types};
use crate::bind::{arg_value, msg, type_mismatch};
use crate::collections::{ctor_not_implemented, not_implemented, property_name, property_ru};
use crate::enums::as_enum_value;
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use crate::xdto::{XdtoCodec, XdtoCtx, XdtoData};
use brace::Node;
use bsl_lib::xdto::QName;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, SharedValue,
    TypeId, Value,
};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

pub const ALT: u8 = 0x10;
pub const CTRL: u8 = 0x08;
pub const SHIFT: u8 = 0x04;

fn enum_code(name: &str) -> Option<u16> {
    let one = |s: &str, first: char, base: u16| -> Option<u16> {
        let mut c = s.chars();
        let ch = c.next()?;
        (c.next().is_none() && ch >= first)
            .then(|| u16::try_from(u32::from(ch) - u32::from(first)).ok())
            .flatten()
            .map(|d| base + d)
    };
    match name {
        "None" => Some(0),
        "BackSpace" => Some(0x08),
        "Space" => Some(0x20),
        "NumMultiply" => Some(0x6A),
        "NumAdd" => Some(0x6B),
        "NumSubtract" => Some(0x6D),
        "NumDecimal" => Some(0x6E),
        "NumDivide" => Some(0x6F),
        "Break" => Some(0x03),
        _ => {
            if let Some(d) = name.strip_prefix('_') {
                return one(d, '0', 0x30).filter(|c| *c <= 0x39);
            }
            if let Some(d) = name.strip_prefix("Num") {
                return one(d, '0', 0x60).filter(|c| *c <= 0x69);
            }
            if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
                return ((1..=12).contains(&n) && name == format!("F{n}")).then_some(0x6F + n);
            }
            one(name, 'A', 0x41).filter(|c| *c <= 0x5A)
        }
    }
}

fn enum_name(code: u16) -> Option<String> {
    let name = match code {
        0 => "None".to_owned(),
        0x08 => "BackSpace".to_owned(),
        0x20 => "Space".to_owned(),
        0x03 => "Break".to_owned(),
        0x6A => "NumMultiply".to_owned(),
        0x6B => "NumAdd".to_owned(),
        0x6D => "NumSubtract".to_owned(),
        0x6E => "NumDecimal".to_owned(),
        0x6F => "NumDivide".to_owned(),
        0x30..=0x39 => format!("_{}", code - 0x30),
        0x41..=0x5A => char::from(u8::try_from(code).ok()?).to_string(),
        0x60..=0x69 => format!("Num{}", code - 0x60),
        0x70..=0x7B => format!("F{}", code - 0x6F),
        _ => return None,
    };
    Some(name)
}

const XDTO_ONLY: [(u16, &str); 13] = [
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x1B, "Esc"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2D, "Ins"),
    (0x2E, "Del"),
];

pub fn xdto_key_name(code: u16) -> Option<String> {
    if code == 0 {
        return None;
    }
    if let Some((_, n)) = XDTO_ONLY.iter().find(|(c, _)| *c == code) {
        return Some((*n).to_owned());
    }
    enum_name(code)
}

pub fn xdto_key_code(name: &str) -> Option<u16> {
    if let Some((c, _)) = XDTO_ONLY.iter().find(|(_, n)| *n == name) {
        return Some(*c);
    }
    enum_code(name).filter(|c| *c != 0)
}

pub fn shortcut_xml(tag: &str, code: u16, mods: u8) -> String {
    let mut out = format!("<{tag}");
    for (bit, name) in [(ALT, "Alt"), (CTRL, "Ctrl"), (SHIFT, "Shift")] {
        if mods & bit != 0 {
            out.push_str(&format!(" {name}=\"true\""));
        }
    }
    if code == 0 {
        out.push_str("/>");
        return out;
    }
    out.push_str(&format!(
        "><Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"xs:string\">{}</Key></{tag}>",
        xdto_key_name(code).unwrap_or_default()
    ));
    out
}

pub fn parse_text(text: &str) -> Option<(u16, u8)> {
    let mut rest = text;
    let mut mods = 0u8;
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            mods |= CTRL;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            mods |= ALT;
            rest = r;
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            mods |= SHIFT;
            rest = r;
        } else {
            break;
        }
    }
    let code = match rest {
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        k if k.len() == 1 && k.bytes().all(|b| b.is_ascii_digit()) => {
            xdto_key_code(&format!("_{k}"))?
        }
        k if k.starts_with('_') => return None,
        k => xdto_key_code(k)?,
    };
    Some((code, mods))
}

#[derive(Clone)]
pub(crate) struct ShortcutData {
    code: u16,
    mods: u8,
}

pub(crate) struct Shortcut {
    d: ShortcutData,
}

fn new_shortcut(d: ShortcutData) -> Value {
    Value::Object(Rc::new(Shortcut { d }))
}

pub fn parts(v: &Value) -> Option<(u16, u8)> {
    let s = v.as_object()?.as_any().downcast_ref::<Shortcut>()?;
    Some((s.d.code, s.d.mods))
}

pub fn value_of(code: u16, mods: u8) -> Value {
    new_shortcut(ShortcutData {
        code,
        mods: mods & (ALT | CTRL | SHIFT),
    })
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let t = types();
    if args.is_empty() || args.len() > 4 {
        return Err(ctor_not_implemented(t.shortcut).into());
    }
    let v = arg_value(ex, args.first())?;
    let Some(code) = as_enum_value(&v)
        .filter(|e| e.type_idx() == t.key)
        .and_then(|e| enum_code(e.name_en()))
    else {
        return Err(type_mismatch(1).into());
    };
    let mut mods = 0u8;
    for (i, bit) in [ALT, CTRL, SHIFT].into_iter().enumerate() {
        match arg_value(ex, args.get(i + 1))? {
            Value::Undefined => {}
            Value::Bool(b) => {
                if b {
                    mods |= bit;
                }
            }
            _ => return Err(type_mismatch(i + 2).into()),
        }
    }
    Ok(new_shortcut(ShortcutData { code, mods }))
}

impl HostObject for Shortcut {
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().shortcut)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().shortcut;
        match property_name(t, m) {
            Some("Key") => match enum_name(self.d.code) {
                Some(n) => Ok(enum_val(types().key, &n)),
                None => Err(HostError::not_implemented(
                    "СочетаниеКлавиш",
                    "Клавиша вне перечисления",
                )
                .into()),
            },
            Some("Alt") => Ok(Value::Bool(self.d.mods & ALT != 0)),
            Some("Ctrl") => Ok(Value::Bool(self.d.mods & CTRL != 0)),
            Some("Shift") => Ok(Value::Bool(self.d.mods & SHIFT != 0)),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().shortcut;
        match property_ru(t, m) {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(types().shortcut, m).into())
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        let info = platform_catalog::catalog().type_info(types().shortcut);
        Ok(Some(bsl_prim::Str::from(match ex.lang() {
            bsl_vm::Lang::Ru => info.name_ru.as_str(),
            bsl_vm::Lang::En => info.name_en.as_str(),
        })))
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<Shortcut>()?;
        Some(o.d.code == self.d.code && o.d.mods == self.d.mods)
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(bsl_prim::boost_hash::ordinal(
            u32::from(self.d.mods) * 5 + u32::from(self.d.code),
        ))
    }

    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(SharedOf::new(
            self.d.clone(),
            |d| new_shortcut(d.clone()),
        ))))
    }
}

pub(super) struct ShortcutCodec;

impl ValueCodec for ShortcutCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(s) = v.as_any().downcast_ref::<Shortcut>() else {
            return Ok(None);
        };
        w.account(ex, 32)?;
        Ok(Some(vec![
            Node::int(1),
            Node::List(vec![
                Node::int(0),
                Node::int(i64::from(s.d.code)),
                Node::int(i64::from(s.d.mods)),
            ]),
        ]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let read = || -> Option<ShortcutData> {
            items.first()?.as_i64()?;
            let b = items.get(1)?.as_list()?;
            Some(ShortcutData {
                code: u16::try_from(b.get(1)?.as_i64()?).ok()?,
                mods: u8::try_from(b.get(2)?.as_i64()?).ok()?,
            })
        };
        match read() {
            Some(d) => Ok(new_shortcut(d)),
            None => Err(r.format_error(ex)),
        }
    }
}

fn ui(name: &str) -> QName {
    QName::new(super::NS_UI, name)
}

impl XdtoCodec for ShortcutCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(sc) = v.as_any().downcast_ref::<Shortcut>() else {
            return Err(s.mismatch(ex));
        };
        s.account(ex, 96)?;
        let mut props = Vec::new();
        for (bit, name) in [(ALT, "Alt"), (CTRL, "Ctrl"), (SHIFT, "Shift")] {
            if sc.d.mods & bit != 0 {
                props.push((name.to_owned(), vec![data_bool(true)]));
            }
        }
        if sc.d.code != 0 {
            let name = xdto_key_name(sc.d.code).unwrap_or_default();
            props.push((
                "Key".to_owned(),
                vec![data_text(QName::new(crate::xdto::XS, "string"), &name)],
            ));
        }
        Ok(XdtoData::Object {
            ty: ui("ShortCutType"),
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
            return Err(s.lexical_error(ex, "", &ui("ShortCutType")));
        };
        let mut data = ShortcutData { code: 0, mods: 0 };
        for (name, values) in props {
            let lexical = match values.first() {
                Some(XdtoData::Value { lexical, .. }) => lexical.as_str(),
                _ => return Err(s.lexical_error(ex, "", &ui("ShortCutType"))),
            };
            let bit = match name.as_str() {
                "Alt" => Some(ALT),
                "Ctrl" => Some(CTRL),
                "Shift" => Some(SHIFT),
                _ => None,
            };
            match (bit, name.as_str()) {
                (Some(b), _) if matches!(lexical, "true" | "false" | "1" | "0") => data.mods |= b,
                (None, "Key") => match xdto_key_code(lexical) {
                    Some(c) => data.code = c,
                    None => return Err(s.lexical_error(ex, lexical, &ui("ShortCutType"))),
                },
                _ => return Err(s.lexical_error(ex, lexical, &ui("ShortCutType"))),
            }
        }
        Ok(new_shortcut(data))
    }

    fn xdto_type(&self) -> QName {
        ui("ShortCutType")
    }
}
