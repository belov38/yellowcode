use std::any::Any;
use std::rc::Rc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};

use super::{WeakShared, stop};

const WHAT: &str = "ТабличныйДокумент";

pub(super) fn sheet_value(bridge: &WeakShared, form: usize, attr: usize, ty: TypeId) -> VmValue {
    VmValue::Object(Rc::new(SheetObject {
        bridge: bridge.clone(),
        form,
        attr,
        ty,
    }))
}

pub(super) fn area_type() -> TypeId {
    platform_catalog::catalog()
        .find_type("ОбластьЯчеекТабличногоДокумента")
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn selected_areas_type() -> TypeId {
    platform_catalog::catalog()
        .find_type("ВыделенныеОбластиТабличногоДокумента")
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

pub(super) fn area_value(form: usize, attr: usize, name: String, rect: [u32; 4]) -> VmValue {
    VmValue::Object(Rc::new(AreaObject {
        form,
        attr,
        name,
        rect,
        cell: None,
        hidden: false,
    }))
}

pub(super) fn selected_area(form: usize, attr: usize, rect: [u32; 4]) -> VmValue {
    VmValue::Object(Rc::new(AreaObject {
        form,
        attr,
        name: corners_name(rect),
        rect,
        cell: None,
        hidden: false,
    }))
}

pub(super) fn corners_name([r0, c0, r1, c1]: [u32; 4]) -> String {
    let one = format!("R{}C{}", r0 + 1, c0 + 1);
    if (r0, c0) == (r1, c1) {
        one
    } else {
        format!("{one}:R{}C{}", r1 + 1, c1 + 1)
    }
}

pub(super) fn area_of(v: &VmValue) -> Option<(usize, usize, [u32; 4])> {
    let VmValue::Object(o) = v else {
        return None;
    };
    o.as_any()
        .downcast_ref::<AreaObject>()
        .map(|a| (a.form, a.attr, a.rect))
}

fn num(n: u32) -> VmValue {
    VmValue::Number(bsl_prim::Number::from_i64(i64::from(n)))
}

fn not_here(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(stop(
        ex,
        &format!(
            "{what}: a value of the server is not looked into on this client (not implemented)"
        ),
        false,
    ))
}

const AREA: MemberId = MemberId(0);
const HEIGHT: MemberId = MemberId(1);
const WIDTH: MemberId = MemberId(2);
const LEVELS: MemberId = MemberId(3);
const SHOW_LEVEL: MemberId = MemberId(4);
const CURRENT_AREA: MemberId = MemberId(5);
const SELECTED_AREAS: MemberId = MemberId(6);

struct SheetObject {
    bridge: WeakShared,
    form: usize,
    attr: usize,
    ty: TypeId,
}

impl HostObject for SheetObject {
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
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        match fold_name(name).as_ref() {
            "область" | "area" => Ok(Some(AREA)),
            "высотатаблицы" | "tableheight" => Ok(Some(HEIGHT)),
            "ширинатаблицы" | "tablewidth" => Ok(Some(WIDTH)),
            "количествоуровнейгруппировокстрок" | "rowgrouplevelcount" => {
                Ok(Some(LEVELS))
            }
            "показатьуровеньгруппировокстрок" | "showrowgrouplevel" => {
                Ok(Some(SHOW_LEVEL))
            }
            "текущаяобласть" | "currentarea" => Ok(Some(CURRENT_AREA)),
            "выделенныеобласти" | "selectedareas" => Ok(Some(SELECTED_AREAS)),
            _ => Err(stop(
                ex,
                &format!(
                    "{WHAT}.{name}: a value of the server is not looked into on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match m {
            AREA => Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(4),
            }),
            HEIGHT | WIDTH | CURRENT_AREA | SELECTED_AREAS => Some(MemberKind::Property {
                readable: true,
                writable: false,
            }),
            LEVELS => Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }),
            SHOW_LEVEL => Some(MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(2),
            }),
            _ => None,
        }
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        if m == SELECTED_AREAS {
            return Ok(VmValue::Object(Rc::new(SelectedAreasObject {
                bridge: self.bridge.clone(),
                form: self.form,
                attr: self.attr,
            })));
        }
        if m == CURRENT_AREA {
            let b = self.bridge.upgrade().ok_or_else(|| {
                HostError::text("Сеанс клиента закрыт", "The client session is closed")
            })?;
            let bb = b.borrow();
            let run = bb.frm(self.form);
            let rect = run
                .items()
                .iter()
                .filter(|i| {
                    i.data_path.as_deref().and_then(|p| run.sheet_attribute(p)) == Some(self.attr)
                })
                .find_map(|i| run.current_area(i.id));
            let (name, rect) = match rect {
                Some(r) => (
                    run.sheet_area_at(self.attr, r)
                        .unwrap_or_else(|| corners_name(r)),
                    r,
                ),
                None => ("R1C1".to_string(), [0, 0, 0, 0]),
            };
            return Ok(area_value(self.form, self.attr, name, rect));
        }
        if m != HEIGHT && m != WIDTH {
            return Err(HostError::text("Нет свойства", "No property").into());
        }
        let b = self.bridge.upgrade().ok_or_else(|| {
            HostError::text("Сеанс клиента закрыт", "The client session is closed")
        })?;
        let size = b.borrow().frm(self.form).sheet_size(self.attr);
        match size {
            Ok((h, w)) => Ok(num(if m == HEIGHT { h } else { w })),
            Err(e) => Err(CallError::Exc(stop(
                ex,
                &format!("{e} (not implemented)"),
                false,
            ))),
        }
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        if m == LEVELS || m == SHOW_LEVEL {
            return self.groups(ex, m, args);
        }
        if m != AREA {
            return Err(not_here(ex, WHAT));
        }
        if let [a, b, c, d] = args {
            return self.cell(ex, [a, b, c, d]);
        }
        let name = match args {
            [a] => match super::values::arg_value(ex, a)? {
                VmValue::String(s) => s.to_string_lossy(),
                _ => return Err(not_here(ex, &format!("{WHAT}.Область by coordinates"))),
            },
            _ => return Err(not_here(ex, &format!("{WHAT}.Область by coordinates"))),
        };
        let Some(b) = self.bridge.upgrade() else {
            return Err(
                HostError::text("Сеанс клиента закрыт", "The client session is closed").into(),
            );
        };
        let found = b.borrow().frm(self.form).sheet_area(self.attr, &name);
        match found {
            Ok((name, rect)) => Ok(area_value(self.form, self.attr, name, rect)),
            Err(e) => Err(CallError::Exc(stop(
                ex,
                &format!("{e} (not implemented)"),
                false,
            ))),
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(WHAT)))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<SheetObject>()?;
        Some(o.form == self.form && o.attr == self.attr)
    }
}

impl SheetObject {
    fn groups(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let b = self.bridge.upgrade().ok_or_else(|| {
            HostError::text("Сеанс клиента закрыт", "The client session is closed")
        })?;
        if m == LEVELS {
            let n = b.borrow().frm(self.form).sheet_group_levels(self.attr);
            return match n {
                Ok(n) => Ok(num(n)),
                Err(e) => Err(CallError::Exc(stop(
                    ex,
                    &format!("{e} (not implemented)"),
                    false,
                ))),
            };
        }
        let level = match args {
            [a] => match super::values::arg_value(ex, a)? {
                VmValue::Number(x) => u32::try_from(x.trunc().to_i64().unwrap_or(-1)).ok(),
                _ => None,
            },
            _ => None,
        };
        let Some(level) = level else {
            return Err(not_here(
                ex,
                &format!("{WHAT}.ПоказатьУровеньГруппировокСтрок of these parameters"),
            ));
        };
        let r = b
            .borrow_mut()
            .frm_mut(self.form)
            .sheet_show_level(self.attr, level);
        match r {
            Ok(()) => Ok(VmValue::Undefined),
            Err(e) => Err(CallError::Exc(stop(
                ex,
                &format!("{e} (not implemented)"),
                false,
            ))),
        }
    }

    fn cell(&self, ex: &mut Execution, args: [&mut Arg; 4]) -> CallResult<VmValue> {
        let mut n = [0u32; 4];
        for (slot, a) in n.iter_mut().zip(args) {
            *slot = match super::values::arg_value(ex, a)? {
                VmValue::Number(x) => u32::try_from(x.trunc().to_i64().unwrap_or(-1))
                    .ok()
                    .filter(|v| *v > 0)
                    .ok_or_else(|| not_here(ex, &format!("{WHAT}.Область of a coordinate {x}")))?,
                _ => {
                    return Err(not_here(
                        ex,
                        &format!("{WHAT}.Область of a coordinate not a number"),
                    ));
                }
            };
        }
        let [r0, c0, r1, c1] = n;
        if (r0, c0) != (r1, c1) {
            return Err(not_here(
                ex,
                &format!("{WHAT}.Область of more cells by coordinates"),
            ));
        }
        let b = self.bridge.upgrade().ok_or_else(|| {
            HostError::text("Сеанс клиента закрыт", "The client session is closed")
        })?;
        let (text, hidden) = {
            let bb = b.borrow();
            let run = bb.frm(self.form);
            (
                run.sheet_cell_text(self.attr, r0, c0),
                run.sheet_row_hidden(self.attr, r0).unwrap_or(false),
            )
        };
        match text {
            Ok(t) => {
                let rect = [r0 - 1, c0 - 1, r0 - 1, c0 - 1];
                Ok(VmValue::Object(Rc::new(AreaObject {
                    form: self.form,
                    attr: self.attr,
                    name: corners_name(rect),
                    rect,
                    cell: Some(t),
                    hidden,
                })))
            }
            Err(e) => Err(CallError::Exc(stop(
                ex,
                &format!("{e} (not implemented)"),
                false,
            ))),
        }
    }
}

const AREA_PROPS: [&str; 7] = [
    "Имя",
    "Верх",
    "Низ",
    "Лево",
    "Право",
    "ТипОбласти",
    "Расшифровка",
];
const CELL_PROPS: [&str; 3] = ["Видимость", "Текст", "СодержитЗначение"];

fn area_member(name: &str) -> Option<(MemberId, &'static str)> {
    let c = platform_catalog::catalog();
    let n = fold_name(name);
    c.type_info(c.find_type("ОбластьЯчеекТабличногоДокумента")?)
        .properties
        .iter()
        .enumerate()
        .find(|(_, p)| fold_name(&p.name_ru) == n || fold_name(&p.name_en) == n)
        .and_then(|(i, p)| Some((MemberId(u32::try_from(i).ok()?), p.name_ru.as_str())))
}

fn area_member_name(m: MemberId) -> Option<&'static str> {
    let c = platform_catalog::catalog();
    c.type_info(c.find_type("ОбластьЯчеекТабличногоДокумента")?)
        .properties
        .get(m.0 as usize)
        .map(|p| p.name_ru.as_str())
}

struct AreaObject {
    form: usize,
    attr: usize,
    name: String,
    rect: [u32; 4],
    cell: Option<String>,
    hidden: bool,
}

impl HostObject for AreaObject {
    fn type_id(&self) -> TypeId {
        area_type()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        let found = area_member(name)
            .filter(|(_, ru)| {
                AREA_PROPS.contains(ru) || (self.cell.is_some() && CELL_PROPS.contains(ru))
            })
            .map(|(m, _)| m);
        match found {
            Some(m) => Ok(Some(m)),
            None => Err(stop(
                ex,
                &format!(
                    "{WHAT}.Область.{name}: a value of the server is not looked into on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        area_member_name(m).map(|_| MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let [r0, c0, r1, c1] = self.rect;
        let name = area_member_name(m).unwrap_or("?");
        if CELL_PROPS.contains(&name) && self.cell.is_none() {
            return Err(not_here(ex, &format!("{WHAT}.Область.{name}")));
        }
        Ok(match name {
            "Имя" => VmValue::String(Str::from(self.name.as_str())),
            "Верх" => num(r0 + 1),
            "Низ" => num(r1 + 1),
            "Лево" => num(c0 + 1),
            "Право" => num(c1 + 1),
            "ТипОбласти" => {
                bsl_stdlib::api::system_enum_value("SpreadsheetDocumentCellAreaType", "Rectangle")
                    .ok_or_else(|| {
                    HostError::text(
                        "Нет значения ТипОбластиЯчеекТабличногоДокумента.Прямоугольник",
                        "No value SpreadsheetDocumentCellAreaType.Rectangle",
                    )
                })?
            }
            "Видимость" => VmValue::Bool(!self.hidden),
            "СодержитЗначение" => VmValue::Bool(false),
            "Текст" => VmValue::String(Str::from(self.cell.as_deref().unwrap_or_default())),
            "Расшифровка" => VmValue::Undefined,
            other => return Err(not_here(ex, &format!("{WHAT}.Область.{other}"))),
        })
    }
    fn set(&self, ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(not_here(ex, &format!("{WHAT}.Область.Имя set")))
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(not_here(ex, &format!("{WHAT}.Область")))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.name.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<AreaObject>()?;
        Some(o.form == self.form && o.attr == self.attr && o.rect == self.rect)
    }
}

fn selected_areas_member(name: &str) -> Option<(MemberId, &'static str)> {
    let c = platform_catalog::catalog();
    let n = fold_name(name);
    let info = c.type_info(c.find_type("ВыделенныеОбластиТабличногоДокумента")?);
    let base = info.properties.len();
    info.methods
        .iter()
        .enumerate()
        .find(|(_, m)| fold_name(&m.name_ru) == n || fold_name(&m.name_en) == n)
        .and_then(|(i, m)| Some((MemberId(u32::try_from(base + i).ok()?), m.name_ru.as_str())))
}

fn selected_areas_member_name(m: MemberId) -> Option<&'static str> {
    let c = platform_catalog::catalog();
    let info = c.type_info(c.find_type("ВыделенныеОбластиТабличногоДокумента")?);
    let idx = (m.0 as usize).checked_sub(info.properties.len())?;
    info.methods.get(idx).map(|m| m.name_ru.as_str())
}

const SELECTED_AREAS_METHODS: [&str; 3] = ["Количество", "Получить", "Индекс"];

struct SelectedAreasObject {
    bridge: WeakShared,
    form: usize,
    attr: usize,
}

impl SelectedAreasObject {
    fn rects(&self) -> CallResult<Vec<[u32; 4]>> {
        let b = self.bridge.upgrade().ok_or_else(|| {
            HostError::text("Сеанс клиента закрыт", "The client session is closed")
        })?;
        let bb = b.borrow();
        let run = bb.frm(self.form);
        let rect = run
            .items()
            .iter()
            .filter(|i| {
                i.data_path.as_deref().and_then(|p| run.sheet_attribute(p)) == Some(self.attr)
            })
            .find_map(|i| run.current_area(i.id));
        if let Some(r) = rect {
            return Ok(vec![r]);
        }
        if bb.session.is_interface_85() {
            return Ok(Vec::new());
        }
        Ok(vec![[0, 0, 0, 0]])
    }

    fn item_at(&self, index: usize) -> CallResult<VmValue> {
        let rects = self.rects()?;
        let Some(&r) = rects.get(index) else {
            return Err(HostError::text(
                "Значение индекса выходит за пределы диапазона",
                "Index value is out of range",
            )
            .into());
        };
        Ok(selected_area(self.form, self.attr, r))
    }
}

impl HostObject for SelectedAreasObject {
    fn type_id(&self) -> TypeId {
        selected_areas_type()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        let found = selected_areas_member(name)
            .filter(|(_, ru)| SELECTED_AREAS_METHODS.contains(ru))
            .map(|(m, _)| m);
        match found {
            Some(m) => Ok(Some(m)),
            None => Err(stop(
                ex,
                &format!(
                    "ВыделенныеОбластиТабличногоДокумента.{name}: a value of the server is not looked into on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        match selected_areas_member_name(m)? {
            "Количество" => Some(MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            }),
            "Получить" | "Индекс" => Some(MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            }),
            _ => None,
        }
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        match selected_areas_member_name(m) {
            Some("Количество") => {
                let len = u32::try_from(self.rects()?.len()).unwrap_or(u32::MAX);
                Ok(num(len))
            }
            Some("Получить") => {
                let [a] = args else {
                    return Err(HostError::text("Неверные параметры", "Invalid arguments").into());
                };
                let idx = match super::values::arg_value(ex, a)? {
                    VmValue::Number(x) => usize::try_from(x.trunc().to_i64().unwrap_or(-1)).ok(),
                    _ => None,
                };
                let Some(idx) = idx else {
                    return Err(HostError::text(
                        "Значение индекса выходит за пределы диапазона",
                        "Index value is out of range",
                    )
                    .into());
                };
                self.item_at(idx)
            }
            Some("Индекс") => {
                let [a] = args else {
                    return Err(HostError::text("Неверные параметры", "Invalid arguments").into());
                };
                let target = super::values::arg_value(ex, a)?;
                let rects = self.rects()?;
                let pos = area_of(&target)
                    .filter(|(f, at, _)| *f == self.form && *at == self.attr)
                    .and_then(|(_, _, r)| rects.iter().position(|x| *x == r));
                Ok(VmValue::Number(bsl_prim::Number::from_i64(
                    pos.map_or(-1, |i| i as i64),
                )))
            }
            other => Err(not_here(
                ex,
                &format!(
                    "ВыделенныеОбластиТабличногоДокумента.{}",
                    other.unwrap_or("?")
                ),
            )),
        }
    }
    fn index_get(&self, _ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        let idx = match key {
            VmValue::Number(x) => usize::try_from(x.trunc().to_i64().unwrap_or(-1)).ok(),
            _ => None,
        };
        let Some(idx) = idx else {
            return Err(HostError::text(
                "Значение индекса выходит за пределы диапазона",
                "Index value is out of range",
            )
            .into());
        };
        self.item_at(idx)
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        self.rects().ok().map(|v| v.len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        self.item_at(i)
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("Выделенные области табличного документа")))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<SelectedAreasObject>()?;
        Some(o.form == self.form && o.attr == self.attr)
    }
}
