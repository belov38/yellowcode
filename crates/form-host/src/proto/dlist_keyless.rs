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
    let code = |e: bsl_vm::Exception| QueryError::Code(super::super::exc_text(&e));
    let batch = attr.query_text.clone().unwrap_or_default();
    let values: Vec<(String, bsl_vm::Value)> = query_params(ex, &batch)?
        .into_iter()
        .map(|(n, _, v)| (n, v))
        .collect();
    let result = run_query(ex, &batch, &values)?;
    let cols = ex.get_member(&result, "Колонки").map_err(code)?;
    let n = count(ex, &cols)?;
    let mut out = Vec::new();
    for i in 0..n {
        let c = ex
            .call_method(
                &cols,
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
    let Some(table) = table_id(items, name).filter(|_| connected) else {
        return Err(refuse("no table shows it"));
    };
    if attr.main {
        return Err(refuse("the main attribute of the form"));
    }
    if !plain_settings(attr) || !has_user_settings(attr) {
        return Err(refuse("its settings"));
    }
    if list.is_some_and(|l| crate::items::list_changes_delta(l) != 0) {
        return Err(refuse("the changes the code made to it"));
    }
    let Some(stored) = stored else {
        return Err(refuse("no map of its fields in the form"));
    };
    let batch = attr.query_text.clone().unwrap_or_default();
    let params = query_params(ex, &batch)?;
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
    for (f, id) in stored {
        let id = id.to_string();
        leaf(out, "dl:UsedField", &[("ID", &id), ("Name", f)], "");
    }
    match super::super::rows::row_picture_path(form_text, name) {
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
    for (p, ty, _) in &params {
        cache.push_str("<parameter><dataPathInt>");
        escape(p, &mut cache);
        cache.push_str("</dataPathInt><dataPathRus/><title>");
        escape(&title_of(p), &mut cache);
        cache.push_str("</title>");
        let (t, d) = query_param_xml(ty);
        cache.push_str(&t);
        cache.push_str(&d);
        cache.push_str("<visible>false</visible></parameter>");
    }
    let cache = if cache.is_empty() {
        "<item/>".to_string()
    } else {
        format!("<item>{cache}</item>")
    };
    let fixed = format!("<dcsset:fixedSettings{UI_NS}/>");
    out.push_str(&composer(
        attr,
        &[],
        fid,
        name,
        Some(cache.as_str()),
        &fixed,
        None,
        None,
    )?);
    out.push_str("<dl:AdditionalData>");
    let columns = columns(ex, attr)?;
    let shown = shown_columns(items, name, &columns).map_err(|f| {
        refuse(&format!(
            "the field {f} of its table is not a column of its query"
        ))
    })?;
    out.push_str(&base64_lines(&additional_data(
        &columns,
        &shown,
        !params.is_empty(),
        table,
    )));
    out.push_str("</dl:AdditionalData>");
    out.push_str("<dl:EmptyParentValue xsi:nil=\"true\"/>");
    let version = changes_version(is_static, query_numbering(cfg));
    out.push_str(&format!("<dl:ChangesVersion>{version}</dl:ChangesVersion>"));
    out.push_str("</uo:v>");
    Ok(())
}

fn static_query(form_text: &str, name: &str) -> bool {
    let Ok(doc) = roxmltree::Document::parse(form_text) else {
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

fn changes_version(is_static: bool, old_compat: bool) -> u32 {
    let loading = 2 + u32::from(is_static) + 3 * 4 + 6 + 1;
    loading + 2 + if old_compat { 0 } else { 2 } + 2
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
    table: i32,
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
    let table = lst(vec![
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
    ]);
    brace::binary::encode_all(&[lst(vec![i(1), lst(list), table, i(0)])])
}
