use super::{Keys, Rule, refusal};
use crate::meta::member_name;
use bsl_prim::fold_name;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, RetainedMemory, TypeId,
    Value, creation_number,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

pub(super) const SELECT_TYPE: &str = "СтандартноеХранилищеНастроекВыборка";
pub(super) const DEFAULTS_TYPE: &str = "СтандартноеХранилищеНастроекВыборкаНастроекПоУмолчанию";

pub(super) struct Stored {
    data: Option<Vec<u8>>,
    decoded: RefCell<Option<Value>>,
}

impl Stored {
    pub(super) fn new(data: Option<Vec<u8>>) -> Self {
        Self {
            data,
            decoded: RefCell::new(None),
        }
    }

    fn get(&self, ex: &mut Execution) -> CallResult<Value> {
        if let Some(v) = self.decoded.borrow().as_ref() {
            return Ok(v.clone());
        }
        let v = match &self.data {
            Some(b) => super::decode(ex, b)?,
            None => Value::Undefined,
        };
        *self.decoded.borrow_mut() = Some(v.clone());
        Ok(v)
    }
}

pub(super) struct Row {
    pub object: Value,
    pub settings: Value,
    pub value: Stored,
    pub user: Value,
    pub presentation: Value,
    pub changed: Value,
}

#[derive(Default)]
pub(super) struct Filter {
    object: Option<String>,
    settings: Option<String>,
    user: Option<String>,
}

impl Filter {
    pub(super) fn of(
        v: &Value,
        text: &mut dyn FnMut(Value) -> CallResult<String>,
    ) -> CallResult<Result<Filter, String>> {
        let Some(pairs) = bsl_stdlib::structure_fields(v) else {
            return Ok(Err("отбор не структура".into()));
        };
        let mut f = Filter::default();
        for (name, value) in pairs {
            let field = fold_name(&name);
            if !matches!(
                field.as_str(),
                "ключобъекта"
                    | "objectkey"
                    | "ключнастроек"
                    | "settingskey"
                    | "пользователь"
                    | "user"
            ) {
                return Ok(Err(format!("поле отбора {name}")));
            }
            let s = match value {
                Value::Undefined => continue,
                Value::String(s) => s.to_string_lossy(),
                v => text(v)?,
            };
            match field.as_str() {
                "ключобъекта" | "objectkey" => f.object = Some(s),
                "ключнастроек" | "settingskey" => f.settings = Some(s),
                _ => f.user = Some(s),
            }
        }
        Ok(Ok(f))
    }

    pub(super) fn of_defaults(v: &Value) -> Result<String, String> {
        let Some(pairs) = bsl_stdlib::structure_fields(v) else {
            return Err("отбор не структура".into());
        };
        let mut key = None;
        for (name, value) in pairs {
            match (fold_name(&name).as_str(), value) {
                ("ключобъекта" | "objectkey", Value::String(s)) => {
                    key = Some(fold_name(&s.to_string_lossy()));
                }
                _ => return Err(format!("поле отбора {name}")),
            }
        }
        key.ok_or_else(|| "пустой отбор".into())
    }

    pub(super) fn user(&self) -> Option<&str> {
        self.user.as_deref()
    }

    pub(super) fn takes(&self, k: &Keys, rule: &Rule) -> bool {
        self.object
            .as_ref()
            .is_none_or(|o| rule.object(&k.object, o))
            && self
                .settings
                .as_ref()
                .is_none_or(|s| rule.text(&k.settings, s))
            && self.user.as_ref().is_none_or(|u| rule.text(&k.user, u))
    }
}

type Guard = (Arc<crate::Application>, crate::SessionUser);

struct Selection {
    ty: TypeIdx,
    rows: Vec<Row>,
    guard: Option<Guard>,
    at: Cell<usize>,
    hash: i32,
}

pub(super) fn new_selection(
    type_name: &str,
    rows: Vec<Row>,
    guard: Option<Guard>,
) -> Option<Value> {
    let ty = catalog().find_type(type_name)?;
    Some(Value::Object(Rc::new(Selection {
        ty,
        rows,
        guard,
        at: Cell::new(0),
        hash: creation_number() as i32,
    })))
}

fn out_of_selection() -> HostError {
    use crate::errors::{keys, render};
    use platform_catalog::messages::Lang;
    HostError::text(
        &render(keys::SETTINGS_OUT_OF_SELECTION, &[], Lang::Ru),
        &render(keys::SETTINGS_OUT_OF_SELECTION, &[], Lang::En),
    )
}

impl Selection {
    fn current(&self) -> Result<&Row, HostError> {
        self.at
            .get()
            .checked_sub(1)
            .and_then(|i| self.rows.get(i))
            .ok_or_else(out_of_selection)
    }
}

impl HostObject for Selection {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn boost_hash(&self) -> Option<i32> {
        Some(self.hash)
    }

    fn retained_memory(&self, visit: &mut dyn RetainedMemory) -> Result<bool, Exception> {
        visit.work(1)?;
        visit.mutable();
        for r in &self.rows {
            for v in [&r.object, &r.settings, &r.user, &r.presentation, &r.changed] {
                visit.value(v)?;
            }
            if let Some(b) = &r.value.data {
                visit.bytes(b.len() as u64)?;
            }
            if let Some(v) = r.value.decoded.borrow().as_ref() {
                visit.value(v)?;
            }
        }
        Ok(true)
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            HostObject::type_id(self),
        )))
    }

    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let field = |f: fn(&Row) -> &Value| -> CallResult<Value> { Ok(f(self.current()?).clone()) };
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "ObjectKey")) => field(|r| &r.object),
            Some((false, _, "SettingsKey")) => field(|r| &r.settings),
            Some((false, _, "Settings")) => self.current()?.value.get(ex),
            Some((false, _, "User")) => field(|r| &r.user),
            Some((false, _, "Presentation")) => field(|r| &r.presentation),
            Some((false, _, "ChangeDate")) => field(|r| &r.changed),
            Some((_, ru, _)) => Err(refusal(&format!("Выборка.{ru}")).into()),
            None => Err(refusal(&format!("Выборка.{}", m.0)).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((_, ru, _)) => Err(HostError::key(bsl_stdlib::bind::msg::PROP_NOT_WRITABLE)
                .with_arg(ru)
                .raw()
                .into()),
            None => Err(refusal(&format!("Выборка.{}", m.0)).into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((true, _, "Next")) => {
                if let (0, Some((app, user))) = (self.at.get(), &self.guard)
                    && !super::administers_data(ex, app, user)?
                {
                    return Err(crate::rights::access_violation().into());
                }
                let next = self.at.get().saturating_add(1).min(self.rows.len() + 1);
                self.at.set(next);
                Ok(Value::Bool(next <= self.rows.len()))
            }
            Some((_, ru, _)) => Err(refusal(&format!("Выборка.{ru}")).into()),
            None => Err(refusal(&format!("Выборка.{}", m.0)).into()),
        }
    }
}
