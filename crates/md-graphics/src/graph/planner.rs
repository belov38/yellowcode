use super::chart::FORM_DECLARED;
use super::color::Color;
use super::font::{Font, Grammar as FontGrammar};
use super::lstr::{Grammar, LocalStrings};
use super::read::{R, Read};
use crate::templates::allocation::Allocation;
use crate::templates::context::Lookup;
use crate::xml_out::XmlWriter;
use brace::Node;

pub(crate) const PLANNER_TYPE: &str = "43dc7f37-5b1d-42a7-8f28-f545080d0255";
const PLANNER_NS: &str = "http://v8.1c.ru/8.3/data/planner";
const CHART_NS: &str = "http://v8.1c.ru/8.2/data/chart";

const CHART_LINE: &[&str] = &[
    "None",
    "Solid",
    "Dotted",
    "Dashed",
    "DashDotted",
    "DashDottedDotted",
];
const BORDER: &[(i64, &str)] = &[
    (0, "WithoutBorder"),
    (1, "Single"),
    (200, "Double"),
    (2, "Embossed"),
    (3, "Indented"),
    (4, "Underline"),
    (5, "DoubleUnderline"),
    (6, "Rounded"),
    (7, "Overline"),
];
const UNITS: &[(i64, &str)] = &[(5, "Second"), (20, "Hour"), (30, "Day"), (70, "Year")];
const DAY_FORMATS: &[(i64, &str)] = &[
    (1, "MonthDay"),
    (3, "MonthDayWeekDay"),
    (4, "WeekDayMonthDay"),
];
const PLACEMENTS: &[(i64, &str)] = &[(0, "Top"), (2, "Left")];
const ITEMS_TIME: &[(i64, &str)] = &[(0, "DontDisplay"), (1, "BeginTime")];
const ITEMS_BEHAVIOR: &[(i64, &str)] = &[(0, "CollapseItems"), (1, "ShowAllItems")];
const FIX: &[(i64, &str)] = &[(2, "auto")];
const TEXT_TYPES: &[(i64, &str)] = &[(0, "String")];

const ITEM_TEMPLATE: &[Option<&str>] = &[
    Some("3"),
    Some("{\"U\"}"),
    Some("{4,0,{0},\"\",-1,-1,1,0,\"\"}"),
    None,
    None,
    None,
    Some("{4,4,{0},4}"),
    Some("{4,4,{0},4}"),
    Some("{4,4,{0},4}"),
    Some("{8,3,0,1,100}"),
    Some("0"),
    Some("00010101000000"),
    Some("{0}"),
    Some("0"),
    Some("0"),
    Some("\"\""),
    None,
    Some("{3,0,{0},1,1,0,48312c09-257f-4b29-b280-284dd89efc1e}"),
    Some("0"),
    Some("0"),
    Some("3"),
];

struct W<'a> {
    w: XmlWriter,
    read: Read<'a>,
    lookup: &'a dyn Lookup,
}

impl W<'_> {
    fn pl(&mut self, tag: &str, text: &str) {
        self.w.leaf(&format!("pl:{tag}"), Some(text), &[]);
    }
    fn chart(&mut self, tag: &str, text: &str) {
        self.w.leaf(tag, Some(text), &[("xmlns", CHART_NS)]);
    }
    fn color(&mut self, tag: &str, c: &Node) -> R<()> {
        let color = Color::graph(c, self.read, self.lookup, FORM_DECLARED, None)?;
        color.write(&mut self.w, tag, Allocation::Native)
    }
    fn chart_color(&mut self, tag: &str, c: &Node) -> R<()> {
        let color = Color::graph(c, self.read, self.lookup, FORM_DECLARED, None)?;
        let text = color.pieces().concat();
        self.chart(tag, &text);
        Ok(())
    }
    fn font(&mut self, tag: &str, f: &Node) -> R<()> {
        let font = Font::lookup(
            self.read.list(f)?,
            self.read,
            FontGrammar::Graph,
            self.lookup,
            true,
        )?;
        font.write(&mut self.w, tag)
    }
    fn lstr(&mut self, tag: &str, x: &Node) -> R<()> {
        LocalStrings::read(x, self.read, Grammar::Graph)?.write(&mut self.w, tag, "v8")
    }
    fn line(&mut self, tag: &str, ln: &Node) -> R<()> {
        let read = self.read;
        let l = read.list(ln)?;
        if l.len() != 8 {
            return Err(read.semantic("planner data", || {
                format!("planner line of {} values", l.len())
            }));
        }
        for (i, want) in [
            (0, "4"),
            (1, "0"),
            (2, "{0}"),
            (5, "0"),
            (6, "e5cabe59-d992-4d31-8086-3116931aff81"),
            (7, "0"),
        ] {
            expect(read, read.at(l, i)?, want, &format!("line value {i}"))?;
        }
        let width = number(read, read.at(l, 4)?)?;
        let gap = flag(read.at(l, 7)?);
        let style = *read.at(CHART_LINE, read.int(read.at(l, 3)?)?)?;
        self.w.open(tag, &[("width", width), ("gap", gap)]);
        self.w.leaf(
            "v8ui:style",
            Some(style),
            &[("xsi:type", "v8ui:ChartLineType")],
        );
        self.w.close(tag);
        Ok(())
    }
    fn border(&mut self, tag: &str, r: &Node) -> R<()> {
        let read = self.read;
        let l = read.list(r)?;
        if l.len() != 7 {
            return Err(read.semantic("planner data", || {
                format!("planner border of {} values", l.len())
            }));
        }
        for (i, want) in [
            (0, "3"),
            (1, "0"),
            (2, "{0}"),
            (5, "0"),
            (6, "48312c09-257f-4b29-b280-284dd89efc1e"),
        ] {
            expect(read, read.at(l, i)?, want, &format!("border value {i}"))?;
        }
        let width = number(read, read.at(l, 4)?)?;
        let style = code(read, BORDER, read.at(l, 3)?, "border")?;
        self.w.open(tag, &[("width", width)]);
        self.w.leaf(
            "v8ui:style",
            Some(style),
            &[("xsi:type", "v8ui:ControlBorderType")],
        );
        self.w.close(tag);
        Ok(())
    }
}

fn flag(v: &Node) -> &'static str {
    if v.text() == Some("1") {
        "true"
    } else {
        "false"
    }
}

fn code(read: Read<'_>, table: &[(i64, &'static str)], x: &Node, what: &str) -> R<&'static str> {
    let k = read.int(x)?;
    table
        .iter()
        .find(|(c, _)| *c == k)
        .map(|(_, n)| *n)
        .ok_or_else(|| read.semantic("planner data", || format!("planner {what} {k}")))
}

fn date(read: Read<'_>, x: &Node) -> R<String> {
    let t = read.scalar(x)?;
    if t.len() != 14 || !t.bytes().all(|c| c.is_ascii_digit()) {
        return Err(read.semantic("planner data", || format!("planner date {t}")));
    }
    let p = |a: usize, b: usize| t.get(a..b).unwrap_or_default();
    Ok(format!(
        "{}-{}-{}T{}:{}:{}",
        p(0, 4),
        p(4, 6),
        p(6, 8),
        p(8, 10),
        p(10, 12),
        p(12, 14)
    ))
}

fn expect(read: Read<'_>, x: &Node, want: &str, what: &str) -> R<()> {
    if brace::to_compact(x) == want {
        Ok(())
    } else {
        Err(read.semantic("planner data", || {
            format!("planner {what} {}", brace::to_compact(x))
        }))
    }
}

fn number<'n>(read: Read<'_>, x: &'n Node) -> R<&'n str> {
    let t = read.scalar(x)?;
    if t.is_empty() || !t.bytes().all(|c| c.is_ascii_digit()) {
        return Err(read.semantic("planner data", || format!("planner number {t}")));
    }
    Ok(t)
}

fn write_item(o: &mut W<'_>, item: &Node) -> R<()> {
    let read = o.read;
    let it = read.list(item)?;
    if it.len() != ITEM_TEMPLATE.len() {
        return Err(read.semantic("planner data", || {
            format!("planner item of {} values", it.len())
        }));
    }
    for (i, (x, want)) in it.iter().zip(ITEM_TEMPLATE).enumerate() {
        if let Some(want) = want {
            expect(read, x, want, &format!("item value {i}"))?;
        }
    }
    let at = |i: i64| read.at(it, i);
    let text = read.scalar(at(5)?)?;
    o.w.open("pl:item", &[]);
    o.w.leaf("pl:value", None, &[("xsi:nil", "true")]);
    o.pl("text", text);
    o.w.leaf("pl:tooltip", Some(""), &[]);
    o.pl("begin", &date(read, at(3)?)?);
    o.pl("end", &date(read, at(4)?)?);
    o.pl("borderColor", "auto");
    o.pl("backColor", "auto");
    o.pl("textColor", "auto");
    o.w.leaf("pl:font", None, &[("kind", "AutoFont")]);
    o.w.leaf("pl:dimensionValues", Some(""), &[]);
    o.pl("replacementDate", "0001-01-01T00:00:00");
    o.pl("deleted", "false");
    o.pl("id", read.scalar(at(16)?)?);
    o.pl("textFormatted", "false");
    o.border("pl:border", at(17)?)?;
    o.pl("editMode", "EnableEdit");
    o.w.close("pl:item");
    Ok(())
}

fn write_time_scale(o: &mut W<'_>, ts: &Node) -> R<()> {
    let read = o.read;
    let s = read.list(ts)?;
    expect(read, read.at(s, 0)?, "3", "time scale version")?;
    let levels = usize::try_from(read.int(read.at(s, 2)?)?).unwrap_or(usize::MAX);
    if s.len() != levels.saturating_add(7) {
        return Err(read.semantic("planner data", || {
            format!("planner time scale of {} values", s.len())
        }));
    }
    o.w.open("pl:timeScale", &[]);
    o.chart(
        "placement",
        code(read, PLACEMENTS, read.at(s, 1)?, "time scale placement")?,
    );
    for level in s.get(3..3 + levels).unwrap_or_default() {
        write_level(o, level)?;
    }
    let tail = s.get(3 + levels..).unwrap_or_default();
    let at = |i: i64| read.at(tail, i);
    o.chart("transparent", flag(at(0)?));
    o.chart_color("backColor", at(1)?)?;
    o.chart_color("textColor", at(2)?)?;
    o.chart("currentLevel", number(read, at(3)?)?);
    o.w.close("pl:timeScale");
    Ok(())
}

fn write_level(o: &mut W<'_>, level: &Node) -> R<()> {
    let read = o.read;
    let l = read.list(level)?;
    if l.len() != 12 {
        return Err(read.semantic("planner data", || {
            format!("planner time scale level of {} values", l.len())
        }));
    }
    let at = |i: i64| read.at(l, i);
    expect(read, at(0)?, "8", "time scale level version")?;
    expect(read, at(8)?, "{0,{1,0,0}}", "time scale labels")?;
    o.w.open("level", &[("xmlns", CHART_NS)]);
    o.w.leaf(
        "measure",
        Some(code(read, UNITS, at(1)?, "time scale unit")?),
        &[],
    );
    o.w.leaf("interval", Some(number(read, at(2)?)?), &[]);
    o.w.leaf("show", Some(flag(at(3)?)), &[]);
    o.line("line", at(4)?)?;
    o.color("scaleColor", at(5)?)?;
    o.w.leaf(
        "dayFormatRule",
        Some(code(read, DAY_FORMATS, at(6)?, "day format")?),
        &[],
    );
    o.lstr("format", at(7)?)?;
    o.w.open("labels", &[]);
    o.w.leaf("ticks", Some("0"), &[]);
    o.w.close("labels");
    o.color("backColor", at(9)?)?;
    o.color("textColor", at(10)?)?;
    o.w.leaf("showPereodicalLabels", Some(flag(at(11)?)), &[]);
    o.w.close("level");
    Ok(())
}

pub(crate) fn decodes(value: &Node) -> bool {
    settings_lines(&crate::Configuration::default(), value, 0).is_ok()
}

pub(crate) fn settings_lines(cfg: &dyn Lookup, value: &Node, depth: usize) -> R<Vec<String>> {
    let read = Read::new(Allocation::Native);
    let v = read.list(value)?;
    let body = read.list(read.at(v, 2)?)?;
    expect(read, read.at(body, 0)?, "8", "version")?;
    let items = usize::try_from(read.int(read.at(body, 1)?)?).unwrap_or(usize::MAX);
    let fields = body.get(items.saturating_add(2)..).unwrap_or_default();
    if fields.len() != 31 {
        return Err(read.semantic("planner data", || {
            format!("planner of {} fields after its items", fields.len())
        }));
    }
    let mut o = W {
        w: XmlWriter::new(depth),
        read,
        lookup: cfg,
    };
    o.w.open(
        "Settings",
        &[("xmlns:pl", PLANNER_NS), ("xsi:type", "pl:Planner")],
    );
    for item in body.get(2..items.saturating_add(2)).unwrap_or_default() {
        write_item(&mut o, item)?;
    }
    let f = |i: i64| read.at(fields, i);
    expect(read, f(0)?, "0", "dimensions")?;
    expect(read, f(17)?, "1", "value 17")?;
    expect(read, f(19)?, "0", "value 19")?;
    o.color("pl:borderColor", f(1)?)?;
    o.color("pl:backColor", f(3)?)?;
    o.color("pl:textColor", f(2)?)?;
    o.color("pl:lineColor", f(4)?)?;
    o.font("pl:font", f(5)?)?;
    o.pl("beginOfRepresentationPeriod", &date(read, f(6)?)?);
    o.pl("endOfRepresentationPeriod", &date(read, f(7)?)?);
    o.pl("alignElementsOfTimeScale", flag(f(8)?));
    o.pl("displayTimeScaleWrapHeaders", flag(f(9)?));
    o.pl("displayWrapHeaders", flag(f(10)?));
    o.lstr("pl:timeScaleWrapHeadersFormat", f(11)?)?;
    o.pl(
        "periodicVariantUnit",
        code(read, UNITS, f(12)?, "periodic variant unit")?,
    );
    o.pl("periodicVariantRepetition", number(read, f(13)?)?);
    o.pl("timeScaleWrapBeginIndent", number(read, f(14)?)?);
    o.pl("timeScaleWrapEndIndent", number(read, f(15)?)?);
    write_time_scale(&mut o, f(16)?)?;
    let period = read.list(f(18)?)?;
    if period.len() != 4 {
        return Err(read.semantic("planner data", || "planner period".to_string()));
    }
    expect(read, read.at(period, 0)?, "1", "period version")?;
    expect(read, read.at(period, 3)?, "0", "period value 3")?;
    o.w.open("pl:period", &[]);
    o.pl("begin", &date(read, read.at(period, 1)?)?);
    o.pl("end", &date(read, read.at(period, 2)?)?);
    o.w.close("pl:period");
    o.pl("displayCurrentDate", flag(f(20)?));
    o.pl(
        "itemsTimeRepresentation",
        code(read, ITEMS_TIME, f(21)?, "items time")?,
    );
    o.pl(
        "itemsBehaviorWhenSpaceInsufficient",
        code(read, ITEMS_BEHAVIOR, f(22)?, "items behavior")?,
    );
    o.pl("autoMinColumnWidth", flag(f(23)?));
    o.pl("autoMinRowHeight", flag(f(24)?));
    o.pl("minColumnWidth", number(read, f(25)?)?);
    o.pl("minRowHeight", number(read, f(26)?)?);
    o.pl("fixDimensionsHeader", code(read, FIX, f(27)?, "fix")?);
    o.pl("fixTimeScaleHeader", code(read, FIX, f(28)?, "fix")?);
    o.border("pl:border", f(29)?)?;
    o.pl(
        "newItemsTextType",
        code(read, TEXT_TYPES, f(30)?, "text type")?,
    );
    o.w.close("Settings");
    Ok(o.w.text().split("\r\n").map(str::to_string).collect())
}
