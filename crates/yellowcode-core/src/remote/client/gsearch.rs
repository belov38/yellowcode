use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use std::sync::Arc;

use bsl_vm::ObjRef;
use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, Registry, TypeId, TypeImpl, Value};
use onec_client::gsearch::{Found, PlanItem};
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

const KINDS: [(&str, u8); 12] = [
    ("UserWorkFavorites", 0),
    ("UserWorkHistory", 1),
    ("FunctionMenu", 2),
    ("CollaborationSystemConversations", 3),
    ("CollaborationSystemMessages", 4),
    ("Data", 5),
    ("Help", 6),
    ("Expression", 7),
    ("URL", 8),
    ("AllFunctions", 9),
    ("FunctionsForTechnicalSpecialist", 9),
    ("GlobalStandardCommands", 10),
];

const KIND_TYPE: &str = "StandardGlobalSearchType";
const ITEM: &str = "ЭлементПланаГлобальногоПоиска";

fn kind_of(v: &Value) -> Option<u8> {
    let (t, name) = bsl_stdlib::api::system_enum_names(v)?;
    (t == KIND_TYPE)
        .then(|| KINDS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k))
        .flatten()
}

#[derive(Clone)]
enum Search {
    Standard(u8),
    Handler {
        procedure: String,
        module: String,
        at_server: bool,
        background: bool,
        params: Value,
    },
}

pub(super) struct PlanItemObject {
    search: Search,
    order: i64,
}

impl HostObject for PlanItemObject {
    fn type_id(&self) -> TypeId {
        type_of(ITEM).map_or(TypeId::UNDEFINED, TypeId::of_catalog)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let handler = match &self.search {
            Search::Handler {
                procedure,
                module,
                at_server,
                background,
                params,
            } => Some((procedure, module, *at_server, *background, params)),
            Search::Standard(_) => None,
        };
        Ok(match (member(ITEM, m).map(|(_, _, en)| en), handler) {
            (Some("Order"), _) => Value::from(self.order),
            (Some("ProcedureName"), Some((p, ..))) => Value::from(p.as_str()),
            (Some("Module"), Some((_, m, ..))) => Value::from(m.as_str()),
            (Some("AtServer"), Some((_, _, a, ..))) => Value::Bool(a),
            (Some("Background"), Some((_, _, _, b, _))) => Value::Bool(b),
            (Some("AdditionalParameters"), Some((.., p))) => p.clone(),
            _ => return Err(refused(ex, ITEM, m)),
        })
    }
    fn set(&self, ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refused(ex, ITEM, m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refused(ex, ITEM, m))
    }
}

pub(super) struct Plan {
    items: RefCell<Vec<ObjRef>>,
}

fn item(o: &ObjRef) -> Option<&PlanItemObject> {
    o.as_any().downcast_ref::<PlanItemObject>()
}

fn item_of(v: &Value) -> Option<ObjRef> {
    match v {
        Value::Object(o) if o.as_any().is::<PlanItemObject>() => Some(Rc::clone(o)),
        _ => None,
    }
}

fn new_item(search: Search, order: i64) -> ObjRef {
    Rc::new(PlanItemObject { search, order })
}

fn mismatch(n: usize) -> bsl_vm::CallError {
    bsl_stdlib::bind::type_mismatch(n).into()
}

fn order_of(v: Option<&Value>, n: usize) -> CallResult<i64> {
    match v {
        None | Some(Value::Undefined) => Ok(0),
        Some(Value::Number(x)) => Ok(x.trunc_to_i64_saturating()),
        Some(_) => Err(mismatch(n)),
    }
}

fn flag_of(v: Option<&Value>, n: usize, optional: bool) -> CallResult<bool> {
    match v {
        Some(Value::Bool(b)) => Ok(*b),
        None | Some(Value::Undefined) if optional => Ok(false),
        _ => Err(mismatch(n)),
    }
}

fn text_of(v: Option<&Value>, n: usize) -> CallResult<String> {
    match v {
        Some(Value::String(s)) => Ok(s.to_string_lossy()),
        _ => Err(mismatch(n)),
    }
}

fn item_of_params(v: &[Value], first: usize) -> CallResult<ObjRef> {
    let at = |i: usize| v.get(i);
    let n = |i: usize| first + i + 1;
    if let Some(item) = at(0).and_then(item_of) {
        if v.get(1..)
            .unwrap_or_default()
            .iter()
            .any(|x| !matches!(x, Value::Undefined))
        {
            return Err(too_many());
        }
        return Ok(item);
    }
    if let Some(kind) = at(0).and_then(kind_of) {
        if v.get(2..)
            .unwrap_or_default()
            .iter()
            .any(|x| !matches!(x, Value::Undefined))
        {
            return Err(too_many());
        }
        return Ok(new_item(Search::Standard(kind), order_of(at(1), n(1))?));
    }
    let procedure = text_of(at(0), n(0))?;
    let module = text_of(at(1), n(1))?;
    let at_server = flag_of(at(2), n(2), false)?;
    let background = flag_of(at(3), n(3), true)?;
    let order = order_of(at(4), n(4))?;
    if v.get(6..)
        .unwrap_or_default()
        .iter()
        .any(|x| !matches!(x, Value::Undefined))
    {
        return Err(too_many());
    }
    Ok(new_item(
        Search::Handler {
            procedure,
            module,
            at_server,
            background,
            params: at(5).cloned().unwrap_or(Value::Undefined),
        },
        order,
    ))
}

fn too_many() -> bsl_vm::CallError {
    bsl_vm::HostError::text(
        "Слишком много фактических параметров",
        "Too many actual parameters",
    )
    .into()
}

fn index_of(v: Option<&Value>, len: usize) -> CallResult<Option<usize>> {
    match v {
        Some(Value::Number(x)) => Ok(x
            .to_i64()
            .and_then(|i| usize::try_from(i).ok())
            .filter(|i| *i < len)),
        _ => Err(mismatch(1)),
    }
}

fn value_mismatch_1() -> bsl_vm::CallError {
    bsl_vm::HostError::text(
        "Недопустимое значение параметра (параметр номер '1')",
        "Invalid parameter value (parameter number '1')",
    )
    .into()
}

fn same_item(a: &ObjRef, b: &ObjRef) -> bool {
    let (Some(a), Some(b)) = (item(a), item(b)) else {
        return false;
    };
    if a.order != b.order {
        return false;
    }
    match (&a.search, &b.search) {
        (Search::Standard(x), Search::Standard(y)) => x == y,
        (
            Search::Handler {
                procedure: p1,
                module: m1,
                at_server: a1,
                background: b1,
                params: x1,
            },
            Search::Handler {
                procedure: p2,
                module: m2,
                at_server: a2,
                background: b2,
                params: x2,
            },
        ) => {
            p1 == p2
                && m1 == m2
                && a1 == a2
                && b1 == b2
                && match (x1, x2) {
                    (Value::Undefined, Value::Undefined) => true,
                    (Value::Object(x), Value::Object(y)) => Rc::ptr_eq(x, y),
                    _ => false,
                }
        }
        _ => false,
    }
}

fn is_procedure(o: &ObjRef, procedure: &str, module: &str) -> bool {
    matches!(item(o).map(|i| &i.search), Some(Search::Handler { procedure: p, module: m, .. }) if p == procedure && m == module)
}

fn is_kind(o: &ObjRef, kind: u8) -> bool {
    matches!(item(o).map(|i| &i.search), Some(Search::Standard(k)) if *k == kind)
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
        let Some((true, _, en)) = member(PLAN, m) else {
            return Err(refused(ex, PLAN, m));
        };
        let mut v = Vec::with_capacity(args.len());
        for a in args.iter() {
            v.push(arg_value(ex, a)?);
        }
        let len = self.items.borrow().len();
        let item_value = |i: &ObjRef| Value::Object(Rc::clone(i));
        match en {
            "Add" => {
                let item = item_of_params(&v, 0)?;
                self.items.borrow_mut().push(item);
            }
            "Insert" => {
                let at = match v.first() {
                    Some(Value::Number(x)) => x.to_i64().and_then(|i| usize::try_from(i).ok()),
                    _ => return Err(mismatch(1)),
                };
                let Some(at) = at.filter(|i| *i <= len) else {
                    return Err(
                        super::refused(ex, PLAN, "Вставить (an index outside the plan)").into(),
                    );
                };
                let item = item_of_params(v.get(1..).unwrap_or_default(), 1)?;
                self.items.borrow_mut().insert(at, item);
            }
            "Count" => return Ok(Value::from(i64::try_from(len).unwrap_or(i64::MAX))),
            "Clear" => self.items.borrow_mut().clear(),
            "Get" => {
                let i = index_of(v.first(), len)?.ok_or_else(value_mismatch_1)?;
                let items = self.items.borrow();
                return items.get(i).map(item_value).ok_or_else(value_mismatch_1);
            }
            "IndexOf" => {
                let x = v.first().and_then(item_of).ok_or_else(|| mismatch(1))?;
                let at = self.items.borrow().iter().position(|i| same_item(i, &x));
                return Ok(Value::from(
                    at.map_or(-1, |i| i64::try_from(i).unwrap_or(i64::MAX)),
                ));
            }
            "Find" => {
                let found = if let Some(kind) = v.first().and_then(kind_of) {
                    self.items
                        .borrow()
                        .iter()
                        .find(|i| is_kind(i, kind))
                        .cloned()
                } else {
                    let procedure = text_of(v.first(), 1)?;
                    let module = text_of(v.get(1), 2)?;
                    self.items
                        .borrow()
                        .iter()
                        .find(|i| is_procedure(i, &procedure, &module))
                        .cloned()
                };
                return Ok(found.as_ref().map_or(Value::Undefined, item_value));
            }
            "Delete" => {
                let first = v.first();
                if let Some(kind) = first.and_then(kind_of) {
                    self.items.borrow_mut().retain(|i| !is_kind(i, kind));
                } else if let Some(x) = first.and_then(item_of) {
                    self.items.borrow_mut().retain(|i| !same_item(i, &x));
                } else if let Some(Value::String(_)) = first {
                    let procedure = text_of(first, 1)?;
                    let module = text_of(v.get(1), 2)?;
                    self.items
                        .borrow_mut()
                        .retain(|i| !is_procedure(i, &procedure, &module));
                } else {
                    let i = index_of(first, len)?.ok_or_else(value_mismatch_1)?;
                    self.items.borrow_mut().remove(i);
                }
            }
            _ => return Err(refused(ex, PLAN, m)),
        }
        Ok(Value::Undefined)
    }
}

pub(super) fn new_plan() -> Rc<Plan> {
    Rc::new(Plan {
        items: RefCell::new(Vec::new()),
    })
}

pub(super) fn default_plan() -> Rc<Plan> {
    let plan = new_plan();
    for (kind, order) in [
        (7, 10),
        (8, 10),
        (0, 20),
        (1, 30),
        (10, 40),
        (9, 50),
        (2, 60),
        (3, 70),
        (4, 80),
        (5, 90),
        (6, 100),
    ] {
        plan.items
            .borrow_mut()
            .push(new_item(Search::Standard(kind), order));
    }
    plan
}

pub(super) fn copy_plan(plan: &Plan) -> Rc<Plan> {
    Rc::new(Plan {
        items: RefCell::new(plan.items.borrow().clone()),
    })
}

pub(super) fn plan_of(v: &Value) -> Option<&Plan> {
    match v {
        Value::Object(o) => o.as_any().downcast_ref::<Plan>(),
        _ => None,
    }
}

pub(super) fn plan_items(plan: &Plan, text: &str) -> Result<Vec<PlanItem>, &'static str> {
    let long = text.chars().count() > 1;
    let mut out = Vec::new();
    let mut request: u32 = 0;
    for o in plan.items.borrow().iter() {
        let Some(it) = item(o) else { continue };
        match &it.search {
            Search::Standard(9) => continue,
            Search::Standard(4..=6) if !long => continue,
            Search::Standard(kind) => {
                request += 1;
                let wire = match kind {
                    2 => "FunctionsMenu",
                    5 => "Data",
                    6 => "Help",
                    _ => continue,
                };
                out.push(PlanItem::Standard {
                    request,
                    kind: wire,
                });
            }
            Search::Handler {
                procedure,
                module,
                at_server,
                background,
                params,
            } => {
                request += 1;
                if !at_server {
                    return Err("a handler of the plan on the client");
                }
                if !background {
                    return Err("a handler of the plan not in the background");
                }
                if !matches!(params, Value::Undefined) {
                    return Err("a handler of the plan with ДополнительныеПараметры");
                }
                out.push(PlanItem::Handler {
                    request,
                    module: module.clone(),
                    method: procedure.clone(),
                    background: true,
                });
            }
        }
    }
    Ok(out)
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

const MANAGER_METHODS: [(&str, &str); 3] = [
    ("УстановитьПлан", "SetPlan"),
    ("ПолучитьПлан", "GetPlan"),
    ("УстановитьОписание", "SetDescription"),
];

const MANAGER: &str = "ГлобальныйПоиск";

struct Manager {
    ty: TypeId,
}

pub(super) fn kept_plan_copy(ex: &mut Execution) -> Rc<Plan> {
    let kept = super::host_data(ex).and_then(|d| d.global_search_plan.clone());
    kept.as_ref()
        .and_then(plan_of)
        .map_or_else(default_plan, copy_plan)
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = bsl_prim::fold_name(name);
        MANAGER_METHODS
            .iter()
            .position(|(ru, en)| bsl_prim::fold_name(ru) == n || bsl_prim::fold_name(en) == n)
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match self.find_member(name) {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!("{MANAGER}.{name}: not implemented on this client"),
                false,
            )),
        }
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Err(bsl_vm::HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(bsl_vm::HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = usize::try_from(m.0)
            .ok()
            .and_then(|i| MANAGER_METHODS.get(i))
            .map_or("", |(_, en)| *en);
        match en {
            "SetPlan" => {
                let v = match args.first() {
                    Some(a) => arg_value(ex, a)?,
                    None => Value::Undefined,
                };
                let kept = match &v {
                    Value::Undefined => None,
                    Value::Object(o) if o.as_any().is::<Plan>() => Some(v.clone()),
                    _ => return Err(mismatch(1)),
                };
                if let Some(d) = super::host_data(ex) {
                    d.global_search_plan = kept;
                }
                Ok(Value::Undefined)
            }
            "GetPlan" => Ok(Value::Object(kept_plan_copy(ex))),
            _ => Ok(Value::Undefined),
        }
    }
}

pub(super) fn register(reg: &mut Registry) {
    if let Some(p) = platform_catalog::catalog().find_global_property(MANAGER) {
        let en = p.name_en.clone();
        reg.global_prop(
            MANAGER,
            &en,
            Arc::new(|ex| {
                let ty = super::host_data(ex).map_or(TypeId::UNDEFINED, |d| d.types.app);
                Ok(Value::Object(Rc::new(Manager { ty })))
            }),
        );
    }
    if let Some(t) = type_of(PLAN) {
        reg.type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|_, args: &mut [Arg]| {
                    if args.iter().any(|a| !matches!(a, Arg::Omitted)) {
                        return Err(too_many());
                    }
                    Ok(Value::Object(new_plan()))
                })),
            },
        );
    }
}
