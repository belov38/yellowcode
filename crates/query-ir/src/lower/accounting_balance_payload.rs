use crate::schema::{QTableId, QuerySchema, StorageBinding};
use crate::{DateQ, ExecError, NumQ, QShared, QType, StrQ};
use ibschema::logical::{TypeCode, VAR};
use ibschema::storage::{FieldId, FieldInfo, IndexId, StorageMap, TableId};
use memory_budget::{
    BudgetError, BudgetedVec, Category, Charged, RequestMemory, Reservation, Shared,
};
use std::sync::Arc;

pub enum BalanceBuf<T> {
    Ordinary(Vec<T>),
    Managed(Charged<Vec<T>>),
}

impl<T> BalanceBuf<T> {
    pub fn as_slice(&self) -> &[T] {
        match self {
            Self::Ordinary(v) => v.as_slice(),
            Self::Managed(v) => v.as_slice(),
        }
    }

    pub fn reservation(&self) -> Option<&Reservation> {
        match self {
            Self::Ordinary(_) => None,
            Self::Managed(v) => Some(v.reservation()),
        }
    }
}

impl<T> std::ops::Deref for BalanceBuf<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}

impl<T: PartialEq> PartialEq for BalanceBuf<T> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: Eq> Eq for BalanceBuf<T> {}

impl<T: std::fmt::Debug> std::fmt::Debug for BalanceBuf<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_slice(), f)
    }
}

enum BufBuilder<T> {
    Ordinary(Vec<T>),
    Managed(BudgetedVec<T>),
}

impl<T> BufBuilder<T> {
    fn new(memory: Option<&RequestMemory>) -> Result<Self, ExecError> {
        match memory {
            Some(memory) => BudgetedVec::new(&memory.budget, Category::Execution)
                .map(Self::Managed)
                .map_err(memory_error),
            None => Ok(Self::Ordinary(Vec::new())),
        }
    }

    fn with_capacity(memory: Option<&RequestMemory>, capacity: usize) -> Result<Self, ExecError> {
        match memory {
            Some(memory) => {
                BudgetedVec::try_with_capacity(&memory.budget, Category::Execution, capacity)
                    .map(Self::Managed)
                    .map_err(memory_error)
            }
            None => Ok(Self::Ordinary(Vec::with_capacity(capacity))),
        }
    }

    fn try_push(&mut self, value: T) -> Result<(), ExecError> {
        match self {
            Self::Ordinary(v) => {
                v.push(value);
                Ok(())
            }
            Self::Managed(v) => v.try_push(value).map_err(memory_error),
        }
    }

    fn as_mut_slice(&mut self) -> &mut [T] {
        match self {
            Self::Ordinary(v) => v.as_mut_slice(),
            Self::Managed(v) => v.as_mut_slice(),
        }
    }

    fn truncate(&mut self, len: usize) {
        match self {
            Self::Ordinary(v) => v.truncate(len),
            Self::Managed(v) => v.truncate(len),
        }
    }

    fn finish(self) -> BalanceBuf<T> {
        match self {
            Self::Ordinary(v) => BalanceBuf::Ordinary(v),
            Self::Managed(v) => BalanceBuf::Managed(v.into_charged_vec()),
        }
    }
}

pub struct BalanceValueCheckL {
    pub nullable: bool,
    pub undefined: bool,
    pub boolean: bool,
    pub number: Option<NumQ>,
    pub string: Option<StrQ>,
    pub date: Option<DateQ>,
    pub uuid: bool,
    pub reference_tags: BalanceBuf<u32>,
}
impl PartialEq for BalanceValueCheckL {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            nullable,
            undefined,
            boolean,
            number,
            string,
            date,
            uuid,
            reference_tags,
        } = self;
        *nullable == other.nullable
            && *undefined == other.undefined
            && *boolean == other.boolean
            && *number == other.number
            && *string == other.string
            && *date == other.date
            && *uuid == other.uuid
            && *reference_tags == other.reference_tags
    }
}
#[derive(Debug, PartialEq)]
pub struct BalanceFieldCheckL {
    pub field: FieldId,
    pub value: BalanceValueCheckL,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BalanceExtSlotL {
    pub ordinal: u8,
    pub values: [FieldId; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BalanceExtEdL {
    pub table: TableId,
    pub main_period: FieldId,
    pub main_recorder: FieldId,
    pub main_line: FieldId,
    pub period: FieldId,
    pub recorder: FieldId,
    pub line: FieldId,
    pub correspond: FieldId,
    pub kind: FieldId,
    pub value: FieldId,
    pub max_ext_dims: u8,
    pub main_by_period: Option<IndexId>,
    pub ed_by_period: Option<IndexId>,
}

pub struct BalanceExt1L {
    pub section: TableId,
    pub owner: FieldId,
    pub ordinal: FieldId,
    pub turnover_only: FieldId,
    pub dim_kind: Option<FieldId>,
    pub kind_ref_table: u32,
    pub requested_kinds: Option<BalanceBuf<[u8; 16]>>,
    pub physical_values: BalanceBuf<[FieldId; 2]>,
    pub ed: Option<BalanceExtEdL>,
    pub ext_flag_fields: BalanceBuf<FieldId>,
    pub slots: BalanceBuf<BalanceExtSlotL>,
    pub value_check: BalanceValueCheckL,
    pub shared_checks: BalanceBuf<BalanceFieldCheckL>,
}
impl PartialEq for BalanceExt1L {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            section,
            owner,
            ordinal,
            turnover_only,
            dim_kind,
            kind_ref_table,
            requested_kinds,
            physical_values,
            ed,
            ext_flag_fields,
            slots,
            value_check,
            shared_checks,
        } = self;
        *section == other.section
            && *owner == other.owner
            && *ordinal == other.ordinal
            && *turnover_only == other.turnover_only
            && *dim_kind == other.dim_kind
            && *kind_ref_table == other.kind_ref_table
            && *requested_kinds == other.requested_kinds
            && *physical_values == other.physical_values
            && *ed == other.ed
            && *ext_flag_fields == other.ext_flag_fields
            && *slots == other.slots
            && *value_check == other.value_check
            && *shared_checks == other.shared_checks
    }
}

impl std::fmt::Debug for BalanceValueCheckL {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BalanceValueCheckL")
            .field("nullable", &self.nullable)
            .field("undefined", &self.undefined)
            .field("boolean", &self.boolean)
            .field("number", &self.number)
            .field("string", &self.string)
            .field("date", &self.date)
            .field("uuid", &self.uuid)
            .field("reference_tags_len", &self.reference_tags.len())
            .finish()
    }
}
impl std::fmt::Debug for BalanceExt1L {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BalanceExt1L")
            .field("section", &self.section)
            .field("owner", &self.owner)
            .field("ordinal", &self.ordinal)
            .field("turnover_only", &self.turnover_only)
            .field("dim_kind", &self.dim_kind)
            .field("kind_ref_table", &self.kind_ref_table)
            .field(
                "requested_kinds_len",
                &self.requested_kinds.as_ref().map(|v| v.len()),
            )
            .field("physical_values_len", &self.physical_values.len())
            .field("ed", &self.ed)
            .field("ext_flag_fields_len", &self.ext_flag_fields.len())
            .field("slots_len", &self.slots.len())
            .field("value_check", &self.value_check)
            .field("shared_checks_len", &self.shared_checks.len())
            .finish()
    }
}

pub(crate) fn memory_error(error: BudgetError) -> ExecError {
    match error {
        BudgetError::Limit(limit) => ExecError::Memory(limit),
        BudgetError::Overflow => ExecError::Memory(memory_budget::MemoryLimit {
            category: Category::Execution,
            requested: u64::MAX,
            reason: memory_budget::LimitReason::InvalidSize,
        }),
        BudgetError::AllocationFailed => {
            ExecError::Fatal("accounting payload allocation failed".into())
        }
    }
}
fn fatal(message: &'static str) -> ExecError {
    ExecError::Fatal(message.into())
}
fn later() -> ExecError {
    ExecError::Later {
        what: "Q6a-AccountingBalanceExtDimensionLayout",
        stage: "Q6a",
    }
}

pub(super) fn validate_shape(
    semantic: &QType,
    physical: &FieldInfo,
    storage: &StorageBinding,
    map: &StorageMap,
) -> Result<(), ExecError> {
    if semantic
        .number
        .is_some_and(|q| q.digits > 38 || q.scale > q.digits)
        || semantic.string.is_some_and(|q| q.len >= VAR)
    {
        return Err(later());
    }
    if semantic
        .others
        .iter()
        .any(|other| *other != crate::Other::Uuid)
    {
        return Err(later());
    }
    let uuid = semantic.others.contains(&crate::Other::Uuid);
    for (index, atom) in semantic.refs.iter().enumerate() {
        let tag = storage
            .ref_number(*atom)
            .ok_or_else(|| fatal("accounting payload: unbound semantic reference"))?;
        if semantic
            .refs
            .iter()
            .take(index)
            .any(|other| storage.ref_number(*other) == Some(tag))
        {
            return Err(fatal("accounting payload: aliased semantic reference tags"));
        }
    }
    let tag_count = semantic.refs.len();
    let first_tag = semantic
        .refs
        .first()
        .and_then(|atom| storage.ref_number(*atom));
    let carrier = physical
        .types
        .first()
        .is_some_and(|ty| ty.code == TypeCode::E);
    let atoms = usize::from(semantic.boolean)
        + usize::from(semantic.number.is_some())
        + usize::from(semantic.string.is_some())
        + usize::from(semantic.date.is_some())
        + usize::from(uuid)
        + usize::from(tag_count != 0);
    if atoms == 0 || (carrier != (atoms > 1 || tag_count > 1)) {
        return Err(fatal("accounting payload: contradictory composite carrier"));
    }
    let mut codes = [false; 8];
    for ty in &physical.types {
        let seen = match ty.code {
            TypeCode::E => &mut codes[0],
            TypeCode::L => &mut codes[1],
            TypeCode::N => &mut codes[2],
            TypeCode::S => &mut codes[3],
            TypeCode::T => &mut codes[4],
            TypeCode::R => &mut codes[5],
            TypeCode::B => &mut codes[6],
            TypeCode::V => return Err(later()),
        };
        if *seen {
            return Err(fatal("accounting payload: duplicate physical atom"));
        }
        *seen = true;
        let valid = match ty.code {
            TypeCode::E => carrier && ty.length == 0 && ty.precision == 0,
            TypeCode::L => semantic.boolean && ty.length == 0 && ty.precision == 0,
            TypeCode::N => semantic.number.is_some_and(|q| {
                ty.length == u32::from(q.digits) && ty.precision == u32::from(q.scale)
            }),
            TypeCode::S => semantic.string.is_some_and(|q| {
                let length = if q.len == 0 {
                    VAR
                } else if q.fixed {
                    q.len
                } else {
                    VAR | q.len
                };
                ty.length == length && ty.precision == 0
            }),
            TypeCode::T => semantic.date.is_some() && ty.length == 0 && ty.precision == 0,
            TypeCode::B => uuid && ty.length == 16 && ty.precision == 0,
            TypeCode::R if tag_count == 1 => {
                ty.ref_kind == 3
                    && map
                        .table_by_name(&ty.ref_table)
                        .and_then(|id| map.ref_number(id))
                        == first_tag
            }
            TypeCode::R => tag_count > 1 && ty.ref_kind == 4 && ty.ref_table.is_empty(),
            TypeCode::V => false,
        };
        if !valid {
            return Err(fatal(
                "accounting payload: physical atom contradicts semantic type",
            ));
        }
    }
    if codes[1] != semantic.boolean
        || codes[2] != semantic.number.is_some()
        || codes[3] != semantic.string.is_some()
        || codes[4] != semantic.date.is_some()
        || codes[5] == (tag_count == 0)
        || codes[6] != uuid
    {
        return Err(fatal("accounting payload: incomplete physical union"));
    }
    Ok(())
}

pub(super) fn value_check(
    semantic: &QType,
    physical: &FieldInfo,
    storage: &StorageBinding,
    map: &StorageMap,
    memory: Option<&RequestMemory>,
) -> Result<BalanceValueCheckL, ExecError> {
    validate_shape(semantic, physical, storage, map)?;
    let uuid = semantic.others.contains(&crate::Other::Uuid);
    let mut tags = BufBuilder::with_capacity(memory, semantic.refs.len())?;
    for atom in &semantic.refs {
        tags.try_push(
            storage
                .ref_number(*atom)
                .ok_or_else(|| fatal("accounting payload: unbound semantic reference"))?,
        )?;
    }
    tags.as_mut_slice().sort_unstable();
    let slice = tags.as_mut_slice();
    let mut unique: usize = 0;
    for index in 0..slice.len() {
        if slice.get(index) != unique.checked_sub(1).and_then(|last| slice.get(last)) {
            slice.swap(unique, index);
            unique += 1;
        }
    }
    tags.truncate(unique);
    let tags = tags.finish();
    if let Some(memory) = memory {
        assert!(
            tags.reservation()
                .is_some_and(|res| res.budget().same_scope(&memory.budget))
        );
    }
    let carrier = physical
        .types
        .first()
        .is_some_and(|ty| ty.code == TypeCode::E);
    Ok(BalanceValueCheckL {
        nullable: physical.nullable,
        undefined: carrier,
        boolean: semantic.boolean,
        number: semantic.number,
        string: semantic.string,
        date: semantic.date,
        uuid,
        reference_tags: tags,
    })
}

pub(super) fn policy_type<'a>(
    schema: &'a QuerySchema,
    storage: &StorageBinding,
    register: QTableId,
    field: FieldId,
) -> Result<&'a QType, ExecError> {
    let mut ty = None;
    for (index, candidate) in schema.table(register).fields.iter().enumerate() {
        let id = crate::schema::QFieldId(
            u16::try_from(index)
                .map_err(|_| fatal("accounting payload: logical field index overflow"))?,
        );
        if storage.field(register, id) == Some(field) {
            if ty.is_some_and(|old| old != &candidate.ty) {
                return Err(fatal("accounting payload: policy alias type mismatch"));
            }
            ty = Some(&candidate.ty);
        }
    }
    ty.ok_or_else(|| fatal("accounting payload: policy field has no semantic binding"))
}

pub(super) struct ExtKindRemap<'a> {
    pub dim_kind: FieldId,
    pub kind_ref_table: u32,
    pub requested_kinds: &'a [[u8; 16]],
    pub physical_slots: Vec<([FieldId; 2], &'a QType)>,
}

#[allow(
    clippy::too_many_arguments,
    reason = "builder accepts validated section identity, slot specs, optional kind remap, and memory"
)]
pub(super) fn build<'a>(
    identity: (TableId, FieldId, FieldId, FieldId),
    slot_specs: impl Iterator<Item = Result<(u8, [FieldId; 2], &'a QType), ExecError>>,
    ext_remap: Option<ExtKindRemap<'a>>,
    ext_flag_fields: &[FieldId],
    main: TableId,
    shared: impl Iterator<Item = Result<(FieldId, &'a QType), ExecError>>,
    storage: &StorageBinding,
    map: &StorageMap,
    memory: Option<&RequestMemory>,
) -> Result<QShared<BalanceExt1L>, ExecError> {
    let (section, owner, ordinal, turnover_only) = identity;
    let main_info = map
        .try_table(main)
        .ok_or_else(|| fatal("accounting payload: missing main"))?;
    let mut slots = BufBuilder::new(memory)?;
    let mut first_check: Option<BalanceValueCheckL> = None;
    for spec in slot_specs {
        let (slot_ordinal, values, semantic) = spec?;
        let dr = value_check(
            semantic,
            main_info
                .field(values[0])
                .ok_or_else(|| fatal("accounting payload: missing ValueDt"))?,
            storage,
            map,
            memory,
        )?;
        let cr = value_check(
            semantic,
            main_info
                .field(values[1])
                .ok_or_else(|| fatal("accounting payload: missing ValueCt"))?,
            storage,
            map,
            memory,
        )?;
        if dr != cr {
            return Err(fatal("accounting payload: incompatible side checks"));
        }
        drop(cr);
        match &first_check {
            None => first_check = Some(dr),
            Some(existing) => {
                if *existing != dr {
                    return Err(fatal(
                        "accounting payload: incompatible subconto slot checks",
                    ));
                }
                drop(dr);
            }
        }
        slots.try_push(BalanceExtSlotL {
            ordinal: slot_ordinal,
            values,
        })?;
    }
    let dr = first_check.ok_or_else(|| fatal("accounting payload: missing subconto slots"))?;
    let slots = slots.finish();
    let (dim_kind, kind_ref_table, requested_kinds, physical_values) = match ext_remap {
        None => (None, 0, None, BufBuilder::new(memory)?.finish()),
        Some(remap) => {
            let mut req = BufBuilder::with_capacity(memory, remap.requested_kinds.len())?;
            for &id in remap.requested_kinds {
                req.try_push(id)?;
            }
            let mut phys = BufBuilder::with_capacity(memory, remap.physical_slots.len())?;
            for (values, semantic) in remap.physical_slots {
                let p_dr = value_check(
                    semantic,
                    main_info
                        .field(values[0])
                        .ok_or_else(|| fatal("accounting payload: missing physical ValueDt"))?,
                    storage,
                    map,
                    memory,
                )?;
                let p_cr = value_check(
                    semantic,
                    main_info
                        .field(values[1])
                        .ok_or_else(|| fatal("accounting payload: missing physical ValueCt"))?,
                    storage,
                    map,
                    memory,
                )?;
                if p_dr != dr || p_cr != dr {
                    return Err(fatal(
                        "accounting payload: incompatible physical subconto slot checks",
                    ));
                }
                drop((p_dr, p_cr));
                phys.try_push(values)?;
            }
            (
                Some(remap.dim_kind),
                remap.kind_ref_table,
                Some(req.finish()),
                phys.finish(),
            )
        }
    };
    let mut checks = BufBuilder::new(memory)?;
    for shared in shared {
        let (field, semantic) = shared?;
        let value = value_check(
            semantic,
            main_info
                .field(field)
                .ok_or_else(|| fatal("accounting payload: missing shared field"))?,
            storage,
            map,
            memory,
        )?;
        checks.try_push(BalanceFieldCheckL { field, value })?;
    }
    let checks = checks.finish();
    let mut charged_flags = BufBuilder::with_capacity(memory, ext_flag_fields.len())?;
    for &field in ext_flag_fields {
        charged_flags.try_push(field)?;
    }
    let ext_flag_fields = charged_flags.finish();
    if let Some(memory) = memory {
        assert!(
            slots
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(
            ext_flag_fields
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(
            physical_values
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        if let Some(ref req) = requested_kinds {
            assert!(
                req.reservation()
                    .is_some_and(|r| r.budget().same_scope(&memory.budget))
            );
        }
        assert!(
            checks
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(
            dr.reference_tags
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(checks.iter().all(|check| {
            check
                .value
                .reference_tags
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        }));
    }
    let payload = BalanceExt1L {
        section,
        owner,
        ordinal,
        turnover_only,
        dim_kind,
        kind_ref_table,
        requested_kinds,
        physical_values,
        ed: None,
        ext_flag_fields,
        slots,
        value_check: dr,
        shared_checks: checks,
    };
    match memory {
        Some(memory) => {
            let node = memory
                .budget
                .try_reserve(Category::Execution, 0)
                .map_err(ExecError::Memory)?;
            assert!(node.budget().same_scope(&memory.budget));
            Ok(QShared::from_managed(
                Shared::try_new(payload, node).map_err(memory_error)?,
            ))
        }
        None => Ok(QShared::from(Arc::new(payload))),
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "builder accepts validated section identity, AccRgED descriptor, ordinals, optional requested kinds, and memory"
)]
pub(super) fn build_ed<'a>(
    identity: (TableId, FieldId, FieldId, FieldId),
    dim_kind: FieldId,
    kind_ref_table: u32,
    ed: BalanceExtEdL,
    ordinals: &[u8],
    requested_kinds: Option<&[[u8; 16]]>,
    ext_flag_fields: &[FieldId],
    semantic_ext: &QType,
    main: TableId,
    shared: impl Iterator<Item = Result<(FieldId, &'a QType), ExecError>>,
    storage: &StorageBinding,
    map: &StorageMap,
    memory: Option<&RequestMemory>,
) -> Result<QShared<BalanceExt1L>, ExecError> {
    let (section, owner, ordinal, turnover_only) = identity;
    let main_info = map
        .try_table(main)
        .ok_or_else(|| fatal("accounting payload: missing main"))?;
    let ed_info = map
        .try_table(ed.table)
        .ok_or_else(|| fatal("accounting payload: missing AccRgED"))?;
    if ordinals.is_empty() {
        return Err(fatal("accounting payload: missing subconto slots"));
    }
    let val_check = value_check(
        semantic_ext,
        ed_info
            .field(ed.value)
            .ok_or_else(|| fatal("accounting payload: missing AccRgED Value"))?,
        storage,
        map,
        memory,
    )?;
    let mut slots = BufBuilder::with_capacity(memory, ordinals.len())?;
    for &slot_ordinal in ordinals {
        slots.try_push(BalanceExtSlotL {
            ordinal: slot_ordinal,
            values: [FieldId(0), FieldId(0)],
        })?;
    }
    let slots = slots.finish();
    let requested_kinds = match requested_kinds {
        None => None,
        Some(ids) => {
            let mut req = BufBuilder::with_capacity(memory, ids.len())?;
            for &id in ids {
                req.try_push(id)?;
            }
            Some(req.finish())
        }
    };
    let physical_values = BufBuilder::new(memory)?.finish();
    let mut checks = BufBuilder::new(memory)?;
    for shared in shared {
        let (field, semantic) = shared?;
        let value = value_check(
            semantic,
            main_info
                .field(field)
                .ok_or_else(|| fatal("accounting payload: missing shared field"))?,
            storage,
            map,
            memory,
        )?;
        checks.try_push(BalanceFieldCheckL { field, value })?;
    }
    let checks = checks.finish();
    let mut charged_flags = BufBuilder::with_capacity(memory, ext_flag_fields.len())?;
    for &field in ext_flag_fields {
        charged_flags.try_push(field)?;
    }
    let ext_flag_fields = charged_flags.finish();
    if let Some(memory) = memory {
        assert!(
            slots
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(
            ext_flag_fields
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(
            physical_values
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        if let Some(ref req) = requested_kinds {
            assert!(
                req.reservation()
                    .is_some_and(|r| r.budget().same_scope(&memory.budget))
            );
        }
        assert!(
            checks
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(
            val_check
                .reference_tags
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        );
        assert!(checks.iter().all(|check| {
            check
                .value
                .reference_tags
                .reservation()
                .is_some_and(|r| r.budget().same_scope(&memory.budget))
        }));
    }
    let payload = BalanceExt1L {
        section,
        owner,
        ordinal,
        turnover_only,
        dim_kind: Some(dim_kind),
        kind_ref_table,
        requested_kinds,
        physical_values,
        ed: Some(ed),
        ext_flag_fields,
        slots,
        value_check: val_check,
        shared_checks: checks,
    };
    match memory {
        Some(memory) => {
            let node = memory
                .budget
                .try_reserve(Category::Execution, 0)
                .map_err(ExecError::Memory)?;
            assert!(node.budget().same_scope(&memory.budget));
            Ok(QShared::from_managed(
                Shared::try_new(payload, node).map_err(memory_error)?,
            ))
        }
        None => Ok(QShared::from(Arc::new(payload))),
    }
}
