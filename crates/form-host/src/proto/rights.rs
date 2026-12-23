use std::collections::{BTreeSet, HashMap, HashSet};

use appobj::{Application, Right, RightTarget};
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
    pub field_imode: HashMap<(String, String), FieldIMode>,
}

impl FormRights {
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

const OBJECT_STANDARD_ATTRS: &[&str] = &[
    "Ref",
    "DeletionMark",
    "Code",
    "Description",
    "Parent",
    "Owner",
    "IsFolder",
    "Predefined",
    "PredefinedDataName",
    "Date",
    "Number",
    "Posted",
    "Active",
    "Period",
    "Recorder",
    "LineNumber",
    "Order",
    "ValueType",
    "Started",
    "Completed",
    "HeadTask",
    "Executed",
    "BusinessProcess",
    "RoutePoint",
    "ThisNode",
    "SentNo",
    "ReceivedNo",
    "OffBalance",
    "Kind",
];

#[derive(Clone, Copy, Debug)]
enum AttrSource {
    Object(usize),
    DynamicList(usize),
    Ref(usize),
    ConstantsSet,
}

pub(crate) fn compute(app: &Application, ex: &mut bsl_vm::Execution, form_id: &str) -> FormRights {
    let cfg = &app.model().config;
    let restricted = app.session_has_role_restrictions(ex);
    let form_roles = app.form_roles(ex);
    let cmi_roles = app.cmi_roles(ex);

    let mut out = FormRights {
        list: super::elements::list_rights(cfg, ex, form_id),
        restricted,
        ..FormRights::default()
    };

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
    let Ok(doc) = roxmltree::Document::parse(text) else {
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
                out.field_imode
                    .insert(("root".to_string(), fold_name(name)), FieldIMode::None);
            } else if !edit {
                out.field_imode
                    .insert(("root".to_string(), fold_name(name)), FieldIMode::ReadOnly);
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
                    out.field_imode
                        .insert((struct_name.clone(), fold_name(&c.name)), FieldIMode::None);
                } else if !ce {
                    out.field_imode.insert(
                        (struct_name.clone(), fold_name(&c.name)),
                        FieldIMode::ReadOnly,
                    );
                }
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
                    out.field_imode.insert(
                        (struct_name.clone(), fold_name(&child.name)),
                        FieldIMode::None,
                    );
                } else if !ce {
                    out.field_imode.insert(
                        (struct_name.clone(), fold_name(&child.name)),
                        FieldIMode::ReadOnly,
                    );
                }
                if child.tag == ChildTag::TabularSection {
                    let ts_struct = format!("{struct_name}.{}", child.name);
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
                            out.field_imode
                                .insert((ts_struct.clone(), fold_name(&tc.name)), FieldIMode::None);
                        } else if !te {
                            out.field_imode.insert(
                                (ts_struct.clone(), fold_name(&tc.name)),
                                FieldIMode::ReadOnly,
                            );
                        }
                    }
                }
            }

            for &std_name in OBJECT_STANDARD_ATTRS {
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
                    out.field_imode
                        .insert((struct_name.clone(), fold_name(std_name)), FieldIMode::None);
                } else if !se {
                    out.field_imode.insert(
                        (struct_name.clone(), fold_name(std_name)),
                        FieldIMode::ReadOnly,
                    );
                }
            }
        }
    }

    let eval_path = |ex: &mut bsl_vm::Execution, path: &str| -> (bool, bool, bool) {
        eval_data_path(app, cfg, ex, &attrs, path, view_r, edit_r)
    };

    if let Some(items_node) = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "ChildItems")
    {
        walk_items(
            app,
            cfg,
            ex,
            &form_roles,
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
        } else if let Some(std_en) = standard_attr_en(seg) {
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
    form_roles: &[Guid],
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
                    && !eval_path(ex, dp).0
                {
                    out.cleared_aux_paths
                        .insert((name.to_string(), aux.to_string()));
                }
            }

            if let Some(uv_node) = node
                .children()
                .find(|c| c.is_element() && c.tag_name().name() == "UserVisible")
            {
                let uv = UseForRoles::parse(uv_node);
                if !uv.roles.is_empty() {
                    let eff = uv.is_use(cfg, form_roles);
                    if !eff {
                        out.user_hidden_items.insert(name.to_string());
                    } else if !uv.common {
                        out.user_shown_items.insert(name.to_string());
                    }
                }
            }
        }

        if let Some(ch) = node
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "ChildItems")
        {
            walk_items(app, cfg, ex, form_roles, cmi_roles, ch, eval_path, out);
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
