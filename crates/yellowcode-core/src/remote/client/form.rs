use std::any::Any;
use std::rc::Rc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    ObjRef, TypeId, Value as VmValue,
};
use onec_client::{AttrValue, Cell, FormField, FormRun, FormValue, RawValue, Value};

use super::field_type::{reference_types, to_field};
use super::items::{FORM_CURRENT, FORM_ITEMS, FORM_URL};
use super::values::{from_vm, raw_to_vm, server_value, to_vm};
use super::{Shared, Types, WeakShared, collections, items, stop};

fn shared(w: &WeakShared) -> CallResult<Shared> {
    w.upgrade().ok_or_else(|| {
        HostError::text("Сеанс клиента закрыт", "The client session is closed").into()
    })
}

fn unsupported(ex: &mut Execution, path: &str) -> Exception {
    let t = format!(
        "{path}: this member of the form is not supported on this client (only the attributes of the form and the fields of its main attribute)"
    );
    stop(ex, &t, false)
}

fn named(f: &FormField, name: &str) -> bool {
    let n = fold_name(name);
    [f.name.as_deref(), f.name_ru.as_deref()]
        .into_iter()
        .flatten()
        .any(|x| fold_name(x) == n)
}

pub(super) fn value_now(run: &FormRun, path: &str) -> Option<FormValue> {
    let (head, field) = match path.split_once('.') {
        Some((h, f)) => (h, Some(f)),
        None => (path, None),
    };
    let a = run
        .attributes()
        .iter()
        .find(|a| named(&a.attribute.field, head))?;
    match (&a.value, field) {
        (AttrValue::Cell(c), None) => Some(FormValue::Cell(c.clone())),
        (AttrValue::Object { fields, .. }, Some(f)) => fields
            .iter()
            .find(|(x, _)| named(x, f))
            .map(|(_, c)| FormValue::Cell(c.clone())),
        _ => None,
    }
}

fn pending(bridge: &Shared, k: usize, path: &str) -> Option<Value> {
    bridge
        .borrow_mut()
        .pending_at(k)?
        .iter()
        .rev()
        .find(|(p, _)| fold_name(p) == fold_name(path))
        .map(|(_, v)| v.clone())
}

pub(super) fn assign(bridge: &Shared, k: usize, path: String, v: Value) {
    let mut b = bridge.borrow_mut();
    if let Some(p) = b.pending_at(k) {
        p.retain(|(p, _)| fold_name(p) != fold_name(&path));
        p.push((path, v));
    }
}

const PERIOD_KEY: &str = "period|";

const FIELD_PLACES: usize = 1 << 20;

fn period_date(text: &str) -> Option<bsl_prim::BslDate> {
    let n = |r: std::ops::Range<usize>| text.get(r)?.parse::<u32>().ok();
    if text.len() != 19 {
        return None;
    }
    bsl_prim::BslDate::from_parts(
        n(0..4)?,
        n(5..7)?,
        n(8..10)?,
        n(11..13)?,
        n(14..16)?,
        n(17..19)?,
    )
}

fn client_period(
    ex: &mut Execution,
    path: &str,
    p: &onec_client::Period,
) -> CallResult<Option<(String, VmValue)>> {
    let key = |s: &str, e: &str| format!("{PERIOD_KEY}{path}|{}|{s}|{e}", p.variant);
    if p.variant == "Custom" {
        let (Some(start), Some(end)) = (p.start.as_deref(), p.end.as_deref()) else {
            return Ok(None);
        };
        let (Some(a), Some(b)) = (period_date(start), period_date(end)) else {
            return Ok(None);
        };
        let made = ex.construct_by_name(
            "СтандартныйПериод",
            &mut [Arg::Val(VmValue::Date(a)), Arg::Val(VmValue::Date(b))],
        )?;
        return Ok(Some((key(start, end), made)));
    }
    let Some(variant) = platform_catalog::catalog()
        .find_type("StandardPeriodVariant")
        .and_then(|t| bsl_stdlib::enums::enum_value(t, &p.variant))
    else {
        return Ok(None);
    };
    let made = ex.construct_by_name("СтандартныйПериод", &mut [Arg::Val(variant)])?;
    Ok(Some((key("", ""), made)))
}

const SERVER_KEY: &str = "coll|";
const PENDING_KEY: &str = "pend|";

pub(super) fn collection_changes(ex: &mut Execution) {
    let Some(d) = super::host_data(ex) else {
        return;
    };
    let kept: Vec<((usize, usize), String, VmValue)> = d
        .attr_values
        .iter()
        .filter(|(_, s, _)| s.starts_with(SERVER_KEY) || s.starts_with(PENDING_KEY))
        .cloned()
        .collect();
    let bridge = d.bridge.clone();
    for ((k, place), seen, v) in kept {
        let before = seen
            .strip_prefix(SERVER_KEY)
            .or_else(|| seen.strip_prefix(PENDING_KEY))
            .unwrap_or_default();
        let Ok(now) = from_vm(ex, &v) else {
            continue;
        };
        let now_text = format!("{now:?}");
        if now_text == before {
            continue;
        }
        let path = bridge.borrow().run_at(k).and_then(|r| {
            r.attributes()
                .get(place)
                .map(|a| a.attribute.field.display_name().to_string())
        });
        let Some(path) = path else {
            continue;
        };
        let holds = match pending(&bridge, k, &path) {
            Some(v) => format!("{v:?}") == before,
            None => bridge
                .borrow()
                .run_at(k)
                .and_then(|r| r.attributes().get(place))
                .is_some_and(|a| match &a.value {
                    AttrValue::Cell(Cell::Value(v)) => format!("{v:?}") == before,
                    _ => false,
                }),
        };
        if !holds {
            if let Some(d) = super::host_data(ex) {
                d.attr_values
                    .retain(|(at, s, _)| *at != (k, place) || *s != seen);
            }
            continue;
        }
        assign(&bridge, k, path, now);
        if let Some(d) = super::host_data(ex) {
            for e in d.attr_values.iter_mut() {
                if e.0 == (k, place) && e.1 == seen {
                    e.1 = format!("{PENDING_KEY}{now_text}");
                }
            }
        }
    }
}

pub(super) fn period_changes(ex: &mut Execution) {
    let Some(d) = super::host_data(ex) else {
        return;
    };
    let periods: Vec<(usize, String, VmValue)> = d
        .attr_values
        .iter()
        .filter(|(_, seen, _)| seen.starts_with(PERIOD_KEY))
        .map(|((k, _), seen, v)| (*k, seen.clone(), v.clone()))
        .collect();
    let bridge = d.bridge.clone();
    for (k, seen, v) in periods {
        let mut parts = seen[PERIOD_KEY.len()..].split('|');
        let (Some(path), Some(variant), Some(start), Some(end)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some(now) = ex
            .get_member(&v, "Вариант")
            .ok()
            .and_then(|x| bsl_stdlib::enums::as_enum_value(&x).map(|e| e.name_en().to_string()))
        else {
            continue;
        };
        let date = |ex: &mut Execution, name: &str| match ex.get_member(&v, name) {
            Ok(VmValue::Date(x)) => Some(x.to_xml_string()),
            _ => None,
        };
        let text = if now == "Custom" {
            let (Some(a), Some(b)) = (date(ex, "ДатаНачала"), date(ex, "ДатаОкончания"))
            else {
                continue;
            };
            if variant == now && a == start && b == end {
                continue;
            }
            format!("{a}..{b}")
        } else if variant == now {
            continue;
        } else {
            now
        };
        assign(&bridge, k, path.to_string(), Value::String(text));
    }
}

fn is_collection(v: &Value) -> bool {
    matches!(
        v,
        Value::Structure(_) | Value::Array(_) | Value::Map(_) | Value::ValueList(_)
    )
}

fn not_form_data(field: &FormField, v: &Value) -> Option<HostError> {
    let (ru, en) = match v {
        Value::Array(a) if !a.fixed => ("Массив", "Array"),
        Value::Map(m) if !m.is_fixed() => ("Соответствие", "Map"),
        _ => return None,
    };
    field.ty.ids.is_empty().then(|| {
        HostError::text(
            &format!("Тип \"{ru}\" не может использоваться в данных формы"),
            &format!("Type \"{en}\" cannot be used in form data"),
        )
    })
}

fn kept(
    ex: &mut Execution,
    at: (usize, usize),
    seen: &str,
    make: impl FnOnce(&Execution) -> VmValue,
) -> VmValue {
    let sent = seen
        .strip_prefix(SERVER_KEY)
        .map(|s| format!("{PENDING_KEY}{s}"));
    let known = super::host_data(ex).and_then(|d| {
        d.attr_values
            .iter()
            .find(|(k, s, _)| *k == at && (s == seen || sent.as_ref() == Some(s)))
            .map(|(_, _, v)| v.clone())
    });
    if let Some(v) = known {
        return v;
    }
    let v = make(ex);
    if let Some(d) = super::host_data(ex) {
        d.attr_values.retain(|(k, _, _)| *k != at);
        d.attr_values.push((at, seen.to_string(), v.clone()));
    }
    v
}

fn cell_to_vm(ex: &Execution, c: &Cell, ty: TypeId) -> VmValue {
    match c {
        Cell::Value(v) => to_vm(ex, v, ty),
        Cell::Raw(_) => server_value(ty, None, "значение"),
    }
}

fn attr_to_vm(
    ex: &Execution,
    v: &Value,
    ty: TypeId,
    bridge: &WeakShared,
    form: usize,
    path: &str,
) -> VmValue {
    let origin = super::value_list::Origin {
        bridge: bridge.clone(),
        form,
        path: path.to_string(),
    };
    super::value_list::list_value_at(v, ty, Some(origin)).unwrap_or_else(|| to_vm(ex, v, ty))
}

const FORM_METHOD: u32 = u32::MAX - 100;

const EXPORT_BASE: u32 = 1 << 24;

fn export_of(ex: &mut Execution, form: usize, name: &str) -> Option<MemberId> {
    let inst = form_instance(ex, form)?;
    let (i, m) = inst.module().method(name)?;
    if !m.export {
        return None;
    }
    let function = u32::from(matches!(m.kind, bsl_syntax::ast::MethodKind::Function));
    i.checked_mul(2)
        .and_then(|x| x.checked_add(EXPORT_BASE + function))
        .map(MemberId)
}

const EXPORT_VAR_BASE: u32 = 1 << 23;

fn export_var_of(ex: &mut Execution, form: usize, name: &str) -> Option<MemberId> {
    let inst = form_instance(ex, form)?;
    let folded = fold_name(name);
    let i = inst
        .module()
        .vars
        .iter()
        .position(|v| v.export && *v.name.folded == *folded)?;
    u32::try_from(i)
        .ok()
        .and_then(|i| i.checked_add(EXPORT_VAR_BASE))
        .filter(|m| *m < EXPORT_BASE)
        .map(MemberId)
}

fn form_instance(ex: &mut Execution, form: usize) -> Option<bsl_vm::ModuleInstanceRef> {
    super::host_data(ex)?
        .forms
        .iter()
        .find(|(k, _)| *k == form)
        .map(|(_, inst)| inst.clone())
}

fn export_var_place(ex: &mut Execution, form: usize, m: MemberId) -> Option<bsl_vm::Place> {
    let i = usize::try_from(m.0.checked_sub(EXPORT_VAR_BASE)?).ok()?;
    let inst = form_instance(ex, form)?;
    let name = inst.module().vars.get(i)?.name.name.to_string();
    inst.export_var(&name)
}

fn form_method_of(m: MemberId) -> Option<usize> {
    let k = usize::try_from(FORM_METHOD.checked_sub(m.0)?).ok()?;
    (k < 2).then_some(k)
}

pub(super) struct FormObject {
    bridge: WeakShared,
    types: Types,
    form: usize,
    fid: String,
}

impl FormObject {
    pub(super) fn index(&self) -> usize {
        self.form
    }

    pub(super) fn fid(&self) -> &str {
        &self.fid
    }

    pub(super) fn bridge_alive(&self) -> bool {
        self.bridge.upgrade().is_some()
    }
}

pub(super) fn form_value(bridge: WeakShared, types: Types, form: usize, fid: String) -> ObjRef {
    Rc::new(FormObject {
        bridge,
        types,
        form,
        fid,
    })
}

fn not_readable(name: &str) -> HostError {
    HostError::text(
        &format!("Поле объекта недоступно для чтения ({name})"),
        &format!("Object field is not readable ({name})"),
    )
}

fn form_data_kept() -> HostError {
    HostError::text(
        "Нельзя изменять поле, содержащее объект данных формы",
        "A field that contains a form data object cannot be changed",
    )
}

fn not_writable(name: &str) -> HostError {
    HostError::text(
        &format!("Поле объекта недоступно для записи ({name})"),
        &format!("Object field is not writable ({name})"),
    )
}

impl HostObject for FormObject {
    fn type_id(&self) -> TypeId {
        self.types.form
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        if let Some(k) = super::queue::form_method(name) {
            return u32::try_from(k).ok().map(|k| MemberId(FORM_METHOD - k));
        }
        let Some(bridge) = self.bridge.upgrade() else {
            return super::windows::member(name);
        };
        let b = bridge.borrow();
        let run = b.run_at(self.form)?;
        let i = run
            .attributes()
            .iter()
            .position(|a| named(&a.attribute.field, name));
        match i {
            Some(i) => u32::try_from(i).ok().map(MemberId),
            None => items::form_member(name).or_else(|| super::windows::member_for_form(run, name)),
        }
    }
    fn lacks_property(&self, name: &str) -> bool {
        if self.find_member(name).is_some() {
            return false;
        }
        let Some(bridge) = self.bridge.upgrade() else {
            return false;
        };
        let b = bridge.borrow();
        let Some(run) = b.run_at(self.form) else {
            return false;
        };
        let (props, methods, _) = super::names::form_members(&super::names::extensions_of(run));
        let n = fold_name(name).to_string();
        !props.contains(&n) && !methods.contains(&n)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        match self
            .find_member(name)
            .or_else(|| export_of(ex, self.form, name))
            .or_else(|| export_var_of(ex, self.form, name))
        {
            Some(m) => Ok(Some(m)),
            None if matches!(&*fold_name(name), "свойство" | "property") => Ok(None),
            None => Err(unsupported(ex, &format!("ЭтаФорма.{name}"))),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if (EXPORT_VAR_BASE..EXPORT_BASE).contains(&m.0) {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        if (EXPORT_BASE..FORM_METHOD - 100).contains(&m.0) {
            return Some(MemberKind::Method {
                is_function: m.0 & 1 == 1,
                min_args: 0,
                max_args: None,
            });
        }
        if form_method_of(m).is_some() {
            return Some(MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(3),
            });
        }
        if m.0 >= super::windows::MEMBER_BASE {
            return super::windows::member_kind(m);
        }
        if m == FORM_ITEMS {
            return Some(MemberKind::Property {
                readable: true,
                writable: false,
            });
        }
        if m == FORM_CURRENT || m == FORM_URL {
            return Some(MemberKind::Property {
                readable: true,
                writable: true,
            });
        }
        let (readable, writable) = self
            .bridge
            .upgrade()
            .and_then(|bridge| {
                let b = bridge.borrow();
                let run = b.run_at(self.form)?;
                let a = run.attributes().get(m.0 as usize)?;
                let readable = !run.attr_unreadable(m.0 as usize);
                let writable =
                    readable && !a.attribute.field.read_only && !a.attribute.field.no_edit;
                Some((readable, writable))
            })
            .unwrap_or((true, true));
        Some(MemberKind::Property { readable, writable })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        match m {
            FORM_ITEMS => {
                return Ok(items::items_value(
                    self.bridge.clone(),
                    self.types,
                    self.form,
                ));
            }
            FORM_CURRENT => return items::current_item(ex, &self.bridge, self.types, self.form),
            FORM_URL => {
                let given = self
                    .bridge
                    .upgrade()
                    .and_then(|b| b.borrow().run_at(self.form).map(|r| r.view().url_given));
                if given == Some(false) {
                    return Ok(VmValue::from(""));
                }
                return Err(super::refused(
                    ex,
                    "ФормаКлиентскогоПриложения",
                    "НавигационнаяСсылка",
                )
                .into());
            }
            _ => {}
        }
        if (EXPORT_VAR_BASE..EXPORT_BASE).contains(&m.0) {
            let Some(place) = export_var_place(ex, self.form, m) else {
                return Err(CallError::Exc(unsupported(
                    ex,
                    "ЭтаФорма (an export variable)",
                )));
            };
            return Ok(place.get(ex)?);
        }
        if m.0 >= super::windows::MEMBER_BASE {
            return super::windows::get(ex, self.form, m);
        }
        let bridge = shared(&self.bridge)?;
        let coll = bridge
            .borrow()
            .frm(self.form)
            .collection(m.0 as usize, None);
        if let Some(c) = coll {
            let tree = bridge.borrow().frm(self.form).coll_is_tree(c);
            return Ok(collections::coll_value(
                &self.bridge,
                self.form,
                self.types,
                c,
                tree,
            ));
        }
        let (name, value, main, field, unreadable) = {
            let b = bridge.borrow();
            let Some(run) = b.run_at(self.form) else {
                return Err(HostError::text("Нет реквизита", "No attribute").into());
            };
            let Some(a) = run.attributes().get(m.0 as usize) else {
                return Err(HostError::text("Нет реквизита", "No attribute").into());
            };
            (
                a.attribute.field.display_name().to_string(),
                a.value.clone(),
                a.main,
                a.attribute.field.clone(),
                run.attr_unreadable(m.0 as usize),
            )
        };
        if unreadable {
            return Err(not_readable(&name).into());
        }
        if !matches!(value, AttrValue::Period(_))
            && let Some(v) = pending(&bridge, self.form, &name)
        {
            if is_collection(&v) {
                let key = format!("{PENDING_KEY}{v:?}");
                let known = super::host_data(ex).and_then(|d| {
                    d.attr_values
                        .iter()
                        .find(|(k, s, _)| *k == (self.form, m.0 as usize) && *s == key)
                        .map(|(_, _, x)| x.clone())
                });
                if let Some(x) = known {
                    return Ok(x);
                }
            }
            return Ok(attr_to_vm(
                ex,
                &v,
                self.types.server,
                &self.bridge,
                self.form,
                &name,
            ));
        }
        let t = self.types.server;
        Ok(match value {
            AttrValue::Cell(Cell::Value(
                v @ (Value::Structure(_) | Value::Array(_) | Value::Map(_)),
            )) => kept(
                ex,
                (self.form, m.0 as usize),
                &format!("{SERVER_KEY}{v:?}"),
                |ex| to_vm(ex, &v, t),
            ),
            AttrValue::Cell(Cell::Value(v)) => {
                attr_to_vm(ex, &v, t, &self.bridge, self.form, &name)
            }
            AttrValue::Cell(c) => cell_to_vm(ex, &c, t),
            AttrValue::Object { .. } => {
                let _ = main;
                VmValue::Object(Rc::new(MainObject {
                    bridge: self.bridge.clone(),
                    types: self.types,
                    attr: m.0 as usize,
                    form: self.form,
                }))
            }
            AttrValue::Period(p) => match client_period(ex, &name, &p)? {
                Some((key, made)) => kept(ex, (self.form, m.0 as usize), &key, |_| made),
                None => server_value(t, None, "СтандартныйПериод"),
            },
            AttrValue::Rows { .. } => server_value(t, None, "ДанныеФормыКоллекция"),
            AttrValue::Sheet => super::sheet::sheet_value(&self.bridge, self.form, m.0 as usize, t),
            AttrValue::Other(raw) if super::planner::is_planner_field(&field) => {
                let earlier = super::planner::kept_raw(ex, &bridge, self.form, m.0 as usize);
                let raw = earlier.clone().unwrap_or(raw);
                let made = kept(ex, (self.form, m.0 as usize), &raw, |_| {
                    super::planner::of_raw(&raw).unwrap_or_default()
                });
                if earlier.is_some() {
                    crate::remote::planner::mark_changed(&made);
                }
                if matches!(made, VmValue::Undefined) {
                    server_value(t, None, &name)
                } else {
                    made
                }
            }
            AttrValue::Other(raw)
                if super::composer::is_settings_composer(&raw)
                    && !super::listvalue::is_dynamic_list(&raw) =>
            {
                kept(ex, (self.form, m.0 as usize), &raw, |_| {
                    super::composer::composer_value(&self.bridge, self.form, t, &raw)
                })
            }
            AttrValue::Other(raw) if super::listvalue::is_dynamic_list(&raw) => {
                kept(ex, (self.form, m.0 as usize), &raw, |_| {
                    super::listvalue::list_value(t, &name, &raw)
                })
            }
            AttrValue::Other(raw) => {
                let read = bridge.borrow().frm(self.form).raw_value(&raw);
                match read {
                    Some(
                        r @ (RawValue::Structure { .. }
                        | RawValue::Array { .. }
                        | RawValue::Map { .. }),
                    ) => kept(ex, (self.form, m.0 as usize), &raw, |ex| {
                        raw_to_vm(ex, &r, t)
                    }),
                    _ => server_value(t, None, &name),
                }
            }
        })
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        if m == FORM_CURRENT {
            return items::set_current_item(ex, &self.bridge, &v, self.form);
        }
        if m == FORM_URL {
            return Err(
                super::refused(ex, "ФормаКлиентскогоПриложения", "НавигационнаяСсылка").into(),
            );
        }
        if (EXPORT_VAR_BASE..EXPORT_BASE).contains(&m.0) {
            let Some(place) = export_var_place(ex, self.form, m) else {
                return Err(CallError::Exc(unsupported(
                    ex,
                    "ЭтаФорма (an export variable)",
                )));
            };
            return Ok(place.set(ex, v)?);
        }
        if m.0 >= super::windows::MEMBER_BASE {
            return super::windows::set(ex, self.form, m, v);
        }
        let bridge = shared(&self.bridge)?;
        let (name, settable, form_data, deny_write, field) = {
            let b = bridge.borrow();
            let Some(run) = b.run_at(self.form) else {
                return Err(HostError::text("Нет реквизита", "No attribute").into());
            };
            let Some(a) = run.attributes().get(m.0 as usize) else {
                return Err(HostError::text("Нет реквизита", "No attribute").into());
            };
            let deny_write = a.attribute.field.read_only
                || a.attribute.field.no_edit
                || run.attr_unreadable(m.0 as usize);
            let settable = matches!(a.value, AttrValue::Cell(_) | AttrValue::Other(_))
                && !a.main
                && !a.attribute.is_spreadsheet()
                && a.attribute.object.is_none();
            (
                a.attribute.field.display_name().to_string(),
                settable,
                matches!(a.value, AttrValue::Object { .. } | AttrValue::Rows { .. }),
                deny_write,
                a.attribute.field.clone(),
            )
        };
        if deny_write {
            return Err(not_writable(&name).into());
        }
        if form_data {
            return Err(form_data_kept().into());
        }
        if !settable {
            return Err(CallError::Exc(unsupported(
                ex,
                &format!("{name} (a value of this kind set by code)"),
            )));
        }
        let given = v;
        let refs = reference_types(&bridge, self.form, &field);
        let given = to_field(ex, &field, refs.as_deref(), self.types.server, given)?;
        let v = match from_vm(ex, &given) {
            Ok(v) => v,
            Err(e) => return Err(CallError::Exc(unsupported(ex, &format!("{name} ({e})")))),
        };
        if let Some(e) = not_form_data(&field, &v) {
            return Err(e.into());
        }
        if let Some(d) = super::host_data(ex) {
            let at = (self.form, m.0 as usize);
            d.attr_values.retain(|(k, _, _)| *k != at);
            if is_collection(&v) {
                d.attr_values
                    .push((at, format!("{PENDING_KEY}{v:?}"), given));
            }
        }
        assign(&bridge, self.form, name, v);
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        if let Some(k) = form_method_of(m) {
            return super::queue::form_call(ex, self.form, k, args);
        }
        if (EXPORT_BASE..FORM_METHOD - 100).contains(&m.0) {
            let i = ((m.0 - EXPORT_BASE) >> 1) as usize;
            let inst = super::host_data(ex).and_then(|d| {
                d.forms
                    .iter()
                    .find(|(k, _)| *k == self.form)
                    .map(|(_, inst)| inst.clone())
            });
            let method = inst.as_ref().and_then(|inst| {
                inst.module()
                    .methods
                    .get(i)
                    .map(|x| (x.name.name.to_string(), x.callable_only))
            });
            if let (Some(inst), Some((name, other_part))) = (inst, method) {
                if other_part {
                    let app = ex.runtime().app().clone();
                    return Ok(app.call_other_part(ex, Some(&inst), &name, args)?);
                }
                return Ok(ex.call(&inst, &name, args)?);
            }
            return Err(CallError::Exc(unsupported(
                ex,
                "ЭтаФорма (an exported method)",
            )));
        }
        if m.0 >= super::windows::MEMBER_BASE {
            if self.bridge.upgrade().is_some() {
                return super::windows::call(ex, self.form, m, args);
            }
            if let Some(k) = super::host_form_index_by_fid(ex, &self.fid) {
                return super::windows::call(ex, k, m, args);
            }
            if super::windows::name_of(m) == "Открыта" {
                let open = super::host_data(ex)
                    .is_some_and(|d| !self.fid.is_empty() && d.open_fids.contains(&self.fid));
                return Ok(VmValue::Bool(open));
            }
            let _ = shared(&self.bridge)?;
        }
        Err(CallError::Exc(unsupported(ex, "ЭтаФорма (a method)")))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        let bridge = shared(&self.bridge)?;
        let b = bridge.borrow();
        let title = b
            .run_at(self.form)
            .and_then(|r| r.view().title.clone())
            .unwrap_or_default();
        Ok(Some(Str::from(title.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let other = other.as_any().downcast_ref::<FormObject>()?;
        if self.bridge.ptr_eq(&other.bridge) {
            return Some(self.form == other.form);
        }
        if !self.fid.is_empty() && !other.fid.is_empty() {
            return Some(self.fid == other.fid);
        }
        Some(false)
    }
}

pub(super) struct MainObject {
    bridge: WeakShared,
    types: Types,
    attr: usize,
    form: usize,
}

impl MainObject {
    fn field_member(&self, name: &str) -> Option<MemberId> {
        let bridge = self.bridge.upgrade()?;
        let b = bridge.borrow();
        let AttrValue::Object { fields, tables } =
            &b.run_at(self.form)?.attributes().get(self.attr)?.value
        else {
            return None;
        };
        let k = fields
            .iter()
            .position(|(f, _)| named(f, name))
            .or_else(|| {
                tables
                    .iter()
                    .position(|(t, _, _)| named(t, name))
                    .map(|i| fields.len() + i)
            })?;
        Some(collections::own(k))
    }

    fn own(&self, m: MemberId) -> Option<MemberId> {
        if collections::own_index(m).is_some() {
            return Some(m);
        }
        self.field_member(collections::platform_member(self.types.coll.structure, m)?)
    }

    fn field(&self, m: MemberId) -> Option<(String, FormField, Option<Cell>, bool)> {
        let k = collections::own_index(self.own(m)?)?;
        let bridge = self.bridge.upgrade()?;
        let b = bridge.borrow();
        let a = b.run_at(self.form)?.attributes().get(self.attr)?;
        let AttrValue::Object { fields, tables } = &a.value else {
            return None;
        };
        let head = a.attribute.field.display_name().to_string();
        if let Some((f, c)) = fields.get(k) {
            return Some((head, f.clone(), Some(c.clone()), false));
        }
        tables
            .get(k - fields.len())
            .map(|(t, _, _)| (head, t.clone(), None, true))
    }
}

impl HostObject for MainObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.types.coll.structure)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.field_member(name)
    }
    fn lacks_property(&self, name: &str) -> bool {
        let Some(bridge) = self.bridge.upgrade() else {
            return false;
        };
        let b = bridge.borrow();
        let known = b
            .run_at(self.form)
            .and_then(|r| r.attributes().get(self.attr))
            .is_some_and(|a| matches!(a.value, AttrValue::Object { .. }));
        drop(b);
        known && self.field_member(name).is_none()
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(unsupported(ex, &format!("Объект.{name}"))),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (readable, writable) = self
            .field(m)
            .and_then(|(_, f, _, table)| {
                let bridge = self.bridge.upgrade()?;
                let b = bridge.borrow();
                let run = b.run_at(self.form)?;
                let readable = !run.object_field_unreadable(self.attr, &f.id);
                let writable = if table {
                    true
                } else {
                    readable && !f.read_only && !f.no_edit
                };
                Some((readable, writable))
            })
            .unwrap_or((true, true));
        Some(MemberKind::Property { readable, writable })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let bridge = shared(&self.bridge)?;
        let Some((head, f, cell, table)) = self.field(m) else {
            return Err(collections::no_field(ex, self.types.coll.structure, m));
        };
        if bridge
            .borrow()
            .run_at(self.form)
            .is_some_and(|r| r.object_field_unreadable(self.attr, &f.id))
        {
            return Err(not_readable(f.display_name()).into());
        }
        let path = format!("{head}.{}", f.display_name());
        if table {
            let coll = bridge
                .borrow()
                .frm(self.form)
                .table_collection(self.attr, f.display_name());
            return Ok(match coll {
                Some(c) => collections::coll_value(&self.bridge, self.form, self.types, c, false),
                None => server_value(self.types.server, None, &path),
            });
        }
        if let Some(Cell::Raw(raw)) = &cell {
            let register = bridge
                .borrow()
                .run_at(self.form)
                .filter(|r| r.attributes().get(self.attr).is_some_and(|a| a.main))
                .and_then(|r| r.register_of_key(&f))
                .map(str::to_string);
            if let Some(register) = register {
                return Ok(VmValue::Object(Rc::new(super::values::SourceKeyValue {
                    ty: self.types.server,
                    register,
                    raw: raw.clone(),
                })));
            }
        }
        if let Some(Cell::Raw(raw)) = &cell {
            let read = bridge.borrow().frm(self.form).raw_period(raw);
            if let Some(p) = read
                && let Some((key, made)) = client_period(ex, &path, &p)?
            {
                let at = (
                    self.form,
                    FIELD_PLACES
                        + self.attr * FIELD_PLACES
                        + self.own(m).and_then(collections::own_index).unwrap_or(0),
                );
                return Ok(kept(ex, at, &key, |_| made));
            }
        }
        if let Some(v) = pending(&bridge, self.form, &path) {
            return Ok(attr_to_vm(
                ex,
                &v,
                self.types.server,
                &self.bridge,
                self.form,
                &path,
            ));
        }
        Ok(match cell {
            Some(Cell::Value(v)) => {
                attr_to_vm(ex, &v, self.types.server, &self.bridge, self.form, &path)
            }
            Some(Cell::Raw(raw)) if super::composer::is_settings_composer(&raw) => {
                super::composer::composer_value(&self.bridge, self.form, self.types.server, &raw)
            }
            Some(c) => cell_to_vm(ex, &c, self.types.server),
            None => VmValue::Undefined,
        })
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        let bridge = shared(&self.bridge)?;
        let Some((head, f, _, table)) = self.field(m) else {
            return Err(collections::no_field(ex, self.types.coll.structure, m));
        };
        let path = format!("{head}.{}", f.display_name());
        if table {
            return Err(form_data_kept().into());
        }
        let unreadable = bridge
            .borrow()
            .run_at(self.form)
            .is_some_and(|r| r.object_field_unreadable(self.attr, &f.id));
        if f.read_only || f.no_edit || unreadable {
            return Err(not_writable(f.display_name()).into());
        }
        let main = bridge
            .borrow()
            .run_at(self.form)
            .and_then(|r| r.attributes().get(self.attr))
            .is_some_and(|a| a.main);
        if !main {
            return Err(CallError::Exc(unsupported(
                ex,
                &format!("{path} (a field of an attribute that is not the main one set by code)"),
            )));
        }
        let refs = reference_types(&bridge, self.form, &f);
        let v = to_field(ex, &f, refs.as_deref(), self.types.server, v)?;
        let v = from_vm(ex, &v).map_err(|e| HostError::text(&e, &e))?;
        assign(&bridge, self.form, path, v);
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        if !collections::is_member(self.types.coll.structure, m, "свойство") {
            return Err(CallError::Exc(unsupported(ex, "Объект (a method)")));
        }
        let key = collections::property_key(ex, args)?;
        let found = match key.and_then(|k| self.field_member(&k)) {
            Some(f) => Some(self.get(ex, f)?),
            None => None,
        };
        collections::property_answer(ex, args, found)
    }
}
