use super::codec::{InternalReader, InternalWriter, ValueCodec};
use crate::values::range::raw_range;
use brace::Node;
use bsl_vm::{Exception, Execution, HostError, ObjRef, Value};
use platform_catalog::TypeIdx;
use std::sync::Arc;

struct RangeCodec;

pub(super) fn codecs() -> Vec<(TypeIdx, Arc<dyn ValueCodec>)> {
    vec![(crate::typedesc::idx("Range"), Arc::new(RangeCodec))]
}

fn unsupported(ex: &mut Execution, operation: &str) -> Exception {
    ex.error(HostError::not_implemented("Диапазон", operation))
}

impl ValueCodec for RangeCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        value: &ObjRef,
        writer: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        writer.account(ex, 512)?;
        let Some((start, end)) = crate::values::range_bounds(&Value::Object(value.clone())) else {
            return Err(unsupported(ex, "Внутренняя запись"));
        };
        let size = match (&start, &end) {
            (Value::Number(a), Value::Number(b)) => {
                a.size_hint_limbs().saturating_add(b.size_hint_limbs())
            }
            (Value::Undefined, Value::Number(b)) => b.size_hint_limbs(),
            (Value::Date(_), Value::Date(_)) => 0,
            _ => {
                return Err(unsupported(
                    ex,
                    "Внутренняя запись: такие границы не наблюдались",
                ));
            }
        };
        writer.account(ex, size.saturating_mul(64).saturating_add(256))?;
        let start = writer.write_value(ex, &start)?;
        let end = writer.write_value(ex, &end)?;
        Ok(Some(vec![Node::List(vec![Node::int(0), start, end])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        reader: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let [Node::List(parts)] = items else {
            return Err(reader.format_error(ex));
        };
        let [Node::Atom(version), start, end] = parts.as_slice() else {
            return Err(reader.format_error(ex));
        };
        if version != "0" {
            return Err(reader.format_error(ex));
        }
        let tag = |n: &Node| match n.as_list() {
            Some([Node::Str(t)]) if t == "U" => Some("U"),
            Some([Node::Str(t), Node::Atom(_)]) if t == "N" => Some("N"),
            Some([Node::Str(t), Node::Atom(_)]) if t == "D" => Some("D"),
            _ => None,
        };
        let pair = (tag(start), tag(end));
        if !matches!(
            pair,
            (Some("N"), Some("N")) | (Some("U"), Some("N")) | (Some("D"), Some("D"))
        ) {
            return Err(unsupported(
                ex,
                "Внутреннее чтение: такие границы не наблюдались",
            ));
        }
        let start = reader.read_value(ex, start)?;
        let end = reader.read_value(ex, end)?;
        if let (Value::Date(a), Value::Date(b)) = (&start, &end)
            && a > b
        {
            return Err(unsupported(
                ex,
                "Внутреннее чтение: даты в обратном порядке",
            ));
        }
        Ok(raw_range(start, end))
    }
}
