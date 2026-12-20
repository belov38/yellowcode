use md_model::{Configuration, MdKind, MdObject, Value};
use sha2::{Digest, Sha256};

use super::xml::escape;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GenKind {
    Object,
    Record,
    List,
    Choice,
    Folder,
    Report,
    FolderChoice,
    ReportSettings,
    ReportVariant,
    Constants,
    ConstantMain,
}

const KINDS: [GenKind; 11] = [
    GenKind::Object,
    GenKind::Record,
    GenKind::List,
    GenKind::Choice,
    GenKind::Folder,
    GenKind::Report,
    GenKind::FolderChoice,
    GenKind::ReportSettings,
    GenKind::ReportVariant,
    GenKind::Constants,
    GenKind::ConstantMain,
];

impl GenKind {
    pub(crate) fn md(self) -> u8 {
        match self {
            GenKind::Object => 0,
            GenKind::Folder => 1,
            GenKind::Record => 3,
            GenKind::List => 4,
            GenKind::Choice => 5,
            GenKind::Report => 8,
            GenKind::FolderChoice => 6,
            GenKind::ReportSettings => 9,
            GenKind::ReportVariant => 12,
            GenKind::Constants => 7,
            GenKind::ConstantMain => 8,
        }
    }

    pub(crate) fn words(self) -> (&'static str, &'static str) {
        match self {
            GenKind::Object => ("ObjectForm", "ФормаОбъекта"),
            GenKind::Record => ("RecordForm", "ФормаЗаписи"),
            GenKind::List => ("ListForm", "ФормаСписка"),
            GenKind::Choice => ("ChoiceForm", "ФормаВыбора"),
            GenKind::Folder => ("FolderForm", "ФормаГруппы"),
            GenKind::Report => ("Form", "Форма"),
            GenKind::FolderChoice => ("FolderChoiceForm", "ФормаВыбораГруппы"),
            GenKind::ReportSettings => ("SettingsForm", "ФормаНастроек"),
            GenKind::ReportVariant => ("VariantForm", "ФормаВарианта"),
            GenKind::Constants => ("ConstantsForm", "ФормаКонстант"),
            GenKind::ConstantMain => ("Form", "Форма"),
        }
    }

    fn from_word(word: &str) -> Option<GenKind> {
        match word {
            "ФормаОбъекта" | "ObjectForm" => Some(GenKind::Object),
            "ФормаЗаписи" | "RecordForm" => Some(GenKind::Record),
            "ФормаСписка" | "ListForm" => Some(GenKind::List),
            "ФормаВыбора" | "ChoiceForm" => Some(GenKind::Choice),
            "ФормаГруппы" | "FolderForm" => Some(GenKind::Folder),
            "Форма" | "Form" => Some(GenKind::Report),
            "ФормаВыбораГруппы" | "FolderChoiceForm" => {
                Some(GenKind::FolderChoice)
            }
            "ФормаНастроек" | "SettingsForm" => Some(GenKind::ReportSettings),
            "ФормаВарианта" | "VariantForm" => Some(GenKind::ReportVariant),
            "ФормаКонстант" | "ConstantsForm" => Some(GenKind::Constants),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Generated<'c> {
    pub(crate) object: &'c MdObject,
    pub(crate) kind: GenKind,
    pub(crate) pseudo: brace::Guid,
}

pub(crate) fn is_version_85(cfg: &Configuration) -> bool {
    matches!(
        cfg.props
            .iter()
            .find(|p| p.name == "InterfaceCompatibilityMode")
            .and_then(|p| match &p.value {
                Value::Text(t) => Some(t.as_str()),
                _ => None,
            }),
        Some("Version8_5" | "Version8_5EnableTaxi")
    )
}

fn constant_has_field(o: &MdObject) -> bool {
    let types: Vec<String> = match o.prop("Type") {
        Some(Value::Type(t)) => t.types.iter().map(|x| x.name.to_string()).collect(),
        _ => Vec::new(),
    };
    !types
        .iter()
        .any(|t| t == "v8:ValueStorage" || t == "v8:UUID")
}

impl Generated<'_> {
    pub(crate) fn reserved(&self, cfg: &Configuration) -> i32 {
        let flds = fields(cfg, self.object, self.kind);
        let count = flds.len() as i32;
        let has_scalars = flds.iter().any(|f| !f.name.is_empty());
        let v85 = is_version_85(cfg);
        match self.kind {
            GenKind::Object | GenKind::Folder | GenKind::Record => {
                if v85 && has_scalars {
                    2 + 4 * count
                } else {
                    4 * count
                }
            }
            GenKind::List | GenKind::Choice | GenKind::FolderChoice => 23 + 4 * count,
            GenKind::Report => 6,
            GenKind::ReportSettings => super::sysform_report::SETTINGS_RESERVED,
            GenKind::ReportVariant => super::sysform_report::VARIANT_RESERVED,
            GenKind::Constants => {
                if v85 && constant_has_field(self.object) {
                    6
                } else {
                    4
                }
            }
            GenKind::ConstantMain => 0,
        }
    }
}

fn pseudo_id(object: brace::Guid, kind: GenKind) -> brace::Guid {
    let h = Sha256::digest(format!("generated form {}:{object}", kind.md()).as_bytes());
    let mut b = [0u8; 16];
    for (to, from) in b.iter_mut().zip(h.iter()) {
        *to = *from;
    }
    b[6] = (b[6] & 0x0f) | 0x50;
    b[8] = (b[8] & 0x3f) | 0x80;
    brace::Guid::from_bytes(b)
}

fn served(o: &MdObject, kind: GenKind) -> bool {
    match kind {
        GenKind::Object => matches!(o.kind, MdKind::Catalog | MdKind::ChartOfCharacteristicTypes),
        GenKind::Record => o.kind == MdKind::InformationRegister,
        GenKind::List => matches!(
            o.kind,
            MdKind::Catalog
                | MdKind::ChartOfCharacteristicTypes
                | MdKind::ChartOfAccounts
                | MdKind::InformationRegister
                | MdKind::AccumulationRegister
                | MdKind::AccountingRegister
                | MdKind::Document
                | MdKind::Task
                | MdKind::FilterCriterion
        ),
        GenKind::Folder | GenKind::FolderChoice => {
            o.kind == MdKind::Catalog
                && hierarchical(o)
                && hierarchy_type(o) != Some("HierarchyOfItems")
        }
        GenKind::Choice => matches!(
            o.kind,
            MdKind::Catalog
                | MdKind::ChartOfCharacteristicTypes
                | MdKind::ChartOfAccounts
                | MdKind::Task
        ),
        GenKind::Report => {
            o.kind == MdKind::Report
                && !names_managed(o, "DefaultForm")
                && !names_managed(o, "AuxiliaryForm")
        }
        GenKind::ReportSettings => {
            o.kind == MdKind::Report
                && !names_managed(o, "DefaultSettingsForm")
                && !names_managed(o, "AuxiliarySettingsForm")
        }
        GenKind::ReportVariant => {
            o.kind == MdKind::Report
                && !names_managed(o, "DefaultVariantForm")
                && !names_managed(o, "AuxiliaryVariantForm")
        }
        GenKind::Constants => o.kind == MdKind::Constant && !names_managed(o, "DefaultForm"),
        GenKind::ConstantMain => o.kind == MdKind::Constant && !names_managed(o, "DefaultForm"),
    }
}

fn names_managed(o: &MdObject, prop: &str) -> bool {
    let Some(Value::Ref(r)) = o.prop(prop) else {
        return false;
    };
    if r.id.is_none() && r.name.is_empty() {
        return false;
    }
    if let Some(id) = r.id
        && let Some(f) = o.forms.iter().find(|f| f.id == id)
    {
        return !super::query::is_ordinary_sub_form(f);
    }
    if let Some(short) = r.name.rsplit('.').next()
        && let Some(f) = o
            .forms
            .iter()
            .find(|f| f.kind == md_model::SubKind::Form && f.name == short)
    {
        return !super::query::is_ordinary_sub_form(f);
    }
    true
}

pub(crate) fn of_urn<'c>(cfg: &'c Configuration, urn: &str) -> Option<Generated<'c>> {
    let rest = urn.strip_prefix("urn:form:md:")?;
    let (k, uuid) = rest.split_once(':')?;
    let kind = match k {
        "0" => GenKind::Object,
        "1" => GenKind::Folder,
        "3" => GenKind::Record,
        "6" => GenKind::FolderChoice,
        "4" => GenKind::List,
        "5" => GenKind::Choice,
        "8" => {
            let constant = cfg
                .objects
                .iter()
                .any(|o| o.kind == MdKind::Constant && o.id.to_string().eq_ignore_ascii_case(uuid));
            if constant {
                GenKind::ConstantMain
            } else {
                GenKind::Report
            }
        }
        "9" => GenKind::ReportSettings,
        "12" => GenKind::ReportVariant,
        "7" => GenKind::Constants,
        _ => return None,
    };
    let object = cfg
        .objects
        .iter()
        .find(|o| served(o, kind) && o.id.to_string().eq_ignore_ascii_case(uuid))?;
    Some(Generated {
        object,
        kind,
        pseudo: pseudo_id(object.id, kind),
    })
}

pub(crate) fn of_pseudo(cfg: &Configuration, id: brace::Guid) -> Option<Generated<'_>> {
    cfg.objects.iter().find_map(|o| {
        KINDS
            .into_iter()
            .find(|k| served(o, *k) && pseudo_id(o.id, *k) == id)
            .map(|kind| Generated {
                object: o,
                kind,
                pseudo: id,
            })
    })
}

pub(crate) fn of_role<'c>(object: &'c MdObject, word: &str) -> Option<Generated<'c>> {
    let kind = match GenKind::from_word(word)? {
        GenKind::Report if object.kind == MdKind::Constant => GenKind::ConstantMain,
        k => k,
    };
    if !served(object, kind) {
        return None;
    }
    Some(Generated {
        object,
        kind,
        pseudo: pseudo_id(object.id, kind),
    })
}

pub(crate) fn refusal(cfg: &Configuration, object: &MdObject, kind: GenKind) -> Option<String> {
    if object.kind == MdKind::Catalog && matches!(kind, GenKind::List | GenKind::Choice) {
        return catalog_list_refusal(cfg, object, kind);
    }
    if matches!(object.kind, MdKind::ChartOfAccounts | MdKind::Task)
        && matches!(kind, GenKind::List | GenKind::Choice)
    {
        return None;
    }
    if object.kind == MdKind::AccountingRegister && kind == GenKind::List {
        return None;
    }
    object_refusal(object, kind)
}

pub(crate) fn catalog_common_attrs<'a>(
    cfg: &'a Configuration,
    object: &MdObject,
    separators: bool,
) -> Vec<&'a MdObject> {
    if !matches!(
        object.kind,
        MdKind::Catalog | MdKind::ChartOfAccounts | MdKind::Task | MdKind::AccountingRegister
    ) {
        return Vec::new();
    }
    let full = format!("{}.{}", object.kind.as_str(), object.name);
    cfg.objects
        .iter()
        .filter(|o| o.kind == MdKind::CommonAttribute && common_applies(o, &full))
        .filter(|ca| {
            let is_sep =
                matches!(ca.prop("DataSeparation"), Some(Value::Text(t)) if t == "Separate");
            if separators {
                is_sep
                    && matches!(
                        ca.prop("SeparatedDataUse"),
                        Some(Value::Text(t)) if t == "IndependentlyAndSimultaneously"
                    )
            } else {
                !is_sep
            }
        })
        .collect()
}

pub(crate) fn catalog_common_attr<'a>(
    cfg: &'a Configuration,
    object: &MdObject,
    name: &str,
) -> Option<&'a MdObject> {
    let want = bsl_prim::fold_name(name);
    catalog_common_attrs(cfg, object, true)
        .into_iter()
        .chain(catalog_common_attrs(cfg, object, false))
        .find(|ca| bsl_prim::fold_name(&ca.name) == want)
}

pub(crate) fn md_type_desc(o: &MdObject) -> Option<&md_model::TypeDescription> {
    match o.prop("Type") {
        Some(Value::Type(td)) => Some(td),
        _ => None,
    }
}

fn catalog_list_refusal(cfg: &Configuration, object: &MdObject, kind: GenKind) -> Option<String> {
    if primary_catalog_fields(cfg, object, kind).is_empty()
        && object.tabular_sections().next().is_some()
    {
        return Some(format!(
            "the generated form of the catalog {} without a column and with tabular sections",
            object.name
        ));
    }
    None
}

fn common_applies(ca: &MdObject, full: &str) -> bool {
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

fn object_refusal(object: &MdObject, kind: GenKind) -> Option<String> {
    if matches!(
        kind,
        GenKind::Report | GenKind::ReportSettings | GenKind::ReportVariant
    ) {
        let schema = matches!(object.prop("MainDataCompositionSchema"),
            Some(Value::Ref(r)) if r.id.is_some() || !r.name.is_empty());
        return (!schema).then(|| {
            format!(
                "the generated form of the report {} without a main schema",
                object.name
            )
        });
    }
    if matches!(kind, GenKind::Constants | GenKind::ConstantMain) {
        return None;
    }
    if object.kind == MdKind::InformationRegister {
        let periodic = matches!(object.prop("InformationRegisterPeriodicity"),
            Some(Value::Text(p)) if p != "Nonperiodical");
        if matches!(object.prop("WriteMode"), Some(Value::Text(m)) if m != "Independent")
            && !periodic
        {
            return Some(format!(
                "the generated form of the information register {} subordinate to a recorder",
                object.name
            ));
        }
        return None;
    }
    if object.kind == MdKind::AccumulationRegister {
        if !matches!(
            object.prop("RegisterType"),
            Some(Value::Text(t)) if matches!(t.as_str(), "Balance" | "Turnovers")
        ) {
            return Some(format!(
                "the generated form of the accumulation register {} of an unknown type",
                object.name
            ));
        }
        return None;
    }
    if object.kind == MdKind::Document {
        return None;
    }
    if object.kind == MdKind::FilterCriterion {
        return super::dlist::criterion_refusal(object);
    }
    if object.kind == MdKind::ChartOfCharacteristicTypes
        && hierarchical(object)
        && kind != GenKind::List
    {
        return Some(format!(
            "the generated form of the hierarchical chart of characteristic types {}",
            object.name
        ));
    }
    let len = |name: &str, default: u32| match object.prop(name) {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    let code_len = len("CodeLength", 9);
    let descr_len = len("DescriptionLength", 25);
    let no_description =
        descr_len == 0 && (code_len == 0 || kind != GenKind::List || hierarchical(object));
    let why =
        if no_description || (code_len == 0 && (kind != GenKind::List || hierarchical(object))) {
            "without a code or a description"
        } else if object.tabular_sections().next().is_some()
            && (kind != GenKind::List || hierarchical(object))
        {
            "with tabular sections"
        } else if hierarchical(object) && hierarchy_type(object) == Some("HierarchyOfItems") {
            "with a hierarchy of items"
        } else if object.attributes().any(|a| !for_items(a)) {
            "with attributes of folders"
        } else if has_owners(object)
            && (!matches!(kind, GenKind::Object | GenKind::List) || hierarchical(object))
        {
            "subordinate to an owner"
        } else {
            return None;
        };
    Some(format!(
        "the generated form of the catalog {} {why}",
        object.name
    ))
}

fn presentation_field(o: &MdObject) -> Option<&'static str> {
    let len = |name: &str, default: u32| match o.prop(name) {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    let as_code = if o.kind == MdKind::ChartOfAccounts {
        !matches!(o.prop("DefaultPresentation"), Some(Value::Text(t)) if t == "AsDescription")
    } else {
        matches!(o.prop("DefaultPresentation"), Some(Value::Text(t)) if t == "AsCode")
    };
    if as_code {
        (len("CodeLength", 9) > 0).then_some("Код")
    } else {
        (len("DescriptionLength", 25) > 0).then_some("Наименование")
    }
}

fn has_owners(o: &MdObject) -> bool {
    matches!(o.prop("Owners"), Some(Value::RefList(r)) if !r.is_empty())
}

fn hierarchical(o: &MdObject) -> bool {
    matches!(o.prop("Hierarchical"), Some(Value::Bool(true)))
}

fn hierarchy_type(o: &MdObject) -> Option<&str> {
    match o.prop("HierarchyType") {
        Some(Value::Text(t)) => Some(t),
        _ => None,
    }
}

fn for_items(c: &md_model::Child) -> bool {
    match c.prop("Use") {
        None => true,
        Some(Value::Text(t)) => t == "ForItem",
        Some(_) => false,
    }
}

struct Field {
    name: String,
    path: String,
    boolean: bool,
}

fn type_is_boolean(td: Option<&md_model::TypeDescription>) -> bool {
    td.is_some_and(|t| {
        t.types.len() == 1 && t.types.iter().all(|x| x.name.to_string() == "xs:boolean")
    })
}

fn is_boolean(c: &md_model::Child) -> bool {
    type_is_boolean(c.type_desc())
}

fn type_has_uuid_or_storage(td: Option<&md_model::TypeDescription>) -> bool {
    td.is_some_and(|t| {
        t.types.iter().any(|x| {
            let n = x.name.to_string();
            n == "v8:UUID" || n == "v8:ValueStorage"
        })
    })
}

fn periodic_info_register(o: &MdObject) -> bool {
    matches!(
        o.prop("InformationRegisterPeriodicity"),
        Some(Value::Text(p)) if p != "Nonperiodical"
    )
}

fn primary_catalog_fields(cfg: &Configuration, o: &MdObject, kind: GenKind) -> Vec<Field> {
    let std = |name: &str, en: &str| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean: false,
    };
    let code_len = match o.prop("CodeLength") {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(9u32),
        _ => 9,
    };
    let descr_len = match o.prop("DescriptionLength") {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(25u32),
        _ => 25,
    };
    let mut out = Vec::new();
    if descr_len > 0 {
        out.push(std("Наименование", "Description"));
    }
    if code_len > 0 {
        out.push(std("Код", "Code"));
    }
    if kind == GenKind::Choice {
        if !out.is_empty() {
            return out;
        }
        for a in o.attributes() {
            if has_uuid_or_storage(a) {
                continue;
            }
            out.push(Field {
                name: a.name.clone(),
                path: a.name.clone(),
                boolean: is_boolean(a),
            });
        }
        return out;
    }
    for ca in catalog_common_attrs(cfg, o, true) {
        let td = md_type_desc(ca);
        if type_has_uuid_or_storage(td) {
            continue;
        }
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(td),
        });
    }
    if has_owners(o) {
        out.push(std("Владелец", "Owner"));
    }
    for a in o.attributes() {
        if has_uuid_or_storage(a) {
            continue;
        }
        out.push(Field {
            name: a.name.clone(),
            path: a.name.clone(),
            boolean: is_boolean(a),
        });
    }
    for ca in catalog_common_attrs(cfg, o, false) {
        let td = md_type_desc(ca);
        if type_has_uuid_or_storage(td) {
            continue;
        }
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(td),
        });
    }
    out
}

fn fallback_catalog_fields(cfg: &Configuration, o: &MdObject) -> Vec<Field> {
    let std = |name: &str, en: &str, boolean: bool| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean,
    };
    let mut out = vec![std("Ссылка", "Ref", false)];
    for ca in catalog_common_attrs(cfg, o, true) {
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(md_type_desc(ca)),
        });
    }
    if has_owners(o) {
        out.push(std("Владелец", "Owner", false));
    }
    if hierarchical(o) {
        out.push(std("Родитель", "Parent", false));
    }
    out.push(std("ПометкаУдаления", "DeletionMark", true));
    out.push(std("Предопределенный", "Predefined", true));
    if super::session::compat_code(cfg) >= 80303 {
        out.push(std(
            "ИмяПредопределенныхДанных",
            "PredefinedDataName",
            false,
        ));
    }
    for a in o.attributes() {
        out.push(Field {
            name: a.name.clone(),
            path: a.name.clone(),
            boolean: is_boolean(a),
        });
    }
    for ca in catalog_common_attrs(cfg, o, false) {
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(md_type_desc(ca)),
        });
    }
    out
}

pub(crate) fn accnt_chart_of_accounts<'a>(
    cfg: &'a Configuration,
    reg: &MdObject,
) -> Option<&'a MdObject> {
    let Some(Value::Ref(r)) = reg.prop("ChartOfAccounts") else {
        return None;
    };
    if let Some(id) = r.id
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::ChartOfAccounts && o.id == id)
    {
        return Some(o);
    }
    let name = r.name.strip_prefix("ChartOfAccounts.").unwrap_or(&r.name);
    if name.is_empty() {
        return None;
    }
    cfg.objects
        .iter()
        .find(|o| o.kind == MdKind::ChartOfAccounts && o.name == name)
}

pub(crate) fn accnt_max_ext_dims(cfg: &Configuration, reg: &MdObject) -> u32 {
    accnt_chart_of_accounts(cfg, reg)
        .and_then(|c| match c.prop("MaxExtDimensionCount") {
            Some(Value::Text(t)) => t.trim().parse::<u32>().ok(),
            _ => None,
        })
        .unwrap_or(0)
}

pub(crate) fn accnt_ext_dim_types_coct<'a>(
    cfg: &'a Configuration,
    reg: &MdObject,
) -> Option<&'a MdObject> {
    let coa = accnt_chart_of_accounts(cfg, reg)?;
    let Value::Ref(r) = coa.prop("ExtDimensionTypes")? else {
        return None;
    };
    if let Some(id) = r.id
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.id == id)
    {
        return Some(o);
    }
    let name = r
        .name
        .strip_prefix("ChartOfCharacteristicTypes.")
        .unwrap_or(&r.name);
    if name.is_empty() {
        return None;
    }
    cfg.objects
        .iter()
        .find(|o| o.kind == MdKind::ChartOfCharacteristicTypes && o.name == name)
}

fn accnt_reg_fields(cfg: &Configuration, o: &MdObject) -> Vec<Field> {
    let std = |name: &str, en: &str, boolean: bool| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean,
    };
    let coa = accnt_chart_of_accounts(cfg, o);
    let max_ext_dim = accnt_max_ext_dims(cfg, o);
    let corr = matches!(o.prop("Correspondence"), Some(Value::Bool(true)));
    let has_flag = |c: &md_model::Child| {
        matches!(
            c.prop("AccountingFlag"),
            Some(Value::Ref(r)) if r.id.is_some() || !r.name.is_empty()
        )
    };
    let is_bal = |c: &md_model::Child| matches!(c.prop("Balance"), Some(Value::Bool(true)));
    let dim_res_bool = |c: &md_model::Child| is_boolean(c) && !has_flag(c);
    let mut out = vec![
        std("Период", "Period", false),
        std("Регистратор", "Recorder", false),
        std("НомерСтроки", "LineNumber", false),
    ];
    for ca in catalog_common_attrs(cfg, o, true) {
        let td = md_type_desc(ca);
        if type_has_uuid_or_storage(td) {
            continue;
        }
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(td),
        });
    }
    if corr {
        for d in o.dimensions() {
            if is_bal(d) && !has_uuid_or_storage(d) {
                out.push(Field {
                    name: d.name.clone(),
                    path: d.name.clone(),
                    boolean: dim_res_bool(d),
                });
            }
        }
        if coa.is_some() {
            out.push(std("СчетДт", "AccountDr", false));
            for k in 1..=max_ext_dim {
                out.push(Field {
                    name: format!("СубконтоДт{k}"),
                    path: format!("ExtDimensionDr{k}"),
                    boolean: false,
                });
            }
        }
        for d in o.dimensions() {
            if !is_bal(d) && !has_uuid_or_storage(d) {
                out.push(Field {
                    name: format!("{}Дт", d.name),
                    path: format!("{}Dr", d.name),
                    boolean: dim_res_bool(d),
                });
            }
        }
        for r in o.resources() {
            if !is_bal(r) && !has_uuid_or_storage(r) {
                out.push(Field {
                    name: format!("{}Дт", r.name),
                    path: format!("{}Dr", r.name),
                    boolean: dim_res_bool(r),
                });
            }
        }
        if coa.is_some() {
            out.push(std("СчетКт", "AccountCr", false));
            for k in 1..=max_ext_dim {
                out.push(Field {
                    name: format!("СубконтоКт{k}"),
                    path: format!("ExtDimensionCr{k}"),
                    boolean: false,
                });
            }
        }
        for d in o.dimensions() {
            if !is_bal(d) && !has_uuid_or_storage(d) {
                out.push(Field {
                    name: format!("{}Кт", d.name),
                    path: format!("{}Cr", d.name),
                    boolean: dim_res_bool(d),
                });
            }
        }
        for r in o.resources() {
            if !is_bal(r) && !has_uuid_or_storage(r) {
                out.push(Field {
                    name: format!("{}Кт", r.name),
                    path: format!("{}Cr", r.name),
                    boolean: dim_res_bool(r),
                });
            }
        }
        for r in o.resources() {
            if is_bal(r) && !has_uuid_or_storage(r) {
                out.push(Field {
                    name: r.name.clone(),
                    path: r.name.clone(),
                    boolean: dim_res_bool(r),
                });
            }
        }
    } else {
        if coa.is_some() {
            out.push(std("Счет", "Account", false));
            for k in 1..=max_ext_dim {
                out.push(Field {
                    name: format!("Субконто{k}"),
                    path: format!("ExtDimension{k}"),
                    boolean: false,
                });
            }
        }
        for d in o.dimensions() {
            if !has_uuid_or_storage(d) {
                out.push(Field {
                    name: d.name.clone(),
                    path: d.name.clone(),
                    boolean: dim_res_bool(d),
                });
            }
        }
        for r in o.resources() {
            if !has_uuid_or_storage(r) {
                out.push(Field {
                    name: r.name.clone(),
                    path: r.name.clone(),
                    boolean: dim_res_bool(r),
                });
            }
        }
    }
    for a in o.attributes() {
        if !has_uuid_or_storage(a) {
            out.push(Field {
                name: a.name.clone(),
                path: a.name.clone(),
                boolean: is_boolean(a),
            });
        }
    }
    for ca in catalog_common_attrs(cfg, o, false) {
        let td = md_type_desc(ca);
        if type_has_uuid_or_storage(td) {
            continue;
        }
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(td),
        });
    }
    out
}

pub(crate) fn task_business_processes<'a>(
    cfg: &'a Configuration,
    task: &MdObject,
) -> Vec<&'a MdObject> {
    let full = format!("Task.{}", task.name);
    cfg.objects
        .iter()
        .filter(|bp| {
            bp.kind == MdKind::BusinessProcess
                && matches!(
                    bp.prop("Task"),
                    Some(Value::Ref(r)) if r.id == Some(task.id) || r.name == full
                )
        })
        .collect()
}

fn task_fields(cfg: &Configuration, o: &MdObject, kind: GenKind) -> Vec<Field> {
    let std = |name: &str, en: &str, boolean: bool| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean,
    };
    let len = |prop: &str, default: u32| match o.prop(prop) {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    let num_len = len("NumberLength", 9);
    let descr_len = len("DescriptionLength", 25);
    let has_bp = !task_business_processes(cfg, o).is_empty();
    let mut out = vec![std("Дата", "Date", false)];
    if num_len > 0 {
        out.push(std("Номер", "Number", false));
    }
    if descr_len > 0 {
        out.push(std("Наименование", "Description", false));
    }
    if kind != GenKind::Choice {
        for ca in catalog_common_attrs(cfg, o, true) {
            let td = md_type_desc(ca);
            if type_has_uuid_or_storage(td) {
                continue;
            }
            out.push(Field {
                name: ca.name.clone(),
                path: ca.name.clone(),
                boolean: type_is_boolean(td),
            });
        }
    }
    out.push(std("Выполнена", "Executed", true));
    if has_bp {
        out.push(std("БизнесПроцесс", "BusinessProcess", false));
        out.push(std("ТочкаМаршрута", "RoutePoint", false));
    }
    if kind != GenKind::Choice {
        for a in o.attributes() {
            if has_uuid_or_storage(a) {
                continue;
            }
            out.push(Field {
                name: a.name.clone(),
                path: a.name.clone(),
                boolean: is_boolean(a),
            });
        }
        for a in o
            .children
            .iter()
            .filter(|c| c.tag == md_model::ChildTag::AddressingAttribute)
        {
            if has_uuid_or_storage(a) {
                continue;
            }
            out.push(Field {
                name: a.name.clone(),
                path: a.name.clone(),
                boolean: is_boolean(a),
            });
        }
        for ca in catalog_common_attrs(cfg, o, false) {
            let td = md_type_desc(ca);
            if type_has_uuid_or_storage(td) {
                continue;
            }
            out.push(Field {
                name: ca.name.clone(),
                path: ca.name.clone(),
                boolean: type_is_boolean(td),
            });
        }
    }
    out
}

fn task_default_col(o: &MdObject) -> &'static str {
    let len = |prop: &str, default: u32| match o.prop(prop) {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    if len("NumberLength", 9) > 0 {
        "Number"
    } else if len("DescriptionLength", 25) > 0 {
        "Description"
    } else {
        "Date"
    }
}

fn primary_coa_fields(cfg: &Configuration, o: &MdObject, kind: GenKind) -> Vec<Field> {
    let std = |name: &str, en: &str, boolean: bool| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean,
    };
    let len = |prop: &str, default: u32| match o.prop(prop) {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    let code_len = len("CodeLength", 9);
    let descr_len = len("DescriptionLength", 25);
    let order_len = len("OrderLength", 0);
    let auto_order_by_code = matches!(o.prop("AutoOrderByCode"), Some(Value::Bool(true)));
    let mut out = Vec::new();
    if code_len > 0 {
        out.push(std("Код", "Code", false));
    }
    if descr_len > 0 {
        out.push(std("Наименование", "Description", false));
    }
    if kind != GenKind::Choice {
        for ca in catalog_common_attrs(cfg, o, true) {
            let td = md_type_desc(ca);
            if type_has_uuid_or_storage(td) {
                continue;
            }
            out.push(Field {
                name: ca.name.clone(),
                path: ca.name.clone(),
                boolean: type_is_boolean(td),
            });
        }
        out.push(std("Вид", "Type", false));
        out.push(std("Забалансовый", "OffBalance", true));
        for flag in o
            .children
            .iter()
            .filter(|c| c.tag == md_model::ChildTag::AccountingFlag)
        {
            out.push(Field {
                name: flag.name.clone(),
                path: flag.name.clone(),
                boolean: true,
            });
        }
        for a in o.attributes() {
            if has_uuid_or_storage(a) {
                continue;
            }
            out.push(Field {
                name: a.name.clone(),
                path: a.name.clone(),
                boolean: is_boolean(a),
            });
        }
        for ca in catalog_common_attrs(cfg, o, false) {
            let td = md_type_desc(ca);
            if type_has_uuid_or_storage(td) {
                continue;
            }
            out.push(Field {
                name: ca.name.clone(),
                path: ca.name.clone(),
                boolean: type_is_boolean(td),
            });
        }
    } else if out.is_empty() {
        for a in o.attributes() {
            if has_uuid_or_storage(a) {
                continue;
            }
            out.push(Field {
                name: a.name.clone(),
                path: a.name.clone(),
                boolean: is_boolean(a),
            });
        }
    }
    if order_len > 0 && !auto_order_by_code {
        out.push(std("Порядок", "Order", false));
    }
    out
}

fn fallback_coa_fields(cfg: &Configuration, o: &MdObject) -> Vec<Field> {
    let std = |name: &str, en: &str, boolean: bool| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean,
    };
    let mut out = vec![std("Ссылка", "Ref", false)];
    for ca in catalog_common_attrs(cfg, o, true) {
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(md_type_desc(ca)),
        });
    }
    out.push(std("Родитель", "Parent", false));
    out.push(std("ПометкаУдаления", "DeletionMark", true));
    out.push(std("Предопределенный", "Predefined", true));
    if super::session::compat_code(cfg) >= 80303 {
        out.push(std(
            "ИмяПредопределенныхДанных",
            "PredefinedDataName",
            false,
        ));
    }
    out.push(std("Вид", "Type", false));
    out.push(std("Забалансовый", "OffBalance", true));
    for flag in o
        .children
        .iter()
        .filter(|c| c.tag == md_model::ChildTag::AccountingFlag)
    {
        out.push(Field {
            name: flag.name.clone(),
            path: flag.name.clone(),
            boolean: true,
        });
    }
    for a in o.attributes() {
        out.push(Field {
            name: a.name.clone(),
            path: a.name.clone(),
            boolean: is_boolean(a),
        });
    }
    for ca in catalog_common_attrs(cfg, o, false) {
        out.push(Field {
            name: ca.name.clone(),
            path: ca.name.clone(),
            boolean: type_is_boolean(md_type_desc(ca)),
        });
    }
    out
}

fn fields(cfg: &Configuration, o: &MdObject, kind: GenKind) -> Vec<Field> {
    if o.kind == MdKind::Catalog && matches!(kind, GenKind::List | GenKind::Choice) {
        let primary = primary_catalog_fields(cfg, o, kind);
        return if primary.is_empty() {
            fallback_catalog_fields(cfg, o)
        } else {
            primary
        };
    }
    if o.kind == MdKind::AccountingRegister && kind == GenKind::List {
        return accnt_reg_fields(cfg, o);
    }
    if o.kind == MdKind::Task && matches!(kind, GenKind::List | GenKind::Choice) {
        return task_fields(cfg, o, kind);
    }
    if o.kind == MdKind::ChartOfAccounts && matches!(kind, GenKind::List | GenKind::Choice) {
        let primary = primary_coa_fields(cfg, o, kind);
        return if primary.is_empty() {
            fallback_coa_fields(cfg, o)
        } else {
            primary
        };
    }
    let std = |name: &str, en: &str| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean: false,
    };
    if matches!(
        o.kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister
    ) {
        let mut out = Vec::new();
        if o.kind == MdKind::InformationRegister {
            if periodic_info_register(o) {
                out.push(std("Период", "Period"));
            }
        } else {
            out.push(std("Период", "Period"));
            out.push(std("Регистратор", "Recorder"));
            out.push(std("НомерСтроки", "LineNumber"));
        }
        for tag in [
            md_model::ChildTag::Dimension,
            md_model::ChildTag::Resource,
            md_model::ChildTag::Attribute,
        ] {
            for c in o.children.iter().filter(|c| c.tag == tag) {
                out.push(Field {
                    name: c.name.clone(),
                    path: c.name.clone(),
                    boolean: is_boolean(c),
                });
            }
        }
        return out;
    }
    let code_len = |o: &MdObject| match o.prop("CodeLength") {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(9u32),
        _ => 9,
    };
    let descr_len = |o: &MdObject| match o.prop("DescriptionLength") {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(25u32),
        _ => 25,
    };
    if o.kind == MdKind::FilterCriterion {
        return vec![std("Ссылка", "Ref")];
    }
    let mut out = match kind {
        GenKind::List if o.kind == MdKind::ChartOfCharacteristicTypes => vec![
            std("Код", "Code"),
            std("Наименование", "Description"),
            std("ТипЗначения", "ValueType"),
        ],
        GenKind::List if o.kind == MdKind::Document => {
            vec![std("Дата", "Date"), std("Номер", "Number")]
        }
        GenKind::List => {
            let mut v = if descr_len(o) > 0 {
                vec![std("Наименование", "Description")]
            } else {
                Vec::new()
            };
            if code_len(o) > 0 {
                v.push(std("Код", "Code"));
            }
            if has_owners(o) {
                v.push(std("Владелец", "Owner"));
            }
            v
        }
        GenKind::Choice if o.kind == MdKind::ChartOfCharacteristicTypes => {
            return vec![std("Код", "Code"), std("Наименование", "Description")];
        }
        GenKind::Choice => {
            let mut v = Vec::new();
            if descr_len(o) > 0 {
                v.push(std("Наименование", "Description"));
            }
            if code_len(o) > 0 {
                v.push(std("Код", "Code"));
            }
            if !v.is_empty() {
                return v;
            }
            v
        }
        GenKind::FolderChoice => return vec![std("Наименование", "Description")],
        GenKind::Folder => {
            return vec![
                std("Код", "Code"),
                std("Наименование", "Description"),
                std("Родитель", "Parent"),
            ];
        }
        GenKind::Report
        | GenKind::ReportSettings
        | GenKind::ReportVariant
        | GenKind::Constants
        | GenKind::ConstantMain => {
            return Vec::new();
        }
        GenKind::Object if o.kind == MdKind::ChartOfCharacteristicTypes => {
            let mut v = Vec::new();
            if code_len(o) > 0 {
                v.push(std("Код", "Code"));
            }
            if descr_len(o) > 0 {
                v.push(std("Наименование", "Description"));
            }
            v.push(if hierarchical(o) {
                std("Родитель", "Parent")
            } else {
                std("", "Parent")
            });
            v.push(std("ТипЗначения", "ValueType"));
            v
        }
        GenKind::Object | GenKind::Record => {
            let mut v = vec![std("Код", "Code"), std("Наименование", "Description")];
            if has_owners(o) {
                v.push(std("Владелец", "Owner"));
            }
            if hierarchical(o) {
                v.push(std("Родитель", "Parent"));
            }
            v
        }
    };
    for a in o.attributes() {
        if matches!(kind, GenKind::List | GenKind::Choice) && (is_uuid(a) || is_value_storage(a)) {
            continue;
        }
        if matches!(kind, GenKind::List | GenKind::Choice)
            && o.kind == MdKind::Catalog
            && has_uuid_or_storage(a)
        {
            continue;
        }
        if kind == GenKind::Object && is_value_storage(a) {
            continue;
        }
        out.push(Field {
            name: a.name.clone(),
            path: a.name.clone(),
            boolean: is_boolean(a),
        });
    }
    out
}

fn is_uuid(c: &md_model::Child) -> bool {
    c.type_desc().is_some_and(|t| {
        t.types.len() == 1 && t.types.iter().all(|x| x.name.to_string() == "v8:UUID")
    })
}

fn has_uuid_or_storage(c: &md_model::Child) -> bool {
    c.type_desc().is_some_and(|t| {
        t.types.iter().any(|x| {
            let n = x.name.to_string();
            n == "v8:UUID" || n == "v8:ValueStorage"
        })
    })
}

fn is_value_storage(c: &md_model::Child) -> bool {
    c.type_desc().is_some_and(|t| {
        t.types.len() == 1
            && t.types
                .iter()
                .all(|x| x.name.to_string() == "v8:ValueStorage")
    })
}

const NAMESPACES: &str = "xmlns=\"http://v8.1c.ru/8.3/xcf/logform\" xmlns:app=\"http://v8.1c.ru/8.2/managed-application/core\" \
xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\" \
xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" xmlns:ent=\"http://v8.1c.ru/8.1/data/enterprise\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:v8ui=\"http://v8.1c.ru/8.1/data/ui\" xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

const LIST_SETTINGS: &str = "<dcsset:filter><dcsset:viewMode>Normal</dcsset:viewMode>\
<dcsset:userSettingID>dfcece9d-5077-440b-b6b3-45a5cb4538eb</dcsset:userSettingID></dcsset:filter>\
<dcsset:order><dcsset:viewMode>Normal</dcsset:viewMode><dcsset:userSettingID>88619765-ccb3-46c6-ac52-38e9c992ebd4</dcsset:userSettingID>\
</dcsset:order><dcsset:conditionalAppearance><dcsset:viewMode>Normal</dcsset:viewMode>\
<dcsset:userSettingID>b75fecce-942b-4aed-abc9-e6a02e460fb3</dcsset:userSettingID></dcsset:conditionalAppearance>\
<dcsset:itemsViewMode>Normal</dcsset:itemsViewMode><dcsset:itemsUserSettingID>911b6018-f537-43e8-a417-da56b22f9aec</dcsset:itemsUserSettingID>";

const FOLDER_SETTINGS: &str = "<dcsset:filter><dcsset:item xsi:type=\"dcsset:FilterItemComparison\">\
<dcsset:left xsi:type=\"dcscor:Field\">ЭтоГруппа</dcsset:left><dcsset:comparisonType>Equal</dcsset:comparisonType>\
<dcsset:right xsi:type=\"xs:boolean\">true</dcsset:right></dcsset:item><dcsset:viewMode>Normal</dcsset:viewMode>\
<dcsset:userSettingID>dfcece9d-5077-440b-b6b3-45a5cb4538eb</dcsset:userSettingID></dcsset:filter>\
<dcsset:order><dcsset:item xsi:type=\"dcsset:OrderItemField\"><dcsset:field>Наименование</dcsset:field>\
<dcsset:orderType>Asc</dcsset:orderType></dcsset:item><dcsset:viewMode>Normal</dcsset:viewMode>\
<dcsset:userSettingID>88619765-ccb3-46c6-ac52-38e9c992ebd4</dcsset:userSettingID></dcsset:order>\
<dcsset:conditionalAppearance><dcsset:viewMode>Normal</dcsset:viewMode>\
<dcsset:userSettingID>b75fecce-942b-4aed-abc9-e6a02e460fb3</dcsset:userSettingID></dcsset:conditionalAppearance>\
<dcsset:itemsViewMode>Normal</dcsset:itemsViewMode><dcsset:itemsUserSettingID>911b6018-f537-43e8-a417-da56b22f9aec</dcsset:itemsUserSettingID>";

fn text(s: &str) -> String {
    let mut out = String::new();
    escape(s, &mut out);
    out
}

fn title(s: &str) -> String {
    format!(
        "<Title><v8:item><v8:lang>ru</v8:lang><v8:content>{}</v8:content></v8:item></Title>",
        text(s)
    )
}

fn parts(name: &str, id: i32) -> String {
    format!(
        "<ContextMenu name=\"{n}КонтекстноеМеню\" id=\"{}\"/><ExtendedTooltip name=\"{n}РасширеннаяПодсказка\" id=\"{}\"/>",
        id + 1,
        id + 2,
        n = text(name)
    )
}

pub(crate) fn form_xml(cfg: &Configuration, g: &Generated) -> Result<String, String> {
    if let Some(r) = refusal(cfg, g.object, g.kind) {
        return Err(r);
    }
    let o = g.object;
    let mut items = String::new();
    let attributes = match g.kind {
        GenKind::Report => return Ok(report_form_xml(o)),
        GenKind::ReportSettings => return Ok(super::sysform_report::settings_form_xml(&o.name)),
        GenKind::ReportVariant => return Ok(super::sysform_report::variant_form_xml(&o.name)),
        GenKind::Constants => return Ok(constants_form_xml(o, is_version_85(cfg))),
        GenKind::ConstantMain => {
            return Ok(format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">\
<AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"/><ChildItems/><Attributes/></Form>"
            ));
        }
        GenKind::Object | GenKind::Folder | GenKind::Record => {
            let (main_attr, main_type) = if g.kind == GenKind::Record {
                ("Запись", "cfg:InformationRegisterRecordManager")
            } else if o.kind == MdKind::ChartOfCharacteristicTypes {
                ("Объект", "cfg:ChartOfCharacteristicTypesObject")
            } else {
                ("Объект", "cfg:CatalogObject")
            };
            let flds = fields(cfg, o, g.kind);
            let wrap_main = is_version_85(cfg) && flds.iter().any(|f| !f.name.is_empty());
            let mut id = if wrap_main { 3 } else { 1 };
            let mut field_items = String::new();
            for f in flds {
                if f.name.is_empty() {
                    id += 4;
                    continue;
                }
                let tag = if f.boolean {
                    "CheckBoxField"
                } else {
                    "InputField"
                };
                field_items.push_str(&format!(
                    "<{tag} name=\"{n}\" id=\"{id}\"><DataPath>{main_attr}.{p}</DataPath>{}</{tag}>",
                    parts(&f.name, id),
                    n = text(&f.name),
                    p = text(&f.path),
                ));
                id += 4;
            }
            if wrap_main {
                items.push_str(&format!(
                    "<UsualGroup name=\"Основное\" id=\"1\">{}<Group>Vertical</Group>\
<Representation>None</Representation><ShowTitle>false</ShowTitle><ScrollOnCompress>true</ScrollOnCompress>\
<ExtendedTooltip name=\"ОсновноеРасширеннаяПодсказка\" id=\"2\"/><ChildItems>{field_items}</ChildItems></UsualGroup>",
                    title("Основное")
                ));
            } else {
                items.push_str(&field_items);
            }
            format!(
                "<Attribute name=\"{main_attr}\" id=\"1\"><Type><v8:Type>{main_type}.{}</v8:Type></Type>\
<MainAttribute>true</MainAttribute><SavedData>true</SavedData></Attribute>",
                text(&o.name)
            )
        }
        GenKind::List | GenKind::Choice | GenKind::FolderChoice => {
            let hier = hierarchical(o);
            let folders = g.kind == GenKind::FolderChoice;
            let choice = match g.kind {
                GenKind::Choice => "<ChoiceMode>true</ChoiceMode>",
                GenKind::FolderChoice => {
                    "<Representation>Tree</Representation><ChoiceMode>true</ChoiceMode><Header>false</Header>\
<HorizontalLinesBWA>false</HorizontalLinesBWA><VerticalLinesBWA>false</VerticalLinesBWA>"
                }
                _ => "",
            };
            items.push_str(&format!(
                "<UsualGroup name=\"СписокКомпоновщикНастроекПользовательскиеНастройки\" id=\"1\">{}\
<VerticalStretch>false</VerticalStretch><Group>Vertical</Group><Representation>WeakSeparation</Representation>\
<ShowTitle>false</ShowTitle><ExtendedTooltip name=\"СписокКомпоновщикНастроекПользовательскиеНастройкиРасширеннаяПодсказка\" id=\"2\"/>\
</UsualGroup>",
                title("Группа пользовательских настроек")
            ));
            let mut columns = String::new();
            let mut id = 24;
            let presentation = presentation_field(o);
            let all_default = (g.kind == GenKind::Choice
                && o.kind == MdKind::ChartOfCharacteristicTypes)
                || (o.kind == MdKind::InformationRegister && !periodic_info_register(o));
            for (k, f) in fields(cfg, o, g.kind).iter().enumerate() {
                let tag = if f.boolean {
                    "CheckBoxField"
                } else {
                    "LabelField"
                };
                let chart_list =
                    g.kind == GenKind::List && o.kind == MdKind::ChartOfCharacteristicTypes;
                let pres_list = matches!(g.kind, GenKind::List | GenKind::Choice)
                    && matches!(o.kind, MdKind::Catalog | MdKind::ChartOfAccounts);
                let task_list =
                    matches!(g.kind, GenKind::List | GenKind::Choice) && o.kind == MdKind::Task;
                let def = if (chart_list && f.path == "ValueType")
                    || (task_list && f.path == task_default_col(o))
                    || (pres_list && presentation.is_none_or(|p| p == f.name))
                    || (!chart_list && !pres_list && !task_list && k == 0)
                    || all_default
                {
                    "<DefaultItem>true</DefaultItem>"
                } else {
                    ""
                };
                columns.push_str(&format!(
                    "<{tag} name=\"{n}\" id=\"{id}\"><DataPath>Список.{p}</DataPath>{def}{}</{tag}>",
                    parts(&f.name, id),
                    n = text(&f.name),
                    p = text(&f.path),
                ));
                id += 4;
            }
            let criterion = o.kind == MdKind::FilterCriterion;
            let coa = o.kind == MdKind::ChartOfAccounts;
            let representation = if (hier && !coa) || folders {
                ""
            } else {
                "<Representation>List</Representation>"
            };
            let drag = if hier || coa {
                "<EnableDrag>true</EnableDrag>"
            } else {
                ""
            };
            let cmd_bar_loc = if matches!(
                o.kind,
                MdKind::ChartOfAccounts | MdKind::AccountingRegister | MdKind::Task
            ) && is_version_85(cfg)
            {
                ""
            } else {
                "<CommandBarLocation>None</CommandBarLocation>"
            };
            let table_bar_autofill = if matches!(
                o.kind,
                MdKind::ChartOfAccounts | MdKind::AccountingRegister | MdKind::Task
            ) && is_version_85(cfg)
            {
                ""
            } else {
                "<Autofill>false</Autofill>"
            };
            items.push_str(&format!(
                "<Table name=\"Список\" id=\"3\">{representation}{choice}{cmd_bar_loc}\
<DefaultItem>true</DefaultItem>{header}<InitialTreeView>ExpandTopLevel</InitialTreeView><EnableStartDrag>true</EnableStartDrag>{drag}\
<DataPath>Список</DataPath>{row_picture}\
<AutoRefresh>false</AutoRefresh><AutoRefreshPeriod>60</AutoRefreshPeriod>\
<Period><v8:variant xsi:type=\"v8:StandardPeriodVariant\">Custom</v8:variant><v8:startDate>0001-01-01T00:00:00</v8:startDate>\
<v8:endDate>0001-01-01T00:00:00</v8:endDate></Period><ChoiceFoldersAndItems>{choose}</ChoiceFoldersAndItems>\
<RestoreCurrentRow>false</RestoreCurrentRow><TopLevelParent xsi:nil=\"true\"/><ShowRoot>true</ShowRoot>\
<AllowRootChoice>{root}</AllowRootChoice><UpdateOnDataChange>Auto</UpdateOnDataChange>\
<UserSettingsGroup>СписокКомпоновщикНастроекПользовательскиеНастройки</UserSettingsGroup>\
<AllowGettingCurrentRowURL>true</AllowGettingCurrentRowURL>\
<ContextMenu name=\"СписокКонтекстноеМеню\" id=\"4\"/>\
<AutoCommandBar name=\"СписокКоманднаяПанель\" id=\"5\">{table_bar_autofill}</AutoCommandBar>\
<ExtendedTooltip name=\"СписокРасширеннаяПодсказка\" id=\"6\"/>\
<SearchStringAddition name=\"СписокСтрокаПоиска\" id=\"7\"><AdditionSource><Item>Список</Item><Type>SearchStringRepresentation</Type></AdditionSource>\
<ContextMenu name=\"СписокСтрокаПоискаКонтекстноеМеню\" id=\"8\"/><ExtendedTooltip name=\"СписокСтрокаПоискаРасширеннаяПодсказка\" id=\"9\"/></SearchStringAddition>\
<ViewStatusAddition name=\"СписокСостояниеПросмотра\" id=\"10\"><AdditionSource><Item>Список</Item><Type>ViewStatusRepresentation</Type></AdditionSource>\
<ContextMenu name=\"СписокСостояниеПросмотраКонтекстноеМеню\" id=\"11\"/><ExtendedTooltip name=\"СписокСостояниеПросмотраРасширеннаяПодсказка\" id=\"12\"/></ViewStatusAddition>\
<SearchControlAddition name=\"СписокУправлениеПоиском\" id=\"13\"><AdditionSource><Item>Список</Item><Type>SearchControl</Type></AdditionSource>\
<ContextMenu name=\"СписокУправлениеПоискомКонтекстноеМеню\" id=\"14\"/><ExtendedTooltip name=\"СписокУправлениеПоискомРасширеннаяПодсказка\" id=\"15\"/></SearchControlAddition>\
<ChildItems>{columns}</ChildItems></Table>",
                choose = if folders { "Folders" } else { "Items" },
                header = if criterion { "<Header>false</Header>" } else { "" },
                row_picture = if criterion {
                    ""
                } else {
                    "<RowPictureDataPath>Список.DefaultPicture</RowPictureDataPath>"
                },
                root = if folders { "true" } else { "false" },
            ));
            let settings = if folders {
                FOLDER_SETTINGS
            } else {
                LIST_SETTINGS
            };
            let (dyn_read, main_table) = if o.kind == MdKind::AccountingRegister {
                (
                    "false",
                    format!(
                        "AccountingRegister.{}.RecordsWithExtDimensions",
                        text(&o.name)
                    ),
                )
            } else {
                let table_kind = match o.kind {
                    MdKind::ChartOfCharacteristicTypes => "ChartOfCharacteristicTypes",
                    MdKind::ChartOfAccounts => "ChartOfAccounts",
                    MdKind::InformationRegister => "InformationRegister",
                    MdKind::AccumulationRegister => "AccumulationRegister",
                    MdKind::Document => "Document",
                    MdKind::Task => "Task",
                    MdKind::FilterCriterion => "FilterCriterion",
                    _ => "Catalog",
                };
                ("true", format!("{table_kind}.{}", text(&o.name)))
            };
            format!(
                "<Attribute name=\"Список\" id=\"1\"><Type><v8:Type>cfg:DynamicList</v8:Type></Type>\
<MainAttribute>true</MainAttribute><Settings xsi:type=\"DynamicList\"><ManualQuery>false</ManualQuery>\
<DynamicDataRead>{dyn_read}</DynamicDataRead><MainTable>{main_table}</MainTable><ListSettings>{settings}</ListSettings>\
</Settings></Attribute>"
            )
        }
    };
    let window_mode = if matches!(g.kind, GenKind::Choice | GenKind::FolderChoice) {
        "<WindowOpeningMode>LockOwner</WindowOpeningMode>"
    } else {
        ""
    };
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">\
{window_mode}<AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"/><ChildItems>{items}</ChildItems>\
<Attributes>{attributes}</Attributes></Form>"
    ))
}

fn constants_form_xml(o: &MdObject, v85: bool) -> String {
    let types: Vec<String> = match o.prop("Type") {
        Some(Value::Type(t)) => t.types.iter().map(|x| x.name.to_string()).collect(),
        _ => Vec::new(),
    };
    let field = if types
        .iter()
        .any(|t| t == "v8:ValueStorage" || t == "v8:UUID")
    {
        String::new()
    } else {
        let tag = if types.len() == 1 && types[0] == "xs:boolean" {
            "CheckBoxField"
        } else {
            "InputField"
        };
        let fid = if v85 { 3 } else { 1 };
        let f_xml = format!(
            "<{tag} name=\"{n}\" id=\"{fid}\"><DataPath>НаборКонстант.{n}</DataPath>{}</{tag}>",
            parts(&o.name, fid),
            n = text(&o.name)
        );
        if v85 {
            format!(
                "<UsualGroup name=\"Основное\" id=\"1\">{}<Group>Vertical</Group>\
<Representation>None</Representation><ShowTitle>false</ShowTitle><ScrollOnCompress>true</ScrollOnCompress>\
<ExtendedTooltip name=\"ОсновноеРасширеннаяПодсказка\" id=\"2\"/><ChildItems>{f_xml}</ChildItems></UsualGroup>",
                title("Основное")
            )
        } else {
            f_xml
        }
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">\
<WindowOpeningMode>LockOwner</WindowOpeningMode><AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"/>\
<ChildItems>{field}</ChildItems><Attributes><Attribute name=\"НаборКонстант\" id=\"1\"><Type>\
<v8:Type>cfg:ConstantsSet</v8:Type></Type><MainAttribute>true</MainAttribute><SavedData>true</SavedData></Attribute>\
</Attributes></Form>"
    )
}

fn report_form_xml(o: &MdObject) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">\
<ReportResult>Результат</ReportResult><DetailsData>ДанныеРасшифровки</DetailsData><ReportFormType>Main</ReportFormType>\
<AutoShowState>Auto</AutoShowState><CustomSettingsFolder>КомпоновщикНастроекПользовательскиеНастройки</CustomSettingsFolder>\
<ReportResultViewMode>Auto</ReportResultViewMode><ViewModeApplicationOnSetReportResult>Auto</ViewModeApplicationOnSetReportResult>\
<AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"/><ChildItems>\
<UsualGroup name=\"КомпоновщикНастроекПользовательскиеНастройки\" id=\"1\">{}<VerticalStretch>false</VerticalStretch>\
<Group>Vertical</Group><Representation>WeakSeparation</Representation><ShowTitle>false</ShowTitle>\
<ExtendedTooltip name=\"КомпоновщикНастроекПользовательскиеНастройкиРасширеннаяПодсказка\" id=\"2\"/></UsualGroup>\
<SpreadSheetDocumentField name=\"Результат\" id=\"3\"><DataPath>Результат</DataPath><DefaultItem>true</DefaultItem>\
<TitleLocation>None</TitleLocation><Width>100</Width>{}</SpreadSheetDocumentField></ChildItems><Attributes>\
<Attribute name=\"Отчет\" id=\"1\"><Type><v8:Type>cfg:ReportObject.{}</v8:Type></Type><MainAttribute>true</MainAttribute>\
</Attribute><Attribute name=\"Результат\" id=\"2\">{}<Type>\
<v8:Type xmlns:mxl=\"http://v8.1c.ru/8.2/data/spreadsheet\">mxl:SpreadsheetDocument</v8:Type></Type></Attribute>\
<Attribute name=\"ДанныеРасшифровки\" id=\"3\"><Type><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></Type></Attribute></Attributes></Form>",
        title("Настройки"),
        parts("Результат", 3),
        text(&o.name),
        title("Результат"),
    )
}
