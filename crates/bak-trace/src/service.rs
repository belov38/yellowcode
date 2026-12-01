use crate::redact::Redactor;

pub const MAX_SERVICE_BYTES: usize = 256;

const MAX_NAME: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceRecord {
    DtSchema,
    SchemaStorage,
    DbNames,
    DbSchema,
}

impl ServiceRecord {
    pub fn tag(self) -> &'static str {
        match self {
            ServiceRecord::DtSchema => "dbschema",
            ServiceRecord::SchemaStorage => "schemastorage",
            ServiceRecord::DbNames => "dbnames",
            ServiceRecord::DbSchema => "dbschema_1cd",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct ServiceBytes(String);

impl ServiceBytes {
    pub fn of(_record: ServiceRecord, bytes: &[u8]) -> ServiceBytes {
        let shown = bytes.get(..MAX_SERVICE_BYTES).unwrap_or(bytes);
        let mut hex = String::with_capacity(shown.len() * 2);
        for byte in shown {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
        }
        ServiceBytes(hex)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ServiceBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ServiceBytes({})", self.0)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct SchemaText(String);

impl SchemaText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SchemaText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SchemaText({:?})", self.0)
    }
}

fn is_platform_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    name.len() <= MAX_NAME
        && (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(crate) fn name(redactor: &Redactor, raw: &str) -> SchemaText {
    if is_platform_name(raw) {
        SchemaText(raw.to_owned())
    } else {
        SchemaText(format!("#{}", redactor.hash(raw).as_str()))
    }
}

pub(crate) fn path(redactor: &Redactor, raw: &str) -> SchemaText {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c == '(' {
            let inner = rest.get(1..).unwrap_or_default();
            let (name_raw, after) = match inner.find(')') {
                Some(end) => (
                    inner.get(..end).unwrap_or_default(),
                    inner.get(end + 1..).unwrap_or_default(),
                ),
                None => (inner, ""),
            };
            out.push('(');
            out.push_str(name(redactor, name_raw).as_str());
            out.push(')');
            rest = after;
            continue;
        }
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']') {
            out.push(c);
        } else {
            out.push('?');
        }
        rest = rest.get(c.len_utf8()..).unwrap_or_default();
    }
    SchemaText(out)
}
