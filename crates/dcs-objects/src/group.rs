use std::rc::Rc;

use crate::aggregate::{Acc, Agg};
use bsl_vm::{Arg, CallResult, Execution, Value};
use sheet_doc::model::{Cell, ColumnSet, Merge, Sheet};

use crate::compose::{
    OrderItem, Plan, Resource, Selection, SetField, elements, enum_name, fold, get, is, items_of,
    no, order_items_of, resource_of, selected_kind, skipped, text, used,
};
use crate::field::{Kind, path_of};
use crate::folders::{self, Chosen, Under};
use crate::table::{Look, filter_lines, format_of, fraction_digits, number_text, width_format};
use crate::widths::{Face, text_width, title_width};

#[derive(Clone, Debug)]
pub(crate) struct GroupColumn {
    pub path: String,
    pub column: String,
    pub title: String,
    pub presentation: Option<String>,
    pub serial: Option<Serial>,
    pub expr: Option<Vec<Piece>>,
    pub under: Under,
}

#[derive(Clone, Debug)]
pub(crate) enum Piece {
    Lit(String),
    Field {
        path: String,
        presentation: Option<String>,
    },
    Shown {
        path: String,
        presentation: Option<String>,
    },
}

fn user_pieces(text: &str, fields: &[SetField], name: &str) -> CallResult<Vec<Piece>> {
    let refuse = || no(&format!("выражение пользовательского поля {name}"));
    let mut out = Vec::new();
    let mut rest = text.trim();
    loop {
        if let Some(r) = rest.strip_prefix('"') {
            let mut lit = String::new();
            let mut chars = r.char_indices();
            let end = loop {
                match chars.next() {
                    Some((i, '"')) => {
                        if r[i + 1..].starts_with('"') {
                            lit.push('"');
                            chars.next();
                        } else {
                            break i + 1;
                        }
                    }
                    Some((_, c)) => lit.push(c),
                    None => return Err(refuse()),
                }
            };
            out.push(Piece::Lit(lit));
            rest = r[end..].trim_start();
        } else {
            let open = rest.find('(').ok_or_else(refuse)?;
            let func = rest[..open].trim();
            if fold(func) != fold("Строка") && fold(func) != fold("String") {
                return Err(refuse());
            }
            let close = rest.find(')').ok_or_else(refuse)?;
            let arg = rest[open + 1..close].trim();
            let f = fields
                .iter()
                .find(|f| fold(&f.path) == fold(arg))
                .ok_or_else(refuse)?;
            if fold(&f.column) != fold(&f.path) {
                return Err(refuse());
            }
            out.push(Piece::Field {
                path: f.path.clone(),
                presentation: None,
            });
            rest = rest[close + 1..].trim_start();
        }
        if rest.is_empty() {
            return Ok(out);
        }
        rest = rest.strip_prefix('+').ok_or_else(refuse)?.trim_start();
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Serial {
    All,
    InGroup,
}

impl Serial {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Serial::All => "№ п/п",
            Serial::InGroup => "№ в группе",
        }
    }
}

pub(crate) fn serial_of(path: &str) -> Option<(Serial, &'static str)> {
    let f = fold(path);
    if f == fold("СистемныеПоля.НомерПоПорядку") || f == fold("SystemFields.SerialNumber")
    {
        Some((Serial::All, Serial::All.title()))
    } else if f == fold("СистемныеПоля.НомерПоПорядкуВГруппировке")
        || f == fold("SystemFields.GroupSerialNumber")
    {
        Some((Serial::InGroup, Serial::InGroup.title()))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LevelSort {
    Field(usize, bool),
    Resource(usize, bool),
}

#[derive(Clone, Debug)]
pub(crate) struct Level {
    pub fields: Vec<GroupColumn>,
    pub order: Vec<LevelSort>,
    pub joined: bool,
    pub lead: Option<Serial>,
}

impl Level {
    fn columns(&self) -> usize {
        let own = if self.joined { 1 } else { self.fields.len() };
        own + usize::from(self.lead.is_some())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GrandAt {
    pub begin: bool,
    pub end: bool,
}

impl Default for GrandAt {
    fn default() -> Self {
        GrandAt {
            begin: false,
            end: true,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct GroupPlan {
    pub levels: Vec<Level>,
    pub details: Option<Vec<GroupColumn>>,
    pub resources: Vec<GroupColumn>,
    pub aggs: Vec<Agg>,
    pub detail_order: Vec<(usize, bool)>,
    pub hidden: Vec<GroupColumn>,
    pub looks: Vec<crate::looks::ItemLooks>,
    pub table: bool,
    pub res_on: Vec<Vec<bool>>,
    pub res_grand: Vec<bool>,
    pub res_detail: Vec<bool>,
    pub grand_row: bool,
    pub detail_filter: Vec<(usize, Value)>,
    pub set_order: Vec<String>,
    pub typed_format: bool,
    pub table_total: bool,
    pub no_fix_top: bool,
    pub empty_filter: bool,
    pub level_filter: Vec<crate::compose::FilterItem>,
    pub grand_at: GrandAt,
    pub text_color: Option<String>,
    pub template: Option<std::sync::Arc<crate::appearance::Template>>,
    pub look: Option<ItemLook>,
    pub level_looks: Vec<Option<ItemLook>>,
    pub detail_look: Option<ItemLook>,
    pub balance: Option<crate::balance::Balance>,
    pub null_skips: Vec<(usize, usize)>,
    pub query_order: bool,
    pub processor_order: bool,
    pub formats: Vec<(String, String)>,
    pub one_row_by: Vec<GroupColumn>,
    pub rows_total: bool,
    pub supplement: bool,
}

fn resource_levels(
    groups: Option<&[String]>,
    path: &str,
    levels: &[Vec<String>],
) -> (Vec<bool>, bool) {
    let Some(groups) = groups else {
        return (vec![true; levels.len()], true);
    };
    let named = |l: &Vec<String>| {
        !l.iter().any(|f| fold(f) == fold(path))
            && l.iter().any(|f| groups.iter().any(|g| fold(g) == fold(f)))
    };
    let mut on = Vec::with_capacity(levels.len());
    for i in 0..levels.len() {
        on.push(levels.get(..=i).unwrap_or_default().iter().any(named));
    }
    let grand = groups
        .iter()
        .any(|g| fold(g) == fold("ОбщийИтог") || fold(g) == fold("Overall"));
    (on, grand)
}

impl GroupPlan {
    pub(crate) fn sorted_by_query(&self) -> bool {
        self.details.as_ref().is_some_and(|d| !d.is_empty())
            && !self
                .levels
                .iter()
                .any(|l| l.order.iter().any(|o| matches!(o, LevelSort::Resource(..))))
    }

    fn format_for(&self, path: &str) -> Option<&str> {
        let path = fold(path);
        self.formats
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, f)| f.as_str())
    }

    fn resource_format(&self, j: usize) -> Option<&str> {
        self.resources.get(j).and_then(|c| self.format_for(&c.path))
    }

    fn level_template(&self, depth: usize) -> Option<std::sync::Arc<crate::appearance::Template>> {
        self.level_looks
            .get(depth)
            .cloned()
            .flatten()
            .unwrap_or_else(|| self.table_template())
    }

    fn query_cmp(&self, a: &Record, b: &Record) -> std::cmp::Ordering {
        use std::cmp::Ordering::Equal;
        for (n, l) in self.levels.iter().enumerate() {
            let (Some(x), Some(y)) = (a.sort.get(n), b.sort.get(n)) else {
                continue;
            };
            let same = a.ids.get(n) == b.ids.get(n);
            for o in &l.order {
                if let (LevelSort::Field(i, desc), false) = (o, same)
                    && let (Some(p), Some(q)) = (x.get(*i), y.get(*i))
                    && p.cmp(q) != Equal
                {
                    return if *desc { q.cmp(p) } else { p.cmp(q) };
                }
            }
        }
        let shown = self.details.as_ref().map_or(0, Vec::len);
        for (j, (i, desc)) in self.detail_order.iter().enumerate() {
            let of_resource = i
                .checked_sub(shown)
                .and_then(|h| self.hidden.get(h))
                .is_some_and(|c| {
                    self.resources
                        .iter()
                        .any(|r| fold(&r.path) == fold(&c.path))
                });
            if let (Some(p), Some(q), false) =
                (a.detail_sort.get(j), b.detail_sort.get(j), of_resource)
                && p.cmp(q) != Equal
            {
                return if *desc { q.cmp(p) } else { p.cmp(q) };
            }
        }
        Equal
    }

    pub(crate) fn set_looks(
        &mut self,
        ex: &mut Execution,
        settings: &Value,
        fields: &[SetField],
        foreign: &dyn Fn(&str) -> bool,
    ) -> CallResult<()> {
        let shown: Vec<String> = self
            .details
            .iter()
            .flatten()
            .map(|c| c.path.clone())
            .collect();
        let taken = |p: &str| {
            let of = |c: &GroupColumn| fold(&c.path) == fold(p);
            self.levels.iter().any(|l| l.fields.iter().any(of)) || self.resources.iter().any(of)
        };
        self.looks = crate::looks::of_records(ex, settings, fields, &shown, &taken, foreign)?;
        Ok(())
    }

    pub(crate) fn table_template(&self) -> Option<std::sync::Arc<crate::appearance::Template>> {
        self.look.clone().unwrap_or_else(|| self.template.clone())
    }

    fn detail_template(&self) -> Option<std::sync::Arc<crate::appearance::Template>> {
        self.detail_look
            .clone()
            .unwrap_or_else(|| self.table_template())
    }

    fn top_template(&self) -> Option<std::sync::Arc<crate::appearance::Template>> {
        if self.levels.is_empty() {
            self.detail_template()
        } else {
            self.level_template(0)
        }
    }

    pub(crate) fn top_has_look(&self) -> bool {
        if self.levels.is_empty() {
            self.detail_look.is_some()
        } else {
            self.level_looks.first().is_some_and(Option::is_some)
        }
    }

    pub(crate) fn set_presentations(&mut self, f: impl Fn(&str) -> Option<String>) {
        let cols = self
            .levels
            .iter_mut()
            .flat_map(|l| l.fields.iter_mut())
            .chain(self.details.iter_mut().flatten())
            .chain(self.hidden.iter_mut());
        for c in cols {
            if c.serial.is_some() {
                continue;
            }
            match &mut c.expr {
                Some(pieces) => {
                    for p in pieces {
                        if let Piece::Field { path, presentation }
                        | Piece::Shown { path, presentation } = p
                        {
                            *presentation = f(path);
                        }
                    }
                }
                None => c.presentation = f(&c.column),
            }
        }
    }

    pub(crate) fn paths(&self) -> Vec<String> {
        let mut out = Vec::new();
        let cols = self
            .levels
            .iter()
            .flat_map(|l| l.fields.iter())
            .chain(self.details.iter().flatten())
            .chain(&self.hidden)
            .chain(&self.one_row_by);
        for c in cols {
            if c.serial.is_some() {
                continue;
            }
            match &c.expr {
                Some(pieces) => {
                    for p in pieces {
                        if let Piece::Field { path, .. } | Piece::Shown { path, .. } = p
                            && !out.iter().any(|o: &String| fold(o) == fold(path))
                        {
                            out.push(path.clone());
                        }
                    }
                }
                None if out.iter().any(|o| fold(o) == fold(&c.column)) => {}
                None => out.push(c.column.clone()),
            }
        }
        for t in self.looks.iter().flat_map(|l| &l.tests) {
            if !out.iter().any(|o| fold(o) == fold(&t.column)) {
                out.push(t.column.clone());
            }
        }
        out
    }
}

pub(crate) struct DetailRow {
    pub details: Vec<String>,
    pub resources: Vec<String>,
    pub looks: Vec<usize>,
}

pub(crate) struct GroupNode {
    pub texts: Vec<String>,
    pub totals: Vec<String>,
    pub children: Vec<GroupNode>,
    pub rows: Vec<DetailRow>,
}

pub(crate) struct Computed {
    pub groups: Vec<GroupNode>,
    pub grand_totals: Vec<String>,
    pub detail_is_num: Vec<bool>,
    pub level_is_num: Vec<Vec<bool>>,
}

pub(crate) fn is_group_tree(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionGroup") {
        return Ok(false);
    }
    for g in elements(ex, item, "ПоляГруппировки")? {
        if used(ex, &g)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn is_rows_table(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    if !is(item, "DataCompositionTable") || !items_of(ex, item, "Колонки")?.is_empty() {
        return Ok(false);
    }
    let rows = items_of(ex, item, "Строки")?;
    let [row] = rows.as_slice() else {
        return Ok(false);
    };
    if !used(ex, row)? {
        return Ok(false);
    }
    if !grouped(ex, row)? {
        return Ok(children(ex, row)?.is_empty());
    }
    Ok(true)
}

fn grouped(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    for g in elements(ex, item, "ПоляГруппировки")? {
        if used(ex, &g)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_auto_group(ex: &mut Execution, item: &Value, table: bool) -> CallResult<bool> {
    let kind = if table {
        "DataCompositionTableGroup"
    } else {
        "DataCompositionGroup"
    };
    if !is(item, kind) {
        return Ok(false);
    }
    let mut any = false;
    for g in elements(ex, item, "ПоляГруппировки")? {
        if !used(ex, &g)? {
            continue;
        }
        if !is(&g, "DataCompositionAutoGroupField") {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}

fn is_detail_group(ex: &mut Execution, item: &Value, table: bool) -> CallResult<bool> {
    if table {
        if !is(item, "DataCompositionTableGroup") {
            return Ok(false);
        }
        for g in elements(ex, item, "ПоляГруппировки")? {
            if used(ex, &g)? {
                return Ok(false);
            }
        }
        return Ok(true);
    }
    crate::detail::is_detail(ex, item)
}

fn level_selection(
    ex: &mut Execution,
    item: &Value,
    cols: &[GroupColumn],
    is_res: &dyn Fn(&str) -> bool,
    table: bool,
) -> CallResult<(bool, Option<Serial>)> {
    let mut auto = false;
    let mut joined = false;
    let mut lead = None;
    let mut named: Vec<String> = Vec::new();
    for s in elements(ex, item, "Выбор")? {
        if !used(ex, &s)? {
            continue;
        }
        if is(&s, "DataCompositionAutoSelectedField") {
            auto = true;
            continue;
        }
        if is(&s, "DataCompositionSelectedField") {
            let p = path_of(&get(ex, &s, "Поле")?, Kind::Field).unwrap_or_default();
            if is_res(&p) {
                continue;
            }
            if cols.iter().any(|c| fold(&c.path) == fold(&p)) {
                let title = get(ex, &s, "Заголовок")?;
                if !ex.present(&title)?.to_string_lossy().is_empty() {
                    return Err(no("заголовок поля выбора группировки"));
                }
                named.push(p);
                continue;
            }
            if let Some((serial, _)) = serial_of(&p) {
                let title = get(ex, &s, "Заголовок")?;
                let plain = ex.present(&title)?.to_string_lossy().is_empty();
                if table && plain && !auto && !joined && named.is_empty() && lead.is_none() {
                    lead = Some(serial);
                    continue;
                }
                return Err(no("номер по порядку в выборе группировки"));
            }
            return Err(no("выбор группировки"));
        }
        if !is(&s, "DataCompositionSelectedFieldGroup") {
            return Err(no("выбор группировки"));
        }
        let title = get(ex, &s, "Заголовок")?;
        if !ex.present(&title)?.to_string_lossy().is_empty() {
            return Err(no("папка выбора группировки с заголовком"));
        }
        let mut paths = Vec::new();
        for f in items_of(ex, &s, "Элементы")? {
            if !used(ex, &f)? {
                continue;
            }
            if !is(&f, "DataCompositionSelectedField") {
                return Err(no("папка выбора группировки не из полей"));
            }
            paths.push(path_of(&get(ex, &f, "Поле")?, Kind::Field).unwrap_or_default());
        }
        let of_level = |p: &String| cols.iter().any(|c| fold(&c.path) == fold(p));
        if !paths.iter().all(of_level) {
            return Err(no("папка выбора группировки не из её полей"));
        }
        match enum_name(&get(ex, &s, "Расположение")?) {
            Some("Auto") => {}
            Some("Together") => {
                let same = paths.len() == cols.len()
                    && paths
                        .iter()
                        .zip(cols)
                        .all(|(p, c)| fold(p) == fold(&c.path));
                if !same || joined {
                    return Err(no("папка Вместе выбора группировки не из всех её полей"));
                }
                joined = true;
            }
            other => return Err(no(&format!("папка выбора группировки {other:?}"))),
        }
    }
    if !named.is_empty() {
        let all = named.len() == cols.len()
            && named
                .iter()
                .zip(cols)
                .all(|(p, c)| fold(p) == fold(&c.path));
        if auto || joined || !all {
            return Err(no("выбор группировки не из всех её полей по порядку"));
        }
        return Ok((false, lead));
    }
    if !auto {
        return Err(no("выбор группировки без автополя"));
    }
    Ok((joined, lead))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_table(
    ex: &mut Execution,
    table: &Value,
    user_fields: &[crate::xml::UserFieldExpr],
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[Chosen],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    skipped(table)?;
    let own: Option<Vec<Chosen>> = match selected_kind(ex, table)? {
        Selection::Auto | Selection::Empty => None,
        Selection::Fields => {
            for s in elements(ex, table, "Выбор")? {
                if used(ex, &s)? && is(&s, "DataCompositionAutoSelectedField") {
                    return Err(no("Авто с полями в выборе таблицы строк"));
                }
            }
            let is_res = |p: &str| totals.iter().any(|t| fold(&t.path) == fold(p));
            if let Some(c) = folders::chosen(ex, table)?.iter().find(|c| is_res(&c.path)) {
                return Err(no(&format!("ресурс {} в выборе таблицы строк", c.path)));
            }
            Some(
                top_selection
                    .iter()
                    .filter(|c| !is_res(&c.path))
                    .cloned()
                    .collect(),
            )
        }
    };
    let top_selection = own.as_deref().unwrap_or(top_selection);
    let mut look = None;
    for p in elements(ex, table, "ПараметрыВывода")? {
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if !used(ex, &p)? || matches!(name.as_str(), "Заголовок" | "ВыводитьЗаголовок")
        {
            continue;
        }
        look = own_template(ex, &p, &name)?;
        if look.is_none() {
            return Err(no("параметры вывода таблицы строк"));
        }
    }
    for a in elements(ex, table, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление таблицы строк"));
        }
    }
    let rows = items_of(ex, table, "Строки")?;
    let [row] = rows.as_slice() else {
        return Err(no("таблица не из одной группировки строк"));
    };
    let levels = grouped(ex, row)?;
    let mut gp = plan_of(
        ex,
        row,
        levels,
        user_fields,
        fields,
        totals,
        resources,
        top_selection,
        top_order,
    )?;
    gp.look = look;
    if gp.levels.is_empty() {
        gp.table = false;
        gp.rows_total = true;
    }
    if !levels && (gp.details.as_ref().is_none_or(Vec::is_empty) || !gp.resources.is_empty()) {
        return Err(no(
            "детальные записи в строках таблицы без полей или с ресурсами",
        ));
    }
    let numbered = gp.levels.iter().any(|l| l.lead.is_some());
    if numbered && gp.details.is_some() {
        return Err(no("номер по порядку группировки над детальными записями"));
    }
    if gp.levels.len() == 1
        && gp.details.as_ref().is_none_or(|d| d.is_empty())
        && !gp.resources.is_empty()
        && gp.levels.iter().any(|l| l.columns() > 1)
    {
        return Err(no(
            "таблица строк с одной строкой шапки из нескольких колонок и ресурсами",
        ));
    }
    Ok(gp)
}

fn children(ex: &mut Execution, item: &Value) -> CallResult<Vec<Value>> {
    let mut out = Vec::new();
    for c in items_of(ex, item, "Структура")? {
        if used(ex, &c)? {
            out.push(c);
        }
    }
    Ok(out)
}

fn attribute_of(p: &str, owner: &str) -> bool {
    p.split_once('.')
        .is_some_and(|(head, _)| fold(head) == fold(owner))
}

fn level_fields(
    ex: &mut Execution,
    item: &Value,
    cols: &[GroupColumn],
    is_res: &dyn Fn(&str) -> bool,
) -> CallResult<Vec<Chosen>> {
    let items: Vec<folders::Item> = folders::flat(ex, item)?
        .into_iter()
        .filter(|i| i.used)
        .collect();
    let mut paths = Vec::with_capacity(items.len());
    for i in &items {
        paths.push(match &i.item {
            s if is(s, "DataCompositionAutoSelectedField") => None,
            s if is(s, "DataCompositionSelectedField") => {
                let p = path_of(&get(ex, s, "Поле")?, Kind::Field).unwrap_or_default();
                if is_res(&p) {
                    return Err(no("ресурс в своём выборе полей группировки"));
                }
                let known =
                    |c: &GroupColumn| fold(&c.path) == fold(&p) || attribute_of(&p, &c.path);
                if serial_of(&p).is_none() && !cols.iter().any(known) {
                    return Err(no(&format!("поле {p} не из полей группировки")));
                }
                Some(p)
            }
            _ => return Err(no("выбор группировки")),
        });
    }
    let mut out = Vec::new();
    for (i, path) in items.iter().zip(&paths) {
        if let Some(path) = path {
            out.push(Chosen {
                path: path.clone(),
                title: text(ex, &i.item, "Заголовок")?,
                under: i.under.clone(),
                place: i.place.clone(),
            });
            continue;
        }
        let place = folders::Place {
            list: Rc::new(()),
            top: i.place.top,
            cell: None,
            apart: false,
        };
        let named = |c: &GroupColumn| paths.iter().flatten().any(|p| fold(p) == fold(&c.path));
        out.extend(cols.iter().filter(|c| !named(c)).map(|c| Chosen {
            path: c.path.clone(),
            title: String::new(),
            under: i.under.clone(),
            place: place.clone(),
        }));
    }
    Ok(out)
}

fn plain_rest(
    ex: &mut Execution,
    item: &Value,
    what: &str,
) -> CallResult<(Option<ItemLook>, Vec<crate::compose::FilterItem>)> {
    skipped(item)?;
    let mut own = None;
    let mut filter = Vec::new();
    for f in elements(ex, item, "Отбор")? {
        if used(ex, &f)? {
            filter.push(crate::compose::filter_item(ex, &f)?);
        }
    }
    let mut filter_hidden = false;
    for p in elements(ex, item, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if let Some(t) = own_template(ex, &p, &name)? {
            own = Some(t);
            continue;
        }
        let value = enum_name(&get(ex, &p, "Значение")?);
        if (fold(&name) == fold("ВыводитьОтбор") || fold(&name) == fold("FilterOutput"))
            && value == Some("DontOutput")
        {
            filter_hidden = true;
            continue;
        }
        let together = (fold(&name) == fold("РасположениеПолейГруппировки")
            || fold(&name) == fold("GroupFieldsPlacement"))
            && value == Some("Together");
        if !together {
            return Err(no(&format!("параметры вывода {what}")));
        }
    }
    if !filter.is_empty() && !filter_hidden {
        return Err(no(&format!("отбор {what} с выводом")));
    }
    for a in elements(ex, item, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no(&format!("условное оформление {what}")));
        }
    }
    Ok((own, filter))
}

pub(crate) type ItemLook = Option<std::sync::Arc<crate::appearance::Template>>;

fn own_template(ex: &mut Execution, p: &Value, name: &str) -> CallResult<Option<ItemLook>> {
    if fold(name) != fold("МакетОформления") && fold(name) != fold("AppearanceTemplate")
    {
        return Ok(None);
    }
    let v = get(ex, p, "Значение")?;
    let value = ex.present(&v)?.to_string_lossy();
    if value.trim() == "Основной" {
        return Ok(Some(None));
    }
    match crate::appearance::by_name(ex, &value)? {
        Some(t) => Ok(Some(Some(t))),
        None => Err(no(&format!("МакетОформления элемента структуры {value}"))),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    ex: &mut Execution,
    item: &Value,
    user_fields: &[crate::xml::UserFieldExpr],
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[Chosen],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    plan_of(
        ex,
        item,
        false,
        user_fields,
        fields,
        totals,
        resources,
        top_selection,
        top_order,
    )
}

#[derive(Clone, Debug, Default)]
struct DetailFields {
    auto: bool,
    before: usize,
    own: Vec<Chosen>,
    resources: Vec<Chosen>,
    look: Option<ItemLook>,
}

type DetailPart = (
    Vec<(String, Value)>,
    Vec<String>,
    Vec<OrderItem>,
    DetailFields,
);

fn detail_part(
    ex: &mut Execution,
    next: &Value,
    parent_sel: &[String],
    is_res: &dyn Fn(&str) -> bool,
) -> CallResult<DetailPart> {
    let mut f = DetailFields::default();
    let mut any = false;
    let items = crate::folders::flat(ex, next)?;
    for i in &items {
        if !i.used {
            continue;
        }
        let s = &i.item;
        any = true;
        if is(s, "DataCompositionAutoSelectedField") {
            if !f.auto {
                f.before = f.own.len();
            }
            f.auto = true;
            continue;
        }
        if !is(s, "DataCompositionSelectedField") {
            return Err(no("выбор детальных записей"));
        }
        let c = Chosen {
            path: path_of(&get(ex, s, "Поле")?, Kind::Field).unwrap_or_default(),
            title: text(ex, s, "Заголовок")?,
            under: i.under.clone(),
            place: i.place.clone(),
        };
        if is_res(&c.path) {
            f.resources.push(c);
        } else {
            f.own.push(c);
        }
    }
    f.auto |= !any;
    let (filter, look) = details_rest(ex, next, is_res)?;
    f.look = look;
    if !children(ex, next)?.is_empty() {
        return Err(no("вложенная структура детальных записей"));
    }
    let items: Vec<(Value, bool)> = items.into_iter().map(|i| (i.item, i.used)).collect();
    let sel = inherit(parent_sel, &selection_of(ex, &items, is_res)?);
    let order = order_items_of(ex, next, "Порядок")?;
    Ok((filter, sel, order, f))
}

type PlannedLevel = (Vec<GroupColumn>, Vec<OrderItem>, bool, bool, Option<Serial>);

#[allow(clippy::too_many_arguments)]
fn plan_of(
    ex: &mut Execution,
    item: &Value,
    table: bool,
    user_fields: &[crate::xml::UserFieldExpr],
    fields: &[SetField],
    totals: &[crate::compose::Total],
    resources: &mut Vec<Resource>,
    top_selection: &[Chosen],
    top_order: &[OrderItem],
) -> CallResult<GroupPlan> {
    let field_of = |path: &str, what: &str| {
        fields
            .iter()
            .find(|f| fold(&f.path) == fold(path))
            .ok_or_else(|| no(&format!("{what} {path} вне набора")))
    };
    let is_res = |p: &str| totals.iter().any(|t| fold(&t.path) == fold(p));
    let in_folder = |path: &str| {
        top_selection
            .iter()
            .find(|c| !c.under.is_empty() && fold(&c.path) == fold(path))
    };
    let mut levels: Vec<PlannedLevel> = Vec::new();
    let mut level_sels: Vec<Vec<String>> = Vec::new();
    let mut level_looks: Vec<Option<ItemLook>> = Vec::new();
    let mut level_filter = Vec::new();
    let mut one_row_by: Vec<GroupColumn> = Vec::new();
    let mut parent_sel: Vec<String> = top_selection
        .iter()
        .map(|c| &c.path)
        .filter(|p| is_res(p))
        .cloned()
        .collect();
    let mut details_item = None;
    let mut details_sel = Vec::new();
    let mut detail_filter_paths = Vec::new();
    let mut details_order_items = Vec::new();
    let mut detail_fields = DetailFields {
        before: 0,
        auto: true,
        own: Vec::new(),
        resources: Vec::new(),
        look: None,
    };
    let mut supplement = false;
    let mut cur = item.clone();
    let top_details = !table && !grouped(ex, item)?;
    loop {
        if top_details {
            let (filter, sel, order, own) = detail_part(ex, item, &parent_sel, &is_res)?;
            detail_fields = own;
            detail_filter_paths = filter;
            details_sel = sel;
            details_order_items = order;
            details_item = Some(item.clone());
            break;
        }
        let (look, filter) = plain_rest(ex, &cur, "группировки")?;
        if !filter.is_empty() && !levels.is_empty() {
            return Err(no("отбор вложенной группировки"));
        }
        level_filter.extend(filter);
        if look.is_some() && table {
            return Err(no("МакетОформления группировки таблицы"));
        }
        level_looks.push(look);
        let mut cols = Vec::new();
        let mut auto_field = false;
        for g in elements(ex, &cur, "ПоляГруппировки")? {
            if !used(ex, &g)? {
                continue;
            }
            if is(&g, "DataCompositionAutoGroupField") {
                auto_field = true;
                continue;
            }
            if !is(&g, "DataCompositionGroupField") {
                return Err(no("поле группировки не поле"));
            }
            if enum_name(&get(ex, &g, "ТипГруппировки")?) != Some("Items") {
                return Err(no("группировка с иерархией"));
            }
            supplement |= !matches!(
                enum_name(&get(ex, &g, "ТипДополнения")?),
                None | Some("None")
            );
            let path = path_of(&get(ex, &g, "Поле")?, Kind::Field).unwrap_or_default();
            let f = field_of(&path, "поле группировки")?;
            cols.push(GroupColumn {
                path: f.path.clone(),
                column: f.column.clone(),
                title: crate::table::title_of(f),
                presentation: None,
                serial: None,
                expr: None,
                under: Vec::new(),
            });
        }
        if auto_field && cols.is_empty() {
            return Err(no("поле группировки не поле"));
        }
        let mut order = Vec::new();
        let mut auto = false;
        let items = order_items_of(ex, &cur, "Порядок")?;
        let none = items.is_empty();
        for o in items {
            match o {
                OrderItem::Auto => {
                    auto = true;
                    order.extend(top_order.iter().cloned());
                }
                o => order.push(o),
            }
        }
        if none {
            order.extend(top_order.iter().cloned());
        }
        let kind = selected_kind(ex, &cur)?;
        let paired = cols
            .iter()
            .any(|a| cols.iter().any(|b| attribute_of(&a.path, &b.path)));
        let own_rows = match kind {
            Selection::Fields => {
                paired || level_selection(ex, &cur, &cols, &is_res, table).is_err()
            }
            Selection::Auto => paired,
            Selection::Empty => false,
        };
        let totalled = top_selection.iter().any(|c| is_res(&c.path))
            || !item_selection(ex, &cur, &is_res)?.own.is_empty();
        let last = children(ex, &cur)?.is_empty();
        if paired && (totalled || !last) {
            return Err(no("реквизит рядом с владельцем в группировке"));
        }
        if own_rows && last && !totalled {
            if level_looks.pop().flatten().is_some() {
                return Err(no("МакетОформления группировки со своим выбором полей"));
            }
            let rank = |c: &GroupColumn| {
                top_selection
                    .iter()
                    .position(|p| fold(&p.path) == fold(&c.path))
                    .unwrap_or(usize::MAX)
            };
            cols.sort_by_key(rank);
            detail_fields = DetailFields {
                own: level_fields(ex, &cur, &cols, &is_res)?,
                ..DetailFields::default()
            };
            let of_level = |p: &str| {
                cols.iter()
                    .any(|c| fold(&c.path) == fold(p) || attribute_of(p, &c.path))
            };
            let mut by = Vec::new();
            for o in order_items_of(ex, &cur, "Порядок")? {
                match o {
                    OrderItem::Auto => {
                        by.extend(top_order.iter().cloned());
                        by.extend(cols.iter().map(|c| OrderItem::Field(c.path.clone(), false)));
                    }
                    o => by.push(o),
                }
            }
            if none {
                by.extend(top_order.iter().cloned());
            }
            by.retain(|o| matches!(o, OrderItem::Field(p, _) if of_level(p)));
            details_order_items = by;
            details_item = Some(cur.clone());
            one_row_by = cols;
            break;
        }
        let (joined, lead) = match selected_kind(ex, &cur)? {
            Selection::Auto => {
                let rank = |c: &GroupColumn| {
                    top_selection
                        .iter()
                        .position(|p| fold(&p.path) == fold(&c.path))
                        .unwrap_or(usize::MAX)
                };
                cols.sort_by_key(rank);
                for c in &mut cols {
                    if let Some(p) = in_folder(&c.path) {
                        c.under = p.under.clone();
                    }
                }
                (false, None)
            }
            Selection::Empty => {
                if cols.iter().any(|c| in_folder(&c.path).is_some()) {
                    return Err(no("поле группировки без выбора в группе выбранных полей"));
                }
                (false, None)
            }
            Selection::Fields => level_selection(ex, &cur, &cols, &is_res, table)?,
        };
        let sel = inherit(&parent_sel, &item_selection(ex, &cur, &is_res)?);
        parent_sel = sel.clone();
        level_sels.push(sel);
        levels.push((cols, order, auto, joined, lead));
        let inner = children(ex, &cur)?;
        let next = match inner.as_slice() {
            [] => break,
            [c] => c.clone(),
            _ => return Err(no("несколько элементов структуры группировки")),
        };
        let kind = if table {
            "DataCompositionTableGroup"
        } else {
            "DataCompositionGroup"
        };
        if !is(&next, kind) {
            return Err(no("элемент структуры группировки не группировка"));
        }
        if is_detail_group(ex, &next, table)? || is_auto_group(ex, &next, table)? {
            let (filter, sel, order, own) = detail_part(ex, &next, &parent_sel, &is_res)?;
            detail_fields = own;
            detail_filter_paths = filter;
            details_sel = sel;
            details_order_items = order;
            details_item = Some(next);
            break;
        }
        cur = next;
    }

    let in_levels = |p: &str| {
        levels
            .iter()
            .any(|(cols, _, _, _, _)| cols.iter().any(|c| fold(&c.path) == fold(p)))
    };
    let mut details: Vec<GroupColumn> = Vec::new();
    let mut places: Vec<(folders::Place, bool)> = Vec::new();
    let mut res_cols: Vec<GroupColumn> = Vec::new();
    let mut aggs = Vec::new();
    let (first, then) = detail_fields
        .own
        .split_at(detail_fields.before.min(detail_fields.own.len()));
    let own: Vec<(&Chosen, bool)> = first
        .iter()
        .map(|p| (p, true))
        .chain(top_selection.iter().map(|p| (p, false)))
        .chain(then.iter().map(|p| (p, true)))
        .collect();
    for (picked, mine) in own {
        let path = &picked.path;
        let titled = |title: String| match mine && !picked.title.is_empty() {
            true => picked.title.clone(),
            false => title,
        };
        let shown = details_item.is_some() && (mine || detail_fields.auto);
        if let Some((serial, title)) = serial_of(path) {
            if shown {
                places.push((picked.place.clone(), !picked.title.is_empty()));
                details.push(GroupColumn {
                    path: path.clone(),
                    column: path.clone(),
                    title: titled(title.to_string()),
                    presentation: None,
                    serial: Some(serial),
                    expr: None,
                    under: picked.under.clone(),
                });
            }
            continue;
        }
        if let Some(u) = user_fields
            .iter()
            .find(|u| fold(&u.data_path) == fold(path))
        {
            if !u.total_expression.trim().is_empty() {
                return Err(no(&format!(
                    "пользовательское поле {path} с выражением итога"
                )));
            }
            if shown {
                let pieces = user_pieces(&u.detail_expression, fields, path)?;
                places.push((picked.place.clone(), !picked.title.is_empty()));
                details.push(GroupColumn {
                    path: path.clone(),
                    column: path.clone(),
                    title: titled(if u.title.is_empty() {
                        path.rsplit('.').next().unwrap_or(path).to_string()
                    } else {
                        u.title.clone()
                    }),
                    presentation: None,
                    serial: None,
                    expr: Some(pieces),
                    under: picked.under.clone(),
                });
            }
            continue;
        }
        let f = field_of(path, "поле выборки")?;
        if totals.iter().any(|t| fold(&t.path) == fold(&f.path)) {
            if mine {
                continue;
            }
            let i = resource_of(resources, totals, fields, &f.path)?;
            aggs.push(resources.get(i).map_or(Agg::Sum, |r| r.agg));
            res_cols.push(GroupColumn {
                path: f.path.clone(),
                column: f.column.clone(),
                title: crate::table::title_of(f),
                presentation: None,
                serial: None,
                expr: None,
                under: picked.under.clone(),
            });
        } else if (mine || !in_levels(&f.path))
            && (!mine || details_item.is_some())
            && (mine
                || (detail_fields.auto
                    && !detail_fields
                        .own
                        .iter()
                        .any(|o| fold(&o.path) == fold(&f.path))))
            && (mine
                || !details
                    .iter()
                    .any(|c: &GroupColumn| fold(&c.path) == fold(&f.path)))
        {
            places.push((picked.place.clone(), !picked.title.is_empty()));
            details.push(GroupColumn {
                path: f.path.clone(),
                column: f.column.clone(),
                title: titled(crate::table::title_of(f)),
                presentation: None,
                serial: None,
                expr: None,
                under: picked.under.clone(),
            });
        }
    }

    let details = one_cells(details, &places)?;
    if !one_row_by.is_empty() && !res_cols.is_empty() {
        return Err(no("свой выбор полей группировки с ресурсами"));
    }
    if cells_of_others(top_selection, &detail_fields, &is_res, &in_levels) {
        return Err(no(
            "группа выбранных полей Вместе над ресурсами или полями группировок",
        ));
    }

    for p in level_sels.iter().flatten().chain(&details_sel) {
        if res_cols.iter().any(|c| fold(&c.path) == fold(p)) {
            continue;
        }
        let f = field_of(p, "поле выборки")?;
        let i = resource_of(resources, totals, fields, &f.path)?;
        aggs.push(resources.get(i).map_or(Agg::Sum, |r| r.agg));
        res_cols.push(GroupColumn {
            path: f.path.clone(),
            column: f.column.clone(),
            title: crate::table::title_of(f),
            presentation: None,
            serial: None,
            expr: None,
            under: Vec::new(),
        });
    }
    for r in &detail_fields.resources {
        let Some(c) = res_cols.iter_mut().find(|c| fold(&c.path) == fold(&r.path)) else {
            continue;
        };
        let above = top_selection
            .iter()
            .map(|p| &p.path)
            .chain(level_sels.iter().flatten())
            .any(|p| fold(p) == fold(&r.path));
        if !above {
            c.under = r.under.clone();
            if !r.title.is_empty() {
                c.title = r.title.clone();
            }
        } else if c.under != r.under || !r.title.is_empty() {
            return Err(no(&format!(
                "ресурс {} в разных группах выбранных полей",
                r.path
            )));
        }
    }
    let selects = |sel: &[String], c: &GroupColumn| sel.iter().any(|p| fold(p) == fold(&c.path));
    let res_detail: Vec<bool> = res_cols.iter().map(|c| selects(&details_sel, c)).collect();
    let res_top: Vec<bool> = match level_sels.first() {
        Some(sel) => res_cols.iter().map(|c| selects(sel, c)).collect(),
        None => vec![true; res_cols.len()],
    };
    let mut detail_filter = Vec::new();
    for (p, v) in detail_filter_paths {
        let Some(j) = res_cols.iter().position(|c| fold(&c.path) == fold(&p)) else {
            return Err(no(&format!(
                "отбор детальных записей по невыбранному ресурсу {p}"
            )));
        };
        detail_filter.push((j, v));
    }

    let mut detail_order = Vec::new();
    let mut hidden: Vec<GroupColumn> = Vec::new();
    if details_item.is_some() {
        let mut order = Vec::new();
        for o in &details_order_items {
            match o {
                OrderItem::Auto => {
                    if let Some((_, last, _, _, _)) = levels.last() {
                        order.extend(last.iter().cloned());
                    }
                    order.extend(top_order.iter().cloned());
                }
                o => order.push(o.clone()),
            }
        }
        for o in &order {
            let OrderItem::Field(p, desc) = o else {
                continue;
            };
            let at = |cols: &[GroupColumn]| {
                let same = |c: &GroupColumn| c.expr.is_none() && fold(&c.path) == fold(p);
                cols.iter().position(same)
            };
            let idx = match (at(&details), at(&hidden)) {
                (Some(i), _) => i,
                (_, Some(i)) => details.len() + i,
                _ if in_levels(p) => continue,
                _ => {
                    let Some(f) = fields.iter().find(|f| fold(&f.path) == fold(p)) else {
                        if levels.is_empty() {
                            return Err(no(&format!("поле порядка {p} вне набора")));
                        }
                        eprintln!(
                            "yellowcode: warning: a report: the order by {p} under a grouping is not made"
                        );
                        continue;
                    };
                    hidden.push(GroupColumn {
                        path: f.path.clone(),
                        column: f.column.clone(),
                        title: String::new(),
                        presentation: None,
                        serial: None,
                        expr: None,
                        under: Vec::new(),
                    });
                    details.len() + hidden.len() - 1
                }
            };
            if !detail_order.iter().any(|(i, _)| *i == idx) {
                detail_order.push((idx, *desc));
            }
        }
    }
    let detail_look = detail_fields.look;
    if table && detail_look.is_some() {
        return Err(no("МакетОформления детальных записей таблицы"));
    }
    let levels: Vec<Level> = levels
        .into_iter()
        .map(|(cols, order, auto, joined, lead)| Level {
            order: level_order(&cols, &res_cols, &order, auto),
            fields: cols,
            joined,
            lead,
        })
        .collect();
    let level_paths: Vec<Vec<String>> = levels
        .iter()
        .map(|l| l.fields.iter().map(|c| c.path.clone()).collect())
        .collect();
    let mut res_on = vec![Vec::new(); level_paths.len()];
    let mut res_grand = Vec::with_capacity(res_cols.len());
    for (j, c) in res_cols.iter().enumerate() {
        let groups = totals
            .iter()
            .find(|t| fold(&t.path) == fold(&c.path))
            .and_then(|t| t.groups.as_deref());
        let (on, grand) = resource_levels(groups, &c.path, &level_paths);
        for ((l, v), sel) in res_on.iter_mut().zip(on).zip(&level_sels) {
            l.push(v && selects(sel, c));
        }
        let top = res_top.get(j).copied().unwrap_or(true);
        res_grand.push(grand && top);
    }
    folders_shown(&levels, &details, &res_cols, table)?;
    Ok(GroupPlan {
        levels,
        details: details_item.map(|_| details),
        resources: res_cols,
        aggs,
        detail_order,
        table,
        res_on,
        res_grand,
        res_detail,
        grand_row: res_top.iter().any(|b| *b),
        detail_filter,
        set_order: Vec::new(),
        typed_format: true,
        table_total: true,
        no_fix_top: false,
        empty_filter: false,
        level_filter,
        grand_at: GrandAt::default(),
        text_color: None,
        template: None,
        level_looks,
        detail_look,
        balance: None,
        null_skips: Vec::new(),
        look: None,
        hidden,
        looks: Vec::new(),
        query_order: false,
        processor_order: false,
        formats: Vec::new(),
        one_row_by,
        rows_total: false,
        supplement,
    })
}

fn one_cells(
    cols: Vec<GroupColumn>,
    places: &[(folders::Place, bool)],
) -> CallResult<Vec<GroupColumn>> {
    let mut out: Vec<(GroupColumn, folders::Place)> = Vec::new();
    for (mut c, (place, titled)) in cols.into_iter().zip(places) {
        let head = c.path.split_once('.').map(|(h, _)| fold(h));
        let mut owned = false;
        let to = out.iter().position(|(o, p)| {
            if let (Some(a), Some(b)) = (&p.cell, &place.cell) {
                return Rc::ptr_eq(a, b);
            }
            owned = Rc::ptr_eq(&p.list, &place.list) && Some(fold(&o.path)) == head;
            owned && !place.apart
        });
        if owned && place.apart && !titled {
            c.title = c.title.rsplit('.').next().unwrap_or(&c.title).to_string();
        }
        let Some((first, _)) = to.and_then(|i| out.get_mut(i)) else {
            let after = |(o, p): &(GroupColumn, folders::Place)| {
                Rc::ptr_eq(&p.list, &place.list)
                    && o.path
                        .split_once('.')
                        .is_some_and(|(h, _)| fold(h) == fold(&c.path))
            };
            if out.iter().any(after) {
                return Err(no(&format!("поле {} после своего реквизита", c.path)));
            }
            out.push((c, place.clone()));
            continue;
        };
        if first.serial.is_some() || c.serial.is_some() || c.expr.is_some() {
            return Err(no(
                "номер по порядку или выражение в ячейке с другими полями",
            ));
        }
        if owned && place.top && !titled {
            c.title = c.title.rsplit('.').next().unwrap_or(&c.title).to_string();
        }
        let shown = |column: &str| Piece::Shown {
            path: column.to_string(),
            presentation: None,
        };
        let column = first.column.clone();
        let pieces = first.expr.get_or_insert_with(|| vec![shown(&column)]);
        pieces.push(Piece::Lit(", ".to_string()));
        pieces.push(shown(&c.column));
        first.title = format!("{}, {}", first.title, c.title);
    }
    Ok(out.into_iter().map(|(c, _)| c).collect())
}

fn cells_of_others(
    top: &[Chosen],
    details: &DetailFields,
    is_res: &dyn Fn(&str) -> bool,
    in_levels: &dyn Fn(&str) -> bool,
) -> bool {
    let all: Vec<&Chosen> = top
        .iter()
        .chain(&details.own)
        .chain(&details.resources)
        .collect();
    all.iter().any(|c| {
        let Some(cell) = &c.place.cell else {
            return false;
        };
        let several = all
            .iter()
            .filter(|o| o.place.cell.as_ref().is_some_and(|x| Rc::ptr_eq(x, cell)))
            .count()
            > 1;
        several && (is_res(&c.path) || in_levels(&c.path))
    })
}

fn folders_shown(
    levels: &[Level],
    details: &[GroupColumn],
    resources: &[GroupColumn],
    table: bool,
) -> CallResult<()> {
    let width = levels
        .iter()
        .map(Level::columns)
        .chain(std::iter::once(details.len()))
        .max()
        .unwrap_or(0);
    let rows = |cols: &[GroupColumn]| crate::folders::height(cols.iter().map(|c| &c.under));
    let mut all = 0;
    for (n, h) in levels
        .iter()
        .map(|l| (l.columns(), rows(&l.fields)))
        .chain(std::iter::once((details.len(), rows(details))))
    {
        if h > 1 && n < width {
            return Err(no("группа выбранных полей уже других полей"));
        }
        all += h;
    }
    let res = rows(resources);
    if res > 1 && (if table { all < res + 1 } else { all < res }) {
        return Err(no("группа выбранных полей над ресурсами выше полей"));
    }
    Ok(())
}

struct ItemSelection {
    auto: bool,
    own: Vec<String>,
    named: Vec<String>,
}

fn item_selection(
    ex: &mut Execution,
    item: &Value,
    is_res: &dyn Fn(&str) -> bool,
) -> CallResult<ItemSelection> {
    let mut items = Vec::new();
    for e in elements(ex, item, "Выбор")? {
        let u = used(ex, &e)?;
        items.push((e, u));
    }
    selection_of(ex, &items, is_res)
}

fn selection_of(
    ex: &mut Execution,
    items: &[(Value, bool)],
    is_res: &dyn Fn(&str) -> bool,
) -> CallResult<ItemSelection> {
    let mut s = ItemSelection {
        auto: false,
        own: Vec::new(),
        named: Vec::new(),
    };
    let mut any = false;
    for (e, u) in items {
        let u = *u;
        any |= u;
        if is(e, "DataCompositionAutoSelectedField") {
            s.auto |= u;
            continue;
        }
        if !is(e, "DataCompositionSelectedField") {
            continue;
        }
        let p = path_of(&get(ex, e, "Поле")?, Kind::Field).unwrap_or_default();
        if u && is_res(&p) {
            s.own.push(p.clone());
        }
        s.named.push(p);
    }
    s.auto |= !any;
    Ok(s)
}

fn inherit(parent: &[String], s: &ItemSelection) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if s.auto {
        for p in parent {
            if !s.named.iter().any(|n| fold(n) == fold(p)) {
                out.push(p.clone());
            }
        }
    }
    for p in &s.own {
        if !out.iter().any(|o| fold(o) == fold(p)) {
            out.push(p.clone());
        }
    }
    out
}

type DetailsRest = (Vec<(String, Value)>, Option<ItemLook>);

fn details_rest(
    ex: &mut Execution,
    item: &Value,
    is_res: &dyn Fn(&str) -> bool,
) -> CallResult<DetailsRest> {
    skipped(item)?;
    let mut filter = Vec::new();
    for f in elements(ex, item, "Отбор")? {
        if !used(ex, &f)? {
            continue;
        }
        if !is(&f, "DataCompositionFilterItem") {
            return Err(no("отбор детальных записей не из сравнений"));
        }
        let left = path_of(&get(ex, &f, "ЛевоеЗначение")?, Kind::Field).unwrap_or_default();
        let right = get(ex, &f, "ПравоеЗначение")?;
        if !is_res(&left) || path_of(&right, Kind::Field).is_some() {
            return Err(no("отбор детальных записей не ресурса со значением"));
        }
        if enum_name(&get(ex, &f, "ВидСравнения")?) != Some("Equal") {
            return Err(no("отбор детальных записей не Равно"));
        }
        filter.push((left, right));
    }
    let mut filter_hidden = false;
    let mut own = None;
    for p in elements(ex, item, "ПараметрыВывода")? {
        if !used(ex, &p)? {
            continue;
        }
        let name = path_of(&get(ex, &p, "Параметр")?, Kind::Parameter).unwrap_or_default();
        if let Some(t) = own_template(ex, &p, &name)? {
            own = Some(t);
            continue;
        }
        let value = enum_name(&get(ex, &p, "Значение")?);
        let together = (fold(&name) == fold("РасположениеПолейГруппировки")
            || fold(&name) == fold("GroupFieldsPlacement"))
            && value == Some("Together");
        let hidden = (fold(&name) == fold("ВыводитьОтбор") || fold(&name) == fold("FilterOutput"))
            && value == Some("DontOutput");
        filter_hidden |= hidden;
        if !together && !hidden {
            return Err(no("параметры вывода детальных записей"));
        }
    }
    if !filter.is_empty() && !filter_hidden {
        return Err(no("отбор детальных записей с выводом"));
    }
    for a in elements(ex, item, "УсловноеОформление")? {
        if used(ex, &a)? {
            return Err(no("условное оформление детальных записей"));
        }
    }
    Ok((filter, own))
}

fn level_order(
    cols: &[GroupColumn],
    res: &[GroupColumn],
    order: &[OrderItem],
    auto: bool,
) -> Vec<LevelSort> {
    let mut out = Vec::new();
    for o in order {
        let OrderItem::Field(p, desc) = o else {
            continue;
        };
        let key = if let Some(i) = cols.iter().position(|c| fold(&c.path) == fold(p)) {
            LevelSort::Field(i, *desc)
        } else if let Some(j) = res.iter().position(|c| fold(&c.path) == fold(p)) {
            LevelSort::Resource(j, *desc)
        } else {
            continue;
        };
        let same = |k: &LevelSort| match (k, &key) {
            (LevelSort::Field(a, _), LevelSort::Field(b, _))
            | (LevelSort::Resource(a, _), LevelSort::Resource(b, _)) => a == b,
            _ => false,
        };
        if !out.iter().any(same) {
            out.push(key);
        }
    }
    if auto {
        for i in 0..cols.len() {
            if !out
                .iter()
                .any(|k| matches!(k, LevelSort::Field(a, _) if *a == i))
            {
                out.push(LevelSort::Field(i, false));
            }
        }
    }
    out
}

#[derive(Clone, Debug)]
pub(crate) struct SortKey {
    typed: Typed,
    text: Vec<u8>,
}

#[derive(Clone, Debug)]
enum Typed {
    Null,
    Undefined,
    Bool(bool),
    Num(bsl_prim::Number),
    Date(bsl_prim::BslDate),
    Text,
    Ref(Box<RefOrder>),
}

#[derive(Clone, Debug)]
pub(crate) struct RefOrder {
    attr: Typed,
    attr_text: Vec<u8>,
    table: u32,
    id: String,
}

#[derive(Default)]
pub(crate) struct RefCache {
    refs: std::collections::HashMap<(bsl_vm::TypeId, String), RefOrder>,
    tables: std::collections::HashMap<bsl_vm::TypeId, u32>,
}

impl RefCache {
    fn table(&mut self, ex: &mut Execution, v: &Value) -> CallResult<u32> {
        let ty = v.type_id();
        if let Some(n) = self.tables.get(&ty) {
            return Ok(*n);
        }
        let t = ex.call_global("ЗначениеВСтрокуВнутр", &mut [Arg::Val(v.clone())])?;
        let t = ex.present(&t)?.to_string_lossy();
        let n = t
            .rsplit_once(':')
            .and_then(|(head, _)| head.rsplit(',').next())
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(u32::MAX);
        self.tables.insert(ty, n);
        Ok(n)
    }
}

impl SortKey {
    pub(crate) fn of(ex: &mut Execution, v: &Value, text: &str) -> CallResult<SortKey> {
        let typed = typed_of(v);
        Ok(SortKey {
            text: order_text(ex, v, text)?,
            typed,
        })
    }

    pub(crate) fn of_value(
        ex: &mut Execution,
        v: &Value,
        text: &str,
        cache: &mut RefCache,
    ) -> CallResult<SortKey> {
        let typed = match ref_order(ex, v, cache)? {
            Some(r) => Typed::Ref(Box::new(r)),
            None => typed_of(v),
        };
        Ok(SortKey {
            text: order_text(ex, v, text)?,
            typed,
        })
    }

    fn first(&self) -> (&Typed, &[u8]) {
        match &self.typed {
            Typed::Ref(r) => (&r.attr, &r.attr_text),
            t => (t, &self.text),
        }
    }

    pub(crate) fn cmp(&self, other: &SortKey) -> std::cmp::Ordering {
        let ((a, at), (b, bt)) = (self.first(), other.first());
        typed_cmp(a, b).unwrap_or_else(|| at.cmp(bt)).then_with(|| {
            match (&self.typed, &other.typed) {
                (Typed::Ref(a), Typed::Ref(b)) => (a.table, &a.id).cmp(&(b.table, &b.id)),
                (a, b) => a.rank().cmp(&b.rank()),
            }
        })
    }
}

fn order_text(ex: &mut Execution, v: &Value, text: &str) -> CallResult<Vec<u8>> {
    match v {
        Value::String(_) => {
            let s = bsl_prim::Str::from(text);
            ex.charge(s.len().max(1) as u64)?;
            Ok(crate::aggregate::string_key(ex, &s))
        }
        _ => text_key(ex, text),
    }
}

fn typed_of(v: &Value) -> Typed {
    match v {
        Value::Null => Typed::Null,
        Value::Undefined => Typed::Undefined,
        Value::Number(n) => Typed::Num(n.clone()),
        Value::Date(d) => Typed::Date(*d),
        Value::Bool(b) => Typed::Bool(*b),
        _ => Typed::Text,
    }
}

impl Typed {
    fn rank(&self) -> u8 {
        match self {
            Typed::Null => 0,
            Typed::Undefined => 1,
            Typed::Bool(_) => 2,
            Typed::Num(_) => 3,
            Typed::Date(_) => 4,
            Typed::Text => 5,
            Typed::Ref(_) => 6,
        }
    }
}

fn typed_cmp(a: &Typed, b: &Typed) -> Option<std::cmp::Ordering> {
    Some(match (a, b) {
        (Typed::Num(a), Typed::Num(b)) => a.cmp(b),
        (Typed::Date(a), Typed::Date(b)) => a.cmp(b),
        (Typed::Bool(a), Typed::Bool(b)) => a.cmp(b),
        (Typed::Text, Typed::Text) => return None,
        (a, b) => a.rank().cmp(&b.rank()),
    })
}

fn order_field(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "ДокументСсылка" | "БизнесПроцессСсылка" | "ЗадачаСсылка" => {
            "Дата"
        }
        "СправочникСсылка"
        | "ПланВидовХарактеристикСсылка"
        | "ПланВидовРасчетаСсылка"
        | "ПланОбменаСсылка" => "Наименование",
        "ПланСчетовСсылка" => "Код",
        "ПеречислениеСсылка" => "Порядок",
        _ => return None,
    })
}

fn idrref_order(uuid: &str) -> String {
    let g: Vec<&str> = uuid.split('-').collect();
    match g.as_slice() {
        [g1, g2, g3, g4, g5] => format!("{g4}{g5}{g3}{g2}{g1}").to_lowercase(),
        _ => uuid.to_lowercase(),
    }
}

fn caught<T>(r: Result<T, impl Into<bsl_vm::CallError>>) -> CallResult<Option<T>> {
    match r.map_err(Into::into) {
        Ok(v) => Ok(Some(v)),
        Err(e @ bsl_vm::CallError::Exc(bsl_vm::Exception::Fatal(_))) => Err(e),
        Err(_) => Ok(None),
    }
}

fn order_attr(ex: &mut Execution, v: &Value, field: &str) -> CallResult<Value> {
    let version = ex.get_member(v, "ВерсияДанных")?;
    let version = ex.present(&version)?.to_string_lossy();
    if version.trim().is_empty() {
        return Ok(Value::Null);
    }
    Ok(ex.get_member(v, field)?)
}

fn allowed_attr(ex: &mut Execution, v: &Value, table: &str, field: &str) -> CallResult<Value> {
    let q = ex.construct_by_name("Запрос", &mut [])?;
    let text =
        format!("ВЫБРАТЬ РАЗРЕШЕННЫЕ Т.{field} КАК Поле ИЗ {table} КАК Т ГДЕ Т.Ссылка = &Ссылка");
    ex.set_member(&q, "Текст", Value::from(text.as_str()))?;
    ex.call_method(
        &q,
        "УстановитьПараметр",
        &mut [Arg::Val(Value::from("Ссылка")), Arg::Val(v.clone())],
        false,
    )?;
    let result = crate::run_query(ex, &q)?;
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    match ex.call_method(&sel, "Следующий", &mut [], true)? {
        Value::Bool(true) => Ok(ex.get_member(&sel, "Поле")?),
        _ => Ok(Value::Null),
    }
}

fn ref_order(ex: &mut Execution, v: &Value, cache: &mut RefCache) -> CallResult<Option<RefOrder>> {
    if !matches!(v, Value::Object(_)) {
        return Ok(None);
    }
    let ty = v.type_id();
    let Some((kind, name)) = ex.runtime().types().app_type(ty).and_then(|i| {
        i.name_ru
            .split_once('.')
            .map(|(k, n)| (k.to_string(), n.to_string()))
    }) else {
        return Ok(None);
    };
    let Some(field) = order_field(&kind) else {
        return Ok(None);
    };
    if field == "Порядок" {
        let empty = matches!(
            ex.call_method(v, "Пустая", &mut [], true)?,
            Value::Bool(true)
        );
        let at = if empty {
            Value::Null
        } else {
            let managers = ex.global_property("Перечисления")?;
            let manager = ex.get_member(&managers, &name)?;
            caught(ex.call_method(&manager, "Индекс", &mut [Arg::Val(v.clone())], true))?
                .unwrap_or(Value::Null)
        };
        return Ok(Some(RefOrder {
            attr: typed_of(&at),
            attr_text: Vec::new(),
            table: cache.table(ex, v)?,
            id: String::new(),
        }));
    }
    let uuid = ex.call_method(v, "УникальныйИдентификатор", &mut [], true)?;
    let uuid = ex.present(&uuid)?.to_string_lossy();
    if let Some(r) = cache.refs.get(&(ty, uuid.clone())) {
        return Ok(Some(r.clone()));
    }
    let empty = matches!(
        ex.call_method(v, "Пустая", &mut [], true)?,
        Value::Bool(true)
    );
    let attr = if empty {
        Value::Null
    } else {
        match caught(order_attr(ex, v, field))? {
            Some(attr) => attr,
            None => match caught(allowed_attr(
                ex,
                v,
                &format!("{}.{name}", kind.trim_end_matches("Ссылка")),
                field,
            ))? {
                Some(attr) => attr,
                None => Value::Null,
            },
        }
    };
    let attr_text = match &attr {
        Value::String(_) => {
            let t = ex.present(&attr)?.to_string_lossy();
            order_text(ex, &attr, &t)?
        }
        _ => Vec::new(),
    };
    let r = RefOrder {
        attr: typed_of(&attr),
        attr_text,
        table: cache.table(ex, v)?,
        id: idrref_order(&uuid),
    };
    cache.refs.insert((ty, uuid), r.clone());
    Ok(Some(r))
}

fn identity(met: &mut crate::table::KeyIndex, v: &Value) -> String {
    met.insert(v.clone(), String::new()).to_string()
}

pub(crate) struct RawNode {
    pub texts: Vec<String>,
    pub ids: Vec<String>,
    pub sort: Vec<SortKey>,
    pub totals: Vec<Acc>,
    pub children: Vec<RawNode>,
    pub rows: Vec<RawRow>,
    pub rank: usize,
    pub carried: bool,
}

type RawRow = (Vec<String>, Vec<Acc>, Vec<SortKey>, usize, Vec<usize>);

pub(crate) fn compute(ex: &mut Execution, plan: &Plan, gp: &GroupPlan) -> CallResult<Computed> {
    let result = crate::process::execute(ex, plan)?;
    let columns = get(ex, &result, "Колонки")?;

    let mut level_scales = Vec::with_capacity(gp.levels.len());
    let mut level_dates = Vec::with_capacity(gp.levels.len());
    for l in &gp.levels {
        let mut s = Vec::with_capacity(l.fields.len());
        let mut d = Vec::with_capacity(l.fields.len());
        for c in &l.fields {
            s.push(column_scale(ex, &result, &columns, &c.column)?);
            d.push(match gp.typed_format {
                true => date_part(ex, &columns, &c.column)?,
                false => None,
            });
        }
        level_scales.push(s);
        level_dates.push(d);
    }
    let mut identities: Vec<Vec<crate::table::KeyIndex>> = gp
        .levels
        .iter()
        .map(|l| l.fields.iter().map(|_| Default::default()).collect())
        .collect();
    let mut row_identities: Vec<crate::table::KeyIndex> =
        gp.one_row_by.iter().map(|_| Default::default()).collect();
    let detail_cols: &[GroupColumn] = gp.details.as_deref().unwrap_or_default();
    let mut shown_scales = Vec::new();
    for p in detail_cols.iter().flat_map(|c| c.expr.iter().flatten()) {
        if let Piece::Shown { path, .. } = p {
            shown_scales.push((path.clone(), column_scale(ex, &result, &columns, path)?));
        }
    }
    let mut detail_scales = Vec::with_capacity(detail_cols.len());
    let mut detail_dates = Vec::with_capacity(detail_cols.len());
    for c in detail_cols {
        let plain = c.serial.is_none() && c.expr.is_none();
        detail_scales.push(match plain {
            true => column_scale(ex, &result, &columns, &c.column)?,
            false => None,
        });
        detail_dates.push(match plain && gp.typed_format {
            true => date_part(ex, &columns, &c.column)?,
            false => None,
        });
    }
    let mut res_scales = Vec::with_capacity(gp.resources.len());
    for (c, agg) in gp.resources.iter().zip(&gp.aggs) {
        res_scales.push(match agg {
            Agg::Count | Agg::CountDistinct | Agg::Avg => None,
            _ => Some(column_scale(ex, &result, &columns, &c.column)?.unwrap_or(2)),
        });
    }
    let sel = ex.call_method(&result, "Выбрать", &mut [], true)?;
    let mut records = Vec::new();
    let mut refs = RefCache::default();
    let mut balance_state = BalanceState::default();
    let mut run = 0usize;
    let mut last: Option<Vec<Value>> = None;
    while matches!(
        ex.call_method(&sel, "Следующий", &mut [], true)?,
        Value::Bool(true)
    ) {
        let mut keys = Vec::with_capacity(gp.levels.len());
        let mut ids = Vec::with_capacity(gp.levels.len());
        let mut sort = Vec::with_capacity(gp.levels.len());
        for (((l, scales), dates), met) in gp
            .levels
            .iter()
            .zip(&level_scales)
            .zip(&level_dates)
            .zip(&mut identities)
        {
            let mut k = Vec::with_capacity(l.fields.len());
            let mut id = Vec::with_capacity(l.fields.len());
            let mut so = Vec::with_capacity(l.fields.len());
            for (((c, scale), d), met) in l.fields.iter().zip(scales).zip(dates).zip(met) {
                let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.column))?;
                let t = match gp.format_for(&c.path) {
                    Some(f) => formatted(ex, &v, f)?,
                    None => cell_text(ex, &v, *scale, *d)?,
                };
                let raw = match &c.presentation {
                    Some(_) => ex.get_member(&sel, &c.column)?,
                    None => v.clone(),
                };
                id.push(identity(met, &raw));
                so.push(SortKey::of_value(ex, &raw, &t, &mut refs)?);
                k.push(t);
            }
            if l.joined {
                k = vec![k.join(", ")];
                id = vec![id.join("\u{1}")];
            }
            keys.push(k);
            ids.push(id);
            sort.push(so);
        }
        let mut null_at = None;
        for (i, j) in &gp.null_skips {
            let Some(c) = gp.levels.get(*i).and_then(|l| l.fields.get(*j)) else {
                continue;
            };
            if null_at.is_none_or(|n| *i < n)
                && matches!(ex.get_member(&sel, &c.column)?, Value::Null)
            {
                null_at = Some(*i);
            }
        }
        let balance = match &gp.balance {
            Some(b) => {
                let paths = gp.resources.iter().map(|c| c.path.as_str());
                Some(balance_keys(
                    ex,
                    &sel,
                    b,
                    paths,
                    &mut refs,
                    &mut balance_state,
                )?)
            }
            None => None,
        };
        let mut details = Vec::with_capacity(detail_cols.len());
        let mut detail_raw: Vec<Value> = Vec::new();
        for ((c, scale), d) in detail_cols.iter().zip(&detail_scales).zip(&detail_dates) {
            let sorted = gp.detail_order.iter().any(|(i, _)| *i == details.len());
            if sorted && c.serial.is_none() && c.expr.is_none() {
                detail_raw.push(ex.get_member(&sel, &c.column)?);
            } else {
                detail_raw.push(Value::Undefined);
            }
            if c.serial.is_some() {
                details.push(String::new());
                continue;
            }
            if let Some(pieces) = &c.expr {
                let mut t = String::new();
                for p in pieces {
                    match p {
                        Piece::Lit(l) => t.push_str(l),
                        Piece::Field { path, presentation } => {
                            let v = ex.get_member(&sel, presentation.as_deref().unwrap_or(path))?;
                            t.push_str(&ex.present(&v)?.to_string_lossy());
                        }
                        Piece::Shown { path, presentation } => {
                            let v = ex.get_member(&sel, presentation.as_deref().unwrap_or(path))?;
                            let known = shown_scales.iter().find(|(p, _)| p == path);
                            let scale = known.and_then(|(_, s)| *s);
                            t.push_str(&match v {
                                _ if gp.format_for(path).is_some() => {
                                    formatted(ex, &v, gp.format_for(path).unwrap_or(""))?
                                }
                                Value::Date(_) => ex.present(&v)?.to_string_lossy(),
                                _ => cell_text(ex, &v, scale, None)?,
                            });
                        }
                    }
                }
                details.push(t);
                continue;
            }
            let v = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.column))?;
            details.push(match gp.format_for(&c.path) {
                Some(f) => formatted(ex, &v, f)?,
                None => cell_text(ex, &v, *scale, *d)?,
            });
        }
        let mut looks = Vec::new();
        for (i, l) in gp.looks.iter().enumerate() {
            let read = &mut |ex: &mut Execution, c: &str| Ok(ex.get_member(&sel, c)?);
            if crate::looks::keeps(ex, l, read)? {
                looks.push(i);
            }
        }
        if !looks.is_empty() {
            let kept: Vec<_> = looks.iter().filter_map(|i| gp.looks.get(*i)).collect();
            for (c, t) in detail_cols.iter().zip(&mut details) {
                if c.serial.is_some() || c.expr.is_some() {
                    continue;
                }
                let v = ex.get_member(&sel, &c.column)?;
                if let Some(own) = crate::looks::text_of(ex, &kept, &c.path, &v)? {
                    *t = own;
                }
            }
        }
        let mut values = Vec::with_capacity(gp.resources.len());
        for c in &gp.resources {
            values.push(ex.get_member(&sel, &c.column)?);
        }
        let mut detail_sort = Vec::with_capacity(gp.detail_order.len());
        for (i, _) in &gp.detail_order {
            if let Some(c) = i.checked_sub(details.len()).and_then(|h| gp.hidden.get(h)) {
                let v = ex.get_member(&sel, &c.column)?;
                let shown = ex.get_member(&sel, c.presentation.as_deref().unwrap_or(&c.column))?;
                let t = ex.present(&shown)?.to_string_lossy();
                detail_sort.push(SortKey::of_value(ex, &v, &t, &mut refs)?);
                continue;
            }
            let t = details.get(*i).map(String::as_str).unwrap_or("");
            let v = detail_raw.get(*i).cloned().unwrap_or(Value::Undefined);
            detail_sort.push(SortKey::of_value(ex, &v, t, &mut refs)?);
        }
        let mut rank = 0;
        if !gp.set_order.is_empty() {
            let mut by = Vec::with_capacity(gp.set_order.len());
            for p in &gp.set_order {
                by.push(ex.get_member(&sel, p)?);
            }
            if let Some(prev) = &last
                && !prev.iter().zip(&by).all(|(a, b)| bsl_vm::ops::equal(a, b))
            {
                run += 1;
            }
            last = Some(by);
            rank = run;
        }
        let mut row_id = Vec::with_capacity(gp.one_row_by.len());
        for (c, met) in gp.one_row_by.iter().zip(&mut row_identities) {
            let v = ex.get_member(&sel, &c.column)?;
            row_id.push(identity(met, &v));
        }
        records.push(Record {
            row_id,
            keys,
            ids,
            sort,
            details,
            detail_sort,
            values,
            looks,
            rank,
            null_at,
            balance,
        });
    }
    if gp.set_order.is_empty() && !gp.processor_order && gp.balance.is_none() {
        records.sort_by(|a, b| gp.query_cmp(a, b));
    }
    if !gp.one_row_by.is_empty() {
        let mut met = std::collections::HashSet::with_capacity(records.len());
        records.retain(|r| met.insert((r.ids.clone(), r.row_id.clone())));
    }
    let mut c = build(ex, gp, &res_scales, records)?;
    c.detail_is_num = detail_scales.iter().map(|s| s.is_some()).collect();
    c.level_is_num = level_scales
        .iter()
        .zip(&gp.levels)
        .map(|(s, l)| match l.joined {
            true => vec![false],
            false => s.iter().map(|s| s.is_some()).collect(),
        })
        .collect();
    Ok(c)
}

#[derive(Default)]
struct BalanceState {
    kinds: std::collections::HashMap<usize, crate::balance::Kind>,
    accounts: crate::table::KeyIndex,
    dims: Vec<crate::table::KeyIndex>,
    periods: Vec<crate::table::KeyIndex>,
}

fn account_kind(
    ex: &mut Execution,
    sel: &Value,
    field: &str,
    known: &mut BalanceState,
) -> CallResult<crate::balance::Kind> {
    use crate::balance::Kind;
    let v = ex.get_member(sel, field)?;
    if !matches!(v, Value::Object(_)) {
        return Ok(Kind::Both);
    }
    let id = known.accounts.insert(v.clone(), String::new());
    if let Some(k) = known.kinds.get(&id) {
        return Ok(*k);
    }
    let k = match enum_name(&ex.get_member(&v, "Вид")?) {
        Some("Active") => Kind::Active,
        Some("Passive") => Kind::Passive,
        _ => Kind::Both,
    };
    known.kinds.insert(id, k);
    Ok(k)
}

fn balance_keys<'p>(
    ex: &mut Execution,
    sel: &Value,
    b: &crate::balance::Balance,
    paths: impl Iterator<Item = &'p str>,
    refs: &mut RefCache,
    state: &mut BalanceState,
) -> CallResult<crate::balance::Keys> {
    let mut dims = Vec::with_capacity(b.dims.len());
    state.dims.resize_with(b.dims.len(), Default::default);
    for (p, met) in b.dims.iter().zip(&mut state.dims) {
        let v = ex.get_member(sel, p)?;
        dims.push(identity(met, &v));
    }
    let mut periods = Vec::with_capacity(b.periods.len());
    let mut period_ids = Vec::with_capacity(b.periods.len());
    state.periods.resize_with(b.periods.len(), Default::default);
    for (p, met) in b.periods.iter().zip(&mut state.periods) {
        let v = ex.get_member(sel, p)?;
        let t = ex.present(&v)?.to_string_lossy();
        periods.push(SortKey::of_value(ex, &v, &t, refs)?);
        period_ids.push(identity(met, &v));
    }
    let count = b.resources.len();
    let (mut own, mut pairs) = (Vec::with_capacity(count), Vec::with_capacity(count));
    let mut kinds = Vec::with_capacity(count);
    for (r, path) in b.resources.iter().zip(paths) {
        let mut kind = crate::balance::Kind::Both;
        let (mut v, mut pair) = (Value::Null, Value::Null);
        if let Some(s) = r {
            v = ex.get_member(sel, path)?;
            if let Some(p) = &s.pair {
                pair = ex.get_member(sel, p)?;
            }
            if let Some(a) = &s.account {
                let signed = |own: &Value, other: &Value| match a.credit {
                    true => crate::balance::difference(other, own),
                    false => crate::balance::difference(own, other),
                };
                v = signed(&v, &ex.get_member(sel, &a.other)?)?;
                if let Some(p) = &a.other_pair {
                    pair = signed(&pair, &ex.get_member(sel, p)?)?;
                }
                if let Some((field, _)) = &a.field {
                    kind = account_kind(ex, sel, field, state)?;
                }
            }
        }
        own.push(v);
        pairs.push(pair);
        kinds.push(kind);
    }
    Ok(crate::balance::Keys {
        dims,
        periods,
        period_ids,
        own,
        pairs,
        kinds,
    })
}

pub(crate) struct Record {
    pub keys: Vec<Vec<String>>,
    pub ids: Vec<Vec<String>>,
    pub sort: Vec<Vec<SortKey>>,
    pub row_id: Vec<String>,
    pub detail_sort: Vec<SortKey>,
    pub details: Vec<String>,
    pub values: Vec<Value>,
    pub looks: Vec<usize>,
    pub rank: usize,
    pub null_at: Option<usize>,
    pub balance: Option<crate::balance::Keys>,
}

pub(crate) fn build(
    ex: &mut Execution,
    gp: &GroupPlan,
    res_scales: &[Option<u32>],
    records: Vec<Record>,
) -> CallResult<Computed> {
    if let Some(b) = &gp.balance {
        let (roots, grand) = crate::balance::Tree::build(ex, gp, b, &records)?;
        return computed(ex, gp, res_scales, roots, &grand);
    }
    let new_accs = || -> Vec<Acc> { gp.aggs.iter().map(|a| Acc::new(*a)).collect() };
    let aggregated = !gp.resources.is_empty();
    let mut roots: Vec<RawNode> = Vec::new();
    let flat = gp.levels.is_empty();
    if flat {
        roots.push(RawNode {
            texts: Vec::new(),
            ids: Vec::new(),
            sort: Vec::new(),
            totals: new_accs(),
            children: Vec::new(),
            rows: Vec::new(),
            rank: 0,
            carried: false,
        });
    }
    let mut grand = new_accs();
    for rec in records {
        if rec.null_at != Some(0) {
            for (a, v) in grand.iter_mut().zip(&rec.values) {
                a.add(ex, v)?;
            }
        }
        let node = match roots.first_mut().filter(|_| flat) {
            Some(root) => Some(root),
            None => descend(ex, &mut roots, &rec, &new_accs, 0)?,
        };
        if gp.details.is_some() && rec.null_at.is_none() {
            let Some(n) = node else {
                return Err(no("группировка: детальные записи без группы"));
            };
            let own = gp.details.as_ref().is_some_and(|d| !d.is_empty());
            let at = if aggregated && !flat && !own {
                n.rows.iter().position(|(t, _, _, _, _)| *t == rec.details)
            } else {
                None
            };
            let at = match at {
                Some(i) => i,
                None => {
                    n.rows.push((
                        rec.details,
                        new_accs(),
                        rec.detail_sort,
                        rec.rank,
                        rec.looks,
                    ));
                    n.rows.len() - 1
                }
            };
            if let Some((_, accs, _, _, _)) = n.rows.get_mut(at) {
                for (a, v) in accs.iter_mut().zip(&rec.values) {
                    a.add(ex, v)?;
                }
            }
        }
    }
    computed(ex, gp, res_scales, roots, &grand)
}

fn computed(
    ex: &mut Execution,
    gp: &GroupPlan,
    res_scales: &[Option<u32>],
    roots: Vec<RawNode>,
    grand: &[Acc],
) -> CallResult<Computed> {
    let mut groups = Vec::with_capacity(roots.len());
    finish(ex, gp, res_scales, 0, roots, &mut groups)?;
    for (i, c) in gp.details.iter().flatten().enumerate() {
        if let Some(serial) = c.serial {
            let mut n = 0u64;
            number_rows(&mut groups, i, serial, &mut n);
        }
    }
    let mut grand_totals = Vec::with_capacity(grand.len());
    for (j, (acc, scale)) in grand.iter().zip(res_scales).enumerate() {
        grand_totals.push(match gp.res_grand.get(j).copied().unwrap_or(true) {
            true => total_text(ex, acc, *scale, gp.resource_format(j))?,
            false => String::new(),
        });
    }
    Ok(Computed {
        groups,
        grand_totals,
        detail_is_num: Vec::new(),
        level_is_num: Vec::new(),
    })
}

fn descend<'a>(
    ex: &mut Execution,
    list: &'a mut Vec<RawNode>,
    rec: &Record,
    new_accs: &dyn Fn() -> Vec<Acc>,
    depth: usize,
) -> CallResult<Option<&'a mut RawNode>> {
    let (Some(k), Some(id)) = (rec.keys.get(depth), rec.ids.get(depth)) else {
        return Ok(None);
    };
    if rec.null_at == Some(depth) {
        return Ok(None);
    }
    let vals = &rec.values;
    let at = match list.iter().position(|n| n.ids == *id) {
        Some(i) => i,
        None => {
            list.push(RawNode {
                texts: k.clone(),
                ids: id.clone(),
                sort: rec.sort.get(depth).cloned().unwrap_or_default(),
                totals: new_accs(),
                children: Vec::new(),
                rows: Vec::new(),
                rank: rec.rank,
                carried: false,
            });
            list.len() - 1
        }
    };
    let Some(n) = list.get_mut(at) else {
        return Ok(None);
    };
    for (a, v) in n.totals.iter_mut().zip(vals) {
        a.add(ex, v)?;
    }
    if depth + 1 >= rec.keys.len() {
        return Ok(Some(n));
    }
    descend(ex, &mut n.children, rec, new_accs, depth + 1)
}

fn text_key(ex: &mut Execution, t: &str) -> CallResult<Vec<u8>> {
    let s = bsl_prim::Str::from(t);
    ex.charge(s.len().max(1) as u64)?;
    Ok(ex
        .env()
        .collation()
        .try_sort_key(bsl_prim::Strength::Tertiary, s.units())
        .map_err(|e| ex.collation_error(e))?)
}

fn number_rows(groups: &mut [GroupNode], col: usize, serial: Serial, n: &mut u64) {
    for g in groups {
        if serial == Serial::InGroup {
            *n = 0;
        }
        for r in &mut g.rows {
            *n += 1;
            if let Some(t) = r.details.get_mut(col) {
                *t = n.to_string();
            }
        }
        number_rows(&mut g.children, col, serial, n);
    }
}

pub(crate) fn number_on(gp: &GroupPlan, c: &mut Computed, before: u64) -> u64 {
    fn shift(groups: &mut [GroupNode], col: usize, by: u64, n: &mut u64) {
        for g in groups {
            for r in &mut g.rows {
                *n += 1;
                if let Some(t) = r.details.get_mut(col) {
                    *t = (by + *n).to_string();
                }
            }
            shift(&mut g.children, col, by, n);
        }
    }
    let mut last = before;
    for (i, col) in gp.details.iter().flatten().enumerate() {
        if col.serial == Some(Serial::All) {
            let mut n = 0;
            shift(&mut c.groups, i, before, &mut n);
            last = before + n;
        }
    }
    last
}

fn finish(
    ex: &mut Execution,
    gp: &GroupPlan,
    res_scales: &[Option<u32>],
    depth: usize,
    list: Vec<RawNode>,
    out: &mut Vec<GroupNode>,
) -> CallResult<()> {
    let order: &[LevelSort] = gp.levels.get(depth).map_or(&[], |l| l.order.as_slice());
    let mut keyed = Vec::with_capacity(list.len());
    for n in list {
        let mut res_keys = Vec::new();
        for o in order {
            if let LevelSort::Resource(j, _) = o {
                let v = n
                    .totals
                    .get(*j)
                    .map(Acc::value)
                    .transpose()?
                    .unwrap_or(Value::Null);
                let t = ex.present(&v)?.to_string_lossy();
                res_keys.push((*j, SortKey::of(ex, &v, &t)?));
            }
        }
        keyed.push((res_keys, n));
    }
    let by_set =
        !gp.set_order.is_empty() && !order.iter().any(|o| matches!(o, LevelSort::Resource(..)));
    keyed.sort_by(|(ra, a), (rb, b)| {
        if by_set && a.rank != b.rank {
            return a.rank.cmp(&b.rank);
        }
        if gp.query_order && a.carried != b.carried {
            return a.carried.cmp(&b.carried);
        }
        for o in order {
            let (ord, desc) = match o {
                LevelSort::Field(i, desc) => match (a.sort.get(*i), b.sort.get(*i)) {
                    (Some(x), Some(y)) => (x.cmp(y), *desc),
                    _ => continue,
                },
                LevelSort::Resource(j, desc) => {
                    let find = |r: &[(usize, SortKey)]| {
                        r.iter().find(|(k, _)| k == j).map(|(_, s)| s.clone())
                    };
                    match (find(ra), find(rb)) {
                        (Some(x), Some(y)) => (x.cmp(&y), *desc),
                        _ => continue,
                    }
                }
            };
            if ord != std::cmp::Ordering::Equal {
                return if desc { ord.reverse() } else { ord };
            }
        }
        std::cmp::Ordering::Equal
    });
    for (_, mut n) in keyed {
        if !gp.detail_order.is_empty() {
            let by_set = !gp.set_order.is_empty();
            n.rows.sort_by(|(_, _, a, ra, _), (_, _, c, rc, _)| {
                if by_set && ra != rc {
                    return ra.cmp(rc);
                }
                for (j, &(_, desc)) in gp.detail_order.iter().enumerate() {
                    let ord = match (a.get(j), c.get(j)) {
                        (Some(x), Some(y)) => x.cmp(y),
                        _ => std::cmp::Ordering::Equal,
                    };
                    if ord != std::cmp::Ordering::Equal {
                        return if desc { ord.reverse() } else { ord };
                    }
                }
                std::cmp::Ordering::Equal
            });
        }
        if !gp.detail_filter.is_empty() {
            let mut kept = Vec::with_capacity(n.rows.len());
            for r in std::mem::take(&mut n.rows) {
                let mut ok = true;
                for (j, right) in &gp.detail_filter {
                    let v =
                        r.1.get(*j)
                            .map(Acc::value)
                            .transpose()?
                            .unwrap_or(Value::Null);
                    ok &= bsl_vm::ops::equal(&v, right);
                }
                if ok {
                    kept.push(r);
                }
            }
            n.rows = kept;
        }
        let mut totals = Vec::with_capacity(n.totals.len());
        let on = gp.res_on.get(depth);
        for (j, (acc, scale)) in n.totals.iter().zip(res_scales).enumerate() {
            totals.push(match on.and_then(|o| o.get(j)).copied().unwrap_or(true) {
                true => total_text(ex, acc, *scale, gp.resource_format(j))?,
                false => String::new(),
            });
        }
        let mut rows = Vec::with_capacity(n.rows.len());
        for (details, accs, _, _, looks) in n.rows {
            let mut resources = Vec::with_capacity(accs.len());
            for (j, (acc, scale)) in accs.iter().zip(res_scales).enumerate() {
                resources.push(match gp.res_detail.get(j).copied().unwrap_or(true) {
                    true => total_text(ex, acc, *scale, gp.resource_format(j))?,
                    false => String::new(),
                });
            }
            rows.push(DetailRow {
                details,
                resources,
                looks,
            });
        }
        let mut children = Vec::new();
        finish(ex, gp, res_scales, depth + 1, n.children, &mut children)?;
        out.push(GroupNode {
            texts: n.texts,
            totals,
            children,
            rows,
        });
    }
    Ok(())
}

struct Formats {
    header: Rc<sheet_doc::model::Format>,
    total_header: Rc<sheet_doc::model::Format>,
    total_label: Rc<sheet_doc::model::Format>,
    total_num: Rc<sheet_doc::model::Format>,
}

impl Formats {
    fn of(t: &crate::appearance::Template) -> Formats {
        use crate::appearance::{Cut, format};
        let head = t.area("TableHeader", 0);
        let overall = t.area("VerticalOverall", 1);
        Formats {
            header: format(
                head,
                &Cut {
                    placement: Some("Wrap"),
                    ..Cut::default()
                },
            ),
            total_header: format(head, &Cut::default()),
            total_label: format(overall, &Cut::default()),
            total_num: format(
                overall,
                &Cut {
                    right: true,
                    placement: Some("Block"),
                    ..Cut::default()
                },
            ),
        }
    }
}

struct Paint<'t> {
    fields: Option<&'t crate::appearance::Style>,
    resources: Option<crate::appearance::Style>,
}

impl<'t> Paint<'t> {
    fn new(t: &'t crate::appearance::Template, fields: &str, resources: &str, level: u32) -> Self {
        Paint {
            fields: t.area(fields, level),
            resources: t.resource(fields, resources, level),
        }
    }

    fn cell(
        &self,
        indent: Option<u32>,
        placement: Option<&'static str>,
    ) -> Rc<sheet_doc::model::Format> {
        crate::appearance::format(
            self.fields,
            &crate::appearance::Cut {
                placement,
                indent,
                ..Default::default()
            },
        )
    }

    fn field_number(
        &self,
        indent: Option<u32>,
        placement: Option<&'static str>,
    ) -> Rc<sheet_doc::model::Format> {
        crate::appearance::format(
            self.fields,
            &crate::appearance::Cut {
                right: true,
                placement,
                indent,
                ..Default::default()
            },
        )
    }

    fn number(&self) -> Rc<sheet_doc::model::Format> {
        self.field_number(None, Some("Block"))
    }

    fn total(&self) -> Rc<sheet_doc::model::Format> {
        crate::appearance::format(
            self.resources.as_ref(),
            &crate::appearance::Cut {
                right: true,
                placement: Some("Block"),
                ..Default::default()
            },
        )
    }

    fn blank(&self) -> Rc<sheet_doc::model::Format> {
        crate::appearance::format(self.resources.as_ref(), &crate::appearance::Cut::default())
    }
}

fn row_look(small: bool, indent: Option<u32>, placement: Option<&'static str>) -> Look {
    Look {
        small,
        placement,
        indent,
        ..Look::default()
    }
}

struct Out<'a> {
    sheet: Sheet,
    r: u32,
    width: usize,
    vgs: Vec<(u32, u32)>,
    depth_max: usize,
    c: &'a Computed,
    painted: Vec<u32>,
    numbered: usize,
}

impl Out<'_> {
    fn put(&mut self, col: usize, text: &str, fmt: &Rc<sheet_doc::model::Format>) {
        let cell = Cell {
            fmt: Some(Rc::clone(fmt)),
            text: vec![(String::new(), text.to_string())],
            ..Cell::default()
        };
        self.sheet
            .rows
            .entry(self.r)
            .or_default()
            .cells
            .insert(u32::try_from(col).unwrap_or(u32::MAX), cell);
    }

    fn merge_rest(&mut self, k: usize) {
        if k >= 1 && k < self.width {
            self.sheet.merges.push(Merge {
                row: Some(self.r),
                col: Some(u32::try_from(k - 1).unwrap_or(u32::MAX)),
                width: u32::try_from(self.width - k).unwrap_or(u32::MAX),
                height: 0,
            });
        }
    }

    fn merge_down(&mut self, col: usize, down: usize, right: usize) {
        if down > 0 || right > 0 {
            self.sheet.merges.push(Merge {
                row: Some(self.r),
                col: Some(u32::try_from(col).unwrap_or(u32::MAX)),
                width: u32::try_from(right).unwrap_or(u32::MAX),
                height: u32::try_from(down).unwrap_or(u32::MAX),
            });
        }
    }

    fn numbers(
        &mut self,
        values: &[String],
        fmt: &Rc<sheet_doc::model::Format>,
        on: Option<&[bool]>,
        blank: &Rc<sheet_doc::model::Format>,
    ) {
        for (j, v) in values.iter().enumerate() {
            let f = match on.and_then(|o| o.get(j)).copied().unwrap_or(true) {
                true => fmt,
                false => blank,
            };
            self.put(self.width + j, v, f);
        }
    }

    fn group(&mut self, gp: &GroupPlan, depth: usize, g: &GroupNode, nth: usize) {
        let levels = gp.levels.len();
        if levels == 0 {
            self.details(gp, 0, &g.rows);
            return;
        }
        let has_inner = depth + 1 < levels || gp.details.is_some();
        let small = has_inner && depth < 2;
        let indent = u32::try_from(2 * depth).unwrap_or(u32::MAX);
        let template = gp.level_template(depth);
        if template.is_some() {
            self.painted.push(self.r);
        }
        let (first, other, num, total, blank) = match template.as_deref() {
            Some(t) => {
                let level = if has_inner {
                    u32::try_from(depth + 1).unwrap_or(u32::MAX)
                } else {
                    0
                };
                let p = Paint::new(t, "GroupHeader", "ResourcesGroupHeader", level);
                (
                    p.cell(Some(indent), Some("Wrap")),
                    p.cell(None, Some("Wrap")),
                    p.number(),
                    p.total(),
                    p.blank(),
                )
            }
            None => {
                let num = format_of(&Look {
                    small,
                    right: true,
                    placement: Some("Block"),
                    ..Look::default()
                });
                (
                    format_of(&row_look(small, Some(indent), Some("Wrap"))),
                    format_of(&row_look(small, None, Some("Wrap"))),
                    num.clone(),
                    num,
                    format_of(&row_look(small, None, None)),
                )
            }
        };
        let is_num = self.c.level_is_num.get(depth).cloned().unwrap_or_default();
        let lead = gp.levels.get(depth).and_then(|l| l.lead);
        if let Some(serial) = lead {
            let n = match serial {
                Serial::InGroup => nth,
                Serial::All => {
                    self.numbered += 1;
                    self.numbered
                }
            };
            let f = format_of(&Look {
                small,
                right: true,
                placement: Some("Wrap"),
                ..Look::default()
            });
            self.put(0, &n.to_string(), &f);
        }
        let from = usize::from(lead.is_some());
        for (i, t) in g.texts.iter().enumerate() {
            let f = if is_num.get(i).copied().unwrap_or(false) {
                &num
            } else if i == 0 {
                &first
            } else {
                &other
            };
            self.put(from + i, t, f);
        }
        self.merge_rest(from + g.texts.len());
        self.numbers(
            &g.totals,
            &total,
            gp.res_on.get(depth).map(Vec::as_slice),
            &blank,
        );
        let at = self.r;
        self.r += 1;
        if depth + 1 < levels {
            for (i, ch) in g.children.iter().enumerate() {
                self.group(gp, depth + 1, ch, i + 1);
            }
        } else if gp.details.is_some() {
            self.details(gp, levels, &g.rows);
        }
        if self.r > at + 1 {
            self.vgs.push((at + 1, self.r - 1));
            self.depth_max = self.depth_max.max(depth + 1);
        }
    }

    fn details(&mut self, gp: &GroupPlan, levels: usize, rows: &[DetailRow]) {
        let fields = gp.details.as_ref().map_or(0, Vec::len);
        let indent = u32::try_from(2 * levels).unwrap_or(u32::MAX);
        let small = gp.one_row_by.is_empty();
        let template = gp.detail_template();
        if template.is_some() {
            self.painted
                .extend(self.r..self.r + u32::try_from(rows.len()).unwrap_or(0));
        }
        let (first, empty, other, num, serial, total, blank) = match template.as_deref() {
            Some(t) => {
                let p = match small {
                    true => Paint::new(t, "Detail", "ResourcesDetail", 0),
                    false => Paint::new(t, "GroupHeader", "ResourcesGroupHeader", 0),
                };
                (
                    p.cell(Some(indent), Some("Wrap")),
                    p.cell(Some(indent), None),
                    p.cell(None, Some("Wrap")),
                    p.field_number(None, Some("Block")),
                    p.field_number(Some(indent), Some("Wrap")),
                    p.total(),
                    p.blank(),
                )
            }
            None => {
                let num = format_of(&Look {
                    small,
                    right: true,
                    placement: Some("Block"),
                    ..Look::default()
                });
                (
                    format_of(&row_look(small, Some(indent), Some("Wrap"))),
                    format_of(&row_look(small, Some(indent), None)),
                    format_of(&row_look(small, None, Some("Wrap"))),
                    num.clone(),
                    format_of(&Look {
                        small,
                        right: true,
                        placement: Some("Wrap"),
                        indent: Some(indent),
                        ..Look::default()
                    }),
                    num,
                    format_of(&row_look(small, None, None)),
                )
            }
        };
        let serial_other = match template.as_deref() {
            Some(t) => {
                Paint::new(t, "Detail", "ResourcesDetail", 0).field_number(None, Some("Wrap"))
            }
            None => format_of(&Look {
                small,
                right: true,
                placement: Some("Wrap"),
                ..Look::default()
            }),
        };
        let is_serial: Vec<bool> = gp
            .details
            .iter()
            .flatten()
            .map(|c| c.serial.is_some())
            .collect();
        for row in rows {
            if fields == 0 {
                self.put(0, "", &empty);
            }
            for (i, t) in row.details.iter().enumerate() {
                let f = if is_serial.get(i).copied().unwrap_or(false) {
                    if i == 0 { &serial } else { &serial_other }
                } else if self.c.detail_is_num.get(i).copied().unwrap_or(false) {
                    &num
                } else if i == 0 {
                    &first
                } else {
                    &other
                };
                match colored_by(gp, i, &row.looks) {
                    Some(l) => self.put(i, t, &l.iter().fold(Rc::clone(f), |f, l| l.over(&f))),
                    None => self.put(i, t, f),
                }
            }
            self.merge_rest(fields.max(1));
            self.numbers(&row.resources, &total, Some(&gp.res_detail), &blank);
            self.r += 1;
        }
    }
}

fn colored_by<'g>(
    gp: &'g GroupPlan,
    i: usize,
    looks: &[usize],
) -> Option<Vec<&'g crate::looks::ItemLooks>> {
    let path = &gp.details.as_ref()?.get(i)?.path;
    let mine: Vec<_> = looks
        .iter()
        .filter_map(|l| gp.looks.get(*l))
        .filter(|l| l.shows(path))
        .collect();
    (!mine.is_empty()).then_some(mine)
}

pub(crate) fn head_lines(
    ex: &mut Execution,
    plan: &Plan,
) -> CallResult<Vec<(&'static str, String)>> {
    let mut head_lines: Vec<(&'static str, String)> = Vec::new();
    for (title, val) in &plan.data_params {
        let s = crate::output::shown(ex, val)?;
        let label = if head_lines.is_empty() {
            "Параметры:"
        } else {
            ""
        };
        head_lines.push((label, format!("{title}: {s}")));
    }
    for line in filter_lines(ex, &plan.filters)? {
        head_lines.push(("Отбор:", line));
    }
    Ok(head_lines)
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &Plan,
    gp: &GroupPlan,
    c: &Computed,
) -> CallResult<()> {
    let mut head_lines = head_lines(ex, plan)?;
    if gp.empty_filter {
        head_lines.push(("Отбор:", String::new()));
    }
    if gp.top_has_look() && (plan.title.is_some() || !head_lines.is_empty()) {
        return Err(no(
            "МакетОформления верхнего элемента структуры при заголовке или параметрах",
        ));
    }
    let head = match (plan.title.as_deref(), gp.template.as_deref()) {
        (title, Some(t)) if title.is_some() || !head_lines.is_empty() => {
            let mut sheet = Sheet::default();
            let font = t.area("Information", 0).and_then(|s| s.font.clone());
            let title_style = t.area("Title", 1).cloned().unwrap_or_default();
            let top = crate::output::head_block_styled(
                ex,
                &mut sheet,
                title,
                &head_lines,
                font.as_ref(),
                false,
                Some(&title_style),
            )?;
            Some((sheet, top))
        }
        (Some(title), None) => {
            let mut sheet = Sheet::default();
            let font = crate::appearance::Font {
                height: 10,
                ..crate::appearance::Font::default()
            };
            let top = crate::output::head_block(
                ex,
                &mut sheet,
                Some(title),
                &head_lines,
                Some(&font),
                false,
            )?;
            Some((sheet, top))
        }
        _ => None,
    };
    if !sheet_doc::set_sheet(doc, layout_under(gp, c, &head_lines, head, &mut 0)) {
        return Err(no("Вывести: не ТабличныйДокумент"));
    }
    Ok(())
}

pub(crate) fn layout_under(
    gp: &GroupPlan,
    c: &Computed,
    head_lines: &[(&str, String)],
    head: Option<(Sheet, u32)>,
    numbered: &mut usize,
) -> Sheet {
    let f = match gp.top_template() {
        Some(t) => Formats::of(&t),
        None => Formats {
            header: format_of(&Look {
                font: true,
                placement: Some("Wrap"),
                quick_change: true,
                ..Look::default()
            }),
            total_header: format_of(&Look {
                font: true,
                quick_change: true,
                ..Look::default()
            }),
            total_label: format_of(&Look {
                font: true,
                ..Look::default()
            }),
            total_num: format_of(&Look {
                font: true,
                right: true,
                placement: Some("Block"),
                ..Look::default()
            }),
        },
    };
    let plain = format_of(&row_look(true, Some(0), Some("Wrap")));
    let detail_fields = gp.details.as_ref().map_or(0, Vec::len);
    let width = gp
        .levels
        .iter()
        .map(Level::columns)
        .chain(std::iter::once(detail_fields))
        .max()
        .unwrap_or(0)
        .max(1);
    let headed = head.is_some();
    let (sheet, r) = head.unwrap_or_default();
    let mut o = Out {
        sheet,
        r,
        width,
        vgs: Vec::new(),
        depth_max: 0,
        c,
        painted: Vec::new(),
        numbered: *numbered,
    };

    if !headed && !head_lines.is_empty() {
        o.r += 1;
        for (label, text) in head_lines {
            o.put(0, label, &plain);
            o.put(1, text, &plain);
            o.r += 1;
        }
        o.r += 1;
    }

    let header_top = o.r;
    let none = Under::new();
    let mut blocks: Vec<Vec<(String, &Under)>> = gp
        .levels
        .iter()
        .map(|l| {
            let own: Vec<(String, &Under)> = if l.joined {
                let titles: Vec<&str> = l.fields.iter().map(|c| c.title.as_str()).collect();
                vec![(titles.join(", "), &none)]
            } else {
                l.fields
                    .iter()
                    .map(|c| (c.title.clone(), &c.under))
                    .collect()
            };
            let lead = l.lead.map(|s| (Serial::title(s).to_string(), &none));
            lead.into_iter().chain(own).collect()
        })
        .collect();
    if detail_fields > 0 {
        blocks.push(
            gp.details
                .iter()
                .flatten()
                .map(|c| (c.title.clone(), &c.under))
                .collect(),
        );
    }
    let resources: Vec<(&str, &Under)> = gp
        .resources
        .iter()
        .map(|c| (c.title.as_str(), &c.under))
        .collect();
    let resource_rows = folders::height(gp.resources.iter().map(|c| &c.under));
    let mut cells: Vec<folders::HeadCell> = Vec::new();
    let mut n_header = 0;
    let mut painted: Vec<(usize, usize, Rc<sheet_doc::model::Format>)> = Vec::new();
    for (k, b) in blocks.iter().enumerate() {
        let fields: Vec<(&str, &Under)> = b.iter().map(|(t, u)| (t.as_str(), *u)).collect();
        let rows = folders::height(b.iter().map(|(_, u)| *u)).max(1);
        for mut c in folders::header(&fields, rows) {
            if c.col + 1 == b.len() {
                c.right = width.saturating_sub(b.len());
            }
            c.row += n_header;
            if let Some(d) = gp.details.as_ref().filter(|_| k >= gp.levels.len())
                && let Some(field) = d.get(c.col)
                && c.row - n_header == field.under.len()
            {
                let looks = gp.looks.iter().filter(|l| l.heads(&field.path));
                let f = looks.fold(Rc::clone(&f.header), |f, l| l.colored(&f));
                painted.push((c.row, c.col, f));
            }
            cells.push(c);
        }
        n_header += rows;
    }
    if gp.table && n_header == 1 && !resources.is_empty() {
        n_header = 2;
        if let Some(c) = cells.first_mut() {
            c.down = 1;
        }
    }
    let mut total_cell = None;
    let of_resources = if gp.table {
        let above = n_header.saturating_sub(resource_rows);
        if let Some(more) = resources.len().checked_sub(1) {
            total_cell = Some((above.saturating_sub(1), more));
        }
        folders::header(&resources, resource_rows)
            .into_iter()
            .map(|c| folders::HeadCell {
                row: c.row + above,
                ..c
            })
            .collect()
    } else {
        folders::header(&resources, n_header)
    };
    cells.extend(of_resources.into_iter().map(|c| folders::HeadCell {
        col: c.col + width,
        ..c
    }));
    let merged = o.sheet.merges.len();
    if let Some((down, right)) = total_cell {
        o.put(width, "Итого", &f.total_header);
        o.merge_down(width, down, right);
    }
    for c in &cells {
        o.r = header_top + u32::try_from(c.row).unwrap_or(u32::MAX);
        let own = painted.iter().find(|(r, k, _)| (*r, *k) == (c.row, c.col));
        o.put(c.col, &c.text, own.map_or(&f.header, |(_, _, f)| f));
        o.merge_down(c.col, c.down, c.right);
    }
    let n_header = u32::try_from(n_header).unwrap_or(u32::MAX);
    o.r = header_top + n_header;
    if let Some(own) = o.sheet.merges.get_mut(merged..) {
        own.sort_by_key(|m| (m.row, m.col));
    }
    let fixed_rows = o.r;

    let grand = (!gp.resources.is_empty() && (gp.grand_row || gp.table))
        || ((gp.table || gp.rows_total) && gp.table_total);
    let top_painted = gp.top_template().is_some();
    let total_row = |o: &mut Out| {
        if top_painted {
            o.painted.push(o.r);
        }
        o.put(0, "Итого", &f.total_label);
        o.merge_rest(1);
        let totals = c.grand_totals.clone();
        o.numbers(&totals, &f.total_num, Some(&gp.res_grand), &f.total_label);
        o.r += 1;
    };
    if grand && gp.grand_at.begin {
        total_row(&mut o);
    }

    for (i, g) in c.groups.iter().enumerate() {
        o.group(gp, 0, g, i + 1);
    }
    *numbered = o.numbered;

    if grand && gp.grand_at.end {
        total_row(&mut o);
    }

    let Out {
        mut sheet,
        r,
        vgs,
        depth_max,
        painted,
        ..
    } = o;
    sheet.height = r;
    let total_cols = width + gp.resources.len();
    let head_face = match gp.top_template() {
        Some(t) => crate::appearance::face(t.area("TableHeader", 0)),
        None => Face::Arial10,
    };
    let mut columns = ColumnSet {
        size: u32::try_from(total_cols).unwrap_or(u32::MAX),
        ..ColumnSet::default()
    };
    for col_idx in 0..total_cols {
        let col = u32::try_from(col_idx).unwrap_or(u32::MAX);
        let mut w = 0;
        for (ri, row) in &sheet.rows {
            if row.columns_id.is_some() {
                continue;
            }
            let Some(cell) = row.cells.get(&col) else {
                continue;
            };
            let Some((_, t)) = cell.text.first() else {
                continue;
            };
            let merged = sheet
                .merges
                .iter()
                .any(|m| m.row == Some(*ri) && m.col == Some(col) && m.width > 0);
            if merged {
                continue;
            }
            let face = if *ri < n_header + header_top {
                title_width(head_face, t)
            } else if painted.contains(ri) {
                match cell_face(cell) {
                    Some(face) => text_width(face, t),
                    None => {
                        let a10 = text_width(Face::Arial10, t).max(1);
                        text_width(Face::Arial8, t) * text_width(Face::Arial10Bold, t) / a10
                    }
                }
            } else {
                text_width(Face::Arial8, t)
            };
            w = w.max(face);
        }
        let least = if col == 0 && gp.levels.iter().any(|l| l.lead.is_some()) {
            0
        } else {
            60
        };
        columns.items.insert(col, width_format(w.max(least)));
    }
    sheet.columns.push(columns);
    if !vgs.is_empty() {
        sheet.other.push((
            "vgLevels".to_string(),
            format!("<vgLevels>{depth_max}</vgLevels>"),
        ));
        for (b, e) in vgs_in_order(vgs) {
            let vg = if b == e {
                format!("<vg><b>{b}</b><g>Begin</g></vg>")
            } else {
                format!("<vg><b>{b}</b><e>{e}</e><g>Begin</g></vg>")
            };
            sheet.other.push(("vg".to_string(), vg));
        }
    }
    let fixed_rows = if gp.no_fix_top { 0 } else { fixed_rows };
    if let Some(c) = &gp.text_color {
        colored(&mut sheet, c);
    }
    let fixed_column = gp.table.then_some(header_top);
    sheet.other.push((
        "viewSettings".to_string(),
        view_settings_with(fixed_rows, fixed_column),
    ));
    sheet
}

fn cell_face(cell: &Cell) -> Option<Face> {
    use sheet_doc::model::FormatItem;
    let font = cell.fmt.as_ref().and_then(|f| {
        f.items.iter().find_map(|(n, i)| match i {
            FormatItem::Font(x) if n == "font" => Some(x.as_str()),
            _ => None,
        })
    });
    let bold = font.is_some_and(|x| x.contains("bold=\"true\""));
    match font {
        Some(x) if x.contains("height=\"10\"") && bold => Some(Face::Arial10Bold),
        Some(x) if x.contains("height=\"10\"") => Some(Face::Arial10),
        _ if bold => None,
        _ => Some(Face::Arial8),
    }
}

fn colored(sheet: &mut Sheet, color: &str) {
    use sheet_doc::model::{Format, FormatItem};
    let mut done: Vec<(*const Format, Rc<Format>)> = Vec::new();
    let mut paint = |f: &mut Option<Rc<Format>>| {
        let Some(old) = f.as_ref() else { return };
        let key = Rc::as_ptr(old);
        if let Some((_, n)) = done.iter().find(|(k, _)| *k == key) {
            *f = Some(n.clone());
            return;
        }
        let Some(at) = old.items.iter().position(|(n, _)| n == "verticalAlignment") else {
            return;
        };
        let mut items = old.items.clone();
        items.retain(|(n, _)| n != "textColor");
        items.insert(
            at + 1,
            (
                "textColor".to_string(),
                FormatItem::Raw(format!("<textColor>{color}</textColor>")),
            ),
        );
        let n = Rc::new(Format { items });
        done.push((key, n.clone()));
        *f = Some(n);
    };
    for row in sheet.rows.values_mut() {
        paint(&mut row.fmt);
        for cell in row.cells.values_mut() {
            paint(&mut cell.fmt);
        }
    }
}

pub(crate) fn view_settings_with(fixed_rows: u32, fixed_column: Option<u32>) -> String {
    let base = view_settings(fixed_rows);
    let Some(row) = fixed_column else {
        return base;
    };
    let column = match row {
        0 => "<fixedColumn>1</fixedColumn>".to_string(),
        r => format!("<fixedColumn>1</fixedColumn><fixedColumnRow>{r}</fixedColumnRow>"),
    };
    base.replacen("</blackAndWhite>", &format!("</blackAndWhite>{column}"), 1)
}

pub(crate) fn view_settings(fixed_rows: u32) -> String {
    let fixed = match fixed_rows {
        0 => String::new(),
        n => format!("<fixedRow>{n}</fixedRow>"),
    };
    format!(
        "<viewSettings><currentColumn>0</currentColumn><currentRow>0</currentRow><scale>100</scale>\
<showGrid>true</showGrid><showHeaders>true</showHeaders><showNames>false</showNames><showGroups>true</showGroups>\
<showGroupsText>true</showGroupsText><showPageBreaks>false</showPageBreaks><blackAndWhite>false</blackAndWhite>\
{fixed}<fixationPointColumn>0</fixationPointColumn>\
<fixationPointRow>0</fixationPointRow><topFixationPointColumn>0</topFixationPointColumn>\
<topFixationPointRow>0</topFixationPointRow><screenBeginPointColumn>0</screenBeginPointColumn>\
<screenBeginPointRow>0</screenBeginPointRow><showNamedRowsAndColumns>false</showNamedRowsAndColumns>\
<showNamedRowsAndColumnsText>false</showNamedRowsAndColumnsText><currentLanguage/>\
<showComments>false</showComments></viewSettings>"
    )
}

fn vgs_in_order(mut vgs: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    vgs.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    vgs
}

fn column_scale(
    ex: &mut Execution,
    result: &Value,
    columns: &Value,
    path: &str,
) -> CallResult<Option<u32>> {
    let col = ex.call_method(columns, "Найти", &mut [Arg::Val(Value::from(path))], true)?;
    if matches!(col, Value::Undefined) {
        return Ok(None);
    }
    let td = get(ex, &col, "ТипЗначения")?;
    let types = bsl_stdlib::type_description_of(&td)
        .map(|t| t.types().to_vec())
        .unwrap_or_default();
    if types.contains(&bsl_vm::TypeId::NUMBER) {
        Ok(Some(fraction_digits(ex, result, path)?))
    } else {
        Ok(None)
    }
}

fn total_text(
    ex: &mut Execution,
    acc: &Acc,
    scale: Option<u32>,
    format: Option<&str>,
) -> CallResult<String> {
    match (acc.value()?, format) {
        (v, Some(f)) => formatted(ex, &v, f),
        (v, None) => plain_total(ex, v, scale),
    }
}

fn formatted(ex: &mut Execution, v: &Value, f: &str) -> CallResult<String> {
    if matches!(v, Value::Null) {
        return Ok(String::new());
    }
    let shown = ex.call_global(
        "Формат",
        &mut [Arg::Val(v.clone()), Arg::Val(Value::from(f))],
    )?;
    Ok(ex.present(&shown)?.to_string_lossy())
}

fn plain_total(ex: &mut Execution, v: Value, scale: Option<u32>) -> CallResult<String> {
    match v {
        Value::Null => Ok(String::new()),
        v @ Value::Number(_) => match scale {
            Some(s) => format_value(ex, &v, Some(s)),
            None => number_text(ex, &v, Some("")),
        },
        v => Ok(ex.present(&v)?.to_string_lossy()),
    }
}

fn date_part(ex: &mut Execution, columns: &Value, path: &str) -> CallResult<Option<char>> {
    let col = ex.call_method(columns, "Найти", &mut [Arg::Val(Value::from(path))], true)?;
    if matches!(col, Value::Undefined) {
        return Ok(None);
    }
    let td = get(ex, &col, "ТипЗначения")?;
    let types = bsl_stdlib::type_description_of(&td)
        .map(|t| t.types().to_vec())
        .unwrap_or_default();
    if !types.contains(&bsl_vm::TypeId::DATE) {
        return Ok(None);
    }
    let q = get(ex, &td, "КвалификаторыДаты")?;
    Ok(match enum_name(&get(ex, &q, "ЧастиДаты")?) {
        Some("Date") => Some('D'),
        Some("Time") => Some('T'),
        _ => None,
    })
}

fn cell_text(
    ex: &mut Execution,
    v: &Value,
    scale: Option<u32>,
    part: Option<char>,
) -> CallResult<String> {
    match v {
        Value::Date(d) if *d == bsl_prim::BslDate::EMPTY => Ok(String::new()),
        Value::Date(_) if part.is_some() => {
            let f = format!("ДЛФ={}", part.unwrap_or('D'));
            let s = ex.call_global(
                "Формат",
                &mut [Arg::Val(v.clone()), Arg::Val(Value::from(f.as_str()))],
            )?;
            Ok(ex.present(&s)?.to_string_lossy())
        }
        Value::Number(_) => {
            let f = scale.filter(|s| *s > 0).map(|s| format!("ЧДЦ={s}"));
            number_text(ex, v, Some(f.as_deref().unwrap_or("")))
        }
        _ => format_value(ex, v, scale),
    }
}

fn format_value(ex: &mut Execution, v: &Value, scale: Option<u32>) -> CallResult<String> {
    match scale {
        Some(s) if matches!(v, Value::Number(_)) => {
            let f = (s > 0).then(|| format!("ЧДЦ={s}"));
            number_text(ex, v, f.as_deref())
        }
        _ => Ok(ex.present(v)?.to_string_lossy()),
    }
}
