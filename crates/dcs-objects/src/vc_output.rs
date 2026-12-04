use crate::compose::{catalog_type, refuse};
use crate::process::processor_of;
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value,
};
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

const OUTPUT: &str = "ПроцессорВыводаРезультатаКомпоновкиДанныхВКоллекциюЗначений";
const UNKNOWN_TEMPLATE: (&str, &str) = ("Неизвестный тип макета", "Unknown template type");

pub(crate) struct VcOutput {
    ty: TypeIdx,
    object: RefCell<Option<Value>>,
}

pub(crate) fn construct(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    let ty = catalog_type(OUTPUT).ok_or_else(|| refuse(OUTPUT, "Новый"))?;
    Ok(Value::Object(Rc::new(VcOutput {
        ty,
        object: RefCell::new(None),
    })))
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = platform_catalog::catalog().type_info(t);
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

fn of_type(v: &Value, id: &str) -> bool {
    catalog_type(id).is_some_and(|t| v.type_id() == TypeId::of_catalog(t))
}

impl HostObject for VcOutput {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(OUTPUT, member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(OUTPUT, member(self.ty, m, false)))
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "SetObject" => {
                let v = bsl_stdlib::bind::arg_value(ex, args.first())?;
                if !of_type(&v, "ValueTable") && !of_type(&v, "ValueTree") {
                    return Err(refuse(
                        OUTPUT,
                        "УстановитьОбъект: не таблица и не дерево значений",
                    ));
                }
                let columns = ex.get_member(&v, "Колонки")?;
                let n_columns = ex.call_method(&columns, "Количество", &mut [], true)?;
                let rows = if of_type(&v, "ValueTree") {
                    let r = ex.get_member(&v, "Строки")?;
                    ex.call_method(&r, "Количество", &mut [], true)?
                } else {
                    ex.call_method(&v, "Количество", &mut [], true)?
                };
                let zero = Value::from(0);
                if !bsl_vm::ops::equal(&n_columns, &zero) || !bsl_vm::ops::equal(&rows, &zero) {
                    return Err(refuse(OUTPUT, "УстановитьОбъект: непустой объект"));
                }
                *self.object.borrow_mut() = Some(v);
                Ok(Value::Undefined)
            }
            "Output" => {
                if args.iter().skip(1).any(|a| !matches!(a, Arg::Omitted)) {
                    return Err(refuse(OUTPUT, "Вывести: параметры после процессора"));
                }
                let p = bsl_stdlib::bind::arg_value(ex, args.first())?;
                let Some(proc) = processor_of(&p) else {
                    return Err(bsl_stdlib::bind::type_mismatch(1).into());
                };
                if proc.vc.borrow().is_none() {
                    if proc.state.borrow().is_some() {
                        return Err(HostError::text(UNKNOWN_TEMPLATE.0, UNKNOWN_TEMPLATE.1).into());
                    }
                    return Err(refuse(OUTPUT, "Вывести: процессор не инициализирован"));
                }
                match self.object.borrow().clone() {
                    Some(v) => Ok(v),
                    None => ex
                        .construct_by_name("ТаблицаЗначений", &mut [])
                        .map_err(CallError::Exc),
                }
            }
            _ => Err(refuse(OUTPUT, en)),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            platform_catalog::catalog()
                .type_info(self.ty)
                .name_ru
                .as_str(),
        )))
    }
}
