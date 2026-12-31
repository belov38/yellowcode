use super::*;

pub(crate) fn is_keyless(attr: &ListAttr) -> bool {
    attr.manual_query && attr.main_table.is_none()
}

fn query_params(
    ex: &mut bsl_vm::Execution,
    batch: &str,
) -> Result<Vec<(String, md_model::TypeDescription, bsl_vm::Value)>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::super::exc_text(&e));
    let q = ex
        .construct_by_name(
            "Запрос",
            &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(batch))],
        )
        .map_err(code)?;
    let found = ex
        .call_method(&q, "НайтиПараметры", &mut [], true)
        .map_err(code)?;
    let n = count(ex, &found)?;
    let mut out = Vec::new();
    for i in 0..n {
        let p = ex
            .index_get(&found, &bsl_vm::Value::from(i as i64))
            .map_err(code)?;
        let bsl_vm::Value::String(name) = ex.get_member(&p, "Имя").map_err(code)? else {
            continue;
        };
        let vm_ty = ex.get_member(&p, "ТипЗначения").map_err(code)?;
        let ty = md_type(ex, &vm_ty)?;
        let empty = ex
            .call_method(&vm_ty, "ПривестиЗначение", &mut [], true)
            .map_err(code)?;
        out.push((name.to_string_lossy(), ty, empty));
    }
    out.sort_by_key(|(n, _, _)| collation_key(n));
    Ok(out)
}

fn count(ex: &mut bsl_vm::Execution, v: &bsl_vm::Value) -> Result<usize, QueryError> {
    match ex
        .call_method(v, "Количество", &mut [], true)
        .map_err(|e| QueryError::Code(super::super::exc_text(&e)))?
    {
        bsl_vm::Value::Number(n) => Ok(n.to_string().parse::<usize>().unwrap_or(0)),
        _ => Ok(0),
    }
}

pub(crate) fn parameter_not_set(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
    list: &bsl_vm::Value,
) -> Result<bool, QueryError> {
    let params = query_params(ex, attr.query_text.as_deref().unwrap_or_default())?;
    let names: Vec<&str> = params.iter().map(|(n, _, _)| n.as_str()).collect();
    let set = set_values(ex, list, &names)?;
    let kept = |n: &str| {
        attr.schema_params
            .iter()
            .any(|p| same_word(&p.name, n) && (p.use_restriction || p.always))
    };
    Ok(names
        .iter()
        .any(|n| !kept(n) && !set.iter().any(|(s, _)| same_word(s, n))))
}

pub(crate) fn columns(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
) -> Result<Vec<(String, md_model::TypeDescription)>, QueryError> {
    let batch = attr.query_text.clone().unwrap_or_default();
    let values: Vec<(String, bsl_vm::Value)> = query_params(ex, &batch)?
        .into_iter()
        .map(|(n, _, v)| (n, v))
        .collect();
    let cols = query_columns(ex, &batch, &values, false)?;
    columns_of(ex, &cols)
}

pub(crate) fn nothing_open(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
) -> Result<bool, QueryError> {
    let closed =
        super::super::closed_columns::closed(ex, attr.query_text.as_deref().unwrap_or_default())?;
    if closed.is_empty() {
        return Ok(false);
    }
    Ok(columns(ex, attr)?.iter().all(|(n, _)| closed.has(None, n)))
}

pub(crate) fn result_columns(
    ex: &mut bsl_vm::Execution,
    result: &bsl_vm::Value,
) -> Result<Vec<(String, md_model::TypeDescription)>, QueryError> {
    let cols = ex
        .get_member(result, "Колонки")
        .map_err(|e| QueryError::Code(super::super::exc_text(&e)))?;
    columns_of(ex, &cols)
}

fn columns_of(
    ex: &mut bsl_vm::Execution,
    cols: &bsl_vm::Value,
) -> Result<Vec<(String, md_model::TypeDescription)>, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::super::exc_text(&e));
    let n = count(ex, cols)?;
    let mut out = Vec::new();
    for i in 0..n {
        let c = ex
            .call_method(
                cols,
                "Получить",
                &mut [bsl_vm::Arg::Val(bsl_vm::Value::from(i as i64))],
                true,
            )
            .map_err(code)?;
        let bsl_vm::Value::String(name) = ex.get_member(&c, "Имя").map_err(code)? else {
            continue;
        };
        let ty = ex.get_member(&c, "ТипЗначения").map_err(code)?;
        out.push((name.to_string_lossy(), md_type(ex, &ty)?));
    }
    Ok(out)
}

fn computed_map(
    ex: &mut bsl_vm::Execution,
    items: &[form_model::Item],
    attr: &ListAttr,
    form_text: &str,
    name: &str,
) -> Result<Option<Vec<(String, u32)>>, QueryError> {
    if super::super::rows::row_picture_path(form_text, name).is_none() {
        return Ok(None);
    }
    let columns = columns(ex, attr)?;
    let Ok(mut fields) = shown_columns(items, name, &columns) else {
        return Ok(None);
    };
    for f in &attr.use_always {
        let c = (columns.iter().find(|(c, _)| same_word(c, f))).map_or(f, |(c, _)| c);
        if !fields.contains(c) {
            fields.push(c.clone());
        }
    }
    Ok(Some(fields.into_iter().zip(2..).collect()))
}

pub(crate) struct Source {
    attr: ListAttr,
    pub(crate) used: Vec<(String, u32)>,
    pub(crate) key_fields: Vec<String>,
    pub(crate) several: bool,
    pub(crate) needed: Vec<String>,
}

pub(crate) fn source(
    ex: &mut bsl_vm::Execution,
    items: &[form_model::Item],
    form_text: &str,
    name: &str,
    stored: Option<Vec<(String, u32)>>,
    value: &bsl_vm::Value,
) -> Result<Source, QueryError> {
    let refuse = |what: &str| {
        unobserved(format!(
            "the rows of a dynamic list with a query of its own without a main table ({name}): {what}"
        ))
    };
    let attr = list_attr(form_text, name);
    if !plain_settings(&attr) || code_settings(ex, &attr, value)? {
        return Err(refuse("its settings"));
    }
    let used = match stored {
        Some(map) => Some(map),
        None => computed_map(ex, items, &attr, form_text, name)?,
    }
    .ok_or_else(|| refuse("no map of its fields in the form"))?;
    let (several, key_fields) = match key_of(form_text, name) {
        (None, fields) if fields.is_empty() => (false, fields),
        (Some(t), fields) if t == "FieldValue" && fields.len() == 1 => (false, fields),
        (Some(t), fields) if t == "RowKey" && !fields.is_empty() => (true, fields),
        _ => return Err(refuse("its key")),
    };
    let closed =
        super::super::closed_columns::closed(ex, attr.query_text.as_deref().unwrap_or_default())?;
    if key_fields.iter().any(|n| closed.has(None, n)) {
        return Err(refuse("its key of a field the user does not see"));
    }
    let used = (used.into_iter())
        .filter(|(n, _)| !closed.has(None, n))
        .collect();
    let mut needed = attr.use_always.clone();
    shown_fields(items, name, &mut needed);
    needed.retain(|n| !closed.has(None, n));
    Ok(Source {
        needed,
        attr,
        used,
        key_fields,
        several,
    })
}

pub(crate) fn result(
    ex: &mut bsl_vm::Execution,
    l: &Source,
    value: &bsl_vm::Value,
) -> Result<bsl_vm::Value, QueryError> {
    let batch = l.attr.query_text.clone().unwrap_or_default();
    let params = query_params(ex, &batch)?;
    let names: Vec<&str> = params.iter().map(|(n, _, _)| n.as_str()).collect();
    let values = set_values(ex, value, &names)?;
    let allowed = words(&strip_query_comments(&batch))
        .iter()
        .any(|w| same_word(w, "РАЗРЕШЕННЫЕ") || same_word(w, "ALLOWED"));
    run_query_checked(ex, &batch, &values, allowed)
}

fn key_of(form_text: &str, name: &str) -> (Option<String>, Vec<String>) {
    let Ok(doc) = xml_tree::parse(form_text) else {
        return (None, Vec::new());
    };
    let Some(settings) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(name))
        .and_then(|a| a.children().find(|c| c.tag_name().name() == "Settings"))
    else {
        return (None, Vec::new());
    };
    let texts = |tag: &str| {
        settings
            .children()
            .filter(|c| c.tag_name().name() == tag)
            .filter_map(|c| c.text())
            .map(|t| t.trim().to_string())
            .collect::<Vec<_>>()
    };
    (texts("KeyType").into_iter().next(), texts("KeyField"))
}

fn code_settings(
    ex: &mut bsl_vm::Execution,
    attr: &ListAttr,
    list: &bsl_vm::Value,
) -> Result<bool, QueryError> {
    let code = |e: bsl_vm::Exception| QueryError::Code(super::super::exc_text(&e));
    for part in ["Отбор", "Порядок", "УсловноеОформление"] {
        let part = ex.get_member(list, part).map_err(code)?;
        let items = ex.get_member(&part, "Элементы").map_err(code)?;
        if count(ex, &items)? != 0 {
            return Ok(true);
        }
    }
    let f = super::super::query::list_code_filter(ex, list, &[])?;
    if !f.base.nodes(f.user_filter.as_ref()).is_empty() {
        return Ok(true);
    }
    let text = ex.get_member(list, "ТекстЗапроса").map_err(code)?;
    let lines = |t: &str| t.replace("\r\n", "\n");
    Ok(match text {
        bsl_vm::Value::String(t) => {
            lines(&t.to_string_lossy()) != lines(attr.query_text.as_deref().unwrap_or_default())
        }
        _ => true,
    })
}

pub(super) fn list_params(query: &str) -> Vec<String> {
    let w = words(&strip_query_comments(query));
    let (mut lists, mut others) = (Vec::new(), Vec::new());
    for i in (0..w.len()).filter(|i| w[*i] == "&") {
        let Some(name) = w.get(i + 1) else { continue };
        let alone = i >= 2
            && (same_word(&w[i - 2], "В") || same_word(&w[i - 2], "IN"))
            && w[i - 1] == "("
            && w.get(i + 2).is_some_and(|c| c == ")");
        if alone { &mut lists } else { &mut others }.push(name.clone());
    }
    lists.retain(|n| !others.iter().any(|o| same_word(o, n)));
    lists
}

pub(super) fn list_default(value_type: &str, default: &str) -> Option<String> {
    let inner = value_type
        .strip_prefix("<valueType>")?
        .strip_suffix("</valueType>")?;
    let value = default.replacen("<defaultValue", "<v8:value", 1).replacen(
        "</defaultValue>",
        "</v8:value>",
        1,
    );
    Some(format!(
        "<defaultValue xsi:type=\"v8:ValueListType\"><v8:valueType>{inner}</v8:valueType>\
<v8:lastId xsi:type=\"xs:decimal\">0</v8:lastId><v8:item>{value}<v8:id xsi:type=\"xs:decimal\">0</v8:id></v8:item>\
</defaultValue><valueListAllowed>true</valueListAllowed>"
    ))
}

fn reads_virtual_table(query: &str) -> bool {
    words(&strip_query_comments(query)).windows(3).any(|w| {
        w[0] == "."
            && [
                "Остатки",
                "Обороты",
                "ОстаткиИОбороты",
                "СрезПоследних",
                "СрезПервых",
            ]
            .iter()
            .any(|v| same_word(&w[1], v))
            && w[2] != "."
    })
}

fn plain_settings(attr: &ListAttr) -> bool {
    attr.order_items.is_empty()
        && attr.group_items.is_empty()
        && attr.user_filter_items.is_empty()
        && attr.data_params.is_empty()
        && attr.schema_params.is_empty()
        && attr.server_state_items == 0
        && attr.list_settings.iter().all(|s| !s.has_items)
}

fn fixed_items(
    ex: &mut bsl_vm::Execution,
    values: &[(String, bsl_vm::Value)],
) -> Result<String, QueryError> {
    let mut out = String::new();
    for (n, v) in values {
        out.push_str("<dcscor:item xsi:type=\"dcsset:SettingsParameterValue\"><dcscor:parameter>");
        escape(n, &mut out);
        out.push_str("</dcscor:parameter>");
        for (_, ty, text) in fixed_values(ex, std::slice::from_ref(&(n.clone(), v.clone())))? {
            if ty.is_empty() {
                out.push_str("<dcscor:value xsi:nil=\"true\"/>");
            } else if text.is_empty() {
                out.push_str(&format!("<dcscor:value xsi:type=\"{ty}\"/>"));
            } else {
                out.push_str(&format!("<dcscor:value xsi:type=\"{ty}\">"));
                escape(&text, &mut out);
                out.push_str("</dcscor:value>");
            }
        }
        out.push_str("</dcscor:item>");
    }
    Ok(out)
}

#[allow(
    clippy::too_many_arguments,
    reason = "the parts of the opening of one list"
)]
pub(super) fn write(
    out: &mut String,
    ex: &mut bsl_vm::Execution,
    cfg: &Configuration,
    items: &[form_model::Item],
    attr: &ListAttr,
    stored: Option<&[(String, u32)]>,
    form_text: &str,
    name: &str,
    fid: &str,
    list: Option<&bsl_vm::Value>,
    connected: bool,
) -> Result<(), QueryError> {
    let refuse = |what: &str| {
        unobserved(format!(
            "a dynamic list with a query of its own without a main table ({name}): {what}"
        ))
    };
    let has_table = shown_by_table(items, name);
    let table = table_id(items, name).filter(|_| has_table && connected);
    if !plain_settings(attr) || !has_user_settings(attr) {
        return Err(refuse("its settings"));
    }
    let changes = list.map_or(0, crate::items::list_changes_delta);
    if changes != 0 {
        let of_code = match list {
            Some(l) => !has_table || code_settings(ex, attr, l)?,
            None => true,
        };
        if of_code {
            return Err(refuse("the changes the code made to it"));
        }
    }
    let stored = match (has_table, stored) {
        (false, _) => Vec::new(),
        (true, Some(stored)) => stored.to_vec(),
        (true, None) => computed_map(ex, items, attr, form_text, name)?
            .ok_or_else(|| refuse("no map of its fields in the form"))?,
    };
    let batch = attr.query_text.clone().unwrap_or_default();
    let params = query_params(ex, &batch)?;
    let names: Vec<&str> = params.iter().map(|(n, _, _)| n.as_str()).collect();
    let values = match list.filter(|_| changes != 0) {
        Some(l) => set_values(ex, l, &names)?,
        None => Vec::new(),
    };
    let mut a: Vec<(&str, &str)> = vec![
        (
            "xmlns:dcscor",
            "http://v8.1c.ru/8.1/data-composition-system/core",
        ),
        ("xmlns:dcsset", NS_DCS_SETTINGS),
        (
            "xmlns:dl",
            "http://v8.1c.ru/8.2/managed-application/dynamic-list",
        ),
        ("FormUUID", fid),
        ("MainTableCategory", "0"),
    ];
    let is_static = static_query(form_text, name);
    if is_static {
        a.push(("StaticQuery", "true"));
    }
    a.push(("ManualQuery", "true"));
    open(out, "uo:v", &a, false);
    for (f, id) in &stored {
        let id = id.to_string();
        leaf(out, "dl:UsedField", &[("ID", &id), ("Name", f)], "");
    }
    match super::super::rows::row_picture_path(form_text, name).filter(|_| has_table) {
        Some(p) if p.ends_with(".DefaultPicture") || p.ends_with(".СтандартнаяКартинка") =>
        {
            out.push_str("<dl:DataPaths><dl:id>10000000</dl:id></dl:DataPaths>");
        }
        Some(_) => return Err(refuse("a picture of its rows of its own")),
        None => {}
    }
    let mut cache = String::new();
    if reads_virtual_table(&batch) {
        cache.push_str(PERIOD_PARAMETER);
    }
    let lists = if super::super::session::compat_code(cfg) > 80311 {
        list_params(&batch)
    } else {
        Vec::new()
    };
    for (p, ty, _) in &params {
        cache.push_str("<parameter><dataPathInt>");
        escape(p, &mut cache);
        cache.push_str("</dataPathInt><dataPathRus/><title>");
        escape(&title_of(p), &mut cache);
        cache.push_str("</title>");
        let (t, d) = query_param_xml(ty);
        cache.push_str(&t);
        match lists.iter().any(|l| same_word(l, p)) {
            true => cache.push_str(
                &list_default(&t, &d)
                    .ok_or_else(|| refuse(&format!("the list of values of its parameter {p}")))?,
            ),
            false => cache.push_str(&d),
        }
        cache.push_str("<visible>false</visible></parameter>");
    }
    let cache = if cache.is_empty() {
        "<item/>".to_string()
    } else {
        format!("<item>{cache}</item>")
    };
    let fixed = match has_table {
        false => String::new(),
        true if values.is_empty() => format!("<dcsset:fixedSettings{UI_NS}/>"),
        true => format!(
            "<dcsset:fixedSettings{UI_NS}><dcsset:dataParameters>{}</dcsset:dataParameters></dcsset:fixedSettings>",
            fixed_items(ex, &values)?
        ),
    };
    out.push_str(&composer(
        attr,
        &[],
        fid,
        name,
        table.map(|_| cache.as_str()),
        &fixed,
        None,
        None,
    )?);
    out.push_str("<dl:AdditionalData>");
    let columns = columns(ex, attr)?;
    let shown = match table {
        Some(_) => shown_columns(items, name, &columns).map_err(|f| {
            refuse(&format!(
                "the field {f} of its table is not a column of its query"
            ))
        })?,
        None => Vec::new(),
    };
    let closed =
        super::super::closed_columns::closed(ex, attr.query_text.as_deref().unwrap_or_default())?;
    let open = |n: &str| !closed.has(None, n);
    out.push_str(&base64_lines(&additional_data(
        &columns
            .into_iter()
            .filter(|(n, _)| open(n))
            .collect::<Vec<_>>(),
        &shown.into_iter().filter(|n| open(n)).collect::<Vec<_>>(),
        !params.is_empty(),
        table,
    )));
    out.push_str("</dl:AdditionalData>");
    out.push_str("<dl:EmptyParentValue xsi:nil=\"true\"/>");
    let version =
        changes_version(is_static, query_numbering(cfg), has_table, table.is_some()) + changes;
    out.push_str(&format!("<dl:ChangesVersion>{version}</dl:ChangesVersion>"));
    out.push_str("</uo:v>");
    Ok(())
}

fn static_query(form_text: &str, name: &str) -> bool {
    let Ok(doc) = xml_tree::parse(form_text) else {
        return false;
    };
    doc.descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(name))
        .and_then(|a| a.children().find(|c| c.tag_name().name() == "Settings"))
        .and_then(|s| {
            s.children()
                .find(|c| c.tag_name().name() == "DynamicDataRead")
        })
        .and_then(|c| c.text())
        .is_some_and(|t| t.trim() == "false")
}

fn changes_version(is_static: bool, old_compat: bool, table: bool, connected: bool) -> u32 {
    let loading = 2 + u32::from(is_static) + 3 * 4 + 6 + 1;
    if !table {
        return loading;
    }
    loading + 2 + if old_compat { 0 } else { 2 } + if connected { 2 } else { 0 }
}

fn shown_fields(items: &[form_model::Item], name: &str, out: &mut Vec<String>) {
    for it in items {
        let of_list = |p: &String| Some(p.strip_prefix(name)?.strip_prefix('.')?.to_string());
        out.extend(it.props.data_path.as_ref().and_then(of_list));
        shown_fields(&it.children, name, out);
    }
}

pub(crate) fn shown_columns(
    items: &[form_model::Item],
    name: &str,
    columns: &[(String, md_model::TypeDescription)],
) -> Result<Vec<String>, String> {
    fn walk(items: &[form_model::Item], out: &mut Vec<String>) {
        for it in items {
            if let Some(p) = &it.props.data_path {
                out.push(p.clone());
            }
            walk(&it.children, out);
        }
    }
    let mut paths = Vec::new();
    walk(items, &mut paths);
    let mut out: Vec<String> = Vec::new();
    for p in paths {
        let Some(field) = p.strip_prefix(name).and_then(|r| r.strip_prefix('.')) else {
            continue;
        };
        let Some((c, _)) = columns.iter().find(|(c, _)| same_word(c, field)) else {
            return Err(field.to_string());
        };
        if !out.contains(c) {
            out.push(c.clone());
        }
    }
    Ok(out)
}

fn additional_data(
    columns: &[(String, md_model::TypeDescription)],
    shown: &[String],
    params: bool,
    table: Option<i32>,
) -> Vec<u8> {
    use brace::binary::{Atom, BinNode};
    let s = |v: &str| BinNode::Atom(Atom::str(v));
    let i = |v: i128| BinNode::Atom(Atom::int(v));
    let lst = BinNode::List;
    let mut first: Vec<&str> = shown.iter().map(String::as_str).collect();
    first.sort_by_key(|n| collation_key(n));
    let mut rest: Vec<&str> = columns
        .iter()
        .map(|(n, _)| n.as_str())
        .filter(|n| !shown.iter().any(|x| x == n))
        .collect();
    rest.sort_by_key(|n| collation_key(n));
    let mut names: Vec<BinNode> = Vec::new();
    for n in first.iter().chain(&rest) {
        names.push(s(n));
        names.push(i(0));
    }
    if params {
        names.push(s("DataParameters"));
        names.push(s("ПараметрыДанных"));
    }
    let mut list = vec![i(names.len() as i128 / 2)];
    list.extend(names);
    let table = lst(match table {
        None => vec![i(0)],
        Some(table) => vec![
            i(1),
            i(i128::from(table)),
            lst(vec![
                i(1),
                lst(vec![
                    lst(vec![i(0)]),
                    lst(vec![
                        i(0),
                        lst(vec![]),
                        i(0),
                        lst(vec![]),
                        i(0),
                        lst(vec![]),
                    ]),
                ]),
            ]),
        ],
    });
    brace::binary::encode_all(&[lst(vec![i(1), lst(list), table, i(0)])])
}
