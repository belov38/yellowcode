use super::SystemFiles;
use super::model::Interface;
use md_model::{Configuration, LocalString, MdKind, MdObject, Value as MdValue};
use std::collections::{HashMap, HashSet};

pub(super) const PAGE: &str = "038b5c85-fb1c-4082-9c4c-e69f8928bf3a";

const MAX_INDEX_KEYWORDS: usize = 800;

pub(super) const PLATFORM_BOOKS: [&str; 28] = [
    "1cv8", "mngbase", "frame", "frntend", "helpui", "moxelui", "txtedui", "extui", "bpui",
    "schemui", "calcui", "chartui", "mapui", "mngui", "mngcln", "dcsui", "accntui", "basicui",
    "edbui", "htmlui", "perform", "pictedt", "DevTool", "dsgnfrm", "dsgncmd", "ecsui", "integui",
    "fmtdui",
];

const INTERFACE_SUFFIXES: [&str; 3] = ["-version85", "-taxi", "-mobcl"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HelpUiMode {
    Modern { suffix: &'static str },
    Legacy82,
}

pub(super) fn ui_mode(interface: Interface) -> HelpUiMode {
    match interface {
        Interface::Taxi | Interface::TaxiEnableVersion82 => HelpUiMode::Modern { suffix: "-taxi" },
        Interface::Version85EnableTaxi => HelpUiMode::Modern {
            suffix: "-version85",
        },
        Interface::Version82 => HelpUiMode::Legacy82,
    }
}

pub(super) fn with_interface_suffix(page: &str, suffix: &str) -> String {
    if page.len() >= 3 && page[page.len() - 3..].eq_ignore_ascii_case(".lf") {
        let stem = &page[..page.len() - 3];
        let ext = &page[page.len() - 3..];
        format!("{stem}{suffix}{ext}")
    } else {
        format!("{page}{suffix}")
    }
}

pub(super) fn has_interface_suffix(page: &str) -> bool {
    let base = if page.len() >= 3 && page[page.len() - 3..].eq_ignore_ascii_case(".lf") {
        &page[..page.len() - 3]
    } else {
        page
    };
    let low = base.to_ascii_lowercase();
    INTERFACE_SUFFIXES.iter().any(|s| low.ends_with(s))
}

fn strip_interface_suffix(page: &str) -> String {
    let (base, ext) = if page.len() >= 3 && page[page.len() - 3..].eq_ignore_ascii_case(".lf") {
        (&page[..page.len() - 3], &page[page.len() - 3..])
    } else {
        (page, "")
    };
    let low = base.to_ascii_lowercase();
    for suf in INTERFACE_SUFFIXES {
        if low.ends_with(suf) {
            return format!("{}{ext}", &base[..base.len() - suf.len()]);
        }
    }
    page.to_owned()
}

fn ru(s: &LocalString) -> Option<String> {
    s.0.iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map(|(_, t)| t.clone())
}

fn prop_ru(v: Option<&MdValue>) -> Option<String> {
    match v? {
        MdValue::LStr(l) => ru(l),
        _ => None,
    }
}

fn prop_text(v: Option<&MdValue>) -> Option<&str> {
    match v? {
        MdValue::Text(t) => Some(t.trim()),
        _ => None,
    }
}

fn eq_1c(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn kind_of(word: &str) -> Option<MdKind> {
    match word.to_lowercase().as_str() {
        "справочник" => Some(MdKind::Catalog),
        "документ" => Some(MdKind::Document),
        "журналдокументов" => Some(MdKind::DocumentJournal),
        "перечисление" => Some(MdKind::Enum),
        "отчет" => Some(MdKind::Report),
        "обработка" => Some(MdKind::DataProcessor),
        "планвидовхарактеристик" => Some(MdKind::ChartOfCharacteristicTypes),
        "плансчетов" => Some(MdKind::ChartOfAccounts),
        "планвидоврасчета" => Some(MdKind::ChartOfCalculationTypes),
        "регистрсведений" => Some(MdKind::InformationRegister),
        "регистрнакопления" => Some(MdKind::AccumulationRegister),
        "регистрбухгалтерии" => Some(MdKind::AccountingRegister),
        "регистррасчета" => Some(MdKind::CalculationRegister),
        "бизнеспроцесс" => Some(MdKind::BusinessProcess),
        "задача" => Some(MdKind::Task),
        "планобмена" => Some(MdKind::ExchangePlan),
        "константа" => Some(MdKind::Constant),
        "общаяформа" => Some(MdKind::CommonForm),
        "критерийотбора" => Some(MdKind::FilterCriterion),
        "хранилищенастроек" => Some(MdKind::SettingsStorage),
        "внешнийисточникданных" => Some(MdKind::ExternalDataSource),
        "подсистема" => Some(MdKind::Subsystem),
        "общиймакет" => Some(MdKind::CommonTemplate),
        "общаякоманда" => Some(MdKind::CommonCommand),
        "сервисинтеграции" => Some(MdKind::IntegrationService),
        "бот" => Some(MdKind::Bot),
        _ => MdKind::all()
            .iter()
            .copied()
            .find(|k| k.as_str().eq_ignore_ascii_case(word)),
    }
}

fn help_ru(h: Option<&md_model::parts::Help>) -> Option<&[u8]> {
    h?.pages
        .iter()
        .find(|(lang, _)| lang == "ru")
        .map(|(_, html)| html.as_slice())
}

fn help_page(o: &MdObject) -> Option<&[u8]> {
    help_ru(o.parts.help.as_ref())
}

fn object_path(id: impl std::fmt::Display) -> String {
    format!("v8config/v8cfgHelp/mdobject/id{id}/{PAGE}")
}

pub(super) fn object_url(cfg: &Configuration, full: &str) -> String {
    let parts: Vec<&str> = full.split('.').collect();
    match parts.as_slice() {
        [w, n] => {
            let Some(kind) = kind_of(w) else {
                return String::new();
            };
            let Some(o) = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && eq_1c(&o.name, n))
            else {
                return String::new();
            };
            if help_page(o).is_some() {
                object_path(o.id)
            } else {
                String::new()
            }
        }
        [w, n, kw, f] if eq_1c(kw, "Форма") || kw.eq_ignore_ascii_case("Form") => {
            let Some(kind) = kind_of(w) else {
                return String::new();
            };
            let Some(o) = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && eq_1c(&o.name, n))
            else {
                return String::new();
            };
            let Some(form) = o.forms.iter().find(|s| eq_1c(&s.name, f)) else {
                return String::new();
            };
            let has_help = o
                .parts
                .form_help
                .iter()
                .find(|(g, _)| *g == form.id)
                .and_then(|(_, h)| help_ru(Some(h)))
                .is_some();
            if has_help {
                object_path(form.id)
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

#[derive(Clone, Debug)]
struct HelpNode {
    id: String,
    title: String,
    link: Option<NodeLink>,
    children: Vec<HelpNode>,
}

#[derive(Clone, Debug)]
enum NodeLink {
    Platform { book: String, page: String },
    Config(String),
}

#[derive(Clone, Debug)]
struct IndexTopic {
    book: String,
    page: String,
    title: String,
}

type BookCategories = HashMap<String, Vec<String>>;

struct KeywordAcc {
    display: String,
    topics: Vec<IndexTopic>,
    seen: HashSet<(String, String, String)>,
}

pub(super) struct PlatformHelp {
    roots: Vec<HelpNode>,
    url_to_path: HashMap<(String, String), String>,
    index: Vec<(String, Vec<IndexTopic>)>,
}

impl PlatformHelp {
    pub(super) fn load(files: &SystemFiles) -> Self {
        let mut roots: Vec<HelpNode> = Vec::new();
        let mut url_to_path: HashMap<(String, String), String> = HashMap::new();
        let mut book_meta: Vec<(&str, String, BookCategories)> =
            Vec::with_capacity(PLATFORM_BOOKS.len());

        for &book in &PLATFORM_BOOKS {
            let bname = files(&format!("help-meta:{book}"), "book.txt")
                .and_then(|b| parse_book_name(&b))
                .unwrap_or_else(|| book.to_owned());
            let cats = files(&format!("help:{book}"), "__categories__")
                .map(|b| parse_categories(&b))
                .unwrap_or_default();

            if let Some(toc_bytes) = files(&format!("help-meta:{book}"), "toc.json")
                && let Some(entries) = parse_toc(&toc_bytes)
            {
                let by_id: HashMap<i64, usize> =
                    entries.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
                for (idx, entry) in entries.iter().enumerate() {
                    if entry.parent == 0 {
                        let mut visited = HashSet::new();
                        attach_toc_node(
                            book,
                            &bname,
                            &cats,
                            files,
                            &entries,
                            &by_id,
                            idx,
                            "",
                            &mut roots,
                            &mut url_to_path,
                            &mut visited,
                        );
                    }
                }
            }
            book_meta.push((book, bname, cats));
        }

        prune_empty_nodes(&mut roots);

        let mut kw_map: HashMap<String, KeywordAcc> = HashMap::new();

        for (book, bname, cats) in &book_meta {
            let Some(idx_bytes) = files(&format!("help-meta:{book}"), "index.json") else {
                continue;
            };
            let Some(items) = parse_index(&idx_bytes) else {
                continue;
            };
            let bname_lower = bname.to_ascii_lowercase();
            for item in items {
                if item.word.is_empty() {
                    continue;
                }
                let kw_key = item.word.to_lowercase();
                for raw_page in item.pages {
                    let page = raw_page.trim_start_matches('/');
                    if page.is_empty() {
                        continue;
                    }
                    let page_lower = page.to_lowercase();
                    if !visible_in_mng(cats, &page_lower) {
                        continue;
                    }
                    let Some(raw_html) = files(&format!("help:{book}"), page) else {
                        continue;
                    };
                    if is_empty_html(&raw_html) {
                        continue;
                    }
                    let title = url_to_path
                        .get(&(bname_lower.clone(), page_lower.clone()))
                        .map(|p| p.trim_start_matches('/').to_owned())
                        .or_else(|| extract_html_title(&raw_html))
                        .unwrap_or_else(|| page.to_owned());
                    let acc = kw_map.entry(kw_key.clone()).or_insert_with(|| KeywordAcc {
                        display: item.word.clone(),
                        topics: Vec::new(),
                        seen: HashSet::new(),
                    });
                    let dedup_key = (title.clone(), bname_lower.clone(), page_lower);
                    if acc.seen.insert(dedup_key) {
                        acc.topics.push(IndexTopic {
                            book: bname.clone(),
                            page: page.to_owned(),
                            title,
                        });
                    }
                }
            }
        }

        let mut index: Vec<(String, Vec<IndexTopic>)> = kw_map
            .into_values()
            .filter(|acc| !acc.topics.is_empty())
            .map(|acc| (acc.display, acc.topics))
            .collect();
        index.sort_by_key(|a| a.0.to_lowercase());

        Self {
            roots,
            url_to_path,
            index,
        }
    }

    fn find_url_path(&self, book_lower: &str, page_lower: &str) -> Option<&str> {
        self.url_to_path
            .get(&(book_lower.to_owned(), page_lower.to_owned()))
            .map(String::as_str)
    }
}

#[allow(clippy::too_many_arguments)]
fn attach_toc_node(
    book_key: &str,
    book_name: &str,
    cats: &BookCategories,
    files: &SystemFiles,
    entries: &[TocEntry],
    by_id: &HashMap<i64, usize>,
    idx: usize,
    parent_path: &str,
    siblings: &mut Vec<HelpNode>,
    url_to_path: &mut HashMap<(String, String), String>,
    visited: &mut HashSet<i64>,
) {
    let Some(entry) = entries.get(idx) else {
        return;
    };
    if !visited.insert(entry.id) {
        return;
    }
    let page = entry.path.trim_start_matches('/');
    let mut non_empty_page = false;
    if !page.is_empty() {
        let page_lower = page.to_lowercase();
        if !visible_in_mng(cats, &page_lower) {
            return;
        }
        let Some(raw) = files(&format!("help:{book_key}"), page) else {
            return;
        };
        non_empty_page = !is_empty_html(&raw);
    }
    let title_lower = entry.title.to_lowercase();
    let pos = if let Some(p) = siblings
        .iter()
        .position(|n| n.title.to_lowercase() == title_lower)
    {
        p
    } else {
        let node_id = format!("{parent_path}/{}", entry.title);
        siblings.push(HelpNode {
            id: node_id,
            title: entry.title.clone(),
            link: None,
            children: Vec::new(),
        });
        siblings.len() - 1
    };
    let Some(node) = siblings.get_mut(pos) else {
        return;
    };
    let node_id = node.id.clone();
    if !page.is_empty() && non_empty_page {
        if node.link.is_none() {
            node.link = Some(NodeLink::Platform {
                book: book_name.to_owned(),
                page: page.to_owned(),
            });
        }
        let b_low = book_name.to_ascii_lowercase();
        url_to_path
            .entry((b_low.clone(), page.to_lowercase()))
            .or_insert_with(|| node_id.clone());
        let stripped = strip_interface_suffix(page).to_lowercase();
        url_to_path
            .entry((b_low, stripped))
            .or_insert_with(|| node_id.clone());
    }
    for &cid in &entry.children {
        if let Some(&cidx) = by_id.get(&cid) {
            attach_toc_node(
                book_key,
                book_name,
                cats,
                files,
                entries,
                by_id,
                cidx,
                &node_id,
                &mut node.children,
                url_to_path,
                visited,
            );
        }
    }
}

fn prune_empty_nodes(nodes: &mut Vec<HelpNode>) {
    for node in nodes.iter_mut() {
        prune_empty_nodes(&mut node.children);
    }
    nodes.retain(|n| n.link.is_some() || !n.children.is_empty());
}

fn visible_in_mng(cats: &BookCategories, page_lower: &str) -> bool {
    match cats.get(page_lower) {
        Some(list) if !list.is_empty() => list
            .iter()
            .any(|c| c.eq_ignore_ascii_case("MNG_ENTERPRISE")),
        _ => true,
    }
}

pub(super) fn is_empty_html(raw: &[u8]) -> bool {
    let text = String::from_utf8_lossy(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw));
    if text.trim().is_empty() {
        return true;
    }
    let upper = text.to_ascii_uppercase();
    if let Some(open) = upper.find("<BODY")
        && let Ok((tag, _)) = tag_of(&text[open..])
    {
        let inner_start = open + tag.len();
        if let Some(end) = upper[inner_start..].rfind("</BODY>") {
            return text[inner_start..inner_start + end].trim().is_empty();
        }
    }
    false
}

pub(super) fn extract_html_title(raw: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw));
    let upper = text.to_ascii_uppercase();
    if let Some((_, inner_start, inner_end, _)) = find_h1(&text, &upper) {
        let stripped = strip_html_tags(&text[inner_start..inner_end]);
        let decoded = decode_basic_entities(&stripped).replace("\r\n", "\n");
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    if let Some(open) = upper.find("<TITLE")
        && let Ok((tag, _)) = tag_of(&text[open..])
    {
        let start = open + tag.len();
        if let Some(rel_end) = upper[start..].find("</TITLE>") {
            let decoded =
                decode_basic_entities(&text[start..start + rel_end]).replace("\r\n", "\n");
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

fn strip_html_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

pub(super) fn decode_basic_entities(s: &str) -> String {
    s.replace("&nbsp;", "\u{a0}")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

pub(super) fn parse_book_name(raw: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw)).ok()?;
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c == '"' {
            chars.next();
            let mut name = String::new();
            while let Some(ch) = chars.next() {
                if ch == '"' {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        name.push('"');
                    } else {
                        return (!name.is_empty()).then_some(name);
                    }
                } else {
                    name.push(ch);
                }
            }
            return None;
        }
        chars.next();
    }
    None
}

fn parse_categories(raw: &[u8]) -> BookCategories {
    parse_categories_named(raw)
        .into_iter()
        .map(|(page, cats)| (page.to_lowercase(), cats))
        .collect()
}

pub(super) fn parse_categories_named(raw: &[u8]) -> Vec<(String, Vec<String>)> {
    let text = String::from_utf8_lossy(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw));
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;

    let skip_ws_comma = |i: &mut usize| {
        while bytes
            .get(*i)
            .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b',' | b'{'))
        {
            *i += 1;
        }
    };
    let read_str = |i: &mut usize| -> Option<String> {
        while bytes.get(*i).is_some_and(|&b| b != b'"' && b != b'}') {
            *i += 1;
        }
        if bytes.get(*i) != Some(&b'"') {
            return None;
        }
        *i += 1;
        let start = *i;
        let mut s = String::new();
        let mut seg = start;
        while let Some(&b) = bytes.get(*i) {
            if b == b'"' {
                s.push_str(text.get(seg..*i)?);
                *i += 1;
                if bytes.get(*i) == Some(&b'"') {
                    s.push('"');
                    *i += 1;
                    seg = *i;
                } else {
                    return Some(s);
                }
            } else {
                *i += 1;
            }
        }
        None
    };
    let read_usize = |i: &mut usize| -> Option<usize> {
        while bytes
            .get(*i)
            .is_some_and(|&b| !b.is_ascii_digit() && b != b'}')
        {
            *i += 1;
        }
        let start = *i;
        while bytes.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        if *i == start {
            return None;
        }
        text.get(start..*i)?.parse().ok()
    };

    skip_ws_comma(&mut i);
    let _ = read_usize(&mut i);

    while i < bytes.len() {
        let Some(page) = read_str(&mut i) else {
            break;
        };
        let Some(cat_count) = read_usize(&mut i) else {
            break;
        };
        while bytes.get(i).is_some_and(|&b| b != b'{') {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        i += 1;
        let mut cats = Vec::with_capacity(cat_count);
        let mut seen = 0;
        while i < bytes.len() {
            while bytes
                .get(i)
                .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b','))
            {
                i += 1;
            }
            if bytes.get(i).is_none_or(|&b| b == b'}') {
                if i < bytes.len() {
                    i += 1;
                }
                break;
            }
            if let Some(val) = read_str(&mut i) {
                if seen < cat_count {
                    cats.push(val);
                }
                seen += 1;
            } else {
                i += 1;
            }
        }
        out.push((page, cats));
    }
    out
}

pub(super) struct TocEntry {
    id: i64,
    parent: i64,
    children: Vec<i64>,
    title: String,
    pub(super) path: String,
}

pub(super) struct IndexEntry {
    word: String,
    pub(super) pages: Vec<String>,
}

pub(super) fn parse_toc(raw: &[u8]) -> Option<Vec<TocEntry>> {
    let text = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw)).ok()?;
    let JsonVal::Arr(arr) = parse_json(text)? else {
        return None;
    };
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let JsonVal::Obj(map) = item else { continue };
        let Some(JsonVal::Int(id)) = map.get("id") else {
            continue;
        };
        let parent = match map.get("parent") {
            Some(JsonVal::Int(p)) => *p,
            _ => 0,
        };
        let children = match map.get("children") {
            Some(JsonVal::Arr(xs)) => xs
                .iter()
                .filter_map(|v| match v {
                    JsonVal::Int(n) => Some(*n),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let title = match map.get("titles") {
            Some(JsonVal::Obj(tmap)) => first_title(tmap).unwrap_or_default(),
            _ => String::new(),
        };
        let path = match map.get("path") {
            Some(JsonVal::Str(s)) => s.clone(),
            _ => String::new(),
        };
        out.push(TocEntry {
            id: *id,
            parent,
            children,
            title,
            path,
        });
    }
    Some(out)
}

pub(super) fn parse_index(raw: &[u8]) -> Option<Vec<IndexEntry>> {
    let text = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw)).ok()?;
    let JsonVal::Obj(root) = parse_json(text)? else {
        return None;
    };
    let Some(JsonVal::Arr(items)) = root.get("items") else {
        return None;
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let JsonVal::Obj(map) = item else { continue };
        let word = match map.get("words") {
            Some(JsonVal::Obj(wmap)) => first_title(wmap).unwrap_or_default(),
            _ => String::new(),
        };
        let pages = match map.get("pages") {
            Some(JsonVal::Arr(ps)) => ps
                .iter()
                .filter_map(|v| match v {
                    JsonVal::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        out.push(IndexEntry { word, pages });
    }
    Some(out)
}

fn first_title(map: &HashMap<String, JsonVal>) -> Option<String> {
    if let Some(JsonVal::Str(s)) = map.get("#")
        && !s.is_empty()
    {
        return Some(s.clone());
    }
    map.values().find_map(|v| match v {
        JsonVal::Str(s) if !s.is_empty() => Some(s.clone()),
        _ => None,
    })
}

enum JsonVal {
    Other,
    Int(i64),
    Str(String),
    Arr(Vec<JsonVal>),
    Obj(HashMap<String, JsonVal>),
}

fn parse_json(s: &str) -> Option<JsonVal> {
    struct Parser<'a> {
        b: &'a [u8],
        i: usize,
    }
    impl<'a> Parser<'a> {
        fn ws(&mut self) {
            while self
                .b
                .get(self.i)
                .is_some_and(|&c| matches!(c, b' ' | b'\t' | b'\r' | b'\n'))
            {
                self.i += 1;
            }
        }
        fn val(&mut self, depth: usize) -> Option<JsonVal> {
            if depth > 64 {
                return None;
            }
            self.ws();
            let &c = self.b.get(self.i)?;
            match c {
                b'{' => self.obj(depth + 1),
                b'[' => self.arr(depth + 1),
                b'"' => self.str().map(JsonVal::Str),
                b't' if self.b.get(self.i..).is_some_and(|s| s.starts_with(b"true")) => {
                    self.i += 4;
                    Some(JsonVal::Other)
                }
                b'f' if self
                    .b
                    .get(self.i..)
                    .is_some_and(|s| s.starts_with(b"false")) =>
                {
                    self.i += 5;
                    Some(JsonVal::Other)
                }
                b'n' if self.b.get(self.i..).is_some_and(|s| s.starts_with(b"null")) => {
                    self.i += 4;
                    Some(JsonVal::Other)
                }
                b'-' | b'0'..=b'9' => self.num(),
                _ => None,
            }
        }
        fn obj(&mut self, depth: usize) -> Option<JsonVal> {
            self.i += 1;
            let mut m = HashMap::new();
            self.ws();
            if self.b.get(self.i) == Some(&b'}') {
                self.i += 1;
                return Some(JsonVal::Obj(m));
            }
            loop {
                self.ws();
                let k = self.str()?;
                self.ws();
                if self.b.get(self.i) != Some(&b':') {
                    return None;
                }
                self.i += 1;
                let v = self.val(depth)?;
                m.insert(k, v);
                self.ws();
                match self.b.get(self.i) {
                    Some(&b',') => self.i += 1,
                    Some(&b'}') => {
                        self.i += 1;
                        return Some(JsonVal::Obj(m));
                    }
                    _ => return None,
                }
            }
        }
        fn arr(&mut self, depth: usize) -> Option<JsonVal> {
            self.i += 1;
            let mut v = Vec::new();
            self.ws();
            if self.b.get(self.i) == Some(&b']') {
                self.i += 1;
                return Some(JsonVal::Arr(v));
            }
            loop {
                v.push(self.val(depth)?);
                self.ws();
                match self.b.get(self.i) {
                    Some(&b',') => self.i += 1,
                    Some(&b']') => {
                        self.i += 1;
                        return Some(JsonVal::Arr(v));
                    }
                    _ => return None,
                }
            }
        }
        fn hex4(&mut self) -> Option<u16> {
            let slice = self.b.get(self.i..self.i + 4)?;
            let s = std::str::from_utf8(slice).ok()?;
            self.i += 4;
            u16::from_str_radix(s, 16).ok()
        }
        fn str(&mut self) -> Option<String> {
            if self.b.get(self.i) != Some(&b'"') {
                return None;
            }
            self.i += 1;
            let mut out = String::new();
            let mut seg = self.i;
            while let Some(&b) = self.b.get(self.i) {
                match b {
                    b'"' => {
                        out.push_str(std::str::from_utf8(self.b.get(seg..self.i)?).ok()?);
                        self.i += 1;
                        return Some(out);
                    }
                    b'\\' => {
                        out.push_str(std::str::from_utf8(self.b.get(seg..self.i)?).ok()?);
                        self.i += 1;
                        let esc = *self.b.get(self.i)?;
                        self.i += 1;
                        match esc {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{0008}'),
                            b'f' => out.push('\u{000c}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'u' => {
                                let u1 = self.hex4()?;
                                if (0xD800..=0xDBFF).contains(&u1) {
                                    if self.b.get(self.i..self.i + 2) != Some(b"\\u") {
                                        return None;
                                    }
                                    self.i += 2;
                                    let u2 = self.hex4()?;
                                    if !(0xDC00..=0xDFFF).contains(&u2) {
                                        return None;
                                    }
                                    let cp = 0x10000
                                        + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                                    out.push(char::from_u32(cp)?);
                                } else {
                                    out.push(char::from_u32(u1 as u32)?);
                                }
                            }
                            _ => return None,
                        }
                        seg = self.i;
                    }
                    _ => self.i += 1,
                }
            }
            None
        }
        fn num(&mut self) -> Option<JsonVal> {
            let start = self.i;
            if self.b.get(self.i) == Some(&b'-') {
                self.i += 1;
            }
            while self
                .b
                .get(self.i)
                .is_some_and(|&c| matches!(c, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-'))
            {
                self.i += 1;
            }
            let s = std::str::from_utf8(self.b.get(start..self.i)?).ok()?;
            let n = s.parse::<i64>().unwrap_or(0);
            Some(JsonVal::Int(n))
        }
    }
    let mut p = Parser {
        b: s.as_bytes(),
        i: 0,
    };
    p.val(0)
}

fn build_config_nodes(
    cfg: &Configuration,
    hidden: &HashSet<String>,
) -> Result<Vec<HelpNode>, String> {
    let name = prop_text(
        cfg.props
            .iter()
            .find(|p| p.name == "Name")
            .map(|p| &p.value),
    )
    .ok_or("the name of the configuration")?
    .to_string();
    let synonym = prop_ru(
        cfg.props
            .iter()
            .find(|p| p.name == "Synonym")
            .map(|p| &p.value),
    )
    .unwrap_or_else(|| name.clone());
    let cfg_included = !matches!(
        prop_text(
            cfg.props
                .iter()
                .find(|p| p.name == "IncludeHelpInContents")
                .map(|p| &p.value)
        ),
        Some("false")
    );
    let config_page = cfg_included
        && cfg
            .parts
            .help
            .as_ref()
            .is_some_and(|h| h.pages.iter().any(|(l, _)| l == "ru"));
    let mut nodes = vec![HelpNode {
        id: format!("/{name}"),
        title: synonym,
        link: config_page.then(|| NodeLink::Config(object_path(cfg.id))),
        children: Vec::new(),
    }];
    for s in cfg.objects.iter().filter(|o| o.kind == MdKind::Subsystem) {
        if let Some(node) = build_subsystem_node(cfg, s, "", hidden) {
            nodes.push(node);
        }
    }
    Ok(nodes)
}

fn build_subsystem_node(
    cfg: &Configuration,
    sub: &MdObject,
    parent_path: &str,
    hidden: &HashSet<String>,
) -> Option<HelpNode> {
    let included = !matches!(prop_text(sub.prop("IncludeHelpInContents")), Some("false"));
    if !included {
        return None;
    }
    let own_link = help_page(sub).map(|_| NodeLink::Config(object_path(sub.id)));
    let node_id = format!("{parent_path}/{}", sub.name);
    let title = ru(&sub.synonym).unwrap_or_else(|| sub.name.clone());
    let mut children = Vec::new();
    if let Some(MdValue::RefList(refs)) = sub.prop("Content") {
        for r in refs {
            let obj =
                r.id.and_then(|id| cfg.objects.iter().find(|o| o.id == id))
                    .or_else(|| {
                        let (w, n) = r.name.split_once('.')?;
                        let kind = kind_of(w)?;
                        cfg.objects
                            .iter()
                            .find(|o| o.kind == kind && eq_1c(&o.name, n))
                    });
            let Some(o) = obj else { continue };
            let full_en = format!("{}.{}", o.kind.as_str(), o.name);
            if hidden.contains(&full_en) {
                continue;
            }
            let obj_included = !matches!(prop_text(o.prop("IncludeHelpInContents")), Some("false"));
            let obj_link = (obj_included && help_page(o).is_some())
                .then(|| NodeLink::Config(object_path(o.id)));
            let obj_id = format!("{node_id}/{}", o.name);
            let obj_title = prop_ru(o.prop("ListPresentation"))
                .or_else(|| ru(&o.synonym))
                .unwrap_or_else(|| o.name.clone());
            let mut form_children = Vec::new();
            for f in &o.forms {
                let form_included = !matches!(
                    prop_text(
                        f.props
                            .iter()
                            .find(|p| p.name == "IncludeHelpInContents")
                            .map(|p| &p.value)
                    ),
                    Some("false")
                );
                if !form_included {
                    continue;
                }
                let has_help = o
                    .parts
                    .form_help
                    .iter()
                    .find(|(g, _)| *g == f.id)
                    .and_then(|(_, h)| help_ru(Some(h)))
                    .is_some();
                if has_help {
                    let form_title = prop_ru(
                        f.props
                            .iter()
                            .find(|p| p.name == "Synonym")
                            .map(|p| &p.value),
                    )
                    .unwrap_or_else(|| f.name.clone());
                    form_children.push(HelpNode {
                        id: format!("{obj_id}/{}", f.name),
                        title: form_title,
                        link: Some(NodeLink::Config(object_path(f.id))),
                        children: Vec::new(),
                    });
                }
            }
            if obj_link.is_some() || !form_children.is_empty() {
                children.push(HelpNode {
                    id: obj_id,
                    title: obj_title,
                    link: obj_link,
                    children: form_children,
                });
            }
        }
    }
    for nested in &sub.subsystems {
        if let Some(n) = build_subsystem_node(cfg, nested, &node_id, hidden) {
            children.push(n);
        }
    }
    if own_link.is_some() || !children.is_empty() {
        Some(HelpNode {
            id: node_id,
            title,
            link: own_link,
            children,
        })
    } else {
        None
    }
}

fn render_node_link(link: Option<&NodeLink>, ui: HelpUiMode) -> Option<String> {
    match link {
        None => Some(String::new()),
        Some(NodeLink::Config(u)) => Some(u.clone()),
        Some(NodeLink::Platform { book, page }) => match ui {
            HelpUiMode::Modern { .. } => {
                Some(format!("v8help/{book}/{}", strip_interface_suffix(page)))
            }
            HelpUiMode::Legacy82 => {
                if has_interface_suffix(page) {
                    None
                } else {
                    Some(format!("v8help/{book}/{page}"))
                }
            }
        },
    }
}

fn render_children(nodes: &[HelpNode], ui: HelpUiMode) -> Vec<(String, String, String, bool)> {
    let mut rows = Vec::with_capacity(nodes.len());
    for n in nodes {
        let Some(link) = render_node_link(n.link.as_ref(), ui) else {
            continue;
        };
        let has_child = !n.children.is_empty();
        if link.is_empty() && !has_child && !n.id.starts_with('/') {
            continue;
        }
        rows.push((n.id.clone(), n.title.clone(), link, has_child));
    }
    rows
}

fn find_node_by_path<'a>(roots: &'a [HelpNode], segs: &[&str]) -> Option<&'a HelpNode> {
    let mut level = roots;
    let mut prefix = String::new();
    let mut found = None;
    for seg in segs {
        prefix.push('/');
        prefix.push_str(seg);
        let next = level.iter().find(|n| n.id == prefix)?;
        found = Some(next);
        level = &next.children;
    }
    found
}

fn find_config_link_path(nodes: &[HelpNode], topic: &str) -> Option<String> {
    for n in nodes {
        if let Some(NodeLink::Config(u)) = &n.link
            && u.eq_ignore_ascii_case(topic)
        {
            return Some(n.id.clone());
        }
        if let Some(p) = find_config_link_path(&n.children, topic) {
            return Some(p);
        }
    }
    None
}

pub(super) fn contents_at(
    cfg: &Configuration,
    platform: Option<&PlatformHelp>,
    node_path: &str,
    ui: HelpUiMode,
    hidden: &HashSet<String>,
) -> Result<String, String> {
    let segs: Vec<&str> = node_path.split('/').filter(|s| !s.is_empty()).collect();
    let active_platform = platform.filter(|p| !p.roots.is_empty());
    if segs.first() == Some(&"1С:Предприятие") && active_platform.is_none() {
        return Ok(ucollection_xml(&[]));
    }
    let cfg_nodes = build_config_nodes(cfg, hidden)?;
    let mut combined: Vec<HelpNode> =
        Vec::with_capacity(cfg_nodes.len() + active_platform.map_or(0, |p| p.roots.len()));
    if let Some(ph) = active_platform {
        combined.extend(ph.roots.iter().cloned());
    }
    combined.extend(cfg_nodes);

    let rows = if segs.is_empty() {
        render_children(&combined, ui)
    } else if let Some(target) = find_node_by_path(&combined, &segs) {
        render_children(&target.children, ui)
    } else {
        render_children(&combined, ui)
    };
    Ok(ucollection_xml(&rows))
}

pub(super) fn topic_path(
    cfg: &Configuration,
    platform: Option<&PlatformHelp>,
    files: Option<&SystemFiles>,
    topic: &str,
    ui: HelpUiMode,
    hidden: &HashSet<String>,
) -> Result<String, String> {
    let topic = topic.trim_start_matches('/');
    if topic.len() > "v8help/".len() && topic[.."v8help/".len()].eq_ignore_ascii_case("v8help/") {
        let (Some(ph), Some(f)) = (platform.filter(|p| !p.roots.is_empty()), files) else {
            return Ok(String::new());
        };
        let rest = &topic["v8help/".len()..];
        let Some((book, page)) = rest.split_once('/') else {
            return Ok(String::new());
        };
        let book_lower = book.to_ascii_lowercase();
        if let HelpUiMode::Modern { suffix } = ui
            && !has_interface_suffix(page)
        {
            let cand = with_interface_suffix(page, suffix);
            if f(&format!("help:{book}"), &cand).is_some()
                && let Some(p) = ph.find_url_path(&book_lower, &cand.to_lowercase())
            {
                return Ok(p.to_owned());
            }
        }
        return Ok(ph
            .find_url_path(&book_lower, &page.to_lowercase())
            .unwrap_or_default()
            .to_owned());
    }
    if topic.len() > "v8config/".len()
        && topic[.."v8config/".len()].eq_ignore_ascii_case("v8config/")
    {
        let cfg_nodes = build_config_nodes(cfg, hidden)?;
        return Ok(find_config_link_path(&cfg_nodes, topic).unwrap_or_default());
    }
    Ok(String::new())
}

pub(super) fn empty_ucollection_xml() -> String {
    ucollection_xml(&[])
}

pub(super) fn empty_find_xml() -> &'static str {
    "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"/>"
}

pub(super) fn index_xml(platform: &PlatformHelp, ui: HelpUiMode) -> String {
    let mut rows: Vec<(String, String, String, bool)> =
        Vec::with_capacity(platform.index.len().min(MAX_INDEX_KEYWORDS));
    for (kw, topics) in &platform.index {
        if rows.len() >= MAX_INDEX_KEYWORDS {
            break;
        }
        let mut links = String::new();
        for t in topics {
            let page = match ui {
                HelpUiMode::Modern { .. } => strip_interface_suffix(&t.page),
                HelpUiMode::Legacy82 => {
                    if has_interface_suffix(&t.page) {
                        continue;
                    }
                    t.page.clone()
                }
            };
            if !links.is_empty() {
                links.push(';');
            }
            links.push_str("v8help/");
            links.push_str(&t.book);
            links.push('/');
            links.push_str(&page);
            links.push_str("::");
            links.push_str(&t.title);
        }
        if links.is_empty() {
            continue;
        }
        rows.push((kw.clone(), kw.clone(), links, false));
    }
    ucollection_xml(&rows)
}

fn ucollection_xml(nodes: &[(String, String, String, bool)]) -> String {
    let mut out = String::from(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><ucollection xmlns=\"http://v8.1c.ru/8.2/uobjects\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
xsi:type=\"FormDataCollection\"><descriptions remoteKey=\"\" trackChanges=\"false\" sinDe=\"0\" seqDe=\"0\" sinUo=\"0\" \
seqUo=\"0\"><structure name=\"helpNodeDescr\"><field id=\"0:32d0f883-2844-4ddc-b1b1-658e10dc843b\" name=\"nodeId\">\
<type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5</type></field><field id=\"0:95209239-c86a-4d9e-9b8e-c140ecbde025\" \
name=\"nodeTitle\"><type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5</type></field>\
<field id=\"0:f8584419-784c-4592-9524-fb45bb29df56\" name=\"nodeLink\"><type length=\"0\">9b6abf8b-0173-48e5-b0a0-83b21fcf63c5\
</type></field><field id=\"0:db2d16c5-bc53-4be8-ac0d-c966abaf6c1c\" name=\"hasChild\"><type>5d4125ad-f6e7-4313-be32-f71d0ab60915\
</type></field></structure><collection name=\"helpNodeListDescr\" maxCount=\"-1\" itemType=\"helpNodeDescr\"/></descriptions>\
<type>helpNodeListDescr</type>",
    );
    if nodes.is_empty() {
        out.push_str("<data count=\"0\" lastId=\"-1\" fullChanged=\"false\" firstAddedLine=\"0\"/></ucollection>");
        return out;
    }
    out.push_str(&format!(
        "<data count=\"{}\" lastId=\"{}\" fullChanged=\"false\" firstAddedLine=\"0\">",
        nodes.len(),
        nodes.len() - 1
    ));
    for (i, (id, title, link, child)) in nodes.iter().enumerate() {
        out.push_str(&format!("<item index=\"{i}\" id=\"{i}\">"));
        for v in [id, title, link] {
            if v.is_empty() {
                out.push_str("<v/>");
            } else {
                out.push_str(&format!("<v>{}</v>", esc(v)));
            }
        }
        out.push_str(&format!("<v>{child}</v></item>"));
    }
    out.push_str("</data></ucollection>");
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn page(title: &str, body: &str, depth: usize, sysver: &str) -> String {
    let up = "../".repeat(depth);
    format!(
        "\u{feff}<!DOCTYPE html>\r\n<html>\r\n<head>\r\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=utf-8\">\r\n\
<meta http-equiv=\"X-UA-Compatible\" content=\"IE=edge\" />\r\n<link rel=\"stylesheet\" type=\"text/css\" \
href=\"{up}v8help/service_book/service_style?sysver={sysver}\">\r\n</head>\r\n<body>\r\n<div id=\"V8TopicArea\">\r\n\
<div id=\"V8TopicString\">\r\n<h1 class=\"V8TopicText\">{title}</h1>\r\n</div>\r\n</div>\r\n\
<div id=\"V8TextArea\" valign=\"bottom\">\r\n{body}\r\n</div><br><br>\r\n</body>\r\n</html>"
    )
}

pub(super) fn missing_topic(sysver: &str) -> String {
    page(
        "Справочная информация",
        "<body>Указанный раздел справочной информации отсутствует</body>",
        2,
        sysver,
    )
}

pub(super) fn missing_style(sysver: &str) -> String {
    missing_topic(sysver)
}

const HIDDEN_BLOCKS: [&str; 2] = ["ENTERPRISE", "MOB_ENTERPRISE"];

fn serialize(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            out.push_str(&rest.replace("&nbsp;", "\u{a0}"));
            break;
        };
        out.push_str(&rest[..lt].replace("&nbsp;", "\u{a0}"));
        rest = &rest[lt..];
        if let Some(c) = rest.strip_prefix("<!--") {
            let end = c.find("-->").ok_or("a comment without its end")? + 4 + 3;
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let (tag, after) = tag_of(rest)?;
        rest = after;
        let close = tag.starts_with("</");
        let inner = tag
            .trim_start_matches('<')
            .trim_start_matches('/')
            .trim_end_matches('>')
            .trim_end_matches('/');
        let name_end = inner
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(inner.len());
        let name = inner[..name_end].to_ascii_lowercase();
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(format!("the tag {tag}"));
        }
        if close {
            out.push_str(&format!("</{name}>"));
            continue;
        }
        let mut attrs = Vec::new();
        for (k, v) in attributes(&inner[name_end..])? {
            let k = k.to_ascii_lowercase();
            match v {
                None => attrs.push(k),
                Some(v) => {
                    let v = if matches!(k.as_str(), "href" | "src")
                        && v.len() >= "v8help://".len()
                        && v[.."v8help://".len()].eq_ignore_ascii_case("v8help://")
                    {
                        format!("../../v8help/{}", &v["v8help://".len()..])
                    } else {
                        v.to_string()
                    };
                    if v.contains('"') {
                        return Err(format!("the value of {k} with a quote"));
                    }
                    attrs.push(format!("{k}=\"{v}\""));
                }
            }
        }
        if name == "div"
            && attrs
                .iter()
                .any(|a| HIDDEN_BLOCKS.iter().any(|h| *a == format!("id=\"{h}\"")))
        {
            if attrs.iter().any(|a| a.starts_with("style=")) {
                return Err("a hidden block with its own style".into());
            }
            attrs.push("style=\"display: none;\"".into());
        }
        out.push('<');
        out.push_str(&name);
        for a in &attrs {
            out.push(' ');
            out.push_str(a);
        }
        out.push('>');
        if name == "img" {
            out.push_str("</img>");
        }
    }
    Ok(out)
}

fn tag_of(s: &str) -> Result<(&str, &str), String> {
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Ok((&s[..=i], &s[i + 1..])),
            _ => {}
        }
    }
    Err("a tag without its end".into())
}

fn attributes(s: &str) -> Result<Vec<(&str, Option<&str>)>, String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '=')
            .unwrap_or(rest.len());
        let name = &rest[..end];
        if name.is_empty() {
            return Err(format!("the attributes {s}"));
        }
        rest = rest[end..].trim_start();
        let Some(v) = rest.strip_prefix('=') else {
            out.push((name, None));
            continue;
        };
        let v = v.trim_start();
        let (value, after) = match v.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let z = v[1..]
                    .find(q)
                    .ok_or_else(|| format!("the attributes {s}"))?
                    + 1;
                (&v[1..z], &v[z + 1..])
            }
            _ => {
                let z = v.find(|c: char| c.is_ascii_whitespace()).unwrap_or(v.len());
                (&v[..z], &v[z..])
            }
        };
        out.push((name, Some(value)));
        rest = after.trim_start();
    }
    Ok(out)
}

fn find_h1(body: &str, up: &str) -> Option<(usize, usize, usize, usize)> {
    let mut from = 0;
    while let Some(rel) = up[from..].find("<H1") {
        let open_start = from + rel;
        let after_name = open_start + 3;
        let next = up.as_bytes().get(after_name).copied();
        if matches!(
            next,
            Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')
        ) {
            let (tag, _) = tag_of(&body[open_start..]).ok()?;
            let inner_start = open_start + tag.len();
            let inner_end = up[inner_start..].find("</H1>")? + inner_start;
            let close_end = inner_end + "</H1>".len();
            return Some((open_start, inner_start, inner_end, close_end));
        }
        from = after_name;
    }
    None
}

pub(super) fn platform_page(raw: &[u8], sysver: &str) -> Result<String, String> {
    let text = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw))
        .map_err(|_| "a page not in UTF-8")?;
    let upper = text.to_ascii_uppercase();
    let start = upper.find("<BODY>").ok_or("a page without its body")? + "<BODY>".len();
    let end = upper
        .rfind("</BODY>")
        .ok_or("a page without the end of its body")?;
    if end < start {
        return Err("a page without its body".into());
    }
    let body = &text[start..end];
    let up = &upper[start..end];
    let (h1_start, inner_start, inner_end, h1_close_end) =
        find_h1(body, up).ok_or("a page without its heading")?;
    let title = serialize(&body[inner_start..inner_end])?;
    let after = body[h1_close_end..].trim_start();
    let text = serialize(&format!("{}{after}", &body[..h1_start]))?;
    Ok(page(&title, &format!("<body>\r\n{text}</body>"), 2, sysver))
}

pub(super) fn object_page(
    cfg: &Configuration,
    topic: &str,
    sysver: &str,
) -> Option<Result<String, String>> {
    let rest = topic.strip_prefix("v8config/v8cfgHelp/mdobject/id")?;
    let (id, kind) = rest.split_once('/')?;
    if kind != PAGE {
        return None;
    }
    let found = cfg.objects.iter().find_map(|o| {
        if o.id.to_string().eq_ignore_ascii_case(id) {
            let title = prop_ru(o.prop("ListPresentation"))
                .or_else(|| ru(&o.synonym))
                .unwrap_or_else(|| o.name.clone());
            return Some((o.name.clone(), title, help_page(o)));
        }
        o.forms
            .iter()
            .find(|f| f.id.to_string().eq_ignore_ascii_case(id))
            .map(|f| {
                let title = prop_ru(
                    f.props
                        .iter()
                        .find(|p| p.name == "Synonym")
                        .map(|p| &p.value),
                )
                .unwrap_or_else(|| f.name.clone());
                let html = o
                    .parts
                    .form_help
                    .iter()
                    .find(|(g, _)| *g == f.id)
                    .and_then(|(_, h)| help_ru(Some(h)));
                (format!("{}.{}", o.name, f.name), title, html)
            })
    });
    let (label, fallback_title, html) = match found {
        Some(v) => v,
        None => return Some(Err(format!("the help page of {id}"))),
    };
    let Some(html) = html else {
        return Some(Err(format!("the help page of {label} without help")));
    };
    let html = String::from_utf8_lossy(html);
    let upper = html.to_ascii_uppercase();
    let Some(body_open) = upper.find("<BODY") else {
        return Some(Err(format!("the help page of {label} without its body")));
    };
    let Ok((open_tag, _)) = tag_of(&html[body_open..]) else {
        return Some(Err(format!("the help page of {label} without its body")));
    };
    let Some(body_end) = upper.rfind("</BODY>") else {
        return Some(Err(format!("the help page of {label} without its body")));
    };
    let inner_start = body_open + open_tag.len();
    if body_end < inner_start {
        return Some(Err(format!("the help page of {label} without its body")));
    }
    let inner = &html[inner_start..body_end];
    let inner_up = &upper[inner_start..body_end];
    if let Some((h1_start, h1_in, h1_out, h1_end)) = find_h1(inner, inner_up) {
        let title = match serialize(&inner[h1_in..h1_out]) {
            Ok(t) => t,
            Err(e) => return Some(Err(format!("the help page of {label}: {e}"))),
        };
        let after = inner[h1_end..].trim_start();
        let rest_html = match serialize(&format!("{}{after}", &inner[..h1_start])) {
            Ok(s) => s,
            Err(e) => return Some(Err(format!("the help page of {label}: {e}"))),
        };
        let normalized = rest_html.replace("\r\n", "\n").replace('\n', "\r\n");
        Some(Ok(page(
            &title,
            &format!("<body>\r\n{normalized}</body>"),
            4,
            sysver,
        )))
    } else {
        let body = &html[body_open..body_end + "</body>".len()];
        Some(Ok(page(&esc(&fallback_title), body, 4, sysver)))
    }
}
