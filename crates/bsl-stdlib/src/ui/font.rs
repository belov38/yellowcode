use super::style::{self, item_text};
use super::{
    NS_STYLE, NS_SYS_FONT, NS_UI, SharedOf, WirePart, data_bool, data_decimal, data_text, enum_val,
    prop, prop_text, tenths, to_tenths, types,
};
use crate::bind::{arg_value, msg, to_number};
use crate::collections::{method_name, not_implemented, property_name, property_ru};
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use crate::serial::internal::text::{decode_str, encode_str};
use crate::xdto::{XdtoCodec, XdtoCtx, XdtoData};
use brace::Node;
use bsl_lib::xdto::QName;
use bsl_prim::{CompatMode, Number, Str, boost_hash, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, SharedValue,
    TypeId, Value,
};
use platform_catalog::{TypeIdx, catalog, messages::Lang};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FontKind {
    Absolute,
    Windows,
    Style,
    Auto,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StyleRef {
    name: Option<&'static str>,
    id: Option<i32>,
    item: Option<u32>,
}

const STYLE_FONT_IDS: &[(&str, i32)] = &[
    ("TextFont", -20),
    ("SmallTextFont", -30),
    ("NormalTextFont", -31),
    ("LargeTextFont", -32),
    ("ExtraLargeTextFont", -33),
    ("TitleLevel1", -48),
    ("TitleLevel3", -50),
    ("TitleLevel4", -51),
    ("TitleLevel5", -52),
    ("TextLevel1", -53),
    ("TextLevel2", -54),
    ("TextLevel3", -55),
    ("SubtitleLevel1", -56),
    ("SubtitleLevel2", -57),
    ("TitleLevel2", -59),
];

struct WinFontSpec {
    id: u8,
    en: &'static str,
    ru: &'static str,
    pres_ru: &'static str,
    pres_en: &'static str,
}

const WINDOWS_FONTS: &[WinFontSpec] = &[
    WinFontSpec {
        id: 0,
        en: "DefaultGUIFont",
        ru: "ШрифтДиалоговИМеню",
        pres_ru: "Шрифт диалогов и меню",
        pres_en: "Dialog box and menu font",
    },
    WinFontSpec {
        id: 1,
        en: "OEMFixedFont",
        ru: "OEMШрифтМоноширинный",
        pres_ru: "OEM моноширинный шрифт",
        pres_en: "OEM fixed-width font",
    },
    WinFontSpec {
        id: 2,
        en: "ANSIFixedFont",
        ru: "ANSIШрифтМоноширинный",
        pres_ru: "ANSI моноширинный шрифт",
        pres_en: "ANSI fixed-width font",
    },
    WinFontSpec {
        id: 3,
        en: "ANSIVariableFont",
        ru: "ANSIШрифтПропорциональный",
        pres_ru: "ANSI пропорциональный шрифт",
        pres_en: "ANSI proportional font",
    },
    WinFontSpec {
        id: 4,
        en: "SystemFont",
        ru: "СистемныйШрифт",
        pres_ru: "Системный шрифт",
        pres_en: "System Font",
    },
];

fn win_font_by_id(id: u8) -> Option<&'static WinFontSpec> {
    WINDOWS_FONTS.iter().find(|s| s.id == id)
}

fn win_font_by_name(name: &str) -> Option<&'static WinFontSpec> {
    let folded = fold_name(name);
    WINDOWS_FONTS
        .iter()
        .find(|s| s.en.eq_ignore_ascii_case(name) || fold_name(s.ru) == folded)
}

fn style_font_id(name: &str) -> Option<i32> {
    STYLE_FONT_IDS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, i)| *i)
}

fn style_font_name(id: i32) -> Option<&'static str> {
    STYLE_FONT_IDS
        .iter()
        .find(|(_, i)| *i == id)
        .map(|(n, _)| *n)
}

fn style_of(name: &'static str) -> StyleRef {
    StyleRef {
        name: Some(name),
        id: style_font_id(name),
        item: None,
    }
}

fn normal_text_font() -> StyleRef {
    style_of("NormalTextFont")
}

const BIT_NAME: u16 = 0x001;
const BIT_SIZE: u16 = 0x002;
const BIT_BOLD: u16 = 0x004;
const BIT_ITALIC: u16 = 0x008;
const BIT_UNDERLINE: u16 = 0x010;
const BIT_STRIKE: u16 = 0x020;
const BIT_CHARSET: u16 = 0x040;
const BIT_ESCAPEMENT: u16 = 0x080;
const BIT_LINE_HEIGHT: u16 = 0x100;
const BIT_SCALE: u16 = 0x200;

fn mul_div(a: i64, num: i64, den: i64) -> i64 {
    if den == 0 {
        return -1;
    }
    let prod = i128::from(a) * i128::from(num);
    let d = i128::from(den);
    let half = d.abs() / 2;
    let adjusted = if (prod >= 0) == (d > 0) {
        prod + half
    } else {
        prod - half
    };
    (adjusted / d).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

fn truncate_face(s: &str) -> String {
    let mut out = String::new();
    let mut units = 0usize;
    for ch in s.chars() {
        let len = ch.len_utf16();
        if units + len > 31 {
            break;
        }
        out.push(ch);
        units += len;
    }
    out
}

#[derive(Clone, Debug)]
pub(crate) struct FontData {
    kind: FontKind,
    style: Option<StyleRef>,
    windows: Option<u8>,
    face: Option<String>,
    size: Option<i64>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    scale: i64,
    scale_override: bool,
}

#[derive(PartialEq)]
struct Effective {
    kind: FontKind,
    style: Option<StyleRef>,
    windows: Option<u8>,
    face: Option<String>,
    size: Option<i64>,
    flags: [Option<bool>; 4],
    scale: i64,
    scale_override: bool,
}

impl FontData {
    fn auto() -> FontData {
        FontData {
            kind: FontKind::Auto,
            style: None,
            windows: None,
            face: None,
            size: None,
            bold: None,
            italic: None,
            underline: None,
            strike: None,
            scale: 100,
            scale_override: false,
        }
    }

    fn default_gui() -> FontData {
        FontData {
            kind: FontKind::Windows,
            windows: Some(0),
            ..FontData::auto()
        }
    }

    fn style_normal() -> FontData {
        FontData {
            kind: FontKind::Style,
            style: Some(normal_text_font()),
            ..FontData::auto()
        }
    }

    fn effective(&self) -> Effective {
        let flags = [self.bold, self.italic, self.underline, self.strike];
        if self.kind == FontKind::Absolute {
            Effective {
                kind: self.kind,
                style: None,
                windows: None,
                face: Some(self.face.clone().unwrap_or_default()),
                size: Some(self.size.unwrap_or(0)),
                flags: flags.map(|f| Some(f.unwrap_or(false))),
                scale: self.scale,
                scale_override: false,
            }
        } else {
            Effective {
                kind: self.kind,
                style: if self.kind == FontKind::Style {
                    self.style.clone()
                } else {
                    None
                },
                windows: if self.kind == FontKind::Windows {
                    self.windows
                } else {
                    None
                },
                face: self.face.clone(),
                size: self.size,
                flags,
                scale: self.scale,
                scale_override: self.scale_override,
            }
        }
    }

    fn mask(&self) -> u16 {
        let bit = |c: bool, b: u16| if c { b } else { 0 };
        bit(self.face.is_some(), BIT_NAME)
            | bit(self.size.is_some(), BIT_SIZE)
            | bit(self.bold.is_some(), BIT_BOLD)
            | bit(self.italic.is_some(), BIT_ITALIC)
            | bit(self.underline.is_some(), BIT_UNDERLINE)
            | bit(self.strike.is_some(), BIT_STRIKE)
            | bit(self.scale_override, BIT_SCALE)
    }

    fn kind_name(&self) -> &'static str {
        match self.kind {
            FontKind::Absolute => "Absolute",
            FontKind::Windows => "WindowsFont",
            FontKind::Style => "StyleItem",
            FontKind::Auto => "AutoFont",
        }
    }
}

pub(crate) struct Font {
    pub(crate) data: FontData,
}

pub(crate) fn new_font(data: FontData) -> Value {
    Value::Object(Rc::new(Font { data }))
}

fn font_of(v: &Value) -> Option<&Font> {
    v.as_object()?.as_any().downcast_ref::<Font>()
}

pub(super) fn comparison_resources(value: &Value) -> Option<(u64, u64)> {
    let data = font_data(value)?;
    let len = data.face.as_ref().map_or(0, String::len) as u64;
    Some((len / 64 + 1, len.saturating_mul(2).saturating_add(128)))
}

pub(super) fn presentation_input_len(value: &Value) -> Option<u64> {
    let data = font_data(value)?;
    Some(if data.kind == FontKind::Absolute || data.face.is_some() {
        (data.face.as_ref().map_or(0, String::len) as u64).saturating_add(512)
    } else {
        0
    })
}

pub(crate) fn font_data(v: &Value) -> Option<&FontData> {
    font_of(v).map(|f| &f.data)
}

impl FontData {
    pub(crate) fn formatted_tags(&self, ex: &Execution) -> Option<Vec<String>> {
        let mut tags = Vec::new();
        if self.kind == FontKind::Style {
            let st = self.style.as_ref()?;
            let head = match st.item {
                Some(k) => format!("fontstyle 0:{}", style::item_uuid(ex, k)?),
                None => format!("fontstyle {}", st.id?),
            };
            tags.push(head);
        }
        if let Some(face) = self.face.as_deref().filter(|f| !f.is_empty()) {
            tags.push(format!("font {face}"));
        }
        if let Some(s) = self.size {
            let h = if s > 10 { s / 10 } else { s };
            if h != 0 {
                tags.push(format!("fontsize {h}"));
            }
        }
        if self.bold == Some(true) {
            tags.push("b".to_string());
        }
        if self.italic == Some(true) {
            tags.push("i".to_string());
        }
        if self.underline == Some(true) {
            tags.push("u".to_string());
        }
        if self.strike == Some(true) {
            tags.push("s".to_string());
        }
        if self.scale > 0 && self.scale != 100 {
            tags.push(format!("fontsize {}%", self.scale));
        }
        Some(tags)
    }
}

pub(crate) fn style_member(t: TypeIdx, i: usize) -> Option<Value> {
    if i == 0 {
        return None;
    }
    let name = catalog().type_info(t).values.get(i)?.name_en.as_str();
    let mut d = FontData::auto();
    d.kind = FontKind::Style;
    d.style = Some(style_of(name));
    Some(new_font(d))
}

pub(crate) fn windows_member(t: TypeIdx, i: usize) -> Option<Value> {
    let name = catalog().type_info(t).values.get(i)?.name_en.as_str();
    let spec = win_font_by_name(name)?;
    let mut d = FontData::auto();
    d.kind = FontKind::Windows;
    d.windows = Some(spec.id);
    Some(new_font(d))
}

pub(super) fn item_font(k: u32) -> Value {
    let mut d = FontData::auto();
    d.kind = FontKind::Style;
    d.style = Some(StyleRef {
        name: None,
        id: None,
        item: Some(k),
    });
    new_font(d)
}

fn try_get_string(ex: &mut Execution, a: Option<&Arg>) -> CallResult<String> {
    match arg_value(ex, a)? {
        Value::Undefined => Ok(String::new()),
        Value::String(s) => Ok(s.to_string_lossy()),
        v @ (Value::Number(_) | Value::Bool(_) | Value::Date(_)) => {
            Ok(crate::present::present(ex, &v)?.to_string_lossy())
        }
        _ => Ok(String::new()),
    }
}

fn try_get_numeric(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<Number>> {
    match arg_value(ex, a)? {
        Value::Undefined => Ok(None),
        v => Ok(to_number(ex, &v).ok()),
    }
}

fn try_get_bool(ex: &mut Execution, a: Option<&Arg>) -> CallResult<Option<bool>> {
    match arg_value(ex, a)? {
        Value::Undefined => Ok(None),
        v => Ok(bsl_vm::ops::to_bool(ex, &v).ok()),
    }
}

fn compat_gt_8_3_12(compat: CompatMode) -> bool {
    !matches!(compat, CompatMode::Version(8, 3, c) if c <= 12)
}

fn compat_gt_8_3_21(compat: CompatMode) -> bool {
    !matches!(compat, CompatMode::Version(8, 3, c) if c <= 21)
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() > 8 {
        return Err(HostError::key("bsl:IDS_RTE_CTORNOTFOUND").raw().into());
    }
    if args.is_empty() {
        return Ok(new_font(FontData::auto()));
    }
    let compat = ex.env().compat();
    let gt_12 = compat_gt_8_3_12(compat);
    let gt_21 = compat_gt_8_3_21(compat);

    let first = arg_value(ex, args.first())?;
    let (has_base, off, mut d) = match font_of(&first) {
        Some(f) => (true, 1usize, f.data.clone()),
        None => (false, 0usize, FontData::default_gui()),
    };

    if off < args.len() {
        let s = try_get_string(ex, args.get(off))?;
        let has_non_space = s.chars().any(|c| !c.is_whitespace());
        if has_non_space {
            if !has_base {
                d.kind = FontKind::Absolute;
                d.windows = None;
                d.style = None;
            }
            d.face = Some(truncate_face(&s));
        } else if !has_base && gt_12 {
            d = FontData::style_normal();
        }
    }

    let mut size_given = false;
    if off + 1 < args.len()
        && let Some(n) = try_get_numeric(ex, args.get(off + 1))?
    {
        d.size = Some(to_tenths(&n));
        if gt_21 {
            d.scale = 100;
        }
        size_given = true;
    }

    if off + 2 < args.len()
        && let Some(b) = try_get_bool(ex, args.get(off + 2))?
    {
        d.bold = Some(b);
    }
    if off + 3 < args.len()
        && let Some(b) = try_get_bool(ex, args.get(off + 3))?
    {
        d.italic = Some(b);
    }
    if off + 4 < args.len()
        && let Some(b) = try_get_bool(ex, args.get(off + 4))?
    {
        d.underline = Some(b);
    }
    if off + 5 < args.len()
        && let Some(b) = try_get_bool(ex, args.get(off + 5))?
    {
        d.strike = Some(b);
    }

    if off + 6 < args.len() {
        if let Some(n) = try_get_numeric(ex, args.get(off + 6))? {
            let new_scale = n.trunc_to_i64_saturating();
            if size_given {
                d.scale = new_scale;
            } else if d.size.unwrap_or(0) == 0 || gt_21 {
                d.scale = d.scale.saturating_mul(new_scale) / 100;
                d.scale_override = true;
            } else {
                let h = d.size.unwrap_or(0);
                d.size = Some(mul_div(h, d.scale, 100));
                d.scale = new_scale;
            }
        }
    } else if size_given {
        d.scale = 100;
        d.scale_override = false;
    }

    Ok(new_font(d))
}

const BOLD_ALIAS: MemberId = MemberId(10_000);

impl Font {
    fn flag(&self, f: Option<bool>) -> Value {
        match (f, self.data.kind) {
            (Some(b), _) => Value::Bool(b),
            (None, FontKind::Absolute) => Value::Bool(false),
            (None, _) => Value::Undefined,
        }
    }

    fn bold(&self) -> Value {
        self.flag(self.data.bold)
    }
}

impl HostObject for Font {
    fn retained_memory(&self, visit: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        if let Some(face) = &self.data.face {
            visit.bytes(face.capacity() as u64)?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().font)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().font;
        if m == BOLD_ALIAS {
            return Ok(self.bold());
        }
        let d = &self.data;
        match property_name(t, m) {
            Some("Type") => Ok(enum_val(types().font_type, d.kind_name())),
            Some("Name") => Ok(Value::from(d.face.as_deref().unwrap_or(""))),
            Some("Size") => Ok(match (d.size, d.kind) {
                (Some(s), _) => Value::Number(Number::from_u64(s.unsigned_abs() / 10)),
                (None, FontKind::Absolute) => Value::from(0i64),
                (None, _) => Value::from(-1i64),
            }),
            Some("Bold") => Ok(self.bold()),
            Some("Italic") => Ok(self.flag(d.italic)),
            Some("Underline") => Ok(self.flag(d.underline)),
            Some("Strikeout") => Ok(self.flag(d.strike)),
            Some("Scale") => Ok(Value::from(d.scale)),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().font;
        let ru = if m == BOLD_ALIAS {
            "Жирный"
        } else {
            property_ru(t, m)
        };
        match ru {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let t = types().font;
        match (method_name(t, m), self.data.kind) {
            (Some("GetAbsolute"), FontKind::Absolute) => Ok(new_font(self.data.clone())),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = name.to_lowercase();
        (n == "жирный" || n == "bold").then_some(BOLD_ALIAS)
    }

    fn member_kind(&self, m: MemberId) -> Option<bsl_vm::MemberKind> {
        (m == BOLD_ALIAS).then_some(bsl_vm::MemberKind::Property {
            readable: true,
            writable: false,
        })
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let d = &self.data;
        let lang = ex.lang();
        let mut parts: Vec<String> = Vec::new();
        match d.kind {
            FontKind::Absolute => {
                parts.push(d.face.clone().unwrap_or_default());
                parts.push((d.size.unwrap_or(0).unsigned_abs() / 10).to_string());
            }
            FontKind::Windows => {
                let Some(spec) = d.windows.and_then(win_font_by_id) else {
                    return Ok(None);
                };
                parts.push(
                    if lang == Lang::En {
                        spec.pres_en
                    } else {
                        spec.pres_ru
                    }
                    .to_string(),
                );
                if let Some(f) = &d.face {
                    parts.push(f.clone());
                }
                if let Some(s) = d.size {
                    parts.push((s.unsigned_abs() / 10).to_string());
                }
            }
            FontKind::Style => {
                let Some(st) = &d.style else {
                    return Ok(None);
                };
                match item_text(ex, st.name, st.item) {
                    Some(text) => parts.push(text),
                    None => return Ok(None),
                }
                if let Some(f) = &d.face {
                    parts.push(f.clone());
                }
                if let Some(s) = d.size {
                    parts.push((s.unsigned_abs() / 10).to_string());
                }
            }
            FontKind::Auto => {
                parts.push(if lang == Lang::En { "Auto" } else { "Авто" }.to_string());
                if let Some(f) = &d.face {
                    parts.push(f.clone());
                }
                if let Some(s) = d.size {
                    parts.push((s.unsigned_abs() / 10).to_string());
                }
            }
        }
        for (flag, key) in [
            (d.bold, msg::FONT_BOLD),
            (d.italic, msg::FONT_ITALIC),
            (d.underline, msg::FONT_UNDERLINE),
            (d.strike, msg::FONT_STRIKEOUT),
        ] {
            if flag == Some(true) {
                parts.push(
                    platform_catalog::messages::render_key(key, &[], "", lang).unwrap_or_default(),
                );
            }
        }
        if d.scale != 100 {
            parts.push(format!("{}%", d.scale));
        }
        Ok(Some(Str::from(parts.join(", ").as_str())))
    }

    fn boost_hash(&self) -> Option<i32> {
        let e = self.data.effective();
        let u: Vec<u16> = e.face.as_deref().unwrap_or("").encode_utf16().collect();
        Some(boost_hash::string(&u) ^ boost_hash::ordinal(e.scale.unsigned_abs() as u32))
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<Font>()?;
        Some(o.data.effective() == self.data.effective())
    }

    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(SharedOf::new(
            self.data.clone(),
            |d| new_font(d.clone()),
        ))))
    }
}

pub(super) struct FontCodec;

fn unsupported(ex: &mut Execution) -> Exception {
    ex.error(HostError::not_implemented("Шрифт", "Сериализация"))
}

fn font_node_str(s: &str) -> Node {
    let u: Vec<u16> = s.encode_utf16().collect();
    encode_str(&u)
}

fn push_non_absolute_fields(b: &mut Vec<Node>, d: &FontData) {
    let int = Node::int;
    let flag = |v: Option<bool>| int(i64::from(v == Some(true)));
    let weight = |v: Option<bool>| int(if v == Some(true) { 700 } else { 400 });
    if let Some(s) = d.size {
        b.push(int(s));
    }
    if d.bold.is_some() {
        b.push(weight(d.bold));
    }
    if d.italic.is_some() {
        b.push(flag(d.italic));
    }
    if d.underline.is_some() {
        b.push(flag(d.underline));
    }
    if d.strike.is_some() {
        b.push(flag(d.strike));
    }
    if let Some(face) = &d.face {
        b.push(font_node_str(face));
    }
    b.push(int(1));
    b.push(int(d.scale));
}

impl ValueCodec for FontCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(f) = v.as_any().downcast_ref::<Font>() else {
            return Ok(None);
        };
        let d = &f.data;
        let int = Node::int;
        let flag = |b: Option<bool>| int(i64::from(b == Some(true)));
        let weight = |b: Option<bool>| int(if b == Some(true) { 700 } else { 400 });
        let body = match d.kind {
            FontKind::Absolute => vec![
                int(8),
                int(0),
                int(i64::from(d.mask())),
                int(d.size.unwrap_or(0)),
                int(0),
                int(0),
                int(0),
                weight(d.bold),
                flag(d.italic),
                flag(d.underline),
                flag(d.strike),
                int(0),
                int(0),
                int(0),
                int(0),
                int(0),
                font_node_str(d.face.as_deref().unwrap_or("")),
                int(1),
                int(d.scale),
                int(0),
            ],
            FontKind::Windows => {
                let Some(id) = d.windows else {
                    return Err(unsupported(ex));
                };
                let mut b = vec![
                    int(8),
                    int(1),
                    int(i64::from(d.mask())),
                    Node::List(vec![int(i64::from(id))]),
                ];
                push_non_absolute_fields(&mut b, d);
                b
            }
            FontKind::Style => {
                let reference = match d.style.as_ref() {
                    Some(StyleRef { item: Some(k), .. }) => style::item_ref(ex, *k),
                    Some(s) => {
                        s.id.or_else(|| s.name.and_then(style_font_id))
                            .map(|id| vec![int(i64::from(id))])
                    }
                    None => None,
                };
                let Some(reference) = reference else {
                    return Err(unsupported(ex));
                };
                let mut b = vec![
                    int(8),
                    int(2),
                    int(i64::from(d.mask())),
                    Node::List(reference),
                ];
                push_non_absolute_fields(&mut b, d);
                b
            }
            FontKind::Auto => {
                let mut b = vec![int(8), int(3), int(i64::from(d.mask()))];
                push_non_absolute_fields(&mut b, d);
                b
            }
        };
        w.account(ex, 160)?;
        Ok(Some(vec![int(1), Node::List(body), int(0)]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        match read_internal(ex, items) {
            Some(d) => Ok(new_font(d)),
            None => Err(r.format_error(ex)),
        }
    }
}

fn read_non_absolute_fields(b: &[Node], mut at: usize, mask: u16, d: &mut FontData) -> Option<()> {
    let int = |i: usize| b.get(i).and_then(Node::as_i64);
    let has = |bit: u16| mask & bit != 0;
    if has(BIT_SIZE) {
        d.size = Some(int(at)?);
        at += 1;
    }
    if has(BIT_BOLD) {
        d.bold = Some(int(at)? > 400);
        at += 1;
    }
    if has(BIT_ITALIC) {
        d.italic = Some(int(at)? != 0);
        at += 1;
    }
    if has(BIT_UNDERLINE) {
        d.underline = Some(int(at)? != 0);
        at += 1;
    }
    if has(BIT_STRIKE) {
        d.strike = Some(int(at)? != 0);
        at += 1;
    }
    if has(BIT_CHARSET) {
        let _ = int(at)?;
        at += 1;
    }
    if has(BIT_NAME) {
        let u = b.get(at).and_then(decode_str)?;
        d.face = Some(String::from_utf16_lossy(&u));
        at += 1;
    }
    if has(BIT_ESCAPEMENT) {
        let _ = int(at)?;
        at += 1;
    }
    let _ = int(at)?;
    d.scale = int(at + 1)?;
    d.scale_override = has(BIT_SCALE);
    if has(BIT_LINE_HEIGHT) {
        let _ = int(at + 2)?;
    }
    Some(())
}

fn read_internal(ex: &Execution, items: &[Node]) -> Option<FontData> {
    let b = items.iter().find_map(Node::as_list)?;
    let int = |i: usize| b.get(i).and_then(Node::as_i64);
    if int(0)? != 8 {
        return None;
    }
    let kind = int(1)?;
    let mask = u16::try_from(int(2)?).ok()?;
    let has = |bit: u16| mask & bit != 0;
    let mut d = FontData::auto();
    match kind {
        0 => {
            if b.len() < 19 {
                return None;
            }
            d.kind = FontKind::Absolute;
            let flag = |i: usize, bit: u16, on: i64| has(bit).then(|| int(i).map(|v| v == on));
            d.size = has(BIT_SIZE).then(|| int(3)).flatten();
            d.bold = has(BIT_BOLD).then(|| int(7).map(|v| v > 400)).flatten();
            d.italic = flag(8, BIT_ITALIC, 1).flatten();
            d.underline = flag(9, BIT_UNDERLINE, 1).flatten();
            d.strike = flag(10, BIT_STRIKE, 1).flatten();
            d.face = has(BIT_NAME)
                .then(|| b.get(16).and_then(decode_str))
                .flatten()
                .map(|u| String::from_utf16_lossy(&u));
            d.scale = int(18)?;
            d.scale_override = has(BIT_SCALE);
        }
        1 => {
            d.kind = FontKind::Windows;
            let reference = b.get(3).and_then(Node::as_list)?;
            let id = u8::try_from(reference.first().and_then(Node::as_i64)?).ok()?;
            let _ = win_font_by_id(id)?;
            d.windows = Some(id);
            read_non_absolute_fields(b, 4, mask, &mut d)?;
        }
        2 => {
            d.kind = FontKind::Style;
            let reference = b.get(3).and_then(Node::as_list)?;
            let id = i32::try_from(reference.first().and_then(Node::as_i64)?).ok()?;
            d.style = Some(if id == 0 && reference.len() > 1 {
                let uuid = reference.get(1).and_then(Node::text)?;
                StyleRef {
                    name: None,
                    id: None,
                    item: Some(style::item_by_uuid(ex, uuid)?),
                }
            } else {
                StyleRef {
                    name: style_font_name(id),
                    id: Some(id),
                    item: None,
                }
            });
            read_non_absolute_fields(b, 4, mask, &mut d)?;
        }
        3 => {
            d.kind = FontKind::Auto;
            read_non_absolute_fields(b, 3, mask, &mut d)?;
        }
        _ => return None,
    }
    Some(d)
}

fn ui(name: &str) -> QName {
    QName::new(NS_UI, name)
}

impl XdtoCodec for FontCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(f) = v.as_any().downcast_ref::<Font>() else {
            return Err(s.mismatch(ex));
        };
        let item_name = f
            .data
            .style
            .as_ref()
            .and_then(|s| s.item)
            .and_then(|k| style::item_name(ex, k));
        let Some(fields) = fields(&f.data, item_name) else {
            return Err(s.fail(HostError::not_implemented("Шрифт", "Сериализация")));
        };
        let props = fields
            .into_iter()
            .map(|(name, field)| {
                let data = match field {
                    Field::Ref(ns, local) => {
                        data_text(ui("StyleRef"), &QName::new(ns, &local).clark())
                    }
                    Field::Face(t) => data_text(QName::new(crate::xdto::XS, "string"), &t),
                    Field::Number(n) => data_decimal(n),
                    Field::Flag(b) => data_bool(b),
                    Field::Kind(k) => data_text(ui("FontType"), k),
                };
                (name.to_string(), vec![data])
            })
            .collect();
        s.account(ex, 256)?;
        Ok(XdtoData::Object {
            ty: ui("Font"),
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
            return Err(s.lexical_error(ex, "", &ui("Font")));
        };
        if props.is_empty() {
            return Ok(new_font(FontData::auto()));
        }
        let text = |n: &str| prop_text(props, n);
        match font_of_attrs(&text, prop(props, "ref").is_some()) {
            Ok(out) => Ok(new_font(out)),
            Err((lexical, local)) => Err(s.lexical_error(ex, &lexical, &ui(local))),
        }
    }

    fn xdto_type(&self) -> QName {
        ui("Font")
    }
}

fn font_of_attrs<'a>(
    text: &dyn Fn(&str) -> Option<&'a str>,
    has_ref: bool,
) -> Result<FontData, (String, &'static str)> {
    let flag = |n: &str| text(n).map(|t| t == "true" || t == "1");
    let mut out = FontData::auto();
    out.kind = FontKind::Absolute;

    if let Some(r) = text("ref") {
        let parsed = r.strip_prefix('{').and_then(|x| x.split_once('}'));
        match parsed {
            Some((NS_STYLE, local)) => {
                let name = catalog()
                    .type_info(types().style_fonts)
                    .values
                    .iter()
                    .map(|v| v.name_en.as_str())
                    .find(|n| *n == local);
                match name {
                    Some(n) => {
                        out.kind = FontKind::Style;
                        out.style = Some(style_of(n));
                    }
                    None => return Err((r.to_string(), "StyleRef")),
                }
            }
            Some((NS_SYS_FONT, local)) => match win_font_by_name(local) {
                Some(spec) => {
                    out.kind = FontKind::Windows;
                    out.windows = Some(spec.id);
                }
                None => return Err((r.to_string(), "StyleRef")),
            },
            _ => return Err((r.to_string(), "StyleRef")),
        }
    }

    if let Some(kind) = text("kind") {
        out.kind = match kind {
            "Absolute" => FontKind::Absolute,
            "WindowsFont" => FontKind::Windows,
            "StyleItem" => FontKind::Style,
            "AutoFont" => FontKind::Auto,
            other => return Err((other.to_string(), "FontType")),
        };
    }
    if out.kind == FontKind::Style && out.style.is_none() {
        return Err((text("ref").unwrap_or("").to_string(), "StyleRef"));
    }
    if out.kind == FontKind::Windows && out.windows.is_none() {
        if !has_ref {
            out.windows = Some(0);
        } else {
            return Err((text("ref").unwrap_or("").to_string(), "StyleRef"));
        }
    }

    out.face = text("faceName").map(str::to_string);
    for (slot, name) in [
        (&mut out.bold, "bold"),
        (&mut out.italic, "italic"),
        (&mut out.underline, "underline"),
        (&mut out.strike, "strikeout"),
    ] {
        *slot = flag(name);
    }
    if let Some(h) = text("height") {
        match Number::parse(h) {
            Some(n) => out.size = Some(to_tenths(&n)),
            None => return Err((h.to_string(), "Font")),
        }
    }
    if let Some(sc) = text("scale") {
        match Number::parse(sc) {
            Some(n) => {
                out.scale = n.trunc_to_i64_saturating();
                out.scale_override = true;
            }
            None => return Err((sc.to_string(), "Font")),
        }
    }
    Ok(out)
}

pub(crate) fn font_of_wire(attrs: &[(&str, &str)]) -> Option<Value> {
    if attrs.is_empty() {
        return Some(new_font(FontData::auto()));
    }
    let text = |n: &str| attrs.iter().find(|(k, _)| *k == n).map(|(_, v)| *v);
    font_of_attrs(&text, text("ref").is_some())
        .ok()
        .map(new_font)
}

enum Field {
    Ref(&'static str, std::borrow::Cow<'static, str>),
    Face(String),
    Number(Number),
    Flag(bool),
    Kind(&'static str),
}

fn xdto_height(h: i64) -> Number {
    if h <= 0 {
        Number::from_i64(-mul_div(h, 72, 96))
    } else {
        tenths(h)
    }
}

fn fields(d: &FontData, item_name: Option<String>) -> Option<Vec<(&'static str, Field)>> {
    let mut out = Vec::new();
    let abs = d.kind == FontKind::Absolute;
    match d.kind {
        FontKind::Windows => {
            let spec = win_font_by_id(d.windows?)?;
            out.push(("ref", Field::Ref(NS_SYS_FONT, spec.en.into())));
        }
        FontKind::Style => {
            let style = d.style.as_ref()?;
            let name = match style.item {
                Some(_) => item_name?.into(),
                None => style
                    .name
                    .or_else(|| style.id.and_then(style_font_name))?
                    .into(),
            };
            out.push(("ref", Field::Ref(NS_STYLE, name)));
        }
        FontKind::Absolute | FontKind::Auto => {}
    }
    if abs || d.face.is_some() {
        out.push(("faceName", Field::Face(d.face.clone().unwrap_or_default())));
    }
    if abs || d.size.is_some() {
        out.push(("height", Field::Number(xdto_height(d.size.unwrap_or(0)))));
    }
    for (name, f) in [
        ("bold", d.bold),
        ("italic", d.italic),
        ("underline", d.underline),
        ("strikeout", d.strike),
    ] {
        if abs || f.is_some() {
            out.push((name, Field::Flag(f == Some(true))));
        }
    }
    out.push(("kind", Field::Kind(d.kind_name())));
    if abs || d.scale_override {
        out.push(("scale", Field::Number(Number::from_i64(d.scale))));
    }
    Some(out)
}

pub(crate) fn wire_attrs(v: &Value) -> Option<Vec<(&'static str, WirePart)>> {
    let fields = fields(font_data(v)?, None)?;
    fields
        .into_iter()
        .map(|(name, field)| {
            let part = match field {
                Field::Ref(ns, std::borrow::Cow::Borrowed(local)) => WirePart::Name(ns, local),
                Field::Ref(_, std::borrow::Cow::Owned(_)) => return None,
                Field::Face(t) => WirePart::Plain(t),
                Field::Number(n) => WirePart::Plain(n.to_string()),
                Field::Flag(b) => WirePart::Plain(b.to_string()),
                Field::Kind(k) => WirePart::Plain(k.to_string()),
            };
            Some((name, part))
        })
        .collect()
}
