use crate::values::{parse_uuid, uuid_string};
use bsl_vm::{Execution, TypeId};
use platform_catalog::{TypeIdx, catalog};

const MISSING_GUIDS: [(&str, &str); 1] = [("Shortcut", "69cf4251-8759-11d5-bf7e-0050bae2bc79")];

fn catalog_guid(idx: TypeIdx) -> Option<[u8; 16]> {
    let info = catalog().type_info(idx);
    info.guid.or_else(|| {
        MISSING_GUIDS
            .iter()
            .find(|(id, _)| *id == info.id.as_str())
            .and_then(|(_, g)| parse_guid(g))
    })
}

pub(crate) fn type_guid(ex: &Execution, t: TypeId) -> Option<[u8; 16]> {
    let types = ex.runtime().types();
    if let Some(app) = types.app_type(t) {
        return Some(app.guid);
    }
    catalog_guid(types.catalog_type(t)?)
}

pub(crate) fn guid_text(g: &[u8; 16]) -> String {
    uuid_string(g)
}

pub(crate) fn parse_guid(text: &str) -> Option<[u8; 16]> {
    let units: Vec<u16> = text.encode_utf16().collect();
    parse_uuid(&units)
}

pub(crate) fn platform_type_by_guid(g: &[u8; 16]) -> Option<TypeIdx> {
    catalog().find_type_by_guid(g).or_else(|| {
        MISSING_GUIDS
            .iter()
            .filter(|(_, guid)| parse_guid(guid).as_ref() == Some(g))
            .find_map(|(id, _)| crate::enums::type_by_id(id))
    })
}

pub(crate) fn type_by_guid(ex: &Execution, g: &[u8; 16]) -> Option<TypeId> {
    if let Some(idx) = platform_type_by_guid(g) {
        return Some(TypeId::of_catalog(idx));
    }
    let types = ex.runtime().types();
    (0..)
        .map(|n| TypeId(100_000 + n))
        .map_while(|t| types.app_type(t).map(|a| (t, a.guid)))
        .find_map(|(t, guid)| (guid == *g).then_some(t))
}

pub(crate) fn platform_type(ex: &Execution, t: TypeId) -> Option<TypeIdx> {
    let types = ex.runtime().types();
    if types.app_type(t).is_some() {
        return None;
    }
    types.catalog_type(t)
}

const MANAGERS: &[&str] = &[
    "CatalogsManager",
    "DocumentsManager",
    "EnumsManager",
    "ChartsOfCharacteristicTypesManager",
    "ChartsOfAccountsManager",
    "ChartsOfCalculationTypesManager",
    "InformationRegistersManager",
    "AccumulationRegistersManager",
    "AccountingRegistersManager",
    "CalculationRegistersManager",
    "BusinessProcessesManager",
    "TasksManager",
    "ExchangePlansManager",
    "ConstantsManager",
    "DataProcessorsManager",
    "ReportsManager",
    "SequencesManager",
    "DocumentJournalsManager",
    "FilterCriteriaManager",
    "SettingsStoragesManager",
];

pub(crate) fn is_manager(t: TypeIdx) -> bool {
    let id = catalog().type_info(t).id.as_str();
    MANAGERS.contains(&id)
}

pub(crate) const STORABLE_WITHOUT_DATA: &[&str] = &[
    "DateQualifiers",
    "BinaryDataQualifiers",
    "StringQualifiers",
    "NumberQualifiers",
    "DataCompositionTypeLink",
    "DataLock",
];

pub(crate) fn storable_without_data(t: TypeIdx) -> bool {
    let id = catalog().type_info(t).id.as_str();
    STORABLE_WITHOUT_DATA.contains(&id)
}
