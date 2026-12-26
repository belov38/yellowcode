use std::collections::{BTreeMap, HashMap, HashSet};

use brace::{Guid, Node};
use md_model::{Configuration, MdKind, MdObject};
use mdconf::EntryData;

use super::customize::{AddedField, Customization};

const STORED_TYPE: &str = "26dd7966-73e2-493e-b3f2-ceedf6b9f0c9";

const CLASSES: [(&str, ItemClass); 6] = [
    ("cd5394d0-7dda-4b56-8927-93ccbe967a01", ItemClass::Group),
    ("77ffcc29-7f2d-4223-b22f-19666e7250ba", ItemClass::Field),
    (
        "3d3cb80c-508b-41fa-8a18-680cdf5f1712",
        ItemClass::Decoration,
    ),
    ("a9f3b1ac-f51b-431e-b102-55a69acdecad", ItemClass::Button),
    ("143c00f7-a42d-4cd7-9189-88e4467dc768", ItemClass::Table),
    ("c5259a1d-518a-4afd-b98d-0176027e4feb", ItemClass::Addition),
];

const DEFAULT_NAVIGATOR: &str = "{22,{0},0,0,0,7,\"Navigator\",{1,0},{1,0},0,1,0,0,0,2,2,{4,4,{0},4},{8,3,0,1,100},\
{0,0,0},0,0,1,0,1,{12,{0},0,0,0,0,\"NavigatorExtendedTooltip\",{1,0},{1,0},1,0,0,2,2,{4,4,{0},4},{8,3,0,1,100},\
{0,0,0},1,{5,0,0,3,0,{0,1,0},{4,4,{0},4},{4,4,{0},4},{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e}},\
0,1,2,{1,{1,0},0},0,0,1,0,0,1,0,3,3,0,0},0,3,3,0}";

const ADDED_FIELD_NODE: &str = "{48,{0,02023637-7868-4a5f-8576-835a76e0c9ba},0,1,1,{0,{0,{\"B\",1},0}},1,\"\",1,0,{1,0},{1,0},{0},{0},1,0,2,\
0,2,{1,0},{1,0},1,1,0,3,0,3,1,3,0,{4,0,{0},\"\",-1,-1,1,0,\"\"},{4,0,{0},\"\",-1,-1,1,0,\"\"},{4,4,{0},4},{8,3,0,\
1,100},{4,4,{0},4},{4,4,{0},4},{4,4,{0},4},{8,3,0,1,100},{0,0,0},1,{12,0,0,2,2,2,{1,0},0,{4,4,{0},4},{4,\
4,{0},4},{8,3,0,1,100},2,{0,1,0},{4,4,{0},4},{3,0,{0},0,1,0,48312c09-257f-4b29-b280-284dd89efc1e},1,0,0,\
1,0,2},{0,1,0},1,{22,{0,02023637-7868-4a5f-8576-835a76e0c9ba},0,0,0,8,\"КонтекстноеМеню\",{1,0},{1,0},0,1,\
0,0,0,2,2,{4,4,{0},4},{8,3,0,1,100},{0,0,0},1,{1,1},0,1,0,0,0,3,3,0},1,{\"Pattern\"},{\"Pattern\"},\"\",\"\",{0},\
0,0,1,{12,{0,02023637-7868-4a5f-8576-835a76e0c9ba},0,0,0,0,\"РасширеннаяПодсказка\",{1,0},{1,0},1,0,0,2,2,\
{4,4,{0},4},{8,3,0,1,100},{0,0,0},1,{5,0,0,3,0,{0,1,0},{4,4,{0},4},{4,4,{0},4},{3,0,{0},0,1,0,\
48312c09-257f-4b29-b280-284dd89efc1e}},0,1,2,{1,{1,0},0},0,0,1,0,0,1,0,3,3,0,0},3,3,0,0,0,0,2,0,1,1,{22,\
{0},1,0,0,10,\"ПанельДействийВыделенныхСтрок\",{1,0},{1,0},0,1,0,0,0,2,2,{4,4,{0},4},{8,3,0,1,100},{0,0,0},\
1,{0,1,0,1},0,1,0,0,0,3,3,0},0,0,2,0,0,1,2,0,0,0}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemClass {
    Group,
    Field,
    Decoration,
    Button,
    Table,
    Addition,
}

fn class_of(guid: &str) -> Option<ItemClass> {
    CLASSES
        .iter()
        .find(|(g, _)| g.eq_ignore_ascii_case(guid))
        .map(|(_, c)| *c)
}

fn is_item(node: &Node) -> bool {
    let Some(list) = node.as_list() else {
        return false;
    };
    list.len() >= 7
        && list
            .first()
            .and_then(Node::as_atom)
            .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        && list.get(1).is_some_and(Node::is_list)
}

pub(crate) fn parse_form_composite_id(form_id: &str) -> Option<(&str, &str)> {
    let mut parts = form_id.rsplit(':');
    let uuid = parts.next()?;
    let kind = parts.next()?;
    if parts.next() != Some("md") || parts.next() != Some("form") || parts.next() != Some("urn") {
        return None;
    }
    if kind.is_empty() || !kind.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Guid::parse(uuid)?;
    Some((kind, uuid))
}

fn find_config_form(cfg: &Configuration, id: Guid) -> Option<&md_model::forms::Form> {
    let mut stack: Vec<&MdObject> = cfg.objects.iter().collect();
    while let Some(o) = stack.pop() {
        if o.kind == MdKind::CommonForm
            && o.id == id
            && let Some(f) = &o.form
        {
            return Some(f);
        }
        if let Some(f) = o
            .forms
            .iter()
            .find(|s| s.id == id)
            .and_then(|s| s.form.as_ref())
        {
            return Some(f);
        }
        let mut external: Vec<_> = o.external.iter().collect();
        while let Some(e) = external.pop() {
            if let Some(f) = e
                .forms
                .iter()
                .find(|s| s.id == id)
                .and_then(|s| s.form.as_ref())
            {
                return Some(f);
            }
            external.extend(&e.nested);
        }
        stack.extend(&o.subsystems);
    }
    None
}

pub(crate) fn is_config_form(cfg: &Configuration, form_id: &str) -> bool {
    let Some((kind, uuid_str)) = parse_form_composite_id(form_id) else {
        return false;
    };
    kind == "0" && Guid::parse(uuid_str).is_some_and(|uuid| find_config_form(cfg, uuid).is_some())
}

pub(crate) fn config_form_59(cfg: &Configuration, uuid: Guid) -> Result<Node, String> {
    let form = find_config_form(cfg, uuid)
        .ok_or_else(|| format!("configuration form {uuid} is not loaded"))?;
    let source = form
        .source
        .as_ref()
        .ok_or_else(|| format!("configuration form {uuid} has no stored source"))?;
    let parsed;
    let root = if let Some(data) = source.entry() {
        let EntryData::Brace(doc) = data else {
            return Err(format!("configuration form {uuid} is not a brace entry"));
        };
        &doc.root
    } else {
        let bytes = source
            .bytes()
            .ok_or_else(|| format!("configuration form {uuid} source has no bytes"))?;
        parsed = brace::parse_doc(bytes)
            .map_err(|e| format!("configuration form {uuid} does not parse: {e:?}"))?;
        &parsed.root
    };
    let (translated, _) = mdconf::forms::translate_entry(root)
        .map_err(|e| format!("configuration form {uuid} cannot be translated to 4/59: {e}"))?;
    let form_node = translated
        .at(1)
        .cloned()
        .ok_or_else(|| format!("configuration form {uuid} entry lacks form body"))?;
    if form_node.at(0).and_then(Node::as_atom) != Some("59") {
        return Err(format!(
            "configuration form {uuid} translated version is not 59"
        ));
    }
    Ok(form_node)
}

#[derive(Clone, Debug)]
struct ItemMeta {
    class: ItemClass,
    kind_code: String,
    base_visible: bool,
    base_children: Vec<String>,
    table_flags: Option<[String; 4]>,
}

fn table_flags(list: &[Node]) -> Option<[String; 4]> {
    if list.first().and_then(Node::as_atom) != Some("73") {
        return None;
    }
    let shift = usize::from(has_user_visible(list, ItemClass::Table));
    let at = |i: usize| {
        list.get(i - 1 + shift)
            .and_then(Node::as_atom)
            .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            .map(str::to_string)
    };
    Some([at(34)?, at(17)?, at(40)?, at(20)?])
}

fn uv_index(class: ItemClass) -> usize {
    match class {
        ItemClass::Button => 3,
        _ => 4,
    }
}

fn has_user_visible(list: &[Node], class: ItemClass) -> bool {
    let uv = uv_index(class);
    list.get(uv).and_then(Node::as_atom) == Some("1") && list.get(uv + 1).is_some_and(Node::is_list)
}

fn read_user_visible(list: &[Node], class: ItemClass) -> bool {
    if !has_user_visible(list, class) {
        return true;
    }
    let uv = uv_index(class);
    let Some(uv_node) = list.get(uv + 1) else {
        return true;
    };
    !contains_bool_false(uv_node)
}

fn contains_bool_false(node: &Node) -> bool {
    let Some(items) = node.as_list() else {
        return false;
    };
    if items.len() == 2 && items[0].as_str() == Some("B") && items[1].as_atom() == Some("0") {
        return true;
    }
    items.iter().any(contains_bool_false)
}

fn set_user_visible(list: &mut Vec<Node>, class: ItemClass, visible: bool) {
    let uv = uv_index(class);
    let flag_node = Node::list(vec![
        Node::atom("0"),
        Node::list(vec![
            Node::atom("0"),
            Node::list(vec![
                Node::str("B"),
                Node::atom(if visible { "1" } else { "0" }),
            ]),
            Node::atom("0"),
        ]),
    ]);
    if has_user_visible(list, class) {
        list[uv + 1] = flag_node;
    } else if uv < list.len() {
        list[uv] = Node::atom("1");
        list.insert(uv + 1, flag_node);
    }
}

fn item_name(list: &[Node], class: ItemClass) -> Option<String> {
    let shift = usize::from(has_user_visible(list, class));
    let end = (12 + shift).min(list.len());
    list.get(2..end)?
        .iter()
        .find_map(|n| n.as_str().map(str::to_string))
}

fn item_kind_code(list: &[Node], class: ItemClass) -> String {
    let shift = usize::from(has_user_visible(list, class));
    list.get(5 + shift)
        .and_then(Node::as_atom)
        .unwrap_or("0")
        .to_string()
}

fn find_item_children_span(list: &[Node]) -> Option<(usize, usize, usize)> {
    let mut i = 0;
    while i + 1 < list.len() {
        if list[i].as_atom().and_then(class_of).is_some() && is_item(&list[i + 1]) {
            let count_pos = i.checked_sub(1)?;
            let mut end = i;
            while end + 1 < list.len()
                && list[end].as_atom().and_then(class_of).is_some()
                && is_item(&list[end + 1])
            {
                end += 2;
            }
            return Some((count_pos, i, end));
        }
        i += 1;
    }
    None
}

fn find_form_children_span(form: &[Node]) -> Option<(usize, usize, usize)> {
    let k = usize::try_from(form.get(18)?.as_i64()?).ok()?;
    let i = 19usize.checked_add(k.checked_mul(2)?)?;
    let count_pos = i.checked_add(4)?;
    let cnt = usize::try_from(form.get(count_pos)?.as_i64()?).ok()?;
    let first = count_pos.checked_add(1)?;
    let end = first.checked_add(cnt.checked_mul(2)?)?;
    if end > form.len() {
        return None;
    }
    Some((count_pos, first, end))
}

fn collect_item_meta(
    raw: &Node,
    class: ItemClass,
    out: &mut HashMap<String, ItemMeta>,
) -> Option<String> {
    let list = raw.as_list()?;
    let name = item_name(list, class)?;
    let kind_code = item_kind_code(list, class);
    let base_visible = read_user_visible(list, class);
    let mut base_children = Vec::new();
    if let Some((_, first, end)) = find_item_children_span(list) {
        let mut idx = first;
        while idx + 1 < end {
            if let Some(ccls) = list[idx].as_atom().and_then(class_of)
                && let Some(cname) = collect_item_meta(&list[idx + 1], ccls, out)
            {
                base_children.push(cname);
            }
            idx += 2;
        }
    }
    let table_flags = (class == ItemClass::Table)
        .then(|| table_flags(list))
        .flatten();
    out.insert(
        name.clone(),
        ItemMeta {
            class,
            kind_code,
            base_visible,
            base_children,
            table_flags,
        },
    );
    Some(name)
}

fn collect_form_meta(form: &Node) -> Result<(Vec<String>, HashMap<String, ItemMeta>), String> {
    let list = form.as_list().ok_or("form node is not a list")?;
    let (_, first, end) = find_form_children_span(list).ok_or("form children span not found")?;
    let mut map = HashMap::new();
    let mut top = Vec::new();
    let mut idx = first;
    while idx + 1 < end {
        let cls = list[idx]
            .as_atom()
            .and_then(class_of)
            .ok_or("unknown top-level item class GUID in form")?;
        if let Some(name) = collect_item_meta(&list[idx + 1], cls, &mut map) {
            top.push(name);
        }
        idx += 2;
    }
    Ok((top, map))
}

pub(crate) fn compute_order_diff(base: &[String], cur: &[String]) -> Vec<(String, usize)> {
    if base == cur {
        return Vec::new();
    }
    let m = base.len();
    let n = cur.len();
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            dp[i][j] = if base[i] == cur[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let mut kept_cur = vec![false; n];
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if base[i] == cur[j] {
            kept_cur[j] = true;
            i += 1;
            j += 1;
        } else if dp[i][j + 1] >= dp[i + 1][j] {
            j += 1;
        } else {
            i += 1;
        }
    }
    cur.iter()
        .enumerate()
        .filter(|(idx, _)| !kept_cur[*idx])
        .map(|(idx, name)| (name.clone(), idx))
        .collect()
}

fn empty_lws() -> Node {
    Node::list(vec![Node::atom("1"), Node::atom("0")])
}

fn order_node(moved: &[(String, usize)], base: &[String]) -> Node {
    let mut mv = Vec::with_capacity(1 + moved.len() * 2);
    mv.push(Node::atom(moved.len().to_string()));
    for (name, idx) in moved {
        mv.push(Node::str(name.clone()));
        mv.push(Node::atom(idx.to_string()));
    }
    let mut bs = Vec::with_capacity(1 + base.len());
    bs.push(Node::atom(base.len().to_string()));
    for name in base {
        bs.push(Node::str(name.clone()));
    }
    Node::list(vec![Node::list(mv), Node::list(bs)])
}

fn field_record_v7(visible: bool, kind_code: &str) -> Node {
    Node::list(vec![
        Node::atom("1"),
        Node::atom("0"),
        Node::atom(if visible { "1" } else { "0" }),
        Node::atom(kind_code),
        Node::atom("1"),
        empty_lws(),
        Node::atom("0"),
        Node::atom("2"),
        empty_lws(),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::str(""),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("2"),
        Node::atom("0"),
        Node::atom("0"),
        empty_lws(),
        Node::atom("2"),
        Node::atom("0"),
        Node::atom("0"),
        Node::list(vec![Node::atom("0")]),
        Node::atom("0"),
    ])
}

fn item_id(id: i64) -> Node {
    Node::list(vec![
        Node::atom(id.to_string()),
        Node::atom("02023637-7868-4a5f-8576-835a76e0c9ba"),
    ])
}

fn added_field_node(a: &AddedField) -> Result<Node, String> {
    let no = |what: &str| format!("the field {} the user added: {what}", a.name);
    let stored = a.stored.as_ref().ok_or_else(|| no("not resolved"))?;
    let id = a.id.ok_or_else(|| no("without its id"))?;
    let (menu, tooltip) = a.parts.ok_or_else(|| no("without the ids of its parts"))?;
    if a.prop.is_empty() {
        return Err(no("without its numbered path"));
    }
    let pattern = brace::parse(&stored.pattern).map_err(|e| no(&format!("its type: {e:?}")))?;
    let mut node =
        brace::parse(ADDED_FIELD_NODE).map_err(|e| format!("the added field node: {e:?}"))?;
    let l = node.as_list_mut().ok_or("the added field node")?;
    let shape = || "the added field node".to_string();
    let mut prop = vec![Node::atom(a.prop.len().to_string())];
    prop.extend(
        a.prop
            .iter()
            .map(|p| Node::list(vec![Node::atom(p.to_string())])),
    );
    let mut set = |i: usize, v: Node| -> Result<(), String> {
        *l.get_mut(i).ok_or_else(shape)? = v;
        Ok(())
    };
    set(1, item_id(id))?;
    set(7, Node::str(a.name.clone()))?;
    set(12, Node::list(prop))?;
    set(29, Node::atom(if a.auto_cell_height { "1" } else { "0" }))?;
    set(45, pattern)?;
    set(47, Node::str(a.path.clone()))?;
    for (at, part_id, suffix) in [
        (43, Some(menu), "КонтекстноеМеню"),
        (53, Some(tooltip), "РасширеннаяПодсказка"),
        (64, None, "ПанельДействийВыделенныхСтрок"),
    ] {
        let part = l
            .get_mut(at)
            .and_then(Node::as_list_mut)
            .ok_or_else(shape)?;
        if let Some(pid) = part_id {
            *part.get_mut(1).ok_or_else(shape)? = item_id(pid);
        }
        *part.get_mut(6).ok_or_else(shape)? = Node::str(format!("{}{suffix}", a.name));
    }
    Ok(node)
}

fn added_field_record_v7(data_path: &str) -> Node {
    let mut rec = field_record_v7(true, "0");
    if let Some(l) = rec.as_list_mut() {
        l[1] = Node::atom("1");
        l[13] = Node::str(data_path.to_string());
    }
    rec
}

fn button_record_v7(visible: bool) -> Node {
    Node::list(vec![
        Node::atom("1"),
        Node::atom("0"),
        Node::atom(if visible { "1" } else { "0" }),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("2"),
        empty_lws(),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::list(vec![Node::atom("0")]),
        Node::atom("0"),
        Node::atom("0"),
    ])
}

fn decoration_record_v7(visible: bool, kind_code: &str) -> Node {
    Node::list(vec![
        Node::atom("1"),
        Node::atom("0"),
        Node::atom(if visible { "1" } else { "0" }),
        Node::atom(kind_code),
        Node::list(vec![Node::atom("0"), Node::atom("0")]),
        empty_lws(),
        Node::atom("2"),
        Node::atom("2"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::list(vec![Node::atom("0")]),
    ])
}

fn table_record_v7(
    vis_changed: bool,
    visible: bool,
    moved: &[(String, usize)],
    base: &[String],
    flags: Option<&[String; 4]>,
) -> Node {
    let flag =
        |i: usize, default: &str| Node::atom(flags.map_or(default, |f| f[i].as_str()).to_string());
    let props = Node::list(vec![
        Node::atom(if vis_changed { "1" } else { "0" }),
        Node::atom("0"),
        Node::atom(if visible { "1" } else { "0" }),
        Node::atom("0"),
        empty_lws(),
        empty_lws(),
        Node::atom("0"),
        flag(0, "0"),
        flag(1, "1"),
        Node::atom("0"),
        Node::atom("60"),
        Node::atom("0"),
        flag(2, "1"),
        Node::atom("0"),
        flag(3, "0"),
        Node::atom("2"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::list(vec![Node::atom("0")]),
        Node::atom("2"),
    ]);
    Node::list(vec![props, order_node(moved, base)])
}

fn group_record_v7(
    vis_changed: bool,
    visible: bool,
    kind_code: &str,
    moved: &[(String, usize)],
    base: &[String],
) -> Node {
    let props = Node::list(vec![
        Node::atom(if vis_changed { "1" } else { "0" }),
        Node::atom("0"),
        Node::atom(if visible { "1" } else { "0" }),
        Node::atom(kind_code),
        empty_lws(),
        empty_lws(),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        Node::atom("0"),
        empty_lws(),
        Node::atom("0"),
        Node::atom("0"),
        Node::list(vec![Node::atom("0")]),
        Node::atom("2"),
    ]);
    Node::list(vec![props, order_node(moved, base)])
}

fn prune_item(
    raw: &Node,
    class: ItemClass,
    recorded: &HashSet<String>,
    vis_updates: &HashMap<String, bool>,
    orders: &HashMap<String, Vec<String>>,
    grafts: &Grafts,
) -> Option<Node> {
    let mut list = raw.as_list()?.to_vec();
    let name = item_name(&list, class)?;
    let self_recorded = recorded.contains(&name);
    let mut kept_children: Vec<(String, Node, Node)> = Vec::new();
    let span = find_item_children_span(&list);
    if let Some((_, first, end)) = span {
        let mut idx = first;
        while idx + 1 < end {
            if let Some(ccls) = list[idx].as_atom().and_then(class_of)
                && let Some(pruned) =
                    prune_item(&list[idx + 1], ccls, recorded, vis_updates, orders, grafts)
            {
                let cname = pruned
                    .as_list()
                    .and_then(|l| item_name(l, ccls))
                    .unwrap_or_default();
                kept_children.push((cname, list[idx].clone(), pruned));
            }
            idx += 2;
        }
    }
    if !self_recorded && kept_children.is_empty() {
        return None;
    }
    if let Some(extra) = grafts.get(&name) {
        span?;
        kept_children.extend(extra.iter().cloned());
    }
    if let Some(order) = orders.get(&name) {
        kept_children
            .sort_by_key(|(cn, _, _)| order.iter().position(|o| o == cn).unwrap_or(usize::MAX));
    }
    if let Some((count_pos, first, end)) = span {
        list[count_pos] = Node::atom(kept_children.len().to_string());
        let mut replacement = Vec::with_capacity(kept_children.len() * 2);
        for (_, guid, child) in kept_children {
            replacement.push(guid);
            replacement.push(child);
        }
        list.splice(first..end, replacement);
    }
    if let Some(&vis) = vis_updates.get(&name) {
        set_user_visible(&mut list, class, vis);
    }
    Some(Node::List(list))
}

type Grafts = HashMap<String, Vec<(String, Node, Node)>>;

fn find_in_59(form: &Node, name: &str) -> Option<(String, Node, Node)> {
    fn walk(
        list: &[Node],
        span: Option<(usize, usize, usize)>,
        parent: &str,
        name: &str,
    ) -> Option<(String, Node, Node)> {
        let (_, first, end) = span?;
        let mut idx = first;
        while idx + 1 < end {
            let cls = list[idx].as_atom().and_then(class_of)?;
            let child = list[idx + 1].as_list()?;
            let cname = item_name(child, cls)?;
            if cname == name {
                return Some((parent.to_string(), list[idx].clone(), list[idx + 1].clone()));
            }
            if let Some(found) = walk(child, find_item_children_span(child), &cname, name) {
                return Some(found);
            }
            idx += 2;
        }
        None
    }
    let list = form.as_list()?;
    walk(list, find_form_children_span(list), "", name)
}

fn keep_unapplied(
    prev: &str,
    meta: &HashMap<String, ItemMeta>,
    hidden: &HashSet<&str>,
    written: &[&str],
    records: &mut BTreeMap<String, Node>,
    grafts: &mut Grafts,
) -> Result<(), String> {
    let root = brace::parse(prev.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("the stored settings: {e:?}"))?;
    let body = root
        .at(2)
        .and_then(Node::as_list)
        .ok_or("the stored settings: no body")?;
    let form = body.get(2).ok_or("the stored settings: no form")?;
    let kept: Vec<(&str, &[Node])> = body
        .get(5..)
        .unwrap_or_default()
        .iter()
        .filter_map(|r| Some((r.at(0)?.as_str()?, r.at(1)?.as_list()?)))
        .filter(|(name, rec)| {
            !super::customize::applied_with(name, rec, written) || !meta.contains_key(*name)
        })
        .collect();
    if kept.is_empty() {
        return Ok(());
    }
    let version = body
        .first()
        .and_then(Node::as_atom)
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|v| (3..=7).contains(v))
        .ok_or("rewriting the settings of 1C of a version the server does not know")?;
    for (name, rec) in kept {
        let mut rec = rec.to_vec();
        if version < 7 {
            let class =
                find_in_59(form, name).and_then(|(_, guid, _)| guid.as_atom().and_then(class_of));
            upgrade_record(version, class, &mut rec).map_err(|why| {
                format!("the settings of 1C of the version {version}: {why} of {name}")
            })?;
        }
        match rec.first() {
            Some(props) if props.is_list() => {
                if records.contains_key(name) {
                    return Err(format!(
                        "reordering {name} over its settings of 1C the server does not apply"
                    ));
                }
            }
            Some(mask) => {
                let mut mask = mask
                    .as_atom()
                    .and_then(|m| m.parse::<u64>().ok())
                    .ok_or_else(|| format!("the changes of {name}"))?;
                if rec.get(1).and_then(Node::as_atom) == Some("1") || !meta.contains_key(name) {
                    let (parent, guid, node) = find_in_59(form, name)
                        .ok_or_else(|| format!("the item {name} of 1C has no node"))?;
                    grafts
                        .entry(parent)
                        .or_default()
                        .push((name.to_string(), guid, node));
                } else if let Some(m) = meta.get(name) {
                    let visible = !hidden.contains(name);
                    if let Some(v) = rec.get_mut(2) {
                        *v = Node::atom(if visible { "1" } else { "0" });
                    }
                    if visible == m.base_visible {
                        mask &= !1;
                    } else {
                        mask |= 1;
                    }
                    if mask == 0 {
                        records.remove(name);
                        continue;
                    }
                    rec[0] = Node::atom(mask.to_string());
                }
            }
            None => continue,
        }
        records.insert(name.to_string(), Node::List(rec));
    }
    Ok(())
}

fn upgrade_record(
    version: u32,
    class: Option<ItemClass>,
    rec: &mut Vec<Node>,
) -> Result<(), String> {
    let parent_changed = || Node::list(vec![Node::atom("0")]);
    match class {
        Some(ItemClass::Field) => {
            if version <= 3 {
                rec.push(parent_changed());
            }
            if version <= 5 {
                rec.push(Node::atom("0"));
            }
        }
        Some(ItemClass::Decoration) => {
            if version <= 3 {
                rec.push(parent_changed());
            }
        }
        Some(ItemClass::Button) => {
            if version <= 3 {
                rec.push(parent_changed());
            }
            if version <= 4 {
                let raw = match rec.get(7).and_then(Node::as_atom) {
                    Some("2") => "0",
                    Some("0") => "1",
                    Some("1") => "2",
                    _ => return Err("the place of a button".into()),
                };
                rec.push(Node::atom(raw));
                rec.push(Node::atom("0"));
            }
        }
        Some(c @ (ItemClass::Table | ItemClass::Group)) => {
            let at = if c == ItemClass::Table { 7 } else { 13 };
            let props = rec
                .first_mut()
                .and_then(Node::as_list_mut)
                .ok_or("the properties of a container")?;
            let set = props
                .get(at)
                .and_then(Node::as_atom)
                .ok_or("the properties of a container")?
                != "0";
            if version <= 3 {
                props.push(parent_changed());
            }
            if version <= 6 {
                props[at] = Node::atom("0");
                props.push(Node::atom(if set { "2" } else { "0" }));
            }
        }
        None => {}
        Some(ItemClass::Addition) => return Err("an addition".into()),
    }
    Ok(())
}

fn prune_form_59(
    form: &Node,
    recorded: &HashSet<String>,
    vis_updates: &HashMap<String, bool>,
    orders: &HashMap<String, Vec<String>>,
    grafts: &Grafts,
) -> Result<Node, String> {
    let mut list = form.as_list().ok_or("form node is not a list")?.to_vec();
    let (count_pos, first, end) =
        find_form_children_span(&list).ok_or("form children span not found")?;
    let mut kept: Vec<(String, Node, Node)> = Vec::new();
    let mut idx = first;
    while idx + 1 < end {
        let cls = list[idx]
            .as_atom()
            .and_then(class_of)
            .ok_or("unknown top-level item class GUID")?;
        if let Some(pruned) = prune_item(&list[idx + 1], cls, recorded, vis_updates, orders, grafts)
        {
            let cname = pruned
                .as_list()
                .and_then(|l| item_name(l, cls))
                .unwrap_or_default();
            kept.push((cname, list[idx].clone(), pruned));
        }
        idx += 2;
    }
    if let Some(extra) = grafts.get("") {
        kept.extend(extra.iter().cloned());
    }
    if let Some(order) = orders.get("") {
        kept.sort_by_key(|(cn, _, _)| order.iter().position(|o| o == cn).unwrap_or(usize::MAX));
    }
    list[count_pos] = Node::atom(kept.len().to_string());
    let mut replacement = Vec::with_capacity(kept.len() * 2);
    for (_, guid, child) in kept {
        replacement.push(guid);
        replacement.push(child);
    }
    list.splice(first..end, replacement);
    Ok(Node::List(list))
}

fn record_names(prev: Option<&str>) -> HashSet<String> {
    let Some(root) = prev.and_then(|p| brace::parse(p.trim_start_matches('\u{feff}')).ok()) else {
        return HashSet::new();
    };
    root.at(2)
        .and_then(Node::as_list)
        .and_then(|b| b.get(5..))
        .unwrap_or_default()
        .iter()
        .filter_map(|r| r.at(0)?.as_str().map(str::to_string))
        .collect()
}

pub(crate) fn encode_form_settings_v7(
    kind: &str,
    uuid: &str,
    base_form_59: &Node,
    custom: &Customization,
    prev: Option<&str>,
    elements: Option<&Node>,
) -> Result<Option<String>, String> {
    let (_top_base, meta) = collect_form_meta(base_form_59)?;
    let hidden_set: HashSet<&str> = custom.hidden.iter().map(String::as_str).collect();
    let order_map: HashMap<String, Vec<String>> = custom.order.iter().cloned().collect();

    let prev_names = record_names(prev);
    let mut created: Vec<&AddedField> = Vec::new();
    let mut written: Vec<&str> = Vec::new();
    for a in &custom.added {
        let in_table = a
            .parent
            .as_ref()
            .and_then(|p| meta.get(p))
            .is_some_and(|m| m.class == ItemClass::Table);
        if !in_table || meta.contains_key(&a.name) || hidden_set.contains(a.name.as_str()) {
            continue;
        }
        if prev_names.contains(&a.name) {
            written.push(&a.name);
        } else if a.stored.is_some() {
            written.push(&a.name);
            created.push(a);
        }
    }

    let mut records: BTreeMap<String, Node> = BTreeMap::new();
    let mut vis_updates: HashMap<String, bool> = HashMap::new();

    for (name, m) in &meta {
        let cur_vis = !hidden_set.contains(name.as_str());
        let vis_changed = cur_vis != m.base_visible;
        if vis_changed {
            vis_updates.insert(name.clone(), cur_vis);
        }
        let moved = match order_map.get(name) {
            Some(cur_order) if !m.base_children.is_empty() => {
                let filtered: Vec<String> = cur_order
                    .iter()
                    .filter(|c| m.base_children.contains(c) || written.contains(&c.as_str()))
                    .cloned()
                    .collect();
                let of_base = filtered
                    .iter()
                    .filter(|c| m.base_children.contains(c))
                    .count();
                if of_base == m.base_children.len() {
                    compute_order_diff(&m.base_children, &filtered)
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        };
        if !vis_changed && moved.is_empty() {
            continue;
        }
        let rec = match m.class {
            ItemClass::Field => field_record_v7(cur_vis, &m.kind_code),
            ItemClass::Button => button_record_v7(cur_vis),
            ItemClass::Decoration => decoration_record_v7(cur_vis, &m.kind_code),
            ItemClass::Table => table_record_v7(
                vis_changed,
                cur_vis,
                &moved,
                &m.base_children,
                m.table_flags.as_ref(),
            ),
            ItemClass::Group => {
                group_record_v7(vis_changed, cur_vis, &m.kind_code, &moved, &m.base_children)
            }
            ItemClass::Addition => {
                return Err(format!("customizing Addition item {name} is not supported"));
            }
        };
        records.insert(name.clone(), rec);
    }

    let mut grafts = Grafts::new();
    if let Some(prev) = prev {
        keep_unapplied(
            prev,
            &meta,
            &hidden_set,
            &written,
            &mut records,
            &mut grafts,
        )?;
    }
    for a in created {
        let (Some(parent), Some(stored)) = (&a.parent, &a.stored) else {
            continue;
        };
        records.insert(a.name.clone(), added_field_record_v7(&stored.data_path));
        grafts.entry(parent.clone()).or_default().push((
            a.name.clone(),
            Node::atom(CLASSES[1].0),
            added_field_node(a)?,
        ));
    }

    if records.is_empty() && elements.is_none() {
        return Ok(None);
    }

    let mut recorded: HashSet<String> = records.keys().cloned().collect();
    recorded.extend(grafts.keys().filter(|p| !p.is_empty()).cloned());
    let pruned_form = prune_form_59(base_form_59, &recorded, &vis_updates, &order_map, &grafts)?;
    let nav = brace::parse(DEFAULT_NAVIGATOR).map_err(|e| format!("default navigator: {e:?}"))?;

    let mut body = Vec::with_capacity(5 + records.len());
    body.push(Node::atom("7"));
    body.push(Node::list(vec![
        Node::atom(kind.to_string()),
        Node::atom(uuid.to_lowercase()),
    ]));
    body.push(pruned_form);
    body.push(Node::list(vec![nav]));
    body.push(Node::atom(records.len().to_string()));
    for (name, rec) in records {
        body.push(Node::list(vec![Node::str(name), rec]));
    }
    body.extend(elements.cloned());

    let root = Node::list(vec![
        Node::str("#"),
        Node::atom(STORED_TYPE),
        Node::List(body),
    ]);
    Ok(Some(brace::to_text_with(&root, brace::Newline::CrLf)))
}

struct BuildFacts<'a>(&'a Configuration);

impl mdconf::forms::FormSettingsLookup for BuildFacts<'_> {
    fn name(&self, id: &Guid) -> Option<&str> {
        mdconf::forms::FormSettingsLookup::name(self.0, id)
    }
    fn type_name(&self, id: &Guid) -> Option<&str> {
        mdconf::forms::FormSettingsLookup::type_name(self.0, id)
    }
    fn sub_header(&self, id: &Guid) -> Option<&[usize]> {
        mdconf::forms::FormSettingsLookup::sub_header(self.0, id)
    }
    fn common_picture(&self, name: &str) -> bool {
        mdconf::forms::FormSettingsLookup::common_picture(self.0, name)
    }
}

impl mdconf::forms::FormResolution for BuildFacts<'_> {
    fn predefined_name(&self, id: &Guid) -> Option<&str> {
        mdconf::forms::FormResolution::predefined_name(self.0, id)
    }
    fn without_standard_commands(&self, full: &str) -> bool {
        mdconf::forms::FormResolution::without_standard_commands(self.0, full)
    }
}

impl mdconf::forms::xml_build::FormBuildResolution for BuildFacts<'_> {
    fn metadata_id(&self, name: &str) -> Option<Guid> {
        if let Some(id) = Guid::parse(name) {
            return Some(id);
        }
        let mut ids = self.0.index.names.iter().filter(|(_, n)| *n == name);
        let (id, _) = ids.next()?;
        ids.next().is_none().then_some(*id)
    }
    fn type_id(&self, name: &str) -> Option<Guid> {
        let name = name.strip_prefix("cfg:").unwrap_or(name);
        let mut ids = self.0.index.types.iter().filter(|(_, n)| *n == name);
        let (id, _) = ids.next()?;
        ids.next().is_none().then_some(*id)
    }
    fn metadata_entries(&self, visit: &mut dyn FnMut(Guid, &str)) {
        for (id, name) in &self.0.index.names {
            visit(*id, name);
        }
    }
    fn predefined_id(&self, name: &str) -> Option<Guid> {
        let mut ids = self.0.predef.iter().filter(|(_, n)| *n == name);
        let (id, _) = ids.next()?;
        ids.next().is_none().then_some(*id)
    }
}

pub(crate) fn generated_form_59(cfg: &Configuration, form_id: &str) -> Result<Node, String> {
    use mdconf::forms::xml_build::{FormBuildInput, build_form};
    let g = super::generated::of_urn(cfg, form_id)
        .ok_or_else(|| format!("{form_id} is not a generated form"))?;
    let xml = super::descr::form_xml_text(cfg, g.pseudo)
        .ok_or_else(|| format!("the generated form {form_id} has no description"))?;
    let owner = format!("{}.{}", g.object.kind.as_str(), g.object.name);
    let budget = memory_budget::MemoryBudget::new(memory_budget::Limits::new(256 << 20));
    let built = build_form(
        FormBuildInput {
            xml: xml.as_bytes(),
            module: "",
            files: &[],
            owner: Some(&owner),
        },
        &BuildFacts(cfg),
        &budget,
        &|| false,
    )
    .map_err(|e| format!("the generated form {form_id} cannot be serialized: {e}"))?;
    let doc = brace::parse_doc(built.as_bytes())
        .map_err(|e| format!("the generated form {form_id} does not parse: {e:?}"))?;
    let form_node = doc
        .root
        .at(1)
        .cloned()
        .ok_or_else(|| format!("the generated form {form_id} has no form body"))?;
    if form_node.at(0).and_then(Node::as_atom) != Some("59") {
        return Err(format!("the generated form {form_id} is not of version 59"));
    }
    Ok(form_node)
}

pub(crate) fn is_persisted_form(cfg: &Configuration, form_id: &str) -> bool {
    is_config_form(cfg, form_id) || super::generated::of_urn(cfg, form_id).is_some()
}

pub(crate) fn encode_config_form_settings(
    cfg: &Configuration,
    form_id: &str,
    custom: &Customization,
    prev: Option<&str>,
    elements: Option<&Node>,
) -> Result<Option<String>, String> {
    let (kind, uuid_str) = parse_form_composite_id(form_id)
        .ok_or_else(|| format!("unsupported form id {form_id} for settings serialization"))?;
    let base_form = if is_config_form(cfg, form_id) {
        let uuid = Guid::parse(uuid_str).ok_or_else(|| format!("invalid form uuid {uuid_str}"))?;
        config_form_59(cfg, uuid)?
    } else {
        generated_form_59(cfg, form_id)?
    };
    encode_form_settings_v7(kind, uuid_str, &base_form, custom, prev, elements)
}
