use crate::manager::{Manager, busy};
use crate::{QueryHost, QueryHostProvider, VmExecHost, errors};
use bsl_prim::Str;
use bsl_stdlib::bind::{arg_str, arg_value};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use query_exec::{RunMode, TempTables, batch_columns, run_batch};
use query_ir::{ParamConst, ParamShape, ParamTypes, ParamValue, ParamValues};
use std::{
    any::Any,
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

fn pending_exception(
    host: &dyn QueryHost,
    e: &query_exec::BatchError,
) -> Option<bsl_vm::Exception> {
    match e {
        query_exec::BatchError::Exec(query_exec::ExecError::Host(h))
            if h.payload
                .as_ref()
                .is_some_and(|p| p.is::<crate::PresentationException>()) =>
        {
            host.take_exception()
        }
        _ => None,
    }
}

pub(crate) fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = platform_catalog::catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_en.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_en.as_str())
    }
}
fn unavailable(t: TypeIdx, m: MemberId, method: bool) -> HostError {
    HostError::not_implemented(
        &platform_catalog::catalog().type_info(t).name_ru,
        member(t, m, method),
    )
}
pub(crate) struct Query {
    ty: TypeIdx,
    text: RefCell<Str>,
    params: Value,
    manager: RefCell<Value>,
    provider: Arc<dyn QueryHostProvider>,
    rows_failed: Cell<bool>,
    of_composition: Cell<bool>,
}

pub fn of_composition(query: &Value) {
    if let Some(q) = (query.as_object()).and_then(|o| o.as_any().downcast_ref::<Query>()) {
        q.of_composition.set(true);
    }
}
impl Query {
    pub(crate) fn provider(&self) -> Arc<dyn QueryHostProvider> {
        self.provider.clone()
    }
    pub(crate) fn construct(
        ex: &mut Execution,
        args: &mut [Arg],
        ty: TypeIdx,
        provider: Arc<dyn QueryHostProvider>,
    ) -> CallResult<Value> {
        let text = arg_str(ex, args.first())?;
        Ok(Value::Object(Rc::new(Self {
            ty,
            text: RefCell::new(text),
            params: bsl_stdlib::new_structure(vec![]),
            manager: RefCell::new(Value::Undefined),
            provider,
            rows_failed: Cell::new(false),
            of_composition: Cell::new(false),
        })))
    }
    fn columns(&self, ex: &mut Execution) -> CallResult<Value> {
        self.rows_failed.set(false);
        let text = self.text.borrow().to_string_lossy();
        let fields = bsl_stdlib::structure_fields(&self.params)
            .ok_or_else(|| errors::internal("query parameters are not a structure"))?;
        if !matches!(*self.manager.borrow(), Value::Undefined) {
            return Err(errors::internal("the columns of a query with a manager"));
        }
        crate::manager::with_host(ex, &*self.provider, |ex, host| {
            let failed =
                |ex: &mut Execution, e: query_exec::BatchError| match pending_exception(host, &e) {
                    Some(x) => bsl_vm::CallError::Exc(x),
                    None => errors::batch_error(ex, &text, e),
                };
            host.prepare_execution(ex)
                .map_err(|e| failed(ex, query_exec::BatchError::Exec(e)))?;
            host.prepare_text(ex, &text)
                .map_err(|e| failed(ex, query_exec::BatchError::Exec(e)))?;
            let params = Params::new(ex, host, &fields, &text)?;
            let columns = {
                let adapter = VmExecHost::new(ex, host);
                batch_columns(&adapter, &text, &params)
            }
            .map_err(|e| {
                self.rows_failed.set(errors::of_the_rows(&e));
                failed(ex, e)
            })?
            .ok_or_else(|| errors::internal("a batch without a result of a query"))?;
            crate::columns::columns(ex, host, &columns, false)
        })
    }
    fn execute(&self, ex: &mut Execution, mode: RunMode) -> CallResult<Value> {
        self.rows_failed.set(false);
        let text = self.text.borrow().to_string_lossy();
        ex.cover_query(&text);
        let fields = bsl_stdlib::structure_fields(&self.params)
            .ok_or_else(|| errors::internal("query parameters are not a structure"))?;
        let manager = self.manager.borrow().clone();
        crate::manager::with_host(ex, &*self.provider, |ex, host| {
            if self.of_composition.get() {
                host.ask_view();
            }
            host.prepare_execution(ex)
                .map_err(|e| errors::batch_error(ex, &text, query_exec::BatchError::Exec(e)))?;
            host.prepare_text(ex, &text)
                .map_err(|e| errors::batch_error(ex, &text, query_exec::BatchError::Exec(e)))?;
            let params = Params::new(ex, host, &fields, &text)?;
            if matches!(manager, Value::Undefined) && mode == RunMode::One {
                let batch =
                    query_ir::compile_batch(&text, query_syntax::ParseMode::Query, host.schema())
                        .map_err(|e| {
                        errors::batch_error(ex, &text, query_exec::BatchError::Compile(e))
                    })?;
                let puts = |s: &query_syntax::ast::Stmt| matches!(s, query_syntax::ast::Stmt::Query(q) if q.query.parts.iter().any(|p| p.into.is_some()));
                if let [only] = batch.stmts.as_slice()
                    && puts(only)
                {
                    return Err(HostError::text(
                        "Не установлен менеджер временных таблиц",
                        "Temporary tables manager is not set",
                    )
                    .into());
                }
            }
            let outcome = {
                let adapter = VmExecHost::new(ex, host);
                if let Value::Object(m) = &manager {
                    let manager = m
                        .as_any()
                        .downcast_ref::<Manager>()
                        .ok_or_else(|| errors::internal("invalid query manager"))?;
                    *manager.state.provider.borrow_mut() = Some(self.provider.clone());
                    let mut tables = manager.state.tables.try_borrow_mut().map_err(|_| busy())?;
                    run_batch(&adapter, &text, &params, &mut tables, mode)
                } else {
                    run_batch(&adapter, &text, &params, &mut TempTables::new(), mode)
                }
            }
            .map_err(|e| {
                self.rows_failed.set(errors::of_the_rows(&e));
                match pending_exception(host, &e) {
                    Some(x) => bsl_vm::CallError::Exc(x),
                    None => errors::batch_error(ex, &text, e),
                }
            })?;
            let mut values = Vec::new();
            let last = outcome.len().saturating_sub(1);
            for (i, item) in outcome.into_iter().enumerate() {
                let text = (mode == RunMode::One && i == last).then_some(text.as_str());
                values.push(crate::result_obj::adapt(
                    ex,
                    host,
                    item,
                    self.provider.clone(),
                    text,
                )?);
            }
            if mode == RunMode::One {
                Ok(values.pop().unwrap_or(Value::Undefined))
            } else {
                Ok(bsl_stdlib::new_array(values))
            }
        })
    }
}
impl HostObject for Query {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member(self.ty, m, false) {
            "Text" => Ok(Value::String(self.text.borrow().clone())),
            "Parameters" => Ok(self.params.clone()),
            "TempTablesManager" => Ok(self.manager.borrow().clone()),
            _ => Err(unavailable(self.ty, m, false).into()),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match member(self.ty, m, false) {
            "Text" => {
                let text = arg_str(ex, Some(&Arg::Val(v)))?;
                *self.text.borrow_mut() = text;
                Ok(())
            }
            "TempTablesManager" => {
                if !matches!(&v, Value::Undefined)
                    && !matches!(&v, Value::Object(m) if m.as_any().is::<Manager>())
                {
                    return Err(HostError::key("core85:IDS_PROPERTY_TYPE_MISMATCH").into());
                }
                *self.manager.borrow_mut() = v;
                Ok(())
            }
            _ => Err(unavailable(self.ty, m, false).into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(self.ty, m, true) {
            "FindParameters" => {
                let text = self.text.borrow().to_string_lossy();
                let manager = self.manager.borrow().clone();
                crate::manager::with_host(ex, &*self.provider, |ex, host| {
                    let params = {
                        let adapter = VmExecHost::new(ex, host);
                        if let Value::Object(m) = &manager {
                            let m = m
                                .as_any()
                                .downcast_ref::<Manager>()
                                .ok_or_else(|| errors::internal("invalid manager"))?;
                            let mut tables = m.state.tables.try_borrow_mut().map_err(|_| busy())?;
                            tables.forget_rolled_back(&|t| host.txn_rolled_back(t));
                            query_exec::find_parameters(&adapter, &text, &tables)
                        } else {
                            query_exec::find_parameters(&adapter, &text, &TempTables::new())
                        }
                    }
                    .map_err(|e| {
                        errors::batch_error(ex, &text, query_exec::BatchError::Compile(e))
                    })?;
                    crate::params_desc::new(ex, host, &params)
                })
            }
            "SetParameter" => {
                let name = arg_str(ex, args.first())?;
                let value = arg_value(ex, args.get(1))?;
                ex.call_method(
                    &self.params,
                    "Insert",
                    &mut [Arg::Val(Value::String(name)), Arg::Val(value)],
                    false,
                )?;
                Ok(Value::Undefined)
            }
            "Execute" => self.execute(ex, RunMode::One),
            "ExecuteBatch" => self.execute(ex, RunMode::Batch),
            "ExecuteBatchWithIntermediateData" => self.execute(ex, RunMode::Intermediate),
            _ => Err(unavailable(self.ty, m, true).into()),
        }
    }
}

pub fn result_columns(ex: &mut Execution, query: &Value) -> CallResult<Value> {
    let Value::Object(object) = query else {
        return Err(errors::internal("not a query"));
    };
    let object = object.clone();
    object
        .as_any()
        .downcast_ref::<Query>()
        .ok_or_else(|| errors::internal("not a query"))?
        .columns(ex)
}

pub fn rows_failed(query: &Value) -> bool {
    match query {
        Value::Object(object) => object
            .as_any()
            .downcast_ref::<Query>()
            .is_some_and(|q| q.rows_failed.get()),
        _ => false,
    }
}

fn named_params(text: &str) -> std::collections::HashSet<String> {
    text.split('&')
        .skip(1)
        .map(|rest| {
            rest.trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect::<String>()
                .to_lowercase()
        })
        .collect()
}
struct Params(HashMap<String, crate::values::ConvertedParam>);
impl Params {
    fn new(
        ex: &mut Execution,
        host: &dyn QueryHost,
        fields: &[(String, Value)],
        text: &str,
    ) -> CallResult<Self> {
        let named = named_params(text);
        let mut out = HashMap::new();
        for (name, v) in fields {
            let name = name.to_lowercase();
            if named.contains(&name) {
                out.insert(name, crate::values::from_value(ex, host, v)?);
            }
        }
        let untyped = |p: &crate::values::ConvertedParam| matches!(&p.value, Some(ParamValue::Table { columns, .. }) if columns.iter().any(|c| c.ty.is_none()));
        if out.values().any(|p| p.nested) && out.values().any(untyped) {
            return Err(HostError::not_implemented(
                "Запрос",
                "список с вложенными значениями рядом с колонкой таблицы параметра без типа",
            )
            .into());
        }
        Ok(Self(out))
    }
}
impl ParamTypes for Params {
    fn shape(&self, name: &str) -> Option<ParamShape> {
        self.0.get(&name.to_lowercase()).map(|p| p.shape.clone())
    }
    fn constant(&self, name: &str) -> Option<ParamConst> {
        match self.0.get(&name.to_lowercase())?.value.as_ref()? {
            ParamValue::Value(v) => Some(ParamConst::Value(v.clone())),
            ParamValue::List(v) => Some(ParamConst::List(v.clone())),
            ParamValue::Table { .. } => None,
        }
    }
}
impl ParamValues for Params {
    fn get(&self, name: &str) -> Option<ParamValue> {
        self.0
            .get(&name.to_lowercase())
            .and_then(|p| p.value.clone())
    }
}
