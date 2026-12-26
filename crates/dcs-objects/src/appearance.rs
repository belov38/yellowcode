use bsl_vm::{CallResult, Execution};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

const DATA: &str = include_str!("appearance_templates.txt");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Font {
    pub height: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
}

impl Font {
    pub(crate) fn xml(&self) -> String {
        let h = if self.height == 0 { 8 } else { self.height };
        format!(
            "<font faceName=\"Arial\" height=\"{h}\" bold=\"{}\" italic=\"{}\" underline=\"{}\" strikeout=\"{}\" \
kind=\"Absolute\" scale=\"100\"/>",
            self.bold, self.italic, self.underline, self.strikeout
        )
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Style {
    pub font: Option<Font>,
    pub back: Option<String>,
    pub text: Option<String>,
    pub border: Option<String>,
    pub line: u32,
    pub align: Option<String>,
    pub quick: bool,
}

#[derive(Debug)]
pub(crate) struct Template {
    pub name: String,
    areas: HashMap<(&'static str, u32), Style>,
}

impl Template {
    pub(crate) fn style(&self, area: &str, level: u32) -> Option<&Style> {
        self.areas
            .iter()
            .find(|((a, l), _)| *a == area && *l == level)
            .map(|(_, s)| s)
    }

    pub(crate) fn area(&self, area: &str, level: u32) -> Option<&Style> {
        let levels = !matches!(
            area,
            "Detail" | "ListDetail" | "ColumnDetail" | "ResourcesTotalDetail" | "TableHeader"
        );
        if !levels {
            return self.style(area, 0);
        }
        self.style(area, level).or_else(|| self.style(area, 0))
    }
}

impl Template {
    pub(crate) fn resource(&self, fields: &str, resources: &str, level: u32) -> Option<Style> {
        let under = self.area(fields, level);
        let Some(own) = self.area(resources, level) else {
            return under.cloned();
        };
        let mut s = own.clone();
        if let Some(u) = under {
            s.font = s.font.or_else(|| u.font.clone());
            s.back = s.back.or_else(|| u.back.clone());
            s.text = s.text.or_else(|| u.text.clone());
            s.border = s.border.or_else(|| u.border.clone());
            s.align = s.align.or_else(|| u.align.clone());
            if s.line == 0 {
                s.line = u.line;
            }
        }
        Some(s)
    }
}

const LINE: &str = "<line width=\"1\" gap=\"false\"><v8ui:style xsi:type=\"v8ui:SpreadsheetDocumentCellLineType\">Solid</v8ui:style></line>";

#[derive(Clone, Debug, Default)]
pub(crate) struct Cut {
    pub right: bool,
    pub placement: Option<&'static str>,
    pub indent: Option<u32>,
    pub format: Option<String>,
}

pub(crate) fn format(s: Option<&Style>, c: &Cut) -> std::rc::Rc<sheet_doc::model::Format> {
    use sheet_doc::model::FormatItem;
    let raw = |n: &str, v: &str| (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")));
    let mut items = Vec::new();
    if let Some(f) = s.and_then(|s| s.font.as_ref()) {
        items.push(("font".to_string(), FormatItem::Font(f.xml())));
    }
    if s.is_some_and(|s| s.line > 0) {
        items.push(("border".to_string(), FormatItem::Line(LINE.to_string())));
    }
    if let Some(b) = s.and_then(|s| s.border.as_deref()) {
        items.push(raw("borderColor", b));
    }
    if let Some(a) = s.and_then(|s| s.align.as_deref()) {
        items.push(raw("horizontalAlignment", a));
    } else if c.right {
        items.push(raw("horizontalAlignment", "Right"));
    }
    items.push(raw("verticalAlignment", "Top"));
    if let Some(t) = s.and_then(|s| s.text.as_deref()) {
        items.push(raw("textColor", t));
    }
    if let Some(b) = s.and_then(|s| s.back.as_deref()) {
        items.push(raw("backColor", b));
    }
    if let Some(p) = c.placement {
        items.push(raw("textPlacement", p));
    }
    if let Some(i) = c.indent {
        items.push(raw("indent", &i.to_string()));
    }
    if let Some(f) = &c.format {
        items.push((
            "format".to_string(),
            FormatItem::Raw(format!(
                "<format><v8:item><v8:lang>#</v8:lang><v8:content>{}</v8:content></v8:item></format>",
                f.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
            )),
        ));
    }
    if s.is_some_and(|s| s.quick) {
        items.push(raw("columnSizeChange", "QuickChange"));
    }
    std::rc::Rc::new(sheet_doc::model::Format { items })
}

pub(crate) fn face(s: Option<&Style>) -> crate::widths::Face {
    match s.and_then(|s| s.font.as_ref()) {
        Some(f) if f.height >= 10 && f.bold => crate::widths::Face::Arial10Bold,
        Some(f) if f.height >= 10 => crate::widths::Face::Arial10,
        _ => crate::widths::Face::Arial8,
    }
}

fn parse() -> HashMap<&'static str, Arc<Template>> {
    let mut out: HashMap<&'static str, Template> = HashMap::new();
    for line in DATA.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        let mut parts = line.split('\t');
        let (Some(name), Some(area), Some(level), params) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let level: u32 = level.parse().unwrap_or(0);
        let mut s = Style::default();
        for p in params.unwrap_or("").split(';').filter(|p| !p.is_empty()) {
            let Some((k, v)) = p.split_once('=') else {
                continue;
            };
            match k {
                "BackColor" => s.back = Some(v.to_string()),
                "TextColor" => s.text = Some(v.to_string()),
                "BorderColor" => s.border = Some(v.to_string()),
                "BorderStyle" => s.line = v.parse().unwrap_or(0),
                "ColumnSizeChangeMode" => s.quick = v == "QuickChange",
                "Font" => {
                    let f: Vec<&str> = v.split(',').collect();
                    let flag = |i: usize| f.get(i) == Some(&"1");
                    s.font = Some(Font {
                        height: f.first().and_then(|h| h.parse().ok()).unwrap_or(0),
                        bold: flag(1),
                        italic: flag(2),
                        underline: flag(3),
                        strikeout: flag(4),
                    });
                }
                _ => {}
            }
        }
        out.entry(name)
            .or_insert_with(|| Template {
                name: name.to_string(),
                areas: HashMap::new(),
            })
            .areas
            .insert((area, level), s);
    }
    out.into_iter().map(|(k, t)| (k, Arc::new(t))).collect()
}

fn templates() -> &'static HashMap<&'static str, Arc<Template>> {
    static T: OnceLock<HashMap<&'static str, Arc<Template>>> = OnceLock::new();
    T.get_or_init(parse)
}

pub(crate) fn platform(name: &str) -> Option<Arc<Template>> {
    let key = match name.trim() {
        "Antique" | "Античный" => "Antique",
        "Arctic" | "Арктика" => "Arctic",
        "Gaudy" | "Яркий" => "Gaudy",
        "Green" | "Зеленый" | "Зелёный" => "Green",
        "Sea" | "Море" => "Sea",
        "Main" | "Основной" => "Main",
        _ => return None,
    };
    templates().get(key).cloned()
}

pub(crate) fn by_name(ex: &mut Execution, name: &str) -> CallResult<Option<Arc<Template>>> {
    if matches!(name.trim(), "Twilight" | "Сумерки") {
        return Err(crate::compose::no(&format!("МакетОформления {name}")));
    }
    if let Some(t) = platform(name) {
        return Ok((t.name != "Main").then_some(t));
    }
    crate::template_lib::own_template(ex, name)
}

const AREAS: [(&str, &str); 31] = [
    ("ЗаголовокГруппировки", "GroupHeader"),
    ("ПодвалГруппировки", "GroupFooter"),
    (
        "ЗаголовокИерархическойГруппировки",
        "HierarchicalGroupHeader",
    ),
    ("ПодвалИерархическойГруппировки", "HierarchicalGroupFooter"),
    ("ЗаголовокГруппировкиСписка", "ListGroupHeader"),
    ("ПодвалГруппировкиСписка", "ListGroupFooter"),
    (
        "ЗаголовокИерархическойГруппировкиСписка",
        "ListHierarchicalGroupHeader",
    ),
    (
        "ПодвалИерархическойГруппировкиСписка",
        "ListHierarchicalGroupFooter",
    ),
    ("ЗаголовокГруппировкиКолонки", "ColumnGroupHeader"),
    ("ПодвалГруппировкиКолонки", "ColumnGroupFooter"),
    (
        "ЗаголовокИерархическойГруппировкиКолонки",
        "ColumnHierarchicalGroupHeader",
    ),
    (
        "ПодвалИерархическойГруппировкиКолонки",
        "ColumnHierarchicalGroupFooter",
    ),
    ("ДетальныеЗаписи", "Detail"),
    ("ДетальныеЗаписиСписка", "ListDetail"),
    ("ДетальныеЗаписиКолонки", "ColumnDetail"),
    ("РесурсыЗаголовкаГруппировки", "ResourcesGroupHeader"),
    ("РесурсыПодвалаГруппировки", "ResourcesGroupFooter"),
    (
        "РесурсыЗаголовкаИерархическойГруппировки",
        "ResourcesHierarchicalGroupHeader",
    ),
    (
        "РесурсыПодвалаИерархическойГруппировки",
        "ResourcesHierarchicalGroupFooter",
    ),
    ("РесурсыДетальныхЗаписей", "ResourcesDetail"),
    (
        "ИтогПоРесурсамЗаголовкаГруппировки",
        "ResourcesTotalGroupHeader",
    ),
    (
        "ИтогПоРесурсамПодвалаГруппировки",
        "ResourcesTotalGroupFooter",
    ),
    (
        "ИтогПоРесурсамЗаголовкаИерархическойГруппировки",
        "ResourcesTotalHierarchicalGroupHeader",
    ),
    (
        "ИтогПоРесурсамПодвалаИерархическойГруппировки",
        "ResourcesTotalHierarchicalGroupFooter",
    ),
    ("ИтогПоРесурсамДетальныхЗаписей", "ResourcesTotalDetail"),
    ("ОбщиеИтогиПоВертикали", "VerticalOverall"),
    ("ОбщиеИтогиПоВертикалиСписка", "ListVerticalOverall"),
    ("ЗаголовокТаблицы", "TableHeader"),
    ("ПоУмолчанию", "Default"),
    ("Заголовок", "Title"),
    ("Информация", "Information"),
];

const CORE: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const TEMPLATE: &str = "http://v8.1c.ru/8.1/data-composition-system/appearance-template";

pub(crate) fn from_xml(name: &str, xml: &str) -> Result<Template, String> {
    let bad = |what: &str| format!("макет оформления {name}: {what}");
    let doc = xml_tree::parse(xml).map_err(|e| bad(&e.to_string()))?;
    let mut areas = HashMap::new();
    for area in children(doc.root_element(), CORE, "item") {
        let area_name = text_of(area, CORE, "parameter").ok_or_else(|| bad("область без имени"))?;
        let key = AREAS
            .iter()
            .find(|(ru, en)| *ru == area_name || *en == area_name)
            .map(|(_, en)| *en)
            .ok_or_else(|| bad(&format!("область {area_name}")))?;
        for value in children(area, CORE, "value") {
            for item in children(value, TEMPLATE, "item") {
                let level = text_of(item, TEMPLATE, "level")
                    .and_then(|l| l.parse().ok())
                    .ok_or_else(|| bad(&format!("уровень области {area_name}")))?;
                let mut style = Style::default();
                for appearance in children(item, TEMPLATE, "appearance") {
                    for p in children(appearance, CORE, "item") {
                        if text_of(p, CORE, "use") != Some("false") {
                            parameter(&mut style, p).map_err(|w| bad(&w))?;
                        }
                    }
                }
                if let Some(what) = not_written(key, &style) {
                    return Err(bad(&format!("область {area_name}: параметр {what}")));
                }
                areas.insert((key, level), style);
            }
        }
    }
    Ok(Template {
        name: name.to_string(),
        areas,
    })
}

fn not_written(key: &str, s: &Style) -> Option<&'static str> {
    if !matches!(key, "Title" | "Information") {
        return None;
    }
    [
        (s.back.is_some(), "ЦветФона"),
        (key == "Information" && s.text.is_some(), "ЦветТекста"),
        (s.border.is_some(), "ЦветГраницы"),
        (s.line != 0, "СтильГраницы"),
        (s.align.is_some(), "ГоризонтальноеПоложение"),
        (s.quick, "РежимИзмененияРазмераКолонки"),
    ]
    .into_iter()
    .find_map(|(set, name)| set.then_some(name))
}

fn children<'a, 'i: 'a>(
    n: roxmltree::Node<'a, 'i>,
    ns: &'static str,
    name: &'static str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    n.children().filter(move |c| c.has_tag_name((ns, name)))
}

fn text_of<'a>(
    n: roxmltree::Node<'a, '_>,
    ns: &'static str,
    name: &'static str,
) -> Option<&'a str> {
    children(n, ns, name).next()?.text().map(str::trim)
}

fn parameter(style: &mut Style, p: roxmltree::Node<'_, '_>) -> Result<(), String> {
    let name = text_of(p, CORE, "parameter").unwrap_or_default();
    let Some(v) = children(p, CORE, "value").next() else {
        return Ok(());
    };
    let text = v.text().map(str::trim).unwrap_or_default();
    let color = || match text {
        "" | "auto" => Ok(None),
        c if c.starts_with('#') || c.starts_with("style:") => Ok(Some(c.to_string())),
        c => Err(format!("цвет {c}")),
    };
    match name {
        "ЦветФона" | "BackColor" => style.back = color()?,
        "ЦветТекста" | "TextColor" => style.text = color()?,
        "ЦветГраницы" | "BorderColor" => style.border = color()?,
        "СтильГраницы" | "BorderStyle" => {
            let line = v
                .children()
                .find(roxmltree::Node::is_element)
                .and_then(|l| l.text())
                .map(str::trim)
                .unwrap_or_default();
            style.line = match (v.attribute("width"), line) {
                (_, "None") => 0,
                (Some("1"), "Solid") if v.attribute("gap") != Some("true") => 1,
                (w, l) => return Err(format!("линия {l} {}", w.unwrap_or_default())),
            };
        }
        "Шрифт" | "Font" => {
            match (
                v.attribute("kind"),
                v.attribute("ref"),
                v.attribute("faceName"),
            ) {
                (Some("AutoFont"), _, _) => return Ok(()),
                (_, Some("sys:DefaultGUIFont"), None) | (_, None, Some("Arial")) => {}
                (_, r, f) => {
                    return Err(format!("шрифт {}", f.or(r).unwrap_or_default()));
                }
            }
            let flag = |n: &str| v.attribute(n) == Some("true");
            style.font = Some(Font {
                height: match v.attribute("height") {
                    None => 0,
                    Some(h) => h.parse().map_err(|_| format!("высота шрифта {h}"))?,
                },
                bold: flag("bold"),
                italic: flag("italic"),
                underline: flag("underline"),
                strikeout: flag("strikeout"),
            });
        }
        "РежимИзмененияРазмераКолонки" | "ColumnSizeChangeMode" => {
            style.quick = text == "QuickChange";
        }
        "ГоризонтальноеПоложение" | "HorizontalAlignment" => {
            style.align = (text != "Auto").then(|| text.to_string());
        }
        other => return Err(format!("параметр {other}")),
    }
    Ok(())
}
