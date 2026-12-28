use crate::aggregate::Acc;
use crate::compose::{SetField, fold, no};
use crate::group::{GroupPlan, RawNode, Record, SortKey};
use bsl_vm::{CallError, CallResult, Execution, HostError, Value};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    Opening,
    Closing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Accounting {
    pub credit: bool,
    pub group: String,
    pub account: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Role {
    pub dimension: bool,
    pub period: Option<(u32, bool)>,
    pub balance: Option<(Side, String)>,
    pub account: Option<String>,
    pub accounting: Option<Accounting>,
    pub required: bool,
    pub ignore_null: bool,
    pub parent: Option<String>,
}

pub(crate) fn role_of(path: &str, text: &str) -> CallResult<Role> {
    let mut role = Role::default();
    let mut group = String::new();
    for part in text.split(';').filter(|p| !p.is_empty()) {
        let (name, rest) = part.split_once(':').unwrap_or((part, ""));
        match name {
            "dimension" => role.dimension = true,
            "account" => role.account = Some(rest.to_string()),
            "accounting" => {
                let (kind, account) = rest.split_once(':').unwrap_or((rest, ""));
                role.accounting = Some(Accounting {
                    credit: match kind {
                        "Debit" => false,
                        "Credit" => true,
                        _ => return Err(no(&format!("вид бухгалтерского остатка поля {path}"))),
                    },
                    group: String::new(),
                    account: (!account.is_empty()).then(|| account.to_string()),
                });
            }
            "required" => role.required = true,
            "ignoreNull" => role.ignore_null = true,
            "parent" => role.parent = Some(rest.to_string()),
            "period" => {
                let (n, kind) = rest.split_once(':').unwrap_or((rest, ""));
                let n: u32 = n
                    .parse()
                    .map_err(|_| no(&format!("номер периода поля {path}")))?;
                if n > 0 {
                    role.period = Some((n, kind != "Additional"));
                }
            }
            "balance" => {
                let (kind, name) = rest.split_once(':').unwrap_or((rest, ""));
                group = name.to_string();
                role.balance = match kind {
                    "OpeningBalance" => Some((Side::Opening, group.clone())),
                    "ClosingBalance" => Some((Side::Closing, group.clone())),
                    "" | "None" => None,
                    _ => return Err(no(&format!("тип остатка поля {path}"))),
                };
            }
            _ => return Err(no(&format!("роль поля {path}"))),
        }
    }
    if let Some(a) = &mut role.accounting {
        a.group = group;
    }
    Ok(role)
}

fn no_pair(path: &str) -> CallError {
    let cause = HostError::text(
        &format!("Не найдено связанное поле остатка для поля \"{path}\""),
        &format!("Related balance field is not found for the \"{path}\" field"),
    );
    HostError::text("Ошибка компоновки макета", "Error in template composition")
        .caused_by(bsl_vm::Cause::Host(Box::new(cause)))
        .into()
}

#[derive(Clone, Debug)]
pub(crate) struct Source {
    pub side: Option<Side>,
    pub pair: Option<String>,
    pub account: Option<Account>,
}

#[derive(Clone, Debug)]
pub(crate) struct Account {
    pub credit: bool,
    pub other: String,
    pub other_pair: Option<String>,
    pub field: Option<(String, usize)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Balance {
    pub dims: Vec<String>,
    pub periods: Vec<String>,
    pub resources: Vec<Option<Source>>,
    required: Vec<String>,
    levels: Vec<Option<usize>>,
    carried_periods: bool,
}

fn attribute_of(path: &str, of: &str) -> bool {
    let (path, of) = (fold(path), fold(of));
    path.strip_prefix(&of).is_some_and(|r| r.starts_with('.'))
}

fn roles(fields: &[SetField]) -> CallResult<Vec<(&SetField, Role)>> {
    fields
        .iter()
        .map(|f| Ok((f, role_of(&f.path, &f.role)?)))
        .collect()
}

fn pairs(a: &Role, b: &Role) -> bool {
    match (&a.balance, &b.balance) {
        (Some((sa, ga)), Some((sb, gb))) => {
            sa != sb && fold(ga) == fold(gb) && credit(a) == credit(b)
        }
        _ => false,
    }
}

fn credit(r: &Role) -> Option<bool> {
    r.accounting.as_ref().map(|a| a.credit)
}

fn sides(a: &Role, b: &Role) -> bool {
    match (&a.accounting, &b.accounting) {
        (Some(x), Some(y)) => {
            x.credit != y.credit
                && fold(&x.group) == fold(&y.group)
                && a.balance.as_ref().map(|(s, _)| *s) == b.balance.as_ref().map(|(s, _)| *s)
        }
        _ => false,
    }
}

fn related(
    path: &str,
    role: &Role,
    roles: &[(&SetField, Role)],
    of: fn(&Role, &Role) -> bool,
) -> CallResult<String> {
    let mut found = roles.iter().filter(|(_, r)| of(role, r));
    let Some((pair, _)) = found.next() else {
        return Err(no_pair(path));
    };
    if found.next().is_some() {
        return Err(no(&format!(
            "несколько связанных полей остатка поля {path}"
        )));
    }
    Ok(pair.path.clone())
}

pub(crate) fn check(fields: &[SetField]) -> CallResult<()> {
    let roles = roles(fields)?;
    for (f, r) in &roles {
        let has = |of: fn(&Role, &Role) -> bool| roles.iter().any(|(_, o)| of(r, o));
        if r.balance.is_some() && !has(pairs) || r.accounting.is_some() && !has(sides) {
            return Err(no_pair(&f.path));
        }
    }
    Ok(())
}

pub(crate) fn counts(
    fields: &[SetField],
    resources: &[String],
    used: &[String],
    periods: bool,
) -> CallResult<bool> {
    let mut balance = false;
    let mut period = false;
    for (f, r) in roles(fields)? {
        let named = |list: &[String]| list.iter().any(|p| fold(p) == fold(&f.path));
        if r.accounting.is_some() && named(resources) {
            return Ok(true);
        }
        balance |= r.balance.is_some() && named(resources);
        period |= r.period.is_some() && named(used);
    }
    Ok(balance && period && !periods)
}

pub(crate) fn any(fields: &[SetField], resources: &[String]) -> bool {
    fields
        .iter()
        .any(|f| f.role.contains("balance:") && resources.iter().any(|p| fold(p) == fold(&f.path)))
}

pub(crate) fn same_as(fields: &[SetField], expr: &str) -> Option<String> {
    let name = crate::calc::bare(expr);
    fields
        .iter()
        .find(|f| f.role.contains("balance:") && fold(&f.path) == fold(name))
        .map(|f| f.path.clone())
}

pub(crate) fn is_balance(fields: &[SetField], expr: &str) -> bool {
    same_as(fields, expr).is_some()
}

pub(crate) fn null_skips(fields: &[SetField], gp: &GroupPlan) -> CallResult<Vec<(usize, usize)>> {
    let roles = roles(fields)?;
    let mut out = Vec::new();
    for (i, l) in gp.levels.iter().enumerate() {
        for (j, c) in l.fields.iter().enumerate() {
            if roles
                .iter()
                .any(|(f, r)| r.ignore_null && fold(&f.path) == fold(&c.path))
            {
                out.push((i, j));
            }
        }
    }
    Ok(out)
}

fn source_of(
    path: &str,
    role: &Role,
    roles: &[(&SetField, Role)],
    gp: &GroupPlan,
) -> CallResult<Source> {
    let pair = match &role.balance {
        Some(_) => Some(related(path, role, roles, pairs)?),
        None => None,
    };
    let account = match &role.accounting {
        None => None,
        Some(a) => {
            let other = related(path, role, roles, sides)?;
            let other_pair = match &role.balance {
                Some(_) => {
                    let r = roles
                        .iter()
                        .find(|(f, _)| f.path == other)
                        .map(|(_, r)| r)
                        .ok_or_else(|| no_pair(&other))?;
                    Some(related(&other, r, roles, pairs)?)
                }
                None => None,
            };
            Some(Account {
                credit: a.credit,
                other,
                other_pair,
                field: account_level(a, roles, gp)?,
            })
        }
    };
    Ok(Source {
        side: role.balance.as_ref().map(|(s, _)| *s),
        pair,
        account,
    })
}

fn account_level(
    a: &Accounting,
    roles: &[(&SetField, Role)],
    gp: &GroupPlan,
) -> CallResult<Option<(String, usize)>> {
    let Some(name) = &a.account else {
        return Ok(None);
    };
    let Some((field, role)) = roles.iter().find(|(f, _)| fold(&f.path) == fold(name)) else {
        return Err(no(&format!("поле счета {name} вне набора")));
    };
    let Some(level) = gp
        .levels
        .iter()
        .position(|l| l.fields.iter().any(|c| fold(&c.path) == fold(name)))
    else {
        return Ok(None);
    };
    let expr = role.account.as_deref().unwrap_or_default().trim();
    if expr.is_empty() {
        return Ok(None);
    }
    let of = expr
        .rsplit_once('.')
        .filter(|(_, p)| fold(p) == fold("Вид") || fold(p) == fold("Type"))
        .map(|(h, _)| h);
    if of.is_none_or(|h| fold(h) != fold(&field.path)) {
        return Err(no(&format!("выражение вида счета {expr}")));
    }
    Ok(Some((field.path.clone(), level)))
}

pub(crate) fn plan(
    fields: &[SetField],
    gp: &GroupPlan,
    filters: &[String],
    carried_periods: bool,
) -> CallResult<Option<Balance>> {
    let roles = roles(fields)?;
    let mut resources = Vec::with_capacity(gp.resources.len());
    for c in &gp.resources {
        let role = roles.iter().find(|(f, _)| fold(&f.path) == fold(&c.path));
        resources.push(match role {
            Some((_, r)) if r.balance.is_some() || r.accounting.is_some() => {
                Some(source_of(&c.path, r, &roles, gp)?)
            }
            _ => None,
        });
    }
    if resources.iter().all(Option::is_none) {
        return Ok(None);
    }
    let paths = gp.paths();
    let named = |list: &[String], f: &SetField| list.iter().any(|p| fold(p) == fold(&f.path));
    let used = |f: &SetField, r: &Role| r.required || named(&paths, f);
    let mut periods: Vec<(u32, &SetField)> = Vec::new();
    for (f, r) in &roles {
        let Some((n, _)) = r.period else { continue };
        if !used(f, r) {
            continue;
        }
        if roles
            .iter()
            .take_while(|(o, _)| !std::ptr::eq(*o, *f))
            .any(|(_, o)| o.period.is_some_and(|(m, _)| m == n))
        {
            return Err(no(&format!(
                "номер периода поля {} не единственный",
                f.path
            )));
        }
        periods.push((n, f));
    }
    let finest = periods.iter().map(|(n, _)| *n).min();
    if finest.is_none() && !resources.iter().flatten().any(|s| s.account.is_some()) {
        return Ok(None);
    }
    for (f, r) in &roles {
        if let Some((n, true)) = r.period
            && finest.is_some_and(|f| n > f)
            && !periods.iter().any(|(m, _)| *m == n)
        {
            periods.push((n, f));
        }
    }
    periods.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    let main = |path: &str| {
        roles
            .iter()
            .any(|(f, r)| f.path == path && r.period.is_some_and(|(_, main)| main))
    };
    let periods: Vec<String> = periods.into_iter().map(|(_, f)| f.path.clone()).collect();
    let mut dims: Vec<String> = Vec::new();
    for (f, r) in &roles {
        if !(r.dimension || r.account.is_some()) {
            continue;
        }
        let of = |p: &String| fold(p) == fold(&f.path) || attribute_of(p, &f.path);
        let parent = |list: &[String]| {
            roles.iter().any(|(o, or)| {
                or.parent.as_ref().is_some_and(|p| fold(p) == fold(&f.path)) && named(list, o)
            })
        };
        if r.required || paths.iter().chain(filters).any(of) || parent(&paths) || parent(filters) {
            dims.push(f.path.clone());
        }
    }
    let mut levels: Vec<Option<usize>> = Vec::with_capacity(gp.levels.len());
    let mut above: Option<usize> = None;
    let mut free: Vec<&String> = dims.iter().collect();
    let mut carries = false;
    for l in &gp.levels {
        let of: Vec<usize> = l
            .fields
            .iter()
            .filter_map(|c| periods.iter().position(|p| fold(p) == fold(&c.path)))
            .collect();
        free.retain(|d| !l.fields.iter().any(|c| fold(&c.path) == fold(d)));
        let Some(own) = of.iter().max().copied() else {
            levels.push(None);
            continue;
        };
        if of.len() != l.fields.len() {
            return Err(no("период вместе с другим полем в группировке с остатками"));
        }
        if above.is_some_and(|a| own <= a) {
            return Err(no("крупный период внутри мелкого с остатками"));
        }
        let from = above.map_or(0, |a| a + 1);
        for (i, p) in periods.iter().enumerate().take(own).skip(from) {
            if !of.contains(&i) && !main(p) {
                return Err(no(&format!("дополнительный период {p} вне группировок")));
            }
        }
        if carries && carried_periods {
            return Err(no(
                "вложенный период с остатками при режиме совместимости до 8.3.20",
            ));
        }
        carries |= !free.is_empty();
        above = Some(own);
        levels.push(Some(own));
    }
    let required = roles
        .iter()
        .filter(|(_, r)| r.required)
        .map(|(f, _)| f.path.clone())
        .collect();
    Ok(Some(Balance {
        dims,
        periods,
        resources,
        required,
        levels,
        carried_periods,
    }))
}

impl Balance {
    pub(crate) fn columns(&self) -> impl Iterator<Item = &String> {
        self.dims
            .iter()
            .chain(&self.periods)
            .chain(&self.required)
            .chain(self.resources.iter().flatten().flat_map(|s| {
                s.pair.iter().chain(
                    s.account
                        .iter()
                        .flat_map(|a| std::iter::once(&a.other).chain(&a.other_pair)),
                )
            }))
    }
}

pub(crate) struct Keys {
    pub dims: Vec<String>,
    pub periods: Vec<SortKey>,
    pub period_ids: Vec<String>,
    pub own: Vec<Value>,
    pub pairs: Vec<Value>,
    pub kinds: Vec<Kind>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    Active,
    Passive,
    #[default]
    Both,
}

pub(crate) fn difference(debit: &Value, credit: &Value) -> CallResult<Value> {
    match (debit, credit) {
        (Value::Number(d), Value::Number(c)) => Ok(Value::Number(d.sub(c))),
        (Value::Null, Value::Null) => Ok(Value::Null),
        _ => Err(no("остаток Дт или Кт не число")),
    }
}

#[derive(Clone)]
struct Row<'a> {
    rec: &'a Record,
    keys: &'a Keys,
    carried: Option<Vec<Value>>,
}

pub(crate) struct Tree<'a> {
    gp: &'a GroupPlan,
    balance: &'a Balance,
    index: HashMap<&'a [String], Vec<Row<'a>>>,
}

fn compare(a: &[SortKey], b: &[SortKey]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = x.cmp(y);
        if o != Ordering::Equal {
            return o;
        }
    }
    Ordering::Equal
}

impl<'a> Tree<'a> {
    pub(crate) fn build(
        ex: &mut Execution,
        gp: &'a GroupPlan,
        balance: &'a Balance,
        records: &'a [Record],
    ) -> CallResult<(Vec<RawNode>, Vec<Acc>)> {
        let mut rows = Vec::with_capacity(records.len());
        for rec in records {
            let Some(keys) = &rec.balance else {
                return Err(no("запись без ключей остатков"));
            };
            rows.push(Row {
                rec,
                keys,
                carried: None,
            });
        }
        let mut index: HashMap<&'a [String], Vec<Row<'a>>> = HashMap::new();
        for r in &rows {
            index
                .entry(r.keys.dims.as_slice())
                .or_default()
                .push(r.clone());
        }
        for list in index.values_mut() {
            list.sort_by(|a, b| compare(&a.keys.periods, &b.keys.periods));
        }
        ex.charge(u64::try_from(rows.len()).unwrap_or(u64::MAX).max(1))?;
        let tree = Tree { gp, balance, index };
        let fixed: Vec<Option<SortKey>> = vec![None; balance.periods.len()];
        let top: Vec<Row<'a>> = rows
            .iter()
            .filter(|r| r.rec.null_at != Some(0))
            .cloned()
            .collect();
        let mut grand = {
            let by_period = balance.levels.first().is_some_and(Option::is_some);
            tree.totals(ex, &top, &fixed, !by_period)?
        };
        tree.split(ex, &mut grand, &top, None)?;
        let nodes = if gp.levels.is_empty() {
            let mut root = tree.node(&rows, None, grand.clone());
            tree.details(ex, &rows, &mut root, None)?;
            vec![root]
        } else {
            tree.level(ex, &rows, &fixed, 0)?
        };
        Ok((nodes, grand))
    }

    fn accs(&self) -> Vec<Acc> {
        self.gp.aggs.iter().map(|a| Acc::new(*a)).collect()
    }

    fn node(&self, rows: &[Row<'a>], depth: Option<usize>, totals: Vec<Acc>) -> RawNode {
        let first = rows.first().map(|r| r.rec);
        let of = |list: fn(&Record) -> &Vec<Vec<String>>| {
            depth
                .and_then(|d| first.and_then(|r| list(r).get(d)))
                .cloned()
                .unwrap_or_default()
        };
        RawNode {
            texts: of(|r| &r.keys),
            ids: of(|r| &r.ids),
            sort: depth
                .and_then(|d| first.and_then(|r| r.sort.get(d)))
                .cloned()
                .unwrap_or_default(),
            totals,
            children: Vec::new(),
            rows: Vec::new(),
            rank: first.map_or(0, |r| r.rank),
            carried: !rows.is_empty() && rows.iter().all(|r| r.carried.is_some()),
        }
    }

    fn side(&self, r: &Row<'a>, j: usize, side: Side) -> Value {
        let of = match self.balance.resources.get(j) {
            Some(Some(s)) if s.side != Some(side) => r.keys.pairs.get(j),
            _ => r.keys.own.get(j),
        };
        of.cloned().unwrap_or(Value::Null)
    }

    fn value(&self, r: &Row<'a>, j: usize) -> Value {
        let list = match &r.carried {
            Some(c) => c,
            None if matches!(self.balance.resources.get(j), Some(Some(_))) => &r.keys.own,
            None => &r.rec.values,
        };
        list.get(j).cloned().unwrap_or(Value::Null)
    }

    fn ends(&self, j: usize) -> Option<Side> {
        self.balance.resources.get(j)?.as_ref()?.side
    }

    fn split(
        &self,
        ex: &mut Execution,
        accs: &mut [Acc],
        rows: &[Row<'a>],
        depth: Option<usize>,
    ) -> CallResult<()> {
        for (j, acc) in accs.iter_mut().enumerate() {
            let Some(Some(Source {
                account: Some(a), ..
            })) = self.balance.resources.get(j)
            else {
                continue;
            };
            let known = a
                .field
                .as_ref()
                .is_some_and(|(_, level)| depth.is_some_and(|d| *level <= d));
            let kind = match rows.first() {
                Some(r) if known => r.keys.kinds.get(j).copied().unwrap_or_default(),
                _ => Kind::Both,
            };
            let Value::Number(v) = acc.value()? else {
                continue;
            };
            let zero = bsl_prim::Number::from(0);
            let part = match (kind, a.credit) {
                (Kind::Active, false) => v,
                (Kind::Passive, true) => zero.sub(&v),
                (Kind::Active | Kind::Passive, _) => zero,
                (Kind::Both, false) if v > zero => v,
                (Kind::Both, true) if v < zero => zero.sub(&v),
                (Kind::Both, _) => zero,
            };
            let mut one = Acc::new(crate::aggregate::Agg::Sum);
            one.add(ex, &Value::Number(part))?;
            *acc = one;
        }
        Ok(())
    }

    fn take_ends(
        &self,
        ex: &mut Execution,
        rows: &[&Row<'a>],
        accs: &mut [Acc],
        latest: bool,
    ) -> CallResult<()> {
        let mut ends: Option<(&Row<'a>, &Row<'a>)> = None;
        for r in rows {
            ends = Some(match ends {
                None => (r, r),
                Some((first, last)) => (
                    if compare(&r.keys.periods, &first.keys.periods) == Ordering::Less {
                        r
                    } else {
                        first
                    },
                    if match compare(&r.keys.periods, &last.keys.periods) {
                        Ordering::Greater => true,
                        Ordering::Equal => latest,
                        Ordering::Less => false,
                    } {
                        r
                    } else {
                        last
                    },
                ),
            });
        }
        let Some((first, last)) = ends else {
            return Ok(());
        };
        for (j, acc) in accs.iter_mut().enumerate() {
            match self.ends(j) {
                Some(Side::Opening) => acc.add(ex, &self.value(first, j))?,
                Some(Side::Closing) => acc.add(ex, &self.value(last, j))?,
                None => {}
            }
        }
        Ok(())
    }

    fn take_others(
        &self,
        ex: &mut Execution,
        rows: &[Row<'a>],
        accs: &mut [Acc],
    ) -> CallResult<()> {
        for r in rows.iter().filter(|r| r.carried.is_none()) {
            for (j, acc) in accs.iter_mut().enumerate() {
                if self.ends(j).is_none() {
                    acc.add(ex, &self.value(r, j))?;
                }
            }
        }
        Ok(())
    }

    fn totals(
        &self,
        ex: &mut Execution,
        rows: &[Row<'a>],
        fixed: &[Option<SortKey>],
        latest: bool,
    ) -> CallResult<Vec<Acc>> {
        let mut accs = self.accs();
        if fixed.iter().all(Option::is_some) {
            for r in rows {
                for (j, acc) in accs.iter_mut().enumerate() {
                    acc.add(ex, &self.value(r, j))?;
                }
            }
            return Ok(accs);
        }
        for list in combinations(rows) {
            self.take_ends(ex, &list, &mut accs, latest)?;
        }
        self.take_others(ex, rows, &mut accs)?;
        Ok(accs)
    }

    fn level(
        &self,
        ex: &mut Execution,
        rows: &[Row<'a>],
        fixed: &[Option<SortKey>],
        depth: usize,
    ) -> CallResult<Vec<RawNode>> {
        ex.charge(u64::try_from(rows.len()).unwrap_or(u64::MAX).max(1))?;
        let own = self.balance.levels.get(depth).copied().flatten();
        let mut groups: Vec<Vec<Row<'a>>> = Vec::new();
        let mut at: HashMap<Vec<&'a str>, usize> = HashMap::new();
        for r in rows {
            if r.rec.null_at == Some(depth) {
                continue;
            }
            if own.is_some() && r.carried.is_some() && !self.balance.carried_periods {
                continue;
            }
            let mut id: Vec<&'a str> = r
                .rec
                .ids
                .get(depth)
                .into_iter()
                .flatten()
                .map(String::as_str)
                .collect();
            if let Some(own) = own {
                id.extend(r.keys.period_ids.iter().take(own + 1).map(String::as_str));
            }
            let i = *at.entry(id).or_insert(groups.len());
            match groups.get_mut(i) {
                Some(g) => g.push(r.clone()),
                None => groups.push(vec![r.clone()]),
            }
        }
        let mut out = Vec::with_capacity(groups.len());
        for mut group in groups {
            let mut inner = fixed.to_vec();
            if let (Some(own), Some(first)) = (own, group.first()) {
                for (slot, k) in inner.iter_mut().zip(&first.keys.periods).take(own + 1) {
                    if slot.is_none() {
                        *slot = Some(k.clone());
                    }
                }
            }
            let mut totals = match own {
                Some(finest) => self.period(ex, rows, &mut group, &inner, finest)?,
                None => self.totals(ex, &group, &inner, true)?,
            };
            self.split(ex, &mut totals, &group, Some(depth))?;
            let mut node = self.node(&group, Some(depth), totals);
            if depth + 1 < self.gp.levels.len() {
                node.children = self.level(ex, &group, &inner, depth + 1)?;
            } else {
                self.details(ex, &group, &mut node, Some((depth, own.is_some())))?;
            }
            out.push(node);
        }
        Ok(out)
    }

    fn period(
        &self,
        ex: &mut Execution,
        above: &[Row<'a>],
        group: &mut Vec<Row<'a>>,
        fixed: &[Option<SortKey>],
        finest: usize,
    ) -> CallResult<Vec<Acc>> {
        let mut accs = self.accs();
        let base: Vec<SortKey> = fixed.iter().take(finest + 1).flatten().cloned().collect();
        if base.len() != finest + 1 {
            return Err(no("период группировки без значения"));
        }
        let mut carried = Vec::new();
        let own: HashSet<&[String]> = group.iter().map(|r| r.keys.dims.as_slice()).collect();
        for list in combinations(above) {
            let Some(dims) = list.first().map(|r| r.keys.dims.as_slice()) else {
                continue;
            };
            let Some(all) = self.index.get(dims) else {
                continue;
            };
            let from = all.partition_point(|r| compare(&r.keys.periods, &base) == Ordering::Less);
            let to = all.partition_point(|r| compare(&r.keys.periods, &base) != Ordering::Greater);
            let present = own.contains(dims);
            let source = match all.get(from) {
                Some(next) => Some((next, Side::Opening)),
                None => all
                    .last()
                    .and_then(|l| {
                        all.get(all.partition_point(|r| {
                            compare(&r.keys.periods, &l.keys.periods) == Ordering::Less
                        }))
                    })
                    .map(|l| (l, Side::Closing)),
            };
            let Some((source, side)) = source else {
                continue;
            };
            let values: Vec<Value> = (0..self.gp.resources.len())
                .map(|j| match self.ends(j) {
                    Some(_) => self.side(source, j, side),
                    None => Value::Null,
                })
                .collect();
            let row = Row {
                rec: source.rec,
                keys: source.keys,
                carried: Some(values),
            };
            if from < to {
                let now: Vec<&Row<'a>> = all.get(from..to).unwrap_or_default().iter().collect();
                self.take_ends(ex, &now, &mut accs, false)?;
            } else {
                self.take_ends(ex, &[&row], &mut accs, false)?;
            }
            if !present && row.carried.iter().flatten().any(is_filled) {
                carried.push(row);
            }
        }
        self.take_others(ex, group, &mut accs)?;
        group.extend(carried);
        Ok(accs)
    }

    fn details(
        &self,
        ex: &mut Execution,
        rows: &[Row<'a>],
        node: &mut RawNode,
        group: Option<(usize, bool)>,
    ) -> CallResult<()> {
        let Some(own) = &self.gp.details else {
            return Ok(());
        };
        let merged = group.is_some() && own.is_empty() && !self.gp.resources.is_empty();
        let carried = merged && group.is_some_and(|(_, period)| !period);
        for r in rows.iter().filter(|r| carried || r.carried.is_none()) {
            if !merged || node.rows.is_empty() {
                node.rows.push((
                    r.rec.details.clone(),
                    self.accs(),
                    r.rec.detail_sort.clone(),
                    r.rec.rank,
                    r.rec.looks.clone(),
                ));
            }
            if let Some((_, accs, _, _, _)) = node.rows.last_mut() {
                for (j, acc) in accs.iter_mut().enumerate() {
                    let v = match merged {
                        true => self.value(r, j),
                        false => r.rec.values.get(j).cloned().unwrap_or(Value::Null),
                    };
                    acc.add(ex, &v)?;
                }
            }
        }
        if merged && let Some((_, accs, _, _, _)) = node.rows.last_mut() {
            self.split(ex, accs, rows, group.map(|(d, _)| d))?;
        }
        Ok(())
    }
}

fn is_filled(v: &Value) -> bool {
    matches!(v, Value::Number(n) if *n != bsl_prim::Number::from(0))
}

fn combinations<'r, 'a>(rows: &'r [Row<'a>]) -> Vec<Vec<&'r Row<'a>>> {
    let mut out: Vec<Vec<&Row<'a>>> = Vec::new();
    let mut at: HashMap<&[String], usize> = HashMap::new();
    for r in rows {
        let i = *at.entry(r.keys.dims.as_slice()).or_insert(out.len());
        match out.get_mut(i) {
            Some(list) => list.push(r),
            None => out.push(vec![r]),
        }
    }
    out
}
