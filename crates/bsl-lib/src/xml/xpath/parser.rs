use super::lexer::Tok;
use super::{XPathError, XPathErrorKind};

const MAX_SCOPES: u32 = 103;
const MAX_TREE: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Ancestor,
    AncestorOrSelf,
    Attribute,
    Child,
    Descendant,
    DescendantOrSelf,
    Following,
    FollowingSibling,
    Namespace,
    Parent,
    Preceding,
    PrecedingSibling,
    SelfAxis,
}

impl Axis {
    fn by_name(n: &str) -> Option<Axis> {
        Some(match n {
            "ancestor" => Axis::Ancestor,
            "ancestor-or-self" => Axis::AncestorOrSelf,
            "attribute" => Axis::Attribute,
            "child" => Axis::Child,
            "descendant" => Axis::Descendant,
            "descendant-or-self" => Axis::DescendantOrSelf,
            "following" => Axis::Following,
            "following-sibling" => Axis::FollowingSibling,
            "namespace" => Axis::Namespace,
            "parent" => Axis::Parent,
            "preceding" => Axis::Preceding,
            "preceding-sibling" => Axis::PrecedingSibling,
            "self" => Axis::SelfAxis,
            _ => return None,
        })
    }

    pub fn reverse(self) -> bool {
        matches!(
            self,
            Axis::Ancestor | Axis::AncestorOrSelf | Axis::Preceding | Axis::PrecedingSibling
        )
    }
}

pub type Uri = Option<String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeTest {
    Any,
    AnyIn(Uri),
    Name(Uri, String),
    Node,
    Text,
    Comment,
    Pi(Option<String>),
}

#[derive(Debug)]
pub struct Step {
    pub axis: Axis,
    pub test: NodeTest,
    pub predicates: Vec<Expr>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Union,
}

pub enum Expr {
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    ToNumber(Box<Expr>),
    Literal(String),
    Number(f64),
    Var(Uri, String),
    Call(Uri, String, Vec<Expr>),
    Filter(Box<Expr>, Vec<Expr>),
    Path {
        absolute: bool,
        start: Option<Box<Expr>>,
        steps: Vec<Step>,
    },
}

impl Expr {
    fn take_children(&mut self, out: &mut Vec<Expr>) {
        let hole = || Expr::Number(0.0);
        match self {
            Expr::Binary(_, l, r) => {
                out.push(std::mem::replace(&mut **l, hole()));
                out.push(std::mem::replace(&mut **r, hole()));
            }
            Expr::Neg(x) | Expr::ToNumber(x) => out.push(std::mem::replace(&mut **x, hole())),
            Expr::Call(_, _, args) => out.append(args),
            Expr::Filter(p, preds) => {
                out.push(std::mem::replace(&mut **p, hole()));
                out.append(preds);
            }
            Expr::Path { start, steps, .. } => {
                if let Some(s) = start {
                    out.push(std::mem::replace(&mut **s, hole()));
                }
                for st in steps {
                    out.append(&mut st.predicates);
                }
            }
            Expr::Literal(_) | Expr::Number(_) | Expr::Var(..) => {}
        }
    }
}

impl Drop for Expr {
    fn drop(&mut self) {
        let mut stack = Vec::new();
        self.take_children(&mut stack);
        while let Some(mut e) = stack.pop() {
            if !matches!(e, Expr::Literal(_) | Expr::Number(_) | Expr::Var(..)) {
                e.take_children(&mut stack);
            }
        }
    }
}

impl std::fmt::Debug for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kind = match self {
            Expr::Binary(op, ..) => return write!(f, "Binary({op:?}, ..)"),
            Expr::Neg(_) => "Neg",
            Expr::ToNumber(_) => "ToNumber",
            Expr::Literal(_) => "Literal",
            Expr::Number(n) => return write!(f, "Number({n})"),
            Expr::Var(_, l) => return write!(f, "Var({l})"),
            Expr::Call(_, n, a) => return write!(f, "Call({n}, {} args)", a.len()),
            Expr::Filter(..) => "Filter",
            Expr::Path { steps, .. } => return write!(f, "Path({} steps)", steps.len()),
        };
        f.write_str(kind)
    }
}

pub trait Namespaces {
    fn uri(&self, prefix: &str) -> Option<String>;
}

struct P<'a> {
    toks: &'a [Tok],
    at: usize,
    depth: u32,
    ns: &'a dyn Namespaces,
}

fn invalid() -> XPathError {
    XPathError::invalid()
}

fn limit() -> XPathError {
    XPathError::Unsupported("глубина выражения XPath".into())
}

type D = (Expr, u32);

fn over(children: impl IntoIterator<Item = u32>) -> Result<u32, XPathError> {
    let d = children.into_iter().max().unwrap_or(0) + 1;
    if d > MAX_TREE { Err(limit()) } else { Ok(d) }
}

fn binop(t: &Tok) -> Option<(BinOp, u8)> {
    Some(match t {
        Tok::Or => (BinOp::Or, 1),
        Tok::And => (BinOp::And, 2),
        Tok::Eq => (BinOp::Eq, 3),
        Tok::Ne => (BinOp::Ne, 3),
        Tok::Lt => (BinOp::Lt, 4),
        Tok::Le => (BinOp::Le, 4),
        Tok::Gt => (BinOp::Gt, 4),
        Tok::Ge => (BinOp::Ge, 4),
        Tok::Plus => (BinOp::Add, 5),
        Tok::Minus => (BinOp::Sub, 5),
        Tok::Mul => (BinOp::Mul, 6),
        Tok::Div => (BinOp::Div, 6),
        Tok::Mod => (BinOp::Mod, 6),
        _ => return None,
    })
}

impl P<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, t: &Tok) -> Result<(), XPathError> {
        if self.eat(t) { Ok(()) } else { Err(invalid()) }
    }

    fn uri(&self, prefix: &str) -> Uri {
        if prefix.is_empty() {
            return Some(String::new());
        }
        if prefix == "xml" {
            return Some(super::tree::XML_NS.into());
        }
        self.ns.uri(prefix)
    }

    fn scope(&mut self) -> Result<D, XPathError> {
        if self.depth >= MAX_SCOPES {
            return Err(limit());
        }
        self.depth += 1;
        let e = self.expr(1)?;
        self.depth -= 1;
        Ok(e)
    }

    fn expr(&mut self, min: u8) -> Result<D, XPathError> {
        let (mut left, mut ld) = self.unary()?;
        while let Some((op, prec)) = self.peek().and_then(binop) {
            if prec < min {
                break;
            }
            self.at += 1;
            let (right, rd) = self.expr(prec + 1)?;
            ld = over([ld, rd])?;
            left = Expr::Binary(op, Box::new(left), Box::new(right));
        }
        Ok((left, ld))
    }

    fn unary(&mut self) -> Result<D, XPathError> {
        let mut minus = 0u64;
        while self.eat(&Tok::Minus) {
            minus += 1;
        }
        let (e, d) = self.union()?;
        Ok(match minus {
            0 => (e, d),
            m if m % 2 == 1 => (Expr::Neg(Box::new(e)), over([d])?),
            _ => (Expr::ToNumber(Box::new(e)), over([d])?),
        })
    }

    fn union(&mut self) -> Result<D, XPathError> {
        let (mut e, mut d) = self.path()?;
        while self.eat(&Tok::Pipe) {
            let (r, rd) = self.path()?;
            d = over([d, rd])?;
            e = Expr::Binary(BinOp::Union, Box::new(e), Box::new(r));
        }
        Ok((e, d))
    }

    fn starts_step(t: Option<&Tok>) -> bool {
        matches!(
            t,
            Some(Tok::Dot | Tok::DotDot | Tok::At | Tok::Name(..) | Tok::Axis(_))
        ) || matches!(t, Some(Tok::Call(p, n)) if p.is_empty() && is_node_type(n))
    }

    fn path(&mut self) -> Result<D, XPathError> {
        let (absolute, start, mut steps, mut d) = match self.peek() {
            Some(Tok::Slash) => {
                self.at += 1;
                if Self::starts_step(self.peek()) {
                    (true, None, Vec::new(), 0)
                } else {
                    return Ok((
                        Expr::Path {
                            absolute: true,
                            start: None,
                            steps: Vec::new(),
                        },
                        1,
                    ));
                }
            }
            Some(Tok::SlashSlash) => {
                self.at += 1;
                (true, None, vec![descendant_or_self()], 0)
            }
            t if Self::starts_step(t) => (false, None, Vec::new(), 0),
            _ => {
                let (primary, pd) = self.primary()?;
                let mut predicates = Vec::new();
                let mut d = pd;
                while self.at_predicate() {
                    let (p, qd) = self.predicate()?;
                    d = d.max(qd);
                    predicates.push(p);
                }
                let (filter, fd) = if predicates.is_empty() {
                    (primary, pd)
                } else {
                    (Expr::Filter(Box::new(primary), predicates), over([d])?)
                };
                let steps = match self.peek() {
                    Some(Tok::Slash) => {
                        self.at += 1;
                        Vec::new()
                    }
                    Some(Tok::SlashSlash) => {
                        self.at += 1;
                        vec![descendant_or_self()]
                    }
                    _ => return Ok((filter, fd)),
                };
                (false, Some(Box::new(filter)), steps, fd)
            }
        };
        loop {
            let (s, sd) = self.step()?;
            d = d.max(sd);
            steps.push(s);
            match self.peek() {
                Some(Tok::Slash) => self.at += 1,
                Some(Tok::SlashSlash) => {
                    self.at += 1;
                    steps.push(descendant_or_self());
                }
                _ => break,
            }
        }
        Ok((
            Expr::Path {
                absolute,
                start,
                steps,
            },
            over([d])?,
        ))
    }

    fn at_predicate(&self) -> bool {
        self.peek() == Some(&Tok::LBracket)
    }

    fn predicate(&mut self) -> Result<D, XPathError> {
        self.at += 1;
        let e = self.scope()?;
        if !self.eat(&Tok::RBracket) {
            return Err(XPathError::new(XPathErrorKind::InvalidPredicate));
        }
        Ok(e)
    }

    fn step(&mut self) -> Result<(Step, u32), XPathError> {
        if self.eat(&Tok::Dot) {
            return Ok((
                Step {
                    axis: Axis::SelfAxis,
                    test: NodeTest::Node,
                    predicates: Vec::new(),
                },
                0,
            ));
        }
        if self.eat(&Tok::DotDot) {
            return Ok((
                Step {
                    axis: Axis::Parent,
                    test: NodeTest::Node,
                    predicates: Vec::new(),
                },
                0,
            ));
        }
        let axis = match self.peek() {
            Some(Tok::At) => {
                self.at += 1;
                Axis::Attribute
            }
            Some(Tok::Axis(n)) => {
                let a = Axis::by_name(n).ok_or_else(invalid)?;
                self.at += 1;
                self.expect(&Tok::ColonColon)?;
                a
            }
            _ => Axis::Child,
        };
        let test = match self.peek().cloned() {
            Some(Tok::Name(p, l)) => {
                self.at += 1;
                match (p.is_empty(), l.as_str()) {
                    (true, "*") => NodeTest::Any,
                    (false, "*") => NodeTest::AnyIn(self.uri(&p)),
                    _ => NodeTest::Name(self.uri(&p), l),
                }
            }
            Some(Tok::Call(p, n)) if p.is_empty() && is_node_type(&n) => {
                self.at += 1;
                self.expect(&Tok::LParen)?;
                let t = match n.as_str() {
                    "node" => NodeTest::Node,
                    "text" => NodeTest::Text,
                    "comment" => NodeTest::Comment,
                    _ => match self.peek().cloned() {
                        Some(Tok::Literal(s)) => {
                            self.at += 1;
                            NodeTest::Pi(Some(s))
                        }
                        _ => NodeTest::Pi(None),
                    },
                };
                if !self.eat(&Tok::RParen) {
                    return Err(XPathError::new(XPathErrorKind::Unclosed));
                }
                t
            }
            _ => return Err(invalid()),
        };
        let mut predicates = Vec::new();
        let mut d = 0;
        while self.at_predicate() {
            let (p, pd) = self.predicate()?;
            d = d.max(pd);
            predicates.push(p);
        }
        Ok((
            Step {
                axis,
                test,
                predicates,
            },
            d,
        ))
    }

    fn primary(&mut self) -> Result<D, XPathError> {
        match self.peek().cloned() {
            Some(Tok::LParen) => {
                self.at += 1;
                let e = self.scope()?;
                self.expect(&Tok::RParen)?;
                Ok(e)
            }
            Some(Tok::Literal(s)) => {
                self.at += 1;
                Ok((Expr::Literal(s), 1))
            }
            Some(Tok::Number(n)) => {
                self.at += 1;
                Ok((Expr::Number(n), 1))
            }
            Some(Tok::Var(p, l)) => {
                self.at += 1;
                Ok((Expr::Var(self.uri(&p), l), 1))
            }
            Some(Tok::Call(p, n)) => {
                self.at += 1;
                let uri = self.uri(&p);
                self.expect(&Tok::LParen)?;
                let mut args = Vec::new();
                let mut d = 0;
                if !self.eat(&Tok::RParen) {
                    loop {
                        let (a, ad) = self.scope()?;
                        d = d.max(ad);
                        args.push(a);
                        if self.eat(&Tok::RParen) {
                            break;
                        }
                        self.expect(&Tok::Comma)?;
                    }
                }
                Ok((Expr::Call(uri, n, args), over([d])?))
            }
            _ => Err(invalid()),
        }
    }
}

fn is_node_type(n: &str) -> bool {
    matches!(n, "node" | "text" | "comment" | "processing-instruction")
}

fn descendant_or_self() -> Step {
    Step {
        axis: Axis::DescendantOrSelf,
        test: NodeTest::Node,
        predicates: Vec::new(),
    }
}

pub fn parse(text: &str, ns: &dyn Namespaces) -> Result<Expr, XPathError> {
    let toks = super::lexer::tokens(text)?;
    if toks.is_empty() {
        return Err(invalid());
    }
    let mut p = P {
        toks: &toks,
        at: 0,
        depth: 0,
        ns,
    };
    let (e, _) = p.scope()?;
    if p.at != toks.len() {
        return Err(invalid());
    }
    Ok(e)
}
