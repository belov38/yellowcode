use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    Brace(brace::Error),
    Section { name: &'static str, what: String },
}

impl ImageError {
    pub fn kind(&self) -> String {
        "image parse".to_owned()
    }
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageError::Brace(e) => write!(f, "image text: {e}"),
            ImageError::Section { name, what } => write!(f, "image section {name}: {what}"),
        }
    }
}

impl std::error::Error for ImageError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ImageError::Brace(e) => Some(e),
            ImageError::Section { .. } => None,
        }
    }
}

impl From<brace::Error> for ImageError {
    fn from(e: brace::Error) -> Self {
        ImageError::Brace(e)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListingError {
    UnknownOp {
        code: u16,
        addr: usize,
    },
    BadTarget {
        addr: usize,
        target: i64,
    },
    BadEntry {
        entry: usize,
    },
    BadProcStart {
        name: String,
        start: usize,
    },
    BadLabel {
        name: String,
        addr: usize,
    },
    BadIndex {
        addr: usize,
        kind: crate::ArgKind,
        index: i64,
    },
}

impl ListingError {
    pub fn kind(&self) -> String {
        match self {
            ListingError::UnknownOp { code, .. } => format!("unknown op {code}"),
            ListingError::BadTarget { .. } => "jump target out of Cmd".to_owned(),
            ListingError::BadEntry { .. } => "entry out of Cmd".to_owned(),
            ListingError::BadProcStart { .. } => "procedure start out of Cmd".to_owned(),
            ListingError::BadLabel { .. } => "label out of Cmd".to_owned(),
            ListingError::BadIndex { kind, .. } => format!("bad {kind:?} index"),
        }
    }
}

impl fmt::Display for ListingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ListingError::UnknownOp { code, addr } => {
                write!(f, "unknown operation code {code} at {addr}")
            }
            ListingError::BadTarget { addr, target } => {
                write!(f, "jump target {target} at {addr} is out of Cmd")
            }
            ListingError::BadEntry { entry } => write!(f, "module entry {entry} is out of Cmd"),
            ListingError::BadProcStart { name, start } => {
                write!(f, "start {start} of {name} is out of Cmd")
            }
            ListingError::BadLabel { name, addr } => {
                write!(f, "label {name} at {addr} is out of Cmd")
            }
            ListingError::BadIndex { addr, kind, index } => {
                write!(f, "{kind:?} index {index} at {addr} does not exist")
            }
        }
    }
}

impl std::error::Error for ListingError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RestoreError {
    Listing(ListingError),
    ControlFlow { addr: usize, op: &'static str },
    Stack { addr: usize, what: &'static str },
    Unrepresentable { addr: usize, what: &'static str },
    Unsupported { what: &'static str },
    Relower { addr: usize },
    Placement { addr: usize },
    ConstOrder { addr: usize },
}

impl RestoreError {
    pub fn kind(&self) -> String {
        match self {
            RestoreError::Listing(e) => e.kind(),
            RestoreError::ControlFlow { op, .. } => format!("control flow: {op}"),
            RestoreError::Stack { what, .. } => format!("stack: {what}"),
            RestoreError::Unrepresentable { what, .. } => format!("unrepresentable: {what}"),
            RestoreError::Unsupported { what } => format!("unsupported: {what}"),
            RestoreError::Relower { .. } => "relower mismatch".to_owned(),
            RestoreError::Placement { .. } => "line placement".to_owned(),
            RestoreError::ConstOrder { .. } => "constant order".to_owned(),
        }
    }
}

impl fmt::Display for RestoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RestoreError::Listing(e) => write!(f, "{e}"),
            RestoreError::ControlFlow { addr, op } => {
                write!(
                    f,
                    "control flow instruction {op} at {addr} fits no statement"
                )
            }
            RestoreError::Stack { addr, what } => write!(f, "stack at {addr}: {what}"),
            RestoreError::Unrepresentable { addr, what } => {
                write!(f, "no BSL text gives {what} (at {addr})")
            }
            RestoreError::Unsupported { what } => write!(f, "not supported yet: {what}"),
            RestoreError::Relower { addr } => {
                write!(f, "the statements do not lower back to the image at {addr}")
            }
            RestoreError::Placement { addr } => {
                write!(
                    f,
                    "no text puts the token of the line instruction at {addr} on its line"
                )
            }
            RestoreError::ConstOrder { addr } => {
                write!(
                    f,
                    "the constants of the text come in another order than Const (at {addr})"
                )
            }
        }
    }
}

impl std::error::Error for RestoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            RestoreError::Listing(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ListingError> for RestoreError {
    fn from(e: ListingError) -> Self {
        RestoreError::Listing(e)
    }
}
