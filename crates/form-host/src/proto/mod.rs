mod autoitems;
mod call;
mod created;
pub mod descr;
mod dlist;
pub(crate) mod elements;
mod fo;
mod generated;
mod hippo;
pub mod host;
pub mod query;
mod rows;
pub mod session;
pub mod wire;
mod xml;

pub(crate) fn exc_text(e: &bsl_vm::Exception) -> String {
    match e {
        bsl_vm::Exception::Catchable(i) => {
            let mut t = i.description.to_string_lossy();
            let mut c = i.cause.clone();
            while let Some(x) = c {
                t.push_str(" <- ");
                t.push_str(&x.description.to_string_lossy());
                c = x.cause.clone();
            }
            t
        }
        bsl_vm::Exception::Fatal(f) => format!("fatal: {f:?}"),
    }
}
