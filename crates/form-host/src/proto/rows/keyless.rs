use super::*;
use crate::proto::dlist::keyless as list;

const OPENING: usize = 42;
const KEY: &str = "СтрокаДинамическогоСписка.ГруппировкаСтроки";
const ROW_KEY: &str = "4cd6d657-e62c-48ea-b49b-b0732e7994ac";

struct Rows {
    shape: Shape,
    key: RowField,
    key_fields: Vec<RowField>,
    several: bool,
    fields: Vec<RowField>,
    rows: Vec<Vec<(String, Value)>>,
}

fn field(
    cfg: &Configuration,
    id: u32,
    name: &str,
    td: &md_model::TypeDescription,
) -> Result<RowField, QueryError> {
    Ok(RowField {
        id,
        en: name.to_string(),
        ru: name.to_string(),
        pattern: pattern_of_type(cfg, td)?,
        service: false,
        column: Some(name.to_string()),
        cell: cell_of_type(cfg, td)?,
    })
}

fn columns_used(
    used: &[(String, u32)],
    columns: &[&str],
    needed: &[String],
) -> Result<Vec<(u32, usize)>, String> {
    let same = |a: &str, b: &str| bsl_prim::fold_name(a) == bsl_prim::fold_name(b);
    let mut out = Vec::with_capacity(used.len());
    let mut former: Vec<&str> = Vec::new();
    for (name, id) in used {
        match columns.iter().position(|c| same(c, name)) {
            Some(at) => out.push((*id, at)),
            None => former.push(name),
        }
    }
    let english = |c: &str| {
        c.char_indices().any(|(at, _)| {
            let (path, field) = c.split_at(at);
            super::super::rights::standard_attr_en(field)
                .is_some_and(|en| former.iter().any(|n| same(n, &format!("{path}{en}"))))
        })
    };
    let lost = (columns.iter().enumerate()).find(|(at, c)| {
        !former.is_empty()
            && !out.iter().any(|(_, of)| of == at)
            && (needed.iter().any(|n| same(n, c)) || english(c))
    });
    match lost {
        Some((_, c)) => Err(c.to_string()),
        None => Ok(out),
    }
}

fn read(
    app: &Application,
    ex: &mut Execution,
    l: &list::Source,
    value: &Value,
) -> Result<Rows, QueryError> {
    let cfg: &Configuration = &app.model().config;
    let code = |e: bsl_vm::Exception| QueryError::Code(super::super::exc_text(&e));
    let same = |a: &str, b: &str| bsl_prim::fold_name(a) == bsl_prim::fold_name(b);
    let result = list::result(ex, l, value)?;
    let columns = list::result_columns(ex, &result)?;
    let typed = |name: &str| {
        columns
            .iter()
            .find(|(c, _)| same(c, name))
            .ok_or_else(|| unobserved(format!("the field {name} of a list without a main table")))
    };
    let names: Vec<&str> = columns.iter().map(|(c, _)| c.as_str()).collect();
    let numbered = columns_used(&l.used, &names, &l.needed).map_err(|c| {
        unobserved(format!(
            "the number of the field {c} of a list without a main table"
        ))
    })?;
    let mut fields = Vec::with_capacity(numbered.len());
    for (id, at) in numbered {
        let (c, td) = &columns[at];
        fields.push(field(cfg, id, c, td)?);
    }
    fields.sort_by_key(|f| super::super::dlist::collation_key(&f.ru));
    let next = l.used.iter().map(|(_, id)| *id).max().unwrap_or(0) + 1;
    let key_fields = l
        .key_fields
        .iter()
        .map(|name| {
            let (c, td) = typed(name)?;
            field(cfg, next, c, td)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pattern = match key_fields.as_slice() {
        [] => vec![BinNode::List(vec![int(CODE_NUM)])],
        [one] if !l.several => one.pattern.clone(),
        _ => vec![BinNode::List(vec![int(CODE_REF), guid(ROW_KEY)?])],
    };
    let key = RowField {
        id: next,
        en: KEY.to_string(),
        ru: KEY.to_string(),
        pattern,
        service: true,
        column: None,
        cell: Cell::Num,
    };
    let selection = ex
        .call_method(&result, "Выбрать", &mut [], true)
        .map_err(code)?;
    let mut rows = Vec::new();
    while matches!(
        ex.call_method(&selection, "Следующий", &mut [], true)
            .map_err(code)?,
        Value::Bool(true)
    ) {
        let mut row = Vec::with_capacity(columns.len());
        for (c, _) in &columns {
            row.push((c.clone(), ex.get_member(&selection, c).map_err(code)?));
        }
        rows.push(row);
    }
    Ok(Rows {
        shape: Shape {
            tables: ref_tables(app),
            ..Shape::default()
        },
        key,
        key_fields,
        several: l.several,
        fields,
        rows,
    })
}

#[derive(Default)]
pub(super) struct Portion {
    pub(super) forward: Vec<usize>,
    pub(super) forward_ends: (bool, bool),
    pub(super) backward: Option<Vec<usize>>,
    pub(super) backward_ends: (bool, bool),
    pub(super) not_found: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Position {
    None,
    At(usize),
    Missing,
}

#[derive(Clone, Copy)]
pub(super) struct Reading {
    pub(super) page: usize,
    pub(super) size: usize,
    pub(super) forward: bool,
    pub(super) backward: bool,
    pub(super) with: bool,
    pub(super) auto: bool,
}

pub(super) fn portion(n: usize, at: Position, r: Reading) -> Portion {
    let (size, page) = (r.size, r.page);
    let from_end = || Portion {
        forward: (0..n).rev().take(size).collect(),
        forward_ends: (n < page, true),
        ..Portion::default()
    };
    let from_start = || Portion {
        forward: (0..n).take(size).collect(),
        forward_ends: (true, n < page),
        not_found: true,
        ..Portion::default()
    };
    let at = match at {
        Position::At(at) if at < n => at,
        Position::None if r.forward => return from_start(),
        Position::None => return from_end(),
        _ if r.auto => return from_start(),
        _ => return from_end(),
    };
    let after = |from: usize| (from..n).take(size).collect::<Vec<_>>();
    let before = |to: usize| (0..to).rev().take(size).collect::<Vec<_>>();
    let next = if r.with { at } else { at + 1 };
    if r.forward {
        let (forward, backward) = (after(next), before(at));
        Portion {
            forward_ends: (r.with && r.backward && at == 0, forward.len() < page),
            backward_ends: (backward.len() < page, false),
            forward,
            backward: r.backward.then_some(backward),
            not_found: true,
        }
    } else {
        let (forward, backward) = (before(if r.with { at + 1 } else { at }), after(at + 1));
        let last = r.backward && r.with && backward.is_empty();
        Portion {
            forward_ends: (forward.len() < page, last),
            backward_ends: (false, backward.len() < page),
            forward,
            backward: r.backward.then_some(backward),
            not_found: false,
        }
    }
}

impl Rows {
    fn place(&self, v: &str) -> Option<Position> {
        let Some(name) = self.key_fields.first().and_then(|f| f.column.as_deref()) else {
            let at = v.parse::<usize>().ok()?.checked_sub(1);
            return Some(match at.filter(|at| *at < self.rows.len()) {
                Some(at) => Position::At(at),
                None => Position::Missing,
            });
        };
        let id = brace::Guid::parse(v)?.to_string();
        for (at, row) in self.rows.iter().enumerate() {
            match col(row, name) {
                None | Some(Value::Undefined | Value::Null) => {}
                Some(value) => {
                    let r = as_ref(value)?;
                    if r.id.to_uuid().to_string().eq_ignore_ascii_case(&id) {
                        return Some(Position::At(at));
                    }
                }
            }
        }
        Some(Position::Missing)
    }

    fn key_cell(
        &self,
        ex: &mut Execution,
        cfg: &Configuration,
        at: usize,
    ) -> Result<RowNode, QueryError> {
        if self.key_fields.is_empty() {
            return Ok(RowNode::Node(BinNode::List(vec![
                int(CODE_NUM),
                int(at as i128 + 1),
            ])));
        }
        if !self.several
            && let Some(f) = self.key_fields.first()
        {
            return self.cell(ex, cfg, f, at);
        }
        let mut values = vec![RowNode::Node(int(self.key_fields.len() as i128))];
        for f in &self.key_fields {
            values.push(RowNode::Node(text(&f.ru)));
            values.push(self.cell(ex, cfg, f, at)?);
        }
        Ok(RowNode::List(vec![
            RowNode::Node(int(CODE_REF)),
            RowNode::Node(guid(ROW_KEY)?),
            RowNode::List(values),
        ]))
    }

    fn cell(
        &self,
        ex: &mut Execution,
        cfg: &Configuration,
        f: &RowField,
        at: usize,
    ) -> Result<RowNode, QueryError> {
        let row = self.rows.get(at).map(Vec::as_slice).unwrap_or_default();
        let v = f
            .column
            .as_deref()
            .and_then(|c| col(row, c))
            .cloned()
            .unwrap_or(Value::Undefined);
        plain_cell(ex, cfg, &self.shape, &f.cell, &v)
    }

    fn rows_data(
        &self,
        out: &mut String,
        ex: &mut Execution,
        cfg: &Configuration,
        at: &[usize],
    ) -> Result<(), QueryError> {
        if at.is_empty() {
            return Ok(());
        }
        let mut cells = vec![RowNode::Node(int(0)), RowNode::Node(int(at.len() as i128))];
        for &k in at {
            let mut row = vec![self.key_cell(ex, cfg, k)?];
            for f in &self.fields {
                row.push(self.cell(ex, cfg, f, k)?);
            }
            cells.push(RowNode::List(row));
        }
        leaf(
            out,
            "rowsData",
            &[],
            &base64_lines(&encode_rows(&RowNode::List(cells))?),
        );
        Ok(())
    }

    fn write(
        &self,
        out: &mut String,
        ex: &mut Execution,
        cfg: &Configuration,
        p: &Portion,
    ) -> Result<(), QueryError> {
        let ends = |(fif, lil): (bool, bool)| {
            [("fif", fif), ("lil", lil)]
                .into_iter()
                .filter(|(_, on)| *on)
                .map(|(n, _)| (n, "true"))
                .collect::<Vec<(&str, &str)>>()
        };
        let mut a = ends(p.forward_ends);
        a.push(("key", KEY));
        open(out, "forward", &a, false);
        leaf(out, "dataName", &[], "DynamicListRow");
        let described: Vec<RowField> = std::iter::once(&self.key)
            .chain(&self.fields)
            .cloned()
            .collect();
        let dd = descr_data_of(&described);
        leaf(out, "dataDescrData", &[], &base64_lines(&dd));
        leaf(out, "dataDescrDigest", &[], &descr_digest(&dd));
        self.rows_data(out, ex, cfg, &p.forward)?;
        end(out, "forward");
        match &p.backward {
            Some(at) => {
                open(out, "backward", &ends(p.backward_ends), false);
                self.rows_data(out, ex, cfg, at)?;
                end(out, "backward");
            }
            None => leaf(out, "backward", &[("intentionallyEmpty", "true")], ""),
        }
        let shown: Vec<Row> = p
            .forward
            .iter()
            .chain(p.backward.iter().flatten())
            .filter_map(|&k| self.rows.get(k))
            .map(|cells| Row {
                cells: cells.clone(),
                key: None,
                parent: None,
            })
            .collect();
        let shape = Shape {
            fields: self
                .fields
                .iter()
                .chain(&self.key_fields)
                .cloned()
                .collect(),
            ..Shape::default()
        };
        let mut items = Vec::new();
        column_refs(
            ex,
            cfg,
            &shape,
            &shown.iter().collect::<Vec<_>>(),
            &mut items,
        )?;
        write_sorted_refs(out, items);
        Ok(())
    }
}

pub(crate) fn write_dsfd(
    out: &mut String,
    app: &Application,
    ex: &mut Execution,
    l: &list::Source,
    value: &Value,
    table: i32,
) -> Result<(), QueryError> {
    appobj::present::forget_texts(ex);
    let rows = read(app, ex, l, value)?;
    let id = table.to_string();
    open(out, "dsfd", &[("id", &id)], false);
    open(
        out,
        "answer",
        &[
            (
                "xmlns:dl",
                "http://v8.1c.ru/8.2/managed-application/dynamic-list",
            ),
            ("level", "-1"),
            ("notFound", "true"),
        ],
        false,
    );
    let p = portion(
        rows.rows.len(),
        Position::None,
        Reading {
            page: OPENING,
            size: OPENING,
            forward: true,
            backward: false,
            with: false,
            auto: false,
        },
    );
    rows.write(out, ex, &app.model().config, &p)?;
    leaf(out, "normalizeKeys", &[], "false");
    out.push_str("</answer></dsfd>");
    Ok(())
}

pub(super) fn no_table() -> String {
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:UniversalListException\" \
clsid=\"eece8795-ccc9-4865-8779-0482cfe4a31e\" reason=\"14\">\
<descr {CORE}>Внутренняя ошибка динамического списка. Не найдена информация связанной таблицы</descr>\
<category {CORE}>00000000000000000000000000</category></exception>",
        super::super::xml::PROLOG
    )
}

pub(super) fn answer(
    app: &Application,
    ex: &mut Execution,
    l: &list::Source,
    value: &Value,
    ask: &ListAsk,
) -> Result<String, QueryError> {
    let refuse = |what: &str| {
        unobserved(format!(
            "dlist of a list with a query of its own without a main table: {what}"
        ))
    };
    if ask.search.is_some() || ask.ftext.is_some() {
        return Err(refuse("a search"));
    }
    if ask.level != -1
        || ask.parent.is_some()
        || ask.check_cp
        || !ask.sort_tuples.is_empty()
        || !(ask.forward || ask.backward)
    {
        return Err(refuse("the rows of a tree or of a group"));
    }
    let current = ask
        .after
        .as_deref()
        .or(ask.current.as_ref().map(|(_, v)| v.as_str()));
    if l.several && (current.is_some() || !ask.checks.is_empty()) {
        return Err(refuse("a position by its key"));
    }
    if ask.user_settings.iter().any(|p| p.items != 0)
        || ask.settings_filter.as_ref().is_some_and(|f| !f.is_empty())
        || ask.fixed_filter.as_ref().is_some_and(|f| !f.is_empty())
        || !ask.user_data_params.is_empty()
        || ask
            .settings_data_params
            .as_ref()
            .is_some_and(|p| !p.is_empty())
    {
        return Err(refuse("the settings the client changed"));
    }
    if let Some(fixed) = &ask.fixed_data_params {
        patch_list_data_params_slot(ex, value, super::super::dlist::DataParamSlot::Fixed, fixed)?;
    }
    let rows = read(app, ex, l, value)?;
    let by_number = l.key_fields.is_empty();
    let place = |v: &str| rows.place(v).ok_or_else(|| refuse("a position by its key"));
    let mut at = current.map(place).transpose()?.unwrap_or(Position::None);
    let mut backward = ask.backward;
    if current.is_none() && !by_number && !ask.checks.is_empty() {
        let Some((_, _, v)) = ask.checks.iter().find(|(tag, ..)| tag == "checkC") else {
            return Err(refuse("rows to check without the current one"));
        };
        at = place(v)?;
        backward = true;
    }
    let p = portion(
        rows.rows.len(),
        at,
        Reading {
            page: ask.page,
            size: ask.page,
            forward: ask.forward,
            backward,
            with: ask.include_current || current.is_none(),
            auto: ask.autopos || (ask.forward && current.is_none()),
        },
    );
    let mut out = String::from(super::super::xml::PROLOG);
    let shape = Shape {
        request_namespaces: ask.namespaces.clone(),
        ..Shape::default()
    };
    open_response(&mut out, &shape, "-1", p.not_found);
    rows.write(&mut out, ex, &app.model().config, &p)?;
    let mut checked = false;
    for (tag, ty, v) in &ask.checks {
        if matches!(place(v)?, Position::At(_)) {
            leaf(&mut out, tag, &[("xsi:type", ty)], v);
            checked |= tag == "checkC";
        }
    }
    if let (Position::At(at), true, false) = (at, by_number, checked) {
        leaf(
            &mut out,
            "checkC",
            &[("xsi:type", "xs:decimal")],
            &(at + 1).to_string(),
        );
    }
    leaf(&mut out, "normalizeKeys", &[], "false");
    out.push_str("</response>");
    Ok(out)
}

impl ListRef {
    pub(crate) fn of_query(
        form: brace::Guid,
        attr: &str,
        table: i32,
        restricted: bool,
        no_auto_fill: bool,
    ) -> ListRef {
        ListRef {
            cond: Vec::new(),
            probe_values: Vec::new(),
            no_auto_fill: std::cell::Cell::new(no_auto_fill),
            own_query: None,
            table,
            main: String::new(),
            used: Default::default(),
            hidden: Default::default(),
            closed: Default::default(),
            picture: false,
            manual: Some(ManualRef {
                form,
                attr: attr.to_string(),
                order: String::new(),
            }),
            appearance: Vec::new(),
            open_filter: Vec::new(),
            group_field: None,
            form,
            attr: attr.to_string(),
            dlp: String::new(),
            quick: Default::default(),
            restricted,
            user_order: Default::default(),
            user_parts: Default::default(),
            form_order: Default::default(),
            user_filter: Default::default(),
            settings_filter: Default::default(),
            user_given: Default::default(),
            composer_user: std::cell::RefCell::new(Ok(None)),
            user_settings_xml: Default::default(),
            variant_xml: Default::default(),
            sent_settings: Default::default(),
            not_applied: Default::default(),
            refused_at: Default::default(),
            written: Default::default(),
            sent_version: Default::default(),
            from_pool: false,
            chars: Vec::new(),
            code_query: Default::default(),
            compared: Default::default(),
            compared_unknown: Default::default(),
            described: Vec::new(),
            opened_flat: false,
            opened_tree: false,
        }
    }
}
