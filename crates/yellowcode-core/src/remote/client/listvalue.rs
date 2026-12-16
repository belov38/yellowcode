use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    Registry, TypeId, Value as VmValue,
};

use super::values::arg_value;

const FILTER: MemberId = MemberId(0);

pub(super) fn register(reg: &mut Registry) {
    if let Some(t) = platform_catalog::catalog().find_type("ПолеКомпоновкиДанных")
    {
        reg.type_impl(
            t,
            bsl_vm::TypeImpl {
                ctor: Some(Arc::new(|ex, args: &mut [Arg]| {
                    let name = match args {
                        [] => String::new(),
                        [a] => match arg_value(ex, a)? {
                            VmValue::String(s) => s.to_string_lossy(),
                            VmValue::Undefined => String::new(),
                            _ => {
                                return Err(HostError::text(
                                    "Неверный тип параметра конструктора ПолеКомпоновкиДанных",
                                    "Invalid argument type for DataCompositionField constructor",
                                )
                                .into());
                            }
                        },
                        _ => {
                            return Err(HostError::text(
                                "Слишком много параметров конструктора ПолеКомпоновкиДанных",
                                "Too many arguments for DataCompositionField constructor",
                            )
                            .into());
                        }
                    };
                    Ok(VmValue::Object(Rc::new(Field { name })))
                })),
            },
        );
    }
}

pub(super) fn is_dynamic_list(raw: &str) -> bool {
    raw.contains("<dl:SettingsComposer")
}

#[derive(Debug, Clone)]
enum RightValue {
    Undefined,
    Ref { ty: String, id: String },
    Vm(VmValue),
}

#[derive(Debug, Clone)]
struct FilterItemData {
    iid: u32,
    use_item: bool,
    left: Option<String>,
    comparison: String,
    right: RightValue,
    view_mode: Option<String>,
    presentation: String,
    user_setting_id: String,
}

impl FilterItemData {
    fn new(iid: u32) -> Self {
        Self {
            iid,
            use_item: true,
            left: None,
            comparison: "Equal".to_string(),
            right: RightValue::Undefined,
            view_mode: None,
            presentation: String::new(),
            user_setting_id: String::new(),
        }
    }
}

struct FilterState {
    items: Vec<Rc<RefCell<FilterItemData>>>,
    next_iid: u32,
    changed: bool,
    changes_version: u32,
}

impl FilterState {
    fn from_items(items: Vec<FilterItemData>, changes_version: u32) -> Self {
        let next_iid = items.iter().map(|i| i.iid).max().unwrap_or(0) + 1;
        Self {
            items: items
                .into_iter()
                .map(|i| Rc::new(RefCell::new(i)))
                .collect(),
            next_iid,
            changed: false,
            changes_version,
        }
    }
    fn bump(&mut self) {
        self.changed = true;
        self.changes_version = self.changes_version.saturating_add(2);
    }

    fn to_settings_xml(&self, ref_types: &[(String, TypeId)]) -> Result<String, String> {
        let mut out = String::new();
        out.push_str("<dcsset:fixedSettings><dcsset:filter>");
        for item_rc in &self.items {
            let d = item_rc.borrow();
            out.push_str(&format!(
                "<dcsset:item xsi:type=\"dcsset:FilterItemComparison\" iID=\"{}\">",
                d.iid
            ));
            if !d.use_item {
                out.push_str("<dcsset:use>false</dcsset:use>");
            }
            if let Some(left) = &d.left {
                out.push_str("<dcsset:left xsi:type=\"dcscor:Field\">");
                xml_escape(left, &mut out);
                out.push_str("</dcsset:left>");
            }
            out.push_str("<dcsset:comparisonType>");
            xml_escape(&d.comparison, &mut out);
            out.push_str("</dcsset:comparisonType>");
            match &d.right {
                RightValue::Undefined => {}
                RightValue::Ref { ty, id } => {
                    out.push_str("<dcsset:right xsi:type=\"cfg:");
                    xml_escape(ty, &mut out);
                    out.push_str("\">");
                    xml_escape(id, &mut out);
                    out.push_str("</dcsset:right>");
                }
                RightValue::Vm(v) => match v {
                    VmValue::Undefined | VmValue::Null => {}
                    VmValue::Bool(b) => {
                        out.push_str("<dcsset:right xsi:type=\"xs:boolean\">");
                        out.push_str(if *b { "true" } else { "false" });
                        out.push_str("</dcsset:right>");
                    }
                    VmValue::String(s) => {
                        out.push_str("<dcsset:right xsi:type=\"xs:string\">");
                        xml_escape(&s.to_string_lossy(), &mut out);
                        out.push_str("</dcsset:right>");
                    }
                    VmValue::Number(n) => {
                        out.push_str("<dcsset:right xsi:type=\"xs:decimal\">");
                        out.push_str(&n.to_string());
                        out.push_str("</dcsset:right>");
                    }
                    VmValue::Date(dt) => {
                        let p = dt.parts();
                        out.push_str(&format!(
                            "<dcsset:right xsi:type=\"xs:dateTime\">{:04}-{:02}-{:02}T{:02}:{:02}:{:02}</dcsset:right>",
                            p.year, p.month, p.day, p.hour, p.minute, p.second
                        ));
                    }
                    VmValue::Type(tid) => {
                        let Some((en, _)) = ref_types.iter().find(|(_, id)| *id == *tid) else {
                            return Err(format!(
                                "listvalue: unmapped TypeId {tid:?} in filter right value"
                            ));
                        };
                        out.push_str("<dcsset:right xsi:type=\"v8:Type\">{http://v8.1c.ru/8.1/data/enterprise/current-config}");
                        xml_escape(en, &mut out);
                        out.push_str("</dcsset:right>");
                    }
                    other => {
                        if let VmValue::Object(o) = other
                            && let Some(sv) =
                                o.as_any().downcast_ref::<super::values::ServerValue>()
                            && let Some(onec_client::Value::Ref(r)) = &sv.value
                        {
                            out.push_str("<dcsset:right xsi:type=\"cfg:");
                            xml_escape(r.type_name().local(), &mut out);
                            out.push_str("\">");
                            out.push_str(&r.uuid().to_string());
                            out.push_str("</dcsset:right>");
                        } else {
                            return Err(format!(
                                "listvalue: unsupported filter right value {other:?}"
                            ));
                        }
                    }
                },
            }
            if let Some(vm) = &d.view_mode {
                out.push_str("<dcsset:viewMode>");
                xml_escape(vm, &mut out);
                out.push_str("</dcsset:viewMode>");
            }
            if !d.presentation.is_empty() {
                out.push_str("<dcsset:presentation xsi:type=\"v8:LocalStringType\"><v8:item><v8:lang>ru</v8:lang><v8:content>");
                xml_escape(&d.presentation, &mut out);
                out.push_str("</v8:content></v8:item></dcsset:presentation>");
            }
            if !d.user_setting_id.is_empty() {
                out.push_str("<dcsset:userSettingID>");
                xml_escape(&d.user_setting_id, &mut out);
                out.push_str("</dcsset:userSettingID>");
            }
            out.push_str("</dcsset:item>");
        }
        out.push_str("</dcsset:filter></dcsset:fixedSettings>");
        Ok(out)
    }
}

pub(super) fn sync_list_filters(ex: &mut Execution, bridge: &super::Shared) {
    let Some(d) = super::host_data(ex) else {
        return;
    };
    let ref_types = d.ref_types.clone();
    let entries: Vec<((usize, usize), VmValue)> = d
        .attr_values
        .iter()
        .map(|(k, _, v)| (*k, v.clone()))
        .collect();
    for ((form, attr_idx), v) in entries {
        let VmValue::Object(o) = v else {
            continue;
        };
        let Some(dl) = o.as_any().downcast_ref::<DynamicList>() else {
            continue;
        };
        let Ok(state_rc) = &dl.filter else {
            continue;
        };
        let pending = {
            let mut st = state_rc.borrow_mut();
            if !st.changed {
                None
            } else if let Ok(xml) = st.to_settings_xml(&ref_types) {
                st.changed = false;
                Some((xml, u64::from(st.changes_version)))
            } else {
                None
            }
        };
        if let Some((xml, ver)) = pending {
            let mut bb = bridge.borrow_mut();
            if bb.run_at(form).is_some() {
                bb.frm_mut(form).set_list_settings(attr_idx, xml, ver);
            }
        }
    }
}

fn xml_escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

fn element<'a>(s: &'a str, tag: &str) -> Option<(&'a str, &'a str)> {
    let open = format!("<{tag}");
    let at = s.find(&open)?;
    let rest = &s[at + open.len()..];
    let gt = rest.find('>')?;
    let (attrs, body) = (&rest[..gt], &rest[gt + 1..]);
    let close = body.find(&format!("</{tag}>"))?;
    Some((attrs, &body[..close]))
}

fn initial_changes_version(raw: &str) -> u32 {
    element(raw, "dl:ChangesVersion")
        .or_else(|| element(raw, "ChangesVersion"))
        .and_then(|(_, body)| body.trim().parse::<u32>().ok())
        .unwrap_or(0)
}

fn fixed_filter(raw: &str) -> Result<Vec<FilterItemData>, usize> {
    let Some(at) = raw.find("<dcsset:fixedSettings") else {
        return Ok(Vec::new());
    };
    let rest = &raw[at..];
    let end = rest.find("</dcsset:fixedSettings>").unwrap_or(rest.len());
    let fixed = &rest[..end];
    let Some(f) = fixed.find("<dcsset:filter") else {
        return Ok(Vec::new());
    };
    let filter = &fixed[f..];
    let close = filter.find("</dcsset:filter>").unwrap_or(filter.len());
    let filter = &filter[..close];
    let count = filter.matches("<dcsset:item").count();
    let mut out = Vec::with_capacity(count);
    let mut tail = filter;
    let mut fallback_iid = 1u32;
    while let Some((attrs, body)) = element(tail, "dcsset:item") {
        let item = comparison(attrs, body, fallback_iid).ok_or(count)?;
        fallback_iid = item.iid.max(fallback_iid) + 1;
        out.push(item);
        let past = tail.find("</dcsset:item>").map_or(tail.len(), |i| i + 14);
        tail = &tail[past..];
    }
    if out.len() == count {
        Ok(out)
    } else {
        Err(count)
    }
}

fn comparison(attrs: &str, body: &str, fallback_iid: u32) -> Option<FilterItemData> {
    if !attrs.contains("xsi:type=\"dcsset:FilterItemComparison\"") {
        return None;
    }
    let iid = attrs
        .split("iID=\"")
        .nth(1)
        .and_then(|s| s.split('"').next())
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(fallback_iid);
    let use_item = match element(body, "dcsset:use") {
        Some((_, u)) => u.trim() != "false",
        None => true,
    };
    let left = match element(body, "dcsset:left") {
        Some((la, f)) if la.contains("xsi:type=\"dcscor:Field\"") && !f.is_empty() => {
            Some(f.to_string())
        }
        None => None,
        _ => return None,
    };
    let comparison = element(body, "dcsset:comparisonType")?.1.trim().to_string();
    let right = match element(body, "dcsset:right") {
        None => RightValue::Undefined,
        Some((ra, val)) => {
            let rty = ra.split("xsi:type=\"").nth(1)?.split('"').next()?;
            if rty.starts_with("cfg:") && rty.contains("Ref.") {
                RightValue::Ref {
                    ty: rty.to_string(),
                    id: val.trim().to_string(),
                }
            } else if rty == "xs:boolean" {
                RightValue::Vm(VmValue::Bool(val.trim() == "true"))
            } else if rty == "xs:string" {
                RightValue::Vm(VmValue::String(Str::from(val)))
            } else if rty == "xs:decimal" {
                let n = bsl_prim::Number::parse(val.trim())?;
                RightValue::Vm(VmValue::Number(n))
            } else {
                return None;
            }
        }
    };
    let view_mode = element(body, "dcsset:viewMode").map(|(_, v)| v.trim().to_string());
    let presentation = element(body, "dcsset:presentation")
        .map(|(_, v)| v.to_string())
        .unwrap_or_default();
    let user_setting_id = element(body, "dcsset:userSettingID")
        .map(|(_, v)| v.trim().to_string())
        .unwrap_or_default();
    Some(FilterItemData {
        iid,
        use_item,
        left,
        comparison,
        right,
        view_mode,
        presentation,
        user_setting_id,
    })
}

pub(super) fn list_value(ty: TypeId, name: &str, raw: &str) -> VmValue {
    let ver = initial_changes_version(raw);
    let filter =
        fixed_filter(raw).map(|items| Rc::new(RefCell::new(FilterState::from_items(items, ver))));
    VmValue::Object(Rc::new(DynamicList {
        ty,
        name: name.to_string(),
        filter,
    }))
}

struct DynamicList {
    ty: TypeId,
    name: String,
    filter: Result<Rc<RefCell<FilterState>>, usize>,
}

fn refused(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(super::stop(ex, what, false))
}

impl HostObject for DynamicList {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        match &*fold_name(name) {
            "отбор" | "filter" => Ok(Some(FILTER)),
            _ => Err(super::stop(
                ex,
                &format!(
                    "{}.{name}: a value of the server is not looked into on this client (not implemented)",
                    self.name
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        match &self.filter {
            Err(n) => Err(refused(
                ex,
                &format!(
                    "{}.Отбор with {n} items of the fixed filter other than a supported comparison: not looked into on this client (not observed)",
                    self.name
                ),
            )),
            Ok(state) => Ok(VmValue::Object(Rc::new(Filter {
                ty: self.ty,
                path: format!("{}.Отбор", self.name),
                state: state.clone(),
                of_items: false,
            }))),
        }
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(
            ex,
            &format!("{}.Отбор: set on this client (not implemented)", self.name),
        ))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(
            ex,
            &format!(
                "{}: a method of a dynamic list on this client (not implemented)",
                self.name
            ),
        ))
    }
}

struct Filter {
    ty: TypeId,
    path: String,
    state: Rc<RefCell<FilterState>>,
    of_items: bool,
}

const FLT_TY: &str = "ОтборКомпоновкиДанных";
const ITEMS_TY: &str = "КоллекцияЭлементовОтбораКомпоновкиДанных";
const ITEMS: MemberId = MemberId(0);
const COUNT: MemberId = MemberId(1);
const CLEAR: MemberId = MemberId(2);
const ADD: MemberId = MemberId(3);
const DELETE: MemberId = MemberId(4);

fn catalog_member(type_name: &str, m: MemberId) -> Option<&'static str> {
    let c = platform_catalog::catalog();
    let t = c.find_type(type_name)?;
    let info = c.type_info(t);
    let idx = m.0 as usize;
    if let Some(p) = info.properties.get(idx) {
        return Some(p.name_en.as_str());
    }
    info.methods
        .get(idx - info.properties.len())
        .map(|meth| meth.name_en.as_str())
}

fn catalog_member_id(type_name: &str, en: &str) -> Option<MemberId> {
    let c = platform_catalog::catalog();
    let t = c.find_type(type_name)?;
    let info = c.type_info(t);
    if let Some(i) = info.properties.iter().position(|p| p.name_en == en) {
        return u32::try_from(i).ok().map(MemberId);
    }
    info.methods
        .iter()
        .position(|m| m.name_en == en)
        .and_then(|j| u32::try_from(info.properties.len() + j).ok())
        .map(MemberId)
}

impl Filter {
    fn ty_name(&self) -> &'static str {
        if self.of_items { ITEMS_TY } else { FLT_TY }
    }
    fn member_en(&self, m: MemberId) -> Option<&'static str> {
        catalog_member(self.ty_name(), m).or(match (self.of_items, m) {
            (false, ITEMS) => Some("Items"),
            (true, COUNT) => Some("Count"),
            (true, CLEAR) => Some("Clear"),
            (true, ADD) => Some("Add"),
            (true, DELETE) => Some("Delete"),
            _ => None,
        })
    }
    fn item(&self, ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        let entry = self.state.borrow().items.get(i).cloned();
        match entry {
            Some(data) => Ok(VmValue::Object(Rc::new(Item {
                server: self.ty,
                path: format!("{}[{i}]", self.path),
                state: self.state.clone(),
                data,
            }))),
            None => Err(refused(
                ex,
                &format!("{}: no item {i} (not observed)", self.path),
            )),
        }
    }
}

impl HostObject for Filter {
    fn type_id(&self) -> TypeId {
        catalog_type(self.ty_name())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let found = match (self.of_items, &*fold_name(name)) {
            (false, "элементы" | "items") => {
                Some(catalog_member_id(FLT_TY, "Items").unwrap_or(ITEMS))
            }
            (true, "количество" | "count") => {
                Some(catalog_member_id(ITEMS_TY, "Count").unwrap_or(COUNT))
            }
            (true, "очистить" | "clear") => {
                Some(catalog_member_id(ITEMS_TY, "Clear").unwrap_or(CLEAR))
            }
            (true, "добавить" | "add") => {
                Some(catalog_member_id(ITEMS_TY, "Add").unwrap_or(ADD))
            }
            (true, "удалить" | "delete") => {
                Some(catalog_member_id(ITEMS_TY, "Delete").unwrap_or(DELETE))
            }
            _ => None,
        };
        match found {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!(
                    "{}.{name}: a value of the server is not looked into on this client (not implemented)",
                    self.path
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        Some(match self.member_en(m) {
            Some("Count") => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            },
            Some("Clear") => MemberKind::Method {
                is_function: false,
                min_args: 0,
                max_args: Some(0),
            },
            Some("Add") => MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            },
            Some("Delete") => MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(1),
            },
            _ => MemberKind::Property {
                readable: true,
                writable: false,
            },
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        if self.member_en(m) == Some("Items") {
            return Ok(VmValue::Object(Rc::new(Filter {
                ty: self.ty,
                path: format!("{}.Элементы", self.path),
                state: self.state.clone(),
                of_items: true,
            })));
        }
        Err(refused(
            ex,
            &format!(
                "{}.{}: a value of the server is not looked into on this client (not implemented)",
                self.path,
                self.member_en(m).unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(
            ex,
            &format!("{}: set on this client (not implemented)", self.path),
        ))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        match self.member_en(m) {
            Some("Count") => Ok(VmValue::Number(bsl_prim::Number::from_i64(
                self.state.borrow().items.len() as i64,
            ))),
            Some("Clear") => {
                let mut st = self.state.borrow_mut();
                if !st.items.is_empty() {
                    st.items.clear();
                    st.next_iid = 1;
                    st.bump();
                } else {
                    st.next_iid = 1;
                }
                Ok(VmValue::Undefined)
            }
            Some("Add") => {
                let ty_arg = match args.first() {
                    Some(a) => arg_value(ex, a)?,
                    None => {
                        return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into());
                    }
                };
                let expected = catalog_type("ЭлементОтбораКомпоновкиДанных");
                match ty_arg {
                    VmValue::Type(t) if t == expected => {}
                    VmValue::Type(_) => {
                        return Err(HostError::text(
                            "Коллекция не может содержать элементы данного типа",
                            "Collection cannot contain items of this type",
                        )
                        .into());
                    }
                    _ => {
                        return Err(HostError::text(
                            "Несоответствие типов (параметр номер '1')",
                            "Type mismatch (parameter number '1')",
                        )
                        .into());
                    }
                }
                let (idx, data) = {
                    let mut st = self.state.borrow_mut();
                    let iid = st.next_iid;
                    st.next_iid = st.next_iid.saturating_add(1);
                    let item = Rc::new(RefCell::new(FilterItemData::new(iid)));
                    let idx = st.items.len();
                    st.items.push(item.clone());
                    st.bump();
                    (idx, item)
                };
                Ok(VmValue::Object(Rc::new(Item {
                    server: self.ty,
                    path: format!("{}[{idx}]", self.path),
                    state: self.state.clone(),
                    data,
                })))
            }
            Some("Delete") => {
                let arg = match args.first() {
                    Some(a) => arg_value(ex, a)?,
                    None => return Err(HostError::key("bsl:IDS_RTE_PARAMS_NOTENOUGH").into()),
                };
                let mut st = self.state.borrow_mut();
                match arg {
                    VmValue::Number(n) => {
                        let i = n.to_string().parse::<usize>().ok();
                        if let Some(i) = i
                            && i < st.items.len()
                        {
                            st.items.remove(i);
                            st.bump();
                            return Ok(VmValue::Undefined);
                        }
                        Err(HostError::text(
                            "Значение индекса находится за пределами диапазона",
                            "Index value out of range",
                        )
                        .into())
                    }
                    VmValue::Object(o) => {
                        if let Some(it) = o.as_any().downcast_ref::<Item>()
                            && let Some(pos) = st.items.iter().position(|x| Rc::ptr_eq(x, &it.data))
                        {
                            st.items.remove(pos);
                            st.bump();
                        }
                        Ok(VmValue::Undefined)
                    }
                    _ => Err(HostError::text(
                        "Несоответствие типов (параметр номер '1')",
                        "Type mismatch (parameter number '1')",
                    )
                    .into()),
                }
            }
            _ => Err(refused(
                ex,
                &format!("{}: method on this client (not implemented)", self.path),
            )),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        self.of_items.then_some(self.state.borrow().items.len())
    }
    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        self.item(ex, i)
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        let i = match key {
            VmValue::Number(n) if self.of_items => n.to_string().parse::<usize>().ok(),
            _ => None,
        };
        match i {
            Some(i) => self.item(ex, i),
            None => Err(refused(
                ex,
                &format!(
                    "{}[…]: not looked into on this client (not observed)",
                    self.path
                ),
            )),
        }
    }
}

fn catalog_type(name: &str) -> TypeId {
    platform_catalog::catalog()
        .find_type(name)
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn item_property(m: MemberId) -> Option<&'static str> {
    let c = platform_catalog::catalog();
    let t = c.find_type("ЭлементОтбораКомпоновкиДанных")?;
    c.type_info(t)
        .properties
        .get(m.0 as usize)
        .map(|p| p.name_en.as_str())
}

fn item_member(en: &str) -> Option<MemberId> {
    let c = platform_catalog::catalog();
    let t = c.find_type("ЭлементОтбораКомпоновкиДанных")?;
    c.type_info(t)
        .properties
        .iter()
        .position(|p| p.name_en == en)
        .map(|i| MemberId(i as u32))
}

fn enum_value_by_en(type_name: &str, value_en: &str) -> Option<VmValue> {
    let t = platform_catalog::catalog().find_type(type_name)?;
    bsl_stdlib::enums::enum_value(t, value_en)
        .or_else(|| bsl_stdlib::enums::client_enum_value(t, value_en))
}

struct Item {
    server: TypeId,
    path: String,
    state: Rc<RefCell<FilterState>>,
    data: Rc<RefCell<FilterItemData>>,
}

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        catalog_type("ЭлементОтбораКомпоновкиДанных")
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let en = match &*fold_name(name) {
            "использование" | "use" => Some("Use"),
            "левоезначение" | "leftvalue" => Some("LeftValue"),
            "видсравнения" | "comparisontype" => Some("ComparisonType"),
            "правоезначение" | "rightvalue" => Some("RightValue"),
            "режимотображения" | "viewmode" => Some("ViewMode"),
            "представление" | "presentation" => Some("Presentation"),
            "идентификаторпользовательскойнастройки" | "usersettingid" => {
                Some("UserSettingID")
            }
            _ => None,
        };
        match en.and_then(item_member) {
            Some(m) => Ok(Some(m)),
            None => Err(super::stop(
                ex,
                &format!(
                    "{}.{name}: not looked into on this client (not observed)",
                    self.path
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let d = self.data.borrow();
        match item_property(m) {
            Some("Use") => Ok(VmValue::Bool(d.use_item)),
            Some("LeftValue") => match &d.left {
                Some(name) => Ok(VmValue::Object(Rc::new(Field { name: name.clone() }))),
                None => Ok(VmValue::Undefined),
            },
            Some("ComparisonType") => {
                enum_value_by_en("ВидСравненияКомпоновкиДанных", &d.comparison).ok_or_else(|| {
                    refused(
                        ex,
                        &format!(
                            "{}.ВидСравнения ({}): not on this client",
                            self.path, d.comparison
                        ),
                    )
                })
            }
            Some("RightValue") => match &d.right {
                RightValue::Undefined => Ok(VmValue::Undefined),
                RightValue::Vm(v) => Ok(v.clone()),
                RightValue::Ref { ty, id } => {
                    let made = onec_client::TypeName::parse(ty)
                        .zip(onec_client::Uuid::parse(id).ok())
                        .and_then(|(t, u)| onec_client::Ref::new(t, u).ok());
                    match made {
                        Some(r) => Ok(super::values::to_vm(
                            ex,
                            &onec_client::Value::Ref(r),
                            self.server,
                        )),
                        None => Err(refused(
                            ex,
                            &format!(
                                "{}.ПравоеЗначение of {ty} {id}: not a reference (not observed)",
                                self.path
                            ),
                        )),
                    }
                }
            },
            Some("ViewMode") => {
                let vm = d.view_mode.as_deref().unwrap_or("QuickAccess");
                enum_value_by_en("РежимОтображенияЭлементаНастройкиКомпоновкиДанных", vm)
                    .ok_or_else(|| {
                        refused(
                            ex,
                            &format!("{}.РежимОтображения ({vm}): not on this client", self.path),
                        )
                    })
            }
            Some("Presentation") => Ok(VmValue::String(Str::from(d.presentation.as_str()))),
            Some("UserSettingID") => Ok(VmValue::String(Str::from(d.user_setting_id.as_str()))),
            other => Err(refused(
                ex,
                &format!(
                    "{}.{}: not looked into on this client (not observed)",
                    self.path,
                    other.unwrap_or("?")
                ),
            )),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        let mut d = self.data.borrow_mut();
        match item_property(m) {
            Some("Use") => match v {
                VmValue::Bool(b) => {
                    d.use_item = b;
                    self.state.borrow_mut().bump();
                    Ok(())
                }
                _ => Err(HostError::text("Несоответствие типов", "Type mismatch").into()),
            },
            Some("LeftValue") => match v {
                VmValue::Undefined => {
                    d.left = None;
                    self.state.borrow_mut().bump();
                    Ok(())
                }
                VmValue::Object(o) => {
                    if let Some(f) = o.as_any().downcast_ref::<Field>() {
                        d.left = Some(f.name.clone());
                        self.state.borrow_mut().bump();
                        Ok(())
                    } else {
                        Err(HostError::text("Несоответствие типов", "Type mismatch").into())
                    }
                }
                _ => Err(HostError::text("Несоответствие типов", "Type mismatch").into()),
            },
            Some("ComparisonType") => {
                let Some(e) = bsl_stdlib::enums::as_enum_value(&v) else {
                    return Err(HostError::text("Несоответствие типов", "Type mismatch").into());
                };
                d.comparison = e.name_en().to_string();
                self.state.borrow_mut().bump();
                Ok(())
            }
            Some("RightValue") => {
                d.right = if matches!(v, VmValue::Undefined) {
                    RightValue::Undefined
                } else {
                    RightValue::Vm(v)
                };
                self.state.borrow_mut().bump();
                Ok(())
            }
            Some("ViewMode") => {
                let Some(e) = bsl_stdlib::enums::as_enum_value(&v) else {
                    return Err(HostError::text("Несоответствие типов", "Type mismatch").into());
                };
                let next = if e.name_en() == "QuickAccess" {
                    None
                } else {
                    Some(e.name_en().to_string())
                };
                if d.view_mode != next {
                    d.view_mode = next;
                    self.state.borrow_mut().bump();
                }
                Ok(())
            }
            Some("Presentation") => match v {
                VmValue::String(s) => {
                    d.presentation = s.to_string_lossy();
                    self.state.borrow_mut().bump();
                    Ok(())
                }
                _ => Err(HostError::text("Несоответствие типов", "Type mismatch").into()),
            },
            Some("UserSettingID") => match v {
                VmValue::String(s) => {
                    let next = s.to_string_lossy();
                    if d.user_setting_id != next {
                        d.user_setting_id = next;
                        self.state.borrow_mut().bump();
                    }
                    Ok(())
                }
                _ => Err(HostError::text("Несоответствие типов", "Type mismatch").into()),
            },
            other => Err(refused(
                ex,
                &format!(
                    "{}.{}: set on this client (not observed)",
                    self.path,
                    other.unwrap_or("?")
                ),
            )),
        }
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(
            ex,
            &format!("{}: a method on this client (not observed)", self.path),
        ))
    }
}

struct Field {
    name: String,
}

impl HostObject for Field {
    fn type_id(&self) -> TypeId {
        catalog_type("ПолеКомпоновкиДанных")
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        Err(super::stop(
            ex,
            &format!(
                "ПолеКомпоновкиДанных «{}».{name}: not looked into on this client (not observed)",
                self.name
            ),
            false,
        ))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(refused(ex, "ПолеКомпоновкиДанных: a member (not observed)"))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ПолеКомпоновкиДанных: a member (not observed)"))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(ex, "ПолеКомпоновкиДанных: a method (not observed)"))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.name.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<Field>()?;
        Some(fold_name(&self.name) == fold_name(&o.name))
    }
}
