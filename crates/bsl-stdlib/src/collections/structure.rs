mod fill;
pub(crate) use fill::{copy_number, copy_value};

use super::{
    KeyValue, creation_number, method_name, no_field, not_implemented, release, reserve_values,
    type_name, types,
};
use crate::bind::{arg_str, arg_value, msg, type_mismatch, value_mismatch};
use bsl_prim::{Str, fold_name};
use bsl_vm::WatchedCell;
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId, TypeIdx, Value,
};
use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;

const KEY_BASE: u32 = 0x1000_0000;
const MAX_KEY_ID: u32 = u32::MAX - KEY_BASE;

#[derive(Clone)]
struct Field {
    id: u32,
    key: Str,
    value: Value,
}

#[derive(Clone, Default)]
pub(crate) struct Fields {
    entries: Vec<Field>,
    by_name: HashMap<String, usize>,
    by_id: HashMap<u32, usize>,
    next_id: u32,
}

fn fold_units(key: &[u16]) -> String {
    fold_name(&String::from_utf16_lossy(key))
}

impl Fields {
    pub(super) fn json_scan_work(&self, key_len: usize) -> Option<u64> {
        let width = self.by_name.capacity().checked_add(1)?;
        u64::try_from(width.checked_mul(key_len.checked_add(1)?)?).ok()
    }

    pub(super) fn json_insert_estimate(&self, key: &str) -> Option<(bool, u64)> {
        fn folded(c: char) -> char {
            let mut lower = c.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        }
        let duplicate = self
            .by_name
            .keys()
            .any(|name| name.chars().eq(key.chars().map(folded)));
        let key_bytes = u64::try_from(key.len())
            .ok()?
            .checked_mul(16)?
            .checked_add(64)?;
        if duplicate {
            return Some((false, key_bytes));
        }
        let slots = self
            .entries
            .capacity()
            .checked_add(1)?
            .checked_mul(2)?
            .checked_mul(std::mem::size_of::<Field>())?;
        let names_capacity = self.by_name.capacity().checked_add(1)?.checked_mul(2)?;
        let ids_capacity = self.by_id.capacity().checked_add(1)?.checked_mul(2)?;
        let names = bsl_vm::retained_hash_bytes::<(String, usize)>(names_capacity)?;
        let ids = bsl_vm::retained_hash_bytes::<(u32, usize)>(ids_capacity)?;
        let renumber = if self.next_id >= MAX_KEY_ID {
            self.entries.iter().try_fold(0u64, |sum, field| {
                sum.checked_add(u64::try_from(field.key.len()).ok()?.checked_mul(32)?)
            })?
        } else {
            0
        };
        Some((
            true,
            key_bytes
                .checked_add(u64::try_from(slots).ok()?)?
                .checked_add(names)?
                .checked_add(ids)?
                .checked_add(renumber)?,
        ))
    }

    pub(super) fn prepare_json_insert(&mut self, new_entry: bool) -> Result<(), ()> {
        if new_entry {
            self.entries.try_reserve(1).map_err(|_| ())?;
            self.by_name.try_reserve(1).map_err(|_| ())?;
            self.by_id.try_reserve(1).map_err(|_| ())?;
        }
        Ok(())
    }
    pub(super) fn visit_json_retained(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
        oom: &bsl_vm::Exception,
    ) -> Result<(), bsl_vm::Exception> {
        visit.work((self.entries.len() as u64).saturating_add(self.by_name.capacity() as u64))?;
        visit.bytes(
            (self.entries.capacity() as u64).saturating_mul(std::mem::size_of::<Field>() as u64),
        )?;
        visit.bytes(
            bsl_vm::retained_hash_bytes::<(String, usize)>(self.by_name.capacity())
                .ok_or_else(|| oom.clone())?,
        )?;
        visit.bytes(
            bsl_vm::retained_hash_bytes::<(u32, usize)>(self.by_id.capacity())
                .ok_or_else(|| oom.clone())?,
        )?;
        for name in self.by_name.keys() {
            visit.bytes(name.capacity() as u64)?;
        }
        for field in &self.entries {
            visit.string(&field.key)?;
            visit.value(&field.value)?;
        }
        Ok(())
    }
    fn find(&self, name: &str) -> Option<usize> {
        self.by_name.get(&fold_name(name)).copied()
    }

    fn find_units(&self, key: &[u16]) -> Option<usize> {
        self.by_name.get(&fold_units(key)).copied()
    }

    #[must_use = "drop the replaced value after the borrow of the structure"]
    pub(crate) fn insert(&mut self, key: Str, value: Value) -> Option<Value> {
        let folded = fold_units(key.units());
        if let Some(&i) = self.by_name.get(&folded) {
            let f = &mut self.entries[i];
            f.key = key;
            return Some(std::mem::replace(&mut f.value, value));
        }
        if self.next_id >= MAX_KEY_ID {
            self.renumber();
        }
        let id = self.next_id;
        self.next_id += 1;
        let i = self.entries.len();
        self.entries.push(Field { id, key, value });
        self.by_name.insert(folded, i);
        self.by_id.insert(id, i);
        None
    }

    fn remove(&mut self, i: usize) -> Option<Value> {
        if i >= self.entries.len() {
            return None;
        }
        let f = self.entries.remove(i);
        self.reindex();
        Some(f.value)
    }

    fn renumber(&mut self) {
        for (i, f) in self.entries.iter_mut().enumerate() {
            f.id = i as u32;
        }
        self.next_id = self.entries.len() as u32;
        self.reindex();
    }

    fn reindex(&mut self) {
        self.by_name.clear();
        self.by_id.clear();
        for (i, f) in self.entries.iter().enumerate() {
            self.by_name.insert(fold_units(f.key.units()), i);
            self.by_id.insert(f.id, i);
        }
    }

    fn by_member(&self, m: MemberId) -> Option<usize> {
        let id = m.0.checked_sub(KEY_BASE)?;
        self.by_id.get(&id).copied()
    }

    fn len(&self) -> usize {
        self.entries.len()
    }
}

pub(crate) struct Structure {
    fields: WatchedCell<Fields>,
    fixed: bool,
    hash: i32,
}

impl Structure {
    pub(super) fn retirement_work(&self) -> u64 {
        let fields = self.fields.borrow();
        (fields.by_name.capacity() as u64).saturating_add(fields.by_id.capacity() as u64)
    }
    pub(super) fn visit_values(
        &self,
        visit: &mut super::retire::Visitor<'_>,
    ) -> Result<(), bsl_vm::Exception> {
        for field in &self.fields.borrow().entries {
            visit(&field.value)?;
        }
        Ok(())
    }
    pub(super) fn retire_into(&self, out: &mut Vec<Value>) {
        let mut fields = self.fields.borrow_mut();
        fields.by_name.clear();
        fields.by_id.clear();
        for field in fields.entries.drain(..) {
            super::retire::push(out, field.value);
        }
    }

    pub(crate) fn new_value(fields: Fields, fixed: bool) -> Value {
        Value::Object(Rc::new(Structure {
            fields: WatchedCell::new(fields),
            fixed,
            hash: creation_number(),
        }))
    }

    pub(crate) fn of(v: &Value) -> Option<&Structure> {
        v.as_object()?.as_any().downcast_ref::<Structure>()
    }

    pub(crate) fn is_fixed(&self) -> bool {
        self.fixed
    }

    pub(super) fn retained_bytes(&self, ex: &mut Execution) -> CallResult<u64> {
        let fields = self.fields.borrow();
        ex.charge(
            (fields.entries.len() as u64)
                .saturating_add(fields.by_name.capacity() as u64)
                .saturating_add(fields.by_id.capacity() as u64),
        )?;
        let mut bytes = (std::mem::size_of::<Self>() + 2 * std::mem::size_of::<usize>()) as u64;
        bytes = bytes
            .saturating_add(
                (fields.entries.capacity() as u64)
                    .saturating_mul(std::mem::size_of::<Field>() as u64),
            )
            .saturating_add(
                (fields.by_name.capacity() as u64)
                    .saturating_mul(2)
                    .saturating_mul(std::mem::size_of::<(String, usize)>() as u64 + 1),
            )
            .saturating_add(
                (fields.by_id.capacity() as u64)
                    .saturating_mul(2)
                    .saturating_mul(std::mem::size_of::<(u32, usize)>() as u64 + 1),
            );
        bytes = bytes.saturating_add(64);
        for name in fields.by_name.keys() {
            bytes = bytes.saturating_add(name.capacity() as u64);
        }
        for field in &fields.entries {
            let payload = match &field.value {
                Value::Number(n) => (n.backing_capacity_limbs() as u64).saturating_mul(4),
                Value::String(s) => (s.len() as u64).saturating_mul(2),
                value => crate::values::binary_data_bytes(value).map_or(0, |b| b.len() as u64),
            };
            bytes = bytes
                .saturating_add((field.key.len() as u64).saturating_mul(2))
                .saturating_add(payload);
        }
        Ok(bytes)
    }

    pub(super) fn guarded_pairs(
        &self,
        ex: &mut Execution,
        live: u64,
    ) -> CallResult<(Vec<(Str, Value)>, u64)> {
        let fields = self.fields.borrow();
        ex.charge(
            (fields.entries.len() as u64)
                .saturating_add(fields.by_name.capacity() as u64)
                .saturating_add(fields.by_id.capacity() as u64),
        )?;
        let slots = (fields.entries.len() as u64)
            .saturating_mul(std::mem::size_of::<(Str, Value)>() as u64);
        let mut bytes = live
            .saturating_add(slots)
            .saturating_add(
                (fields.entries.capacity() as u64)
                    .saturating_mul(std::mem::size_of::<Field>() as u64),
            )
            .saturating_add(
                (fields.by_name.capacity() as u64)
                    .saturating_mul(std::mem::size_of::<(String, usize)>() as u64 + 1),
            )
            .saturating_add(
                (fields.by_id.capacity() as u64)
                    .saturating_mul(std::mem::size_of::<(u32, usize)>() as u64 + 1),
            );
        for key in fields.by_name.keys() {
            bytes = bytes.saturating_add(key.capacity() as u64);
        }
        for field in &fields.entries {
            let scalar = super::value_list::scalar_clone_bytes(&field.value);
            let source = match &field.value {
                Value::String(value) => (value.len() as u64).saturating_mul(2),
                value => crate::values::binary_data_bytes(value)
                    .map_or(scalar, |bytes| bytes.len() as u64),
            };
            bytes = bytes
                .saturating_add((field.key.len() as u64).saturating_mul(2))
                .saturating_add(source)
                .saturating_add(scalar);
            if let Value::Number(n) = &field.value {
                ex.charge(n.size_hint_limbs() / 64)?;
            }
        }
        ex.reserve(bytes)?;
        let mut pairs = super::vec_with_capacity(ex, fields.entries.len() as u64)?;
        pairs.extend(
            fields
                .entries
                .iter()
                .map(|f| (f.key.clone(), f.value.clone())),
        );
        Ok((pairs, bytes))
    }

    pub(crate) fn fields(&self) -> Fields {
        self.fields.borrow().clone()
    }

    pub(crate) fn take_values(&self) -> Vec<Value> {
        let mut f = self.fields.borrow_mut();
        f.by_name.clear();
        f.by_id.clear();
        if f.entries.is_empty() {
            return Vec::new();
        }
        std::mem::take(&mut f.entries)
            .into_iter()
            .map(|e| e.value)
            .collect()
    }

    fn type_idx(&self) -> TypeIdx {
        if self.fixed {
            types().fixed_structure
        } else {
            types().structure
        }
    }

    fn len(&self) -> usize {
        self.fields.borrow().len()
    }

    fn insert(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<()> {
        let key = arg_str(ex, args.first())?;
        let trimmed = bsl_lib::trim::trim(key.units());
        if !is_name(trimmed) {
            return Err(HostError::key(msg::BAD_KEY).into());
        }
        let key = if trimmed.len() == key.units().len() {
            key.clone()
        } else {
            Str::from_units(trimmed)
        };
        let v = arg_value(ex, args.get(1))?;
        reserve_values(ex, self.len() as u64 + 1)?;
        let old = self.fields.borrow_mut().insert(key, v);
        drop(old);
        Ok(())
    }

    fn property(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let key = arg_str(ex, args.first())?;
        let key = named_key(key.units())?;
        let found = {
            let f = self.fields.borrow();
            f.find_units(key).map(|i| f.entries[i].value.clone())
        };
        if let Some(Arg::Place(p)) = args.get(1) {
            p.set(ex, found.clone().unwrap_or_default())?;
        }
        Ok(Value::Bool(found.is_some()))
    }

    fn delete(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<()> {
        let key = arg_str(ex, args.first())?;
        let key = named_key(key.units())?;
        let removed = {
            let mut f = self.fields.borrow_mut();
            match f.find_units(key) {
                Some(i) => f.remove(i),
                None => None,
            }
        };
        drop(removed);
        Ok(())
    }

    fn slot(&self, ex: &mut Execution, key: &Value) -> CallResult<usize> {
        let found = match key {
            Value::String(s) => self.fields.borrow().find_units(s.units()),
            _ => return Err(HostError::key("bsl:IDS_RTE_NOTINDEXED").into()),
        };
        match found {
            Some(i) => Ok(i),
            None => Err(no_field(ex, key)?.into()),
        }
    }
}

impl Drop for Structure {
    fn drop(&mut self) {
        let entries = std::mem::take(&mut self.fields.get_mut().entries);
        super::release_dropped(entries.into_iter().map(|e| e.value).collect());
    }
}

impl HostObject for Structure {
    fn to_shared(&self) -> Option<bsl_vm::SharedValue> {
        bsl_vm::SharedValue::from_object(self)
    }

    fn property_names(&self, ex: &mut Execution, retained: u64) -> CallResult<Option<Vec<Str>>> {
        self.property_names_retained(ex, retained).map(Some)
    }
    fn session_edges(&self, visit: &mut dyn bsl_vm::SessionEdges) -> bool {
        self.fields
            .borrow()
            .entries
            .iter()
            .all(|field| visit.value(&field.value))
    }
    fn session_clear(&self) {
        drop(self.take_values());
    }
    fn session_transfer_supported(&self) -> bool {
        true
    }
    fn session_transfer(
        &self,
        out: &mut dyn bsl_vm::SessionExport,
    ) -> Result<Option<Box<dyn bsl_vm::SessionObject>>, bsl_vm::Exception> {
        out.reserve(std::mem::size_of::<SessionStructure>() as u64)?;
        let fields = self.fields.borrow();
        let mut names_bytes = 0u64;
        for field in &fields.entries {
            names_bytes = names_bytes.saturating_add((field.key.len() as u64).saturating_mul(12));
            out.value(&Value::String(field.key.clone()))?;
            out.value(&field.value)?;
        }
        Ok(Some(Box::new(SessionStructure {
            fixed: self.fixed,
            hash: self.hash,
            names_bytes,
        })))
    }
    fn retained_changes_watched(&self) -> bool {
        true
    }
    fn retained_memory(
        &self,
        visit: &mut dyn bsl_vm::RetainedMemory,
    ) -> Result<bool, bsl_vm::Exception> {
        visit.watched(self.fields.watch());
        let fields = self.fields.borrow();
        visit.bytes(
            (fields.entries.capacity() as u64)
                .saturating_mul(std::mem::size_of::<Field>() as u64)
                .saturating_add(
                    (fields.by_name.capacity() as u64)
                        .saturating_mul(2 * (std::mem::size_of::<(String, usize)>() as u64 + 1)),
                )
                .saturating_add(
                    (fields.by_id.capacity() as u64)
                        .saturating_mul(2 * (std::mem::size_of::<(u32, usize)>() as u64 + 1)),
                )
                .saturating_add(64),
        )?;
        for name in fields.by_name.keys() {
            visit.bytes(name.capacity() as u64)?;
        }
        for field in &fields.entries {
            visit.string(&field.key)?;
            visit.value(&field.value)?;
        }
        Ok(true)
    }
    fn reuse_fields(
        &self,
        visit: &mut dyn FnMut(&Str, &Value) -> Result<(), bsl_vm::Exception>,
    ) -> Result<bool, bsl_vm::Exception> {
        if self.fixed {
            return Ok(false);
        }
        for field in &self.fields.borrow().entries {
            visit(&field.key, &field.value)?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.type_idx())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let f = self.fields.borrow();
        match f.by_member(m) {
            Some(i) => Ok(f.entries[i].value.clone()),
            None => Err(not_implemented(self.type_idx(), m).into()),
        }
    }

    fn get_with_retained(
        &self,
        ex: &mut Execution,
        m: MemberId,
        retained: u64,
    ) -> CallResult<Value> {
        let fields = self.fields.borrow();
        match fields.by_member(m) {
            Some(index) => fill::copy_value(ex, &fields.entries[index].value, retained),
            None => Err(not_implemented(self.type_idx(), m).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        ex.with_reuse_check(|_ex| {
            if self.fixed {
                return Err(HostError::key(msg::PROP_NOT_WRITABLE).raw().into());
            }
            let old = {
                let mut f = self.fields.borrow_mut();
                match f.by_member(m) {
                    Some(i) => std::mem::replace(&mut f.entries[i].value, v),
                    None => return Err(not_implemented(self.type_idx(), m).into()),
                }
            };
            drop(old);
            Ok(())
        })
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        ex.with_reuse_check(|ex| {
            let t = self.type_idx();
            match method_name(t, m) {
                Some("Count") => Ok(Value::from(self.len() as i64)),
                Some("Property") => self.property(ex, args),
                Some("Insert") if !self.fixed => self.insert(ex, args).map(|()| Value::Undefined),
                Some("Delete") if !self.fixed => self.delete(ex, args).map(|()| Value::Undefined),
                Some("Clear") if !self.fixed => {
                    release(self.take_values());
                    Ok(Value::Undefined)
                }
                _ => Err(not_implemented(t, m).into()),
            }
        })
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let f = self.fields.borrow();
        let i = f.find(name)?;
        Some(MemberId(KEY_BASE + f.entries[i].id))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        self.fields.borrow().by_member(m)?;
        Some(MemberKind::Property {
            readable: true,
            writable: !self.fixed,
        })
    }

    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = self.slot(ex, key)?;
        Ok(self.fields.borrow().entries[i].value.clone())
    }

    fn index_check(&self, ex: &mut Execution, key: &Value) -> CallResult<()> {
        if self.fixed {
            return Ok(());
        }
        self.slot(ex, key).map(|_| ())
    }

    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        ex.with_reuse_check(|ex| {
            if self.fixed {
                return Err(HostError::key(msg::INDEXED_READONLY).into());
            }
            let i = self.slot(ex, key)?;
            let old = std::mem::replace(&mut self.fields.borrow_mut().entries[i].value, v);
            drop(old);
            Ok(())
        })
    }

    fn iter_keys(&self, ex: &mut Execution) -> CallResult<Option<Vec<Value>>> {
        ex.with_reuse_check(|ex| {
            reserve_values(ex, self.len() as u64)?;
            Ok(Some(
                self.fields
                    .borrow()
                    .entries
                    .iter()
                    .map(|f| Value::String(f.key.clone()))
                    .collect(),
            ))
        })
    }

    fn iter_value(&self, _ex: &mut Execution, key: &Value) -> CallResult<Option<Value>> {
        let Value::String(key) = key else {
            return Ok(None);
        };
        let f = self.fields.borrow();
        Ok(f.find_units(key.units()).map(|i| {
            let field = &f.entries[i];
            KeyValue::new_value(Value::String(field.key.clone()), field.value.clone())
        }))
    }

    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.len())
    }

    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        let f = self.fields.borrow();
        match f.entries.get(i) {
            Some(e) => Ok(KeyValue::new_value(
                Value::String(e.key.clone()),
                e.value.clone(),
            )),
            None => Err(HostError::key(msg::INDEX_OFFBOUND).into()),
        }
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(type_name(ex, self.type_idx())))
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }
}

struct SessionStructure {
    fixed: bool,
    hash: i32,
    names_bytes: u64,
}
impl bsl_vm::SessionObject for SessionStructure {
    fn retained_memory(&self, _: &mut dyn bsl_vm::RetainedMemory) -> Result<(), bsl_vm::Exception> {
        Ok(())
    }
    fn create(
        &self,
        _: &mut Execution,
        _: &mut bsl_vm::SessionImports,
    ) -> Result<Value, bsl_vm::Exception> {
        Ok(Value::Object(Rc::new(Structure {
            fields: WatchedCell::new(Fields::default()),
            fixed: self.fixed,
            hash: self.hash,
        })))
    }
    fn fill(
        &self,
        ex: &mut Execution,
        shell: &Value,
        children: Vec<Value>,
    ) -> Result<(), bsl_vm::Exception> {
        if let Some(object) = Structure::of(shell) {
            let mut fields = object.fields.borrow_mut();
            let count = children.len() / 2;
            fields
                .entries
                .try_reserve_exact(count)
                .map_err(|_| ex.out_of_memory())?;
            fields
                .by_name
                .try_reserve(count)
                .map_err(|_| ex.out_of_memory())?;
            fields
                .by_id
                .try_reserve(count)
                .map_err(|_| ex.out_of_memory())?;
            let mut rest = children.into_iter();
            while let Some(Value::String(name)) = rest.next() {
                if let Some(value) = rest.next() {
                    drop(fields.insert(name, value));
                }
            }
        }
        Ok(())
    }
    fn clear(&self, shell: &Value) {
        if let Some(object) = Structure::of(shell) {
            drop(object.take_values());
        }
    }
    fn restore_bytes(&self, children: usize) -> u64 {
        (std::mem::size_of::<Structure>() as u64)
            .saturating_add(128)
            .saturating_add((children as u64).saturating_mul(256))
            .saturating_add(self.names_bytes)
    }
}

fn named_key(units: &[u16]) -> CallResult<&[u16]> {
    let key = bsl_lib::trim::trim(units);
    if is_name(key) {
        Ok(key)
    } else {
        Err(HostError::key(msg::BAD_KEY).into())
    }
}

pub(crate) fn is_name(units: &[u16]) -> bool {
    let mut chars = char::decode_utf16(units.iter().copied());
    let first_ok = match chars.next() {
        Some(Ok(c)) => c.is_alphabetic() || c == '_',
        _ => false,
    };
    first_ok && chars.all(|c| c.is_ok_and(|c| c.is_alphanumeric() || c == '_'))
}

pub(super) fn from_keys(ex: &mut Execution, keys: &Str, values: &[Arg]) -> CallResult<Fields> {
    let mut fields = Fields::default();
    let mut k = 0;
    for part in keys.units().split(|&u| u == u16::from(b',')) {
        let key = bsl_lib::trim::trim(part);
        if key.is_empty() {
            continue;
        }
        if !is_name(key) {
            return Err(value_mismatch(1).into());
        }
        let v = arg_value(ex, values.get(k))?;
        k += 1;
        reserve_values(ex, fields.len() as u64 + 1)?;
        let old = fields.insert(Str::from_units(key), v);
        drop(old);
    }
    Ok(fields)
}

pub(super) fn ctor(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let fields = fields_of_args(ex, args, |s| s.is_fixed(), false)?;
    Ok(Structure::new_value(fields, false))
}

pub(super) fn fields_of_args(
    ex: &mut Execution,
    args: &mut [Arg],
    copyable: fn(&Structure) -> bool,
    fixed: bool,
) -> CallResult<Fields> {
    if args.first().is_none_or(|a| matches!(a, Arg::Omitted)) {
        return Ok(Fields::default());
    }
    let first = arg_value(ex, args.first())?;
    match &first {
        Value::String(keys) => from_keys(ex, keys, args.get(1..).unwrap_or_default()),
        _ if Structure::of(&first).is_some_and(copyable) => Ok(Structure::of(&first)
            .map(Structure::fields)
            .unwrap_or_default()),
        _ if fixed => Err(type_mismatch(1).into()),
        Value::Undefined | Value::Null => Ok(Fields::default()),
        other => {
            let keys = ex.present(other)?;
            from_keys(ex, &keys, args.get(1..).unwrap_or_default())
        }
    }
}

pub fn new_structure(fields: Vec<(&str, Value)>) -> Value {
    let mut f = Fields::default();
    for (k, v) in fields {
        let old = f.insert(Str::from(k), v);
        drop(old);
    }
    Structure::new_value(f, false)
}

pub fn new_fixed_structure_of(fields: Vec<(&str, Value)>) -> Value {
    let mut f = Fields::default();
    for (k, v) in fields {
        let old = f.insert(Str::from(k), v);
        drop(old);
    }
    Structure::new_value(f, true)
}

pub fn is_fixed_structure(v: &Value) -> bool {
    Structure::of(v).is_some_and(|s| s.fixed)
}

pub fn structure_get(v: &Value, key: &str) -> Option<Value> {
    let f = Structure::of(v)?.fields.borrow();
    f.find(key).map(|i| f.entries[i].value.clone())
}

pub(crate) fn field_pairs(v: &Value) -> Option<Vec<(Str, Value)>> {
    let f = Structure::of(v)?.fields.borrow();
    Some(
        f.entries
            .iter()
            .map(|e| (e.key.clone(), e.value.clone()))
            .collect(),
    )
}

pub fn structure_fields(v: &Value) -> Option<Vec<(String, Value)>> {
    let f = Structure::of(v)?.fields.borrow();
    Some(
        f.entries
            .iter()
            .map(|e| (e.key.to_string_lossy(), e.value.clone()))
            .collect(),
    )
}

impl Structure {
    pub(super) fn retained(
        &self,
        a: &mut impl super::accounting::Charge,
    ) -> super::accounting::Result<()> {
        let fields = self
            .fields
            .try_borrow()
            .map_err(|_| super::RetainedChargeError::Borrowed)?;
        a.vector(&fields.entries)?;
        for (key, capacity, bytes) in [
            (
                std::ptr::from_ref(&fields.by_name) as usize,
                fields.by_name.capacity(),
                bsl_vm::retained_hash_bytes::<(String, usize)>(fields.by_name.capacity()),
            ),
            (
                std::ptr::from_ref(&fields.by_id) as usize,
                fields.by_id.capacity(),
                bsl_vm::retained_hash_bytes::<(u32, usize)>(fields.by_id.capacity()),
            ),
        ] {
            a.work(capacity as u64)?;
            a.block(
                5,
                key,
                bytes.ok_or(super::RetainedChargeError::Unsupported)?,
            )?;
        }
        for name in fields.by_name.keys() {
            a.string(name)?;
        }
        for field in &fields.entries {
            a.text(&field.key)?;
            a.value(&field.value)?;
        }
        Ok(())
    }
}

impl Structure {
    pub(super) fn serial_snapshot(
        &self,
        ex: &mut Execution,
        w: &mut crate::serial::codec::InternalWriter,
    ) -> Result<Vec<(Str, Value)>, bsl_vm::Exception> {
        let base = self.retained_bytes(ex).map_err(|e| match e {
            bsl_vm::CallError::Host(e) => ex.error(e),
            bsl_vm::CallError::Exc(e) => e,
        })?;
        let fields = self.fields.borrow();
        ex.charge(fields.entries.len() as u64)?;
        let mut bytes = base.saturating_add(
            (fields.entries.len() as u64)
                .saturating_mul(std::mem::size_of::<(Str, Value)>() as u64),
        );
        for field in &fields.entries {
            bytes = bytes
                .saturating_add(super::retained::text_extra(&field.key))
                .saturating_add((field.key.len() as u64).saturating_mul(12))
                .saturating_add(super::codec::serial_value_bytes(&field.value));
        }
        w.account(ex, bytes)?;
        let mut snapshot = Vec::new();
        snapshot
            .try_reserve_exact(fields.entries.len())
            .map_err(|_| ex.out_of_memory())?;
        for field in &fields.entries {
            snapshot.push((
                field.key.clone(),
                super::codec::serial_clone(ex, &field.value)?,
            ));
        }
        Ok(snapshot)
    }
}
