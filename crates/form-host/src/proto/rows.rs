use appobj::Application;
use brace::binary::{Atom, BinNode, Writer, encode_all};
use bsl_vm::{Arg, Execution, Value};
use md_model::{ChildTag, Configuration, MdKind, MdObject, Value as MdValue};

use super::dlist::{ListField, MainTable, base64_lines, generated, num_prop, text_prop};
use super::query::QueryError;
use super::xml::{end, escape, leaf, open};

const FIRST_PORTION: usize = 45;

const CODE_REF: i128 = b'#' as i128;
const CODE_BOOL: i128 = b'B' as i128;
const CODE_STR: i128 = b'S' as i128;
const CODE_NUM: i128 = b'N' as i128;
const CODE_DATE: i128 = b'D' as i128;
const CODE_TYPE: i128 = b'T' as i128;
const CODE_UNDEF: i128 = b'U' as i128;

const CLSID_ROW_GROUP: &str = "7c2a069c-8bdf-4e87-8ec0-1747f7f100f8";
const CLSID_GROUP_KEY: &str = "49f4f5fc-ca35-491c-9cf4-5817491409fa";

const PICTURES_CATALOG: &str = include_str!("picmnf/catalog_folders_items.xml");
const PICTURES_CATALOG_ITEMS: &str = include_str!("picmnf/catalog_items.xml");
const PICTURE_CATALOG_ITEM_MARKED: &str = include_str!("picmnf/catalog_item_marked.xml");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PictureKind {
    Folder,
    MarkedItem,
    Item,
}
const PICTURES_GROUPED: &str = include_str!("picmnf/grouped_folder_items.xml");
const PICTURES_DOCUMENT: &str = include_str!("picmnf/document_posted.xml");
const PICTURE_DOCUMENT_UNPOSTED: &str = include_str!("picmnf/document_unposted.xml");
const PICTURE_DOCUMENT_MARKED_UNPOSTED: &str = include_str!("picmnf/document_marked_unposted.xml");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DocPicture {
    Posted,
    Unposted,
    MarkedUnposted,
}

impl DocPicture {
    fn of(row: &[(String, Value)]) -> Result<DocPicture, QueryError> {
        let posted = col(row, "Проведен").is_some_and(|v| matches!(v, Value::Bool(true)));
        let marked = col(row, "ПометкаУдаления").is_some_and(|v| matches!(v, Value::Bool(true)));
        Ok(match (posted, marked) {
            (true, false) => DocPicture::Posted,
            (false, false) => DocPicture::Unposted,
            (false, true) => DocPicture::MarkedUnposted,
            (true, true) => {
                return Err(unobserved(
                    "the picture of a posted document marked for deletion",
                ));
            }
        })
    }

    fn manifest(self) -> &'static str {
        match self {
            DocPicture::Posted => PICTURES_DOCUMENT,
            DocPicture::Unposted => PICTURE_DOCUMENT_UNPOSTED,
            DocPicture::MarkedUnposted => PICTURE_DOCUMENT_MARKED_UNPOSTED,
        }
    }
}
const PICTURES_INFO_REGISTER: &str = include_str!("picmnf/information_register.xml");
const PICTURES_ACCUMULATION_REGISTER: &str = include_str!("picmnf/accumulation_register.xml");

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(what.into())
}

fn atom(a: Atom) -> BinNode {
    BinNode::Atom(a)
}

fn int(v: i128) -> BinNode {
    atom(Atom::int(v))
}

fn text(v: &str) -> BinNode {
    atom(Atom::str(v))
}

fn guid(v: &str) -> Result<BinNode, QueryError> {
    let g = brace::Guid::parse(v).ok_or_else(|| unobserved(format!("a uuid of a row: {v}")))?;
    Ok(atom(Atom::guid(g)))
}

#[derive(Debug, Clone)]
enum Cell {
    Ref {
        clsid: String,
    },
    AnyRef {
        clsids: Vec<String>,
    },
    Bool,
    Str,
    Num,
    Date,
    Picture,
    DocType {
        clsids: Vec<String>,
    },
    InfoKey {
        clsid: String,
        dims: Vec<String>,
    },
    AccumKey {
        clsid: String,
        recorders: Vec<String>,
    },
    Appearance {
        column: String,
    },
}

#[derive(Debug, Clone)]
struct RowField {
    id: u32,
    en: String,
    ru: String,
    pattern: Vec<BinNode>,
    service: bool,
    column: Option<String>,
    cell: Cell,
}

struct Shape {
    fields: Vec<RowField>,
    tables: Vec<(String, i128)>,
    part_attrs: Vec<(&'static str, String)>,
    key_column: Option<String>,
    hierarchical: bool,
    catalog: bool,
    select: Vec<(String, String)>,
    from: String,
    order: String,
    from_end: bool,
    picture: bool,
    pictures: &'static str,
    normalize_keys: bool,
    main_field: String,
    manual: bool,
    own_columns: Vec<String>,
    appearance: Vec<super::dlist::CellAppearance>,
    cas: std::cell::RefCell<Vec<usize>>,
    doc_pictures: std::cell::RefCell<Vec<DocPicture>>,
}

fn pattern_of_type(
    cfg: &Configuration,
    td: &md_model::TypeDescription,
) -> Result<Vec<BinNode>, QueryError> {
    let mut out = Vec::new();
    for t in &td.types {
        let name = t.name.to_string();
        let p = match name.as_str() {
            "xs:boolean" => vec![int(CODE_BOOL)],
            "xs:string" => {
                let q = td
                    .string
                    .ok_or_else(|| unobserved("a string field without qualifiers"))?;
                if q.fixed {
                    return Err(unobserved("a string field of fixed length in a list"));
                }
                if q.length == 0 {
                    vec![int(CODE_STR)]
                } else {
                    vec![int(CODE_STR), int(i128::from(q.length)), int(1)]
                }
            }
            "xs:decimal" => {
                let q = td
                    .number
                    .ok_or_else(|| unobserved("a number field without qualifiers"))?;
                vec![
                    int(CODE_NUM),
                    int(i128::from(q.digits)),
                    int(i128::from(q.fraction)),
                    int(i128::from(q.nonnegative)),
                ]
            }
            "xs:dateTime" => match td.date {
                Some(md_model::DateFractions::DateTime) | None => vec![int(CODE_DATE)],
                Some(md_model::DateFractions::Date) => vec![int(CODE_DATE), int(CODE_DATE)],
                Some(md_model::DateFractions::Time) => {
                    return Err(unobserved("a time field in a list"));
                }
            },
            n if n.starts_with("cfg:") => {
                let clsid = ref_clsid(cfg, &n[4..])
                    .ok_or_else(|| unobserved(format!("the type {n} of a field of a list")))?;
                vec![int(CODE_REF), guid(&clsid)?]
            }
            n => return Err(unobserved(format!("the type {n} of a field of a list"))),
        };
        out.push(BinNode::List(p));
    }
    if out.len() != 1 {
        return Err(unobserved("a field of a composite type in a list"));
    }
    Ok(out)
}

fn ref_clsid(cfg: &Configuration, type_name: &str) -> Option<String> {
    let (kind, name) = type_name.split_once('.')?;
    let (mk, cat) = match kind {
        "CatalogRef" => (MdKind::Catalog, "Ref"),
        "DocumentRef" => (MdKind::Document, "Ref"),
        "EnumRef" => (MdKind::Enum, "Ref"),
        _ => return None,
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == mk && o.name == name)?;
    generated(o, cat)
}

fn cell_of_type(cfg: &Configuration, td: &md_model::TypeDescription) -> Result<Cell, QueryError> {
    let n = td
        .types
        .first()
        .map(|t| t.name.to_string())
        .unwrap_or_default();
    Ok(match n.as_str() {
        "xs:boolean" => Cell::Bool,
        "xs:string" => Cell::Str,
        "xs:decimal" => Cell::Num,
        "xs:dateTime" => Cell::Date,
        n if n.starts_with("cfg:") => Cell::Ref {
            clsid: ref_clsid(cfg, &n[4..]).ok_or_else(|| unobserved(format!("the type {n}")))?,
        },
        n => return Err(unobserved(format!("the type {n} of a field of a list"))),
    })
}

fn child_type<'a>(o: &'a MdObject, name: &str) -> Option<&'a md_model::TypeDescription> {
    let c = o.children.iter().find(|c| {
        matches!(
            c.tag,
            ChildTag::Attribute | ChildTag::Dimension | ChildTag::Resource
        ) && c.name == name
    })?;
    match c.props.iter().find(|p| p.name == "Type").map(|p| &p.value) {
        Some(MdValue::Type(t)) => Some(t),
        _ => None,
    }
}

fn string_pattern(len: u32) -> Vec<BinNode> {
    vec![BinNode::List(vec![
        int(CODE_STR),
        int(i128::from(len)),
        int(1),
    ])]
}

fn simple(code: i128) -> Vec<BinNode> {
    vec![BinNode::List(vec![int(code)])]
}

fn ref_pattern(clsid: &str) -> Result<Vec<BinNode>, QueryError> {
    Ok(vec![BinNode::List(vec![int(CODE_REF), guid(clsid)?])])
}

fn own_field(cfg: &Configuration, o: &MdObject, f: &ListField) -> Result<RowField, QueryError> {
    let owned_td;
    let td = if o.kind == MdKind::DocumentJournal {
        owned_td = super::dlist::journal_column_type(cfg, o, &f.ru)
            .ok_or_else(|| unobserved(format!("the type of the journal column {}", f.ru)))?;
        &owned_td
    } else {
        child_type(o, &f.ru).ok_or_else(|| unobserved(format!("the type of the field {}", f.ru)))?
    };
    Ok(RowField {
        id: f.id,
        en: f.ru.clone(),
        ru: f.ru.clone(),
        pattern: pattern_of_type(cfg, td)?,
        service: false,
        column: Some(f.ru.clone()),
        cell: cell_of_type(cfg, td)?,
    })
}

fn service(
    en: &str,
    ru: &str,
    pattern: Vec<BinNode>,
    column: Option<&str>,
    cell: Cell,
) -> RowField {
    RowField {
        id: 0,
        en: en.into(),
        ru: ru.into(),
        pattern,
        service: true,
        column: column.map(str::to_string),
        cell,
    }
}

fn shown(en: &str, ru: &str, f: &ListField, pattern: Vec<BinNode>, cell: Cell) -> RowField {
    RowField {
        id: f.id,
        en: en.into(),
        ru: ru.into(),
        pattern,
        service: false,
        column: Some(ru.to_string()),
        cell,
    }
}

pub(crate) fn first_row_picture(folders: bool) -> String {
    let all = if folders {
        PICTURES_CATALOG
    } else {
        PICTURES_CATALOG_ITEMS
    };
    let Some(a) = all.find("<manifest>") else {
        return String::new();
    };
    let Some(b) = all[a..].find("</manifest>") else {
        return String::new();
    };
    all[a + "<manifest>".len()..a + b].to_string()
}

pub(crate) fn has_row_picture(form_text: &str, list: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(form_text) else {
        return false;
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "Table")
        .filter(|n| {
            n.children()
                .any(|c| c.tag_name().name() == "DataPath" && c.text().map(str::trim) == Some(list))
        })
        .any(|n| {
            n.children().any(|c| {
                c.tag_name().name() == "RowPictureDataPath"
                    && c.text().map(str::trim).is_some_and(|t| {
                        t.ends_with(".DefaultPicture") || t.ends_with(".СтандартнаяКартинка")
                    })
            })
        })
}

fn shape(
    cfg: &Configuration,
    t: &MainTable,
    all_used: &[ListField],
    hidden: &[u32],
    picture: bool,
    appearance: &[super::dlist::CellAppearance],
) -> Result<Shape, QueryError> {
    let shown_used: Vec<ListField> = all_used
        .iter()
        .filter(|f| !hidden.contains(&f.id))
        .cloned()
        .collect();
    let used: &[ListField] = &shown_used;
    let o = t.object;
    let key_clsid = t.key_type.clone();
    let mut fields: Vec<RowField> = Vec::new();
    let is_used = |en: &str| used.iter().find(|f| f.en == Some(en));
    let rest = |fields: &mut Vec<RowField>, skip: &[&str]| -> Result<(), QueryError> {
        for f in used {
            if f.en.is_some_and(|e| skip.contains(&e) || e == "Ref") {
                continue;
            }
            if f.en.is_some() {
                return Err(unobserved(format!(
                    "the rows of a list showing the field {}",
                    f.ru
                )));
            }
            fields.push(own_field(cfg, o, f)?);
        }
        Ok(())
    };
    let pic = || {
        service(
            "StandardRowPicture",
            "СтандартнаяКартинкаСтроки",
            simple(CODE_NUM),
            None,
            Cell::Picture,
        )
    };
    let (part_attrs, key_column, catalog, from_end, pictures, normalize, main_field, order);
    let owners: Vec<String> = match o.prop("Owners") {
        Some(MdValue::RefList(l)) if o.kind == MdKind::Catalog => l
            .iter()
            .map(|r| {
                let name = r.name.replacen("Catalog.", "CatalogRef.", 1);
                ref_clsid(cfg, &name)
                    .ok_or_else(|| unobserved(format!("the owner {} of a catalog", r.name)))
            })
            .collect::<Result<_, _>>()?,
        _ => Vec::new(),
    };
    if !owners.is_empty() && t.hierarchical {
        return Err(unobserved(
            "the rows of a list of a hierarchical catalog with owners",
        ));
    }
    if matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCharacteristicTypes) {
        fields.push(service(
            "Ref",
            "Ссылка",
            ref_pattern(&key_clsid)?,
            Some("Ссылка"),
            Cell::Ref {
                clsid: key_clsid.clone(),
            },
        ));
        fields.push(service(
            "DeletionMark",
            "ПометкаУдаления",
            simple(CODE_BOOL),
            Some("ПометкаУдаления"),
            Cell::Bool,
        ));
        if !owners.is_empty() {
            fields.push(service(
                "Owner",
                "Владелец",
                owners
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?,
                Some("Владелец"),
                Cell::AnyRef {
                    clsids: owners.clone(),
                },
            ));
        }
    }
    match o.kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes if !t.hierarchical => {
            if let Some(f) = is_used("Description") {
                fields.push(shown(
                    "Description",
                    "Наименование",
                    f,
                    string_pattern(num_prop(o, "DescriptionLength")),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("Code") {
                if o.kind == MdKind::Catalog && text_prop(o, "CodeType") != Some("String") {
                    return Err(unobserved("a numeric code in a list"));
                }
                fields.push(shown(
                    "Code",
                    "Код",
                    f,
                    string_pattern(num_prop(o, "CodeLength")),
                    Cell::Str,
                ));
            }
            let skip: &[&str] = if owners.is_empty() {
                &["Description", "Code"]
            } else {
                &["Description", "Code", "Owner"]
            };
            rest(&mut fields, skip)?;
            main_field = t.order.to_string();
            let mut a = vec![("key", "Ссылка".to_string())];
            if !owners.is_empty() {
                a.push(("owner", "Владелец".to_string()));
            }
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = true;
            from_end = false;
            pictures = PICTURES_CATALOG_ITEMS;
            normalize = false;
            order = format!("Т.{}, Т.Ссылка", t.order);
        }
        MdKind::Catalog => {
            fields.push(service(
                "Parent",
                "Родитель",
                ref_pattern(&key_clsid)?,
                Some("Родитель"),
                Cell::Ref {
                    clsid: key_clsid.clone(),
                },
            ));
            fields.push(service(
                "IsFolder",
                "ЭтоГруппа",
                simple(CODE_BOOL),
                Some("ЭтоГруппа"),
                Cell::Bool,
            ));
            if let Some(f) = is_used("Description") {
                fields.push(shown(
                    "Description",
                    "Наименование",
                    f,
                    string_pattern(num_prop(o, "DescriptionLength")),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("Code") {
                if text_prop(o, "CodeType") != Some("String") {
                    return Err(unobserved("a numeric code in a list"));
                }
                fields.push(shown(
                    "Code",
                    "Код",
                    f,
                    string_pattern(num_prop(o, "CodeLength")),
                    Cell::Str,
                ));
            }
            rest(&mut fields, &["Description", "Code"])?;
            main_field = t.order.to_string();
            let mut a = vec![
                ("key", "Ссылка".to_string()),
                ("folder", "ЭтоГруппа".to_string()),
                ("parent", "Родитель".to_string()),
            ];
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = true;
            from_end = false;
            pictures = PICTURES_CATALOG;
            normalize = false;
            order = format!("Т.ЭтоГруппа УБЫВ, Т.{}, Т.Ссылка", t.order);
        }
        MdKind::Document => {
            let Some(date) = is_used("Date") else {
                return Err(unobserved(
                    "the rows of a list of documents that does not show Дата",
                ));
            };
            fields.push(service(
                "Ref",
                "Ссылка",
                ref_pattern(&key_clsid)?,
                Some("Ссылка"),
                Cell::Ref {
                    clsid: key_clsid.clone(),
                },
            ));
            fields.push(service(
                "DeletionMark",
                "ПометкаУдаления",
                simple(CODE_BOOL),
                Some("ПометкаУдаления"),
                Cell::Bool,
            ));
            fields.push(shown("Date", "Дата", date, simple(CODE_DATE), Cell::Date));
            fields.push(service(
                "Posted",
                "Проведен",
                simple(CODE_BOOL),
                Some("Проведен"),
                Cell::Bool,
            ));
            if let Some(f) = is_used("Number") {
                if text_prop(o, "NumberType") != Some("String") {
                    return Err(unobserved("a numeric number in a list"));
                }
                fields.push(shown(
                    "Number",
                    "Номер",
                    f,
                    string_pattern(num_prop(o, "NumberLength")),
                    Cell::Str,
                ));
            }
            rest(&mut fields, &["Date", "Number"])?;
            main_field = if num_prop(o, "NumberLength") > 0 {
                "Номер"
            } else {
                "Дата"
            }
            .to_string();
            let mut a = vec![
                ("key", "Ссылка".to_string()),
                ("period", "Дата".to_string()),
                ("posted", "Проведен".to_string()),
            ];
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = false;
            from_end = true;
            pictures = PICTURES_DOCUMENT;
            normalize = false;
            order = "Т.Дата, Т.Ссылка".to_string();
        }
        MdKind::DocumentJournal => {
            let docs = super::dlist::journal_documents(cfg, o);
            if docs.is_empty() {
                return Err(unobserved(
                    "a document journal with no registered documents",
                ));
            }
            let doc_clsids: Vec<String> = docs
                .iter()
                .map(|d| {
                    generated(d, "Ref")
                        .ok_or_else(|| unobserved(format!("the ref type of document {}", d.name)))
                })
                .collect::<Result<_, _>>()?;
            let Some(date) = is_used("Date") else {
                return Err(unobserved(
                    "the rows of a document journal that does not show Дата",
                ));
            };
            fields.push(service(
                "Ref",
                "Ссылка",
                doc_clsids
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?,
                Some("Ссылка"),
                Cell::AnyRef {
                    clsids: doc_clsids.clone(),
                },
            ));
            fields.push(service(
                "DeletionMark",
                "ПометкаУдаления",
                simple(CODE_BOOL),
                Some("ПометкаУдаления"),
                Cell::Bool,
            ));
            fields.push(shown("Date", "Дата", date, simple(CODE_DATE), Cell::Date));
            fields.push(service(
                "Posted",
                "Проведен",
                simple(CODE_BOOL),
                Some("Проведен"),
                Cell::Bool,
            ));
            let max_num_len = docs
                .iter()
                .map(|d| num_prop(d, "NumberLength"))
                .max()
                .unwrap_or(0);
            if let Some(f) = is_used("Number") {
                if docs
                    .iter()
                    .any(|d| text_prop(d, "NumberType") != Some("String"))
                {
                    return Err(unobserved("a numeric number in a document journal"));
                }
                fields.push(shown(
                    "Number",
                    "Номер",
                    f,
                    string_pattern(max_num_len),
                    Cell::Str,
                ));
            }
            if let Some(f) = is_used("Type") {
                fields.push(RowField {
                    id: f.id,
                    en: "Type".into(),
                    ru: "Тип".into(),
                    pattern: simple(CODE_TYPE),
                    service: false,
                    column: None,
                    cell: Cell::DocType { clsids: doc_clsids },
                });
            }
            rest(&mut fields, &["Date", "Number", "Type"])?;
            main_field = if max_num_len > 0 {
                "Номер"
            } else {
                "Дата"
            }
            .to_string();
            let mut a = vec![
                ("key", "Ссылка".to_string()),
                ("period", "Дата".to_string()),
                ("posted", "Проведен".to_string()),
                ("owner", "Ссылка".to_string()),
            ];
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("marked", "ПометкаУдаления".to_string()));
            part_attrs = a;
            key_column = Some("Ссылка".to_string());
            catalog = false;
            from_end = true;
            pictures = PICTURES_DOCUMENT;
            normalize = false;
            order = "Т.Дата, Т.Ссылка".to_string();
        }
        MdKind::InformationRegister => {
            let key = generated(o, "RecordKey")
                .ok_or_else(|| unobserved("the record key type of a register"))?;
            let dims: Vec<String> = o
                .children
                .iter()
                .filter(|c| c.tag == ChildTag::Dimension)
                .map(|c| c.name.clone())
                .collect();
            let date_only =
                text_prop(o, "InformationRegisterPeriodicity").is_some_and(|p| p != "Second");
            let key_name = "СтрокаДинамическогоСписка.ГруппировкаСтроки";
            fields.push(service(
                key_name,
                key_name,
                ref_pattern(&key)?,
                None,
                Cell::InfoKey {
                    clsid: key,
                    dims: dims.clone(),
                },
            ));
            let pp = if date_only {
                vec![BinNode::List(vec![int(CODE_DATE), int(CODE_DATE)])]
            } else {
                simple(CODE_DATE)
            };
            if t.slice_last {
                fields.push(service("Period", "Период", pp, Some("Период"), Cell::Date));
            } else {
                let Some(period) = is_used("Period") else {
                    return Err(unobserved(
                        "the rows of a list of a register that does not show Период",
                    ));
                };
                fields.push(shown("Period", "Период", period, pp, Cell::Date));
            }
            rest(&mut fields, &["Period"])?;
            for d in &dims {
                if !fields
                    .iter()
                    .any(|f| f.column.as_deref() == Some(d.as_str()))
                {
                    return Err(unobserved(
                        "the rows of a list of a register that does not show each dimension",
                    ));
                }
            }
            main_field = if t.slice_last {
                String::new()
            } else {
                "Период".to_string()
            };
            let mut a = vec![
                ("key", key_name.to_string()),
                ("period", "Период".to_string()),
            ];
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            part_attrs = a;
            key_column = None;
            catalog = false;
            pictures = PICTURES_INFO_REGISTER;
            if t.slice_last {
                let [dim] = dims.as_slice() else {
                    return Err(unobserved(
                        "the rows of a list of the last records of a register of several dimensions",
                    ));
                };
                let by_ref = o
                    .children
                    .iter()
                    .find(|c| c.tag == ChildTag::Dimension && c.name == *dim)
                    .and_then(|c| c.type_desc())
                    .is_some_and(|td| {
                        td.types.len() == 1
                            && td.types[0].name.to_string().starts_with("cfg:CatalogRef.")
                    });
                if !by_ref {
                    return Err(unobserved(
                        "the rows of a list of the last records of a register whose dimension is not a reference \
                         to a catalog",
                    ));
                }
                from_end = false;
                normalize = false;
                order = format!("Т.{dim} АВТОУПОРЯДОЧИВАНИЕ");
            } else {
                from_end = true;
                normalize = true;
                let mut o = vec!["Т.Период".to_string()];
                o.extend(dims.iter().map(|d| format!("Т.{d}")));
                order = o.join(", ");
            }
        }
        MdKind::AccumulationRegister => {
            let key = generated(o, "RecordKey")
                .ok_or_else(|| unobserved("the record key type of a register"))?;
            let mut recorders: Vec<String> = cfg
                .objects
                .iter()
                .filter(|d| d.kind == MdKind::Document)
                .filter(|d| match d.prop("RegisterRecords") {
                    Some(MdValue::RefList(l)) => l.iter().any(|r| {
                        r.id == Some(o.id) || r.name == format!("AccumulationRegister.{}", o.name)
                    }),
                    _ => false,
                })
                .filter_map(|d| generated(d, "Ref"))
                .collect();
            recorders.sort();
            if recorders.is_empty() {
                return Err(unobserved("an accumulation register without recorders"));
            }
            let key_name = "СтрокаДинамическогоСписка.ГруппировкаСтроки";
            fields.push(service(
                key_name,
                key_name,
                ref_pattern(&key)?,
                None,
                Cell::AccumKey {
                    clsid: key,
                    recorders: recorders.clone(),
                },
            ));
            let (Some(period), Some(recorder), Some(line)) = (
                is_used("Period"),
                is_used("Recorder"),
                is_used("LineNumber"),
            ) else {
                return Err(unobserved(
                    "the rows of a list of an accumulation register that does not show Период, Регистратор and \
                     НомерСтроки",
                ));
            };
            fields.push(shown(
                "Period",
                "Период",
                period,
                simple(CODE_DATE),
                Cell::Date,
            ));
            fields.push(shown(
                "Recorder",
                "Регистратор",
                recorder,
                recorders
                    .iter()
                    .map(|c| Ok(BinNode::List(vec![int(CODE_REF), guid(c)?])))
                    .collect::<Result<_, QueryError>>()?,
                Cell::AnyRef {
                    clsids: recorders.clone(),
                },
            ));
            fields.push(shown(
                "LineNumber",
                "НомерСтроки",
                line,
                vec![BinNode::List(vec![int(CODE_NUM), int(9), int(0), int(1)])],
                Cell::Num,
            ));
            rest(&mut fields, &["Period", "Recorder", "LineNumber"])?;
            main_field = "Регистратор".to_string();
            let mut a = vec![
                ("key", key_name.to_string()),
                ("period", "Период".to_string()),
                ("owner", "Регистратор".to_string()),
            ];
            if picture {
                a.push(("image", "StandardRowPicture".to_string()));
            }
            a.push(("registrator", "Регистратор".to_string()));
            part_attrs = a;
            key_column = None;
            catalog = false;
            from_end = true;
            pictures = PICTURES_ACCUMULATION_REGISTER;
            normalize = true;
            order = "Т.Период, Т.Регистратор, Т.НомерСтроки".to_string();
        }
        _ => return Err(unobserved("the rows of a list of this kind")),
    }
    let appearance: Vec<super::dlist::CellAppearance> = if o.kind == MdKind::Document
        && appearance.iter().all(|a| {
            fields
                .iter()
                .any(|f| f.column.as_deref() == Some(a.left.as_str()))
        }) {
        appearance.to_vec()
    } else {
        Vec::new()
    };
    if !appearance.is_empty() {
        let mut with = Vec::new();
        for f in fields.drain(..) {
            let cell = (!f.service).then(|| f.column.clone()).flatten();
            let (en, ru) = (f.en.clone(), f.ru.clone());
            with.push(f);
            if let Some(column) = cell {
                with.push(service(
                    &format!("{en}CellAppearance"),
                    &format!("{ru}ОформлениеЯчейки"),
                    simple(CODE_NUM),
                    None,
                    Cell::Appearance { column },
                ));
            }
        }
        fields = with;
    }
    if picture {
        fields.push(pic());
    }
    if let Some(r) = is_used("Ref")
        && let Some(f) = fields.iter_mut().find(|f| f.en == "Ref" && f.service)
    {
        f.service = false;
        f.id = r.id;
    }
    let first = all_used
        .iter()
        .map(|f| f.id)
        .filter(|id| *id != super::dlist::REF_FIELD)
        .max()
        .unwrap_or(0)
        + 1;
    for (id, f) in (first..).zip(fields.iter_mut().filter(|f| f.service)) {
        f.id = id;
    }
    let mut select: Vec<(String, String)> = Vec::new();
    for f in &fields {
        if let Some(c) = &f.column
            && !select.iter().any(|(_, a)| a == c)
        {
            select.push((format!("Т.{c}"), c.clone()));
        }
    }
    if o.kind == MdKind::AccumulationRegister && picture {
        select.push((
            "ВЫБОР КОГДА Т.ВидДвижения = ЗНАЧЕНИЕ(ВидДвиженияНакопления.Расход) ТОГДА ИСТИНА ИНАЧЕ ЛОЖЬ КОНЕЦ"
                .to_string(),
            "ВидДвиженияРасход".to_string(),
        ));
    }
    let kind_word = match o.kind {
        MdKind::Catalog => "Справочник",
        MdKind::ChartOfCharacteristicTypes => "ПланВидовХарактеристик",
        MdKind::Document => "Документ",
        MdKind::DocumentJournal => "ЖурналДокументов",
        MdKind::AccumulationRegister => "РегистрНакопления",
        _ => "РегистрСведений",
    };
    Ok(Shape {
        tables: Vec::new(),
        fields,
        part_attrs,
        key_column,
        hierarchical: t.hierarchical,
        catalog,
        select,
        from: if t.slice_last {
            format!("{kind_word}.{}.СрезПоследних()", o.name)
        } else {
            format!("{kind_word}.{}", o.name)
        },
        order,
        from_end,
        picture,
        pictures,
        normalize_keys: normalize,
        main_field,
        manual: false,
        own_columns: Vec::new(),
        appearance,
        cas: Default::default(),
        doc_pictures: Default::default(),
    })
}

pub(crate) struct Row {
    cells: Vec<(String, Value)>,
    key: Option<String>,
    parent: Option<String>,
}

fn read_all(ex: &mut Execution, cfg: &Configuration, s: &Shape) -> Result<Vec<Row>, QueryError> {
    let cols: Vec<String> = s
        .select
        .iter()
        .map(|(e, a)| format!("{e} КАК {a}"))
        .collect();
    let text = format!(
        "ВЫБРАТЬ {} ИЗ {} КАК Т УПОРЯДОЧИТЬ ПО {}",
        cols.join(", "),
        s.from,
        s.order
    );
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let q = ex
        .construct_by_name("Запрос", &mut [Arg::Val(Value::from(text.as_str()))])
        .map_err(code)?;
    let result = ex
        .call_method(&q, "Выполнить", &mut [], true)
        .map_err(code)?;
    read_result(ex, cfg, s, &result)
}

fn read_result(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    result: &Value,
) -> Result<Vec<Row>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let table = ex
        .call_method(result, "Выгрузить", &mut [], true)
        .map_err(code)?;
    let n = match ex
        .call_method(&table, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        let row = ex
            .call_method(
                &table,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let mut cells = Vec::new();
        for (_, a) in &s.select {
            let v = ex.get_member(&row, a).map_err(code)?;
            cells.push((a.clone(), v));
        }
        let key = match s.key_column.as_deref().and_then(|c| col(&cells, c)) {
            Some(k) => {
                let k = k.clone();
                Some(xml_text(ex, &k)?)
            }
            None => None,
        };
        let parent = match col(&cells, "Родитель").filter(|_| s.hierarchical) {
            Some(p) => {
                let p = p.clone();
                ref_uuid(ex, cfg, "", &p)?
            }
            None => None,
        };
        rows.push(Row { cells, key, parent });
    }
    Ok(rows)
}

fn col<'a>(row: &'a [(String, Value)], name: &str) -> Option<&'a Value> {
    row.iter().find(|(a, _)| a == name).map(|(_, v)| v)
}

fn xml_text(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    match ex.call_global("XMLСтрока", &mut [Arg::Val(v.clone())]) {
        Ok(Value::String(s)) => Ok(s.to_string_lossy()),
        Ok(_) => Ok(String::new()),
        Err(e) => Err(QueryError::Code(super::exc_text(&e))),
    }
}

fn ref_uuid(
    ex: &mut Execution,
    cfg: &Configuration,
    clsid: &str,
    v: &Value,
) -> Result<Option<String>, QueryError> {
    let empty = ex
        .call_global("ЗначениеЗаполнено", &mut [Arg::Val(v.clone())])
        .map(|b| matches!(b, Value::Bool(false)))
        .unwrap_or(true);
    if empty {
        return Ok(None);
    }
    let t = xml_text(ex, v)?;
    let owner = cfg
        .objects
        .iter()
        .find(|o| generated(o, "Ref").as_deref() == Some(clsid));
    if let Some(o) = owner.filter(|o| o.kind == MdKind::Enum) {
        let c = o
            .children
            .iter()
            .find(|c| c.tag == ChildTag::EnumValue && c.name == t)
            .ok_or_else(|| unobserved(format!("the value {t} of an enumeration")))?;
        return Ok(Some(c.id.to_string()));
    }
    Ok(Some(t))
}

fn ref_tables(app: &Application) -> Vec<(String, i128)> {
    let storage = app.store().storage();
    app.model()
        .config
        .objects
        .iter()
        .filter_map(|o| {
            let clsid = generated(o, "Ref")?;
            let n = storage
                .object(o.id)
                .and_then(|x| storage.ref_number(x.main))?;
            Some((clsid, i128::from(n)))
        })
        .collect()
}

fn table_of_clsid(s: &Shape, clsid: &str) -> Result<i128, QueryError> {
    s.tables
        .iter()
        .find(|(c, _)| c == clsid)
        .map(|(_, n)| *n)
        .ok_or_else(|| {
            unobserved(format!(
                "the table in the base of the reference type {clsid}"
            ))
        })
}

fn number_atom(v: &Value) -> BinNode {
    let t = match v {
        Value::Number(n) => n.to_string(),
        _ => "0".into(),
    };
    atom(Atom::numeric_text(&t).unwrap_or_else(|| Atom::int(0)))
}

fn date_ticks(v: &Value) -> i128 {
    match v {
        Value::Date(d) => i128::from(d.ticks()),
        _ => 0,
    }
}

fn value_clsid(
    ex: &mut Execution,
    cfg: &Configuration,
    clsids: &[String],
    v: &Value,
) -> Result<String, QueryError> {
    let named = ex
        .call_global("XMLТипЗнч", &mut [Arg::Val(v.clone())])
        .and_then(|t| ex.get_member(&t, "ИмяТипа"))
        .map_err(|e| QueryError::Code(super::exc_text(&e)))?;
    match named {
        Value::String(n) => ref_clsid(cfg, &n.to_string_lossy()),
        _ => None,
    }
    .filter(|c| clsids.contains(c))
    .ok_or_else(|| unobserved("a value of a type the field does not take in a list"))
}

fn plain_cell(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    cell: &Cell,
    v: &Value,
) -> Result<RowNode, QueryError> {
    Ok(RowNode::Node(BinNode::List(match cell {
        Cell::Bool => vec![
            int(CODE_BOOL),
            int(i128::from(matches!(v, Value::Bool(true)))),
        ],
        Cell::Str => {
            let s = match v {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            vec![int(CODE_STR), text(&s)]
        }
        Cell::Num => vec![int(CODE_NUM), number_atom(v)],
        Cell::Date => vec![int(CODE_DATE), int(date_ticks(v))],
        Cell::Ref { clsid } => {
            let u = ref_uuid(ex, cfg, clsid, v)?;
            let value = match u {
                Some(u) => Atom::guid(
                    brace::Guid::parse(&u)
                        .ok_or_else(|| unobserved(format!("a uuid of a row: {u}")))?,
                ),
                None => Atom::int(0),
            };
            return Ok(RowNode::List(vec![
                RowNode::Node(int(CODE_REF)),
                RowNode::Node(guid(clsid)?),
                RowNode::Node(int(table_of_clsid(s, clsid)?)),
                RowNode::Glued(value),
            ]));
        }
        Cell::AnyRef { clsids } => {
            if matches!(v, Value::Undefined | Value::Null) {
                return Ok(RowNode::Node(BinNode::List(vec![int(CODE_UNDEF)])));
            }
            let clsid = value_clsid(ex, cfg, clsids, v)?;
            return plain_cell(ex, cfg, s, &Cell::Ref { clsid }, v);
        }
        Cell::Picture
        | Cell::DocType { .. }
        | Cell::InfoKey { .. }
        | Cell::AccumKey { .. }
        | Cell::Appearance { .. } => {
            return Err(unobserved("a computed cell as a value"));
        }
    })))
}

fn picture_kind(row: &[(String, Value)]) -> Result<PictureKind, QueryError> {
    let folder = col(row, "ЭтоГруппа").is_some_and(|v| matches!(v, Value::Bool(true)));
    let marked = col(row, "ПометкаУдаления").is_some_and(|v| matches!(v, Value::Bool(true)));
    Ok(match (folder, marked) {
        (true, false) => PictureKind::Folder,
        (false, true) => PictureKind::MarkedItem,
        (false, false) => PictureKind::Item,
        (true, true) => return Err(unobserved("the picture of a folder marked for deletion")),
    })
}

fn portion_pictures(s: &Shape, p: &Portion) -> Result<Vec<PictureKind>, QueryError> {
    if !(s.catalog && s.hierarchical && s.picture) {
        return Ok(Vec::new());
    }
    let mut seen = Vec::new();
    for r in p.backward.iter().chain(p.forward.iter()) {
        seen.push(picture_kind(&r.cells)?);
    }
    let kinds: Vec<PictureKind> = [
        PictureKind::Folder,
        PictureKind::MarkedItem,
        PictureKind::Item,
    ]
    .into_iter()
    .filter(|k| seen.contains(k))
    .collect();
    if kinds.contains(&PictureKind::Folder) && kinds.contains(&PictureKind::MarkedItem) {
        return Err(unobserved(
            "a portion of a hierarchical catalog with a folder and an item marked for deletion",
        ));
    }
    Ok(kinds)
}

fn row_cells(
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    row: &[(String, Value)],
    pictures: &[PictureKind],
) -> Result<RowNode, QueryError> {
    let mut cells = Vec::new();
    for f in &s.fields {
        let c = match &f.cell {
            Cell::Picture => {
                let marked =
                    col(row, "ПометкаУдаления").is_some_and(|v| matches!(v, Value::Bool(true)));
                let is_doc = s.key_column.is_some() && s.from.starts_with("Документ.");
                if marked && !is_doc && !(s.catalog && s.hierarchical) {
                    return Err(unobserved("the picture of a row marked for deletion"));
                }
                let n = match s.key_column.as_deref() {
                    _ if s.catalog && s.hierarchical => {
                        let kind = picture_kind(row)?;
                        pictures
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                    }
                    _ if s.catalog => 0,
                    _ if s.from.starts_with("РегистрНакопления.") => i128::from(
                        col(row, "ВидДвиженияРасход")
                            .is_some_and(|v| matches!(v, Value::Bool(true))),
                    ),
                    Some(_) if is_doc => {
                        let kind = DocPicture::of(row)?;
                        s.doc_pictures
                            .borrow()
                            .iter()
                            .position(|k| *k == kind)
                            .map_or(0, |i| i as i128)
                    }
                    Some(_) if s.from.starts_with("ЖурналДокументов.") => {
                        if !col(row, "Проведен").is_some_and(|v| matches!(v, Value::Bool(true)))
                        {
                            return Err(unobserved("the picture of an unposted document"));
                        }
                        0
                    }
                    _ => 0,
                };
                RowNode::Node(BinNode::List(vec![int(CODE_NUM), int(n)]))
            }
            Cell::DocType { clsids } => {
                let r = col(row, "Ссылка").cloned().unwrap_or(Value::Undefined);
                let clsid = value_clsid(ex, cfg, clsids, &r)?;
                RowNode::Node(BinNode::List(vec![int(CODE_TYPE), guid(&clsid)?]))
            }
            Cell::AccumKey { clsid, recorders } => {
                let recorder = col(row, "Регистратор").cloned().unwrap_or(Value::Undefined);
                let line = col(row, "НомерСтроки").cloned().unwrap_or(Value::Undefined);
                RowNode::List(vec![
                    RowNode::Node(int(CODE_REF)),
                    RowNode::Node(guid(clsid)?),
                    RowNode::List(vec![
                        RowNode::Node(int(0)),
                        plain_cell(
                            ex,
                            cfg,
                            s,
                            &Cell::AnyRef {
                                clsids: recorders.clone(),
                            },
                            &recorder,
                        )?,
                        RowNode::Node(number_atom(&line)),
                    ]),
                ])
            }
            Cell::InfoKey { clsid, dims } => {
                let period = col(row, "Период").cloned().unwrap_or(Value::Undefined);
                let mut k: Vec<RowNode> = [
                    int(2),
                    BinNode::List(vec![int(CODE_DATE), int(date_ticks(&period))]),
                    int(0),
                    int(0),
                    int(dims.len() as i128),
                ]
                .into_iter()
                .map(RowNode::Node)
                .collect();
                for d in dims {
                    let f = s
                        .fields
                        .iter()
                        .find(|f| f.column.as_deref() == Some(d.as_str()))
                        .ok_or_else(|| unobserved("a dimension of the key"))?;
                    let v = col(row, d).cloned().unwrap_or(Value::Undefined);
                    k.push(plain_cell(ex, cfg, s, &f.cell, &v)?);
                }
                k.push(RowNode::Node(int(0)));
                k.push(RowNode::Node(int(0)));
                RowNode::List(vec![
                    RowNode::Node(int(CODE_REF)),
                    RowNode::Node(guid(clsid)?),
                    RowNode::List(k),
                ])
            }
            Cell::Appearance { column } => {
                let n = match cell_appearance(ex, s, row, column)? {
                    Some(k) => s
                        .cas
                        .borrow()
                        .iter()
                        .position(|i| *i == k)
                        .map_or(0, |p| p as i128 + 1),
                    None => 0,
                };
                RowNode::Node(BinNode::List(vec![int(CODE_NUM), int(n)]))
            }
            other => {
                let v = f
                    .column
                    .as_deref()
                    .and_then(|c| col(row, c))
                    .cloned()
                    .unwrap_or(Value::Undefined);
                plain_cell(ex, cfg, s, other, &v)?
            }
        };
        cells.push(c);
    }
    Ok(RowNode::List(cells))
}

enum RowNode {
    Node(BinNode),
    Glued(Atom),
    List(Vec<RowNode>),
}

fn write_rows(w: &mut Writer<Vec<u8>>, n: &RowNode) -> std::io::Result<()> {
    match n {
        RowNode::Node(b) => w.node(b),
        RowNode::Glued(a) => w.atom_joined(a),
        RowNode::List(items) => {
            w.open()?;
            for i in items {
                write_rows(w, i)?;
            }
            w.close()
        }
    }
}

fn encode_rows(n: &RowNode) -> Result<Vec<u8>, QueryError> {
    let mut w = Writer::new(Vec::new());
    write_rows(&mut w, n)
        .and_then(|()| w.finish())
        .map_err(|e| QueryError::Request(format!("the stream of the rows: {e}")))
}

fn descr_data(s: &Shape) -> Vec<u8> {
    let mut fields = vec![int(0), int(s.fields.len() as i128)];
    for f in &s.fields {
        let mut pattern = vec![text("Pattern")];
        pattern.extend(f.pattern.iter().cloned());
        fields.push(BinNode::List(vec![
            BinNode::List(vec![int(i128::from(f.id))]),
            text(&f.en),
            text(&f.ru),
            BinNode::List(vec![int(0), int(0), BinNode::List(pattern)]),
            int(if f.service { 2 } else { 0 }),
            int(0),
            int(0),
        ]));
    }
    encode_all(&[BinNode::List(vec![
        int(0),
        int(1),
        BinNode::List(vec![int(0), BinNode::List(fields), text("DynamicListRow")]),
        int(0),
        int(0),
        int(0),
        int(0),
    ])])
}

fn descr_digest(data: &[u8]) -> String {
    use sha2::Digest;
    let d = sha2::Sha256::digest(data);
    base64_lines(&d[..20])
}

#[derive(Debug, Clone)]
pub(crate) struct ListRef {
    pub(crate) table: i32,
    pub(crate) main: String,
    pub(crate) used: Vec<ListField>,
    pub(crate) hidden: Vec<u32>,
    pub(crate) picture: bool,
    pub(crate) manual: Option<ManualRef>,
    pub(crate) appearance: Vec<super::dlist::CellAppearance>,
}

#[derive(Debug, Clone)]
pub(crate) struct ManualRef {
    pub(crate) form: brace::Guid,
    pub(crate) attr: String,
}

struct Portion<'r> {
    forward: Vec<&'r Row>,
    backward: Vec<&'r Row>,
    backward_asked: bool,
    fif: bool,
    lil: bool,
    backward_fif: bool,
    level: &'static str,
    parent: Option<String>,
}

#[allow(clippy::too_many_arguments)]
fn write_part(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    tag: &str,
    mut attrs: Vec<(&'static str, String)>,
    descr: bool,
    rows: &[&Row],
    parent: Option<&str>,
    pictures: &[PictureKind],
) -> Result<(), QueryError> {
    if descr {
        attrs.extend(s.part_attrs.iter().cloned());
        if !s.main_field.is_empty() {
            attrs.push(("mainField", s.main_field.clone()));
        }
    }
    let a: Vec<(&str, &str)> = attrs.iter().map(|(k, v)| (*k, v.as_str())).collect();
    open(out, tag, &a, false);
    if descr {
        if s.catalog && s.hierarchical {
            let mut fu: Vec<(String, &str)> = Vec::new();
            for f in s.fields.iter().filter(|f| !f.service) {
                if s.manual {
                    if f.en == f.ru {
                        let own = s.own_columns.contains(&f.ru);
                        fu.push((f.ru.clone(), if own { "0" } else { "2" }));
                    }
                    continue;
                }
                if f.en == f.ru {
                    fu.push((f.ru.clone(), "0"));
                } else {
                    fu.push((f.en.clone(), "2"));
                    fu.push((f.ru.clone(), "2"));
                }
            }
            fu.sort();
            for (n, u) in &fu {
                leaf(out, "fu", &[("n", n), ("u", u)], "");
            }
        }
        leaf(out, "dataName", &[], "DynamicListRow");
        let dd = descr_data(s);
        leaf(out, "dataDescrData", &[], &base64_lines(&dd));
        leaf(out, "dataDescrDigest", &[], &descr_digest(&dd));
    }
    if s.hierarchical {
        let ty = format!("cfg:CatalogRef.{}", t.object.name);
        leaf(
            out,
            "rowsParent",
            &[("xsi:type", &ty)],
            parent.unwrap_or(EMPTY_UUID),
        );
    }
    let mut cells = vec![
        RowNode::Node(int(0)),
        RowNode::Node(int(rows.len() as i128)),
    ];
    for r in rows {
        cells.push(row_cells(ex, cfg, s, &r.cells, pictures)?);
    }
    if !(s.manual && !s.hierarchical && rows.is_empty()) {
        leaf(
            out,
            "rowsData",
            &[],
            &base64_lines(&encode_rows(&RowNode::List(cells))?),
        );
    }
    end(out, tag);
    Ok(())
}

const EMPTY_UUID: &str = "00000000-0000-0000-0000-000000000000";

fn write_portion(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    p: &Portion,
    descr: bool,
) -> Result<(), QueryError> {
    let pictures = portion_pictures(s, p)?;
    let mut cas = Vec::new();
    if !s.appearance.is_empty() {
        let columns: Vec<&str> = s
            .fields
            .iter()
            .filter_map(|f| match &f.cell {
                Cell::Appearance { column } => Some(column.as_str()),
                _ => None,
            })
            .collect();
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            for c in &columns {
                if let Some(k) = cell_appearance(ex, s, &r.cells, c)?
                    && !cas.contains(&k)
                {
                    cas.push(k);
                }
            }
        }
    }
    *s.cas.borrow_mut() = cas;
    let mut doc_pictures = Vec::new();
    if s.picture && s.key_column.is_some() && s.from.starts_with("Документ.") {
        for r in p.forward.iter().chain(p.backward.iter().rev()) {
            let k = DocPicture::of(&r.cells)?;
            if !doc_pictures.contains(&k) {
                doc_pictures.push(k);
            }
        }
    }
    *s.doc_pictures.borrow_mut() = doc_pictures;
    let mut fa: Vec<(&'static str, String)> = Vec::new();
    if p.fif {
        fa.push(("fif", "true".into()));
    }
    if p.lil {
        fa.push(("lil", "true".into()));
    }
    write_part(
        out,
        ex,
        cfg,
        s,
        t,
        "forward",
        fa,
        descr,
        &p.forward,
        p.parent.as_deref(),
        &pictures,
    )?;
    if p.backward_asked && p.backward.is_empty() && p.backward_fif {
        if s.hierarchical {
            open(out, "backward", &[("fif", "true")], false);
            let ty = format!("cfg:CatalogRef.{}", t.object.name);
            leaf(
                out,
                "rowsParent",
                &[("xsi:type", &ty)],
                p.parent.as_deref().unwrap_or(EMPTY_UUID),
            );
            end(out, "backward");
        } else {
            leaf(out, "backward", &[("fif", "true")], "");
        }
    } else if !p.backward_asked || p.backward.is_empty() {
        let a = [("intentionallyEmpty", "true")];
        if s.hierarchical {
            open(out, "backward", &a, false);
            let ty = format!("cfg:CatalogRef.{}", t.object.name);
            leaf(
                out,
                "rowsParent",
                &[("xsi:type", &ty)],
                p.parent.as_deref().unwrap_or(EMPTY_UUID),
            );
            end(out, "backward");
        } else {
            leaf(out, "backward", &a, "");
        }
    } else {
        let mut ba: Vec<(&'static str, String)> = Vec::new();
        if p.backward_fif {
            ba.push(("fif", "true".into()));
        }
        let rows: Vec<&Row> = p.backward.iter().rev().copied().collect();
        write_part(
            out,
            ex,
            cfg,
            s,
            t,
            "backward",
            ba,
            false,
            &rows,
            p.parent.as_deref(),
            &pictures,
        )?;
    }
    let none = s.manual && !s.hierarchical && p.forward.is_empty() && p.backward.is_empty();
    if s.picture && !none {
        if s.catalog && s.hierarchical {
            let manifests: Vec<&str> = s
                .pictures
                .split("</manifest>")
                .filter(|m| m.contains("<manifest>"))
                .collect();
            out.push_str("<picmnf>");
            for kind in &pictures {
                let m = match kind {
                    PictureKind::Folder => manifests.first().copied(),
                    PictureKind::Item => manifests.get(1).copied(),
                    PictureKind::MarkedItem => {
                        PICTURE_CATALOG_ITEM_MARKED.strip_suffix("</manifest></picmnf>")
                    }
                };
                if let Some(m) = m {
                    out.push_str(m.trim_start_matches("<picmnf>"));
                    out.push_str("</manifest>");
                }
            }
            out.push_str("</picmnf>");
        } else if !s.doc_pictures.borrow().is_empty() {
            out.push_str("<picmnf>");
            for k in s.doc_pictures.borrow().iter() {
                let m = k.manifest();
                out.push_str(
                    m.trim_start_matches("<picmnf>")
                        .trim_end_matches("</picmnf>"),
                );
            }
            out.push_str("</picmnf>");
        } else {
            out.push_str(s.pictures);
        }
    }
    let mut refs: Vec<(String, String)> = Vec::new();
    for r in p.backward.iter().chain(p.forward.iter()) {
        if let (Some(id), Some(k)) = (
            &r.key,
            s.key_column.as_deref().and_then(|c| col(&r.cells, c)),
        ) {
            let k = k.clone();
            let pr = match ex.call_global("Строка", &mut [Arg::Val(k)]) {
                Ok(Value::String(x)) => x.to_string_lossy(),
                _ => String::new(),
            };
            refs.push((id.clone(), pr));
        }
    }
    let chart = s.from.starts_with("ПланВидовХарактеристик.");
    if s.manual || chart {
        refs.sort();
    }
    let mut items: Vec<(String, Vec<(String, String)>)> = vec![(t.key_type.clone(), refs)];
    if s.catalog && !s.manual {
        for r in p.backward.iter().chain(p.forward.iter()) {
            for f in &s.fields {
                if !matches!(f.cell, Cell::Ref { .. } | Cell::AnyRef { .. }) {
                    continue;
                }
                let Some(c) = f.column.as_deref() else {
                    continue;
                };
                if Some(c) == s.key_column.as_deref() || c == "Родитель" {
                    continue;
                }
                let Some(v) = col(&r.cells, c) else {
                    continue;
                };
                let v = v.clone();
                let clsid = &match &f.cell {
                    Cell::Ref { clsid } => clsid.clone(),
                    Cell::AnyRef { clsids } => {
                        if matches!(&v, Value::Undefined | Value::Null) {
                            continue;
                        }
                        value_clsid(ex, cfg, clsids, &v)?
                    }
                    _ => continue,
                };
                let Some(id) = ref_uuid(ex, cfg, clsid, &v)? else {
                    continue;
                };
                let pr = match ex.call_global("Строка", &mut [Arg::Val(v)]) {
                    Ok(Value::String(x)) => x.to_string_lossy(),
                    _ => String::new(),
                };
                match items.iter_mut().find(|(k, _)| k == clsid) {
                    Some((_, list)) => {
                        if !list.iter().any(|(i, _)| *i == id) {
                            list.push((id, pr));
                        }
                    }
                    None => items.push((clsid.clone(), vec![(id, pr)])),
                }
            }
        }
        if !chart {
            order_refs(&mut items);
        }
    }
    items.retain(|(_, list)| !list.is_empty());
    if !items.is_empty() {
        out.push_str("<refs>");
        for (ty, list) in &items {
            open(out, "item", &[("typeId", ty)], false);
            for (id, pr) in list {
                out.push_str("<ref id=\"");
                escape(id, out);
                out.push_str("\" valid=\"true\">");
                escape(pr, out);
                out.push_str("</ref>");
            }
            out.push_str("</item>");
        }
        out.push_str("</refs>");
    }
    if !s.appearance.is_empty() {
        out.push_str("<cas/>");
        for k in s.cas.borrow().iter() {
            out.push_str("<cas><tc>");
            escape(&s.appearance[*k].color, out);
            out.push_str("</tc></cas>");
        }
    }
    Ok(())
}

fn cell_appearance(
    ex: &mut Execution,
    s: &Shape,
    row: &[(String, Value)],
    column: &str,
) -> Result<Option<usize>, QueryError> {
    let mut found = None;
    for (k, a) in s.appearance.iter().enumerate() {
        if !a.fields.iter().any(|f| f == column) {
            continue;
        }
        let v = col(row, &a.left).cloned().unwrap_or(Value::Undefined);
        if bsl_vm::ops::equal(&v, &design_time_value(ex, &a.right)?) {
            if found.is_some() {
                return Err(unobserved(
                    "two items of the conditional appearance of one cell",
                ));
            }
            found = Some(k);
        }
    }
    Ok(found)
}

fn design_time_value(ex: &mut Execution, path: &str) -> Result<Value, QueryError> {
    let refuse = || unobserved(format!("the value {path} of the conditional appearance"));
    let mut parts = path.split('.');
    let (Some("Перечисление"), Some(e), Some(v), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(refuse());
    };
    let all = ex.global_property("Перечисления").map_err(|_| refuse())?;
    let en = ex.get_member(&all, e).map_err(|_| refuse())?;
    ex.get_member(&en, v).map_err(|_| refuse())
}

fn order_refs(items: &mut [(String, Vec<(String, String)>)]) {
    items.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, list) in items.iter_mut() {
        list.sort_by_key(|(id, _)| stored_order(id));
    }
}

pub(crate) fn stored_order(id: &str) -> String {
    let p: Vec<&str> = id.split('-').collect();
    match p.as_slice() {
        [low, mid, high, clock, node] => {
            format!("{clock}{node}{high}{mid}{low}").to_ascii_lowercase()
        }
        _ => id.to_ascii_lowercase(),
    }
}

pub(crate) fn write_dsfd(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    current: Option<&str>,
) -> Result<Option<String>, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let t = super::dlist::main_table(cfg, &l.main)?;
    let mut s = shape(cfg, &t, &l.used, &l.hidden, l.picture, &l.appearance)?;
    s.tables = ref_tables(app);
    let all = read_all(ex, cfg, &s)?;
    first_portion(out, ex, cfg, &s, &t, &all, l.table, current)
}

#[allow(clippy::too_many_arguments)]
fn first_portion(
    out: &mut String,
    ex: &mut Execution,
    cfg: &Configuration,
    s: &Shape,
    t: &MainTable,
    all: &[Row],
    table: i32,
    current: Option<&str>,
) -> Result<Option<String>, QueryError> {
    let around = match current {
        Some(k) => match rows_around(s, all, k) {
            Ok(p) => Some(p),
            Err(QueryError::Unobserved(_)) => None,
            Err(e) => return Err(e),
        },
        None => None,
    };
    let positioned = around.is_some();
    let p = around.unwrap_or_else(|| first_rows(s, all));
    let first = if current.is_some() {
        current.filter(|_| positioned).map(str::to_string)
    } else {
        p.forward.first().and_then(|r| r.key.clone())
    };
    let id = table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    let mut a: Vec<(&str, &str)> = vec![
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("level", p.level),
    ];
    if s.catalog {
        a.push(("notFound", "true"));
    }
    open(out, "answer", &a, false);
    write_portion(out, ex, cfg, s, t, &p, true)?;
    if let Some(k) = current.filter(|_| positioned) {
        let ty = format!("cfg:CatalogRef.{}", t.object.name);
        leaf(out, "checkC", &[("xsi:type", &ty)], k);
    }
    leaf(
        out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</answer></dsfd>");
    Ok(first)
}

const LEVELS: [&str; 8] = ["0", "1", "2", "3", "4", "5", "6", "7"];

fn rows_around<'r>(s: &Shape, all: &'r [Row], key: &str) -> Result<Portion<'r>, QueryError> {
    if !s.catalog {
        return Err(unobserved(
            "the current row of a choice form of a list that is not of a catalog",
        ));
    }
    let row = all
        .iter()
        .find(|r| r.key.as_deref() == Some(key))
        .ok_or_else(|| unobserved("the current row of a choice form that is not in its list"))?;
    let (parent, depth_level) = if s.hierarchical {
        let Some(parent) = row.parent.clone() else {
            return Err(unobserved(
                "the current row of a choice form at the root of a hierarchical catalog",
            ));
        };
        let mut depth = 0usize;
        let mut up = all
            .iter()
            .find(|r| r.key.as_deref() == Some(parent.as_str()))
            .and_then(|r| r.parent.clone());
        while let Some(p) = up {
            depth += 1;
            if depth >= LEVELS.len() {
                return Err(unobserved(
                    "the current row of a choice form in a group nested too deep",
                ));
            }
            up = all
                .iter()
                .find(|r| r.key.as_deref() == Some(p.as_str()))
                .and_then(|r| r.parent.clone());
        }
        (Some(parent), LEVELS[depth])
    } else {
        (None, "-1")
    };
    let rows: Vec<&Row> = all
        .iter()
        .filter(|r| !s.hierarchical || r.parent == parent)
        .collect();
    if rows.len() > FIRST_PORTION {
        return Err(unobserved(
            "the current row of a choice form in a level longer than the first portion",
        ));
    }
    let at = rows
        .iter()
        .position(|r| r.key.as_deref() == Some(key))
        .ok_or_else(|| unobserved("the current row of a choice form that is not in its level"))?;
    Ok(Portion {
        forward: rows[at..].to_vec(),
        backward: rows[..at].to_vec(),
        backward_asked: true,
        fif: at == 0,
        lil: true,
        backward_fif: true,
        level: depth_level,
        parent,
    })
}

fn first_rows<'r>(s: &Shape, all: &'r [Row]) -> Portion<'r> {
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.hierarchical || r.parent.is_none())
        .collect();
    let more = level.len() > FIRST_PORTION;
    let forward: Vec<&Row> = if s.from_end {
        level.iter().rev().take(FIRST_PORTION).copied().collect()
    } else {
        level.iter().take(FIRST_PORTION).copied().collect()
    };
    let (fif, lil) = if s.from_end {
        (!more, true)
    } else {
        (true, !more)
    };
    Portion {
        forward,
        backward: Vec::new(),
        backward_asked: false,
        fif,
        lil,
        backward_fif: false,
        level: "-1",
        parent: None,
    }
}

#[derive(Debug, Default)]
pub(crate) struct ListAsk {
    pub(crate) table: i32,
    pub(crate) fid: String,
    pub(crate) forward: bool,
    pub(crate) backward: bool,
    pub(crate) page: usize,
    pub(crate) level: i32,
    pub(crate) parent: Option<String>,
    pub(crate) check_c: Option<(String, String)>,
    pub(crate) check_sl: Option<(String, String)>,
    pub(crate) check_cp: bool,
    pub(crate) check_cp_value: Option<String>,
    pub(crate) auto_level: bool,
    pub(crate) autopos: bool,
    pub(crate) need_descr: bool,
    pub(crate) settings_changed: bool,
    pub(crate) current: Option<(String, String)>,
    pub(crate) show_tree: bool,
    pub(crate) refresh: bool,
    pub(crate) checks: Vec<(String, String, String)>,
}

pub(crate) fn read_ask(body: &[u8]) -> Result<ListAsk, QueryError> {
    let text = std::str::from_utf8(body)
        .map_err(|_| QueryError::Request("dlist: the body is not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc =
        roxmltree::Document::parse(text).map_err(|e| QueryError::Request(format!("dlist: {e}")))?;
    let r = doc.root_element();
    let b = |n: &str| r.attribute(n) == Some("true");
    let typed = |n: &str| {
        r.children().find(|c| c.tag_name().name() == n).map(|c| {
            (
                c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                    .unwrap_or("")
                    .to_string(),
                c.text().unwrap_or("").trim().to_string(),
            )
        })
    };
    let state = r
        .children()
        .find(|c| c.tag_name().name() == "list")
        .and_then(|c| c.attribute("ChangeState"))
        .unwrap_or("0");
    Ok(ListAsk {
        table: r
            .attribute("tableId")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        fid: r.attribute("formUUID").unwrap_or("").to_lowercase(),
        forward: b("forward"),
        backward: b("backward"),
        page: r
            .attribute("page")
            .and_then(|v| v.parse().ok())
            .unwrap_or(22),
        level: r
            .attribute("level")
            .and_then(|v| v.parse().ok())
            .unwrap_or(-1),
        parent: typed("parent").map(|(_, v)| v),
        check_c: typed("checkC"),
        check_sl: typed("checkSL"),
        check_cp: typed("checkCP").is_some(),
        check_cp_value: typed("checkCP").map(|(_, v)| v),
        auto_level: b("autoLevel"),
        autopos: b("autopos"),
        need_descr: b("needDataDescr"),
        settings_changed: state != "0",
        current: typed("current").filter(|_| b("autoParent")),
        show_tree: b("showTree"),
        refresh: b("refresh"),
        checks: r
            .children()
            .filter(|c| {
                matches!(
                    c.tag_name().name(),
                    "checkSL" | "checkC" | "checkFV" | "checkLV"
                )
            })
            .map(|c| {
                (
                    c.tag_name().name().to_string(),
                    c.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
                        .unwrap_or("")
                        .to_string(),
                    c.text().unwrap_or("").trim().to_string(),
                )
            })
            .collect(),
    })
}

pub(crate) fn dlist_answer(
    app: &Application,
    ex: &mut Execution,
    l: &ListRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    if let Some(m) = &l.manual {
        return dlist_manual(app, ex, m, ask, form, items);
    }
    if ask.settings_changed {
        return Err(unobserved(
            "dlist with changed settings of the list (filter, order)",
        ));
    }
    let cfg: &Configuration = &app.model().config;
    let t = super::dlist::main_table(cfg, &l.main)?;
    let mut s = shape(cfg, &t, &l.used, &l.hidden, l.picture, &l.appearance)?;
    s.tables = ref_tables(app);
    let all = read_all(ex, cfg, &s)?;
    let size = ask
        .page
        .checked_add(3)
        .ok_or_else(|| QueryError::Request(format!("dlist: page {}", ask.page)))?;
    let by_current = ask.check_c.is_none() && ask.check_sl.is_none() && ask.current.is_some();
    let pos_key = ask
        .check_c
        .as_ref()
        .or(ask.check_sl.as_ref())
        .or(ask.current.as_ref())
        .map(|(_, v)| v.clone());
    if pos_key.is_some() && s.key_column.is_none() {
        return Err(unobserved("dlist positioned on a record of a register"));
    }
    let cp_group = ask
        .check_cp_value
        .clone()
        .filter(|p| p != EMPTY_UUID)
        .filter(|_| s.hierarchical);
    let parent: Option<String> = if !s.hierarchical {
        None
    } else if ask.check_cp {
        cp_group.clone()
    } else if let Some(p) = &ask.parent {
        Some(p.clone()).filter(|p| p != EMPTY_UUID)
    } else if let Some(k) = &pos_key {
        all.iter()
            .find(|r| r.key.as_deref() == Some(k))
            .and_then(|r| r.parent.clone())
    } else {
        None
    };
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.hierarchical || r.parent == parent)
        .collect();
    let at = match &pos_key {
        Some(k) => level
            .iter()
            .position(|r| r.key.as_deref() == Some(k))
            .ok_or_else(|| unobserved("dlist positioned on a row that is not in the list"))?,
        None => 0,
    };
    let forward: Vec<&Row> = if ask.forward {
        level[at..].iter().take(size).copied().collect()
    } else {
        Vec::new()
    };
    let back_from = at.saturating_sub(size);
    let lil = ask.forward && at + forward.len() >= level.len();
    let fill_back = ask.forward && !ask.backward && ask.autopos && lil && at > 0;
    let backward: Vec<&Row> = if ask.backward || fill_back {
        level[back_from..at].to_vec()
    } else {
        Vec::new()
    };
    let doc_current = by_current && s.from.starts_with("Документ.");
    let doc_refresh = ask.refresh && !by_current && s.from.starts_with("Документ.");
    let p = Portion {
        lil,
        fif: ask.forward && at == 0 && (!by_current || doc_current),
        backward_fif: ((ask.backward || fill_back) && back_from == 0 && !backward.is_empty())
            || (doc_current && ask.backward && at == 0)
            || (doc_refresh && at == 0),
        forward,
        backward,
        backward_asked: ask.backward || fill_back || (doc_refresh && at == 0),
        level: if ((by_current || (cp_group.is_some() && ask.auto_level)) && parent.is_some())
            || (!by_current && ask.level == 0)
        {
            "0"
        } else {
            "-1"
        },
        parent: parent.clone(),
    };
    let mut out = String::from(super::xml::PROLOG);
    open_response(&mut out, &s, p.level, s.from.starts_with("Документ."));
    write_portion(
        &mut out,
        ex,
        cfg,
        &s,
        &t,
        &p,
        ask.need_descr || fill_back || by_current || ask.show_tree,
    )?;
    if doc_refresh {
        for (tag, ty, val) in &ask.checks {
            leaf(&mut out, tag, &[("xsi:type", ty)], val);
        }
    } else {
        for (tag, v) in [("checkSL", &ask.check_sl), ("checkC", &ask.check_c)] {
            if let Some((ty, val)) = v {
                leaf(&mut out, tag, &[("xsi:type", ty)], val);
            }
        }
    }
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn open_response(out: &mut String, s: &Shape, level: &str, not_found: bool) {
    let mut a: Vec<(&str, &str)> = vec![
        ("xmlns", "http://v8.1c.ru/8.2/mngsrv/ws"),
        (
            "xmlns:cfg",
            "http://v8.1c.ru/8.1/data/enterprise/current-config",
        ),
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core",
        ),
        (
            "xmlns:dcsset",
            "http://v8.1c.ru/8.1/data-composition-system/settings",
        ),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("xmlns:ent", "http://v8.1c.ru/8.1/data/enterprise"),
        ("xmlns:uo", "http://v8.1c.ru/8.2/uobjects"),
        ("xmlns:v8", "http://v8.1c.ru/8.1/data/core"),
        ("xmlns:xs", "http://www.w3.org/2001/XMLSchema"),
        ("xmlns:xsi", "http://www.w3.org/2001/XMLSchema-instance"),
        ("level", level),
    ];
    if s.catalog || not_found {
        a.push(("notFound", "true"));
    }
    open(out, "response", &a, false);
}

fn dlist_manual(
    app: &Application,
    ex: &mut Execution,
    m: &ManualRef,
    ask: &ListAsk,
    form: &crate::open::ServerForm,
    items: &[form_model::Item],
) -> Result<String, QueryError> {
    let from_start = ask.forward
        && !ask.backward
        && ask.need_descr
        && ask.level == -1
        && ask.parent.is_none()
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && !ask.check_cp;
    let group_from_start = ask.forward
        && !ask.backward
        && ask.level == 0
        && ask.parent.as_deref().is_some_and(|p| p != EMPTY_UUID)
        && ask.check_c.is_none()
        && ask.check_sl.is_none()
        && !ask.check_cp;
    if !from_start && !group_from_start {
        return Err(unobserved(
            "dlist of a list with a query of its own (the rows after the first portion: scrolling, refresh)",
        ));
    }
    if ask.settings_changed {
        return Err(unobserved(
            "dlist with changed settings of the list (filter, order)",
        ));
    }
    let cfg: &Configuration = &app.model().config;
    let form_text = super::descr::form_xml_text(cfg, m.form).unwrap_or_default();
    let value = form
        .form
        .attribute(&m.attr)
        .ok_or_else(|| unobserved("dlist of a list with a query of its own without its value"))?;
    let l = super::dlist::manual_list(ex, cfg, items, &form_text, &m.attr, Some(&value))?;
    if l.group_field.is_some() {
        return Err(unobserved(
            "dlist of a grouped dynamic list with a query of its own",
        ));
    }
    if group_from_start {
        if !l.table.hierarchical {
            return Err(unobserved(
                "dlist of a list with a query of its own over a catalog without folders with a group asked",
            ));
        }
        let (s, all) = manual_rows(app, ex, &l)?;
        let p = group_rows(&s, &all, ask.parent.clone(), ask.page.saturating_add(3));
        let mut out = String::from(super::xml::PROLOG);
        open_response(&mut out, &s, p.level, false);
        write_portion(&mut out, ex, cfg, &s, &l.table, &p, ask.need_descr)?;
        leaf(
            &mut out,
            "normalizeKeys",
            &[],
            if s.normalize_keys { "true" } else { "false" },
        );
        out.push_str("</response>");
        return Ok(out);
    }
    if l.table.hierarchical {
        return Err(unobserved(
            "dlist of a list with a query of its own over a hierarchical catalog read from the start",
        ));
    }
    let (s, all) = manual_rows(app, ex, &l)?;
    let page = ask.page.saturating_add(3);
    if all.len() > page.min(FIRST_PORTION) {
        return Err(unobserved(
            "dlist of a list with a query of its own read from the start with more rows than a page",
        ));
    }
    let p = first_rows(&s, &all);
    let mut out = String::from(super::xml::PROLOG);
    open_response(&mut out, &s, p.level, false);
    write_portion(&mut out, ex, cfg, &s, &l.table, &p, true)?;
    leaf(
        &mut out,
        "normalizeKeys",
        &[],
        if s.normalize_keys { "true" } else { "false" },
    );
    out.push_str("</response>");
    Ok(out)
}

fn group_rows<'r>(s: &Shape, all: &'r [Row], parent: Option<String>, size: usize) -> Portion<'r> {
    let level: Vec<&Row> = all
        .iter()
        .filter(|r| !s.hierarchical || r.parent == parent)
        .collect();
    let forward: Vec<&Row> = level.iter().take(size).copied().collect();
    Portion {
        lil: forward.len() >= level.len(),
        fif: true,
        backward_fif: false,
        forward,
        backward: Vec::new(),
        backward_asked: false,
        level: "0",
        parent,
    }
}

fn shape_manual(cfg: &Configuration, l: &super::dlist::ManualList) -> Result<Shape, QueryError> {
    let key = l.table.key_type.clone();
    let col_type = |c: &str| {
        l.columns
            .iter()
            .find(|(n, _)| n == c)
            .map(|(_, t)| t)
            .ok_or_else(|| unobserved(format!("the type of the column {c} of a dynamic list")))
    };
    let id_of = |c: &str| -> u32 {
        l.shown
            .iter()
            .position(|x| x == c)
            .map_or(0, |i| u32::try_from(i + 1).unwrap_or(0))
    };
    let ref_cell = || Cell::Ref { clsid: key.clone() };
    if !l.table.hierarchical {
        let mut fields = vec![
            service(
                "Ref",
                "Ссылка",
                ref_pattern(&key)?,
                Some("Ссылка"),
                ref_cell(),
            ),
            service(
                "DeletionMark",
                "ПометкаУдаления",
                simple(CODE_BOOL),
                Some("ПометкаУдаления"),
                Cell::Bool,
            ),
        ];
        let td = col_type(&l.description)?;
        fields.push(RowField {
            id: id_of(&l.description),
            en: "Description".to_string(),
            ru: "Наименование".to_string(),
            pattern: pattern_of_type(cfg, td)?,
            service: false,
            column: Some(l.description.clone()),
            cell: cell_of_type(cfg, td)?,
        });
        let mut rest: Vec<(&str, u32)> = l
            .shown
            .iter()
            .filter(|c| **c != l.description)
            .map(|c| (c.as_str(), id_of(c)))
            .collect();
        for (k, c) in l.always.iter().enumerate() {
            rest.push((c, u32::try_from(l.shown.len() + k + 1).unwrap_or(0)));
        }
        rest.sort_by_key(|(n, _)| bsl_prim::fold_name(n).replace('ё', "е"));
        for (c, id) in rest {
            let td = col_type(c)?;
            fields.push(RowField {
                id,
                en: c.to_string(),
                ru: c.to_string(),
                pattern: pattern_of_type(cfg, td)?,
                service: false,
                column: Some(c.to_string()),
                cell: cell_of_type(cfg, td)?,
            });
        }
        if l.picture {
            fields.push(service(
                "StandardRowPicture",
                "СтандартнаяКартинкаСтроки",
                simple(CODE_NUM),
                None,
                Cell::Picture,
            ));
        }
        let first = u32::try_from(l.shown.len() + l.always.len() + 1).unwrap_or(1);
        for (id, f) in (first..).zip(fields.iter_mut().filter(|f| f.service)) {
            f.id = id;
        }
        let select = fields
            .iter()
            .filter_map(|f| f.column.clone().map(|c| (c.clone(), c)))
            .collect();
        let mut part_attrs = vec![("key", "Ссылка".to_string())];
        if l.picture {
            part_attrs.push(("image", "StandardRowPicture".to_string()));
        }
        part_attrs.push(("marked", "ПометкаУдаления".to_string()));
        return Ok(Shape {
            tables: Vec::new(),
            fields,
            part_attrs,
            key_column: Some("Ссылка".to_string()),
            hierarchical: false,
            catalog: true,
            select,
            from: String::new(),
            order: String::new(),
            from_end: false,
            picture: l.picture,
            pictures: PICTURES_CATALOG_ITEMS,
            normalize_keys: false,
            main_field: l.order.clone(),
            manual: true,
            own_columns: l.own.clone(),
            appearance: Vec::new(),
            cas: Default::default(),
            doc_pictures: Default::default(),
        });
    }
    let mut fields = Vec::new();
    let std_of = |c: &str| {
        l.std_shown
            .iter()
            .find(|(x, _, _)| x == c)
            .map(|(_, en, ru)| (*en, *ru))
    };
    if l.ref_selected {
        let shown = l.shown.iter().any(|x| x == "Ссылка");
        let (ref_en, ref_ru) = std_of("Ссылка").unwrap_or(("Ссылка", "Ссылка"));
        let mut f = service(
            ref_en,
            ref_ru,
            ref_pattern(&key)?,
            Some("Ссылка"),
            ref_cell(),
        );
        if shown {
            f.service = false;
            f.id = id_of("Ссылка");
        }
        fields.push(f);
    } else {
        fields.push(service(
            "Ref",
            "Ссылка",
            ref_pattern(&key)?,
            Some("Ссылка"),
            ref_cell(),
        ));
    }
    let mut mark = service(
        "DeletionMark",
        "ПометкаУдаления",
        simple(CODE_BOOL),
        Some("ПометкаУдаления"),
        Cell::Bool,
    );
    if let Some(k) = l.always.iter().position(|f| f == "DeletionMark") {
        mark.service = false;
        mark.id = u32::try_from(l.shown.len() + k + 1).unwrap_or(0);
    }
    fields.push(mark);
    fields.push(service(
        "Parent",
        "Родитель",
        ref_pattern(&key)?,
        Some("Родитель"),
        ref_cell(),
    ));
    let mut folder = service(
        "IsFolder",
        "ЭтоГруппа",
        simple(CODE_BOOL),
        Some("ЭтоГруппа"),
        Cell::Bool,
    );
    if let Some(k) = l.always.iter().position(|f| f == "IsFolder") {
        folder.service = false;
        folder.id = u32::try_from(l.shown.len() + k + 1).unwrap_or(0);
    }
    fields.push(folder);
    let mut rest: Vec<&str> = l
        .shown
        .iter()
        .map(String::as_str)
        .filter(|c| *c != "Ссылка" && *c != l.description)
        .collect();
    rest.sort_by_key(|n| bsl_prim::fold_name(n).replace('ё', "е"));
    let mut order: Vec<&str> = Vec::new();
    if l.shown.contains(&l.description) {
        order.push(&l.description);
    }
    order.extend(rest);
    for c in order {
        let td = col_type(c)?;
        let (en, ru) = std_of(c).unwrap_or((c, c));
        fields.push(RowField {
            id: id_of(c),
            en: en.to_string(),
            ru: ru.to_string(),
            pattern: pattern_of_type(cfg, td)?,
            service: false,
            column: Some(c.to_string()),
            cell: cell_of_type(cfg, td)?,
        });
    }
    if l.picture {
        fields.push(service(
            "StandardRowPicture",
            "СтандартнаяКартинкаСтроки",
            simple(CODE_NUM),
            None,
            Cell::Picture,
        ));
    }
    let first = u32::try_from(l.shown.len() + l.always.len() + 1).unwrap_or(1);
    for (id, f) in (first..).zip(fields.iter_mut().filter(|f| f.service)) {
        f.id = id;
    }
    let mut select: Vec<(String, String)> = Vec::new();
    for f in &fields {
        if let Some(c) = &f.column {
            select.push((c.clone(), c.clone()));
        }
    }
    let mut part_attrs = vec![
        ("key", "Ссылка".to_string()),
        ("folder", "ЭтоГруппа".to_string()),
        ("parent", "Родитель".to_string()),
    ];
    if l.picture {
        part_attrs.push(("image", "StandardRowPicture".to_string()));
    }
    part_attrs.push(("marked", "ПометкаУдаления".to_string()));
    Ok(Shape {
        tables: Vec::new(),
        fields,
        part_attrs,
        key_column: Some("Ссылка".to_string()),
        hierarchical: true,
        catalog: true,
        select,
        from: String::new(),
        order: String::new(),
        from_end: false,
        picture: l.picture,
        pictures: PICTURES_CATALOG,
        normalize_keys: false,
        main_field: l.order.clone(),
        manual: true,
        own_columns: l.own.clone(),
        appearance: Vec::new(),
        cas: Default::default(),
        doc_pictures: Default::default(),
    })
}

pub(crate) fn write_dsfd_manual(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &super::dlist::ManualList,
    table: i32,
    current: Option<&str>,
) -> Result<Option<String>, QueryError> {
    if let Some(group_col) = &l.group_field {
        if current.is_some() {
            return Err(unobserved("a grouped dynamic list opened on a current row"));
        }
        return write_dsfd_manual_grouped(out, app, ex, l, group_col, table);
    }
    let cfg: &Configuration = &app.model().config;
    let (s, all) = manual_rows(app, ex, l)?;
    first_portion(out, ex, cfg, &s, &l.table, &all, table, current)
}

fn write_dsfd_manual_grouped(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &super::dlist::ManualList,
    group_col: &str,
    table: i32,
) -> Result<Option<String>, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let td = l
        .columns
        .iter()
        .find(|(n, _)| n == group_col)
        .map(|(_, t)| t)
        .ok_or_else(|| {
            unobserved(format!(
                "the type of the grouping column {group_col} of a dynamic list"
            ))
        })?;
    if !matches!(cell_of_type(cfg, td)?, Cell::Str) {
        return Err(unobserved(format!(
            "a grouped dynamic list grouped by a non-string field {group_col}"
        )));
    }
    let pattern = pattern_of_type(cfg, td)?;
    let mut next_id = u32::try_from(l.shown.len() + l.always.len() + 1).unwrap_or(1);
    let mut alloc = || {
        let id = next_id;
        next_id += 1;
        id
    };
    let group_id = l
        .shown
        .iter()
        .position(|x| x == group_col)
        .map_or_else(&mut alloc, |i| u32::try_from(i + 1).unwrap_or(0));
    let mut fields = vec![
        RowField {
            id: alloc(),
            en: "RowGroup".into(),
            ru: "ГруппировкаСтроки".into(),
            pattern: ref_pattern(CLSID_ROW_GROUP)?,
            service: false,
            column: None,
            cell: Cell::Str,
        },
        RowField {
            id: alloc(),
            en: "ParentRowGrouping".into(),
            ru: "РодительскаяГруппировкаСтроки".into(),
            pattern: Vec::new(),
            service: false,
            column: None,
            cell: Cell::Str,
        },
        RowField {
            id: group_id,
            en: group_col.into(),
            ru: group_col.into(),
            pattern,
            service: false,
            column: Some(group_col.into()),
            cell: Cell::Str,
        },
    ];
    if l.picture {
        fields.push(RowField {
            id: alloc(),
            en: "StandardRowPicture".into(),
            ru: "СтандартнаяКартинкаСтроки".into(),
            pattern: simple(CODE_NUM),
            service: true,
            column: None,
            cell: Cell::Picture,
        });
    }
    let result = super::dlist::run_query(ex, &super::dlist::rows_query(l), &l.values)?;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::exc_text(&e));
    let tbl = ex
        .call_method(&result, "Выгрузить", &mut [], true)
        .map_err(code)?;
    let n = match ex
        .call_method(&tbl, "Количество", &mut [], true)
        .map_err(code)?
    {
        Value::Number(n) => n.to_string().parse::<usize>().unwrap_or(0),
        _ => 0,
    };
    let mut groups: Vec<String> = Vec::new();
    for i in 0..n {
        let row = ex
            .call_method(
                &tbl,
                "Получить",
                &mut [Arg::Val(Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let val = match ex.get_member(&row, group_col).map_err(code)? {
            Value::String(s) => s.to_string_lossy(),
            _ => String::new(),
        };
        if !groups.contains(&val) {
            groups.push(val);
        }
    }
    groups.sort_by_key(|s| bsl_prim::fold_name(s).replace('ё', "е"));
    let lil = groups.len() <= FIRST_PORTION;
    let shown_groups: Vec<&str> = groups
        .iter()
        .take(FIRST_PORTION)
        .map(String::as_str)
        .collect();
    let shape = Shape {
        tables: Vec::new(),
        fields,
        part_attrs: Vec::new(),
        key_column: None,
        hierarchical: false,
        catalog: true,
        select: Vec::new(),
        from: String::new(),
        order: String::new(),
        from_end: false,
        picture: l.picture,
        pictures: PICTURES_GROUPED,
        normalize_keys: true,
        main_field: String::new(),
        manual: true,
        own_columns: Vec::new(),
        appearance: Vec::new(),
        cas: Default::default(),
        doc_pictures: Default::default(),
    };
    let id = table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    open(
        out,
        "answer",
        &[
            (
                "xmlns:dl",
                "http://v8.1c.ru/8.2/managed-application/dynamic-list",
            ),
            ("level", "-1"),
            ("notFound", "true"),
            ("usedGroupLevels", "1"),
        ],
        false,
    );
    let mut fa: Vec<(&str, &str)> = vec![("fif", "true")];
    if lil {
        fa.push(("lil", "true"));
    }
    fa.push(("key", "RowGroup"));
    fa.push(("parent", "ParentRowGrouping"));
    if l.picture {
        fa.push(("image", "StandardRowPicture"));
    }
    open(out, "forward", &fa, false);
    leaf(out, "dataName", &[], "DynamicListRow");
    let dd = descr_data(&shape);
    leaf(out, "dataDescrData", &[], &base64_lines(&dd));
    leaf(out, "dataDescrDigest", &[], &descr_digest(&dd));
    if !shown_groups.is_empty() {
        let mut rows_list = vec![
            RowNode::Node(int(1)),
            RowNode::Node(int(shown_groups.len() as i128)),
        ];
        let key_guid = guid(CLSID_GROUP_KEY)?;
        for g in &shown_groups {
            let val = BinNode::List(vec![int(CODE_STR), text(g)]);
            let undef = BinNode::List(vec![int(CODE_UNDEF)]);
            let mut cells = vec![
                RowNode::Node(BinNode::List(vec![
                    int(1),
                    key_guid.clone(),
                    BinNode::List(vec![
                        int(0),
                        val.clone(),
                        text(group_col),
                        text(group_col),
                        undef.clone(),
                        int(0),
                    ]),
                ])),
                RowNode::Node(BinNode::List(vec![int(0), undef])),
                RowNode::Node(BinNode::List(vec![int(0), val])),
            ];
            if l.picture {
                cells.push(RowNode::Node(BinNode::List(vec![
                    int(0),
                    BinNode::List(vec![int(CODE_NUM), int(0)]),
                ])));
            }
            rows_list.push(RowNode::List(cells));
        }
        leaf(
            out,
            "rowsData",
            &[],
            &base64_lines(&encode_rows(&RowNode::List(rows_list))?),
        );
    }
    end(out, "forward");
    leaf(out, "backward", &[("intentionallyEmpty", "true")], "");
    if l.picture && !shown_groups.is_empty() {
        out.push_str(PICTURES_GROUPED);
    }
    leaf(out, "normalizeKeys", &[], "true");
    out.push_str("</answer></dsfd>");
    Ok(None)
}

fn manual_rows(
    app: &Application,
    ex: &mut Execution,
    l: &super::dlist::ManualList,
) -> Result<(Shape, Vec<Row>), QueryError> {
    let cfg: &Configuration = &app.model().config;
    let mut s = shape_manual(cfg, l)?;
    s.tables = ref_tables(app);
    let result = super::dlist::run_query(ex, &super::dlist::rows_query(l), &l.values)?;
    let all = read_result(ex, cfg, &s, &result)?;
    if l.implicit_service && l.rows_order.is_none() && !all.is_empty() {
        return Err(unobserved(
            "the rows of a dynamic list of a catalog without folders whose query selects none of its service fields, \
             without an item of order",
        ));
    }
    Ok((s, all))
}
