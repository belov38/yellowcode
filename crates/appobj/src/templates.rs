use crate::Application;
use crate::meta::MdKey;
use crate::model::{MdPath, ObjId, ObjKind};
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

enum Given {
    Name(String),
    Template(ObjId, usize),
    Common(usize),
    Invalid,
}

fn template_arg(
    ex: &mut Execution,
    app: &Application,
    owner: Option<ObjId>,
    a: Option<&Arg>,
    member: &str,
) -> CallResult<Given> {
    let v = arg_value(ex, a)?;
    match &v {
        Value::String(s) => return Ok(Given::Name(s.to_string_lossy())),
        Value::Object(_) => {}
        _ => return Err(type_mismatch(1).into()),
    }
    let unobserved = || -> CallResult<Given> {
        Err(refuse(member, "объект метаданных как имя").into())
    };
    let Some((key, of)) = crate::meta::key_with_app(&v) else {
        return unobserved();
    };
    if !std::ptr::eq(Arc::as_ptr(of), app) {
        return unobserved();
    }
    let common_template = |i: usize| {
        app.model()
            .config
            .objects
            .get(i)
            .is_some_and(|o| o.kind == MdKind::CommonTemplate)
    };
    match (key, owner) {
        (MdKey::Path(MdPath::Template(o, i)), Some(_)) => Ok(Given::Template(o, i)),
        (MdKey::Path(MdPath::Template(..)), None) => Ok(Given::Invalid),
        (MdKey::Path(MdPath::Object(o)), Some(owner)) if o == owner => Ok(Given::Invalid),
        (MdKey::Path(MdPath::Other(i)), Some(_)) if common_template(i) => Ok(Given::Invalid),
        (MdKey::Path(MdPath::Other(i)), None) if common_template(i) => Ok(Given::Common(i)),
        _ => unobserved(),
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
    let id = match template_arg(ex, app, Some(owner), args.first(), MEMBER)? {
        Given::Name(name) => {
            let key = fold_name(&name);
            source(app, owner)
                .and_then(|o| {
                    o.templates
                        .iter()
                        .find(|t| t.kind == SubKind::Template && fold_name(&t.name) == key)
                })
                .map(|t| t.id)
                .ok_or_else(no_template)?
        }
        Given::Template(o, _) if o != owner => return Ok(Value::Undefined),
        Given::Template(o, i) => source(app, o)
            .and_then(|src| src.templates.get(i))
            .filter(|t| t.kind == SubKind::Template)
            .map(|t| t.id)
            .ok_or_else(no_template)?,
        Given::Invalid | Given::Common(_) => return Err(no_template().into()),
    };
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
    let name = match template_arg(ex, app, None, args.first(), MEMBER)? {
        Given::Name(name) => name,
        Given::Common(i) => app
            .model()
            .config
            .objects
            .get(i)
            .map(|o| o.name.clone())
            .ok_or_else(no_template)?,
        Given::Template(..) | Given::Invalid => return Err(no_template().into()),
    };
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

const KINDS: [TemplateType; 10] = [
    TemplateType::SpreadsheetDocument,
    TemplateType::BinaryData,
    TemplateType::ActiveDocument,
    TemplateType::HTMLDocument,
    TemplateType::TextDocument,
    TemplateType::GeographicalSchema,
    TemplateType::DataCompositionSchema,
    TemplateType::DataCompositionAppearanceTemplate,
    TemplateType::GraphicalSchema,
    TemplateType::AddIn,
];

pub(crate) fn appearance_templates(
    app: &Arc<Application>,
) -> Result<Vec<dcs_objects::OwnTemplate>, String> {
    let model = app.model();
    let mut out = Vec::new();
    for o in model.config.of_kind(MdKind::CommonTemplate) {
        let kind = match o.prop("TemplateType") {
            Some(md_model::Value::Text(s)) => KINDS.into_iter().find(|k| k.name() == s.as_str()),
            _ => o.template.as_ref().and_then(|t| t.kind),
        };
        match kind {
            Some(TemplateType::DataCompositionAppearanceTemplate) => {
                let (weak, id) = (Arc::downgrade(app), o.id);
                out.push(dcs_objects::OwnTemplate {
                    name: o.name.clone(),
                    presentation: crate::types::synonym(&o.synonym, &o.name, &model.lang_code),
                    body: Arc::new(move || {
                        let app = weak.upgrade().ok_or("приложение закрыто")?;
                        let reader = app
                            .options()
                            .templates
                            .as_ref()
                            .ok_or("тела макетов недоступны")?;
                        let t = reader.read(id, true)?.ok_or("макет не прочитан")?;
                        file(&t, "Template.xml")
                            .map(<[u8]>::to_vec)
                            .ok_or_else(|| "макет без Template.xml".to_string())
                    }),
                });
            }
            Some(_) => {}
            None => return Err(format!("вид общего макета {}", o.name)),
        }
    }
    Ok(out)
}

pub(crate) fn common_binary(
    app: &Application,
    name: &str,
    member: &str,
) -> CallResult<Option<Vec<u8>>> {
    let key = fold_name(name);
    let Some(id) = app
        .model()
        .config
        .objects
        .iter()
        .find(|o| o.kind == MdKind::CommonTemplate && fold_name(&o.name) == key)
        .map(|o| o.id)
    else {
        return Ok(None);
    };
    let reader = app
        .options()
        .templates
        .as_ref()
        .ok_or_else(|| refuse(member, "тела макетов недоступны"))?;
    let t = reader
        .read(id, true)
        .map_err(|e| refuse(member, &e))?
        .ok_or_else(|| refuse(member, "макет не прочитан"))?;
    match t.kind {
        Some(TemplateType::BinaryData | TemplateType::AddIn) => {
            Ok(Some(file(&t, "Template.bin").unwrap_or(&[]).to_vec()))
        }
        other => Err(refuse(member, &format!("макет вида {other:?}")).into()),
    }
}

pub fn component_template(app: &Application, full_name: &str) -> Result<Option<Vec<u8>>, String> {
    let common = full_name.split_once('.').and_then(|(kind, name)| {
        let kind = fold_name(kind);
        (kind == fold_name("ОбщийМакет") || kind == fold_name("CommonTemplate"))
            .then(|| fold_name(name))
    });
    let id = match &common {
        Some(name) => app
            .model()
            .config
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonTemplate && fold_name(&o.name) == *name)
            .map(|o| o.id),
        None => match app.model().find_full_name(full_name) {
            Some(MdPath::Template(o, i)) => source(app, o)
                .and_then(|src| src.templates.get(i))
                .filter(|t| t.kind == SubKind::Template)
                .map(|t| t.id),
            _ => None,
        },
    };
    let Some(id) = id else {
        return Ok(None);
    };
    let reader = app
        .options()
        .templates
        .as_ref()
        .ok_or("the bodies of the templates are not available")?;
    let Some(t) = reader.read(id, common.is_some())? else {
        return Ok(None);
    };
    Ok(match t.kind {
        Some(TemplateType::BinaryData | TemplateType::AddIn) => {
            file(&t, "Template.bin").map(<[u8]>::to_vec)
        }
        _ => None,
    })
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
        Some(TemplateType::BinaryData | TemplateType::AddIn) => {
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

fn template_document_text(page: &str, id: brace::Guid, closed: bool) -> Option<String> {
    let lower = page.to_ascii_lowercase();
    let at = lower.find("</head>")?;
    let end = if closed { "</base>" } else { "" };
    let base =
        format!("<base href=\"v8config://v8cfgHelp/mdobject/id{id}/{TEMPLATE_FILES_ID}\">{end}");
    let text = format!("{}{base}{}", &page[..at], &page[at..]);
    Some(text.replace(
        "src=\"_files/",
        &format!("src=\"{TEMPLATE_FILES_ID}_files/"),
    ))
}

fn html_shell(t: &Template, id: brace::Guid, member: &str) -> CallResult<Value> {
    let page = html_page(t).ok_or_else(|| refuse(member, "HTML-документ без страницы"))?;
    let text = template_document_text(&page, id, false)
        .ok_or_else(|| refuse(member, "HTML-документ без head"))?;
    let source = if page.contains("src=\"_files/") {
        None
    } else {
        template_document_text(&page, id, true)
    };
    let ty = platform_catalog::catalog()
        .find_type("HTMLDocumentShell")
        .ok_or_else(|| refuse(member, "ОболочкаHTMLДокумента"))?;
    Ok(Value::Object(std::rc::Rc::new(HtmlShell {
        ty,
        text,
        source,
    })))
}

struct HtmlShell {
    ty: platform_catalog::TypeIdx,
    text: String,
    source: Option<String>,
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
            "ПолучитьТекст" if args.is_empty() => match &self.source {
                Some(t) => Ok(Value::from(t.as_str())),
                None => Err(refuse(
                    "ОболочкаHTMLДокумента.ПолучитьТекст",
                    "страница с картинками _files",
                )
                .into()),
            },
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
