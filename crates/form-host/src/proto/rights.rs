use std::collections::{BTreeSet, HashMap, HashSet};

use appobj::{Application, OBJECT_STANDARD_ATTRS, Right, RightTarget};
use brace::Guid;
use bsl_prim::fold_name;
use md_model::parts::Right as MdRight;
use md_model::{ChildTag, Configuration, MdKind, MdObject, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FieldIMode {
    ReadOnly,
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UseForRoles {
    pub common: bool,
    pub roles: Vec<(String, bool)>,
}

impl Default for UseForRoles {
    fn default() -> Self {
        Self {
            common: true,
            roles: Vec::new(),
        }
    }
}

impl UseForRoles {
    pub(crate) fn parse(node: roxmltree::Node<'_, '_>) -> Self {
        let mut common = true;
        let mut roles = Vec::new();
        for ch in node.children().filter(|c| c.is_element()) {
            match ch.tag_name().name() {
                "Common" => {
                    if let Some(t) = ch.text().map(str::trim) {
                        common = t != "false";
                    }
                }
                "Value" => {
                    let Some(name) = ch.attribute("name") else {
                        continue;
                    };
                    let role = name
                        .strip_prefix("Role.")
                        .or_else(|| name.strip_prefix("Роль."))
                        .unwrap_or(name);
                    let val = ch.text().map(str::trim) != Some("false");
                    roles.push((fold_name(role), val));
                }
                _ => {}
            }
        }
        Self { common, roles }
    }

    pub(crate) fn is_use(&self, cfg: &Configuration, role_ids: &[Guid]) -> bool {
        if role_ids.is_empty() {
            return self.common;
        }
        for id in role_ids {
            let role_name = cfg
                .of_kind(MdKind::Role)
                .find(|r| r.id == *id)
                .map(|r| fold_name(&r.name));
            let eff = role_name
                .as_deref()
                .and_then(|n| self.roles.iter().find(|(r, _)| r == n).map(|(_, v)| *v))
                .unwrap_or(self.common);
            if eff {
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FormRights {
    pub list: super::elements::ListRights,
    pub restricted: bool,
    pub based_on_denied: HashSet<Guid>,
    pub cmd_denied: HashSet<Guid>,
    pub denied_cmd_buttons: HashSet<String>,
    pub form_cmd_denied: HashSet<String>,
    pub nav_denied: HashSet<Guid>,
    pub object_denied: Vec<&'static str>,
    pub unviewable_items: HashSet<String>,
    pub user_hidden_items: BTreeSet<String>,
    pub user_shown_items: BTreeSet<String>,
    pub readonly_items: HashSet<String>,
    pub cleared_aux_paths: HashSet<(String, String)>,
    pub choice_off: BTreeSet<String>,
    pub added_columns: Vec<String>,
    pub field_imode: std::sync::Arc<HashMap<(String, String), FieldIMode>>,
    pub closed_in_lists: HashMap<String, ClosedFields>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ClosedFields(std::sync::Arc<BTreeSet<String>>);

fn names_field(word: &str, field: &str) -> bool {
    const AFTER: [&str; 15] = [
        "остаток",
        "развернутыйостаток",
        "оборот",
        "приход",
        "расход",
        "начальный",
        "конечный",
        "короборот",
        "balance",
        "splittedbalance",
        "turnover",
        "receipt",
        "expense",
        "opening",
        "closing",
    ];
    word.strip_prefix(field).is_some_and(|rest| {
        matches!(rest, "" | "дт" | "кт" | "dr" | "cr")
            || rest.starts_with("corturnover")
            || AFTER.iter().any(|w| rest.starts_with(w))
    })
}

impl ClosedFields {
    pub(crate) fn without(&self, other: impl Fn(&str) -> bool) -> Self {
        if self.0.iter().any(|n| other(n)) {
            Self::of(self.0.iter().filter(|n| !other(n)).cloned().collect())
        } else {
            self.clone()
        }
    }

    pub(crate) fn and(&self, other: &Self) -> Self {
        if other.0.is_empty() {
            return self.clone();
        }
        if self.0.is_empty() {
            return other.clone();
        }
        Self::of(self.0.union(&other.0).cloned().collect())
    }

    pub(crate) fn of(names: BTreeSet<String>) -> ClosedFields {
        ClosedFields(names.into())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn among(&self, names: &BTreeSet<String>) -> String {
        let among: Vec<&str> = (self.0.iter())
            .filter(|n| names.iter().any(|w| names_field(w, n)))
            .map(String::as_str)
            .collect();
        among.join(", ")
    }

    pub(crate) fn any_of(&self, names: &BTreeSet<String>) -> bool {
        (self.0.iter()).any(|n| names.iter().any(|w| names_field(w, n)))
    }

    pub(crate) fn has(&self, en: Option<&str>, ru: &str) -> bool {
        !self.0.is_empty()
            && (self.0.contains(&fold_name(ru))
                || en.is_some_and(|n| self.0.contains(&fold_name(n))))
    }
}

impl std::hash::Hash for FormRights {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.restricted.hash(state);
        self.user_hidden_items.hash(state);
        self.user_shown_items.hash(state);
        self.unviewable_items.len().hash(state);
        self.readonly_items.len().hash(state);
        self.cmd_denied.len().hash(state);
        self.denied_cmd_buttons.len().hash(state);
    }
}

impl FormRights {
    pub(crate) fn closed_in(&self, attr: &str) -> ClosedFields {
        (self.closed_in_lists.get(&fold_name(attr)))
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn is_cmd_denied(&self, id: Guid) -> bool {
        self.cmd_denied.contains(&id)
    }

    pub(crate) fn is_form_cmd_denied(&self, name: &str) -> bool {
        self.form_cmd_denied.contains(&fold_name(name))
    }

    pub(crate) fn is_nav_denied(&self, id: Guid) -> bool {
        self.nav_denied.contains(&id)
    }

    pub(crate) fn has_element_overrides(&self) -> bool {
        self.restricted
            || !self.list.is_empty()
            || !self.based_on_denied.is_empty()
            || !self.cmd_denied.is_empty()
            || !self.denied_cmd_buttons.is_empty()
            || !self.form_cmd_denied.is_empty()
            || !self.nav_denied.is_empty()
            || !self.object_denied.is_empty()
            || !self.unviewable_items.is_empty()
            || !self.user_hidden_items.is_empty()
            || !self.user_shown_items.is_empty()
            || !self.readonly_items.is_empty()
            || !self.cleared_aux_paths.is_empty()
            || !self.choice_off.is_empty()
            || !self.added_columns.is_empty()
    }

    pub(crate) fn field_imode_of(
        &self,
        structure_name: &str,
        name: Option<&str>,
        name_ru: Option<&str>,
    ) -> Option<FieldIMode> {
        if self.field_imode.is_empty() {
            return None;
        }
        if let Some(n) = name
            && let Some(&m) = self
                .field_imode
                .get(&(structure_name.to_string(), fold_name(n)))
        {
            return Some(m);
        }
        if let Some(n) = name_ru
            && let Some(&m) = self
                .field_imode
                .get(&(structure_name.to_string(), fold_name(n)))
        {
            return Some(m);
        }
        None
    }
}

fn asked_name(app: &Application, o: &MdObject, name: &str) -> Option<String> {
    match app.standard_name(o, name) {
        Some(asked) => asked,
        None => standard_attr_en(name).map(str::to_string),
    }
}

pub(crate) fn standard_attr_en(name: &str) -> Option<&'static str> {
    match fold_name(name).as_str() {
        "ref" | "ссылка" => Some("Ref"),
        "deletionmark" | "пометкаудаления" => Some("DeletionMark"),
        "code" | "код" => Some("Code"),
        "description" | "наименование" => Some("Description"),
        "parent" | "родитель" => Some("Parent"),
        "owner" | "владелец" => Some("Owner"),
        "isfolder" | "этогруппа" => Some("IsFolder"),
        "predefined" | "предопределенный" => Some("Predefined"),
        "predefineddataname" | "имяпредопределенныхданных" => {
            Some("PredefinedDataName")
        }
        "date" | "дата" => Some("Date"),
        "number" | "номер" => Some("Number"),
        "posted" | "проведен" => Some("Posted"),
        "active" | "активность" => Some("Active"),
        "period" | "период" => Some("Period"),
        "recorder" | "регистратор" => Some("Recorder"),
        "linenumber" | "номерстроки" => Some("LineNumber"),
        "recordtype" | "виддвижения" => Some("RecordType"),
        "order" | "порядок" => Some("Order"),
        "valuetype" | "типзначения" => Some("ValueType"),
        "type" | "тип" => Some("Type"),
        "started" | "стартован" => Some("Started"),
        "completed" | "завершен" => Some("Completed"),
        "headtask" | "ведущаязадача" => Some("HeadTask"),
        "executed" | "выполнена" => Some("Executed"),
        "businessprocess" | "бизнеспроцесс" => Some("BusinessProcess"),
        "routepoint" | "точкамаршрута" => Some("RoutePoint"),
        "thisnode" | "этотузел" => Some("ThisNode"),
        "sentno" | "номерпереданного" => Some("SentNo"),
        "receivedno" | "номерпринятого" => Some("ReceivedNo"),
        "offbalance" | "забалансовый" => Some("OffBalance"),
        "balanced" | "корреспонденция" => Some("Balanced"),
        "kind" | "вид" => Some("Kind"),
        "actionperiod" | "периоддействия" => Some("ActionPeriod"),
        "registrationperiod" | "периодрегистрации" => Some("RegistrationPeriod"),
        "baseperiod" | "базовыйпериод" => Some("BasePeriod"),
        "calculationtype" | "видрасчета" => Some("CalculationType"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
enum AttrSource {
    Object(usize),
    DynamicList(usize),
    Ref(usize),
    ConstantsSet,
}

pub(crate) fn closed_fields(
    app: &Application,
    ex: &mut bsl_vm::Execution,
    o: &MdObject,
) -> ClosedFields {
    ClosedFields::of(app.session_closed_fields(ex, o))
}

pub(crate) fn close_by_ids(
    app: &Application,
    ex: &mut bsl_vm::Execution,
    d: &super::descr::Descr,
    rights: &mut FormRights,
) {
    let named = |n| MdRight::from_name(n);
    let (Some(view), Some(edit), true) = (named("View"), named("Edit"), rights.restricted) else {
        return;
    };
    let mut owners = HashMap::new();
    for o in &app.model().config.objects {
        owners.insert(o.id, o);
        for c in &o.children {
            owners.insert(c.id, o);
            owners.extend(c.children.iter().map(|c| (c.id, o)));
        }
    }
    let mode = |ex: &mut bsl_vm::Execution, o: &MdObject, target: RightTarget<'_>| {
        let has = |ex: &mut bsl_vm::Execution, right: MdRight| {
            !right.is_applicable(o.kind)
                || (app.session_md_right(ex, RightTarget::Object(o.id), Right(right))
                    && app.session_md_right(ex, target, Right(right)))
        };
        if !has(ex, view) {
            Some(FieldIMode::None)
        } else if !has(ex, edit) {
            Some(FieldIMode::ReadOnly)
        } else {
            None
        }
    };
    let mut add = Vec::new();
    for s in &d.structures {
        let register = (s.fields.iter())
            .filter_map(|f| brace::Guid::parse(f.id.strip_prefix("0:")?))
            .find_map(|id| owners.get(&id).filter(|o| o.id != id))
            .filter(|o| {
                matches!(
                    o.kind,
                    MdKind::InformationRegister
                        | MdKind::AccumulationRegister
                        | MdKind::AccountingRegister
                        | MdKind::CalculationRegister
                )
            });
        for f in &s.fields {
            let Some(name) = f.name.as_deref().or(f.name_ru.as_deref()) else {
                continue;
            };
            if rights
                .field_imode_of(&s.name, Some(name), f.name_ru.as_deref())
                .is_some()
            {
                continue;
            }
            let id = f.id.strip_prefix("0:").and_then(brace::Guid::parse);
            let closed = match (id.and_then(|id| Some((id, owners.get(&id)?))), register) {
                (Some((id, o)), _) => mode(ex, o, RightTarget::Object(id)),
                (None, Some(o)) if !f.id.starts_with("0:") => {
                    asked_name(app, o, name).and_then(|name| {
                        let name = name.as_str();
                        mode(ex, o, RightTarget::StandardAttribute { owner: o.id, name })
                    })
                }
                _ => None,
            };
            if let Some(closed) = closed {
                add.push(((s.name.clone(), fold_name(name)), closed));
            }
        }
    }
    if !add.is_empty() {
        std::sync::Arc::make_mut(&mut rights.field_imode).extend(add);
    }
}

fn column_modes(
    cfg: &Configuration,
    roles: &[Guid],
    columns: roxmltree::Node,
    of: &str,
    modes: &mut HashMap<(String, String), FieldIMode>,
) {
    let named = |n: &roxmltree::Node, tag: &str| n.is_element() && n.tag_name().name() == tag;
    for c in columns.children().filter(|n| named(n, "Column")) {
        let Some(name) = c.attribute("name") else {
            continue;
        };
        let given = |tag: &str| {
            c.children()
                .find(|n| named(n, tag))
                .is_none_or(|n| UseForRoles::parse(n).is_use(cfg, roles))
        };
        let mode = if !given("View") {
            FieldIMode::None
        } else if !given("Edit") {
            FieldIMode::ReadOnly
        } else {
            continue;
        };
        modes.insert((format!("root.{of}.item"), fold_name(name)), mode);
    }
}

fn column_mode(modes: &HashMap<(String, String), FieldIMode>, path: &str) -> Option<FieldIMode> {
    let (table, column) = path.rsplit_once('.')?;
    modes
        .get(&(format!("root.{table}.item"), fold_name(column)))
        .copied()
}

pub(crate) fn compute(app: &Application, ex: &mut bsl_vm::Execution, form_id: &str) -> FormRights {
    let cfg = &app.model().config;
    let common = super::query::common_of_role(cfg, form_id);
    let form_id = common.as_deref().unwrap_or(form_id);
    let restricted = app.session_has_role_restrictions(ex);
    let form_roles = app.form_roles(ex);
    let cmi_roles = app.cmi_roles(ex);

    let mut out = FormRights {
        list: super::elements::list_rights(cfg, ex, form_id),
        restricted,
        ..FormRights::default()
    };
    let mut field_imode = HashMap::new();

    let view_r = MdRight::from_name("View");
    let insert_r = MdRight::from_name("InteractiveInsert");
    let edit_r = MdRight::from_name("Edit");

    if restricted {
        for o in &cfg.objects {
            if let Some(ir) = insert_r
                && matches!(
                    o.kind,
                    MdKind::Document
                        | MdKind::Catalog
                        | MdKind::ChartOfCharacteristicTypes
                        | MdKind::ExchangePlan
                        | MdKind::ChartOfAccounts
                        | MdKind::BusinessProcess
                        | MdKind::Task
                        | MdKind::ChartOfCalculationTypes
                )
                && !app.session_md_right(ex, RightTarget::Object(o.id), Right(ir))
            {
                out.based_on_denied.insert(o.id);
            }
            if let Some(vr) = view_r {
                if o.kind == MdKind::CommonCommand
                    && !app.cmi_has_right(
                        cmi_roles.as_deref(),
                        RightTarget::Object(o.id),
                        Right(vr),
                    )
                {
                    out.cmd_denied.insert(o.id);
                }
                if matches!(
                    o.kind,
                    MdKind::FilterCriterion | MdKind::Catalog | MdKind::InformationRegister
                ) && !app.session_md_right(ex, RightTarget::Object(o.id), Right(vr))
                {
                    out.nav_denied.insert(o.id);
                }
                for c in &o.children {
                    if c.tag == ChildTag::Command
                        && !app.cmi_has_right(
                            cmi_roles.as_deref(),
                            RightTarget::Object(c.id),
                            Right(vr),
                        )
                    {
                        out.cmd_denied.insert(c.id);
                    }
                }
            }
        }
    }

    let generated = super::generated::of_urn(cfg, form_id).or_else(|| {
        super::elements::locate(cfg, form_id)
            .ok()
            .and_then(|(id, _, _)| super::generated::of_pseudo(cfg, id))
    });
    if let Some(g) = generated {
        use super::generated::GenKind;
        if matches!(g.kind, GenKind::Object | GenKind::Folder | GenKind::Record) {
            let o = g.object;
            out.object_denied =
                object_denied(o.kind, g.kind == GenKind::Record, &mut |right: &str| {
                    MdRight::from_name(right).is_none_or(|r| {
                        app.session_md_right(ex, RightTarget::Object(o.id), Right(r))
                    })
                });
        } else if matches!(g.kind, GenKind::List | GenKind::Choice)
            && g.object.kind == MdKind::DocumentJournal
        {
            push_journal_list_access(cfg, app, ex, g.object, &mut out.list);
        }
    }

    let Ok((id, _, _)) = super::elements::locate(cfg, form_id) else {
        return out;
    };
    let text_arc = super::descr::form_xml_arc(cfg, id);
    let Some(text) = text_arc.as_deref() else {
        return out;
    };
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    let root = doc.root_element();

    if let Some(cmds) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Commands")
    {
        for cmd in cmds
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "Command")
        {
            let Some(name) = cmd.attribute("name") else {
                continue;
            };
            if let Some(u) = cmd
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "Use")
                && !UseForRoles::parse(u).is_use(cfg, &form_roles)
            {
                out.form_cmd_denied.insert(fold_name(name));
            }
        }
    }

    let mut attrs: HashMap<String, (String, bool, bool, Option<AttrSource>)> = HashMap::new();
    let mut ref_columns = HashMap::new();
    if let Some(attr_list) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Attributes")
    {
        for a in attr_list
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "Attribute")
        {
            let Some(name) = a.attribute("name") else {
                continue;
            };
            let view = a
                .children()
                .find(|n| n.is_element() && n.tag_name().name() == "View")
                .is_none_or(|n| UseForRoles::parse(n).is_use(cfg, &form_roles));
            let edit = view
                && a.children()
                    .find(|n| n.is_element() && n.tag_name().name() == "Edit")
                    .is_none_or(|n| UseForRoles::parse(n).is_use(cfg, &form_roles));
            let source = attr_source(cfg, a);
            if let Some(AttrSource::DynamicList(i)) = source
                && cfg.objects[i].kind == MdKind::DocumentJournal
            {
                push_journal_list_access(cfg, app, ex, &cfg.objects[i], &mut out.list);
            }
            if let Some(AttrSource::Object(i)) = source
                && a.children().any(|n| {
                    n.is_element()
                        && n.tag_name().name() == "MainAttribute"
                        && n.text() == Some("true")
                })
            {
                let o = &cfg.objects[i];
                let ty = attr_type(a).unwrap_or_default();
                let record = ty.contains("RecordManager");
                if !ty.contains("RecordSet") {
                    out.object_denied = object_denied(o.kind, record, &mut |right: &str| {
                        MdRight::from_name(right).is_none_or(|r| {
                            app.session_md_right(ex, RightTarget::Object(o.id), Right(r))
                        })
                    });
                }
            }
            if !view {
                field_imode.insert(("root".to_string(), fold_name(name)), FieldIMode::None);
            } else if !edit {
                field_imode.insert(("root".to_string(), fold_name(name)), FieldIMode::ReadOnly);
            }
            for columns in a.descendants().filter(|n| n.is_element()) {
                let of = match columns.tag_name().name() {
                    "Columns" => name,
                    "AdditionalColumns" => columns.attribute("table").unwrap_or(name),
                    _ => continue,
                };
                column_modes(cfg, &form_roles, columns, of, &mut field_imode);
                for c in columns.children().filter(|n| n.is_element()) {
                    if let (Some(column), Some(source @ AttrSource::Ref(_))) =
                        (c.attribute("name"), attr_source(cfg, c))
                    {
                        let key = column_key(&format!("{of}.{column}"));
                        ref_columns.insert(key, (column.to_string(), true, true, Some(source)));
                    }
                }
            }
            attrs.insert(fold_name(name), (name.to_string(), view, edit, source));
        }
    }

    let md_view = |ex: &mut bsl_vm::Execution, kind: MdKind, target: RightTarget<'_>| -> bool {
        let Some(vr) = view_r else {
            return true;
        };
        if !vr.is_applicable(kind) {
            return true;
        }
        app.session_md_right(ex, target, Right(vr))
    };
    let md_edit = |ex: &mut bsl_vm::Execution, kind: MdKind, target: RightTarget<'_>| -> bool {
        let Some(er) = edit_r else {
            return true;
        };
        if !er.is_applicable(kind) {
            return true;
        }
        app.session_md_right(ex, target, Right(er))
    };

    if restricted {
        for (attr_name, attr_view, attr_edit, source) in attrs.values() {
            if !matches!(source, Some(AttrSource::ConstantsSet)) {
                continue;
            }
            let struct_name = format!("root.{attr_name}");
            for c in cfg.objects.iter().filter(|o| o.kind == MdKind::Constant) {
                let cv = *attr_view && md_view(ex, c.kind, RightTarget::Object(c.id));
                let ce = cv && *attr_edit && md_edit(ex, c.kind, RightTarget::Object(c.id));
                if !cv {
                    field_imode.insert((struct_name.clone(), fold_name(&c.name)), FieldIMode::None);
                } else if !ce {
                    field_imode.insert(
                        (struct_name.clone(), fold_name(&c.name)),
                        FieldIMode::ReadOnly,
                    );
                }
            }
        }
        for (attr_name, _, _, source) in attrs.values() {
            let Some(AttrSource::DynamicList(i)) = source else {
                continue;
            };
            let closed = closed_fields(app, ex, &cfg.objects[*i]);
            if !closed.is_empty() {
                out.closed_in_lists.insert(fold_name(attr_name), closed);
            }
        }
        for (attr_name, attr_view, attr_edit, source) in attrs.values() {
            let Some(AttrSource::Object(obj_idx)) = *source else {
                continue;
            };
            let obj = &cfg.objects[obj_idx];
            let obj_view = *attr_view && md_view(ex, obj.kind, RightTarget::Object(obj.id));
            let obj_edit =
                obj_view && *attr_edit && md_edit(ex, obj.kind, RightTarget::Object(obj.id));
            let struct_name = format!("root.{attr_name}");

            for child in &obj.children {
                if !matches!(
                    child.tag,
                    ChildTag::Attribute
                        | ChildTag::Dimension
                        | ChildTag::Resource
                        | ChildTag::TabularSection
                        | ChildTag::AddressingAttribute
                        | ChildTag::AccountingFlag
                        | ChildTag::ExtDimensionAccountingFlag
                ) {
                    continue;
                }
                let cv = obj_view
                    && view_r.is_none_or(|vr| {
                        app.session_md_right(ex, RightTarget::Object(child.id), Right(vr))
                    });
                let ce = cv
                    && obj_edit
                    && edit_r.is_none_or(|er| {
                        app.session_md_right(ex, RightTarget::Object(child.id), Right(er))
                    });
                if !cv {
                    field_imode.insert(
                        (struct_name.clone(), fold_name(&child.name)),
                        FieldIMode::None,
                    );
                } else if !ce {
                    field_imode.insert(
                        (struct_name.clone(), fold_name(&child.name)),
                        FieldIMode::ReadOnly,
                    );
                }
                if child.tag == ChildTag::TabularSection {
                    let ts_struct = format!("{struct_name}.{}.item", child.name);
                    for tc in &child.children {
                        if tc.tag != ChildTag::Attribute {
                            continue;
                        }
                        let tv = cv
                            && view_r.is_none_or(|vr| {
                                app.session_md_right(ex, RightTarget::Object(tc.id), Right(vr))
                            });
                        let te = tv
                            && ce
                            && edit_r.is_none_or(|er| {
                                app.session_md_right(ex, RightTarget::Object(tc.id), Right(er))
                            });
                        if !tv {
                            field_imode
                                .insert((ts_struct.clone(), fold_name(&tc.name)), FieldIMode::None);
                        } else if !te {
                            field_imode.insert(
                                (ts_struct.clone(), fold_name(&tc.name)),
                                FieldIMode::ReadOnly,
                            );
                        }
                    }
                }
            }

            let known = OBJECT_STANDARD_ATTRS.iter().map(|name| name.to_string());
            for std_name in known.chain(app.standard_names(obj)) {
                let std_name = std_name.as_str();
                let sv = obj_view
                    && view_r.is_none_or(|vr| {
                        app.session_md_right(
                            ex,
                            RightTarget::StandardAttribute {
                                owner: obj.id,
                                name: std_name,
                            },
                            Right(vr),
                        )
                    });
                let se = sv
                    && obj_edit
                    && edit_r.is_none_or(|er| {
                        app.session_md_right(
                            ex,
                            RightTarget::StandardAttribute {
                                owner: obj.id,
                                name: std_name,
                            },
                            Right(er),
                        )
                    });
                if !sv {
                    field_imode
                        .insert((struct_name.clone(), fold_name(std_name)), FieldIMode::None);
                } else if !se {
                    field_imode.insert(
                        (struct_name.clone(), fold_name(std_name)),
                        FieldIMode::ReadOnly,
                    );
                }
            }

            let of_sections = app.fields_of_sections(obj).unwrap_or_else(|| {
                eprintln!(
                    "yellowcode: the standard tabular sections of {} are not known, they are taken as closed",
                    obj.name
                );
                for section in [
                    "ExtDimensionTypes",
                    "BaseCalculationTypes",
                    "LeadingCalculationTypes",
                    "DisplacingCalculationTypes",
                ] {
                    field_imode.insert(
                        (struct_name.clone(), fold_name(section)),
                        FieldIMode::None,
                    );
                }
                Vec::new()
            });
            for (section, name, asked) in of_sections {
                let whole = RightTarget::StandardAttribute {
                    owner: obj.id,
                    name: &section,
                };
                let field = match &asked {
                    Ok(id) => RightTarget::Object(*id),
                    Err(name) => RightTarget::StandardAttribute {
                        owner: obj.id,
                        name,
                    },
                };
                let has = |ex: &mut bsl_vm::Execution, right: Option<MdRight>| {
                    right.is_none_or(|r| {
                        app.session_md_right(ex, whole, Right(r))
                            && app.session_md_right(ex, field, Right(r))
                    })
                };
                let mode = if !(obj_view && has(ex, view_r)) {
                    FieldIMode::None
                } else if !(obj_edit && has(ex, edit_r)) {
                    FieldIMode::ReadOnly
                } else {
                    continue;
                };
                let rows = format!("{struct_name}.{section}.item");
                field_imode.insert((rows, fold_name(&name)), mode);
            }
        }
    }

    user_visibility(cfg, root, &form_roles, true, &mut out);

    let columns = field_imode.clone();
    let tables = table_paths(root);
    let eval_path = |ex: &mut bsl_vm::Execution, path: &str| -> (bool, bool, bool) {
        let path = &super::elements::path_without_items(path);
        if let Some(column) = current_row_path(&tables, path) {
            let (view, _, _) = eval_data_path(app, cfg, ex, &attrs, &column, view_r, edit_r);
            let closed = column_mode(&columns, &column) == Some(FieldIMode::None);
            let through = through_column(&ref_columns, &column).is_none_or(|own| {
                eval_data_path(app, cfg, ex, &ref_columns, &own, view_r, edit_r).0
            });
            return (view && !closed && through, true, false);
        }
        let (mut view, edit, list) = eval_data_path(app, cfg, ex, &attrs, path, view_r, edit_r);
        if let Some(own) = through_column(&ref_columns, path) {
            view &= eval_data_path(app, cfg, ex, &ref_columns, &own, view_r, edit_r).0;
        }
        match column_mode(&columns, path) {
            Some(FieldIMode::None) => (false, false, list),
            Some(FieldIMode::ReadOnly) => (view, false, list),
            None => (view, edit, list),
        }
    };

    if let Some(items_node) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
    {
        walk_items(
            app,
            cfg,
            ex,
            cmi_roles.as_deref(),
            items_node,
            &eval_path,
            &mut out,
        );
    }
    if let Some(bar_node) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "AutoCommandBar")
        && let Some(bar_items) = bar_node
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
    {
        walk_bar_cmd_buttons(app, cfg, cmi_roles.as_deref(), bar_items, &mut out);
    }

    out.field_imode = std::sync::Arc::new(field_imode);
    out
}

fn md_kind_of_cmd(kind: &str) -> Option<MdKind> {
    Some(match kind {
        "Catalog" => MdKind::Catalog,
        "Document" => MdKind::Document,
        "DocumentJournal" => MdKind::DocumentJournal,
        "InformationRegister" => MdKind::InformationRegister,
        "AccumulationRegister" => MdKind::AccumulationRegister,
        "AccountingRegister" => MdKind::AccountingRegister,
        "CalculationRegister" => MdKind::CalculationRegister,
        "ChartOfAccounts" => MdKind::ChartOfAccounts,
        "ChartOfCharacteristicTypes" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfCalculationTypes" => MdKind::ChartOfCalculationTypes,
        "ExchangePlan" => MdKind::ExchangePlan,
        "BusinessProcess" => MdKind::BusinessProcess,
        "Task" => MdKind::Task,
        "DataProcessor" => MdKind::DataProcessor,
        "Report" => MdKind::Report,
        "FilterCriterion" => MdKind::FilterCriterion,
        "Constant" => MdKind::Constant,
        "CommonForm" => MdKind::CommonForm,
        _ => return None,
    })
}

fn has_form_ref(v: Option<&Value>) -> bool {
    match v {
        Some(Value::Ref(r)) => r.id.is_some_and(|u| u != Guid::NIL) || !r.name.is_empty(),
        Some(Value::Text(s)) => !s.trim().is_empty(),
        _ => false,
    }
}

fn cmi_command_allowed(
    cfg: &Configuration,
    app: &Application,
    cmi_roles: Option<&[Guid]>,
    cmd_name: &str,
) -> Option<bool> {
    let view_r = MdRight::from_name("View");
    let check_right = |target: RightTarget<'_>, kind: MdKind, right: Option<MdRight>| -> bool {
        let Some(r) = right else {
            return true;
        };
        if !r.is_applicable(kind) {
            return true;
        }
        app.cmi_has_right(cmi_roles, target, Right(r))
    };

    if let Some(common_cmd) = cmd_name.strip_prefix("CommonCommand.") {
        let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonCommand && o.name == common_cmd)
        else {
            return Some(false);
        };
        return Some(check_right(
            RightTarget::Object(o.id),
            MdKind::CommonCommand,
            view_r,
        ));
    }

    if let Some((object, cmd)) = cmd_name.split_once(".StandardCommand.") {
        let (kind_str, name) = object.split_once('.')?;
        if kind_str == "Form" {
            return None;
        }
        let kind = md_kind_of_cmd(kind_str)?;
        let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind && o.name == name)
        else {
            return Some(false);
        };
        if matches!(o.prop("UseStandardCommands"), Some(Value::Bool(false))) {
            return Some(false);
        }
        match (kind, cmd) {
            (MdKind::CommonForm, "Open") => {
                if matches!(o.prop("FormType"), Some(Value::Text(t)) if t == "Ordinary") {
                    return Some(false);
                }
                return Some(check_right(RightTarget::Object(o.id), kind, view_r));
            }
            (MdKind::DataProcessor, "Open") => {
                if !has_form_ref(o.prop("DefaultForm")) && !has_form_ref(o.prop("AuxiliaryForm")) {
                    return Some(false);
                }
                return Some(check_right(RightTarget::Object(o.id), kind, view_r));
            }
            (MdKind::Report, "Open") => {
                return Some(check_right(RightTarget::Object(o.id), kind, view_r));
            }
            (_, "OpenList" | "Open") => {
                return Some(check_right(RightTarget::Object(o.id), kind, view_r));
            }
            (MdKind::InformationRegister, "Create") => {
                let r = MdRight::from_name("Update");
                return Some(check_right(RightTarget::Object(o.id), kind, r));
            }
            (_, "Create" | "CreateFolder") => {
                let r = MdRight::from_name("InteractiveInsert");
                return Some(check_right(RightTarget::Object(o.id), kind, r));
            }
            _ => return None,
        }
    }

    if let Some((object, cmd)) = cmd_name.split_once(".Command.") {
        let (kind_str, name) = object.split_once('.')?;
        if kind_str == "Form" {
            return None;
        }
        let kind = md_kind_of_cmd(kind_str)?;
        let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == kind && o.name == name)
        else {
            return Some(false);
        };
        let Some(ch) = o
            .children
            .iter()
            .find(|c| c.tag == ChildTag::Command && c.name == cmd)
        else {
            return Some(false);
        };
        let allowed = view_r
            .is_none_or(|vr| app.cmi_has_right(cmi_roles, RightTarget::Object(ch.id), Right(vr)));
        return Some(allowed);
    }

    None
}

fn walk_bar_cmd_buttons(
    app: &Application,
    cfg: &Configuration,
    cmi_roles: Option<&[Guid]>,
    container: roxmltree::Node<'_, '_>,
    out: &mut FormRights,
) {
    for node in container.children().filter(|n| n.is_element()) {
        if node.tag_name().name() == "Button"
            && let Some(name) = node.attribute("name")
            && let Some(cmd) = node
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "CommandName")
                .and_then(|c| c.text())
                .map(str::trim)
                .filter(|t| !t.is_empty())
            && cmi_command_allowed(cfg, app, cmi_roles, cmd) == Some(false)
        {
            out.denied_cmd_buttons.insert(name.to_string());
            continue;
        }
        if let Some(ch) = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "ChildItems")
        {
            walk_bar_cmd_buttons(app, cfg, cmi_roles, ch, out);
        }
    }
}

fn table_paths(root: roxmltree::Node<'_, '_>) -> HashMap<String, String> {
    (root.descendants())
        .filter(|n| n.is_element() && n.tag_name().name() == "Table")
        .filter_map(|t| {
            let path = (t.children())
                .find(|c| c.is_element() && c.tag_name().name() == "DataPath")
                .and_then(|c| c.text())?;
            Some((fold_name(t.attribute("name")?), path.trim().to_string()))
        })
        .collect()
}

fn current_row_path(tables: &HashMap<String, String>, path: &str) -> Option<String> {
    let mut parts = path.splitn(4, '.');
    let (items, table, data, column) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    (matches!(items, "Items" | "Элементы") && matches!(data, "CurrentData" | "ТекущиеДанные"))
        .then_some(())?;
    Some(format!("{}.{column}", tables.get(&fold_name(table))?))
}

fn column_key(path: &str) -> String {
    fold_name(path).replace('.', "/")
}

fn through_column<T>(columns: &HashMap<String, T>, path: &str) -> Option<String> {
    path.match_indices('.').find_map(|(at, _)| {
        let key = column_key(path.get(..at)?);
        (columns.contains_key(&key)).then(|| format!("{key}{}", path.get(at..).unwrap_or_default()))
    })
}

fn eval_data_path(
    app: &Application,
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    attrs: &HashMap<String, (String, bool, bool, Option<AttrSource>)>,
    path: &str,
    view_r: Option<MdRight>,
    edit_r: Option<MdRight>,
) -> (bool, bool, bool) {
    let segs: Vec<&str> = path.split('.').filter(|s| !s.is_empty()).collect();
    let Some(&first) = segs.first() else {
        return (true, true, false);
    };
    let Some((_, attr_view, attr_edit, source)) = attrs.get(&fold_name(first)) else {
        return (true, true, false);
    };
    let can_view = *attr_view;
    let mut can_edit = *attr_edit;
    if !can_view {
        return (
            false,
            false,
            matches!(source, Some(AttrSource::DynamicList(_))),
        );
    }
    let is_dl = matches!(source, Some(AttrSource::DynamicList(_)));
    let Some(src) = *source else {
        return (can_view, can_edit, false);
    };
    if matches!(src, AttrSource::ConstantsSet) {
        let Some(c) = segs.get(1).and_then(|n| {
            let f = fold_name(n);
            cfg.objects
                .iter()
                .find(|o| o.kind == MdKind::Constant && fold_name(&o.name) == f)
        }) else {
            return (can_view, can_edit, false);
        };
        if let Some(vr) = view_r
            && vr.is_applicable(c.kind)
            && !app.session_md_right(ex, RightTarget::Object(c.id), Right(vr))
        {
            return (false, false, false);
        }
        if let Some(er) = edit_r
            && er.is_applicable(c.kind)
            && !app.session_md_right(ex, RightTarget::Object(c.id), Right(er))
        {
            can_edit = false;
        }
        return (can_view, can_edit, false);
    }
    let mut cur_obj: Option<&MdObject> = match src {
        AttrSource::Object(i) => {
            let o = &cfg.objects[i];
            if let Some(vr) = view_r
                && vr.is_applicable(o.kind)
                && !app.session_md_right(ex, RightTarget::Object(o.id), Right(vr))
            {
                return (false, false, false);
            }
            if let Some(er) = edit_r
                && er.is_applicable(o.kind)
                && !app.session_md_right(ex, RightTarget::Object(o.id), Right(er))
            {
                can_edit = false;
            }
            Some(o)
        }
        AttrSource::DynamicList(i) => {
            let o = &cfg.objects[i];
            if let Some(vr) = view_r
                && vr.is_applicable(o.kind)
                && !app.session_md_right(ex, RightTarget::Object(o.id), Right(vr))
            {
                return (false, false, true);
            }
            Some(o)
        }
        AttrSource::Ref(i) => {
            let o = &cfg.objects[i];
            if segs.len() > 1 {
                if let Some(vr) = view_r
                    && vr.is_applicable(o.kind)
                    && !app.session_md_right(ex, RightTarget::Object(o.id), Right(vr))
                {
                    return (false, false, false);
                }
                can_edit = false;
            }
            Some(o)
        }
        AttrSource::ConstantsSet => None,
    };

    let mut i = 1;
    while i < segs.len() {
        let Some(obj) = cur_obj else {
            break;
        };
        let seg = segs[i];
        let seg_f = fold_name(seg);
        if let Some(child) = obj.children.iter().find(|c| fold_name(&c.name) == seg_f) {
            if let Some(vr) = view_r
                && !app.session_md_right(ex, RightTarget::Object(child.id), Right(vr))
            {
                return (false, false, is_dl);
            }
            if !is_dl
                && let Some(er) = edit_r
                && !app.session_md_right(ex, RightTarget::Object(child.id), Right(er))
            {
                can_edit = false;
            }
            if child.tag == ChildTag::TabularSection {
                i += 1;
                if i < segs.len() {
                    let ts_seg_f = fold_name(segs[i]);
                    if let Some(tc) = child
                        .children
                        .iter()
                        .find(|c| fold_name(&c.name) == ts_seg_f)
                    {
                        if let Some(vr) = view_r
                            && !app.session_md_right(ex, RightTarget::Object(tc.id), Right(vr))
                        {
                            return (false, false, is_dl);
                        }
                        if !is_dl
                            && let Some(er) = edit_r
                            && !app.session_md_right(ex, RightTarget::Object(tc.id), Right(er))
                        {
                            can_edit = false;
                        }
                        cur_obj = single_ref_target(cfg, tc.type_desc());
                        if i + 1 < segs.len() {
                            can_edit = false;
                        }
                    } else {
                        cur_obj = None;
                    }
                } else {
                    cur_obj = None;
                }
            } else {
                cur_obj = single_ref_target(cfg, child.type_desc());
                if i + 1 < segs.len() {
                    can_edit = false;
                    if let Some(next_o) = cur_obj
                        && let Some(vr) = view_r
                        && vr.is_applicable(next_o.kind)
                        && !app.session_md_right(ex, RightTarget::Object(next_o.id), Right(vr))
                    {
                        return (false, false, is_dl);
                    }
                }
            }
        } else if let Some(std_en) = asked_name(app, obj, seg) {
            let std_en = std_en.as_str();
            if let Some(vr) = view_r
                && !app.session_md_right(
                    ex,
                    RightTarget::StandardAttribute {
                        owner: obj.id,
                        name: std_en,
                    },
                    Right(vr),
                )
            {
                return (false, false, is_dl);
            }
            if !is_dl
                && let Some(er) = edit_r
                && !app.session_md_right(
                    ex,
                    RightTarget::StandardAttribute {
                        owner: obj.id,
                        name: std_en,
                    },
                    Right(er),
                )
            {
                can_edit = false;
            }
            if let Some(field) =
                (segs.get(i + 1)).and_then(|name| app.field_of_section(obj, seg, name))
            {
                let target = match &field {
                    Ok(id) => RightTarget::Object(*id),
                    Err(name) => RightTarget::StandardAttribute {
                        owner: obj.id,
                        name,
                    },
                };
                if view_r.is_some_and(|vr| !app.session_md_right(ex, target, Right(vr))) {
                    return (false, false, is_dl);
                }
                if !is_dl && edit_r.is_some_and(|er| !app.session_md_right(ex, target, Right(er))) {
                    can_edit = false;
                }
                break;
            }
            cur_obj = match std_en {
                "Parent" | "Ref" => Some(obj),
                "Owner" => single_owner_target(cfg, obj),
                _ => None,
            };
            if i + 1 < segs.len() {
                can_edit = false;
                if let Some(next_o) = cur_obj
                    && let Some(vr) = view_r
                    && vr.is_applicable(next_o.kind)
                    && !app.session_md_right(ex, RightTarget::Object(next_o.id), Right(vr))
                {
                    return (false, false, is_dl);
                }
            }
        } else {
            cur_obj = None;
        }
        i += 1;
    }

    (can_view, can_edit, is_dl)
}

#[allow(clippy::too_many_arguments)]
fn walk_items<F>(
    app: &Application,
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    cmi_roles: Option<&[Guid]>,
    container: roxmltree::Node<'_, '_>,
    eval_path: &F,
    out: &mut FormRights,
) where
    F: Fn(&mut bsl_vm::Execution, &str) -> (bool, bool, bool),
{
    for node in container.children().filter(|n| n.is_element()) {
        let tag = node.tag_name().name();
        let name = node.attribute("name");
        if let Some(name) = name {
            if tag == "Button"
                && let Some(cmd) = node
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == "CommandName")
                    .and_then(|c| c.text())
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                && cmi_command_allowed(cfg, app, cmi_roles, cmd) == Some(false)
            {
                out.denied_cmd_buttons.insert(name.to_string());
                continue;
            }

            if let Some(dp) = node
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "DataPath")
                .and_then(|c| c.text())
                .map(str::trim)
                .filter(|t| !t.is_empty())
            {
                let (can_view, can_edit, is_dl) = eval_path(ex, dp);
                if !can_view {
                    out.unviewable_items.insert(name.to_string());
                    continue;
                }
                if !can_edit && !is_dl && is_editable_field_tag(tag) {
                    out.readonly_items.insert(name.to_string());
                }
            }

            for aux in ["FooterDataPath", "RowPictureDataPath"] {
                if let Some(dp) = node
                    .children()
                    .find(|c| c.is_element() && c.tag_name().name() == aux)
                    .and_then(|c| c.text())
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    && (!eval_path(ex, dp).0
                        || of_total(dp).is_some_and(|column| !eval_path(ex, &column).0))
                {
                    out.cleared_aux_paths
                        .insert((name.to_string(), aux.to_string()));
                }
            }
        }

        if let Some(ch) = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "ChildItems")
        {
            walk_items(app, cfg, ex, cmi_roles, ch, eval_path, out);
        }
    }
}

fn of_total(path: &str) -> Option<String> {
    let (head, last) = path.rsplit_once('.')?;
    let column = last.strip_prefix("Total").filter(|c| !c.is_empty())?;
    Some(format!("{head}.{column}"))
}

fn user_visibility(
    cfg: &Configuration,
    node: roxmltree::Node<'_, '_>,
    form_roles: &[Guid],
    part: bool,
    out: &mut FormRights,
) {
    for c in node.children().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "UserVisible" if !part => {
                let uv = UseForRoles::parse(c);
                if let Some(name) = node.attribute("name")
                    && !uv.roles.is_empty()
                {
                    if !uv.is_use(cfg, form_roles) {
                        out.user_hidden_items.insert(name.to_string());
                    } else if !uv.common {
                        out.user_shown_items.insert(name.to_string());
                    }
                }
            }
            "ChildItems" => {
                for item in c.children().filter(|c| c.is_element()) {
                    user_visibility(cfg, item, form_roles, false, out);
                }
            }
            "AutoCommandBar" | "ContextMenu" | "ExtendedTooltip" => {
                user_visibility(cfg, c, form_roles, true, out);
            }
            _ => {}
        }
    }
}

fn is_editable_field_tag(tag: &str) -> bool {
    matches!(
        tag,
        "InputField" | "CheckBoxField" | "RadioButtonField" | "PictureField" | "Table"
    )
}

fn attr_type<'a>(attr_node: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    let ty_node = attr_node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Type")?;
    ty_node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Type")
        .and_then(|n| n.text())
        .map(str::trim)
}

pub(crate) fn journal_list_denied(
    docs: &[&MdObject],
    compat: u32,
    has_right: &mut dyn FnMut(Option<&MdObject>, &str) -> bool,
) -> Vec<&'static str> {
    let mut denied = Vec::new();
    let any_history = compat >= 80313
        && docs
            .iter()
            .any(|doc| matches!(doc.prop("DataHistory"), Some(Value::Text(t)) if t == "Use"));
    for c in super::autoitems::LIST_COMMAND_RIGHTS {
        let allowed = if c.configuration {
            c.rights.iter().all(|r| has_right(None, r))
        } else if matches!(c.command, "CreateFolder" | "DeleteRecord" | "MoveItem") {
            true
        } else if docs.is_empty() {
            false
        } else if c.command == "ChangeHistory" && !any_history {
            true
        } else {
            docs.iter().any(|doc| {
                let caps_ok = match c.command {
                    "Post" | "UndoPosting" => {
                        !matches!(doc.prop("Posting"), Some(Value::Text(t)) if t == "Deny")
                    }
                    "ChangeHistory" => {
                        compat >= 80313
                            && matches!(doc.prop("DataHistory"), Some(Value::Text(t)) if t == "Use")
                    }
                    _ => true,
                };
                if !caps_ok {
                    return false;
                }
                let mut has = |right: &str, configuration: bool| -> bool {
                    if configuration {
                        has_right(None, right)
                    } else {
                        has_right(Some(doc), right)
                    }
                };
                super::autoitems::command_allowed(c, MdKind::Document, &mut has)
            })
        };
        if !allowed {
            denied.push(c.command);
        }
    }
    denied
}

fn journal_registered_docs<'c>(cfg: &'c Configuration, journal: &MdObject) -> Vec<&'c MdObject> {
    let Some(Value::RefList(refs)) = journal.prop("RegisteredDocuments") else {
        return Vec::new();
    };
    let mut docs = Vec::with_capacity(refs.len());
    for r in refs {
        let found =
            r.id.and_then(|id| {
                cfg.objects
                    .iter()
                    .find(|o| o.kind == MdKind::Document && o.id == id)
            })
            .or_else(|| {
                let name = r
                    .name
                    .strip_prefix("Document.")
                    .or_else(|| r.name.strip_prefix("Документ."))
                    .unwrap_or(&r.name);
                cfg.objects
                    .iter()
                    .find(|o| o.kind == MdKind::Document && o.name == name)
            });
        if let Some(doc) = found {
            docs.push(doc);
        }
    }
    docs
}

fn push_journal_list_access(
    cfg: &Configuration,
    app: &Application,
    ex: &mut bsl_vm::Execution,
    journal: &MdObject,
    out: &mut super::elements::ListRights,
) {
    if out
        .iter()
        .any(|e| e.kind == MdKind::DocumentJournal && e.name == journal.name)
    {
        return;
    }
    let v85 = matches!(
        cfg.props
            .iter()
            .find(|p| p.name == "InterfaceCompatibilityMode")
            .and_then(|p| match &p.value {
                Value::Text(s) => Some(s.as_str()),
                _ => None,
            }),
        Some("Version8_5" | "Version8_5EnableTaxi")
    );
    let docs = journal_registered_docs(cfg, journal);
    let compat = super::session::compat_code(cfg);
    let denied = journal_list_denied(&docs, compat, &mut |doc, right| {
        let target = match doc {
            Some(d) => RightTarget::Object(d.id),
            None => RightTarget::Configuration,
        };
        MdRight::from_name(right).is_none_or(|r| app.session_md_right(ex, target, Right(r)))
    });
    if v85 || !denied.is_empty() {
        out.push(super::elements::ListAccess {
            kind: MdKind::DocumentJournal,
            name: journal.name.clone(),
            denied,
        });
    }
}

fn object_denied(
    kind: MdKind,
    record: bool,
    has: &mut dyn FnMut(&str) -> bool,
) -> Vec<&'static str> {
    let applicable = |name: &str| MdRight::from_name(name).is_some_and(|r| r.is_applicable(kind));
    let mut allowed = |rights: &[&str]| -> bool {
        let rights: Vec<&str> = rights.iter().copied().filter(|r| applicable(r)).collect();
        rights.is_empty() || rights.iter().any(|r| has(r))
    };
    let mut out = Vec::new();
    if record {
        if !allowed(&["Update"]) {
            out.push("Copy");
        }
        return out;
    }
    if !allowed(&["InteractiveInsert"]) {
        out.push("Copy");
    }
    if !allowed(&["InteractiveSetDeletionMark", "InteractiveClearDeletionMark"]) {
        out.push("SetDeletionMark");
    }
    if !allowed(&["InteractiveDelete"]) {
        out.push("Delete");
    }
    out
}

fn attr_source(cfg: &Configuration, attr_node: roxmltree::Node<'_, '_>) -> Option<AttrSource> {
    let ty_node = attr_node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Type")?;
    let types: Vec<&str> = ty_node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "Type")
        .filter_map(|n| n.text().map(str::trim))
        .collect();
    if types.len() != 1 {
        return None;
    }
    let t = types[0];
    if t == "cfg:ConstantsSet" {
        return Some(AttrSource::ConstantsSet);
    }
    if t == "cfg:DynamicList" {
        let main_table = attr_node
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "Settings")
            .and_then(|s| {
                s.children()
                    .find(|n| n.is_element() && n.tag_name().name() == "MainTable")
            })
            .and_then(|m| m.text().map(str::trim))?;
        let idx = find_table_object(cfg, main_table)?;
        return Some(AttrSource::DynamicList(idx));
    }
    let rest = t.strip_prefix("cfg:")?;
    let (prefix, name) = rest.split_once('.')?;
    let (is_ref, kind) = match prefix {
        "CatalogObject" => (false, MdKind::Catalog),
        "DocumentObject" => (false, MdKind::Document),
        "InformationRegisterRecordManager" | "InformationRegisterRecordSet" => {
            (false, MdKind::InformationRegister)
        }
        "ChartOfCharacteristicTypesObject" => (false, MdKind::ChartOfCharacteristicTypes),
        "ExchangePlanObject" => (false, MdKind::ExchangePlan),
        "ChartOfAccountsObject" => (false, MdKind::ChartOfAccounts),
        "BusinessProcessObject" => (false, MdKind::BusinessProcess),
        "TaskObject" => (false, MdKind::Task),
        "ChartOfCalculationTypesObject" => (false, MdKind::ChartOfCalculationTypes),
        "CatalogRef" => (true, MdKind::Catalog),
        "DocumentRef" => (true, MdKind::Document),
        "ChartOfCharacteristicTypesRef" => (true, MdKind::ChartOfCharacteristicTypes),
        "ExchangePlanRef" => (true, MdKind::ExchangePlan),
        "ChartOfAccountsRef" => (true, MdKind::ChartOfAccounts),
        "BusinessProcessRef" => (true, MdKind::BusinessProcess),
        "TaskRef" => (true, MdKind::Task),
        "ChartOfCalculationTypesRef" => (true, MdKind::ChartOfCalculationTypes),
        _ => return None,
    };
    let idx = cfg
        .objects
        .iter()
        .position(|o| o.kind == kind && o.name == name)?;
    Some(if is_ref {
        AttrSource::Ref(idx)
    } else {
        AttrSource::Object(idx)
    })
}

fn find_table_object(cfg: &Configuration, table: &str) -> Option<usize> {
    let mut parts = table.split('.');
    let kind = match parts.next()? {
        "Catalog" | "Справочник" => MdKind::Catalog,
        "Document" | "Документ" => MdKind::Document,
        "DocumentJournal" | "ЖурналДокументов" => MdKind::DocumentJournal,
        "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
        "AccumulationRegister" | "РегистрНакопления" => {
            MdKind::AccumulationRegister
        }
        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => {
            MdKind::ChartOfCharacteristicTypes
        }
        "ExchangePlan" | "ПланОбмена" => MdKind::ExchangePlan,
        "ChartOfAccounts" | "ПланСчетов" => MdKind::ChartOfAccounts,
        "AccountingRegister" | "РегистрБухгалтерии" => MdKind::AccountingRegister,
        "BusinessProcess" | "БизнесПроцесс" => MdKind::BusinessProcess,
        "Task" | "Задача" => MdKind::Task,
        "ChartOfCalculationTypes" | "ПланВидовРасчета" => {
            MdKind::ChartOfCalculationTypes
        }
        "CalculationRegister" | "РегистрРасчета" => MdKind::CalculationRegister,
        "FilterCriterion" | "КритерийОтбора" => MdKind::FilterCriterion,
        _ => return None,
    };
    let name = parts.next()?;
    cfg.objects
        .iter()
        .position(|o| o.kind == kind && o.name == name)
}

fn single_ref_target<'c>(
    cfg: &'c Configuration,
    ty: Option<&md_model::TypeDescription>,
) -> Option<&'c MdObject> {
    let t = ty?;
    if t.types.len() != 1 {
        return None;
    }
    let local = &t.types[0].name.local;
    let (prefix, name) = local.split_once('.')?;
    let kind = match prefix {
        "CatalogRef" => MdKind::Catalog,
        "DocumentRef" => MdKind::Document,
        "ChartOfCharacteristicTypesRef" => MdKind::ChartOfCharacteristicTypes,
        "ExchangePlanRef" => MdKind::ExchangePlan,
        "ChartOfAccountsRef" => MdKind::ChartOfAccounts,
        "BusinessProcessRef" => MdKind::BusinessProcess,
        "TaskRef" => MdKind::Task,
        "ChartOfCalculationTypesRef" => MdKind::ChartOfCalculationTypes,
        _ => return None,
    };
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn single_owner_target<'c>(cfg: &'c Configuration, obj: &MdObject) -> Option<&'c MdObject> {
    let Value::RefList(owners) = obj.prop("Owners")? else {
        return None;
    };
    if owners.len() != 1 {
        return None;
    }
    let (kind_s, name) = owners[0].name.split_once('.')?;
    let kind = MdKind::from_name(kind_s)?;
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}
