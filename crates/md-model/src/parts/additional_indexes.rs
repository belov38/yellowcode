use brace::Guid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexField {
    Standard(i64),
    Field(Guid),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdditionalIndex {
    pub id: Guid,
    pub name: String,
    pub table: Guid,
    pub indexed: Vec<IndexField>,
    pub additional: Vec<IndexField>,
}
