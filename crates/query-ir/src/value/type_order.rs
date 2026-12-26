use crate::QValue;
use crate::types::{Other, QType, RefAtom};

const UNNUMBERED: u32 = 1 << 31;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeNumbers {
    refs: Vec<(RefAtom, u32)>,
    points: Vec<(RefAtom, u32)>,
}

fn number(of: &[(RefAtom, u32)], atom: RefAtom) -> u32 {
    of.binary_search_by_key(&atom, |(a, _)| *a)
        .ok()
        .and_then(|i| of.get(i))
        .map_or(atom.0 | UNNUMBERED, |(_, n)| *n)
}

impl TypeNumbers {
    pub fn new(refs: Vec<(u32, RefAtom)>, points: Vec<(u32, RefAtom)>) -> Self {
        let by_atom = |v: Vec<(u32, RefAtom)>| {
            let mut v: Vec<_> = v.into_iter().map(|(n, a)| (a, n)).collect();
            v.sort_unstable();
            v
        };
        Self {
            refs: by_atom(refs),
            points: by_atom(points),
        }
    }

    pub fn rank_type(&self, ty: &QType) -> Option<QType> {
        let n = match (ty.refs.as_slice(), ty.others.as_slice()) {
            ([atom], []) => number(&self.refs, *atom),
            ([], [Other::RoutePoint(atom)]) => number(&self.points, *atom),
            _ => return None,
        };
        Some(QType::reference(RefAtom(n)))
    }

    pub fn rank(&self, v: &QValue) -> Option<QValue> {
        match v {
            QValue::Type(ty) => self.rank_type(ty).map(QValue::Type),
            _ => None,
        }
    }
}

pub fn type_key(ty: &QType) -> [u8; 5] {
    let (kind, body) = if let Some(atom) = ty.refs.first() {
        (7, atom.0)
    } else if let Some(other) = ty.others.first() {
        match other {
            Other::Uuid => (6, 0),
            Other::RoutePoint(atom) => (8, atom.0),
            Other::SysEnum(t) => (9, u32::from(t.0)),
            Other::Type => (10, 0),
            Other::TypeDescription => (11, 0),
            Other::Binary => (12, 0),
            Other::Storage => (13, 0),
            Other::QueryResult => (14, 0),
            Other::PointInTime => (15, 0),
            Other::Boundary => (16, 0),
            Other::ValueTable => (17, 0),
        }
    } else if ty.boolean {
        (2, 0)
    } else if ty.number.is_some() {
        (3, 0)
    } else if ty.date.is_some() {
        (4, 0)
    } else if ty.string.is_some() {
        (5, 0)
    } else if ty.null {
        (0, 0)
    } else {
        (1, 0)
    };
    let [a, b, c, d] = u32::to_be_bytes(body);
    [kind, a, b, c, d]
}
