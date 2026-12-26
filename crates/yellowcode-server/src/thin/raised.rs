use crate::service::ResponseData;
use bsl_vm::ErrorInfo;

pub use appobj::raised::{Place, value};

pub fn answer(info: &ErrorInfo, place: &Place<'_>) -> Result<ResponseData, String> {
    Ok(ResponseData {
        status: 400,
        headers: vec![("Content-Type".to_owned(), super::wire::XML.to_owned())],
        body: appobj::raised::answer(info, place)?.into_bytes(),
    })
}
