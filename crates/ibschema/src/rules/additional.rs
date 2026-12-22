use md_model::MdKind;
use md_model::parts::IndexField;

use super::{Ctx, TableRole};
use crate::error::{Error, Result};
use crate::logical::{Index, Table};
use crate::names::{StdField, field as f, role};

const TAIL: &str = "NewGen.AdditionalIndexes";

pub(super) fn apply(cx: &Ctx, made: &mut [(Table, TableRole)]) -> Result<()> {
    let Some(list) = cx.obj.parts.additional_indexes.as_ref() else {
        return Ok(());
    };
    for ix in list {
        let own = ix.table == cx.obj.id;
        if !observed(cx.kind, own) {
            return Err(Error::Unsupported(format!(
                "{}: additional index {} of {} {}, not observed",
                cx.full_name,
                ix.name,
                if own {
                    "the table of"
                } else {
                    "a tabular section of"
                },
                cx.kind.as_str()
            )));
        }
        let (t, r) = made
            .iter_mut()
            .find(|(_, r)| {
                r.md == ix.table
                    && r.purpose
                        == if own {
                            role::MAIN
                        } else {
                            role::TABULAR_SECTION
                        }
            })
            .ok_or_else(|| {
                Error::Unsupported(format!(
                    "{}: additional index {}: no table for it",
                    cx.full_name, ix.name
                ))
            })?;
        let field = |x: &IndexField| field_name(cx, own, r, x, &ix.name);
        let fields = ix.indexed.iter().map(field).collect::<Result<Vec<_>>>()?;
        let included = ix
            .additional
            .iter()
            .map(field)
            .collect::<Result<Vec<_>>>()?;
        if fields.is_empty() {
            return Err(Error::Unsupported(format!(
                "{}: additional index {} without indexed fields, not observed",
                cx.full_name, ix.name
            )));
        }
        let k = t
            .indexes
            .iter()
            .filter(|i| i.name.starts_with("Additional"))
            .count()
            + 1;
        let name = format!("Additional{k}");
        let mut index = Index::new(name.clone(), false, fields);
        index.list = vec![i64::try_from(included.len()).unwrap_or(i64::MAX)];
        index.included = included;
        (index.n4, index.n5) = (1, 1);
        t.indexes.push(index);
        t.tail_n2 = 1;
        t.named_tail = Some(match t.named_tail.take() {
            Some((a, names)) => (a, format!("{names},{name}")),
            None => (TAIL.to_string(), name),
        });
    }
    Ok(())
}

fn field_name(cx: &Ctx, own: bool, r: &TableRole, x: &IndexField, index: &str) -> Result<String> {
    let found = match *x {
        IndexField::Field(id) => r.fields.iter().find(|fr| fr.md == Some(id)),
        IndexField::Standard(code) => match standard(cx.kind, own, code) {
            Some(Std::Owner) => return Ok(f::ID.to_string()),
            Some(Std::Field(s)) => r.fields.iter().find(|fr| fr.std == Some(s)),
            None => {
                return Err(Error::Unsupported(format!(
                    "{}: additional index {index}: the standard field {code} of {} {}, not observed",
                    cx.full_name,
                    if own {
                        "the table of"
                    } else {
                        "a tabular section of"
                    },
                    cx.kind.as_str()
                )));
            }
        },
    };
    found.map(|fr| fr.field.clone()).ok_or_else(|| {
        Error::Unsupported(format!(
            "{}: additional index {index}: a field not in its table",
            cx.full_name
        ))
    })
}

fn observed(kind: MdKind, own: bool) -> bool {
    matches!(
        (kind, own),
        (MdKind::Catalog, true) | (MdKind::Document, false) | (MdKind::AccumulationRegister, true)
    )
}

enum Std {
    Field(StdField),
    Owner,
}

fn standard(kind: MdKind, own: bool, code: i64) -> Option<Std> {
    use StdField as S;
    Some(match (kind, own, code) {
        (MdKind::Catalog, true, -2) => Std::Field(S::Code),
        (MdKind::Catalog, true, -8) => Std::Field(S::Id),
        (MdKind::Catalog, true, -10) => Std::Field(S::PredefinedId),
        (MdKind::Catalog, true, -7) => Std::Field(S::Marked),
        (MdKind::Document, false, -5) => Std::Owner,
        (MdKind::AccumulationRegister, true, -2) => Std::Field(S::Period),
        (MdKind::AccumulationRegister, true, -3) => Std::Field(S::Recorder),
        (MdKind::AccumulationRegister, true, -4) => Std::Field(S::LineNo),
        _ => return None,
    })
}
