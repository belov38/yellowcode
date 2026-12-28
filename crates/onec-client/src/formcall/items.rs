use roxmltree::Node;

use super::{FormRun, NS_LF, raw_of, ws_children};
use crate::answer::NS_WS;
use crate::session::{RandomSource, Session, SessionError};
use crate::tabular::ValueList;
use crate::value::{NS_CORE, TypeName, Value};
use crate::write::same_name;
use crate::xml::{self, escape_attr, escape_text};

const SHEET_FIX_TABLE: &str = "b34f83ab-1cd7-41b1-89bd-dd0804a47b26";
const SHEET_SHOW_GROUPS: &str = "b55ad06a-ee91-4435-a747-6f51884772d9";
const REPORT_COMPACT_VIEW_MODE: &str = "0:45bea91e-d9e5-4756-b5e6-375ab84b6903";

pub(super) const ITEM_TAGS: &[&str] = &[
    "field",
    "group",
    "table",
    "button",
    "decoration",
    "autoCommandBar",
    "contextMenu",
    "contextMenuRef",
    "extTooltip",
    "extTooltipRef",
    "searchControlRef",
    "searchStringRepresentationRef",
    "viewStatusRepresentationRef",
    "searchControl",
    "searchStringRepresentation",
    "viewStatusRepresentation",
    "addition",
];

const TABLE_PERIOD: &str = "7";
const ROW_FILTER: &str = "13";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceParamLink {
    pub name: String,
    pub mode: String,
    pub web_path: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FormItem {
    pub id: i64,
    pub name: String,
    pub tag: String,
    pub kind: Option<String>,
    pub parent: Option<i64>,
    pub predefined: bool,
    pub data_path: Option<String>,
    pub visible: bool,
    pub enabled: bool,
    pub read_only: bool,
    pub title: Option<String>,
    pub title_formatted: bool,
    pub check: bool,
    pub choice: ValueList,
    pub row_filter: Option<Value>,
    pub period: Option<crate::dlist::TablePeriod>,
    pub created: bool,
    pub created_at_opening: bool,
    pub choice_folders: bool,
    pub min_value: Option<Value>,
    pub command: Option<String>,
    pub placed_nowhere: bool,
    pub source: Option<i64>,
    pub org: Option<String>,
    pub plcm: Option<String>,
    pub format: Option<String>,
    pub command_param: Option<String>,
    pub command_type: Option<String>,
    pub user_visible: Option<bool>,
    pub title_location: Option<String>,
    pub show_title: Option<bool>,
    pub grouping: Option<String>,
    pub behavior: Option<String>,
    pub separation: Option<String>,
    pub default_item: bool,
    pub auto_insert: bool,
    pub change_row_order: bool,
    pub skip_on_input: bool,
    pub skip_on_input_off: bool,
    pub tdp_types: Vec<String>,
    pub single_row: bool,
    pub representation: Option<String>,
    pub tooltip_repres: Option<String>,
    pub width: Option<u32>,
    pub hor_stretch: Option<bool>,
    pub has_back_color: bool,
    pub sheet_edit: Option<bool>,
    pub font: Option<Vec<(String, String)>>,
    pub collapsed: bool,
}

impl FormItem {
    pub(super) fn new(id: i64, name: String, tag: String) -> FormItem {
        FormItem {
            id,
            name,
            tag,
            kind: None,
            parent: None,
            predefined: false,
            data_path: None,
            visible: true,
            enabled: true,
            read_only: false,
            title: None,
            title_formatted: false,
            check: false,
            choice: ValueList::default(),
            row_filter: None,
            period: None,
            created: false,
            created_at_opening: false,
            choice_folders: false,
            min_value: None,
            command: None,
            placed_nowhere: false,
            source: None,
            org: None,
            plcm: None,
            format: None,
            command_param: None,
            command_type: None,
            user_visible: None,
            title_location: None,
            show_title: None,
            grouping: None,
            behavior: None,
            separation: None,
            default_item: false,
            auto_insert: false,
            change_row_order: true,
            skip_on_input: false,
            skip_on_input_off: false,
            sheet_edit: None,
            font: None,
            tdp_types: Vec::new(),
            single_row: false,
            representation: None,
            tooltip_repres: None,
            width: None,
            hor_stretch: None,
            has_back_color: false,
            collapsed: false,
        }
    }

    pub fn folds(&self) -> bool {
        self.collapsed && self.behavior.as_deref() == Some("Collapsible")
    }

    pub fn prop(&self, p: ItemProp) -> PropValue {
        match p {
            ItemProp::Visible => PropValue::Bool(self.visible),
            ItemProp::Enabled => PropValue::Bool(self.enabled),
            ItemProp::ReadOnly => PropValue::Bool(self.read_only),
            ItemProp::Check => PropValue::Bool(self.check),
            ItemProp::Title => PropValue::Text(self.title.clone()),
            ItemProp::ChoiceList => PropValue::List(self.choice.clone()),
            ItemProp::RowFilter => PropValue::Value(self.row_filter.clone()),
            ItemProp::Period => PropValue::Period(self.period.clone()),
            ItemProp::Representation => PropValue::Text(self.representation.clone()),
            ItemProp::Collapsed => PropValue::Bool(self.collapsed),
        }
    }

    fn set(&mut self, p: ItemProp, v: PropValue) -> Result<(), String> {
        match (p, v) {
            (ItemProp::Visible, PropValue::Bool(b)) => self.visible = b,
            (ItemProp::Enabled, PropValue::Bool(b)) => self.enabled = b,
            (ItemProp::ReadOnly, PropValue::Bool(b)) => self.read_only = b,
            (ItemProp::Check, PropValue::Bool(b)) => self.check = b,
            (ItemProp::Title, PropValue::Text(t)) => {
                self.title = t;
                self.title_formatted = false;
            }
            (ItemProp::ChoiceList, PropValue::List(l)) => self.choice = l,
            (ItemProp::RowFilter, PropValue::Value(v)) => self.row_filter = v,
            (ItemProp::Period, PropValue::Period(p)) => self.period = p,
            (ItemProp::Representation, PropValue::Text(r)) => self.representation = r,
            (ItemProp::Collapsed, PropValue::Bool(b)) => self.collapsed = b,
            (p, v) => {
                return Err(format!(
                    "{}: not a value of the property: {v:?}",
                    p.name_ru()
                ));
            }
        }
        Ok(())
    }

    fn sent_as(&self, p: ItemProp) -> Option<Option<&'static str>> {
        let kind = self.kind.as_deref();
        let data = match (self.tag.as_str(), kind) {
            ("field", Some("InputField")) => Some("inputData"),
            ("field", Some("LabelField")) => Some("textData"),
            ("decoration", Some("Label")) => Some("textData"),
            ("group" | "table" | "button", _) => None,
            _ => return None,
        };
        let fits = match p {
            ItemProp::Visible | ItemProp::Enabled | ItemProp::Title => true,
            ItemProp::ReadOnly => matches!(self.tag.as_str(), "field" | "table"),
            ItemProp::Check => self.tag == "button",
            ItemProp::ChoiceList => self.tag == "field" && kind == Some("InputField"),
            ItemProp::RowFilter | ItemProp::Period | ItemProp::Representation => {
                self.tag == "table"
            }
            ItemProp::Collapsed => self.tag == "group" && kind == Some("UsualGroup"),
        };
        fits.then_some(data)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemProp {
    Visible,
    Enabled,
    ReadOnly,
    Title,
    Check,
    ChoiceList,
    RowFilter,
    Period,
    Representation,
    Collapsed,
}

impl ItemProp {
    pub fn name_ru(self) -> &'static str {
        match self {
            ItemProp::Visible => "Видимость",
            ItemProp::Enabled => "Доступность",
            ItemProp::ReadOnly => "ТолькоПросмотр",
            ItemProp::Title => "Заголовок",
            ItemProp::Check => "Пометка",
            ItemProp::ChoiceList => "СписокВыбора",
            ItemProp::RowFilter => "ОтборСтрок",
            ItemProp::Period => "Период",
            ItemProp::Representation => "Отображение",
            ItemProp::Collapsed => "Скрыта",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    Bool(bool),
    Text(Option<String>),
    List(ValueList),
    Value(Option<Value>),
    Period(Option<crate::dlist::TablePeriod>),
}

#[derive(Debug, Clone, PartialEq)]
#[allow(
    clippy::large_enum_variant,
    reason = "a run has few events; the values of a change are read where they are"
)]
pub enum ItemEvent {
    Changed {
        item: String,
        property: String,
        before: PropValue,
        after: PropValue,
        by_server: bool,
        sent: bool,
    },
    Created {
        item: String,
        tag: Option<String>,
        kind: Option<String>,
        parent: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TableCurrent {
    pub id: i64,
    pub row: Option<Value>,
    pub column: Option<String>,
    pub selected: Vec<Value>,
    pub expanded: Vec<Value>,
    pub record: Option<crate::dlist::RecordKey>,
    pub group: Option<crate::dlist::GroupKey>,
    pub filtered_rows: Option<Vec<i64>>,
}

fn tree_roots_as_refs(current: &mut Current, root_ref: impl Fn(i64) -> Option<crate::value::Ref>) {
    for t in &mut current.tables {
        if t.row != Some(Value::Undefined) {
            continue;
        }
        let Some(r) = root_ref(t.id) else {
            continue;
        };
        t.row = Some(Value::Ref(r.clone()));
        for v in &mut t.selected {
            if *v == Value::Undefined {
                *v = Value::Ref(r.clone());
            }
        }
    }
}

fn tree_roots_of(current: &Current, shows_root: impl Fn(i64) -> bool) -> Vec<i64> {
    current
        .tables
        .iter()
        .filter(|t| matches!(&t.row, Some(Value::Ref(r)) if r.is_empty()))
        .filter(|t| shows_root(t.id))
        .map(|t| t.id)
        .collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct ListRow {
    pub key: Option<Value>,
    pub folder: bool,
    pub cells: Vec<(String, String, Option<Value>)>,
    pub up: bool,
    pub record: Option<crate::dlist::RecordKey>,
    pub type_infos: Vec<Option<crate::dlist::CellTypeInfo>>,
    pub group: Option<crate::dlist::GroupKey>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClickedPages {
    pub pages: Vec<(i64, String)>,
    pub current: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Current {
    pub item: Option<i64>,
    pub pages: Vec<(i64, String)>,
    pub tables: Vec<TableCurrent>,
    pub areas: Vec<(i64, String)>,
    pub texts: Vec<(i64, String)>,
}

impl Current {
    pub fn table(&self, id: i64) -> Option<&TableCurrent> {
        self.tables.iter().find(|t| t.id == id)
    }

    pub fn table_mut(&mut self, id: i64) -> &mut TableCurrent {
        if let Some(i) = self.tables.iter().position(|t| t.id == id) {
            return &mut self.tables[i];
        }
        self.tables.push(TableCurrent {
            id,
            ..TableCurrent::default()
        });
        let last = self.tables.len() - 1;
        &mut self.tables[last]
    }

    pub fn page(&self, pages: i64) -> Option<&str> {
        self.pages
            .iter()
            .find(|(g, _)| *g == pages)
            .map(|(_, p)| p.as_str())
    }

    pub fn set_page(&mut self, pages: i64, page: String) {
        match self.pages.iter_mut().find(|(g, _)| *g == pages) {
            Some(x) => x.1 = page,
            None => self.pages.push((pages, page)),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Raw(String),
    M {
        attrs: Vec<(String, String)>,
        inner: String,
    },
    G(i64),
    F(i64),
    Text(i64),
    T {
        id: i64,
        attrs: Vec<(String, String)>,
        rest: Vec<(String, String)>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Dd {
    parts: Vec<Part>,
    pub(super) current: Current,
}

fn local<'a>(n: &Node<'a, '_>) -> &'a str {
    n.tag_name().name()
}

fn plain_attrs(n: Node, skip: &str) -> Vec<(String, String)> {
    n.attributes()
        .filter(|a| a.namespace().is_none() && a.name() != skip)
        .map(|a| (a.name().to_string(), a.value().to_string()))
        .collect()
}

const M_ATTRS: &[&str] = &[
    "mdf", "dl", "cba", "coc", "cc", "ce", "fsff", "spm", "rbt", "mn", "dsbl", "fpupg", "clpschg",
    "rrvm", "ncrrw", "rrw",
];

const T_CHILDREN: &[&str] = &[
    "cr", "cp", "cf", "srs", "ers", "dlp", "sbl", "lem", "icpd", "sbcpd", "stcpd",
];

fn schema_place(order: &[&str], name: &str) -> usize {
    order.iter().position(|n| *n == name).unwrap_or(order.len())
}

fn attrs_text(attrs: &[(String, String)]) -> String {
    attrs
        .iter()
        .map(|(k, v)| format!(" {k}=\"{}\"", escape_attr(v)))
        .collect()
}

fn values_of(n: Node) -> Option<Vec<Value>> {
    n.children()
        .filter(|c| c.is_element() && local(c) == "Value")
        .map(|c| xml::typed_value(c, None).ok())
        .collect()
}

fn values_xml(elem: &str, values: &[Value]) -> String {
    if values.is_empty() {
        return String::new();
    }
    let inner: String = values
        .iter()
        .filter_map(|v| xml::value_element("v8:Value", v).ok())
        .collect();
    format!("<{elem}>{inner}</{elem}>")
}

fn id_of(n: Node, name: &str) -> Option<i64> {
    n.attribute(name).and_then(|v| v.parse().ok())
}

impl Dd {
    pub(super) fn m_attr(&self, name: &str) -> Option<&str> {
        self.parts.iter().find_map(|p| match p {
            Part::M { attrs, .. } => attrs
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str()),
            _ => None,
        })
    }

    pub(super) fn locked(&self) -> Option<bool> {
        self.parts
            .iter()
            .any(|p| matches!(p, Part::M { .. }))
            .then(|| self.m_attr("dl") == Some("true"))
    }

    pub(super) fn read(dd: Node) -> Dd {
        Dd::read_typed(dd, &[])
    }

    pub(super) fn read_typed(dd: Node, types: &[crate::metadata::MdType]) -> Dd {
        let mut parts = Vec::new();
        let mut current = Current::default();
        for c in dd.children().filter(|c| c.is_element()) {
            match local(&c) {
                "m" => {
                    current.item = id_of(c, "ce");
                    parts.push(Part::M {
                        attrs: plain_attrs(c, "ce"),
                        inner: c
                            .children()
                            .filter(|x| x.is_element())
                            .map(raw_of)
                            .collect(),
                    });
                }
                "f" if c.attributes().count() == 1
                    && c.children().filter(|x| x.is_element()).count() == 1
                    && c.children()
                        .find(|x| x.is_element())
                        .is_some_and(|x| local(&x) == "msa") =>
                {
                    match (
                        id_of(c, "id"),
                        c.children().find(|x| x.is_element()).and_then(|x| x.text()),
                    ) {
                        (Some(id), Some(msa)) => {
                            current.areas.push((id, msa.to_string()));
                            parts.push(Part::F(id));
                        }
                        _ => parts.push(Part::Raw(raw_of(c))),
                    }
                }
                "f" if c.attributes().count() == 1
                    && c.children().filter(|x| x.is_element()).count() == 1
                    && c.children()
                        .find(|x| x.is_element())
                        .is_some_and(|x| local(&x) == "tfs") =>
                {
                    let text = c
                        .children()
                        .find(|x| x.is_element())
                        .map(|x| x.text().unwrap_or("").to_string());
                    match (id_of(c, "id"), text) {
                        (Some(id), Some(text)) => {
                            current.texts.push((id, text));
                            parts.push(Part::Text(id));
                        }
                        _ => parts.push(Part::Raw(raw_of(c))),
                    }
                }
                "g" => match (id_of(c, "id"), c.attribute("cp")) {
                    (Some(id), Some(cp)) => {
                        current.set_page(id, cp.to_string());
                        parts.push(Part::G(id));
                    }
                    _ => parts.push(Part::Raw(raw_of(c))),
                },
                "t" => {
                    let Some(id) = id_of(c, "id") else {
                        parts.push(Part::Raw(raw_of(c)));
                        continue;
                    };
                    let mut t = TableCurrent {
                        id,
                        ..TableCurrent::default()
                    };
                    let mut rest = Vec::new();
                    for x in c.children().filter(|x| x.is_element()) {
                        let name = local(&x);
                        let read = match name {
                            "cr" => match record_key_of(x, types) {
                                Some(k) => {
                                    t.record = Some(k);
                                    Some(())
                                }
                                None => xml::typed_value(x, None).ok().map(|v| t.row = Some(v)),
                            },
                            "cf" => {
                                t.column = x.text().map(str::to_string);
                                Some(())
                            }
                            "srs" => values_of(x).map(|v| t.selected = v),
                            "ers" => values_of(x).map(|v| t.expanded = v),
                            _ => None,
                        };
                        if read.is_none() {
                            rest.push((name.to_string(), raw_of(x)));
                        }
                    }
                    current.tables.push(t);
                    parts.push(Part::T {
                        id,
                        attrs: plain_attrs(c, "id"),
                        rest,
                    });
                }
                _ => parts.push(Part::Raw(raw_of(c))),
            }
        }
        Dd { parts, current }
    }

    pub(super) fn keep_records(&mut self, prev: &Dd) {
        for t in &mut self.current.tables {
            if t.row.is_some() || t.record.is_some() || t.group.is_some() {
                continue;
            }
            let Some(p) = prev.current.tables.iter().find(|p| p.id == t.id) else {
                continue;
            };
            if p.row.is_some() {
                continue;
            }
            t.record = p.record.clone();
            t.group = p.group.clone();
        }
    }

    pub(super) fn preserve_missing_tables(&mut self, prev: Dd) {
        let mut prev_parts = prev.parts;
        for t in prev.current.tables {
            if self.current.tables.iter().any(|cur| cur.id == t.id) {
                continue;
            }
            let tid = t.id;
            self.current.tables.push(t);
            if let Some(pos) = prev_parts
                .iter()
                .position(|p| matches!(p, Part::T { id, .. } if *id == tid))
            {
                self.parts.push(prev_parts.remove(pos));
            } else {
                self.parts.push(Part::T {
                    id: tid,
                    attrs: Vec::new(),
                    rest: Vec::new(),
                });
            }
        }
    }

    pub(super) fn preserve_missing_pages(&mut self, prev: &Dd) {
        for (g, page) in &prev.current.pages {
            if self.current.pages.iter().any(|(id, _)| id == g) {
                continue;
            }
            self.current.pages.push((*g, page.clone()));
            if let Some(part) = prev
                .parts
                .iter()
                .find(|p| matches!(p, Part::G(id) if id == g))
            {
                self.parts.push(part.clone());
            }
        }
    }

    fn table_xml(
        &self,
        t: &TableCurrent,
        attrs: &[(String, String)],
        rest: &[(String, String)],
    ) -> String {
        let mut x = format!("<t id=\"{}\"{}>", t.id, attrs_text(attrs));
        let mut children: Vec<(String, String)> = Vec::new();
        if let Some(r) = &t.row
            && let Ok(v) = xml::value_element("cr", r)
        {
            children.push(("cr".into(), v));
        }
        if let Some(c) = &t.column {
            children.push(("cf".into(), format!("<cf>{}</cf>", escape_text(c))));
        }
        children.push(("srs".into(), values_xml("srs", &t.selected)));
        children.push(("ers".into(), values_xml("ers", &t.expanded)));
        for (name, raw) in rest {
            let set = match name.as_str() {
                "cr" => t.row.is_some(),
                "srs" => !t.selected.is_empty(),
                "ers" => !t.expanded.is_empty(),
                _ => false,
            };
            if !set {
                children.push((name.clone(), raw.clone()));
            }
        }
        children.sort_by_key(|(n, _)| schema_place(T_CHILDREN, n));
        for (_, c) in children {
            x.push_str(&c);
        }
        x.push_str("</t>");
        x
    }

    pub(super) fn text_of(&self, modified: bool, locked: bool) -> String {
        let cur = &self.current;
        let mut out = String::from("<dd>");
        let flags = format!(
            "{}{}",
            if modified { " mdf=\"true\"" } else { "" },
            if locked { " dl=\"true\"" } else { "" }
        );
        let m = |attrs: &[(String, String)], inner: &str| {
            let mut all: Vec<(String, String)> = Vec::new();
            if modified {
                all.push(("mdf".into(), "true".into()));
            }
            if locked {
                all.push(("dl".into(), "true".into()));
            }
            if let Some(c) = cur.item {
                all.push(("ce".into(), c.to_string()));
            }
            all.extend(
                attrs
                    .iter()
                    .filter(|(n, _)| !matches!(n.as_str(), "mdf" | "dl" | "ce" | "clpschg"))
                    .cloned(),
            );
            all.sort_by_key(|(n, _)| schema_place(M_ATTRS, n));
            if inner.is_empty() {
                format!("<m{}/>", attrs_text(&all))
            } else {
                format!("<m{}>{inner}</m>", attrs_text(&all))
            }
        };
        let has_m = self.parts.iter().any(|p| matches!(p, Part::M { .. }));
        let new_pages: Vec<&(i64, String)> = cur
            .pages
            .iter()
            .filter(|(g, _)| !self.parts.contains(&Part::G(*g)))
            .collect();
        let page = |(g, cp): &(i64, String)| format!("<g id=\"{g}\" cp=\"{}\"/>", escape_attr(cp));
        let area = |(id, msa): &(i64, String)| {
            format!("<f id=\"{id}\"><msa>{}</msa></f>", escape_text(msa))
        };
        let new_areas: Vec<&(i64, String)> = cur
            .areas
            .iter()
            .filter(|(id, _)| !self.parts.contains(&Part::F(*id)))
            .collect();
        let text =
            |(id, t): &(i64, String)| format!("<f id=\"{id}\"><tfs>{}</tfs></f>", escape_text(t));
        let new_texts: Vec<&(i64, String)> = cur
            .texts
            .iter()
            .filter(|(id, _)| !self.parts.contains(&Part::Text(*id)))
            .collect();
        if !has_m {
            if cur.item.is_some() || !flags.is_empty() {
                out.push_str(&m(&[], ""));
            }
            out.extend(new_texts.iter().map(|x| text(x)));
            out.extend(new_pages.iter().map(|p| page(p)));
            out.extend(new_areas.iter().map(|a| area(a)));
        }
        for p in &self.parts {
            match p {
                Part::Raw(r) => out.push_str(r),
                Part::M { attrs, inner } => {
                    out.push_str(&m(attrs, inner));
                    out.extend(new_texts.iter().map(|x| text(x)));
                    out.extend(new_pages.iter().map(|p| page(p)));
                    out.extend(new_areas.iter().map(|a| area(a)));
                }
                Part::F(f) => {
                    if let Some(x) = cur.areas.iter().find(|(id, _)| id == f) {
                        out.push_str(&area(x));
                    }
                }
                Part::Text(f) => {
                    if let Some(x) = cur.texts.iter().find(|(id, _)| id == f) {
                        out.push_str(&text(x));
                    }
                }
                Part::G(g) => {
                    if let Some(x) = cur.pages.iter().find(|(id, _)| id == g) {
                        out.push_str(&page(x));
                    }
                }
                Part::T { id, attrs, rest } => {
                    if let Some(t) = cur.table(*id) {
                        out.push_str(&self.table_xml(t, attrs, rest));
                    }
                }
            }
        }
        for t in &cur.tables {
            let known = self
                .parts
                .iter()
                .any(|p| matches!(p, Part::T { id, .. } if *id == t.id));
            if !known {
                out.push_str(&self.table_xml(t, &[], &[]));
            }
        }
        out.push_str("</dd>");
        out
    }
}

fn title_of(n: Node) -> String {
    match n.children().find(|c| c.is_element() && local(c) == "str") {
        Some(s) => s.text().unwrap_or("").to_string(),
        None => n.text().unwrap_or("").to_string(),
    }
}

fn lf_child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().namespace() == Some(NS_LF) && local(c) == name)
}

fn list_type() -> TypeName {
    TypeName::new(NS_CORE, "ValueListType")
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Given {
    sheet_edit: Option<bool>,
    font: Option<Vec<(String, String)>>,
    kind: Option<String>,
    data_path: Option<String>,
    visible: Option<bool>,
    enabled: Option<bool>,
    read_only: Option<bool>,
    check: Option<bool>,
    title: Option<String>,
    title_formatted: bool,
    choice: Option<ValueList>,
    row_filter: Option<Option<Value>>,
    period: Option<Option<crate::dlist::TablePeriod>>,
    choice_folders: Option<bool>,
    min_value: Option<Value>,
    command: Option<String>,
    user_visible: Option<bool>,
    title_location: Option<String>,
    show_title: Option<bool>,
    grouping: Option<String>,
    behavior: Option<String>,
    separation: Option<String>,
    repres: Option<String>,
    tooltip_repres: Option<String>,
    width: Option<u32>,
    hor_stretch: Option<bool>,
    has_back_color: Option<bool>,
    collapsed: Option<bool>,
    single_row: Option<bool>,
    tdp_types: Option<Vec<String>>,
    parts_nowhere: Vec<&'static str>,
}

fn font_attrs(n: Node) -> Vec<(String, String)> {
    n.attributes()
        .filter(|a| a.namespace().is_none())
        .map(|a| {
            let v = a.value();
            let v = match (a.name(), v.starts_with('{'), v.split_once(':')) {
                ("ref", false, Some((prefix, local))) => n
                    .lookup_namespace_uri(Some(prefix))
                    .map_or_else(|| v.to_string(), |ns| format!("{{{ns}}}{local}")),
                _ => v.to_string(),
            };
            (a.name().to_string(), v)
        })
        .collect()
}

fn flag(n: Node, name: &str) -> Option<bool> {
    n.attribute(name).map(|v| v == "true")
}

fn choice_links_of(n: Node) -> Vec<ChoiceParamLink> {
    let Some(l) = lf_child(n, "inputData").and_then(|d| lf_child(d, "choiceParamLinks")) else {
        return Vec::new();
    };
    l.children()
        .filter(|c| c.is_element() && local(c) == "item")
        .map(|i| {
            let text = |name: &str| {
                i.children()
                    .find(|c| c.is_element() && local(c) == name)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .to_string()
            };
            ChoiceParamLink {
                name: text("name"),
                mode: text("mode"),
                web_path: text("webDataPath"),
                path: text("strPath"),
            }
        })
        .collect()
}

fn choice_params_of(n: Node) -> Vec<(String, Value)> {
    let Some(p) = lf_child(n, "inputData").and_then(|d| lf_child(d, "choiceParams")) else {
        return Vec::new();
    };
    p.children()
        .filter(|c| c.is_element() && local(c) == "item")
        .filter_map(|i| {
            let name = i.attribute("name")?.to_string();
            let val_node = i
                .children()
                .find(|c| c.is_element() && local(c) == "value")?;
            let value = xml::typed_value(val_node, None).ok()?;
            Some((name, value))
        })
        .collect()
}

fn given(n: Node) -> Given {
    let choice = lf_child(n, "inputData")
        .and_then(|d| lf_child(d, "valList"))
        .or_else(|| lf_child(n, "radioData").and_then(|d| lf_child(d, "valList")))
        .and_then(|l| match xml::typed_value(l, Some(&list_type())) {
            Ok(Value::ValueList(v)) => Some(v),
            _ => None,
        });
    let row_filter = lf_child(n, "addProps").and_then(|a| {
        a.children()
            .filter(|p| p.is_element() && local(p) == "prop")
            .find(|p| lf_child(*p, "id").and_then(|i| i.text()) == Some(ROW_FILTER))
            .and_then(|p| lf_child(p, "val"))
            .map(|v| match xml::typed_value(v, None) {
                Ok(Value::Undefined) | Err(_) => None,
                Ok(v) => Some(v),
            })
    });
    let period = lf_child(n, "addProps").and_then(|a| {
        a.children()
            .filter(|p| p.is_element() && local(p) == "prop")
            .find(|p| lf_child(*p, "id").and_then(|i| i.text()) == Some(TABLE_PERIOD))
            .map(|p| lf_child(p, "val").and_then(crate::dlist::standard_period))
    });
    let choice_folders = lf_child(n, "inputData")
        .and_then(|d| d.attribute("choice"))
        .map(|c| c == "Folders");
    let min_value = lf_child(n, "inputData")
        .and_then(|d| lf_child(d, "minVal"))
        .and_then(|m| match xml::typed_value(m, None) {
            Ok(v @ Value::Number(_)) => Some(v),
            _ => None,
        });

    Given {
        sheet_edit: lf_child(n, "spereadsheetData").and_then(|d| flag(d, "edit")),
        font: lf_child(n, "fnt").map(font_attrs),
        kind: n.attribute("kind").map(str::to_string),
        data_path: lf_child(n, "propName").and_then(|p| p.text().map(str::to_string)),
        visible: flag(n, "visible"),
        enabled: flag(n, "enabled"),
        read_only: flag(n, "readOnly"),
        check: flag(n, "check"),
        title: lf_child(n, "title").map(title_of),
        title_formatted: lf_child(n, "title")
            .and_then(|t| lf_child(t, "formatted"))
            .is_some_and(|f| f.text() == Some("true")),
        choice,
        row_filter,
        period,
        choice_folders,
        min_value,
        command: lf_child(n, "command").and_then(|c| c.text().map(str::to_string)),
        user_visible: flag(n, "userVisible"),
        title_location: n.attribute("titleLocation").map(str::to_string),
        show_title: lf_child(n, "usualData").and_then(|d| flag(d, "showTitle")),
        grouping: lf_child(n, "usualData")
            .or_else(|| lf_child(n, "pageData"))
            .or_else(|| lf_child(n, "columnsData"))
            .and_then(|d| d.attribute("grouping").map(str::to_string)),
        behavior: lf_child(n, "usualData").and_then(|d| d.attribute("bhv").map(str::to_string)),
        separation: lf_child(n, "usualData")
            .or_else(|| lf_child(n, "pagesData"))
            .and_then(|d| d.attribute("repres").map(str::to_string)),
        repres: n.attribute("repres").map(str::to_string),
        tooltip_repres: n.attribute("tooltipRepres").map(str::to_string),
        width: n.attribute("width").and_then(|v| v.parse().ok()),
        hor_stretch: flag(n, "horStretch"),
        has_back_color: lf_child(n, "usualData")
            .and_then(|d| lf_child(d, "bkClr"))
            .map(|c| {
                let nil = c
                    .attributes()
                    .any(|a| a.name() == "nil" && a.value() == "true");
                !nil && c.text().is_some_and(|t| {
                    let t = t.trim();
                    !t.is_empty() && !t.eq_ignore_ascii_case("auto")
                })
            }),
        collapsed: lf_child(n, "usualData").and_then(|d| flag(d, "collapsed")),
        single_row: n.attribute("rowsSelection").map(|v| v == "SingleRow"),
        tdp_types: lf_child(n, "tdp").map(|tdp| {
            tdp.children()
                .filter(|c| c.is_element() && matches!(local(c), "Type" | "TypeSet"))
                .filter_map(|c| c.text().map(|t| t.trim().to_string()))
                .filter(|t| !t.is_empty())
                .collect()
        }),
        parts_nowhere: if local(&n) == "table" {
            TABLE_NOWHERE
                .iter()
                .filter(|(a, v, _)| n.attribute(*a) == Some(*v))
                .map(|(_, _, tag)| *tag)
                .collect()
        } else {
            Vec::new()
        },
    }
}

const TABLE_NOWHERE: [(&str, &str, &str); 5] = [
    ("commandBarLocation", "None", "autoCommandBar"),
    ("showCommandBar", "false", "autoCommandBar"),
    (
        "searchStringLocation",
        "None",
        "searchStringRepresentationRef",
    ),
    ("viewStatusLocation", "None", "viewStatusRepresentationRef"),
    ("searchControlLocation", "None", "searchControlRef"),
];

#[derive(Debug, Clone, PartialEq)]
pub(super) enum ElemChange {
    Created {
        id: i64,
        parent: Option<i64>,
        anchor: i64,
        name: String,
        class: Option<String>,
    },
    Removed {
        id: i64,
    },
    Moved {
        id: i64,
        parent: Option<i64>,
        anchor: i64,
    },
    Changed {
        id: i64,
        tag: String,
        given: Box<Given>,
    },
    Other {
        id: Option<i64>,
        kind: String,
    },
    Form {
        parts: String,
    },
}

const TABLE_CLASS: &str = "ac6acc42-89af-4e17-aa9a-6ccb93387a95";

const TABLE_PARTS: [(i64, i64, &str, &str); 12] = [
    (1, 0, "contextMenu", "КонтекстноеМеню"),
    (2, 0, "autoCommandBar", "КоманднаяПанель"),
    (3, 0, "extTooltipRef", "РасширеннаяПодсказка"),
    (4, 0, "searchStringRepresentationRef", "СтрокаПоиска"),
    (5, 4, "contextMenuRef", "СтрокаПоискаКонтекстноеМеню"),
    (6, 4, "extTooltipRef", "СтрокаПоискаРасширеннаяПодсказка"),
    (7, 0, "viewStatusRepresentationRef", "СостояниеПросмотра"),
    (8, 7, "contextMenuRef", "СостояниеПросмотраКонтекстноеМеню"),
    (
        9,
        7,
        "extTooltipRef",
        "СостояниеПросмотраРасширеннаяПодсказка",
    ),
    (10, 0, "searchControlRef", "УправлениеПоиском"),
    (11, 10, "contextMenuRef", "УправлениеПоискомКонтекстноеМеню"),
    (
        12,
        10,
        "extTooltipRef",
        "УправлениеПоискомРасширеннаяПодсказка",
    ),
];

pub(super) const MAIN_PROP_VARIANT_MODIFIED: u32 = 14;
pub(super) const MAIN_PROP_USER_SETTINGS_MODIFIED: u32 = 16;
pub(super) const MAIN_PROP_RESULT_VIEW_MODE: u32 = 27;
pub(super) const MAIN_PROP_REPORT_FORM_TYPE: u32 = 7;
pub(super) const MAIN_PROPS_READ: &[u32] = &[
    MAIN_PROP_REPORT_FORM_TYPE,
    8,
    9,
    10,
    11,
    12,
    13,
    15,
    17,
    18,
    19,
    22,
    MAIN_PROP_VARIANT_MODIFIED,
    MAIN_PROP_USER_SETTINGS_MODIFIED,
    MAIN_PROP_RESULT_VIEW_MODE,
];

const NS_ENTERPRISE: &str = "http://v8.1c.ru/8.1/data/enterprise";

fn add_prop_value(v: Node) -> Option<Value> {
    if let Ok(val) = xml::value_of(v) {
        return Some(val);
    }
    let qname = v.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))?;
    let (prefix, local) = qname.split_once(':').unwrap_or(("", qname));
    let ns = v.lookup_namespace_uri(Some(prefix).filter(|p| !p.is_empty()))?;
    let text = v.text().unwrap_or("").trim();
    if ns == NS_LF && local == "ReportFormType" && !text.is_empty() {
        return Some(Value::String(text.to_string()));
    }
    if ns != NS_ENTERPRISE || local != "ReportResultViewMode" {
        return None;
    }
    if text.is_empty() {
        return None;
    }
    Some(Value::SysEnum(TypeName::new(ns, local), text.to_string()))
}

pub(super) fn form_add_prop_values(root: Node, ids: &[u32]) -> Vec<(u32, Value)> {
    let mut out = Vec::new();
    for p in ws_children(root, "elchs")
        .flat_map(|e| e.children())
        .filter(|e| {
            e.is_element()
                && local(e) == "elemcs"
                && e.attribute("type") == Some("3")
                && e.attribute("id") == Some("0")
        })
        .filter_map(|e| e.children().find(|c| c.is_element() && local(c) == "main"))
        .filter_map(|m| {
            m.children()
                .find(|c| c.is_element() && local(c) == "addProps")
        })
        .flat_map(|a| {
            a.children()
                .filter(|c| c.is_element() && local(c) == "prop")
        })
    {
        let Some(id) = p
            .children()
            .find(|c| c.is_element() && local(c) == "id")
            .and_then(|c| c.text())
            .and_then(|t| t.trim().parse::<u32>().ok())
        else {
            continue;
        };
        if !ids.contains(&id) {
            continue;
        }
        let Some(v) = p.children().find(|c| c.is_element() && local(c) == "val") else {
            continue;
        };
        if let Some(val) = add_prop_value(v) {
            if let Some((_, slot)) = out.iter_mut().find(|(k, _)| *k == id) {
                *slot = val;
            } else {
                out.push((id, val));
            }
        }
    }
    out
}

pub(super) fn elements_add_prop_values(body: &[u8], ids: &[u32]) -> Vec<(u32, Value)> {
    let text = xml::value_text(body);
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for p in doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && local(c) == "addProps")
        .flat_map(|a| {
            a.children()
                .filter(|c| c.is_element() && local(c) == "prop")
        })
    {
        let Some(id) = p
            .children()
            .find(|c| c.is_element() && local(c) == "id")
            .and_then(|c| c.text())
            .and_then(|t| t.trim().parse::<u32>().ok())
        else {
            continue;
        };
        if !ids.contains(&id) {
            continue;
        }
        let Some(v) = p.children().find(|c| c.is_element() && local(c) == "val") else {
            continue;
        };
        if let Some(val) = add_prop_value(v) {
            if let Some((_, slot)) = out.iter_mut().find(|(k, _)| *k == id) {
                *slot = val;
            } else {
                out.push((id, val));
            }
        }
    }
    out
}

pub(super) fn main_add_props_elemcs(props: &[(u32, &Value)]) -> String {
    let mut inner = String::new();
    for &(id, val) in props {
        if let Ok(v) = xml::value_element("lf:val", val) {
            inner.push_str(&format!("<lf:prop><lf:id>{id}</lf:id>{v}</lf:prop>"));
        }
    }
    if inner.is_empty() {
        return String::new();
    }
    format!(
        "<lf:elemcs type=\"3\" id=\"0\"><lf:main><lf:addProps>{inner}</lf:addProps></lf:main></lf:elemcs>"
    )
}

pub(super) fn wrap_elchs(inner: &str) -> String {
    if inner.is_empty() {
        return String::new();
    }
    format!("<elchs xmlns:lf=\"{NS_LF}\">{inner}</elchs>")
}

pub(super) fn form_variant_key(root: Node) -> Option<String> {
    ws_children(root, "elchs")
        .flat_map(|e| e.children())
        .filter(|e| {
            e.is_element()
                && local(e) == "elemcs"
                && e.attribute("type") == Some("3")
                && e.attribute("id") == Some("0")
        })
        .filter_map(|e| e.children().find(|c| c.is_element() && local(c) == "main"))
        .filter_map(|m| {
            m.children()
                .find(|c| c.is_element() && local(c) == "addProps")
        })
        .flat_map(|a| {
            a.children()
                .filter(|c| c.is_element() && local(c) == "prop")
        })
        .filter(|p| {
            p.children()
                .find(|c| c.is_element() && local(c) == "id")
                .and_then(|c| c.text())
                == Some("13")
        })
        .filter_map(|p| {
            let v = p.children().find(|c| c.is_element() && local(c) == "val")?;
            v.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                .is_some_and(|t| t.ends_with(":string"))
                .then(|| v.text().unwrap_or("").to_string())
        })
        .last()
}

pub(super) fn elchs_of(root: Node) -> Vec<ElemChange> {
    let mut out = Vec::new();
    for e in ws_children(root, "elchs").flat_map(|e| e.children()) {
        if !(e.is_element() && local(&e) == "elemcs") {
            continue;
        }
        let id = id_of(e, "id");
        match (e.attribute("type"), id) {
            (Some("0"), Some(id)) => out.push(ElemChange::Created {
                id,
                parent: id_of(e, "pid").filter(|p| *p != 0),
                anchor: id_of(e, "aid").unwrap_or(0),
                name: e.attribute("name").unwrap_or("").to_string(),
                class: e
                    .children()
                    .find(|c| c.is_element() && local(c) == "guid")
                    .and_then(|c| c.text())
                    .map(|t| t.trim().to_string()),
            }),
            (Some("1"), Some(id)) => out.push(ElemChange::Removed { id }),
            (Some("2"), Some(id)) => out.push(ElemChange::Moved {
                id,
                parent: id_of(e, "pid").filter(|p| *p != 0),
                anchor: id_of(e, "aid").unwrap_or(0),
            }),
            (Some("3"), Some(id)) => {
                if let Some(body) = e.children().find(|c| c.is_element()) {
                    if local(&body) == "main" {
                        let other: Vec<&str> = body
                            .children()
                            .filter(|c| c.is_element())
                            .map(|c| local(&c))
                            .filter(|t| !matches!(*t, "formURL" | "addProps" | "title"))
                            .collect();
                        if !other.is_empty() {
                            out.push(ElemChange::Form {
                                parts: other.join(", "),
                            });
                        }
                        continue;
                    }
                    out.push(ElemChange::Changed {
                        id,
                        tag: local(&body).to_string(),
                        given: Box::new(given(body)),
                    });
                }
            }
            (t, id) => out.push(ElemChange::Other {
                id,
                kind: t.unwrap_or("").to_string(),
            }),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Items {
    pub(super) list: Vec<FormItem>,
    journal: Vec<(i64, ItemProp)>,
    multiple: Vec<(String, String)>,
    choice_tables: Vec<i64>,
    choice_links: Vec<(String, Vec<ChoiceParamLink>)>,
    choice_params: Vec<(String, Vec<(String, Value)>)>,
    choice_forms: Vec<(String, String)>,
    nav: Vec<crate::navcmd::NavCommand>,
    lock_mode: Option<String>,
}

const HIERARCHICAL_LIST: &str = "0:ffc5e8d5-40a7-4893-a590-49bd588f9466";
const FORM_LIST: &str = "0:a2b927a1-35af-43e3-af73-4af22ac2c0fa";
const FORM_TREE: &str = "0:0b83270d-7f95-4cdd-93c3-342d7991fed5";
const TBL_LIST: &str = "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc";
const TBL_HIER: &str = "01833a5a-6553-4c49-b445-095018107bb5";
const TBL_TREE: &str = "05468165-f954-45a5-84f2-6641c51f9f23";

pub fn view_mode_command(cmd: &str) -> Option<(Option<i64>, &'static str)> {
    match cmd {
        FORM_LIST => return Some((None, "List")),
        HIERARCHICAL_LIST => return Some((None, "HierarchicalList")),
        FORM_TREE => return Some((None, "Tree")),
        _ => {}
    }
    let (prefix, suffix) = cmd.split_once(':')?;
    let tid = prefix.parse::<i64>().ok()?;
    let mode = match suffix {
        TBL_LIST => "List",
        TBL_HIER => "HierarchicalList",
        TBL_TREE => "Tree",
        _ => return None,
    };
    Some((Some(tid), mode))
}

fn sync_view_mode_checks(items: &mut [FormItem], main_attr: Option<&str>) {
    let main_table_repres: String = items
        .iter()
        .find(|i| {
            i.tag == "table"
                && main_attr
                    .is_some_and(|m| i.data_path.as_deref().is_some_and(|p| same_name(p, m)))
        })
        .or_else(|| items.iter().find(|i| i.tag == "table" && i.default_item))
        .or_else(|| items.iter().find(|i| i.tag == "table"))
        .and_then(|t| t.representation.clone())
        .unwrap_or_else(|| "HierarchicalList".to_string());
    let table_repres: Vec<(i64, String)> = items
        .iter()
        .filter(|i| i.tag == "table")
        .map(|t| {
            (
                t.id,
                t.representation
                    .clone()
                    .unwrap_or_else(|| "HierarchicalList".to_string()),
            )
        })
        .collect();
    for item in items.iter_mut() {
        let Some((target, btn_mode)) = item.command.as_deref().and_then(view_mode_command) else {
            continue;
        };
        let active = match target {
            None => main_table_repres.as_str(),
            Some(tid) => match table_repres.iter().find(|(id, _)| *id == tid) {
                Some((_, r)) => r.as_str(),
                None => {
                    item.check = false;
                    continue;
                }
            },
        };
        item.check = btn_mode == active;
    }
}

const ADDITIONS: [&str; 6] = [
    "searchStringRepresentationRef",
    "viewStatusRepresentationRef",
    "searchControlRef",
    "searchStringRepresentation",
    "viewStatusRepresentation",
    "searchControl",
];

const FULL_ADDITIONS: [(&str, &str); 3] = [
    (
        "searchStringRepresentation",
        "searchStringRepresentationRef",
    ),
    ("viewStatusRepresentation", "viewStatusRepresentationRef"),
    ("searchControl", "searchControlRef"),
];

pub(super) fn read_elements(body: &[u8]) -> Result<Items, String> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if root.tag_name().namespace() != Some(NS_WS) {
        return Err(format!("the root is <{}>", root.tag_name().name()));
    }
    let mut list = Vec::new();
    let mut multiple = Vec::new();
    let mut choice_tables = Vec::new();
    let mut choice_links = Vec::new();
    let mut choice_params = Vec::new();
    let mut choice_forms = Vec::new();
    for n in root.descendants() {
        if !(n.is_element()
            && n.tag_name().namespace() == Some(NS_LF)
            && ITEM_TAGS.contains(&local(&n)))
        {
            continue;
        }
        let (Some(id), Some(name)) = (id_of(n, "id"), n.attribute("name")) else {
            continue;
        };
        if n.ancestors()
            .any(|a| a.is_element() && local(&a) == "navigator")
        {
            continue;
        }
        let mut parent = None;
        let mut predefined = false;
        for a in n.ancestors().skip(1).filter(|a| a.is_element()) {
            if a.tag_name().namespace() != Some(NS_LF) {
                continue;
            }
            if local(&a) == "predefined" {
                predefined = true;
                if let Some(r) = a
                    .children()
                    .find(|c| c.is_element() && *c != n && ADDITIONS.contains(&local(c)))
                {
                    parent = id_of(r, "id");
                    break;
                }
            } else if ITEM_TAGS.contains(&local(&a)) && a.attribute("name").is_some() {
                parent = id_of(a, "id");
                predefined |= FULL_ADDITIONS.iter().any(|(full, _)| *full == local(&a));
                break;
            }
        }
        if let Some(c) = lf_child(n, "inputData")
            .and_then(|d| lf_child(d, "multipleValueDataPathName"))
            .and_then(|c| c.text())
        {
            multiple.push((name.to_string(), c.to_string()));
        }
        if local(&n) == "table" && n.attribute("choiceMode") == Some("true") {
            choice_tables.push(id);
        }
        let links = choice_links_of(n);
        if !links.is_empty() {
            choice_links.push((name.to_string(), links));
        }
        let cparams = choice_params_of(n);
        if !cparams.is_empty() {
            choice_params.push((name.to_string(), cparams));
        }
        if let Some(f) = lf_child(n, "inputData")
            .and_then(|d| lf_child(d, "choiceFormId"))
            .and_then(|c| c.text())
        {
            choice_forms.push((name.to_string(), f.trim().to_string()));
        }
        let tag = FULL_ADDITIONS
            .iter()
            .find(|(full, _)| *full == local(&n))
            .map_or(local(&n), |(_, r)| r);
        let mut item = FormItem::new(id, name.to_string(), tag.to_string());
        item.parent = parent;
        item.predefined = predefined;
        item.org = n.attribute("org").map(str::to_string);
        item.plcm = n.attribute("plcm").map(str::to_string);
        item.format = ["textData", "inputData"]
            .into_iter()
            .filter_map(|d| lf_child(n, d))
            .find_map(|d| d.attribute("format"))
            .filter(|f| !f.is_empty())
            .map(str::to_string);
        item.command_param = lf_child(n, "commandParam")
            .filter(|c| {
                c.attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with(":UUID"))
            })
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string());
        item.command_type = lf_child(n, "commandParam")
            .filter(|c| {
                c.attributes()
                    .any(|a| a.name() == "type" && a.value().ends_with(":TypeDescription"))
            })
            .and_then(|c| {
                let mut types = c
                    .children()
                    .filter(|t| t.is_element() && t.tag_name().name() == "Type");
                let one = types.next()?;
                types.next().is_none().then_some(one)
            })
            .and_then(|t| t.text())
            .map(|t| t.trim().rsplit(':').next().unwrap_or_default().to_string());
        if local(&n) == "addition" {
            item.source = lf_child(n, "source")
                .and_then(|s| lf_child(s, "elementId"))
                .and_then(|e| e.text())
                .and_then(|t| t.trim().parse().ok());
        }
        apply_given(&mut item, &given(n));
        if item.kind.as_deref() == Some("SpreadsheetDocumentField") && item.sheet_edit.is_none() {
            item.sheet_edit = Some(false);
        }
        item.default_item = n.attribute("defItem") == Some("true");
        item.auto_insert = local(&n) == "table" && n.attribute("autoInsert") == Some("true");
        item.change_row_order =
            local(&n) != "table" || n.attribute("changeRowOrder") != Some("false");
        item.skip_on_input = n.attribute("skipOnInput") == Some("true");
        item.skip_on_input_off = n.attribute("skipOnInput") == Some("false");
        list.push(item);
    }
    if list.is_empty() {
        return Err("no items".to_string());
    }
    sync_view_mode_checks(&mut list, None);
    if root.attribute("showCommandBar") == Some("false") {
        for item in list
            .iter_mut()
            .filter(|i| i.tag == "autoCommandBar" && i.parent.is_none())
        {
            item.placed_nowhere = true;
        }
    }
    let nowhere: Vec<(i64, &str)> = doc
        .descendants()
        .filter(|n| n.is_element() && local(n) == "table")
        .filter_map(|n| {
            let id = n.attribute("id")?.parse::<i64>().ok()?;
            Some(
                [
                    ("commandBarLocation", "None", "autoCommandBar"),
                    ("showCommandBar", "false", "autoCommandBar"),
                    (
                        "searchStringLocation",
                        "None",
                        "searchStringRepresentationRef",
                    ),
                    ("viewStatusLocation", "None", "viewStatusRepresentationRef"),
                    ("searchControlLocation", "None", "searchControlRef"),
                ]
                .into_iter()
                .filter(move |(a, v, _)| n.attribute(*a) == Some(*v))
                .map(move |(_, _, tag)| (id, tag)),
            )
        })
        .flatten()
        .collect();
    for item in &mut list {
        if let Some(p) = item.parent
            && nowhere.iter().any(|(t, tag)| *t == p && item.tag == *tag)
        {
            item.placed_nowhere = true;
        }
    }
    Ok(Items {
        list,
        journal: Vec::new(),
        multiple,
        choice_tables,
        choice_links,
        choice_params,
        choice_forms,
        nav: crate::navcmd::navigator_commands(root),
        lock_mode: root.attribute("lockMode").map(str::to_string),
    })
}

fn effectively_visible(items: &[FormItem], id: i64) -> bool {
    let mut cur = Some(id);
    while let Some(cid) = cur {
        let Some(it) = items.iter().find(|x| x.id == cid) else {
            return false;
        };
        if !it.visible {
            return false;
        }
        cur = it.parent;
    }
    true
}

fn item_laid_out(it: &FormItem, layout: Option<&super::FormLayout>) -> bool {
    it.created
        || !matches!(it.tag.as_str(), "field" | "table" | "searchControlRef")
        || layout.is_none_or(|l| l.shows(&it.name))
}

fn bar_shows_laid_out_button(
    items: &[FormItem],
    bar: &FormItem,
    layout: Option<&super::FormLayout>,
) -> bool {
    items.iter().any(|c| {
        c.parent == Some(bar.id)
            && c.visible
            && match c.tag.as_str() {
                "button" => c.created || layout.is_none_or(|l| l.shows(&c.name)),
                "group" => {
                    (c.kind.as_deref() == Some("Popup")
                        && (c.created || layout.is_none_or(|l| l.shows(&c.name))))
                        || bar_shows_laid_out_button(items, c, layout)
                }
                "addition" => bar_shows_laid_out_button(items, c, layout),
                _ => false,
            }
    })
}

pub fn current_item_valid(items: &[FormItem], layout: Option<&super::FormLayout>, id: i64) -> bool {
    let Some(it) = items.iter().find(|i| i.id == id) else {
        return false;
    };
    effectively_visible(items, id) && it.enabled && !it.placed_nowhere && item_laid_out(it, layout)
}

pub fn first_input(items: &[FormItem], layout: Option<&super::FormLayout>) -> Option<i64> {
    items
        .iter()
        .find(|i| {
            let input = match i.tag.as_str() {
                "table" => true,
                "field" => matches!(i.kind.as_deref(), Some("InputField" | "CheckBoxField")),
                _ => false,
            };
            let laid_out = item_laid_out(i, layout);
            input
                && laid_out
                && i.visible
                && i.enabled
                && !i.predefined
                && !i.placed_nowhere
                && effectively_visible(items, i.id)
        })
        .map(|i| i.id)
}

pub fn bar_shows_button(items: &[FormItem], bar: &FormItem) -> bool {
    items.iter().any(|c| {
        c.parent == Some(bar.id)
            && c.visible
            && match c.tag.as_str() {
                "button" => true,
                "group" => c.kind.as_deref() == Some("Popup") || bar_shows_button(items, c),
                "addition" => bar_shows_button(items, c),
                _ => false,
            }
    })
}

pub fn command_bar_alone(items: &[FormItem], layout: Option<&super::FormLayout>) -> Option<i64> {
    let bar = items.iter().find(|i| {
        i.tag == "autoCommandBar"
            && i.parent.is_none()
            && i.visible
            && i.enabled
            && !i.placed_nowhere
    })?;
    let parent = |id: i64| items.iter().find(|i| i.id == id).and_then(|i| i.parent);
    let in_bar = |id: i64| {
        let mut up = parent(id);
        while let Some(p) = up {
            if p == bar.id {
                return true;
            }
            up = parent(p);
        }
        false
    };
    let shown: Vec<&FormItem> = items
        .iter()
        .filter(|i| {
            let laid_out = item_laid_out(i, layout);
            i.visible && laid_out && !i.predefined && i.id != bar.id
        })
        .collect();
    (!shown.is_empty() && shown.iter().all(|i| in_bar(i.id))).then_some(bar.id)
}

pub fn initial_current(
    items: &[FormItem],
    layout: Option<&super::FormLayout>,
    pages: &[(i64, String)],
) -> Option<i64> {
    if let Some(l) = layout {
        let order = l.tab_order();
        if !order.is_empty() {
            let post_show = !order
                .iter()
                .filter_map(|n| items.iter().find(|i| i.name == *n))
                .any(|i| !in_pages(items, i) && takes_focus(items, i, l, pages, false));
            return order
                .iter()
                .filter_map(|n| items.iter().find(|i| i.name == *n))
                .find(|i| takes_focus(items, i, l, pages, post_show))
                .map(|i| i.id);
        }
    }
    if let Some(id) = first_input(items, layout) {
        return Some(id);
    }
    if let Some(id) = command_bar_alone(items, layout) {
        return Some(id);
    }
    items
        .iter()
        .find(|i| {
            if !i.visible || !i.enabled || i.placed_nowhere || !effectively_visible(items, i.id) {
                return false;
            }
            match i.tag.as_str() {
                "autoCommandBar" => {
                    i.parent.is_none()
                        && (i.created || layout.is_none_or(|l| l.shows(&i.name)))
                        && bar_shows_laid_out_button(items, i, layout)
                }
                "group" if i.kind.as_deref() == Some("CommandBar") => {
                    (i.created || layout.is_none_or(|l| l.shows(&i.name)))
                        && bar_shows_laid_out_button(items, i, layout)
                }
                "decoration"
                    if i.kind.as_deref() == Some("Label") && i.title_formatted && !i.predefined =>
                {
                    i.created || layout.is_none_or(|l| l.shows(&i.name))
                }
                _ => false,
            }
        })
        .map(|i| i.id)
}

fn in_pages(items: &[FormItem], it: &FormItem) -> bool {
    let mut cur = it.parent;
    while let Some(pid) = cur {
        let Some(p) = items.iter().find(|i| i.id == pid) else {
            break;
        };
        if p.kind.as_deref() == Some("Pages") {
            return true;
        }
        cur = p.parent;
    }
    false
}

fn takes_focus(
    items: &[FormItem],
    it: &FormItem,
    layout: &super::FormLayout,
    pages: &[(i64, String)],
    post_show: bool,
) -> bool {
    if (it.predefined && it.tag != "autoCommandBar")
        || it.placed_nowhere
        || !effectively_visible(items, it.id)
    {
        return false;
    }
    let by_id = |id: i64| items.iter().find(|i| i.id == id);
    let mut up = Some(it);
    while let Some(x) = up {
        if !x.enabled {
            return false;
        }
        let parent = x.parent.and_then(by_id);
        if x.id != it.id
            && (x.tag == "autoCommandBar"
                || matches!(x.kind.as_deref(), Some("CommandBar" | "ContextMenu")))
        {
            return false;
        }
        if x.kind.as_deref() == Some("Page")
            && let Some(p) = parent
            && p.kind.as_deref() == Some("Pages")
        {
            let current = pages
                .iter()
                .find(|(g, _)| *g == p.id)
                .map(|(_, n)| n.as_str())
                .or_else(|| {
                    items
                        .iter()
                        .find(|c| {
                            c.parent == Some(p.id) && c.kind.as_deref() == Some("Page") && c.visible
                        })
                        .map(|c| c.name.as_str())
                });
            if current != Some(x.name.as_str()) {
                return false;
            }
        }
        up = parent;
    }
    match it.tag.as_str() {
        "table" => true,
        "field" => matches!(it.kind.as_deref(), Some("InputField" | "CheckBoxField")),
        "button" => true,
        "autoCommandBar" => bar_shows_laid_out_button(items, it, Some(layout)),
        "group" if it.kind.as_deref() == Some("CommandBar") => {
            bar_shows_laid_out_button(items, it, Some(layout))
        }
        "decoration" => match it.kind.as_deref() {
            Some("Label") => true,
            Some("Picture") => {
                layout.hyperlink_images.contains(&it.name)
                    || (post_show && layout.loaded_images.contains(&it.name))
            }
            _ => false,
        },
        _ => false,
    }
}

impl Items {
    pub(super) fn choice_mode(&self, id: i64) -> bool {
        self.choice_tables.contains(&id)
    }

    pub(super) fn multiple_values(&self, item: &str) -> Option<&str> {
        self.multiple
            .iter()
            .find(|(i, _)| i == item)
            .map(|(_, c)| c.as_str())
    }
}

fn apply_given(item: &mut FormItem, g: &Given) {
    if let Some(f) = &g.font {
        item.font = Some(f.clone());
    }
    if let Some(v) = g.sheet_edit {
        item.sheet_edit = Some(v);
    }
    if let Some(k) = &g.kind {
        if item.kind.as_deref().is_some_and(|old| old != k) {
            item.separation = None;
        }
        item.kind = Some(k.clone());
    }
    if let Some(p) = &g.data_path {
        item.data_path = Some(p.clone());
    }
    if let Some(v) = g.visible {
        item.visible = v;
    }
    if let Some(v) = g.enabled {
        item.enabled = v;
    }
    if let Some(v) = g.read_only {
        item.read_only = v;
    }
    if let Some(v) = g.check {
        item.check = v;
    }
    if let Some(t) = &g.title {
        item.title = Some(t.clone());
        item.title_formatted = g.title_formatted;
    }
    if let Some(c) = &g.choice {
        item.choice = c.clone();
    }
    if let Some(f) = &g.row_filter {
        item.row_filter = f.clone();
    }
    if let Some(p) = &g.period {
        item.period = Some(p.clone().unwrap_or_else(crate::dlist::TablePeriod::none));
    }
    if let Some(f) = g.choice_folders {
        item.choice_folders = f;
    }
    if let Some(m) = &g.min_value {
        item.min_value = Some(m.clone());
    }

    if let Some(c) = &g.command {
        item.command = Some(c.clone());
    }
    if let Some(v) = g.user_visible {
        item.user_visible = Some(v);
    }
    for (to, from) in [
        (&mut item.title_location, &g.title_location),
        (&mut item.grouping, &g.grouping),
        (&mut item.behavior, &g.behavior),
        (&mut item.separation, &g.separation),
    ] {
        if let Some(v) = from {
            *to = Some(v.clone());
        }
    }
    if let Some(v) = g.show_title {
        item.show_title = Some(v);
    }
    if let Some(t) = &g.tdp_types {
        item.tdp_types = t.clone();
    }
    if let Some(v) = g.single_row {
        item.single_row = v;
    }
    if let Some(r) = &g.repres {
        item.representation = Some(r.clone());
    }
    if let Some(r) = &g.tooltip_repres {
        item.tooltip_repres = Some(r.clone());
    }
    if let Some(w) = g.width {
        item.width = Some(w);
    }
    if let Some(h) = g.hor_stretch {
        item.hor_stretch = Some(h);
    }
    if let Some(b) = g.has_back_color {
        item.has_back_color = b;
    }
    if let Some(v) = g.collapsed {
        item.collapsed = v;
    }
}

const PROPS: [ItemProp; 10] = [
    ItemProp::Visible,
    ItemProp::Enabled,
    ItemProp::ReadOnly,
    ItemProp::Title,
    ItemProp::Check,
    ItemProp::ChoiceList,
    ItemProp::RowFilter,
    ItemProp::Period,
    ItemProp::Representation,
    ItemProp::Collapsed,
];

impl Items {
    pub(super) fn get(&self, id: i64) -> Option<&FormItem> {
        self.list.iter().find(|i| i.id == id)
    }

    pub(super) fn by_name(&self, name: &str) -> Option<&FormItem> {
        self.list.iter().find(|i| same_name(&i.name, name))
    }

    fn shown_page(&self, current: &Current, group: i64) -> Option<&FormItem> {
        match current.page(group) {
            Some(n) => self
                .list
                .iter()
                .find(|p| p.parent == Some(group) && p.name == n),
            None => self.list.iter().find(|p| {
                p.parent == Some(group) && p.kind.as_deref() == Some("Page") && p.visible
            }),
        }
    }

    fn left_page(&self, before: &Current, now: &Current) -> Option<i64> {
        if now.item.is_some() {
            return None;
        }
        let held = before.item?;
        self.list
            .iter()
            .filter(|g| g.kind.as_deref() == Some("Pages"))
            .find(
                |g| match (self.shown_page(before, g.id), self.shown_page(now, g.id)) {
                    (Some(old), Some(new)) => old.id != new.id && self.within(held, old.id),
                    _ => false,
                },
            )
            .map(|g| g.id)
    }

    fn within(&self, id: i64, under: i64) -> bool {
        let mut at = self.get(id);
        for _ in 0..=self.list.len() {
            let Some(i) = at else { return false };
            if i.id == under {
                return true;
            }
            at = i.parent.and_then(|p| self.get(p));
        }
        false
    }

    fn clicked_current(&self, name: &str) -> Option<i64> {
        let it = self.by_name(name)?;
        if it.tag != "button" {
            return None;
        }
        let it = if matches!(it.kind.as_deref(), Some("UsualButton" | "Hyperlink")) {
            it
        } else {
            let menu = it
                .parent
                .and_then(|p| self.get(p))
                .filter(|m| m.tag == "contextMenu")?;
            menu.parent
                .and_then(|p| self.get(p))
                .filter(|t| t.tag == "table")?
        };
        let mut at = Some(it);
        for _ in 0..=self.list.len() {
            let Some(i) = at else {
                return Some(it.id);
            };
            if !i.visible || !i.enabled {
                return None;
            }
            at = i.parent.and_then(|p| self.get(p));
        }
        None
    }

    fn changed_current(&self, name: &str) -> Option<(i64, Vec<(i64, String)>)> {
        let it = self.by_name(name)?;
        if it.tag != "field" {
            return None;
        }
        let mut pages = Vec::new();
        let mut at = Some(it);
        for _ in 0..=self.list.len() {
            let Some(i) = at else {
                return Some((it.id, pages));
            };
            if !i.visible || !i.enabled {
                return None;
            }
            if i.kind.as_deref() == Some("Page")
                && let Some(group) = i.parent
            {
                pages.push((group, i.name.clone()));
            }
            at = i.parent.and_then(|p| self.get(p));
        }
        None
    }

    fn name(&self, id: Option<i64>) -> Option<String> {
        id.and_then(|i| self.get(i)).map(|i| i.name.clone())
    }

    fn end_of_parent(&self, parent: Option<i64>) -> usize {
        let Some(p) = parent else {
            return self.list.len();
        };
        let Some(pi) = self.list.iter().position(|i| i.id == p) else {
            return self.list.len();
        };
        let under = |i: &FormItem| {
            let mut up = i.parent;
            while let Some(x) = up {
                if x == p {
                    return true;
                }
                up = self.list.iter().find(|j| j.id == x).and_then(|j| j.parent);
            }
            false
        };
        pi + 1 + self.list[pi + 1..].iter().take_while(|i| under(i)).count()
    }

    fn first_child_of(&self, parent: Option<i64>) -> usize {
        self.list
            .iter()
            .position(|i| i.parent == parent && !self.is_predefined_anchor(i))
            .unwrap_or_else(|| self.end_of_parent(parent))
    }

    fn is_predefined_anchor(&self, it: &FormItem) -> bool {
        if it.tag == "button"
            && it
                .parent
                .and_then(|p| self.get(p))
                .is_some_and(|p| ADDITIONS.contains(&p.tag.as_str()))
        {
            return false;
        }
        it.predefined
            || matches!(
                it.kind.as_deref(),
                Some("ContextMenu" | "AutoCommandBar" | "SelectedItemsActionsPanel")
            )
    }

    pub(super) fn apply(
        &mut self,
        changes: &[ElemChange],
        events: &mut Vec<ItemEvent>,
        warnings: &mut Vec<String>,
    ) {
        for c in changes {
            match c {
                ElemChange::Created {
                    id,
                    parent,
                    anchor,
                    name,
                    class,
                } => {
                    if self.get(*id).is_some() {
                        continue;
                    }
                    let mut at = if *anchor != 0 {
                        if let Some(a) = self.get(*anchor) {
                            if a.parent != *parent {
                                warnings.push(format!(
                                    "the server created the item {id} with anchor {anchor} under a different parent"
                                ));
                                continue;
                            }
                            if self.is_predefined_anchor(a) {
                                self.first_child_of(*parent)
                            } else {
                                self.list
                                    .iter()
                                    .position(|i| i.id == *anchor)
                                    .unwrap_or_else(|| self.end_of_parent(*parent))
                            }
                        } else {
                            self.end_of_parent(*parent)
                        }
                    } else {
                        self.end_of_parent(*parent)
                    };
                    let mut item = FormItem::new(*id, name.clone(), String::new());
                    item.parent = *parent;
                    item.created = true;
                    events.push(ItemEvent::Created {
                        item: name.clone(),
                        tag: None,
                        kind: None,
                        parent: self.name(*parent),
                    });
                    self.list.insert(at, item);
                    if class.as_deref() == Some(TABLE_CLASS) {
                        for (offset, parent_offset, tag, part) in TABLE_PARTS {
                            let mut part_item = FormItem::new(
                                id + offset,
                                format!("{name}{part}"),
                                (*tag).to_string(),
                            );
                            part_item.parent = Some(id + parent_offset);
                            part_item.predefined = true;
                            at += 1;
                            self.list.insert(at, part_item);
                        }
                    }
                }
                ElemChange::Removed { id } => {
                    let mut gone = vec![*id];
                    let mut at = 0;
                    while at < gone.len() {
                        let p = gone[at];
                        gone.extend(
                            self.list
                                .iter()
                                .filter(|i| i.parent == Some(p))
                                .map(|i| i.id),
                        );
                        at += 1;
                    }
                    self.list.retain(|i| !gone.contains(&i.id));
                }
                ElemChange::Moved { id, parent, anchor } => {
                    let Some(existing) = self.get(*id) else {
                        warnings.push(format!(
                            "the server moved the item {id}, which the client does not know"
                        ));
                        continue;
                    };
                    if existing.predefined || *parent == Some(*id) {
                        continue;
                    }
                    if let Some(p) = parent
                        && self.get(*p).is_none()
                    {
                        warnings.push(format!(
                            "the server moved the item {id} under the item {p}, which the client does not know"
                        ));
                        continue;
                    }
                    let mut moved = vec![*id];
                    let mut at = 0;
                    while at < moved.len() {
                        let p = moved[at];
                        moved.extend(
                            self.list
                                .iter()
                                .filter(|i| i.parent == Some(p))
                                .map(|i| i.id),
                        );
                        at += 1;
                    }
                    if parent.is_some_and(|p| moved.contains(&p)) {
                        continue;
                    }
                    let anchor_known = *anchor != 0 && self.get(*anchor).is_some();
                    let (mut sub, rest): (Vec<FormItem>, Vec<FormItem>) =
                        std::mem::take(&mut self.list)
                            .into_iter()
                            .partition(|i| moved.contains(&i.id));
                    self.list = rest;
                    if let Some(top) = sub.iter_mut().find(|i| i.id == *id) {
                        top.parent = *parent;
                    }
                    let place = if !anchor_known {
                        self.end_of_parent(*parent)
                    } else if let Some(ai) = self.list.iter().position(|i| i.id == *anchor)
                        && self.list[ai].parent == *parent
                        && !self.is_predefined_anchor(&self.list[ai])
                    {
                        ai
                    } else {
                        self.first_child_of(*parent)
                    };
                    for (k, it) in sub.into_iter().enumerate() {
                        self.list.insert(place + k, it);
                    }
                }
                ElemChange::Changed { id, tag, given } => {
                    let Some(at) = self.list.iter().position(|i| i.id == *id) else {
                        warnings.push(format!(
                            "the server changed the item {id}, which the client does not know"
                        ));
                        continue;
                    };
                    let before = self.list[at].clone();
                    let item = &mut self.list[at];
                    if item.tag.is_empty() {
                        item.tag = tag.clone();
                    }
                    let first_kind = item.kind.is_none() && given.kind.is_some();
                    apply_given(item, given);
                    if !given.parts_nowhere.is_empty() {
                        let table = *id;
                        for part in self.list.iter_mut().filter(|i| {
                            i.parent == Some(table) && given.parts_nowhere.contains(&i.tag.as_str())
                        }) {
                            part.placed_nowhere = true;
                        }
                    }
                    if first_kind && let Some(ItemEvent::Created {
                        tag: t, kind: k, ..
                    }) = events.iter_mut().rev().find(
                        |e| matches!(e, ItemEvent::Created { item: n, .. } if *n == before.name),
                    ) {
                        *t = Some(tag.clone());
                        k.clone_from(&given.kind);
                    }
                    if before.created && before.kind.is_none() {
                        continue;
                    }
                    let after = self.list[at].clone();
                    for p in PROPS {
                        let (b, a) = (before.prop(p), after.prop(p));
                        if b != a {
                            events.push(ItemEvent::Changed {
                                item: after.name.clone(),
                                property: p.name_ru().to_string(),
                                before: b,
                                after: a,
                                by_server: true,
                                sent: false,
                            });
                        }
                    }
                }
                ElemChange::Form { parts } => warnings.push(format!(
                    "the server changed the form itself ({parts}), which the client does not follow"
                )),
                ElemChange::Other { id, kind } => warnings.push(format!(
                    "a change of the item {} of the type {kind} is not followed by the client",
                    id.map_or_else(|| "?".to_string(), |i| i.to_string())
                )),
            }
        }
    }

    pub(super) fn set(
        &mut self,
        id: i64,
        p: ItemProp,
        v: PropValue,
        events: &mut Vec<ItemEvent>,
    ) -> Result<bool, String> {
        let item = self
            .list
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| format!("no item {id}"))?;
        let before = item.prop(p);
        item.set(p, v)?;
        let sent = item.sent_as(p).is_some();
        let after = item.prop(p);
        events.push(ItemEvent::Changed {
            item: item.name.clone(),
            property: p.name_ru().to_string(),
            before,
            after,
            by_server: false,
            sent,
        });
        if sent && !self.journal.contains(&(id, p)) {
            self.journal.push((id, p));
        }
        Ok(sent)
    }

    pub(super) fn take_elchs(&mut self) -> String {
        let x = self.elchs();
        self.journal.clear();
        x
    }

    pub(super) fn elchs_inner(&self) -> String {
        let mut out = String::new();
        for &(id, p) in &self.journal {
            let Some(item) = self.get(id) else { continue };
            let Some(data) = item.sent_as(p) else {
                continue;
            };
            out.push_str(&elemcs(item, p, data));
        }
        out
    }

    pub(super) fn elchs(&self) -> String {
        wrap_elchs(&self.elchs_inner())
    }
}

fn elemcs(item: &FormItem, p: ItemProp, data: Option<&str>) -> String {
    let tag = &item.tag;
    let b = |v: bool| if v { "true" } else { "false" };
    let (attr, mut inner) = match p {
        ItemProp::Visible => (format!(" visible=\"{}\"", b(item.visible)), String::new()),
        ItemProp::Enabled => (format!(" enabled=\"{}\"", b(item.enabled)), String::new()),
        ItemProp::ReadOnly => (
            format!(" readOnly=\"{}\"", b(item.read_only)),
            String::new(),
        ),
        ItemProp::Check => (format!(" check=\"{}\"", b(item.check)), String::new()),
        ItemProp::Title => {
            let t = escape_text(item.title.as_deref().unwrap_or(""));
            let title = if tag == "decoration" {
                format!("<lf:title><lf:str>{t}</lf:str></lf:title>")
            } else {
                format!("<lf:title>{t}</lf:title>")
            };
            (String::new(), title)
        }
        ItemProp::Representation => (
            format!(
                " repres=\"{}\"",
                escape_attr(item.representation.as_deref().unwrap_or("HierarchicalList"))
            ),
            String::new(),
        ),
        ItemProp::Collapsed => (
            String::new(),
            format!("<lf:usualData collapsed=\"{}\"/>", b(item.collapsed)),
        ),
        ItemProp::ChoiceList | ItemProp::RowFilter | ItemProp::Period => {
            (String::new(), String::new())
        }
    };
    let data_xml = match (p, data) {
        (ItemProp::ChoiceList, Some(d)) => {
            let list = xml::value_element_as(
                "lf:valList",
                &Value::ValueList(item.choice.clone()),
                Some(&list_type()),
            )
            .unwrap_or_default();
            format!("<lf:{d}>{list}</lf:{d}>")
        }
        (_, Some(d)) => format!("<lf:{d}/>"),
        (_, None) => String::new(),
    };
    if p == ItemProp::RowFilter {
        let val = match &item.row_filter {
            Some(v) => xml::value_element("lf:val", v).unwrap_or_default(),
            None => "<lf:val xsi:nil=\"true\"/>".to_string(),
        };
        inner = format!(
            "<lf:addProps><lf:prop><lf:id>{ROW_FILTER}</lf:id>{val}</lf:prop></lf:addProps>"
        );
    } else if p == ItemProp::Period {
        let period = item
            .period
            .clone()
            .unwrap_or_else(crate::dlist::TablePeriod::none);
        inner = format!(
            "<lf:addProps><lf:prop><lf:id>{TABLE_PERIOD}</lf:id><lf:val xsi:type=\"v8:StandardPeriod\">{}</lf:val></lf:prop></lf:addProps>",
            period.xml_inner()
        );
    }
    inner.push_str(&data_xml);
    let body = if inner.is_empty() {
        format!("<lf:{tag}{attr}/>")
    } else {
        format!("<lf:{tag}{attr}>{inner}</lf:{tag}>")
    };
    format!(
        "<lf:elemcs type=\"3\" id=\"{}\">{body}</lf:elemcs>",
        item.id
    )
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct CurrentView {
    pub item: Option<String>,
    pub pages: Vec<(String, String)>,
    pub tables: Vec<TableView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableView {
    pub table: String,
    pub row: Option<Value>,
    pub column: Option<String>,
    pub selected: Vec<Value>,
    pub cells: Vec<RowCell>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RowCell {
    pub ru: String,
    pub en: String,
    pub value: Option<Value>,
    pub absent: bool,
    pub text: Option<String>,
    pub fraction: Option<u32>,
    pub date_only: bool,
    pub type_info: Option<crate::dlist::CellTypeInfo>,
}

pub(super) fn current_view(
    items: &Items,
    current: &Current,
    cells: &dyn Fn(&TableCurrent) -> Option<Vec<RowCell>>,
) -> CurrentView {
    let name = |id: i64| items.name(Some(id)).unwrap_or_else(|| id.to_string());
    CurrentView {
        item: current.item.map(name),
        pages: current
            .pages
            .iter()
            .map(|(g, p)| (name(*g), p.clone()))
            .collect(),
        tables: current
            .tables
            .iter()
            .filter(|t| {
                t.row.is_some() || t.record.is_some() || t.group.is_some() || !t.selected.is_empty()
            })
            .map(|t| TableView {
                table: name(t.id),
                row: t.row.clone(),
                column: t.column.clone(),
                selected: t.selected.clone(),
                cells: cells(t).unwrap_or_default(),
            })
            .collect(),
    }
}

impl FormRun {
    pub fn items_loaded(&self) -> bool {
        self.items.is_some()
    }

    pub fn items(&self) -> &[FormItem] {
        self.items.as_ref().map_or(&[], |i| i.list.as_slice())
    }

    pub fn nav_commands(&self) -> &[crate::navcmd::NavCommand] {
        self.items.as_ref().map_or(&[], |i| i.nav.as_slice())
    }

    pub fn item(&self, id: i64) -> Option<&FormItem> {
        self.items.as_ref()?.get(id)
    }

    pub fn lock_mode(&self) -> Option<&str> {
        self.items.as_ref().and_then(|i| i.lock_mode.as_deref())
    }

    pub fn choice_links(&self) -> &[(String, Vec<ChoiceParamLink>)] {
        self.items
            .as_ref()
            .map_or(&[], |i| i.choice_links.as_slice())
    }

    pub fn choice_params(&self, name: &str) -> &[(String, Value)] {
        self.items
            .as_ref()
            .and_then(|i| {
                i.choice_params
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, p)| p.as_slice())
            })
            .unwrap_or(&[])
    }

    pub fn choice_form(&self, name: &str) -> Option<&str> {
        self.items.as_ref().and_then(|i| {
            i.choice_forms
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, f)| f.as_str())
        })
    }

    pub fn find_item(&self, name: &str) -> Option<&FormItem> {
        self.items.as_ref()?.by_name(name)
    }

    pub fn clicked_current(&self, name: &str) -> Option<i64> {
        self.items.as_ref()?.clicked_current(name)
    }

    pub fn clicked_pages(&self, name: &str) -> Option<ClickedPages> {
        let items = self.items.as_ref()?;
        let it = items.by_name(name)?;
        if it.tag != "button" {
            return None;
        }
        let current = self.current();
        let mut out = ClickedPages::default();
        let mut at = it.parent.and_then(|p| items.get(p));
        for _ in 0..=items.list.len() {
            let Some(page) = at else { break };
            at = page.parent.and_then(|p| items.get(p));
            let Some(group) = at.filter(|g| {
                page.kind.as_deref() == Some("Page") && g.kind.as_deref() == Some("Pages")
            }) else {
                continue;
            };
            let Some(shown) = items.shown_page(&current, group.id) else {
                continue;
            };
            if shown.id == page.id {
                continue;
            }
            out.pages.push((group.id, page.name.clone()));
            if out.current.is_none() && current.item.is_some_and(|c| items.within(c, shown.id)) {
                out.current = Some(group.id);
            }
        }
        (!out.pages.is_empty()).then_some(out)
    }

    pub fn left_page_current(&self, before: &Current) -> Option<i64> {
        self.items.as_ref()?.left_page(before, &self.current())
    }

    pub fn changed_current(&self, name: &str) -> Option<(i64, Vec<(i64, String)>)> {
        self.items.as_ref()?.changed_current(name)
    }

    pub fn set_item(&mut self, id: i64, p: ItemProp, v: PropValue) -> Result<bool, String> {
        let items = self
            .items
            .as_mut()
            .ok_or_else(|| "the items of the form were not read".to_string())?;
        items.set(id, p, v, &mut self.view.items)
    }

    pub fn set_item_local(&mut self, name: &str, p: ItemProp, v: PropValue) -> Result<(), String> {
        let items = self
            .items
            .as_mut()
            .ok_or_else(|| "the items of the form were not read".to_string())?;
        let item = items
            .list
            .iter_mut()
            .find(|i| i.name == name)
            .ok_or_else(|| format!("no item {name}"))?;
        item.set(p, v)
    }

    pub fn keep_tree_roots(&mut self) {
        let roots = tree_roots_of(&self.current(), |id| self.shows_tree_root(id));
        for id in roots {
            self.current_mut().table_mut(id).row = Some(Value::Undefined);
        }
    }

    fn shows_tree_root(&self, table: i64) -> bool {
        self.tree_root(table).is_some()
            || self
                .list_rows(table)
                .is_some_and(|rows| rows.iter().any(|r| r.key == Some(Value::Undefined)))
    }

    pub(crate) fn dd_text(&self, modified: bool, locked: bool) -> Option<String> {
        let dd = self.st.dd.as_ref()?;
        if !dd
            .current
            .tables
            .iter()
            .any(|t| t.row == Some(Value::Undefined))
        {
            return Some(dd.text_of(modified, locked));
        }
        let mut dd = dd.clone();
        tree_roots_as_refs(&mut dd.current, |id| {
            if !self.shows_tree_root(id) {
                return None;
            }
            let ty = self
                .lists
                .iter()
                .find(|l| l.table == id)
                .and_then(|l| l.ref_type.clone())
                .or_else(|| {
                    self.form
                        .obj_names
                        .iter()
                        .find_map(|n| crate::dlist::ref_type_of_objname(n))
                })?;
            crate::value::Ref::new(ty, crate::value::Uuid::from_bytes([0; 16])).ok()
        });
        Some(dd.text_of(modified, locked))
    }

    pub fn current(&self) -> Current {
        self.st
            .dd
            .as_ref()
            .map(|d| d.current.clone())
            .unwrap_or_default()
    }

    pub fn current_mut(&mut self) -> &mut Current {
        &mut self.st.dd.get_or_insert_with(Dd::default).current
    }

    pub fn sheet_attribute(&self, name: &str) -> Option<usize> {
        let at = self
            .st
            .attrs
            .iter()
            .position(|a| crate::write::same_name(a.attribute.field.display_name(), name))?;
        self.st
            .sheet_areas
            .iter()
            .any(|(p, _)| *p == at)
            .then_some(at)
    }

    pub fn sheet_area(&self, attr: usize, name: &str) -> Result<(String, [u32; 4]), String> {
        let attr_name = self
            .st
            .attrs
            .get(attr)
            .map(|a| a.attribute.field.display_name().to_string())
            .unwrap_or_default();
        let areas = self
            .st
            .sheet_areas
            .iter()
            .find(|(p, _)| *p == attr)
            .map(|(_, a)| a)
            .ok_or_else(|| {
                format!("{attr_name}: the named areas of the document are not known after an earlier answer")
            })?;
        areas
            .iter()
            .find(|a| crate::write::same_name(&a.name, name))
            .map(|a| (a.name.clone(), a.rect))
            .ok_or_else(|| {
                format!("{attr_name}.Область({name}): no named area of the cells of this name")
            })
    }

    pub fn sheet_size(&self, attr: usize) -> Result<(u32, u32), String> {
        let (_, s) = self.sheet_doc(attr)?;
        Ok((s.height, s.width))
    }

    pub fn sheet_cell_text(&self, attr: usize, row: u32, column: u32) -> Result<String, String> {
        let (asked, s) = self.sheet_doc(attr)?;
        let (r, c) = (row.saturating_sub(1), column.saturating_sub(1));
        if asked.contains(&r) {
            let name = self.attr_display(attr);
            return Err(format!(
                "{name}: the cells of the row {row} of the document are not received (they are asked by rows)"
            ));
        }
        Ok(s.cells
            .iter()
            .find(|x| x.row == r && x.column == c)
            .map(|x| x.text.clone())
            .unwrap_or_default())
    }

    pub fn sheet_group_levels(&self, attr: usize) -> Result<u32, String> {
        Ok(self.sheet_tree(attr)?.group_levels())
    }

    pub fn sheet_show_level(&mut self, attr: usize, level: u32) -> Result<(), String> {
        let name = self.attr_display(attr);
        let t = self
            .st
            .sheet_trees
            .iter_mut()
            .find(|(p, _)| *p == attr)
            .map(|(_, t)| t)
            .ok_or_else(|| format!("{name}: the document is not known after an earlier answer"))?;
        t.show_level(level).map_err(|e| format!("{name}: {e}"))
    }

    pub fn sheet_row_hidden(&self, attr: usize, row: u32) -> Result<bool, String> {
        Ok(self.sheet_tree(attr)?.row_hidden(row.saturating_sub(1)))
    }

    fn sheet_tree(&self, attr: usize) -> Result<&crate::spreadsheet_common::SheetTree, String> {
        self.st
            .sheet_trees
            .iter()
            .find(|(p, _)| *p == attr)
            .map(|(_, t)| t)
            .ok_or_else(|| {
                format!(
                    "{}: the document is not known after an earlier answer",
                    self.attr_display(attr)
                )
            })
    }

    fn attr_display(&self, attr: usize) -> String {
        self.st
            .attrs
            .get(attr)
            .map(|a| a.attribute.field.display_name().to_string())
            .unwrap_or_default()
    }

    fn sheet_doc(&self, attr: usize) -> Result<(&[u32], &crate::spreadsheet::Sheet), String> {
        use crate::spreadsheet::SheetChanges;
        match self.st.sheet_docs.iter().find(|(p, _)| *p == attr) {
            Some((_, SheetChanges::Full(s))) => Ok((&[], s)),
            Some((_, SheetChanges::WithoutContent { sheet, rows, .. })) => {
                Ok((rows.as_slice(), sheet))
            }
            None => Err(format!(
                "{}: the document is not known after an earlier answer",
                self.attr_display(attr)
            )),
        }
    }

    pub fn sheet_area_at(&self, attr: usize, rect: [u32; 4]) -> Option<String> {
        self.st
            .sheet_areas
            .iter()
            .find(|(p, _)| *p == attr)?
            .1
            .iter()
            .find(|a| a.rect == rect)
            .map(|a| a.name.clone())
    }

    pub fn set_current_area(&mut self, item: i64, rect: [u32; 4]) {
        let [r0, c0, r1, c1] = rect;
        let msa = format!("1,3,{c0},{r0},{c1},{r1}");
        let areas = &mut self.current_mut().areas;
        match areas.iter_mut().find(|(id, _)| *id == item) {
            Some(a) => a.1 = msa,
            None => areas.push((item, msa)),
        }
    }

    pub fn set_typed_text(&mut self, item: i64, text: &str) {
        let texts = &mut self.current_mut().texts;
        match texts.iter_mut().find(|(id, _)| *id == item) {
            Some(x) => x.1 = text.to_string(),
            None => texts.push((item, text.to_string())),
        }
    }

    pub fn current_area(&self, item: i64) -> Option<[u32; 4]> {
        let cur = self.current();
        let (_, msa) = cur.areas.iter().find(|(id, _)| *id == item)?;
        let n: Vec<u32> = msa
            .strip_prefix("1,3,")?
            .split(',')
            .map(|x| x.parse().ok())
            .collect::<Option<_>>()?;
        match n.as_slice() {
            [c0, r0, c1, r1] => Some([*r0, *c0, *r1, *c1]),
            _ => None,
        }
    }

    pub fn list_row(
        &self,
        table: i64,
        key: &Value,
    ) -> Option<Vec<(String, String, Option<Value>)>> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        let k = list.key?;
        let row = list
            .rows
            .iter()
            .find(|r| matches!(r.get(k), Some(crate::dlist::Cell::Value(v)) if v == key))?;
        Some(
            list.fields
                .iter()
                .zip(row)
                .map(|((ru, en), c)| {
                    let v = match c {
                        crate::dlist::Cell::Value(v) => Some(v.clone()),
                        _ => None,
                    };
                    (ru.clone(), en.clone(), v)
                })
                .collect(),
        )
    }

    pub fn list_dlp_attr(&self, table: i64, name: &str) -> Option<String> {
        let d = self.st.dd.as_ref()?;
        d.parts.iter().find_map(|p| match p {
            Part::T { id, rest, .. } if *id == table => rest.iter().find_map(|(n, raw)| {
                if n != "dlp" {
                    return None;
                }
                let head = raw[..raw.find('>')?].trim_end_matches('/');
                let text = format!("{head}/>");
                let doc = xml_tree::parse(&text).ok()?;
                doc.root_element().attribute(name).map(str::to_string)
            }),
            _ => None,
        })
    }

    pub fn list_field_type(&self, table: i64, name: &str) -> Option<crate::dlist::FieldType> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        let i = list.descr.field(name)?;
        list.descr.fields.get(i).map(|f| f.ty.clone())
    }

    pub fn register_of_key(&self, f: &crate::FormField) -> Option<&str> {
        let [id] = f.ty.ids.as_slice() else {
            return None;
        };
        self.types
            .iter()
            .find(|t| {
                t.kind == crate::metadata::MdKind::InformationRegister
                    && t.type_id.eq_ignore_ascii_case(id)
            })
            .map(|t| t.name.as_str())
    }

    pub fn list_field_is_hidden(&self, table: i64, name: &str) -> bool {
        let field = self
            .lists
            .iter()
            .find(|l| l.table == table)
            .and_then(|l| l.descr.fields.get(l.descr.field(name)?));
        let Some(field) = field.filter(|f| f.service) else {
            return false;
        };
        let path = self.item(table).and_then(|i| i.data_path.as_deref());
        path.and_then(|p| self.list_used.iter().find(|(a, _)| same_name(a, p)))
            .is_some_and(|(_, used)| {
                !used
                    .iter()
                    .any(|u| same_name(u, &field.name) || same_name(u, &field.name_ru))
            })
    }

    pub fn list_dlp_doc_presentation(&self, table: i64, clsid: &str) -> Option<String> {
        let d = self.st.dd.as_ref()?;
        d.parts.iter().find_map(|p| match p {
            Part::T { id, rest, .. } if *id == table => rest.iter().find_map(|(n, raw)| {
                if n != "dlp" {
                    return None;
                }
                let doc = xml_tree::parse(raw).ok()?;
                doc.root_element()
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "di")
                    .find(|di| {
                        di.attribute("di")
                            .is_some_and(|v| v.eq_ignore_ascii_case(clsid))
                    })
                    .and_then(|di| {
                        di.children()
                            .find(|c| c.is_element() && c.tag_name().name() == "dri")
                    })
                    .and_then(|dri| dri.attribute("present"))
                    .map(str::to_string)
            }),
            _ => None,
        })
    }

    pub fn list_row_is_group(&self, table: i64, row: &Value) -> bool {
        self.list_rows(table).is_some_and(|rows| {
            rows.iter()
                .find(|r| r.key.as_ref() == Some(row))
                .is_some_and(|r| r.group.is_some())
        })
    }

    pub fn list_has_grouping(&self, table: i64) -> bool {
        self.list_rows(table)
            .is_some_and(|rows| rows.iter().any(|r| r.group.is_some()))
    }

    pub fn list_read_only(&self, table: i64) -> bool {
        self.st.dd.as_ref().is_some_and(|d| {
            d.parts.iter().any(|p| match p {
                Part::T { id, rest, .. } if *id == table => rest
                    .iter()
                    .any(|(name, raw)| name == "dlp" && !raw.contains("alAdd=\"true\"")),
                _ => false,
            })
        })
    }

    pub fn record_cells(&self, table: i64, key: &crate::dlist::RecordKey) -> Option<Vec<RowCell>> {
        let found = self
            .list_rows(table)?
            .into_iter()
            .find(|r| r.record.as_ref() == Some(key))?;
        self.list_row_cells(table, found)
    }

    fn current_cells(&self, t: &TableCurrent) -> Option<Vec<RowCell>> {
        match (&t.row, &t.record, &t.group) {
            (Some(r), _, _) => self.row_cells(t.id, r),
            (None, Some(k), _) => {
                let found = self
                    .list_rows(t.id)?
                    .into_iter()
                    .find(|r| r.record.as_ref() == Some(k))?;
                self.list_row_cells(t.id, found)
            }
            (None, None, Some(g)) => {
                let list = self.lists.iter().find(|l| l.table == t.id)?;
                let text = match &g.value {
                    Value::Ref(r) => list
                        .refs
                        .iter()
                        .find(|(u, _)| *u == r.uuid())
                        .map(|(_, t)| t.clone()),
                    _ => None,
                };
                Some(vec![RowCell {
                    ru: "RowGroup".to_string(),
                    en: "RowGroup".to_string(),
                    value: Some(g.value.clone()),
                    absent: false,
                    text,
                    fraction: None,
                    date_only: false,
                    type_info: None,
                }])
            }
            (None, None, None) => None,
        }
    }

    pub fn row_cells(&self, table: i64, row: &Value) -> Option<Vec<RowCell>> {
        if let Some(rows) = self.list_rows(table)
            && let Some(found) = rows.into_iter().find(|r| r.key.as_ref() == Some(row))
        {
            return self.list_row_cells(table, found);
        }
        if *row == Value::Undefined
            && let Some(root) = self.tree_root(table)
        {
            return Some(vec![RowCell {
                ru: "Наименование".to_string(),
                en: "Description".to_string(),
                value: Some(Value::String(root.to_string())),
                absent: false,
                text: Some(root.to_string()),
                fraction: None,
                date_only: false,
                type_info: None,
            }]);
        }
        if self.list_rows(table).is_some() {
            return None;
        }
        self.collection_row_cells(table, row)
    }

    fn list_row_cells(&self, table: i64, found: ListRow) -> Option<Vec<RowCell>> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        let folder = found.folder;
        Some(
            found
                .cells
                .into_iter()
                .zip(found.type_infos)
                .map(|((ru, en, value), type_info)| {
                    let text = match &value {
                        Some(Value::Ref(r)) => list
                            .refs
                            .iter()
                            .find(|(u, _)| *u == r.uuid())
                            .map(|(_, t)| t.clone()),
                        _ => None,
                    };
                    let field_desc = list
                        .descr
                        .fields
                        .iter()
                        .find(|f| f.name_ru == ru && f.name == en);
                    let fraction = field_desc.and_then(|f| f.fraction);
                    let date_only = field_desc.is_some_and(|f| f.date_only);
                    RowCell {
                        ru,
                        en,
                        absent: value.is_none() && type_info.is_none() && folder,
                        value,
                        text,
                        fraction,
                        date_only,
                        type_info,
                    }
                })
                .collect(),
        )
    }

    fn collection_row_cells(&self, table: i64, row: &Value) -> Option<Vec<RowCell>> {
        let path = self.item(table)?.data_path.clone()?;
        let (head, rest) = match path.split_once('.') {
            Some((h, r)) => (h, Some(r)),
            None => (path.as_str(), None),
        };
        let at = self.attributes().iter().position(|a| {
            let f = &a.attribute.field;
            [f.name.as_deref(), f.name_ru.as_deref()]
                .into_iter()
                .flatten()
                .any(|n| same_name(n, head))
        })?;
        let c = match rest {
            None => self.collection(at, None)?,
            Some(t) => self.table_collection(at, t)?,
        };
        let id: i64 = match row {
            Value::Number(n) => n.as_str().parse().ok()?,
            _ => return None,
        };
        if !self.coll_contains(c, id) {
            return None;
        }
        Some(
            self.coll_columns(c)
                .iter()
                .enumerate()
                .map(|(k, f)| RowCell {
                    ru: f
                        .name_ru
                        .clone()
                        .or_else(|| f.name.clone())
                        .unwrap_or_default(),
                    en: f.name.clone().unwrap_or_default(),
                    value: match self.coll_cell(c, id, k) {
                        Ok(crate::Cell::Value(v)) => Some(v),
                        _ => None,
                    },
                    absent: false,
                    text: match self.coll_cell(c, id, k) {
                        Ok(crate::Cell::Raw(t)) => super::coll::platform_presentation(f, &t),
                        _ => None,
                    },
                    fraction: f.ty.fraction.or(f.ty.digits.map(|_| 0)),
                    date_only: false,
                    type_info: None,
                })
                .collect(),
        )
    }

    pub fn list_rows(&self, table: i64) -> Option<Vec<ListRow>> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        let value = |c: Option<&crate::dlist::Cell>| match c {
            Some(crate::dlist::Cell::Value(v)) => Some(v.clone()),
            _ => None,
        };
        let type_info = |c: Option<&crate::dlist::Cell>| match c {
            Some(crate::dlist::Cell::Type(ty)) => {
                Some(crate::dlist::CellTypeInfo::Type(ty.clone()))
            }
            Some(crate::dlist::Cell::TypeDescr(items)) => {
                Some(crate::dlist::CellTypeInfo::TypeDescr(items.clone()))
            }
            _ => None,
        };
        let of = |row: &Vec<crate::dlist::Cell>, up: bool| ListRow {
            key: list.key.and_then(|k| value(row.get(k))),
            record: list.key.and_then(|k| match row.get(k) {
                Some(crate::dlist::Cell::RecordKey(r)) => Some(r.clone()),
                _ => None,
            }),
            folder: up
                || list
                    .folder
                    .is_some_and(|f| matches!(value(row.get(f)), Some(Value::Bool(true)))),
            cells: list
                .fields
                .iter()
                .zip(row)
                .map(|((ru, en), c)| (ru.clone(), en.clone(), value(Some(c))))
                .collect(),
            type_infos: list
                .fields
                .iter()
                .zip(row)
                .map(|(_, c)| type_info(Some(c)))
                .collect(),
            group: row.iter().find_map(|c| match c {
                crate::dlist::Cell::Group(g) => Some(g.clone()),
                _ => None,
            }),
            up,
        };
        let tree_root = (list.tree_mode && !list.searching)
            .then(|| {
                self.list_roots
                    .iter()
                    .find(|(t, _)| *t == table)
                    .map(|(_, r)| r.as_str())
            })
            .flatten()
            .map(|root_text| {
                let main = list.roles.main_field.as_deref();
                let cells = list
                    .fields
                    .iter()
                    .map(|(ru, en)| {
                        let is_main = main
                            .map(|m| m.eq_ignore_ascii_case(ru) || m.eq_ignore_ascii_case(en))
                            .unwrap_or_else(|| ru == "Наименование" || en == "Description");
                        let v = if is_main {
                            Some(Value::String(root_text.to_string()))
                        } else {
                            None
                        };
                        (ru.clone(), en.clone(), v)
                    })
                    .collect();
                let type_infos = vec![None; list.fields.len()];
                ListRow {
                    key: Some(Value::Undefined),
                    record: None,
                    folder: true,
                    cells,
                    type_infos,
                    group: None,
                    up: false,
                }
            });
        let up = (!list.searching && !list.tree_mode)
            .then(|| {
                list.levels
                    .last()
                    .and_then(|l| l.group_row.as_ref())
                    .map(|r| of(r, true))
            })
            .flatten();
        Some(
            tree_root
                .into_iter()
                .chain(up)
                .chain(list.rows.iter().map(|row| of(row, false)))
                .collect(),
        )
    }

    pub fn list_parent(&self, table: i64) -> Option<crate::value::Ref> {
        self.lists
            .iter()
            .find(|l| l.table == table)?
            .levels
            .last()?
            .group
            .clone()
    }

    pub fn list_up(&mut self, table: i64) -> Option<crate::value::Ref> {
        let list = self.lists.iter_mut().find(|l| l.table == table)?;
        let level = list.levels.pop()?;
        list.rows = level.rows;
        list.depth = list.depth.saturating_sub(1);
        level.group
    }

    pub(crate) fn list_form(&self, table: i64) -> Option<crate::dlist::ListForm> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        self.list_form_with(table, list.descr.clone(), list.roles.clone())
    }

    pub(crate) fn shown_list_form(&self, table: i64) -> Option<crate::dlist::ListForm> {
        if self.lists.iter().any(|l| l.table == table) {
            return None;
        }
        self.list_form_with(
            table,
            crate::dlist::RowDescr {
                fields: Vec::new(),
                digest: None,
            },
            crate::dlist::Roles::default(),
        )
    }

    pub fn list_current_presentation(&self, table: i64) -> Option<(crate::value::Ref, String)> {
        let r = match self.current().table(table).and_then(|c| c.row.clone()) {
            Some(Value::Ref(r)) => r,
            _ => return None,
        };
        let list = self.lists.iter().find(|l| l.table == table)?;
        let t = list
            .refs
            .iter()
            .find(|(u, _)| *u == r.uuid())
            .map(|(_, t)| t.clone())?;
        Some((r, t))
    }

    pub fn list_ref_text(&self, table: i64, r: &crate::value::Ref) -> Option<String> {
        self.lists
            .iter()
            .find(|l| l.table == table)?
            .refs
            .iter()
            .find(|(u, _)| *u == r.uuid())
            .map(|(_, t)| t.clone())
    }

    pub fn tree_root(&self, table: i64) -> Option<&str> {
        let item = self.items().iter().find(|i| i.id == table)?;
        if !self.tree_tables.contains(&item.name) || !self.shown_list_without_rows(table) {
            return None;
        }
        self.list_roots
            .iter()
            .find(|(t, _)| *t == table)
            .map(|(_, r)| r.as_str())
    }

    pub fn shown_list_without_rows(&self, table: i64) -> bool {
        if self.shown_list_form(table).is_none() {
            return false;
        }
        let items = self.items();
        let mut at = items.iter().find(|i| i.id == table).and_then(|i| i.parent);
        for _ in 0..=items.len() {
            let Some(p) = at.and_then(|id| items.iter().find(|i| i.id == id)) else {
                return true;
            };
            if p.kind.as_deref() == Some("Page")
                && let Some(group) = p.parent
            {
                let shown = match self.current().page(group) {
                    Some(n) => n == p.name,
                    None => items
                        .iter()
                        .find(|x| {
                            x.parent == Some(group)
                                && x.kind.as_deref() == Some("Page")
                                && x.visible
                        })
                        .is_some_and(|x| x.id == p.id),
                };
                if !shown {
                    return false;
                }
            }
            at = p.parent;
        }
        true
    }

    pub(crate) fn add_list(&mut self, list: crate::dlist::FormListRows) {
        self.lists.retain(|l| l.table != list.table);
        self.lists.push(list);
    }

    pub fn set_list_settings(
        &mut self,
        attr_index: usize,
        settings_xml: String,
        changes_version: u64,
    ) {
        let Some(data_path) = self
            .st
            .attrs
            .get(attr_index)
            .and_then(|a| a.attribute.field.id.parse::<u32>().ok())
        else {
            return;
        };
        if let Some((_, v)) = self
            .list_versions
            .iter_mut()
            .find(|(id, _)| *id == data_path)
        {
            *v = changes_version;
        } else {
            self.list_versions.push((data_path, changes_version));
        }
        if let Some((_, s)) = self
            .list_pending_settings
            .iter_mut()
            .find(|(id, _)| *id == data_path)
        {
            *s = settings_xml;
        } else {
            self.list_pending_settings.push((data_path, settings_xml));
        }
    }

    pub fn set_list_attr_version(&mut self, attr_index: usize, changes_version: u64) {
        let Some(data_path) = self
            .st
            .attrs
            .get(attr_index)
            .and_then(|a| a.attribute.field.id.parse::<u32>().ok())
        else {
            return;
        };
        match self
            .list_versions
            .iter_mut()
            .find(|(id, _)| *id == data_path)
        {
            Some((_, v)) => *v = changes_version,
            None => self.list_versions.push((data_path, changes_version)),
        }
        self.list_pending_settings
            .retain(|(id, _)| *id != data_path);
    }

    pub(crate) fn take_list_pending_settings(&mut self, data_path: u32) -> Option<String> {
        let pos = self
            .list_pending_settings
            .iter()
            .position(|(id, _)| *id == data_path)?;
        Some(self.list_pending_settings.remove(pos).1)
    }

    fn list_form_with(
        &self,
        table: i64,
        descr: crate::dlist::RowDescr,
        roles: crate::dlist::Roles,
    ) -> Option<crate::dlist::ListForm> {
        let path = self
            .items
            .as_ref()
            .and_then(|_| self.items().iter().find(|i| i.id == table))
            .and_then(|i| i.data_path.clone())?;
        let attr = self
            .st
            .attrs
            .iter()
            .find(|a| crate::write::named(&a.attribute.field, &path))?;
        let data_path: u32 = attr.attribute.field.id.parse().ok()?;
        let changes_version = self
            .list_versions
            .iter()
            .find(|(id, _)| *id == data_path)?
            .1;
        Some(crate::dlist::ListForm {
            form_id: self.form.id.clone(),
            fid: self.form.fid.clone(),
            remote_key: self.form.remote_key.clone(),
            object: Vec::new(),
            title: None,
            table_id: u32::try_from(table).ok()?,
            data_path,
            changes_version,
            hierarchical: true,
            descr,
            roles,
            ref_type: None,
            period: self.item(table).and_then(|i| i.period.clone()),
            first: crate::dlist::Portion::default(),
        })
    }

    pub(crate) fn list_type_index(&self) -> crate::dlist::TypeIndex {
        crate::dlist::TypeIndex::new(&self.types)
    }

    pub(crate) fn set_list_root_portion(&mut self, table: i64, p: &crate::dlist::Portion) {
        self.set_list_portion(table, p);
        if let Some(list) = self.lists.iter_mut().find(|l| l.table == table) {
            list.levels.clear();
            list.depth = 0;
        }
    }

    pub fn list_at_start(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_none_or(|l| l.first_in_list || l.depth > 0 || l.rows.is_empty())
    }

    pub fn list_tables_of_type(&self, ty: &crate::value::TypeName) -> Vec<i64> {
        let types = self.list_type_index();
        list_tables_of_type_in(&self.lists, &types, ty)
    }

    pub fn list_has_ref(&self, table: i64, r: &crate::value::Ref) -> bool {
        list_has_ref_in(&self.lists, table, r)
    }

    pub fn list_at_end(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_none_or(|l| l.last_in_list || l.rows.is_empty())
    }

    pub fn list_opened_from_start(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_none_or(|l| l.opened_from_start)
    }

    pub(crate) fn merge_last_portion(&mut self, table: i64, p: &crate::dlist::Portion) {
        let Some(list) = self.lists.iter_mut().find(|l| l.table == table) else {
            return;
        };
        apply_portion_descr(list, p);
        list.refs
            .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
                crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
                _ => None,
            }));
        let new: Vec<Vec<crate::dlist::Cell>> =
            p.rows_in_order().map(|r| r.cells.clone()).collect();
        let fif = p.forward.iter().any(|part| part.first);
        let meet = list
            .key
            .filter(|_| list.depth == 0 && list.levels.is_empty())
            .and_then(|k| {
                let first = new.first()?.get(k)?;
                list.rows.iter().position(|old| old.get(k) == Some(first))
            });
        match meet {
            Some(at) => {
                list.rows.truncate(at);
                list.rows.extend(new);
                list.first_in_list = list.first_in_list || fif;
            }
            None => {
                list.rows = new;
                list.first_in_list = fif;
            }
        }
        list.last_in_list = true;
    }

    pub fn list_order_unread(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_some_and(|l| l.order_unread)
    }

    pub(crate) fn set_list_order_unread(&mut self, table: i64) {
        if let Some(l) = self.lists.iter_mut().find(|l| l.table == table) {
            l.order_unread = true;
        }
    }

    pub(crate) fn set_list_version(&mut self, table: i64, version: u64) {
        let Some(data_path) = self.list_data_path(table) else {
            return;
        };
        match self
            .list_versions
            .iter_mut()
            .find(|(id, _)| *id == data_path)
        {
            Some((_, v)) => *v = version,
            None => self.list_versions.push((data_path, version)),
        }
    }

    fn list_data_path(&self, table: i64) -> Option<u32> {
        let path = self
            .items
            .as_ref()
            .and_then(|_| self.items().iter().find(|i| i.id == table))
            .and_then(|i| i.data_path.clone())?;
        self.st
            .attrs
            .iter()
            .find(|a| crate::write::named(&a.attribute.field, &path))
            .and_then(|a| a.attribute.field.id.parse().ok())
    }

    pub fn list_raw_value(&self, table: i64) -> Option<&str> {
        let path = self
            .items()
            .iter()
            .find(|i| i.id == table)?
            .data_path
            .clone()?;
        self.st
            .attrs
            .iter()
            .find(|a| crate::write::named(&a.attribute.field, &path))
            .and_then(|a| match &a.value {
                super::AttrValue::Other(raw) => Some(raw.as_str()),
                _ => None,
            })
    }

    pub fn list_last_ref(&self, table: i64) -> Option<crate::value::Ref> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        let k = list.key?;
        list.rows.iter().rev().find_map(|row| match row.get(k) {
            Some(crate::dlist::Cell::Value(Value::Ref(r))) => Some(r.clone()),
            _ => None,
        })
    }

    pub fn list_any_ref_type(&self, table: i64) -> Option<crate::value::TypeName> {
        let list = self.lists.iter().find(|l| l.table == table)?;
        let types = self.list_type_index();
        if let Some(k) = list.key
            && let Some(crate::dlist::FieldType::Ref(clsid)) =
                list.descr.fields.get(k).map(|f| &f.ty)
            && let Some(ty) = types.ref_type(*clsid)
        {
            return Some(ty.clone());
        }
        if let Some(g) = list.levels.last().and_then(|l| l.group.as_ref()) {
            return Some(g.type_name().clone());
        }
        let k = list.key?;
        list.rows.iter().find_map(|row| match row.get(k) {
            Some(crate::dlist::Cell::Value(Value::Ref(r))) => Some(r.type_name().clone()),
            _ => None,
        })
    }

    pub fn has_dynamic_list(&self, table: i64) -> bool {
        self.lists.iter().any(|l| l.table == table) || self.shown_list_form(table).is_some()
    }

    pub fn list_is_searching(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_some_and(|l| l.searching)
    }

    pub(crate) fn set_table_representation(&mut self, table: i64, repres: &str) {
        if let Some(item) = self
            .items
            .as_mut()
            .and_then(|items| items.list.iter_mut().find(|i| i.id == table))
        {
            item.representation = Some(repres.to_string());
        }
    }

    pub(crate) fn set_list_searching(&mut self, table: i64, on: bool) {
        if let Some(list) = self.lists.iter_mut().find(|l| l.table == table) {
            list.searching = on;
        }
    }

    pub fn list_is_tree(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_some_and(|l| l.tree_mode)
            || self
                .items()
                .iter()
                .find(|i| i.id == table)
                .is_some_and(|i| self.tree_tables.contains(&i.name))
    }

    pub(crate) fn set_list_tree_mode(&mut self, table: i64, on: bool) {
        if let Some(list) = self.lists.iter_mut().find(|l| l.table == table) {
            list.tree_mode = on;
        }
    }

    pub fn list_is_grouped(&self, table: i64) -> bool {
        self.lists
            .iter()
            .find(|l| l.table == table)
            .is_some_and(|l| {
                l.rows
                    .iter()
                    .any(|r| r.iter().any(|c| matches!(c, crate::dlist::Cell::Group(_))))
            })
    }

    pub(crate) fn merge_list_refs(&mut self, table: i64, p: &crate::dlist::Portion) {
        if let Some(list) = self.lists.iter_mut().find(|l| l.table == table) {
            list.refs
                .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
                    crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
                    _ => None,
                }));
        }
    }

    pub(crate) fn replace_list_rows_only(&mut self, table: i64, p: &crate::dlist::Portion) {
        let Some(list) = self.lists.iter_mut().find(|l| l.table == table) else {
            return;
        };
        apply_portion_descr(list, p);
        list.first_in_list =
            p.forward.iter().any(|part| part.first) || p.backward.iter().any(|part| part.first);
        list.last_in_list = p.forward.iter().any(|part| part.last);
        list.rows = p.rows_in_order().map(|r| r.cells.clone()).collect();
        list.refs
            .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
                crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
                _ => None,
            }));
    }

    pub(crate) fn append_list_portion(&mut self, table: i64, p: &crate::dlist::Portion) -> usize {
        let Some(list) = self.lists.iter_mut().find(|l| l.table == table) else {
            return 0;
        };
        list.last_in_list = p.forward.iter().any(|part| part.last);
        list.refs
            .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
                crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
                _ => None,
            }));
        let mut added = 0;
        for row in p.rows_in_order() {
            let dup = list.key.is_some_and(|k| {
                let Some(key_cell) = row.cells.get(k) else {
                    return false;
                };
                list.rows.iter().any(|old| old.get(k) == Some(key_cell))
            });
            if !dup {
                list.rows.push(row.cells.clone());
                added += 1;
            }
        }
        added
    }

    pub fn set_list_view_checked(&mut self, active: crate::dlist::ListViewMode) {
        let Some(items) = self.items.as_mut() else {
            return;
        };
        let active_name = match active {
            crate::dlist::ListViewMode::Tree => "Tree",
            crate::dlist::ListViewMode::List => "List",
            crate::dlist::ListViewMode::HierarchicalList => "HierarchicalList",
        };
        for it in &mut items.list {
            if let Some((_, mode)) = it.command.as_deref().and_then(view_mode_command) {
                it.check = mode == active_name;
            }
        }
    }

    pub(crate) fn replace_list_portion(&mut self, table: i64, p: &crate::dlist::Portion) {
        replace_list_portion_in(&mut self.lists, table, p);
    }

    pub(crate) fn set_list_portion(&mut self, table: i64, p: &crate::dlist::Portion) {
        let Some(list) = self.lists.iter_mut().find(|l| l.table == table) else {
            return;
        };
        let group = p
            .forward
            .iter()
            .chain(p.backward.iter())
            .find_map(|part| part.parent.clone());
        let group_row = group.as_ref().and_then(|g| {
            let k = list.key?;
            list.rows
                .iter()
                .find(|r| {
                    matches!(r.get(k), Some(crate::dlist::Cell::Value(Value::Ref(x))) if x.uuid() == g.uuid())
                })
                .cloned()
        });
        list.levels.push(crate::dlist::ListLevel {
            rows: std::mem::take(&mut list.rows),
            group,
            group_row,
        });
        list.depth += 1;
        apply_portion_descr(list, p);
        list.first_in_list =
            p.forward.iter().any(|part| part.first) || p.backward.iter().any(|part| part.first);
        list.last_in_list = p.forward.iter().any(|part| part.last);
        list.rows = p.rows_in_order().map(|r| r.cells.clone()).collect();
        list.refs
            .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
                crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
                _ => None,
            }));
    }

    pub fn presentation_of(&self, r: &crate::value::Ref) -> Option<String> {
        self.lists
            .iter()
            .flat_map(|l| l.refs.iter())
            .find(|(u, _)| *u == r.uuid())
            .map(|(_, t)| t.clone())
    }

    pub(super) fn answer_layout(&mut self, text: &str) {
        if let Ok(doc) = xml_tree::parse(text) {
            let fop = crate::report::fop_of(doc.root_element());
            if !fop.is_empty() {
                self.form.fop = fop;
            }
        }
        if let Some(l) = self.view.layout.as_mut() {
            l.apply_answer(text);
        }
    }

    pub(super) fn answer_items(&mut self, text: &str, warnings: &mut Vec<String>) {
        let Ok(doc) = xml_tree::parse(text) else {
            return;
        };
        let changes = elchs_of(doc.root_element());
        match self.items.as_mut() {
            Some(items) => items.apply(&changes, &mut self.view.items, warnings),
            None => self
                .early_elchs
                .extend(changes.into_iter().map(|c| (true, c))),
        }
        self.sync_sheet_checks(warnings);
    }

    pub(super) fn sheet_checks_of(
        &self,
        field: i64,
        command: &str,
    ) -> Option<(bool, Option<String>)> {
        let fix = command == SHEET_FIX_TABLE;
        if !fix && command != SHEET_SHOW_GROUPS {
            return None;
        }
        let tree = self
            .items
            .as_ref()?
            .list
            .iter()
            .find(|i| i.id == field)
            .and_then(|i| i.data_path.as_deref())
            .and_then(|p| self.sheet_attribute(p))
            .and_then(|at| self.st.sheet_trees.iter().find(|(p, _)| *p == at))
            .map(|(_, t)| t);
        let setting = |n: &str| tree.and_then(|t| t.view_setting(n));
        if fix {
            let fixed = |n: &str| setting(n).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0) > 0;
            return Some((fixed("fixedRow") || fixed("fixedColumn"), None));
        }
        match setting("showGroups").as_deref() {
            None | Some("true") => Some((true, None)),
            Some(v) => Some((
                false,
                Some(format!(
                    "the document of a spreadsheet field with showGroups {v}: «Отображать группировки» shown \
                     unchecked, not observed"
                )),
            )),
        }
    }

    pub(super) fn sync_sheet_checks(&mut self, warnings: &mut Vec<String>) {
        let Some(items) = self.items.as_ref() else {
            return;
        };
        let found: Vec<(usize, bool, Option<String>)> = items
            .list
            .iter()
            .enumerate()
            .filter(|(_, i)| i.tag == "button")
            .filter_map(|(at, i)| {
                let (field, command) = i.command.as_deref()?.split_once(':')?;
                let (check, warn) = self.sheet_checks_of(field.parse().ok()?, command)?;
                Some((at, check, warn))
            })
            .collect();
        let compact = self
            .st
            .dd
            .as_ref()
            .and_then(|d| d.m_attr("rrvm"))
            .is_some_and(|m| m == "Compact");
        if let Some(items) = self.items.as_mut() {
            for i in items.list.iter_mut().filter(|i| {
                i.tag == "button" && i.command.as_deref() == Some(REPORT_COMPACT_VIEW_MODE)
            }) {
                i.check = compact;
            }
        }
        for (at, check, warn) in found {
            if let Some(i) = self.items.as_mut().and_then(|x| x.list.get_mut(at)) {
                i.check = check;
            }
            if let Some(w) = warn
                && !warnings.contains(&w)
            {
                warnings.push(w);
            }
        }
    }

    pub fn snapshot(&self) -> super::FormView {
        let mut v = self.view.clone();
        v.attributes = self.st.attrs.clone();
        if let Some(items) = &self.items {
            v.current = Some(current_view(items, &self.current(), &|t| {
                self.current_cells(t)
            }));
            v.item_states = items.list.clone();
        }
        v
    }

    pub(super) fn close_items(&mut self) {
        if let Some(items) = &self.items {
            let current = self.current();
            let current = current_view(items, &current, &|t| self.current_cells(t));
            self.view.current = Some(current);
            self.view.item_states = items.list.clone();
        }
    }
}

impl<R: RandomSource> Session<R> {
    pub fn form_items(&mut self, run: &mut FormRun) -> Result<(), SessionError> {
        if run.items.is_some() {
            return Ok(());
        }
        let roles = self
            .login_info()
            .and_then(|i| i.roles_id.clone())
            .unwrap_or_else(|| "0".to_string());
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let eff_conf = if run.form.id.starts_with("urn:form:ext:") {
            run.form.confver.as_deref().unwrap_or(&run.conf)
        } else {
            &run.conf
        };
        let alt_q = if run.form.id.starts_with("urn:form:ext:") {
            run.form
                .alt_id
                .as_deref()
                .map(|a| format!("&altFormId={}", crate::object::form_id_query(a)))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let path = format!(
            "/e1cib/logForm?sysver={sysver}&cmd=elements&clang=ru&formId={}&confver={eff_conf}&rolesId={roles}{alt_q}",
            crate::object::form_id_query(&run.form.id),
        );
        let resp = self.step("logForm/elements", "GET", &path, &h, &[], &[200])?;
        let body = Self::decoded(&resp)?;
        if run.events.is_none() {
            run.events = super::read_form_events(&body).ok();
            run.event_chains = super::read_form_event_chains(&body).ok();
            run.all_event_chains = super::handlers::read_event_chains(&body).ok();
            run.read_handlers(&body, &mut |id| self.client_module_text(id));
        }
        run.items_from(&body)?;
        self.form_layout(run);
        Ok(())
    }
}

impl FormRun {
    pub(super) fn items_from(&mut self, body: &[u8]) -> Result<(), SessionError> {
        let run = self;
        if no_auto_title(body) {
            run.view.no_auto_title = true;
        }
        if run.opened.read_only.is_none() && described_read_only(body) {
            run.view.read_only = true;
        }
        if auto_save_settings(body) {
            run.view.auto_save_settings = true;
        }
        for (id, val) in elements_add_prop_values(body, MAIN_PROPS_READ) {
            if !run.main_add_props.iter().any(|(k, _)| *k == id) {
                run.main_add_props.push((id, val));
            }
        }
        let mut items = read_elements(body)
            .map_err(|e| SessionError::Protocol(format!("logForm/elements: {e}")))?;
        let early = std::mem::take(&mut run.early_elchs);
        let mut warnings = Vec::new();
        let (calls, opening): (Vec<_>, Vec<_>) = early.into_iter().partition(|(call, _)| *call);
        let opening: Vec<ElemChange> = opening.into_iter().map(|(_, c)| c).collect();
        let calls: Vec<ElemChange> = calls.into_iter().map(|(_, c)| c).collect();
        let kept_views: Vec<(i64, String)> = opening
            .iter()
            .filter_map(|c| match c {
                ElemChange::Changed { id, tag, given } if tag == "table" => {
                    given.repres.clone().map(|r| (*id, r))
                }
                _ => None,
            })
            .collect();
        items.apply(&opening, &mut Vec::new(), &mut warnings);
        for it in items.list.iter_mut().filter(|i| i.created) {
            it.created_at_opening = true;
        }
        items.apply(&calls, &mut run.view.items, &mut warnings);
        let main_attr = run
            .view
            .attributes
            .iter()
            .find(|a| a.main)
            .and_then(|a| a.attribute.field.name.as_deref());
        sync_view_mode_checks(&mut items.list, main_attr);
        run.items = Some(items);
        run.sync_sheet_checks(&mut warnings);
        run.view.warnings.append(&mut warnings);
        run.tree_tables = tree_tables(body);
        for (id, repres) in kept_views {
            if repres == "Tree" {
                if let Some(name) = run
                    .items()
                    .iter()
                    .find(|i| i.id == id)
                    .map(|i| i.name.clone())
                    && !run.tree_tables.contains(&name)
                {
                    run.tree_tables.push(name);
                }
                run.set_list_tree_mode(id, true);
            }
        }
        if !run.view.title_by_code
            && let Some(own) = form_title(body)
        {
            let data = run.view.title.take();
            run.view.title = super::shown_title(Some(&own), data);
            run.opened.form_title = Some(own);
        }
        Ok(())
    }
}

fn tree_tables(body: &[u8]) -> Vec<String> {
    let text = crate::xml::value_text(body);
    let Ok(doc) = xml_tree::parse(&text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| n.attribute("repres") == Some("Tree"))
        .filter_map(|n| n.attribute("name").map(str::to_string))
        .collect()
}

fn form_title(body: &[u8]) -> Option<(String, bool)> {
    let text = xml::value_text(body);
    let doc = xml_tree::parse(&text).ok()?;
    let root = doc.root_element();
    let auto = root.attribute("autoTitle") != Some("false");
    let title = root
        .children()
        .find(|c| c.is_element() && c.tag_name().namespace() == Some(NS_LF) && local(c) == "title")
        .and_then(|c| c.text())
        .unwrap_or_default();
    Some((title.to_string(), auto))
}

fn no_auto_title(body: &[u8]) -> bool {
    let text = xml::value_text(body);
    xml_tree::parse(&text).is_ok_and(|d| d.root_element().attribute("autoTitle") == Some("false"))
}

fn described_read_only(body: &[u8]) -> bool {
    let text = xml::value_text(body);
    xml_tree::parse(&text).is_ok_and(|d| d.root_element().attribute("readOnly") == Some("true"))
}

fn auto_save_settings(body: &[u8]) -> bool {
    let text = xml::value_text(body);
    xml_tree::parse(&text)
        .is_ok_and(|d| d.root_element().attribute("autoSaveFormDataInSettings") == Some("Use"))
}

fn list_tables_of_type_in(
    lists: &[crate::dlist::FormListRows],
    types: &crate::dlist::TypeIndex,
    ty: &crate::value::TypeName,
) -> Vec<i64> {
    lists
        .iter()
        .filter(|list| {
            if list.ref_type.as_ref() == Some(ty) {
                return true;
            }
            if let Some(k) = list.key
                && let Some(crate::dlist::FieldType::Ref(clsid)) =
                    list.descr.fields.get(k).map(|f| &f.ty)
                && let Some(found) = types.ref_type(*clsid)
            {
                return found == ty;
            }
            if list
                .levels
                .last()
                .and_then(|l| l.group.as_ref())
                .is_some_and(|g| g.type_name() == ty)
            {
                return true;
            }
            list.key.is_some_and(|k| {
                list.rows.iter().any(|r| {
                    matches!(r.get(k), Some(crate::dlist::Cell::Value(Value::Ref(x))) if x.type_name() == ty)
                })
            })
        })
        .map(|l| l.table)
        .collect()
}

fn list_has_ref_in(
    lists: &[crate::dlist::FormListRows],
    table: i64,
    r: &crate::value::Ref,
) -> bool {
    let Some(list) = lists.iter().find(|l| l.table == table) else {
        return false;
    };
    let Some(k) = list.key else {
        return false;
    };
    list.rows.iter().any(|row| {
        matches!(
            row.get(k),
            Some(crate::dlist::Cell::Value(Value::Ref(x))) if x.uuid() == r.uuid()
        )
    })
}

fn apply_portion_descr(list: &mut crate::dlist::FormListRows, p: &crate::dlist::Portion) -> bool {
    let Some(head) = p
        .forward
        .iter()
        .chain(p.backward.iter())
        .find(|part| part.descr.is_some())
    else {
        return false;
    };
    let Some(descr) = &head.descr else {
        return false;
    };
    let changed = list.descr != *descr;
    let roles = head.roles.clone().unwrap_or_else(|| list.roles.clone());
    list.fields = descr
        .fields
        .iter()
        .map(|f| (f.name_ru.clone(), f.name.clone()))
        .collect();
    list.key = roles.key.as_deref().and_then(|k| descr.field(k));
    list.folder = roles.folder.as_deref().and_then(|k| descr.field(k));
    list.descr = descr.clone();
    list.roles = roles;
    changed
}

fn group_keys_match(a: &crate::dlist::GroupKey, b: &crate::dlist::GroupKey) -> bool {
    let val_eq = match (&a.value, &b.value) {
        (Value::Ref(r1), Value::Ref(r2)) => r1.uuid() == r2.uuid(),
        (x, y) => x == y,
    };
    val_eq
        && (a.field.eq_ignore_ascii_case(&b.field)
            || a.field_ru.eq_ignore_ascii_case(&b.field)
            || a.field.eq_ignore_ascii_case(&b.field_ru))
}

fn replace_list_portion_in(
    lists: &mut [crate::dlist::FormListRows],
    table: i64,
    p: &crate::dlist::Portion,
) {
    let Some(list) = lists.iter_mut().find(|l| l.table == table) else {
        return;
    };
    let descr_changed = apply_portion_descr(list, p);
    let nil = crate::value::Uuid::from_bytes([0; 16]);
    if let Some(gk) = p.forward.as_ref().and_then(|f| f.group_parent.as_ref())
        && let Some(top) = p.extra_forwards.iter().find(|ep| ep.group_parent.is_none())
    {
        let child_rows: Vec<Vec<crate::dlist::Cell>> =
            p.rows_in_order().map(|r| r.cells.clone()).collect();
        let width = list.fields.len().max(1);
        let group_col = if list.key == Some(0) { 1 % width } else { 0 };
        let prev_first = list.first_in_list;
        let mut combined = Vec::new();
        if !top.first {
            for old_row in &list.rows {
                if let Some(g) = old_row.iter().find_map(|c| match c {
                    crate::dlist::Cell::Group(g) => Some(g.clone()),
                    _ => None,
                }) {
                    if group_keys_match(&g, gk) {
                        break;
                    }
                    let mut padded = vec![crate::dlist::Cell::Absent; width];
                    padded[group_col] = crate::dlist::Cell::Group(g);
                    combined.push(padded);
                }
            }
        }
        for top_row in &top.rows {
            let hdr_group = top_row.cells.iter().find_map(|c| match c {
                crate::dlist::Cell::Group(g) => Some(g.clone()),
                _ => None,
            });
            if let Some(g) = hdr_group {
                let matches = group_keys_match(&g, gk);
                let mut padded = vec![crate::dlist::Cell::Absent; width];
                padded[group_col] = crate::dlist::Cell::Group(g);
                combined.push(padded);
                if matches {
                    combined.extend(child_rows.iter().cloned());
                }
            }
        }
        list.levels.clear();
        list.depth = 0;
        list.first_in_list = top.first || prev_first;
        list.last_in_list = top.last;
        list.rows = combined;
        list.refs
            .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
                crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
                _ => None,
            }));
        return;
    }
    let parent = p
        .forward
        .iter()
        .chain(p.backward.iter())
        .find_map(|part| part.parent.clone());
    if let Some(ref g) = parent
        && g.uuid() != nil
        && !p.extra_forwards.is_empty()
    {
        let mut new_levels = Vec::new();
        let mut child_group = g.clone();
        let mut rev_levels = Vec::new();
        for anc in &p.extra_forwards {
            let anc_rows: Vec<Vec<crate::dlist::Cell>> =
                anc.rows.iter().map(|r| r.cells.clone()).collect();
            let group_row = if descr_changed && rev_levels.is_empty() {
                None
            } else {
                list.key.and_then(|k| {
                    anc_rows
                        .iter()
                        .find(|r| {
                            matches!(
                                r.get(k),
                                Some(crate::dlist::Cell::Value(Value::Ref(x))) if x.uuid() == child_group.uuid()
                            )
                        })
                        .cloned()
                })
            };
            let saved_rows = if anc.first && anc.last {
                anc_rows
            } else {
                Vec::new()
            };
            rev_levels.push(crate::dlist::ListLevel {
                rows: saved_rows,
                group: Some(child_group.clone()),
                group_row,
            });
            match &anc.parent {
                Some(pg) if pg.uuid() != nil => child_group = pg.clone(),
                _ => break,
            }
        }
        rev_levels.reverse();
        new_levels.extend(rev_levels);
        list.depth = new_levels.len() as u32;
        list.levels = new_levels;
    } else if let Some(ref g) = parent {
        if g.uuid() == nil {
            list.levels.clear();
            list.depth = 0;
        } else if list
            .levels
            .last()
            .and_then(|l| l.group.as_ref())
            .is_none_or(|cur| cur.uuid() != g.uuid())
            && list.levels.is_empty()
        {
            let (saved_rows, group_row) = if descr_changed {
                (Vec::new(), None)
            } else {
                let group_row = list.key.and_then(|k| {
                    list.rows
                        .iter()
                        .find(|r| {
                            matches!(
                                r.get(k),
                                Some(crate::dlist::Cell::Value(Value::Ref(x))) if x.uuid() == g.uuid()
                            )
                        })
                        .cloned()
                });
                (std::mem::take(&mut list.rows), group_row)
            };
            list.levels.push(crate::dlist::ListLevel {
                rows: saved_rows,
                group: Some(g.clone()),
                group_row,
            });
            list.depth = 1;
        }
    }
    list.first_in_list =
        p.forward.iter().any(|part| part.first) || p.backward.iter().any(|part| part.first);
    list.last_in_list = p.forward.iter().any(|part| part.last);
    list.rows = p.rows_in_order().map(|r| r.cells.clone()).collect();
    list.refs
        .extend(p.refs.iter().filter_map(|((_, u), pr)| match pr {
            crate::refs::Presentation::Valid(t) => Some((*u, t.clone())),
            _ => None,
        }));
}

fn record_key_of(x: Node, types: &[crate::metadata::MdType]) -> Option<crate::dlist::RecordKey> {
    let ty = x
        .attributes()
        .find(|a| {
            a.name() == "type" && a.namespace() == Some("http://www.w3.org/2001/XMLSchema-instance")
        })?
        .value();
    let name = ty
        .strip_prefix("cfg:")
        .filter(|n| n.contains("RecordKey."))?;
    let register = name
        .split_once("RecordKey.")
        .and_then(|(kind, reg)| types.iter().find(|t| t.name == reg && t.kind.en() == kind));
    let mut parts = Vec::new();
    for c in x.children().filter(|c| c.is_element()) {
        let part = c.tag_name().name();
        let value = if xml::has_xsi_type(c) {
            xml::typed_value(c, None).ok()?
        } else {
            match part {
                "LineNumber" => {
                    Value::from_lexical(crate::value::Kind::Number, c.text().unwrap_or("0")).ok()?
                }
                "Period" => {
                    Value::from_lexical(crate::value::Kind::Date, c.text().unwrap_or("")).ok()?
                }
                _ => {
                    let implied = register?
                        .dims
                        .iter()
                        .find(|d| d.name == part)?
                        .type_name
                        .as_deref()
                        .and_then(TypeName::parse)?;
                    xml::typed_value(c, Some(&implied)).ok()?
                }
            }
        };
        parts.push(crate::dlist::KeyPart {
            name: Some(part.to_string()),
            value,
        });
    }
    Some(crate::dlist::RecordKey {
        type_name: Some(name.to_string()),
        parts,
    })
}
