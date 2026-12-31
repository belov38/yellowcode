use crate::Application;
use crate::events::{Event, Owner, Param};
use crate::exchange_params::ExchangeParams;
use crate::model::{FieldDef, ObjId, TypeAtom};
use crate::read::{internal, read_view, store_call_error};
use crate::read_budget as budget;
use crate::txn::{CallTxn, Commit};
use crate::values::field::from_field;
use crate::values::refs::empty_ref;
use bsl_prim::{BslDate, Number, Str};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef,
    RetainedMemory, TypeId, Value,
};
use bsl_vm::{ModuleContext, ModuleInstanceRef, Place};
use ibschema::fields::FieldValue;
use ibschema::store::StoreResult;
use std::any::Any;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

fn refusal(what: &str) -> HostError {
    HostError::not_implemented("КонстантаМенеджер", &format!("Получить: {what}"))
}

fn default_value(ex: &mut Execution, app: &Application, field: &FieldDef) -> CallResult<Value> {
    let types = &field.types;
    Ok(match types.single() {
        Some(TypeAtom::Bool) => Value::Bool(false),
        Some(TypeAtom::Number) => Value::Number(Number::zero()),
        Some(TypeAtom::String) => {
            let pad = types
                .string
                .filter(|q| q.fixed)
                .map_or(0, |q| q.length as usize);
            budget::reserve(ex, (pad as u64).saturating_mul(4))?;
            Value::String(Str::from(" ".repeat(pad).as_str()))
        }
        Some(TypeAtom::Date) => Value::Date(BslDate::EMPTY),
        Some(TypeAtom::Uuid) => bsl_stdlib::values::new_uuid([0; 16]),
        Some(TypeAtom::Ref(obj)) => empty_ref(app, *obj)?,
        Some(TypeAtom::ValueStorage) => bsl_stdlib::new_value_storage(ex, &Value::Undefined, None)?,
        _ => return Err(refusal("составной тип без строки").into()),
    })
}

pub(crate) fn get(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    let md = app.model().obj(obj).md;
    if crate::rights::data_read(ex, app, md)? == crate::rights::DataRead::Denied {
        return Err(crate::rights::access_violation().into());
    }
    read_value(ex, app, obj, Reader::Get)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reader {
    Get,
    Default,
    Service,
}

fn get_by_manager(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<Value> {
    let md = app.model().obj(obj).md;
    if crate::rights::data_read(ex, app, md)? == crate::rights::DataRead::Denied {
        return Err(HostError::not_implemented(
            "P6",
            "МенеджерЗначенияКонстанты.Прочитать: без права Чтение в сеансе с пользователями",
        )
        .into());
    }
    read_value(ex, app, obj, Reader::Default)
}

pub(crate) fn read_value(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    by: Reader,
) -> CallResult<Value> {
    let model = app.model();
    let (Some(st), Some(field)) = (model.storage_of(obj), model.obj(obj).value.as_ref()) else {
        return Err(internal("the constant is not bound to a table").into());
    };
    let Some(value) = st.value else {
        return Err(internal("the table of the constant has no field of the value").into());
    };
    let table = app
        .store()
        .storage()
        .try_table(st.main)
        .ok_or_else(|| internal("no table"))?;
    if !table.separators.is_empty() && app.options().area().is_none() {
        return Err(refusal("Разделение данных").into());
    }

    let call_txn = CallTxn::of_call(ex);
    let mut view = read_view(ex, call_txn.as_deref(), app)?;
    let remaining = ex
        .options()
        .memory_limit
        .unwrap_or(u64::MAX)
        .saturating_sub(ex.retained_workspace_bytes());
    let memory = view
        .read_memory(remaining)
        .map_err(|e| store_call_error(ex, e))?;
    let txn = view.txn();
    let mut rows = txn.scan(st.main).map_err(|e| store_call_error(ex, e))?;
    let Some(first) = rows.next() else {
        if table.separators.is_empty() {
            return Ok(Value::Undefined);
        }
        if by == Reader::Service {
            return default_value(ex, app, field);
        }
        drop(rows);
        drop(view);
        let value = first_read(ex, app, obj, field)?;
        if by == Reader::Default && matches!(value, Value::Undefined) {
            return default_value(ex, app, field);
        }
        return Ok(value);
    };
    let (_, row) = first.map_err(|e| store_call_error(ex, e))?;
    match rows.next() {
        None => {}
        Some(Ok(_)) => {
            return Err(internal("the table of the constant holds more than one row").into());
        }
        Some(Err(e)) => return Err(store_call_error(ex, e)),
    }

    let cell = row
        .get(usize::from(value.0))
        .ok_or_else(|| internal("the row is shorter than its table"))?;
    if let FieldValue::Storage(bytes) = cell {
        budget::admit(
            ex,
            &memory,
            budget::stored_row(&row).saturating_add(budget::storage_copy(bytes)),
        )?;
        if let Some(e) = crate::values::storage_check::storage_refusal(app, bytes) {
            return Err(e.into());
        }
        return Ok(bsl_stdlib::value_storage_from_bytes(Arc::from(
            bytes.as_slice(),
        )));
    }
    budget::admit(
        ex,
        &memory,
        budget::stored_row(&row).saturating_add(budget::conversion_peak(cell)),
    )?;
    Ok(from_field(app, field, cell)?)
}

fn first_read(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    field: &FieldDef,
) -> CallResult<Value> {
    let poisoned = app.poisoned_constants().clone();
    if poisoned
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains(&obj)
    {
        return Ok(Value::Undefined);
    }
    let value = default_value(ex, app, field)?;
    let Some(txn) = CallTxn::of_call(ex) else {
        return Ok(value);
    };
    if txn.active() {
        txn.on_rollback(move || {
            poisoned
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(obj);
        });
    }
    if app.options().read_only_scope.is_some() {
        return Ok(value);
    }
    let Some(st) = app.model().storage_of(obj) else {
        return Err(internal("the constant is not bound to a table").into());
    };
    let Some(vfield) = st.value else {
        return Err(internal("the table of the constant has no field of the value").into());
    };
    let table = app
        .store()
        .storage()
        .try_table(st.main)
        .ok_or_else(|| internal("no table"))?
        .clone();
    let cell = crate::values::field::to_field(app, field, &value)?;
    txn.check().map_err(|e| e.host())?;
    txn.begin();
    let written = txn
        .with_write(app, |w| -> StoreResult<()> {
            let held = match w.scan(st.main)?.next() {
                None => false,
                Some(row) => row.map(|_| true)?,
            };
            if held {
                return Ok(());
            }
            insert_row(w, app, &table, st.main, vfield, cell)
        })
        .map_err(|e| e.call_error(ex));
    match written {
        Ok(()) => {
            txn.no_data_event();
            txn.commit(app).map_err(|e| e.call_error(ex))?;
            Ok(value)
        }
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(app);
            Err(e)
        }
    }
}

fn insert_row(
    w: &mut dyn ibschema::store::WriteTxn,
    app: &Application,
    table: &ibschema::storage::TableInfo,
    main: ibschema::storage::TableId,
    vfield: ibschema::storage::FieldId,
    cell: FieldValue,
) -> StoreResult<()> {
    let mut row = crate::predefined::blank_row(app, table, &[]);
    for (i, fi) in table.fields.iter().enumerate() {
        if fi
            .name
            .trim_start_matches('_')
            .eq_ignore_ascii_case(RECORD_KEY)
            && let Some(slot) = row.get_mut(i)
        {
            *slot = FieldValue::Binary(vec![RECORD_KEY_VALUE]);
        }
    }
    if let Some(slot) = row.get_mut(usize::from(vfield.0)) {
        *slot = cell;
    }
    w.insert(main, &row)?;
    Ok(())
}

fn write_refusal(member: &str, what: &str) -> HostError {
    HostError::not_implemented("КонстантаМенеджер", &format!("{member}: {what}"))
}

pub(crate) fn write(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    member: &str,
    value: Value,
    params: &Rc<ExchangeParams>,
    manager: Option<&Rc<ValueManager>>,
) -> CallResult<()> {
    let model = app.model();
    let def = model.obj(obj);
    let (Some(st), Some(field)) = (model.storage_of(obj), def.value.as_ref()) else {
        return Err(internal("the constant is not bound to a table").into());
    };
    let Some(vfield) = st.value else {
        return Err(internal("the table of the constant has no field of the value").into());
    };
    if app.options().read_only_scope.is_some() {
        return Err(write_refusal(member, "приложение только для чтения (read_scope)").into());
    }
    crate::separation_mode::guard_conditional_constant(app, ex, &def.name)?;
    crate::separation_mode::guard_separation_on(app, &def.name, &value)?;
    match crate::write::data_write(ex, app, def.md, &["Update"])? {
        crate::write::DataWrite::Denied => return Err(crate::rights::access_violation().into()),
        crate::write::DataWrite::NoUsers
        | crate::write::DataWrite::Privileged
        | crate::write::DataWrite::Allowed => {}
    }
    let table = app
        .store()
        .storage()
        .try_table(st.main)
        .ok_or_else(|| internal("no table"))?;
    let separated = !table.separators.is_empty();
    if separated && app.options().area().is_none() {
        return Err(write_refusal(member, "разделённая константа без области данных").into());
    }
    if manager.is_none() && has_handlers(app, obj) {
        return Err(internal(
            "a constant with a value manager module or subscriptions written without its manager",
        )
        .into());
    }
    let table_info = table.clone();
    if let Some(why) = crate::extensions::write_refusal(app, def, "ValueManager") {
        return Err(write_refusal(member, &why).into());
    }
    let txn =
        CallTxn::of_call(ex).ok_or_else(|| internal("a write of a constant outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    let registration =
        crate::changes::Registration::for_write(ex, app, obj, params, params.auto_fill())?;
    let change_key = match &registration {
        Some(r) => r.changes.key_constant(def.md)?,
        None => Vec::new(),
    };
    let outer = txn.active();
    txn.begin();
    let mut nodes = Vec::new();
    let mut created = false;
    let result = (|| -> CallResult<()> {
        if crate::data_lock::lock_for_write(app, &txn, def).is_err() {
            return Err(crate::data_lock::conflict().into());
        }
        let value = match manager {
            Some(m) => {
                if m.handle(ex, Event::BeforeWrite)? {
                    return Err(cancelled(app, obj).into());
                }
                m.value.borrow().clone().unwrap_or(value.clone())
            }
            None => value.clone(),
        };
        let cast = cast_value(ex, app, field, value)?;
        crate::separation_mode::guard_separation_on(app, &def.name, &cast)?;
        let cell = crate::values::field::to_field(app, field, &cast)?;
        let found = txn
            .with_write(app, |w| -> StoreResult<bool> {
                let rows = w
                    .scan(st.main)?
                    .collect::<StoreResult<Vec<(ibschema::store::RowHandle, ibschema::Row)>>>()?;
                match rows.as_slice() {
                    [(h, row)] => {
                        let mut row = row.clone();
                        if let Some(slot) = row.get_mut(usize::from(vfield.0)) {
                            *slot = cell.clone();
                        }
                        w.update(st.main, *h, &row)?;
                    }
                    [] if separated => {
                        insert_row(w, app, &table_info, st.main, vfield, cell.clone())?;
                        created = true;
                    }
                    _ => return Ok(false),
                }
                if let Some(r) = &registration {
                    nodes = r.nodes(&*w)?;
                    r.apply(w, &nodes, &change_key)?;
                }
                Ok(true)
            })
            .map_err(|e| e.call_error(ex))?;
        if !found {
            return Err(write_refusal(member, "в таблице константы не одна строка").into());
        }
        if created && outer {
            let poisoned = app.poisoned_constants().clone();
            txn.on_rollback(move || {
                poisoned
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(obj);
            });
        }
        crate::commit_guard::guard(app, &txn, obj);
        if let Some(m) = manager
            && m.handle(ex, Event::OnWrite)?
        {
            return Err(cancelled(app, obj).into());
        }
        crate::event_log::data_event(ex, app, "_$Data$_.Update", obj, None, None)
    })();
    let ended = match result {
        Ok(()) => crate::fo_version::commit(ex, app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(app);
            Err(e)
        }
    };
    if matches!(ended, Ok(Commit::Committed | Commit::Inner))
        && let Some(r) = &registration
    {
        r.done(&nodes);
    }
    if matches!(ended, Ok(Commit::Committed)) {
        app.poisoned_constants()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&obj);
    }
    ended.map(drop)
}

fn cast_value(
    ex: &mut Execution,
    app: &Application,
    field: &FieldDef,
    v: Value,
) -> CallResult<Value> {
    if matches!(field.types.single(), Some(TypeAtom::ValueStorage))
        && bsl_stdlib::value_storage_bytes(&v).is_some()
    {
        return Ok(v);
    }
    crate::values::typedesc::cast_to_field(app, ex, field, v)
}

const RECORD_KEY: &str = "RecordKey";
const RECORD_KEY_VALUE: u8 = 0x31;

fn cancelled(app: &Application, obj: ObjId) -> HostError {
    use crate::errors::{keys, render};
    use platform_catalog::messages::Lang;
    let def = app.model().obj(obj);
    let synonym = crate::types::synonym(&def.synonym, &def.name, &app.model().lang_code);
    let text = |lang| {
        format!(
            "{}: \"{synonym}\"!",
            render(keys::CONST_CANT_SAVE, &[], lang)
        )
    };
    let mut e = HostError::text(&text(Lang::Ru), &text(Lang::En));
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::StoredDataError,
        bsl_vm::Category::OtherError,
    ]));
    e
}

fn has_handlers(app: &Application, obj: ObjId) -> bool {
    app.modules()
        .of_object(obj, md_model::ModuleKind::ValueManagerModule)
        .is_some()
        || crate::events::has_write_subscriptions(app, app.model().obj(obj), "ValueManager")
}

pub(crate) fn set(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    args: &[Arg],
) -> CallResult<Value> {
    let v = crate::meta::arg_value(ex, args, 0)?;
    if has_handlers(app, obj) {
        let m = ValueManager::new(ex, app, obj)?;
        m.assign(ex, v)?;
        let params = m.exchange()?;
        let value = m.value.borrow().clone().unwrap_or(Value::Undefined);
        write(ex, app, obj, "Установить", value, &params, Some(&m))?;
        return Ok(Value::Undefined);
    }
    let params = ExchangeParams::new()?;
    write(ex, app, obj, "Установить", v, &params, None)?;
    Ok(Value::Undefined)
}

pub(crate) struct ValueManager {
    app: Arc<Application>,
    obj: ObjId,
    ty: TypeId,
    value: RefCell<Option<Value>>,
    exchange: RefCell<Option<Rc<ExchangeParams>>>,
    extra: RefCell<Option<Value>>,
    module: RefCell<Option<ModuleInstanceRef>>,
    me: Weak<ValueManager>,
}

impl ValueManager {
    pub(crate) fn create(
        ex: &mut Execution,
        app: &Arc<Application>,
        obj: ObjId,
    ) -> CallResult<Value> {
        let m: ObjRef = ValueManager::new(ex, app, obj)?;
        Ok(Value::Object(m))
    }

    fn new(ex: &mut Execution, app: &Arc<Application>, obj: ObjId) -> CallResult<Rc<ValueManager>> {
        let ty = app
            .types()
            .and_then(|t| t.type_of(obj, crate::types::Category::ValueManager))
            .ok_or_else(|| internal("the constant has no type of its value manager"))?;
        let m = Rc::new_cyclic(|me| ValueManager {
            app: app.clone(),
            obj,
            ty,
            value: RefCell::new(None),
            exchange: RefCell::new(None),
            extra: RefCell::new(None),
            module: RefCell::new(None),
            me: me.clone(),
        });
        if let Some(module) = app
            .modules()
            .of_object(obj, md_model::ModuleKind::ValueManagerModule)
        {
            let compiled = app
                .modules()
                .compiled_or_fatal(module, ex.lang())
                .map_err(bsl_vm::CallError::Exc)?;
            let ctx: ObjRef = Rc::new(ManagerCtx {
                manager: Rc::downgrade(&m),
                ty,
            });
            let mi = ex
                .instantiate_weighted(
                    &compiled,
                    ModuleContext::Object(ctx.clone()),
                    crate::objects::BODY_WEIGHT,
                )
                .map_err(bsl_vm::CallError::Exc)?;
            app.modules()
                .attach_layers(ex, module, &mi, &ModuleContext::Object(ctx))
                .map_err(bsl_vm::CallError::Exc)?;
            *m.module.borrow_mut() = Some(mi);
        }
        Ok(m)
    }

    fn assign(&self, ex: &mut Execution, v: Value) -> CallResult<()> {
        let field = self
            .app
            .model()
            .obj(self.obj)
            .value
            .as_ref()
            .ok_or_else(|| internal("a constant without a value field"))?;
        let cast = cast_value(ex, &self.app, field, v)?;
        budget::reserve(ex, budget::value_heap(&cast))?;
        *self.value.borrow_mut() = Some(cast);
        Ok(())
    }

    fn handle(self: &Rc<Self>, ex: &mut Execution, event: Event) -> CallResult<bool> {
        let app = self.app.clone();
        let source: ObjRef = self.clone();
        let owner = Owner {
            app: &app,
            def: app.model().obj(self.obj),
            module: self.module.borrow().clone(),
            source: Value::Object(source),
            category: "ValueManager",
        };
        let cancel = Place::temp(Value::Bool(false));
        crate::events::run_for(
            ex,
            &owner,
            event,
            &[Param::Ref(cancel.clone())],
            Some(&cancel),
        )
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("КонстантаМенеджерЗначения", member)
    }

    fn export_name(&self, i: u32) -> Option<(ModuleInstanceRef, String)> {
        let module = self.module.borrow().clone()?;
        let name = module
            .module()
            .methods
            .get(i as usize)?
            .name
            .name
            .to_string();
        Some((module, name))
    }

    fn member(&self, ex: &Execution, m: MemberId) -> Option<(bool, &'static str)> {
        let t = ex.runtime().types().app_type(self.ty)?.template?;
        crate::meta::member_name(platform_catalog::catalog(), t, m).map(|(f, ru, _)| (f, ru))
    }

    fn exchange(&self) -> Result<Rc<ExchangeParams>, HostError> {
        if let Some(e) = self.exchange.borrow().clone() {
            return Ok(e);
        }
        let e = ExchangeParams::new()?;
        *self.exchange.borrow_mut() = Some(e.clone());
        Ok(e)
    }
}

const METHOD_BASE: u32 = 1 << 23;

impl HostObject for ValueManager {
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let module = self.module.borrow().clone()?;
        let (i, _) = module
            .module()
            .method(name)
            .filter(|(_, code)| code.export)?;
        METHOD_BASE.checked_add(i).map(MemberId)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let module = self.module.borrow().clone()?;
        let code = module
            .module()
            .methods
            .get(m.0.checked_sub(METHOD_BASE)? as usize)?;
        let clamp = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        let required = code
            .params
            .iter()
            .rposition(|p| p.default.is_none())
            .map_or(0, |i| i + 1);
        Some(MemberKind::Method {
            is_function: code.kind == bsl_syntax::ast::MethodKind::Function,
            min_args: clamp(required),
            max_args: Some(clamp(code.params.len())),
        })
    }

    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        if let Some(v) = self.value.borrow().as_ref() {
            visit.value(v)?;
        }
        if let Some(e) = self.exchange.borrow().clone() {
            let e: ObjRef = e;
            visit.value(&Value::Object(e))?;
        }
        if let Some(v) = self.extra.borrow().as_ref() {
            visit.value(v)?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match self.member(ex, m) {
            Some((false, "Значение")) => {
                if let Some(v) = self.value.borrow().clone() {
                    return Ok(v);
                }
                let field = self
                    .app
                    .model()
                    .obj(self.obj)
                    .value
                    .as_ref()
                    .ok_or_else(|| internal("a constant without a value field"))?;
                Ok(crate::values::field::default_of(&self.app, field)?)
            }
            Some((false, "ОбменДанными")) => {
                let e: ObjRef = self.exchange()?;
                Ok(Value::Object(e))
            }
            Some((false, "ЭтотОбъект")) => {
                let me: ObjRef = self
                    .me
                    .upgrade()
                    .ok_or_else(|| internal("the value manager is gone"))?;
                Ok(Value::Object(me))
            }
            Some((false, "ДополнительныеСвойства")) => {
                if let Some(v) = self.extra.borrow().clone() {
                    return Ok(v);
                }
                budget::reserve(ex, 512)?;
                let v = bsl_stdlib::new_structure(Vec::new());
                *self.extra.borrow_mut() = Some(v.clone());
                Ok(v)
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match self.member(ex, m) {
            Some((false, "Значение")) => self.assign(ex, v),
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m.0 >= METHOD_BASE {
            let (module, name) = self
                .export_name(m.0 - METHOD_BASE)
                .ok_or_else(|| internal("no such method of the value manager module"))?;
            return ex
                .call_weighted(&module, &name, args, crate::objects::EXPORT_CALL_WEIGHT)
                .map_err(bsl_vm::CallError::Exc);
        }
        match self.member(ex, m) {
            Some((true, "Прочитать")) => {
                let v = get_by_manager(ex, &self.app, self.obj)?;
                *self.value.borrow_mut() = Some(v);
                Ok(Value::Undefined)
            }
            Some((true, "Метаданные")) => {
                use crate::meta::{MdKey, MdPath, value_of};
                let cx = self
                    .app
                    .md_ctx()
                    .ok_or_else(|| internal("no Метаданные context"))?;
                Ok(value_of(&cx, ex, MdKey::Path(MdPath::Object(self.obj))))
            }
            Some((true, "Записать")) => {
                let v =
                    self.value.borrow().clone().ok_or_else(|| {
                        self.refuse("Записать: значение не прочитано и не присвоено")
                    })?;
                let params = self.exchange()?;
                let me = self
                    .me
                    .upgrade()
                    .ok_or_else(|| internal("the value manager is gone"))?;
                write(ex, &self.app, self.obj, "Записать", v, &params, Some(&me))?;
                Ok(Value::Undefined)
            }
            Some((_, ru)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }
}

struct ManagerCtx {
    manager: Weak<ValueManager>,
    ty: TypeId,
}

impl ManagerCtx {
    fn target(&self) -> Result<Rc<ValueManager>, HostError> {
        self.manager
            .upgrade()
            .ok_or_else(|| internal("the value manager is gone"))
    }
}

impl HostObject for ManagerCtx {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        self.target()?.get(ex, m)
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        self.target()?.set(ex, m, v)
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        self.target()?.call(ex, m, args)
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.target().ok()?.find_member(name)
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        self.target().ok()?.member_kind(m)
    }
}

const SET_BASE: u32 = 1 << 20;

pub(crate) struct ConstSet {
    app: Arc<Application>,
    ty: platform_catalog::TypeIdx,
    objs: Vec<ObjId>,
    values: RefCell<Vec<Value>>,
}

impl ConstSet {
    pub(crate) fn create(
        ex: &mut Execution,
        app: &Arc<Application>,
        args: &[Arg],
    ) -> CallResult<Value> {
        let ty = platform_catalog::catalog()
            .find_type("КонстантыНабор")
            .ok_or_else(|| internal("the catalog has no type КонстантыНабор"))?;
        let list = match crate::meta::arg_value(ex, args, 0) {
            Ok(Value::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        };
        let model = app.model();
        let wanted: Option<Vec<(String, String)>> = list.map(|l| {
            l.split(',')
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(|n| (n.to_string(), bsl_prim::fold_name(n)))
                .collect()
        });
        let mut objs = Vec::new();
        for o in model.of_kind(crate::model::ObjKind::Constant) {
            let folded = bsl_prim::fold_name(&o.name);
            if wanted
                .as_ref()
                .is_none_or(|w| w.iter().any(|(_, f)| *f == folded))
            {
                objs.push(o.id);
            }
        }
        if let Some(w) = &wanted {
            for (name, folded) in w {
                if !objs
                    .iter()
                    .any(|o| bsl_prim::fold_name(&model.obj(*o).name) == *folded)
                {
                    return Err(crate::meta::no_field(name).into());
                }
            }
        }
        let mut values = Vec::with_capacity(objs.len());
        for o in &objs {
            let v = match model.obj(*o).value.as_ref() {
                Some(f) => default_value(ex, app, f).unwrap_or_default(),
                None => Value::Undefined,
            };
            values.push(v);
        }
        Ok(Value::Object(Rc::new(ConstSet {
            app: app.clone(),
            ty,
            objs,
            values: RefCell::new(values),
        })))
    }

    fn refuse(&self, member: &str) -> HostError {
        HostError::not_implemented("КонстантыНабор", member)
    }

    fn constant(&self, m: MemberId) -> Option<usize> {
        let i = usize::try_from(m.0.checked_sub(SET_BASE)?).ok()?;
        (i < self.objs.len()).then_some(i)
    }
}

impl HostObject for ConstSet {
    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        for v in self.values.borrow().iter() {
            visit.value(v)?;
        }
        Ok(true)
    }

    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        let model = self.app.model();
        Ok(Some(
            self.objs
                .iter()
                .map(|o| Str::from(model.obj(*o).name.as_str()))
                .collect(),
        ))
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let folded = bsl_prim::fold_name(name);
        let model = self.app.model();
        let i = self
            .objs
            .iter()
            .position(|o| bsl_prim::fold_name(&model.obj(*o).name) == folded)?;
        Some(MemberId(SET_BASE.checked_add(u32::try_from(i).ok()?)?))
    }

    fn member_kind(&self, m: MemberId) -> Option<bsl_vm::MemberKind> {
        self.constant(m).map(|_| bsl_vm::MemberKind::Property {
            readable: true,
            writable: true,
        })
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        if let Some(i) = self.constant(m) {
            let values = self.values.borrow();
            let v = values
                .get(i)
                .ok_or_else(|| internal("a constant of the set without a value"))?;
            return Ok(v.clone());
        }
        let _ = ex;
        match crate::meta::member_name(platform_catalog::catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }

    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some(i) = self.constant(m) else {
            let ru = crate::meta::member_name(platform_catalog::catalog(), self.ty, m)
                .map_or_else(|| m.0.to_string(), |(_, ru, _)| ru.to_string());
            return Err(self.refuse(&ru).into());
        };
        let model = self.app.model();
        let obj = *self
            .objs
            .get(i)
            .ok_or_else(|| internal("a constant of the set without an object"))?;
        let field = model
            .obj(obj)
            .value
            .as_ref()
            .ok_or_else(|| internal("a constant without a value field"))?;
        let cast = cast_value(ex, &self.app, field, v)?;
        budget::reserve(ex, budget::value_heap(&cast))?;
        if let Some(slot) = self.values.borrow_mut().get_mut(i) {
            *slot = cast;
        }
        Ok(())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match crate::meta::member_name(platform_catalog::catalog(), self.ty, m) {
            Some((true, "Прочитать", _)) => {
                let mut read = Vec::with_capacity(self.objs.len());
                for o in &self.objs {
                    read.push(get_by_manager(ex, &self.app, *o)?);
                }
                *self.values.borrow_mut() = read;
                Ok(Value::Undefined)
            }
            Some((true, "Записать", _)) => {
                let params = ExchangeParams::new()?;
                let values = self.values.borrow().clone();
                if self.objs.iter().any(|o| {
                    self.app
                        .modules()
                        .of_object(*o, md_model::ModuleKind::ValueManagerModule)
                        .is_some()
                }) {
                    return Err(
                        write_refusal("Записать", "модуль менеджера значения в наборе").into(),
                    );
                }
                if self.objs.iter().any(|o| has_handlers(&self.app, *o)) {
                    return Err(write_refusal("Записать", "подписки на запись в наборе").into());
                }
                for (o, v) in self.objs.iter().zip(values) {
                    write(ex, &self.app, *o, "Записать", v, &params, None)?;
                }
                Ok(Value::Undefined)
            }
            Some((true, "ПроверитьЗаполнение", _)) => {
                let model = self.app.model();
                let checked = self.objs.iter().any(|o| {
                    model.config.object(model.obj(*o).md).is_some_and(|md| {
                        matches!(md.prop("FillChecking"), Some(md_model::Value::Text(t)) if t == "ShowError")
                    })
                });
                if checked {
                    return Err(self.refuse("ПроверитьЗаполнение").into());
                }
                Ok(Value::Bool(true))
            }
            Some((_, ru, _)) => Err(self.refuse(ru).into()),
            None => Err(self.refuse(&m.0.to_string()).into()),
        }
    }
}
