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
