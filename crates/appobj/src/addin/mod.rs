mod barcode;
mod image;

use crate::Application;
use crate::session::call_ctx;
use bsl_prim::fold_name;
use bsl_stdlib::bind::{arg_str, arg_value};
use bsl_vm::{AppTypeInfo, Arg, CallResult, Execution, HostError, Registry, TypeId, Value};
use sha2::{Digest, Sha256};
use std::rc::Rc;
use std::sync::Arc;

const MEMBER: &str = "ПодключитьВнешнююКомпоненту";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddIn {
    Barcode,
}

const BARCODE_BUILDS: [&str; 4] = [
    "c4ca7d276e56184b4f3efab91444ff38cc94dc357056665e661e0315e1e949db",
    "d6e335f12c478215f967fe63496687f0fcb8d8ea32c6678adf7a75b1938cc0fe",
    "a08e7508ec3715021bced949d9921d693327d0c9b9a8f8f829bd7b142d37ba82",
    "62544ee46965aa8c1f1ece0824e48b85182e98c9717797c2ad05ec8848ec7451",
];

fn refuse(why: &str) -> HostError {
    HostError::not_implemented("Глобальный контекст", &format!("{MEMBER} ({why})"))
}

fn recognise(bytes: &[u8]) -> Option<AddIn> {
    let digest = Sha256::digest(bytes);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    BARCODE_BUILDS
        .contains(&hex.as_str())
        .then_some(AddIn::Barcode)
}

fn attach(ex: &mut Execution, app: &Application, args: &mut [Arg]) -> CallResult<Value> {
    if args.len() != 3 {
        return Err(refuse("число параметров вне наблюдений").into());
    }
    let place = arg_str(ex, args.first())?.to_string_lossy();
    let name = arg_str(ex, args.get(1))?.to_string_lossy();
    let kind = arg_value(ex, args.get(2))?;
    if bsl_stdlib::api::system_enum_names(&kind) != Some(("AddInType", "Native")) {
        return Err(refuse("тип компоненты не Native").into());
    }
    let template = place.split_once('.').and_then(|(head, rest)| {
        matches!(fold_name(head).as_str(), "общиймакет" | "commontemplate").then_some(rest)
    });
    let Some(template) = template else {
        return Err(refuse("местоположение не общий макет").into());
    };
    let Some(bytes) = crate::templates::common_binary(app, template, MEMBER)? else {
        return Ok(Value::Bool(false));
    };
    let Some(addin) = recognise(&bytes) else {
        return Err(refuse("компонента не распознана: внешние компоненты не исполняются").into());
    };
    let key = fold_name(&name).to_string();
    let Some(c) = call_ctx(ex) else {
        return Err(refuse("вне вызова").into());
    };
    c.sess.addins.retain(|(k, _)| *k != key);
    c.sess.addins.push((key, addin));
    Ok(Value::Bool(true))
}

fn construct(
    ex: &mut Execution,
    ty: TypeId,
    name: &str,
    args: &mut [Arg],
) -> Option<CallResult<Value>> {
    let mut parts = name.split('.');
    let (Some(head), Some(attached), Some(class), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    if fold_name(head).as_str() != "addin" {
        return None;
    }
    let key = fold_name(attached).to_string();
    let addin = call_ctx(ex)?
        .sess
        .addins
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, a)| *a)?;
    match addin {
        AddIn::Barcode if fold_name(class) == fold_name(barcode::CLASS) => {
            Some(if args.is_empty() {
                Ok(Value::Object(Rc::new(barcode::Barcode::new(ty))))
            } else {
                Err(HostError::not_implemented("AddIn.Barcode", "Новый (с параметрами)").into())
            })
        }
        AddIn::Barcode => None,
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let ty = reg.register_app_type(AppTypeInfo {
        name_ru: "AddIn.Barcode".to_owned(),
        name_en: "AddIn.Barcode".to_owned(),
        presentation_ru: "AddIn.Barcode".to_owned(),
        presentation_en: "AddIn.Barcode".to_owned(),
        guid: [
            0x3c, 0x51, 0x6e, 0x0b, 0x92, 0x4d, 0x4f, 0x5a, 0x8e, 0x1f, 0x27, 0xb0, 0xc4, 0x6a,
            0x19, 0xd3,
        ],
        xdto: None,
        template: None,
        default_value: None,
    });
    let app = app.clone();
    reg.global_fn(
        MEMBER,
        "AttachAddIn",
        Arc::new(move |ex, args| attach(ex, &app, args)),
    );
    reg.set_addin_ctor(Arc::new(move |ex, name, args| {
        construct(ex, ty, name, args)
    }));
}
