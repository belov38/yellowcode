use crate::xml::xpath::{Document, Kind, NodeRef};

pub(super) type Resolve<'a> = &'a dyn Fn(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Test {
    Any,
    AnyIn(String),
    Name(String, String),
    Node,
    Text,
    Comment,
    Pi(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Step {
    pub attribute: bool,
    pub test: Test,
    pub any_ancestor: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Path {
    pub absolute: bool,
    pub steps: Vec<Step>,
    pub priority: f64,
}

#[derive(Debug, PartialEq)]
pub(super) enum PatternError {
    Invalid,
    Prefix(String),
    Unsupported(String),
}

fn is_name_char(c: char, first: bool) -> bool {
    c != ':'
        && if first {
            crate::xml::is_name_start(c)
        } else {
            crate::xml::is_name_char(c)
        }
}

struct P<'a> {
    s: &'a [char],
    i: usize,
    resolve: Resolve<'a>,
}

impl P<'_> {
    fn blanks(&mut self) {
        while self
            .s
            .get(self.i)
            .is_some_and(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
        {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn eat(&mut self, t: &str) -> bool {
        let t: Vec<char> = t.chars().collect();
        if self.s.get(self.i..self.i + t.len()) == Some(&t[..]) {
            self.i += t.len();
            true
        } else {
            false
        }
    }

    fn ncname(&mut self) -> Option<String> {
        let start = self.i;
        while self
            .peek()
            .is_some_and(|c| is_name_char(c, self.i == start))
        {
            self.i += 1;
        }
        (self.i > start).then(|| self.s[start..self.i].iter().collect())
    }

    fn uri(&self, prefix: &str) -> Result<String, PatternError> {
        (self.resolve)(prefix).ok_or_else(|| PatternError::Prefix(prefix.to_string()))
    }

    fn step(&mut self, any_ancestor: bool) -> Result<Step, PatternError> {
        self.blanks();
        let mut attribute = false;
        if self.eat("@") || self.eat("attribute::") {
            attribute = true;
        } else {
            let _ = self.eat("child::");
        }
        self.blanks();
        let test = if self.eat("*") {
            Test::Any
        } else {
            let Some(first) = self.ncname() else {
                return Err(PatternError::Invalid);
            };
            if self.peek() == Some(':') && self.s.get(self.i + 1) == Some(&'*') {
                self.i += 2;
                Test::AnyIn(self.uri(&first)?)
            } else if self.peek() == Some(':')
                && self
                    .s
                    .get(self.i + 1)
                    .is_some_and(|c| is_name_char(*c, true))
            {
                self.i += 1;
                let local = self.ncname().ok_or(PatternError::Invalid)?;
                Test::Name(self.uri(&first)?, local)
            } else {
                self.blanks();
                if self.peek() == Some('(') {
                    self.i += 1;
                    self.blanks();
                    let t = match first.as_str() {
                        "node" => Test::Node,
                        "text" => Test::Text,
                        "comment" => Test::Comment,
                        "processing-instruction" => {
                            let target = if matches!(self.peek(), Some('\'' | '"')) {
                                let q = self.peek();
                                self.i += 1;
                                let start = self.i;
                                while self.peek().is_some() && self.peek() != q {
                                    self.i += 1;
                                }
                                let t: String = self.s[start..self.i].iter().collect();
                                self.i += 1;
                                Some(t)
                            } else {
                                None
                            };
                            Test::Pi(target)
                        }
                        "id" | "key" => {
                            return Err(PatternError::Unsupported(format!("образец {first}()")));
                        }
                        _ => return Err(PatternError::Invalid),
                    };
                    self.blanks();
                    if !self.eat(")") {
                        return Err(PatternError::Invalid);
                    }
                    t
                } else {
                    Test::Name(String::new(), first)
                }
            }
        };
        self.blanks();
        if self.peek() == Some('[') {
            return Err(PatternError::Unsupported("предикат в образце".into()));
        }
        Ok(Step {
            attribute,
            test,
            any_ancestor,
        })
    }

    fn path(&mut self) -> Result<Path, PatternError> {
        self.blanks();
        let mut absolute = false;
        let mut sep_any = false;
        if self.eat("//") {
            absolute = true;
            sep_any = true;
        } else if self.eat("/") {
            absolute = true;
            self.blanks();
            if self.peek().is_none() || self.peek() == Some('|') {
                return Ok(Path {
                    absolute: true,
                    steps: Vec::new(),
                    priority: 0.5,
                });
            }
        }
        let mut steps = Vec::new();
        loop {
            steps.push(self.step(sep_any)?);
            self.blanks();
            if self.eat("//") {
                sep_any = true;
            } else if self.eat("/") {
                sep_any = false;
            } else {
                break;
            }
        }
        let priority = match (absolute, steps.as_slice()) {
            (false, [one]) => match &one.test {
                Test::Name(..) | Test::Pi(Some(_)) => 0.0,
                Test::AnyIn(_) => -0.25,
                _ => -0.5,
            },
            _ => 0.5,
        };
        Ok(Path {
            absolute,
            steps,
            priority,
        })
    }
}

pub(super) fn parse(text: &str, resolve: Resolve<'_>) -> Result<Vec<Path>, PatternError> {
    let chars: Vec<char> = text.chars().collect();
    let mut p = P {
        s: &chars,
        i: 0,
        resolve,
    };
    let mut out = Vec::new();
    loop {
        out.push(p.path()?);
        p.blanks();
        if p.eat("|") {
            continue;
        }
        if p.peek().is_some() {
            return Err(PatternError::Invalid);
        }
        return Ok(out);
    }
}

fn test(doc: &Document, n: NodeRef, step: &Step) -> bool {
    let kind = doc.kind(n);
    let principal = if step.attribute {
        Kind::Attribute
    } else {
        Kind::Element
    };
    let on_axis = if step.attribute {
        kind == Kind::Attribute
    } else {
        matches!(kind, Kind::Element | Kind::Text | Kind::Comment | Kind::Pi)
    };
    if !on_axis {
        return false;
    }
    match &step.test {
        Test::Node => true,
        Test::Text => kind == Kind::Text,
        Test::Comment => kind == Kind::Comment,
        Test::Pi(t) => kind == Kind::Pi && t.as_ref().is_none_or(|t| doc.local_name(n) == t),
        Test::Any => kind == principal,
        Test::AnyIn(uri) => kind == principal && doc.namespace_uri(n) == uri,
        Test::Name(uri, local) => {
            kind == principal && doc.local_name(n) == local && doc.namespace_uri(n) == uri
        }
    }
}

pub(super) fn matches(doc: &Document, n: NodeRef, path: &Path, work: &mut u64) -> bool {
    if path.steps.is_empty() {
        return path.absolute && doc.kind(n) == Kind::Root;
    }
    let mut stack: Vec<(usize, NodeRef)> = vec![(path.steps.len() - 1, n)];
    let mut seen: std::collections::HashSet<(usize, NodeRef)> = std::collections::HashSet::new();
    while let Some((k, node)) = stack.pop() {
        *work = work.saturating_add(1);
        let step = &path.steps[k];
        if !test(doc, node, step) {
            continue;
        }
        let Some(parent) = doc.parent(node) else {
            continue;
        };
        if k == 0 {
            let ok = !path.absolute || step.any_ancestor || doc.kind(parent) == Kind::Root;
            if ok {
                return true;
            }
            continue;
        }
        if step.any_ancestor {
            let mut a = Some(parent);
            while let Some(x) = a {
                if doc.kind(x) == Kind::Root || !seen.insert((k - 1, x)) {
                    break;
                }
                *work = work.saturating_add(1);
                stack.push((k - 1, x));
                a = doc.parent(x);
            }
        } else if seen.insert((k - 1, parent)) {
            stack.push((k - 1, parent));
        }
    }
    false
}
