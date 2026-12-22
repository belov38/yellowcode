use roxmltree::{Document, Node};

use super::coll::{CollKey, Journal, Tree};
use super::items::Dd;
use super::{
    AttrValue, Described, FormAttr, FormError, Period, Slot, field_cell, main_value, own_value,
    positions, raw_of, shape, ws_children,
};
use crate::answer::{NS_WS, attr};
use crate::formdescr::{FormField, NS_UO};
use crate::metadata::MdType;
use crate::object::{Cell, implied_type, uo_children};
use crate::value::{NS_CONFIG, NS_CORE, NS_XS};
use crate::write::{RawRow, RawTable, value_xml};

const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(super) const PERIOD: &str = "2fdc88ec-7c9b-43cd-8ba5-873f043bdd88";

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Kind {
    Main,
    Sheet,
    Rows(Vec<FormField>),
    Tree(Vec<FormField>),
    Period,
    Object(String),
    Value,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) cells: Vec<Cell>,
    pub(super) raw: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Rows {
    pub(super) last_id: i64,
    pub(super) rows: Vec<Row>,
    pub(super) columns: Vec<String>,
}

impl Rows {
    pub(super) fn raw_table(&self, columns: &[FormField], types: &[MdType]) -> RawTable {
        RawTable {
            last_id: self.last_id,
            rows: self
                .rows
                .iter()
                .map(|r| RawRow {
                    id: r.id.clone(),
                    cells: r
                        .cells
                        .iter()
                        .zip(columns)
                        .zip(&r.raw)
                        .map(|((c, col), raw)| match c {
                            Cell::Value(v) => value_xml(v, implied_type(&col.ty, types).is_none())
                                .unwrap_or_else(|_| raw.clone()),
                            Cell::Raw(_) => raw.clone(),
                        })
                        .collect(),
                })
                .collect(),
            columns: self.columns.clone(),
        }
    }

    pub(super) fn cells(&self) -> Vec<Vec<Cell>> {
        self.rows.iter().map(|r| r.cells.clone()).collect()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Partial {
    pub(super) ids: Vec<String>,
    slots: Vec<Option<(Vec<Cell>, Vec<String>)>>,
    last_id: i64,
    fetches: u32,
}

const WINDOW_ROWS: usize = 35;

const WINDOWS: u32 = 3;

impl Partial {
    pub(super) fn read(
        n: Node,
        columns: &[FormField],
        types: &[MdType],
    ) -> Result<Partial, String> {
        let ids: Vec<String> = n
            .attribute("ids")
            .ok_or("a full value without ids")?
            .split_ascii_whitespace()
            .map(str::to_string)
            .collect();
        let count: usize = n
            .attribute("count")
            .and_then(|c| c.parse().ok())
            .ok_or("a full value without its count")?;
        if count != ids.len() {
            return Err(format!("{} ids for count {count}", ids.len()));
        }
        let mut slots = vec![None; ids.len()];
        let mut given = 0;
        for c in uo_children(n).filter(|c| c.tag_name().name() != "column") {
            if c.tag_name().name() != "item" {
                return Err(format!(
                    "uo:{} in a partial full value",
                    c.tag_name().name()
                ));
            }
            let index = op_index(c, "index")?;
            let id = attr(c, "id").ok_or("uo:item without its id")?;
            if index != given || ids.get(index) != Some(&id) {
                return Err(format!(
                    "uo:item {index} with the id {id} out of the order of ids"
                ));
            }
            slots[index] = Some(row_cells(c, columns, types)?);
            given += 1;
        }
        if given >= ids.len() {
            return Err("a full value with all its rows".to_string());
        }
        let last_id = match n.attribute("lastId") {
            Some(last) => last.parse().map_err(|_| format!("bad lastId {last:?}"))?,
            None => Rows::default().last_id,
        };
        Ok(Partial {
            ids,
            slots,
            last_id,
            fetches: 0,
        })
    }

    pub(super) fn row_of(&self, id: &str) -> Option<Row> {
        let i = self.ids.iter().position(|x| x == id)?;
        let (cells, raw) = self.slots[i].clone()?;
        Some(Row {
            id: id.to_string(),
            cells,
            raw,
        })
    }

    pub(super) fn window(&self, i: usize) -> Option<Vec<String>> {
        if self.slots.get(i)?.is_some() {
            return None;
        }
        let mut at: Vec<usize> = if self.fetches < WINDOWS {
            std::iter::once(i)
                .chain((i + 1..self.slots.len()).filter(|&j| self.slots[j].is_none()))
                .chain((0..i).rev().filter(|&j| self.slots[j].is_none()))
                .take(WINDOW_ROWS)
                .collect()
        } else {
            (0..self.slots.len())
                .filter(|&j| self.slots[j].is_none())
                .collect()
        };
        let num = |j: &usize| self.ids[*j].parse::<i64>().unwrap_or(i64::MAX);
        at.sort_by_key(num);
        Some(at.into_iter().map(|j| self.ids[j].clone()).collect())
    }

    pub(super) fn extend(
        &mut self,
        fragment: Node,
        asked: &[String],
        columns: &[FormField],
        types: &[MdType],
    ) -> Result<Option<Rows>, String> {
        let mut got = std::collections::HashMap::new();
        for item in uo_children(fragment).filter(|c| c.tag_name().name() == "item") {
            let id = attr(item, "id").ok_or("uo:item without its id")?;
            let row = row_cells(item, columns, types)?;
            if got.insert(id.clone(), row).is_some() {
                return Err(format!("the row {id} twice in the fragment"));
            }
        }
        let mut places = Vec::new();
        for id in asked {
            let i = self
                .ids
                .iter()
                .position(|x| x == id)
                .filter(|&i| self.slots[i].is_none())
                .ok_or_else(|| format!("the row {id} asked is not one not given"))?;
            let row = got
                .remove(id)
                .ok_or_else(|| format!("the fragment has no row {id}"))?;
            places.push((i, row));
        }
        if let Some(id) = got.keys().next() {
            return Err(format!("the fragment has the row {id} not asked"));
        }
        for (i, row) in places {
            self.slots[i] = Some(row);
        }
        if self.fetches < WINDOWS {
            self.fetches += 1;
        }
        if self.slots.iter().any(Option::is_none) {
            return Ok(None);
        }
        let rows = self
            .ids
            .iter()
            .zip(&self.slots)
            .filter_map(|(id, s)| {
                s.clone().map(|(cells, raw)| Row {
                    id: id.clone(),
                    cells,
                    raw,
                })
            })
            .collect();
        Ok(Some(Rows {
            rows,
            last_id: self.last_id,
            ..Rows::default()
        }))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NamedArea {
    pub(super) name: String,
    pub(super) rect: [u32; 4],
}

pub(super) fn named_areas(n: Node) -> Vec<NamedArea> {
    fn child<'a, 'i>(x: Node<'a, 'i>, local: &str) -> Option<Node<'a, 'i>> {
        x.children()
            .find(|c| c.is_element() && c.tag_name().name() == local)
    }
    fn text(x: Node, local: &str) -> Option<String> {
        child(x, local)
            .and_then(|c| c.text())
            .map(|s| s.trim().to_string())
    }
    let mut out = Vec::new();
    for item in n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "namedItem")
    {
        let cells = item
            .attribute((NS_XSI, "type"))
            .is_some_and(|t| t.rsplit(':').next() == Some("NamedItemCells"));
        let (Some(name), Some(area)) = (text(item, "name"), child(item, "area")) else {
            continue;
        };
        if !cells || text(area, "type").as_deref() != Some("Rectangle") {
            continue;
        }
        let num = |local: &str| text(area, local).and_then(|v| v.parse::<u32>().ok());
        if let (Some(r0), Some(c0), Some(r1), Some(c1)) = (
            num("beginRow"),
            num("beginColumn"),
            num("endRow"),
            num("endColumn"),
        ) {
            out.push(NamedArea {
                name,
                rect: [r0, c0, r1, c1],
            });
        }
    }
    out
}

pub(super) type Place = (usize, Option<usize>);

#[derive(Debug, Clone)]
pub(super) struct FormState {
    pub(super) attrs: Vec<FormAttr>,
    pub(super) kinds: Vec<Kind>,
    pub(super) tables: Vec<(Place, Option<Rows>)>,
    pub(super) trees: Vec<(usize, Option<Tree>)>,
    pub(super) partial: Vec<(Place, Partial)>,
    pub(super) sheet_areas: Vec<(usize, Vec<NamedArea>)>,
    pub(super) sheet_docs: Vec<(usize, crate::spreadsheet::SheetChanges)>,
    pub(super) sheet_trees: Vec<(usize, crate::spreadsheet_common::SheetTree)>,
    pub(super) journal: Vec<(CollKey, Journal)>,
    pub(super) object_slots: Vec<(usize, Vec<String>)>,
    pub(super) sin: u64,
    pub(super) seq: u64,
    pub(super) desc: u64,
    pub(super) dd: Option<Dd>,
}

fn op_index(n: Node, name: &str) -> Result<usize, String> {
    n.attribute(name)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("uo:{} without its {name}", n.tag_name().name()))
}

fn op_id(n: Node, name: &str) -> Result<i64, String> {
    n.attribute(name)
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| format!("uo:{} without its {name}", n.tag_name().name()))
}

pub(super) fn row_cells(
    item: Node,
    columns: &[FormField],
    types: &[MdType],
) -> Result<(Vec<Cell>, Vec<String>), String> {
    let holder = uo_children(item)
        .find(|c| c.tag_name().name() == "structure")
        .unwrap_or(item);
    let values: Vec<Node> = uo_children(holder)
        .filter(|v| v.tag_name().name() == "v")
        .collect();
    if let Some(sparse) = crate::formdescr::sparse_nodes(holder, &values, columns.len())? {
        let cells = sparse
            .iter()
            .zip(columns)
            .map(|(opt_v, c)| match opt_v {
                Some(v) => field_cell(*v, c, types),
                None => Cell::Raw(String::new()),
            })
            .collect();
        let raw = sparse
            .iter()
            .map(|opt_v| opt_v.map(raw_of).unwrap_or_default())
            .collect();
        return Ok((cells, raw));
    }
    if values.len() != columns.len() {
        return Err(format!(
            "a row of {} values for {} columns",
            values.len(),
            columns.len()
        ));
    }
    Ok((
        values
            .iter()
            .zip(columns)
            .map(|(v, c)| field_cell(*v, c, types))
            .collect(),
        values.iter().map(|v| raw_of(*v)).collect(),
    ))
}

pub(super) fn apply_rows(
    rows: &mut Rows,
    n: Node,
    columns: &[FormField],
    types: &[MdType],
) -> Result<(), String> {
    let mut given_columns = Vec::new();
    let set_item = |rows: &mut Rows, item: Node| -> Result<(), String> {
        let index = op_index(item, "index")?;
        let id = attr(item, "id").ok_or("uo:item without its id")?;
        let (cells, raw) = row_cells(item, columns, types)?;
        let row = Row { id, cells, raw };
        match index.cmp(&rows.rows.len()) {
            std::cmp::Ordering::Less if rows.rows[index].id != row.id => {
                return Err(format!(
                    "uo:item {index} has the id {} of a row {}",
                    row.id, rows.rows[index].id
                ));
            }
            std::cmp::Ordering::Less => rows.rows[index] = row,
            std::cmp::Ordering::Equal => rows.rows.push(row),
            std::cmp::Ordering::Greater => {
                return Err(format!("uo:item {index} after {} rows", rows.rows.len()));
            }
        }
        Ok(())
    };
    let placeholder = |id: String| Row {
        id,
        cells: Vec::new(),
        raw: Vec::new(),
    };
    for c in uo_children(n) {
        match c.tag_name().name() {
            "operations" => {
                for op in uo_children(c) {
                    let len = rows.rows.len();
                    match op.tag_name().name() {
                        "add" => {
                            let at = op_index(op, "index")?;
                            if at > len {
                                return Err(format!("uo:add at {at} of {len} rows"));
                            }
                            rows.rows
                                .insert(at, placeholder(op_id(op, "id")?.to_string()));
                        }
                        "addRange" => {
                            let (from, to) = (op_index(op, "index1")?, op_index(op, "index2")?);
                            let start = op_id(op, "startId")?;
                            if from > len || to < from {
                                return Err(format!("uo:addRange {from}..{to} of {len} rows"));
                            }
                            for (k, at) in (from..=to).enumerate() {
                                let id = start + i64::try_from(k).map_err(|e| e.to_string())?;
                                rows.rows.insert(at, placeholder(id.to_string()));
                            }
                        }
                        "remove" => {
                            let at = op_index(op, "index")?;
                            if at >= len {
                                return Err(format!("uo:remove at {at} of {len} rows"));
                            }
                            rows.rows.remove(at);
                        }
                        "clear" => rows.rows.clear(),
                        "move" => {
                            let at = op_index(op, "index")?;
                            let delta = op_id(op, "delta")?;
                            let to = i64::try_from(at).map_err(|e| e.to_string())? + delta;
                            let to = usize::try_from(to)
                                .map_err(|_| format!("uo:move {at} by {delta}"))?;
                            if at >= len || to >= len {
                                return Err(format!("uo:move {at} by {delta} of {len} rows"));
                            }
                            let row = rows.rows.remove(at);
                            rows.rows.insert(to, row);
                        }
                        "swap" => {
                            let (a, b) = (op_index(op, "index1")?, op_index(op, "index2")?);
                            if a >= len || b >= len {
                                return Err(format!("uo:swap {a} {b} of {len} rows"));
                            }
                            rows.rows.swap(a, b);
                        }
                        other => return Err(format!("unknown operation uo:{other}")),
                    }
                }
            }
            "items" => {
                for item in uo_children(c).filter(|i| i.tag_name().name() == "item") {
                    set_item(rows, item)?;
                }
            }
            "item" => set_item(rows, c)?,
            "column" => given_columns.push(raw_of(c)),
            other => return Err(format!("unexpected uo:{other} in a collection")),
        }
    }
    if let Some(count) = n.attribute("count") {
        let count: usize = count.parse().map_err(|_| format!("bad count {count:?}"))?;
        if count != rows.rows.len() {
            return Err(format!("{} rows for count {count}", rows.rows.len()));
        }
    }
    if let Some(last) = n.attribute("lastId") {
        rows.last_id = last.parse().map_err(|_| format!("bad lastId {last:?}"))?;
    }
    if rows.rows.iter().any(|r| r.cells.len() != columns.len()) {
        return Err("an added row without its values".to_string());
    }
    if !given_columns.is_empty() {
        rows.columns = given_columns;
    }
    Ok(())
}

pub(super) fn period_of(n: Node) -> Option<Period> {
    let core = |local: &str| {
        n.children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().namespace() == Some(NS_CORE)
                    && c.tag_name().name() == local
            })
            .map(|c| c.text().unwrap_or("").to_string())
    };
    let variant = core("variant")?;
    let custom = variant == "Custom";
    Some(Period {
        variant,
        start: core("startDate").filter(|_| custom),
        end: core("endDate").filter(|_| custom),
    })
}

pub(super) fn kinds_of(data: &Described, attrs: &[FormAttr]) -> Vec<Kind> {
    attrs
        .iter()
        .map(|f| {
            let a = &f.attribute;
            if f.main && data.data.is_some() {
                Kind::Main
            } else if a.is_spreadsheet() {
                Kind::Sheet
            } else if let Some(columns) = a.object.as_ref().and_then(|s| data.collections.get(s)) {
                Kind::Rows(columns.clone())
            } else if let Some(columns) = a.object.as_ref().and_then(|s| data.trees.get(s)) {
                Kind::Tree(columns.clone())
            } else if data.objects.contains_key(&a.field.id) {
                Kind::Object(a.field.id.clone())
            } else if a.field.ty.ids.len() == 1 && a.field.ty.ids[0].eq_ignore_ascii_case(PERIOD) {
                Kind::Period
            } else {
                Kind::Value
            }
        })
        .collect()
}

#[allow(
    clippy::too_many_arguments,
    reason = "the value, its place and kind, the description, and the three lists of collections it fills"
)]
fn full_value(
    n: Node,
    place: usize,
    a: &FormAttr,
    k: &Kind,
    data: &Described,
    types: &[MdType],
    tables: &mut Vec<(Place, Option<Rows>)>,
    trees: &mut Vec<(usize, Option<Tree>)>,
    partial: &mut Vec<(Place, Partial)>,
) -> AttrValue {
    match (k, &data.data) {
        (Kind::Tree(columns), _) => {
            trees.push((place, Tree::read(n, columns, types).ok()));
            AttrValue::Other(raw_of(n))
        }
        (Kind::Main, Some(d)) => {
            let v = main_value(n, d, types);
            let values: Vec<Node> = uo_children(n)
                .filter(|v| v.tag_name().name() == "v")
                .collect();
            let slot_nodes = match crate::formdescr::sparse_nodes(n, &values, d.layout.len()) {
                Ok(Some(sparse)) => sparse,
                Ok(None) if values.len() == d.layout.len() => {
                    values.into_iter().map(Some).collect()
                }
                _ => Vec::new(),
            };
            for (opt_x, slot) in slot_nodes.iter().zip(&d.layout) {
                if let Slot::Table(ti) = slot {
                    let columns = &d.tables[*ti].columns;
                    let rows = match opt_x {
                        Some(x) => {
                            let mut rows = Rows::default();
                            match apply_rows(&mut rows, *x, columns, types) {
                                Ok(()) => Some(rows),
                                Err(_) => {
                                    if let Ok(p) = Partial::read(*x, columns, types) {
                                        partial.push(((place, Some(*ti)), p));
                                    }
                                    None
                                }
                            }
                        }
                        None => Some(Rows::default()),
                    };
                    tables.push(((place, Some(*ti)), rows));
                }
                if let Slot::Records(r) = slot {
                    let given = match opt_x {
                        Some(x) => {
                            super::record_set_collections(*x, &d.records[*r], "logForm/query")
                                .unwrap_or_default()
                        }
                        None => Vec::new(),
                    };
                    for ti in &d.records[*r].sets {
                        let rows = given.iter().find(|(g, _)| g == ti).and_then(|(_, c)| {
                            let mut rows = Rows::default();
                            apply_rows(&mut rows, *c, &d.tables[*ti].columns, types)
                                .is_ok()
                                .then_some(rows)
                        });
                        tables.push(((place, Some(*ti)), rows));
                    }
                }
            }
            v
        }
        (Kind::Rows(columns), _) => {
            let mut rows = Rows::default();
            match apply_rows(&mut rows, n, columns, types) {
                Ok(()) => {
                    let v = AttrValue::Rows {
                        columns: columns.clone(),
                        rows: rows.cells(),
                    };
                    tables.push(((place, None), Some(rows)));
                    v
                }
                Err(_) => {
                    tables.push(((place, None), None));
                    if let Ok(p) = Partial::read(n, columns, types) {
                        partial.push(((place, None), p));
                    }
                    AttrValue::Other(raw_of(n))
                }
            }
        }
        (Kind::Period, _) => {
            period_of(n).map_or_else(|| AttrValue::Other(raw_of(n)), AttrValue::Period)
        }
        (Kind::Object(id), _) => match data.objects.get(id) {
            Some(d) => main_value(n, d, types),
            None => AttrValue::Other(raw_of(n)),
        },
        _ => own_value(n, &a.attribute, types),
    }
}

impl FormState {
    pub(super) fn from_values(
        mut attrs: Vec<FormAttr>,
        values: &[Option<Node>],
        data: &Described,
        types: &[MdType],
    ) -> FormState {
        let kinds = kinds_of(data, &attrs);
        let mut tables = Vec::new();
        let mut trees = Vec::new();
        let mut partial = Vec::new();
        let mut sheet_areas = Vec::new();
        let mut sheet_docs = Vec::new();
        let mut sheet_trees = Vec::new();
        let mut object_slots = Vec::new();
        for (place, (a, v)) in attrs.iter_mut().zip(values).enumerate() {
            a.value = match v {
                Some(n) => full_value(
                    *n,
                    place,
                    a,
                    &kinds[place],
                    data,
                    types,
                    &mut tables,
                    &mut trees,
                    &mut partial,
                ),
                None => AttrValue::Other(String::new()),
            };
            if let (Kind::Sheet, Some(n)) = (&kinds[place], v) {
                sheet_areas.push((place, named_areas(*n)));
                let mut count = crate::spreadsheet::CellCount::default();
                if let Ok(doc) = crate::spreadsheet::read_document(
                    *n,
                    false,
                    crate::spreadsheet::DEFAULT_LIMITS,
                    &mut count,
                ) {
                    sheet_docs.push((place, doc));
                }
                if let Ok(t) = crate::spreadsheet_common::SheetTree::read(*n) {
                    sheet_trees.push((place, t));
                }
            }
            if let (Kind::Object(id), Some(n)) = (&kinds[place], v)
                && let Some(d) = data.objects.get(id)
            {
                let slots: Vec<String> = uo_children(*n)
                    .filter(|x| x.tag_name().name() == "v")
                    .map(raw_of)
                    .collect();
                if slots.len() == d.layout.len() {
                    object_slots.push((place, slots));
                }
            }
        }
        FormState {
            attrs,
            kinds,
            tables,
            trees,
            partial,
            sheet_areas,
            sheet_docs,
            sheet_trees,
            journal: Vec::new(),
            object_slots,
            sin: 0,
            seq: 0,
            desc: 0,
            dd: None,
        }
    }

    pub(super) fn description_counters(&mut self, root: Node) {
        let Some(p) = ws_children(root, "pdchs").next() else {
            return;
        };
        let c = |name: &str| p.attribute(name).and_then(|v| v.parse::<u64>().ok());
        if let Some(d) = c("sin") {
            self.desc = d;
        }
        if let (Some(sin), Some(seq)) = (c("sinUo"), c("seqUo")) {
            (self.sin, self.seq) = (sin, seq);
        }
    }

    pub(super) fn rows(&self, place: Place) -> Option<&Rows> {
        self.tables
            .iter()
            .find(|(p, _)| *p == place)
            .and_then(|(_, r)| r.as_ref())
    }

    pub(super) fn partial(&self, place: Place) -> Option<&Partial> {
        self.partial
            .iter()
            .find(|(p, _)| *p == place)
            .map(|(_, x)| x)
    }

    pub(super) fn extend_partial(
        &mut self,
        place: Place,
        fragment: Node,
        asked: &[String],
        columns: &[FormField],
        types: &[MdType],
    ) -> Result<(), String> {
        let p = self
            .partial
            .iter()
            .find(|(p, _)| *p == place)
            .map(|(_, p)| p)
            .ok_or_else(|| format!("no partial full value at {place:?}"))?;
        let mut p = p.clone();
        let done = p.extend(fragment, asked, columns, types)?;
        let Some(rows) = done else {
            if let Some((_, x)) = self.partial.iter_mut().find(|(x, _)| *x == place) {
                *x = p;
            }
            return Ok(());
        };
        let cells = rows.cells();
        let entry = self
            .tables
            .iter_mut()
            .find(|(p, _)| *p == place)
            .ok_or_else(|| format!("no table at {place:?}"))?;
        entry.1 = Some(rows);
        self.partial.retain(|(p, _)| *p != place);
        if place.1.is_none() {
            self.attrs[place.0].value = AttrValue::Rows {
                columns: columns.to_vec(),
                rows: cells,
            };
        }
        Ok(())
    }

    fn apply_sheet(&mut self, place: usize, v: Node) {
        if crate::spreadsheet_common::is_common_part(v)
            || crate::spreadsheet_common::is_unchanged(v)
        {
            return;
        }
        self.sheet_areas.retain(|(p, _)| *p != place);
        self.sheet_docs.retain(|(p, _)| *p != place);
        self.sheet_trees.retain(|(p, _)| *p != place);
        let Some(full) = crate::spreadsheet_common::full_document_of(v) else {
            return;
        };
        self.sheet_areas.push((place, named_areas(full)));
        let mut count = crate::spreadsheet::CellCount::default();
        if let Ok(doc) = crate::spreadsheet::read_document(
            full,
            full.tag_name().name() == "fullDocument",
            crate::spreadsheet::DEFAULT_LIMITS,
            &mut count,
        ) {
            self.sheet_docs.push((place, doc));
        }
        if let Ok(t) = crate::spreadsheet_common::SheetTree::read(full) {
            self.sheet_trees.push((place, t));
        }
    }

    pub(super) fn apply(
        &mut self,
        body: &str,
        data: &Described,
        types: &[MdType],
        warnings: &mut Vec<String>,
    ) -> Result<(), FormError> {
        self.apply_body(body, data, types, warnings, false)
    }

    pub(super) fn apply_own(
        &mut self,
        body: &str,
        data: &Described,
        types: &[MdType],
        warnings: &mut Vec<String>,
    ) -> Result<(), FormError> {
        self.apply_body(body, data, types, warnings, true)
    }

    fn apply_body(
        &mut self,
        body: &str,
        data: &Described,
        types: &[MdType],
        warnings: &mut Vec<String>,
        skip_own: bool,
    ) -> Result<(), FormError> {
        const WHAT: &str = "logForm/call";
        let doc = Document::parse(body).map_err(|e| shape(WHAT, e.to_string()))?;
        let root = doc.root_element();
        if let Some(dd) = ws_children(root, "dd").next() {
            let mut next = Dd::read_typed(dd, types);
            if let Some(prev) = self.dd.take() {
                next.keep_records(&prev);
                next.preserve_missing_pages(&prev);
                next.preserve_missing_tables(prev);
            }
            self.dd = Some(next);
        }
        self.description_counters(root);
        let Some(pchs) = ws_children(root, "pchs").next() else {
            return Ok(());
        };
        let counter = |name: &str| pchs.attribute(name).and_then(|v| v.parse::<u64>().ok());
        if let (Some(sin), Some(seq)) = (counter("sin"), counter("seq")) {
            (self.sin, self.seq) = (sin, seq);
        }
        let Some(structure) = uo_children(pchs).find(|c| c.tag_name().name() == "structure") else {
            return Ok(());
        };
        let values: Vec<Node> = uo_children(structure)
            .filter(|v| v.tag_name().name() == "v")
            .collect();
        let places = positions(structure, values.len(), WHAT)?;
        for (place, v) in places.into_iter().zip(values) {
            if skip_own
                && self
                    .journal
                    .iter()
                    .any(|(k, _)| k.attr() == place && k.table().is_none())
            {
                continue;
            }
            if place >= self.attrs.len() {
                return Err(shape(
                    WHAT,
                    format!("pchs names the attribute {place} of {}", self.attrs.len()),
                ));
            }
            let name = self.attrs[place].attribute.field.display_name().to_string();
            match (self.kinds[place].clone(), &data.data) {
                (Kind::Main, Some(d)) => {
                    let inner: Vec<Node> = uo_children(v)
                        .filter(|x| x.tag_name().name() == "v")
                        .collect();
                    let slots = positions(v, inner.len(), WHAT)?;
                    for (p, x) in slots.into_iter().zip(inner) {
                        if skip_own
                            && let Some(Slot::Table(ti)) = d.layout.get(p)
                            && self
                                .journal
                                .iter()
                                .any(|(k, _)| *k == CollKey::Table((place, Some(*ti))))
                        {
                            continue;
                        }
                        match d.layout.get(p) {
                            Some(Slot::Field(i)) => {
                                let f = &d.fields[*i];
                                let new = field_cell(x, f, types);
                                if let AttrValue::Object { fields, .. } =
                                    &mut self.attrs[place].value
                                    && let Some((_, c)) =
                                        fields.iter_mut().find(|(g, _)| g.id == f.id)
                                {
                                    let empty_composer = (f.name.as_deref()
                                        == Some("SettingsComposer")
                                        || f.name_ru.as_deref() == Some("КомпоновщикНастроек"))
                                        && matches!(&new, Cell::Raw(s) if !s.contains("userSettings"))
                                        && matches!(&*c, Cell::Raw(old) if old.contains("userSettings"));
                                    if !empty_composer {
                                        *c = new;
                                    }
                                }
                            }
                            Some(Slot::Table(ti)) => {
                                let t = &d.tables[*ti];
                                let path = format!("{name}.{}", t.field.display_name());
                                let rows = self.apply_table(
                                    (place, Some(*ti)),
                                    x,
                                    &t.columns,
                                    types,
                                    warnings,
                                    &path,
                                );
                                if let (Some(rows), AttrValue::Object { tables, .. }) =
                                    (rows, &mut self.attrs[place].value)
                                    && let Some(table) = tables.get_mut(*ti)
                                {
                                    table.2 = rows;
                                }
                            }
                            Some(Slot::Records(r)) => {
                                let rec = &d.records[*r];
                                for (ti, c) in super::record_set_collections(x, rec, WHAT)? {
                                    let place_t = (place, Some(ti));
                                    if skip_own
                                        && self
                                            .journal
                                            .iter()
                                            .any(|(k, _)| *k == CollKey::Table(place_t))
                                    {
                                        continue;
                                    }
                                    let t = &d.tables[ti];
                                    let path = format!(
                                        "{name}.{}.{}",
                                        rec.field.display_name(),
                                        t.field.display_name()
                                    );
                                    let rows = self.apply_table(
                                        place_t, c, &t.columns, types, warnings, &path,
                                    );
                                    if let (Some(rows), AttrValue::Object { tables, .. }) =
                                        (rows, &mut self.attrs[place].value)
                                        && let Some(table) = tables.get_mut(ti)
                                    {
                                        table.2 = rows;
                                    }
                                }
                            }
                            Some(Slot::Other) => {}
                            None => {
                                return Err(shape(
                                    WHAT,
                                    format!(
                                        "pchs names the field {p} of {} of {name}",
                                        d.layout.len()
                                    ),
                                ));
                            }
                        }
                    }
                }
                (Kind::Rows(columns), _) => {
                    if let Some(rows) =
                        self.apply_table((place, None), v, &columns, types, warnings, &name)
                    {
                        self.attrs[place].value = AttrValue::Rows { columns, rows };
                    }
                }
                (Kind::Tree(columns), _) => {
                    self.apply_tree(place, v, &columns, types, warnings, &name)
                }
                (Kind::Sheet, _) => self.apply_sheet(place, v),
                (Kind::Object(id), _) => {
                    let Some(d) = data.objects.get(&id) else {
                        continue;
                    };
                    let inner: Vec<Node> = uo_children(v)
                        .filter(|x| x.tag_name().name() == "v")
                        .collect();
                    let slots = positions(v, inner.len(), WHAT)?;
                    for (p, x) in slots.into_iter().zip(inner) {
                        if let Some((_, raw)) =
                            self.object_slots.iter_mut().find(|(q, _)| *q == place)
                            && let Some(r) = raw.get_mut(p)
                        {
                            *r = raw_of(x);
                        }
                        if let Some(Slot::Field(i)) = d.layout.get(p) {
                            let f = &d.fields[*i];
                            let new = field_cell(x, f, types);
                            if let AttrValue::Object { fields, .. } = &mut self.attrs[place].value
                                && let Some((_, c)) = fields.iter_mut().find(|(g, _)| g.id == f.id)
                            {
                                let empty_composer = (f.name.as_deref()
                                    == Some("SettingsComposer")
                                    || f.name_ru.as_deref() == Some("КомпоновщикНастроек"))
                                    && matches!(&new, Cell::Raw(s) if !s.contains("userSettings"))
                                    && matches!(&*c, Cell::Raw(old) if old.contains("userSettings"));
                                if !empty_composer {
                                    *c = new;
                                }
                            }
                        }
                    }
                }
                (Kind::Period, _) => {
                    self.attrs[place].value =
                        period_of(v).map_or_else(|| AttrValue::Other(raw_of(v)), AttrValue::Period);
                }
                _ => self.attrs[place].value = own_value(v, &self.attrs[place].attribute, types),
            }
        }
        Ok(())
    }

    fn apply_tree(
        &mut self,
        place: usize,
        n: Node,
        columns: &[FormField],
        types: &[MdType],
        warnings: &mut Vec<String>,
        name: &str,
    ) {
        let Some(entry) = self.trees.iter_mut().find(|(p, _)| *p == place) else {
            return;
        };
        let Some(tree) = entry.1.as_mut() else {
            entry.1 = Tree::read(n, columns, types)
                .ok()
                .filter(|_| uo_children(n).any(|c| c.tag_name().name() == "item"));
            return;
        };
        if let Err(e) = tree.apply(n, columns, types) {
            warnings.push(format!(
                "the nodes of {name} are not followed after this answer: {e}"
            ));
            entry.1 = None;
        }
    }

    fn apply_table(
        &mut self,
        place: Place,
        n: Node,
        columns: &[FormField],
        types: &[MdType],
        warnings: &mut Vec<String>,
        name: &str,
    ) -> Option<Vec<Vec<Cell>>> {
        self.partial.retain(|(p, _)| *p != place);
        let entry = self.tables.iter_mut().find(|(p, _)| *p == place)?;
        let rows = entry.1.as_mut()?;
        match apply_rows(rows, n, columns, types) {
            Ok(()) => Some(rows.cells()),
            Err(e) => {
                warnings.push(format!(
                    "the rows of {name} are not followed after this answer: {e}"
                ));
                entry.1 = None;
                None
            }
        }
    }
}

pub(super) fn request_doc(pchs: &str) -> String {
    format!(
        "<request xmlns=\"{NS_WS}\" xmlns:uo=\"{NS_UO}\" xmlns:v8=\"{NS_CORE}\" xmlns:xs=\"{NS_XS}\" \
         xmlns:xsi=\"{NS_XSI}\" xmlns:cfg=\"{NS_CONFIG}\">{pchs}</request>"
    )
}
