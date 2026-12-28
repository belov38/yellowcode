use super::descr::{Descr, FieldKind};
use super::xml::escape;

const NS_SET: &str = "http://v8.1c.ru/8.1/data-composition-system/settings";
const NS_COR: &str = "http://v8.1c.ru/8.1/data-composition-system/core";
const NS_V8: &str = "http://v8.1c.ru/8.1/data/core";
const NS_V8UI: &str = "http://v8.1c.ru/8.1/data/ui";
const NS_XR: &str = "http://v8.1c.ru/8.3/xcf/readable";
const NS_CFG: &str = "http://v8.1c.ru/8.1/data/enterprise/current-config";
const NS_XS: &str = "http://www.w3.org/2001/XMLSchema";
const NS_XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

const SETTINGS_ROOT: &str = "<settings xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\">";

const CALL_SETTINGS_ROOT: &str = "<settings xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" \
xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\">";

const SESSION_LANG: &str = "ru";

const APPEARANCE_PARAM_RU: &[(&str, &str)] = &[
    ("BackColor", "ЦветФона"),
    ("TextColor", "ЦветТекста"),
    ("Font", "Шрифт"),
    ("Text", "Текст"),
    ("Visible", "Видимость"),
    ("Enabled", "Доступность"),
    ("ReadOnly", "ТолькоПросмотр"),
    ("Show", "Отображать"),
    ("Format", "Формат"),
    ("MarkIncomplete", "ОтметкаНезаполненного"),
    ("MarkNegative", "ОтметкаОтрицательных"),
    ("Picture", "Картинка"),
    ("PictureSize", "РазмерКартинки"),
    ("PictureOutput", "ВыводитьКартинку"),
    ("HorizontalAlign", "ГоризонтальноеПоложение"),
    ("VerticalAlign", "ВертикальноеПоложение"),
    ("Border", "Граница"),
    ("BorderColor", "ЦветГраницы"),
    ("Placement", "Размещение"),
    ("Orientation", "Ориентация"),
    ("Indent", "Отступ"),
    ("AutoIndent", "АвтоОтступ"),
    ("MinWidth", "МинимальнаяШирина"),
    ("MaxWidth", "МаксимальнаяШирина"),
    ("MinHeight", "МинимальнаяВысота"),
    ("MaxHeight", "МаксимальнаяВысота"),
    ("MarkType", "ВидОтметки"),
    ("MarkColor", "ЦветОтметки"),
    ("ShowOutput", "Выводить"),
];

pub(crate) type ListFieldPath<'a> = &'a dyn Fn(&str) -> Option<(Vec<String>, Vec<String>, String)>;

pub(crate) fn opening_part(
    form_text: &str,
    d: &Descr,
    offset: i64,
    lists: ListFieldPath,
) -> String {
    let Ok(doc) = xml_tree::parse(form_text.trim_start_matches('\u{feff}')) else {
        return String::new();
    };
    match described_node(&doc) {
        Some(ca) => part_of(ca, d, offset, lists, true, SETTINGS_ROOT),
        None => String::new(),
    }
}

pub(crate) fn described_part_of_call(form_text: &str, d: &Descr, lists: ListFieldPath) -> String {
    let Ok(doc) = xml_tree::parse(form_text.trim_start_matches('\u{feff}')) else {
        return String::new();
    };
    match described_node(&doc) {
        Some(ca) => part_of(ca, d, 0, lists, true, CALL_SETTINGS_ROOT),
        None => String::new(),
    }
}

pub(crate) fn has_described(form_text: &str) -> bool {
    form_text.contains("ConditionalAppearance")
        && xml_tree::parse(form_text.trim_start_matches('\u{feff}'))
            .is_ok_and(|doc| described_node(&doc).is_some())
}

fn described_node<'a, 'i>(doc: &'a roxmltree::Document<'i>) -> Option<roxmltree::Node<'a, 'i>> {
    doc.root_element()
        .descendants()
        .find(|n| {
            n.is_element()
                && n.tag_name().name() == "ConditionalAppearance"
                && n.parent_element()
                    .is_some_and(|p| p == doc.root_element() || p.tag_name().name() == "Attributes")
        })
        .filter(|ca| ca.children().any(|n| n.is_element()))
}

pub(crate) fn described_settings(form_text: &str) -> Option<String> {
    let doc = xml_tree::parse(form_text.trim_start_matches('\u{feff}')).ok()?;
    let ca = described_node(&doc)?;
    let mut out = format!(
        "<Settings xmlns=\"{NS_SET}\" xmlns:dcscor=\"{NS_COR}\" xmlns:v8=\"{NS_V8}\" xmlns:v8ui=\"{NS_V8UI}\" \
xmlns:cfg=\"{NS_CFG}\" xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" \
xmlns:pal=\"http://v8.1c.ru/8.1/data/ui/colors/palette\" xmlns:style=\"http://v8.1c.ru/8.1/data/ui/style\" \
xmlns:sys=\"http://v8.1c.ru/8.1/data/ui/fonts/system\" xmlns:web=\"http://v8.1c.ru/8.1/data/ui/colors/web\" \
xmlns:win=\"http://v8.1c.ru/8.1/data/ui/colors/windows\" xsi:type=\"Settings\"><conditionalAppearance>"
    );
    for c in ca.children().filter(|n| n.is_element()) {
        write_node(&mut out, c, NodeCtx::CondAppearance);
    }
    out.push_str("</conditionalAppearance></Settings>");
    Some(out)
}

pub(crate) fn code_part(
    ex: &mut bsl_vm::Execution,
    appearance: &bsl_vm::Value,
    d: &Descr,
    offset: i64,
    lists: ListFieldPath,
) -> Result<String, bsl_vm::CallError> {
    code_part_under(ex, appearance, d, offset, lists, SETTINGS_ROOT)
}

pub(crate) fn code_part_of_call(
    ex: &mut bsl_vm::Execution,
    appearance: &bsl_vm::Value,
    d: &Descr,
    offset: i64,
    lists: ListFieldPath,
) -> Result<String, bsl_vm::CallError> {
    code_part_under(ex, appearance, d, offset, lists, CALL_SETTINGS_ROOT)
}

fn code_part_under(
    ex: &mut bsl_vm::Execution,
    appearance: &bsl_vm::Value,
    d: &Descr,
    offset: i64,
    lists: ListFieldPath,
    root: &str,
) -> Result<String, bsl_vm::CallError> {
    let Some(settings) = dcs_objects::settings_with_appearance(appearance) else {
        return Ok(String::new());
    };
    let w = ex.construct_by_name("ЗаписьXML", &mut [])?;
    ex.call_method(&w, "УстановитьСтроку", &mut [], false)?;
    let s = ex.global_property("СериализаторXDTO")?;
    ex.call_method(
        &s,
        "ЗаписатьXML",
        &mut [bsl_vm::Arg::Val(w.clone()), bsl_vm::Arg::Val(settings)],
        false,
    )?;
    let text = match ex.call_method(&w, "Закрыть", &mut [], true)? {
        bsl_vm::Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    };
    let Ok(doc) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
        return Ok(String::new());
    };
    let Some(ca) = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name((NS_SET, "conditionalAppearance")))
    else {
        return Ok(String::new());
    };
    if !ca.children().any(|n| n.has_tag_name((NS_SET, "item"))) {
        return Ok(String::new());
    }
    Ok(part_of(ca, d, offset, lists, false, root))
}

fn part_of(
    ca: roxmltree::Node,
    d: &Descr,
    offset: i64,
    lists: ListFieldPath,
    gate_settings_on_fmi: bool,
    root: &str,
) -> String {
    let mut out = String::new();
    let mut seen: Vec<String> = Vec::new();
    collect_fmi_fields(ca, &mut seen);
    for name in &seen {
        out.push_str("<fmi name=\"");
        escape(name, &mut out);
        match field_path(d, name).or_else(|| lists(name)) {
            Some((path, tpath, internal)) => {
                if internal != *name {
                    out.push_str("\" nameInt=\"");
                    escape(&internal, &mut out);
                }
                out.push_str("\">");
                write_id_list(&mut out, "path", &path);
                write_id_list(&mut out, "tpath", &tpath);
            }
            None => {
                out.push_str("\" nameInt=\"\"><path/><tpath/>");
            }
        }
        out.push_str("</fmi>");
    }
    if !gate_settings_on_fmi || !seen.is_empty() {
        out.push_str(root);
        out.push_str(&format!("<conditionalAppearance xmlns=\"{NS_SET}\">"));
        for c in ca.children().filter(|n| n.is_element()) {
            write_node(&mut out, c, NodeCtx::CondAppearance);
        }
        out.push_str("</conditionalAppearance></settings>");
    }
    if offset != 0 {
        out.push_str(&format!("<tzo>{}</tzo>", offset * 10_000));
    }
    out
}

fn write_id_list(out: &mut String, tag: &str, ids: &[String]) {
    if ids.is_empty() {
        out.push('<');
        out.push_str(tag);
        out.push_str("/>");
    } else {
        out.push('<');
        out.push_str(tag);
        out.push('>');
        for id in ids {
            out.push_str("<lf:id>");
            escape(id, out);
            out.push_str("</lf:id>");
        }
        out.push_str("</");
        out.push_str(tag);
        out.push('>');
    }
}

fn collect_fmi_fields(ca: roxmltree::Node, seen: &mut Vec<String>) {
    for item in ca
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        for child in item.children().filter(|n| n.is_element()) {
            match child.tag_name().name() {
                "filter" => collect_filter_fields(child, seen),
                "appearance" => collect_appearance_fields(child, seen),
                _ => {}
            }
        }
    }
}

fn collect_filter_fields(node: roxmltree::Node, seen: &mut Vec<String>) {
    for item in node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        let ty = xsi_type_local(item);
        if ty == Some("FilterItemGroup") {
            collect_filter_fields(item, seen);
            continue;
        }
        for operand in item
            .children()
            .filter(|n| n.is_element() && matches!(n.tag_name().name(), "left" | "right"))
        {
            if is_dcs_field(operand)
                && let Some(name) = operand.text().map(str::trim).filter(|s| !s.is_empty())
                && !seen.iter().any(|s| s == name)
            {
                seen.push(name.to_string());
            }
        }
    }
}

fn collect_appearance_fields(node: roxmltree::Node, seen: &mut Vec<String>) {
    for item in node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        for child in item.children().filter(|n| n.is_element()) {
            if child.tag_name().name() == "value"
                && is_dcs_field(child)
                && let Some(name) = child.text().map(str::trim).filter(|s| !s.is_empty())
                && !seen.iter().any(|s| s == name)
            {
                seen.push(name.to_string());
            } else if child.tag_name().name() == "item" {
                collect_appearance_fields_item(child, seen);
            }
        }
    }
}

fn collect_appearance_fields_item(item: roxmltree::Node, seen: &mut Vec<String>) {
    for child in item.children().filter(|n| n.is_element()) {
        if child.tag_name().name() == "value"
            && is_dcs_field(child)
            && let Some(name) = child.text().map(str::trim).filter(|s| !s.is_empty())
            && !seen.iter().any(|s| s == name)
        {
            seen.push(name.to_string());
        } else if child.tag_name().name() == "item" {
            collect_appearance_fields_item(child, seen);
        }
    }
}

fn field_path(d: &Descr, name: &str) -> Option<(Vec<String>, Vec<String>, String)> {
    let mut structure = "root".to_string();
    let mut path = Vec::new();
    let mut tpath = Vec::new();
    let mut internal: Vec<String> = Vec::new();
    for part in name.split('.') {
        let st = d.structure(&structure)?;
        let f = st
            .fields
            .iter()
            .find(|f| f.name.as_deref() == Some(part) || f.name_ru.as_deref() == Some(part))
            .or_else(|| {
                let low = part.to_lowercase();
                st.fields.iter().find(|f| {
                    f.name.as_deref().is_some_and(|n| n.to_lowercase() == low)
                        || f.name_ru
                            .as_deref()
                            .is_some_and(|n| n.to_lowercase() == low)
                })
            })?;
        path.push(f.id.clone());
        internal.push(f.name.clone().unwrap_or_else(|| part.to_string()));
        match &f.ty {
            FieldKind::Object(p) if d.collection(p).is_some() => {
                tpath = path.clone();
                structure = d.collection(p)?.item.clone();
            }
            FieldKind::Object(p) => structure = p.clone(),
            FieldKind::Value(_) => structure = String::new(),
        }
    }
    Some((path, tpath, internal.join(".")))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NodeCtx {
    CondAppearance,
    CaItem,
    SelectionItem,
    Filter,
    FilterItem,
    AppearanceItem,
    Other,
}

fn xsi_type_resolved<'a>(n: roxmltree::Node<'a, 'a>) -> Option<(Option<&'a str>, &'a str)> {
    let raw = n.attribute((NS_XSI, "type"))?;
    let (prefix, local) = match raw.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, raw),
    };
    let uri = n.lookup_namespace_uri(prefix);
    Some((uri, local))
}

fn xsi_type_local<'a>(n: roxmltree::Node<'a, 'a>) -> Option<&'a str> {
    n.attribute((NS_XSI, "type"))
        .map(|raw| raw.rsplit(':').next().unwrap_or(raw))
}

fn is_dcs_field(n: roxmltree::Node) -> bool {
    match xsi_type_resolved(n) {
        Some((Some(NS_COR), "Field")) => true,
        Some((None, "Field")) => n.attribute((NS_XSI, "type")) == Some("dcscor:Field"),
        _ => false,
    }
}

fn is_local_string_type(n: roxmltree::Node) -> bool {
    match xsi_type_resolved(n) {
        Some((Some(NS_V8), "LocalStringType")) => true,
        Some((None, "LocalStringType")) => n
            .attribute((NS_XSI, "type"))
            .is_some_and(|t| t.ends_with(":LocalStringType")),
        _ => false,
    }
}

fn is_design_time_value(n: roxmltree::Node) -> bool {
    match xsi_type_resolved(n) {
        Some((Some(NS_COR), "DesignTimeValue")) => true,
        Some((None, "DesignTimeValue")) => n
            .attribute((NS_XSI, "type"))
            .is_some_and(|t| t.ends_with(":DesignTimeValue")),
        _ => false,
    }
}

fn is_xs_string(n: roxmltree::Node) -> bool {
    match xsi_type_resolved(n) {
        Some((Some(NS_XS), "string")) => true,
        Some((None, "string")) => n.attribute((NS_XSI, "type")) == Some("xs:string"),
        _ => false,
    }
}

fn is_value_list_type(n: roxmltree::Node) -> bool {
    match xsi_type_resolved(n) {
        Some((Some(NS_V8), "ValueListType")) => true,
        Some((None, "ValueListType")) => n
            .attribute((NS_XSI, "type"))
            .is_some_and(|t| t.ends_with(":ValueListType")),
        _ => false,
    }
}

fn resolve_local_string<'a>(n: roxmltree::Node<'a, 'a>, lang: &str) -> &'a str {
    for it in n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        let item_lang = it
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "lang")
            .and_then(|c| c.text())
            .map(str::trim);
        if item_lang.is_some_and(|l| l.eq_ignore_ascii_case(lang)) {
            return it
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "content")
                .and_then(|c| c.text())
                .unwrap_or("");
        }
    }
    ""
}

fn appearance_param_ru(name: &str) -> &str {
    APPEARANCE_PARAM_RU
        .iter()
        .find(|(en, _)| *en == name)
        .map_or(name, |(_, ru)| *ru)
}

fn wire_tag(n: roxmltree::Node) -> String {
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    match ns {
        NS_COR => format!("dcscor:{local}"),
        NS_V8 => format!("v8:{local}"),
        NS_V8UI => format!("v8ui:{local}"),
        NS_XR => format!("xr:{local}"),
        NS_CFG => format!("cfg:{local}"),
        _ => local.to_string(),
    }
}

fn wire_xsi_type(n: roxmltree::Node, raw: &str) -> String {
    let (prefix, local) = match raw.split_once(':') {
        Some((p, l)) => (Some(p), l),
        None => (None, raw),
    };
    match n.lookup_namespace_uri(prefix) {
        Some(NS_SET) => local.to_string(),
        Some(NS_COR) => format!("dcscor:{local}"),
        Some(NS_V8) => format!("v8:{local}"),
        Some(NS_V8UI) => format!("v8ui:{local}"),
        Some(NS_XS) => format!("xs:{local}"),
        Some(NS_CFG) => format!("cfg:{local}"),
        Some(NS_XR) => format!("xr:{local}"),
        _ => raw.strip_prefix("dcsset:").unwrap_or(raw).to_string(),
    }
}

fn is_use_in_prop(local: &str) -> bool {
    matches!(
        local,
        "useInGroup"
            | "useInHierarchicalGroup"
            | "useInOverall"
            | "useInFieldsHeader"
            | "useInHeader"
            | "useInParameters"
            | "useInFilter"
            | "useInResourceFieldsHeader"
            | "useInOverallHeader"
            | "useInOverallResourceFieldsHeader"
    )
}

fn should_omit_default(n: roxmltree::Node, ctx: NodeCtx) -> bool {
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    let trimmed = n.text().map(str::trim).unwrap_or("");
    match (ctx, ns, local) {
        (NodeCtx::CondAppearance | NodeCtx::CaItem | NodeCtx::Filter, NS_SET, "viewMode") => {
            trimmed == "QuickAccess"
        }
        (NodeCtx::FilterItem, NS_SET, "viewMode") => trimmed == "Auto",
        (NodeCtx::CaItem | NodeCtx::SelectionItem | NodeCtx::FilterItem, NS_SET, "use") => {
            trimmed == "true"
        }
        (NodeCtx::AppearanceItem, NS_COR, "use") => trimmed == "true",
        (NodeCtx::FilterItem, NS_SET, "application") => trimmed == "Items",
        (NodeCtx::CaItem, NS_SET, l) if is_use_in_prop(l) => trimmed == "Use",
        (
            NodeCtx::CondAppearance | NodeCtx::CaItem | NodeCtx::Filter | NodeCtx::FilterItem,
            NS_SET,
            "userSettingID",
        ) => trimmed.is_empty(),
        _ => false,
    }
}

fn child_ctx(n: roxmltree::Node, parent_ctx: NodeCtx) -> NodeCtx {
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    match (parent_ctx, ns, local) {
        (NodeCtx::CondAppearance, NS_SET, "item") => NodeCtx::CaItem,
        (NodeCtx::CaItem, NS_SET, "selection") => NodeCtx::Other,
        (NodeCtx::Other, NS_SET, "item")
            if n.parent_element()
                .is_some_and(|p| p.has_tag_name((NS_SET, "selection"))) =>
        {
            NodeCtx::SelectionItem
        }
        (NodeCtx::CaItem, NS_SET, "filter") => NodeCtx::Filter,
        (NodeCtx::Filter | NodeCtx::FilterItem, NS_SET, "item") => NodeCtx::FilterItem,
        (NodeCtx::CaItem, NS_SET, "appearance") => NodeCtx::Other,
        (_, NS_COR, "item") => NodeCtx::AppearanceItem,
        _ => NodeCtx::Other,
    }
}

fn write_node(out: &mut String, n: roxmltree::Node, ctx: NodeCtx) {
    if should_omit_default(n, ctx) {
        return;
    }
    let ns = n.tag_name().namespace().unwrap_or("");
    let local = n.tag_name().name();
    let tag = wire_tag(n);

    if ctx == NodeCtx::AppearanceItem
        && ns == NS_COR
        && local == "value"
        && is_value_list_type(n)
        && !n
            .children()
            .any(|c| c.is_element() && c.tag_name().name() == "item")
    {
        return;
    }

    if is_local_string_type(n) {
        let resolved = resolve_local_string(n, SESSION_LANG);
        let is_pres = ns == NS_SET && matches!(local, "presentation" | "userSettingPresentation");
        if is_pres && resolved.is_empty() {
            return;
        }
        out.push('<');
        out.push_str(&tag);
        if resolved.is_empty() {
            out.push_str(" xsi:type=\"xs:string\"/>");
        } else {
            out.push_str(" xsi:type=\"xs:string\">");
            escape(resolved, out);
            out.push_str("</");
            out.push_str(&tag);
            out.push('>');
        }
        return;
    }

    if ns == NS_SET
        && matches!(local, "presentation" | "userSettingPresentation")
        && !n.children().any(|c| c.is_element())
        && n.text().unwrap_or("").is_empty()
    {
        return;
    }

    if is_design_time_value(n)
        && let Some(raw) = n.text().map(str::trim)
        && let Some(rest) = raw
            .strip_prefix("Перечисление.")
            .or_else(|| raw.strip_prefix("Enum."))
        && let Some((enum_name, val)) = rest.split_once('.')
        && !val.contains('.')
    {
        out.push('<');
        out.push_str(&tag);
        out.push_str(" xsi:type=\"cfg:EnumRef.");
        escape(enum_name, out);
        out.push_str("\">");
        escape(val, out);
        out.push_str("</");
        out.push_str(&tag);
        out.push('>');
        return;
    }

    out.push('<');
    out.push_str(&tag);
    for a in n.attributes() {
        if a.namespace().is_none() && a.name() == "iID" {
            continue;
        }
        let (name, value) = match a.namespace() {
            Some(NS_XSI) if a.name() == "type" => {
                ("xsi:type".to_string(), wire_xsi_type(n, a.value()))
            }
            Some(NS_XSI) => (format!("xsi:{}", a.name()), a.value().to_string()),
            _ => (a.name().to_string(), a.value().to_string()),
        };
        out.push(' ');
        out.push_str(&name);
        out.push_str("=\"");
        escape(&value, out);
        out.push('"');
    }
    let children: Vec<_> = n.children().filter(|c| c.is_element()).collect();
    let raw_text = if is_xs_string(n) {
        n.text().unwrap_or("")
    } else {
        n.text().map(str::trim).unwrap_or("")
    };
    let text = if ns == NS_COR && local == "parameter" && children.is_empty() {
        appearance_param_ru(raw_text)
    } else {
        raw_text
    };
    if children.is_empty() && text.is_empty() {
        out.push_str("/>");
        return;
    }
    out.push('>');
    if children.is_empty() {
        escape(text, out);
    } else {
        let next_ctx = child_ctx(n, ctx);
        for c in children {
            write_node(out, c, next_ctx);
        }
    }
    out.push_str("</");
    out.push_str(&tag);
    out.push('>');
}
