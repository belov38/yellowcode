use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use appobj::Application;
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    TypeId, TypeImpl, Value,
};
use md_model::MdKind;
use platform_catalog::{TypeIdx, catalog};

use super::call::write_typed;
use super::query::QueryError;
use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI};
use super::xml::{PROLOG, escape};

const NS_APP: &str = "http://v8.1c.ru/8.2/managed-application/core";
const NS_UI: &str = "http://v8.1c.ru/8.1/data/ui";

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            c => out.push(c),
        }
    }
}

pub const REQUEST_ID_SLOT: &str = "\u{1}requestId\u{1}";

const END_MARKER: &str = "136e4379-7a46-422d-9bb4-7304477f9d84";

const RESULT_TYPE: &str = "РезультатГлобальногоПоиска";
const ITEM_TYPE: &str = "ЭлементРезультатаГлобальногоПоиска";
const ACTIONS_TYPE: &str = "КоллекцияДействийЭлементаРезультатаГлобальногоПоиска";
const ACTION_TYPE: &str = "ДействиеЭлементаРезультатаГлобальногоПоиска";

fn type_idx(name: &str) -> Option<TypeIdx> {
    catalog().find_type(name)
}

fn type_id(name: &str) -> TypeId {
    type_idx(name).map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn member(ty: &str, m: MemberId) -> Option<(bool, &'static str, &'static str)> {
    let info = catalog().type_info(type_idx(ty)?);
    let k = usize::try_from(m.0).ok()?;
    match k.checked_sub(info.properties.len()) {
        None => info
            .properties
            .get(k)
            .map(|p| (false, p.name_ru.as_str(), p.name_en.as_str())),
        Some(j) => info
            .methods
            .get(j)
            .map(|x| (true, x.name_ru.as_str(), x.name_en.as_str())),
    }
}

fn refused(ty: &str, m: MemberId) -> bsl_vm::CallError {
    let name = member(ty, m).map_or("?", |(_, ru, _)| ru);
    HostError::not_implemented(ty, name).into()
}

fn arg(ex: &mut Execution, args: &[Arg], i: usize) -> Result<Value, Exception> {
    match args.get(i) {
        Some(Arg::Val(v)) => Ok(v.clone()),
        Some(Arg::Place(p)) => p.clone().get(ex),
        Some(Arg::Omitted) | None => Ok(Value::Undefined),
    }
}

#[derive(Clone)]
struct ActionData {
    value: Value,
    text: Value,
    picture: Value,
}

struct SearchItemAction {
    data: RefCell<ActionData>,
}

impl HostObject for SearchItemAction {
    fn type_id(&self) -> TypeId {
        type_id(ACTION_TYPE)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let d = self.data.borrow();
        match member(ACTION_TYPE, m) {
            Some((false, _, "Value")) => Ok(d.value.clone()),
            Some((false, _, "Text")) => Ok(d.text.clone()),
            Some((false, _, "Picture")) => Ok(d.picture.clone()),
            _ => Err(refused(ACTION_TYPE, m)),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let mut d = self.data.borrow_mut();
        match member(ACTION_TYPE, m) {
            Some((false, _, "Value")) => d.value = v,
            Some((false, _, "Text")) => d.text = v,
            Some((false, _, "Picture")) => d.picture = v,
            _ => return Err(refused(ACTION_TYPE, m)),
        }
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refused(ACTION_TYPE, m))
    }
}

struct SearchItemActions {
    items: RefCell<Vec<Rc<SearchItemAction>>>,
}

impl HostObject for SearchItemActions {
    fn type_id(&self) -> TypeId {
        type_id(ACTIONS_TYPE)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refused(ACTIONS_TYPE, m))
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refused(ACTIONS_TYPE, m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(ACTIONS_TYPE, m) {
            Some((true, _, "Add")) => {
                let value = arg(ex, args, 0)?;
                let text = arg(ex, args, 1)?;
                let picture = arg(ex, args, 2)?;
                let act = Rc::new(SearchItemAction {
                    data: RefCell::new(ActionData {
                        value,
                        text,
                        picture,
                    }),
                });
                self.items.borrow_mut().push(act.clone());
                Ok(Value::Object(act as ObjRef))
            }
            Some((true, _, "Count")) => Ok(Value::from(self.items.borrow().len() as i64)),
            Some((true, _, "Clear")) => {
                self.items.borrow_mut().clear();
                Ok(Value::Undefined)
            }
            _ => Err(refused(ACTIONS_TYPE, m)),
        }
    }
}

struct ItemData {
    value: Value,
    presentation: Value,
    picture: Value,
    description: Value,
    actions: Rc<SearchItemActions>,
}

struct SearchResultItem {
    data: RefCell<ItemData>,
}

impl SearchResultItem {
    fn new(value: Value, presentation: Value, picture: Value, description: Value) -> Rc<Self> {
        Rc::new(Self {
            data: RefCell::new(ItemData {
                value,
                presentation,
                picture,
                description,
                actions: Rc::new(SearchItemActions {
                    items: RefCell::new(Vec::new()),
                }),
            }),
        })
    }
}

impl HostObject for SearchResultItem {
    fn type_id(&self) -> TypeId {
        type_id(ITEM_TYPE)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let d = self.data.borrow();
        match member(ITEM_TYPE, m) {
            Some((false, _, "Value")) => Ok(d.value.clone()),
            Some((false, _, "Presentation")) => Ok(d.presentation.clone()),
            Some((false, _, "Picture")) => Ok(d.picture.clone()),
            Some((false, _, "Description")) => Ok(d.description.clone()),
            Some((false, _, "Actions")) => Ok(Value::Object(d.actions.clone() as ObjRef)),
            _ => Err(refused(ITEM_TYPE, m)),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let mut d = self.data.borrow_mut();
        match member(ITEM_TYPE, m) {
            Some((false, _, "Value")) => d.value = v,
            Some((false, _, "Presentation")) => d.presentation = v,
            Some((false, _, "Picture")) => d.picture = v,
            Some((false, _, "Description")) => d.description = v,
            _ => return Err(refused(ITEM_TYPE, m)),
        }
        Ok(())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refused(ITEM_TYPE, m))
    }
}

struct SearchResult {
    items: RefCell<Vec<Rc<SearchResultItem>>>,
}

impl SearchResult {
    fn new() -> Rc<Self> {
        Rc::new(Self {
            items: RefCell::new(Vec::new()),
        })
    }
}

impl HostObject for SearchResult {
    fn type_id(&self) -> TypeId {
        type_id(RESULT_TYPE)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refused(RESULT_TYPE, m))
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refused(RESULT_TYPE, m))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(RESULT_TYPE, m) {
            Some((true, _, "Add")) => {
                let first = arg(ex, args, 0)?;
                let item = if args.len() == 1
                    && let Some(obj) = first.as_object()
                    && let Some(existing) = obj.as_any().downcast_ref::<SearchResultItem>()
                {
                    let d = existing.data.borrow();
                    Rc::new(SearchResultItem {
                        data: RefCell::new(ItemData {
                            value: d.value.clone(),
                            presentation: d.presentation.clone(),
                            picture: d.picture.clone(),
                            description: d.description.clone(),
                            actions: d.actions.clone(),
                        }),
                    })
                } else {
                    let presentation = arg(ex, args, 1)?;
                    let picture = arg(ex, args, 2)?;
                    let description = arg(ex, args, 3)?;
                    SearchResultItem::new(first, presentation, picture, description)
                };
                self.items.borrow_mut().push(item.clone());
                Ok(Value::Object(item as ObjRef))
            }
            Some((true, _, "Count")) => Ok(Value::from(self.items.borrow().len() as i64)),
            Some((true, _, "Get")) => {
                let idx = match arg(ex, args, 0)? {
                    Value::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
                    _ => None,
                };
                let items = self.items.borrow();
                match idx.and_then(|i| items.get(i)) {
                    Some(it) => Ok(Value::Object(it.clone() as ObjRef)),
                    None => {
                        Err(HostError::key(bsl_stdlib::bind::msg::PROPERTY_VALUE_MISMATCH).into())
                    }
                }
            }
            Some((true, _, "Clear")) => {
                self.items.borrow_mut().clear();
                Ok(Value::Undefined)
            }
            _ => Err(refused(RESULT_TYPE, m)),
        }
    }
}

pub(crate) fn register(reg: &mut Registry) {
    if let Some(t) = type_idx(RESULT_TYPE) {
        reg.replace_type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|_ex: &mut Execution, _args: &mut [Arg]| {
                    Ok(Value::Object(SearchResult::new() as ObjRef))
                })),
            },
        );
    }
    if let Some(t) = type_idx(ITEM_TYPE) {
        reg.replace_type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|ex: &mut Execution, args: &mut [Arg]| {
                    let value = arg(ex, args, 0)?;
                    let presentation = arg(ex, args, 1)?;
                    let picture = arg(ex, args, 2)?;
                    let description = arg(ex, args, 3)?;
                    Ok(Value::Object(SearchResultItem::new(
                        value,
                        presentation,
                        picture,
                        description,
                    ) as ObjRef))
                })),
            },
        );
    }
}

fn replica_refusal(e: &Exception) -> bool {
    let Exception::Catchable(i) = e else {
        return true;
    };
    let mut cur = Some(i.clone());
    while let Some(x) = cur {
        if x.description
            .to_string_lossy()
            .contains("Не реализовано в реплике")
        {
            return true;
        }
        cur = x.cause.clone();
    }
    false
}

fn code(e: Exception) -> QueryError {
    QueryError::Code(crate::proto::exc_text(&e))
}

fn parse_xml(body: &[u8]) -> Result<String, QueryError> {
    let text =
        String::from_utf8(body.to_vec()).map_err(|e| QueryError::Request(format!("utf-8: {e}")))?;
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

fn presentation_fmt(ex: &mut Execution, v: &Value) -> Result<String, QueryError> {
    match v {
        Value::Undefined => Ok(String::new()),
        Value::String(s) => {
            let mut out = String::new();
            for c in s.to_string_lossy().chars() {
                match c {
                    '<' => out.push_str("<<"),
                    '>' => out.push_str(">>"),
                    _ => out.push(c),
                }
            }
            Ok(out)
        }
        _ if super::query::is_of(v, "ФорматированнаяСтрока") => {
            let w = ex.construct_by_name("ЗаписьXML", &mut []).map_err(code)?;
            ex.call_method(&w, "УстановитьСтроку", &mut [], false)
                .map_err(code)?;
            let ser = ex.global_property("СериализаторXDTO").map_err(code)?;
            ex.call_method(
                &ser,
                "ЗаписатьXML",
                &mut [Arg::Val(w.clone()), Arg::Val(v.clone())],
                false,
            )
            .map_err(code)?;
            let xml = match ex.call_method(&w, "Закрыть", &mut [], true).map_err(code)? {
                Value::String(s) => s.to_string_lossy(),
                _ => String::new(),
            };
            let doc = roxmltree::Document::parse(&xml)
                .map_err(|e| QueryError::Unobserved(format!("FormattedString XDTO: {e}")))?;
            Ok(doc.root_element().text().unwrap_or("").to_string())
        }
        _ => match ex
            .call_global("Строка", &mut [Arg::Val(v.clone())])
            .map_err(code)?
        {
            Value::String(s) => Ok(s.to_string_lossy()),
            _ => Ok(String::new()),
        },
    }
}

fn write_picture(out: &mut String, ex: &mut Execution, cfg: &md_model::Configuration, v: &Value) {
    if matches!(v, Value::Undefined) || !super::query::is_of(v, "Картинка") {
        out.push_str("<app:picture t=\"false\"/>");
        return;
    }
    let name = ex
        .call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])
        .ok()
        .and_then(|val| match val {
            Value::String(s) => Some(s.to_string_lossy()),
            _ => None,
        })
        .and_then(|text| {
            let flat: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            let guid = flat
                .split_once("{4,1,{0,")
                .and_then(|(_, r)| r.split_once('}'))
                .map(|(g, _)| g.trim().to_lowercase())?;
            cfg.of_kind(MdKind::CommonPicture)
                .find(|o| o.id.to_string() == guid)
                .map(|o| o.name.clone())
                .or_else(|| {
                    let g = brace::Guid::parse(&guid)?;
                    appobj::std_picture_name(g.as_bytes())
                })
        });
    match name {
        Some(n) => {
            out.push_str(&format!("<app:picture t=\"false\" ref=\"{{{NS_UI}}}"));
            escape(&n, out);
            out.push_str("\"/>");
        }
        None => out.push_str("<app:picture t=\"false\"/>"),
    }
}

fn write_sentinel(out: &mut String, kind: Option<&str>, req_id: &str) {
    out.push_str("<app:item");
    if let Some(t) = kind {
        out.push_str(" type=\"");
        escape(t, out);
        out.push('"');
    }
    out.push_str(" requestId=\"");
    escape(req_id, out);
    out.push_str(&format!(
        "\"><app:value xsi:type=\"v8:UUID\">{END_MARKER}</app:value></app:item>"
    ));
}

pub fn query_answer() -> String {
    format!(
        "{PROLOG}<response xmlns=\"{NS_WS}\" xmlns:app=\"{NS_APP}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" more=\"true\"/>"
    )
}

pub(crate) fn query(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
) -> Result<(String, String), QueryError> {
    query_with(app, ex, body, "", 1)
}

pub fn query_with(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    functions_menu: &str,
    ends: usize,
) -> Result<(String, String), QueryError> {
    let text = parse_xml(body)?;
    let doc = roxmltree::Document::parse(&text)
        .map_err(|e| QueryError::Request(format!("gsQuery: {e}")))?;
    let root = doc.root_element();
    let pattern = root.attribute("pattern").unwrap_or("").to_string();
    let id = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "id")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| QueryError::Request("gsQuery: missing app:id".into()))?
        .to_string();

    let cfg = &app.model().config;
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:app=\"{NS_APP}\" xmlns:cfg=\"{NS_CFG}\" \
xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\">"
    ));

    for item in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let req_id = item
            .attribute("requestId")
            .ok_or_else(|| QueryError::Request("gsQuery: item without requestId".into()))?;
        if let Some(kind) = item.attribute("type") {
            if kind == "FunctionsMenu" {
                let mut rid = String::new();
                escape(req_id, &mut rid);
                out.push_str(&functions_menu.replace(REQUEST_ID_SLOT, &rid));
            }
            for _ in 0..ends {
                write_sentinel(&mut out, Some(kind), req_id);
            }
            continue;
        }
        let (Some(module), Some(method)) = (item.attribute("module"), item.attribute("method"))
        else {
            return Err(QueryError::Unobserved(format!(
                "gsQuery: item {req_id} without type or module/method"
            )));
        };
        if item.attribute("async") != Some("true") {
            return Err(QueryError::Unobserved(format!(
                "gsQuery: synchronous server handler {module}.{method}"
            )));
        }
        let mref = app
            .modules()
            .module_ref(&format!("ОбщийМодуль.{module}.Модуль"))
            .or_else(|| app.modules().module_ref(&format!("ОбщийМодуль.{module}")))
            .or_else(|| app.modules().module_ref(module));
        let m = match mref {
            Some(mref) => Some(ex.module_value(mref).map_err(code)?),
            None => None,
        };
        let Some(m) = m.filter(|m| match m {
            Value::Object(o) => o.find_member(method).is_some(),
            _ => false,
        }) else {
            for _ in 0..ends {
                write_sentinel(&mut out, None, req_id);
            }
            continue;
        };
        let result = SearchResult::new();
        let mut args = vec![
            Arg::Val(Value::from(pattern.as_str())),
            Arg::Val(Value::Object(result.clone() as ObjRef)),
            Arg::Val(Value::Undefined),
        ];
        if let Err(e) = ex.call_method(&m, method, &mut args, false) {
            if replica_refusal(&e) {
                return Err(code(e));
            }
            for _ in 0..ends {
                write_sentinel(&mut out, None, req_id);
            }
            continue;
        }

        let entries: Vec<Rc<SearchResultItem>> = result.items.borrow().clone();
        for entry in entries {
            let (val, pres, pic) = {
                let d = entry.data.borrow();
                (d.value.clone(), d.presentation.clone(), d.picture.clone())
            };
            let fmt = presentation_fmt(ex, &pres)?;
            out.push_str("<app:item requestId=\"");
            escape(req_id, &mut out);
            out.push_str("\"><app:presentationFmt>");
            escape_text(&fmt, &mut out);
            out.push_str("</app:presentationFmt>");
            write_typed(&mut out, ex, cfg, "app:value", &val, 2)?;
            write_picture(&mut out, ex, cfg, &pic);
            out.push_str("</app:item>");
        }
        for _ in 0..ends {
            write_sentinel(&mut out, None, req_id);
        }
    }

    out.push_str("</response>");
    Ok((id, out))
}

pub fn fetch_id(body: &[u8]) -> Result<String, QueryError> {
    let text = parse_xml(body)?;
    let doc = roxmltree::Document::parse(&text)
        .map_err(|e| QueryError::Request(format!("gsFetch: {e}")))?;
    doc.root_element()
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "id")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| QueryError::Request("gsFetch: missing app:id".into()))
}
