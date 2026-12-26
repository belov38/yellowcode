use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};
use onec_client::roxmltree::{Document, Node};

use super::WeakShared;
use super::values::{arg_value, raw_to_vm};

const NS_DCS_SETTINGS: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";

fn catalog_type(name: &str) -> TypeId {
    platform_catalog::catalog()
        .find_type(name)
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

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

fn refused(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(super::stop(ex, what, false))
}

pub(super) fn is_settings_composer(raw: &str) -> bool {
    raw.contains(NS_DCS_SETTINGS) && (raw.contains("<settings") || raw.contains("<dcsset:settings"))
}

pub(super) fn dcs_id(id: &str, server: TypeId) -> VmValue {
    VmValue::Object(Rc::new(DcsId {
        id: id.to_string(),
        server,
    }))
}

fn id_text(v: &VmValue) -> Option<String> {
    match v {
        VmValue::Object(o) => o.as_any().downcast_ref::<DcsId>().map(|d| d.id.clone()),
        VmValue::String(s) => Some(s.to_string_lossy()),
        VmValue::Undefined => Some(String::new()),
        _ => None,
    }
}

fn first_arg(ex: &mut Execution, args: &[Arg]) -> CallResult<VmValue> {
    match args.first() {
        Some(a) => Ok(arg_value(ex, a)?),
        None => Ok(VmValue::Undefined),
    }
}

struct DcsId {
    id: String,
    server: TypeId,
}

impl HostObject for DcsId {
    fn type_id(&self) -> TypeId {
        let ty = catalog_type("ИдентификаторНастройкиКомпоновкиДанных");
        if ty == TypeId::UNDEFINED {
            self.server
        } else {
            ty
        }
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
            &format!("dcscor:ID.{name}: not supported on this client"),
            false,
        ))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(refused(ex, "dcscor:ID: property read"))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "dcscor:ID: property write"))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(ex, "dcscor:ID: method call"))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.id.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<DcsId>()?;
        Some(self.id == o.id)
    }
}

pub(super) fn composer_value(
    bridge: &WeakShared,
    form: usize,
    server: TypeId,
    raw: &str,
) -> VmValue {
    VmValue::Object(Rc::new(ClientComposer {
        bridge: bridge.clone(),
        form,
        server,
        raw: Rc::new(raw.to_string()),
    }))
}

struct ClientComposer {
    bridge: WeakShared,
    form: usize,
    server: TypeId,
    raw: Rc<String>,
}

const COMP_TY: &str = "КомпоновщикНастроекКомпоновкиДанных";
const COMP_SETTINGS: MemberId = MemberId(0);
const COMP_USER_SETTINGS: MemberId = MemberId(1);

impl HostObject for ClientComposer {
    fn type_id(&self) -> TypeId {
        catalog_type(COMP_TY)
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
            "настройки" | "settings" => Ok(Some(
                catalog_member_id(COMP_TY, "Settings").unwrap_or(COMP_SETTINGS),
            )),
            "пользовательскиенастройки" | "usersettings" => Ok(Some(
                catalog_member_id(COMP_TY, "UserSettings").unwrap_or(COMP_USER_SETTINGS),
            )),
            _ => Err(super::stop(
                ex,
                &format!("КомпоновщикНастроек.{name}: not supported on this client"),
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
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(COMP_TY, m).or(match m {
            COMP_SETTINGS => Some("Settings"),
            COMP_USER_SETTINGS => Some("UserSettings"),
            _ => None,
        });
        match name {
            Some("Settings") => Ok(VmValue::Object(Rc::new(ClientSettings {
                bridge: self.bridge.clone(),
                form: self.form,
                server: self.server,
                raw: self.raw.clone(),
            }))),
            Some("UserSettings") => Ok(VmValue::Object(Rc::new(ClientUserSettings {
                bridge: self.bridge.clone(),
                form: self.form,
                server: self.server,
                raw: self.raw.clone(),
            }))),
            other => Err(refused(
                ex,
                &format!(
                    "КомпоновщикНастроек.{}: not supported on this client",
                    other.unwrap_or("?")
                ),
            )),
        }
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "КомпоновщикНастроек: set on this client"))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(ex, "КомпоновщикНастроек: method on this client"))
    }
}

fn wrap_xml(raw: &str) -> String {
    format!(
        "<w xmlns:uo=\"http://v8.1c.ru/8.2/uobjects\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
         xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
         xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
         xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
         xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" \
         xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
         xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" \
         xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
         xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" \
         xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\">{raw}</w>"
    )
}

fn additional_properties(
    ex: &Execution,
    bridge: &WeakShared,
    form: usize,
    server: TypeId,
    raw: &str,
    section: &str,
) -> VmValue {
    let wrapped_doc = wrap_xml(raw);
    let Ok(doc) = onec_client::xml_tree::parse(&wrapped_doc) else {
        return bsl_stdlib::new_structure(Vec::new());
    };
    let sec = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == section);
    let Some(sec) = sec else {
        return bsl_stdlib::new_structure(Vec::new());
    };
    let Some(ap) = sec
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "additionalProperties")
    else {
        return bsl_stdlib::new_structure(Vec::new());
    };
    let inner_xml = &wrapped_doc[ap.range()];
    let Some(gt) = inner_xml.find('>') else {
        return bsl_stdlib::new_structure(Vec::new());
    };
    if inner_xml.ends_with("/>") {
        return bsl_stdlib::new_structure(Vec::new());
    }
    let Some(close) = inner_xml.rfind("</") else {
        return bsl_stdlib::new_structure(Vec::new());
    };
    let body = &inner_xml[gt + 1..close];
    let wrapped = format!(
        "<v8:Value xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
         xsi:type=\"v8:Structure\">{body}</v8:Value>"
    );
    let parsed = bridge
        .upgrade()
        .and_then(|b| b.borrow().run_at(form)?.raw_value(&wrapped));
    match parsed {
        Some(rv) => raw_to_vm(ex, &rv, server),
        None => bsl_stdlib::new_structure(Vec::new()),
    }
}

struct ClientUserSettings {
    bridge: WeakShared,
    form: usize,
    server: TypeId,
    raw: Rc<String>,
}

const US_TY: &str = "ПользовательскиеНастройкиКомпоновкиДанных";
const US_ADD_PROPS: MemberId = MemberId(0);

impl HostObject for ClientUserSettings {
    fn type_id(&self) -> TypeId {
        catalog_type(US_TY)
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
            "дополнительныесвойства" | "additionalproperties" => Ok(Some(
                catalog_member_id(US_TY, "AdditionalProperties").unwrap_or(US_ADD_PROPS),
            )),
            _ => Err(super::stop(
                ex,
                &format!("ПользовательскиеНастройки.{name}: not supported on this client"),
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
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(US_TY, m)
            .or_else(|| (m == US_ADD_PROPS).then_some("AdditionalProperties"));
        if name == Some("AdditionalProperties") {
            return Ok(additional_properties(
                ex,
                &self.bridge,
                self.form,
                self.server,
                &self.raw,
                "userSettings",
            ));
        }
        Err(refused(
            ex,
            &format!(
                "ПользовательскиеНастройки.{}: not supported on this client",
                name.unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ПользовательскиеНастройки: set on this client"))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(
            ex,
            "ПользовательскиеНастройки: method on this client",
        ))
    }
}

struct ClientSettings {
    bridge: WeakShared,
    form: usize,
    server: TypeId,
    raw: Rc<String>,
}

const SET_TY: &str = "НастройкиКомпоновкиДанных";
const SET_GET_BY_ID: MemberId = MemberId(0);
const SET_DATA_PARAMS: MemberId = MemberId(1);
const SET_FILTER: MemberId = MemberId(2);
const SET_ADD_PROPS: MemberId = MemberId(3);

impl ClientSettings {
    fn data_parameters(&self) -> VmValue {
        VmValue::Object(Rc::new(ClientDataParameters {
            bridge: self.bridge.clone(),
            form: self.form,
            raw: self.raw.clone(),
        }))
    }
    fn filter(&self) -> VmValue {
        VmValue::Object(Rc::new(ClientSettingsFilter {
            bridge: self.bridge.clone(),
            form: self.form,
            raw: self.raw.clone(),
        }))
    }
}

impl HostObject for ClientSettings {
    fn type_id(&self) -> TypeId {
        catalog_type(SET_TY)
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
            "получитьобъектпоидентификатору" | "getobjectbyid" => Ok(
                Some(catalog_member_id(SET_TY, "GetObjectByID").unwrap_or(SET_GET_BY_ID)),
            ),
            "параметрыданных" | "dataparameters" => Ok(Some(
                catalog_member_id(SET_TY, "DataParameters").unwrap_or(SET_DATA_PARAMS),
            )),
            "отбор" | "filter" => Ok(Some(
                catalog_member_id(SET_TY, "Filter").unwrap_or(SET_FILTER),
            )),
            "дополнительныесвойства" | "additionalproperties" => Ok(Some(
                catalog_member_id(SET_TY, "AdditionalProperties").unwrap_or(SET_ADD_PROPS),
            )),
            _ => Err(super::stop(
                ex,
                &format!("НастройкиКомпоновкиДанных.{name}: not supported on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let is_method = catalog_member(SET_TY, m) == Some("GetObjectByID") || m == SET_GET_BY_ID;
        Some(if is_method {
            MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            }
        } else {
            MemberKind::Property {
                readable: true,
                writable: false,
            }
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(SET_TY, m).or(match m {
            SET_DATA_PARAMS => Some("DataParameters"),
            SET_FILTER => Some("Filter"),
            SET_ADD_PROPS => Some("AdditionalProperties"),
            _ => None,
        });
        match name {
            Some("DataParameters") => Ok(self.data_parameters()),
            Some("Filter") => Ok(self.filter()),
            Some("AdditionalProperties") => Ok(additional_properties(
                ex,
                &self.bridge,
                self.form,
                self.server,
                &self.raw,
                "settings",
            )),
            other => Err(refused(
                ex,
                &format!(
                    "НастройкиКомпоновкиДанных.{}: not supported on this client",
                    other.unwrap_or("?")
                ),
            )),
        }
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "НастройкиКомпоновкиДанных: set on this client"))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let name =
            catalog_member(SET_TY, m).or_else(|| (m == SET_GET_BY_ID).then_some("GetObjectByID"));
        if name != Some("GetObjectByID") {
            return Err(refused(
                ex,
                &format!(
                    "НастройкиКомпоновкиДанных.{}(): not supported on this client",
                    name.unwrap_or("?")
                ),
            ));
        }
        let arg = first_arg(ex, args)?;
        let Some(id) = id_text(&arg) else {
            return Ok(VmValue::Undefined);
        };
        if id.is_empty() {
            return Ok(VmValue::Object(Rc::new(ClientSettings {
                bridge: self.bridge.clone(),
                form: self.form,
                server: self.server,
                raw: self.raw.clone(),
            })));
        }
        if let Some(p) = find_param_item(&self.raw, &id) {
            return Ok(p);
        }
        if let Some(f) = find_filter_item(&self.raw, &id) {
            return Ok(f);
        }
        Ok(VmValue::Undefined)
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        let VmValue::String(s) = key else {
            return Err(refused(
                ex,
                "НастройкиКомпоновкиДанных[...]: non-string key",
            ));
        };
        let k = s.to_string_lossy();
        match &*fold_name(&k) {
            "параметрыданных" | "dataparameters" => Ok(self.data_parameters()),
            "отбор" | "filter" => Ok(self.filter()),
            "дополнительныесвойства" | "additionalproperties" => {
                Ok(additional_properties(
                    ex,
                    &self.bridge,
                    self.form,
                    self.server,
                    &self.raw,
                    "settings",
                ))
            }
            _ => Err(refused(
                ex,
                &format!("НастройкиКомпоновкиДанных[\"{k}\"]: not supported on this client"),
            )),
        }
    }
}

fn find_settings_child<'a, 'i>(doc: &'a Document<'i>, child: &str) -> Option<Node<'a, 'i>> {
    let settings = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "settings")?;
    settings
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == child)
}

fn find_param_item(raw: &str, id: &str) -> Option<VmValue> {
    let wrapped = wrap_xml(raw);
    let doc = onec_client::xml_tree::parse(&wrapped).ok()?;
    let dp = find_settings_child(&doc, "dataParameters")?;
    let target = fold_name(id);
    for item in dp
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let pname = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "parameter")
            .and_then(|c| c.text())
            .map(str::trim)
            .unwrap_or("");
        let usid = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "userSettingID")
            .and_then(|c| c.text())
            .map(str::trim)
            .unwrap_or("");
        let iid = item.attribute("iID").unwrap_or("");
        if (!pname.is_empty() && fold_name(pname) == target)
            || (!usid.is_empty() && usid.eq_ignore_ascii_case(id))
            || (!iid.is_empty() && iid == id)
        {
            return Some(VmValue::Object(Rc::new(ClientParamValue {
                name: pname.to_string(),
            })));
        }
    }
    None
}

fn filter_is_empty(raw: &str) -> bool {
    let wrapped = wrap_xml(raw);
    let Ok(doc) = onec_client::xml_tree::parse(&wrapped) else {
        return false;
    };
    if !doc
        .descendants()
        .any(|n| n.is_element() && n.tag_name().name() == "settings")
    {
        return false;
    }
    find_settings_child(&doc, "filter").is_none_or(|f| {
        !f.children()
            .any(|c| c.is_element() && c.tag_name().name() == "item")
    })
}

fn find_filter_item(raw: &str, id: &str) -> Option<VmValue> {
    let wrapped = wrap_xml(raw);
    let doc = onec_client::xml_tree::parse(&wrapped).ok()?;
    let flt = find_settings_child(&doc, "filter")?;
    for item in flt
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let usid = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "userSettingID")
            .and_then(|c| c.text())
            .map(str::trim)
            .unwrap_or("");
        let iid = item.attribute("iID").unwrap_or("");
        if (!usid.is_empty() && usid.eq_ignore_ascii_case(id)) || (!iid.is_empty() && iid == id) {
            let left = item
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "left")
                .and_then(|c| c.text())
                .map(str::trim)
                .unwrap_or("");
            return Some(VmValue::Object(Rc::new(ClientFilterItem {
                left: left.to_string(),
            })));
        }
    }
    None
}

struct ClientDataParameters {
    bridge: WeakShared,
    form: usize,
    raw: Rc<String>,
}

const DP_TY: &str = "ЗначенияПараметровНастроекКомпоновкиДанных";
const DP_GET_BY_ID: MemberId = MemberId(0);
const DP_AVAILABLE: MemberId = MemberId(1);

impl HostObject for ClientDataParameters {
    fn type_id(&self) -> TypeId {
        catalog_type(DP_TY)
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
            "получитьобъектпоидентификатору" | "getobjectbyid" => Ok(
                Some(catalog_member_id(DP_TY, "GetObjectByID").unwrap_or(DP_GET_BY_ID)),
            ),
            "доступныепараметры" | "availableparameters" => Ok(Some(
                catalog_member_id(DP_TY, "AvailableParameters").unwrap_or(DP_AVAILABLE),
            )),
            _ => Err(super::stop(
                ex,
                &format!("ПараметрыДанных.{name}: not supported on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let is_method = catalog_member(DP_TY, m) == Some("GetObjectByID") || m == DP_GET_BY_ID;
        Some(if is_method {
            MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            }
        } else {
            MemberKind::Property {
                readable: true,
                writable: false,
            }
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(DP_TY, m)
            .or_else(|| (m == DP_AVAILABLE).then_some("AvailableParameters"));
        if name == Some("AvailableParameters") {
            return Ok(VmValue::Object(Rc::new(ClientAvailableParameters {
                bridge: self.bridge.clone(),
                form: self.form,
            })));
        }
        Err(refused(
            ex,
            &format!(
                "ПараметрыДанных.{}: not supported on this client",
                name.unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ПараметрыДанных: set on this client"))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let name =
            catalog_member(DP_TY, m).or_else(|| (m == DP_GET_BY_ID).then_some("GetObjectByID"));
        if name != Some("GetObjectByID") {
            return Err(refused(
                ex,
                &format!(
                    "ПараметрыДанных.{}(): not supported on this client",
                    name.unwrap_or("?")
                ),
            ));
        }
        let arg = first_arg(ex, args)?;
        let Some(id) = id_text(&arg) else {
            return Ok(VmValue::Undefined);
        };
        Ok(find_param_item(&self.raw, &id).unwrap_or(VmValue::Undefined))
    }
}

struct ClientParamValue {
    name: String,
}

const PV_TY: &str = "ЗначениеПараметраНастроекКомпоновкиДанных";
const PV_PARAM: MemberId = MemberId(0);

impl HostObject for ClientParamValue {
    fn type_id(&self) -> TypeId {
        catalog_type(PV_TY)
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
            "параметр" | "parameter" => Ok(Some(
                catalog_member_id(PV_TY, "Parameter").unwrap_or(PV_PARAM),
            )),
            _ => Err(super::stop(
                ex,
                &format!(
                    "ЗначениеПараметраНастроекКомпоновкиДанных.{name}: not supported on this client"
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
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(PV_TY, m).or_else(|| (m == PV_PARAM).then_some("Parameter"));
        if name == Some("Parameter") {
            return Ok(VmValue::Object(Rc::new(ClientDcsName {
                name: self.name.clone(),
                is_param: true,
            })));
        }
        Err(refused(
            ex,
            &format!(
                "ЗначениеПараметраНастроекКомпоновкиДанных.{}: not supported on this client",
                name.unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(
            ex,
            "ЗначениеПараметраНастроекКомпоновкиДанных: set on this client",
        ))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(
            ex,
            "ЗначениеПараметраНастроекКомпоновкиДанных: method on this client",
        ))
    }
}

struct ClientSettingsFilter {
    bridge: WeakShared,
    form: usize,
    raw: Rc<String>,
}

const FLT_TY: &str = "ОтборКомпоновкиДанных";
const FLT_GET_BY_ID: MemberId = MemberId(0);
const FLT_AVAILABLE: MemberId = MemberId(1);

impl HostObject for ClientSettingsFilter {
    fn type_id(&self) -> TypeId {
        catalog_type(FLT_TY)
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
            "получитьобъектпоидентификатору" | "getobjectbyid" => Ok(
                Some(catalog_member_id(FLT_TY, "GetObjectByID").unwrap_or(FLT_GET_BY_ID)),
            ),
            "доступныеполяотбора" | "availablefilterfields" | "filteravailablefields" => {
                Ok(Some(
                    catalog_member_id(FLT_TY, "FilterAvailableFields")
                        .or_else(|| catalog_member_id(FLT_TY, "AvailableFilterFields"))
                        .unwrap_or(FLT_AVAILABLE),
                ))
            }
            _ => Err(super::stop(
                ex,
                &format!("ОтборКомпоновкиДанных.{name}: not supported on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let is_method = catalog_member(FLT_TY, m) == Some("GetObjectByID") || m == FLT_GET_BY_ID;
        Some(if is_method {
            MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            }
        } else {
            MemberKind::Property {
                readable: true,
                writable: false,
            }
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(FLT_TY, m)
            .or_else(|| (m == FLT_AVAILABLE).then_some("FilterAvailableFields"));
        if matches!(
            name,
            Some("FilterAvailableFields" | "AvailableFilterFields")
        ) {
            return Ok(VmValue::Object(Rc::new(ClientAvailableFields {
                bridge: self.bridge.clone(),
                form: self.form,
            })));
        }
        Err(refused(
            ex,
            &format!(
                "ОтборКомпоновкиДанных.{}: not supported on this client",
                name.unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ОтборКомпоновкиДанных: set on this client"))
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        if filter_is_empty(&self.raw) {
            return Ok(Some(Str::new()));
        }
        Err(refused(
            ex,
            "ОтборКомпоновкиДанных: the string of a filter with items on this client",
        ))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let name =
            catalog_member(FLT_TY, m).or_else(|| (m == FLT_GET_BY_ID).then_some("GetObjectByID"));
        if name != Some("GetObjectByID") {
            return Err(refused(
                ex,
                &format!(
                    "ОтборКомпоновкиДанных.{}(): not supported on this client",
                    name.unwrap_or("?")
                ),
            ));
        }
        let arg = first_arg(ex, args)?;
        let Some(id) = id_text(&arg) else {
            return Ok(VmValue::Undefined);
        };
        Ok(find_filter_item(&self.raw, &id).unwrap_or(VmValue::Undefined))
    }
}

struct ClientFilterItem {
    left: String,
}

const FI_TY: &str = "ЭлементОтбораКомпоновкиДанных";
const FI_LEFT: MemberId = MemberId(0);

impl HostObject for ClientFilterItem {
    fn type_id(&self) -> TypeId {
        catalog_type(FI_TY)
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
            "левоезначение" | "leftvalue" => Ok(Some(
                catalog_member_id(FI_TY, "LeftValue").unwrap_or(FI_LEFT),
            )),
            _ => Err(super::stop(
                ex,
                &format!("ЭлементОтбораКомпоновкиДанных.{name}: not supported on this client"),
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
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(FI_TY, m).or_else(|| (m == FI_LEFT).then_some("LeftValue"));
        if name == Some("LeftValue") {
            return Ok(VmValue::Object(Rc::new(ClientDcsName {
                name: self.left.clone(),
                is_param: false,
            })));
        }
        Err(refused(
            ex,
            &format!(
                "ЭлементОтбораКомпоновкиДанных.{}: not supported on this client",
                name.unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(
            ex,
            "ЭлементОтбораКомпоновкиДанных: set on this client",
        ))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(
            ex,
            "ЭлементОтбораКомпоновкиДанных: method on this client",
        ))
    }
}

struct ClientDcsName {
    name: String,
    is_param: bool,
}

impl HostObject for ClientDcsName {
    fn type_id(&self) -> TypeId {
        catalog_type(if self.is_param {
            "ПараметрКомпоновкиДанных"
        } else {
            "ПолеКомпоновкиДанных"
        })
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
                "DCS name «{}».{name}: not supported on this client",
                self.name
            ),
            false,
        ))
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(refused(ex, "DCS name: property read"))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "DCS name: property write"))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(ex, "DCS name: method call"))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.name.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<ClientDcsName>()?;
        Some(self.is_param == o.is_param && fold_name(&self.name) == fold_name(&o.name))
    }
}

fn dcs_name_arg(v: &VmValue) -> Option<String> {
    match v {
        VmValue::Object(o) => o
            .as_any()
            .downcast_ref::<ClientDcsName>()
            .map(|n| n.name.clone()),
        VmValue::String(s) => Some(s.to_string_lossy()),
        _ => None,
    }
}

struct ClientAvailableParameters {
    bridge: WeakShared,
    form: usize,
}

const AP_TY: &str = "ДоступныеПараметрыНастроекКомпоновкиДанных";
const AP_FIND: MemberId = MemberId(0);

impl HostObject for ClientAvailableParameters {
    fn type_id(&self) -> TypeId {
        catalog_type(AP_TY)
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
            "найтипараметр" | "findparameter" => Ok(Some(
                catalog_member_id(AP_TY, "FindParameter").unwrap_or(AP_FIND),
            )),
            _ => Err(super::stop(
                ex,
                &format!("ДоступныеПараметры.{name}: not supported on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Method {
            is_function: true,
            min_args: 1,
            max_args: Some(1),
        })
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(refused(ex, "ДоступныеПараметры: property read"))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ДоступныеПараметры: property write"))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let name = catalog_member(AP_TY, m).or_else(|| (m == AP_FIND).then_some("FindParameter"));
        if name != Some("FindParameter") {
            return Err(refused(
                ex,
                &format!(
                    "ДоступныеПараметры.{}(): not supported on this client",
                    name.unwrap_or("?")
                ),
            ));
        }
        let arg = first_arg(ex, args)?;
        let Some(name) = dcs_name_arg(&arg) else {
            return Ok(VmValue::Undefined);
        };
        let target = fold_name(&name);
        let found = self.bridge.upgrade().is_some_and(|b| {
            b.borrow()
                .run_at(self.form)
                .and_then(|r| r.dcs_available())
                .is_some_and(|a| a.parameters.iter().any(|p| fold_name(p) == target))
        });
        if !found {
            return Ok(VmValue::Undefined);
        }
        Ok(VmValue::Object(Rc::new(ClientAvailableSetting {
            is_param: true,
            values: RefCell::new(None),
        })))
    }
}

struct ClientAvailableFields {
    bridge: WeakShared,
    form: usize,
}

const AF_TY: &str = "ДоступныеПоляНастроекКомпоновкиДанных";
const AF_FIND: MemberId = MemberId(0);

impl HostObject for ClientAvailableFields {
    fn type_id(&self) -> TypeId {
        catalog_type(AF_TY)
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
            "найтиполе" | "findfield" => Ok(Some(
                catalog_member_id(AF_TY, "FindField").unwrap_or(AF_FIND),
            )),
            _ => Err(super::stop(
                ex,
                &format!("ДоступныеПоляОтбора.{name}: not supported on this client"),
                false,
            )),
        }
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Method {
            is_function: true,
            min_args: 1,
            max_args: Some(1),
        })
    }
    fn get(&self, ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(refused(ex, "ДоступныеПоляОтбора: property read"))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ДоступныеПоляОтбора: property write"))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let name = catalog_member(AF_TY, m).or_else(|| (m == AF_FIND).then_some("FindField"));
        if name != Some("FindField") {
            return Err(refused(
                ex,
                &format!(
                    "ДоступныеПоляОтбора.{}(): not supported on this client",
                    name.unwrap_or("?")
                ),
            ));
        }
        let arg = first_arg(ex, args)?;
        let Some(name) = dcs_name_arg(&arg) else {
            return Ok(VmValue::Undefined);
        };
        let target = fold_name(&name);
        let found = self.bridge.upgrade().is_some_and(|b| {
            b.borrow()
                .run_at(self.form)
                .and_then(|r| r.dcs_available())
                .is_some_and(|a| a.filter_fields.iter().any(|f| fold_name(f) == target))
        });
        if !found {
            return Ok(VmValue::Undefined);
        }
        Ok(VmValue::Object(Rc::new(ClientAvailableSetting {
            is_param: false,
            values: RefCell::new(None),
        })))
    }
}

struct ClientAvailableSetting {
    is_param: bool,
    values: RefCell<Option<VmValue>>,
}

const AS_PARAM_TY: &str = "ДоступныйПараметрНастроекКомпоновкиДанных";
const AS_FIELD_TY: &str = "ДоступноеПолеНастроекКомпоновкиДанных";
const AS_VALUES: MemberId = MemberId(0);

impl ClientAvailableSetting {
    fn ty_name(&self) -> &'static str {
        if self.is_param {
            AS_PARAM_TY
        } else {
            AS_FIELD_TY
        }
    }
}

impl HostObject for ClientAvailableSetting {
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
        match &*fold_name(name) {
            "доступныезначения" | "availablevalues" => Ok(Some(
                catalog_member_id(self.ty_name(), "AvailableValues").unwrap_or(AS_VALUES),
            )),
            _ => Err(super::stop(
                ex,
                &format!("ДоступнаяНастройкаКД.{name}: not supported on this client"),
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
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let name = catalog_member(self.ty_name(), m)
            .or_else(|| (m == AS_VALUES).then_some("AvailableValues"));
        if name == Some("AvailableValues") {
            let mut slot = self.values.borrow_mut();
            if let Some(v) = slot.as_ref() {
                return Ok(v.clone());
            }
            let vl = ex.construct_by_name("СписокЗначений", &mut [])?;
            *slot = Some(vl.clone());
            return Ok(vl);
        }
        Err(refused(
            ex,
            &format!(
                "ДоступнаяНастройкаКД.{}: not supported on this client",
                name.unwrap_or("?")
            ),
        ))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(ex, "ДоступнаяНастройкаКД: property write"))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refused(ex, "ДоступнаяНастройкаКД: method call"))
    }
}
