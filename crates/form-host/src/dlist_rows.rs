use std::any::Any;
use std::rc::Rc;

use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, ObjRef, TypeId, Value,
};
use platform_catalog::TypeIdx;

use crate::data::FormStruct;
use crate::names::{ext_index, ext_member, member_ru, refuse, type_idx};

pub(crate) struct RowsObject {
    t: TypeIdx,
    rows: Vec<(Value, Rc<RowObject>)>,
}

pub(crate) struct RowObject {
    t: TypeIdx,
    pub(crate) data: Rc<FormStruct>,
}

impl RowsObject {
    pub(crate) fn new(rows: Vec<(Value, Vec<(String, Value)>)>) -> Rc<RowsObject> {
        let t = type_idx("СтрокиДинамическогоСписка");
        let row_t = type_idx("СтрокаДинамическогоСписка");
        Rc::new(RowsObject {
            t,
            rows: rows
                .into_iter()
                .map(|(k, fields)| {
                    (
                        k,
                        Rc::new(RowObject {
                            t: row_t,
                            data: crate::data::new_struct(fields, None),
                        }),
                    )
                })
                .collect(),
        })
    }

    pub(crate) fn fields(&self) -> Vec<Vec<(String, Value)>> {
        self.rows
            .iter()
            .map(|(_, r)| r.data.fields.snapshot())
            .collect()
    }

    fn row(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        for (k, r) in &self.rows {
            bsl_vm::ops::charge_equal(ex, k, key)?;
            if bsl_vm::ops::equal(k, key) {
                return Ok(Value::Object(r.clone() as ObjRef));
            }
        }
        Err(HostError::not_implemented("СтрокиДинамическогоСписка", "ключ не из порции").into())
    }
}

fn catalog_find(t: TypeIdx, name: &str) -> Option<MemberId> {
    ext_member(t, name).map(|(m, _)| m)
}

fn catalog_kind(t: TypeIdx, m: MemberId) -> Option<MemberKind> {
    let name = member_ru(t, ext_index(m).unwrap_or(m))?;
    ext_member(t, name).and_then(|(_, k)| k)
}

fn catalog_name(t: TypeIdx, m: MemberId) -> &'static str {
    member_ru(t, ext_index(m).unwrap_or(m)).unwrap_or("")
}

impl HostObject for RowsObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        catalog_find(self.t, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        catalog_kind(self.t, m)
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(self.t, ext_index(m).unwrap_or(m)).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(self.t, ext_index(m).unwrap_or(m)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match catalog_name(self.t, m) {
            "Количество" => Ok(Value::from(self.rows.len() as i64)),
            "ПолучитьКлючи" => {
                let a = ex.construct_by_name("Массив", &mut [])?;
                for (k, _) in &self.rows {
                    ex.call_method(&a, "Добавить", &mut [Arg::Val(k.clone())], false)?;
                }
                Ok(a)
            }
            "Получить" => {
                let key = crate::args::value(ex, args, 0)?;
                self.row(ex, &key)
            }
            _ => Err(refuse(self.t, ext_index(m).unwrap_or(m)).into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.row(ex, key)
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        None
    }
    fn iter_get(&self, _ex: &mut Execution, _i: usize) -> CallResult<Value> {
        Err(HostError::not_implemented("СтрокиДинамическогоСписка", "Для Каждого").into())
    }
}

impl HostObject for RowObject {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        catalog_find(self.t, name)
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        catalog_kind(self.t, m)
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        match catalog_name(self.t, m) {
            "Данные" => Ok(Value::Object(self.data.clone() as ObjRef)),
            _ => Err(refuse(self.t, ext_index(m).unwrap_or(m)).into()),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(self.t, ext_index(m).unwrap_or(m)).into())
    }
    fn call(&self, _ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(self.t, ext_index(m).unwrap_or(m)).into())
    }
}
