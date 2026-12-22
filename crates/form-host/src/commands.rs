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
    edits: std::cell::Cell<u64>,
}

pub struct FormCommand {
    t: TypeIdx,
    name: String,
    added: bool,
    props: RefCell<Vec<(String, Value)>>,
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
) -> Result<Rc<FormCommands>, Exception> {
    let mut list = Vec::new();
    for (name, title, action, modifies) in described {
        list.push(Rc::new(FormCommand {
            t: type_idx("КомандаФормы"),
            name: name.clone(),
            added: false,
            props: RefCell::new(props(ex, name, title, action, *modifies, false)?),
        }));
    }
    Ok(Rc::new(FormCommands {
        t: type_idx("КомандыФормы"),
        list: RefCell::new(list),
        edits: std::cell::Cell::new(0),
    }))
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
        self.list
            .borrow()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.added)
            .map(|(i, c)| (i + 1, c.clone()))
            .collect()
    }

    pub(crate) fn command(&self, name: &str) -> Option<Rc<FormCommand>> {
        self.find(name).and_then(|i| self.at(i))
    }

    pub(crate) fn number_of(&self, name: &str) -> Option<usize> {
        self.find(name).map(|i| i + 1)
    }

    fn add(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let name = args::text(ex, args, 0)?;
        if self.find(&name).is_some() {
            return Err(HostError::text("Имя не уникально", "Name is not unique!").into());
        }
        let c = Rc::new(FormCommand {
            t: type_idx("КомандаФормы"),
            name: name.clone(),
            added: true,
            props: RefCell::new(props(ex, &name, "", "", false, true)?),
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

    pub(crate) fn prop(&self, name: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| same(n, name))
            .map(|(_, v)| v.clone())
    }
}

impl HostObject for FormCommand {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_ru(self.t, m).unwrap_or("");
        self.prop(name).ok_or_else(|| refuse(self.t, m).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some(name) = member_ru(self.t, m) else {
            return Err(refuse(self.t, m).into());
        };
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
