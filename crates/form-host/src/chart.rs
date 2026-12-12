use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use brace::Node;
use bsl_prim::Str;
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec, register_codec};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    TypeId, TypeImpl, Value,
};
use platform_catalog::{TypeIdx, catalog};

const CHART: &str = "Диаграмма";
const POINTS: &str = "ТочкиДиаграммы";
const SERIES_SET: &str = "СерииДиаграммы";
const POINT: &str = "ТочкаДиаграммы";
const SERIES: &str = "СерияДиаграммы";
const VALUE: &str = "ЗначениеДиаграммы";
const LEGEND: &str = "ОбластьЛегендыДиаграммы";
const PLOT: &str = "ОбластьПостроенияДиаграммы";
const SCALE: &str = "ШкалаДиаграммы";
const PALETTE: &str = "ОписаниеПалитрыЦветовДиаграммы";
const APPEARANCE: &str = "ОформлениеЗначений";

const PALETTE_RGB: [(u8, u8, u8); 30] = [
    (76, 200, 255),
    (255, 135, 121),
    (255, 192, 0),
    (95, 194, 110),
    (158, 153, 242),
    (236, 203, 102),
    (199, 101, 255),
    (113, 209, 200),
    (177, 255, 76),
    (102, 180, 236),
    (167, 102, 236),
    (255, 121, 232),
    (171, 109, 144),
    (195, 153, 107),
    (177, 192, 201),
    (180, 158, 180),
    (159, 109, 77),
    (250, 175, 64),
    (176, 176, 115),
    (172, 122, 116),
    (193, 180, 154),
    (116, 204, 229),
    (194, 139, 154),
    (153, 152, 137),
    (110, 155, 116),
    (143, 161, 201),
    (123, 124, 127),
    (128, 158, 173),
    (194, 101, 88),
    (216, 209, 62),
];

fn type_idx(name: &str) -> Option<TypeIdx> {
    catalog().find_type(name)
}

fn type_id(name: &str) -> TypeId {
    type_idx(name).map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn member(name: &str, m: MemberId) -> &'static str {
    let found = type_idx(name).and_then(|t| {
        let info = catalog().types().get(usize::from(t.0))?;
        let k = usize::try_from(m.0).ok()?;
        match k.checked_sub(info.properties.len()) {
            None => info.properties.get(k).map(|p| p.name_ru.as_str()),
            Some(j) => info.methods.get(j).map(|x| x.name_ru.as_str()),
        }
    });
    found.unwrap_or("?")
}

fn refuse(ty: &str, m: &str) -> HostError {
    HostError::not_implemented(ty, m)
}

fn invalid() -> HostError {
    HostError::key(bsl_stdlib::bind::msg::PROPERTY_VALUE_MISMATCH)
}

fn arg(ex: &mut Execution, args: &[Arg], i: usize) -> Result<Value, Exception> {
    match args.get(i) {
        Some(Arg::Val(v)) => Ok(v.clone()),
        Some(Arg::Place(p)) => p.clone().get(ex),
        Some(Arg::Omitted) | None => Ok(Value::Undefined),
    }
}

fn enum_value(ty: &str, name: &str) -> Value {
    bsl_stdlib::api::system_enum_value(ty, name).unwrap_or(Value::Undefined)
}

fn russian(ex: &Execution, ty: &str, text: &str) -> CallResult<Option<Str>> {
    match ex.lang() {
        bsl_vm::Lang::Ru => Ok(Some(Str::from(text))),
        _ => Err(refuse(ty, "Строка()").into()),
    }
}

#[derive(Clone, Copy)]
enum Takes {
    Any,
    Same,
    Of(&'static str),
}

type Slot = (&'static str, Option<Value>, Takes);

struct Props {
    ty: &'static str,
    slots: RefCell<Vec<Slot>>,
    kids: Vec<(&'static str, Value)>,
    text: &'static str,
}

impl Props {
    fn new(
        ty: &'static str,
        text: &'static str,
        slots: Vec<Slot>,
        kids: Vec<(&'static str, Value)>,
    ) -> Rc<Props> {
        Rc::new(Props {
            ty,
            slots: RefCell::new(slots),
            kids,
            text,
        })
    }

    fn read(&self, name: &str) -> Option<Value> {
        if let Some((_, v)) = self.kids.iter().find(|(n, _)| *n == name) {
            return Some(v.clone());
        }
        self.slots
            .borrow()
            .iter()
            .find(|(n, _, _)| *n == name)
            .and_then(|(_, v, _)| v.clone())
    }

    fn write(&self, name: &str, v: Value) -> bool {
        let mut slots = self.slots.borrow_mut();
        let Some(slot) = slots.iter_mut().find(|(n, _, _)| *n == name) else {
            return false;
        };
        let fits = match slot.2 {
            Takes::Any => true,
            Takes::Same => slot.1.as_ref().is_some_and(|c| c.type_id() == v.type_id()),
            Takes::Of(t) => v.type_id() == type_id(t),
        };
        if fits {
            slot.1 = Some(v);
        }
        fits
    }
}

impl HostObject for Props {
    fn type_id(&self) -> TypeId {
        type_id(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member(self.ty, m);
        self.read(name).ok_or_else(|| refuse(self.ty, name).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let name = member(self.ty, m);
        let known = self.slots.borrow().iter().any(|(n, _, _)| *n == name);
        match (known, self.write(name, v)) {
            (_, true) => Ok(()),
            (true, false) => {
                Err(refuse(self.ty, &format!("{name} (значение другого типа)")).into())
            }
            (false, false) => Err(refuse(self.ty, name).into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        match (self.ty, member(self.ty, m)) {
            (PALETTE, "ПолучитьПалитру") => palette(ex),
            (ty, name) => Err(refuse(ty, name).into()),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        russian(ex, self.ty, self.text)
    }
}

fn palette(ex: &mut Execution) -> CallResult<Value> {
    let a = ex.construct_by_name("Массив", &mut [])?;
    for (r, g, b) in PALETTE_RGB {
        let mut rgb = [
            Arg::Val(Value::from(i64::from(r))),
            Arg::Val(Value::from(i64::from(g))),
            Arg::Val(Value::from(i64::from(b))),
        ];
        let c = ex.construct_by_name("Цвет", &mut rgb)?;
        ex.call_method(&a, "Добавить", &mut [Arg::Val(c)], false)?;
    }
    Ok(a)
}

fn new_entry(ty: &'static str, text: &str) -> Rc<Props> {
    let slots = if ty == POINT {
        vec![
            ("Текст", Some(Value::from(text)), Takes::Same),
            ("Расшифровка", Some(Value::Undefined), Takes::Any),
            ("ПриоритетЦвета", Some(Value::Bool(false)), Takes::Same),
            ("Цвет", None, Takes::Of("Цвет")),
            ("Значение", None, Takes::Any),
        ]
    } else {
        vec![
            ("Текст", Some(Value::from(text)), Takes::Same),
            ("ФорматЗначенийВПодписях", None, Takes::Of("Строка")),
            ("ФорматВТаблицеДанных", None, Takes::Of("Строка")),
            ("ПриоритетЦвета", Some(Value::Bool(false)), Takes::Same),
            ("Цвет", None, Takes::Of("Цвет")),
            ("Значение", None, Takes::Any),
            ("Расшифровка", None, Takes::Any),
        ]
    };
    Props::new(ty, ty, slots, Vec::new())
}

struct List {
    chart: Weak<State>,
    ty: &'static str,
    item: &'static str,
    items: RefCell<Vec<Rc<Props>>>,
}

fn obj(p: &Rc<Props>) -> Value {
    Value::Object(p.clone() as ObjRef)
}

impl List {
    fn at(&self, key: &Value) -> CallResult<Value> {
        let i = match key {
            Value::Number(n) => n.to_i64().and_then(|n| usize::try_from(n).ok()),
            _ => None,
        };
        let items = self.items.borrow();
        let e = i
            .and_then(|i| items.get(i))
            .ok_or_else(|| refuse(self.ty, "Получить (вне границ)"))?;
        Ok(obj(e))
    }

    fn position(&self, v: &Value) -> Option<usize> {
        let Value::Object(o) = v else {
            return None;
        };
        self.items
            .borrow()
            .iter()
            .position(|e| std::ptr::addr_eq(Rc::as_ptr(e), Rc::as_ptr(o)))
    }
}

impl HostObject for List {
    fn type_id(&self) -> TypeId {
        type_id(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(self.ty, member(self.ty, m)).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(self.ty, member(self.ty, m)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(self.ty, m) {
            "Количество" => Ok(Value::from(self.items.borrow().len() as i64)),
            "Получить" => self.at(&arg(ex, args, 0)?),
            "Индекс" => match self.position(&arg(ex, args, 0)?) {
                Some(i) => Ok(Value::from(i as i64)),
                None => Err(refuse(self.ty, "Индекс").into()),
            },
            "Добавить" => {
                let text = match arg(ex, args, 0)? {
                    Value::String(s) => s.to_string_lossy(),
                    _ => {
                        let word = if self.item == POINT {
                            "Точка"
                        } else {
                            "Серия"
                        };
                        format!("{word} {}", self.items.borrow().len() + 1)
                    }
                };
                let e = new_entry(self.item, &text);
                self.items.borrow_mut().push(e.clone());
                Ok(obj(&e))
            }
            "Очистить" => {
                let gone: Vec<Rc<Props>> = self.items.borrow_mut().drain(..).collect();
                if let Some(chart) = self.chart.upgrade() {
                    chart.forget(&gone);
                }
                Ok(Value::Undefined)
            }
            name => Err(refuse(self.ty, name).into()),
        }
    }
    fn index_get(&self, _ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.at(key)
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        Some(self.items.borrow().len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<Value> {
        self.at(&Value::from(i as i64))
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        russian(ex, self.ty, self.ty)
    }
}

type ChartCell = (Rc<Props>, Rc<Props>, Rc<Props>);

struct State {
    points: Rc<List>,
    series: Rc<List>,
    legend: Value,
    plot: Value,
    palette: Value,
    values: RefCell<Vec<ChartCell>>,
    edit_mode: RefCell<Value>,
    refresh: Cell<bool>,
    chart_type: RefCell<Option<Value>>,
    demo: Cell<bool>,
}

impl State {
    fn forget(&self, gone: &[Rc<Props>]) {
        self.values
            .borrow_mut()
            .retain(|(p, s, _)| !gone.iter().any(|g| Rc::ptr_eq(g, p) || Rc::ptr_eq(g, s)));
    }

    fn point(&self, v: &Value) -> Result<Rc<Props>, HostError> {
        if !matches!(v, Value::Object(_)) {
            return Err(refuse(CHART, "точка не объектом"));
        }
        let i = self.points.position(v).ok_or_else(invalid)?;
        Ok(self.points.items.borrow()[i].clone())
    }

    fn series(&self, v: &Value) -> Result<Rc<Props>, HostError> {
        let i = match v {
            Value::Number(n) => n.to_i64().and_then(|n| usize::try_from(n).ok()),
            Value::Object(_) => self.series.position(v),
            _ => None,
        };
        let items = self.series.items.borrow();
        i.and_then(|i| items.get(i).cloned()).ok_or_else(invalid)
    }

    fn found(&self, p: &Rc<Props>, s: &Rc<Props>) -> Option<Rc<Props>> {
        self.values
            .borrow()
            .iter()
            .find(|(vp, vs, _)| Rc::ptr_eq(vp, p) && Rc::ptr_eq(vs, s))
            .map(|(_, _, v)| v.clone())
    }
}

fn new_value(v: Value, detail: Value, tip: Value) -> Rc<Props> {
    Props::new(
        VALUE,
        VALUE,
        vec![
            ("Значение", Some(v), Takes::Any),
            ("Расшифровка", Some(detail), Takes::Any),
            ("Подсказка", Some(tip), Takes::Same),
        ],
        Vec::new(),
    )
}

pub(crate) struct Chart {
    st: Rc<State>,
}

pub(crate) fn new_chart() -> Value {
    let scale = Props::new(
        SCALE,
        "Авто",
        vec![
            ("ТекстЗаголовка", Some(Value::from("")), Takes::Same),
            ("ФорматПодписей", Some(Value::from("")), Takes::Same),
        ],
        Vec::new(),
    );
    let plot = Props::new(PLOT, PLOT, Vec::new(), vec![("ШкалаЗначений", obj(&scale))]);
    let legend = Props::new(
        LEGEND,
        LEGEND,
        vec![(
            "Расположение",
            Some(enum_value("РасположениеЛегендыДиаграммы", "Авто")),
            Takes::Same,
        )],
        Vec::new(),
    );
    let palette = Props::new(PALETTE, "Авто", Vec::new(), Vec::new());
    let st = Rc::new_cyclic(|w: &Weak<State>| State {
        points: Rc::new(List {
            chart: w.clone(),
            ty: POINTS,
            item: POINT,
            items: RefCell::new(Vec::new()),
        }),
        series: Rc::new(List {
            chart: w.clone(),
            ty: SERIES_SET,
            item: SERIES,
            items: RefCell::new(Vec::new()),
        }),
        legend: obj(&legend),
        plot: obj(&plot),
        palette: obj(&palette),
        values: RefCell::new(Vec::new()),
        edit_mode: RefCell::new(enum_value("РежимРедактированияЗначенийДиаграммы", "Авто")),
        refresh: Cell::new(true),
        chart_type: RefCell::new(None),
        demo: Cell::new(true),
    });
    Value::Object(Rc::new(Chart { st }) as ObjRef)
}

pub(crate) fn is_chart(v: &Value) -> bool {
    matches!(v, Value::Object(o) if o.as_any().is::<Chart>())
}

impl HostObject for Chart {
    fn type_id(&self) -> TypeId {
        type_id(CHART)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let st = &self.st;
        Ok(match member(CHART, m) {
            "Точки" => Value::Object(st.points.clone() as ObjRef),
            "Серии" => Value::Object(st.series.clone() as ObjRef),
            "ОбластьЛегенды" => st.legend.clone(),
            "ОбластьПостроения" => st.plot.clone(),
            "ОписаниеПалитрыЦветов" => st.palette.clone(),
            "РежимРедактированияЗначений" => {
                st.edit_mode.borrow().clone()
            }
            "Обновление" => Value::Bool(st.refresh.get()),
            "ТипДиаграммы" => match st.chart_type.borrow().clone() {
                Some(v) => v,
                None => return Err(refuse(CHART, "ТипДиаграммы").into()),
            },
            name => return Err(refuse(CHART, name).into()),
        })
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match (member(CHART, m), v) {
            ("РежимРедактированияЗначений", v)
                if v.type_id() == Value::type_id(&self.st.edit_mode.borrow()) =>
            {
                *self.st.edit_mode.borrow_mut() = v
            }
            ("Обновление", Value::Bool(b)) => self.st.refresh.set(b),
            ("ТипДиаграммы", v)
                if v.type_id() == Value::type_id(&enum_value("ТипДиаграммы", "Гистограмма")) =>
            {
                *self.st.chart_type.borrow_mut() = Some(v)
            }
            (name, _) => return Err(refuse(CHART, name).into()),
        }
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let st = &self.st;
        match member(CHART, m) {
            "УстановитьЗначение" => {
                let p = st.point(&arg(ex, args, 0)?)?;
                let s = st.series(&arg(ex, args, 1)?)?;
                let v = arg(ex, args, 2)?;
                let detail = arg(ex, args, 3)?;
                let tip = match args.get(4) {
                    Some(Arg::Omitted) | None => Value::from(""),
                    Some(_) => arg(ex, args, 4)?,
                };
                let cell = new_value(v, detail, tip);
                let mut values = st.values.borrow_mut();
                values.retain(|(vp, vs, _)| !(Rc::ptr_eq(vp, &p) && Rc::ptr_eq(vs, &s)));
                values.push((p, s, cell));
                st.demo.set(false);
                Ok(Value::Undefined)
            }
            "ПолучитьЗначение" => {
                let p = st.point(&arg(ex, args, 0)?)?;
                let s = st.series(&arg(ex, args, 1)?)?;
                if let Some(v) = st.found(&p, &s) {
                    return Ok(obj(&v));
                }
                if st.demo.get() {
                    return Err(refuse(CHART, "ПолучитьЗначение (демонстрационные данные)").into());
                }
                let cell = new_value(Value::Undefined, Value::Undefined, Value::from(""));
                st.values.borrow_mut().push((p, s, cell.clone()));
                Ok(obj(&cell))
            }
            name => Err(refuse(CHART, name).into()),
        }
    }
}

type Group = ([u8; 16], Vec<(Value, i64, Node)>);

pub(crate) struct Appearance {
    groups: RefCell<Vec<Group>>,
}

fn type_guid(ex: &Execution, v: &Value) -> Option<[u8; 16]> {
    let t = v.type_id();
    let types = ex.runtime().types();
    if let Some(app) = types.app_type(t) {
        return Some(app.guid);
    }
    catalog().type_info(types.catalog_type(t)?).guid
}

impl Appearance {
    fn set(&self, ex: &mut Execution, v: Value) -> CallResult<Value> {
        if matches!(v, Value::Undefined) {
            return Err(bsl_stdlib::bind::type_mismatch(1).into());
        }
        let g = type_guid(ex, &v).ok_or_else(|| refuse(APPEARANCE, "Установить"))?;
        let mut groups = self.groups.borrow_mut();
        let mark = groups
            .iter()
            .flat_map(|(_, items)| items.iter())
            .filter_map(|(_, _, m)| match m {
                Node::Atom(a) => a.parse::<u64>().ok(),
                _ => None,
            })
            .max()
            .map_or(1, |m| m + 1);
        let at = match groups.iter().position(|(t, _)| *t == g) {
            Some(i) => i,
            None => {
                groups.push((g, Vec::new()));
                groups.len() - 1
            }
        };
        let items = &mut groups[at].1;
        if let Some((_, i, _)) = items.iter().find(|(k, _, _)| bsl_vm::ops::equal(k, &v)) {
            return Ok(Value::from(*i));
        }
        let i = items.len() as i64;
        items.push((v, i, Node::Atom(mark.to_string())));
        Ok(Value::from(i))
    }
}

impl HostObject for Appearance {
    fn type_id(&self) -> TypeId {
        type_id(APPEARANCE)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(APPEARANCE, member(APPEARANCE, m)).into())
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refuse(APPEARANCE, member(APPEARANCE, m)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(APPEARANCE, m) {
            "Установить" if matches!(args.get(1), None | Some(Arg::Omitted)) => {
                let v = arg(ex, args, 0)?;
                self.set(ex, v)
            }
            "Установить" => Err(refuse(APPEARANCE, "Установить (Значение)").into()),
            name => Err(refuse(APPEARANCE, name).into()),
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        russian(ex, APPEARANCE, APPEARANCE)
    }
}

fn new_appearance() -> Rc<Appearance> {
    Rc::new(Appearance {
        groups: RefCell::new(Vec::new()),
    })
}

struct AppearanceCodec;

impl ValueCodec for AppearanceCodec {
    fn internal_write(
        &self,
        ex: &mut Execution,
        v: &ObjRef,
        w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(a) = v.as_any().downcast_ref::<Appearance>() else {
            return Err(ex.error(refuse(APPEARANCE, "ЗначениеВСтрокуВнутр")));
        };
        let groups = a.groups.borrow().clone();
        let mut out = vec![Node::int(0), Node::int(groups.len() as i64)];
        for (g, items) in &groups {
            let mut group = vec![
                Node::atom(bsl_stdlib::values::uuid_string(g)),
                Node::int(items.len() as i64),
            ];
            for (k, i, mark) in items {
                let key = w.write_value(ex, k)?;
                let index = w.write_value(ex, &Value::from(*i))?;
                group.push(Node::list(vec![key, index, mark.clone()]));
            }
            out.push(Node::list(group));
        }
        w.account(ex, 64)?;
        Ok(Some(vec![Node::list(out)]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let a = new_appearance();
        let Some(Node::List(body)) = items.first() else {
            return Err(r.format_error(ex));
        };
        for group in body.iter().skip(2) {
            let Node::List(g) = group else {
                return Err(r.format_error(ex));
            };
            let guid = match g.first() {
                Some(Node::Atom(t)) => {
                    bsl_stdlib::values::parse_uuid(&t.encode_utf16().collect::<Vec<u16>>())
                }
                _ => None,
            };
            let Some(guid) = guid else {
                return Err(r.format_error(ex));
            };
            let mut values = Vec::new();
            for item in g.iter().skip(2) {
                let Node::List(e) = item else {
                    return Err(r.format_error(ex));
                };
                let [key, index, mark] = e.as_slice() else {
                    return Err(r.format_error(ex));
                };
                let key = r.read_value(ex, key)?;
                let index = match r.read_value(ex, index)? {
                    Value::Number(n) => n.to_i64(),
                    _ => None,
                };
                let Some(index) = index else {
                    return Err(r.format_error(ex));
                };
                values.push((key, index, mark.clone()));
            }
            a.groups.borrow_mut().push((guid, values));
        }
        Ok(Value::Object(a as ObjRef))
    }
}

pub(crate) fn register(reg: &mut Registry) {
    if let Some(t) = type_idx(CHART) {
        reg.replace_type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|_ex: &mut Execution, _args: &mut [Arg]| {
                    Ok(new_chart())
                })),
            },
        );
    }
    if let Some(t) = type_idx(APPEARANCE) {
        reg.replace_type_impl(
            t,
            TypeImpl {
                ctor: Some(Arc::new(|_ex: &mut Execution, _args: &mut [Arg]| {
                    Ok(Value::Object(new_appearance() as ObjRef))
                })),
            },
        );
        register_codec(t, Arc::new(AppearanceCodec));
    }
}

const NS_CHART: &str = "http://v8.1c.ru/8.2/data/chart";

const EX_SERIES: &str = r#"<realExSeriesData xmlns="http://v8.1c.ru/8.2/data/chart"><id>1</id><color>auto</color><line width="2" gap="false"><v8ui:style xsi:type="v8ui:ChartLineType">Solid</v8ui:style></line><marker>Auto</marker><text><v8:item><v8:lang>#</v8:lang><v8:content>Сводная</v8:content></v8:item></text><strIsChanged>false</strIsChanged><isExpand>false</isExpand><isIndicator>false</isIndicator><colorPriority>false</colorPriority></realExSeriesData>"#;
const MID1: &str = r#"<circleLabelType xmlns="http://v8.1c.ru/8.2/data/chart">None</circleLabelType><labelsDelimiter xmlns="http://v8.1c.ru/8.2/data/chart">, </labelsDelimiter><labelsLocation xmlns="http://v8.1c.ru/8.2/data/chart">Auto</labelsLocation><lbFormat xmlns="http://v8.1c.ru/8.2/data/chart"/><lbpFormat xmlns="http://v8.1c.ru/8.2/data/chart"/><labelsColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormTextColor</labelsColor><labelsFont xmlns="http://v8.1c.ru/8.2/data/chart" kind="AutoFont"/><transparentLabelsBkg xmlns="http://v8.1c.ru/8.2/data/chart">true</transparentLabelsBkg><labelsBkgColor xmlns="http://v8.1c.ru/8.2/data/chart">auto</labelsBkgColor><labelsBorder xmlns="http://v8.1c.ru/8.2/data/chart" width="1"><v8ui:style xsi:type="v8ui:ControlBorderType">Single</v8ui:style></labelsBorder><labelsBorderColor xmlns="http://v8.1c.ru/8.2/data/chart">auto</labelsBorderColor><circleExpandMode xmlns="http://v8.1c.ru/8.2/data/chart">None</circleExpandMode><chart3Dcrd xmlns="http://v8.1c.ru/8.2/data/chart">SouthWest</chart3Dcrd><title xmlns="http://v8.1c.ru/8.2/data/chart"/><isShowTitle xmlns="http://v8.1c.ru/8.2/data/chart">true</isShowTitle>"#;
const MID2: &str = r#"<ttlBorder xmlns="http://v8.1c.ru/8.2/data/chart" width="0"><v8ui:style xsi:type="v8ui:ControlBorderType">WithoutBorder</v8ui:style></ttlBorder><ttlBorderColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:BorderColor</ttlBorderColor><lgBorder xmlns="http://v8.1c.ru/8.2/data/chart" width="0"><v8ui:style xsi:type="v8ui:ControlBorderType">WithoutBorder</v8ui:style></lgBorder><lgBorderColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:BorderColor</lgBorderColor><chBorder xmlns="http://v8.1c.ru/8.2/data/chart" width="0"><v8ui:style xsi:type="v8ui:ControlBorderType">WithoutBorder</v8ui:style></chBorder><chBorderColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:BorderColor</chBorderColor><transparent xmlns="http://v8.1c.ru/8.2/data/chart">true</transparent><bkgColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormBackColor</bkgColor><isTrnspTtl xmlns="http://v8.1c.ru/8.2/data/chart">true</isTrnspTtl><ttlColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormBackColor</ttlColor><isTrnspLeg xmlns="http://v8.1c.ru/8.2/data/chart">true</isTrnspLeg><legColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormBackColor</legColor><isTrnspCh xmlns="http://v8.1c.ru/8.2/data/chart">true</isTrnspCh><chColor xmlns="http://v8.1c.ru/8.2/data/chart">#FFFFFF</chColor><ttlTxtColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormTextColor</ttlTxtColor><legTxtColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormTextColor</legTxtColor><chTxtColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:FormTextColor</chTxtColor><ttlFont xmlns="http://v8.1c.ru/8.2/data/chart" kind="AutoFont"/><legFont xmlns="http://v8.1c.ru/8.2/data/chart" kind="AutoFont"/><chFont xmlns="http://v8.1c.ru/8.2/data/chart" kind="AutoFont"/><isShowScale xmlns="http://v8.1c.ru/8.2/data/chart">true</isShowScale><isShowScaleVL xmlns="http://v8.1c.ru/8.2/data/chart">{VL}</isShowScaleVL><isShowSeriesScale xmlns="http://v8.1c.ru/8.2/data/chart">true</isShowSeriesScale><isShowPointsScale xmlns="http://v8.1c.ru/8.2/data/chart">true</isShowPointsScale><isShowValuesScale xmlns="http://v8.1c.ru/8.2/data/chart">true</isShowValuesScale><vsFormat xmlns="http://v8.1c.ru/8.2/data/chart"/>"#;
const MID3: &str = r#"<scaleLine xmlns="http://v8.1c.ru/8.2/data/chart" width="1" gap="false"><v8ui:style xsi:type="v8ui:ChartLineType">Solid</v8ui:style></scaleLine><scaleColor xmlns="http://v8.1c.ru/8.2/data/chart">auto</scaleColor><isAutoSeriesName xmlns="http://v8.1c.ru/8.2/data/chart">true</isAutoSeriesName><isAutoPointName xmlns="http://v8.1c.ru/8.2/data/chart">true</isAutoPointName><maxMode xmlns="http://v8.1c.ru/8.2/data/chart">NotDefined</maxMode><maxSeries xmlns="http://v8.1c.ru/8.2/data/chart">4</maxSeries><maxSeriesPrc xmlns="http://v8.1c.ru/8.2/data/chart">30</maxSeriesPrc><spaceMode xmlns="http://v8.1c.ru/8.2/data/chart">Half</spaceMode><baseVal xmlns="http://v8.1c.ru/8.2/data/chart">0</baseVal><isOutline xmlns="http://v8.1c.ru/8.2/data/chart">false</isOutline><realPiePoint xmlns="http://v8.1c.ru/8.2/data/chart">0</realPiePoint><realStockSeries xmlns="http://v8.1c.ru/8.2/data/chart">0</realStockSeries><isLight xmlns="http://v8.1c.ru/8.2/data/chart">true</isLight><isGradient xmlns="http://v8.1c.ru/8.2/data/chart">false</isGradient><isTransposition xmlns="http://v8.1c.ru/8.2/data/chart">false</isTransposition><hideBaseVal xmlns="http://v8.1c.ru/8.2/data/chart">false</hideBaseVal><dataTable xmlns="http://v8.1c.ru/8.2/data/chart">false</dataTable><dtVerLines xmlns="http://v8.1c.ru/8.2/data/chart">true</dtVerLines><dtHorLines xmlns="http://v8.1c.ru/8.2/data/chart">true</dtHorLines><dtHAlign xmlns="http://v8.1c.ru/8.2/data/chart">Right</dtHAlign><dtFormat xmlns="http://v8.1c.ru/8.2/data/chart"/><dtKeys xmlns="http://v8.1c.ru/8.2/data/chart">true</dtKeys><paletteKind xmlns="http://v8.1c.ru/8.2/data/chart">Auto</paletteKind><animation xmlns="http://v8.1c.ru/8.2/data/chart">Auto</animation>"#;
const MID4: &str = r#"<isTransposed xmlns="http://v8.1c.ru/8.2/data/chart">false</isTransposed><autoTransposition xmlns="http://v8.1c.ru/8.2/data/chart">false</autoTransposition><legendScrollEnable xmlns="http://v8.1c.ru/8.2/data/chart">false</legendScrollEnable><surfaceColor xmlns="http://v8.1c.ru/8.2/data/chart">#A90000</surfaceColor><radarScaleType xmlns="http://v8.1c.ru/8.2/data/chart">Circle</radarScaleType><gaugeValuesPresentation xmlns="http://v8.1c.ru/8.2/data/chart">Needle</gaugeValuesPresentation><gaugeQualityBands xmlns="http://v8.1c.ru/8.2/data/chart" useTextStr="false" useTooltipStr="false"/><beginGaugeAngle xmlns="http://v8.1c.ru/8.2/data/chart">0</beginGaugeAngle><endGaugeAngle xmlns="http://v8.1c.ru/8.2/data/chart">180</endGaugeAngle><gaugeThickness xmlns="http://v8.1c.ru/8.2/data/chart">5</gaugeThickness><gaugeLabelsLocation xmlns="http://v8.1c.ru/8.2/data/chart">InsideScale</gaugeLabelsLocation><gaugeLabelsArcDirection xmlns="http://v8.1c.ru/8.2/data/chart">false</gaugeLabelsArcDirection><gaugeBushThickness xmlns="http://v8.1c.ru/8.2/data/chart">4</gaugeBushThickness><gaugeBushColor xmlns="http://v8.1c.ru/8.2/data/chart">#A9A9A9</gaugeBushColor><autoMaxValue xmlns="http://v8.1c.ru/8.2/data/chart">true</autoMaxValue><userMaxValue xmlns="http://v8.1c.ru/8.2/data/chart">0</userMaxValue><autoMinValue xmlns="http://v8.1c.ru/8.2/data/chart">true</autoMinValue><userMinValue xmlns="http://v8.1c.ru/8.2/data/chart">0</userMinValue><elementsIsInit xmlns="http://v8.1c.ru/8.2/data/chart">false</elementsIsInit><titleIsInit xmlns="http://v8.1c.ru/8.2/data/chart">true</titleIsInit><legendIsInit xmlns="http://v8.1c.ru/8.2/data/chart">true</legendIsInit><chartIsInit xmlns="http://v8.1c.ru/8.2/data/chart">true</chartIsInit><elementsChart xmlns="http://v8.1c.ru/8.2/data/chart"><left>0</left><right>0.17</right><top>0</top><bottom>0</bottom></elementsChart><elementsLegend xmlns="http://v8.1c.ru/8.2/data/chart"><left>0.83</left><right>0</right><top>0.08</top><bottom>0</bottom></elementsLegend><elementsTitle xmlns="http://v8.1c.ru/8.2/data/chart"><left>0.83</left><right>0</right><top>0</top><bottom>0.92</bottom></elementsTitle><borderColor xmlns="http://v8.1c.ru/8.2/data/chart" xmlns:{P}="http://v8.1c.ru/8.1/data/ui/style">{P}:BorderColor</borderColor><border xmlns="http://v8.1c.ru/8.2/data/chart" width="0"><v8ui:style xsi:type="v8ui:ControlBorderType">WithoutBorder</v8ui:style></border><dataSourceDescription xmlns="http://v8.1c.ru/8.2/data/chart"/><isDataSourceMode xmlns="http://v8.1c.ru/8.2/data/chart">false</isDataSourceMode><isRandomizedNewValues xmlns="http://v8.1c.ru/8.2/data/chart">{RND}</isRandomizedNewValues>"#;
const TAIL: &str = r#"<splineStrain xmlns="http://v8.1c.ru/8.2/data/chart">95</splineStrain><translucencePercent xmlns="http://v8.1c.ru/8.2/data/chart">0</translucencePercent><funnelNeckHeightPercent xmlns="http://v8.1c.ru/8.2/data/chart">10</funnelNeckHeightPercent><funnelNeckWidthPercent xmlns="http://v8.1c.ru/8.2/data/chart">10</funnelNeckWidthPercent><funnelGapSumPercent xmlns="http://v8.1c.ru/8.2/data/chart">3</funnelGapSumPercent><multiStageLinkLine xmlns="http://v8.1c.ru/8.2/data/chart" width="1" gap="false"><v8ui:style xsi:type="v8ui:ChartLineType">Solid</v8ui:style></multiStageLinkLine><multiStageLinkColor xmlns="http://v8.1c.ru/8.2/data/chart">#000000</multiStageLinkColor><valuesAxis xmlns="http://v8.1c.ru/8.2/data/chart"/><pointsAxis xmlns="http://v8.1c.ru/8.2/data/chart"/>"#;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#xD;"),
            _ => out.push(c),
        }
    }
    out
}

fn text_xml(text: &str) -> String {
    format!(
        "<text><v8:item><v8:lang>#</v8:lang><v8:content>{}</v8:content></v8:item></text>",
        esc(text)
    )
}

fn format_xml(name: &str, f: &str) -> String {
    format!(
        "<{name}><v8:item><v8:lang>#</v8:lang><v8:content>{}</v8:content></v8:item></{name}>",
        esc(f)
    )
}

fn typed(ex: &mut Execution, v: &Value) -> Option<(String, String)> {
    let ty = ex.call_global("ТипЗнч", &mut [Arg::Val(v.clone())]).ok()?;
    let xt = ex.call_global("XMLТип", &mut [Arg::Val(ty)]).ok()?;
    if matches!(xt, Value::Undefined) {
        return None;
    }
    let name = ex.get_member(&xt, "ИмяТипа").ok()?;
    let uri = ex.get_member(&xt, "URIПространстваИмен").ok()?;
    let name = ex.present(&name).ok()?.to_string_lossy();
    let uri = ex.present(&uri).ok()?.to_string_lossy();
    let prefix = match uri.as_str() {
        "http://www.w3.org/2001/XMLSchema" => "xs",
        "http://v8.1c.ru/8.1/data/enterprise/current-config" | "" => "cfg",
        _ => return None,
    };
    let text = ex
        .call_global("XMLСтрока", &mut [Arg::Val(v.clone())])
        .ok()?;
    let text = ex.present(&text).ok()?.to_string_lossy();
    Some((format!("{prefix}:{name}"), text))
}

fn details_xml(v: &Value) -> Option<String> {
    let n = dcs_objects::details_number(v)?;
    Some(format!(
        "<valInfo xmlns:dcsdet=\"http://v8.1c.ru/8.1/data-composition-system/details\" xsi:type=\"dcsdet:DetailsID\">{n}</valInfo>"
    ))
}

fn enum_en(v: &Value) -> Option<&'static str> {
    bsl_stdlib::enums::as_enum_value(v).map(|e| e.name_en())
}

pub(crate) fn write_xdto(ex: &mut Execution, v: &Value, depth: usize) -> Option<String> {
    let p = format!("d{}p1", depth + 1);
    let body = chart_body(ex, v, &p)?;
    Some(format!("<uo:v>{body}</uo:v>"))
}

const STYLE_MARK: &str = "d0p0";

pub(crate) fn write_drawing_object(ex: &mut Execution, v: &Value) -> Option<String> {
    let body = chart_body(ex, v, STYLE_MARK)?;
    let body = body
        .replace(&format!(" xmlns=\"{NS_CHART}\""), "")
        .replace(
            &format!(" xmlns:{STYLE_MARK}=\"http://v8.1c.ru/8.1/data/ui/style\""),
            "",
        )
        .replace(&format!("{STYLE_MARK}:"), "style:");
    let mut out = String::with_capacity(body.len() + body.len() / 4);
    let mut rest = body.as_str();
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        let tail = &rest[lt + 1..];
        let (slash, name_start) = match tail.strip_prefix('/') {
            Some(t) => ("/", t),
            None => ("", tail),
        };
        let end = name_start.find([' ', '>', '/']).unwrap_or(name_start.len());
        let name = &name_start[..end];
        out.push('<');
        out.push_str(slash);
        if !name.contains(':') {
            out.push_str("d8p1:");
        }
        rest = name_start;
    }
    out.push_str(rest);
    Some(format!(
        "<object xmlns:d8p1=\"{NS_CHART}\" xsi:type=\"d8p1:Chart\">{out}</object>"
    ))
}

fn chart_body(ex: &mut Execution, v: &Value, p: &str) -> Option<String> {
    let Value::Object(o) = v else { return None };
    let chart = o.as_any().downcast_ref::<Chart>()?;
    let st = &chart.st;
    let chart_type = enum_en(st.chart_type.borrow().as_ref()?)?;
    let legend = st
        .legend
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<Props>())?
        .read("Расположение")?;
    let legend_none = match enum_en(&legend) {
        Some("None") => true,
        Some("Auto") => false,
        _ => return None,
    };
    let series = st.series.items.borrow().clone();
    let points = st.points.items.borrow().clone();
    let [s] = series.as_slice() else { return None };
    if s.read("Цвет").is_some() || points.iter().any(|p| p.read("Цвет").is_some()) {
        return None;
    }
    let extras = dcs_objects::chart_scales(v).unwrap_or_default();
    let mut out = String::new();
    let ns = NS_CHART;
    out.push_str(&format!(
        "<seriesCurId xmlns=\"{ns}\">2</seriesCurId><pointsCurId xmlns=\"{ns}\">{}</pointsCurId>\
<isSeriesDesign xmlns=\"{ns}\">true</isSeriesDesign><realSeriesCount xmlns=\"{ns}\">1</realSeriesCount>",
        points.len()
    ));
    let s_text = match s.read("Текст")? {
        Value::String(t) => t.to_string_lossy(),
        _ => return None,
    };
    let (key_ty, key) = typed(ex, &s.read("Значение")?)?;
    let fmt = |name: &str| match s.read(name) {
        Some(Value::String(f)) => Some(f.to_string_lossy()),
        _ => None,
    };
    let color = extras
        .series_color
        .clone()
        .unwrap_or_else(|| "auto".to_string());
    let marker = extras.marker.clone().unwrap_or_else(|| "Auto".to_string());
    out.push_str(&format!(
        "<realSeriesData xmlns=\"{ns}\"><id>2</id><color>{}</color><line width=\"2\" gap=\"false\">\
<v8ui:style xsi:type=\"v8ui:ChartLineType\">Solid</v8ui:style></line><marker>{}</marker>{}<strIsChanged>true</strIsChanged>\
<isExpand>false</isExpand><isIndicator>false</isIndicator><colorPriority>false</colorPriority><key xsi:type=\"{key_ty}\">{}</key>",
        esc(&color),
        esc(&marker),
        text_xml(&s_text),
        esc(&key)
    ));
    let s_details = s.read("Расшифровка").and_then(|d| details_xml(&d));
    if let Some(d) = &s_details {
        out.push_str(d);
    }
    if let Some(t) = &extras.trendlines {
        let mut tl = trendline_xml(t)?;
        if let Some(d) = &s_details {
            let details = d
                .replace("<valInfo ", "<details ")
                .replace("</valInfo>", "</details>");
            tl = tl.replace("<details xsi:nil=\"true\"/>", &details);
        }
        out.push_str(&tl);
    }
    if let Some(f) = fmt("ФорматЗначенийВПодписях") {
        out.push_str(&format_xml("valueLabelFormat", &f));
    }
    if let Some(f) = fmt("ФорматВТаблицеДанных") {
        out.push_str(&format_xml("dataTableLabelFormat", &f));
    }
    out.push_str("</realSeriesData>");
    out.push_str(EX_SERIES);
    out.push_str(&format!(
        "<isPointsDesign xmlns=\"{ns}\">true</isPointsDesign><realPointCount xmlns=\"{ns}\">{}</realPointCount>",
        points.len()
    ));
    let mut items = String::new();
    for (i, pt) in points.iter().enumerate() {
        let text = match pt.read("Текст")? {
            Value::String(t) => t.to_string_lossy(),
            _ => return None,
        };
        let (kt, kv) = typed(ex, &pt.read("Значение")?)?;
        let details = details_xml(&pt.read("Расшифровка")?)?;
        let priority = matches!(pt.read("ПриоритетЦвета"), Some(Value::Bool(true)));
        out.push_str(&format!(
            "<realPointData xmlns=\"{ns}\"><id>{}</id><color>auto</color><line width=\"2\" gap=\"false\">\
<v8ui:style xsi:type=\"v8ui:ChartLineType\">Solid</v8ui:style></line><marker>Rect</marker>{}<strIsChanged>true</strIsChanged>\
<isExpand>false</isExpand><isIndicator>false</isIndicator><colorPriority>{priority}</colorPriority><key xsi:type=\"{kt}\">{}</key>{details}</realPointData>",
            i + 1,
            text_xml(&text),
            esc(&kv)
        ));
        let cell = st.found(pt, s)?;
        let value = cell.read("Значение")?;
        if !matches!(value, Value::Number(_)) {
            return None;
        }
        let (vt, vv) = typed(ex, &value)?;
        let vd = details_xml(&cell.read("Расшифровка")?)?;
        if !matches!(cell.read("Подсказка"), Some(Value::String(t)) if t.is_empty()) {
            return None;
        }
        items.push_str(&format!(
            "<item><valData xsi:type=\"{vt}\">{}</valData>{vd}<toolTip/></item>",
            esc(&vv)
        ));
    }
    out.push_str(&format!(
        "<curSeries xmlns=\"{ns}\">0</curSeries><curPoint xmlns=\"{ns}\">{}</curPoint><chartType xmlns=\"{ns}\">{chart_type}</chartType>",
        points.len().saturating_sub(1)
    ));
    out.push_str(&MID1.replace("{P}", p));
    out.push_str(&format!(
        "<isShowLegend xmlns=\"{ns}\">{}</isShowLegend>",
        !legend_none
    ));
    let grid_hidden = extras
        .values
        .as_deref()
        .and_then(|x| scale_text(x, "gridLinesShowMode"))
        .is_some_and(|m| m == "DontShow");
    out.push_str(
        &MID2
            .replace("{P}", p)
            .replace("{VL}", if grid_hidden { "false" } else { "true" }),
    );
    let points_scale = match &extras.points {
        Some(x) => Some(scale_children(x)?),
        None => None,
    };
    let values_scale = match &extras.values {
        Some(x) => Some(scale_children(x)?),
        None => None,
    };
    let orientation = extras
        .points
        .as_deref()
        .and_then(label_orientation)
        .unwrap_or_else(|| "Auto".to_string());
    out.push_str(&format!(
        "<xLabelsOrientation xmlns=\"{ns}\">{}</xLabelsOrientation>",
        esc(&orientation)
    ));
    let mid3 = MID3.replace("{P}", p);
    let mid3 = match &extras.palette {
        Some(k) => mid3.replace(">Auto</paletteKind>", &format!(">{}</paletteKind>", esc(k))),
        None => mid3,
    };
    out.push_str(&mid3);
    out.push_str(&format!("<rebuildTime xmlns=\"{ns}\">0</rebuildTime>"));
    out.push_str(
        &MID4
            .replace("{P}", p)
            .replace("{RND}", if st.demo.get() { "true" } else { "false" }),
    );
    if !items.is_empty() {
        out.push_str(&format!(
            "<realDataItems xmlns=\"{ns}\">{items}</realDataItems>"
        ));
    }
    if let Some(sp) = &extras.spline {
        out.push_str(&format!(
            "<splineMode xmlns=\"{ns}\">{}</splineMode>",
            esc(sp)
        ));
    }
    out.push_str(&TAIL.replace("{P}", p));
    if let Some(x) = &points_scale {
        out.push_str(&format!("<pointsScale xmlns=\"{ns}\">{x}</pointsScale>"));
    }
    if let Some(x) = &values_scale {
        out.push_str(&format!("<valuesScale xmlns=\"{ns}\">{x}</valuesScale>"));
    } else if let Some(t) = &extras.values_title {
        let title = esc(t);
        out.push_str(&format!(
            "<valuesScale xmlns=\"{ns}\"><titleText><v8:item><v8:lang>#</v8:lang><v8:content>{title}</v8:content>\
</v8:item></titleText><titleArea><font kind=\"AutoFont\"/><textColor>auto</textColor><backColor>auto</backColor>\
<border width=\"1\"><v8ui:style xsi:type=\"v8ui:ControlBorderType\">WithoutBorder</v8ui:style></border>\
<borderColor>auto</borderColor></titleArea></valuesScale>"
        ));
    }
    if let Some(k) = &extras.palette {
        out.push_str(&format!(
            "<colorPaletteDescription xmlns=\"{ns}\"><colorPalette>{}</colorPalette></colorPaletteDescription>",
            esc(k)
        ));
    }
    if legend_none {
        out.push_str(&format!(
            "<legendPlacement xmlns=\"{ns}\">None</legendPlacement>"
        ));
    }
    Some(out)
}

fn trendline_xml(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let tl = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "trendLine")?;
    let mut out = String::from("<trendline>");
    for c in tl.children().filter(|c| c.is_element()) {
        write_node(&mut out, c)?;
    }
    out.push_str("</trendline>");
    Some(out)
}

fn known_prefix(ns: &str) -> Option<&'static str> {
    Some(match ns {
        "http://v8.1c.ru/8.1/data/ui" => "v8ui",
        "http://v8.1c.ru/8.1/data/core" => "v8",
        "http://www.w3.org/2001/XMLSchema-instance" => "xsi",
        "http://www.w3.org/2001/XMLSchema" => "xs",
        _ => return None,
    })
}

fn qname(ns: Option<&str>, local: &str) -> Option<String> {
    match ns {
        None => Some(local.to_string()),
        Some(n) if n == NS_CHART => Some(local.to_string()),
        Some(n) => Some(format!("{}:{local}", known_prefix(n)?)),
    }
}

fn write_node(out: &mut String, n: roxmltree::Node<'_, '_>) -> Option<()> {
    let name = qname(n.tag_name().namespace(), n.tag_name().name())?;
    out.push('<');
    out.push_str(&name);
    for a in n.attributes() {
        let an = match a.namespace() {
            None => a.name().to_string(),
            Some(ns) => format!("{}:{}", known_prefix(ns)?, a.name()),
        };
        let value = if a.namespace() == Some("http://www.w3.org/2001/XMLSchema-instance")
            && a.name() == "type"
        {
            match a.value().split_once(':') {
                Some((p, local)) => qname(n.lookup_namespace_uri(Some(p)), local)?,
                None => qname(n.lookup_namespace_uri(None), a.value())?,
            }
        } else {
            a.value().to_string()
        };
        out.push_str(&format!(" {an}=\"{}\"", esc(&value)));
    }
    let elements: Vec<_> = n.children().filter(|c| c.is_element()).collect();
    let text = n.text().unwrap_or("");
    if elements.is_empty() && text.is_empty() {
        out.push_str("/>");
        return Some(());
    }
    out.push('>');
    if elements.is_empty() {
        out.push_str(&esc(text));
    }
    for c in elements {
        write_node(out, c)?;
    }
    out.push_str(&format!("</{name}>"));
    Some(())
}

fn scale_children(xml: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let mut out = String::new();
    for c in doc.root_element().children().filter(|c| c.is_element()) {
        write_node(&mut out, c)?;
    }
    Some(out)
}

fn label_orientation(xml: &str) -> Option<String> {
    scale_text(xml, "labelOrientation")
}

fn scale_text(xml: &str, name: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    doc.root_element()
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_string())
}
