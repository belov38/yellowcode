use super::parser::{Axis, BinOp, Expr, NodeTest, Step, Uri};
use super::tree::{Document, Kind, NodeRef};
use super::{
    Context, EvalError, Extensions, Meter, Value, Variables, XPathError, XPathErrorKind, boolean_of,
};

pub(super) type R<T, E> = Result<T, EvalError<E>>;

pub(super) struct Eval<'a, M: Meter> {
    pub doc: &'a Document,
    pub vars: &'a dyn Variables,
    pub ext: &'a dyn Extensions,
    pub meter: &'a mut M,
}

const CORE: [&str; 28] = [
    "last",
    "position",
    "count",
    "id",
    "local-name",
    "namespace-uri",
    "name",
    "string",
    "concat",
    "starts-with",
    "contains",
    "substring-before",
    "substring-after",
    "substring",
    "string-length",
    "normalize-space",
    "translate",
    "boolean",
    "not",
    "true",
    "false",
    "lang",
    "number",
    "sum",
    "floor",
    "ceiling",
    "round",
    "escape-uri",
];

fn error<E>(kind: XPathErrorKind) -> EvalError<E> {
    EvalError::XPath(XPathError::new(kind))
}

fn invalid_type<E>() -> EvalError<E> {
    error(XPathErrorKind::InvalidType)
}

fn set_bytes(n: usize) -> u64 {
    (n as u64).saturating_mul(std::mem::size_of::<NodeRef>() as u64)
}

fn resolved<E>(uri: &Uri) -> R<&str, E> {
    uri.as_deref()
        .ok_or_else(|| error(XPathErrorKind::UndefinedPrefix))
}

impl<M: Meter> Eval<'_, M> {
    pub(super) fn charge(&mut self, units: u64) -> R<(), M::Error> {
        self.meter.charge(units).map_err(EvalError::Meter)
    }

    pub(super) fn reserve(&mut self, bytes: u64) -> R<(), M::Error> {
        self.meter.reserve(bytes).map_err(EvalError::Meter)
    }

    pub(super) fn charge_text(&mut self, len: usize) -> R<(), M::Error> {
        self.reserve(len as u64)?;
        self.charge(1 + len as u64 / 64)
    }

    pub(super) fn node_string(&mut self, n: NodeRef) -> R<String, M::Error> {
        let s = self
            .doc
            .string_value_metered(n, self.meter)
            .map_err(EvalError::Meter)?;
        self.charge(1 + s.len() as u64 / 64)?;
        Ok(s)
    }

    pub(super) fn string(&mut self, v: &Value) -> R<String, M::Error> {
        match v {
            Value::NodeSet(ns) => match ns.first() {
                Some(n) => self.node_string(*n),
                None => Ok(String::new()),
            },
            Value::String(s) => {
                self.charge_text(s.len())?;
                Ok(s.clone())
            }
            other => Ok(super::string_of(self.doc, other)),
        }
    }

    pub(super) fn number(&mut self, v: &Value) -> R<f64, M::Error> {
        Ok(match v {
            Value::Number(n) => *n,
            Value::Boolean(b) => f64::from(u8::from(*b)),
            Value::String(s) => super::number::parse_number(s),
            Value::NodeSet(_) => super::number::parse_number(&self.string(v)?),
        })
    }

    fn no_fragment(&self, nodes: &[NodeRef]) -> R<(), M::Error> {
        if nodes.iter().any(|n| self.doc.is_fragment(*n)) {
            return Err(invalid_type());
        }
        Ok(())
    }

    fn adopt(&mut self, v: Value) -> R<Value, M::Error> {
        match &v {
            Value::NodeSet(ns) => {
                if ns.iter().any(|n| !self.doc.owns(*n)) {
                    return Err(EvalError::XPath(XPathError::Unsupported(
                        "узел другого документа".into(),
                    )));
                }
                self.reserve(set_bytes(ns.len()))?;
                self.charge(ns.len() as u64 + 1)?;
            }
            Value::String(s) => self.charge_text(s.len())?,
            _ => {}
        }
        Ok(v)
    }

    pub(super) fn expr(&mut self, e: &Expr, ctx: Context) -> R<Value, M::Error> {
        self.charge(1)?;
        Ok(match e {
            Expr::Literal(s) => {
                self.charge_text(s.len())?;
                Value::String(s.clone())
            }
            Expr::Number(n) => Value::Number(*n),
            Expr::Var(uri, local) => {
                let ns = resolved(uri)?;
                let v = self
                    .vars
                    .get(ns, local)
                    .ok_or_else(|| error(XPathErrorKind::UndefinedVariable))?;
                self.adopt(v)?
            }
            Expr::Neg(x) => {
                let v = self.expr(x, ctx)?;
                Value::Number(-self.number(&v)?)
            }
            Expr::ToNumber(x) => {
                let v = self.expr(x, ctx)?;
                Value::Number(self.number(&v)?)
            }
            Expr::Binary(..) => self.chain(e, ctx)?,
            Expr::Call(uri, name, args) => self.call(uri, name, args, ctx)?,
            Expr::Filter(primary, preds) => {
                let Value::NodeSet(nodes) = self.expr(primary, ctx)? else {
                    return Err(invalid_type());
                };
                self.no_fragment(&nodes)?;
                Value::NodeSet(self.predicates(nodes, preds, false)?)
            }
            Expr::Path {
                absolute,
                start,
                steps,
            } => {
                let mut nodes = if *absolute {
                    if self.doc.has_trees() {
                        vec![self.doc.root_node(ctx.node)]
                    } else {
                        vec![self.doc.root()]
                    }
                } else if let Some(s) = start {
                    match self.expr(s, ctx)? {
                        Value::NodeSet(n) => {
                            self.no_fragment(&n)?;
                            n
                        }
                        _ => return Err(invalid_type()),
                    }
                } else {
                    vec![ctx.node]
                };
                for step in steps {
                    nodes = self.step(&nodes, step)?;
                }
                Value::NodeSet(nodes)
            }
        })
    }

    fn chain(&mut self, e: &Expr, ctx: Context) -> R<Value, M::Error> {
        let mut spine: Vec<(BinOp, &Expr)> = Vec::new();
        let mut cur = e;
        while let Expr::Binary(op, l, r) = cur {
            spine.push((*op, r));
            cur = l;
        }
        let mut acc = self.expr(cur, ctx)?;
        while let Some((op, r)) = spine.pop() {
            self.charge(1)?;
            acc = self.binary(op, acc, r, ctx)?;
        }
        Ok(acc)
    }

    fn binary(&mut self, op: BinOp, a: Value, r: &Expr, ctx: Context) -> R<Value, M::Error> {
        match op {
            BinOp::Or => {
                if boolean_of(&a) {
                    return Ok(Value::Boolean(true));
                }
                let b = self.expr(r, ctx)?;
                Ok(Value::Boolean(boolean_of(&b)))
            }
            BinOp::And => {
                if !boolean_of(&a) {
                    return Ok(Value::Boolean(false));
                }
                let b = self.expr(r, ctx)?;
                Ok(Value::Boolean(boolean_of(&b)))
            }
            BinOp::Union => {
                let (Value::NodeSet(a), Value::NodeSet(b)) = (a, self.expr(r, ctx)?) else {
                    return Err(invalid_type());
                };
                self.no_fragment(&a)?;
                self.no_fragment(&b)?;
                Ok(Value::NodeSet(self.merge(a, b)?))
            }
            BinOp::Eq | BinOp::Ne => {
                let b = self.expr(r, ctx)?;
                Ok(Value::Boolean(self.equal(&a, &b, op == BinOp::Ne)?))
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let b = self.expr(r, ctx)?;
                Ok(Value::Boolean(self.relational(op, &a, &b)?))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                let a = self.number(&a)?;
                let b = self.expr(r, ctx)?;
                let b = self.number(&b)?;
                Ok(Value::Number(match op {
                    BinOp::Add => a + b,
                    BinOp::Sub => a - b,
                    BinOp::Mul => a * b,
                    BinOp::Div => a / b,
                    _ => a % b,
                }))
            }
        }
    }

    fn strings(&mut self, nodes: &[NodeRef]) -> R<Vec<String>, M::Error> {
        self.reserve((nodes.len() as u64).saturating_mul(24))?;
        let mut out = Vec::with_capacity(nodes.len());
        for n in nodes {
            out.push(self.node_string(*n)?);
        }
        Ok(out)
    }

    fn equal(&mut self, a: &Value, b: &Value, ne: bool) -> R<bool, M::Error> {
        let cmp_num = |x: f64, y: f64| if ne { x != y } else { x == y };
        let cmp_str = |x: &str, y: &str| if ne { x != y } else { x == y };
        Ok(match (a, b) {
            (Value::NodeSet(x), Value::NodeSet(y)) => {
                let xs = self.strings(x)?;
                let ys = self.strings(y)?;
                self.charge((xs.len() as u64).saturating_mul(ys.len() as u64))?;
                xs.iter().any(|s| ys.iter().any(|t| cmp_str(s, t)))
            }
            (Value::NodeSet(x), other) | (other, Value::NodeSet(x)) => match other {
                Value::Boolean(v) => {
                    let s = !x.is_empty();
                    if ne { s != *v } else { s == *v }
                }
                Value::Number(v) => {
                    let xs = self.strings(x)?;
                    xs.iter()
                        .any(|s| cmp_num(super::number::parse_number(s), *v))
                }
                Value::String(v) => {
                    let xs = self.strings(x)?;
                    xs.iter().any(|s| cmp_str(s, v))
                }
                Value::NodeSet(_) => false,
            },
            (Value::Boolean(_), _) | (_, Value::Boolean(_)) => {
                let (x, y) = (boolean_of(a), boolean_of(b));
                if ne { x != y } else { x == y }
            }
            (Value::Number(_), _) | (_, Value::Number(_)) => {
                let x = self.number(a)?;
                let y = self.number(b)?;
                cmp_num(x, y)
            }
            (Value::String(x), Value::String(y)) => cmp_str(x, y),
        })
    }

    fn relational(&mut self, op: BinOp, a: &Value, b: &Value) -> R<bool, M::Error> {
        let cmp = |x: f64, y: f64| match op {
            BinOp::Lt => x < y,
            BinOp::Le => x <= y,
            BinOp::Gt => x > y,
            _ => x >= y,
        };
        let bit = |b: bool| f64::from(u8::from(b));
        Ok(match (a, b) {
            (Value::NodeSet(x), Value::Boolean(v)) => cmp(bit(!x.is_empty()), bit(*v)),
            (Value::Boolean(v), Value::NodeSet(y)) => cmp(bit(*v), bit(!y.is_empty())),
            _ => {
                let xs = self.numbers(a)?;
                let ys = self.numbers(b)?;
                self.charge((xs.len() as u64).saturating_mul(ys.len() as u64))?;
                xs.iter().any(|x| ys.iter().any(|y| cmp(*x, *y)))
            }
        })
    }

    fn numbers(&mut self, v: &Value) -> R<Vec<f64>, M::Error> {
        match v {
            Value::NodeSet(n) => Ok(self
                .strings(n)?
                .iter()
                .map(|s| super::number::parse_number(s))
                .collect()),
            other => Ok(vec![self.number(other)?]),
        }
    }

    fn merge(&mut self, mut a: Vec<NodeRef>, b: Vec<NodeRef>) -> R<Vec<NodeRef>, M::Error> {
        self.reserve(set_bytes(a.len() + b.len()))?;
        self.charge((a.len() + b.len()) as u64)?;
        a.extend(b);
        if self.doc.has_trees() && self.roots_differ(&a)? {
            return self.in_operand_order(a);
        }
        a.sort_unstable();
        a.dedup();
        Ok(a)
    }

    fn roots_differ(&mut self, nodes: &[NodeRef]) -> R<bool, M::Error> {
        self.charge(nodes.len() as u64)?;
        let Some(first) = nodes.first() else {
            return Ok(false);
        };
        let r = self.doc.root_of(*first);
        Ok(nodes.iter().any(|n| self.doc.root_of(*n) != r))
    }

    fn in_operand_order(&mut self, nodes: Vec<NodeRef>) -> R<Vec<NodeRef>, M::Error> {
        self.charge(nodes.len() as u64)?;
        self.reserve(set_bytes(nodes.len()))?;
        let mut seen = std::collections::HashSet::with_capacity(nodes.len());
        let out: Vec<NodeRef> = nodes.into_iter().filter(|n| seen.insert(*n)).collect();
        let disordered = out
            .windows(2)
            .any(|w| self.doc.root_of(w[0]) == self.doc.root_of(w[1]) && w[0] > w[1]);
        if disordered {
            return Err(EvalError::XPath(XPathError::Unsupported(
                "объединение узлов разных деревьев не в порядке операндов".into(),
            )));
        }
        Ok(out)
    }

    fn axis(&mut self, n: NodeRef, axis: Axis) -> R<Vec<NodeRef>, M::Error> {
        let doc = self.doc;
        let mut out = Vec::new();
        match axis {
            Axis::Child => out.extend(doc.children(n)),
            Axis::Attribute => {
                if doc.kind(n) == Kind::Element {
                    out.extend(doc.attributes(n));
                }
            }
            Axis::Namespace => {
                if doc.kind(n) == Kind::Element {
                    self.charge(doc.namespace_count(n) as u64)?;
                    out.extend(doc.namespace_nodes(n));
                }
            }
            Axis::SelfAxis => out.push(n),
            Axis::Parent => out.extend(doc.parent(n)),
            Axis::Ancestor | Axis::AncestorOrSelf => {
                if axis == Axis::AncestorOrSelf {
                    out.push(n);
                }
                let mut cur = doc.parent(n);
                while let Some(p) = cur {
                    self.charge(1)?;
                    out.push(p);
                    cur = doc.parent(p);
                }
            }
            Axis::Descendant | Axis::DescendantOrSelf => {
                if axis == Axis::DescendantOrSelf {
                    out.push(n);
                }
                if !matches!(doc.kind(n), Kind::Attribute | Kind::Namespace) {
                    let i = Document::arena_index(n);
                    let end = doc.subtree_end(i);
                    self.charge(u64::from(end - i))?;
                    for j in i + 1..end {
                        if doc.arena_kind(j) != Kind::Attribute {
                            out.push(doc.arena(j));
                        }
                    }
                }
            }
            Axis::FollowingSibling | Axis::PrecedingSibling => {
                if matches!(doc.kind(n), Kind::Attribute | Kind::Namespace) {
                    return Ok(out);
                }
                if let Some(p) = doc.parent(n) {
                    let sibs: Vec<NodeRef> = doc.children(p).collect();
                    self.charge(sibs.len() as u64)?;
                    let i = sibs.iter().position(|s| *s == n).unwrap_or(0);
                    if axis == Axis::FollowingSibling {
                        out.extend(&sibs[i + 1..]);
                    } else {
                        out.extend(sibs[..i].iter().rev());
                    }
                }
            }
            Axis::Following | Axis::Preceding if doc.has_trees() && doc.root_of(n) != 0 => {
                return Err(EvalError::XPath(XPathError::Unsupported(
                    "ось following/preceding от узла дерева".into(),
                )));
            }
            Axis::Following => {
                let base = self.owner_index(n);
                let start = doc.subtree_end(base);
                let len = doc.root_range(n).1;
                self.charge(u64::from(len.saturating_sub(start)))?;
                for i in start..len {
                    if doc.arena_kind(i) != Kind::Attribute {
                        out.push(doc.arena(i));
                    }
                }
            }
            Axis::Preceding => {
                let base = self.owner_index(n);
                let first = doc.root_range(n).0 + 1;
                self.charge(u64::from(base.saturating_sub(first - 1)))?;
                for i in (first..base).rev() {
                    if doc.arena_kind(i) != Kind::Attribute && !doc.is_ancestor(i, base) {
                        out.push(doc.arena(i));
                    }
                }
            }
        }
        self.reserve(set_bytes(out.len()))?;
        Ok(out)
    }

    fn owner_index(&self, n: NodeRef) -> u32 {
        match self.doc.kind(n) {
            Kind::Attribute | Kind::Namespace => {
                self.doc.parent(n).map_or(0, Document::arena_index)
            }
            _ => Document::arena_index(n),
        }
    }

    fn test(&self, n: NodeRef, axis: Axis, t: &NodeTest) -> bool {
        let doc = self.doc;
        let kind = doc.kind(n);
        let principal = match axis {
            Axis::Attribute => Kind::Attribute,
            Axis::Namespace => Kind::Namespace,
            _ => Kind::Element,
        };
        match t {
            NodeTest::Node => true,
            NodeTest::Text => kind == Kind::Text,
            NodeTest::Comment => kind == Kind::Comment,
            NodeTest::Pi(target) => {
                kind == Kind::Pi && target.as_ref().is_none_or(|t| doc.local_name(n) == *t)
            }
            NodeTest::Any => kind == principal,
            NodeTest::AnyIn(uri) => {
                kind == principal
                    && (kind == Kind::Namespace || Some(doc.namespace_uri(n)) == uri.as_deref())
            }
            NodeTest::Name(uri, local) => {
                kind == principal
                    && doc.local_name(n) == *local
                    && (kind == Kind::Namespace || Some(doc.namespace_uri(n)) == uri.as_deref())
            }
        }
    }

    fn step(&mut self, nodes: &[NodeRef], step: &Step) -> R<Vec<NodeRef>, M::Error> {
        if let NodeTest::AnyIn(uri) | NodeTest::Name(uri, _) = &step.test {
            resolved(uri)?;
        }
        if self.doc.has_trees() && self.roots_differ(nodes)? {
            return Err(EvalError::XPath(XPathError::Unsupported(
                "шаг пути от узлов разных деревьев".into(),
            )));
        }
        let mut out: Vec<NodeRef> = Vec::new();
        for &n in nodes {
            let candidates = self.axis(n, step.axis)?;
            let hits: Vec<NodeRef> = candidates
                .into_iter()
                .filter(|c| self.test(*c, step.axis, &step.test))
                .collect();
            let hits = self.predicates(hits, &step.predicates, step.axis.reverse())?;
            self.reserve(set_bytes(hits.len()))?;
            out.extend(hits);
        }
        self.charge(out.len() as u64)?;
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    fn predicates(
        &mut self,
        mut nodes: Vec<NodeRef>,
        preds: &[Expr],
        reverse: bool,
    ) -> R<Vec<NodeRef>, M::Error> {
        for p in preds {
            let size = nodes.len();
            let mut kept = Vec::with_capacity(size);
            for (i, n) in nodes.iter().enumerate() {
                let ctx = Context {
                    node: *n,
                    position: i + 1,
                    size,
                };
                let v = self.expr(p, ctx)?;
                let keep = match v {
                    Value::Number(x) => x == (i + 1) as f64,
                    other => boolean_of(&other),
                };
                if keep {
                    kept.push(*n);
                }
            }
            nodes = kept;
        }
        if reverse {
            nodes.sort_unstable();
        }
        Ok(nodes)
    }

    fn call(&mut self, uri: &Uri, name: &str, args: &[Expr], ctx: Context) -> R<Value, M::Error> {
        let mut values = Vec::with_capacity(args.len());
        for a in args {
            values.push(self.expr(a, ctx)?);
        }
        let ns = resolved(uri)?;
        if ns.is_empty() && CORE.contains(&name) {
            return super::functions::core(self, name, values, ctx);
        }
        match self.ext.call(self.doc, ns, name, values) {
            Some(r) => {
                let v = r?;
                self.adopt(v)
            }
            None => Err(error(XPathErrorKind::UnknownFunction)),
        }
    }
}
