use crate::Application;
use crate::model::{ObjId, ObjKind};
use crate::recordset::text;
use crate::separation_mode::session_param_of;
use crate::session::{call_ctx, read_session_param};
use crate::values::refs::as_ref;
use bsl_prim::fold_name;
use bsl_vm::{CallResult, Execution, Value};
use ibschema::DateTime;
use ibschema::Numeric;
use ibschema::fields::FieldValue;
use ibschema::logical::{TypeCode, VAR};
use ibschema::names::purpose;
use ibschema::storage::{FieldInfo, StorageMap, TableId, TableInfo};
use ibschema::values::{RefId, Uuid16};
use md_model::{MdKind, MdObject};

#[derive(Clone, Debug)]
struct ConfigSep {
    md: Uuid16,
    separate_extensions: bool,
    cond_off: bool,
    strictly_used: bool,
    session_val: Option<FieldValue>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SepCtx {
    seps: Vec<ConfigSep>,
}

impl SepCtx {
    pub(crate) fn capture(app: &Application, ex: &mut Execution) -> CallResult<Self> {
        let model = app.model();
        let map = app.store().storage();
        let area = app.options().area();
        let has_call = call_ctx(ex).is_some();
        let app_arc = app.arc();

        let mut seps = Vec::new();
        for ca in model
            .config
            .objects
            .iter()
            .filter(|o| o.kind == MdKind::CommonAttribute)
            .filter(|o| text(o, "DataSeparation") == Some("Separate"))
        {
            let separate_extensions =
                text(ca, "ConfigurationExtensionsSeparation") == Some("Separate");
            let cond_off = is_conditionally_off(app, ex, ca)?;
            let area_val = area.and_then(|scope| area_value_for(map, scope, ca.id));

            let (strictly_used, session_val) = if cond_off {
                (false, None)
            } else {
                let session_use = if has_call
                    && let Some(arc) = &app_arc
                    && let Some(use_param) = session_param_of(ca, "DataSeparationUse")
                {
                    match read_session_param(arc, ex, &use_param)? {
                        Some(Value::Bool(b)) => Some(b),
                        _ => None,
                    }
                } else {
                    None
                };

                if session_use == Some(true) {
                    let val = if let Some(arc) = &app_arc
                        && let Some(val_param) = session_param_of(ca, "DataSeparationValue")
                    {
                        match read_session_param(arc, ex, &val_param) {
                            Ok(Some(v)) => bsl_to_field_value(app, &v),
                            Ok(None) | Err(_) => None,
                        }
                    } else {
                        None
                    };
                    (true, val.or(area_val))
                } else if let Some(v) = area_val {
                    (true, Some(v))
                } else {
                    (false, None)
                }
            };

            seps.push(ConfigSep {
                md: ca.id,
                separate_extensions,
                cond_off,
                strictly_used,
                session_val,
            });
        }
        Ok(Self { seps })
    }

    pub(crate) fn all_unused_in_session(&self) -> bool {
        self.seps.iter().all(|s| !s.strictly_used)
    }

    fn find(&self, ca_id: Uuid16) -> Option<&ConfigSep> {
        self.seps.iter().find(|s| s.md == ca_id)
    }

    pub(crate) fn settings_value(
        &self,
        app: &Application,
        obj: ObjId,
        fi: &FieldInfo,
    ) -> Result<FieldValue, String> {
        let map = app.store().storage();
        let Some(ca) = resolve_ca(app, map, fi) else {
            return Err(format!("неизвестный разделитель {}", fi.name));
        };
        if !obj_uses_independent(app, obj, ca) {
            return Ok(FieldValue::Null);
        }
        match self.find(ca.id) {
            Some(s) if s.cond_off => empty_value(map, fi),
            Some(s) if s.strictly_used => match &s.session_val {
                Some(v) => Ok(v.clone()),
                None => empty_value(map, fi),
            },
            _ => Ok(FieldValue::Null),
        }
    }

    pub(crate) fn ext_meta_value(
        &self,
        app: &Application,
        obj: ObjId,
        fi: &FieldInfo,
    ) -> Result<FieldValue, String> {
        let map = app.store().storage();
        let Some(ca) = resolve_ca(app, map, fi) else {
            return Err(format!("неизвестный разделитель {}", fi.name));
        };
        if !obj_uses_independent(app, obj, ca) {
            return Ok(FieldValue::Null);
        }
        match self.find(ca.id) {
            Some(s) if s.strictly_used && s.separate_extensions => match &s.session_val {
                Some(v) => Ok(v.clone()),
                None => empty_value(map, fi),
            },
            _ => Ok(FieldValue::Null),
        }
    }

    pub(crate) fn header_separators(
        &self,
        app: &Application,
        obj: ObjId,
        main: &TableInfo,
    ) -> Result<Vec<(Uuid16, usize, FieldValue)>, String> {
        let map = app.store().storage();
        let config = &app.model().config;
        let mut out = Vec::new();
        for s in &self.seps {
            let Some(column) = main.separators.iter().find(|c| c.common_attribute == s.md) else {
                continue;
            };
            let Some(ca) = config.object(s.md) else {
                continue;
            };
            if !obj_uses_independent(app, obj, ca) {
                continue;
            }
            let at = usize::from(column.field.0);
            let fi = main
                .fields
                .get(at)
                .ok_or_else(|| format!("поле разделителя {}", ca.name))?;
            let value = if s.cond_off {
                empty_value(map, fi)?
            } else if s.strictly_used {
                match &s.session_val {
                    Some(v) => v.clone(),
                    None => empty_value(map, fi)?,
                }
            } else {
                continue;
            };
            out.push((s.md, at, value));
        }
        Ok(out)
    }

    pub(crate) fn queue_value(
        &self,
        app: &Application,
        fi: &FieldInfo,
    ) -> Result<FieldValue, String> {
        let map = app.store().storage();
        let Some(ca) = resolve_ca(app, map, fi) else {
            return Err(format!("неизвестный разделитель {}", fi.name));
        };
        match self.find(ca.id) {
            Some(s) if s.cond_off => empty_value(map, fi),
            Some(s) if s.strictly_used => match &s.session_val {
                Some(v) => Ok(v.clone()),
                None => empty_value(map, fi),
            },
            _ => Ok(FieldValue::Null),
        }
    }

    pub(crate) fn latest_filter_value(
        &self,
        app: &Application,
        obj: ObjId,
        fi: &FieldInfo,
    ) -> Result<Option<FieldValue>, String> {
        let map = app.store().storage();
        let Some(ca) = resolve_ca(app, map, fi) else {
            return Err(format!("неизвестный разделитель {}", fi.name));
        };
        if !obj_uses_independent(app, obj, ca) {
            return Ok(None);
        }
        match self.find(ca.id) {
            Some(s) if s.cond_off => Ok(Some(empty_value(map, fi)?)),
            Some(s) if s.strictly_used => match &s.session_val {
                Some(v) => Ok(Some(v.clone())),
                None => Ok(Some(empty_value(map, fi)?)),
            },
            _ => Ok(None),
        }
    }
}

pub(crate) fn is_conditionally_off(
    app: &Application,
    ex: &mut Execution,
    ca: &MdObject,
) -> CallResult<bool> {
    let cond = match ca.prop("ConditionalSeparation") {
        Some(md_model::Value::Text(t)) => t.as_str(),
        Some(md_model::Value::Ref(r)) => r.name.as_str(),
        _ => return Ok(false),
    };
    let Some(name) = cond.strip_prefix("Constant.") else {
        return Ok(false);
    };
    let folded = fold_name(name);
    let Some(obj) = app
        .model()
        .objects
        .iter()
        .position(|o| o.kind == ObjKind::Constant && fold_name(&o.name) == folded)
        .and_then(|i| u32::try_from(i).ok())
        .map(ObjId)
    else {
        return Ok(false);
    };
    Ok(matches!(
        crate::managers::constants::read_value(
            ex,
            app,
            obj,
            crate::managers::constants::Reader::Service
        )?,
        Value::Bool(false)
    ))
}

fn area_value_for(
    map: &StorageMap,
    scope: &crate::ReadOnlyScope,
    ca_id: Uuid16,
) -> Option<FieldValue> {
    for ti in map.tables() {
        let Some(pos) = ti
            .separators
            .iter()
            .position(|s| s.common_attribute == ca_id)
        else {
            continue;
        };
        if let Ok(vals) = scope.area(ti) {
            return vals.into_iter().nth(pos);
        }
    }
    None
}

fn bsl_to_field_value(app: &Application, v: &Value) -> Option<FieldValue> {
    match v {
        Value::Bool(b) => Some(FieldValue::Bool(*b)),
        Value::Number(n) => Numeric::parse(&n.to_xml_string()).map(FieldValue::Number),
        Value::String(s) => Some(FieldValue::String(s.to_string_lossy())),
        Value::Date(d) => {
            if d.ticks() == 0 {
                Some(FieldValue::Date(DateTime::EMPTY))
            } else {
                u64::try_from(d.ticks())
                    .ok()
                    .and_then(|t| ibschema::values::datetime_from_ticks(t).ok())
                    .map(FieldValue::Date)
            }
        }
        Value::Object(_) => {
            if let Some(r) = as_ref(v) {
                let table = app.model().storage_of(r.obj)?.ref_number?;
                return Some(FieldValue::Ref { table, id: r.id });
            }
            bsl_stdlib::values::uuid_bytes(v).map(|b| FieldValue::Uuid(Uuid16::from_bytes(b)))
        }
        _ => None,
    }
}

pub(crate) fn is_sep_field(fi: &FieldInfo) -> bool {
    if fi.md_name.starts_with("CommonAttribute.") {
        return true;
    }
    fi.name
        .strip_prefix(purpose::FLD)
        .is_some_and(|tail| !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()))
}

pub(crate) fn sep_fields(ti: &TableInfo) -> Vec<usize> {
    ti.fields
        .iter()
        .enumerate()
        .filter(|(_, f)| is_sep_field(f))
        .map(|(i, _)| i)
        .collect()
}

pub(crate) fn resolve_ca<'a>(
    app: &'a Application,
    map: &StorageMap,
    fi: &FieldInfo,
) -> Option<&'a MdObject> {
    let config = &app.model().config;
    if let Some(name) = fi.md_name.strip_prefix("CommonAttribute.") {
        let folded = fold_name(name);
        if let Some(ca) = config
            .objects
            .iter()
            .filter(|o| o.kind == MdKind::CommonAttribute)
            .find(|o| fold_name(&o.name) == folded)
        {
            return Some(ca);
        }
    }
    for ti in map.tables() {
        for sep in &ti.separators {
            if ti.field(sep.field).is_some_and(|f| f.name == fi.name)
                && !sep.common_attribute.is_nil()
                && let Some(ca) = config.object(sep.common_attribute)
            {
                return Some(ca);
            }
        }
    }
    None
}

pub(crate) fn obj_uses_independent(app: &Application, obj: ObjId, ca: &MdObject) -> bool {
    let model = app.model();
    let def = model.obj(obj);
    let Some(md_obj) = model.config.object(def.md) else {
        return false;
    };
    let full = format!("{}.{}", md_obj.kind.as_str(), md_obj.name);
    let applied = match model
        .storage_of(obj)
        .and_then(|st| app.store().storage().try_table(st.main))
    {
        Some(main) => main.separators.iter().any(|s| s.common_attribute == ca.id),
        None => crate::recordset::applies(ca, &full),
    };
    if !applied {
        return false;
    }
    if let Some(md_model::Value::Xml(content)) = ca.prop("Content") {
        for item in content.children.iter().filter(|c| c.name == "xr:Item") {
            let part = |name: &str| {
                item.children
                    .iter()
                    .find(|c| c.name == name)
                    .and_then(|c| c.text.as_deref())
            };
            if part("xr:Metadata") == Some(full.as_str()) {
                match part("xr:SeparatedDataUse") {
                    Some("Independently") => return true,
                    Some("IndependentlyAndSimultaneously") => return false,
                    _ => break,
                }
            }
        }
    }
    text(ca, "SeparatedDataUse").is_none_or(|u| u == "Independently")
}

pub(crate) fn empty_value(map: &StorageMap, fi: &FieldInfo) -> Result<FieldValue, String> {
    let [t] = fi.types.as_slice() else {
        return Err(format!("составной тип разделителя {}", fi.name));
    };
    match t.code {
        TypeCode::N => Ok(FieldValue::Number(Numeric::from_i64(0))),
        TypeCode::L => Ok(FieldValue::Bool(false)),
        TypeCode::T => Ok(FieldValue::Date(DateTime::EMPTY)),
        TypeCode::S => {
            let fixed = t.length & VAR == 0 && t.length > 0;
            Ok(FieldValue::String(if fixed {
                " ".repeat(usize::try_from(t.length).unwrap_or(0))
            } else {
                String::new()
            }))
        }
        TypeCode::R => {
            let table = map
                .table_by_name(&t.ref_table)
                .map(|id| map.table(id).number)
                .ok_or_else(|| format!("таблица ссылки разделителя {}", fi.name))?;
            Ok(FieldValue::Ref {
                table,
                id: RefId::NIL,
            })
        }
        TypeCode::B if t.length == 16 => Ok(FieldValue::Uuid(Uuid16::NIL)),
        other => Err(format!("тип разделителя {} ({other:?})", fi.name)),
    }
}

pub(crate) fn same_cell(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(x), FieldValue::Number(y)) => x.eq_value(y),
        (FieldValue::String(x), FieldValue::String(y)) => x.trim_end() == y.trim_end(),
        (x, y) => x == y,
    }
}

pub(crate) fn latest_versions_table(
    app: &Application,
    obj: ObjId,
) -> Result<(TableId, &TableInfo), String> {
    let map = app.store().storage();
    let st = app
        .model()
        .storage_of(obj)
        .ok_or_else(|| "нет таблицы объекта".to_string())?;
    let main = map
        .try_table(st.main)
        .ok_or_else(|| "нет таблицы объекта".to_string())?;
    let want: Vec<&str> = main
        .separators
        .iter()
        .filter_map(|s| main.field(s.field).map(|f| f.name.as_str()))
        .collect();
    if want.is_empty() {
        return map
            .table_by_name(purpose::DATA_HISTORY_LATEST_VERSIONS)
            .and_then(|t| map.try_table(t).map(|ti| (t, ti)))
            .ok_or_else(|| format!("нет таблицы {}", purpose::DATA_HISTORY_LATEST_VERSIONS));
    }
    let prefix = purpose::DATA_HISTORY_LATEST_VERSIONS;
    for (i, ti) in map.tables().iter().enumerate() {
        if !ti
            .logical
            .get(..prefix.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
        {
            continue;
        }
        if ti.separators.len() != want.len() {
            continue;
        }
        if want.iter().all(|fld| ti.field_by_name(fld).is_some()) {
            let id = u32::try_from(i)
                .map(TableId)
                .map_err(|_| "номер таблицы последних версий".to_string())?;
            return Ok((id, ti));
        }
    }
    Err("Не найдена таблица последних версий данных".to_string())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn pick_actual_metadata(
    app: &Application,
    obj: ObjId,
    sep: &SepCtx,
    meta_ti: &TableInfo,
    sep_cols: &[usize],
    is_settings_col: Option<usize>,
    is_ext_col: Option<usize>,
    rows: &[ibschema::Row],
    dup_err: &str,
) -> Result<(bool, usize), String> {
    let settings_expected: Vec<FieldValue> = sep_cols
        .iter()
        .map(|&col| {
            let fi = meta_ti
                .fields
                .get(col)
                .ok_or_else(|| "поле разделителя метаданных истории".to_string())?;
            sep.settings_value(app, obj, fi)
        })
        .collect::<Result<_, _>>()?;
    let ext_expected: Vec<FieldValue> = sep_cols
        .iter()
        .map(|&col| {
            let fi = meta_ti
                .fields
                .get(col)
                .ok_or_else(|| "поле разделителя метаданных истории".to_string())?;
            sep.ext_meta_value(app, obj, fi)
        })
        .collect::<Result<_, _>>()?;

    let row_matches = |row: &ibschema::Row, expected: &[FieldValue]| -> bool {
        sep_cols
            .iter()
            .zip(expected)
            .all(|(&col, want)| row.get(col).is_some_and(|cell| same_cell(cell, want)))
    };
    let all_null = |row: &ibschema::Row| -> bool {
        sep_cols
            .iter()
            .all(|&col| matches!(row.get(col), Some(FieldValue::Null)))
    };

    let mut tier_settings: Vec<usize> = Vec::new();
    let mut tier_ext: Vec<usize> = Vec::new();
    let mut tier_base: Vec<usize> = Vec::new();

    for (idx, row) in rows.iter().enumerate() {
        let is_settings =
            is_settings_col.is_some_and(|c| row.get(c) == Some(&FieldValue::Bool(true)));
        let is_ext = is_ext_col.is_some_and(|c| row.get(c) == Some(&FieldValue::Bool(true)));
        if is_settings {
            if row_matches(row, &settings_expected) {
                tier_settings.push(idx);
            }
        } else if is_ext {
            if row_matches(row, &ext_expected) {
                tier_ext.push(idx);
            }
        } else if all_null(row) {
            tier_base.push(idx);
        }
    }

    if tier_settings.len() > 1 || tier_ext.len() > 1 || tier_base.len() > 1 {
        return Err(dup_err.into());
    }
    for (ext, tier) in [
        (false, &tier_settings),
        (true, &tier_ext),
        (false, &tier_base),
    ] {
        if let [one] = tier.as_slice() {
            return Ok((ext, *one));
        }
    }
    Err("нет актуального описания метаданных истории".into())
}
