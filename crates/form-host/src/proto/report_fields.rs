use md_model::{ChildTag, Configuration, MdKind, MdObject, TypeDescription, Value as MdValue};

use super::dcs::{
    Field, FieldUse, Kind, answer, kind_of, quick_choice, quick_choice_refs, ref_object,
    write_field,
};
use super::query::QueryError;

fn unobserved(what: impl Into<String>) -> QueryError {
    QueryError::Unobserved(format!("getChildFields of a report: {}", what.into()))
}

fn kid<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

fn kid_text<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
    kid(n, name).and_then(|c| c.text()).unwrap_or("")
}

pub(crate) fn report_of<'c>(cfg: &'c Configuration, body: &[u8]) -> Option<&'c MdObject> {
    let text = std::str::from_utf8(body).ok()?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    let ty = kid_text(doc.root_element(), "reportObjectType");
    if ty.is_empty() {
        return None;
    }
    cfg.objects.iter().find(|o| {
        o.kind == MdKind::Report
            && o.generated_types
                .iter()
                .any(|g| g.category == "Object" && g.type_id.to_string().eq_ignore_ascii_case(ty))
    })
}

pub(crate) fn title_text(n: roxmltree::Node) -> Option<String> {
    let item = n
        .children()
        .filter(|c| c.tag_name().name() == "item")
        .find(|i| {
            i.children()
                .any(|l| l.tag_name().name() == "lang" && l.text() == Some("ru"))
        });
    match item {
        Some(i) => kid(i, "content").and_then(|c| c.text()).map(str::to_string),
        None => n.text().map(str::to_string),
    }
    .filter(|t| !t.trim().is_empty())
}

pub(crate) fn title_of_name(name: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_lowercase();
        out.push(c);
    }
    out
}

fn tokens(q: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = q.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_alphanumeric() || c == '_' || c == '&' {
            cur.push(c);
            continue;
        }
        if c == '.'
            && !cur.is_empty()
            && cur.chars().all(|d| d.is_ascii_digit())
            && chars.peek().is_some_and(char::is_ascii_digit)
        {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        match c {
            '"' => {
                let mut lit = String::from('"');
                while let Some(d) = chars.next() {
                    lit.push(d);
                    if d == '"' {
                        if chars.peek() == Some(&'"') {
                            lit.push('"');
                            chars.next();
                        } else {
                            break;
                        }
                    }
                }
                out.push(lit);
            }
            '/' if chars.peek() == Some(&'/') => {
                for d in chars.by_ref() {
                    if d == '\n' {
                        break;
                    }
                }
            }
            '<' if matches!(chars.peek(), Some('=') | Some('>')) => {
                let d = chars.next().unwrap_or_default();
                out.push(format!("<{d}"));
            }
            '>' if chars.peek() == Some(&'=') => {
                chars.next();
                out.push(">=".to_string());
            }
            c if c.is_whitespace() => {}
            c => out.push(c.to_string()),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn is(t: &str, word: &str) -> bool {
    bsl_prim::fold_name(t) == bsl_prim::fold_name(word)
}

struct Source<'c> {
    alias: String,
    object: &'c MdObject,
    table: Option<String>,
}

fn sources<'c>(cfg: &'c Configuration, t: &[String]) -> Result<Vec<Source<'c>>, QueryError> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < t.len() {
        let after_from_join = i > 0
            && (is(&t[i - 1], "ИЗ")
                || is(&t[i - 1], "FROM")
                || is(&t[i - 1], "СОЕДИНЕНИЕ")
                || is(&t[i - 1], "JOIN")
                || t[i - 1] == ",");
        if !after_from_join {
            i += 1;
            continue;
        }
        let kind = match t[i].as_str() {
            w if is(w, "Справочник") || is(w, "Catalog") => MdKind::Catalog,
            w if is(w, "Документ") || is(w, "Document") => MdKind::Document,
            w if is(w, "Перечисление") || is(w, "Enum") => MdKind::Enum,
            w if is(w, "ПланВидовХарактеристик") || is(w, "ChartOfCharacteristicTypes") => {
                MdKind::ChartOfCharacteristicTypes
            }
            w if is(w, "ПланСчетов") || is(w, "ChartOfAccounts") => {
                MdKind::ChartOfAccounts
            }
            w if is(w, "ПланВидовРасчета") || is(w, "ChartOfCalculationTypes") => {
                MdKind::ChartOfCalculationTypes
            }
            w if is(w, "ПланОбмена") || is(w, "ExchangePlan") => MdKind::ExchangePlan,
            w if is(w, "БизнесПроцесс") || is(w, "BusinessProcess") => {
                MdKind::BusinessProcess
            }
            w if is(w, "Задача") || is(w, "Task") => MdKind::Task,
            w if is(w, "ЖурналДокументов") || is(w, "DocumentJournal") => {
                MdKind::DocumentJournal
            }
            w if is(w, "РегистрНакопления") || is(w, "AccumulationRegister") => {
                MdKind::AccumulationRegister
            }
            w if is(w, "РегистрСведений") || is(w, "InformationRegister") => {
                MdKind::InformationRegister
            }
            w if is(w, "РегистрБухгалтерии") || is(w, "AccountingRegister") => {
                MdKind::AccountingRegister
            }
            w if is(w, "РегистрРасчета") || is(w, "CalculationRegister") => {
                MdKind::CalculationRegister
            }
            _ => {
                i += 1;
                continue;
            }
        };
        if t[i + 1] != "." {
            i += 1;
            continue;
        }
        let name = &t[i + 2];
        let object = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind && is(&o.name, name))
            .ok_or_else(|| unobserved(format!("the source {} {name}", t[i])))?;
        let mut j = i + 3;
        let mut table = None;
        if t.get(j).map(String::as_str) == Some(".") {
            table = t.get(j + 1).cloned();
            j += 2;
            if t.get(j).map(String::as_str) == Some("(") {
                let mut depth = 0;
                while j < t.len() {
                    match t[j].as_str() {
                        "(" => depth += 1,
                        ")" => {
                            depth -= 1;
                            if depth == 0 {
                                j += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    j += 1;
                }
            }
        }
        let alias = if t.get(j).is_some_and(|w| is(w, "КАК") || is(w, "AS")) {
            let a = t
                .get(j + 1)
                .cloned()
                .ok_or_else(|| unobserved("a source without an alias"))?;
            j += 2;
            a
        } else if let Some(tb) = &table {
            format!("{name}{tb}")
        } else {
            name.clone()
        };
        out.push(Source {
            alias,
            object,
            table,
        });
        i = j;
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ColExpr {
    Path(Vec<String>),
    Expr(Vec<String>),
}

fn split_top_level_commas(slice: &[String]) -> Vec<&[String]> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    for (idx, tok) in slice.iter().enumerate() {
        match tok.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            "," if depth == 0 => {
                out.push(&slice[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    if start <= slice.len() {
        out.push(&slice[start..]);
    }
    out
}

fn parse_dotted_path(expr: &[String]) -> Option<Vec<String>> {
    if expr.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for (k, w) in expr.iter().enumerate() {
        match (k % 2, w.as_str()) {
            (1, ".") => {}
            (0, w) if w != "." && w.chars().all(|c| c.is_alphanumeric() || c == '_') => {
                parts.push(w.to_string())
            }
            _ => return None,
        }
    }
    (parts.len() >= 2).then_some(parts)
}

type SourceName<'a> = (&'a str, bool);

fn source_names<'a>(sources: &'a [Source<'_>]) -> Vec<SourceName<'a>> {
    sources
        .iter()
        .map(|s| {
            let tabular = s
                .table
                .as_deref()
                .is_some_and(|t| child(s.object, ChildTag::TabularSection, t).is_some());
            (s.alias.as_str(), tabular)
        })
        .collect()
}

fn path_name(parts: &[String], srcs: &[SourceName]) -> String {
    let source = srcs.iter().find(|(a, _)| is(a, &parts[0]));
    let mut rest = if parts.len() > 1 && source.is_some() {
        &parts[1..]
    } else {
        parts
    };
    if source.is_some_and(|(_, tabular)| *tabular)
        && rest.len() > 1
        && (is(&rest[0], "Ссылка") || is(&rest[0], "Ref"))
    {
        rest = &rest[1..];
    }
    rest.concat()
}

#[derive(Default)]
struct ColNames {
    seen: Vec<String>,
    unnamed: u32,
}

impl ColNames {
    fn taken(&self, name: &str) -> bool {
        self.seen.iter().any(|n| is(n, name))
    }

    fn derived(&mut self, name: &str) -> String {
        let mut cand = name.to_string();
        let mut n = 0u32;
        while self.taken(&cand) {
            n += 1;
            cand = format!("{name}{n}");
        }
        self.seen.push(cand.clone());
        cand
    }

    fn unnamed(&mut self) -> String {
        loop {
            self.unnamed += 1;
            let cand = format!("Поле{}", self.unnamed);
            if !self.taken(&cand) {
                self.seen.push(cand.clone());
                return cand;
            }
        }
    }
}

fn aggregate_path(expr: &[String]) -> Option<Vec<String>> {
    const AGGREGATES: [&str; 10] = [
        "СУММА",
        "КОЛИЧЕСТВО",
        "МАКСИМУМ",
        "МИНИМУМ",
        "СРЕДНЕЕ",
        "SUM",
        "COUNT",
        "MAX",
        "MIN",
        "AVG",
    ];
    let [f, open, inner @ .., close] = expr else {
        return None;
    };
    if !AGGREGATES.iter().any(|a| is(a, f)) || open != "(" || close != ")" {
        return None;
    }
    let inner = match inner {
        [d, rest @ ..] if is(d, "РАЗЛИЧНЫЕ") || is(d, "DISTINCT") => rest,
        _ => inner,
    };
    parse_dotted_path(inner)
}

fn parse_select_list(
    mut slice: &[String],
    srcs: &[SourceName],
) -> Result<Vec<(String, ColExpr)>, QueryError> {
    loop {
        match slice.first().map(String::as_str) {
            Some(w)
                if is(w, "РАЗЛИЧНЫЕ")
                    || is(w, "DISTINCT")
                    || is(w, "РАЗРЕШЕННЫЕ")
                    || is(w, "ALLOWED") =>
            {
                slice = &slice[1..];
            }
            Some(w) if (is(w, "ПЕРВЫЕ") || is(w, "TOP")) && slice.len() >= 2 => {
                slice = &slice[2..];
            }
            _ => break,
        }
    }
    let items: Vec<(&[String], Option<&String>)> = split_top_level_commas(slice)
        .into_iter()
        .filter(|item| !item.is_empty())
        .map(|item| {
            if item.len() >= 3
                && (is(&item[item.len() - 2], "КАК") || is(&item[item.len() - 2], "AS"))
            {
                (&item[..item.len() - 2], Some(&item[item.len() - 1]))
            } else {
                (item, None)
            }
        })
        .collect();
    let mut names = ColNames::default();
    names
        .seen
        .extend(items.iter().filter_map(|(_, a)| a.map(String::clone)));
    let mut out = Vec::new();
    for (expr_slice, alias) in items {
        let path = parse_dotted_path(expr_slice);
        let name = match (alias, &path, expr_slice) {
            (Some(a), _, _) => a.clone(),
            (None, Some(parts), _) => names.derived(&path_name(parts, srcs)),
            (None, None, [w]) if w.starts_with('&') && w.len() > 1 => names.derived(&w[1..]),
            (None, None, [w]) if w.chars().all(|c| c.is_alphanumeric() || c == '_') => {
                names.derived(w)
            }
            (None, None, _) => match aggregate_path(expr_slice) {
                Some(parts) => names.derived(&path_name(&parts, srcs)),
                None => names.unnamed(),
            },
        };
        if let Some(parts) = path {
            out.push((name, ColExpr::Path(parts)));
            continue;
        }
        if expr_slice.len() >= 5
            && expr_slice[expr_slice.len() - 1] == ")"
            && let Some(open_at) = expr_slice.iter().position(|w| w == "(")
            && open_at >= 2
            && expr_slice[open_at - 1] == "."
            && let Some(parts) = parse_dotted_path(&expr_slice[..open_at - 1])
        {
            out.push((name, ColExpr::Path(parts)));
            continue;
        }
        if expr_slice.len() >= 4
            && (is(&expr_slice[0], "МАКСИМУМ")
                || is(&expr_slice[0], "МИНИМУМ")
                || is(&expr_slice[0], "MAX")
                || is(&expr_slice[0], "MIN"))
            && expr_slice[1] == "("
            && expr_slice[expr_slice.len() - 1] == ")"
            && let Some(parts) = parse_dotted_path(&expr_slice[2..expr_slice.len() - 1])
        {
            out.push((name, ColExpr::Path(parts)));
            continue;
        }
        out.push((name, ColExpr::Expr(expr_slice.to_vec())));
    }
    Ok(out)
}

fn columns(t: &[String], srcs: &[SourceName]) -> Result<Vec<(String, ColExpr)>, QueryError> {
    let start = t
        .iter()
        .position(|w| is(w, "ВЫБРАТЬ") || is(w, "SELECT"))
        .ok_or_else(|| unobserved("a query without ВЫБРАТЬ"))?;
    let mut depth = 0usize;
    let mut end = None;
    for (idx, w) in t.iter().enumerate().skip(start + 1) {
        match w.as_str() {
            "(" => depth += 1,
            ")" => depth = depth.saturating_sub(1),
            _ if depth == 0 && (is(w, "ИЗ") || is(w, "FROM")) => {
                end = Some(idx);
                break;
            }
            _ => {}
        }
    }
    let end = end.ok_or_else(|| unobserved("a query without ИЗ"))?;
    parse_select_list(&t[start + 1..end], srcs)
}

fn subquery_columns(t: &[String], srcs: &[SourceName]) -> Vec<(String, ColExpr)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < t.len() {
        if t[i] == "(" && (is(&t[i + 1], "ВЫБРАТЬ") || is(&t[i + 1], "SELECT")) {
            let start = i + 2;
            let mut depth = 1usize;
            let mut iz_pos = None;
            for (idx, w) in t.iter().enumerate().skip(start) {
                match w.as_str() {
                    "(" => depth += 1,
                    ")" => {
                        depth = depth.saturating_sub(1);
                        if depth == 0 {
                            break;
                        }
                    }
                    _ if depth == 1 && (is(w, "ИЗ") || is(w, "FROM")) => {
                        iz_pos = Some(idx);
                        break;
                    }
                    _ => {}
                }
            }
            if let Some(end) = iz_pos
                && let Ok(cols) = parse_select_list(&t[start..end], srcs)
            {
                out.extend(cols);
            }
        }
        i += 1;
    }
    out
}

#[derive(Clone, Debug, Default)]
struct ETy {
    num: Option<(u32, u32, bool)>,
    string: Option<(u32, bool)>,
    date: u8,
    boolean: bool,
    refs: Vec<String>,
    null: bool,
    uuid: bool,
    type_value: bool,
    undefined: bool,
    unknown: Option<String>,
}

impl ETy {
    fn num(digits: u32, fraction: u32, nonnegative: bool) -> Self {
        let digits = digits.min(64);
        let fraction = if digits == 0 { 0 } else { fraction.min(digits) };
        ETy {
            num: Some((digits, fraction, nonnegative)),
            ..Self::default()
        }
    }
    fn string(len: u32, fixed: bool) -> Self {
        ETy {
            string: Some((len, fixed && len > 0)),
            ..Self::default()
        }
    }
    fn date(mask: u8) -> Self {
        ETy {
            date: mask,
            ..Self::default()
        }
    }
    fn boolean() -> Self {
        ETy {
            boolean: true,
            ..Self::default()
        }
    }
    fn unknown(what: impl Into<String>) -> Self {
        ETy {
            unknown: Some(what.into()),
            ..Self::default()
        }
    }
    fn atoms(&self) -> usize {
        usize::from(self.num.is_some())
            + usize::from(self.string.is_some())
            + usize::from(self.date != 0)
            + usize::from(self.boolean)
            + self.refs.len()
            + usize::from(self.null)
            + usize::from(self.uuid)
            + usize::from(self.type_value)
            + usize::from(self.undefined)
    }
    fn is_empty(&self) -> bool {
        self.atoms() == 0 && self.unknown.is_none()
    }
    fn null_only(&self) -> bool {
        self.null && self.atoms() == 1 && self.unknown.is_none()
    }
    fn merge(&mut self, o: &ETy) {
        self.num = match (self.num, o.num) {
            (Some((d1, f1, n1)), Some((d2, f2, n2))) => Some(if d1 == 0 || d2 == 0 {
                (0, 0, n1 && n2)
            } else {
                let fraction = f1.max(f2);
                let digits = ((d1 - f1).max(d2 - f2) + fraction).min(64);
                (digits, fraction.min(digits), n1 && n2)
            }),
            (a, b) => a.or(b),
        };
        self.string = match (self.string, o.string) {
            (Some((l1, x1)), Some((l2, x2))) => {
                let len = if l1 == 0 || l2 == 0 { 0 } else { l1.max(l2) };
                Some((len, x1 && x2 && len > 0))
            }
            (a, b) => a.or(b),
        };
        self.date |= o.date;
        self.boolean |= o.boolean;
        for r in &o.refs {
            push_unique_ref(&mut self.refs, r.clone());
        }
        self.null |= o.null;
        self.uuid |= o.uuid;
        self.type_value |= o.type_value;
        self.undefined |= o.undefined;
        if self.unknown.is_none() {
            self.unknown.clone_from(&o.unknown);
        }
    }
    fn from_kind(k: Kind) -> Self {
        match k {
            Kind::Str(n) => Self::string(n, false),
            Kind::FixedStr(n) => Self::string(n, true),
            Kind::Num {
                digits,
                fraction,
                nonnegative,
            } => Self::num(digits, fraction, nonnegative),
            Kind::Date(f) => Self::date(match f {
                "Date" => 1,
                "Time" => 2,
                _ => 3,
            }),
            Kind::Bool => Self::boolean(),
            Kind::Ref(r) => ETy {
                refs: vec![r],
                ..Self::default()
            },
            Kind::Refs(rs) => ETy {
                refs: rs,
                ..Self::default()
            },
            Kind::RefOrFixedStr(r, n) => ETy {
                refs: vec![r],
                string: Some((n, true)),
                ..Self::default()
            },
            Kind::Mixed(m) if m.sets.is_empty() => ETy {
                num: m.number,
                string: m.string,
                date: match m.date {
                    None => 0,
                    Some("Date") => 1,
                    Some("Time") => 2,
                    Some(_) => 3,
                },
                boolean: m.types.iter().any(|t| t == "xs:boolean"),
                refs: m.refs().into_iter().map(str::to_string).collect(),
                ..Self::default()
            },
            Kind::Uuid => ETy {
                uuid: true,
                ..Self::default()
            },
            k => Self::unknown(format!("a field of the kind {k:?} in an expression")),
        }
    }
    fn from_typed(t: Result<Typed<'_>, QueryError>) -> Self {
        match t {
            Ok(Typed::Value(k, _, _)) => Self::from_kind(k),
            Ok(Typed::Storage) => Self::unknown("a value storage in an expression"),
            Err(e) => Self::unknown(error_text(&e)),
        }
    }
    fn into_kind(mut self, column: &str) -> Result<Kind, QueryError> {
        let refuse = |what: String| unobserved(format!("the column {column} of the query: {what}"));
        if let Some(u) = self.unknown.take() {
            return Err(refuse(u));
        }
        self.undefined = false;
        if self.null {
            return Err(refuse("a type with NULL".to_string()));
        }
        if self.type_value {
            return Err(refuse("the type Тип".to_string()));
        }
        let ETy {
            num,
            string,
            date,
            boolean,
            refs,
            uuid,
            ..
        } = self;
        let prims = usize::from(num.is_some())
            + usize::from(string.is_some())
            + usize::from(date != 0)
            + usize::from(boolean)
            + usize::from(uuid);
        match (prims, refs.len()) {
            (0, 0) => Err(refuse("an empty type".to_string())),
            (0, 1) => Ok(Kind::Ref(refs.into_iter().next().unwrap_or_default())),
            (0, _) => Ok(Kind::Refs(refs)),
            (1, 1) if matches!(string, Some((n, true)) if n > 0) => Ok(Kind::RefOrFixedStr(
                refs.into_iter().next().unwrap_or_default(),
                string.map_or(0, |(n, _)| n),
            )),
            (1, 0) => Ok(if let Some((digits, fraction, nonnegative)) = num {
                Kind::Num {
                    digits,
                    fraction,
                    nonnegative,
                }
            } else if let Some((n, fixed)) = string {
                if fixed {
                    Kind::FixedStr(n)
                } else {
                    Kind::Str(n)
                }
            } else if date != 0 {
                Kind::Date(match date {
                    1 => "Date",
                    2 => "Time",
                    _ => "DateTime",
                })
            } else if boolean {
                Kind::Bool
            } else {
                Kind::Uuid
            }),
            _ if uuid => Err(refuse(
                "a composite type with a unique identifier".to_string(),
            )),
            _ => {
                let of = |on: bool, t: &str| on.then(|| t.to_string());
                Ok(Kind::Mixed(Box::new(super::dcs::Mixed {
                    types: of(boolean, "xs:boolean")
                        .into_iter()
                        .chain(refs)
                        .chain(of(string.is_some(), "xs:string"))
                        .chain(of(date != 0, "xs:dateTime"))
                        .chain(of(num.is_some(), "xs:decimal"))
                        .collect(),
                    sets: Vec::new(),
                    number: num,
                    string,
                    date: match date {
                        0 => None,
                        1 => Some("Date"),
                        2 => Some("Time"),
                        _ => Some("DateTime"),
                    },
                })))
            }
        }
    }
}

fn error_text(e: &QueryError) -> String {
    match e {
        QueryError::Request(t)
        | QueryError::Unobserved(t)
        | QueryError::Code(t)
        | QueryError::Rows(t)
        | QueryError::Raised(t) => t.clone(),
        QueryError::Cancelled => "a cancel".to_string(),
    }
}

fn path_typed<'c>(
    cfg: &'c Configuration,
    sources: &[Source<'c>],
    parts: &[String],
) -> Result<Typed<'c>, QueryError> {
    let source = sources
        .iter()
        .find(|s| is(&s.alias, &parts[0]))
        .ok_or_else(|| unobserved(format!("the source {}", parts[0])))?;
    let is_register = matches!(
        source.object.kind,
        MdKind::AccumulationRegister
            | MdKind::InformationRegister
            | MdKind::AccountingRegister
            | MdKind::CalculationRegister
    );
    if let Some(ts_name) = source.table.as_deref()
        && let Some(ts) = child(source.object, ChildTag::TabularSection, ts_name)
    {
        Ok(tabular_section_path(cfg, source.object, ts, &parts[1..])?.typed)
    } else if !is_register && source.table.is_none() {
        Ok(object_path(cfg, source.object, &parts[1..])?.typed)
    } else if parts.len() > 2 {
        match register_field(cfg, source.object, source.table.as_deref(), &parts[1])? {
            Typed::Value(k, _, _) => Ok(deref_kind(cfg, &k, &parts[2..])?.typed),
            Typed::Storage => Err(unobserved(format!("the fields of {}", parts.join(".")))),
        }
    } else if parts.len() == 2 {
        register_field(cfg, source.object, source.table.as_deref(), &parts[1])
    } else {
        Err(unobserved(format!("the path {}", parts.join("."))))
    }
}

fn table_ref(cfg: &Configuration, kind: &str, name: &str) -> Option<String> {
    const KINDS: [(&str, &str, &str); 9] = [
        ("Справочник", "Catalog", "CatalogRef"),
        ("Документ", "Document", "DocumentRef"),
        ("Перечисление", "Enum", "EnumRef"),
        (
            "ПланВидовХарактеристик",
            "ChartOfCharacteristicTypes",
            "ChartOfCharacteristicTypesRef",
        ),
        ("ПланСчетов", "ChartOfAccounts", "ChartOfAccountsRef"),
        (
            "ПланВидовРасчета",
            "ChartOfCalculationTypes",
            "ChartOfCalculationTypesRef",
        ),
        ("ПланОбмена", "ExchangePlan", "ExchangePlanRef"),
        ("БизнесПроцесс", "BusinessProcess", "BusinessProcessRef"),
        ("Задача", "Task", "TaskRef"),
    ];
    let (_, _, prefix) = KINDS.iter().find(|(r, e, _)| is(kind, r) || is(kind, e))?;
    let o = ref_object(cfg, &format!("{prefix}.{name}"))?;
    Some(format!("{prefix}.{}", o.name))
}

fn compat_before_8_3_8(cfg: &Configuration) -> bool {
    let text = cfg
        .props
        .iter()
        .find(|p| p.name == "CompatibilityMode")
        .and_then(|p| match &p.value {
            MdValue::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .unwrap_or_default();
    let d: Vec<u32> = text
        .trim_start_matches("Version")
        .split('_')
        .filter_map(|p| p.parse().ok())
        .collect();
    !d.is_empty() && d.as_slice() < [8, 3, 8].as_slice()
}

fn schema_param_types(
    cfg: &Configuration,
    params: &[roxmltree::Node],
) -> Option<Vec<(String, ETy)>> {
    if compat_before_8_3_8(cfg) {
        return None;
    }
    let types = params
        .iter()
        .filter_map(|p| {
            let name = kid_text(*p, "name");
            let vt = kid(*p, "valueType")?;
            let mut acc: Option<ETy> = None;
            for ty in vt
                .children()
                .filter(|c| c.tag_name().name() == "Type")
                .filter_map(|c| c.text())
            {
                let local = ty.split_once(':').map_or(ty, |(_, l)| l);
                let one = match local {
                    "decimal" => {
                        let q = kid(vt, "NumberQualifiers");
                        let n = |tag: &str| {
                            q.map(|q| kid_text(q, tag))
                                .and_then(|t| t.parse::<u32>().ok())
                                .unwrap_or(0)
                        };
                        let nonnegative =
                            q.is_some_and(|q| kid_text(q, "AllowedSign") == "Nonnegative");
                        ETy::num(n("Digits"), n("FractionDigits"), nonnegative)
                    }
                    "string" => {
                        let q = kid(vt, "StringQualifiers");
                        let len = q
                            .map(|q| kid_text(q, "Length"))
                            .and_then(|t| t.parse::<u32>().ok())
                            .unwrap_or(0);
                        ETy::string(
                            len,
                            q.is_some_and(|q| kid_text(q, "AllowedLength") == "Fixed"),
                        )
                    }
                    "dateTime" => ETy::date(
                        match kid(vt, "DateQualifiers").map(|q| kid_text(q, "DateFractions")) {
                            Some("Date") => 1,
                            Some("Time") => 2,
                            _ => 3,
                        },
                    ),
                    "boolean" => ETy::boolean(),
                    l if l.contains("Ref.") => ETy {
                        refs: vec![l.to_string()],
                        ..ETy::default()
                    },
                    other => ETy::unknown(format!("the parameter {name} of the type {other}")),
                };
                match &mut acc {
                    None => acc = Some(one),
                    Some(a) if one.unknown.is_some() => *a = one,
                    Some(a) if a.unknown.is_none() => a.merge(&one),
                    Some(_) => {}
                }
            }
            acc.map(|t| (name.to_string(), t))
        })
        .collect();
    Some(types)
}

fn expr_kind(
    cfg: &Configuration,
    sources: &[Source<'_>],
    params: Option<&[(String, ETy)]>,
    toks: &[String],
    column: &str,
) -> Result<Kind, QueryError> {
    let mut p = ExprParser {
        cfg,
        sources,
        params,
        t: toks,
        i: 0,
        old_division: compat_before_8_3_8(cfg),
        depth: 0,
        too_deep: false,
    };
    let ty = p.or();
    if p.too_deep {
        return ETy::unknown("an expression nested too deep").into_kind(column);
    }
    if p.i < toks.len() {
        return Err(unobserved(format!(
            "the column {column} of the query: the expression after {}",
            toks[p.i]
        )));
    }
    ty.into_kind(column)
}

pub(super) const MAX_EXPRESSION_DEPTH: usize = 512;

struct ExprParser<'a, 'c> {
    cfg: &'c Configuration,
    sources: &'a [Source<'c>],
    params: Option<&'a [(String, ETy)]>,
    t: &'a [String],
    i: usize,
    old_division: bool,
    depth: usize,
    too_deep: bool,
}

impl<'a, 'c> ExprParser<'a, 'c> {
    fn peek(&self) -> Option<&str> {
        self.t.get(self.i).map(String::as_str)
    }
    fn peek_at(&self, k: usize) -> Option<&str> {
        self.t.get(self.i + k).map(String::as_str)
    }
    fn at(&self, ru: &str, en: &str) -> bool {
        self.peek().is_some_and(|w| is(w, ru) || is(w, en))
    }
    fn eat(&mut self, ru: &str, en: &str) -> bool {
        let yes = self.at(ru, en);
        if yes {
            self.i += 1;
        }
        yes
    }
    fn eat_sign(&mut self, s: &str) -> bool {
        let yes = self.peek() == Some(s);
        if yes {
            self.i += 1;
        }
        yes
    }
    fn skip_group(&mut self) {
        let mut depth = 0usize;
        let t = self.t;
        while let Some(w) = t.get(self.i) {
            self.i += 1;
            match w.as_str() {
                "(" => depth += 1,
                ")" => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    fn inner(&mut self, read: fn(&mut Self) -> ETy) -> ETy {
        if self.depth >= MAX_EXPRESSION_DEPTH {
            self.too_deep = true;
            return ETy::unknown("an expression nested too deep");
        }
        self.depth += 1;
        let ty = read(self);
        self.depth -= 1;
        ty
    }

    fn or(&mut self) -> ETy {
        let a = self.and();
        if !self.at("ИЛИ", "OR") {
            return a;
        }
        while self.eat("ИЛИ", "OR") {
            self.and();
        }
        ETy::boolean()
    }

    fn and(&mut self) -> ETy {
        let a = self.not();
        if !self.at("И", "AND") {
            return a;
        }
        while self.eat("И", "AND") {
            self.not();
        }
        ETy::boolean()
    }

    fn not(&mut self) -> ETy {
        if self.eat("НЕ", "NOT") {
            self.inner(Self::not);
            return ETy::boolean();
        }
        self.cmp()
    }

    fn cmp(&mut self) -> ETy {
        let a = self.add();
        if matches!(self.peek(), Some("=" | "<>" | "<" | ">" | "<=" | ">=")) {
            self.i += 1;
            self.add();
            return ETy::boolean();
        }
        let negated = self.at("НЕ", "NOT")
            && self.peek_at(1).is_some_and(|w| {
                ["В", "IN", "МЕЖДУ", "BETWEEN", "ПОДОБНО", "LIKE"]
                    .iter()
                    .any(|k| is(w, k))
            });
        if negated {
            self.i += 1;
        }
        if self.eat("В", "IN") {
            self.eat("ИЕРАРХИИ", "HIERARCHY");
            if self.peek() == Some("(") {
                self.skip_group();
            }
            return ETy::boolean();
        }
        if self.eat("МЕЖДУ", "BETWEEN") {
            self.add();
            self.eat("И", "AND");
            self.add();
            return ETy::boolean();
        }
        if self.eat("ПОДОБНО", "LIKE") {
            self.add();
            if self.eat("СПЕЦСИМВОЛ", "ESCAPE") {
                self.add();
            }
            return ETy::boolean();
        }
        if self.eat("ЕСТЬ", "IS") {
            self.eat("НЕ", "NOT");
            self.eat("NULL", "NULL");
            return ETy::boolean();
        }
        if self.eat("ССЫЛКА", "REFS") {
            while self
                .peek()
                .is_some_and(|w| w == "." || w.chars().all(|c| c.is_alphanumeric() || c == '_'))
                && !self.at("И", "AND")
                && !self.at("ИЛИ", "OR")
                && !self.at("ТОГДА", "THEN")
            {
                self.i += 1;
            }
            return ETy::boolean();
        }
        a
    }

    fn add(&mut self) -> ETy {
        let mut acc = self.mul();
        loop {
            if self.peek() == Some("+") {
                let mut operands = vec![acc];
                while self.eat_sign("+") {
                    operands.push(self.mul());
                }
                acc = plus(operands);
            } else if self.eat_sign("-") {
                self.mul();
                acc = minus(acc);
            } else {
                return acc;
            }
        }
    }

    fn mul(&mut self) -> ETy {
        let mut acc = self.unary();
        loop {
            if self.eat_sign("*") {
                self.unary();
                acc = ETy::num(0, 0, false);
            } else if self.eat_sign("/") {
                self.unary();
                acc = if self.old_division {
                    minus(acc)
                } else {
                    ETy::num(0, 0, false)
                };
            } else {
                return acc;
            }
        }
    }

    fn unary(&mut self) -> ETy {
        if self.eat_sign("-") {
            let a = self.inner(Self::unary);
            if a.is_empty() {
                return a;
            }
            return ETy::num(0, 0, false);
        }
        let a = self.primary();
        self.deref(a)
    }

    fn deref(&mut self, a: ETy) -> ETy {
        let mut names = Vec::new();
        while self.peek() == Some(".")
            && self
                .peek_at(1)
                .is_some_and(|w| w.chars().all(|c| c.is_alphanumeric() || c == '_'))
        {
            names.push(self.t[self.i + 1].clone());
            self.i += 2;
        }
        if names.is_empty() {
            return a;
        }
        if a.unknown.is_some() {
            return a;
        }
        let kind = match a.refs.as_slice() {
            [] => return ETy::unknown(format!("the field {} of a value", names.join("."))),
            [r] => Kind::Ref(r.clone()),
            rs => Kind::Refs(rs.to_vec()),
        };
        ETy::from_typed(deref_kind(self.cfg, &kind, &names).map(|r| r.typed))
    }

    fn args(&mut self) -> Vec<&'a [String]> {
        let t = self.t;
        let start = self.i + 1;
        self.skip_group();
        let end = self.i.saturating_sub(1).max(start);
        let inner = &t[start..end];
        if inner.is_empty() {
            Vec::new()
        } else {
            split_top_level_commas(inner)
        }
    }

    fn sub(&self, toks: &'a [String]) -> ETy {
        let mut p = ExprParser {
            cfg: self.cfg,
            sources: self.sources,
            params: self.params,
            t: toks,
            i: 0,
            old_division: self.old_division,
            depth: self.depth,
            too_deep: false,
        };
        let ty = p.inner(Self::or);
        if p.too_deep {
            return ETy::unknown("an expression nested too deep");
        }
        if p.i < toks.len() {
            return ETy::unknown(format!("the expression after {}", toks[p.i]));
        }
        ty
    }

    fn primary(&mut self) -> ETy {
        let Some(w) = self.peek().map(str::to_string) else {
            return ETy::unknown("an expression without an operand");
        };
        if let Some(body) = w.strip_prefix('"') {
            self.i += 1;
            let len = body
                .strip_suffix('"')
                .unwrap_or(body)
                .replace("\"\"", "\"")
                .chars()
                .count() as u32;
            return ETy::string(
                if len <= 1 {
                    1
                } else if len <= 1024 {
                    len
                } else {
                    0
                },
                false,
            );
        }
        if w.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            self.i += 1;
            return ETy::num(0, 0, false);
        }
        if let Some(name) = w.strip_prefix('&') {
            self.i += 1;
            let Some(params) = self.params else {
                return ETy::unknown(format!(
                    "the parameter {w} at the compatibility before 8.3.8"
                ));
            };
            return params
                .iter()
                .find(|(n, _)| is(n, name))
                .map(|(_, t)| t.clone())
                .unwrap_or_default();
        }
        if w == "(" {
            if self
                .peek_at(1)
                .is_some_and(|n| is(n, "ВЫБРАТЬ") || is(n, "SELECT"))
            {
                self.skip_group();
                return ETy::unknown("a subquery");
            }
            self.i += 1;
            let a = self.inner(Self::or);
            if !self.eat_sign(")") {
                return ETy::unknown("an unclosed parenthesis");
            }
            return a;
        }
        if is(&w, "ИСТИНА") || is(&w, "TRUE") || is(&w, "ЛОЖЬ") || is(&w, "FALSE") {
            self.i += 1;
            return ETy::boolean();
        }
        if is(&w, "NULL") {
            self.i += 1;
            return ETy {
                null: true,
                ..ETy::default()
            };
        }
        if is(&w, "НЕОПРЕДЕЛЕНО") || is(&w, "UNDEFINED") {
            self.i += 1;
            return ETy {
                undefined: true,
                ..ETy::default()
            };
        }
        if is(&w, "ВЫБОР") || is(&w, "CASE") {
            self.i += 1;
            return self.case();
        }
        if !w.chars().all(|c| c.is_alphanumeric() || c == '_') {
            self.i += 1;
            return ETy::unknown(format!("the sign {w}"));
        }
        if self.peek_at(1) == Some("(") {
            self.i += 1;
            return self.call(&w);
        }
        let mut parts = vec![w.clone()];
        self.i += 1;
        if !self.sources.iter().any(|s| is(&s.alias, &w)) {
            return ETy::unknown(format!("the name {w}"));
        }
        while self.peek() == Some(".")
            && self
                .peek_at(1)
                .is_some_and(|n| n.chars().all(|c| c.is_alphanumeric() || c == '_'))
        {
            parts.push(self.t[self.i + 1].clone());
            self.i += 2;
        }
        if parts.len() < 2 {
            return ETy::unknown(format!("the source {w} as a value"));
        }
        ETy::from_typed(path_typed(self.cfg, self.sources, &parts))
    }

    fn case(&mut self) -> ETy {
        if !self.at("КОГДА", "WHEN") {
            let operand = self.inner(Self::or);
            if let Some(u) = operand.unknown {
                return ETy::unknown(u);
            }
        }
        let mut thens = Vec::new();
        while self.eat("КОГДА", "WHEN") {
            self.inner(Self::or);
            if !self.eat("ТОГДА", "THEN") {
                return ETy::unknown("ВЫБОР without ТОГДА");
            }
            thens.push(self.inner(Self::or));
        }
        let otherwise = if self.eat("ИНАЧЕ", "ELSE") {
            Some(self.inner(Self::or))
        } else {
            None
        };
        if !self.eat("КОНЕЦ", "END") || thens.is_empty() {
            return ETy::unknown("ВЫБОР without КОНЕЦ");
        }
        let (mut acc, rest) = match otherwise {
            Some(e) if !e.null_only() => (e, &thens[..]),
            _ => {
                let k = thens
                    .iter()
                    .position(|t| !t.null_only())
                    .unwrap_or(thens.len() - 1);
                (thens[k].clone(), &thens[k + 1..])
            }
        };
        let mut any_empty = acc.is_empty();
        for b in rest {
            acc.merge(b);
            any_empty |= b.is_empty();
        }
        if any_empty && acc.atoms() == 1 {
            acc.undefined = true;
        }
        acc
    }

    fn call(&mut self, name: &str) -> ETy {
        let f = |ru: &str, en: &str| is(name, ru) || is(name, en);
        if f("СУММА", "SUM") || f("СРЕДНЕЕ", "AVG") {
            self.skip_group();
            return ETy::num(0, 0, false);
        }
        if f("КОЛИЧЕСТВО", "COUNT") {
            self.skip_group();
            return ETy::num(0, 0, true);
        }
        let args = self.args();
        let n = args.len();
        let arg = |k: usize| -> ETy {
            args.get(k).map_or_else(
                || ETy::unknown(format!("{name} without an argument")),
                |a| {
                    let a = match a.first() {
                        Some(w) if is(w, "РАЗЛИЧНЫЕ") || is(w, "DISTINCT") => &a[1..],
                        _ => a,
                    };
                    self.sub(a)
                },
            )
        };
        let unit = |k: usize| -> Option<String> {
            match args.get(k) {
                Some([w]) => Some(w.clone()),
                _ => None,
            }
        };
        let int_literal = |k: usize| -> Option<i64> {
            match args.get(k)? {
                [w] => w.parse().ok(),
                [m, w] if m == "-" => w.parse::<i64>().ok().map(|v| -v),
                _ => None,
            }
        };
        let digits = |a: &ETy| a.num.unwrap_or((0, 0, false));
        if f("МАКСИМУМ", "MAX") || f("МИНИМУМ", "MIN") {
            return arg(0);
        }
        if f("РАЗНОСТЬДАТ", "DATEDIFF")
            || f("ДЛИНАСТРОКИ", "STRINGLENGTH")
            || f("СТРНАЙТИ", "STRFIND")
            || f("РАЗМЕРХРАНИМЫХДАННЫХ", "STOREDDATASIZE")
        {
            return ETy::num(12, 0, false);
        }
        if f("НАЧАЛОПЕРИОДА", "BEGINOFPERIOD") {
            let short = unit(1).is_some_and(|u| {
                ["СЕКУНДА", "SECOND", "МИНУТА", "MINUTE", "ЧАС", "HOUR"]
                    .iter()
                    .any(|k| is(&u, k))
            });
            return ETy::date(if short { 3 } else { 1 });
        }
        if f("КОНЕЦПЕРИОДА", "ENDOFPERIOD") || f("ДОБАВИТЬКДАТЕ", "DATEADD")
        {
            return ETy::date(3);
        }
        for (ru, en, d) in [
            ("ГОД", "YEAR", 4),
            ("ДЕНЬГОДА", "DAYOFYEAR", 3),
            ("МЕСЯЦ", "MONTH", 2),
            ("ДЕНЬ", "DAY", 2),
            ("НЕДЕЛЯ", "WEEK", 2),
            ("ЧАС", "HOUR", 2),
            ("МИНУТА", "MINUTE", 2),
            ("СЕКУНДА", "SECOND", 2),
            ("КВАРТАЛ", "QUARTER", 1),
            ("ДЕНЬНЕДЕЛИ", "WEEKDAY", 1),
        ] {
            if f(ru, en) {
                return ETy::num(d, 0, true);
            }
        }
        if f("ДАТАВРЕМЯ", "DATETIME") {
            return ETy::date(if n == 6 { 3 } else { 1 });
        }
        if f("ПОДСТРОКА", "SUBSTRING") {
            return match int_literal(2) {
                Some(len) if len >= 1 => ETy::string(len.min(i64::from(u32::MAX)) as u32, false),
                Some(_) => arg(0),
                None if args
                    .get(2)
                    .is_some_and(|a| a.iter().any(|w| w.starts_with('&'))) =>
                {
                    ETy::unknown("ПОДСТРОКА of a length given by a parameter")
                }
                None => ETy::string(0, false),
            };
        }
        if f("ЛЕВ", "LEFT") || f("ПРАВ", "RIGHT") {
            let s = arg(0);
            if s.unknown.is_some() {
                return s;
            }
            return match s.num {
                Some((d, _, _)) if d > 0 => ETy::unknown(format!("{name} of a number")),
                _ => ETy::string(0, false),
            };
        }
        if f("ВРЕГ", "UPPER")
            || f("НРЕГ", "LOWER")
            || f("СОКРЛ", "TRIML")
            || f("СОКРП", "TRIMR")
            || f("СОКРЛП", "TRIMALL")
        {
            return arg(0);
        }
        if f("СТРЗАМЕНИТЬ", "STRREPLACE") {
            let (s, fnd, r) = (arg(0), arg(1), arg(2));
            for a in [&s, &fnd, &r] {
                if a.unknown.is_some() {
                    return a.clone();
                }
            }
            let (Some((l, _)), Some((fl, _)), Some((rl, _))) = (s.string, fnd.string, r.string)
            else {
                return ETy::unknown("СТРЗАМЕНИТЬ not of strings");
            };
            let constant = matches!(args.get(1), Some([w]) if w.starts_with('"'));
            let len = if l == 0 || rl == 0 {
                0
            } else if !constant {
                l.saturating_mul(rl)
            } else if fl == 0 {
                l
            } else {
                let v = l
                    .div_ceil(fl)
                    .saturating_mul(rl.saturating_sub(fl))
                    .saturating_add(l);
                if rl > fl { v } else { l }
            };
            return ETy::string(if len > 1024 { 0 } else { len }, false);
        }
        if f("ОКР", "ROUND") {
            let x = arg(0);
            let (d, fr, _) = digits(&x);
            if x.unknown.is_some() || d == 0 {
                return x;
            }
            let p = int_literal(1).filter(|v| *v > 0).unwrap_or(0);
            return ETy::num(d, (p.min(i64::from(fr))) as u32, false);
        }
        if f("ЦЕЛ", "INT") {
            let x = arg(0);
            let (d, fr, _) = digits(&x);
            if x.unknown.is_some() || d == 0 {
                return x;
            }
            return ETy::num(d - fr, 0, false);
        }
        if f("SQRT", "SQRT") {
            let x = arg(0);
            let (d, fr, _) = digits(&x);
            if x.unknown.is_some() || d == 0 {
                return x;
            }
            let fr2 = if fr < 9 { (fr + 6).min(9) } else { fr };
            return ETy::num(d - fr + fr2, fr2, false);
        }
        if f("POW", "POW") {
            let x = arg(0);
            if x.unknown.is_some() {
                return x;
            }
            let (_, fr, _) = digits(&x);
            let fr2 = if fr < 9 { (fr + 6).min(9) } else { fr };
            return ETy::num(38, fr2, false);
        }
        if f("EXP", "EXP") {
            return ETy::num(38, 9, false);
        }
        if f("LOG", "LOG") || f("LOG10", "LOG10") {
            return ETy::num(12, 9, false);
        }
        if ["SIN", "COS", "TAN", "ASIN", "ACOS", "ATAN"]
            .iter()
            .any(|k| f(k, k))
        {
            return ETy::num(10, 9, false);
        }
        if f("ЕСТЬNULL", "ISNULL") {
            let (a, b) = (arg(0), arg(1));
            if a.null_only() {
                return b;
            }
            let mut acc = a;
            let any_empty = acc.is_empty() || b.is_empty();
            acc.merge(&b);
            if any_empty && acc.atoms() == 1 {
                acc.undefined = true;
            }
            return acc;
        }
        if f("ПРЕДСТАВЛЕНИЕ", "PRESENTATION") {
            return ETy::string(0, false);
        }
        if f("ТИПЗНАЧЕНИЯ", "VALUETYPE") || f("ТИП", "TYPE") {
            return ETy {
                type_value: true,
                ..ETy::default()
            };
        }
        if f("УНИКАЛЬНЫЙИДЕНТИФИКАТОР", "UUID") {
            return ETy {
                uuid: true,
                ..ETy::default()
            };
        }
        if f("АВТОНОМЕРЗАПИСИ", "RECORDAUTONUMBER") {
            return ETy::num(0, 0, false);
        }
        if f("СГРУППИРОВАНОПО", "GROUPEDBY") {
            return ETy::boolean();
        }
        if f("ЗНАЧЕНИЕ", "VALUE") {
            return match args.first() {
                Some([k, d1, o, d2, _item]) if d1 == "." && d2 == "." => {
                    self.cfg_ref(k, o).map_or_else(
                        || ETy::unknown(format!("ЗНАЧЕНИЕ({k}.{o}…)")),
                        |r| ETy {
                            refs: vec![r],
                            ..ETy::default()
                        },
                    )
                }
                _ => ETy::unknown("ЗНАЧЕНИЕ of a value that is not a reference"),
            };
        }
        if f("ВЫРАЗИТЬ", "CAST") {
            let Some(a) = args.first() else {
                return ETy::unknown("ВЫРАЗИТЬ without an argument");
            };
            let Some(k) = a.iter().rposition(|w| is(w, "КАК") || is(w, "AS")) else {
                return ETy::unknown("ВЫРАЗИТЬ without КАК");
            };
            return match &a[k + 1..] {
                [w, ..] if is(w, "ЧИСЛО") || is(w, "NUMBER") => ETy::num(0, 0, false),
                [w] if is(w, "СТРОКА") || is(w, "STRING") => ETy::string(0, false),
                [w, o, len, c] if (is(w, "СТРОКА") || is(w, "STRING")) && o == "(" && c == ")" => {
                    len.parse().map_or_else(
                        |_| ETy::unknown(format!("ВЫРАЗИТЬ КАК СТРОКА({len})")),
                        |n| ETy::string(n, false),
                    )
                }
                [w] if is(w, "ДАТА") || is(w, "DATE") => ETy::date(3),
                [w] if is(w, "БУЛЕВО") || is(w, "BOOLEAN") => ETy::boolean(),
                [kind, d, o] if d == "." => self.cfg_ref(kind, o).map_or_else(
                    || ETy::unknown(format!("ВЫРАЗИТЬ КАК {kind}.{o}")),
                    |r| ETy {
                        refs: vec![r],
                        ..ETy::default()
                    },
                ),
                rest => ETy::unknown(format!("ВЫРАЗИТЬ КАК {}", rest.join(""))),
            };
        }
        ETy::unknown(format!("the function {name}"))
    }

    fn cfg_ref(&self, kind: &str, name: &str) -> Option<String> {
        table_ref(self.cfg, kind, name)
    }
}

fn plus(operands: Vec<ETy>) -> ETy {
    let mut acc: Option<ETy> = None;
    let mut last = ETy::default();
    for mut o in operands {
        if o.unknown.is_some() {
            return o;
        }
        last = o.clone();
        o.null = false;
        o.undefined = false;
        if o.atoms() == 0 {
            continue;
        }
        acc = Some(match acc {
            None => o,
            Some(a) => match (a.string, o.string, a.num.is_some() && o.num.is_some()) {
                (Some((l1, x1)), Some((l2, x2)), _) if a.atoms() == 1 && o.atoms() == 1 => {
                    let len = if l1 == 0 || l2 == 0 {
                        0
                    } else {
                        l1.saturating_add(l2)
                    };
                    ETy::string(len, x1 && x2)
                }
                (None, None, true) if a.atoms() == 1 && o.atoms() == 1 => ETy::num(0, 0, false),
                _ => return ETy::unknown("+ of operands of different types"),
            },
        });
    }
    acc.unwrap_or(last)
}

fn minus(mut a: ETy) -> ETy {
    if a.num.is_some() {
        a.num = Some((0, 0, false));
    }
    a
}

enum Typed<'c> {
    Value(Kind, Option<&'c md_model::Child>, bool),
    Storage,
}

fn child<'c>(o: &'c MdObject, tag: ChildTag, name: &str) -> Option<&'c md_model::Child> {
    o.children
        .iter()
        .find(|c| c.tag == tag && is(&c.name, name))
}

fn text_prop(o: &MdObject, name: &str) -> Option<String> {
    match o.prop(name)? {
        MdValue::Text(t) => Some(t.trim().to_string()),
        _ => None,
    }
}

fn num_prop(o: &MdObject, name: &str, default: u32) -> u32 {
    text_prop(o, name)
        .and_then(|t| t.parse().ok())
        .unwrap_or(default)
}

type Links = Vec<(String, String, String)>;

struct ResolvedPath<'c> {
    typed: Typed<'c>,
    title: Option<String>,
    links: Links,
    merged_edit: Option<(bool, Option<String>)>,
}

fn child_synonym(c: &md_model::Child) -> Option<String> {
    c.synonym
        .0
        .iter()
        .find(|(l, t)| l == "ru" && !t.is_empty())
        .map(|(_, t)| t.clone())
}

fn owner_ref_name(o: &MdObject) -> Option<String> {
    let prefix = match o.kind {
        MdKind::Catalog => "CatalogRef",
        MdKind::Document => "DocumentRef",
        MdKind::Enum => "EnumRef",
        MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypesRef",
        MdKind::ChartOfAccounts => "ChartOfAccountsRef",
        MdKind::ChartOfCalculationTypes => "ChartOfCalculationTypesRef",
        MdKind::ExchangePlan => "ExchangePlanRef",
        MdKind::BusinessProcess => "BusinessProcessRef",
        MdKind::Task => "TaskRef",
        _ => return None,
    };
    Some(format!("{prefix}.{}", o.name))
}

fn attr_field_kind(
    cfg: &Configuration,
    name: &str,
    ty: &TypeDescription,
) -> Result<Kind, QueryError> {
    if ty.types.len() == 1 {
        let one = &ty.types[0];
        if one.set {
            let s = one.name.to_string();
            if let Some(c) = s.strip_prefix("cfg:Characteristic.") {
                return Ok(Kind::Characteristic(format!("Characteristic.{c}")));
            }
            if let Some(d) = s.strip_prefix("cfg:DefinedType.")
                && let Some(dt) = cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == MdKind::DefinedType && is(&o.name, d))
                && let Some(MdValue::Type(td)) = dt.prop("Type")
            {
                return attr_field_kind(cfg, name, td);
            }
        }
        return kind_of(name, ty);
    }
    let refs: Option<Vec<String>> = ty
        .types
        .iter()
        .map(|r| {
            r.name
                .to_string()
                .strip_prefix("cfg:")
                .filter(|n| !r.set && n.contains("Ref."))
                .map(str::to_string)
        })
        .collect();
    if let Some(rs) = refs
        && !rs.is_empty()
    {
        return Ok(Kind::Refs(rs));
    }
    if let [a, b] = ty.types.as_slice() {
        let (a, b) = (a.name.to_string(), b.name.to_string());
        let reference = [&a, &b]
            .into_iter()
            .find_map(|x| x.strip_prefix("cfg:").filter(|r| r.contains("Ref.")));
        let string = a == "xs:string" || b == "xs:string";
        if let (Some(r), true, Some(q)) = (reference, string, ty.string)
            && q.fixed
            && q.length > 0
        {
            return Ok(Kind::RefOrFixedStr(r.to_string(), q.length));
        }
    }
    kind_of(name, ty)
}

fn merge_kinds(a: Kind, b: Kind) -> Result<Kind, QueryError> {
    match (a, b) {
        (Kind::Str(la), Kind::Str(lb)) => {
            Ok(Kind::Str(if la == 0 || lb == 0 { 0 } else { la.max(lb) }))
        }
        (Kind::FixedStr(la), Kind::FixedStr(lb)) => Ok(if la == lb {
            Kind::FixedStr(la)
        } else {
            Kind::Str(la.max(lb))
        }),
        (Kind::FixedStr(la), Kind::Str(lb)) | (Kind::Str(lb), Kind::FixedStr(la)) => {
            Ok(Kind::Str(if lb == 0 { 0 } else { la.max(lb) }))
        }
        (
            Kind::Num {
                digits: d1,
                fraction: f1,
                nonnegative: nn1,
            },
            Kind::Num {
                digits: d2,
                fraction: f2,
                nonnegative: nn2,
            },
        ) => {
            let fraction = f1.max(f2);
            let digits = if d1 == 0 || d2 == 0 {
                0
            } else {
                let int1 = d1.saturating_sub(f1);
                let int2 = d2.saturating_sub(f2);
                (int1.max(int2) + fraction).min(38)
            };
            Ok(Kind::Num {
                digits,
                fraction,
                nonnegative: nn1 && nn2,
            })
        }
        (Kind::Date(da), Kind::Date(db)) => Ok(Kind::Date(if da == db { da } else { "DateTime" })),
        (Kind::Bool, Kind::Bool) => Ok(Kind::Bool),
        (Kind::Uuid, Kind::Uuid) => Ok(Kind::Uuid),
        (Kind::Ref(ra), Kind::Ref(rb)) => {
            if is(&ra, &rb) {
                Ok(Kind::Ref(ra))
            } else {
                Ok(Kind::Refs(vec![ra, rb]))
            }
        }
        (Kind::Refs(mut rs), Kind::Ref(rb)) => {
            if !rs.iter().any(|r| is(r, &rb)) {
                rs.push(rb);
            }
            Ok(Kind::Refs(rs))
        }
        (Kind::Ref(ra), Kind::Refs(mut rs)) => {
            if !rs.iter().any(|r| is(r, &ra)) {
                rs.insert(0, ra);
            }
            Ok(Kind::Refs(rs))
        }
        (Kind::Refs(mut a), Kind::Refs(b)) => {
            for r in b {
                if !a.iter().any(|x| is(x, &r)) {
                    a.push(r);
                }
            }
            Ok(Kind::Refs(a))
        }
        _ => Err(unobserved("a dereferenced field of incompatible types")),
    }
}

fn push_unique_ref(out: &mut Vec<String>, r: String) {
    if !out.iter().any(|x| is(x, &r)) {
        out.push(r);
    }
}

pub(super) fn collect_ref_names(cfg: &Configuration, ty: &TypeDescription, out: &mut Vec<String>) {
    for t in &ty.types {
        let s = t.name.to_string();
        let Some(local) = s.strip_prefix("cfg:") else {
            continue;
        };
        if !t.set {
            if local.contains("Ref.") {
                push_unique_ref(out, local.to_string());
            }
            continue;
        }
        if let Some(d) = local.strip_prefix("DefinedType.") {
            if let Some(dt) = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::DefinedType && is(&o.name, d))
                && let Some(MdValue::Type(inner)) = dt.prop("Type")
            {
                collect_ref_names(cfg, inner, out);
            }
        } else if let Some(c) = local.strip_prefix("Characteristic.") {
            if let Some(coct) = cfg
                .objects
                .iter()
                .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && is(&o.name, c))
                && let Some(MdValue::Type(inner)) = coct.prop("Type")
            {
                collect_ref_names(cfg, inner, out);
            }
        } else if local == "AnyRef" || local == "AnyIBRef" {
            for o in &cfg.objects {
                if let Some(r) = owner_ref_name(o) {
                    push_unique_ref(out, r);
                }
            }
        } else {
            let target_kind = match local {
                "CatalogRef" => Some(MdKind::Catalog),
                "DocumentRef" => Some(MdKind::Document),
                "EnumRef" => Some(MdKind::Enum),
                "ChartOfCharacteristicTypesRef" => Some(MdKind::ChartOfCharacteristicTypes),
                "ChartOfAccountsRef" => Some(MdKind::ChartOfAccounts),
                "ChartOfCalculationTypesRef" => Some(MdKind::ChartOfCalculationTypes),
                "ExchangePlanRef" => Some(MdKind::ExchangePlan),
                "BusinessProcessRef" => Some(MdKind::BusinessProcess),
                "TaskRef" => Some(MdKind::Task),
                _ => None,
            };
            if let Some(k) = target_kind {
                for o in cfg.objects.iter().filter(|o| o.kind == k) {
                    if let Some(r) = owner_ref_name(o) {
                        push_unique_ref(out, r);
                    }
                }
            }
        }
    }
}

fn leaf_edit_info(
    cfg: &Configuration,
    kind: &Kind,
    own: Option<&md_model::Child>,
    own_ref: bool,
) -> Result<(bool, Option<String>), QueryError> {
    match kind {
        Kind::Ref(_) | Kind::Refs(_) if own_ref => Ok((false, Some("FoldersAndItems".to_string()))),
        Kind::Ref(r) => {
            let setting = own.and_then(|c| match c.prop("QuickChoice") {
                Some(MdValue::Text(t)) => Some(t.trim().to_string()),
                _ => None,
            });
            let folders = match own.and_then(|c| c.prop("ChoiceFoldersAndItems")) {
                Some(MdValue::Text(t)) => t.trim().to_string(),
                _ => "Items".to_string(),
            };
            Ok((quick_choice(cfg, r, setting.as_deref())?, Some(folders)))
        }
        Kind::Refs(rs) => {
            let setting = own.and_then(|c| match c.prop("QuickChoice") {
                Some(MdValue::Text(t)) => Some(t.trim().to_string()),
                _ => None,
            });
            let folders = match own.and_then(|c| c.prop("ChoiceFoldersAndItems")) {
                Some(MdValue::Text(t)) => t.trim().to_string(),
                _ => "Items".to_string(),
            };
            let refs: Vec<&str> = rs.iter().map(String::as_str).collect();
            Ok((
                quick_choice_refs(cfg, &refs, setting.as_deref())?,
                Some(folders),
            ))
        }
        Kind::RefOrFixedStr(r, _) => {
            let setting = own.and_then(|c| match c.prop("QuickChoice") {
                Some(MdValue::Text(t)) => Some(t.trim().to_string()),
                _ => None,
            });
            let folders = match own.and_then(|c| c.prop("ChoiceFoldersAndItems")) {
                Some(MdValue::Text(t)) => t.trim().to_string(),
                _ => "Items".to_string(),
            };
            Ok((quick_choice(cfg, r, setting.as_deref())?, Some(folders)))
        }
        Kind::Mixed(m) => match own {
            Some(c) => super::dcs::mixed_choice(cfg, m, c),
            None => Ok((false, m.has_refs().then(|| "Items".to_string()))),
        },
        _ => Ok((false, None)),
    }
}

fn deref_refs<'c>(
    cfg: &'c Configuration,
    refs: &[String],
    rest: &[String],
) -> Result<ResolvedPath<'c>, QueryError> {
    let mut found: Vec<ResolvedPath<'c>> = Vec::new();
    for r in refs {
        let Some(target) = ref_object(cfg, r) else {
            continue;
        };
        if let Ok(res) = object_path(cfg, target, rest) {
            found.push(res);
        }
    }
    if found.is_empty() {
        return Err(unobserved(format!(
            "the fields of the field {}",
            rest.join(".")
        )));
    }
    if found.len() == 1 {
        return Ok(found.remove(0));
    }
    let mut merged_kind: Option<Kind> = None;
    let mut merged_title: Option<String> = None;
    let mut quick_acc = false;
    let mut folders_acc: Option<String> = None;
    let mut first_folders = true;
    for item in found {
        let (k, own, own_ref) = match item.typed {
            Typed::Storage => continue,
            Typed::Value(k, c, r) => (k, c, r),
        };
        let (q, f) = match item.merged_edit {
            Some(e) => e,
            None => leaf_edit_info(cfg, &k, own, own_ref)?,
        };
        quick_acc = q;
        if let Some(fl) = f {
            if first_folders {
                folders_acc = Some(fl);
                first_folders = false;
            } else if folders_acc.as_deref() != Some("FoldersAndItems")
                && folders_acc.as_deref() != Some(fl.as_str())
            {
                folders_acc = Some("FoldersAndItems".to_string());
            }
        }
        if let Some(t) = item.title
            && !t.is_empty()
        {
            match &merged_title {
                None => merged_title = Some(t),
                Some(cur)
                    if bsl_prim::fold_name(&t).replace('ё', "е")
                        < bsl_prim::fold_name(cur).replace('ё', "е") =>
                {
                    merged_title = Some(t);
                }
                _ => {}
            }
        }
        merged_kind = Some(match merged_kind {
            None => k,
            Some(prev) => merge_kinds(prev, k)?,
        });
    }
    let Some(kind) = merged_kind else {
        return Ok(ResolvedPath {
            typed: Typed::Storage,
            title: None,
            links: Vec::new(),
            merged_edit: None,
        });
    };
    let is_ref = matches!(kind, Kind::Ref(_) | Kind::Refs(_) | Kind::RefOrFixedStr(..))
        || matches!(&kind, Kind::Mixed(m) if m.has_refs());
    Ok(ResolvedPath {
        typed: Typed::Value(kind, None, false),
        title: merged_title,
        links: Vec::new(),
        merged_edit: Some((quick_acc, if is_ref { folders_acc } else { None })),
    })
}

fn deref_type_desc<'c>(
    cfg: &'c Configuration,
    ty: &TypeDescription,
    rest: &[String],
) -> Result<ResolvedPath<'c>, QueryError> {
    let mut refs = Vec::new();
    collect_ref_names(cfg, ty, &mut refs);
    if refs.is_empty() {
        return Err(unobserved(format!(
            "the fields of the field {}",
            rest.join(".")
        )));
    }
    deref_refs(cfg, &refs, rest)
}

fn deref_kind<'c>(
    cfg: &'c Configuration,
    kind: &Kind,
    rest: &[String],
) -> Result<ResolvedPath<'c>, QueryError> {
    match kind {
        Kind::Ref(r) | Kind::RefOrFixedStr(r, _) => deref_refs(cfg, std::slice::from_ref(r), rest),
        Kind::Refs(rs) => deref_refs(cfg, rs, rest),
        Kind::Mixed(m) if m.sets.is_empty() && m.has_refs() => {
            let refs: Vec<String> = m.refs().into_iter().map(str::to_string).collect();
            deref_refs(cfg, &refs, rest)
        }
        _ => Err(unobserved(format!(
            "the fields of the field {}",
            rest.join(".")
        ))),
    }
}

fn document_number_kind(cfg: &Configuration, o: &MdObject) -> Kind {
    let num_obj = text_prop(o, "DocumentNumerator")
        .as_deref()
        .and_then(|s| s.strip_prefix("DocumentNumerator.").or(Some(s)))
        .filter(|s| !s.is_empty())
        .and_then(|n| {
            cfg.objects
                .iter()
                .find(|x| x.kind == MdKind::DocumentNumerator && is(&x.name, n))
        })
        .unwrap_or(o);
    let len = num_prop(num_obj, "NumberLength", 9);
    if text_prop(num_obj, "NumberType").as_deref() == Some("Number") {
        return Kind::Num {
            digits: len,
            fraction: 0,
            nonnegative: true,
        };
    }
    if len > 0 && text_prop(num_obj, "NumberAllowedLength").as_deref() == Some("Fixed") {
        Kind::FixedStr(len)
    } else {
        Kind::Str(len)
    }
}

fn object_code_kind(o: &MdObject) -> Kind {
    let len = num_prop(o, "CodeLength", 9);
    if o.kind == MdKind::ChartOfAccounts {
        return Kind::Str(len);
    }
    if matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCalculationTypes)
        && text_prop(o, "CodeType").as_deref() == Some("Number")
    {
        return Kind::Num {
            digits: len,
            fraction: 0,
            nonnegative: true,
        };
    }
    if len > 0 && text_prop(o, "CodeAllowedLength").as_deref() == Some("Fixed") {
        Kind::FixedStr(len)
    } else {
        Kind::Str(len)
    }
}

fn object_path<'c>(
    cfg: &'c Configuration,
    o: &'c MdObject,
    path: &[String],
) -> Result<ResolvedPath<'c>, QueryError> {
    let Some((name, rest)) = path.split_first() else {
        return Err(unobserved("an empty path"));
    };
    let standard = |en: &str, title: &str| {
        Some(super::dcs::standard_synonym(o, en).unwrap_or_else(|| title.to_string()))
    };
    let simple = |k: Kind, title: Option<String>, own_ref: bool| ResolvedPath {
        typed: Typed::Value(k, None, own_ref),
        title,
        links: Vec::new(),
        merged_edit: None,
    };

    if o.kind == MdKind::DocumentJournal {
        let t = super::dlist::main_table(cfg, &format!("DocumentJournal.{}", o.name))?;
        if let Some(f) = super::dcs::journal_fields(cfg, &t)?
            .into_iter()
            .find(|f| is(name, &f.int) || f.rus.is_some_and(|r| is(name, r)))
        {
            if !rest.is_empty() {
                return deref_kind(cfg, &f.kind, rest);
            }
            let own_ref = f.int == "Ref";
            return Ok(simple(f.kind, Some(f.title), own_ref));
        }
    }
    if is(name, "Ссылка") || is(name, "Ref") {
        if !rest.is_empty() {
            return object_path(cfg, o, rest);
        }
        if let Some(r) = owner_ref_name(o) {
            return Ok(simple(Kind::Ref(r), standard("Ref", "Ссылка"), true));
        }
    }
    if rest.is_empty() {
        if (is(name, "Номер") || is(name, "Number"))
            && matches!(
                o.kind,
                MdKind::Document | MdKind::BusinessProcess | MdKind::Task
            )
        {
            return Ok(simple(
                document_number_kind(cfg, o),
                standard("Number", "Номер"),
                false,
            ));
        }
        if (is(name, "Код") || is(name, "Code"))
            && matches!(
                o.kind,
                MdKind::Catalog
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes
                    | MdKind::ExchangePlan
            )
        {
            return Ok(simple(object_code_kind(o), standard("Code", "Код"), false));
        }
        if (is(name, "Наименование") || is(name, "Description"))
            && matches!(
                o.kind,
                MdKind::Catalog
                    | MdKind::ChartOfCharacteristicTypes
                    | MdKind::ChartOfAccounts
                    | MdKind::ChartOfCalculationTypes
                    | MdKind::ExchangePlan
                    | MdKind::Task
            )
        {
            return Ok(simple(
                Kind::Str(num_prop(o, "DescriptionLength", 25)),
                standard("Description", "Наименование"),
                false,
            ));
        }
        if is(name, "Дата") || is(name, "Date") {
            return Ok(simple(
                Kind::Date("DateTime"),
                standard("Date", "Дата"),
                false,
            ));
        }
        if o.kind == MdKind::Document && (is(name, "МоментВремени") || is(name, "PointInTime"))
        {
            return Ok(simple(
                Kind::PointInTime,
                standard("PointInTime", "Момент времени"),
                false,
            ));
        }
        if is(name, "Проведен") || is(name, "Posted") {
            return Ok(simple(Kind::Bool, standard("Posted", "Проведен"), false));
        }
        if is(name, "ПометкаУдаления") || is(name, "DeletionMark") {
            return Ok(simple(
                Kind::Bool,
                standard("DeletionMark", "Пометка удаления"),
                false,
            ));
        }
        if is(name, "ЭтоГруппа") || is(name, "IsFolder") {
            return Ok(simple(
                Kind::Bool,
                standard("IsFolder", "Это группа"),
                false,
            ));
        }
        if is(name, "Предопределенный") || is(name, "Predefined") {
            return Ok(simple(
                Kind::Bool,
                standard("Predefined", "Предопределенный"),
                false,
            ));
        }
        if is(name, "ИмяПредопределенныхДанных") || is(name, "PredefinedDataName")
        {
            return Ok(simple(
                Kind::Str(256),
                standard("PredefinedDataName", "Имя предопределенных данных"),
                false,
            ));
        }
        if is(name, "ВерсияДанных") || is(name, "DataVersion") {
            return Ok(simple(
                Kind::FixedStr(12),
                standard("DataVersion", "Версия данных"),
                false,
            ));
        }
        if (is(name, "Порядок") || is(name, "Order")) && o.kind == MdKind::ChartOfAccounts {
            return Ok(simple(
                Kind::Str(num_prop(o, "OrderLength", 0)),
                standard("Order", "Порядок"),
                false,
            ));
        }
        if (is(name, "Забалансовый") || is(name, "OffBalance")) && o.kind == MdKind::ChartOfAccounts
        {
            return Ok(simple(
                Kind::Bool,
                standard("OffBalance", "Забалансовый"),
                false,
            ));
        }
        if (is(name, "Выполнена") || is(name, "Executed")) && o.kind == MdKind::Task {
            return Ok(simple(Kind::Bool, standard("Executed", "Выполнена"), false));
        }
        if (is(name, "Завершен") || is(name, "Completed")) && o.kind == MdKind::BusinessProcess
        {
            return Ok(simple(Kind::Bool, standard("Completed", "Завершен"), false));
        }
        if (is(name, "Стартован") || is(name, "Started")) && o.kind == MdKind::BusinessProcess
        {
            return Ok(simple(Kind::Bool, standard("Started", "Стартован"), false));
        }
        if (is(name, "ЭтотУзел") || is(name, "ThisNode")) && o.kind == MdKind::ExchangePlan
        {
            return Ok(simple(Kind::Bool, standard("ThisNode", "Этот узел"), false));
        }
        if (is(name, "НомерОтправленного") || is(name, "SentNo")) && o.kind == MdKind::ExchangePlan
        {
            return Ok(simple(
                Kind::Num {
                    digits: 9,
                    fraction: 0,
                    nonnegative: true,
                },
                standard("SentNo", "Номер отправленного"),
                false,
            ));
        }
        if (is(name, "НомерПринятого") || is(name, "ReceivedNo")) && o.kind == MdKind::ExchangePlan
        {
            return Ok(simple(
                Kind::Num {
                    digits: 9,
                    fraction: 0,
                    nonnegative: true,
                },
                standard("ReceivedNo", "Номер принятого"),
                false,
            ));
        }
    }
    if is(name, "Родитель") || is(name, "Parent") {
        if !rest.is_empty() {
            return object_path(cfg, o, rest);
        }
        if let Some(r) = owner_ref_name(o) {
            return Ok(simple(Kind::Ref(r), standard("Parent", "Родитель"), true));
        }
    }
    if (is(name, "Владелец") || is(name, "Owner"))
        && let Some(MdValue::RefList(list)) = o.prop("Owners")
        && !list.is_empty()
    {
        let mut owners: Vec<String> = list
            .iter()
            .filter_map(|r| {
                let (k, n) = r.name.split_once('.')?;
                let rk = match k {
                    "Catalog" => "CatalogRef",
                    "ChartOfCharacteristicTypes" => "ChartOfCharacteristicTypesRef",
                    "ChartOfAccounts" => "ChartOfAccountsRef",
                    "ExchangePlan" => "ExchangePlanRef",
                    _ => return None,
                };
                Some(format!("{rk}.{n}"))
            })
            .collect();
        owners.sort();
        if !rest.is_empty() {
            return deref_refs(cfg, &owners, rest);
        }
        let k = if owners.len() == 1 {
            Kind::Ref(owners.remove(0))
        } else {
            Kind::Refs(owners)
        };
        return Ok(simple(k, standard("Owner", "Владелец"), true));
    }

    if let Some(c) = child(o, ChildTag::Attribute, name)
        .or_else(|| child(o, ChildTag::AccountingFlag, name))
        .or_else(|| child(o, ChildTag::ExtDimensionAccountingFlag, name))
        .or_else(|| child(o, ChildTag::AddressingAttribute, name))
    {
        if matches!(
            c.tag,
            ChildTag::AccountingFlag | ChildTag::ExtDimensionAccountingFlag
        ) {
            return Ok(simple(Kind::Bool, child_synonym(c), false));
        }
        let ty = c
            .type_desc()
            .ok_or_else(|| unobserved(format!("the field {name} without a type")))?;
        if ty.types.len() == 1 && ty.types[0].name.to_string() == "v8:ValueStorage" {
            return Ok(ResolvedPath {
                typed: Typed::Storage,
                title: None,
                links: Vec::new(),
                merged_edit: None,
            });
        }
        if !rest.is_empty() {
            return deref_type_desc(cfg, ty, rest);
        }
        let kind = attr_field_kind(cfg, &c.name, ty)?;
        let links = super::dcs::links(o, c).unwrap_or_default();
        return Ok(ResolvedPath {
            typed: Typed::Value(kind, Some(c), false),
            title: child_synonym(c),
            links,
            merged_edit: None,
        });
    }

    if let Some(ca) = cfg
        .objects
        .iter()
        .find(|x| x.kind == MdKind::CommonAttribute && is(&x.name, name))
        && let Some(MdValue::Type(ty)) = ca.prop("Type")
    {
        if ty.types.len() == 1 && ty.types[0].name.to_string() == "v8:ValueStorage" {
            return Ok(ResolvedPath {
                typed: Typed::Storage,
                title: None,
                links: Vec::new(),
                merged_edit: None,
            });
        }
        if !rest.is_empty() {
            return deref_type_desc(cfg, ty, rest);
        }
        let kind = attr_field_kind(cfg, &ca.name, ty)?;
        let syn = ca
            .synonym
            .0
            .iter()
            .find(|(l, t)| l == "ru" && !t.is_empty())
            .map(|(_, t)| t.clone());
        return Ok(ResolvedPath {
            typed: Typed::Value(kind, None, false),
            title: syn,
            links: Vec::new(),
            merged_edit: None,
        });
    }

    if rest.is_empty()
        && let Some(ts) = child(o, ChildTag::TabularSection, name)
    {
        return Ok(simple(Kind::Table, child_synonym(ts), false));
    }

    Err(unobserved(format!("the field {name} of {}", o.name)))
}

fn tabular_section_path<'c>(
    cfg: &'c Configuration,
    o: &'c MdObject,
    ts: &'c md_model::Child,
    path: &[String],
) -> Result<ResolvedPath<'c>, QueryError> {
    let Some((name, rest)) = path.split_first() else {
        return Err(unobserved("an empty path"));
    };
    if is(name, "Ссылка") || is(name, "Ref") {
        if !rest.is_empty() {
            return object_path(cfg, o, rest);
        }
        let r = owner_ref_name(o)
            .ok_or_else(|| unobserved(format!("the owner ref of {}.{}", o.name, ts.name)))?;
        let title =
            Some(super::dcs::standard_synonym(o, "Ref").unwrap_or_else(|| "Ссылка".to_string()));
        return Ok(ResolvedPath {
            typed: Typed::Value(Kind::Ref(r), None, true),
            title,
            links: Vec::new(),
            merged_edit: None,
        });
    }
    if is(name, "НомерСтроки") || is(name, "LineNumber") {
        if !rest.is_empty() {
            return Err(unobserved(format!(
                "the fields of the field {}",
                path.join(".")
            )));
        }
        return Ok(ResolvedPath {
            typed: Typed::Value(
                Kind::Num {
                    digits: 5,
                    fraction: 0,
                    nonnegative: true,
                },
                None,
                false,
            ),
            title: Some("Номер строки".to_string()),
            links: Vec::new(),
            merged_edit: None,
        });
    }
    let c = ts
        .children
        .iter()
        .find(|c| c.tag == ChildTag::Attribute && is(&c.name, name))
        .ok_or_else(|| unobserved(format!("the field {name} of {}.{}", o.name, ts.name)))?;
    let ty = c
        .type_desc()
        .ok_or_else(|| unobserved(format!("the field {name} without a type")))?;
    if ty.types.len() == 1 && ty.types[0].name.to_string() == "v8:ValueStorage" {
        return Ok(ResolvedPath {
            typed: Typed::Storage,
            title: None,
            links: Vec::new(),
            merged_edit: None,
        });
    }
    if !rest.is_empty() {
        return deref_type_desc(cfg, ty, rest);
    }
    let kind = attr_field_kind(cfg, &c.name, ty)?;
    let links = super::dcs::links(o, c).unwrap_or_default();
    Ok(ResolvedPath {
        typed: Typed::Value(kind, Some(c), false),
        title: child_synonym(c),
        links,
        merged_edit: None,
    })
}

const BALANCES_AND_TURNOVERS: [(&str, &str); 5] = [
    ("НачальныйОстаток", "Начальный остаток"),
    ("КонечныйОстаток", "Конечный остаток"),
    ("Оборот", "Оборот"),
    ("Приход", "Приход"),
    ("Расход", "Расход"),
];

fn register_title(o: &MdObject, table: &str, name: &str) -> Option<String> {
    if !is(table, "ОстаткиИОбороты") && !is(table, "BalancesAndTurnovers") {
        return None;
    }
    if let Some((_, t)) = dcs_objects::BALANCE_PERIODS
        .iter()
        .find(|(p, _)| is(p, name))
    {
        return Some((*t).to_string());
    }
    BALANCES_AND_TURNOVERS.iter().find_map(|(suffix, t)| {
        let base = name.strip_suffix(suffix)?;
        let c = child(o, ChildTag::Resource, base)?;
        let syn = c
            .synonym
            .0
            .iter()
            .find(|(l, s)| l == "ru" && !s.is_empty())
            .map(|(_, s)| s.clone())
            .unwrap_or_else(|| c.name.clone());
        Some(format!("{syn} {t}"))
    })
}

fn register_recorders(cfg: &Configuration, o: &MdObject) -> Result<Vec<String>, QueryError> {
    let prefix = match o.kind {
        MdKind::AccumulationRegister => "AccumulationRegister",
        MdKind::InformationRegister => "InformationRegister",
        MdKind::AccountingRegister => "AccountingRegister",
        MdKind::CalculationRegister => "CalculationRegister",
        _ => "",
    };
    let full = format!("{prefix}.{}", o.name);
    let mut docs: Vec<(String, String)> = cfg
        .objects
        .iter()
        .filter(|d| d.kind == MdKind::Document)
        .filter(|d| {
            matches!(d.prop("RegisterRecords"), Some(MdValue::RefList(l))
                if l.iter().any(|r| r.id == Some(o.id) || r.name == full))
        })
        .filter_map(|d| {
            d.generated_types
                .iter()
                .find(|g| g.category == "Ref")
                .map(|g| (g.type_id.to_string(), format!("DocumentRef.{}", d.name)))
        })
        .collect();
    if docs.is_empty() {
        return Err(unobserved(format!(
            "the register {} without recorders",
            o.name
        )));
    }
    docs.sort();
    Ok(docs.into_iter().map(|(_, t)| t).collect())
}

fn register_field<'c>(
    cfg: &Configuration,
    o: &'c MdObject,
    table: Option<&str>,
    name: &str,
) -> Result<Typed<'c>, QueryError> {
    let typed = |c: &'c md_model::Child| -> Result<Typed<'c>, QueryError> {
        let ty = c
            .type_desc()
            .ok_or_else(|| unobserved(format!("the field {} without a type", c.name)))?;
        if ty.types.len() == 1 && ty.types[0].name.to_string() == "v8:ValueStorage" {
            return Ok(Typed::Storage);
        }
        Ok(Typed::Value(
            attr_field_kind(cfg, &c.name, ty)?,
            Some(c),
            false,
        ))
    };
    if let Some(c) = child(o, ChildTag::Dimension, name) {
        return typed(c);
    }
    let Some(table) = table else {
        if is(name, "Период") || is(name, "Period") {
            let fr = if o.kind == MdKind::InformationRegister
                && matches!(
                    text_prop(o, "InformationRegisterPeriodicity").as_deref(),
                    Some("Year" | "Quarter" | "Month" | "Day")
                ) {
                "Date"
            } else {
                "DateTime"
            };
            return Ok(Typed::Value(Kind::Date(fr), None, false));
        }
        if is(name, "Регистратор") || is(name, "Recorder") {
            return Ok(Typed::Value(
                Kind::Refs(register_recorders(cfg, o)?),
                None,
                true,
            ));
        }
        if is(name, "НомерСтроки") || is(name, "LineNumber") {
            return Ok(Typed::Value(
                Kind::Num {
                    digits: 9,
                    fraction: 0,
                    nonnegative: true,
                },
                None,
                false,
            ));
        }
        if is(name, "Активность") || is(name, "Active") {
            return Ok(Typed::Value(Kind::Bool, None, false));
        }
        if let Some(c) =
            child(o, ChildTag::Resource, name).or_else(|| child(o, ChildTag::Attribute, name))
        {
            return typed(c);
        }
        return Err(unobserved(format!("the field {name} of {}", o.name)));
    };
    let is_bal_turn = is(table, "ОстаткиИОбороты") || is(table, "BalancesAndTurnovers");
    let is_turn = is(table, "Обороты") || is(table, "Turnovers");
    let is_bal = is(table, "Остатки") || is(table, "Balances");
    let is_slice = is(table, "СрезПоследних")
        || is(table, "СрезПервых")
        || is(table, "SliceLast")
        || is(table, "SliceFirst");
    let is_acc_turn_drcr = is(table, "ОборотыДтКт") || is(table, "TurnoversDrCr");
    let is_acc_rec = is(table, "ДвиженияССубконто") || is(table, "RecordsWithExtDimensions");
    let is_acc_ext = is(table, "Субконто") || is(table, "ExtDimensions");

    if (o.kind == MdKind::AccumulationRegister && (is_bal_turn || is_turn))
        || (o.kind == MdKind::AccountingRegister && (is_bal_turn || is_turn || is_acc_turn_drcr))
    {
        if dcs_objects::BALANCE_PERIODS
            .iter()
            .any(|(p, _)| is(p, name))
        {
            return Ok(Typed::Value(Kind::Date("DateTime"), None, false));
        }
        if is(name, "Регистратор") || is(name, "Recorder") {
            return Ok(Typed::Value(
                Kind::Refs(register_recorders(cfg, o)?),
                None,
                true,
            ));
        }
        if is(name, "НомерСтроки") || is(name, "LineNumber") {
            return Ok(Typed::Value(
                Kind::Num {
                    digits: 9,
                    fraction: 0,
                    nonnegative: true,
                },
                None,
                false,
            ));
        }
    }
    if o.kind == MdKind::InformationRegister && is_slice {
        if is(name, "Регистратор") || is(name, "Recorder") {
            return Ok(Typed::Value(
                Kind::Refs(register_recorders(cfg, o)?),
                None,
                true,
            ));
        }
        if is(name, "НомерСтроки") || is(name, "LineNumber") {
            return Ok(Typed::Value(
                Kind::Num {
                    digits: 5,
                    fraction: 0,
                    nonnegative: true,
                },
                None,
                false,
            ));
        }
        if is(name, "Активность") || is(name, "Active") {
            return Ok(Typed::Value(Kind::Bool, None, false));
        }
    }
    if o.kind == MdKind::AccountingRegister {
        if (is(name, "Счет")
            || is(name, "Account")
            || is(name, "СчетДт")
            || is(name, "AccountDr")
            || is(name, "СчетКт")
            || is(name, "AccountCr"))
            && let Some(coa) = text_prop(o, "ChartOfAccounts")
        {
            let coa_name = coa.strip_prefix("ChartOfAccounts.").unwrap_or(&coa);
            return Ok(Typed::Value(
                Kind::Ref(format!("ChartOfAccountsRef.{coa_name}")),
                None,
                true,
            ));
        }
        if is_acc_rec {
            if is(name, "Регистратор") || is(name, "Recorder") {
                return Ok(Typed::Value(
                    Kind::Refs(register_recorders(cfg, o)?),
                    None,
                    true,
                ));
            }
            if is(name, "НомерСтроки") || is(name, "LineNumber") {
                return Ok(Typed::Value(
                    Kind::Num {
                        digits: 9,
                        fraction: 0,
                        nonnegative: true,
                    },
                    None,
                    false,
                ));
            }
            if is(name, "Активность") || is(name, "Active") {
                return Ok(Typed::Value(Kind::Bool, None, false));
            }
        }
    }

    let suffixes: &[&str] = match o.kind {
        MdKind::AccumulationRegister if is_bal_turn => &[
            "НачальныйОстаток",
            "КонечныйОстаток",
            "Оборот",
            "Приход",
            "Расход",
            "OpeningBalance",
            "ClosingBalance",
            "Turnover",
            "Receipt",
            "Expense",
        ],
        MdKind::AccumulationRegister if is_bal => &["Остаток", "Balance"],
        MdKind::AccumulationRegister if is_turn => &[
            "Оборот",
            "Приход",
            "Расход",
            "Turnover",
            "Receipt",
            "Expense",
        ],
        MdKind::InformationRegister if is_slice => &[""],
        MdKind::AccountingRegister if is_bal_turn => &[
            "НачальныйОстатокДт",
            "НачальныйОстатокКт",
            "НачальныйОстаток",
            "НачальныйРазвернутыйОстатокДт",
            "НачальныйРазвернутыйОстатокКт",
            "КонечныйОстатокДт",
            "КонечныйОстатокКт",
            "КонечныйОстаток",
            "КонечныйРазвернутыйОстатокДт",
            "КонечныйРазвернутыйОстатокКт",
            "ОборотДт",
            "ОборотКт",
            "Оборот",
        ],
        MdKind::AccountingRegister if is_bal => &[
            "ОстатокДт",
            "ОстатокКт",
            "Остаток",
            "РазвернутыйОстатокДт",
            "РазвернутыйОстатокКт",
        ],
        MdKind::AccountingRegister if is_turn => &["ОборотДт", "ОборотКт", "Оборот"],
        MdKind::AccountingRegister if is_acc_turn_drcr => &["Оборот"],
        MdKind::AccountingRegister if is_acc_rec => &["Дт", "Кт", ""],
        MdKind::AccountingRegister if is_acc_ext => &[""],
        _ => {
            return Err(unobserved(format!(
                "the virtual table {table} of {}",
                o.name
            )));
        }
    };
    if (is(name, "Период") || is(name, "Period")) && !is_bal {
        return Ok(Typed::Value(Kind::Date("DateTime"), None, false));
    }
    for suffix in suffixes {
        let Some(base) = name.strip_suffix(suffix) else {
            continue;
        };
        let tags: &[ChildTag] = if suffix.is_empty() {
            &[ChildTag::Resource, ChildTag::Attribute]
        } else {
            &[ChildTag::Resource]
        };
        if let Some(c) = tags.iter().find_map(|t| child(o, *t, base)) {
            return typed(c);
        }
    }
    Err(unobserved(format!(
        "the field {name} of {}.{table}",
        o.name
    )))
}

pub(crate) fn child_fields(
    cfg: &Configuration,
    body: &[u8],
    schema: &[u8],
) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body).map_err(|_| unobserved("the request is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the request: {e}")))?;
    let r = doc.root_element();
    let field_use: u8 = kid_text(r, "fieldUse")
        .parse()
        .ok()
        .filter(|u| *u <= 9)
        .ok_or_else(|| unobserved(format!("fieldUse {}", kid_text(r, "fieldUse"))))?;
    if !kid_text(r, "setupObjectPath").is_empty() {
        return Err(unobserved(format!(
            "setupObjectPath {}",
            kid_text(r, "setupObjectPath")
        )));
    }
    let level_count: usize = kid_text(r, "levelCount")
        .parse()
        .ok()
        .filter(|n| *n >= 1)
        .ok_or_else(|| unobserved(format!("levelCount {}", kid_text(r, "levelCount"))))?;
    let order_type = kid_text(r, "orderType");
    if !matches!(order_type, "0" | "1") {
        return Err(unobserved(format!("orderType {order_type}")));
    }
    for tag in ["onlyWithUserAccess", "onlyWithFeatureAccess"] {
        let v = kid_text(r, tag);
        if !matches!(v, "true" | "false") {
            return Err(unobserved(format!("{tag} {v}")));
        }
    }
    let parent = kid_text(r, "parentFieldPath");
    let sort = order_type == "1";
    let mut out = String::new();
    collect_report_child_fields(cfg, schema, field_use, parent, level_count, sort, &mut out)?;
    Ok(answer(&out))
}

pub(crate) fn list_query_level(
    cfg: &Configuration,
    query: &str,
    params: &[String],
    field_use: u8,
    parent: &str,
) -> Result<String, QueryError> {
    let mut schema = String::from(
        "<DataCompositionSchema xmlns=\"http://v8.1c.ru/8.1/data-composition-system/schema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"><dataSet xsi:type=\"DataSetQuery\"><name>DynamicListDataSet</name>\
<query>",
    );
    super::xml::escape(query, &mut schema);
    schema.push_str("</query>");
    let toks = tokens(query);
    let srcs = sources(cfg, &toks)?;
    let names = source_names(&srcs);
    for (name, _) in columns(&toks, &names)? {
        schema.push_str("<field xsi:type=\"DataSetFieldField\"><dataPath>");
        super::xml::escape(&name, &mut schema);
        schema.push_str("</dataPath><field>");
        super::xml::escape(&name, &mut schema);
        schema.push_str("</field></field>");
    }
    schema.push_str("<autoFillFields>true</autoFillFields></dataSet>");
    for p in params {
        schema.push_str("<parameter><name>");
        super::xml::escape(p, &mut schema);
        schema.push_str("</name></parameter>");
    }
    schema.push_str("</DataCompositionSchema>");
    if parent.eq_ignore_ascii_case("SystemFields") || parent == "СистемныеПоля" {
        return Ok(answer(""));
    }
    let mut out = String::new();
    collect_report_child_fields(cfg, schema.as_bytes(), field_use, parent, 1, true, &mut out)?;
    let system = "<item><dataPathInt>SystemFields</dataPathInt><dataPathRus>СистемныеПоля</dataPathRus>\
<title>Системные поля</title><isFolder>true</isFolder></item>";
    let mut out = out.replace(system, "");
    if field_use == 0 {
        out = out
            .split_inclusive("</item>")
            .filter(|it| !it.contains("<isTable>true</isTable>"))
            .collect();
    }
    Ok(answer(&out))
}

fn collect_report_child_fields(
    cfg: &Configuration,
    schema: &[u8],
    field_use: u8,
    parent: &str,
    level_count: usize,
    sort: bool,
    out: &mut String,
) -> Result<(), QueryError> {
    let mut added: Vec<(String, bool)> = Vec::new();
    let is_obj_ds = is_object_dataset_schema(schema)?;
    if parent.is_empty() {
        let with_params = if field_use == 6 {
            has_available_params(schema)?
        } else if is_obj_ds {
            write_object_dataset_root_fields(cfg, schema, field_use, sort, out, &mut added)?;
            has_available_params(schema)?
        } else {
            let (fields, wp) = filter_fields_ordered(cfg, schema, sort)?;
            let resources = resource_paths(schema)?;
            write_root_report_fields(fields, &resources, field_use, out, &mut added)?;
            wp
        };
        if ((0x299u16 >> field_use) & 1) != 0 {
            out.push_str(
                "<item><dataPathInt>SystemFields</dataPathInt><dataPathRus>СистемныеПоля</dataPathRus>\
<title>Системные поля</title><isFolder>true</isFolder></item>",
            );
            added.push(("SystemFields".to_string(), false));
        }
        let params_allowed = !(field_use < 9 && ((0x122u16 >> field_use) & 1) != 0);
        if params_allowed && with_params {
            out.push_str(
                "<item><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></item>",
            );
            added.push(("DataParameters".to_string(), false));
        }
    } else if is(parent, "SystemFields") || is(parent, "СистемныеПоля") {
        write_system_fields_children(field_use, out);
    } else if is(parent, "DataParameters") || is(parent, "ПараметрыДанных") {
        write_data_parameters_children(cfg, schema, out)?;
    } else if let Some((base_path, folder_kind)) = super::dcs::parse_date_folder_suffix(parent) {
        if is_obj_ds {
            let fields = collect_object_dataset_fields(cfg, schema, field_use)?;
            if let Some(f) = fields.iter().find(|f| is(&f.data_path, base_path))
                && f.has_date
            {
                let fr: &'static str = match f.date_fractions.as_str() {
                    "Date" => "Date",
                    "Time" => "Time",
                    _ => "DateTime",
                };
                super::dcs::write_date_leaves(
                    out,
                    &f.data_path,
                    &f.data_path,
                    &f.title,
                    fr,
                    folder_kind,
                    field_use,
                );
            }
        } else {
            let (fields, _) = filter_fields(cfg, schema)?;
            if let Some(resolved) = super::dcs::resolve_field_path(cfg, None, &fields, base_path)?
                && let Kind::Date(fr) = resolved.kind
            {
                super::dcs::write_date_leaves(
                    out,
                    &resolved.int,
                    &resolved.rus,
                    &resolved.title,
                    fr,
                    folder_kind,
                    field_use,
                );
            }
        }
    } else if is_obj_ds {
        let fields = collect_object_dataset_fields(cfg, schema, field_use)?;
        let resources = resource_paths(schema)?;
        if let Some(f) = fields.iter().find(|f| is(&f.data_path, parent)) {
            if !f.is_calculated && f.has_date && (field_use < 6 || field_use == 9) {
                super::dcs::write_date_folders(
                    out,
                    &f.data_path,
                    &f.data_path,
                    &f.title,
                    &mut added,
                );
            }
            let is_res =
                !f.data_path.contains('.') && resources.iter().any(|r| is(r, &f.data_path));
            if is_res && f.is_numeric_or_untyped && !matches!(field_use, 2 | 7 | 8) {
                write_resource_percent_children(out, &f.data_path, &f.data_path, &f.title);
            }
        }
    } else {
        let (fields, _) = filter_fields(cfg, schema)?;
        let resources = resource_paths(schema)?;
        if let Some(resolved) = super::dcs::resolve_field_path(cfg, None, &fields, parent)? {
            super::dcs::write_resolved_children(cfg, &resolved, field_use, sort, out, &mut added)?;
            let is_res =
                !resolved.int.contains('.') && resources.iter().any(|r| is(r, &resolved.int));
            if is_res
                && matches!(resolved.kind, Kind::Num { .. })
                && !matches!(field_use, 2 | 7 | 8)
            {
                write_resource_percent_children(out, &resolved.int, &resolved.rus, &resolved.title);
            }
        }
    }
    if level_count > 1 {
        for (path, is_leaf) in added {
            if !is_leaf {
                collect_report_child_fields(
                    cfg,
                    schema,
                    field_use,
                    &path,
                    level_count - 1,
                    sort,
                    out,
                )?;
            }
        }
    }
    Ok(())
}

fn write_root_report_fields(
    fields: Vec<Field>,
    resources: &[String],
    field_use: u8,
    out: &mut String,
    added: &mut Vec<(String, bool)>,
) -> Result<(), QueryError> {
    let fields: Vec<Field> = fields
        .into_iter()
        .filter(|f| field_use == 0 || !matches!(f.kind, Kind::PointInTime))
        .collect();
    if field_use == 2 {
        for f in &fields {
            let is_leaf = super::dcs::field_is_leaf(&f.kind);
            write_field(out, f, FieldUse::Filter);
            added.push((f.int.clone(), is_leaf));
        }
        return Ok(());
    }
    let usage = super::dcs::field_use_kind(field_use);
    let has_percent_children = !matches!(field_use, 2 | 7 | 8);
    let (res, plain): (Vec<Field>, Vec<Field>) = fields
        .into_iter()
        .partition(|f| resources.iter().any(|r| is(r, &f.int)));
    for f in &plain {
        if matches!(field_use, 1 | 5) && matches!(f.kind, Kind::Table | Kind::DocType(_)) {
            continue;
        }
        let is_leaf = super::dcs::field_is_leaf(&f.kind);
        write_field(out, f, usage);
        added.push((f.int.clone(), is_leaf));
    }
    for f in &res {
        let mut one = String::new();
        write_field(&mut one, f, usage);
        let is_num_res = matches!(f.kind, Kind::Num { .. });
        if is_num_res && has_percent_children {
            out.push_str(&one.replace("<isLeaf>true</isLeaf>", "<isResource>true</isResource>"));
            added.push((f.int.clone(), false));
        } else {
            let with_res = if one.contains("<isLeaf>true</isLeaf>") {
                one.replace(
                    "<isLeaf>true</isLeaf>",
                    "<isResource>true</isResource><isLeaf>true</isLeaf>",
                )
            } else {
                one.replace("</valueType>", "</valueType><isResource>true</isResource>")
            };
            out.push_str(&with_res);
            added.push((f.int.clone(), super::dcs::field_is_leaf(&f.kind)));
        }
    }
    Ok(())
}

fn write_system_fields_children(field_use: u8, out: &mut String) {
    let emit = |out: &mut String, en: &str, ru: &str, title: &str| {
        out.push_str("<item><dataPathInt>SystemFields.");
        out.push_str(en);
        out.push_str("</dataPathInt><dataPathRus>СистемныеПоля.");
        out.push_str(ru);
        out.push_str("</dataPathRus><title>");
        super::xml::escape(title, out);
        out.push_str(
            "</title><valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:decimal</Type>\
<NumberQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Digits>0</Digits><FractionDigits>0</FractionDigits>\
<AllowedSign>Any</AllowedSign></NumberQualifiers></valueType><isLeaf>true</isLeaf>\
<availableCompareKind>51391</availableCompareKind></item>",
        );
    };
    if ((0x281u16 >> field_use) & 1) != 0 {
        emit(out, "SerialNumber", "НомерПоПорядку", "№ п/п");
        emit(
            out,
            "GroupSerialNumber",
            "НомерПоПорядкуВГруппировке",
            "№ в группе",
        );
    }
    if ((0x299u16 >> field_use) & 1) != 0 {
        emit(out, "Level", "Уровень", "Уровень");
        emit(
            out,
            "LevelInGroup",
            "УровеньВГруппировке",
            "Уровень в группе",
        );
    }
}

const RESOURCE_PERCENTS: [(&str, &str, &str); 9] = [
    ("OverallPercent", "ПроцентОбщий", "% общий"),
    ("GroupPercent", "ПроцентВГруппе", "% в группировке"),
    (
        "PercentInHierarchy",
        "ПроцентВИерархии",
        "% в группе иерархии",
    ),
    (
        "PercentInRowOrSeries",
        "ПроцентВСтрокеИлиСерии",
        "% в строке или серии",
    ),
    (
        "PercentInColumnOrPoint",
        "ПроцентВКолонкеИлиТочке",
        "% в колонке или точке",
    ),
    (
        "GroupPercentInRowOrSeries",
        "ПроцентВГруппеВСтрокеИлиСерии",
        "% в группировке строки или серии",
    ),
    (
        "GroupPercentInColumnOrPoint",
        "ПроцентВГруппеВКолонкеИлиТочке",
        "% в группировке колонки или точки",
    ),
    (
        "PercentInHierarchyInRowOrSeries",
        "ПроцентВИерархииВСтрокеИлиСерии",
        "% в группе иерархии строки или серии",
    ),
    (
        "PercentInHierarchyInColumnOrPoint",
        "ПроцентВИерархииВКолонкеИлиТочке",
        "% в группе иерархии колонки или точки",
    ),
];

fn write_resource_percent_children(out: &mut String, int_path: &str, rus_path: &str, title: &str) {
    for (en, ru, ru_title) in RESOURCE_PERCENTS {
        let full_int = format!("{int_path}.{en}");
        let full_rus = format!("{rus_path}.{ru}");
        out.push_str("<item><dataPathInt>");
        super::xml::escape(&full_int, out);
        out.push_str("</dataPathInt>");
        if full_rus != full_int {
            out.push_str("<dataPathRus>");
            super::xml::escape(&full_rus, out);
            out.push_str("</dataPathRus>");
        }
        out.push_str("<title>");
        super::xml::escape(title, out);
        out.push('.');
        super::xml::escape(ru_title, out);
        out.push_str(
            "</title><valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:decimal</Type>\
<NumberQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Digits>13</Digits><FractionDigits>2</FractionDigits>\
<AllowedSign>Any</AllowedSign></NumberQualifiers></valueType><isResource>true</isResource>\
<isLeaf>true</isLeaf><availableCompareKind>51391</availableCompareKind></item>",
        );
    }
}

fn param_available_as_field(p: roxmltree::Node) -> bool {
    kid(p, "availableAsField")
        .and_then(|n| n.text())
        .map(str::trim)
        != Some("false")
}

fn has_available_params(schema: &[u8]) -> Result<bool, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    Ok(doc
        .root_element()
        .children()
        .any(|c| c.tag_name().name() == "parameter" && param_available_as_field(c)))
}

fn write_data_parameters_children(
    cfg: &Configuration,
    schema: &[u8],
    out: &mut String,
) -> Result<(), QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    for p in doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "parameter" && param_available_as_field(*c))
    {
        write_schema_param_item(cfg, p, out)?;
    }
    Ok(())
}

fn write_schema_param_item(
    cfg: &Configuration,
    p: roxmltree::Node,
    out: &mut String,
) -> Result<(), QueryError> {
    let name = kid_text(p, "name");
    let title = kid(p, "title")
        .and_then(title_text)
        .unwrap_or_else(|| title_of_name(name));
    out.push_str("<item><dataPathInt>DataParameters.");
    super::xml::escape(name, out);
    out.push_str("</dataPathInt><dataPathRus>ПараметрыДанных.");
    super::xml::escape(name, out);
    out.push_str("</dataPathRus><title>Параметры.");
    super::xml::escape(&title, out);
    out.push_str("</title>");

    let vt = kid(p, "valueType");
    let avs: Vec<_> = p
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "availableValue")
        .collect();
    let single_null_av = avs.len() == 1
        && kid(avs[0], "value").is_some_and(|v| {
            v.attribute(("http://www.w3.org/2001/XMLSchema-instance", "nil")) == Some("true")
        });
    let has_available_value = !avs.is_empty();
    let compare_kind = if single_null_av {
        let _ = write_param_value_type(vt, false, out);
        0
    } else {
        write_param_value_type(vt, has_available_value, out)
    };
    out.push_str("<isLeaf>true</isLeaf>");
    if compare_kind != 0 {
        out.push_str(&format!(
            "<availableCompareKind>{compare_kind}</availableCompareKind>"
        ));
    }
    if let Some(av_inner) = super::report_cd::build_available_values_inner(
        p,
        vt,
        Some(cfg),
        None,
        super::report_cd::XmlNsMode::ChildFields,
    )? {
        out.push_str("<availableValue>");
        out.push_str(&av_inner);
        out.push_str("</availableValue>");
    }
    if let Some(ip_node) = kid(p, "inputParameters") {
        let ip = super::report_cd::parse_input_params(
            ip_node,
            Some(cfg),
            None,
            super::report_cd::XmlNsMode::ChildFields,
        )?;
        ip.write_xml(out);
    }
    out.push_str("</item>");
    Ok(())
}

fn write_param_value_type(
    vt: Option<roxmltree::Node>,
    has_available_value: bool,
    out: &mut String,
) -> u32 {
    let Some(vt) = vt else {
        return if has_available_value { 51331 } else { 0 };
    };
    let types: Vec<&str> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
        .filter_map(|c| c.text())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if types.is_empty() {
        return if has_available_value { 51331 } else { 0 };
    }
    let core = "xmlns=\"http://v8.1c.ru/8.1/data/core\"";
    let cfg_ns = "xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise/current-config\"";
    out.push_str("<valueType>");
    let mut single_cmp: u32 = 0;
    for ty in &types {
        let local = ty.split_once(':').map(|(_, l)| l).unwrap_or(ty);
        if *ty == "xs:decimal" || local == "decimal" {
            out.push_str(&format!("<Type {core}>xs:decimal</Type>"));
            if let Some(nq) = kid(vt, "NumberQualifiers") {
                let digits = kid_text(nq, "Digits");
                let frac = kid_text(nq, "FractionDigits");
                let sign = kid_text(nq, "AllowedSign");
                out.push_str(&format!(
                    "<NumberQualifiers {core}><Digits>{}</Digits><FractionDigits>{}</FractionDigits><AllowedSign>{}</AllowedSign></NumberQualifiers>",
                    if digits.is_empty() { "0" } else { digits },
                    if frac.is_empty() { "0" } else { frac },
                    if sign.is_empty() { "Any" } else { sign },
                ));
            }
            single_cmp = 51391;
        } else if *ty == "xs:dateTime" || local == "dateTime" {
            out.push_str(&format!("<Type {core}>xs:dateTime</Type>"));
            let fr = kid(vt, "DateQualifiers")
                .map(|dq| kid_text(dq, "DateFractions"))
                .filter(|s| !s.is_empty())
                .unwrap_or("DateTime");
            out.push_str(&format!(
                "<DateQualifiers {core}><DateFractions>{fr}</DateFractions></DateQualifiers>"
            ));
            single_cmp = 51391;
        } else if *ty == "xs:boolean" || local == "boolean" {
            out.push_str(&format!("<Type {core}>xs:boolean</Type>"));
            single_cmp = 49155;
        } else if *ty == "xs:string" || local == "string" {
            out.push_str(&format!("<Type {core}>xs:string</Type>"));
            let (len, allowed) = if let Some(sq) = kid(vt, "StringQualifiers") {
                let l = kid_text(sq, "Length");
                let a = kid_text(sq, "AllowedLength");
                (
                    if l.is_empty() { "0" } else { l },
                    if a.is_empty() { "Variable" } else { a },
                )
            } else {
                ("0", "Variable")
            };
            out.push_str(&format!(
                "<StringQualifiers {core}><Length>{len}</Length><AllowedLength>{allowed}</AllowedLength></StringQualifiers>"
            ));
            single_cmp = if len == "0" { 1_033_280 } else { 1_035_519 };
        } else if local.contains("Ref.") {
            out.push_str(&format!("<Type {core} {cfg_ns}>d4p1:"));
            super::xml::escape(local, out);
            out.push_str("</Type>");
            single_cmp = 64387;
        } else if matches!(local, "UUID" | "Type") {
            out.push_str(&format!("<Type {core}>{local}</Type>"));
            single_cmp = 51331;
        } else {
            out.push_str(&format!("<Type {core}>"));
            super::xml::escape(local, out);
            out.push_str("</Type>");
            single_cmp = 0;
        }
    }
    out.push_str("</valueType>");
    if has_available_value {
        51331
    } else if types.len() == 1 {
        single_cmp
    } else {
        1_048_575
    }
}

pub(crate) fn fields_read(cfg: &Configuration, schema: &[u8]) -> bool {
    filter_fields(cfg, schema).is_ok()
}

pub(crate) fn available_fields(
    cfg: &Configuration,
    schema: &[u8],
) -> Result<Vec<Field>, QueryError> {
    filter_fields(cfg, schema).map(|(fields, _)| fields)
}

fn resource_paths(schema: &[u8]) -> Result<Vec<String>, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    Ok(doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "totalField")
        .map(|c| kid_text(c, "dataPath").to_string())
        .collect())
}

pub(crate) fn field_info(body: &[u8], schema: &[u8]) -> Result<String, QueryError> {
    let text = std::str::from_utf8(body).map_err(|_| unobserved("the request is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the request: {e}")))?;
    let r = doc.root_element();
    for (tag, want) in [
        ("fieldUse", "2"),
        ("setupObjectPath", ""),
        ("onlyWithUserAccess", "true"),
        ("onlyWithFeatureAccess", "true"),
        ("multipleFields", "true"),
    ] {
        let v = kid_text(r, tag);
        if v != want {
            return Err(unobserved(format!("getFieldInfo with {tag} {v}")));
        }
    }
    let path = kid_text(r, "fieldPath");
    let Some(name) = path
        .strip_prefix("ПараметрыДанных.")
        .filter(|n| !n.is_empty() && !n.contains('.'))
    else {
        return Err(unobserved(format!("getFieldInfo of the field {path}")));
    };
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let p = doc
        .root_element()
        .children()
        .find(|c| c.tag_name().name() == "parameter" && is(kid_text(*c, "name"), name))
        .ok_or_else(|| {
            unobserved(format!(
                "getFieldInfo of the parameter {name} not in the schema"
            ))
        })?;
    let name = kid_text(p, "name");
    let types: Vec<_> = kid(p, "valueType")
        .map(|t| {
            t.children()
                .filter(|c| c.tag_name().name() == "Type")
                .filter_map(|c| c.text())
                .collect()
        })
        .unwrap_or_default();
    let [ty] = types.as_slice() else {
        return Err(unobserved(format!(
            "getFieldInfo of the parameter {name} of a composite type"
        )));
    };
    let r = ty
        .split_once(':')
        .map(|(_, l)| l)
        .filter(|l| l.contains("Ref."))
        .ok_or_else(|| {
            unobserved(format!(
                "getFieldInfo of the parameter {name} of the type {ty}"
            ))
        })?;
    let title = kid(p, "title")
        .and_then(title_text)
        .unwrap_or_else(|| title_of_name(name));
    let mut out = String::from("<item><dataPathInt>DataParameters.");
    super::xml::escape(name, &mut out);
    out.push_str("</dataPathInt><dataPathRus>ПараметрыДанных.");
    super::xml::escape(name, &mut out);
    out.push_str("</dataPathRus><title>Параметры.");
    super::xml::escape(&title, &mut out);
    out.push_str(
        "</title><valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise/current-config\">d4p1:",
    );
    super::xml::escape(r, &mut out);
    out.push_str(
        "</Type></valueType><isLeaf>true</isLeaf><availableCompareKind>64387</availableCompareKind></item>",
    );
    Ok(answer(&out))
}

pub(crate) fn cached_fields(cfg: &Configuration, schema: &[u8]) -> Result<String, QueryError> {
    let (fields, with_params) = filter_fields(cfg, schema)?;
    let mut out = String::from("<fields><use>4</use>");
    for f in &fields {
        super::dcs::write_field_as(&mut out, f, FieldUse::Filter, true);
    }
    if with_params {
        out.push_str(
            "<field><dataPathInt>DataParameters</dataPathInt><dataPathRus>ПараметрыДанных</dataPathRus>\
<title>Параметры</title><isFolder>true</isFolder></field>",
        );
    }
    out.push_str("</fields>");
    Ok(out)
}

pub(crate) fn cached_selection_fields(
    cfg: &Configuration,
    schema: &[u8],
) -> Result<String, QueryError> {
    let (fields, _) = filter_fields(cfg, schema)?;
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let params: Vec<&str> = doc
        .root_element()
        .children()
        .filter(|c| c.tag_name().name() == "parameter")
        .map(|p| kid_text(p, "name"))
        .collect();
    let mut out = String::from("<fields><use>2</use>");
    let resources = resource_paths(schema)?;
    let of = |f: &&Field| resources.iter().any(|r| is(r, &f.int));
    let (res, plain): (Vec<&Field>, Vec<&Field>) = fields
        .iter()
        .filter(|f| !params.iter().any(|p| is(p, &f.int)))
        .partition(of);
    for f in plain {
        super::dcs::write_field_as(&mut out, f, FieldUse::Selection, true);
    }
    for f in res {
        let mut one = String::new();
        super::dcs::write_field_as(&mut one, f, FieldUse::Selection, true);
        let leaf = match f.kind {
            Kind::Num { .. } => "",
            _ => "<isLeaf>true</isLeaf>",
        };
        let mark = format!("</valueType><isResource>true</isResource>{leaf}");
        out.push_str(&if one.contains("</valueType><isLeaf>true</isLeaf>") {
            one.replace("</valueType><isLeaf>true</isLeaf>", &mark)
        } else {
            one.replace("</valueType>", "</valueType><isResource>true</isResource>")
        });
    }
    out.push_str("</fields>");
    Ok(out)
}

pub(crate) fn source_title(cfg: &Configuration, schema: &[u8], path: &str) -> Option<String> {
    let text = std::str::from_utf8(schema).ok()?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).ok()?;
    let set = doc
        .root_element()
        .children()
        .find(|c| c.tag_name().name() == "dataSet")?;
    let f = set
        .children()
        .find(|c| c.tag_name().name() == "field" && is(kid_text(*c, "dataPath"), path))?;
    if kid(f, "title").is_some() {
        return None;
    }
    let toks = tokens(kid_text(set, "query"));
    let sources = sources(cfg, &toks).ok()?;
    let columns = columns(&toks, &source_names(&sources)).ok()?;
    let (_, expr) = columns.iter().find(|(n, _)| is(n, kid_text(f, "field")))?;
    let ColExpr::Path(parts) = expr else {
        return None;
    };
    let names = source_names(&sources);
    if let Some(source) = sources.iter().find(|s| is(&s.alias, &parts[0]))
        && is(kid_text(f, "field"), &path_name(parts, &names))
        && let Some(t) = chain_title(cfg, source, parts)
    {
        return Some(t);
    }
    let [alias, attr] = parts.as_slice() else {
        return None;
    };
    let source = sources.iter().find(|s| is(&s.alias, alias))?;
    if source.table.is_some() || !matches!(source.object.kind, MdKind::Document | MdKind::Catalog) {
        return None;
    }
    let c = source.object.attributes().find(|c| is(&c.name, attr))?;
    c.synonym
        .0
        .iter()
        .find(|(l, _)| l == "ru")
        .map(|(_, t)| t.clone())
        .filter(|t| !t.is_empty())
}

pub(crate) fn filter_field(
    cfg: &Configuration,
    schema: &[u8],
    path: &str,
) -> Result<Option<(String, Option<String>)>, QueryError> {
    let (fields, _) = filter_fields(cfg, schema)?;
    Ok(fields.into_iter().find(|f| is(&f.int, path)).map(|f| {
        (
            source_title(cfg, schema, path).unwrap_or(f.title),
            f.folders,
        )
    }))
}

fn chain_title(cfg: &Configuration, source: &Source<'_>, parts: &[String]) -> Option<String> {
    if matches!(
        source.object.kind,
        MdKind::AccumulationRegister
            | MdKind::InformationRegister
            | MdKind::AccountingRegister
            | MdKind::CalculationRegister
    ) {
        return None;
    }
    let rest = parts.get(1..)?;
    let ts = match source.table.as_deref() {
        Some(t) => Some(child(source.object, ChildTag::TabularSection, t)?),
        None => None,
    };
    let skip = usize::from(
        ts.is_some() && rest.len() > 1 && (is(&rest[0], "Ссылка") || is(&rest[0], "Ref")),
    );
    if rest.len() - skip < 2 {
        return None;
    }
    let mut titles = Vec::new();
    for end in skip + 1..=rest.len() {
        let resolved = match ts {
            Some(ts) => tabular_section_path(cfg, source.object, ts, &rest[..end]).ok()?,
            None => object_path(cfg, source.object, &rest[..end]).ok()?,
        };
        titles.push(resolved.title?);
    }
    Some(titles.join("."))
}

fn filter_fields(cfg: &Configuration, schema: &[u8]) -> Result<(Vec<Field>, bool), QueryError> {
    filter_fields_ordered(cfg, schema, true)
}

fn filter_fields_ordered(
    cfg: &Configuration,
    schema: &[u8],
    sort: bool,
) -> Result<(Vec<Field>, bool), QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let root = doc.root_element();
    let sets: Vec<_> = root
        .children()
        .filter(|c| c.tag_name().name() == "dataSet")
        .collect();
    let [set] = sets.as_slice() else {
        return Err(unobserved(format!("{} data sets", sets.len())));
    };
    if set.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type")) != Some("DataSetQuery")
    {
        return Err(unobserved("a data set other than a query"));
    }
    let toks = tokens(kid_text(*set, "query"));
    let sources = sources(cfg, &toks)?;
    let names = source_names(&sources);
    let columns = columns(&toks, &names)?;
    let sub_columns = subquery_columns(&toks, &names);
    let totals: Vec<(String, String)> = root
        .children()
        .filter(|c| c.tag_name().name() == "totalField")
        .map(|c| {
            (
                kid_text(c, "dataPath").to_string(),
                kid_text(c, "expression").replace(' ', ""),
            )
        })
        .collect();
    let params: Vec<_> = root
        .children()
        .filter(|c| c.tag_name().name() == "parameter")
        .collect();
    let with_params = params.iter().any(|p| param_available_as_field(*p));
    let param_types = schema_param_types(cfg, &params);
    let mut fields = Vec::new();
    for f in set.children().filter(|c| c.tag_name().name() == "field") {
        if f.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            != Some("DataSetFieldField")
        {
            return Err(unobserved("a field of a data set of another kind"));
        }
        let path = kid_text(f, "dataPath").to_string();
        let field = kid_text(f, "field");
        let own_title = kid(f, "title").and_then(title_text);
        let found_col = columns
            .iter()
            .find(|(n, _)| is(n, field))
            .map(|(_, e)| (e, true))
            .or_else(|| {
                sub_columns
                    .iter()
                    .find(|(n, _)| is(n, field))
                    .map(|(_, e)| (e, false))
            });
        let Some((expr, is_outer_col)) = found_col else {
            let Some(p) = params.iter().find(|p| is(kid_text(**p, "name"), field)) else {
                let [source] = sources.as_slice() else {
                    return Err(unobserved(format!(
                        "the field {path} the query does not select"
                    )));
                };
                let Some(table) = source.table.as_deref() else {
                    return Err(unobserved(format!(
                        "the field {path} the query does not select"
                    )));
                };
                let Typed::Value(kind, _, _) =
                    register_field(cfg, source.object, Some(table), field)?
                else {
                    continue;
                };
                if matches!(kind, Kind::Ref(_)) {
                    fields.push(Field {
                        int: path.clone(),
                        rus: None,
                        title: own_title.unwrap_or_else(|| title_of_name(&path)),
                        kind,
                        predefined_name: false,
                        quick: false,
                        folders: None,
                        links: Vec::new(),
                        inputs: false,
                        type_link: None,
                    });
                    continue;
                }
                return Err(unobserved(format!(
                    "the field {path} of the virtual table not a reference"
                )));
            };
            let types: Vec<_> = kid(*p, "valueType")
                .map(|t| {
                    t.children()
                        .filter(|c| c.tag_name().name() == "Type")
                        .filter_map(|c| c.text())
                        .collect()
                })
                .unwrap_or_default();
            let [ty] = types.as_slice() else {
                return Err(unobserved(format!(
                    "the parameter {field} of a composite type"
                )));
            };
            let r = ty
                .split_once(':')
                .map(|(_, l)| l)
                .filter(|l| l.contains("Ref."))
                .ok_or_else(|| unobserved(format!("the parameter {field} of the type {ty}")))?;
            fields.push(Field {
                int: path.clone(),
                rus: None,
                title: own_title
                    .or_else(|| kid(*p, "title").and_then(title_text))
                    .unwrap_or_else(|| title_of_name(&path)),
                kind: Kind::Ref(r.to_string()),
                predefined_name: false,
                quick: false,
                folders: None,
                links: Vec::new(),
                inputs: false,
                type_link: None,
            });
            continue;
        };
        let parts = match expr {
            ColExpr::Expr(toks) => {
                let kind = expr_kind(cfg, &sources, param_types.as_deref(), toks, &path)?;
                let resource = totals
                    .iter()
                    .any(|(p, e)| is(p, &path) && is(e, &format!("Сумма({path})")));
                let kind = match kind {
                    Kind::Num {
                        digits, fraction, ..
                    } if resource && digits > 0 => Kind::Num {
                        digits: 38,
                        fraction,
                        nonnegative: false,
                    },
                    Kind::Num { .. } => kind,
                    _ if resource => {
                        return Err(unobserved(format!("the resource {path} not a number")));
                    }
                    k => k,
                };
                fields.push(Field {
                    int: path.clone(),
                    rus: None,
                    title: own_title.unwrap_or_else(|| title_of_name(&path)),
                    kind,
                    predefined_name: false,
                    quick: false,
                    folders: None,
                    links: Vec::new(),
                    inputs: is_outer_col,
                    type_link: None,
                });
                continue;
            }
            ColExpr::Path(parts) => parts,
        };
        let source = sources
            .iter()
            .find(|s| is(&s.alias, &parts[0]))
            .ok_or_else(|| unobserved(format!("the source {} of {path}", parts[0])))?;
        let mut own_title = own_title;
        let mut links = Vec::new();
        let implicit = is(field, &path_name(parts, &names));
        let auto_alias = implicit || parts.last().is_some_and(|last| is(field, last));
        let chain = if implicit && own_title.is_none() {
            chain_title(cfg, source, parts)
        } else {
            None
        };
        let mut merged_edit: Option<(bool, Option<String>)> = None;
        let is_register = matches!(
            source.object.kind,
            MdKind::AccumulationRegister
                | MdKind::InformationRegister
                | MdKind::AccountingRegister
                | MdKind::CalculationRegister
        );
        let typed = if let Some(ts_name) = source.table.as_deref()
            && let Some(ts) = child(source.object, ChildTag::TabularSection, ts_name)
        {
            let resolved = tabular_section_path(cfg, source.object, ts, &parts[1..])?;
            if is_outer_col {
                let prefix_len = parts.len() - 1;
                for (p, f, m) in resolved.links {
                    if columns.iter().any(|(n, e)| {
                        is(n, &f)
                            && matches!(e, ColExpr::Path(c) if c.len() == prefix_len + 1
                                && c[..prefix_len].iter().zip(&parts[..prefix_len]).all(|(a, b)| is(a, b))
                                && is(&c[prefix_len], &f))
                    }) {
                        links.push((p, f, m));
                    }
                }
            }
            if own_title.is_none() && auto_alias {
                own_title = resolved.title;
            }
            merged_edit = resolved.merged_edit;
            resolved.typed
        } else if !is_register && source.table.is_none() {
            let resolved = object_path(cfg, source.object, &parts[1..])?;
            if is_outer_col {
                let prefix_len = parts.len() - 1;
                for (p, f, m) in resolved.links {
                    if columns.iter().any(|(n, e)| {
                        is(n, &f)
                            && matches!(e, ColExpr::Path(c) if c.len() == prefix_len + 1
                                && c[..prefix_len].iter().zip(&parts[..prefix_len]).all(|(a, b)| is(a, b))
                                && is(&c[prefix_len], &f))
                    }) {
                        links.push((p, f, m));
                    }
                }
            }
            if own_title.is_none() && auto_alias {
                own_title = resolved.title;
            }
            merged_edit = resolved.merged_edit;
            resolved.typed
        } else if parts.len() > 2 {
            let base = register_field(cfg, source.object, source.table.as_deref(), &parts[1])?;
            if let Typed::Value(ref k, _, _) = base {
                let resolved = deref_kind(cfg, k, &parts[2..])?;
                if own_title.is_none() && auto_alias {
                    own_title = resolved.title;
                }
                merged_edit = resolved.merged_edit;
                resolved.typed
            } else {
                return Err(unobserved(format!("the fields of the field {path}")));
            }
        } else if parts.len() != 2 {
            return Err(unobserved(format!("the fields of the field {path}")));
        } else {
            if let Some(table) = source.table.as_deref()
                && own_title.is_none()
            {
                own_title = register_title(source.object, table, &parts[1]);
            }
            register_field(cfg, source.object, source.table.as_deref(), &parts[1])?
        };
        let (kind, own, own_ref) = match typed {
            Typed::Storage => continue,
            Typed::Value(k, c, r) => (k, c, r),
        };
        let resource = totals
            .iter()
            .any(|(p, e)| is(p, &path) && is(e, &format!("Сумма({path})")));
        let kind = match kind {
            Kind::Num {
                digits, fraction, ..
            } if resource && digits > 0 => Kind::Num {
                digits: 38,
                fraction,
                nonnegative: false,
            },
            Kind::Num { .. } if resource => kind,
            _ if resource => return Err(unobserved(format!("the resource {path} not a number"))),
            k => k,
        };
        let (quick, folders) = if !is_outer_col {
            (false, None)
        } else if let Some(edit) = merged_edit {
            edit
        } else {
            leaf_edit_info(cfg, &kind, own, own_ref)?
        };
        fields.push(Field {
            int: path.clone(),
            rus: None,
            title: chain.or(own_title).unwrap_or_else(|| title_of_name(&path)),
            kind,
            predefined_name: false,
            quick,
            folders,
            links,
            inputs: is_outer_col,
            type_link: None,
        });
    }
    if sort {
        fields.sort_by_cached_key(|f| bsl_prim::fold_name(&f.title).replace('ё', "е"));
    }
    Ok((fields, with_params))
}

const XSI_NS: &str = "http://www.w3.org/2001/XMLSchema-instance";

fn is_object_dataset_schema(schema: &[u8]) -> Result<bool, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let sets: Vec<_> = doc
        .root_element()
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "dataSet")
        .collect();
    if sets.is_empty() {
        return Ok(false);
    }
    fn all_object(n: roxmltree::Node) -> bool {
        match n.attribute((XSI_NS, "type")) {
            Some("DataSetObject") => true,
            Some("DataSetUnion") => {
                let items: Vec<_> = n
                    .children()
                    .filter(|c| c.is_element() && c.tag_name().name() == "item")
                    .collect();
                !items.is_empty() && items.into_iter().all(all_object)
            }
            _ => false,
        }
    }
    Ok(sets.into_iter().all(all_object))
}

#[derive(Clone, Debug)]
struct ObjectTypeInfo {
    xml: Option<String>,
    has_ref_children: bool,
    has_date: bool,
    date_fractions: String,
    is_numeric_or_untyped: bool,
    has_unlimited_string: bool,
    raw_compare_kind: u32,
}

impl ObjectTypeInfo {
    fn empty() -> Self {
        Self {
            xml: None,
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: true,
            has_unlimited_string: false,
            raw_compare_kind: 1_048_575,
        }
    }

    fn number_unbounded() -> Self {
        Self {
            xml: Some(String::from(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:decimal</Type>\
                 <NumberQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Digits>0</Digits>\
                 <FractionDigits>0</FractionDigits><AllowedSign>Any</AllowedSign></NumberQualifiers></valueType>",
            )),
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: true,
            has_unlimited_string: false,
            raw_compare_kind: 51_391,
        }
    }

    fn date(fractions: &str) -> Self {
        Self {
            xml: Some(format!(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:dateTime</Type>\
                 <DateQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><DateFractions>{fractions}</DateFractions></DateQualifiers></valueType>"
            )),
            has_ref_children: false,
            has_date: true,
            date_fractions: fractions.to_string(),
            is_numeric_or_untyped: false,
            has_unlimited_string: false,
            raw_compare_kind: 51_391,
        }
    }

    fn string(len: usize) -> Self {
        Self {
            xml: Some(format!(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:string</Type>\
                 <StringQualifiers xmlns=\"http://v8.1c.ru/8.1/data/core\"><Length>{len}</Length>\
                 <AllowedLength>Variable</AllowedLength></StringQualifiers></valueType>"
            )),
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: false,
            has_unlimited_string: len == 0,
            raw_compare_kind: if len == 0 { 1_033_280 } else { 1_035_519 },
        }
    }

    fn boolean() -> Self {
        Self {
            xml: Some(String::from(
                "<valueType><Type xmlns=\"http://v8.1c.ru/8.1/data/core\">xs:boolean</Type></valueType>",
            )),
            has_ref_children: false,
            has_date: false,
            date_fractions: String::from("DateTime"),
            is_numeric_or_untyped: false,
            has_unlimited_string: false,
            raw_compare_kind: 49_155,
        }
    }
}

fn is_ref_type_with_attrs(local: &str) -> bool {
    if local.starts_with("EnumRef.") || local == "EnumRef" {
        return false;
    }
    local.contains("Ref.")
        || matches!(
            local,
            "CatalogRef"
                | "DocumentRef"
                | "ChartOfCharacteristicTypesRef"
                | "ChartOfAccountsRef"
                | "ChartOfCalculationTypesRef"
                | "BusinessProcessRef"
                | "TaskRef"
                | "ExchangePlanRef"
                | "AnyRef"
        )
}

fn analyze_object_value_type(vt: Option<roxmltree::Node>) -> Result<ObjectTypeInfo, QueryError> {
    let Some(vt) = vt else {
        return Ok(ObjectTypeInfo::empty());
    };
    let types: Vec<_> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Type")
        .collect();
    let type_sets: Vec<_> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeSet")
        .collect();
    let type_ids: Vec<_> = vt
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "TypeId")
        .collect();
    if types.is_empty() && type_sets.is_empty() && type_ids.is_empty() {
        return Ok(ObjectTypeInfo::empty());
    }
    let mut xml = String::new();
    super::report_cd::write_value_type(
        Some(vt),
        "valueType",
        super::report_cd::XmlNsMode::ChildFields,
        &mut xml,
    )?;

    let mut has_ref_children = false;
    let mut has_date = false;
    let mut date_fractions = String::from("DateTime");
    let mut has_num = false;
    let mut has_unlimited_string = false;
    let mut has_uncomparable = false;
    let mut mask: u32 = 0;

    for t in &types {
        let raw = t.text().unwrap_or("").trim();
        let local = raw.split_once(':').map(|(_, l)| l).unwrap_or(raw);
        if raw == "xs:decimal" || local == "decimal" {
            has_num = true;
            mask |= 51_391;
        } else if raw == "xs:dateTime" || local == "dateTime" {
            has_date = true;
            if let Some(dq) = kid(vt, "DateQualifiers") {
                let fr = kid_text(dq, "DateFractions").trim();
                if !fr.is_empty() {
                    date_fractions = fr.to_string();
                }
            }
            mask |= 51_391;
        } else if raw == "xs:boolean" || local == "boolean" {
            mask |= 49_155;
        } else if raw == "xs:string" || local == "string" {
            let len: usize = kid(vt, "StringQualifiers")
                .map(|sq| kid_text(sq, "Length").trim().parse().unwrap_or(0))
                .unwrap_or(0);
            if len == 0 {
                has_unlimited_string = true;
            } else {
                mask |= 1_035_519;
            }
        } else if raw == "xs:base64Binary" || local == "base64Binary" {
            let len: usize = kid(vt, "BinaryDataQualifiers")
                .map(|bq| kid_text(bq, "Length").trim().parse().unwrap_or(0))
                .unwrap_or(0);
            if len == 0 {
                has_uncomparable = true;
            } else {
                mask |= 51_331;
            }
        } else if is_ref_type_with_attrs(local) {
            has_ref_children = true;
            mask |= 64_387;
        } else if local.starts_with("EnumRef.") {
            mask |= 64_387;
        } else if matches!(local, "UUID" | "Type") {
            mask |= 51_331;
        } else if matches!(
            local,
            "ValueStorage" | "StandardPeriod" | "StandardBeginningDate"
        ) {
            has_uncomparable = true;
        }
    }
    for ts in &type_sets {
        let raw = ts.text().unwrap_or("").trim();
        let local = raw.split_once(':').map(|(_, l)| l).unwrap_or(raw);
        if is_ref_type_with_attrs(local) {
            has_ref_children = true;
            mask |= 64_387;
        } else if local == "EnumRef" {
            mask |= 64_387;
        }
    }

    let raw_compare_kind = if has_unlimited_string {
        1_033_280
    } else if has_uncomparable && mask == 0 {
        0
    } else {
        mask
    };

    Ok(ObjectTypeInfo {
        xml: Some(xml),
        has_ref_children,
        has_date,
        date_fractions,
        is_numeric_or_untyped: has_num,
        has_unlimited_string,
        raw_compare_kind,
    })
}

fn infer_calc_expr_type(expr: &str, known: &[ObjectField]) -> ObjectTypeInfo {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return ObjectTypeInfo::empty();
    }
    let folded = bsl_prim::fold_name(trimmed);
    if matches!(folded.as_str(), "истина" | "ложь" | "true" | "false") {
        return ObjectTypeInfo::boolean();
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        if !inner.contains('"') {
            return ObjectTypeInfo::string(inner.chars().count());
        }
    }
    if trimmed.parse::<f64>().is_ok() {
        return ObjectTypeInfo::number_unbounded();
    }
    if let Some(f) = known.iter().find(|f| is(&f.data_path, trimmed)) {
        return f.ty.clone();
    }
    if let Some(open) = trimmed.find('(')
        && trimmed.ends_with(')')
    {
        let fn_name = bsl_prim::fold_name(trimmed[..open].trim());
        let args_str = &trimmed[open + 1..trimmed.len() - 1];
        if matches!(
            fn_name.as_str(),
            "началопериода" | "beginofperiod" | "конецпериода" | "endofperiod"
        ) {
            let parts: Vec<&str> = args_str.split(',').collect();
            let fr = parts
                .get(1)
                .map(|s| bsl_prim::fold_name(s.trim().trim_matches('"')))
                .filter(|p| {
                    matches!(
                        p.as_str(),
                        "день"
                            | "day"
                            | "неделя"
                            | "week"
                            | "декада"
                            | "tendays"
                            | "месяц"
                            | "month"
                            | "квартал"
                            | "quarter"
                            | "полугодие"
                            | "halfyear"
                            | "год"
                            | "year"
                    )
                })
                .map(|_| "Date")
                .unwrap_or("DateTime");
            return ObjectTypeInfo::date(fr);
        }
        if matches!(
            fn_name.as_str(),
            "сумма" | "sum" | "количество" | "count" | "среднее" | "avg"
        ) {
            return ObjectTypeInfo::number_unbounded();
        }
        if matches!(fn_name.as_str(), "представление" | "presentation") {
            return ObjectTypeInfo::string(0);
        }
    }
    if trimmed.contains('+') {
        let mut saw_str = false;
        let mut saw_num = false;
        for part in trimmed.split('+') {
            let t = infer_calc_expr_type(part, known);
            if t.has_unlimited_string || t.raw_compare_kind == 1_035_519 {
                saw_str = true;
            } else if t.is_numeric_or_untyped && t.xml.is_some() {
                saw_num = true;
            }
        }
        if saw_str && !saw_num {
            return ObjectTypeInfo::string(0);
        }
        if saw_num {
            return ObjectTypeInfo::number_unbounded();
        }
    }
    if trimmed.contains('-') || trimmed.contains('*') || trimmed.contains('/') {
        return ObjectTypeInfo::number_unbounded();
    }
    ObjectTypeInfo::empty()
}

#[derive(Clone, Debug)]
struct ObjectField {
    data_path: String,
    title: String,
    ty: ObjectTypeInfo,
    is_calculated: bool,
    is_folder: bool,
    is_table: bool,
    has_date: bool,
    date_fractions: String,
    is_numeric_or_untyped: bool,
    use_field: bool,
    use_condition: bool,
    use_order: bool,
    use_group: bool,
    available_value_xml: Option<String>,
    single_null_av: bool,
    input_params: super::report_cd::InputParams,
}

impl ObjectField {
    fn allowed_for(&self, field_use: u8) -> bool {
        match field_use {
            0 | 4 | 9 => self.use_field,
            1 => self.use_group,
            2 => self.use_condition,
            3 => self.use_condition && self.use_field,
            5 => self.use_order,
            7 | 8 => true,
            _ => false,
        }
    }
}

fn read_use_restrictions(n: roxmltree::Node) -> (bool, bool, bool, bool) {
    let Some(ur) = kid(n, "useRestriction") else {
        return (true, true, true, true);
    };
    let flag = |name: &str| {
        kid(ur, name)
            .and_then(|c| c.text())
            .is_none_or(|t| !t.trim().eq_ignore_ascii_case("true"))
    };
    (
        flag("field"),
        flag("condition"),
        flag("group"),
        flag("order"),
    )
}

fn read_field_available_value(
    cfg: &Configuration,
    n: roxmltree::Node,
    vt: Option<roxmltree::Node>,
) -> Result<(Option<String>, bool), QueryError> {
    let avs: Vec<_> = n
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "availableValue")
        .collect();
    if avs.is_empty() {
        return Ok((None, false));
    }
    let single_null = avs.len() == 1
        && kid(avs[0], "value").is_some_and(|v| v.attribute((XSI_NS, "nil")) == Some("true"));
    let xml = super::report_cd::build_available_values_inner(
        n,
        vt,
        Some(cfg),
        None,
        super::report_cd::XmlNsMode::ChildFields,
    )?;
    Ok((xml, single_null))
}

fn excluded_hierarchical_datasets(root: roxmltree::Node) -> Vec<String> {
    let mut self_links: Vec<(String, String)> = Vec::new();
    let mut other_links: Vec<(String, String)> = Vec::new();
    for link in root
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "dataSetLink")
    {
        let src = kid_text(link, "sourceDataSet").trim();
        let dst = kid_text(link, "destinationDataSet").trim();
        let parent_expr = kid_text(link, "parentExpression").trim();
        if dst.is_empty() || parent_expr.is_empty() {
            continue;
        }
        if is(src, dst) {
            self_links.push((dst.to_string(), parent_expr.to_string()));
        } else {
            other_links.push((dst.to_string(), parent_expr.to_string()));
        }
    }
    let mut excluded = Vec::new();
    for (dst, pexpr) in &self_links {
        if self_links.iter().filter(|(d, _)| is(d, dst)).count() == 1
            && other_links.iter().any(|(d, p)| is(d, dst) && is(p, pexpr))
        {
            excluded.push(dst.clone());
        }
    }
    excluded
}

fn collect_object_dataset_fields(
    cfg: &Configuration,
    schema: &[u8],
    field_use: u8,
) -> Result<Vec<ObjectField>, QueryError> {
    let text = std::str::from_utf8(schema).map_err(|_| unobserved("the schema is not UTF-8"))?;
    let doc = xml_tree::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
        .map_err(|e| unobserved(format!("the schema: {e}")))?;
    let root = doc.root_element();
    let excluded = excluded_hierarchical_datasets(root);

    let mut ds_fields: Vec<ObjectField> = Vec::new();
    fn visit_dataset(
        cfg: &Configuration,
        ds: roxmltree::Node,
        excluded: &[String],
        out: &mut Vec<ObjectField>,
    ) -> Result<(), QueryError> {
        let ds_name = kid_text(ds, "name").trim();
        if excluded.iter().any(|e| is(e, ds_name)) {
            return Ok(());
        }
        if ds.attribute((XSI_NS, "type")) == Some("DataSetUnion") {
            for item in ds
                .children()
                .filter(|c| c.is_element() && c.tag_name().name() == "item")
            {
                visit_dataset(cfg, item, excluded, out)?;
            }
            return Ok(());
        }
        for f in ds
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == "field")
        {
            let ftype = f.attribute((XSI_NS, "type")).unwrap_or("DataSetFieldField");
            let dp = kid_text(f, "dataPath").trim();
            let data_path = if dp.is_empty() {
                kid_text(f, "field").trim()
            } else {
                dp
            };
            if data_path.is_empty() {
                continue;
            }
            let title = kid(f, "title")
                .and_then(super::report_cd::title_text)
                .unwrap_or_else(|| super::report_cd::name_to_synonym(data_path));
            let (use_field, use_condition, use_group, use_order) = read_use_restrictions(f);
            if ftype == "DataSetFieldFolder" {
                if !out.iter().any(|x| is(&x.data_path, data_path)) {
                    out.push(ObjectField {
                        data_path: data_path.to_string(),
                        title,
                        ty: ObjectTypeInfo::empty(),
                        is_calculated: false,
                        is_folder: true,
                        is_table: false,
                        has_date: false,
                        date_fractions: String::from("DateTime"),
                        is_numeric_or_untyped: false,
                        use_field,
                        use_condition,
                        use_order,
                        use_group,
                        available_value_xml: None,
                        single_null_av: false,
                        input_params: super::report_cd::InputParams::default(),
                    });
                }
                continue;
            }
            let vt = kid(f, "valueType");
            let ty = analyze_object_value_type(vt)?;
            let is_table = ftype == "DataSetFieldNestedDataSet";
            let (available_value_xml, single_null_av) = read_field_available_value(cfg, f, vt)?;
            let input_params = match kid(f, "inputParameters") {
                Some(ip) => super::report_cd::parse_input_params(
                    ip,
                    Some(cfg),
                    None,
                    super::report_cd::XmlNsMode::ChildFields,
                )?,
                None => super::report_cd::InputParams::default(),
            };
            if let Some(existing) = out.iter_mut().find(|x| is(&x.data_path, data_path)) {
                existing.ty.has_ref_children |= ty.has_ref_children;
                existing.ty.has_date |= ty.has_date;
                existing.has_date |= ty.has_date;
                existing.is_table |= is_table;
                existing.ty.has_unlimited_string |= ty.has_unlimited_string;
                if existing.ty.has_unlimited_string {
                    existing.ty.raw_compare_kind = 1_033_280;
                } else {
                    existing.ty.raw_compare_kind &= ty.raw_compare_kind;
                }
                if existing.input_params.is_empty() && !input_params.is_empty() {
                    existing.input_params = input_params;
                }
            } else {
                let has_date = ty.has_date;
                let date_fractions = ty.date_fractions.clone();
                let is_numeric_or_untyped = ty.is_numeric_or_untyped;
                out.push(ObjectField {
                    data_path: data_path.to_string(),
                    title,
                    ty,
                    is_calculated: false,
                    is_folder: false,
                    is_table,
                    has_date,
                    date_fractions,
                    is_numeric_or_untyped,
                    use_field,
                    use_condition,
                    use_order,
                    use_group,
                    available_value_xml,
                    single_null_av,
                    input_params,
                });
            }
        }
        Ok(())
    }
    for ds in root
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "dataSet")
    {
        visit_dataset(cfg, ds, &excluded, &mut ds_fields)?;
    }

    let mut calc_fields: Vec<ObjectField> = Vec::new();
    for cf in root
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "calculatedField")
    {
        let data_path = kid_text(cf, "dataPath").trim();
        if data_path.is_empty() {
            continue;
        }
        let title = kid(cf, "title")
            .and_then(super::report_cd::title_text)
            .unwrap_or_else(|| super::report_cd::name_to_synonym(data_path));
        let (use_field, use_condition, use_group, use_order) = read_use_restrictions(cf);
        let vt = kid(cf, "valueType");
        let explicit_ty = analyze_object_value_type(vt)?;
        let ty = if explicit_ty.xml.is_some() {
            explicit_ty
        } else {
            let mut known = ds_fields.clone();
            known.extend(calc_fields.iter().cloned());
            infer_calc_expr_type(kid_text(cf, "expression"), &known)
        };
        let (available_value_xml, single_null_av) = read_field_available_value(cfg, cf, vt)?;
        let input_params = match kid(cf, "inputParameters") {
            Some(ip) => super::report_cd::parse_input_params(
                ip,
                Some(cfg),
                None,
                super::report_cd::XmlNsMode::ChildFields,
            )?,
            None => super::report_cd::InputParams::default(),
        };
        let has_date = ty.has_date;
        let date_fractions = ty.date_fractions.clone();
        let is_numeric_or_untyped = ty.is_numeric_or_untyped;
        calc_fields.push(ObjectField {
            data_path: data_path.to_string(),
            title,
            ty,
            is_calculated: true,
            is_folder: false,
            is_table: false,
            has_date,
            date_fractions,
            is_numeric_or_untyped,
            use_field,
            use_condition,
            use_order,
            use_group,
            available_value_xml,
            single_null_av,
            input_params,
        });
    }

    let mut combined: Vec<ObjectField> = Vec::new();
    for cf in calc_fields {
        if cf.allowed_for(field_use) {
            combined.push(cf);
        }
    }
    for df in ds_fields {
        if field_use != 8 && combined.iter().any(|c| is(&c.data_path, &df.data_path)) {
            continue;
        }
        if df.allowed_for(field_use) {
            combined.push(df);
        }
    }
    Ok(combined)
}

fn write_object_dataset_root_fields(
    cfg: &Configuration,
    schema: &[u8],
    field_use: u8,
    sort: bool,
    out: &mut String,
    added: &mut Vec<(String, bool)>,
) -> Result<(), QueryError> {
    let resources = resource_paths(schema)?;
    let fields = collect_object_dataset_fields(cfg, schema, field_use)?;
    let want_compare = matches!(field_use, 2 | 3 | 4 | 9);

    struct ReadyItem {
        data_path: String,
        title: String,
        is_resource: bool,
        is_leaf: bool,
        xml: String,
    }
    let mut items: Vec<ReadyItem> = Vec::new();
    for f in fields {
        let in_totals = resources.iter().any(|r| is(r, &f.data_path));
        let is_resource = if f.is_calculated {
            field_use != 2 && in_totals
        } else {
            !matches!(field_use, 2 | 7 | 8) && in_totals
        };
        let compare_kind = if want_compare && !f.is_folder {
            if f.available_value_xml.is_some() {
                if f.single_null_av { 0 } else { 51_331 }
            } else {
                f.ty.raw_compare_kind
            }
        } else {
            0
        };
        if matches!(field_use, 2..=4) && !f.is_folder && compare_kind == 0 {
            continue;
        }
        let is_leaf = if f.is_folder {
            false
        } else if f.is_calculated {
            !(is_resource && !matches!(field_use, 2 | 7 | 8) && f.is_numeric_or_untyped)
        } else {
            let mut leaf = !f.ty.has_ref_children && !f.is_table;
            if is_resource && !matches!(field_use, 2 | 7 | 8) && f.is_numeric_or_untyped {
                leaf = false;
            }
            if f.has_date && (field_use < 6 || field_use == 9) {
                leaf = false;
            }
            leaf
        };

        let mut item = String::from("<item><dataPathInt>");
        super::xml::escape(&f.data_path, &mut item);
        item.push_str("</dataPathInt><title>");
        super::xml::escape(&f.title, &mut item);
        item.push_str("</title>");
        if !f.is_folder
            && let Some(vt_xml) = &f.ty.xml
        {
            item.push_str(vt_xml);
        }
        if is_resource {
            item.push_str("<isResource>true</isResource>");
        }
        if f.is_folder {
            item.push_str("<isFolder>true</isFolder>");
        }
        if f.is_table {
            item.push_str("<isTable>true</isTable>");
        }
        if is_leaf {
            item.push_str("<isLeaf>true</isLeaf>");
        }
        if want_compare && compare_kind != 0 {
            item.push_str(&format!(
                "<availableCompareKind>{compare_kind}</availableCompareKind>"
            ));
        }
        if want_compare && let Some(av_xml) = &f.available_value_xml {
            item.push_str("<availableValue>");
            item.push_str(av_xml);
            item.push_str("</availableValue>");
        }
        if want_compare {
            f.input_params.write_xml(&mut item);
        }
        if field_use == 1 && f.has_date && !f.is_folder {
            item.push_str(
                "<isDateAdditionAvailable xsi:type=\"xs:boolean\">true</isDateAdditionAvailable>",
            );
        }
        item.push_str("</item>");
        items.push(ReadyItem {
            data_path: f.data_path,
            title: f.title,
            is_resource,
            is_leaf,
            xml: item,
        });
    }

    if sort {
        items.sort_by_cached_key(|i| {
            (
                i.is_resource,
                bsl_prim::fold_name(&i.title).replace('ё', "е"),
            )
        });
    }
    for i in items {
        out.push_str(&i.xml);
        added.push((i.data_path, i.is_leaf));
    }
    Ok(())
}
