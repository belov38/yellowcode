use brace::Node;

use super::decode;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoredProp {
    Str(String),
    Bool(bool),
    Num(String),
    Undefined,
    StrList(Vec<(String, String)>),
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoredForm {
    pub bag: Vec<(u32, StoredProp)>,
    pub table_commands: Vec<(i64, Vec<String>)>,
    pub paths: Vec<(i64, String, Vec<String>)>,
}

const VALUE_LIST: &str = "4772b3b4-f4a3-49c0-a1a5-8cb5961511a3";

const TABLE_COMMAND_SET: usize = 56;

const ITEM_DATA_PATH: usize = 11;

pub fn stored_form_of(root: &Node) -> Option<StoredForm> {
    let d = decode::decode_form(root)?;
    let bag = d
        .ext()
        .into_iter()
        .filter_map(|(k, v)| Some((k.parse().ok()?, prop(v))))
        .collect();
    let mut table_commands = Vec::new();
    let mut paths = Vec::new();
    for it in d.items() {
        let Ok(id) = it.id_text.parse::<i64>() else {
            continue;
        };
        if it.class == Some("Table")
            && let Some(set) = it.body.get(TABLE_COMMAND_SET).and_then(counted)
        {
            let ids: Vec<String> = set
                .iter()
                .filter_map(|g| g.text().map(str::to_string))
                .collect();
            if !ids.is_empty() {
                table_commands.push((id, ids));
            }
        }
        if matches!(it.class, Some("Table" | "Field"))
            && let Some(steps) = it.body.get(ITEM_DATA_PATH).and_then(counted)
            && let Some((first, rest)) = steps.split_first()
            && let Some(attr) = step(first)
                .and_then(|s| s.parse::<i64>().ok())
                .and_then(|a| d.attrs.iter().find(|r| r.id == Some(a)))
        {
            let rest: Option<Vec<String>> = rest.iter().map(step).collect();
            if let Some(rest) = rest {
                paths.push((id, attr.name.clone(), rest));
            }
        }
    }
    Some(StoredForm {
        bag,
        table_commands,
        paths,
    })
}

fn counted(n: &Node) -> Option<&[Node]> {
    let l = n.as_list()?;
    let (count, rest) = l.split_first()?;
    (usize::try_from(count.as_i64()?).ok()? == rest.len()).then_some(rest)
}

fn step(n: &Node) -> Option<String> {
    match n.as_list()? {
        [id] => Some(id.text()?.to_string()),
        [kind, uuid] => Some(format!("{}:{}", kind.text()?, uuid.text()?)),
        _ => None,
    }
}

fn prop(v: &Node) -> StoredProp {
    let Some(l) = v.as_list() else {
        return StoredProp::Other;
    };
    match l {
        [t] if t.as_str() == Some("U") => StoredProp::Undefined,
        [t, x] if t.as_str() == Some("S") => x
            .as_str()
            .map_or(StoredProp::Other, |s| StoredProp::Str(s.to_string())),
        [t, x] if t.as_str() == Some("B") => match x.as_atom() {
            Some("0") => StoredProp::Bool(false),
            Some("1") => StoredProp::Bool(true),
            _ => StoredProp::Other,
        },
        [t, x] if t.as_str() == Some("N") => x
            .as_atom()
            .map_or(StoredProp::Other, |s| StoredProp::Num(s.to_string())),
        [t, ty, body] if t.as_str() == Some("#") && ty.text() == Some(VALUE_LIST) => {
            value_list(body).map_or(StoredProp::Other, StoredProp::StrList)
        }
        _ => StoredProp::Other,
    }
}

fn value_list(body: &Node) -> Option<Vec<(String, String)>> {
    let items = counted(body.at(4)?)?;
    items
        .iter()
        .map(|it| {
            let item = it.at(1)?;
            let presentation = item.at(0)?.as_str()?.to_string();
            let value = item.at(2)?;
            (value.at(0)?.as_str()? == "S" && value.as_list()?.len() == 2)
                .then(|| Some((value.at(1)?.as_str()?.to_string(), presentation)))?
        })
        .collect()
}
