use crate::Application;
use crate::model::ObjKind;
use brace::Node;
use bsl_prim::{Str, fold_name};
use bsl_stdlib::{InternalReader, InternalWriter, ValueCodec};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    TypeId, TypeIdx, TypeImpl, Value,
};
use md_model::{MdKind, Value as MdValue};
use platform_catalog::catalog;
use platform_catalog::messages::Lang;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const SETTINGS: &str = "НастройкиНачальнойСтраницы";
const FORMS: &str = "СоставФормНачальнойСтраницы";

fn refuse(ty: &str, what: &str) -> HostError {
    HostError::not_implemented(ty, what)
}

fn member(t: TypeIdx, m: MemberId, method: bool) -> &'static str {
    let info = catalog().type_info(t);
    let Ok(i) = usize::try_from(m.0) else {
        return "";
    };
    if method {
        i.checked_sub(info.properties.len())
            .and_then(|i| info.methods.get(i))
            .map_or("", |m| m.name_ru.as_str())
    } else {
        info.properties.get(i).map_or("", |p| p.name_ru.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Cid {
    id: u32,
    uuid: String,
}

impl Cid {
    fn form(uuid: &str) -> Cid {
        Cid {
            id: 0,
            uuid: uuid.to_ascii_lowercase(),
        }
    }

    fn node(&self) -> Node {
        Node::List(vec![
            Node::int(i64::from(self.id)),
            Node::Atom(self.uuid.clone()),
        ])
    }

    fn of_node(n: &Node) -> Option<Cid> {
        let l = n.as_list()?;
        let id = u32::try_from(l.first()?.as_i64()?).ok()?;
        Some(Cid {
            id,
            uuid: l.get(1)?.text()?.to_ascii_lowercase(),
        })
    }

    fn hash(&self) -> u32 {
        let data1 = self
            .uuid
            .get(..8)
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .unwrap_or(0);
        self.id.wrapping_add(data1.wrapping_mul(5))
    }
}

#[derive(Clone, Debug)]
struct FormSet {
    list: Vec<Cid>,
    buckets: usize,
}

impl Default for FormSet {
    fn default() -> FormSet {
        FormSet {
            list: Vec::new(),
            buckets: 8,
        }
    }
}

impl FormSet {
    fn bucket(&self, c: &Cid) -> usize {
        c.hash() as usize & (self.buckets - 1)
    }

    fn put(&mut self, c: Cid) {
        let b = self.bucket(&c);
        match self.list.iter().position(|x| self.bucket(x) == b) {
            Some(first) => self.list.insert(first, c),
            None => self.list.push(c),
        }
    }

    fn insert(&mut self, c: Cid) {
        if self.list.contains(&c) {
            return;
        }
        self.put(c);
        if self.list.len() > self.buckets {
            self.buckets = if self.buckets < 512 {
                self.buckets * 8
            } else {
                self.buckets * 2
            };
            let old = std::mem::take(&mut self.list);
            for x in old {
                self.put(x);
            }
        }
    }
}

const STD_FORMS: [(u32, &str, &str); 10] = [
    (0, "ФормаОбъекта", "ObjectForm"),
    (1, "ФормаГруппы", "FolderForm"),
    (3, "ФормаЗаписи", "RecordForm"),
    (4, "ФормаСписка", "ListForm"),
    (5, "ФормаВыбора", "ChoiceForm"),
    (6, "ФормаВыбораГруппы", "FolderChoiceForm"),
    (7, "ФормаКонстант", "ConstantsForm"),
    (8, "Форма", "Form"),
    (9, "ФормаНастроек", "SettingsForm"),
    (12, "ФормаВарианта", "VariantForm"),
];

fn has_form(k: MdKind, kind: u32) -> bool {
    let kinds: &[u32] = match k {
        MdKind::Catalog | MdKind::ChartOfCharacteristicTypes => &[0, 1, 4, 5, 6],
        MdKind::Document
        | MdKind::ChartOfAccounts
        | MdKind::ChartOfCalculationTypes
        | MdKind::BusinessProcess
        | MdKind::Task
        | MdKind::ExchangePlan => &[0, 4, 5],
        MdKind::InformationRegister => &[3, 4],
        MdKind::Enum => &[4, 5],
        MdKind::DocumentJournal
        | MdKind::FilterCriterion
        | MdKind::AccountingRegister
        | MdKind::CalculationRegister
        | MdKind::AccumulationRegister => &[4],
        MdKind::Report => &[0, 8, 9, 12],
        MdKind::DataProcessor => &[8],
        MdKind::Constant => &[7],
        _ => &[],
    };
    kinds.contains(&kind)
}

fn class_of(word: &str) -> Option<MdKind> {
    let w = fold_name(word);
    for (ru, en, k) in [
        ("ОбщаяФорма", "CommonForm", MdKind::CommonForm),
        ("КритерийОтбора", "FilterCriterion", MdKind::FilterCriterion),
        (
            "ХранилищеНастроек",
            "SettingsStorage",
            MdKind::SettingsStorage,
        ),
    ] {
        if w == fold_name(ru) || w == fold_name(en) {
            return Some(k);
        }
    }
    ObjKind::from_word(word).map(ObjKind::md_kind)
}

fn class_word(k: MdKind) -> Option<&'static str> {
    match k {
        MdKind::CommonForm => Some("ОбщаяФорма"),
        MdKind::FilterCriterion => Some("КритерийОтбора"),
        _ => ObjKind::of_md(k).map(|o| o.name(Lang::Ru)),
    }
}

fn form_of_name(config: &md_model::Configuration, name: &str) -> CallResult<Option<Cid>> {
    if name.starts_with("sysForm:") {
        return Err(refuse(SETTINGS, "УстановитьСоставФорм: системная форма").into());
    }
    let toks: Vec<&str> = name.split('.').filter(|t| !t.is_empty()).collect();
    let kind_of = |t: &str| {
        let t = fold_name(t);
        STD_FORMS
            .iter()
            .find(|(_, ru, en)| fold_name(ru) == t || fold_name(en) == t)
            .map(|(k, _, _)| *k)
    };
    match toks.as_slice() {
        [one] => {
            if kind_of(one).is_some() {
                return Err(
                    refuse(SETTINGS, "УстановитьСоставФорм: форма конфигурации по виду").into(),
                );
            }
            Ok(None)
        }
        [class, obj, rest @ ..] => {
            let Some(k) = class_of(class) else {
                return Ok(None);
            };
            let Some(o) = config
                .objects
                .iter()
                .find(|o| o.kind == k && fold_name(&o.name) == fold_name(obj))
            else {
                return Ok(None);
            };
            match rest {
                [] if k == MdKind::CommonForm => Ok(Some(Cid::form(&o.id.to_string()))),
                [] => Ok(None),
                [f, form] if matches!(fold_name(f).as_str(), "форма" | "form") => Ok(o
                    .forms
                    .iter()
                    .find(|x| {
                        x.kind == md_model::SubKind::Form && fold_name(&x.name) == fold_name(form)
                    })
                    .map(|x| Cid::form(&x.id.to_string()))),
                [kind] => {
                    if k == MdKind::SettingsStorage {
                        return Err(refuse(
                            SETTINGS,
                            "УстановитьСоставФорм: форма хранилища настроек",
                        )
                        .into());
                    }
                    Ok(kind_of(kind).filter(|n| has_form(k, *n)).map(|id| Cid {
                        id,
                        uuid: o.id.to_string().to_ascii_lowercase(),
                    }))
                }
                _ => Ok(None),
            }
        }
        [] => Ok(None),
    }
}

fn name_of(config: &md_model::Configuration, c: &Cid) -> Option<String> {
    for o in &config.objects {
        if c.id == 0 {
            if o.kind == MdKind::CommonForm && o.id.to_string().eq_ignore_ascii_case(&c.uuid) {
                return Some(format!("ОбщаяФорма.{}", o.name));
            }
            if let Some(f) = o
                .forms
                .iter()
                .find(|f| f.id.to_string().eq_ignore_ascii_case(&c.uuid))
            {
                return Some(format!(
                    "{}.{}.Форма.{}",
                    class_word(o.kind)?,
                    o.name,
                    f.name
                ));
            }
        } else if o.id.to_string().eq_ignore_ascii_case(&c.uuid) {
            let (_, ru, _) = STD_FORMS.iter().find(|(k, _, _)| *k == c.id)?;
            return Some(format!("{}.{}.{}", class_word(o.kind)?, o.name, ru));
        }
    }
    None
}

struct Forms {
    ty: TypeIdx,
    left: Value,
    right: Value,
}

impl HostObject for Forms {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match member(self.ty, m, false) {
            "ЛеваяКолонка" => Ok(self.left.clone()),
            "ПраваяКолонка" => Ok(self.right.clone()),
            other => Err(refuse(FORMS, other).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(FORMS, member(self.ty, m, false)).into())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(refuse(FORMS, member(self.ty, m, true)).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

fn new_forms(ty: TypeIdx, left: Vec<Value>, right: Vec<Value>) -> Value {
    Value::Object(Rc::new(Forms {
        ty,
        left: bsl_stdlib::new_array(left),
        right: bsl_stdlib::new_array(right),
    }))
}

type Op = (Cid, i64, i64);

struct State {
    same: i64,
    template: i64,
    ops: [Vec<Op>; 2],
    allowed: FormSet,
    stored: Option<Node>,
}

struct HomeForm {
    cid: Cid,
    visible: bool,
    by_role: Vec<(String, bool)>,
}

fn home_columns(config: &md_model::Configuration) -> Option<(i64, [Vec<HomeForm>; 2])> {
    let Some(part) = config.parts.home_page.as_ref() else {
        return Some((1, [Vec::new(), Vec::new()]));
    };
    let l = part.node.as_list()?;
    let template = l.get(1)?.as_i64()?;
    let flag = |n: &Node| match n.at(1)?.as_i64()? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let mut at = 2usize;
    let mut column = || -> Option<Vec<HomeForm>> {
        let n = usize::try_from(l.get(at)?.as_i64()?).ok()?;
        at += 1;
        let items = l.get(at..at + n)?;
        at += n;
        items
            .iter()
            .map(|it| {
                let cid = Cid::of_node(it.get(&[1])?)?;
                let vis = it.get(&[3, 1])?.as_list()?;
                let visible = flag(vis.get(1)?)?;
                let k = usize::try_from(vis.get(2)?.as_i64()?).ok()?;
                let pairs = vis.get(3..3 + 2 * k)?;
                let by_role = pairs
                    .chunks(2)
                    .map(|p| Some((p.first()?.text()?.to_owned(), flag(p.get(1)?)?)))
                    .collect::<Option<Vec<_>>>()?;
                Some(HomeForm {
                    cid,
                    visible,
                    by_role,
                })
            })
            .collect()
    };
    let left = column()?;
    let right = column()?;
    Some((template, [left, right]))
}

fn visible(f: &HomeForm, roles: &[crate::model::Uuid16]) -> bool {
    if roles.is_empty() {
        return f.visible;
    }
    roles.iter().any(|r| {
        let id = r.to_string();
        f.by_role
            .iter()
            .find(|(role, _)| role.eq_ignore_ascii_case(&id))
            .map_or(f.visible, |(_, v)| *v)
    })
}

fn marked(v: &[bool], i: usize) -> bool {
    v.get(i).copied().unwrap_or(false)
}

fn mark(v: &mut [bool], from: i64, to: i64) {
    for i in from..to {
        if let Some(x) = usize::try_from(i).ok().and_then(|i| v.get_mut(i)) {
            *x = true;
        }
    }
}

fn create_diff(a: &[Cid], b: &[Cid]) -> Vec<(usize, usize, usize, usize)> {
    let (la, lb) = (a.len(), b.len());
    let mut ch_a = vec![false; la];
    let mut ch_b = vec![false; lb];
    let eq = |i: i64, j: i64| -> bool {
        usize::try_from(i)
            .ok()
            .zip(usize::try_from(j).ok())
            .and_then(|(i, j)| Some(a.get(i)? == b.get(j)?))
            .unwrap_or(false)
    };
    let (ia, ib) = (la as i64, lb as i64);
    if la == 0 {
        mark(&mut ch_b, 0, ib);
    } else if lb == 0 {
        mark(&mut ch_a, 0, ia);
    } else {
        diff_rec(&eq, 0, ia, 0, ib, &mut ch_a, &mut ch_b);
    }
    let (mut blocks, mut i, mut j) = (Vec::new(), 0usize, 0usize);
    loop {
        while i < la && !marked(&ch_a, i) && j < lb && !marked(&ch_b, j) {
            i += 1;
            j += 1;
        }
        if i >= la && j >= lb {
            return blocks;
        }
        let (i0, j0) = (i, j);
        while i < la && (j0 >= lb || marked(&ch_a, i)) {
            i += 1;
        }
        while j < lb && (i >= la || marked(&ch_b, j)) {
            j += 1;
        }
        if i > i0 || j > j0 {
            blocks.push((i0, j0, i - i0, j - j0));
        }
    }
}

fn diff_rec(
    eq: &dyn Fn(i64, i64) -> bool,
    mut a0: i64,
    mut a1: i64,
    mut b0: i64,
    mut b1: i64,
    ch_a: &mut [bool],
    ch_b: &mut [bool],
) {
    loop {
        if a0 < a1 && b0 < b1 {
            if eq(a0, b0) {
                a0 += 1;
                b0 += 1;
                continue;
            }
            while b0 < b1 && eq(a1 - 1, b1 - 1) {
                b1 -= 1;
                a1 -= 1;
                if a1 <= a0 {
                    break;
                }
            }
        }
        if a0 == a1 {
            mark(ch_b, b0, b1);
            return;
        }
        if b0 == b1 {
            mark(ch_a, a0, a1);
            return;
        }
        let (x, y) = middle_snake(eq, a0, a1, b0, b1);
        diff_rec(eq, a0, x, b0, y, ch_a, ch_b);
        a0 = x;
        b0 = y;
    }
}

struct Diag {
    v: Vec<i64>,
    off: i64,
}

impl Diag {
    fn new(size: i64, off: i64) -> Diag {
        Diag {
            v: vec![0; usize::try_from(size).unwrap_or(0)],
            off,
        }
    }
    fn get(&self, k: i64) -> i64 {
        usize::try_from(self.off + k)
            .ok()
            .and_then(|i| self.v.get(i))
            .copied()
            .unwrap_or(0)
    }
    fn set(&mut self, k: i64, x: i64) {
        if let Some(p) = usize::try_from(self.off + k)
            .ok()
            .and_then(|i| self.v.get_mut(i))
        {
            *p = x;
        }
    }
}

fn middle_snake(eq: &dyn Fn(i64, i64) -> bool, a0: i64, a1: i64, b0: i64, b1: i64) -> (i64, i64) {
    let max = (a1 - a0) + (b1 - b0);
    let (kdown, kup) = (a0 - b0, a1 - b1);
    let mut v = Diag::new(2 * max + 2, max + 1 - kdown);
    let mut u = Diag::new(2 * max + 2, max + 1 - kup);
    let odd = (((a1 - a0) - (b1 - b0)) & 1) != 0;
    v.set(kdown + 1, a0);
    u.set(kup - 1, a1);
    for d in 0..=(max / 2 + 1) {
        let mut k = kdown - d;
        while k <= kdown + d {
            let mut x = if k == kdown - d {
                v.get(k + 1)
            } else {
                let mut x = v.get(k - 1) + 1;
                if k < kdown + d && x <= v.get(k + 1) {
                    x = v.get(k + 1);
                }
                x
            };
            let mut y = x - k;
            while x < a1 && y < b1 && eq(x, y) {
                x += 1;
                y += 1;
            }
            v.set(k, x);
            if odd && kup - d < k && k < kup + d && u.get(k) <= x {
                return (v.get(k), v.get(k) - k);
            }
            k += 2;
        }
        let mut k = kup - d;
        while k <= kup + d {
            let mut x = if k == kup + d {
                u.get(k - 1)
            } else {
                let mut x = u.get(k + 1) - 1;
                if kup - d < k && u.get(k - 1) < x {
                    x = u.get(k - 1);
                }
                x
            };
            let mut y = x - k;
            if a0 < x {
                while b0 < y && eq(x - 1, y - 1) {
                    x -= 1;
                    y -= 1;
                    if x <= a0 {
                        break;
                    }
                }
            }
            u.set(k, x);
            if !odd && kdown - d <= k && k <= kdown + d && x <= v.get(k) {
                return (v.get(k), v.get(k) - k);
            }
            k += 2;
        }
    }
    (a1, b1)
}

fn apply(
    ops: &[Vec<Op>; 2],
    allowed: &FormSet,
    def: &[Vec<Cid>; 2],
    known: &[(Cid, bool)],
    available: &mut dyn FnMut(&Cid) -> CallResult<bool>,
) -> CallResult<[Vec<(Cid, bool)>; 2]> {
    let mut out = [Vec::new(), Vec::new()];
    let sides = [(&ops[0], &ops[1]), (&ops[1], &ops[0])];
    for ((res, col), (ops, other)) in out.iter_mut().zip(def).zip(sides) {
        let moved = |c: &Cid| other.iter().any(|(x, k, _)| *k == 1 && x == c);
        let mut i = 0usize;
        for (cid, kind, pos) in ops {
            loop {
                let at = col.get(i);
                match (*kind, at) {
                    (1, _) if usize::try_from(*pos).ok() == Some(res.len()) || at.is_none() => {
                        if let Some((c, v)) = known.iter().find(|(c, _)| c == cid) {
                            res.push((c.clone(), *v));
                        } else if allowed.list.contains(cid) && available(cid)? {
                            res.push((cid.clone(), true));
                        }
                        break;
                    }
                    (0, Some(f)) if f == cid => {
                        i += 1;
                        break;
                    }
                    (0 | 1, Some(f)) => {
                        if !moved(f) {
                            res.push((f.clone(), true));
                        }
                        i += 1;
                    }
                    (0, None) => break,
                    (k, _) => {
                        return Err(refuse(
                            SETTINGS,
                            &format!("ПолучитьСоставФорм: операция вида {k}"),
                        )
                        .into());
                    }
                }
            }
        }
        for f in col.iter().skip(i) {
            if !moved(f) {
                res.push((f.clone(), true));
            }
        }
    }
    Ok(out)
}

struct Settings {
    ty: TypeIdx,
    forms: TypeIdx,
    app: Arc<Application>,
    state: RefCell<State>,
}

impl Settings {
    fn column(&self, column: &Value) -> CallResult<Vec<Cid>> {
        let items = bsl_stdlib::array_items(column)
            .ok_or_else(|| refuse(SETTINGS, "УстановитьСоставФорм: колонка не массив"))?;
        let config = &self.app.model().config;
        let mut out = Vec::new();
        for item in items {
            let Value::String(name) = item else {
                return Err(refuse(SETTINGS, "УстановитьСоставФорм: имя формы не строка").into());
            };
            if let Some(c) = form_of_name(config, &name.to_string_lossy())? {
                out.push(c);
            }
        }
        Ok(out)
    }

    #[allow(clippy::type_complexity)]
    fn configuration(
        &self,
        ex: &mut Execution,
    ) -> CallResult<(i64, [Vec<Cid>; 2], Vec<(Cid, bool)>)> {
        let app = self.app.clone();
        let (template, columns) = home_columns(&app.model().config).ok_or_else(|| {
            refuse(
                SETTINGS,
                "состав начальной страницы конфигурации другого вида",
            )
        })?;
        let roles = app.form_roles(ex);
        let mut def = [Vec::new(), Vec::new()];
        let mut known = Vec::new();
        for (to, col) in def.iter_mut().zip(&columns) {
            for f in col {
                if !self.available(ex, &f.cid)? {
                    continue;
                }
                let shown = visible(f, &roles);
                if shown {
                    to.push(f.cid.clone());
                }
                known.push((f.cid.clone(), shown));
            }
        }
        Ok((template, def, known))
    }

    fn composition(&self, ex: &mut Execution) -> CallResult<Value> {
        let (_, def, known) = self.configuration(ex)?;
        let (ops, allowed) = {
            let s = self.state.borrow();
            (s.ops.clone(), s.allowed.clone())
        };
        let columns = apply(&ops, &allowed, &def, &known, &mut |c| self.available(ex, c))?;
        let app = self.app.clone();
        let config = &app.model().config;
        let mut names = [Vec::new(), Vec::new()];
        for (to, col) in names.iter_mut().zip(&columns) {
            for (c, _) in col.iter().filter(|(_, shown)| *shown) {
                if let Some(n) = name_of(config, c) {
                    to.push(Value::from(n.as_str()));
                }
            }
        }
        let [left, right] = names;
        Ok(new_forms(self.forms, left, right))
    }

    fn set_composition(
        &self,
        ex: &mut Execution,
        left: Vec<Cid>,
        right: Vec<Cid>,
    ) -> CallResult<()> {
        let (cfg_template, def, known) = self.configuration(ex)?;
        let mut pool: Vec<Cid> = known.into_iter().map(|(c, _)| c).collect();
        let mut ops = [Vec::new(), Vec::new()];
        let mut allowed = self.state.borrow().allowed.clone();
        for ((to, a), b) in ops.iter_mut().zip(&def).zip([&left, &right]) {
            for (sa, sb, na, nb) in create_diff(a, b) {
                for (i, c) in a.iter().enumerate().skip(sa).take(na) {
                    to.push((c.clone(), 0, i as i64));
                }
                for (j, c) in b.iter().enumerate().skip(sb).take(nb) {
                    to.push((c.clone(), 1, j as i64));
                }
            }
            for c in b {
                if let Some(p) = pool.iter().position(|x| x == c) {
                    pool.remove(p);
                } else if self.available(ex, c)? {
                    allowed.insert(c.clone());
                }
            }
        }
        let template = if right.is_empty() { 0 } else { cfg_template };
        *self.state.borrow_mut() = State {
            same: i64::from(template == cfg_template),
            template,
            ops,
            allowed,
            stored: None,
        };
        Ok(())
    }

    fn available(&self, ex: &mut Execution, c: &Cid) -> CallResult<bool> {
        let app = self.app.clone();
        let config = &app.model().config;
        let same = |id: &brace::Guid| id.to_string().eq_ignore_ascii_case(&c.uuid);
        let found = config.objects.iter().find_map(|o| {
            if c.id != 0 {
                return same(&o.id).then(|| (o.id, vec![o.id]));
            }
            if o.kind == MdKind::CommonForm && same(&o.id) {
                return Some((o.id, vec![o.id]));
            }
            o.forms
                .iter()
                .find(|f| same(&f.id))
                .map(|f| (o.id, vec![f.id, o.id]))
        });
        let Some((holder, objects)) = found else {
            return Ok(false);
        };
        if let Some(view) = md_model::parts::Right::from_name("View")
            && !app.session_md_right(ex, crate::RightTarget::Object(holder), crate::Right(view))
        {
            return Ok(false);
        }
        for id in objects {
            let options: Vec<String> = config
                .of_kind(MdKind::FunctionalOption)
                .filter(|o| {
                    matches!(o.prop("Content"), Some(MdValue::RefList(r))
                        if r.iter().any(|x| x.id == Some(id)))
                })
                .map(|o| o.name.clone())
                .collect();
            if options.is_empty() {
                continue;
            }
            let mut on = false;
            for name in options {
                let mut args = [Arg::Val(Value::from(name.as_str()))];
                match ex.call_global("ПолучитьФункциональнуюОпцию", &mut args)
                {
                    Ok(Value::Bool(true)) => {
                        on = true;
                        break;
                    }
                    Ok(_) | Err(Exception::Catchable(_)) => {}
                    Err(e) => return Err(e.into()),
                }
            }
            if !on {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl HostObject for Settings {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refuse(SETTINGS, member(self.ty, m, false)).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(refuse(SETTINGS, member(self.ty, m, false)).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member(self.ty, m, true) {
            "ПолучитьСоставФорм" => self.composition(ex),
            "УстановитьСоставФорм" => {
                let v = bsl_stdlib::bind::arg_value(ex, args.first())?;
                let Some(forms) = v
                    .as_object()
                    .and_then(|o| o.as_any().downcast_ref::<Forms>())
                else {
                    return Err(refuse(SETTINGS, "УстановитьСоставФорм: не состав форм").into());
                };
                let (l, r) = (forms.left.clone(), forms.right.clone());
                let left = self.column(&l)?;
                let right = self.column(&r)?;
                self.set_composition(ex, left, right)?;
                Ok(Value::Undefined)
            }
            other => Err(refuse(SETTINGS, other).into()),
        }
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(Str::from(
            catalog().type_info(self.ty).name_ru.as_str(),
        )))
    }
}

struct Codec;

impl ValueCodec for Codec {
    fn internal_write(
        &self,
        _: &mut Execution,
        v: &ObjRef,
        _: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        let Some(s) = v.as_any().downcast_ref::<Settings>() else {
            return Ok(None);
        };
        let s = s.state.borrow();
        if let Some(stored) = &s.stored {
            return Ok(Some(vec![stored.clone()]));
        }
        let column = |c: &[Op]| {
            let mut items = vec![Node::int(c.len() as i64)];
            for (cid, kind, pos) in c {
                items.push(cid.node());
                items.push(Node::int(*kind));
                items.push(Node::int(*pos));
            }
            Node::List(items)
        };
        let mut set = vec![Node::int(s.allowed.list.len() as i64)];
        set.extend(s.allowed.list.iter().map(Cid::node));
        Ok(Some(vec![Node::List(vec![
            Node::int(4),
            Node::int(s.same),
            Node::int(s.template),
            Node::List(vec![Node::int(0)]),
            Node::List(vec![
                Node::int(2),
                column(&s.ops[0]),
                column(&s.ops[1]),
                Node::List(set),
            ]),
        ])]))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        items: &[Node],
        _: &mut InternalReader,
    ) -> Result<Value, Exception> {
        let refused = |ex: &mut Execution, what: &str| {
            ex.error(refuse(
                SETTINGS,
                &format!("чтение внутренней строки: {what}"),
            ))
        };
        let Some(t) = catalog().find_type(SETTINGS) else {
            return Err(refused(ex, "нет типа"));
        };
        let Some(body) = items.iter().find_map(Node::as_list) else {
            return Err(refused(ex, "нет тела"));
        };
        let int = |n: Option<&Node>| n.and_then(Node::as_i64);
        match int(body.first()) {
            Some(4) => {}
            Some(v) => return Err(refused(ex, &format!("версия {v}"))),
            None => return Err(refused(ex, "версия не число")),
        }
        let (Some(same), Some(template)) = (int(body.get(1)), int(body.get(2))) else {
            return Err(refused(ex, "шаблон"));
        };
        let Some(columns) = body.get(4).and_then(Node::as_list) else {
            return Err(refused(ex, "колонки"));
        };
        if int(columns.first()) != Some(2) {
            return Err(refused(ex, "число колонок"));
        }
        let ops = |c: Option<&Node>| -> Option<Vec<Op>> {
            let c = c?.as_list()?;
            let n = usize::try_from(int(c.first())?).ok()?;
            let rest = c.get(1..)?;
            if rest.len() != n * 3 {
                return None;
            }
            rest.chunks(3)
                .map(|op| Some((Cid::of_node(op.first()?)?, int(op.get(1))?, int(op.get(2))?)))
                .collect()
        };
        let (Some(left), Some(right)) = (ops(columns.get(1)), ops(columns.get(2))) else {
            return Err(refused(ex, "операции колонки"));
        };
        let set = columns.get(3).and_then(Node::as_list).and_then(|c| {
            let n = usize::try_from(int(c.first())?).ok()?;
            let rest = c.get(1..)?;
            (rest.len() == n).then_some(())?;
            rest.iter().map(Cid::of_node).collect::<Option<Vec<_>>>()
        });
        let Some(set) = set else {
            return Err(refused(ex, "формы не из состава конфигурации"));
        };
        let mut allowed = FormSet::default();
        for c in set {
            allowed.insert(c);
        }
        let value = ex.construct(t, &mut [])?;
        let Some(settings) = value
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<Settings>())
        else {
            return Err(refused(ex, "не настройки"));
        };
        *settings.state.borrow_mut() = State {
            same,
            template,
            ops: [left, right],
            allowed,
            stored: Some(Node::List(body.to_vec())),
        };
        Ok(value)
    }
}

pub(crate) fn register(app: &Arc<Application>, reg: &mut Registry) {
    let (Some(settings), Some(forms)) = (catalog().find_type(SETTINGS), catalog().find_type(FORMS))
    else {
        return;
    };
    reg.type_impl(
        forms,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(new_forms(forms, Vec::new(), Vec::new()))
            })),
        },
    );
    let app = app.clone();
    reg.type_impl(
        settings,
        TypeImpl {
            ctor: Some(Arc::new(move |_, _| {
                Ok(Value::Object(Rc::new(Settings {
                    ty: settings,
                    forms,
                    app: app.clone(),
                    state: RefCell::new(State {
                        same: 1,
                        template: 2,
                        ops: [Vec::new(), Vec::new()],
                        allowed: FormSet::default(),
                        stored: None,
                    }),
                })))
            })),
        },
    );
    bsl_stdlib::register_codec(settings, Arc::new(Codec));
}
