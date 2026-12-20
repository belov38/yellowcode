use brace::Node;

const CATEGORIES: &[(&str, i64)] = &[
    ("CollaborationSystemError", 8),
    ("AccessViolation", 0),
    ("LocalFileAccessError", 1),
    ("NetworkError", 2),
    ("PrinterError", 3),
    ("ScriptCompileError", 4),
    ("ScriptRuntimeError", 5),
    ("ScriptUseError", 6),
    ("ExceptionRaisedFromScript", 7),
    ("DataCompositionSettingsError", 9),
    ("SessionError", 10),
    ("StoredDataError", 11),
    ("FullTextSearchError", 12),
    ("ExternalDataSourceError", 13),
    ("GotoURLError", 14),
    ("DatabaseCopyError", 15),
    ("NoPermissionToUseFunctionality", 16),
    ("MultimediaToolsError", 17),
    ("DocumentConversionError", 18),
    ("InvalidPassword", 19),
    ("SignatureVerificationError", 20),
    ("ConfigurationError", 21),
    ("DatabaseTablespaceError", 22),
    ("SpeechProcessingError", 23),
    ("ForcedShutdown", 24),
    ("UnsupportedFormat", 25),
    ("OtherError", 27),
    ("AllErrors", 28),
];

pub(crate) const COMMON_SETTINGS_USER: &str = "{7B68B6D9-AEFD-4E05-A294-815BA58217E5}";

const SETTINGS_TYPE: &str = "713f95f7-f3e1-416d-b629-4ef4647e08e7";

type Texts = [(bool, String); 2];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    display: i64,
    server_url: String,
    modes: [i64; 8],
    additional_info: String,
    server: [i64; 6],
    templates: Vec<(i64, Texts)>,
}

const MODES: [(&str, usize); 8] = [
    ("createReportMode", 3),
    ("createCrashReport", 4),
    ("addUserName", 5),
    ("addSystemInfo", 6),
    ("addScreenshot", 9),
    ("addErrorFullDescription", 10),
    ("addConfigInfo", 11),
    ("sendCrashReportTo1C", 7),
];

const SERVER_MODES: [&str; 6] = [
    "createReportModeOnServer",
    "createCrashReportOnServer",
    "sendCrashReportOnServerTo1C",
    "addUserNameOnServer",
    "addErrorFullDescriptionOnServer",
    "addConfigInfoOnServer",
];

const ALL_ERRORS: i64 = 28;
const OTHER_ERROR: i64 = 27;

impl Settings {
    pub(crate) fn parse(text: &str) -> Option<Settings> {
        let root = brace::parse(text).ok()?;
        let items = settings_items(&root)?;
        let version = items.first().and_then(number)?;
        let num = |i: usize| items.get(i).and_then(number).unwrap_or(0);
        let text = |i: usize| items.get(i).and_then(string).unwrap_or_default();
        let mut s = Settings {
            display: num(1),
            server_url: text(2),
            ..Settings::default()
        };
        for (m, (_, at)) in s.modes.iter_mut().zip(MODES) {
            if at < 9 || version > 0 {
                *m = num(at);
            }
        }
        if version > 0 {
            s.additional_info = text(12);
        }
        if version > 1 {
            for (k, m) in s.server.iter_mut().enumerate() {
                *m = num(13 + k);
            }
        }
        s.templates = templates_of(items.get(8).and_then(list)?)?;
        Some(s)
    }

    pub(crate) fn over(mut self, common: &Settings) -> Settings {
        if self.display == 0 {
            self.display = common.display;
        }
        if self.server_url.is_empty() {
            self.server_url.clone_from(&common.server_url);
        }
        if self.additional_info.is_empty() {
            self.additional_info.clone_from(&common.additional_info);
        }
        for (m, c) in self.modes.iter_mut().zip(common.modes) {
            if *m == 0 {
                *m = c;
            }
        }
        for (code, texts) in &common.templates {
            if !self.templates.iter().any(|(c, _)| c == code) {
                self.templates.push((*code, texts.clone()));
            }
        }
        self
    }

    fn with_defaults(mut self) -> Settings {
        for (k, m) in self.modes.iter_mut().enumerate() {
            if *m == 0 {
                *m = if k == 7 { 3 } else { 2 };
            }
        }
        self
    }

    pub(crate) fn xml(self) -> String {
        let s = self.with_defaults();
        let mut out = String::from("<app:errorProcessingSettings>");
        if let Some(v) = display_name(s.display) {
            out.push_str(&element("app:descriptionLevel", v));
        }
        if !s.server_url.is_empty() {
            out.push_str(&element("app:serverUrl", &s.server_url));
        }
        for ((name, _), m) in MODES.iter().zip(s.modes) {
            if let Some(v) = mode_name(m) {
                out.push_str(&element(&format!("app:{name}"), v));
            }
        }
        if !s.additional_info.is_empty() {
            out.push_str(&element("app:additionalInfo", &s.additional_info));
        }
        out.push_str(&templates_xml(&s.templates));
        for (name, m) in SERVER_MODES.iter().zip(s.server) {
            if let Some(v) = mode_name(m) {
                out.push_str(&element(&format!("app:{name}"), v));
            }
        }
        out.push_str("</app:errorProcessingSettings>");
        out
    }
}

pub(crate) fn session_settings(common: Option<Settings>, user: Option<Settings>) -> String {
    let common = common.unwrap_or_default();
    user.unwrap_or_default().over(&common).xml()
}

fn mode_name(m: i64) -> Option<&'static str> {
    match m {
        1 => Some("DontSend"),
        2 => Some("AskUser"),
        3 => Some("Send"),
        _ => None,
    }
}

fn display_name(m: i64) -> Option<&'static str> {
    match m {
        1 => Some("ErrorMessageForUser"),
        2 => Some("BriefErrorDescription"),
        3 => Some("DetailErrorDescription"),
        _ => None,
    }
}

fn templates_of(items: &[Node]) -> Option<Vec<(i64, Texts)>> {
    let version = items.first().and_then(number).unwrap_or(0);
    let n = usize::try_from(items.get(1).and_then(number).unwrap_or(0)).ok()?;
    let mut out: Vec<(i64, Texts)> = Vec::new();
    let put = |out: &mut Vec<(i64, Texts)>, code: i64, texts: Texts| match out
        .iter_mut()
        .find(|(c, _)| *c == code)
    {
        Some(e) => e.1 = texts,
        None => out.push((code, texts)),
    };
    for k in 0..n {
        let code = items.get(2 + 2 * k).and_then(number)?;
        let texts = texts_of(items.get(3 + 2 * k)?)?;
        if code < 26 || (version < 1 && (code == OTHER_ERROR || code == ALL_ERRORS)) {
            put(&mut out, code, texts);
        }
    }
    if version > 0 {
        let mut at = 2 + 2 * n;
        for code in [ALL_ERRORS, OTHER_ERROR] {
            if items.get(at).and_then(number).unwrap_or(0) == 1 {
                put(&mut out, code, texts_of(items.get(at + 1)?)?);
                at += 2;
            } else {
                at += 1;
            }
        }
    }
    Some(out)
}

fn texts_of(n: &Node) -> Option<Texts> {
    let texts = list(n)?;
    Some([
        texts.get(1).and_then(text_of)?,
        texts.get(2).and_then(text_of)?,
    ])
}

fn templates_xml(by_code: &[(i64, Texts)]) -> String {
    let mut out = String::new();
    for (name, code) in CATEGORIES {
        let Some((_, [(fa, ta), (fb, tb)])) = by_code.iter().find(|(c, _)| c == code) else {
            continue;
        };
        out.push_str(&format!(
            "<app:item><app:category>{name}</app:category><app:messageTemplate>\
<app:templateNotRequiresRestartFormatted>{fa}</app:templateNotRequiresRestartFormatted>{}\
<app:templateRequiresRestartFormatted>{fb}</app:templateRequiresRestartFormatted>{}\
</app:messageTemplate></app:item>",
            element("app:templateNotRequiresRestart", ta),
            element("app:templateRequiresRestart", tb),
        ));
    }
    if out.is_empty() {
        out
    } else {
        format!("<app:messageTemplates>{out}</app:messageTemplates>")
    }
}

fn settings_items(root: &Node) -> Option<&[Node]> {
    let outer = list(root)?;
    let typed = outer.first().and_then(list).unwrap_or(outer);
    let ty = typed.get(1).and_then(atom)?;
    if ty != SETTINGS_TYPE {
        return None;
    }
    typed.get(2).and_then(list)
}

fn text_of(n: &Node) -> Option<(bool, String)> {
    let t = list(n)?;
    let formatted = t.get(2).and_then(number)? == 1;
    let value = list(t.get(1)?)?;
    if value.get(1).and_then(number)? == 0 {
        return Some((formatted, String::new()));
    }
    let s = list(value.get(2)?)?;
    let string = s.get(1).and_then(string)?;
    Some((formatted, string))
}

fn element(name: &str, text: &str) -> String {
    if text.is_empty() {
        return format!("<{name}/>");
    }
    let mut out = format!("<{name}>");
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out.push_str(&format!("</{name}>"));
    out
}

fn list(n: &Node) -> Option<&[Node]> {
    match n {
        Node::List(items) => Some(items),
        _ => None,
    }
}

fn atom(n: &Node) -> Option<&str> {
    match n {
        Node::Atom(a) => Some(a.as_str()),
        _ => None,
    }
}

fn number(n: &Node) -> Option<i64> {
    atom(n)?.trim().parse().ok()
}

fn string(n: &Node) -> Option<String> {
    match n {
        Node::Str(s) => Some(s.clone()),
        _ => None,
    }
}
