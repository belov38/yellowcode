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
        Units { classes }
    }

    pub fn class(&self, unit: u64) -> Option<Class> {
        self.classes.get(&(unit & !0xFFFF)).copied()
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
            Operation::HobtDdl | Operation::InvalidateCache => Refusal::Ddl,
            _ => Refusal::NotDecoded,
        });
    }
    if matches!(record.context, Context::ObjectId | Context::SchemaVersion) {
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
        Context::BootPage | Context::BootPageCkpt => Class::BootPage,
        Context::FileHeader => Class::FileHeader,
        Context::Iam => match units.class(page.allocation_unit) {
            Some(Class::NonclusteredIndex) => Class::NonclusteredIndex,
            Some(_) => Class::Iam,
            None => {
                return Treatment::Refuse(Refusal::UnknownUnit {
                    unit: page.allocation_unit,
                });
            }
        },
        Context::Null
        | Context::Heap
        | Context::Clustered
        | Context::IndexLeaf
        | Context::IndexInterior
        | Context::TextMix
        | Context::TextTree
        | Context::MarkAsGhost => match units.class(page.allocation_unit) {
            Some(class) => class,
            None => {
                return Treatment::Refuse(Refusal::UnknownUnit {
                    unit: page.allocation_unit,
                });
            }
        },
        Context::ObjectId
        | Context::SchemaVersion
        | Context::UnlinkedReorgPage
        | Context::BulkOperationPage => return Treatment::Refuse(Refusal::UnknownContext),
    };
    if class == Class::Catalog
        && matches!(
            record.operation,
            Operation::InsertRows | Operation::DeleteRows
        )
    {
        return Treatment::Refuse(Refusal::Ddl);
    }
    if class.is_read() {
        Treatment::Redo(class)
    } else {
        Treatment::Outside(class)
    }
}
