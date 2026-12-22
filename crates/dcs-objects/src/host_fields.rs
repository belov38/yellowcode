use bsl_stdlib::bind::{arg_i64, arg_value, msg, type_mismatch};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, Value};
use platform_catalog::TypeIdx;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const COLLECTION: &str = "КоллекцияДоступныхПолейКомпоновкиДанных";
const FILTER_FIELD: &str = "ДоступноеПолеОтбораКомпоновкиДанных";
const FIELD: &str = "ДоступноеПолеКомпоновкиДанных";

fn field_class(field_use: u8) -> &'static str {
    if matches!(field_use, 2..=4) {
        FILTER_FIELD
    } else {
        FIELD
    }
}

#[derive(Clone, Debug)]
pub struct HostField {
    pub int: String,
    pub rus: String,
    pub title: String,
    pub folder: bool,
    pub table: bool,
    pub types: Value,
}

pub trait FieldsHost {
    fn level(&self, ex: &mut Execution, field_use: u8, parent: &str) -> CallResult<Vec<HostField>>;
}

fn refuse_in(owner: &str, what: &str) -> bsl_vm::CallError {
    HostError::not_implemented(owner, what).into()
}

fn catalog_type(name: &str) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(name)
}

fn member(t: TypeIdx, m: MemberId) -> (&'static str, bool) {
    let info = platform_catalog::catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return ("", false);
    };
    match info.properties.get(i) {
        Some(p) => (p.name_en.as_str(), false),
        None => i
            .checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or(("", true), |m| (m.name_en.as_str(), true)),
    }
}

pub(crate) struct HostHolder {
    ty: TypeIdx,
    pub(crate) host: Rc<dyn FieldsHost>,
    roots: RefCell<Vec<(u8, Value)>>,
}

impl HostHolder {
    pub(crate) fn new(host: Rc<dyn FieldsHost>) -> Option<Self> {
        Some(HostHolder {
            ty: catalog_type(COLLECTION)?,
            host,
            roots: RefCell::new(Vec::new()),
        })
    }

    pub(crate) fn root(&self, field_use: u8) -> Option<Value> {
        if let Some((_, v)) = self.roots.borrow().iter().find(|(u, _)| *u == field_use) {
            return Some(v.clone());
        }
        let v = Collection::value(
            self.host.clone(),
            field_use,
            String::new(),
            Value::Undefined,
        )?;
        self.roots.borrow_mut().push((field_use, v.clone()));
        Some(v)
    }
}

impl HostObject for HostHolder {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, _: MemberId) -> CallResult<Value> {
        Err(refuse_in(COLLECTION, "источник доступных полей"))
    }
    fn set(&self, _: &mut Execution, _: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(COLLECTION, "источник доступных полей"))
    }
    fn call(&self, _: &mut Execution, _: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_in(COLLECTION, "источник доступных полей"))
    }
}

struct Collection {
    ty: TypeIdx,
    host: Rc<dyn FieldsHost>,
    field_use: u8,
    parent_path: String,
    parent: Value,
    items: RefCell<Option<Vec<Value>>>,
}

impl Collection {
    fn value(
        host: Rc<dyn FieldsHost>,
        field_use: u8,
        parent_path: String,
        parent: Value,
    ) -> Option<Value> {
        Some(Value::Object(Rc::new(Collection {
            ty: catalog_type(COLLECTION)?,
            host,
            field_use,
            parent_path,
            parent,
            items: RefCell::new(None),
        })))
    }

    fn items(&self, ex: &mut Execution) -> CallResult<Vec<Value>> {
        if let Some(v) = self.items.borrow().clone() {
            return Ok(v);
        }
        let class = field_class(self.field_use);
        let ty = catalog_type(class).ok_or_else(|| refuse_in(class, "тип"))?;
        let out: Vec<Value> = self
            .host
            .level(ex, self.field_use, &self.parent_path)?
            .into_iter()
            .map(|f| {
                Value::Object(Rc::new(Field {
                    ty,
                    field_use: self.field_use,
                    host: self.host.clone(),
                    f,
                    parent: self.parent.clone(),
                    children: RefCell::new(None),
                    me: RefCell::new(None),
                }))
            })
            .collect();
        for v in &out {
            if let Some(o) = v.as_object()
                && let Some(f) = o.as_any().downcast_ref::<Field>()
            {
                *f.me.borrow_mut() = Some(Rc::downgrade(o));
            }
        }
        *self.items.borrow_mut() = Some(out.clone());
        Ok(out)
    }

    fn at(&self, ex: &mut Execution, i: &Value) -> CallResult<Value> {
        let n = arg_i64(ex, Some(&Arg::Val(i.clone())), 1)?;
        let items = self.items(ex)?;
        usize::try_from(n)
            .ok()
            .and_then(|n| items.get(n).cloned())
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }
}

impl HostObject for Collection {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_in(COLLECTION, member(self.ty, m).0))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(COLLECTION, member(self.ty, m).0))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let arg = |ex: &mut Execution, args: &mut [Arg]| -> CallResult<Value> {
            if args.is_empty() {
                return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").raw().into());
            }
            arg_value(ex, args.first())
        };
        match member(self.ty, m).0 {
            "Count" => Ok(Value::from(
                i64::try_from(self.items(ex)?.len()).unwrap_or(i64::MAX),
            )),
            "Get" => {
                let i = arg(ex, args)?;
                self.at(ex, &i)
            }
            "IndexOf" => {
                let v = arg(ex, args)?;
                let Some(o) = v.as_object() else {
                    return Err(type_mismatch(1).into());
                };
                let at = self
                    .items(ex)?
                    .iter()
                    .position(|x| x.as_object().is_some_and(|x| Rc::ptr_eq(x, o)));
                Ok(Value::from(
                    at.map_or(-1, |i| i64::try_from(i).unwrap_or(-1)),
                ))
            }
            "Find" => {
                let v = arg(ex, args)?;
                let key = match &v {
                    Value::String(s) => s.to_string_lossy(),
                    _ => match crate::field::path_of(&v, crate::field::Kind::Field) {
                        Some(p) => p,
                        None => return Err(type_mismatch(1).into()),
                    },
                };
                let key = bsl_prim::fold_name(&key);
                Ok(self
                    .items(ex)?
                    .into_iter()
                    .rev()
                    .find(|x| {
                        x.as_object()
                            .and_then(|o| o.as_any().downcast_ref::<Field>())
                            .is_some_and(|f| {
                                bsl_prim::fold_name(&f.f.int) == key
                                    || bsl_prim::fold_name(&f.f.rus) == key
                            })
                    })
                    .unwrap_or(Value::Undefined))
            }
            other => Err(refuse_in(COLLECTION, other)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.at(ex, key)
    }
    fn iter_len(&self, ex: &mut Execution) -> Option<usize> {
        self.items(ex).ok().map(|v| v.len())
    }
    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.items(ex)?
            .get(i)
            .cloned()
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }
}

struct Field {
    ty: TypeIdx,
    field_use: u8,
    host: Rc<dyn FieldsHost>,
    f: HostField,
    parent: Value,
    children: RefCell<Option<Value>>,
    me: RefCell<Option<std::rc::Weak<dyn HostObject>>>,
}

impl HostObject for Field {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        crate::field::find_type_alias(name)
    }
    fn member_kind(&self, m: MemberId) -> Option<bsl_vm::MemberKind> {
        crate::field::type_alias_kind(m)
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m == crate::field::TYPE_ALIAS {
            return Ok(self.f.types.clone());
        }
        match member(self.ty, m).0 {
            "Field" => Ok(crate::field::new_field(&self.f.rus)),
            "Title" => Ok(Value::from(self.f.title.as_str())),
            "ValueType" => Ok(self.f.types.clone()),
            "Folder" => Ok(Value::Bool(self.f.folder)),
            "Table" => Ok(Value::Bool(self.f.table)),
            "Resource" => Ok(Value::Bool(false)),
            "Parent" => Ok(self.parent.clone()),
            "EditFormat" => Ok(Value::from("")),
            "Items" => {
                if let Some(v) = self.children.borrow().clone() {
                    return Ok(v);
                }
                let me = self
                    .me
                    .borrow()
                    .as_ref()
                    .and_then(std::rc::Weak::upgrade)
                    .map_or(Value::Undefined, Value::Object);
                let v =
                    Collection::value(self.host.clone(), self.field_use, self.f.rus.clone(), me)
                        .ok_or_else(|| refuse_in(field_class(self.field_use), "Элементы"))?;
                *self.children.borrow_mut() = Some(v.clone());
                Ok(v)
            }
            other => Err(refuse_in(field_class(self.field_use), other)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_in(field_class(self.field_use), member(self.ty, m).0))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_in(field_class(self.field_use), member(self.ty, m).0))
    }
}
