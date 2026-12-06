use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    TypeImpl, Value,
};

use super::queue::settle_later;
use super::values::arg_value;

const TOOLS: &str = "СредстваБуфераОбмена";
const ITEM: &str = "ЭлементБуфераОбмена";
const FORMAT: &str = "СтандартныйФорматДанныхБуфераОбмена";

const METHODS: [(&str, &str); 5] = [
    ("ИспользованиеДоступно", "IsAvailable"),
    ("ПоддерживаетсяФорматДанных", "IsDataFormatSupported"),
    ("ПолучитьДанныеАсинх", "GetDataAsync"),
    ("ПоместитьДанныеАсинх", "PutDataAsync"),
    ("СодержитДанныеАсинх", "ContainsDataAsync"),
];
const PUT_DATA: u32 = 3;

const ITEM_PROPS: [(&str, &str); 2] = [("Данные", "Data"), ("ФорматДанных", "DataFormat")];

thread_local! {
    static PUT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn type_of(name: &str) -> TypeId {
    platform_catalog::catalog()
        .find_type(name)
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn refused(ex: &mut Execution, what: &str) -> bsl_vm::CallError {
    bsl_vm::CallError::Exc(super::stop(
        ex,
        &format!("{TOOLS}.{what}: not implemented on this client"),
        false,
    ))
}

fn position(list: &[(&str, &str)], name: &str) -> Option<MemberId> {
    let n = bsl_prim::fold_name(name);
    list.iter()
        .position(|(ru, en)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
        .and_then(|i| u32::try_from(i).ok())
        .map(MemberId)
}

struct Tools;

impl HostObject for Tools {
    fn type_id(&self) -> TypeId {
        type_of(TOOLS)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        position(&METHODS, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (min, max) = match m.0 {
            0 => (0, 0),
            PUT_DATA => (1, 1),
            _ => (0, 2),
        };
        Some(MemberKind::Method {
            is_function: true,
            min_args: min,
            max_args: Some(max),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m.0 {
            0 => Ok(Value::Bool(true)),
            PUT_DATA => {
                let v = match args.first() {
                    Some(a) => arg_value(ex, a)?,
                    None => Value::Undefined,
                };
                let text = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<Item>())
                    .and_then(|i| {
                        let format = i.format.borrow().clone();
                        let data = i.data.borrow().clone();
                        let text_format = format.type_id() == type_of(FORMAT)
                            && format
                                .as_object()
                                .and_then(|o| {
                                    o.as_any().downcast_ref::<bsl_stdlib::enums::EnumValue>()
                                })
                                .is_some_and(|e| e.name_en() == "Text");
                        match data {
                            Value::String(s) if text_format => Some(s.to_string_lossy()),
                            _ => None,
                        }
                    });
                let Some(text) = text else {
                    return Err(refused(
                        ex,
                        "ПоместитьДанныеАсинх не одного элемента формата Текст со строкой",
                    ));
                };
                PUT.with(|p| p.borrow_mut().push(text));
                let p = ex.new_promise();
                settle_later(ex, p.clone(), Ok(Value::Bool(true)));
                Ok(p)
            }
            i => {
                let name = METHODS.get(i as usize).map_or("", |(ru, _)| ru);
                Err(refused(ex, name))
            }
        }
    }
}

struct Item {
    format: RefCell<Value>,
    data: RefCell<Value>,
}

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        type_of(ITEM)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        position(&ITEM_PROPS, name)
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Ok(match m.0 {
            0 => self.data.borrow().clone(),
            _ => self.format.borrow().clone(),
        })
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match m.0 {
            0 => *self.data.borrow_mut() = v,
            _ => *self.format.borrow_mut() = v,
        }
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::text("Нет метода", "No method").into())
    }
}

pub(super) fn register(reg: &mut Registry) {
    let c = platform_catalog::catalog();
    if let Some(p) = c.find_global_property(TOOLS) {
        let en = p.name_en.clone();
        reg.global_prop(
            TOOLS,
            &en,
            Arc::new(|_ex| Ok(Value::Object(Rc::new(Tools)))),
        );
    }
    if let Some(t) = c.find_type(ITEM) {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|ex, args: &mut [Arg]| {
                    let mut given = [Value::Undefined, Value::Undefined];
                    for (i, slot) in given.iter_mut().enumerate() {
                        if let Some(a) = args.get(i).filter(|a| !matches!(a, Arg::Omitted)) {
                            *slot = arg_value(ex, a)?;
                        }
                    }
                    let [format, data] = given;
                    Ok(Value::Object(Rc::new(Item {
                        format: RefCell::new(format),
                        data: RefCell::new(data),
                    })))
                })),
            },
        );
    }
}
