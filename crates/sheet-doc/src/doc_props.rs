use crate::model::{Area, FormatItem, Kind};
use crate::obj::{DOC, Doc, Range, catalog_type, font_value, refuse};
use bsl_prim::Str;
use bsl_stdlib::bind::msg;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value,
};
use std::any::Any;
use std::rc::Rc;

#[derive(Clone, Copy)]
enum Prop {
    Choice(&'static str, &'static [(&'static str, &'static str)]),
    Output,
    Length(&'static str),
    Whole(&'static str, Option<i64>),
    Flag(&'static str, Option<bool>),
    Printer,
    PageSize,
    PageSide(bool),
    Name,
    Language,
    PrintArea,
    Repeat(bool),
    Shown(&'static str),
    Fixed(&'static str),
    ReadOnly,
    Protection,
    Background,
    Totals(usize),
    Band(bool),
}

const OUTPUT: &[(&str, &str)] = &[
    ("Auto", "Авто"),
    ("Enable", "Разрешить"),
    ("Disable", "Запретить"),
];
const ORIENTATION: &[(&str, &str)] = &[("Portrait", "Портрет"), ("Landscape", "Ландшафт")];
const DUPLEX: &[(&str, &str)] = &[
    ("UsePrinterSettings", "ИспользоватьНастройкиПринтера"),
    ("None", "Нет"),
    ("FlipPagesLeft", "ПереворотВлево"),
    ("FlipPagesUp", "ПереворотВверх"),
];
const ACCURACY: &[(&str, &str)] = &[("Auto", "Авто"), ("Accurate", "Точная")];
const ALTERNATION: &[(&str, &str)] = &[("Auto", "Авто")];

fn prop(ru: &str) -> Option<Prop> {
    Some(match ru {
        "Вывод" => Prop::Output,
        "ОриентацияСтраницы" => Prop::Choice("pageOrientation", ORIENTATION),
        "ДвусторонняяПечать" => Prop::Choice("duplexType", DUPLEX),
        "ТочностьПечати" => Prop::Choice("printAccuracy", ACCURACY),
        "ЧередованиеРасположенияСтраниц" => {
            Prop::Choice("pagePlacementAlternation", ALTERNATION)
        }
        "ПолеСверху" => Prop::Length("topMargin"),
        "ПолеСнизу" => Prop::Length("bottomMargin"),
        "ПолеСлева" => Prop::Length("leftMargin"),
        "ПолеСправа" => Prop::Length("rightMargin"),
        "РазмерКолонтитулаСверху" => Prop::Length("headerSize"),
        "РазмерКолонтитулаСнизу" => Prop::Length("footerSize"),
        "МасштабПечати" => Prop::Whole("scale", None),
        "КоличествоЭкземпляров" => Prop::Whole("copies", Some(1)),
        "ЭкземпляровНаСтранице" => Prop::Whole("perPage", None),
        "НомерПервойСтраницы" => Prop::Whole("firstPageNumber", Some(1)),
        "ФоноваяКартинка" => Prop::Background,
        "РазборПоКопиям" => Prop::Flag("collate", None),
        "АвтоМасштаб" => Prop::Flag("fitToPage", Some(false)),
        "ЧерноБелаяПечать" => Prop::Flag("blackAndWhite", Some(false)),
        "ИмяПринтера" => Prop::Printer,
        "РазмерСтраницы" => Prop::PageSize,
        "ВысотаСтраницы" => Prop::PageSide(true),
        "ШиринаСтраницы" => Prop::PageSide(false),
        "ИмяПараметровПечати" | "КлючПараметровПечати" => {
            Prop::Name
        }
        "КодЯзыка" | "КодЯзыкаМакета" => Prop::Language,
        "ИтогиСнизу" => Prop::Totals(0),
        "ИтогиСправа" => Prop::Totals(1),
        "ОбластьПечати" => Prop::PrintArea,
        "ПовторятьПриПечатиСтроки" => Prop::Repeat(true),
        "ПовторятьПриПечатиКолонки" => Prop::Repeat(false),
        "ОтображатьСетку" => Prop::Shown("showGrid"),
        "ОтображатьЗаголовки" => Prop::Shown("showHeaders"),
        "ОтображатьГруппировки" => Prop::Shown("showGroups"),
        "ФиксацияСверху" => Prop::Fixed("fixedRow"),
        "ФиксацияСлева" => Prop::Fixed("fixedColumn"),
        "ТолькоПросмотр" => Prop::ReadOnly,
        "Защита" => Prop::Protection,
        "ВерхнийКолонтитул" => Prop::Band(true),
        "НижнийКолонтитул" => Prop::Band(false),
        _ => return None,
    })
}

fn info(t: TypeIdx, m: MemberId) -> Option<(&'static str, Option<TypeIdx>)> {
    let p = platform_catalog::catalog()
        .type_info(t)
        .properties
        .get(usize::try_from(m.0).ok()?)?;
    let of = p.types.first().and_then(|r| {
        r.id.as_deref()
            .and_then(catalog_type)
            .or_else(|| catalog_type(&r.name_ru))
    });
    Some((p.name_ru.as_str(), of))
}

fn mismatch() -> CallError {
    HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()
}

fn choice(of: Option<TypeIdx>, ru: &str) -> CallResult<Value> {
    of.and_then(|t| bsl_stdlib::enums::enum_value(t, ru))
        .ok_or_else(|| refuse(DOC, ru))
}

fn chosen(
    of: Option<TypeIdx>,
    v: &Value,
    values: &[(&'static str, &'static str)],
) -> CallResult<&'static str> {
    let e = bsl_stdlib::enums::as_enum_value(v)
        .filter(|e| Some(e.type_idx()) == of)
        .ok_or_else(mismatch)?;
    values
        .iter()
        .find(|(_, ru)| *ru == e.name_ru())
        .map(|(xml, _)| *xml)
        .ok_or_else(|| refuse(DOC, e.name_ru()))
}

fn parts(ex: &mut Execution, v: &Value, scale: i64) -> CallResult<i64> {
    let text = match v {
        Value::Number(_) => bsl_stdlib::to_xml_string(ex, v)?,
        Value::String(s) => s.to_string_lossy().trim().replace(',', "."),
        _ => return Err(mismatch()),
    };
    let (sign, digits) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.as_str()),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    if whole.is_empty() || !(whole.bytes().chain(fraction.bytes())).all(|b| b.is_ascii_digit()) {
        return Err(mismatch());
    }
    let mut value = whole.parse::<i64>().map_err(|_| mismatch())?;
    let mut left = scale;
    let mut digits = fraction.bytes().map(|b| i64::from(b - b'0'));
    while left > 1 {
        value = value
            .checked_mul(10)
            .and_then(|x| x.checked_add(digits.next().unwrap_or(0)))
            .ok_or_else(mismatch)?;
        left /= 10;
    }
    if digits.next().is_some_and(|d| d >= 5) {
        value += 1;
    }
    Ok(sign * value)
}

fn unit(v: i64, scale: i64) -> Value {
    bsl_prim::Number::from(v)
        .div(&bsl_prim::Number::from(scale))
        .map_or(Value::Undefined, Value::from)
}

fn flag(v: &Value) -> CallResult<bool> {
    match v {
        Value::Bool(b) => Ok(*b),
        _ => Err(mismatch()),
    }
}

fn area_of(v: &Value) -> CallResult<Option<Area>> {
    match v {
        Value::Undefined => Ok(None),
        _ => v
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<Range>())
            .map(|r| Some(r.area.clone()))
            .ok_or_else(mismatch),
    }
}

pub(crate) fn get(
    doc: &Doc,
    ex: &mut Execution,
    m: MemberId,
    en: &str,
) -> CallResult<Option<Value>> {
    let Some((ru, of)) = info(doc.ty, m) else {
        return Ok(None);
    };
    let Some(p) = prop(ru) else {
        return Ok(None);
    };
    let range = |area: Area| -> CallResult<Value> {
        Ok(Value::Object(Rc::new(Range::new(doc.rc()?, area, None))))
    };
    let sheet = doc.sheet.borrow();
    let s = &sheet.settings;
    let whole = |name: &str| {
        s.print_text(name)
            .and_then(|t| t.trim().parse::<i64>().ok())
    };
    Ok(Some(match p {
        Prop::Output | Prop::Choice(..) => {
            let (text, values) = match p {
                Prop::Choice(name, values) => (s.print_text(name), values),
                _ => (s.output.as_deref(), OUTPUT),
            };
            let ru = match text {
                None => values.first(),
                Some(t) => values.iter().find(|(xml, _)| *xml == t),
            };
            choice(of, ru.ok_or_else(|| refuse(DOC, en))?.1)?
        }
        Prop::Length(name) => unit(whole(name).unwrap_or(1000), 100),
        Prop::Whole(name, new) => whole(name).or(new).map_or(Value::Undefined, Value::from),
        Prop::Flag(name, new) => s
            .print_text(name)
            .map(|t| t == "true")
            .or(new)
            .map_or(Value::Undefined, Value::Bool),
        Prop::Printer => text_or_undefined(s.print_text("printerName")),
        Prop::PageSize => text_or_undefined(s.print_text("pageSize")),
        Prop::PageSide(height) => {
            let (h, w) = s.page();
            unit(if height { h } else { w }, 10)
        }
        Prop::Name => Value::from(s.name.as_deref().unwrap_or_default()),
        Prop::Language => text_or_undefined(s.language.as_deref()),
        Prop::PrintArea => match &s.print_area {
            Some(a) => range(a.clone())?,
            None => Value::Undefined,
        },
        Prop::Repeat(rows) => {
            let pair = if rows {
                s.repeat_rows
            } else {
                s.repeat_columns
            };
            match pair {
                Some((from, to)) if to > from => range(if rows {
                    Area::rows(from, to - 1)
                } else {
                    Area::columns(from, to - 1)
                })?,
                _ => Value::Undefined,
            }
        }
        Prop::Shown(name) => Value::Bool(s.view_text(name) == "true"),
        Prop::Fixed(name) => Value::from(s.view_text(name).parse::<i64>().unwrap_or(0)),
        Prop::ReadOnly => Value::Bool(s.read_only),
        Prop::Protection => Value::Bool(s.protection),
        Prop::Totals(at) => Value::Bool(s.totals.get(at).copied().unwrap_or_default()),
        Prop::Background => {
            if sheet.other.iter().any(|(n, _)| n == "backPicture") {
                return Err(refuse(DOC, ru));
            }
            ex.construct_by_name("Картинка", &mut [])?
        }
        Prop::Band(top) => Value::Object(Rc::new(Band {
            ty: of.ok_or_else(|| refuse(DOC, en))?,
            doc: doc.rc()?,
            top,
        })),
    }))
}

fn text_or_undefined(t: Option<&str>) -> Value {
    match t {
        Some(t) if !t.is_empty() => Value::from(t),
        _ => Value::Undefined,
    }
}

pub(crate) fn set(
    doc: &Doc,
    ex: &mut Execution,
    m: MemberId,
    en: &str,
    v: &Value,
) -> CallResult<bool> {
    let Some((ru, of)) = info(doc.ty, m) else {
        return Ok(false);
    };
    let Some(p) = prop(ru) else {
        return Ok(false);
    };
    let text = |ex: &mut Execution| -> CallResult<String> {
        Ok(bsl_stdlib::present::present(ex, v)?.to_string_lossy())
    };
    if matches!(v, Value::Undefined) {
        let name = match p {
            Prop::Whole(name, None) | Prop::Flag(name, None) => name,
            Prop::Printer => "printerName",
            _ => "",
        };
        if matches!(p, Prop::PageSize) {
            doc.sheet_mut().settings.set_page_size("");
            return Ok(true);
        }
        if !name.is_empty() {
            doc.sheet_mut().settings.unset_print(name);
            return Ok(true);
        }
    }
    match p {
        Prop::Output => {
            let xml = chosen(of, v, OUTPUT)?;
            doc.sheet_mut().settings.output = (xml != "Auto").then(|| xml.to_owned());
        }
        Prop::Choice(name, values) => {
            let xml = chosen(of, v, values)?;
            doc.sheet_mut().settings.set_print(name, xml.to_owned());
        }
        Prop::Length(name) => {
            let n = parts(ex, v, 100)?;
            doc.sheet_mut().settings.set_print(name, n.to_string());
        }
        Prop::Whole(name, _) => {
            let n = parts(ex, v, 1)?;
            if name == "firstPageNumber" && n == 1 {
                doc.sheet_mut().settings.unset_print(name);
                return Ok(true);
            }
            doc.sheet_mut().settings.set_print(name, n.to_string());
        }
        Prop::Flag(name, _) => {
            let b = flag(v)?;
            doc.sheet_mut().settings.set_print(name, b.to_string());
        }
        Prop::Printer => {
            let t = text(ex)?;
            doc.sheet_mut().settings.set_print("printerName", t);
        }
        Prop::PageSize => {
            let Value::String(size) = v else {
                return Err(mismatch());
            };
            let size = size.to_string_lossy();
            if !crate::settings::Settings::knows_page(&size) {
                return Err(refuse(DOC, &format!("{ru} «{size}»")));
            }
            doc.sheet_mut().settings.set_page_size(&size);
        }
        Prop::PageSide(height) => {
            let n = parts(ex, v, 10)?;
            doc.sheet_mut().settings.set_page_side(height, n);
        }
        Prop::Name => {
            let t = text(ex)?;
            doc.sheet_mut().settings.name = Some(t);
        }
        Prop::Language => {
            let t = match v {
                Value::Undefined => None,
                _ => Some(text(ex)?),
            };
            doc.sheet_mut().settings.language = t;
        }
        Prop::PrintArea => {
            let a = area_of(v)?;
            doc.sheet_mut().settings.print_area = a;
        }
        Prop::Repeat(rows) => {
            let pair = match area_of(v)? {
                None => None,
                Some(a) if rows && a.kind == Kind::Rows => Some((a.top, a.bottom + 1)),
                Some(a) if !rows && a.kind == Kind::Columns => Some((a.left, a.right + 1)),
                Some(_) => None,
            };
            let mut sheet = doc.sheet_mut();
            if rows {
                sheet.settings.repeat_rows = pair;
            } else {
                sheet.settings.repeat_columns = pair;
            }
        }
        Prop::Shown(name) => {
            let b = flag(v)?.to_string();
            let mut sheet = doc.sheet_mut();
            sheet.settings.set_view(name, &b);
            if name == "showGroups" {
                sheet.settings.set_view("showGroupsText", &b);
            }
        }
        Prop::Fixed(name) => {
            let n = parts(ex, v, 1)?;
            doc.sheet_mut().settings.set_view(name, &n.to_string());
        }
        Prop::ReadOnly => {
            let b = flag(v)?;
            doc.sheet_mut().settings.read_only = b;
        }
        Prop::Protection => {
            let b = flag(v)?;
            doc.sheet_mut().settings.protection = b;
        }
        Prop::Totals(at) => {
            let b = flag(v)?;
            if let Some(slot) = doc.sheet_mut().settings.totals.get_mut(at) {
                *slot = b;
            }
        }
        Prop::Background => {
            let empty = bsl_stdlib::picture_parts(v).is_some_and(|p| p.data.is_none());
            if !empty {
                return Err(refuse(DOC, ru));
            }
        }
        Prop::Band(_) => return Err(refuse(DOC, en)),
    }
    Ok(true)
}

struct Band {
    ty: TypeIdx,
    doc: Rc<Doc>,
    top: bool,
}

const ALIGNS: &[(&str, &str)] = &[("Top", "Верх"), ("Center", "Центр"), ("Bottom", "Низ")];

impl Band {
    fn text_at(ru: &str) -> Option<usize> {
        ["ТекстСлева", "ТекстВЦентре", "ТекстСправа"]
            .iter()
            .position(|n| *n == ru)
    }

    fn item(&self, name: &str) -> Option<String> {
        self.doc
            .sheet
            .borrow()
            .settings
            .band_format(self.top)
            .and_then(|f| f.text(name))
    }
}

impl HostObject for Band {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let (ru, of) = info(self.ty, m).unwrap_or_default();
        if let Some(at) = Band::text_at(ru) {
            let text = self.doc.sheet.borrow().settings.band_text(self.top, at);
            return Ok(Value::from(text.as_str()));
        }
        match ru {
            "Выводить" => Ok(Value::Bool(
                self.item("height").is_some_and(|t| t.trim() != "0"),
            )),
            "НачальнаяСтраница" => Ok(Value::from(
                self.item("width")
                    .and_then(|t| t.trim().parse::<i64>().ok())
                    .unwrap_or(0),
            )),
            "Шрифт" => {
                let raw = self
                    .doc
                    .sheet
                    .borrow()
                    .settings
                    .band_format(self.top)
                    .and_then(|f| f.font().map(str::to_owned));
                font_value(ex, raw.as_deref())
            }
            "ВертикальноеПоложение" => {
                let new = if self.top { "Bottom" } else { "Top" };
                let text = self.item("verticalAlignment");
                let text = text.as_deref().unwrap_or(new);
                let ru = ALIGNS.iter().find(|(xml, _)| *xml == text);
                choice(of, ru.ok_or_else(|| refuse(DOC, ru_name(self.top)))?.1)
            }
            _ => Err(refuse(DOC, ru)),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let (ru, of) = info(self.ty, m).unwrap_or_default();
        let raw =
            |name: &str, text: &str| Some(FormatItem::Raw(format!("<{name}>{text}</{name}>")));
        if let Some(at) = Band::text_at(ru) {
            let text = bsl_stdlib::present::present(ex, &v)?.to_string_lossy();
            let language = self.doc.language_mark();
            self.doc
                .sheet_mut()
                .settings
                .set_band_text(self.top, at, &language, text);
            return Ok(());
        }
        let (name, item, whole) = match ru {
            "Выводить" => {
                let on = flag(&v)?;
                ("height", on.then(|| raw("height", "1")).flatten(), false)
            }
            "НачальнаяСтраница" => {
                let n = parts(ex, &v, 1)?;
                let item = (n != 0).then(|| raw("width", &n.to_string())).flatten();
                ("width", item, false)
            }
            "Шрифт" => {
                let xml = font_xml(&v).ok_or_else(mismatch)?;
                ("font", Some(FormatItem::Font(xml)), true)
            }
            "ВертикальноеПоложение" => {
                let xml = chosen(of, &v, ALIGNS)?;
                ("verticalAlignment", raw("verticalAlignment", xml), true)
            }
            _ => return Err(refuse(DOC, ru)),
        };
        self.doc
            .sheet_mut()
            .settings
            .set_band_item(self.top, name, item, whole);
        Ok(())
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(DOC, ru_name(self.top)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

fn ru_name(top: bool) -> &'static str {
    if top {
        "ВерхнийКолонтитул"
    } else {
        "НижнийКолонтитул"
    }
}

pub(crate) fn font_xml(v: &Value) -> Option<String> {
    let (kind, attrs, _) = bsl_stdlib::api::ui_wire_parts(v)?;
    if kind != "Font" {
        return None;
    }
    let mut out = String::from("<font");
    for (name, part) in attrs {
        let text = match part {
            bsl_stdlib::api::WirePart::Plain(t) => t
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('"', "&quot;"),
            bsl_stdlib::api::WirePart::Name(ns, local) => match ns {
                "http://v8.1c.ru/8.1/data/ui/style" => format!("style:{local}"),
                "http://v8.1c.ru/8.1/data/ui/fonts/system" => {
                    out.push_str(" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\"");
                    format!("sys:{local}")
                }
                _ => return None,
            },
        };
        out.push_str(&format!(" {name}=\"{text}\""));
    }
    out.push_str("/>");
    Some(out)
}
