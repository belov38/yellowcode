use super::{
    Mark, OBJECT_KEY_LEN, Storage, container, fitting, internal, key_of, mark_of, marks, now,
    refusal, select, settings_text, storage_error,
};
use crate::meta::arg_value;
use crate::read::{read_view, store_call_error};
use crate::read_budget as budget;
use crate::txn::CallTxn;
use bsl_prim::fold_name;
use bsl_vm::{Arg, BslDate, CallResult, Execution, HostError, Value};
use ibschema::fields::FieldValue;
use ibschema::storage::{TableId, TableInfo};
use ibschema::values::RefId;

const TABLE: &str = "DefaultSystemSettings";

type DefaultRecord = (String, Option<Vec<u8>>, Option<FieldValue>);

struct Columns {
    object: usize,
    version: usize,
    data: usize,
    changed: usize,
}

impl Columns {
    fn of(table: &TableInfo) -> Result<Self, HostError> {
        let at = |name: &str| {
            table
                .field_by_name(name)
                .map(|f| usize::from(f.0))
                .ok_or_else(|| internal("the table of the default settings lacks a column"))
        };
        Ok(Self {
            object: at("ObjectKey")?,
            version: at("Version")?,
            data: at("SettingsData")?,
            changed: at("ChangeDate")?,
        })
    }
}

impl Storage {
    fn defaults_table(&self, member: &str) -> CallResult<(TableId, TableInfo, Columns)> {
        if self.table != "SystemSettings" {
            return Err(storage_error(crate::errors::keys::SETTINGS_NO_DEFAULTS, None).into());
        }
        let storage = self.app.store().storage();
        let id = storage
            .table_by_name(TABLE)
            .ok_or_else(|| internal("the base has no table of the default settings"))?;
        let table = storage.table(id).clone();
        if !table.separators.is_empty() && self.app.options().area().is_none() {
            return Err(refusal(&format!("{member}: Разделение данных")).into());
        }
        let cols = Columns::of(&table)?;
        Ok((id, table, cols))
    }

    fn default_key(&self, ex: &mut Execution, args: &[Arg], member: &str) -> CallResult<String> {
        let key = match arg_value(ex, args, 0)? {
            Value::String(s) => s.to_string_lossy(),
            n @ Value::Number(_) => match ex.call_global("Строка", &mut [Arg::Val(n)])? {
                Value::String(s) => s.to_string_lossy(),
                _ => return Err(internal("Строка").into()),
            },
            _ => return Err(refusal(&format!("{member}: ключ объекта")).into()),
        };
        if key.chars().count() > OBJECT_KEY_LEN {
            return Err(refusal(&format!("{member}: ключ объекта длиннее 256 символов")).into());
        }
        Ok(key)
    }

    fn default_records(
        &self,
        ex: &mut Execution,
        member: &str,
        keep: impl Fn(&str) -> bool,
    ) -> CallResult<Vec<DefaultRecord>> {
        self.admit_read(ex)?;
        let (id, table, cols) = self.defaults_table(member)?;
        let call_txn = CallTxn::of_call(ex);
        let mut view = read_view(ex, call_txn.as_deref(), &self.app)?;
        let ceiling = ex.options().memory_limit.unwrap_or(u64::MAX);
        let remaining = ceiling.saturating_sub(ex.retained_workspace_bytes());
        let memory = view
            .read_memory(remaining)
            .map_err(|e| store_call_error(ex, e))?;
        let txn = view.txn();
        let mut found: Vec<(Mark, DefaultRecord)> = Vec::new();
        for item in txn.scan(id).map_err(|e| store_call_error(ex, e))? {
            ex.charge(1)?;
            let (_, row) = item.map_err(|e| store_call_error(ex, e))?;
            budget::admit(ex, &memory, budget::stored_row(&row))?;
            let mark = mark_of(&self.app, &table, &row);
            let key = key_of(&row, cols.object)?;
            if mark != Mark::Foreign && keep(&fold_name(&key)) {
                let data = match row.get(cols.data) {
                    Some(FieldValue::Storage(b) | FieldValue::Binary(b)) => Some(b.clone()),
                    _ => None,
                };
                found.push((mark, (key, data, row.get(cols.changed).cloned())));
            }
        }
        let marked: std::collections::HashSet<String> = (found.iter())
            .filter(|(mark, _)| *mark == Mark::Used)
            .map(|(_, (key, ..))| fold_name(key))
            .collect();
        Ok((found.into_iter())
            .filter(|(mark, (key, ..))| *mark == Mark::Used || !marked.contains(&fold_name(key)))
            .map(|(_, record)| record)
            .collect())
    }

    fn decoded(ex: &mut Execution, data: &Option<Vec<u8>>) -> CallResult<Value> {
        match data {
            Some(b) => super::decode(ex, b),
            None => Ok(Value::Undefined),
        }
    }

    pub(super) fn save_default(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "СохранитьНастройкуПоУмолчанию";
        self.admit_write(ex, MEMBER)?;
        let (id, table, cols) = self.defaults_table(MEMBER)?;
        let key = self.default_key(ex, args, MEMBER)?;
        let value = arg_value(ex, args, 1)?;
        let (text, parts) = settings_text(ex, &value)?;
        let now: BslDate = now(ex)?;
        let blob = container::build(&text, &parts, now)
            .map_err(|why| internal(&format!("the container of the settings: {why}")))?;
        let changed = query_ir::convert::date_from_q(now)
            .ok_or_else(|| internal("the date of the write of the settings"))?;
        let mut row = crate::predefined::blank_row(&self.app, &table, &[]);
        let version = crate::history::random_v4();
        let fields = [
            (cols.object, vec![FieldValue::String(key.clone())]),
            (
                cols.version,
                vec![
                    FieldValue::Uuid(version),
                    FieldValue::Binary(RefId::from_uuid(version).0.to_vec()),
                ],
            ),
            (
                cols.data,
                vec![FieldValue::Storage(blob.clone()), FieldValue::Binary(blob)],
            ),
            (cols.changed, vec![FieldValue::Date(changed)]),
        ];
        for (at, cands) in fields {
            let value = fitting(&table, at, cands)?;
            if let Some(slot) = row.get_mut(at) {
                *slot = value;
            }
        }
        for (at, value) in marks(&table) {
            if let Some(slot) = row.get_mut(at) {
                *slot = value;
            }
        }
        let folded = fold_name(&key);
        let object = cols.object;
        self.change_rows(
            ex,
            id,
            |r| Ok(fold_name(&key_of(r, object)?) == folded),
            super::Put::Insert(Some(row)),
        )?;
        Ok(Value::Undefined)
    }

    pub(super) fn load_default(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "ЗагрузитьНастройкуПоУмолчанию";
        self.defaults_table(MEMBER)?;
        let key = fold_name(&self.default_key(ex, args, MEMBER)?);
        let found = self.default_records(ex, MEMBER, |k| k == key)?;
        match found.first() {
            Some((_, data, _)) => Self::decoded(ex, data),
            None => Ok(Value::Undefined),
        }
    }

    pub(super) fn select_defaults(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "ВыбратьНастройкиПоУмолчанию";
        if self.table != "SystemSettings" {
            return Err(refusal(&format!("{MEMBER}: хранилище не системных настроек")).into());
        }
        let filter = match arg_value(ex, args, 0)? {
            Value::Undefined => None,
            v => Some(
                select::Filter::of_defaults(&v)
                    .map_err(|why| refusal(&format!("{MEMBER}: {why}")))?,
            ),
        };
        let mut found =
            self.default_records(ex, MEMBER, |k| filter.as_ref().is_none_or(|f| f == k))?;
        found.sort_by_key(|a| fold_name(&a.0));
        let mut rows = Vec::with_capacity(found.len());
        for (key, data, changed) in found {
            rows.push(select::Row {
                object: Value::from(key.as_str()),
                settings: Value::Undefined,
                value: select::Stored::new(data),
                user: Value::Undefined,
                presentation: Value::Undefined,
                changed: super::date_value(changed.as_ref()),
            });
        }
        select::new_selection(select::DEFAULTS_TYPE, rows, None)
            .ok_or_else(|| refusal(MEMBER).into())
    }

    pub(super) fn delete_default(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        const MEMBER: &str = "УдалитьНастройкуПоУмолчанию";
        self.admit_write(ex, MEMBER)?;
        let (id, _, cols) = self.defaults_table(MEMBER)?;
        let key = match arg_value(ex, args, 0)? {
            Value::Undefined => None,
            _ => Some(fold_name(&self.default_key(ex, args, MEMBER)?)),
        };
        let object = cols.object;
        self.change_rows(
            ex,
            id,
            |r| {
                let stored = fold_name(&key_of(r, object)?);
                Ok(key.as_ref().is_none_or(|k| *k == stored))
            },
            super::Put::Insert(None),
        )?;
        Ok(Value::Undefined)
    }
}
