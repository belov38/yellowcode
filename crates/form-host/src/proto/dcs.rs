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
    roxmltree::Document::parse(text).map_err(|e| QueryError::Request(format!("dcs: {e}")))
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
    let comparison = match kinds.first() {
        Some(&"FilterItemComparison") => Some(comparison_item(p.settings, p.user, field)?),
        _ => None,
    };
    let generated = generated_items(cfg, &kinds, comparison.as_ref(), elements)?;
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
    });
    Ok((answer, SettingsForm { fid, list_fid }))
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
    let left = kid_text(own, "left");
    let (title, kind, folders) = field(left).ok_or_else(|| {
        unobserved(format!(
            "a filter item of the user settings of the field {left}"
        ))
    })?;
    match (kind, folders) {
        (Kind::Ref(_), Some(choice)) => Ok(Comparison { title, choice }),
        _ => Err(unobserved(format!(
            "a filter item of the user settings of the field {left} other than a reference"
        ))),
    }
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
}

impl Generated {
    pub(crate) fn hippo(&self) -> String {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(self.pre.as_bytes());
        h.update(self.post.as_bytes());
        let d = h.finalize();
        let mut key: String = d[..16].iter().map(|b| format!("{b:02X}")).collect();
        let len = u32::try_from(self.pre.len() + self.post.len()).unwrap_or(u32::MAX);
        key.extend(len.to_le_bytes().iter().map(|b| format!("{b:02X}")));
        key.push_str("00000000");
        format!(
            "<key>{key}</key><pre>{}</pre><post>{}</post>",
            self.pre, self.post
        )
    }
}

struct PageIds {
    a: usize,
    b: usize,
    root: usize,
    prefix: String,
    data_ids: Vec<String>,
    data_name: String,
    title: String,
    choice: String,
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
    fn item_choice(&self) -> &str {
        &self.choice
    }
}

fn bar_items<'a, 'i>(n: Node<'a, 'i>) -> Vec<Node<'a, 'i>> {
    n.children()
        .filter(|c| matches!(c.tag_name().name(), "group" | "button"))
        .collect()
}

fn bar_again(elements: &str, from: usize) -> Result<(String, String), QueryError> {
    let d = roxmltree::Document::parse(elements.trim_start_matches('\u{feff}'))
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
    let at = Composer {
        form_id: SETTINGS_FORM_ID,
        data_ids: &["1"],
        data_name: "КОМПОНОВЩИКНАСТРОЕК",
    };
    let mut g = generate(cfg, &at, &items, elements).map_err(|_| refuse())?;
    g.cd.insert_str(0, "<m><ccn>settingsComposer</ccn></m>");
    g.dd.insert_str(0, &format!("<m ce=\"{}\"/>", g.focus));
    Ok(g)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Part {
    Comparison,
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
            Part::Comparison | Part::Parameter { .. } | Part::GroupUse
        )
    };
    let shown: Vec<(usize, &UserItem)> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.part != Part::None)
        .collect();
    let mains = shown.iter().filter(|(_, i)| main(i.part)).count();
    if mains > 0 && !main(shown[0].1.part) {
        return Err(refuse());
    }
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
        if main(i.part) && k > 0 {
            nodes.0 = ci::off_page(nodes.0);
        }
        pages.push(nodes);
    }
    let mut a_bases = Vec::new();
    let mut next = 29;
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
                root: if main(item.part) && k > 0 {
                    a_bases[0]
                } else {
                    1
                },
                prefix: format!("КомпоновщикНастроекПользовательскиеНастройкиЭлемент{n}"),
                data_ids,
                data_name,
                title: item.title.clone(),
                choice: item.choice.clone(),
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
    let (pre, post) = layout_patch(cfg, at.form_id, elements, &pages, &page_ids)?;
    let (focus, page) = if mains > 0 {
        let field = pages[0]
            .0
            .iter()
            .find(|n| matches!(n.kind, ci::Kind::Field(_)))
            .map(|n| n.at.1)
            .ok_or_else(refuse)?;
        (a_bases[0] + usize::from(field), "Основные".to_string())
    } else {
        (a_bases[0] + 6, format!("Элемент{}", shown[0].0))
    };
    let dd = format!("<g id=\"1\" cp=\"КомпоновщикНастроекПользовательскиеНастройки{page}\"/>");
    let mut urls: Vec<&str> = Vec::new();
    for part in [pre.as_str(), post.as_str()] {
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
    Ok(Generated {
        elemcs,
        created_a,
        cd,
        focus,
        dd,
        picmnf,
        pre,
        post,
    })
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

pub(crate) fn call_settings_form(
    sf: &SettingsForm,
    body: &[u8],
    tokens: &Tokens,
) -> Result<String, QueryError> {
    let d = parse(body)?;
    let r = d.root_element();
    let prm = kid(r, "prm").ok_or_else(|| QueryError::Request("call: no prm".into()))?;
    let method = prm
        .attribute("name")
        .ok_or_else(|| QueryError::Request("call: no method name".into()))?;
    if method != super::compose::UPDATE_USER_SETTINGS && method != super::compose::STANDARD {
        return Err(unobserved(format!(
            "logForm?cmd=call {method} of the settings form of a list"
        )));
    }
    let id = kid(r, "id")
        .and_then(|n| n.text())
        .unwrap_or(SETTINGS_FORM_ID);
    let fid = kid(r, "fid")
        .and_then(|n| n.text())
        .unwrap_or(sf.fid.as_str());
    let fover = kid(r, "fover")
        .and_then(|n| n.text())
        .unwrap_or(tokens.fover.as_str());

    let mut single_items: Vec<(usize, bool, bool)> = Vec::new();
    if let Some(us) = r
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "userSettings")
    {
        for (idx, item) in us.children().filter(|c| c.is_element()).enumerate() {
            let xsi_ty = item
                .attribute((NS_XSI, "type"))
                .unwrap_or("")
                .rsplit(':')
                .next()
                .unwrap_or("");
            if !matches!(
                xsi_ty,
                "Filter" | "Order" | "Selection" | "ConditionalAppearance" | "SettingStructure"
            ) {
                let is_filter_item = xsi_ty == "FilterItemComparison";
                let cmp = kid_text(item, "comparisonType");
                let has_value = !matches!(cmp, "Filled" | "NotFilled");
                single_items.push((idx, is_filter_item, has_value));
            }
        }
    }

    let mut elchs = String::new();
    if !single_items.is_empty() {
        let mut next_id = 550u32;
        let main_id = next_id;
        next_id += 2;
        elchs.push_str(&format!(
            "<lf:elemcs type=\"0\" id=\"{main_id}\" pid=\"1\" aid=\"29\" \
name=\"КомпоновщикНастроекПользовательскиеНастройкиОсновные\">\
<lf:guid>2883b55c-ecd7-431a-9da5-46fb5127d8ee</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{main_id}\"><lf:group org=\"AutoGenerated\" kind=\"Page\" verStretch=\"false\">\
<lf:title>Основные</lf:title><lf:pageData grouping=\"Vertical\">\
<lf:pic url=\"v8res://dcscore/_items.zip\"/></lf:pageData></lf:group></lf:elemcs>"
        ));
        for (idx, is_filter_item, has_value) in single_items {
            let grp_id = next_id;
            next_id += 2;
            let use_id = next_id;
            next_id += 4;
            elchs.push_str(&format!(
                "<lf:elemcs type=\"0\" id=\"{grp_id}\" pid=\"{main_id}\" aid=\"0\" \
name=\"КомпоновщикНастроекПользовательскиеНастройкиЭлемент{idx}\">\
<lf:guid>2883b55c-ecd7-431a-9da5-46fb5127d8ee</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{grp_id}\"><lf:group org=\"AutoGenerated\" kind=\"UsualGroup\">\
<lf:usualData repres=\"None\" bhv=\"Usual\" showTitle=\"false\" grouping=\"AlwaysHorizontal\"/></lf:group></lf:elemcs>\
<lf:elemcs type=\"0\" id=\"{use_id}\" pid=\"{grp_id}\" aid=\"0\" \
name=\"КомпоновщикНастроекПользовательскиеНастройкиЭлемент{idx}Использование\">\
<lf:guid>fd61cb9e-92dc-4c31-950a-c5105c637e71</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{use_id}\"><lf:field org=\"AutoGenerated\" kind=\"CheckBoxField\" titleLocation=\"Left\" clearEvents=\"true\">\
<lf:prop><lf:id>1</lf:id><lf:id>1</lf:id><lf:id>{idx}:e67e2953-cebe-4d97-bb93-12b17e6384f8</lf:id><lf:id>10000</lf:id></lf:prop>\
<lf:propName>КОМПОНОВЩИКНАСТРОЕК.USERSETTINGS[{idx}].USE</lf:propName>\
<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp><lf:checkData/></lf:field></lf:elemcs>"
            ));
            if is_filter_item {
                let cmp_id = next_id;
                next_id += 4;
                elchs.push_str(&format!(
                    "<lf:elemcs type=\"0\" id=\"{cmp_id}\" pid=\"{grp_id}\" aid=\"0\" \
name=\"КомпоновщикНастроекПользовательскиеНастройкиЭлемент{idx}ВидСравненияЭлементаОтбора\">\
<lf:guid>fd61cb9e-92dc-4c31-950a-c5105c637e71</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{cmp_id}\"><lf:field org=\"AutoGenerated\" kind=\"InputField\" titleLocation=\"None\" horStretch=\"false\" clearEvents=\"true\">\
<lf:prop><lf:id>1</lf:id><lf:id>1</lf:id><lf:id>{idx}:e67e2953-cebe-4d97-bb93-12b17e6384f8</lf:id><lf:id>10003</lf:id></lf:prop>\
<lf:propName>КОМПОНОВЩИКНАСТРОЕК.USERSETTINGS[{idx}].COMPARISONTYPE</lf:propName>\
<lf:tdp><v8:Type xmlns:dcsset=\"{NS_DCS_SETTINGS}\">dcsset:DataCompositionComparisonType</v8:Type></lf:tdp>\
<lf:inputData openBtn=\"false\" allowInputEmptyMultipleValues=\"true\"/></lf:field></lf:elemcs>"
                ));
            }
            if has_value {
                let val_id = next_id;
                next_id += 4;
                elchs.push_str(&format!(
                    "<lf:elemcs type=\"0\" id=\"{val_id}\" pid=\"{grp_id}\" aid=\"0\" \
name=\"КомпоновщикНастроекПользовательскиеНастройкиЭлемент{idx}Значение\">\
<lf:guid>fd61cb9e-92dc-4c31-950a-c5105c637e71</lf:guid></lf:elemcs>\
<lf:elemcs type=\"3\" id=\"{val_id}\"><lf:field org=\"AutoGenerated\" kind=\"InputField\" titleLocation=\"None\" autoMaxWidth=\"false\" clearEvents=\"true\">\
<lf:prop><lf:id>1</lf:id><lf:id>1</lf:id><lf:id>{idx}:e67e2953-cebe-4d97-bb93-12b17e6384f8</lf:id><lf:id>10005</lf:id></lf:prop>\
<lf:propName>КОМПОНОВЩИКНАСТРОЕК.USERSETTINGS[{idx}].VALUE</lf:propName>\
<lf:inputData openBtn=\"false\" allowInputEmptyMultipleValues=\"true\"/></lf:field></lf:elemcs>"
                ));
            }
        }
    }

    let mut out = String::from(PROLOG);
    out.push_str("<request xmlns=\"");
    out.push_str(NS_WS);
    out.push('"');
    for (p, u) in PREFIXES {
        out.push_str(&format!(" xmlns:{p}=\"{u}\""));
    }
    out.push_str("><id>");
    escape(id, &mut out);
    out.push_str("</id><fid>");
    escape(fid, &mut out);
    out.push_str("</fid><fover>");
    escape(fover, &mut out);
    out.push_str(
        "</fover><prm xmlns:m=\"http://v8.1c.ru/8.2/managed-application/modules\" name=\"",
    );
    escape(method, &mut out);
    out.push_str("\"><m:ret xsi:nil=\"true\"/></prm>");
    if !elchs.is_empty() {
        out.push_str("<elchs>");
        out.push_str(&elchs);
        out.push_str("</elchs>");
    }
    out.push_str("<pchs/>");
    if let Some(dd) = kid(r, "dd") {
        let raw_text = std::str::from_utf8(body)
            .unwrap_or("")
            .trim_start_matches('\u{feff}');
        out.push_str(&raw_text[dd.range()]);
    }
    out.push_str("</request>");
    Ok(out)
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
    Characteristic(String),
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
    collect_list_child_fields(cfg, t, field_use, parent, level_count, sort, &mut out)?;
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

fn collect_list_child_fields(
    cfg: &Configuration,
    t: &MainTable,
    field_use: u8,
    parent: &str,
    level_count: usize,
    sort: bool,
    out: &mut String,
) -> Result<(), QueryError> {
    let mut added: Vec<(String, bool)> = Vec::new();
    let usage = field_use_kind(field_use);
    if parent.is_empty() {
        if field_use != 6 {
            let mut fields = fields_of(cfg, t)?;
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
        let root_fields = fields_of(cfg, t)?;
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
        let root_fields = fields_of(cfg, t)?;
        if let Some(resolved) = resolve_field_path(cfg, Some(t.object), &root_fields, parent)? {
            write_resolved_children(cfg, &resolved, field_use, sort, out, &mut added)?;
        }
    }
    if level_count > 1 {
        for (path, is_leaf) in added {
            if !is_leaf {
                collect_list_child_fields(cfg, t, field_use, &path, level_count - 1, sort, out)?;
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
        let Ok(kind) = attribute_kind(&c.name, ty) else {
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
            | Kind::Num { .. }
            | Kind::Bool
            | Kind::DocType(_)
            | Kind::Uuid
            | Kind::RecordType
    )
}

pub(super) fn compare_kind_of(kind: &Kind, predefined_name: bool) -> u32 {
    if predefined_name {
        return 51331;
    }
    match kind {
        Kind::DocType(_) | Kind::Uuid => 51331,
        Kind::Refs(_) | Kind::Ref(_) => 64387,
        Kind::Str(0) => 1_033_280,
        Kind::Str(_) => 1_035_519,
        Kind::Num { .. } | Kind::Date(_) | Kind::RecordType => 51391,
        Kind::Bool => 49155,
        Kind::Table | Kind::Characteristic(_) | Kind::RefOrFixedStr(..) => 1_048_575,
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
        Kind::DocType(_) => out.push_str(&format!(
            "<valueType><{v}Type{core}>{v}Type</{v}Type></valueType>"
        )),
        Kind::Uuid => out.push_str(&format!("<valueType><{v}Type{core}>UUID</{v}Type></valueType>")),
        Kind::Characteristic(c) => {
            out.push_str(&format!("<valueType><TypeSet{core} xmlns:d4p1=\"{NS_CFG}\">d4p1:"));
            escape(c, out);
            out.push_str("</TypeSet></valueType>");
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
    if usage == FieldUse::Selection && matches!(f.kind, Kind::Date(_)) {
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

fn ref_object<'a>(cfg: &'a Configuration, r: &str) -> Option<&'a MdObject> {
    let (kind, name) = r.split_once('.')?;
    let kind = match kind {
        "CatalogRef" => MdKind::Catalog,
        "EnumRef" => MdKind::Enum,
        "DocumentRef" => MdKind::Document,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

pub(super) fn quick_choice(
    cfg: &Configuration,
    r: &str,
    own: Option<&str>,
) -> Result<bool, QueryError> {
    match own.unwrap_or("Auto") {
        "Use" => Ok(true),
        "DontUse" => Ok(false),
        "Auto" => Ok(ref_object(cfg, r).is_some_and(|o| bool_of(o.prop("QuickChoice")))),
        v => Err(unobserved(format!(
            "the quick choice {v} of an available field"
        ))),
    }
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

fn attribute_kind(name: &str, t: &TypeDescription) -> Result<Kind, QueryError> {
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
    let [one] = t.types.as_slice() else {
        return Err(unobserved(format!(
            "an available field {name} of a composite type"
        )));
    };
    let ty = one.name.to_string();
    Ok(match ty.as_str() {
        "xs:string" => match t.string {
            Some(q) if !q.fixed => Kind::Str(q.length),
            _ => {
                return Err(unobserved(format!(
                    "an available field {name} of a fixed string"
                )));
            }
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
            [_, owner, "Attribute", f] if *owner == o.name => (*f).to_string(),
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
        return register_fields(cfg, t.object);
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
                if text_of(o, "CodeType").is_some_and(|t| t != "String") {
                    return Err(unobserved("an available field Code of a number"));
                }
                (
                    Kind::Str(super::dlist::num_prop(o, "CodeLength")),
                    "Код",
                    None,
                )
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
                let kind = attribute_kind(&c.name, ty)?;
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
                    links: links(o, c)?,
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

fn register_fields(cfg: &Configuration, o: &MdObject) -> Result<Vec<Field>, QueryError> {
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
            Some("Day") => out.push(std("Period", "Период", "Период", Kind::Date("Date"))),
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
        let kind = register_kind(&c.name, ty)?;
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
                let mut quick = rs.iter().map(|r| quick_choice(cfg, r, own));
                let first = quick.next().transpose()?.unwrap_or(false);
                for q in quick {
                    if q? != first {
                        return Err(unobserved(format!(
                            "an available field {} of references of different quick choices",
                            c.name
                        )));
                    }
                }
                (first, Some(folders()))
            }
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
            links: links(o, c)?,
            inputs: true,
            type_link: type_link(o, c)?,
        });
    }
    Ok(out)
}

fn register_kind(name: &str, t: &TypeDescription) -> Result<Kind, QueryError> {
    match t.types.as_slice() {
        [one] if one.set => match one.name.to_string().strip_prefix("cfg:Characteristic.") {
            Some(c) => Ok(Kind::Characteristic(format!("Characteristic.{c}"))),
            None => Err(unobserved(format!(
                "an available field {name} of the set of types {}",
                one.name
            ))),
        },
        [_] => kind_of(name, t),
        many => many
            .iter()
            .map(|r| match r.name.to_string().strip_prefix("cfg:") {
                Some(n) if !r.set && n.contains("Ref.") => Ok(n.to_string()),
                _ => Err(unobserved(format!(
                    "an available field {name} of a composite type with {}",
                    r.name
                ))),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Kind::Refs),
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

fn journal_fields(cfg: &Configuration, t: &MainTable) -> Result<Vec<Field>, QueryError> {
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
            _ => (false, None),
        };
        let mut f = field(&c.name, None, &title, kind, folders);
        f.quick = quick;
        out.push(f);
    }
    Ok(out)
}
