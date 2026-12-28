use std::collections::BTreeMap;

use roxmltree::Node;

use super::state::{FormState, Kind, Place, Row, Rows, row_cells};
use super::{AttrValue, Described, FormRun, SetValue};
use crate::formdescr::{FormField, FormTable};
use crate::metadata::MdType;
use crate::object::{Cell, implied_type, uo_children};
use crate::value::{Decimal, Value};
use crate::write::same_name;
use crate::write::{
    Input, column_totals, empty_value, field_value, is_line_number, settable, value_xml,
};
use crate::xml::escape_attr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum CollKey {
    Table(Place),
    Tree(usize),
}

impl CollKey {
    pub(super) fn attr(self) -> usize {
        match self {
            CollKey::Table((a, _)) | CollKey::Tree(a) => a,
        }
    }

    pub(super) fn table(self) -> Option<usize> {
        match self {
            CollKey::Table((_, t)) => t,
            CollKey::Tree(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Coll(CollKey);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FragmentAsk {
    pub key: String,
    pub path: String,
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Journal {
    ops: Vec<String>,
    changed: Vec<i64>,
    added: Vec<i64>,
    reordered: bool,
    applied: Vec<SetValue>,
}

impl Journal {
    fn touch(&mut self, id: i64) {
        if !self.changed.contains(&id) {
            self.changed.push(id);
        }
    }

    fn forget(&mut self, ids: &[i64]) {
        self.changed.retain(|i| !ids.contains(i));
        self.added.retain(|i| !ids.contains(i));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct TreeNode {
    parent: i64,
    cells: Vec<Cell>,
    raw: Vec<String>,
    children: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Tree {
    nodes: BTreeMap<i64, TreeNode>,
    top: Vec<i64>,
    last_id: i64,
}

const TOP: i64 = -1;

fn attr_id(n: Node, name: &str) -> Result<i64, String> {
    n.attribute(name)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("uo:{} without its {name}", n.tag_name().name()))
}

fn attr_index(n: Node, name: &str) -> Result<usize, String> {
    n.attribute(name)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("uo:{} without its {name}", n.tag_name().name()))
}

impl Tree {
    pub(super) fn read(n: Node, columns: &[FormField], types: &[MdType]) -> Result<Tree, String> {
        let mut t = Tree {
            last_id: -1,
            ..Tree::default()
        };
        t.read_children(n, TOP, columns, types)?;
        Ok(t)
    }

    fn read_children(
        &mut self,
        n: Node,
        parent: i64,
        columns: &[FormField],
        types: &[MdType],
    ) -> Result<(), String> {
        for item in uo_children(n).filter(|c| c.tag_name().name() == "item") {
            let id = attr_id(item, "id")?;
            let values: Vec<Node> = uo_children(item)
                .filter(|v| v.tag_name().name() == "v")
                .collect();
            if values.len() != columns.len() {
                return Err(format!(
                    "a node of {} values for {} columns",
                    values.len(),
                    columns.len()
                ));
            }
            let cells = values
                .iter()
                .zip(columns)
                .map(|(v, c)| super::field_cell(*v, c, types))
                .collect();
            let raw = values.iter().map(|v| super::raw_of(*v)).collect();
            if self.nodes.contains_key(&id) {
                return Err(format!("the node {id} is given twice"));
            }
            self.nodes.insert(
                id,
                TreeNode {
                    parent,
                    cells,
                    raw,
                    children: Vec::new(),
                },
            );
            self.siblings_mut(parent)?.push(id);
            self.last_id = self.last_id.max(id);
            self.read_children(item, id, columns, types)?;
        }
        Ok(())
    }

    fn siblings(&self, parent: i64) -> Result<&Vec<i64>, String> {
        if parent == TOP {
            return Ok(&self.top);
        }
        self.nodes
            .get(&parent)
            .map(|n| &n.children)
            .ok_or_else(|| format!("no node {parent}"))
    }

    fn siblings_mut(&mut self, parent: i64) -> Result<&mut Vec<i64>, String> {
        if parent == TOP {
            return Ok(&mut self.top);
        }
        self.nodes
            .get_mut(&parent)
            .map(|n| &mut n.children)
            .ok_or_else(|| format!("no node {parent}"))
    }

    fn insert(
        &mut self,
        parent: i64,
        index: usize,
        id: i64,
        cells: Vec<Cell>,
    ) -> Result<(), String> {
        let s = self.siblings(parent)?;
        if index > s.len() {
            return Err(format!("uo:add at {index} of {} nodes", s.len()));
        }
        if self.nodes.contains_key(&id) {
            return Err(format!("uo:add of the node {id} that is there"));
        }
        self.siblings_mut(parent)?.insert(index, id);
        let raw = vec!["<uo:v/>".to_string(); cells.len()];
        self.nodes.insert(
            id,
            TreeNode {
                parent,
                cells,
                raw,
                children: Vec::new(),
            },
        );
        self.last_id = self.last_id.max(id);
        Ok(())
    }

    fn remove(&mut self, parent: i64, index: usize) -> Result<Vec<i64>, String> {
        let s = self.siblings(parent)?;
        let Some(&id) = s.get(index) else {
            return Err(format!("uo:remove at {index} of {} nodes", s.len()));
        };
        self.siblings_mut(parent)?.remove(index);
        let mut gone = Vec::new();
        let mut todo = vec![id];
        while let Some(i) = todo.pop() {
            if let Some(n) = self.nodes.remove(&i) {
                todo.extend(n.children);
                gone.push(i);
            }
        }
        Ok(gone)
    }

    pub(super) fn apply(
        &mut self,
        n: Node,
        columns: &[FormField],
        types: &[MdType],
    ) -> Result<(), String> {
        let children: Vec<Node> = uo_children(n).collect();
        if children.iter().any(|c| c.tag_name().name() == "item") {
            *self = Tree::read(n, columns, types)?;
            return Ok(());
        }
        for c in children {
            match c.tag_name().name() {
                "operations" => {
                    for op in uo_children(c) {
                        let parent = attr_id(op, "parentId")?;
                        if op.tag_name().name() == "clear" {
                            while !self.siblings(parent)?.is_empty() {
                                self.remove(parent, 0)?;
                            }
                            continue;
                        }
                        if op.tag_name().name() == "addRange" {
                            let (from, to) = (attr_index(op, "index1")?, attr_index(op, "index2")?);
                            if to < from {
                                return Err(format!("uo:addRange {from}..{to} of a tree"));
                            }
                            let start = attr_id(op, "startId")?;
                            for (k, at) in (from..=to).enumerate() {
                                let id = start + i64::try_from(k).map_err(|e| e.to_string())?;
                                self.insert(parent, at, id, Vec::new())?;
                            }
                            continue;
                        }
                        let index = attr_index(op, "index")?;
                        match op.tag_name().name() {
                            "add" => self.insert(parent, index, attr_id(op, "id")?, Vec::new())?,
                            "remove" => {
                                self.remove(parent, index)?;
                            }
                            other => return Err(format!("unknown operation uo:{other} of a tree")),
                        }
                    }
                }
                "items" => {
                    for item in uo_children(c).filter(|i| i.tag_name().name() == "item") {
                        let id = attr_id(item, "id")?;
                        let (cells, raw) = row_cells(item, columns, types)?;
                        let node = self
                            .nodes
                            .get_mut(&id)
                            .ok_or_else(|| format!("uo:item of the node {id} that is not there"))?;
                        node.cells = cells;
                        node.raw = raw;
                    }
                }
                other => return Err(format!("unexpected uo:{other} in a tree")),
            }
        }
        if self.nodes.values().any(|n| n.cells.len() != columns.len()) {
            return Err("a node added without its values".to_string());
        }
        Ok(())
    }

    fn preorder(&self) -> Vec<i64> {
        let mut out = Vec::new();
        let mut todo: Vec<i64> = self.top.iter().rev().copied().collect();
        while let Some(id) = todo.pop() {
            out.push(id);
            if let Some(n) = self.nodes.get(&id) {
                todo.extend(n.children.iter().rev());
            }
        }
        out
    }

    fn path(&self, id: i64) -> String {
        let mut parts = Vec::new();
        let mut at = id;
        while let Some(n) = self.nodes.get(&at) {
            let i = self
                .siblings(n.parent)
                .ok()
                .and_then(|s| s.iter().position(|x| *x == at))
                .map_or(0, |i| i + 1);
            parts.push(format!("[{i}]"));
            at = n.parent;
        }
        parts.reverse();
        parts.concat()
    }
}

fn cell_xml(c: &Cell, raw: &str, col: &FormField, types: &[MdType]) -> String {
    match c {
        Cell::Value(v) => {
            value_xml(v, implied_type(&col.ty, types).is_none()).unwrap_or_else(|_| raw.to_string())
        }
        Cell::Raw(_) => raw.to_string(),
    }
}

fn platform_empty(col: &FormField) -> Option<(&'static str, &'static str)> {
    match col.ty.ids.as_slice() {
        [t] if t.eq_ignore_ascii_case(ACCUMULATION_RECORD_TYPE) => {
            Some(("Receipt", "<uo:v>Receipt</uo:v>"))
        }
        _ => None,
    }
}

pub(super) fn platform_presentation(col: &FormField, text: &str) -> Option<String> {
    match (col.ty.ids.as_slice(), text) {
        ([t], "Receipt") if t.eq_ignore_ascii_case(ACCUMULATION_RECORD_TYPE) => {
            Some("Приход".into())
        }
        ([t], "Expense") if t.eq_ignore_ascii_case(ACCUMULATION_RECORD_TYPE) => {
            Some("Расход".into())
        }
        _ => None,
    }
}

const ACCUMULATION_RECORD_TYPE: &str = "5a49abd5-936d-4f46-8499-9cb204efe378";

fn not_received(path: &str, id: i64) -> String {
    format!("the row {id} of {path} is not received from the server")
}

fn not_known(path: &str) -> String {
    format!(
        "the rows of {path} are not known (after an earlier answer, or not all received from the server): the \
         client does not change them"
    )
}

impl FormState {
    fn journal_mut(&mut self, key: CollKey) -> &mut Journal {
        if let Some(i) = self.journal.iter().position(|(k, _)| *k == key) {
            return &mut self.journal[i].1;
        }
        self.journal.push((key, Journal::default()));
        let last = self.journal.len() - 1;
        &mut self.journal[last].1
    }

    fn rows_mut(&mut self, place: Place) -> Option<&mut Rows> {
        self.tables
            .iter_mut()
            .find(|(p, _)| *p == place)
            .and_then(|(_, r)| r.as_mut())
    }

    pub(super) fn tree(&self, place: usize) -> Option<&Tree> {
        self.trees
            .iter()
            .find(|(p, _)| *p == place)
            .and_then(|(_, t)| t.as_ref())
    }

    fn tree_mut(&mut self, place: usize) -> Option<&mut Tree> {
        self.trees
            .iter_mut()
            .find(|(p, _)| *p == place)
            .and_then(|(_, t)| t.as_mut())
    }

    fn sync(&mut self, place: Place, columns: &[FormField]) {
        let Some(mut cells) = self.rows(place).map(Rows::cells) else {
            return;
        };
        if let Some(lc) = columns.iter().position(is_line_number) {
            for (i, r) in cells.iter_mut().enumerate() {
                if let (Some(c), Ok(n)) = (r.get_mut(lc), i64::try_from(i + 1)) {
                    *c = Cell::Value(Value::Number(Decimal::from_i64(n)));
                }
            }
        }
        match place {
            (at, Some(ti)) => {
                if let AttrValue::Object { tables, .. } = &mut self.attrs[at].value
                    && let Some(t) = tables.get_mut(ti)
                {
                    t.2 = cells;
                }
            }
            (at, None) => {
                self.attrs[at].value = AttrValue::Rows {
                    columns: columns.to_vec(),
                    rows: cells,
                }
            }
        }
    }
}

pub(super) fn journal_xml(
    st: &FormState,
    key: CollKey,
    j: &Journal,
    table: &FormTable,
    types: &[MdType],
) -> Result<(String, usize), String> {
    let columns = &table.columns;
    match key {
        CollKey::Table(place) => {
            let rows = st
                .rows(place)
                .ok_or_else(|| not_known(table.field.display_name()))?;
            let full = j.reordered || j.changed.iter().any(|id| !j.added.contains(id));
            let first_added = if full {
                -1
            } else {
                rows.rows
                    .iter()
                    .position(|r| r.id.parse().is_ok_and(|id| j.added.contains(&id)))
                    .and_then(|p| i64::try_from(p).ok())
                    .unwrap_or(-1)
            };
            let line = columns.iter().position(is_line_number);
            let raw = rows.raw_table(columns, types);
            let mut cells: Vec<Vec<String>> = raw.rows.iter().map(|r| r.cells.clone()).collect();
            if let Some(lc) = line {
                for (i, r) in cells.iter_mut().enumerate() {
                    if let Some(c) = r.get_mut(lc) {
                        *c = format!("<uo:v>{}</uo:v>", i + 1);
                    }
                }
            }
            let mut items = String::new();
            for (i, r) in rows.rows.iter().enumerate() {
                if !r.id.parse().is_ok_and(|id| j.changed.contains(&id)) {
                    continue;
                }
                items.push_str(&format!(
                    "<uo:item index=\"{i}\" id=\"{}\"><uo:structure>{}</uo:structure></uo:item>",
                    escape_attr(&r.id),
                    cells[i].concat()
                ));
            }
            let mut x = format!(
                "<uo:v count=\"{}\" lastId=\"{}\" fullChanged=\"{full}\" firstAddedLine=\"{first_added}\">",
                rows.rows.len(),
                rows.last_id
            );
            if !j.ops.is_empty() {
                x.push_str(&format!(
                    "<uo:operations>{}</uo:operations>",
                    j.ops.concat()
                ));
            }
            if !items.is_empty() {
                x.push_str(&format!("<uo:items>{items}</uo:items>"));
            }
            let slices: Vec<&[String]> = cells.iter().map(Vec::as_slice).collect();
            x.push_str(&column_totals(&rows.columns, table, &slices));
            x.push_str("</uo:v>");
            Ok((x, j.ops.len()))
        }
        CollKey::Tree(place) => {
            let tree = st
                .tree(place)
                .ok_or_else(|| not_known(table.field.display_name()))?;
            let mut wanted: Vec<i64> = j.changed.clone();
            for id in &j.added {
                if let Some(n) = tree.nodes.get(id)
                    && n.parent != TOP
                {
                    wanted.push(n.parent);
                }
            }
            let mut items = String::new();
            for id in tree.preorder() {
                if !wanted.contains(&id) {
                    continue;
                }
                let Some(n) = tree.nodes.get(&id) else {
                    continue;
                };
                let cells: String = n
                    .cells
                    .iter()
                    .zip(&n.raw)
                    .zip(columns)
                    .map(|((c, r), col)| cell_xml(c, r, col, types))
                    .collect();
                items.push_str(&format!(
                    "<uo:item id=\"{id}\"><uo:structure>{cells}</uo:structure></uo:item>"
                ));
            }
            let mut x = String::from("<uo:v>");
            if !j.ops.is_empty() {
                x.push_str(&format!(
                    "<uo:operations>{}</uo:operations>",
                    j.ops.concat()
                ));
            }
            if !items.is_empty() {
                x.push_str(&format!("<uo:items>{items}</uo:items>"));
            }
            x.push_str("</uo:v>");
            Ok((x, j.ops.len()))
        }
    }
}

impl Journal {
    pub(super) fn is_empty(&self) -> bool {
        self.ops.is_empty() && self.changed.is_empty()
    }

    pub(super) fn applied(&self) -> &[SetValue] {
        &self.applied
    }
}

pub(super) fn table_of_key(st: &FormState, d: &Described, key: CollKey) -> Option<FormTable> {
    let a = st.attrs.get(key.attr())?;
    match (key, &st.kinds[key.attr()]) {
        (CollKey::Table((_, Some(ti))), Kind::Main) => d.data.as_ref()?.tables.get(ti).cloned(),
        (CollKey::Table((_, None)), Kind::Rows(columns))
        | (CollKey::Tree(_), Kind::Tree(columns)) => Some(FormTable {
            field: a.attribute.field.clone(),
            columns: columns.clone(),
            item: String::new(),
        }),
        _ => None,
    }
}

impl FormRun {
    pub(crate) fn set_list_order_read(&mut self, table: i64) {
        if let Some(l) = self.lists.iter_mut().find(|l| l.table == table) {
            l.order_unread = false;
        }
    }
}

impl crate::Session {
    pub fn coll_receive(
        &mut self,
        run: &mut FormRun,
        c: Coll,
        id: i64,
    ) -> Result<(), crate::SessionError> {
        for _ in 0..=run.coll_rows(c, None).map_or(0, |r| r.len()) {
            let Some(ask) = run.coll_fragment(c, id) else {
                return Ok(());
            };
            let answer = self.fragment(&ask)?;
            run.coll_complete(c, &ask, &answer)
                .map_err(|e| crate::SessionError::Form(super::FormError::Refused(e)))?;
        }
        Ok(())
    }
}

fn row_id(r: &Row) -> Result<i64, String> {
    parse_id(&r.id)
}

fn parse_id(id: &str) -> Result<i64, String> {
    id.parse().map_err(|_| format!("a row with the id {id:?}"))
}

impl FormRun {
    pub fn collection(&self, attr: usize, table: Option<usize>) -> Option<Coll> {
        let key = match (self.st.kinds.get(attr)?, table) {
            (Kind::Main, Some(ti)) => CollKey::Table((attr, Some(ti))),
            (Kind::Rows(_), None) => CollKey::Table((attr, None)),
            (Kind::Tree(_), None) => CollKey::Tree(attr),
            _ => return None,
        };
        table_of_key(&self.st, &self.d, key).map(|_| Coll(key))
    }

    pub fn set_cells_on_client(
        &mut self,
        tables: &[crate::write::TableEdit],
    ) -> Result<(), super::FormError> {
        let refused = |t: String| super::FormError::Refused(t);
        for t in tables {
            let c = self.collection_named(&t.name).ok_or_else(|| {
                refused(format!(
                    "{}: no table of the form data of this name",
                    t.name
                ))
            })?;
            if t.clear {
                return Err(refused(format!(
                    "{}: a table is not cleared before a client handler (not implemented)",
                    t.name
                )));
            }
            for r in &t.rows {
                let crate::write::RowEdit::Set { line, cells } = r else {
                    return Err(refused(format!(
                        "{}: rows are not added or deleted before a client handler (not implemented)",
                        t.name
                    )));
                };
                let rows = self.coll_rows(c, None).map_err(refused)?;
                let id = line
                    .checked_sub(1)
                    .and_then(|i| rows.get(i))
                    .copied()
                    .ok_or_else(|| {
                        refused(format!(
                            "{}[{line}]: no such row ({} rows)",
                            t.name,
                            rows.len()
                        ))
                    })?;
                let columns = self.coll_columns(c);
                for a in cells {
                    let col = columns
                        .iter()
                        .position(|f| crate::write::named(f, &a.name))
                        .ok_or_else(|| {
                            refused(format!("{}[{line}].{}: no such column", t.name, a.name))
                        })?;
                    let v = crate::write::field_value(&a.input, &columns[col], &self.types)
                        .map_err(|e| refused(format!("{}[{line}].{}: {e}", t.name, a.name)))?;
                    self.coll_set(c, id, col, v).map_err(refused)?;
                }
            }
        }
        Ok(())
    }

    pub fn set_node_on_client(
        &mut self,
        t: &crate::write::TableEdit,
        id: i64,
    ) -> Result<(), super::FormError> {
        let refused = |t: String| super::FormError::Refused(t);
        let c = self.collection_named(&t.name).ok_or_else(|| {
            refused(format!(
                "{}: no table of the form data of this name",
                t.name
            ))
        })?;
        if !self.coll_contains(c, id) {
            return Err(refused(format!("{}: no node {id}", t.name)));
        }
        let columns = self.coll_columns(c);
        for r in &t.rows {
            let crate::write::RowEdit::Set { cells, .. } = r else {
                return Err(refused(format!(
                    "{}: nodes are not added or deleted before a client handler (not implemented)",
                    t.name
                )));
            };
            for a in cells {
                let col = columns
                    .iter()
                    .position(|f| crate::write::named(f, &a.name))
                    .ok_or_else(|| {
                        refused(format!("{}[{id}].{}: no such column", t.name, a.name))
                    })?;
                let v = crate::write::field_value(&a.input, &columns[col], &self.types)
                    .map_err(|e| refused(format!("{}[{id}].{}: {e}", t.name, a.name)))?;
                self.coll_set(c, id, col, v).map_err(refused)?;
            }
        }
        Ok(())
    }

    pub fn collection_named(&self, name: &str) -> Option<Coll> {
        let attrs = self.attributes();
        let main = attrs.iter().position(|a| a.main);
        let own = attrs
            .iter()
            .position(|a| crate::write::named(&a.attribute.field, name));
        if let Some(c) = own.and_then(|at| self.collection(at, None)) {
            return Some(c);
        }
        let main = main?;
        let tail = match name.split_once('.') {
            Some((head, tail)) if same_name(head, attrs[main].attribute.field.display_name()) => {
                tail
            }
            _ => name,
        };
        self.table_collection(main, tail)
    }

    pub fn coll_is_record_set(&self, c: Coll) -> bool {
        match (c.0, self.d.data.as_ref()) {
            (CollKey::Table((_, Some(ti))), Some(d)) => {
                d.records.iter().any(|r| r.sets.contains(&ti))
            }
            _ => false,
        }
    }

    pub fn table_collection(&self, attr: usize, name: &str) -> Option<Coll> {
        let data = self.d.data.as_ref()?;
        if let Some((head, set)) = name.split_once('.') {
            let ti = data
                .records
                .iter()
                .filter(|r| crate::write::named(&r.field, head))
                .flat_map(|r| r.sets.iter())
                .copied()
                .find(|ti| crate::write::named(&data.tables[*ti].field, set))?;
            return self.collection(attr, Some(ti));
        }
        let ti = data
            .tables
            .iter()
            .enumerate()
            .filter(|(i, _)| !data.records.iter().any(|r| r.sets.contains(i)))
            .find(|(_, t)| crate::write::named(&t.field, name))
            .map(|(i, _)| i)?;
        self.collection(attr, Some(ti))
    }

    pub fn coll_uobject_path(&self, c: Coll) -> Result<String, String> {
        let CollKey::Table((at, table)) = c.0 else {
            return Err(format!(
                "{}: uobjects path of a value tree is not used (trees sort locally)",
                self.coll_path(c)
            ));
        };
        let attr_id = &self
            .st
            .attrs
            .get(at)
            .ok_or_else(|| not_known(&self.coll_path(c)))?
            .attribute
            .field
            .id;
        let a_idx = self
            .opened
            .properties
            .iter()
            .position(|(x, _)| x == attr_id)
            .unwrap_or(at);
        let Some(ti) = table else {
            return Ok(a_idx.to_string());
        };
        let data = self
            .d
            .data
            .as_ref()
            .ok_or_else(|| not_known(&self.coll_path(c)))?;
        if let Some(slot) = data
            .layout
            .iter()
            .position(|s| *s == super::Slot::Table(ti))
        {
            return Ok(format!("{a_idx} {slot}"));
        }
        if let Some((r, rec)) = data
            .records
            .iter()
            .enumerate()
            .find(|(_, r)| r.sets.contains(&ti))
            && let Some(slot) = data
                .layout
                .iter()
                .position(|s| *s == super::Slot::Records(r))
            && let Some(j) = rec.sets.iter().position(|&t| t == ti)
        {
            return Ok(format!("{a_idx} {slot} {j}"));
        }
        Err(format!(
            "{}: no slot in form data layout",
            self.coll_path(c)
        ))
    }

    pub fn coll_fragment(&self, c: Coll, id: i64) -> Option<FragmentAsk> {
        let CollKey::Table(place) = c.0 else {
            return None;
        };
        let p = self.st.partial(place)?;
        let id = id.to_string();
        let i = p.ids.iter().position(|x| *x == id)?;
        let ids = p.window(i)?;
        let path = self.coll_uobject_path(c).ok()?;
        Some(FragmentAsk {
            key: self.form.remote_key.clone(),
            path,
            ids,
        })
    }

    pub fn coll_complete(
        &mut self,
        c: Coll,
        ask: &FragmentAsk,
        answer: &[u8],
    ) -> Result<(), String> {
        let CollKey::Table(place) = c.0 else {
            return Err(format!("{}: no rows to ask", self.coll_path(c)));
        };
        let columns = self.coll_columns(c);
        let text = crate::xml::value_text(answer);
        let doc = xml_tree::parse(&text).map_err(|e| format!("getFragment: {e}"))?;
        let fragment = super::ws_children(doc.root_element(), "fragment")
            .next()
            .ok_or("getFragment: no fragment")?;
        let collection = uo_children(fragment)
            .find(|n| n.tag_name().name() == "collection")
            .ok_or("getFragment: no uo:collection")?;
        let path = self.coll_path(c);
        self.st
            .extend_partial(place, collection, &ask.ids, &columns, &self.types)
            .map_err(|e| format!("getFragment of {path}: {e}"))
    }

    fn coll_table(&self, c: Coll) -> Result<FormTable, String> {
        table_of_key(&self.st, &self.d, c.0).ok_or_else(|| "no such collection".to_string())
    }

    pub fn coll_is_tree(&self, c: Coll) -> bool {
        matches!(c.0, CollKey::Tree(_))
    }

    pub fn coll_columns(&self, c: Coll) -> Vec<FormField> {
        self.coll_table(c).map(|t| t.columns).unwrap_or_default()
    }

    pub fn coll_number_column(&self, c: Coll, column: &str) -> bool {
        self.coll_columns(c)
            .into_iter()
            .find(|f| crate::write::named(f, column))
            .and_then(|f| crate::object::implied_type(&f.ty, &self.types))
            .is_some_and(|t| t.ns() == crate::value::NS_XS && t.local() == "decimal")
    }

    pub fn coll_catalog_ref_type(&self, c: Coll, column: &str) -> Option<crate::value::TypeName> {
        let f = self
            .coll_columns(c)
            .into_iter()
            .find(|f| crate::write::named(f, column))?;
        let t = crate::object::implied_type(&f.ty, &self.types)?;
        (t.ns() == crate::value::NS_CONFIG && t.local().starts_with("CatalogRef.")).then_some(t)
    }

    pub fn coll_path(&self, c: Coll) -> String {
        let head = self.st.attrs[c.0.attr()]
            .attribute
            .field
            .display_name()
            .to_string();
        match (c.0, self.coll_table(c)) {
            (CollKey::Table((_, Some(_))), Ok(t)) => format!("{head}.{}", t.field.display_name()),
            _ => head,
        }
    }

    pub fn coll_rows(&self, c: Coll, parent: Option<i64>) -> Result<Vec<i64>, String> {
        match c.0 {
            CollKey::Table(place) => match (self.st.rows(place), place) {
                (Some(rows), _) => rows.rows.iter().map(row_id).collect(),
                (None, _) => match self.st.partial(place) {
                    Some(p) => p.ids.iter().map(|id| parse_id(id)).collect(),
                    None => Err(not_known(&self.coll_path(c))),
                },
            },
            CollKey::Tree(place) => {
                let t = self
                    .st
                    .tree(place)
                    .ok_or_else(|| not_known(&self.coll_path(c)))?;
                t.siblings(parent.unwrap_or(TOP)).cloned()
            }
        }
    }

    pub fn coll_parent(&self, c: Coll, id: i64) -> Option<i64> {
        let CollKey::Tree(place) = c.0 else {
            return None;
        };
        self.st
            .tree(place)?
            .nodes
            .get(&id)
            .map(|n| n.parent)
            .filter(|p| *p != TOP)
    }

    pub fn coll_contains(&self, c: Coll, id: i64) -> bool {
        match c.0 {
            CollKey::Table(place) => {
                let id = id.to_string();
                match (self.st.rows(place), place) {
                    (Some(r), _) => r.rows.iter().any(|x| x.id == id),
                    (None, _) => self.st.partial(place).is_some_and(|p| p.ids.contains(&id)),
                }
            }
            CollKey::Tree(place) => self
                .st
                .tree(place)
                .is_some_and(|t| t.nodes.contains_key(&id)),
        }
    }

    pub fn coll_cell(&self, c: Coll, id: i64, col: usize) -> Result<Cell, String> {
        let columns = self.coll_columns(c);
        match c.0 {
            CollKey::Table(place) => {
                let (i, row) = match (self.st.rows(place), place) {
                    (Some(rows), _) => {
                        let i = rows
                            .rows
                            .iter()
                            .position(|r| r.id == id.to_string())
                            .ok_or_else(|| format!("no row {id}"))?;
                        (i, rows.rows[i].clone())
                    }
                    (None, _) => {
                        let p = self
                            .st
                            .partial(place)
                            .ok_or_else(|| not_known(&self.coll_path(c)))?;
                        let i = p
                            .ids
                            .iter()
                            .position(|x| *x == id.to_string())
                            .ok_or_else(|| format!("no row {id}"))?;
                        let Some(row) = p.row_of(&id.to_string()) else {
                            return Err(not_received(&self.coll_path(c), id));
                        };
                        (i, row)
                    }
                };
                if columns.get(col).is_some_and(is_line_number) {
                    let n = i64::try_from(i + 1).map_err(|e| e.to_string())?;
                    return Ok(Cell::Value(Value::Number(Decimal::from_i64(n))));
                }
                row.cells
                    .get(col)
                    .cloned()
                    .ok_or_else(|| format!("no column {col}"))
            }
            CollKey::Tree(place) => {
                let t = self
                    .st
                    .tree(place)
                    .ok_or_else(|| not_known(&self.coll_path(c)))?;
                t.nodes
                    .get(&id)
                    .and_then(|n| n.cells.get(col).cloned())
                    .ok_or_else(|| format!("no node {id}"))
            }
        }
    }

    pub fn coll_value(&self, c: Coll, col: usize, v: Value) -> Result<Value, String> {
        let columns = self.coll_columns(c);
        let column = columns.get(col).ok_or_else(|| format!("no column {col}"))?;
        let path = format!("{}.{}", self.coll_path(c), column.display_name());
        if is_line_number(column) {
            return Err(format!(
                "{path}: the line number is given by the order of the rows"
            ));
        }
        settable(column, &path).map_err(|e| e.to_string())?;
        field_value(&Input::Value(v), column, &self.types).map_err(|e| format!("{path}: {e}"))
    }

    pub fn coll_set(&mut self, c: Coll, id: i64, col: usize, v: Value) -> Result<(), String> {
        let v = self.coll_value(c, col, v)?;
        let columns = self.coll_columns(c);
        let column = columns.get(col).ok_or_else(|| format!("no column {col}"))?;
        let path = format!("{}.{}", self.coll_path(c), column.display_name());
        let shown;
        let old = match c.0 {
            CollKey::Table(place) => {
                let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
                let i = rows
                    .rows
                    .iter()
                    .position(|r| r.id == id.to_string())
                    .ok_or_else(|| format!("no row {id}"))?;
                shown = format!("{}[{}].{}", self.coll_path(c), i + 1, column.display_name());
                let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
                std::mem::replace(&mut rows.rows[i].cells[col], Cell::Value(v.clone()))
            }
            CollKey::Tree(place) => {
                let base = self.coll_path(c);
                let t = self.st.tree_mut(place).ok_or_else(|| not_known(&path))?;
                shown = format!("{base}{}.{}", t.path(id), column.display_name());
                let n = t
                    .nodes
                    .get_mut(&id)
                    .ok_or_else(|| format!("no node {id}"))?;
                std::mem::replace(&mut n.cells[col], Cell::Value(v.clone()))
            }
        };
        if let CollKey::Table(place) = c.0 {
            self.st.sync(place, &columns);
        }
        let j = self.st.journal_mut(c.0);
        j.touch(id);
        j.applied.push(SetValue {
            path: shown,
            old: Some(super::FormValue::Cell(old)),
            new: Some(super::FormValue::Cell(Cell::Value(v))),
        });
        Ok(())
    }

    pub fn coll_add_by_user(&mut self, c: Coll, table: i64) -> Result<i64, String> {
        let id = self.coll_insert(c, None, None)?;
        let Some(field) = self
            .opened
            .active_fields
            .iter()
            .find(|(t, _)| t.parse::<i64>().ok() == Some(table))
            .map(|(_, f)| f.clone())
        else {
            return Ok(id);
        };
        let CollKey::Table(place) = c.0 else {
            return Err(format!(
                "{}: a field of activity of a tree",
                self.coll_path(c)
            ));
        };
        let columns = self.coll_columns(c);
        let path = self.coll_path(c);
        let k = columns
            .iter()
            .position(|col| col.id == field)
            .ok_or_else(|| format!("{path}: the field of activity {field} is not a column"))?;
        let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
        let (cell, raw) = match rows.rows.first() {
            Some(first) if rows.rows.len() > 1 => (first.cells[k].clone(), first.raw[k].clone()),
            _ => (
                Cell::Value(Value::Bool(true)),
                "<uo:v>true</uo:v>".to_string(),
            ),
        };
        let row = rows
            .rows
            .iter_mut()
            .find(|r| r.id == id.to_string())
            .ok_or_else(|| format!("no row {id}"))?;
        row.cells[k] = cell;
        row.raw[k] = raw;
        Ok(id)
    }

    pub fn coll_insert(
        &mut self,
        c: Coll,
        parent: Option<i64>,
        index: Option<usize>,
    ) -> Result<i64, String> {
        let columns = self.coll_columns(c);
        let path = self.coll_path(c);
        let cells: Vec<Cell> = columns
            .iter()
            .map(|col| Cell::Value(empty_value(col, &self.types)))
            .collect();
        match c.0 {
            CollKey::Table(place) => {
                if parent.is_some() {
                    return Err(format!("{path}: a table has no parent rows"));
                }
                let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
                let at = index.unwrap_or(rows.rows.len());
                if at > rows.rows.len() {
                    return Err(format!("{path}: no place {at} of {} rows", rows.rows.len()));
                }
                rows.last_id += 1;
                let id = rows.last_id;
                let mut cells = cells;
                let mut raw: Vec<String> = cells
                    .iter()
                    .zip(&columns)
                    .map(|(c, col)| cell_xml(c, "<uo:v/>", col, &self.types))
                    .collect();
                for (k, col) in columns.iter().enumerate() {
                    if let Some((text, x)) = platform_empty(col) {
                        cells[k] = Cell::Raw(text.to_string());
                        raw[k] = x.to_string();
                    }
                }
                rows.rows.insert(
                    at,
                    Row {
                        id: id.to_string(),
                        cells,
                        raw,
                    },
                );
                self.st.sync(place, &columns);
                let j = self.st.journal_mut(c.0);
                j.ops.push(format!("<uo:add index=\"{at}\" id=\"{id}\"/>"));
                j.touch(id);
                j.added.push(id);
                j.applied.push(SetValue {
                    path: format!("{path}[+{}]", at + 1),
                    old: None,
                    new: None,
                });
                Ok(id)
            }
            CollKey::Tree(place) => {
                let t = self.st.tree_mut(place).ok_or_else(|| not_known(&path))?;
                let p = parent.unwrap_or(TOP);
                let at = match index {
                    Some(i) => i,
                    None => t.siblings(p)?.len(),
                };
                let id = t.last_id + 1;
                t.insert(p, at, id, cells)?;
                let shown = format!("{path}{}", t.path(id));
                let shown = match shown.rfind('[') {
                    Some(k) => format!("{}[+{}", &shown[..k], &shown[k + 1..]),
                    None => shown,
                };
                let j = self.st.journal_mut(c.0);
                j.ops.push(format!(
                    "<uo:add parentId=\"{p}\" index=\"{at}\" id=\"{id}\"/>"
                ));
                j.touch(id);
                j.added.push(id);
                j.applied.push(SetValue {
                    path: shown,
                    old: None,
                    new: None,
                });
                Ok(id)
            }
        }
    }

    pub fn coll_remove(
        &mut self,
        c: Coll,
        parent: Option<i64>,
        index: usize,
    ) -> Result<(), String> {
        let columns = self.coll_columns(c);
        let path = self.coll_path(c);
        match c.0 {
            CollKey::Table(place) => {
                let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
                if index >= rows.rows.len() {
                    return Err(format!("{path}: no row {index} of {}", rows.rows.len()));
                }
                let gone = rows.rows.remove(index);
                self.st.sync(place, &columns);
                let j = self.st.journal_mut(c.0);
                j.ops.push(format!("<uo:remove index=\"{index}\"/>"));
                if let Ok(id) = gone.id.parse() {
                    j.forget(&[id]);
                }
                j.reordered = true;
                j.applied.push(SetValue {
                    path: format!("{path}[{}]", index + 1),
                    old: None,
                    new: None,
                });
            }
            CollKey::Tree(place) => {
                let t = self.st.tree_mut(place).ok_or_else(|| not_known(&path))?;
                let p = parent.unwrap_or(TOP);
                let shown = t
                    .siblings(p)?
                    .get(index)
                    .map(|id| format!("{path}{}", t.path(*id)))
                    .unwrap_or_else(|| path.clone());
                let gone = t.remove(p, index)?;
                let j = self.st.journal_mut(c.0);
                j.ops
                    .push(format!("<uo:remove parentId=\"{p}\" index=\"{index}\"/>"));
                j.forget(&gone);
                j.reordered = true;
                j.applied.push(SetValue {
                    path: shown,
                    old: None,
                    new: None,
                });
            }
        }
        Ok(())
    }

    pub fn coll_clear(&mut self, c: Coll, parent: Option<i64>) -> Result<(), String> {
        let columns = self.coll_columns(c);
        let path = self.coll_path(c);
        match c.0 {
            CollKey::Table(place) => {
                let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
                rows.rows.clear();
                self.st.sync(place, &columns);
                let j = self.st.journal_mut(c.0);
                j.ops.push("<uo:clear/>".to_string());
                j.changed.clear();
                j.added.clear();
                j.reordered = true;
                j.applied.push(SetValue {
                    path,
                    old: None,
                    new: None,
                });
            }
            CollKey::Tree(_) => {
                while !self.coll_rows(c, parent)?.is_empty() {
                    self.coll_remove(c, parent, 0)?;
                }
            }
        }
        Ok(())
    }

    pub fn coll_unsent(&self) -> Vec<SetValue> {
        self.st
            .journal
            .iter()
            .flat_map(|(_, j)| j.applied.iter().cloned())
            .collect()
    }

    pub fn coll_move(&mut self, c: Coll, index: usize, delta: i64) -> Result<(), String> {
        let columns = self.coll_columns(c);
        let path = self.coll_path(c);
        let CollKey::Table(place) = c.0 else {
            return Err(format!(
                "{path}: moving the nodes of a tree on the client is not observed (not implemented)"
            ));
        };
        let rows = self.st.rows_mut(place).ok_or_else(|| not_known(&path))?;
        let len = rows.rows.len();
        let to = i64::try_from(index)
            .ok()
            .and_then(|i| i.checked_add(delta))
            .and_then(|t| usize::try_from(t).ok())
            .filter(|t| *t < len && index < len)
            .ok_or_else(|| {
                format!("{path}: the row {index} is not moved by {delta} of {len} rows")
            })?;
        if delta == 0 {
            return Ok(());
        }
        let row = rows.rows.remove(index);
        rows.rows.insert(to, row);
        self.st.sync(place, &columns);
        let j = self.st.journal_mut(c.0);
        j.ops
            .push(format!("<uo:move index=\"{index}\" delta=\"{delta}\"/>"));
        j.reordered = true;
        Ok(())
    }
}
