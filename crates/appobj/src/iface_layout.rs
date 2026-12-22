use brace::Node;

pub const NO_ID: &str = "00000000-0000-0000-0000-000000000000";

pub struct StdPanel {
    pub uuid: &'static str,
    pub en: &'static str,
    pub ru: &'static str,
    pub side: u8,
}

pub const PANELS: [StdPanel; 5] = [
    StdPanel {
        uuid: "b553047f-c9aa-4157-978d-448ecad24248",
        en: "SectionsPanel",
        ru: "ПанельРазделов",
        side: 1,
    },
    StdPanel {
        uuid: "13322b22-3960-4d68-93a6-fe2dd7f28ca3",
        en: "FavoritesPanel",
        ru: "ПанельИзбранного",
        side: 0,
    },
    StdPanel {
        uuid: "c933ac92-92cd-459d-81cc-e0c8a83ced99",
        en: "HistoryPanel",
        ru: "ПанельИстории",
        side: 0,
    },
    StdPanel {
        uuid: "cbab57f2-a0f3-4f0a-89ea-4cb19570ab75",
        en: "OpenItemsPanel",
        ru: "ПанельОткрытых",
        side: 0,
    },
    StdPanel {
        uuid: "b2735bd3-d822-4430-ba59-c9e869693b24",
        en: "CurrentSectionFunctionsPanel",
        ru: "ПанельФункцийТекущегоРаздела",
        side: 1,
    },
];

pub fn panel_by_name(name: &str) -> Option<&'static StdPanel> {
    let same = |n: &str| {
        n.chars().count() == name.chars().count() && n.to_lowercase() == name.to_lowercase()
    };
    PANELS
        .iter()
        .find(|p| same(p.en))
        .or_else(|| PANELS.iter().find(|p| same(p.ru)))
}

pub fn panel_by_uuid(uuid: &str) -> Option<&'static StdPanel> {
    PANELS.iter().find(|p| p.uuid.eq_ignore_ascii_case(uuid))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panel {
    pub id: String,
    pub uuid: String,
    pub kind: String,
    pub height: String,
}

impl Panel {
    pub fn placed(uuid: &str) -> Panel {
        Panel {
            id: NO_ID.to_string(),
            uuid: uuid.to_ascii_lowercase(),
            kind: "2".to_string(),
            height: "0".to_string(),
        }
    }

    fn node(&self) -> Node {
        Node::List(vec![
            Node::Atom("0".into()),
            Node::Atom(self.id.clone()),
            Node::Atom(self.uuid.clone()),
            Node::Atom(self.kind.clone()),
            Node::Atom(self.height.clone()),
        ])
    }

    fn of_node(n: &Node) -> Result<Panel, String> {
        let text =
            |i: usize| -> Option<String> { n.at(i).and_then(|x| x.text()).map(str::to_string) };
        Ok(Panel {
            id: text(1).ok_or("a panel without its id")?,
            uuid: text(2)
                .ok_or("a panel without its uuid")?
                .to_ascii_lowercase(),
            kind: text(3).unwrap_or_else(|| "2".to_string()),
            height: text(4).unwrap_or_else(|| "0".to_string()),
        })
    }
}

pub type Layout = [Vec<Vec<Option<Panel>>>; 4];

pub type Path = [usize; 3];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub add: Vec<(Panel, Path)>,
    pub del: Vec<String>,
    pub moved: Vec<(Panel, Path)>,
    pub prop: Vec<Panel>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.del.is_empty() && self.moved.is_empty() && self.prop.is_empty()
    }
}

const GROUP: &str = "f1d2a809-46ac-46ab-8b37-b2135ac5b323";
const PANEL: &str = "8b252cb5-d895-4c40-8ccb-581ce795fb80";

pub fn default_layout() -> Layout {
    let mut l: Layout = Default::default();
    for p in PANELS.iter().filter(|p| p.side == 1) {
        l[0].push(vec![Some(Panel::placed(p.uuid))]);
    }
    l
}

pub fn base_layout(part: Option<&Node>) -> Result<Layout, String> {
    let Some(t) = part else {
        return Ok(default_layout());
    };
    let bad = |what: &str| format!("the interface of the configuration: {what}");
    if t.at(0).and_then(|n| n.text()) != Some("1") {
        return Err(bad("the version"));
    }
    let mut l: Layout = Default::default();
    let mut i = 1usize;
    while let Some(side) = t.at(i).filter(|n| n.is_list()) {
        let slot = match side.at(1).and_then(|n| n.text()) {
            Some("1") => 0,
            Some("3") => 1,
            Some("4") => 2,
            Some("2") => 3,
            _ => return Err(bad("a side")),
        };
        let body = side.at(2).ok_or_else(|| bad("a side without its body"))?;
        let count = body
            .at(1)
            .and_then(|n| n.text())
            .and_then(|c| c.parse::<usize>().ok())
            .ok_or_else(|| bad("the count of a side"))?;
        for k in 0..count {
            let class = body.at(2 + 2 * k).and_then(|n| n.text());
            let item = body.at(3 + 2 * k).ok_or_else(|| bad("an item of a side"))?;
            let mut record = Vec::new();
            collect(class, item, &mut record, 0).map_err(|e| bad(&e))?;
            if let Some(side) = l.get_mut(slot) {
                side.push(record);
            }
        }
        i += 1;
    }
    Ok(l)
}

fn collect(
    class: Option<&str>,
    item: &Node,
    out: &mut Vec<Option<Panel>>,
    depth: usize,
) -> Result<(), String> {
    match class {
        Some(c) if c.eq_ignore_ascii_case(PANEL) => out.push(Some(Panel::of_node(item)?)),
        Some(c) if c.eq_ignore_ascii_case(GROUP) => {
            if depth > 8 {
                return Err("groups nested this deep".into());
            }
            let list = item.at(3).ok_or("a group without its entries")?;
            let count = list
                .at(1)
                .and_then(|n| n.text())
                .and_then(|c| c.parse::<usize>().ok())
                .ok_or("the count of a group")?;
            for j in 0..count {
                let class = list.at(2 + 2 * j).and_then(|n| n.text());
                let sub = list.at(3 + 2 * j).ok_or("an entry of a group")?;
                collect(class, sub, out, depth + 1)?;
            }
        }
        _ => return Err("an item of another class".into()),
    }
    Ok(())
}

fn uuids(l: &Layout) -> Vec<String> {
    let mut v: Vec<String> = l
        .iter()
        .flatten()
        .flatten()
        .flatten()
        .map(|p| p.uuid.clone())
        .collect();
    v.sort();
    v.dedup();
    v
}

fn path_of(l: &Layout, uuid: &str) -> Option<Path> {
    for (s, side) in l.iter().enumerate() {
        for (r, record) in side.iter().enumerate() {
            for (p, pos) in record.iter().enumerate() {
                if pos.as_ref().is_some_and(|x| x.uuid == uuid) {
                    return Some([s, r, p]);
                }
            }
        }
    }
    None
}

fn take(l: &mut Layout, uuid: &str) -> Option<Panel> {
    let [s, r, p] = path_of(l, uuid)?;
    let record = l.get_mut(s)?.get_mut(r)?;
    (p < record.len()).then(|| record.remove(p)).flatten()
}

fn put(l: &mut Layout, panel: Panel, path: Path) {
    let [s, r, p] = path;
    let Some(side) = l.get_mut(s) else { return };
    while side.len() <= r {
        side.push(Vec::new());
    }
    let Some(record) = side.get_mut(r) else {
        return;
    };
    if p < record.len() {
        record.insert(p, Some(panel));
    } else {
        while record.len() < p {
            record.push(None);
        }
        record.push(Some(panel));
    }
}

pub fn difference(base: &Layout, target: &Layout) -> Diff {
    let mut w = base.clone();
    let mut d = Diff::default();
    let in_base = uuids(base);
    let in_target = uuids(target);
    for u in in_base.iter().filter(|u| !in_target.contains(u)) {
        d.del.push(u.clone());
        take(&mut w, u);
    }
    for u in in_target.iter().filter(|u| !in_base.contains(u)) {
        let (Some(path), Some(panel)) = (path_of(target, u), panel_at(target, u)) else {
            continue;
        };
        d.add.push((panel.clone(), path));
        put(&mut w, panel, path);
    }
    for u in &in_target {
        let (Some(to), Some(panel)) = (path_of(target, u), panel_at(target, u)) else {
            continue;
        };
        let Some(at) = path_of(&w, u) else { continue };
        if at[0] != to[0] || at[1] != to[1] {
            d.moved.push((panel.clone(), to));
            take(&mut w, u);
            put(&mut w, panel, to);
        }
    }
    for (s, side) in target.iter().enumerate() {
        for (r, record) in side.iter().enumerate() {
            for (p, pos) in record.iter().enumerate() {
                let Some(panel) = pos else { continue };
                let Some(at) = path_of(&w, &panel.uuid) else {
                    continue;
                };
                if at[2] != p {
                    d.moved.push((panel.clone(), [s, r, p]));
                    take(&mut w, &panel.uuid);
                    put(&mut w, panel.clone(), [s, r, p]);
                }
            }
        }
    }
    for panel in target.iter().flatten().flatten().flatten() {
        if let Some([s, r, p]) = path_of(&w, &panel.uuid)
            && let Some(Some(x)) = w.get(s).and_then(|x| x.get(r)).and_then(|x| x.get(p))
            && (x.kind != panel.kind || x.height != panel.height)
        {
            d.prop.push(panel.clone());
        }
    }
    d
}

fn panel_at(l: &Layout, uuid: &str) -> Option<Panel> {
    let [s, r, p] = path_of(l, uuid)?;
    l.get(s)?.get(r)?.get(p)?.clone()
}

pub fn apply(base: &Layout, d: &Diff) -> Layout {
    let mut w = base.clone();
    for u in &d.del {
        take(&mut w, u);
    }
    for (panel, path) in &d.add {
        if path_of(&w, &panel.uuid).is_none() {
            put(&mut w, panel.clone(), *path);
        }
    }
    for (panel, path) in &d.moved {
        if take(&mut w, &panel.uuid).is_some() {
            put(&mut w, panel.clone(), *path);
        }
    }
    for panel in &d.prop {
        if let Some([s, r, p]) = path_of(&w, &panel.uuid)
            && let Some(Some(x)) = w
                .get_mut(s)
                .and_then(|x| x.get_mut(r))
                .and_then(|x| x.get_mut(p))
        {
            x.kind = panel.kind.clone();
            x.height = panel.height.clone();
        }
    }
    w
}

fn atom(s: impl Into<String>) -> Node {
    Node::Atom(s.into())
}

fn placed_node(entries: &[(Panel, Path)]) -> Node {
    let mut v = vec![atom(entries.len().to_string())];
    for (panel, path) in entries {
        v.push(Node::List(vec![panel.node()]));
        v.push(atom("3"));
        v.extend(path.iter().map(|i| atom(i.to_string())));
    }
    Node::List(v)
}

pub fn diff_node(d: &Diff) -> Node {
    let mut del = vec![atom(d.del.len().to_string())];
    del.extend(d.del.iter().map(|u| atom(u.clone())));
    let mut prop = vec![atom(d.prop.len().to_string())];
    prop.extend(d.prop.iter().map(|p| Node::List(vec![p.node()])));
    Node::List(vec![
        atom("0"),
        placed_node(&d.add),
        Node::List(del),
        placed_node(&d.moved),
        Node::List(prop),
    ])
}

fn count_of(n: &Node) -> Result<usize, String> {
    n.at(0)
        .and_then(|c| c.text())
        .and_then(|c| c.parse::<usize>().ok())
        .ok_or_else(|| "a list without its count".to_string())
}

fn placed_of(n: &Node) -> Result<Vec<(Panel, Path)>, String> {
    let count = count_of(n)?;
    let mut out = Vec::with_capacity(count);
    let mut i = 1usize;
    for _ in 0..count {
        let panel = n
            .at(i)
            .and_then(|w| w.at(0))
            .ok_or("an entry without its panel")?;
        let k = n
            .at(i + 1)
            .and_then(|x| x.text())
            .and_then(|x| x.parse::<usize>().ok())
            .ok_or("an entry without the length of its path")?;
        if k != 3 {
            return Err(format!("a path of {k} indexes"));
        }
        let idx = |j: usize| -> Result<usize, String> {
            n.at(i + 2 + j)
                .and_then(|x| x.text())
                .and_then(|x| x.parse::<usize>().ok())
                .ok_or_else(|| "an index of a path".to_string())
        };
        out.push((Panel::of_node(panel)?, [idx(0)?, idx(1)?, idx(2)?]));
        i += 2 + k;
    }
    Ok(out)
}

pub fn diff_of_node(n: &Node) -> Result<Diff, String> {
    let part = |i: usize| {
        n.at(i)
            .ok_or_else(|| format!("the part {i} of the difference"))
    };
    let del = part(2)?;
    let del_count = count_of(del)?;
    let prop = part(4)?;
    let prop_count = count_of(prop)?;
    Ok(Diff {
        add: placed_of(part(1)?)?,
        del: (0..del_count)
            .map(|j| {
                del.at(1 + j)
                    .and_then(|x| x.text())
                    .map(str::to_ascii_lowercase)
                    .ok_or_else(|| "a deleted uuid".to_string())
            })
            .collect::<Result<_, _>>()?,
        moved: placed_of(part(3)?)?,
        prop: (0..prop_count)
            .map(|j| {
                prop.at(1 + j)
                    .and_then(|w| w.at(0))
                    .ok_or_else(|| "a changed panel".to_string())
                    .and_then(Panel::of_node)
            })
            .collect::<Result<_, _>>()?,
    })
}
