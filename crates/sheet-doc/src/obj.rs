use crate::model::{Area, Cell, Kind, Sheet};
use bsl_prim::Str;
use bsl_stdlib::bind::{arg_bool, arg_i64, arg_str, arg_value, is_given, msg, type_mismatch};
use bsl_vm::{
    Arg, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, MsgRef, TypeId,
    TypeIdx, Value,
};
use std::any::Any;
use std::cell::{RefCell, RefMut};
use std::rc::{Rc, Weak};

pub(crate) const DOC: &str = "SpreadsheetDocument";
pub(crate) const RANGE: &str = "SpreadsheetDocumentRange";
const PARAMS: &str = "SpreadsheetDocumentTemplateParameters";
const AREAS: &str = "SpreadsheetDocumentAreaCollection";
const DRAWINGS: &str = "SpreadsheetDocumentDrawingCollection";
const DRAWING: &str = "SpreadsheetDocumentDrawing";

const KEY_BASE: u32 = 0x1000_0000;

pub(crate) fn catalog_type(id: &str) -> Option<TypeIdx> {
    platform_catalog::catalog().find_type(id)
}

fn type_name(id: &str) -> &'static str {
    catalog_type(id).map_or("", |t| {
        platform_catalog::catalog().type_info(t).name_ru.as_str()
    })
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

pub(crate) fn refuse(id: &str, member: &str) -> bsl_vm::CallError {
    HostError::not_implemented(type_name(id), member).into()
}

fn value_mismatch(param: usize) -> HostError {
    let mut e = HostError::key(msg::VALUE_MISMATCH);
    if let MsgRef::Key(k) = &mut e.msg {
        k.args = vec![param.to_string()];
    }
    e
}

fn enum_value(t: &str, v: &str) -> Value {
    catalog_type(t)
        .and_then(|t| bsl_stdlib::enums::enum_value(t, v))
        .unwrap_or(Value::Undefined)
}

fn enum_name(v: &Value) -> Option<&'static str> {
    v.as_object()?
        .as_any()
        .downcast_ref::<bsl_stdlib::enums::EnumValue>()
        .map(|e| e.name_en())
}

fn num(n: u32) -> Value {
    Value::from(i64::from(n))
}

fn doc_defaults() -> Vec<(&'static str, Value)> {
    vec![("WindowOptionsKey", Value::from(""))]
}

pub(crate) struct Doc {
    me: Weak<Doc>,
    pub(crate) ty: TypeIdx,
    pub(crate) sheet: RefCell<Sheet>,
    props: RefCell<Vec<(&'static str, Value)>>,
    props_changed: std::cell::Cell<bool>,
    pub(crate) drawings: RefCell<Vec<Rc<Drawing>>>,
    source: RefCell<Option<Rc<str>>>,
    open_row_groups: RefCell<Vec<OpenRowGroup>>,
    auto_row_groups: RefCell<Vec<Vec<AutoLevel>>>,
    pub(crate) current: RefCell<Option<(Area, Option<String>)>>,
}

struct AutoLevel {
    level: i64,
    start: u32,
    title: Option<(String, String)>,
    collapsed: bool,
}

struct OpenRowGroup {
    title: Option<(String, String)>,
    collapsed: bool,
    start: u32,
}

pub(crate) fn new_doc(sheet: Sheet) -> Option<Rc<Doc>> {
    let ty = catalog_type(DOC)?;
    Some(Rc::new_cyclic(|me| Doc {
        me: me.clone(),
        ty,
        sheet: RefCell::new(sheet),
        props: RefCell::new(doc_defaults()),
        props_changed: std::cell::Cell::new(false),
        drawings: RefCell::new(Vec::new()),
        source: RefCell::new(None),
        open_row_groups: RefCell::new(Vec::new()),
        auto_row_groups: RefCell::new(Vec::new()),
        current: RefCell::new(None),
    }))
}

pub(crate) fn construct(_: &mut Execution, _: &mut [Arg]) -> CallResult<Value> {
    new_doc(Sheet::default())
        .map(|d| Value::Object(d))
        .ok_or_else(|| refuse(DOC, "Новый"))
}

pub(crate) struct DocParts {
    pub(crate) ty: TypeIdx,
    pub(crate) props: Vec<(&'static str, Value)>,
    pub(crate) props_changed: bool,
    pub(crate) has_drawings: bool,
    pub(crate) source: Option<Rc<str>>,
}

pub(crate) fn doc_from_parts(
    ty: TypeIdx,
    sheet: Sheet,
    props: Vec<(&'static str, Value)>,
    props_changed: bool,
    source: Option<Rc<str>>,
) -> Option<Rc<Doc>> {
    Some(Rc::new_cyclic(|me| Doc {
        me: me.clone(),
        ty,
        sheet: RefCell::new(sheet),
        props: RefCell::new(props),
        props_changed: std::cell::Cell::new(props_changed),
        drawings: RefCell::new(Vec::new()),
        source: RefCell::new(source),
        open_row_groups: RefCell::new(Vec::new()),
        auto_row_groups: RefCell::new(Vec::new()),
        current: RefCell::new(None),
    }))
}

pub(crate) fn doc_of(v: &Value) -> Option<Rc<Doc>> {
    v.as_object()?.as_any().downcast_ref::<Doc>()?.me.upgrade()
}

impl Doc {
    pub(crate) fn sheet_mut(&self) -> RefMut<'_, Sheet> {
        self.forget_source();
        self.sheet.borrow_mut()
    }

    pub(crate) fn forget_source(&self) {
        self.source.replace(None);
    }

    pub(crate) fn set_source(&self, text: Rc<str>) {
        self.source.replace(Some(text));
    }

    pub(crate) fn source(&self) -> Option<Rc<str>> {
        self.source.borrow().clone()
    }

    pub(crate) fn parts(&self) -> DocParts {
        DocParts {
            ty: self.ty,
            props: self.props.borrow().clone(),
            props_changed: self.props_changed.get(),
            has_drawings: !self.drawings.borrow().is_empty(),
            source: self.source(),
        }
    }

    pub(crate) fn has_default_props(&self) -> bool {
        !self.props_changed.get()
    }

    pub(crate) fn rc(&self) -> CallResult<Rc<Doc>> {
        self.me.upgrade().ok_or_else(|| refuse(DOC, ""))
    }

    fn area_of(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<(Area, String)> {
        let given: Vec<bool> = (0..4).map(|i| is_given(args.get(i))).collect();
        if args.get(4).is_some_and(|a| is_given(Some(a))) {
            return Err(refuse(DOC, "Область: ФорматСтрок"));
        }
        if !given.iter().any(|g| *g) {
            return Ok((Area::table(), String::new()));
        }
        let first = arg_value(ex, args.first())?;
        if let Value::String(s) = &first {
            if given.iter().skip(1).any(|g| *g) {
                return Err(type_mismatch(2).into());
            }
            let name = s.to_string_lossy();
            return self
                .sheet
                .borrow()
                .resolve(&name)
                .ok_or_else(|| value_mismatch(1).into());
        }
        let mut n = [None; 4];
        for (i, slot) in n.iter_mut().enumerate() {
            if given.get(i).copied().unwrap_or(false) {
                let v = arg_i64(ex, args.get(i), i + 1)?;
                let v = u32::try_from(v.max(1) - 1).map_err(|_| value_mismatch(i + 1))?;
                *slot = Some(v);
            }
        }
        let area = match n {
            [Some(r1), Some(c1), r2, c2] => {
                let r2 = r2.unwrap_or(r1);
                let c2 = c2.unwrap_or(c1);
                Area::rect(r1.min(r2), c1.min(c2), r1.max(r2), c1.max(c2))
            }
            [Some(r1), None, r2, None] => {
                let r2 = r2.unwrap_or(r1);
                Area::rows(r1.min(r2), r1.max(r2))
            }
            [None, Some(c1), _, c2] => {
                let c2 = c2.unwrap_or(c1);
                Area::columns(c1.min(c2), c1.max(c2))
            }
            _ => return Err(value_mismatch(1).into()),
        };
        Ok((area, String::new()))
    }

    fn prop(&self, en: &str) -> Option<Value> {
        self.props
            .borrow()
            .iter()
            .find(|(n, _)| *n == en)
            .map(|(_, v)| v.clone())
    }

    fn start_row_group(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        if self.read_only() {
            return Err(refuse(DOC, "НачатьГруппуСтрок (только просмотр)"));
        }
        let title = match args.first() {
            None => None,
            Some(a) if !is_given(Some(a)) => None,
            Some(_) => match arg_value(ex, args.first())? {
                Value::Undefined => None,
                Value::String(s) => Some((self.language_mark(), s.to_string_lossy())),
                _ => return Err(refuse(DOC, "НачатьГруппуСтрок (текст не строкой)")),
            },
        };
        let open = match args.get(1) {
            None => true,
            Some(a) if !is_given(Some(a)) => true,
            Some(_) => match arg_value(ex, args.get(1))? {
                Value::Bool(b) => b,
                Value::Undefined => return Err(type_mismatch(2).into()),
                _ => return Err(refuse(DOC, "НачатьГруппуСтрок (открыта не булевым)")),
            },
        };
        let start = self.sheet.borrow().height;
        self.open_row_groups.borrow_mut().push(OpenRowGroup {
            title,
            collapsed: !open,
            start,
        });
        Ok(Value::Undefined)
    }

    fn end_row_group(&self) -> CallResult<Value> {
        if self.read_only() {
            return Err(refuse(DOC, "ЗакончитьГруппуСтрок (только просмотр)"));
        }
        let Some(top) = self
            .open_row_groups
            .borrow()
            .last()
            .map(|g| (g.title.clone(), g.collapsed, g.start))
        else {
            return Err(HostError::key("moxel:IDS_DISP_E_GROUPNOTSTARTED").into());
        };
        let (title, collapsed, start) = top;
        let height = self.sheet.borrow().height;
        self.group_rows("ЗакончитьГруппуСтрок", start, height, title, collapsed)?;
        self.open_row_groups.borrow_mut().pop();
        Ok(Value::Undefined)
    }

    fn group_rows(
        &self,
        method: &str,
        start: u32,
        end: u32,
        title: Option<(String, String)>,
        collapsed: bool,
    ) -> CallResult<()> {
        if end <= start {
            return Ok(());
        }
        if has_raw_groups(&self.sheet.borrow()) {
            return Err(refuse(
                DOC,
                &format!("{method} (документ с группами макета)"),
            ));
        }
        let mut sheet = self.sheet_mut();
        match sheet.group_rows(start, end - 1) {
            Ok(Some(i)) => {
                if let Some(g) = sheet.row_groups.get_mut(i) {
                    g.title = title;
                    g.collapsed = collapsed;
                }
                Ok(())
            }
            Ok(None) => Ok(()),
            Err(crate::model::GroupRefusal::PartialOverlap) => {
                Err(refuse(DOC, &format!("{method} (пересечение групп строк)")))
            }
        }
    }

    fn start_auto_rows(&self) -> CallResult<Value> {
        if self.read_only() {
            return Err(refuse(DOC, "НачатьАвтогруппировкуСтрок (только просмотр)"));
        }
        self.auto_row_groups.borrow_mut().push(Vec::new());
        Ok(Value::Undefined)
    }

    fn end_auto_rows(&self) -> CallResult<Value> {
        if self.read_only() {
            return Err(refuse(
                DOC,
                "ЗакончитьАвтогруппировкуСтрок (только просмотр)",
            ));
        }
        let Some(mut levels) = self.auto_row_groups.borrow_mut().pop() else {
            return Ok(Value::Undefined);
        };
        let height = self.sheet.borrow().height;
        while let Some(top) = levels.pop() {
            let Some(below) = levels.last() else {
                break;
            };
            self.group_rows(
                "ЗакончитьАвтогруппировкуСтрок",
                top.start,
                height,
                below.title.clone(),
                below.collapsed,
            )?;
        }
        Ok(Value::Undefined)
    }

    fn auto_level(&self, row: AutoLevel) -> CallResult<()> {
        let at = row.start;
        loop {
            let deeper = {
                let mut stacks = self.auto_row_groups.borrow_mut();
                let Some(levels) = stacks.last_mut() else {
                    return Ok(());
                };
                match levels.last() {
                    Some(top) if top.level > row.level => levels.pop(),
                    Some(top) if top.level == row.level => return Ok(()),
                    _ => {
                        levels.push(row);
                        return Ok(());
                    }
                }
            };
            if let Some(d) = deeper {
                self.group_rows("Вывести", d.start, at, d.title, d.collapsed)?;
            }
        }
    }

    fn put_horizontal_page_break(&self) -> CallResult<Value> {
        const BEFORE: [&str; 8] = [
            "font",
            "border",
            "leftBorder",
            "rightBorder",
            "topBorder",
            "bottomBorder",
            "borderColor",
            "height",
        ];
        let height = self.sheet.borrow().height;
        let Some(last) = height.checked_sub(1) else {
            return Ok(Value::Undefined);
        };
        let current = self
            .sheet
            .borrow()
            .rows
            .get(&last)
            .and_then(|r| r.fmt.clone());
        let mut fmt = current.as_deref().cloned().unwrap_or_default();
        match fmt.text("width").as_deref() {
            Some("4") => return Ok(Value::Undefined),
            Some(_) => {
                return Err(refuse(
                    DOC,
                    "ВывестиГоризонтальныйРазделительСтраниц (строка с шириной)",
                ));
            }
            None => {}
        }
        let at = fmt
            .items
            .iter()
            .position(|(n, _)| !BEFORE.contains(&n.as_str()))
            .unwrap_or(fmt.items.len());
        fmt.items.insert(
            at,
            (
                "width".to_string(),
                crate::model::FormatItem::Raw("<width>4</width>".to_string()),
            ),
        );
        let mut sheet = self.sheet_mut();
        sheet.rows.entry(last).or_default().fmt = Some(Rc::new(fmt));
        Ok(Value::Undefined)
    }

    fn read_only(&self) -> bool {
        self.sheet.borrow().settings.read_only
    }

    pub(crate) fn language_mark(&self) -> String {
        match self.sheet.borrow().settings.language.as_deref() {
            Some(l) if !l.is_empty() => l.to_owned(),
            _ => "#".to_string(),
        }
    }

    fn output(&self, ex: &mut Execution, args: &[Arg], join: bool) -> CallResult<Value> {
        let src = arg_value(ex, args.first())?;
        let Some(src) = doc_of(&src) else {
            return Err(type_mismatch(1).into());
        };
        if join && !self.open_row_groups.borrow().is_empty() {
            return Err(refuse(DOC, "Присоединить (при начатой группе строк)"));
        }
        let given = |ex: &mut Execution, i: usize| -> CallResult<bool> {
            Ok(is_given(args.get(i)) && !matches!(arg_value(ex, args.get(i))?, Value::Undefined))
        };
        let level = if given(ex, 1)? {
            Some(arg_i64(ex, args.get(1), 2)?)
        } else {
            None
        };
        let title = if given(ex, 2)? {
            Some((
                self.language_mark(),
                arg_str(ex, args.get(2))?.to_string_lossy(),
            ))
        } else {
            None
        };
        let collapsed =
            is_given(args.get(3)) && matches!(arg_value(ex, args.get(3))?, Value::Bool(false));
        let piece = {
            let s = src.sheet.borrow().clone();
            materialize(ex, s)?
        };
        if !piece.row_groups.is_empty() {
            let dest = self.sheet.borrow();
            if !dest.row_groups.is_empty() || has_raw_groups(&dest) {
                return Err(refuse(
                    DOC,
                    &format!(
                        "{} (группы строк в обоих документах)",
                        if join {
                            "Присоединить"
                        } else {
                            "Вывести"
                        }
                    ),
                ));
            }
        }
        let area = {
            let mut dest = self.sheet_mut();
            let area = dest.output(&piece, join);
            let top = area.top;
            for g in &piece.row_groups {
                dest.row_groups.push(crate::model::RowGroup {
                    start: g.start + top,
                    end: g.end + top,
                    ..g.clone()
                });
            }
            area
        };
        if let Some(level) = level.filter(|_| !join) {
            self.auto_level(AutoLevel {
                level,
                start: area.top,
                title,
                collapsed,
            })?;
        }
        Ok(Value::Object(Rc::new(Range::new(self.rc()?, area, None))))
    }
}

fn has_raw_groups(sheet: &Sheet) -> bool {
    sheet
        .other
        .iter()
        .any(|(n, _)| n == "vg" || n == "vgLevels")
}

fn materialize(ex: &mut Execution, mut sheet: Sheet) -> CallResult<Sheet> {
    for row in sheet.rows.values_mut() {
        for cell in row.cells.values_mut() {
            if let Some(p) = &cell.detail_parameter
                && let Some(v) = cell.value_of(p)
            {
                cell.details = v.clone();
            }
            if materialize_field(ex, cell)? {
                continue;
            }
            let text = cell_text(ex, cell)?;
            let substituted = match cell.fill_type().as_str() {
                "Text" => false,
                "Parameter" => {
                    let value = cell.parameter.as_deref().and_then(|p| cell.value_of(p));
                    if value
                        .and_then(bsl_stdlib::formatted_string_markup)
                        .is_some()
                    {
                        cell.shown = Some(text);
                        continue;
                    }
                    cell.parameter.as_deref().is_some_and(|p| !p.is_empty())
                }
                _ => true,
            };
            if cell.fill_type() != "Text" {
                cell.parameter = None;
                crate::drop_fill_type(cell);
                if substituted && text.is_empty() {
                    cell.empty_text = true;
                }
            }
            cell.shown = Some(text);
        }
    }
    Ok(sheet)
}

fn materialize_field(ex: &mut Execution, cell: &mut Cell) -> CallResult<bool> {
    let Some(fmt) = cell.fmt.clone().filter(|f| f.contains_value()) else {
        return Ok(false);
    };
    let Some(td) = field_type(ex, &fmt) else {
        return Ok(false);
    };
    let v = match cell.fill_type().as_str() {
        "Text" => match field_value(ex, cell)? {
            Some(v) => v,
            None => return Ok(false),
        },
        "Parameter" => {
            let given = cell.parameter.as_deref().and_then(|p| cell.value_of(p));
            let v = bsl_stdlib::cast_value(ex, &td, given.cloned().unwrap_or(Value::Undefined))?;
            let nil = matches!(v, Value::Undefined);
            cell.raw_value = nil.then(|| "<v xsi:nil=\"true\"/>".to_owned());
            cell.value = (!nil).then(|| v.clone());
            cell.parameter = None;
            crate::drop_fill_type(cell);
            v
        }
        _ => {
            return Err(refuse(
                DOC,
                "Вывести (ячейка со значением, заполняемая по шаблону)",
            ));
        }
    };
    cell.shown = Some(shown_in_field(ex, &v, &td, fmt.format_string().as_deref())?);
    Ok(true)
}

pub(crate) fn waits_for_value(cell: &Cell) -> bool {
    cell.fill_type() == "Parameter" && cell.fmt.as_ref().is_some_and(|f| f.contains_value())
}

fn field_type(
    ex: &mut Execution,
    fmt: &crate::model::Format,
) -> Option<bsl_stdlib::TypeDescription> {
    if fmt.text("valueType").is_none() {
        return Some(bsl_stdlib::TypeDescription::new(
            &[TypeId::STRING],
            None,
            None,
            None,
            None,
            ex.runtime(),
        ));
    }
    Some(value_type_description(ex, &fmt.value_type()?))
}

fn shown_value(ex: &mut Execution, v: &Value, fmt: Option<&str>) -> CallResult<String> {
    if let Some(f) = fmt.filter(|f| !f.is_empty())
        && matches!(v, Value::Number(_) | Value::Date(_) | Value::Bool(_))
    {
        let mut args = [Arg::Val(v.clone()), Arg::Val(Value::from(f))];
        let out = ex.call_global("Формат", &mut args)?;
        return Ok(bsl_stdlib::present::present(ex, &out)?.to_string_lossy());
    }
    Ok(bsl_stdlib::present::present(ex, v)?.to_string_lossy())
}

fn text_of_value(ex: &mut Execution, v: &Value, fmt: Option<&str>) -> CallResult<String> {
    let empty = match v {
        Value::Number(n) => n.is_zero(),
        Value::Date(d) => *d == bsl_vm::BslDate::EMPTY,
        _ => false,
    };
    if empty && fmt.is_none_or(str::is_empty) {
        return Ok(String::new());
    }
    shown_value(ex, v, fmt)
}

pub(crate) fn cell_text(ex: &mut Execution, cell: &Cell) -> CallResult<String> {
    if waits_for_value(cell) {
        return Ok(String::new());
    }
    if let Some(s) = &cell.shown {
        return Ok(s.clone());
    }
    let fmt = cell.fmt.as_ref().and_then(|f| f.format_string());
    if cell.fill_type() == "Text"
        && let Some(f) = cell
            .fmt
            .clone()
            .filter(|f| f.contains_value() && f.text("valueType").is_some())
        && let Some(td) = field_type(ex, &f)
        && let Some(v) = field_value(ex, cell)?
    {
        return shown_in_field(ex, &v, &td, fmt.as_deref());
    }
    match cell.fill_type().as_str() {
        "Parameter" => {
            let v = cell
                .parameter
                .as_deref()
                .and_then(|p| cell.value_of(p))
                .cloned()
                .unwrap_or(Value::Undefined);
            text_of_value(ex, &v, fmt.as_deref())
        }
        "Template" => {
            let text = cell.plain_text();
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some(open) = rest.find('[') {
                let after = rest.get(open + 1..).unwrap_or_default();
                let Some(close) = after.find(']') else { break };
                out.push_str(rest.get(..open).unwrap_or_default());
                let name = after.get(..close).unwrap_or_default().trim();
                if name.is_empty() {
                    out.push_str(rest.get(open..open + close + 2).unwrap_or_default());
                } else {
                    let v = cell.value_of(name).cloned().unwrap_or(Value::Undefined);
                    out.push_str(&shown_value(ex, &v, None)?);
                }
                rest = after.get(close + 1..).unwrap_or_default();
            }
            out.push_str(rest);
            Ok(out)
        }
        _ => Ok(cell.plain_text()),
    }
}

fn searched_text(ex: &mut Execution, cell: &Cell) -> CallResult<String> {
    if cell.shown.is_none() {
        match cell.fill_type().as_str() {
            "Parameter" => return Ok(cell.parameter.clone().unwrap_or_default()),
            "Template" => return Ok(cell.plain_text()),
            _ => {}
        }
    }
    cell_text(ex, cell)
}

impl Doc {
    fn find_text(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<Value> {
        let text = arg_value(ex, args.first())?;
        let text = match &text {
            Value::Undefined => String::new(),
            v => bsl_stdlib::present::present(ex, v)?.to_string_lossy(),
        };
        let mut areas = [None, None];
        for (i, slot) in areas.iter_mut().enumerate() {
            *slot = match arg_value(ex, args.get(i + 1))? {
                Value::Undefined => None,
                Value::Object(o) => {
                    let range = o
                        .as_any()
                        .downcast_ref::<Range>()
                        .ok_or_else(|| type_mismatch(i + 2))?;
                    if !std::ptr::eq(Rc::as_ptr(&range.doc), self) {
                        return Err(refuse(DOC, "FindText (область другого документа)"));
                    }
                    Some(range.area.clone())
                }
                _ => return Err(type_mismatch(i + 2).into()),
            };
        }
        let mut flags = [true, false, true, false];
        for (i, flag) in flags.iter_mut().enumerate() {
            if let Some(a) = args.get(i + 3).filter(|a| !matches!(a, Arg::Omitted)) {
                *flag = match arg_value(ex, Some(a))? {
                    Value::Undefined => return Err(type_mismatch(i + 4).into()),
                    _ => arg_bool(ex, Some(a)).map_err(|_| type_mismatch(i + 4))?,
                };
            }
        }
        let [by_rows, whole, forward, any_case] = flags;
        if text.is_empty() {
            return Ok(Value::Undefined);
        }
        let folded = |s: String| if any_case { s.to_lowercase() } else { s };
        let wanted = folded(text);
        let [start, area] = areas;
        let order =
            (self.sheet.borrow()).search_order(area.as_ref(), start.as_ref(), by_rows, forward);
        for (r, c) in order {
            let Some(cell) = self.sheet.borrow().cell(r, c).cloned() else {
                continue;
            };
            let has = folded(searched_text(ex, &cell)?);
            if if whole {
                has == wanted
            } else {
                has.contains(&wanted)
            } {
                let found = Area::rect(r, c, r, c);
                return Ok(Value::Object(Rc::new(Range::new(self.rc()?, found, None))));
            }
        }
        Ok(Value::Undefined)
    }
}

impl HostObject for Doc {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn to_shared(&self) -> Option<bsl_vm::SharedValue> {
        crate::shared::copy(self).map(|d| bsl_vm::SharedValue::Object(std::sync::Arc::new(d)))
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        match en {
            "TableHeight" => Ok(num(self.sheet.borrow().height)),
            "TableWidth" => Ok(num(self.sheet.borrow().width())),
            "Template" => Ok(Value::Bool(self.sheet.borrow().template_mode)),
            "Parameters" => Ok(Value::Object(Rc::new(Params::new(self.rc()?)))),
            "Areas" => Ok(Value::Object(Rc::new(Areas::new(self.rc()?)))),
            "CurrentArea" => {
                let given = self.current.borrow().clone();
                let (area, name) = given.unwrap_or_else(|| (Area::rect(0, 0, 0, 0), None));
                Ok(Value::Object(Rc::new(Range::new(self.rc()?, area, name))))
            }
            "Drawings" => {
                let ty = catalog_type(DRAWINGS).ok_or_else(|| refuse(DOC, en))?;
                Ok(Value::Object(Rc::new(Drawings {
                    ty,
                    doc: self.rc()?,
                })))
            }
            _ => match crate::doc_props::get(self, ex, m, en)? {
                Some(v) => Ok(v),
                None => self.prop(en).ok_or_else(|| refuse(DOC, en)),
            },
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let en = member(self.ty, m, false);
        if en == "Template" {
            self.sheet_mut().template_mode = matches!(v, Value::Bool(true));
            return Ok(());
        }
        if en == "CurrentArea" {
            let object = v.as_object();
            let Some(range) = object.and_then(|o| o.as_any().downcast_ref::<Range>()) else {
                return Err(
                    if object.is_some_and(|o| {
                        o.as_any().is::<Drawing>() || o.as_any().is::<PictureRef>()
                    }) {
                        refuse(DOC, "ТекущаяОбласть (рисунок)")
                    } else {
                        HostError::key(msg::PROPERTY_TYPE_MISMATCH).into()
                    },
                );
            };
            let own = std::ptr::eq(Rc::as_ptr(&range.doc), self);
            let name = range.name.clone().filter(|_| own);
            self.forget_source();
            self.props_changed.set(true);
            *self.current.borrow_mut() = Some((range.area.clone(), name));
            return Ok(());
        }
        if crate::doc_props::set(self, ex, m, en, &v)? {
            self.props_changed.set(true);
            return Ok(());
        }
        self.forget_source();
        let mut props = self.props.borrow_mut();
        match props.iter_mut().find(|(n, _)| *n == en) {
            Some(slot) => {
                slot.1 = v;
                self.props_changed.set(true);
                Ok(())
            }
            None => Err(refuse(DOC, en)),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "GetArea" | "Put" | "Join" if !self.drawings.borrow().is_empty() => {
                Err(refuse(DOC, &format!("{en} (документ с рисунками)")))
            }
            "GetArea" => {
                let (area, _) = self.area_of(ex, args)?;
                let piece = self.sheet.borrow().extract(&area.rows_in_order());
                new_doc(piece)
                    .map(|d| Value::Object(d))
                    .ok_or_else(|| refuse(DOC, en))
            }
            "Area" => {
                if !args.iter().skip(1).any(|a| is_given(Some(a)))
                    && let Value::String(s) = arg_value(ex, args.first())?
                    && let Some(d) = self.sheet.borrow().find_picture(&s.to_string_lossy())
                {
                    let ty = catalog_type(DRAWING).ok_or_else(|| refuse(DOC, en))?;
                    return Ok(Value::Object(Rc::new(PictureRef {
                        ty,
                        doc: self.rc()?,
                        id: d.id,
                    })));
                }
                let (area, name) = self.area_of(ex, args)?;
                let name = (!name.is_empty()).then_some(name);
                Ok(Value::Object(Rc::new(Range::new(self.rc()?, area, name))))
            }
            "FindText" => self.find_text(ex, args),
            "Put" => self.output(ex, args, false),
            "Join" => self.output(ex, args, true),
            "PutHorizontalPageBreak" => self.put_horizontal_page_break(),
            "StartRowGroup" => self.start_row_group(ex, args),
            "EndRowGroup" => self.end_row_group(),
            "StartRowAutoGrouping" => self.start_auto_rows(),
            "EndRowAutoGrouping" => self.end_auto_rows(),
            "Clear" => {
                self.sheet_mut().clear();
                self.drawings.borrow_mut().clear();
                Ok(Value::Undefined)
            }
            _ => Err(refuse(DOC, en)),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

pub(crate) struct Range {
    ty: TypeIdx,
    pub(crate) doc: Rc<Doc>,
    pub(crate) area: Area,
    name: Option<String>,
}

impl Range {
    fn area_color(&self, ex: &mut Execution, en: &str) -> CallResult<Value> {
        let (item, ru) = match en {
            "TextColor" => ("textColor", "ЦветТекста"),
            "BackColor" => ("backColor", "ЦветФона"),
            _ => ("borderColor", "ЦветРамки"),
        };
        let sheet = self.doc.sheet.borrow();
        let a = &self.area;
        let positions: Vec<(u32, u32)> = match a.kind {
            Kind::Rect => {
                let mut out = Vec::new();
                for r in a.top..=a.bottom {
                    for c in a.left..=a.right {
                        let hidden = sheet.merges.iter().any(|m| {
                            let (Some(mr), Some(mc)) = (m.row, m.col) else {
                                return false;
                            };
                            (mr..=mr + m.height).contains(&r)
                                && (mc..=mc + m.width).contains(&c)
                                && (r, c) != (mr, mc)
                        });
                        if !hidden {
                            out.push((r, c));
                        }
                    }
                }
                out
            }
            Kind::Table => {
                let text = sheet
                    .default_format
                    .as_ref()
                    .and_then(|f| f.color_text(item));
                drop(sheet);
                return match text {
                    Some(text) => color_value(ex, text, ru),
                    None => Ok(Value::Undefined),
                };
            }
            Kind::Rows | Kind::Columns => {
                return Err(refuse(RANGE, &format!("{ru} (область строк или колонок)")));
            }
        };
        let mut colors: Vec<Result<Value, Option<Option<String>>>> = Vec::new();
        for (r, c) in positions {
            let cell = sheet.cell(r, c);
            if let Some(v) = cell.and_then(|x| x.prop(en)) {
                colors.push(Ok(v.clone()));
                continue;
            }
            let row = sheet.rows.get(&r);
            let column = row
                .map_or_else(
                    || sheet.default_columns(),
                    |row| match &row.columns_id {
                        None => sheet.default_columns(),
                        Some(id) => sheet.columns.iter().find(|s| s.id.as_ref() == Some(id)),
                    },
                )
                .and_then(|set| set.items.get(&c).or(set.default.as_ref()));
            let text = cell
                .and_then(|x| x.fmt.as_ref())
                .and_then(|f| f.color_text(item))
                .or_else(|| {
                    row.and_then(|r| r.fmt.as_ref())
                        .and_then(|f| f.color_text(item))
                })
                .or_else(|| column.and_then(|f| f.color_text(item)))
                .or_else(|| {
                    sheet
                        .default_format
                        .as_ref()
                        .and_then(|f| f.color_text(item))
                });
            colors.push(Err(text));
        }
        drop(sheet);
        let mut values: Vec<Option<Value>> = Vec::with_capacity(colors.len());
        for c in colors {
            values.push(match c {
                Ok(v) => Some(v),
                Err(Some(text)) => Some(color_value(ex, text, ru)?),
                Err(None) => None,
            });
        }
        let same = values.windows(2).all(|w| match (w.first(), w.get(1)) {
            (Some(Some(a)), Some(Some(b))) => bsl_vm::ops::equal(a, b),
            (Some(None), Some(None)) => true,
            _ => false,
        });
        if !same {
            return Ok(Value::Undefined);
        }
        match values.into_iter().next() {
            Some(Some(v)) => Ok(v),
            Some(None) | None => Ok(ex.construct_by_name("Цвет", &mut [])?),
        }
    }

    pub(crate) fn sheet_and_area(&self) -> (&RefCell<Sheet>, &Area) {
        (&self.doc.sheet, &self.area)
    }

    pub(crate) fn new(doc: Rc<Doc>, area: Area, name: Option<String>) -> Range {
        Range {
            ty: catalog_type(RANGE).unwrap_or(doc.ty),
            doc,
            area,
            name,
        }
    }

    fn name(&self) -> String {
        if let Some(n) = &self.name {
            return n.clone();
        }
        let a = &self.area;
        let span = |p: char, from: u32, to: u32| {
            if from == to {
                format!("{p}{}", from + 1)
            } else {
                format!("{p}{}:{p}{}", from + 1, to + 1)
            }
        };
        match a.kind {
            Kind::Rect if a.top == a.bottom && a.left == a.right => {
                format!("R{}C{}", a.top + 1, a.left + 1)
            }
            Kind::Rect => format!(
                "R{}C{}:R{}C{}",
                a.top + 1,
                a.left + 1,
                a.bottom + 1,
                a.right + 1
            ),
            Kind::Rows => span('R', a.top, a.bottom),
            Kind::Columns => span('C', a.left, a.right),
            Kind::Table => String::new(),
        }
    }

    fn value_cell(&self) -> Result<(u32, u32), bool> {
        let a = &self.area;
        if a.kind != Kind::Rect {
            return Err(false);
        }
        let sheet = self.doc.sheet.borrow();
        let covers = |r: u32, c: u32| {
            sheet.merges.iter().any(|m| match (m.row, m.col) {
                (Some(mr), Some(mc)) => {
                    (mr..=mr + m.height).contains(&r) && (mc..=mc + m.width).contains(&c)
                }
                _ => true,
            })
        };
        if a.top == a.bottom && a.left == a.right {
            return if covers(a.top, a.left) {
                Err(false)
            } else {
                Ok((a.top, a.left))
            };
        }
        let exact = sheet.merges.iter().any(|m| {
            m.row == Some(a.top)
                && m.col == Some(a.left)
                && m.width == a.right - a.left
                && m.height == a.bottom - a.top
        });
        if exact {
            Ok((a.top, a.left))
        } else {
            Err(true)
        }
    }

    fn value_field(
        &self,
        ex: &mut Execution,
        write: bool,
        member: &str,
    ) -> CallResult<((u32, u32), bsl_stdlib::TypeDescription)> {
        let inaccessible = |ex: &mut Execution| -> bsl_vm::CallError {
            let key = if write {
                "bsl:IDS_RTE_PROP_NONWRITABLE"
            } else {
                "bsl:IDS_RTE_PROP_NONREADABLE"
            };
            let name = match (ex.lang(), member) {
                (platform_catalog::messages::Lang::Ru, "Value") => "Значение",
                (platform_catalog::messages::Lang::Ru, _) => "ТипЗначения",
                (_, m) => m,
            };
            bsl_vm::CallError::Exc(ex.error(HostError::key(key).with_arg(name)))
        };
        let at = match self.value_cell() {
            Ok(at) => at,
            Err(true) => return Err(inaccessible(ex)),
            Err(false) => return Err(refuse(RANGE, &format!("{member} (область вне наблюдений)"))),
        };
        let fmt = self
            .doc
            .sheet
            .borrow()
            .cell(at.0, at.1)
            .and_then(|c| c.fmt.clone());
        let Some(fmt) = fmt.filter(|f| f.contains_value()) else {
            return Err(inaccessible(ex));
        };
        let Some(td) = field_type(ex, &fmt) else {
            return Err(refuse(RANGE, &format!("{member} (тип значения ячейки)")));
        };
        Ok((at, td))
    }

    fn first(&self) -> Option<Cell> {
        let sheet = self.doc.sheet.borrow();
        let (r, c) = sheet.first_cell(&self.area);
        sheet.cell(r, c).cloned()
    }

    fn each(&self, mut f: impl FnMut(&mut Cell)) {
        let mut sheet = self.doc.sheet_mut();
        for (r, c) in sheet.write_targets(&self.area) {
            f(sheet.cell_mut(r, c));
        }
    }

    fn column_width(&self) -> CallResult<Value> {
        let sheet = self.doc.sheet.borrow();
        let a = &self.area;
        let set = match a.kind {
            Kind::Rect | Kind::Rows => {
                let id = sheet.rows.get(&a.top).and_then(|r| r.columns_id.as_deref());
                sheet.column_set(id)
            }
            Kind::Columns | Kind::Table => sheet.default_columns(),
        };
        let id = set.and_then(|s| s.id.as_deref());
        let count = sheet.columns_in_use(set, id);
        let (left, right) = match a.kind {
            Kind::Rows | Kind::Table => (0, u32::MAX),
            Kind::Rect if a.top == a.bottom && a.left == a.right => sheet
                .merges
                .iter()
                .find_map(|m| {
                    let (row, col) = (m.row?, m.col?);
                    ((row..=row + m.height).contains(&a.top)
                        && (col..=col + m.width).contains(&a.left))
                    .then_some((col, col + m.width))
                })
                .unwrap_or((a.left, a.right)),
            Kind::Rect | Kind::Columns => (a.left, a.right),
        };
        let of_set = set
            .and_then(|s| s.default.as_ref())
            .is_some_and(|f| f.text("width").is_some());
        let mut widths = Vec::new();
        for c in left..=right.min(count.saturating_sub(1)) {
            if c >= count {
                break;
            }
            let own = set
                .and_then(|s| s.items.get(&c))
                .and_then(|f| f.length("width"));
            if own.is_none() && of_set {
                return Err(refuse(RANGE, "ШиринаКолонки (ширина набора колонок)"));
            }
            widths.push(own);
        }
        let of_document = sheet
            .default_format
            .as_ref()
            .and_then(|f| f.length("width"))
            .unwrap_or(72);
        Ok(eighths(
            common_length(widths.into_iter()).unwrap_or(of_document),
            8,
        ))
    }

    fn row_height(&self) -> Value {
        let sheet = self.doc.sheet.borrow();
        let a = &self.area;
        let own = |r: u32| {
            sheet
                .rows
                .get(&r)
                .and_then(|r| r.fmt.as_ref())
                .and_then(|f| f.length("height"))
        };
        let height = match a.kind {
            Kind::Rect | Kind::Rows => common_length((a.top..=a.bottom).map(own)),
            Kind::Columns | Kind::Table => common_length((0..sheet.height).map(own)),
        };
        let of_document = || {
            sheet
                .default_format
                .as_ref()
                .and_then(|f| f.length("height"))
        };
        eighths(height.or_else(of_document).unwrap_or(0), 4)
    }

    fn font(&self, ex: &mut Execution) -> CallResult<Value> {
        let sheet = self.doc.sheet.borrow();
        let (r, c) = sheet.first_cell(&self.area);
        let cell = sheet.cell(r, c);
        if let Some(v) = cell.and_then(|c| c.prop("Font")) {
            return Ok(v.clone());
        }
        let row = sheet.rows.get(&r);
        let column = row
            .and_then(|row| match &row.columns_id {
                None => sheet.default_columns(),
                Some(id) => sheet.columns.iter().find(|s| s.id.as_ref() == Some(id)),
            })
            .and_then(|set| set.items.get(&c).or(set.default.as_ref()));
        let raw = cell
            .and_then(|c| c.fmt.as_ref())
            .and_then(|f| f.font())
            .or_else(|| row.and_then(|r| r.fmt.as_ref()).and_then(|f| f.font()))
            .or_else(|| column.and_then(|f| f.font()))
            .or_else(|| sheet.default_format.as_ref().and_then(|f| f.font()))
            .map(str::to_owned);
        drop(sheet);
        font_value(ex, raw.as_deref())
    }
}

fn common_length(sizes: impl Iterator<Item = Option<i64>>) -> Option<i64> {
    let mut common = None;
    for size in sizes {
        match common {
            None => common = size,
            Some(_) if size == common => {}
            Some(_) => return Some(0),
        }
    }
    common
}

fn eighths(length: i64, parts: i64) -> Value {
    let length = bsl_prim::Number::from(length);
    length
        .div(&bsl_prim::Number::from(parts))
        .map_or(Value::Undefined, Value::from)
}

pub(crate) fn font_value(ex: &mut Execution, raw: Option<&str>) -> CallResult<Value> {
    let mut args: Vec<Arg> = Vec::new();
    if raw.is_none() {
        args.push(Arg::Val(Value::from("Arial")));
        args.push(Arg::Val(Value::from(8i64)));
    }
    if let Some(raw) = raw {
        let xml = crate::model::wrap(raw);
        if let Ok(doc) = xml_tree::parse(&xml)
            && let Some(e) = doc.root_element().first_element_child()
            && e.attribute("ref").is_none()
        {
            let flag = |n: &str| match e.attribute(n) {
                Some(v) => Arg::Val(Value::Bool(v == "true")),
                None => Arg::Omitted,
            };
            let int = |n: &str| {
                e.attribute(n)
                    .and_then(|h| h.parse::<i64>().ok())
                    .map_or(Arg::Omitted, |h| Arg::Val(Value::from(h)))
            };
            args.push(
                e.attribute("faceName")
                    .map_or(Arg::Omitted, |n| Arg::Val(Value::from(n))),
            );
            args.push(int("height"));
            args.push(flag("bold"));
            args.push(flag("italic"));
            args.push(flag("underline"));
            args.push(flag("strikeout"));
            args.push(int("scale"));
        }
    }
    Ok(ex.construct_by_name("Шрифт", &mut args)?)
}

fn color_value(ex: &mut Execution, text: Option<String>, ru: &str) -> CallResult<Value> {
    match text {
        Some(text) => bsl_stdlib::color_of_lexical(ex, &text)
            .ok_or_else(|| refuse(RANGE, &format!("{ru} (цвет формата {text})"))),
        None => Err(refuse(RANGE, &format!("{ru} (цвет формата)"))),
    }
}

const STORED: &[&str] = &[
    "TextColor",
    "BackColor",
    "BorderColor",
    "HorizontalAlign",
    "VerticalAlign",
    "TextPlacement",
    "Indent",
    "MarkNegatives",
    "Protection",
    "Hyperlink",
    "Comment",
    "TextOrientation",
    "Visible",
];

pub(crate) fn field_value(ex: &mut Execution, cell: &Cell) -> CallResult<Option<Value>> {
    let Some(fmt) = cell.fmt.as_ref().filter(|f| f.contains_value()) else {
        return Ok(None);
    };
    if let Some(v) = &cell.value {
        return Ok(Some(v.clone()));
    }
    let Some(td) = field_type(ex, fmt) else {
        return Err(refuse(RANGE, "Значение (тип значения ячейки)"));
    };
    if let Some(raw) = &cell.raw_value
        && let Some((ty, text)) = raw_value_of(raw)
    {
        let t = match ty.as_str() {
            "xs:dateTime" => TypeId::DATE,
            "xs:decimal" => TypeId::NUMBER,
            "xs:string" => TypeId::STRING,
            "xs:boolean" => TypeId::BOOL,
            _ => return Err(refuse(RANGE, "Значение (тип значения в документе)")),
        };
        return Ok(Some(bsl_stdlib::from_xml_string(ex, t, &text)?));
    }
    Ok(Some(bsl_stdlib::cast_value(ex, &td, Value::Undefined)?))
}

fn raw_value_of(raw: &str) -> Option<(String, String)> {
    let xml = crate::model::wrap(raw);
    let d = xml_tree::parse(&xml).ok()?;
    let v = d.root_element().first_element_child()?;
    let ty = v
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))?
        .to_owned();
    Some((ty, v.text().unwrap_or_default().to_owned()))
}

fn value_type_description(
    ex: &mut Execution,
    vt: &crate::model::ValueType,
) -> bsl_stdlib::TypeDescription {
    let mut types = Vec::new();
    if vt.number {
        types.push(TypeId::NUMBER);
    }
    if vt.string {
        types.push(TypeId::STRING);
    }
    if vt.date {
        types.push(TypeId::DATE);
    }
    if vt.boolean {
        types.push(TypeId::BOOL);
    }
    let string = vt
        .string_q
        .map(|(length, fixed)| bsl_stdlib::StringQualifiers {
            length,
            allowed: if fixed {
                bsl_stdlib::AllowedLength::Fixed
            } else {
                bsl_stdlib::AllowedLength::Variable
            },
        });
    let number = vt
        .number_q
        .map(|(digits, fraction, nonneg)| bsl_stdlib::NumberQualifiers {
            digits,
            fraction,
            sign: if nonneg {
                bsl_stdlib::AllowedSign::Nonnegative
            } else {
                bsl_stdlib::AllowedSign::Any
            },
        });
    let date = vt
        .date_parts
        .as_deref()
        .map(|p| bsl_stdlib::DateQualifiers {
            parts: match p {
                "Date" => bsl_stdlib::DateParts::Date,
                "Time" => bsl_stdlib::DateParts::Time,
                _ => bsl_stdlib::DateParts::DateTime,
            },
        });
    bsl_stdlib::TypeDescription::new(&types, number, string, date, None, ex.runtime())
}

fn value_type_of(td: &bsl_stdlib::TypeDescription) -> Option<crate::model::ValueType> {
    let mut out = crate::model::ValueType::default();
    for t in td.types() {
        match *t {
            TypeId::NUMBER => {
                let q = td.number();
                let nonnegative = q.sign == bsl_stdlib::AllowedSign::Nonnegative;
                out.number = true;
                out.number_q = Some((q.digits, q.fraction, nonnegative));
            }
            TypeId::STRING => {
                let q = td.string();
                out.string = true;
                out.string_q = Some((q.length, q.allowed == bsl_stdlib::AllowedLength::Fixed));
            }
            TypeId::DATE => {
                out.date = true;
                let parts = match td.date().parts {
                    bsl_stdlib::DateParts::Date => "Date",
                    bsl_stdlib::DateParts::Time => "Time",
                    bsl_stdlib::DateParts::DateTime => "DateTime",
                };
                out.date_parts = Some(parts.to_owned());
            }
            TypeId::BOOL => out.boolean = true,
            _ => return None,
        }
    }
    (!td.types().is_empty()).then_some(out)
}

fn shown_in_field(
    ex: &mut Execution,
    v: &Value,
    td: &bsl_stdlib::TypeDescription,
    fmt: Option<&str>,
) -> CallResult<String> {
    let own = fmt.filter(|f| !f.is_empty());
    let by_type = match v {
        Value::Undefined => return Ok(String::new()),
        Value::Number(n) if n.is_zero() && own.is_none() => return Ok(String::new()),
        Value::Date(d) if *d == bsl_vm::BslDate::EMPTY && own.is_none() => {
            return Ok(String::new());
        }
        Value::Number(_) if td.number().fraction > 0 => {
            Some(format!("ЧДЦ={}", td.number().fraction))
        }
        Value::Date(_) => match td.date().parts {
            bsl_stdlib::DateParts::Date => Some("ДЛФ=D".to_owned()),
            bsl_stdlib::DateParts::Time => Some("ДЛФ=T".to_owned()),
            bsl_stdlib::DateParts::DateTime => None,
        },
        _ => None,
    };
    shown_value(ex, v, own.or(by_type.as_deref()))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

impl HostObject for Range {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        let a = &self.area;
        match en {
            "Name" => return Ok(Value::from(self.name().as_str())),
            "Top" => return Ok(num(if a.has_rows() { a.top + 1 } else { 0 })),
            "Bottom" => return Ok(num(if a.has_rows() { a.bottom + 1 } else { 0 })),
            "Left" => return Ok(num(if a.has_columns() { a.left + 1 } else { 0 })),
            "Right" => return Ok(num(if a.has_columns() { a.right + 1 } else { 0 })),
            "AreaType" => {
                return Ok(enum_value(
                    "SpreadsheetDocumentCellAreaType",
                    match a.kind {
                        Kind::Rect => "Rectangle",
                        Kind::Rows => "Rows",
                        Kind::Columns => "Columns",
                        Kind::Table => "Table",
                    },
                ));
            }
            "Font" => return self.font(ex),
            "ColumnWidth" => return self.column_width(),
            "RowHeight" => return Ok(self.row_height()),
            "TextColor" | "BackColor" | "BorderColor" => return self.area_color(ex, en),
            "Value" => {
                self.value_field(ex, false, en)?;
                let cell = self.first().unwrap_or_default();
                return Ok(field_value(ex, &cell)?.unwrap_or(Value::Undefined));
            }
            "ValueType" => {
                let (_, td) = self.value_field(ex, false, en)?;
                return Ok(bsl_stdlib::new_type_description(td));
            }
            "ContainsValue" => {
                let sheet = self.doc.sheet.borrow();
                let (r, c) = sheet.first_cell(&self.area);
                let on = sheet
                    .cell(r, c)
                    .and_then(|c| c.fmt.as_ref())
                    .is_some_and(|f| f.contains_value());
                return Ok(Value::Bool(on));
            }
            _ => {}
        }
        let cell = self.first().unwrap_or_default();
        let text = |o: &Option<String>| Value::from(o.as_deref().unwrap_or_default());
        match en {
            "Text"
                if waits_for_value(&cell)
                    || cell.shown.is_none() && cell.fill_type() == "Parameter" =>
            {
                Ok(Value::Undefined)
            }
            "Text" if cell.shown.is_none() && cell.fill_type() == "Template" => {
                Ok(Value::from(cell.plain_text().as_str()))
            }
            "Text" => Ok(Value::from(cell_text(ex, &cell)?.as_str())),
            "Parameter" => Ok(match &cell.parameter {
                Some(p) => Value::from(p.as_str()),
                None if cell.fill_type() == "Parameter" => Value::from(""),
                None => Value::Undefined,
            }),
            "DetailsParameter" => Ok(text(&cell.detail_parameter)),
            "PictureParameter" => Ok(text(&cell.picture_parameter)),
            "Details" => Ok(cell.details.clone()),
            "FillType" => Ok(enum_value(
                "SpreadsheetDocumentAreaFillType",
                &cell.fill_type(),
            )),
            "Format" => Ok(Value::from(
                cell.fmt
                    .as_ref()
                    .and_then(|f| f.format_string())
                    .unwrap_or_default()
                    .as_str(),
            )),
            _ => cell.prop(en).cloned().ok_or_else(|| refuse(RANGE, en)),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let en = member(self.ty, m, false);
        let opt_str = |ex: &mut Execution, v: &Value| -> CallResult<Option<String>> {
            let s = bsl_stdlib::present::present(ex, v)?.to_string_lossy();
            Ok((!s.is_empty()).then_some(s))
        };
        match en {
            "Text" => {
                let field = (self.first().and_then(|c| c.fmt)).is_some_and(|f| f.contains_value());
                if field || self.area.kind != Kind::Rect {
                    let name = match ex.lang() {
                        platform_catalog::messages::Lang::Ru => "Текст",
                        _ => en,
                    };
                    let key = HostError::key("bsl:IDS_RTE_PROP_NONWRITABLE").with_arg(name);
                    return Err(bsl_vm::CallError::Exc(ex.error(key)));
                }
                let formats: Vec<Option<String>> = {
                    let sheet = self.doc.sheet.borrow();
                    let own = |(r, c)| sheet.cell(r, c)?.fmt.as_ref()?.format_string();
                    (sheet.write_targets(&self.area).into_iter().map(own)).collect()
                };
                let mut known = std::collections::BTreeMap::new();
                let mut texts = Vec::with_capacity(formats.len());
                for f in formats {
                    if !known.contains_key(&f) {
                        let s = text_of_value(ex, &v, f.as_deref())?;
                        known.insert(f.clone(), s);
                    }
                    texts.push(known.get(&f).cloned().unwrap_or_default());
                }
                let mut texts = texts.into_iter();
                self.each(|c| {
                    let s = texts.next().unwrap_or_default();
                    let lang = c.text.first().map(|(l, _)| l.clone()).unwrap_or_default();
                    c.text = vec![(lang, s.clone())];
                    c.formatted.clear();
                    if let Some(p) = &c.parameter {
                        let key = bsl_prim::fold_name(p);
                        c.values.retain(|(n, _)| bsl_prim::fold_name(n) != key);
                    }
                    c.empty_text = false;
                    c.shown = (c.fill_type() == "Parameter").then(|| s.clone());
                });
            }
            "Parameter" => {
                let p = opt_str(ex, &v)?;
                self.each(|c| c.parameter = p.clone());
            }
            "DetailsParameter" => {
                let p = opt_str(ex, &v)?;
                self.each(|c| c.detail_parameter = p.clone());
            }
            "Details" => self.each(|c| c.details = v.clone()),
            "FillType" => {
                let Some(name) = enum_name(&v) else {
                    return Err(HostError::key(msg::PROPERTY_VALUE_MISMATCH).into());
                };
                let xml = format!("<fillType>{name}</fillType>");
                self.each(|c| {
                    c.fmt_mut().set_raw("fillType", xml.clone());
                    c.shown = None;
                });
            }
            "Format" => {
                let s = bsl_stdlib::present::present(ex, &v)?.to_string_lossy();
                let xml = format!(
                    "<format><v8:item><v8:lang>ru</v8:lang><v8:content>{}</v8:content></v8:item></format>",
                    xml_escape(&s)
                );
                self.each(|c| {
                    if s.is_empty() {
                        c.fmt_mut().remove("format");
                    } else {
                        c.fmt_mut().set_raw("format", xml.clone());
                    }
                });
            }
            "Name" => {
                let name = bsl_stdlib::present::present(ex, &v)?.to_string_lossy();
                if name.is_empty() {
                    return Err(refuse(RANGE, "Имя (пустое)"));
                }
                let key = bsl_prim::fold_name(&name);
                let mut sheet = self.doc.sheet_mut();
                sheet.named.retain(|n| bsl_prim::fold_name(&n.name) != key);
                sheet.named.push(crate::model::Named {
                    name,
                    area: self.area.clone(),
                });
            }
            "Font" => self.each(|c| c.set_prop("Font", v.clone())),
            "Value" => {
                let ((r, c), td) = self.value_field(ex, true, en)?;
                let unset = matches!(v, Value::Undefined);
                let v = bsl_stdlib::cast_value(ex, &td, v)?;
                let fmt = self
                    .doc
                    .sheet
                    .borrow()
                    .cell(r, c)
                    .and_then(|c| c.fmt.as_ref().and_then(|f| f.format_string()));
                let text = shown_in_field(ex, &v, &td, fmt.as_deref())?;
                let mut sheet = self.doc.sheet_mut();
                let cell = sheet.cell_mut(r, c);
                cell.value = (!unset).then_some(v);
                cell.raw_value = None;
                cell.shown = (!unset).then_some(text);
            }
            "ValueType" => {
                let ((r, c), _) = self.value_field(ex, true, en)?;
                let Some(td) = bsl_stdlib::type_description_of(&v) else {
                    return Err(HostError::key(msg::PROPERTY_TYPE_MISMATCH).into());
                };
                let Some(vt) = value_type_of(&td) else {
                    return Err(refuse(RANGE, &format!("{en} (тип значения ячейки)")));
                };
                let given = self
                    .first()
                    .is_some_and(|c| c.value.is_some() || c.raw_value.is_some());
                let mut sheet = self.doc.sheet_mut();
                let cell = sheet.cell_mut(r, c);
                cell.fmt_mut().set_value_type(&vt);
                cell.shown = given.then(String::new);
            }
            "ContainsValue" => {
                let Value::Bool(on) = v else {
                    return Err(HostError::key(msg::PROPERTY_VALUE_MISMATCH).into());
                };
                let xml = format!("<containsValue>{on}</containsValue>");
                self.each(|c| {
                    if on {
                        c.fmt_mut().set_raw("containsValue", xml.clone());
                    } else {
                        c.fmt_mut().remove("containsValue");
                        c.fmt_mut().remove("valueType");
                        if c.value.take().is_some() | c.raw_value.take().is_some() {
                            c.shown = Some(String::new());
                        }
                    }
                    c.value = None;
                });
            }
            _ if STORED.contains(&en) => {
                if let Some(en) = STORED.iter().find(|s| **s == en) {
                    self.each(|c| c.set_prop(en, v.clone()));
                }
            }
            _ => return Err(refuse(RANGE, en)),
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "Clear" => {
                let mut sheet = self.doc.sheet_mut();
                for (r, c) in sheet.cells_in(&self.area) {
                    if let Some(row) = sheet.rows.get_mut(&r) {
                        row.cells.remove(&c);
                    }
                }
                Ok(Value::Undefined)
            }
            "Merge" if self.area.kind == Kind::Rect => {
                let a = &self.area;
                let mut sheet = self.doc.sheet_mut();
                sheet
                    .merges
                    .retain(|m| !(m.row == Some(a.top) && m.col == Some(a.left)));
                sheet.merges.push(crate::model::Merge {
                    row: Some(a.top),
                    col: Some(a.left),
                    width: a.right - a.left,
                    height: a.bottom - a.top,
                });
                Ok(Value::Undefined)
            }
            "UndoMerge" => {
                let a = self.area.clone();
                let mut sheet = self.doc.sheet_mut();
                sheet.merges.retain(|m| match (m.row, m.col) {
                    (Some(r), Some(c)) => !a.contains(&Area::rect(r, c, r, c)),
                    _ => true,
                });
                Ok(Value::Undefined)
            }
            _ => Err(refuse(RANGE, en)),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("ОбластьЯчеекТабличногоДокумента")))
    }
}

pub(crate) struct Params {
    ty: TypeIdx,
    doc: Rc<Doc>,
}

impl Params {
    fn new(doc: Rc<Doc>) -> Params {
        Params {
            ty: catalog_type(PARAMS).unwrap_or(doc.ty),
            doc,
        }
    }

    fn names(&self) -> Vec<String> {
        self.doc.sheet.borrow().param_names()
    }

    fn by_member(&self, m: MemberId) -> Option<String> {
        let i = m.0.checked_sub(KEY_BASE)?;
        self.names().into_iter().nth(i as usize)
    }

    fn by_index(&self, ex: &mut Execution, key: &Value, param: usize) -> CallResult<String> {
        match key {
            Value::String(s) => {
                let name = s.to_string_lossy();
                let k = bsl_prim::fold_name(&name);
                self.names()
                    .into_iter()
                    .find(|n| bsl_prim::fold_name(n) == k)
                    .ok_or_else(|| HostError::key(msg::PROP_NOT_FOUND).with_arg(name).into())
            }
            _ => {
                let i = arg_i64(ex, Some(&Arg::Val(key.clone())), param)?;
                usize::try_from(i)
                    .ok()
                    .and_then(|i| self.names().into_iter().nth(i))
                    .ok_or_else(|| HostError::key(msg::RANGE).into())
            }
        }
    }

    fn fill(&self, ex: &mut Execution, src: &Value) -> CallResult<()> {
        let Some(obj) = src.as_object() else {
            return Ok(());
        };
        for name in self.names() {
            let tid = HostObject::type_id(&**obj);
            let readable = match ex.runtime().types().member(tid, &name) {
                Some((_, MemberKind::Property { readable, .. })) => readable,
                Some((_, MemberKind::Method { .. })) => false,
                None => match obj.find_member_guarded(ex, &name)? {
                    Some(m) => !matches!(
                        obj.member_kind(m),
                        Some(
                            MemberKind::Property {
                                readable: false,
                                ..
                            } | MemberKind::Method { .. }
                        )
                    ),
                    None => false,
                },
            };
            if readable && !obj.lacks_property(&name) {
                let v = ex.get_member(src, &name)?;
                self.doc.sheet_mut().set_param(&name, &v);
            }
        }
        Ok(())
    }
}

impl HostObject for Params {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match self.by_member(m) {
            Some(name) => Ok(self.doc.sheet.borrow().param(&name)),
            None => Err(refuse(PARAMS, member(self.ty, m, false))),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        match self.by_member(m) {
            Some(name) => {
                self.doc.sheet_mut().set_param(&name, &v);
                Ok(())
            }
            None => Err(refuse(PARAMS, member(self.ty, m, false))),
        }
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let k = bsl_prim::fold_name(name);
        let i = self
            .names()
            .iter()
            .position(|n| bsl_prim::fold_name(n) == k)?;
        Some(MemberId(KEY_BASE + u32::try_from(i).ok()?))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        self.by_member(m)?;
        Some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "Count" => Ok(Value::from(
                i64::try_from(self.names().len()).unwrap_or(i64::MAX),
            )),
            "Get" => {
                let key = arg_value(ex, args.first())?;
                let name = self.by_index(ex, &key, 1)?;
                Ok(self.doc.sheet.borrow().param(&name))
            }
            "Set" => {
                let key = arg_value(ex, args.first())?;
                let name = self.by_index(ex, &key, 1)?;
                let v = arg_value(ex, args.get(1))?;
                self.doc.sheet_mut().set_param(&name, &v);
                Ok(Value::Undefined)
            }
            "Fill" => {
                let src = arg_value(ex, args.first())?;
                self.fill(ex, &src)?;
                Ok(Value::Undefined)
            }
            _ => Err(refuse(PARAMS, en)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let name = self.by_index(ex, key, 1)?;
        Ok(self.doc.sheet.borrow().param(&name))
    }
    fn index_set(&self, ex: &mut Execution, key: &Value, v: Value) -> CallResult<()> {
        let name = self.by_index(ex, key, 1)?;
        self.doc.sheet_mut().set_param(&name, &v);
        Ok(())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

pub(crate) struct Areas {
    ty: TypeIdx,
    doc: Rc<Doc>,
}

impl Areas {
    fn new(doc: Rc<Doc>) -> Areas {
        Areas {
            ty: catalog_type(AREAS).unwrap_or(doc.ty),
            doc,
        }
    }

    fn item(&self, i: usize) -> Option<Value> {
        let n = self.doc.sheet.borrow().named.get(i).cloned()?;
        Some(Value::Object(Rc::new(Range::new(
            self.doc.clone(),
            n.area,
            Some(n.name),
        ))))
    }

    fn position(&self, name: &str) -> Option<usize> {
        let k = bsl_prim::fold_name(name);
        self.doc
            .sheet
            .borrow()
            .named
            .iter()
            .position(|n| bsl_prim::fold_name(&n.name) == k)
    }

    fn by_key(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = match key {
            Value::String(s) => self.position(&s.to_string_lossy()),
            _ => usize::try_from(arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?).ok(),
        };
        i.and_then(|i| self.item(i))
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }
}

impl HostObject for Areas {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        m.0.checked_sub(KEY_BASE)
            .and_then(|i| self.item(i as usize))
            .ok_or_else(|| refuse(AREAS, member(self.ty, m, false)))
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(AREAS, member(self.ty, m, false)))
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        Some(MemberId(
            KEY_BASE + u32::try_from(self.position(name)?).ok()?,
        ))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        m.0.checked_sub(KEY_BASE)?;
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "Count" => Ok(Value::from(
                i64::try_from(self.doc.sheet.borrow().named.len()).unwrap_or(i64::MAX),
            )),
            "Get" => {
                let key = arg_value(ex, args.first())?;
                self.by_key(ex, &key)
            }
            "Find" => {
                let name = arg_str(ex, args.first())?.to_string_lossy();
                Ok(self
                    .position(&name)
                    .and_then(|i| self.item(i))
                    .unwrap_or(Value::Undefined))
            }
            _ => Err(refuse(AREAS, en)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.by_key(ex, key)
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.doc.sheet.borrow().named.len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i)
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

const CHART_BY_NAME: MemberId = MemberId(KEY_BASE - 1);

pub(crate) struct Drawings {
    ty: TypeIdx,
    doc: Rc<Doc>,
}

impl Drawings {
    fn pictures(&self) -> CallResult<bool> {
        let pictures = !self.doc.sheet.borrow().pictures.is_empty();
        if pictures && !self.doc.drawings.borrow().is_empty() {
            return Err(refuse(DRAWINGS, "рисунки картинок вместе с диаграммами"));
        }
        Ok(pictures)
    }

    fn len(&self) -> CallResult<usize> {
        Ok(if self.pictures()? {
            self.doc.sheet.borrow().pictures.len()
        } else {
            self.doc.drawings.borrow().len()
        })
    }

    fn picture_ref(&self, id: u32) -> CallResult<Value> {
        let ty = catalog_type(DRAWING).ok_or_else(|| refuse(DRAWINGS, ""))?;
        Ok(Value::Object(Rc::new(PictureRef {
            ty,
            doc: self.doc.clone(),
            id,
        })))
    }

    fn item(&self, i: usize) -> CallResult<Option<Value>> {
        if self.pictures()? {
            let id = self.doc.sheet.borrow().pictures.get(i).map(|d| d.id);
            return id.map(|id| self.picture_ref(id)).transpose();
        }
        Ok(self
            .doc
            .drawings
            .borrow()
            .get(i)
            .map(|d| Value::Object(d.clone())))
    }

    fn by_key(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        let i = match key {
            Value::Number(_) => {
                let n = arg_i64(ex, Some(&Arg::Val(key.clone())), 1)?;
                usize::try_from(n).ok()
            }
            Value::String(s) if self.pictures()? => {
                let name = s.to_string_lossy();
                let id = self.doc.sheet.borrow().find_drawing(&name).map(|d| d.id);
                return match id {
                    Some(id) => self.picture_ref(id),
                    None => Err(HostError::key(msg::PROP_NOT_FOUND).with_arg(name).into()),
                };
            }
            _ => return Err(refuse(DRAWINGS, "Получить (по имени)")),
        };
        i.map_or(Ok(None), |i| self.item(i))?
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }

    fn delete(&self, key: &Value) -> CallResult<()> {
        if (self.doc.sheet.borrow().other.iter()).any(|(n, _)| n == "drawing") {
            return Err(refuse(DRAWINGS, "Удалить (рисунки не картинки)"));
        }
        let pictures = self.pictures()?;
        let id = match key {
            Value::Object(o) => {
                let any = o.as_any();
                if let Some(d) = any.downcast_ref::<PictureRef>() {
                    if !Rc::ptr_eq(&d.doc, &self.doc) {
                        return Ok(());
                    }
                    Some(d.id)
                } else if let Some(d) = any.downcast_ref::<Drawing>() {
                    self.doc.forget_source();
                    let mut charts = self.doc.drawings.borrow_mut();
                    charts.retain(|c| !std::ptr::eq(Rc::as_ptr(c), d));
                    return Ok(());
                } else {
                    None
                }
            }
            Value::String(_) if !pictures && self.len()? > 0 => {
                return Err(refuse(DRAWINGS, "Удалить (диаграмма по имени)"));
            }
            Value::String(s) => {
                (self.doc.sheet.borrow().find_drawing(&s.to_string_lossy())).map(|d| d.id)
            }
            _ => None,
        };
        let id = id.ok_or_else(|| HostError::text("Объект не найден", "Object not found"))?;
        self.doc.sheet_mut().retain_drawings(|d| d.id != id);
        Ok(())
    }
}

impl HostObject for Drawings {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        if m == CHART_BY_NAME {
            return Err(refuse(DRAWINGS, "диаграмма по имени свойства"));
        }
        match m.0.checked_sub(KEY_BASE) {
            Some(id) => self.picture_ref(id),
            None => Err(refuse(DRAWINGS, member(self.ty, m, false))),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(DRAWINGS, member(self.ty, m, false)))
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        if !self.doc.drawings.borrow().is_empty() {
            return Some(CHART_BY_NAME);
        }
        let id = self.doc.sheet.borrow().find_drawing(name)?.id;
        Some(MemberId(KEY_BASE.checked_add(id)?))
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        if m != CHART_BY_NAME {
            m.0.checked_sub(KEY_BASE)?;
        }
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let en = member(self.ty, m, true);
        match en {
            "Count" => Ok(num(u32::try_from(self.len()?).unwrap_or(u32::MAX))),
            "Get" => {
                let key = arg_value(ex, args.first())?;
                self.by_key(ex, &key)
            }
            "Clear" => {
                self.len()?;
                self.doc.forget_source();
                self.doc.drawings.borrow_mut().clear();
                self.doc.sheet_mut().retain_drawings(|_| false);
                Ok(Value::Undefined)
            }
            "Delete" => {
                let key = arg_value(ex, args.first())?;
                self.delete(&key)?;
                Ok(Value::Undefined)
            }
            "Add" => {
                if !self.doc.sheet.borrow().pictures.is_empty() {
                    return Err(refuse(
                        DRAWINGS,
                        "Добавить (в документ с рисунками картинок)",
                    ));
                }
                let kind = arg_value(ex, args.first())?;
                if enum_name(&kind) != Some("Chart") {
                    return Err(refuse(DRAWINGS, "Добавить (рисунок не диаграмма)"));
                }
                let object = ex.construct_by_name("Диаграмма", &mut [])?;
                let ty = catalog_type(DRAWING).ok_or_else(|| refuse(DRAWINGS, en))?;
                let d = Rc::new(Drawing {
                    ty,
                    kind,
                    object,
                    props: RefCell::new(Vec::new()),
                });
                self.doc.forget_source();
                self.doc.drawings.borrow_mut().push(d.clone());
                Ok(Value::Object(d))
            }
            _ => Err(refuse(DRAWINGS, en)),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &Value) -> CallResult<Value> {
        self.by_key(ex, key)
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.len().unwrap_or(1))
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.item(i)?
            .ok_or_else(|| HostError::key(msg::RANGE).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

pub(crate) struct Drawing {
    ty: TypeIdx,
    kind: Value,
    object: Value,
    props: RefCell<Vec<(&'static str, Value)>>,
}

const DRAWING_PROPS: &[&str] = &["Name", "Left", "Top", "Width", "Height", "Details"];

impl Drawing {
    pub(crate) fn object(&self) -> Value {
        self.object.clone()
    }
}

impl HostObject for Drawing {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        match en {
            "DrawingType" => Ok(self.kind.clone()),
            "Object" => Ok(self.object.clone()),
            _ => self
                .props
                .borrow()
                .iter()
                .find(|(n, _)| *n == en)
                .map(|(_, v)| v.clone())
                .ok_or_else(|| refuse(DRAWING, en)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let en = member(self.ty, m, false);
        let Some(name) = DRAWING_PROPS.iter().find(|n| **n == en) else {
            return Err(refuse(DRAWING, en));
        };
        let ok = match *name {
            "Name" => matches!(v, Value::String(_)),
            "Details" => true,
            _ => matches!(v, Value::Number(_)),
        };
        if !ok {
            return Err(refuse(DRAWING, &format!("{en} (значение другого типа)")));
        }
        let mut props = self.props.borrow_mut();
        match props.iter_mut().find(|(n, _)| *n == *name) {
            Some(slot) => slot.1 = v,
            None => props.push((name, v)),
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(DRAWING, member(self.ty, m, true)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}

pub(crate) struct PictureRef {
    ty: TypeIdx,
    doc: Rc<Doc>,
    id: u32,
}

impl HostObject for PictureRef {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let en = member(self.ty, m, false);
        let sheet = self.doc.sheet.borrow();
        let Some(d) = sheet.pictures.iter().find(|d| d.id == self.id) else {
            return Err(refuse(DRAWING, &format!("{en} (рисунок удален)")));
        };
        match en {
            "Picture" => Ok(match &d.picture {
                Some(p) => {
                    ex.reserve(p.data.len() as u64)?;
                    bsl_stdlib::picture_of_parts(bsl_stdlib::PictureParts {
                        data: Some(p.data.clone()),
                        transparent: p.transparent,
                        pixel: p.pixel,
                    })
                }
                None => ex.construct_by_name("Картинка", &mut [])?,
            }),
            "Name" => Ok(Value::from(
                d.name
                    .clone()
                    .unwrap_or_else(|| format!("D{}", d.id))
                    .as_str(),
            )),
            _ => Err(refuse(DRAWING, en)),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let en = member(self.ty, m, false);
        if en != "Picture" {
            return Err(refuse(DRAWING, en));
        }
        let picture = match bsl_stdlib::picture_parts(&v) {
            Some(bsl_stdlib::PictureParts {
                data: Some(data),
                transparent,
                pixel,
            }) => Some(crate::model::SheetPicture {
                data,
                transparent,
                pixel,
            }),
            _ => return Err(refuse(DRAWING, "Картинка (не картинка из данных)")),
        };
        self.doc.forget_source();
        let mut sheet = self.doc.sheet_mut();
        match sheet.pictures.iter_mut().find(|d| d.id == self.id) {
            Some(d) => {
                d.picture = picture;
                Ok(())
            }
            None => Err(refuse(DRAWING, "Картинка (рисунок удален)")),
        }
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(DRAWING, member(self.ty, m, true)))
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(None)
    }
}
