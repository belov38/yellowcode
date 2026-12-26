use ibschema::columns::{Column, Origin, Part, phys_table_name};
use ibschema::logical::{Field, Table, TypeCode};
use onecd::{IndexDescr, IndexField};

use super::{bad, index_field, is_own_id};
use crate::error::Result;

const NAMED: i64 = 80308;
const HASHED: i64 = 80214;
const TABLE_CHARS: usize = 12;
const VARIANTS_MAX: usize = 128;
const MERGE_COLUMNS: usize = 16;

pub(crate) const HASH_COLUMN: &str = "_DATASEPARATIONHASH";

pub(crate) fn separators_in_hash(t: &Table, mode: i64) -> Result<Option<[String; 2]>> {
    let names: Vec<&String> = t.splitters[0].iter().flatten().collect();
    if mode > HASHED || names.len() < 2 {
        return Ok(None);
    }
    let refused = || {
        bad(
            phys_table_name(t, None),
            "in mode 8.2 the platform keeps a hash of the separators of this table; it is known for two separators \
             of the type Number without a fraction"
                .into(),
        )
    };
    let whole = |name: &String| {
        t.fields.iter().any(|f| {
            f.name == *name
                && matches!(f.types.as_slice(), [n] if n.code == TypeCode::N && n.precision == 0)
        })
    };
    match names.as_slice() {
        [a, b] if whole(a) && whole(b) => Ok(Some([
            format!("_{a}").to_uppercase(),
            format!("_{b}").to_uppercase(),
        ])),
        _ => Err(refused()),
    }
}

pub(crate) fn separation_hash(values: [u64; 2]) -> Option<i64> {
    let [a, b] = values;
    let hash = a.checked_mul(5)?.checked_add(b)?;
    i64::try_from(hash)
        .ok()
        .filter(|h| *h <= i64::from(i32::MAX))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OldIndex {
    pub descr: IndexDescr,
    pub clustered: bool,
}

fn cut(name: &str) -> String {
    let digits = name
        .chars()
        .rev()
        .take(TABLE_CHARS)
        .take_while(char::is_ascii_digit)
        .count();
    let letters = name.chars().count() - digits;
    let kept = letters.min(TABLE_CHARS - digits);
    name.chars()
        .take(kept)
        .chain(name.chars().skip(letters))
        .collect()
}

fn letter(code: TypeCode) -> char {
    match code {
        TypeCode::B => 'B',
        TypeCode::L => 'L',
        TypeCode::N => 'N',
        TypeCode::S => 'S',
        TypeCode::T => 'T',
        TypeCode::R => 'R',
        TypeCode::E => 'E',
        TypeCode::V => 'V',
    }
}

fn part_code(part: Part) -> Option<TypeCode> {
    match part {
        Part::Single | Part::Type => None,
        Part::L => Some(TypeCode::L),
        Part::N => Some(TypeCode::N),
        Part::T => Some(TypeCode::T),
        Part::S => Some(TypeCode::S),
        Part::B => Some(TypeCode::B),
        Part::RTRef | Part::RRRef | Part::TRef | Part::RRef => Some(TypeCode::R),
    }
}

fn choices(field: &Field) -> Vec<TypeCode> {
    let types: Vec<TypeCode> = field
        .types
        .iter()
        .map(|t| t.code)
        .filter(|c| *c != TypeCode::E)
        .collect();
    if types.is_empty() {
        vec![TypeCode::E]
    } else {
        types
    }
}

struct Key<'a> {
    columns: Vec<&'a Column>,
    types: Vec<TypeCode>,
    composite: bool,
}

fn merge(out: &mut Vec<OldIndex>, new: OldIndex) {
    for old in out.iter_mut() {
        let (a, b) = (old.descr.fields.len(), new.descr.fields.len());
        let common = a.min(b).min(MERGE_COLUMNS);
        let same = old
            .descr
            .fields
            .iter()
            .zip(&new.descr.fields)
            .take(common)
            .all(|(x, y)| x.name == y.name);
        if !same {
            continue;
        }
        if b > a && a < MERGE_COLUMNS {
            *old = new;
            return;
        }
        if a == b || a > MERGE_COLUMNS || b > MERGE_COLUMNS || old.clustered == new.clustered {
            return;
        }
    }
    out.push(new);
}

pub(crate) fn of_table(
    t: &Table,
    owner: Option<&Table>,
    cols: &[Column],
    splitters: &[IndexField],
    mode: i64,
) -> Result<Vec<OldIndex>> {
    let by_type = mode < NAMED;
    let phys = phys_table_name(t, owner);
    if t.named_tail.is_some() {
        return Err(bad(phys, "additional indexes below mode 8.3.27".into()));
    }
    let [first, second] = &t.splitters;
    let hashed = owner.is_none() && separators_in_hash(t, mode)?.is_some();
    let marks = "@".repeat(splitters.len());
    let stem = match owner {
        Some(o) => format!("_{}_{}", cut(&o.name), cut(&t.name)),
        None => format!("_{}", cut(&t.name)),
    }
    .to_uppercase();
    let own_id = cols.iter().find(
        |c| matches!(c.origin, Origin::Field(i) if t.fields.get(i).is_some_and(|f| f.name == "ID")),
    );
    let owner_id = cols.iter().find(|c| c.origin == Origin::OwnerId);

    let mut implicit = None;
    let mut out: Vec<OldIndex> = Vec::new();
    let separated = |name: String, mut fields: Vec<IndexField>, last: &[&Column]| OldIndex {
        descr: IndexDescr {
            name: name.to_uppercase(),
            unique: !last.is_empty(),
            fields: {
                fields.extend(last.iter().map(|c| index_field(c)));
                fields
            },
        },
        clustered: true,
    };
    if owner.is_some() {
        let id = owner_id.ok_or_else(|| bad(phys.clone(), "no owner reference column".into()))?;
        let key = cols
            .iter()
            .find(|c| c.origin == Origin::KeyField)
            .ok_or_else(|| bad(phys.clone(), "no key column".into()))?;
        out.push(separated(
            format!("{stem}_IntKeyInd{marks}"),
            splitters.to_vec(),
            &[id, key],
        ));
    } else if is_own_id(t) {
        let id = own_id.ok_or_else(|| bad(phys.clone(), "no ID column".into()))?;
        if splitters.is_empty() {
            implicit = Some(OldIndex {
                descr: IndexDescr {
                    name: "_IDRREFIDX".into(),
                    unique: true,
                    fields: vec![index_field(id)],
                },
                clustered: true,
            });
        } else {
            out.push(separated(
                format!("{phys}HPK{marks}"),
                splitters.to_vec(),
                &[id],
            ));
            let names: Vec<&String> = second.iter().flatten().collect();
            if first.iter().flatten().count() != names.len() {
                let mut fields = Vec::new();
                for name in names {
                    let before = fields.len();
                    fields.extend(cols.iter().filter(|c| matches!(c.origin, Origin::Field(i) if t.fields.get(i).is_some_and(|f| f.name == *name))).map(index_field));
                    if fields.len() == before {
                        return Err(bad(
                            format!("{}.splitters[1]", t.name),
                            format!("splitter field {name} has no column"),
                        ));
                    }
                }
                let marks = "@".repeat(fields.len());
                out.push(separated(format!("{phys}PK{marks}"), fields, &[id]));
            }
        }
    }

    let mut keys: Vec<Vec<Key<'_>>> = Vec::with_capacity(t.indexes.len());
    for ix in &t.indexes {
        if !ix.included.is_empty() {
            return Err(bad(
                format!("{}.{}", t.name, ix.name),
                "included fields of an index that is not additional".into(),
            ));
        }
        let mut key: Vec<Key<'_>> = Vec::with_capacity(ix.fields.len());
        for name in &ix.fields {
            let resolved = if owner.is_some() && name == "ID" {
                owner_id.map(|c| Key {
                    columns: vec![c],
                    types: vec![TypeCode::R],
                    composite: false,
                })
            } else {
                t.fields.iter().position(|f| f.name == *name).and_then(|i| {
                    let field = t.fields.get(i)?;
                    Some(Key {
                        columns: cols
                            .iter()
                            .filter(|c| c.origin == Origin::Field(i))
                            .collect(),
                        types: choices(field),
                        composite: field.types.iter().any(|t| t.code == TypeCode::E),
                    })
                })
            };
            key.push(resolved.filter(|k| !k.columns.is_empty()).ok_or_else(|| {
                bad(
                    format!("{}.{}", t.name, ix.name),
                    format!("index field {name} is not a column of the table"),
                )
            })?);
        }
        keys.push(key);
    }
    let total = limit_variants(&mut keys, by_type)
        .ok_or_else(|| bad(phys.clone(), "too many indexes".into()))?;
    for (ix, key) in t.indexes.iter().zip(&keys) {
        let mut pick = vec![0usize; key.len()];
        loop {
            let mut fields = if hashed {
                vec![IndexField {
                    name: HASH_COLUMN.into(),
                    prefix_len: 0,
                }]
            } else {
                splitters.to_vec()
            };
            let mut letters = String::new();
            let mut clustered = ix.clustered;
            for (k, &at) in key.iter().zip(&pick) {
                let chosen = k.types.get(at).copied().unwrap_or(TypeCode::E);
                letters.push(letter(chosen));
                clustered &= !(by_type && total > 1 && k.types.len() > 1 && chosen != TypeCode::R);
                fields.extend(
                    k.columns
                        .iter()
                        .filter(|c| {
                            !by_type
                                || !k.composite
                                || part_code(c.part).is_none_or(|code| code == chosen)
                        })
                        .map(|c| index_field(c)),
                );
            }
            let mut name = format!("{stem}_{}", ix.name);
            if by_type && !letters.is_empty() {
                name = format!("{name}_{letters}");
            }
            merge(
                &mut out,
                OldIndex {
                    descr: IndexDescr {
                        name: if hashed {
                            name.to_uppercase()
                        } else {
                            format!("{}{marks}", name.to_uppercase())
                        },
                        unique: ix.unique && !hashed && (!by_type || total == 1),
                        fields,
                    },
                    clustered,
                },
            );
            if !by_type || !advance(&mut pick, key) {
                break;
            }
        }
    }
    if owner.is_none() && !splitters.is_empty() && out.is_empty() {
        out.push(separated(
            format!("{phys}HPK{marks}"),
            splitters.to_vec(),
            &[],
        ));
    }
    Ok(implicit.into_iter().chain(out).collect())
}

fn advance(pick: &mut [usize], key: &[Key<'_>]) -> bool {
    for (at, k) in pick.iter_mut().zip(key) {
        *at += 1;
        if *at < k.types.len() {
            return true;
        }
        *at = 0;
    }
    false
}

fn limit_variants(keys: &mut [Vec<Key<'_>>], by_type: bool) -> Option<usize> {
    let mut counts = vec![1usize; keys.len()];
    if keys.len() > VARIANTS_MAX {
        return None;
    }
    if by_type {
        let mut open = vec![true; keys.len()];
        let longest = keys.iter().map(Vec::len).max().unwrap_or(0);
        for position in 0..longest {
            for (i, key) in keys.iter_mut().enumerate() {
                let (Some(count), Some(open)) = (counts.get(i).copied(), open.get_mut(i)) else {
                    return None;
                };
                let Some(field) = key.get(position).filter(|_| *open) else {
                    continue;
                };
                let more = count.saturating_mul(field.types.len());
                let others: usize = counts
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, n)| n)
                    .sum();
                if others.saturating_add(more) > VARIANTS_MAX {
                    *open = false;
                    key.truncate(position);
                } else if let Some(slot) = counts.get_mut(i) {
                    *slot = more;
                }
            }
        }
    }
    for key in keys.iter_mut() {
        let mut seen: Vec<String> = Vec::with_capacity(key.len());
        key.retain(|k| {
            let name = k.columns.first().map(|c| c.name.to_uppercase());
            let fresh = name.as_ref().is_none_or(|n| !seen.contains(n));
            seen.extend(name);
            fresh
        });
    }
    Some(counts.iter().sum())
}
