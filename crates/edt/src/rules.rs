use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

#[derive(Debug, Deserialize)]
pub(crate) struct Rules {
    pub owners: BTreeMap<String, Owner>,
    pub types: BTreeMap<String, String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Owner {
    pub order: Vec<String>,
    #[serde(default)]
    pub defaults: BTreeMap<String, String>,
    #[serde(default)]
    pub ambiguous: Vec<String>,
    #[serde(default)]
    pub maps: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    pub lists: BTreeMap<String, ListRule>,
    #[serde(default)]
    pub generated: Vec<Generated>,
    pub child_objects: Option<Vec<ChildGroup>>,
    #[serde(default)]
    pub picture: BTreeMap<String, BTreeMap<String, String>>,
    pub mobile: Option<Mobile>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ListRule {
    pub pre: String,
    pub post: String,
    #[serde(default)]
    pub map: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Generated {
    #[serde(rename = "type")]
    pub type_name: Option<String>,
    pub category: Option<String>,
    pub edt: Option<String>,
    pub raw: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ChildGroup {
    pub tag: String,
    pub edt: String,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Mobile {
    pub order: Vec<String>,
    #[serde(default)]
    pub default: BTreeMap<String, String>,
}

static RULES: OnceLock<Result<Rules, String>> = OnceLock::new();

pub(crate) fn rules() -> Result<&'static Rules, crate::Error> {
    RULES
        .get_or_init(|| {
            serde_json::from_str(include_str!("../data/rules.json")).map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| crate::Error::Rules(e.clone()))
}
