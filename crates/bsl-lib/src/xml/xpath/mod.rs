mod eval;
mod functions;
mod lexer;
pub mod number;
mod parser;
mod tree;

pub use parser::{Axis, BinOp, Expr, Namespaces, NodeTest, Step, Uri};
pub use tree::{Document, Fragment, Kind, NewAttr, NodeRef, ReadError, XML_NS};

pub trait Meter {
    type Error;
    fn charge(&mut self, units: u64) -> Result<(), Self::Error>;
    fn reserve(&mut self, bytes: u64) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Unmetered;

impl Meter for Unmetered {
    type Error = std::convert::Infallible;
    fn charge(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
    fn reserve(&mut self, _: u64) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XPathErrorKind {
    UnfinishedLiteral,
    VariableRef,
    UndefinedVariable,
    InvalidExpression,
    InvalidPredicate,
    Unclosed,
    UnknownFunction,
    InvalidType,
    InvalidArity,
    UndefinedPrefix,
}

impl XPathErrorKind {
    pub fn message(self) -> &'static str {
        match self {
            XPathErrorKind::UnfinishedLiteral => "Unfinished literal",
            XPathErrorKind::VariableRef => "Expected $ for variable reference",
            XPathErrorKind::UndefinedVariable => "Undefined variable",
            XPathErrorKind::InvalidExpression => "Invalid expression",
            XPathErrorKind::InvalidPredicate => "Invalid predicate",
            XPathErrorKind::Unclosed => "Missing closing curly brace",
            XPathErrorKind::UnknownFunction => "Unregistered function",
            XPathErrorKind::InvalidType => "Invalid type",
            XPathErrorKind::InvalidArity => "Invalid number of arguments",
            XPathErrorKind::UndefinedPrefix => "Undefined namespace prefix",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XPathError {
    Xpath(XPathErrorKind),
    Unsupported(String),
}

impl XPathError {
    pub fn new(kind: XPathErrorKind) -> XPathError {
        XPathError::Xpath(kind)
    }

    pub(crate) fn invalid() -> XPathError {
        XPathError::Xpath(XPathErrorKind::InvalidExpression)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    NodeSet(Vec<NodeRef>),
    Boolean(bool),
    Number(f64),
    String(String),
}

pub trait Variables {
    fn get(&self, ns: &str, local: &str) -> Option<Value>;
}

pub struct NoVariables;

impl Variables for NoVariables {
    fn get(&self, _: &str, _: &str) -> Option<Value> {
        None
    }
}

pub trait Extensions {
    fn call(
        &self,
        doc: &Document,
        ns: &str,
        local: &str,
        args: Vec<Value>,
    ) -> Option<Result<Value, XPathError>>;
}

pub struct NoExtensions;

impl Extensions for NoExtensions {
    fn call(
        &self,
        _: &Document,
        _: &str,
        _: &str,
        _: Vec<Value>,
    ) -> Option<Result<Value, XPathError>> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Context {
    pub node: NodeRef,
    pub position: usize,
    pub size: usize,
}

impl Context {
    pub fn of(node: NodeRef) -> Context {
        Context {
            node,
            position: 1,
            size: 1,
        }
    }
}

#[derive(Debug)]
pub enum EvalError<E> {
    XPath(XPathError),
    Meter(E),
}

impl<E> From<XPathError> for EvalError<E> {
    fn from(e: XPathError) -> Self {
        EvalError::XPath(e)
    }
}

#[derive(Debug)]
pub struct XPath {
    expr: Expr,
}

impl XPath {
    pub fn compile(text: &str, ns: &dyn Namespaces) -> Result<XPath, XPathError> {
        Ok(XPath {
            expr: parser::parse(text, ns)?,
        })
    }

    pub fn expr(&self) -> &Expr {
        &self.expr
    }

    pub fn evaluate<M: Meter>(
        &self,
        doc: &Document,
        ctx: Context,
        vars: &dyn Variables,
        ext: &dyn Extensions,
        meter: &mut M,
    ) -> Result<Value, EvalError<M::Error>> {
        if !doc.owns(ctx.node) {
            return Err(EvalError::XPath(XPathError::Unsupported(
                "узел другого документа".into(),
            )));
        }
        eval::Eval {
            doc,
            vars,
            ext,
            meter,
        }
        .expr(&self.expr, ctx)
    }
}

pub fn string_of(doc: &Document, v: &Value) -> String {
    match v {
        Value::NodeSet(ns) => ns.first().map(|n| doc.string_value(*n)).unwrap_or_default(),
        Value::Boolean(b) => if *b { "true" } else { "false" }.into(),
        Value::Number(n) => number::format_number(*n),
        Value::String(s) => s.clone(),
    }
}

pub fn number_of(doc: &Document, v: &Value) -> f64 {
    match v {
        Value::Number(n) => *n,
        Value::Boolean(b) => f64::from(u8::from(*b)),
        _ => number::parse_number(&string_of(doc, v)),
    }
}

pub fn boolean_of(v: &Value) -> bool {
    match v {
        Value::NodeSet(ns) => !ns.is_empty(),
        Value::Boolean(b) => *b,
        Value::Number(n) => *n != 0.0 && !n.is_nan(),
        Value::String(s) => !s.is_empty(),
    }
}
