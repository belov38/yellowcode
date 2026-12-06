use crate::Application;
use brace::Node;
use bsl_prim::{Str, fold_name};
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    TypeId, TypeIdx, TypeImpl, Value,
};
use md_model::{MdKind, Value as MdValue};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const SETTINGS: &str = "НастройкиНачальнойСтраницы";
const FORMS: &str = "СоставФормНачальнойСтраницы";
const COMMON_FORM: &str = "ОбщаяФорма.";

fn refuse(ty: &str, what: &str) -> HostError {
    HostError::not_implemented(ty, what)
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_ru.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_ru.as_str())
    }
}

#[derive(Clone)]
struct Entry {
    name: String,
    uuid: String,
}

struct Forms {
    ty: TypeIdx,
    left: Value,
    right: Value,
}

impl HostObject for Forms {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member(self.ty, m, false) {
            "ЛеваяКолонка" => Ok(self.left.clone()),
            "ПраваяКолонка" => Ok(self.right.clone()),
            other => Err(refuse(FORMS, other).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(FORMS, member(self.ty, m, false)).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(FORMS, member(self.ty, m, true)).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

fn new_forms(ty: TypeIdx, left: Vec<Value>, right: Vec<Value>) -> Value {
    Value::Object(Rc::new(Forms {
        ty,
        left: bsl_stdlib::new_array(left),
        right: bsl_stdlib::new_array(right),
    }))
}

struct State {
    ab: (i64, i64),
    left: Vec<Entry>,
    right: Vec<Entry>,
}

struct Settings {
    ty: TypeIdx,
    forms: TypeIdx,
    app: Arc<Application>,
    state: RefCell<State>,
}

impl Settings {
    fn column(&self, column: &Value) -> CallResult<Vec<Entry>> {
        let items = bsl_stdlib::array_items(column)
            .ok_or_else(|| refuse(SETTINGS, "УстановитьСоставФорм: колонка не массив"))?;
        let mut out = Vec::new();
        for item in items {
            let Value::String(name) = item else {
                return Err(refuse(SETTINGS, "УстановитьСоставФорм: имя формы не строка").into());
            };
            let name = name.to_string_lossy();
            let Some(form) = name
                .get(..COMMON_FORM.len())
                .filter(|p| fold_name(p) == fold_name(COMMON_FORM))
                .and_then(|_| name.get(COMMON_FORM.len()..))
            else {
                if name.contains('.') {
                    return Err(refuse(SETTINGS, "УстановитьСоставФорм: форма объекта").into());
                }
                continue;
            };
            let config = &self.app.model().config;
            let Some(obj) = config
                .of_kind(MdKind::CommonForm)
                .find(|o| fold_name(&o.name) == fold_name(form))
            else {
                continue;
            };
            let full = format!("CommonForm.{}", obj.name);
            let in_option = config.of_kind(MdKind::FunctionalOption).any(|o| {
                matches!(o.prop("Content"), Some(MdValue::RefList(r))
                    if r.iter().any(|x| x.id == Some(obj.id) || fold_name(&x.name) == fold_name(&full)))
            });
            if in_option {
                return Err(refuse(
                    SETTINGS,
                    "УстановитьСоставФорм: форма из состава функциональной опции",
                )
                .into());
            }
            out.push(Entry {
                name: format!("{COMMON_FORM}{}", obj.name),
                uuid: obj.id.to_string(),
            });
        }
        Ok(out)
    }
}

impl HostObject for Settings {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(SETTINGS, member(self.ty, m, false)).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(SETTINGS, member(self.ty, m, false)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(self.ty, m, true) {
            "ПолучитьСоставФорм" => {
                let s = self.state.borrow();
                let names = |c: &[Entry]| {
                    c.iter()
                        .map(|e| Value::from(e.name.as_str()))
                        .collect::<Vec<_>>()
                };
                Ok(new_forms(self.forms, names(&s.left), names(&s.right)))
            }
            "УстановитьСоставФорм" => {
                let v = bsl_stdlib::bind::arg_value(ex, args.first())?;
                let Some(forms) = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<Forms>())
                else {
                    return Err(refuse(SETTINGS, "УстановитьСоставФорм: не состав форм").into());
                };
                let (l, r) = (forms.left.clone(), forms.right.clone());
                let left = self.column(&l)?;
                let right = self.column(&r)?;
                let ab = if right.is_empty() { (0, 0) } else { (1, 1) };
                *self.state.borrow_mut() = State { ab, left, right };
                Ok(Value::Undefined)
            }
            other => Err(refuse(SETTINGS, other).into()),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

struct Codec;

impl ValueCodec for Codec {
    fn internal_write(
        &self,
        _: &mut Execution,
        v: &ObjRef,
        _: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(s) = v.as_any().downcast_ref::<Settings>() else {
            return Ok(None);
        };
        let s = s.state.borrow();
        let form = |e: &Entry| Node::List(vec![Node::int(0), Node::Atom(e.uuid.clone())]);
        let column = |c: &[Entry]| {
            let mut items = vec![Node::int(c.len() as i64)];
            for (i, e) in c.iter().enumerate() {
                items.push(form(e));
                items.push(Node::int(1));
                items.push(Node::int(i as i64));
            }
            Node::List(items)
        };
        let mut shown: Vec<&Entry> = Vec::new();
        for e in s.left.iter().chain(&s.right) {
            if !shown.iter().any(|x| x.uuid == e.uuid) {
                shown.push(e);
            }
        }
        let mut third = vec![Node::int(shown.len() as i64)];
        third.extend(shown.into_iter().map(form));
        Ok(Some(vec![Node::List(vec![
            Node::int(4),
            Node::int(s.ab.0),
            Node::int(s.ab.1),
            Node::List(vec![Node::int(0)]),
            Node::List(vec![
                Node::int(2),
                column(&s.left),
                column(&s.right),
                Node::List(third),
            ]),
        ])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        _: &[Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(ex.error(refuse(SETTINGS, "чтение внутренней строки")))
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let (Some(settings), Some(forms)) = (catalog().find_type(SETTINGS), catalog().find_type(FORMS))
    else {
        return;
    };
    reg.type_impl(
        forms,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(new_forms(forms, Vec::new(), Vec::new()))
            })),
        },
    );
    let app = app.clone();
    reg.type_impl(
        settings,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(Value::Object(Rc::new(Settings {
                    ty: settings,
                    forms,
                    app: app.clone(),
                    state: RefCell::new(State {
                        ab: (1, 2),
                        left: Vec::new(),
                        right: Vec::new(),
                    }),
                })))
            })),
        },
    );
    bsl_stdlib::register_codec(settings, Arc::new(Codec));
}
