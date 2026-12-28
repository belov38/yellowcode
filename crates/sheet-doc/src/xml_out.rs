use crate::model::{Format, FormatItem, Sheet};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::rc::Rc;

pub type Shown<'a> = &'a dyn Fn(u32, u32) -> Option<String>;

pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(c),
        }
    }
    out
}

#[derive(Default)]
struct Tables {
    formats: Vec<Rc<Format>>,
    fonts: Vec<String>,
    lines: Vec<String>,
}

impl Tables {
    fn format(&mut self, f: &Rc<Format>) -> usize {
        if let Some(i) = self
            .formats
            .iter()
            .position(|g| Rc::ptr_eq(g, f) || **g == **f)
        {
            return i + 1;
        }
        for (_, item) in &f.items {
            match item {
                FormatItem::Font(raw) if !self.fonts.contains(raw) => self.fonts.push(raw.clone()),
                FormatItem::Line(raw) if !self.lines.contains(raw) => self.lines.push(raw.clone()),
                _ => {}
            }
        }
        self.formats.push(f.clone());
        self.formats.len()
    }

    fn format_of(&mut self, f: Option<&Rc<Format>>) -> usize {
        f.map_or(0, |f| self.format(f))
    }

    fn write_format(&self, out: &mut String, f: &Format) {
        out.push_str("<format>");
        for (name, item) in &f.items {
            match item {
                FormatItem::Raw(raw) => out.push_str(raw),
                FormatItem::Font(raw) => {
                    let i = self.fonts.iter().position(|x| x == raw).unwrap_or(0);
                    let _ = write!(out, "<{name}>{i}</{name}>");
                }
                FormatItem::Line(raw) => {
                    let i = self.lines.iter().position(|x| x == raw).unwrap_or(0);
                    let _ = write!(out, "<{name}>{i}</{name}>");
                }
            }
        }
        out.push_str("</format>");
    }
}

pub(crate) struct Wire<'a> {
    pub values: &'a dyn Fn(u32, u32) -> Option<(&'static str, String)>,
    pub objects: &'a dyn Fn(usize) -> Option<String>,
}

fn write_bands(body: &mut String, t: &mut Tables, sheet: &Sheet, wire: Option<&Wire>, call: bool) {
    for (name, cell) in crate::settings::BANDS.iter().zip(&sheet.settings.bands) {
        let Some(cell) = cell else {
            continue;
        };
        let mut row = crate::model::Row::default();
        row.cells.insert(0, cell.clone());
        let mut inner = String::new();
        write_cells(&mut inner, t, 0, &row, &|_, _| None, wire, call, true);
        let inner = inner
            .strip_prefix("<c>")
            .and_then(|x| x.strip_suffix("</c>"))
            .unwrap_or_default();
        let zero = if cell.fmt.is_none() && !inner.starts_with("<f>") {
            "<f>0</f>"
        } else {
            ""
        };
        let _ = write!(body, "<{name}>{zero}{inner}</{name}>");
    }
}

pub fn write(sheet: &Sheet, shown: Shown) -> String {
    write_mode(sheet, shown, None)
}

fn wire_tables(sheet: &Sheet) -> Tables {
    let mut t = Tables::default();
    if sheet.composed {
        if let Some(f) = &sheet.default_format {
            t.format(f);
        }
        for row in sheet.rows.values() {
            if let Some(f) = &row.fmt {
                t.format(f);
            }
            for cell in row.cells.values() {
                if let Some(f) = &cell.fmt {
                    t.format(f);
                }
            }
        }
        let width_only = |f: &Format| f.items.iter().all(|(n, _)| n == "width");
        for pass in [false, true] {
            for set in &sheet.columns {
                for f in set.default.iter().chain(set.items.values()) {
                    if width_only(f) == pass {
                        t.format(f);
                    }
                }
            }
        }
        for d in &sheet.drawing_places {
            t.format_of(d.fmt.as_ref());
        }
        return t;
    }
    for set in &sheet.columns {
        if let Some(f) = &set.default {
            t.format(f);
        }
        for f in set.items.values() {
            t.format(f);
        }
    }
    for row in sheet.rows.values() {
        if let Some(f) = &row.fmt {
            t.format(f);
        }
        for cell in row.cells.values() {
            if let Some(f) = &cell.fmt {
                t.format(f);
            }
        }
    }
    if let Some(f) = &sheet.default_format {
        let d = t.format(f);
        if d > 1 {
            t.formats.swap(0, d - 1);
        }
    }
    t
}

fn skeleton(sheet: &Sheet, r: u32, row: &crate::model::Row) -> bool {
    let Some(n) = sheet
        .content_rows
        .filter(|_| sheet.composed && !sheet.whole)
    else {
        return false;
    };
    r >= n
        && if row.cells.is_empty() {
            row.fmt.is_none() && row.columns_id.is_some()
        } else {
            no_gap(row)
        }
}

fn no_gap(row: &crate::model::Row) -> bool {
    row.cells.keys().zip(0u32..).all(|(c, i)| *c == i)
}

fn same_format(a: &Option<Rc<Format>>, b: &Option<Rc<Format>>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => Rc::ptr_eq(x, y) || **x == **y,
        (None, None) => true,
        _ => false,
    }
}

pub(crate) fn row_contents(
    sheet: &Sheet,
    shown: Shown,
    wire: &Wire,
) -> BTreeMap<u32, Option<String>> {
    let mut t = wire_tables(sheet);
    let mut out = BTreeMap::new();
    for (r, row) in &sheet.rows {
        if row.cells.is_empty() {
            out.insert(*r, Some("<row/>".to_string()));
            continue;
        }
        if !no_gap(row) {
            out.insert(*r, None);
            continue;
        }
        let mut body = String::from("<row>");
        write_cells(&mut body, &mut t, *r, row, shown, Some(wire), false, true);
        body.push_str("</row>");
        let body = body.replace("<t></t>", "<h>true</h>");
        let body = body.replace("&quot;", "\"");
        out.insert(*r, (!body.contains("<v8:")).then_some(body));
    }
    out
}

fn plain_empty(row: &crate::model::Row) -> bool {
    row.cells.is_empty() && row.fmt.is_none() && row.columns_id.is_none()
}

#[allow(clippy::too_many_arguments)]
fn write_cells(
    body: &mut String,
    t: &mut Tables,
    r: u32,
    row: &crate::model::Row,
    shown: Shown,
    wire: Option<&Wire>,
    call: bool,
    flat: bool,
) {
    let mut prev: Option<u32> = None;
    for (c, cell) in &row.cells {
        body.push_str("<c>");
        if !flat {
            if prev.map_or(*c != 0, |p| p + 1 != *c) {
                let _ = write!(body, "<i>{c}</i>");
            }
            body.push_str("<c>");
        }
        prev = Some(*c);
        if let Some(f) = &cell.fmt {
            let n = t.format(f);
            let _ = write!(body, "<f>{n}</f>");
        } else if (wire.is_some() || call) && cell.zero_format {
            body.push_str("<f>0</f>");
        }
        let value = wire.and_then(|w| (w.values)(r, *c));
        let text = shown(r, *c);
        match (&text, cell.text.as_slice()) {
            _ if value.is_some() => {}
            _ if cell.markup.is_some() && flat => {
                let _ = write!(
                    body,
                    "<ft>true</ft><t>{}</t>",
                    esc(cell.markup.as_deref().unwrap_or(""))
                );
            }
            _ if cell.markup.is_some() => {
                let _ = write!(
                    body,
                    "<tf>{}</tf>",
                    esc(cell.markup.as_deref().unwrap_or(""))
                );
            }
            (None, [(l, content)]) if wire.is_some() && !l.is_empty() => {
                let _ = write!(body, "<t>{}</t>", esc(content));
            }
            (Some(s), _) if !s.is_empty() => {
                let _ = write!(body, "<t>{}</t>", esc(s));
            }
            (None, []) if call && cell.empty_text && cell.formatted.is_empty() => {
                body.push_str("<tl/>");
            }
            (Some(_), _) | (None, []) => {}
            (None, items) if items.iter().all(|(l, _)| l.is_empty()) => {
                let s: String = items.iter().map(|(_, c)| c.as_str()).collect();
                let _ = write!(body, "<t>{}</t>", esc(&s));
            }
            (None, items) => {
                body.push_str("<tl>");
                for (l, content) in items {
                    let _ = write!(
                        body,
                        "<v8:item><v8:lang>{}</v8:lang><v8:content>{}</v8:content></v8:item>",
                        esc(l),
                        esc(content)
                    );
                }
                body.push_str("</tl>");
            }
        }
        if call && !cell.formatted.is_empty() && value.is_none() && text.is_none() {
            body.push_str("<tfl>");
            for (l, content) in &cell.formatted {
                if l.is_empty() {
                    let _ = write!(
                        body,
                        "<v8:item><v8:lang/><v8:content>{}</v8:content></v8:item>",
                        esc(content)
                    );
                } else {
                    let _ = write!(
                        body,
                        "<v8:item><v8:lang>{}</v8:lang><v8:content>{}</v8:content></v8:item>",
                        esc(l),
                        esc(content)
                    );
                }
            }
            body.push_str("</tfl>");
        }
        if let Some(n) = cell.details_id {
            let _ = write!(body, "<r>{n}</r>");
        }
        if let Some(p) = &cell.parameter {
            let _ = write!(body, "<parameter>{}</parameter>", esc(p));
        }
        if let Some(p) = &cell.detail_parameter {
            let _ = write!(body, "<detailParameter>{}</detailParameter>", esc(p));
        }
        if let Some(p) = &cell.picture_parameter {
            let _ = write!(body, "<pictureParameter>{}</pictureParameter>", esc(p));
        }
        if let Some((ty, v)) = &value {
            let _ = write!(body, "<v xsi:type=\"{ty}\">{}</v>", esc(v));
        } else if let Some(v) = &cell.raw_value {
            body.push_str(v);
        }
        body.push_str(if flat { "</c>" } else { "</c></c>" });
    }
}

pub(crate) fn write_call(sheet: &Sheet, shown: Shown, old_rows: bool) -> String {
    write_with(sheet, shown, None, true, old_rows)
}

pub(crate) fn write_mode(sheet: &Sheet, shown: Shown, wire: Option<&Wire>) -> String {
    write_with(sheet, shown, wire, false, false)
}

fn write_with(
    sheet: &Sheet,
    shown: Shown,
    wire: Option<&Wire>,
    call: bool,
    old_rows: bool,
) -> String {
    let mut t = if wire.is_some() {
        wire_tables(sheet)
    } else {
        Tables::default()
    };
    let mut body = String::new();
    if let Some(l) = &sheet.languages {
        body.push_str(l);
    }
    if let Some(l) = sheet.settings.language.as_deref().filter(|l| !l.is_empty()) {
        let _ = write!(body, "<languageCode>{}</languageCode>", esc(l));
    }
    for (k, set) in sheet.columns.iter().enumerate() {
        let kept = sheet.composed && k == 0 && sheet.columns.len() > 1;
        if !kept
            && set.id.is_none()
            && set.size == 0
            && set.items.is_empty()
            && set.default.is_none()
        {
            continue;
        }
        body.push_str("<columns>");
        if let Some(id) = &set.id {
            let _ = write!(body, "<id>{}</id>", esc(id));
        }
        let _ = write!(body, "<size>{}</size>", set.size);
        if let Some(f) = &set.default {
            let n = t.format(f);
            let _ = write!(
                body,
                "<columnsItem><index>-1</index><column><formatIndex>{n}</formatIndex></column></columnsItem>"
            );
        }
        for (i, f) in &set.items {
            let n = t.format(f);
            let _ = write!(
                body,
                "<columnsItem><index>{i}</index><column><formatIndex>{n}</formatIndex></column></columnsItem>"
            );
        }
        body.push_str("</columns>");
    }
    let rows: Vec<(&u32, &crate::model::Row)> = sheet.rows.iter().collect();
    let mut k = 0;
    while let Some(&(r, row)) = rows.get(k) {
        k += 1;
        if skeleton(sheet, *r, row) {
            let mut to = *r;
            while let Some((n, next)) = rows.get(k)
                && **n == to + 1
                && skeleton(sheet, **n, next)
                && next.columns_id == row.columns_id
                && same_format(&row.fmt, &next.fmt)
            {
                to += 1;
                k += 1;
            }
            let _ = write!(body, "<rowsItem><index>{r}</index>");
            if to > *r {
                let _ = write!(body, "<indexTo>{to}</indexTo>");
            }
            body.push_str("<row>");
            if let Some(id) = &row.columns_id {
                let _ = write!(body, "<columnsID>{}</columnsID>", esc(id));
            }
            if let Some(f) = &row.fmt {
                let n = t.format(f);
                let _ = write!(body, "<formatIndex>{n}</formatIndex>");
            }
            body.push_str("</row></rowsItem>");
            continue;
        }
        if wire.is_some() && plain_empty(row) {
            let mut to = *r;
            while let Some((n, next)) = rows.get(k)
                && **n == to + 1
                && plain_empty(next)
            {
                to += 1;
                k += 1;
            }
            if to > *r {
                let _ = write!(
                    body,
                    "<rowsItem><index>{r}</index><indexTo>{to}</indexTo><row><empty>true</empty></row></rowsItem>"
                );
                continue;
            }
        }
        if call && old_rows && !sheet.composed && row.cells.is_empty() {
            if row.fmt.is_none() && row.columns_id.is_none() {
                continue;
            }
            let mut to = *r;
            while let Some((n, next)) = rows.get(k)
                && **n == to + 1
                && next.cells.is_empty()
                && next.columns_id == row.columns_id
                && same_format(&row.fmt, &next.fmt)
            {
                to += 1;
                k += 1;
            }
            let _ = write!(body, "<rowsItem><index>{r}</index>");
            if to > *r {
                let _ = write!(body, "<indexTo>{to}</indexTo>");
            }
            body.push_str("<row>");
            if let Some(id) = &row.columns_id {
                let _ = write!(body, "<columnsID>{}</columnsID>", esc(id));
            }
            if let Some(f) = &row.fmt {
                let n = t.format(f);
                let _ = write!(body, "<formatIndex>{n}</formatIndex>");
            }
            body.push_str("<empty>true</empty></row></rowsItem>");
            continue;
        }
        if sheet.composed && row.cells.is_empty() {
            let same = |a: &crate::model::Row, b: &crate::model::Row| {
                b.cells.is_empty()
                    && a.columns_id == b.columns_id
                    && match (&a.fmt, &b.fmt) {
                        (Some(x), Some(y)) => Rc::ptr_eq(x, y) || **x == **y,
                        (None, None) => true,
                        _ => false,
                    }
            };
            let mut to = *r;
            if row.fmt.is_some() {
                while let Some((n, next)) = rows.get(k)
                    && **n == to + 1
                    && same(row, next)
                {
                    to += 1;
                    k += 1;
                }
            }
            let _ = write!(body, "<rowsItem><index>{r}</index>");
            if to > *r {
                let _ = write!(body, "<indexTo>{to}</indexTo>");
            }
            body.push_str("<row>");
            if let Some(id) = &row.columns_id {
                let _ = write!(body, "<columnsID>{}</columnsID>", esc(id));
            }
            if let Some(f) = &row.fmt {
                let n = t.format(f);
                let _ = write!(body, "<formatIndex>{n}</formatIndex><empty>true</empty>");
            }
            body.push_str("</row></rowsItem>");
            continue;
        }
        let _ = write!(body, "<rowsItem><index>{r}</index><row>");
        if let Some(id) = &row.columns_id {
            let _ = write!(body, "<columnsID>{}</columnsID>", esc(id));
        }
        if let Some(f) = &row.fmt {
            let n = t.format(f);
            let _ = write!(body, "<formatIndex>{n}</formatIndex>");
        }
        if row.cells.is_empty() && row.fmt.is_none() {
            body.push_str("<empty>true</empty>");
        }
        write_cells(&mut body, &mut t, *r, row, shown, wire, call, false);
        body.push_str("</row></rowsItem>");
    }
    let others = |name: &str, out: &mut String| {
        for (n, raw) in &sheet.other {
            if n == name {
                out.push_str(raw);
            }
        }
    };
    others("drawing", &mut body);
    for d in &sheet.pictures {
        let n = t.format_of(d.place.fmt.as_ref());
        let p = &d.place;
        let _ = write!(
            body,
            "<drawing><drawingType>Picture</drawingType><id>{}</id><formatIndex>{n}</formatIndex>\
<beginRow>{}</beginRow><beginRowOffset>{}</beginRowOffset><endRow>{}</endRow><endRowOffset>{}</endRowOffset>\
<beginColumn>{}</beginColumn><beginColumnOffset>{}</beginColumnOffset><endColumn>{}</endColumn><endColumnOffset>{}</endColumnOffset>\
<autoSize>{}</autoSize><pictureSize>{}</pictureSize><zOrder>{}</zOrder><pictureIndex>{}</pictureIndex></drawing>",
            d.id,
            p.begin_row,
            p.begin_row_offset,
            p.end_row,
            p.end_row_offset,
            p.begin_col,
            p.begin_col_offset,
            p.end_col,
            p.end_col_offset,
            d.auto_size,
            esc(&d.picture_size),
            d.z_order,
            d.picture_index
        );
    }
    if sheet.composed
        && let Some(w) = wire
    {
        for (i, d) in sheet.drawing_places.iter().enumerate() {
            let Some(object) = (w.objects)(i) else {
                continue;
            };
            let n = t.format_of(d.fmt.as_ref());
            let _ = write!(
                body,
                "<drawing><drawingType>Chart</drawingType><id>{}</id><formatIndex>{n}</formatIndex>\
<beginRow>{}</beginRow><beginRowOffset>{}</beginRowOffset><endRow>{}</endRow><endRowOffset>{}</endRowOffset>\
<beginColumn>{}</beginColumn><beginColumnOffset>{}</beginColumnOffset><endColumn>{}</endColumn><endColumnOffset>{}</endColumnOffset>\
<autoSize>false</autoSize><pictureSize>Stretch</pictureSize><zOrder>{}</zOrder>{object}</drawing>",
                i + 1,
                d.begin_row,
                d.begin_row_offset,
                d.end_row,
                d.end_row_offset,
                d.begin_col,
                d.begin_col_offset,
                d.end_col,
                d.end_col_offset,
                i + 1
            );
        }
    }
    write_bands(&mut body, &mut t, sheet, wire, call);
    sheet.settings.write_totals(&mut body);
    if sheet.template_mode && wire.is_none() {
        body.push_str("<templateMode>true</templateMode>");
    }
    if let Some(f) = &sheet.default_format {
        let n = t.format(f);
        let _ = write!(body, "<defaultFormatIndex>{n}</defaultFormatIndex>");
    }
    let _ = write!(body, "<height>{}</height>", sheet.height);
    if let Some(max) = sheet.row_groups.iter().map(|g| g.level).max() {
        let _ = write!(body, "<vgLevels>{}</vgLevels>", max + 1);
    }
    if sheet.composed && sheet.whole {
        others("vgLevels", &mut body);
        let _ = write!(body, "<vgRows>{}</vgRows>", sheet.height);
        others("vg", &mut body);
    } else if call && !sheet.other.iter().any(|(n, _)| n == "vgRows") {
        let _ = write!(body, "<vgRows>{}</vgRows>", sheet.height);
    } else {
        others("vgRows", &mut body);
    }
    if !(sheet.composed && sheet.whole) {
        others("vgLevels", &mut body);
        others("vg", &mut body);
    }
    for g in &sheet.row_groups {
        let _ = write!(body, "<vg><b>{}</b>", g.start);
        if g.end != g.start {
            let _ = write!(body, "<e>{}</e>", g.end);
        }
        if let Some((lang, text)) = &g.title {
            let _ = write!(
                body,
                "<t><v8:item><v8:lang>{}</v8:lang><v8:content>{}</v8:content></v8:item></t>",
                esc(lang),
                esc(text)
            );
        }
        if g.collapsed {
            body.push_str("<o>false</o>");
        }
        body.push_str("</vg>");
    }
    for m in &sheet.merges {
        let at = |v: Option<u32>| v.map_or(-1, i64::from);
        let _ = write!(body, "<merge><r>{}</r><c>{}</c>", at(m.row), at(m.col));
        if m.height > 0 {
            let _ = write!(body, "<h>{}</h>", m.height);
        }
        if m.width > 0 {
            let _ = write!(body, "<w>{}</w>", m.width);
        }
        body.push_str("</merge>");
    }
    let drawing_name = |name: &str, id: u32| {
        format!(
            "<namedItem xsi:type=\"NamedItemDrawing\"><name>{}</name><drawingID>{id}</drawingID></namedItem>",
            esc(name)
        )
    };
    let mut drawing_names: Vec<(&str, u32)> = sheet
        .pictures
        .iter()
        .filter_map(|d| d.name.as_deref().map(|n| (n, d.id)))
        .collect();
    drawing_names.sort_by_cached_key(|(n, _)| bsl_prim::fold_name(n));
    if !call {
        for (name, id) in drawing_names.drain(..) {
            body.push_str(&drawing_name(name, id));
        }
    }
    for n in &sheet.named {
        while let Some(&(name, id)) = drawing_names.first()
            && bsl_prim::fold_name(name) <= bsl_prim::fold_name(&n.name)
        {
            body.push_str(&drawing_name(name, id));
            drawing_names.remove(0);
        }
        let a = &n.area;
        let (top, bottom) = if a.has_rows() {
            (i64::from(a.top), i64::from(a.bottom))
        } else {
            (-1, -1)
        };
        let (left, right) = if a.has_columns() {
            (i64::from(a.left), i64::from(a.right))
        } else {
            (-1, -1)
        };
        let _ = write!(
            body,
            "<namedItem xsi:type=\"NamedItemCells\"><name>{}</name><area><type>{}</type><beginRow>{top}</beginRow>\
             <endRow>{bottom}</endRow><beginColumn>{left}</beginColumn><endColumn>{right}</endColumn>",
            esc(&n.name),
            a.kind.xml()
        );
        if let Some(id) = &a.columns_id {
            let _ = write!(body, "<columnsID>{}</columnsID>", esc(id));
        }
        body.push_str("</area></namedItem>");
    }
    for (name, id) in drawing_names {
        body.push_str(&drawing_name(name, id));
    }
    others("namedItem", &mut body);
    sheet.settings.write_print(&mut body);
    if sheet.settings.view.is_none() {
        others("viewSettings", &mut body);
    } else {
        sheet.settings.write_view(&mut body);
    }
    for l in &t.lines {
        body.push_str(l);
    }
    for f in &t.fonts {
        body.push_str(f);
    }
    for f in &t.formats {
        t.write_format(&mut body, f);
    }
    if !call {
        for d in &sheet.pictures {
            let i = d.picture_index.saturating_sub(1);
            match &d.picture {
                Some(p) => {
                    let _ = write!(
                        body,
                        "<picture><index>{i}</index><picture{}>{}</picture></picture>",
                        crate::picture_attrs(p.transparent, p.pixel),
                        crate::wrapped_base64(&p.data)
                    );
                }
                None => {
                    let _ = write!(body, "<picture><index>{i}</index><picture/></picture>");
                }
            }
        }
    }
    for (n, raw) in &sheet.other {
        if !matches!(
            n.as_str(),
            "drawing" | "vgRows" | "vgLevels" | "vg" | "namedItem" | "viewSettings"
        ) {
            body.push_str(raw);
        }
    }
    sheet.settings.write_last(&mut body);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<document {}>{body}</document>",
        crate::model::NAMESPACES
    )
}
