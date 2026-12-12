use roxmltree::{Document, Node};

use crate::session::{FOVER, RandomSource, Session, SessionError};

const NS_LF: &str = "http://v8.1c.ru/8.2/managed-application/logform";
const NS_CMI: &str = "http://v8.1c.ru/8.2/managed-application/cmi";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavCommand {
    pub command: String,
    pub prop_name: Option<String>,
}

pub fn navigator_commands(root: Node) -> Vec<NavCommand> {
    let Some(nav) = root.descendants().find(|n| {
        n.is_element()
            && n.tag_name().namespace() == Some(NS_LF)
            && n.tag_name().name() == "navigator"
    }) else {
        return Vec::new();
    };
    let child = |n: Node, name: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(str::to_string)
    };
    nav.descendants()
        .filter(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(NS_LF)
                && n.tag_name().name() == "button"
        })
        .filter_map(|b| {
            Some(NavCommand {
                command: child(b, "command")?,
                prop_name: child(b, "propName"),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandDescription {
    pub id: String,
    pub text: String,
    pub md: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandForm {
    pub form_id: String,
    pub list_filter: bool,
    pub param: Option<String>,
    pub usage_mode: Option<String>,
}

fn checked_id(id: &str) -> Result<&str, SessionError> {
    if !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b':' || b == b'-')
    {
        Ok(id)
    } else {
        Err(SessionError::Protocol(format!(
            "not an id of a command: {id:?}"
        )))
    }
}

fn parse(step: &str, body: &[u8]) -> Result<String, SessionError> {
    let text = String::from_utf8_lossy(body);
    let text = text.trim_start_matches('\u{feff}').to_string();
    Document::parse(&text).map_err(|e| SessionError::Protocol(format!("{step}: {e}")))?;
    Ok(text)
}

pub fn read_description(text: &str) -> Result<CommandDescription, SessionError> {
    let doc =
        Document::parse(text).map_err(|e| SessionError::Protocol(format!("cmi/command: {e}")))?;
    let root = doc.root_element();
    let text = root
        .children()
        .find(|n| {
            n.is_element()
                && n.tag_name().namespace() == Some(NS_CMI)
                && n.tag_name().name() == "text"
        })
        .and_then(|n| n.text())
        .unwrap_or("")
        .to_string();
    Ok(CommandDescription {
        id: root.attribute("id").unwrap_or("").to_string(),
        text,
        md: root.attribute("md").unwrap_or("").to_string(),
    })
}

pub fn read_form(text: &str) -> Result<CommandForm, SessionError> {
    let doc =
        Document::parse(text).map_err(|e| SessionError::Protocol(format!("cmi/handler: {e}")))?;
    let root = doc.root_element();
    let field = |name: &str| {
        root.children()
            .find(|n| {
                n.is_element()
                    && n.tag_name().namespace() == Some(NS_CMI)
                    && n.tag_name().name() == name
            })
            .and_then(|n| n.text())
            .map(str::to_string)
    };
    Ok(CommandForm {
        form_id: field("formId")
            .ok_or_else(|| SessionError::Protocol("cmi/handler: no formId".into()))?,
        list_filter: field("listFilter").as_deref() == Some("true"),
        param: field("param"),
        usage_mode: field("usageMode"),
    })
}

impl<R: RandomSource> Session<R> {
    pub fn command_description(&mut self, id: &str) -> Result<CommandDescription, SessionError> {
        let id = checked_id(id)?;
        let conf = self.config_version()?;
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/command",
            "GET",
            &format!("/e1cib/cmi/command/{id}?sysver={sysver}&confver={conf}&clang=ru&fover={FOVER}&useFO=1"),
            &h,
            &[],
            &[200],
        )?;
        read_description(&parse("cmi/command", &Self::decoded(&resp)?)?)
    }

    pub fn command_form(&mut self, id: &str) -> Result<CommandForm, SessionError> {
        let id = checked_id(id)?;
        let conf = self.config_version()?;
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/handler",
            "GET",
            &format!("/e1cib/cmi/handler/{id}?sysver={sysver}&confver={conf}&fover={FOVER}"),
            &h,
            &[],
            &[200],
        )?;
        read_form(&parse("cmi/handler", &Self::decoded(&resp)?)?)
    }
}

impl<R: RandomSource> Session<R> {
    pub fn standard_command_form(&mut self, id: &str) -> Result<Option<CommandForm>, SessionError> {
        let id = checked_id(id)?;
        let conf = self.config_version()?;
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/handlerEx",
            "GET",
            &format!("/e1cib/cmi/handlerEx/{id}?sysver={sysver}&confver={conf}&fover={FOVER}"),
            &h,
            &[],
            &[200],
        )?;
        let text = parse("cmi/handlerEx", &Self::decoded(&resp)?)?;
        let standard = Document::parse(&text)
            .map_err(|e| SessionError::Protocol(format!("cmi/handlerEx: {e}")))?
            .root_element()
            .attribute("standard")
            == Some("true");
        if !standard {
            return Ok(None);
        }
        read_form(&text).map(Some)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuncCommand {
    pub id: String,
    pub url: Option<String>,
    pub text: String,
}

pub fn read_func_menu(text: &str) -> Result<Vec<FuncCommand>, SessionError> {
    let doc =
        Document::parse(text).map_err(|e| SessionError::Protocol(format!("cmi/funcMenu: {e}")))?;
    let field = |n: Node, name: &str| {
        n.children()
            .find(|c| {
                c.is_element()
                    && c.tag_name().namespace() == Some(NS_CMI)
                    && c.tag_name().name() == name
            })
            .and_then(|c| c.text())
            .map(str::to_string)
    };
    Ok(doc
        .descendants()
        .filter(|n| n.tag_name().namespace() == Some(NS_CMI) && n.tag_name().name() == "command")
        .filter_map(|c| {
            Some(FuncCommand {
                id: field(c, "id")?,
                url: field(c, "url"),
                text: field(c, "text").unwrap_or_default(),
            })
        })
        .collect())
}

impl<R: RandomSource> Session<R> {
    pub fn section_func_menu(&mut self, fragment: &str) -> Result<Vec<FuncCommand>, SessionError> {
        let fragment = checked_id(fragment)?;
        let conf = self.config_version()?;
        let sysver = self.version.clone();
        let h = self.headers("application/xml", false, false);
        self.step(
            "cmi/commands",
            "GET",
            &format!(
                "/e1cib/cmi/commands?fover={FOVER}&categories=5&user=30&fo=true&sysver={sysver}&asList=true\
                 &fragment={fragment}&confver={conf}&navVer=00000000-0000-0000-0000-000000000000&rolesId=0\
                 &actionVer=00000000-0000-0000-0000-000000000000&clang=ru&taxi=1"
            ),
            &h,
            &[],
            &[200],
        )?;
        let h = self.headers("application/xml", false, false);
        let resp = self.step(
            "cmi/funcMenu",
            "GET",
            &format!("/e1cib/cmi/funcMenu?sysver={sysver}&fragment={fragment}"),
            &h,
            &[],
            &[200],
        )?;
        read_func_menu(&parse("cmi/funcMenu", &Self::decoded(&resp)?)?)
    }
}
