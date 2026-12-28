use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef,
    TypeId, Value,
};
use platform_catalog::TypeIdx;

use crate::args;
use crate::names::{member_ru, own, own_index, refuse, same, type_idx};

pub struct FormCommands {
    t: TypeIdx,
    list: RefCell<Vec<Rc<FormCommand>>>,
    edits: Rc<std::cell::Cell<u64>>,
}

pub struct FormCommand {
    t: TypeIdx,
    name: String,
    id: usize,
    added: bool,
    picture: Option<String>,
    props: RefCell<Vec<(String, Value)>>,
    title_set: std::cell::Cell<bool>,
    tooltip_set: std::cell::Cell<bool>,
    edits: Rc<std::cell::Cell<u64>>,
}

const ENUM_PROPS: [(&str, &str); 3] = [
    ("Отображение", "ButtonRepresentation"),
    ("ИспользованиеТекущейСтроки", "CurrentRowUse"),
    ("ИспользованиеВыделенныхСтрок", "SelectedRowsUse"),
];

fn auto(ty: &str) -> Option<Value> {
    bsl_stdlib::api::system_enum_value(ty, "Auto")
}

fn props(
    ex: &mut Execution,
    name: &str,
    title: &str,
    action: &str,
    modifies: bool,
    defaults: bool,
) -> Result<Vec<(String, Value)>, Exception> {
    let mut out = vec![
        ("Имя".to_string(), Value::from(name)),
        ("Заголовок".to_string(), Value::from(title)),
        ("Действие".to_string(), Value::from(action)),
        ("Подсказка".to_string(), Value::from("")),
        ("ИспользуемаяТаблица".to_string(), Value::Undefined),
        (
            "ИзменяетСохраняемыеДанные".to_string(),
            Value::Bool(modifies),
        ),
    ];
    for (prop, ty) in ENUM_PROPS {
        if (defaults || prop != "Отображение")
            && let Some(v) = auto(ty)
        {
            out.push((prop.to_string(), v));
        }
    }
    if defaults {
        out.push((
            "Картинка".to_string(),
            ex.construct_by_name("Картинка", &mut [])?,
        ));
        out.push((
            "СочетаниеКлавиш".to_string(),
            bsl_stdlib::shortcut::value_of(0, 0),
        ));
    }
    Ok(out)
}

pub(crate) fn form_commands(
    ex: &mut Execution,
    described: &[(String, String, String, bool)],
    ids: &[(String, usize)],
    pictures: &[(String, String)],
) -> Result<Rc<FormCommands>, Exception> {
    let edits = Rc::new(std::cell::Cell::new(0));
    let mut list: Vec<Rc<FormCommand>> = Vec::new();
    let mut taken: Vec<usize> = ids.iter().map(|(_, id)| *id).collect();
    for (name, title, action, modifies) in described {
        let id = (ids.iter().find(|(n, _)| n == name)).map_or_else(
            || {
                let id = free_number(taken.iter().copied());
                taken.push(id);
                id
            },
            |(_, id)| *id,
        );
        list.push(Rc::new(FormCommand {
            t: type_idx("КомандаФормы"),
            name: name.clone(),
            id,
            added: false,
            picture: pictures
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, p)| p.clone()),
            props: RefCell::new(props(ex, name, title, action, *modifies, false)?),
            title_set: std::cell::Cell::new(false),
            tooltip_set: std::cell::Cell::new(false),
            edits: edits.clone(),
        }));
    }
    Ok(Rc::new(FormCommands {
        t: type_idx("КомандыФормы"),
        list: RefCell::new(list),
        edits,
    }))
}

fn free_number(taken: impl Iterator<Item = usize>) -> usize {
    let taken: std::collections::BTreeSet<usize> = taken.collect();
    (1..).find(|n| !taken.contains(n)).unwrap_or(usize::MAX)
}

impl FormCommands {
    fn find(&self, name: &str) -> Option<usize> {
        self.list.borrow().iter().position(|c| same(&c.name, name))
    }

    fn at(&self, i: usize) -> Option<Rc<FormCommand>> {
        self.list.borrow().get(i).cloned()
    }

    pub(crate) fn edits(&self) -> u64 {
        self.edits.get()
    }

    pub(crate) fn added_numbered(&self) -> Vec<(usize, Rc<FormCommand>)> {
        debug_assert!(self.numbers_differ(), "two commands of one number");
        self.list
            .borrow()
            .iter()
            .filter(|c| c.added)
            .map(|c| (c.id, c.clone()))
            .collect()
    }

    pub(crate) fn command(&self, name: &str) -> Option<Rc<FormCommand>> {
        self.find(name).and_then(|i| self.at(i))
    }

    pub(crate) fn any_retitled(&self) -> bool {
        self.list.borrow().iter().any(|c| c.retitled())
    }

    fn numbers_differ(&self) -> bool {
        let list = self.list.borrow();
        list.iter()
            .enumerate()
            .all(|(i, c)| !c.added || !list[..i].iter().any(|p| p.id == c.id))
    }

    pub(crate) fn number_of(&self, name: &str) -> Option<usize> {
        self.command(name).map(|c| c.id)
    }

    fn add(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let name = args::text(ex, args, 0)?;
        if self.find(&name).is_some() {
            return Err(HostError::text("Имя не уникально", "Name is not unique!").into());
        }
        let id = free_number(self.list.borrow().iter().map(|c| c.id));
        let c = Rc::new(FormCommand {
            t: type_idx("КомандаФормы"),
            name: name.clone(),
            id,
            added: true,
            picture: None,
            props: RefCell::new(props(ex, &name, "", "", false, true)?),
            title_set: std::cell::Cell::new(false),
            tooltip_set: std::cell::Cell::new(false),
            edits: self.edits.clone(),
        });
        self.list.borrow_mut().push(c.clone());
        self.edits.set(self.edits.get() + 1);
        Ok(Value::Object(c as ObjRef))
    }

    fn remove(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let v = args::value(ex, args, 0)?;
        let Some(c) = v
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<FormCommand>())
        else {
            return Err(
                HostError::not_implemented("КомандыФормы", "Удалить: не команда формы").into(),
            );
        };
        if !c.added {
            return Err(HostError::text(
                "Возможно удаление только программно добавленной команды",
                "Only a command added by code can be deleted",
            )
            .into());
        }
        let i = self.find(&c.name);
        let old = i.map(|i| self.list.borrow_mut().remove(i));
        if old.is_some() {
            self.edits.set(self.edits.get() + 1);
        }
        drop(old);
        Ok(Value::Undefined)
    }
}

impl HostObject for FormCommands {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.find(name).and_then(own)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        own_index(m).map(|_| MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match own_index(m).and_then(|i| self.at(i)) {
            Some(c) => Ok(Value::Object(c as ObjRef)),
            None => Err(refuse(self.t, m).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(self.t, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_ru(self.t, m).unwrap_or("") {
            "Найти" => {
                let name = args::text(ex, args, 0)?;
                Ok(self
                    .find(&name)
                    .and_then(|i| self.at(i))
                    .map(|c| Value::Object(c as ObjRef))
                    .unwrap_or_default())
            }
            "Добавить" => self.add(ex, args),
            "Удалить" => self.remove(ex, args),
            "Количество" => Ok(Value::from(self.list.borrow().len() as i64)),
            _ => Err(refuse(self.t, m).into()),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.list.borrow().len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.at(i)
            .map(|c| Value::Object(c as ObjRef))
            .ok_or_else(|| {
                HostError::text(
                    "Значение индекса выходит за границы диапазона",
                    "Index value out of range",
                )
                .into()
            })
    }
}

impl FormCommand {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn retitled(&self) -> bool {
        self.title_set.get() || self.tooltip_set.get()
    }

    pub(crate) fn tooltip_set(&self) -> bool {
        self.tooltip_set.get()
    }

    pub(crate) fn prop(&self, name: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, v)| v.clone())
    }

    fn described_picture(&self, ex: &mut Execution) -> CallResult<Option<Value>> {
        Ok(match self.picture.as_deref() {
            Some("") => Some(ex.construct_by_name("Картинка", &mut [])?),
            Some(name) => {
                let library = ex.global_property("БиблиотекаКартинок")?;
                ex.get_member(&library, name).ok()
            }
            None => None,
        })
    }
}

fn same_picture(ex: &mut Execution, a: &Value, b: &Value) -> CallResult<bool> {
    let mut text = |v: &Value| -> CallResult<Option<String>> {
        let s = ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])?;
        Ok(match s {
            Value::String(s) => Some(s.to_string_lossy()),
            _ => None,
        })
    };
    let (a, b) = (text(a)?, text(b)?);
    Ok(a.is_some() && a == b)
}

impl HostObject for FormCommand {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_ru(self.t, m).unwrap_or("");
        if name == "Картинка"
            && !self.added
            && let Some(v) = self.described_picture(ex)?
        {
            return Ok(v);
        }
        self.prop(name).ok_or_else(|| refuse(self.t, m).into())
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some(name) = member_ru(self.t, m) else {
            return Err(refuse(self.t, m).into());
        };
        if name == "Картинка" && !crate::items::is_picture(&v) {
            return Err(HostError::key(bsl_stdlib::bind::msg::PROPERTY_TYPE_MISMATCH).into());
        }
        if name == "Картинка"
            && !self.added
            && let Some(old) = self.described_picture(ex)?
        {
            return if same_picture(ex, &old, &v)? {
                Ok(())
            } else {
                Err(HostError::not_implemented(
                    "КомандаФормы",
                    "Картинка: другая картинка команды описания",
                )
                .into())
            };
        }
        let Some(old) = self.prop(name) else {
            return Err(refuse(self.t, m).into());
        };
        if ENUM_PROPS.iter().any(|(p, _)| *p == name) {
            let same_enum = matches!(
                (
                    bsl_stdlib::api::system_enum_names(&old),
                    bsl_stdlib::api::system_enum_names(&v)
                ),
                (Some((a, _)), Some((b, _))) if a == b
            );
            if !same_enum {
                return Err(HostError::text("Несоответствие типов", "Type mismatch").into());
            }
        } else if name == "ИспользуемаяТаблица" {
            let table = matches!(v, Value::Undefined)
                || v.as_object().is_some_and(|o| {
                    HostObject::type_id(&**o) == TypeId::of_catalog(type_idx("ТаблицаФормы"))
                });
            if !table {
                return Err(HostError::not_implemented(
                    "КомандаФормы",
                    "ИспользуемаяТаблица: не таблица формы",
                )
                .into());
            }
        } else if name == "СочетаниеКлавиш" {
            if bsl_stdlib::shortcut::parts(&v).is_none() {
                return Err(HostError::text("Несоответствие типов", "Type mismatch").into());
            }
        } else if name != "Действие" && v.type_id() != old.type_id() {
            return Err(HostError::not_implemented(
                "КомандаФормы",
                &format!("{name}: значение другого типа"),
            )
            .into());
        }
        match name {
            "Заголовок" if !bsl_vm::ops::equal(&old, &v) => self.title_set.set(true),
            "Подсказка" => self.tooltip_set.set(true),
            "Действие" if !bsl_vm::ops::equal(&old, &v) => {
                self.edits.set(self.edits.get() + 1);
            }
            _ => {}
        }
        let mut props = self.props.borrow_mut();
        let replaced = props
            .iter_mut()
            .find(|(n, _)| same(n, name))
            .map(|p| std::mem::replace(&mut p.1, v));
        drop(props);
        drop(replaced);
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(self.t, m).into())
    }
}
