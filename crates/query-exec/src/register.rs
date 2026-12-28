use std::collections::BTreeMap;
use std::ops::Bound;

use bsl_prim::{BslDate, Number};
use ibschema::names::{StdField, purpose, role};
use ibschema::storage::{FieldId, IndexId, StorageMap, TableId, TableInfo};
use ibschema::values::Uuid16;
use query_ir::{ExecError, QValue};

use crate::source::{DataSource, IndexPrefixes, Row, RowIter};

fn current_totals_period() -> BslDate {
    BslDate::from_parts(3999, 11, 1, 0, 0, 0).unwrap_or(BslDate::EMPTY)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisterSettings {
    pub use_totals: bool,
    pub calculated: Option<BslDate>,
    pub current: bool,
    pub use_splitter: bool,
    pub min_period: BslDate,
    pub min_calculated: Option<BslDate>,
    pub agg_mode: bool,
    pub slice_using: Option<bool>,
}

impl RegisterSettings {
    pub fn defaults() -> RegisterSettings {
        RegisterSettings {
            use_totals: true,
            calculated: None,
            current: true,
            use_splitter: false,
            min_period: current_totals_period(),
            min_calculated: None,
            agg_mode: false,
            slice_using: None,
        }
    }

    pub fn movements_only() -> RegisterSettings {
        RegisterSettings {
            current: false,
            calculated: None,
            agg_mode: true,
            slice_using: Some(false),
            ..RegisterSettings::defaults()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterKind {
    Accumulation,
    Information,
    Accounting,
}

fn fatal(s: impl Into<String>) -> ExecError {
    ExecError::Fatal(s.into())
}

fn service(map: &StorageMap, md: Uuid16, role: &str) -> Option<TableId> {
    map.object(md)?
        .service
        .iter()
        .find(|(p, _)| p == role)
        .map(|(_, t)| *t)
}

pub fn reg_id(md: Uuid16) -> [u8; 16] {
    md.to_bytes_le()
}

fn get<'r>(info: &TableInfo, row: &'r [QValue], std: StdField) -> Option<&'r QValue> {
    let f = info.field_by_std(std)?;
    row.get(usize::from(f.0))
}

fn date(v: Option<&QValue>) -> Option<BslDate> {
    match v {
        Some(QValue::Date(d)) if *d != BslDate::EMPTY => Some(*d),
        _ => None,
    }
}

fn boolean(v: Option<&QValue>) -> Option<bool> {
    match v {
        Some(QValue::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn is_one(v: Option<&QValue>) -> bool {
    matches!(v, Some(QValue::Number(n)) if *n == Number::from(1))
}

fn is_empty_value(v: &QValue) -> bool {
    match v {
        QValue::Null | QValue::Undefined => true,
        QValue::Number(n) => *n == Number::zero(),
        QValue::String(s) => s.is_empty(),
        QValue::Bool(b) => !*b,
        QValue::Binary(b) => b.iter().all(|x| *x == 0),
        _ => false,
    }
}

fn settings_row(
    src: &dyn DataSource,
    t: TableId,
    md: Uuid16,
    kind: RegisterKind,
) -> Result<Option<Row>, ExecError> {
    let info = src
        .map()
        .try_table(t)
        .ok_or_else(|| fatal("register settings: unknown table"))?;
    let want = reg_id(md);
    let mut found: Vec<Row> = Vec::new();
    for row in src.scan(t)? {
        let row = row?;
        let hit = match get(info, &row, StdField::RegId) {
            Some(QValue::Binary(b)) => b.as_ref() == want.as_slice(),
            None if kind == RegisterKind::Information
                && info.field_by_std(StdField::RegId).is_none() =>
            {
                true
            }
            _ => false,
        };
        if hit {
            found.push(row);
        }
    }
    if found.len() <= 1 {
        return Ok(found.pop());
    }
    let shared = |row: &Row| {
        info.separators
            .iter()
            .all(|sep| row.get(usize::from(sep.field.0)).is_none_or(is_empty_value))
    };
    found
        .into_iter()
        .find(shared)
        .map(Some)
        .ok_or_else(|| {
            fatal(format!(
                "register settings: several rows of {} and none of the shared area (data areas: stage Q7)",
                info.logical
            ))
        })
}

fn apply_accumulation_row(info: &TableInfo, row: &[QValue], s: &mut RegisterSettings) {
    s.use_totals = !is_one(get(info, row, StdField::UseTotals));
    s.calculated = date(get(info, row, StdField::Period));
    s.current = boolean(get(info, row, StdField::ActualPeriod)).unwrap_or(true);
    s.use_splitter = boolean(get(info, row, StdField::UseSplitter)).unwrap_or(false);
    s.min_period = date(get(info, row, StdField::MinPeriod)).unwrap_or(s.min_period);
    s.min_calculated = date(get(info, row, StdField::MinCalculatedPeriod));
}

fn accounting_options(map: &StorageMap, md: Uuid16) -> Result<TableId, ExecError> {
    let mut tables = map
        .object(md)
        .into_iter()
        .flat_map(|o| &o.service)
        .filter(|(r, _)| r == role::ACCOUNT_REGISTER_TOTALS_OPTIONS);
    let t = tables.next().map(|(_, t)| *t).ok_or_else(|| {
        fatal(format!(
            "register settings: no {} service table for register {md}",
            purpose::ACC_RG_OPT
        ))
    })?;
    if tables.next().is_some() {
        return Err(fatal("register settings: ambiguous AccRgOpt service role"));
    }
    Ok(t)
}

fn validate_accounting_fields(info: &TableInfo, allow_separators: bool) -> Result<(), ExecError> {
    if !allow_separators && !info.separators.is_empty() {
        return Err(fatal(
            "register settings: AccRgOpt physical separators require accounting area selection (stage Q7)",
        ));
    }
    validate_accounting_standard_fields(info)
}

fn validate_accounting_standard_fields(info: &TableInfo) -> Result<(), ExecError> {
    for std in [
        StdField::RegId,
        StdField::Period,
        StdField::ActualPeriod,
        StdField::UseTotals,
        StdField::MinPeriod,
        StdField::UseSplitter,
        StdField::MinCalculatedPeriod,
    ] {
        let mut positions = info
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.std == Some(std));
        let first = positions.next();
        if first.is_none() && std == StdField::MinCalculatedPeriod {
            continue;
        }
        if first.is_none_or(|(i, _)| u16::try_from(i).is_err()) || positions.next().is_some() {
            return Err(fatal(format!(
                "register settings: AccRgOpt missing or ambiguous {} field",
                std.logical()
            )));
        }
    }
    Ok(())
}

fn balance_areas_later() -> ExecError {
    ExecError::Later {
        what: "Q6a-AccountingBalanceAreas",
        stage: "Q7c",
    }
}

pub(crate) fn area_value_compatible(actual: &QValue, expected: &QValue) -> bool {
    match (actual, expected) {
        (QValue::Number(_), QValue::Number(_))
        | (QValue::String(_), QValue::String(_))
        | (QValue::Bool(_), QValue::Bool(_))
        | (QValue::Date(_), QValue::Date(_)) => true,
        (QValue::Ref { table: a, .. }, QValue::Ref { table: b, .. }) => a == b,
        _ => false,
    }
}

pub(crate) fn read_accounting_balance_settings(
    src: &dyn DataSource,
    md: Uuid16,
    areas: &query_ir::lower::BalanceAreasL,
    observation: Option<&crate::observe::ObservationSession>,
) -> Result<(RegisterSettings, Vec<(Uuid16, QValue)>), ExecError> {
    use query_ir::lower::BalanceAreasL;
    if matches!(areas, BalanceAreasL::None) {
        let settings = read_register_settings_with_observation(
            src,
            md,
            RegisterKind::Accounting,
            observation,
        )?;
        return Ok((settings, Vec::new()));
    }
    let map = src.map();
    if map.object(md).is_none() {
        return Err(fatal(format!(
            "register settings: register {md} is not in the storage map"
        )));
    }
    let t = accounting_options(map, md)?;
    let info = map
        .try_table(t)
        .ok_or_else(|| fatal("register settings: unknown AccRgOpt table"))?;
    validate_accounting_standard_fields(info)?;
    match areas {
        BalanceAreasL::None => {
            return Err(fatal("register settings: unexpected empty Balance areas"));
        }
        BalanceAreasL::Exact(table_areas) => {
            if info.separators.len() != table_areas.options.len() {
                return Err(balance_areas_later());
            }
            for entry in &table_areas.options {
                if info.field(entry.field).is_none() {
                    return Err(fatal("register settings: missing AccRgOpt area field"));
                }
            }
        }
        BalanceAreasL::Unseparated(table_areas) => {
            if info.separators.len() != table_areas.options.len() {
                return Err(balance_areas_later());
            }
            for entry in &table_areas.options {
                if info.field(entry.field).is_none() {
                    return Err(fatal("register settings: missing AccRgOpt area field"));
                }
            }
        }
    }
    if let Some(obs) = observation {
        obs.table(t);
    }
    let want = reg_id(md);
    let mut found: Option<Row> = None;
    let mut duplicate = false;
    let mut malformed = false;
    let mut malformed_area = false;
    for row in src.scan(t)? {
        let row = row?;
        let id = match get(info, &row, StdField::RegId) {
            Some(QValue::Binary(id)) if id.len() == 16 => id,
            _ => {
                malformed = true;
                continue;
            }
        };
        if id.as_ref() != want.as_slice() {
            continue;
        }
        if let BalanceAreasL::Exact(table_areas) = areas {
            let mut matched = true;
            for entry in &table_areas.options {
                let Some(cell) = row.get(usize::from(entry.field.0)) else {
                    malformed_area = true;
                    matched = false;
                    break;
                };
                if !area_value_compatible(cell, &entry.value) {
                    malformed_area = true;
                    matched = false;
                    break;
                }
                if cell != &entry.value {
                    matched = false;
                    break;
                }
            }
            if !matched {
                continue;
            }
        }
        if found.is_some() {
            duplicate = true;
        } else {
            found = Some(row);
        }
    }
    if malformed {
        return Err(fatal(
            "register settings: AccRgOpt RegID must be 16-byte Binary",
        ));
    }
    if malformed_area {
        return Err(fatal(
            "register settings: AccRgOpt area separator type mismatch",
        ));
    }
    if duplicate {
        return Err(match areas {
            BalanceAreasL::Unseparated(_) => balance_areas_later(),
            BalanceAreasL::Exact(_) | BalanceAreasL::None => {
                fatal("register settings: duplicate AccRgOpt RegID")
            }
        });
    }
    let mut s = RegisterSettings::defaults();
    let mut observed = Vec::new();
    if let Some(row) = found {
        validate_accounting_row(info, &row)?;
        apply_accumulation_row(info, &row, &mut s);
        if let BalanceAreasL::Unseparated(table_areas) = areas {
            observed.reserve_exact(table_areas.options.len());
            for entry in &table_areas.options {
                let cell = row
                    .get(usize::from(entry.field.0))
                    .ok_or_else(|| fatal("register settings: missing AccRgOpt area value"))?;
                if matches!(cell, QValue::Null | QValue::Undefined) {
                    return Err(fatal(
                        "register settings: AccRgOpt area separator is NULL or Undefined",
                    ));
                }
                observed.push((entry.common_attribute, cell.clone()));
            }
        }
    }
    Ok((s, observed))
}

fn validate_accounting_layout(info: &TableInfo) -> Result<(), ExecError> {
    validate_accounting_fields(info, false)
}

fn accounting_row(
    info: &TableInfo,
    rows: RowIter<'_>,
    md: Uuid16,
) -> Result<Option<Row>, ExecError> {
    let want = reg_id(md);
    let mut found = None;
    let mut duplicate = false;
    let mut malformed = false;
    for row in rows {
        let row = row?;
        let id = match get(info, &row, StdField::RegId) {
            Some(QValue::Binary(id)) if id.len() == 16 => id,
            _ => {
                malformed = true;
                continue;
            }
        };
        if id.as_ref() == want.as_slice() {
            if found.is_some() {
                duplicate = true;
            } else {
                found = Some(row);
            }
        }
    }
    if malformed {
        return Err(fatal(
            "register settings: AccRgOpt RegID must be 16-byte Binary",
        ));
    }
    if duplicate {
        return Err(fatal("register settings: duplicate AccRgOpt RegID"));
    }
    Ok(found)
}

fn validate_accounting_row(info: &TableInfo, row: &[QValue]) -> Result<(), ExecError> {
    for std in [
        StdField::UseTotals,
        StdField::ActualPeriod,
        StdField::UseSplitter,
        StdField::Period,
        StdField::MinPeriod,
        StdField::MinCalculatedPeriod,
    ] {
        if std == StdField::MinCalculatedPeriod && info.field_by_std(std).is_none() {
            continue;
        }
        let valid = match (std, get(info, row, std)) {
            (StdField::UseTotals, Some(QValue::Number(n))) => {
                *n == Number::zero() || *n == Number::from(1)
            }
            (StdField::ActualPeriod | StdField::UseSplitter, Some(QValue::Bool(_))) => true,
            (StdField::MinPeriod, Some(QValue::Date(d))) => *d != BslDate::EMPTY,
            (StdField::Period | StdField::MinCalculatedPeriod, Some(QValue::Date(_))) => true,
            _ => false,
        };
        if !valid {
            return Err(fatal(format!(
                "register settings: invalid AccRgOpt {} value",
                std.logical()
            )));
        }
    }
    Ok(())
}

pub(crate) type InitialAreaSlots = Option<Vec<Option<QValue>>>;

pub(crate) fn read_accounting_turnovers_settings(
    src: &dyn DataSource,
    md: Uuid16,
    areas: Option<&query_ir::lower::TurnoversAreasL>,
    observation: Option<&crate::observe::ObservationSession>,
) -> Result<(RegisterSettings, InitialAreaSlots), ExecError> {
    let Some(areas) = areas else {
        let settings = read_register_settings_with_observation(
            src,
            md,
            RegisterKind::Accounting,
            observation,
        )?;
        return Ok((settings, None));
    };
    let map = src.map();
    if map.object(md).is_none() {
        return Err(fatal(format!(
            "register settings: register {md} is not in the storage map"
        )));
    }
    let t = accounting_options(map, md)?;
    let info = map
        .try_table(t)
        .ok_or_else(|| fatal("register settings: unknown AccRgOpt table"))?;
    validate_accounting_fields(info, true)?;
    let mut s = RegisterSettings::defaults();
    let want = reg_id(md);
    match areas {
        query_ir::lower::TurnoversAreasL::Exact { options, .. } => {
            for (field, _) in options {
                if info.field(*field).is_none() {
                    return Err(fatal(
                        "register settings: AccRgOpt separator field out of range",
                    ));
                }
            }
            if let Some(obs) = observation {
                obs.table(t);
            }
            let rows = src.scan(t)?;
            let mut found = None;
            let mut duplicate = false;
            let mut malformed = false;
            for row in rows {
                let row = row?;
                let mut matched = true;
                for (field, expected) in options {
                    let actual = row.get(usize::from(field.0)).ok_or_else(|| {
                        fatal("register settings: missing AccRgOpt separator field")
                    })?;
                    if actual != expected {
                        matched = false;
                        break;
                    }
                }
                if !matched {
                    continue;
                }
                let id = match get(info, &row, StdField::RegId) {
                    Some(QValue::Binary(id)) if id.len() == 16 => id,
                    _ => {
                        malformed = true;
                        continue;
                    }
                };
                if id.as_ref() == want.as_slice() {
                    if found.is_some() {
                        duplicate = true;
                    } else {
                        found = Some(row);
                    }
                }
            }
            if malformed {
                return Err(fatal(
                    "register settings: AccRgOpt RegID must be 16-byte Binary",
                ));
            }
            if duplicate {
                return Err(fatal("register settings: duplicate AccRgOpt RegID"));
            }
            if let Some(row) = found {
                validate_accounting_row(info, &row)?;
                apply_accumulation_row(info, &row, &mut s);
            }
            Ok((s, None))
        }
        query_ir::lower::TurnoversAreasL::Unseparated { slots, options, .. } => {
            for (slot, field) in options {
                if *slot >= *slots || info.field(*field).is_none() {
                    return Err(fatal(
                        "register settings: AccRgOpt separator slot out of range",
                    ));
                }
            }
            if let Some(obs) = observation {
                obs.table(t);
            }
            let rows = src.scan(t)?;
            let mut found = None;
            let mut multiple = false;
            let mut malformed = false;
            for row in rows {
                let row = row?;
                let id = match get(info, &row, StdField::RegId) {
                    Some(QValue::Binary(id)) if id.len() == 16 => id,
                    _ => {
                        malformed = true;
                        continue;
                    }
                };
                if id.as_ref() == want.as_slice() {
                    if found.is_some() {
                        multiple = true;
                    } else {
                        found = Some(row);
                    }
                }
            }
            if malformed {
                return Err(fatal(
                    "register settings: AccRgOpt RegID must be 16-byte Binary",
                ));
            }
            if multiple {
                if !options.is_empty() {
                    return Err(ExecError::Later {
                        what: "Q6b-TurnoversAreas",
                        stage: "Q7c",
                    });
                }
                return Err(fatal("register settings: duplicate AccRgOpt RegID"));
            }
            let mut seen = vec![None; usize::from(*slots)];
            if let Some(row) = found {
                validate_accounting_row(info, &row)?;
                apply_accumulation_row(info, &row, &mut s);
                for (slot, field) in options {
                    let val = row.get(usize::from(field.0)).ok_or_else(|| {
                        fatal("register settings: missing AccRgOpt separator field")
                    })?;
                    if let Some(entry) = seen.get_mut(usize::from(*slot)) {
                        *entry = Some(val.clone());
                    }
                }
            }
            Ok((s, Some(seen)))
        }
    }
}

pub fn read_register_settings(
    src: &dyn DataSource,
    md: Uuid16,
    kind: RegisterKind,
) -> Result<RegisterSettings, ExecError> {
    read_register_settings_with_observation(src, md, kind, None)
}

pub(crate) fn read_register_settings_with_observation(
    src: &dyn DataSource,
    md: Uuid16,
    kind: RegisterKind,
    observation: Option<&crate::observe::ObservationSession>,
) -> Result<RegisterSettings, ExecError> {
    let map = src.map();
    if map.object(md).is_none() {
        return Err(fatal(format!(
            "register settings: register {md} is not in the storage map"
        )));
    }
    let mut s = RegisterSettings::defaults();
    match kind {
        RegisterKind::Accounting => {
            let t = accounting_options(map, md)?;
            let info = map
                .try_table(t)
                .ok_or_else(|| fatal("register settings: unknown AccRgOpt table"))?;
            validate_accounting_layout(info)?;
            if let Some(obs) = observation {
                obs.table(t);
            }
            let rows = src.scan(t)?;
            if let Some(row) = accounting_row(info, rows, md)? {
                validate_accounting_row(info, &row)?;
                apply_accumulation_row(info, &row, &mut s);
            }
        }
        RegisterKind::Accumulation => {
            let t =
                service(map, md, role::ACCUMULATION_REGISTER_TOTALS_OPTIONS).ok_or_else(|| {
                    fatal(format!(
                        "register settings: no {} table for register {md}",
                        purpose::ACCUM_RG_OPT
                    ))
                })?;
            if let Some(obs) = observation {
                obs.table(t);
            }
            if let Some(row) = settings_row(src, t, md, kind)? {
                apply_accumulation_row(map.table(t), &row, &mut s);
            }
            if let Some(t) = service(map, md, role::ACCUMULATION_REGISTERS_AGGREGATES_OPTIONS) {
                let info = map.table(t);
                if let Some(obs) = observation {
                    obs.table(t);
                }
                if let Some(row) = settings_row(src, t, md, kind)? {
                    s.agg_mode = boolean(get(info, &row, StdField::AggMode)).unwrap_or(false);
                }
            }
        }
        RegisterKind::Information => {
            if let Some(t) = service(map, md, role::INFORMATION_REGISTER_TOTALS_OPTIONS) {
                let info = map.table(t);
                if let Some(obs) = observation {
                    obs.table(t);
                }
                if let Some(row) = settings_row(src, t, md, kind)? {
                    s.slice_using = boolean(get(info, &row, StdField::SliceUsing));
                }
            }
        }
    }
    Ok(s)
}

pub fn settings_tables(map: &StorageMap, md: Uuid16) -> Vec<TableId> {
    [
        role::ACCUMULATION_REGISTER_TOTALS_OPTIONS,
        role::ACCUMULATION_REGISTERS_AGGREGATES_OPTIONS,
        role::INFORMATION_REGISTER_TOTALS_OPTIONS,
        role::ACCOUNT_REGISTER_TOTALS_OPTIONS,
    ]
    .into_iter()
    .filter_map(|p| service(map, md, p))
    .collect()
}

pub fn accumulation_registers(map: &StorageMap) -> Vec<Uuid16> {
    let mut out: Vec<Uuid16> = map
        .tables()
        .iter()
        .filter(|t| t.purpose == role::ACCUMULATION_REGISTER_TOTALS_OPTIONS)
        .filter_map(|t| t.md)
        .collect();
    out.sort_by_key(|m| *m.as_bytes());
    out.dedup();
    out
}

fn encode_row(info: &TableInfo, md: Uuid16, s: &RegisterSettings) -> Row {
    let none = BslDate::EMPTY;
    info.fields
        .iter()
        .map(|f| match f.std {
            Some(StdField::RegId) => QValue::Binary(reg_id(md).as_slice().into()),
            Some(StdField::Period) => QValue::Date(s.calculated.unwrap_or(none)),
            Some(StdField::ActualPeriod) => QValue::Bool(s.current),
            Some(StdField::Periodicity) => QValue::Number(Number::from(9)),
            Some(StdField::RepetitionFactor) => QValue::Number(Number::from(1)),
            Some(StdField::UseTotals) => QValue::Number(Number::from(i32::from(!s.use_totals))),
            Some(StdField::MinPeriod) => QValue::Date(s.min_period),
            Some(StdField::UseSplitter) => QValue::Bool(s.use_splitter),
            Some(StdField::MinCalculatedPeriod) => QValue::Date(s.min_calculated.unwrap_or(none)),
            Some(StdField::AggMode) => QValue::Bool(s.agg_mode),
            Some(StdField::SliceUsing) => QValue::Bool(s.slice_using.unwrap_or(false)),
            _ => QValue::Null,
        })
        .collect()
}

pub struct SettingsOverride<'a> {
    inner: Inner<'a>,
    by_table: BTreeMap<TableId, Vec<(Uuid16, RegisterSettings)>>,
}

enum Inner<'a> {
    Borrowed(&'a dyn DataSource),
    Owned(Box<dyn DataSource + 'a>),
}

impl<'a> SettingsOverride<'a> {
    pub fn new(inner: &'a dyn DataSource) -> SettingsOverride<'a> {
        SettingsOverride {
            inner: Inner::Borrowed(inner),
            by_table: BTreeMap::new(),
        }
    }

    pub fn owning(inner: Box<dyn DataSource + 'a>) -> SettingsOverride<'a> {
        SettingsOverride {
            inner: Inner::Owned(inner),
            by_table: BTreeMap::new(),
        }
    }

    fn src(&self) -> &dyn DataSource {
        match &self.inner {
            Inner::Borrowed(s) => *s,
            Inner::Owned(s) => s.as_ref(),
        }
    }

    pub fn movements_everywhere(&mut self) -> &mut Self {
        for md in accumulation_registers(self.src().map()) {
            let stored = read_register_settings(self.src(), md, RegisterKind::Accumulation)
                .map(|s| s.use_totals)
                .unwrap_or(true);
            self.set(
                md,
                RegisterSettings {
                    use_totals: stored,
                    ..RegisterSettings::movements_only()
                },
            );
        }
        self
    }

    pub fn set(&mut self, md: Uuid16, s: RegisterSettings) -> &mut Self {
        for t in settings_tables(self.src().map(), md) {
            let rows = self.by_table.entry(t).or_default();
            rows.retain(|(m, _)| *m != md);
            rows.push((md, s.clone()));
        }
        self
    }
}

impl DataSource for SettingsOverride<'_> {
    fn collated_indexes(&self) -> bool {
        self.src().collated_indexes()
    }

    fn map(&self) -> &StorageMap {
        self.src().map()
    }

    fn scan(&self, t: TableId) -> Result<RowIter<'_>, ExecError> {
        let Some(over) = self.by_table.get(&t) else {
            return self.src().scan(t);
        };
        let info = self
            .src()
            .map()
            .try_table(t)
            .ok_or_else(|| fatal("register settings: unknown table"))?;
        let ids: Vec<Vec<u8>> = over.iter().map(|(md, _)| reg_id(*md).to_vec()).collect();
        let mut rows: Vec<Result<Row, ExecError>> = Vec::new();
        for row in self.src().scan(t)? {
            let row = row?;
            let replaced = matches!(get(info, &row, StdField::RegId),
                Some(QValue::Binary(b)) if ids.iter().any(|id| b.as_ref() == id.as_slice()));
            if !replaced {
                rows.push(Ok(row));
            }
        }
        rows.extend(over.iter().map(|(md, s)| Ok(encode_row(info, *md, s))));
        Ok(Box::new(rows.into_iter()))
    }

    fn range(
        &self,
        t: TableId,
        i: IndexId,
        lo: Bound<&[QValue]>,
        hi: Bound<&[QValue]>,
        desc: bool,
    ) -> Result<RowIter<'_>, ExecError> {
        if self.by_table.contains_key(&t) {
            return Err(fatal(
                "register settings override: only scans of a settings table are supported",
            ));
        }
        self.src().range(t, i, lo, hi, desc)
    }

    fn get_by_id(&self, t: TableId, id: &QValue) -> Result<Option<Row>, ExecError> {
        self.src().get_by_id(t, id)
    }

    fn row_count_estimate(&self, t: TableId) -> u64 {
        self.src().row_count_estimate(t)
    }

    fn scan_fields(&self, t: TableId, fields: &[FieldId]) -> Result<RowIter<'_>, ExecError> {
        if self.by_table.contains_key(&t) {
            return self.scan(t);
        }
        self.src().scan_fields(t, fields)
    }

    fn range_fields(
        &self,
        t: TableId,
        i: IndexId,
        lo: Bound<&[QValue]>,
        hi: Bound<&[QValue]>,
        desc: bool,
        fields: &[FieldId],
    ) -> Result<RowIter<'_>, ExecError> {
        if self.by_table.contains_key(&t) {
            return self.range(t, i, lo, hi, desc);
        }
        self.src().range_fields(t, i, lo, hi, desc, fields)
    }

    fn get_by_id_fields(
        &self,
        t: TableId,
        id: &QValue,
        fields: &[FieldId],
    ) -> Result<Option<Row>, ExecError> {
        self.src().get_by_id_fields(t, id, fields)
    }

    fn index_prefixes(
        &self,
        t: TableId,
        i: IndexId,
        n: usize,
        limit: usize,
    ) -> Result<Option<IndexPrefixes>, ExecError> {
        self.src().index_prefixes(t, i, n, limit)
    }

    fn get_by_id_in(
        &self,
        t: TableId,
        area: &[QValue],
        id: &QValue,
        fields: &[FieldId],
    ) -> Result<Option<Row>, ExecError> {
        self.src().get_by_id_in(t, area, id, fields)
    }
}

pub fn resolve_pending_view_failure(
    src: &dyn DataSource,
    register: Uuid16,
    original: query_ir::CompileError,
) -> Result<query_ir::CompileError, ExecError> {
    resolve_pending_view_failure_with_observation(src, register, original, None)
}

pub(crate) fn resolve_pending_view_failure_with_observation(
    src: &dyn DataSource,
    register: Uuid16,
    mut original: query_ir::CompileError,
    observation: Option<&crate::observe::ObservationSession>,
) -> Result<query_ir::CompileError, ExecError> {
    let settings = read_register_settings_with_observation(
        src,
        register,
        RegisterKind::Accumulation,
        observation,
    )?;
    if !settings.use_totals {
        original.cause = Some(Box::new(totals_off_cause()));
    }
    if let Some(obs) = observation {
        obs.terminal();
    }
    Ok(original)
}

fn totals_off_cause() -> query_ir::CompileError {
    query_syntax::QueryError::new(query_syntax::MsgId::USE_TOTALS_SWITCH_OFF, None)
}

struct TotalsUseStep {
    register: Uuid16,
    kind: RegisterKind,
    vt_kind: Option<query_ir::VtKind>,
    view: Option<query_syntax::Span>,
    has_dates: bool,
    has_extdims: bool,
    balance_areas: Option<query_ir::lower::BalanceAreasL>,
    turnovers_areas: Option<query_ir::lower::TurnoversAreasL>,
}

fn steps_of(r: &query_ir::RelL, out: &mut Vec<TotalsUseStep>) {
    use query_ir::{PExpr, RelL};
    let expr = |e: &PExpr, out: &mut Vec<TotalsUseStep>| {
        let mut subs: Vec<std::sync::Arc<RelL>> = Vec::new();
        crate::plan::walk(e, &mut |x| match x {
            PExpr::InQuery { q, .. } => subs.push(q.clone()),
            PExpr::SectionAgg { rel, .. } => subs.push(rel.clone()),
            _ => {}
        });
        for s in subs {
            steps_of(&s, out);
        }
    };
    match r {
        RelL::RegisterRows(s) => {
            out.push(TotalsUseStep {
                register: s.register,
                kind: match &s.rows {
                    query_ir::lower::RegisterRowsKindL::Accumulation(_) => {
                        RegisterKind::Accumulation
                    }
                    query_ir::lower::RegisterRowsKindL::Accounting(_) => RegisterKind::Accounting,
                    query_ir::lower::RegisterRowsKindL::AccountingTurnovers(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingBalance(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingBalanceAndTurnovers(_) => {
                        RegisterKind::Accounting
                    }
                },
                vt_kind: Some(s.kind),
                view: s.view,
                has_dates: match &s.rows {
                    query_ir::lower::RegisterRowsKindL::Accounting(a) => {
                        a.date_bounds.iter().any(Option::is_some)
                    }
                    query_ir::lower::RegisterRowsKindL::Accumulation(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingTurnovers(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingBalance(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingBalanceAndTurnovers(_) => false,
                },
                has_extdims: match &s.rows {
                    query_ir::lower::RegisterRowsKindL::Accounting(a) => !a.ext_dims.is_empty(),
                    query_ir::lower::RegisterRowsKindL::Accumulation(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingTurnovers(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingBalance(_)
                    | query_ir::lower::RegisterRowsKindL::AccountingBalanceAndTurnovers(_) => false,
                },
                balance_areas: match &s.rows {
                    query_ir::lower::RegisterRowsKindL::AccountingBalance(a) => {
                        Some(a.areas.clone())
                    }
                    query_ir::lower::RegisterRowsKindL::AccountingBalanceAndTurnovers(a) => {
                        Some(a.areas.clone())
                    }
                    _ => None,
                },
                turnovers_areas: match &s.rows {
                    query_ir::lower::RegisterRowsKindL::AccountingTurnovers(a) => a.areas.clone(),
                    _ => None,
                },
            });
            if let Some(child) = s.chart_input() {
                steps_of(child, out);
            }
        }
        RelL::Slice {
            input,
            totals,
            step,
        } => {
            out.push(TotalsUseStep {
                register: step.register,
                kind: RegisterKind::Information,
                vt_kind: None,
                view: step.view,
                has_dates: false,
                has_extdims: false,
                balance_areas: None,
                turnovers_areas: None,
            });
            steps_of(input, out);
            if let Some(t) = totals {
                steps_of(t, out);
            }
            for e in step.bound.iter() {
                expr(e, out);
            }
        }
        RelL::Empty | RelL::Scan { .. } | RelL::TempScan { .. } | RelL::Values { .. } => {}
        RelL::HierarchyClosure {
            seeds, policies, ..
        } => {
            match seeds {
                query_ir::lower::HierSeeds::Values(values) => {
                    values.iter().for_each(|e| expr(e, out));
                }
                query_ir::lower::HierSeeds::Rel(rel) => steps_of(rel, out),
            }
            (policies.iter().flat_map(|p| &p.visible)).for_each(|r| steps_of(r, out));
        }
        RelL::Join { l, r, on, .. } => {
            steps_of(l, out);
            steps_of(r, out);
            expr(on, out);
        }
        RelL::Filter { input, pred } => {
            steps_of(input, out);
            expr(pred, out);
        }
        RelL::Project { input, exprs } => {
            steps_of(input, out);
            exprs.iter().for_each(|e| expr(e, out));
        }
        RelL::RunningBalance { input, step } => {
            steps_of(input, out);
            expr(&step.period, out);
            step.period_fields.iter().for_each(|e| expr(e, out));
            step.bounds.iter().flatten().for_each(|e| expr(e, out));
        }
        RelL::Aggregate {
            input, keys, aggs, ..
        } => {
            steps_of(input, out);
            keys.iter().for_each(|e| expr(e, out));
            for agg in aggs {
                if let Some(e) = &agg.arg {
                    expr(e, out);
                }
            }
        }
        RelL::Sort { input, keys } | RelL::HierarchyOrder { input, keys, .. } => {
            steps_of(input, out);
            for (e, _) in keys {
                expr(e, out);
            }
        }
        RelL::CheckAccess { input, .. }
        | RelL::DefaultIfEmpty { input, .. }
        | RelL::Distinct(input)
        | RelL::Top { input, .. } => steps_of(input, out),
        RelL::SemiJoin { input, q, l, .. } => {
            l.iter().for_each(|e| expr(e, out));
            steps_of(input, out);
            steps_of(q, out);
        }
        RelL::Union { parts, .. } => parts.iter().for_each(|p| steps_of(p, out)),
    }
}

pub fn check_totals_use(
    stmt: &query_ir::lower::StmtL,
    src: &dyn DataSource,
    text: &str,
) -> Result<Option<query_ir::CompileError>, ExecError> {
    check_totals_use_impl(stmt, src, text, None, None)
}

fn check_totals_use_impl(
    stmt: &query_ir::lower::StmtL,
    src: &dyn DataSource,
    text: &str,
    observation: Option<&crate::observe::ObservationSession>,
    env: Option<&crate::ExecEnv<'_>>,
) -> Result<Option<query_ir::CompileError>, ExecError> {
    let mut steps = Vec::new();
    steps_of(&stmt.root, &mut steps);
    for s in steps {
        if !matches!(
            s.kind,
            RegisterKind::Accumulation | RegisterKind::Accounting
        ) {
            continue;
        }
        if s.kind == RegisterKind::Accounting
            && let Some(env) = env
        {
            crate::ops::check_accounting_cancel(env)?;
        }
        let settings = if let Some(areas) = &s.balance_areas {
            read_accounting_balance_settings(src, s.register, areas, observation)?.0
        } else if let Some(areas) = s.turnovers_areas.as_ref() {
            read_accounting_turnovers_settings(src, s.register, Some(areas), observation)?.0
        } else {
            read_register_settings_with_observation(src, s.register, s.kind, observation)?
        };
        if s.kind == RegisterKind::Accounting
            && let Some(env) = env
        {
            crate::ops::check_accounting_cancel(env)?;
        }
        if settings.use_totals {
            if s.kind == RegisterKind::Accounting
                && s.vt_kind == Some(query_ir::VtKind::DrCrTurnovers)
            {
                crate::ops::check_drcr_settings_shape(&settings, s.has_dates, s.has_extdims)?;
            }
            continue;
        }
        let cause = totals_off_cause();
        let Some(span) = s.view else {
            return Ok(Some(cause));
        };
        let map = query_syntax::SourceMap::new(text);
        let path = text
            .get(span.start as usize..span.end as usize)
            .unwrap_or_default();
        return Ok(Some(
            query_syntax::QueryError::new(
                query_syntax::MsgId::SELECT_ERROR_ERRORPROCESSINGVIEW,
                Some(map.at(text, span.start)),
            )
            .with_quoted(query_syntax::MsgArg::text(path))
            .with_cause(cause),
        ));
    }
    Ok(None)
}

pub(crate) fn check_slice_use(
    stmt: &query_ir::lower::StmtL,
    src: &dyn DataSource,
    observation: Option<&crate::observe::ObservationSession>,
) -> Result<(), ExecError> {
    let mut steps = Vec::new();
    steps_of(&stmt.root, &mut steps);
    for nested in &stmt.nested {
        if let Some(rows) = &nested.rows {
            steps_of(&rows.rel, &mut steps);
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for step in steps {
        if step.kind != RegisterKind::Information || !seen.insert(step.register) {
            continue;
        }
        let settings =
            read_register_settings_with_observation(src, step.register, step.kind, observation)?;
        if settings.slice_using == Some(false) {
            if let Some(obs) = observation {
                obs.terminal();
            }
            return Err(crate::ops::register::totals_off());
        }
    }
    Ok(())
}

#[doc(hidden)]
pub fn check_totals_use_observed(
    stmt: &query_ir::lower::StmtL,
    src: &dyn DataSource,
    text: &str,
    obs: &crate::observe::ObservationSession,
) -> Result<Option<query_ir::CompileError>, ExecError> {
    obs.begin_precheck();
    let result = check_totals_use_impl(stmt, src, text, Some(obs), None);
    match &result {
        Ok(Some(_)) => obs.terminal(),
        Err(_) => obs.finish(false),
        Ok(None) => {}
    }
    result
}

pub(crate) fn check_totals_use_for_execution(
    stmt: &query_ir::StmtL,
    src: &dyn DataSource,
    text: &str,
    observation: Option<&crate::observe::ObservationSession>,
    env: &crate::ExecEnv<'_>,
) -> Result<Option<query_ir::CompileError>, ExecError> {
    if let Some(obs) = observation {
        obs.begin_precheck();
    }
    let result = check_totals_use_impl(stmt, src, text, observation, Some(env));
    if let Some(obs) = observation {
        match &result {
            Ok(Some(_)) => obs.terminal(),
            Err(_) => obs.finish(false),
            Ok(None) => {}
        }
    }
    result
}
