use bsl_prim::fold_name;
use query_builder::model::{Listed, Schema, Track};
use query_builder::ops::{Op, QueryRef};
use query_builder::view;

type Map = Vec<Option<usize>>;

pub(crate) enum Change {
    Batch(Map),
    Operators(QueryRef, Map),
    Columns(QueryRef, Map),
    Order(QueryRef, Map),
    Field {
        q: QueryRef,
        op: usize,
        column: usize,
        displaced: bool,
    },
    Traded {
        q: QueryRef,
        op: usize,
        columns: (usize, usize),
    },
}

fn removed(n: usize, i: usize) -> Map {
    (0..n)
        .map(|k| match k.cmp(&i) {
            std::cmp::Ordering::Less => Some(k),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(k - 1),
        })
        .collect()
}

fn moved(n: usize, from: usize, to: usize) -> Map {
    (0..n)
        .map(|k| {
            Some(if k == from {
                to
            } else if from < k && k <= to {
                k - 1
            } else if to <= k && k < from {
                k + 1
            } else {
                k
            })
        })
        .collect()
}

fn turned(was: usize, now: &[Option<usize>]) -> Map {
    let mut to = vec![None; was];
    for (n, o) in now.iter().enumerate() {
        if let Some(slot) = o.and_then(|o| to.get_mut(o)) {
            *slot = Some(n);
        }
    }
    to
}

pub(crate) fn changes(m: &Schema, op: &Op) -> Vec<Change> {
    match op {
        Op::RemoveStmt { stmt } => vec![Change::Batch(removed(m.batch.len(), *stmt))],
        Op::MoveStmt { stmt, to } => vec![Change::Batch(moved(m.batch.len(), *stmt, *to))],
        Op::MoveOperator { q, op, to } => of_query(m, q, |sq| {
            vec![Change::Operators(
                q.clone(),
                moved(sq.operators.len(), *op, *to),
            )]
        }),
        Op::RemoveOperator { q, op } => of_query(m, q, |sq| {
            vec![Change::Operators(
                q.clone(),
                removed(sq.operators.len(), *op),
            )]
        }),
        Op::KeepLastOperator { q } => of_query(m, q, |sq| {
            let last = sq.operators.len().saturating_sub(1);
            let to = (0..=last).map(|i| (i == last).then_some(0)).collect();
            vec![Change::Operators(q.clone(), to)]
        }),
        Op::ClearFields { q, op } => of_query(m, q, |sq| {
            (0..sq.names.len())
                .map(|column| gone(q, *op, column, false))
                .collect()
        }),
        Op::RemoveListed { q, op, index } => of_query(m, q, |sq| {
            let listed = sq.operators.get(*op).map(|o| o.listed());
            match listed.and_then(|l| l.into_iter().nth(*index)) {
                Some(Listed::Column(column)) => vec![gone(q, *op, column, false)],
                _ => Vec::new(),
            }
        }),
        Op::AddField {
            q,
            op,
            column: Some(column),
            ..
        } => of_query(m, q, |sq| {
            let o = sq.operators.get(*op).filter(|o| o.sets(*column));
            o.map(|o| gone(q, *op, *column, !o.loose.contains(column)))
                .into_iter()
                .collect()
        }),
        Op::SetCell {
            q,
            op,
            column,
            from,
            ..
        } => of_query(m, q, |sq| {
            let set = sq.operators.get(*op).is_some_and(|o| o.sets(*column));
            let other = from.or(set.then_some(sq.names.len()));
            other
                .map(|other| Change::Traded {
                    q: q.clone(),
                    op: *op,
                    columns: (*column, other),
                })
                .into_iter()
                .collect()
        }),
        _ => Vec::new(),
    }
}

pub(crate) fn tracked(q: &QueryRef, op: Option<usize>, t: &Track) -> Vec<Change> {
    let mut out: Vec<Change> = op
        .iter()
        .flat_map(|op| t.cleared.iter().map(|c| gone(q, *op, *c, false)))
        .collect();
    let same = |was: usize, now: &[Option<usize>]| {
        now.iter().take(was).enumerate().all(|(n, o)| *o == Some(n)) && now.len() >= was
    };
    if !same(t.was.0, &t.columns) {
        out.push(Change::Columns(q.clone(), turned(t.was.0, &t.columns)));
    }
    if !same(t.was.1, &t.order) {
        out.push(Change::Order(q.clone(), turned(t.was.1, &t.order)));
    }
    out
}

fn gone(q: &QueryRef, op: usize, column: usize, displaced: bool) -> Change {
    Change::Field {
        q: q.clone(),
        op,
        column,
        displaced,
    }
}

fn of_query(
    m: &Schema,
    q: &QueryRef,
    f: impl FnOnce(&query_builder::SelectQuery) -> Vec<Change> + Send,
) -> Vec<Change> {
    query_syntax::with_deep_stack(m.max_depth, || {
        view::select_query(m, q).map(f).unwrap_or_default()
    })
}

fn renumber(i: &mut usize, to: &Map) -> bool {
    match to.get(*i) {
        Some(Some(n)) => {
            *i = *n;
            true
        }
        None => true,
        Some(None) => false,
    }
}

pub(crate) fn same_query(a: &QueryRef, b: &QueryRef) -> bool {
    a.stmt == b.stmt && a.nested.len() == b.nested.len() && within(a, b)
}

fn within(q: &QueryRef, inner: &QueryRef) -> bool {
    q.stmt == inner.stmt
        && q.nested.len() <= inner.nested.len()
        && q.nested
            .iter()
            .zip(&inner.nested)
            .all(|((i, a), (j, b))| i == j && fold_name(a) == fold_name(b))
}

impl Change {
    pub(crate) fn query(&self, q: &mut QueryRef) -> bool {
        match self {
            Change::Batch(to) => renumber(&mut q.stmt, to),
            Change::Operators(of, to) if within(of, q) => q
                .nested
                .get_mut(of.nested.len())
                .is_none_or(|(op, _)| renumber(op, to)),
            _ => true,
        }
    }

    pub(crate) fn operator(&self, q: &mut QueryRef, op: &mut usize) -> bool {
        match self {
            Change::Operators(of, to) if same_query(of, q) => renumber(op, to),
            _ => self.query(q),
        }
    }

    pub(crate) fn column(&self, q: &mut QueryRef, column: &mut usize) -> bool {
        match self {
            Change::Columns(of, to) if same_query(of, q) => renumber(column, to),
            _ => self.query(q),
        }
    }

    pub(crate) fn field(&self, at: &QueryRef, oi: usize, column: &mut usize) {
        if let Change::Traded { q, op, columns } = self
            && same_query(q, at)
            && *op == oi
        {
            if *column == columns.0 {
                *column = columns.1;
            } else if *column == columns.1 {
                *column = columns.0;
            }
        }
    }

    pub(crate) fn order(&self, q: &mut QueryRef, index: &mut usize) -> bool {
        match self {
            Change::Order(of, to) if same_query(of, q) => renumber(index, to),
            _ => self.query(q),
        }
    }
}
