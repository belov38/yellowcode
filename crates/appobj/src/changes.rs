use crate::Application;
use crate::exchange_params::ExchangeParams;
use crate::model::{ObjId, ObjKind};
use crate::txn::CallTxn;
use bsl_vm::{Arg, CallError, CallResult, Execution, HostError, Value};
use ibschema::Row;
use ibschema::fields::FieldValue;
use ibschema::names::{StdField, role};
use ibschema::storage::{FieldId, IndexId, TableId, TableInfo};
use ibschema::store::{Direction, ReadTxn, StoreResult, WriteTxn};
use ibschema::values::RefId;
use std::ops::Bound;
use std::sync::Arc;

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

pub(crate) fn refusal(what: &str) -> HostError {
    HostError::not_implemented("Регистрация изменений", what)
}

pub(crate) fn plans_of(app: &Application, obj: ObjId) -> Vec<(ObjId, bool)> {
    let model = app.model();
    let md = model.obj(obj).md;
    model
        .objects
        .iter()
        .filter(|o| o.kind == ObjKind::ExchangePlan)
        .filter_map(|plan| {
            let items = model.config.object(plan.md)?.exchange_content()?;
            let item = items.iter().find(|i| i.object.id == Some(md))?;
            Some((plan.id, item.auto_record))
        })
        .collect()
}

pub(crate) fn auto_plans(app: &Application, obj: ObjId) -> Vec<ObjId> {
    plans_of(app, obj)
        .into_iter()
        .filter_map(|(p, auto)| auto.then_some(p))
        .collect()
}

pub(crate) fn is_this_node(cell: Option<&FieldValue>) -> bool {
    matches!(cell, Some(FieldValue::Uuid(u)) if !u.is_nil())
}

fn area_of(
    app: &Application,
    ti: &TableInfo,
    separated: bool,
) -> Option<Result<Vec<FieldValue>, HostError>> {
    if !separated {
        return None;
    }
    let scope = app.options().area()?;
    Some(
        scope
            .area(ti)
            .map_err(|_| internal("invalid bound data area")),
    )
}

fn separation_off(
    ex: &mut Execution,
    app: &Application,
    tables: impl IntoIterator<Item = Option<TableId>>,
) -> CallResult<bool> {
    let mut separators = Vec::new();
    for ti in tables
        .into_iter()
        .flatten()
        .filter_map(|t| app.store().storage().try_table(t))
    {
        for s in &ti.separators {
            if !separators.contains(&s.common_attribute) {
                separators.push(s.common_attribute);
            }
        }
    }
    for id in separators {
        let Some(ca) = app.model().config.objects.iter().find(|o| o.id == id) else {
            return Ok(false);
        };
        if !crate::separation_mode::condition_is_off(app, ex, ca)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn change_table_of(app: &Application, obj: ObjId) -> Option<TableId> {
    app.model()
        .storage_of(obj)?
        .service
        .iter()
        .find(|(p, _)| p == role::CHANGE_RECORDS || p == role::CONSTANT_CHANGE_RECORDS)
        .map(|(_, t)| *t)
}

pub(crate) struct NodeTable {
    pub(crate) table: TableId,
    pub(crate) number: u32,
    pub(crate) id: usize,
    pub(crate) predefined: usize,
    key_prefix: Vec<FieldValue>,
}

impl NodeTable {
    pub(crate) fn of(app: &Application, plan: ObjId) -> Result<NodeTable, HostError> {
        NodeTable::of_area(app, plan, false)
    }

    pub(crate) fn of_area(
        app: &Application,
        plan: ObjId,
        separated: bool,
    ) -> Result<NodeTable, HostError> {
        let st = app
            .model()
            .storage_of(plan)
            .ok_or_else(|| internal("an exchange plan without storage"))?;
        let number = st
            .ref_number
            .ok_or_else(|| internal("an exchange plan without a reference table"))?;
        let ti = app
            .store()
            .storage()
            .try_table(st.main)
            .ok_or_else(|| internal("no table of the nodes"))?;
        let key_prefix = if ti.separators.is_empty() {
            Vec::new()
        } else {
            let area =
                area_of(app, ti, separated).ok_or_else(|| refusal("разделённый план обмена"))??;
            if ti.key_index.as_ref().is_some_and(|k| k.prefix != 0) {
                area
            } else {
                Vec::new()
            }
        };
        let col = |f: StdField| {
            ti.field_by_std(f)
                .map(|id| usize::from(id.0))
                .ok_or_else(|| internal("a column of the table of the nodes"))
        };
        Ok(NodeTable {
            table: st.main,
            number,
            id: col(StdField::Id)?,
            predefined: col(StdField::PredefinedId)?,
            key_prefix,
        })
    }

    fn nodes(&self, r: &dyn ReadTxn) -> StoreResult<Vec<(u32, RefId)>> {
        let mut out = Vec::new();
        for item in r.scan(self.table)? {
            let (_, row) = item?;
            if is_this_node(row.get(self.predefined)) {
                continue;
            }
            if let Some(FieldValue::Ref { id, .. }) = row.get(self.id) {
                out.push((self.number, *id));
            }
        }
        Ok(out)
    }
}

pub(crate) struct ChangeTable<'a> {
    pub(crate) table: TableId,
    pub(crate) ti: &'a TableInfo,
    pub(crate) node: usize,
    pub(crate) msg: usize,
    by_key: IndexId,
    key_fields: &'a [FieldId],
    area: Vec<(usize, FieldValue)>,
}

impl<'a> ChangeTable<'a> {
    pub(crate) fn of(
        app: &'a Application,
        obj: ObjId,
    ) -> Result<Option<ChangeTable<'a>>, HostError> {
        ChangeTable::of_area(app, obj, false)
    }

    pub(crate) fn of_area(
        app: &'a Application,
        obj: ObjId,
        separated: bool,
    ) -> Result<Option<ChangeTable<'a>>, HostError> {
        let Some(table) = change_table_of(app, obj) else {
            return Ok(None);
        };
        let ti = app
            .store()
            .storage()
            .try_table(table)
            .ok_or_else(|| internal("no table of changes"))?;
        let area = if ti.separators.is_empty() {
            Vec::new()
        } else {
            let values = area_of(app, ti, separated)
                .ok_or_else(|| refusal("разделённая таблица изменений"))??;
            ti.separators
                .iter()
                .map(|s| usize::from(s.field.0))
                .zip(values)
                .collect()
        };
        let col = |f: StdField| {
            ti.field_by_std(f)
                .ok_or_else(|| internal("a column of the table of changes"))
        };
        let node = col(StdField::Node)?;
        let msg = col(StdField::MessageNo)?;
        let prefix = ti.separators.len();
        let (pos, ix) = ti
            .indexes
            .iter()
            .enumerate()
            .find(|(_, ix)| {
                ix.unique
                    && ix.prefix == prefix
                    && ix
                        .fields
                        .iter()
                        .zip(&ti.separators)
                        .all(|(f, s)| *f == s.field)
                    && ix.fields.get(prefix) != Some(&node)
            })
            .ok_or_else(|| refusal("таблица изменений без ключа данных"))?;
        Ok(Some(ChangeTable {
            table,
            ti,
            node: usize::from(node.0),
            msg: usize::from(msg.0),
            by_key: IndexId::Named(u16::try_from(pos).map_err(|_| internal("index number"))?),
            key_fields: &ix.fields,
            area,
        }))
    }

    pub(crate) fn key_columns(
        &self,
    ) -> impl Iterator<Item = (usize, &'a ibschema::storage::FieldInfo)> + '_ {
        self.ti.fields.iter().enumerate().filter(|(i, _)| {
            *i != self.node && *i != self.msg && !self.area.iter().any(|(c, _)| c == i)
        })
    }

    pub(crate) fn key_ref(
        &self,
        number: u32,
        id: RefId,
    ) -> Result<Vec<(usize, FieldValue)>, HostError> {
        let mut key = Vec::new();
        for (i, f) in self.key_columns() {
            if f.std != Some(StdField::Id) {
                return Err(internal("a key of changes that is not a reference"));
            }
            key.push((i, FieldValue::Ref { table: number, id }));
        }
        Ok(key)
    }

    pub(crate) fn key_constant(
        &self,
        md: crate::model::Uuid16,
    ) -> Result<Vec<(usize, FieldValue)>, HostError> {
        let mut key = Vec::new();
        for (i, f) in self.key_columns() {
            if f.std != Some(StdField::ConstId) {
                return Err(internal("a key of changes that is not a constant"));
            }
            key.push((i, FieldValue::Uuid(md)));
        }
        Ok(key)
    }

    pub(crate) fn key_recorder(
        &self,
        recorder: &FieldValue,
    ) -> Result<Vec<(usize, FieldValue)>, HostError> {
        let mut key = Vec::new();
        for (i, f) in self.key_columns() {
            if f.std != Some(StdField::Recorder) {
                return Err(internal("a key of changes that is not a recorder"));
            }
            key.push((i, recorder.clone()));
        }
        Ok(key)
    }

    pub(crate) fn key_of_row(
        &self,
        main: &TableInfo,
        row: &Row,
    ) -> Result<Vec<(usize, FieldValue)>, HostError> {
        let mut key = Vec::new();
        for (i, f) in self.key_columns() {
            let src =
                source_of(main, f).ok_or_else(|| refusal(&format!("поле ключа {}", f.name)))?;
            let v = row
                .get(usize::from(src.0))
                .cloned()
                .ok_or_else(|| internal("a short row"))?;
            key.push((i, v));
        }
        Ok(key)
    }

    pub(crate) fn key_sources(&self, main: &TableInfo) -> Result<Vec<FieldId>, HostError> {
        self.key_columns()
            .map(|(_, f)| {
                source_of(main, f).ok_or_else(|| refusal(&format!("поле ключа {}", f.name)))
            })
            .collect()
    }

    fn row(&self, node: (u32, RefId), key: &[(usize, FieldValue)]) -> Row {
        let mut row: Row = vec![FieldValue::Null; self.ti.fields.len()];
        for (i, v) in &self.area {
            if let Some(slot) = row.get_mut(*i) {
                *slot = v.clone();
            }
        }
        if let Some(slot) = row.get_mut(self.node) {
            *slot = FieldValue::Ref {
                table: node.0,
                id: node.1,
            };
        }
        for (i, v) in key {
            if let Some(slot) = row.get_mut(*i) {
                *slot = v.clone();
            }
        }
        row
    }

    fn index_key(&self, row: &Row) -> Vec<FieldValue> {
        self.key_fields
            .iter()
            .map(|f| {
                row.get(usize::from(f.0))
                    .cloned()
                    .unwrap_or(FieldValue::Null)
            })
            .collect()
    }

    pub(crate) fn register(
        &self,
        w: &mut dyn WriteTxn,
        node: (u32, RefId),
        key: &[(usize, FieldValue)],
    ) -> StoreResult<()> {
        let row = self.row(node, key);
        let ikey = self.index_key(&row);
        let found = {
            let mut rows = w.range(
                self.table,
                self.by_key,
                Bound::Included(ikey.as_slice()),
                Bound::Included(ikey.as_slice()),
                Direction::Forward,
            )?;
            rows.next().transpose()?
        };
        match found {
            Some((h, mut old)) => {
                if let Some(slot) = old.get_mut(self.msg) {
                    *slot = FieldValue::Null;
                }
                w.update(self.table, h, &old)
            }
            None => w.insert(self.table, &row).map(drop),
        }
    }

    pub(crate) fn unregister(
        &self,
        w: &mut dyn WriteTxn,
        node: (u32, RefId),
        key: &[(usize, FieldValue)],
    ) -> StoreResult<bool> {
        let row = self.row(node, key);
        let ikey = self.index_key(&row);
        let found = {
            let mut rows = w.range(
                self.table,
                self.by_key,
                Bound::Included(ikey.as_slice()),
                Bound::Included(ikey.as_slice()),
                Direction::Forward,
            )?;
            rows.next().transpose()?
        };
        match found {
            Some((h, _)) => {
                w.delete(self.table, h)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

fn source_of(main: &TableInfo, f: &ibschema::storage::FieldInfo) -> Option<FieldId> {
    match (f.std, f.md) {
        (Some(StdField::Period), _) => main.field_by_std(StdField::Period),
        (Some(StdField::Recorder), _) => main.field_by_std(StdField::Recorder),
        (None, Some(md)) => main
            .fields
            .iter()
            .position(|m| m.md == Some(md) && !m.implicit && m.std.is_none())
            .and_then(|p| u16::try_from(p).ok())
            .map(FieldId),
        _ => None,
    }
}

enum Recipients {
    Auto {
        plans: Vec<NodeTable>,
        sender: Option<(u32, RefId)>,
    },
    Listed(Vec<(u32, RefId)>),
}

pub(crate) struct Registration<'a> {
    pub(crate) changes: ChangeTable<'a>,
    recipients: Recipients,
    params: std::rc::Rc<ExchangeParams>,
}

impl<'a> Registration<'a> {
    pub(crate) fn for_write(
        ex: &mut Execution,
        app: &'a Application,
        obj: ObjId,
        params: &std::rc::Rc<ExchangeParams>,
        auto_before: bool,
    ) -> CallResult<Option<Registration<'a>>> {
        if auto_before != params.auto_fill() {
            return Err(refusal("Получатели.АвтоЗаполнение изменено в обработчике").into());
        }
        let cleared = params.take_cleared();
        let sender = match params.sender_ref() {
            None => None,
            Some(r) => Some((
                app.model()
                    .storage_of(r.obj)
                    .and_then(|s| s.ref_number)
                    .ok_or_else(|| internal("a sender without a reference table"))?,
                r.id,
            )),
        };
        let recipients = if params.auto_fill() {
            let plans = auto_plans(app, obj);
            if plans.is_empty() {
                return Ok(None);
            }
            if cleared {
                return Err(refusal("Получатели.Очистить при авторегистрации").into());
            }
            let off = separation_off(
                ex,
                app,
                plans
                    .iter()
                    .map(|p| app.model().storage_of(*p).map(|s| s.main)),
            )?;
            Recipients::Auto {
                plans: plans
                    .into_iter()
                    .map(|p| NodeTable::of_area(app, p, off))
                    .collect::<Result<_, HostError>>()?,
                sender,
            }
        } else {
            let kept: Vec<(u32, RefId)> = params
                .kept()
                .into_iter()
                .filter(|n| Some(*n) != sender)
                .collect();
            if kept.is_empty() {
                return Ok(None);
            }
            Recipients::Listed(kept)
        };
        let off = separation_off(ex, app, [change_table_of(app, obj)])?;
        let Some(changes) = ChangeTable::of_area(app, obj, off)? else {
            return Err(refusal("получатели у объекта вне состава планов обмена").into());
        };
        Ok(Some(Registration {
            changes,
            recipients,
            params: params.clone(),
        }))
    }

    pub(crate) fn nodes(&self, r: &dyn ReadTxn) -> StoreResult<Vec<(u32, RefId)>> {
        match &self.recipients {
            Recipients::Listed(nodes) => Ok(nodes.clone()),
            Recipients::Auto { plans, sender } => {
                let mut out = Vec::new();
                for p in plans {
                    out.extend(p.nodes(r)?.into_iter().filter(|n| Some(*n) != *sender));
                }
                Ok(out)
            }
        }
    }

    pub(crate) fn apply(
        &self,
        w: &mut dyn WriteTxn,
        nodes: &[(u32, RefId)],
        key: &[(usize, FieldValue)],
    ) -> StoreResult<()> {
        for node in nodes {
            self.changes.register(w, *node, key)?;
        }
        Ok(())
    }

    pub(crate) fn done(&self, nodes: &[(u32, RefId)]) {
        if matches!(self.recipients, Recipients::Auto { .. }) {
            self.params.keep(nodes.to_vec());
        }
    }
}

pub(crate) fn of_records<'a>(
    ex: &mut Execution,
    app: &'a Application,
    obj: ObjId,
) -> CallResult<Option<Registration<'a>>> {
    let params = ExchangeParams::new()?;
    let auto = params.auto_fill();
    Registration::for_write(ex, app, obj, &params, auto)
}

pub(crate) fn node_arg(
    ex: &mut Execution,
    app: &Application,
    method: &str,
    v: &Value,
) -> CallResult<(ObjId, (u32, RefId))> {
    node_arg_in(ex, app, method, v, false)
}

fn node_arg_in(
    ex: &mut Execution,
    app: &Application,
    method: &str,
    v: &Value,
    separated: bool,
) -> CallResult<(ObjId, (u32, RefId))> {
    if bsl_stdlib::array_items(v).is_some() {
        return Err(refusal(&format!("{method}: массив узлов")).into());
    }
    let Some(r) = crate::values::refs::as_ref(v) else {
        return Err(crate::meta::type_mismatch(1).into());
    };
    if app.model().obj(r.obj).kind != ObjKind::ExchangePlan {
        return Err(crate::meta::type_mismatch(1).into());
    }
    if r.id.is_nil() {
        return Err(crate::select::value_mismatch(1).into());
    }
    let nodes = NodeTable::of_area(app, r.obj, separated)?;
    let txn = CallTxn::of_call(ex);
    let this = {
        let mut view = crate::read::read_view(ex, txn.as_deref(), app)?;
        let rd = view.txn();
        let mut key = nodes.key_prefix.clone();
        key.push(FieldValue::Ref {
            table: nodes.number,
            id: r.id,
        });
        let found = rd
            .range(
                nodes.table,
                IndexId::Id,
                Bound::Included(&key[..]),
                Bound::Included(&key[..]),
                Direction::Forward,
            )
            .and_then(|mut it| it.next().transpose())
            .map_err(|e| crate::read::store_call_error(ex, e))?;
        match found {
            None => return Err(refusal(&format!("{method}: узел, которого нет в базе")).into()),
            Some((_, row)) => is_this_node(row.get(nodes.predefined)),
        }
    };
    if this {
        return Err(crate::select::value_mismatch(1).into());
    }
    Ok((r.obj, (nodes.number, r.id)))
}

fn data_arg(
    app: &Application,
    method: &str,
    register: bool,
    plan: ObjId,
    v: &Value,
) -> Result<(ObjId, Key), CallError> {
    let in_content = |obj: ObjId| plans_of(app, obj).iter().any(|(p, _)| *p == plan);
    if let Some(r) = crate::values::refs::as_ref(v) {
        let kind = app.model().obj(r.obj).kind;
        if kind != ObjKind::Catalog {
            return Err(refusal(&format!(
                "{method}: ссылка вида {}",
                kind.name(platform_catalog::messages::Lang::Ru)
            ))
            .into());
        }
        if r.id.is_nil() || !in_content(r.obj) {
            return Err(crate::select::value_mismatch(2).into());
        }
        let number = app
            .model()
            .storage_of(r.obj)
            .and_then(|s| s.ref_number)
            .ok_or_else(|| internal("a catalog without a reference table"))?;
        return Ok((r.obj, Key::Ref(number, r.id)));
    }
    if let Some(crate::meta::MdKey::Path(crate::model::MdPath::Object(obj))) =
        crate::meta::key_of(v)
    {
        let kind = app.model().obj(obj).kind;
        let whole = matches!(
            kind,
            ObjKind::Catalog | ObjKind::Document | ObjKind::InformationRegister
        );
        if kind != ObjKind::Constant && !(whole && register) {
            return Err(refusal(&format!(
                "{method}: объект метаданных вида {}",
                kind.name(platform_catalog::messages::Lang::Ru)
            ))
            .into());
        }
        if !in_content(obj) {
            return Err(crate::select::value_mismatch(2).into());
        }
        if whole {
            return Ok((obj, Key::All));
        }
        return Ok((obj, Key::Constant(app.model().obj(obj).md)));
    }
    Err(refusal(&format!("{method}: данные этого вида")).into())
}

fn array_arg(
    app: &Application,
    method: &str,
    plan: ObjId,
    items: &[Value],
) -> Result<(ObjId, Key), CallError> {
    let mut found: Option<(ObjId, u32)> = None;
    let mut ids = Vec::with_capacity(items.len());
    for v in items {
        if crate::values::refs::as_ref(v).is_none() {
            return Err(refusal(&format!("{method}: массив не из ссылок")).into());
        }
        let (obj, key) = data_arg(app, method, true, plan, v)?;
        let Key::Ref(number, id) = key else {
            return Err(internal("a reference without its key").into());
        };
        match found {
            None => found = Some((obj, number)),
            Some((o, _)) if o != obj => {
                return Err(refusal(&format!("{method}: массив ссылок разных объектов")).into());
            }
            Some(_) => {}
        }
        ids.push(id);
    }
    let Some((obj, number)) = found else {
        return Err(refusal(&format!("{method}: пустой массив")).into());
    };
    Ok((obj, Key::Refs(number, ids)))
}

enum Key {
    Ref(u32, RefId),
    Refs(u32, Vec<RefId>),
    Constant(crate::model::Uuid16),
    All,
}

fn all_keys(
    ex: &mut Execution,
    app: &Application,
    method: &str,
    obj: ObjId,
    changes: &ChangeTable<'_>,
) -> CallResult<Vec<Vec<(usize, FieldValue)>>> {
    let model = app.model();
    let def = model.obj(obj);
    let st = model
        .storage_of(obj)
        .ok_or_else(|| internal("an object of the content without storage"))?;
    let main = app
        .store()
        .storage()
        .try_table(st.main)
        .ok_or_else(|| internal("no main table"))?;
    if !main.separators.is_empty() {
        return Err(refusal(&format!("{method}: разделённые данные")).into());
    }
    let register = def.kind == ObjKind::InformationRegister;
    let (fields, number) = if register {
        if def.behavior.write_mode != Some(crate::model::InfoRegWriteMode::Independent) {
            return Err(refusal(&format!("{method}: регистр, подчинённый регистратору")).into());
        }
        let sources = changes.key_sources(main)?;
        let by_period = sources
            .iter()
            .any(|f| main.field(*f).and_then(|fi| fi.std) == Some(StdField::Period));
        let periodic = def
            .fields
            .iter()
            .any(|f| f.std == Some(crate::model::StdAttr::Period));
        if periodic && !by_period {
            return Err(refusal(&format!(
                "{method}: периодический регистр без основного отбора по периоду"
            ))
            .into());
        }
        let dimensions = def
            .fields
            .iter()
            .filter(|f| f.role == crate::model::FieldRole::Dimension)
            .count();
        if sources.len() - usize::from(by_period) != dimensions {
            return Err(refusal(&format!(
                "{method}: регистр с измерением вне основного отбора"
            ))
            .into());
        }
        (sources, 0)
    } else {
        let id = main
            .field_by_std(StdField::Id)
            .ok_or_else(|| internal("a main table without a reference"))?;
        let number = st
            .ref_number
            .ok_or_else(|| internal("an object without a reference table"))?;
        app.predefined()
            .ensure(app, obj, &crate::predefined::AreaKey::default())?;
        (vec![id], number)
    };
    let txn = CallTxn::of_call(ex);
    let mut view = crate::read::read_view(ex, txn.as_deref(), app)?;
    let _memory = crate::codes::open_read(ex, &mut view)?;
    let rd = view.txn();
    let rows = rd
        .scan_fields(st.main, &fields, None)
        .map_err(|e| crate::read::store_call_error(ex, e))?;
    let mut keys = Vec::new();
    let mut bytes = 0u64;
    for item in rows {
        ex.charge(1)?;
        let (_, row) = item.map_err(|e| crate::read::store_call_error(ex, e))?;
        let key = if register {
            changes.key_of_row(main, &row)?
        } else {
            let cell = fields.first().and_then(|f| row.get(usize::from(f.0)));
            let Some(FieldValue::Ref { id, .. }) = cell else {
                return Err(internal("a row without a reference").into());
            };
            changes.key_ref(number, *id)?
        };
        bytes = bytes.saturating_add(crate::read_budget::slots::<FieldValue>(
            key.len().saturating_add(1),
        ));
        crate::read_budget::reserve(ex, bytes)?;
        keys.push(key);
    }
    Ok(keys)
}

fn constant_has_row(ex: &mut Execution, app: &Application, obj: ObjId) -> CallResult<bool> {
    let st = app
        .model()
        .storage_of(obj)
        .ok_or_else(|| internal("a constant without storage"))?;
    let txn = CallTxn::of_call(ex);
    let mut view = crate::read::read_view(ex, txn.as_deref(), app)?;
    let _memory = crate::codes::open_read(ex, &mut view)?;
    let rd = view.txn();
    let mut rows = rd
        .scan_fields(st.main, &[], None)
        .map_err(|e| crate::read::store_call_error(ex, e))?;
    match rows.next() {
        None => Ok(false),
        Some(item) => item
            .map(|_| true)
            .map_err(|e| crate::read::store_call_error(ex, e)),
    }
}

pub(crate) fn registered_call(
    ex: &mut Execution,
    app: &Arc<Application>,
    args: &[Arg],
) -> CallResult<Value> {
    const METHOD: &str = "ИзменениеЗарегистрировано";
    let node_v = crate::meta::arg_value(ex, args, 0)?;
    node_arg(ex, app, METHOD, &node_v)?;
    Err(HostError::not_implemented(
        "ПланыОбменаМенеджер",
        &format!("{METHOD}: проверка регистрации"),
    )
    .into())
}

pub(crate) fn manager_call(
    ex: &mut Execution,
    app: &Arc<Application>,
    register: bool,
    args: &[Arg],
) -> CallResult<Value> {
    let method = if register {
        "ЗарегистрироватьИзменения"
    } else {
        "УдалитьРегистрациюИзменений"
    };
    if app.options().read_only_scope.is_some() {
        return Err(refusal(&format!(
            "{method}: приложение только для чтения (read_scope)"
        ))
        .into());
    }
    let privileged = ex.effective_flags().privileged;
    let in_call = crate::session::call_ctx(ex).map(|c| c.sess.user().no_users);
    if !(in_call == Some(true) || (privileged && in_call.is_some())) {
        return Err(HostError::not_implemented("P6", "application write security provider").into());
    }
    let node_v = crate::meta::arg_value(ex, args, 0)?;
    let (plan, node) = node_arg_in(ex, app, method, &node_v, register)?;
    let data = crate::meta::arg_value(ex, args, 1)?;
    if matches!(data, Value::Undefined) {
        return Err(refusal(&format!("{method}: без данных")).into());
    }
    if !register && matches!(data, Value::Number(_)) {
        return crate::exchange_msg::delete_numbered(ex, app, plan, node, &data);
    }
    let (obj, key) = match bsl_stdlib::array_items(&data) {
        Some(items) if register => array_arg(app, method, plan, &items)?,
        Some(_) => return Err(refusal(&format!("{method}: массив данных")).into()),
        None => data_arg(app, method, register, plan, &data)?,
    };
    let changes = ChangeTable::of_area(app, obj, register)?
        .ok_or_else(|| internal("an object of the content of a plan without a table of changes"))?;
    if register && matches!(key, Key::Constant(_)) && !constant_has_row(ex, app, obj)? {
        return Err(refusal(&format!("{method}: константа без строки")).into());
    }
    let keys = match key {
        Key::Ref(number, id) => vec![changes.key_ref(number, id)?],
        Key::Refs(number, ids) => ids
            .into_iter()
            .map(|id| changes.key_ref(number, id))
            .collect::<Result<_, _>>()?,
        Key::Constant(md) => vec![changes.key_constant(md)?],
        Key::All => all_keys(ex, app, method, obj, &changes)?,
    };
    let txn = CallTxn::of_call(ex).ok_or_else(|| internal("a registration outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    txn.begin();
    let done = if keys.is_empty() {
        Ok(())
    } else {
        txn.with_write(&**app, |w| {
            for key in &keys {
                if register {
                    changes.register(w, node, key)?;
                } else {
                    changes.unregister(w, node, key)?;
                }
            }
            Ok(())
        })
    };
    txn.no_data_event();
    let ended = match done {
        Ok(()) => txn.commit(&**app).map_err(|e| e.call_error(ex)),
        Err(e) => {
            let _ = txn.rollback(&**app);
            Err(e.call_error(ex))
        }
    };
    ended.map(|_| Value::Undefined)
}
