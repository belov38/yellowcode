use std::collections::HashMap;

use crate::{
    bak_catalog::{TABLES_READ, UnitOwner},
    bak_logrec::{LogRecord, Payload},
    bak_logscan::{Context, Operation},
    bak_table::UnitKind,
};

pub const FIRST_USER_OBJECT: i32 = 100;
pub const DATA_FILE: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    TableRows,
    LargeValues,
    Catalog,
    Iam,
    Pfs,
    BootPage,
    FileHeader,
    NonclusteredIndex,
    OtherCatalog,
    OtherFileHeader,
    AllocationMap,
    ChangeMap,
    Gone,
    Later,
    Bookkeeping,
}

impl Class {
    pub fn is_read(self) -> bool {
        match self {
            Class::TableRows
            | Class::LargeValues
            | Class::Catalog
            | Class::Iam
            | Class::Pfs
            | Class::BootPage
            | Class::FileHeader => true,
            Class::NonclusteredIndex
            | Class::OtherCatalog
            | Class::OtherFileHeader
            | Class::AllocationMap
            | Class::ChangeMap
            | Class::Gone
            | Class::Later
            | Class::Bookkeeping => false,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Class::TableRows => "table rows",
            Class::LargeValues => "large values",
            Class::Catalog => "catalog",
            Class::Iam => "IAM",
            Class::Pfs => "PFS",
            Class::BootPage => "boot page",
            Class::FileHeader => "file header",
            Class::NonclusteredIndex => "nonclustered index",
            Class::OtherCatalog => "system table not read",
            Class::OtherFileHeader => "header of another file",
            Class::AllocationMap => "GAM/SGAM",
            Class::ChangeMap => "differential/minimally logged map",
            Class::Gone => "unit not in the database at the end",
            Class::Later => "unit left to the second reading",
            Class::Bookkeeping => "bookkeeping",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Refusal {
    OtherFile { file: u16 },
    Ddl,
    NotDecoded,
    UnknownUnit { unit: u64 },
    UnknownContext,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::OtherFile { .. } => "log_other_file",
            Refusal::Ddl => "log_ddl_in_window",
            Refusal::NotDecoded | Refusal::UnknownContext => "log_redo_unsupported",
            Refusal::UnknownUnit { .. } => "log_unit_unknown",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::OtherFile { file } => write!(f, "a record changes a page of data file {file}"),
            Refusal::Ddl => write!(f, "a record changes the schema of the database"),
            Refusal::NotDecoded => write!(f, "a record whose payload is not decoded"),
            Refusal::UnknownUnit { unit } => {
                write!(
                    f,
                    "a record changes allocation unit {unit}, which the catalog does not list"
                )
            }
            Refusal::UnknownContext => write!(f, "a page operation in a context that is not known"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Treatment {
    Redo(Class),
    Outside(Class),
    Refuse(Refusal),
}

#[derive(Debug, Clone, Default)]
pub struct Units {
    classes: HashMap<u64, Class>,
    others: Option<Class>,
}

fn system_unit(object: i32) -> u64 {
    const FIRST_WITH_INDEX: u64 = 9;
    let object = u64::from(object.unsigned_abs());
    if object < FIRST_WITH_INDEX {
        object << 16
    } else {
        (1 << 48) | (object << 16)
    }
}

impl Units {
    pub fn from_catalog(units: &[UnitOwner]) -> Units {
        let classes = units
            .iter()
            .map(|owner| {
                let identity = u64::from_le_bytes(owner.unit.identity().to_le_bytes());
                (identity, unit_class(owner))
            })
            .collect();
        Units {
            classes,
            others: None,
        }
    }

    pub fn catalog_only() -> Units {
        Units {
            classes: TABLES_READ
                .iter()
                .map(|object| (system_unit(*object), Class::Catalog))
                .collect(),
            others: Some(Class::Later),
        }
    }

    pub(crate) fn guessed(owners: &[UnitOwner]) -> Units {
        let mut units = Units::from_catalog(owners);
        units.classes.extend(Units::catalog_only().classes);
        units.others = Some(Class::TableRows);
        units
    }

    pub fn agrees_on_the_catalog(owners: &[UnitOwner]) -> bool {
        let mut found: Vec<u64> = owners
            .iter()
            .filter(|owner| unit_class(owner) == Class::Catalog)
            .map(|owner| u64::from_le_bytes(owner.unit.identity().to_le_bytes()))
            .collect();
        let mut expected: Vec<u64> = TABLES_READ.iter().map(|id| system_unit(*id)).collect();
        found.sort_unstable();
        expected.sort_unstable();
        found == expected
    }

    pub fn keys_of_the_catalog() -> crate::bak_redo::UnitKeys {
        crate::bak_catalog::keys_of_the_catalog()
            .into_iter()
            .map(|(object, columns)| (system_unit(object), columns.into()))
            .collect()
    }

    pub fn at_the_end(owners: &[UnitOwner], gone: impl IntoIterator<Item = u64>) -> Units {
        let mut units = Units::from_catalog(owners);
        for unit in gone {
            units.classes.entry(unit & !0xFFFF).or_insert(Class::Gone);
        }
        units
    }

    pub fn is_allocation_units(&self, unit: u64) -> bool {
        unit & !0xFFFF == system_unit(crate::bak_catalog::SYSALLOCUNITS)
    }

    pub(crate) fn is_rowsets(unit: u64) -> bool {
        unit & !0xFFFF == system_unit(crate::bak_catalog::SYSROWSETS)
    }

    pub fn class(&self, unit: u64) -> Option<Class> {
        self.classes.get(&(unit & !0xFFFF)).copied().or(self.others)
    }

    pub fn len(&self) -> usize {
        self.classes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }
}

fn unit_class(owner: &UnitOwner) -> Class {
    if owner.index > 1 {
        Class::NonclusteredIndex
    } else if TABLES_READ.contains(&owner.object) {
        Class::Catalog
    } else if owner.object < FIRST_USER_OBJECT {
        Class::OtherCatalog
    } else {
        match owner.unit.kind {
            UnitKind::InRow => Class::TableRows,
            UnitKind::Lob | UnitKind::RowOverflow => Class::LargeValues,
        }
    }
}

pub fn treatment(record: &LogRecord<'_>, units: &Units) -> Treatment {
    if matches!(record.payload, Payload::NotDecoded) {
        return Treatment::Refuse(match record.operation {
            Operation::HobtDdl => Refusal::Ddl,
            _ => Refusal::NotDecoded,
        });
    }
    if record.context == Context::SchemaVersion {
        return Treatment::Refuse(Refusal::Ddl);
    }
    let Some(page) = record.page else {
        return Treatment::Outside(Class::Bookkeeping);
    };
    if page.page.file != DATA_FILE {
        if record.context == Context::FileHeader && page.page.page == 0 {
            return Treatment::Outside(Class::OtherFileHeader);
        }
        return Treatment::Refuse(Refusal::OtherFile {
            file: page.page.file,
        });
    }
    let class = match record.context {
        Context::Pfs => Class::Pfs,
        Context::Gam | Context::Sgam => Class::AllocationMap,
        Context::DiffMap | Context::MlMap => Class::ChangeMap,
        Context::BootPage | Context::BootPageCkpt | Context::ObjectId => Class::BootPage,
        Context::FileHeader => Class::FileHeader,
        Context::Iam => match units.class(page.allocation_unit) {
            Some(class) if class.is_read() => Class::Iam,
            Some(class) => class,
            None => {
                return Treatment::Refuse(Refusal::UnknownUnit {
                    unit: page.allocation_unit,
                });
            }
        },
        Context::Null
        | Context::BulkOperationPage
        | Context::Heap
        | Context::Clustered
        | Context::IndexLeaf
        | Context::IndexInterior
        | Context::TextMix
        | Context::TextTree
        | Context::UnlinkedReorgPage
        | Context::RemoveVersionInfo
        | Context::MarkAsGhost => match units.class(page.allocation_unit) {
            Some(class) => class,
            None => {
                return Treatment::Refuse(Refusal::UnknownUnit {
                    unit: page.allocation_unit,
                });
            }
        },
        Context::SchemaVersion | Context::CtrAborted => {
            return Treatment::Refuse(Refusal::UnknownContext);
        }
    };
    if class.is_read() {
        Treatment::Redo(class)
    } else {
        Treatment::Outside(class)
    }
}
