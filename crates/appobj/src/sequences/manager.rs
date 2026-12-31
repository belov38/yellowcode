use super::*;
use crate::meta::arg_value;
use crate::model::ObjDef;
use crate::read_budget as budget;
use crate::recordset::sequence::Wanted;
use crate::recordset::{is_structure, listed_names};
use crate::select::value_mismatch;
use ibschema::DateTime;
use query_ir::convert::{date_from_q, date_to_q};

#[derive(Default)]
struct Cut {
    on: Vec<(usize, FieldValue)>,
    nothing: bool,
}

struct Call<'a> {
    app: &'a Arc<Application>,
    def: &'a ObjDef,
    tables: Tables<'a>,
}

fn refusal(member: &str) -> HostError {
    HostError::not_implemented("ПоследовательностьМенеджер", member)
}

pub(crate) fn manager_call(
    ex: &mut Execution,
    app: &Arc<Application>,
    obj: ObjId,
    ru: &str,
    args: &[Arg],
) -> CallResult<Value> {
    let def = app.model().obj(obj);
    if app.options().read_only_scope.is_some() {
        return Err(refusal(&format!("{ru}: приложение только для чтения (read_scope)")).into());
    }
    if ru == "УстановитьГраницу" {
        crate::recordset::sequence::admit_write(ex, app, obj)?;
        crate::recordset::sequence::admit_read(ex, app, obj)?;
    } else {
        crate::recordset::sequence::admit_read(ex, app, obj)?;
    }
    if crate::recordset::refused_common(app, def) {
        return Err(refusal(&format!(
            "{ru}: общий реквизит без разделения у последовательности {}",
            def.name
        ))
        .into());
    }
    if def.behavior.moves_back && !matches!(ru, "УстановитьГраницу" | "Принадлежит")
    {
        return Err(refusal(&format!(
            "{ru}: граница, которую сдвигают движения регистров"
        ))
        .into());
    }
    let call = Call {
        app,
        def,
        tables: Tables::of(app, obj)?,
    };
    match ru {
        "ПолучитьГраницу" => {
            let v = arg_value(ex, args, 0)?;
            let cut = call.structure(&v, 1, false)?;
            let at = call.lowest(ex, &cut)?;
            call.moment_value(ex, &at)
        }
        "УстановитьГраницу" => call.set_bound(ex, args),
        "ПолучитьГраницы" => call.bounds(ex, args),
        "Принадлежит" => call.belongs(ex, args),
        "Проверить" => call.valid(ex, args),
        "Восстановить" => call.restore(ex, args),
        _ => Err(refusal(ru).into()),
    }
}

impl Call<'_> {
    fn name(&self, i: usize) -> &str {
        match self.tables.parts.get(i).and_then(|p| p.field) {
            Some(f) => self.def.fields.get(f).map_or("", |f| f.name.as_str()),
            None => self
                .tables
                .mi
                .separators
                .get(i)
                .and_then(|s| self.app.model().config.object(s.common_attribute))
                .map_or("", |o| o.name.as_str()),
        }
    }

    fn part(&self, name: &str) -> Option<usize> {
        let wanted = fold_name(name);
        (0..self.tables.parts.len()).find(|&i| fold_name(self.name(i)) == wanted)
    }

    fn dimensions(&self) -> impl Iterator<Item = usize> + '_ {
        self.tables
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.field.is_some())
            .map(|(i, _)| i)
    }

    fn cell(&self, i: usize, v: &Value) -> Option<FieldValue> {
        let part = self.tables.parts.get(i)?;
        let f = self.def.fields.get(part.field.unwrap_or(0))?;
        crate::values::field::to_field(self.app, f, v)
            .ok()
            .filter(|c| ibschema::fields::encode(self.tables.mi, part.main, c).is_ok())
    }

    fn cut(
        &self,
        pairs: impl IntoIterator<Item = (String, Value)>,
        n: usize,
        typed: bool,
    ) -> CallResult<Cut> {
        let mut cut = Cut::default();
        for (name, v) in pairs {
            let i = self.part(&name).ok_or_else(|| value_mismatch(n))?;
            match self.cell(i, &v) {
                Some(cell) => cut.on.push((i, cell)),
                None if typed => return Err(type_mismatch(n).into()),
                None => cut.nothing = true,
            }
        }
        for (i, _) in self.tables.mi.separators.iter().enumerate() {
            match self.tables.area.get(i) {
                Some(v) => cut.on.push((i, v.clone())),
                None if !cut.on.iter().any(|(k, _)| *k == i) => {
                    return Err(value_mismatch(2).into());
                }
                None => {}
            }
        }
        Ok(cut)
    }

    fn structure(&self, v: &Value, n: usize, typed: bool) -> CallResult<Cut> {
        let pairs = match v {
            Value::Undefined => Vec::new(),
            v if is_structure(v) => {
                bsl_stdlib::structure_fields(v).ok_or_else(|| type_mismatch(n))?
            }
            _ if self.dimensions().next().is_none() => Vec::new(),
            _ => return Err(type_mismatch(n).into()),
        };
        self.cut(pairs, n, typed)
    }

    fn table(&self, ex: &mut Execution, v: &Value, n: usize) -> CallResult<Option<Vec<Cut>>> {
        if matches!(v, Value::Undefined) {
            return Ok(None);
        }
        let is_table = catalog()
            .find_type("ТаблицаЗначений")
            .is_some_and(|t| v.type_id() == TypeId::of_catalog(t));
        if !is_table {
            return Err(type_mismatch(n).into());
        }
        let columns = ex.get_member(v, "Колонки")?;
        let mut names = Vec::new();
        for i in 0..count(ex, &columns)? {
            let column = item(ex, &columns, i)?;
            if let Value::String(name) = ex.get_member(&column, "Имя")? {
                names.push(name.to_string_lossy());
            }
        }
        let rows = count(ex, v)?;
        if rows == 0 {
            return Err(refusal("отбор: таблица без строк").into());
        }
        let mut out = Vec::with_capacity(rows);
        for r in 0..rows {
            ex.charge(1)?;
            let row = item(ex, v, r)?;
            let mut pairs = Vec::with_capacity(names.len());
            for name in &names {
                pairs.push((name.clone(), ex.get_member(&row, name)?));
            }
            out.push(self.cut(pairs, n, false)?);
        }
        Ok(Some(out))
    }

    fn on_bounds(&self, cut: &Cut) -> Wanted {
        cut.on
            .iter()
            .filter_map(|(i, v)| Some((self.tables.parts.get(*i)?.bound, v.clone())))
            .collect()
    }

    fn on_records(&self, cut: &Cut) -> Wanted {
        cut.on
            .iter()
            .filter_map(|(i, v)| Some((self.tables.parts.get(*i)?.main, v.clone())))
            .collect()
    }

    fn reading<R>(
        &self,
        ex: &mut Execution,
        f: impl FnOnce(&dyn ReadTxn) -> StoreResult<R>,
    ) -> CallResult<R> {
        let txn = CallTxn::of_call(ex);
        let mut view = crate::read::read_view(ex, txn.as_deref(), self.app)?;
        let rd = view.txn();
        f(&*rd).map_err(|e| crate::read::store_call_error(ex, e))
    }

    fn lowest(&self, ex: &mut Execution, cut: &Cut) -> CallResult<Moment> {
        if cut.nothing {
            return Ok(Moment::EMPTY);
        }
        let t = &self.tables;
        self.reading(ex, |rd| {
            let mut low: Option<Moment> = None;
            for row in t.rows(rd, (t.bounds, t.bi), self.on_bounds(cut))? {
                let at = t.bound_moment(&row?.1);
                low = Some(low.map_or(at, |l| l.min(at)));
            }
            Ok(low.unwrap_or(Moment::EMPTY))
        })
    }

    fn moment_value(&self, ex: &mut Execution, at: &Moment) -> CallResult<Value> {
        let reference = match at.recorder {
            None => Value::Undefined,
            Some((table, id)) => {
                let obj = self
                    .app
                    .model()
                    .obj_of_ref_number(table)
                    .ok_or_else(|| internal("a boundary at an unknown document"))?;
                crate::values::refs::ref_value(self.app, RefValue { obj, id: RefId(id) })?
            }
        };
        Ok(bsl_stdlib::api::new_point_in_time(
            ex,
            date_to_q(&at.date),
            &reference,
        )?)
    }

    fn moment(&self, ex: &mut Execution, v: &Value, n: usize) -> CallResult<Moment> {
        let (date, reference) = match v {
            Value::Date(d) => (*d, Value::Undefined),
            v => bsl_stdlib::api::point_in_time_parts(ex, v)?.ok_or_else(|| type_mismatch(n))?,
        };
        let date: DateTime = date_from_q(date).ok_or_else(|| type_mismatch(n))?;
        let recorder = match crate::values::refs::as_ref(&reference) {
            None => None,
            Some(r) => Some((
                self.app
                    .model()
                    .storage_of(r.obj)
                    .and_then(|s| s.ref_number)
                    .ok_or_else(|| type_mismatch(n))?,
                r.id.0,
            )),
        };
        Ok(Moment::at(date, recorder))
    }

    fn without_document(&self) -> Option<(u32, [u8; 16])> {
        let model = self.app.model();
        let recorder = self
            .def
            .fields
            .iter()
            .find(|f| f.std == Some(StdAttr::Recorder))?;
        match recorder.types.single()? {
            crate::model::TypeAtom::Ref(o) => {
                Some((model.storage_of(*o)?.ref_number?, RefId::NIL.0))
            }
            _ => None,
        }
    }

    fn set_bound(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let v = arg_value(ex, args, 0)?;
        let mut at = self.moment(ex, &v, 1)?;
        let v = arg_value(ex, args, 1)?;
        let cut = self.structure(&v, 2, true)?;
        if at.recorder.is_none() {
            at.recorder = self.without_document();
        }
        let combination: Vec<FieldValue> = (0..self.tables.parts.len())
            .map(|i| {
                cut.on
                    .iter()
                    .find(|(k, _)| *k == i)
                    .map(|(_, v)| v.clone())
                    .ok_or_else(|| value_mismatch(2))
            })
            .collect::<Result<_, _>>()?;
        self.writing(ex, |ex, txn| {
            txn.with_write(&**self.app, |w| self.tables.put_bound(w, &combination, &at))
                .map_err(|e| e.call_error(ex))?;
            crate::commit_guard::guard(self.app, txn, self.tables.obj);
            Ok(())
        })?;
        Ok(Value::Undefined)
    }

    fn writing(
        &self,
        ex: &mut Execution,
        f: impl FnOnce(&mut Execution, &CallTxn) -> CallResult<()>,
    ) -> CallResult<()> {
        let txn = CallTxn::of_call(ex).ok_or_else(|| internal("a boundary outside a call"))?;
        txn.check().map_err(|e| e.host())?;
        txn.begin();
        let done = if crate::data_lock::lock_for_write(self.app, &txn, self.def).is_err() {
            Err(crate::data_lock::conflict().into())
        } else {
            f(ex, &txn)
        };
        match done {
            Ok(()) => crate::fo_version::commit(ex, self.app, &txn).map(drop),
            Err(e) => {
                txn.note_failure(ex, &e);
                let _ = txn.rollback(&**self.app);
                Err(e)
            }
        }
    }

    fn belongs(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let v = arg_value(ex, args, 0)?;
        let r = crate::values::refs::as_ref(&v).ok_or_else(|| type_mismatch(1))?;
        let filter = arg_value(ex, args, 1)?;
        let cut = self.structure(&filter, 2, false)?;
        let t = &self.tables;
        let cell = self
            .app
            .model()
            .storage_of(r.obj)
            .and_then(|s| s.ref_number)
            .map(|table| FieldValue::Ref { table, id: r.id })
            .filter(|c| ibschema::fields::encode(t.mi, t.recorder, c).is_ok());
        let Some(cell) = cell.filter(|_| !r.is_empty() && !cut.nothing) else {
            return Ok(Value::Bool(false));
        };
        let mut wanted = self.on_records(&cut);
        wanted.push((t.recorder, cell));
        let found = self.reading(ex, |rd| {
            Ok(t.rows(rd, (t.main, t.mi), wanted)?
                .next()
                .transpose()?
                .is_some())
        })?;
        Ok(Value::Bool(found))
    }

    fn valid(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let v = arg_value(ex, args, 0)?;
        let at = self.moment(ex, &v, 1)?;
        let filter = arg_value(ex, args, 1)?;
        let cut = self.structure(&filter, 2, false)?;
        let low = self.lowest(ex, &cut)?;
        if at.date == DateTime::EMPTY || at <= low || cut.nothing {
            return Ok(Value::Bool(true));
        }
        let broken = self.reading(ex, |rd| {
            self.tables
                .between(rd, self.on_records(&cut), &low, &at, |m| {
                    posted(self.app, rd, m)
                })
        })?;
        Ok(Value::Bool(!broken))
    }

    fn bounds(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let mut chosen: Vec<usize> = Vec::new();
        if !matches!(arg_value(ex, args, 0)?, Value::Undefined | Value::String(_)) {
            return Err(type_mismatch(1).into());
        }
        for name in listed_names(ex, args, 0)?.unwrap_or_default() {
            let i = self
                .part(&name)
                .filter(|i| self.dimensions().any(|d| d == *i))
                .ok_or_else(|| value_mismatch(1))?;
            if !chosen.contains(&i) {
                chosen.push(i);
            }
        }
        let filter = arg_value(ex, args, 1)?;
        let cuts = match self.table(ex, &filter, 2)? {
            Some(cuts) => cuts,
            None => vec![self.cut([], 2, false)?],
        };
        let t = &self.tables;
        let found: Vec<(Moment, Vec<FieldValue>)> = self.reading(ex, |rd| {
            let mut found: Vec<(Moment, Vec<FieldValue>)> = Vec::new();
            for cut in cuts.iter().filter(|c| !c.nothing) {
                for row in t.rows(rd, (t.bounds, t.bi), self.on_bounds(cut))? {
                    let (_, row) = row?;
                    let at = t.bound_moment(&row);
                    let key: Vec<FieldValue> = chosen
                        .iter()
                        .filter_map(|i| row.get(usize::from(t.parts.get(*i)?.bound.0)).cloned())
                        .collect();
                    match found.iter_mut().find(|(_, k)| t.same_combination(k, &key)) {
                        Some((low, _)) => *low = (*low).min(at),
                        None => found.push((at, key)),
                    }
                }
            }
            Ok(found)
        })?;
        budget::reserve(ex, 256 * found.len() as u64)?;
        let title = match self.app.model().script {
            md_model::ScriptVariant::Russian => "Граница",
            md_model::ScriptVariant::English => "Bound",
        };
        let table = ex.construct_by_name("ТаблицаЗначений", &mut [])?;
        let columns = ex.get_member(&table, "Колонки")?;
        let mut a = [Arg::Val(Value::from("МоментВремени"))];
        let ty = ex.construct_by_name("ОписаниеТипов", &mut a)?;
        let mut a = [Arg::Val(Value::from(title)), Arg::Val(ty)];
        ex.call_method(&columns, "Добавить", &mut a, true)?;
        let fields: Vec<usize> = chosen
            .iter()
            .filter_map(|i| t.parts.get(*i)?.field)
            .collect();
        for &f in &fields {
            let ty = crate::recordset::field_type(self.app, ex, t.obj, f)?;
            let name = self.def.fields.get(f).map_or("", |f| f.name.as_str());
            let mut a = [Arg::Val(Value::from(name)), Arg::Val(ty)];
            ex.call_method(&columns, "Добавить", &mut a, true)?;
        }
        for (at, key) in &found {
            let row = ex.call_method(&table, "Добавить", &mut [], true)?;
            let v = self.moment_value(ex, at)?;
            ex.set_member(&row, title, v)?;
            for (&f, cell) in fields.iter().zip(key) {
                let Some(fd) = self.def.fields.get(f) else {
                    continue;
                };
                let v = crate::values::field::from_field(self.app, fd, cell)?;
                ex.set_member(&row, &fd.name, v)?;
            }
        }
        Ok(table)
    }

    fn restore(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let t = &self.tables;
        let v = arg_value(ex, args, 0)?;
        let until = match v {
            Value::Undefined => None,
            v => Some(self.moment(ex, &v, 1)?),
        };
        let filter = arg_value(ex, args, 1)?;
        let cuts = match self.table(ex, &filter, 2)? {
            Some(cuts) => cuts,
            None => vec![self.cut([], 2, false)?],
        };
        self.writing(ex, |ex, _| {
            let mut again: Vec<Moment> = self.reading(ex, |rd| {
                let mut again = Vec::new();
                for cut in cuts.iter().filter(|c| !c.nothing) {
                    for row in t.rows(rd, (t.main, t.mi), self.on_records(cut))? {
                        let (_, row) = row?;
                        let at = t.moment(&row);
                        let bound = t
                            .bound_row(rd, &t.combination(&row))?
                            .map_or(Moment::EMPTY, |(_, b)| t.bound_moment(&b));
                        if at > bound && until.is_none_or(|u| at <= u) {
                            again.push(at);
                        }
                    }
                }
                Ok(again)
            })?;
            again.sort_unstable();
            again.dedup();
            for at in &again {
                ex.charge(1)?;
                self.post_again(ex, at)?;
            }
            let Some(target) = until.or_else(|| again.last().copied()) else {
                return Ok(());
            };
            let target = Moment {
                recorder: target.recorder.or_else(|| self.first_document()),
                ..target
            };
            self.put_restored(ex, &cuts, &target)
        })?;
        Ok(Value::Undefined)
    }

    fn post_again(&self, ex: &mut Execution, at: &Moment) -> CallResult<()> {
        let r = at
            .recorder
            .and_then(|(table, id)| {
                Some(RefValue {
                    obj: self.app.model().obj_of_ref_number(table)?,
                    id: RefId(id),
                })
            })
            .ok_or_else(|| internal("a record of a sequence without its document"))?;
        let inst = crate::objects::stored_instance(ex, self.app, r)?.ok_or_else(|| {
            refusal("Восстановить: документа записи последовательности нет в базе")
        })?;
        let mode = |t: &str, v: &str| {
            bsl_stdlib::api::system_enum_value(t, v)
                .ok_or_else(|| internal("no value of a mode of a document"))
        };
        let args = [
            Arg::Val(mode("РежимЗаписиДокумента", "Проведение")?),
            Arg::Val(mode("РежимПроведенияДокумента", "Неоперативный")?),
        ];
        crate::write::write_document(ex, &inst, &args)
    }

    fn first_document(&self) -> Option<(u32, [u8; 16])> {
        let recorder = self
            .def
            .fields
            .iter()
            .find(|f| f.std == Some(StdAttr::Recorder))?;
        recorder.types.atoms.iter().find_map(|a| match a {
            crate::model::TypeAtom::Ref(o) => {
                Some((self.app.model().storage_of(*o)?.ref_number?, RefId::NIL.0))
            }
            _ => None,
        })
    }

    fn put_restored(&self, ex: &mut Execution, cuts: &[Cut], target: &Moment) -> CallResult<()> {
        let t = &self.tables;
        let with_dimensions = self.dimensions().next().is_some();
        let (bound, unbound) = self.reading(ex, |rd| {
            let mut bound: Vec<Vec<FieldValue>> = Vec::new();
            let mut unbound = false;
            for cut in cuts.iter().filter(|c| !c.nothing) {
                for row in t.rows(rd, (t.bounds, t.bi), self.on_bounds(cut))? {
                    let (_, row) = row?;
                    bound.push(
                        t.parts
                            .iter()
                            .filter_map(|p| row.get(usize::from(p.bound.0)).cloned())
                            .collect(),
                    );
                }
                for row in t.rows(rd, (t.main, t.mi), self.on_records(cut))? {
                    let (_, row) = row?;
                    let c = t.combination(&row);
                    if !bound.iter().any(|b| t.same_combination(b, &c)) {
                        if with_dimensions {
                            unbound = true;
                        } else {
                            bound.push(c);
                        }
                    }
                }
            }
            Ok((bound, unbound))
        })?;
        if unbound {
            return Err(refusal("Восстановить: комбинация измерений без границы").into());
        }
        let txn = CallTxn::of_call(ex).ok_or_else(|| internal("a boundary outside a call"))?;
        txn.with_write(&**self.app, |w| {
            for c in &bound {
                t.put_bound(w, c, target)?;
            }
            Ok(())
        })
        .map_err(|e| e.call_error(ex))?;
        crate::commit_guard::guard(self.app, &txn, t.obj);
        Ok(())
    }
}

fn count(ex: &mut Execution, v: &Value) -> CallResult<usize> {
    match ex.call_method(v, "Количество", &mut [], true)? {
        Value::Number(n) => Ok(usize::try_from(n.trunc_to_i64_saturating()).unwrap_or(0)),
        _ => Err(internal("a count that is not a number").into()),
    }
}

fn item(ex: &mut Execution, v: &Value, i: usize) -> CallResult<Value> {
    let mut at = [Arg::Val(Value::from(i64::try_from(i).unwrap_or(i64::MAX)))];
    Ok(ex.call_method(v, "Получить", &mut at, true)?)
}
