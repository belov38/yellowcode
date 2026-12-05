use crate::meta::{arg_value, member_name, no_field};
use bsl_prim::{BslDate, Number, Str};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, Registry, TypeId,
    TypeIdx, Value,
};
use platform_catalog::catalog;
use platform_catalog::messages::Lang;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const MANAGER: &str = "ПолнотекстовыйПоиск";
const LIST: &str = "СписокПолнотекстовогоПоиска";

const DEFAULT_PORTION: i64 = 20;
const DEFAULT_MAX_INDEXED: i64 = 1_048_576;
const GET_MODE_ID: u32 = 0xFFFF_FF00;
const GET_MODE_RU: &str = "ПолучитьРежимПолнотекстовогоПоиска";
const GET_MODE_EN: &str = "GetFullTextSearchMode";

#[derive(Default)]
struct State {
    denied: bool,
    built: Option<BslDate>,
}

type Shared = Arc<std::sync::Mutex<State>>;

fn not_allowed() -> HostError {
    HostError::text(
        "Использование полнотекстового поиска не разрешено",
        "Full text search is not allowed",
    )
}

fn refusal(owner: &str, what: &str) -> HostError {
    HostError::not_implemented(owner, what)
}

fn system_enum(type_name: &str, value: &str) -> CallResult<Value> {
    bsl_stdlib::api::system_enum_value(type_name, value)
        .ok_or_else(|| refusal(MANAGER, &format!("{type_name}.{value}")).into())
}

fn is_enum(v: &Value, type_name: &str, value: &str) -> bool {
    let (Some(want), Some(got)) = (
        bsl_stdlib::api::system_enum_value(type_name, value),
        bsl_stdlib::enums::as_enum_value(v),
    ) else {
        return false;
    };
    bsl_stdlib::enums::as_enum_value(&want)
        .is_some_and(|w| w.type_idx() == got.type_idx() && w.index() == got.index())
}

fn beyond_limits() -> HostError {
    let text =
        |lang| crate::errors::render(crate::errors::keys::SEARCH_LIST_BEYOND_LIMITS, &[], lang);
    HostError::text(&text(Lang::Ru), &text(Lang::En))
}

pub(crate) fn register(reg: &mut Registry) {
    let (Some(manager), Some(list)) = (
        catalog().find_type("МенеджерПолнотекстовогоПоиска"),
        catalog().find_type(LIST),
    ) else {
        return;
    };
    let en = catalog()
        .find_global_property(MANAGER)
        .map_or_else(|| "FullTextSearch".to_string(), |p| p.name_en.clone());
    let state: Shared = Arc::default();
    reg.global_prop(
        MANAGER,
        &en,
        Arc::new(move |_| {
            Ok(Value::Object(Rc::new(Manager {
                ty: manager,
                list,
                state: state.clone(),
            })))
        }),
    );
}

struct Manager {
    ty: TypeIdx,
    list: TypeIdx,
    state: Shared,
}

impl Manager {
    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        let mut st = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(&mut st)
    }
}

impl Manager {
    fn create_list(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let search = match arg_value(ex, args, 0)? {
            Value::Undefined => Value::String(Str::from("")),
            v @ Value::String(_) => v,
            _ => return Err(refusal(MANAGER, "СоздатьСписок: строка поиска не строкой").into()),
        };
        let portion = match arg_value(ex, args, 1)? {
            Value::Undefined => Value::Number(Number::from_i64(DEFAULT_PORTION)),
            v @ Value::Number(_) => v,
            _ => return Err(refusal(MANAGER, "СоздатьСписок: размер порции не числом").into()),
        };
        let area = ex.construct_by_name("Массив", &mut [])?;
        let props = Props {
            search,
            portion,
            fuzziness: Value::Number(Number::zero()),
            limit_string: Value::Bool(true),
            metadata_use: system_enum(
                "ИспользованиеМетаданныхПолнотекстовогоПоиска",
                "Использовать",
            )?,
            area,
            descriptions: Value::Bool(true),
            presentations: Value::Bool(true),
        };
        Ok(Value::Object(Rc::new(List {
            ty: self.list,
            props: RefCell::new(props),
            found: RefCell::new(None),
        })))
    }
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(no_field(&m.0.to_string()).into())
    }

    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(no_field(&m.0.to_string()).into())
    }

    fn find_member(&self, name: &str) -> Option<MemberId> {
        let folded = name.to_lowercase();
        (folded == GET_MODE_RU.to_lowercase() || folded == GET_MODE_EN.to_lowercase())
            .then_some(MemberId(GET_MODE_ID))
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        (m.0 == GET_MODE_ID).then_some(MemberKind::Method {
            is_function: true,
            min_args: 0,
            max_args: Some(0),
        })
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        if m.0 == GET_MODE_ID {
            let mode = if self.with(|s| s.denied) {
                "Запретить"
            } else {
                "Разрешить"
            };
            return system_enum("РежимПолнотекстовогоПоиска", mode);
        }
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        let int = |n: i64| Ok(Value::Number(Number::from_i64(n)));
        let denied = self.with(|s| s.denied);
        if denied
            && matches!(
                en,
                "IndexTrue" | "UpdateDate" | "UpdateIndex" | "CreateList"
            )
        {
            return Err(not_allowed().into());
        }
        match en {
            "IndexTrue" | "IndexUpdateComplete" => {
                Ok(Value::Bool(self.with(|s| s.built.is_some())))
            }
            "UpdateDate" => Ok(Value::Date(
                self.with(|s| s.built).unwrap_or(BslDate::EMPTY),
            )),
            "CheckIndex" => Ok(Value::Bool(self.with(|s| s.built.is_some()))),
            "UpdateIndex" => {
                let Value::Date(now) = ex.call_global("ТекущаяДатаСеанса", &mut [])?
                else {
                    return Err(refusal(MANAGER, "ОбновитьИндекс: дата сеанса не датой").into());
                };
                self.with(|s| s.built = Some(now));
                Ok(Value::Undefined)
            }
            "ClearIndex" => {
                self.with(|s| s.built = None);
                Ok(Value::Undefined)
            }
            "GetFullTextSearchVersion" => system_enum("ВерсияПолнотекстовогоПоиска", "Версия1"),
            "GetCompositeWordsSeparationMode" => {
                system_enum("РежимРазделенияСоставныхСлов", "Авто")
            }
            "GetMaxIndexedDataSize" => int(DEFAULT_MAX_INDEXED),
            "GetIndexingJobsCount" => int(0),
            "SetFullTextSearchMode" => {
                let v = arg_value(ex, args, 0)?;
                if is_enum(&v, "РежимПолнотекстовогоПоиска", "Разрешить")
                {
                    self.with(|s| s.denied = false);
                } else if is_enum(&v, "РежимПолнотекстовогоПоиска", "Запретить")
                {
                    self.with(|s| s.denied = true);
                } else {
                    return Err(refusal(MANAGER, ru).into());
                }
                Ok(Value::Undefined)
            }
            "CreateList" if self.with(|s| s.built.is_some()) => {
                Err(refusal(MANAGER, "СоздатьСписок: поиск по построенному индексу").into())
            }
            "CreateList" => self.create_list(ex, args),
            _ => Err(refusal(MANAGER, ru).into()),
        }
    }

    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        Some(other.as_any().downcast_ref::<Manager>().is_some())
    }
}

struct Props {
    search: Value,
    portion: Value,
    fuzziness: Value,
    limit_string: Value,
    metadata_use: Value,
    area: Value,
    descriptions: Value,
    presentations: Value,
}

struct Found {
    start: usize,
}

struct List {
    ty: TypeIdx,
    props: RefCell<Props>,
    found: RefCell<Option<Found>>,
}

fn plain_words(s: &str) -> bool {
    const OPERATORS: [&str; 8] = ["И", "ИЛИ", "НЕ", "РЯДОМ", "AND", "OR", "NOT", "NEAR"];
    let mut any = false;
    for w in s.split(' ').filter(|w| !w.is_empty()) {
        let stem = w.strip_suffix('*').unwrap_or(w);
        if stem.is_empty() || !stem.chars().all(char::is_alphanumeric) || OPERATORS.contains(&stem)
        {
            return false;
        }
        any = true;
    }
    any
}

impl List {
    fn first_part(&self) -> CallResult<Value> {
        let p = self.props.borrow();
        let Value::String(s) = &p.search else {
            return Err(refusal(LIST, "ПерваяЧасть: строка поиска не строкой").into());
        };
        if !plain_words(&s.to_string_lossy()) {
            return Err(
                refusal(LIST, "ПерваяЧасть: строка поиска с операторами или пустая").into(),
            );
        }
        if !matches!(p.portion, Value::Number(ref n) if n.is_integer() && !n.is_negative()) {
            return Err(refusal(
                LIST,
                "ПерваяЧасть: размер порции не целым неотрицательным числом",
            )
            .into());
        }
        drop(p);
        *self.found.borrow_mut() = Some(Found { start: 0 });
        Ok(Value::Undefined)
    }

    fn move_part(&self, ru: &str) -> CallResult<Value> {
        match &*self.found.borrow() {
            None => Err(refusal(LIST, &format!("{ru} до ПерваяЧасть")).into()),
            Some(Found { start: _ }) => Err(beyond_limits().into()),
        }
    }

    fn out_of_range() -> HostError {
        HostError::key(bsl_stdlib::bind::msg::RANGE)
    }
}

impl HostObject for List {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let Some((false, _, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        let p = self.props.borrow();
        Ok(match en {
            "SearchString" => p.search.clone(),
            "PortionSize" => p.portion.clone(),
            "FuzzinessThreshold" => p.fuzziness.clone(),
            "LimitSearchString" => p.limit_string.clone(),
            "MetadataUse" => p.metadata_use.clone(),
            "SearchArea" => p.area.clone(),
            "GetDescription" => p.descriptions.clone(),
            "GetPresentation" => p.presentations.clone(),
            _ => return Err(no_field(en).into()),
        })
    }

    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let Some((false, _, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        let mut p = self.props.borrow_mut();
        let slot = match en {
            "SearchString" => &mut p.search,
            "PortionSize" => &mut p.portion,
            "FuzzinessThreshold" => &mut p.fuzziness,
            "LimitSearchString" => &mut p.limit_string,
            "MetadataUse" => &mut p.metadata_use,
            "SearchArea" => &mut p.area,
            "GetDescription" => &mut p.descriptions,
            "GetPresentation" => &mut p.presentations,
            _ => return Err(no_field(en).into()),
        };
        *slot = v;
        Ok(())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let Some((true, ru, en)) = member_name(catalog(), self.ty, m) else {
            return Err(no_field(&m.0.to_string()).into());
        };
        match en {
            "FirstPart" => self.first_part(),
            "NextPart" | "PreviousPart" => self.move_part(ru),
            "Count" | "TotalCount" => Ok(Value::Number(Number::zero())),
            "TooManyResults" => Ok(Value::Bool(false)),
            "StartPosition" => match &*self.found.borrow() {
                Some(f) => Ok(Value::Number(Number::from_u64(f.start as u64))),
                None => Err(refusal(LIST, &format!("{ru} до ПерваяЧасть")).into()),
            },
            "Get" => {
                let _ = arg_value(ex, args, 0)?;
                Err(List::out_of_range().into())
            }
            _ => Err(refusal(LIST, ru).into()),
        }
    }

    fn index_get(&self, _: &mut Execution, _: &Value) -> CallResult<Value> {
        Err(List::out_of_range().into())
    }

    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(0)
    }

    fn iter_get(&self, _: &mut Execution, _: usize) -> CallResult<Value> {
        Err(List::out_of_range().into())
    }
}
