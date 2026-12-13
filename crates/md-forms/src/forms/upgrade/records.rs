use brace::Node;

use super::{Cx, Refusal, at, int_at};

fn contains_atom(n: &Node, text: &str) -> bool {
    match n {
        Node::List(l) => l.iter().any(|x| contains_atom(x, text)),
        Node::Atom(a) => a == text,
        Node::Str(_) => false,
    }
}

fn is_zero_pair(n: &Node) -> bool {
    n.as_list()
        .is_some_and(|l| l.len() == 2 && l.iter().all(|x| x.text() == Some("0")))
}

pub(crate) fn attributes(
    section: &Node,
    sorted_groups: bool,
    cx: &mut Cx<'_>,
) -> Result<Node, Refusal> {
    const W: &str = "attributes";
    let dl = cx
        .tables
        .guids
        .get("DynamicList")
        .ok_or_else(|| Refusal::Table("DynamicList".into()))?
        .clone();
    let l = section.as_list().ok_or(Refusal::Record(W))?;
    let n = usize::try_from(int_at(l, 1, W)?).map_err(|_| Refusal::Record(W))?;
    let mut out = l.to_vec();
    for row in out.iter_mut().skip(2).take(n) {
        let a = row.as_list_mut().ok_or(Refusal::Record(W))?;
        let ty = at(a, 5, W)?.clone();
        if !contains_atom(&ty, &dl) {
            continue;
        }
        if at(a, 11, W)?.text() != Some("0") {
            *a.get_mut(11).ok_or(Refusal::Record(W))? = Node::atom("0");
            cx.stats.hit("attr: DL SavedData cleared");
        }
        let zero = || Node::list(vec![Node::atom("0"), Node::atom("0")]);
        if at(a, 9, W)?.is_list() && !is_zero_pair(at(a, 9, W)?) {
            *a.get_mut(9).ok_or(Refusal::Record(W))? = zero();
            cx.stats.hit("attr: DL Save cleared");
        }
        let exact = ty.as_list().is_some_and(|t| t.len() == 2);
        if exact && at(a, 8, W)?.is_list() && !is_zero_pair(at(a, 8, W)?) {
            *a.get_mut(8).ok_or(Refusal::Record(W))? = zero();
            cx.stats.hit("attr: DL UseAlways cleared");
        }
    }
    if sorted_groups {
        sort_additional_columns(&mut out, n, cx)?;
    }
    Ok(Node::list(out))
}

const VALUE_TABLE: &str = "acf6192e-81ca-46ef-93a6-5a6968b78663";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct GroupKey {
    attr: i64,
    sub: GroupSub,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum GroupSub {
    Column(i64),
    Section(String),
}

fn sort_additional_columns(out: &mut Vec<Node>, k: usize, cx: &mut Cx<'_>) -> Result<(), Refusal> {
    const W: &str = "additional columns";
    let at_n = k.checked_add(2).ok_or(Refusal::Record(W))?;
    let Some(n) = out.get(at_n).and_then(Node::as_i64) else {
        return Ok(());
    };
    let n = usize::try_from(n).map_err(|_| Refusal::Record(W))?;
    let groups = out
        .get(at_n + 1..at_n + 1 + n)
        .ok_or(Refusal::Record(W))?
        .to_vec();
    if groups.is_empty() {
        return Ok(());
    }
    let int = |x: Option<&Node>| -> Result<i64, Refusal> {
        x.and_then(Node::as_list)
            .filter(|l| l.len() == 1)
            .and_then(|l| l.first())
            .and_then(Node::as_i64)
            .ok_or(Refusal::Record(W))
    };
    let mut kept = Vec::with_capacity(groups.len());
    for g in groups.iter() {
        let path = g
            .as_list()
            .and_then(|l| l.get(1))
            .and_then(Node::as_list)
            .filter(|p| p.len() == 3 && p.first().and_then(Node::as_i64) == Some(2))
            .ok_or(Refusal::Record(W))?;
        let attr = int(path.get(1))?;
        let key = match path.get(2).and_then(Node::as_list) {
            Some(t) if t.len() == 2 && t.first().and_then(Node::text) == Some("0") => GroupKey {
                attr,
                sub: GroupSub::Section(
                    t.get(1)
                        .and_then(Node::text)
                        .ok_or(Refusal::Record(W))?
                        .to_string(),
                ),
            },
            _ => {
                let col = int(path.get(2))?;
                match column_is_value_table(out, k, attr, col)? {
                    Some(true) => {}
                    Some(false) => {
                        cx.stats
                            .hit("attr: additional columns of a non-table column dropped");
                        continue;
                    }
                    None => {
                        return Err(Refusal::Record(
                            "additional columns of a column of another table type",
                        ));
                    }
                }
                GroupKey {
                    attr,
                    sub: GroupSub::Column(col),
                }
            }
        };
        kept.push((key, g.clone()));
    }
    let mixed = kept.iter().any(|(a, _)| {
        kept.iter().any(|(b, _)| {
            a.attr == b.attr
                && matches!(
                    (&a.sub, &b.sub),
                    (GroupSub::Column(_), GroupSub::Section(_))
                )
        })
    });
    if mixed {
        return Err(Refusal::Record(
            "additional columns of a column and a section of one attribute",
        ));
    }
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    let sorted: Vec<Node> = kept.into_iter().map(|(_, g)| g).collect();
    if sorted != groups {
        cx.stats.hit("attr: additional columns sorted");
    }
    let count = Node::int(i64::try_from(sorted.len()).map_err(|_| Refusal::Record(W))?);
    out.splice(at_n..at_n + 1 + n, std::iter::once(count).chain(sorted));
    Ok(())
}

fn column_is_value_table(
    out: &[Node],
    k: usize,
    attr: i64,
    col: i64,
) -> Result<Option<bool>, Refusal> {
    const W: &str = "additional columns";
    let first_int = |n: Option<&Node>| {
        n.and_then(Node::as_list)
            .and_then(|l| l.first())
            .and_then(Node::as_i64)
    };
    let row = out
        .iter()
        .skip(2)
        .take(k)
        .filter_map(Node::as_list)
        .find(|r| first_int(r.get(1)) == Some(attr))
        .ok_or(Refusal::Record(W))?;
    let nc = usize::try_from(int_at(row, 13, W)?).map_err(|_| Refusal::Record(W))?;
    let column = row
        .iter()
        .skip(14)
        .take(nc)
        .filter_map(Node::as_list)
        .find(|c| c.get(1).and_then(Node::as_i64) == Some(col))
        .ok_or(Refusal::Record(W))?;
    let types = column
        .get(5)
        .and_then(Node::as_list)
        .ok_or(Refusal::Record(W))?;
    let refs: Vec<&str> = types
        .iter()
        .skip(1)
        .filter_map(Node::as_list)
        .filter(|t| t.first().and_then(Node::as_str) == Some("#"))
        .filter_map(|t| t.get(1).and_then(Node::text))
        .collect();
    let simple = types.len() == 2;
    Ok(match (simple, refs.as_slice()) {
        (true, [VALUE_TABLE]) => Some(true),
        (true, [t]) if *t == VALUE_LIST => Some(false),
        (true, []) => Some(false),
        _ => None,
    })
}

const VALUE_LIST: &str = "4772b3b4-f4a3-49c0-a1a5-8cb5961511a3";

pub(crate) fn commands(section: &Node, cx: &mut Cx<'_>) -> Result<Node, Refusal> {
    const W: &str = "commands";
    let l = section.as_list().ok_or(Refusal::Record(W))?;
    let n = usize::try_from(int_at(l, 1, W)?).map_err(|_| Refusal::Record(W))?;
    let mut out = l.to_vec();
    for row in out.iter_mut().skip(2).take(n) {
        let c = row.as_list().ok_or(Refusal::Record(W))?;
        let v = int_at(c, 0, W)?;
        if v >= 11 {
            continue;
        }
        if v < 5 {
            return Err(Refusal::Record(W));
        }
        let get = |p: usize| -> Result<Node, Refusal> { Ok(at(c, p, W)?.clone()) };
        let mut nc = vec![Node::atom("11")];
        for p in 1..11 {
            nc.push(get(p)?);
        }
        *nc.get_mut(7).ok_or(Refusal::Record(W))? =
            cx.upgrade_value("Picture", &get(7)?, "Command")?;
        let mut p = 11;
        if v > 5 {
            nc.push(get(p)?);
            p += 1;
        } else {
            nc.push(Node::atom("0"));
        }
        nc.push(get(p)?);
        p += 1;
        let (mut cr, mut x) = (Node::atom("2"), Node::atom("0"));
        if v > 6 {
            cr = get(p)?;
            x = get(p + 1)?;
            p += 2;
        }
        let mut acts = vec![Node::atom("1"), Node::atom("0"), Node::atom("0")];
        if v > 7 {
            let trailing = usize::try_from(v - 8).map_err(|_| Refusal::Record(W))?;
            let end = c
                .len()
                .checked_sub(trailing)
                .filter(|e| *e >= p)
                .ok_or(Refusal::Record(W))?;
            acts = c.get(p..end).ok_or(Refusal::Record(W))?.to_vec();
            p = end;
        }
        if v > 8 {
            cr = get(p)?;
            p += 1;
        }
        nc.push(if cr.text() == Some("2") {
            Node::atom("1")
        } else {
            cr.clone()
        });
        nc.push(x);
        nc.extend(acts);
        nc.push(cr);
        nc.push(if v > 9 { get(p)? } else { Node::atom("0") });
        nc.push(Node::atom("0"));
        *row = Node::list(nc);
        cx.stats.hit_owned(format!("command v{v}->v11"));
    }
    Ok(Node::list(out))
}
