use std::collections::BTreeSet;

use roxmltree::{Document, Node};

use super::xml::escape;

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";

const COMMANDS: &str = include_str!("hippo/commands.txt");
const PICTURES: &str = include_str!("hippo/pictures.txt");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Bar,
    Menu,
    Search,
}

impl Place {
    fn word(self) -> &'static str {
        match self {
            Place::Bar => "bar",
            Place::Menu => "menu",
            Place::Search => "search",
        }
    }
}

fn command_elem(uuid: &str, place: Place) -> Option<&'static str> {
    COMMANDS
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| {
            let mut p = l.splitn(3, '\t');
            let (u, w, e) = (p.next()?, p.next()?, p.next()?);
            (u == uuid && w == place.word()).then_some(e)
        })
}

fn picture_manifest(url: &str) -> Option<&'static str> {
    PICTURES
        .lines()
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| l.strip_prefix(url)?.strip_prefix('\t'))
}

fn esc(s: &str) -> String {
    let mut out = String::new();
    escape(s, &mut out);
    out
}

fn lf<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name((NS_LF, name)))
}

fn lf_all<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.has_tag_name((NS_LF, name)))
}

#[derive(Debug, Clone, PartialEq)]
enum FieldType {
    String(u32),
    Number(u32),
    Date,
    Boolean,
    Ref,
}

fn field_type(item: Node) -> Result<FieldType, String> {
    let tdp = lf(item, "tdp").ok_or("a field without its type")?;
    let child = |name: &str| {
        tdp.descendants()
            .find(|n| n.tag_name().name() == name)
            .and_then(|n| n.text())
    };
    let types: Vec<&str> = tdp
        .children()
        .filter(|n| n.tag_name().name() == "Type")
        .filter_map(|n| n.text())
        .collect();
    match types.as_slice() {
        ["xs:string"] => Ok(FieldType::String(
            child("Length").and_then(|t| t.parse().ok()).unwrap_or(0),
        )),
        ["xs:decimal"] => Ok(FieldType::Number(
            child("Digits").and_then(|t| t.parse().ok()).unwrap_or(10),
        )),
        ["xs:dateTime"] if child("DateFractions") == Some("Date") => Ok(FieldType::Date),
        ["xs:boolean"] => Ok(FieldType::Boolean),
        [t] if t.starts_with("cfg:CatalogRef.") => Ok(FieldType::Ref),
        _ => Err(format!("a field of the type {}", types.join(", "))),
    }
}

fn stretches(t: &FieldType) -> bool {
    match t {
        FieldType::String(l) => *l == 0 || *l > 9,
        FieldType::Ref => true,
        _ => false,
    }
}

struct Out {
    xml: String,
    pictures: Vec<String>,
}

impl Out {
    fn item(&mut self, name: &str, parent: Option<&str>, elem: &str) {
        self.xml.push_str(&format!(
            "<hlfl:item name=\"{}\" create=\"true\">",
            esc(name)
        ));
        match parent {
            Some("") => self.xml.push_str("<hlfl:parent/>"),
            Some(p) => self
                .xml
                .push_str(&format!("<hlfl:parent>{}</hlfl:parent>", esc(p))),
            None => {}
        }
        self.xml.push_str(elem);
        self.xml.push_str("</hlfl:item>");
        let mut rest = elem;
        while let Some(i) = rest.find("<hlfl:pic ") {
            rest = &rest[i..];
            if let Some(u) = rest.find("url=\"") {
                let after = &rest[u + 5..];
                if let Some(e) = after.find('"') {
                    let url = after[..e].to_string();
                    if !self.pictures.contains(&url) {
                        self.pictures.push(url);
                    }
                }
            }
            rest = &rest[10..];
        }
    }
}

pub(crate) struct Form<'a> {
    pub titles: &'a [(String, String)],
    pub hidden: &'a BTreeSet<String>,
}

pub(crate) fn layouter(elements: &str, form: &Form) -> Result<String, String> {
    let doc = Document::parse(elements.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the items of the form: {e}"))?;
    let root = doc.root_element();
    let list_form = root
        .descendants()
        .any(|n| n.has_tag_name((NS_LF, "table")) && is_list_table(n));
    let mut o = Out {
        xml: String::new(),
        pictures: Vec::new(),
    };
    o.item(
        "",
        None,
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Form\"{}><hlfl:fg grouping=\"Vertical\"/></hlfl:elem>",
            if list_form {
                " convRepr=\"DontShow\""
            } else {
                ""
            }
        ),
    );
    let tables: Vec<Node> = root
        .children()
        .filter(|n| n.has_tag_name((NS_LF, "table")))
        .collect();
    if let Some(bar) = root
        .children()
        .find(|n| n.has_tag_name((NS_LF, "autoCommandBar")))
    {
        let name = bar.attribute("name").unwrap_or_default();
        o.item(
            name,
            Some(""),
            &format!(
                "<hlfl:elem xsi:type=\"hlfl:CommandBar\" secCB=\"false\" loc=\"FormTop\"><hlfl:e formItem=\"{}\">\
<hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                esc(name)
            ),
        );
        let mut searched = false;
        for b in bar.children().filter(|n| n.is_element()) {
            if !searched && is_right(b) {
                for t in &tables {
                    search_in_bar(&mut o, name, *t, form)?;
                }
                searched = true;
            }
            button(&mut o, b, name, Place::Bar, form)?;
        }
        if !searched {
            for t in &tables {
                search_in_bar(&mut o, name, *t, form)?;
            }
        }
    }
    let scroll = if tables.is_empty() {
        "<hlfl:elem xsi:type=\"hlfl:Panel\" verScroll=\"use\">"
    } else {
        "<hlfl:elem xsi:type=\"hlfl:Panel\">"
    };
    o.item(
        "$scrl",
        Some(""),
        &format!(
            "{scroll}<hlfl:e><hlfl:cats><hlfl:item>Main</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Any\"/>\
<hlfl:fg grouping=\"Vertical\" vAlign=\"Auto\"/></hlfl:elem>"
        ),
    );
    for n in root.children().filter(|n| n.is_element()) {
        let name = n.attribute("name").unwrap_or_default();
        if form.hidden.contains(name) {
            continue;
        }
        match n.tag_name().name() {
            "event" | "addProps" | "navigator" | "autoCommandBar" => {}
            "field" => field(&mut o, n, "$scrl", form)?,
            "table" => table(&mut o, n, form)?,
            "group" if n.attribute("kind") == Some("UsualGroup") => {
                if n.children().any(|c| {
                    c.is_element()
                        && c.attribute("name").is_some()
                        && !c.has_tag_name((NS_LF, "predefined"))
                }) {
                    return Err(format!("the layout of the usual group {name} with items"));
                }
            }
            other => return Err(format!("the layout of the item {name} ({other})")),
        }
    }
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:hlfl=\"http://v8.1c.ru/8.3/managed-application/logform/hippo\" \
xmlns:lfl=\"http://v8.1c.ru/8.2/managed-application/logform/layouter\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    if !o.pictures.is_empty() {
        out.push_str("<picmnf>");
        let head = o.pictures.len().min(9);
        let (first, rest) = o.pictures.split_at(head);
        for url in rest.iter().rev().chain(first.iter()) {
            let m = picture_manifest(url)
                .ok_or_else(|| format!("the manifest of the picture {url}"))?;
            out.push_str(m);
        }
        out.push_str("</picmnf>");
    }
    out.push_str("<hippo full=\"true\">");
    out.push_str(&o.xml);
    out.push_str("</hippo></response>");
    Ok(out)
}

fn is_list_table(n: Node) -> bool {
    lf(n, "tdp").is_some_and(|t| t.children().any(|c| c.text() == Some("dl:DynamicList")))
}

fn command_of<'a>(b: Node<'a, '_>) -> Option<&'a str> {
    lf(b, "command")?.text()?.split_once(':').map(|(_, u)| u)
}

fn is_right(b: Node) -> bool {
    b.has_tag_name((NS_LF, "button"))
        && command_of(b)
            .and_then(|u| command_elem(u, Place::Bar))
            .is_some_and(|e| e.contains(" right=\"true\""))
}

fn button(o: &mut Out, b: Node, parent: &str, place: Place, form: &Form) -> Result<(), String> {
    let name = b.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return Ok(());
    }
    match b.tag_name().name() {
        "button" => {
            let uuid = command_of(b).ok_or_else(|| format!("the layout of the button {name}"))?;
            let elem = command_elem(uuid, place)
                .ok_or_else(|| format!("the layout of the button {name} (command {uuid})"))?;
            o.item(name, Some(parent), &elem.replace("{item}", &esc(name)));
        }
        "group" => {
            let children: Vec<Node> = b
                .children()
                .filter(|c| c.has_tag_name((NS_LF, "button")) || c.has_tag_name((NS_LF, "group")))
                .collect();
            match b.attribute("kind") {
                Some("ButtonGroup") => {
                    if children.is_empty() {
                        return Ok(());
                    }
                    let sep = format!(
                        "<hlfl:elem xsi:type=\"hlfl:MenuSeparator\" auto=\"false\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                        esc(name)
                    );
                    o.item(&format!("{name}#beginSep"), Some(parent), &sep);
                    for c in children {
                        button(o, c, parent, place, form)?;
                    }
                    o.item(&format!("{name}#endSep"), Some(parent), &sep);
                }
                Some("Popup") => {
                    if children.is_empty() {
                        return Ok(());
                    }
                    let title = lf(b, "title").and_then(|t| t.text()).unwrap_or_default();
                    let pic = lf(b, "subMenuData")
                        .and_then(|d| lf(d, "pic"))
                        .and_then(|p| p.attribute("url"))
                        .ok_or_else(|| {
                            format!("the layout of the submenu {name} without a picture")
                        })?;
                    o.item(
                        name,
                        Some(parent),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"TextPicture\"><hlfl:pic url=\"{}\"/>\
<hlfl:e formItem=\"{n}\"><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(pic),
                            esc(title),
                            n = esc(name)
                        ),
                    );
                    for c in children {
                        button(o, c, name, place, form)?;
                    }
                }
                k => return Err(format!("the layout of the group {name} ({k:?})")),
            }
        }
        _ => {}
    }
    Ok(())
}

fn search_in_bar(o: &mut Out, bar: &str, t: Node, form: &Form) -> Result<(), String> {
    if t.attribute("commandBarLocation") != Some("None") {
        return Ok(());
    }
    for p in lf_all(t, "predefined") {
        let mut menu: Option<String> = None;
        for c in p.children().filter(|c| c.is_element()) {
            let name = c.attribute("name").unwrap_or_default();
            match c.tag_name().name() {
                "searchStringRepresentationRef" => o.item(
                    &format!("{bar}{name}"),
                    Some(bar),
                    &format!(
                        "<hlfl:elem xsi:type=\"hlfl:TextBox\" clearBtn=\"true\" inputHint=\"Поиск (Ctrl+F)\">\
<hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item><hlfl:item>EditInCommandBar</hlfl:item></hlfl:cats></hlfl:e>\
<hlfl:fe width=\"15\" minWidth=\"15\" maxWidth=\"25\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                        esc(name)
                    ),
                ),
                "searchControlRef" => {
                    let m = format!("{bar}{name}");
                    o.item(
                        &m,
                        Some(bar),
                        &format!(
                            "<hlfl:elem xsi:type=\"hlfl:Submenu\" repres=\"Picture\"><hlfl:pic url=\"v8res://core/_search3.zip\"/>\
<hlfl:e formItem=\"{}\"><hlfl:title>Управление поиском</hlfl:title><hlfl:cats><hlfl:item>Primary</hlfl:item>\
<hlfl:item>SearchControl</hlfl:item></hlfl:cats></hlfl:e></hlfl:elem>",
                            esc(name)
                        ),
                    );
                    menu = Some(m);
                }
                "button" | "group" => {
                    if let Some(m) = &menu {
                        button(o, c, m, Place::Search, form)?;
                    }
                }
                _ => menu = None,
            }
        }
    }
    Ok(())
}

fn title_of<'f>(form: &'f Form, name: &str) -> Result<&'f str, String> {
    form.titles
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, t)| t.as_str())
        .ok_or_else(|| format!("the title of the field {name}"))
}

fn context_menu(o: &mut Out, n: Node) {
    for p in lf_all(n, "predefined") {
        for c in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenuRef")))
        {
            let m = c.attribute("name").unwrap_or_default();
            o.item(
                m,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m)
                ),
            );
        }
    }
}

fn context_menu_name<'a>(n: Node<'a, '_>) -> Option<&'a str> {
    lf_all(n, "predefined")
        .flat_map(|p| p.children())
        .find(|c| {
            c.has_tag_name((NS_LF, "contextMenuRef")) || c.has_tag_name((NS_LF, "contextMenu"))
        })
        .and_then(|c| c.attribute("name"))
}

fn field(o: &mut Out, n: Node, parent: &str, form: &Form) -> Result<(), String> {
    let name = n.attribute("name").unwrap_or_default();
    let kind = n.attribute("kind").unwrap_or_default();
    let prop = lf(n, "propName").and_then(|p| p.text()).unwrap_or_default();
    let t = field_type(n)?;
    let title = title_of(form, name)?;
    let wraps = title.contains(' ');
    let n_esc = esc(name);
    let element = match (kind, &t) {
        ("CheckBoxField", FieldType::Boolean) => {
            "<hlfl:elem xsi:type=\"hlfl:CheckBox\">".to_string()
        }
        ("InputField", FieldType::Boolean) => {
            return Err(format!(
                "the layout of an input field of a boolean ({name})"
            ));
        }
        ("InputField", _) => {
            let attrs = match &t {
                FieldType::String(_) if prop.ends_with(".CODE") => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" warningOnEditMode=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) if prop.ends_with(".DESCRIPTION") => {
                    "choiceBtnRepresentation=\"ShowInInputField\" autoChoice=\"true\" autoMark=\"true\" quickChoice=\"true\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::String(_) => {
                    "choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\""
                }
                FieldType::Number(_) => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" quickChoice=\"true\" choice=\"Items\" \
enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Date => {
                    "choiceBtn=\"true\" choiceBtnRepresentation=\"ShowInInputField\" format=\"DLF=D\" quickChoice=\"true\" \
choice=\"Items\" enableCreateButton=\"false\" choiceHistory=\"false\" buttonsCount=\"1\""
                }
                FieldType::Ref if prop.ends_with(".PARENT") => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInDropList\" openBtn=\"true\" choice=\"Folders\" \
enableCreateButton=\"true\" choiceHistory=\"true\" buttonsCount=\"2\" mobileTextEdit=\"false\""
                }
                FieldType::Ref => {
                    "dropListBtn=\"true\" choiceBtnRepresentation=\"ShowInDropList\" openBtn=\"true\" choice=\"Items\" \
enableCreateButton=\"true\" choiceHistory=\"true\" buttonsCount=\"2\" mobileTextEdit=\"false\""
                }
                FieldType::Boolean => "",
            };
            format!("<hlfl:elem xsi:type=\"hlfl:TextBox\" {attrs}>")
        }
        _ => return Err(format!("the layout of a field {kind} ({name})")),
    };
    let stretch = stretches(&t);
    let group_fe = if stretch || wraps {
        "<hlfl:fe stretch=\"Hor\"/>"
    } else {
        ""
    };
    o.item(
        &format!("{name}#richGroup"),
        Some(parent),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\" titlePlcm=\"Auto\"><hlfl:e formItem=\"{n_esc}\"/>{group_fe}</hlfl:elem>"
        ),
    );
    let title_cats = if wraps {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item><hlfl:item>WidthDependedHeight</hlfl:item>\
<hlfl:item>HorStretchPriority</hlfl:item><hlfl:item>ContentStretchableMode</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe stretch=\"Hor\"/>"
    } else {
        "<hlfl:item>Title</hlfl:item><hlfl:item>AlignedTitle</hlfl:item></hlfl:cats></hlfl:e>"
    };
    o.item(
        &format!("{name}#title"),
        Some(&format!("{name}#richGroup")),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Label\"><hlfl:e formItem=\"{n_esc}\"><hlfl:title>{}</hlfl:title><hlfl:cats>{title_cats}</hlfl:elem>",
            esc(title)
        ),
    );
    let skip = if prop.ends_with(".CODE") {
        " skip=\"true\""
    } else {
        ""
    };
    let fe = match &t {
        FieldType::Boolean => String::new(),
        _ => {
            let width = match &t {
                FieldType::String(0) | FieldType::Ref => 15,
                FieldType::String(l) => (*l).min(40),
                FieldType::Number(d) => (*d).min(40),
                FieldType::Date => 9,
                FieldType::Boolean => 0,
            };
            format!(
                "<hlfl:fe width=\"{width}\" minWidth=\"6\" maxWidth=\"40\" height=\"1\" minHeight=\"1\"{}/>",
                if stretch { " stretch=\"Hor\"" } else { "" }
            )
        }
    };
    let cm = context_menu_name(n).ok_or_else(|| format!("the context menu of the field {name}"))?;
    o.item(
        name,
        Some(&format!("{name}#richGroup")),
        &format!(
            "{element}<hlfl:e formItem=\"{n_esc}\"{skip}><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e>{fe}<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(cm)
        ),
    );
    context_menu(o, n);
    Ok(())
}

fn table(o: &mut Out, t: Node, form: &Form) -> Result<(), String> {
    let name = t.attribute("name").unwrap_or_default();
    if !is_list_table(t) {
        return Err(format!(
            "the layout of the table {name} (not of a dynamic list)"
        ));
    }
    if t.attribute("commandBarLocation") != Some("None") {
        return Err(format!(
            "the layout of the table {name} with a command bar of its own"
        ));
    }
    let n_esc = esc(name);
    let rich = format!("{name}#richGroup");
    let group = format!("{name}#group");
    o.item(
        &rich,
        Some("$scrl"),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{n_esc}\"/></hlfl:elem>"
        ),
    );
    o.item(
        &group,
        Some(&rich),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:LogGroup\" horStretch=\"true\" role=\"TableGroupRole\"><hlfl:e formItem=\"{n_esc}\"/>\
<hlfl:fg grouping=\"Vertical\" verticalSpacing=\"None\" align=\"None\"/></hlfl:elem>"
        ),
    );
    for p in lf_all(t, "predefined") {
        for c in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "viewStatusRepresentationRef")))
        {
            let v = c.attribute("name").unwrap_or_default();
            let v_rich = format!("{v}#richGroup");
            o.item(
                &v_rich,
                Some(&group),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:RichElement\"><hlfl:e formItem=\"{}\"/><hlfl:fe stretch=\"Hor\"/></hlfl:elem>",
                    esc(v)
                ),
            );
            o.item(
                v,
                Some(&v_rich),
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ViewStatus\"><hlfl:e formItem=\"{}\"><hlfl:cats><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:fe width=\"30\" minWidth=\"1\" height=\"1\" stretch=\"Hor\"/></hlfl:elem>",
                    esc(v)
                ),
            );
        }
    }
    let menu =
        context_menu_name(t).ok_or_else(|| format!("the context menu of the table {name}"))?;
    let mut attrs = String::from(" fixedLeft=\"4294967295\" fixedRight=\"4294967295\"");
    if let Some(v) = t.attribute("initTreeView") {
        attrs.push_str(&format!(" initTreeView=\"{}\"", esc(v)));
    }
    if t.attribute("startDrag") == Some("true") {
        attrs.push_str(" startDrag=\"true\"");
    }
    if t.attribute("drag") == Some("true") {
        attrs.push_str(" drag=\"true\"");
    }
    if lf(t, "rowsPicProp").is_some() {
        attrs.push_str(" filledRowsPictureProperty=\"true\"");
    }
    if t.attribute("repres").is_none() {
        attrs.push_str(" repres=\"HierarchicalList\"");
    }
    let choice = t.attribute("choiceMode") == Some("true");
    if choice {
        attrs.push_str(" choiceMode=\"true\"");
    }
    let width = if choice { 40 } else { 88 };
    let def = if t.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    o.item(
        name,
        Some(&group),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:Table\"{attrs}><hlfl:e formItem=\"{n_esc}\"{def}><hlfl:cats><hlfl:item>ShowData</hlfl:item>\
<hlfl:item>Primary</hlfl:item></hlfl:cats></hlfl:e><hlfl:fe width=\"{width}\" height=\"16\" stretch=\"Any\"/>\
<hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(menu)
        ),
    );
    for c in lf_all(t, "field") {
        column(o, c, name, form)?;
    }
    for p in lf_all(t, "predefined") {
        for m in p
            .children()
            .filter(|c| c.has_tag_name((NS_LF, "contextMenu")))
        {
            let m_name = m.attribute("name").unwrap_or_default();
            o.item(
                m_name,
                None,
                &format!(
                    "<hlfl:elem xsi:type=\"hlfl:ContextMenu\"><hlfl:e formItem=\"{}\"/></hlfl:elem>",
                    esc(m_name)
                ),
            );
            for b in m.children().filter(|n| n.is_element()) {
                button(o, b, m_name, Place::Menu, form)?;
            }
        }
    }
    Ok(())
}

fn column(o: &mut Out, c: Node, table: &str, form: &Form) -> Result<(), String> {
    let name = c.attribute("name").unwrap_or_default();
    if form.hidden.contains(name) {
        return Ok(());
    }
    let t = field_type(c)?;
    let title = title_of(form, name)?;
    let stretch = if stretches(&t) {
        " stretch=\"Hor\""
    } else {
        ""
    };
    let size = match &t {
        FieldType::String(0) | FieldType::Ref => {
            format!("{stretch} width=\"15\" height=\"1\" displayImportance=\"Auto\"")
        }
        FieldType::String(l) => format!(
            "{stretch} width=\"{}\" height=\"1\" displayImportance=\"Auto\" defaultHeaderFooterWidth=\"{}\"",
            (*l).min(40),
            (*l).min(20)
        ),
        FieldType::Number(d) => format!(
            " width=\"{}\" height=\"1\" displayImportance=\"Auto\" defaultHeaderFooterWidth=\"{}\"",
            (*d).min(40),
            (*d).min(10)
        ),
        FieldType::Date => {
            " format=\"DLF=D\" width=\"9\" height=\"1\" displayImportance=\"Auto\"".to_string()
        }
        FieldType::Boolean => " height=\"1\" displayImportance=\"Auto\"".to_string(),
    };
    let mode = if t == FieldType::Boolean {
        "Check"
    } else {
        "Text"
    };
    let def = if c.attribute("defItem") == Some("true") {
        " def=\"true\""
    } else {
        ""
    };
    let cm =
        context_menu_name(c).ok_or_else(|| format!("the context menu of the column {name}"))?;
    o.item(
        name,
        Some(table),
        &format!(
            "<hlfl:elem xsi:type=\"hlfl:TableColumn\" mode=\"{mode}\"{size} autoWidthInTable=\"None\"><hlfl:e formItem=\"{}\" \
readOnly=\"true\"{def}><hlfl:title>{}</hlfl:title><hlfl:cats><hlfl:item>ShowData</hlfl:item><hlfl:item>Primary</hlfl:item>\
</hlfl:cats></hlfl:e><hlfl:ewcm><hlfl:cm>{}</hlfl:cm></hlfl:ewcm></hlfl:elem>",
            esc(name),
            esc(title),
            esc(cm)
        ),
    );
    context_menu(o, c);
    Ok(())
}
