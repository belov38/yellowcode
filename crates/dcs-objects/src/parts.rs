use bsl_vm::{CallResult, Cause, Execution, HostError, Value};
use sheet_doc::model::{Cell, ColumnSet, Format, FormatItem, Row, Sheet};
use std::rc::Rc;

use crate::compose::{
    self, OrderItem, Plan, elements, fold, get, is, items_of, no, order_items_of, text, title_of,
    used,
};
use crate::field::{Kind, path_of};

pub(crate) struct Item {
    pub set: Value,
    pub item: Value,
    foreign: Vec<String>,
    pub shared: Vec<String>,
}

impl Item {
    pub(crate) fn foreign(&self, path: &str) -> bool {
        let head = path.split_once('.').map_or(path, |(h, _)| h);
        [path, head].iter().any(|p| self.foreign.contains(&fold(p)))
    }
}

#[derive(Debug)]
pub(crate) struct Part {
    pub title: Option<String>,
    pub plan: Plan,
}

#[derive(Default)]
struct Used {
    groups: Vec<String>,
    rest: Vec<String>,
}

fn paths_of(ex: &mut Execution, owner: &Value) -> CallResult<Vec<String>> {
    let fields = crate::folders::chosen(ex, owner)?;
    Ok(fields.into_iter().map(|c| c.path).collect())
}

fn collect(ex: &mut Execution, item: &Value, out: &mut Used) -> CallResult<()> {
    for g in elements(ex, item, "ПоляГруппировки")? {
        if used(ex, &g)? && is(&g, "DataCompositionGroupField") {
            out.groups
                .push(path_of(&get(ex, &g, "Поле")?, Kind::Field).unwrap_or_default());
        }
    }
    out.rest.extend(paths_of(ex, item)?);
    for o in order_items_of(ex, item, "Порядок")? {
        if let OrderItem::Field(p, _) = o {
            out.rest.push(p);
        }
    }
    for i in items_of(ex, item, "Структура")? {
        if used(ex, &i)? {
            collect(ex, &i, out)?;
        }
    }
    Ok(())
}

fn shows_top(ex: &mut Execution, item: &Value) -> CallResult<bool> {
    let below = match is(item, "DataCompositionTable") {
        true => "Строки",
        false => "Структура",
    };
    let table = below == "Строки";
    if !table {
        let mut grouped = false;
        for g in elements(ex, item, "ПоляГруппировки")? {
            grouped |= used(ex, &g)?;
        }
        if !grouped {
            let kind = crate::compose::selected_kind(ex, item)?;
            let mut auto = kind != crate::compose::Selection::Fields;
            for s in elements(ex, item, "Выбор")? {
                auto |= used(ex, &s)? && is(&s, "DataCompositionAutoSelectedField");
            }
            return Ok(auto);
        }
    }
    for i in items_of(ex, item, below)? {
        if used(ex, &i)? && shows_top(ex, &i)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn not_linked() -> bsl_vm::CallError {
    let cause = HostError::text(
        "Использование полей из не связанных наборов данных не допустимо",
        "Use of fields from unlinked data sets is not allowed",
    );
    HostError::text("Ошибка компоновки макета", "Error in template composition")
        .caused_by(Cause::Host(Box::new(cause)))
        .into()
}

pub(crate) fn plan(
    ex: &mut Execution,
    schema: &Value,
    settings: &Value,
) -> CallResult<Option<Plan>> {
    let sets = items_of(ex, schema, "НаборыДанных")?;
    if sets.is_empty()
        || !sets
            .iter()
            .all(|s| is(s, "DataCompositionSchemaDataSetQuery"))
    {
        return Ok(None);
    }
    let mut items = Vec::new();
    for item in items_of(ex, settings, "Структура")? {
        if !used(ex, &item)? {
            continue;
        }
        if !crate::group::is_rows_table(ex, &item)? && !crate::group::is_group_tree(ex, &item)? {
            return Ok(None);
        }
        items.push(item);
    }
    let mut titles = Vec::new();
    for item in &items {
        titles.push(title_of(ex, item, false)?);
    }
    if items.is_empty() || items.len() == 1 && sets.len() == 1 && titles.iter().all(Option::is_none)
    {
        return Ok(None);
    }
    if sets.len() > 1 {
        if crate::node::rc_of(schema).is_none_or(|n| n.prop_value(crate::xml::LINKS).is_some()) {
            return Ok(None);
        }
    }
    let mut paths: Vec<Vec<String>> = Vec::new();
    let mut idle: Vec<Vec<String>> = Vec::new();
    for s in &sets {
        let (mut own, mut off, mut named) = (Vec::new(), Vec::new(), Vec::new());
        let columns = match sets.len() {
            1 => None,
            _ if !matches!(
                get(ex, s, "АвтоЗаполнениеДоступныхПолей")?,
                Value::Bool(true)
            ) =>
            {
                None
            }
            _ => {
                let query = text(ex, s, "Запрос")?;
                compose::column_names(ex, &query)
            }
        };
        for f in items_of(ex, s, "Поля")? {
            let path = fold(&text(ex, &f, "ПутьКДанным")?);
            let field = fold(&text(ex, &f, "Поле")?);
            if columns
                .as_ref()
                .is_some_and(|c| !c.iter().any(|n| fold(n) == field))
            {
                off.push(path.clone());
            }
            own.push(path);
            named.push(field);
        }
        for c in columns.iter().flatten().map(|c| fold(c)) {
            if !named.contains(&c) && !own.contains(&c) {
                own.push(c);
            }
        }
        paths.push(own);
        idle.push(off);
    }
    let live = |i: usize, p: &String| {
        paths.get(i).is_some_and(|own| own.contains(p))
            && !idle.get(i).is_some_and(|off| off.contains(p))
    };
    let unknown: Vec<String> = idle
        .iter()
        .flatten()
        .filter(|p| !(0..paths.len()).any(|j| live(j, p)))
        .cloned()
        .collect();
    let mut paths: Vec<Vec<String>> = paths
        .iter()
        .enumerate()
        .map(|(i, own)| {
            let left = |p: &&String| live(i, p) || unknown.contains(p);
            own.iter().filter(left).cloned().collect()
        })
        .collect();
    let mut loose: Vec<(String, String)> = Vec::new();
    if sets.len() > 1 {
        for c in items_of(ex, schema, "ВычисляемыеПоля")? {
            let path = fold(&text(ex, &c, "ПутьКДанным")?);
            let expr = text(ex, &c, "Выражение")?;
            let expr = crate::calc::prepared(ex, &expr)?;
            let has = |p: &Vec<String>, n: &str| p.contains(&fold(n));
            let named = crate::calc::fields_of(&expr, &|n| paths.iter().any(|p| has(p, n)));
            let several = "над несколькими наборами данных".to_string();
            let at = match named {
                Ok(n) if n.is_empty() => Err("без полей набора данных".to_string()),
                Ok(n) => {
                    let of: Vec<usize> = (0..paths.len())
                        .filter(|&i| paths.get(i).is_some_and(|p| n.iter().any(|f| has(p, f))))
                        .collect();
                    match of.as_slice() {
                        [i] => Ok(*i),
                        _ => Err(several.clone()),
                    }
                }
                Err(why) => Err(why),
            };
            match at {
                Ok(i) if !loose.iter().any(|(p, _)| *p == path) => {
                    if let Some(p) = paths.get_mut(i) {
                        p.push(path);
                    }
                }
                Ok(_) => loose.push((path, several)),
                Err(why) => loose.push((path, why)),
            }
        }
    }
    let of = |path: &str| -> Vec<usize> {
        let whole = fold(path);
        let head = fold(path.split_once('.').map_or(path, |(h, _)| h));
        (0..paths.len())
            .filter(|&i| {
                paths
                    .get(i)
                    .is_some_and(|p| p.contains(&whole) || p.contains(&head))
            })
            .collect()
    };
    let top = paths_of(ex, settings)?;
    let mut totals = Vec::new();
    for t in items_of(ex, schema, "ПоляИтога")? {
        totals.push(fold(&text(ex, &t, "ПутьКДанным")?));
    }
    let mut found = Vec::new();
    for (item, title) in items.into_iter().zip(titles) {
        let mut fields = Used::default();
        if is(&item, "DataCompositionTable") {
            fields.rest.extend(paths_of(ex, &item)?);
            for row in items_of(ex, &item, "Строки")? {
                collect(ex, &row, &mut fields)?;
            }
        } else {
            collect(ex, &item, &mut fields)?;
        }
        let own = is(&item, "DataCompositionTable")
            && crate::compose::selected_kind(ex, &item)? == crate::compose::Selection::Fields;
        if !own {
            let all = shows_top(ex, &item)?;
            fields.rest.extend(
                top.iter()
                    .filter(|p| all || totals.contains(&fold(p)))
                    .cloned(),
            );
        }
        if let Some((p, why)) = fields.groups.iter().chain(&fields.rest).find_map(|p| {
            let (_, why) = loose.iter().find(|(l, _)| *l == fold(p))?;
            Some((p, why))
        }) {
            return Err(no(&format!("вычисляемое поле {p}: {why}")));
        }
        if let Some(p) = fields.groups.iter().find(|p| unknown.contains(&fold(p))) {
            return Err(no(&format!(
                "группировка по полю {p}, которого не выбирает ни один набор данных"
            )));
        }
        let mut at = None;
        for p in &fields.groups {
            match of(p).as_slice() {
                [] => {}
                [i] => match at {
                    None => at = Some(*i),
                    Some(a) if a == *i => {}
                    Some(_) => return Err(no("группировки одного элемента над разными наборами")),
                },
                _ => return Err(not_linked()),
            }
        }
        if at.is_none() && fields.groups.is_empty() {
            let mut own = fields.rest.iter().filter_map(|p| of(p).first().copied());
            at = own.next().filter(|i| own.all(|j| j == *i));
        }
        let at = match (at, sets.len()) {
            (Some(i), _) => i,
            (None, 1) => 0,
            _ => return Err(no("элемент структуры без поля набора данных")),
        };
        if fields
            .rest
            .iter()
            .any(|p| of(p).first().is_some_and(|i| *i != at))
        {
            return Err(no("поля нескольких наборов данных в одном элементе"));
        }
        found.push((item, title, at, fields.groups));
    }
    let mut parts = Vec::new();
    for (n, (item, title, at, _)) in found.iter().enumerate() {
        let at = *at;
        let shared = found
            .iter()
            .enumerate()
            .filter(|(m, f)| *m != n && f.2 == at)
            .flat_map(|(_, f)| f.3.iter().cloned())
            .collect();
        let mine = paths.get(at).cloned().unwrap_or_default();
        let foreign = paths
            .iter()
            .flatten()
            .filter(|p| !mine.contains(p))
            .cloned()
            .collect();
        let Some(set) = sets.get(at).cloned() else {
            return Err(no("набор данных элемента структуры"));
        };
        let one = Item {
            set,
            item: item.clone(),
            foreign,
            shared,
        };
        let plan = crate::compose::plan(ex, schema, settings, Some(&one))?;
        let Some(g) = &plan.group else {
            return Err(no("элемент структуры не дерево группировок"));
        };
        if g.template.is_some() || g.top_has_look() {
            return Err(no("МакетОформления над несколькими элементами структуры"));
        }
        parts.push(Part {
            title: title.clone(),
            plan,
        });
    }
    let mut filters: Vec<crate::compose::FilterPlan> = Vec::new();
    for p in &parts {
        let own: Vec<crate::compose::FilterPlan> = p
            .plan
            .filters
            .iter()
            .filter(|f| !f.of_level)
            .cloned()
            .collect();
        if own.is_empty() {
            continue;
        }
        let same = filters.len() == own.len()
            && filters
                .iter()
                .zip(&own)
                .all(|(a, b)| fold(&a.path) == fold(&b.path));
        if filters.is_empty() {
            filters = own;
        } else if !same {
            return Err(no("отбор настроек по разным наборам данных"));
        }
    }
    let mut asked = 0;
    for f in elements(ex, settings, "Отбор")? {
        asked += usize::from(used(ex, &f)?);
    }
    if asked != filters.len() {
        return Err(no("отбор настроек по набору данных вне макета"));
    }
    let data_params = parts
        .first()
        .map(|p| p.plan.data_params.clone())
        .unwrap_or_default();
    let title = crate::compose::settings_title(ex, settings)?;
    Ok(Some(Plan {
        query: String::new(),
        params: Vec::new(),
        resources: Vec::new(),
        charts: Vec::new(),
        data_params,
        vc: false,
        set_name: None,
        records: None,
        table: None,
        detail: None,
        pivot: None,
        grid: None,
        hier: None,
        group: None,
        filters,
        no_sets: false,
        exec: None,
        title,
        parts,
    }))
}

pub(crate) fn compute(
    ex: &mut Execution,
    parts: &[Part],
) -> CallResult<Vec<crate::group::Computed>> {
    let mut out = Vec::new();
    let mut numbered = 0;
    for p in parts {
        let g = p
            .plan
            .group
            .as_ref()
            .ok_or_else(|| no("элемент структуры не дерево группировок"))?;
        let mut c = crate::group::compute(ex, &p.plan, g)?;
        numbered = crate::group::number_on(g, &mut c, numbered);
        out.push(c);
    }
    Ok(out)
}

fn raw(n: &str, v: &str) -> (String, FormatItem) {
    (n.to_string(), FormatItem::Raw(format!("<{n}>{v}</{n}>")))
}

struct Stack {
    sheet: Sheet,
    r: u32,
}

impl Stack {
    fn next_id(&self, ex: &mut Execution) -> CallResult<Option<String>> {
        if self.sheet.columns.is_empty() {
            return Ok(None);
        }
        crate::table::columns_id(ex).map(Some)
    }

    fn line(&mut self, id: &Option<String>, fmt: &Rc<Format>, s: &str, tall: bool) {
        let mut row = Row {
            columns_id: id.clone(),
            fmt: tall.then(|| {
                Rc::new(Format {
                    items: vec![raw("height", "40")],
                })
            }),
            ..Row::default()
        };
        row.cells.insert(
            0,
            Cell {
                fmt: Some(fmt.clone()),
                text: vec![(String::new(), s.to_string())],
                ..Cell::default()
            },
        );
        self.sheet.rows.insert(self.r, row);
        self.r += 1;
    }

    fn single(&mut self, id: Option<String>, width: Option<u32>) {
        let mut set = ColumnSet {
            id,
            size: 1,
            ..ColumnSet::default()
        };
        if let Some(w) = width {
            set.items.insert(0, crate::table::width_format(w));
        }
        self.sheet.columns.push(set);
    }

    fn gap(&mut self, ex: &mut Execution) -> CallResult<()> {
        let id = self.next_id(ex)?;
        let top = Rc::new(Format {
            items: vec![raw("verticalAlignment", "Top")],
        });
        self.line(&id, &top, "", true);
        self.single(id, None);
        Ok(())
    }

    fn title(
        &mut self,
        ex: &mut Execution,
        title: &str,
        template: Option<&crate::appearance::Template>,
    ) -> CallResult<()> {
        let id = self.next_id(ex)?;
        let font = crate::appearance::Font {
            height: 16,
            bold: true,
            ..crate::appearance::Font::default()
        };
        let style = template.map(|t| t.area("Title", 2).cloned().unwrap_or_default());
        let font = match &style {
            None => Some(&font),
            Some(s) => s.font.as_ref(),
        };
        let mut items: Vec<_> = font
            .map(|f| ("font".to_string(), FormatItem::Font(f.xml())))
            .into_iter()
            .collect();
        items.push(raw("verticalAlignment", "Top"));
        if let Some(c) = style.as_ref().and_then(|s| s.text.as_deref()) {
            items.push(raw("textColor", c));
        }
        let fmt = Rc::new(Format { items });
        self.line(&id, &fmt, title, false);
        self.line(&id, &fmt, "", true);
        let width = (!title.is_empty()).then(|| crate::output::title_width(title) * 16 / 18);
        self.single(id, width);
        if crate::compose::before(ex.env().compat(), (8, 3, 12)) {
            self.gap(ex)?;
        }
        Ok(())
    }

    fn body(&mut self, ex: &mut Execution, body: Sheet) -> CallResult<()> {
        let id = self.next_id(ex)?;
        let at = self.r;
        for mut set in body.columns {
            set.id = id.clone();
            self.sheet.columns.push(set);
        }
        for (r, mut row) in body.rows {
            row.columns_id = id.clone();
            self.sheet.rows.insert(at + r, row);
        }
        for mut m in body.merges {
            m.row = m.row.map(|r| r + at);
            self.sheet.merges.push(m);
        }
        for (name, xml) in body.other {
            match name.as_str() {
                "vg" => self.sheet.other.push((name, shifted(&xml, at)?)),
                "vgLevels" | "viewSettings" | "savedPicturesDensity" => {}
                _ => return Err(no(&format!("часть листа {name}"))),
            }
        }
        self.r = at + body.height;
        Ok(())
    }
}

fn shifted(xml: &str, by: u32) -> CallResult<String> {
    let mut out = xml.to_string();
    for tag in ["b", "e"] {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let Some((head, rest)) = out.split_once(&open) else {
            continue;
        };
        let Some((n, tail)) = rest.split_once(&close) else {
            continue;
        };
        let n: u32 = n.parse().map_err(|_| no("группа строк листа"))?;
        out = format!("{head}{open}{}{close}{tail}", n + by);
    }
    Ok(out)
}

pub(crate) fn write(
    ex: &mut Execution,
    doc: &Value,
    plan: &Plan,
    computed: &[crate::group::Computed],
) -> CallResult<()> {
    let mut stack = Stack {
        sheet: Sheet::default(),
        r: 0,
    };
    let lines = crate::group::head_lines(ex, plan)?;
    let font = crate::appearance::Font {
        height: 10,
        ..crate::appearance::Font::default()
    };
    stack.r = crate::output::head_block(
        ex,
        &mut stack.sheet,
        plan.title.as_deref(),
        &lines,
        Some(&font),
        true,
    )?;
    if !lines.is_empty() {
        let first = if plan.title.is_some() { 3 } else { 1 };
        let last = first + u32::try_from(lines.len()).unwrap_or(1) - 1;
        let id = stack
            .sheet
            .rows
            .get(&first)
            .and_then(|r| r.columns_id.clone())
            .unwrap_or_default();
        let end = if last > first {
            format!("<e>{last}</e>")
        } else {
            String::new()
        };
        stack.sheet.other.push((
            "vg".to_string(),
            format!("<vg><columnsID>{id}</columnsID><b>{first}</b>{end}<g>Begin</g></vg>"),
        ));
    }
    let mut fixed = Vec::new();
    let mut levels = 0u32;
    let mut numbered = 0;
    for (i, (part, c)) in plan.parts.iter().zip(computed).enumerate() {
        let Some(g) = &part.plan.group else {
            return Err(no("элемент структуры не дерево группировок"));
        };
        if i > 0 {
            stack.gap(ex)?;
        }
        if let Some(t) = &part.title {
            stack.title(ex, t, g.table_template().as_deref())?;
        }
        let body = crate::group::layout_under(g, c, &[], None, &mut numbered);
        let own = body
            .other
            .iter()
            .find(|(n, _)| n == "viewSettings")
            .and_then(|(_, x)| x.split_once("<fixedRow>")?.1.split_once("</fixedRow>"))
            .and_then(|(n, _)| n.parse::<u32>().ok())
            .unwrap_or(0);
        if own > 0 {
            fixed.push(stack.r + own);
        }
        levels = levels.max(
            body.other
                .iter()
                .find(|(n, _)| n == "vgLevels")
                .and_then(|(_, x)| x.split_once("<vgLevels>")?.1.split_once("</vgLevels>"))
                .and_then(|(n, _)| n.parse::<u32>().ok())
                .unwrap_or(0),
        );
        let shell = (body.composed, body.default_format.clone());
        stack.body(ex, body)?;
        (stack.sheet.composed, stack.sheet.default_format) = shell;
    }
    let mut sheet = stack.sheet;
    sheet.height = stack.r;
    if sheet.other.iter().any(|(n, _)| n == "vg") {
        sheet.other.retain(|(n, _)| n != "vgLevels");
        sheet.other.insert(
            0,
            (
                "vgLevels".to_string(),
                format!("<vgLevels>{}</vgLevels>", levels.max(1)),
            ),
        );
    }
    let rows = match fixed.as_slice() {
        [n] => *n,
        _ => 0,
    };
    sheet.other.push((
        "viewSettings".to_string(),
        crate::group::view_settings(rows),
    ));
    sheet.other.push((
        "savedPicturesDensity".to_string(),
        "<savedPicturesDensity>High</savedPicturesDensity>".to_string(),
    ));
    if !sheet_doc::set_sheet(doc, sheet) {
        return Err(no("Вывести: не ТабличныйДокумент"));
    }
    Ok(())
}
