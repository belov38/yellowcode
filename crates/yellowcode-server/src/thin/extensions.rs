use yellowcode_core::service::thin::{EXTENSION_ROOT, ExtensionFacts, ExtensionLogic};

pub(crate) fn facts(logic: &ExtensionLogic, refusal: Option<&str>) -> Vec<appobj::ExtensionFacts> {
    logic.extensions.iter().map(|e| one(e, refusal)).collect()
}

fn one(e: &ExtensionFacts, refusal: Option<&str>) -> appobj::ExtensionFacts {
    let main_model = |what: &str| format!("модель базы собрана без расширений: {what}");
    appobj::ExtensionFacts {
        name: e.name.clone(),
        intercepts: e
            .intercepts
            .iter()
            .map(|x| appobj::ExtensionIntercept {
                module: x.module.clone(),
                annotation: x.annotation.to_string(),
                method: x.method.clone(),
                target: x.target.clone(),
            })
            .collect(),
        subscriptions: e.subscriptions.clone(),
        unreadable: e.unreadable.clone(),
        row: e
            .row
            .as_ref()
            .map(|r| appobj::ExtensionRow {
                id: r.id,
                order: r.order,
                purpose_code: r.purpose_code,
                scope_code: r.scope_code,
                distributed: r.distributed,
            })
            .map_err(Clone::clone),
        info: e
            .info
            .as_ref()
            .map(|i| appobj::ExtensionInfo {
                hash: i.hash,
                unsafe_action_warnings: i.unsafe_action_warnings,
                safe_mode: i.safe_mode,
                security_profile: i.security_profile.clone(),
                synonym: i.synonym.clone(),
                active: i.active,
                main_roles: i.main_roles,
            })
            .map_err(Clone::clone),
        version: e.version.clone(),
        structure: e
            .structure
            .as_ref()
            .map(|s| appobj::ExtensionStructure {
                own: s.own.clone(),
                changed: s.changed.clone(),
            })
            .map_err(Clone::clone),
        managers: match refusal {
            Some(why) => Err(main_model(why)),
            None => e
                .managers
                .as_ref()
                .map(|list| {
                    list.iter()
                        .map(|m| appobj::ExtensionManagerModule {
                            kind: m.kind.clone(),
                            object: m.object.clone(),
                            borrowed: m.borrowed,
                            text: std::sync::Arc::from(m.text.as_str()),
                        })
                        .collect()
                })
                .map_err(Clone::clone),
        },
        modules: match refusal {
            Some(why) => Err(main_model(why)),
            None => e
                .modules
                .as_ref()
                .map(|list| {
                    list.iter()
                        .map(|m| appobj::ExtensionModule {
                            kind: m.kind.clone(),
                            object: m.object.clone(),
                            module: m.module.clone(),
                            text: std::sync::Arc::from(m.text.as_str()),
                        })
                        .collect()
                })
                .map_err(Clone::clone),
        },
        data: e.data.clone(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct StartInfo {
    pub(crate) has_ext: bool,
    pub(crate) ext_names: Vec<String>,
    pub(crate) disabled_ext_names: Vec<String>,
    pub(crate) ext_issues: Vec<String>,
    pub(crate) ext_versions: Vec<String>,
}

fn app_sort_key(e: &appobj::ExtensionFacts, idx: usize) -> (bool, i64, i64, i64, usize) {
    match &e.row {
        Ok(r) => (false, r.purpose_code, r.scope_code, r.order, idx),
        Err(_) => (true, 0, 0, 0, idx),
    }
}

fn logic_sort_key(e: &ExtensionFacts, idx: usize) -> (bool, bool, i64, i64, i64, usize) {
    match &e.row {
        Ok(r) => (
            false,
            r.master_node_empty,
            r.purpose_code,
            r.scope_code,
            r.order,
            idx,
        ),
        Err(_) => (true, true, 0, 0, 0, idx),
    }
}

fn pick_synonym<'a>(synonym: &'a [(String, String)], lang: &str) -> Option<&'a str> {
    synonym
        .iter()
        .find(|(l, _)| l == lang)
        .or_else(|| synonym.first())
        .map(|(_, t)| t.as_str())
        .filter(|s| !s.trim().is_empty())
}

fn display_name(name: &str, synonym: &[(String, String)], version: &str, lang: &str) -> String {
    let base = pick_synonym(synonym, lang).unwrap_or(name);
    if version.trim().is_empty() {
        base.to_owned()
    } else {
        format!("{base} ({version})")
    }
}

fn hex20(hash: &[u8; 20]) -> String {
    hash.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn encode_ext_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn escape_brace_str(s: &str) -> String {
    s.replace('"', "\"\"")
}

pub(crate) fn security_info_b64(
    profile: &str,
    safe_mode: bool,
    unsafe_action_warnings: bool,
    hash: &[u8; 20],
    name: &str,
    synonym: &[(String, String)],
    lang: &str,
) -> String {
    let safe = u8::from(safe_mode);
    let uap = u8::from(unsafe_action_warnings);
    let hash_b64 = super::wire::base64(hash);
    let syn = pick_synonym(synonym, lang).unwrap_or("");
    let text = format!(
        "{{\"{}\",{safe},1,\r\n{{{uap},{hash_b64},\"{}\",\"{}\"}}\r\n}}",
        escape_brace_str(profile),
        escape_brace_str(name),
        escape_brace_str(syn),
    );
    super::wire::brace_base64(&text)
}

pub(crate) fn start_info(facts: &[appobj::ExtensionFacts], lang: &str) -> StartInfo {
    if facts.is_empty() {
        return StartInfo::default();
    }
    let mut ordered: Vec<(usize, &appobj::ExtensionFacts)> = facts.iter().enumerate().collect();
    ordered.sort_by_key(|&(i, e)| app_sort_key(e, i));
    let mut ext_names = Vec::new();
    let mut disabled_ext_names = Vec::new();
    let mut ext_issues = Vec::new();
    let mut applied_versions = Vec::new();
    let mut disabled_versions = Vec::new();
    let severity = if lang == "ru" { "Низкая" } else { "Low" };
    let deactivated = if lang == "ru" {
        "Расширение неактивно и не будет применено"
    } else {
        "Extension is not active and will not be applied"
    };
    for (_, e) in ordered {
        let Ok(info) = &e.info else {
            continue;
        };
        let version = e.version.as_deref().unwrap_or("");
        let shown = display_name(&e.name, &info.synonym, version, lang);
        let ver_hex = hex20(&info.hash);
        if info.active {
            ext_names.push(shown);
            applied_versions.push(ver_hex);
        } else {
            disabled_ext_names.push(shown);
            let title = if version.trim().is_empty() {
                e.name.clone()
            } else {
                format!("{} ({version})", e.name)
            };
            ext_issues.push(format!("{title}: {severity}: {deactivated}"));
            disabled_versions.push(ver_hex);
        }
    }
    applied_versions.extend(disabled_versions);
    StartInfo {
        has_ext: !ext_names.is_empty(),
        ext_names,
        disabled_ext_names,
        ext_issues,
        ext_versions: applied_versions,
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ExtModules {
    pub(crate) own_common: std::collections::HashMap<String, (String, String, String)>,
    pub(crate) own_commands: std::collections::HashMap<String, (String, String, String)>,
    pub(crate) borrowed_common: Vec<(String, String, String, String, Vec<u8>, String)>,
    pub(crate) application: Vec<(String, String, String, Vec<u8>, String)>,
    pub(crate) own_data_ids: std::collections::HashSet<String>,
    pub(crate) confver_salt: Vec<u8>,
}

impl ExtModules {
    pub(crate) fn from_logic(logic: &ExtensionLogic, lang: &str) -> Self {
        let mut out = Self::default();
        if logic.extensions.is_empty() {
            return out;
        }
        let mut ordered: Vec<(usize, &ExtensionFacts)> =
            logic.extensions.iter().enumerate().collect();
        ordered.sort_by_key(|&(i, e)| logic_sort_key(e, i));
        for (_, e) in ordered {
            let Ok(info) = &e.info else {
                continue;
            };
            out.confver_salt.extend_from_slice(&info.hash);
            out.confver_salt.push(u8::from(info.active));
            out.confver_salt.push(u8::from(info.safe_mode));
            if let Ok(r) = &e.row {
                out.confver_salt
                    .extend_from_slice(&r.purpose_code.to_le_bytes());
                out.confver_salt
                    .extend_from_slice(&r.scope_code.to_le_bytes());
            }
            if !info.active {
                continue;
            }
            let enc = encode_ext_name(&e.name);
            let sec = security_info_b64(
                &info.security_profile,
                info.safe_mode,
                info.unsafe_action_warnings,
                &info.hash,
                &e.name,
                &info.synonym,
                lang,
            );
            for (kind, _name, entry_id) in &e.own_entries {
                if kind == "CommonModule" {
                    out.own_common.insert(
                        entry_id.to_string(),
                        (e.name.clone(), enc.clone(), sec.clone()),
                    );
                } else if kind == "CommonCommand" {
                    out.own_commands.insert(
                        entry_id.to_string(),
                        (e.name.clone(), enc.clone(), sec.clone()),
                    );
                } else {
                    out.own_data_ids.insert(entry_id.to_string());
                }
            }
            if let Ok(mods) = &e.modules {
                for m in mods {
                    if m.kind == EXTENSION_ROOT && m.module == "ManagedApplicationModule" {
                        out.application.push((
                            m.entry_id.to_string(),
                            e.name.clone(),
                            enc.clone(),
                            m.text.as_bytes().to_vec(),
                            sec.clone(),
                        ));
                    }
                    if m.kind == "CommonModule" && m.module == "Module" {
                        out.borrowed_common.push((
                            m.object.to_lowercase(),
                            m.entry_id.to_string(),
                            e.name.clone(),
                            enc.clone(),
                            m.text.as_bytes().to_vec(),
                            sec.clone(),
                        ));
                    }
                }
            }
        }
        out
    }
}

fn unread_note(e: &ExtensionFacts) -> Option<String> {
    let active = matches!(&e.info, Ok(info) if info.active);
    let why = match (&e.unreadable, &e.modules) {
        (Some(why), _) | (None, Err(why)) if active => why,
        _ => return None,
    };
    Some(format!(
        "yellowcode: the modules of the extension {:?} are not read ({why}): none of its interceptors is called, those of the session module (УстановкаПараметровСеанса) too",
        e.name
    ))
}

pub(crate) fn register_adopted_forms(
    config: &md_model::Configuration,
    logic: &ExtensionLogic,
    lang: &str,
) {
    if logic.extensions.is_empty() {
        return;
    }
    let mut ordered: Vec<(usize, &ExtensionFacts)> = logic.extensions.iter().enumerate().collect();
    ordered.sort_by_key(|&(i, e)| logic_sort_key(e, i));
    let mut by_form: std::collections::HashMap<
        brace::Guid,
        Vec<form_host::proto::adopted::AdoptedFormLayer>,
    > = std::collections::HashMap::new();
    for (_, e) in ordered {
        let Ok(info) = &e.info else {
            continue;
        };
        if let Some(note) = unread_note(e) {
            eprintln!("{note}");
        }
        if info.active && info.safe_mode && e.intercepts_on_server() {
            eprintln!(
                "yellowcode: the extension {:?} runs in safe mode: its interceptors of server methods are not called, as in 1C",
                e.name
            );
        }
        if !info.active || e.adopted_forms.is_empty() {
            continue;
        }
        let enc = encode_ext_name(&e.name);
        let sec = security_info_b64(
            &info.security_profile,
            info.safe_mode,
            info.unsafe_action_warnings,
            &info.hash,
            &e.name,
            &info.synonym,
            lang,
        );
        for af in &e.adopted_forms {
            let Some(base_id) = resolve_base_form_id(
                config,
                af.base_form_id,
                &af.owner_kind,
                &af.owner_name,
                &af.form_name,
            ) else {
                continue;
            };
            by_form
                .entry(base_id)
                .or_default()
                .push(form_host::proto::adopted::AdoptedFormLayer {
                    ext_name: e.name.clone(),
                    encoded_ext_name: enc.clone(),
                    security_info: sec.clone(),
                    ext_form_id: af.ext_form_id,
                    form_xml: af.form_xml.clone(),
                    source: af.source.clone(),
                    safe_mode: info.safe_mode,
                    events: af
                        .events
                        .iter()
                        .map(|ev| form_host::proto::adopted::AdoptedFormEvent {
                            event_guid: ev.event_guid,
                            handler: ev.handler.clone(),
                            call_type: ev.call_type,
                        })
                        .collect(),
                });
        }
    }
    if !by_form.is_empty() {
        form_host::proto::adopted::register(config, by_form);
    }
}

fn resolve_base_form_id(
    config: &md_model::Configuration,
    base_form_id: Option<brace::Guid>,
    owner_kind: &str,
    owner_name: &str,
    form_name: &str,
) -> Option<brace::Guid> {
    if let Some(id) = base_form_id {
        let exists = config.objects.iter().any(|o| {
            (o.kind == md_model::MdKind::CommonForm && o.id == id)
                || o.forms.iter().any(|f| f.id == id)
        });
        if exists {
            return Some(id);
        }
    }
    let owner_low = owner_name.to_lowercase();
    let form_low = form_name.to_lowercase();
    if owner_kind == "CommonForm" {
        return config
            .objects
            .iter()
            .find(|o| o.kind == md_model::MdKind::CommonForm && o.name.to_lowercase() == owner_low)
            .map(|o| o.id);
    }
    config
        .objects
        .iter()
        .find(|o| format!("{:?}", o.kind) == owner_kind && o.name.to_lowercase() == owner_low)
        .and_then(|o| {
            o.forms
                .iter()
                .find(|f| f.name.to_lowercase() == form_low)
                .map(|f| f.id)
        })
}
