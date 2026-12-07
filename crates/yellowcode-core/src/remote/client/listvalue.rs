use std::any::Any;
use std::rc::Rc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};

const FILTER: MemberId = MemberId(0);

pub(super) fn is_dynamic_list(raw: &str) -> bool {
    raw.contains("<dl:SettingsComposer")
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Comparison {
    field: String,
    right_type: String,
    right_id: String,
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

fn fixed_filter(raw: &str) -> Result<Vec<Comparison>, usize> {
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
    while let Some((attrs, body)) = element(tail, "dcsset:item") {
        out.push(comparison(attrs, body).ok_or(count)?);
        let past = tail.find("</dcsset:item>").map_or(tail.len(), |i| i + 14);
        tail = &tail[past..];
    }
    if out.len() == count {
        Ok(out)
    } else {
        Err(count)
    }
}

fn comparison(attrs: &str, body: &str) -> Option<Comparison> {
    if !attrs.contains("xsi:type=\"dcsset:FilterItemComparison\"") {
        return None;
    }
    let (left_attrs, field) = element(body, "dcsset:left")?;
    let (_, kind) = element(body, "dcsset:comparisonType")?;
    let (right_attrs, right_id) = element(body, "dcsset:right")?;
    let right_type = right_attrs.split("xsi:type=\"").nth(1)?.split('"').next()?;
    let children = body.matches("</dcsset:").count();
    let ok = left_attrs.contains("xsi:type=\"dcscor:Field\"")
        && kind == "Equal"
        && right_type.starts_with("cfg:")
        && right_type.contains("Ref.")
        && children == 3
        && !field.is_empty();
    ok.then(|| Comparison {
        field: field.to_string(),
        right_type: right_type.to_string(),
        right_id: right_id.to_string(),
    })
}

pub(super) fn list_value(ty: TypeId, name: &str, raw: &str) -> VmValue {
    VmValue::Object(Rc::new(DynamicList {
        ty,
        name: name.to_string(),
        filter: fixed_filter(raw),
    }))
}

struct DynamicList {
    ty: TypeId,
    name: String,
    filter: Result<Vec<Comparison>, usize>,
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
                    "{}.Отбор with {n} items of the fixed filter other than a field equal to a reference: not looked into on this client (not observed)",
                    self.name
                ),
            )),
            Ok(items) => Ok(VmValue::Object(Rc::new(Filter {
                ty: self.ty,
                path: format!("{}.Отбор", self.name),
                items: Rc::new(items.clone()),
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
    items: Rc<Vec<Comparison>>,
    of_items: bool,
}

const ITEMS: MemberId = MemberId(0);
const COUNT: MemberId = MemberId(1);

impl Filter {
    fn item(&self, ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        match self.items.get(i) {
            Some(c) => Ok(VmValue::Object(Rc::new(Item {
                server: self.ty,
                path: format!("{}[{i}]", self.path),
                c: c.clone(),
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
        match (self.of_items, &*fold_name(name)) {
            (false, "элементы" | "items") => Ok(Some(ITEMS)),
            (true, "количество" | "count") => Ok(Some(COUNT)),
            _ => Err(super::stop(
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
        Some(if m == COUNT {
            MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }
        } else {
            MemberKind::Property {
                readable: true,
                writable: false,
            }
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Ok(VmValue::Object(Rc::new(Filter {
            ty: self.ty,
            path: format!("{}.Элементы", self.path),
            items: self.items.clone(),
            of_items: true,
        })))
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(
            ex,
            &format!("{}: set on this client (not implemented)", self.path),
        ))
    }
    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Ok(VmValue::Number(bsl_prim::Number::from_i64(
            self.items.len() as i64,
        )))
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        self.of_items.then_some(self.items.len())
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

struct Item {
    server: TypeId,
    path: String,
    c: Comparison,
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
            "левоезначение" | "leftvalue" => Some("LeftValue"),
            "видсравнения" | "comparisontype" => Some("ComparisonType"),
            "правоезначение" | "rightvalue" => Some("RightValue"),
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
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        match item_property(m) {
            Some("LeftValue") => Ok(VmValue::Object(Rc::new(Field {
                name: self.c.field.clone(),
            }))),
            Some("ComparisonType") => platform_catalog::catalog()
                .find_type("ВидСравненияКомпоновкиДанных")
                .and_then(|t| {
                    bsl_stdlib::enums::enum_value(t, "Равно")
                        .or_else(|| bsl_stdlib::enums::client_enum_value(t, "Равно"))
                })
                .ok_or_else(|| {
                    refused(
                        ex,
                        &format!("{}.ВидСравнения: not on this client", self.path),
                    )
                }),
            Some("RightValue") => {
                let made = onec_client::TypeName::parse(&self.c.right_type)
                    .zip(onec_client::Uuid::parse(&self.c.right_id).ok())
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
                            "{}.ПравоеЗначение of {} {}: not a reference (not observed)",
                            self.path, self.c.right_type, self.c.right_id
                        ),
                    )),
                }
            }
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
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(refused(
            ex,
            &format!(
                "{}: set on this client (not implemented: the filter is fixed)",
                self.path
            ),
        ))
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
}
