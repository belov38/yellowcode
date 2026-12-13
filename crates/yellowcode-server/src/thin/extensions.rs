use yellowcode_core::service::thin::{ExtensionFacts, ExtensionLogic};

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

pub(crate) struct StartInfo {
    pub(crate) name: String,
    pub(crate) version: String,
}

pub(crate) fn start_info(facts: &[appobj::ExtensionFacts], lang: &str) -> Option<StartInfo> {
    let [e] = facts else {
        return None;
    };
    let info = e.info.as_ref().ok()?;
    let version = e.version.as_ref().ok()?;
    let synonym = info
        .synonym
        .iter()
        .find(|(l, _)| l == lang)
        .or_else(|| info.synonym.first())
        .map(|(_, t)| t.as_str())
        .unwrap_or(e.name.as_str());
    Some(StartInfo {
        name: format!("{synonym} ({version})"),
        version: info.hash.iter().map(|b| format!("{b:02x}")).collect(),
    })
}
