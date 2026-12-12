use crate::model::{Value, XmlElem};
use brace::Node;

const MAX_PAIRS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeadersEncodeError {
    WrongValue,
    InvalidShape,
    ResourceLimit,
}

fn string_leaf(name: &str, text: &str) -> XmlElem {
    let mut e = XmlElem::new(name).with_attr("xsi:type", "xs:string");
    if !text.is_empty() {
        e.text = Some(text.into());
    }
    e
}

pub(crate) fn headers_elem(tag: &str, pairs: &[(&str, &str)]) -> XmlElem {
    let mut root = XmlElem::new(tag).with_attr("xsi:type", "xr:ValueList");
    for (key, value) in pairs {
        root = root.child(
            XmlElem::new("xr:Item")
                .child(XmlElem::new("xr:Presentation"))
                .child(XmlElem::leaf("xr:CheckState", "0"))
                .child(
                    XmlElem::new("xr:Value")
                        .with_attr("xsi:type", "v8:KeyAndValue")
                        .child(string_leaf("v8:Key", key))
                        .child(string_leaf("v8:Value", value)),
                ),
        );
    }
    root
}

pub(crate) fn decode_headers(tag: &str, v: &Node) -> Option<XmlElem> {
    let l = v.as_list()?;
    let n = super::codecs::count(l.first()?)?;
    if n > MAX_PAIRS || l.len() != n.checked_mul(2)?.checked_add(1)? {
        return None;
    }
    let mut pairs = Vec::with_capacity(n);
    for [key, value] in l.get(1..)?.as_chunks::<2>().0 {
        let (Node::Str(key), Node::Str(value)) = (key, value) else {
            return None;
        };
        pairs.push((key.as_str(), value.as_str()));
    }
    Some(headers_elem(tag, &pairs))
}

fn leaf_text<'a>(e: &'a XmlElem, name: &str) -> Result<&'a str, HeadersEncodeError> {
    if e.name != name
        || !matches!(e.attrs.as_slice(), [(a, t)] if a == "xsi:type" && t == "xs:string")
        || !e.children.is_empty()
        || e.expanded
    {
        return Err(HeadersEncodeError::InvalidShape);
    }
    Ok(e.text.as_deref().unwrap_or_default())
}

pub(crate) fn headers_pairs<'a>(
    tag: &str,
    root: &'a XmlElem,
) -> Result<Vec<(&'a str, &'a str)>, HeadersEncodeError> {
    if root.name != tag
        || !matches!(root.attrs.as_slice(), [(a, t)] if a == "xsi:type" && t == "xr:ValueList")
        || root.text.is_some()
        || root.expanded
    {
        return Err(HeadersEncodeError::InvalidShape);
    }
    if root.children.len() > MAX_PAIRS {
        return Err(HeadersEncodeError::ResourceLimit);
    }
    let mut pairs = Vec::new();
    pairs
        .try_reserve_exact(root.children.len())
        .map_err(|_| HeadersEncodeError::ResourceLimit)?;
    for item in &root.children {
        let [presentation, check, value] = item.children.as_slice() else {
            return Err(HeadersEncodeError::InvalidShape);
        };
        let [key_elem, value_elem] = value.children.as_slice() else {
            return Err(HeadersEncodeError::InvalidShape);
        };
        if item.name != "xr:Item"
            || !item.attrs.is_empty()
            || item.text.is_some()
            || *presentation != XmlElem::new("xr:Presentation")
            || *check != XmlElem::leaf("xr:CheckState", "0")
            || value.name != "xr:Value"
            || !matches!(value.attrs.as_slice(), [(a, t)] if a == "xsi:type" && t == "v8:KeyAndValue")
            || value.text.is_some()
        {
            return Err(HeadersEncodeError::InvalidShape);
        }
        pairs.push((
            leaf_text(key_elem, "v8:Key")?,
            leaf_text(value_elem, "v8:Value")?,
        ));
    }
    Ok(pairs)
}

pub(crate) fn encode_headers(tag: &str, value: &Value) -> Result<Node, HeadersEncodeError> {
    let Value::Xml(root) = value else {
        return Err(HeadersEncodeError::WrongValue);
    };
    let pairs = headers_pairs(tag, root)?;
    let count = i64::try_from(pairs.len()).map_err(|_| HeadersEncodeError::ResourceLimit)?;
    let mut nodes = Vec::new();
    nodes
        .try_reserve_exact(pairs.len() * 2 + 1)
        .map_err(|_| HeadersEncodeError::ResourceLimit)?;
    nodes.push(Node::int(count));
    for (key, value) in pairs {
        nodes.push(Node::str(key));
        nodes.push(Node::str(value));
    }
    Ok(Node::list(nodes))
}
