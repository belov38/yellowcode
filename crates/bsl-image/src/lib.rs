#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]
#![forbid(unsafe_code)]

mod error;
mod image;
mod listing;
mod ops;
mod restore;
mod scsu;

pub use error::{ImageError, ListingError, RestoreError};
pub use image::{
    Annotation, Const, Instr, Label, ModuleImage, ParamImage, ProcImage, VarDecl, parse_image,
};
pub use listing::print_listing;
pub use ops::{ArgKind, OpInfo, StackEffect, all_ops, op_info};
pub use restore::{ProcStats, restore, restore_proc, restore_proc_with_stats, restore_with_stats};
