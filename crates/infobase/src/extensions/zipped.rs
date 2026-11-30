use super::{Error, Result};
use brace::binary::BinNode;
pub use config_rows::extensions::ZippedInfo;
use config_rows::extensions::{self, ExtensionsError};
use memory_budget::{BudgetError, Category, MemoryBudget};

pub(super) const ZIPPED_BYTES: usize = extensions::ZIPPED_BYTES;

fn error(e: ExtensionsError) -> Error {
    match e {
        ExtensionsError::TooLong => Error::Limit("extension generation value"),
        ExtensionsError::Malformed | ExtensionsError::Unsupported("generation") => {
            Error::Invalid("malformed generation stream")
        }
        ExtensionsError::Unsupported(what) => Error::Unsupported(match what {
            "layout" => "extension zipped information layout",
            "generation locator" => "extension generation locator",
            "version" => "extension generation version",
            "block" => "extension zipped block",
            "version text" => "extension version",
            "security profile" => "extension security profile",
            "synonym" => "extension synonym",
            "unsafe action warnings" => "extension unsafe action warnings",
            "safe mode" => "extension safe mode",
            "activity" => "extension activity",
            "main roles" => "extension main roles",
            other => other,
        }),
    }
}

fn scratch(budget: &MemoryBudget) -> Result<memory_budget::Reservation> {
    Ok(budget
        .try_reserve(Category::ReaderWorking, 512 << 10)
        .map_err(BudgetError::from)?)
}

pub(super) fn read_list(bytes: &[u8], budget: &MemoryBudget) -> Result<Vec<BinNode>> {
    if bytes.len() > ZIPPED_BYTES {
        return Err(Error::Limit("extension generation value"));
    }
    let _scratch = scratch(budget)?;
    extensions::zipped_list(bytes).map_err(error)
}

pub fn zipped_info(bytes: &[u8], budget: &MemoryBudget) -> Result<ZippedInfo> {
    if bytes.len() > ZIPPED_BYTES {
        return Err(Error::Limit("extension generation value"));
    }
    let _scratch = scratch(budget)?;
    extensions::zipped_info(bytes).map_err(error)
}
