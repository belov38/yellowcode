use crate::Application;
use crate::meta::{MdKey, arg_value, key_with_app, type_mismatch, value_of};
use crate::model::{MdPath, ObjKind};
use crate::read::{read_view, store_call_error};
use crate::session::call_ctx;
use crate::session_info::outside_call;
use crate::txn::CallTxn;
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use ibschema::fields::FieldValue;
use ibschema::values::RefId;
use std::sync::Arc;

const TABLE: &str = ibschema::names::purpose::ODATA_SETTINGS;

const GET: &str = "ПолучитьСоставСтандартногоИнтерфейсаOData";
const SET: &str = "УстановитьСоставСтандартногоИнтерфейсаOData";

fn refused(function: &str, what: &str) -> HostError {
    HostError::not_implemented(function, what)
}

fn bad_param(n: usize) -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
        key: VALUE_MISMATCH,
        args: vec![n.to_string()],
        suffix: String::new(),
    });
    e
}

fn table(app: &Application, function: &str) -> Result<ibschema::storage::TableId, HostError> {
    let map = app.store().storage();
    let id = map
        .table_by_name(TABLE)
        .ok_or_else(|| refused(function, "база без таблицы состава"))?;
    let ti = map
        .try_table(id)
        .ok_or_else(|| refused(function, "база без таблицы состава"))?;
    if !ti.separators.is_empty() || ti.fields.len() != 1 {
        return Err(refused(function, "разделённая таблица состава"));
    }
    Ok(id)
}

fn standard_odata_content(
    app: &Application,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    if !args.is_empty() {
        return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").raw().into());
    }
    if call_ctx(ex).is_none() {
        return Err(outside_call().into());
    }
    let map = app.store().storage();
    let Some(id) = map.table_by_name(TABLE) else {
        return Err(refused(GET, "база без таблицы состава").into());
    };
    let call_txn = CallTxn::of_call(ex);
    let mut view = read_view(ex, call_txn.as_deref(), app)?;
    let stored: Vec<Vec<FieldValue>> = {
        let txn = view.txn();
        let rows = txn.scan(id).map_err(|e| store_call_error(ex, e))?;
        ex.charge(1)?;
        let mut all = Vec::new();
        for r in rows.take(2) {
            let (_, row) = r.map_err(|e| store_call_error(ex, e))?;
            all.push(row);
        }
        all
    };
    drop(view);
    match stored.as_slice() {
        [] => Ok(bsl_stdlib::new_array(Vec::new())),
        [row] => {
            table(app, GET)?;
            let obj = match row.first() {
                Some(FieldValue::Uuid(u)) => app.model().by_uuid(*u),
                _ => None,
            }
            .ok_or_else(|| refused(GET, "сохранённый объект не найден в конфигурации"))?;
            let cx = app
                .md_ctx()
                .ok_or_else(|| refused(GET, "нет контекста метаданных"))?;
            let v = value_of(&cx, ex, MdKey::Path(MdPath::Object(obj)));
            Ok(bsl_stdlib::new_array(vec![v]))
        }
        _ => Err(refused(GET, "порядок состава из нескольких объектов").into()),
    }
}

fn seen_kind(kind: ObjKind) -> bool {
    matches!(
        kind,
        ObjKind::Catalog
            | ObjKind::Document
            | ObjKind::Enum
            | ObjKind::InformationRegister
            | ObjKind::AccumulationRegister
            | ObjKind::ChartOfCharacteristicTypes
            | ObjKind::Constant
            | ObjKind::DocumentJournal
    )
}

fn set_standard_odata_content(
    app: &Arc<Application>,
    ex: &mut Execution,
    args: &mut [Arg],
) -> CallResult<Value> {
    if args.len() > 1 {
        return Err(HostError::key("bsl:IDS_RTE_PARAMS_TOOMANY").raw().into());
    }
    if call_ctx(ex).is_none() {
        return Err(outside_call().into());
    }
    if matches!(args.first(), None | Some(Arg::Omitted)) {
        return Err(refused(SET, "вызов без параметра").into());
    }
    let arg = arg_value(ex, args, 0)?;
    let items = match bsl_stdlib::array_items(&arg) {
        Some(items) => items,
        None if matches!(arg, Value::Number(_)) => return Err(type_mismatch(1).into()),
        None => return Err(refused(SET, "параметр не массив и не число").into()),
    };
    let mut keys: Vec<[u8; 16]> = Vec::new();
    for item in &items {
        let obj = match key_with_app(item) {
            Some((MdKey::Path(MdPath::Object(o)), owner)) if Arc::ptr_eq(owner, app) => o,
            Some(_) => return Err(refused(SET, "объект метаданных не вида конфигурации").into()),
            None if matches!(item, Value::Number(_)) => return Err(bad_param(1).into()),
            None => {
                return Err(refused(SET, "элемент массива не объект метаданных и не число").into());
            }
        };
        let def = app.model().obj(obj);
        if !seen_kind(def.kind) {
            return Err(refused(SET, &format!("вид объекта метаданных {:?}", def.kind)).into());
        }
        let key = RefId::from_uuid(def.md).0;
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys.sort();
    let id = table(app, SET)?;
    let txn = CallTxn::of_call(ex).ok_or_else(|| refused(SET, "вызов вне сеанса"))?;
    txn.check().map_err(|e| e.host())?;
    txn.begin_unlogged();
    let written = txn.with_write(&**app, |w| {
        let mut handles = Vec::new();
        for item in w.scan(id)? {
            handles.push(item?.0);
        }
        for h in handles {
            w.delete(id, h)?;
        }
        for key in &keys {
            w.insert(id, &vec![FieldValue::Uuid(RefId(*key).to_uuid())])?;
        }
        Ok(())
    });
    txn.end_unlogged();
    match written {
        Ok(()) => crate::fo_version::commit(ex, app, &txn).map(|_| Value::Undefined),
        Err(e) => {
            let _ = txn.rollback(&**app);
            Err(e.call_error(ex))
        }
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let get = app.clone();
    reg.global_fn(
        GET,
        "GetStandardODataInterfaceContent",
        Arc::new(move |ex, args| standard_odata_content(&get, ex, args)),
    );
    let set = app.clone();
    reg.global_fn(
        SET,
        "SetStandardODataInterfaceContent",
        Arc::new(move |ex, args| set_standard_odata_content(&set, ex, args)),
    );
}
