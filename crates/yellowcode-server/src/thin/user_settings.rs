use super::{Live, ThinServer, empty, exception, header, query, refused, values, wire, xml};
use crate::process::ProcessError;
use crate::service::{RequestData, ResponseData};
use appobj::{
    SearchHistoryItem, UserSettingSaveItem, UserSettingValue, UserSettingsError,
    user_settings_delete, user_settings_load, user_settings_load_default, user_settings_save,
    user_settings_save_array, user_settings_version,
};
use bsl_vm::{Arg, Execution, Value};
use md_model::Configuration;
use std::sync::Arc;
use yellowcode_core::service::thin as w;

const CACHE_REVALIDATE: &str = "private, must-revalidate, max-age=0";
const CACHE_IMMUTABLE: &str = "private, max-age=31536000";

fn parse_storage_kind(req: &RequestData) -> u64 {
    let Some(raw) = query(req, "storageKind") else {
        return 0;
    };
    let digits: String = raw
        .trim_start()
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse::<u64>().unwrap_or(0)
}

fn if_none_match_equals(req: &RequestData, etag: &str) -> bool {
    let Some(raw) = header(req, "If-None-Match") else {
        return false;
    };
    let inner = if raw.len() >= 2 && raw.starts_with('"') && raw.ends_with('"') {
        &raw[1..raw.len() - 1]
    } else {
        raw
    };
    inner == etag
}

fn wire_to_appobj(
    ex: &mut Execution,
    wire_val: &w::WireSetting,
) -> Result<Result<UserSettingValue, String>, ProcessError> {
    match wire_val {
        w::WireSetting::Value(v) => match values::from_wire(ex, v)? {
            Ok(val) => Ok(Ok(UserSettingValue::Bsl(val))),
            Err(why) => Ok(Err(why)),
        },
        w::WireSetting::SearchHistory(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match search_value_from_wire(ex, &item.value)? {
                    Ok(val) => out.push(SearchHistoryItem {
                        path: item.path.clone(),
                        comp: item.comp,
                        value: val,
                        pres: item.pres.clone(),
                    }),
                    Err(why) => return Ok(Err(why)),
                }
            }
            Ok(Ok(UserSettingValue::SearchHistory(out)))
        }
        w::WireSetting::WindowSettings(entries) => {
            Ok(Ok(UserSettingValue::WindowSettings(entries.clone())))
        }
        w::WireSetting::HelpSettings { ih, sh } => {
            let ih = match help_list_from_wire(ex, ih)? {
                Ok(v) => v,
                Err(why) => return Ok(Err(why)),
            };
            let sh = match help_list_from_wire(ex, sh)? {
                Ok(v) => v,
                Err(why) => return Ok(Err(why)),
            };
            Ok(Ok(UserSettingValue::HelpSettings { ih, sh }))
        }
        w::WireSetting::ClientSettings {
            flags,
            debug_server_http,
            main_style,
        } => Ok(Ok(UserSettingValue::ClientSettings {
            flags: *flags,
            debug_server_http: debug_server_http.clone(),
            main_style: main_style.clone(),
        })),
        w::WireSetting::GlobalSearchHistory(items) => {
            Ok(Ok(UserSettingValue::GlobalSearchHistory(items.clone())))
        }
    }
}

fn help_list_from_wire(ex: &mut Execution, l: &w::WireValueList) -> values::Converted<Value> {
    let td = &l.value_type;
    if !td.types.is_empty() || td.number.is_some() || td.string.is_some() || td.date.is_some() {
        return Ok(Err("us:HelpSettings: список с типом значений".to_owned()));
    }
    let mut items = Vec::with_capacity(l.items().len());
    for item in l.items() {
        if item.picture.is_some() {
            return Ok(Err("us:HelpSettings: элемент списка с картинкой".to_owned()));
        }
        let v = match values::from_wire(ex, &item.value)? {
            Ok(v) => v,
            Err(why) => return Ok(Err(why)),
        };
        items.push((v, item.presentation.clone(), item.check));
    }
    Ok(Ok(bsl_stdlib::new_value_list(items)))
}

fn help_list_to_wire(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> values::Converted<w::WireValueList> {
    let Some(items) = bsl_stdlib::value_list_items(v) else {
        return Ok(Err("us:HelpSettings: не СписокЗначений".to_owned()));
    };
    let mut l = w::WireValueList::default();
    for (value, presentation, check) in items {
        let wv = match values::to_wire(ex, cfg, &value)? {
            Ok(wv) => wv,
            Err(why) => return Ok(Err(why)),
        };
        let mut item = w::WireListItem::new(wv);
        item.presentation = presentation;
        item.check = check;
        if l.push(item).is_err() {
            return Ok(Err("us:HelpSettings: элемент списка".to_owned()));
        }
    }
    Ok(Ok(l))
}

fn appobj_to_wire(
    ex: &mut Execution,
    cfg: &Configuration,
    val: &UserSettingValue,
) -> Result<Result<w::WireSetting, String>, ProcessError> {
    match val {
        UserSettingValue::Bsl(v) => match values::to_wire(ex, cfg, v)? {
            Ok(wv) => Ok(Ok(w::WireSetting::Value(wv))),
            Err(why) => Ok(Err(why)),
        },
        UserSettingValue::SearchHistory(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match search_value_to_wire(ex, cfg, &item.value)? {
                    Ok(wv) => out.push(w::WireSearchHistoryItem {
                        path: item.path.clone(),
                        comp: item.comp,
                        value: wv,
                        pres: item.pres.clone(),
                    }),
                    Err(why) => return Ok(Err(why)),
                }
            }
            Ok(Ok(w::WireSetting::SearchHistory(out)))
        }
        UserSettingValue::WindowSettings(entries) => {
            Ok(Ok(w::WireSetting::WindowSettings(entries.clone())))
        }
        UserSettingValue::HelpSettings { ih, sh } => {
            let ih = match help_list_to_wire(ex, cfg, ih)? {
                Ok(l) => l,
                Err(why) => return Ok(Err(why)),
            };
            let sh = match help_list_to_wire(ex, cfg, sh)? {
                Ok(l) => l,
                Err(why) => return Ok(Err(why)),
            };
            Ok(Ok(w::WireSetting::HelpSettings {
                ih: Box::new(ih),
                sh: Box::new(sh),
            }))
        }
        UserSettingValue::ClientSettings {
            flags,
            debug_server_http,
            main_style,
        } => Ok(Ok(w::WireSetting::ClientSettings {
            flags: *flags,
            debug_server_http: debug_server_http.clone(),
            main_style: main_style.clone(),
        })),
        UserSettingValue::GlobalSearchHistory(items) => {
            Ok(Ok(w::WireSetting::GlobalSearchHistory(items.clone())))
        }
        UserSettingValue::ClientInterface(_) => Ok(Err(
            "настройки панелей (НастройкиИнтерфейсаКлиентскогоПриложения) через userSettings"
                .to_owned(),
        )),
    }
}

fn answer_of(
    ex: &mut Execution,
    cfg: &Configuration,
    val: &UserSettingValue,
) -> Result<Result<Vec<u8>, String>, ProcessError> {
    Ok(appobj_to_wire(ex, cfg, val)?
        .and_then(|wv| w::build_user_setting_response(&wv).map_err(|e| e.to_string())))
}

fn reads_setting(
    ex: &mut Execution,
    cfg: &Configuration,
    val: &UserSettingValue,
    gone: &mut Option<ProcessError>,
) -> Result<(), String> {
    match answer_of(ex, cfg, val) {
        Ok(read) => read.map(drop),
        Err(e) => {
            let why = e.to_string();
            *gone = Some(e);
            Err(why)
        }
    }
}

const NS_CONFIG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";

fn search_value_from_wire(ex: &mut Execution, v: &w::SearchValue) -> values::Converted<Value> {
    match v {
        w::SearchValue::Value(v) => values::from_wire(ex, v),
        w::SearchValue::Type { ns, name } => {
            let uri = if ns == NS_CONFIG { "" } else { ns.as_str() };
            let mut args = [
                Arg::Val(Value::from(name.as_str())),
                Arg::Val(Value::from(uri)),
            ];
            Ok(match ex.call_global("ИзXMLТипа", &mut args) {
                Ok(t @ Value::Type(_)) => Ok(t),
                _ => Err(format!("тип {{{ns}}}{name} в истории поиска")),
            })
        }
    }
}

fn search_value_to_wire(
    ex: &mut Execution,
    cfg: &Configuration,
    v: &Value,
) -> values::Converted<w::SearchValue> {
    let Value::Type(_) = v else {
        return Ok(values::to_wire(ex, cfg, v)?.map(w::SearchValue::Value));
    };
    let named = ex
        .call_global("XMLТип", &mut [Arg::Val(v.clone())])
        .and_then(|x| {
            Ok((
                ex.get_member(&x, "ИмяТипа")?,
                ex.get_member(&x, "URIПространстваИмен")?,
            ))
        });
    Ok(match named {
        Ok((Value::String(name), Value::String(uri))) => {
            let uri = uri.to_string_lossy();
            Ok(w::SearchValue::Type {
                ns: if uri.is_empty() {
                    NS_CONFIG.to_owned()
                } else {
                    uri
                },
                name: name.to_string_lossy(),
            })
        }
        _ => Err("тип без XML-типа в истории поиска".to_owned()),
    })
}

fn xml_error_response(err: w::XmlError) -> ResponseData {
    match err {
        w::XmlError::UnsupportedType(t) => refused(&format!("userSettings: тип значения {t}")),
        w::XmlError::UnsupportedPart(p) => refused(&format!("userSettings: часть значения {p}")),
        other => exception(400, &other.to_string()),
    }
}

fn storage_error_response(err: UserSettingsError) -> ResponseData {
    match err {
        UserSettingsError::BadRequest(msg) => exception(400, &msg),
        UserSettingsError::NotImplemented(msg) | UserSettingsError::Unread(msg) => refused(&msg),
        UserSettingsError::Internal(msg) => exception(500, &msg),
    }
}

fn call_error_response(req: &RequestData, live: &Live<'_>, err: ProcessError) -> ResponseData {
    match err {
        ProcessError::Gone => wire::session_gone(&req.method, &req.path, live.id),
        other => exception(other.status(), &other.to_string()),
    }
}

impl ThinServer {
    pub(super) fn handle_user_settings(
        &self,
        req: &RequestData,
        live: Option<&Live<'_>>,
    ) -> ResponseData {
        let Some(live) = live else {
            return wire::forbidden(&req.method, &req.path);
        };
        let Some(cmd) = query(req, "cmd") else {
            return refused("userSettings без параметра cmd");
        };
        let method = req.method.as_str();
        if method == "GET" && cmd.eq_ignore_ascii_case("load") {
            self.user_settings_load(req, live)
        } else if method == "GET" && cmd.eq_ignore_ascii_case("loadDefault") {
            self.user_settings_load_default(req, live)
        } else if method == "POST" && cmd.eq_ignore_ascii_case("save") {
            self.user_settings_save(req, live)
        } else if method == "POST" && cmd.eq_ignore_ascii_case("saveArray") {
            self.user_settings_save_array(req, live)
        } else if method == "GET" && cmd.eq_ignore_ascii_case("delete") {
            self.user_settings_delete(req, live)
        } else {
            refused(&format!(
                "неподдерживаемая команда /e1cib/userSettings: {method} cmd={cmd}"
            ))
        }
    }

    fn user_settings_load(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let storage_kind = parse_storage_kind(req);
        let object_key = query(req, "objectKey").unwrap_or_default().to_owned();
        let settings_key = query(req, "settingsKey").unwrap_or_default().to_owned();
        let user_id = query(req, "userID").map(str::to_owned);
        let has_ver = query(req, "ver").is_some();
        let app_arc = Arc::clone(self.process.application());

        enum LoadOutcome {
            NotModified(String),
            NoContent(Option<String>),
            Ok(Option<String>, Vec<u8>),
            StorageErr(UserSettingsError),
            Refuse(String),
        }

        let res = self
            .process
            .client_call_in(&self.context(), live.handle, None, |app, ex| {
                let etag = if has_ver {
                    None
                } else {
                    match user_settings_version(
                        &app_arc,
                        ex,
                        storage_kind,
                        &object_key,
                        &settings_key,
                        user_id.clone(),
                    ) {
                        Ok(v) => Some(v.to_string()),
                        Err(e) => return Ok(LoadOutcome::StorageErr(e)),
                    }
                };
                if let Some(ref tag) = etag
                    && if_none_match_equals(req, tag)
                {
                    return Ok(LoadOutcome::NotModified(tag.clone()));
                }
                match user_settings_load(
                    &app_arc,
                    ex,
                    storage_kind,
                    &object_key,
                    &settings_key,
                    user_id,
                ) {
                    Ok(loaded) => {
                        let out_etag = if has_ver {
                            None
                        } else {
                            Some(loaded.version.to_string())
                        };
                        match loaded.value {
                            None => Ok(LoadOutcome::NoContent(out_etag)),
                            Some(val) => match answer_of(ex, &app.model().config, &val)? {
                                Ok(body) => Ok(LoadOutcome::Ok(out_etag, body)),
                                Err(why) => Ok(LoadOutcome::Refuse(why)),
                            },
                        }
                    }
                    Err(e) => Ok(LoadOutcome::StorageErr(e)),
                }
            });

        let cache = if has_ver {
            CACHE_IMMUTABLE
        } else {
            CACHE_REVALIDATE
        };
        match res {
            Ok(LoadOutcome::NotModified(tag)) => {
                let mut r = empty(304);
                r.headers.push(("ETag".to_owned(), format!("\"{tag}\"")));
                r.headers
                    .push(("Cache-Control".to_owned(), cache.to_owned()));
                r
            }
            Ok(LoadOutcome::NoContent(tag)) => {
                let mut r = empty(204);
                if let Some(tag) = tag {
                    r.headers.push(("ETag".to_owned(), format!("\"{tag}\"")));
                }
                r.headers
                    .push(("Cache-Control".to_owned(), cache.to_owned()));
                r
            }
            Ok(LoadOutcome::Ok(tag, body)) => {
                let mut r = xml(body);
                if let Some(tag) = tag {
                    r.headers.push(("ETag".to_owned(), format!("\"{tag}\"")));
                }
                r.headers
                    .push(("Cache-Control".to_owned(), cache.to_owned()));
                r
            }
            Ok(LoadOutcome::StorageErr(e)) => storage_error_response(e),
            Ok(LoadOutcome::Refuse(why)) => refused(&format!("userSettings?cmd=load: {why}")),
            Err(e) => call_error_response(req, live, e),
        }
    }

    fn user_settings_load_default(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let object_key = query(req, "objectKey").unwrap_or_default().to_owned();
        let app_arc = Arc::clone(self.process.application());

        enum DefaultOutcome {
            NoContent,
            Ok(w::WireSetting),
            StorageErr(UserSettingsError),
            Refuse(String),
        }

        let res = self
            .process
            .client_call_in(&self.context(), live.handle, None, |app, ex| {
                match user_settings_load_default(&app_arc, ex, &object_key) {
                    Ok(None) => Ok(DefaultOutcome::NoContent),
                    Ok(Some(val)) => match appobj_to_wire(ex, &app.model().config, &val)? {
                        Ok(wv) => Ok(DefaultOutcome::Ok(wv)),
                        Err(why) => Ok(DefaultOutcome::Refuse(why)),
                    },
                    Err(e) => Ok(DefaultOutcome::StorageErr(e)),
                }
            });

        match res {
            Ok(DefaultOutcome::NoContent) => empty(204),
            Ok(DefaultOutcome::Ok(wv)) => match w::build_user_setting_response(&wv) {
                Ok(bytes) => xml(bytes),
                Err(e) => xml_error_response(e),
            },
            Ok(DefaultOutcome::StorageErr(e)) => storage_error_response(e),
            Ok(DefaultOutcome::Refuse(why)) => {
                refused(&format!("userSettings?cmd=loadDefault: {why}"))
            }
            Err(e) => call_error_response(req, live, e),
        }
    }

    fn user_settings_save(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        if req.body.is_empty() {
            return exception(400, "HTTP: Bad request");
        }
        let wire_val = match w::parse_user_setting(&req.body) {
            Ok(v) => v,
            Err(e) => return xml_error_response(e),
        };
        let storage_kind = parse_storage_kind(req);
        let object_key = query(req, "objectKey").unwrap_or_default().to_owned();
        let settings_key = query(req, "settingsKey").unwrap_or_default().to_owned();
        let user_id = query(req, "userID").map(str::to_owned);
        let app_arc = Arc::clone(self.process.application());

        enum SaveOutcome {
            Ok,
            StorageErr(UserSettingsError),
            Refuse(String),
        }

        let res = self
            .process
            .client_call_in(&self.context(), live.handle, None, |app, ex| {
                let value = match wire_to_appobj(ex, &wire_val)? {
                    Ok(v) => v,
                    Err(why) => return Ok(SaveOutcome::Refuse(why)),
                };
                let mut gone = None;
                let saved = user_settings_save(
                    &app_arc,
                    ex,
                    storage_kind,
                    &object_key,
                    &settings_key,
                    user_id,
                    &value,
                    &mut |ex, old| reads_setting(ex, &app.model().config, old, &mut gone),
                );
                if let Some(e) = gone {
                    return Err(e);
                }
                match saved {
                    Ok(_) => Ok(SaveOutcome::Ok),
                    Err(e) => Ok(SaveOutcome::StorageErr(e)),
                }
            });

        match res {
            Ok(SaveOutcome::Ok) => empty(200),
            Ok(SaveOutcome::StorageErr(e)) => storage_error_response(e),
            Ok(SaveOutcome::Refuse(why)) => refused(&format!("userSettings?cmd=save: {why}")),
            Err(e) => call_error_response(req, live, e),
        }
    }

    fn user_settings_save_array(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        if req.body.is_empty() {
            return exception(400, "HTTP: Bad request");
        }
        let wire_items = match w::parse_user_settings_array(&req.body) {
            Ok(v) => v,
            Err(e) => return xml_error_response(e),
        };
        let app_arc = Arc::clone(self.process.application());

        enum SaveOutcome {
            Ok,
            StorageErr(UserSettingsError),
            Refuse(String),
        }

        let res = self
            .process
            .client_call_in(&self.context(), live.handle, None, |app, ex| {
                let mut items = Vec::with_capacity(wire_items.len());
                for wi in &wire_items {
                    let value = match wire_to_appobj(ex, &wi.value)? {
                        Ok(v) => v,
                        Err(why) => return Ok(SaveOutcome::Refuse(why)),
                    };
                    items.push(UserSettingSaveItem {
                        storage_kind: wi.storage_kind,
                        object_key: wi.object_key.clone(),
                        settings_key: wi.settings_key.clone(),
                        user: wi.user.clone(),
                        value,
                    });
                }
                let mut gone = None;
                let saved = user_settings_save_array(&app_arc, ex, &items, &mut |ex, old| {
                    reads_setting(ex, &app.model().config, old, &mut gone)
                });
                if let Some(e) = gone {
                    return Err(e);
                }
                match saved {
                    Ok(()) => Ok(SaveOutcome::Ok),
                    Err(e) => Ok(SaveOutcome::StorageErr(e)),
                }
            });

        match res {
            Ok(SaveOutcome::Ok) => empty(200),
            Ok(SaveOutcome::StorageErr(e)) => storage_error_response(e),
            Ok(SaveOutcome::Refuse(why)) => refused(&format!("userSettings?cmd=saveArray: {why}")),
            Err(e) => call_error_response(req, live, e),
        }
    }

    fn user_settings_delete(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let storage_kind = parse_storage_kind(req);
        let object_key = query(req, "objectKey").map(str::to_owned);
        let settings_key = query(req, "settingsKey").map(str::to_owned);
        let user_id = query(req, "userID").map(str::to_owned);
        let app_arc = Arc::clone(self.process.application());

        let res = self
            .process
            .client_call_in(&self.context(), live.handle, None, |_, ex| {
                Ok(user_settings_delete(
                    &app_arc,
                    ex,
                    storage_kind,
                    object_key.as_deref(),
                    settings_key.as_deref(),
                    user_id,
                ))
            });

        match res {
            Ok(Ok(())) => empty(200),
            Ok(Err(e)) => storage_error_response(e),
            Err(e) => call_error_response(req, live, e),
        }
    }
}
