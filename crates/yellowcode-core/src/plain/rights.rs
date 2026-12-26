use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;

use mdconf::parts::{Right, RightTarget, RightValue, Rights};
use mdconf::{Configuration, LocalString, MdKind, MdObject};
use serde::Serialize;

use super::Reads;
use super::metadata::Format;
use super::module::write_json;
use crate::reason;
use crate::viewer::names::{fold_path_name, kind_from_name, kind_name};
use crate::viewer::out::Lang;
use crate::viewer::path::{self, Target};
use crate::viewer::rights_view::{MAX_CONDITION, RightRestriction};
use crate::viewer::source;

pub const ADMIN_RIGHTS: &[&str] = &[
    "Administration",
    "DataAdministration",
    "UpdateDataBaseConfiguration",
    "ExclusiveMode",
    "TechnicalSpecialistMode",
    "InteractiveOpenExtDataProcessors",
    "InteractiveOpenExtReports",
];

pub const WRITE_RIGHTS: &[&str] = &[
    "Insert",
    "Update",
    "Delete",
    "Posting",
    "UndoPosting",
    "Edit",
    "InteractiveInsert",
    "InteractiveDelete",
    "InteractiveSetDeletionMark",
    "InteractiveClearDeletionMark",
    "InteractiveDeleteMarked",
    "InteractiveDeletePredefinedData",
    "InteractiveSetDeletionMarkPredefinedData",
    "InteractiveClearDeletionMarkPredefinedData",
    "InteractiveDeleteMarkedPredefinedData",
    "InteractivePosting",
    "InteractivePostingRegular",
    "InteractiveUndoPosting",
    "InteractiveChangeOfPosted",
    "Set",
    "Start",
    "InteractiveStart",
    "Execute",
    "InteractiveExecute",
    "InteractiveActivate",
    "EditDataHistoryVersionComment",
    "UpdateDataHistory",
    "UpdateDataHistoryOfMissingData",
    "UpdateDataHistorySettings",
    "UpdateDataHistoryVersionComment",
    "SwitchToDataHistoryVersion",
    "TotalsControl",
];

fn is_admin_right(name: &str) -> bool {
    ADMIN_RIGHTS.contains(&name)
}

fn is_write_right(name: &str) -> bool {
    WRITE_RIGHTS.contains(&name)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RoleClass {
    Admin,
    Write,
    Readonly,
    Empty,
}

impl RoleClass {
    pub fn as_str(self) -> &'static str {
        match self {
            RoleClass::Admin => "admin",
            RoleClass::Write => "write",
            RoleClass::Readonly => "readonly",
            RoleClass::Empty => "empty",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Mode {
    Summary {
        readonly_only: bool,
        admin_only: bool,
    },
    Role {
        role: String,
        kind: Option<String>,
        rls: bool,
    },
    Object {
        object: String,
    },
}

#[derive(Clone)]
pub struct RightsArgs {
    pub source: PathBuf,
    pub mode: Mode,
    pub format: Format,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleFlags {
    pub set_for_new_objects: bool,
    pub set_for_attributes_by_default: bool,
    pub independent_rights_of_child_objects: bool,
}

impl RoleFlags {
    fn from_rights(rights: Option<&Rights>) -> Self {
        Self {
            set_for_new_objects: rights.is_some_and(|r| r.set_for_new_objects),
            set_for_attributes_by_default: rights.is_some_and(|r| r.set_for_attributes_by_default),
            independent_rights_of_child_objects: rights
                .is_some_and(|r| r.independent_rights_of_child_objects),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleSummary {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synonym: Option<String>,
    pub defined: bool,
    pub flags: RoleFlags,
    pub granted_objects: usize,
    pub write_objects: usize,
    pub has_admin_rights: bool,
    pub admin_rights: Vec<String>,
    pub classification: RoleClass,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RlsTemplate {
    pub name: String,
    pub text: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectRightGrant {
    pub object: String,
    pub kind: String,
    pub rights: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub restricted: Vec<RightRestriction>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleObjectGrant {
    pub name: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub synonym: Option<String>,
    pub rights: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub restricted: Vec<RightRestriction>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SummaryReport {
    schema_version: u32,
    mode: &'static str,
    total_roles: usize,
    roles: Vec<RoleSummary>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RoleReport {
    schema_version: u32,
    mode: &'static str,
    role: RoleSummary,
    templates: Vec<RlsTemplate>,
    objects: Vec<ObjectRightGrant>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ObjectReport {
    schema_version: u32,
    mode: &'static str,
    object: String,
    kind: String,
    roles: Vec<RoleObjectGrant>,
}

struct TargetEntry {
    path: String,
    kind: MdKind,
    target: RightTarget,
}

struct ConfigTargets {
    entries: Vec<TargetEntry>,
    by_kind: HashMap<MdKind, Vec<Right>>,
}

impl ConfigTargets {
    fn new(cfg: &Configuration) -> Self {
        let mut by_kind: HashMap<MdKind, Vec<Right>> = HashMap::new();
        let mut entries = Vec::new();

        let mut push_target = |path: String, kind: MdKind, target: RightTarget| {
            let applicable = by_kind
                .entry(kind)
                .or_insert_with(|| Right::applicable(kind));
            if !applicable.is_empty() {
                entries.push(TargetEntry { path, kind, target });
            }
        };

        push_target(
            "Configuration".to_string(),
            MdKind::Configuration,
            RightTarget::Configuration,
        );
        for (path, obj) in all_objects(cfg) {
            push_target(path, obj.kind, RightTarget::Object(obj.id));
        }
        Self { entries, by_kind }
    }

    fn applicable(&self, kind: MdKind) -> &[Right] {
        self.by_kind.get(&kind).map_or(&[], Vec::as_slice)
    }
}

fn cut_condition(s: &str) -> String {
    match s.char_indices().nth(MAX_CONDITION) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

fn all_objects(cfg: &Configuration) -> Vec<(String, &MdObject)> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, &MdObject)> = cfg
        .objects
        .iter()
        .rev()
        .map(|o| (format!("{}.{}", kind_name(o.kind, Lang::En), o.name), o))
        .collect();
    while let Some((p, o)) = stack.pop() {
        for s in o.subsystems.iter().rev() {
            stack.push((format!("{p}.Subsystem.{}", s.name), s));
        }
        out.push((p, o));
    }
    out
}

fn synonym_ru(s: &LocalString) -> Option<String> {
    s.0.iter()
        .find(|(code, _)| code == "ru")
        .or_else(|| s.0.first())
        .map(|(_, text)| text.clone())
        .filter(|t| !t.is_empty())
}

fn stored_map(rights: &Rights) -> HashMap<(&RightTarget, Right), &RightValue> {
    let mut stored: HashMap<(&RightTarget, Right), &RightValue> = HashMap::new();
    for or in &rights.objects {
        for rv in &or.rights {
            stored.entry((&or.target, rv.right)).or_insert(rv);
        }
    }
    stored
}

fn eval_target(
    rights: &Rights,
    stored: &HashMap<(&RightTarget, Right), &RightValue>,
    target: &RightTarget,
    applicable: &[Right],
) -> (Vec<String>, Vec<RightRestriction>) {
    let mut granted = Vec::new();
    let mut restricted = Vec::new();
    for &right in applicable {
        let rv = stored.get(&(target, right)).copied();
        let value = rv.map_or_else(|| rights.default_for(target), |v| v.value);
        if !value {
            continue;
        }
        let name = right.name().to_string();
        let conditions: Vec<String> = rv
            .into_iter()
            .flat_map(|v| &v.restrictions)
            .filter(|r| !r.condition.is_empty())
            .map(|r| cut_condition(&r.condition))
            .collect();
        if !conditions.is_empty() {
            restricted.push(RightRestriction {
                right: name.clone(),
                conditions,
            });
        }
        granted.push(name);
    }
    (granted, restricted)
}

fn classify_role(
    granted_objects: usize,
    write_objects: usize,
    has_admin_rights: bool,
) -> RoleClass {
    if granted_objects == 0 {
        RoleClass::Empty
    } else if has_admin_rights {
        RoleClass::Admin
    } else if write_objects > 0 {
        RoleClass::Write
    } else {
        RoleClass::Readonly
    }
}

fn summarize_role(role: &MdObject, targets: &ConfigTargets) -> RoleSummary {
    let rights = role.rights();
    let flags = RoleFlags::from_rights(rights);
    let mut granted_objects = 0usize;
    let mut write_objects = 0usize;
    let mut admin_set: HashSet<&'static str> = HashSet::new();

    if let Some(rights) = rights {
        let stored = stored_map(rights);
        for entry in &targets.entries {
            let applicable = targets.applicable(entry.kind);
            let mut has_any = false;
            let mut has_write = false;
            for &right in applicable {
                let rv = stored.get(&(&entry.target, right)).copied();
                let value = rv.map_or_else(|| rights.default_for(&entry.target), |v| v.value);
                if !value {
                    continue;
                }
                has_any = true;
                let rname = right.name();
                if is_admin_right(rname) {
                    admin_set.insert(rname);
                }
                if is_write_right(rname) {
                    has_write = true;
                }
            }
            if has_any {
                granted_objects += 1;
                if has_write {
                    write_objects += 1;
                }
            }
        }
    }

    let admin_rights: Vec<String> = ADMIN_RIGHTS
        .iter()
        .copied()
        .filter(|r| admin_set.contains(r))
        .map(String::from)
        .collect();
    let has_admin_rights = !admin_rights.is_empty();
    let classification = classify_role(granted_objects, write_objects, has_admin_rights);

    RoleSummary {
        name: role.name.clone(),
        path: format!("Role.{}", role.name),
        synonym: synonym_ru(&role.synonym),
        defined: rights.is_some(),
        flags,
        granted_objects,
        write_objects,
        has_admin_rights,
        admin_rights,
        classification,
    }
}

fn sorted_roles(cfg: &Configuration) -> Vec<&MdObject> {
    let mut roles: Vec<&MdObject> = cfg
        .objects
        .iter()
        .filter(|o| o.kind == MdKind::Role)
        .collect();
    roles.sort_by(|a, b| {
        fold_path_name(&a.name)
            .cmp(&fold_path_name(&b.name))
            .then_with(|| a.name.cmp(&b.name))
    });
    roles
}

fn resolve_role<'a>(cfg: &'a Configuration, input: &str) -> crate::Result<&'a MdObject> {
    let trimmed = input.trim();
    let full = match trimmed.split_once('.') {
        Some((prefix, _)) if kind_from_name(prefix.trim()).is_some() => trimmed.to_string(),
        _ => format!("Role.{trimmed}"),
    };
    let target = path::resolve(cfg, &full)?;
    match &target {
        Target::Object(o) if o.kind == MdKind::Role => Ok(o),
        _ => Err(reason::tag(
            "user.path.not_role",
            format!("{} is not a role", path::canonical(cfg, &target)),
        )),
    }
}

fn parse_kinds(raw: Option<&str>) -> crate::Result<Option<Vec<MdKind>>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut kinds = Vec::new();
    for item in raw.split(',') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        let kind = kind_from_name(item).ok_or_else(|| format!("unknown metadata kind: {item}"))?;
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    Ok((!kinds.is_empty()).then_some(kinds))
}

pub fn summary(cfg: &Configuration, readonly_only: bool, admin_only: bool) -> Vec<RoleSummary> {
    let targets = ConfigTargets::new(cfg);
    sorted_roles(cfg)
        .into_iter()
        .map(|role| summarize_role(role, &targets))
        .filter(|s| {
            if readonly_only {
                s.classification == RoleClass::Readonly
            } else if admin_only {
                s.classification == RoleClass::Admin
            } else {
                true
            }
        })
        .collect()
}

pub fn inspect_role(
    cfg: &Configuration,
    role_arg: &str,
    kind_filter: Option<&str>,
) -> crate::Result<(RoleSummary, Vec<RlsTemplate>, Vec<ObjectRightGrant>)> {
    let kinds = parse_kinds(kind_filter)?;
    let role = resolve_role(cfg, role_arg)?;
    let targets = ConfigTargets::new(cfg);
    let summary = summarize_role(role, &targets);

    let templates: Vec<RlsTemplate> = role
        .rights()
        .map(|r| {
            r.templates
                .iter()
                .map(|(name, text)| RlsTemplate {
                    name: name.clone(),
                    text: text.clone(),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut objects = Vec::new();
    if let Some(rights) = role.rights() {
        let stored = stored_map(rights);
        for entry in &targets.entries {
            if let Some(ref allowed) = kinds
                && !allowed.contains(&entry.kind)
            {
                continue;
            }
            let (granted, restricted) = eval_target(
                rights,
                &stored,
                &entry.target,
                targets.applicable(entry.kind),
            );
            if granted.is_empty() {
                continue;
            }
            objects.push(ObjectRightGrant {
                object: entry.path.clone(),
                kind: kind_name(entry.kind, Lang::En),
                rights: granted,
                restricted,
            });
        }
    }

    objects.sort_by(|a, b| {
        let a_cfg = a.kind == "Configuration";
        let b_cfg = b.kind == "Configuration";
        b_cfg.cmp(&a_cfg).then_with(|| a.object.cmp(&b.object))
    });

    Ok((summary, templates, objects))
}

pub fn inspect_object(
    cfg: &Configuration,
    object_arg: &str,
) -> crate::Result<(String, String, Vec<RoleObjectGrant>)> {
    let target = path::resolve(cfg, object_arg)?;
    let canonical = path::canonical(cfg, &target);
    let (kind, right_target) = match &target {
        Target::Configuration(_) => (MdKind::Configuration, RightTarget::Configuration),
        Target::Object(o) => (o.kind, RightTarget::Object(o.id)),
        _ => {
            return Err(reason::tag(
                "user.path.not_rights_target",
                format!("{canonical} does not have top-level object rights"),
            ));
        }
    };
    let applicable = Right::applicable(kind);
    let mut grants = Vec::new();
    if !applicable.is_empty() {
        for role in sorted_roles(cfg) {
            let Some(rights) = role.rights() else {
                continue;
            };
            let stored = stored_map(rights);
            let (granted, restricted) = eval_target(rights, &stored, &right_target, &applicable);
            if granted.is_empty() {
                continue;
            }
            grants.push(RoleObjectGrant {
                name: role.name.clone(),
                path: format!("Role.{}", role.name),
                synonym: synonym_ru(&role.synonym),
                rights: granted,
                restricted,
            });
        }
    }
    Ok((canonical, kind_name(kind, Lang::En), grants))
}

fn yes_no(v: bool) -> &'static str {
    if v { "да" } else { "нет" }
}

fn write_summary_text(roles: &[RoleSummary], out: &mut dyn Write) -> crate::Result<()> {
    if roles.is_empty() {
        writeln!(out, "Ролей не найдено.")?;
        return Ok(());
    }
    let name_width = roles
        .iter()
        .map(|r| r.name.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    writeln!(
        out,
        "{:<name_width$}  {:<8}  {:>8}  {:>6}  {:<5}  {:<32}  Синоним",
        "Роль", "Класс", "Объектов", "Запись", "Админ", "Флаги"
    )?;
    for r in roles {
        let flags = format!(
            "новые={}, рекв={}, незав={}",
            yes_no(r.flags.set_for_new_objects),
            yes_no(r.flags.set_for_attributes_by_default),
            yes_no(r.flags.independent_rights_of_child_objects),
        );
        let syn = r.synonym.as_deref().unwrap_or("");
        writeln!(
            out,
            "{:<name_width$}  {:<8}  {:>8}  {:>6}  {:<5}  {:<32}  {}",
            r.name,
            r.classification.as_str(),
            r.granted_objects,
            r.write_objects,
            yes_no(r.has_admin_rights),
            flags,
            syn,
        )?;
    }
    Ok(())
}

fn write_role_text(
    summary: &RoleSummary,
    templates: &[RlsTemplate],
    objects: &[ObjectRightGrant],
    show_rls: bool,
    out: &mut dyn Write,
) -> crate::Result<()> {
    match &summary.synonym {
        Some(syn) => writeln!(out, "Роль: {} ({})", summary.path, syn)?,
        None => writeln!(out, "Роль: {}", summary.path)?,
    }
    writeln!(
        out,
        "Класс: {} (объектов: {}, запись: {}, админ: {})",
        summary.classification.as_str(),
        summary.granted_objects,
        summary.write_objects,
        yes_no(summary.has_admin_rights),
    )?;
    writeln!(
        out,
        "Флаги: setForNewObjects={}, setForAttributesByDefault={}, independentRightsOfChildObjects={}",
        summary.flags.set_for_new_objects,
        summary.flags.set_for_attributes_by_default,
        summary.flags.independent_rights_of_child_objects,
    )?;
    if !summary.defined {
        writeln!(out, "Права не заданы (отсутствует запись прав).")?;
        return Ok(());
    }
    if !summary.admin_rights.is_empty() {
        writeln!(
            out,
            "Права администратора: {}",
            summary.admin_rights.join(", ")
        )?;
    }
    if show_rls || !templates.is_empty() {
        writeln!(out)?;
        if templates.is_empty() {
            writeln!(out, "Шаблоны ограничений (RLS): нет")?;
        } else {
            writeln!(out, "Шаблоны ограничений (RLS) ({}):", templates.len())?;
            for tpl in templates {
                writeln!(out, "  {}:", tpl.name)?;
                for line in tpl.text.lines() {
                    writeln!(out, "    {line}")?;
                }
            }
        }
    }
    writeln!(out)?;
    if objects.is_empty() {
        writeln!(out, "Нет объектов с выданными правами.")?;
        return Ok(());
    }
    writeln!(out, "Права по объектам ({}):", objects.len())?;
    for obj in objects {
        writeln!(out, "  {}: {}", obj.object, obj.rights.join(", "))?;
        for r in &obj.restricted {
            for cond in &r.conditions {
                let single_line = cond.replace('\n', " ");
                writeln!(out, "    RLS [{}]: {}", r.right, single_line)?;
            }
        }
    }
    Ok(())
}

fn write_object_text(
    object: &str,
    kind: &str,
    roles: &[RoleObjectGrant],
    out: &mut dyn Write,
) -> crate::Result<()> {
    writeln!(out, "Объект: {object} ({kind})")?;
    if roles.is_empty() {
        writeln!(out, "Нет ролей с правами на этот объект.")?;
        return Ok(());
    }
    writeln!(out, "Ролей с правами: {}", roles.len())?;
    writeln!(out)?;
    for r in roles {
        match &r.synonym {
            Some(syn) => writeln!(out, "  {} ({}): {}", r.path, syn, r.rights.join(", "))?,
            None => writeln!(out, "  {}: {}", r.path, r.rights.join(", "))?,
        }
        for rest in &r.restricted {
            for cond in &rest.conditions {
                let single_line = cond.replace('\n', " ");
                writeln!(out, "    RLS [{}]: {}", rest.right, single_line)?;
            }
        }
    }
    Ok(())
}

pub fn run_on_config(
    cfg: &Configuration,
    mode: &Mode,
    format: Format,
    out: &mut dyn Write,
) -> crate::Result<()> {
    match mode {
        Mode::Summary {
            readonly_only,
            admin_only,
        } => {
            let roles = summary(cfg, *readonly_only, *admin_only);
            match format {
                Format::Text => write_summary_text(&roles, out),
                Format::Json => {
                    let report = SummaryReport {
                        schema_version: 1,
                        mode: "summary",
                        total_roles: roles.len(),
                        roles,
                    };
                    write_json(out, &serde_json::to_value(report)?)
                }
            }
        }
        Mode::Role { role, kind, rls } => {
            let (summary, templates, objects) = inspect_role(cfg, role, kind.as_deref())?;
            match format {
                Format::Text => write_role_text(&summary, &templates, &objects, *rls, out),
                Format::Json => {
                    let report = RoleReport {
                        schema_version: 1,
                        mode: "role",
                        role: summary,
                        templates,
                        objects,
                    };
                    write_json(out, &serde_json::to_value(report)?)
                }
            }
        }
        Mode::Object { object } => {
            let (canonical, kind, roles) = inspect_object(cfg, object)?;
            match format {
                Format::Text => write_object_text(&canonical, &kind, &roles, out),
                Format::Json => {
                    let report = ObjectReport {
                        schema_version: 1,
                        mode: "object",
                        object: canonical,
                        kind,
                        roles,
                    };
                    write_json(out, &serde_json::to_value(report)?)
                }
            }
        }
    }
}

pub fn run_with_memory_limit(
    args: RightsArgs,
    memory_limit: Option<String>,
    out: &mut dyn Write,
) -> crate::Result<()> {
    let memory = source::OpenMemory::resolve(memory_limit)?;
    let opts = super::load_options(Reads::Rights);
    let cfg = source::open_with_memory_bounded(&args.source, &opts, super::BOUNDED_CACHE, &memory)?;
    run_on_config(&cfg, &args.mode, args.format, out)
}
