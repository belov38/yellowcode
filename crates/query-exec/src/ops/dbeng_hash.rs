use std::mem::size_of;

use bsl_prim::{BslDate, Number};
use ibschema::columns::{ColRole, ColType, Column, Part};
use ibschema::storage::{FieldId, TableId, TableInfo};
use ibschema::values::{RefId, Uuid16, type_code};
use query_ir::{ExecError, QValue};

use super::MemBudget;
use crate::key::Key;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct BalanceHashSpec {
    pub dim_order: Option<Vec<usize>>,
    pub selected_resources: Vec<usize>,
    pub cond: Vec<query_ir::PExpr>,
}

const INITIAL_BUCKETS: usize = 1024;
const NONE: usize = usize::MAX;

#[inline]
pub(crate) fn hv_bytes(bytes: &[u8]) -> u32 {
    let mut u = 0u32;
    for &b in bytes {
        let ext = i32::from(b as i8) as u32;
        u = u.wrapping_mul(37).wrapping_add(ext);
    }
    u
}

#[inline]
pub(crate) fn hv_numeric(n: &Number) -> u32 {
    n.boost_hash() as u32
}

#[inline]
pub(crate) fn hv_date(d: BslDate) -> u32 {
    let ticks = u64::try_from(d.ticks()).unwrap_or(0);
    (ticks / 10_000) as u32
}

#[inline]
pub(crate) fn hv_bool(b: bool) -> u32 {
    u32::from(b)
}

#[inline]
fn simple_to_upper_u16(w: u16) -> u16 {
    if w < 0x80 {
        if (b'a' as u16..=b'z' as u16).contains(&w) {
            w - 0x20
        } else {
            w
        }
    } else if (0x0410..=0x044F).contains(&w) {
        if w >= 0x0430 { w - 0x20 } else { w }
    } else if let Some(ch) = char::from_u32(u32::from(w)) {
        let mut it = ch.to_uppercase();
        match (it.next(), it.next()) {
            (Some(c), None) if u32::from(c) <= 0xFFFF => c as u16,
            _ => w,
        }
    } else {
        w
    }
}

#[inline]
fn simple_to_lower_u16(w: u16) -> u16 {
    if w < 0x80 {
        if (b'A' as u16..=b'Z' as u16).contains(&w) {
            w + 0x20
        } else {
            w
        }
    } else if (0x0410..=0x044F).contains(&w) {
        if w <= 0x042F { w + 0x20 } else { w }
    } else if w == 0x0130 {
        0x0069
    } else if let Some(ch) = char::from_u32(u32::from(w)) {
        let mut it = ch.to_lowercase();
        match (it.next(), it.next()) {
            (Some(c), None) if u32::from(c) <= 0xFFFF => c as u16,
            _ => w,
        }
    } else {
        w
    }
}

pub(crate) fn hv_utf16_nocase(units: &[u16]) -> u32 {
    let mut end = units.len();
    while end > 0 && units.get(end - 1) == Some(&0x0020) {
        end -= 1;
    }
    let trimmed = units.get(..end).unwrap_or(&[]);
    let mut u = 0u32;
    for &w in trimmed {
        let folded = simple_to_lower_u16(simple_to_upper_u16(w));
        u = u.wrapping_mul(37).wrapping_add(u32::from(folded));
    }
    u
}

#[inline]
fn mix(h: u32, hv: u32) -> u32 {
    h.wrapping_mul(5).wrapping_add(hv)
}

pub(crate) fn field_hash_supported(table: &TableInfo, field: FieldId) -> bool {
    let Some(info) = table.field(field) else {
        return false;
    };
    let Some(cols) = table.columns.get(info.columns.clone()) else {
        return false;
    };
    if cols.is_empty() {
        return false;
    }
    cols.iter().all(|c| !matches!(c.ty, ColType::RV))
}

pub(crate) fn hash_field(mut h: u32, table: &TableInfo, field: FieldId, v: &QValue) -> Option<u32> {
    let info = table.field(field)?;
    let cols = table.columns.get(info.columns.clone())?;
    if cols.is_empty() {
        return None;
    }
    if matches!(v, QValue::Null) {
        for _ in cols {
            h = mix(h, 1);
        }
        return Some(h);
    }
    match cols {
        [single] if single.part == Part::Single => {
            let hv = hash_single_column(single, v);
            Some(mix(h, hv))
        }
        [tref, rref] if tref.part == Part::TRef && rref.part == Part::RRef => {
            let (t_hv, r_hv) = match v {
                QValue::Ref { table, id } => (hv_bytes(&table.to_be_bytes()), hv_bytes(id)),
                _ => (0, 0),
            };
            h = mix(h, t_hv);
            h = mix(h, r_hv);
            Some(h)
        }
        composite => {
            for col in composite {
                let hv = hash_composite_part(col, v);
                h = mix(h, hv);
            }
            Some(h)
        }
    }
}

fn hash_single_column(col: &Column, v: &QValue) -> u32 {
    match col.role {
        ColRole::Ref => match v {
            QValue::Ref { id, .. } => hv_bytes(id),
            QValue::Uuid(u) => hv_bytes(&RefId::from_uuid(Uuid16::from_bytes(*u)).0),
            _ => 0,
        },
        ColRole::Bool => match v {
            QValue::Bool(b) => hv_bool(*b),
            _ => 0,
        },
        ColRole::Number => match v {
            QValue::Number(n) => hv_numeric(n),
            QValue::SysEnum(t, i) => hv_numeric(&Number::from_scaled_i64(
                i64::from(query_ir::value::sys_enum_number(*t, *i)),
                0,
            )),
            _ => 0,
        },
        ColRole::DateTime => match v {
            QValue::Date(d) => hv_date(*d),
            _ => 0,
        },
        ColRole::Str => match v {
            QValue::String(s) => hv_utf16_nocase(&s.0),
            _ => 0,
        },
        ColRole::Binary => match v {
            QValue::Binary(b) | QValue::Storage(b) => hv_bytes(b),
            QValue::Uuid(u) => hv_bytes(&RefId::from_uuid(Uuid16::from_bytes(*u)).0),
            _ => 0,
        },
        ColRole::TableNo => match v {
            QValue::Ref { table, .. } => hv_bytes(&table.to_be_bytes()),
            _ => 0,
        },
        ColRole::TypeCode | ColRole::KeyField | ColRole::RowVersion => 0,
    }
}

fn hash_composite_part(col: &Column, v: &QValue) -> u32 {
    match col.part {
        Part::Type => {
            let code = match v {
                QValue::Undefined => type_code::UNDEFINED,
                QValue::Bool(_) => type_code::BOOL,
                QValue::Number(_) => type_code::NUMBER,
                QValue::Date(_) => type_code::DATE,
                QValue::String(_) => type_code::STRING,
                QValue::Binary(_) | QValue::Storage(_) | QValue::Uuid(_) => type_code::UUID,
                QValue::Ref { .. } => type_code::REF,
                _ => 0,
            };
            hv_bytes(&[code])
        }
        Part::L => match v {
            QValue::Bool(b) => hv_bool(*b),
            _ => 0,
        },
        Part::N => match v {
            QValue::Number(n) => hv_numeric(n),
            _ => 0,
        },
        Part::T => match v {
            QValue::Date(d) => hv_date(*d),
            _ => 0,
        },
        Part::S => match v {
            QValue::String(s) => hv_utf16_nocase(&s.0),
            _ => 0,
        },
        Part::B => match v {
            QValue::Binary(b) | QValue::Storage(b) => hv_bytes(b),
            QValue::Uuid(u) => hv_bytes(&RefId::from_uuid(Uuid16::from_bytes(*u)).0),
            _ => 0,
        },
        Part::RTRef | Part::TRef => match v {
            QValue::Ref { table, .. } => hv_bytes(&table.to_be_bytes()),
            _ => 0,
        },
        Part::RRRef | Part::RRef => match v {
            QValue::Ref { id, .. } => hv_bytes(id),
            _ => 0,
        },
        Part::Single => hash_single_column(col, v),
    }
}

#[derive(Clone, Copy)]
struct Bucket {
    lo: usize,
    hi: usize,
}

impl Bucket {
    const EMPTY: Self = Self { lo: NONE, hi: NONE };
}

struct Node<V> {
    hash: u32,
    key: Vec<Key>,
    val: V,
    prev: usize,
    next: usize,
}

pub(crate) struct DbengHashTable<V> {
    buckets: Vec<Bucket>,
    nodes: Vec<Node<V>>,
    head: usize,
    tail: usize,
    charged: u64,
}

impl<V> DbengHashTable<V> {
    pub(crate) fn new(mem: &MemBudget<'_>) -> Result<Self, ExecError> {
        let bucket_bytes = (INITIAL_BUCKETS as u64).saturating_mul(size_of::<Bucket>() as u64);
        mem.grow(bucket_bytes)?;
        Ok(Self {
            buckets: vec![Bucket::EMPTY; INITIAL_BUCKETS],
            nodes: Vec::new(),
            head: NONE,
            tail: NONE,
            charged: bucket_bytes,
        })
    }

    pub(crate) fn free(mut self, mem: &MemBudget<'_>) {
        let bytes = std::mem::take(&mut self.charged);
        drop(self);
        mem.shrink(bytes);
    }

    #[inline]
    fn bucket_of(hash: u32, bucket_count: usize) -> usize {
        (hash as usize) & (bucket_count - 1)
    }

    pub(crate) fn get_mut(&mut self, hash: u32, key: &[Key]) -> Option<&mut V> {
        let b = Self::bucket_of(hash, self.buckets.len());
        let bucket = *self.buckets.get(b)?;
        if bucket.lo == NONE {
            return None;
        }
        let mut cur = bucket.lo;
        loop {
            let node = self.nodes.get(cur)?;
            if node.hash == hash && node.key.as_slice() == key {
                return self.nodes.get_mut(cur).map(|n| &mut n.val);
            }
            if cur == bucket.hi {
                return None;
            }
            cur = node.next;
        }
    }

    pub(crate) fn insert_new(
        &mut self,
        hash: u32,
        key: Vec<Key>,
        val: V,
        extra_bytes: u64,
        mem: &MemBudget<'_>,
    ) -> Result<(), ExecError> {
        let node_bytes = (size_of::<Node<V>>() as u64).saturating_add(extra_bytes);
        mem.grow(node_bytes)?;
        self.charged = self.charged.saturating_add(node_bytes);

        let idx = self.nodes.len();
        self.nodes.push(Node {
            hash,
            key,
            val,
            prev: NONE,
            next: NONE,
        });
        let b = Self::bucket_of(hash, self.buckets.len());
        self.link_into_bucket(idx, b);

        if (self.nodes.len() as f32) / (self.buckets.len() as f32) > 1.0f32 {
            let cur_bc = self.buckets.len();
            let new_bc = if cur_bc < 512 {
                cur_bc.saturating_mul(8)
            } else {
                cur_bc.saturating_mul(2)
            };
            if new_bc > cur_bc {
                self.rehash(new_bc, mem)?;
            }
        }
        Ok(())
    }

    fn link_into_bucket(&mut self, idx: usize, b: usize) {
        let Some(&bucket) = self.buckets.get(b) else {
            return;
        };
        if bucket.lo == NONE {
            let old_tail = self.tail;
            if let Some(node) = self.nodes.get_mut(idx) {
                node.prev = old_tail;
                node.next = NONE;
            }
            if old_tail != NONE {
                if let Some(t) = self.nodes.get_mut(old_tail) {
                    t.next = idx;
                }
            } else {
                self.head = idx;
            }
            self.tail = idx;
            if let Some(slot) = self.buckets.get_mut(b) {
                *slot = Bucket { lo: idx, hi: idx };
            }
        } else {
            let lo = bucket.lo;
            let prev = self.nodes.get(lo).map_or(NONE, |n| n.prev);
            if let Some(node) = self.nodes.get_mut(idx) {
                node.prev = prev;
                node.next = lo;
            }
            if let Some(lo_node) = self.nodes.get_mut(lo) {
                lo_node.prev = idx;
            }
            if prev != NONE {
                if let Some(p) = self.nodes.get_mut(prev) {
                    p.next = idx;
                }
            } else {
                self.head = idx;
            }
            if let Some(slot) = self.buckets.get_mut(b) {
                slot.lo = idx;
            }
        }
    }

    fn rehash(&mut self, new_bc: usize, mem: &MemBudget<'_>) -> Result<(), ExecError> {
        let old_bytes = (self.buckets.len() as u64).saturating_mul(size_of::<Bucket>() as u64);
        let new_bytes = (new_bc as u64).saturating_mul(size_of::<Bucket>() as u64);
        let delta = new_bytes.saturating_sub(old_bytes);
        if delta > 0 {
            mem.grow(delta)?;
            self.charged = self.charged.saturating_add(delta);
        }
        let mut cur = self.head;
        self.head = NONE;
        self.tail = NONE;
        self.buckets = vec![Bucket::EMPTY; new_bc];
        while cur != NONE {
            let next = self.nodes.get(cur).map_or(NONE, |n| n.next);
            let hash = self.nodes.get(cur).map_or(0, |n| n.hash);
            let b = Self::bucket_of(hash, new_bc);
            self.link_into_bucket(cur, b);
            cur = next;
        }
        Ok(())
    }

    pub(crate) fn into_values_ordered(mut self, mem: &MemBudget<'_>) -> Vec<V> {
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut cur = self.head;
        while cur != NONE {
            order.push(cur);
            cur = self.nodes.get(cur).map_or(NONE, |n| n.next);
        }
        let mut slots: Vec<Option<V>> = self.nodes.into_iter().map(|n| Some(n.val)).collect();
        let mut out = Vec::with_capacity(order.len());
        for idx in order {
            if let Some(slot) = slots.get_mut(idx)
                && let Some(val) = slot.take()
            {
                out.push(val);
            }
        }
        let bytes = std::mem::take(&mut self.charged);
        drop(self.buckets);
        mem.shrink(bytes);
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum KeyHash {
    Field(FieldId),
    Date,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroupOrderSpec {
    pub table: TableId,
    pub keys: Vec<(usize, KeyHash)>,
    pub filtered: Vec<FieldId>,
}

impl GroupOrderSpec {
    pub(crate) fn supported(&self, table: &TableInfo) -> bool {
        let leads = |f: &FieldId| {
            table
                .indexes
                .iter()
                .any(|x| !x.absent && x.fields.get(x.prefix) == Some(f))
        };
        !self.filtered.iter().any(leads)
            && self.keys.iter().all(|(_, k)| match k {
                KeyHash::Field(f) => field_hash_supported(table, *f),
                KeyHash::Date => true,
            })
    }

    pub(crate) fn hash(&self, table: &TableInfo, row: &[QValue]) -> Option<u32> {
        let mut h = 0u32;
        for (pos, k) in &self.keys {
            let v = row.get(*pos)?;
            h = match k {
                KeyHash::Field(f) => hash_field(h, table, *f, v)?,
                KeyHash::Date => match v {
                    QValue::Date(d) => mix(h, hv_date(*d)),
                    _ => return None,
                },
            };
        }
        Some(h)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StagedSpec {
    pub keys: Vec<query_ir::PExpr>,
    pub order: GroupOrderSpec,
    pub components: Vec<(usize, usize)>,
    pub cond: Vec<query_ir::PExpr>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RegOrder {
    Balance(BalanceHashSpec),
    Staged(StagedSpec),
    Sorted(super::sorted_table::SortedSpec),
}

pub(crate) fn list_order(hashes: &[u32], mem: &MemBudget<'_>) -> Result<Vec<usize>, ExecError> {
    let mut ht = DbengHashTable::new(mem)?;
    for (i, h) in hashes.iter().enumerate() {
        if let Err(e) = ht.insert_new(*h, Vec::new(), i, 0, mem) {
            ht.free(mem);
            return Err(e);
        }
    }
    Ok(ht.into_values_ordered(mem))
}
