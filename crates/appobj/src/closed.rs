use std::collections::BTreeSet;

use bsl_prim::fold_name;
use bsl_vm::Execution;
use md_model::parts::Right as MdRight;
use md_model::{ChildTag, MdKind, MdObject, Value};
use query_ir::schema::names::std_name;
use query_ir::schema::{StdRole, VtKind};
use query_ir::{FieldSet, SourceTable, TablePart};

use crate::{Application, Right, RightTarget, SessionUser};

pub const OBJECT_STANDARD_ATTRS: &[&str] = &[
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

pub fn is_table(kind: MdKind) -> bool {
    matches!(
        kind,
        MdKind::Constant
            | MdKind::Catalog
            | MdKind::Document
            | MdKind::DocumentJournal
            | MdKind::Enum
            | MdKind::ChartOfCharacteristicTypes
            | MdKind::ChartOfAccounts
            | MdKind::ChartOfCalculationTypes
            | MdKind::InformationRegister
            | MdKind::AccumulationRegister
            | MdKind::AccountingRegister
            | MdKind::CalculationRegister
            | MdKind::BusinessProcess
            | MdKind::Task
            | MdKind::ExchangePlan
            | MdKind::FilterCriterion
            | MdKind::Sequence
            | MdKind::ExternalDataSource
    )
}

pub fn common_applies(ca: &MdObject, full: &str) -> bool {
    let auto = !matches!(ca.prop("AutoUse"), Some(Value::Text(t)) if t != "Use");
    let Some(Value::Xml(content)) = ca.prop("Content") else {
        return auto;
    };
    for item in content.children.iter().filter(|c| c.name == "xr:Item") {
        let part = |name: &str| {
            item.children
                .iter()
                .find(|c| c.name == name)
                .and_then(|c| c.text.as_deref())
        };
        if part("xr:Metadata") != Some(full) {
            continue;
        }
        return match part("xr:Use") {
            Some("Use") => true,
            Some("DontUse") => false,
            _ => auto,
        };
    }
    auto
}

pub(crate) fn role_name(kind: MdKind, name: &str) -> Option<&str> {
    let sided = kind == MdKind::AccountingRegister
        && (name.starts_with("Balanced")
            || ((name.starts_with("Account") || name.starts_with("ExtDimension"))
                && (name.contains("Dr") || name.contains("Cr"))));
    (!sided).then_some(name)
}

pub(crate) fn standard_closed(
    o: &MdObject,
    section: Option<&str>,
    name: &str,
    has: &dyn Fn(RightTarget<'_>) -> bool,
) -> bool {
    let asked = |name: &str| !has(RightTarget::StandardAttribute { owner: o.id, name });
    match section {
        Some(section) => asked(section) || asked(&format!("{section}.{name}")),
        None => role_name(o.kind, name).is_some_and(asked),
    }
}

impl Application {
    pub fn session_closed_fields(&self, ex: &mut Execution, o: &MdObject) -> BTreeSet<String> {
        if ex.effective_flags().privileged {
            return BTreeSet::new();
        }
        let Some(ctx) = crate::session::call_ctx(ex) else {
            return BTreeSet::new();
        };
        self.closed_fields(ctx.sess.user(), o)
    }

    pub fn closed_fields(&self, user: &SessionUser, o: &MdObject) -> BTreeSet<String> {
        let mut closed = BTreeSet::new();
        if !is_table(o.kind) {
            return closed;
        }
        let Some(view) = MdRight::from_name("View").filter(|r| r.is_applicable(o.kind)) else {
            return closed;
        };
        let has = |target: RightTarget<'_>| self.has_right(user, target, Right(view));
        let sees = has(RightTarget::Object(o.id));
        for c in &o.children {
            let data = matches!(
                c.tag,
                ChildTag::Attribute
                    | ChildTag::Dimension
                    | ChildTag::Resource
                    | ChildTag::TabularSection
                    | ChildTag::AddressingAttribute
                    | ChildTag::AccountingFlag
                    | ChildTag::ExtDimensionAccountingFlag
                    | ChildTag::Column
            );
            if data && !(sees && has(RightTarget::Object(c.id))) {
                closed.insert(fold_name(&c.name));
            }
        }
        for &name in OBJECT_STANDARD_ATTRS {
            if !(sees && has(RightTarget::StandardAttribute { owner: o.id, name })) {
                closed.insert(fold_name(name));
            }
        }
        for (ru, name) in self.standard_names_ru(o) {
            if !(sees && has(RightTarget::StandardAttribute { owner: o.id, name })) {
                closed.insert(fold_name(name));
                closed.insert(fold_name(ru));
            }
        }
        let objects = &self.model().config.objects;
        let mut unseen = (objects.iter())
            .filter(|c| c.kind == MdKind::CommonAttribute)
            .filter(|c| !(sees && has(RightTarget::Object(c.id))))
            .peekable();
        if unseen.peek().is_some() {
            let named = |o: &MdObject| format!("{}.{}", o.kind.as_str(), o.name);
            let journal = o.kind == MdKind::DocumentJournal;
            let of: Vec<String> = if journal {
                let documents = objects.iter().filter(|d| d.kind == MdKind::Document);
                documents.map(named).collect()
            } else {
                vec![named(o)]
            };
            for c in unseen {
                let text = |name: &str| match c.prop(name) {
                    Some(Value::Text(t)) => t.as_str(),
                    _ => "",
                };
                let separates = text("DataSeparation") == "Separate";
                if separates && text("SeparatedDataUse") != "IndependentlyAndSimultaneously" {
                    continue;
                }
                if (separates || !journal) && of.iter().any(|name| common_applies(c, name)) {
                    closed.insert(fold_name(&c.name));
                }
            }
        }
        closed
    }

    pub(crate) fn reads_closed(
        &self,
        user: &SessionUser,
        o: &MdObject,
        table: &SourceTable,
        fields: &FieldSet,
    ) -> bool {
        let Some(view) = MdRight::from_name("View").filter(|r| r.is_applicable(o.kind)) else {
            return false;
        };
        let has = |target: RightTarget<'_>| self.has_right(user, target, Right(view));
        let of_section = match &table.part {
            TablePart::Standard(role) => Some(std_name(*role, o.kind).1),
            _ => None,
        };
        let section = matches!(table.part, TablePart::Tabular(_)) || of_section.is_some();
        let mut standard = (fields.standard.iter())
            .filter(|r| !matches!(r, StdRole::DataVersion | StdRole::Presentation))
            .filter(|r| !(section && matches!(r, StdRole::LineNumber | StdRole::Ref)))
            .peekable();
        let closes = |name: &str| standard_closed(o, of_section.as_deref(), name, &has);
        let text = |name: &str| match o.prop(name) {
            Some(Value::Text(t)) => t.as_str(),
            _ => "",
        };
        let register = o.kind == MdKind::InformationRegister;
        let own = |name: &str| match name {
            "Period" if register => text("InformationRegisterPeriodicity") != "Nonperiodical",
            "Recorder" if register => text("WriteMode") == "RecorderSubordinate",
            _ => true,
        };
        let moment = |names: [&str; 2]| {
            !has(RightTarget::Object(o.id)) || names.into_iter().any(|n| own(n) && closes(n))
        };
        let untold = match (&table.part, o.kind) {
            (TablePart::Virtual(VtKind::Base), _) => {
                moment(["Period", "Recorder"]) || self.closes_a_calculation_resource(&has)
            }
            (TablePart::Virtual(_), _) => moment(["Period", "Recorder"]),
            (
                TablePart::Main,
                MdKind::InformationRegister
                | MdKind::AccumulationRegister
                | MdKind::AccountingRegister
                | MdKind::CalculationRegister
                | MdKind::Sequence,
            ) => moment(["Period", "Recorder"]),
            (_, MdKind::DocumentJournal) => moment(["Date", "Ref"]),
            _ => false,
        };
        if untold {
            return true;
        }
        if fields.fields.is_empty() && standard.peek().is_none() {
            return false;
        }
        !has(RightTarget::Object(o.id))
            || of_section
                .as_deref()
                .is_some_and(|name| !has(RightTarget::StandardAttribute { owner: o.id, name }))
            || (fields.fields.iter()).any(|id| !has(RightTarget::Object(*id)))
            || standard.any(|role| match role {
                StdRole::PointInTime => closes("Date") || closes("Period"),
                role => closes(&std_name(*role, o.kind).1),
            })
    }

    fn closes_a_calculation_resource(&self, has: &dyn Fn(RightTarget<'_>) -> bool) -> bool {
        (self.model().config.objects.iter())
            .filter(|o| o.kind == MdKind::CalculationRegister)
            .flat_map(|o| &o.children)
            .any(|c| c.tag == ChildTag::Resource && !has(RightTarget::Object(c.id)))
    }
}
