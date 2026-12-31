use super::xml::escape;

pub(crate) mod variant;

const GROUP: &str = "2883b55c-ecd7-431a-9da5-46fb5127d8ee";
const FIELD: &str = "fd61cb9e-92dc-4c31-950a-c5105c637e71";
const TABLE: &str = "ac6acc42-89af-4e17-aa9a-6ccb93387a95";
const BUTTON: &str = "b7adf1e3-d997-4e79-b49c-e190276230ad";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    A,
    B,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct At(pub(crate) Phase, pub(crate) u16);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Parent {
    Root,
    Item(At),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Ty {
    Count,
    Boolean,
    Picture,
    Text,
    DateTime,
    Any,
    Unset,
    Set(&'static str),
    Core(&'static str),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Data {
    pub(crate) ids: &'static [&'static str],
    pub(crate) name: &'static str,
    pub(crate) ty: Ty,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Page {
        title: &'static str,
        pic: &'static str,
        grouping: &'static str,
        hor_stretch: bool,
        ver_stretch: bool,
        count: Option<Data>,
        own_name: Option<&'static str>,
    },
    Usual {
        grouping: &'static str,
        titled: bool,
    },
    CommandBar,
    ColumnGroup {
        title: &'static str,
        grouping: Option<&'static str>,
    },
    ButtonGroup {
        title: &'static str,
        compact: bool,
    },
    Unfilled,
    Gap,
    Table(Table),
    Field(Field),
    Button {
        table: At,
        command: &'static str,
        main: bool,
        location: Option<&'static str>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Table {
    pub(crate) repres: &'static str,
    pub(crate) fields: bool,
    pub(crate) width: Option<u16>,
    pub(crate) init_tree: Option<&'static str>,
    pub(crate) row_selection: Option<&'static str>,
    pub(crate) data: Data,
    pub(crate) title: &'static [&'static str],
    pub(crate) props: &'static [TableProp],
    pub(crate) empty_again: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TableProp {
    UseRestrictions,
    ViewMode(&'static str),
    Flag4(bool),
    Search,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Field {
    pub(crate) kind: &'static str,
    pub(crate) title_location: Option<&'static str>,
    pub(crate) titled: bool,
    pub(crate) no_max_width: bool,
    pub(crate) no_open: bool,
    pub(crate) no_header: bool,
    pub(crate) edit: Option<&'static str>,
    pub(crate) data: Data,
    pub(crate) width: Option<u32>,
    pub(crate) hor_stretch: Option<bool>,
    pub(crate) choice: Choice,
    pub(crate) auto_mark: bool,
    pub(crate) empty_multiple: bool,
    pub(crate) cell_hyper: Option<&'static str>,
    pub(crate) header: Option<&'static str>,
    pub(crate) hidden: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Choice {
    None,
    Of(&'static str),
    OfItem,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct Node {
    pub(crate) at: At,
    pub(crate) parent: Parent,
    pub(crate) name: String,
    pub(crate) kind: Kind,
}

pub(crate) trait Ids {
    fn id(&self, at: At) -> String;
    fn root(&self) -> String;
    fn prefix(&self) -> &str;
    fn data_ids(&self) -> &[String];
    fn data_name(&self) -> &str;
    fn root_name(&self) -> &str {
        ""
    }
    fn item_title(&self) -> &str {
        ""
    }
    fn item_choice(&self) -> &str {
        ""
    }
    fn untitled(&self) -> bool {
        false
    }
    fn usual_written(&self) -> bool {
        true
    }
}

fn class(k: &Kind) -> Option<&'static str> {
    match k {
        Kind::Page { .. }
        | Kind::Usual { .. }
        | Kind::CommandBar
        | Kind::ColumnGroup { .. }
        | Kind::ButtonGroup { .. } => Some(GROUP),
        Kind::Unfilled | Kind::Gap => None,
        Kind::Table(_) => Some(TABLE),
        Kind::Field(_) => Some(FIELD),
        Kind::Button { .. } => Some(BUTTON),
    }
}

fn tdp(t: Ty) -> String {
    match t {
        Ty::Count => "<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>2</v8:Digits>\
<v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Nonnegative</v8:AllowedSign></v8:NumberQualifiers></lf:tdp>"
            .to_string(),
        Ty::Boolean => "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string(),
        Ty::Picture => "<lf:tdp><v8:Type>v8ui:Picture</v8:Type></lf:tdp>".to_string(),
        Ty::Text => "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>"
            .to_string(),
        Ty::DateTime => "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime\
</v8:DateFractions></v8:DateQualifiers></lf:tdp>"
            .to_string(),
        Ty::Any | Ty::Unset => String::new(),
        Ty::Set(n) => format!(
            "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:{n}</v8:Type></lf:tdp>"
        ),
        Ty::Core(n) => format!(
            "<lf:tdp><v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:{n}</v8:Type></lf:tdp>"
        ),
    }
}

fn prop(ids: &dyn Ids, d: &Data) -> String {
    let mut out = String::from("<lf:prop>");
    for i in ids
        .data_ids()
        .iter()
        .map(String::as_str)
        .chain(d.ids.iter().copied())
    {
        out.push_str(&format!("<lf:id>{i}</lf:id>"));
    }
    out.push_str("</lf:prop>");
    out
}

fn prop_name(ids: &dyn Ids, d: &Data) -> String {
    let mut out = String::from("<lf:propName>");
    escape(ids.data_name(), &mut out);
    if !d.name.is_empty() {
        if !d.name.starts_with('[') {
            out.push('.');
        }
        escape(d.name, &mut out);
    }
    out.push_str("</lf:propName>");
    out
}

fn elemcs(out: &mut String, id: &str, body: &str) {
    out.push_str(&format!(
        "<lf:elemcs type=\"3\" id=\"{id}\">{body}</lf:elemcs>"
    ));
}

fn data_tag(kind: &str) -> &'static str {
    match kind {
        "CheckBoxField" => "checkData",
        "PictureField" => "imageData",
        _ => "inputData",
    }
}

fn tx(key: &str) -> &str {
    super::hippo::platform_text(key).unwrap_or(key)
}

fn tx_of<'a>(ids: &'a dyn Ids, key: &'a str) -> &'a str {
    if key.is_empty() {
        ids.item_title()
    } else {
        tx(key)
    }
}

fn title(t: &str) -> String {
    let mut out = String::from("<lf:title>");
    escape(t, &mut out);
    out.push_str("</lf:title>");
    out
}

fn item_title(ids: &dyn Ids) -> String {
    if ids.untitled() {
        String::new()
    } else {
        title(ids.item_title())
    }
}

pub(crate) fn write_created(out: &mut String, ids: &dyn Ids, nodes: &[Node]) {
    for n in nodes {
        let id = ids.id(n.at);
        if let Some(c) = class(&n.kind) {
            let pid = match n.parent {
                Parent::Root => ids.root(),
                Parent::Item(p) => ids.id(p),
            };
            let mut name = String::new();
            match n.kind {
                Kind::Page {
                    own_name: Some(own),
                    ..
                } => escape(&format!("{}{own}", ids.root_name()), &mut name),
                _ => escape(&format!("{}{}", ids.prefix(), n.name), &mut name),
            }
            out.push_str(&format!(
                "<lf:elemcs type=\"0\" id=\"{id}\" pid=\"{pid}\" aid=\"0\" name=\"{name}\"><lf:guid>{c}</lf:guid></lf:elemcs>"
            ));
        }
        write_description(out, ids, &id, n);
    }
}

fn write_description(out: &mut String, ids: &dyn Ids, id: &str, n: &Node) {
    match n.kind {
        Kind::Page {
            title: t,
            pic,
            grouping,
            hor_stretch,
            ver_stretch,
            count,
            ..
        } => {
            let stretch = format!(
                "{} verStretch=\"{ver_stretch}\"",
                if hor_stretch {
                    " horStretch=\"true\""
                } else {
                    ""
                }
            );
            let data = count
                .map(|d| format!("{}{}{}", prop(ids, &d), prop_name(ids, &d), tdp(d.ty)))
                .unwrap_or_default();
            elemcs(
                out,
                id,
                &format!(
                    "<lf:group org=\"AutoGenerated\" kind=\"Page\"{stretch}>{}<lf:pageData grouping=\"{grouping}\">\
<lf:pic url=\"{pic}\"/>{data}</lf:pageData></lf:group>",
                    title(tx_of(ids, t))
                ),
            );
            elemcs(
                out,
                id,
                &format!("<lf:group><lf:pageData><lf:pic url=\"{pic}\"/></lf:pageData></lf:group>"),
            );
            if let Some(d) = count {
                elemcs(
                    out,
                    id,
                    &format!(
                        "<lf:group><lf:pageData>{}</lf:pageData></lf:group>",
                        prop(ids, &d)
                    ),
                );
            }
        }
        Kind::Usual { grouping, titled } => {
            let bhv = if ids.usual_written() {
                " bhv=\"Usual\""
            } else {
                ""
            };
            let (stretch, t) = if titled {
                (String::new(), item_title(ids))
            } else {
                (
                    " horStretch=\"true\" verStretch=\"true\"".to_string(),
                    String::new(),
                )
            };
            elemcs(
                out,
                id,
                &format!(
                    "<lf:group org=\"AutoGenerated\" kind=\"UsualGroup\"{stretch}>{t}<lf:usualData repres=\"None\"{bhv} \
showTitle=\"false\" grouping=\"{grouping}\"/></lf:group>"
                ),
            );
        }
        Kind::CommandBar => elemcs(
            out,
            id,
            "<lf:group org=\"AutoGenerated\" kind=\"CommandBar\"/>",
        ),
        Kind::ColumnGroup { title: t, grouping } => {
            let g = grouping
                .map(|g| format!("<lf:columnsData grouping=\"{g}\"/>"))
                .unwrap_or_default();
            elemcs(
                out,
                id,
                &format!(
                    "<lf:group org=\"AutoGenerated\" kind=\"ColumnGroup\">{}{g}</lf:group>",
                    title(tx(t))
                ),
            );
        }
        Kind::ButtonGroup { title: t, compact } => {
            let c = if compact {
                "<lf:buttonsData><lf:repres>Compact</lf:repres></lf:buttonsData>"
            } else {
                ""
            };
            elemcs(
                out,
                id,
                &format!(
                    "<lf:group org=\"AutoGenerated\" kind=\"ButtonGroup\">{}{c}</lf:group>",
                    title(tx(t))
                ),
            );
            if compact {
                elemcs(out, id, &format!("<lf:group>{c}</lf:group>"));
            }
        }
        Kind::Gap => {}
        Kind::Unfilled => elemcs(
            out,
            id,
            "<lf:group><lf:autoMenuData fillStd=\"false\"/></lf:group>",
        ),
        Kind::Table(t) => write_table(out, ids, id, &t),
        Kind::Field(f) => write_field(out, ids, id, &f),
        Kind::Button {
            table,
            command,
            main,
            location,
        } => {
            let plcm = if main { " plcm=\"mainCmdsLeft\"" } else { "" };
            let loc = location
                .map(|l| format!(" locationInCommandBar=\"{l}\""))
                .unwrap_or_default();
            elemcs(
                out,
                id,
                &format!(
                    "<lf:button org=\"AutoGenerated\" kind=\"CommandBarButton\"{plcm}{loc}><lf:command>{}:{command}</lf:command>\
<lf:commandParam xsi:nil=\"true\"/></lf:button>",
                    ids.id(table)
                ),
            );
            if main && location.is_some() {
                elemcs(out, id, &format!("<lf:button{loc}/>"));
            }
        }
    }
}

fn write_table(out: &mut String, ids: &dyn Ids, id: &str, t: &Table) {
    let d = &t.data;
    let width = t
        .width
        .map(|w| format!(" width=\"{w}\""))
        .unwrap_or_default();
    let tree = t
        .init_tree
        .map(|v| format!(" initTreeView=\"{v}\""))
        .unwrap_or_default();
    let rows = t
        .row_selection
        .map(|v| format!(" rowSelection=\"{v}\""))
        .unwrap_or_default();
    let head = if t.fields {
        format!(
            "<lf:table org=\"AutoGenerated\" repres=\"{}\" commandBarLocation=\"None\" autoFill=\"true\"{width} rowsCount=\"15\" \
choiceMode=\"true\" showHorLinesBWA=\"false\" showVerLinesBWA=\"false\" startDrag=\"true\" drag=\"true\" clearEvents=\"true\" \
showCommandBar=\"false\">",
            t.repres
        )
    } else {
        format!(
            "<lf:table org=\"AutoGenerated\" repres=\"{}\" autoFill=\"true\"{width}{tree}{rows} startDrag=\"true\" drag=\"true\" \
clearEvents=\"true\">",
            t.repres
        )
    };
    elemcs(
        out,
        id,
        &format!(
            "{head}{}{}{}{}</lf:table>",
            prop(ids, d),
            prop_name(ids, d),
            tdp(d.ty),
            title(
                &t.title
                    .iter()
                    .map(|k| tx_of(ids, k))
                    .collect::<Vec<_>>()
                    .join(". ")
            )
        ),
    );
    for p in t.props {
        let (n, v) = match p {
            TableProp::UseRestrictions => (
                0,
                "<lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xsi:type=\"dcsset:AvailableFieldUseRestrictions\"/>"
                    .to_string(),
            ),
            TableProp::ViewMode(m) => (
                3,
                format!(
                    "<lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xsi:type=\"dcsset:DataCompositionSettingsViewMode\">{m}</lf:val>"
                ),
            ),
            TableProp::Flag4(f) => (4, format!("<lf:val xsi:type=\"xs:boolean\">{f}</lf:val>")),
            TableProp::Search => (19, "<lf:val xsi:type=\"xs:string\"/>".to_string()),
        };
        elemcs(
            out,
            id,
            &format!(
                "<lf:table><lf:addProps><lf:prop><lf:id>{n}</lf:id>{v}</lf:prop></lf:addProps></lf:table>"
            ),
        );
    }
    let mut again: Vec<String> = Vec::new();
    if t.fields {
        again.extend(t.width.map(|w| format!(" width=\"{w}\"")));
        again.push(" rowsCount=\"15\"".into());
        again.push(format!(" repres=\"{}\"", t.repres));
        for a in [
            " choiceMode=\"true\"",
            " showHorLinesBWA=\"false\"",
            " showVerLinesBWA=\"false\"",
            " startDrag=\"true\"",
            " drag=\"true\"",
            " autoFill=\"true\"",
            " commandBarLocation=\"None\"",
        ] {
            again.push(a.into());
        }
    } else {
        again.extend(t.width.map(|w| format!(" width=\"{w}\"")));
        again.push(format!(" repres=\"{}\"", t.repres));
        if !tree.is_empty() {
            again.push(tree.clone());
        }
        if !rows.is_empty() {
            again.push(rows.clone());
        }
        again.push(" startDrag=\"true\"".into());
        again.push(" drag=\"true\"".into());
        again.push(" autoFill=\"true\"".into());
        if t.empty_again {
            again.push(String::new());
        }
    }
    for a in again {
        elemcs(out, id, &format!("<lf:table{a}/>"));
    }
}

fn write_field(out: &mut String, ids: &dyn Ids, id: &str, f: &Field) {
    let d = &f.data;
    let mut head = format!("<lf:field org=\"AutoGenerated\" kind=\"{}\"", f.kind);
    if f.hidden {
        head.push_str(" userVisible=\"false\"");
    }
    if let Some(l) = f.title_location {
        head.push_str(&format!(" titleLocation=\"{l}\""));
    }
    if f.no_header {
        head.push_str(" showInHeader=\"false\" showInFooter=\"false\"");
    }
    if let Some(v) = f.cell_hyper {
        head.push_str(&format!(
            " cellHyper=\"true\" cellHyperlinkRepresentation=\"Show\" cellHyperlinkDisplayVariant=\"{v}\""
        ));
    }
    if let Some(e) = f.edit {
        head.push_str(&format!(" columnEditMode=\"{e}\""));
    }
    head.push_str(" clearEvents=\"true\">");
    let tag = data_tag(f.kind);
    let data = if tag == "checkData" {
        "<lf:checkData/>".to_string()
    } else {
        let mut a = String::new();
        if let Some(w) = f.width {
            a.push_str(&format!(" width=\"{w}\""));
        }
        if f.no_max_width {
            a.push_str(" autoMaxWidth=\"false\"");
        }
        if let Some(h) = f.hor_stretch {
            a.push_str(&format!(" horStretch=\"{h}\""));
        }
        if f.no_open {
            a.push_str(" openBtn=\"false\"");
        }
        let choice = match f.choice {
            Choice::None => None,
            Choice::Of(c) => Some(c),
            Choice::OfItem => (!ids.untitled()).then(|| ids.item_choice()),
        };
        if let Some(c) = choice {
            a.push_str(" choice=\"");
            escape(c, &mut a);
            a.push('"');
        }
        if f.auto_mark {
            a.push_str(" autoMark=\"true\"");
        }
        if f.empty_multiple {
            a.push_str(" allowInputEmptyMultipleValues=\"true\"");
        }
        format!("<lf:{tag}{a} clearEvents=\"true\"/>")
    };
    elemcs(
        out,
        id,
        &format!(
            "{head}{}{}{}{}{data}</lf:field>",
            prop(ids, d),
            prop_name(ids, d),
            tdp(d.ty),
            if f.titled {
                item_title(ids)
            } else {
                String::new()
            }
        ),
    );
}

pub(crate) fn write_controls(out: &mut String, ids: &dyn Ids, nodes: &[Node]) {
    for n in tree_order(nodes) {
        if let Kind::Table(t) = n.kind {
            let name = match t.data.ty {
                Ty::Set("SettingStructure") => "SettingSelectedStructure",
                Ty::Set("Selection") => "SelectedFields",
                Ty::Set(n) => n,
                _ => continue,
            };
            out.push_str(&format!(
                "<t id=\"{}\"><ccn>dataComposition{name}</ccn></t>",
                ids.id(n.at)
            ));
        }
    }
}

pub(crate) fn span(nodes: &[Node], phase: Phase) -> u16 {
    nodes
        .iter()
        .filter(|n| n.at.0 == phase && !matches!(n.kind, Kind::Unfilled))
        .map(|n| {
            n.at.1
                + match n.kind {
                    Kind::Table(_) => 21,
                    Kind::Field(_) => 4,
                    Kind::ButtonGroup { .. }
                        if !nodes.iter().any(|c| c.parent == Parent::Item(n.at)) =>
                    {
                        4
                    }
                    _ => 2,
                }
        })
        .max()
        .unwrap_or(0)
}

pub(crate) fn write_elements(out: &mut String, ids: &dyn Ids, nodes: &[Node]) {
    for n in nodes.iter().filter(|n| n.parent == Parent::Root) {
        write_element(out, ids, nodes, n);
    }
}

fn name_of(ids: &dyn Ids, n: &Node) -> String {
    match n.kind {
        Kind::Page {
            own_name: Some(own),
            ..
        } => format!("{}{own}", ids.root_name()),
        _ => format!("{}{}", ids.prefix(), n.name),
    }
}

fn reference(out: &mut String, tag: &str, id: impl std::fmt::Display, name: &str) {
    let mut n = String::new();
    escape(name, &mut n);
    out.push_str(&format!(
        "<lf:predefined><lf:{tag} id=\"{id}\" name=\"{n}\"/></lf:predefined>"
    ));
}

fn write_element(out: &mut String, ids: &dyn Ids, nodes: &[Node], n: &Node) {
    if matches!(n.kind, Kind::Unfilled | Kind::Gap) {
        return;
    }
    let id: u64 = ids.id(n.at).parse().unwrap_or_default();
    let name = name_of(ids, n);
    let mut d = String::new();
    write_description(&mut d, ids, &id.to_string(), n);
    let body = d
        .strip_prefix(&format!("<lf:elemcs type=\"3\" id=\"{id}\">"))
        .and_then(|b| b.find("</lf:elemcs>").map(|e| &b[..e]))
        .unwrap_or_default()
        .to_string();
    let mut body = body;
    for empty in [
        "<lf:inputData clearEvents=\"true\"/>",
        "<lf:imageData clearEvents=\"true\"/>",
        "<lf:checkData/>",
    ] {
        body = body.replace(empty, "");
    }
    let tag_end = body.find([' ', '>', '/']).unwrap_or(0);
    let tag = body[1..tag_end].to_string();
    let mut escaped = String::new();
    escape(&name, &mut escaped);
    let open_end = body.find('>').unwrap_or(0);
    let self_closing = body[..open_end].ends_with('/');
    let head = if self_closing {
        &body[..open_end - 1]
    } else {
        &body[..open_end]
    };
    let head = format!(
        "{} id=\"{id}\" name=\"{escaped}\"{}>",
        &head[..tag_end],
        &head[tag_end..]
    );
    let close = format!("</{tag}>");
    let inner = if self_closing {
        String::new()
    } else {
        body[open_end + 1..body.len() - close.len()].to_string()
    };
    let at = [
        "<lf:inputData",
        "<lf:checkData",
        "<lf:imageData",
        "<lf:usualData",
        "<lf:columnsData",
        "<lf:pageData",
        "<lf:buttonsData",
    ]
    .iter()
    .filter_map(|t| inner.find(t))
    .min()
    .unwrap_or(inner.len());
    let mut refs = String::new();
    match n.kind {
        Kind::Field(_) => {
            reference(
                &mut refs,
                "contextMenuRef",
                id + 1,
                &format!("{name}КонтекстноеМеню"),
            );
            reference(
                &mut refs,
                "extTooltipRef",
                id + 2,
                &format!("{name}РасширеннаяПодсказка"),
            );
        }
        Kind::Table(_) => {}
        _ => reference(
            &mut refs,
            "extTooltipRef",
            id + 1,
            &format!("{name}РасширеннаяПодсказка"),
        ),
    }
    out.push_str(&head);
    out.push_str(&inner[..at]);
    out.push_str(&refs);
    out.push_str(&inner[at..]);
    let children: Vec<&Node> = nodes
        .iter()
        .filter(|c| c.parent == Parent::Item(n.at))
        .collect();
    for c in &children {
        write_element(out, ids, nodes, c);
    }
    if let Kind::Table(_) = n.kind {
        let of = |o: u16| At(n.at.0, n.at.1 + o);
        let inside = |out: &mut String, o: u16| {
            for c in nodes.iter().filter(|c| c.parent == Parent::Item(of(o))) {
                write_element(out, ids, nodes, c);
            }
        };
        out.push_str(&format!(
            "<lf:predefined><lf:contextMenu id=\"{}\" name=\"{escaped}КонтекстноеМеню\" kind=\"ContextMenu\">",
            id + 1
        ));
        inside(out, 1);
        out.push_str("</lf:contextMenu></lf:predefined>");
        let unfilled = nodes
            .iter()
            .any(|c| c.at == of(2) && matches!(c.kind, Kind::Unfilled));
        out.push_str(&format!(
            "<lf:predefined><lf:autoCommandBar id=\"{}\" name=\"{escaped}КоманднаяПанель\" kind=\"AutoCommandBar\">",
            id + 2
        ));
        if unfilled {
            out.push_str("<lf:autoMenuData fillStd=\"false\"/>");
        }
        inside(out, 2);
        out.push_str("</lf:autoCommandBar></lf:predefined>");
        reference(
            out,
            "extTooltipRef",
            id + 3,
            &format!("{name}РасширеннаяПодсказка"),
        );
        for (o, tag, part) in [
            (4u64, "searchStringRepresentationRef", "СтрокаПоиска"),
            (7, "viewStatusRepresentationRef", "СостояниеПросмотра"),
            (10, "searchControlRef", "УправлениеПоиском"),
        ] {
            out.push_str(&format!(
                "<lf:predefined><lf:{tag} id=\"{}\" name=\"{escaped}{part}\"/>",
                id + o
            ));
            if o == 10 {
                inside(out, 10);
            }
            reference(
                out,
                "contextMenuRef",
                id + o + 1,
                &format!("{name}{part}КонтекстноеМеню"),
            );
            reference(
                out,
                "extTooltipRef",
                id + o + 2,
                &format!("{name}{part}РасширеннаяПодсказка"),
            );
            out.push_str("</lf:predefined>");
        }
    }
    out.push_str(&close);
}

const HEADERS: &[(&str, &str)] = &[
    ("ОтборИспользование", "dcsui:IDS_COLUMN_USE_DESC"),
    (
        "ОтборКартинкаЛевогоЗначения",
        "dcscore:IDS_COLUMN_LEFT_VALUE_PICTURE_DESC",
    ),
    (
        "ОтборЛевоеЗначение",
        "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FIELD",
    ),
    ("ОтборВидСравнения", "dcscore:IDS_COLUMN_COMPARE_KINDS_DESC"),
    (
        "ОтборКартинкаПравогоЗначения",
        "dcscore:IDS_COLUMN_RIGHT_VALUE_PICTURE_DESC",
    ),
    ("ОтборПравоеЗначение", "dcscore:IDS_COLUMN_RIGHT_VALUE_DESC"),
    ("ОтборДата", "dcscore:IDS_COLUMN_VALUE_DATE_DESC"),
    ("ОтборТипГруппы", "dcscore:IDS_COLUMN_GROUP_TYPE_DESC"),
    ("ОтборПрименение", "dcscore:IDS_COLUMN_APPLICATION_DESC"),
    ("ОтборРежимОтображения", "dcscore:IDS_COLUMN_VIEW_MODE_DESC"),
    ("ОтборПредставление", "dcscore:IDS_COLUMN_PRESENTATION_DESC"),
    (
        "УсловноеОформлениеИспользование",
        "dcsui:IDS_COLUMN_USE_DESC",
    ),
    (
        "УсловноеОформлениеОформление",
        "dcscore:IDS_COLUMN_CONDITIONALAPPEARANCE_APPEARANCE_DESC",
    ),
    (
        "УсловноеОформлениеОтбор",
        "dcscore:IDS_COLUMN_CONDITIONALAPPEARANCE_CONDITION_DESC",
    ),
    (
        "УсловноеОформлениеПоля",
        "dcscore:IDS_COLUMN_CONDITIONALAPPEARANCE_FIELDS_DESC",
    ),
    (
        "УсловноеОформлениеПредставление",
        "dcscore:IDS_COLUMN_PRESENTATION_DESC",
    ),
    (
        "УсловноеОформлениеОбластьИспользования",
        "dcscore:IDS_COLUMN_USEAREA_DESC",
    ),
    ("ВыборИспользование", "dcsui:IDS_COLUMN_USE_DESC"),
    ("ВыборКартинкаПоля", "dcscore:IDS_COLUMN_FIELD_PICTURE_DESC"),
    (
        "ВыборПоле",
        "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FIELD",
    ),
    (
        "ВыборКартинкаЗаголовка",
        "dcscore:IDS_COLUMN_GROUP_TITLE_PICTURE_DESC",
    ),
    ("ВыборЗаголовок", "dcscore:IDS_COLUMN_TITLE_DESC"),
    ("ВыборРасположение", "dcscore:IDS_COLUMN_PLACEMENT_DESC"),
    ("СтруктураИспользование", "dcsui:IDS_COLUMN_USE_DESC"),
    (
        "СтруктураПоляГруппировки",
        "mngbase:IDS_REPORT_SETTINGS_FORM_PAGE_HEADER_GROUP_FIELDS",
    ),
    ("ГруппировкаИспользование", "dcsui:IDS_COLUMN_USE_DESC"),
    (
        "ГруппировкаПоляГруппировки",
        "dcscore:IDS_COLUMN_GROUP_FIELDS",
    ),
];

pub(crate) fn titles_of(ids: &dyn Ids, nodes: &[Node]) -> Vec<(String, String)> {
    nodes
        .iter()
        .filter_map(|n| match n.kind {
            Kind::Field(f) => f
                .header
                .or_else(|| HEADERS.iter().find(|(h, _)| *h == n.name).map(|(_, k)| *k))
                .map(|k| (name_of(ids, n), tx(k).to_string())),
            _ => None,
        })
        .collect()
}

fn tree_order(nodes: &[Node]) -> Vec<&Node> {
    fn walk<'n>(nodes: &'n [Node], parent: Parent, out: &mut Vec<&'n Node>) {
        for n in nodes.iter().filter(|n| n.parent == parent) {
            out.push(n);
            walk(nodes, Parent::Item(n.at), out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, Parent::Root, &mut out);
    out
}

pub(crate) fn write_types(out: &mut String, ids: &dyn Ids, nodes: &[Node]) {
    for n in tree_order(nodes) {
        let id = ids.id(n.at);
        match n.kind {
            Kind::Page { count: Some(d), .. } => {
                elemcs(
                    out,
                    &id,
                    &format!(
                        "<lf:group><lf:pageData>{}</lf:pageData></lf:group>",
                        tdp(d.ty)
                    ),
                );
                elemcs(
                    out,
                    &id,
                    &format!(
                        "<lf:group><lf:pageData>{}</lf:pageData></lf:group>",
                        prop_name(ids, &d)
                    ),
                );
            }
            Kind::Table(t) => elemcs(
                out,
                &id,
                &format!("<lf:table>{}</lf:table>", tdp(t.data.ty)),
            ),
            Kind::Field(f) if f.data.ty == Ty::Unset => elemcs(
                out,
                &id,
                &format!("<lf:field><lf:tdp/><lf:{}/></lf:field>", data_tag(f.kind)),
            ),
            Kind::Field(f) if f.data.ty != Ty::Any => elemcs(
                out,
                &id,
                &format!(
                    "<lf:field{}>{}<lf:{}/></lf:field>",
                    f.cell_hyper
                        .map(|v| format!(" cellHyperlinkDisplayVariant=\"{v}\""))
                        .unwrap_or_default(),
                    tdp(f.data.ty),
                    data_tag(f.kind)
                ),
            ),
            _ => {}
        }
    }
}

const fn a(o: u16) -> At {
    At(Phase::A, o)
}

const fn b(o: u16) -> At {
    At(Phase::B, o)
}

const fn data(ids: &'static [&'static str], name: &'static str, ty: Ty) -> Data {
    Data { ids, name, ty }
}

fn node(at: At, parent: At, name: impl Into<String>, kind: Kind) -> Node {
    Node {
        at,
        parent: Parent::Item(parent),
        name: name.into(),
        kind,
    }
}

const fn column(kind: &'static str, edit: Option<&'static str>, data: Data) -> Field {
    Field {
        kind,
        title_location: if matches!(kind.as_bytes(), b"CheckBoxField") {
            Some("None")
        } else {
            None
        },
        titled: false,
        no_max_width: false,
        no_open: false,
        no_header: false,
        edit,
        data,
        width: None,
        hor_stretch: None,
        choice: Choice::None,
        auto_mark: false,
        empty_multiple: false,
        cell_hyper: None,
        header: None,
        hidden: false,
    }
}

const fn headed(f: Field, key: &'static str) -> Field {
    Field {
        header: Some(key),
        ..f
    }
}

const fn picture(kind: &'static str, data: Data) -> Field {
    Field {
        no_header: true,
        ..column(kind, None, data)
    }
}

const fn sized(f: Field, w: u32, stretch: bool) -> Field {
    Field {
        width: Some(w),
        hor_stretch: Some(stretch),
        ..f
    }
}

const ADD_ORDER: &str = "62ff963c-9426-43af-bb23-1d2ef3a9a0c1";
const ADD_FILTER: &str = "fca750bc-4fb6-40e2-ae0f-e818939a32e7";
const ADD_FILTER_GROUP: &str = "a5fdef31-bbf0-4a9d-98aa-fd5fd8f1344a";
const GROUP_FILTER: &str = "4a817da0-5797-4e16-906f-02fb869e1873";
const UNGROUP_FILTER: &str = "82b88a24-2856-484a-afd9-55a15bdf9785";
pub(crate) const FIELD_AS_VALUE: &str = "d7e55d2e-bfea-4d80-b4ad-a1bb31ec2147";
const SET_PRESENTATION: &str = "7d4db5ed-0981-4020-b3b8-886b7165ba05";
const USER_SETTING_PROPERTIES: &str = "1f1e900a-8488-4159-81be-9704eb96906d";
const DETAILS: &str = "e6900951-1a42-4397-bf00-cabb2cd7ad6d";
const DELETE: &str = "8d772f97-c0ef-47c0-9cb0-efea28c61341";
const COPY: &str = "0ae4bea5-23be-42a7-b69e-97b11b29c453";
const CHANGE: &str = "b41f5bbc-ba5d-4888-8cd1-db246a371418";
const MOVE_UP: &str = "37740564-9e86-44a0-bea9-3f485a5a3f91";
const MOVE_DOWN: &str = "fa51b106-eae6-44c7-8054-76cbb3100603";
const CHECK_ALL: &str = "18248aa8-e621-4e19-a611-54fb8923644c";
const UNCHECK_ALL: &str = "5048cc44-702b-44e3-8445-9af75c02724d";
const CHOOSE: &str = "d77e5787-b130-4355-8f8f-01ecec82f843";
const IN_SUBMENU: Option<&str> = Some("InAdditionalSubmenu");
const IN_BAR_AND_SUBMENU: Option<&str> = Some("InCommandBarAndInAdditionalSubmenu");

pub(crate) enum Cmd {
    B(&'static str, &'static str, Option<&'static str>),
    G(&'static str, &'static str, bool, &'static [Cmd]),
    H,
}

fn commands(
    out: &mut Vec<Node>,
    table: At,
    parent: At,
    name: &str,
    suffix: &str,
    cmds: &[Cmd],
    from: u16,
) -> u16 {
    let mut o = from;
    for c in cmds {
        match c {
            Cmd::B(n, command, location) => {
                out.push(node(
                    b(o),
                    parent,
                    format!("{name}{n}{suffix}"),
                    Kind::Button {
                        table,
                        command,
                        main: true,
                        location: *location,
                    },
                ));
                o += 2;
            }
            Cmd::G(n, title, compact, inner) => {
                out.push(node(
                    b(o),
                    parent,
                    format!("{name}{n}{suffix}"),
                    Kind::ButtonGroup {
                        title,
                        compact: *compact,
                    },
                ));
                let at = b(o);
                o += 2;
                if inner.is_empty() {
                    o += 2;
                } else {
                    o = commands(out, table, at, name, suffix, inner, o);
                }
            }
            Cmd::H => {
                out.push(node(b(o), parent, "", Kind::Gap));
                o += 2;
            }
        }
    }
    o
}

fn page_node(
    title: &'static str,
    pic: &'static str,
    count: Option<&'static [&'static str]>,
) -> Node {
    Node {
        at: a(0),
        parent: Parent::Root,
        name: String::new(),
        kind: Kind::Page {
            title,
            pic,
            grouping: "AlwaysHorizontal",
            hor_stretch: true,
            ver_stretch: true,
            own_name: None,
            count: count.map(|ids| data(ids, "USEDCOUNT", Ty::Count)),
        },
    }
}

fn page(
    title: &'static str,
    pic: &'static str,
    fields: &'static str,
    fields_ids: &'static [&'static str],
    field_ids: [&'static [&'static str]; 2],
    field_names: [&'static str; 2],
    table: Node,
) -> Vec<Node> {
    vec![
        page_node(title, pic, Some(&["1"])),
        node(
            a(2),
            a(0),
            "ДоступныеПоляГруппа",
            Kind::Usual {
                grouping: "Vertical",
                titled: false,
            },
        ),
        node(a(4), a(2), "ДоступныеПоляКоманднаяПанель", Kind::CommandBar),
        node(
            a(6),
            a(2),
            "ДоступныеПоляТаблица",
            Kind::Table(Table {
                repres: "Tree",
                fields: true,
                width: Some(30),
                init_tree: None,
                row_selection: None,
                data: data(fields_ids, fields, Ty::Set("AvailableFields")),
                title: &["mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEAVAILABLEFIELDS"],
                props: &[TableProp::UseRestrictions],
                empty_again: false,
            }),
        ),
        node(a(8), a(6), "", Kind::Unfilled),
        node(
            a(27),
            a(4),
            "ДоступныеПоляВыбрать",
            Kind::Button {
                table: a(6),
                command: CHOOSE,
                main: false,
                location: IN_BAR_AND_SUBMENU,
            },
        ),
        table,
        node(
            b(0),
            a(6),
            "ДоступныеПоляТаблицаГруппаКолонокДоступноеПоле",
            Kind::ColumnGroup {
                title: "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_AVAILABLEFIELD",
                grouping: Some("InCell"),
            },
        ),
        node(
            b(2),
            b(0),
            "ДоступныеПоляТаблицаКартинкаПоля",
            Kind::Field(headed(
                sized(
                    picture(
                        "InputField",
                        data(field_ids[0], field_names[0], Ty::Picture),
                    ),
                    58,
                    true,
                ),
                "dcscore:IDS_COLUMN_FIELD_PICTURE_DESC",
            )),
        ),
        node(
            b(6),
            b(0),
            "ДоступныеПоляТаблицаЗаголовок",
            Kind::Field(headed(
                column(
                    "InputField",
                    None,
                    data(field_ids[1], field_names[1], Ty::Text),
                ),
                "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEAVAILABLEFIELDS",
            )),
        ),
    ]
}

fn choose_buttons(v: &mut Vec<Node>, first: bool) -> u16 {
    if first {
        return 10;
    }
    v.push(node(
        b(10),
        a(7),
        "ДоступныеПоляТаблицаКонтекстноеМенюВыбрать",
        Kind::Button {
            table: a(6),
            command: CHOOSE,
            main: true,
            location: None,
        },
    ));
    v.push(node(
        b(12),
        a(16),
        "ДоступныеПоляТаблицаВыбрать",
        Kind::Button {
            table: a(6),
            command: CHOOSE,
            main: true,
            location: None,
        },
    ));
    14
}

fn table_menus(v: &mut Vec<Node>, name: &str, menu: &[Cmd], bar: &[Cmd], more: &[Cmd], from: u16) {
    menus_of(v, a(29), [a(30), a(31), a(39)], name, menu, bar, more, from);
}

#[allow(clippy::too_many_arguments)]
fn menus_of(
    v: &mut Vec<Node>,
    t: At,
    at: [At; 3],
    name: &str,
    menu: &[Cmd],
    bar: &[Cmd],
    more: &[Cmd],
    from: u16,
) {
    let o = commands(
        v,
        t,
        at[0],
        &format!("{name}КонтекстноеМеню"),
        "",
        menu,
        from,
    );
    let o = commands(v, t, at[1], name, "", bar, o);
    commands(v, t, at[2], name, "1", more, o);
}

const ORDER_BAR: &[Cmd] = &[
    Cmd::G(
        "Добавить",
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUP_ADD",
        false,
        &[Cmd::B("ДобавитьЭлементПорядка", ADD_ORDER, None)],
    ),
    Cmd::B("Скопировать", COPY, IN_SUBMENU),
    Cmd::B("Изменить", CHANGE, IN_SUBMENU),
    Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
    Cmd::G(
        "Переместить",
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
        true,
        &[
            Cmd::B("ПереместитьВверх", MOVE_UP, None),
            Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
        ],
    ),
    Cmd::G(
        "Прочее",
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
        false,
        &[],
    ),
    Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
    Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
];

const ORDER_BAR_OF_REPORT: &[Cmd] = &[
    Cmd::G(
        "Добавить",
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUP_ADD",
        false,
        &[Cmd::B("ДобавитьЭлементПорядка", ADD_ORDER, None), Cmd::H],
    ),
    Cmd::B("Скопировать", COPY, IN_SUBMENU),
    Cmd::B("Изменить", CHANGE, IN_SUBMENU),
    Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
    Cmd::G(
        "Переместить",
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
        true,
        &[
            Cmd::B("ПереместитьВверх", MOVE_UP, None),
            Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
        ],
    ),
    Cmd::G(
        "Прочее",
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
        false,
        &[Cmd::H, Cmd::H],
    ),
    Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
    Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
];

const ADD_SELECTED: &str = "481fc962-f834-43a5-92c0-c937fb2d33e7";
const ADD_SELECTED_GROUP: &str = "29258972-8ac5-4a5a-8586-742fcf406695";
const GROUP_SELECTED: &str = "385b7651-6417-4e04-b035-37815425224b";
const UNGROUP_SELECTED: &str = "b659b014-d383-4dc0-87fa-312d1e4c4697";
const SET_TITLE: &str = "c71001c4-02f6-4036-89a3-8f54f9435176";

const SELECTED_GROUPING: Cmd = Cmd::G(
    "Группировка",
    "mngbase:IDS_DCSCMD_PRESENTATION_GROUPGROUPPING",
    false,
    &[
        Cmd::B("СгруппироватьВыбранныеПоля", GROUP_SELECTED, None),
        Cmd::B("РазгруппироватьВыбранныеПоля", UNGROUP_SELECTED, None),
    ],
);

pub(crate) fn selection(first: bool) -> Vec<Node> {
    let mut v = page(
        "dcscore:IDS_PRESENTATION_SELECTION",
        "v8res://dcscore/_gridItemsV.zip",
        "SELECTIONAVAILABLEFIELDS",
        &["0"],
        [&["0", "10000"], &["0", "10001"]],
        [
            "SELECTIONAVAILABLEFIELDS.FIELDPICTURE",
            "SELECTIONAVAILABLEFIELDS.TITLE",
        ],
        node(
            a(29),
            a(0),
            "Выбор",
            Kind::Table(Table {
                repres: "Tree",
                fields: false,
                width: Some(60),
                init_tree: Some("ExpandAllLevels"),
                row_selection: None,
                data: data(&[], "", Ty::Set("Selection")),
                title: &[
                    "dcscore:IDS_PRESENTATION_SELECTION",
                    "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEITEMS",
                ],
                props: &[TableProp::Search],
                empty_again: true,
            }),
        ),
    );
    let s = choose_buttons(&mut v, first);
    let edit = Some("EnterOnInput");
    let input = |ids: &'static [&'static str], name: &'static str, ty: Ty| {
        column("InputField", edit, data(ids, name, ty))
    };
    let group =
        |title: &'static str, grouping: Option<&'static str>| Kind::ColumnGroup { title, grouping };
    v.extend([
        node(
            b(s),
            a(29),
            "ВыборИспользование",
            Kind::Field(column(
                "CheckBoxField",
                Some("Directly"),
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
        node(
            b(s + 4),
            a(29),
            "ВыборГруппаКолонокВыбранноеПоле",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_SELECTEDFIELD",
                None,
            ),
        ),
        node(
            b(s + 6),
            b(s + 4),
            "ВыборГруппаКолонокЗаголовокИРасположение",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_HEADERANDPLACEMENT",
                Some("Horizontal"),
            ),
        ),
        node(
            b(s + 8),
            b(s + 4),
            "ВыборГруппаКолонокПоле",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FIELD",
                Some("InCell"),
            ),
        ),
        node(
            b(s + 10),
            b(s + 8),
            "ВыборКартинкаПоля",
            Kind::Field(picture(
                "PictureField",
                data(&["10004"], "FIELDPICTURE", Ty::Picture),
            )),
        ),
        node(
            b(s + 14),
            b(s + 8),
            "ВыборПоле",
            Kind::Field(input(&["10005"], "FIELD", Ty::Core("Field"))),
        ),
        node(
            b(s + 18),
            b(s + 6),
            "ВыборГруппаКолонокЗаголовок",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_HEADER",
                Some("InCell"),
            ),
        ),
        node(
            b(s + 20),
            b(s + 18),
            "ВыборКартинкаЗаголовка",
            Kind::Field(picture(
                "PictureField",
                data(&["10001"], "TITLEPICTURE", Ty::Picture),
            )),
        ),
        node(
            b(s + 24),
            b(s + 18),
            "ВыборЗаголовок",
            Kind::Field(input(&["10002"], "TITLE", Ty::Text)),
        ),
        node(
            b(s + 28),
            b(s + 6),
            "ВыборРасположение",
            Kind::Field(input(
                &["10003"],
                "PLACEMENT",
                Ty::Set("DataCompositionFieldPlacement"),
            )),
        ),
    ]);
    table_menus(
        &mut v,
        "Выбор",
        &[
            Cmd::B("ДобавитьВыбранноеПоле", ADD_SELECTED, None),
            SELECTED_GROUPING,
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[Cmd::B("УстановитьЗаголовок", SET_TITLE, None), Cmd::H],
            ),
        ],
        &[
            Cmd::G(
                "Добавить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUP_ADD",
                false,
                &[
                    Cmd::B("ДобавитьВыбранноеПоле", ADD_SELECTED, None),
                    Cmd::B("ДобавитьГруппуВыбранныхПолей", ADD_SELECTED_GROUP, None),
                    Cmd::H,
                ],
            ),
            SELECTED_GROUPING,
            Cmd::B("Скопировать", COPY, IN_SUBMENU),
            Cmd::B("Изменить", CHANGE, IN_SUBMENU),
            Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
            Cmd::G(
                "Переместить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
                true,
                &[
                    Cmd::B("ПереместитьВверх", MOVE_UP, None),
                    Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
                ],
            ),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[
                    Cmd::H,
                    Cmd::B("УстановитьЗаголовок", SET_TITLE, None),
                    Cmd::H,
                ],
            ),
            Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
            Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
        ],
        &[
            Cmd::B("ДобавитьВыбранноеПоле", ADD_SELECTED, None),
            SELECTED_GROUPING,
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[Cmd::B("УстановитьЗаголовок", SET_TITLE, None), Cmd::H],
            ),
        ],
        s + 32,
    );
    v
}

pub(crate) fn order_of(first: bool, report: bool) -> Vec<Node> {
    let mut v = page(
        "mngbase:IDS_REPORT_SETTINGS_FORM_PAGE_HEADER_ORDER",
        "v8res://dcscore/_gridArrowDown.zip",
        "ORDERAVAILABLEFIELDS",
        &["0"],
        [&["0", "10000"], &["0", "10001"]],
        [
            "ORDERAVAILABLEFIELDS.FIELDPICTURE",
            "ORDERAVAILABLEFIELDS.TITLE",
        ],
        node(
            a(29),
            a(0),
            "Порядок",
            Kind::Table(Table {
                repres: "List",
                fields: false,
                width: Some(60),
                init_tree: None,
                row_selection: None,
                data: data(&[], "", Ty::Set("Order")),
                title: &[
                    "mngbase:IDS_REPORT_SETTINGS_FORM_PAGE_HEADER_ORDER",
                    "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEITEMS",
                ],
                props: &[TableProp::Search],
                empty_again: true,
            }),
        ),
    );
    let s = choose_buttons(&mut v, first);
    let use_ = column(
        "CheckBoxField",
        Some("Directly"),
        data(&["10000"], "USE", Ty::Boolean),
    );
    let edit = Some("EnterOnInput");
    v.extend([
        node(
            b(s),
            a(29),
            "ПорядокИспользование",
            Kind::Field(headed(use_, "dcsui:IDS_COLUMN_USE_DESC")),
        ),
        node(
            b(s + 4),
            a(29),
            "ПорядокГруппаКолонокПоле",
            Kind::ColumnGroup {
                title: "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FIELD",
                grouping: Some("InCell"),
            },
        ),
        node(
            b(s + 6),
            b(s + 4),
            "ПорядокКартинкаПоля",
            Kind::Field(headed(
                picture(
                    "PictureField",
                    data(&["10001"], "FIELDPICTURE", Ty::Picture),
                ),
                "dcscore:IDS_COLUMN_FIELD_PICTURE_DESC",
            )),
        ),
        node(
            b(s + 10),
            b(s + 4),
            "ПорядокПоле",
            Kind::Field(headed(
                column(
                    "InputField",
                    edit,
                    data(&["10002"], "FIELD", Ty::Core("Field")),
                ),
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FIELD",
            )),
        ),
        node(
            b(s + 14),
            a(29),
            "ПорядокТипУпорядочивания",
            Kind::Field(headed(
                sized(
                    column(
                        "InputField",
                        edit,
                        data(
                            &["10003"],
                            "ORDERTYPE",
                            Ty::Core("DataCompositionSortDirection"),
                        ),
                    ),
                    25,
                    false,
                ),
                "dcscore:IDS_COLUMN_SORTTYPE_DESC",
            )),
        ),
    ]);
    table_menus(
        &mut v,
        "Порядок",
        &[
            Cmd::B("ДобавитьЭлементПорядка", ADD_ORDER, None),
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[],
            ),
        ],
        if report {
            ORDER_BAR_OF_REPORT
        } else {
            ORDER_BAR
        },
        &[
            Cmd::B("ДобавитьЭлементПорядка", ADD_ORDER, None),
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[],
            ),
        ],
        s + 18,
    );
    v
}

pub(crate) fn filter(first: bool) -> Vec<Node> {
    let mut v = page(
        "mngbase:IDS_REPORT_SETTINGS_FORM_PAGE_HEADER_FILTER",
        "v8res://dcscore/_gridFunnel.zip",
        "FILTERAVAILABLEFIELDS",
        &["0"],
        [&["0", "10000"], &["0", "10001"]],
        [
            "FILTERAVAILABLEFIELDS.FIELDPICTURE",
            "FILTERAVAILABLEFIELDS.TITLE",
        ],
        node(
            a(29),
            a(0),
            "Отбор",
            Kind::Table(Table {
                repres: "Tree",
                fields: false,
                width: Some(60),
                init_tree: Some("ExpandAllLevels"),
                row_selection: None,
                data: data(&[], "", Ty::Set("Filter")),
                title: &[
                    "mngbase:IDS_REPORT_SETTINGS_FORM_PAGE_HEADER_FILTER",
                    "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEITEMS",
                ],
                props: &[TableProp::ViewMode("All"), TableProp::Flag4(false)],
                empty_again: false,
            }),
        ),
    );
    let s = choose_buttons(&mut v, first);
    let edit = Some("EnterOnInput");
    let input = |ids: &'static [&'static str], name: &'static str, ty: Ty| {
        column("InputField", edit, data(ids, name, ty))
    };
    let group =
        |title: &'static str, grouping: Option<&'static str>| Kind::ColumnGroup { title, grouping };
    v.extend([
        node(
            b(s),
            a(29),
            "ОтборИспользование",
            Kind::Field(column(
                "CheckBoxField",
                Some("Directly"),
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
        node(
            b(s + 4),
            a(29),
            "ОтборГруппаКолонокОтбор",
            group("mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FILTER", None),
        ),
        node(
            b(s + 6),
            a(29),
            "ОтборГруппаКолонокПрименение",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_APPLICATION",
                None,
            ),
        ),
        node(
            b(s + 8),
            a(29),
            "ОтборПредставление",
            Kind::Field(input(&["10010"], "PRESENTATION", Ty::Text)),
        ),
        node(
            b(s + 12),
            b(s + 4),
            "ОтборГруппаКолонокОсновныеЭлементыОтбора",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_MAINFILTERITEMS",
                Some("Horizontal"),
            ),
        ),
        node(
            b(s + 14),
            b(s + 4),
            "ОтборТипГруппы",
            Kind::Field(input(
                &["10007"],
                "GROUPTYPE",
                Ty::Set("DataCompositionFilterItemsGroupType"),
            )),
        ),
        node(
            b(s + 18),
            b(s + 12),
            "ОтборГруппаКолонокЛевоеЗначение",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_LEFTVALUE",
                Some("InCell"),
            ),
        ),
        node(
            b(s + 20),
            b(s + 18),
            "ОтборКартинкаЛевогоЗначения",
            Kind::Field(picture(
                "PictureField",
                data(&["10001"], "LEFTVALUEPICTURE", Ty::Picture),
            )),
        ),
        node(
            b(s + 24),
            b(s + 18),
            "ОтборЛевоеЗначение",
            Kind::Field(sized(
                input(&["10002"], "LEFTVALUE", Ty::Core("Field")),
                10,
                true,
            )),
        ),
        node(
            b(s + 28),
            b(s + 12),
            "ОтборВидСравнения",
            Kind::Field(sized(
                input(
                    &["10003"],
                    "COMPARISONTYPE",
                    Ty::Set("DataCompositionComparisonType"),
                ),
                5,
                true,
            )),
        ),
        node(
            b(s + 32),
            b(s + 12),
            "ОтборГруппаКолонокПравоеЗначение",
            group(
                "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_RIGHTVALUE",
                Some("InCell"),
            ),
        ),
        node(
            b(s + 34),
            b(s + 32),
            "ОтборКартинкаПравогоЗначения",
            Kind::Field(picture(
                "PictureField",
                data(&["10004"], "RIGHTVALUEPICTURE", Ty::Picture),
            )),
        ),
        node(
            b(s + 38),
            b(s + 32),
            "ОтборПравоеЗначение",
            Kind::Field(Field {
                choice: Choice::Of("FoldersAndItems"),
                empty_multiple: true,
                ..sized(input(&["10005"], "RIGHTVALUE", Ty::Any), 10, true)
            }),
        ),
        node(
            b(s + 42),
            b(s + 12),
            "ОтборДата",
            Kind::Field(sized(input(&["10006"], "DATE", Ty::DateTime), 10, true)),
        ),
        node(
            b(s + 46),
            b(s + 6),
            "ОтборПрименение",
            Kind::Field(sized(
                input(
                    &["10008"],
                    "APPLICATION",
                    Ty::Set("DataCompositionFilterApplicationType"),
                ),
                5,
                true,
            )),
        ),
        node(
            b(s + 50),
            b(s + 6),
            "ОтборРежимОтображения",
            Kind::Field(sized(
                input(
                    &["10009"],
                    "VIEWMODE",
                    Ty::Set("DataCompositionSettingsItemViewMode"),
                ),
                5,
                true,
            )),
        ),
    ]);
    let other = &[
        Cmd::B("ИспользоватьВКачествеЗначенияПоле", FIELD_AS_VALUE, None),
        Cmd::B("УстановитьПредставление", SET_PRESENTATION, None),
        Cmd::B(
            "СвойстваЭлементаПользовательскойНастройки",
            USER_SETTING_PROPERTIES,
            None,
        ),
    ];
    let grouping = &[
        Cmd::B("СгруппироватьЭлементыОтбора", GROUP_FILTER, None),
        Cmd::B("Разгруппировать", UNGROUP_FILTER, None),
    ];
    table_menus(
        &mut v,
        "Отбор",
        &[
            Cmd::B("ДобавитьЭлементОтбора", ADD_FILTER, None),
            Cmd::G(
                "Группировка",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPGROUPPING",
                false,
                grouping,
            ),
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                other,
            ),
        ],
        &[
            Cmd::G(
                "Добавить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUP_ADD",
                false,
                &[
                    Cmd::B("ДобавитьЭлементОтбора", ADD_FILTER, None),
                    Cmd::B("ДобавитьГруппуЭлементовОтбора", ADD_FILTER_GROUP, None),
                ],
            ),
            Cmd::G(
                "Группировка",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPGROUPPING",
                false,
                grouping,
            ),
            Cmd::B("Скопировать", COPY, IN_SUBMENU),
            Cmd::B("Изменить", CHANGE, IN_SUBMENU),
            Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
            Cmd::G(
                "Переместить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
                true,
                &[
                    Cmd::B("ПереместитьВверх", MOVE_UP, None),
                    Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
                ],
            ),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[
                    Cmd::B("ИспользоватьВКачествеЗначенияПоле", FIELD_AS_VALUE, None),
                    Cmd::B("Подробно", DETAILS, None),
                    Cmd::B("УстановитьПредставление", SET_PRESENTATION, None),
                    Cmd::B(
                        "СвойстваЭлементаПользовательскойНастройки",
                        USER_SETTING_PROPERTIES,
                        None,
                    ),
                ],
            ),
            Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
            Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
        ],
        &[
            Cmd::B("ДобавитьЭлементОтбора", ADD_FILTER, None),
            Cmd::G(
                "Группировка",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPGROUPPING",
                false,
                grouping,
            ),
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                other,
            ),
        ],
        s + 54,
    );
    v
}

const ADD: &str = "b0016a68-ec64-4e6d-b905-c71fd62efc4c";

pub(crate) fn appearance() -> Vec<Node> {
    let t = a(2);
    let mut v = vec![
        page_node(
            "Условное оформление",
            "v8res://dcscore/_gridBrush.zip",
            Some(&["0"]),
        ),
        node(
            t,
            a(0),
            "УсловноеОформление",
            Kind::Table(Table {
                repres: "List",
                fields: false,
                width: None,
                init_tree: None,
                row_selection: Some("Row"),
                data: data(&[], "", Ty::Set("ConditionalAppearance")),
                title: &[
                    "mngbase:IDS_REPORT_SETTINGS_FORM_PAGE_HEADER_CONDITIONAL_APPEARANCE",
                    "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEITEMS",
                ],
                props: &[TableProp::Flag4(false)],
                empty_again: false,
            }),
        ),
    ];
    let hyper = |ids: &'static [&'static str],
                 name: &'static str,
                 ty: Ty,
                 shown: &'static str,
                 edit: Option<&'static str>| {
        Kind::Field(Field {
            cell_hyper: Some(shown),
            ..column("InputField", edit, data(ids, name, ty))
        })
    };
    v.extend([
        node(
            b(0),
            t,
            "УсловноеОформлениеИспользование",
            Kind::Field(column(
                "CheckBoxField",
                Some("Directly"),
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
        node(
            b(4),
            t,
            "УсловноеОформлениеОформление",
            hyper(
                &["10001"],
                "APPEARANCE",
                Ty::Core("Appearance"),
                "OnRowHover",
                None,
            ),
        ),
        node(
            b(8),
            t,
            "УсловноеОформлениеОтбор",
            hyper(&["10002"], "FILTER", Ty::Set("Filter"), "Auto", None),
        ),
        node(
            b(12),
            t,
            "УсловноеОформлениеПоля",
            hyper(
                &["10003"],
                "FIELDS",
                Ty::Set("AppearanceFields"),
                "Auto",
                None,
            ),
        ),
        node(
            b(16),
            t,
            "УсловноеОформлениеПредставление",
            Kind::Field(column(
                "InputField",
                Some("EnterOnInput"),
                data(&["10004"], "PRESENTATION", Ty::Text),
            )),
        ),
        node(
            b(20),
            t,
            "УсловноеОформлениеОбластьИспользования",
            hyper(
                &["10005"],
                "USEAREA",
                Ty::Text,
                "Auto",
                Some("EnterOnInput"),
            ),
        ),
    ]);
    let other = &[
        Cmd::B("УстановитьПредставление", SET_PRESENTATION, None),
        Cmd::B(
            "СвойстваЭлементаПользовательскойНастройки",
            USER_SETTING_PROPERTIES,
            None,
        ),
    ];
    menus_of(
        &mut v,
        t,
        [a(3), a(4), a(12)],
        "УсловноеОформление",
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                other,
            ),
        ],
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Скопировать", COPY, IN_SUBMENU),
            Cmd::B("Изменить", CHANGE, IN_SUBMENU),
            Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
            Cmd::G(
                "Переместить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
                true,
                &[
                    Cmd::B("ПереместитьВверх", MOVE_UP, None),
                    Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
                ],
            ),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                &[
                    Cmd::B("Подробно", DETAILS, None),
                    Cmd::B("УстановитьПредставление", SET_PRESENTATION, None),
                    Cmd::B(
                        "СвойстваЭлементаПользовательскойНастройки",
                        USER_SETTING_PROPERTIES,
                        None,
                    ),
                ],
            ),
            Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
            Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
        ],
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Удалить", DELETE, None),
            Cmd::G(
                "Прочее",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPOTHER",
                false,
                other,
            ),
        ],
        24,
    );
    v
}

pub(crate) fn structure() -> Vec<Node> {
    const AV: &str = "0:e67e2953-cebe-4d97-bb93-12b17e6384f8";
    let mut v = page(
        "mngbase:IDS_DCSCMD_PRESENTATION_GROUPGROUPPING",
        "v8res://dcscore/_items.zip",
        "[0].GROUPFIELDS.GROUPFIELDSAVAILABLEFIELDS",
        &[AV, "10001", "0"],
        [&[AV, "10001", "0", "10000"], &[AV, "10001", "0", "10001"]],
        [
            "[0].GROUPFIELDS.GROUPFIELDSAVAILABLEFIELDS.FIELDPICTURE",
            "[0].GROUPFIELDS.GROUPFIELDSAVAILABLEFIELDS.TITLE",
        ],
        node(
            a(29),
            a(0),
            "Группировка",
            Kind::Table(Table {
                repres: "List",
                fields: false,
                width: None,
                init_tree: None,
                row_selection: None,
                data: data(&[], "", Ty::Set("SettingStructure")),
                title: &[
                    "mngbase:IDS_DCSCMD_PRESENTATION_GROUPGROUPPING",
                    "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEITEMS",
                ],
                props: &[TableProp::Search],
                empty_again: false,
            }),
        ),
    );
    if let Some(Node {
        kind: Kind::Page { count, .. },
        ..
    }) = v.first_mut()
    {
        *count = None;
    }
    let s = choose_buttons(&mut v, false);
    v.extend([
        node(
            b(s),
            a(29),
            "ГруппировкаИспользование",
            Kind::Field(column(
                "CheckBoxField",
                Some("Directly"),
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
        node(
            b(s + 4),
            a(29),
            "ГруппировкаПоляГруппировки",
            Kind::Field(column(
                "InputField",
                Some("EnterOnInput"),
                data(&["10001"], "GROUPFIELDS", Ty::Set("GroupItems")),
            )),
        ),
    ]);
    table_menus(
        &mut v,
        "Группировка",
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Удалить", DELETE, None),
        ],
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Скопировать", COPY, IN_SUBMENU),
            Cmd::B("Изменить", CHANGE, IN_SUBMENU),
            Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
            Cmd::G(
                "Переместить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
                true,
                &[
                    Cmd::B("ПереместитьВверх", MOVE_UP, None),
                    Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
                ],
            ),
            Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
            Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
        ],
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Удалить", DELETE, None),
        ],
        s + 8,
    );
    v
}

pub(crate) fn report_structure() -> Vec<Node> {
    let mut v = vec![
        page_node("", "v8res://dcscore/_items.zip", Some(&["0"])),
        node(
            a(2),
            a(0),
            "Структура",
            Kind::Table(Table {
                repres: "List",
                fields: false,
                width: None,
                init_tree: None,
                row_selection: None,
                data: data(&[], "", Ty::Set("SettingStructure")),
                title: &["", "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_TABLEITEMS"],
                props: &[TableProp::Search],
                empty_again: false,
            }),
        ),
        node(
            b(0),
            a(2),
            "СтруктураИспользование",
            Kind::Field(column(
                "CheckBoxField",
                Some("Directly"),
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
        node(
            b(4),
            a(2),
            "СтруктураПоляГруппировки",
            Kind::Field(column(
                "InputField",
                Some("EnterOnInput"),
                data(&["10001"], "GROUPFIELDS", Ty::Set("GroupItems")),
            )),
        ),
    ];
    menus_of(
        &mut v,
        a(2),
        [a(3), a(4), a(12)],
        "Структура",
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Удалить", DELETE, None),
        ],
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Скопировать", COPY, IN_SUBMENU),
            Cmd::B("Изменить", CHANGE, IN_SUBMENU),
            Cmd::B("Удалить", DELETE, IN_BAR_AND_SUBMENU),
            Cmd::G(
                "Переместить",
                "mngbase:IDS_DCSCMD_PRESENTATION_GROUPMOVE",
                true,
                &[
                    Cmd::B("ПереместитьВверх", MOVE_UP, None),
                    Cmd::B("ПереместитьВниз", MOVE_DOWN, None),
                ],
            ),
            Cmd::B("УстановитьФлажки", CHECK_ALL, IN_SUBMENU),
            Cmd::B("СнятьФлажки", UNCHECK_ALL, IN_SUBMENU),
        ],
        &[
            Cmd::B("Добавить", ADD, None),
            Cmd::B("Удалить", DELETE, None),
        ],
        8,
    );
    v
}

fn main_page() -> Node {
    Node {
        at: a(0),
        parent: Parent::Root,
        name: String::new(),
        kind: Kind::Page {
            title: "mngbase:IDS_LOGFORM_DCS_USER_SETTINGS_PAGEMAIN",
            pic: "v8res://dcscore/_items.zip",
            grouping: "Vertical",
            hor_stretch: false,
            ver_stretch: false,
            count: None,
            own_name: Some("Основные"),
        },
    }
}

fn titled_field(kind: &'static str, location: &'static str, data: Data) -> Field {
    Field {
        title_location: Some(location),
        titled: true,
        ..column(kind, None, data)
    }
}

fn main_group() -> [Node; 2] {
    [
        node(
            a(2),
            a(0),
            "",
            Kind::Usual {
                grouping: "AlwaysHorizontal",
                titled: true,
            },
        ),
        node(
            a(4),
            a(2),
            "Использование",
            Kind::Field(titled_field(
                "CheckBoxField",
                "Left",
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
    ]
}

pub(crate) fn filter_item() -> Vec<Node> {
    filter_item_of(true)
}

pub(crate) fn filter_item_of(value: bool) -> Vec<Node> {
    let mut v = vec![main_page()];
    v.extend(main_group());
    v.push(node(
        a(8),
        a(2),
        "ВидСравненияЭлементаОтбора",
        Kind::Field(Field {
            hor_stretch: Some(false),
            no_open: true,
            empty_multiple: true,
            ..titled_field(
                "InputField",
                "None",
                data(
                    &["10003"],
                    "COMPARISONTYPE",
                    Ty::Set("DataCompositionComparisonType"),
                ),
            )
        }),
    ));
    if value {
        v.push(node(
            a(12),
            a(2),
            "Значение",
            Kind::Field(Field {
                no_max_width: true,
                no_open: true,
                choice: Choice::OfItem,
                empty_multiple: true,
                ..titled_field("InputField", "None", data(&["10005"], "VALUE", Ty::Any))
            }),
        ));
    }
    v
}

pub(crate) fn parameter(always: bool, mark: bool, beginning: bool) -> Vec<Node> {
    let value = |at: u16, parent: u16, location: &'static str| {
        node(
            a(at),
            a(parent),
            "Значение",
            Kind::Field(Field {
                no_max_width: true,
                no_open: true,
                auto_mark: mark,
                empty_multiple: true,
                width: beginning.then_some(1_200_020),
                ..titled_field("InputField", location, data(&["10005"], "VALUE", Ty::Unset))
            }),
        )
    };
    let mut v = vec![main_page()];
    if always {
        v.push(value(2, 0, "Left"));
    } else {
        v.extend(main_group());
        v.push(value(8, 2, "None"));
    }
    v
}

pub(crate) fn group_use() -> Vec<Node> {
    vec![
        main_page(),
        node(
            a(2),
            a(0),
            "Использование",
            Kind::Field(titled_field(
                "CheckBoxField",
                "Left",
                data(&["10000"], "USE", Ty::Boolean),
            )),
        ),
    ]
}

pub(crate) fn off_page(nodes: Vec<Node>) -> Vec<Node> {
    let at = |o: u16| a(o - 2);
    nodes
        .into_iter()
        .filter(|n| !matches!(n.kind, Kind::Page { .. }))
        .map(|mut n| {
            n.parent = match n.parent {
                Parent::Item(p) if p == a(0) => Parent::Root,
                Parent::Item(p) => Parent::Item(at(p.1)),
                Parent::Root => Parent::Root,
            };
            n.at = at(n.at.1);
            n
        })
        .collect()
}

pub(crate) fn quick_filter_item() -> Vec<Node> {
    quick_filter_item_of(true, true)
}

pub(crate) fn quick_filter_item_of(value: bool, comparison_hidden: bool) -> Vec<Node> {
    off_page(filter_item_of(value))
        .into_iter()
        .map(|mut n| {
            if let Kind::Field(f) = &mut n.kind
                && n.name == "ВидСравненияЭлементаОтбора"
            {
                f.hidden = comparison_hidden;
            }
            n
        })
        .collect()
}
