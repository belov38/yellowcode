mod list;
pub(crate) mod stats;
mod write;

use crate::Application;
use crate::model::{FieldRole, ObjDef, ObjId};
use crate::read::{read_view, store_call_error};
use crate::session::call_ctx;
use crate::totals::{service, std_value};
use crate::txn::CallTxn;
use bsl_vm::{Arg, CallResult, Execution, HostError, Value};
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::{TableId, TableInfo};
use ibschema::store::{ReadTxn, RowHandle};
use ibschema::{DateTime, Row};
use md_model::parts::Aggregate;
use platform_catalog::messages::Lang;
use std::sync::Arc;

pub(crate) fn serves(ru: &str) -> bool {
    matches!(
        ru,
        "ПолучитьРежимАгрегатов"
            | "ПолучитьИспользованиеАгрегатов"
            | "ПолучитьАгрегаты"
            | "АгрегатыЗаполнены"
            | "УстановитьРежимАгрегатов"
            | "УстановитьИспользованиеАгрегатов"
            | "ОчиститьАгрегаты"
            | "ОбновитьАгрегаты"
            | "ПерестроитьИспользованиеАгрегатов"
    )
}

pub(crate) fn manager_call(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    ru: &str,
    args: &[Arg],
) -> CallResult<Value> {
    let reg = Reg::new(app, obj, ru)?;
    if !call_ctx(ex).is_some_and(|c| c.sess.user().no_users) {
        return Err(reg.refuse("сеанс с пользователями").into());
    }
    match ru {
        "ПолучитьРежимАгрегатов" => Ok(Value::Bool(reg.read(ex)?.agg_mode)),
        "ПолучитьИспользованиеАгрегатов" => {
            Ok(Value::Bool(reg.read(ex)?.enable_use))
        }
        "АгрегатыЗаполнены" => reg.filled(ex).map(Value::Bool),
        "ПолучитьАгрегаты" => list::aggregates(ex, &reg),
        "УстановитьРежимАгрегатов" => {
            let on = reg.bool_arg(ex, args)?;
            write::set_mode(ex, &reg, on).map(|()| Value::Undefined)
        }
        "УстановитьИспользованиеАгрегатов" => {
            let on = reg.bool_arg(ex, args)?;
            write::set_use(ex, &reg, on).map(|()| Value::Undefined)
        }
        "ОбновитьАгрегаты" => {
            match crate::meta::arg_value(ex, args, 0)? {
                Value::Undefined | Value::Bool(false) => {}
                _ => return Err(reg.refuse("параметр полного обновления").into()),
            }
            if args.len() > 1 {
                return Err(reg.refuse("параметры порции обновления").into());
            }
            write::update(ex, &reg).map(|()| Value::Undefined)
        }
        "ПерестроитьИспользованиеАгрегатов" => {
            if !reg.read(ex)?.agg_mode {
                return Err(platform_error(crate::errors::keys::AGG_IN_TOTALS_MODE).into());
            }
            Err(reg.refuse("оценка размера и эффекта").into())
        }
        _ => write::clear(ex, &reg).map(|()| Value::Undefined),
    }
}

pub(super) struct Reg<'a> {
    app: &'a Arc<Application>,
    obj: ObjId,
    def: &'a ObjDef,
    ru: &'a str,
    opt: TableId,
    grid: TableId,
}

pub(super) struct State {
    pub(super) opt: (RowHandle, Row),
    pub(super) grid: Vec<(RowHandle, Row)>,
    pub(super) agg_mode: bool,
    pub(super) enable_use: bool,
}

impl<'a> Reg<'a> {
    fn new(app: &'a Arc<Application>, obj: ObjId, ru: &'a str) -> CallResult<Reg<'a>> {
        let def = app.model().obj(obj);
        let refuse = |what: &str| {
            HostError::not_implemented(
                &format!("{}Менеджер", def.kind.name(Lang::Ru)),
                &format!("{ru}: {what}"),
            )
        };
        if service(app, def, role::TOTALS).is_some() {
            return Err(platform_error(crate::errors::keys::AGG_BALANCE_REGISTER).into());
        }
        let (Some(opt), Some(grid)) = (
            service(app, def, role::ACCUMULATION_REGISTERS_AGGREGATES_OPTIONS),
            service(app, def, role::ACCUMULATION_REGISTERS_AGGREGATE_LIST),
        ) else {
            return Err(refuse("у регистра нет настроек агрегатов").into());
        };
        let map = app.store().storage();
        if !map.table(opt).separators.is_empty() || !map.table(grid).separators.is_empty() {
            return Err(refuse("разделённые таблицы агрегатов").into());
        }
        Ok(Reg {
            app,
            obj,
            def,
            ru,
            opt,
            grid,
        })
    }

    pub(super) fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(
            &format!("{}Менеджер", self.def.kind.name(Lang::Ru)),
            &format!("{}: {what}", self.ru),
        )
    }

    pub(super) fn info(&self, t: TableId) -> &TableInfo {
        self.app.store().storage().table(t)
    }

    pub(super) fn metadata(&self) -> CallResult<&'a [Aggregate]> {
        let md = self.def.md;
        let list = self
            .app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.id == md)
            .and_then(|o| o.parts.aggregates.as_deref())
            .ok_or_else(|| self.refuse("у регистра нет агрегатов в метаданных"))?;
        if list.is_empty() {
            return Err(self.refuse("у регистра нет агрегатов в метаданных").into());
        }
        Ok(list)
    }

    pub(super) fn dimensions(&self) -> Vec<(brace::Guid, &'a str)> {
        self.def
            .fields
            .iter()
            .filter(|f| f.role == FieldRole::Dimension)
            .filter_map(|f| Some((f.md?, f.name.as_str())))
            .collect()
    }

    pub(super) fn tables(&self, name: &str) -> Vec<TableId> {
        self.app
            .model()
            .storage_of(self.def.id)
            .map(|s| {
                s.service
                    .iter()
                    .filter(|(r, _)| r == name)
                    .map(|(_, t)| *t)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn bool_arg(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<bool> {
        match crate::meta::arg_value(ex, args, 0)? {
            Value::Bool(b) => Ok(b),
            Value::Undefined => Err(self.refuse("без параметра").into()),
            _ => Err(self.refuse("параметр не булево").into()),
        }
    }

    fn read(&self, ex: &mut Execution) -> CallResult<State> {
        let call_txn = CallTxn::of_call(ex);
        let mut view = read_view(ex, call_txn.as_deref(), self.app)?;
        let txn: &mut dyn ReadTxn = view.txn();
        self.state(&*txn).map_err(|e| e.call(ex))
    }

    pub(super) fn state(&self, txn: &dyn ReadTxn) -> Result<State, Failure> {
        let info = self.info(self.opt);
        let mut opt = None;
        for r in txn.scan(self.opt)? {
            let (h, row) = r?;
            if !matches!(std_value(info, &row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == self.def.md)
            {
                return Err(self
                    .refuse("строка настроек агрегатов другого регистра")
                    .into());
            }
            if opt.is_some() {
                return Err(self.refuse("несколько строк настроек агрегатов").into());
            }
            opt = Some((h, row));
        }
        let opt = opt.ok_or_else(|| self.refuse("нет строки настроек агрегатов"))?;
        let flag = |std: StdField, name: &str| match std_value(info, &opt.1, std) {
            Some(FieldValue::Bool(b)) => Ok(*b),
            _ => Err(self.refuse(&format!("поле {name} настроек агрегатов"))),
        };
        let agg_mode = flag(StdField::AggMode, "AggMode")?;
        let enable_use = flag(StdField::EnableUse, "EnableUse")?;
        let ginfo = self.info(self.grid);
        let mut grid = Vec::new();
        for r in txn.scan(self.grid)? {
            let (h, row) = r?;
            if !matches!(std_value(ginfo, &row, StdField::RegId), Some(FieldValue::Uuid(u)) if *u == self.def.md)
            {
                return Err(self
                    .refuse("строка списка агрегатов другого регистра")
                    .into());
            }
            grid.push((h, row));
        }
        Ok(State {
            opt,
            grid,
            agg_mode,
            enable_use,
        })
    }

    fn filled(&self, ex: &mut Execution) -> CallResult<bool> {
        let s = self.read(ex)?;
        if !s.agg_mode {
            return Err(platform_error(crate::errors::keys::AGG_IN_TOTALS_MODE).into());
        }
        if !s.enable_use {
            return Err(self.refuse("использование агрегатов выключено").into());
        }
        let info = self.info(self.grid);
        let mut filled = true;
        for (_, row) in &s.grid {
            let this = match (
                std_value(info, row, StdField::PrdBeg),
                std_value(info, row, StdField::PrdEnd),
            ) {
                (Some(FieldValue::Date(a)), Some(FieldValue::Date(b)))
                    if *a == DateTime::EMPTY && *b == DateTime::EMPTY =>
                {
                    true
                }
                (Some(FieldValue::Date(a)), Some(FieldValue::Date(b)))
                    if *a == not_filled() && *b == not_filled() =>
                {
                    false
                }
                _ => return Err(self.refuse("период строки списка агрегатов").into()),
            };
            if matches!(
                std_value(info, row, StdField::Use),
                Some(FieldValue::Bool(true))
            ) {
                filled &= this;
            }
        }
        Ok(filled)
    }
}

pub(super) fn not_filled() -> DateTime {
    DateTime::new(3999, 11, 1, 0, 0, 0).unwrap_or(DateTime::EMPTY)
}

pub(super) enum Failure {
    Store(ibschema::store::StoreError),
    Host(HostError),
}

impl From<ibschema::store::StoreError> for Failure {
    fn from(e: ibschema::store::StoreError) -> Self {
        Failure::Store(e)
    }
}

impl From<HostError> for Failure {
    fn from(e: HostError) -> Self {
        Failure::Host(e)
    }
}

impl Failure {
    pub(super) fn call(self, ex: &Execution) -> bsl_vm::CallError {
        match self {
            Failure::Store(e) => store_call_error(ex, e),
            Failure::Host(h) => h.into(),
        }
    }
}

pub(super) fn platform_error(key: &str) -> HostError {
    match crate::errors::msg(key) {
        Some(m) => HostError::text(m.ru, m.en),
        None => crate::read::internal(key),
    }
}
