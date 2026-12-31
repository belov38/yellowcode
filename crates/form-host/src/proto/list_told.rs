use bsl_vm::{Execution, Value};
use form_model::{Item, ItemKind};
use md_model::Configuration;

use super::query::QueryError;
use crate::open::ServerForm;

fn tables<'a>(items: &'a [Item], out: &mut Vec<(&'a Item, &'a str)>) {
    for it in items {
        if it.kind == ItemKind::Table
            && let Some(list) = it.props.data_path.as_deref()
        {
            out.push((it, list));
        }
        tables(&it.children, out);
    }
}

pub(crate) fn ends_opening(e: &QueryError) -> bool {
    match e {
        QueryError::Cancelled => true,
        QueryError::Code(why) => why.starts_with("fatal: "),
        _ => false,
    }
}

pub(crate) fn opened(
    app: &appobj::Application,
    ex: &mut Execution,
    cfg: &Configuration,
    items: &[Item],
    form: &ServerForm,
    (name, id, form_id): (&str, &str, brace::Guid),
    (form_text, generated): (&str, bool),
) -> Result<(), QueryError> {
    let purpose = form.form.purpose();
    let mut found = Vec::new();
    tables(items, &mut found);
    for (it, attr_name) in found {
        let place = (name, it.name.as_str(), purpose.as_str());
        let Some(list) = form.form.attribute(attr_name) else {
            continue;
        };
        if crate::items::list_ops(&list).is_none()
            || !super::dlist::keeps_user_settings(app, ex, place)
        {
            continue;
        }
        let applied = super::dlist::loaded_user_settings(
            app, ex, cfg, name, place.2, form_id, items, form_text, attr_name,
        );
        let attr = super::dlist::list_attr(form_text, attr_name);
        if let Some(applied) = &applied {
            let of_list = (it.id, attr_name, &attr);
            if generated || shown(ex, cfg, form, of_list, id, form_id, &applied.all) {
                continue;
            }
            crate::items::refuse_list_settings_kept(&list);
        }
        let described = Described {
            items,
            form_text,
            name: attr_name,
            attr: &attr,
        };
        match lost(app, ex, cfg, place, &described, &list) {
            Ok(()) => {}
            Err(e) if ends_opening(&e) => return Err(e),
            Err(e) => eprintln!(
                "yellowcode: {name}.{}: what is lost of the kept settings is not told: {}",
                it.name,
                e.told()
            ),
        }
    }
    Ok(())
}

fn shown(
    ex: &mut Execution,
    cfg: &Configuration,
    form: &ServerForm,
    (table, name, attr): (i32, &str, &super::dlist::ListAttr),
    id: &str,
    form_id: brace::Guid,
    wire: &str,
) -> bool {
    let Some(main) = attr.main_table.as_deref() else {
        return true;
    };
    let list = super::list_quick::ListOf {
        table,
        form: form_id,
        attr: name,
        main,
        quick_shown: false,
    };
    match super::list_quick::shows(cfg, ex, &form.form, id, &list, wire) {
        None => false,
        Some(made) => !made || super::created::created_count(form) == 0,
    }
}

struct Described<'a> {
    items: &'a [Item],
    form_text: &'a str,
    name: &'a str,
    attr: &'a super::dlist::ListAttr,
}

fn automatic(
    ex: &mut Execution,
    cfg: &Configuration,
    of: &Described,
    list: &Value,
    (kept, own): (&Order, &Order),
) -> bool {
    let attr = of.attr;
    let is = |order: &Order, fields: &[&str]| {
        (order.iter().map(|(f, desc)| (f.as_str(), *desc))).eq(fields.iter().map(|f| (*f, false)))
    };
    let of_list = crate::items::list_auto_order(list);
    let of_list: Vec<&str> = of_list.iter().map(String::as_str).collect();
    if !attr.order_items.is_empty() || !(own.is_empty() || is(own, &of_list)) {
        return false;
    }
    if kept.is_empty() {
        return true;
    }
    if attr.manual_query {
        return super::dlist::manual_list(ex, cfg, of.items, of.form_text, of.name, Some(list))
            .is_ok_and(|l| is(kept, &[&l.order]));
    }
    (attr.main_table.as_deref())
        .and_then(|m| super::dlist::main_table(cfg, m).ok())
        .is_some_and(|m| is(kept, m.order_fields))
}

fn lost(
    app: &appobj::Application,
    ex: &mut Execution,
    cfg: &Configuration,
    place: (&str, &str, &str),
    of: &Described,
    list: &Value,
) -> Result<(), QueryError> {
    let attr = of.attr;
    let Some(settings) = super::dlist::kept_user_settings_value(app, ex, cfg, place, attr)? else {
        return Ok(());
    };
    let names = super::dlist::user_setting_names(ex, attr, list);
    let compared = files(ex, list, &settings).and_then(|(kept, own)| {
        let main = (attr.main_table.as_deref()).and_then(|m| super::dlist::main_table(cfg, m).ok());
        let renamed = |file: String| match &main {
            Some(main) => {
                String::from_utf8_lossy(&attr.renamed_settings(main, file.as_bytes())).into_owned()
            }
            None => file,
        };
        let described = match described(ex, attr) {
            Err(e) if ends_opening(&e) => return Err(e),
            Err(e) => {
                eprintln!(
                    "yellowcode: {}.{}: the appearance and the grouping kept are not compared: {}",
                    place.0,
                    place.1,
                    e.told()
                );
                Err(NotMade)
            }
            Ok(file) => Ok(file.map(renamed)),
        };
        let described = described
            .as_ref()
            .map(Option::as_deref)
            .map_err(|_| NotMade);
        Lost::of(&kept, &renamed(own), described, &names)
    });
    let lost = match compared {
        Ok(mut lost) => {
            if lost.order && automatic(ex, cfg, of, list, (&lost.kept_order, &lost.own_order)) {
                lost.order = false;
            }
            lost
        }
        Err(e) if !ends_opening(&e) => {
            eprintln!(
                "yellowcode: {}.{}: the kept settings are not compared: {}",
                place.0,
                place.1,
                e.told()
            );
            return super::dlist::tell_not_applied(
                ex,
                cfg,
                (place.0, attr.main_table.as_deref()),
                "Сохранённые настройки",
                "Yellowcode не удалось их прочитать",
            );
        }
        Err(e) => return Err(e),
    };
    let Some(what) = lost.told() else {
        return Ok(());
    };
    let shown = super::dlist::list_presentation(cfg, attr.main_table.as_deref(), place.0);
    super::dlist::tell_once(
        ex,
        place.0,
        format!("Сохранённые настройки списка «{shown}» не применены: {what}"),
    )
}

type Order = Vec<(String, bool)>;

#[derive(Default)]
struct Lost {
    filter: Vec<String>,
    off: Vec<String>,
    fewer: bool,
    order: bool,
    kept_order: Order,
    own_order: Order,
    groups: bool,
    appearance: bool,
}

const TYPE: (&str, &str) = ("http://www.w3.org/2001/XMLSchema-instance", "type");

fn kind<'a>(n: roxmltree::Node<'a, '_>) -> &'a str {
    n.attribute(TYPE)
        .map_or("", |t| t.rsplit(':').next().unwrap_or(t))
}

fn text<'a>(n: roxmltree::Node<'a, '_>, tag: &str) -> Option<&'a str> {
    (n.children().find(|c| c.tag_name().name() == tag))
        .and_then(|c| c.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn items<'a, 'i>(n: roxmltree::Node<'a, 'i>) -> impl Iterator<Item = roxmltree::Node<'a, 'i>> {
    n.children().filter(|c| c.tag_name().name() == "item")
}

fn used(n: roxmltree::Node) -> bool {
    text(n, "use") != Some("false") && text(n, "groupState").is_none_or(|s| s == "Enabled")
}

fn fields(n: roxmltree::Node, names: &super::dlist::SettingNames, out: &mut Vec<String>) {
    if let Some(name) = text(n, "left").or_else(|| text(n, "parameter")) {
        out.push(name.to_owned());
    } else if let Some(of_id) = text(n, "userSettingID").and_then(|id| names.get(id)) {
        out.extend(of_id.iter().cloned());
    } else if items(n).next().is_some() {
        for i in items(n).filter(|i| used(*i)) {
            fields(i, names, out);
        }
    } else {
        out.push("имя не определено".into());
    }
}

impl Lost {
    fn of(
        kept: &str,
        own: &str,
        described: Result<Option<&str>, NotMade>,
        names: &super::dlist::SettingNames,
    ) -> Result<Self, QueryError> {
        let mut out = Self::default();
        let failed = |e| QueryError::Unobserved(format!("the user settings of a list: {e}"));
        let kept_doc = xml_tree::parse(kept).map_err(failed)?;
        let own_doc = xml_tree::parse(own).map_err(failed)?;
        let compared = described.is_ok();
        let described = described.unwrap_or(None);
        let described_doc = (described.map(xml_tree::parse).transpose()).map_err(failed)?;
        for k in items(kept_doc.root_element()) {
            let id = text(k, "userSettingID");
            let same = |of: roxmltree::Node| id.is_some() && text(of, "userSettingID") == id;
            let mut o = items(own_doc.root_element()).find(|o| same(*o));
            let mut own = own;
            let two = matches!(
                kind(k),
                "ConditionalAppearance"
                    | "ConditionalAppearanceItem"
                    | "StructureItemGroup"
                    | "SettingStructure"
            );
            if two && !compared {
                continue;
            }
            let d = (described_doc.as_ref().filter(|_| two))
                .and_then(|doc| items(doc.root_element()).find(|d| same(*d)));
            if o.is_none()
                && let Some(file) = described
                && d.is_some()
            {
                (o, own) = (d, file);
            }
            let of = |n: Option<roxmltree::Node>, file: &str, only: &str| -> Vec<String> {
                n.into_iter()
                    .flat_map(items)
                    .filter(|i| used(*i) && kind(*i).ends_with(only))
                    .map(|i| file[i.range()].to_owned())
                    .collect()
            };
            let differ = |only: &str| of(Some(k), kept, only) != of(o, own, only);
            let differ_two = |only: &str| {
                let of_code = of(o, own, only);
                let mut all = of(d, described.unwrap_or(""), only);
                if all.iter().all(|i| of_code.contains(i)) {
                    all.clear();
                }
                all.extend(of_code);
                of(Some(k), kept, only) != all
            };
            let changed = || {
                (used(k) || o.is_some_and(used))
                    && o.is_none_or(|o| own[o.range()] != kept[k.range()])
            };
            match kind(k) {
                "Order" => {
                    out.order |= differ("OrderItemField");
                    let fields = |n: Option<roxmltree::Node>| -> Order {
                        (n.into_iter().flat_map(items))
                            .filter(|i| used(*i) && kind(*i) == "OrderItemField")
                            .map(|i| {
                                let field = text(i, "field").unwrap_or("").to_owned();
                                (field, text(i, "orderType") == Some("Desc"))
                            })
                            .collect()
                    };
                    out.kept_order = fields(Some(k));
                    out.own_order = fields(o);
                }
                "ConditionalAppearance" => out.appearance |= differ_two(""),
                "ConditionalAppearanceItem" => out.appearance |= changed(),
                "StructureItemGroup" => out.groups |= changed(),
                "Filter" | "DataParameterValues" => {
                    let (kept_items, own_items) = (of(Some(k), kept, ""), of(o, own, ""));
                    for i in items(k).filter(|i| used(*i)) {
                        if !own_items.iter().any(|o| *o == kept[i.range()]) {
                            fields(i, names, &mut out.filter);
                        }
                    }
                    for i in o.into_iter().flat_map(items).filter(|i| used(*i)) {
                        if !kept_items.iter().any(|k| *k == own[i.range()]) {
                            fields(i, names, &mut out.off);
                        }
                    }
                }
                "FilterItemComparison"
                | "FilterItemGroup"
                | "SettingsParameterValue"
                | "ParameterValue" => {
                    if !changed() {
                        continue;
                    }
                    let acts = o.is_some_and(used);
                    if used(k) {
                        fields(k, names, &mut out.filter);
                        out.fewer |= acts;
                    } else if acts {
                        fields(k, names, &mut out.off);
                    }
                }
                _ => out.groups |= differ_two("StructureItemGroup"),
            }
        }
        out.fewer |= !out.off.is_empty();
        let mut seen = std::collections::HashSet::new();
        out.filter.retain(|f| seen.insert(f.clone()));
        out.off.retain(|f| seen.insert(f.clone()));
        Ok(out)
    }

    fn told(&self) -> Option<String> {
        let mut what = Vec::new();
        if !self.filter.is_empty() {
            what.push(format!("отбор по полям {}", self.filter.join(", ")));
        }
        if !self.off.is_empty() {
            what.push(format!(
                "отключение отбора по полям {}",
                self.off.join(", ")
            ));
        }
        for (lost, name) in [
            (self.order, "порядок"),
            (self.groups, "группировка"),
            (self.appearance, "оформление"),
        ] {
            if lost {
                what.push(name.into());
            }
        }
        let rows = match (!self.filter.is_empty(), self.fewer) {
            (true, false) => " Строк может быть больше.",
            (false, true) => " Строк может быть меньше.",
            (true, true) => " Строки могут быть другими.",
            (false, false) => "",
        };
        (!what.is_empty()).then(|| format!("{}.{rows}", what.join("; ")))
    }
}

struct NotMade;

fn described(
    ex: &mut Execution,
    attr: &super::dlist::ListAttr,
) -> Result<Option<String>, QueryError> {
    let Some(composer) = super::dlist::described_composer(ex, attr)? else {
        return Ok(None);
    };
    super::query::settings_file(ex, &composer, "ПользовательскиеНастройки").map(Some)
}

fn files(ex: &mut Execution, list: &Value, kept: &Value) -> Result<(String, String), QueryError> {
    const KEPT: &str = "Сохранённые";
    let kept = bsl_stdlib::new_structure(vec![(KEPT, kept.clone())]);
    let composer = (ex.get_member(list, "КомпоновщикНастроек")).map_err(failed)?;
    let own = super::query::settings_file(ex, &composer, "ПользовательскиеНастройки")?;
    Ok((super::query::settings_file(ex, &kept, KEPT)?, own))
}

fn failed(e: bsl_vm::Exception) -> QueryError {
    QueryError::Code(super::exc_text(&e))
}
