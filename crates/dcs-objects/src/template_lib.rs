use crate::appearance::Template;
use bsl_prim::fold_name;
use bsl_stdlib::bind::{arg_i64, arg_value, msg, type_mismatch};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, Lang, MemberId, MemberKind,
    Registry, TypeId, Value,
};
use platform_catalog::{TypeIdx, catalog};
use std::any::Any;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

const PROPERTY_RU: &str = "БиблиотекаМакетовОформленияКомпоновкиДанных";
const ITEM_RU: &str = "ЭлементБиблиотекиМакетовОформленияКомпоновкиДанных";

const PLATFORM: [(&str, &str, &str, &str); 8] = [
    (
        "БезОформления",
        "None",
        "Без оформления",
        "Without appearance",
    ),
    ("Основной", "Main", "Основной", "Main"),
    ("Яркий", "Gaudy", "Яркий", "Gaudy"),
    ("Море", "Sea", "Море", "Sea"),
    ("Арктика", "Arctic", "Арктика", "Arctic"),
    ("Зеленый", "Green", "Зеленый", "Green"),
    ("Античный", "Antique", "Античный", "Antique"),
    ("Сумерки", "Twilight", "Сумерки", "Twilight"),
];

const NAMED_BASE: u32 = 0x4000_0000;

pub struct OwnTemplate {
    pub name: String,
    pub presentation: String,
    pub body: Arc<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>,
}

struct Entry {
    name: String,
    body: Option<Body>,
    en: Option<&'static str>,
    presentation: [String; 2],
}

struct Body {
    read: Arc<dyn Fn() -> Result<Vec<u8>, String> + Send + Sync>,
    template: OnceLock<Result<Arc<Template>, String>>,
}

pub(crate) fn own_template(ex: &mut Execution, name: &str) -> CallResult<Option<Arc<Template>>> {
    if !ex.runtime().has_global_prop(PROPERTY_RU) {
        return Ok(None);
    }
    let library = ex.global_property(PROPERTY_RU)?;
    let shared = library
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<Library>())
        .map(|l| l.0.clone());
    let Some(shared) = shared else {
        return Ok(None);
    };
    let Some(body) = shared
        .entries
        .iter()
        .find(|e| e.body.is_some() && e.name == name)
        .and_then(|e| e.body.as_ref())
    else {
        return Ok(None);
    };
    body.template
        .get_or_init(|| {
            let bytes = (body.read)()?;
            let text = String::from_utf8_lossy(
                bytes
                    .strip_prefix(b"\xEF\xBB\xBF".as_slice())
                    .unwrap_or(&bytes),
            );
            crate::appearance::from_xml(name, &text).map(Arc::new)
        })
        .clone()
        .map(Some)
        .map_err(|w| crate::compose::no(&w))
}

struct Shared {
    library: TypeIdx,
    item: TypeIdx,
    entries: Vec<Entry>,
}

impl Shared {
    fn find(&self, name: &str) -> Option<usize> {
        let key = fold_name(name);
        self.entries
            .iter()
            .position(|e| fold_name(&e.name) == key || e.en.is_some_and(|en| fold_name(en) == key))
    }
}

pub fn register_library(reg: &mut Registry, own: Result<Vec<OwnTemplate>, String>) {
    let c = catalog();
    let (Some(property), Some(library), Some(item)) = (
        c.find_global_property(PROPERTY_RU),
        c.find_type(PROPERTY_RU),
        c.find_type(ITEM_RU),
    ) else {
        return;
    };
    let own = match own {
        Ok(own) => own,
        Err(why) => {
            reg.global_prop(
                &property.name_ru,
                &property.name_en,
                Arc::new(move |_| {
                    Err(HostError::not_implemented(
                        "Глобальный контекст",
                        &format!("{PROPERTY_RU}: {why}"),
                    )
                    .into())
                }),
            );
            return;
        }
    };
    let platform = PLATFORM.iter().map(|(ru, en, ru_text, en_text)| Entry {
        name: (*ru).to_string(),
        body: None,
        en: Some(en),
        presentation: [(*ru_text).to_string(), (*en_text).to_string()],
    });
    let own = own.into_iter().map(|t| Entry {
        name: t.name,
        body: Some(Body {
            read: t.body,
            template: OnceLock::new(),
        }),
        en: None,
        presentation: [t.presentation.clone(), t.presentation],
    });
    let shared = Arc::new(Shared {
        library,
        item,
        entries: platform.chain(own).collect(),
    });
    reg.global_prop(
        &property.name_ru,
        &property.name_en,
        Arc::new(move |_| Ok(Value::Object(Rc::new(Library(shared.clone()))))),
    );
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_en.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_en.as_str())
    }
}

fn refuse(t: TypeIdx, what: &str) -> CallError {
    HostError::not_implemented(&catalog().type_info(t).name_ru, what).into()
}

struct Library(Arc<Shared>);

impl Library {
    fn item(&self, i: usize) -> Option<Value> {
        self.0.entries.get(i)?;
        Some(Value::Object(Rc::new(Item {
            shared: self.0.clone(),
            index: i,
        })))
    }
}

impl HostObject for Library {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.0.library)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let i = u32::try_from(self.0.find(name)?).ok()?;
        Some(MemberId(NAMED_BASE.checked_add(i)?))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m.0 >= NAMED_BASE).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let index = match m.0.checked_sub(NAMED_BASE) {
            Some(i) => usize::try_from(i).ok(),
            None => self.0.find(member(self.0.library, m, false)),
        };
        index
            .and_then(|i| self.item(i))
            .ok_or_else(|| refuse(self.0.library, member(self.0.library, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(self.0.library, member(self.0.library, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(self.0.library, m, true) {
            "Count" => Ok(Value::from(
                i64::try_from(self.0.entries.len()).unwrap_or(i64::MAX),
            )),
            "Get" => {
                let v = arg_value(ex, args.first())?;
                if !matches!(v, Value::Number(_)) {
                    return Err(type_mismatch(1).into());
                }
                let i = arg_i64(ex, Some(&Arg::Val(v)), 1)?;
                usize::try_from(i)
                    .ok()
                    .and_then(|i| self.item(i))
                    .ok_or_else(|| HostError::key(msg::RANGE).into())
            }
            "Find" => Ok(match arg_value(ex, args.first())? {
                Value::String(name) => self
                    .0
                    .find(&name.to_string_lossy())
                    .and_then(|i| self.item(i))
                    .unwrap_or(Value::Undefined),
                _ => Value::Undefined,
            }),
            "IndexOf" => {
                let v = arg_value(ex, args.first())?;
                let index = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<Item>())
                    .map(|item| item.index);
                match index {
                    Some(i) => Ok(Value::from(i64::try_from(i).unwrap_or(i64::MAX))),
                    None => Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()),
                }
            }
            other => Err(refuse(self.0.library, other)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        match key {
            Value::String(name) => {
                let name = name.to_string_lossy();
                self.0
                    .find(&name)
                    .and_then(|i| self.item(i))
                    .ok_or_else(|| {
                        HostError::key(msg::PROP_NOT_FOUND)
                            .with_arg(name)
                            .raw()
                            .into()
                    })
            }
            Value::Number(_) => {
                let i = arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?;
                usize::try_from(i)
                    .ok()
                    .and_then(|i| self.item(i))
                    .ok_or_else(|| HostError::key(msg::INDEX_OFFBOUND).into())
            }
            _ => Err(refuse(self.0.library, "[индекс не числом и не строкой]")),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from(PROPERTY_RU)))
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.0.entries.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i)
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }
}

struct Item {
    shared: Arc<Shared>,
    index: usize,
}

impl HostObject for Item {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.shared.item)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let what = member(self.shared.item, m, false);
        let entry = self
            .shared
            .entries
            .get(self.index)
            .ok_or_else(|| refuse(self.shared.item, what))?;
        match what {
            "Name" => Ok(Value::from(entry.name.as_str())),
            "Presentation" => {
                let [ru, en] = &entry.presentation;
                Ok(Value::from(match ex.env().interface_language() {
                    Lang::Ru => ru.as_str(),
                    Lang::En => en.as_str(),
                }))
            }
            other => Err(refuse(self.shared.item, other)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(self.shared.item, member(self.shared.item, m, false)))
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(self.shared.item, member(self.shared.item, m, true)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<bsl_prim::Str>> {
        Ok(Some(bsl_prim::Str::from(ITEM_RU)))
    }
    fn boost_hash(&self) -> Option<i32> {
        i32::try_from(self.index).ok()
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(
            other
                .as_any()
                .downcast_ref::<Item>()
                .is_some_and(|o| o.index == self.index && Arc::ptr_eq(&o.shared, &self.shared)),
        )
    }
}
