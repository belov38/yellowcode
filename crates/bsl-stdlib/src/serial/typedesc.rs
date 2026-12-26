use super::codec::{InternalReader, InternalWriter, ValueCodec};
use super::kind::{guid_text, parse_guid, type_by_guid, type_guid};
use crate::typedesc::{
    AllowedLength, AllowedSign, BinaryQualifiers, DateParts, DateQualifiers, NS_CONFIG,
    NumberQualifiers, StringQualifiers, TypeDescription, UNKNOWN, idx, new_type_description,
    with_type_sets,
};
use brace::Node;
use bsl_vm::{Exception, Execution, ObjRef, TypeId, TypeIdx, Value};
use std::{mem::size_of, sync::Arc};

pub(super) fn legacy_xml_supported(td: &TypeDescription) -> bool {
    td.types() == [TypeId::NUMBER] && td.number() == NumberQualifiers::default()
}

pub(super) fn write_legacy_xml_body(
    ex: &mut Execution,
    writer: &mut crate::xml::XmlWriterState,
) -> bsl_vm::CallResult<()> {
    writer.start_element(ex, "Types", Some(crate::xml::NS_DATA))?;
    writer.namespace(ex, "p1", crate::xml::NS_XS)?;
    writer.start_element(ex, "Type", Some(crate::xml::NS_DATA))?;
    writer.text(ex, "p1:decimal")?;
    writer.end_element(ex)?;
    writer.end_element(ex)
}

struct Description;

pub(super) fn codecs() -> Vec<(TypeIdx, Arc<dyn ValueCodec>)> {
    vec![(idx("TypeDescription"), Arc::new(Description))]
}

impl ValueCodec for Description {
    fn internal_write(
        &self,
        ex: &mut Execution,
        value: &ObjRef,
        writer: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(td) = value.as_any().downcast_ref::<TypeDescription>() else {
            return Ok(None);
        };
        let mut sets = set_guids(ex, td);
        let (types, (number, string, date, binary)) = if sets.len() == td.sets().len() {
            (td.written_types(), td.written_qualifiers())
        } else {
            sets.clear();
            (td.types(), td.qualifiers())
        };
        let count = types.len().saturating_add(sets.len()).saturating_add(1);
        writer.account(ex, count as u64 * size_of::<Node>() as u64)?;
        let mut pattern = Vec::new();
        pattern
            .try_reserve_exact(count)
            .map_err(|_| ex.out_of_memory())?;
        pattern.push(Node::str("Pattern"));
        let mut sets = sets.into_iter().peekable();
        for &ty in types {
            while let Some(set) =
                sets.next_if(|set| type_guid(ex, ty).is_none_or(|of_type| *set < of_type))
            {
                writer.account(ex, 256)?;
                pattern.push(set_node(&set));
            }
            if ty == TypeId::UNDEFINED {
                continue;
            }
            writer.account(ex, 256)?;
            let fields = match ty {
                TypeId::BOOL => vec![Node::str("B")],
                TypeId::NULL => vec![Node::str("L")],
                TypeId::TYPE => vec![Node::str("T")],
                TypeId::NUMBER => {
                    let q = number.unwrap_or_default();
                    if q == NumberQualifiers::default() {
                        vec![Node::str("N")]
                    } else {
                        vec![
                            Node::str("N"),
                            Node::int(i64::from(q.digits)),
                            Node::int(i64::from(q.fraction)),
                            Node::int(i64::from(q.sign == AllowedSign::Nonnegative)),
                        ]
                    }
                }
                TypeId::STRING => {
                    let q = string.unwrap_or_default();
                    length_fields("S", q.length, q.allowed)
                }
                TypeId::DATE => match date.unwrap_or_default().parts {
                    DateParts::DateTime => vec![Node::str("D")],
                    DateParts::Date => vec![Node::str("D"), Node::str("D")],
                    DateParts::Time => vec![Node::str("D"), Node::str("T")],
                },
                _ if ty == TypeId::of_catalog(idx("BinaryData")) => {
                    let q = binary.unwrap_or_default();
                    length_fields("R", q.length, q.allowed)
                }
                _ => {
                    let Some(guid) = type_guid(ex, ty) else {
                        return Ok(None);
                    };
                    vec![Node::str("#"), Node::Atom(guid_text(&guid))]
                }
            };
            pattern.push(Node::List(fields));
        }
        for set in sets {
            writer.account(ex, 256)?;
            pattern.push(set_node(&set));
        }
        Ok(Some(vec![Node::List(pattern)]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        data: &[Node],
        reader: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let [Node::List(pattern)] = data else {
            return Err(reader.format_error(ex));
        };
        let Some((tag, entries)) = pattern.split_first() else {
            return Err(reader.format_error(ex));
        };
        if tag.as_str() != Some("Pattern") {
            return Err(reader.format_error(ex));
        }
        ex.charge(entries.len() as u64)?;
        ex.reserve(
            (entries.len() as u64)
                .saturating_mul(4 * size_of::<TypeId>() as u64)
                .saturating_add(crate::collections::retained_rc_size::<TypeDescription>()),
        )?;
        let mut types = Vec::new();
        types
            .try_reserve_exact(entries.len())
            .map_err(|_| ex.out_of_memory())?;
        let mut number = None;
        let mut string = None;
        let mut date = None;
        let mut binary = None;
        let mut sets = Vec::new();
        for entry in entries {
            let Some(fields) = entry.as_list() else {
                return Err(reader.format_error(ex));
            };
            let Some((tag, qualifiers)) = fields.split_first() else {
                return Err(reader.format_error(ex));
            };
            let ty = match tag.as_str() {
                Some("B") if qualifiers.is_empty() => TypeId::BOOL,
                Some("L") if qualifiers.is_empty() => TypeId::NULL,
                Some("T") if qualifiers.is_empty() => TypeId::TYPE,
                Some("N") => {
                    number = Some(read_number(qualifiers).ok_or_else(|| reader.format_error(ex))?);
                    TypeId::NUMBER
                }
                Some("S") => {
                    let (length, allowed) =
                        read_length(qualifiers).ok_or_else(|| reader.format_error(ex))?;
                    string = Some(StringQualifiers { length, allowed });
                    TypeId::STRING
                }
                Some("R") => {
                    let (length, allowed) =
                        read_length(qualifiers).ok_or_else(|| reader.format_error(ex))?;
                    binary = Some(BinaryQualifiers { length, allowed });
                    TypeId::of_catalog(idx("BinaryData"))
                }
                Some("D") => {
                    let parts = match qualifiers {
                        [] => DateParts::DateTime,
                        [part] if part.as_str() == Some("D") => DateParts::Date,
                        [part] if part.as_str() == Some("T") => DateParts::Time,
                        _ => return Err(reader.format_error(ex)),
                    };
                    date = Some(DateQualifiers { parts });
                    TypeId::DATE
                }
                Some("#") => {
                    let [guid] = qualifiers else {
                        return Err(reader.format_error(ex));
                    };
                    let guid = guid
                        .as_atom()
                        .filter(|text| text.len() == 36)
                        .and_then(parse_guid)
                        .ok_or_else(|| reader.format_error(ex))?;
                    match type_by_guid(ex, &guid) {
                        Some(ty) => ty,
                        None => {
                            sets.push(set_by_guid(ex, &guid));
                            continue;
                        }
                    }
                }
                _ => return Err(reader.format_error(ex)),
            };
            types.push(ty);
        }
        let n = types.len() as u64;
        ex.charge(n.saturating_mul(u64::from(n.max(1).ilog2()) + 1))?;
        Ok(new_type_description(with_type_sets(
            ex,
            types,
            sets,
            (number, string, date, binary),
        )?))
    }
}

fn set_guids(ex: &Execution, td: &TypeDescription) -> Vec<[u8; 16]> {
    if td.sets().is_empty() {
        return Vec::new();
    }
    let app = ex.runtime().app();
    let prefix = format!("{{{NS_CONFIG}}}");
    let guid = |clark: &String| match clark.strip_prefix(UNKNOWN) {
        Some(text) => parse_guid(text),
        None => app
            .serializer()?
            .type_set_guid(clark.strip_prefix(&prefix)?),
    };
    let mut out: Vec<[u8; 16]> = td.sets().iter().filter_map(guid).collect();
    out.sort_unstable();
    out
}

fn set_by_guid(ex: &Execution, guid: &[u8; 16]) -> String {
    let app = ex.runtime().app();
    let known = app.serializer().and_then(|s| s.type_set_by_guid(guid));
    match known {
        Some(local) => format!("{{{NS_CONFIG}}}{local}"),
        None => format!("{UNKNOWN}{}", guid_text(guid)),
    }
}

fn set_node(guid: &[u8; 16]) -> Node {
    Node::List(vec![Node::str("#"), Node::Atom(guid_text(guid))])
}

fn length_fields(tag: &str, length: u32, allowed: AllowedLength) -> Vec<Node> {
    if length == 0 && allowed == AllowedLength::Variable {
        vec![Node::str(tag)]
    } else {
        vec![
            Node::str(tag),
            Node::int(i64::from(length)),
            Node::int(i64::from(allowed == AllowedLength::Variable)),
        ]
    }
}

fn read_u32(node: &Node) -> Option<u32> {
    let text = node.as_atom()?;
    (text.len() <= 10).then_some(())?;
    text.parse().ok()
}

fn read_number(fields: &[Node]) -> Option<NumberQualifiers> {
    if fields.is_empty() {
        return Some(NumberQualifiers::default());
    }
    let [digits, fraction, sign] = fields else {
        return None;
    };
    let digits = read_u32(digits)?;
    let fraction = read_u32(fraction)?;
    if digits > 64 || fraction > digits {
        return None;
    }
    let sign = match sign.as_atom()? {
        "0" => AllowedSign::Any,
        "1" => AllowedSign::Nonnegative,
        _ => return None,
    };
    Some(NumberQualifiers {
        digits,
        fraction,
        sign,
    })
}

fn read_length(fields: &[Node]) -> Option<(u32, AllowedLength)> {
    if fields.is_empty() {
        return Some((0, AllowedLength::Variable));
    }
    let [length, allowed] = fields else {
        return None;
    };
    let allowed = match allowed.as_atom()? {
        "0" => AllowedLength::Fixed,
        "1" => AllowedLength::Variable,
        _ => return None,
    };
    Some((read_u32(length)?, allowed))
}
