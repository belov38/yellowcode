use appobj::model::ObjKind;
use md_model::{Child, ChildTag, Configuration, MdObject, ModuleKind, Value};
use platform_catalog::messages::Lang;

use super::session::{NS_CFG, NS_V8, NS_WS, NS_XS, NS_XSI, form_module_part, module_id};
use super::xml::{PROLOG, escape};

const PROP_COMMAND_MODULE: &str = "078a6af8-d22c-4248-9c33-7e90075a3d2c";
const SECURITY_INFO: &str = "77u/eyIiLDAsMSwNCnswLCwiIiwiIn0NCn0=";
const NS_CMI: &str = "http://v8.1c.ru/8.2/managed-application/cmi";
const HANDLER: &str = "ОбработкаКоманды";

struct Found<'a> {
    object: &'a MdObject,
    kind: ObjKind,
    command: &'a Child,
}

impl Found<'_> {
    fn id(&self) -> String {
        format!("0:{}", self.command.id)
    }
    fn name(&self, lang: Lang) -> String {
        let word = match lang {
            Lang::Ru => "Команда",
            Lang::En => "Command",
        };
        format!(
            "{}.{}.{word}.{}",
            self.kind.name(lang),
            self.object.name,
            self.command.name
        )
    }
    fn module_text(&self) -> Option<String> {
        let m = self.command.module.as_ref()?;
        (m.kind == ModuleKind::CommandModule || m.kind == ModuleKind::Module)
            .then(|| m.text().into_owned())
    }
}

fn commands(cfg: &Configuration) -> impl Iterator<Item = Found<'_>> {
    cfg.objects.iter().flat_map(|o| {
        let kind = ObjKind::of_md(o.kind);
        o.children
            .iter()
            .filter(|c| c.tag == ChildTag::Command)
            .filter_map(move |c| {
                kind.map(|kind| Found {
                    object: o,
                    kind,
                    command: c,
                })
            })
    })
}

fn by_link<'a>(cfg: &'a Configuration, link: &str) -> Option<Found<'a>> {
    let name = link.strip_prefix("e1cib/command/")?;
    let parts: Vec<&str> = name.split('.').collect();
    let [class, object, word, command] = parts.as_slice() else {
        return None;
    };
    if !word.eq_ignore_ascii_case("Команда") && !word.eq_ignore_ascii_case("Command") {
        return None;
    }
    let kind = ObjKind::from_word(class).or_else(|| ObjKind::from_en(class))?;
    let low = |s: &str| s.to_lowercase();
    commands(cfg).find(|f| {
        f.kind == kind && low(&f.object.name) == low(object) && low(&f.command.name) == low(command)
    })
}

fn by_id<'a>(cfg: &'a Configuration, id: &str) -> Option<Found<'a>> {
    let id = id.to_lowercase();
    commands(cfg).find(|f| f.id() == id)
}

fn synonym(c: &Child) -> String {
    c.synonym
        .0
        .iter()
        .find(|(l, _)| l == "ru")
        .or_else(|| c.synonym.0.first())
        .map(|(_, t)| t.clone())
        .unwrap_or_else(|| c.name.clone())
}

fn text_prop(c: &Child, name: &str) -> Option<String> {
    match c.prop(name)? {
        Value::Text(t) => Some(t.clone()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub(crate) fn url_body(cfg: &Configuration, link: &str) -> Option<String> {
    let f = by_link(cfg, link)?;
    f.module_text()?;
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:v8=\"{NS_V8}\" xmlns:xs=\"{NS_XS}\" \
xmlns:xsi=\"{NS_XSI}\" id=\"{}\" nameInt=\"",
        f.id()
    ));
    escape(&f.name(Lang::En), &mut out);
    out.push_str("\" nameRus=\"");
    escape(&f.name(Lang::Ru), &mut out);
    out.push_str("\" md=\"");
    escape(&f.object.name, &mut out);
    out.push_str("\" url=\"");
    escape(&format!("e1cib/command/{}", f.name(Lang::Ru)), &mut out);
    out.push_str(&format!("\"><text xmlns=\"{NS_CMI}\">"));
    escape(&synonym(f.command), &mut out);
    out.push_str("</text></response>");
    Some(out)
}

pub(crate) fn handler_body(cfg: &Configuration, id: &str) -> Option<String> {
    let f = by_id(cfg, id)?;
    let module = f.command.module.as_ref()?;
    let text = f.module_text()?;
    let client = form_module_part(&text, "3");
    if !client.to_lowercase().contains(&HANDLER.to_lowercase()) {
        return None;
    }
    let usage = text_prop(f.command, "ParameterUseMode").unwrap_or_else(|| "Single".into());
    let modifies = text_prop(f.command, "ModifiesData").unwrap_or_else(|| "false".into());
    let mut out = String::from(PROLOG);
    out.push_str(&format!(
        "<response xmlns=\"{NS_WS}\" xmlns:cfg=\"{NS_CFG}\" xmlns:cmi=\"{NS_CMI}\" xmlns:v8=\"{NS_V8}\" \
xmlns:xs=\"{NS_XS}\" xmlns:xsi=\"{NS_XSI}\" theme=\"false\" subTheme=\"false\" standard=\"false\" \
defGroupCat=\"panel\"><cmi:moduleInfo moduleId=\""
    ));
    escape(
        &module_id(
            &f.command.id.to_string(),
            PROP_COMMAND_MODULE,
            Some("3"),
            &module.source,
        ),
        &mut out,
    );
    out.push_str("\" moduleName=\"");
    escape(&format!("{}.МодульКоманды", f.name(Lang::Ru)), &mut out);
    out.push_str(&format!(
        "\"><cmi:securityInfo>{SECURITY_INFO}</cmi:securityInfo></cmi:moduleInfo>\
<cmi:name>CommandProcessing</cmi:name><cmi:nameRu>{HANDLER}</cmi:nameRu><cmi:listFilter>false</cmi:listFilter>\
<cmi:usageMode>"
    ));
    escape(&usage, &mut out);
    out.push_str("</cmi:usageMode><cmi:modifiesData>");
    escape(&modifies, &mut out);
    out.push_str("</cmi:modifiesData><cmi:createGroupCommand>false</cmi:createGroupCommand><cmi:moduleInfoEx><cmi:clnModule>");
    escape(&client, &mut out);
    out.push_str("</cmi:clnModule><cmi:mtd/><cmi:moduleImage/></cmi:moduleInfoEx></response>");
    Some(out)
}
