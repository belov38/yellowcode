use super::query::{self, QueryError};
use crate::proto::exc_text;
use appobj::Application;
use appobj::form_choice::{FormChoice, choose};
use bsl_vm::{Arg, CallError, CallResult, Exception, Execution, Lang, Value};
use md_model::{Configuration, MdKind};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Role {
    pub(crate) id: String,
    pub(crate) names: [String; 2],
}

pub(crate) struct Choice {
    pub(crate) body: Option<Vec<u8>>,
    pub(crate) role: Option<Role>,
    pub(crate) values: Vec<(String, Value)>,
}

const NONE: Choice = Choice {
    body: None,
    role: None,
    values: Vec::new(),
};

const ROLES: [(u8, &str, &str); 16] = [
    (0, "ФормаОбъекта", "ObjectForm"),
    (1, "ФормаГруппы", "FolderForm"),
    (3, "ФормаЗаписи", "RecordForm"),
    (4, "ФормаСписка", "ListForm"),
    (5, "ФормаВыбора", "ChoiceForm"),
    (6, "ФормаВыбораГруппы", "FolderChoiceForm"),
    (7, "ФормаКонстант", "ConstantsForm"),
    (8, "Форма", "Form"),
    (9, "ФормаНастроек", "SettingsForm"),
    (10, "ФормаЗагрузки", "LoadForm"),
    (11, "ФормаСохранения", "SaveForm"),
    (12, "ФормаВарианта", "VariantForm"),
    (
        23,
        "ФормаИсторииИзмененийИсторииДанных",
        "DataHistoryChangeHistoryForm",
    ),
    (
        24,
        "ФормаДанныхВерсииИсторииДанных",
        "DataHistoryVersionDataForm",
    ),
    (
        25,
        "ФормаРазличийВерсийИсторииДанных",
        "DataHistoryVersionDifferencesForm",
    ),
    (255, "", ""),
];

pub(crate) fn role_number(word: &str) -> Option<u8> {
    ROLES
        .iter()
        .find(|(n, ru, en)| {
            *n != 255 && (crate::names::same(ru, word) || crate::names::same(en, word))
        })
        .map(|r| r.0)
}

fn has_role(kind: MdKind, n: u8) -> bool {
    match kind {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes => matches!(n, 0 | 1 | 4 | 5 | 6),
        MdKind::Document
        | MdKind::ChartOfAccounts
        | MdKind::ChartOfCalculationTypes
        | MdKind::ExchangePlan
        | MdKind::BusinessProcess
        | MdKind::Task => matches!(n, 0 | 4 | 5),
        MdKind::Enum => matches!(n, 4 | 5),
        MdKind::InformationRegister => matches!(n, 3 | 4),
        MdKind::AccumulationRegister
        | MdKind::AccountingRegister
        | MdKind::CalculationRegister
        | MdKind::DocumentJournal => n == 4,
        MdKind::Report => matches!(n, 0 | 8 | 9 | 12),
        MdKind::DataProcessor => n == 8,
        MdKind::Constant => n == 7,
        _ => false,
    }
}

pub(crate) fn role_of<'a>(
    cfg: &'a Configuration,
    key: &str,
) -> Option<(&'a md_model::MdObject, u8)> {
    if let Some(rest) = key.strip_prefix("urn:form:md:") {
        let (n, id) = rest.split_once(':')?;
        let n: u8 = n.parse().ok()?;
        let o = cfg.objects.iter().find(|o| o.id.to_string() == id)?;
        let any = [0u8, 1, 3, 4, 5, 6, 7, 8, 9, 12]
            .iter()
            .any(|r| has_role(o.kind, *r));
        return any.then_some((o, n));
    }
    let mut parts = key.split('.');
    let (word, name, role) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let n = role_number(role)?;
    let (_, o) = object(cfg, word, name)?;
    has_role(o.kind, n).then_some((o, n))
}

fn canonical(cfg: &Configuration, name: &str) -> String {
    let same = crate::names::same;
    let parts: Vec<&str> = name.split('.').collect();
    let found = match parts.as_slice() {
        [w, f] if same(w, "ОбщаяФорма") || same(w, "CommonForm") => cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && same(&o.name, f))
            .map(|o| format!("ОбщаяФорма.{}", o.name)),
        [w, n, rest @ ..] => object(cfg, w, n).and_then(|(kind, o)| {
            let head = format!("{}.{}", kind.name(Lang::Ru), o.name);
            match rest {
                [role] => {
                    let n = role_number(role)?;
                    let word = ROLES.iter().find(|r| r.0 == n)?.1;
                    Some(format!("{head}.{word}"))
                }
                [w, f] if same(w, "Форма") || same(w, "Form") => o
                    .forms
                    .iter()
                    .find(|x| same(&x.name, f))
                    .map(|x| format!("{head}.Форма.{}", x.name)),
                _ => None,
            }
        }),
        _ => None,
    };
    found.unwrap_or_else(|| name.to_string())
}

fn object<'a>(
    cfg: &'a Configuration,
    word: &str,
    name: &str,
) -> Option<(appobj::model::ObjKind, &'a md_model::MdObject)> {
    let kind = cfg.objects.iter().find_map(|o| {
        let k = appobj::model::ObjKind::of_md(o.kind)?;
        [Lang::Ru, Lang::En]
            .into_iter()
            .any(|l| crate::names::same(k.name(l), word))
            .then_some(k)
    })?;
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind.md_kind() && crate::names::same(&o.name, name))?;
    Some((kind, o))
}

struct Given {
    name: String,
    value: Value,
    raw: Option<String>,
    fields: Vec<Given>,
}

fn snapshot(name: &str, value: &Value, raw: Option<String>) -> Given {
    Given {
        name: name.to_string(),
        value: value.clone(),
        raw,
        fields: bsl_stdlib::structure_fields(value)
            .unwrap_or_default()
            .iter()
            .map(|(n, v)| snapshot(n, v, None))
            .collect(),
    }
}

fn unchanged(ex: &mut Execution, now: &Value, was: &Given) -> bool {
    match (now, &was.value) {
        (Value::Object(a), Value::Object(b)) if std::rc::Rc::ptr_eq(a, b) => {
            let Some(fields) = bsl_stdlib::structure_fields(now) else {
                return true;
            };
            fields.len() == was.fields.len()
                && fields
                    .iter()
                    .zip(&was.fields)
                    .all(|((n, v), w)| crate::names::same(n, &w.name) && unchanged(ex, v, w))
        }
        (a, b) => match (super::details::typed(ex, a), super::details::typed(ex, b)) {
            (Ok(x), Ok(y)) => x == y,
            _ => matches!(
                (a, b),
                (Value::Undefined, Value::Undefined) | (Value::Null, Value::Null)
            ),
        },
    }
}

const NS: &str = "xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\"";

fn element(
    ex: &mut Execution,
    tag: &str,
    v: &Value,
    name: &str,
    out: &mut String,
) -> Result<(), QueryError> {
    if let Some(fields) = bsl_stdlib::structure_fields(v) {
        out.push_str(&format!("<{tag} {NS} xsi:type=\"v8:Structure\">"));
        for (n, v) in &fields {
            out.push_str("<v8:Property name=\"");
            super::xml::escape(n, out);
            out.push_str("\">");
            element(ex, "v8:Value", v, n, out)?;
            out.push_str("</v8:Property>");
        }
        out.push_str(&format!("</{tag}>"));
        return Ok(());
    }
    if matches!(v, Value::Undefined) {
        out.push_str(&format!("<{tag} {NS} xsi:nil=\"true\"/>"));
        return Ok(());
    }
    let (ty, text) = super::details::typed(ex, v).map_err(|_| {
        QueryError::Unobserved(format!(
            "the parameter {name} of this type set by ОбработкаПолученияФормы"
        ))
    })?;
    out.push_str(&format!("<{tag} {NS} xsi:type=\"{ty}\">"));
    super::xml::escape_text(&text, out);
    out.push_str(&format!("</{tag}>"));
    Ok(())
}

fn handler_raised(e: &Exception) -> String {
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    const CATEGORY: &str = "00000000000000000000000000";
    let all = exc_text(e);
    let (outer, cause) = all.split_once(" <- ").unwrap_or((all.as_str(), ""));
    let esc = |t: &str| {
        let mut o = String::new();
        super::xml::escape(t, &mut o);
        o
    };
    let (outer, cause) = (esc(outer), esc(cause));
    format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:lfexc=\"http://v8.1c.ru/8.2/managed-application/logformexception\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"lfexc:LogFormException\" \
clsid=\"afd2b550-0d52-4e03-b448-15ed68d87ac5\" reason=\"-52\"><descr {CORE}/>\
<inner {CORE} xsi:type=\"Exception\" clsid=\"0d2200af-1696-4395-91e5-2872675e6d3d\"><descr>{outer}</descr>\
<inner xmlns:d3p1=\"http://v8.1c.ru/8.2/bsl\" xsi:type=\"d3p1:RuntimeException\" \
clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"36\"><descr>{cause}</descr><d3p1:source/>\
<d3p1:message>{cause}</d3p1:message><category>{CATEGORY}</category><d3p1:code/><d3p1:additionalInfo/></inner>\
<category>{CATEGORY}</category></inner><lfexc:string0/><lfexc:string1/><lfexc:string2/><lfexc:string3/>\
<category {CORE}>{CATEGORY}</category></exception>",
        super::xml::PROLOG
    )
}

pub(crate) fn storage_handler_raised(e: &Exception, handler: &str) -> Option<String> {
    let Exception::Fatal(f) = e else {
        return None;
    };
    let bsl_vm::FatalKind::Later { what, .. } = &f.kind else {
        return None;
    };
    let info = f
        .cause
        .as_ref()
        .filter(|_| *what == appobj::HANDLER_OF_A_STORAGE_RAISED)?;
    let mut causes = Vec::new();
    let mut next = info.cause.clone();
    while let Some(c) = next {
        causes.push(c.description.to_string_lossy());
        next = c.cause.clone();
    }
    Some(storage_exception(
        (&info.module_name.to_string_lossy(), info.line),
        &info.source_line.to_string_lossy(),
        &info.description.to_string_lossy(),
        &causes,
        handler,
    ))
}

fn storage_exception(
    place: (&str, u32),
    source: &str,
    message: &str,
    causes: &[String],
    handler: &str,
) -> String {
    use appobj::raised::exception_data;
    const CORE: &str = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    const NONE: &str = "<category>00000000000000000000000000</category>";
    let esc = |t: &str| {
        let mut o = String::new();
        super::xml::escape(t, &mut o);
        o
    };
    let (module, line) = (esc(place.0), place.1);
    let (message, source) = (esc(message), esc(source));
    let of_platform = |clsid: &str, t: &str, inside: &str| {
        format!(
            "<inner xsi:type=\"Exception\" clsid=\"{clsid}\"><descr>{}</descr>{inside}<data>{}</data>{NONE}</inner>",
            esc(t),
            exception_data(clsid, t, None)
        )
    };
    const CONTEXT: &str = "f08d92f8-9eb2-4e19-9dd9-977d907cec2d";
    let inner = causes.iter().rev().fold(String::new(), |inside, t| {
        if t == "Ошибка формата потока" {
            let stream = of_platform("e88a796d-7758-48a7-9ba7-781e269e9aa4", t, &inside);
            of_platform(CONTEXT, "", &stream)
        } else {
            of_platform(CONTEXT, t, &inside)
        }
    });
    let handler_text = format!("Ошибка при выполнении обработчика - '{handler}'");
    let of_handler = esc(&handler_text);
    let (storage_data, handler_data) = (
        exception_data(
            "af13825a-3b42-4676-a807-d4b7a6d15102",
            &format!("Ошибка при работе с хранилищем настроек\r\n{handler_text}"),
            Some(0),
        ),
        exception_data(
            "0d2200af-1696-4395-91e5-2872675e6d3d",
            &handler_text,
            Some(2),
        ),
    );
    format!(
        "{}<exception xmlns=\"http://v8.1c.ru/8.2/virtual-resource-system\" \
xmlns:d1p1=\"http://v8.1c.ru/8.1/data/core\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:type=\"d1p1:Exception\" \
clsid=\"af13825a-3b42-4676-a807-d4b7a6d15102\"><descr {CORE}>Ошибка при работе с хранилищем настроек\n{of_handler}</descr>\
<inner {CORE} xsi:type=\"Exception\" clsid=\"0d2200af-1696-4395-91e5-2872675e6d3d\"><descr>{of_handler}</descr>\
<inner xmlns:d3p1=\"http://v8.1c.ru/8.2/bsl\" xsi:type=\"d3p1:RuntimeException\" \
clsid=\"8d366056-4d5a-4d88-a207-0ae535b7d28e\" reason=\"28\" module=\"{module}\" line=\"{line}\">\
<descr>{{{module}({line})}}: {message}</descr>{inner}<d3p1:source>{source}</d3p1:source>\
<d3p1:message>{message}</d3p1:message>\
<d3p1:stackTraceElement module=\"{module}\" line=\"{line}\"><d3p1:source>{source}</d3p1:source></d3p1:stackTraceElement>\
<category>00000000000000000000100000</category>\
<uiHelperUUID>0e0832cd-62d9-46f9-8635-3173f9cf7bba</uiHelperUUID><d3p1:code/><d3p1:additionalInfo/></inner>\
<data>{handler_data}</data>{NONE}</inner><data {CORE}>{storage_data}</data>\
<category {CORE}>00000000000000000000000000</category></exception>",
        super::xml::PROLOG
    )
}

pub(crate) fn chosen(
    app: &Application,
    ex: &mut Execution,
    body: &[u8],
    batch: bool,
) -> Result<Choice, QueryError> {
    let cfg: &Configuration = &app.model().config;
    if super::extmd::active_ext().is_some() {
        return Ok(NONE);
    }
    let Some(asked) = query::asked(cfg, body)? else {
        return Ok(NONE);
    };
    let written = canonical(cfg, &asked.key);
    let as_written = |asked: &query::Asked| {
        (written != asked.key).then(|| query::rewritten(asked, Some(&written), &asked.elements()))
    };
    let Some((o, n)) = role_of(cfg, &asked.key) else {
        let mut parts = written.split('.');
        if let (Some(w), Some(n), Some(_), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
            && object(cfg, w, n).is_some()
            && !query::opens(cfg, &written)
        {
            return Err(query::unknown_form(&asked.shown, asked.by_id || batch));
        }
        return Ok(Choice {
            body: as_written(&asked),
            role: None,
            values: Vec::new(),
        });
    };
    let Some(kind) = appobj::model::ObjKind::of_md(o.kind) else {
        return Ok(NONE);
    };
    let (Some(app_arc), Some(obj)) = (app.arc(), app.model().find(kind, &o.name)) else {
        return Ok(NONE);
    };
    let (_, ru, en) = ROLES
        .iter()
        .find(|r| r.0 == n && n != 255)
        .copied()
        .unwrap_or((n, "", ""));
    let mut given: Vec<Given> = Vec::new();
    let mut failed: Option<QueryError> = None;
    let outcome = {
        let mut params = |ex: &mut Execution| -> CallResult<Value> {
            let s = ex.construct_by_name("Структура", &mut [])?;
            let mut order: Vec<usize> = (0..asked.params.len()).collect();
            order.sort_by(|a, b| asked.params[*a].0.cmp(&asked.params[*b].0));
            for i in order {
                let (name, raw) = &asked.params[i];
                let v = match query::asked_value(ex, &asked, i) {
                    Ok(v) => v,
                    Err(e) => {
                        failed = Some(e);
                        return Ok(Value::Undefined);
                    }
                };
                given.push(snapshot(name, &v, raw.clone()));
                ex.call_method(
                    &s,
                    "Вставить",
                    &mut [Arg::Val(Value::from(name.as_str())), Arg::Val(v)],
                    false,
                )
                .map_err(CallError::Exc)?;
            }
            Ok(s)
        };
        choose(ex, &app_arc, obj, (ru, en), &mut params)
    };
    if let Some(e) = failed {
        return Err(e);
    }
    let (choice, params) = match outcome {
        Ok(None) => {
            return Ok(Choice {
                body: as_written(&asked),
                role: None,
                values: Vec::new(),
            });
        }
        Ok(Some(x)) => x,
        Err(e) => {
            let e = ex.call_error(e);
            return Err(match &e {
                Exception::Catchable(i) if i.cause.is_some() => {
                    QueryError::Raised(handler_raised(&e))
                }
                _ => QueryError::Code(exc_text(&e)),
            });
        }
    };
    let left = bsl_stdlib::structure_fields(&params).unwrap_or_default();
    let chosen = match choice {
        FormChoice::Standard => None,
        FormChoice::Chosen(name) => {
            let name = name
                .map(|n| canonical(cfg, &n))
                .filter(|n| query::names_form(cfg, n));
            Some(name.ok_or_else(|| query::unknown_form(&asked.shown, asked.by_id || batch))?)
        }
    };
    let mut prms = String::new();
    let mut values: Vec<(String, Value)> = Vec::new();
    let mut same = true;
    let mut write = |ex: &mut Execution, name: &str, v: &Value, was: Option<&Given>| {
        if let Some(w) = was
            && unchanged(ex, v, w)
            && let Some(raw) = &w.raw
        {
            prms.push_str(raw);
            return Ok(());
        }
        same = false;
        let mut xml = String::new();
        if element(ex, "val", v, name, &mut xml).is_err() {
            values.push((name.to_string(), v.clone()));
            return Ok(());
        }
        prms.push_str("<prm><name>");
        super::xml::escape_text(name, &mut prms);
        prms.push_str(&format!("</name>{xml}</prm>"));
        Ok::<(), QueryError>(())
    };
    if chosen.is_some() {
        for (name, v) in &left {
            let was = given.iter().find(|g| crate::names::same(&g.name, name));
            write(ex, name, v, was)?;
        }
    } else {
        for g in given.iter().filter(|g| g.raw.is_some()) {
            write(ex, &g.name, &g.value, Some(g))?;
        }
    }
    let Some(form) = chosen else {
        return Ok(Choice {
            body: if same {
                as_written(&asked)
            } else {
                let form = (written != asked.key).then_some(written.as_str());
                Some(query::rewritten(&asked, form, &prms))
            },
            role: None,
            values,
        });
    };
    let to_role = role_of(cfg, &form);
    let role = (!batch).then(|| Role {
        id: format!("urn:form:md:{n}:{}", o.id),
        names: [
            format!("{}.{}.{en}", kind.name(Lang::En), o.name),
            format!("{}.{}.{ru}", kind.name(Lang::Ru), o.name),
        ],
    });
    let itself = to_role.is_some_and(|(o2, n2)| o2.id == o.id && n2 == n);
    Ok(Choice {
        body: Some(query::rewritten(&asked, Some(&form), &prms)),
        role: role.filter(|_| !itself),
        values,
    })
}
