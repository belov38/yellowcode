use crate::Application;
use crate::model::ObjId;
use bsl_prim::fold_name;
use bsl_stdlib::bind::{arg_value, type_mismatch};
use bsl_vm::{Arg, CallResult, Execution, HostError, Registry, Value};
use md_model::templates::{Template, TemplateType};
use md_model::{MdKind, MdObject, SubKind};
use std::sync::Arc;

pub trait TemplateSource: Send + Sync {
    fn read(
        &self,
        id: brace::Guid,
        common: bool,
    ) -> Result<Option<memory_budget::Charged<Template>>, String>;
}

fn refuse(member: &str, why: &str) -> HostError {
    HostError::not_implemented(member, why)
}

fn name_arg(ex: &mut Execution, a: Option<&Arg>, member: &str) -> CallResult<String> {
    match arg_value(ex, a)? {
        Value::String(s) => Ok(s.to_string_lossy()),
        Value::Object(_) => Err(refuse(member, "объект метаданных как имя").into()),
        _ => Err(type_mismatch(1).into()),
    }
}

fn no_template() -> HostError {
    use bsl_stdlib::bind::msg::VALUE_MISMATCH;
    use bsl_vm::error::{MsgKey, MsgRef};
    let mut e = HostError::key(VALUE_MISMATCH);
    e.msg = MsgRef::Key(MsgKey {
        key: VALUE_MISMATCH,
        args: vec!["1".to_string()],
        suffix: String::new(),
    });
    e
}

fn source(app: &Application, owner: ObjId) -> Option<&MdObject> {
    let md = app.model().obj(owner).md;
    app.model().config.objects.iter().find(|o| o.id == md)
}

pub(crate) fn get(
    ex: &mut Execution,
    app: &Application,
    owner: ObjId,
    args: &mut [Arg],
) -> CallResult<Value> {
    const MEMBER: &str = "ПолучитьМакет";
    let name = name_arg(ex, args.first(), MEMBER)?;
    let key = fold_name(&name);
    let id = source(app, owner)
        .and_then(|o| {
            o.templates
                .iter()
                .find(|t| t.kind == SubKind::Template && fold_name(&t.name) == key)
        })
        .map(|t| t.id)
        .ok_or_else(no_template)?;
    body(ex, app, id, false, MEMBER)
}

fn get_common(ex: &mut Execution, app: &Application, args: &mut [Arg]) -> CallResult<Value> {
    const MEMBER: &str = "ПолучитьОбщийМакет";
    let name = name_arg(ex, args.first(), MEMBER)?;
    let key = fold_name(&name);
    let id = app
        .model()
        .config
        .objects
        .iter()
        .find(|o| o.kind == MdKind::CommonTemplate && fold_name(&o.name) == key)
        .map(|o| o.id)
        .ok_or_else(no_template)?;
    body(ex, app, id, true, MEMBER)
}

fn file<'a>(t: &'a Template, suffix: &str) -> Option<&'a [u8]> {
    t.files
        .iter()
        .find(|(p, _)| {
            p.rsplit(['/', '\\'])
                .next()
                .is_some_and(|n| n.eq_ignore_ascii_case(suffix))
        })
        .map(|(_, b)| b.as_slice())
}

pub(crate) fn body(
    ex: &mut Execution,
    app: &Application,
    id: brace::Guid,
    common: bool,
    member: &str,
) -> CallResult<Value> {
    let reader = app
        .options()
        .templates
        .as_ref()
        .ok_or_else(|| refuse(member, "тела макетов недоступны"))?;
    let t = reader
        .read(id, common)
        .map_err(|e| refuse(member, &e))?
        .ok_or_else(|| refuse(member, "макет не прочитан"))?;
    match t.kind {
        Some(TemplateType::TextDocument) => {
            let bytes = file(&t, "Template.txt").unwrap_or(&[]);
            let text = String::from_utf8_lossy(
                bytes
                    .strip_prefix(b"\xEF\xBB\xBF".as_slice())
                    .unwrap_or(bytes),
            )
            .into_owned();
            let ty = platform_catalog::catalog()
                .find_type("TextDocument")
                .ok_or_else(|| refuse(member, "ТекстовыйДокумент"))?;
            let doc = ex.construct(ty, &mut [])?;
            ex.call_method(
                &doc,
                "УстановитьТекст",
                &mut [Arg::Val(Value::from(text.as_str()))],
                false,
            )?;
            Ok(doc)
        }
        Some(TemplateType::BinaryData) => {
            let bytes = file(&t, "Template.bin").unwrap_or(&[]).to_vec();
            Ok(bsl_stdlib::values::new_binary_data(bytes))
        }
        Some(TemplateType::DataCompositionSchema) => {
            let xml = file(&t, "Template.xml")
                .ok_or_else(|| refuse(member, "схема компоновки данных без Template.xml"))?;
            dcs_objects::schema_from_xml(ex, xml)
        }
        Some(TemplateType::SpreadsheetDocument) => {
            let xml = file(&t, "Template.xml")
                .ok_or_else(|| refuse(member, "табличный документ без Template.xml"))?;
            let text = String::from_utf8_lossy(
                xml.strip_prefix(b"\xEF\xBB\xBF".as_slice()).unwrap_or(xml),
            );
            sheet_doc::from_template_xml(&text)
                .map_err(|e| refuse(member, &format!("табличный документ: {e:?}")).into())
        }
        Some(TemplateType::HTMLDocument) => Err(refuse(member, "HTML-документ").into()),
        other => Err(refuse(member, &format!("макет вида {other:?}")).into()),
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let app = app.clone();
    reg.global_fn(
        "ПолучитьОбщийМакет",
        "GetCommonTemplate",
        Arc::new(move |ex, args| get_common(ex, &app, args)),
    );
}
