use super::{Child, MdObject, Value};
use md_model::Prop;
use mdschema::Codec;

const WORDS: &[(&str, &[&str])] = &[
    ("AutoUse", &["DontUse", "Use"]),
    (
        "ChoiceFoldersAndItems",
        &["Folders", "FoldersAndItems", "Items"],
    ),
    (
        "ConfigurationExtensionsSeparation",
        &["DontUse", "Separate"],
    ),
    ("DataHistory", &["DontUse", "Use"]),
    ("DataSeparation", &["DontUse", "Separate"]),
    ("FillChecking", &["DontCheck", "ShowError"]),
    (
        "Indexing",
        &["DontIndex", "Index", "IndexWithAdditionalOrder"],
    ),
    ("NumberAllowedLength", &["Fixed", "Variable"]),
    (
        "ReturnValuesReuse",
        &["DontUse", "DuringRequest", "DuringSession"],
    ),
    ("SearchStringModeOnInputByString", &["AnyPart", "Begin"]),
    (
        "SeparatedDataUse",
        &["Independently", "IndependentlyAndSimultaneously"],
    ),
    ("Use", &["ForFolder", "ForFolderAndItem", "ForItem"]),
];

const CONTENT_USE: &[&str] = &["Auto", "DontUse", "Use"];

fn in_props(props: &[Prop]) -> Option<String> {
    props.iter().find_map(|p| {
        let t = match (p.codec, &p.value) {
            (Codec::Enum, Value::Text(t)) => t.as_str(),
            (Codec::Enum, Value::Xml(e)) => e.text.as_deref().unwrap_or(""),
            _ => return None,
        };
        let (_, words) = WORDS.iter().find(|(name, _)| *name == p.name)?;
        (!words.contains(&t)).then(|| format!("неизвестное значение {t:?} свойства {}", p.name))
    })
}

fn in_children(children: &[Child]) -> Option<String> {
    children.iter().find_map(|c| {
        in_props(&c.props)
            .or_else(|| in_children(&c.children))
            .map(|what| format!("{}: {what}", c.name))
    })
}

fn in_content(o: &MdObject) -> Option<String> {
    if o.kind != md_model::MdKind::CommonAttribute {
        return None;
    }
    let Some(Value::Xml(content)) = o.prop("Content") else {
        return None;
    };
    content
        .children
        .iter()
        .flat_map(|item| &item.children)
        .filter(|c| c.name == "xr:Use")
        .filter_map(|c| c.text.as_deref())
        .find(|t| !CONTENT_USE.contains(t))
        .map(|t| format!("неизвестное значение {t:?} свойства Content.Use"))
}

pub(super) fn unknown(o: &MdObject) -> Option<String> {
    in_props(&o.props)
        .or_else(|| in_children(&o.children))
        .or_else(|| in_content(o))
        .map(|what| format!("{}.{}: {what}", o.kind.as_str(), o.name))
}
