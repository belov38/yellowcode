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
