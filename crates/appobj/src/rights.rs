use crate::model::Uuid16;
use bsl_vm::HostError;
use md_model::parts::{Right as MdRight, RightTarget as MdTarget, Rights};
use md_model::{ChildTag, MdKind};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RightTarget<'a> {
    Object(Uuid16),
    StandardAttribute {
        owner: Uuid16,
        name: &'a str,
    },
    HttpMethod {
        service: Uuid16,
        template: &'a str,
        method: &'a str,
    },
    Configuration,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Right(pub MdRight);

#[derive(Clone, Debug)]
struct Bits(Vec<u64>);

impl Bits {
    fn filled(words: usize, on: bool) -> Bits {
        Bits(vec![if on { u64::MAX } else { 0 }; words])
    }

    fn set(&mut self, i: usize, on: bool) {
        if let Some(w) = self.0.get_mut(i / 64) {
            let m = 1u64 << (i % 64);
            if on {
                *w |= m;
            } else {
                *w &= !m;
            }
        }
    }

    fn get(&self, i: usize) -> bool {
        self.0
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }
}

#[derive(Clone, Debug)]
struct RoleRights {
    default: bool,
    attributes_default: bool,
    independent_children: bool,
    configuration: Option<Bits>,
    objects: HashMap<Uuid16, Bits>,
    std_attrs: HashMap<(Uuid16, String), Bits>,
    unknown_parts: HashMap<Uuid16, Bits>,
}

#[derive(Clone, Copy)]
pub(crate) enum MatrixTarget<'a> {
    Configuration,
    Object(Uuid16),
    StandardAttribute { owner: Uuid16, name: &'a str },
}

#[derive(Debug, Default)]
pub(crate) struct RightsMatrix {
    index: HashMap<MdRight, usize>,
    role_ix: HashMap<Uuid16, usize>,
    roles: Vec<RoleRights>,
    default_roles: Vec<Uuid16>,
    parent_of: HashMap<Uuid16, Uuid16>,
    fields: HashSet<Uuid16>,
}

fn is_field_tag(tag: ChildTag) -> bool {
    matches!(
        tag,
        ChildTag::Attribute
            | ChildTag::TabularSection
            | ChildTag::Dimension
            | ChildTag::Resource
            | ChildTag::AddressingAttribute
            | ChildTag::AccountingFlag
            | ChildTag::ExtDimensionAccountingFlag
            | ChildTag::Field
    )
}

fn collect_children(
    parent: Uuid16,
    children: &[md_model::Child],
    parent_of: &mut HashMap<Uuid16, Uuid16>,
    fields: &mut HashSet<Uuid16>,
) {
    for c in children {
        let field = is_field_tag(c.tag);
        if field {
            fields.insert(c.id);
        }
        if field || c.tag == ChildTag::Command {
            parent_of.insert(c.id, parent);
        }
        collect_children(c.id, &c.children, parent_of, fields);
    }
}

fn collect_subsystems(
    parent: Uuid16,
    subs: &[md_model::MdObject],
    parent_of: &mut HashMap<Uuid16, Uuid16>,
) {
    for s in subs {
        parent_of.insert(s.id, parent);
        collect_subsystems(s.id, &s.subsystems, parent_of);
    }
}

impl RightsMatrix {
    pub(crate) fn build(config: &md_model::Configuration) -> RightsMatrix {
        let index: HashMap<MdRight, usize> =
            MdRight::all().enumerate().map(|(i, r)| (r, i)).collect();
        let words = index.len().div_ceil(64);
        let mut m = RightsMatrix {
            index,
            ..RightsMatrix::default()
        };
        for o in &config.objects {
            collect_children(o.id, &o.children, &mut m.parent_of, &mut m.fields);
            if o.kind == MdKind::Subsystem {
                collect_subsystems(o.id, &o.subsystems, &mut m.parent_of);
            }
        }
        for role in config.of_kind(MdKind::Role) {
            let rr = match role.rights() {
                Some(r) => {
                    let mut unknown: Vec<&str> = (r.objects.iter())
                        .filter(|o| o.target.owner_of_unknown_part().is_some())
                        .filter_map(|o| o.full_name.split(".Standard").next())
                        .collect();
                    unknown.sort_unstable();
                    unknown.dedup();
                    if !unknown.is_empty() {
                        eprintln!(
                            "yellowcode: the role {} names fields of {} in a form not known, what it forbids closes all their standard fields",
                            role.name,
                            unknown.join(", ")
                        );
                    }
                    role_rights(r, &m.index, words)
                }
                None => RoleRights {
                    default: false,
                    attributes_default: false,
                    independent_children: false,
                    configuration: None,
                    objects: HashMap::new(),
                    std_attrs: HashMap::new(),
                    unknown_parts: HashMap::new(),
                },
            };
            m.role_ix.insert(role.id, m.roles.len());
            m.roles.push(rr);
        }
        m.default_roles = default_roles(config);
        m
    }

    pub(crate) fn is_default_role(&self, id: &Uuid16) -> bool {
        self.default_roles.contains(id)
    }

    pub(crate) fn default_roles(&self) -> &[Uuid16] {
        &self.default_roles
    }

    fn role_has(&self, rr: &RoleRights, target: MatrixTarget<'_>, right_idx: usize) -> bool {
        match target {
            MatrixTarget::Configuration => rr
                .configuration
                .as_ref()
                .map_or(rr.default, |b| b.get(right_idx)),
            MatrixTarget::Object(id) => {
                let def = if self.fields.contains(&id) {
                    rr.attributes_default
                } else {
                    rr.default
                };
                let own = rr.objects.get(&id).map_or(def, |b| b.get(right_idx));
                if !own {
                    return false;
                }
                if !rr.independent_children
                    && let Some(&parent) = self.parent_of.get(&id)
                {
                    return self.role_has(rr, MatrixTarget::Object(parent), right_idx);
                }
                true
            }
            MatrixTarget::StandardAttribute { owner, name } => {
                if (rr.unknown_parts.get(&owner)).is_some_and(|b| b.get(right_idx)) {
                    return false;
                }
                let key = (owner, bsl_prim::fold_name(name));
                let own = rr
                    .std_attrs
                    .get(&key)
                    .map_or(rr.attributes_default, |b| b.get(right_idx));
                if !own {
                    return false;
                }
                if !rr.independent_children {
                    return self.role_has(rr, MatrixTarget::Object(owner), right_idx);
                }
                true
            }
        }
    }

    pub(crate) fn any_role(&self, roles: &[Uuid16], target: Option<&Uuid16>, right: Right) -> bool {
        let t = match target {
            Some(&id) => MatrixTarget::Object(id),
            None => MatrixTarget::Configuration,
        };
        self.any_role_target(roles, t, right)
    }

    pub(crate) fn any_role_target(
        &self,
        roles: &[Uuid16],
        target: MatrixTarget<'_>,
        right: Right,
    ) -> bool {
        let Some(&i) = self.index.get(&right.0) else {
            return false;
        };
        roles.iter().any(|r| {
            let Some(rr) = self.role_ix.get(r).and_then(|&k| self.roles.get(k)) else {
                return false;
            };
            self.role_has(rr, target, i)
        })
    }

    pub(crate) fn has_role(&self, id: &Uuid16) -> bool {
        self.role_ix.contains_key(id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DataRead {
    Allowed,
    Denied,
}

pub(crate) fn read_refusal(what: &str) -> HostError {
    HostError::not_implemented("P6", &format!("чтение данных под пользователем: {what}"))
}

pub(crate) fn data_read(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
) -> Result<DataRead, HostError> {
    unconditional(data_read_conditions(ex, app, md)?)
}

pub(crate) fn data_read_register_get(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
) -> Result<DataRead, HostError> {
    let unread = app
        .model()
        .config
        .object(md)
        .is_some_and(|obj| !obj.children.iter().any(|c| c.tag == ChildTag::Resource));
    unconditional(data_read_of(ex, app, md, unread)?)
}

pub(crate) fn read_is_denied(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
) -> Result<bool, HostError> {
    Ok(matches!(
        data_read_of(ex, app, md, true)?.0,
        DataRead::Denied
    ))
}

fn unconditional(
    (read, conditions): (DataRead, Vec<std::sync::Arc<query_ir::AccessPredicate>>),
) -> Result<DataRead, HostError> {
    if !conditions.is_empty() {
        return Err(read_refusal("ограничение на уровне записей: условие"));
    }
    Ok(read)
}

pub(crate) fn data_read_conditions(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
) -> Result<(DataRead, Vec<std::sync::Arc<query_ir::AccessPredicate>>), HostError> {
    data_read_of(ex, app, md, false)
}

fn data_read_of(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
    unread: bool,
) -> Result<(DataRead, Vec<std::sync::Arc<query_ir::AccessPredicate>>), HostError> {
    let privileged = ex.effective_flags().privileged;
    let Some(ctx) = crate::session::call_ctx(ex) else {
        return Err(HostError::not_implemented(
            "P6",
            "application read security provider",
        ));
    };
    let presenting = std::mem::take(&mut ctx.presenting);
    if ctx.sess.user().no_users || privileged {
        return Ok((DataRead::Allowed, Vec::new()));
    }
    let user = ctx.sess.user().clone();
    let Some(read) = MdRight::from_name("Read") else {
        return Err(read_refusal("право Чтение не найдено"));
    };
    let Some(kind) = app.model().object_of(md).map(|o| o.kind) else {
        return Err(read_refusal("объект вне конфигурации"));
    };
    if !read.is_applicable(kind) {
        return Err(read_refusal("вид объекта без права Чтение"));
    }
    if !app.has_right(&user, RightTarget::Object(md), Right(read)) {
        return Ok((DataRead::Denied, Vec::new()));
    }
    if unread {
        return Ok((DataRead::Allowed, Vec::new()));
    }
    if presenting && crate::records::given_plain(app, &user, md, read) {
        return Ok((DataRead::Allowed, Vec::new()));
    }
    let conditions = match crate::records::in_call(ex, app, &user, md, read)? {
        crate::records::Records::Conditions(conditions) => conditions,
        other => match other.refusal() {
            None => Vec::new(),
            Some(why) => {
                return Err(read_refusal(&format!(
                    "ограничение на уровне записей: {why}"
                )));
            }
        },
    };
    if kind == md_model::MdKind::DocumentJournal && crate::journal::hides_documents(app, &user, md)
    {
        return Err(read_refusal("журнал с видом документа без права"));
    }
    Ok((DataRead::Allowed, conditions))
}

pub(crate) fn of_presentation<T>(
    ex: &mut bsl_vm::Execution,
    read: impl FnOnce(&mut bsl_vm::Execution) -> T,
) -> T {
    let set = |ex: &mut bsl_vm::Execution, on: bool| {
        if let Some(ctx) = crate::session::call_ctx(ex) {
            ctx.presenting = on;
        }
    };
    set(ex, true);
    let out = read(ex);
    set(ex, false);
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MovementsRead {
    NoRight,
    Conditions(String),
}

pub fn movements_read(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    doc: &bsl_vm::Value,
    asked: impl Fn(&str) -> bool,
) -> Result<Vec<MovementsRead>, HostError> {
    let mut out = Vec::new();
    if !reads_under_rights(ex) {
        return Ok(out);
    }
    let Some(r) = crate::values::refs::as_ref(doc) else {
        return Ok(out);
    };
    for &md in &app.model().obj(r.obj).behavior.register_records {
        let Some(register) = app.model().by_uuid(md).map(|id| app.model().obj(id)) else {
            continue;
        };
        if !asked(&register.name) {
            continue;
        }
        let (read, conditions) = data_read_conditions(ex, app, md)?;
        if read == DataRead::Denied {
            out.push(MovementsRead::NoRight);
            break;
        }
        if !conditions.is_empty() {
            out.push(MovementsRead::Conditions(format!(
                "{}.{}",
                register.kind.name(platform_catalog::messages::Lang::Ru),
                register.name
            )));
        }
    }
    Ok(out)
}

pub fn hides_records(e: &bsl_vm::error::ErrorInfo) -> bool {
    let mut at = Some(e);
    while let Some(e) = at {
        if e.description
            .to_string_lossy()
            .contains(crate::select::RECORD_DENIED)
        {
            return true;
        }
        at = e.cause.as_deref();
    }
    false
}

pub fn reads_under_rights(ex: &mut bsl_vm::Execution) -> bool {
    !ex.effective_flags().privileged
        && crate::session::call_ctx(ex).is_some_and(|ctx| !ctx.sess.user().no_users)
}

pub(crate) fn may_read(ex: &mut bsl_vm::Execution, app: &crate::Application, md: Uuid16) -> bool {
    !reads_under_rights(ex)
        || MdRight::from_name("Read")
            .is_some_and(|read| app.session_md_right(ex, RightTarget::Object(md), Right(read)))
}

pub(crate) fn usable(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    obj: crate::model::ObjId,
) -> bool {
    let md = app.model().obj(obj).md;
    md_model::parts::Right::from_name("Use")
        .is_none_or(|r| app.session_md_right(ex, RightTarget::Object(md), Right(r)))
}

pub(crate) fn access_violation() -> HostError {
    use crate::errors::{keys, render};
    use platform_catalog::messages::Lang;
    let mut e = HostError::text(
        &render(keys::DB_ACCESS, &[], Lang::Ru),
        &render(keys::DB_ACCESS, &[], Lang::En),
    );
    e.categories = Some(bsl_vm::CategorySet::of(&[
        bsl_vm::Category::AllErrors,
        bsl_vm::Category::ScriptRuntimeError,
        bsl_vm::Category::OtherError,
    ]));
    e
}

fn default_roles(config: &md_model::Configuration) -> Vec<Uuid16> {
    let Some(md_model::Value::RefList(refs)) = config
        .props
        .iter()
        .find(|p| p.name == "DefaultRoles")
        .map(|p| &p.value)
    else {
        return Vec::new();
    };
    let by_name = |name: &str| -> Option<Uuid16> {
        let name = bsl_prim::fold_name(name.strip_prefix("Role.")?);
        config
            .of_kind(MdKind::Role)
            .find(|o| bsl_prim::fold_name(&o.name) == name)
            .map(|o| o.id)
    };
    refs.iter()
        .filter_map(|r| r.id.or_else(|| by_name(&r.name)))
        .collect()
}

fn role_rights(r: &Rights, index: &HashMap<MdRight, usize>, words: usize) -> RoleRights {
    let mut rr = RoleRights {
        default: r.set_for_new_objects,
        attributes_default: r.set_for_attributes_by_default,
        independent_children: r.independent_rights_of_child_objects,
        configuration: None,
        objects: HashMap::new(),
        std_attrs: HashMap::new(),
        unknown_parts: HashMap::new(),
    };
    let mut seen: HashMap<Option<Uuid16>, Vec<bool>> = HashMap::new();
    let mut seen_std: HashMap<(Uuid16, String), Vec<bool>> = HashMap::new();
    for o in &r.objects {
        if let MdTarget::StandardAttribute { owner, .. } = &o.target {
            if o.target.owner_of_unknown_part().is_some() {
                let shut = rr
                    .unknown_parts
                    .entry(*owner)
                    .or_insert_with(|| Bits::filled(words, false));
                for rv in o.rights.iter().filter(|rv| !rv.value) {
                    if let Some(&i) = index.get(&rv.right) {
                        shut.set(i, true);
                    }
                }
                continue;
            }
            let section = o.full_name.split_once(".StandardTabularSection.");
            let attr_name = match section {
                Some((_, section)) => section.replace(".StandardAttribute.", "."),
                None => match o.full_name.rsplit_once(".StandardAttribute.") {
                    Some((_, name)) => name.to_string(),
                    None => continue,
                },
            };
            let key = (*owner, bsl_prim::fold_name(&attr_name));
            let slot = rr
                .std_attrs
                .entry(key.clone())
                .or_insert_with(|| Bits::filled(words, r.default_for(&o.target)));
            let seen = seen_std
                .entry(key)
                .or_insert_with(|| vec![false; index.len()]);
            for rv in &o.rights {
                let Some(&i) = index.get(&rv.right) else {
                    continue;
                };
                if seen.get(i).copied().unwrap_or(true) {
                    continue;
                }
                if let Some(s) = seen.get_mut(i) {
                    *s = true;
                }
                slot.set(i, rv.value);
            }
            continue;
        }
        let key = match &o.target {
            MdTarget::Configuration => None,
            MdTarget::Object(id) | MdTarget::Child { id, .. } => Some(*id),
            MdTarget::StandardAttribute { .. } => unreachable!(),
        };
        let slot = match key {
            Some(id) => rr
                .objects
                .entry(id)
                .or_insert_with(|| Bits::filled(words, r.default_for(&o.target))),
            None => rr
                .configuration
                .get_or_insert_with(|| Bits::filled(words, r.default_for(&o.target))),
        };
        let seen = seen.entry(key).or_insert_with(|| vec![false; index.len()]);
        for rv in &o.rights {
            let Some(&i) = index.get(&rv.right) else {
                continue;
            };
            if seen.get(i).copied().unwrap_or(true) {
                continue;
            }
            if let Some(s) = seen.get_mut(i) {
                *s = true;
            }
            slot.set(i, rv.value);
        }
    }
    rr
}

pub(crate) fn register(app: &std::sync::Arc<crate::Application>, reg: &mut bsl_vm::Registry) {
    use crate::meta::{MdKey, arg_value, key_of};
    use crate::model::MdPath;
    use crate::session::call_ctx;
    use bsl_vm::{Arg, CallResult, Execution, HostError, Value};

    reg.global_fn(
        "ИмяПользователя",
        "UserName",
        std::sync::Arc::new(|ex: &mut Execution, _: &mut [Arg]| -> CallResult<Value> {
            let name = call_ctx(ex).map_or(String::new(), |c| c.sess.user().name.clone());
            Ok(Value::from(name.as_str()))
        }),
    );
    reg.global_fn(
        "ПолноеИмяПользователя",
        "UserFullName",
        std::sync::Arc::new(|ex: &mut Execution, _: &mut [Arg]| -> CallResult<Value> {
            let name = call_ctx(ex).map_or(String::new(), |c| c.sess.user().full_name.clone());
            Ok(Value::from(name.as_str()))
        }),
    );
    let app = app.clone();
    reg.global_fn(
        "РольДоступна",
        "IsInRole",
        std::sync::Arc::new(
            move |ex: &mut Execution, args: &mut [Arg]| -> CallResult<Value> {
                let v = arg_value(ex, args, 0)?;
                let bad = || -> bsl_vm::CallError {
                    let mut e = HostError::key(bsl_stdlib::bind::msg::VALUE_MISMATCH);
                    e.msg = bsl_vm::error::MsgRef::Key(bsl_vm::error::MsgKey {
                        key: bsl_stdlib::bind::msg::VALUE_MISMATCH,
                        args: vec!["1".into()],
                        suffix: String::new(),
                    });
                    e.into()
                };
                let cfg = &app.model().config;
                let role = match &v {
                    Value::String(s) => {
                        let want = bsl_prim::fold_name(&s.to_string_lossy());
                        cfg.of_kind(MdKind::Role)
                            .find(|r| bsl_prim::fold_name(&r.name) == want)
                            .map(|r| r.id)
                    }
                    other => match key_of(other) {
                        Some(MdKey::Path(MdPath::Other(i))) => cfg
                            .objects
                            .get(i)
                            .filter(|o| o.kind == MdKind::Role)
                            .map(|o| o.id),
                        _ => None,
                    },
                };
                let Some(role) = role.filter(|r| app.rights.has_role(r)) else {
                    return Err(bad());
                };
                let member = call_ctx(ex).map(|c| c.sess.user()).is_some_and(|u| {
                    if u.no_users {
                        app.rights.is_default_role(&role)
                    } else {
                        u.roles.contains(&role)
                    }
                });
                Ok(Value::Bool(member))
            },
        ),
    );
}
