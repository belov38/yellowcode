use roxmltree::Node;

use crate::answer::{self, AnswerError, NS_MODULES, NS_WS, Unrecognized};
use crate::info::MemberKind;
use crate::value::Uuid;

const DEFS: &str = "modules/defs";
const FORM: &str = "logForm";

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModulesError {
    #[error(transparent)]
    Answer(#[from] AnswerError),
    #[error("{answer}: unknown element <{name}>")]
    UnknownElement { answer: &'static str, name: String },
    #[error("{answer}: unknown attribute {attr:?} of <{element}>")]
    UnknownAttribute {
        answer: &'static str,
        element: &'static str,
        attr: String,
    },
    #[error("{answer}: unexpected text in <{element}>")]
    UnexpectedText {
        answer: &'static str,
        element: &'static str,
    },
    #[error(
        "module id of an unknown shape: {0:?} (expected urn:module:md:<uuid>@property='<uuid>'[;ext='<digits>'][;version='<hex>'] or urn:module:extnmd:<uuid>@property='<uuid>'[;ext='<digits>'][;version='<hex>'];extension='<name>' or urn:module:extmd:<uuid>@property='<uuid>'[;ext='<digits>'][;version='<hex>'];url='<address>')"
    )]
    BadId(String),
    #[error("modules/defs: module id {0} is listed twice")]
    DuplicateId(String),
    #[error("modules/src: the answer is {0:?}, not text/plain")]
    NotText(String),
    #[error("modules/src: the answer has no Content-Type, so it is not known to be text")]
    NoContentType,
    #[error("logForm: {context} and {without_context} are not the two parts of one form module")]
    FormParts {
        context: String,
        without_context: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleKind {
    Main,
    Client,
    Server,
    Global,
}

impl ModuleKind {
    pub fn tag(self) -> &'static str {
        match self {
            ModuleKind::Main => "main",
            ModuleKind::Client => "client",
            ModuleKind::Server => "server",
            ModuleKind::Global => "global",
        }
    }

    pub fn is_client(self) -> bool {
        matches!(
            self,
            ModuleKind::Main | ModuleKind::Client | ModuleKind::Global
        )
    }

    fn naming(self) -> &'static [&'static str] {
        match self {
            ModuleKind::Main | ModuleKind::Global => &["name"],
            ModuleKind::Client => &["code", "name"],
            ModuleKind::Server => &["code"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModuleId {
    raw: String,
    object: (usize, usize),
    property: (usize, usize),
    ext: Option<(usize, usize)>,
    version: Option<(usize, usize)>,
    extension: Option<(usize, usize)>,
    url: Option<(usize, usize)>,
}

const ID_PREFIX: &str = "urn:module:md:";
const ID_PREFIX_EXTENSION: &str = "urn:module:extnmd:";
const ID_PREFIX_PROCESSOR: &str = "urn:module:extmd:";
const ID_PREFIX_SYSTEM_FORM: &str = "urn:module:sysform:";
const ID_PREFIX_SYSTEM: &str = "urn:module:system:";
const ID_EXTENSION: &str = ";extension='";
const ID_URL: &str = ";url='";
const ID_PROPERTY: &str = "@property='";
const ID_EXT: &str = ";ext='";
const ID_VERSION: &str = ";version='";

impl ModuleId {
    pub fn parse(raw: &str) -> Result<ModuleId, ModulesError> {
        let bad = || ModulesError::BadId(raw.to_string());
        let (rest, of_extension, of_processor) = if let Some(r) = raw.strip_prefix(ID_PREFIX) {
            (r, false, false)
        } else if let Some(r) = raw
            .strip_prefix(ID_PREFIX_SYSTEM_FORM)
            .or_else(|| raw.strip_prefix(ID_PREFIX_SYSTEM))
        {
            (r, false, false)
        } else if let Some(r) = raw.strip_prefix(ID_PREFIX_PROCESSOR) {
            (r, false, true)
        } else {
            (
                raw.strip_prefix(ID_PREFIX_EXTENSION).ok_or_else(bad)?,
                true,
                false,
            )
        };
        let (object, rest) = rest.split_once(ID_PROPERTY).ok_or_else(bad)?;
        let (property, rest) = rest.split_once('\'').ok_or_else(bad)?;
        let (ext, rest) = match rest.strip_prefix(ID_EXT) {
            Some(r) => {
                let (e, r) = r.split_once('\'').ok_or_else(bad)?;
                (Some(e), r)
            }
            None => (None, rest),
        };
        let (version, rest) = match rest.strip_prefix(ID_VERSION) {
            Some(r) => {
                let (v, r) = r.split_once('\'').ok_or_else(bad)?;
                (Some(v), r)
            }
            None => (None, rest),
        };
        let last = |prefix: &str| -> Result<Option<&str>, ModulesError> {
            match rest.strip_prefix(prefix) {
                Some(r) => Ok(Some(r.strip_suffix('\'').ok_or_else(bad)?)),
                None if rest.is_empty() => Ok(None),
                None => Err(bad()),
            }
        };
        let (extension, url) = if of_processor {
            (None, last(ID_URL)?)
        } else {
            (last(ID_EXTENSION)?, None)
        };
        let name_ok = |n: &str| {
            !n.is_empty()
                && !n
                    .chars()
                    .any(|c| c == '\'' || c.is_control() || c.is_whitespace())
        };
        if extension.is_some() != of_extension
            || url.is_some() != of_processor
            || extension.is_some_and(|n| !name_ok(n))
            || url.is_some_and(|n| !name_ok(n))
        {
            return Err(bad());
        }
        let digits = |t: &str, ok: fn(&u8) -> bool| !t.is_empty() && t.bytes().all(|b| ok(&b));
        if Uuid::parse(object).is_err()
            || Uuid::parse(property).is_err()
            || ext.is_some_and(|e| !digits(e, u8::is_ascii_digit))
            || version.is_some_and(|v| !digits(v, u8::is_ascii_hexdigit))
        {
            return Err(bad());
        }
        let span = |part: &str| {
            let start = part.as_ptr() as usize - raw.as_ptr() as usize;
            (start, start + part.len())
        };
        Ok(ModuleId {
            raw: raw.to_string(),
            object: span(object),
            property: span(property),
            ext: ext.map(span),
            version: version.map(span),
            extension: extension.map(span),
            url: url.map(span),
        })
    }

    pub fn as_str(&self) -> &str {
        &self.raw
    }

    fn part(&self, (from, to): (usize, usize)) -> &str {
        self.raw.get(from..to).unwrap_or_default()
    }

    pub fn object(&self) -> &str {
        self.part(self.object)
    }

    pub fn property(&self) -> &str {
        self.part(self.property)
    }

    pub fn ext(&self) -> Option<&str> {
        self.ext.map(|r| self.part(r))
    }

    pub fn version(&self) -> Option<&str> {
        self.version.map(|r| self.part(r))
    }

    pub fn extension(&self) -> Option<&str> {
        self.extension.map(|r| self.part(r))
    }

    pub fn processor_url(&self) -> Option<&str> {
        self.url.map(|r| self.part(r))
    }

    pub fn module_key(&self) -> String {
        match self.version {
            Some((from, to)) => {
                let start = from - ID_VERSION.len();
                format!(
                    "{}{}",
                    self.part((0, start)),
                    self.part((to + 1, self.raw.len()))
                )
            }
            None => self.raw.clone(),
        }
    }
}

impl std::fmt::Display for ModuleId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.raw)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HttpCache {
    pub etag: Option<String>,
    pub cache_control: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleDef {
    pub kind: ModuleKind,
    pub code: Option<String>,
    pub name: Option<String>,
    pub id: ModuleId,
    pub cached: Option<u8>,
    pub security_info: Option<String>,
    pub extensions: Vec<ModuleDef>,
}

impl ModuleDef {
    pub fn title(&self) -> &str {
        self.name
            .as_deref()
            .or(self.code.as_deref())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModuleDefs {
    pub modules: Vec<ModuleDef>,
    pub cache: HttpCache,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleSource {
    pub id: ModuleId,
    pub text: Vec<u8>,
    pub content_type: String,
    pub cache: HttpCache,
}

impl ModuleSource {
    pub fn charset_warning(&self) -> Option<String> {
        match charset(&self.content_type) {
            Some(c) if c.eq_ignore_ascii_case("utf-8") => None,
            Some(c) => Some(format!(
                "the answer is in charset {c}, not UTF-8; the bytes are kept as received"
            )),
            None => Some("the answer names no charset; the bytes are kept as received".into()),
        }
    }
}

fn charset(content_type: &str) -> Option<&str> {
    content_type.split(';').skip(1).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| v.trim().trim_matches('"'))
    })
}

pub fn parse_defs(body: &[u8]) -> Result<Vec<ModuleDef>, ModulesError> {
    let mut unrecognized = Vec::new();
    let parsed = answer::read(DEFS, body, NS_WS, &[], &mut unrecognized, |r| {
        let nodes = r.children_of(NS_MODULES, &["main", "client", "server", "global"]);
        let modules = elements(r.root, DEFS, "response").and_then(|_| {
            nodes
                .into_iter()
                .map(|n| module_def(n, None))
                .collect::<Result<Vec<_>, _>>()
        });
        Ok(modules)
    })?;
    if let Some(Unrecognized { name, .. }) = unrecognized.into_iter().next() {
        return Err(ModulesError::UnknownElement { answer: DEFS, name });
    }
    let modules = parsed?;
    let ids: Vec<&ModuleId> = modules
        .iter()
        .flat_map(|m| std::iter::once(&m.id).chain(m.extensions.iter().map(|e| &e.id)))
        .collect();
    for (i, id) in ids.iter().enumerate() {
        if ids.iter().take(i).any(|p| p == id) {
            return Err(ModulesError::DuplicateId(id.to_string()));
        }
    }
    if modules
        .iter()
        .filter(|m| m.kind == ModuleKind::Main)
        .count()
        > 1
    {
        return Err(AnswerError::Duplicate {
            answer: DEFS,
            field: "main".into(),
        }
        .into());
    }
    Ok(modules)
}

fn module_def(n: Node, parent: Option<ModuleKind>) -> Result<ModuleDef, ModulesError> {
    let kind = match (parent, n.tag_name().name()) {
        (Some(k), _) => k,
        (None, "main") => ModuleKind::Main,
        (None, "client") => ModuleKind::Client,
        (None, "global") => ModuleKind::Global,
        (None, _) => ModuleKind::Server,
    };
    let tag = if parent.is_some() {
        EXTENSION
    } else {
        kind.tag()
    };
    let missing = |field: &str| AnswerError::Missing {
        answer: DEFS,
        field: format!("{tag} {field}"),
    };
    let naming: &[&str] = if parent.is_some() {
        &["name"]
    } else {
        kind.naming()
    };
    for a in n.attributes() {
        let known = a.name() == "id" || a.name() == "cached" || naming.contains(&a.name());
        if a.namespace().is_some() || !known {
            return Err(ModulesError::UnknownAttribute {
                answer: DEFS,
                element: tag,
                attr: a.name().to_string(),
            });
        }
    }
    let naming = |attr: &str| -> Result<Option<String>, AnswerError> {
        if !naming.contains(&attr) {
            return Ok(None);
        }
        answer::attr(n, attr).map(Some).ok_or_else(|| missing(attr))
    };
    let code = naming("code")?;
    let name = naming("name")?;
    let id = ModuleId::parse(&answer::attr(n, "id").ok_or_else(|| missing("id"))?)?;
    let cached = match n.attribute("cached") {
        None => None,
        Some("0") => Some(0),
        Some("1") => Some(1),
        Some("2") => Some(2),
        Some(other) => {
            return Err(AnswerError::Bad {
                answer: DEFS,
                field: format!("{tag} cached"),
                value: other.to_string(),
            }
            .into());
        }
    };
    let mut security_info = None;
    let mut extensions = Vec::new();
    for c in elements(n, DEFS, tag)? {
        if answer::is(c, NS_MODULES, "securityInfo") {
            let value = leaf(c, DEFS, "securityInfo")?;
            set_once(&mut security_info, value, DEFS, tag, "securityInfo")?;
        } else if parent.is_none() && answer::is(c, NS_MODULES, EXTENSION) {
            extensions.push(module_def(c, Some(kind))?);
        } else {
            return Err(unknown(DEFS, n.tag_name().name(), c));
        }
    }
    Ok(ModuleDef {
        kind,
        code,
        name,
        id,
        cached,
        security_info,
        extensions,
    })
}

const EXTENSION: &str = "extension";

fn elements<'a, 'i>(
    n: Node<'a, 'i>,
    answer: &'static str,
    element: &'static str,
) -> Result<Vec<Node<'a, 'i>>, ModulesError> {
    let mut out = Vec::new();
    for c in n.children() {
        if c.is_element() {
            out.push(c);
        } else if c.is_text() && c.text().is_some_and(|t| !t.trim().is_empty()) {
            return Err(ModulesError::UnexpectedText { answer, element });
        }
    }
    Ok(out)
}

fn unknown(answer: &'static str, parent: &str, c: Node) -> ModulesError {
    ModulesError::UnknownElement {
        answer,
        name: format!("{parent}/{}", c.tag_name().name()),
    }
}

fn leaf(n: Node, answer: &'static str, element: &'static str) -> Result<String, ModulesError> {
    no_attributes(n, answer, element)?;
    let mut out = String::new();
    for c in n.children() {
        if c.is_element() {
            return Err(unknown(answer, element, c));
        }
        if c.is_text() {
            out.push_str(c.text().unwrap_or_default());
        }
    }
    Ok(out)
}

fn no_attributes(n: Node, answer: &'static str, element: &'static str) -> Result<(), ModulesError> {
    match n.attributes().next() {
        Some(a) => Err(ModulesError::UnknownAttribute {
            answer,
            element,
            attr: a.name().to_string(),
        }),
        None => Ok(()),
    }
}

fn set_once<T>(
    slot: &mut Option<T>,
    value: T,
    answer: &'static str,
    parent: &str,
    field: &str,
) -> Result<(), ModulesError> {
    if slot.is_some() {
        return Err(AnswerError::Duplicate {
            answer,
            field: format!("{parent} {field}"),
        }
        .into());
    }
    *slot = Some(value);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormMethod {
    pub kind: MemberKind,
    pub name: String,
    pub params: u32,
    pub export: bool,
    pub defaults: Vec<u32>,
}

impl FormMethod {
    pub fn required(&self) -> u32 {
        self.params.saturating_sub(self.defaults.len() as u32)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormModuleIds {
    pub module_name: String,
    pub context: ModuleId,
    pub without_context: Option<ModuleId>,
    pub security_info: Option<String>,
    pub assembly_version: Option<String>,
    pub server_methods: Vec<FormMethod>,
    pub server_methods_without_context: Vec<FormMethod>,
}

pub fn parse_form_module_ids(body: &[u8]) -> Result<FormModuleIds, ModulesError> {
    let mut unrecognized = Vec::new();
    answer::read(FORM, body, NS_WS, &[], &mut unrecognized, |r| {
        Ok(r.one(NS_WS, "moduleIds")?
            .ok_or_else(|| r.missing("moduleIds"))
            .map(module_ids))
    })??
}

pub fn parse_all_form_module_ids(body: &[u8]) -> Result<Vec<FormModuleIds>, ModulesError> {
    let mut unrecognized = Vec::new();
    answer::read(FORM, body, NS_WS, &[], &mut unrecognized, |r| {
        Ok(r.children_of(NS_WS, &["moduleIds"])
            .into_iter()
            .map(module_ids)
            .collect::<Result<Vec<_>, _>>())
    })?
}

fn module_ids(n: Node) -> Result<FormModuleIds, ModulesError> {
    const TAG: &str = "moduleIds";
    no_attributes(n, FORM, TAG)?;
    let (mut name, mut context, mut wo, mut security, mut assembly, mut methods) =
        (None, None, None, None, None, None);
    for c in elements(n, FORM, TAG)? {
        if c.tag_name().namespace() != Some(NS_WS) {
            return Err(unknown(FORM, TAG, c));
        }
        match c.tag_name().name() {
            "moduleName" => {
                let v = leaf(c, FORM, "moduleName")?;
                set_once(&mut name, v, FORM, TAG, "moduleName")?
            }
            "contextModuleId" => {
                let v = ModuleId::parse(&leaf(c, FORM, "contextModuleId")?)?;
                set_once(&mut context, v, FORM, TAG, "contextModuleId")?
            }
            "woContextModuleId" => {
                let v = ModuleId::parse(&leaf(c, FORM, "woContextModuleId")?)?;
                set_once(&mut wo, v, FORM, TAG, "woContextModuleId")?
            }
            "securityInfo" => {
                let v = leaf(c, FORM, "securityInfo")?;
                set_once(&mut security, v, FORM, TAG, "securityInfo")?
            }
            "assemblyVersion" => {
                let v = leaf(c, FORM, "assemblyVersion")?;
                set_once(&mut assembly, v, FORM, TAG, "assemblyVersion")?
            }
            "methods" => set_once(&mut methods, form_methods(c)?, FORM, TAG, "methods")?,
            _ => return Err(unknown(FORM, TAG, c)),
        }
    }
    let missing = |field: &str| AnswerError::Missing {
        answer: FORM,
        field: format!("{TAG} {field}"),
    };
    let context = context.ok_or_else(|| missing("contextModuleId"))?;
    let module_name = match name.filter(|t| !t.is_empty()) {
        Some(n) => n,
        None if context.to_string().starts_with(ID_PREFIX_SYSTEM) => String::new(),
        None => return Err(missing("moduleName").into()),
    };
    check_part(&context, "3", "contextModuleId")?;
    if let Some(wo) = &wo {
        check_part(wo, "4", "woContextModuleId")?;
        if wo.object() != context.object()
            || wo.property() != context.property()
            || wo.version() != context.version()
        {
            return Err(ModulesError::FormParts {
                context: context.to_string(),
                without_context: wo.to_string(),
            });
        }
    }
    let (server_methods, server_methods_without_context) = methods.unwrap_or_default();
    Ok(FormModuleIds {
        module_name,
        context,
        without_context: wo,
        security_info: security,
        assembly_version: assembly.filter(|t| !t.is_empty()),
        server_methods,
        server_methods_without_context,
    })
}

fn check_part(id: &ModuleId, ext: &str, field: &str) -> Result<(), ModulesError> {
    if id.ext() == Some(ext) {
        return Ok(());
    }
    Err(AnswerError::Bad {
        answer: FORM,
        field: format!("moduleIds {field} (ext '{ext}')"),
        value: id.to_string(),
    }
    .into())
}

fn form_methods(n: Node) -> Result<(Vec<FormMethod>, Vec<FormMethod>), ModulesError> {
    no_attributes(n, FORM, "methods")?;
    let (mut srv, mut woc) = (None, None);
    for c in elements(n, FORM, "methods")? {
        let (slot, tag) = if answer::is(c, NS_WS, "srvMtd") {
            (&mut srv, "srvMtd")
        } else if answer::is(c, NS_WS, "srvWOCMtd") {
            (&mut woc, "srvWOCMtd")
        } else {
            return Err(unknown(FORM, "methods", c));
        };
        no_attributes(c, FORM, tag)?;
        let mut list = Vec::new();
        for m in elements(c, FORM, tag)? {
            let kind = match (m.tag_name().namespace(), m.tag_name().name()) {
                (Some(NS_MODULES), "func") => MemberKind::Func,
                (Some(NS_MODULES), "proc") => MemberKind::Proc,
                _ => return Err(unknown(FORM, tag, m)),
            };
            list.push(form_method(m, kind)?);
        }
        set_once(slot, list, FORM, "methods", tag)?;
    }
    Ok((srv.unwrap_or_default(), woc.unwrap_or_default()))
}

fn form_method(m: Node, kind: MemberKind) -> Result<FormMethod, ModulesError> {
    let element = if kind == MemberKind::Func {
        "func"
    } else {
        "proc"
    };
    for a in m.attributes() {
        if a.namespace().is_some() || !matches!(a.name(), "name" | "params" | "exp") {
            return Err(ModulesError::UnknownAttribute {
                answer: FORM,
                element,
                attr: a.name().to_string(),
            });
        }
    }
    let mut defaults = Vec::new();
    for c in elements(m, FORM, element)? {
        if !answer::is(c, NS_MODULES, "param") {
            return Err(unknown(FORM, element, c));
        }
        for a in c.attributes() {
            if a.namespace().is_some() || !matches!(a.name(), "pos" | "def" | "dir") {
                return Err(ModulesError::UnknownAttribute {
                    answer: FORM,
                    element: "param",
                    attr: a.name().to_string(),
                });
            }
        }
        let bad = |field: &str, value: String| AnswerError::Bad {
            answer: FORM,
            field: format!("{element} param {field}"),
            value,
        };
        let pos = answer::attr(c, "pos").unwrap_or_default();
        let pos = answer::unsigned(&pos).ok_or_else(|| bad("pos", pos.clone()))?;
        if let Some(d) = answer::attr(c, "dir").filter(|d| d != "In") {
            return Err(bad("dir", d).into());
        }
        match answer::attr(c, "def").as_deref() {
            Some("true") => defaults.push(pos),
            Some("false") | None => {}
            Some(v) => return Err(bad("def", v.to_string()).into()),
        }
    }
    let name = answer::attr(m, "name").ok_or_else(|| AnswerError::Missing {
        answer: FORM,
        field: format!("{element} name"),
    })?;
    let params = match answer::attr(m, "params") {
        None => 0,
        Some(t) => answer::unsigned(&t).ok_or_else(|| AnswerError::Bad {
            answer: FORM,
            field: format!("{element} params"),
            value: t.clone(),
        })?,
    };
    if let Some(p) = defaults.iter().find(|p| **p >= params) {
        return Err(AnswerError::Bad {
            answer: FORM,
            field: format!("{element} param pos"),
            value: p.to_string(),
        }
        .into());
    }
    let export = answer::attr(m, "exp").as_deref() == Some("true");
    Ok(FormMethod {
        kind,
        name,
        params,
        export,
        defaults,
    })
}

pub fn check_source_type(content_type: Option<&str>) -> Result<String, ModulesError> {
    let ct = content_type.unwrap_or_default();
    if ct.trim().is_empty() {
        return Err(ModulesError::NoContentType);
    }
    let media = ct.split(';').next().unwrap_or_default().trim();
    if !media.eq_ignore_ascii_case("text/plain") {
        return Err(ModulesError::NotText(ct.to_string()));
    }
    Ok(ct.to_string())
}
