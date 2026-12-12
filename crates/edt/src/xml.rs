pub(crate) type El<'a, 'i> = roxmltree::Node<'a, 'i>;

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) fn local<'a>(e: El<'a, '_>) -> &'a str {
    e.tag_name().name()
}

pub(crate) fn kids<'a, 'i>(e: El<'a, 'i>) -> impl Iterator<Item = El<'a, 'i>> {
    e.children().filter(|c| c.is_element())
}

pub(crate) fn kid(e: El, name: &str) -> Option<String> {
    kids(e)
        .find(|c| local(*c) == name)
        .map(|c| esc(c.text().unwrap_or_default()))
}

pub(crate) fn attr(e: El, name: &str) -> String {
    esc_attr(e.attribute(name).unwrap_or_default())
}

pub(crate) fn esc_attr(t: &str) -> String {
    esc(t).replace('"', "&quot;")
}

pub(crate) fn quote(escaped: &str) -> String {
    escaped.replace('"', "&quot;")
}

pub(crate) fn xsi_type<'a>(e: El<'a, '_>) -> Option<&'a str> {
    e.attribute((XSI, "type"))
}

pub(crate) fn esc(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
