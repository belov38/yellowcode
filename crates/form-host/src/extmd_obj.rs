use std::any::Any;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use bsl_compiler::CompiledModule;
use bsl_prim::{BslDate, Str, fold_name};
use bsl_syntax::ast::MethodKind;
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    ModuleContext, ModuleInstanceRef, ObjRef, TypeId, Value,
};
use md_model::{ChildTag, TypeDescription};

use crate::names::same;
use crate::proto::extmd::{ExtMdKind, LoadedExtMd};

const M_COMPOSER: MemberId = MemberId(1);
const M_SCHEMA: MemberId = MemberId(2);
const M_USED_FILE: MemberId = MemberId(3);
const M_METADATA: MemberId = MemberId(4);
const M_GET_TEMPLATE: MemberId = MemberId(5);
const ATTR_BASE: u32 = 1000;
const METHOD_BASE: u32 = 10_000;

#[derive(Clone, Debug)]
struct ExportedMethod {
    name: String,
    is_function: bool,
    min_args: u16,
    max_args: u16,
}

pub struct ExternalReportObject {
    ext: Arc<LoadedExtMd>,
    attrs: RefCell<Vec<(String, Value)>>,
    composer: RefCell<Value>,
    schema: RefCell<Option<Value>>,
    module_code: Option<Arc<CompiledModule>>,
    module_inst: RefCell<Option<ModuleInstanceRef>>,
    exported_methods: Vec<ExportedMethod>,
    me: RefCell<Weak<ExternalReportObject>>,
}

impl ExternalReportObject {
    pub fn create(
        ex: &mut Execution,
        ext: Arc<LoadedExtMd>,
        module_code: Option<Arc<CompiledModule>>,
    ) -> Result<Value, Exception> {
        let mut attrs = Vec::new();
        for ch in &ext.object.children {
            if ch.tag == ChildTag::Attribute {
                let v = default_for_type(ex, ch.type_desc())?;
                attrs.push((ch.name.clone(), v));
            }
        }

        let (schema_val, composer_val) = if ext.kind == ExtMdKind::Report {
            let schema = match &ext.main_dcs_xml {
                Some(xml) => {
                    Some(dcs_objects::schema_from_xml(ex, xml).map_err(|e| ex.call_error(e))?)
                }
                None => None,
            };
            let composer = ex.construct_by_name("КомпоновщикНастроекКомпоновкиДанных", &mut [])?;
            if let Some(ref sch) = schema {
                let src = ex.construct_by_name(
                    "ИсточникДоступныхНастроекКомпоновкиДанных",
                    &mut [Arg::Val(sch.clone())],
                )?;
                let _ = ex.call_method(&composer, "Инициализировать", &mut [Arg::Val(src)], false);
                if let Ok(variants) = ex.get_member(sch, "ВариантыНастроек")
                    && let Ok(first) = ex.call_method(
                        &variants,
                        "Получить",
                        &mut [Arg::Val(Value::from(0i64))],
                        true,
                    )
                    && let Ok(settings) = ex.get_member(&first, "Настройки")
                {
                    let _ = ex.call_method(
                        &composer,
                        "ЗагрузитьНастройки",
                        &mut [Arg::Val(settings)],
                        false,
                    );
                }
            }
            (schema, composer)
        } else {
            (None, Value::Undefined)
        };

        let exported_methods = match &module_code {
            Some(compiled) => compiled
                .methods
                .iter()
                .filter(|m| m.export && !m.callable_only)
                .map(|m| {
                    let min_args = m
                        .params
                        .iter()
                        .filter(|p| p.default.is_none())
                        .count()
                        .min(u16::MAX as usize) as u16;
                    let max_args = m.params.len().min(u16::MAX as usize) as u16;
                    ExportedMethod {
                        name: m.name.name.to_string(),
                        is_function: m.kind == MethodKind::Function,
                        min_args,
                        max_args,
                    }
                })
                .collect(),
            None => Vec::new(),
        };

        let obj = Rc::new(ExternalReportObject {
            ext,
            attrs: RefCell::new(attrs),
            composer: RefCell::new(composer_val),
            schema: RefCell::new(schema_val),
            module_code,
            module_inst: RefCell::new(None),
            exported_methods,
            me: RefCell::new(Weak::new()),
        });
        *obj.me.borrow_mut() = Rc::downgrade(&obj);

        if let Some(compiled) = &obj.module_code {
            let ctx_obj: ObjRef = obj.clone();
            let inst = ex.instantiate(compiled, ModuleContext::Object(ctx_obj))?;
            *obj.module_inst.borrow_mut() = Some(inst);
        }

        Ok(Value::Object(obj))
    }

    pub fn applied_name_ru(&self) -> String {
        match self.ext.kind {
            ExtMdKind::Report => format!("ОтчетОбъект.{}", self.ext.name),
            ExtMdKind::DataProcessor => format!("ОбработкаОбъект.{}", self.ext.name),
        }
    }

    pub fn report_type_id_string(&self) -> Option<String> {
        if self.ext.kind != ExtMdKind::Report {
            return None;
        }
        let guid = self
            .ext
            .object
            .generated_types
            .iter()
            .find(|g| g.category == "Object")
            .map(|g| g.type_id)
            .unwrap_or(self.ext.object_id);
        Some(guid.to_string())
    }

    fn get_template(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let name_val = crate::args::value(ex, args, 0).map_err(CallError::Exc)?;
        if matches!(name_val, Value::Undefined) {
            return Err(
                HostError::not_implemented("ПолучитьМакет", "не передано имя макета").into(),
            );
        }
        let name = ex
            .present(&name_val)
            .map_err(CallError::Exc)?
            .to_string_lossy();
        let Some(tpl) = self
            .ext
            .templates
            .iter()
            .find(|t| fold_name(&t.name) == fold_name(&name))
        else {
            return Err(HostError::not_implemented(
                "ПолучитьМакет",
                &format!("макет \"{name}\" не найден во внешнем отчете"),
            )
            .into());
        };
        if tpl.kind == Some(mdconf::templates::TemplateType::DataCompositionSchema)
            && let Some((_, xml)) = tpl.files.iter().find(|(n, _)| n == "Template.xml")
        {
            return dcs_objects::schema_from_xml(ex, xml);
        }
        if tpl.kind == Some(mdconf::templates::TemplateType::TextDocument) {
            let doc = ex
                .construct_by_name("ТекстовыйДокумент", &mut [])
                .map_err(CallError::Exc)?;
            if let Some((_, txt)) = tpl.files.iter().find(|(n, _)| n == "Template.txt") {
                let s = String::from_utf8_lossy(txt);
                let s = s.strip_prefix('\u{feff}').unwrap_or(&s);
                ex.call_method(
                    &doc,
                    "УстановитьТекст",
                    &mut [Arg::Val(Value::from(s))],
                    false,
                )
                .map_err(CallError::Exc)?;
            }
            return Ok(doc);
        }
        Err(HostError::not_implemented(
            "ПолучитьМакет",
            &format!("макет \"{name}\" неподдерживаемого вида {:?}", tpl.kind),
        )
        .into())
    }
}

impl HostObject for ExternalReportObject {
    fn type_id(&self) -> TypeId {
        TypeId::UNDEFINED
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn property_names(&self, _ex: &mut Execution, _retained: u64) -> CallResult<Option<Vec<Str>>> {
        let mut out = Vec::new();
        if self.ext.kind == ExtMdKind::Report {
            out.push(Str::from("КомпоновщикНастроек"));
        }
        for (name, _) in self.attrs.borrow().iter() {
            out.push(Str::from(name.as_str()));
        }
        Ok(Some(out))
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if self.ext.kind == ExtMdKind::Report
            && (same(name, "КомпоновщикНастроек") || same(name, "SettingsComposer"))
        {
            return Some(M_COMPOSER);
        }
        if self.ext.kind == ExtMdKind::Report
            && (same(name, "СхемаКомпоновкиДанных") || same(name, "DataCompositionSchema"))
        {
            return Some(M_SCHEMA);
        }
        if same(name, "ИспользуемоеИмяФайла") || same(name, "UsedFileName") {
            return Some(M_USED_FILE);
        }
        if same(name, "Метаданные") || same(name, "Metadata") {
            return Some(M_METADATA);
        }
        if same(name, "ПолучитьМакет") || same(name, "GetTemplate") {
            return Some(M_GET_TEMPLATE);
        }
        if let Some(i) = self.attrs.borrow().iter().position(|(n, _)| same(n, name)) {
            return Some(MemberId(ATTR_BASE + i as u32));
        }
        if let Some(i) = self
            .exported_methods
            .iter()
            .position(|m| same(&m.name, name))
        {
            return Some(MemberId(METHOD_BASE + i as u32));
        }
        None
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match m {
            M_COMPOSER => Some(MemberKind::Property {
                readable: true,
                writable: true,
            }),
            M_SCHEMA | M_USED_FILE => Some(MemberKind::Property {
                readable: true,
                writable: false,
            }),
            M_METADATA => Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }),
            M_GET_TEMPLATE => Some(MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            }),
            MemberId(id) if (ATTR_BASE..METHOD_BASE).contains(&id) => Some(MemberKind::Property {
                readable: true,
                writable: true,
            }),
            MemberId(id) if id >= METHOD_BASE => {
                let idx = (id - METHOD_BASE) as usize;
                let em = self.exported_methods.get(idx)?;
                Some(MemberKind::Method {
                    is_function: em.is_function,
                    min_args: em.min_args,
                    max_args: Some(em.max_args),
                })
            }
            _ => None,
        }
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match m {
            M_COMPOSER => Ok(self.composer.borrow().clone()),
            M_SCHEMA => Ok(self.schema.borrow().clone().unwrap_or(Value::Undefined)),
            M_USED_FILE => Ok(Value::from(self.ext.file_path_display().as_str())),
            MemberId(id) if (ATTR_BASE..METHOD_BASE).contains(&id) => {
                let idx = (id - ATTR_BASE) as usize;
                Ok(self
                    .attrs
                    .borrow()
                    .get(idx)
                    .map(|(_, v)| v.clone())
                    .unwrap_or(Value::Undefined))
            }
            _ => Err(HostError::not_implemented("ВнешнийОтчетОбъект", "чтение свойства").into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match m {
            M_COMPOSER => {
                *self.composer.borrow_mut() = v;
                Ok(())
            }
            MemberId(id) if (ATTR_BASE..METHOD_BASE).contains(&id) => {
                let idx = (id - ATTR_BASE) as usize;
                if let Some(slot) = self.attrs.borrow_mut().get_mut(idx) {
                    slot.1 = v;
                }
                Ok(())
            }
            _ => Err(HostError::not_implemented("ВнешнийОтчетОбъект", "запись свойства").into()),
        }
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m {
            M_METADATA => Ok(Value::Object(Rc::new(ExternalReportMetadata {
                ext: Arc::clone(&self.ext),
            }))),
            M_GET_TEMPLATE => self.get_template(ex, args),
            MemberId(id) if id >= METHOD_BASE => {
                let idx = (id - METHOD_BASE) as usize;
                let Some(em) = self.exported_methods.get(idx) else {
                    return Err(HostError::not_implemented(
                        "ВнешнийОтчетОбъект",
                        "метод не найден",
                    )
                    .into());
                };
                let inst = self.module_inst.borrow().clone().ok_or_else(|| {
                    HostError::not_implemented("ВнешнийОтчетОбъект", "модуль объекта не создан")
                })?;
                ex.call(&inst, &em.name, args).map_err(CallError::Exc)
            }
            _ => Err(HostError::not_implemented("ВнешнийОтчетОбъект", "вызов метода").into()),
        }
    }
}

const MD_NAME: MemberId = MemberId(1);
const MD_SYNONYM: MemberId = MemberId(2);
const MD_COMMENT: MemberId = MemberId(3);
const MD_MAIN_SCHEMA: MemberId = MemberId(4);
const MD_ATTRS: MemberId = MemberId(5);
const MD_STD_ATTRS: MemberId = MemberId(6);
const MD_SECTIONS: MemberId = MemberId(7);
const MD_FULL_NAME: MemberId = MemberId(8);
const MD_PRESENTATION: MemberId = MemberId(9);

struct ExternalReportMetadata {
    ext: Arc<LoadedExtMd>,
}

impl HostObject for ExternalReportMetadata {
    fn type_id(&self) -> TypeId {
        TypeId::UNDEFINED
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if same(name, "Имя") || same(name, "Name") {
            Some(MD_NAME)
        } else if same(name, "Синоним") || same(name, "Synonym") {
            Some(MD_SYNONYM)
        } else if same(name, "Комментарий") || same(name, "Comment") {
            Some(MD_COMMENT)
        } else if same(name, "ОсновнаяСхемаКомпоновкиДанных")
            || same(name, "MainDataCompositionSchema")
        {
            Some(MD_MAIN_SCHEMA)
        } else if same(name, "Реквизиты") || same(name, "Attributes") {
            Some(MD_ATTRS)
        } else if same(name, "СтандартныеРеквизиты") || same(name, "StandardAttributes")
        {
            Some(MD_STD_ATTRS)
        } else if same(name, "ТабличныеЧасти") || same(name, "TabularSections") {
            Some(MD_SECTIONS)
        } else if same(name, "ПолноеИмя") || same(name, "FullName") {
            Some(MD_FULL_NAME)
        } else if same(name, "Представление") || same(name, "Presentation") {
            Some(MD_PRESENTATION)
        } else {
            None
        }
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match m {
            MD_NAME | MD_SYNONYM | MD_COMMENT | MD_MAIN_SCHEMA | MD_ATTRS | MD_STD_ATTRS
            | MD_SECTIONS => Some(MemberKind::Property {
                readable: true,
                writable: false,
            }),
            MD_FULL_NAME | MD_PRESENTATION => Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }),
            _ => None,
        }
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match m {
            MD_NAME => Ok(Value::from(self.ext.name.as_str())),
            MD_SYNONYM => Ok(Value::from(self.ext.synonym.as_str())),
            MD_COMMENT => Ok(Value::from(self.ext.comment.as_str())),
            MD_MAIN_SCHEMA => {
                if let Some(ref name) = self.ext.main_dcs_name {
                    Ok(Value::Object(Rc::new(ExternalMdItem {
                        name: name.clone(),
                        synonym: name.clone(),
                    })))
                } else {
                    Ok(Value::Undefined)
                }
            }
            MD_ATTRS => {
                let items = self
                    .ext
                    .object
                    .children
                    .iter()
                    .filter(|c| c.tag == ChildTag::Attribute)
                    .map(|c| ExternalMdItem {
                        name: c.name.clone(),
                        synonym: c
                            .synonym
                            .0
                            .iter()
                            .find(|(l, _)| l == "ru")
                            .or_else(|| c.synonym.0.first())
                            .map(|(_, s)| s.clone())
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| c.name.clone()),
                    })
                    .collect();
                Ok(Value::Object(Rc::new(ExternalMdCollection { items })))
            }
            MD_STD_ATTRS | MD_SECTIONS => Ok(Value::Object(Rc::new(ExternalMdCollection {
                items: Vec::new(),
            }))),
            _ => Err(HostError::not_implemented("ОбъектМетаданных", "чтение свойства").into()),
        }
    }

    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::not_implemented("ОбъектМетаданных", "запись свойства").into())
    }

    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        match m {
            MD_FULL_NAME => Ok(Value::from(self.ext.full_name_ru().as_str())),
            MD_PRESENTATION => Ok(Value::from(self.ext.synonym.as_str())),
            _ => Err(HostError::not_implemented("ОбъектМетаданных", "вызов метода").into()),
        }
    }
}

#[derive(Clone)]
struct ExternalMdItem {
    name: String,
    synonym: String,
}

impl HostObject for ExternalMdItem {
    fn type_id(&self) -> TypeId {
        TypeId::UNDEFINED
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if same(name, "Имя") || same(name, "Name") {
            Some(MD_NAME)
        } else if same(name, "Синоним") || same(name, "Synonym") {
            Some(MD_SYNONYM)
        } else {
            None
        }
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        matches!(m, MD_NAME | MD_SYNONYM).then_some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match m {
            MD_NAME => Ok(Value::from(self.name.as_str())),
            MD_SYNONYM => Ok(Value::from(self.synonym.as_str())),
            _ => Ok(Value::Undefined),
        }
    }

    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::not_implemented("ОбъектМетаданных", "запись свойства").into())
    }

    fn call(&self, _ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(HostError::not_implemented("ОбъектМетаданных", "вызов метода").into())
    }
}

struct ExternalMdCollection {
    items: Vec<ExternalMdItem>,
}

const COLL_COUNT: MemberId = MemberId(1);
const COLL_GET: MemberId = MemberId(2);
const COLL_FIND: MemberId = MemberId(3);

impl HostObject for ExternalMdCollection {
    fn type_id(&self) -> TypeId {
        TypeId::UNDEFINED
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        if same(name, "Количество") || same(name, "Count") {
            Some(COLL_COUNT)
        } else if same(name, "Получить") || same(name, "Get") {
            Some(COLL_GET)
        } else if same(name, "Найти") || same(name, "Find") {
            Some(COLL_FIND)
        } else {
            None
        }
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match m {
            COLL_COUNT => Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }),
            COLL_GET | COLL_FIND => Some(MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            }),
            _ => None,
        }
    }

    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<Value> {
        Ok(Value::Undefined)
    }

    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: Value) -> CallResult<()> {
        Err(HostError::not_implemented("КоллекцияОбъектовМетаданных", "запись").into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match m {
            COLL_COUNT => Ok(Value::from(self.items.len() as i64)),
            COLL_GET => {
                let v = crate::args::value(ex, args, 0).map_err(CallError::Exc)?;
                if let Value::Number(n) = v
                    && let Some(i) = n.to_i64()
                    && i >= 0
                    && let Some(item) = self.items.get(i as usize)
                {
                    return Ok(Value::Object(Rc::new(item.clone())));
                }
                Ok(Value::Undefined)
            }
            COLL_FIND => {
                let v = crate::args::value(ex, args, 0).map_err(CallError::Exc)?;
                let name = ex.present(&v).map_err(CallError::Exc)?.to_string_lossy();
                Ok(self
                    .items
                    .iter()
                    .find(|i| same(&i.name, &name))
                    .map(|i| Value::Object(Rc::new(i.clone())))
                    .unwrap_or(Value::Undefined))
            }
            _ => Err(HostError::not_implemented("КоллекцияОбъектовМетаданных", "метод").into()),
        }
    }

    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.items.len())
    }

    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        Ok(self
            .items
            .get(i)
            .map(|item| Value::Object(Rc::new(item.clone())))
            .unwrap_or(Value::Undefined))
    }
}

fn default_for_type(ex: &mut Execution, td: Option<&TypeDescription>) -> Result<Value, Exception> {
    let Some(td) = td else {
        return Ok(Value::Undefined);
    };
    if td.types.len() != 1 {
        return Ok(Value::Undefined);
    }
    let t_str = td.types[0].name.to_string();
    let t = t_str.as_str();
    match t {
        "xs:string" => Ok(Value::from("")),
        "xs:decimal" => Ok(Value::from(0)),
        "xs:boolean" => Ok(Value::Bool(false)),
        "xs:dateTime" => Ok(Value::Date(BslDate::EMPTY)),
        "v8:StandardPeriod" => ex.construct_by_name("СтандартныйПериод", &mut []),
        "v8:ValueListType" => ex.construct_by_name("СписокЗначений", &mut []),
        "v8:UUID" => Ok(bsl_stdlib::values::new_uuid([0; 16])),
        _ => {
            if let Some(rest) = t.strip_prefix("cfg:")
                && let Some((head, obj_name)) = rest.split_once('.')
                && let Some(coll_ru) = ref_collection_ru(head)
            {
                let coll = ex.global_property(coll_ru)?;
                let mgr = ex.get_member(&coll, obj_name)?;
                return ex.call_method(&mgr, "ПустаяСсылка", &mut [], true);
            }
            Ok(Value::Undefined)
        }
    }
}

fn ref_collection_ru(head: &str) -> Option<&'static str> {
    match head {
        "CatalogRef" => Some("Справочники"),
        "DocumentRef" => Some("Документы"),
        "EnumRef" => Some("Перечисления"),
        "ChartOfCharacteristicTypesRef" => Some("ПланыВидовХарактеристик"),
        "ChartOfAccountsRef" => Some("ПланыСчетов"),
        "ChartOfCalculationTypesRef" => Some("ПланыВидовРасчета"),
        "ExchangePlanRef" => Some("ПланыОбмена"),
        "BusinessProcessRef" => Some("БизнесПроцессы"),
        "TaskRef" => Some("Задачи"),
        _ => None,
    }
}
