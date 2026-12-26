use super::{Live, ThinServer, empty, exception, refused, wire, xml};
use crate::process::ProcessError;
use crate::service::{RequestData, ResponseData};
use appobj::iface_layout;
use appobj::{
    UserSettingValue, UserSettingsError, user_settings_delete, user_settings_load,
    user_settings_save,
};
use brace::Node;
use std::sync::Arc;
use yellowcode_core::service::thin::roxmltree;

pub(super) const KEY: &str = "Общее/НастройкиИнтерфейсаКлиентскогоПриложения";
const NS_CORE: &str = "http://v8.1c.ru/8.2/managed-application/core";
const TYPE_SETTINGS: &str = "a78eb151-4b15-4521-962d-b210ab03a094";
const SYSTEM: u64 = 0;
const SIDES: [&str; 4] = ["top", "left", "right", "bottom"];

type Layout = iface_layout::Layout;

fn panel(uuid: &str) -> iface_layout::Panel {
    iface_layout::Panel::placed(uuid)
}

fn panel_uuid(panel: roxmltree::Node<'_, '_>, side: &str) -> Result<String, String> {
    let mut uuid = None;
    for f in panel.children().filter(|c| c.is_element()) {
        match f.tag_name().name() {
            "uuid" => uuid = f.text().map(|t| t.trim().to_ascii_lowercase()),
            other => return Err(format!("{other} панели на стороне {side}")),
        }
    }
    uuid.ok_or_else(|| "панель без uuid".to_owned())
}

fn layout_of(root: roxmltree::Node<'_, '_>) -> Result<Layout, String> {
    let mut out: Layout = Default::default();
    for (side, name) in SIDES.iter().enumerate() {
        let rows = root
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == *name);
        for n in rows {
            if n.tag_name().namespace() != Some(NS_CORE) {
                return Err(format!("сторона {name} вне пространства имён панелей"));
            }
            let items: Vec<_> = n.children().filter(|c| c.is_element()).collect();
            let [item] = items.as_slice() else {
                return Err(format!("строка стороны {name} не из одного элемента"));
            };
            let mut row = Vec::new();
            match item.tag_name().name() {
                "panel" => row.push(Some(panel(&panel_uuid(*item, name)?))),
                "group" => {
                    for e in item.children().filter(|c| c.is_element()) {
                        let p = match e.tag_name().name() {
                            "panel" => e,
                            "group" => {
                                let inner: Vec<_> =
                                    e.children().filter(|c| c.is_element()).collect();
                                match inner.as_slice() {
                                    [p] if p.tag_name().name() == "panel" => *p,
                                    _ => return Err(format!("группа в группе на стороне {name}")),
                                }
                            }
                            other => return Err(format!("{other} в группе на стороне {name}")),
                        };
                        row.push(Some(panel(&panel_uuid(p, name)?)));
                    }
                }
                other => return Err(format!("{other} на стороне {name}")),
            }
            if let Some(s) = out.get_mut(side) {
                s.push(row);
            }
        }
    }
    Ok(out)
}

fn layout_of_app(panels: &str) -> Result<Layout, String> {
    let wrapped = format!("<x xmlns:app=\"{NS_CORE}\">{panels}</x>");
    let doc =
        yellowcode_core::service::thin::xml_tree::parse(&wrapped).map_err(|e| e.to_string())?;
    let root = doc
        .root_element()
        .children()
        .find(|c| c.is_element())
        .ok_or_else(|| "app:panels пуст".to_owned())?;
    layout_of(root)
}

fn defs_of_app(panels: &str) -> String {
    let mut out = String::new();
    let mut rest = panels;
    while let Some(at) = rest.find("<app:panelDef ") {
        let tail = &rest[at..];
        let Some(end) = tail.find("/>") else { break };
        out.push_str(&tail[..end + 2]);
        rest = &tail[end + 2..];
    }
    out
}

fn render(layout: &Layout) -> Result<String, String> {
    let mut out = String::new();
    for (side, rows) in SIDES.iter().zip(layout.iter()) {
        for row in rows {
            let panels: Vec<&iface_layout::Panel> = row.iter().flatten().collect();
            let item = |p: &iface_layout::Panel| {
                format!("<app:panel><app:uuid>{}</app:uuid></app:panel>", p.uuid)
            };
            match panels.as_slice() {
                [] => {}
                [p] => out.push_str(&format!("<app:{side}>{}</app:{side}>", item(p))),
                many => {
                    out.push_str(&format!("<app:{side}><app:group>"));
                    for p in many {
                        out.push_str(&format!("<app:group>{}</app:group>", item(p)));
                    }
                    out.push_str(&format!("</app:group></app:{side}>"));
                }
            }
        }
    }
    Ok(out)
}

fn difference(base: &Layout, target: &Layout) -> Option<Node> {
    let d = iface_layout::difference(base, target);
    (!d.is_empty()).then(|| {
        Node::list(vec![
            Node::str("#"),
            Node::atom(TYPE_SETTINGS),
            iface_layout::diff_node(&d),
        ])
    })
}

fn apply(base: &Layout, node: &Node) -> Result<Layout, String> {
    let root = node.as_list().ok_or("не список")?;
    let [tag, ty, body] = root else {
        return Err("корень".to_owned());
    };
    if tag.as_str() != Some("#") || ty.as_atom() != Some(TYPE_SETTINGS) {
        return Err("тип".to_owned());
    }
    let d = iface_layout::diff_of_node(body)?;
    Ok(iface_layout::apply(base, &d))
}

impl ThinServer {
    pub(super) fn current_panels(&self, live: &Live<'_>) -> String {
        let standard = self.standard_panels(live);
        let Some(text) = self.saved_difference(live) else {
            return standard;
        };
        let applied = layout_of_app(&standard).and_then(|base| {
            let node = brace::parse(&text).map_err(|e| e.to_string())?;
            render(&apply(&base, &node)?)
        });
        match applied {
            Ok(sides) => format!("<app:panels>{sides}{}</app:panels>", defs_of_app(&standard)),
            Err(_) => standard,
        }
    }

    fn saved_difference(&self, live: &Live<'_>) -> Option<String> {
        let app = Arc::clone(self.process.application());
        self.process
            .client_call_in(&self.context(), live.handle, None, |_, ex| {
                Ok(
                    match user_settings_load(&app, ex, SYSTEM, KEY, "", None).map(|l| l.value) {
                        Ok(Some(UserSettingValue::ClientInterface(t))) => Some(t),
                        _ => None,
                    },
                )
            })
            .ok()?
    }

    pub(super) fn save_panels(&self, req: &RequestData, live: Option<&Live<'_>>) -> ResponseData {
        let Some(live) = live else {
            return wire::forbidden(&req.method, &req.path);
        };
        if req.body.is_empty() {
            return exception(400, "savePanels без тела");
        }
        let text = String::from_utf8_lossy(&req.body);
        let text = text.trim_start_matches('\u{feff}');
        let target = match yellowcode_core::service::thin::xml_tree::parse(text) {
            Ok(doc) => layout_of(doc.root_element()),
            Err(e) => return exception(400, &format!("savePanels: {e}")),
        };
        let target = match target {
            Ok(l) => l,
            Err(why) => return refused(&format!("savePanels: {why}")),
        };
        let base = match layout_of_app(&self.standard_panels(live)) {
            Ok(b) => b,
            Err(why) => return refused(&format!("savePanels: стандартные панели ({why})")),
        };
        let diff = difference(&base, &target).map(|n| brace::to_text(&n));
        let app = Arc::clone(self.process.application());
        let done = self
            .process
            .client_call_in(&self.context(), live.handle, None, |_, ex| {
                Ok(match diff {
                    None => user_settings_delete(&app, ex, SYSTEM, Some(KEY), None, None),
                    Some(text) => user_settings_save(
                        &app,
                        ex,
                        SYSTEM,
                        KEY,
                        "",
                        None,
                        &UserSettingValue::ClientInterface(text),
                        &mut |_, old| match old {
                            UserSettingValue::ClientInterface(t) => brace::parse(t)
                                .map_err(|e| e.to_string())
                                .and_then(|n| apply(&base, &n).map(drop)),
                            _ => Err("не настройки панелей".to_owned()),
                        },
                    )
                    .map(|_| ()),
                })
            });
        match done {
            Ok(Ok(())) => empty(200),
            Ok(Err(UserSettingsError::BadRequest(m))) => exception(400, &m),
            Ok(Err(UserSettingsError::NotImplemented(m) | UserSettingsError::Unread(m))) => {
                refused(&m)
            }
            Ok(Err(UserSettingsError::Internal(m))) => exception(500, &m),
            Err(ProcessError::Gone) => wire::session_gone(&req.method, &req.path, live.id),
            Err(e) => exception(e.status(), &e.to_string()),
        }
    }

    pub(super) fn panels_answer(&self, req: &RequestData, live: &Live<'_>) -> ResponseData {
        let panels = if super::query(req, "defs").is_some() {
            self.standard_panels(live)
        } else {
            self.current_panels(live)
        };
        get_panels_xml(&panels)
    }
}

fn get_panels_xml(panels: &str) -> ResponseData {
    let inner = panels
        .trim_start_matches("<app:panels>")
        .trim_end_matches("</app:panels>")
        .replace("<app:", "<")
        .replace("</app:", "</");
    let core = format!(" xmlns=\"{NS_CORE}\"");
    let mut inner = inner.replace("<panelDef ", &format!("<panelDef{core} "));
    for side in SIDES {
        inner = inner.replace(&format!("<{side}>"), &format!("<{side}{core}>"));
    }
    xml(format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"UTF-8\"?><response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">{inner}</response>"
    ))
}
