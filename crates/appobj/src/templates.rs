use crate::Application;
use crate::model::{ObjId, ObjKind};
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
    if matches!(arg_value(ex, args.first())?, Value::Undefined) {
        return by_undefined(ex, app, owner, MEMBER);
    }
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

fn by_undefined(
    ex: &mut Execution,
    app: &Application,
    owner: ObjId,
    member: &str,
) -> CallResult<Value> {
    match app.model().obj(owner).kind {
        ObjKind::Catalog | ObjKind::Document => Ok(Value::Undefined),
        ObjKind::DataProcessor | ObjKind::Report => {
            let id = source(app, owner)
                .and_then(|o| o.templates.iter().find(|t| t.kind == SubKind::Template))
                .map(|t| t.id)
                .ok_or_else(|| refuse(member, "Неопределено: объект без макетов"))?;
            body(ex, app, id, false, member)
        }
        kind => Err(refuse(
            member,
            &format!("Неопределено у {}", kind.name(bsl_vm::Lang::Ru)),
        )
        .into()),
    }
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
            .replace("\r\n", "\n");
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
        Some(TemplateType::HTMLDocument) => html_shell(&t, id, member),
        other => Err(refuse(member, &format!("макет вида {other:?}")).into()),
    }
}

fn html_page(t: &Template) -> Option<String> {
    let xml = String::from_utf8_lossy(file(t, "Template.xml")?).into_owned();
    let page = xml
        .split("<Page>")
        .nth(1)?
        .split("</Page>")
        .next()?
        .trim()
        .to_string();
    let bytes = file(t, &format!("{page}.html"))?;
    Some(
        String::from_utf8_lossy(
            bytes
                .strip_prefix(b"\xEF\xBB\xBF".as_slice())
                .unwrap_or(bytes),
        )
        .into_owned(),
    )
}

const TEMPLATE_FILES_ID: &str = "8eb4fad1-1fa6-403e-970f-2c12dbb43e23";

fn template_document_text(page: &str, id: brace::Guid) -> Option<String> {
    let lower = page.to_ascii_lowercase();
    let at = lower.find("</head>")?;
    let base = format!("<base href=\"v8config://v8cfgHelp/mdobject/id{id}/{TEMPLATE_FILES_ID}\">");
    let text = format!("{}{base}{}", &page[..at], &page[at..]);
    Some(text.replace(
        "src=\"_files/",
        &format!("src=\"{TEMPLATE_FILES_ID}_files/"),
    ))
}

fn html_shell(t: &Template, id: brace::Guid, member: &str) -> CallResult<Value> {
    let page = html_page(t).ok_or_else(|| refuse(member, "HTML-документ без страницы"))?;
    let text = template_document_text(&page, id)
        .ok_or_else(|| refuse(member, "HTML-документ без head"))?;
    let ty = platform_catalog::catalog()
        .find_type("HTMLDocumentShell")
        .ok_or_else(|| refuse(member, "ОболочкаHTMLДокумента"))?;
    Ok(Value::Object(std::rc::Rc::new(HtmlShell { ty, text })))
}

struct HtmlShell {
    ty: platform_catalog::TypeIdx,
    text: String,
}

impl bsl_vm::HostObject for HtmlShell {
    fn type_id(&self) -> bsl_vm::TypeId {
        bsl_vm::TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn get(&self, _: &mut Execution, m: bsl_vm::MemberId) -> CallResult<Value> {
        let name = bsl_stdlib::collab::member_ru(self.ty, m).map_or("?", |(_, n)| n);
        Err(refuse("ОболочкаHTMLДокумента", name).into())
    }
    fn set(&self, _: &mut Execution, m: bsl_vm::MemberId, _: Value) -> CallResult<()> {
        let name = bsl_stdlib::collab::member_ru(self.ty, m).map_or("?", |(_, n)| n);
        Err(refuse("ОболочкаHTMLДокумента", name).into())
    }
    fn call(&self, ex: &mut Execution, m: bsl_vm::MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let name = bsl_stdlib::collab::member_ru(self.ty, m).map_or("?", |(_, n)| n);
        match name {
            "ПолучитьДокументHTML" if args.is_empty() => {
                let cat = platform_catalog::catalog();
                let reader_ty = cat
                    .find_type("HTMLReader")
                    .ok_or_else(|| refuse("ОболочкаHTMLДокумента", "ЧтениеHTML"))?;
                let builder_ty = cat
                    .find_type("DOMBuilder")
                    .ok_or_else(|| refuse("ОболочкаHTMLДокумента", "ПостроительDOM"))?;
                let reader = ex.construct(reader_ty, &mut [])?;
                ex.call_method(
                    &reader,
                    "УстановитьСтроку",
                    &mut [Arg::Val(Value::from(self.text.as_str()))],
                    false,
                )?;
                let builder = ex.construct(builder_ty, &mut [])?;
                Ok(ex.call_method(&builder, "Прочитать", &mut [Arg::Val(reader)], true)?)
            }
            _ => Err(refuse("ОболочкаHTMLДокумента", name).into()),
        }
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
