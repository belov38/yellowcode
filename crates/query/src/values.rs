use crate::{QueryHost, errors};
use bsl_prim::Str;
use bsl_stdlib::{AllowedLength, AllowedSign, DateParts, TypeDescription};
use bsl_vm::{CallError, CallResult, Execution, HostError, TypeId, Value};
use query_exec::eval::{BY_TYPE, BY_VALUE, IN_ORDER, UNKNOWN_CELL};
use query_ir::{
    DateQ, NumQ, Other, ParamShape, ParamValue, QStr, QType, QValue, StrQ, TempColumn, TempSchema,
};
use std::sync::Arc;

pub struct ConvertedParam {
    pub nested: bool,
    pub value: Option<ParamValue>,
    pub shape: ParamShape,
}
fn unsupported(what: &str) -> CallError {
    HostError::not_implemented("Запрос", what).into()
}
fn type_name(ex: &Execution, ty: TypeId) -> String {
    ex.runtime().types().name(ty, bsl_vm::Lang::En).to_owned()
}
fn query_type(ex: &mut Execution, host: &dyn QueryHost, ty: TypeId) -> CallResult<QType> {
    let name = type_name(ex, ty);
    if let Some(q) = host.schema().type_by_name(&[&name]) {
        return Ok(q);
    }
    if let Some(r) = host.schema().ref_by_name(&name) {
        return Ok(QType::reference(r));
    }
    if let Some(process) = name.strip_prefix(ROUTE_POINT)
        && let Some(r) = (host.schema()).ref_by_name(&format!("BusinessProcessRef.{process}"))
    {
        return Ok(QType::other(Other::RoutePoint(r)));
    }
    match host.from_value(ex, &Value::Type(ty))? {
        Some(QValue::Type(q)) => Ok(q),
        _ => Err(unsupported("тип значения")),
    }
}
pub(crate) fn value_type(host: &dyn QueryHost, v: &QValue) -> CallResult<QType> {
    Ok(match v {
        QValue::Undefined => QType::undefined(),
        QValue::Null => QType::null_only(),
        QValue::Bool(_) => QType::boolean(),
        QValue::Number(_) => QType::num(NumQ {
            digits: 0,
            scale: 0,
            nonneg: false,
        }),
        QValue::String(_) => QType::str_(StrQ {
            len: 0,
            fixed: false,
        }),
        QValue::Date(_) => QType::date(DateQ::DateTime),
        QValue::Uuid(_) => QType::other(Other::Uuid),
        QValue::Binary(_) => QType::other(Other::Binary),
        QValue::Storage(_) => QType::other(Other::Storage),
        QValue::Type(_) => QType::other(Other::Type),
        QValue::SysEnum(t, _) => QType::other(Other::SysEnum(*t)),
        QValue::Nested(_) => QType::other(Other::QueryResult),
        QValue::PointInTime(_) => QType::other(Other::PointInTime),
        QValue::Boundary(_) => QType::other(Other::Boundary),
        QValue::Ref { table, .. } => host
            .storage()
            .ref_atoms()
            .into_iter()
            .find(|(n, _)| n == table)
            .map(|(_, r)| QType::reference(r))
            .ok_or_else(|| unsupported("неизвестный тип ссылки"))?,
    })
}
fn scalar(ex: &mut Execution, host: &dyn QueryHost, v: &Value) -> CallResult<Option<QValue>> {
    Ok(Some(match v {
        Value::Undefined => QValue::Undefined,
        Value::Null => QValue::Null,
        Value::Bool(b) => QValue::Bool(*b),
        Value::Number(n) => QValue::Number(n.clone()),
        Value::String(s) => QValue::String(QStr(s.units().into())),
        Value::Date(d) => QValue::Date(*d),
        Value::Type(t) => QValue::Type(query_type(ex, host, *t)?),
        _ => {
            if let Some(b) = bsl_stdlib::values::uuid_bytes(v) {
                QValue::Uuid(b)
            } else if let Some(b) = bsl_stdlib::values::binary_data_bytes(v) {
                QValue::Binary(b.to_vec().into())
            } else if let Some(b) = bsl_stdlib::value_storage_bytes(v) {
                QValue::Storage(b.into())
            } else if let Some(q) = system_enumeration(host, v) {
                q
            } else {
                return Ok(host.from_value(ex, v)?);
            }
        }
    }))
}
fn system_enumeration(host: &dyn QueryHost, v: &Value) -> Option<QValue> {
    let e = bsl_stdlib::enums::as_enum_value(v)?;
    let t = e.type_idx();
    let name = &platform_catalog::catalog()
        .types()
        .get(usize::from(t.0))?
        .name_en;
    let known = host.schema().type_by_name(&[name.as_str()])?;
    (known == QType::other(Other::SysEnum(t)))
        .then(|| u32::try_from(e.index()).ok())
        .flatten()
        .map(|i| QValue::SysEnum(t, i))
}
fn limit_string(ty: &mut QType, v: &Value) {
    if let Value::String(s) = v {
        ty.string = Some(StrQ {
            len: u32::try_from(s.len()).unwrap_or(u32::MAX).max(1),
            fixed: false,
        });
    }
}
const LIST_DEPTH: usize = 64;
#[derive(Clone, Copy, PartialEq)]
enum RowGives {
    First,
    All,
}
struct ListValues {
    values: Vec<QValue>,
    ty: QType,
    nested: bool,
    wide: bool,
}
impl ListValues {
    fn take(
        &mut self,
        ex: &mut Execution,
        host: &dyn QueryHost,
        items: Vec<Value>,
        row: RowGives,
        depth: usize,
    ) -> CallResult<bool> {
        if depth > LIST_DEPTH {
            return Err(unsupported("вложенность списка параметров"));
        }
        for v in items {
            ex.charge(1)?;
            if let Some(q) = scalar(ex, host, &v)? {
                if matches!(q, QValue::Storage(_)) {
                    return Ok(false);
                }
                let mut item = value_type(host, &q)?;
                limit_string(&mut item, &v);
                self.ty = self.ty.merge(&item);
                self.values.push(q);
                continue;
            }
            let (inner, of) = if let Some(items) = bsl_stdlib::array_items(&v) {
                (items, RowGives::First)
            } else if let Some(items) = bsl_stdlib::value_list_items(&v) {
                let items = items.into_iter().map(|(v, _, _)| v).collect();
                (items, RowGives::All)
            } else if let Some(cells) = bsl_stdlib::value_table_row_cells(ex, &v)? {
                self.wide |= cells.len() > 1;
                (row_values(ex, cells, row)?, RowGives::First)
            } else if type_name(ex, v.type_id()) == "ValueTable" {
                let columns = ex.get_member(&v, "Columns")?;
                let columns = columns.as_object().and_then(|c| c.iter_len(ex));
                self.wide |= columns.is_some_and(|n| n > 1);
                (table_rows(ex, &v)?, RowGives::First)
            } else {
                return self.unknown(ex, &v);
            };
            self.nested |= depth > 0;
            ex.reserve((inner.len() as u64).saturating_mul(128))?;
            if !self.take(ex, host, inner, of, depth + 1)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn unknown(&self, ex: &mut Execution, v: &Value) -> CallResult<bool> {
        let name = type_name(ex, v.type_id());
        let read = [
            "Selection",
            "TabularSection",
            "RecordSet",
            "ValueTree",
            "ValueTableIndex",
            "FormData",
            ROUTE_POINT,
        ];
        let refused = [
            "ValueTree",
            "Structure",
            "FixedStructure",
            "Map",
            "FixedMap",
            "KeyAndValue",
            "ValueListItem",
            "ValueTableColumnCollection",
            "QueryResult",
            "MetadataObjectCollection",
        ];
        let listed = |names: &[&str]| names.iter().any(|n| name.contains(n));
        if refused.contains(&name.as_str()) {
            return Ok(false);
        }
        if listed(&read) || v.as_object().is_some_and(|o| o.iter_len(ex).is_some()) {
            return Err(unsupported(&format!("элемент списка параметров: {name}")));
        }
        Ok(false)
    }
}
fn row_values(ex: &Execution, cells: Vec<Value>, row: RowGives) -> CallResult<Vec<Value>> {
    let nested = |v: &Value| {
        bsl_stdlib::array_items(v).is_some()
            || bsl_stdlib::value_list_items(v).is_some()
            || type_name(ex, v.type_id()).starts_with("ValueTable")
    };
    let is_row = |v: &Value| type_name(ex, v.type_id()) == "ValueTableRow";
    match row {
        RowGives::First => {
            let first: Vec<Value> = cells.into_iter().take(1).collect();
            match first.iter().any(nested) {
                true => Err(unsupported("список в первой ячейке строки таблицы")),
                false => Ok(first),
            }
        }
        RowGives::All if cells.iter().any(is_row) => {
            Err(unsupported("строка таблицы в ячейке строки таблицы"))
        }
        RowGives::All => Ok(cells),
    }
}
fn table_rows(ex: &mut Execution, v: &Value) -> CallResult<Vec<Value>> {
    let table = v
        .as_object()
        .ok_or_else(|| errors::internal("value table object"))?;
    let n = table
        .iter_len(ex)
        .ok_or_else(|| errors::internal("value table iterator"))?;
    ex.reserve((n as u64).saturating_mul(std::mem::size_of::<Value>() as u64))?;
    (0..n).map(|i| table.iter_get(ex, i)).collect()
}
pub fn from_value(
    ex: &mut Execution,
    host: &dyn QueryHost,
    v: &Value,
) -> CallResult<ConvertedParam> {
    ex.charge(1)?;
    if let Some(q) = scalar(ex, host, v)? {
        let mut ty = value_type(host, &q)?;
        limit_string(&mut ty, v);
        return Ok(ConvertedParam {
            nested: false,
            shape: ParamShape::Value(ty),
            value: Some(ParamValue::Value(q)),
        });
    }
    let row = bsl_stdlib::value_table_row_cells(ex, v)?.is_some();
    if row || bsl_stdlib::array_items(v).is_some() || bsl_stdlib::value_list_items(v).is_some() {
        let mut list = ListValues {
            values: Vec::new(),
            ty: QType::undefined(),
            nested: row,
            wide: false,
        };
        if !list.take(ex, host, vec![v.clone()], RowGives::All, 0)? {
            return Ok(ConvertedParam {
                nested: true,
                shape: ParamShape::Unsupported,
                value: None,
            });
        }
        let nulls = !list.values.is_empty() && list.values.iter().all(|v| *v == QValue::Null);
        if list.wide && nulls {
            return Err(unsupported(
                "список из одних NULL таблицы с несколькими колонками",
            ));
        }
        return Ok(ConvertedParam {
            nested: list.nested,
            shape: ParamShape::List(list.ty),
            value: Some(ParamValue::List(list.values)),
        });
    }
    match type_name(ex, v.type_id()).as_str() {
        "ValueTable" => return table_param(ex, host, v, v),
        "ValueTree" => {
            let rows = ex.get_member(v, "Rows")?;
            return Ok(source_only(table_param(ex, host, v, &rows)?));
        }
        _ => {}
    }
    if let Some(table) = crate::unload::as_lines(ex, v)? {
        return Ok(source_only(table_param(ex, host, &table, &table)?));
    }
    if let Some(table) = host.lines_table(ex, v)? {
        return table_param(ex, host, &table, &table);
    }
    Ok(ConvertedParam {
        nested: false,
        value: None,
        shape: if bsl_stdlib::structure_fields(v).is_some() {
            ParamShape::Structure
        } else if bsl_stdlib::type_description_of(v).is_some() {
            ParamShape::TypeDescription
        } else {
            ParamShape::Unsupported
        },
    })
}
fn source_only(mut table: ConvertedParam) -> ConvertedParam {
    if let ParamShape::Table(schema) = table.shape {
        table.shape = ParamShape::Lines(schema);
    }
    table
}
fn table_param(
    ex: &mut Execution,
    host: &dyn QueryHost,
    v: &Value,
    lines: &Value,
) -> CallResult<ConvertedParam> {
    let cols = ex.get_member(v, "Columns")?;
    let co = cols
        .as_object()
        .ok_or_else(|| errors::internal("table columns object"))?;
    let n = co
        .iter_len(ex)
        .ok_or_else(|| errors::internal("table columns iterator"))?;
    ex.reserve((n as u64).saturating_mul(256))?;
    let mut columns = Vec::with_capacity(n);
    let mut points = Vec::new();
    for i in 0..n {
        ex.charge(1)?;
        let c = co.iter_get(ex, i)?;
        let Value::String(name) = ex.get_member(&c, "Name")? else {
            return Err(errors::internal("column name"));
        };
        let td = ex.get_member(&c, "ValueType")?;
        let td = bsl_stdlib::type_description_of(&td)
            .ok_or_else(|| errors::internal("column type description"))?;
        let ty = if selectable(ex, host, &td) {
            Some(description_type(ex, host, &td)?)
        } else {
            None
        };
        if only_route_point(ex, &td) {
            points.push(i);
        }
        columns.push(TempColumn {
            name: name.to_string_lossy(),
            ty,
            unknown: false,
            stored: None,
            role: None,
        });
    }
    let o = lines
        .as_object()
        .ok_or_else(|| errors::internal("value table object"))?;
    let n = o
        .iter_len(ex)
        .ok_or_else(|| errors::internal("value table iterator"))?;
    ex.reserve(
        (n as u64).saturating_mul(
            (columns.len() as u64)
                .saturating_mul(128)
                .saturating_add(24),
        ),
    )?;
    let mut rows = Vec::with_capacity(n);
    for i in 0..n {
        let row = o.iter_get(ex, i)?;
        let mut cells = Vec::with_capacity(columns.len());
        for j in 0..columns.len() {
            ex.charge(1)?;
            let v = ex.index_get(&row, &Value::from(j as i64))?;
            let untyped = columns.get(j).is_some_and(|c| c.ty.is_none());
            cells.push(match scalar(ex, host, &v) {
                Ok(Some(QValue::Undefined)) if points.contains(&j) => empty_point(),
                Ok(Some(
                    q @ (QValue::PointInTime(_) | QValue::Boundary(_) | QValue::Nested(_)),
                )) if untyped => opaque_cell(ex, &v, Some(&q))?,
                Ok(Some(cell)) => cell,
                Ok(None) if untyped || type_name(ex, v.type_id()).starts_with(ROUTE_POINT) => {
                    opaque_cell(ex, &v, None)?
                }
                Ok(None) => return Err(unsupported("значение ячейки таблицы параметра")),
                Err(CallError::Host(_)) if untyped && matches!(v, Value::Type(_)) => {
                    opaque_cell(ex, &v, None)?
                }
                Err(e) => return Err(e),
            });
        }
        rows.push(cells);
    }
    Ok(ConvertedParam {
        nested: false,
        shape: ParamShape::Table(Arc::new(TempSchema {
            name: String::new(),
            columns: columns.clone(),
            open: false,
        })),
        value: Some(ParamValue::Table { columns, rows }),
    })
}
fn opaque_cell(ex: &mut Execution, v: &Value, known: Option<&QValue>) -> CallResult<QValue> {
    let name = type_name(ex, v.type_id());
    let told_by = match (v, known) {
        (_, Some(QValue::PointInTime(m))) => {
            let mut by = m.date.ticks().to_be_bytes().to_vec();
            if let Some((table, id)) = &m.reference {
                by.extend(table.to_be_bytes());
                by.extend(id);
            }
            Some(by)
        }
        (Value::Type(t), _) => Some(type_name(ex, *t).into_bytes()),
        _ if name.starts_with(ROUTE_POINT) => {
            let Value::String(name) = ex.get_member(v, "Name")? else {
                return Err(errors::internal("route point name"));
            };
            Some(name.to_string_lossy().into_bytes())
        }
        _ => None,
    };
    let mark = match (&told_by, known) {
        (None, _) => BY_TYPE,
        (_, Some(QValue::PointInTime(_))) => IN_ORDER,
        _ => BY_VALUE,
    };
    let told_by = told_by.unwrap_or_default();
    Ok(QValue::Storage(
        [UNKNOWN_CELL, &[mark], name.as_bytes(), b"\0", &told_by]
            .concat()
            .into(),
    ))
}
fn empty_point() -> QValue {
    QValue::Storage(
        [UNKNOWN_CELL, &[BY_VALUE], ROUTE_POINT.as_bytes()]
            .concat()
            .into(),
    )
}
const ROUTE_POINT: &str = "BusinessProcessRoutePointRef.";
fn only_route_point(ex: &Execution, td: &TypeDescription) -> bool {
    matches!(td.types(), [t] if type_name(ex, *t).starts_with(ROUTE_POINT))
}
fn selectable(ex: &Execution, host: &dyn QueryHost, td: &TypeDescription) -> bool {
    let schema = host.schema();
    let mut values = false;
    let taken = td.types().iter().all(|t| {
        let name = type_name(ex, *t);
        if matches!(name.as_str(), "Null" | "Undefined") {
            return true;
        }
        values = true;
        if name.starts_with(ROUTE_POINT) {
            return !only_route_point(ex, td);
        }
        let known = schema.type_by_name(&[&name]).or_else(|| {
            let r = schema.ref_by_name(&name)?;
            Some(QType::reference(r))
        });
        known.is_some_and(|q| {
            !q.others.iter().any(|o| {
                !matches!(
                    o,
                    Other::Uuid | Other::Binary | Other::Storage | Other::SysEnum(_)
                )
            })
        })
    });
    taken && values
}
fn description_type(
    ex: &mut Execution,
    host: &dyn QueryHost,
    td: &TypeDescription,
) -> CallResult<QType> {
    let mut q = QType::undefined();
    for t in td.types() {
        q = q.merge(&query_type(ex, host, *t)?);
    }
    if q.number.is_some() {
        let n = td.number();
        q.number = Some(NumQ {
            digits: u8::try_from(n.digits).map_err(|_| unsupported("числовой квалификатор"))?,
            scale: u8::try_from(n.fraction).map_err(|_| unsupported("числовой квалификатор"))?,
            nonneg: n.sign == AllowedSign::Nonnegative,
        });
    }
    if q.string.is_some() {
        let s = td.string();
        q.string = Some(StrQ {
            len: s.length,
            fixed: s.allowed == AllowedLength::Fixed,
        });
    }
    if q.date.is_some() {
        q.date = Some(match td.date().parts {
            DateParts::Date => DateQ::Date,
            DateParts::Time => DateQ::Time,
            DateParts::DateTime => DateQ::DateTime,
        });
    }
    Ok(q)
}
fn platform_type(ex: &Execution, name: &str) -> CallResult<Value> {
    ex.runtime()
        .types()
        .by_name(name)
        .map(Value::Type)
        .ok_or_else(|| errors::internal("missing catalog type"))
}
pub fn to_column_value(
    ex: &mut Execution,
    host: &dyn QueryHost,
    v: &QValue,
    ty: &QType,
) -> CallResult<Value> {
    if let QValue::Binary(b) = v
        && !b.is_empty()
        && ty.others == [Other::TypeDescription]
        && ty.refs.is_empty()
    {
        let storage = bsl_stdlib::value_storage_from_bytes(std::sync::Arc::from(&b[..]));
        let kept = ex.call_method(&storage, "Получить", &mut [], true);
        if let Ok(out) = kept
            && bsl_stdlib::type_description_of(&out).is_some()
        {
            return Ok(out);
        }
    }
    to_value(ex, host, v)
}

pub fn to_value(ex: &mut Execution, host: &dyn QueryHost, v: &QValue) -> CallResult<Value> {
    ex.charge(1)?;
    Ok(match v {
        QValue::Undefined => Value::Undefined,
        QValue::Null => Value::Null,
        QValue::Bool(b) => Value::Bool(*b),
        QValue::Number(n) => Value::Number(n.clone()),
        QValue::String(s) => Value::String(Str::from_units(&s.0)),
        QValue::Date(d) => Value::Date(*d),
        QValue::Uuid(b) => bsl_stdlib::values::new_uuid(*b),
        QValue::Binary(b) => bsl_stdlib::values::new_binary_data(b.to_vec()),
        QValue::Type(t) => {
            let name = if t == &QType::undefined() {
                Some("Undefined")
            } else if t.null {
                Some("Null")
            } else if t.boolean {
                Some("Boolean")
            } else if t.number.is_some() {
                Some("Number")
            } else if t.string.is_some() {
                Some("String")
            } else if t.date.is_some() {
                Some("Date")
            } else {
                t.others.first().and_then(|o| match o {
                    Other::Uuid => Some("UUID"),
                    Other::Binary => Some("BinaryData"),
                    Other::Storage => Some("ValueStorage"),
                    Other::Type => Some("Type"),
                    Other::QueryResult => Some("QueryResult"),
                    Other::ValueTable => Some("ValueTable"),
                    Other::TypeDescription => Some("TypeDescription"),
                    _ => None,
                })
            };
            if let Some(name) = name {
                platform_type(ex, name)?
            } else {
                host.to_value(ex, v)?
            }
        }
        QValue::Nested(n) => crate::result_obj::new(ex, host, &n.columns, &n.rows)?,
        QValue::Storage(b) if b.starts_with(UNKNOWN_CELL) => {
            return Err(unsupported("значение ячейки таблицы параметра"));
        }
        _ => host.to_value(ex, v)?,
    })
}
