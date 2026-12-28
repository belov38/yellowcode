use std::any::Any;
use std::rc::Rc;

use bsl_prim::{Str, fold_name};
use bsl_vm::{
    Arg, CallError, CallResult, Exception, Execution, HostError, HostObject, MemberId, MemberKind,
    TypeId, Value as VmValue,
};
use onec_client::{
    Coll, FormItem, FormRun, ItemEvent, ItemProp, PropValue, Session, SessionError, TablePeriod,
    Value,
    tabular::{ListItem, ValueList},
};

use super::collections;
use super::values::{arg_value, from_vm, to_vm};
use super::{Shared, Types, WeakShared, stop};

pub(super) fn is_form_member(folded: &str) -> bool {
    matches!(
        folded,
        "элементы" | "items" | "текущийэлемент" | "currentitem" | "навигационнаяссылка" | "url"
    )
}

pub(super) const FORM_ITEMS: MemberId = MemberId(u32::MAX - 1);
pub(super) const FORM_CURRENT: MemberId = MemberId(u32::MAX - 2);
pub(super) const FORM_URL: MemberId = MemberId(u32::MAX - 3);

pub(super) fn form_member(name: &str) -> Option<MemberId> {
    match &*fold_name(name) {
        "элементы" | "items" => Some(FORM_ITEMS),
        "текущийэлемент" | "currentitem" => Some(FORM_CURRENT),
        "навигационнаяссылка" | "url" => Some(FORM_URL),
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ItemTypes {
    pub(super) all: TypeId,
    pub(super) item: TypeId,
    pub(super) group: TypeId,
    pub(super) field: TypeId,
    pub(super) button: TypeId,
    pub(super) table: TypeId,
    pub(super) decoration: TypeId,
    pub(super) state: TypeId,
    pub(super) list: TypeId,
    pub(super) rows: TypeId,
}

#[derive(Debug, Default)]
pub(crate) struct ItemsHost {
    local: Vec<(usize, i64, String, Local)>,
    periods: Vec<(usize, i64, VmValue)>,
}

#[derive(Debug, Clone)]
enum Local {
    Server(Value),
    Client(VmValue),
}

fn shared(w: &WeakShared) -> CallResult<Shared> {
    w.upgrade().ok_or_else(|| {
        HostError::text("Сеанс клиента закрыт", "The client session is closed").into()
    })
}

fn loaded(ex: &mut Execution, bridge: &Shared, form: usize) -> Result<(), Exception> {
    let r = {
        let mut b = bridge.borrow_mut();
        if b.frm(form).items_loaded() {
            return Ok(());
        }
        match b.form_parts(form) {
            Some((session, run, _)) => session.form_items(run),
            None => return Err(stop(ex, "the form of the items is closed", false)),
        }
    };
    r.map_err(|e| {
        let t = format!("the items of the form were not read (logForm?cmd=elements): {e}");
        stop(ex, &t, false)
    })
}

fn refuse(ex: &mut Execution, what: &str) -> CallError {
    CallError::Exc(stop(
        ex,
        &format!("{what}: not supported on this client (not implemented)"),
        false,
    ))
}

pub(super) fn items_value(bridge: WeakShared, types: Types, form: usize) -> VmValue {
    VmValue::Object(Rc::new(ItemsObject {
        bridge,
        form,
        types,
    }))
}

pub(super) fn item_value(bridge: &WeakShared, form: usize, types: Types, id: i64) -> VmValue {
    VmValue::Object(Rc::new(ItemObject {
        bridge: bridge.clone(),
        form,
        types,
        id,
    }))
}

pub(super) fn current_item(
    ex: &mut Execution,
    bridge: &WeakShared,
    types: Types,
    form: usize,
) -> CallResult<VmValue> {
    let b = shared(bridge)?;
    loaded(ex, &b, form)?;
    let id = b.borrow().frm(form).current().item;
    Ok(match id {
        Some(id) if b.borrow().frm(form).item(id).is_some() => item_value(bridge, form, types, id),
        _ => VmValue::Undefined,
    })
}

fn item_of(v: &VmValue) -> Option<i64> {
    match v {
        VmValue::Object(o) => o.as_any().downcast_ref::<ItemObject>().map(|i| i.id),
        _ => None,
    }
}

pub(super) fn set_current_item(
    ex: &mut Execution,
    bridge: &WeakShared,
    v: &VmValue,
    form: usize,
) -> CallResult<()> {
    let b = shared(bridge)?;
    loaded(ex, &b, form)?;
    let Some(id) = item_of(v) else {
        return Err(HostError::text(
            "Неверный тип значения: ожидается элемент формы",
            "Wrong type: an item of the form is expected",
        )
        .into());
    };
    if b.borrow()
        .frm(form)
        .item(id)
        .is_some_and(|i| i.kind.as_deref() == Some("CommandBarButton"))
    {
        return Ok(());
    }
    b.borrow_mut().frm_mut(form).current_mut().item = Some(id);
    Ok(())
}

fn moved_current(run: &FormRun, group: i64, page: i64) -> Option<i64> {
    let items = run.items();
    let shown = match run.current().page(group) {
        Some(name) => {
            items
                .iter()
                .find(|p| p.parent == Some(group) && p.name == name)?
                .id
        }
        None => {
            items
                .iter()
                .find(|p| {
                    p.parent == Some(group) && p.kind.as_deref() == Some("Page") && p.visible
                })?
                .id
        }
    };
    if shown == page {
        return None;
    }
    let current = run.current().item?;
    let mut at = run.item(current);
    let mut within = current == group;
    for _ in 0..=items.len() {
        let Some(i) = at else { break };
        if i.id == shown {
            within = true;
            break;
        }
        at = i.parent.and_then(|p| run.item(p));
    }
    if !within {
        return None;
    }
    let first = items
        .iter()
        .find(|i| i.parent == Some(page) && !i.predefined)?;
    match (first.tag.as_str(), first.kind.as_deref()) {
        ("button", Some("UsualButton")) | ("table", _) | ("field", Some("InputField")) => {
            Some(first.id)
        }
        _ => None,
    }
}

const ITEMS_FIND: MemberId = MemberId(u32::MAX - 10);
const ITEMS_COUNT: MemberId = MemberId(u32::MAX - 11);
const ITEMS_CHANGE: MemberId = MemberId(u32::MAX - 12);

struct ItemsObject {
    bridge: WeakShared,
    form: usize,
    types: Types,
}

impl ItemsObject {
    fn ids(&self) -> CallResult<Vec<i64>> {
        let b = shared(&self.bridge)?;
        let ids = b
            .borrow()
            .frm(self.form)
            .items()
            .iter()
            .map(|i| i.id)
            .collect();
        Ok(ids)
    }
}

fn item_by_key(
    ex: &mut Execution,
    run: &FormRun,
    ids: &[i64],
    key: &VmValue,
) -> CallResult<Option<i64>> {
    match key {
        VmValue::String(s) => {
            let n = s.to_string_lossy();
            Ok(ids.iter().copied().find(|id| {
                run.item(*id)
                    .is_some_and(|i| fold_name(&i.name) == fold_name(&n))
            }))
        }
        VmValue::Number(n) => {
            let i = n.to_i64().and_then(|i| usize::try_from(i).ok());
            Ok(i.and_then(|i| ids.get(i).copied()))
        }
        _ => Err(CallError::Exc(ex.error(HostError::text(
            "Неверный тип индекса",
            "Wrong type of the index",
        )))),
    }
}

impl HostObject for ItemsObject {
    fn type_id(&self) -> TypeId {
        self.types.items.all
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn lacks_property(&self, name: &str) -> bool {
        let n = fold_name(name);
        if matches!(
            &*n,
            "найти"
                | "find"
                | "количество"
                | "count"
                | "добавить"
                | "add"
                | "удалить"
                | "delete"
                | "переместить"
                | "move"
                | "вставить"
                | "insert"
        ) {
            return false;
        }
        let Some(b) = self.bridge.upgrade() else {
            return false;
        };
        let b = b.borrow();
        !b.frm(self.form)
            .items()
            .iter()
            .any(|i| fold_name(&i.name) == n)
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let b = self
            .bridge
            .upgrade()
            .ok_or_else(|| stop(ex, "the client session is closed", false))?;
        loaded(ex, &b, self.form)?;
        match &*fold_name(name) {
            "найти" | "find" => return Ok(Some(ITEMS_FIND)),
            "количество" | "count" => return Ok(Some(ITEMS_COUNT)),
            "добавить"
            | "add"
            | "удалить"
            | "delete"
            | "переместить"
            | "move"
            | "вставить"
            | "insert" => {
                return Ok(Some(ITEMS_CHANGE));
            }
            _ => {}
        }
        let at = b
            .borrow()
            .frm(self.form)
            .items()
            .iter()
            .position(|i| fold_name(&i.name) == fold_name(name));
        match at.and_then(|i| u32::try_from(i).ok()) {
            Some(i) => Ok(Some(MemberId(i))),
            None => Err(stop(
                ex,
                &format!("Элементы.{name}: no such item of the form"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        Some(match m {
            ITEMS_FIND => MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            },
            ITEMS_COUNT => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            },
            ITEMS_CHANGE => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: None,
            },
            _ => MemberKind::Property {
                readable: true,
                writable: false,
            },
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let ids = self.ids()?;
        let id = ids
            .get(m.0 as usize)
            .copied()
            .ok_or_else(|| HostError::text("Нет элемента", "No item"))?;
        Ok(item_value(&self.bridge, self.form, self.types, id))
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text(
            "Поле объекта недоступно для записи",
            "The field is read only",
        )
        .into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        match m {
            ITEMS_COUNT => Ok(VmValue::Number(bsl_prim::Number::from_i64(
                i64::try_from(self.ids()?.len()).unwrap_or(i64::MAX),
            ))),
            ITEMS_FIND => {
                let key = arg_value(ex, args.first().unwrap_or(&Arg::Omitted))?;
                let b = shared(&self.bridge)?;
                let ids = self.ids()?;
                let found = item_by_key(ex, b.borrow().frm(self.form), &ids, &key)?;
                Ok(found.map_or(VmValue::Undefined, |id| {
                    item_value(&self.bridge, self.form, self.types, id)
                }))
            }
            _ => Err(refuse(
                ex,
                "Элементы.Добавить/Удалить/Переместить on the client",
            )),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        let b = shared(&self.bridge)?;
        loaded(ex, &b, self.form)?;
        let ids = self.ids()?;
        let found = item_by_key(ex, b.borrow().frm(self.form), &ids, key)?;
        found
            .map(|id| item_value(&self.bridge, self.form, self.types, id))
            .ok_or_else(|| HostError::text("Элемент не найден", "No such item").into())
    }
    fn iter_len(&self, ex: &mut Execution) -> Option<usize> {
        let b = self.bridge.upgrade()?;
        loaded(ex, &b, self.form).ok()?;
        self.ids().ok().map(|i| i.len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        let id = self
            .ids()?
            .get(i)
            .copied()
            .ok_or_else(|| HostError::text("Нет элемента", "No item"))?;
        Ok(item_value(&self.bridge, self.form, self.types, id))
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("ВсеЭлементыФормы")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Member {
    Name,
    Kind,
    ExtendedTooltip,
    StatePresentation,
    Prop(ItemProp),
    CurrentPage,
    CurrentRow,
    CurrentParent,
    CurrentData,
    Selected,
    CurrentItem,
    Parent,
    Children,
    Local,
    Representation,
    RowData,
    Collection,
    Popup,
    Hidden,
    Expand,
    Collapse,
    Refresh,
    Refused,
    Document,
    CurrentArea,
    SelectionBounds,
    SelectedAreas,
}

const MEMBERS: &[(&str, &str, Member)] = &[
    ("Имя", "name", Member::Name),
    ("Вид", "type", Member::Kind),
    (
        "РасширеннаяПодсказка",
        "extendedtooltip",
        Member::ExtendedTooltip,
    ),
    (
        "ОтображениеСостояния",
        "statepresentation",
        Member::StatePresentation,
    ),
    ("Документ", "document", Member::Document),
    ("Видимость", "visible", Member::Prop(ItemProp::Visible)),
    ("Доступность", "enabled", Member::Prop(ItemProp::Enabled)),
    (
        "ТолькоПросмотр",
        "readonly",
        Member::Prop(ItemProp::ReadOnly),
    ),
    ("Заголовок", "title", Member::Prop(ItemProp::Title)),
    ("Пометка", "check", Member::Prop(ItemProp::Check)),
    (
        "СписокВыбора",
        "choicelist",
        Member::Prop(ItemProp::ChoiceList),
    ),
    ("ОтборСтрок", "rowfilter", Member::Prop(ItemProp::RowFilter)),
    ("Период", "period", Member::Prop(ItemProp::Period)),
    ("ТекущаяСтраница", "currentpage", Member::CurrentPage),
    ("ТекущаяСтрока", "currentrow", Member::CurrentRow),
    ("ТекущийРодитель", "currentparent", Member::CurrentParent),
    ("ТекущиеДанные", "currentdata", Member::CurrentData),
    ("ВыделенныеСтроки", "selectedrows", Member::Selected),
    ("ТекущийЭлемент", "currentitem", Member::CurrentItem),
    ("ТекущаяОбласть", "currentarea", Member::CurrentArea),
    ("Родитель", "parent", Member::Parent),
    ("ПодчиненныеЭлементы", "childitems", Member::Children),
    ("ДанныеСтроки", "rowdata", Member::RowData),
    ("Развернуть", "expand", Member::Expand),
    ("Свернуть", "collapse", Member::Collapse),
    ("Обновить", "refresh", Member::Refresh),
    ("ВыделенныеДаты", "selecteddates", Member::Collection),
    ("Скрыть", "hide", Member::Popup),
    ("Показать", "show", Member::Popup),
    ("Скрыта", "hidden", Member::Hidden),
    ("КнопкаПоУмолчанию", "defaultbutton", Member::Local),
    ("ОтображениеСтраниц", "pagesrepresentation", Member::Local),
    ("ТекстПодвала", "footertext", Member::Local),
    ("Подсказка", "tooltip", Member::Local),
    ("ПодсказкаВвода", "inputhint", Member::Local),
    (
        "АвтоОтметкаНезаполненного",
        "automarkincomplete",
        Member::Local,
    ),
    ("ОтметкаНезаполненного", "markincomplete", Member::Local),
    ("КнопкаОчистки", "clearbutton", Member::Local),
    ("КнопкаВыбора", "choicebutton", Member::Local),
    ("КнопкаОткрытия", "openbutton", Member::Local),
    ("Картинка", "picture", Member::Local),
    ("Ширина", "width", Member::Local),
    ("Высота", "height", Member::Local),
    ("ЦветТекста", "textcolor", Member::Local),
    ("ЦветФона", "backcolor", Member::Local),
    ("Шрифт", "font", Member::Local),
    ("Отображение", "representation", Member::Representation),
    ("Формат", "format", Member::Local),
    ("ФорматРедактирования", "editformat", Member::Local),
    ("Редактирование", "edit", Member::Local),
    ("Защита", "protection", Member::Local),
    (
        "ГиперссылкаПеренесенногоЗаголовкаШкалыВремени",
        "wrappedtimescaleheaderhyperlink",
        Member::Local,
    ),
    (
        "ГиперссылкаЭлементаШкалыВремени",
        "timescaleitemhyperlink",
        Member::Local,
    ),
    (
        "ГиперссылкаЭлементаИзмерения",
        "dimensionitemhyperlink",
        Member::Local,
    ),
    ("ДобавитьСтроку", "addrow", Member::Refused),
    ("СкопироватьСтроку", "copyrow", Member::Refused),
    ("ИзменитьСтроку", "changerow", Member::Refused),
    (
        "ЗакончитьРедактированиеСтроки",
        "endeditrow",
        Member::Refused,
    ),
    ("Активизировать", "activate", Member::Refused),
    (
        "ПолучитьВыделенныеОбласти",
        "getselectedareas",
        Member::SelectedAreas,
    ),
    (
        "ПолучитьГраницыВыделения",
        "gettextselectionbounds",
        Member::SelectionBounds,
    ),
];

const METHOD_BASE: u32 = 1000;

fn member_of(name: &str) -> Option<(usize, Member)> {
    let n = fold_name(name);
    MEMBERS
        .iter()
        .position(|(ru, en, _)| fold_name(ru) == n || fold_name(en) == n)
        .and_then(|i| MEMBERS.get(i).map(|m| (i, m.2)))
}

fn member_name(i: usize) -> &'static str {
    MEMBERS.get(i).map_or("", |m| m.0)
}

fn is_method(m: Member) -> bool {
    matches!(
        m,
        Member::RowData
            | Member::Expand
            | Member::Collapse
            | Member::Refresh
            | Member::Popup
            | Member::Hidden
            | Member::Refused
            | Member::SelectionBounds
            | Member::SelectedAreas
    )
}

pub(super) struct ItemObject {
    bridge: WeakShared,
    form: usize,
    types: Types,
    pub(super) id: i64,
}

impl ItemObject {
    pub(super) fn form_index(&self) -> usize {
        self.form
    }

    fn activation(&self, ex: &mut Execution, item: &FormItem, event_en: &str) -> CallResult<()> {
        let b = shared(&self.bridge)?;
        let handlers: Vec<onec_client::EventHandler> = b
            .borrow()
            .frm(self.form)
            .view()
            .handlers
            .iter()
            .filter(|h| {
                h.item.as_deref() == Some(item.name.as_str()) && h.event_en == Some(event_en)
            })
            .cloned()
            .collect();
        let Some(h) = handlers.first() else {
            return Ok(());
        };
        if handlers.len() > 1
            || h.call_type.is_some()
            || h.place != onec_client::HandlerPlace::Client
        {
            return Err(self.refuse(
                ex,
                &format!(
                    "{event_en}: the handler {} (an extension or not on the client)",
                    h.handler
                ),
            ));
        }
        let chain = onec_client::FormEventChain {
            slots: vec![onec_client::EventHandlerSlot {
                handlers: vec![(h.handler.clone(), onec_client::HandlerCallType::Before)],
            }],
        };
        let mut args = [Arg::Val(item_value(
            &self.bridge,
            self.form,
            self.types,
            self.id,
        ))];
        super::call_form_chain(ex, self.form, &chain, &mut args, None, None)?;
        Ok(())
    }

    fn item(&self) -> CallResult<FormItem> {
        let b = shared(&self.bridge)?;
        let item = b.borrow().frm(self.form).item(self.id).cloned();
        item.ok_or_else(|| HostError::text("Элемент удален", "The item is deleted").into())
    }

    fn member(m: MemberId) -> Option<(usize, Member)> {
        let i = m.0.checked_sub(METHOD_BASE).unwrap_or(m.0) as usize;
        MEMBERS.get(i).map(|x| (i, x.2))
    }

    fn collection(&self, run: &FormRun, item: &FormItem) -> Option<Coll> {
        let path = item.data_path.as_deref()?;
        collection_of_path(run, path)
    }

    fn refuse(&self, ex: &mut Execution, what: &str) -> CallError {
        let name = self.item().map(|i| i.name).unwrap_or_default();
        refuse(ex, &format!("Элементы.{name}.{what}"))
    }
}

fn apply_collection_row_filter(
    b: &Shared,
    form: usize,
    table_id: i64,
    coll: Coll,
    filter: Option<&Value>,
) -> CallResult<()> {
    let props: &[(String, Value)] = match filter {
        None => &[],
        Some(Value::Structure(s)) => s.props(),
        Some(_) => &[],
    };
    if props.is_empty() {
        b.borrow_mut()
            .frm_mut(form)
            .current_mut()
            .table_mut(table_id)
            .filtered_rows = None;
        return Ok(());
    }
    let (matched, first_col) = {
        let guard = b.borrow();
        let run = guard.frm(form);
        let cols = run.coll_columns(coll);
        let mut criteria: Vec<(usize, &Value)> = Vec::with_capacity(props.len());
        for (key, fval) in props {
            let folded = fold_name(key);
            let col_idx = cols
                .iter()
                .position(|c| {
                    c.name.as_deref().is_some_and(|n| fold_name(n) == folded)
                        || c.name_ru.as_deref().is_some_and(|n| fold_name(n) == folded)
                })
                .ok_or_else(|| {
                    HostError::text(
                        &format!("Поле объекта не обнаружено ({key})"),
                        &format!("Column not found ({key})"),
                    )
                })?;
            criteria.push((col_idx, fval));
        }
        let Ok(rows) = run.coll_rows(coll, None) else {
            return Ok(());
        };
        let mut matched = Vec::new();
        for id in rows {
            let mut ok = true;
            for &(col_idx, fval) in &criteria {
                let matches = match run.coll_cell(coll, id, col_idx) {
                    Ok(onec_client::object::Cell::Value(cv)) => row_filter_matches(&cv, fval),
                    _ => false,
                };
                if !matches {
                    ok = false;
                    break;
                }
            }
            if ok {
                matched.push(id);
            }
        }
        (matched, first_column(run, table_id))
    };

    let mut bb = b.borrow_mut();
    let t = bb.frm_mut(form).current_mut().table_mut(table_id);
    t.filtered_rows = Some(matched.clone());
    if let Some(&first_id) = matched.first() {
        let keep = t
            .row
            .as_ref()
            .and_then(row_id)
            .is_some_and(|cur| matched.contains(&cur));
        if !keep && let Ok(dec) = onec_client::Decimal::parse(&first_id.to_string()) {
            let first_val = Value::Number(dec);
            t.row = Some(first_val.clone());
            t.selected = vec![first_val];
            if t.column.is_none() {
                t.column = first_col;
            }
        }
    }
    Ok(())
}

fn row_filter_matches(cell: &Value, flt: &Value) -> bool {
    if let Value::Array(arr) = flt {
        return arr.items.iter().all(|e| row_filter_matches(cell, e));
    }
    match (cell, flt) {
        (Value::Date(d1), Value::Date(d2)) => {
            let (y1, m1, day1, ..) = d1.parts();
            let (y2, m2, day2, ..) = d2.parts();
            (y1, m1, day1) == (y2, m2, day2)
        }
        (Value::String(rs), Value::String(fs)) => row_filter_string_matches(rs, fs),
        (_, Value::String(fs)) => {
            let rs = row_filter_value_string(cell);
            row_filter_string_matches(&rs, fs)
        }
        (Value::String(_), _) => false,
        _ => cell == flt,
    }
}

fn row_filter_string_matches(row_str: &str, flt_str: &str) -> bool {
    if row_str.is_empty() {
        return false;
    }
    if flt_str.is_empty() {
        return true;
    }
    row_str.to_lowercase().contains(&flt_str.to_lowercase())
}

fn row_filter_value_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "Да".to_string(),
        Value::Bool(false) => "Нет".to_string(),
        Value::Date(d) if !d.is_empty() => {
            let (y, m, day, h, mi, s) = d.parts();
            format!("{day:02}.{m:02}.{y:04} {h}:{mi:02}:{s:02}")
        }
        Value::Uuid(u) => u.to_string(),
        _ => String::new(),
    }
}

pub(super) fn collection_of_path(run: &FormRun, path: &str) -> Option<Coll> {
    let (head, rest) = match path.split_once('.') {
        Some((h, r)) => (h, Some(r)),
        None => (path, None),
    };
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let at = run.attributes().iter().position(|a| {
        let f = &a.attribute.field;
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|n| same(n, head))
    })?;
    match rest {
        None => run.collection(at, None),
        Some(t) => run.table_collection(at, t),
    }
}

fn bool_of(ex: &mut Execution, v: &VmValue, what: &str) -> CallResult<bool> {
    match v {
        VmValue::Bool(b) => Ok(*b),
        _ => Err(CallError::Exc(ex.error(HostError::text(
            &format!("Неверный тип значения ({what})"),
            &format!("Wrong type of the value ({what})"),
        )))),
    }
}

fn kept(ex: &mut Execution, v: &VmValue, what: &str) -> CallResult<Value> {
    from_vm(ex, v).map_err(|e| CallError::Exc(stop(ex, &format!("{what}: {e}"), false)))
}

fn row_value(ex: &Execution, v: &Value, types: Types) -> VmValue {
    to_vm(ex, v, types.server)
}

fn shown_row(ex: &Execution, bridge: &WeakShared, form: usize, v: &Value, types: Types) -> VmValue {
    if let Value::Ref(r) = v
        && let Some(p) = bridge
            .upgrade()
            .and_then(|b| b.borrow().frm(form).presentation_of(r))
    {
        return super::values::server_value(types.server, Some(v.clone()), &p);
    }
    row_value(ex, v, types)
}

fn parse_iso_date(text: &str) -> bsl_prim::BslDate {
    let n = |r: std::ops::Range<usize>| text.get(r)?.parse::<u32>().ok();
    if text.len() != 19 {
        return bsl_prim::BslDate::EMPTY;
    }
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(s)) =
        (n(0..4), n(5..7), n(8..10), n(11..13), n(14..16), n(17..19))
    else {
        return bsl_prim::BslDate::EMPTY;
    };
    bsl_prim::BslDate::from_parts(y, mo, d, h, mi, s).unwrap_or(bsl_prim::BslDate::EMPTY)
}

fn table_period_from_bsl(
    variant: &str,
    start: bsl_prim::BslDate,
    end: bsl_prim::BslDate,
) -> TablePeriod {
    const EMPTY: &str = "0001-01-01T00:00:00";
    if variant != "Custom" {
        return TablePeriod {
            variant: variant.to_string(),
            start: EMPTY.to_string(),
            end: EMPTY.to_string(),
        };
    }
    let fmt = |d: bsl_prim::BslDate, end_of_day: bool| {
        if d == bsl_prim::BslDate::EMPTY {
            EMPTY.to_string()
        } else {
            let p = d.parts();
            if end_of_day {
                format!("{:04}-{:02}-{:02}T23:59:59", p.year, p.month, p.day)
            } else {
                format!("{:04}-{:02}-{:02}T00:00:00", p.year, p.month, p.day)
            }
        }
    };
    TablePeriod {
        variant: "Custom".to_string(),
        start: fmt(start, false),
        end: fmt(end, true),
    }
}

fn std_period_type_id() -> TypeId {
    platform_catalog::catalog()
        .find_type("СтандартныйПериод")
        .map_or(TypeId::UNDEFINED, TypeId::of_catalog)
}

fn unwrap_period(v: &VmValue) -> VmValue {
    if let VmValue::Object(o) = v
        && let Some(tp) = o.as_any().downcast_ref::<TablePeriodObject>()
    {
        return tp.inner.clone();
    }
    v.clone()
}

fn construct_std_period(ex: &mut Execution, p: &TablePeriod) -> CallResult<Option<VmValue>> {
    if p.variant == "Custom" {
        let start = parse_iso_date(&p.start);
        let end = parse_iso_date(&p.end);
        let v = ex.construct_by_name(
            "СтандартныйПериод",
            &mut [Arg::Val(VmValue::Date(start)), Arg::Val(VmValue::Date(end))],
        )?;
        return Ok(Some(v));
    }
    let Some(vt) = platform_catalog::catalog().find_type("ВариантСтандартногоПериода")
    else {
        return Ok(None);
    };
    let Some(ev) = bsl_stdlib::enums::enum_value(vt, &p.variant)
        .or_else(|| bsl_stdlib::enums::client_enum_value(vt, &p.variant))
    else {
        return Ok(None);
    };
    let v = ex.construct_by_name("СтандартныйПериод", &mut [Arg::Val(ev)])?;
    Ok(Some(v))
}

fn read_period_value(ex: &mut Execution, v: &VmValue) -> CallResult<Option<TablePeriod>> {
    let VmValue::Object(obj) = v else {
        return Ok(None);
    };
    let expected = std_period_type_id();
    if expected == TypeId::UNDEFINED || HostObject::type_id(obj.as_ref()) != expected {
        return Ok(None);
    }
    let var_val = ex.get_member(v, "Вариант")?;
    let Some(en) = bsl_stdlib::enums::as_enum_value(&var_val) else {
        return Ok(None);
    };
    let variant = en.name_en().to_string();
    let (start, end) = if variant == "Custom" {
        let s = match ex.get_member(v, "ДатаНачала")? {
            VmValue::Date(d) => d,
            _ => bsl_prim::BslDate::EMPTY,
        };
        let e = match ex.get_member(v, "ДатаОкончания")? {
            VmValue::Date(d) => d,
            _ => bsl_prim::BslDate::EMPTY,
        };
        (s, e)
    } else {
        (bsl_prim::BslDate::EMPTY, bsl_prim::BslDate::EMPTY)
    };
    Ok(Some(table_period_from_bsl(&variant, start, end)))
}

pub(super) fn sync_table_periods(ex: &mut Execution, bridge: &Shared) {
    let entries: Vec<(usize, i64, VmValue)> = bridge.borrow().items.periods.clone();
    for (form, id, inner) in entries {
        let Ok(Some(tp)) = read_period_value(ex, &inner) else {
            continue;
        };
        let changed = {
            let bb = bridge.borrow();
            bb.run_at(form)
                .and_then(|r| r.item(id))
                .is_some_and(|it| it.period.as_ref().unwrap_or(&TablePeriod::none()) != &tp)
        };
        if changed {
            let mut bb = bridge.borrow_mut();
            if bb.run_at(form).is_some() {
                let _ =
                    bb.frm_mut(form)
                        .set_item(id, ItemProp::Period, PropValue::Period(Some(tp)));
            }
        }
    }
}

struct TablePeriodObject {
    bridge: WeakShared,
    form: usize,
    id: i64,
    inner: VmValue,
}

impl TablePeriodObject {
    fn inner_obj(&self) -> CallResult<&dyn HostObject> {
        match &self.inner {
            VmValue::Object(o) => Ok(o.as_ref()),
            _ => Err(HostError::text("Неверный период", "Invalid period").into()),
        }
    }
}

impl HostObject for TablePeriodObject {
    fn type_id(&self) -> TypeId {
        match &self.inner {
            VmValue::Object(o) => HostObject::type_id(o.as_ref()),
            _ => std_period_type_id(),
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        self.inner_obj()?.get(ex, m)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        self.inner_obj()?.set(ex, m, v)?;
        if let Some(tp) = read_period_value(ex, &self.inner)?
            && let Some(b) = self.bridge.upgrade()
        {
            let mut bb = b.borrow_mut();
            if bb.run_at(self.form).is_some() {
                let _ = bb.frm_mut(self.form).set_item(
                    self.id,
                    ItemProp::Period,
                    PropValue::Period(Some(tp)),
                );
            }
        }
        Ok(())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        self.inner_obj()?.call(ex, m, args)
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let rhs = match other.as_any().downcast_ref::<TablePeriodObject>() {
            Some(o) => match &o.inner {
                VmValue::Object(r) => r.as_ref(),
                _ => return None,
            },
            None => other,
        };
        match &self.inner {
            VmValue::Object(l) => l.equals(rhs),
            _ => None,
        }
    }
    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        self.inner_obj()?.presentation(ex)
    }
}

impl HostObject for ItemObject {
    fn type_id(&self) -> TypeId {
        let tag = self.bridge.upgrade().and_then(|b| {
            b.try_borrow()
                .ok()
                .and_then(|b| b.frm(self.form).item(self.id).map(|i| i.tag.clone()))
        });
        let t = &self.types.items;
        match tag.as_deref() {
            Some("group" | "autoCommandBar" | "contextMenuRef") => t.group,
            Some("field") => t.field,
            Some("button") => t.button,
            Some("table") => t.table,
            Some("decoration") => t.decoration,
            _ => t.item,
        }
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        match member_of(name) {
            Some((i, m)) => {
                if m == Member::Prop(ItemProp::Period) {
                    let has_period = self.bridge.upgrade().is_some_and(|b| {
                        let bb = b.borrow();
                        let run = bb.frm(self.form);
                        run.item(self.id).is_some_and(|it| {
                            it.tag == "table"
                                && (run.has_dynamic_list(self.id) || it.period.is_some())
                        })
                    });
                    if !has_period {
                        return Ok(None);
                    }
                }
                if matches!(m, Member::Popup | Member::Hidden)
                    && self
                        .item()
                        .is_ok_and(|i| i.kind.as_deref() != Some("UsualGroup"))
                {
                    return Ok(None);
                }
                let i = u32::try_from(i).unwrap_or(u32::MAX);
                Ok(Some(MemberId(if is_method(m) {
                    METHOD_BASE + i
                } else {
                    i
                })))
            }
            None => {
                let item = self.item().map(|i| i.name).unwrap_or_default();
                Err(stop(
                    ex,
                    &format!(
                        "Элементы.{item}.{name}: this property of an item is not supported on this client (not implemented)"
                    ),
                    false,
                ))
            }
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (_, x) = Self::member(m)?;
        Some(match x {
            Member::RowData => MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            },
            Member::Expand => MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(2),
            },
            Member::Collapse => MemberKind::Method {
                is_function: false,
                min_args: 1,
                max_args: Some(1),
            },
            Member::Refresh | Member::Popup => MemberKind::Method {
                is_function: false,
                min_args: 0,
                max_args: Some(0),
            },
            Member::Hidden => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            },
            Member::SelectionBounds => MemberKind::Method {
                is_function: false,
                min_args: 2,
                max_args: Some(2),
            },
            Member::SelectedAreas => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            },
            Member::Refused => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: None,
            },
            Member::Name
            | Member::Kind
            | Member::ExtendedTooltip
            | Member::StatePresentation
            | Member::Document
            | Member::Parent
            | Member::Children
            | Member::CurrentData
            | Member::Selected
            | Member::Collection => MemberKind::Property {
                readable: true,
                writable: false,
            },
            _ => MemberKind::Property {
                readable: true,
                writable: true,
            },
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let Some((i, x)) = Self::member(m) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        let b = shared(&self.bridge)?;
        let item = self.item()?;
        let t = self.types;
        match x {
            Member::Collection => {
                let name = member_name(i);
                let key = (self.form, self.id);
                let Some(d) = super::host_data(ex) else {
                    return Err(self.refuse(ex, name));
                };
                if let Some((_, _, v)) = d
                    .item_values
                    .iter()
                    .find(|(k, n, _)| *k == key && *n == name)
                {
                    return Ok(v.clone());
                }
                let v = ex.construct_by_name("Массив", &mut [])?;
                if let Some(d) = super::host_data(ex) {
                    d.item_values.push((key, name, v.clone()));
                }
                Ok(v)
            }
            Member::Name => Ok(VmValue::String(Str::from(item.name.as_str()))),
            Member::Kind => {
                let enum_name = match item.tag.as_str() {
                    "group" | "autoCommandBar" | "contextMenuRef" => Some("ВидГруппыФормы"),
                    "field" => Some("ВидПоляФормы"),
                    "button" => Some("ВидКнопкиФормы"),
                    "decoration" => Some("ВидДекорацииФормы"),
                    _ => None,
                };
                let value = enum_name
                    .and_then(|n| platform_catalog::catalog().find_type(n))
                    .zip(item.kind.as_deref())
                    .and_then(|(t, k)| {
                        bsl_stdlib::enums::enum_value(t, k)
                            .or_else(|| bsl_stdlib::enums::client_enum_value(t, k))
                    });
                value.ok_or_else(|| {
                    self.refuse(
                        ex,
                        &format!(
                            "Вид: the kind {:?} of this item is not known here",
                            item.kind
                        ),
                    )
                })
            }
            Member::CurrentArea => {
                let found = {
                    let run = b.borrow();
                    let run = run.frm(self.form);
                    let attr = item
                        .data_path
                        .as_deref()
                        .and_then(|p| run.sheet_attribute(p));
                    attr.map(|a| match run.current_area(self.id) {
                        Some(r) => (
                            a,
                            run.sheet_area_at(a, r)
                                .unwrap_or_else(|| super::sheet::corners_name(r)),
                            r,
                        ),
                        None => (a, "R1C1".to_string(), [0, 0, 0, 0]),
                    })
                };
                match found {
                    Some((a, n, r)) => Ok(super::sheet::area_value(self.form, a, n, r)),
                    None => Err(self.refuse(
                        ex,
                        "ТекущаяОбласть of an item that is no spreadsheet document field",
                    )),
                }
            }
            Member::Document => {
                drop(b);
                let b = shared(&self.bridge)?;
                let dom = field_dom(ex, &b, self.form, self.id)?;
                Ok(dom.document(t.dom))
            }
            Member::Prop(ItemProp::ChoiceList) => Ok(VmValue::Object(Rc::new(ChoiceList {
                bridge: self.bridge.clone(),
                form: self.form,
                types: t,
                id: self.id,
            }))),
            Member::Prop(ItemProp::Period) => {
                sync_table_periods(ex, &b);
                let cur = self.item()?.period.unwrap_or_else(TablePeriod::none);
                let existing = b
                    .borrow()
                    .items
                    .periods
                    .iter()
                    .find(|(f, id, _)| *f == self.form && *id == self.id)
                    .map(|(_, _, v)| v.clone());
                let inner = if let Some(ev) = existing
                    && read_period_value(ex, &ev)?.as_ref() == Some(&cur)
                {
                    ev
                } else {
                    let Some(val) = construct_std_period(ex, &cur)? else {
                        return Err(self.refuse(
                            ex,
                            &format!("Период with unknown variant {:?}", cur.variant),
                        ));
                    };
                    let mut bb = b.borrow_mut();
                    if let Some((_, _, old)) = bb
                        .items
                        .periods
                        .iter_mut()
                        .find(|(f, id, _)| *f == self.form && *id == self.id)
                    {
                        *old = val.clone();
                    } else {
                        bb.items.periods.push((self.form, self.id, val.clone()));
                    }
                    val
                };
                Ok(VmValue::Object(Rc::new(TablePeriodObject {
                    bridge: self.bridge.clone(),
                    form: self.form,
                    id: self.id,
                    inner,
                })))
            }
            Member::Prop(p) => Ok(match item.prop(p) {
                PropValue::Bool(v) => VmValue::Bool(v),
                PropValue::Text(s) => VmValue::String(Str::from(s.unwrap_or_default().as_str())),
                PropValue::Value(Some(Value::Structure(s))) => {
                    let plain = bsl_stdlib::new_structure(
                        s.props()
                            .iter()
                            .map(|(k, x)| (k.as_str(), to_vm(ex, x, t.server)))
                            .collect(),
                    );
                    bsl_stdlib::api::new_fixed_structure(ex, &plain)?
                }
                PropValue::Value(Some(v)) => row_value(ex, &v, t),
                PropValue::Value(None) | PropValue::List(_) | PropValue::Period(_) => {
                    VmValue::Undefined
                }
            }),
            Member::CurrentPage => {
                if item.kind.as_deref() != Some("Pages") {
                    return Err(self.refuse(
                        ex,
                        "ТекущаяСтраница of an item that is not a group of pages",
                    ));
                }
                let guard = b.borrow();
                let run = guard.frm(self.form);
                let page = run.current().page(self.id).map(str::to_string);
                let pages: Vec<&FormItem> = run
                    .items()
                    .iter()
                    .filter(|p| p.parent == Some(self.id) && p.kind.as_deref() == Some("Page"))
                    .collect();
                let found = match page {
                    Some(name) => pages.iter().find(|p| p.name == name),
                    None => pages.iter().find(|p| p.visible),
                };
                Ok(found.map_or(VmValue::Undefined, |p| {
                    item_value(&self.bridge, self.form, t, p.id)
                }))
            }
            Member::CurrentRow => {
                let (row, record) = {
                    let guard = b.borrow();
                    let c = guard.frm(self.form).current().table(self.id).cloned();
                    (
                        c.as_ref().and_then(|c| c.row.clone()),
                        c.and_then(|c| c.record),
                    )
                };
                if row.is_none()
                    && let Some(key) = record
                {
                    return Ok(VmValue::Object(Rc::new(super::values::RecordKeyValue {
                        ty: t.server,
                        key,
                    })));
                }
                Ok(row.map_or(VmValue::Undefined, |r| {
                    shown_row(ex, &self.bridge, self.form, &r, t)
                }))
            }
            Member::CurrentData => {
                let (row, coll, excluded) = {
                    let guard = b.borrow();
                    let run = guard.frm(self.form);
                    let cur = run.current();
                    let tc = cur.table(self.id);
                    let row = tc.and_then(|c| c.row.clone());
                    let excluded = row.as_ref().and_then(row_id).is_some_and(|id| {
                        tc.and_then(|c| c.filtered_rows.as_ref())
                            .is_some_and(|ids| !ids.contains(&id))
                    });
                    (row, self.collection(run, &item), excluded)
                };
                match (row, coll) {
                    (None, _) => Ok(VmValue::Undefined),
                    (Some(_), Some(_)) if excluded => Ok(VmValue::Undefined),
                    (Some(r), Some(c)) => {
                        let Some(id) = row_id(&r) else {
                            return Ok(VmValue::Undefined);
                        };
                        if !b.borrow().frm(self.form).coll_contains(c, id) {
                            return Ok(VmValue::Undefined);
                        }
                        Ok(collections::row_value(&self.bridge, self.form, t, c, id))
                    }
                    (Some(r), None) => Ok(VmValue::Object(Rc::new(ListRow {
                        bridge: self.bridge.clone(),
                        form: self.form,
                        types: t,
                        table: self.id,
                        name: item.name.clone(),
                        key: r,
                    }))),
                }
            }
            Member::Selected => Ok(VmValue::Object(Rc::new(Selected {
                bridge: self.bridge.clone(),
                form: self.form,
                types: t,
                table: self.id,
            }))),
            Member::CurrentItem => {
                let column = b
                    .borrow()
                    .frm(self.form)
                    .current()
                    .table(self.id)
                    .and_then(|c| c.column.clone());
                let found =
                    column.and_then(|c| b.borrow().frm(self.form).find_item(&c).map(|i| i.id));
                Ok(found.map_or(VmValue::Undefined, |id| {
                    item_value(&self.bridge, self.form, t, id)
                }))
            }
            Member::ExtendedTooltip => {
                let tip = b
                    .borrow()
                    .frm(self.form)
                    .items()
                    .iter()
                    .find(|c| {
                        c.parent == Some(self.id)
                            && matches!(c.tag.as_str(), "extTooltip" | "extTooltipRef")
                    })
                    .map(|c| c.id);
                match tip {
                    Some(id) => Ok(item_value(&self.bridge, self.form, t, id)),
                    None => Err(self.refuse(ex, "РасширеннаяПодсказка: the item has none here")),
                }
            }
            Member::StatePresentation => Ok(VmValue::Object(Rc::new(StatePresentation {
                bridge: self.bridge.clone(),
                form: self.form,
                id: self.id,
                ty: t.items.state,
            }))),
            Member::Parent => Ok(match item.parent {
                Some(p) if b.borrow().frm(self.form).item(p).is_some() => {
                    item_value(&self.bridge, self.form, t, p)
                }
                _ => VmValue::Undefined,
            }),
            Member::Children => Ok(VmValue::Object(Rc::new(Children {
                bridge: self.bridge.clone(),
                form: self.form,
                types: t,
                parent: self.id,
            }))),
            Member::Representation if item.tag == "table" => {
                let name = item.representation.as_deref().unwrap_or("HierarchicalList");
                bsl_stdlib::api::system_enum_value("TableRepresentation", name)
                    .ok_or_else(|| self.refuse(ex, &format!("Отображение: unknown value {name}")))
            }
            Member::Representation | Member::Local => {
                let name = member_name(i);
                let v = b
                    .borrow()
                    .items
                    .local
                    .iter()
                    .rev()
                    .find(|(f, id, n, _)| *f == self.form && *id == self.id && n == name)
                    .map(|(_, _, _, v)| v.clone());
                match v {
                    Some(Local::Server(v)) => Ok(row_value(ex, &v, t)),
                    Some(Local::Client(v)) => Ok(v),
                    None if name == "Редактирование" && item.sheet_edit.is_some() => {
                        Ok(VmValue::Bool(item.sheet_edit.unwrap_or_default()))
                    }
                    None if name == "Шрифт" && item.font.is_some() => {
                        let attrs: Vec<(&str, &str)> = item
                            .font
                            .iter()
                            .flatten()
                            .map(|(k, v)| (k.as_str(), v.as_str()))
                            .collect();
                        match bsl_stdlib::api::ui_font_from_wire(&attrs) {
                            Some(v) => Ok(v),
                            None => Err(self.refuse(ex, "Шрифт (a font the server gave that this client does not read)")),
                        }
                    }
                    None => Err(self.refuse(
                        ex,
                        &format!("{name} (the value the server gave is not read; set by the code it stays on the client)"),
                    )),
                }
            }
            _ => Err(HostError::text("Нет свойства", "No property").into()),
        }
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        let Some((i, x)) = Self::member(m) else {
            return Err(HostError::text("Нет свойства", "No property").into());
        };
        let b = shared(&self.bridge)?;
        let item = self.item()?;
        let set = |b: &Shared, p: ItemProp, pv: PropValue| -> CallResult<()> {
            b.borrow_mut()
                .frm_mut(self.form)
                .set_item(self.id, p, pv)
                .map(|_| ())
                .map_err(|e| HostError::text(&e, &e).into())
        };
        match x {
            Member::CurrentArea => {
                let field = item
                    .data_path
                    .as_deref()
                    .and_then(|p| b.borrow().frm(self.form).sheet_attribute(p));
                match (field, super::sheet::area_of(&v)) {
                    (Some(a), Some((form, attr, rect))) if form == self.form && attr == a => {
                        b.borrow_mut()
                            .frm_mut(self.form)
                            .set_current_area(self.id, rect);
                        Ok(())
                    }
                    _ => Err(self.refuse(
                        ex,
                        "ТекущаяОбласть: not a named area of the document of this field",
                    )),
                }
            }
            Member::Prop(
                p @ (ItemProp::Visible | ItemProp::Enabled | ItemProp::ReadOnly | ItemProp::Check),
            ) => {
                let flag = bool_of(ex, &v, p.name_ru())?;
                set(&b, p, PropValue::Bool(flag))
            }
            Member::Prop(ItemProp::Title) => {
                let text = match &v {
                    VmValue::String(s) => s.to_string_lossy(),
                    VmValue::Undefined => String::new(),
                    other => match from_vm(ex, other) {
                        Ok(Value::Number(n)) => n.to_string(),
                        _ => {
                            return Err(
                                self.refuse(ex, "Заголовок of this type (a formatted string)")
                            );
                        }
                    },
                };
                set(&b, ItemProp::Title, PropValue::Text(Some(text)))
            }
            Member::Prop(ItemProp::RowFilter) => {
                let value = match kept(ex, &v, "ОтборСтрок")? {
                    Value::Undefined => None,
                    Value::Structure(s) if s.is_fixed() => {
                        let mut fixed = onec_client::Structure::new_fixed();
                        for (k, x) in s.props() {
                            fixed
                                .insert(k, x.clone())
                                .map_err(|e| HostError::text(&e.to_string(), &e.to_string()))?;
                        }
                        Some(Value::Structure(fixed))
                    }
                    _ => {
                        return Err(HostError::text(
                            "Неверный тип значения (ОтборСтрок): ожидается ФиксированнаяСтруктура",
                            "Wrong type (ОтборСтрок): a fixed structure is expected",
                        )
                        .into());
                    }
                };
                if item.tag == "table" {
                    let coll = {
                        let guard = b.borrow();
                        self.collection(guard.frm(self.form), &item)
                    };
                    if let Some(c) = coll {
                        apply_collection_row_filter(&b, self.form, self.id, c, value.as_ref())?;
                    }
                }
                set(&b, ItemProp::RowFilter, PropValue::Value(value))
            }
            Member::Prop(ItemProp::Period) => {
                sync_table_periods(ex, &b);
                let Some(new_tp) = read_period_value(ex, &v)? else {
                    return Err(self.refuse(
                        ex,
                        "Период set to a value that is not a СтандартныйПериод (not observed)",
                    ));
                };
                let old_tp = self.item()?.period.unwrap_or_else(TablePeriod::none);
                if new_tp == old_tp {
                    return Ok(());
                }
                let inner = unwrap_period(&v);
                {
                    let mut bb = b.borrow_mut();
                    if let Some((_, _, old)) = bb
                        .items
                        .periods
                        .iter_mut()
                        .find(|(f, id, _)| *f == self.form && *id == self.id)
                    {
                        *old = inner;
                    } else {
                        bb.items.periods.push((self.form, self.id, inner));
                    }
                }
                set(&b, ItemProp::Period, PropValue::Period(Some(new_tp)))
            }
            Member::Prop(ItemProp::ChoiceList) => {
                let Some(items) = bsl_stdlib::value_list_items(&v) else {
                    return Err(
                        self.refuse(ex, "СписокВыбора set to a value that is not a value list")
                    );
                };
                let mut list = ValueList::default();
                for (x, pres, check) in items {
                    let x = kept(ex, &x, "СписокВыбора")?;
                    let mut li = ListItem::new(x);
                    li.presentation = pres;
                    li.check = check;
                    list.push(li)
                        .map_err(|e| HostError::text(&e.to_string(), &e.to_string()))?;
                }
                set(&b, ItemProp::ChoiceList, PropValue::List(list))
            }
            Member::CurrentPage => {
                let Some(page) = item_of(&v) else {
                    return Err(HostError::text(
                        "Неверный тип значения: ожидается страница",
                        "Wrong type: a page is expected",
                    )
                    .into());
                };
                let name = b.borrow().frm(self.form).item(page).map(|p| p.name.clone());
                let Some(name) = name else {
                    return Err(HostError::text("Элемент удален", "The item is deleted").into());
                };
                let moved = moved_current(b.borrow().frm(self.form), self.id, page);
                let mut bb = b.borrow_mut();
                let run = bb.frm_mut(self.form);
                run.current_mut().set_page(self.id, name);
                if let Some(id) = moved {
                    run.current_mut().item = Some(id);
                }
                Ok(())
            }
            Member::CurrentParent => {
                let root = match kept(ex, &v, "ТекущийРодитель")? {
                    Value::Undefined => true,
                    Value::Ref(r) => r.is_empty(),
                    _ => false,
                };
                if !root {
                    return Err(refuse(ex, "ТекущийРодитель: a parent other than the root"));
                }
                let r = {
                    let mut bb = b.borrow_mut();
                    match bb.form_parts(self.form) {
                        Some((session, run, _)) => session.form_list_root(run, self.id),
                        None => {
                            return Err(CallError::Exc(stop(
                                ex,
                                "the form of the item is closed",
                                false,
                            )));
                        }
                    }
                };
                r.map_err(|e| {
                    CallError::Exc(stop(
                        ex,
                        &format!("ТекущийРодитель: the rows of the root of the list were not read (dlist): {e}"),
                        false,
                    ))
                })
            }
            Member::CurrentRow => {
                let row = match kept(ex, &v, "ТекущаяСтрока")? {
                    Value::Undefined => None,
                    r => Some(r),
                };
                let collection = self.collection(b.borrow().frm(self.form), &item).is_some();
                let first = first_column(b.borrow().frm(self.form), self.id);
                let (row_moved, field_set) = {
                    let mut bb = b.borrow_mut();
                    let t = bb.frm_mut(self.form).current_mut().table_mut(self.id);
                    if collection && (row.is_none() || row == t.row) {
                        return Ok(());
                    }
                    t.selected = row.iter().cloned().collect();
                    t.row = row;
                    let field_set = t.column.is_none() && first.is_some();
                    if t.column.is_none() {
                        t.column = first;
                    }
                    (collection, collection && field_set)
                };
                if row_moved {
                    self.activation(ex, &item, "OnActivateRow")?;
                }
                if field_set {
                    self.activation(ex, &item, "OnActivateField")?;
                }
                Ok(())
            }
            Member::CurrentItem => {
                let Some(col) = item_of(&v) else {
                    return Err(HostError::text(
                        "Неверный тип значения: ожидается элемент формы",
                        "Wrong type: an item of the form is expected",
                    )
                    .into());
                };
                let collection = self.collection(b.borrow().frm(self.form), &item).is_some();
                let name = b.borrow().frm(self.form).item(col).map(|c| c.name.clone());
                let changed = {
                    let mut bb = b.borrow_mut();
                    let t = bb.frm_mut(self.form).current_mut().table_mut(self.id);
                    let changed = t.column != name;
                    t.column = name;
                    changed
                };
                if collection && changed {
                    self.activation(ex, &item, "OnActivateField")?;
                }
                Ok(())
            }
            Member::Representation if item.tag == "table" => {
                let Some(("TableRepresentation", name)) = bsl_stdlib::api::system_enum_names(&v)
                else {
                    return Err(HostError::text(
                        "Неверный тип значения (Отображение): ожидается ОтображениеТаблицы",
                        "Wrong type (Отображение): TableRepresentation is expected",
                    )
                    .into());
                };
                if !matches!(name, "List" | "HierarchicalList" | "Tree") {
                    return Err(self.refuse(
                        ex,
                        &format!("Отображение: unsupported TableRepresentation.{name}"),
                    ));
                }
                let current = item.representation.as_deref().unwrap_or("HierarchicalList");
                if current == name {
                    return Ok(());
                }
                set(
                    &b,
                    ItemProp::Representation,
                    PropValue::Text(Some(name.to_owned())),
                )
            }
            Member::Representation | Member::Local => {
                let unread = matches!(&v, VmValue::Object(o)
                    if o.as_any().downcast_ref::<super::values::ServerValue>().is_some_and(|s| s.value.is_none()));
                let (local, value) = if unread {
                    (Local::Client(v.clone()), None)
                } else {
                    let value = kept(ex, &v, member_name(i))?;
                    (Local::Server(value.clone()), Some(value))
                };
                let mut bb = b.borrow_mut();
                bb.items
                    .local
                    .push((self.form, self.id, member_name(i).to_string(), local));
                bb.frm_mut(self.form)
                    .view_mut()
                    .items
                    .push(ItemEvent::Changed {
                        item: item.name.clone(),
                        property: member_name(i).to_string(),
                        before: PropValue::Value(None),
                        after: PropValue::Value(value),
                        by_server: false,
                        sent: false,
                    });
                Ok(())
            }
            _ => Err(HostError::text(
                "Поле объекта недоступно для записи",
                "The field is read only",
            )
            .into()),
        }
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some((i, x)) = Self::member(m) else {
            return Err(HostError::text("Метод не найден", "No method").into());
        };
        let b = shared(&self.bridge)?;
        let item = self.item()?;
        let t = self.types;
        match x {
            Member::RowData => {
                let key = arg_value(ex, args.first().unwrap_or(&Arg::Omitted))?;
                let key = kept(ex, &key, "ДанныеСтроки")?;
                let coll = self.collection(b.borrow().frm(self.form), &item);
                let Some(c) = coll else {
                    let (listed, found) = {
                        let guard = b.borrow();
                        let run = guard.frm(self.form);
                        (
                            run.list_rows(self.id).is_some(),
                            run.list_row(self.id, &key).is_some(),
                        )
                    };
                    if !listed {
                        return Err(
                            self.refuse(ex, "ДанныеСтроки of a table that shows no collection")
                        );
                    }
                    if !found {
                        return Err(self.refuse(
                            ex,
                            "ДанныеСтроки of a row of a dynamic list out of the portion the form opened with",
                        ));
                    }
                    return Ok(VmValue::Object(Rc::new(ListRow {
                        bridge: self.bridge.clone(),
                        form: self.form,
                        types: t,
                        table: self.id,
                        name: item.name.clone(),
                        key,
                    })));
                };
                let found =
                    row_id(&key).filter(|id| b.borrow().frm(self.form).coll_contains(c, *id));
                Ok(found.map_or(VmValue::Undefined, |id| {
                    collections::row_value(&self.bridge, self.form, t, c, id)
                }))
            }
            Member::Expand | Member::Collapse => {
                let key = arg_value(ex, args.first().unwrap_or(&Arg::Omitted))?;
                let key = kept(ex, &key, member_name(i))?;
                let all = match args.get(1) {
                    Some(a) => {
                        let v = arg_value(ex, a)?;
                        matches!(v, VmValue::Bool(true))
                    }
                    None => false,
                };
                let mut ids = vec![key.clone()];
                let coll = self.collection(b.borrow().frm(self.form), &item);
                if all && let (Some(c), Some(id)) = (coll, row_id(&key)) {
                    let guard = b.borrow();
                    let run = guard.frm(self.form);
                    let mut todo = vec![id];
                    while let Some(n) = todo.pop() {
                        let kids = run.coll_rows(c, Some(n)).unwrap_or_default();
                        ids.extend(
                            kids.iter()
                                .map(|k| Value::Number(onec_client::Decimal::from_i64(*k))),
                        );
                        todo.extend(kids);
                    }
                }
                let mut bb = b.borrow_mut();
                let tc = bb.frm_mut(self.form).current_mut().table_mut(self.id);
                if x == Member::Expand {
                    for k in ids {
                        if !tc.expanded.contains(&k) {
                            tc.expanded.push(k);
                        }
                    }
                } else {
                    tc.expanded.retain(|e| *e != key);
                }
                Ok(VmValue::Undefined)
            }
            Member::Popup => {
                let collapse = member_name(i) == "Скрыть";
                if item.behavior.as_deref() == Some("Collapsible") && item.collapsed != collapse {
                    b.borrow_mut()
                        .frm_mut(self.form)
                        .set_item(self.id, ItemProp::Collapsed, PropValue::Bool(collapse))
                        .map_err(|e| HostError::text(&e, &e))?;
                }
                Ok(VmValue::Undefined)
            }
            Member::Hidden => match item.behavior.as_deref() {
                Some("PopUp") => Err(self.refuse(ex, "Скрыта of a popup group")),
                _ => Ok(VmValue::Bool(item.folds())),
            },
            Member::SelectionBounds => {
                if item.kind.as_deref() != Some("FormattedDocumentField") {
                    return Err(self.refuse(
                        ex,
                        "ПолучитьГраницыВыделения of an item that is no formatted document field",
                    ));
                }
                let bookmark = super::values::server_value(
                    t.server,
                    None,
                    "ЗакладкаФорматированногоДокумента",
                );
                for a in args.iter().take(2) {
                    if let Arg::Place(p) = a {
                        p.clone().set(ex, bookmark.clone())?;
                    }
                }
                Ok(VmValue::Undefined)
            }
            Member::SelectedAreas => {
                if item.kind.as_deref() != Some("SpreadsheetDocumentField") {
                    return Err(self.refuse(
                        ex,
                        "ПолучитьВыделенныеОбласти of an item that is no spreadsheet document field",
                    ));
                }
                let (opening, area) = {
                    let run = b.borrow();
                    let run = run.frm(self.form);
                    let attr = item
                        .data_path
                        .as_deref()
                        .and_then(|p| run.sheet_attribute(p));
                    (
                        run.view().opening,
                        attr.map(|a| (a, run.current_area(self.id))),
                    )
                };
                if opening {
                    return Ok(bsl_stdlib::new_array(Vec::new()));
                }
                let area = match area {
                    Some((_, Some(_))) => {
                        return Err(self.refuse(
                            ex,
                            "ПолучитьВыделенныеОбласти after the code set ТекущаяОбласть",
                        ));
                    }
                    Some((a, None)) => Some((a, [0, 0, 0, 0])),
                    None => None,
                };
                let Some((attr, rect)) = area else {
                    return Err(self.refuse(
                        ex,
                        "ПолучитьВыделенныеОбласти of a field whose document is not known",
                    ));
                };
                Ok(bsl_stdlib::new_array(vec![super::sheet::selected_area(
                    self.form, attr, rect,
                )]))
            }
            Member::Refresh => {
                sync_table_periods(ex, &b);
                super::listvalue::sync_list_filters(ex, &b);
                let refreshed = {
                    let mut bb = b.borrow_mut();
                    let shown_or_opening = bb.frm(self.form).view().opening
                        || bb.frm(self.form).view().layout.is_some();
                    if shown_or_opening && bb.frm(self.form).has_dynamic_list(self.id) {
                        match bb.form_parts(self.form) {
                            Some((session, run, _)) => {
                                Some(session.form_list_refresh_table(run, self.id))
                            }
                            None => {
                                return Err(CallError::Exc(stop(
                                    ex,
                                    "the form of the item is closed",
                                    false,
                                )));
                            }
                        }
                    } else {
                        None
                    }
                };
                match refreshed {
                    Some(Ok(true)) => Ok(VmValue::Undefined),
                    Some(Err(e)) => Err(CallError::Exc(stop(
                        ex,
                        &format!("Элементы.{}.Обновить(): {e}", item.name),
                        false,
                    ))),
                    _ => {
                        b.borrow_mut().frm_mut(self.form).view_mut().items.push(
                            ItemEvent::Changed {
                                item: item.name.clone(),
                                property: "Обновить()".to_string(),
                                before: PropValue::Value(None),
                                after: PropValue::Value(None),
                                by_server: false,
                                sent: false,
                            },
                        );
                        Ok(VmValue::Undefined)
                    }
                }
            }
            _ => Err(self.refuse(ex, &format!("{}()", member_name(i)))),
        }
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(self.item()?.name.as_str())))
    }
    fn equals(&self, other: &dyn HostObject) -> Option<bool> {
        let o = other.as_any().downcast_ref::<ItemObject>()?;
        Some(o.id == self.id)
    }
}

pub(super) fn row_id(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_str().parse().ok(),
        _ => None,
    }
}

fn first_column(run: &FormRun, table: i64) -> Option<String> {
    let columns = || {
        run.items()
            .iter()
            .filter(move |i| i.parent == Some(table) && i.tag == "field")
    };
    columns()
        .find(|i| i.default_item)
        .or_else(|| columns().next())
        .map(|i| i.name.clone())
}

struct ChoiceList {
    bridge: WeakShared,
    form: usize,
    types: Types,
    id: i64,
}

const LIST_METHODS: &[(&str, &str, bool, u16, u16)] = &[
    ("количество", "count", true, 0, 0),
    ("добавить", "add", true, 1, 4),
    ("очистить", "clear", false, 0, 0),
    ("выгрузитьзначения", "unloadvalues", true, 0, 0),
    ("найтипозначению", "findbyvalue", true, 1, 1),
    ("удалить", "delete", false, 1, 1),
];

impl ChoiceList {
    fn list(&self) -> CallResult<ValueList> {
        let b = shared(&self.bridge)?;
        let l = b
            .borrow()
            .frm(self.form)
            .item(self.id)
            .map(|i| i.choice.clone());
        l.ok_or_else(|| HostError::text("Элемент удален", "The item is deleted").into())
    }

    fn put(&self, l: ValueList) -> CallResult<()> {
        let b = shared(&self.bridge)?;
        let r = b.borrow_mut().frm_mut(self.form).set_item(
            self.id,
            ItemProp::ChoiceList,
            PropValue::List(l),
        );
        r.map(|_| ()).map_err(|e| HostError::text(&e, &e).into())
    }
}

pub(super) fn clear_choice_list(o: &dyn HostObject) -> CallResult<()> {
    if let Some(cl) = o.as_any().downcast_ref::<ChoiceList>() {
        let l = cl.list()?;
        if !l.items().is_empty() {
            cl.put(ValueList::default())?;
        }
    }
    Ok(())
}

impl HostObject for ChoiceList {
    fn type_id(&self) -> TypeId {
        self.types.items.list
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let n = fold_name(name);
        match LIST_METHODS
            .iter()
            .position(|(ru, en, ..)| *ru == &*n || *en == &*n)
        {
            Some(i) => Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!("СписокВыбора.{name}: not supported on this client (not implemented)"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (_, _, f, min, max) = LIST_METHODS.get(m.0 as usize)?;
        Some(MemberKind::Method {
            is_function: *f,
            min_args: *min,
            max_args: Some(*max),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let mut vals = Vec::new();
        for a in args.iter() {
            vals.push(arg_value(ex, a)?);
        }
        let list = self.list()?;
        let count = |l: &ValueList| {
            VmValue::Number(bsl_prim::Number::from_i64(
                i64::try_from(l.items().len()).unwrap_or(i64::MAX),
            ))
        };
        match LIST_METHODS.get(m.0 as usize).map(|x| x.0) {
            Some("количество") => Ok(count(&list)),
            Some("добавить") => {
                let v = kept(
                    ex,
                    vals.first().unwrap_or(&VmValue::Undefined),
                    "СписокВыбора.Добавить",
                )?;
                let mut li = ListItem::new(v);
                if let Some(VmValue::String(p)) = vals.get(1) {
                    li.presentation = p.to_string_lossy();
                }
                if let Some(VmValue::Bool(c)) = vals.get(2) {
                    li.check = *c;
                }
                if vals
                    .get(3)
                    .is_some_and(|p| !matches!(p, VmValue::Undefined))
                {
                    return Err(refuse(ex, "СписокВыбора.Добавить with a picture"));
                }
                let mut l = list;
                l.push(li)
                    .map_err(|e| HostError::text(&e.to_string(), &e.to_string()))?;
                self.put(l)?;
                Ok(VmValue::Undefined)
            }
            Some("очистить") => {
                let mut empty = ValueList::default();
                empty.value_type = list.value_type.clone();
                self.put(empty)?;
                Ok(VmValue::Undefined)
            }
            Some("выгрузитьзначения") => Ok(bsl_stdlib::new_array(
                list.items()
                    .iter()
                    .map(|i| to_vm(ex, &i.value, self.types.server))
                    .collect(),
            )),
            Some("найтипозначению") => {
                let v = kept(
                    ex,
                    vals.first().unwrap_or(&VmValue::Undefined),
                    "НайтиПоЗначению",
                )?;
                if list.items().iter().any(|i| i.value == v) {
                    return Err(refuse(
                        ex,
                        "СписокВыбора.НайтиПоЗначению of a value in the list (its item)",
                    ));
                }
                Ok(VmValue::Undefined)
            }
            _ => Err(refuse(ex, "СписокВыбора.Удалить")),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        None
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("СписокЗначений")))
    }
}

struct Selected {
    bridge: WeakShared,
    form: usize,
    types: Types,
    table: i64,
}

const SEL_METHODS: &[(&str, &str, bool, u16, u16)] = &[
    ("количество", "count", true, 0, 0),
    ("добавить", "add", false, 1, 1),
    ("удалить", "delete", false, 1, 1),
    ("очистить", "clear", false, 0, 0),
    ("найти", "find", true, 1, 1),
    ("получить", "get", true, 1, 1),
];

impl Selected {
    fn rows(&self) -> CallResult<Vec<Value>> {
        let b = shared(&self.bridge)?;
        let r = b
            .borrow()
            .frm(self.form)
            .current()
            .table(self.table)
            .map(|t| t.selected.clone())
            .unwrap_or_default();
        Ok(r)
    }

    fn put(&self, rows: Vec<Value>) -> CallResult<()> {
        let b = shared(&self.bridge)?;
        b.borrow_mut()
            .frm_mut(self.form)
            .current_mut()
            .table_mut(self.table)
            .selected = rows;
        Ok(())
    }
}

impl HostObject for Selected {
    fn type_id(&self) -> TypeId {
        self.types.items.rows
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let n = fold_name(name);
        match SEL_METHODS
            .iter()
            .position(|(ru, en, ..)| *ru == &*n || *en == &*n)
        {
            Some(i) => Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!("ВыделенныеСтроки.{name}: not supported on this client (not implemented)"),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let (_, _, f, min, max) = SEL_METHODS.get(m.0 as usize)?;
        Some(MemberKind::Method {
            is_function: *f,
            min_args: *min,
            max_args: Some(*max),
        })
    }
    fn get(&self, _ex: &mut Execution, _m: MemberId) -> CallResult<VmValue> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text("Нет свойства", "No property").into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let arg = match args.first() {
            Some(a) => {
                let v = arg_value(ex, a)?;
                Some(kept(ex, &v, "ВыделенныеСтроки")?)
            }
            None => None,
        };
        let mut rows = self.rows()?;
        let num = |n: usize| {
            VmValue::Number(bsl_prim::Number::from_i64(
                i64::try_from(n).unwrap_or(i64::MAX),
            ))
        };
        match SEL_METHODS.get(m.0 as usize).map(|x| x.0) {
            Some("количество") => Ok(num(rows.len())),
            Some("добавить") => {
                if let Some(v) = arg
                    && !rows.contains(&v)
                {
                    rows.push(v);
                    self.put(rows)?;
                }
                Ok(VmValue::Undefined)
            }
            Some("удалить") => {
                if let Some(v) = arg {
                    rows.retain(|r| *r != v);
                    self.put(rows)?;
                }
                Ok(VmValue::Undefined)
            }
            Some("очистить") => {
                self.put(Vec::new())?;
                Ok(VmValue::Undefined)
            }
            Some("найти") => Ok(arg
                .and_then(|v| rows.iter().position(|r| *r == v))
                .map_or(VmValue::Undefined, num)),
            Some("получить") => {
                let i = arg
                    .as_ref()
                    .and_then(row_id)
                    .and_then(|i| usize::try_from(i).ok());
                i.and_then(|i| rows.get(i))
                    .map(|v| row_value(ex, v, self.types))
                    .ok_or_else(|| {
                        HostError::text(
                            "Индекс находится за границами диапазона",
                            "Index out of range",
                        )
                        .into()
                    })
            }
            _ => Err(HostError::text("Метод не найден", "No method").into()),
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        let i = match key {
            VmValue::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
            _ => None,
        };
        let rows = self.rows()?;
        match i.and_then(|i| rows.get(i)) {
            Some(v) => Ok(shown_row(ex, &self.bridge, self.form, v, self.types)),
            None => Err(CallError::Exc(ex.error(HostError::text(
                "Индекс находится за границами диапазона",
                "Index out of range",
            )))),
        }
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        self.rows().ok().map(|r| r.len())
    }
    fn iter_get(&self, ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        let rows = self.rows()?;
        rows.get(i)
            .map(|v| shown_row(ex, &self.bridge, self.form, v, self.types))
            .ok_or_else(|| HostError::text("Нет строки", "No row").into())
    }
    fn presentation(&self, _ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from("Массив")))
    }
}

struct StatePresentation {
    bridge: WeakShared,
    form: usize,
    id: i64,
    ty: TypeId,
}

impl StatePresentation {
    fn props() -> Vec<(String, String)> {
        let c = platform_catalog::catalog();
        c.find_type("ОтображениеСостояния")
            .map(|t| {
                c.type_info(t)
                    .properties
                    .iter()
                    .map(|p| (p.name_ru.to_string(), p.name_en.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn key(m: MemberId) -> Option<String> {
        Self::props()
            .get(m.0 as usize)
            .map(|(ru, _)| format!("ОтображениеСостояния.{ru}"))
    }
}

impl HostObject for StatePresentation {
    fn type_id(&self) -> TypeId {
        self.ty
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        let n = fold_name(name);
        Self::props()
            .iter()
            .position(|(ru, en)| fold_name(ru) == n || fold_name(en) == n)
            .and_then(|i| u32::try_from(i).ok())
            .map(MemberId)
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: true,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let b = shared(&self.bridge)?;
        let key = Self::key(m).unwrap_or_default();
        let v = b
            .borrow()
            .items
            .local
            .iter()
            .rev()
            .find(|(f, id, n, _)| *f == self.form && *id == self.id && *n == key)
            .map(|(_, _, _, v)| v.clone());
        match v {
            Some(Local::Client(v)) => Ok(v),
            _ => Err(refuse(
                ex,
                &format!(
                    "{key} (the value the server gave is not read; set by the code it stays on the client)"
                ),
            )),
        }
    }
    fn set(&self, _ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        let b = shared(&self.bridge)?;
        let key = Self::key(m).unwrap_or_default();
        b.borrow_mut()
            .items
            .local
            .push((self.form, self.id, key, Local::Client(v)));
        Ok(())
    }
    fn call(&self, ex: &mut Execution, _m: MemberId, _args: &mut [Arg]) -> CallResult<VmValue> {
        Err(refuse(ex, "ОтображениеСостояния (a method)"))
    }
}

struct Children {
    bridge: WeakShared,
    form: usize,
    types: Types,
    parent: i64,
}

impl Children {
    fn ids(&self) -> CallResult<Vec<i64>> {
        let b = shared(&self.bridge)?;
        let ids = b
            .borrow()
            .frm(self.form)
            .items()
            .iter()
            .filter(|i| i.parent == Some(self.parent) && !i.predefined)
            .map(|i| i.id)
            .collect();
        Ok(ids)
    }
}

impl HostObject for Children {
    fn type_id(&self) -> TypeId {
        self.types.items.all
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        match &*fold_name(name) {
            "найти" | "find" => return Ok(Some(ITEMS_FIND)),
            "количество" | "count" => return Ok(Some(ITEMS_COUNT)),
            _ => {}
        }
        let ids = self
            .ids()
            .map_err(|_| stop(ex, "the client session is closed", false))?;
        let b = self
            .bridge
            .upgrade()
            .ok_or_else(|| stop(ex, "the client session is closed", false))?;
        let at = ids.iter().position(|id| {
            b.borrow()
                .frm(self.form)
                .item(*id)
                .is_some_and(|i| fold_name(&i.name) == fold_name(name))
        });
        match at.and_then(|i| u32::try_from(i).ok()) {
            Some(i) => Ok(Some(MemberId(i))),
            None => Err(stop(
                ex,
                &format!(
                    "ПодчиненныеЭлементы.{name}: not supported on this client (not implemented)"
                ),
                false,
            )),
        }
    }
    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        Some(match m {
            ITEMS_FIND => MemberKind::Method {
                is_function: true,
                min_args: 1,
                max_args: Some(1),
            },
            ITEMS_COUNT => MemberKind::Method {
                is_function: true,
                min_args: 0,
                max_args: Some(0),
            },
            _ => MemberKind::Property {
                readable: true,
                writable: false,
            },
        })
    }
    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        let id = self
            .ids()?
            .get(m.0 as usize)
            .copied()
            .ok_or_else(|| HostError::text("Нет элемента", "No item"))?;
        Ok(item_value(&self.bridge, self.form, self.types, id))
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text(
            "Поле объекта недоступно для записи",
            "The field is read only",
        )
        .into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let ids = self.ids()?;
        match m {
            ITEMS_COUNT => Ok(VmValue::Number(bsl_prim::Number::from_i64(
                i64::try_from(ids.len()).unwrap_or(i64::MAX),
            ))),
            _ => {
                let key = arg_value(ex, args.first().unwrap_or(&Arg::Omitted))?;
                let b = shared(&self.bridge)?;
                let found = item_by_key(ex, b.borrow().frm(self.form), &ids, &key)?;
                Ok(found.map_or(VmValue::Undefined, |id| {
                    item_value(&self.bridge, self.form, self.types, id)
                }))
            }
        }
    }
    fn index_get(&self, ex: &mut Execution, key: &VmValue) -> CallResult<VmValue> {
        let ids = self.ids()?;
        let b = shared(&self.bridge)?;
        let found = item_by_key(ex, b.borrow().frm(self.form), &ids, key)?;
        found
            .map(|id| item_value(&self.bridge, self.form, self.types, id))
            .ok_or_else(|| HostError::text("Элемент не найден", "No such item").into())
    }
    fn iter_len(&self, _ex: &mut Execution) -> Option<usize> {
        self.ids().ok().map(|i| i.len())
    }
    fn iter_get(&self, _ex: &mut Execution, i: usize) -> CallResult<VmValue> {
        let id = self
            .ids()?
            .get(i)
            .copied()
            .ok_or_else(|| HostError::text("Нет элемента", "No item"))?;
        Ok(item_value(&self.bridge, self.form, self.types, id))
    }
}

struct ListRow {
    bridge: WeakShared,
    form: usize,
    types: Types,
    table: i64,
    name: String,
    key: Value,
}

impl ListRow {
    fn fields(&self) -> Vec<(String, String, Option<Value>)> {
        self.bridge
            .upgrade()
            .and_then(|b| b.borrow().frm(self.form).list_row(self.table, &self.key))
            .unwrap_or_default()
    }

    fn is_hidden(&self, name: &str) -> bool {
        self.bridge.upgrade().is_some_and(|b| {
            b.borrow()
                .frm(self.form)
                .list_field_is_hidden(self.table, name)
        })
    }

    fn not_read(&self, ex: &mut Execution, name: &str) -> Exception {
        stop(
            ex,
            &format!(
                "Элементы.{}.ТекущиеДанные.{name}: the row of the dynamic list is not in the portion the form opened with (not read on this client)",
                self.name
            ),
            false,
        )
    }
}

const LIST_KEY: MemberId = MemberId(u32::MAX - 1);

impl HostObject for ListRow {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.types.coll.structure)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, Exception> {
        let n = fold_name(name);
        let fields = self.fields();
        if let Some(i) = fields
            .iter()
            .position(|(ru, en, _)| fold_name(ru) == n || fold_name(en) == n)
        {
            let hidden = !matches!(&*n, "ссылка" | "ref") && self.is_hidden(name);
            return Ok((!hidden).then(|| collections::own(i)));
        }
        if matches!(&*n, "ссылка" | "ref") {
            return Ok(Some(LIST_KEY));
        }
        if fields.is_empty() {
            return Err(self.not_read(ex, name));
        }
        Ok(None)
    }
    fn member_kind(&self, _m: MemberId) -> Option<MemberKind> {
        Some(MemberKind::Property {
            readable: true,
            writable: false,
        })
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        if m == LIST_KEY {
            return Ok(shown_row(
                ex,
                &self.bridge,
                self.form,
                &self.key,
                self.types,
            ));
        }
        let fields = self.fields();
        let at = collections::own_index(m).or_else(|| {
            let name = fold_name(collections::platform_member(self.types.coll.structure, m)?);
            fields.iter().position(|(ru, _, _)| fold_name(ru) == name)
        });
        match at.and_then(|i| fields.into_iter().nth(i)) {
            Some((_, _, Some(v))) => Ok(row_value(ex, &v, self.types)),
            Some((ru, _, None)) => Err(CallError::Exc(stop(
                ex,
                &format!(
                    "Элементы.{}.ТекущиеДанные.{ru}: a value of this type is not read by this client",
                    self.name
                ),
                false,
            ))),
            None => Err(collections::no_field(ex, self.types.coll.structure, m)),
        }
    }
    fn set(&self, _ex: &mut Execution, _m: MemberId, _v: VmValue) -> CallResult<()> {
        Err(HostError::text(
            "Поле объекта недоступно для записи",
            "The field is read only",
        )
        .into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        if !collections::is_member(self.types.coll.structure, m, "свойство") {
            return Err(refuse(ex, "a method of a row of a dynamic list"));
        }
        let key = collections::property_key(ex, args)?;
        let fields = self.fields();
        if fields.is_empty() {
            return Err(CallError::Exc(self.not_read(ex, "Свойство")));
        }
        let at = key.map(|k| fold_name(&k).to_string()).and_then(|k| {
            let reference = k == "ссылка";
            fields
                .iter()
                .position(|(ru, _, _)| *fold_name(ru) == *k && (reference || !self.is_hidden(ru)))
                .map(collections::own)
                .or(reference.then_some(LIST_KEY))
        });
        let found = match at {
            Some(at) => Some(self.get(ex, at)?),
            None => None,
        };
        collections::property_answer(ex, args, found)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Selection {
    pub table: String,
    pub current: bool,
    pub rows: Vec<SelectedRow>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SelectedRow {
    Number(Vec<usize>),
    Ref(onec_client::Ref),
}

impl Selection {
    pub fn parse_current(arg: &str) -> Result<Selection, String> {
        let bracketed = arg
            .trim()
            .strip_suffix(']')
            .and_then(|a| a.split_once('['))
            .filter(|(t, n)| !t.trim().is_empty() && !n.contains('='))
            .map(|(t, n)| format!("{t}={n}"));
        let arg = bracketed.as_deref().unwrap_or(arg);
        let (table, rows) = split(arg, "--current Таблица=<N|N.M|ссылка> или Таблица[N]")?;
        Ok(Selection {
            table,
            current: true,
            rows: vec![row_of(&rows)?],
        })
    }

    pub fn parse_select(arg: &str) -> Result<Selection, String> {
        let (table, rows) = split(arg, "--select Таблица=N,M")?;
        let rows = rows
            .split(',')
            .map(|r| row_of(r.trim()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Selection {
            table,
            current: false,
            rows,
        })
    }
}

fn split(arg: &str, form: &str) -> Result<(String, String), String> {
    match arg.split_once('=') {
        Some((t, r)) if !t.trim().is_empty() && !r.trim().is_empty() => {
            Ok((t.trim().to_string(), r.trim().to_string()))
        }
        _ => Err(format!("not a row of a table: {arg:?} ({form})")),
    }
}

fn row_of(text: &str) -> Result<SelectedRow, String> {
    if text.chars().all(|c| c.is_ascii_digit() || c == '.') {
        let path = text
            .split('.')
            .map(|n| n.parse::<usize>().ok().filter(|n| *n > 0))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("not a number of a row: {text:?} (1, 2… or 1.2 in a tree)"))?;
        return Ok(SelectedRow::Number(path));
    }
    onec_client::object::parse_ref(text).map(SelectedRow::Ref)
}

fn selected_value(
    run: &FormRun,
    coll: Option<Coll>,
    table: &str,
    r: &SelectedRow,
) -> Result<Value, String> {
    match (r, coll) {
        (SelectedRow::Ref(x), None) => Ok(Value::Ref(x.clone())),
        (SelectedRow::Ref(_), Some(_)) => Err(format!(
            "{table}: the table shows a collection of the form data, its row is given by its number"
        )),
        (SelectedRow::Number(path), None) if value_list_of_table(run, table).is_some() => {
            let list = value_list_of_table(run, table).unwrap_or_default();
            match path.as_slice() {
                [n] => n
                    .checked_sub(1)
                    .and_then(|i| list.items().get(i))
                    .map(|i| {
                        Value::Number(onec_client::Decimal::from_i64(
                            i64::try_from(i.id()).unwrap_or(i64::MAX),
                        ))
                    })
                    .ok_or_else(|| {
                        format!(
                            "{table}: no row {n} ({} items of the list)",
                            list.items().len()
                        )
                    }),
                _ => Err(format!("{table}: a value list has no nested rows")),
            }
        }
        (SelectedRow::Number(_), None) => Err(format!(
            "{table}: the table shows no collection of the form data, its row is given by a reference"
        )),
        (SelectedRow::Number(path), Some(c)) => {
            let mut parent = None;
            let mut id = None;
            for (depth, n) in path.iter().enumerate() {
                let rows = run.coll_rows(c, parent)?;
                let Some(x) = n.checked_sub(1).and_then(|i| rows.get(i)) else {
                    return Err(format!(
                        "{table}: no row {} ({} rows at this level)",
                        path.iter()
                            .take(depth + 1)
                            .map(usize::to_string)
                            .collect::<Vec<_>>()
                            .join("."),
                        rows.len()
                    ));
                };
                id = Some(*x);
                parent = Some(*x);
                if !run.coll_is_tree(c) && depth > 0 {
                    return Err(format!("{table}: a table has no nested rows"));
                }
            }
            id.map(|i| Value::Number(onec_client::Decimal::from_i64(i)))
                .ok_or_else(|| format!("{table}: no row given"))
        }
    }
}

pub(crate) fn value_list_of_table(run: &FormRun, table: &str) -> Option<onec_client::ValueList> {
    let path = run
        .find_item(table)
        .filter(|i| i.tag == "table")?
        .data_path
        .clone()?;
    let (head, rest) = match path.split_once('.') {
        Some((h, r)) => (h, Some(r)),
        None => (path.as_str(), None),
    };
    let named = |f: &onec_client::FormField, n: &str| {
        [f.name.as_deref(), f.name_ru.as_deref()]
            .into_iter()
            .flatten()
            .any(|x| fold_name(x) == fold_name(n))
    };
    let attr = run
        .attributes()
        .iter()
        .find(|a| named(&a.attribute.field, head))?;
    let cell = match (&attr.value, rest) {
        (onec_client::AttrValue::Cell(c), None) => c,
        (onec_client::AttrValue::Object { fields, .. }, Some(f)) => {
            &fields.iter().find(|(x, _)| named(x, f))?.1
        }
        _ => return None,
    };
    match cell {
        onec_client::Cell::Value(Value::ValueList(l)) => Some(l.clone()),
        _ => None,
    }
}

pub(super) fn apply_selection(
    session: &mut Session,
    run: &mut FormRun,
    selections: &[Selection],
) -> Result<(), SessionError> {
    if selections.is_empty() {
        return Ok(());
    }
    session.form_items(run)?;
    let refused = |t: String| SessionError::Form(onec_client::FormError::Refused(t));
    for s in selections {
        let item = run
            .find_item(&s.table)
            .filter(|i| i.tag == "table")
            .cloned()
            .ok_or_else(|| refused(format!("{}: no such table of the form", s.table)))?;
        let coll = item
            .data_path
            .as_deref()
            .and_then(|p| collection_of_path(run, p));
        if let Some(c) = coll.filter(|c| !run.coll_is_tree(*c)) {
            for r in &s.rows {
                if let SelectedRow::Number(path) = r
                    && let [n] = path.as_slice()
                    && let Some(id) = n
                        .checked_sub(1)
                        .and_then(|i| run.coll_rows(c, None).ok()?.get(i).copied())
                {
                    session.coll_receive(run, c, id)?;
                }
            }
        }
        let values = s
            .rows
            .iter()
            .map(|r| selected_value(run, coll, &item.name, r))
            .collect::<Result<Vec<_>, _>>()
            .map_err(refused)?;
        let first = first_column(run, item.id);
        let t = run.current_mut().table_mut(item.id);
        t.record = None;
        if s.current {
            t.row = values.first().cloned();
            t.selected = values;
            if t.column.is_none() {
                t.column = first;
            }
        } else {
            t.selected = values;
        }
    }
    Ok(())
}

pub(super) fn field_dom(
    ex: &mut Execution,
    bridge: &Shared,
    form: usize,
    id: i64,
) -> CallResult<super::html_dom::FieldDom> {
    loaded(ex, bridge, form)?;
    let (key, text) = {
        let b = bridge.borrow();
        let run = b.frm(form);
        let item = run.item(id).cloned();
        let Some(item) = item.filter(|i| i.kind.as_deref() == Some("HTMLDocumentField")) else {
            return Err(refuse(
                ex,
                "Документ of an item that is not an HTML document field",
            ));
        };
        let val = item.data_path.as_deref().and_then(|p| {
            let pending = if form == 0 {
                let want = fold_name(p);
                b.pending
                    .iter()
                    .rev()
                    .find(|(k, _)| fold_name(k) == want)
                    .map(|(_, v)| v.clone())
            } else {
                None
            };
            pending.or_else(|| run.value_of(p))
        });
        let text = match val {
            Some(Value::String(s)) => s,
            Some(Value::Undefined) | None => String::new(),
            Some(_) => {
                return Err(refuse(
                    ex,
                    "Документ of a field whose value is not a string",
                ));
            }
        };
        ((b.form_id_at(form).unwrap_or_default(), id), text)
    };
    let Some(d) = super::host_data(ex) else {
        return Err(refuse(ex, "Документ"));
    };
    if let Some((_, dom)) = d
        .field_doms
        .iter()
        .find(|(k, dom)| *k == key && dom.text() == text)
    {
        return Ok(dom.clone());
    }
    let dom = if let Some(rel) = text.strip_prefix(super::help::HELP_TOPIC_PREFIX) {
        let cached = d.help_topics.get(rel).cloned();
        let html_body = match cached {
            Some(h) => h,
            None => {
                let fetched = bridge
                    .borrow_mut()
                    .session
                    .help_topic(rel)
                    .map_err(|e| refuse(ex, &format!("Документ: {e}")))?
                    .unwrap_or_default();
                if let Some(d) = super::host_data(ex) {
                    d.help_topics.insert(rel.to_string(), fetched.clone());
                }
                fetched
            }
        };
        super::html_dom::FieldDom::parse_with_url(&html_body, text)
            .map_err(|e| refuse(ex, &format!("Документ: {e}")))?
    } else {
        match super::html_dom::FieldDom::parse(&text) {
            Ok(dom) => dom,
            Err(e) => return Err(refuse(ex, &format!("Документ: {e}"))),
        }
    };
    if let Some(d) = super::host_data(ex) {
        d.field_doms.retain(|(k, _)| *k != key);
        d.field_doms.push((key, dom.clone()));
    }
    Ok(dom)
}

pub(super) fn click_data(
    ex: &mut Execution,
    bridge: &Shared,
    types: Types,
    id: i64,
    anchor: usize,
) -> Result<VmValue, Exception> {
    let dom = field_dom(ex, bridge, 0, id).map_err(|e| match e {
        CallError::Exc(e) => e,
        CallError::Host(h) => ex.error(h),
    })?;
    Ok(VmValue::Object(Rc::new(super::html_dom::ClickData {
        dom,
        ty: types.dom,
        anchor,
    })))
}

pub(crate) fn field_links(
    doms: &super::html_dom::FieldDoms,
    run: &FormRun,
    item: &str,
) -> Result<(i64, Vec<(usize, String)>), String> {
    let it = run
        .items()
        .iter()
        .find(|i| i.name == item)
        .ok_or_else(|| format!("no item {item}"))?;
    if it.kind.as_deref() != Some("HTMLDocumentField") {
        return Err(format!("the item {item} is not an HTML document field"));
    }
    let text = match it.data_path.as_deref().and_then(|p| run.value_of(p)) {
        Some(Value::String(s)) => s,
        _ => String::new(),
    };
    let key = (run.view().form_id.clone(), it.id);
    let dom = match doms.iter().find(|(k, d)| *k == key && d.text() == text) {
        Some((_, d)) => d.clone(),
        None => super::html_dom::FieldDom::parse(&text)?,
    };
    Ok((it.id, dom.links()))
}
