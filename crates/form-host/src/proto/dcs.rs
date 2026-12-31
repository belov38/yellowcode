use md_model::{ChildTag, Configuration, MdKind, MdObject, TypeDescription, Value as MdValue};
use roxmltree::Node;

use super::dlist::MainTable;
use super::host::Tokens;
use super::query::QueryError;
use super::xml::{PROLOG, escape};

pub(crate) use super::sysform_settings::SETTINGS_FORM_ID;

const NS_WS: &str = "http://v8.1c.ru/8.2/mngsrv/ws";
const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_DL: &str = "http://v8.1c.ru/8.2/managed-application/dynamic-list";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const NS_CORE: &str = "http://v8.1c.ru/8.1/data/core";
const NS_CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

const SETTINGS_DECLS: &str = " xmlns=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\"";

const PREFIXES: &[(&str, &str)] = &[
    ("cfg", NS_CFG),
    ("ent", "http://v8.1c.ru/8.1/data/enterprise"),
    (
        "hlfl",
        "http://v8.1c.ru/8.3/managed-application/logform/hippo",
    ),
    ("lf", "http://v8.1c.ru/8.2/managed-application/logform"),
    (
        "lfl",
        "http://v8.1c.ru/8.2/managed-application/logform/layouter",
    ),
    ("uo", "http://v8.1c.ru/8.2/uobjects"),
    ("v8", NS_CORE),
    ("v8ui", "http://v8.1c.ru/8.1/data/ui"),
    ("xs", "http://www.w3.org/2001/XMLSchema"),
    ("xsi", NS_XSI),
    ("dcscor", "http://v8.1c.ru/8.1/data-composition-system/core"),
    ("pal", "http://v8.1c.ru/8.1/data/ui/colors/palette"),
    ("style", "http://v8.1c.ru/8.1/data/ui/style"),
    ("sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
    ("web", "http://v8.1c.ru/8.1/data/ui/colors/web"),
    ("win", "http://v8.1c.ru/8.1/data/ui/colors/windows"),
];

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn parse(body: &[u8]) -> Result<roxmltree::Document<'_>, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("dcs: not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    xml_tree::parse(text).map_err(|e| QueryError::Request(format!("dcs: {e}")))
}

fn kid<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn kid_text<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    kid(n, name).and_then(|c| c.text()).unwrap_or("").trim()
}

pub(crate) fn is_settings_query(body: &[u8]) -> bool {
    parse(body).is_ok_and(|d| kid_text(d.root_element(), "id") == SETTINGS_FORM_ID)
}

#[derive(Clone, Debug)]
pub(crate) struct SettingsForm {
    pub(crate) fid: String,
    pub(crate) list_fid: String,
    next_id: usize,
    first_page: usize,
    mains: usize,
    added: Vec<(String, String)>,
    main_page: Option<MainPage>,
    focus: Option<usize>,
    title: Option<String>,
}

struct Params<'a, 'i> {
    source: Node<'a, 'i>,
    settings: Node<'a, 'i>,
    user: Node<'a, 'i>,
    fixed: Node<'a, 'i>,
}

fn params<'a, 'i>(root: Node<'a, 'i>) -> Result<Params<'a, 'i>, QueryError> {
    let prms =
        kid(root, "prms").ok_or_else(|| unobserved("the settings form without parameters"))?;
    let mut found: Vec<(&str, Node)> = Vec::new();
    for p in prms.children().filter(|c| c.is_element()) {
        let name = kid_text(p, "name");
        let val = kid(p, "val")
            .ok_or_else(|| unobserved(format!("the parameter {name} without a value")))?;
        if !matches!(
            name,
            "ИсточникДоступныхНастроек"
                | "Настройки"
                | "ПользовательскиеНастройки"
                | "ФиксированныеНастройки"
        ) {
            return Err(unobserved(format!(
                "the parameter {name} of the settings form of a list"
            )));
        }
        found.push((name, val));
    }
    let get = |n: &str| {
        found
            .iter()
            .find(|(k, _)| *k == n)
            .map(|(_, v)| *v)
            .ok_or_else(|| {
                unobserved(format!(
                    "the settings form of a list without the parameter {n}"
                ))
            })
    };
    Ok(Params {
        source: get("ИсточникДоступныхНастроек")?,
        settings: get("Настройки")?,
        user: get("ПользовательскиеНастройки")?,
        fixed: get("ФиксированныеНастройки")?,
    })
}

pub(crate) fn source_form(body: &[u8]) -> Result<String, QueryError> {
    let d = parse(body)?;
    let p = params(d.root_element())?;
    let id =
        kid(p.source, "sourceID").ok_or_else(|| unobserved("a settings source without its id"))?;
    if id.attribute((NS_XSI, "type")).map(|t| t.rsplit(':').next())
        != Some(Some("ULSettingsSourceFormCreationParam"))
    {
        return Err(unobserved(
            "a settings source of another kind than a list form",
        ));
    }
    Ok(kid_text(id, "formUUID").to_string())
}

pub(crate) fn open_settings(
    cfg: &Configuration,
    t: &MainTable,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
) -> Result<(String, SettingsForm), QueryError> {
    let field = |path: &str| {
        fields_of(cfg, t).ok().and_then(|fields| {
            fields
                .into_iter()
                .find(|f| f.int == path || f.rus == Some(path))
                .map(|f| (f.title, f.kind, f.folders))
        })
    };
    let elements = super::elements::elements(cfg, SETTINGS_FORM_ID)
        .map_err(|e| unobserved(format!("the items of the settings form of a list: {e:?}")))?;
    open_with(cfg, &elements, body, seq, tokens, &field)
}

pub(crate) fn call_list_settings(
    cfg: &Configuration,
    t: Option<&MainTable>,
    sf: &mut SettingsForm,
    body: &[u8],
    tokens: &Tokens,
) -> Result<String, QueryError> {
    let field = |path: &str| {
        t.and_then(|t| fields_of(cfg, t).ok()).and_then(|fields| {
            fields
                .into_iter()
                .find(|f| f.int == path || f.rus == Some(path))
                .map(|f| (f.title, f.kind, f.folders))
        })
    };
    let elements = super::elements::elements(cfg, SETTINGS_FORM_ID)
        .map_err(|e| unobserved(format!("the items of the settings form of a list: {e:?}")))?;
    call_settings_form(cfg, &elements, &field, sf, body, tokens)
}

pub(crate) fn filter_field(
    cfg: &Configuration,
    t: &MainTable,
    left: &str,
) -> Result<(String, String), QueryError> {
    let fields = fields_of(cfg, t)?;
    let field = |path: &str| {
        fields
            .iter()
            .find(|f| f.int == path || f.rus == Some(path))
            .map(|f| (f.title.clone(), f.kind.clone(), f.folders.clone()))
    };
    let c = comparison_of(&field, left)?;
    Ok((c.title, c.choice))
}

type FieldOf<'a> = dyn Fn(&str) -> Option<(String, Kind, Option<String>)> + 'a;

fn open_with(
    cfg: &Configuration,
    elements: &str,
    body: &[u8],
    seq: u64,
    tokens: &Tokens,
    field: &FieldOf<'_>,
) -> Result<(String, SettingsForm), QueryError> {
    let text =
        std::str::from_utf8(body).map_err(|_| QueryError::Request("query: not UTF-8".into()))?;
    let d = parse(body)?;
    let p = params(d.root_element())?;
    let sid =
        kid(p.source, "sourceID").ok_or_else(|| unobserved("a settings source without its id"))?;
    if p.source.attribute("behaviour") != Some("2") || kid_text(sid, "kind") != "0" {
        return Err(unobserved(
            "a settings source of a list other than observed",
        ));
    }
    let list_fid = kid_text(sid, "formUUID").to_string();
    let data = raw_text(text, "dl:data")
        .ok_or_else(|| unobserved("a settings source without its data"))?;
    let kinds: Vec<&str> = p
        .user
        .children()
        .filter(|c| c.is_element())
        .map(|c| {
            c.attribute((NS_XSI, "type"))
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("")
        })
        .collect();
    let added = additional_items(p.user)?;
    if kinds.first() == Some(&"FilterItemComparison") && !added.is_empty() {
        return Err(unobserved(
            "the settings form of a list with an additional user setting beside a filter item of its user settings",
        ));
    }
    let comparison = match kinds.first() {
        Some(&"FilterItemComparison") => Some(comparison_item(p.settings, p.user, field)?),
        _ => None,
    };
    let mut shown = Vec::new();
    for a in &added {
        check_view_mode(a)?;
        shown.push((
            compared_with_value(&a.comparison),
            comparison_of(field, &a.left)?,
        ));
    }
    let generated = generated_items(cfg, &kinds, comparison.as_ref(), &shown, elements)?;
    for k in p.fixed.children().filter(|c| c.is_element()) {
        if !matches!(k.tag_name().name(), "filter" | "dataParameters") {
            return Err(unobserved(format!(
                "the settings form of a list with fixed settings ({})",
                k.tag_name().name()
            )));
        }
    }
    let mut props = String::from("<props><uo:v>");
    write_settings(&mut props, "settings", p.settings, false)?;
    props.push_str(&format!(
        "<source xmlns=\"{NS_DCS_SETTINGS}\" behaviour=\"2\"><sourceID xmlns:dl=\"{NS_DL}\" \
xsi:type=\"dl:ULSettingsSourceFormCreationParam\"><dl:kind>0</dl:kind><dl:formUUID>"
    ));
    escape(&list_fid, &mut props);
    props.push_str("</dl:formUUID><dl:data>");
    props.push_str(data);
    props.push_str("</dl:data></sourceID></source>");
    write_settings(&mut props, "userSettings", p.user, true)?;
    write_settings(&mut props, "fixedSettings", p.fixed, false)?;
    props.push_str("</uo:v></props>");
    let fid = super::session::uuid_of(format!("list-settings:{seq}:{list_fid}").as_bytes());
    let answer = super::sysform_settings::opening_answer(&super::sysform_settings::Opening {
        fid: &fid,
        fover: &tokens.fover,
        confver: &tokens.confver,
        elchs: &generated.elemcs,
        props: &props,
        cd: &generated.cd,
        dd: &generated.dd,
        picmnf: &generated.picmnf,
        hippo: &generated.hippo(),
        thin_window: !compat_before(cfg, &[8, 3, 18]),
    });
    let next_id = generated
        .elemcs
        .match_indices("<lf:elemcs type=\"0\" id=\"")
        .filter_map(|(at, m)| {
            let rest = &generated.elemcs[at + m.len()..];
            rest[..rest.find('"')?].parse::<usize>().ok()
        })
        .max()
        .map_or(generated.first_page, |l| l + 2);
    let mut sf = SettingsForm {
        fid,
        list_fid,
        next_id,
        first_page: generated.first_page,
        mains: generated.mains,
        added: Vec::new(),
        main_page: None,
        focus: Some(generated.focus),
        title: None,
    };
    if let Some(page) = generated.added_page {
        let mut from = sf.clone();
        from.next_id = page;
        let built = main_items(cfg, elements, field, &from, &added, None)?;
        if built.page.id != page || built.next != generated.b_start {
            return Err(unobserved(
                "the page «Основные» of the opening of the settings form of a list unlike that of its update",
            ));
        }
        sf.main_page = Some(built.page);
        sf.added = added
            .iter()
            .map(|a| (a.left.clone(), a.comparison.clone()))
            .collect();
    }
    Ok((answer, sf))
}

struct Comparison {
    title: String,
    choice: String,
}

fn comparison_item(
    settings: Node,
    user: Node,
    field: &FieldOf<'_>,
) -> Result<Comparison, QueryError> {
    let item = user
        .children()
        .find(|c| c.is_element())
        .ok_or_else(|| unobserved("a filter item of the user settings without itself"))?;
    let id = kid_text(item, "userSettingID");
    let own = settings
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .find(|n| {
            n.attribute((NS_XSI, "type"))
                .is_some_and(|t| t.ends_with("FilterItemComparison"))
                && kid_text(*n, "userSettingID") == id
        })
        .ok_or_else(|| unobserved("a filter item of the user settings not in the settings"))?;
    comparison_of(field, kid_text(own, "left"))
}

pub(crate) struct Generated {
    pub(crate) elemcs: String,
    pub(crate) created_a: usize,
    pub(crate) cd: String,
    pub(crate) focus: usize,
    pub(crate) dd: String,
    pub(crate) picmnf: String,
    pub(crate) pre: String,
    pub(crate) post: String,
    pub(crate) first_page: usize,
    pub(crate) mains: usize,
    pub(crate) added_page: Option<usize>,
    pub(crate) b_start: usize,
}

impl Generated {
    pub(crate) fn hippo(&self) -> String {
        format!(
            "<key>{}</key><pre>{}</pre><post>{}</post>",
            patch_key(&self.pre, &self.post),
            self.pre,
            self.post
        )
    }
}

pub(crate) fn patch_key(pre: &str, post: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(pre.as_bytes());
    h.update(post.as_bytes());
    let d = h.finalize();
    let mut key: String = d[..16].iter().map(|b| format!("{b:02X}")).collect();
    let len = u32::try_from(pre.len() + post.len()).unwrap_or(u32::MAX);
    key.extend(len.to_le_bytes().iter().map(|b| format!("{b:02X}")));
    key.push_str("00000000");
    key
}

pub(crate) fn with_layout_keys(text: &str) -> Option<String> {
    const EMPTY: &str = "<key/>";
    let mut out = String::new();
    let mut done = 0;
    for (at, _) in text.match_indices(EMPTY) {
        let of_layout = text[..at]
            .rfind('<')
            .is_some_and(|k| text[k..at].starts_with("<hippo") && text[k..at].ends_with('>'));
        if !of_layout {
            continue;
        }
        let rest = &text[at + EMPTY.len()..];
        let rest = &rest[..rest.find("</hippo>").unwrap_or(rest.len())];
        let part = |tag: &str| {
            rest.split_once(&format!("<{tag}>"))
                .and_then(|(_, r)| r.split_once(&format!("</{tag}>")))
                .map_or("", |(inside, _)| inside)
        };
        let (pre, post) = (part("pre"), part("post"));
        out.push_str(&text[done..at]);
        if !pre.is_empty() {
            out.push_str(&format!("<key>{}</key>", patch_key(pre, post)));
        }
        done = at + EMPTY.len();
    }
    if done == 0 {
        return None;
    }
    out.push_str(&text[done..]);
    Some(out)
}

#[derive(Clone)]
struct PageIds {
    a: usize,
    b: usize,
    root: usize,
    prefix: String,
    data_ids: Vec<String>,
    data_name: String,
    title: String,
    choice: String,
    untitled: bool,
    usual_written: bool,
}

impl super::composer_items::Ids for PageIds {
    fn id(&self, at: super::composer_items::At) -> String {
        let base = match at.0 {
            super::composer_items::Phase::A => self.a,
            super::composer_items::Phase::B => self.b,
        };
        (base + usize::from(at.1)).to_string()
    }
    fn root(&self) -> String {
        self.root.to_string()
    }
    fn prefix(&self) -> &str {
        &self.prefix
    }
    fn data_ids(&self) -> &[String] {
        &self.data_ids
    }
    fn data_name(&self) -> &str {
        &self.data_name
    }
    fn root_name(&self) -> &str {
        "КомпоновщикНастроекПользовательскиеНастройки"
    }
    fn item_title(&self) -> &str {
        &self.title
    }
    fn untitled(&self) -> bool {
        self.untitled
    }
    fn item_choice(&self) -> &str {
        &self.choice
    }
    fn usual_written(&self) -> bool {
        self.usual_written
    }
}

fn bar_items<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children()
        .filter(|c| matches!(c.tag_name().name(), "group" | "button"))
        .collect()
}

fn bar_again(elements: &str, from: usize) -> Result<(String, String), QueryError> {
    let d = xml_tree::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| unobserved(format!("the items of the settings form: {e}")))?;
    let bar = d
        .descendants()
        .find(|n| n.tag_name().name() == "autoCommandBar")
        .ok_or_else(|| unobserved("the settings form without its command bar"))?;
    fn removed(n: Node<'_, '_>, out: &mut String) {
        for c in bar_items(n) {
            removed(c, out);
            out.push_str(&format!(
                "<lf:elemcs type=\"1\" id=\"{}\"/>",
                c.attribute("id").unwrap_or_default()
            ));
        }
    }
    let mut gone = String::new();
    removed(bar, &mut gone);
    let text = d.input_text();
    let mut again = String::new();
    let mut next = from;
    fn create(n: Node<'_, '_>, pid: &str, next: &mut usize, out: &mut String, text: &str) {
        for c in bar_items(n) {
            let id = next.to_string();
            *next += 2;
            let tag = c.tag_name().name();
            let class = if tag == "group" {
                "2883b55c-ecd7-431a-9da5-46fb5127d8ee"
            } else {
                "b7adf1e3-d997-4e79-b49c-e190276230ad"
            };
            let mut name = String::new();
            escape(c.attribute("name").unwrap_or_default(), &mut name);
            out.push_str(&format!(
                "<lf:elemcs type=\"0\" id=\"{id}\" pid=\"{pid}\" aid=\"0\" name=\"{name}\"><lf:guid>{class}</lf:guid></lf:elemcs>"
            ));
            out.push_str(&format!("<lf:elemcs type=\"3\" id=\"{id}\"><lf:{tag}"));
            for a in c
                .attributes()
                .filter(|a| !matches!(a.name(), "id" | "name"))
            {
                out.push_str(&format!(" {}=\"", a.name()));
                escape(a.value(), out);
                out.push('"');
            }
            let kept: Vec<_> = c
                .children()
                .filter(|k| k.is_element())
                .filter(|k| !matches!(k.tag_name().name(), "predefined" | "group" | "button"))
                .collect();
            if kept.is_empty() {
                out.push_str("/>");
            } else {
                out.push('>');
                for k in kept {
                    out.push_str(&text[k.range()]);
                }
                out.push_str(&format!("</lf:{tag}>"));
            }
            out.push_str("</lf:elemcs>");
            create(c, &id, next, out, text);
        }
    }
    create(bar, "-1", &mut next, &mut again, text);
    Ok((gone, again))
}

fn layout_patch(
    cfg: &Configuration,
    form_id: &str,
    elements: &str,
    pages: &[(Vec<super::composer_items::Node>, Option<&str>)],
    ids: &[PageIds],
) -> Result<(String, String), QueryError> {
    use super::composer_items as ci;
    const ROOT: &str = "КомпоновщикНастроекПользовательскиеНастройки";
    let mut inner = String::new();
    let mut main_end = None;
    let mut titles = super::elements::field_titles(cfg, form_id);
    for ((p, _), i) in pages.iter().zip(ids) {
        let mut one = String::new();
        ci::write_elements(&mut one, i, p);
        if i.root == 1 {
            inner.push_str(&one);
            if main_end.is_none() {
                main_end = inner.rfind("</lf:group>");
            }
        } else {
            let end = main_end
                .ok_or_else(|| unobserved("a main item of the user settings without its page"))?;
            inner.insert_str(end, &one);
            main_end = Some(end + one.len());
        }
        titles.extend(ci::titles_of(i, p));
    }
    let start = elements
        .find("<lf:group id=\"1\" ")
        .ok_or_else(|| unobserved("the settings form without the group of its user settings"))?;
    let end = elements[start..]
        .find("</lf:group>")
        .map(|e| start + e + "</lf:group>".len())
        .ok_or_else(|| unobserved("the settings form without the group of its user settings"))?;
    let full = format!(
        "{}<lf:group id=\"1\" name=\"{ROOT}\" kind=\"Pages\">{inner}</lf:group>{}",
        &elements[..start],
        &elements[end..]
    );
    let hidden = std::collections::BTreeSet::new();
    let pictures = std::collections::BTreeMap::new();
    let form = super::hippo::Form {
        titles: &titles,
        hidden: &hidden,
        cfg,
        id: form_id,
        pictures: &pictures,
    };
    let layout = super::hippo::layouter(&full, &form)
        .map_err(|e| unobserved(format!("the layout of the user settings: {e}")))?;
    let mut pre = String::new();
    let mut post = String::new();
    let mut rest = layout.as_str();
    while let Some(at) = rest.find("<hlfl:item name=\"") {
        let tail = &rest[at..];
        let end = item_end(tail).ok_or_else(|| unobserved("a layout item without its end"))?;
        let item = &tail[..end];
        rest = &tail[end..];
        let name = &item["<hlfl:item name=\"".len()..];
        let name = &name[..name.find('"').unwrap_or(0)];
        if name.starts_with(ROOT) && item.contains(" create=\"true\"") {
            let (p, q) = split_created(item, name);
            pre.push_str(&p);
            post.push_str(&q);
        }
    }
    Ok((pre, post))
}

fn item_end(t: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut i = 0;
    while i < t.len() {
        let r = &t[i..];
        if r.starts_with("</hlfl:item>") {
            depth = depth.checked_sub(1)?;
            i += "</hlfl:item>".len();
            if depth == 0 {
                return Some(i);
            }
        } else if r.starts_with("<hlfl:item>") || r.starts_with("<hlfl:item ") {
            let close = r.find('>')?;
            if !r[..close].ends_with('/') {
                depth += 1;
            }
            i += close + 1;
        } else {
            i += r.chars().next()?.len_utf8();
        }
    }
    None
}

fn post_attrs(ty: &str) -> &'static [&'static str] {
    match ty {
        "CommandBar" => &["source"],
        "Table" => &[
            "inplEdit",
            "initTreeView",
            "rowSel",
            "horLines",
            "horLinesBWD",
            "verLinesBWD",
            "startDrag",
            "drag",
        ],
        "TableColumn" => &[
            "editMode",
            "choice",
            "finalInputByStringChoiceDataGetMode",
            "searchOnInput",
        ],
        "TextBox" => &[
            "autoChoice",
            "autoMark",
            "choice",
            "choiceHistory",
            "finalInputByStringChoiceDataGetMode",
            "searchOnInput",
        ],
        _ => &[],
    }
}

fn split_created(item: &str, name: &str) -> (String, String) {
    let Some(at) = item.find("<hlfl:elem xsi:type=\"hlfl:") else {
        return (item.to_string(), String::new());
    };
    let ty_start = at + "<hlfl:elem xsi:type=\"hlfl:".len();
    let ty = &item[ty_start..ty_start + item[ty_start..].find('"').unwrap_or(0)];
    let open_end = at + item[at..].find('>').unwrap_or(0);
    let self_closing = item[..open_end].ends_with('/');
    let attrs_text =
        &item[ty_start + ty.len() + 1..if self_closing { open_end - 1 } else { open_end }];
    let post_set = post_attrs(ty);
    let mut keep = String::new();
    let mut moved = String::new();
    let mut r = attrs_text;
    while let Some(eq) = r.find("=\"") {
        let key = r[..eq].trim();
        let after = &r[eq + 2..];
        let close = after.find('"').unwrap_or(0);
        let attr = format!(" {key}=\"{}\"", &after[..close]);
        if post_set.contains(&key) {
            moved.push_str(&attr);
        } else {
            keep.push_str(&attr);
        }
        r = &after[close + 1..];
    }
    let mut body = item[open_end + 1..].to_string();
    let mut inside = String::new();
    if ty == "Command" {
        for (open, close) in [
            ("<hlfl:tooltip>", "</hlfl:tooltip>"),
            ("<hlfl:shortCut", "</hlfl:shortCut>"),
        ] {
            if let Some(a) = body.find(open)
                && let Some(b) = body[a..].find(close)
            {
                let part = body[a..a + b + close.len()].to_string();
                body.replace_range(a..a + b + close.len(), "");
                inside.push_str(
                    &part
                        .replace("<Key xmlns=\"http://v8.1c.ru/8.1/data/ui\" ", "<v8ui:Key ")
                        .replace("</Key>", "</v8ui:Key>"),
                );
            }
        }
    }
    if matches!(ty, "Table" | "TableColumn")
        && let Some(e) = body.find("<hlfl:e formItem=")
        && let Some(close) = body[e..].find('>')
        && let Some(ro) = body[e..e + close].find(" readOnly=\"true\"")
    {
        body.replace_range(e + ro..e + ro + " readOnly=\"true\"".len(), "");
        inside.push_str("<hlfl:e readOnly=\"true\"/>");
    }
    let pre = format!(
        "{}{keep}{}{body}",
        &item[..ty_start + ty.len() + 1],
        if self_closing { "/>" } else { ">" }
    );
    if moved.is_empty() && inside.is_empty() {
        return (pre, String::new());
    }
    let mut esc_name = String::new();
    escape(name, &mut esc_name);
    let post = if inside.is_empty() {
        format!(
            "<hlfl:item name=\"{esc_name}\"><hlfl:elem xsi:type=\"hlfl:{ty}\"{moved}/></hlfl:item>"
        )
    } else {
        format!(
            "<hlfl:item name=\"{esc_name}\"><hlfl:elem xsi:type=\"hlfl:{ty}\"{moved}>{inside}</hlfl:elem></hlfl:item>"
        )
    };
    (pre, post)
}

fn generated_items(
    cfg: &Configuration,
    kinds: &[&str],
    comparison: Option<&Comparison>,
    added: &[(bool, Comparison)],
    elements: &str,
) -> Result<Generated, QueryError> {
    const ORDER: [&str; 5] = [
        "FilterItemComparison",
        "Filter",
        "Order",
        "ConditionalAppearance",
        "SettingStructure",
    ];
    let refuse = || {
        unobserved(format!(
            "the settings form of a list with the user settings {kinds:?}"
        ))
    };
    let mut last = None;
    for k in kinds {
        let at = ORDER.iter().position(|o| o == k).ok_or_else(refuse)?;
        if last.is_some_and(|l| l >= at) {
            return Err(refuse());
        }
        last = Some(at);
    }
    let items: Vec<UserItem> = kinds
        .iter()
        .enumerate()
        .map(|(n, k)| match *k {
            "FilterItemComparison" if n == 0 => Ok(UserItem {
                part: Part::Comparison,
                title: comparison.map(|c| c.title.clone()).unwrap_or_default(),
                choice: comparison.map(|c| c.choice.clone()).unwrap_or_default(),
            }),
            "Filter" => Ok(UserItem::of(Part::Filter)),
            "Order" => Ok(UserItem::of(Part::Order)),
            "ConditionalAppearance" => Ok(UserItem::of(Part::Appearance)),
            "SettingStructure" => Ok(UserItem::of(Part::Structure)),
            _ => Err(refuse()),
        })
        .collect::<Result<_, _>>()?;
    let mut items = items;
    items.extend(added.iter().map(|(value, c)| UserItem {
        part: Part::Added { value: *value },
        title: c.title.clone(),
        choice: c.choice.clone(),
    }));
    let at = Composer {
        form_id: SETTINGS_FORM_ID,
        data_ids: &["1"],
        data_name: "КОМПОНОВЩИКНАСТРОЕК",
    };
    let mut g = generate(cfg, &at, &items, elements).map_err(|_| refuse())?;
    g.cd.insert_str(0, "<m><ccn>settingsComposer</ccn></m>");
    g.dd.insert_str(0, &main_state(cfg, g.focus));
    Ok(g)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Comparison,
    Added {
        value: bool,
    },
    Parameter {
        always: bool,
        mark: bool,
        beginning: bool,
    },
    GroupUse,
    Selection,
    Filter,
    Order,
    Appearance,
    Structure,
    None,
}

pub(crate) struct UserItem {
    pub(crate) part: Part,
    pub(crate) title: String,
    pub(crate) choice: String,
}

impl UserItem {
    pub(crate) fn of(part: Part) -> Self {
        Self {
            part,
            title: String::new(),
            choice: String::new(),
        }
    }
}

pub(crate) struct Composer<'a> {
    pub(crate) form_id: &'a str,
    pub(crate) data_ids: &'a [&'a str],
    pub(crate) data_name: &'a str,
}

pub(crate) const REPORT_COMPOSER: [&str; 2] = ["1", "0:b9754f01-29e9-11d6-a3c7-0050bae0a776"];

pub(crate) fn generate(
    cfg: &Configuration,
    at: &Composer<'_>,
    items: &[UserItem],
    elements: &str,
) -> Result<Generated, QueryError> {
    let refuse = || {
        unobserved(format!(
            "the settings form with the user settings {:?}",
            items.iter().map(|i| i.part).collect::<Vec<_>>()
        ))
    };
    let report = at.data_ids.len() > 1;
    let main = |p: Part| {
        matches!(
            p,
            Part::Comparison | Part::Added { .. } | Part::Parameter { .. } | Part::GroupUse
        )
    };
    let shown: Vec<(usize, &UserItem)> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.part != Part::None)
        .collect();
    let mains = shown.iter().filter(|(_, i)| main(i.part)).count();
    let first_main = shown.iter().position(|(_, i)| main(i.part));
    if let Some(fm) = first_main
        && fm > 0
        && !shown
            .iter()
            .filter(|(_, i)| main(i.part))
            .all(|(_, i)| matches!(i.part, Part::Added { .. }))
    {
        return Err(refuse());
    }
    let page_holder = first_main.unwrap_or(0);
    for (n, (_, i)) in shown.iter().enumerate() {
        if !main(i.part)
            && !(report && i.part == Part::Structure)
            && shown[..n].iter().any(|(_, j)| j.part == i.part)
        {
            return Err(refuse());
        }
    }
    let first = shown.iter().position(|(_, i)| {
        !main(i.part) && i.part != Part::Appearance && !(report && i.part == Part::Structure)
    });
    if shown.is_empty() || (first.is_none() && mains == 0) {
        return Err(refuse());
    }
    use super::composer_items as ci;
    let mut pages: Vec<(Vec<ci::Node>, Option<&str>)> = Vec::new();
    for (k, (_, i)) in shown.iter().enumerate() {
        let is_first = Some(k) == first;
        let mut nodes = match i.part {
            Part::Comparison => (ci::filter_item(), None),
            Part::Added { value } => (ci::filter_item_of(value), None),
            Part::Parameter {
                always,
                mark,
                beginning,
            } => (ci::parameter(always, mark, beginning), None),
            Part::GroupUse => (ci::group_use(), None),
            Part::Selection if report => (ci::selection(is_first), Some("10009:SELECTION")),
            Part::Filter if is_first || report => (ci::filter(is_first), Some("10007:FILTER")),
            Part::Order => (ci::order_of(is_first, report), Some("10008:ORDER")),
            Part::Appearance => (ci::appearance(), Some("10010:CONDITIONALAPPEARANCE")),
            Part::Structure if report => (ci::report_structure(), Some("10011:STRUCTURE")),
            Part::Structure if !is_first => (ci::structure(), Some("10011:STRUCTURE")),
            _ => return Err(refuse()),
        };
        if main(i.part) && k != page_holder {
            nodes.0 = ci::off_page(nodes.0);
        }
        pages.push(nodes);
    }
    let usual_written = !compat_before(cfg, &[8, 3, 20]);
    let mut a_bases = Vec::new();
    let mut next = greatest_id(elements) + 1;
    for (p, _) in &pages {
        a_bases.push(next);
        next += usize::from(ci::span(p, ci::Phase::A));
    }
    let mut b_bases = Vec::new();
    for (p, _) in &pages {
        b_bases.push(next);
        next += usize::from(ci::span(p, ci::Phase::B));
    }
    let f = next;
    let page_ids: Vec<PageIds> = pages
        .iter()
        .zip(&shown)
        .enumerate()
        .map(|(k, ((_, part), (n, item)))| {
            let mut data_ids: Vec<String> = at.data_ids.iter().map(|i| (*i).to_string()).collect();
            data_ids.push("1".into());
            data_ids.push(format!("{n}:e67e2953-cebe-4d97-bb93-12b17e6384f8"));
            let mut data_name = format!("{}.USERSETTINGS[{n}]", at.data_name);
            if let Some((id, name)) = part.and_then(|p| p.split_once(':')) {
                data_ids.push(id.into());
                data_name.push('.');
                data_name.push_str(name);
            }
            PageIds {
                a: a_bases[k],
                b: b_bases[k],
                root: if main(item.part) && k != page_holder {
                    a_bases[page_holder]
                } else {
                    1
                },
                prefix: format!("КомпоновщикНастроекПользовательскиеНастройкиЭлемент{n}"),
                data_ids,
                data_name,
                title: item.title.clone(),
                choice: item.choice.clone(),
                untitled: matches!(item.part, Part::Added { .. })
                    && item.title.is_empty()
                    && item.choice.is_empty(),
                usual_written,
            }
        })
        .collect();
    let created = |phase: ci::Phase, out: &mut String| {
        for ((p, _), ids) in pages.iter().zip(&page_ids) {
            let part: Vec<ci::Node> = p.iter().filter(|n| n.at.0 == phase).cloned().collect();
            ci::write_created(out, ids, &part);
        }
    };
    let mut elemcs =
        String::from("<lf:elemcs type=\"3\" id=\"1\"><lf:group kind=\"Pages\"/></lf:elemcs>");
    created(ci::Phase::A, &mut elemcs);
    if page_holder > 0 {
        let page_at = format!(
            "<lf:elemcs type=\"0\" id=\"{}\" pid=\"1\" aid=\"0\" ",
            a_bases[page_holder]
        );
        let at = elemcs
            .find(&page_at)
            .ok_or_else(|| unobserved("the page «Основные» of the settings form not created"))?;
        elemcs.replace_range(
            at..at + page_at.len(),
            &format!(
                "<lf:elemcs type=\"0\" id=\"{}\" pid=\"1\" aid=\"{}\" ",
                a_bases[page_holder], a_bases[0]
            ),
        );
    }
    let created_a = elemcs.len();
    if f > b_bases[0] {
        let (removed, again) = bar_again(elements, f)?;
        elemcs.push_str(&removed);
        created(ci::Phase::B, &mut elemcs);
        elemcs.push_str(&again);
    }
    let on_main = |k: usize| main(shown[k].1.part);
    for pass in [true, false] {
        for (k, ((p, _), ids)) in pages.iter().zip(&page_ids).enumerate() {
            if on_main(k) == pass {
                ci::write_types(&mut elemcs, ids, p);
            }
        }
    }
    let mut cd = String::new();
    for ((p, _), ids) in pages.iter().zip(&page_ids) {
        ci::write_controls(&mut cd, ids, p);
    }
    let (pre, post) = if page_holder > 0 {
        let order: Vec<usize> = std::iter::once(page_holder)
            .chain((0..pages.len()).filter(|k| *k != page_holder))
            .collect();
        let laid: Vec<_> = order.iter().map(|k| pages[*k].clone()).collect();
        let laid_ids: Vec<_> = order.iter().map(|k| page_ids[*k].clone()).collect();
        layout_patch(cfg, at.form_id, elements, &laid, &laid_ids)?
    } else {
        layout_patch(cfg, at.form_id, elements, &pages, &page_ids)?
    };
    let (focus, page) = if mains > 0 {
        let field = pages[page_holder]
            .0
            .iter()
            .find(|n| matches!(n.kind, ci::Kind::Field(_)))
            .map(|n| n.at.1)
            .ok_or_else(refuse)?;
        (
            a_bases[page_holder] + usize::from(field),
            "Основные".to_string(),
        )
    } else {
        (a_bases[0] + 6, format!("Элемент{}", shown[0].0))
    };
    let dd = format!("<g id=\"1\" cp=\"КомпоновщикНастроекПользовательскиеНастройки{page}\"/>");
    let picmnf = picture_manifests(&pre, &post)?;
    Ok(Generated {
        elemcs,
        created_a,
        cd,
        focus,
        dd,
        picmnf,
        pre,
        post,
        first_page: a_bases[0],
        mains,
        added_page: (page_holder > 0).then(|| a_bases[page_holder]),
        b_start: b_bases[0],
    })
}

fn greatest_id(elements: &str) -> usize {
    elements
        .match_indices(" id=\"")
        .filter_map(|(at, m)| {
            let rest = &elements[at + m.len()..];
            rest[..rest.find('"')?].parse::<usize>().ok()
        })
        .max()
        .unwrap_or(0)
}

fn picture_manifests(pre: &str, post: &str) -> Result<String, QueryError> {
    let mut urls: Vec<&str> = Vec::new();
    for part in [pre, post] {
        for (at, _) in part.match_indices("url=\"") {
            let u = &part[at + 5..];
            let u = &u[..u.find('"').unwrap_or(0)];
            if !urls.contains(&u) {
                urls.push(u);
            }
        }
    }
    let head = if urls.len() <= 8 { 0 } else { 9 };
    let (first_urls, rest) = urls.split_at(head);
    let mut picmnf = String::new();
    for u in rest.iter().rev().chain(first_urls.iter()) {
        picmnf.push_str(super::hippo::picture_manifest(u).ok_or_else(|| {
            unobserved(format!(
                "the manifest of the picture {u} of the settings form"
            ))
        })?);
    }
    Ok(picmnf)
}

fn raw_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let a = text.find(&open)? + open.len();
    let b = text[a..].find(&format!("</{tag}>"))?;
    Some(&text[a..a + b])
}

fn write_settings(out: &mut String, name: &str, val: Node, user: bool) -> Result<(), QueryError> {
    use yellowcode_core::remote::planner::{X, xml::Writer};
    let mut x = X::from_node(val, false);
    for k in &x.kids {
        if k.ns != NS_DCS_SETTINGS {
            return Err(unobserved(format!(
                "an item {} of the {name} of a list",
                k.name
            )));
        }
    }
    if user {
        for k in &mut x.kids {
            super::query::with_item_ids(k);
        }
    } else {
        super::query::with_item_ids(&mut x);
    }
    out.push_str(&format!("<{name}{SETTINGS_DECLS}"));
    if x.kids.is_empty() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    let mut w = Writer::new(out, PREFIXES);
    for k in &x.kids {
        w.element(k, NS_DCS_SETTINGS);
    }
    out.push_str(&format!("</{name}>"));
    Ok(())
}

pub(crate) fn ul_form(body: &[u8]) -> Result<String, QueryError> {
    let d = parse(body)?;
    let r = d.root_element();
    let ul = kid(r, "ulForm")
        .ok_or_else(|| unobserved("a request of the composer without its list form"))?;
    if kid_text(ul, "kind") != "0" {
        return Err(unobserved(
            "a request of the composer of another kind than a list form",
        ));
    }
    if !kid_text(r, "setupObjectPath").is_empty() {
        return Err(unobserved(
            "a request of the composer of a nested setup object",
        ));
    }
    Ok(kid_text(ul, "formUUID").to_string())
}

pub(super) fn answer(items: &str) -> String {
    format!(
        "{PROLOG}<request xmlns=\"{NS_WS}\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"{NS_XSI}\">{items}</request>"
    )
}

pub(crate) fn initial_info() -> String {
    answer("<haveParameterFields>false</haveParameterFields>")
}

pub(crate) fn initial_info_for_list(
    cfg: &Configuration,
    app: &appobj::Application,
    exs: &mut dyn super::host::ExecSource,
    query_text: Option<&str>,
    body: &[u8],
) -> Result<String, QueryError> {
    let d = parse(body)?;
    if d.root_element()
        .children()
        .any(|c| c.is_element() && c.tag_name().name() == "userFieldInfo")
    {
        return Err(unobserved("dcs?cmd=getInitialInfo with userFieldInfo"));
    }
    let Some(qtext) = query_text.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(initial_info());
    };
    let scanned = scan_query_params(qtext);
    if scanned.is_empty() {
        return Ok(initial_info());
    }
    let ex = exs
        .execution(app)
        .map_err(|e| unobserved(format!("dcs?cmd=getInitialInfo: {e}")))?;
    initial_info_from_query(cfg, ex, qtext, &scanned)
}

struct ScannedQueryParam {
    data_path_int: String,
    data_path_rus: String,
    title: String,
    is_hidden: bool,
    value_list_allowed: bool,
    implicit_date: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum QTok {
    Word(String),
    Param(String),
    Dot,
    LParen,
    RParen,
    Comma,
    Other,
}

fn tokenize_query(text: &str) -> Vec<QTok> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    let mut out = Vec::new();
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '-' && chars.get(i + 1) == Some(&'-') {
            i += 2;
            while let Some(&ch) = chars.get(i) {
                i += 1;
                if ch == '\n' {
                    break;
                }
            }
            continue;
        }
        if c == '"' {
            i += 1;
            while let Some(&ch) = chars.get(i) {
                i += 1;
                if ch == '"' {
                    if chars.get(i) == Some(&'"') {
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            out.push(QTok::Other);
            continue;
        }
        if c == '&' {
            i += 1;
            let start = i;
            while let Some(&ch) = chars.get(i) {
                if ch.is_alphanumeric() || ch == '_' {
                    i += 1;
                } else {
                    break;
                }
            }
            if i > start {
                let name: String = chars.get(start..i).unwrap_or_default().iter().collect();
                out.push(QTok::Param(name));
            }
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while let Some(&ch) = chars.get(i) {
                if ch.is_alphanumeric() || ch == '_' {
                    i += 1;
                } else {
                    break;
                }
            }
            let word: String = chars.get(start..i).unwrap_or_default().iter().collect();
            out.push(QTok::Word(word));
            continue;
        }
        match c {
            '.' => out.push(QTok::Dot),
            '(' => out.push(QTok::LParen),
            ')' => out.push(QTok::RParen),
            ',' => out.push(QTok::Comma),
            _ => out.push(QTok::Other),
        }
        i += 1;
    }
    out
}

enum VtKind {
    SinglePeriod,
    PeriodRange,
    Other,
}

fn vt_kind(name: &str) -> Option<VtKind> {
    let f = bsl_prim::fold_name(name);
    match f.as_str() {
        "остатки" | "balances" | "срезпоследних" | "slicelast" | "срезпервых" | "slicefirst" => {
            Some(VtKind::SinglePeriod)
        }
        "обороты"
        | "turnovers"
        | "остаткииобороты"
        | "balancesandturnovers"
        | "оборотыдткт"
        | "turnoversdrcr"
        | "движенияссубконто"
        | "recordswithextdimensions" => Some(VtKind::PeriodRange),
        "границы" | "boundaries" | "задачипоисполнителю" | "tasksbyperformer" => {
            Some(VtKind::Other)
        }
        _ => None,
    }
}

fn add_or_merge_param(
    out: &mut Vec<ScannedQueryParam>,
    int_name: &str,
    rus_name: &str,
    title: &str,
    is_hidden: bool,
    value_list_allowed: bool,
    implicit_date: bool,
) {
    let key = bsl_prim::fold_name(int_name);
    let rus_key = (!rus_name.is_empty()).then(|| bsl_prim::fold_name(rus_name));
    if let Some(existing) = out.iter_mut().find(|p| {
        bsl_prim::fold_name(&p.data_path_int) == key
            || rus_key
                .as_deref()
                .is_some_and(|rk| bsl_prim::fold_name(&p.data_path_int) == rk)
            || (!p.data_path_rus.is_empty() && bsl_prim::fold_name(&p.data_path_rus) == key)
    }) {
        existing.is_hidden &= is_hidden;
        existing.value_list_allowed &= value_list_allowed;
        return;
    }
    out.push(ScannedQueryParam {
        data_path_int: int_name.to_string(),
        data_path_rus: rus_name.to_string(),
        title: title.to_string(),
        is_hidden,
        value_list_allowed,
        implicit_date,
    });
}

fn is_in_list_context(toks: &[QTok], idx: usize) -> bool {
    let is_in_kw = |t: &QTok| matches!(t, QTok::Word(w) if matches!(bsl_prim::fold_name(w).as_str(), "в" | "in"));
    let is_hier_kw = |t: &QTok| matches!(t, QTok::Word(w) if matches!(bsl_prim::fold_name(w).as_str(), "иерархии" | "hierarchy"));
    if idx >= 2 && toks.get(idx - 1) == Some(&QTok::LParen) {
        if toks.get(idx - 2).is_some_and(is_in_kw) {
            return true;
        }
        if idx >= 3
            && toks.get(idx - 2).is_some_and(is_hier_kw)
            && toks.get(idx - 3).is_some_and(is_in_kw)
        {
            return true;
        }
    }
    false
}

fn scan_query_params(text: &str) -> Vec<ScannedQueryParam> {
    let toks = tokenize_query(text);
    let mut out = Vec::new();
    let mut vt_param_positions = Vec::new();

    let mut i = 0usize;
    while i + 2 < toks.len() {
        if toks.get(i) == Some(&QTok::Dot)
            && let Some(QTok::Word(name)) = toks.get(i + 1)
            && toks.get(i + 2) == Some(&QTok::LParen)
            && let Some(kind) = vt_kind(name)
        {
            let mut depth = 1usize;
            let mut arg_idx = 0usize;
            let mut arg_has_tok = false;
            let mut empty_args = [false; 2];
            let mut j = i + 3;
            while j < toks.len() && depth > 0 {
                match toks.get(j) {
                    Some(QTok::LParen) => {
                        depth += 1;
                        arg_has_tok = true;
                    }
                    Some(QTok::RParen) => {
                        depth -= 1;
                        if depth == 0
                            && arg_idx < 2
                            && !arg_has_tok
                            && let Some(slot) = empty_args.get_mut(arg_idx)
                        {
                            *slot = true;
                        }
                    }
                    Some(QTok::Comma) if depth == 1 => {
                        if arg_idx < 2
                            && !arg_has_tok
                            && let Some(slot) = empty_args.get_mut(arg_idx)
                        {
                            *slot = true;
                        }
                        arg_idx += 1;
                        arg_has_tok = false;
                    }
                    Some(QTok::Param(pname)) => {
                        arg_has_tok = true;
                        vt_param_positions.push(j);
                        let list_ok = is_in_list_context(&toks, j);
                        add_or_merge_param(&mut out, pname, "", "", false, list_ok, false);
                    }
                    _ => {
                        arg_has_tok = true;
                    }
                }
                j += 1;
            }
            match kind {
                VtKind::SinglePeriod => {
                    if empty_args[0] {
                        add_or_merge_param(
                            &mut out,
                            "Period",
                            "Период",
                            "Период",
                            false,
                            false,
                            true,
                        );
                    }
                }
                VtKind::PeriodRange => {
                    if empty_args[0] {
                        add_or_merge_param(
                            &mut out,
                            "StartDate",
                            "НачалоПериода",
                            "Начало периода",
                            false,
                            false,
                            true,
                        );
                    }
                    if empty_args[1] || arg_idx == 0 {
                        add_or_merge_param(
                            &mut out,
                            "EndDate",
                            "КонецПериода",
                            "Конец периода",
                            false,
                            false,
                            true,
                        );
                    }
                }
                VtKind::Other => {}
            }
            i = j;
            continue;
        }
        i += 1;
    }

    for (idx, tok) in toks.iter().enumerate() {
        if let QTok::Param(pname) = tok
            && !vt_param_positions.contains(&idx)
        {
            let list_ok = is_in_list_context(&toks, idx);
            add_or_merge_param(&mut out, pname, "", "", true, list_ok, false);
        }
    }
    out
}

fn compat_digits(cfg: &Configuration) -> Vec<u32> {
    let text = cfg
        .props
        .iter()
        .find(|p| p.name == "CompatibilityMode")
        .and_then(|p| match &p.value {
            MdValue::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .unwrap_or_default();
    text.trim_start_matches("Version")
        .split('_')
        .filter_map(|p| p.parse().ok())
        .collect()
}

fn compat_gt(cfg: &Configuration, target: &[u32]) -> bool {
    let d = compat_digits(cfg);
    d.is_empty() || d.as_slice() > target
}

fn compat_before(cfg: &Configuration, target: &[u32]) -> bool {
    let d = compat_digits(cfg);
    !d.is_empty() && d.as_slice() < target
}

fn main_state(cfg: &Configuration, ce: usize) -> String {
    let cba = if compat_before(cfg, &[8, 3, 23]) {
        " cba=\"false\""
    } else {
        ""
    };
    format!("<m{cba} ce=\"{ce}\"/>")
}

fn md_kind_of_ref_prefix(local: &str) -> Option<(MdKind, &str)> {
    let (prefix, name) = local.split_once('.')?;
    let kind = match prefix {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        "EnumRef" => MdKind::Enum,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
        "ExchangePlanRef" => MdKind::ExchangePlan,
        "BusinessProcessRef" => MdKind::BusinessProcess,
        "TaskRef" => MdKind::Task,
        _ => return None,
    };
    Some((kind, name))
}

struct ParamTypeXml {
    value_type: String,
    default_value: String,
    md_types: Vec<(MdKind, String)>,
    has_non_md: bool,
}

fn xml_type_and_default_of_td(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    vm_ty: &bsl_vm::Value,
) -> Result<ParamTypeXml, QueryError> {
    use bsl_stdlib::typedesc::{AllowedLength, AllowedSign, DateParts};
    let core = " xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    let Some(td) = bsl_stdlib::typedesc::type_description_of(vm_ty) else {
        return Ok(ParamTypeXml {
            value_type: "<valueType/>".to_string(),
            default_value: "<defaultValue xsi:nil=\"true\"/>".to_string(),
            md_types: Vec::new(),
            has_non_md: true,
        });
    };
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let mut vt = String::new();
    let mut md_types: Vec<(MdKind, String)> = Vec::new();
    let mut has_non_md = false;
    let mut first_xml_ty: Option<(String, String)> = None;
    let mut has_string = false;
    let mut has_decimal = false;
    let mut has_date = false;
    for t in td.types() {
        let x = ex
            .call_global("XMLТип", &mut [bsl_vm::Arg::Val(bsl_vm::Value::Type(*t))])
            .map_err(code)?;
        if matches!(x, bsl_vm::Value::Undefined) {
            has_non_md = true;
            continue;
        }
        let local = match ex.get_member(&x, "ИмяТипа").map_err(code)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => continue,
        };
        let uri = match ex.get_member(&x, "URIПространстваИмен").map_err(code)? {
            bsl_vm::Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        if uri == "http://v8.1c.ru/data" && local == "Null" {
            continue;
        }
        if let Some((kind, obj_name)) = md_kind_of_ref_prefix(&local) {
            md_types.push((kind, obj_name.to_string()));
            vt.push_str(&format!("<Type{core} xmlns:d4p1=\"{NS_CFG}\">d4p1:"));
            escape(&local, &mut vt);
            vt.push_str("</Type>");
            if first_xml_ty.is_none() {
                first_xml_ty = Some((NS_CFG.to_string(), local));
            }
            continue;
        }
        has_non_md = true;
        match (uri.as_str(), local.as_str()) {
            ("http://www.w3.org/2001/XMLSchema", "string") => {
                has_string = true;
                vt.push_str(&format!("<Type{core}>xs:string</Type>"));
                if first_xml_ty.is_none() {
                    first_xml_ty = Some(("xs".to_string(), "string".to_string()));
                }
            }
            ("http://www.w3.org/2001/XMLSchema", "decimal") => {
                has_decimal = true;
                vt.push_str(&format!("<Type{core}>xs:decimal</Type>"));
                if first_xml_ty.is_none() {
                    first_xml_ty = Some(("xs".to_string(), "decimal".to_string()));
                }
            }
            ("http://www.w3.org/2001/XMLSchema", "dateTime") => {
                has_date = true;
                vt.push_str(&format!("<Type{core}>xs:dateTime</Type>"));
                if first_xml_ty.is_none() {
                    first_xml_ty = Some(("xs".to_string(), "dateTime".to_string()));
                }
            }
            ("http://www.w3.org/2001/XMLSchema", "boolean") => {
                vt.push_str(&format!("<Type{core}>xs:boolean</Type>"));
                if first_xml_ty.is_none() {
                    first_xml_ty = Some(("xs".to_string(), "boolean".to_string()));
                }
            }
            (_, "UUID") => {
                vt.push_str(&format!("<Type{core}>UUID</Type>"));
                if first_xml_ty.is_none() {
                    first_xml_ty = Some(("v8".to_string(), "UUID".to_string()));
                }
            }
            _ => {
                if !local.is_empty() {
                    vt.push_str(&format!("<Type{core}>"));
                    escape(&local, &mut vt);
                    vt.push_str("</Type>");
                }
            }
        }
    }
    if has_decimal {
        let nq = td.number();
        let sign = match nq.sign {
            AllowedSign::Nonnegative => "Nonnegative",
            AllowedSign::Any => "Any",
        };
        vt.push_str(&format!(
            "<NumberQualifiers{core}><Digits>{}</Digits><FractionDigits>{}</FractionDigits><AllowedSign>{sign}</AllowedSign></NumberQualifiers>",
            nq.digits, nq.fraction
        ));
    }
    if has_string {
        let sq = td.string();
        let allowed = match sq.allowed {
            AllowedLength::Fixed => "Fixed",
            AllowedLength::Variable => "Variable",
        };
        vt.push_str(&format!(
            "<StringQualifiers{core}><Length>{}</Length><AllowedLength>{allowed}</AllowedLength></StringQualifiers>",
            sq.length
        ));
    }
    if has_date {
        let dq = td.date();
        let fr = match dq.parts {
            DateParts::Date => "Date",
            DateParts::Time => "Time",
            DateParts::DateTime => "DateTime",
        };
        vt.push_str(&format!(
            "<DateQualifiers{core}><DateFractions>{fr}</DateFractions></DateQualifiers>"
        ));
    }
    let value_type_xml = if vt.is_empty() {
        "<valueType/>".to_string()
    } else {
        format!("<valueType>{vt}</valueType>")
    };
    let single_type = td.types().len() == 1;
    let default_value_xml = if single_type {
        match first_xml_ty.as_ref().map(|(a, b)| (a.as_str(), b.as_str())) {
            Some(("xs", "string")) => "<defaultValue xsi:type=\"xs:string\"/>".to_string(),
            Some(("xs", "decimal")) => {
                "<defaultValue xsi:type=\"xs:decimal\">0</defaultValue>".to_string()
            }
            Some(("xs", "boolean")) => {
                "<defaultValue xsi:type=\"xs:boolean\">false</defaultValue>".to_string()
            }
            Some(("xs", "dateTime")) => {
                "<defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue>"
                    .to_string()
            }
            Some((ns, local)) if ns == NS_CFG => {
                if local.starts_with("EnumRef.") {
                    format!("<defaultValue xmlns:d3p1=\"{NS_CFG}\" xsi:type=\"d3p1:{local}\"/>")
                } else {
                    format!(
                        "<defaultValue xmlns:d3p1=\"{NS_CFG}\" xsi:type=\"d3p1:{local}\">00000000-0000-0000-0000-000000000000</defaultValue>"
                    )
                }
            }
            _ => "<defaultValue xsi:nil=\"true\"/>".to_string(),
        }
    } else {
        let _ = cfg;
        "<defaultValue xsi:nil=\"true\"/>".to_string()
    };
    Ok(ParamTypeXml {
        value_type: value_type_xml,
        default_value: default_value_xml,
        md_types,
        has_non_md,
    })
}

fn initial_info_from_query(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    qtext: &str,
    scanned: &[ScannedQueryParam],
) -> Result<String, QueryError> {
    let code_err = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let mut found_types: Vec<(String, bsl_vm::Value)> = Vec::new();
    if scanned.iter().any(|p| !p.implicit_date) {
        let q = ex
            .construct_by_name(
                "Запрос",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(qtext))],
            )
            .map_err(code_err)?;
        let found = ex
            .call_method(&q, "НайтиПараметры", &mut [], true)
            .map_err(code_err)?;
        let n = match ex
            .call_method(&found, "Количество", &mut [], true)
            .map_err(code_err)?
        {
            bsl_vm::Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
            _ => 0,
        };
        for i in 0..n {
            let p = ex
                .index_get(&found, &bsl_vm::Value::from(i as i64))
                .map_err(code_err)?;
            let pname = match ex.get_member(&p, "Имя").map_err(code_err)? {
                bsl_vm::Value::String(s) => s.to_string_lossy(),
                _ => continue,
            };
            let vm_ty = ex.get_member(&p, "ТипЗначения").map_err(code_err)?;
            found_types.push((pname, vm_ty));
        }
    }

    let check_fop = compat_gt(cfg, &[8, 3, 9]);
    let allow_list = compat_gt(cfg, &[8, 3, 11]);
    let mut out = String::new();
    let mut have_param_fields = false;

    for p in scanned {
        let pt = if p.implicit_date {
            ParamTypeXml {
                value_type: "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:dateTime</Type>\
<DateQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><DateFractions>DateTime</DateFractions></DateQualifiers></valueType>"
                    .to_string(),
                default_value: "<defaultValue xsi:type=\"xs:dateTime\">0001-01-01T00:00:00</defaultValue>".to_string(),
                md_types: Vec::new(),
                has_non_md: true,
            }
        } else {
            let key = bsl_prim::fold_name(&p.data_path_int);
            match found_types
                .iter()
                .find(|(n, _)| bsl_prim::fold_name(n) == key)
            {
                Some((_, vm_ty)) => xml_type_and_default_of_td(cfg, ex, vm_ty)?,
                None => ParamTypeXml {
                    value_type: "<valueType/>".to_string(),
                    default_value: "<defaultValue xsi:nil=\"true\"/>".to_string(),
                    md_types: Vec::new(),
                    has_non_md: true,
                },
            }
        };

        let fop_disabled = check_fop
            && !pt.has_non_md
            && !pt.md_types.is_empty()
            && pt.md_types.iter().all(|(kind, name)| {
                let fos = super::fo::of_object(cfg, *kind, name);
                !fos.is_empty() && super::fo::all_off(ex, &fos, &bsl_vm::Value::Undefined)
            });

        let visible = !p.is_hidden && !fop_disabled;
        let feature_access = !fop_disabled;
        let available_as_field = !fop_disabled;
        let value_list_allowed = allow_list && p.value_list_allowed;
        if available_as_field {
            have_param_fields = true;
        }

        let title = if p.title.is_empty() {
            dcs_objects::title_of_name(&p.data_path_int)
        } else {
            p.title.clone()
        };

        out.push_str("<parameter><dataPathInt>");
        escape(&p.data_path_int, &mut out);
        out.push_str("</dataPathInt>");
        if p.data_path_rus.is_empty() {
            out.push_str("<dataPathRus/>");
        } else {
            out.push_str("<dataPathRus>");
            escape(&p.data_path_rus, &mut out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        escape(&title, &mut out);
        out.push_str("</title>");
        out.push_str(&pt.value_type);
        out.push_str(&pt.default_value);
        if value_list_allowed {
            out.push_str("<valueListAllowed>true</valueListAllowed>");
        }
        if !visible {
            out.push_str("<visible>false</visible>");
        }
        if !feature_access {
            out.push_str("<featureAccess>false</featureAccess>");
        }
        out.push_str("</parameter>");
    }

    out.push_str(&format!(
        "<haveParameterFields>{have_param_fields}</haveParameterFields>"
    ));
    Ok(answer(&out))
}

const DYN_LIST_APPEARANCE_BASE: &[&str] = &[
    "BorderColor",
    "BorderStyle",
    "Indent",
    "AutoIndent",
    "VerticalAlign",
    "Placement",
    "TextOrientation",
    "MinWidth",
    "MinHeight",
    "MaxWidth",
    "MaxHeight",
    "HorizontalMerge",
    "VerticalMerge",
    "HorizontalLevel",
    "VerticalLevel",
    "Details",
    "ColorInChart",
    "ChartType",
    "ShowGraphicalDataRepresentationInChartLegend",
    "ShowGraphicalDataRepresentationInChart",
    "ChartTrendlines",
    "ReadOnly",
    "HorizontalStretch",
    "WidthWeightFactor",
    "IndicatorInChart",
    "MarkerInChart",
    "LineInChart",
    "ReferenceLineInChart",
    "ReferenceBandInChart",
    "TextPositionRelativeToPicture",
    "PictureVerticalAlign",
    "PictureHorizontalAlign",
    "GraphicalRepresentationTypeInChart",
    "StackTypeInChart",
    "UsedValueAxisInChart",
    "StackGroupInChart",
    "LabelValueFormatInChart",
    "DataTableFormatInChart",
    "LeftMargin",
    "RightMargin",
    "TopMargin",
    "BottomMargin",
    "HighlightMode",
    "SortDirection",
];

const DYN_LIST_APPEARANCE_TAXI_EXTRA: &[&str] = &[
    "Picture",
    "PictureOutput",
    "PictureSize",
    "MarkType",
    "MarkColor",
];

const REPORT_APPEARANCE_RESTRICTIONS: &[&str] = &[
    "Visible",
    "Enabled",
    "ReadOnly",
    "Show",
    "MarkType",
    "MarkColor",
];

pub(crate) fn appearance_restriction(is_dyn_list: bool, v85: bool) -> String {
    let mut items = String::new();
    if is_dyn_list {
        for name in DYN_LIST_APPEARANCE_BASE {
            items.push_str("<item>");
            items.push_str(name);
            items.push_str("</item>");
        }
        if !v85 {
            for name in DYN_LIST_APPEARANCE_TAXI_EXTRA {
                items.push_str("<item>");
                items.push_str(name);
                items.push_str("</item>");
            }
        }
    } else {
        for name in REPORT_APPEARANCE_RESTRICTIONS {
            items.push_str("<item>");
            items.push_str(name);
            items.push_str("</item>");
        }
    }
    answer(&items)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Additional {
    pub(crate) index: usize,
    pub(crate) left: String,
    pub(crate) comparison: String,
    pub(crate) view_mode: String,
}

pub(crate) fn additional_items(user: Node) -> Result<Vec<Additional>, QueryError> {
    let tops: Vec<Node> = user.children().filter(|c| c.is_element()).collect();
    let kind_of = |n: Node| {
        n.attribute((NS_XSI, "type"))
            .unwrap_or("")
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_string()
    };
    let mut out = Vec::new();
    for top in &tops {
        let filter = kind_of(*top) == "Filter";
        for n in top
            .descendants()
            .filter(|n| *n != *top && n.is_element() && n.tag_name().name() == "item")
        {
            if kid(n, "userSettingID").is_none() {
                continue;
            }
            let kind = kind_of(n);
            if !filter || n.parent() != Some(*top) || kind != "FilterItemComparison" {
                return Err(unobserved(format!(
                    "an additional user setting {kind} in {} of the user settings of a list",
                    kind_of(*top)
                )));
            }
            out.push(Additional {
                index: tops.len() + out.len(),
                left: kid_text(n, "left").to_string(),
                comparison: match kid_text(n, "comparisonType") {
                    "" => "Equal".to_string(),
                    c => c.to_string(),
                },
                view_mode: match kid_text(n, "viewMode") {
                    "" => "QuickAccess".to_string(),
                    v => v.to_string(),
                },
            });
        }
    }
    Ok(out)
}

fn user_kinds<'a>(user: Node<'a, '_>) -> Vec<&'a str> {
    user.children()
        .filter(|c| c.is_element())
        .map(|c| {
            c.attribute((NS_XSI, "type"))
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("")
        })
        .collect()
}

pub(crate) fn call_settings_form(
    cfg: &Configuration,
    elements: &str,
    field: &FieldOf<'_>,
    sf: &mut SettingsForm,
    body: &[u8],
    tokens: &Tokens,
) -> Result<String, QueryError> {
    let d = parse(body)?;
    let r = d.root_element();
    let text = d.input_text();
    let prm = kid(r, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    let method = prm
        .attribute("name")
        .ok_or_else(|| QueryError::Request("call: no method name".into()))?;
    let standard = method == super::compose::STANDARD;
    if method != super::compose::UPDATE_USER_SETTINGS && !standard {
        return Err(unobserved(format!(
            "logForm?cmd=call {method} of the settings form of a list"
        )));
    }
    if prm.children().any(|c| c.is_element()) {
        return Err(unobserved(format!(
            "{method} of the settings form of a list with parameters"
        )));
    }
    let id = kid(r, "id")
        .and_then(|n| n.text())
        .unwrap_or(SETTINGS_FORM_ID);
    let fid = kid(r, "fid")
        .and_then(|n| n.text())
        .map_or_else(|| sf.fid.clone(), str::to_string);
    let fover = kid(r, "fover")
        .and_then(|n| n.text())
        .unwrap_or(tokens.fover.as_str());
    let title = kid(r, "elchs")
        .into_iter()
        .flat_map(|e| e.children())
        .filter(|c| c.is_element() && c.attribute("id") == Some("0"))
        .filter_map(|c| kid(c, "main").and_then(|m| kid(m, "title")))
        .next_back()
        .map(|t| t.text().unwrap_or("").to_string());
    if let Some(t) = &title {
        sf.title = Some(t.clone());
    }
    let dd = kid(r, "dd");
    let m = dd.and_then(|d| kid(d, "m"));
    if let Some(ce) = m
        .and_then(|m| m.attribute("ce"))
        .and_then(|c| c.parse().ok())
    {
        sf.focus = Some(ce);
    }
    let user = kid(r, "pchs").and_then(|p| {
        p.descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    });
    let mut change = None;
    if let Some(user) = user {
        let top_mains = usize::from(user_kinds(user).first() == Some(&"FilterItemComparison"));
        let added = if standard {
            Vec::new()
        } else {
            additional_items(user)?
        };
        let shown: Vec<(String, String)> = added
            .iter()
            .map(|a| (a.left.clone(), a.comparison.clone()))
            .collect();
        if shown != sf.added {
            if top_mains != 0 {
                return Err(unobserved(
                    "the main items the user added to the settings form of a list beside a main item of its opening",
                ));
            }
            change = Some(main_page_changed(
                cfg,
                elements,
                field,
                sf,
                &added,
                title.as_deref(),
            )?);
            sf.mains = added.len();
            sf.added = shown;
        }
    }

    let mut out = String::from(PROLOG);
    out.push_str(&format!("<request {}><id>", super::call::REQUEST_NS));
    escape(id, &mut out);
    out.push_str("</id><fid>");
    escape(&fid, &mut out);
    out.push_str("</fid><fover>");
    escape(fover, &mut out);
    out.push_str(
        "</fover><prm xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"",
    );
    escape(method, &mut out);
    out.push_str("\"><m:ret xsi:nil=\"true\"/></prm>");
    if let Some(c) = &change {
        out.push_str(&format!("<elchs>{}</elchs>", c.elemcs));
    }
    out.push_str("<pchs/>");
    if let Some(dd) = dd {
        let whole = &text[dd.range()];
        let deleted_alone = change.as_ref().is_some_and(|c| !c.created);
        match (m, sf.focus) {
            (Some(m), Some(focus))
                if !deleted_alone
                    && m.attributes().all(|a| a.name() == "ce")
                    && !m.has_children() =>
            {
                let at = m.range().start - dd.range().start;
                let end = m.range().end - dd.range().start;
                out.push_str(&whole[..at]);
                out.push_str(&format!("<m ce=\"{focus}\"/>"));
                out.push_str(&whole[end..]);
            }
            _ => out.push_str(whole),
        }
    }
    if let Some(c) = &change {
        out.push_str("<ucDsc/>");
        if !c.picmnf.is_empty() {
            out.push_str(&format!("<picmnf>{}</picmnf>", c.picmnf));
        }
        if !c.pre.is_empty() || !c.post.is_empty() {
            out.push_str(&format!(
                "<hippo><key>{}</key><pre>{}</pre>",
                patch_key(&c.pre, &c.post),
                c.pre
            ));
            if !c.post.is_empty() {
                out.push_str(&format!("<post>{}</post>", c.post));
            }
            out.push_str("</hippo>");
        }
    }
    out.push_str("</request>");
    Ok(out)
}

#[derive(Clone, Debug)]
pub(crate) struct MainPage {
    id: usize,
    items: Vec<Vec<usize>>,
    layout: (String, String),
}

struct MainChange {
    elemcs: String,
    picmnf: String,
    pre: String,
    post: String,
    created: bool,
}

pub(crate) fn compared_with_value(c: &str) -> bool {
    !matches!(c, "Filled" | "NotFilled")
}

fn main_page_changed(
    cfg: &Configuration,
    elements: &str,
    field: &FieldOf<'_>,
    sf: &mut SettingsForm,
    added: &[Additional],
    title: Option<&str>,
) -> Result<MainChange, QueryError> {
    let old = sf.main_page.take();
    let mut deleted: Vec<usize> = Vec::new();
    if let Some(p) = &old {
        deleted.extend(p.items.iter().flatten());
        if added.is_empty() {
            deleted.push(p.id);
        }
    }
    let mut elemcs = String::new();
    for id in &deleted {
        elemcs.push_str(&format!("<lf:elemcs type=\"1\" id=\"{id}\"/>"));
    }
    let old_layout = old.as_ref().map(|p| p.layout.clone()).unwrap_or_default();
    let mut new_layout = (String::new(), String::new());
    let mut first_field = None;
    if !added.is_empty() {
        let built = main_items(cfg, elements, field, sf, added, old.as_ref().map(|p| p.id))?;
        elemcs.push_str(&built.elemcs);
        new_layout = built.page.layout.clone();
        first_field = built.first_field;
        sf.main_page = Some(built.page);
        sf.next_id = built.next;
    }
    if sf.focus.is_some_and(|f| deleted.contains(&f)) {
        sf.focus = first_field;
    }
    let (pre, post) =
        super::hippo::user_settings_layout_diff(&old_layout, &new_layout).map_err(|e| {
            unobserved(format!(
                "the layout of the page «Основные» of the settings form of a list: {e}"
            ))
        })?;
    let mut with_title = String::new();
    if let Some(t) = title.filter(|_| !pre.is_empty() || !post.is_empty()) {
        with_title.push_str(
            "<hlfl:item name=\"\"><hlfl:elem xsi:type=\"hlfl:Form\"><hlfl:e><hlfl:title>",
        );
        escape(t, &mut with_title);
        with_title.push_str("</hlfl:title></hlfl:e></hlfl:elem></hlfl:item>");
    }
    with_title.push_str(&post);
    let picmnf = picture_manifests(&pre, &with_title)?;
    Ok(MainChange {
        elemcs,
        picmnf,
        pre,
        post: with_title,
        created: !added.is_empty(),
    })
}

struct MainItems {
    page: MainPage,
    elemcs: String,
    next: usize,
    first_field: Option<usize>,
}

fn main_items(
    cfg: &Configuration,
    elements: &str,
    field: &FieldOf<'_>,
    sf: &SettingsForm,
    added: &[Additional],
    page: Option<usize>,
) -> Result<MainItems, QueryError> {
    use super::composer_items as ci;
    const ROOT: &str = "КомпоновщикНастроекПользовательскиеНастройки";
    let page_id = page.unwrap_or(sf.next_id);
    let mut created: Vec<(Vec<ci::Node>, Option<&str>)> = Vec::new();
    let mut created_ids: Vec<PageIds> = Vec::new();
    let mut laid: Vec<(Vec<ci::Node>, Option<&str>)> = Vec::new();
    let mut laid_ids: Vec<PageIds> = Vec::new();
    let mut items: Vec<Vec<usize>> = Vec::new();
    let mut next = sf.next_id;
    for (k, a) in added.iter().enumerate() {
        check_view_mode(a)?;
        let c = comparison_of(field, &a.left)?;
        let with_page = ci::filter_item_of(compared_with_value(&a.comparison));
        let ids_at = |base: usize, root: usize| PageIds {
            a: base,
            b: base,
            root,
            prefix: format!("{ROOT}Элемент{}", a.index),
            data_ids: vec![
                "1".into(),
                "1".into(),
                format!("{}:e67e2953-cebe-4d97-bb93-12b17e6384f8", a.index),
            ],
            data_name: format!("КОМПОНОВЩИКНАСТРОЕК.USERSETTINGS[{}]", a.index),
            title: c.title.clone(),
            choice: c.choice.clone(),
            untitled: a.left.is_empty(),
            usual_written: !compat_before(cfg, &[8, 3, 20]),
        };
        let nodes = if page.is_none() && k == 0 {
            with_page.clone()
        } else {
            ci::off_page(with_page.clone())
        };
        let base = next;
        let ids = ids_at(base, if page.is_none() && k == 0 { 1 } else { page_id });
        let mut fields: Vec<usize> = Vec::new();
        let mut groups: Vec<usize> = Vec::new();
        for n in &nodes {
            let id = base + usize::from(n.at.1);
            match n.kind {
                ci::Kind::Field(_) => fields.push(id),
                ci::Kind::Usual { .. } => groups.push(id),
                _ => {}
            }
        }
        fields.extend(groups);
        items.push(fields);
        next += usize::from(ci::span(&nodes, ci::Phase::A));
        created.push((nodes, None));
        created_ids.push(ids);
        if k == 0 {
            laid.push((with_page, None));
            laid_ids.push(ids_at(page_id, 1));
        } else {
            laid.push((ci::off_page(with_page), None));
            laid_ids.push(ids_at(base, page_id));
        }
    }
    let first_field = created
        .first()
        .zip(created_ids.first())
        .and_then(|((nodes, _), ids)| {
            nodes
                .iter()
                .find(|n| matches!(n.kind, ci::Kind::Field(_)))
                .and_then(|n| ci::Ids::id(ids, n.at).parse().ok())
        });
    let mut elemcs = String::new();
    for ((p, _), i) in created.iter().zip(&created_ids) {
        ci::write_created(&mut elemcs, i, p);
    }
    for ((p, _), i) in created.iter().zip(&created_ids) {
        ci::write_types(&mut elemcs, i, p);
    }
    if page.is_none() {
        let page_at = format!("<lf:elemcs type=\"0\" id=\"{page_id}\" pid=\"1\" aid=\"0\" ");
        if !elemcs.starts_with(&page_at) {
            return Err(unobserved("the page «Основные» not the first item created"));
        }
        elemcs.replace_range(
            ..page_at.len(),
            &format!(
                "<lf:elemcs type=\"0\" id=\"{page_id}\" pid=\"1\" aid=\"{}\" ",
                sf.first_page
            ),
        );
    }
    let (pre, post) = layout_patch(cfg, SETTINGS_FORM_ID, elements, &laid, &laid_ids)?;
    let mut kept = String::new();
    let mut rest = pre.as_str();
    while let Some(at) = rest.find("<hlfl:item name=\"") {
        let tail = &rest[at..];
        let end = item_end(tail).ok_or_else(|| unobserved("a layout item without its end"))?;
        let item = &tail[..end];
        rest = &tail[end..];
        let name = &item["<hlfl:item name=\"".len()..];
        let name = &name[..name.find('"').unwrap_or(0)];
        if name == ROOT || name == format!("{ROOT}#richGroup") {
            continue;
        }
        if name == format!("{ROOT}Основные") {
            kept.push_str(&item.replacen(" create=\"true\"", " create=\"true\" index=\"0\"", 1));
        } else {
            kept.push_str(item);
        }
    }
    Ok(MainItems {
        page: MainPage {
            id: page_id,
            items,
            layout: (kept, post),
        },
        elemcs,
        next,
        first_field,
    })
}

fn check_view_mode(a: &Additional) -> Result<(), QueryError> {
    if matches!(a.view_mode.as_str(), "QuickAccess" | "Normal" | "Auto") {
        Ok(())
    } else {
        Err(unobserved(format!(
            "an additional user setting of the view mode {}",
            a.view_mode
        )))
    }
}

fn comparison_of(field: &FieldOf<'_>, left: &str) -> Result<Comparison, QueryError> {
    if left.is_empty() {
        return Ok(Comparison {
            title: String::new(),
            choice: String::new(),
        });
    }
    let (title, kind, folders) = field(left).ok_or_else(|| {
        unobserved(format!(
            "a filter item of the user settings of the field {left}"
        ))
    })?;
    match (kind, folders) {
        (Kind::Ref(_) | Kind::Refs(_) | Kind::RefOrFixedStr(..), Some(choice)) => {
            Ok(Comparison { title, choice })
        }
        (Kind::Str(_) | Kind::FixedStr(_) | Kind::Num { .. } | Kind::Date(_) | Kind::Bool, _) => {
            Ok(Comparison {
                title,
                choice: "FoldersAndItems".to_string(),
            })
        }
        _ => Err(unobserved(format!(
            "a filter item of the user settings of the field {left} other than a reference, a string, a number, \
a date, a boolean"
        ))),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FieldUse {
    Filter,
    Order,
    Selection,
}

#[derive(Clone, Debug)]
pub(super) enum Kind {
    Str(u32),
    FixedStr(u32),
    Num {
        digits: u32,
        fraction: u32,
        nonnegative: bool,
    },
    Date(&'static str),
    Bool,
    Ref(String),
    Refs(Vec<String>),
    RefOrFixedStr(String, u32),
    DocType(Vec<(String, String)>),
    Table,
    Uuid,
    RecordType,
    PointInTime,
    Characteristic(String),
    Mixed(Box<Mixed>),
}

#[derive(Clone, Debug, Default)]
pub(super) struct Mixed {
    pub(super) types: Vec<String>,
    pub(super) sets: Vec<String>,
    pub(super) number: Option<(u32, u32, bool)>,
    pub(super) string: Option<(u32, bool)>,
    pub(super) date: Option<&'static str>,
}

impl Mixed {
    fn of(t: &TypeDescription) -> Option<Self> {
        let mut m = Mixed::default();
        for ty in &t.types {
            let name = ty.name.to_string();
            match (name.as_str(), name.strip_prefix("cfg:")) {
                (_, Some(set)) if ty.set && !set.contains('.') && set.ends_with("Ref") => {
                    m.sets.push(set.to_string());
                }
                (_, Some(r)) if !ty.set && r.contains("Ref.") => m.types.push(r.to_string()),
                ("xs:boolean", _) => m.types.push(name),
                ("xs:string", _) => {
                    m.string = Some(t.string.map_or((0, false), |q| (q.length, q.fixed)));
                    m.types.push(name);
                }
                ("xs:decimal", _) => {
                    let q = t.number?;
                    m.number = Some((q.digits, q.fraction, q.nonnegative));
                    m.types.push(name);
                }
                ("xs:dateTime", _) => {
                    m.date = Some(match t.date {
                        Some(md_model::DateFractions::Date) => "Date",
                        Some(md_model::DateFractions::Time) => "Time",
                        _ => "DateTime",
                    });
                    m.types.push(name);
                }
                _ => return None,
            }
        }
        (m.types.len() + m.sets.len() > 1 || !m.sets.is_empty()).then_some(m)
    }

    pub(super) fn refs(&self) -> Vec<&str> {
        self.types
            .iter()
            .map(String::as_str)
            .filter(|t| !t.starts_with("xs:"))
            .collect()
    }

    pub(super) fn has_refs(&self) -> bool {
        !self.sets.is_empty() || self.types.iter().any(|t| !t.starts_with("xs:"))
    }

    fn compare_kind(&self) -> u32 {
        let one = |k: &Kind| compare_kind_of(k, false);
        let mut out = 0;
        if self.has_refs() {
            out |= one(&Kind::Ref(String::new()));
        }
        if let Some((length, _)) = self.string {
            let mask = one(&Kind::Str(length));
            if length == 0 {
                return mask;
            }
            out |= mask;
        }
        if self.number.is_some() || self.date.is_some() {
            out |= one(&Kind::Date("Date"));
        }
        if self.types.iter().any(|t| t == "xs:boolean") {
            out |= one(&Kind::Bool);
        }
        out
    }
}

pub(super) struct Field {
    pub(super) int: String,
    pub(super) rus: Option<&'static str>,
    pub(super) title: String,
    pub(super) kind: Kind,
    pub(super) predefined_name: bool,
    pub(super) quick: bool,
    pub(super) folders: Option<String>,
    pub(super) links: Vec<(String, String, String)>,
    pub(super) inputs: bool,
    pub(super) type_link: Option<String>,
}

pub(crate) fn child_fields(
    cfg: &Configuration,
    body: &[u8],
    t: &MainTable,
) -> Result<String, QueryError> {
    let d = parse(body)?;
    let r = d.root_element();
    let field_use: u8 = kid_text(r, "fieldUse")
        .parse()
        .ok()
        .filter(|u| *u <= 9)
        .ok_or_else(|| {
            unobserved(format!(
                "getChildFields of the use {}",
                kid_text(r, "fieldUse")
            ))
        })?;
    let level_count: usize = kid_text(r, "levelCount")
        .parse()
        .ok()
        .filter(|n| *n >= 1)
        .ok_or_else(|| {
            unobserved(format!(
                "getChildFields with levelCount {}",
                kid_text(r, "levelCount")
            ))
        })?;
    let order_type = kid_text(r, "orderType");
    if !matches!(order_type, "0" | "1") {
        return Err(unobserved(format!(
            "getChildFields with orderType {order_type}"
        )));
    }
    for tag in ["onlyWithUserAccess", "onlyWithFeatureAccess"] {
        let v = kid_text(r, tag);
        if !matches!(v, "true" | "false") {
            return Err(unobserved(format!("getChildFields with {tag} {v}")));
        }
    }
    let parent = kid_text(r, "parentFieldPath");
    let sort = order_type == "1";
    let mut out = String::new();
    collect_list_child_fields(
        cfg,
        t,
        field_use,
        parent,
        level_count,
        sort,
        false,
        &mut out,
    )?;
    Ok(answer(&out))
}

pub(crate) fn with_access(
    ex: &mut bsl_vm::Execution,
    body: &[u8],
    t: &MainTable,
    fields: String,
) -> Result<String, QueryError> {
    let asked = kid_text(parse(body)?.root_element(), "onlyWithUserAccess") == "true";
    if !asked || !super::closed_columns::closes_something(ex) {
        return Ok(fields);
    }
    let text = fields.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| unobserved(format!("getChildFields: {e}")))?;
    let mut out = String::with_capacity(fields.len());
    let mut at = 0;
    let items: Vec<(Node, &str)> = (doc.root_element().children())
        .filter(|c| c.tag_name().name() == "item")
        .map(|c| (c, kid_text(c, "dataPathInt")))
        .filter(|(_, path)| !path.is_empty())
        .collect();
    let paths: Vec<&str> = items.iter().map(|(_, path)| *path).collect();
    let closed = super::closed_columns::closed_of(ex, t, &paths);
    for ((item, _), closed) in items.iter().zip(closed) {
        if closed {
            out.push_str(text.get(at..item.range().start).unwrap_or_default());
            at = item.range().end;
        }
    }
    out.push_str(text.get(at..).unwrap_or_default());
    Ok(fields
        .get(..fields.len() - text.len())
        .unwrap_or_default()
        .to_string()
        + &out)
}

pub(crate) fn list_level(
    cfg: &Configuration,
    t: &MainTable,
    field_use: u8,
    parent: &str,
) -> Result<String, QueryError> {
    let mut out = String::new();
    collect_list_child_fields(cfg, t, field_use, parent, 1, true, true, &mut out)?;
    Ok(answer(&out))
}

pub(super) fn field_use_kind(field_use: u8) -> FieldUse {
    match field_use {
        1 => FieldUse::Selection,
        2 | 3 | 4 | 9 => FieldUse::Filter,
        _ => FieldUse::Order,
    }
}

pub(super) fn retain_by_field_use(fields: &mut Vec<Field>, field_use: u8) {
    match field_use {
        2 | 3 | 4 | 9 => {}
        5 => {
            fields.retain(|f| {
                !matches!(f.kind, Kind::Table | Kind::Str(0) | Kind::DocType(_))
                    && !f.predefined_name
            });
        }
        1 => {
            fields.retain(|f| !matches!(f.kind, Kind::Table | Kind::Str(0) | Kind::DocType(_)));
        }
        _ => {
            fields.retain(|f| !matches!(f.kind, Kind::Table));
        }
    }
}

fn eq_ci(a: &str, b: &str) -> bool {
    bsl_prim::fold_name(a) == bsl_prim::fold_name(b)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the request of one level of the fields"
)]
fn collect_list_child_fields(
    cfg: &Configuration,
    t: &MainTable,
    field_use: u8,
    parent: &str,
    level_count: usize,
    sort: bool,
    for_code: bool,
    out: &mut String,
) -> Result<(), QueryError> {
    let mut added: Vec<(String, bool)> = Vec::new();
    let usage = field_use_kind(field_use);
    if parent.is_empty() {
        if field_use != 6 {
            let mut fields = fields_for(cfg, t, for_code)?;
            retain_by_field_use(&mut fields, field_use);
            if sort {
                fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
            }
            for f in &fields {
                let is_leaf = field_is_leaf(&f.kind);
                write_field(out, f, usage);
                added.push((f.int.clone(), is_leaf));
            }
        }
        let show_params_folder = !(field_use < 9 && ((0x122u16 >> field_use) & 1) != 0);
        if t.object.kind == MdKind::FilterCriterion && show_params_folder {
            out.push_str(
                "<item><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></item>",
            );
            added.push(("DataParameters".to_string(), false));
        }
    } else if eq_ci(parent, "SystemFields") || eq_ci(parent, "СистемныеПоля") {
    } else if eq_ci(parent, "DataParameters") || eq_ci(parent, "ПараметрыДанных") {
        if t.object.kind == MdKind::FilterCriterion
            && let Some(MdValue::Type(ty)) = t.object.prop("Type")
        {
            write_criterion_param(out, ty);
        }
    } else if let Some((base_path, folder_kind)) = parse_date_folder_suffix(parent) {
        let root_fields = fields_for(cfg, t, for_code)?;
        if let Some(resolved) = resolve_field_path(cfg, Some(t.object), &root_fields, base_path)?
            && let Kind::Date(fr) = resolved.kind
        {
            write_date_leaves(
                out,
                &resolved.int,
                &resolved.rus,
                &resolved.title,
                fr,
                folder_kind,
                field_use,
            );
        }
    } else {
        let root_fields = fields_for(cfg, t, for_code)?;
        if let Some(resolved) = resolve_field_path(cfg, Some(t.object), &root_fields, parent)? {
            write_resolved_children(cfg, &resolved, field_use, sort, out, &mut added)?;
        }
    }
    if level_count > 1 {
        for (path, is_leaf) in added {
            if !is_leaf {
                collect_list_child_fields(
                    cfg,
                    t,
                    field_use,
                    &path,
                    level_count - 1,
                    sort,
                    for_code,
                    out,
                )?;
            }
        }
    }
    Ok(())
}

fn write_criterion_param(out: &mut String, ty: &TypeDescription) {
    let Ok(kind) = kind_of("ПараметрКритерияОтбора", ty) else {
        return;
    };
    let f = Field {
        int: "DataParameters.ПараметрКритерияОтбора".to_string(),
        rus: Some("ПараметрыДанных.ПараметрКритерияОтбора"),
        title: "Параметры.Параметр критерия отбора".to_string(),
        kind,
        predefined_name: false,
        quick: false,
        folders: None,
        links: Vec::new(),
        inputs: false,
        type_link: None,
    };
    write_param_style_field(out, &f);
}

fn write_param_style_field(out: &mut String, f: &Field) {
    out.push_str("<item><dataPathInt>");
    escape(&f.int, out);
    out.push_str("</dataPathInt>");
    if let Some(r) = f.rus
        && r != f.int
    {
        out.push_str("<dataPathRus>");
        escape(r, out);
        out.push_str("</dataPathRus>");
    }
    out.push_str("<title>");
    escape(&f.title, out);
    out.push_str("</title>");
    write_kind_value_type(out, &f.kind, false);
    out.push_str("<isLeaf>true</isLeaf>");
    let cmp = compare_kind_of(&f.kind, f.predefined_name);
    if cmp != 0 {
        out.push_str(&format!(
            "<availableCompareKind>{cmp}</availableCompareKind>"
        ));
    }
    out.push_str("</item>");
}

pub(super) struct ResolvedField<'c> {
    pub(super) int: String,
    pub(super) rus: String,
    pub(super) title: String,
    pub(super) kind: Kind,
    pub(super) owner_object: Option<&'c MdObject>,
    pub(super) ts_name: Option<String>,
}

pub(super) fn resolve_field_path<'c>(
    cfg: &'c Configuration,
    root_object: Option<&'c MdObject>,
    root_fields: &[Field],
    path: &str,
) -> Result<Option<ResolvedField<'c>>, QueryError> {
    let segments: Vec<&str> = path.split('.').collect();
    let Some((first, rest)) = segments.split_first() else {
        return Ok(None);
    };
    let Some(f) = root_fields
        .iter()
        .find(|f| eq_ci(&f.int, first) || f.rus.is_some_and(|r| eq_ci(r, first)))
    else {
        return Ok(None);
    };
    let mut cur_int = f.int.clone();
    let mut cur_rus = f.rus.map(str::to_string).unwrap_or_else(|| f.int.clone());
    let mut cur_title = f.title.clone();
    let mut cur_kind = f.kind.clone();
    let mut cur_owner = root_object;
    let mut cur_ts = matches!(f.kind, Kind::Table).then(|| f.int.clone());

    for seg in rest {
        let next_fields = match &cur_kind {
            Kind::Ref(ref_ty) => {
                let Some(obj) = ref_object(cfg, ref_ty) else {
                    return Ok(None);
                };
                cur_owner = Some(obj);
                object_fields_for_ref(cfg, obj)?
            }
            Kind::Table => {
                let (Some(obj), Some(ts_name)) = (cur_owner, cur_ts.as_deref()) else {
                    return Ok(None);
                };
                tabular_section_fields(cfg, obj, ts_name)?
            }
            _ => return Ok(None),
        };
        let Some(nf) = next_fields
            .iter()
            .find(|f| eq_ci(&f.int, seg) || f.rus.is_some_and(|r| eq_ci(r, seg)))
        else {
            return Ok(None);
        };
        cur_int = format!("{cur_int}.{}", nf.int);
        cur_rus = format!("{cur_rus}.{}", nf.rus.unwrap_or(&nf.int));
        cur_title = format!("{cur_title}.{}", nf.title);
        cur_ts = matches!(nf.kind, Kind::Table).then(|| nf.int.clone());
        cur_kind = nf.kind.clone();
    }
    Ok(Some(ResolvedField {
        int: cur_int,
        rus: cur_rus,
        title: cur_title,
        kind: cur_kind,
        owner_object: cur_owner,
        ts_name: cur_ts,
    }))
}

pub(super) fn write_resolved_children(
    cfg: &Configuration,
    resolved: &ResolvedField<'_>,
    field_use: u8,
    sort: bool,
    out: &mut String,
    added: &mut Vec<(String, bool)>,
) -> Result<(), QueryError> {
    let usage = field_use_kind(field_use);
    match &resolved.kind {
        Kind::Ref(ref_ty) => {
            let Some(obj) = ref_object(cfg, ref_ty) else {
                return Ok(());
            };
            if field_use != 6 {
                let mut children = object_fields_for_ref(cfg, obj)?;
                retain_by_field_use(&mut children, field_use);
                if sort {
                    children
                        .sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
                }
                let prefix = (
                    resolved.int.as_str(),
                    resolved.rus.as_str(),
                    resolved.title.as_str(),
                );
                for c in &children {
                    let is_leaf = field_is_leaf(&c.kind);
                    write_field_prefixed(out, Some(prefix), c, usage, false);
                    added.push((format!("{}.{}", resolved.int, c.int), is_leaf));
                }
            }
        }
        Kind::Table => {
            if field_use != 6
                && let (Some(obj), Some(ts_name)) =
                    (resolved.owner_object, resolved.ts_name.as_deref())
            {
                let mut children = tabular_section_fields(cfg, obj, ts_name)?;
                retain_by_field_use(&mut children, field_use);
                if sort {
                    children
                        .sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
                }
                let prefix = (
                    resolved.int.as_str(),
                    resolved.rus.as_str(),
                    resolved.title.as_str(),
                );
                for c in &children {
                    let is_leaf = field_is_leaf(&c.kind);
                    write_field_prefixed(out, Some(prefix), c, usage, false);
                    added.push((format!("{}.{}", resolved.int, c.int), is_leaf));
                }
            }
        }
        Kind::Date(_) if field_use < 6 || field_use == 9 => {
            write_date_folders(out, &resolved.int, &resolved.rus, &resolved.title, added);
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn object_fields_for_ref(
    cfg: &Configuration,
    obj: &MdObject,
) -> Result<Vec<Field>, QueryError> {
    let prefix = match obj.kind {
        MdKind::Catalog => "Catalog",
        MdKind::Document => "Document",
        MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypes",
        _ => return Ok(Vec::new()),
    };
    let table_name = format!("{prefix}.{}", obj.name);
    let mt = super::dlist::main_table(cfg, &table_name)?;
    fields_of(cfg, &mt)
}

pub(crate) struct RefField {
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) tdp: String,
    pub(crate) table: bool,
}

pub(crate) fn ref_type_fields<'c>(
    cfg: &'c Configuration,
    r: &str,
) -> Result<Option<(&'c MdObject, Vec<RefField>)>, QueryError> {
    let Some(obj) = ref_object(cfg, r) else {
        return Ok(None);
    };
    if !matches!(
        obj.kind,
        MdKind::Catalog | MdKind::Document | MdKind::ChartOfCharacteristicTypes
    ) {
        return Ok(None);
    }
    let fields = object_fields_for_ref(cfg, obj)?
        .into_iter()
        .map(|f| {
            let mut tdp = String::new();
            write_kind_value_type(&mut tdp, &f.kind, false);
            let tdp = tdp
                .strip_prefix("<valueType>")
                .and_then(|t| t.strip_suffix("</valueType>"))
                .unwrap_or_default()
                .to_string();
            RefField {
                table: matches!(f.kind, Kind::Table),
                name: f.int,
                title: f.title,
                tdp,
            }
        })
        .collect();
    Ok(Some((obj, fields)))
}

fn tabular_section_fields(
    cfg: &Configuration,
    obj: &MdObject,
    ts_name: &str,
) -> Result<Vec<Field>, QueryError> {
    let Some(ts) = obj
        .children
        .iter()
        .find(|c| c.tag == ChildTag::TabularSection && eq_ci(&c.name, ts_name))
    else {
        return Ok(Vec::new());
    };
    let mut out = vec![Field {
        int: "LineNumber".to_string(),
        rus: Some("НомерСтроки"),
        title: "Номер строки".to_string(),
        kind: Kind::Num {
            digits: 5,
            fraction: 0,
            nonnegative: true,
        },
        predefined_name: false,
        quick: false,
        folders: None,
        links: Vec::new(),
        inputs: true,
        type_link: None,
    }];
    for c in &ts.children {
        if c.tag != ChildTag::Attribute {
            continue;
        }
        let Some(ty) = c.type_desc() else {
            continue;
        };
        if matches!(ty.types.as_slice(), [one] if one.name.to_string() == "v8:ValueStorage") {
            continue;
        }
        let Ok(kind) = attribute_kind(cfg, &c.name, ty) else {
            continue;
        };
        let title = c
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| c.name.clone());
        let own = match c.prop("QuickChoice") {
            Some(MdValue::Text(t)) => Some(t.trim()),
            _ => None,
        };
        let (quick, folders) = match &kind {
            Kind::Ref(r) | Kind::RefOrFixedStr(r, _) => {
                let folders = match c.prop("ChoiceFoldersAndItems") {
                    Some(MdValue::Text(t)) => t.trim().to_string(),
                    _ => "Items".to_string(),
                };
                (quick_choice(cfg, r, own).unwrap_or(false), Some(folders))
            }
            Kind::Refs(rs) => {
                let folders = match c.prop("ChoiceFoldersAndItems") {
                    Some(MdValue::Text(t)) => t.trim().to_string(),
                    _ => "Items".to_string(),
                };
                let refs: Vec<&str> = rs.iter().map(String::as_str).collect();
                (
                    quick_choice_refs(cfg, &refs, own).unwrap_or(false),
                    Some(folders),
                )
            }
            Kind::Mixed(m) => mixed_choice(cfg, m, c).unwrap_or((false, None)),
            _ => (false, None),
        };
        out.push(Field {
            int: c.name.clone(),
            rus: None,
            title,
            kind,
            predefined_name: false,
            quick,
            folders,
            links: Vec::new(),
            inputs: true,
            type_link: None,
        });
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DateFolderKind {
    BeginDates,
    EndDates,
    DateParts,
}

pub(super) fn parse_date_folder_suffix(path: &str) -> Option<(&str, DateFolderKind)> {
    let (prefix, suffix) = path.rsplit_once('.')?;
    if prefix.is_empty() {
        return None;
    }
    if eq_ci(suffix, "BeginDates") || eq_ci(suffix, "ДатыНачала") {
        Some((prefix, DateFolderKind::BeginDates))
    } else if eq_ci(suffix, "EndDates") || eq_ci(suffix, "ДатыКонца") {
        Some((prefix, DateFolderKind::EndDates))
    } else if eq_ci(suffix, "DateParts") || eq_ci(suffix, "ЧастиДат") {
        Some((prefix, DateFolderKind::DateParts))
    } else {
        None
    }
}

pub(super) fn write_date_folders(
    out: &mut String,
    int_path: &str,
    rus_path: &str,
    title: &str,
    added: &mut Vec<(String, bool)>,
) {
    for (en, ru, ru_title) in [
        ("BeginDates", "ДатыНачала", "Даты начала"),
        ("EndDates", "ДатыКонца", "Даты конца"),
        ("DateParts", "ЧастиДат", "Части дат"),
    ] {
        let full_int = format!("{int_path}.{en}");
        let full_rus = format!("{rus_path}.{ru}");
        out.push_str("<item><dataPathInt>");
        escape(&full_int, out);
        out.push_str("</dataPathInt>");
        if full_rus != full_int {
            out.push_str("<dataPathRus>");
            escape(&full_rus, out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        escape(title, out);
        out.push('.');
        escape(ru_title, out);
        out.push_str("</title><isFolder>true</isFolder></item>");
        added.push((full_int, false));
    }
}

pub(super) fn write_date_leaves(
    out: &mut String,
    int_path: &str,
    rus_path: &str,
    title: &str,
    fr: &'static str,
    folder: DateFolderKind,
    field_use: u8,
) {
    let has_date = fr != "Time";
    let has_time = fr != "Date";
    let with_cmp = matches!(field_use, 2 | 3 | 4 | 9);
    let mut emit = |en: &str, ru: &str, ru_title: &str, kind: Kind| {
        let full_int = format!("{int_path}.{en}");
        let full_rus = format!("{rus_path}.{ru}");
        out.push_str("<item><dataPathInt>");
        escape(&full_int, out);
        out.push_str("</dataPathInt>");
        if full_rus != full_int {
            out.push_str("<dataPathRus>");
            escape(&full_rus, out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        escape(title, out);
        out.push('.');
        escape(ru_title, out);
        out.push_str("</title>");
        write_kind_value_type(out, &kind, false);
        out.push_str("<isLeaf>true</isLeaf>");
        if with_cmp {
            let cmp = compare_kind_of(&kind, false);
            if cmp != 0 {
                out.push_str(&format!(
                    "<availableCompareKind>{cmp}</availableCompareKind>"
                ));
            }
        }
        out.push_str("</item>");
    };
    match folder {
        DateFolderKind::BeginDates => {
            if has_date {
                for (en, ru, t) in [
                    ("BegOfDay", "НачалоДня", "Начало дня"),
                    ("BegOfWeek", "НачалоНедели", "Начало недели"),
                    ("BegOfTenDays", "НачалоДекады", "Начало декады"),
                    ("BegOfMonth", "НачалоМесяца", "Начало месяца"),
                    ("BegOfQuarter", "НачалоКвартала", "Начало квартала"),
                    ("BegOfHalfYear", "НачалоПолугодия", "Начало полугодия"),
                    ("BegOfYear", "НачалоГода", "Начало года"),
                ] {
                    emit(en, ru, t, Kind::Date(fr));
                }
            }
            if has_time {
                for (en, ru, t) in [
                    ("BegOfHour", "НачалоЧаса", "Начало часа"),
                    ("BegOfMinute", "НачалоМинуты", "Начало минуты"),
                ] {
                    emit(en, ru, t, Kind::Date(fr));
                }
            }
        }
        DateFolderKind::EndDates => {
            if has_date {
                for (en, ru, t) in [
                    ("EndOfDay", "КонецДня", "Конец дня"),
                    ("EndOfWeek", "КонецНедели", "Конец недели"),
                    ("EndOfTenDays", "КонецДекады", "Конец декады"),
                    ("EndOfMonth", "КонецМесяца", "Конец месяца"),
                    ("EndOfQuarter", "КонецКвартала", "Конец квартала"),
                    ("EndOfHalfYear", "КонецПолугодия", "Конец полугодия"),
                    ("EndOfYear", "КонецГода", "Конец года"),
                ] {
                    emit(en, ru, t, Kind::Date(fr));
                }
            }
            if has_time {
                for (en, ru, t) in [
                    ("EndOfHour", "КонецЧаса", "Конец часа"),
                    ("EndOfMinute", "КонецМинуты", "Конец минуты"),
                ] {
                    emit(en, ru, t, Kind::Date(fr));
                }
            }
        }
        DateFolderKind::DateParts => {
            let num = |digits| Kind::Num {
                digits,
                fraction: 0,
                nonnegative: true,
            };
            if has_date {
                for (en, ru, t, k) in [
                    ("Year", "Год", "Год", num(4)),
                    ("HalfYear", "Полугодие", "Полугодие", num(1)),
                    ("Quarter", "Квартал", "Квартал", num(1)),
                    ("Month", "Месяц", "Месяц", num(2)),
                    (
                        "MonthName",
                        "НазваниеМесяца",
                        "Название месяца",
                        Kind::Str(0),
                    ),
                    ("DayOfYear", "ДеньГода", "День года", num(3)),
                    ("Day", "День", "День", num(2)),
                    ("WeekOfYear", "НеделяГода", "Неделя года", num(2)),
                    ("WeekDay", "ДеньНедели", "День недели", num(1)),
                    (
                        "WeekDayName",
                        "НазваниеДняНедели",
                        "Название дня недели",
                        Kind::Str(0),
                    ),
                ] {
                    emit(en, ru, t, k);
                }
            }
            if has_time {
                for (en, ru, t, k) in [
                    ("Hour", "Час", "Час", num(2)),
                    ("Minute", "Минута", "Минута", num(2)),
                ] {
                    emit(en, ru, t, k);
                }
            }
        }
    }
}

pub(super) fn field_is_leaf(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Str(_)
            | Kind::FixedStr(_)
            | Kind::Num { .. }
            | Kind::Bool
            | Kind::DocType(_)
            | Kind::Uuid
            | Kind::RecordType
            | Kind::PointInTime
    ) || matches!(kind, Kind::Mixed(m) if !m.has_refs() && m.date.is_none())
}

pub(super) fn compare_kind_of(kind: &Kind, predefined_name: bool) -> u32 {
    if predefined_name {
        return 51331;
    }
    match kind {
        Kind::DocType(_) | Kind::Uuid => 51331,
        Kind::Refs(_) | Kind::Ref(_) => 64387,
        Kind::Str(0) => 1_033_280,
        Kind::Str(_) | Kind::FixedStr(_) => 1_035_519,
        Kind::Num { .. } | Kind::Date(_) | Kind::RecordType => 51391,
        Kind::Bool => 49155,
        Kind::PointInTime => 0,
        Kind::Table | Kind::Characteristic(_) | Kind::RefOrFixedStr(..) => 1_048_575,
        Kind::Mixed(m) => m.compare_kind(),
    }
}

fn write_kind_value_type(out: &mut String, kind: &Kind, cache: bool) {
    let core = if cache {
        String::new()
    } else {
        format!(" xmlns=\"{NS_CORE}\"")
    };
    let v = if cache { "v8:" } else { "" };
    let reference = |out: &mut String, r: &str| {
        if cache {
            out.push_str("<v8:Type>cfg:");
        } else {
            out.push_str(&format!("<Type{core} xmlns:d4p1=\"{NS_CFG}\">d4p1:"));
        }
        escape(r, out);
        out.push_str(&format!("</{v}Type>"));
    };
    match kind {
        Kind::Table => {}
        Kind::Str(len) => out.push_str(&format!(
            "<valueType><{v}Type{core}>xs:string</{v}Type><{v}StringQualifiers{core}><{v}Length>{len}</{v}Length>\
<{v}AllowedLength>Variable</{v}AllowedLength></{v}StringQualifiers></valueType>"
        )),
        Kind::FixedStr(len) => out.push_str(&format!(
            "<valueType><{v}Type{core}>xs:string</{v}Type><{v}StringQualifiers{core}><{v}Length>{len}</{v}Length>\
<{v}AllowedLength>Fixed</{v}AllowedLength></{v}StringQualifiers></valueType>"
        )),
        Kind::Num { digits, fraction, nonnegative } => out.push_str(&format!(
            "<valueType><{v}Type{core}>xs:decimal</{v}Type><{v}NumberQualifiers{core}><{v}Digits>{digits}</{v}Digits>\
<{v}FractionDigits>{fraction}</{v}FractionDigits><{v}AllowedSign>{}</{v}AllowedSign></{v}NumberQualifiers></valueType>",
            if *nonnegative { "Nonnegative" } else { "Any" }
        )),
        Kind::Date(fr) => out.push_str(&format!(
            "<valueType><{v}Type{core}>xs:dateTime</{v}Type><{v}DateQualifiers{core}><{v}DateFractions>{fr}</{v}DateFractions>\
</{v}DateQualifiers></valueType>"
        )),
        Kind::Bool => out.push_str(&format!("<valueType><{v}Type{core}>xs:boolean</{v}Type></valueType>")),
        Kind::Ref(r) => {
            out.push_str("<valueType>");
            reference(out, r);
            out.push_str("</valueType>");
        }
        Kind::Refs(rs) => {
            out.push_str("<valueType>");
            for r in rs {
                reference(out, r);
            }
            out.push_str("</valueType>");
        }
        Kind::RefOrFixedStr(r, len) => {
            out.push_str("<valueType>");
            reference(out, r);
            out.push_str(&format!(
                "<{v}Type{core}>xs:string</{v}Type><{v}StringQualifiers{core}><{v}Length>{len}</{v}Length>\
<{v}AllowedLength>Fixed</{v}AllowedLength></{v}StringQualifiers></valueType>"
            ));
        }
        Kind::Mixed(m) => {
            out.push_str("<valueType>");
            for t in &m.types {
                if t.starts_with("xs:") {
                    out.push_str(&format!("<{v}Type{core}>{t}</{v}Type>"));
                } else {
                    reference(out, t);
                }
            }
            for s in &m.sets {
                if cache {
                    out.push_str(&format!("<v8:TypeSet>cfg:{s}</v8:TypeSet>"));
                } else {
                    out.push_str(&format!(
                        "<TypeSet{core} xmlns:d4p1=\"{NS_CFG}\">d4p1:{s}</TypeSet>"
                    ));
                }
            }
            if let Some((digits, fraction, nonnegative)) = m.number {
                out.push_str(&format!(
                    "<{v}NumberQualifiers{core}><{v}Digits>{digits}</{v}Digits><{v}FractionDigits>{fraction}</{v}FractionDigits>\
<{v}AllowedSign>{}</{v}AllowedSign></{v}NumberQualifiers>",
                    if nonnegative { "Nonnegative" } else { "Any" }
                ));
            }
            if let Some((length, fixed)) = m.string {
                out.push_str(&format!(
                    "<{v}StringQualifiers{core}><{v}Length>{length}</{v}Length><{v}AllowedLength>{}</{v}AllowedLength>\
</{v}StringQualifiers>",
                    if fixed { "Fixed" } else { "Variable" }
                ));
            }
            if let Some(parts) = m.date {
                out.push_str(&format!(
                    "<{v}DateQualifiers{core}><{v}DateFractions>{parts}</{v}DateFractions></{v}DateQualifiers>"
                ));
            }
            out.push_str("</valueType>");
        }
        Kind::DocType(_) => out.push_str(&format!(
            "<valueType><{v}Type{core}>{v}Type</{v}Type></valueType>"
        )),
        Kind::Uuid => out.push_str(&format!("<valueType><{v}Type{core}>UUID</{v}Type></valueType>")),
        Kind::Characteristic(c) => {
            out.push_str(&format!("<valueType><TypeSet{core} xmlns:d4p1=\"{NS_CFG}\">d4p1:"));
            escape(c, out);
            out.push_str("</TypeSet></valueType>");
        }
        Kind::PointInTime => {
            if cache {
                out.push_str("<valueType><v8:Type>ent:PointOfTime</v8:Type></valueType>");
            } else {
                out.push_str(&format!(
                    "<valueType><Type{core} xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\">d4p1:PointOfTime</Type></valueType>"
                ));
            }
        }
        Kind::RecordType => {
            if cache {
                out.push_str("<valueType><v8:Type>ent:AccumulationRecordType</v8:Type></valueType>");
            } else {
                out.push_str(&format!(
                    "<valueType><Type{core} xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\">d4p1:AccumulationRecordType</Type></valueType>"
                ));
            }
        }
    }
}

pub(super) fn write_field(out: &mut String, f: &Field, usage: FieldUse) {
    write_field_as(out, f, usage, false);
}

pub(crate) fn cached_filter_fields(
    cfg: &Configuration,
    t: &MainTable,
) -> Result<String, QueryError> {
    let mut fields = fields_of(cfg, t)?;
    fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
    let mut out = String::from("<item><fields><use>4</use>");
    for f in &fields {
        if matches!(f.kind, Kind::Table) {
            return Err(unobserved("a cached available field of a tabular section"));
        }
        if matches!(f.kind, Kind::Uuid) {
            return Err(unobserved(
                "a cached available field of a unique identifier",
            ));
        }
        if matches!(f.kind, Kind::Characteristic(_)) {
            return Err(unobserved(
                "a cached available field of the value of a characteristic",
            ));
        }
        if matches!(f.kind, Kind::Mixed(_)) {
            return Err(unobserved("a cached available field of a composite type"));
        }
        if matches!(f.kind, Kind::RefOrFixedStr(..)) {
            return Err(unobserved(
                "a cached available field of a reference or a fixed string",
            ));
        }
        write_field_as(&mut out, f, FieldUse::Filter, true);
    }
    out.push_str("</fields></item>");
    Ok(out)
}

pub(crate) fn cached_fields(
    cfg: &Configuration,
    t: &MainTable,
    field_uses: &[u8],
) -> Result<String, QueryError> {
    if field_uses.is_empty() {
        return Ok("<item/>".to_string());
    }
    let mut out = String::from("<item>");
    for &u in field_uses {
        let mut fields = fields_of(cfg, t)?;
        match u {
            0 | 2 | 4 => {}
            5 => retain_by_field_use(&mut fields, 5),
            other => {
                return Err(unobserved(format!(
                    "a cached available field of the use {other}"
                )));
            }
        }
        if fields.iter().any(|f| {
            matches!(
                f.kind,
                Kind::Uuid | Kind::Characteristic(_) | Kind::RefOrFixedStr(..) | Kind::Mixed(_)
            ) || (u == 0
                && (matches!(f.kind, Kind::Str(0) | Kind::DocType(_)) || f.predefined_name))
        }) {
            return Err(unobserved(format!(
                "a cached available field of the use {u} of a kind not observed"
            )));
        }
        let moment = u == 0
            && match t.object.kind {
                MdKind::Document => true,
                MdKind::DocumentJournal => {
                    return Err(unobserved(
                        "a cached available field of an appearance of a journal",
                    ));
                }
                _ => false,
            };
        let mut titles: Vec<(String, Option<&Field>)> = fields
            .iter()
            .map(|f| (bsl_prim::fold_name(&f.title).replace('ё', "е"), Some(f)))
            .collect();
        if moment {
            titles.push((bsl_prim::fold_name("Момент времени"), None));
        }
        titles.sort_by(|a, b| a.0.cmp(&b.0));
        out.push_str(&format!("<fields><use>{}</use>", 1u32 << u));
        for (_, f) in titles {
            match f {
                None => out.push_str(
                    "<field><dataPathInt>PointInTime</dataPathInt><dataPathRus>МоментВремени</dataPathRus>\
<title>Момент времени</title><valueType><v8:Type>ent:PointOfTime</v8:Type></valueType><isLeaf>true</isLeaf></field>",
                ),
                Some(f) if u == 0 && matches!(f.kind, Kind::Table) => {
                    let mut one = String::new();
                    write_field_as(&mut one, f, FieldUse::Order, true);
                    out.push_str(&one.replace("<availableCompareKind>1048575</availableCompareKind>", ""));
                }
                Some(f) => write_field_as(
                    &mut out,
                    f,
                    if u == 0 || u == 5 {
                        FieldUse::Order
                    } else {
                        FieldUse::Filter
                    },
                    true,
                ),
            }
        }
        out.push_str("</fields>");
    }
    out.push_str("</item>");
    Ok(out)
}

pub(super) fn write_field_as(out: &mut String, f: &Field, usage: FieldUse, cache: bool) {
    write_field_prefixed(out, None, f, usage, cache);
}

pub(super) fn write_field_prefixed(
    out: &mut String,
    prefix: Option<(&str, &str, &str)>,
    f: &Field,
    usage: FieldUse,
    cache: bool,
) {
    let tag = if cache { "field" } else { "item" };
    out.push_str(&format!("<{tag}><dataPathInt>"));
    if let Some((p_int, p_rus, p_title)) = prefix {
        let full_int = format!("{p_int}.{}", f.int);
        let full_rus = format!("{p_rus}.{}", f.rus.unwrap_or(&f.int));
        escape(&full_int, out);
        out.push_str("</dataPathInt>");
        if full_rus != full_int {
            out.push_str("<dataPathRus>");
            escape(&full_rus, out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        escape(p_title, out);
        out.push('.');
        escape(&f.title, out);
        out.push_str("</title>");
    } else {
        escape(&f.int, out);
        out.push_str("</dataPathInt>");
        if let Some(r) = f.rus
            && r != f.int
        {
            out.push_str("<dataPathRus>");
            escape(r, out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        escape(&f.title, out);
        out.push_str("</title>");
    }
    if matches!(f.kind, Kind::Table) {
        out.push_str("<isFolder>true</isFolder><isTable>true</isTable><availableCompareKind>1048575</availableCompareKind>");
        out.push_str(&format!("</{tag}>"));
        return;
    }
    write_kind_value_type(out, &f.kind, cache);
    if field_is_leaf(&f.kind) {
        out.push_str("<isLeaf>true</isLeaf>");
    }
    let dated = match &f.kind {
        Kind::Date(_) => true,
        Kind::Mixed(m) => m.date.is_some(),
        _ => false,
    };
    if usage == FieldUse::Selection && dated {
        out.push_str(
            "<isDateAdditionAvailable xsi:type=\"xs:boolean\">true</isDateAdditionAvailable>",
        );
    }
    if usage != FieldUse::Filter {
        out.push_str(&format!("</{tag}>"));
        return;
    }
    let compare = compare_kind_of(&f.kind, f.predefined_name);
    out.push_str(&format!(
        "<availableCompareKind>{compare}</availableCompareKind>"
    ));
    if let Kind::DocType(docs) = &f.kind
        && !cache
    {
        let last = docs.len();
        out.push_str(&format!(
            "<availableValue><valueType xmlns=\"{NS_CORE}\"/><lastId xmlns=\"{NS_CORE}\" xsi:type=\"xs:decimal\">{last}</lastId>\
<item xmlns=\"{NS_CORE}\"><value xmlns:d5p1=\"http://v8.1c.ru/8.2/data/types\" xsi:type=\"Type\">d5p1:Undefined</value>\
<id xsi:type=\"xs:decimal\">{last}</id></item>"
        ));
        for (k, (ty, title)) in docs.iter().enumerate() {
            out.push_str(&format!(
                "<item xmlns=\"{NS_CORE}\"><value xmlns:d5p1=\"{NS_CFG}\" xsi:type=\"Type\">d5p1:"
            ));
            escape(ty, out);
            out.push_str("</value><presentation>");
            escape(title, out);
            out.push_str(&format!(
                "</presentation><id xsi:type=\"xs:decimal\">{k}</id></item>"
            ));
        }
        out.push_str("</availableValue>");
    } else if let Kind::DocType(docs) = &f.kind {
        let last = docs.len();
        out.push_str(&format!(
            "<availableValue><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">{last}</v8:lastId><v8:item>\
<v8:value xmlns:d14p1=\"http://v8.1c.ru/8.2/data/types\" xsi:type=\"v8:Type\">d14p1:Undefined</v8:value>\
<v8:id xsi:type=\"xs:decimal\">{last}</v8:id></v8:item>"
        ));
        for (k, (ty, title)) in docs.iter().enumerate() {
            out.push_str("<v8:item><v8:value xsi:type=\"v8:Type\">cfg:");
            escape(ty, out);
            out.push_str("</v8:value><v8:presentation>");
            escape(title, out);
            out.push_str(&format!(
                "</v8:presentation><v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
            ));
        }
        out.push_str("</availableValue>");
    }
    if !f.inputs {
        out.push_str(&format!("</{tag}>"));
        return;
    }
    out.push_str("<inputParameters>");
    for (p, field, mode) in &f.links {
        out.push_str("<choiceParameter><parameter>");
        escape(p, out);
        out.push_str("</parameter><field>");
        if let Some((p_int, _, _)) = prefix {
            escape(&format!("{p_int}.{field}"), out);
        } else {
            escape(field, out);
        }
        out.push_str("</field><mode>");
        escape(mode, out);
        out.push_str("</mode></choiceParameter>");
    }
    if let Some(l) = &f.type_link {
        out.push_str("<typeLink xsi:type=\"xs:string\">");
        if let Some((p_int, _, _)) = prefix {
            escape(&format!("{p_int}.{l}"), out);
        } else {
            escape(l, out);
        }
        out.push_str("</typeLink>");
    }
    out.push_str(&format!("<quickChoice>{}</quickChoice>", f.quick));
    if let Some(c) = &f.folders {
        out.push_str("<choiceFoldersAndItems>");
        escape(c, out);
        out.push_str("</choiceFoldersAndItems>");
    }
    out.push_str(&format!("</inputParameters></{tag}>"));
}

pub(super) fn standard_synonym(o: &MdObject, name: &str) -> Option<String> {
    fn xml_ru(x: &md_model::XmlElem) -> Option<String> {
        x.children
            .iter()
            .filter(|i| i.name.ends_with("item"))
            .find(|i| {
                i.children
                    .iter()
                    .any(|c| c.name.ends_with("lang") && c.text.as_deref() == Some("ru"))
            })
            .and_then(|i| i.children.iter().find(|c| c.name.ends_with("content")))
            .and_then(|c| c.text.clone())
            .filter(|t| !t.is_empty())
    }
    match o.prop("StandardAttributes")? {
        MdValue::StandardAttributes(l) => {
            let a = l.iter().find(|a| a.name == name)?;
            a.props
                .iter()
                .find(|p| p.name == "Synonym" || p.name.ends_with(":Synonym"))
                .and_then(|p| match &p.value {
                    MdValue::LStr(l) => {
                        l.0.iter()
                            .find(|(lang, t)| lang == "ru" && !t.is_empty())
                            .map(|(_, t)| t.clone())
                    }
                    MdValue::Xml(x) => xml_ru(x),
                    _ => None,
                })
        }
        MdValue::Xml(x) => {
            let a = x.children.iter().find(|c| {
                c.name.ends_with("StandardAttribute")
                    && c.attrs.iter().any(|(k, v)| k == "name" && v == name)
            })?;
            xml_ru(a.children.iter().find(|c| c.name.ends_with("Synonym"))?)
        }
        _ => None,
    }
}

fn text_of<'a>(o: &'a MdObject, name: &str) -> Option<&'a str> {
    match o.prop(name)? {
        MdValue::Text(t) => Some(t.trim()),
        _ => None,
    }
}

fn bool_of(v: Option<&MdValue>) -> bool {
    match v {
        Some(MdValue::Bool(b)) => *b,
        Some(MdValue::Text(t)) => t.trim() == "true",
        _ => false,
    }
}

pub(super) fn ref_object<'a>(cfg: &'a Configuration, r: &str) -> Option<&'a MdObject> {
    let (kind, name) = r.split_once('.')?;
    let kind = match kind {
        "CatalogRef" => MdKind::Catalog,
        "EnumRef" => MdKind::Enum,
        "DocumentRef" => MdKind::Document,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "ExchangePlanRef" => MdKind::ExchangePlan,
        "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
        "BusinessProcessRef" => MdKind::BusinessProcess,
        "TaskRef" => MdKind::Task,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name))
}

fn ref_choice_mode_quick(cfg: &Configuration, r: &str) -> Option<bool> {
    let o = ref_object(cfg, r)?;
    if !matches!(
        o.kind,
        MdKind::Catalog
            | MdKind::Enum
            | MdKind::ChartOfCharacteristicTypes
            | MdKind::ExchangePlan
            | MdKind::ChartOfAccounts
            | MdKind::ChartOfCalculationTypes
    ) {
        return None;
    }
    Some(match text_of(o, "ChoiceMode") {
        Some("FromForm") => false,
        Some("QuickChoice") => true,
        _ => bool_of(o.prop("QuickChoice")),
    })
}

pub(super) fn quick_choice_refs(
    cfg: &Configuration,
    refs: &[&str],
    own: Option<&str>,
) -> Result<bool, QueryError> {
    let mut any_choice_mode_type = false;
    for r in refs {
        if let Some(q) = ref_choice_mode_quick(cfg, r) {
            if !q {
                return Ok(false);
            }
            any_choice_mode_type = true;
        }
    }
    if any_choice_mode_type {
        return Ok(true);
    }
    match own.unwrap_or("Auto") {
        "Use" => Ok(true),
        "DontUse" | "Auto" => Ok(false),
        v => Err(unobserved(format!(
            "the quick choice {v} of an available field"
        ))),
    }
}

pub(super) fn quick_choice(
    cfg: &Configuration,
    r: &str,
    own: Option<&str>,
) -> Result<bool, QueryError> {
    quick_choice_refs(cfg, &[r], own)
}

pub(super) fn mixed_choice(
    cfg: &Configuration,
    m: &Mixed,
    c: &md_model::Child,
) -> Result<(bool, Option<String>), QueryError> {
    if !m.has_refs() {
        return Ok((false, None));
    }
    let own = match c.prop("QuickChoice") {
        Some(MdValue::Text(t)) => Some(t.trim()),
        _ => None,
    };
    let folders = match c.prop("ChoiceFoldersAndItems") {
        Some(MdValue::Text(t)) => t.trim().to_string(),
        _ => "Items".to_string(),
    };
    let quick = match (m.sets.as_slice(), own) {
        ([], _) => quick_choice_refs(cfg, &m.refs(), own)?,
        (_, None | Some("Auto" | "DontUse")) => false,
        (_, Some(v)) => {
            return Err(unobserved(format!(
                "the quick choice {v} of an available field of a set of types"
            )));
        }
    };
    Ok((quick, Some(folders)))
}

fn owner_refs(o: &MdObject) -> Result<Vec<String>, QueryError> {
    let Some(MdValue::RefList(list)) = o.prop("Owners") else {
        return Err(unobserved(
            "an available field Owner of a catalog without owners",
        ));
    };
    let mut refs = list
        .iter()
        .map(|r| {
            r.name
                .strip_prefix("Catalog.")
                .map(|n| format!("CatalogRef.{n}"))
                .ok_or_else(|| {
                    unobserved(format!("an available field Owner of the owner {}", r.name))
                })
        })
        .collect::<Result<Vec<_>, _>>()?;
    if refs.is_empty() {
        return Err(unobserved(
            "an available field Owner of a catalog without owners",
        ));
    }
    refs.sort();
    Ok(refs)
}

fn defined<'a>(cfg: &'a Configuration, t: &'a TypeDescription) -> &'a TypeDescription {
    let [one] = t.types.as_slice() else {
        return t;
    };
    let name = one.name.to_string();
    name.strip_prefix("cfg:DefinedType.")
        .and_then(|n| cfg.find(MdKind::DefinedType, n))
        .and_then(|d| match d.prop("Type") {
            Some(MdValue::Type(inner)) => Some(inner),
            _ => None,
        })
        .unwrap_or(t)
}

fn attribute_kind(
    cfg: &Configuration,
    name: &str,
    t: &TypeDescription,
) -> Result<Kind, QueryError> {
    let t = defined(cfg, t);
    if let [a, b] = t.types.as_slice() {
        let (a, b) = (a.name.to_string(), b.name.to_string());
        let reference = [&a, &b]
            .into_iter()
            .find_map(|x| x.strip_prefix("cfg:").filter(|r| r.contains("Ref.")));
        let string = a == "xs:string" || b == "xs:string";
        if let (Some(r), true, Some(q)) = (reference, string, t.string)
            && q.fixed
            && q.length > 0
        {
            return Ok(Kind::RefOrFixedStr(r.to_string(), q.length));
        }
    }
    kind_of(name, t)
}

pub(super) fn kind_of(name: &str, t: &TypeDescription) -> Result<Kind, QueryError> {
    if let Some(m) = Mixed::of(t) {
        return Ok(Kind::Mixed(Box::new(m)));
    }
    let [one] = t.types.as_slice() else {
        return Err(unobserved(format!(
            "an available field {name} of a composite type"
        )));
    };
    let ty = one.name.to_string();
    Ok(match ty.as_str() {
        "xs:string" => match t.string {
            Some(q) if q.length == 0 || !q.fixed => Kind::Str(q.length),
            Some(q) => Kind::FixedStr(q.length),
            None => Kind::Str(0),
        },
        "xs:decimal" => {
            let n = t
                .number
                .ok_or_else(|| unobserved(format!("a number {name} without qualifiers")))?;
            Kind::Num {
                digits: n.digits,
                fraction: n.fraction,
                nonnegative: n.nonnegative,
            }
        }
        "xs:dateTime" => Kind::Date(match t.date {
            Some(md_model::DateFractions::Date) => "Date",
            Some(md_model::DateFractions::Time) => "Time",
            _ => "DateTime",
        }),
        "xs:boolean" => Kind::Bool,
        "v8:UUID" => Kind::Uuid,
        _ => match ty.strip_prefix("cfg:") {
            Some(r) if r.contains("Ref.") => Kind::Ref(r.to_string()),
            _ => {
                return Err(unobserved(format!(
                    "an available field {name} of the type {ty}"
                )));
            }
        },
    })
}

pub(super) fn links(
    o: &MdObject,
    a: &md_model::Child,
) -> Result<Vec<(String, String, String)>, QueryError> {
    if let Some(MdValue::Xml(p)) = a.prop("ChoiceParameters")
        && !p.children.is_empty()
    {
        return Err(unobserved(format!(
            "the choice parameters of the available field {}",
            a.name
        )));
    }
    let Some(MdValue::Xml(l)) = a.prop("ChoiceParameterLinks") else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for link in &l.children {
        let get = |tag: &str| {
            link.children
                .iter()
                .find(|c| c.name.rsplit(':').next() == Some(tag))
                .and_then(|c| c.text.clone())
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let path = get("DataPath");
        let steps: Vec<&str> = path.split('.').collect();
        let field = match steps.as_slice() {
            [_, owner, "StandardAttribute", "Ref"] if *owner == o.name => "Ссылка".to_string(),
            [_, owner, "StandardAttribute", "LineNumber"] if *owner == o.name => {
                "НомерСтроки".to_string()
            }
            [_, owner, "Attribute", f] if *owner == o.name => (*f).to_string(),
            [_, owner, "TabularSection", _, "Attribute", f] if *owner == o.name => (*f).to_string(),
            [_, owner, "Dimension", f] if *owner == o.name => (*f).to_string(),
            _ => {
                return Err(unobserved(format!(
                    "the link {path} of the choice parameters of the available field {}",
                    a.name
                )));
            }
        };
        out.push((get("Name"), field, get("ValueChange")));
    }
    Ok(out)
}

fn fields_of(cfg: &Configuration, t: &MainTable) -> Result<Vec<Field>, QueryError> {
    fields_for(cfg, t, false)
}

fn fields_for(
    cfg: &Configuration,
    t: &MainTable,
    for_code: bool,
) -> Result<Vec<Field>, QueryError> {
    if t.object.kind == MdKind::DocumentJournal {
        return journal_fields(cfg, t);
    }
    if t.object.kind == MdKind::FilterCriterion {
        return criterion_fields(cfg, t.object);
    }
    if matches!(
        t.object.kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister
    ) {
        return register_fields(cfg, t.object, for_code);
    }
    let o = t.object;
    let own_ref = t
        .object
        .generated_types
        .iter()
        .find(|g| g.category == "Ref")
        .map(|_| match o.kind {
            MdKind::Catalog => format!("CatalogRef.{}", o.name),
            MdKind::ChartOfCharacteristicTypes => {
                format!("ChartOfCharacteristicTypesRef.{}", o.name)
            }
            _ => format!("DocumentRef.{}", o.name),
        })
        .ok_or_else(|| unobserved("an available field Ref without a type"))?;
    let own_quick = bool_of(o.prop("QuickChoice"));
    let mut out = Vec::new();
    match o.kind {
        MdKind::Catalog | MdKind::Document | MdKind::ChartOfCharacteristicTypes => {}
        k => {
            return Err(unobserved(format!(
                "the available fields of a list of {k:?}"
            )));
        }
    }
    if o.kind == MdKind::Catalog
        && t.hierarchical
        && text_of(o, "HierarchyType") != Some("HierarchyFoldersAndItems")
    {
        return Err(unobserved(
            "the available fields of a hierarchical catalog without groups",
        ));
    }
    for (en, ru) in &t.standard {
        let (kind, default_title, folders) = match *en {
            "Ref" => (
                Kind::Ref(own_ref.clone()),
                "Ссылка",
                Some("FoldersAndItems"),
            ),
            "Parent" => (
                Kind::Ref(own_ref.clone()),
                "Родитель",
                Some("FoldersAndItems"),
            ),
            "Code" => {
                let length = super::dlist::num_prop(o, "CodeLength");
                let kind = if text_of(o, "CodeType").is_some_and(|t| t == "Number") {
                    Kind::Num {
                        digits: length,
                        fraction: 0,
                        nonnegative: true,
                    }
                } else {
                    Kind::Str(length)
                };
                (kind, "Код", None)
            }
            "Description" => (
                Kind::Str(super::dlist::num_prop(o, "DescriptionLength")),
                "Наименование",
                None,
            ),
            "Number" => {
                if text_of(o, "NumberType").is_some_and(|t| t != "String") {
                    return Err(unobserved("an available field Number of a number"));
                }
                (
                    Kind::Str(super::dlist::num_prop(o, "NumberLength")),
                    "Номер",
                    None,
                )
            }
            "Owner" => (
                Kind::Refs(owner_refs(o)?),
                "Владелец",
                Some("FoldersAndItems"),
            ),
            "Date" => (Kind::Date("DateTime"), "Дата", None),
            "DeletionMark" => (Kind::Bool, "Пометка удаления", None),
            "Predefined" => (Kind::Bool, "Предопределенный", None),
            "IsFolder" => (Kind::Bool, "Это группа", None),
            "Posted" => (Kind::Bool, "Проведен", None),
            "PredefinedDataName" => (Kind::Str(256), "Имя предопределенных данных", None),
            "PointInTime" | "ValueType" => continue,
            other => return Err(unobserved(format!("the available field {other} of a list"))),
        };
        let quick = matches!(kind, Kind::Ref(_)) && own_quick;
        out.push(Field {
            int: (*en).to_string(),
            rus: Some(ru),
            title: standard_synonym(o, en).unwrap_or_else(|| default_title.to_string()),
            predefined_name: *en == "PredefinedDataName",
            quick: quick && *en != "Ref" && *en != "Parent",
            folders: folders.map(str::to_string),
            kind,
            links: Vec::new(),
            inputs: true,
            type_link: None,
        });
    }
    for c in &o.children {
        let title = c
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| c.name.clone());
        match c.tag {
            ChildTag::Attribute => {
                let ty = c.type_desc().ok_or_else(|| {
                    unobserved(format!("an available field {} without a type", c.name))
                })?;
                if matches!(ty.types.as_slice(), [one] if one.name.to_string() == "v8:ValueStorage")
                {
                    continue;
                }
                let kind = attribute_kind(cfg, &c.name, ty)?;
                let own = match c.prop("QuickChoice") {
                    Some(MdValue::Text(t)) => Some(t.trim()),
                    _ => None,
                };
                let (quick, folders) = match &kind {
                    Kind::Ref(r) | Kind::RefOrFixedStr(r, _) => {
                        let folders = match c.prop("ChoiceFoldersAndItems") {
                            Some(MdValue::Text(t)) => t.trim().to_string(),
                            _ => "Items".to_string(),
                        };
                        (quick_choice(cfg, r, own)?, Some(folders))
                    }
                    Kind::Refs(rs) => {
                        let folders = match c.prop("ChoiceFoldersAndItems") {
                            Some(MdValue::Text(t)) => t.trim().to_string(),
                            _ => "Items".to_string(),
                        };
                        let refs: Vec<&str> = rs.iter().map(String::as_str).collect();
                        (quick_choice_refs(cfg, &refs, own)?, Some(folders))
                    }
                    Kind::Mixed(m) => mixed_choice(cfg, m, c)?,
                    _ => (false, None),
                };
                out.push(Field {
                    int: c.name.clone(),
                    rus: None,
                    title,
                    kind,
                    predefined_name: false,
                    quick,
                    folders,
                    links: if for_code { Vec::new() } else { links(o, c)? },
                    inputs: true,
                    type_link: None,
                });
            }
            ChildTag::TabularSection => out.push(Field {
                int: c.name.clone(),
                rus: None,
                title,
                kind: Kind::Table,
                predefined_name: false,
                quick: false,
                folders: None,
                links: Vec::new(),
                inputs: true,
                type_link: None,
            }),
            _ => {}
        }
    }
    Ok(out)
}

fn register_fields(
    cfg: &Configuration,
    o: &MdObject,
    for_code: bool,
) -> Result<Vec<Field>, QueryError> {
    let std = |int: &str, rus: &'static str, title: &str, kind: Kind| Field {
        int: int.to_string(),
        rus: Some(rus),
        title: standard_synonym(o, int).unwrap_or_else(|| title.to_string()),
        kind,
        predefined_name: false,
        quick: false,
        folders: None,
        links: Vec::new(),
        inputs: true,
        type_link: None,
    };
    let mut out = Vec::new();
    if o.kind == MdKind::InformationRegister {
        if text_of(o, "WriteMode").is_some_and(|m| m != "Independent") {
            return Err(unobserved(
                "the available fields of a register of information written by a recorder",
            ));
        }
        match text_of(o, "InformationRegisterPeriodicity") {
            Some("Nonperiodical") | None => {}
            Some("Year" | "Quarter" | "Month" | "Day") => {
                out.push(std("Period", "Период", "Период", Kind::Date("Date")));
            }
            Some("Second") => out.push(std("Period", "Период", "Период", Kind::Date("DateTime"))),
            Some(p) => {
                return Err(unobserved(format!(
                    "the available field Period of the periodicity {p}"
                )));
            }
        }
    } else {
        out.push(std("Period", "Период", "Период", Kind::Date("DateTime")));
        let mut recorders: Vec<(String, String)> = cfg
            .objects
            .iter()
            .filter(|d| d.kind == MdKind::Document)
            .filter(|d| match d.prop("RegisterRecords") {
                Some(MdValue::RefList(l)) => l.iter().any(|r| {
                    r.id == Some(o.id) || r.name == format!("AccumulationRegister.{}", o.name)
                }),
                _ => false,
            })
            .filter_map(|d| {
                d.generated_types
                    .iter()
                    .find(|g| g.category == "Ref")
                    .map(|g| (g.type_id.to_string(), format!("DocumentRef.{}", d.name)))
            })
            .collect();
        recorders.sort();
        if recorders.is_empty() {
            return Err(unobserved(
                "the available fields of a register of accumulation without recorders",
            ));
        }
        let mut recorder = std(
            "Recorder",
            "Регистратор",
            "Регистратор",
            Kind::Refs(recorders.into_iter().map(|(_, r)| r).collect()),
        );
        recorder.folders = Some("FoldersAndItems".to_string());
        out.push(recorder);
        out.push(std(
            "LineNumber",
            "НомерСтроки",
            "Номер строки",
            Kind::Num {
                digits: 9,
                fraction: 0,
                nonnegative: true,
            },
        ));
        out.push(std("Active", "Активность", "Активность", Kind::Bool));
        if text_of(o, "RegisterType") != Some("Turnovers") {
            out.push(std(
                "RecordType",
                "ВидДвижения",
                "Вид движения",
                Kind::RecordType,
            ));
        }
    }
    for c in &o.children {
        if !matches!(
            c.tag,
            ChildTag::Dimension | ChildTag::Resource | ChildTag::Attribute
        ) {
            continue;
        }
        let title = c
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map(|(_, t)| t.clone())
            .unwrap_or_else(|| c.name.clone());
        let ty = c
            .type_desc()
            .ok_or_else(|| unobserved(format!("an available field {} without a type", c.name)))?;
        if matches!(ty.types.as_slice(), [one] if one.name.to_string() == "v8:ValueStorage") {
            continue;
        }
        let kind = register_kind(cfg, &c.name, ty)?;
        let own = match c.prop("QuickChoice") {
            Some(MdValue::Text(t)) => Some(t.trim()),
            _ => None,
        };
        let folders = || match c.prop("ChoiceFoldersAndItems") {
            Some(MdValue::Text(t)) => t.trim().to_string(),
            _ => "Items".to_string(),
        };
        let (quick, folders) = match &kind {
            Kind::Ref(r) => (quick_choice(cfg, r, own)?, Some(folders())),
            Kind::Refs(rs) => {
                let refs: Vec<&str> = rs.iter().map(String::as_str).collect();
                (quick_choice_refs(cfg, &refs, own)?, Some(folders()))
            }
            Kind::Mixed(m) => mixed_choice(cfg, m, c)?,
            Kind::Characteristic(_) => match own.unwrap_or("Auto") {
                "Auto" | "DontUse" => (false, Some(folders())),
                v => {
                    return Err(unobserved(format!(
                        "the quick choice {v} of the value of a characteristic"
                    )));
                }
            },
            _ => (false, None),
        };
        out.push(Field {
            int: c.name.clone(),
            rus: None,
            title,
            kind,
            predefined_name: false,
            quick,
            folders,
            links: if for_code { Vec::new() } else { links(o, c)? },
            inputs: true,
            type_link: if for_code { None } else { type_link(o, c)? },
        });
    }
    Ok(out)
}

fn register_kind(cfg: &Configuration, name: &str, t: &TypeDescription) -> Result<Kind, QueryError> {
    let t = defined(cfg, t);
    match t.types.as_slice() {
        [one] if one.set => match one.name.to_string().strip_prefix("cfg:Characteristic.") {
            Some(c) => Ok(Kind::Characteristic(format!("Characteristic.{c}"))),
            None => kind_of(name, t),
        },
        [_] => kind_of(name, t),
        many => {
            let refs: Option<Vec<String>> = many
                .iter()
                .map(|r| {
                    let n = r.name.to_string();
                    n.strip_prefix("cfg:")
                        .filter(|n| !r.set && n.contains("Ref."))
                        .map(str::to_string)
                })
                .collect();
            refs.map_or_else(|| kind_of(name, t), |r| Ok(Kind::Refs(r)))
        }
    }
}

fn type_link(o: &MdObject, a: &md_model::Child) -> Result<Option<String>, QueryError> {
    let Some(MdValue::Xml(l)) = a.prop("LinkByType") else {
        return Ok(None);
    };
    let get = |tag: &str| {
        l.children
            .iter()
            .find(|c| c.name.rsplit(':').next() == Some(tag))
            .and_then(|c| c.text.clone())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let path = get("DataPath");
    if path.is_empty() {
        return Ok(None);
    }
    let steps: Vec<&str> = path.split('.').collect();
    match (steps.as_slice(), get("LinkItem").as_str()) {
        ([_, owner, "Dimension", f], "0" | "") if *owner == o.name => Ok(Some((*f).to_string())),
        _ => Err(unobserved(format!(
            "the link by type {path} of the available field {}",
            a.name
        ))),
    }
}

fn criterion_fields(cfg: &Configuration, o: &MdObject) -> Result<Vec<Field>, QueryError> {
    let mut docs = super::dlist::criterion_documents(cfg, o);
    docs.sort_by_cached_key(|d| {
        d.generated_types
            .iter()
            .find(|g| g.category == "Ref")
            .map(|g| g.type_id.to_string())
            .unwrap_or_default()
    });
    if docs.is_empty() {
        return Err(unobserved(
            "the available fields of a filter criterion without documents",
        ));
    }
    let refs: Vec<String> = docs
        .iter()
        .map(|d| format!("DocumentRef.{}", d.name))
        .collect();
    Ok(vec![Field {
        int: "Ref".to_string(),
        rus: Some("Ссылка"),
        title: "Ссылка".to_string(),
        kind: Kind::Refs(refs),
        predefined_name: false,
        quick: false,
        folders: Some("FoldersAndItems".to_string()),
        links: Vec::new(),
        inputs: true,
        type_link: None,
    }])
}

pub(super) fn journal_fields(cfg: &Configuration, t: &MainTable) -> Result<Vec<Field>, QueryError> {
    let o = t.object;
    let mut docs = super::dlist::journal_documents(cfg, o);
    docs.sort_by_cached_key(|d| {
        d.generated_types
            .iter()
            .find(|g| g.category == "Ref")
            .map(|g| g.type_id.to_string())
            .unwrap_or_default()
    });
    if docs.is_empty() {
        return Err(unobserved(
            "the available fields of a journal without documents",
        ));
    }
    let mut number = None;
    for d in &docs {
        if text_of(d, "NumberType").is_some_and(|t| t != "String") {
            return Err(unobserved("an available field Number of a number"));
        }
        let n = super::dlist::num_prop(d, "NumberLength");
        if number.is_some_and(|x| x != n) {
            return Err(unobserved(
                "the documents of a journal numbered by numbers of other lengths",
            ));
        }
        number = Some(n);
    }
    let refs: Vec<String> = docs
        .iter()
        .map(|d| format!("DocumentRef.{}", d.name))
        .collect();
    let title_of = |d: &MdObject| {
        let object = match d.prop("ObjectPresentation") {
            Some(MdValue::LStr(l)) => {
                l.0.iter()
                    .find(|(lang, t)| lang == "ru" && !t.is_empty())
                    .map(|(_, t)| t.clone())
            }
            _ => None,
        };
        object.unwrap_or_else(|| {
            d.synonym
                .0
                .iter()
                .find(|(l, t)| l == "ru" && !t.is_empty())
                .map_or_else(|| d.name.clone(), |(_, t)| t.clone())
        })
    };
    let field =
        |int: &str, rus: Option<&'static str>, title: &str, kind: Kind, folders: Option<&str>| {
            Field {
                int: int.to_string(),
                rus,
                title: title.to_string(),
                kind,
                predefined_name: false,
                quick: false,
                folders: folders.map(str::to_string),
                links: Vec::new(),
                inputs: true,
                type_link: None,
            }
        };
    let mut out = Vec::new();
    for (en, ru) in &t.standard {
        out.push(match *en {
            "Date" => field(en, Some(ru), "Дата", Kind::Date("DateTime"), None),
            "Number" => field(en, Some(ru), "Номер", Kind::Str(number.unwrap_or(0)), None),
            "DeletionMark" => field(en, Some(ru), "Пометка удаления", Kind::Bool, None),
            "Posted" => field(en, Some(ru), "Проведен", Kind::Bool, None),
            "Ref" => field(
                en,
                Some(ru),
                "Ссылка",
                Kind::Refs(refs.clone()),
                Some("FoldersAndItems"),
            ),
            "Type" => field(
                en,
                Some(ru),
                "Тип документа",
                Kind::DocType(
                    docs.iter()
                        .map(|d| (format!("DocumentRef.{}", d.name), title_of(d)))
                        .collect(),
                ),
                None,
            ),
            "PointInTime" => continue,
            other => {
                return Err(unobserved(format!(
                    "the available field {other} of a journal"
                )));
            }
        });
    }
    for c in o.children.iter().filter(|c| c.tag == ChildTag::Column) {
        let ty = super::dlist::journal_column_type(cfg, o, &c.name).ok_or_else(|| {
            unobserved(format!("a column {} of a journal without a type", c.name))
        })?;
        let kind = kind_of(&c.name, &ty)?;
        let title = c
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map_or_else(|| c.name.clone(), |(_, t)| t.clone());
        let (quick, folders) = match &kind {
            Kind::Ref(r) => (quick_choice(cfg, r, None)?, Some("FoldersAndItems")),
            Kind::Mixed(m) if m.has_refs() => (
                quick_choice_refs(cfg, &m.refs(), None)?,
                Some("FoldersAndItems"),
            ),
            Kind::Refs(rs) => {
                let refs: Vec<&str> = rs.iter().map(String::as_str).collect();
                (
                    quick_choice_refs(cfg, &refs, None)?,
                    Some("FoldersAndItems"),
                )
            }
            _ => (false, None),
        };
        let mut f = field(&c.name, None, &title, kind, folders);
        f.quick = quick;
        out.push(f);
    }
    Ok(out)
}
