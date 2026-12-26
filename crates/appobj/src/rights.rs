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
                Some(r) => role_rights(r, &m.index, words),
                None => RoleRights {
                    default: false,
                    attributes_default: false,
                    independent_children: false,
                    configuration: None,
                    objects: HashMap::new(),
                    std_attrs: HashMap::new(),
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

fn read_refusal(what: &str) -> HostError {
    HostError::not_implemented("P6", &format!("чтение данных под пользователем: {what}"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadFieldScope {
    All,
    InfoRegRecordSetRead,
    InfoRegManagerGet,
}

fn conditional(rights: &md_model::parts::Rights, object: &MdTarget, right: MdRight) -> bool {
    rights
        .restrictions(object, right)
        .iter()
        .any(|r| !r.condition.trim().is_empty() || !r.fields.is_empty())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Records {
    Free,
    Restricted,
    Mixed,
}

pub(crate) fn records(
    app: &crate::Application,
    user: &crate::SessionUser,
    object: &MdTarget,
    right: MdRight,
) -> Records {
    let config = &app.model().config;
    let mut found = Records::Free;
    let mut plain = false;
    for role in user.roles.iter().filter_map(|id| config.object(*id)) {
        let Some(rights) = role.rights() else {
            continue;
        };
        if conditional(rights, object, right) {
            found = Records::Restricted;
        } else if rights.value(object, right) {
            if rights.set_for_attributes_by_default {
                return Records::Free;
            }
            plain = true;
        }
    }
    if found == Records::Restricted && plain {
        return Records::Mixed;
    }
    found
}

pub(crate) fn records_restricted(
    app: &crate::Application,
    user: &crate::SessionUser,
    object: &MdTarget,
    right: MdRight,
) -> bool {
    records(app, user, object, right) == Records::Restricted
}

pub(crate) fn data_read(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
) -> Result<DataRead, HostError> {
    data_read_scoped(ex, app, md, ReadFieldScope::All)
}

pub(crate) fn data_read_scoped(
    ex: &mut bsl_vm::Execution,
    app: &crate::Application,
    md: Uuid16,
    scope: ReadFieldScope,
) -> Result<DataRead, HostError> {
    let privileged = ex.effective_flags().privileged;
    let Some(ctx) = crate::session::call_ctx(ex) else {
        return Err(HostError::not_implemented(
            "P6",
            "application read security provider",
        ));
    };
    if ctx.sess.user().no_users || privileged {
        return Ok(DataRead::Allowed);
    }
    let user = ctx.sess.user().clone();
    let Some(read) = MdRight::from_name("Read") else {
        return Err(read_refusal("право Чтение не найдено"));
    };
    let config = &app.model().config;
    let Some(obj) = config.object(md) else {
        return Err(read_refusal("объект вне конфигурации"));
    };
    if !read.is_applicable(obj.kind) {
        return Err(read_refusal("вид объекта без права Чтение"));
    }
    if matches!(
        scope,
        ReadFieldScope::InfoRegRecordSetRead | ReadFieldScope::InfoRegManagerGet
    ) {
        if !app.has_right(&user, RightTarget::Object(md), Right(read)) {
            return Ok(DataRead::Denied);
        }
        if scope == ReadFieldScope::InfoRegManagerGet
            && !obj.children.iter().any(|c| c.tag == ChildTag::Resource)
        {
            return Ok(DataRead::Allowed);
        }
    }
    let mut fields = Vec::new();
    match scope {
        ReadFieldScope::All | ReadFieldScope::InfoRegRecordSetRead => {
            let mut stack: Vec<&md_model::Child> = obj.children.iter().collect();
            while let Some(c) = stack.pop() {
                fields.push(c.id);
                stack.extend(c.children.iter());
            }
        }
        ReadFieldScope::InfoRegManagerGet => {
            for c in &obj.children {
                if matches!(c.tag, ChildTag::Dimension | ChildTag::Resource) {
                    fields.push(c.id);
                }
            }
        }
    }
    let check_std_attrs = scope != ReadFieldScope::InfoRegManagerGet;
    let object = MdTarget::Object(md);
    if records_restricted(app, &user, &object, read) {
        return Err(read_refusal("ограничение на уровне записей"));
    }
    if obj.kind == md_model::MdKind::DocumentJournal
        && app.has_right(&user, RightTarget::Object(md), Right(read))
        && crate::journal::hides_documents(app, &user, md)
    {
        return Err(read_refusal("журнал с видом документа без права"));
    }
    for role in user.roles.iter().filter_map(|id| config.object(*id)) {
        let Some(rights) = role.rights() else {
            continue;
        };
        let field_right = rights.objects.iter().any(|o| {
            let named = match &o.target {
                MdTarget::Child { id, field: true } => fields.contains(id),
                MdTarget::StandardAttribute { owner, .. } => check_std_attrs && *owner == md,
                _ => false,
            };
            named && o.rights.iter().any(|rv| rv.right == read)
        });
        let fields_by_default = rights.set_for_attributes_by_default
            || !rights.value(&object, read)
            || fields.is_empty();
        if field_right || !fields_by_default {
            return Err(read_refusal("права на поля"));
        }
    }
    Ok(
        if app.has_right(&user, RightTarget::Object(md), Right(read)) {
            DataRead::Allowed
        } else {
            DataRead::Denied
        },
    )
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
    };
    let mut seen: HashMap<Option<Uuid16>, Vec<bool>> = HashMap::new();
    let mut seen_std: HashMap<(Uuid16, String), Vec<bool>> = HashMap::new();
    for o in &r.objects {
        if let MdTarget::StandardAttribute { owner, .. } = &o.target {
            let Some((_, attr_name)) = o.full_name.rsplit_once(".StandardAttribute.") else {
                continue;
            };
            let key = (*owner, bsl_prim::fold_name(attr_name));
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
