use crate::Application;
use crate::iface_layout::{self, Diff, Layout, Panel};
use crate::meta::{arg_value, member_name};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, Registry, TypeId, TypeIdx,
    TypeImpl, Value,
};
use platform_catalog::catalog;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

fn not_implemented(ty: TypeIdx, what: &str) -> HostError {
    HostError::not_implemented(&catalog().type_info(ty).name_ru, what)
}

fn refuse_member(ty: TypeIdx, m: MemberId) -> HostError {
    match member_name(catalog(), ty, m) {
        Some((_, ru, _)) => not_implemented(ty, ru),
        None => not_implemented(ty, &m.0.to_string()),
    }
}

const BAD_PANEL_NAME: (&str, &str) = ("Недопустимое имя панели", "Invalid panel name");
const BAD_ELEMENT_TYPE: (&str, &str) = ("Недопустимый тип объекта", "Invalid object type");
const HAS_OWNER: (&str, &str) = (
    "Элемент уже включен в другую группу",
    "The item belongs to another group",
);
const NO_SUBGROUPS: (&str, &str) = (
    "Данная группа не может содержать подгрупп",
    "This group cannot contain subgroups",
);

fn error((ru, en): (&str, &str)) -> HostError {
    HostError::text(ru, en)
}

fn bad_index() -> HostError {
    HostError::key("core85:IDS_INDEX_OFFBOUND")
}

struct PanelItem {
    ty: TypeIdx,
    name: String,
    uuid: &'static str,
    owned: Cell<bool>,
}

struct PanelGroup {
    ty: TypeIdx,
    entries: RefCell<Vec<Value>>,
    subgroups: bool,
    owned: Cell<bool>,
}

struct Content {
    ty: TypeIdx,
    sides: [Value; 4],
}

const SIDES: [(&str, usize); 4] = [("Left", 1), ("Top", 0), ("Right", 2), ("Bottom", 3)];

struct InterfaceSettings {
    ty: TypeIdx,
    base: Layout,
    diff: RefCell<Diff>,
}

macro_rules! host_basics {
    () => {
        fn type_id(&self) -> TypeId {
            TypeId::of_catalog(self.ty)
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    };
}

fn as_item(v: &Value) -> Option<&PanelItem> {
    v.as_object()?.as_any().downcast_ref::<PanelItem>()
}

fn as_group(v: &Value) -> Option<&PanelGroup> {
    v.as_object()?.as_any().downcast_ref::<PanelGroup>()
}

fn as_content(v: &Value) -> Option<&Content> {
    v.as_object()?.as_any().downcast_ref::<Content>()
}

fn owner_flag(v: &Value) -> Option<&Cell<bool>> {
    as_item(v)
        .map(|i| &i.owned)
        .or_else(|| as_group(v).map(|g| &g.owned))
}

fn index(ex: &mut Execution, args: &mut [Arg], i: usize) -> CallResult<usize> {
    match arg_value(ex, args, i)? {
        Value::Number(n) if n.is_integer() => n
            .to_i64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| bad_index().into()),
        _ => Err(bad_index().into()),
    }
}

impl HostObject for PanelItem {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, "Name")) => Ok(Value::from(self.name.as_str())),
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((false, ru, "Name")) => Err(crate::objtab::not_writable(ru).into()),
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }
}

impl PanelGroup {
    fn insert(&self, v: Value, at: usize) -> CallResult<()> {
        if at > self.entries.borrow().len() {
            return Err(bad_index().into());
        }
        let Some(flag) = owner_flag(&v) else {
            return Err(error(BAD_ELEMENT_TYPE).into());
        };
        if flag.get() {
            return Err(error(HAS_OWNER).into());
        }
        if !self.subgroups && as_group(&v).is_some() {
            return Err(error(NO_SUBGROUPS).into());
        }
        flag.set(true);
        self.entries.borrow_mut().insert(at, v);
        Ok(())
    }
}

impl HostObject for PanelGroup {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_member(self.ty, m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(refuse_member(self.ty, m).into());
        };
        let count = self.entries.borrow().len();
        match (en, args.len()) {
            ("Count", 0) => Ok(Value::from(count as i64)),
            ("Add", 1) => {
                let v = arg_value(ex, args, 0)?;
                ex.charge(1)?;
                self.insert(v, count)?;
                Ok(Value::from(self.entries.borrow().len() as i64))
            }
            ("Insert", 2) => {
                let at = index(ex, args, 0)?;
                let v = arg_value(ex, args, 1)?;
                ex.charge(1)?;
                self.insert(v, at)?;
                Ok(Value::Undefined)
            }
            ("Get", 1) => {
                let at = index(ex, args, 0)?;
                self.entries
                    .borrow()
                    .get(at)
                    .cloned()
                    .ok_or_else(|| bad_index().into())
            }
            ("IndexOf", 1) => {
                let v = arg_value(ex, args, 0)?;
                let found = v.as_object().and_then(|o| {
                    self.entries
                        .borrow()
                        .iter()
                        .position(|e| e.as_object().is_some_and(|x| Rc::ptr_eq(x, o)))
                });
                Ok(Value::from(found.map_or(-1, |i| i as i64)))
            }
            ("Delete", 1) => {
                let at = index(ex, args, 0)?;
                if at < count {
                    let v = self.entries.borrow_mut().remove(at);
                    if let Some(flag) = owner_flag(&v) {
                        flag.set(false);
                    }
                }
                Ok(Value::Undefined)
            }
            ("Clear", 0) => {
                let drained: Vec<Value> = self.entries.borrow_mut().drain(..).collect();
                for v in &drained {
                    if let Some(flag) = owner_flag(v) {
                        flag.set(false);
                    }
                }
                Ok(Value::Undefined)
            }
            ("Move", 2) => {
                let at = index(ex, args, 0)?;
                let offset = match arg_value(ex, args, 1)? {
                    Value::Number(n) if n.is_integer() => n.to_i64(),
                    _ => None,
                }
                .ok_or_else(|| HostError::key("core85:IDS_COLLECTION_BADOFFSET"))?;
                let to = i64::try_from(at)
                    .ok()
                    .and_then(|a| a.checked_add(offset))
                    .and_then(|t| usize::try_from(t).ok())
                    .filter(|t| *t < count && at < count)
                    .ok_or_else(bad_index)?;
                let mut entries = self.entries.borrow_mut();
                let v = entries.remove(at);
                entries.insert(to, v);
                Ok(Value::Undefined)
            }
            _ => Err(not_implemented(self.ty, ru).into()),
        }
    }
}

impl HostObject for Content {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member_name(catalog(), self.ty, m) {
            Some((false, _, en)) => match SIDES.iter().position(|(s, _)| *s == en) {
                Some(i) => self
                    .sides
                    .get(i)
                    .cloned()
                    .ok_or_else(|| refuse_member(self.ty, m).into()),
                None => Err(refuse_member(self.ty, m).into()),
            },
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        match member_name(catalog(), self.ty, m) {
            Some((false, ru, en)) if SIDES.iter().any(|(s, _)| *s == en) => {
                Err(crate::objtab::not_writable(ru).into())
            }
            _ => Err(refuse_member(self.ty, m).into()),
        }
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }
}

impl InterfaceSettings {
    fn target_of(&self, content: &Content) -> CallResult<Layout> {
        let mut t = self.base.clone();
        for s in [0, 1, 3] {
            if let Some(side) = t.get_mut(s) {
                side.clear();
            }
        }
        let mut seen: Vec<&'static str> = Vec::new();
        let mut panel = |item: &PanelItem| -> CallResult<Option<Panel>> {
            if seen.contains(&item.uuid) {
                return Err(error(HAS_OWNER).into());
            }
            seen.push(item.uuid);
            Ok(Some(Panel::placed(item.uuid)))
        };
        for (side, (_, slot)) in content.sides.iter().zip(SIDES) {
            let Some(side) = as_group(side) else { continue };
            for entry in side.entries.borrow().iter() {
                let record = if let Some(item) = as_item(entry) {
                    vec![panel(item)?]
                } else if let Some(g) = as_group(entry) {
                    let mut r = Vec::new();
                    for e in g.entries.borrow().iter() {
                        if let Some(item) = as_item(e) {
                            r.push(panel(item)?);
                        }
                    }
                    r
                } else {
                    continue;
                };
                if let Some(side) = t.get_mut(slot).filter(|_| !record.is_empty()) {
                    side.push(record);
                }
            }
        }
        Ok(t)
    }
}

impl HostObject for InterfaceSettings {
    host_basics!();

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse_member(self.ty, m).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse_member(self.ty, m).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(refuse_member(self.ty, m).into());
        };
        match (en, args.len()) {
            ("SetContent", 1) => {
                let v = arg_value(ex, args, 0)?;
                let Some(content) = as_content(&v) else {
                    return Err(not_implemented(self.ty, &format!("{ru}: не состав")).into());
                };
                ex.charge(1)?;
                let target = self.target_of(content)?;
                *self.diff.borrow_mut() = iface_layout::difference(&self.base, &target);
                Ok(Value::Undefined)
            }
            ("GetContent", 0) => {
                let layout = iface_layout::apply(&self.base, &self.diff.borrow());
                content_of(&layout).ok_or_else(|| not_implemented(self.ty, ru).into())
            }
            _ => Err(not_implemented(self.ty, ru).into()),
        }
    }
}

fn new_item(name: &str, uuid: &'static str) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceContentSettingsItem")?;
    Some(Value::Object(Rc::new(PanelItem {
        ty,
        name: name.to_owned(),
        uuid,
        owned: Cell::new(false),
    })))
}

fn new_group(entries: Vec<Value>, subgroups: bool) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceContentSettingsGroup")?;
    for e in &entries {
        if let Some(flag) = owner_flag(e) {
            flag.set(true);
        }
    }
    Some(Value::Object(Rc::new(PanelGroup {
        ty,
        entries: RefCell::new(entries),
        subgroups,
        owned: Cell::new(false),
    })))
}

fn new_content(mut side: impl FnMut(usize) -> Vec<Value>) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceContentSettings")?;
    let sides = [
        new_group(side(0), true)?,
        new_group(side(1), true)?,
        new_group(side(2), true)?,
        new_group(side(3), true)?,
    ];
    Some(Value::Object(Rc::new(Content { ty, sides })))
}

fn content_of(layout: &Layout) -> Option<Value> {
    new_content(|i| {
        let slot = SIDES.get(i).map_or(0, |s| s.1);
        layout
            .get(slot)
            .into_iter()
            .flatten()
            .filter_map(|record| {
                let items: Vec<Value> = record
                    .iter()
                    .flatten()
                    .filter_map(|p| {
                        let std = iface_layout::panel_by_uuid(&p.uuid)?;
                        new_item(std.ru, std.uuid)
                    })
                    .collect();
                match items.len() {
                    0 => None,
                    1 => items.into_iter().next(),
                    _ => new_group(items, false),
                }
            })
            .collect()
    })
}

fn new_interface_settings(base: Layout, diff: Diff) -> Option<Value> {
    let ty = catalog().find_type("ClientApplicationInterfaceSettings")?;
    Some(Value::Object(Rc::new(InterfaceSettings {
        ty,
        base,
        diff: RefCell::new(diff),
    })))
}

fn no_parameters(ty: TypeIdx, args: &[Arg]) -> CallResult<()> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(not_implemented(ty, "Новый: параметры").into())
    }
}

fn base_of(app: &Application) -> Result<Layout, String> {
    let cfg = &app.model().config;
    iface_layout::base_layout(cfg.parts.client_interface.as_ref().map(|p| &p.node))
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceSettings") {
        let app = app.clone();
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    let base = base_of(&app).map_err(|e| not_implemented(ty, &e))?;
                    new_interface_settings(base, Diff::default())
                        .ok_or_else(|| not_implemented(ty, "Новый").into())
                })),
            },
        );
        bsl_stdlib::register_codec(ty, Arc::new(InterfaceCodec));
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceContentSettings") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    new_content(|_| Vec::new()).ok_or_else(|| not_implemented(ty, "Новый").into())
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceContentSettingsGroup") {
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |_, args| {
                    no_parameters(ty, args)?;
                    new_group(Vec::new(), false).ok_or_else(|| not_implemented(ty, "Новый").into())
                })),
            },
        );
    }
    if let Some(ty) = catalog().find_type("ClientApplicationInterfaceContentSettingsItem") {
        let app = app.clone();
        reg.type_impl(
            ty,
            TypeImpl {
                ctor: Some(Arc::new(move |ex, args| {
                    let name = match (args.len(), arg_value(ex, args, 0)?) {
                        (1, Value::String(s)) => s.to_string_lossy(),
                        _ => return Err(not_implemented(ty, "Новый: параметры").into()),
                    };
                    match iface_layout::panel_by_name(&name) {
                        Some(p) => new_item(&name, p.uuid)
                            .ok_or_else(|| not_implemented(ty, "Новый").into()),
                        None if app.modules().compat()
                            < bsl_prim::CompatMode::Version(8, 3, 15) =>
                        {
                            Err(not_implemented(ty, &format!("Новый: имя панели {name}")).into())
                        }
                        None => Err(error(BAD_PANEL_NAME).into()),
                    }
                })),
            },
        );
    }
}

struct InterfaceCodec;

impl bsl_stdlib::ValueCodec for InterfaceCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &bsl_vm::ObjRef,
        w: &mut bsl_stdlib::InternalWriter,
    ) -> Result<Option<Vec<brace::Node>>, bsl_vm::Exception> {
        let Some(s) = v.as_any().downcast_ref::<InterfaceSettings>() else {
            return Err(ex.error(HostError::not_implemented(
                "НастройкиИнтерфейсаКлиентскогоПриложения",
                "ЗначениеВСтрокуВнутр",
            )));
        };
        let node = iface_layout::diff_node(&s.diff.borrow());
        w.account(ex, 64)?;
        Ok(Some(vec![node]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[brace::Node],
        r: &mut bsl_stdlib::InternalReader,
    ) -> Result<Value, bsl_vm::Exception> {
        let Some(diff) = items
            .first()
            .and_then(|n| iface_layout::diff_of_node(n).ok())
        else {
            return Err(r.format_error(ex));
        };
        let v = ex.construct_by_name("НастройкиИнтерфейсаКлиентскогоПриложения", &mut [])?;
        let Some(s) = v
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<InterfaceSettings>())
        else {
            return Err(r.format_error(ex));
        };
        *s.diff.borrow_mut() = diff;
        Ok(v)
    }
}
