use std::sync::{Arc, RwLock};

use form_host::proto::extmd::{
    ExtMdKind, ExtMdRegistry, interactive_security_exception_xml, location_header, parse_external,
    parse_multipart_file, parse_opersec_json,
};

use super::wire::{answer, empty, exception, xml};
use super::{Live, ThinServer};
use crate::service::{RequestData, ResponseData};

impl ThinServer {
    pub(super) fn session_ext_md(&self, live: &Live<'_>) -> Option<Arc<RwLock<ExtMdRegistry>>> {
        self.lock().get(live.id).map(|s| Arc::clone(&s.ext_md))
    }

    pub(super) fn upload_external(
        &self,
        req: &RequestData,
        live: &Live<'_>,
        kind: ExtMdKind,
    ) -> ResponseData {
        let Some(reg_arc) = self.session_ext_md(live) else {
            return super::wire::session_gone(&req.method, &req.path, live.id);
        };

        let right_name = match kind {
            ExtMdKind::Report => "InteractiveOpenExtReports",
            ExtMdKind::DataProcessor => "InteractiveOpenExtDataProcessors",
        };
        if let Some(right) = md_model::parts::Right::from_name(right_name).map(appobj::Right) {
            let allowed_right =
                self.process
                    .client_call(&self.context(), live.handle, |app, ex| {
                        Ok(app.session_md_right(ex, appobj::RightTarget::Configuration, right))
                    });
            match allowed_right {
                Ok(true) => {}
                Ok(false) => {
                    return exception(
                        400,
                        "Нарушение прав доступа: недостаточно прав для интерактивного открытия внешнего отчета или обработки",
                    );
                }
                Err(e) => return exception(e.status(), &e.to_string()),
            }
        }

        let ct = req
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.as_str());
        let (file_url, payload) = match parse_multipart_file(ct, &req.body) {
            Ok(v) => v,
            Err(e) => return exception(400, &format!("Ошибка загрузки внешнего файла: {e}")),
        };

        let cfg = &self.process.application().model().config;
        let ext = match parse_external(cfg, kind, &file_url, &payload) {
            Ok(v) => v,
            Err(e) => return exception(400, &format!("Ошибка чтения внешнего файла: {e}")),
        };

        let oper_allowed = reg_arc
            .read()
            .ok()
            .is_some_and(|reg| reg.is_opersec_allowed(&ext.signature_b64, 2));
        if !oper_allowed {
            let mut r = answer(
                400,
                Some("application/xml; charset=utf-8"),
                interactive_security_exception_xml(&ext, 2).into_bytes(),
            );
            r.headers
                .push(("Content-Language".to_owned(), "ru".to_owned()));
            return r;
        }

        let location = location_header(&ext);
        if let Ok(mut reg) = reg_arc.write() {
            reg.register(ext);
        }
        let mut r = empty(201);
        r.headers.push(("Location".to_owned(), location));
        r
    }

    pub(super) fn handle_opersec(
        &self,
        req: &RequestData,
        live: &Live<'_>,
        insert: bool,
    ) -> ResponseData {
        let Some(reg_arc) = self.session_ext_md(live) else {
            return super::wire::session_gone(&req.method, &req.path, live.id);
        };
        let (sign, oper) = match parse_opersec_json(&req.body) {
            Ok(v) => v,
            Err(e) => return exception(400, &format!("opersec JSON: {e}")),
        };
        if insert {
            if !sign.is_empty()
                && let Ok(mut reg) = reg_arc.write()
            {
                reg.allow_opersec(sign, oper);
            }
            empty(200)
        } else {
            let ok = reg_arc
                .read()
                .ok()
                .is_some_and(|reg| reg.is_opersec_allowed(&sign, oper));
            let body = if ok {
                b"true".to_vec()
            } else {
                b"false".to_vec()
            };
            let mut r = answer(200, Some("application/json; charset=utf-8"), body);
            r.headers
                .push(("Content-Language".to_owned(), "ru".to_owned()));
            r
        }
    }

    pub(super) fn ext_module_src(&self, live: Option<&Live<'_>>, id: &str) -> Option<Vec<u8>> {
        if !id.starts_with("urn:module:extmd:") {
            return None;
        }
        let l = live?;
        let reg_arc = self.session_ext_md(l)?;
        let reg = reg_arc.read().ok()?;
        reg.module_src(id)
    }

    #[allow(dead_code)]
    fn _xml_ok(body: String) -> ResponseData {
        xml(body)
    }
}
