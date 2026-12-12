// MIT, Copyright (c) 2026 ibcmd-rs contributors.
use md_model::model::TypeRef;
use mdschema::FixedNamespace;

const FAMILY_TYPE_SET_ORDER: &[&str] = &[
    "AnyIBRef",
    "ExchangePlanRef",
    "BusinessProcessRoutePointRef",
    "BusinessProcessRef",
    "DocumentRef",
    "EnumRef",
    "ChartOfCalculationTypesRef",
    "TaskRef",
    "ChartOfCharacteristicTypesRef",
    "ChartOfAccountsRef",
    "CatalogRef",
    "BusinessProcessObject",
    "ChartOfCalculationTypesObject",
    "ChartOfAccountsObject",
    "ChartOfCharacteristicTypesObject",
    "ConstantValueManager",
    "ExchangePlanObject",
    "CatalogObject",
    "TaskObject",
    "DocumentObject",
    "InformationRegisterRecordSet",
    "AccountingRegisterRecordSet",
    "AccumulationRegisterRecordSet",
    "CalculationRegisterRecordSet",
    "SequenceRecordSet",
    "RecalculationRecordSet",
];

fn rank(set: &TypeRef) -> usize {
    set.name
        .fixed_local(FixedNamespace::Cfg)
        .and_then(|local| FAMILY_TYPE_SET_ORDER.iter().position(|c| *c == local))
        .map_or(0, |position| position + 1)
}

pub(crate) fn type_sets_in_xml_order(types: &[TypeRef]) -> Vec<&TypeRef> {
    let mut sets: Vec<&TypeRef> = types.iter().filter(|r| r.set).collect();
    sets.sort_by_key(|r| rank(r));
    sets
}
