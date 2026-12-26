use super::{Node, node_of, rc_of};
use crate::avail::Use;
use crate::field::{Kind, path_of};
use bsl_vm::{CallResult, Execution, Value};
use std::collections::HashMap;
use std::rc::Rc;

const GROUPS: &[&str] = &[
    "DataCompositionGroup",
    "DataCompositionTableGroup",
    "DataCompositionChartGroup",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Remove,
    Disable,
    RemoveUnknown,
}

struct Ctx<'a> {
    ex: &'a mut Execution,
    schema: Rc<Node>,
    mode: Mode,
    off: HashMap<(String, Use), bool>,
    user_item: bool,
    changed: bool,
    keep_emptied: bool,
}

impl Ctx<'_> {
    fn remove(&self) -> bool {
        matches!(self.mode, Mode::Remove | Mode::RemoveUnknown)
    }

    fn field_off(&mut self, v: &Value, use_: Use) -> CallResult<bool> {
        let Some(path) = path_of(v, Kind::Field) else {
            return Ok(false);
        };
        let key = (path, use_);
        if let Some(b) = self.off.get(&key) {
            return Ok(*b);
        }
        let b = match self.mode {
            Mode::Remove => {
                crate::avail::off_by_options(self.ex, &self.schema, &key.0).unwrap_or(false)
            }
            Mode::Disable | Mode::RemoveUnknown => matches!(
                crate::avail::find_field(self.ex, &self.schema, use_, &key.0),
                Ok(Value::Undefined)
            ),
        };
        self.off.insert(key, b);
        Ok(b)
    }

    fn item_field_off(&mut self, n: &Node, prop: &str, use_: Use) -> CallResult<bool> {
        match n.get_prop(prop) {
            Some(v) => self.field_off(&v, use_),
            None => Ok(false),
        }
    }

    fn touched(&mut self, n: &Node) {
        self.changed = true;
        if matches!(n.get_prop("UserSettingID"), Some(Value::String(s)) if !s.is_empty()) {
            self.user_item = true;
        }
    }
}

fn used(n: &Node) -> bool {
    !matches!(n.get_prop("Use"), Some(Value::Bool(false)))
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Restored {
    pub changed: bool,
    pub user_item: bool,
}

pub(crate) fn restore(
    ex: &mut Execution,
    settings: &Rc<Node>,
    schema: &Rc<Node>,
    mode: Mode,
) -> CallResult<Restored> {
    let mut cx = Ctx {
        ex,
        schema: schema.clone(),
        mode,
        off: HashMap::new(),
        user_item: false,
        changed: false,
        keep_emptied: mode == Mode::RemoveUnknown,
    };
    own_collections(&mut cx, settings)?;
    if let Some(s) = settings.child("Structure") {
        structure(&mut cx, &s)?;
    }
    Ok(Restored {
        changed: cx.changed,
        user_item: cx.user_item,
    })
}

pub(crate) fn restore_user(
    ex: &mut Execution,
    user: &Rc<Node>,
    schema: &Rc<Node>,
    mode: Mode,
) -> CallResult<bool> {
    let items = user
        .child("Items")
        .map(|c| c.items_rc())
        .unwrap_or_default();
    restore_each(ex, &items, schema, mode, false)
}

pub(crate) fn restore_each(
    ex: &mut Execution,
    list: &[Rc<Node>],
    schema: &Rc<Node>,
    mode: Mode,
    keep_emptied: bool,
) -> CallResult<bool> {
    let mut cx = Ctx {
        ex,
        schema: schema.clone(),
        mode,
        off: HashMap::new(),
        user_item: false,
        changed: false,
        keep_emptied,
    };
    for n in list {
        if matches!(
            n.key(),
            "DataCompositionSettingStructureItemCollection"
                | "DataCompositionTableStructureItemCollection"
                | "DataCompositionChartStructureItemCollection"
        ) {
            structure(&mut cx, n)?;
        } else if let Some(c) = n.child("Items") {
            match n.key() {
                "DataCompositionSelectedFields" => selection(&mut cx, &c)?,
                "DataCompositionFilter" => {
                    filter(&mut cx, &c)?;
                }
                "DataCompositionOrder" => order(&mut cx, &c)?,
                "DataCompositionConditionalAppearance" => appearance(&mut cx, &c)?,
                _ => {}
            }
        }
    }
    Ok(cx.changed)
}

fn order(cx: &mut Ctx, c: &Rc<Node>) -> CallResult<()> {
    drop_where(cx, c, |cx, it| {
        if it.key() == "DataCompositionOrderItem" {
            cx.item_field_off(it, "Field", Use::Order)
        } else {
            Ok(false)
        }
    })?;
    Ok(())
}

fn own_collections(cx: &mut Ctx, n: &Rc<Node>) -> CallResult<()> {
    if let Some(c) = items_of(n, "Selection") {
        selection(cx, &c)?;
    }
    if let Some(c) = items_of(n, "Filter") {
        filter(cx, &c)?;
    }
    if let Some(c) = items_of(n, "Order") {
        order(cx, &c)?;
    }
    if let Some(c) = items_of(n, "ConditionalAppearance") {
        appearance(cx, &c)?;
    }
    Ok(())
}

fn items_of(n: &Node, prop: &str) -> Option<Rc<Node>> {
    n.child(prop)?.child("Items")
}

fn selection(cx: &mut Ctx, c: &Rc<Node>) -> CallResult<()> {
    for it in c.items_rc() {
        if it.key() == "DataCompositionSelectedFieldGroup"
            && (cx.remove() || used(&it))
            && let Some(inner) = it.child("Items")
        {
            selection(cx, &inner)?;
        }
    }
    drop_where(cx, c, |cx, it| {
        if it.key() == "DataCompositionSelectedField" {
            cx.item_field_off(it, "Field", Use::Selection)
        } else {
            Ok(false)
        }
    })?;
    Ok(())
}

fn any_used(c: &Node) -> bool {
    c.items_rc().iter().any(|it| {
        used(it)
            && (it.key() != "DataCompositionFilterItemGroup"
                || it.child("Items").is_some_and(|inner| any_used(&inner)))
    })
}

fn filter(cx: &mut Ctx, c: &Rc<Node>) -> CallResult<bool> {
    drop_where(cx, c, |cx, it| {
        if it.key() == "DataCompositionFilterItemGroup" {
            let Some(inner) = it.child("Items") else {
                return Ok(false);
            };
            let before = any_used(&inner);
            let changed = filter(cx, &inner)?;
            Ok(if cx.remove() {
                before && !any_used(&inner)
            } else {
                changed && !any_used(&inner)
            })
        } else {
            Ok(cx.item_field_off(it, "LeftValue", Use::Filter)?
                || cx.item_field_off(it, "RightValue", Use::Filter)?)
        }
    })
}

fn appearance(cx: &mut Ctx, c: &Rc<Node>) -> CallResult<()> {
    drop_where(cx, c, |cx, it| {
        if let Some(f) = items_of(it, "Filter") {
            filter(cx, &f)?;
        }
        let Some(fields) = items_of(it, "Fields") else {
            return Ok(false);
        };
        let remove = cx.remove();
        let checked = fields
            .items_rc()
            .iter()
            .filter(|f| remove || used(f))
            .count();
        drop_where(cx, &fields, |cx, f| {
            cx.item_field_off(f, "Field", Use::Selection)
        })?;
        let left = fields
            .items_rc()
            .iter()
            .filter(|f| remove || used(f))
            .count();
        Ok(checked > 0 && left == 0)
    })?;
    Ok(())
}

fn structure(cx: &mut Ctx, c: &Rc<Node>) -> CallResult<()> {
    let mut i = 0;
    let mut changed = false;
    loop {
        let Some(v) = c.items.borrow().get(i).cloned() else {
            break;
        };
        let Some(it) = rc_of(&v) else {
            i += 1;
            continue;
        };
        let group = GROUPS.contains(&it.key());
        let fields = if group {
            items_of(&it, "GroupFields")
        } else {
            None
        };
        let before = fields
            .as_ref()
            .is_some_and(|f| !f.items.borrow().is_empty());
        if let Some(f) = &fields {
            drop_where(cx, f, |cx, g| {
                if g.key() == "DataCompositionGroupField" {
                    cx.item_field_off(g, "Field", Use::Group)
                } else {
                    Ok(false)
                }
            })?;
        }
        let incomplete = |n: &Node| match n.key() {
            "DataCompositionTable" => side_empty(n, "Rows") || side_empty(n, "Columns"),
            "DataCompositionChart" => side_empty(n, "Points") || side_empty(n, "Series"),
            _ => false,
        };
        let was_incomplete = incomplete(&it);
        own_collections(cx, &it)?;
        for prop in ["Structure", "Rows", "Columns", "Points", "Series"] {
            if let Some(s) = it.child(prop) {
                structure(cx, &s)?;
            }
        }
        if !cx.remove() {
            i += 1;
            continue;
        }
        let emptied = before && fields.as_ref().is_some_and(|f| f.items.borrow().is_empty());
        if !group && !was_incomplete && incomplete(&it) {
            c.items.borrow_mut().remove(i);
            changed = true;
            cx.changed = true;
            continue;
        }
        if !emptied || cx.keep_emptied {
            i += 1;
            continue;
        }
        let used = used(&it);
        c.items.borrow_mut().remove(i);
        changed = true;
        cx.changed = true;
        let children: Vec<Value> = match it.child("Structure") {
            Some(s) => std::mem::take(&mut *s.items.borrow_mut()),
            None => Vec::new(),
        };
        let n = children.len();
        for (k, ch) in children.into_iter().enumerate() {
            if let Some(chn) = node_of(&ch) {
                if !used {
                    chn.put("Use", Value::Bool(false));
                }
                *chn.parent.borrow_mut() = Rc::downgrade(c);
            }
            c.items.borrow_mut().insert(i + k, ch);
        }
        i += n;
    }
    if changed {
        renumber(c);
    }
    Ok(())
}

fn drop_where(
    cx: &mut Ctx,
    c: &Rc<Node>,
    mut pred: impl FnMut(&mut Ctx, &Rc<Node>) -> CallResult<bool>,
) -> CallResult<bool> {
    let list: Vec<Value> = c.items.borrow().clone();
    let remove = cx.remove();
    let mut keep = Vec::with_capacity(list.len());
    let mut any = false;
    for v in list {
        let Some(n) = rc_of(&v) else {
            keep.push(v);
            continue;
        };
        if !remove && !used(&n) {
            keep.push(v);
            continue;
        }
        if !pred(cx, &n)? {
            keep.push(v);
            continue;
        }
        any = true;
        cx.touched(&n);
        if remove {
            continue;
        }
        n.put("Use", Value::Bool(false));
        keep.push(v);
    }
    if any && remove {
        *c.items.borrow_mut() = keep;
        renumber(c);
    }
    Ok(any)
}

fn side_empty(n: &Node, prop: &str) -> bool {
    n.child(prop).is_none_or(|s| s.items.borrow().is_empty())
}

fn renumber(c: &Node) {
    for (k, v) in c.items.borrow().iter().enumerate() {
        if let Some(n) = node_of(v) {
            n.iid.set(i32::try_from(k + 1).unwrap_or(i32::MAX));
        }
    }
}
