pub(crate) mod autoitems;
mod call;
pub use call::messages_body;
mod choice;
pub mod cmi;
mod created;
pub mod descr;
mod dlist;
pub(crate) mod elements;
pub mod files;
pub(crate) mod fo;
mod generated;
pub mod gsearch;
mod hierarchy;
mod hippo;
pub mod host;
pub mod misc;
pub mod query;
mod quick;
mod report_cd;
mod rows;
pub mod session;
mod trdata;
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
