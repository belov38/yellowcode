use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, TypeId, Value};
use onec_client::gsearch::{FIRST_HANDLER, Found, PlanItem, SERVER_STANDARD};
use platform_catalog::TypeIdx;

use super::values::arg_value;

pub(super) const ON_SEARCH: &str = "ПриГлобальномПоиске";
pub(super) const ON_CHOICE: &str = "ПриВыбореРезультатаГлобальногоПоиска";

const PLAN: &str = "ПланГлобальногоПоиска";
const RESULT: &str = "ЭлементРезультатаГлобальногоПоиска";

fn type_of(name: &str) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(name)
}

fn member(t: &str, m: MemberId) -> Option<(bool, &'static str, &'static str)> {
    let info = platform_catalog::catalog().type_info(type_of(t)?);
    let i = m.0 as usize;
    match info.properties.get(i) {
        Some(p) => Some((false, p.name_ru.as_str(), p.name_en.as_str())),
        None => info
            .methods
            .get(i.checked_sub(info.properties.len())?)
            .map(|x| (true, x.name_ru.as_str(), x.name_en.as_str())),
    }
}

fn refused(ex: &mut Execution, t: &str, m: MemberId) -> bsl_vm::CallError {
    let name = member(t, m).map_or_else(|| m.0.to_string(), |(_, ru, _)| ru.to_string());
    super::refused(ex, t, &name).into()
}

#[derive(Debug, Clone)]
struct Handler {
    procedure: String,
    module: String,
}

pub(super) struct Plan {
    handlers: RefCell<Vec<Handler>>,
}

impl HostObject for Plan {
    fn type_id(&self) -> TypeId {
        type_of(PLAN).map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refused(ex, PLAN, m))
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refused(ex, PLAN, m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if member(PLAN, m).map(|(_, _, en)| en) != Some("Add") {
            return Err(refused(ex, PLAN, m));
        }
        let mut v = Vec::with_capacity(args.len());
        for a in args.iter() {
            v.push(arg_value(ex, a)?);
        }
        let text = |x: Option<&Value>| match x {
            Some(Value::String(s)) => Some(s.to_string_lossy()),
            _ => None,
        };
        let (Some(procedure), Some(module)) = (text(v.first()), text(v.get(1))) else {
            return Err(
                super::refused(ex, PLAN, "Добавить (по значению или по виду поиска)").into(),
            );
        };
        if !matches!(v.get(2), Some(Value::Bool(true))) {
            return Err(super::refused(ex, PLAN, "Добавить (поиск на клиенте)").into());
        }
        if !matches!(v.get(3), Some(Value::Bool(true))) {
            return Err(super::refused(ex, PLAN, "Добавить (поиск не в фоне)").into());
        }
        if !matches!(v.get(5), None | Some(Value::Undefined)) {
            return Err(super::refused(ex, PLAN, "Добавить (ДополнительныеПараметры)").into());
        }
        self.handlers
            .borrow_mut()
            .push(Handler { procedure, module });
        Ok(Value::Undefined)
    }
}

pub(super) fn new_plan() -> Rc<Plan> {
    Rc::new(Plan {
        handlers: RefCell::new(Vec::new()),
    })
}

pub(super) fn plan_items(plan: &Plan) -> Vec<PlanItem> {
    let mut out: Vec<PlanItem> = SERVER_STANDARD
        .iter()
        .map(|(request, kind)| PlanItem::Standard {
            request: *request,
            kind,
        })
        .collect();
    for (k, h) in plan.handlers.borrow().iter().enumerate() {
        out.push(PlanItem::Handler {
            request: FIRST_HANDLER + u32::try_from(k).unwrap_or(u32::MAX - FIRST_HANDLER),
            module: h.module.clone(),
            method: h.procedure.clone(),
            background: true,
        });
    }
    out
}

pub(super) fn chosen(found: &[Found]) -> Result<&Found, &'static str> {
    let mut shown = found.iter().filter(|f| f.presentation.is_some());
    let first = shown
        .next()
        .ok_or("a global search without a result shown")?;
    if shown.any(|f| f.request != first.request) {
        return Err("the results of several items of the plan of a global search");
    }
    Ok(first)
}

pub(super) struct ResultItem {
    value: Value,
}

impl HostObject for ResultItem {
    fn type_id(&self) -> TypeId {
        type_of(RESULT).map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member(RESULT, m) {
            Some((false, _, "Value")) => Ok(self.value.clone()),
            _ => Err(refused(ex, RESULT, m)),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refused(ex, RESULT, m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refused(ex, RESULT, m))
    }
}

pub(super) fn result_item(value: Value) -> Value {
    Value::Object(Rc::new(ResultItem { value }))
}
