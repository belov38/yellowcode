use super::{Live, ThinServer, empty, exception, refused, wire, xml};
use crate::process::ProcessError;
use crate::service::{RequestData, ResponseData};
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
const NO_ID: &str = "00000000-0000-0000-0000-000000000000";
const KIND: &str = "2";
const SYSTEM: u64 = 0;
const SIDES: [&str; 4] = ["top", "left", "right", "bottom"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Path {
    side: usize,
    row: usize,
    pos: usize,
}

type Layout = Vec<(Path, String)>;

fn layout_of(root: roxmltree::Node<'_, '_>) -> Result<Layout, String> {
    let mut out = Vec::new();
    for (side, name) in SIDES.iter().enumerate() {
        let rows = root
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == *name);
        for (row, n) in rows.enumerate() {
            if n.tag_name().namespace() != Some(NS_CORE) {
                return Err(format!("сторона {name} вне пространства имён панелей"));
            }
            let items: Vec<_> = n.children().filter(|c| c.is_element()).collect();
            let [panel] = items.as_slice() else {
                return Err(format!("строка стороны {name} не из одной панели"));
            };
            if panel.tag_name().name() != "panel" {
                return Err(format!("{} на стороне {name}", panel.tag_name().name()));
            }
            let mut uuid = None;
            for f in panel.children().filter(|c| c.is_element()) {
                match f.tag_name().name() {
                    "uuid" => uuid = f.text().map(|t| t.trim().to_ascii_lowercase()),
                    other => return Err(format!("{other} панели")),
                }
            }
            let uuid = uuid.ok_or_else(|| "панель без uuid".to_owned())?;
            out.push((Path { side, row, pos: 0 }, uuid));
        }
    }
    Ok(out)
}

fn layout_of_app(panels: &str) -> Result<Layout, String> {
    let wrapped = format!("<x xmlns:app=\"{NS_CORE}\">{panels}</x>");
    let doc = roxmltree::Document::parse(&wrapped).map_err(|e| e.to_string())?;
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
    let mut sorted = layout.clone();
    sorted.sort();
    for pair in sorted.windows(2) {
        if let [(a, _), (b, _)] = pair
            && (a.side, a.row) == (b.side, b.row)
        {
            return Err("группа панелей".to_owned());
        }
    }
    let mut out = String::new();
    for (path, uuid) in &sorted {
        let side = SIDES.get(path.side).ok_or("сторона")?;
        out.push_str(&format!(
            "<app:{side}><app:panel><app:uuid>{uuid}</app:uuid></app:panel></app:{side}>"
        ));
    }
    Ok(out)
}

fn panel_node(uuid: &str) -> Node {
    Node::list(vec![Node::list(vec![
        Node::int(0),
        Node::atom(NO_ID),
        Node::atom(uuid),
        Node::atom(KIND),
        Node::int(0),
    ])])
}

fn placed(entries: &[(Path, &str)]) -> Node {
    let mut items = vec![Node::int(entries.len() as i64)];
    for (path, uuid) in entries {
        items.push(panel_node(uuid));
        items.extend([3, path.side, path.row, path.pos].map(|n| Node::int(n as i64)));
    }
    Node::list(items)
}

fn difference(base: &Layout, target: &Layout) -> Option<Node> {
    let path_in = |l: &Layout, uuid: &str| l.iter().find(|(_, u)| u == uuid).map(|(p, _)| *p);
    let deleted: Vec<&str> = base
        .iter()
        .filter(|(_, u)| path_in(target, u).is_none())
        .map(|(_, u)| u.as_str())
        .collect();
    let added: Vec<(Path, &str)> = target
        .iter()
        .filter(|(_, u)| path_in(base, u).is_none())
        .map(|(p, u)| (*p, u.as_str()))
        .collect();
    let moved: Vec<(Path, &str)> = base
        .iter()
        .filter_map(|(p, u)| {
            path_in(target, u)
                .filter(|t| t != p)
                .map(|t| (t, u.as_str()))
        })
        .collect();
    if deleted.is_empty() && added.is_empty() && moved.is_empty() {
        return None;
    }
    let mut del = vec![Node::int(deleted.len() as i64)];
    del.extend(deleted.into_iter().map(Node::atom));
    Some(Node::list(vec![
        Node::str("#"),
        Node::atom(TYPE_SETTINGS),
        Node::list(vec![
            Node::int(0),
            placed(&added),
            Node::list(del),
            placed(&moved),
            Node::list(vec![Node::int(0)]),
        ]),
    ]))
}

fn counted(n: &Node) -> Result<(usize, &[Node]), String> {
    let l = n.as_list().ok_or("список")?;
    let c = l
        .first()
        .and_then(Node::as_atom)
        .and_then(|a| a.parse().ok())
        .ok_or("число")?;
    Ok((c, l.get(1..).unwrap_or_default()))
}

fn placed_of(n: &Node) -> Result<Layout, String> {
    let (c, items) = counted(n)?;
    if items.len() != c * 5 {
        return Err("размещение".to_owned());
    }
    let mut out = Vec::new();
    for e in items.chunks(5) {
        let panel = e
            .first()
            .and_then(Node::as_list)
            .and_then(|l| l.first())
            .and_then(Node::as_list)
            .ok_or("панель")?;
        let uuid = panel.get(2).and_then(Node::as_atom).ok_or("uuid панели")?;
        if panel.get(3).and_then(Node::as_atom) != Some(KIND)
            || panel.get(4).and_then(Node::as_atom) != Some("0")
        {
            return Err("вид или высота панели".to_owned());
        }
        let n = |k: usize| -> Result<usize, String> {
            e.get(k)
                .and_then(Node::as_atom)
                .and_then(|a| a.parse().ok())
                .ok_or_else(|| "путь".to_owned())
        };
        if n(1)? != 3 || n(2)? >= SIDES.len() {
            return Err("путь".to_owned());
        }
        out.push((
            Path {
                side: n(2)?,
                row: n(3)?,
                pos: n(4)?,
            },
            uuid.to_ascii_lowercase(),
        ));
    }
    Ok(out)
}

fn apply(base: &Layout, node: &Node) -> Result<Layout, String> {
    let root = node.as_list().ok_or("не список")?;
    let [tag, ty, body] = root else {
        return Err("корень".to_owned());
    };
    if tag.as_str() != Some("#") || ty.as_atom() != Some(TYPE_SETTINGS) {
        return Err("тип".to_owned());
    }
    let [version, added, deleted, moved, changed] = body.as_list().ok_or("тело")? else {
        return Err("тело".to_owned());
    };
    if version.as_atom() != Some("0") {
        return Err("версия".to_owned());
    }
    let (dc, dels) = counted(deleted)?;
    if dels.len() != dc {
        return Err("удалённые".to_owned());
    }
    let dels: Vec<String> = dels
        .iter()
        .map(|d| d.as_atom().map(str::to_ascii_lowercase).ok_or("удалённые"))
        .collect::<Result<_, _>>()?;
    if counted(changed)?.0 != 0 {
        return Err("изменённые панели".to_owned());
    }
    let moves = placed_of(moved)?;
    let mut out: Layout = base
        .iter()
        .filter(|(_, u)| !dels.contains(u))
        .map(|(p, u)| {
            let p = moves.iter().find(|(_, m)| m == u).map_or(*p, |(to, _)| *to);
            (p, u.clone())
        })
        .collect();
    for (p, u) in placed_of(added)? {
        if !out.iter().any(|(_, x)| *x == u) {
            out.push((p, u));
        }
    }
    out.sort();
    Ok(out)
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
        let target = match roxmltree::Document::parse(text) {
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
                    )
                    .map(|_| ()),
                })
            });
        match done {
            Ok(Ok(())) => empty(200),
            Ok(Err(UserSettingsError::BadRequest(m))) => exception(400, &m),
            Ok(Err(UserSettingsError::NotImplemented(m))) => refused(&m),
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
