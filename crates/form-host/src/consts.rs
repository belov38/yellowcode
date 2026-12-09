pub(crate) fn used(items: &[form_model::Item], attr: &str) -> Vec<String> {
    fn walk(items: &[form_model::Item], attr: &str, out: &mut Vec<String>) {
        for it in items {
            if let Some(rest) = it
                .props
                .data_path
                .as_deref()
                .and_then(|p| p.strip_prefix(attr))
                .and_then(|r| r.strip_prefix('.'))
            {
                let name = rest.split('.').next().unwrap_or(rest).to_string();
                if !out
                    .iter()
                    .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
                {
                    out.push(name);
                }
            }
            walk(&it.children, attr, out);
        }
    }
    let mut out = Vec::new();
    walk(items, attr, &mut out);
    out
}

pub(crate) fn used_in(items: &[form_model::Item], attr: &str, text: &str) -> Vec<String> {
    let mut out = used(items, attr);
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    let Some(a) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "Attribute" && n.attribute("name") == Some(attr))
    else {
        return out;
    };
    let fields = a
        .children()
        .filter(|c| c.tag_name().name() == "UseAlways")
        .flat_map(|u| u.children().filter(|c| c.tag_name().name() == "Field"))
        .filter_map(|c| c.text());
    for f in fields {
        let f = f.trim();
        let rest = f
            .strip_prefix(attr)
            .and_then(|r| r.strip_prefix('.'))
            .unwrap_or(f);
        let name = rest.split('.').next().unwrap_or(rest).to_string();
        if !out
            .iter()
            .any(|n| bsl_prim::fold_name(n) == bsl_prim::fold_name(&name))
        {
            out.push(name);
        }
    }
    out
}
