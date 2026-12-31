use crate::Application;
use crate::txn::{CallTxn, Commit};
use bsl_vm::{CallError, CallResult, Execution, HostError, Value};
use ibschema::store::StoreError;
use query_ir::convert::date_from_q;

const TABLE: &str = "FILES";
const NAME: &str = "fo_version";
const UNIVERSAL: &str = "fo_versionu";

#[derive(Clone, Debug, Default)]
pub(crate) struct Written {
    pub(crate) separators: Vec<ibschema::values::Uuid16>,
    pub(crate) area: Area,
}

#[derive(Clone, Debug, Default)]
pub(crate) enum Area {
    #[default]
    Session,
    Given(Vec<Option<Value>>),
}

impl Area {
    pub(crate) fn of_no_records(n: usize) -> Area {
        Area::Given(vec![Some(Value::Undefined); n])
    }
}

impl PartialEq for Written {
    fn eq(&self, other: &Written) -> bool {
        let bytes = |v: &Option<Value>| {
            v.as_ref()
                .map(|v| crate::ib_timezone::generic_values(std::slice::from_ref(v)))
        };
        self.separators == other.separators
            && match (&self.area, &other.area) {
                (Area::Session, Area::Session) => true,
                (Area::Given(a), Area::Given(b)) => {
                    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| bytes(a) == bytes(b))
                }
                _ => false,
            }
    }
}

fn new_version() -> [u8; 16] {
    crate::history::random_v4().to_bytes_le()
}

pub(crate) fn commit(
    ex: &mut Execution,
    app: &Application,
    txn: &CallTxn,
) -> Result<Commit, CallError> {
    if txn.depth() == 1 && !txn.poisoned() && txn.options_pending() {
        if let Err(e) = rewrite(ex, app, txn) {
            let _ = txn.rollback(app);
            return Err(e);
        }
        txn.options_written();
    }
    txn.commit(app).map_err(|e| e.call_error(ex))
}

fn rewrite(ex: &mut Execution, app: &Application, txn: &CallTxn) -> CallResult<()> {
    let now = match ex.call_global("ТекущаяДата", &mut [])? {
        Value::Date(d) => d,
        _ => return Err(HostError::text("internal: ТекущаяДата", "internal: ТекущаяДата").into()),
    };
    let Some(modified) = date_from_q(now) else {
        return Err(HostError::text("internal: ТекущаяДата", "internal: ТекущаяДата").into());
    };
    let names = match file_names(ex, app, &txn.option_keys())? {
        Ok(names) => names,
        Err(why) => {
            txn.refuse_commit(format!("версия функциональных опций: {why}"));
            return Ok(());
        }
    };
    let version = new_version();
    let written = txn
        .with_write(app, |w| {
            for name in &names {
                match w.rewrite_system_file(TABLE, name, &version, modified) {
                    Ok(()) => {}
                    Err(StoreError::Unsupported(why)) => return Ok(Some(why)),
                    Err(e) => return Err(e),
                }
            }
            Ok(None)
        })
        .map_err(|e| e.call_error(ex))?;
    if let Some(why) = written {
        txn.refuse_commit(format!("версия функциональных опций: {why}"));
    }
    Ok(())
}

pub(crate) fn separators_of_configuration(
    app: &Application,
) -> Vec<(ibschema::values::Uuid16, md_model::MdObject)> {
    app.model()
        .config
        .objects
        .iter()
        .filter(|o| o.kind == md_model::MdKind::CommonAttribute)
        .filter(|o| crate::recordset::text(o, "DataSeparation") == Some("Separate"))
        .map(|o| (o.id, o.clone()))
        .collect()
}

fn file_names(
    ex: &mut Execution,
    app: &Application,
    keys: &[Written],
) -> CallResult<Result<Vec<String>, String>> {
    let all = separators_of_configuration(app);
    let mut names: Vec<String> = Vec::new();
    for Written { separators, area } in keys {
        if separators.is_empty() {
            names.push(NAME.to_owned());
            continue;
        }
        let mut values = Vec::new();
        for (i, id) in separators.iter().enumerate() {
            if let Area::Given(given) = area
                && let Some(Some(v)) = given.get(i)
            {
                values.push(v.clone());
                continue;
            }
            let Some((_, ca)) = all.iter().find(|(i, _)| i == id) else {
                return Ok(Err(format!("разделитель {id} не в конфигурации")));
            };
            let off = crate::separation_mode::conditionally_off(app, ex, ca)?;
            match separator_value(ex, app, ca, off)? {
                Ok(v) => values.push(v),
                Err(why) => return Ok(Err(why)),
            }
        }
        names.push(versions_name(separators, &values));
    }
    if !all.is_empty() {
        names.push(UNIVERSAL.to_owned());
    }
    names.sort_unstable();
    names.dedup();
    Ok(Ok(names))
}

pub(crate) fn session_area(ex: &mut Execution, app: &Application) -> CallResult<Option<Vec<u8>>> {
    let mut values = Vec::new();
    for (_, ca) in separators_of_configuration(app) {
        let off = crate::separation_mode::condition_is_off(app, ex, &ca)?;
        match separator_value(ex, app, &ca, off)? {
            Ok(v) => values.push(v),
            Err(_) => return Ok(None),
        }
    }
    Ok(Some(crate::ib_timezone::generic_values(&values)))
}

pub(crate) fn separator_used(
    ex: &mut Execution,
    app: &std::sync::Arc<Application>,
    ca: &md_model::MdObject,
) -> CallResult<bool> {
    Ok(
        match crate::separation_mode::session_param_of(ca, "DataSeparationUse") {
            Some(param) => matches!(
                crate::session::read_session_param(app, ex, &param)?,
                Some(Value::Bool(true))
            ),
            None => false,
        },
    )
}

pub(crate) fn separator_value(
    ex: &mut Execution,
    app: &Application,
    ca: &md_model::MdObject,
    off: bool,
) -> CallResult<Result<Value, String>> {
    use crate::separation_mode::session_param_of;
    let empty = || {
        let param = session_param_of(ca, "DataSeparationValue")
            .ok_or_else(|| format!("разделитель {}: нет параметра значения", ca.name))?;
        let (_, p) = app
            .model()
            .session_param(&param)
            .ok_or_else(|| format!("разделитель {}: нет параметра {param}", ca.name))?;
        Ok::<Value, String>(match p.types.single() {
            Some(crate::model::TypeAtom::Number) => Value::Number(bsl_prim::Number::from_i64(0)),
            Some(crate::model::TypeAtom::String) => Value::from(""),
            Some(crate::model::TypeAtom::Bool) => Value::Bool(false),
            Some(crate::model::TypeAtom::Date) => Value::Date(bsl_prim::BslDate::EMPTY),
            _ => return Err(format!("разделитель {}: тип значения", ca.name)),
        })
    };
    if off {
        return Ok(empty());
    }
    let Some(app) = app.arc() else {
        return Ok(Err("приложение недоступно".into()));
    };
    if !separator_used(ex, &app, ca)? {
        return Ok(empty());
    }
    let Some(param) = session_param_of(ca, "DataSeparationValue") else {
        return Ok(empty());
    };
    match crate::session::read_session_param(&app, ex, &param)? {
        Some(v @ (Value::Number(_) | Value::String(_) | Value::Bool(_) | Value::Date(_))) => {
            Ok(Ok(v))
        }
        _ => Ok(Err(format!("разделитель {}: значение сеанса", ca.name))),
    }
}

fn versions_name(ids: &[ibschema::values::Uuid16], values: &[Value]) -> String {
    let mut w = brace::binary::Writer::new(Vec::new());
    for id in ids {
        let _ = w.guid(id);
    }
    let guids = w.finish().unwrap_or_default();
    format!(
        "{NAME}s{}v{}",
        crate::ib_timezone::upper_hex(&crate::ib_timezone::md5(&guids)),
        crate::ib_timezone::upper_hex(&crate::ib_timezone::md5(
            &crate::ib_timezone::generic_values(values)
        ))
    )
}
