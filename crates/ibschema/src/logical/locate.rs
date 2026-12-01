#[derive(Clone, Copy)]
enum In {
    Root,
    Table,
    Field,
    Index,
    Splitter,
    Leaf,
}

pub fn node_path(at: &str) -> Option<Vec<usize>> {
    let at = at.split(' ').next()?;
    let mut path = Vec::new();
    let mut place = In::Root;
    for (i, segment) in at.split('.').enumerate() {
        let (key, idx) = segment_parts(segment)?;
        if i == 0 && key == "header" && idx.is_none() {
            continue;
        }
        let one = |n: usize| n.checked_add(1);
        place = match (place, key, idx) {
            (In::Root, "tables", None) => {
                path.push(1);
                In::Leaf
            }
            (In::Root, "tables", Some(n)) => {
                path.extend([1, one(n)?]);
                In::Table
            }
            (In::Table, "fields", None) => {
                path.push(4);
                In::Leaf
            }
            (In::Table, "fields", Some(n)) => {
                path.extend([4, one(n)?]);
                In::Field
            }
            (In::Table, "nested", None) => {
                path.push(5);
                In::Leaf
            }
            (In::Table, "nested", Some(n)) => {
                path.extend([5, one(n)?]);
                In::Table
            }
            (In::Table, "indexes", None) => {
                path.push(6);
                In::Leaf
            }
            (In::Table, "indexes", Some(n)) => {
                path.extend([6, one(n)?]);
                In::Index
            }
            (In::Table, "splitters", Some(n @ (0 | 1))) => {
                path.push(9 + n);
                In::Splitter
            }
            (In::Field, "types", None) => {
                path.push(2);
                In::Leaf
            }
            (In::Field, "types", Some(n)) => {
                path.extend([2, one(n)?]);
                In::Leaf
            }
            (In::Index, "fields", None) => {
                path.push(2);
                In::Leaf
            }
            (In::Index, "fields", Some(n)) => {
                path.extend([2, one(n)?]);
                In::Leaf
            }
            (In::Index, "list", None) => {
                path.push(6);
                In::Leaf
            }
            (In::Index, "list", Some(n)) => {
                path.extend([6, n]);
                In::Leaf
            }
            (In::Splitter, "groups", Some(n)) => {
                path.extend([1, n]);
                In::Leaf
            }
            _ => return None,
        };
    }
    Some(path)
}

fn segment_parts(segment: &str) -> Option<(&str, Option<usize>)> {
    let segment = match segment.find('(') {
        Some(at) if segment.ends_with(')') => segment.get(..at)?,
        Some(_) => return None,
        None => segment,
    };
    match segment.find('[') {
        Some(at) => {
            let key = segment.get(..at)?;
            let idx = segment.get(at + 1..)?.strip_suffix(']')?.parse().ok()?;
            Some((key, Some(idx)))
        }
        None => Some((segment, None)),
    }
}
