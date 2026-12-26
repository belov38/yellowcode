use super::style::{self, item_text, web_text};
use super::{
    NS_PALETTE, NS_STYLE, NS_UI, NS_WEB, NS_WIN, SharedOf, WirePart, data_text, enum_presentation,
    enum_val, types,
};
use crate::bind::{arg_number, msg, value_mismatch};
use crate::collections::{
    ctor_not_implemented, method_name, not_implemented, property_name, property_ru,
};
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use crate::xdto::{XdtoCodec, XdtoCtx, XdtoData};
use brace::Node;
use bsl_lib::xdto::QName;
use bsl_prim::{Str, boost_hash, fold_name};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, SharedValue,
    TypeId, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ColorKind {
    Abs(u8, u8, u8),
    Web(&'static str),
    Style {
        name: Option<&'static str>,
        id: Option<i32>,
    },
    Item(u32),
    Palette(u8),
    Windows(i32),
    Auto,
}

pub(crate) struct Color {
    pub(crate) kind: ColorKind,
}

const PALETTE_IDS: &[(&str, u8)] = &[
    ("FirstBrand", 0),
    ("SecondBrand", 1),
    ("Red", 2),
    ("Orange", 3),
    ("Yellow", 4),
    ("Green", 5),
    ("LightBlue", 6),
    ("Blue", 7),
    ("Violet", 8),
    ("Purple", 9),
    ("Pink", 10),
    ("Gray", 15),
];

const WIN_COLORS: &[(i32, &str, &str, &str)] = &[
    (0, "ScrollBar", "Полоса прокрутки", "Scrollbar"),
    (1, "Desktop", "Рабочий стол", "Desktop"),
    (
        2,
        "ActiveTitleBar",
        "Заголовок активного окна",
        "Active window title",
    ),
    (
        3,
        "InactiveTitleBar",
        "Заголовок неактивного окна",
        "Inactive window title",
    ),
    (4, "MenuBar", "Строка меню", "Menu bar"),
    (5, "WindowBackground", "Фон окна", "Window background"),
    (
        6,
        "WindowFrame",
        "Граница активного окна",
        "Active window border",
    ),
    (7, "MenuItemText", "Текст пункта меню", "Menu item text"),
    (8, "WindowText", "Текст окна", "Window text"),
    (
        9,
        "ActiveTitleBarText",
        "Текст заголовка активного окна",
        "Active window title text",
    ),
    (
        10,
        "ActiveBorder",
        "Граница активного окна",
        "Active window border",
    ),
    (
        11,
        "InactiveBorder",
        "Граница неактивного окна",
        "Inactive window border",
    ),
    (
        12,
        "ApplicationWorkspace",
        "Рабочая область приложения",
        "Application workspace",
    ),
    (13, "Highlight", "Подсвеченный", "Highlighted"),
    (
        14,
        "HighlightText",
        "Текст подсвеченный",
        "Highlighted text",
    ),
    (15, "ButtonFace", "Кнопка", "Button"),
    (16, "ButtonShadow", "Тень кнопки", "Button shadow"),
    (17, "DisabledText", "Текст недоступный", "Disabled text"),
    (18, "ButtonText", "Текст кнопки", "Button text"),
    (
        19,
        "InactiveTitleBarText",
        "Текст заголовка неактивного окна",
        "Inactive window title text",
    ),
    (
        20,
        "ButtonHighlight",
        "Кнопка подсвеченная",
        "Highlighted button",
    ),
    (
        21,
        "ButtonDarkShadow",
        "Тень кнопки темная",
        "Dark button shadow",
    ),
    (
        22,
        "ButtonLightShadow",
        "Тень кнопки светлая",
        "Light button shadow",
    ),
    (23, "ToolTipText", "Текст подсказки", "Tooltip text"),
    (24, "ToolTip", "Подсказка", "Tooltip"),
    (26, "HotLight", "Hotlight", "Hotlight"),
    (
        27,
        "GradientActiveCaption",
        "Заголовок активного окна (градиент)",
        "Active window title (gradient)",
    ),
    (
        28,
        "GradientInactiveCaption",
        "Заголовок неактивного окна (градиент)",
        "Inactive window title (gradient)",
    ),
    (
        -1,
        "MiddleGradientActiveCaption",
        "Заголовок активного окна (градиент средний)",
        "Active window title (medium gradient)",
    ),
    (
        -2,
        "MiddleGradientInactiveCaption",
        "Заголовок неактивного окна (градиент средний)",
        "Inactive window title (medium gradient)",
    ),
];

fn win_color(id: i32) -> Option<&'static (i32, &'static str, &'static str, &'static str)> {
    WIN_COLORS.iter().find(|(i, ..)| *i == id)
}

fn palette_id(name: &str) -> Option<u8> {
    PALETTE_IDS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, i)| *i)
}

const STYLE_COLOR_IDS: &[(&str, i32)] = &[
    ("FormBackColor", -1),
    ("FormTextColor", -3),
    ("ButtonBackColor", -7),
    ("FieldBackColor", -10),
    ("FieldTextColor", -11),
    ("FieldAlternativeBackColor", -13),
    ("FieldSelectionBackColor", -14),
    ("FieldSelectedTextColor", -15),
    ("SpecialTextColor", -16),
    ("NegativeTextColor", -17),
    ("ButtonTextColor", -21),
    ("BorderColor", -22),
    ("ToolTipBackColor", -23),
    ("ToolTipTextColor", -24),
    ("ReportHeaderBackColor", -25),
    ("ReportGroup1BackColor", -26),
    ("ReportGroup2BackColor", -27),
    ("ReportLineColor", -28),
    ("ButtonBorderColor", -34),
    ("TableHeaderBackColor", -35),
    ("TableHeaderTextColor", -36),
    ("TableFooterBackColor", -37),
    ("TableFooterTextColor", -38),
    ("NavigationColor", -42),
    ("AuxiliaryNavigationColor", -43),
    ("ActivityColor", -44),
    ("AccentColor", -46),
    ("ImportantColor", -47),
];

const WEB_HEX: &[(&str, u32)] = &[
    ("AliceBlue", 0xf0f8ff),
    ("AntiqueWhite", 0xfaebd7),
    ("Aqua", 0x00ffff),
    ("Aquamarine", 0x7fffd4),
    ("Azure", 0xf0ffff),
    ("Beige", 0xf5f5dc),
    ("Bisque", 0xffe4c4),
    ("Black", 0x000000),
    ("BlanchedAlmond", 0xffebcd),
    ("Blue", 0x0000ff),
    ("BlueViolet", 0x8a2be2),
    ("Brown", 0xa52a2a),
    ("BurlyWood", 0xdeb887),
    ("CadetBlue", 0x5f9ea0),
    ("Chartreuse", 0x7fff00),
    ("Chocolate", 0xd2691e),
    ("Coral", 0xff7f50),
    ("CornFlowerBlue", 0x6495ed),
    ("CornSilk", 0xfff8dc),
    ("Cream", 0xfffbf0),
    ("Crimson", 0xdc143c),
    ("Cyan", 0x00ffff),
    ("DarkBlue", 0x00008b),
    ("DarkCyan", 0x008b8b),
    ("DarkGoldenRod", 0xb8860b),
    ("DarkGray", 0xa9a9a9),
    ("DarkGreen", 0x006400),
    ("DarkKhaki", 0xbdb76b),
    ("DarkMagenta", 0x8b008b),
    ("DarkOliveGreen", 0x556b2f),
    ("DarkOrange", 0xff8c00),
    ("DarkOrchid", 0x9932cc),
    ("DarkRed", 0x8b0000),
    ("DarkSalmon", 0xe9967a),
    ("DarkSeaGreen", 0x8fbc8b),
    ("DarkSlateBlue", 0x483d8b),
    ("DarkSlateGray", 0x2f4f4f),
    ("DarkTurquoise", 0x00ced1),
    ("DarkViolet", 0x9400d3),
    ("DeepPink", 0xff1493),
    ("DeepSkyBlue", 0x00bfff),
    ("DimGray", 0x696969),
    ("DodgerBlue", 0x1e90ff),
    ("FireBrick", 0xb22222),
    ("FloralWhite", 0xfffaf0),
    ("ForestGreen", 0x228b22),
    ("Fuchsia", 0xff00ff),
    ("Gainsboro", 0xdcdcdc),
    ("GhostWhite", 0xf8f8ff),
    ("Gold", 0xffd700),
    ("Goldenrod", 0xdaa520),
    ("Gray", 0x808080),
    ("Green", 0x008000),
    ("GreenYellow", 0xadff2f),
    ("HoneyDew", 0xf0fff0),
    ("HotPink", 0xff69b4),
    ("IndianRed", 0xcd5c5c),
    ("Indigo", 0x4b0082),
    ("Ivory", 0xfffff0),
    ("Khaki", 0xf0e68c),
    ("Lavender", 0xe6e6fa),
    ("LavenderBlush", 0xfff0f5),
    ("LawnGreen", 0x7cfc00),
    ("LemonChiffon", 0xfffacd),
    ("LightBlue", 0xa6caf0),
    ("LightCoral", 0xf08080),
    ("LightCyan", 0xe0ffff),
    ("LightGoldenRod", 0xffec8b),
    ("LightGoldenRodYellow", 0xfafad2),
    ("LightGray", 0xc0c0c0),
    ("LightGreen", 0x90ee90),
    ("LightPink", 0xffb6c1),
    ("LightSalmon", 0xffa07a),
    ("LightSeaGreen", 0x20b2aa),
    ("LightSkyBlue", 0x87cefa),
    ("LightSlateBlue", 0x8470ff),
    ("LightSlateGray", 0x778899),
    ("LightSteelBlue", 0xb0c4de),
    ("LightYellow", 0xffffe0),
    ("Lime", 0x00ff00),
    ("LimeGreen", 0x32cd32),
    ("Linen", 0xfaf0e6),
    ("Magenta", 0xff00ff),
    ("Maroon", 0x800000),
    ("MediumAquaMarine", 0x66cdaa),
    ("MediumBlue", 0x0000cd),
    ("MediumGray", 0xa0a0a4),
    ("MediumGreen", 0xc0dcc0),
    ("MediumOrchid", 0xba55d3),
    ("MediumPurple", 0x9370db),
    ("MediumSeaGreen", 0x3cb371),
    ("MediumSlateBlue", 0x7b68ee),
    ("MediumSpringGreen", 0x00fa9a),
    ("MediumTurquoise", 0x48d1cc),
    ("MediumVioletRed", 0xc71585),
    ("MidnightBlue", 0x191970),
    ("MintCream", 0xf5fffa),
    ("MistyRose", 0xffe4e1),
    ("Moccasin", 0xffe4b5),
    ("NavajoWhite", 0xffdead),
    ("Navy", 0x000080),
    ("OldLace", 0xfdf5e6),
    ("Olive", 0x808000),
    ("Olivedrab", 0x6b8e23),
    ("Orange", 0xffa500),
    ("OrangeRed", 0xff4500),
    ("Orchid", 0xda70d6),
    ("PaleGoldenrod", 0xeee8aa),
    ("PaleGreen", 0x98fb98),
    ("PaleTurquoise", 0xafeeee),
    ("PaleVioletRed", 0xdb7093),
    ("PapayaWhip", 0xffefd5),
    ("PeachPuff", 0xffdab9),
    ("Peru", 0xcd853f),
    ("Pink", 0xffc0cb),
    ("Plum", 0xdda0dd),
    ("PowderBlue", 0xb0e0e6),
    ("Purple", 0x800080),
    ("Red", 0xff0000),
    ("RosyBrown", 0xbc8f8f),
    ("RoyalBlue", 0x4169e1),
    ("SaddleBrown", 0x8b4513),
    ("Salmon", 0xfa8072),
    ("SandyBrown", 0xf4a460),
    ("SeaShell", 0xfff5ee),
    ("Seagreen", 0x2e8b57),
    ("Sienna", 0xa0522d),
    ("Silver", 0xc0c0c0),
    ("SkyBlue", 0x87ceeb),
    ("SlateBlue", 0x6a5acd),
    ("SlateGray", 0x708090),
    ("Snow", 0xfffafa),
    ("SpringGreen", 0x00ff7f),
    ("SteelBlue", 0x4682b4),
    ("Tan", 0xd2b48c),
    ("Teal", 0x008080),
    ("Thistle", 0xd8bfd8),
    ("Tomato", 0xff6347),
    ("Turquoise", 0x40e0d0),
    ("Violet", 0xee82ee),
    ("VioletRed", 0xd02090),
    ("Wheat", 0xf5deb3),
    ("White", 0xffffff),
    ("WhiteSmoke", 0xf5f5f5),
    ("Yellow", 0xffff00),
    ("YellowGreen", 0x9acd32),
];

pub(crate) fn style_color_id(name: &str) -> Option<i32> {
    STYLE_COLOR_IDS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, i)| *i)
}

fn style_color_name(id: i32) -> Option<&'static str> {
    STYLE_COLOR_IDS
        .iter()
        .find(|(_, i)| *i == id)
        .map(|(n, _)| *n)
}

fn names_of(t: platform_catalog::TypeIdx) -> &'static [platform_catalog::EnumValueInfo] {
    &catalog().type_info(t).values
}

fn web_table() -> &'static (Vec<&'static str>, HashMap<&'static str, usize>) {
    static T: OnceLock<(Vec<&'static str>, HashMap<&'static str, usize>)> = OnceLock::new();
    T.get_or_init(|| {
        let mut names: Vec<&'static str> = names_of(types().web_colors)
            .iter()
            .map(|v| v.name_en.as_str())
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        let gray = names.iter().position(|n| *n == "LightGray");
        let green = names.iter().position(|n| *n == "LightGreen");
        if let (Some(a), Some(b)) = (gray, green)
            && b == a + 1
        {
            names.swap(a, b);
        }
        let index = names.iter().enumerate().map(|(i, n)| (*n, i + 1)).collect();
        (names, index)
    })
}

pub(crate) fn web_hex(name: &str) -> Option<u32> {
    WEB_HEX.iter().find(|(n, _)| *n == name).map(|(_, h)| *h)
}

fn web_index(name: &str) -> Option<usize> {
    web_table().1.get(name).copied()
}

fn web_name(index: usize) -> Option<&'static str> {
    web_table().0.get(index.checked_sub(1)?).copied()
}

fn builtin_style_color(name: &str) -> Option<&'static str> {
    let folded = fold_name(name);
    names_of(types().style_colors)
        .iter()
        .find(|v| fold_name(&v.name_en) == folded || fold_name(&v.name_ru) == folded)
        .map(|v| v.name_en.as_str())
}

fn static_name(t: platform_catalog::TypeIdx, name: &str) -> Option<&'static str> {
    names_of(t)
        .iter()
        .map(|v| v.name_en.as_str())
        .find(|n| *n == name)
}

fn lexical_kind(ex: &mut Execution, t: &str) -> Option<ColorKind> {
    if let Some(hex) = t.strip_prefix('#')
        && hex.len() == 6
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        let n = u32::from_str_radix(hex, 16).unwrap_or(0);
        Some(ColorKind::Abs((n >> 16) as u8, (n >> 8) as u8, n as u8))
    } else if t == "auto" {
        Some(ColorKind::Auto)
    } else if let Some((ns, local)) = t.strip_prefix('{').and_then(|r| r.split_once('}')) {
        match ns {
            NS_WEB => static_name(types().web_colors, local).map(ColorKind::Web),
            NS_WIN => WIN_COLORS
                .iter()
                .find(|(_, en, ..)| en.eq_ignore_ascii_case(local))
                .map(|(id, ..)| ColorKind::Windows(*id)),
            NS_STYLE => {
                if let Some(item) = style::item_by_name(ex, style::StyleItemKind::Color, local) {
                    Some(ColorKind::Item(item))
                } else if style::item_by_name(ex, style::StyleItemKind::Font, local).is_some() {
                    None
                } else {
                    builtin_style_color(local).map(|n| ColorKind::Style {
                        name: Some(n),
                        id: style_color_id(n),
                    })
                }
            }
            _ => None,
        }
    } else {
        None
    }
}

pub fn color_of_lexical(ex: &mut Execution, text: &str) -> Option<Value> {
    lexical_kind(ex, text.trim()).map(new_color)
}

pub(crate) fn new_color(kind: ColorKind) -> Value {
    Value::Object(Rc::new(Color { kind }))
}

pub(crate) fn web_member(t: platform_catalog::TypeIdx, i: usize) -> Option<Value> {
    let name = names_of(t).get(i)?.name_en.as_str();
    Some(new_color(ColorKind::Web(name)))
}

pub(crate) fn style_member(t: platform_catalog::TypeIdx, i: usize) -> Option<Value> {
    if i == 0 {
        return None;
    }
    let name = names_of(t).get(i)?.name_en.as_str();
    Some(new_color(ColorKind::Style {
        name: Some(name),
        id: style_color_id(name),
    }))
}

pub(crate) fn palette_member(t: platform_catalog::TypeIdx, i: usize) -> Option<Value> {
    let name = names_of(t).get(i)?.name_en.as_str();
    palette_id(name).map(|id| new_color(ColorKind::Palette(id)))
}

pub(crate) fn windows_member(t: platform_catalog::TypeIdx, i: usize) -> Option<Value> {
    let name = names_of(t).get(i)?.name_en.as_str();
    WIN_COLORS
        .iter()
        .find(|(_, en, ..)| en.eq_ignore_ascii_case(name))
        .map(|(id, ..)| new_color(ColorKind::Windows(*id)))
}

pub(super) fn item_color(k: u32) -> Value {
    new_color(ColorKind::Item(k))
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    match args.len() {
        0 => Ok(new_color(ColorKind::Auto)),
        3 => {
            let mut c = [0u8; 3];
            for (i, slot) in c.iter_mut().enumerate() {
                let n = arg_number(ex, args.get(i), i + 1)?;
                let v = n.to_i64().filter(|v| (0..=255).contains(v));
                *slot = match v {
                    Some(v) => v as u8,
                    None => return Err(value_mismatch(i + 1).into()),
                };
            }
            Ok(new_color(ColorKind::Abs(c[0], c[1], c[2])))
        }
        _ => Err(ctor_not_implemented(types().color).into()),
    }
}

impl Color {
    fn component(&self, i: usize) -> i64 {
        match self.kind {
            ColorKind::Abs(r, g, b) => i64::from([r, g, b][i]),
            _ => -1,
        }
    }

    fn kind_name(&self) -> &'static str {
        match self.kind {
            ColorKind::Abs(..) => "Absolute",
            ColorKind::Web(_) => "WebColor",
            ColorKind::Style { .. } | ColorKind::Item(_) => "StyleItem",
            ColorKind::Palette(_) => "PaletteColor",
            ColorKind::Windows(_) => "WindowsColor",
            ColorKind::Auto => "AutoColor",
        }
    }
}

impl HostObject for Color {
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<bool, Exception> {
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(types().color)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let t = types().color;
        match property_name(t, m) {
            Some("Type") => Ok(enum_val(types().color_type, self.kind_name())),
            Some("R") => Ok(Value::from(self.component(0))),
            Some("G") => Ok(Value::from(self.component(1))),
            Some("B") => Ok(Value::from(self.component(2))),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let t = types().color;
        match property_ru(t, m) {
            "" => Err(not_implemented(t, m).into()),
            ru => Err(HostError::key(msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
        }
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        let t = types().color;
        match (method_name(t, m), &self.kind) {
            (Some("GetAbsolute"), ColorKind::Abs(..)) => Ok(new_color(self.kind.clone())),
            _ => Err(not_implemented(t, m).into()),
        }
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let text = |s: String| Str::from(s.as_str());
        Ok(match &self.kind {
            ColorKind::Abs(r, g, b) => Some(Str::from(format!("{r}, {g}, {b}").as_str())),
            ColorKind::Web(n) | ColorKind::Style { name: Some(n), .. } => {
                let (t, own) = if matches!(self.kind, ColorKind::Web(_)) {
                    (types().web_colors, web_text(ex, n))
                } else {
                    (types().style_colors, item_text(ex, Some(n), None).map(text))
                };
                own.or_else(|| {
                    names_of(t)
                        .iter()
                        .find(|v| v.name_en == *n)
                        .map(|v| Str::from(v.name_ru.as_str()))
                })
            }
            ColorKind::Palette(id) => types().palette_colors.and_then(|t| {
                let lang = ex.lang();
                let (name, _) = PALETTE_IDS.iter().find(|(_, i)| i == id)?;
                names_of(t)
                    .iter()
                    .find(|v| v.name_en == *name)
                    .and_then(|v| enum_presentation(t, &v.name_ru, &v.name_en, lang))
            }),
            ColorKind::Item(k) => item_text(ex, None, Some(*k)).map(text),
            ColorKind::Windows(id) => win_color(*id).map(|(_, _, ru, en)| {
                Str::from(if ex.lang() == platform_catalog::messages::Lang::En {
                    *en
                } else {
                    *ru
                })
            }),
            ColorKind::Auto => Some(Str::from(
                if ex.lang() == platform_catalog::messages::Lang::En {
                    "Auto"
                } else {
                    "Авто"
                },
            )),
            _ => None,
        })
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(match &self.kind {
            ColorKind::Abs(r, g, b) => {
                boost_hash::ordinal((u32::from(*b) << 16 | u32::from(*g) << 8 | u32::from(*r)) + 1)
            }
            ColorKind::Web(n) => {
                let u: Vec<u16> = n.encode_utf16().collect();
                boost_hash::string(&u)
            }
            ColorKind::Style { id, name } => boost_hash::ordinal(
                id.map_or_else(|| name.map_or(0, |n| n.len() as u32), |i| i.unsigned_abs()),
            ),
            ColorKind::Item(k) => boost_hash::ordinal(k.wrapping_add(1)),
            ColorKind::Palette(id) => boost_hash::ordinal(u32::from(*id)),
            ColorKind::Windows(id) => boost_hash::ordinal(id.unsigned_abs()),
            ColorKind::Auto => boost_hash::ordinal(0),
        })
    }

    fn is_empty_value(&self) -> bool {
        self.kind == ColorKind::Abs(0, 0, 0)
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<Color>()?;
        Some(o.kind == self.kind)
    }

    fn to_shared(&self) -> Option<SharedValue> {
        Some(SharedValue::Object(Arc::new(SharedOf::new(
            self.kind.clone(),
            |k| new_color(k.clone()),
        ))))
    }
}

pub(super) struct ColorCodec;

impl ColorCodec {
    fn of(v: &ObjRef) -> Option<ColorKind> {
        Some(v.as_any().downcast_ref::<Color>()?.kind.clone())
    }
}

fn unsupported(ex: &mut Execution) -> Exception {
    ex.error(HostError::not_implemented("Цвет", "Сериализация"))
}

impl ValueCodec for ColorCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(kind) = Self::of(v) else {
            return Ok(None);
        };
        let one = |n: i64| vec![Node::int(n)];
        let (k, value, tail) = match kind {
            ColorKind::Abs(r, g, b) => (
                0,
                one((i64::from(b) << 16) | (i64::from(g) << 8) | i64::from(r)),
                0,
            ),
            ColorKind::Web(n) => (2, one(web_index(n).map_or(0, |i| i as i64)), 2),
            ColorKind::Style { id: Some(id), .. } => (3, one(i64::from(id)), 3),
            ColorKind::Style { name, id: None } => match name.and_then(style_color_id) {
                Some(id) => (3, one(i64::from(id)), 3),
                None => return Err(unsupported(ex)),
            },
            ColorKind::Item(item) => match style::item_ref(ex, item) {
                Some(reference) => (3, reference, 3),
                None => return Err(unsupported(ex)),
            },
            ColorKind::Palette(id) => (4, one(i64::from(id)), 5),
            ColorKind::Windows(id) => (1, one(i64::from(id)), 1),
            ColorKind::Auto => (4, one(0), 4),
        };
        w.account(ex, 48)?;
        Ok(Some(vec![
            Node::int(2),
            Node::List(vec![
                Node::int(4),
                Node::int(k),
                Node::List(value),
                Node::int(tail),
            ]),
        ]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let Some(body) = items.iter().find_map(Node::as_list) else {
            return Err(r.format_error(ex));
        };
        let kind = body.get(1).and_then(Node::as_i64);
        let inner = body.get(2).and_then(Node::as_list);
        let value = inner.and_then(|l| l.first()).and_then(Node::as_i64);
        let (Some(kind), Some(value)) = (kind, value) else {
            return Err(r.format_error(ex));
        };
        let parsed = match kind {
            0 if (0..=0xFF_FFFF).contains(&value) => Some(ColorKind::Abs(
                (value & 0xFF) as u8,
                ((value >> 8) & 0xFF) as u8,
                ((value >> 16) & 0xFF) as u8,
            )),
            2 => usize::try_from(value)
                .ok()
                .and_then(web_name)
                .map(ColorKind::Web),
            3 if value < 0 && value >= i64::from(i32::MIN) => {
                let id = value as i32;
                Some(ColorKind::Style {
                    name: style_color_name(id),
                    id: Some(id),
                })
            }
            3 if value == 0 => inner
                .and_then(|l| l.get(1))
                .and_then(Node::text)
                .and_then(|uuid| style::item_by_uuid(ex, uuid))
                .map(ColorKind::Item),
            1 if value >= i64::from(i32::MIN) && value <= i64::from(i32::MAX) => {
                win_color(value as i32).map(|(id, ..)| ColorKind::Windows(*id))
            }
            4 if body.get(3).and_then(Node::as_i64) == Some(5) => PALETTE_IDS
                .iter()
                .find(|(_, id)| i64::from(*id) == value)
                .map(|(_, id)| ColorKind::Palette(*id)),
            4 => Some(ColorKind::Auto),
            _ => None,
        };
        match parsed {
            Some(k) => Ok(new_color(k)),
            None => Err(r.format_error(ex)),
        }
    }
}

fn color_type() -> QName {
    QName::new(NS_UI, "Color")
}

impl XdtoCodec for ColorCodec {
    fn to_xdto(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        s: &mut XdtoCtx,
    ) -> Result<XdtoData, Exception> {
        let Some(kind) = Self::of(v) else {
            return Err(s.mismatch(ex));
        };
        let item = match kind {
            ColorKind::Item(k) => style::item_name(ex, k).map(|n| QName::new(NS_STYLE, &n).clark()),
            _ => None,
        };
        let Some(text) = item.or_else(|| text_of(kind, false).map(|p| p.lexical())) else {
            return Err(s.fail(HostError::not_implemented("Цвет", "Сериализация")));
        };
        s.account(ex, text.len() as u64)?;
        Ok(data_text(color_type(), &text))
    }

    fn from_xdto(
        &self,
        ex: &mut Execution,
        d: &XdtoData,
        s: &mut XdtoCtx,
    ) -> Result<Value, Exception> {
        let XdtoData::Value { lexical, .. } = d else {
            return Err(s.lexical_error(ex, "", &color_type()));
        };
        let kind = lexical_kind(ex, lexical.trim());
        match kind {
            Some(k) => Ok(new_color(k)),
            None => Err(s.lexical_error(ex, lexical, &color_type())),
        }
    }

    fn xdto_type(&self) -> QName {
        color_type()
    }
}

fn text_of(kind: ColorKind, palette: bool) -> Option<WirePart> {
    Some(match kind {
        ColorKind::Abs(r, g, b) => WirePart::Plain(format!("#{r:02X}{g:02X}{b:02X}")),
        ColorKind::Auto => WirePart::Plain("auto".to_string()),
        ColorKind::Web(n) => WirePart::Name(NS_WEB, n),
        ColorKind::Style { name, id } => {
            WirePart::Name(NS_STYLE, name.or_else(|| id.and_then(style_color_name))?)
        }
        ColorKind::Palette(id) if palette => {
            WirePart::Name(NS_PALETTE, PALETTE_IDS.iter().find(|(_, i)| *i == id)?.0)
        }
        ColorKind::Windows(id) => WirePart::Name(NS_WIN, win_color(id)?.1),
        ColorKind::Palette(_) | ColorKind::Item(_) => return None,
    })
}

pub(crate) fn wire_text(v: &Value) -> Option<WirePart> {
    let Value::Object(o) = v else {
        return None;
    };
    text_of(ColorCodec::of(o)?, true)
}
