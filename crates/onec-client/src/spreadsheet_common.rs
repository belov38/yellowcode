use roxmltree::Node;

const NS_SD: &str = "http://v8.1c.ru/8.2/data/spreadsheet";

const COMMON_NS: &str = "xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\"";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Name {
    sd: bool,
    prefix: Option<String>,
    local: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Elem {
    name: Name,
    attrs: Vec<(Name, String)>,
    kids: Vec<Kid>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kid {
    E(Elem),
    T(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SheetTree {
    kids: Vec<Elem>,
    pub(crate) modified: bool,
    hidden: Vec<(u32, Option<String>)>,
}

fn name_of(n: Node, ns: Option<&str>, local: &str) -> Result<Name, String> {
    match ns {
        Some(NS_SD) => Ok(Name {
            sd: true,
            prefix: None,
            local: local.to_string(),
        }),
        Some(uri) => {
            let prefix = n
                .lookup_prefix(uri)
                .ok_or_else(|| format!("no prefix of the namespace {uri}"))?;
            Ok(Name {
                sd: false,
                prefix: Some(prefix.to_string()),
                local: local.to_string(),
            })
        }
        None => Ok(Name {
            sd: false,
            prefix: None,
            local: local.to_string(),
        }),
    }
}

fn elem_of(n: Node) -> Result<Elem, String> {
    let name = name_of(n, n.tag_name().namespace(), n.tag_name().name())?;
    let mut attrs = Vec::new();
    for a in n.attributes() {
        let an = name_of(n, a.namespace(), a.name())?;
        let mut v = a.value().to_string();
        if a.name() == "ref"
            && a.namespace().is_none()
            && !v.starts_with('{')
            && let Some((p, l)) = v.split_once(':')
        {
            let uri = n
                .lookup_namespace_uri(Some(p))
                .ok_or_else(|| format!("no namespace of the prefix {p}"))?;
            v = format!("{{{uri}}}{l}");
        }
        attrs.push((an, v));
    }
    let mut kids = Vec::new();
    for c in n.children() {
        if c.is_element() {
            kids.push(Kid::E(elem_of(c)?));
        } else if let Some(t) = c.text().filter(|_| c.is_text()) {
            kids.push(Kid::T(ui_qname(n, t)));
        }
    }
    Ok(Elem { name, attrs, kids })
}

fn ui_qname(n: Node, t: &str) -> String {
    let Some((p, l)) = t.split_once(':') else {
        return t.to_string();
    };
    if l.is_empty() || !l.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return t.to_string();
    }
    match n.lookup_namespace_uri(Some(p)) {
        Some(uri) if uri.starts_with("http://v8.1c.ru/8.1/data/ui") => format!("{{{uri}}}{l}"),
        _ => t.to_string(),
    }
}

const VIEW_UNFIXED: &[&str] = &[
    "currentColumn",
    "currentRow",
    "scale",
    "showGrid",
    "showHeaders",
    "showNames",
    "showGroups",
    "showGroupsText",
    "showPageBreaks",
    "blackAndWhite",
    "fixationPointColumn",
    "fixationPointRow",
    "topFixationPointColumn",
    "topFixationPointRow",
    "screenBeginPointColumn",
    "screenBeginPointRow",
    "showNamedRowsAndColumns",
    "showNamedRowsAndColumnsText",
    "currentLanguage",
    "showComments",
];
const VIEW_FIXED: &[&str] = &[
    "currentColumn",
    "currentRow",
    "scale",
    "showGrid",
    "showHeaders",
    "showNames",
    "showGroups",
    "showGroupsText",
    "showPageBreaks",
    "blackAndWhite",
    "fixedColumn",
    "fixedRow",
    "fixationPointColumn",
    "fixationPointRow",
    "topFixationPointColumn",
    "topFixationPointRow",
    "screenBeginPointColumn",
    "screenBeginPointRow",
    "showNamedRowsAndColumns",
    "showNamedRowsAndColumnsText",
    "currentLanguage",
    "showComments",
];

fn esc_text(t: &str, out: &mut String) {
    for ch in t.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

fn esc_attr(t: &str, out: &mut String) {
    for ch in t.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

fn qname(n: &Name, out: &mut String) {
    if let (false, Some(p)) = (n.sd, &n.prefix) {
        out.push_str(p);
        out.push(':');
    }
    out.push_str(&n.local);
}

fn write(e: &Elem, out: &mut String) {
    out.push('<');
    qname(&e.name, out);
    for (n, v) in &e.attrs {
        out.push(' ');
        qname(n, out);
        out.push_str("=\"");
        esc_attr(v, out);
        out.push('"');
    }
    if e.kids.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    for k in &e.kids {
        match k {
            Kid::E(c) => write(c, out),
            Kid::T(t) => esc_text(t, out),
        }
    }
    out.push_str("</");
    qname(&e.name, out);
    out.push('>');
}

impl Elem {
    fn is(&self, local: &str) -> bool {
        self.name.sd && self.name.local == local
    }
    fn child(&self, local: &str) -> Option<&Elem> {
        self.kids.iter().find_map(|k| match k {
            Kid::E(e) if e.is(local) => Some(e),
            _ => None,
        })
    }
    fn child_mut(&mut self, local: &str) -> Option<&mut Elem> {
        self.kids.iter_mut().find_map(|k| match k {
            Kid::E(e) if e.is(local) => Some(e),
            _ => None,
        })
    }
    fn text(&self) -> String {
        self.kids
            .iter()
            .filter_map(|k| match k {
                Kid::T(t) => Some(t.as_str()),
                Kid::E(_) => None,
            })
            .collect()
    }
    fn number(&self, local: &str) -> Option<u32> {
        self.child(local).and_then(|c| c.text().trim().parse().ok())
    }
    fn leaf(local: &str, text: &str) -> Elem {
        Elem {
            name: Name {
                sd: true,
                prefix: None,
                local: local.to_string(),
            },
            attrs: Vec::new(),
            kids: vec![Kid::T(text.to_string())],
        }
    }
}

impl SheetTree {
    pub(crate) fn read(doc: Node) -> Result<SheetTree, String> {
        let kids = doc
            .children()
            .filter(Node::is_element)
            .map(elem_of)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SheetTree {
            kids,
            modified: false,
            hidden: Vec::new(),
        })
    }

    pub(crate) fn view_setting(&self, local: &str) -> Option<String> {
        let e = self
            .kids
            .iter()
            .find(|e| e.is("viewSettings"))?
            .child(local)?;
        Some(e.text().trim().to_string())
    }

    pub(crate) fn group_levels(&self) -> u32 {
        self.kids
            .iter()
            .find(|e| e.is("vgLevels"))
            .and_then(|e| e.text().trim().parse::<u32>().ok())
            .map_or(0, |n| n + 1)
    }

    fn groups(&self) -> Vec<(u32, u32, bool)> {
        self.kids
            .iter()
            .filter(|e| e.is("vg"))
            .map(|g| {
                let b = g.number("b").unwrap_or(0);
                let e = g.number("e").unwrap_or(b);
                let closed = g.child("o").is_some_and(|o| o.text().trim() == "false");
                (b, e, closed)
            })
            .collect()
    }

    pub(crate) fn row_hidden(&self, row: u32) -> bool {
        self.groups()
            .iter()
            .any(|(b, e, closed)| *closed && (*b..=*e).contains(&row))
    }

    pub(crate) fn show_level(&mut self, level: u32) -> Result<(), String> {
        let groups = self.groups();
        let depth = |i: usize| {
            let (b, e, _) = groups[i];
            1 + groups
                .iter()
                .enumerate()
                .filter(|(j, (b2, e2, _))| *j != i && *b2 <= b && e <= *e2 && (*b2, *e2) != (b, e))
                .count() as u32
        };
        let mut hidden_rows: Vec<u32> = Vec::new();
        let mut i = 0usize;
        for k in &mut self.kids {
            if !k.is("vg") {
                continue;
            }
            let closed = depth(i) > level;
            let (b, e, _) = groups[i];
            i += 1;
            let at = k
                .kids
                .iter()
                .position(|x| matches!(x, Kid::E(o) if o.is("o")));
            match (closed, at) {
                (true, Some(p)) => k.kids[p] = Kid::E(Elem::leaf("o", "false")),
                (true, None) => k.kids.push(Kid::E(Elem::leaf("o", "false"))),
                (false, Some(p)) => {
                    k.kids.remove(p);
                }
                (false, None) => {}
            }
            if closed {
                hidden_rows.extend(b..=e);
            }
        }
        let back: Vec<(u32, Option<String>)> = self
            .hidden
            .iter()
            .filter(|(r, _)| !hidden_rows.contains(r))
            .cloned()
            .collect();
        for (r, own) in &back {
            let row = self.row_mut(*r)?;
            let at = row
                .kids
                .iter()
                .position(|x| matches!(x, Kid::E(f) if f.is("formatIndex")));
            match (own, at) {
                (Some(f), Some(p)) => row.kids[p] = Kid::E(Elem::leaf("formatIndex", f)),
                (None, Some(p)) => {
                    row.kids.remove(p);
                }
                (_, None) => {}
            }
        }
        self.hidden.retain(|(r, _)| hidden_rows.contains(r));
        self.modified = true;
        if hidden_rows.is_empty() {
            return Ok(());
        }
        let index = self.hidden_format();
        for r in hidden_rows {
            let row = self.row_mut(r)?;
            let at = row
                .kids
                .iter()
                .position(|x| matches!(x, Kid::E(f) if f.is("formatIndex")));
            let own = at.and_then(|p| match &row.kids[p] {
                Kid::E(f) => Some(f.text()),
                Kid::T(_) => None,
            });
            match at {
                Some(p) => row.kids[p] = Kid::E(Elem::leaf("formatIndex", &index)),
                None => row
                    .kids
                    .insert(0, Kid::E(Elem::leaf("formatIndex", &index))),
            }
            if !self.hidden.iter().any(|(x, _)| *x == r) {
                self.hidden.push((r, own));
            }
        }
        Ok(())
    }

    fn hidden_format(&mut self) -> String {
        let is_hidden = |e: &Elem| matches!(e.kids.as_slice(), [Kid::E(h)] if h.is("hidden") && h.text().trim() == "true");
        let formats: Vec<usize> = (0..self.kids.len())
            .filter(|i| self.kids[*i].is("format"))
            .collect();
        if let Some(k) = formats.iter().position(|i| is_hidden(&self.kids[*i])) {
            return (k + 1).to_string();
        }
        let mut f = Elem::leaf("format", "");
        f.kids = vec![Kid::E(Elem::leaf("hidden", "true"))];
        let at = formats.last().map_or(self.kids.len(), |i| i + 1);
        self.kids.insert(at, f);
        (formats.len() + 1).to_string()
    }

    fn row_mut(&mut self, r: u32) -> Result<&mut Elem, String> {
        let item = self
            .kids
            .iter_mut()
            .find(|e| e.is("rowsItem") && e.number("index") == Some(r))
            .ok_or_else(|| {
                format!("the row {r} of a group has no item of its own (not observed)")
            })?;
        if item.number("indexTo").is_some_and(|t| t != r) {
            return Err(format!(
                "the row {r} of a group is in an item of several rows (not observed)"
            ));
        }
        item.child_mut("row")
            .ok_or_else(|| format!("the row {r} of a group has no row (not observed)"))
    }

    pub(crate) fn common_part(&self) -> Result<String, String> {
        let mut out = format!("<changes xmlns=\"{NS_SD}\"><commonPart {COMMON_NS}>");
        let mut open: Option<(u32, u32, String)> = None;
        let flush = |open: &mut Option<(u32, u32, String)>, out: &mut String| {
            if let Some((i, t, row)) = open.take() {
                out.push_str(&format!("<rowsItem><index>{i}</index>"));
                if t != i {
                    out.push_str(&format!("<indexTo>{t}</indexTo>"));
                }
                out.push_str(&row);
                out.push_str("</rowsItem>");
            }
        };
        for e in &self.kids {
            if e.is("distributedKey") || e.is("vgRows") {
                continue;
            }
            if e.is("rowsItem") {
                let i = e.number("index").unwrap_or(0);
                let t = e.number("indexTo").unwrap_or(i);
                let mut row = e
                    .child("row")
                    .cloned()
                    .unwrap_or_else(|| Elem::leaf("row", ""));
                row.kids.retain(|k| !matches!(k, Kid::E(c) if c.is("c")));
                if row
                    .kids
                    .iter()
                    .all(|k| matches!(k, Kid::T(s) if s.is_empty()))
                {
                    row.kids.clear();
                }
                let mut text = String::new();
                write(&row, &mut text);
                match &mut open {
                    Some((_, last, prev)) if *prev == text && *last + 1 == i => *last = t,
                    _ => {
                        flush(&mut open, &mut out);
                        open = Some((i, t, text));
                    }
                }
                continue;
            }
            flush(&mut open, &mut out);
            if e.is("viewSettings") {
                let names: Vec<&str> = e
                    .kids
                    .iter()
                    .filter_map(|k| match k {
                        Kid::E(c) => Some(c.name.local.as_str()),
                        Kid::T(_) => None,
                    })
                    .collect();
                if names == VIEW_UNFIXED {
                    continue;
                }
                if names != VIEW_FIXED {
                    return Err(format!(
                        "the common part of a document with the view settings {} (not observed)",
                        names.join(", ")
                    ));
                }
            }
            write(e, &mut out);
        }
        flush(&mut open, &mut out);
        out.push_str("</commonPart></changes>");
        Ok(out)
    }
}

pub(crate) fn full_document_of<'a, 'i>(v: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    v.children()
        .find(|c| {
            c.is_element()
                && c.tag_name().name() == "changes"
                && c.tag_name().namespace() == Some(NS_SD)
        })?
        .children()
        .find(|c| {
            c.is_element()
                && matches!(
                    c.tag_name().name(),
                    "fullDocument" | "fullDocumentWithoutContent"
                )
        })
}

pub(crate) fn is_unchanged(v: Node) -> bool {
    let mut changes = v.children().filter(|c| {
        c.is_element()
            && c.tag_name().name() == "changes"
            && c.tag_name().namespace() == Some(NS_SD)
    });
    match (changes.next(), changes.next()) {
        (Some(c), None) => !c.children().any(|x| x.is_element()),
        _ => false,
    }
}

pub(crate) fn is_common_part(v: Node) -> bool {
    v.children()
        .filter(|c| c.is_element() && c.tag_name().name() == "changes")
        .flat_map(|c| c.children())
        .any(|c| c.is_element() && c.tag_name().name() == "commonPart")
}
