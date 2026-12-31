use crate::Application;
use crate::errors::{self, keys};
use crate::model::{ObjDef, ObjId, ObjKind, ObjStorage, StdAttr};
use crate::objects::{ObjectInstance, WriteStamp};
use crate::predefined::{AreaKey, blank_row};
use crate::read_budget as budget;
use crate::txn::{CallTxn, Commit, TxnError};
use crate::values::field::to_field;
use crate::values::refs::RefValue;
use crate::write_hooks::{self, DocWrite, DocumentModes, WriteCtx};
use bsl_vm::{CallResult, Category, CategorySet, Execution, HostError, Value};
use ibschema::fields::{FieldValue, encode};
use ibschema::names::StdField;
use ibschema::storage::{IndexId, TableId, TableInfo};
use ibschema::store::{Direction, RowHandle, StoreError, StoreResult, WriteTxn};
use ibschema::values::RefId;
use platform_catalog::messages::Lang;
use std::ops::Bound;
use std::rc::Rc;

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

fn l5(key: &str) -> HostError {
    match errors::msg(key) {
        Some(m) => HostError::text(m.ru, m.en),
        None => internal(key),
    }
}

pub(crate) fn use_error(key: &str) -> HostError {
    let mut e = l5(key);
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::ScriptRuntimeError,
        Category::ScriptUseError,
    ]));
    e
}

fn other_error(mut e: HostError) -> HostError {
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::ScriptRuntimeError,
        Category::OtherError,
    ]));
    e
}

fn ref_not_unique(table: &str) -> HostError {
    let text = |lang| {
        format!(
            "{}\n{}",
            errors::render(keys::REF_NOT_UNIQUE, &[], lang),
            errors::render(keys::REF_NOT_UNIQUE_TABLE, &[table], lang)
        )
    };
    other_error(HostError::text(&text(Lang::Ru), &text(Lang::En)))
}

struct Plan<'a> {
    app: &'a Application,
    def: &'a ObjDef,
    st: &'a ObjStorage,
    main: &'a TableInfo,
    number: u32,
}

impl<'a> Plan<'a> {
    fn new(app: &'a Application, inst: &ObjectInstance) -> Result<Plan<'a>, HostError> {
        let def = app.model().obj(inst.obj);
        let refuse = |what: &str| {
            HostError::not_implemented(&inst.type_name(), &format!("Записать: {what}"))
        };
        if !matches!(
            def.kind,
            ObjKind::Catalog
                | ObjKind::Document
                | ObjKind::ExchangePlan
                | ObjKind::ChartOfCharacteristicTypes
                | ObjKind::BusinessProcess
                | ObjKind::Task
        ) {
            return Err(refuse("вид объекта"));
        }
        if def.kind == ObjKind::ExchangePlan
            && let Some(what) = node_refusal(app, inst)
        {
            return Err(refuse(what));
        }
        inst.taken_whole()?;
        inst.refuse_group_without_hierarchy("Записать")?;
        if app.options().read_only_scope.is_some() {
            return Err(refuse("приложение только для чтения (read_scope)"));
        }
        let st = app
            .model()
            .storage_of(inst.obj)
            .ok_or_else(|| internal("the object has no storage"))?;
        let number = st
            .ref_number
            .ok_or_else(|| internal("the object has no reference table"))?;
        let map = app.store().storage();
        let main = map
            .try_table(st.main)
            .ok_or_else(|| internal("no main table"))?;
        let separated = !main.separators.is_empty()
            || st.tabular.iter().any(|(t, _)| {
                map.try_table(*t)
                    .is_some_and(|ti| !ti.separators.is_empty())
            });
        if separated && app.options().area().is_none() {
            return Err(refuse("данные разделены, область данных не задана"));
        }
        Ok(Plan {
            app,
            def,
            st,
            main,
            number,
        })
    }

    fn key(&self, ti: &TableInfo, id: RefId) -> Result<Vec<FieldValue>, HostError> {
        let mut key = if ti.key_index.as_ref().is_some_and(|k| k.prefix != 0) {
            let scope = self
                .app
                .options()
                .area()
                .ok_or_else(|| internal("separated table without an area"))?;
            scope
                .area(ti)
                .map_err(|_| internal("invalid bound write area"))?
        } else {
            Vec::new()
        };
        key.push(FieldValue::Ref {
            table: self.number,
            id,
        });
        Ok(key)
    }
}

pub(crate) fn node_type_observed(f: &crate::model::FieldDef) -> bool {
    !f.types.atoms.is_empty()
        && f.types.atoms.iter().all(|a| {
            matches!(
                a,
                crate::model::TypeAtom::Number | crate::model::TypeAtom::Bool
            )
        })
}

fn node_refusal(app: &Application, inst: &ObjectInstance) -> Option<&'static str> {
    let model = app.model();
    let def = model.obj(inst.obj);
    let flag = |name: &str| {
        model.config.object(def.md).is_none_or(|md| {
            !matches!(md.prop(name), Some(md_model::Value::Bool(false)))
                && !matches!(md.prop(name), Some(md_model::Value::Text(t)) if t == "false")
        })
    };
    if inst.loading() {
        return Some("ОбменДанными.Загрузка узла");
    }
    if flag("DistributedInfoBase") {
        return Some("план обмена распределённой базы");
    }
    if flag("IncludeConfigurationExtensions") {
        return Some("план обмена с данными расширений");
    }
    if crate::history::kept(app, inst.obj) {
        return Some("план обмена с историей данных");
    }
    let own = def.fields.iter().any(|f| f.std.is_none()) || !def.tabular.is_empty();
    let observed = def
        .fields
        .iter()
        .filter(|f| f.std.is_none())
        .all(node_type_observed);
    let (is_new, section_changed) = {
        let st = inst.state.borrow();
        (st.is_new, st.tabular.iter().any(|t| t.touched()))
    };
    if own && ((is_new && !observed) || section_changed) {
        return Some("план обмена со своими реквизитами или табличными частями");
    }
    let this_node = def
        .fields
        .iter()
        .position(|f| f.std == Some(StdAttr::ThisNode))
        .is_some_and(|i| {
            let st = inst.state.borrow();
            !st.is_new && matches!(st.row.fields.get(i), Some(Value::Bool(true)))
        });
    if this_node {
        return Some("этот узел");
    }
    None
}

struct TabJob {
    table: TableId,
    key: Vec<FieldValue>,
    rows: Vec<Vec<FieldValue>>,
    key_col: Option<usize>,
    line_col: Option<usize>,
    assigned: Option<Vec<bool>>,
}

fn same_cell(a: &FieldValue, b: &FieldValue) -> bool {
    match (a, b) {
        (FieldValue::Number(x), FieldValue::Number(y)) => x.eq_value(y),
        _ => a == b,
    }
}

enum LineWrite {
    Delete(RowHandle),
    Update(RowHandle, Vec<FieldValue>),
    Insert(Vec<FieldValue>),
}

struct LineUpdate {
    handle: RowHandle,
    had: i64,
    key: i64,
    row: Vec<FieldValue>,
}

fn in_free_order(mut updates: Vec<LineUpdate>) -> Vec<LineWrite> {
    let mut held: std::collections::HashSet<i64> = updates.iter().map(|u| u.had).collect();
    let mut out = Vec::with_capacity(updates.len());
    loop {
        let before = updates.len();
        let mut waiting = Vec::new();
        while let Some(u) = updates.pop() {
            if u.key == u.had || !held.contains(&u.key) {
                held.remove(&u.had);
                out.push(LineWrite::Update(u.handle, u.row));
            } else {
                waiting.push(u);
            }
        }
        waiting.reverse();
        updates = waiting;
        if updates.is_empty() || updates.len() == before {
            break;
        }
    }
    out.extend(updates.iter().map(|u| LineWrite::Delete(u.handle)));
    out.extend(updates.into_iter().map(|u| LineWrite::Insert(u.row)));
    out
}

impl TabJob {
    fn by_line(&self, stored: &[(RowHandle, Vec<FieldValue>)]) -> Option<Vec<LineWrite>> {
        let assigned = self.assigned.as_ref()?;
        if stored.len() != assigned.len() || stored.len() > self.rows.len() {
            return None;
        }
        let (line, key) = (self.line_col?, self.key_col?);
        let int = |r: &[FieldValue], c: usize| match r.get(c) {
            Some(FieldValue::Number(n)) => n.to_string().parse::<i64>().ok(),
            _ => None,
        };
        let same = |a: &[FieldValue], b: &[FieldValue]| {
            a.iter()
                .zip(b)
                .enumerate()
                .all(|(i, (x, y))| i == key || same_cell(x, y))
        };
        let mut by_number = std::collections::HashMap::with_capacity(stored.len());
        for (handle, was) in stored {
            by_number.insert(int(was, line)?, (*handle, int(was, key)?, was));
        }
        let mut old = Vec::with_capacity(assigned.len());
        let mut next = 0i64;
        for (row, assigned) in self.rows.iter().zip(assigned) {
            let at = int(row, line)?;
            let (handle, had, was) = *by_number.get(&at)?;
            let stays = !assigned && same(was, row);
            if stays {
                next = next.max(had);
            }
            old.push((handle, had, stays));
        }
        let mut old = old.into_iter();
        let mut updates = Vec::new();
        let mut added = Vec::new();
        for row in &self.rows {
            let was = old.next();
            if was.is_some_and(|(_, _, stays)| stays) {
                continue;
            }
            next = next.saturating_add(1);
            let mut row = row.clone();
            if let Some(cell) = row.get_mut(key) {
                *cell = FieldValue::Number(ibschema::Numeric::from_i64(next));
            }
            match was {
                Some((h, had, _)) => updates.push(LineUpdate {
                    handle: h,
                    had,
                    key: next,
                    row,
                }),
                None => added.push(LineWrite::Insert(row)),
            }
        }
        let mut out = in_free_order(updates);
        out.append(&mut added);
        Some(out)
    }
}

struct Edits {
    main: Vec<(usize, FieldValue)>,
    tabs: Vec<TabJob>,
}

fn set_std(row: &mut [FieldValue], ti: &TableInfo, std: StdField, v: FieldValue) {
    if let Some(slot) = ti
        .field_by_std(std)
        .and_then(|fid| row.get_mut(usize::from(fid.0)))
    {
        *slot = v;
    }
}

fn edits(
    ex: &mut Execution,
    plan: &Plan<'_>,
    inst: &ObjectInstance,
    id: RefId,
    is_new: bool,
) -> CallResult<Edits> {
    let map = plan.app.store().storage();
    let mut main = Vec::new();
    let group = inst.folder_flag().unwrap_or(false);
    {
        let st = inst.state.borrow();
        for (i, f) in plan.def.fields.iter().enumerate() {
            let Some(fid) = plan.st.fields.get(i).copied().flatten() else {
                continue;
            };
            let col = usize::from(fid.0);
            match f.std {
                Some(StdAttr::PredefinedDataName) => {
                    if crate::write_checks::clears_predefined_name(inst, i) {
                        main.push((col, crate::write_checks::cleared_id()));
                    }
                    continue;
                }
                Some(StdAttr::Ref | StdAttr::Predefined) => continue,
                Some(StdAttr::IsFolder) => {
                    if is_new {
                        main.push((col, FieldValue::Bool(!group)));
                    }
                    continue;
                }
                _ => {}
            }
            let type_of_group = group
                && f.std == Some(StdAttr::ValueType)
                && matches!(st.attributes.get(i), Some(Some(_)));
            if (is_new && inst.hidden(i) || type_of_group)
                && encode(plan.main, fid, &FieldValue::Null).is_ok()
            {
                main.push((col, FieldValue::Null));
                continue;
            }
            if let Some(Some(v)) = st.attributes.get(i) {
                let stored = if f.std == Some(StdAttr::ValueType) {
                    crate::values::field::value_type_to_field(ex, f, v)?
                } else {
                    to_field(plan.app, f, v)?
                };
                main.push((col, stored));
            }
        }
        for (j, f) in plan.def.common.iter().enumerate() {
            let (Some(fid), Some(Some(v))) =
                (plan.st.common.get(j).copied().flatten(), st.common.get(j))
            else {
                continue;
            };
            main.push((usize::from(fid.0), to_field(plan.app, f, v)?));
        }
    }
    let tabs = inst.state.borrow().tabular.clone();
    let mut jobs = Vec::new();
    for (t, tab) in tabs.iter().enumerate() {
        let lines = tab.lines();
        if if is_new {
            lines.is_empty()
        } else {
            !tab.touched()
        } {
            continue;
        }
        let (Some((table, ids)), Some(td)) = (plan.st.tabular.get(t), plan.def.tabular.get(t))
        else {
            return Err(internal("no table of the section").into());
        };
        let ti = map
            .try_table(*table)
            .ok_or_else(|| internal("no table of the section"))?;
        let mut hints = vec![None; ti.fields.len()];
        for (f, fid) in td.fields.iter().zip(ids) {
            if let Some(slot) = fid.and_then(|fid| hints.get_mut(usize::from(fid.0))) {
                *slot = Some(f);
            }
        }
        let mut rows = Vec::with_capacity(lines.len());
        for (j, line) in lines.iter().enumerate() {
            ex.charge(1)?;
            let number = FieldValue::Number(ibschema::Numeric::from_i64(
                i64::try_from(j + 1).unwrap_or(i64::MAX),
            ));
            let mut row = blank_row(plan.app, ti, &hints);
            set_std(
                &mut row,
                ti,
                StdField::Id,
                FieldValue::Ref {
                    table: plan.number,
                    id,
                },
            );
            let key = FieldValue::Number(ibschema::Numeric::from_i64(
                i64::try_from(if is_new { j } else { j + 1 }).unwrap_or(i64::MAX),
            ));
            set_std(&mut row, ti, StdField::KeyField, key);
            for ((c, f), fid) in td.fields.iter().enumerate().zip(ids) {
                let Some(slot) = fid.and_then(|fid| row.get_mut(usize::from(fid.0))) else {
                    continue;
                };
                *slot = if f.std == Some(StdAttr::LineNumber) {
                    number.clone()
                } else {
                    match line.get(c) {
                        Some(v) => to_field(plan.app, f, v)?,
                        None => continue,
                    }
                };
            }
            rows.push(row);
        }
        jobs.push(TabJob {
            table: *table,
            key: plan.key(ti, id)?,
            rows,
            key_col: ti
                .field_by_std(StdField::KeyField)
                .map(|f| usize::from(f.0)),
            line_col: td
                .fields
                .iter()
                .zip(ids)
                .find(|(f, _)| f.std == Some(StdAttr::LineNumber))
                .and_then(|(_, fid)| fid.map(|f| usize::from(f.0))),
            assigned: tab.written_by_line(),
        });
    }
    Ok(Edits { main, tabs: jobs })
}

fn apply(row: &mut [FieldValue], edits: &[(usize, FieldValue)]) {
    for (col, v) in edits {
        if let Some(slot) = row.get_mut(*col) {
            *slot = v.clone();
        }
    }
}

fn fill_storages(row: &mut [FieldValue], cols: &[usize]) {
    for col in cols {
        if let Some(slot) = row.get_mut(*col)
            && matches!(slot, FieldValue::Null)
        {
            *slot = FieldValue::Storage(crate::values::field::EMPTY_STORAGE.to_vec());
        }
    }
}

pub(crate) fn row_version(row: &[FieldValue]) -> Option<String> {
    row.iter().find_map(|v| match v {
        FieldValue::RowVersion(w) => Some(query_ir::convert::data_version(w)),
        _ => None,
    })
}

enum Stored {
    Done,
    Refused(HostError),
    Conflict,
}

fn outside_call() -> HostError {
    internal("the write of an object outside a call")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DataWrite {
    NoUsers,
    Privileged,
    Allowed,
    Denied,
}

pub(crate) fn user_refusal(what: &str) -> HostError {
    HostError::not_implemented("P6", &format!("запись данных под пользователем: {what}"))
}

pub(crate) fn data_write(
    ex: &mut Execution,
    app: &Application,
    md: crate::model::Uuid16,
    rights: &[&str],
) -> Result<DataWrite, HostError> {
    asked_rights(ex, app, md, rights, Asked::Rights)
}

pub(crate) fn data_write_by_rows(
    ex: &mut Execution,
    app: &Application,
    md: crate::model::Uuid16,
    rights: &[&str],
) -> Result<DataWrite, HostError> {
    asked_rights(ex, app, md, rights, Asked::ByRows)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Asked {
    Rights,
    ByRows,
    Later,
}

fn asked_rights(
    ex: &mut Execution,
    app: &Application,
    md: crate::model::Uuid16,
    rights: &[&str],
    conditions: Asked,
) -> Result<DataWrite, HostError> {
    let privileged = ex.effective_flags().privileged;
    let Some(ctx) = crate::session::call_ctx(ex) else {
        return Err(HostError::not_implemented(
            "P6",
            "application write security provider",
        ));
    };
    if ctx.sess.user().no_users {
        return Ok(DataWrite::NoUsers);
    }
    if privileged {
        return Ok(DataWrite::Privileged);
    }
    let user = ctx.sess.user().clone();
    let config = &app.model().config;
    let Some(obj) = config.object(md) else {
        return Err(user_refusal("объект вне конфигурации"));
    };
    let mut asked = Vec::with_capacity(rights.len());
    for name in rights {
        let Some(right) = md_model::parts::Right::from_name(name) else {
            return Err(user_refusal(&format!("право {name} не найдено")));
        };
        if !right.is_applicable(obj.kind) {
            return Err(user_refusal(&format!("вид объекта без права {name}")));
        }
        asked.push(right);
    }
    if conditions != Asked::Later {
        for &right in &asked {
            let found = crate::records::in_call(ex, app, &user, md, right)?;
            if conditions == Asked::ByRows
                && matches!(found, crate::records::Records::Conditions(_))
            {
                continue;
            }
            if let Some(why) = found.refusal() {
                return Err(user_refusal(&format!(
                    "ограничение на уровне записей: {why}"
                )));
            }
        }
    }
    let target = crate::rights::RightTarget::Object(md);
    Ok(
        if asked
            .iter()
            .all(|r| app.has_right(&user, target, crate::rights::Right(*r)))
        {
            DataWrite::Allowed
        } else {
            DataWrite::Denied
        },
    )
}

pub(crate) fn admit_insert(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    method: &str,
) -> CallResult<()> {
    if crate::session::call_ctx(ex).is_none() {
        return Ok(());
    }
    let md = app.model().obj(obj).md;
    match asked_rights(ex, app, md, &["Insert"], Asked::Later)? {
        DataWrite::NoUsers | DataWrite::Privileged => Ok(()),
        _ if method == "СоздатьГруппу" || method == "СоздатьУзел" => {
            Err(user_refusal(method).into())
        }
        DataWrite::Allowed => Ok(()),
        DataWrite::Denied => Err(crate::rights::access_violation().into()),
    }
}

pub(crate) fn stored_is_read(
    ex: &mut Execution,
    app: &Application,
    md: crate::model::Uuid16,
) -> CallResult<()> {
    match data_write_by_rows(ex, app, md, &["Read"])? {
        DataWrite::Denied => {
            Err(user_refusal("изменение записанного объекта без права Чтение").into())
        }
        DataWrite::NoUsers | DataWrite::Privileged | DataWrite::Allowed => Ok(()),
    }
}

fn admit_write(
    ex: &mut Execution,
    app: &Application,
    inst: &ObjectInstance,
    def: &ObjDef,
    document: Option<&DocumentModes>,
) -> CallResult<()> {
    let is_new = inst.state.borrow().is_new;
    let op = document.map(|m| m.op);
    let base_right = if is_new { "Insert" } else { "Update" };
    let asked = match data_write_by_rows(ex, app, def.md, &[base_right])? {
        DataWrite::NoUsers | DataWrite::Privileged => return Ok(()),
        asked => asked,
    };
    if def.kind == ObjKind::ExchangePlan {
        return Err(user_refusal("запись узла плана обмена").into());
    }
    if asked == DataWrite::Denied {
        return Err(crate::rights::access_violation().into());
    }
    if !is_new {
        stored_is_read(ex, app, def.md)?;
    }
    let std_flag = |ex: &mut Execution, std: StdAttr| -> CallResult<bool> {
        match def.fields.iter().position(|f| f.std == Some(std)) {
            Some(i) => Ok(matches!(inst.attr(ex, i)?, Value::Bool(true))),
            None => Ok(false),
        }
    };
    match op {
        Some(DocWrite::Post) => {
            if !std_flag(ex, StdAttr::DeletionMark)?
                && data_write(ex, app, def.md, &["Posting"])? == DataWrite::Denied
            {
                return Err(crate::rights::access_violation().into());
            }
        }
        Some(DocWrite::Unpost) => {
            if data_write(ex, app, def.md, &["UndoPosting"])? == DataWrite::Denied {
                return Err(crate::rights::access_violation().into());
            }
        }
        Some(DocWrite::Mark(true)) => {
            if std_flag(ex, StdAttr::Posted)?
                && data_write(ex, app, def.md, &["UndoPosting"])? == DataWrite::Denied
            {
                return Err(crate::rights::access_violation().into());
            }
        }
        None | Some(DocWrite::Write) | Some(DocWrite::Mark(false)) => {}
    }
    let auto_fill = inst.exchange()?.auto_fill();
    plans_read(ex, app, def.id, auto_fill)
}

pub(crate) fn plans_read(
    ex: &mut Execution,
    app: &Application,
    obj: ObjId,
    auto_fill: bool,
) -> CallResult<()> {
    if !auto_fill {
        return Ok(());
    }
    let Some(ctx) = crate::session::call_ctx(ex) else {
        return Err(outside_call().into());
    };
    let user = ctx.sess.user();
    if user.no_users {
        return Ok(());
    }
    let read = md_model::parts::Right::from_name("Read")
        .ok_or_else(|| internal("the right Read is not known"))?;
    for plan in crate::changes::auto_plans(app, obj) {
        let md = app.model().obj(plan).md;
        if !app.has_right(
            user,
            crate::rights::RightTarget::Object(md),
            crate::rights::Right(read),
        ) {
            return Err(user_refusal("объект плана обмена без права Чтение на план").into());
        }
    }
    Ok(())
}

pub(crate) fn write(ex: &mut Execution, inst: &Rc<ObjectInstance>) -> CallResult<()> {
    write_with(ex, inst, None)
}

fn document_modes(
    ex: &mut Execution,
    inst: &ObjectInstance,
    args: &[bsl_vm::Arg],
) -> CallResult<DocumentModes> {
    let refuse = |what: &str| -> bsl_vm::CallError {
        HostError::not_implemented(&inst.type_name(), &format!("Записать: {what}")).into()
    };
    let enum_type = |name: &str| platform_catalog::catalog().find_type(name);
    let mode = crate::meta::arg_value(ex, args, 0)?;
    let op = match &mode {
        Value::Undefined => DocWrite::Write,
        v => match bsl_stdlib::enums::as_enum_value(v) {
            Some(e) if Some(e.type_idx()) == enum_type("РежимЗаписиДокумента") => {
                match e.name_ru() {
                    "Запись" => DocWrite::Write,
                    "Проведение" => DocWrite::Post,
                    "ОтменаПроведения" => DocWrite::Unpost,
                    _ => return Err(refuse(&format!("РежимЗаписиДокумента.{}", e.name_ru()))),
                }
            }
            _ => return Err(crate::meta::type_mismatch(1).into()),
        },
    };
    let post = op == DocWrite::Post;
    let posting = crate::meta::arg_value(ex, args, 1)?;
    let given = match &posting {
        Value::Undefined => None,
        v if !post => match bsl_stdlib::enums::as_enum_value(v) {
            Some(e) if Some(e.type_idx()) == enum_type("РежимПроведенияДокумента") => {
                Some(v.clone())
            }
            _ => return Err(crate::meta::type_mismatch(2).into()),
        },
        _ => None,
    };
    if op == DocWrite::Unpost {
        let mut modes = DocumentModes::undoing(DocWrite::Unpost)?;
        if let Some(posting) = given {
            modes.posting = posting;
        }
        return Ok(modes);
    }
    let mut real_time = false;
    match (&posting, post) {
        (_, false) => {}
        (Value::Undefined, true) => default_posting_check(ex, inst)?,
        (v, true) => match bsl_stdlib::enums::as_enum_value(v) {
            Some(e) if Some(e.type_idx()) == enum_type("РежимПроведенияДокумента") => {
                match e.name_ru() {
                    "Неоперативный" => {}
                    "Оперативный" => {
                        real_time_check(ex, inst)?;
                        real_time = true;
                    }
                    other => return Err(refuse(&format!("РежимПроведенияДокумента.{other}"))),
                }
            }
            _ => return Err(crate::meta::type_mismatch(2).into()),
        },
    }
    let value = |t: &str, v: &str| {
        bsl_stdlib::api::system_enum_value(t, v)
            .ok_or_else(|| internal(&format!("no system enumeration value {t}.{v}")))
    };
    Ok(DocumentModes {
        write: value(
            "РежимЗаписиДокумента",
            if post {
                "Проведение"
            } else {
                "Запись"
            },
        )?,
        posting: match given {
            Some(posting) => posting,
            None => value(
                "РежимПроведенияДокумента",
                if real_time {
                    "Оперативный"
                } else {
                    "Неоперативный"
                },
            )?,
        },
        op,
    })
}

fn default_posting_check(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<()> {
    let def = inst.app.model().obj(inst.obj);
    if def.behavior.realtime_posting == crate::model::Posting::Deny {
        return Ok(());
    }
    let refuse = |what: &str| -> bsl_vm::CallError {
        HostError::not_implemented(
            &inst.type_name(),
            &format!("Записать: РежимЗаписиДокумента.Проведение без режима проведения, {what}"),
        )
        .into()
    };
    let Some(i) = def.fields.iter().position(|f| f.std == Some(StdAttr::Date)) else {
        return Err(refuse("документ без даты"));
    };
    match inst.attr(ex, i)? {
        Value::Date(d) if d != bsl_prim::BslDate::EMPTY => Ok(()),
        _ => Err(refuse("дата документа пустая")),
    }
}

fn real_time_check(ex: &mut Execution, inst: &ObjectInstance) -> CallResult<()> {
    let refuse = |what: &str| -> bsl_vm::CallError {
        HostError::not_implemented(&inst.type_name(), &format!("Записать: {what}")).into()
    };
    let def = inst.app.model().obj(inst.obj);
    if def.behavior.realtime_posting == crate::model::Posting::Deny {
        return Err(crate::select::value_mismatch(2).into());
    }
    let dated = match def.fields.iter().position(|f| f.std == Some(StdAttr::Date)) {
        Some(i) => !matches!(inst.attr(ex, i)?, Value::Date(d) if d == bsl_prim::BslDate::EMPTY),
        None => false,
    };
    if !dated && crate::events::handled(inst, crate::events::Event::BeforeWrite) {
        return Err(refuse(
            "оперативное проведение без даты при обработчике ПередЗаписью",
        ));
    }
    Ok(())
}

fn real_time_date(
    ex: &mut Execution,
    inst: &ObjectInstance,
) -> CallResult<Option<bsl_vm::CallError>> {
    let def = inst.app.model().obj(inst.obj);
    let Some(i) = def.fields.iter().position(|f| f.std == Some(StdAttr::Date)) else {
        return Ok(None);
    };
    let now = ex.call_global("ТекущаяДатаСеанса", &mut [])?;
    let day = |v: &Value| match v {
        Value::Date(d) => {
            let p = d.parts();
            Some((p.year, p.month, p.day))
        }
        _ => None,
    };
    let today = day(&now).ok_or_else(|| internal("ТекущаяДатаСеанса is not a date"))?;
    let zone = ex.session_time_zone().to_string();
    let take = |ex: &mut Execution| -> CallResult<()> {
        let Value::Date(now) = now else {
            return Err(internal("ТекущаяДатаСеанса is not a date").into());
        };
        let taken = inst.app.take_real_time_mark(&zone, now);
        inst.assign(ex, i, Value::Date(taken))?;
        Ok(())
    };
    let given = inst.attr(ex, i)?;
    if matches!(given, Value::Date(d) if d == bsl_prim::BslDate::EMPTY) {
        take(ex)?;
        return Ok(None);
    }
    let refuse = |what: &str| -> bsl_vm::CallError {
        HostError::not_implemented(&inst.type_name(), &format!("Записать: {what}")).into()
    };
    let date = day(&given).ok_or_else(|| internal("the date of a document is not a date"))?;
    if date == today {
        take(ex)?;
        return Ok(None);
    }
    let last = inst.app.last_real_time_mark(ex.session_time_zone());
    if last.and_then(|d| day(&Value::Date(d))) == Some(date) {
        return Err(refuse(
            "оперативное проведение документа датой последнего оперативно проведённого документа",
        ));
    }
    let text = |lang| errors::render(keys::DOCOBJ_CANT_POST_OPERATIONAL, &[], lang);
    let mut e = HostError::text(&text(Lang::Ru), &text(Lang::En));
    e.categories = Some(CategorySet::of(&[
        Category::AllErrors,
        Category::ScriptRuntimeError,
        Category::OtherError,
    ]));
    Ok(Some(e.into()))
}

pub(crate) fn load_mode_error() -> HostError {
    let mut e = HostError::text(
        "Действие не может выполняться в режиме загрузки данных",
        "The action cannot be performed in the data load mode",
    );
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::StoredDataError,
    ]));
    e
}

pub(crate) fn admit_changed_modes(
    ex: &mut Execution,
    inst: &Rc<ObjectInstance>,
    modes: &DocumentModes,
) -> CallResult<()> {
    let app = inst.app.clone();
    let def = app.model().obj(inst.obj);
    if inst.loading() && modes.op != DocWrite::Write {
        return Ok(());
    }
    if modes.op != DocWrite::Write && def.behavior.posting == crate::model::Posting::Deny {
        return Err(crate::posting::posting_disabled().into());
    }
    admit_write(ex, &app, inst, def, Some(modes))?;
    match modes.op {
        DocWrite::Unpost => crate::posting::unpost_check(inst),
        DocWrite::Post => {
            if modes.real_time() && def.behavior.realtime_posting == crate::model::Posting::Deny {
                return Err(HostError::not_implemented(
                    &inst.type_name(),
                    "Записать: РежимПроведения изменён в ПередЗаписью на запрещённый оперативный",
                )
                .into());
            }
            default_posting_check(ex, inst)?;
            crate::posting::check(inst)
        }
        DocWrite::Write | DocWrite::Mark(_) => Ok(()),
    }
}

pub(crate) fn write_document(
    ex: &mut Execution,
    inst: &Rc<ObjectInstance>,
    args: &[bsl_vm::Arg],
) -> CallResult<()> {
    inst.live()?;
    let modes = document_modes(ex, inst, args)?;
    if modes.op == DocWrite::Unpost || modes.post() {
        if inst.app.model().obj(inst.obj).behavior.posting == crate::model::Posting::Deny {
            return Err(crate::posting::posting_disabled().into());
        }
        CallTxn::of_call(ex)
            .ok_or_else(outside_call)?
            .check()
            .map_err(|e| e.host())?;
    }
    if modes.op == DocWrite::Unpost {
        crate::posting::unpost_check(inst)?;
    } else if modes.post() {
        crate::posting::check(inst)?;
    }
    write_with(ex, inst, Some(modes))
}

pub(crate) fn write_with(
    ex: &mut Execution,
    inst: &Rc<ObjectInstance>,
    document: Option<DocumentModes>,
) -> CallResult<()> {
    let app = inst.app.clone();
    inst.live()?;
    let plan = Plan::new(&app, inst)?;
    if (plan.def.kind == ObjKind::Document) != document.is_some() {
        return Err(internal("the write of a document without its modes").into());
    }
    admit_write(ex, &app, inst, plan.def, document.as_ref())?;
    let txn = CallTxn::of_call(ex).ok_or_else(outside_call)?;
    txn.check().map_err(|e| e.host())?;
    let loading = inst.loading();
    app.predefined()
        .ensure(&app, inst.obj, &AreaKey::default())?;
    let is_new = inst.state.borrow().is_new;
    let outermost = !txn.active();
    let snapshot = outermost.then(|| inst.snapshot());
    txn.begin();
    let mut taken = None;
    let mut movements = Vec::new();
    let mut ctx = WriteCtx {
        inst,
        is_new,
        loading,
        document,
    };
    let ended = match steps(ex, &plan, &txn, &mut ctx, &mut taken, &mut movements).and_then(|()| {
        let r = inst.state.borrow().r;
        let presentation = crate::present::of_event(ex, &Value::Object(inst.clone()))?;
        let op = ctx.document.as_ref().map(|m| m.op);
        crate::event_log::object_written(ex, &app, inst.obj, r, presentation, is_new, op)
    }) {
        Ok(()) => crate::fo_version::commit(ex, &app, &txn),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(&*app);
            Err(e)
        }
    };
    if matches!(ended, Ok(Commit::Committed | Commit::Inner))
        && !movements.is_empty()
        && let Some(id) = taken
    {
        crate::regread::movements_written(inst, RefValue { obj: inst.obj, id })?;
    }
    if matches!(ended, Ok(Commit::Committed | Commit::Inner))
        && ctx.document.as_ref().is_some_and(|m| m.unposts())
    {
        crate::regread::movements_unposted(ex, inst, &txn)?;
    }
    if matches!(ended, Ok(Commit::Committed | Commit::Inner))
        && let Some(modes) = ctx.document.as_ref()
    {
        let not_write = modes.op != DocWrite::Write;
        inst.note_document_write(&txn, !not_write);
        crate::regread::movements_after_rollback(inst, &txn, &movements, not_write)?;
    }
    if !matches!(ended, Ok(Commit::Committed | Commit::Inner)) {
        if snapshot.is_none() && is_new && ctx.document.is_some() {
            inst.note_failed_new_write(&txn);
            crate::regread::movements_failed_new(inst, &txn)?;
        }
        if let Some(snapshot) = snapshot {
            let number = if ctx.document.is_some() {
                crate::codes::number_of_failed_write(ex, inst, &snapshot)?
            } else {
                None
            };
            inst.restore(snapshot);
            if ctx.document.is_some() {
                crate::regread::movements_failed(inst)?;
                crate::sequences::bind(ex, inst)?;
            }
            if let Some((i, v)) = number {
                inst.assign(ex, i, v)?;
            }
        } else if is_new && let Some(id) = taken {
            inst.take_ref(&txn, id);
        }
    }
    ended.map(|_| ())
}

fn steps(
    ex: &mut Execution,
    plan: &Plan<'_>,
    txn: &Rc<CallTxn>,
    ctx: &mut WriteCtx<'_>,
    taken: &mut Option<RefId>,
    movements: &mut Vec<Value>,
) -> CallResult<()> {
    let app = plan.app;
    let (inst, is_new) = (ctx.inst, ctx.is_new);
    let params = inst.exchange()?;
    let auto_before = params.auto_fill();
    if ctx.document.is_some() {
        crate::sequences::autofill(ex, inst)?;
    }
    write_hooks::before_write(ex, ctx)?;
    let other_day = if ctx.document.as_ref().is_some_and(DocumentModes::real_time) {
        real_time_date(ex, inst)?
    } else {
        None
    };
    let ctx: &WriteCtx<'_> = ctx;
    let post = ctx.document.as_ref().is_some_and(|m| m.post());
    let unposts = ctx.document.as_ref().is_some_and(|m| m.unposts());
    if ctx.loading && (post || unposts) {
        return Err(load_mode_error().into());
    }
    if let Some(m) = &ctx.document {
        let flag = |ex: &mut Execution, std: StdAttr| -> CallResult<bool> {
            match plan.def.fields.iter().position(|f| f.std == Some(std)) {
                Some(i) => Ok(matches!(inst.attr(ex, i)?, Value::Bool(true))),
                None => Ok(false),
            }
        };
        let marked = flag(ex, StdAttr::DeletionMark)?;
        if marked && m.post() {
            return Err(other_error(l5(keys::DOC_POST_MARKED)).into());
        }
        if marked && m.op == DocWrite::Write && flag(ex, StdAttr::Posted)? {
            return Err(other_error(l5(keys::DOC_MARK_POSTED)).into());
        }
    }
    if post {
        inst.set_posted(true)?;
    }
    if unposts {
        let r = inst
            .state
            .borrow()
            .r
            .ok_or_else(|| internal("the undoing of a document without its reference"))?;
        let movements = crate::regread::undoing_begin(ex, inst, r)?;
        let undone = crate::events::undo_posting(
            ex,
            inst,
            plan.def.behavior.unpost_in_privileged_mode,
            is_new,
        );
        crate::regread::posting_end(&movements);
        undone?;
        inst.set_posted(false)?;
    }
    if let Some(e) = other_day {
        return Err(e);
    }
    if ctx.document.as_ref().is_some_and(DocumentModes::real_time) {
        crate::sequences::real_time(ex, inst)?;
    }
    write_hooks::assign_code(ex, ctx)?;
    let (id, expected) = {
        let st = inst.state.borrow();
        let id = match st.r {
            Some(r) if !is_new => r.id,
            _ => st.new_ref.map_or_else(|| app.uuid1().next_ref(), |r| r.id),
        };
        (id, st.data_version.clone())
    };
    *taken = Some(id);
    write_hooks::check_write(ex, ctx)?;
    let mut edits = edits(ex, plan, inst, id, is_new)?;
    edits
        .main
        .extend(crate::codes::number_prefix_cell(ex, inst, plan.main)?);
    let hints: Vec<Option<&crate::model::FieldDef>> = {
        let mut hints = vec![None; plan.main.fields.len()];
        let fields = plan.def.fields.iter().zip(&plan.st.fields);
        for (f, fid) in fields.chain(plan.def.common.iter().zip(&plan.st.common)) {
            if let Some(slot) = fid.and_then(|fid| hints.get_mut(usize::from(fid.0))) {
                *slot = Some(f);
            }
        }
        hints
    };
    let storages: Vec<usize> = plan
        .def
        .fields
        .iter()
        .zip(&plan.st.fields)
        .enumerate()
        .filter(|(i, (f, _))| {
            matches!(f.types.single(), Some(crate::model::TypeAtom::ValueStorage))
                && !inst.hidden(*i)
        })
        .filter_map(|(_, (_, fid))| fid.map(|fid| usize::from(fid.0)))
        .collect();
    let mut fresh = blank_row(app, plan.main, &hints);
    crate::values::field::empty_storages(&mut fresh, &hints);
    set_std(
        &mut fresh,
        plan.main,
        StdField::Id,
        FieldValue::Ref {
            table: plan.number,
            id,
        },
    );
    apply(&mut fresh, &edits.main);
    let key = plan.key(plan.main, id)?;
    let main_table = plan.st.main;
    let bytes = edits
        .tabs
        .iter()
        .flat_map(|j| j.rows.iter())
        .fold(budget::stored_row(&fresh), |n, r| {
            n.saturating_add(budget::stored_row(r))
        });
    budget::reserve(ex, bytes.saturating_mul(2))?;
    if crate::data_lock::lock_for_write(app, txn, plan.def).is_err() {
        return Err(crate::data_lock::conflict().into());
    }
    let registration =
        crate::changes::Registration::for_write(ex, app, inst.obj, &params, auto_before)?;
    let change_key = match &registration {
        Some(r) => r.changes.key_ref(plan.number, id)?,
        None => Vec::new(),
    };
    let journals = if ctx.document.is_some() {
        Some(crate::journal::Journals::of(app, inst.obj)?).filter(|j| !j.is_empty())
    } else {
        None
    };
    let queue = crate::history::Queue::for_write(ex, app, txn, inst.obj)?;
    let rights: &[&str] = if is_new {
        &["Insert"]
    } else {
        &["Update", "Read"]
    };
    let rights = crate::row_check::RowRights::of(ex, app, plan.def.md, rights)?;
    let mut registered = Vec::new();
    let stored = txn.with_write(app, |w: &mut dyn WriteTxn| -> StoreResult<Stored> {
        let mut updated = None;
        if is_new {
            w.insert(main_table, &fresh)?;
        } else {
            let found = {
                let mut rows = w.range(
                    main_table,
                    IndexId::Id,
                    Bound::Included(key.as_slice()),
                    Bound::Included(key.as_slice()),
                    Direction::Forward,
                )?;
                rows.next().transpose()?
            };
            let Some((handle, mut row)) = found else {
                return Ok(Stored::Conflict);
            };
            if row_version(&row).as_deref() != Some(expected.as_str()) {
                return Ok(Stored::Conflict);
            }
            if let Err(e) = crate::row_check::admit(rights.as_ref(), &*w, main_table, [&row]) {
                return Ok(Stored::Refused(e));
            }
            apply(&mut row, &edits.main);
            if !edits.main.is_empty() {
                fill_storages(&mut row, &storages);
            }
            w.update(main_table, handle, &row)?;
            updated = Some(row);
        }
        for job in &edits.tabs {
            if !is_new {
                let stored = w
                    .range(
                        job.table,
                        IndexId::Id,
                        Bound::Included(job.key.as_slice()),
                        Bound::Included(job.key.as_slice()),
                        Direction::Forward,
                    )?
                    .collect::<StoreResult<Vec<(RowHandle, Vec<FieldValue>)>>>()?;
                if let Some(writes) = job.by_line(&stored) {
                    for lw in writes {
                        match lw {
                            LineWrite::Delete(h) => w.delete(job.table, h)?,
                            LineWrite::Update(h, row) => w.update(job.table, h, &row)?,
                            LineWrite::Insert(row) => drop(w.insert(job.table, &row)?),
                        }
                    }
                    continue;
                }
                for (h, _) in stored {
                    w.delete(job.table, h)?;
                }
            }
            for row in &job.rows {
                w.insert(job.table, row)?;
            }
        }
        let row = updated.as_ref().unwrap_or(&fresh);
        if let Err(e) = crate::row_check::admit(rights.as_ref(), &*w, main_table, [row]) {
            return Ok(Stored::Refused(e));
        }
        if let Some(j) = &journals
            && let Err(e) = j.write(w, id, updated.as_ref().unwrap_or(&fresh), is_new)?
        {
            return Ok(Stored::Refused(e));
        }
        if let Some(r) = &registration {
            registered = r.nodes(&*w)?;
            r.apply(w, &registered, &change_key)?;
        }
        if let Some(q) = &queue {
            q.object(w, id, Some(updated.as_ref().unwrap_or(&fresh)), is_new)?;
        }
        Ok(Stored::Done)
    });
    match stored {
        Ok(Stored::Done) => {
            if let Some(r) = &registration {
                r.done(&registered);
            }
            if let Some(q) = queue {
                q.finish(txn);
            }
            crate::commit_guard::guard(app, txn, inst.obj);
        }
        Ok(Stored::Conflict) => {
            return Err(other_error(l5(keys::OBJECT_VERSION_MISMATCH)).into());
        }
        Ok(Stored::Refused(e)) => return Err(e.into()),
        Err(TxnError::Store(StoreError::UniqueViolation { table_name, .. })) if is_new => {
            return Err(ref_not_unique(&table_name).into());
        }
        Err(e) => return Err(e.call_error(ex)),
    }
    if unposts {
        let privileged = plan.def.behavior.unpost_in_privileged_mode;
        crate::posting::unpost(ex, inst, txn, RefValue { obj: inst.obj, id }, privileged)?;
        crate::regread::posting_end(&inst.movements_of(ex)?);
        crate::regread::undoing_finish(inst)?;
    }
    let r = RefValue { obj: inst.obj, id };
    let row = crate::read::read_written(ex, app, r)?;
    if !row.found {
        return Err(internal("the written row is not found").into());
    }
    {
        let mut st = inst.state.borrow_mut();
        st.r = Some(r);
        st.is_new = false;
        st.data_version = row.version.clone();
        st.row = Rc::new(row);
        let st = &mut *st;
        for slot in st.attributes.iter_mut().chain(st.common.iter_mut()) {
            *slot = None;
        }
        for tab in &st.tabular {
            tab.clear_touched();
        }
        st.modified.set(false);
        st.new_ref = None;
        st.issued = None;
        if let Some(landed) = inst.code_holder.note_landed() {
            txn.on_rollback(move || landed.store(false, std::sync::atomic::Ordering::Relaxed));
        }
        let id = txn.id().unwrap_or(0);
        let was_new = is_new
            || st.written.as_ref().is_some_and(|w| {
                w.was_new && w.id == id && w.txn.upgrade().is_some_and(|t| Rc::ptr_eq(&t, txn))
            });
        st.written = Some(WriteStamp {
            txn: Rc::downgrade(txn),
            id,
            was_new,
        });
    }
    if ctx.document.is_some() {
        crate::sequences::bind(ex, inst)?;
    }
    crate::present::forget(ex, r);
    write_hooks::on_write(ex, ctx)?;
    if unposts {
        crate::regread::undoing_unselect(inst)?;
    }
    let posted = write_hooks::post(ex, ctx, r)?;
    *movements = match &ctx.document {
        Some(m) if m.op == DocWrite::Write && !post => {
            crate::regread::write_movements(ex, inst, r)?
        }
        _ => posted,
    };
    if ctx.document.is_some() {
        crate::sequences::finish(ex, inst, r, post, unposts)?;
    }
    Ok(())
}
