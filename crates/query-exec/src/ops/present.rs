use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering;

use query_ir::host::PresentationInput;
use query_ir::totals::{HierDepSpec, HierarchyMode};
use query_ir::{ExecError, PresentTarget, QStr, QType, QValue, RefAtom, StmtL};
use query_syntax::{Func, Lang};

use super::{Cx, MemBudget, fatal};
use crate::host::{ExecHost, MissingPresentation};
use crate::model::{HashModel, block, value_model};
use crate::source::{DataSource, Row};

pub(crate) trait Presenter {
    fn lang(&self) -> Lang;
    fn type_name(&self, atom: RefAtom) -> String;
    fn host_presentation(&self, input: &PresentationInput) -> Result<QStr, ExecError>;
    fn host_presentation_of_missing(
        &self,
        input: &PresentationInput,
    ) -> Result<Option<MissingPresentation>, ExecError>;
    fn leaves(
        &self,
        target: &PresentTarget,
        v: &QValue,
        src: &dyn DataSource,
    ) -> Result<bool, ExecError>;
}

pub(crate) struct HostPresenter<'a> {
    pub host: &'a dyn ExecHost,
    pub null_tested: Vec<query_ir::QTableId>,
    pub null_beside: std::cell::Cell<bool>,
}

impl Presenter for HostPresenter<'_> {
    fn lang(&self) -> Lang {
        self.host.lang()
    }

    fn type_name(&self, atom: RefAtom) -> String {
        self.host.schema().ref_info(atom).name.clone()
    }

    fn host_presentation(&self, input: &PresentationInput) -> Result<QStr, ExecError> {
        self.host.presentation(input).map_err(ExecError::Host)
    }

    fn host_presentation_of_missing(
        &self,
        input: &PresentationInput,
    ) -> Result<Option<MissingPresentation>, ExecError> {
        let given =
            (self.host.presentation_of_missing(input).transpose()).map_err(ExecError::Host)?;
        if matches!(given, Some(MissingPresentation::NullBesideReference { .. })) {
            self.null_beside.set(true);
            if input.table.is_some_and(|t| self.null_tested.contains(&t)) {
                return Err(null_beside_tested());
            }
        }
        Ok(given)
    }

    fn leaves(
        &self,
        target: &PresentTarget,
        v: &QValue,
        src: &dyn DataSource,
    ) -> Result<bool, ExecError> {
        let refs = std::slice::from_ref(v);
        Ok(!left_of(&target.restrictions, refs, self.host, src)?.is_empty())
    }
}

fn left_of(
    restrictions: &[query_ir::PresentRestriction],
    refs: &[QValue],
    host: &dyn ExecHost,
    src: &dyn DataSource,
) -> Result<HashSet<[u8; 16]>, ExecError> {
    let ctx = crate::access::quiet_host(host);
    let mut left: Option<HashSet<[u8; 16]>> = None;
    for restriction in restrictions {
        let mut seen = HashSet::new();
        for predicate in &restriction.predicates {
            seen.extend(crate::access::visible(
                restriction,
                predicate,
                refs,
                src,
                host,
                &ctx,
            )?);
        }
        left = Some(match left {
            Some(left) => &left & &seen,
            None => seen,
        });
    }
    Ok(left.unwrap_or_default())
}

pub(crate) fn null_beside_tested() -> ExecError {
    ExecError::Later {
        what: "ЕСТЬ NULL от представления из подзапроса или временной таблицы, когда обработчик полей назвал «Ссылка» не первой",
        stage: "Q3",
    }
}

pub(crate) struct PresentCache {
    cache: HashMap<(u32, [u8; 16]), QValue>,
    cache_model: HashModel,
    sys_cache: HashMap<(platform_catalog::TypeIdx, u32), QValue>,
    sys_model: HashModel,
    held: u64,
}

impl PresentCache {
    pub(crate) fn new() -> PresentCache {
        PresentCache {
            cache: HashMap::new(),
            cache_model: HashModel::new(
                (std::mem::size_of::<(u32, [u8; 16])>() + crate::model::VALUE_SIZE) as u64,
            ),
            sys_cache: HashMap::new(),
            sys_model: HashModel::new(
                (std::mem::size_of::<(platform_catalog::TypeIdx, u32)>() + crate::model::VALUE_SIZE)
                    as u64,
            ),
            held: 0,
        }
    }

    pub(crate) fn clear(&mut self, mem: &MemBudget<'_>) {
        self.cache = HashMap::new();
        self.cache_model = HashModel::new(
            (std::mem::size_of::<(u32, [u8; 16])>() + crate::model::VALUE_SIZE) as u64,
        );
        self.sys_cache = HashMap::new();
        self.sys_model = HashModel::new(
            (std::mem::size_of::<(platform_catalog::TypeIdx, u32)>() + crate::model::VALUE_SIZE)
                as u64,
        );
        let held = std::mem::take(&mut self.held);
        if held > 0 {
            mem.shrink(held);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Inline {
    Function,
    Field,
    Beside,
}

pub(crate) fn eval_inline(
    f: Func,
    ty: &QType,
    v: &QValue,
    form: Inline,
    cx: &Cx<'_>,
) -> Result<QValue, ExecError> {
    let Some(presenter) = cx.presenter else {
        return Err(ExecError::Later {
            what: "ПРЕДСТАВЛЕНИЕ без хоста",
            stage: "Q3",
        });
    };
    let Some(cache_cell) = cx.present.as_ref() else {
        return Err(fatal("inline presentation without cache"));
    };
    if form == Inline::Field
        && match v {
            QValue::Ref { table, .. } => {
                (cx.present_targets.iter()).any(|t| t.number == *table && is_enumeration(t))
            }
            other => !matches!(other, QValue::Type(_)),
        }
    {
        return Ok(QValue::Null);
    }
    let kept = f == Func::RefPresentation && ty.atom_count() > 0;
    Ok(match v {
        QValue::Null => QValue::Null,
        QValue::Undefined if ty.references_alone() => QValue::Null,
        QValue::Undefined | QValue::Bool(_) | QValue::Number(_) | QValue::Date(_) if kept => {
            v.clone()
        }
        QValue::Undefined => string(""),
        QValue::String(_) => v.clone(),
        QValue::Bool(_) | QValue::Number(_) | QValue::Date(_) => {
            QValue::String(QStr(crate::eval::text_of_charged(v, &cx.mem)?.into()))
        }
        QValue::Ref { table, id } => {
            let key = |found| match (found, form) {
                (true, _) => (*table, *id),
                (false, Inline::Function) => (*table | 1 << 30, *id),
                (false, Inline::Field) => (*table | 2 << 30, *id),
                (false, Inline::Beside) => (*table | 3 << 30, *id),
            };
            {
                let state = (cache_cell.try_borrow())
                    .map_err(|_| fatal("re-entrant inline presentation cache"))?;
                let hit = (state.cache.get(&key(true))).or_else(|| state.cache.get(&key(false)));
                if let Some(hit) = hit {
                    return Ok(hit.clone());
                }
            }
            let (s, found) = inline_reference(v, *table, id, form, presenter, cx)?;
            let key = key(found);
            let val_bytes = value_model(&s);
            cx.mem.check_value(val_bytes)?;
            let mut state = cache_cell
                .try_borrow_mut()
                .map_err(|_| fatal("re-entrant inline presentation cache"))?;
            let growth = state.cache_model.growth();
            let total = growth.saturating_add(val_bytes);
            cx.mem.grow(total)?;
            state.held = state.held.saturating_add(total);
            state.cache.insert(key, s.clone());
            let old = state.cache_model.inserted();
            if old > 0 {
                cx.mem.shrink(old);
                state.held = state.held.saturating_sub(old);
            }
            s
        }
        QValue::SysEnum(t, i) => {
            let key = (*t, *i);
            if let Some(hit) = cache_cell
                .try_borrow()
                .map_err(|_| fatal("re-entrant inline presentation cache"))?
                .sys_cache
                .get(&key)
                .cloned()
            {
                return Ok(hit);
            }
            let input = PresentationInput {
                reference: v.clone(),
                table: None,
                found: true,
                fields: Vec::new(),
            };
            cx.mem.grow(FIXED_PRESENT)?;
            let presented = presenter.host_presentation(&input);
            cx.mem.shrink(FIXED_PRESENT);
            let s = QValue::String(presented?);
            let val_bytes = value_model(&s);
            cx.mem.check_value(val_bytes)?;
            let mut state = cache_cell
                .try_borrow_mut()
                .map_err(|_| fatal("re-entrant inline presentation cache"))?;
            let growth = state.sys_model.growth();
            let total = growth.saturating_add(val_bytes);
            cx.mem.grow(total)?;
            state.held = state.held.saturating_add(total);
            state.sys_cache.insert(key, s.clone());
            let old = state.sys_model.inserted();
            if old > 0 {
                cx.mem.shrink(old);
                state.held = state.held.saturating_sub(old);
            }
            s
        }
        QValue::Type(t) => match t.refs.as_slice() {
            [r] if t.others.is_empty() && !t.null && !t.boolean => {
                let s = string(&presenter.type_name(*r));
                cx.mem.grow_scratch(value_model(&s))?;
                s
            }
            [] if *t == QType::undefined() || *t == QType::null_only() => string(""),
            _ => {
                return Err(ExecError::Later {
                    what: "ПРЕДСТАВЛЕНИЕ типа, не являющегося ссылочным",
                    stage: "Q3",
                });
            }
        },
        QValue::Uuid(_)
        | QValue::Binary(_)
        | QValue::Storage(_)
        | QValue::Nested(_)
        | QValue::PointInTime(_)
        | QValue::Boundary(_) => {
            return Err(ExecError::Later {
                what: "ПРЕДСТАВЛЕНИЕ значения этого типа",
                stage: "Q3",
            });
        }
    })
}

pub(crate) fn is_null(
    f: Func,
    ty: &QType,
    v: &QValue,
    not: bool,
    cx: &Cx<'_>,
) -> Result<bool, ExecError> {
    if eval_inline(f, ty, v, Inline::Function, cx)? != QValue::Null {
        return Ok(not);
    }
    if let (QValue::Ref { table, .. }, Some(presenter)) = (v, cx.presenter) {
        let target = cx.present_targets.iter().find(|t| t.number == *table);
        let given = presenter.host_presentation_of_missing(&missing_input(v, target))?;
        if let Some(MissingPresentation::NullBesideReference { is_null }) = given {
            return Ok(not || is_null);
        }
    }
    Ok(!not)
}

fn inline_reference(
    v: &QValue,
    table: u32,
    id: &[u8; 16],
    form: Inline,
    presenter: &dyn Presenter,
    cx: &Cx<'_>,
) -> Result<(QValue, bool), ExecError> {
    let target = cx.present_targets.iter().find(|t| t.number == table);
    if target.is_some_and(|t| t.route_point) {
        return Ok((string("<>"), true));
    }
    let missing = |own: String| -> Result<(QValue, bool), ExecError> {
        if form == Inline::Field {
            return Ok((QValue::Null, false));
        }
        cx.mem.grow(FIXED_PRESENT)?;
        let presented = presenter.host_presentation_of_missing(&missing_input(v, target));
        cx.mem.shrink(FIXED_PRESENT);
        Ok((string_or(presented?, own), false))
    };
    if *id == [0; 16] {
        return missing(String::new());
    }
    let Some(target) = target else {
        return missing(not_found(presenter.lang(), table, id));
    };
    let wanted: Vec<ibschema::storage::FieldId> = target.fields.iter().map(|(_, f)| *f).collect();
    let Some(row) = cx.src.get_by_id_fields(target.storage, v, &wanted)? else {
        return missing(not_found(presenter.lang(), table, id));
    };
    if !target.restrictions.is_empty() && !presenter.leaves(target, v, cx.src)? {
        if !target.restrictions.iter().all(|r| r.allowed) {
            return Err(super::security::denied());
        }
        if form == Inline::Beside {
            return Err(ExecError::Later {
                what: "Q7b-HiddenPresentation",
                stage: "Q7b",
            });
        }
        return missing(not_found(presenter.lang(), table, id));
    }
    let fields: Vec<(query_ir::schema::StdRole, QValue)> = target
        .fields
        .iter()
        .map(|(role, f)| {
            let value = row.get(usize::from(f.0)).cloned().unwrap_or(QValue::Null);
            (*role, value)
        })
        .collect();
    let inputs: u64 = fields.iter().map(|(_, v)| 2 * value_model(v)).sum();
    let temp = inputs.saturating_add(FIXED_PRESENT);
    cx.mem.grow(temp)?;
    let input = PresentationInput {
        reference: v.clone(),
        table: target.table,
        found: true,
        fields,
    };
    let presented = presenter.host_presentation(&input);
    cx.mem.shrink(temp);
    Ok((QValue::String(presented?), true))
}

const FIXED_PRESENT: u64 = 256;

fn missing_input(v: &QValue, target: Option<&PresentTarget>) -> PresentationInput {
    PresentationInput {
        reference: v.clone(),
        table: target.and_then(|t| t.table),
        found: false,
        fields: Vec::new(),
    }
}

fn string_or(given: Option<MissingPresentation>, own: String) -> QValue {
    match given {
        Some(MissingPresentation::Text(text)) => QValue::String(text),
        Some(MissingPresentation::Null | MissingPresentation::NullBesideReference { .. }) => {
            QValue::Null
        }
        None => string(&own),
    }
}

pub fn not_found(lang: Lang, table: u32, id: &[u8; 16]) -> String {
    let head = match lang {
        Lang::Ru => "<Объект не найден>",
        Lang::En => "<Object not found>",
    };
    let hex: String = id.iter().map(|b| format!("{b:02x}")).collect();
    format!("{head} ({table}:{hex})")
}

pub fn apply(
    stmt: &StmtL,
    forms: &[Form],
    rows: &mut [Row],
    host: &dyn ExecHost,
    src: &dyn DataSource,
    mem: &mut MemBudget<'_>,
) -> Result<bool, ExecError> {
    let columns: Vec<(u16, Form)> = columns(stmt, forms).collect();
    apply_columns(stmt, rows, &columns, host, src, mem)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    Function,
    Field,
    Mixed,
}

fn is_enumeration(target: &PresentTarget) -> bool {
    matches!(target.fields.as_slice(), [(query_ir::StdRole::Order, _)])
}

pub(crate) fn forms(compiled: &query_ir::CompiledStmt, stmt: &StmtL) -> Vec<Form> {
    use query_ir::tir::{Deref, StmtKind, TKind};
    use query_syntax::Func;
    let StmtKind::Query(query) = &compiled.typed.kind else {
        return Vec::new();
    };
    let enumerations = |derefs: &[Deref]| {
        derefs.last().is_some_and(|d| {
            d.targets.iter().all(|(table, _)| {
                (stmt.present_targets.iter())
                    .find(|t| t.table == Some(*table))
                    .is_some_and(is_enumeration)
            })
        })
    };
    let form = |column: u16| {
        let mut parts = query.parts.iter().map(|part| {
            match part
                .items
                .get(usize::from(column))
                .map(|item| &item.expr.kind)
            {
                Some(TKind::Func {
                    f: Func::Presentation | Func::RefPresentation,
                    ..
                }) => Form::Function,
                Some(TKind::Field { derefs, .. } | TKind::Cast { derefs, .. })
                    if enumerations(derefs) =>
                {
                    Form::Function
                }
                _ => Form::Field,
            }
        });
        let first = parts.next().unwrap_or(Form::Mixed);
        match parts.all(|other| other == first) {
            true => first,
            false => Form::Mixed,
        }
    };
    stmt.present.iter().map(|c| form(*c)).collect()
}

pub(crate) fn check_denied(
    compiled: &query_ir::CompiledStmt,
    stmt: &StmtL,
    forms: &[Form],
) -> Result<(), ExecError> {
    use query_ir::tir::{StmtKind, TKind};
    let mut fields = (columns(stmt, forms))
        .filter(|(_, form)| *form != Form::Function)
        .peekable();
    if fields.peek().is_none() {
        return Ok(());
    }
    let denied_of = |t: &PresentTarget| t.restrictions.iter().find_map(|r| r.denied_error());
    let Some(denied) = stmt.present_targets.iter().find_map(denied_of) else {
        return Ok(());
    };
    let restrictions = stmt.present_targets.iter().flat_map(|t| &t.restrictions);
    let StmtKind::Query(query) = &compiled.typed.kind else {
        return Err(denied);
    };
    if !restrictions.into_iter().all(|r| r.allowed) {
        return Err(denied);
    }
    let readable = |(table, _): &(query_ir::QTableId, query_ir::QFieldId)| {
        (stmt.present_targets.iter())
            .find(|t| t.table == Some(*table))
            .is_none_or(|t| denied_of(t).is_none())
    };
    let some_readable = fields.all(|(column, _)| {
        query.parts.iter().all(|part| {
            match (part.items.get(usize::from(column))).map(|item| &item.expr.kind) {
                Some(TKind::Field { derefs, .. } | TKind::Cast { derefs, .. }) => {
                    (derefs.last()).is_none_or(|d| d.targets.iter().any(readable))
                }
                Some(TKind::Func { .. }) => true,
                _ => false,
            }
        })
    });
    match some_readable {
        true => Ok(()),
        false => Err(denied),
    }
}

fn columns<'a>(stmt: &'a StmtL, forms: &'a [Form]) -> impl Iterator<Item = (u16, Form)> + 'a {
    (stmt.present.iter().enumerate())
        .map(|(i, c)| (*c, forms.get(i).copied().unwrap_or(Form::Mixed)))
}

fn hidden_outcome(form: Form, allowed: bool) -> Result<(), ExecError> {
    match (form, allowed) {
        (_, false) => Err(super::security::denied()),
        (Form::Function | Form::Field, true) => Ok(()),
        (Form::Mixed, true) => Err(ExecError::Later {
            what: "Q7b-HiddenPresentation",
            stage: "Q7b",
        }),
    }
}

pub fn apply_totals(
    stmt: &StmtL,
    forms: &[Form],
    tree: &mut crate::totals::TotalsTree,
    rows: &[Row],
    host: &dyn ExecHost,
    src: &dyn DataSource,
    mem: &mut MemBudget<'_>,
) -> Result<(), ExecError> {
    if (stmt.present.is_empty() && stmt.present_inline.is_empty()) || tree.totals.is_empty() {
        return Ok(());
    }
    let inline = stmt.present_inline.iter().map(|c| (*c, Form::Mixed));
    let cols: Vec<(u16, Form)> = columns(stmt, forms)
        .chain(inline)
        .filter(|(c, _)| {
            !tree
                .spec
                .items
                .iter()
                .any(|(_, col)| *col == usize::from(*c))
        })
        .collect();
    for &(c, _) in &cols {
        blank_roots(tree, rows, usize::from(c));
    }
    apply_columns(stmt, &mut tree.totals, &cols, host, src, mem).map(|_| ())
}

fn blank_roots(tree: &mut crate::totals::TotalsTree, rows: &[Row], c: usize) {
    let empty = |v: Option<&QValue>| match v {
        Some(QValue::Ref { table, id }) if *id == [0; 16] => Some(*table),
        _ => None,
    };
    let point = tree.spec.points.iter().find(|p| {
        p.hierarchy != HierarchyMode::No
            && p.dependent
                .iter()
                .any(|d| d.column == c && d.hier == Some(HierDepSpec::SelfRef))
    });
    let Some(of) = point.and_then(|p| p.column) else {
        return;
    };
    let mut held: Vec<(u32, bool)> = Vec::new();
    for total in &mut tree.totals {
        let Some(table) = empty(total.get(c)) else {
            continue;
        };
        let known = held.iter().find(|h| h.0 == table).map(|h| h.1);
        let found = known.unwrap_or_else(|| {
            let found = rows.iter().any(|r| empty(r.get(of)) == Some(table));
            held.push((table, found));
            found
        });
        if !found && let Some(cell) = total.get_mut(c) {
            *cell = QValue::Null;
        }
    }
}

fn apply_columns(
    stmt: &StmtL,
    rows: &mut [Row],
    columns: &[(u16, Form)],
    host: &dyn ExecHost,
    src: &dyn DataSource,
    mem: &mut MemBudget<'_>,
) -> Result<bool, ExecError> {
    if columns.is_empty() {
        return Ok(false);
    }
    let env = host.env();
    let hidden = Hidden::of(stmt, rows, columns, host, src, mem)?;
    let mut step = Step {
        stmt,
        hidden: &hidden,
        host,
        src,
        lang: host.lang(),
        cache: HashMap::new(),
        missing: HashSet::new(),
        null_beside: std::cell::Cell::new(false),
        cache_model: HashModel::new(
            (std::mem::size_of::<(u32, [u8; 16])>() + crate::model::VALUE_SIZE) as u64,
        ),
        sys_cache: HashMap::new(),
        sys_model: HashModel::new(
            (std::mem::size_of::<(platform_catalog::TypeIdx, u32)>() + crate::model::VALUE_SIZE)
                as u64,
        ),
    };
    let mut shared = crate::model::Payloads::default();
    for (n, row) in rows.iter_mut().enumerate() {
        if n.is_multiple_of(1024) && env.cancel.load(Ordering::Relaxed) {
            return Err(ExecError::Fatal("выполнение прервано".to_string()));
        }
        for &(c, form) in columns {
            let Some(v) = row.get_mut(usize::from(c)) else {
                return Err(fatal("a presentation column outside the row"));
            };
            let new = match v {
                v if !matches!(v, QValue::Ref { .. }) && stmt.present_inline.contains(&c) => {
                    continue;
                }
                QValue::Undefined if stmt.present_null.contains(&c) => QValue::Null,
                _ => step.value(v, form, mem)?,
            };
            *v = new;
            let (bytes, old) = shared.value_model_charged(v, &mut |n| mem.grow(n))?;
            mem.grow(bytes)?;
            mem.shrink(old);
        }
    }
    mem.shrink(shared.table());
    mem.shrink(hidden.held);
    Ok(step.null_beside.get())
}

#[derive(Default)]
struct Hidden {
    refs: HashSet<(u32, [u8; 16])>,
    held: u64,
}

impl Hidden {
    const PORTION: usize = 500;

    fn of(
        stmt: &StmtL,
        rows: &[Row],
        columns: &[(u16, Form)],
        host: &dyn ExecHost,
        src: &dyn DataSource,
        mem: &MemBudget<'_>,
    ) -> Result<Hidden, ExecError> {
        let mut out = Hidden::default();
        for target in (stmt.present_targets.iter()).filter(|t| !t.restrictions.is_empty()) {
            let mut asked: Vec<&QValue> = Vec::new();
            for v in (rows.iter())
                .flat_map(|row| (columns.iter()).filter_map(|&(c, _)| row.get(usize::from(c))))
            {
                if let QValue::Ref { table, id } = v
                    && *table == target.number
                    && *id != [0; 16]
                    && !out.refs.contains(&(*table, *id))
                {
                    let entry = block(std::mem::size_of::<(u32, [u8; 16])>() as u64 + 1) * 2
                        + std::mem::size_of::<&QValue>() as u64;
                    mem.grow(entry)?;
                    out.held = out.held.saturating_add(entry);
                    out.refs.insert((*table, *id));
                    asked.push(v);
                }
            }
            for portion in asked.chunks(Self::PORTION) {
                let refs: Vec<QValue> = portion.iter().map(|v| (*v).clone()).collect();
                for id in left_of(&target.restrictions, &refs, host, src)? {
                    out.refs.remove(&(target.number, id));
                }
            }
        }
        Ok(out)
    }
}

struct Step<'a> {
    stmt: &'a StmtL,
    hidden: &'a Hidden,
    host: &'a dyn ExecHost,
    src: &'a dyn DataSource,
    lang: Lang,
    cache: HashMap<(u32, [u8; 16]), QValue>,
    missing: HashSet<(u32, [u8; 16])>,
    null_beside: std::cell::Cell<bool>,
    cache_model: HashModel,
    sys_cache: HashMap<(platform_catalog::TypeIdx, u32), QValue>,
    sys_model: HashModel,
}

fn string(s: &str) -> QValue {
    QValue::String(QStr::from_str(s))
}

fn cache_insert<K: std::hash::Hash + Eq>(
    cache: &mut HashMap<K, QValue>,
    model: &mut HashModel,
    key: K,
    value: &QValue,
    mem: &MemBudget<'_>,
) -> Result<(), ExecError> {
    mem.grow(model.growth())?;
    cache.insert(key, value.clone());
    mem.shrink(model.inserted());
    Ok(())
}

impl Step<'_> {
    fn no_object(&self, v: &QValue) -> bool {
        match v {
            QValue::Undefined
            | QValue::String(_)
            | QValue::Bool(_)
            | QValue::Number(_)
            | QValue::Date(_) => true,
            QValue::Ref { table, .. } => self.target(*table).is_some_and(is_enumeration),
            _ => false,
        }
    }

    fn value(
        &mut self,
        v: &QValue,
        form: Form,
        mem: &mut MemBudget<'_>,
    ) -> Result<QValue, ExecError> {
        if form == Form::Field && self.no_object(v) {
            return Ok(QValue::Null);
        }
        Ok(match v {
            QValue::Null => QValue::Null,
            QValue::Undefined => string(""),
            QValue::String(_) => v.clone(),
            QValue::Bool(_) | QValue::Number(_) | QValue::Date(_) => {
                QValue::String(QStr(crate::eval::text_of_charged(v, mem)?.into()))
            }
            QValue::Ref { table, id } => {
                if self.hidden.refs.contains(&(*table, *id)) {
                    self.check_hidden(v, *table, form)?;
                }
                let key = (*table, *id);
                if form == Form::Field && (*id == [0; 16] || self.missing.contains(&key)) {
                    return Ok(QValue::Null);
                }
                if let Some(s) = self.cache.get(&key) {
                    return Ok(s.clone());
                }
                let (s, found) = self.reference(v, *table, id, form, mem)?;
                if !found {
                    mem.grow(block(std::mem::size_of::<(u32, [u8; 16])>() as u64 + 1) * 2)?;
                    self.missing.insert(key);
                    if form == Form::Field {
                        return Ok(QValue::Null);
                    }
                }
                cache_insert(&mut self.cache, &mut self.cache_model, key, &s, mem)?;
                s
            }
            QValue::SysEnum(t, i) => {
                if let Some(s) = self.sys_cache.get(&(*t, *i)) {
                    return Ok(s.clone());
                }
                let input = PresentationInput {
                    reference: v.clone(),
                    table: None,
                    found: true,
                    fields: Vec::new(),
                };
                mem.grow(FIXED_PRESENT)?;
                let s = QValue::String(self.host.presentation(&input).map_err(ExecError::Host)?);
                cache_insert(&mut self.sys_cache, &mut self.sys_model, (*t, *i), &s, mem)?;
                s
            }
            QValue::Type(t) => self.type_name(t)?,
            QValue::Uuid(_)
            | QValue::Binary(_)
            | QValue::Storage(_)
            | QValue::Nested(_)
            | QValue::PointInTime(_)
            | QValue::Boundary(_) => {
                return Err(ExecError::Later {
                    what: "ПРЕДСТАВЛЕНИЕ значения этого типа",
                    stage: "Q3",
                });
            }
        })
    }

    fn type_name(&self, t: &QType) -> Result<QValue, ExecError> {
        match t.refs.as_slice() {
            [r] if t.others.is_empty() && !t.null && !t.boolean => {
                Ok(string(&self.host.schema().ref_info(*r).name))
            }
            [] if *t == QType::undefined() || *t == QType::null_only() => Ok(string("")),
            _ => Err(ExecError::Later {
                what: "ПРЕДСТАВЛЕНИЕ типа, не являющегося ссылочным",
                stage: "Q3",
            }),
        }
    }

    fn target(&self, number: u32) -> Option<&PresentTarget> {
        self.stmt
            .present_targets
            .iter()
            .find(|t| t.number == number)
    }

    fn check_hidden(&self, v: &QValue, table: u32, form: Form) -> Result<(), ExecError> {
        let Some(target) = self.target(table) else {
            return Ok(());
        };
        let allowed = target.restrictions.iter().all(|r| r.allowed);
        let outcome = hidden_outcome(form, allowed);
        if outcome.is_ok() || self.src.get_by_id_fields(target.storage, v, &[])?.is_none() {
            return Ok(());
        }
        outcome
    }

    fn reference(
        &mut self,
        v: &QValue,
        table: u32,
        id: &[u8; 16],
        form: Form,
        mem: &MemBudget<'_>,
    ) -> Result<(QValue, bool), ExecError> {
        let target = self.target(table).cloned();
        if target.as_ref().is_some_and(|t| t.route_point) {
            return Ok((string("<>"), true));
        }
        let missing = |own: String| -> Result<(QValue, bool), ExecError> {
            if form == Form::Field {
                return Ok((QValue::Null, false));
            }
            mem.grow(block(64) + FIXED_PRESENT)?;
            let presented = self
                .host
                .presentation_of_missing(&missing_input(v, target.as_ref()))
                .transpose()
                .map_err(ExecError::Host)?;
            if let Some(MissingPresentation::NullBesideReference { .. }) = presented {
                self.null_beside.set(true);
            }
            Ok((string_or(presented, own), false))
        };
        if *id == [0; 16] {
            return missing(String::new());
        }
        let Some(target) = target.clone() else {
            return missing(not_found(self.lang, table, id));
        };
        if self.hidden.refs.contains(&(table, *id)) {
            return missing(not_found(self.lang, table, id));
        }
        let wanted: Vec<ibschema::storage::FieldId> =
            target.fields.iter().map(|(_, f)| *f).collect();
        let Some(row) = self.src.get_by_id_fields(target.storage, v, &wanted)? else {
            return missing(not_found(self.lang, table, id));
        };
        let fields: Vec<(query_ir::schema::StdRole, QValue)> = target
            .fields
            .iter()
            .map(|(role, f)| {
                let value = row.get(usize::from(f.0)).cloned().unwrap_or(QValue::Null);
                (*role, value)
            })
            .collect();
        let inputs: u64 = fields.iter().map(|(_, v)| 2 * value_model(v)).sum();
        mem.grow(inputs + FIXED_PRESENT)?;
        let input = PresentationInput {
            reference: v.clone(),
            table: target.table,
            found: true,
            fields,
        };
        let s = self.host.presentation(&input).map_err(ExecError::Host)?;
        Ok((QValue::String(s), true))
    }
}
