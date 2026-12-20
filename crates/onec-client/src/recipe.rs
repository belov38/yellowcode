use crate::formcall::FormRun;
use crate::value::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipePoll {
    pub procedure: String,
    pub running: Option<String>,
    pub idle_handler: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub command: String,
    pub handler: String,
    pub start: String,
    pub params: Vec<Value>,
    pub poll: RecipePoll,
    pub unknown: Option<String>,
}

#[derive(Clone, Copy)]
pub struct RecipeFinder<'a>(pub &'a dyn Fn(&FormRun) -> Result<Recipe, String>);

impl std::fmt::Debug for RecipeFinder<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecipeFinder")
    }
}

pub(crate) fn raw_structure_field(raw: &str, ns: &str, field: &str) -> Result<Value, String> {
    let text = format!("<w {ns}>{raw}</w>");
    let doc =
        roxmltree::Document::parse(&text).map_err(|e| format!("the value is not read: {e}"))?;
    let value = doc
        .root_element()
        .first_element_child()
        .ok_or("the value is empty")?;
    let folded = crate::value::fold_key(field);
    let property = value
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Property")
        .find(|c| {
            c.attribute("name")
                .is_some_and(|n| crate::value::fold_key(n) == folded)
        })
        .ok_or_else(|| format!("the structure has no field {field}"))?;
    let v = property
        .children()
        .find(|c| c.is_element() && c.tag_name().name() == "Value")
        .ok_or_else(|| format!("the field {field} has no value"))?;
    crate::xml::value_of(v).map_err(|e| format!("the field {field} is not read: {e}"))
}

pub(crate) fn raw_value(raw: &str, ns: &str) -> Option<crate::xml::RawValue> {
    let text = format!("<w {ns}>{raw}</w>");
    let doc = roxmltree::Document::parse(&text).ok()?;
    let value = doc.root_element().first_element_child()?;
    Some(crate::xml::raw_value_of(value))
}
