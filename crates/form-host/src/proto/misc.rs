use appobj::Application;
use onec_client::transport::Response;

use super::host::{ExecSource, code_failed};
use super::query::QueryError;

pub fn serves(method: &str, path: &str) -> bool {
    serves_route(
        method,
        path.split('?').next().unwrap_or(""),
        query(path, "cmd"),
    )
}

pub fn serves_route(method: &str, route: &str, cmd: Option<&str>) -> bool {
    match (method, route) {
        ("POST", "/e1cib/logForm") => {
            matches!(cmd, Some("querySearchResult" | "queryTypesAvailability"))
        }
        ("POST", "/e1cib/misc") => matches!(cmd, Some("deleteMark" | "delete" | "post" | "move")),
        ("POST", "/e1cib/files") => matches!(cmd, Some("GetInfoBaseFileURL")),
        ("GET", r) if r.starts_with("/e1cib/files/") => matches!(cmd, Some("GetFromTempStorage")),
        ("POST", "/e1cib/misc/hierarchy" | "/e1cib/misc/hierarchyKind" | "/e1cib/misc/trdata") => {
            true
        }
        ("POST", "/e1cib/types/view") => true,
        ("GET", r) => r.starts_with("/e1cib/types/view/") || r.starts_with(TYPE_INFO),
        _ => false,
    }
}

pub fn answer(
    app: &Application,
    exs: &mut dyn ExecSource,
    method: &str,
    path: &str,
    body: &[u8],
) -> Response {
    let route = path.split('?').next().unwrap_or("");
    let cmd = query(path, "cmd");
    let what = match cmd {
        Some(c) => format!("{}?cmd={c}", route.trim_start_matches("/e1cib/")),
        None => route.trim_start_matches("/e1cib/").to_string(),
    };
    if method == "POST" && super::host::FormSession::carries_data(body) {
        eprintln!("yellowcode: {what}: the data of a form it carries are not taken");
    }
    match (method, route, cmd) {
        ("POST", "/e1cib/logForm", Some("queryTypesAvailability")) => {
            return match types_availability(&app.model().config, body) {
                Ok(b) => xml(200, b),
                Err(why) => not_implemented(&format!("{what}: {why}")),
            };
        }
        ("GET", r, _) if r.starts_with("/e1cib/types/view/") && r.ends_with("/values") => {
            let clsid = r
                .trim_start_matches("/e1cib/types/view/")
                .trim_end_matches("/values");
            return match super::call::enum_values(&app.model().config, clsid) {
                Some(b) => xml(200, b),
                None => not_implemented(&format!("{method} {route}")),
            };
        }
        ("POST", "/e1cib/misc/hierarchyKind", _) => {
            return match hierarchy_kind(&app.model().config, body) {
                Ok(b) => xml(200, b),
                Err(why) => not_implemented(&format!("{what}: {why}")),
            };
        }
        ("GET", r, _) if r.starts_with("/e1cib/types/view/") => {
            let clsid = r.trim_start_matches("/e1cib/types/view/");
            return match type_view(&app.model().config, clsid) {
                Ok(b) => xml(200, b),
                Err(why) => not_implemented(&format!("{method} {route}: {why}")),
            };
        }
        ("POST", "/e1cib/types/view", _) => {
            return match types_view(&app.model().config, body) {
                Ok(b) => xml(200, b),
                Err(why) => not_implemented(&format!("{method} {route}: {why}")),
            };
        }
        ("GET", r, _) if r.starts_with(TYPE_INFO) => {
            return match type_info(&app.model().config, r.trim_start_matches(TYPE_INFO)) {
                Ok(b) => xml(200, b),
                Err(why) => not_implemented(&format!("{method} {route}: {why}")),
            };
        }
        _ => {}
    }
    let ex = match exs.execution(app) {
        Ok(ex) => ex,
        Err(e) => return text(500, format!("no execution: {e}").into_bytes()),
    };
    let r = match (route, cmd) {
        ("/e1cib/logForm", Some("querySearchResult")) => super::choice::search(app, ex, body),
        ("/e1cib/misc", Some("deleteMark")) => super::call::mark_now(ex, body),
        ("/e1cib/misc", Some("delete")) => {
            return match super::call::mark(ex, body) {
                Ok(b) => xml(200, b),
                Err(super::call::ListOpFailed::Write {
                    inner,
                    text,
                    object,
                }) => xml(
                    400,
                    super::call::list_operation_failed_with(inner, &text, &object),
                ),
                Err(super::call::ListOpFailed::Refused(r)) => {
                    xml(400, super::call::list_refused(r))
                }
                Err(super::call::ListOpFailed::Query(e)) => done(&what, Err(e)),
            };
        }
        ("/e1cib/misc", Some("post")) => {
            return match super::call::post_doc(app, ex, body) {
                Ok(b) => xml(200, b),
                Err(super::call::ListOpFailed::Write {
                    inner,
                    text,
                    object,
                }) => xml(
                    400,
                    super::call::list_operation_failed_with(inner, &text, &object),
                ),
                Err(super::call::ListOpFailed::Refused(r)) => {
                    xml(400, super::call::list_refused(r))
                }
                Err(super::call::ListOpFailed::Query(e)) => done(&what, Err(e)),
            };
        }
        ("/e1cib/misc", Some("move")) => {
            return match super::call::move_to_folder(ex, body) {
                Ok(Some(b)) => xml(200, b),
                Ok(None) => text(204, Vec::new()),
                Err(super::call::ListOpFailed::Write {
                    inner,
                    text,
                    object,
                }) => xml(
                    400,
                    super::call::list_operation_failed_with(inner, &text, &object),
                ),
                Err(super::call::ListOpFailed::Refused(r)) => {
                    xml(400, super::call::list_refused(r))
                }
                Err(super::call::ListOpFailed::Query(e)) => done(&what, Err(e)),
            };
        }
        ("/e1cib/misc/hierarchy", _) => {
            let folder = |ty: &str, uuid: &str| -> Result<bool, QueryError> {
                let r = super::call::xml_value(ex, ty, uuid)?;
                Ok(matches!(
                    ex.get_member(&r, "ЭтоГруппа"),
                    Ok(bsl_vm::Value::Bool(true))
                ))
            };
            super::hierarchy::hierarchy(&app.model().config, body, folder)
        }
        ("/e1cib/misc/trdata", _) => super::trdata::trdata(app, ex, body),
        ("/e1cib/files", Some("GetInfoBaseFileURL")) => {
            super::files::file_url(ex, body).and_then(|b| {
                String::from_utf8(b).map_err(|e| QueryError::Request(format!("files: {e}")))
            })
        }
        (r, Some("GetFromTempStorage")) if r.starts_with("/e1cib/files/") => {
            super::files::get_from_temp_storage(ex, &app.model().config, path)
        }
        _ => return not_implemented(&format!("{method} {route}")),
    };
    done(&what, r)
}

fn types_availability(cfg: &md_model::Configuration, body: &[u8]) -> Result<String, String> {
    let types = asked_types(body)?;
    let mut avail = String::new();
    for clsid in &types {
        let served = cfg.objects.iter().any(|o| {
            matches!(
                o.kind,
                md_model::MdKind::Document | md_model::MdKind::Catalog
            ) && super::dlist::generated(o, "Ref").is_some_and(|t| t.eq_ignore_ascii_case(clsid))
        });
        if !served {
            return Err(format!(
                "the type {clsid}, not the reference of a document or a catalog"
            ));
        }
        avail.push_str("<avail>true</avail>");
    }
    Ok(format!(
        "{}<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
{avail}</request>",
        super::xml::PROLOG
    ))
}

fn asked_types(body: &[u8]) -> Result<Vec<String>, String> {
    let text = std::str::from_utf8(body).map_err(|_| "a body not in UTF-8".to_string())?;
    let doc = xml_tree::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the body: {e}"))?;
    let types: Vec<String> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "type")
        .map(|c| c.text().unwrap_or("").trim().to_string())
        .collect();
    if types.is_empty() {
        return Err("no types asked".to_string());
    }
    Ok(types)
}

fn types_view(cfg: &md_model::Configuration, body: &[u8]) -> Result<String, String> {
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    for clsid in asked_types(body)? {
        out.push_str("<app:type clsid=\"");
        super::xml::escape(&clsid, &mut out);
        out.push_str("\" view=\"");
        super::xml::escape(&view_of(cfg, &clsid)?, &mut out);
        out.push_str("\"/>");
    }
    out.push_str("</response>");
    Ok(out)
}

fn type_view(cfg: &md_model::Configuration, clsid: &str) -> Result<String, String> {
    let present = view_of(cfg, clsid)?;
    let mut out = String::from(super::xml::PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">",
    );
    super::xml::escape(&present, &mut out);
    out.push_str("</response>");
    Ok(out)
}

fn view_of(cfg: &md_model::Configuration, clsid: &str) -> Result<String, String> {
    let o = cfg
        .objects
        .iter()
        .find(|o| {
            o.generated_types
                .iter()
                .any(|g| g.category == "Ref" && g.type_id.to_string().eq_ignore_ascii_case(clsid))
        })
        .ok_or_else(|| format!("no reference type {clsid}"))?;
    let served = matches!(
        o.kind,
        md_model::MdKind::Document
            | md_model::MdKind::Catalog
            | md_model::MdKind::ChartOfCharacteristicTypes
            | md_model::MdKind::BusinessProcess
            | md_model::MdKind::Task
    );
    if !served {
        return Err(format!("the type of {:?} {}", o.kind, o.name));
    }
    Ok(super::query::object_presentation(o))
}

const TYPE_INFO: &str = "/e1cib/misc/typeClientMiscInfo/";

fn type_info(cfg: &md_model::Configuration, clsid: &str) -> Result<String, String> {
    let o = cfg
        .objects
        .iter()
        .find(|o| {
            o.generated_types
                .iter()
                .any(|g| g.category == "Ref" && g.type_id.to_string() == clsid)
        })
        .ok_or_else(|| format!("no reference type {clsid}"))?;
    if o.kind != md_model::MdKind::Catalog {
        return Err(format!("the type of {:?} {}", o.kind, o.name));
    }
    let text = |p: &str| match o.prop(p) {
        Some(md_model::Value::Text(t)) => Some(t.as_str()),
        _ => None,
    };
    let seen = |p: &str, values: &[&'static str]| -> Result<&'static str, String> {
        let v = text(p);
        values
            .iter()
            .find(|x| Some(**x) == v)
            .copied()
            .ok_or_else(|| format!("{p} {v:?} of {}", o.name))
    };
    seen("ChoiceMode", &["BothWays"])?;
    let qcm = match o.prop("QuickChoice") {
        Some(md_model::Value::Bool(true)) => "SoftInList",
        Some(md_model::Value::Bool(false)) => "SoftFromForm",
        v => return Err(format!("QuickChoice {v:?} of {}", o.name)),
    };
    let coi = match seen("CreateOnInput", &["Use", "DontUse"])? {
        "Use" => "true",
        _ => "false",
    };
    let ibscm = seen(
        "ChoiceDataGetModeOnInputByString",
        &["Background", "Directly"],
    )?;
    let choi = seen("ChoiceHistoryOnInput", &["Auto"])?;
    Ok(format!(
        "{}<request xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" qcm=\"{qcm}\" qcmr=\"true\" soif=\"false\" soifr=\"true\" \
coi=\"{coi}\" coir=\"true\" ibscm=\"{ibscm}\" ibscmr=\"true\" choi=\"{choi}\"/>",
        super::xml::PROLOG
    ))
}

fn done(what: &str, r: Result<String, QueryError>) -> Response {
    match r {
        Ok(b) => xml(200, b),
        Err(QueryError::Code(t) | QueryError::Rows(t)) => code_failed(&t),
        Err(e) => not_implemented(&format!("{what}: {e:?}")),
    }
}

fn not_implemented(what: &str) -> Response {
    text(
        501,
        format!("not implemented in the replica: {what}").into_bytes(),
    )
}

fn query<'a>(path: &'a str, name: &str) -> Option<&'a str> {
    let q = path.split_once('?')?.1;
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

fn xml(status: u16, body: String) -> Response {
    Response {
        status,
        headers: vec![(
            "content-type".into(),
            "application/xml; charset=utf-8".into(),
        )],
        body: body.into_bytes(),
    }
}

fn text(status: u16, body: Vec<u8>) -> Response {
    Response {
        status,
        headers: vec![("content-type".into(), "text/plain; charset=utf-8".into())],
        body,
    }
}

fn hierarchy_kind(cfg: &md_model::Configuration, body: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(body).map_err(|e| e.to_string())?;
    let text = text.trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text).map_err(|e| e.to_string())?;
    let ty = doc
        .root_element()
        .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
        .ok_or("no type")?;
    let local = ty.rsplit(':').next().unwrap_or(ty);
    let (o, _) =
        super::hierarchy::ref_object(cfg, local).ok_or_else(|| format!("the type {local}"))?;
    Ok(format!(
        "{}<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"xs:decimal\">{}</response>",
        super::xml::PROLOG,
        super::hierarchy::hierarchy_kind_of(o)
    ))
}
