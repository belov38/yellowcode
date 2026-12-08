use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use appobj::{AppKind, Application, CallOptions, SessionStart, SessionUser};
use md_model::Configuration;
use onec_client::transport::Response;
use onec_client::{SessionError, Wire};

use super::host::{ExecSource, FormSession, Tokens, code_failed, percent_decode};
use super::query::QueryError;
use super::session;

const BASE: &str = "http://127.0.0.1/";

struct Request {
    method: String,
    path: String,
    body: Vec<u8>,
    reply: Sender<Response>,
}

pub struct InprocWire {
    tx: Option<Sender<Request>>,
    server: Option<JoinHandle<()>>,
}

impl InprocWire {
    pub fn start(
        app: Arc<Application>,
        env: Arc<dyn bsl_vm::SessionEnv>,
        exec: bsl_vm::ExecOptions,
    ) -> InprocWire {
        let (tx, rx) = channel::<Request>();
        let server = std::thread::spawn(move || serve(&app, env, exec, &rx));
        InprocWire {
            tx: Some(tx),
            server: Some(server),
        }
    }
}

impl Drop for InprocWire {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Some(h) = self.server.take() {
            let _ = h.join();
        }
    }
}

impl Wire for InprocWire {
    fn exchange(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<Response, SessionError> {
        let encoding = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
            .map(|(_, v)| v.as_str());
        let body = onec_client::body::decode(body, encoding)
            .map_err(|e| SessionError::Protocol(format!("request body: {e}")))?;
        let (reply, answer) = channel();
        let tx = self
            .tx
            .as_ref()
            .ok_or_else(|| SessionError::Protocol("the replica server is stopped".into()))?;
        tx.send(Request {
            method: method.to_string(),
            path: path.to_string(),
            body,
            reply,
        })
        .map_err(|_| SessionError::Protocol("the replica server is stopped".into()))?;
        answer
            .recv()
            .map_err(|_| SessionError::Protocol("the replica server gave no answer".into()))
    }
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

fn refused(method: &str, path: &str) -> Response {
    let p = path.split('?').next().unwrap_or(path);
    let cmd = query(path, "cmd")
        .map(|c| format!("?cmd={c}"))
        .unwrap_or_default();
    Response {
        status: 501,
        headers: vec![("content-type".into(), "text/plain; charset=utf-8".into())],
        body: format!("not implemented in the replica: {method} {p}{cmd}").into_bytes(),
    }
}

fn query<'a>(path: &'a str, name: &str) -> Option<&'a str> {
    let q = path.split_once('?')?.1;
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v)
}

fn text(status: u16, body: Vec<u8>) -> Response {
    Response {
        status,
        headers: vec![("content-type".into(), "text/plain; charset=utf-8".into())],
        body,
    }
}

struct State {
    info: session::ServerInfo,
    lazy: Lazy,
    forms: FormSession,
    searches: std::collections::HashMap<String, String>,
}

struct Lazy {
    seances: u32,
    rt: bsl_vm::Runtime,
    env: Arc<dyn bsl_vm::SessionEnv>,
    exec: bsl_vm::ExecOptions,
    ex: Option<bsl_vm::Execution>,
}

impl ExecSource for Lazy {
    fn execution(&mut self, app: &Application) -> Result<&mut bsl_vm::Execution, String> {
        self.start(app)
    }
}

impl Lazy {
    fn start(&mut self, app: &Application) -> Result<&mut bsl_vm::Execution, String> {
        if self.ex.is_none() {
            let mut ex = self.rt.execution(self.env.clone(), self.exec.clone());
            let start = SessionStart {
                user: SessionUser {
                    uuid: brace::Guid::default(),
                    name: String::new(),
                    full_name: String::new(),
                    roles: Vec::new(),
                    no_users: true,
                },
                number: self.seances.max(1) + 4,
                app: AppKind::ThinClient,
                computer: "replica".into(),
                started_at: self.env.now_utc(),
            };
            let state = app
                .start_session(&mut ex, start, &mut appobj::NoHooks)
                .map_err(|e| format!("the session does not start: {e:?}"))?;
            app.begin_call(&mut ex, state, CallOptions::default());
            self.ex = Some(ex);
        }
        self.ex.as_mut().ok_or_else(|| "no execution".to_string())
    }
}

fn not_found(path: &str) -> Response {
    let p = path.split('?').next().unwrap_or(path);
    let mut body = String::from(super::xml::PROLOG);
    body.push_str(&format!(
        "<?xml-stylesheet type=\"text/xsl\" href=\"{BASE}/e1csys/vrscore/exception.xslt?sysver=8.5.1.1529\"?>\
<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"Exception\" clsid=\"580392e6-ba49-4280-ac67-fcd6f2180121\" \
reason=\"404\"><descr xmlns=\"http://v8.1c.ru/8.1/data/core\">HTTP: Not found\nОшибка при выполнении запроса GET к ресурсу {p}:</descr></exception>"
    ));
    xml(404, body)
}

fn unobserved_cmi(what: &str, reason: &str) -> Response {
    text(
        501,
        format!("not implemented in the replica: {what}: {reason}").into_bytes(),
    )
}

fn answer(app: &Application, st: &mut State, req: &Request) -> Response {
    let cfg: &Configuration = &app.model().config;
    let route = req.path.split('?').next().unwrap_or("");
    match (req.method.as_str(), route, query(&req.path, "cmd")) {
        ("POST", "/e1cib/login", _) => {
            st.lazy.seances += 1;
            let n = st.lazy.seances;
            let seance = session::uuid_of(format!("seance:{}:{n}", st.info.instance).as_bytes());
            xml(200, session::login_body(cfg, &st.info, &seance, n + 4))
        }
        ("GET", "/e1cib/types", _) => xml(200, session::types_body(cfg)),
        ("POST", "/e1cib/misc", Some("startInfo")) => {
            xml(200, session::start_info_body(cfg, &st.info))
        }
        ("GET", "/e1cib/metadata/splash", _) => not_found(&req.path),
        ("GET", "/e1cib/modules/defs", _) if query(&req.path, "id").is_none() => {
            xml(200, session::defs_body(cfg))
        }
        ("GET", "/e1cib/modules/defs", _) => {
            let id = percent_decode(query(&req.path, "id").unwrap_or(""));
            match session::module_defs(cfg, app, &id) {
                Some(t) => xml(200, t),
                None => refused(&req.method, &req.path),
            }
        }
        ("GET", r, _) if r.starts_with("/e1cib/cmi/url/") => {
            let link = percent_decode(r.trim_start_matches("/e1cib/cmi/url/"));
            match super::cmi::url_body(cfg, &link) {
                Some(t) => xml(200, t),
                None => refused(&req.method, &req.path),
            }
        }
        ("GET", r, _) if r.starts_with("/e1cib/cmi/handlerEx/") => {
            let id = percent_decode(r.trim_start_matches("/e1cib/cmi/handlerEx/"));
            match super::cmi::handler_body(cfg, &id) {
                Ok(Some(t)) => xml(200, t),
                Ok(None) => refused(&req.method, &req.path),
                Err(e) => unobserved_cmi("cmi/handlerEx", &e),
            }
        }
        ("GET", r, _) if r.starts_with("/e1cib/cmi/command/") => {
            let id = percent_decode(r.trim_start_matches("/e1cib/cmi/command/"));
            match super::cmi::command_body(cfg, &id) {
                Ok(t) => xml(200, t),
                Err(e) => unobserved_cmi("cmi/command", &e),
            }
        }
        ("GET", r, _) if r.starts_with("/e1cib/cmi/handler/") => {
            let id = percent_decode(r.trim_start_matches("/e1cib/cmi/handler/"));
            match super::cmi::handler_nav_body(cfg, &id) {
                Ok(t) => xml(200, t),
                Err(e) => unobserved_cmi("cmi/handler", &e),
            }
        }
        ("POST", r, _) if r.starts_with("/e1cib/cmi/command/") => {
            let id = percent_decode(r.trim_start_matches("/e1cib/cmi/command/"));
            let ex = match st.lazy.start(app) {
                Ok(ex) => ex,
                Err(_) => return text(500, b"no execution".to_vec()),
            };
            let r = super::call::command_call(app, ex, &id, &req.body);
            st.forms.keep(ex);
            match r {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(QueryError::Raised(b)) => xml(400, b),
                Err(QueryError::Cancelled) => code_failed("Отказ"),
                Err(QueryError::Request(t) | QueryError::Unobserved(t)) => text(
                    501,
                    format!("not implemented in the replica: cmi/command: {t}").into_bytes(),
                ),
            }
        }
        ("GET", "/e1cib/modules/src", _) => {
            let id = percent_decode(query(&req.path, "id").unwrap_or(""));
            match session::module_src(cfg, &id) {
                Some(t) => text(200, t),
                None => refused(&req.method, &req.path),
            }
        }
        ("POST", "/e1cib/logForm", Some("queryEnumSearchResult")) => {
            match super::choice::enum_search(app, &req.body) {
                Ok(body) => xml(200, body),
                Err(e) => text(
                    501,
                    format!(
                        "not implemented in the replica: logForm?cmd=queryEnumSearchResult: {e:?}"
                    )
                    .into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/logForm", Some("querySearchResult")) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            match super::choice::search(app, ex, &req.body) {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: logForm?cmd=querySearchResult: {e:?}")
                        .into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/files", Some("GetInfoBaseFileURL"))
        | ("PUT", "/e1cib/files", Some("SaveFilesToArchive")) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            let r = if req.method == "POST" {
                super::files::file_url(ex, &req.body)
            } else {
                super::files::archive(ex, &req.body)
            };
            match r {
                Ok(body) => Response {
                    status: 200,
                    headers: vec![(
                        "content-type".into(),
                        "application/xml; charset=utf-8".into(),
                    )],
                    body,
                },
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: {}: {e:?}", req.path).into_bytes(),
                ),
            }
        }
        ("GET", r, _) if r.starts_with("/e1cib/files/") && req.path.ends_with("&cmd=GetFileEx") => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            match super::files::get_file(ex, &req.path) {
                Ok(body) => Response {
                    status: 200,
                    headers: vec![("content-type".into(), "application/octet-stream".into())],
                    body,
                },
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: files GetFileEx: {e:?}").into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/files", Some("SaveFileEx")) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            match super::files::save_file(ex, &req.body) {
                Ok(body) => Response {
                    status: 200,
                    headers: vec![("content-type".into(), "text/html; charset=utf-8".into())],
                    body,
                },
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: files?cmd=SaveFileEx: {e:?}")
                        .into_bytes(),
                ),
            }
        }
        _ if FormSession::serves(&req.method, &req.path) => {
            st.forms
                .answer(app, &mut st.lazy, &req.method, &req.path, &req.body)
        }
        ("POST", "/e1cib/modules/call", _) => {
            let id = percent_decode(query(&req.path, "id").unwrap_or(""));
            let ex = match st.lazy.start(app) {
                Ok(ex) => ex,
                Err(_) => return text(500, b"no execution".to_vec()),
            };
            let r = super::call::module_call(app, ex, &id, &req.body);
            st.forms.keep(ex);
            match r {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(QueryError::Raised(b)) => xml(400, b),
                Err(QueryError::Cancelled) => code_failed("Отказ"),
                Err(QueryError::Request(t) | QueryError::Unobserved(t)) => text(
                    501,
                    format!("not implemented in the replica: modules/call: {t}").into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/misc", Some(cmd @ ("deleteMark" | "delete"))) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            let r = if cmd == "deleteMark" {
                super::call::mark_now(ex, &req.body)
            } else {
                super::call::mark(ex, &req.body)
            };
            match r {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: misc?cmd={cmd}: {e:?}").into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/history", Some("clearAllHistory")) => text(200, Vec::new()),
        ("POST", "/e1cib/misc", Some("gsQuery")) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            match super::gsearch::query(app, ex, &req.body) {
                Ok((id, fetch_body)) => {
                    st.searches.insert(id, fetch_body);
                    xml(200, super::gsearch::query_answer())
                }
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: misc?cmd=gsQuery: {e:?}").into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/misc", Some("gsFetch")) => match super::gsearch::fetch_id(&req.body) {
            Ok(id) => match st.searches.remove(&id) {
                Some(body) => xml(200, body),
                None => text(
                    501,
                    format!("not implemented in the replica: misc?cmd=gsFetch: unknown id {id}")
                        .into_bytes(),
                ),
            },
            Err(e) => text(
                501,
                format!("not implemented in the replica: misc?cmd=gsFetch: {e:?}").into_bytes(),
            ),
        },
        ("POST", "/e1cib/misc", Some("refs")) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            match super::call::refs(app, ex, &req.body) {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: misc?cmd=refs: {e:?}").into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/misc/hierarchy", _) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            let folder = |ty: &str, uuid: &str| -> Result<bool, QueryError> {
                let r = super::call::xml_value(ex, ty, uuid)?;
                Ok(matches!(
                    ex.get_member(&r, "ЭтоГруппа"),
                    Ok(bsl_vm::Value::Bool(true))
                ))
            };
            match super::hierarchy::hierarchy(cfg, &req.body, folder) {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: misc/hierarchy: {e:?}").into_bytes(),
                ),
            }
        }
        ("POST", "/e1cib/misc/trdata", _) => {
            let Ok(ex) = st.lazy.start(app) else {
                return text(500, b"no execution".to_vec());
            };
            match super::trdata::trdata(app, ex, &req.body) {
                Ok(body) => xml(200, body),
                Err(QueryError::Code(t)) => code_failed(&t),
                Err(e) => text(
                    501,
                    format!("not implemented in the replica: misc/trdata: {e:?}").into_bytes(),
                ),
            }
        }
        ("GET", r, _) if r.starts_with("/e1cib/types/view/") && r.ends_with("/values") => {
            let clsid = r
                .trim_start_matches("/e1cib/types/view/")
                .trim_end_matches("/values");
            match super::call::enum_values(cfg, clsid) {
                Some(body) => xml(200, body),
                None => refused(&req.method, &req.path),
            }
        }
        _ => {
            let _ = &req.body;
            refused(&req.method, &req.path)
        }
    }
}

fn serve(
    app: &Arc<Application>,
    env: Arc<dyn bsl_vm::SessionEnv>,
    exec: bsl_vm::ExecOptions,
    rx: &Receiver<Request>,
) {
    let catalog = platform_catalog::catalog();
    let mut reg = bsl_vm::Registry::new(catalog);
    bsl_stdlib::register(&mut reg);
    if app.register(&mut reg).is_err() {
        return;
    }
    crate::register(&mut reg);
    let rt = bsl_vm::Runtime::new(catalog, reg, app.host());
    let mut st = State {
        info: session::ServerInfo {
            alias: "replica".into(),
            instance: session::uuid_of(format!("instance:{}", app.model().config.id).as_bytes()),
            build: "8.5.1.1529".into(),
        },
        lazy: Lazy {
            seances: 0,
            rt,
            env,
            exec,
            ex: None,
        },
        forms: FormSession::new(Tokens::of(&app.model().config)),
        searches: std::collections::HashMap::new(),
    };
    while let Ok(req) = rx.recv() {
        let resp = answer(app, &mut st, &req);
        let _ = req.reply.send(resp);
    }
    st.forms.clear();
    if let Some(mut ex) = st.lazy.ex.take() {
        let _ = app.end_call(&mut ex);
    }
}
