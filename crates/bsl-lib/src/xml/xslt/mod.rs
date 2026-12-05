mod compile;
mod exec;
mod output;
mod pattern;

pub use crate::xml::xpath::Meter;
pub use output::Output;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum XsltError {
    Compile(Vec<String>),
    Apply(Vec<String>),
    Unsupported(String),
}

#[derive(Debug)]
pub enum Error<E> {
    Xslt(XsltError),
    Xml(crate::xml::XmlError),
    Meter(E),
}

impl<E> From<XsltError> for Error<E> {
    fn from(e: XsltError) -> Self {
        Error::Xslt(e)
    }
}

#[derive(Debug)]
pub struct Stylesheet {
    sheet: compile::Sheet,
}

impl Stylesheet {
    pub fn compile<M: Meter>(text: String, meter: &mut M) -> Result<Stylesheet, Error<M::Error>> {
        Ok(Stylesheet {
            sheet: compile::compile(text, meter)?,
        })
    }

    pub fn output(&self) -> &Output {
        &self.sheet.output
    }

    pub fn transform<M: Meter>(
        &self,
        input: String,
        meter: &mut M,
    ) -> Result<String, Error<M::Error>> {
        exec::transform(&self.sheet, input, meter)
    }
}
