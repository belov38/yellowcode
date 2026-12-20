use roxmltree::Document;

use crate::answer::NS_WS;
use crate::object::ObjectError;
use crate::session::{Session, SessionError};
use crate::value::{NS_CONFIG, Ref};
use crate::xml::{self, escape_attr};

const TABLE: &str = "517176aa-fa82-48ec-a728-487a8ef8c8c2";

fn ref_type(r: &Ref) -> String {
    let ty = r.type_name();
    match ty.known_prefix() {
        Some(p) => format!("{p}:{}", ty.local()),
        None => format!("cfg:{}", ty.local()),
    }
}

pub(crate) fn mark_now_body(r: &Ref) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
         xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:type=\"{}\">{}</request>",
        escape_attr(&ref_type(r)),
        r.uuid()
    )
}

pub(crate) fn mark_body(r: &Ref, new: bool) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><form>00000000-0000-0000-0000-000000000000</form>\
         <table>{TABLE}</table><current xsi:type=\"{}\">{}</current><mark>true</mark><newMark>{new}</newMark>\
         <needBlock>false</needBlock></request>",
        escape_attr(&ref_type(r)),
        r.uuid()
    )
}

pub(crate) fn delete_body(r: &Ref) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><form>00000000-0000-0000-0000-000000000000</form>\
         <table>{TABLE}</table><current xsi:type=\"{}\">{}</current><mark>false</mark><newMark>true</newMark>\
         <needBlock>true</needBlock></request>",
        escape_attr(&ref_type(r)),
        r.uuid()
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteRefused {
    pub reason: Option<String>,
    pub text: String,
}

fn delete_answer(status: u16, body: &[u8]) -> Result<Result<String, DeleteRefused>, ObjectError> {
    let bad = |why: String| ObjectError::WriteAnswer(format!("misc/delete: HTTP {status}: {why}"));
    if status == 204 {
        return Err(bad("nothing deleted (no list table)".to_string()));
    }
    let text = xml::value_text(body);
    let doc = Document::parse(&text).map_err(|e| bad(e.to_string()))?;
    let root = doc.root_element();
    if xml::is_exception(body) {
        let mut texts: Vec<String> = root
            .descendants()
            .filter(|n| n.tag_name().name() == "descr")
            .filter_map(|n| n.text())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect();
        texts.dedup();
        return Ok(Err(DeleteRefused {
            reason: root.attribute("reason").map(str::to_string),
            text: texts.join(": "),
        }));
    }
    if status != 200 || root.tag_name().name() != "request" {
        return Err(bad(format!(
            "<{}> is not the answer of a delete",
            root.tag_name().name()
        )));
    }
    let item = root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "item")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|t| !t.is_empty());
    Ok(match item {
        Some(link) => Ok(link.to_string()),
        None => Err(DeleteRefused {
            reason: None,
            text: "the server did not delete the object (no item in its answer)".to_string(),
        }),
    })
}

pub(crate) fn post_body(r: &Ref, post: bool, operational: bool) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><request xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CONFIG}\" \
         xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><current xsi:type=\"{}\">{}</current>\
         <post>{post}</post><operational>{operational}</operational></request>",
        escape_attr(&ref_type(r)),
        r.uuid()
    )
}

fn mark_now_answer(status: u16, body: &[u8]) -> Result<bool, ObjectError> {
    let text = xml::value_text(body);
    let bad =
        |why: &str| ObjectError::WriteAnswer(format!("misc/deleteMark: HTTP {status}: {why}"));
    if status != 200 {
        return Err(bad("not 200"));
    }
    let doc = Document::parse(&text).map_err(|e| bad(&e.to_string()))?;
    match doc.root_element().text().map(str::trim) {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        _ => Err(bad("no boolean")),
    }
}

fn mark_answer(status: u16, body: &[u8]) -> Result<Result<String, String>, ObjectError> {
    let text = xml::value_text(body);
    let doc = Document::parse(&text)
        .map_err(|e| ObjectError::WriteAnswer(format!("misc/delete: {e}")))?;
    let root = doc.root_element();
    if xml::is_exception(body) {
        let descr = root
            .descendants()
            .find(|n| n.tag_name().name() == "descr")
            .and_then(|n| n.text())
            .unwrap_or("")
            .to_string();
        return Ok(Err(descr));
    }
    if status != 200 || root.tag_name().name() != "request" {
        return Err(ObjectError::WriteAnswer(format!(
            "misc/delete: HTTP {status}, <{}> is not the answer of a mark",
            root.tag_name().name()
        )));
    }
    Ok(Ok(root
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "item")
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string()))
}

impl<R: crate::session::RandomSource> Session<R> {
    pub fn deletion_mark(&mut self, r: &Ref) -> Result<bool, SessionError> {
        let req = crate::body::zstd_compress(mark_now_body(r).as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step_once(
            "misc/deleteMark",
            "POST",
            "/e1cib/misc?cmd=deleteMark",
            &h,
            &req,
            &[200],
        )?;
        let decoded = Self::decoded(&resp)?;
        Ok(mark_now_answer(resp.status, &decoded)?)
    }

    pub fn set_deletion_mark(
        &mut self,
        r: &Ref,
        new: bool,
    ) -> Result<Result<String, String>, SessionError> {
        let req = crate::body::zstd_compress(mark_body(r, new).as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step_once(
            "misc/delete",
            "POST",
            "/e1cib/misc?cmd=delete",
            &h,
            &req,
            &[200, 400, 500],
        )?;
        let decoded = Self::decoded(&resp)?;
        Ok(mark_answer(resp.status, &decoded)?)
    }

    pub fn delete_object(
        &mut self,
        r: &Ref,
    ) -> Result<Result<String, DeleteRefused>, SessionError> {
        let req = crate::body::zstd_compress(delete_body(r).as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step_once(
            "misc/delete",
            "POST",
            "/e1cib/misc?cmd=delete",
            &h,
            &req,
            &[200, 204, 400, 500],
        )?;
        let decoded = Self::decoded(&resp)?;
        Ok(delete_answer(resp.status, &decoded)?)
    }

    pub fn post_document(
        &mut self,
        r: &Ref,
        post: bool,
        operational: bool,
    ) -> Result<Result<String, String>, SessionError> {
        let req = crate::body::zstd_compress(post_body(r, post, operational).as_bytes());
        let h = self.headers("application/xml", true, true);
        let resp = self.step_once(
            "misc/post",
            "POST",
            "/e1cib/misc?cmd=post",
            &h,
            &req,
            &[200, 400, 500],
        )?;
        let decoded = Self::decoded(&resp)?;
        Ok(mark_answer(resp.status, &decoded)?)
    }

    pub fn form_list_refresh_record(
        &mut self,
        run: &mut crate::formcall::FormRun,
        table: i64,
        key: &crate::dlist::RecordKey,
    ) -> Result<(), SessionError> {
        let form = run.list_form(table).ok_or_else(|| {
            SessionError::Protocol(format!(
                "the table {table} shows no dynamic list the form opened with"
            ))
        })?;
        let types = run.list_type_index();
        let pending = run.take_list_pending_settings(form.data_path);
        let q = crate::dlist::DlistQuery {
            form: &form,
            forward: true,
            backward: true,
            page: 22,
            position: crate::dlist::Position::AtRecord(key.clone()),
            settings: pending.as_deref().map(|s| (s, form.changes_version)),
            period: form.period.as_ref(),
            refresh: true,
            choice_mode: false,
        };
        let req = crate::body::zstd_compress(&crate::dlist::dlist_query(&q));
        let h = self.headers("application/xml", true, true);
        let resp = self.step("dlist", "POST", "/e1cib/dlist?cmd=query", &h, &req, &[200])?;
        let decoded = Self::decoded(&resp)?;
        let portion = crate::dlist::parse_dlist(&decoded, &form.descr, &types)?;
        run.replace_list_portion(table, &portion);
        Ok(())
    }

    pub fn form_list_refresh(
        &mut self,
        run: &mut crate::formcall::FormRun,
        table: i64,
        current: &Ref,
    ) -> Result<(), SessionError> {
        let form = run.list_form(table).ok_or_else(|| {
            SessionError::Protocol(format!(
                "the table {table} shows no dynamic list the form opened with"
            ))
        })?;
        let types = run.list_type_index();
        let pending = run.take_list_pending_settings(form.data_path);
        let position = if run.list_is_grouped(table) {
            crate::dlist::Position::GroupedAt(current.clone())
        } else {
            crate::dlist::Position::At(current.clone())
        };
        let q = crate::dlist::DlistQuery {
            form: &form,
            forward: true,
            backward: true,
            page: 22,
            position,
            settings: pending.as_deref().map(|s| (s, form.changes_version)),
            period: form.period.as_ref(),
            refresh: true,
            choice_mode: false,
        };
        let req = crate::body::zstd_compress(&crate::dlist::dlist_query(&q));
        let h = self.headers("application/xml", true, true);
        let resp = self.step("dlist", "POST", "/e1cib/dlist?cmd=query", &h, &req, &[200])?;
        let decoded = Self::decoded(&resp)?;
        let portion = crate::dlist::parse_dlist(&decoded, &form.descr, &types)?;
        run.replace_list_portion(table, &portion);
        Ok(())
    }
}
