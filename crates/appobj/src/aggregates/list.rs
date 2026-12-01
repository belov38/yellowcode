use super::{Failure, Reg, not_filled, write};
use crate::meta::member_name;
use bsl_prim::{BslDate, Str};
use bsl_vm::{Arg, CallResult, Execution, HostError, HostObject, MemberId, TypeId, TypeIdx, Value};
use ibschema::fields::FieldValue;
use ibschema::{DateTime, Numeric, Row};
use md_model::parts::{Aggregate, AggregatePeriodicity, AggregateUse};
use platform_catalog::catalog;
use std::any::Any;
use std::rc::Rc;

const DIM_USE: usize = 30;

pub(super) fn aggregates(ex: &mut Execution, reg: &Reg<'_>) -> CallResult<Value> {
    let mut state = reg.read(ex)?;
    if state.grid.is_empty() {
        let rows = rows_of_metadata(reg)?;
        write::own_level(ex, reg, true, |w| {
            if !reg.state(&*w)?.grid.is_empty() {
                return Err(reg.refuse("список агрегатов записан другим сеансом").into());
            }
            for r in &rows {
                w.insert(reg.grid, r)?;
            }
            Ok(None)
        })?;
        state = reg.read(ex)?;
    }
    let rows: Vec<Row> = state.grid.into_iter().map(|(_, r)| r).collect();
    answer(reg, &rows).map_err(|e| e.call(ex))
}

fn mask(dims: &[(brace::Guid, &str)], a: &Aggregate) -> u32 {
    dims.iter()
        .enumerate()
        .filter(|(_, (id, _))| a.dimensions.contains(id))
        .fold(1, |m, (i, _)| m | (1 << (i + 1)))
}

fn rows_of_metadata(reg: &Reg<'_>) -> CallResult<Vec<Row>> {
    let list = reg.metadata()?;
    let dims = reg.dimensions();
    let always = |a: &Aggregate| u32::from(a.use_ != AggregateUse::Always);
    let many = |a: &Aggregate| !u32::try_from(a.dimensions.len()).unwrap_or(u32::MAX);
    let id = |a: &Aggregate| mask(&dims, a);
    let by = |key: &dyn Fn(usize, &Aggregate) -> (u32, u32)| {
        let mut v: Vec<(usize, &Aggregate)> = list.iter().enumerate().collect();
        v.sort_by_key(|(i, a)| key(*i, a));
        v.into_iter().map(|(i, _)| i).collect::<Vec<_>>()
    };
    let at = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
    let orders = [
        by(&|i, a| (always(a), at(i))),
        by(&|i, a| (many(a), at(i))),
        by(&|_, a| (many(a), id(a))),
        by(&|_, a| (always(a), id(a))),
    ];
    if orders.windows(2).any(|w| w.first() != w.last()) {
        return Err(reg.refuse("порядок строк списка агрегатов").into());
    }
    let info = reg.info(reg.grid);
    let mut out = Vec::new();
    for a in by(&|i, a| (always(a), at(i)))
        .into_iter()
        .filter_map(|i| list.get(i))
    {
        let mut row = crate::predefined::blank_row(reg.app, info, &[]);
        let mut put = |name: &str, v: FieldValue| -> CallResult<()> {
            let f = info
                .field_by_name(name)
                .ok_or_else(|| reg.refuse(&format!("нет поля {name} списка агрегатов")))?;
            if let Some(slot) = row.get_mut(usize::from(f.0)) {
                *slot = v;
            }
            Ok(())
        };
        let num = |v: u32| FieldValue::Number(Numeric::from_i64(i64::from(v)));
        let level = u32::try_from(a.dimensions.len()).unwrap_or(0) + 1;
        put("RegID", FieldValue::Uuid(reg.def.md))?;
        put("Use", FieldValue::Bool(false))?;
        put("Level", num(level))?;
        put("DefaultPeriodic", num(a.periodicity.code()))?;
        let periodicity = match a.periodicity {
            AggregatePeriodicity::Day => 2,
            AggregatePeriodicity::Auto | AggregatePeriodicity::Month => 3,
        };
        put("Periodicity", num(periodicity))?;
        put("PrdBeg", FieldValue::Date(not_filled()))?;
        put("PrdEnd", FieldValue::Date(not_filled()))?;
        for k in 0..dims.len().max(DIM_USE) {
            let on = dims.get(k).is_some_and(|(d, _)| a.dimensions.contains(d));
            put(&format!("DimUse{}", k + 1), FieldValue::Bool(on))?;
        }
        put("Size", num(0))?;
        put("Updated", FieldValue::Bool(true))?;
        put("Version", num(0))?;
        put("ID", FieldValue::Binary(id(a).to_le_bytes().to_vec()))?;
        put("DefaultPrdBeg", FieldValue::Date(DateTime::EMPTY))?;
        put("DefaultPrdEnd", FieldValue::Date(DateTime::EMPTY))?;
        put("Prob", num(0))?;
        let mut data = vec![0u8; 32];
        if let Some(first) = data.first_mut() {
            *first = u8::from(a.use_ == AggregateUse::Always);
        }
        put("Data", FieldValue::Binary(data))?;
        put("OffDate", FieldValue::Date(DateTime::EMPTY))?;
        out.push(row);
    }
    Ok(out)
}

fn answer(reg: &Reg<'_>, rows: &[Row]) -> Result<Value, Failure> {
    let info = reg.info(reg.grid);
    let dims = reg.dimensions();
    let get = |row: &Row, name: &str| -> Result<FieldValue, Failure> {
        info.field_by_name(name)
            .and_then(|f| row.get(usize::from(f.0)).cloned())
            .ok_or_else(|| {
                reg.refuse(&format!("нет поля {name} списка агрегатов"))
                    .into()
            })
    };
    let ty = |name: &str| {
        catalog()
            .find_type(name)
            .ok_or_else(|| Failure::from(reg.refuse(&format!("нет типа {name}"))))
    };
    let one_ty = ty("ИнформацияОбАгрегате")?;
    let zero = Numeric::from_i64(0);
    let mut items = Vec::new();
    for row in rows {
        match get(row, "Data")? {
            FieldValue::Binary(b) if b.len() == 32 && b.iter().skip(4).all(|x| *x == 0) => {}
            _ => return Err(reg.refuse("список агрегатов перестроен").into()),
        }
        for name in ["DefaultPrdBeg", "DefaultPrdEnd"] {
            if get(row, name)? != FieldValue::Date(DateTime::EMPTY) {
                return Err(reg.refuse("период агрегата").into());
            }
        }
        let use_ = match get(row, "Use")? {
            FieldValue::Bool(b) => b,
            _ => return Err(reg.refuse("использование агрегата").into()),
        };
        let periodicity = match get(row, "Periodicity")? {
            FieldValue::Number(n) if n.eq_value(&Numeric::from_i64(2)) => "День",
            FieldValue::Number(n) if n.eq_value(&Numeric::from_i64(3)) => "Месяц",
            _ => return Err(reg.refuse("периодичность агрегата").into()),
        };
        let periodicity = bsl_stdlib::api::system_enum_value(
            "ПериодичностьАгрегатаРегистраНакопления",
            periodicity,
        )
        .ok_or_else(|| reg.refuse("нет значения ПериодичностьАгрегатаРегистраНакопления"))?;
        let mut names = Vec::new();
        for k in 0..DIM_USE {
            if get(row, &format!("DimUse{}", k + 1))? == FieldValue::Bool(true) {
                let (_, name) = dims
                    .get(k)
                    .ok_or_else(|| reg.refuse("измерение агрегата не регистра"))?;
                names.push((*name).to_owned());
            }
        }
        if !matches!(get(row, "Size")?, FieldValue::Number(n) if n.eq_value(&zero)) {
            return Err(reg.refuse("размер агрегата").into());
        }
        items.push(Value::Object(Rc::new(Info::One {
            ty: one_ty,
            use_,
            periodicity,
            dims: names,
        })));
    }
    Ok(Value::Object(Rc::new(Info::List {
        ty: ty("ИнформацияОбАгрегатах")?,
        items,
    })))
}

enum Info {
    List {
        ty: TypeIdx,
        items: Vec<Value>,
    },
    One {
        ty: TypeIdx,
        use_: bool,
        periodicity: Value,
        dims: Vec<String>,
    },
}

impl Info {
    fn ty(&self) -> TypeIdx {
        match self {
            Info::List { ty, .. } | Info::One { ty, .. } => *ty,
        }
    }

    fn name(&self, m: MemberId) -> &'static str {
        member_name(catalog(), self.ty(), m).map_or("член", |(_, ru, _)| ru)
    }

    fn refuse(&self, m: MemberId) -> HostError {
        let t = match self {
            Info::List { .. } => "ИнформацияОбАгрегатах",
            Info::One { .. } => "ИнформацияОбАгрегате",
        };
        HostError::not_implemented(t, self.name(m))
    }
}

impl HostObject for Info {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty())
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Ok(match (self, self.name(m)) {
            (Info::List { items, .. }, "Агрегаты") => bsl_stdlib::new_array(items.clone()),
            (Info::List { .. }, "ДатаПостроения") => Value::Date(BslDate::EMPTY),
            (Info::List { .. }, "Размер" | "Эффект" | "ОграничениеРазмера") => {
                Value::from(0i64)
            }
            (Info::One { use_, .. }, "Использование") => Value::Bool(*use_),
            (Info::One { periodicity, .. }, "Периодичность") => periodicity.clone(),
            (Info::One { dims, .. }, "Измерения") => bsl_stdlib::new_array(
                dims.iter()
                    .map(|d| Value::from(Str::from(d.as_str())))
                    .collect(),
            ),
            (Info::One { .. }, "Размер") => Value::from(0i64),
            (Info::One { .. }, "НачалоПериода" | "КонецПериода") => {
                Value::Date(BslDate::EMPTY)
            }
            _ => return Err(self.refuse(m).into()),
        })
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(self.refuse(m).into())
    }

    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(self.refuse(m).into())
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            ex.runtime()
                .types()
                .presentation(TypeId::of_catalog(self.ty()), ex.lang()),
        )))
    }
}
