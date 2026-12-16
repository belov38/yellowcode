use std::sync::Arc;

pub(crate) struct PlatformForm {
    pub(crate) key: &'static str,
    pub(crate) uuid: &'static str,
    pub(crate) name: &'static str,
    pub(crate) form_xml: &'static str,
    pub(crate) last_id: i32,
    pub(crate) collections_first: bool,
    pub(crate) row_actions: bool,
}

impl PlatformForm {
    pub(crate) fn id(&self) -> String {
        if self.key.starts_with("urn:form:") {
            return self.key.to_string();
        }
        format!("urn:form:sys:{}", self.uuid)
    }
}

pub(crate) const SYS_FORM_PREFIX: &str = "sysForm:";

pub(crate) const FORMS: &[PlatformForm] = &[
    super::sysform_find::FORM,
    super::sysform_help::FORM,
    super::sysform_output::FORM,
    super::sysform_storage::LIST_LOAD,
    super::sysform_storage::LIST_SAVE,
    super::sysform_storage::REPORT_LOAD,
    super::sysform_storage::REPORT_SAVE,
    super::sysform_period::FORM,
    super::sysform_period::DIALOG,
    super::sysform_home::FORM,
    super::sysform_url::FORM,
    super::sysform_scale::FORM,
    super::sysform_header::NOTIFICATIONS,
    super::sysform_header::HISTORY,
    super::sysform_favorites::FAVORITES,
    super::sysform_favorites::ADD_LIST,
    super::sysform_allfunc::FORM,
    super::sysform_history::FORM,
    super::sysform_history_filter::FILTER_FORM,
    super::sysform_history_filter::USERS_FORM,
    super::sysform_lock::BLOCKING_FORM,
    super::sysform_lock::CHANGED_FORM,
    super::sysform_settings::FORM,
    super::sysform_dcs_dialogs::AVAILABLE_FIELDS,
    super::sysform_dcs_dialogs::AVAILABLE_FIELDS_85,
    super::sysform_dcs_dialogs::GROUP_FIELDS_ITEM,
    super::sysform_dcs_dialogs::CHANGE_SETTINGS_STRUCTURE,
    super::sysform_dcs_dialogs::COND_APPEARANCE_ITEM,
    super::sysform_dcs_dialogs::COND_APPEARANCE_ITEM_85,
];

pub(crate) fn by_key(key: &str) -> Option<&'static PlatformForm> {
    FORMS.iter().find(|f| {
        f.key == key
            || key
                .strip_prefix("urn:form:sys:")
                .is_some_and(|u| u.eq_ignore_ascii_case(f.uuid))
    })
}

pub(crate) fn by_uuid(id: brace::Guid) -> Option<&'static PlatformForm> {
    let id = id.to_string();
    FORMS.iter().find(|f| f.uuid.eq_ignore_ascii_case(&id))
}

pub(crate) fn collections_first(form_id: &str) -> bool {
    by_key(form_id)
        .filter(|_| form_id.starts_with("urn:form:sys:"))
        .is_some_and(|f| f.collections_first)
}

pub(crate) fn is_platform(form_id: &str) -> bool {
    form_id
        .strip_prefix("urn:form:sys:")
        .is_some_and(|u| FORMS.iter().any(|f| f.uuid.eq_ignore_ascii_case(u)))
        || FORMS
            .iter()
            .any(|f| f.key == form_id && form_id.starts_with("urn:form:"))
}

pub(crate) fn is_platform_like(cfg: &md_model::Configuration, form_id: &str) -> bool {
    is_platform(form_id)
        || super::generated::of_urn(cfg, form_id).is_some_and(|g| {
            matches!(
                g.kind,
                super::generated::GenKind::ReportSettings
                    | super::generated::GenKind::ReportVariant
            )
        })
}

pub(crate) fn commands(f: &PlatformForm) -> Vec<(String, i32)> {
    let Ok(doc) = roxmltree::Document::parse(f.form_xml) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "Command")
        .filter_map(|n| {
            Some((
                n.attribute("name")?.to_string(),
                n.attribute("id")?.parse().ok()?,
            ))
        })
        .collect()
}

pub(crate) fn form_xml(id: brace::Guid) -> Option<Arc<str>> {
    by_uuid(id).map(|f| Arc::from(f.form_xml))
}
