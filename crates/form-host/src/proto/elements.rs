use form_model::{FormDesc, Item, ItemKind};
use md_model::{Configuration, MdKind};

use md_model::SubKind;

use super::descr::{Descr, DescrError, Field, FieldKind, descr_of, form_desc};
use super::xml::{PROLOG, end, escape, leaf, open};

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

pub(crate) const FORM_EVENTS: &[(&str, &str)] = &[
    ("AfterWrite", "047d4d09-961c-4bdc-8519-eef10674c35b"),
    ("AfterWriteAtServer", "213d1900-dcad-4616-9f20-3f077156a40f"),
    ("BeforeClose", "52dbb775-1631-4fd5-8c55-1615b5881dac"),
    (
        "BeforeLoadDataFromSettingsAtServer",
        "e773807c-0c0c-4689-a093-231ddcd6409f",
    ),
    (
        "BeforeLoadUserSettingsAtServer",
        "40925042-2517-455b-a600-d68282829334",
    ),
    (
        "BeforeLoadVariantAtServer",
        "1dd89674-8b50-4240-9899-e3426b79cb02",
    ),
    ("BeforeWrite", "9cc34712-da5f-4faa-a653-343d2085fbe8"),
    (
        "BeforeWriteAtServer",
        "8f42e083-be92-4102-b1f0-fa58452c1a63",
    ),
    ("ChoiceProcessing", "1d632984-de3c-4b4b-ad9f-d69682a10182"),
    ("ExternalEvent", "5426e344-5740-4f23-99c1-99179a200dc5"),
    (
        "FillCheckProcessingAtServer",
        "e73d6384-49d2-4885-a752-a674d6ff7742",
    ),
    (
        "NavigationProcessing",
        "93dfba16-26db-46f8-acb5-4f92f50c855f",
    ),
    ("NewWriteProcessing", "3b644f4f-055f-4808-bdc6-a50ce895e4d9"),
    (
        "NotificationProcessing",
        "3699f6a3-9a2a-4c82-a775-6ff4824a08ca",
    ),
    (
        "OnChangeDisplaySettings",
        "b98da5a8-349c-4159-a6a8-17a34ceb10ec",
    ),
    ("OnClose", "ca21cd18-35b2-4281-b5c8-016ecc8da8ac"),
    ("OnCreateAtServer", "9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b"),
    (
        "OnLoadDataFromSettingsAtServer",
        "79cea13e-f6fb-4483-905d-713326405771",
    ),
    (
        "OnLoadUserSettingsAtServer",
        "7b15b3db-1cd0-4e1d-a74b-2c972c9e2226",
    ),
    (
        "OnLoadVariantAtServer",
        "87ce636e-9de6-4e42-9395-f0f189d08397",
    ),
    (
        "OnMainServerAvailabilityChange",
        "d6b86f20-722b-4fe6-83fa-85c6aa4c1fe5",
    ),
    ("OnOpen", "3ccc650e-f631-4cae-8e33-3eaac610b5f9"),
    ("OnReadAtServer", "390d5e4b-e732-4c88-8748-9e211a416984"),
    ("OnReopen", "6b3175a5-c143-4179-a670-ef231dc0a688"),
    (
        "OnSaveDataInSettingsAtServer",
        "1952a54f-35ad-4928-902f-df212ab38ca3",
    ),
    (
        "OnSaveUserSettingsAtServer",
        "961ee7c6-0327-422b-adcb-97a90c46753d",
    ),
    (
        "OnSaveVariantAtServer",
        "499bb7af-6262-4de4-819f-ef264d1a20ec",
    ),
    (
        "OnUpdateUserSettingSetAtServer",
        "d817bccf-504e-4133-a79a-dd16e3a4df73",
    ),
    ("OnWriteAtServer", "c1bc0d3e-d35e-4207-a06b-ece68ed25314"),
    ("URLGetProcessing", "674956b3-e469-4fdc-acf5-24ebf88cf7ab"),
    (
        "URLListGetProcessing",
        "44498116-1641-4bfa-ae33-86e53c205797",
    ),
    ("URLProcessing", "e0cd9bdf-88fa-428c-9f1f-86f7f73b11e2"),
];
const ITEM_EVENTS: &[(&str, &str)] = &[
    (
        "AdditionalDetailProcessing",
        "0b8dc702-d001-4637-a215-9f35613e096c",
    ),
    ("AfterDeleteRow", "de65638d-a806-4a76-bc10-f62bbc86e0e7"),
    ("AfterWrite", "047d4d09-961c-4bdc-8519-eef10674c35b"),
    ("AfterWriteAtServer", "213d1900-dcad-4616-9f20-3f077156a40f"),
    ("AutoComplete", "178a97c4-0ffe-4fcc-93e6-505369939da5"),
    ("BeforeAddRow", "2391e7b8-7235-45d7-ab7e-6ff3dc086396"),
    ("BeforeClose", "52dbb775-1631-4fd5-8c55-1615b5881dac"),
    ("BeforeCollapse", "a7a9dc42-29b6-4c5b-8980-6d0b87149bdd"),
    ("BeforeCreate", "2c8ad9e0-53f0-406d-9c8b-460f6cb6fd74"),
    ("BeforeDelete", "6f758c30-b414-4949-a236-584bccb0102a"),
    ("BeforeDeleteRow", "2ccfdec5-583d-4eca-8319-e55de492665a"),
    ("BeforeEditEnd", "4d88756d-bad4-4fde-92e1-c1f1402ac6b2"),
    ("BeforeExpand", "7c39b7bc-db0f-4410-9d98-8e5b7896995e"),
    (
        "BeforeLoadDataFromSettingsAtServer",
        "e773807c-0c0c-4689-a093-231ddcd6409f",
    ),
    (
        "BeforeLoadVariantAtServer",
        "1dd89674-8b50-4240-9899-e3426b79cb02",
    ),
    ("BeforePrint", "61455593-0982-4415-bc2e-2e8722a7abd0"),
    ("BeforeRowChange", "ab930362-ff94-4dcb-ad16-188805d23e3c"),
    ("BeforeStartEdit", "82f5f464-5aa5-4efc-9813-51432c74ff8e"),
    (
        "BeforeStartQuickEdit",
        "b56fa930-855b-4e67-a87c-8ea917d1dfab",
    ),
    ("Clearing", "b50dc41b-c15a-4ebe-a17f-d01e51c47de6"),
    (
        "CommandGenerateProcessing",
        "b34abb58-ee89-4119-945c-6432e9ef04a9",
    ),
    ("Creating", "aeba313d-c467-44b3-b4a2-956340932c8f"),
    ("DimensionItemClick", "53d8653f-e73c-44f4-957c-0ecc97f3ed89"),
    ("DocumentComplete", "53325f0c-b112-4c44-ab12-5d1ee0b1f07b"),
    ("Drag", "8ad48496-8d0b-4f6c-ae48-99d95227884b"),
    ("DragCheck", "0d644ff6-443b-4390-86fa-7f9105e42711"),
    ("DragEnd", "cb286ab3-3a1c-40d2-a232-6e64f624ccec"),
    ("DragStart", "6d4d6747-a823-4f61-ab31-a426572f2c6c"),
    ("EditTextChange", "14256303-d2b7-4a58-bfab-e77493d10a59"),
    ("ExternalEvent", "5426e344-5740-4f23-99c1-99179a200dc5"),
    (
        "FillCheckProcessingAtServer",
        "e73d6384-49d2-4885-a752-a674d6ff7742",
    ),
    ("InsideDragCheck", "42e99a57-7fb6-4457-a5c9-7087fb362737"),
    (
        "MultipleValueOpening",
        "e6e68c5f-dc83-43c1-b6ca-438be00b77c1",
    ),
    ("MultipleValuesAdd", "9d59f117-9183-4044-be98-829c9cd48754"),
    (
        "MultipleValuesDelete",
        "49ede602-af78-4a50-b821-ec81f6778f2d",
    ),
    (
        "NavigationProcessing",
        "93dfba16-26db-46f8-acb5-4f92f50c855f",
    ),
    (
        "NotificationProcessing",
        "3699f6a3-9a2a-4c82-a775-6ff4824a08ca",
    ),
    ("OnActivateCell", "f228b12f-d892-4925-b338-695617357b32"),
    ("OnActivateDate", "3793cac5-9f9a-4b7c-adda-386e5cccf794"),
    ("OnActivateField", "6e973761-8683-47fa-a609-4e230950294d"),
    ("OnActivateRow", "60edb81d-887b-478e-94ee-7fef2b13393d"),
    ("OnChange", "fe115cc8-9e33-4684-a166-bd5136fe7a9f"),
    (
        "OnChangeAreaContent",
        "411a4578-276c-4f4a-b56a-b3b01181c997",
    ),
    (
        "OnChangeDisplaySettings",
        "b98da5a8-349c-4159-a6a8-17a34ceb10ec",
    ),
    ("OnClick", "da8dfb86-c5d1-4e35-a8a4-01b167a60ad3"),
    ("OnClose", "ca21cd18-35b2-4281-b5c8-016ecc8da8ac"),
    ("OnCreateAtServer", "9f2e5ddb-3492-4f5d-8f0d-416b8d1d5c5b"),
    (
        "OnCurrentPageChange",
        "526c501f-ed3f-4db4-8731-fd0324707501",
    ),
    (
        "OnCurrentParentChange",
        "2971b9a9-1724-4f34-aaa4-f3db584c3ca0",
    ),
    (
        "OnCurrentRepresentationPeriodChange",
        "5e6c8466-44d0-4fd0-8d87-ac749c16ff60",
    ),
    ("OnGetDataAtServer", "97365900-eadf-4dfd-a9aa-fbb9ecabd079"),
    ("OnHover", "c676f87f-6c33-4dba-aad8-0526726d1bcf"),
    (
        "OnLoadDataFromSettingsAtServer",
        "79cea13e-f6fb-4483-905d-713326405771",
    ),
    (
        "OnLoadVariantAtServer",
        "87ce636e-9de6-4e42-9395-f0f189d08397",
    ),
    (
        "OnMainServerAvailabilityChange",
        "d6b86f20-722b-4fe6-83fa-85c6aa4c1fe5",
    ),
    ("OnOpen", "3ccc650e-f631-4cae-8e33-3eaac610b5f9"),
    (
        "OnPasteFromClipboard",
        "2c5f182c-1a2b-4fe1-a340-71979d5c39a8",
    ),
    ("OnPeriodOutput", "1490ede6-6f33-4c6d-b971-53b2541331ea"),
    ("OnReadAtServer", "390d5e4b-e732-4c88-8748-9e211a416984"),
    ("OnReopen", "6b3175a5-c143-4179-a670-ef231dc0a688"),
    (
        "OnReopenFromOtherServer",
        "14e2ecfe-38f1-402c-8107-44c13851e739",
    ),
    (
        "OnSaveDataInSettingsAtServer",
        "1952a54f-35ad-4928-902f-df212ab38ca3",
    ),
    (
        "OnSaveVariantAtServer",
        "499bb7af-6262-4de4-819f-ef264d1a20ec",
    ),
    (
        "OnSelectedRowsSetChange",
        "147fd867-8f22-4463-939d-4b48c5860c89",
    ),
    ("OnStartEdit", "b3c10170-c5ff-4cba-b537-679e1c872b45"),
    ("OnWriteAtServer", "c1bc0d3e-d35e-4207-a06b-ece68ed25314"),
    ("Opening", "ac5a9c5a-5f1d-4fc5-b88c-a187038c16d1"),
    ("PlannerActionClick", "fd4c4b83-6102-4e5e-a62d-0c75b5479991"),
    (
        "RefreshRequestProcessing",
        "ff33c4d6-a0db-4906-992e-37b3f44cd97a",
    ),
    ("StartChoice", "1960479b-4d89-4eba-8b39-0aa802020558"),
    ("StartListChoice", "b3b65989-73ac-4db3-b6cb-398cb41a062f"),
    ("TextEditEnd", "c331eb1b-d32b-4533-844c-1276600b64e3"),
    ("TimeScaleItemClick", "182ec253-1e88-4cf8-a120-a036f526aa47"),
    ("Tuning", "70636369-514c-4662-977e-1c3976c9756c"),
    ("URLGetProcessing", "674956b3-e469-4fdc-acf5-24ebf88cf7ab"),
    (
        "URLListGetProcessing",
        "44498116-1641-4bfa-ae33-86e53c205797",
    ),
    ("ValueChoice", "0d8cf5b0-55eb-4d1e-960a-22c160210945"),
    (
        "WrappedTimeScaleHeaderClick",
        "6c3798f2-424e-47d8-bd3a-41c7864ac414",
    ),
];

const TABLE_EVENTS: &[(&str, &str)] = &[
    ("OnEditEnd", "01d80ddd-dce5-4db3-beb5-f63c97cb05b9"),
    ("Selection", "1282f000-23b6-4887-87f4-9e8e79db3d32"),
    (
        "BeforeLoadUserSettingsAtServer",
        "c41e7b98-098c-433e-8ac3-56ec2a2c49e2",
    ),
    (
        "OnLoadUserSettingsAtServer",
        "336b3ee5-d67f-4651-b098-e2c53f8317e2",
    ),
    (
        "OnSaveUserSettingsAtServer",
        "a73dae96-734d-42e4-8ae7-b70249ecd233",
    ),
    (
        "OnUpdateUserSettingSetAtServer",
        "e91128e6-621d-4dc8-b12e-bd65aeb37e2d",
    ),
    ("ChoiceProcessing", "8bfdb5eb-62dc-4851-8a2c-e983526356bf"),
];

pub(crate) fn table_event_id(event: &str) -> Option<&'static str> {
    TABLE_EVENTS
        .iter()
        .chain(ITEM_EVENTS)
        .find(|(n, _)| *n == event)
        .map(|(_, id)| *id)
}

pub(crate) const COMMAND_CLASS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

pub(crate) fn event_id(name: &str, kind: Option<MdKind>) -> Option<&'static str> {
    if kind == Some(MdKind::Catalog) && name == "BeforeWriteAtServer" {
        return Some("bf0ac0e1-bcbb-4dfe-8fc4-0b1923b461a6");
    }
    if kind == Some(MdKind::Document) {
        match name {
            "BeforeWrite" => return Some("8a5894c9-d2ff-4c1d-b433-89cc352bbfbc"),
            "BeforeWriteAtServer" => return Some("8f42e083-be92-4102-b1f0-fa58452c1a63"),
            _ => {}
        }
    }
    FORM_EVENTS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, id)| *id)
}

pub(crate) fn event_name_by_guid(guid: &str) -> Option<&'static str> {
    match guid {
        "bf0ac0e1-bcbb-4dfe-8fc4-0b1923b461a6" => return Some("BeforeWriteAtServer"),
        "8a5894c9-d2ff-4c1d-b433-89cc352bbfbc" => return Some("BeforeWrite"),
        "8f42e083-be92-4102-b1f0-fa58452c1a63" => return Some("BeforeWriteAtServer"),
        _ => {}
    }
    FORM_EVENTS
        .iter()
        .find(|(_, id)| id.eq_ignore_ascii_case(guid))
        .map(|(n, _)| *n)
}

fn tag_of(it: &Item) -> (&'static str, Option<String>) {
    use ItemKind as K;
    match &it.kind {
        K::InputField
        | K::LabelField
        | K::CheckBoxField
        | K::PictureField
        | K::RadioButtonField => ("lf:field", Some(it.kind.xml().to_string())),
        K::SpreadSheetDocumentField => ("lf:field", Some("SpreadsheetDocumentField".to_string())),
        K::UsualGroup
        | K::Pages
        | K::Page
        | K::ColumnGroup
        | K::ButtonGroup
        | K::CommandBar
        | K::Popup => ("lf:group", Some(it.kind.xml().to_string())),
        K::Table => ("lf:table", None),
        K::Button => (
            "lf:button",
            Some(
                it.props
                    .button_type
                    .clone()
                    .unwrap_or_else(|| "UsualButton".to_string()),
            ),
        ),
        K::LabelDecoration => ("lf:decoration", Some("Label".into())),
        K::PictureDecoration => ("lf:decoration", Some("Picture".into())),
        K::AutoCommandBar => ("lf:autoCommandBar", Some("AutoCommandBar".into())),
        K::ContextMenu => ("lf:contextMenuRef", None),
        K::ExtendedTooltip => ("lf:extTooltipRef", None),
        K::SearchStringAddition => ("lf:searchStringRepresentationRef", None),
        K::SearchControlAddition => ("lf:searchControlRef", None),
        K::ViewStatusAddition => ("lf:viewStatusRepresentationRef", None),
        K::Stub(s) => ("lf:field", Some(s.clone())),
    }
}

fn path_fields<'d>(d: &'d Descr, path: &str) -> Option<Vec<&'d Field>> {
    steps_fields(d, path).or_else(|| steps_fields(d, &total_column(d, path)?))
}

fn total_column(d: &Descr, path: &str) -> Option<String> {
    let (head, last) = path.rsplit_once('.')?;
    let column = last.strip_prefix("Total")?;
    path_is_collection(d, head).then(|| format!("{head}.{column}"))
}

const COLLECTION_ITEM: &str = "e67e2953-cebe-4d97-bb93-12b17e6384f8";

pub(crate) fn step_and_item(step: &str) -> (&str, Option<&str>) {
    step.strip_suffix(']')
        .and_then(|s| s.split_once('['))
        .filter(|(_, k)| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
        .map_or((step, None), |(name, k)| (name, Some(k)))
}

pub(crate) fn path_without_items(path: &str) -> String {
    let steps = path.split('.').map(|s| step_and_item(s).0);
    steps.collect::<Vec<_>>().join(".")
}

pub(crate) fn steps_fields<'d>(d: &'d Descr, path: &str) -> Option<Vec<&'d Field>> {
    let mut fields = Vec::new();
    let mut structure = "root".to_string();
    for step in path.split('.') {
        let (step, item) = step_and_item(step);
        let named = |st: &'d super::descr::Structure| {
            st.fields
                .iter()
                .find(|f| f.name.as_deref() == Some(step) || f.name_ru.as_deref() == Some(step))
        };
        let f = named(d.structure(&structure)?)
            .or_else(|| d.structure(&format!("{structure}.item")).and_then(named))?;
        structure = match &f.ty {
            FieldKind::Object(next) if item.is_some() => {
                let item = format!("{next}.item");
                d.structure(&item)?;
                item
            }
            FieldKind::Value(_) if item.is_some() => return None,
            FieldKind::Object(next) if d.structure(next).is_some() => next.clone(),
            FieldKind::Object(next) => format!("{next}.item"),
            FieldKind::Value(_) => String::new(),
        };
        fields.push(f);
    }
    Some(fields)
}

fn path_ids(d: &Descr, path: &str) -> Option<Vec<String>> {
    let mut ids: Vec<String> = Vec::new();
    for (f, step) in path_fields(d, path)?.iter().zip(path.split('.')) {
        ids.push(f.id.clone());
        if let (_, Some(k)) = step_and_item(step) {
            ids.push(format!("{k}:{COLLECTION_ITEM}"));
        }
    }
    if steps_fields(d, path).is_none() {
        let column = ids.pop()?;
        ids.push(format!("101000000:{}", column.strip_prefix("0:")?));
    }
    Some(ids)
}

fn path_names(d: &Descr, path: &str) -> Option<String> {
    let fields = path_fields(d, path)?;
    let mut names: Vec<String> = fields
        .iter()
        .zip(path.split('.'))
        .map(|(f, step)| {
            let (name, item) = step_and_item(step);
            let name = f.name.as_deref().unwrap_or(name);
            item.map_or_else(|| name.to_string(), |k| format!("{name}[{k}]"))
        })
        .collect();
    if steps_fields(d, path).is_none() {
        let last = names.pop()?;
        names.push(format!("Total{last}"));
    }
    Some(names.join("."))
}

fn path_type<'d>(d: &'d Descr, path: &str) -> Option<&'d super::descr::FieldType> {
    match &path_fields(d, path)?.last()?.ty {
        FieldKind::Value(t) => Some(t),
        FieldKind::Object(_) => None,
    }
}

pub(crate) fn described_path(
    cfg: &Configuration,
    d: &Descr,
    path: &str,
) -> Option<(Vec<String>, String, String)> {
    let ids = path_ids(d, path)?;
    let name = path_names(d, path)?.to_uppercase();
    let mut tdp = String::new();
    if let Some(t) = path_type(d, path) {
        write_tdp(&mut tdp, cfg, t, 2);
    }
    Some((ids, name, tdp))
}

pub(crate) fn is_value_path(d: &Descr, path: &str) -> bool {
    path_type(d, path).is_some()
}

pub(crate) fn cased_path(d: &Descr, path: &str) -> Option<String> {
    let mut structure = "root".to_string();
    let mut out: Vec<String> = Vec::new();
    for step in path.split('.') {
        let same = |n: &Option<String>| n.as_deref().is_some_and(|n| crate::names::same(n, step));
        let named = |st: &super::descr::Structure| -> Option<(String, String)> {
            let f = st
                .fields
                .iter()
                .find(|f| same(&f.name) || same(&f.name_ru))?;
            let name = if same(&f.name_ru) {
                &f.name_ru
            } else {
                &f.name
            };
            let next = match &f.ty {
                FieldKind::Object(next) if d.structure(next).is_some() => next.clone(),
                FieldKind::Object(next) => format!("{next}.item"),
                FieldKind::Value(_) => String::new(),
            };
            Some((name.clone()?, next))
        };
        let (name, next) = d
            .structure(&structure)
            .and_then(named)
            .or_else(|| d.structure(&format!("{structure}.item")).and_then(named))?;
        out.push(name);
        structure = next;
    }
    Some(out.join("."))
}

fn path_is_collection(d: &Descr, path: &str) -> bool {
    path_fields(d, path)
        .and_then(|f| f.last().copied())
        .is_some_and(|f| matches!(&f.ty, FieldKind::Object(p) if d.collection(p).is_some()))
}

struct ComposerPath {
    ids: Vec<String>,
    names: String,
    tdp: Option<String>,
    filter: bool,
    user_settings: bool,
    fields: bool,
}

const USER_SETTINGS_COLUMNS: [(&str, u32, &str); 7] = [
    ("Use", 10000, "<v8:Type>xs:boolean</v8:Type>"),
    ("SettingPicture", 10001, "picture"),
    (
        "Setting",
        10002,
        "<v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers>",
    ),
    (
        "ComparisonType",
        10003,
        "<v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionComparisonType</v8:Type>",
    ),
    ("ValuePicture", 10004, "picture"),
    ("Value", 10005, ""),
    ("EditInReportForm", 10006, "<v8:Type>xs:boolean</v8:Type>"),
];

const AVAILABLE_FIELD_COLUMNS: [(&str, &str, u32, &str); 2] = [
    ("FieldPicture", "КартинкаПоля", 10000, "picture"),
    (
        "Title",
        "Заголовок",
        10001,
        "<v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers>",
    ),
];

fn column_tdp(ty: &str, depth: usize) -> Option<String> {
    match ty {
        "" => None,
        "picture" => {
            let k = depth + 2;
            Some(format!(
                "<lf:tdp><v8:Type xmlns:d{k}p1=\"http://v8.1c.ru/8.1/data/ui\">d{k}p1:Picture</v8:Type></lf:tdp>"
            ))
        }
        t => Some(format!("<lf:tdp>{t}</lf:tdp>")),
    }
}

const FILTER_COLUMNS: [(&str, Option<&str>, u32, &str); 11] = [
    (
        "Use",
        Some("Использование"),
        10000,
        "<v8:Type>xs:boolean</v8:Type>",
    ),
    (
        "LeftValuePicture",
        Some("КартинкаЛевогоЗначения"),
        10001,
        "picture",
    ),
    (
        "LeftValue",
        Some("ЛевоеЗначение"),
        10002,
        "<v8:Type xmlns:dcscor=\"http://v8.1c.ru/8.1/data-composition-system/core\">dcscor:Field</v8:Type>",
    ),
    (
        "ComparisonType",
        Some("ВидСравнения"),
        10003,
        "<v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionComparisonType</v8:Type>",
    ),
    (
        "RightValuePicture",
        Some("КартинкаПравогоЗначения"),
        10004,
        "picture",
    ),
    ("RightValue", Some("ПравоеЗначение"), 10005, ""),
    (
        "Date",
        Some("Дата"),
        10006,
        "<v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers>",
    ),
    (
        "GroupType",
        Some("ТипГруппы"),
        10007,
        "<v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionFilterItemsGroupType</v8:Type>",
    ),
    (
        "Application",
        Some("Применение"),
        10008,
        "<v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionFilterApplicationType</v8:Type>",
    ),
    (
        "ViewMode",
        Some("РежимОтображения"),
        10009,
        "<v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:DataCompositionSettingsItemViewMode</v8:Type>",
    ),
    (
        "Presentation",
        Some("Представление"),
        10010,
        "<v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers>",
    ),
];

pub(crate) fn filter_column_name(n: u32) -> Option<&'static str> {
    FILTER_COLUMNS
        .iter()
        .find(|(_, _, k, _)| *k == n)
        .map(|(en, _, _, _)| *en)
}

pub(crate) fn filter_column_title_key(prop_name: &str) -> Option<&'static str> {
    let (head, column) = prop_name.rsplit_once('.')?;
    if !(head.ends_with(".SETTINGSCOMPOSER.SETTINGS.FILTER")
        || head.ends_with(".SETTINGSCOMPOSER.FIXEDSETTINGS.FILTER"))
    {
        return None;
    }
    let (en, _, _, _) = FILTER_COLUMNS
        .iter()
        .find(|(en, _, _, _)| en.eq_ignore_ascii_case(column))?;
    Some(match *en {
        "Use" => "dcsui:IDS_COLUMN_USE_DESC",
        "LeftValuePicture" => "dcscore:IDS_COLUMN_LEFT_VALUE_PICTURE_DESC",
        "LeftValue" => "mngbase:IDS_DCS_LOGFORM_COLUMNSGROUP_TITLE_FIELD",
        "ComparisonType" => "dcscore:IDS_COLUMN_COMPARE_KINDS_DESC",
        "RightValuePicture" => "dcscore:IDS_COLUMN_RIGHT_VALUE_PICTURE_DESC",
        "RightValue" => "dcscore:IDS_COLUMN_RIGHT_VALUE_DESC",
        "Date" => "dcscore:IDS_COLUMN_VALUE_DATE_DESC",
        "GroupType" => "dcscore:IDS_COLUMN_GROUP_TYPE_DESC",
        "Application" => "dcscore:IDS_COLUMN_APPLICATION_DESC",
        "ViewMode" => "dcscore:IDS_COLUMN_VIEW_MODE_DESC",
        _ => "dcscore:IDS_COLUMN_PRESENTATION_DESC",
    })
}

fn composer_path(d: &Descr, path: &str, depth: usize) -> Option<ComposerPath> {
    use crate::names::same;
    let steps: Vec<&str> = path.split('.').collect();
    let at = steps
        .iter()
        .position(|s| same(s, "SettingsComposer") || same(s, "КомпоновщикНастроек"))?;
    let head = steps.get(..=at)?.join(".");
    let mut ids = path_ids(d, &head)?;
    if ids.last().map(String::as_str) != Some(super::descr::REPORT_COMPOSER) {
        return None;
    }
    let mut names = path_names(d, &head)?;
    let rest = steps.get(at + 1..)?;
    let first = *rest.first()?;
    if same(first, "UserSettings") || same(first, "ПользовательскиеНастройки")
    {
        ids.push("1".to_string());
        names.push_str(".UserSettings");
        let tdp = match rest.get(1..)? {
            [] => Some(
                "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:UserSettings</v8:Type></lf:tdp>"
                    .to_string(),
            ),
            [column] => {
                let (en, n, ty) = (USER_SETTINGS_COLUMNS.iter()).find(|(en, _, _)| same(column, en))?;
                ids.push(n.to_string());
                names.push('.');
                names.push_str(en);
                column_tdp(ty, depth)
            }
            _ => return None,
        };
        return Some(ComposerPath {
            ids,
            names,
            tdp,
            filter: false,
            user_settings: rest.len() == 1,
            fields: false,
        });
    }
    let settings = match first {
        s if same(s, "Settings") || same(s, "Настройки") => ("0", "Settings"),
        s if same(s, "FixedSettings") || same(s, "ФиксированныеНастройки") => {
            ("2", "FixedSettings")
        }
        _ => return None,
    };
    let part = *rest.get(1)?;
    if !(same(part, "Filter") || same(part, "Отбор")) {
        return None;
    }
    ids.push(settings.0.to_string());
    ids.push("1".to_string());
    names.push_str(&format!(".{}.Filter", settings.1));
    match rest.get(2..)? {
        [] => Some(ComposerPath {
            ids,
            names,
            tdp: Some(
                "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:Filter</v8:Type></lf:tdp>"
                    .to_string(),
            ),
            filter: true,
            user_settings: false,
            fields: false,
        }),
        [fields, column @ ..]
            if same(fields, "FilterAvailableFields") || same(fields, "ДоступныеПоляОтбора") =>
        {
            ids.push("0".to_string());
            names.push_str(".FilterAvailableFields");
            let tdp = match column {
                [] => Some(
                    "<lf:tdp><v8:Type xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\">dcsset:AvailableFields</v8:Type></lf:tdp>"
                        .to_string(),
                ),
                [column] => {
                    let (en, _, n, ty) = AVAILABLE_FIELD_COLUMNS
                        .iter()
                        .find(|(en, ru, _, _)| same(column, en) || same(column, ru))?;
                    ids.push(n.to_string());
                    names.push('.');
                    names.push_str(en);
                    column_tdp(ty, depth)
                }
                _ => return None,
            };
            Some(ComposerPath {
                ids,
                names,
                tdp,
                filter: false,
                user_settings: false,
                fields: column.is_empty(),
            })
        }
        [column] => {
            let (en, _, n, ty) = FILTER_COLUMNS
                .iter()
                .find(|(en, ru, _, _)| same(column, en) || ru.is_some_and(|r| same(column, r)))?;
            ids.push(n.to_string());
            names.push('.');
            names.push_str(en);
            let tdp = column_tdp(ty, depth);
            Some(ComposerPath {
                ids,
                names,
                tdp,
                filter: false,
                user_settings: false,
                fields: false,
            })
        }
        _ => None,
    }
}

fn filter_table_add_props(cx: &Ctx, name: &str) -> String {
    let mode = cx
        .prop(name, "ViewMode")
        .filter(|v| matches!(*v, "All" | "QuickAccess"))
        .unwrap_or("All");
    let detailed = cx
        .prop(name, "SettingsNamedItemDetailedRepresentation")
        .filter(|v| matches!(*v, "true" | "false"))
        .unwrap_or("false");
    format!(
        "<lf:addProps><lf:prop><lf:id>3</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xsi:type=\"dcsset:DataCompositionSettingsViewMode\">{mode}</lf:val></lf:prop><lf:prop><lf:id>4</lf:id><lf:val \
xsi:type=\"xs:boolean\">{detailed}</lf:val></lf:prop></lf:addProps>"
    )
}

fn user_settings_add_props(cx: &Ctx, name: &str) -> String {
    let props: String = [
        ("ViewMode", 3, "DataCompositionSettingsViewMode"),
        (
            "ComplexSettingsViewMode",
            21,
            "DataCompositionComplexSettingsViewMode",
        ),
    ]
    .into_iter()
    .filter_map(|(prop, id, ty)| {
        let v = cx.prop(name, prop)?;
        Some(format!(
            "<lf:prop><lf:id>{id}</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xsi:type=\"dcsset:{ty}\">{v}</lf:val></lf:prop>"
        ))
    })
    .collect();
    if props.is_empty() {
        return props;
    }
    format!("<lf:addProps>{props}</lf:addProps>")
}

fn excluded_of_user_settings(
    cfg: &Configuration,
    form: brace::Guid,
    text: &str,
    t: &super::sysform_dcs_dialogs::UserSettingsTable,
) -> Vec<String> {
    let stored = super::descr::stored_form(cfg, form).and_then(|s| {
        s.table_commands
            .iter()
            .find(|(id, _)| *id == i64::from(t.id))
            .map(|(_, set)| set.to_vec())
    });
    stored.unwrap_or_else(|| {
        table_xml_props(text)
            .into_iter()
            .filter(|x| x.name == t.name)
            .flat_map(|x| x.excluded)
            .filter_map(|n| {
                let known = FILTER_TABLE_COMMANDS.iter().find(|(c, _)| *c == n);
                if known.is_none() {
                    eprintln!(
                        "yellowcode: form {form}: table {}: the excluded command {n} is not known, its button is given",
                        t.name
                    );
                }
                known
            })
            .map(|(_, u)| (*u).to_string())
            .collect()
    })
}

pub(crate) fn filled_user_settings(
    cfg: &Configuration,
    form_id: &str,
) -> std::sync::Arc<Vec<String>> {
    static CACHE: super::descr::ConfigCache<String, std::sync::Arc<Vec<String>>> =
        super::descr::ConfigCache::new();
    CACHE.get_or_insert_with(cfg, form_id.to_string(), || {
        std::sync::Arc::new(read_filled_user_settings(cfg, form_id).unwrap_or_default())
    })
}

fn read_filled_user_settings(cfg: &Configuration, form_id: &str) -> Option<Vec<String>> {
    if super::pform::is_platform(form_id)
        || super::generated::of_urn(cfg, form_id).is_some()
        || super::session::window_interface(cfg) == "Версия8_5"
    {
        return None;
    }
    let (id, _, _) = locate(cfg, form_id).ok()?;
    let desc = form_desc(cfg, id)?;
    let text = super::descr::form_xml_arc(cfg, id)?;
    if !text.contains("UserSettings") && !text.contains("ПользовательскиеНастройки")
    {
        return None;
    }
    let props = item_props(&text);
    let descr = descr_of(cfg, form_id).ok()?;
    let mut tables = Vec::new();
    user_settings_tables(&descr, &desc.items, &props, &mut tables);
    Some(tables.into_iter().map(|t| t.name).collect())
}

fn user_settings_tables(
    descr: &Descr,
    items: &[Item],
    props: &std::collections::HashMap<String, Vec<(String, String)>>,
    out: &mut Vec<super::sysform_dcs_dialogs::UserSettingsTable>,
) {
    for it in items {
        let filled = props
            .get(&it.name)
            .is_some_and(|p| p.iter().any(|(t, v)| t == "Autofill" && v == "true"));
        if matches!(it.kind, ItemKind::Table)
            && filled
            && it.children.is_empty()
            && !it.parts.iter().any(|p| {
                matches!(p.kind, ItemKind::ContextMenu | ItemKind::AutoCommandBar)
                    && p.props.autofill == Some(false)
            })
            && let Some(c) = it
                .props
                .data_path
                .as_deref()
                .and_then(|p| composer_path(descr, p, 0))
                .filter(|c| c.user_settings)
        {
            out.push(super::sysform_dcs_dialogs::UserSettingsTable {
                name: it.name.clone(),
                id: it.id,
                ids: c.ids,
                path: c.names.to_uppercase(),
            });
        }
        user_settings_tables(descr, &it.children, props, out);
    }
}

const SPREADSHEET: &str = "e603103e-a318-4edc-a014-b1c6cf94d49f";

const TEXT_DOCUMENT: &str = "ebf766b1-f32c-11d3-9851-008048da1252";

fn write_tdp(out: &mut String, cfg: &Configuration, t: &super::descr::FieldType, depth: usize) {
    use super::descr::{BOOLEAN, DATE, NUMBER, STRING};
    let mixed_any_ref = t.type_set.as_deref() == Some("cfg:AnyRef")
        && t.ids.iter().any(|id| {
            matches!(
                id.as_str(),
                STRING | NUMBER | BOOLEAN | DATE | super::descr::UUID
            )
        });
    if let Some(ts) = &t.type_set
        && !mixed_any_ref
    {
        out.push_str("<lf:tdp>");
        leaf(out, "v8:TypeSet", &[], ts);
        out.push_str("</lf:tdp>");
        return;
    }
    if super::descr::is_chart(t) {
        let n = depth + 2;
        out.push_str(&format!(
            "<lf:tdp><v8:Type xmlns:d{n}p1=\"http://v8.1c.ru/8.2/data/chart\">d{n}p1:Chart</v8:Type></lf:tdp>"
        ));
        return;
    }
    if super::descr::is_planner(t) {
        out.push_str(
            "<lf:tdp><v8:Type xmlns:pl=\"http://v8.1c.ru/8.3/data/planner\">pl:Planner</v8:Type></lf:tdp>",
        );
        return;
    }
    let mut types = String::new();
    for id in &t.ids {
        let name = match id.as_str() {
            STRING => "xs:string".to_string(),
            NUMBER => "xs:decimal".to_string(),
            BOOLEAN => "xs:boolean".to_string(),
            DATE => "xs:dateTime".to_string(),
            super::descr::STANDARD_PERIOD => "v8:StandardPeriod".to_string(),
            super::descr::DCS_AVAILABLE_FIELDS => {
                leaf(
                    &mut types,
                    "v8:Type",
                    &[(
                        "xmlns:dcsset",
                        "http://v8.1c.ru/8.1/data-composition-system/settings",
                    )],
                    "dcsset:AvailableFields",
                );
                continue;
            }
            super::descr::DCS_FIELD => {
                leaf(
                    &mut types,
                    "v8:Type",
                    &[(
                        "xmlns:dcscor",
                        "http://v8.1c.ru/8.1/data-composition-system/core",
                    )],
                    "dcscor:Field",
                );
                continue;
            }
            super::descr::VALUE_LIST => "v8:ValueListType".to_string(),
            super::descr::UUID => "v8:UUID".to_string(),
            super::descr::TYPE_DESCRIPTION => "v8:TypeDescription".to_string(),
            super::descr::PICTURE => {
                let n = depth + 2;
                leaf(
                    &mut types,
                    "v8:Type",
                    &[(&format!("xmlns:d{n}p1"), "http://v8.1c.ru/8.1/data/ui")],
                    &format!("d{n}p1:Picture"),
                );
                continue;
            }
            SPREADSHEET => {
                leaf(
                    &mut types,
                    "v8:Type",
                    &[("xmlns:mxl", "http://v8.1c.ru/8.2/data/spreadsheet")],
                    "mxl:SpreadsheetDocument",
                );
                continue;
            }
            TEXT_DOCUMENT => {
                let n = depth + 2;
                leaf(
                    &mut types,
                    "v8:Type",
                    &[(&format!("xmlns:d{n}p1"), super::query::TEXT_DOCUMENT_NS)],
                    &format!("d{n}p1:TextDocument"),
                );
                continue;
            }
            super::descr::RECORD_TYPE => {
                let n = depth + 2;
                leaf(
                    &mut types,
                    "v8:Type",
                    &[(
                        &format!("xmlns:d{n}p1"),
                        "http://v8.1c.ru/8.1/data/enterprise",
                    )],
                    &format!("d{n}p1:AccumulationRecordType"),
                );
                continue;
            }
            super::descr::ACCOUNT_TYPE => {
                let n = depth + 2;
                leaf(
                    &mut types,
                    "v8:Type",
                    &[(
                        &format!("xmlns:d{n}p1"),
                        "http://v8.1c.ru/8.1/data/enterprise",
                    )],
                    &format!("d{n}p1:AccountType"),
                );
                continue;
            }
            other => {
                if mixed_any_ref {
                    continue;
                }
                match super::call::ref_type_name(cfg, other) {
                    Some(n) => {
                        let (word, name) = n.split_once('.').unwrap_or(("", ""));
                        let en = match word {
                            "СправочникСсылка" => "CatalogRef",
                            "ДокументСсылка" => "DocumentRef",
                            "ПеречислениеСсылка" => "EnumRef",
                            "ПланВидовХарактеристикСсылка" => {
                                "ChartOfCharacteristicTypesRef"
                            }
                            "ПланОбменаСсылка" => "ExchangePlanRef",
                            "ПланСчетовСсылка" => "ChartOfAccountsRef",
                            _ => return,
                        };
                        format!("cfg:{en}.{name}")
                    }
                    None => return,
                }
            }
        };
        leaf(&mut types, "v8:Type", &[], &name);
    }
    if mixed_any_ref {
        leaf(&mut types, "v8:TypeSet", &[], "cfg:AnyRef");
    }
    if types.is_empty() {
        return;
    }
    out.push_str("<lf:tdp>");
    out.push_str(&types);
    if t.ids.iter().any(|i| i == NUMBER)
        && let Some((digits, fraction, nonnegative)) = t.number
    {
        out.push_str(&format!(
            "<v8:NumberQualifiers><v8:Digits>{digits}</v8:Digits><v8:FractionDigits>{fraction}</v8:FractionDigits>\
<v8:AllowedSign>{}</v8:AllowedSign></v8:NumberQualifiers>",
            if nonnegative { "Nonnegative" } else { "Any" }
        ));
    }
    if t.ids.iter().any(|i| i == STRING) {
        out.push_str(&format!(
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{}</v8:AllowedLength></v8:StringQualifiers>",
            t.length.unwrap_or(0),
            if t.fixed_length { "Fixed" } else { "Variable" }
        ));
    }
    if t.ids.iter().any(|i| i == DATE) {
        let f = match t.date {
            Some(md_model::DateFractions::Date) => "Date",
            Some(md_model::DateFractions::Time) => "Time",
            _ => "DateTime",
        };
        out.push_str(&format!(
            "<v8:DateQualifiers><v8:DateFractions>{f}</v8:DateFractions></v8:DateQualifiers>"
        ));
    }
    out.push_str("</lf:tdp>");
}

pub(super) fn expand_defined_types(
    cfg: &Configuration,
    t: &md_model::TypeDescription,
) -> md_model::TypeDescription {
    let mut out = md_model::TypeDescription {
        types: Vec::new(),
        number: t.number,
        string: t.string,
        date: t.date,
        binary: t.binary,
    };
    let mut seen: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut stack: Vec<md_model::TypeRef> = t.types.iter().rev().cloned().collect();
    while let Some(r) = stack.pop() {
        let defined = r
            .name
            .fixed_local(md_model::FixedNamespace::Cfg)
            .and_then(|s| s.strip_prefix("DefinedType."))
            .and_then(|name| {
                let obj = r
                    .type_id
                    .and_then(|id| cfg.generated_type(id))
                    .map(|g| g.object)
                    .filter(|o| o.kind == MdKind::DefinedType)
                    .or_else(|| cfg.find(MdKind::DefinedType, name))?;
                match obj.prop("Type") {
                    Some(md_model::Value::Type(inner)) if !inner.types.is_empty() => Some(inner),
                    _ => None,
                }
            });
        let qname = r.name.to_string();
        if let Some(inner) = defined
            && seen.insert(qname)
        {
            out.number = out.number.or(inner.number);
            out.string = out.string.or(inner.string);
            out.date = out.date.or(inner.date);
            out.binary = out.binary.or(inner.binary);
            for tr in inner.types.iter().rev() {
                stack.push(tr.clone());
            }
            continue;
        }
        if !out.types.iter().any(|x| x.name == r.name && x.set == r.set) {
            out.types.push(r);
        }
    }
    out
}

fn md_tdp(cfg: &Configuration, t: &md_model::TypeDescription) -> String {
    let t = expand_defined_types(cfg, t);
    let mut out = String::from("<lf:tdp>");
    for r in &t.types {
        let tag = if r.set { "v8:TypeSet" } else { "v8:Type" };
        leaf(&mut out, tag, &[], &r.name.to_string());
    }
    if let Some(n) = t.number {
        out.push_str(&format!(
            "<v8:NumberQualifiers><v8:Digits>{}</v8:Digits><v8:FractionDigits>{}</v8:FractionDigits>\
<v8:AllowedSign>{}</v8:AllowedSign></v8:NumberQualifiers>",
            n.digits,
            n.fraction,
            if n.nonnegative { "Nonnegative" } else { "Any" }
        ));
    }
    if let Some(q) = t.string {
        out.push_str(&format!(
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>{}</v8:AllowedLength></v8:StringQualifiers>",
            q.length,
            if q.fixed { "Fixed" } else { "Variable" }
        ));
    }
    if let Some(d) = t.date {
        let f = match d {
            md_model::DateFractions::Date => "Date",
            md_model::DateFractions::Time => "Time",
            _ => "DateTime",
        };
        out.push_str(&format!(
            "<v8:DateQualifiers><v8:DateFractions>{f}</v8:DateFractions></v8:DateQualifiers>"
        ));
    }
    out.push_str("</lf:tdp>");
    out
}

fn stored_number(map: &[(String, u32)], other: Option<&str>, name: &str) -> Option<u32> {
    let same = crate::names::same;
    (map.iter())
        .find(|(n, _)| same(n, name))
        .or_else(|| (map.iter()).find(|(n, _)| other.is_some_and(|o| same(n, o))))
        .map(|(_, id)| *id)
}

fn list_column(cx: &Ctx, path: &str) -> Option<(Vec<String>, String, String)> {
    let (list, field) = path.split_once('.')?;
    let root = cx.descr.structure("root")?;
    let list_id = root
        .fields
        .iter()
        .find(|f| f.name.as_deref() == Some(list))?
        .id
        .clone();
    if let Some((_, columns)) = cx.manual.iter().find(|(n, _)| n == list) {
        let ru_standard = match field {
            "Code" => Some("Код"),
            "Description" => Some("Наименование"),
            "Ref" => Some("Ссылка"),
            "DeletionMark" => Some("ПометкаУдаления"),
            "Parent" => Some("Родитель"),
            "Owner" => Some("Владелец"),
            "IsFolder" => Some("ЭтоГруппа"),
            "Predefined" => Some("Предопределенный"),
            "Date" => Some("Дата"),
            "Number" => Some("Номер"),
            "Posted" => Some("Проведен"),
            "Period" => Some("Период"),
            "Recorder" => Some("Регистратор"),
            "LineNumber" => Some("НомерСтроки"),
            "Active" => Some("Активность"),
            "Completed" => Some("Завершен"),
            "HeadTask" => Some("ВедущаяЗадача"),
            "Started" => Some("Стартован"),
            _ => None,
        };
        let found = columns
            .iter()
            .find(|(a, _, _)| a == field || ru_standard.is_some_and(|ru| a == ru));
        let journal = cx.lists.iter().any(|(n, m)| {
            n == list
                && (m.starts_with("DocumentJournal.")
                    || m.starts_with("Document.")
                    || m.starts_with("InformationRegister.")
                    || m.starts_with("AccumulationRegister.")
                    || m.starts_with("BusinessProcess.")
                    || m.starts_with("Task."))
        });
        match found {
            Some((_, tdp, id)) => {
                return Some((
                    vec![list_id, id.to_string()],
                    tdp.clone(),
                    format!("{list}.{field}"),
                ));
            }
            None if journal || field.contains('.') => {}
            None => return None,
        }
    }
    let (_, main) = cx.lists.iter().find(|(n, _)| n == list)?;
    let t = super::dlist::main_table(cx.cfg, main).ok()?;
    if let Some((head, rest)) = field.split_once('.') {
        let reference = |n: &str| matches!(n, "Ref" | "Ссылка");
        let object =
            if reference(head) && matches!(t.object.kind, MdKind::Catalog | MdKind::Document) {
                t.object
            } else {
                let (_, tdp, _) = list_column(cx, &format!("{list}.{head}"))?;
                let mut types = tdp.split("<v8:Type>cfg:").skip(1);
                let one = types.next()?.split('<').next()?;
                if types.next().is_some() || tdp.matches("<v8:Type>").count() != 1 {
                    return None;
                }
                object_named(cx.cfg, one)?
            };
        let steps: Vec<&str> = rest.split('.').collect();
        let (_, tdp) = attribute_steps(cx, object, &steps)?;
        let map = super::descr::stored_field_map(cx.cfg, cx.form, list).ok()??;
        let same = |a: &str, b: &str| crate::names::same(a, b) || reference(a) && reference(b);
        let parts: Vec<&str> = field.split('.').collect();
        let mut ids = vec![list_id];
        for n in 1..=parts.len() {
            let path = parts.get(..n)?;
            let (_, id) = map.iter().find(|(name, _)| {
                let of: Vec<&str> = name.split('.').collect();
                of.len() == n && of.iter().zip(path).all(|(a, b)| same(a, b))
            })?;
            ids.push(id.to_string());
        }
        return Some((ids, tdp, path.to_string()));
    }
    let f = t.fields.iter().find(|f| {
        f.en == Some(field)
            || f.ru == field
            || (f.en.is_none()
                && (field
                    .strip_suffix("Dr")
                    .is_some_and(|b| f.ru.strip_suffix("Дт") == Some(b))
                    || field
                        .strip_suffix("Cr")
                        .is_some_and(|b| f.ru.strip_suffix("Кт") == Some(b))))
    });
    let mapped = || -> Option<u32> {
        let map = super::descr::stored_field_map(cx.cfg, cx.form, list).ok()??;
        stored_number(&map, super::dlist::standard_pair(&t, field), field)
    };
    let of_map;
    let f = match f {
        Some(f) => f,
        None => {
            let (en, ru) = (t.standard.iter()).find(|(en, ru)| *en == field || *ru == field)?;
            of_map = super::dlist::ListField {
                id: mapped()?,
                en: Some(en),
                ru: ru.to_string(),
                always: false,
            };
            &of_map
        }
    };
    let o = t.object;
    let len = |prop: &str| match o.prop(prop) {
        Some(md_model::Value::Text(v)) => v.trim().parse::<u32>().ok(),
        _ => None,
    };
    let string = |l: u32| {
        format!(
            "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>{l}</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>"
        )
    };
    let tdp = match f.en {
        Some("Code") if matches!(o.prop("CodeType"), Some(md_model::Value::Text(t)) if t == "Number") => {
            format!(
                "<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>{}</v8:Digits>\
<v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Nonnegative</v8:AllowedSign></v8:NumberQualifiers></lf:tdp>",
                len("CodeLength")?
            )
        }
        Some("Code") => string(len("CodeLength")?),
        Some("Description") => string(len("DescriptionLength")?),
        Some("Date")
            if matches!(
                o.kind,
                MdKind::Document
                    | MdKind::DocumentJournal
                    | MdKind::Task
                    | MdKind::BusinessProcess
            ) =>
        {
            "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></lf:tdp>".to_string()
        }
        Some("Number") if o.kind == MdKind::Document => string(len("NumberLength")?),
        Some("Number") if matches!(o.kind, MdKind::Task | MdKind::BusinessProcess) => {
            let n = len("NumberLength").unwrap_or(9);
            if matches!(o.prop("NumberType"), Some(md_model::Value::Text(t)) if t == "Number") {
                format!(
                    "<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>{n}</v8:Digits>\
<v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Nonnegative</v8:AllowedSign></v8:NumberQualifiers></lf:tdp>"
                )
            } else if matches!(o.prop("NumberAllowedLength"), Some(md_model::Value::Text(t)) if t == "Fixed") {
                format!(
                    "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>{n}</v8:Length>\
<v8:AllowedLength>Fixed</v8:AllowedLength></v8:StringQualifiers></lf:tdp>"
                )
            } else {
                string(n)
            }
        }
        Some("Executed") if o.kind == MdKind::Task => {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("Completed" | "Started") if o.kind == MdKind::BusinessProcess => {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("HeadTask") if o.kind == MdKind::BusinessProcess => {
            let task = cx.cfg.objects.iter().find(|x| {
                x.kind == MdKind::Task
                    && super::generated::task_business_processes(cx.cfg, x)
                        .iter()
                        .any(|b| b.id == o.id)
            })?;
            format!("<lf:tdp><v8:Type>cfg:TaskRef.{}</v8:Type></lf:tdp>", task.name)
        }
        Some("BusinessProcess") if o.kind == MdKind::Task => {
            let mut out = String::from("<lf:tdp>");
            for bp in super::generated::task_business_processes(cx.cfg, o) {
                leaf(
                    &mut out,
                    "v8:Type",
                    &[],
                    &format!("cfg:BusinessProcessRef.{}", bp.name),
                );
            }
            out.push_str("</lf:tdp>");
            out
        }
        Some("RoutePoint") if o.kind == MdKind::Task => {
            let mut out = String::from("<lf:tdp>");
            for bp in super::generated::task_business_processes(cx.cfg, o) {
                leaf(
                    &mut out,
                    "v8:Type",
                    &[],
                    &format!("cfg:BusinessProcessRoutePointRef.{}", bp.name),
                );
            }
            out.push_str("</lf:tdp>");
            out
        }
        Some("Number") if o.kind == MdKind::DocumentJournal => {
            let max_len = super::dlist::journal_documents(cx.cfg, o)
                .into_iter()
                .filter_map(|d| match d.prop("NumberLength") {
                    Some(md_model::Value::Text(v)) => v.trim().parse::<u32>().ok(),
                    _ => None,
                })
                .max()
                .unwrap_or(9);
            string(max_len)
        }
        Some("Type") if o.kind == MdKind::DocumentJournal => {
            "<lf:tdp><v8:Type>v8:Type</v8:Type></lf:tdp>".to_string()
        }
        Some("Type") if o.kind == MdKind::ChartOfAccounts => {
            "<lf:tdp><v8:Type xmlns:d5p1=\"http://v8.1c.ru/8.1/data/enterprise\">d5p1:AccountType</v8:Type></lf:tdp>".to_string()
        }
        Some("OffBalance") if o.kind == MdKind::ChartOfAccounts => {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("Order") if o.kind == MdKind::ChartOfAccounts => string(len("OrderLength")?),
        Some("Posted" | "DeletionMark")
            if matches!(
                o.kind,
                MdKind::Document
                    | MdKind::DocumentJournal
                    | MdKind::Task
                    | MdKind::BusinessProcess
            ) =>
        {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("DeletionMark" | "Predefined")
            if matches!(o.kind, MdKind::Catalog | MdKind::ChartOfAccounts) =>
        {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("PredefinedDataName")
            if matches!(o.kind, MdKind::Catalog | MdKind::ChartOfAccounts) =>
        {
            string(256)
        }
        Some("IsFolder")
            if matches!(
                o.kind,
                MdKind::Catalog | MdKind::ChartOfCharacteristicTypes
            ) =>
        {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("Parent") if o.kind == MdKind::Catalog => {
            format!("<lf:tdp><v8:Type>cfg:CatalogRef.{}</v8:Type></lf:tdp>", o.name)
        }
        Some("Parent" | "Ref") if o.kind == MdKind::ChartOfAccounts => {
            format!(
                "<lf:tdp><v8:Type>cfg:ChartOfAccountsRef.{}</v8:Type></lf:tdp>",
                o.name
            )
        }
        Some("Ref") if o.kind == MdKind::FilterCriterion => {
            let mut out = String::from("<lf:tdp>");
            for d in super::dlist::criterion_documents(cx.cfg, o) {
                leaf(&mut out, "v8:Type", &[], &format!("cfg:DocumentRef.{}", d.name));
            }
            out.push_str("</lf:tdp>");
            out
        }
        Some("Ref") if o.kind == MdKind::DocumentJournal => {
            let mut docs = super::dlist::journal_documents(cx.cfg, o);
            docs.sort_by_key(|d| super::dlist::generated(d, "Ref").unwrap_or_default());
            let mut out = String::from("<lf:tdp>");
            for d in docs {
                leaf(&mut out, "v8:Type", &[], &format!("cfg:DocumentRef.{}", d.name));
            }
            out.push_str("</lf:tdp>");
            out
        }
        Some("Period") if o.kind == MdKind::InformationRegister => {
            let frac = match o.prop("InformationRegisterPeriodicity") {
                Some(md_model::Value::Text(p)) if p == "Second" => "DateTime",
                _ => "Date",
            };
            format!(
                "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers>\
<v8:DateFractions>{frac}</v8:DateFractions></v8:DateQualifiers></lf:tdp>"
            )
        }
        Some("Period")
            if matches!(
                o.kind,
                MdKind::AccumulationRegister | MdKind::AccountingRegister
            ) =>
        {
            "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></lf:tdp>".to_string()
        }
        Some("PeriodAdjustment") if o.kind == MdKind::AccountingRegister => {
            let digits = len("PeriodAdjustmentLength").unwrap_or(1).max(1);
            format!(
                "<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>{digits}</v8:Digits>\
<v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Nonnegative</v8:AllowedSign></v8:NumberQualifiers></lf:tdp>"
            )
        }
        Some("Recorder")
            if matches!(
                o.kind,
                MdKind::AccumulationRegister
                    | MdKind::AccountingRegister
                    | MdKind::InformationRegister
            ) =>
        {
            let prefix = o.kind.as_str();
            let mut recs: Vec<(String, &str)> = cx
                .cfg
                .objects
                .iter()
                .filter(|d| d.kind == MdKind::Document)
                .filter(|d| match d.prop("RegisterRecords") {
                    Some(md_model::Value::RefList(l)) => l
                        .iter()
                        .any(|r| r.id == Some(o.id) || r.name == format!("{prefix}.{}", o.name)),
                    _ => false,
                })
                .filter_map(|d| {
                    super::dlist::generated(d, "Ref").map(|id| (id, d.name.as_str()))
                })
                .collect();
            recs.sort_by(|a, b| a.0.cmp(&b.0));
            let mut out = String::from("<lf:tdp>");
            for (_, name) in recs {
                leaf(&mut out, "v8:Type", &[], &format!("cfg:DocumentRef.{name}"));
            }
            out.push_str("</lf:tdp>");
            out
        }
        Some("LineNumber")
            if matches!(
                o.kind,
                MdKind::AccumulationRegister
                    | MdKind::AccountingRegister
                    | MdKind::InformationRegister
            ) =>
        {
            "<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>9</v8:Digits>\
<v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Nonnegative</v8:AllowedSign>\
</v8:NumberQualifiers></lf:tdp>"
                .to_string()
        }
        Some("Active")
            if matches!(
                o.kind,
                MdKind::AccumulationRegister
                    | MdKind::AccountingRegister
                    | MdKind::InformationRegister
            ) =>
        {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("Account" | "AccountDr" | "AccountCr") if o.kind == MdKind::AccountingRegister => {
            let coa = super::generated::accnt_chart_of_accounts(cx.cfg, o)?;
            format!(
                "<lf:tdp><v8:Type>cfg:ChartOfAccountsRef.{}</v8:Type></lf:tdp>",
                coa.name
            )
        }
        Some(s) if o.kind == MdKind::AccountingRegister && s.starts_with("ExtDimensionType") => {
            let coct = super::generated::accnt_ext_dim_types_coct(cx.cfg, o)?;
            format!(
                "<lf:tdp><v8:Type>cfg:ChartOfCharacteristicTypesRef.{}</v8:Type></lf:tdp>",
                coct.name
            )
        }
        Some(s) if o.kind == MdKind::AccountingRegister && s.starts_with("ExtDimension") => {
            let coct = super::generated::accnt_ext_dim_types_coct(cx.cfg, o)?;
            format!(
                "<lf:tdp><v8:TypeSet>cfg:Characteristic.{}</v8:TypeSet></lf:tdp>",
                coct.name
            )
        }
        Some("RecordType") if o.kind == MdKind::AccountingRegister => {
            "<lf:tdp><v8:Type xmlns:d5p1=\"http://v8.1c.ru/8.1/data/enterprise\">d5p1:AccountingRecordType</v8:Type></lf:tdp>".to_string()
        }
        Some("RecordType") if o.kind == MdKind::AccumulationRegister => {
            "<lf:tdp><v8:Type xmlns:d5p1=\"http://v8.1c.ru/8.1/data/enterprise\">d5p1:AccumulationRecordType</v8:Type></lf:tdp>".to_string()
        }
        Some("ValueType") if o.kind == MdKind::ChartOfCharacteristicTypes => {
            "<lf:tdp><v8:Type>v8:TypeDescription</v8:Type></lf:tdp>".to_string()
        }
        Some("Owner") if o.kind == MdKind::Catalog => match o.prop("Owners") {
            Some(md_model::Value::RefList(list)) if list.len() == 1 => {
                let (kind, name) = list[0].name.split_once('.')?;
                format!("<lf:tdp><v8:Type>cfg:{kind}Ref.{name}</v8:Type></lf:tdp>")
            }
            _ => return None,
        },
        Some("Ref") if o.kind == MdKind::Catalog => {
            format!("<lf:tdp><v8:Type>cfg:CatalogRef.{}</v8:Type></lf:tdp>", o.name)
        }
        Some("Ref") if o.kind == MdKind::Document => {
            format!("<lf:tdp><v8:Type>cfg:DocumentRef.{}</v8:Type></lf:tdp>", o.name)
        }
        Some("Ref") if o.kind == MdKind::BusinessProcess => {
            format!(
                "<lf:tdp><v8:Type>cfg:BusinessProcessRef.{}</v8:Type></lf:tdp>",
                o.name
            )
        }
        Some("Ref") if o.kind == MdKind::Task => {
            format!("<lf:tdp><v8:Type>cfg:TaskRef.{}</v8:Type></lf:tdp>", o.name)
        }
        Some(_) => return None,
        None if o.kind == MdKind::DocumentJournal => {
            md_tdp(cx.cfg, &super::dlist::journal_column_type(cx.cfg, o, &f.ru)?)
        }
        None if matches!(
            o.kind,
            MdKind::InformationRegister | MdKind::AccumulationRegister
        ) =>
        {
            let child = o.children.iter().find(|c| {
                matches!(
                    c.tag,
                    md_model::ChildTag::Dimension
                        | md_model::ChildTag::Resource
                        | md_model::ChildTag::Attribute
                ) && c.name == f.ru
            })?;
            md_tdp(cx.cfg, child.type_desc()?)
        }
        None if o.kind == MdKind::AccountingRegister => {
            let corr = matches!(o.prop("Correspondence"), Some(md_model::Value::Bool(true)));
            let child = o.children.iter().find(|c| {
                if !matches!(
                    c.tag,
                    md_model::ChildTag::Dimension
                        | md_model::ChildTag::Resource
                        | md_model::ChildTag::Attribute
                ) {
                    return false;
                }
                if c.name == f.ru {
                    return true;
                }
                if corr
                    && matches!(
                        c.tag,
                        md_model::ChildTag::Dimension | md_model::ChildTag::Resource
                    )
                    && !matches!(c.prop("Balance"), Some(md_model::Value::Bool(true)))
                {
                    return f.ru.strip_suffix("Дт") == Some(c.name.as_str())
                        || f.ru.strip_suffix("Кт") == Some(c.name.as_str());
                }
                false
            });
            if let Some(child) = child {
                let mut tdp = md_tdp(cx.cfg, child.type_desc()?);
                let has_flag = matches!(
                    child.prop("AccountingFlag"),
                    Some(md_model::Value::Ref(r)) if r.id.is_some() || !r.name.is_empty()
                );
                if has_flag
                    && matches!(
                        child.tag,
                        md_model::ChildTag::Dimension | md_model::ChildTag::Resource
                    )
                    && !tdp.contains("v8:Null")
                    && let Some(pos) = tdp.rfind("</lf:tdp>")
                {
                    tdp.insert_str(pos, "<v8:Type>v8:Null</v8:Type>");
                }
                tdp
            } else {
                let ca = super::generated::catalog_common_attr(cx.cfg, o, &f.ru)?;
                md_tdp(cx.cfg, super::generated::md_type_desc(ca)?)
            }
        }
        None if o.kind == MdKind::ChartOfAccounts
            && o.children
                .iter()
                .any(|c| c.tag == md_model::ChildTag::AccountingFlag && c.name == f.ru) =>
        {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        None => {
            let td = o
                .children
                .iter()
                .find(|c| {
                    matches!(
                        c.tag,
                        md_model::ChildTag::Attribute | md_model::ChildTag::AddressingAttribute
                    ) && c.name == f.ru
                })
                .and_then(|a| a.type_desc())
                .or_else(|| {
                    super::generated::catalog_common_attr(cx.cfg, o, &f.ru)
                        .and_then(super::generated::md_type_desc)
                })?;
            md_tdp(cx.cfg, td)
        }
    };
    let name = format!("{list}.{}", f.en.unwrap_or(&f.ru));
    let id = cx
        .list_fields
        .iter()
        .find(|(n, _)| n == list)
        .and_then(|(_, fs)| fs.iter().find(|x| x.en == f.en && x.ru == f.ru))
        .map(|x| x.id);
    let id = match id {
        Some(id) => id,
        None if matches!(
            super::descr::stored_field_map(cx.cfg, cx.form, list),
            Ok(Some(_))
        ) =>
        {
            mapped()?
        }
        None => f.id,
    };
    Some((vec![list_id, id.to_string()], tdp, name))
}

fn list_row_ref_of(cx: &Ctx<'_>, table: &str) -> Option<(u32, Vec<String>)> {
    let list = cx.prop(table, "DataPath")?;
    let (_, main) = cx.lists.iter().find(|(n, _)| n == list)?;
    let single_ref = |prefix: &str, ref_kind: &str| -> Option<(u32, Vec<String>)> {
        let name = main.strip_prefix(prefix)?;
        let map = super::descr::stored_field_map(cx.cfg, cx.form, list).ok()??;
        let (_, id) = map.iter().find(|(n, _)| n == "Ref")?;
        Some((*id, vec![format!("cfg:{ref_kind}.{name}")]))
    };
    for (prefix, ref_kind) in [
        ("Catalog.", "CatalogRef"),
        ("Document.", "DocumentRef"),
        (
            "ChartOfCharacteristicTypes.",
            "ChartOfCharacteristicTypesRef",
        ),
        ("ExchangePlan.", "ExchangePlanRef"),
        ("ChartOfAccounts.", "ChartOfAccountsRef"),
        ("BusinessProcess.", "BusinessProcessRef"),
        ("Task.", "TaskRef"),
        ("ChartOfCalculationTypes.", "ChartOfCalculationTypesRef"),
    ] {
        if let Some(found) = single_ref(prefix, ref_kind) {
            return Some(found);
        }
    }
    journal_ref_of(cx, table)
}

fn main_table_reference(main: &str) -> Option<String> {
    let (kind, object) = main.split_once('.')?;
    let kind = match kind {
        "Документ" => "Document",
        "Справочник" => "Catalog",
        k @ ("Document"
        | "Catalog"
        | "ChartOfCharacteristicTypes"
        | "ExchangePlan"
        | "ChartOfAccounts"
        | "BusinessProcess"
        | "Task"
        | "ChartOfCalculationTypes") => k,
        _ => return None,
    };
    (!object.contains('.')).then(|| format!("cfg:{kind}Ref.{object}"))
}

fn write_row_reference(
    out: &mut String,
    (table_id, table): (&str, &str),
    (field, n): (&str, u32),
    ty: &str,
) {
    out.push_str("<lf:prop>");
    leaf(
        out,
        "lf:id",
        &[],
        &format!("{table_id}:{}", super::autoitems::CURRENT_DATA),
    );
    leaf(out, "lf:id", &[], &n.to_string());
    out.push_str("</lf:prop>");
    let name = format!("ITEMS.{table}.CURRENTDATA.{field}").to_uppercase();
    leaf(out, "lf:propName", &[], &name);
    out.push_str("<lf:tdp>");
    leaf(out, "v8:Type", &[], ty);
    out.push_str("</lf:tdp>");
}

fn data_path_ref_objects(cx: &Ctx<'_>, path: &str) -> Option<Vec<String>> {
    let parts: Vec<&str> = path.split('.').collect();
    let table = match parts.as_slice() {
        [
            "Items" | "Элементы",
            table,
            "CurrentData" | "ТекущиеДанные",
            "Ref" | "Ссылка",
        ] => *table,
        _ => return None,
    };
    let list = cx.prop(table, "DataPath")?;
    let (_, main) = cx.lists.iter().find(|(n, _)| n == list)?;
    if let Some(jname) = main.strip_prefix("DocumentJournal.") {
        let o = cx
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::DocumentJournal && o.name == jname)?;
        let docs: Vec<String> = super::dlist::journal_documents(cx.cfg, o)
            .iter()
            .map(|d| format!("Document.{}", d.name))
            .collect();
        return if docs.is_empty() { None } else { Some(docs) };
    }
    for prefix in [
        "Catalog.",
        "Document.",
        "ChartOfCharacteristicTypes.",
        "ExchangePlan.",
        "ChartOfAccounts.",
        "BusinessProcess.",
        "Task.",
        "ChartOfCalculationTypes.",
    ] {
        if main.starts_with(prefix) {
            return Some(vec![main.clone()]);
        }
    }
    None
}

fn journal_ref_of(cx: &Ctx<'_>, table: &str) -> Option<(u32, Vec<String>)> {
    let list = cx.prop(table, "DataPath")?;
    let (_, main) = cx.lists.iter().find(|(n, _)| n == list)?;
    let name = main.strip_prefix("DocumentJournal.")?;
    let o = cx
        .cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::DocumentJournal && o.name == name)?;
    let map = super::descr::stored_field_map(cx.cfg, cx.form, list).ok()??;
    let (_, id) = map.iter().find(|(n, _)| n == "Ref")?;
    let mut docs: Vec<(String, String)> = super::dlist::journal_documents(cx.cfg, o)
        .iter()
        .filter_map(|d| Some((super::dlist::generated(d, "Ref")?, d.name.clone())))
        .collect();
    docs.sort();
    Some((
        *id,
        docs.into_iter()
            .map(|(_, n)| format!("cfg:DocumentRef.{n}"))
            .collect(),
    ))
}

fn current_data_column(cx: &Ctx<'_>, path: &str) -> Option<(Vec<String>, String, String)> {
    let rest = path.strip_prefix("Items.")?;
    let (table, rest) = rest.split_once('.')?;
    let column = rest.strip_prefix("CurrentData.")?;
    let table_id = cx.item_ids.get(table)?;
    let list = cx.prop(table, "DataPath")?;
    if !cx.lists.iter().any(|(n, _)| n == list) && !cx.manual.iter().any(|(n, _)| n == list) {
        return None;
    }
    let Some((ids, tdp, _)) = list_column(cx, &format!("{list}.{column}")) else {
        cx.refused.borrow_mut().get_or_insert_with(|| {
            format!("the field {path} of the current row of a list not among its columns")
        });
        return None;
    };
    let mut own = vec![format!("{table_id}:{}", super::autoitems::FORM_GROUPS)];
    own.extend(ids.into_iter().skip(1));
    Some((own, tdp, path.to_string()))
}

fn through_ref(cx: &Ctx<'_>, path: &str) -> Option<(Vec<String>, String, String)> {
    if path_fields(cx.descr, path).is_some() {
        return None;
    }
    let (fields, steps) = described_head(cx, path)?;
    let (own, tdp) = attribute_steps(cx, object_of(cx, &fields.last()?.ty)?, &steps)?;
    let head = path.strip_suffix(&format!(".{}", steps.join(".")))?;
    let name = format!("{}.{}", path_names(cx.descr, head)?, own.join("."));
    let ids = path_ids(cx.descr, head)?.into_iter().chain(own).collect();
    Some((ids, tdp, name))
}

fn described_head<'c, 'p>(cx: &Ctx<'c>, path: &'p str) -> Option<(Vec<&'c Field>, Vec<&'p str>)> {
    let parts: Vec<&str> = path.split('.').collect();
    (1..parts.len()).rev().find_map(|n| {
        let fields = steps_fields(cx.descr, &parts.get(..n)?.join("."))?;
        Some((fields, parts.get(n..)?.to_vec()))
    })
}

fn object_of<'c>(cx: &Ctx<'c>, ty: &FieldKind) -> Option<&'c md_model::MdObject> {
    let FieldKind::Value(t) = ty else {
        return None;
    };
    let [clsid] = t.ids.as_slice() else {
        return None;
    };
    cx.cfg.objects.iter().find(|o| {
        o.generated_types
            .iter()
            .any(|g| g.category == "Ref" && g.type_id.to_string() == *clsid)
    })
}

fn attribute_steps(
    cx: &Ctx<'_>,
    o: &md_model::MdObject,
    steps: &[&str],
) -> Option<(Vec<String>, String)> {
    let (first, rest) = steps.split_first()?;
    let (id, tdp, next) = match o.attributes().find(|a| a.name == *first) {
        Some(a) => {
            let t = a.type_desc()?;
            let next = match expand_defined_types(cx.cfg, t).types.as_slice() {
                [one] => (one.name.legacy_qname())
                    .and_then(|q| object_named(cx.cfg, q.strip_prefix("cfg:")?)),
                _ => None,
            };
            (format!("0:{}", a.id), md_tdp(cx.cfg, t), next)
        }
        None => {
            let (id, t) = super::descr::standard_attribute(cx.cfg, o, first)?;
            let mut tdp = String::new();
            write_tdp(&mut tdp, cx.cfg, &t, cx.depth.get());
            (id, tdp, object_of(cx, &FieldKind::Value(t)))
        }
    };
    if rest.is_empty() {
        return Some((vec![id], tdp));
    }
    let (more, tdp) = attribute_steps(cx, next?, rest)?;
    Some((std::iter::once(id).chain(more).collect(), tdp))
}

pub(super) fn object_named<'c>(
    cfg: &'c Configuration,
    name: &str,
) -> Option<&'c md_model::MdObject> {
    let (kind, name) = name.split_once("Ref.")?;
    let kind = match kind {
        "Catalog" => MdKind::Catalog,
        "Document" => MdKind::Document,
        "Enum" => MdKind::Enum,
        "ExchangePlan" => MdKind::ExchangePlan,
        "Task" => MdKind::Task,
        "BusinessProcess" => MdKind::BusinessProcess,
        "ChartOfCharacteristicTypes" => MdKind::ChartOfCharacteristicTypes,
        "ChartOfAccounts" => MdKind::ChartOfAccounts,
        "ChartOfCalculationTypes" => MdKind::ChartOfCalculationTypes,
        _ => return None,
    };
    cfg.find(kind, name)
}

fn current_row_field(cx: &Ctx<'_>, path: &str) -> Option<(Vec<String>, String, String)> {
    let (table, rest) = path.strip_prefix("Items.")?.split_once('.')?;
    let column = rest.strip_prefix("CurrentData.")?;
    let table_id = cx.item_ids.get(table)?;
    let data = cx.prop(table, "DataPath")?;
    path_is_collection(cx.descr, data).then_some(())?;
    let of_table = steps_fields(cx.descr, data)?.len();
    let whole = format!("{data}.{column}");
    let (fields, steps) = match steps_fields(cx.descr, &whole) {
        Some(fields) => (fields, Vec::new()),
        None => described_head(cx, &whole)?,
    };
    let [field] = fields.get(of_table..)? else {
        return None;
    };
    let mut ids = vec![
        format!("{table_id}:{}", super::autoitems::CURRENT_DATA),
        field.id.clone(),
    ];
    if steps.is_empty() {
        let FieldKind::Value(t) = &field.ty else {
            return None;
        };
        let mut tdp = String::new();
        write_tdp(&mut tdp, cx.cfg, t, cx.depth.get());
        let name = field.name.as_deref().unwrap_or(column);
        return Some((ids, tdp, format!("Items.{table}.CurrentData.{name}")));
    }
    let (own, tdp) = attribute_steps(cx, object_of(cx, &field.ty)?, &steps)?;
    let name = format!("Items.{table}.CurrentData.{}.{}", field.id, own.join("."));
    ids.extend(own);
    Some((ids, tdp, name))
}

fn background_show_mode(cx: &Ctx, it: &Item, out: &mut String) {
    if let Some(v) = cx
        .prop(&it.name, "BackgroundShowMode")
        .filter(|v| *v != "Show")
    {
        out.push_str("<lf:backgroundShowMode>");
        escape(v, out);
        out.push_str("</lf:backgroundShowMode>");
    }
}

fn own_picture(cx: &Ctx, it: &Item, prop: &str, tag: &str, out: &mut String) {
    let Some((form, token)) = &cx.form_pictures else {
        return;
    };
    let Some(transparent) = cx.prop(&it.name, &format!("{prop}#abs")) else {
        return;
    };
    let what = if prop == "RowsPicture" {
        "rowsPict"
    } else {
        "pict"
    };
    let url = format!(
        "e1cib/formpict?form={form}&field={}:02023637-7868-4a5f-8576-835a76e0c9ba&prop={what}&confver={token}",
        it.id
    );
    let mut a: Vec<(&str, &str)> = Vec::new();
    if transparent == "false" {
        a.push(("t", "false"));
    }
    a.push(("url", &url));
    leaf(out, tag, &a, "");
}

fn footer_data(cx: &Ctx, it: &Item, out: &mut String) {
    let Some(path) = cx.prop(&it.name, "FooterDataPath") else {
        return;
    };
    if cx
        .rights
        .cleared_aux_paths
        .contains(&(it.name.clone(), "FooterDataPath".to_string()))
    {
        return;
    }
    let Some((ids, name, tdp)) = footer_path(cx, path) else {
        eprintln!(
            "yellowcode: the footer of the column {} is left empty: its path {path} is not known",
            it.name
        );
        return;
    };
    out.push_str("<lf:ftProp>");
    for id in &ids {
        leaf(out, "lf:id", &[], id);
    }
    out.push_str("</lf:ftProp>");
    leaf(out, "lf:ftPropName", &[], &name);
    if !tdp.is_empty() {
        out.push_str(&tdp.replace("lf:tdp>", "lf:ftTdp>"));
    }
}

const ROWS_COUNT_TYPE: &str = "<lf:tdp><v8:Type>xs:decimal</v8:Type><v8:NumberQualifiers><v8:Digits>10</v8:Digits>\
<v8:FractionDigits>0</v8:FractionDigits><v8:AllowedSign>Nonnegative</v8:AllowedSign></v8:NumberQualifiers></lf:tdp>";

fn footer_path(cx: &Ctx, path: &str) -> Option<(Vec<String>, String, String)> {
    let typed = |path: &str| {
        let mut tdp = String::new();
        if let Some(t) = path_type(cx.descr, path) {
            write_tdp(&mut tdp, cx.cfg, t, cx.depth.get());
        }
        tdp
    };
    let parts: Vec<&str> = path.split('.').collect();
    if let Some(table) = path.strip_suffix(".RowsCount") {
        let mut ids = path_ids(cx.descr, table).filter(|_| path_is_collection(cx.descr, table))?;
        ids.push("100000000".to_string());
        let name = format!("{}.ROWSCOUNT", path_names(cx.descr, table)?.to_uppercase());
        return Some((ids, name, ROWS_COUNT_TYPE.to_string()));
    }
    let ["Items", table, "CurrentData", column] = parts.as_slice() else {
        let name = path_names(cx.descr, path)?.to_uppercase();
        return Some((path_ids(cx.descr, path)?, name, typed(path)));
    };
    let id = cx.item_ids.get(*table)?;
    let data = format!("{}.{column}", cx.prop(table, "DataPath")?);
    let (column, tdp) = match path_ids(cx.descr, &data) {
        Some(mut ids) => (ids.pop()?, typed(&data)),
        None => {
            let (mut ids, tdp, _) = list_column(cx, &data)?;
            (ids.pop()?, tdp)
        }
    };
    let ids = vec![format!("{id}:{}", super::autoitems::CURRENT_DATA), column];
    Some((ids, path.to_uppercase(), tdp))
}

fn field_picture(cx: &Ctx, it: &Item, prop: &str, tag: &str, depth: usize, out: &mut String) {
    let Some(pic) = cx.prop(&it.name, &format!("{prop}#pic")) else {
        return;
    };
    let Some((_, name)) = pic.split_once(':') else {
        return;
    };
    let opaque = if cx.prop(&it.name, &format!("{prop}#t")) == Some("false") {
        " t=\"false\""
    } else {
        ""
    };
    out.push_str(&format!(
        "<{tag} xmlns:d{depth}p1=\"http://v8.1c.ru/8.1/data/ui\"{opaque} ref=\"d{depth}p1:"
    ));
    escape(name, out);
    out.push_str("\"/>");
}

struct Ctx<'a> {
    cfg: &'a Configuration,
    form: brace::Guid,
    form_pictures: Option<(String, String)>,
    platform: bool,
    descr: &'a Descr,
    commands: &'a [(String, i32)],
    user_settings: &'a [super::sysform_dcs_dialogs::UserSettingsTable],
    next_id: std::cell::Cell<i32>,
    row_actions: bool,
    tables: &'a [(String, super::autoitems::TableItems)],
    xml: &'a std::collections::HashMap<String, Vec<(String, String)>>,
    generated: bool,
    main_kind: String,
    main_list_attr: Option<String>,
    form_hide_command_bar: bool,
    item_ids: std::collections::HashMap<String, i32>,
    record_form: bool,
    lists: Vec<(String, String)>,
    form_excluded: Vec<String>,
    table_excluded: std::collections::HashMap<String, Vec<String>>,
    main_denied: Vec<&'static str>,
    list_fields: Vec<(String, Vec<super::dlist::ListField>)>,
    own_query: Vec<String>,
    radio: std::collections::HashMap<String, RadioFieldData>,
    links: std::collections::HashMap<String, Vec<ChoiceLink>>,
    params: std::collections::HashMap<String, OwnParams>,
    table_of: std::collections::HashMap<String, String>,
    values: std::collections::HashMap<String, Vec<RadioChoiceItem>>,
    user_hidden: std::collections::BTreeSet<String>,
    rights: &'a super::rights::FormRights,
    manual: &'a ManualColumns,
    formatted: std::collections::HashMap<String, i32>,
    spreadsheets: std::collections::HashMap<String, i32>,
    free_additions: std::collections::HashMap<String, FreeAddition>,
    form_group: Option<&'a (String, Vec<super::autoitems::AutoItem>)>,
    source_bars: &'a [(String, bool, Vec<super::autoitems::AutoItem>)],
    table_groups: &'a [TableGroup],
    source_starts: std::cell::RefCell<std::collections::HashMap<String, i32>>,
    group_starts: std::cell::RefCell<std::collections::HashMap<String, i32>>,
    free_search: std::cell::RefCell<
        std::collections::HashMap<String, (i32, Vec<super::autoitems::AutoItem>)>,
    >,
    free_written: std::cell::RefCell<std::collections::HashSet<String>>,
    free_before: std::cell::RefCell<std::collections::HashSet<String>>,
    source_groups: std::cell::RefCell<std::collections::HashMap<String, SourceGroup>>,
    value_types: std::collections::HashMap<String, String>,
    refused: std::cell::RefCell<Option<String>>,
    depth: std::cell::Cell<usize>,
}

struct Deeper<'c, 'a>(&'c Ctx<'a>);

impl<'c, 'a> Deeper<'c, 'a> {
    fn new(cx: &'c Ctx<'a>) -> Self {
        cx.depth.set(cx.depth.get() + 1);
        Deeper(cx)
    }
}

impl Drop for Deeper<'_, '_> {
    fn drop(&mut self) {
        self.0.depth.set(self.0.depth.get() - 1);
    }
}

impl Ctx<'_> {
    fn prop(&self, name: &str, tag: &str) -> Option<&str> {
        self.xml
            .get(name)?
            .iter()
            .find(|(t, _)| t == tag)
            .map(|(_, v)| v.as_str())
    }
}

fn formatted_fields(items: &[Item]) -> std::collections::HashMap<String, i32> {
    fields_of_kind(items, "FormattedDocumentField")
}

fn fields_of_kind(items: &[Item], kind: &str) -> std::collections::HashMap<String, i32> {
    fn walk(items: &[Item], kind: &str, out: &mut std::collections::HashMap<String, i32>) {
        for it in items {
            if it.kind.xml() == kind {
                out.insert(it.name.clone(), it.id);
            }
            walk(&it.children, kind, out);
            walk(&it.parts, kind, out);
        }
    }
    let mut out = std::collections::HashMap::new();
    walk(items, kind, &mut out);
    out
}

#[derive(Debug, Clone)]
struct FreeAddition {
    table: i32,
    table_name: String,
    kind: &'static str,
    addition: u8,
}

fn free_kind(kind: &ItemKind) -> Option<(&'static str, u8)> {
    match kind {
        ItemKind::SearchStringAddition => Some(("SearchStringRepresentation", 0)),
        ItemKind::ViewStatusAddition => Some(("ViewStatusRepresentation", 1)),
        ItemKind::SearchControlAddition => Some(("SearchControl", 2)),
        _ => None,
    }
}

fn free_additions(
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
) -> std::collections::HashMap<String, FreeAddition> {
    fn ids(items: &[Item], out: &mut std::collections::HashMap<String, i32>) {
        for it in items {
            out.insert(it.name.clone(), it.id);
            ids(&it.children, out);
            ids(&it.parts, out);
        }
    }
    fn free(items: &[Item], out: &mut Vec<(String, &'static str, u8)>) {
        for it in items {
            if let Some((kind, addition)) = free_kind(&it.kind) {
                out.push((it.name.clone(), kind, addition));
            }
            if !matches!(it.kind, ItemKind::Table) {
                free(&it.children, out);
            } else {
                for bar in it
                    .parts
                    .iter()
                    .filter(|b| matches!(b.kind, ItemKind::AutoCommandBar))
                {
                    free(&bar.children, out);
                }
            }
        }
    }
    let mut by_name = std::collections::HashMap::new();
    ids(items, &mut by_name);
    let mut names = Vec::new();
    free(items, &mut names);
    names
        .into_iter()
        .filter_map(|(n, kind, addition)| {
            let source = xml.get(&n)?.iter().find(|(t, _)| t == "AdditionSource")?;
            let table = *by_name.get(&source.1)?;
            Some((
                n,
                FreeAddition {
                    table,
                    table_name: source.1.clone(),
                    kind,
                    addition,
                },
            ))
        })
        .collect()
}

fn item_props(text: &str) -> std::collections::HashMap<String, Vec<(String, String)>> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(name) = n.attribute("name") else {
            continue;
        };
        if n.ancestors().skip(1).any(|p| {
            p.is_element()
                && (p.tag_name().name() == "Attributes" || p.tag_name().name() == "Commands")
        }) {
            continue;
        }
        let props: Vec<(String, String)> = n
            .children()
            .filter(|c| c.is_element())
            .filter_map(|c| {
                let text = if c.tag_name().name() == "AdditionSource" {
                    c.children()
                        .find(|i| i.is_element() && i.tag_name().name() == "Item")?
                        .text()?
                } else if matches!(
                    c.tag_name().name(),
                    "Format"
                        | "EditFormat"
                        | "InputHint"
                        | "CollapsedRepresentationTitle"
                        | "FooterText"
                ) && c
                    .children()
                    .any(|i| i.is_element() && i.tag_name().name() == "item")
                {
                    return radio_lstr(c).map(|t| (c.tag_name().name().to_string(), t));
                } else {
                    c.text()?
                };
                Some((c.tag_name().name().to_string(), text.trim().to_string()))
            })
            .collect();
        let mut props = props;
        for f in n
            .children()
            .filter(|c| c.is_element() && matches!(c.tag_name().name(), "Font" | "TitleFont"))
        {
            let tag = f.tag_name().name();
            for a in f.attributes() {
                props.push((format!("{tag}@{}", a.name()), a.value().to_string()));
            }
        }
        for a in n.attributes() {
            if !matches!(a.name(), "name" | "id") {
                props.push((format!("@{}", a.name()), a.value().to_string()));
            }
        }
        if let Some(tl) = n
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "TypeLink")
            .and_then(|c| {
                c.children()
                    .find(|r| r.is_element() && r.tag_name().name() == "DataPath")
                    .and_then(|r| r.text())
            })
        {
            props.push(("TypeLink#path".to_string(), tl.trim().to_string()));
        }
        if let Some(c) = n
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "Border")
        {
            if let Some(st) = c
                .children()
                .find(|r| r.is_element() && r.tag_name().name() == "style")
                .and_then(|r| r.text())
            {
                props.push(("Border#style".to_string(), st.trim().to_string()));
            }
            if let Some(w) = c.attribute("width") {
                props.push(("Border#width".to_string(), w.to_string()));
            }
        }
        for c in n.children().filter(|c| {
            c.is_element() && matches!(c.tag_name().name(), "Picture" | "ChoiceButtonPicture")
        }) {
            if let Some(r) = c
                .children()
                .find(|r| r.is_element() && r.tag_name().name() == "Ref")
                .and_then(|r| r.text())
                .and_then(|t| t.trim().strip_prefix("StdPicture."))
            {
                props.push((format!("{}#std", c.tag_name().name()), r.to_string()));
                if c.children().any(|l| {
                    l.is_element()
                        && l.tag_name().name() == "LoadTransparent"
                        && l.text().map(str::trim) == Some("false")
                }) {
                    props.push((
                        format!("{}#opaque", c.tag_name().name()),
                        "true".to_string(),
                    ));
                }
            }
            if let Some(u) = c
                .children()
                .find(|r| r.is_element() && r.tag_name().name() == "Ref")
                .and_then(|r| r.text())
                .map(str::trim)
                .filter(|t| t.starts_with("v8res://"))
            {
                props.push((format!("{}#url", c.tag_name().name()), u.to_string()));
                if let Some(t) = c
                    .children()
                    .find(|r| r.is_element() && r.tag_name().name() == "LoadTransparent")
                    .and_then(|r| r.text())
                {
                    props.push((
                        format!("{}#urlt", c.tag_name().name()),
                        t.trim().to_string(),
                    ));
                }
            }
            let text_of = |tag: &str| {
                c.children()
                    .find(|r| r.is_element() && r.tag_name().name() == tag)
                    .and_then(|r| r.text())
                    .map(str::trim)
            };
            if let Some(r) = text_of("Ref").and_then(|t| t.strip_prefix("CommonPicture.")) {
                props.push((format!("{}#common", c.tag_name().name()), r.to_string()));
                if let Some(t) = text_of("LoadTransparent") {
                    props.push((
                        format!("{}#transparent", c.tag_name().name()),
                        t.to_string(),
                    ));
                }
            }
        }
        for c in n.children().filter(|c| {
            c.is_element()
                && matches!(
                    c.tag_name().name(),
                    "RowsPicture" | "ValuesPicture" | "HeaderPicture" | "FooterPicture"
                )
        }) {
            let text_of = |tag: &str| {
                c.children()
                    .find(|r| r.is_element() && r.tag_name().name() == tag)
                    .and_then(|r| r.text())
                    .map(str::trim)
            };
            let tag = c.tag_name().name();
            let pic = text_of("Ref").and_then(|r| {
                r.strip_prefix("CommonPicture.")
                    .map(|n| format!("common:{n}"))
                    .or_else(|| r.strip_prefix("StdPicture.").map(|n| format!("std:{n}")))
            });
            if let Some(pic) = pic {
                props.push((format!("{tag}#pic"), pic));
                props.push((
                    format!("{tag}#t"),
                    text_of("LoadTransparent").unwrap_or("true").to_string(),
                ));
            }
        }
        for c in n.children().filter(|c| {
            c.is_element()
                && matches!(
                    c.tag_name().name(),
                    "Picture" | "RowsPicture" | "ValuesPicture" | "HeaderPicture" | "FooterPicture"
                )
        }) {
            let child = |name: &str| {
                c.children()
                    .find(|r| r.is_element() && r.tag_name().name() == name)
            };
            if child("Abs").is_some() {
                let transparent = child("LoadTransparent")
                    .and_then(|t| t.text())
                    .unwrap_or("true")
                    .trim()
                    .to_string();
                props.push((format!("{}#abs", c.tag_name().name()), transparent));
            }
        }
        if let Some(t) = n
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "MinValue")
            .and_then(|c| c.attribute((XSI, "type")))
        {
            props.push(("MinValue#type".to_string(), t.to_string()));
        }
        if n.children()
            .any(|c| c.is_element() && c.tag_name().name() == "ChoiceParameterLinks")
        {
            props.push(("ChoiceParameterLinks#present".to_string(), String::new()));
        }
        if n.children().any(|c| {
            c.is_element()
                && c.tag_name().name() == "Title"
                && c.attribute("formatted") == Some("true")
        }) {
            props.push(("Title#formatted".to_string(), String::new()));
        }
        out.insert(name.to_string(), props);
    }
    out
}

fn table_auto_fill(it: &Item) -> bool {
    let autofill = |kind: fn(&ItemKind) -> bool| {
        it.parts
            .iter()
            .find(|p| kind(&p.kind))
            .map(|p| p.props.autofill != Some(false))
    };
    autofill(|k| matches!(k, ItemKind::AutoCommandBar)) == Some(true)
        && autofill(|k| matches!(k, ItemKind::ContextMenu)) == Some(false)
}

fn table_attrs<'i>(cx: &'i Ctx, it: &'i Item, attrs: &mut Vec<(&'i str, &'i str)>) {
    let name = it.name.as_str();
    let p = |tag: &str| cx.prop(name, tag);
    let mut put = |attr: &'i str, v: Option<&'i str>| {
        if let Some(v) = v {
            attrs.push((attr, v));
        }
    };
    put("repres", p("Representation"));
    put("showFooter", p("Footer").filter(|v| *v == "true"));
    put("titleLocation", p("TitleLocation"));
    let v85 = super::session::window_interface(cx.cfg) == "Версия8_5";
    let is_main_list = !cx.platform
        && cx
            .main_list_attr
            .as_deref()
            .is_some_and(|m| it.props.data_path.as_deref() == Some(m));
    let bar_autofill = it
        .parts
        .iter()
        .find(|part| matches!(part.kind, ItemKind::AutoCommandBar))
        .is_none_or(|part| part.props.autofill != Some(false));
    let deref85 = v85 && is_main_list;
    let bar85 = deref85 && p("ShowCommandBar").is_none();
    let force_auto85 = bar85
        && p("CommandBarLocation") == Some("None")
        && !bar_autofill
        && !cx.form_hide_command_bar;
    if bar85 {
        if !force_auto85 {
            put(
                "commandBarLocation",
                Some(p("CommandBarLocation").unwrap_or("Top")),
            );
        }
    } else if deref85 {
        match p("ShowCommandBar") {
            Some("false") => put("commandBarLocation", Some("None")),
            Some("true") => put(
                "commandBarLocation",
                Some(match p("CommandBarLocation") {
                    Some("Bottom") => "Bottom",
                    _ => "Top",
                }),
            ),
            _ => put("commandBarLocation", p("CommandBarLocation")),
        }
    } else {
        put("commandBarLocation", p("CommandBarLocation"));
    }
    let value_table = it.props.data_path.as_deref().is_some_and(|d| {
        let root = format!("root.{d}");
        cx.descr.collections.iter().any(|c| c.name == root)
    });
    put(
        "autoFill",
        (cx.platform
            && (table_auto_fill(it)
                || super::sysform_dcs_dialogs::is_autofill_table(cx.form, &it.name))
            && !value_table
            || cx.user_settings.iter().any(|t| t.name == it.name))
        .then_some("true"),
    );
    put(
        "visible",
        (it.props.visible == Some(false)).then_some("false"),
    );
    put(
        "enabled",
        (it.props.enabled == Some(false)).then_some("false"),
    );
    put(
        "readOnly",
        (it.props.read_only == Some(true)).then_some("true"),
    );
    put("skipOnInput", p("SkipOnInput"));
    put("defItem", p("DefaultItem").filter(|v| *v == "true"));
    put("changeRowSet", p("ChangeRowSet"));
    put("changeRowOrder", p("ChangeRowOrder"));
    put("width", p("Width"));
    put("rowsCount", p("HeightInTableRows"));
    put("height", p("Height").filter(|v| *v != "0"));
    put("choiceMode", p("ChoiceMode").filter(|v| *v == "true"));
    put("rowsSelection", p("SelectionMode"));
    put("rowSelection", p("RowSelectionMode"));
    put("showHeader", p("Header").filter(|v| *v == "false"));
    put("verScroll", p("VerticalScrollBar"));
    put("showHorLinesBWA", p("HorizontalLinesBWA"));
    put("showVerLinesBWA", p("VerticalLinesBWA"));
    put("useAltRowColorBWA", p("UseAlternationRowColorBWA"));
    put("initRowActivation", p("InitialRowActivation"));
    put("autoInsert", p("AutoInsertNewRow").filter(|v| *v == "true"));
    put(
        "autoInsertNotcompleted",
        p("AutoAddIncomplete").filter(|_| cx.platform),
    );
    put(
        "autoMarkNotcompleted",
        p("AutoMarkIncomplete").filter(|_| cx.platform),
    );
    put("rowActionsShowType", p("RowActionsShowType"));
    put(
        "searchOnInput",
        p("SearchOnInput").filter(|v| cx.platform || *v != "Auto"),
    );
    put("initTreeView", p("InitialTreeView"));
    put("startDrag", p("EnableStartDrag").filter(|v| *v == "true"));
    put("drag", p("EnableDrag").filter(|v| *v == "true"));
    put("initListView", p("InitialListView"));
    put("verStretch", p("VerticalStretch").filter(|v| *v == "false"));
    put("useOutput", p("Output"));
    put(
        "tooltipRepres",
        p("ToolTipRepresentation").filter(|v| *v != "Auto"),
    );
    put(
        "searchStringLocation",
        p("SearchStringLocation")
            .filter(|v| matches!(*v, "None" | "CommandBar" | "Top" | "Bottom")),
    );
    put(
        "viewStatusLocation",
        p("ViewStatusLocation").filter(|v| matches!(*v, "None" | "Top")),
    );
    put(
        "searchControlLocation",
        p("SearchControlLocation").filter(|v| matches!(*v, "None" | "CommandBar")),
    );
    put("clearEvents", Some("true"));
    put("currentRowUse", p("CurrentRowUse"));
    put("fileDragMode", p("FileDragMode"));
    if deref85 {
        if bar85 {
            if !force_auto85 {
                put(
                    "showCommandBar",
                    Some(if p("CommandBarLocation") == Some("None") {
                        "false"
                    } else {
                        "true"
                    }),
                );
            }
        } else {
            match p("ShowCommandBar") {
                Some("false") => put("showCommandBar", Some("false")),
                Some("true") => put("showCommandBar", Some("true")),
                _ => {}
            }
        }
        return;
    }
    let own_bar = cx.platform
        && it
            .parts
            .iter()
            .any(|b| matches!(b.kind, ItemKind::AutoCommandBar) && !b.children.is_empty());
    put(
        "showCommandBarNeedDereferenced",
        (!cx.generated && !own_bar).then_some("false"),
    );
    match p("CommandBarLocation") {
        Some("None") => put("showCommandBar", Some("false")),
        Some("Top" | "Bottom") => put("showCommandBar", Some("true")),
        _ => {}
    }
}

fn field_attrs<'i>(cx: &'i Ctx, it: &'i Item, attrs: &mut Vec<(&'i str, &'i str)>) {
    let name = it.name.as_str();
    let p = |tag: &str| cx.prop(name, tag);
    let mut put = |attr: &'i str, v: Option<&'i str>| {
        if let Some(v) = v {
            attrs.push((attr, v));
        }
    };
    let column = it
        .props
        .data_path
        .as_deref()
        .and_then(|d| d.rsplit_once('.'))
        .is_some_and(|(head, _)| path_is_collection(cx.descr, head));
    if cx.platform && column && (p("EditMode").is_some() || p("CellHyperlink") == Some("true")) {
        if p("CellHyperlink") == Some("true") {
            put("cellHyper", Some("true"));
            put("cellHyperlinkRepresentation", Some("Show"));
            put("cellHyperlinkDisplayVariant", Some("Always"));
        }
        put(
            "enabled",
            (it.props.enabled == Some(false)).then_some("false"),
        );
        put(
            "readOnly",
            (it.props.read_only == Some(true)).then_some("true"),
        );
        put("skipOnInput", p("SkipOnInput").filter(|v| *v == "true"));
        put("showInFooter", p("ShowInFooter").filter(|v| *v == "false"));
        put("hAlign", p("HorizontalAlign"));
        put("headerHAlign", p("HeaderHorizontalAlign"));
        put("vAlign", p("VerticalAlign"));
        put("columnEditMode", p("EditMode"));
        put(
            "autoCellHeight",
            p("AutoCellHeight").filter(|v| *v == "true"),
        );
        put("clearEvents", Some("true"));
        put("autoEditMode", p("AutoEditMode").filter(|v| *v == "true"));
        return;
    }
    if !cx.platform {
        put(
            "visible",
            (it.props.visible == Some(false)).then_some("false"),
        );
        put(
            "userVisible",
            cx.user_hidden.contains(name).then_some("false"),
        );
    }
    let hidden_first = cx.platform && it.props.visible == Some(false);
    put("visible", hidden_first.then_some("false"));
    let title_first = cx.platform && p("SkipOnInput").is_none();
    if title_first {
        put("titleLocation", p("TitleLocation"));
    }
    put("hAlign", p("HorizontalAlign"));
    put("skipOnInput", p("SkipOnInput").filter(|v| *v == "true"));
    if !title_first {
        put("titleLocation", p("TitleLocation"));
    }
    put("groupHAlign", p("GroupHorizontalAlign"));
    put("defItem", p("DefaultItem").filter(|v| *v == "true"));
    put(
        "enabled",
        (it.props.enabled == Some(false)).then_some("false"),
    );
    put(
        "fixedInTable",
        p("FixingInTable").or_else(|| p("FixedInTable")),
    );
    put(
        "readOnly",
        (it.props.read_only == Some(true)).then_some("true"),
    );
    put("footerText", p("FooterText").filter(|v| !v.is_empty()));
    put("showInHeader", p("ShowInHeader").filter(|v| *v == "false"));
    put("showInFooter", p("ShowInFooter").filter(|v| *v == "false"));
    put("titleRowsCount", p("TitleHeight"));
    put("tooltipRepres", p("ToolTipRepresentation"));
    put(
        "userVisible",
        (cx.platform && cx.user_hidden.contains(name)).then_some("false"),
    );
    put(
        "visible",
        (cx.platform && !hidden_first && it.props.visible == Some(false)).then_some("false"),
    );
    put(
        "warningOnEditRepresentation",
        p("WarningOnEditRepresentation"),
    );
    put("headerHAlign", p("HeaderHorizontalAlign"));
    put("footerHAlign", p("FooterHorizontalAlign"));
    put("displayImportance", p("@DisplayImportance"));
    put("columnEditMode", p("EditMode"));
    put("clearEvents", Some("true"));
    put("autoEditMode", p("AutoEditMode").filter(|v| *v == "true"));
}

fn table_border(out: &mut String, cx: &Ctx, name: &str) {
    if let Some(c) = cx.prop(name, "BorderColor")
        && let Some(style) = c.strip_prefix("style:")
    {
        let n = cx.depth.get() + 1;
        out.push_str(&format!(
            "<lf:brdClr xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{style}</lf:brdClr>"
        ));
    }
    if cx.platform
        && let Some(web) = cx
            .prop(name, "BorderColor")
            .and_then(|c| c.strip_prefix("web:"))
    {
        let n = cx.depth.get() + 1;
        out.push_str(&format!(
            "<lf:brdClr xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/colors/web\">d{n}p1:{web}</lf:brdClr>"
        ));
    }
}

fn folders_choice(cx: &Ctx, name: &str) -> bool {
    cx.prop(name, "ChoiceMode") == Some("true")
        && cx.prop(name, "ChoiceFoldersAndItems") == Some("Folders")
}

pub(crate) fn folders_choice_text(text: &str) -> Option<String> {
    let doc = xml_tree::parse(text).ok()?;
    doc.descendants()
        .filter(|n| n.has_tag_name("Table"))
        .find(|t| {
            let child = |tag: &str| {
                t.children()
                    .find(|c| c.is_element() && c.tag_name().name() == tag)
                    .and_then(|c| c.text())
            };
            child("ChoiceMode") == Some("true") && child("ChoiceFoldersAndItems") == Some("Folders")
        })
        .and_then(|t| t.attribute("name"))
        .map(str::to_string)
}

pub(crate) fn table_root_row(text: &str, name: &str) -> bool {
    let Ok(doc) = xml_tree::parse(text) else {
        return true;
    };
    let Some(t) = doc
        .descendants()
        .find(|n| n.has_tag_name("Table") && n.attribute("name") == Some(name))
    else {
        return true;
    };
    let child = |tag: &str| {
        t.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
    };
    let shows = child("ShowRoot")
        .and_then(|c| c.text())
        .is_none_or(|v| v.trim() != "false");
    let top = child("TopLevelParent")
        .and_then(|c| c.text())
        .is_some_and(|v| !v.trim().is_empty());
    shows && !top
}

fn list_table_props(out: &mut String, cx: &Ctx, name: &str) {
    let b = |tag: &str, default: &str| cx.prop(name, tag).unwrap_or(default).to_string();
    let n = cx.depth.get() + 3;
    out.push_str("<lf:addProps>");
    let prop = |out: &mut String, id: &str, val: &str| {
        out.push_str(&format!("<lf:prop><lf:id>{id}</lf:id>{val}</lf:prop>"));
    };
    prop(
        out,
        "5",
        &format!(
            "<lf:val xsi:type=\"xs:boolean\">{}</lf:val>",
            b("AutoRefresh", "false")
        ),
    );
    prop(
        out,
        "6",
        &format!(
            "<lf:val xsi:type=\"xs:decimal\">{}</lf:val>",
            b("AutoRefreshPeriod", "60")
        ),
    );
    prop(
        out,
        "7",
        "<lf:val xsi:type=\"v8:StandardPeriod\"><v8:variant xsi:type=\"v8:StandardPeriodVariant\">Custom</v8:variant>\
<v8:startDate>0001-01-01T00:00:00</v8:startDate><v8:endDate>0001-01-01T00:00:00</v8:endDate></lf:val>",
    );
    prop(
        out,
        "8",
        &format!(
            "<lf:val xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/enterprise\" xsi:type=\"d{n}p1:FoldersAndItemsUse\">{}</lf:val>",
            b("ChoiceFoldersAndItems", "Items")
        ),
    );
    prop(
        out,
        "9",
        &format!(
            "<lf:val xsi:type=\"xs:boolean\">{}</lf:val>",
            b("RestoreCurrentRow", "false")
        ),
    );
    prop(out, "10", "<lf:val xsi:nil=\"true\"/>");
    prop(
        out,
        "11",
        &format!(
            "<lf:val xsi:type=\"xs:boolean\">{}</lf:val>",
            b("ShowRoot", "true")
        ),
    );
    prop(
        out,
        "12",
        &format!(
            "<lf:val xsi:type=\"xs:boolean\">{}</lf:val>",
            b("AllowRootChoice", "false")
        ),
    );
    prop(
        out,
        "14",
        &format!(
            "<lf:val xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/enterprise\" xsi:type=\"d{n}p1:UpdateOnDataChange\">{}</lf:val>",
            b("UpdateOnDataChange", "Auto")
        ),
    );
    prop(out, "15", "<lf:val xsi:nil=\"true\"/>");
    let settings_group = if cx.generated {
        "1".to_string()
    } else {
        cx.prop(name, "UserSettingsGroup")
            .and_then(|g| cx.item_ids.get(g))
            .map_or_else(|| "0".to_string(), |id| id.to_string())
    };
    prop(
        out,
        "16",
        &format!("<lf:val xsi:type=\"xs:decimal\">{settings_group}</lf:val>"),
    );
    prop(out, "19", "<lf:val xsi:type=\"xs:string\"/>");
    prop(
        out,
        "20",
        &format!(
            "<lf:val xsi:type=\"xs:boolean\">{}</lf:val>",
            b("AllowGettingCurrentRowURL", "true")
        ),
    );
    out.push_str("</lf:addProps>");
}

fn write_auto(out: &mut String, cx: &Ctx, a: &super::autoitems::AutoItem) {
    let id = cx.next_id.get();
    cx.next_id.set(id + 2);
    if a.hidden {
        return;
    }
    let tooltip_id = (id + 1).to_string();
    let id = id.to_string();
    let tag = if a.is_group() {
        "lf:group"
    } else {
        "lf:button"
    };
    let mut attrs = vec![
        ("id", id.as_str()),
        ("name", a.name.as_str()),
        ("org", "AutoGenerated"),
        ("kind", a.kind),
    ];
    if a.invisible {
        attrs.push(("visible", "false"));
    }
    if a.degeneratable || a.text_menu {
        attrs.push(("degeneratable", "true"));
    }
    if let Some(r) = a.repres {
        attrs.push(("repres", r));
    }
    if !a.is_group() && a.command.is_some() {
        if a.default_button {
            attrs.push(("defButton", "true"));
        }
        if a.user_hidden {
            attrs.push(("userVisible", "false"));
        }
        attrs.push((
            "plcm",
            if a.auto_cmds {
                "autoCmds"
            } else {
                "mainCmdsLeft"
            },
        ));
        if a.search {
            attrs.push(("locationInCommandBar", "InCommandBarAndInAdditionalSubmenu"));
        } else if let Some(l) = a.location {
            attrs.push(("locationInCommandBar", l));
        }
        if a.default_button {
            attrs.push(("buttonImportance", "Main"));
        }
    }
    open(out, tag, &attrs, false);
    match &a.command {
        Some(c) => {
            leaf(out, "lf:command", &[], c);
            match (&a.param, &a.param_type) {
                (Some(id), _) => leaf(out, "lf:commandParam", &[("xsi:type", "v8:UUID")], id),
                (None, Some(ty)) => {
                    out.push_str("<lf:commandParam xsi:type=\"v8:TypeDescription\">");
                    leaf(out, "v8:Type", &[], ty);
                    out.push_str("</lf:commandParam>");
                }
                (None, None) => out.push_str("<lf:commandParam xsi:nil=\"true\"/>"),
            }
            if let Some((t, table)) = &a.current_data {
                let journal_ref = journal_ref_of(cx, t);
                out.push_str("<lf:prop>");
                leaf(
                    out,
                    "lf:id",
                    &[],
                    &format!("{table}:{}", super::autoitems::CURRENT_DATA),
                );
                if let Some((id, _)) = &journal_ref {
                    leaf(out, "lf:id", &[], &id.to_string());
                }
                out.push_str("</lf:prop>");
                let suffix = if journal_ref.is_some() { ".REF" } else { "" };
                leaf(
                    out,
                    "lf:propName",
                    &[],
                    &format!("ITEMS.{t}.CURRENTDATA{suffix}").to_uppercase(),
                );
                if let Some((_, docs)) = &journal_ref {
                    out.push_str("<lf:tdp>");
                    for t in docs {
                        leaf(out, "v8:Type", &[], t);
                    }
                    out.push_str("</lf:tdp>");
                }
            }
            if let Some(p) = &a.data_path {
                if let Some(ids) = path_ids(cx.descr, p) {
                    out.push_str("<lf:prop>");
                    for i in ids {
                        leaf(out, "lf:id", &[], &i);
                    }
                    out.push_str("</lf:prop>");
                }
                let name = path_names(cx.descr, p).unwrap_or_else(|| p.clone());
                leaf(out, "lf:propName", &[], &name.to_uppercase());
                if let Some(t) = path_type(cx.descr, p) {
                    write_tdp(out, cx.cfg, t, cx.depth.get());
                }
            }
        }
        None if a.untitled => {}
        None => leaf(out, "lf:title", &[], &a.title),
    }
    if let Some(t) = a.tooltip {
        leaf(out, "lf:tooltip", &[], t);
    } else if let Some(t) = &a.own_tooltip {
        leaf(out, "lf:tooltip", &[], t);
    }
    out.push_str("<lf:predefined>");
    leaf(
        out,
        "lf:extTooltipRef",
        &[
            ("id", &tooltip_id),
            ("name", &format!("{}РасширеннаяПодсказка", a.name)),
        ],
        "",
    );
    out.push_str("</lf:predefined>");
    if a.compact {
        out.push_str("<lf:buttonsData><lf:repres>Compact</lf:repres></lf:buttonsData>");
    }
    if a.cmd_groups.is_some() || a.picture.is_some() || a.picture_ref.is_some() {
        out.push_str(if a.text_menu {
            "<lf:subMenuData repres=\"Text\">"
        } else {
            "<lf:subMenuData>"
        });
        match a.picture {
            Some(p) if a.picture_offset => {
                leaf(out, "lf:pic", &[("tx", "0"), ("ty", "0"), ("url", p)], "")
            }
            Some(p) => leaf(out, "lf:pic", &[("url", p)], ""),
            None => {}
        }
        if let Some(pic) = &a.picture_ref {
            let n = cx.depth.get() + PIC_DEPTH;
            out.push_str(&format!(
                "<lf:pic xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\""
            ));
            if pic.opaque {
                out.push_str(" t=\"false\"");
            } else {
                if let Some(x) = pic.tx.filter(|&x| x != -1) {
                    out.push_str(&format!(" tx=\"{x}\""));
                }
                if let Some(y) = pic.ty.filter(|&y| y != -1) {
                    out.push_str(&format!(" ty=\"{y}\""));
                }
            }
            out.push_str(&format!(" ref=\"d{n}p1:"));
            escape(&pic.name, out);
            out.push_str("\"/>");
        }
        if let Some(g) = &a.cmd_groups {
            leaf(out, "lf:cmdGroups", &[], g);
        }
        out.push_str("</lf:subMenuData>");
    }
    for c in &a.children {
        write_auto(out, cx, c);
    }
    end(out, tag);
}

const PIC_DEPTH: usize = 3;

fn write_navigator(
    out: &mut String,
    cx: &Ctx,
    goto: Vec<super::autoitems::AutoItem>,
    groups: NavigatorGroups,
) {
    const GROUPS: [(&str, &str, &str, &str, &str); 3] = [
        (
            "ВажноеNavigator",
            "Важное",
            "Важное",
            "v8res://mngcore/GroupImpFormNav.zip",
            "0:dc11a6be-de1f-4b64-a7a5-9b17bf4ec9f2",
        ),
        (
            "ПерейтиNavigator",
            "Перейти",
            "Перейти",
            "v8res://mngcore/GroupGoto.zip",
            "0:eacad741-96b9-4b3a-bf79-dde9ecead1a1",
        ),
        (
            "СмТакжеNavigator",
            "См. также",
            "Смотри также",
            "v8res://mngcore/GroupSeeAlsoFormNav.zip",
            "0:8ab1540c-0bfa-4fa6-a1e1-5d5069efc7d8",
        ),
    ];
    let nav_tip = if !cx.platform && !cx.generated {
        super::descr::stored_navigator_ext_tooltip(cx.cfg, cx.form)
    } else {
        None
    };
    let nav_tip = nav_tip.as_deref().unwrap_or("NavigatorExtendedTooltip");
    out.push_str("<lf:navigator id=\"0\" name=\"Navigator\" kind=\"Navigator\"><lf:predefined><lf:extTooltipRef id=\"0\" name=\"");
    escape(nav_tip, out);
    out.push_str("\"/></lf:predefined>");
    let NavigatorGroups {
        important,
        see_also,
        configured,
    } = groups;
    for ((name, title, tooltip, picture, groups), children) in
        GROUPS.into_iter().zip([important, goto, see_also])
    {
        let mut g = super::autoitems::AutoItem::group(name.to_string(), "Popup", title, children);
        g.tooltip = Some(tooltip);
        g.picture = Some(picture);
        g.picture_offset = true;
        g.cmd_groups = Some(groups.into());
        write_auto(out, cx, &g);
        if name == "ПерейтиNavigator" {
            for c in &configured {
                write_auto(out, cx, c);
            }
        }
    }
    out.push_str("</lf:navigator>");
}

struct NavigatorGroups {
    important: Vec<super::autoitems::AutoItem>,
    see_also: Vec<super::autoitems::AutoItem>,
    configured: Vec<super::autoitems::AutoItem>,
}

fn navigator_groups(
    cfg: &Configuration,
    main: Option<&form_model::Attribute>,
    text: &str,
    folder: bool,
    rights: &super::rights::FormRights,
) -> NavigatorGroups {
    let ref_obj = main.and_then(|m| navigator_ref_object(cfg, m));
    let hidden = navigator_hidden(text);
    let list = main.filter(|m| m.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    let object_path = main
        .filter(|_| list.is_none())
        .map(|m| format!("{}.Ссылка", m.name));
    let decorate = |b: &mut super::autoitems::AutoItem, cmd_ref: &str| {
        if let Some(p) = &object_path {
            b.data_path = Some(p.clone());
        }
        b.user_hidden = hidden.iter().any(|h| h == cmd_ref);
    };
    let taken = ref_obj.filter(|_| list.is_none() && !folder);
    let denied = &rights.cmd_denied;
    let entries = interface_entries(text, "NavigationPanel");
    let of =
        |key| super::autoitems::navigator_buttons(cfg, taken, key, denied, &entries, &decorate);
    NavigatorGroups {
        important: of("FormNavigationPanelImportant"),
        see_also: of("FormNavigationPanelSeeAlso"),
        configured: super::autoitems::navigator_cfg_groups(cfg, taken, denied, &entries, &decorate),
    }
}

fn navigator_ref_object<'c>(
    cfg: &'c Configuration,
    main: &form_model::Attribute,
) -> Option<&'c md_model::MdObject> {
    let [t] = main.ty.types.as_slice() else {
        return None;
    };
    let (kind, name) = if t == "cfg:DynamicList" {
        let table = main.main_table.as_deref()?;
        let (kind, name) = table.split_once('.')?;
        if name.contains('.') {
            return None;
        }
        (kind, name)
    } else {
        let (kind, name) = t.strip_prefix("cfg:")?.split_once('.')?;
        (kind.strip_suffix("Object")?, name)
    };
    cfg.objects
        .iter()
        .find(|o| o.kind.as_str() == kind && o.name == name)
}

fn navigator_goto(
    cfg: &Configuration,
    main: Option<&form_model::Attribute>,
    text: &str,
    folder: bool,
    rights: &super::rights::FormRights,
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let Some(main) = main else {
        return Ok(Vec::new());
    };
    if let Some(doc) = main
        .ty
        .types
        .iter()
        .find_map(|t| t.strip_prefix("cfg:DocumentObject."))
    {
        return navigator_goto_document(cfg, doc, &main.name, text);
    }
    let Some((owner_kind, cat)) = main.ty.types.iter().find_map(|t| {
        t.strip_prefix("cfg:CatalogObject.")
            .map(|n| ("Catalog", n))
            .or_else(|| {
                t.strip_prefix("cfg:ChartOfCharacteristicTypesObject.")
                    .map(|n| ("ChartOfCharacteristicTypes", n))
            })
            .or_else(|| {
                t.strip_prefix("cfg:ChartOfAccountsObject.")
                    .map(|n| ("ChartOfAccounts", n))
            })
    }) else {
        return Ok(Vec::new());
    };
    let hidden = navigator_hidden(text);
    let owner_ref = format!("{owner_kind}.{cat}");
    let ref_type = format!("cfg:{owner_kind}Ref.{cat}");
    let ref_type = ref_type.as_str();
    let data_path = format!("{}.Ссылка", main.name);

    let uses_std = |o: &md_model::MdObject| {
        !matches!(
            o.prop("UseStandardCommands"),
            Some(md_model::Value::Bool(false))
        )
    };
    let mut catalogs: Vec<&md_model::MdObject> = cfg
        .objects
        .iter()
        .filter(|o| {
            o.kind == MdKind::Catalog
                && uses_std(o)
                && !rights.is_nav_denied(o.id)
                && matches!(
                    o.prop("Owners"),
                    Some(md_model::Value::RefList(list)) if list.iter().any(|r| r.name == owner_ref)
                )
        })
        .collect();
    catalogs.sort_by(|a, b| a.name.cmp(&b.name));
    if folder {
        if let Some(o) = catalogs.iter().find(|o| {
            !matches!(o.prop("SubordinationUse"), None | Some(md_model::Value::Text(_)))
                || matches!(o.prop("SubordinationUse"), Some(md_model::Value::Text(t)) if t != "ToItems")
        }) {
            return Err(DescrError::Unobserved(format!(
                "the group form of {cat}: the catalog {} subordinate to its groups",
                o.name
            )));
        }
        return Ok(Vec::new());
    }

    let mut registers: Vec<(&md_model::MdObject, &md_model::Child)> = cfg
        .objects
        .iter()
        .filter(|o| {
            o.kind == MdKind::InformationRegister && uses_std(o) && !rights.is_nav_denied(o.id)
        })
        .flat_map(|o| {
            o.children.iter().filter_map(move |d| {
                let master = d.tag == md_model::ChildTag::Dimension
                    && matches!(d.prop("Master"), Some(md_model::Value::Bool(true)));
                let matches_ref = master
                    && d.type_desc().is_some_and(|t| {
                        t.types
                            .iter()
                            .any(|r| r.name.legacy_qname().as_deref() == Some(ref_type))
                    });
                matches_ref.then_some((o, d))
            })
        })
        .collect();
    registers
        .sort_by(|(ao, ad), (bo, bd)| ao.name.cmp(&bo.name).then_with(|| ad.name.cmp(&bd.name)));

    let mut criteria: Vec<&md_model::MdObject> = cfg
        .objects
        .iter()
        .filter(|o| {
            o.kind == MdKind::FilterCriterion
                && !rights.is_nav_denied(o.id)
                && matches!(o.prop("Type"), Some(md_model::Value::Type(t)) if t.types.iter().any(|r| r.name.legacy_qname().as_deref() == Some(ref_type)))
        })
        .collect();
    criteria.sort_by(|a, b| a.name.cmp(&b.name));

    let entries = interface_entries(text, "NavigationPanel");
    let mut all: Vec<(Vec<u16>, String, (String, super::autoitems::AutoItem))> =
        Vec::with_capacity(criteria.len() + catalogs.len() + registers.len());
    let mut put = |cmd_ref: String, title: String, comp_id: String, b| {
        all.push((super::autoitems::title_key(&title), comp_id, (cmd_ref, b)));
    };
    for o in criteria {
        let cmd_ref = format!("FilterCriterion.{}.StandardCommand.OpenByValue", o.name);
        let mut b = super::autoitems::AutoItem::button(
            format!("КритерийОтбора{}ОткрытьПоЗначениюNavigator", o.name),
            "",
        );
        b.command = Some(format!("0:{}", o.id));
        b.auto_cmds = true;
        b.data_path = Some(data_path.clone());
        b.user_hidden = hidden.iter().any(|h| h == &cmd_ref);
        put(
            cmd_ref,
            super::autoitems::list_command_title(o),
            format!("0:{}", o.id),
            b,
        );
    }
    for o in catalogs {
        let cmd_ref = format!("Catalog.{}.StandardCommand.OpenByValue", o.name);
        let mut b = super::autoitems::AutoItem::button(
            format!("Справочник{}ОткрытьПоЗначениюNavigator", o.name),
            "",
        );
        b.command = Some(format!("4:{}", o.id));
        b.auto_cmds = true;
        b.data_path = Some(data_path.clone());
        b.user_hidden = hidden.iter().any(|h| h == &cmd_ref);
        put(
            cmd_ref,
            super::autoitems::list_command_title(o),
            format!("4:{}", o.id),
            b,
        );
    }
    for (o, d) in registers {
        let cmd_ref = format!(
            "InformationRegister.{}.StandardCommand.OpenByValue.{}",
            o.name, d.name
        );
        let mut b = super::autoitems::AutoItem::button(
            format!(
                "РегистрСведений{}ОткрытьПоЗначению{}Navigator",
                o.name, d.name
            ),
            "",
        );
        b.command = Some(format!("3:{}", o.id));
        b.auto_cmds = true;
        b.data_path = Some(data_path.clone());
        b.user_hidden = hidden.iter().any(|h| h == &cmd_ref);
        put(
            cmd_ref,
            super::autoitems::list_command_title(o),
            format!("3:{}", o.id),
            b,
        );
    }
    if let Some(me) = cfg
        .objects
        .iter()
        .find(|o| o.kind.as_str() == owner_kind && o.name == cat)
    {
        for (cmd_ref, title, comp_id, mut b) in
            super::autoitems::navigation_goto_commands(cfg, me, &rights.cmd_denied, &entries)
        {
            b.command = Some(comp_id.clone());
            b.title = String::new();
            b.auto_cmds = true;
            b.data_path = Some(data_path.clone());
            put(cmd_ref, title, comp_id, b);
        }
    }
    all.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    Ok(super::autoitems::goto_by_entries(
        all.into_iter().map(|(_, _, b)| b).collect(),
        &entries,
    ))
}

fn navigator_goto_document(
    cfg: &Configuration,
    doc: &str,
    main: &str,
    text: &str,
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let Some(d) = cfg
        .objects
        .iter()
        .find(|o| o.kind == MdKind::Document && o.name == doc)
    else {
        return Ok(Vec::new());
    };
    let records: Vec<String> = match d.prop("RegisterRecords") {
        Some(md_model::Value::RefList(l)) => l.iter().map(|r| r.name.clone()).collect(),
        _ => Vec::new(),
    };
    let mut registers = Vec::new();
    for r in &records {
        let Some(name) = r.strip_prefix("AccumulationRegister.") else {
            continue;
        };
        if let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::AccumulationRegister && o.name == name)
        {
            registers.push(o);
        }
    }
    registers.sort_by(|a, b| a.name.cmp(&b.name));
    let hidden = navigator_hidden(text);
    let data_path = format!("{main}.Ссылка");
    Ok(registers
        .into_iter()
        .map(|o| {
            let mut b = super::autoitems::AutoItem::button(
                format!("РегистрНакопления{}ОткрытьПоРегистраторуNavigator", o.name),
                "",
            );
            b.command = Some(format!("1:{}", o.id));
            b.auto_cmds = true;
            b.data_path = Some(data_path.clone());
            let cmd_ref = format!(
                "AccumulationRegister.{}.StandardCommand.OpenByRecorder",
                o.name
            );
            b.user_hidden = hidden.iter().any(|h| h == &cmd_ref);
            b
        })
        .collect())
}

fn navigator_hidden(text: &str) -> Vec<String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let child_text = |n: roxmltree::Node, name: &str| {
        n.children()
            .find(|c| c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    };
    let Some(panel) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "CommandInterface")
        .and_then(|ci| {
            ci.children()
                .find(|c| c.tag_name().name() == "NavigationPanel")
        })
    else {
        return Vec::new();
    };
    panel
        .children()
        .filter(|n| n.tag_name().name() == "Item")
        .filter(|n| {
            n.children()
                .find(|c| c.tag_name().name() == "Visible")
                .and_then(|v| child_text(v, "Common"))
                .as_deref()
                == Some("false")
        })
        .filter_map(|n| child_text(n, "Command"))
        .collect()
}

fn write_form_bar(out: &mut String, cx: &Ctx, bar: &Item, auto: &[super::autoitems::AutoItem]) {
    let _deeper = Deeper::new(cx);
    let id = bar.id.to_string();
    open(
        out,
        "lf:autoCommandBar",
        &[
            ("id", &id),
            (
                "name",
                if bar.name.is_empty() {
                    "ФормаКоманднаяПанель"
                } else {
                    &bar.name
                },
            ),
            ("kind", "AutoCommandBar"),
        ],
        false,
    );
    let unfilled = cx.prop(&bar.name, "Autofill") == Some("false");
    if cx.platform || unfilled {
        let mut a: Vec<(&str, &str)> = Vec::new();
        if let Some(h) = cx.prop(&bar.name, "HorizontalAlign") {
            a.push(("hAlign", h));
        }
        if let Some(m) = cx.prop(&bar.name, "AppearanceMode").filter(|_| cx.platform) {
            a.push(("apMode", m));
        }
        if unfilled {
            a.push(("fillStd", "false"));
        }
        if !a.is_empty() {
            leaf(out, "lf:autoMenuData", &a, "");
        }
    }
    write_filled(out, cx, &bar.children, auto);
    end(out, "lf:autoCommandBar");
}

fn write_filled(out: &mut String, cx: &Ctx, own: &[Item], auto: &[super::autoitems::AutoItem]) {
    let place = auto.iter().position(|a| a.name.is_empty());
    let tail_ids: i32 = place.map_or(0, |p| auto[p + 1..].iter().map(ids_of).sum());
    let mut tail_start = None;
    for (k, a) in auto.iter().enumerate() {
        if a.after_tail && tail_start.is_none() && tail_ids > 0 {
            tail_start = Some(cx.next_id.get());
            cx.next_id.set(cx.next_id.get() + tail_ids);
        }
        if a.name.is_empty() {
            for c in own {
                write_item(out, cx, c);
            }
        } else if let Some(start) = tail_start.filter(|_| place.is_some_and(|p| k > p)) {
            let resume = cx.next_id.get();
            cx.next_id.set(start);
            write_auto(out, cx, a);
            tail_start = Some(cx.next_id.get());
            cx.next_id.set(resume);
        } else {
            write_auto(out, cx, a);
        }
    }
    if !auto.iter().any(|a| a.name.is_empty()) {
        for c in own {
            write_item(out, cx, c);
        }
    }
}

fn reserve_nested_sources(cx: &Ctx, items: &[Item]) {
    for it in items {
        reserve_nested_sources(cx, &it.children);
        if let Some((_, _, auto)) = cx.source_bars.iter().find(|(b, _, _)| *b == it.name)
            && !cx.source_starts.borrow().contains_key(&it.name)
        {
            let start = cx.next_id.get();
            cx.next_id.set(start + auto.iter().map(ids_of).sum::<i32>());
            cx.source_starts.borrow_mut().insert(it.name.clone(), start);
        }
    }
}

fn has_source(cx: &Ctx, items: &[Item]) -> bool {
    items.iter().any(|it| {
        cx.source_bars.iter().any(|(b, _, _)| *b == it.name) || has_source(cx, &it.children)
    })
}

fn reserve_menu_groups(cx: &Ctx, t: &super::autoitems::TableItems, items: &[Item]) {
    for it in items {
        reserve_menu_groups(cx, t, &it.children);
        if let Some((_, auto)) = t
            .menu_groups
            .iter()
            .chain(&t.menu_globals)
            .find(|(g, _)| *g == it.name)
        {
            let start = cx.next_id.get();
            cx.next_id.set(start + auto.iter().map(ids_of).sum::<i32>());
            cx.source_starts.borrow_mut().insert(it.name.clone(), start);
        }
    }
}

fn ids_of(a: &super::autoitems::AutoItem) -> i32 {
    2 + a.children.iter().map(ids_of).sum::<i32>()
}

fn max_id(items: &[Item]) -> i32 {
    items
        .iter()
        .map(|i| i.id.max(max_id(&i.children)).max(max_id(&i.parts)))
        .max()
        .unwrap_or(0)
}

pub(crate) fn form_prop(text: &str, name: &str) -> Option<String> {
    let doc = xml_tree::parse(text).ok()?;
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name() == name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
}

const FORM_COMMANDS: [(&str, &str); 14] = [
    ("CustomizeForm", "198ea630-fda2-4cda-8a23-f999f4c67ee6"),
    ("Abort", "3f01ed62-97f8-465b-b4f7-6517ac2bc994"),
    ("Cancel", "679b62d9-ff72-4329-bf3a-c0c32b311dd2"),
    ("Close", "3772996b-41f4-4c47-a5a8-ea397db424ae"),
    ("Help", "39bb0fe9-771d-4dd5-8a6e-2d16984523af"),
    ("Ignore", "d7e9e72c-8fa7-430c-a3e9-aeadfd57dfc7"),
    ("No", "06ee6a21-061e-47f8-81c5-92ae8b8f3b5d"),
    ("OK", "f3613d5c-20c6-46e5-b4d5-7d712ece1296"),
    ("RestoreValues", "71e0226e-ebb2-4e33-8745-0a94a01bbf15"),
    ("Retry", "5174ad3f-0569-42fd-8adf-011d8206db6c"),
    ("SaveValues", "239f0103-8de9-4fdf-b485-eb5531da7e51"),
    ("Yes", "5d41082e-9619-42ec-b96f-98b082b3a2f0"),
    (
        "OpenFromStandaloneServer",
        "0ea1a92b-3477-44dd-b152-ea7d411f1c5d",
    ),
    ("OpenFromMainServer", "573e81b7-57eb-45f0-ba4d-ada7c2537a2d"),
];

const LIST_FORM_COMMANDS: [(&str, &str); 30] = [
    ("Choose", "8e2b82cf-d1ea-46b2-afdf-a8d64e66ea2b"),
    (
        "ShowMultipleSelection",
        "9fea4ba9-7d33-47d4-a271-cb54df4a9b74",
    ),
    ("Create", "4f834c38-add1-45e4-a9f3-cefe3efac5c9"),
    ("CreateByParameter", "0ce53bd5-a3c5-43e0-b051-54c835a87be5"),
    ("CreateFolder", "d8772fd1-a3bf-417d-8334-c49968dbb45e"),
    ("Copy", "342c531d-dc73-458a-8ac4-6a746916a33b"),
    ("Change", "6886601d-276c-4d3f-af0a-05c586025608"),
    ("SetDeletionMark", "2e86453d-8958-4c9a-a1b4-b15215eedc2e"),
    ("Delete", "3dd3bd8a-ac1e-44d6-ac83-e7802642a5e2"),
    ("Refresh", "fd8f031f-c168-4e1b-8b0c-15eb3057e688"),
    ("HierarchicalList", "ffc5e8d5-40a7-4893-a590-49bd588f9466"),
    ("List", "a2b927a1-35af-43e3-af73-4af22ac2c0fa"),
    ("Tree", "0b83270d-7f95-4cdd-93c3-342d7991fed5"),
    ("MoveItem", "39c6a2fb-45cc-41b1-853f-967fb68aa1df"),
    ("LevelDown", "aa042316-63ba-4f10-8d39-3935474562d0"),
    ("LevelUp", "e44f9b41-bf53-4837-b4d4-f0ff9cdf0feb"),
    ("SetDateInterval", "eb880cb2-a91f-4ad6-afb7-f0e6d7a1b111"),
    ("Post", "4c569466-1af5-4fc1-9b63-7bf6493097bf"),
    ("UndoPosting", "441362c1-0c86-4f73-bf50-6e1048a2db73"),
    ("FindByCurrentValue", "b520ca45-d8db-4982-b128-bb42a6afd911"),
    ("Find", "bdefa701-6685-453e-a02a-3683d0cc16d3"),
    ("CancelSearch", "96e0bc70-f8ff-4732-8119-060923203629"),
    ("ChangeHistory", "c9abb6b0-eafd-4505-8312-9a7b6888cbf3"),
    ("GetURL", "9885f4b6-d830-435f-a0e3-6b70ffe0f85c"),
    ("ListSettings", "1c00edb8-a826-4855-9bde-94dbc5f620e5"),
    (
        "LoadDynamicListSettings",
        "952c2984-9955-415a-8235-5c710aabe732",
    ),
    (
        "SaveDynamicListSettings",
        "d5c3842d-7252-4370-9174-756a6cc553e5",
    ),
    (
        "DynamicListStandardSettings",
        "d603a249-6eb3-4e38-bb2d-a8a86a8ab156",
    ),
    ("OutputList", "9758d344-4b1d-4dc9-80bd-81060bc18b2a"),
    ("CustomizeForm", "198ea630-fda2-4cda-8a23-f999f4c67ee6"),
];

const OBJECT_FORM_COMMANDS: [(&str, &str); 11] = [
    ("WriteAndClose", "32df4349-2607-4c2b-a4b9-bca4a1a28bd7"),
    ("Write", "fe558fde-99b3-45d0-a060-9fc2905309f6"),
    ("PostAndClose", "87317f86-057f-477e-9045-2da4e4980199"),
    ("Reread", "1f317795-c420-4a30-b594-c492abc55f7a"),
    ("Copy", "68baa1bc-edd1-4d9b-ad80-1d53fb8a7988"),
    ("SetDeletionMark", "827b541d-30c1-4f06-aecf-92aa496a0835"),
    ("Delete", "c32d43de-b820-49d0-bf7a-d70829f48f40"),
    ("Post", "3b8cedbc-8e74-4017-b901-d14b09f32f7a"),
    ("UndoPosting", "389ef1f1-97ce-4326-adf5-886b2dead75c"),
    ("ShowInList", "3a17e914-ec6a-4280-b4df-78914f40522b"),
    ("ChangeHistory", "174e58ce-82ad-4787-b956-9367937f7971"),
];

const REPORT_FORM_COMMANDS: [(&str, &str); 17] = [
    ("Generate", "b5e6da6b-cec4-450c-876a-6a5f0837f6cc"),
    ("ChangeVariant", "fb9d7977-258a-440a-9b59-0a650c86f6a2"),
    ("LoadVariant", "b08b7a35-583a-4756-b814-0436ff9139c0"),
    ("SaveVariant", "9bffcf73-7b1d-4a8d-bf23-5e051af3ee29"),
    ("ReportSettings", "0fb774df-ec1c-4e23-9ed1-e089974f74bf"),
    ("LoadReportSettings", "b0c9afb6-320c-4e36-be21-8f6d48116415"),
    ("SaveReportSettings", "7910bb04-ddcc-4e5d-89f0-104c6ad0f187"),
    ("StandardSettings", "c8f1bd8c-b4d1-46d5-97b3-929b5606b6c3"),
    (
        "ChangeSettingsStructure",
        "3ea8bf45-5f33-4545-a3bb-29f80666b627",
    ),
    (
        "ClearChartAppearance",
        "77fe7401-0b78-44e2-be82-9a5b2b760070",
    ),
    ("NewWindow", "03df6ee5-883c-4cc6-b319-d886d1a9b2c8"),
    ("Save", "a6d73055-3730-42e7-8934-3145ee987141"),
    ("Print", "a11fe36e-0b45-4c07-80b3-2346b660a51e"),
    ("Preview", "1ba5803f-cfd6-4fd4-b31f-8f98015de04d"),
    ("CompactViewMode", "45bea91e-d9e5-4756-b5e6-375ab84b6903"),
    ("EndEdit", "74c1abd6-b274-4654-baf0-7b8418b792ea"),
    ("CancelEdit", "8149a06a-dbf3-4d4d-a275-5385a4196fc7"),
];

fn excluded_command_id(name: &str, main: &str) -> Option<&'static str> {
    if let Some((_, id)) = FORM_COMMANDS.iter().find(|(c, _)| *c == name) {
        return Some(id);
    }
    if name == "Delete" && main == "cfg:DynamicList:InformationRegister" {
        return Some("1cc781aa-f32b-4dc7-996a-6c38c3deda5c");
    }
    let table: &[(&str, &str)] = match main {
        m if m.starts_with("cfg:DynamicList") => &LIST_FORM_COMMANDS,
        "cfg:CatalogObject"
        | "cfg:ChartOfCharacteristicTypesObject"
        | "cfg:ChartOfAccountsObject"
        | "cfg:DocumentObject" => &OBJECT_FORM_COMMANDS,
        "cfg:ReportObject" => &REPORT_FORM_COMMANDS,
        _ => return None,
    };
    table.iter().find(|(c, _)| *c == name).map(|(_, id)| *id)
}

fn standard_form_command(name: &str, main: &str) -> Option<&'static str> {
    if let Some(id) = excluded_command_id(name, main) {
        return Some(id);
    }
    Some(match (name, main) {
        ("CustomizeForm", _) => "198ea630-fda2-4cda-8a23-f999f4c67ee6",
        ("WriteAndClose", "cfg:ConstantsSet") => "32df4349-2607-4c2b-a4b9-bca4a1a28bd7",
        ("Write", "cfg:ConstantsSet") => "fe558fde-99b3-45d0-a060-9fc2905309f6",
        ("Reread", "cfg:ConstantsSet") => "1f317795-c420-4a30-b594-c492abc55f7a",
        _ => return None,
    })
}

const ITEM_COMMANDS: [(&str, &str); 12] = [
    ("CheckAll", "18248aa8-e621-4e19-a611-54fb8923644c"),
    ("UncheckAll", "5048cc44-702b-44e3-8445-9af75c02724d"),
    ("Print", "d673d512-f71a-48a6-ae5d-527a64ffd813"),
    ("Add", "b0016a68-ec64-4e6d-b905-c71fd62efc4c"),
    ("Delete", "8d772f97-c0ef-47c0-9cb0-efea28c61341"),
    ("PrintImmediately", "0e355e57-d603-4ac6-998b-c522c43d3668"),
    ("Preview", "5aa38159-2001-42ae-8451-f8cabe0762c3"),
    ("PageSetup", "41c1bb40-1027-4fd1-a19e-17976100e64b"),
    ("Back", "8e2632b7-adee-4525-9254-7c4d971944de"),
    ("Forward", "1a2d66b8-f9e7-4aa8-bb03-dd83d3259299"),
    ("Today", "8480b02c-2c1d-4f46-9b35-0d9144c066b6"),
    ("OutputList", "49602716-fea6-497f-8047-726404038857"),
];

const DYNAMIC_LIST_COMMANDS: [(&str, &str); 12] = [
    ("Create", "0f8d6d98-2f8b-405a-b8b3-0538e9d95da5"),
    ("Choose", "8969c93a-23e5-4bef-941d-aaef315858d2"),
    ("Copy", "0ae4bea5-23be-42a7-b69e-97b11b29c453"),
    ("Change", "b41f5bbc-ba5d-4888-8cd1-db246a371418"),
    ("SetDeletionMark", "a2f737a8-0114-4e86-a214-45e5c213fa65"),
    ("SetDateInterval", "daa306cd-a78a-4e74-a14c-739daba624cb"),
    ("Find", "c0519548-2a9a-44de-a25e-faf01e089d4d"),
    ("CancelSearch", "44ad3ec9-f3c2-4913-9224-5f9fb6418743"),
    ("Refresh", "403bc6e6-b98e-4181-9f43-9c75cbbf82cf"),
    ("ListSettings", "14559f7c-853c-42a4-9ea1-01546107747b"),
    ("OutputList", "825c1c15-ef8f-47ab-b002-e6b84b3e5b10"),
    ("CopyToClipboard", "88078230-1f6b-415f-99e4-ad2ff73810cf"),
];

const COLLECTION_COMMANDS: [(&str, &str); 4] = [
    ("Find", "c0519548-2a9a-44de-a25e-faf01e089d4d"),
    ("CancelSearch", "44ad3ec9-f3c2-4913-9224-5f9fb6418743"),
    ("CopyToClipboard", "88078230-1f6b-415f-99e4-ad2ff73810cf"),
    ("Choose", "8969c93a-23e5-4bef-941d-aaef315858d2"),
];

const FILTER_TABLE_COMMANDS: [(&str, &str); 20] = [
    ("AddFilterItem", "fca750bc-4fb6-40e2-ae0f-e818939a32e7"),
    ("AddFilterItemGroup", "a5fdef31-bbf0-4a9d-98aa-fd5fd8f1344a"),
    ("AddMultiple", "6db04d66-8367-4b9d-a368-16742c09f654"),
    ("Change", "b41f5bbc-ba5d-4888-8cd1-db246a371418"),
    ("CheckAll", "18248aa8-e621-4e19-a611-54fb8923644c"),
    ("Copy", "0ae4bea5-23be-42a7-b69e-97b11b29c453"),
    ("Delete", "8d772f97-c0ef-47c0-9cb0-efea28c61341"),
    ("Detailed", "e6900951-1a42-4397-bf00-cabb2cd7ad6d"),
    ("EndEdit", "9ef79140-3de6-436a-8dda-610bb963f5db"),
    ("GroupFilterItems", "4a817da0-5797-4e16-906f-02fb869e1873"),
    ("HierarchicalList", "01833a5a-6553-4c49-b445-095018107bb5"),
    ("List", "0d0249a4-2b2f-4fc0-a66f-b36f9494b3cc"),
    ("MoveDown", "fa51b106-eae6-44c7-8054-76cbb3100603"),
    ("MoveUp", "37740564-9e86-44a0-bea9-3f485a5a3f91"),
    ("SetPresentation", "7d4db5ed-0981-4020-b3b8-886b7165ba05"),
    ("Tree", "05468165-f954-45a5-84f2-6641c51f9f23"),
    ("UncheckAll", "5048cc44-702b-44e3-8445-9af75c02724d"),
    ("Ungroup", "82b88a24-2856-484a-afd9-55a15bdf9785"),
    ("UseFieldAsValue", "d7e55d2e-bfea-4d80-b4ad-a1bb31ec2147"),
    (
        "UserSettingItemProperties",
        "1f1e900a-8488-4159-81be-9704eb96906d",
    ),
];

const SPREADSHEET_COMMANDS: [(&str, &str); 71] = [
    ("AlignCenter", "ab0ebc39-68ee-4034-b2f4-43eee55bd651"),
    ("AlignJustify", "56ae90b6-588f-406e-919c-cc5cc7f86297"),
    ("AlignLeft", "87ecfbdd-8e2b-4ba2-a315-0897020f382f"),
    ("AlignRight", "e428af27-c4f7-4577-b80e-95a79f94322d"),
    ("BackColor", "17724105-6e59-4d52-8a42-cf0fb4838037"),
    ("Bold", "f20eefc2-f819-4ab1-be67-87b3ca2e26e6"),
    ("BorderAll", "4efdcc95-9f24-4652-a5ed-febfaa51f135"),
    ("BorderBottom", "5ff37d88-ba18-428c-bf49-9ccde4c46268"),
    ("BorderColor", "c1c95e8a-37b4-477c-9df1-7bc0fdbc1bd3"),
    ("BorderInside", "c4713141-07d1-411f-8804-172d4b8c4f01"),
    ("BorderLeft", "635136cc-3a47-43d1-8893-d7d536bf37c4"),
    ("BorderNone", "1177792e-7da2-4755-81a9-997f2d0e3dce"),
    ("BorderOutline", "05183b65-aa1f-401c-ac34-d99a6ff4ff60"),
    ("BorderRight", "e05dddd1-40ad-44a2-8ae7-0a551f0b1809"),
    ("BorderTop", "81be7ad1-a93f-4936-92d0-d59c10213f28"),
    ("ClearAll", "59e67a77-8141-42cf-b062-7cb92e210b6d"),
    ("ClearContent", "7eae9c22-db31-4f27-a56a-b4dd62d21a2c"),
    ("CollapseAllGroups", "ff5c34f8-b172-4ef2-91d3-48283a66a725"),
    ("ColumnWidth", "97407339-2c9f-400b-bd5b-3d97b6d00c21"),
    ("CopyToClipboard", "1ba33890-92e9-42a3-95bd-a5c783f46d55"),
    ("DeleteColumns", "202efa3a-32e6-482c-8bc9-1a596bdd57f4"),
    ("DeleteComment", "531b9a9b-e4b3-4fe2-9562-1ff678c6d73d"),
    ("DeleteRows", "7b63d2c2-5b6b-472e-8f6c-7438d952be73"),
    ("Edit", "5c52ec51-6000-4190-b8c8-bd6201a271f5"),
    ("Ellipse", "93d90e38-02a4-42f8-828a-2798f51c4500"),
    ("ExpandAllGroups", "12acffde-8389-4e5e-bd86-ff248262d84a"),
    ("Find", "0cf34151-92d3-42fd-954f-5938433908a4"),
    ("FindNext", "29fc1bfc-7bf8-4849-9b4b-3e42d12ebcbb"),
    ("FindPrevious", "474180f3-c5bd-49bf-bfd4-fddb03918295"),
    ("FixTable", "b34f83ab-1cd7-41b1-89bd-dd0804a47b26"),
    ("Font", "05e95a55-947e-4dde-a657-16ec11750a2f"),
    ("GoToCell", "25d773e7-9961-49fc-a9c8-527079090143"),
    ("Group", "e406e2a0-f06b-4402-b8c3-9017c95df44c"),
    ("Hide", "b573b54a-ce87-4078-bd21-4f06709157c6"),
    ("InsertColumnsLeft", "468dca2b-17be-4657-bae8-64b94fcf6187"),
    ("InsertColumnsRight", "0a2d962b-5178-4fce-983b-19068b919f41"),
    ("InsertComment", "ed6630f2-c296-43dd-b408-d370513fcebc"),
    ("InsertRows", "e5c3a5a6-695d-41bf-9c88-4367fd2a2a6e"),
    ("InsertRowsBottom", "1d6dbce7-a813-437b-89b8-450319ed13bd"),
    ("InsertRowsTop", "4ecc8cf1-2a26-446f-9fb6-93db4ffee068"),
    ("Italic", "a8631f01-318a-4da2-80a9-9075c7524463"),
    ("Line", "c9b9e671-7c9b-44b5-97e9-dd1ee51a1bfd"),
    ("Merge", "f4df676f-eefb-48bd-9117-83ee6c207cb5"),
    ("PageSetup", "41c1bb40-1027-4fd1-a19e-17976100e64b"),
    ("PasteFromClipboard", "edf14e37-e755-4d1c-970c-48ed776e3a0e"),
    ("Picture", "a97ea34e-7af2-412c-aa9d-b3393b1914ac"),
    ("Preview", "5aa38159-2001-42ae-8451-f8cabe0762c3"),
    ("Print", "d673d512-f71a-48a6-ae5d-527a64ffd813"),
    ("PrintImmediately", "0e355e57-d603-4ac6-998b-c522c43d3668"),
    ("Properties", "be8800c3-8ccf-444a-bbf0-8f3078ff0ded"),
    ("Rectangle", "852f0fba-4338-4c43-a2da-851fcffd07bb"),
    ("Redo", "6f1ea963-0807-4de8-b544-b5666f500b05"),
    ("RemoveName", "adc3d2d0-4d84-4038-a453-ab5d693a60bd"),
    ("RowHeight", "17b9f6bb-74b3-439d-b719-eb236b2fe001"),
    ("Save", "d8e20c4d-3519-49aa-80e5-d6d66fee741a"),
    ("SaveAs", "999b786e-0534-4fca-8b62-f706d5336798"),
    ("SelectAll", "cca9b248-5f35-477f-a49d-95da3b7becad"),
    ("SetName", "5ce7de77-4796-41a0-beb3-7dc420053639"),
    ("Show", "1b680da5-a5ca-4ea7-8db9-df079de39b61"),
    ("ShowGrid", "83c3121e-60cc-4b47-a296-0c1976f0d766"),
    ("ShowGroups", "b55ad06a-ee91-4435-a747-6f51884772d9"),
    ("ShowHeaders", "4a9ec98e-c814-47b6-911f-694effc10fc5"),
    ("SplitCell", "02bdf755-7bc7-4e41-a199-f65cef10e6bc"),
    ("Text", "80455469-5f1c-4817-a992-756dfee9138f"),
    ("TextColor", "71007f7d-1995-44aa-9125-9926e70a35b5"),
    ("ThickBorderBottom", "65ee8b9b-8a0a-4de8-9a71-3a7a8c43c4ba"),
    ("ThickBorderOutline", "08872d94-c57a-470f-a050-0d4d81765df2"),
    ("ThickBorderTop", "a01654df-d7f1-4ec5-8b03-258d953de2e7"),
    ("Underline", "85bd789b-0047-46f9-9b2e-845907fc1b1d"),
    ("Undo", "f5814962-2bef-43dd-b633-a193d4b0970e"),
    ("Ungroup", "88a56d46-abff-4925-91a2-6592a4664912"),
];

fn label_font(cx: &Ctx, name: &str) -> Option<String> {
    font_of(cx, name, "Font@", "lf:fnt")
}

fn font_of(cx: &Ctx, name: &str, prefix: &str, tag: &str) -> Option<String> {
    let attrs: Vec<(&str, &str)> = cx
        .xml
        .get(name)?
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix(prefix)?, v.as_str())))
        .collect();
    let mut all = Vec::new();
    match attrs.iter().find(|(k, _)| *k == "ref").map(|(_, v)| *v) {
        Some(reference) => all.push(match reference.split_once(':')?.0 {
            "style" => ("xmlns:style", "http://v8.1c.ru/8.1/data/ui/style"),
            "sys" => ("xmlns:sys", "http://v8.1c.ru/8.1/data/ui/fonts/system"),
            _ => return None,
        }),
        None if attrs
            .iter()
            .all(|a| matches!(*a, ("kind", "AutoFont") | ("scale", "100"))) =>
        {
            return None;
        }
        None => {}
    }
    all.extend(attrs);
    let mut out = String::new();
    leaf(&mut out, tag, &all, "");
    Some(out)
}

fn color_of(cx: &Ctx, name: &str, prop: &str, tag: &str, depth: usize) -> String {
    let mut out = String::new();
    if let Some(c) = cx.prop(name, prop).filter(|c| *c != "auto") {
        write_radio_color(&mut out, tag, c, depth);
    }
    out
}

fn border_of(cx: &Ctx, name: &str) -> String {
    let width = cx.prop(name, "Border#width").unwrap_or("1");
    match cx.prop(name, "Border#style") {
        Some(style) if style != "WithoutBorder" || width != "1" => format!(
            "<lf:brd width=\"{width}\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" \
xsi:type=\"ControlBorderType\">{style}</style></lf:brd>"
        ),
        _ => String::new(),
    }
}

fn events_of(it: &Item, ids: &[(&str, &str)]) -> String {
    let mut found: Vec<(&str, &str)> = it
        .props
        .events
        .iter()
        .filter_map(|(e, h)| Some((ids.iter().find(|(n, _)| n == e)?.1, h.as_str())))
        .collect();
    found.sort_unstable();
    let mut out = String::new();
    for (id, handler) in found {
        open(&mut out, "lf:event", &[("id", id)], false);
        out.push_str("<lf:handlers>");
        leaf(
            &mut out,
            "lf:handler",
            &[("handlerName", handler), ("callType", "Before")],
            "",
        );
        out.push_str("</lf:handlers>");
        end(&mut out, "lf:event");
    }
    out
}

const PAGES_EVENTS: &[(&str, &str)] = &[(
    "OnCurrentPageChange",
    "526c501f-ed3f-4db4-8731-fd0324707501",
)];

const CALENDAR_EVENTS: &[(&str, &str)] = &[
    ("Selection", "2feb1ee9-b750-4352-bb4c-67ba1c608dc6"),
    ("OnActivateDate", "3793cac5-9f9a-4b7c-adda-386e5cccf794"),
];
const PLANNER_EVENTS: &[(&str, &str)] = &[
    ("TimeScaleItemClick", "182ec253-1e88-4cf8-a120-a036f526aa47"),
    ("BeforeCreate", "2c8ad9e0-53f0-406d-9c8b-460f6cb6fd74"),
    ("InsideDragCheck", "42e99a57-7fb6-4457-a5c9-7087fb362737"),
    ("DimensionItemClick", "53d8653f-e73c-44f4-957c-0ecc97f3ed89"),
    (
        "OnCurrentRepresentationPeriodChange",
        "5e6c8466-44d0-4fd0-8d87-ac749c16ff60",
    ),
    ("OnEditEnd", "68fc3ed6-a517-4843-a7a4-473cf4e27209"),
    (
        "WrappedTimeScaleHeaderClick",
        "6c3798f2-424e-47d8-bd3a-41c7864ac414",
    ),
    ("BeforeDelete", "6f758c30-b414-4949-a236-584bccb0102a"),
    ("BeforeStartEdit", "82f5f464-5aa5-4efc-9813-51432c74ff8e"),
    (
        "CommandGenerateProcessing",
        "b34abb58-ee89-4119-945c-6432e9ef04a9",
    ),
    (
        "BeforeStartQuickEdit",
        "b56fa930-855b-4e67-a87c-8ea917d1dfab",
    ),
    ("PlannerActionClick", "fd4c4b83-6102-4e5e-a62d-0c75b5479991"),
];

const CHART_EVENTS: &[(&str, &str)] =
    &[("DetailProcessing", "650da4af-3233-4ce0-a1ae-23f87a226eee")];

const INPUT_DATA_EVENTS: &[(&str, &str)] = &[
    ("StartChoice", "1960479b-4d89-4eba-8b39-0aa802020558"),
    ("Clearing", "b50dc41b-c15a-4ebe-a17f-d01e51c47de6"),
    ("AutoComplete", "178a97c4-0ffe-4fcc-93e6-505369939da5"),
    ("TextEditEnd", "c331eb1b-d32b-4533-844c-1276600b64e3"),
    ("EditTextChange", "14256303-d2b7-4a58-bfab-e77493d10a59"),
    ("ChoiceProcessing", "f72043b8-2d79-414e-bc4e-3972fe9dbca1"),
    ("Opening", "ac5a9c5a-5f1d-4fc5-b88c-a187038c16d1"),
    ("Creating", "aeba313d-c467-44b3-b4a2-956340932c8f"),
    (
        "MultipleValueOpening",
        "e6e68c5f-dc83-43c1-b6ca-438be00b77c1",
    ),
    ("MultipleValuesAdd", "9d59f117-9183-4044-be98-829c9cd48754"),
];

const PICTURE_EVENTS: &[(&str, &str)] = &[
    ("Click", PICTURE_CLICK_EVENT),
    ("DragCheck", "0d644ff6-443b-4390-86fa-7f9105e42711"),
    ("Drag", "8ad48496-8d0b-4f6c-ae48-99d95227884b"),
];

const HTML_EVENTS: &[(&str, &str)] = &[
    ("DocumentComplete", "53325f0c-b112-4c44-ab12-5d1ee0b1f07b"),
    ("OnClick", "da8dfb86-c5d1-4e35-a8a4-01b167a60ad3"),
];

const PERIOD_EVENTS: &[(&str, &str)] = &[("Selection", "7bba3e4c-1246-4200-81e4-9721946b5c13")];

const LABEL_CLICK_EVENT: &str = "eba5f295-c611-4dd9-84b5-22911ad60c53";

const LABEL_FIELD_EVENTS: &[(&str, &str)] = &[
    ("Click", LABEL_CLICK_EVENT),
    ("URLProcessing", "509eca20-d6e4-4fef-a0f8-3a6b44c64178"),
];

pub(crate) const DECORATION_CLICK_EVENT: &str = "11707a99-4eb9-4373-bc8c-84891483a034";
pub(crate) const DECORATION_URL_EVENT: &str = "d710ea07-5c96-4c43-ab6e-e138d3653780";
const PICTURE_FIELD_CLICK_EVENT: &str = "996b8c30-7a89-4973-8d56-2c9ce2976695";
pub(crate) const PICTURE_CLICK_EVENT: &str = "9874537f-454c-40ae-83e9-3b9cefbc6d08";

fn field_data_events(it: &Item, platform: bool) -> &'static [(&'static str, &'static str)] {
    match it.kind.xml() {
        "CalendarField" => CALENDAR_EVENTS,
        "PlannerField" => PLANNER_EVENTS,
        "ChartField" => CHART_EVENTS,
        "PeriodField" => PERIOD_EVENTS,
        "HTMLDocumentField" if platform => HTML_EVENTS,
        _ => &[],
    }
}

fn field_data(out: &mut String, cx: &Ctx, it: &Item) {
    let (tag, props): (&str, &[(&str, &str)]) = match it.kind.xml() {
        "CalendarField" => (
            "lf:calendarData",
            &[
                ("Width", "width"),
                ("Height", "height"),
                ("VerticalStretch", "verStretch"),
                ("SelectionMode", "dateSel"),
            ],
        ),
        "PlannerField" => (
            "lf:plannerData",
            &[
                ("Width", "width"),
                ("Height", "height"),
                ("DimensionItemHyperlink", "dimensionItemHyperlink"),
            ],
        ),
        "TextDocumentField" => (
            "lf:textDocData",
            &[("Width", "width"), ("Height", "height")],
        ),
        "ChartField" => ("lf:chartData", &[]),
        "PeriodField" => ("lf:periodData", &[]),
        "HTMLDocumentField" if cx.platform => ("lf:htmlData", &[]),
        _ => return,
    };
    let mut attrs: Vec<(&str, &str)> = props
        .iter()
        .filter_map(|(p, a)| Some((*a, cx.prop(&it.name, p)?)))
        .collect();
    if matches!(
        tag,
        "lf:calendarData" | "lf:chartData" | "lf:periodData" | "lf:htmlData" | "lf:textDocData"
    ) {
        attrs.push(("clearEvents", "true"));
    }
    open(out, tag, &attrs, false);
    if let Some(style) = cx
        .prop(&it.name, "BorderColor")
        .and_then(|c| c.strip_prefix("style:"))
    {
        let n = cx.depth.get() + 2;
        out.push_str(&format!(
            "<lf:brdClr xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{style}</lf:brdClr>"
        ));
    }
    let mut events: Vec<(&str, &str)> = it
        .props
        .events
        .iter()
        .filter_map(|(e, h)| {
            field_data_events(it, cx.platform)
                .iter()
                .find(|(n, _)| n == e)
                .map(|(_, id)| (*id, h.as_str()))
        })
        .collect();
    events.sort_unstable();
    for (id, handler) in events {
        open(out, "lf:event", &[("id", id)], false);
        out.push_str("<lf:handlers>");
        leaf(
            out,
            "lf:handler",
            &[("handlerName", handler), ("callType", "Before")],
            "",
        );
        out.push_str("</lf:handlers>");
        end(out, "lf:event");
    }
    end(out, tag);
}

fn value_list_types(text: &str) -> std::collections::HashMap<String, String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return std::collections::HashMap::new();
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("Attribute"))
        .filter_map(|a| {
            let settings = a.children().find(|c| c.tag_name().name() == "Settings")?;
            let types: Vec<&str> = settings
                .children()
                .filter(|c| c.tag_name().name() == "Type")
                .filter_map(|c| c.text())
                .collect();
            let name = a.attribute("name")?.to_string();
            match types.as_slice() {
                [one] if one.starts_with("v8:") => {
                    let mut inner = String::new();
                    leaf(&mut inner, "v8:Type", &[], one);
                    Some((name, inner))
                }
                ["xs:string"] => {
                    let qual = settings
                        .children()
                        .find(|c| c.tag_name().name() == "StringQualifiers");
                    let len = qual
                        .and_then(|q| q.children().find(|c| c.tag_name().name() == "Length"))
                        .and_then(|n| n.text())
                        .unwrap_or("0");
                    let allowed = qual
                        .and_then(|q| {
                            q.children()
                                .find(|c| c.tag_name().name() == "AllowedLength")
                        })
                        .and_then(|n| n.text())
                        .unwrap_or("Variable");
                    let mut inner = String::new();
                    leaf(&mut inner, "v8:Type", &[], "xs:string");
                    inner.push_str("<v8:StringQualifiers>");
                    leaf(&mut inner, "v8:Length", &[], len);
                    leaf(&mut inner, "v8:AllowedLength", &[], allowed);
                    inner.push_str("</v8:StringQualifiers>");
                    Some((name, inner))
                }
                ["xs:decimal"] => {
                    let qual = settings
                        .children()
                        .find(|c| c.tag_name().name() == "NumberQualifiers");
                    let digits = qual
                        .and_then(|q| q.children().find(|c| c.tag_name().name() == "Digits"))
                        .and_then(|n| n.text())
                        .unwrap_or("10");
                    let frac = qual
                        .and_then(|q| {
                            q.children()
                                .find(|c| c.tag_name().name() == "FractionDigits")
                        })
                        .and_then(|n| n.text())
                        .unwrap_or("0");
                    let sign = qual
                        .and_then(|q| q.children().find(|c| c.tag_name().name() == "AllowedSign"))
                        .and_then(|n| n.text())
                        .unwrap_or("Any");
                    let mut inner = String::new();
                    leaf(&mut inner, "v8:Type", &[], "xs:decimal");
                    inner.push_str("<v8:NumberQualifiers>");
                    leaf(&mut inner, "v8:Digits", &[], digits);
                    leaf(&mut inner, "v8:FractionDigits", &[], frac);
                    leaf(&mut inner, "v8:AllowedSign", &[], sign);
                    inner.push_str("</v8:NumberQualifiers>");
                    Some((name, inner))
                }
                ["xs:boolean"] => {
                    let mut inner = String::new();
                    leaf(&mut inner, "v8:Type", &[], "xs:boolean");
                    Some((name, inner))
                }
                ["xs:dateTime"] => {
                    let qual = settings
                        .children()
                        .find(|c| c.tag_name().name() == "DateQualifiers");
                    let fr = qual
                        .and_then(|q| {
                            q.children()
                                .find(|c| c.tag_name().name() == "DateFractions")
                        })
                        .and_then(|n| n.text())
                        .unwrap_or("DateTime");
                    let mut inner = String::new();
                    leaf(&mut inner, "v8:Type", &[], "xs:dateTime");
                    inner.push_str("<v8:DateQualifiers>");
                    leaf(&mut inner, "v8:DateFractions", &[], fr);
                    inner.push_str("</v8:DateQualifiers>");
                    Some((name, inner))
                }
                _ => None,
            }
        })
        .collect()
}

fn excluded_form_commands(text: &str) -> Vec<String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|n| n.tag_name().name() == "CommandSet")
        .flat_map(|n| n.children())
        .filter(|n| n.tag_name().name() == "ExcludedCommand")
        .filter_map(|n| n.text())
        .map(|t| t.trim().to_string())
        .collect()
}

fn missing_field(cx: &Ctx, it: &Item) -> bool {
    let Some(p) = it.props.data_path.as_deref() else {
        return false;
    };
    if p.starts_with('~') {
        return true;
    }
    let Some((list, field)) = p.split_once('.') else {
        return false;
    };
    let field = field.split('.').next().unwrap_or(field);
    cx.lists.iter().any(|(n, main)| {
        n == list
            && !cx.own_query.iter().any(|q| q == list)
            && super::dlist::main_table(cx.cfg, main).is_ok_and(|t| t.missing(field))
            && !cx
                .manual
                .iter()
                .any(|(l, cols)| l == list && cols.iter().any(|(c, _, _)| c == field))
    })
}

pub(crate) fn field_without_data_path(it: &Item) -> bool {
    (it.kind.xml().ends_with("Field") || matches!(it.kind, ItemKind::Table))
        && it
            .props
            .data_path
            .as_deref()
            .is_none_or(|p| p.trim().is_empty())
}

fn not_made(cx: &Ctx, it: &Item) -> bool {
    if cx.rights.unviewable_items.contains(&it.name)
        || cx.rights.denied_cmd_buttons.contains(&it.name)
    {
        return true;
    }
    if missing_field(cx, it) || field_without_data_path(it) {
        return true;
    }
    if !matches!(it.kind, ItemKind::Button) {
        return false;
    }
    let Some(c) = it.props.command_name.as_deref() else {
        return false;
    };
    if matches!(
        c,
        "0" | "Form.StandardCommand.OpenFromMainServer"
            | "Form.StandardCommand.OpenFromStandaloneServer"
    ) {
        return true;
    }
    let has_button_data_path = it
        .props
        .data_path
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());
    let is_dynamic_list_item = |item_name: &str| -> bool {
        cx.prop(item_name, "DataPath")
            .and_then(|p| path_type(cx.descr, p))
            .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::DYNAMIC_LIST))
    };
    let output_right_denied = |table_name: &str| -> bool {
        table_list_denied(cx, table_name).map_or_else(
            || {
                cx.main_denied.contains(&"OutputList")
                    || cx
                        .rights
                        .list
                        .iter()
                        .any(|e| e.denied.contains(&"OutputList"))
            },
            |d| d.contains(&"OutputList"),
        )
    };
    let table_excludes = |table_name: &str, cmd: &str| -> bool {
        cx.table_excluded
            .get(table_name)
            .is_some_and(|ex| ex.iter().any(|e| e == cmd))
    };
    if let Some((k_str, uuid)) = c.split_once(':')
        && let Ok(k) = k_str.parse::<i32>()
        && brace::Guid::parse(uuid).is_some()
    {
        const OUTPUT_LIST_DL: &str = "825c1c15-ef8f-47ab-b002-e6b84b3e5b10";
        const OUTPUT_LIST_FORM: &str = "9758d344-4b1d-4dc9-80bd-81060bc18b2a";
        const OUTPUT_LIST_COLL: &str = "49602716-fea6-497f-8047-726404038857";
        const CHOOSE_TABLE: &str = "8969c93a-23e5-4bef-941d-aaef315858d2";
        if k == 0 {
            return if uuid.eq_ignore_ascii_case(OUTPUT_LIST_FORM) {
                cx.main_list_attr.is_none()
                    || cx.main_denied.contains(&"OutputList")
                    || cx.form_excluded.iter().any(|e| e == "OutputList")
                    || has_button_data_path
            } else {
                true
            };
        }
        let Some((item_name, _)) = cx.item_ids.iter().find(|(_, id)| **id == k) else {
            return true;
        };
        if uuid.eq_ignore_ascii_case(OUTPUT_LIST_COLL) {
            return is_dynamic_list_item(item_name)
                || cx.spreadsheets.contains_key(item_name)
                || cx.prop(item_name, "DataPath").is_none()
                || table_excludes(item_name, "OutputList")
                || has_button_data_path;
        }
        if uuid.eq_ignore_ascii_case(OUTPUT_LIST_DL) {
            return !is_dynamic_list_item(item_name)
                || output_right_denied(item_name)
                || table_excludes(item_name, "OutputList")
                || has_button_data_path;
        }
        if uuid.eq_ignore_ascii_case(OUTPUT_LIST_FORM) {
            return true;
        }
        if uuid.eq_ignore_ascii_case(CHOOSE_TABLE) {
            return cx.prop(item_name, "ChoiceMode") != Some("true")
                || table_excludes(item_name, "Choose");
        }
        return true;
    }
    if c.parse::<i32>().is_ok() {
        return true;
    }
    if matches!(
        c.rsplit_once(".StandardCommand.").map(|(_, n)| n),
        Some("ShowMultipleSelection" | "ShowRowRearrangement")
    ) {
        return true;
    }
    if let Some(form_cmd) = c.strip_prefix("Form.Command.") {
        return cx.rights.is_form_cmd_denied(form_cmd);
    }
    if let Some(std_cmd) = c.strip_prefix("Form.StandardCommand.") {
        if cx.main_denied.contains(&std_cmd) {
            return true;
        }
        if std_cmd == "OutputList"
            && (cx.main_list_attr.is_none()
                || cx.form_excluded.iter().any(|e| e == "OutputList")
                || has_button_data_path)
        {
            return true;
        }
        if super::session::window_interface(cx.cfg) == "Версия8_5"
            && cx.main_list_attr.is_some()
            && !matches!(
                std_cmd,
                "Help"
                    | "CustomizeForm"
                    | "Close"
                    | "Yes"
                    | "No"
                    | "OK"
                    | "Cancel"
                    | "Abort"
                    | "Retry"
                    | "Ignore"
                    | "SaveValues"
                    | "RestoreValues"
                    | "OpenFromMainServer"
                    | "OpenFromStandaloneServer"
                    | "Create"
                    | "CreateByParameter"
                    | "Choose"
                    | "EditList"
            )
        {
            return true;
        }
        return false;
    }
    if let Some((table, std_cmd)) = c
        .strip_prefix("Form.Item.")
        .and_then(|r| r.split_once(".StandardCommand."))
    {
        if std_cmd == "OutputList" {
            if !cx.item_ids.contains_key(table)
                || cx.spreadsheets.contains_key(table)
                || cx.prop(table, "DataPath").is_none()
                || table_excludes(table, "OutputList")
                || has_button_data_path
            {
                return true;
            }
            if is_dynamic_list_item(table) && output_right_denied(table) {
                return true;
            }
            return false;
        }
        return table_list_denied(cx, table).is_some_and(|d| d.contains(&std_cmd));
    }
    let no_path = it
        .props
        .data_path
        .as_deref()
        .is_none_or(|p| p.trim().is_empty());
    if let Some(common_cmd) = c.strip_prefix("CommonCommand.") {
        if no_path && takes_parameter(cx.cfg, common_cmd) {
            return true;
        }
        return cx
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonCommand && o.name == common_cmd)
            .is_some_and(|o| cx.rights.is_cmd_denied(o.id));
    }
    let parts: Vec<&str> = c.split('.').collect();
    if let [kind, object, "StandardCommand", "CreateBasedOn"] = parts.as_slice() {
        let Some(o) = cfg_object(cx.cfg, kind, object) else {
            return true;
        };
        if matches!(
            o.prop("UseStandardCommands"),
            Some(md_model::Value::Bool(false))
        ) || cx.rights.based_on_denied.contains(&o.id)
        {
            return true;
        }
        let bases = super::autoitems::based_on_refs(o);
        if bases.is_empty() || no_path {
            return true;
        }
        if let Some(dp) = it.props.data_path.as_deref()
            && let Some(param_objects) = data_path_ref_objects(cx, dp)
        {
            return !param_objects.iter().any(|p| bases.iter().any(|b| b == p));
        }
        return false;
    }
    let [kind, object, "Command", command] = parts.as_slice() else {
        return false;
    };
    if *kind == "Form" {
        return false;
    }
    let Some(o) = cfg_object(cx.cfg, kind, object) else {
        return false;
    };
    if let Some(ch) = o.children.iter().find(|ch| ch.name == *command) {
        if cx.rights.is_cmd_denied(ch.id) {
            return true;
        }
        if it.props.data_path.is_none() {
            return ch.prop("CommandParameterType").is_some_and(|v| match v {
                md_model::Value::Type(t) => !t.types.is_empty(),
                md_model::Value::Xml(x) => !x.children.is_empty(),
                _ => false,
            });
        }
    }
    false
}

fn cfg_object<'c>(
    cfg: &'c Configuration,
    kind: &str,
    name: &str,
) -> Option<&'c md_model::MdObject> {
    let k = match kind {
        "Catalog" => MdKind::Catalog,
        "Document" => MdKind::Document,
        "Report" => MdKind::Report,
        "DataProcessor" => MdKind::DataProcessor,
        "InformationRegister" => MdKind::InformationRegister,
        "AccumulationRegister" => MdKind::AccumulationRegister,
        "DocumentJournal" => MdKind::DocumentJournal,
        "FilterCriterion" => MdKind::FilterCriterion,
        "ChartOfCharacteristicTypes" => MdKind::ChartOfCharacteristicTypes,
        "ExchangePlan" => MdKind::ExchangePlan,
        "ChartOfAccounts" => MdKind::ChartOfAccounts,
        "BusinessProcess" => MdKind::BusinessProcess,
        "Task" => MdKind::Task,
        "ChartOfCalculationTypes" => MdKind::ChartOfCalculationTypes,
        _ => return None,
    };
    cfg.objects.iter().find(|o| o.kind == k && o.name == name)
}

fn button_types(cfg: &Configuration, types: &[(String, bool)]) -> Option<Vec<String>> {
    let t = md_model::TypeDescription {
        types: types
            .iter()
            .map(|(name, set)| {
                Some(md_model::TypeRef {
                    name: md_model::XmlTypeName::from_qname(name)?,
                    set: *set,
                    type_id: None,
                })
            })
            .collect::<Option<_>>()?,
        ..Default::default()
    };
    super::cmi::types_are_told(cfg, &t).then(|| super::cmi::client_types(cfg, &t))
}

fn write_command_param(out: &mut String, cfg: &Configuration, it: &Item) {
    use form_model::CommandParameter as P;
    match &it.props.command_parameter {
        Some(P::Object(o))
            if let Some(o) = o
                .split_once('.')
                .and_then(|(kind, name)| cfg_object(cfg, kind, name)) =>
        {
            leaf(
                out,
                "lf:commandParam",
                &[("xsi:type", "v8:UUID")],
                &o.id.to_string(),
            )
        }
        Some(P::Types(types)) => match button_types(cfg, types) {
            Some(types) => {
                out.push_str("<lf:commandParam xsi:type=\"v8:TypeDescription\">");
                for t in &types {
                    leaf(out, "v8:Type", &[], t);
                }
                out.push_str("</lf:commandParam>");
            }
            None => out.push_str("<lf:commandParam xsi:nil=\"true\"/>"),
        },
        _ => out.push_str("<lf:commandParam xsi:nil=\"true\"/>"),
    }
}

fn whole_menu(owner: &str, menu: &Item) -> bool {
    !menu.children.is_empty()
        || menu.props.autofill == Some(false)
        || bsl_prim::fold_name(&menu.name)
            != bsl_prim::fold_name(&format!("{owner}КонтекстноеМеню"))
}

fn write_menu(out: &mut String, cx: &Ctx, menu: &Item) {
    let _deeper = Deeper::new(cx);
    let id = menu.id.to_string();
    let mut attrs = vec![
        ("id", id.as_str()),
        ("name", menu.name.as_str()),
        ("kind", "ContextMenu"),
    ];
    if menu.props.visible == Some(false) {
        attrs.push(("visible", "false"));
    }
    if menu.props.enabled == Some(false) {
        attrs.push(("enabled", "false"));
    }
    let unfilled = menu.props.autofill == Some(false);
    if !unfilled && menu.children.is_empty() {
        leaf(out, "lf:contextMenu", &attrs, "");
        return;
    }
    open(out, "lf:contextMenu", &attrs, false);
    if unfilled {
        out.push_str("<lf:contextMenuData fillStd=\"false\"/>");
    }
    for c in &menu.children {
        write_item(out, cx, c);
    }
    end(out, "lf:contextMenu");
}

fn write_item(out: &mut String, cx: &Ctx, it: &Item) {
    if not_made(cx, it) {
        return;
    }
    let _deeper = Deeper::new(cx);
    let free = cx.free_additions.get(&it.name);
    let own_tooltip = matches!(it.kind, ItemKind::ExtendedTooltip)
        && cx.xml.get(&it.name).is_some_and(|p| !p.is_empty());
    let (tag, kind) = match free {
        Some(f) => ("lf:addition", Some(f.kind.to_string())),
        None if own_tooltip => ("lf:extTooltip", Some("Label".to_string())),
        None => tag_of(it),
    };
    let label_like = tag == "lf:decoration" || tag == "lf:extTooltip";
    let id = it.id.to_string();
    let mut attrs: Vec<(&str, &str)> = vec![("id", &id), ("name", &it.name)];
    if let Some(k) = &kind {
        attrs.push(("kind", k));
    }
    let button_hidden_first = cx.platform && tag == "lf:button" && it.props.visible == Some(false);
    let visible_first = !cx.platform && tag != "lf:table" && tag != "lf:field";
    if visible_first && it.props.visible == Some(false) {
        attrs.push(("visible", "false"));
    }
    if visible_first && cx.user_hidden.contains(&it.name) {
        attrs.push(("userVisible", "false"));
    }
    if tag == "lf:button" {
        if let Some(v) = cx.prop(&it.name, "ToolTipRepresentation") {
            attrs.push(("tooltipRepres", v));
        }
        if let Some(v) = cx.prop(&it.name, "Representation") {
            attrs.push(("repres", v));
        }
        if cx.platform
            && let Some(v) = cx.prop(&it.name, "ShapeRepresentation")
        {
            attrs.push(("shapeRepres", v));
        }
        if button_hidden_first {
            attrs.push(("visible", "false"));
        }
        if cx.prop(&it.name, "DefaultButton") == Some("true") {
            attrs.push(("defButton", "true"));
        }
        if cx.platform && cx.prop(&it.name, "AutoMaxWidth") == Some("false") {
            attrs.push(("autoMaxWidth", "false"));
        }
    }
    if tag == "lf:button"
        && let Some(v) = cx.prop(&it.name, "SkipOnInput")
    {
        attrs.push(("skipOnInput", v));
    }
    if label_like {
        for (attr, prop) in [
            ("width", "Width"),
            ("height", "Height"),
            ("horStretch", "HorizontalStretch"),
            ("verStretch", "VerticalStretch"),
            ("autoMaxWidth", "AutoMaxWidth"),
            ("maxWidth", "MaxWidth"),
            ("minWidth", "MinWidth"),
            ("autoMaxHeight", "AutoMaxHeight"),
            ("maxHeight", "MaxHeight"),
            ("skipOnInput", "SkipOnInput"),
            ("tooltipRepres", "ToolTipRepresentation"),
            ("displayImportance", "@DisplayImportance"),
        ] {
            let default = match attr {
                "width" | "height" | "maxWidth" | "minWidth" | "maxHeight" => Some("0"),
                "autoMaxWidth" | "autoMaxHeight" => Some("true"),
                "horStretch" | "verStretch" | "skipOnInput" | "tooltipRepres" => Some("Auto"),
                _ => None,
            };
            let auto_on = |auto: &str| cx.prop(&it.name, auto) != Some("false");
            if (attr == "maxWidth" && auto_on("AutoMaxWidth"))
                || (attr == "maxHeight" && auto_on("AutoMaxHeight"))
            {
                continue;
            }
            if let Some(v) = cx.prop(&it.name, prop).filter(|v| Some(*v) != default) {
                attrs.push((attr, v));
            }
        }
    }
    if tag == "lf:button"
        && let Some(v) = cx.prop(&it.name, "ButtonImportance")
    {
        attrs.push(("buttonImportance", v));
    }
    let field = tag == "lf:field"
        && (!cx.generated || cx.platform || matches!(it.kind, ItemKind::SpreadSheetDocumentField));
    if field {
        field_attrs(cx, it, &mut attrs);
    } else if !visible_first && cx.user_hidden.contains(&it.name) {
        attrs.push(("userVisible", "false"));
    }
    let list_table = tag == "lf:table"
        && it
            .props
            .data_path
            .as_deref()
            .and_then(|p| path_type(cx.descr, p))
            .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::DYNAMIC_LIST));
    let in_list = it
        .props
        .data_path
        .as_deref()
        .and_then(|p| p.split_once('.'))
        .is_some_and(|(l, _)| cx.lists.iter().any(|(n, _)| n == l));
    if !field
        && cx.generated
        && !cx.platform
        && !cx.record_form
        && !in_list
        && matches!(it.kind, ItemKind::InputField | ItemKind::CheckBoxField)
    {
        attrs.push(("columnEditMode", "EnterOnInput"));
    }
    if tag == "lf:group" && cx.prop(&it.name, "EnableContentChange") == Some("true") {
        attrs.push(("contentChange", "true"));
    }
    if tag == "lf:group" {
        if cx.platform
            && let Some(v) = cx.prop(&it.name, "Height")
        {
            attrs.push(("height", v));
        }
        if let Some(v) = cx.prop(&it.name, "Width") {
            attrs.push(("width", v));
        }
        if let Some(v) = cx.prop(&it.name, "HorizontalStretch") {
            attrs.push(("horStretch", v));
        }
        if let Some(v) = cx.prop(&it.name, "@DisplayImportance") {
            attrs.push(("displayImportance", v));
        }
    }
    if matches!(it.kind, ItemKind::UsualGroup)
        && let Some(v) = cx.prop(&it.name, "VerticalStretch")
    {
        attrs.push(("verStretch", v));
    }
    if tag == "lf:group"
        && let Some(v) = cx
            .prop(&it.name, "ToolTipRepresentation")
            .filter(|v| *v != "Auto")
    {
        attrs.push(("tooltipRepres", v));
    }
    let table = tag == "lf:table";
    let mut value_list_table = false;
    let mut dynamic_list_table = false;
    if table {
        table_attrs(cx, it, &mut attrs);
    }
    let default_item = cx.prop(&it.name, "DefaultItem") == Some("true");
    if default_item && !table && !field {
        attrs.push(("defItem", "true"));
    }
    if !table && !field {
        if it.props.visible == Some(false) && !button_hidden_first && !visible_first {
            attrs.push(("visible", "false"));
        }
        if it.props.enabled == Some(false) {
            attrs.push(("enabled", "false"));
        }
        if it.props.read_only == Some(true) {
            attrs.push(("readOnly", "true"));
        }
        if let Some(v) = cx.prop(&it.name, "GroupHorizontalAlign") {
            attrs.push(("groupHAlign", v));
        }
        if !cx.platform
            && tag == "lf:button"
            && let Some(v) = cx.prop(&it.name, "ShapeRepresentation")
        {
            attrs.push(("shapeRepres", v));
        }
        if let Some(v) = cx.prop(&it.name, "GroupVerticalAlign") {
            attrs.push(("groupVAlign", v));
        }
    }
    if tag == "lf:button"
        && let Some(l) = cx
            .prop(&it.name, "LocationInCommandBar")
            .filter(|l| *l != "Auto")
    {
        attrs.push(("locationInCommandBar", l));
    }
    if tag == "lf:field" && !field {
        attrs.push(("clearEvents", "true"));
    }
    if tag.ends_with("Ref") {
        leaf(out, tag, &attrs, "");
        return;
    }
    if cx.platform
        && matches!(tag, "lf:table" | "lf:button")
        && let Some(at) = attrs
            .iter()
            .position(|(a, v)| *a == "visible" && *v == "false")
    {
        let v = attrs.remove(at);
        let after = attrs
            .iter()
            .position(|(a, _)| matches!(*a, "kind" | "repres"))
            .map_or(0, |i| i + 1);
        attrs.insert(after, v);
    }
    open(out, tag, &attrs, false);
    let column = it
        .props
        .data_path
        .as_deref()
        .filter(|_| tag == "lf:field")
        .and_then(|p| list_column(cx, p))
        .or_else(|| {
            it.props
                .data_path
                .as_deref()
                .filter(|_| tag == "lf:field")
                .and_then(|p| through_ref(cx, p))
        })
        .or_else(|| {
            it.props
                .data_path
                .as_deref()
                .filter(|_| tag == "lf:field")
                .and_then(|p| current_row_field(cx, p).or_else(|| current_data_column(cx, p)))
        });
    let mut add_props: Option<std::borrow::Cow<'static, str>> = None;
    if let Some((ids, tdp, name)) = &column {
        out.push_str("<lf:prop>");
        for i in ids {
            leaf(out, "lf:id", &[], i);
        }
        out.push_str("</lf:prop>");
        leaf(out, "lf:propName", &[], &name.to_uppercase());
        out.push_str(tdp);
    } else if let Some(p) = it.props.data_path.as_deref()
        && matches!(tag, "lf:field" | "lf:table")
        && let Some((ids, tdp)) = cx
            .form_pictures
            .as_ref()
            .and_then(|(id, _)| super::sysform_dcs_dialogs::dcs_dialog_path_info(id, p))
    {
        out.push_str("<lf:prop>");
        for i in ids {
            leaf(out, "lf:id", &[], i);
        }
        out.push_str("</lf:prop>");
        leaf(out, "lf:propName", &[], &p.to_uppercase());
        if let Some(tdp) = tdp {
            out.push_str(tdp);
        }
        if table && let Some((fid, _)) = &cx.form_pictures {
            add_props = super::sysform_dcs_dialogs::dcs_dialog_table_add_props(fid, &it.name)
                .map(Into::into);
        }
    } else if let Some(c) = it
        .props
        .data_path
        .as_deref()
        .filter(|_| matches!(tag, "lf:field" | "lf:table"))
        .and_then(|p| composer_path(cx.descr, p, cx.depth.get()))
    {
        out.push_str("<lf:prop>");
        for i in &c.ids {
            leaf(out, "lf:id", &[], i);
        }
        out.push_str("</lf:prop>");
        leaf(out, "lf:propName", &[], &c.names.to_uppercase());
        if let Some(t) = &c.tdp {
            out.push_str(t);
        }
        if table && c.filter {
            out.push_str(&filter_table_add_props(cx, &it.name));
        }
        if table && c.user_settings {
            add_props = Some(user_settings_add_props(cx, &it.name).into());
        }
        if table && c.fields {
            out.push_str(
                "<lf:addProps><lf:prop><lf:id>0</lf:id><lf:val xmlns:dcsset=\"http://v8.1c.ru/8.1/data-composition-system/settings\" \
xsi:type=\"dcsset:AvailableFieldUseRestrictions\"/></lf:prop></lf:addProps>",
            );
        }
    } else if let Some(p) = it.props.data_path.as_deref()
        && matches!(tag, "lf:field" | "lf:table")
    {
        let vl_pres = path_ids(cx.descr, p).is_none()
            && p.rsplit_once('.').is_some_and(|(head, tail)| {
                matches!(tail, "Presentation" | "Представление")
                    && path_type(cx.descr, head)
                        .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::VALUE_LIST))
            });
        let vl_value = path_ids(cx.descr, p).is_none()
            && p.rsplit_once('.').is_some_and(|(head, tail)| {
                matches!(tail, "Value" | "Значение")
                    && path_type(cx.descr, head)
                        .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::VALUE_LIST))
            });
        let period_date = path_ids(cx.descr, p)
            .is_none()
            .then(|| p.rsplit_once('.'))
            .flatten()
            .filter(|(head, _)| {
                path_type(cx.descr, head)
                    .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::STANDARD_PERIOD))
            })
            .and_then(|(head, tail)| match tail {
                "StartDate" => Some((head, "1", "StartDate")),
                "EndDate" => Some((head, "2", "EndDate")),
                _ => None,
            });
        let vl_picture = path_ids(cx.descr, p).is_none()
            && p.rsplit_once('.').is_some_and(|(head, tail)| {
                matches!(tail, "Picture" | "Картинка")
                    && path_type(cx.descr, head)
                        .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::VALUE_LIST))
            });
        let vl_check = path_ids(cx.descr, p).is_none()
            && p.rsplit_once('.').is_some_and(|(head, tail)| {
                matches!(tail, "Check" | "Пометка")
                    && path_type(cx.descr, head)
                        .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::VALUE_LIST))
            });
        if let Some(ids) = path_ids(cx.descr, p).or_else(|| {
            if let Some((head, n, _)) = period_date {
                let mut ids = path_ids(cx.descr, head)?;
                ids.push(n.to_string());
                return Some(ids);
            }
            let (head, _) = p.rsplit_once('.')?;
            let mut ids = (vl_pres || vl_value || vl_check || vl_picture)
                .then(|| path_ids(cx.descr, head))??;
            ids.push(
                if vl_pres {
                    "1"
                } else if vl_check {
                    "2"
                } else if vl_picture {
                    "3"
                } else {
                    "0"
                }
                .to_string(),
            );
            Some(ids)
        }) {
            out.push_str("<lf:prop>");
            for i in ids {
                leaf(out, "lf:id", &[], &i);
            }
            out.push_str("</lf:prop>");
        }
        let name = path_names(cx.descr, p)
            .or_else(|| {
                let (head, tail) = period_date.map(|(h, _, t)| (h, t))?;
                Some(format!("{}.{tail}", path_names(cx.descr, head)?))
            })
            .or_else(|| {
                let (head, _) = p.rsplit_once('.')?;
                let base = vl_pres.then(|| path_names(cx.descr, head))??;
                Some(format!("{base}.Presentation"))
            })
            .unwrap_or_else(|| p.to_string());
        leaf(out, "lf:propName", &[], &name.to_uppercase());
        let value_type = vl_value
            .then(|| p.rsplit_once('.'))
            .flatten()
            .and_then(|(head, _)| cx.value_types.get(head));
        if period_date.is_some() {
            out.push_str(
                "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>Date</v8:DateFractions>\
</v8:DateQualifiers></lf:tdp>",
            );
        } else if let Some(t) = value_type {
            out.push_str("<lf:tdp>");
            out.push_str(t);
            out.push_str("</lf:tdp>");
        } else if vl_pres {
            out.push_str(
                "<lf:tdp><v8:Type>xs:string</v8:Type><v8:StringQualifiers><v8:Length>0</v8:Length>\
<v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers></lf:tdp>",
            );
        } else if vl_check {
            out.push_str("<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>");
        } else if vl_picture {
            let n = cx.depth.get() + 2;
            out.push_str(&format!(
                "<lf:tdp><v8:Type xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\">d{n}p1:Picture</v8:Type></lf:tdp>"
            ));
        } else if list_table {
            out.push_str("<lf:tdp><v8:Type xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\">dl:DynamicList</v8:Type></lf:tdp>");
            if !cx
                .rights
                .cleared_aux_paths
                .contains(&(it.name.clone(), "RowPictureDataPath".to_string()))
                && cx
                    .prop(&it.name, "RowPictureDataPath")
                    .is_some_and(|r| r.ends_with(".DefaultPicture"))
            {
                out.push_str("<lf:rowsPicProp><lf:id>10000000</lf:id></lf:rowsPicProp><lf:rowsPicPropName>DEFAULTPICTURE</lf:rowsPicPropName>");
            } else if !cx
                .rights
                .cleared_aux_paths
                .contains(&(it.name.clone(), "RowPictureDataPath".to_string()))
                && let Some((ids, _, name)) = cx
                    .prop(&it.name, "RowPictureDataPath")
                    .and_then(|column| list_column(cx, column))
                && let Some(id) = ids.last()
            {
                out.push_str("<lf:rowsPicProp>");
                leaf(out, "lf:id", &[], id);
                out.push_str("</lf:rowsPicProp>");
                let field = name.rsplit('.').next().unwrap_or(&name).to_uppercase();
                leaf(out, "lf:rowsPicPropName", &[], &field);
                let depth = cx.depth.get() + 1;
                field_picture(cx, it, "RowsPicture", "lf:rowsPic", depth, out);
            }
            table_border(out, cx, &it.name);
            dynamic_list_table = true;
        } else if table
            && path_type(cx.descr, p)
                .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::VALUE_LIST))
        {
            out.push_str("<lf:tdp><v8:Type>v8:ValueListType</v8:Type></lf:tdp>");
            if !cx
                .rights
                .cleared_aux_paths
                .contains(&(it.name.clone(), "RowPictureDataPath".to_string()))
                && cx
                    .prop(&it.name, "RowPictureDataPath")
                    .is_some_and(|r| r.ends_with(".Picture"))
            {
                out.push_str(
                    "<lf:rowsPicProp><lf:id>3</lf:id></lf:rowsPicProp><lf:rowsPicPropName>PICTURE</lf:rowsPicPropName>",
                );
            }
            table_border(out, cx, &it.name);
            value_list_table = true;
        } else if table && path_is_collection(cx.descr, p) {
            let d = cx.depth.get();
            out.push_str(&format!(
                "<lf:tdp><v8:Type xmlns:d{n}p1=\"http://v8.1c.ru/8.2/uobjects\">d{n}p1:FormDataCollection</v8:Type></lf:tdp>",
                n = d + 2
            ));
            if !cx
                .rights
                .cleared_aux_paths
                .contains(&(it.name.clone(), "RowPictureDataPath".to_string()))
                && let Some(column) = cx.prop(&it.name, "RowPictureDataPath")
                && let Some(field) = path_fields(cx.descr, column).and_then(|f| f.last().cloned())
            {
                out.push_str("<lf:rowsPicProp>");
                leaf(out, "lf:id", &[], &field.id);
                out.push_str("</lf:rowsPicProp>");
                let name = field.name.clone().unwrap_or_default().to_uppercase();
                leaf(out, "lf:rowsPicPropName", &[], &name);
                own_picture(cx, it, "RowsPicture", "lf:rowsPic", out);
                let depth = cx.depth.get() + 1;
                field_picture(cx, it, "RowsPicture", "lf:rowsPic", depth, out);
            }
            table_border(out, cx, &it.name);
            let tree = cx
                .descr
                .trees
                .iter()
                .any(|t| t.name.strip_prefix("root.") == Some(p));
            if tree {
                add_props = Some(
                    "<lf:addProps><lf:prop><lf:id>19</lf:id><lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>".into(),
                );
            } else {
                add_props = Some(
                    "<lf:addProps><lf:prop><lf:id>13</lf:id><lf:val xsi:nil=\"true\"/></lf:prop><lf:prop><lf:id>19</lf:id>\
<lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>".into(),
                );
            }
        } else if let Some(t) = path_type(cx.descr, p) {
            write_tdp(out, cx.cfg, t, cx.depth.get());
            if table && let Some((fid, _)) = &cx.form_pictures {
                add_props = super::sysform_dcs_dialogs::dcs_dialog_table_add_props(fid, &it.name)
                    .map(Into::into);
            }
        }
    }
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let Some(name) = c.strip_prefix("Form.Command.")
        && let Some((_, cid)) = cx.commands.iter().find(|(n, _)| n == name)
    {
        leaf(out, "lf:command", &[], &format!("{cid}:{COMMAND_CLASS}"));
        write_command_param(out, cx.cfg, it);
    }
    let mut object_command: Option<bool> = None;
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let [kind, object, "Command", command] = c.split('.').collect::<Vec<_>>().as_slice()
        && *kind != "Form"
        && let Some(o) = cfg_object(cx.cfg, kind, object)
        && let Some(cmd) = o
            .children
            .iter()
            .find(|ch| ch.tag == md_model::ChildTag::Command && ch.name == *command)
    {
        leaf(out, "lf:command", &[], &format!("0:{}", cmd.id));
        write_command_param(out, cx.cfg, it);
        let row_field = it.props.data_path.as_deref().and_then(|p| {
            let rest = p.strip_prefix("Items.")?;
            let (table, field) = rest.split_once('.')?;
            let field = field.strip_prefix("CurrentData.")?;
            let table_id = cx.item_ids.get(table)?;
            let list = cx.prop(table, "DataPath")?;
            let (ids, tdp, _) = list_column(cx, &format!("{list}.{field}"))?;
            Some((
                vec![
                    format!("{table_id}:{}", super::autoitems::CURRENT_DATA),
                    ids.get(1)?.clone(),
                ],
                format!("ITEMS.{table}.CURRENTDATA.{field}").to_uppercase(),
                tdp,
            ))
        });
        object_command = Some(false);
        if let Some((ids, name, tdp)) = row_field {
            object_command = Some(true);
            out.push_str("<lf:prop>");
            for i in &ids {
                leaf(out, "lf:id", &[], i);
            }
            out.push_str("</lf:prop>");
            leaf(out, "lf:propName", &[], &name);
            out.push_str(&tdp);
        } else if let Some(p) = it.props.data_path.as_deref()
            && let (Some(ids), Some(name), Some(t)) = (
                path_ids(cx.descr, p),
                path_names(cx.descr, p),
                path_type(cx.descr, p),
            )
        {
            object_command = Some(true);
            out.push_str("<lf:prop>");
            for i in &ids {
                leaf(out, "lf:id", &[], i);
            }
            out.push_str("</lf:prop>");
            leaf(out, "lf:propName", &[], &name.to_uppercase());
            write_tdp(out, cx.cfg, t, cx.depth.get());
        }
    }
    if tag == "lf:button"
        && let Some(name) = it
            .props
            .command_name
            .as_deref()
            .and_then(|c| c.strip_prefix("CommonCommand."))
        && let Some(o) = cx.cfg.find(MdKind::CommonCommand, name)
        && super::cmi::parameter_is_told(cx.cfg, o)
        && let Some(p) = it.props.data_path.as_deref()
        && !p.starts_with("Items.")
        && !p.starts_with("Элементы.")
        && let (Some(ids), Some(name), Some(t)) = (
            path_ids(cx.descr, p),
            path_names(cx.descr, p),
            path_type(cx.descr, p),
        )
    {
        object_command = Some(true);
        leaf(out, "lf:command", &[], &format!("0:{}", o.id));
        write_command_param(out, cx.cfg, it);
        out.push_str("<lf:prop>");
        for i in &ids {
            leaf(out, "lf:id", &[], i);
        }
        out.push_str("</lf:prop>");
        leaf(out, "lf:propName", &[], &name.to_uppercase());
        write_tdp(out, cx.cfg, t, cx.depth.get());
    }
    let data_command = |c: &str| -> Option<String> {
        match c.split('.').collect::<Vec<_>>().as_slice() {
            [kind, object, "StandardCommand", "CreateBasedOn"] => {
                let o = cfg_object(cx.cfg, kind, object)?;
                Some(format!(
                    "{}:{}",
                    super::autoitems::based_on_cmd_index(o.kind),
                    o.id
                ))
            }
            ["FilterCriterion", object, "StandardCommand", "OpenByValue"] => {
                let o = cx.cfg.find(MdKind::FilterCriterion, object)?;
                Some(format!("0:{}", o.id))
            }
            _ => None,
        }
    };
    if tag == "lf:button"
        && let Some(command) = it.props.command_name.as_deref().and_then(data_command)
    {
        leaf(out, "lf:command", &[], &command);
        write_command_param(out, cx.cfg, it);
        let journal_row = it.props.data_path.as_deref().and_then(|p| {
            let parts: Vec<&str> = p.split('.').collect();
            match parts.as_slice() {
                [
                    "Items" | "Элементы",
                    table,
                    "CurrentData" | "ТекущиеДанные",
                    "Ref" | "Ссылка",
                ] => {
                    let id = cx.item_ids.get(*table)?;
                    list_row_ref_of(cx, table).map(|r| (table.to_string(), *id, r))
                }
                _ => None,
            }
        });
        if let Some((table, table_id, (ref_id, docs))) = &journal_row {
            out.push_str("<lf:prop>");
            leaf(
                out,
                "lf:id",
                &[],
                &format!("{table_id}:{}", super::autoitems::CURRENT_DATA),
            );
            leaf(out, "lf:id", &[], &ref_id.to_string());
            out.push_str("</lf:prop>");
            leaf(
                out,
                "lf:propName",
                &[],
                &format!("ITEMS.{table}.CURRENTDATA.REF").to_uppercase(),
            );
            out.push_str("<lf:tdp>");
            for t in docs {
                leaf(out, "v8:Type", &[], t);
            }
            out.push_str("</lf:tdp>");
            if let Some(pic) = cx.prop(&it.name, "Picture#std") {
                let n = cx.depth.get() + 1;
                out.push_str(&format!(
                    "<lf:pic xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d{n}p1:"
                ));
                escape(pic, out);
                out.push_str("\"/>");
            }
        } else if let Some(p) = it.props.data_path.as_deref()
            && let (Some(ids), Some(name), Some(t)) = (
                path_ids(cx.descr, p),
                path_names(cx.descr, p),
                path_type(cx.descr, p),
            )
        {
            out.push_str("<lf:prop>");
            for i in &ids {
                leaf(out, "lf:id", &[], i);
            }
            out.push_str("</lf:prop>");
            leaf(out, "lf:propName", &[], &name.to_uppercase());
            write_tdp(out, cx.cfg, t, cx.depth.get());
        }
    }
    if tag == "lf:button"
        && object_command != Some(true)
        && let Some(dp) = it
            .props
            .data_path
            .as_deref()
            .or_else(|| cx.prop(&it.name, "DataPath"))
        && let Some(c) = it
            .props
            .command_name
            .as_deref()
            .or_else(|| cx.prop(&it.name, "CommandName"))
        && let Some(id) = global_command_id(cx.cfg, c)
        && let parts = dp.split('.').collect::<Vec<_>>()
        && let [
            "Items" | "Элементы",
            table,
            "CurrentData" | "ТекущиеДанные",
            rest @ ..,
        ] = parts.as_slice()
        && rest.len() <= 1
        && let Some(table_id) = cx.item_ids.get(*table)
        && let Some(list) = cx.prop(table, "DataPath")
    {
        let reference = rest.first().is_some_and(|f| matches!(*f, "Ссылка" | "Ref"));
        let list_ref: Option<(u32, String)> = reference
            .then(|| {
                let map = super::descr::stored_field_map(cx.cfg, cx.form, list).ok()??;
                let n = map.iter().find(|(n, _)| n == "Ref" || n == "Ссылка")?.1;
                let (_, main) = cx.lists.iter().find(|(l, _)| l == list)?;
                Some((n, main_table_reference(main)?))
            })
            .flatten();
        let field = if list_ref.is_some() {
            None
        } else {
            rest.first().and_then(|f| {
                path_fields(cx.descr, &format!("{list}.{f}")).and_then(|v| v.last().cloned())
            })
        };
        if (rest.is_empty() || field.is_some() || list_ref.is_some()) && object_command.is_none() {
            leaf(out, "lf:command", &[], &format!("0:{id}"));
            write_command_param(out, cx.cfg, it);
        }
        if let Some((n, ty)) = &list_ref
            && let Some(f) = rest.first()
        {
            write_row_reference(out, (&table_id.to_string(), table), (f, *n), ty);
        } else if rest.is_empty() || field.is_some() {
            out.push_str("<lf:prop>");
            leaf(
                out,
                "lf:id",
                &[],
                &format!("{table_id}:{}", super::autoitems::CURRENT_DATA),
            );
            if let Some(f) = &field {
                leaf(out, "lf:id", &[], &f.id);
            }
            out.push_str("</lf:prop>");
            let mut name = format!("ITEMS.{}.CURRENTDATA", table.to_uppercase());
            if let Some(f) = rest.first() {
                name.push('.');
                name.push_str(&f.to_uppercase());
            }
            leaf(out, "lf:propName", &[], &name);
            if let Some(f) = rest.first()
                && let Some(t) = path_type(cx.descr, &format!("{list}.{f}"))
            {
                write_tdp(out, cx.cfg, t, cx.depth.get());
            }
        }
    }
    if tag == "lf:button"
        && it.props.data_path.is_none()
        && let Some(c) = it.props.command_name.as_deref()
        && let Some(name) = c.strip_prefix("CommonCommand.")
        && let Some(o) = cx
            .cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonCommand && o.name == name)
    {
        leaf(out, "lf:command", &[], &format!("0:{}", o.id));
        write_command_param(out, cx.cfg, it);
    }
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let Some(uuid) = c
            .strip_prefix("Form.StandardCommand.")
            .and_then(|n| standard_form_command(n, &cx.main_kind))
    {
        leaf(out, "lf:command", &[], &format!("0:{uuid}"));
        write_command_param(out, cx.cfg, it);
    }
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let Some((object, command)) = c.split_once(".StandardCommand.")
        && let Some((kind, name)) = object.split_once('.')
        && let Some((kind, prefix)) = match (kind, command) {
            ("Catalog", "OpenList") => Some((MdKind::Catalog, 0u32)),
            ("Document", "OpenList") => Some((MdKind::Document, 0)),
            ("DocumentJournal", "OpenList") => Some((MdKind::DocumentJournal, 0)),
            ("InformationRegister", "OpenList") => Some((MdKind::InformationRegister, 0)),
            ("ChartOfAccounts", "OpenList") => Some((MdKind::ChartOfAccounts, 0)),
            ("DataProcessor", "Open") => Some((MdKind::DataProcessor, 0)),
            ("Report", "Open") => Some((MdKind::Report, 0)),
            ("CommonForm", "Open") => Some((MdKind::CommonForm, 100)),
            _ => None,
        }
        && let Some(o) = cx.cfg.find(kind, name)
    {
        leaf(out, "lf:command", &[], &format!("{prefix}:{}", o.id));
        write_command_param(out, cx.cfg, it);
    }
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let Some(rest) = c.strip_prefix("Form.Item.")
        && let Some((item, command)) = rest.split_once(".StandardCommand.")
        && let Some(id) = cx.item_ids.get(item)
        && let dynamic_list = cx
            .prop(item, "DataPath")
            .and_then(|p| path_type(cx.descr, p))
            .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::DYNAMIC_LIST))
        && let filter_table = cx
            .prop(item, "DataPath")
            .and_then(|p| composer_path(cx.descr, p, 0))
            .is_some_and(|c| c.filter)
        && let of_composer = cx
            .prop(item, "DataPath")
            .is_some_and(|p| composer_path(cx.descr, p, 0).is_some())
        && let Some((_, uuid)) = FILTER_TABLE_COMMANDS
            .iter()
            .filter(|_| filter_table)
            .chain(DYNAMIC_LIST_COMMANDS.iter().filter(|_| dynamic_list))
            .chain(
                COLLECTION_COMMANDS
                    .iter()
                    .filter(|_| !dynamic_list && !cx.spreadsheets.contains_key(item))
                    .filter(|(n, _)| *n != "Choose" || !of_composer),
            )
            .chain(ITEM_COMMANDS.iter())
            .chain(
                super::autoitems::LIST_COMMANDS
                    .iter()
                    .filter(|_| dynamic_list),
            )
            .chain(
                SPREADSHEET_COMMANDS
                    .iter()
                    .filter(|_| cx.spreadsheets.contains_key(item)),
            )
            .find(|(n, _)| *n == command)
    {
        let uuid = if dynamic_list && command == "Delete" {
            "ec576e13-1e76-4c33-98aa-a33204514227"
        } else {
            uuid
        };
        leaf(out, "lf:command", &[], &format!("{id}:{uuid}"));
        write_command_param(out, cx.cfg, it);
    }
    if tag == "lf:button" && !cx.generated {
        let n = cx.depth.get() + 1;
        for (prop, el) in [
            ("BackColor", "lf:bkClr"),
            ("TextColor", "lf:txtClr"),
            ("BorderColor", "lf:brdClr"),
        ] {
            let value = cx.prop(&it.name, prop);
            if let Some(style) = value.and_then(|c| c.strip_prefix("style:")) {
                out.push_str(&format!(
                    "<{el} xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{style}</{el}>"
                ));
            } else if let Some(rgb) = value.filter(|c| c.starts_with('#')) {
                out.push_str(&format!("<{el}>"));
                escape(rgb, out);
                out.push_str(&format!("</{el}>"));
            }
        }
    }
    if tag == "lf:button" && !cx.generated && !cx.platform {
        out.push_str(&label_font(cx, &it.name).unwrap_or_default());
    }
    let sheet_command = it
        .props
        .command_name
        .as_deref()
        .and_then(|c| c.strip_prefix("Form.Item."))
        .and_then(|r| r.split_once(".StandardCommand."))
        .is_some_and(|(item, _)| cx.spreadsheets.contains_key(item));
    if tag == "lf:button"
        && let Some(pic) = cx.prop(&it.name, "Picture#std")
    {
        let n = cx.depth.get() + 1;
        let opaque =
            if !cx.platform && !sheet_command && cx.prop(&it.name, "Picture#opaque").is_some() {
                " t=\"false\""
            } else {
                ""
            };
        out.push_str(&format!(
            "<lf:pic xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\"{opaque} ref=\"d{n}p1:"
        ));
        escape(pic, out);
        out.push_str("\"/>");
    }
    if tag == "lf:button"
        && !cx.platform
        && !cx.generated
        && cx.prop(&it.name, "Picture#common").is_some()
    {
        out.push_str(&library_picture(cx, &it.name, cx.depth.get() + 1));
    }
    if tag == "lf:button" {
        own_picture(cx, it, "Picture", "lf:pic", out);
    }
    if !cx.platform && !cx.generated && tag == "lf:decoration" {
        out.push_str(&color_of(
            cx,
            &it.name,
            "TextColor",
            "lf:txtClr",
            cx.depth.get() + 1,
        ));
        out.push_str(&label_font(cx, &it.name).unwrap_or_default());
    }
    if cx.platform
        && tag == "lf:decoration"
        && let Some(f) = label_font(cx, &it.name)
    {
        out.push_str(&f);
    }
    if cx.platform
        && tag == "lf:decoration"
        && let Some(style) = cx
            .prop(&it.name, "TextColor")
            .and_then(|c| c.strip_prefix("style:"))
    {
        let n = cx.depth.get() + 1;
        out.push_str(&format!(
            "<lf:txtClr xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{style}</lf:txtClr>"
        ));
    }
    if tag == "lf:field" {
        footer_data(cx, it, out);
    }
    if tag == "lf:field" {
        let n = cx.depth.get() + 1;
        field_picture(cx, it, "HeaderPicture", "lf:headerPic", n, out);
        field_picture(cx, it, "FooterPicture", "lf:footerPic", n, out);
    }
    if matches!(tag, "lf:field" | "lf:group") && !cx.platform && !cx.generated {
        let n = cx.depth.get() + 1;
        out.push_str(&color_of(
            cx,
            &it.name,
            "TitleTextColor",
            "lf:titleTxtClr",
            n,
        ));
        out.push_str(&font_of(cx, &it.name, "TitleFont@", "lf:titleFnt").unwrap_or_default());
        if tag == "lf:field" {
            out.push_str(&color_of(
                cx,
                &it.name,
                "TitleBackColor",
                "lf:titleBkClr",
                n,
            ));
        }
    }
    if let Some(t) = it.props.title.as_ref().and_then(|t| t.any()) {
        if label_like {
            out.push_str("<lf:title><lf:str>");
            super::xml::escape_text(t, out);
            out.push_str("</lf:str>");
            if cx.prop(&it.name, "Title#formatted").is_some() {
                out.push_str("<lf:formatted>true</lf:formatted>");
            }
            out.push_str("</lf:title>");
        } else {
            leaf(out, "lf:title", &[], t);
        }
    }
    if tag == "lf:button"
        && !cx.platform
        && !cx.generated
        && let Some(r) = cx
            .prop(&it.name, "RepresentationInContextMenu")
            .filter(|r| *r != "Auto")
    {
        leaf(out, "lf:ricm", &[], r);
    }
    if let Some(ap) = add_props {
        out.push_str(&ap);
    }
    if value_list_table {
        out.push_str("<lf:addProps><lf:prop><lf:id>19</lf:id><lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>");
    }
    if dynamic_list_table {
        list_table_props(out, cx, &it.name);
    }
    if matches!(tag, "lf:group" | "lf:field" | "lf:decoration")
        && let Some(t) = it.props.tooltip.as_ref().and_then(|t| t.any())
    {
        leaf(out, "lf:tooltip", &[], t);
    }
    let in_data = field_data_events(it, cx.platform);
    for (event, handler) in &it.props.events {
        if in_data.iter().any(|(n, _)| n == event) {
            continue;
        }
        if matches!(it.kind, ItemKind::Pages) && PAGES_EVENTS.iter().any(|(n, _)| n == event) {
            continue;
        }
        if matches!(it.kind, ItemKind::SpreadSheetDocumentField)
            && super::call::spreadsheet_data_event(event).is_some()
        {
            continue;
        }
        if matches!(it.kind, ItemKind::InputField)
            && INPUT_DATA_EVENTS.iter().any(|(n, _)| n == event)
        {
            continue;
        }
        let own = match tag {
            "lf:table" => TABLE_EVENTS,
            _ => &[],
        };
        let Some((_, id)) = own.iter().chain(ITEM_EVENTS).find(|(n, _)| n == event) else {
            continue;
        };
        open(out, "lf:event", &[("id", id)], false);
        out.push_str("<lf:handlers>");
        leaf(
            out,
            "lf:handler",
            &[("handlerName", handler), ("callType", "Before")],
            "",
        );
        out.push_str("</lf:handlers>");
        end(out, "lf:event");
    }
    let mut commands: Vec<&str> = cx
        .tables
        .iter()
        .find(|(n, _)| *n == it.name)
        .map(|(_, t)| t.excluded.clone())
        .unwrap_or_default();
    let stored = (commands.is_empty() && !cx.platform && matches!(it.kind, ItemKind::Table))
        .then(|| super::descr::stored_form(cx.cfg, cx.form))
        .flatten();
    if let Some(set) = stored.as_deref().and_then(|s| {
        s.table_commands
            .iter()
            .find(|(id, _)| *id == i64::from(it.id))
    }) {
        commands.extend(set.1.iter().map(String::as_str));
    }
    if dynamic_list_table && folders_choice(cx, &it.name) {
        commands.push("0f8d6d98-2f8b-405a-b8b3-0538e9d95da5");
    }
    let read_only_list = it.props.read_only == Some(true) && it.props.change_row_set == Some(false);
    if commands.is_empty()
        && read_only_list
        && cx.platform
        && (value_list_table || super::sysform_dcs_dialogs::is_autofill_form(cx.form))
    {
        commands = super::autoitems::read_only_list_commands();
    }
    if !commands.is_empty() && matches!(it.kind, ItemKind::Table) {
        commands.sort_unstable();
        commands.dedup();
        out.push_str("<lf:commands>");
        for u in commands {
            leaf(out, "lf:uuid", &[], u);
        }
        out.push_str("</lf:commands>");
    }
    if let Some((_, t)) = cx.tables.iter().find(|(n, _)| *n == it.name) {
        write_section_table(out, cx, it, t);
        end(out, tag);
        return;
    }
    for p in &it.parts {
        let _predefined = Deeper::new(cx);
        out.push_str("<lf:predefined>");
        if matches!(p.kind, ItemKind::ContextMenu) && whole_menu(&it.name, p) {
            write_menu(out, cx, p);
        } else {
            write_item(out, cx, p);
            if matches!(
                p.kind,
                ItemKind::SearchStringAddition
                    | ItemKind::ViewStatusAddition
                    | ItemKind::SearchControlAddition
            ) && !cx.free_additions.contains_key(&p.name)
                && tag_of(p).0.ends_with("Ref")
            {
                for q in &p.parts {
                    out.push_str("<lf:predefined>");
                    write_item(out, cx, q);
                    out.push_str("</lf:predefined>");
                }
            }
        }
        out.push_str("</lf:predefined>");
    }
    if matches!(it.kind, ItemKind::ColumnGroup) {
        let mut a: Vec<(&str, &str)> = Vec::new();
        if let Some(g) = cx.prop(&it.name, "Group") {
            a.push(("grouping", g));
        }
        if let Some(h) = cx.prop(&it.name, "ShowInHeader") {
            a.push(("showInHeader", h));
        }
        if let Some(h) = cx.prop(&it.name, "HeaderHorizontalAlign") {
            a.push(("headerHAlign", h));
        }
        if !a.is_empty() {
            leaf(out, "lf:columnsData", &a, "");
        }
    }
    if matches!(it.kind, ItemKind::ButtonGroup)
        && !cx.generated
        && let Some(r) = cx.prop(&it.name, "Representation").filter(|r| *r != "Auto")
    {
        out.push_str("<lf:buttonsData><lf:repres>");
        escape(r, out);
        out.push_str("</lf:repres></lf:buttonsData>");
    }
    if matches!(it.kind, ItemKind::Popup) && !cx.platform && !cx.generated {
        let mut a: Vec<(&str, &str)> = Vec::new();
        for (attr, tag) in [
            ("repres", "Representation"),
            ("shapeRepres", "ShapeRepresentation"),
        ] {
            if let Some(v) = cx.prop(&it.name, tag).filter(|v| *v != "Auto") {
                a.push((attr, v));
            }
        }
        let pic = library_picture(cx, &it.name, cx.depth.get() + 2);
        if pic.is_empty() {
            if !a.is_empty() {
                leaf(out, "lf:subMenuData", &a, "");
            }
        } else {
            open(out, "lf:subMenuData", &a, false);
            out.push_str(&pic);
            end(out, "lf:subMenuData");
        }
    }
    if matches!(it.kind, ItemKind::UsualGroup) {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut a: Vec<(&str, &str)> = Vec::new();
        let platform_default = |v: Option<&'static str>| if cx.platform { v } else { None };
        let default_bhv = if super::session::compat_code(cx.cfg) < 80320 {
            "Usual"
        } else {
            "Auto"
        };
        for (attr, v) in [
            (
                "clsTitle",
                p("CollapsedRepresentationTitle").filter(|v| !cx.platform && !v.is_empty()),
            ),
            ("repres", p("Representation")),
            (
                "bhv",
                p("Behavior")
                    .or_else(|| cx.generated.then_some("Auto"))
                    .or(platform_default(Some("Usual")))
                    .filter(|v| *v != default_bhv),
            ),
            ("mngRepres", p("ControlRepresentation")),
            ("throughAlign", p("ThroughAlign")),
            ("showTitle", p("ShowTitle")),
            ("collapsed", p("Collapsed").filter(|v| *v == "true")),
            ("united", p("United").filter(|_| !cx.platform)),
            (
                "leftMargin",
                p("ShowLeftMargin").filter(|v| !cx.platform && *v == "false"),
            ),
            ("grouping", p("Group")),
            ("align", p("ChildrenAlign").filter(|_| !cx.platform)),
            (
                "horizontalSpacing",
                p("HorizontalSpacing").filter(|_| !cx.platform),
            ),
            (
                "verticalSpacing",
                p("VerticalSpacing").filter(|_| !cx.platform),
            ),
            (
                "childrenWidth",
                p("ChildItemsWidth").filter(|_| !cx.platform),
            ),
            ("hAlign", p("HorizontalAlign").filter(|_| !cx.platform)),
            ("vAlign", p("VerticalAlign").filter(|_| !cx.platform)),
            ("hAlign", p("HorizontalAlign").filter(|_| cx.platform)),
            ("vAlign", p("VerticalAlign").filter(|_| cx.platform)),
            (
                "verticalSpacing",
                p("VerticalSpacing").filter(|_| cx.platform),
            ),
            (
                "horizontalSpacing",
                p("HorizontalSpacing").filter(|_| cx.platform),
            ),
            (
                "childrenWidth",
                p("ChildItemsWidth").filter(|_| cx.platform),
            ),
            ("united", p("United").filter(|_| cx.platform)),
            (
                "scrollOnCompress",
                p("ScrollOnCompress")
                    .or(platform_default(
                        (!it.children.is_empty()).then_some("false"),
                    ))
                    .filter(|v| !(cx.platform && *v == "true")),
            ),
        ] {
            if let Some(v) = v {
                a.push((attr, v));
            }
        }
        let plain = p("BackColor").filter(|c| cx.platform && c.starts_with('#'));
        let back = p("BackColor").and_then(|c| {
            let (ns, name) = c.split_once(':')?;
            let ns = match ns {
                "web" => "http://v8.1c.ru/8.1/data/ui/colors/web",
                "style" => "http://v8.1c.ru/8.1/data/ui/style",
                _ => return None,
            };
            Some((ns, name))
        });
        match back {
            Some((ns, name)) => {
                open(out, "lf:usualData", &a, false);
                let n = cx.depth.get() + 2;
                out.push_str(&format!(
                    "<lf:bkClr xmlns:d{n}p1=\"{ns}\">d{n}p1:{name}</lf:bkClr>"
                ));
                out.push_str("</lf:usualData>");
            }
            None => match plain {
                Some(c) => {
                    open(out, "lf:usualData", &a, false);
                    leaf(out, "lf:bkClr", &[], c);
                    out.push_str("</lf:usualData>");
                }
                None => leaf(out, "lf:usualData", &a, ""),
            },
        }
    }
    if matches!(it.kind, ItemKind::Pages) {
        let repres = cx
            .prop(&it.name, "PagesRepresentation")
            .filter(|r| *r != "TabsOnTop");
        let mut events: Vec<(&str, &str)> = it
            .props
            .events
            .iter()
            .filter_map(|(e, h)| {
                PAGES_EVENTS
                    .iter()
                    .find(|(n, _)| n == e)
                    .map(|(_, id)| (*id, h.as_str()))
            })
            .collect();
        events.sort_unstable();
        if repres.is_some() || !events.is_empty() {
            let mut a: Vec<(&str, &str)> = Vec::new();
            if let Some(r) = repres {
                a.push(("repres", r));
            }
            a.push(("clearEvents", "true"));
            if events.is_empty() {
                leaf(out, "lf:pagesData", &a, "");
            } else {
                open(out, "lf:pagesData", &a, false);
                for (id, handler) in events {
                    open(out, "lf:event", &[("id", id)], false);
                    out.push_str("<lf:handlers>");
                    leaf(
                        out,
                        "lf:handler",
                        &[("handlerName", handler), ("callType", "Before")],
                        "",
                    );
                    out.push_str("</lf:handlers>");
                    end(out, "lf:event");
                }
                end(out, "lf:pagesData");
            }
        }
    }
    if matches!(it.kind, ItemKind::Page) {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut a: Vec<(&str, &str)> = Vec::new();
        if cx.platform || cx.generated {
            a.push(("grouping", p("Group").unwrap_or("Vertical")));
            if let Some(v) = p("ShowTitle").filter(|v| cx.platform && *v == "false") {
                a.push(("showTitle", v));
            }
            if cx.platform {
                if let Some(w) = p("ChildItemsWidth") {
                    a.push(("childrenWidth", w));
                }
                if let Some(v) = p("ScrollOnCompress") {
                    a.push(("scrollOnCompress", v));
                }
            } else {
                a.push(("scrollOnCompress", p("ScrollOnCompress").unwrap_or("false")));
            }
        } else {
            for (attr, v) in [
                ("grouping", p("Group")),
                ("childrenWidth", p("ChildItemsWidth")),
                ("horizontalSpacing", p("HorizontalSpacing")),
                ("verticalSpacing", p("VerticalSpacing")),
                ("hAlign", p("HorizontalAlign")),
                ("vAlign", p("VerticalAlign")),
                ("showTitle", p("ShowTitle").filter(|v| *v == "false")),
                ("scrollOnCompress", p("ScrollOnCompress")),
            ] {
                if let Some(v) = v.filter(|v| *v != "Auto") {
                    a.push((attr, v));
                }
            }
        }
        let picture = p("Picture#std").filter(|_| cx.platform);
        let rows = p("TitleDataPath")
            .and_then(|t| t.strip_suffix(".RowsCount"))
            .and_then(|table| Some((path_ids(cx.descr, table)?, path_names(cx.descr, table)?)));
        match rows {
            Some((mut ids, name)) => {
                open(out, "lf:pageData", &a, false);
                ids.push("100000000".to_string());
                out.push_str("<lf:prop>");
                for i in &ids {
                    leaf(out, "lf:id", &[], i);
                }
                out.push_str("</lf:prop>");
                leaf(
                    out,
                    "lf:propName",
                    &[],
                    &format!("{name}.RowsCount").to_uppercase(),
                );
                out.push_str(ROWS_COUNT_TYPE);
                out.push_str("</lf:pageData>");
            }
            None => match picture {
                Some(pic) => {
                    open(out, "lf:pageData", &a, false);
                    let n = cx.depth.get() + 2;
                    out.push_str(&format!(
                        "<lf:pic xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\" t=\"false\" ref=\"d{n}p1:{pic}\"/>"
                    ));
                    out.push_str("</lf:pageData>");
                }
                None if a.is_empty() => {}
                None => leaf(out, "lf:pageData", &a, ""),
            },
        }
    }
    if let Some(f) = free {
        out.push_str(&format!(
            "<lf:source><lf:elementId>{}</lf:elementId><lf:additionId>{}</lf:additionId></lf:source>",
            f.table, f.addition
        ));
        cx.free_written.borrow_mut().insert(it.name.clone());
        if matches!(it.kind, ItemKind::SearchStringAddition) {
            let a: Vec<(&str, &str)> = [("autoMaxWidth", "AutoMaxWidth"), ("maxWidth", "MaxWidth")]
                .into_iter()
                .filter_map(|(attr, tag)| Some((attr, cx.prop(&it.name, tag)?)))
                .collect();
            if !a.is_empty() {
                leaf(out, "lf:searchStringData", &a, "");
            }
        }
        let reserved = cx.free_search.borrow().get(&it.name).cloned();
        if let Some((start, buttons)) = reserved {
            let next = cx.next_id.replace(start);
            for a in &buttons {
                write_auto(out, cx, a);
            }
            cx.next_id.set(next);
        } else if matches!(it.kind, ItemKind::SearchControlAddition)
            && let Some((_, t)) = cx.tables.iter().find(|(n, _)| *n == f.table_name)
        {
            for a in &t.search_control {
                super::autoitems::each_item(a, &mut |a| {
                    cx.free_before
                        .borrow_mut()
                        .insert(bsl_prim::fold_name(&a.name));
                });
                write_auto(out, cx, a);
            }
        }
    }
    if let Some((table, t)) = cx
        .tables
        .iter()
        .find(|(_, t)| t.source_first && t.source_group.as_deref() == Some(it.name.as_str()))
    {
        reserve_source_group(cx, table, t);
    }
    let source_group = cx.source_groups.borrow().get(&it.name).cloned();
    let menu_group = cx.tables.iter().find_map(|(table, t)| {
        t.menu_groups
            .iter()
            .find(|(g, _)| *g == it.name)
            .map(|(_, items)| (table.clone(), items.clone()))
    });
    let menu_global = cx.tables.iter().find_map(|(_, t)| {
        t.menu_globals
            .iter()
            .find(|(g, _)| *g == it.name)
            .map(|(_, items)| items.clone())
    });
    let menu_resume = (menu_global.is_some() || menu_group.is_some())
        .then(|| cx.source_starts.borrow_mut().remove(&it.name))
        .flatten()
        .map(|start| cx.next_id.replace(start));
    if let Some(items) = menu_global {
        out.push_str("<lf:buttonsData>");
        leaf(out, "lf:cmdGroups", &[], &format!("0:{GLOBAL_GROUPS}"));
        out.push_str("</lf:buttonsData>");
        for a in &items {
            write_auto(out, cx, a);
        }
    }
    if let Some((table, items)) = menu_group {
        out.push_str("<lf:buttonsData>");
        leaf(
            out,
            "lf:cmdGroups",
            &[],
            &format!(
                "{}:{}",
                cx.item_ids.get(&table).copied().unwrap_or_default(),
                super::autoitems::CURRENT_DATA
            ),
        );
        out.push_str("</lf:buttonsData>");
        for a in &items {
            write_auto(out, cx, a);
        }
    } else if let Some((table_id, start, items)) = source_group {
        out.push_str("<lf:buttonsData>");
        leaf(
            out,
            "lf:cmdGroups",
            &[],
            &format!("{table_id}:{}", super::autoitems::CURRENT_DATA),
        );
        out.push_str("</lf:buttonsData>");
        let resume = cx.next_id.replace(start);
        for a in &items {
            write_auto(out, cx, a);
        }
        cx.next_id.set(resume);
    } else if cx
        .prop(&it.name, "CommandSource")
        .and_then(|c| c.strip_prefix("Item."))
        .is_some_and(|t| {
            cx.tables
                .iter()
                .any(|(n, items)| n == t && !items.source_bar.is_empty())
        })
        && matches!(
            it.kind,
            ItemKind::ButtonGroup | ItemKind::Popup | ItemKind::CommandBar
        )
    {
        cx.refused.borrow_mut().get_or_insert_with(|| {
            format!(
                "the group {} whose command source is an item not laid out with it",
                it.name
            )
        });
    }
    if let Some(resume) = menu_resume {
        cx.next_id.set(resume);
    }
    if let Some(g) = cx.table_groups.iter().find(|g| g.name == it.name) {
        out.push_str("<lf:buttonsData>");
        leaf(
            out,
            "lf:cmdGroups",
            &[],
            &format!(
                "0:{}",
                if g.global {
                    GLOBAL_GROUPS
                } else {
                    super::autoitems::FORM_GROUPS
                }
            ),
        );
        out.push_str("</lf:buttonsData>");
        let start = cx.group_starts.borrow().get(&g.name).copied();
        match start {
            Some(start) => {
                let resume = cx.next_id.replace(start);
                for a in &g.items {
                    write_auto(out, cx, a);
                }
                cx.next_id.set(resume);
            }
            None => {
                cx.refused.borrow_mut().get_or_insert_with(|| {
                    format!("the group {} of the form commands out of its table", g.name)
                });
            }
        }
    }
    if let Some((_, auto)) = cx.form_group.filter(|(g, _)| *g == it.name) {
        out.push_str("<lf:buttonsData>");
        leaf(
            out,
            "lf:cmdGroups",
            &[],
            &format!("0:{}", super::autoitems::FORM_GROUPS),
        );
        out.push_str("</lf:buttonsData>");
        for a in auto {
            write_auto(out, cx, a);
        }
    }
    let h_align = matches!(it.kind, ItemKind::CommandBar)
        .then(|| cx.prop(&it.name, "HorizontalLocation"))
        .flatten()
        .map(|v| {
            let mut e = String::new();
            super::xml::escape(v, &mut e);
            format!(" hAlign=\"{e}\"")
        })
        .unwrap_or_default();
    let h_align = match matches!(it.kind, ItemKind::CommandBar)
        .then(|| cx.prop(&it.name, "AppearanceMode"))
        .flatten()
    {
        Some(m) => {
            let mut e = String::new();
            super::xml::escape(m, &mut e);
            format!("{h_align} apMode=\"{e}\"")
        }
        None => h_align,
    };
    let mut bar_menu = !h_align.is_empty();
    if matches!(it.kind, ItemKind::CommandBar)
        && let Some(field) = cx
            .prop(&it.name, "CommandSource")
            .and_then(|s| s.strip_prefix("Item."))
        && let Some(field_id) = cx.formatted.get(field)
    {
        bar_menu = false;
        out.push_str(&format!("<lf:menuData{h_align}>"));
        leaf(
            out,
            "lf:cmdGroups",
            &[],
            &format!("{field_id}:{}", super::autoitems::FORMATTED_DOCUMENT_GROUPS),
        );
        out.push_str("</lf:menuData>");
        for a in super::autoitems::formatted_document_bar(field, *field_id) {
            write_auto(out, cx, &a);
        }
    } else if matches!(it.kind, ItemKind::CommandBar)
        && let Some(field) = cx
            .prop(&it.name, "CommandSource")
            .and_then(|s| s.strip_prefix("Item."))
        && let Some(field_id) = cx.spreadsheets.get(field)
    {
        bar_menu = false;
        out.push_str(&format!("<lf:menuData{h_align}>"));
        leaf(
            out,
            "lf:cmdGroups",
            &[],
            &format!("{field_id}:{}", super::autoitems::FORMATTED_DOCUMENT_GROUPS),
        );
        out.push_str("</lf:menuData>");
        for a in super::autoitems::spreadsheet_document_bar(field, *field_id) {
            write_auto(out, cx, &a);
        }
    }
    if let Some((_, global_only, _)) = cx.source_bars.iter().find(|(b, _, _)| *b == it.name) {
        bar_menu = false;
        let group_guid = if *global_only {
            GLOBAL_GROUPS
        } else {
            super::autoitems::FORM_GROUPS
        };
        let tag = if matches!(it.kind, ItemKind::ButtonGroup) {
            out.push_str("<lf:buttonsData>");
            "</lf:buttonsData>"
        } else {
            out.push_str(&format!("<lf:menuData{h_align}>"));
            "</lf:menuData>"
        };
        leaf(out, "lf:cmdGroups", &[], &format!("0:{group_guid}"));
        out.push_str(tag);
    }
    if bar_menu {
        out.push_str(&format!("<lf:menuData{h_align}/>"));
    }
    match cx.source_bars.iter().find(|(b, _, _)| *b == it.name) {
        Some((_, _, auto)) => {
            let reserved = cx.source_starts.borrow_mut().remove(&it.name);
            let resume = reserved.map(|start| {
                let r = cx.next_id.get();
                cx.next_id.set(start);
                r
            });
            reserve_nested_sources(cx, &it.children);
            write_filled(out, cx, &it.children, auto);
            if let Some(r) = resume {
                cx.next_id.set(r);
            }
        }
        None => {
            for c in &it.children {
                write_item(out, cx, c);
            }
        }
    }
    if matches!(it.kind, ItemKind::RadioButtonField)
        && let Some(data) = cx.radio.get(&it.name)
    {
        write_radio_data(out, data, cx.depth.get() + 2);
    }
    if matches!(it.kind, ItemKind::SpreadSheetDocumentField) {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut a: Vec<(&str, &str)> = Vec::new();
        for (attr, v) in [
            ("width", p("Width")),
            ("height", p("Height")),
            ("showVerScroll", p("VerticalScrollBar")),
            ("showHorScroll", p("HorizontalScrollBar")),
            ("selectionMode", p("SelectionShowMode")),
            ("startDrag", p("EnableStartDrag")),
            ("drag", p("EnableDrag")),
        ] {
            if let Some(v) = v {
                a.push((attr, v));
            }
        }
        a.push(("clearEvents", "true"));
        let mut events: Vec<(&str, &str)> = it
            .props
            .events
            .iter()
            .filter_map(|(e, h)| Some((super::call::spreadsheet_data_event(e)?, h.as_str())))
            .collect();
        events.sort_unstable();
        if events.is_empty() {
            leaf(out, "lf:spereadsheetData", &a, "");
        } else {
            open(out, "lf:spereadsheetData", &a, false);
            for (id, handler) in events {
                super::call::write_action_event(out, id, handler);
            }
            end(out, "lf:spereadsheetData");
        }
    }
    if matches!(it.kind, ItemKind::LabelDecoration) || tag == "lf:extTooltip" {
        let mut a: Vec<(&str, &str)> = Vec::new();
        if cx.prop(&it.name, "Hyperlink") == Some("true") {
            a.push(("hyper", "true"));
        }
        if let Some(v) = cx
            .prop(&it.name, "HorizontalAlign")
            .filter(|v| *v != "Left")
        {
            a.push(("hAlign", v));
        }
        if let Some(v) = cx.prop(&it.name, "VerticalAlign") {
            a.push(("vAlign", v));
        }
        if let Some(v) = cx.prop(&it.name, "TitleHeight").filter(|v| *v != "0") {
            a.push(("titleHeight", v));
        }
        let events: Vec<(&str, &str)> = [
            ("Click", DECORATION_CLICK_EVENT),
            ("URLProcessing", DECORATION_URL_EVENT),
        ]
        .into_iter()
        .filter_map(|(name, id)| {
            it.props
                .events
                .iter()
                .find(|(e, _)| e == name)
                .map(|(_, h)| (id, h.as_str()))
        })
        .collect();
        let colors = if cx.platform || cx.generated {
            String::new()
        } else {
            let n = cx.depth.get() + 2;
            color_of(cx, &it.name, "BackColor", "lf:bkClr", n)
                + &color_of(cx, &it.name, "BorderColor", "lf:brdClr", n)
                + &border_of(cx, &it.name)
        };
        if !a.is_empty() || !events.is_empty() || !colors.is_empty() {
            a.push(("clearEvents", "true"));
            if events.is_empty() && colors.is_empty() {
                leaf(out, "lf:textData", &a, "");
            } else {
                open(out, "lf:textData", &a, false);
                out.push_str(&colors);
                for (id, handler) in events {
                    open(out, "lf:event", &[("id", id)], false);
                    out.push_str("<lf:handlers>");
                    leaf(
                        out,
                        "lf:handler",
                        &[("handlerName", handler), ("callType", "Before")],
                        "",
                    );
                    out.push_str("</lf:handlers>");
                    end(out, "lf:event");
                }
                end(out, "lf:textData");
            }
        }
    }
    if cx.platform && matches!(it.kind, ItemKind::LabelField) {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut attrs: Vec<(&str, &str)> = Vec::new();
        for (tag, attr) in [
            ("Height", "rowsCount"),
            ("Width", "width"),
            ("HorizontalStretch", "horStretch"),
            ("AutoMaxWidth", "autoMaxWidth"),
            ("Hiperlink", "hyper"),
            ("Format", "format"),
        ] {
            if let Some(v) = p(tag) {
                attrs.push((attr, v));
            }
        }
        let color = p("TextColor").map(|c| match c.strip_prefix("style:") {
            Some(st) => {
                let n = cx.depth.get() + 3;
                format!(
                    "<lf:txtClr xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{st}</lf:txtClr>"
                )
            }
            None => format!("<lf:txtClr>{c}</lf:txtClr>"),
        });
        let font = match (color, label_font(cx, &it.name)) {
            (None, f) => f,
            (Some(c), f) => Some(format!("{c}{}", f.unwrap_or_default())),
        };
        let click = it.props.events.iter().find(|(e, _)| e == "Click");
        let bare = attrs.is_empty() && click.is_none() && font.is_none();
        attrs.push(("clearEvents", "true"));
        match click {
            None if bare => {}
            None if font.is_none() => leaf(out, "lf:textData", &attrs, ""),
            None => {
                open(out, "lf:textData", &attrs, false);
                out.push_str(font.as_deref().unwrap_or_default());
                end(out, "lf:textData");
            }
            Some((_, handler)) => {
                open(out, "lf:textData", &attrs, false);
                out.push_str(font.as_deref().unwrap_or_default());
                open(out, "lf:event", &[("id", LABEL_CLICK_EVENT)], false);
                out.push_str("<lf:handlers>");
                leaf(
                    out,
                    "lf:handler",
                    &[("handlerName", handler), ("callType", "Before")],
                    "",
                );
                out.push_str("</lf:handlers>");
                end(out, "lf:event");
                end(out, "lf:textData");
            }
        }
    } else if matches!(it.kind, ItemKind::LabelField) && !cx.generated {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut attrs: Vec<(&str, &str)> = [
            ("width", p("Width")),
            ("rowsCount", p("Height")),
            ("horStretch", p("HorizontalStretch")),
            ("verStretch", p("VerticalStretch")),
            ("markNeg", p("MarkNegatives").filter(|v| *v == "true")),
            ("autoMaxWidth", p("AutoMaxWidth")),
            ("maxWidth", p("MaxWidth")),
            ("hyper", p("Hiperlink").filter(|v| *v == "true")),
            ("format", p("Format").filter(|v| !v.is_empty())),
        ]
        .into_iter()
        .filter_map(|(a, v)| Some((a, v?)))
        .collect();
        let n = cx.depth.get() + 2;
        let mut inner = color_of(cx, &it.name, "TextColor", "lf:txtClr", n);
        inner.push_str(&color_of(cx, &it.name, "BackColor", "lf:bkClr", n));
        inner.push_str(&color_of(cx, &it.name, "BorderColor", "lf:brdClr", n));
        inner.push_str(&border_of(cx, &it.name));
        inner.push_str(&label_font(cx, &it.name).unwrap_or_default());
        inner.push_str(&events_of(it, LABEL_FIELD_EVENTS));
        if !attrs.is_empty() || !inner.is_empty() {
            attrs.push(("clearEvents", "true"));
            if inner.is_empty() {
                leaf(out, "lf:textData", &attrs, "");
            } else {
                open(out, "lf:textData", &attrs, false);
                out.push_str(&inner);
                end(out, "lf:textData");
            }
        }
    }
    field_data(out, cx, it);
    if matches!(it.kind, ItemKind::CheckBoxField) {
        let mut a: Vec<(&str, &str)> = Vec::new();
        if cx.platform
            && let Some(v) = cx.prop(&it.name, "CheckBoxType")
        {
            a.push(("checkBoxType", v));
        }
        if cx.prop(&it.name, "ThreeState") == Some("true") {
            a.push(("threeState", "true"));
        }
        if !a.is_empty() {
            leaf(out, "lf:checkData", &a, "");
        }
    }
    if !cx.platform && !cx.generated && matches!(it.kind, ItemKind::PictureDecoration) {
        picture_data(out, cx, it);
    }
    let opaque = !cx.platform && cx.prop(&it.name, "Picture#transparent") == Some("false");
    if (cx.platform || cx.generated)
        && matches!(it.kind, ItemKind::PictureDecoration)
        && let Some(pic) = if cx.platform {
            cx.prop(&it.name, "Picture#std")
        } else if matches!(
            cx.prop(&it.name, "Picture#transparent"),
            Some("true" | "false")
        ) {
            cx.prop(&it.name, "Picture#common")
        } else {
            None
        }
    {
        let mut a: Vec<(&str, &str)> = vec![("clearEvents", "true")];
        if let Some(v) = cx.prop(&it.name, "FileDragMode") {
            a.push(("fileDragMode", v));
        }
        open(out, "lf:pictureData", &a, false);
        let n = cx.depth.get() + 2;
        out.push_str(&format!(
            "<lf:pic xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d{n}p1:",
            if opaque { " t=\"false\"" } else { "" }
        ));
        escape(pic, out);
        out.push_str("\"/>");
        background_show_mode(cx, it, out);
        end(out, "lf:pictureData");
    } else if cx.generated
        && !cx.platform
        && matches!(it.kind, ItemKind::PictureDecoration)
        && (cx.prop(&it.name, "FileDragMode").is_some()
            || cx.prop(&it.name, "Hyperlink") == Some("true"))
    {
        let mut a: Vec<(&str, &str)> = Vec::new();
        if cx.prop(&it.name, "Hyperlink") == Some("true") {
            a.push(("hyper", "true"));
        }
        a.push(("clearEvents", "true"));
        if let Some(v) = cx.prop(&it.name, "FileDragMode") {
            a.push(("fileDragMode", v));
        }
        leaf(out, "lf:pictureData", &a, "");
    }
    if cx.platform
        && matches!(it.kind, ItemKind::PictureDecoration)
        && let Some(url) = cx.prop(&it.name, "Picture#url")
    {
        let mut a: Vec<(&str, &str)> = Vec::new();
        if cx.prop(&it.name, "Hyperlink") == Some("true") {
            a.push(("hyper", "true"));
        }
        a.push(("clearEvents", "true"));
        if let Some(v) = cx.prop(&it.name, "FileDragMode") {
            a.push(("fileDragMode", v));
        }
        open(out, "lf:pictureData", &a, false);
        let mut p: Vec<(&str, &str)> = Vec::new();
        if cx.prop(&it.name, "Picture#urlt") == Some("false") {
            p.push(("t", "false"));
        }
        p.push(("url", url));
        leaf(out, "lf:pic", &p, "");
        background_show_mode(cx, it, out);
        if let Some((_, handler)) = it.props.events.iter().find(|(e, _)| e == "Click") {
            open(out, "lf:event", &[("id", PICTURE_CLICK_EVENT)], false);
            out.push_str("<lf:handlers>");
            leaf(
                out,
                "lf:handler",
                &[("handlerName", handler), ("callType", "Before")],
                "",
            );
            out.push_str("</lf:handlers>");
            end(out, "lf:event");
        }
        end(out, "lf:pictureData");
    }
    if cx.platform
        && matches!(it.kind, ItemKind::PictureDecoration)
        && cx.prop(&it.name, "Picture#std").is_none()
        && cx.prop(&it.name, "Picture#abs").is_some()
    {
        let mut a: Vec<(&str, &str)> = vec![("clearEvents", "true")];
        if let Some(v) = cx.prop(&it.name, "FileDragMode") {
            a.push(("fileDragMode", v));
        }
        open(out, "lf:pictureData", &a, false);
        own_picture(cx, it, "Picture", "lf:pic", out);
        background_show_mode(cx, it, out);
        end(out, "lf:pictureData");
    }
    if cx.platform && it.kind.xml() == "TrackBarField" {
        let mut a: Vec<(&str, &str)> = Vec::new();
        for (tag, attr) in [
            ("Width", "width"),
            ("Height", "height"),
            ("MinValue", "minVal"),
            ("MaxValue", "maxVal"),
            ("Step", "step"),
            ("LargeStep", "pageSize"),
            ("MarkingStep", "markingStep"),
            ("MarkingAppearance", "marking"),
        ] {
            if let Some(v) = cx.prop(&it.name, tag) {
                a.push((attr, v));
            }
        }
        leaf(out, "lf:trackBarData", &a, "");
    }
    if matches!(it.kind, ItemKind::PictureField) {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut a: Vec<(&str, &str)> = Vec::new();
        for (tag, attr) in [
            ("Width", "width"),
            ("Height", "height"),
            ("HorizontalStretch", "horStretch"),
            ("VerticalStretch", "verStretch"),
            ("AutoMaxWidth", "autoMaxWidth"),
            ("MaxWidth", "maxWidth"),
            ("AutoMaxHeight", "autoMaxHeight"),
            ("MaxHeight", "maxHeight"),
            ("PictureSize", "pictureSize"),
            ("Zoomable", "zoomable"),
            ("Hyperlink", "hyper"),
            ("EnableStartDrag", "startDrag"),
            ("EnableDrag", "drag"),
        ] {
            if let Some(v) = p(tag) {
                a.push((attr, v));
            }
        }
        a.push(("clearEvents", "true"));
        if let Some(v) = p("FileDragMode") {
            a.push(("fileDragMode", v));
        }
        let own_data = [
            "Width",
            "Height",
            "AutoMaxWidth",
            "AutoMaxHeight",
            "PictureSize",
            "NonselectedPictureText",
            "EnableStartDrag",
            "EnableDrag",
            "Hyperlink",
            "Border",
            "Zoomable",
        ]
        .iter()
        .any(|p| cx.prop(&it.name, p).is_some());
        let click = it.props.events.iter().find(|(e, _)| e == "Click");
        let border = p("Border#style");
        let mut values = String::new();
        own_picture(cx, it, "ValuesPicture", "lf:picValues", &mut values);
        if values.is_empty() {
            field_picture(
                cx,
                it,
                "ValuesPicture",
                "lf:picValues",
                cx.depth.get() + 2,
                &mut values,
            );
        }
        let inside = click.is_some() || border.is_some() || !values.is_empty();
        if !inside && (a.len() > 1 || own_data) {
            leaf(out, "lf:imageData", &a, "");
        } else if inside {
            open(out, "lf:imageData", &a, false);
            out.push_str(&values);
            if let Some(b) = border {
                out.push_str(&format!(
                    "<lf:brd width=\"{}\"><style xmlns=\"http://v8.1c.ru/8.1/data/ui\" xsi:type=\"ControlBorderType\">",
                    p("Border#width").unwrap_or("1")
                ));
                escape(b, out);
                out.push_str("</style></lf:brd>");
            }
            if let Some((_, handler)) = click {
                open(out, "lf:event", &[("id", PICTURE_FIELD_CLICK_EVENT)], false);
                out.push_str("<lf:handlers>");
                leaf(
                    out,
                    "lf:handler",
                    &[("handlerName", handler), ("callType", "Before")],
                    "",
                );
                out.push_str("</lf:handlers>");
                end(out, "lf:event");
            }
            end(out, "lf:imageData");
        }
    }
    if it.kind.xml() == "ProgressBarField" {
        out.push_str("<lf:progressBarData");
        if cx.prop(&it.name, "ShowPercent") == Some("true") {
            out.push_str(" showPercent=\"true\"");
        }
        out.push_str("/>");
    }
    if matches!(it.kind, ItemKind::InputField) && !cx.generated {
        if let Some(multiple) = multiple_values(cx, it) {
            out.push_str(&multiple);
        } else if cx.prop(&it.name, "ChoiceFoldersAndItems") == Some("Folders") {
            out.push_str("<lf:inputData choice=\"Folders\" extendedEditMultipleValues=\"false\" clearEvents=\"true\"/>");
        } else {
            out.push_str(&input_data(cx, it));
        }
    }
    if matches!(it.kind, ItemKind::InputField) && cx.record_form {
        out.push_str(&record_input_data(cx, it));
    }
    end(out, tag);
}

fn record_input_data(cx: &Ctx, it: &Item) -> String {
    let Some(path) = it.props.data_path.as_deref() else {
        return String::new();
    };
    let Some(uuid) = path_fields(cx.descr, path).and_then(|f| {
        f.last()
            .and_then(|f| f.id.strip_prefix("0:").map(str::to_string))
    }) else {
        return String::new();
    };
    let Some((register, field)) = cx.cfg.objects.iter().find_map(|o| {
        (o.kind == MdKind::InformationRegister)
            .then(|| {
                o.children
                    .iter()
                    .find(|c| c.id.to_string() == uuid)
                    .map(|c| (o, c))
            })
            .flatten()
    }) else {
        return String::new();
    };
    let prefix = path.rsplit_once('.').map_or("", |(p, _)| p);
    let local = |data: &str| -> Option<String> {
        let mut steps = data.split('.');
        let (Some(_), Some(owner), Some(_), Some(other), None) = (
            steps.next(),
            steps.next(),
            steps.next(),
            steps.next(),
            steps.next(),
        ) else {
            return None;
        };
        (owner == register.name).then(|| format!("{prefix}.{other}"))
    };
    let xml_text = |n: &md_model::XmlElem, tag: &str| {
        n.children
            .iter()
            .find(|c| c.name.rsplit(':').next() == Some(tag))
            .and_then(|c| c.text.clone())
            .unwrap_or_default()
            .trim()
            .to_string()
    };
    let path_parts = |p: &str| -> Option<String> {
        let ids = path_ids(cx.descr, p)?;
        let names = path_names(cx.descr, p)?;
        let mut s = String::new();
        for i in ids {
            leaf(&mut s, "pathItem", &[], &i);
        }
        leaf(&mut s, "webDataPath", &[], &names.to_uppercase());
        leaf(&mut s, "strPath", &[], p);
        Some(s)
    };
    let mut items = String::new();
    if let Some(md_model::Value::Xml(links)) = field.prop("ChoiceParameterLinks") {
        for l in &links.children {
            let Some(p) = local(&xml_text(l, "DataPath")) else {
                continue;
            };
            let Some(parts) = path_parts(&p) else {
                continue;
            };
            items.push_str("<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">");
            leaf(&mut items, "name", &[], &xml_text(l, "Name"));
            leaf(&mut items, "mode", &[], &xml_text(l, "ValueChange"));
            items.push_str(&parts);
            items.push_str("</item>");
        }
    }
    let by_type = match field.prop("LinkByType") {
        Some(md_model::Value::Xml(t)) => local(&xml_text(t, "DataPath"))
            .and_then(|p| path_parts(&p))
            .map(|parts| {
                parts
                    .replace(
                        "<pathItem>",
                        "<pathItem xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">",
                    )
                    .replace(
                        "<webDataPath>",
                        "<webDataPath xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">",
                    )
                    .replace(
                        "<strPath>",
                        "<strPath xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">",
                    )
            }),
        _ => None,
    };
    if items.is_empty() && by_type.is_none() {
        return String::new();
    }
    let mut out = String::from("<lf:inputData clearEvents=\"true\">");
    if !items.is_empty() {
        out.push_str(&format!(
            "<lf:choiceParamLinks>{items}</lf:choiceParamLinks>"
        ));
    }
    if let Some(t) = by_type {
        out.push_str(&format!("<lf:linkByType>{t}</lf:linkByType>"));
    }
    out.push_str("</lf:inputData>");
    out
}

struct ChoiceLink {
    name: String,
    path: String,
    mode: String,
}

struct OwnParams {
    names: Vec<String>,
    items: String,
}

fn choice_params(text: &str) -> std::collections::HashMap<String, OwnParams> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    let child = |n: roxmltree::Node<'_, '_>, tag: &str| {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
            .map(|c| c.id())
    };
    let typed = |v: roxmltree::Node<'_, '_>| -> Option<(String, String)> {
        let ty = v.attribute((XSI, "type")).unwrap_or("");
        let raw = v.text().unwrap_or("");
        if ty.ends_with("DesignTimeRef") {
            radio_design_time_ref(raw.trim()).or_else(|| predefined_mark(raw.trim()))
        } else if ty.starts_with("xs:") {
            Some((ty.to_string(), raw.to_string()))
        } else {
            None
        }
    };
    let inner = |v: roxmltree::Node<'_, '_>| {
        if v.attribute((XSI, "type"))
            .is_some_and(|t| t.ends_with("FormChoiceListDesTimeValue"))
        {
            child(v, "Value")
        } else {
            Some(v.id())
        }
    };
    for f in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "InputField")
    {
        let (Some(name), Some(list)) = (f.attribute("name"), child(f, "ChoiceParameters")) else {
            continue;
        };
        let mut items = String::new();
        let mut names = Vec::new();
        let mut known = true;
        for i in doc
            .get_node(list)
            .into_iter()
            .flat_map(|l| l.children())
            .filter(|c| c.is_element())
        {
            let value = child(i, "value")
                .and_then(|v| doc.get_node(v))
                .and_then(inner)
                .and_then(|v| doc.get_node(v));
            let (Some(param), Some(value)) = (i.attribute("name"), value) else {
                known = false;
                break;
            };
            names.push(param.to_string());
            items.push_str("<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\" name=\"");
            escape(param, &mut items);
            items.push_str("\">");
            if value
                .attribute((XSI, "type"))
                .is_some_and(|t| t.ends_with("FixedArray"))
            {
                items.push_str("<value xsi:type=\"v8:FixedArray\">");
                for v in value.children().filter(|c| c.is_element()) {
                    let Some((ty, t)) = inner(v).and_then(|v| doc.get_node(v)).and_then(typed)
                    else {
                        known = false;
                        break;
                    };
                    leaf(&mut items, "v8:Value", &[("xsi:type", &ty)], &t);
                }
                items.push_str("</value>");
            } else if let Some((ty, t)) = typed(value) {
                leaf(&mut items, "value", &[("xsi:type", &ty)], &t);
            } else {
                known = false;
            }
            items.push_str("</item>");
        }
        if known && !items.is_empty() {
            out.insert(name.to_string(), OwnParams { names, items });
        }
    }
    out
}

fn choice_links(text: &str) -> std::collections::HashMap<String, Vec<ChoiceLink>> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text) else {
        return out;
    };
    for f in doc
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "InputField")
    {
        let Some(name) = f.attribute("name") else {
            continue;
        };
        let Some(links) = f
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "ChoiceParameterLinks")
        else {
            continue;
        };
        let mut v = Vec::new();
        for l in links.children().filter(|c| c.is_element()) {
            let text_of = |tag: &str| {
                l.children()
                    .find(|c| c.is_element() && c.tag_name().name() == tag)
                    .and_then(|c| c.text())
                    .unwrap_or("")
                    .trim()
                    .to_string()
            };
            v.push(ChoiceLink {
                name: text_of("Name"),
                path: text_of("DataPath"),
                mode: text_of("ValueChange"),
            });
        }
        if !v.is_empty() {
            out.insert(name.to_string(), v);
        }
    }
    out
}

fn metadata_attribute<'a>(
    cx: &Ctx<'a>,
    path: &str,
) -> Option<(&'a md_model::MdObject, &'a md_model::Child)> {
    let fields = path_fields(cx.descr, path)?;
    let uuid = fields.last()?.id.strip_prefix("0:")?;
    cx.cfg.objects.iter().find_map(|o| {
        o.attributes()
            .chain(o.dimensions())
            .chain(o.resources())
            .chain(o.tabular_sections().flat_map(|t| t.children.iter()))
            .find(|a| a.id.to_string() == uuid)
            .map(|a| (o, a))
    })
}

fn attribute_links(cx: &Ctx, it: &Item) -> Vec<ChoiceLink> {
    let Some((path, (object, attr))) = it
        .props
        .data_path
        .as_deref()
        .and_then(|p| Some((p, metadata_attribute(cx, p)?)))
    else {
        return Vec::new();
    };
    let Some(md_model::Value::Xml(links)) = attr.prop("ChoiceParameterLinks") else {
        return Vec::new();
    };
    let Some((root, _)) = path.split_once('.') else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for l in &links.children {
        let text_of = |tag: &str| {
            l.children
                .iter()
                .find(|c| c.name.rsplit(':').next() == Some(tag))
                .and_then(|c| c.text.as_deref())
                .unwrap_or_default()
                .trim()
        };
        let data = text_of("DataPath");
        let steps: Vec<&str> = data.split('.').collect();
        let path = match steps.as_slice() {
            [
                _,
                owner,
                "Attribute" | "StandardAttribute" | "Dimension" | "Resource",
                other,
            ] if *owner == object.name => {
                format!("{root}.{other}")
            }
            [_, owner, "TabularSection", section, "Attribute", other]
                if *owner == object.name
                    && matches!(path.split('.').collect::<Vec<_>>().as_slice(),
                        [_, own, _] if !crate::names::same(own, section)) =>
            {
                format!("{root}.{section}.{other}")
            }
            [_, owner, "TabularSection", _, "Attribute", other] if *owner == object.name => {
                let Some(table) = cx.table_of.get(&it.name) else {
                    continue;
                };
                format!("Items.{table}.CurrentData.{other}")
            }
            _ => continue,
        };
        out.push(ChoiceLink {
            name: text_of("Name").to_string(),
            path,
            mode: text_of("ValueChange").to_string(),
        });
    }
    out
}

fn attribute_params(cx: &Ctx, it: &Item, own: &[String]) -> String {
    let Some(md_model::Value::Xml(params)) = it
        .props
        .data_path
        .as_deref()
        .and_then(|p| metadata_attribute(cx, p))
        .and_then(|(_, a)| a.prop("ChoiceParameters"))
    else {
        return String::new();
    };
    let attr = |e: &md_model::XmlElem, name: &str| {
        e.attrs
            .iter()
            .find(|(n, _)| n.rsplit(':').next() == Some(name))
            .map(|(_, v)| v.clone())
    };
    let typed = |v: &md_model::XmlElem| -> Option<(String, String)> {
        let ty = attr(v, "type").unwrap_or_default();
        let raw = v.text.as_deref().unwrap_or("");
        if ty.ends_with("DesignTimeRef") {
            radio_design_time_ref(raw.trim()).or_else(|| predefined_mark(raw.trim()))
        } else if ty.starts_with("xs:") {
            Some((ty, raw.to_string()))
        } else {
            None
        }
    };
    let mut out = String::new();
    for i in &params.children {
        let Some(name) = attr(i, "name") else {
            continue;
        };
        if own.iter().any(|o| crate::names::same(o, &name)) {
            continue;
        }
        let Some(value) = i
            .children
            .iter()
            .find(|c| c.name.rsplit(':').next() == Some("value"))
        else {
            continue;
        };
        let mut item = String::new();
        item.push_str("<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\" name=\"");
        escape(&name, &mut item);
        item.push_str("\">");
        if attr(value, "nil").as_deref() == Some("true") {
            item.push_str("<value xsi:nil=\"true\"/>");
        } else if attr(value, "type").is_some_and(|t| t.ends_with("FixedArray")) {
            item.push_str("<value xsi:type=\"v8:FixedArray\">");
            let Some(values) = value.children.iter().map(typed).collect::<Option<Vec<_>>>() else {
                continue;
            };
            for (ty, t) in &values {
                leaf(&mut item, "v8:Value", &[("xsi:type", ty)], t);
            }
            item.push_str("</value>");
        } else if let Some((ty, t)) = typed(value) {
            leaf(&mut item, "value", &[("xsi:type", &ty)], &t);
        } else {
            continue;
        }
        item.push_str("</item>");
        out.push_str(&item);
    }
    out
}

fn tables_of_items(text: &str) -> std::collections::HashMap<String, String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Default::default();
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() != "Table")
        .filter_map(|n| {
            let name = n
                .attribute("name")
                .filter(|_| n.attribute("id").is_some())?;
            let table = n
                .ancestors()
                .find(|a| a.tag_name().name() == "Table")?
                .attribute("name")?;
            Some((name.to_string(), table.to_string()))
        })
        .collect()
}

fn link_path(cx: &Ctx, path: &str) -> Option<(Vec<String>, String, String)> {
    let shown = crate::items::russian_path(path);
    let parts: Vec<&str> = path.split('.').collect();
    if let [
        "Items" | "Элементы",
        table,
        "CurrentData" | "ТекущиеДанные",
        field,
    ] = parts.as_slice()
    {
        let id = cx.item_ids.get(*table)?;
        let of = format!("{}.{field}", cx.prop(table, "DataPath")?);
        let column = path_ids(cx.descr, &of)?.pop()?;
        let name = path_names(cx.descr, &of)?;
        let name = name.rsplit('.').next()?;
        return Some((
            vec![format!("{id}:02023637-7868-4a5f-8576-835a76e0c9ba"), column],
            format!(
                "ITEMS.{}.CURRENTDATA.{}",
                table.to_uppercase(),
                name.to_uppercase()
            ),
            shown,
        ));
    }
    Some((
        path_ids(cx.descr, path)?,
        path_names(cx.descr, path)?.to_uppercase(),
        shown,
    ))
}

fn library_picture(cx: &Ctx, name: &str, depth: usize) -> String {
    picture_of(cx, name, "Picture", "lf:pic", depth)
}

fn choice_button_picture(cx: &Ctx, name: &str, depth: usize) -> String {
    picture_of(cx, name, "ChoiceButtonPicture", "lf:choiceBtnPic", depth)
}

fn picture_of(cx: &Ctx, name: &str, prop: &str, tag: &str, depth: usize) -> String {
    let p = |part: &str| cx.prop(name, &format!("{prop}#{part}"));
    let (pic, opaque) = match (p("common"), p("std")) {
        (Some(c), _) => (c, p("transparent") == Some("false")),
        (None, Some(s)) => (s, p("opaque").is_some()),
        (None, None) => return String::new(),
    };
    let mut out = format!(
        "<{tag} xmlns:d{depth}p1=\"http://v8.1c.ru/8.1/data/ui\"{} ref=\"d{depth}p1:",
        if opaque { " t=\"false\"" } else { "" }
    );
    escape(pic, &mut out);
    out.push_str("\"/>");
    out
}

fn picture_data(out: &mut String, cx: &Ctx, it: &Item) {
    let p = |tag: &str| cx.prop(&it.name, tag);
    let yes = |tag: &str| p(tag).filter(|v| *v == "true");
    let n = cx.depth.get() + 2;
    let mut inner = library_picture(cx, &it.name, n);
    inner.push_str(&color_of(cx, &it.name, "BorderColor", "lf:brdClr", n));
    inner.push_str(&border_of(cx, &it.name));
    background_show_mode(cx, it, &mut inner);
    let events = events_of(it, PICTURE_EVENTS);
    let mut a: Vec<(&str, &str)> = [
        ("hyper", yes("Hyperlink")),
        ("pictureSize", p("PictureSize").filter(|v| *v != "RealSize")),
        ("zoomable", yes("Zoomable")),
        ("startDrag", yes("EnableStartDrag")),
    ]
    .into_iter()
    .filter_map(|(a, v)| Some((a, v?)))
    .collect();
    let tail: Vec<(&str, &str)> = [
        ("fileDragMode", p("FileDragMode")),
        ("drag", yes("EnableDrag")),
    ]
    .into_iter()
    .filter_map(|(a, v)| Some((a, v?)))
    .collect();
    if a.is_empty() && tail.is_empty() && inner.is_empty() && events.is_empty() {
        return;
    }
    inner.push_str(&color_of(cx, &it.name, "TextColor", "lf:picClr", n));
    inner.push_str(&events);
    a.push(("clearEvents", "true"));
    a.extend(tail);
    if inner.is_empty() {
        leaf(out, "lf:pictureData", &a, "");
    } else {
        open(out, "lf:pictureData", &a, false);
        out.push_str(&inner);
        end(out, "lf:pictureData");
    }
}

fn config_input_attrs(cx: &Ctx, name: &str) -> String {
    let p = |tag: &str| cx.prop(name, tag);
    let yes = |tag: &str| p(tag).filter(|v| *v == "true");
    let no = |tag: &str| p(tag).filter(|v| *v == "false");
    let set = |tag: &str| p(tag).filter(|v| !v.is_empty() && *v != "Auto");
    let mut out = String::new();
    for (attr, v) in [
        ("width", p("Width")),
        ("autoMaxHeight", no("AutoMaxHeight")),
        ("maxHeight", p("MaxHeight")),
        ("horStretch", p("HorizontalStretch")),
        ("verStretch", p("VerticalStretch")),
        ("rowsCount", p("Height")),
        ("autoMaxWidth", no("AutoMaxWidth")),
        ("maxWidth", p("MaxWidth")),
        ("mlt", yes("MultiLine")),
        ("wrap", no("Wrap")),
        ("mask", set("Mask")),
        ("psw", yes("PasswordMode")),
        ("choiceListBtn", yes("ChoiceListButton")),
        ("dropListBtn", p("DropListButton")),
        ("choiceBtn", p("ChoiceButton")),
        ("choiceBtnRepresentation", set("ChoiceButtonRepresentation")),
        ("heightControlVariant", set("HeightControlVariant")),
        ("format", set("Format")),
        ("clearBtn", p("ClearButton")),
        ("openBtn", p("OpenButton")),
        ("choiceHistory", set("ChoiceHistoryOnInput")),
        ("autoChoice", p("AutoChoiceIncomplete")),
        ("createBtn", p("CreateButton")),
        ("listChoice", yes("ListChoiceMode")),
        ("choiceListHeight", p("ChoiceListHeight")),
        ("quickChoice", p("QuickChoice")),
        ("choice", set("ChoiceFoldersAndItems")),
        ("spinBtn", yes("SpinButton")),
        ("inputFormat", set("EditFormat")),
        ("editTextUpdateMode", set("EditTextUpdate")),
        ("autoMark", yes("MarkRequiredComplete")),
        ("choiceType", no("ChooseType")),
        ("typeDomainEnabled", no("TypeDomainEnabled")),
        ("textEdit", no("TextEdit")),
        ("inputHint", p("InputHint").filter(|v| !v.is_empty())),
    ] {
        if let Some(v) = v {
            out.push_str(&format!(" {attr}=\""));
            escape(v, &mut out);
            out.push('"');
        }
    }
    out
}

fn input_attrs(cx: &Ctx, name: &str) -> String {
    let p = |tag: &str| cx.prop(name, tag);
    let mut out = String::new();
    let mut put = |attr: &str, v: Option<&str>| {
        if let Some(v) = v {
            out.push_str(&format!(" {attr}=\""));
            escape(v, &mut out);
            out.push('"');
        }
    };
    put("width", p("Width"));
    put("horStretch", p("HorizontalStretch"));
    put(
        "choice",
        p("ChoiceFoldersAndItems").filter(|v| cx.platform && *v == "FoldersAndItems"),
    );
    put("mlt", p("MultiLine").filter(|v| *v == "true"));
    put("rowsCount", p("Height"));
    put("autoMaxWidth", p("AutoMaxWidth").filter(|v| *v == "false"));
    put("maxWidth", p("MaxWidth"));
    put("wrap", p("Wrap").filter(|v| *v == "false"));
    put("mask", p("Mask").filter(|v| !v.is_empty()));
    put("psw", p("PasswordMode").filter(|_| cx.platform));
    put(
        "autoMark",
        p("MarkRequiredComplete").filter(|v| *v == "true"),
    );
    put(
        "choiceListBtn",
        p("ChoiceListButton").filter(|v| *v == "true"),
    );
    put("dropListBtn", p("DropListButton"));
    put("choiceBtn", p("ChoiceButton"));
    put("choiceBtnRepresentation", p("ChoiceButtonRepresentation"));
    put("clearBtn", p("ClearButton"));
    put("createBtn", p("CreateButton"));
    put("editTextUpdateMode", p("EditTextUpdate"));
    put("listChoice", p("ListChoiceMode").filter(|v| *v == "true"));
    put("quickChoice", p("QuickChoice"));
    put("choiceType", p("ChooseType").filter(|_| cx.platform));
    put("spinBtn", p("SpinButton").filter(|v| *v == "true"));
    put("inputFormat", p("EditFormat").filter(|v| !v.is_empty()));
    put(
        "typeDomainEnabled",
        p("TypeDomainEnabled").filter(|v| *v == "false"),
    );
    put("textEdit", p("TextEdit").filter(|v| *v == "false"));
    out
}

fn input_data(cx: &Ctx, it: &Item) -> String {
    let mut links = cx
        .links
        .get(&it.name)
        .map(Vec::as_slice)
        .unwrap_or(&[])
        .iter()
        .collect::<Vec<_>>();
    let of_attribute = attribute_links(cx, it);
    let own: Vec<String> = links.iter().map(|l| l.name.clone()).collect();
    links.extend(
        of_attribute
            .iter()
            .filter(|l| !own.iter().any(|o| crate::names::same(o, &l.name))),
    );
    let mut items = String::new();
    for l in links {
        let Some((ids, names, shown)) = link_path(cx, &l.path) else {
            continue;
        };
        items.push_str("<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">");
        leaf(&mut items, "name", &[], &l.name);
        leaf(&mut items, "mode", &[], &l.mode);
        for i in ids {
            leaf(&mut items, "pathItem", &[], &i);
        }
        leaf(&mut items, "webDataPath", &[], &names);
        leaf(&mut items, "strPath", &[], &shown);
        items.push_str("</item>");
    }
    let choice_form = cx
        .xml
        .get(&it.name)
        .and_then(|p| p.iter().find(|(t, _)| t == "ChoiceForm"))
        .and_then(|(_, f)| choice_form_id(cx.cfg, f));
    let spin = if cx.platform || cx.generated {
        input_attrs(cx, &it.name)
    } else {
        config_input_attrs(cx, &it.name)
    };
    let spin = spin.as_str();
    let min = match (
        cx.prop(&it.name, "MinValue"),
        cx.prop(&it.name, "MinValue#type"),
    ) {
        (Some(v), Some("xs:decimal")) => {
            if !items.is_empty() || choice_form.is_some() {
                cx.refused.borrow_mut().get_or_insert_with(|| {
                    format!(
                        "{}: a minimum with links of the choice parameters or a choice form",
                        it.name
                    )
                });
            }
            let mut s = String::from("<lf:minVal xsi:type=\"xs:decimal\">");
            escape(v, &mut s);
            s.push_str("</lf:minVal>");
            s
        }
        _ => String::new(),
    };
    let border = cx
        .prop(&it.name, "BorderColor")
        .and_then(|c| c.strip_prefix("style:"))
        .map(|style| {
            let n = cx.depth.get() + 2;
            format!("<lf:brdClr xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{style}</lf:brdClr>")
        })
        .unwrap_or_default();
    let mut data_events = String::new();
    if cx.platform {
        for (e, h) in &it.props.events {
            if let Some((_, id)) = INPUT_DATA_EVENTS.iter().find(|(n, _)| n == e) {
                data_events.push_str(&format!(
                    "<lf:event id=\"{id}\"><lf:handlers><lf:handler handlerName=\"{h}\" callType=\"Before\"/>\
</lf:handlers></lf:event>"
                ));
            }
        }
        if let Some(pic) = cx.prop(&it.name, "ChoiceButtonPicture#std") {
            let n = cx.depth.get() + 2;
            data_events.push_str(&format!(
                "<lf:pict xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui\" ref=\"d{n}p1:{pic}\"/>"
            ));
        }
        if let Some(tl) = cx.prop(&it.name, "TypeLink#path") {
            let parts: Vec<&str> = tl.split('.').collect();
            if parts.len() == 4
                && matches!(parts[0], "Items" | "Элементы")
                && matches!(parts[2], "CurrentData" | "ТекущиеДанные")
                && let Some(table_id) = cx.item_ids.get(parts[1])
                && let Some(table_dp) = cx.prop(parts[1], "DataPath")
                && let Some(col_ids) = path_ids(cx.descr, &format!("{table_dp}.{}", parts[3]))
                && let Some(col_id) = col_ids.last()
            {
                let web = format!(
                    "ITEMS.{}.CURRENTDATA.{}",
                    parts[1].to_uppercase(),
                    parts[3].to_uppercase()
                );
                let str_path = format!("Элементы.{}.ТекущиеДанные.{}", parts[1], parts[3]);
                const CORE: &str = "http://v8.1c.ru/8.2/managed-application/core";
                data_events.push_str(&format!(
                    "<lf:linkByType>\
<pathItem xmlns=\"{CORE}\">{table_id}:02023637-7868-4a5f-8576-835a76e0c9ba</pathItem>\
<pathItem xmlns=\"{CORE}\">{col_id}</pathItem>\
<webDataPath xmlns=\"{CORE}\">{web}</webDataPath>\
<strPath xmlns=\"{CORE}\">{str_path}</strPath>\
</lf:linkByType>"
                ));
            }
        }
    }
    let border = match label_font(cx, &it.name).filter(|_| cx.platform) {
        Some(f) => border + &f,
        None => border,
    };
    let params = if cx.platform || cx.generated {
        String::new()
    } else {
        data_events = events_of(it, INPUT_DATA_EVENTS);
        let own = cx.params.get(&it.name);
        let mut params = own.map(|p| p.items.clone()).unwrap_or_default();
        params.push_str(&attribute_params(
            cx,
            it,
            own.map_or(&[], |p| p.names.as_slice()),
        ));
        if !params.is_empty() {
            params = format!("<lf:choiceParams>{params}</lf:choiceParams>");
        }
        if let Some(items) = cx.values.get(&it.name) {
            write_value_list(&mut params, items, cx.depth.get() + 2);
        }
        params
    };
    let border = if cx.platform || cx.generated {
        border
    } else {
        let n = cx.depth.get() + 2;
        color_of(cx, &it.name, "TextColor", "lf:txtClr", n)
            + &color_of(cx, &it.name, "BackColor", "lf:bkClr", n)
            + &color_of(cx, &it.name, "BorderColor", "lf:brdClr", n)
            + &label_font(cx, &it.name).unwrap_or_default()
    };
    let own_events = if cx.platform {
        String::new()
    } else {
        std::mem::take(&mut data_events)
    };
    let clearing = (!data_events.is_empty()).then_some(data_events);
    if let Some(c) = clearing {
        return format!(
            "<lf:inputData{spin} extendedEditMultipleValues=\"false\" clearEvents=\"true\">{c}</lf:inputData>"
        );
    }
    if items.is_empty()
        && choice_form.is_none()
        && min.is_empty()
        && border.is_empty()
        && own_events.is_empty()
        && params.is_empty()
        && (cx.platform
            || cx.generated
            || choice_button_picture(cx, &it.name, cx.depth.get() + 2).is_empty())
    {
        return format!(
            "<lf:inputData{spin} extendedEditMultipleValues=\"false\" clearEvents=\"true\"/>"
        );
    }
    let mut data =
        format!("<lf:inputData{spin} extendedEditMultipleValues=\"false\" clearEvents=\"true\">");
    data.push_str(&own_events);
    data.push_str(&min);
    if !cx.platform && !cx.generated {
        data.push_str(&choice_button_picture(cx, &it.name, cx.depth.get() + 2));
    }
    if let Some(id) = choice_form {
        leaf(&mut data, "lf:choiceFormId", &[], &id);
    }
    if !items.is_empty() {
        data.push_str(&format!(
            "<lf:choiceParamLinks>{items}</lf:choiceParamLinks>"
        ));
    }
    data.push_str(&params);
    data.push_str(&border);
    data.push_str("</lf:inputData>");
    data
}

fn choice_form_id(cfg: &Configuration, name: &str) -> Option<String> {
    let parts: Vec<&str> = name.split('.').collect();
    match parts.as_slice() {
        ["CommonForm" | "ОбщаяФорма", n] => cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && o.name == *n)
            .map(|o| o.id.to_string()),
        [kind, n, "Form" | "Форма", f] => {
            let kind = appobj::model::ObjKind::from_word(kind)?.md_kind();
            let o = cfg
                .objects
                .iter()
                .find(|o| o.kind == kind && o.name == *n)?;
            o.forms
                .iter()
                .find(|x| x.kind == SubKind::Form && x.name == *f)
                .map(|x| x.id.to_string())
        }
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct RadioFieldData {
    radio_button_type: Option<String>,
    cols_count: u32,
    tb_repres: Option<String>,
    hor_stretch: Option<String>,
    orientation: Option<String>,
    element_title_height: u32,
    element_height: u32,
    element_width: u32,
    eq_width: Option<String>,
    items: Vec<RadioChoiceItem>,
    txt_clr: Option<String>,
    font: Option<Vec<(String, String)>>,
    brd_clr: Option<String>,
    bk_clr: Option<String>,
}

#[derive(Debug, Clone)]
struct RadioChoiceItem {
    value: RadioChoiceValue,
    presentation: Option<String>,
    check_state: i32,
}

#[derive(Debug, Clone)]
enum RadioChoiceValue {
    Nil,
    Typed { xsi_type: String, text: String },
}

impl RadioFieldData {
    fn is_default(&self) -> bool {
        self.radio_button_type.is_none()
            && self.cols_count == 0
            && self.tb_repres.is_none()
            && self.hor_stretch.is_none()
            && self.orientation.is_none()
            && self.element_title_height == 0
            && self.element_height == 0
            && self.element_width == 0
            && self.eq_width.is_none()
            && self.items.is_empty()
            && self.txt_clr.is_none()
            && self.font.is_none()
            && self.brd_clr.is_none()
            && self.bk_clr.is_none()
    }
}

const PREDEFINED: &str = "predefined:";

const PREDEFINED_KINDS: [(&str, &str, &str); 4] = [
    ("Catalog", "CatalogRef", "Справочник"),
    (
        "ChartOfCharacteristicTypes",
        "ChartOfCharacteristicTypesRef",
        "ПланВидовХарактеристик",
    ),
    ("ChartOfAccounts", "ChartOfAccountsRef", "ПланСчетов"),
    (
        "ChartOfCalculationTypes",
        "ChartOfCalculationTypesRef",
        "ПланВидовРасчета",
    ),
];

fn predefined_mark(raw: &str) -> Option<(String, String)> {
    let [kind, object, _] = raw.split('.').collect::<Vec<_>>()[..] else {
        return None;
    };
    let (_, ty, _) = PREDEFINED_KINDS.iter().find(|(k, _, _)| *k == kind)?;
    Some((format!("cfg:{ty}.{object}"), format!("{PREDEFINED}{raw}")))
}

pub(crate) fn fill_predefined(ex: &mut bsl_vm::Execution, elements: String) -> String {
    const ITEM: &str = "<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\" name=\"";
    const CLOSE: &str = "</item>";
    let mark = format!(">{PREDEFINED}");
    let mut out = elements;
    while let Some(at) = out.find(&mark).map(|n| n + 1) {
        let Some(end) = out[at..].find('<').map(|n| at + n) else {
            break;
        };
        let steps: Vec<&str> = out[at + PREDEFINED.len()..end].split('.').collect();
        let id = match steps[..] {
            [kind, object, item] => PREDEFINED_KINDS
                .iter()
                .find(|(k, _, _)| *k == kind)
                .and_then(|(_, _, ru)| {
                    let name = bsl_vm::Value::from(format!("{ru}.{object}.{item}").as_str());
                    let v = ex
                        .call_global("ПредопределенноеЗначение", &mut [bsl_vm::Arg::Val(name)])
                        .ok()?;
                    super::query::value_text(ex, &v).ok()?
                }),
            _ => None,
        };
        match id.filter(|id| !id.is_empty()) {
            Some(id) => out.replace_range(at..end, &id),
            None => {
                let from = out[..at].rfind(ITEM).unwrap_or(at);
                let to = out[at..].find(CLOSE).map_or(end, |n| at + n + CLOSE.len());
                out.replace_range(from..to, "");
            }
        }
    }
    out.replace("<lf:choiceParams></lf:choiceParams>", "")
}

fn radio_design_time_ref(raw: &str) -> Option<(String, String)> {
    const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";
    if let Some(rest) = raw.strip_prefix("Enum.") {
        if let Some((e, v)) = rest.split_once(".EnumValue.") {
            return Some((format!("cfg:EnumRef.{e}"), v.to_string()));
        }
        if let Some(e) = rest.strip_suffix(".EmptyRef") {
            return Some((format!("cfg:EnumRef.{e}"), String::new()));
        }
    }
    for (prefix, ref_prefix) in [
        ("Catalog.", "cfg:CatalogRef."),
        ("Document.", "cfg:DocumentRef."),
        (
            "ChartOfCharacteristicTypes.",
            "cfg:ChartOfCharacteristicTypesRef.",
        ),
        ("ChartOfAccounts.", "cfg:ChartOfAccountsRef."),
        (
            "ChartOfCalculationTypes.",
            "cfg:ChartOfCalculationTypesRef.",
        ),
        ("ExchangePlan.", "cfg:ExchangePlanRef."),
        ("BusinessProcess.", "cfg:BusinessProcessRef."),
        ("Task.", "cfg:TaskRef."),
    ] {
        if let Some(name) = raw
            .strip_prefix(prefix)
            .and_then(|r| r.strip_suffix(".EmptyRef"))
        {
            return Some((format!("{ref_prefix}{name}"), ZERO_UUID.to_string()));
        }
    }
    None
}

fn radio_bwa_non_default(raw: &str) -> Option<String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" => Some("true".to_string()),
        "false" => Some("false".to_string()),
        _ => None,
    }
}

fn choice_items(f: roxmltree::Node) -> Vec<RadioChoiceItem> {
    fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, tag: &str) -> Option<roxmltree::Node<'a, 'i>> {
        n.children()
            .find(|c| c.is_element() && c.tag_name().name() == tag)
    }
    let mut items = Vec::new();
    let Some(list) = child(f, "ChoiceList") else {
        return items;
    };
    for item in list
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Item")
    {
        let outer_pres = child(item, "Presentation").and_then(radio_lstr);
        let check_state = child(item, "CheckState")
            .and_then(|c| c.text())
            .and_then(|v| v.trim().parse::<i32>().ok())
            .unwrap_or(0);
        let Some(outer_val) = child(item, "Value") else {
            return Vec::new();
        };
        let outer_ty = outer_val.attribute((XSI, "type")).unwrap_or("");
        let (val_node, presentation) = if outer_ty.ends_with("FormChoiceListDesTimeValue") {
            let Some(inner_val) = child(outer_val, "Value") else {
                return Vec::new();
            };
            let inner_pres = child(outer_val, "Presentation").and_then(radio_lstr);
            (inner_val, inner_pres.or(outer_pres))
        } else {
            (outer_val, outer_pres)
        };
        let value = if val_node.attribute((XSI, "nil")) == Some("true") {
            RadioChoiceValue::Nil
        } else {
            let ty = val_node.attribute((XSI, "type")).unwrap_or("");
            let raw = val_node.text().unwrap_or("");
            if ty.ends_with(":DesignTimeRef") || ty == "DesignTimeRef" {
                let Some((xsi_type, text)) = radio_design_time_ref(raw.trim()) else {
                    return Vec::new();
                };
                RadioChoiceValue::Typed { xsi_type, text }
            } else if ty == "xs:string" {
                RadioChoiceValue::Typed {
                    xsi_type: "xs:string".to_string(),
                    text: raw.to_string(),
                }
            } else if !ty.is_empty() {
                RadioChoiceValue::Typed {
                    xsi_type: ty.to_string(),
                    text: raw.trim().to_string(),
                }
            } else {
                return Vec::new();
            }
        };
        items.push(RadioChoiceItem {
            value,
            presentation,
            check_state,
        });
    }
    items
}

fn choice_lists(text: &str) -> std::collections::HashMap<String, Vec<RadioChoiceItem>> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Default::default();
    };
    doc.descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "InputField")
        .filter_map(|f| {
            let items = choice_items(f);
            (!items.is_empty()).then(|| Some((f.attribute("name")?.to_string(), items)))?
        })
        .collect()
}

fn radio_lstr(node: roxmltree::Node) -> Option<String> {
    let mut first = None;
    for item in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "item")
    {
        let lang = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "lang")
            .and_then(|c| c.text())
            .unwrap_or("");
        let content = item
            .children()
            .find(|c| c.is_element() && c.tag_name().name() == "content")
            .and_then(|c| c.text())
            .unwrap_or("");
        if content.is_empty() {
            continue;
        }
        if lang == "ru" {
            return Some(content.to_string());
        }
        if first.is_none() {
            first = Some(content.to_string());
        }
    }
    first
}

fn radio_fields(text: &str) -> std::collections::HashMap<String, RadioFieldData> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = xml_tree::parse(text.trim_start_matches('\u{feff}')) else {
        return out;
    };
    fn local(n: &roxmltree::Node, name: &str) -> bool {
        n.is_element() && n.tag_name().name() == name
    }
    fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
        n.children().find(|c| local(c, name))
    }
    fn text_of(n: roxmltree::Node, name: &str) -> Option<String> {
        child(n, name)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    }
    fn color_of(n: roxmltree::Node, name: &str) -> Option<String> {
        text_of(n, name).filter(|c| !c.eq_ignore_ascii_case("auto"))
    }
    for f in doc.descendants().filter(|n| local(n, "RadioButtonField")) {
        let Some(name) = f.attribute("name") else {
            continue;
        };
        let radio_button_type = text_of(f, "RadioButtonType").filter(|v| v != "Auto");
        let cols_count = text_of(f, "ColumnsCount")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        let tb_repres = text_of(f, "TumblerRepresentation").filter(|v| v != "Auto");
        let hor_stretch = text_of(f, "HorizontalStretch").and_then(|v| radio_bwa_non_default(&v));
        let orientation = text_of(f, "Orientation").filter(|v| v != "Vertical");
        let element_title_height = text_of(f, "ItemTitleHeight")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        let element_height = text_of(f, "ItemHeight")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        let element_width = text_of(f, "ItemWidth")
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0);
        let eq_width = text_of(f, "EqualColumnsWidth").and_then(|v| radio_bwa_non_default(&v));
        let txt_clr = color_of(f, "TextColor");
        let brd_clr = color_of(f, "BorderColor");
        let bk_clr = color_of(f, "BackColor");
        let font = child(f, "Font").and_then(|fn_node| {
            if fn_node.attribute("kind") == Some("AutoFont") {
                return None;
            }
            let attrs: Vec<(String, String)> = fn_node
                .attributes()
                .map(|a| (a.name().to_string(), a.value().to_string()))
                .collect();
            (!attrs.is_empty()).then_some(attrs)
        });
        let items = choice_items(f);
        let data = RadioFieldData {
            radio_button_type,
            cols_count,
            tb_repres,
            hor_stretch,
            orientation,
            element_title_height,
            element_height,
            element_width,
            eq_width,
            items,
            txt_clr,
            font,
            brd_clr,
            bk_clr,
        };
        if !data.is_default() {
            out.insert(name.to_string(), data);
        }
    }
    out
}

fn write_radio_color(out: &mut String, tag: &str, value: &str, depth: usize) {
    if let Some((prefix, name)) = value.split_once(':') {
        let ns = match prefix {
            "style" => Some("http://v8.1c.ru/8.1/data/ui/style"),
            "web" => Some("http://v8.1c.ru/8.1/data/ui/colors/web"),
            "win" => Some("http://v8.1c.ru/8.1/data/ui/colors/windows"),
            "pal" => Some("http://v8.1c.ru/8.1/data/ui/colors/palette"),
            _ => None,
        };
        if let Some(ns) = ns {
            out.push_str(&format!("<{tag} xmlns:d{depth}p1=\"{ns}\">d{depth}p1:"));
            escape(name, out);
            out.push_str(&format!("</{tag}>"));
            return;
        }
    }
    leaf(out, tag, &[], value);
}

fn write_value_list(out: &mut String, items: &[RadioChoiceItem], depth: usize) {
    if items.is_empty() {
        return;
    }
    out.push_str("<lf:valList><v8:valueType/>");
    out.push_str(&format!(
        "<v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
        items.len() - 1
    ));
    for (k, item) in items.iter().enumerate() {
        out.push_str("<v8:item>");
        match &item.value {
            RadioChoiceValue::Nil => out.push_str("<v8:value xsi:nil=\"true\"/>"),
            RadioChoiceValue::Typed { xsi_type, text } => match xsi_type.strip_prefix("ent:") {
                Some(local) => {
                    let n = depth + 2;
                    let ns = format!("xmlns:d{n}p1");
                    let ty = format!("d{n}p1:{local}");
                    leaf(
                        out,
                        "v8:value",
                        &[
                            (ns.as_str(), "http://v8.1c.ru/8.1/data/enterprise"),
                            ("xsi:type", ty.as_str()),
                        ],
                        text,
                    );
                }
                None => leaf(out, "v8:value", &[("xsi:type", xsi_type)], text),
            },
        }
        if let Some(p) = item.presentation.as_deref().filter(|p| !p.is_empty()) {
            leaf(out, "v8:presentation", &[], p);
        }
        if item.check_state != 0 {
            let cs = item.check_state.to_string();
            leaf(out, "v8:checkState", &[("xsi:type", "xs:decimal")], &cs);
        }
        out.push_str(&format!(
            "<v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
        ));
    }
    out.push_str("</lf:valList>");
}

fn write_radio_data(out: &mut String, d: &RadioFieldData, depth: usize) {
    if d.is_default() {
        return;
    }
    let cols_s = (d.cols_count != 0).then(|| d.cols_count.to_string());
    let eth_s = (d.element_title_height != 0).then(|| d.element_title_height.to_string());
    let eh_s = (d.element_height != 0).then(|| d.element_height.to_string());
    let ew_s = (d.element_width != 0).then(|| d.element_width.to_string());
    let mut attrs: Vec<(&str, &str)> = Vec::new();
    if let Some(v) = d.radio_button_type.as_deref() {
        attrs.push(("radioButtonType", v));
    }
    if let Some(v) = cols_s.as_deref() {
        attrs.push(("colsCount", v));
    }
    if let Some(v) = d.tb_repres.as_deref() {
        attrs.push(("tbRepres", v));
    }
    if let Some(v) = d.hor_stretch.as_deref() {
        attrs.push(("horStretch", v));
    }
    if let Some(v) = d.orientation.as_deref() {
        attrs.push(("orientation", v));
    }
    if let Some(v) = eth_s.as_deref() {
        attrs.push(("elementTitleHeight", v));
    }
    if let Some(v) = eh_s.as_deref() {
        attrs.push(("elementHeight", v));
    }
    if let Some(v) = ew_s.as_deref() {
        attrs.push(("elementWidth", v));
    }
    if let Some(v) = d.eq_width.as_deref() {
        attrs.push(("eqWidth", v));
    }
    let has_children = !d.items.is_empty()
        || d.txt_clr.is_some()
        || d.font.is_some()
        || d.brd_clr.is_some()
        || d.bk_clr.is_some();
    if !has_children {
        leaf(out, "lf:radioData", &attrs, "");
        return;
    }
    open(out, "lf:radioData", &attrs, false);
    write_value_list(out, &d.items, depth);
    if let Some(c) = d.txt_clr.as_deref() {
        write_radio_color(out, "lf:txtClr", c, depth);
    }
    if let Some(f_attrs) = d.font.as_deref() {
        let mut all: Vec<(&str, &str)> = Vec::new();
        if let Some(reference) = f_attrs
            .iter()
            .find(|(k, _)| k == "ref")
            .map(|(_, v)| v.as_str())
        {
            match reference.split_once(':').map(|(p, _)| p) {
                Some("style") => all.push(("xmlns:style", "http://v8.1c.ru/8.1/data/ui/style")),
                Some("sys") => all.push(("xmlns:sys", "http://v8.1c.ru/8.1/data/ui/fonts/system")),
                _ => {}
            }
        }
        for (k, v) in f_attrs {
            all.push((k.as_str(), v.as_str()));
        }
        leaf(out, "lf:fnt", &all, "");
    }
    if let Some(c) = d.brd_clr.as_deref() {
        write_radio_color(out, "lf:brdClr", c, depth);
    }
    if let Some(c) = d.bk_clr.as_deref() {
        write_radio_color(out, "lf:bkClr", c, depth);
    }
    out.push_str("</lf:radioData>");
}

fn multiple_values(cx: &Ctx, it: &Item) -> Option<String> {
    let name = it.name.as_str();
    if cx.prop(name, "ExtendedEditMultipleValues") != Some("true") {
        return None;
    }
    let path = cx.prop(name, "MultipleValueDataPath")?;
    let id = path_ids(cx.descr, path)?.pop()?;
    let column = path_names(cx.descr, path)?
        .rsplit('.')
        .next()?
        .to_uppercase();
    let config = !cx.platform && !cx.generated;
    let mut out = String::from("<lf:inputData");
    if config {
        out.push_str(&config_input_attrs(cx, name));
    }
    if cx.prop(name, "MultipleValuesHyperlink") == Some("true") {
        out.push_str(" multipleValuesHyperlink=\"true\"");
    }
    if config && cx.prop(name, "ShowCheckBoxesInDropList") == Some("false") {
        out.push_str(" showCheckBoxesInDropList=\"false\"");
    }
    out.push_str(" clearEvents=\"true\">");
    if config {
        out.push_str(&events_of(it, INPUT_DATA_EVENTS));
        if let Some(p) = cx.params.get(name) {
            out.push_str(&format!("<lf:choiceParams>{}</lf:choiceParams>", p.items));
        }
    }
    out.push_str("<lf:multipleValueDataPath>");
    out.push_str(&format!(
        "<lf:id>{id}</lf:id></lf:multipleValueDataPath><lf:multipleValueDataPathName>"
    ));
    escape(&column, &mut out);
    out.push_str("</lf:multipleValueDataPathName></lf:inputData>");
    Some(out)
}

fn write_section_table(out: &mut String, cx: &Ctx, it: &Item, t: &super::autoitems::TableItems) {
    if cx.row_actions {
        cx.next_id.set(cx.next_id.get() + 2);
    }
    for g in cx.table_groups.iter().filter(|g| g.table == it.name) {
        let start = cx.next_id.get();
        cx.group_starts.borrow_mut().insert(g.name.clone(), start);
        cx.next_id.set(start + auto_ids(&g.items));
    }
    if let Some(bar) = it
        .parts
        .iter()
        .find(|p| matches!(p.kind, ItemKind::AutoCommandBar) && has_source(cx, &p.children))
    {
        for menu in &it.parts {
            if matches!(menu.kind, ItemKind::ContextMenu) {
                reserve_menu_groups(cx, t, &menu.children);
            }
        }
        reserve_nested_sources(cx, &bar.children);
    }
    if cx.platform {
        super::sysform_dcs_dialogs::write_autofill_columns(
            out,
            cx.form,
            &it.name,
            &cx.next_id,
            cx.depth.get(),
            super::session::window_interface(cx.cfg) == "Версия8_5",
            super::sysform_dcs_dialogs::ColNames::of(cx.cfg),
        );
    }
    if let Some(t) = cx.user_settings.iter().find(|t| t.name == it.name) {
        t.write_columns(
            out,
            &cx.next_id,
            cx.depth.get(),
            super::sysform_dcs_dialogs::ColNames::of(cx.cfg),
        );
    }
    for c in &it.children {
        write_item(out, cx, c);
    }
    for p in &it.parts {
        out.push_str("<lf:predefined>");
        let id = p.id.to_string();
        let attrs = [("id", id.as_str()), ("name", p.name.as_str())];
        match p.kind {
            ItemKind::ContextMenu | ItemKind::AutoCommandBar => {
                let _predefined = Deeper::new(cx);
                let _bar = Deeper::new(cx);
                let (tag, kind, auto) = if matches!(p.kind, ItemKind::ContextMenu) {
                    ("lf:contextMenu", "ContextMenu", &t.context_menu)
                } else {
                    ("lf:autoCommandBar", "AutoCommandBar", &t.bar)
                };
                let start = out.len();
                open(out, tag, &[attrs[0], attrs[1], ("kind", kind)], false);
                let opened = out.len();
                if t.no_std_bar && matches!(p.kind, ItemKind::AutoCommandBar) {
                    out.push_str("<lf:autoMenuData fillStd=\"false\"/>");
                } else if matches!(p.kind, ItemKind::AutoCommandBar)
                    && p.props.autofill == Some(false)
                    && !t.force_bar_fill
                {
                    let mut a: Vec<(&str, &str)> = Vec::new();
                    if let Some(h) = cx.prop(&p.name, "HorizontalAlign") {
                        a.push(("hAlign", h));
                    }
                    a.push(("fillStd", "false"));
                    leaf(out, "lf:autoMenuData", &a, "");
                } else if !cx.generated
                    && matches!(p.kind, ItemKind::ContextMenu)
                    && p.props.autofill == Some(false)
                {
                    out.push_str("<lf:contextMenuData fillStd=\"false\"/>");
                }
                for a in auto {
                    write_auto(out, cx, a);
                }
                for c in &p.children {
                    write_item(out, cx, c);
                }
                if out.len() == opened && cx.user_settings.iter().any(|t| t.name == it.name) {
                    out.truncate(start);
                    leaf(out, &format!("{tag}Ref"), &attrs, "");
                } else if out.len() == opened {
                    out.pop();
                    out.push_str("/>");
                } else {
                    end(out, tag);
                }
            }
            ItemKind::SearchStringAddition
            | ItemKind::ViewStatusAddition
            | ItemKind::SearchControlAddition
                if cx.platform
                    && !["СтрокаПоиска", "СостояниеПросмотра", "УправлениеПоиском"]
                        .iter()
                        .any(|s| p.name.ends_with(s)) =>
            {
                let (tag, kind, number) = match p.kind {
                    ItemKind::SearchStringAddition => (
                        "lf:searchStringRepresentation",
                        "SearchStringRepresentation",
                        0,
                    ),
                    ItemKind::ViewStatusAddition => {
                        ("lf:viewStatusRepresentation", "ViewStatusRepresentation", 1)
                    }
                    _ => ("lf:searchControl", "SearchControl", 2),
                };
                open(out, tag, &[attrs[0], attrs[1], ("kind", kind)], false);
                for q in &p.parts {
                    out.push_str("<lf:predefined>");
                    if matches!(q.kind, ItemKind::ContextMenu) {
                        let qid = q.id.to_string();
                        leaf(
                            out,
                            "lf:contextMenu",
                            &[
                                ("id", qid.as_str()),
                                ("name", q.name.as_str()),
                                ("kind", "ContextMenu"),
                            ],
                            "",
                        );
                    } else {
                        write_item(out, cx, q);
                    }
                    out.push_str("</lf:predefined>");
                }
                out.push_str(&format!(
                    "<lf:source><lf:elementId>{}</lf:elementId><lf:additionId>{number}</lf:additionId></lf:source>",
                    it.id
                ));
                if matches!(p.kind, ItemKind::SearchControlAddition) {
                    for a in &own_search_control(cx, t) {
                        write_auto(out, cx, a);
                    }
                    reserve_source_group(cx, &it.name, t);
                    reserve_free_search(cx, &it.name, t);
                }
                end(out, tag);
            }
            ItemKind::ViewStatusAddition
                if cx
                    .prop(&p.name, "HorizontalLocation")
                    .is_some_and(|h| h != "Auto") =>
            {
                let kind = ("kind", "ViewStatusRepresentation");
                open(
                    out,
                    "lf:viewStatusRepresentation",
                    &[attrs[0], attrs[1], kind],
                    false,
                );
                for q in &p.parts {
                    out.push_str("<lf:predefined>");
                    write_item(out, cx, q);
                    out.push_str("</lf:predefined>");
                }
                out.push_str(&format!(
                    "<lf:source><lf:elementId>{}</lf:elementId><lf:additionId>1</lf:additionId></lf:source>",
                    it.id
                ));
                let align = cx.prop(&p.name, "HorizontalLocation").unwrap_or_default();
                leaf(out, "lf:viewStatusData", &[("hAlign", align)], "");
                end(out, "lf:viewStatusRepresentation");
            }
            ItemKind::SearchStringAddition
            | ItemKind::ViewStatusAddition
            | ItemKind::SearchControlAddition => {
                write_item(out, cx, p);
                if matches!(p.kind, ItemKind::SearchControlAddition) {
                    for a in &own_search_control(cx, t) {
                        write_auto(out, cx, a);
                    }
                    reserve_source_group(cx, &it.name, t);
                    reserve_free_search(cx, &it.name, t);
                }
                for q in &p.parts {
                    out.push_str("<lf:predefined>");
                    write_item(out, cx, q);
                    out.push_str("</lf:predefined>");
                }
            }
            _ => write_item(out, cx, p),
        }
        out.push_str("</lf:predefined>");
    }
    if let Some((_, t)) = cx.tables.iter().find(|(n, _)| *n == it.name) {
        reserve_source_group(cx, &it.name, t);
    }
}

fn own_search_control(
    cx: &Ctx,
    t: &super::autoitems::TableItems,
) -> Vec<super::autoitems::AutoItem> {
    let mut buttons = t.search_control.clone();
    if cx.free_before.borrow().is_empty() {
        return buttons;
    }
    let mut taken: std::collections::HashSet<String> =
        cx.item_ids.keys().map(|n| bsl_prim::fold_name(n)).collect();
    taken.extend(cx.free_before.borrow().iter().cloned());
    for a in t.context_menu.iter().chain(&t.bar).chain(&t.source_bar) {
        super::autoitems::each_item(a, &mut |a| {
            taken.insert(bsl_prim::fold_name(&a.name));
        });
    }
    for a in &mut buttons {
        super::autoitems::each_item_mut(a, &mut |a| {
            if a.name.is_empty() || !taken.contains(&bsl_prim::fold_name(&a.name)) {
                taken.insert(bsl_prim::fold_name(&a.name));
                return;
            }
            let base = a
                .name
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .to_string();
            let mut n = 1;
            let mut candidate = format!("{base}{n}");
            while taken.contains(&bsl_prim::fold_name(&candidate)) {
                n += 1;
                candidate = format!("{base}{n}");
            }
            taken.insert(bsl_prim::fold_name(&candidate));
            a.name = candidate;
        });
    }
    buttons
}

type SourceGroup = (i32, i32, Vec<super::autoitems::AutoItem>);

fn reserve_source_group(cx: &Ctx, table: &str, t: &super::autoitems::TableItems) {
    let Some(name) = &t.source_group else {
        return;
    };
    if cx.source_groups.borrow().contains_key(name) {
        return;
    }
    let Some(&table_id) = cx.item_ids.get(table) else {
        return;
    };
    let start = cx.next_id.get();
    let mut count = 0;
    for a in &t.source_bar {
        super::autoitems::each_item(a, &mut |_| count += 1);
    }
    cx.next_id.set(start + 2 * count);
    cx.source_groups
        .borrow_mut()
        .insert(name.clone(), (table_id, start, t.source_bar.clone()));
}

fn reserve_free_search(cx: &Ctx, table: &str, t: &super::autoitems::TableItems) {
    let free: Vec<String> = cx
        .free_additions
        .iter()
        .filter(|(n, f)| {
            f.table_name == table && f.addition == 2 && !cx.free_written.borrow().contains(*n)
        })
        .map(|(n, _)| n.clone())
        .collect();
    let [name] = free.as_slice() else {
        if free.len() > 1 {
            cx.refused.borrow_mut().get_or_insert_with(|| {
                format!("several search controls of the table {table} outside it")
            });
        }
        return;
    };
    let mut taken: std::collections::HashSet<String> =
        cx.item_ids.keys().map(|n| bsl_prim::fold_name(n)).collect();
    for a in t
        .context_menu
        .iter()
        .chain(&t.bar)
        .chain(&t.search_control)
        .chain(&t.source_bar)
    {
        super::autoitems::each_item(a, &mut |a| {
            taken.insert(bsl_prim::fold_name(&a.name));
        });
    }
    let mut buttons = t.search_control.clone();
    for a in &mut buttons {
        super::autoitems::each_item_mut(a, &mut |a| {
            let base = a
                .name
                .trim_end_matches(|c: char| c.is_ascii_digit())
                .to_string();
            let mut n = 1;
            let mut candidate = base.clone();
            while taken.contains(&bsl_prim::fold_name(&candidate)) {
                candidate = format!("{base}{n}");
                n += 1;
            }
            taken.insert(bsl_prim::fold_name(&candidate));
            a.name = candidate;
        });
    }
    let start = cx.next_id.get();
    let mut count = 0;
    for a in &buttons {
        super::autoitems::each_item(a, &mut |_| count += 1);
    }
    cx.next_id.set(start + 2 * count);
    cx.free_search
        .borrow_mut()
        .insert(name.clone(), (start, buttons));
}

pub(crate) fn locate<'c>(
    cfg: &'c Configuration,
    form_id: &str,
) -> Result<
    (
        brace::Guid,
        Option<MdKind>,
        Option<&'c md_model::forms::Form>,
    ),
    DescrError,
> {
    if super::pform::is_platform(form_id)
        && let Some(f) = super::pform::by_key(form_id)
        && let Some(id) = brace::Guid::parse(f.uuid)
    {
        return Ok((id, None, None));
    }
    if let Some(g) = super::generated::of_urn(cfg, form_id) {
        super::generated::form_xml(cfg, &g).map_err(DescrError::Unobserved)?;
        return Ok((g.pseudo, Some(g.object.kind), None));
    }
    if let Some(uuid) = form_id.strip_prefix("urn:form:md:7:")
        && let Some(o) = cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonForm && o.id.to_string() == uuid)
    {
        return Ok((o.id, None, o.form.as_ref()));
    }
    let uuid = form_id
        .strip_prefix("urn:form:md:0:")
        .ok_or_else(|| DescrError::Unobserved(format!("the items of the form {form_id}")))?;
    for o in &cfg.objects {
        if o.kind == MdKind::CommonForm && o.id.to_string() == uuid {
            return Ok((o.id, None, o.form.as_ref()));
        }
        if let Some(f) = o
            .forms
            .iter()
            .find(|f| f.kind == SubKind::Form && f.id.to_string() == uuid)
        {
            return Ok((f.id, Some(o.kind), f.form.as_ref()));
        }
    }
    Err(DescrError::UnknownForm)
}

pub(crate) fn elements(cfg: &Configuration, form_id: &str) -> Result<String, DescrError> {
    elements_with(
        cfg,
        form_id,
        &Vec::new(),
        &super::rights::FormRights::default(),
    )
}

pub(crate) type ListRights = Vec<ListAccess>;

pub(crate) fn interactive_delete(ex: &mut bsl_vm::Execution, name: &str) -> Option<bool> {
    let right = (|| -> Result<bool, bsl_vm::Exception> {
        let md = ex.global_property("Метаданные")?;
        let catalogs = ex.get_member(&md, "Справочники")?;
        let o = ex.get_member(&catalogs, name)?;
        let v = ex.call_global(
            "ПравоДоступа",
            &mut [
                bsl_vm::Arg::Val(bsl_vm::Value::from("ИнтерактивноеУдаление")),
                bsl_vm::Arg::Val(o),
            ],
        )?;
        Ok(matches!(v, bsl_vm::Value::Bool(true)))
    })();
    right.ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ListAccess {
    pub kind: MdKind,
    pub name: String,
    pub denied: Vec<&'static str>,
}

impl ListAccess {
    pub fn delete_right(&self) -> bool {
        !self
            .denied
            .iter()
            .any(|c| *c == "Delete" || *c == "DeleteRecord")
    }
}

pub(crate) fn list_rights(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form_id: &str,
) -> ListRights {
    let v85 = super::session::window_interface(cfg) == "Версия8_5";
    let Ok((id, _, _)) = locate(cfg, form_id) else {
        return Vec::new();
    };
    let Some(desc) = form_desc(cfg, id) else {
        return Vec::new();
    };
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let mut out: ListRights = Vec::new();
    for a in desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
    {
        let Some(main) = super::dlist::list_attr(&text, &a.name).main_table else {
            continue;
        };
        let mut parts = main.split('.');
        let (Some(word), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Some((kind, collection)) = list_kind(word) else {
            continue;
        };
        if out.iter().any(|e| e.kind == kind && e.name == name) {
            continue;
        }
        let mut has = |right: &str, configuration: bool| -> bool {
            (|| -> Result<bool, bsl_vm::Exception> {
                let md = ex.global_property("Метаданные")?;
                let target = if configuration {
                    md
                } else {
                    let all = ex.get_member(&md, collection)?;
                    ex.get_member(&all, name)?
                };
                let v = ex.call_global(
                    "ПравоДоступа",
                    &mut [
                        bsl_vm::Arg::Val(bsl_vm::Value::from(right)),
                        bsl_vm::Arg::Val(target),
                    ],
                )?;
                Ok(matches!(v, bsl_vm::Value::Bool(true)))
            })()
            .unwrap_or(false)
        };
        let denied: Vec<&'static str> = super::autoitems::LIST_COMMAND_RIGHTS
            .iter()
            .filter(|c| !super::autoitems::command_allowed(c, kind, &mut has))
            .map(|c| c.command)
            .collect();
        if v85 || !denied.is_empty() {
            out.push(ListAccess {
                kind,
                name: name.to_string(),
                denied,
            });
        }
    }
    out
}

fn list_kind(word: &str) -> Option<(MdKind, &'static str)> {
    Some(match word {
        "Catalog" | "Справочник" => (MdKind::Catalog, "Справочники"),
        "Document" | "Документ" => (MdKind::Document, "Документы"),
        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => (
            MdKind::ChartOfCharacteristicTypes,
            "ПланыВидовХарактеристик",
        ),
        "ChartOfAccounts" | "ПланСчетов" => (MdKind::ChartOfAccounts, "ПланыСчетов"),
        "ChartOfCalculationTypes" | "ПланВидовРасчета" => {
            (MdKind::ChartOfCalculationTypes, "ПланыВидовРасчета")
        }
        "InformationRegister" | "РегистрСведений" => {
            (MdKind::InformationRegister, "РегистрыСведений")
        }
        "AccumulationRegister" | "РегистрНакопления" => {
            (MdKind::AccumulationRegister, "РегистрыНакопления")
        }
        "AccountingRegister" | "РегистрБухгалтерии" => {
            (MdKind::AccountingRegister, "РегистрыБухгалтерии")
        }
        "CalculationRegister" | "РегистрРасчета" => {
            (MdKind::CalculationRegister, "РегистрыРасчета")
        }
        "BusinessProcess" | "БизнесПроцесс" => {
            (MdKind::BusinessProcess, "БизнесПроцессы")
        }
        "Task" | "Задача" => (MdKind::Task, "Задачи"),
        "ExchangePlan" | "ПланОбмена" => (MdKind::ExchangePlan, "ПланыОбмена"),
        "FilterCriterion" | "КритерийОтбора" => {
            (MdKind::FilterCriterion, "КритерииОтбора")
        }
        _ => return None,
    })
}

fn access_of<'r>(rights: &'r ListRights, o: &md_model::MdObject) -> Option<&'r ListAccess> {
    rights.iter().find(|e| e.kind == o.kind && e.name == o.name)
}

pub(crate) type ManualColumns = Vec<(String, Vec<(String, String, u32)>)>;

const RIGHTS_CACHE_CAP: usize = 64;

pub(crate) fn elements_with(
    cfg: &Configuration,
    form_id: &str,
    manual: &ManualColumns,
    rights: &super::rights::FormRights,
) -> Result<String, DescrError> {
    if manual.is_empty() && !rights.has_element_overrides() {
        static CACHE: super::descr::ConfigCache<String, std::sync::Arc<str>> =
            super::descr::ConfigCache::new();
        return CACHE
            .get_or_try_insert_with(cfg, form_id.to_string(), || {
                elements_with_uncached(cfg, form_id, manual, rights).map(std::sync::Arc::from)
            })
            .map(|s| s.to_string());
    }
    if manual.is_empty() && super::extmd::active_ext().is_none() {
        type ByRights =
            super::descr::ConfigCache<(String, super::rights::FormRights), std::sync::Arc<str>>;
        static CACHE: ByRights = ByRights::with_cap(RIGHTS_CACHE_CAP);
        return CACHE
            .get_or_try_insert_with(cfg, (form_id.to_string(), rights.clone()), || {
                elements_with_uncached(cfg, form_id, manual, rights).map(std::sync::Arc::from)
            })
            .map(|s| s.to_string());
    }
    elements_with_uncached(cfg, form_id, manual, rights)
}

pub(crate) fn elements_with_uncached(
    cfg: &Configuration,
    form_id: &str,
    manual: &ManualColumns,
    rights: &super::rights::FormRights,
) -> Result<String, DescrError> {
    let xml = elements_of_description(cfg, form_id, manual, rights)?;
    if super::generated::of_urn(cfg, form_id)
        .is_some_and(|g| g.kind == super::generated::GenKind::ReportVariant)
    {
        return super::composer_items::variant::with_tables(&xml).map_err(DescrError::Unobserved);
    }
    Ok(xml)
}

fn elements_of_description(
    cfg: &Configuration,
    form_id: &str,
    manual: &ManualColumns,
    rights: &super::rights::FormRights,
) -> Result<String, DescrError> {
    let (id, kind, summary) = locate(cfg, form_id)?;
    let desc = form_desc(cfg, id)
        .ok_or_else(|| DescrError::Unobserved("the description of the form is not read".into()))?;
    let desc = if rights.choice_off.is_empty() {
        desc
    } else {
        let mut d = (*desc).clone();
        choice_off_tables(&mut d.items, &rights.choice_off);
        super::descr::drop_unavailable_list_buttons(&mut d);
        std::sync::Arc::new(d)
    };
    let desc = if rights.added_columns.is_empty() {
        desc
    } else {
        let mut d = (*desc).clone();
        for (k, path) in rights.added_columns.iter().enumerate() {
            add_list_column(&mut d.items, path, k);
        }
        std::sync::Arc::new(d)
    };
    let descr = descr_of(cfg, form_id)?;
    let platform = super::pform::by_key(form_id).filter(|_| super::pform::is_platform(form_id));
    let commands: Vec<(String, i32)> = match platform {
        Some(f) => super::pform::commands(f),
        None => {
            let mut cmds: Vec<(String, i32)> = summary
                .map(|s| {
                    s.commands
                        .iter()
                        .map(|c| (c.name.clone(), c.id as i32))
                        .collect()
                })
                .unwrap_or_default();
            for c in super::adopted::added_commands(cfg, id).iter() {
                cmds.push((c.name.clone(), c.id));
            }
            cmds
        }
    };
    let text_arc = super::descr::form_xml_arc(cfg, id);
    let text = text_arc.as_deref().unwrap_or("");
    let mut props = item_props(text);
    for t in &rights.choice_off {
        if let Some(p) = props.get_mut(t) {
            p.retain(|(tag, _)| tag != "ChoiceMode");
        }
    }
    if let Some(name) = props.iter().find_map(|(n, p)| {
        (p.iter().any(|(t, _)| t == "MinValue")
            && p.iter()
                .any(|(t, _)| t == "ChoiceParameterLinks#present" || t == "ChoiceForm"))
        .then_some(n)
    }) {
        return Err(DescrError::Unobserved(format!(
            "{name}: a minimum with links of the choice parameters or a choice form"
        )));
    }
    let storage = cfg
        .objects
        .iter()
        .any(|o| o.kind == MdKind::SettingsStorage && o.forms.iter().any(|f| f.id == id));
    let mut auto = auto_items(cfg, id, &desc, text, rights)?;
    if form_prop(text, "Customizable").as_deref() == Some("false")
        && let Some(items) = auto.as_mut()
    {
        items.retain(|a| a.name != "ФормаИзменитьФорму");
    }
    if let Some(items) = auto.as_mut()
        && let Some(e) = main_list_object(cfg, &desc).and_then(|o| access_of(&rights.list, o))
    {
        super::autoitems::drop_denied(items, &["Форма".to_string()], &e.denied);
    }
    if let Some(items) = auto.as_mut() {
        drop_fixed_rows(items, &desc);
    }
    if platform.is_some()
        && let Some(items) = auto.as_mut()
    {
        let excluded: Vec<String> = excluded_form_commands(text)
            .iter()
            .filter_map(|n| FORM_COMMANDS.iter().find(|(c, _)| c == n))
            .map(|(_, id)| format!("0:{id}"))
            .collect();
        hide_excluded(items, &excluded);
    }
    if platform.is_none()
        && let Some(items) = auto.as_mut()
    {
        hide_excluded(items, &list_excluded(text, &command_kind(&desc)));
    }
    let group = form_group_items(cfg, &desc, text, rights)?;
    let (source_bars, source_placed_default, mut taken_names) =
        source_bar_items(cfg, id, &desc, text, rights)?;
    let menu_globals = menu_global_groups(cfg, &desc, text, rights, &mut taken_names)?;
    if source_placed_default && let Some(items) = auto.as_mut() {
        super::autoitems::clear_default_button(items);
    }
    if !source_bars.is_empty()
        && let Some(items) = auto.as_mut()
    {
        super::autoitems::dedup_names(items, &mut taken_names);
    }
    let table_groups = table_groups(cfg, &desc, text, rights)?;
    if let Some(items) = auto.as_mut()
        && desc
            .attributes
            .iter()
            .any(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
        && platform.is_none()
        && table_groups.iter().any(|g| !g.global)
    {
        second_names(items);
    }
    let report_settings = super::generated::of_urn(cfg, form_id).is_some_and(|g| {
        matches!(
            g.kind,
            super::generated::GenKind::ReportSettings | super::generated::GenKind::ReportVariant
        )
    });
    let autoform = super::generated::of_urn(cfg, form_id).is_some();
    let as_platform = platform.is_some()
        || storage && super::session::client_interface_variant(cfg) != "Version8_2";
    let mut tables = table_items(cfg, &desc, text, as_platform, autoform, rights);
    let mut user_settings = Vec::new();
    if platform.is_none() && super::session::window_interface(cfg) != "Версия8_5" {
        user_settings_tables(&descr, &desc.items, &props, &mut user_settings);
        let mut taken = std::collections::BTreeSet::new();
        for t in &user_settings {
            let excluded = excluded_of_user_settings(cfg, id, text, t);
            let mut items = t.items(&mut taken);
            let ids: Vec<String> = excluded.iter().map(|u| format!("{}:{u}", t.id)).collect();
            for list in [
                &mut items.context_menu,
                &mut items.bar,
                &mut items.search_control,
            ] {
                hide_excluded(list, &ids);
            }
            items.excluded = FILTER_TABLE_COMMANDS
                .iter()
                .map(|(_, u)| *u)
                .filter(|u| excluded.iter().any(|e| e == u))
                .collect();
            if items.excluded.len() != excluded.len() {
                items.excluded.clear();
            }
            tables.retain(|(n, _)| *n != t.name);
            tables.push((t.name.clone(), items));
        }
    }
    if platform.is_some() {
        tables.extend(super::sysform_dcs_dialogs::autofill_tables(
            id,
            super::session::window_interface(cfg) == "Версия8_5",
        ));
    }
    if let Some(why) = tables.iter().find_map(|(_, t)| t.refused.clone()) {
        return Err(DescrError::Unobserved(why));
    }
    for (table, group, items) in menu_globals {
        if let Some((_, t)) = tables.iter_mut().find(|(n, _)| *n == table) {
            t.menu_globals.push((group, items));
        }
    }
    elements_body(
        cfg,
        &desc,
        &descr,
        kind,
        &commands,
        Added {
            form_id,
            bar: auto.as_deref(),
            tables: &tables,
            user_settings: &user_settings,
            reserved: platform.map_or_else(
                || super::generated::of_urn(cfg, form_id).map_or(0, |g| g.reserved(cfg)),
                |f| f.last_id,
            ),
            platform: platform.is_some() || report_settings,
            row_actions: platform.is_some_and(|f| f.row_actions),
            form: id,
            xml: &props,
            generated: super::generated::of_urn(cfg, form_id).is_some(),
            record_form: super::generated::of_urn(cfg, form_id)
                .is_some_and(|g| g.kind == super::generated::GenKind::Record),
            folder: super::generated::of_urn(cfg, form_id)
                .is_some_and(|g| g.kind == super::generated::GenKind::Folder),
            text,
            manual,
            form_group: group.as_ref(),
            source_bars: &source_bars,
            table_groups: &table_groups,
            rights,
        },
    )
}

pub(crate) fn user_hidden(
    cfg: &Configuration,
    form_id: &str,
) -> std::collections::BTreeSet<String> {
    static CACHE: super::descr::ConfigCache<
        String,
        std::sync::Arc<std::collections::BTreeSet<String>>,
    > = super::descr::ConfigCache::new();
    (*CACHE.get_or_insert_with(cfg, form_id.to_string(), || {
        std::sync::Arc::new(match locate(cfg, form_id) {
            Ok((id, _, _)) => {
                form_desc(cfg, id).map_or_else(Default::default, |d| user_hidden_items(&d))
            }
            Err(_) => Default::default(),
        })
    }))
    .clone()
}

pub(crate) fn user_hidden_with(
    cfg: &Configuration,
    form_id: &str,
    rights: &super::rights::FormRights,
) -> std::collections::BTreeSet<String> {
    let mut hidden = user_hidden(cfg, form_id);
    for n in &rights.user_shown_items {
        hidden.remove(n);
    }
    hidden.extend(rights.user_hidden_items.iter().cloned());
    hidden
}

pub(crate) fn bar_hidden(cfg: &Configuration, form_id: &str) -> std::collections::BTreeSet<String> {
    static CACHE: super::descr::ConfigCache<
        String,
        std::sync::Arc<std::collections::BTreeSet<String>>,
    > = super::descr::ConfigCache::new();
    (*CACHE.get_or_insert_with(cfg, form_id.to_string(), || {
        let Ok((id, _, _)) = locate(cfg, form_id) else {
            return std::sync::Arc::new(Default::default());
        };
        let text = super::descr::form_xml_arc(cfg, id);
        std::sync::Arc::new(bar_hidden_in(text.as_deref().unwrap_or("")))
    }))
    .clone()
}

fn bar_hidden_in(text: &str) -> std::collections::BTreeSet<String> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Default::default();
    };
    let child = |n: roxmltree::Node, name: &str| {
        n.children()
            .find(|c| c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    };
    doc.descendants()
        .filter(|n| n.tag_name().name() == "CommandInterface")
        .filter_map(|ci| ci.children().find(|c| c.tag_name().name() == "CommandBar"))
        .flat_map(|bar| {
            bar.children()
                .filter(|n| n.tag_name().name() == "Item")
                .collect::<Vec<_>>()
        })
        .filter(|n| child(*n, "Type").as_deref() == Some("Added"))
        .filter(|n| child(*n, "DefaultVisible").as_deref() == Some("false"))
        .filter_map(|n| {
            let name = child(n, "Command")?
                .strip_prefix(super::autoitems::COMMON_COMMAND)?
                .to_string();
            Some(format!("ФормаОбщаяКоманда{name}"))
        })
        .collect()
}

fn user_hidden_items(desc: &FormDesc) -> std::collections::BTreeSet<String> {
    fn walk(items: &[Item], out: &mut std::collections::BTreeSet<String>) {
        for it in items {
            if it.props.user_visible_common == Some(false) {
                out.insert(it.name.clone());
            }
            walk(&it.children, out);
            for part in &it.parts {
                walk(&part.children, out);
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    walk(&desc.items, &mut out);
    if let Some(bar) = &desc.auto_command_bar {
        walk(&bar.children, &mut out);
    }
    out
}

pub(crate) fn field_titles(cfg: &Configuration, form_id: &str) -> Vec<(String, String)> {
    static CACHE: super::descr::ConfigCache<String, std::sync::Arc<Vec<(String, String)>>> =
        super::descr::ConfigCache::new();
    (*CACHE.get_or_insert_with(cfg, form_id.to_string(), || {
        let mut titles = field_titles_uncached(cfg, form_id, true);
        if super::generated::of_urn(cfg, form_id)
            .is_some_and(|g| g.kind == super::generated::GenKind::ReportVariant)
        {
            titles.extend(super::composer_items::variant::titles());
        }
        for table in filled_user_settings(cfg, form_id).iter() {
            titles.extend(super::sysform_dcs_dialogs::user_settings_titles(table));
        }
        for (name, title) in super::sysform_dcs_dialogs::dcs_dialog_titles(form_id) {
            match titles.iter_mut().find(|(n, _)| *n == name) {
                Some(own) if own.1.is_empty() => own.1 = title,
                Some(_) => {}
                None => titles.push((name, title)),
            }
        }
        std::sync::Arc::new(titles)
    }))
    .clone()
}

fn column_title(text: &str, attr: &str, field: &str) -> Option<String> {
    let doc = xml_tree::parse(text).ok()?;
    let named = |n: &roxmltree::Node, tag: &str, name: &str| {
        n.is_element() && n.tag_name().name() == tag && n.attribute("name") == Some(name)
    };
    let a = doc.descendants().find(|n| named(n, "Attribute", attr))?;
    let c = a.descendants().find(|n| named(n, "Column", field))?;
    own_title(c)
}

fn added_column_title(text: &str, table: &str, column: &str) -> Option<String> {
    let doc = xml_tree::parse(text).ok()?;
    let c = doc
        .descendants()
        .filter(|n| {
            n.tag_name().name() == "AdditionalColumns" && n.attribute("table") == Some(table)
        })
        .flat_map(|n| n.children())
        .find(|n| n.tag_name().name() == "Column" && n.attribute("name") == Some(column))?;
    own_title(c).or_else(|| Some(column.to_string()))
}

fn own_title(node: roxmltree::Node) -> Option<String> {
    let title = node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "Title")?;
    title
        .descendants()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
        .find(|i| {
            i.children()
                .any(|l| l.tag_name().name() == "lang" && l.text() == Some("ru"))
        })
        .and_then(|i| i.children().find(|c| c.tag_name().name() == "content"))
        .and_then(|c| c.text())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

pub(crate) fn description(cfg: &Configuration, form_id: &str) -> Option<std::sync::Arc<str>> {
    let (id, _, _) = locate(cfg, form_id).ok()?;
    super::descr::form_xml_arc(cfg, id)
}

pub(crate) fn data_titles(cfg: &Configuration, form_id: &str) -> Vec<(String, String)> {
    field_titles_uncached(cfg, form_id, false)
}

fn field_titles_uncached(cfg: &Configuration, form_id: &str, own: bool) -> Vec<(String, String)> {
    let Ok((id, _, _)) = locate(cfg, form_id) else {
        return Vec::new();
    };
    let Some(desc) = form_desc(cfg, id) else {
        return Vec::new();
    };
    let text_arc = super::descr::form_xml_arc(cfg, id);
    let text = text_arc.as_deref().unwrap_or("");
    let object_of = |attr: &str| -> Option<&md_model::MdObject> {
        let a = desc.attributes.iter().find(|a| a.name == attr)?;
        let full = match a.ty.types.iter().find_map(|t| t.strip_prefix("cfg:")) {
            Some("DynamicList") => super::dlist::list_attr(text, attr).main_table?,
            Some(t) => {
                let (kind, name) = t.split_once('.')?;
                let kind = kind
                    .strip_suffix("Object")
                    .or_else(|| kind.strip_suffix("RecordManager"))?;
                format!("{kind}.{name}")
            }
            None => return None,
        };
        let (kind, name) = full.split_once('.')?;
        let kind = match kind {
            "Catalog" | "Справочник" => MdKind::Catalog,
            "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
            "AccumulationRegister" | "РегистрНакопления" => {
                MdKind::AccumulationRegister
            }
            "DocumentJournal" | "ЖурналДокументов" => MdKind::DocumentJournal,
            "Document" | "Документ" => MdKind::Document,
            "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => {
                MdKind::ChartOfCharacteristicTypes
            }
            "ChartOfAccounts" | "ПланСчетов" => MdKind::ChartOfAccounts,
            "Report" | "Отчет" => MdKind::Report,
            "DataProcessor" | "Обработка" => MdKind::DataProcessor,
            _ => return None,
        };
        cfg.objects
            .iter()
            .find(|o| o.kind == kind && o.name == name)
    };
    let ru = |l: &md_model::LocalString| {
        l.0.iter()
            .find(|(lang, t)| lang == "ru" && !t.is_empty())
            .map(|(_, t)| t.clone())
    };
    fn walk(
        items: &[Item],
        out: &mut Vec<(String, String)>,
        title: &dyn Fn(&Item) -> Option<String>,
    ) {
        for it in items {
            if let Some(t) = title(it) {
                out.push((it.name.clone(), t));
            }
            walk(&it.children, out, title);
        }
    }
    let platform = super::pform::is_platform(form_id) || super::hippo::storage_form(cfg, form_id);
    let title = |it: &Item| -> Option<String> {
        if !matches!(
            it.kind,
            ItemKind::InputField | ItemKind::LabelField | ItemKind::CheckBoxField
        ) && !matches!(
            it.kind.xml(),
            "TextDocumentField"
                | "SpreadSheetDocumentField"
                | "PictureField"
                | "RadioButtonField"
                | "HTMLDocumentField"
                | "FormattedDocumentField"
        ) && !(platform && matches!(it.kind, ItemKind::Table))
        {
            return None;
        }
        if own && let Some(t) = it.props.title.as_ref().and_then(|t| t.any()) {
            return Some(t.to_string());
        }
        let path = it.props.data_path.as_deref()?;
        if path.split('.').any(|s| step_and_item(s).1.is_some()) {
            let path = path_without_items(path);
            let steps: Vec<&str> = path.split('.').collect();
            return match steps.as_slice() {
                [attr, column] => {
                    column_title(text, attr, column).or_else(|| Some((*column).to_string()))
                }
                [attr, table, column] => {
                    let stored = object_of(attr)?.children.iter().find(|c| {
                        c.tag == md_model::ChildTag::TabularSection && c.name == *table
                    })?;
                    match stored.children.iter().find(|c| c.name == *column) {
                        Some(c) => ru(&c.synonym).or_else(|| Some(c.name.clone())),
                        None => added_column_title(text, &format!("{attr}.{table}"), column),
                    }
                }
                _ => None,
            };
        }
        match path.split_once('.') {
            Some((attr, field)) => {
                let list = super::dlist::list_attr(text, attr);
                if let Some(t) = list_ref_title(cfg, &list, field, &ru) {
                    return t;
                }
                if list.manual_query {
                    let (column, standard) = match field {
                        "Code" | "Код" => ("Код", Some("Code")),
                        "Description" | "Наименование" => {
                            ("Наименование", Some("Description"))
                        }
                        "Parent" | "Родитель" => ("Родитель", Some("Parent")),
                        "Owner" | "Владелец" => ("Владелец", Some("Owner")),
                        f => (f, None),
                    };
                    let main = list.query_text.as_deref().zip(object_of(attr));
                    let Some(((_, o), f)) = main.and_then(|(q, o)| {
                        Some((
                            (q, o),
                            super::dlist::same_named_attribute(q, &o.name, column)?,
                        ))
                    }) else {
                        if let Some(t) =
                            object_of(attr).and_then(|o| standard_field_title(o, field, &ru))
                        {
                            return Some(t);
                        }
                        return Some(super::dlist::title_of(field));
                    };
                    if let Some(std_en) = standard {
                        return Some(
                            standard_synonym(o, std_en, &ru).unwrap_or_else(|| column.to_string()),
                        );
                    }
                    let own = o
                        .attributes()
                        .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&f));
                    return Some(own.map_or_else(
                        || field.to_string(),
                        |a| ru(&a.synonym).unwrap_or_else(|| a.name.clone()),
                    ));
                }
                if list.table_own
                    && object_of(attr).is_some_and(|o| {
                        !o.children.iter().any(|c| c.name == field)
                            && ![
                                "Дата",
                                "Номер",
                                "Тип",
                                "Ссылка",
                                "Date",
                                "Number",
                                "Type",
                                "Ref",
                            ]
                            .contains(&field)
                    })
                {
                    return Some(super::dlist::title_of(field));
                }
                if let Some(o) = object_of(attr)
                    && o.kind == MdKind::ChartOfAccounts
                {
                    let (indirect, coa_field) = match field
                        .strip_prefix("Ref.")
                        .or_else(|| field.strip_prefix("Ссылка."))
                    {
                        Some(sub) => (true, sub),
                        None => (false, field),
                    };
                    let compat_ge_833 = !matches!(
                        cfg.props
                            .iter()
                            .find(|p| p.name == "CompatibilityMode")
                            .and_then(|p| match &p.value {
                                md_model::Value::Text(t) => Some(t.as_str()),
                                _ => None,
                            }),
                        Some(
                            "Version8_1"
                                | "Version8_2_13"
                                | "Version8_2_16"
                                | "Version8_3_1"
                                | "Version8_3_2"
                        )
                    );
                    let coa_std = match coa_field {
                        "Code" | "Код" => Some(("Code", "Код", true)),
                        "Description" | "Наименование" => {
                            Some(("Description", "Наименование", true))
                        }
                        "Type" | "Вид" | "Тип" => Some(("Type", "Вид", true)),
                        "OffBalance" | "Забалансовый" => {
                            Some(("OffBalance", "Забалансовый", true))
                        }
                        "Order" | "Порядок" => Some(("Order", "Порядок", true)),
                        "Parent" | "Родитель" => Some(("Parent", "Родитель", true)),
                        "Ref" | "Ссылка" => Some(("Ref", "Ссылка", true)),
                        "DeletionMark" | "ПометкаУдаления" => {
                            Some(("DeletionMark", "Пометка удаления", true))
                        }
                        "Predefined" | "Предопределенный" => {
                            Some(("Predefined", "Предопределенный", indirect || !compat_ge_833))
                        }
                        "PredefinedDataName" | "ИмяПредопределенныхДанных" => {
                            Some((
                                "PredefinedDataName",
                                "Имя предопределенных данных",
                                indirect,
                            ))
                        }
                        _ => None,
                    };
                    if let Some((std_en, default_ru, use_synonym)) = coa_std {
                        let synonym = use_synonym
                            .then(|| standard_synonym(o, std_en, &ru))
                            .flatten();
                        return Some(synonym.unwrap_or_else(|| default_ru.to_string()));
                    }
                }
                let standard = match field {
                    "Code" | "Код" => Some(("Code", "Код")),
                    "Description" | "Наименование" => {
                        Some(("Description", "Наименование"))
                    }
                    "Parent" | "Родитель" => Some(("Parent", "Родитель")),
                    "Owner" | "Владелец" => Some(("Owner", "Владелец")),
                    _ => None,
                };
                if let Some((std_en, default_ru)) = standard {
                    let synonym = object_of(attr).and_then(|o| standard_synonym(o, std_en, &ru));
                    return Some(synonym.unwrap_or_else(|| default_ru.to_string()));
                }
                if platform && let Some(t) = column_title(text, attr, field) {
                    return Some(t);
                }
                let o = object_of(attr)?;
                let field = field
                    .strip_prefix("Ref.")
                    .or_else(|| field.strip_prefix("Ссылка."))
                    .unwrap_or(field);
                let a = o.children.iter().find(|a| {
                    a.name == field
                        && matches!(
                            a.tag,
                            md_model::ChildTag::Attribute
                                | md_model::ChildTag::Dimension
                                | md_model::ChildTag::Resource
                                | md_model::ChildTag::Column
                                | md_model::ChildTag::AccountingFlag
                        )
                })?;
                Some(
                    ru(&a.synonym)
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| a.name.clone()),
                )
            }
            None => {
                let a = desc.attributes.iter().find(|a| a.name == path)?;
                Some(
                    a.title
                        .as_ref()
                        .and_then(|t| t.any())
                        .map_or_else(|| a.name.clone(), str::to_string),
                )
            }
        }
    };
    let mut out = Vec::new();
    let platform = super::pform::by_key(form_id).is_some();
    let collection_column = |it: &Item| -> Option<String> {
        let (attr, field) = it.props.data_path.as_deref()?.split_once('.')?;
        let a = desc.attributes.iter().find(|a| a.name == attr)?;
        a.ty.types
            .iter()
            .any(|t| matches!(t.as_str(), "v8:ValueTable" | "v8:ValueTree"))
            .then(|| field.to_string())
    };
    let title = |it: &Item| {
        title(it).or_else(|| {
            if platform && let Some(t) = collection_column(it) {
                return Some(t);
            }
            (platform
                && matches!(
                    it.kind,
                    ItemKind::InputField | ItemKind::LabelField | ItemKind::CheckBoxField
                ))
            .then(String::new)
        })
    };
    walk(&desc.items, &mut out, &title);
    out
}

fn standard_field_title(
    o: &md_model::MdObject,
    field: &str,
    ru: &dyn Fn(&md_model::LocalString) -> Option<String>,
) -> Option<String> {
    let register = matches!(
        o.kind,
        MdKind::InformationRegister | MdKind::AccumulationRegister | MdKind::AccountingRegister
    );
    let document = o.kind == MdKind::Document;
    let characteristic = o.kind == MdKind::ChartOfCharacteristicTypes;
    let default_ru = match field {
        "Posted" if document => "Проведен",
        "Date" if document => "Дата",
        "Number" if document => "Номер",
        "DeletionMark" if !register => "Пометка удаления",
        "Ref" if !register => "Ссылка",
        "Predefined" if !register && !document => "Предопределенный",
        "PredefinedDataName" if !register && !document => "Имя предопределенных данных",
        "IsFolder" if o.kind == MdKind::Catalog || characteristic => "Это группа",
        "ValueType" if characteristic => "Тип значения",
        "Period" if register => "Период",
        "Recorder" if register => "Регистратор",
        "LineNumber" if register => "Номер строки",
        "Active" if register => "Активность",
        _ => return None,
    };
    Some(standard_synonym(o, field, ru).unwrap_or_else(|| default_ru.to_string()))
}

fn list_ref_title(
    cfg: &Configuration,
    list: &super::dlist::ListAttr,
    field: &str,
    ru: &dyn Fn(&md_model::LocalString) -> Option<String>,
) -> Option<Option<String>> {
    if !(list.manual_query || list.table_own) || !field.contains('.') {
        return None;
    }
    ref_path_title(cfg, list.query_text.as_deref()?, field, ru)
}

fn ref_path_title(
    cfg: &Configuration,
    query: &str,
    path: &str,
    ru: &dyn Fn(&md_model::LocalString) -> Option<String>,
) -> Option<Option<String>> {
    use md_model::{ChildTag, MdObject};
    let mut segs = path.split('.');
    let column = segs.next()?;
    let rest: Vec<&str> = segs.collect();
    fn is_ref(f: &str) -> bool {
        matches!(f, "Ref" | "Ссылка")
    }
    fn own<'o>(o: &'o MdObject, f: &str) -> Option<&'o md_model::Child> {
        o.children.iter().find(|c| {
            bsl_prim::fold_name(&c.name) == bsl_prim::fold_name(f)
                && matches!(
                    c.tag,
                    ChildTag::Attribute
                        | ChildTag::Dimension
                        | ChildTag::Resource
                        | ChildTag::Column
                        | ChildTag::AccountingFlag
                )
        })
    }
    fn targets<'c>(
        cfg: &'c Configuration,
        td: &md_model::TypeDescription,
    ) -> Option<Vec<&'c MdObject>> {
        let mut out: Vec<&MdObject> = Vec::new();
        for t in &td.types {
            let name = t.name.to_string();
            let local = name.strip_prefix("cfg:").unwrap_or(&name);
            let o = super::dcs::ref_object(cfg, local)?;
            if !out.iter().any(|x| std::ptr::eq(*x, o)) {
                out.push(o);
            }
        }
        (!out.is_empty()).then_some(out)
    }
    fn next<'c>(cfg: &'c Configuration, o: &'c MdObject, f: &str) -> Option<Vec<&'c MdObject>> {
        if is_ref(f) {
            return Some(if o.kind == MdKind::DocumentJournal {
                super::dlist::journal_documents(cfg, o)
            } else {
                vec![o]
            });
        }
        if o.kind == MdKind::DocumentJournal {
            return targets(cfg, &super::dlist::journal_column_type(cfg, o, f)?);
        }
        targets(cfg, own(o, f)?.type_desc()?)
    }
    let sources = super::dlist::column_sources(query, column);
    if sources.is_empty() {
        return None;
    }
    let mut objects: Vec<&MdObject> = Vec::new();
    for (table, field) in &sources {
        let (kind, name) = table.split_once('.')?;
        let kind = appobj::model::ObjKind::from_word(kind)?.md_kind();
        let o = cfg.objects.iter().find(|o| {
            o.kind == kind && bsl_prim::fold_name(&o.name) == bsl_prim::fold_name(name)
        })?;
        for t in next(cfg, o, field)? {
            if !objects.iter().any(|x| std::ptr::eq(*x, t)) {
                objects.push(t);
            }
        }
    }
    let (last, middle) = rest.split_last()?;
    for f in middle {
        let mut deeper: Vec<&MdObject> = Vec::new();
        for o in &objects {
            if !is_ref(f) && o.kind != MdKind::DocumentJournal && own(o, f).is_none() {
                continue;
            }
            for t in next(cfg, o, f)? {
                if !deeper.iter().any(|x| std::ptr::eq(*x, t)) {
                    deeper.push(t);
                }
            }
        }
        if deeper.is_empty() {
            return None;
        }
        objects = deeper;
    }
    let standard = match *last {
        "Code" | "Код" => Some(("Code", "Код")),
        "Description" | "Наименование" => Some(("Description", "Наименование")),
        "Date" | "Дата" => Some(("Date", "Дата")),
        "Number" | "Номер" => Some(("Number", "Номер")),
        "Owner" | "Владелец" => Some(("Owner", "Владелец")),
        "Parent" | "Родитель" => Some(("Parent", "Родитель")),
        "Ref" | "Ссылка" => Some(("Ref", "Ссылка")),
        _ => None,
    };
    let mut titles: Vec<String> = Vec::new();
    for o in &objects {
        let has_standard = |en: &str| match en {
            "Date" | "Number" => matches!(
                o.kind,
                MdKind::Document | MdKind::BusinessProcess | MdKind::Task
            ),
            "Code" | "Description" => !matches!(o.kind, MdKind::Document | MdKind::Enum),
            "Owner" => o.kind == MdKind::Catalog,
            "Parent" => matches!(
                o.kind,
                MdKind::Catalog | MdKind::ChartOfAccounts | MdKind::ChartOfCharacteristicTypes
            ),
            _ => true,
        };
        let t = match standard {
            Some((en, _)) if !has_standard(en) => None,
            Some((en, default_ru)) => {
                Some(standard_synonym(o, en, ru).unwrap_or_else(|| default_ru.to_string()))
            }
            None => own(o, last).map(|a| {
                ru(&a.synonym)
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| a.name.clone())
            }),
        };
        if let Some(t) = t
            && !titles.contains(&t)
        {
            titles.push(t);
        }
    }
    match titles.as_slice() {
        [] => None,
        [t] => Some(Some(t.clone())),
        _ => Some(None),
    }
}

fn standard_synonym(
    o: &md_model::MdObject,
    name: &str,
    ru: &dyn Fn(&md_model::LocalString) -> Option<String>,
) -> Option<String> {
    fn xml_ru(x: &md_model::XmlElem) -> Option<String> {
        x.children
            .iter()
            .filter(|i| i.name.ends_with("item"))
            .find(|i| {
                i.children
                    .iter()
                    .any(|c| c.name.ends_with("lang") && c.text.as_deref() == Some("ru"))
            })
            .and_then(|i| i.children.iter().find(|c| c.name.ends_with("content")))
            .and_then(|c| c.text.clone())
            .filter(|t| !t.is_empty())
    }
    match o.prop("StandardAttributes")? {
        md_model::Value::StandardAttributes(l) => {
            let a = l.iter().find(|a| a.name == name)?;
            a.props
                .iter()
                .find(|p| p.name == "Synonym" || p.name.ends_with(":Synonym"))
                .and_then(|p| match &p.value {
                    md_model::Value::LStr(l) => ru(l),
                    md_model::Value::Xml(x) => xml_ru(x),
                    _ => None,
                })
        }
        md_model::Value::Xml(x) => {
            let a = x.children.iter().find(|c| {
                c.name.ends_with("StandardAttribute")
                    && c.attrs.iter().any(|(k, v)| k == "name" && v == name)
            })?;
            let syn = a.children.iter().find(|c| c.name.ends_with("Synonym"))?;
            xml_ru(syn)
        }
        _ => None,
    }
}

pub(crate) fn auto_titles(cfg: &Configuration, form_id: &str) -> Vec<(String, String)> {
    fn flat(items: &[super::autoitems::AutoItem], out: &mut Vec<(String, String)>) {
        for a in items {
            if !a.name.is_empty() {
                out.push((a.name.clone(), a.title.clone()));
            }
            flat(&a.children, out);
        }
    }
    let mut out = Vec::new();
    let Ok((id, _, _)) = locate(cfg, form_id) else {
        return out;
    };
    let Some(desc) = form_desc(cfg, id) else {
        return out;
    };
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let no_rights = super::rights::FormRights::default();
    if let Ok(Some(auto)) = auto_items(cfg, id, &desc, &text, &no_rights) {
        flat(&auto, &mut out);
    }
    if let Ok(Some((_, auto))) = form_group_items(cfg, &desc, &text, &no_rights) {
        flat(&auto, &mut out);
    }
    if let Ok((bars, _, _)) = source_bar_items(cfg, id, &desc, &text, &no_rights) {
        for (_, _, auto) in bars {
            flat(&auto, &mut out);
        }
    }
    let platform = super::pform::is_platform(form_id);
    let autoform = super::generated::of_urn(cfg, form_id).is_some();
    for (_, t) in table_items(cfg, &desc, &text, platform, autoform, &no_rights) {
        out.extend(t.all().map(|a| (a.name.clone(), a.title.clone())));
    }
    out
}

struct Added<'a> {
    form_id: &'a str,
    bar: Option<&'a [super::autoitems::AutoItem]>,
    tables: &'a [(String, super::autoitems::TableItems)],
    user_settings: &'a [super::sysform_dcs_dialogs::UserSettingsTable],
    reserved: i32,
    xml: &'a std::collections::HashMap<String, Vec<(String, String)>>,
    generated: bool,
    record_form: bool,
    folder: bool,
    text: &'a str,
    manual: &'a ManualColumns,
    form_group: Option<&'a (String, Vec<super::autoitems::AutoItem>)>,
    source_bars: &'a [(String, bool, Vec<super::autoitems::AutoItem>)],
    table_groups: &'a [TableGroup],
    platform: bool,
    row_actions: bool,
    form: brace::Guid,
    rights: &'a super::rights::FormRights,
}

fn count_tables(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| usize::from(i.kind.xml() == "Table") + count_tables(&i.children))
        .sum()
}

fn form_header(text: &str) -> String {
    const MAP: &[(&str, &str)] = &[
        ("ShowTitle", "showTitle"),
        ("SaveDataInSettings", "saveFormDataInSettings"),
        ("AutoSaveDataInSettings", "autoSaveFormDataInSettings"),
        ("WindowOpeningMode", "lockMode"),
        ("Width", "width"),
        ("EnterKeyBehavior", "enterKeyBehavior"),
        ("Height", "height"),
        ("AutoTitle", "autoTitle"),
        ("AutoURL", "autoURL"),
        ("Group", "grouping"),
        ("HorizontalAlign", "hAlign"),
        ("VerticalAlign", "vAlign"),
        ("VerticalSpacing", "verticalSpacing"),
        ("BaseFontVariant", "baseFontVariant"),
        ("VerticalScroll", "scrollMode"),
        ("AutoFillCheck", "autoFillCheck"),
        ("Customizable", "customizable"),
        ("ReadOnly", "readOnly"),
        ("CommandBarLocation", "commandBarLocation"),
        ("ConversationsRepresentation", "convRepresentation"),
        ("ShowCommandBar", "showCommandBar"),
        ("CollapseItemsByImportanceVariant", "collapseVariant"),
    ];
    let props = form_top_props(text);
    let mut out = String::new();
    for (tag, attr) in MAP {
        if let Some((_, v)) = props.iter().find(|(n, _)| n == tag) {
            out.push_str(&format!(" {attr}=\""));
            escape(v, &mut out);
            out.push('"');
        }
    }
    out
}

pub(crate) fn form_top_props(text: &str) -> Vec<(String, String)> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.root_element()
        .children()
        .filter(|n| n.is_element() && n.children().all(|c| c.is_text()))
        .map(|n| {
            (
                n.tag_name().name().to_string(),
                n.text().unwrap_or("").trim().to_string(),
            )
        })
        .collect()
}

fn document_add_props(text: &str) -> Option<String> {
    let props = form_top_props(text);
    let get = |n: &str| props.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
    let (auto_time, posting, repost) = (
        get("AutoTime")?,
        get("UsePostingMode")?,
        get("RepostOnWrite")?,
    );
    Some(format!(
        "<lf:addProps><lf:prop><lf:id>2</lf:id><lf:val xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\" \
xsi:type=\"d4p1:AutoTimeMode\">{auto_time}</lf:val></lf:prop><lf:prop><lf:id>3</lf:id><lf:val \
xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\" xsi:type=\"d4p1:PostingModeUse\">{posting}</lf:val></lf:prop>\
<lf:prop><lf:id>4</lf:id><lf:val xsi:type=\"xs:boolean\">{repost}</lf:val></lf:prop><lf:prop><lf:id>24</lf:id>\
<lf:val xsi:type=\"xs:boolean\">false</lf:val></lf:prop><lf:prop><lf:id>25</lf:id><lf:val xsi:nil=\"true\"/>\
</lf:prop><lf:prop><lf:id>26</lf:id><lf:val xsi:type=\"xs:boolean\">true</lf:val></lf:prop></lf:addProps>"
    ))
}

fn count_fields(items: &[Item]) -> usize {
    items
        .iter()
        .map(|i| usize::from(i.kind.xml().ends_with("Field")) + count_fields(&i.children))
        .sum()
}

fn table_items(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    platform: bool,
    autoform: bool,
    rights: &super::rights::FormRights,
) -> Vec<(String, super::autoitems::TableItems)> {
    use super::autoitems::{TableData, TableShape};
    let v85 = super::session::window_interface(cfg) == "Версия8_5";
    let form_hide_command_bar = form_prop(text, "ShowCommandBar").as_deref() == Some("false")
        || form_prop(text, "CommandBarLocation").as_deref() == Some("None");
    let xml = table_xml_props(text);
    let data_of = |path: &str| -> Option<TableData> {
        let (attr, rest) = match path.split_once('.') {
            Some((a, r)) => (a, Some(r)),
            None => (path, None),
        };
        let a = desc.attributes.iter().find(|a| a.name == attr)?;
        match rest {
            None => a.ty.types.iter().find_map(|t| match t.as_str() {
                "v8:ValueTable" => Some(TableData::ValueTable),
                "v8:ValueTree" => Some(TableData::ValueTree),
                "v8:ValueListType" => Some(TableData::ValueList),
                "cfg:DynamicList" => {
                    let Some(main_table) = super::dlist::list_attr(text, &a.name).main_table else {
                        return v85.then_some(TableData::DynamicList {
                            object: None,
                            main: a.main,
                        });
                    };
                    let (kind, name) = main_table.split_once('.')?;
                    let name = name.split('.').next().unwrap_or(name);
                    let kind = match kind {
                        "Catalog" | "Справочник" => MdKind::Catalog,
                        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => {
                            MdKind::ChartOfCharacteristicTypes
                        }
                        "Document" | "Документ" => MdKind::Document,
                        "DocumentJournal" | "ЖурналДокументов" => MdKind::DocumentJournal,
                        "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
                        "AccumulationRegister" | "РегистрНакопления" => MdKind::AccumulationRegister,
                        "FilterCriterion" | "КритерийОтбора" => MdKind::FilterCriterion,
                        "ChartOfAccounts" | "ПланСчетов" => MdKind::ChartOfAccounts,
                        "ChartOfCalculationTypes" | "ПланВидовРасчета" if v85 => {
                            MdKind::ChartOfCalculationTypes
                        }
                        "AccountingRegister" | "РегистрБухгалтерии" => {
                            MdKind::AccountingRegister
                        }
                        "CalculationRegister" | "РегистрРасчета" if v85 => {
                            MdKind::CalculationRegister
                        }
                        "BusinessProcess" | "БизнесПроцесс" if v85 => MdKind::BusinessProcess,
                        "Task" | "Задача" => MdKind::Task,
                        "ExchangePlan" | "ПланОбмена" if v85 => MdKind::ExchangePlan,
                        _ => return None,
                    };
                    let object = cfg
                        .objects
                        .iter()
                        .position(|o| o.kind == kind && o.name == name)?;
                    let o = &cfg.objects[object];
                    if !v85
                        && kind == MdKind::InformationRegister
                        && matches!(o.prop("WriteMode"), Some(md_model::Value::Text(t)) if t == "RecorderSubordinate")
                    {
                        return None;
                    }
                    Some(TableData::DynamicList {
                        object: Some(object),
                        main: a.main,
                    })
                }
                _ => None,
            }),
            Some(section) if a.main => {
                let object = a.ty.types.iter().find_map(|t| {
                    let rest = t.strip_prefix("cfg:")?;
                    let (kind, name) = rest.split_once('.')?;
                    let kind = match kind {
                        "CatalogObject" => MdKind::Catalog,
                        "DocumentObject" => MdKind::Document,
                        "ChartOfAccountsObject" => MdKind::ChartOfAccounts,
                        "DataProcessorObject" => MdKind::DataProcessor,
                        _ => return None,
                    };
                    cfg.objects
                        .iter()
                        .find(|o| (o.kind, o.name.as_str()) == (kind, name))
                })?;
                if let Some(register) = section.strip_prefix("RegisterRecords.") {
                    let shown = object.kind == MdKind::Document
                        && matches!(object.prop("RegisterRecords"), Some(md_model::Value::RefList(l))
                            if l.iter().any(|r| r.name.split_once('.').is_some_and(|(_, n)| n == register)));
                    return shown.then_some(TableData::RecordSet);
                }
                if object.kind == MdKind::ChartOfAccounts
                    && matches!(section, "ExtDimensionTypes" | "ВидыСубконто")
                {
                    return Some(TableData::Section);
                }
                let child = object.children.iter().find(|c| c.name == section)?;
                match child.tag {
                    md_model::ChildTag::TabularSection => Some(TableData::Section),
                    md_model::ChildTag::Attribute => match child.prop("Type") {
                        Some(md_model::Value::Type(ty)) => ty
                            .types
                            .iter()
                            .any(|r| r.name.local == "ValueListType")
                            .then_some(TableData::ValueList),
                        _ => None,
                    },
                    _ => None,
                }
            }
            Some(_) => None,
        }
    };
    #[allow(
        clippy::too_many_arguments,
        reason = "the tables of the form and what their items depend on, a level after another"
    )]
    fn walk(
        cfg: &Configuration,
        items: &[Item],
        data_of: &dyn Fn(&str) -> Option<TableData>,
        xml: &[TableXml],
        search_first: &[String],
        folder_tables: &[String],
        taken_names: &std::collections::HashSet<String>,
        platform: bool,
        autoform: bool,
        form_hide_command_bar: bool,
        rights: &super::rights::FormRights,
        added: &[super::autoitems::AddedCommand],
        out: &mut Vec<(String, super::autoitems::TableItems)>,
    ) {
        let v85 = super::session::window_interface(cfg) == "Версия8_5";
        let resolve_cmd_id = |cmd: &str| -> Option<brace::Guid> {
            if let Some(name) = cmd.strip_prefix("CommonCommand.") {
                return cfg
                    .objects
                    .iter()
                    .find(|o| o.kind == MdKind::CommonCommand && o.name == name)
                    .map(|o| o.id);
            }
            if let [kind, object, "Command", command] =
                cmd.split('.').collect::<Vec<_>>().as_slice()
                && *kind != "Form"
                && let Some(o) = cfg_object(cfg, kind, object)
            {
                return o
                    .children
                    .iter()
                    .find(|ch| ch.tag == md_model::ChildTag::Command && ch.name == *command)
                    .map(|ch| ch.id);
            }
            None
        };
        for it in items {
            if matches!(it.kind, ItemKind::Table)
                && let Some(path) = it.props.data_path.as_deref()
                && let Some(data) = data_of(path)
            {
                let fills = |kind: fn(&ItemKind) -> bool| {
                    it.parts
                        .iter()
                        .find(|p| kind(&p.kind))
                        .is_some_and(|p| p.props.autofill != Some(false))
                };
                let check = format!("{path}.Check");
                let tx = xml.iter().find(|t| t.name == it.name);
                let single_row = tx.is_some_and(|t| t.single_row);
                let excluded = tx.map(|t| t.excluded.clone()).unwrap_or_default();
                let menu_own = tx.map(|t| t.menu_own.clone()).unwrap_or_default();
                let bar_own = tx.map(|t| t.bar_own.clone()).unwrap_or_default();
                let sc_own = tx.map(|t| t.sc_own.clone()).unwrap_or_default();
                let menu_based_on = tx.map(|t| t.menu_based_on.clone()).unwrap_or_default();
                let bar_based_on = tx.map(|t| t.bar_based_on.clone()).unwrap_or_default();
                let menu_cmd_own = tx.map(|t| t.menu_cmd_own.clone()).unwrap_or_default();
                let bar_cmd_own = tx.map(|t| t.bar_cmd_own.clone()).unwrap_or_default();
                let form_group = tx.is_some_and(|t| t.form_group);
                let bar_none = tx.is_some_and(|t| t.bar_none);
                let has_show_bar = tx.is_some_and(|t| t.has_show_bar);
                let bar_autofill = fills(|k| matches!(k, ItemKind::AutoCommandBar));
                let force_bar_fill = v85
                    && !platform
                    && matches!(data, TableData::DynamicList { main: true, .. })
                    && !has_show_bar
                    && bar_none
                    && !bar_autofill
                    && !form_hide_command_bar;
                let base_based_on_denied = || {
                    let mut d = rights.based_on_denied.clone();
                    if let TableData::DynamicList {
                        object: Some(object),
                        ..
                    } = &data
                        && let Some(o) = cfg.objects.get(*object)
                        && o.kind == MdKind::DocumentJournal
                    {
                        d.extend(super::autoitems::based_on_candidates(cfg, o));
                    }
                    d
                };
                let add_based_on_own = |d: &mut std::collections::HashSet<brace::Guid>,
                                        own: &[String]| {
                    for m in own {
                        if let Some((kind, name)) = m.split_once('.')
                            && let Some(o) = cfg_object(cfg, kind, name)
                        {
                            d.insert(o.id);
                        }
                    }
                };
                let mut based_on_denied = base_based_on_denied();
                add_based_on_own(&mut based_on_denied, &menu_based_on);
                let mut bar_based_on_denied = base_based_on_denied();
                add_based_on_own(&mut bar_based_on_denied, &bar_based_on);

                let mut cmd_denied = rights.cmd_denied.clone();
                for c in &menu_cmd_own {
                    if let Some(gid) = resolve_cmd_id(c) {
                        cmd_denied.insert(gid);
                    }
                }
                let mut bar_cmd_denied = rights.cmd_denied.clone();
                for c in &bar_cmd_own {
                    if let Some(gid) = resolve_cmd_id(c) {
                        bar_cmd_denied.insert(gid);
                    }
                }

                let shape = TableShape {
                    data,
                    menu: fills(|k| matches!(k, ItemKind::ContextMenu)),
                    bar: bar_autofill || force_bar_fill,
                    change_row_set: it.props.change_row_set != Some(false),
                    change_row_order: it.props.change_row_order != Some(false),
                    single_row,
                    check: {
                        fn has(items: &[Item], path: &str) -> bool {
                            items.iter().any(|c| {
                                c.props.data_path.as_deref() == Some(path) || has(&c.children, path)
                            })
                        }
                        has(&it.children, &check)
                    },
                    excluded,
                    menu_own,
                    bar_own,
                    sc_own,
                    choice: it.props.choice_mode == Some(true),
                    platform_read_only: platform && it.props.read_only == Some(true),
                    v85,
                    delete_right: list_access(cfg, &data, &rights.list)
                        .map(ListAccess::delete_right),
                    denied: list_access(cfg, &data, &rights.list)
                        .map(|e| e.denied.clone())
                        .unwrap_or_default(),
                    based_on_denied,
                    added: added.to_vec(),
                    cmd_denied,
                    bar_based_on_denied,
                    bar_cmd_denied,
                    taken_names: taken_names.clone(),
                    folders: folder_tables.contains(&it.name),
                    search_first: search_first.contains(&it.name),
                    platform,
                    form_group,
                    autoform,
                    sc_low: super::session::compat_code(cfg) <= 80315,
                    source_own: tx
                        .and_then(|t| t.source_group.as_ref().map(|(_, own)| own.clone())),
                    source_first: tx.is_some_and(|t| t.source_first),
                    menu_groups: tx.map(|t| t.menu_groups.clone()).unwrap_or_default(),
                };
                let mut t = super::autoitems::table_items(cfg, &it.name, it.id, &shape);
                t.force_bar_fill = force_bar_fill;
                if !t.source_bar.is_empty() {
                    t.source_first = shape.source_first;
                    t.source_group =
                        tx.and_then(|x| x.source_group.as_ref().map(|(g, _)| g.clone()));
                }
                out.push((it.name.clone(), t));
            }
            walk(
                cfg,
                &it.children,
                data_of,
                xml,
                search_first,
                folder_tables,
                taken_names,
                platform,
                autoform,
                form_hide_command_bar,
                rights,
                added,
                out,
            );
        }
    }
    let search_first = search_controls_first(&desc.items, &item_props(text));
    let mut out = Vec::new();
    let folder_tables: Vec<String> = folders_choice_text(text).into_iter().collect();
    let mut taken_names = std::collections::HashSet::new();
    fn collect_form_names(items: &[Item], out: &mut std::collections::HashSet<String>) {
        for it in items {
            if !it.name.is_empty() {
                out.insert(bsl_prim::fold_name(&it.name));
            }
            collect_form_names(&it.children, out);
            collect_form_names(&it.parts, out);
        }
    }
    collect_form_names(&desc.items, &mut taken_names);
    if let Some(b) = &desc.auto_command_bar {
        collect_form_names(std::slice::from_ref(b), &mut taken_names);
    }
    walk(
        cfg,
        &desc.items,
        &data_of,
        &xml,
        &search_first,
        &folder_tables,
        &taken_names,
        platform,
        autoform,
        form_hide_command_bar,
        rights,
        &added_commands(text),
        &mut out,
    );
    let mut first: Vec<(String, String, i32)> = Vec::new();
    fn lists(items: &[Item], out: &mut Vec<(String, String, i32)>) {
        for it in items {
            if matches!(it.kind, ItemKind::Table)
                && let Some(p) = &it.props.data_path
            {
                out.push((p.clone(), it.name.clone(), it.id));
            }
            lists(&it.children, out);
        }
    }
    lists(&desc.items, &mut first);
    for (name, t) in &mut out {
        let Some(path) = first.iter().find(|(_, n, _)| n == name).map(|(p, ..)| p) else {
            continue;
        };
        let Some((_, head, id)) = first.iter().find(|(p, ..)| p == path) else {
            continue;
        };
        if head == name {
            continue;
        }
        let all = (t.context_menu.iter_mut())
            .chain(&mut t.bar)
            .chain(&mut t.source_bar)
            .chain(&mut t.search_control);
        for a in all {
            super::autoitems::each_item_mut(a, &mut |a| {
                if let Some(d) = &mut a.current_data {
                    *d = (head.clone(), *id);
                }
            });
        }
    }
    out
}

fn search_controls_first(
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
) -> Vec<String> {
    fn walk(
        items: &[Item],
        xml: &std::collections::HashMap<String, Vec<(String, String)>>,
        seen_tables: &mut Vec<String>,
        out: &mut Vec<String>,
    ) {
        for it in items {
            if matches!(it.kind, ItemKind::Table) {
                seen_tables.push(it.name.clone());
                continue;
            }
            if matches!(it.kind, ItemKind::SearchControlAddition)
                && let Some((_, table)) = xml
                    .get(&it.name)
                    .and_then(|p| p.iter().find(|(t, _)| t == "AdditionSource"))
                && !seen_tables.contains(table)
            {
                out.push(table.clone());
            }
            walk(&it.children, xml, seen_tables, out);
        }
    }
    let mut seen = Vec::new();
    let mut out = Vec::new();
    walk(items, xml, &mut seen, &mut out);
    out
}

struct TableXml {
    name: String,
    single_row: bool,
    excluded: Vec<String>,
    menu_own: Vec<String>,
    bar_own: Vec<String>,
    sc_own: Vec<String>,
    menu_based_on: Vec<String>,
    bar_based_on: Vec<String>,
    menu_cmd_own: Vec<String>,
    bar_cmd_own: Vec<String>,
    form_group: bool,
    bar_none: bool,
    has_show_bar: bool,
    source_group: Option<(String, Vec<String>)>,
    source_first: bool,
    menu_groups: Vec<String>,
}

fn matches_table_current_data(data_path: &str, table_name: &str) -> bool {
    let parts: Vec<&str> = data_path.split('.').collect();
    match parts.as_slice() {
        ["Items" | "Элементы", tbl, "CurrentData" | "ТекущиеДанные"]
        | [
            "Items" | "Элементы",
            tbl,
            "CurrentData" | "ТекущиеДанные",
            _,
        ] => bsl_prim::fold_name(tbl) == bsl_prim::fold_name(table_name),
        _ => false,
    }
}

fn collect_table_container_explicit(
    container: Option<roxmltree::Node<'_, '_>>,
    table_name: &str,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut std_own = Vec::new();
    let mut based_on = Vec::new();
    let mut cmd_own = Vec::new();
    let Some(root) = container else {
        return (std_own, based_on, cmd_own);
    };
    let own_prefix = format!("Form.Item.{table_name}.StandardCommand.");
    for btn in root.descendants().filter(|n| n.has_tag_name("Button")) {
        let child_text = |tag: &str| {
            btn.children()
                .find(|c| c.is_element() && c.tag_name().name() == tag)
                .and_then(|c| c.text())
        };
        if child_text("CommandUniqueness") == Some("false") {
            continue;
        }
        let Some(cmd) = child_text("CommandName") else {
            continue;
        };
        let data_path = child_text("DataPath").unwrap_or("");
        if let Some(std_cmd) = cmd.strip_prefix(own_prefix.as_str()) {
            if data_path.is_empty() {
                std_own.push(std_cmd.to_string());
            }
        } else if let Some(obj) = cmd.strip_suffix(".StandardCommand.CreateBasedOn") {
            if data_path.is_empty() || matches_table_current_data(data_path, table_name) {
                based_on.push(obj.to_string());
            }
        } else if matches_table_current_data(data_path, table_name) {
            let is_common = cmd.starts_with("CommonCommand.");
            let is_obj_cmd = matches!(
                cmd.split('.').collect::<Vec<_>>().as_slice(),
                [kind, _, "Command", _] if *kind != "Form"
            );
            if is_common || is_obj_cmd {
                cmd_own.push(cmd.to_string());
            }
        }
    }
    (std_own, based_on, cmd_own)
}

fn table_xml_props(text: &str) -> Vec<TableXml> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    doc.descendants()
        .filter(|n| n.has_tag_name("Table"))
        .filter_map(|t| {
            let name = t.attribute("name")?.to_string();
            let child = |tag: &str| {
                t.children()
                    .find(|c| c.is_element() && c.tag_name().name() == tag)
            };
            let single_row = child("SelectionMode").and_then(|c| c.text()) == Some("SingleRow");
            let bar_none = child("CommandBarLocation").and_then(|c| c.text()) == Some("None");
            let has_show_bar = child("ShowCommandBar").is_some();
            let excluded = child("CommandSet")
                .map(|cs| {
                    cs.children()
                        .filter(|c| c.has_tag_name("ExcludedCommand"))
                        .filter_map(|c| c.text().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let (menu_own, menu_based_on, menu_cmd_own) =
                collect_table_container_explicit(child("ContextMenu"), &name);
            let (bar_own, bar_based_on, bar_cmd_own) =
                collect_table_container_explicit(child("AutoCommandBar"), &name);
            let (sc_own, _, _) =
                collect_table_container_explicit(child("SearchControlAddition"), &name);
            let form_group = child("AutoCommandBar")
                .and_then(|b| b.children().find(|c| c.has_tag_name("ChildItems")))
                .is_some_and(|items| {
                    items
                        .children()
                        .filter(|c| c.has_tag_name("ButtonGroup"))
                        .any(|g| {
                            g.children().any(|c| {
                                c.has_tag_name("CommandSource") && c.text() == Some("Form")
                            })
                        })
                });
            let source = format!("Item.{name}");
            let menu_groups: Vec<String> = child("ContextMenu")
                .map(|m| {
                    m.descendants()
                        .filter(|g| {
                            g.children().any(|c| {
                                c.has_tag_name("CommandSource") && c.text() == Some(source.as_str())
                            })
                        })
                        .filter_map(|g| g.attribute("name").map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let source_node = doc
                .descendants()
                .find(|g| {
                    g.children().any(|c| {
                        c.has_tag_name("CommandSource") && c.text() == Some(source.as_str())
                    })
                })
                .filter(|g| !g.ancestors().any(|a| a == t));
            let source_first = source_node.is_some_and(|g| {
                g.has_tag_name("ButtonGroup")
                    && g.range().start < t.range().start
                    && !g.ancestors().any(|a| a.has_tag_name("AutoCommandBar"))
            });
            let source_group = source_node.and_then(|g| {
                let bar = g
                    .ancestors()
                    .filter(|a| a.has_tag_name("AutoCommandBar") || a.has_tag_name("CommandBar"))
                    .last()?;
                Some((
                    g.attribute("name")?.to_string(),
                    collect_table_container_explicit(Some(bar), &name).0,
                ))
            });
            Some(TableXml {
                name,
                single_row,
                excluded,
                menu_own,
                bar_own,
                sc_own,
                menu_based_on,
                bar_based_on,
                menu_cmd_own,
                bar_cmd_own,
                form_group,
                bar_none,
                has_show_bar,
                source_group,
                source_first,
                menu_groups,
            })
        })
        .collect()
}

fn auto_items(
    cfg: &Configuration,
    id: brace::Guid,
    desc: &FormDesc,
    text: &str,
    rights: &super::rights::FormRights,
) -> Result<Option<Vec<super::autoitems::AutoItem>>, DescrError> {
    let owner = cfg
        .objects
        .iter()
        .find(|o| o.forms.iter().any(|f| f.id == id))
        .or_else(|| super::generated::of_pseudo(cfg, id).map(|g| g.object));
    let added = added_commands(text);
    match &desc.auto_command_bar {
        Some(bar) if bar.props.autofill != Some(false) => {
            let own_object = owner.filter(|o| {
                let object_type = match o.kind {
                    MdKind::Catalog => format!("cfg:CatalogObject.{}", o.name),
                    MdKind::ChartOfCharacteristicTypes => {
                        format!("cfg:ChartOfCharacteristicTypesObject.{}", o.name)
                    }
                    MdKind::ChartOfAccounts => format!("cfg:ChartOfAccountsObject.{}", o.name),
                    MdKind::Document => format!("cfg:DocumentObject.{}", o.name),
                    MdKind::InformationRegister => {
                        format!("cfg:InformationRegisterRecordManager.{}", o.name)
                    }
                    _ => String::new(),
                };
                !object_type.is_empty()
                    && desc
                        .attributes
                        .iter()
                        .any(|a| a.main && a.ty.types.iter().any(|t| t == &object_type))
            });
            refuse_common(cfg, &added, own_object.is_some())?;
            let own = !bar.children.is_empty();
            let constants = desc
                .attributes
                .iter()
                .any(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:ConstantsSet"));
            if constants {
                if own {
                    return Err(DescrError::Unobserved(
                        "items of its own in the command bar of a form of a set of constants"
                            .to_string(),
                    ));
                }
                return Ok(Some(super::autoitems::constants_form_bar(
                    cfg, false, &added, rights,
                )));
            }
            Ok(match own_object {
                Some(o) => {
                    let main = desc
                        .attributes
                        .iter()
                        .find(|a| a.main)
                        .map(|a| a.name.as_str());
                    let folder = super::generated::of_pseudo(cfg, id)
                        .is_some_and(|g| g.kind == super::generated::GenKind::Folder);
                    super::autoitems::object_form_bar(cfg, o, own, &added, main, folder, rights)
                        .map(|items| {
                            let mut explicit = explicit_standard_commands(
                                &bar.children,
                                &item_props(text),
                                &command_kind(desc),
                                &std::collections::HashMap::new(),
                                &std::collections::HashMap::new(),
                            );
                            explicit.extend(explicit_object_commands(
                                cfg,
                                &bar.children,
                                &item_props(text),
                                main.unwrap_or_default(),
                            ));
                            super::autoitems::object_bar_without_explicit(items, &explicit)
                        })
                }
                None if is_report_form(desc) => {
                    Some(report_bar(cfg, desc, bar, text, &added, rights)?)
                }
                None if is_settings_form(desc) => {
                    Some(super::autoitems::settings_form_bar(cfg, &added, rights))
                }
                None => match list_bar(
                    cfg,
                    desc,
                    own,
                    &added,
                    folders_choice_text(text).is_some(),
                    &explicit_standard(&bar.children, &item_props(text)),
                    false,
                    rights,
                )
                .map_err(|why| {
                    DescrError::Unobserved(format!(
                        "the command bar of a list form in the interface 8.5: {why}"
                    ))
                })?
                .map(|mut a| {
                    super::autoitems::with_save_values(
                        &mut a,
                        form_prop(text, "SaveDataInSettings").as_deref() == Some("UseList"),
                    );
                    let explicit = explicit_global_commands(
                        cfg,
                        bar,
                        &item_props(text),
                        form_model::stdcmd::main_table(desc).map_or("", |t| t.name.as_str()),
                    );
                    super::autoitems::without_explicit_globals(&mut a, &explicit);
                    a
                })
                .or_else(|| processor_bar(cfg, desc, bar, text, &added, rights, false))
                {
                    Some(a) => Some(a),
                    None if !desc.attributes.iter().any(|a| a.main) => {
                        Some(no_main_bar(cfg, bar, text, &added, rights)?)
                    }
                    None => None,
                },
            })
        }
        _ => {
            refuse_common(cfg, &added, false)?;
            Ok(None)
        }
    }
}

fn form_group_items(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    rights: &super::rights::FormRights,
) -> Result<Option<(String, Vec<super::autoitems::AutoItem>)>, DescrError> {
    let Some(bar) = desc
        .auto_command_bar
        .as_ref()
        .filter(|b| b.props.autofill == Some(false))
    else {
        return Ok(None);
    };
    let xml = item_props(text);
    let prop = |name: &str, tag: &str| {
        xml.get(name)
            .and_then(|p| p.iter().find(|(t, _)| t == tag))
            .map(|(_, v)| v.clone())
    };
    fn walk<'i>(items: &'i [Item], depth: usize, out: &mut Vec<(&'i Item, usize)>) {
        for it in items {
            out.push((it, depth));
            walk(&it.children, depth + 1, out);
        }
    }
    let mut all = Vec::new();
    walk(&bar.children, 0, &mut all);
    let groups: Vec<&(&Item, usize)> = all
        .iter()
        .filter(|(it, _)| prop(&it.name, "CommandSource").as_deref() == Some("Form"))
        .collect();
    let Some((group, depth)) = groups.first().map(|g| **g) else {
        return Ok(None);
    };
    let refuse = |why: &str| {
        Err(DescrError::Unobserved(format!(
            "the group {} of the command bar whose command source is the form ({why})",
            group.name
        )))
    };
    let list = desc
        .attributes
        .iter()
        .any(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    let global = all.iter().any(|(it, _)| {
        prop(&it.name, "CommandSource").as_deref() == Some("FormCommandPanelGlobalCommands")
    });
    if all.iter().any(|(it, _)| {
        !matches!(it.kind, ItemKind::ButtonGroup)
            && matches!(
                prop(&it.name, "CommandSource").as_deref(),
                Some("Form" | "FormCommandPanelGlobalCommands")
            )
    }) {
        return refuse("not a button group right in the bar");
    }
    fn in_table_bar(items: &[Item], sourced: &dyn Fn(&str) -> bool) -> bool {
        fn any(items: &[Item], sourced: &dyn Fn(&str) -> bool) -> bool {
            items
                .iter()
                .any(|i| sourced(&i.name) || any(&i.children, sourced))
        }
        items.iter().any(|i| {
            i.parts
                .iter()
                .any(|p| matches!(p.kind, ItemKind::AutoCommandBar) && any(&p.children, sourced))
                || in_table_bar(&i.children, sourced)
        })
    }
    let sourced = |name: &str| {
        matches!(
            prop(name, "CommandSource").as_deref(),
            Some("Form" | "FormCommandPanelGlobalCommands")
        )
    };
    if groups.len() > 1
        || depth > 0
        || !group.children.is_empty()
        || global
        || !list
        || in_table_bar(&desc.items, &sourced)
    {
        return Ok(None);
    }
    let explicit = explicit_standard(&bar.children, &xml);
    let added = added_commands(text);
    let Ok(Some(items)) = list_bar(
        cfg,
        desc,
        false,
        &added,
        folders_choice_text(text).is_some(),
        &explicit,
        true,
        rights,
    ) else {
        return refuse("a form whose main attribute is not a dynamic list");
    };
    let mut items = items;
    if let Some(e) = main_list_object(cfg, desc).and_then(|o| access_of(&rights.list, o)) {
        super::autoitems::drop_denied(&mut items, &["Форма".to_string()], &e.denied);
    }
    match super::autoitems::form_group(items, &explicit) {
        Ok(items) => Ok(Some((group.name.clone(), items))),
        Err(c) => refuse(&format!("a button of the standard command {c} in the bar")),
    }
}

fn command_kind(desc: &FormDesc) -> String {
    let Some(main) = desc.attributes.iter().find(|a| a.main) else {
        return String::new();
    };
    let kind = main
        .ty
        .types
        .first()
        .map(|t| t.split('.').next().unwrap_or(t).to_string())
        .unwrap_or_default();
    if kind != "cfg:DynamicList" {
        return kind;
    }
    let table = main
        .main_table
        .as_deref()
        .and_then(|t| t.split('.').next())
        .unwrap_or("");
    format!("cfg:DynamicList:{table}")
}

fn list_excluded(text: &str, kind: &str) -> Vec<String> {
    excluded_form_commands(text)
        .iter()
        .filter_map(|n| excluded_command_id(n, kind))
        .map(|id| format!("0:{id}"))
        .collect()
}

fn hide_excluded(items: &mut [super::autoitems::AutoItem], excluded: &[String]) {
    for a in items {
        if a.command.as_ref().is_some_and(|c| excluded.contains(c)) {
            a.hidden = true;
        }
        hide_excluded(&mut a.children, excluded);
    }
}

fn second_names(items: &mut [super::autoitems::AutoItem]) {
    for a in items {
        if !a.name.is_empty() {
            a.name.push('1');
        }
        second_names(&mut a.children);
    }
}

const GLOBAL_GROUPS: &str = "2ef6d6fa-847a-485e-8684-d37a3ab5efb8";

pub(crate) struct TableGroup {
    table: String,
    name: String,
    global: bool,
    items: Vec<super::autoitems::AutoItem>,
}

fn auto_ids(items: &[super::autoitems::AutoItem]) -> i32 {
    items.iter().map(|a| 2 + auto_ids(&a.children)).sum()
}

fn table_groups(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    rights: &super::rights::FormRights,
) -> Result<Vec<TableGroup>, DescrError> {
    let xml = item_props(text);
    let source = |name: &str| {
        xml.get(name)
            .and_then(|p| p.iter().find(|(t, _)| t == "CommandSource"))
            .map(|(_, v)| v.as_str())
    };
    let sourced = |name: &str| {
        matches!(
            source(name),
            Some("Form" | "FormCommandPanelGlobalCommands")
        )
    };
    fn walk<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for it in items {
            if matches!(it.kind, ItemKind::Table) {
                out.push(it);
            }
            walk(&it.children, out);
        }
    }
    let mut tables = Vec::new();
    walk(&desc.items, &mut tables);
    fn nested<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for it in items {
            out.push(it);
            nested(&it.children, out);
        }
    }
    let refuse = |why: String| Err(DescrError::Unobserved(why));
    let mut found: Vec<(&Item, &Item)> = Vec::new();
    let mut simple = true;
    for table in &tables {
        for part in &table.parts {
            let mut all = Vec::new();
            nested(&part.children, &mut all);
            for g in all.into_iter().filter(|g| sourced(&g.name)) {
                if !matches!(part.kind, ItemKind::AutoCommandBar) {
                    if matches!(part.kind, ItemKind::ContextMenu)
                        && source(&g.name) == Some("FormCommandPanelGlobalCommands")
                    {
                        continue;
                    }
                    return refuse(format!(
                        "the group {} of commands of the form in a context menu",
                        g.name
                    ));
                }
                if !matches!(g.kind, ItemKind::ButtonGroup) {
                    return refuse(format!(
                        "the group {} of commands of the form in the bar of a table not a button group",
                        g.name
                    ));
                }
                let global = source(&g.name) == Some("FormCommandPanelGlobalCommands");
                simple &= (g.children.is_empty() || global)
                    && part.children.iter().any(|c| c.name == g.name);
                found.push((*table, g));
            }
        }
    }
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let name = &found[0].1.name;
    let forms = found
        .iter()
        .filter(|(_, g)| source(&g.name) == Some("Form"))
        .count();
    let globals = found.len() - forms;
    let mut in_bar = Vec::new();
    if let Some(b) = desc
        .auto_command_bar
        .as_ref()
        .filter(|b| b.props.autofill == Some(false))
    {
        nested(&b.children, &mut in_bar);
    }
    simple &= forms == 1
        && globals <= 1
        && found.iter().all(|(t, _)| t.name == found[0].0.name)
        && !in_bar.iter().any(|g| sourced(&g.name))
        && desc
            .attributes
            .iter()
            .any(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    if !simple {
        if forms > 1 {
            return refuse(format!(
                "{forms} groups of the form commands and {globals} of its global commands in the bars of the tables ({name})"
            ));
        }
        for (table, _) in &found {
            let mut all = Vec::new();
            for bar in table
                .parts
                .iter()
                .filter(|p| matches!(p.kind, ItemKind::AutoCommandBar))
            {
                nested(&bar.children, &mut all);
            }
            if let Some(it) = all.iter().find(|i| {
                source(&i.name).is_some_and(|s| s.starts_with("Item."))
                    || matches!(
                        i.kind,
                        ItemKind::SearchStringAddition
                            | ItemKind::ViewStatusAddition
                            | ItemKind::SearchControlAddition
                    )
            }) {
                return refuse(format!(
                    "a group of commands of the form in the bar of a table beside {} ({name})",
                    it.name
                ));
            }
        }
        return Ok(Vec::new());
    }
    let added = added_commands(text);
    let Ok(Some(mut items)) = list_bar(
        cfg,
        desc,
        false,
        &added,
        folders_choice_text(text).is_some(),
        &[],
        true,
        rights,
    ) else {
        return refuse(format!(
            "a group of the form commands of a form whose main attribute is not a dynamic list ({name})"
        ));
    };
    super::autoitems::with_save_values(
        &mut items,
        form_prop(text, "SaveDataInSettings").as_deref() == Some("UseList"),
    );
    if let Some(e) = main_list_object(cfg, desc).and_then(|o| access_of(&rights.list, o)) {
        super::autoitems::drop_denied(&mut items, &["Форма".to_string()], &e.denied);
    }
    drop_fixed_rows(&mut items, desc);
    hide_excluded(&mut items, &list_excluded(text, &command_kind(desc)));
    let tail = items
        .iter()
        .position(|a| a.name == "ФормаСправка")
        .ok_or_else(|| {
            DescrError::Unobserved(format!(
                "the bar of the list form without `Справка` ({name})"
            ))
        })?;
    let mut out = Vec::new();
    for (table, g) in &found {
        let global = source(&g.name) == Some("FormCommandPanelGlobalCommands");
        let explicit = table
            .parts
            .iter()
            .find(|p| matches!(p.kind, ItemKind::AutoCommandBar))
            .map(|bar| explicit_standard(&bar.children, &xml))
            .unwrap_or_default();
        let mine: Vec<super::autoitems::AutoItem> = if global {
            items[tail + 1..].to_vec()
        } else if globals == 1 {
            items[..=tail].to_vec()
        } else {
            items.clone()
        };
        let mine = if global {
            mine
        } else {
            super::autoitems::form_group(mine, &explicit).map_err(|c| {
                DescrError::Unobserved(format!(
                    "a button of the standard command {c} in the bar of the table ({name})"
                ))
            })?
        };
        out.push(TableGroup {
            table: table.name.clone(),
            name: g.name.clone(),
            global,
            items: mine,
        });
    }
    Ok(out)
}

fn explicit_standard(
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
) -> Vec<String> {
    let mut out = Vec::new();
    for it in items {
        let unique = xml
            .get(&it.name)
            .and_then(|p| p.iter().find(|(t, _)| t == "CommandUniqueness"))
            .is_none_or(|(_, v)| v != "false");
        if unique
            && let Some(c) = xml
                .get(&it.name)
                .and_then(|p| p.iter().find(|(t, _)| t == "CommandName"))
                .and_then(|(_, c)| c.strip_prefix("Form.StandardCommand."))
        {
            out.push(c.to_string());
        }
        out.extend(explicit_standard(&it.children, xml));
    }
    out
}

fn no_main_bar(
    cfg: &Configuration,
    bar: &Item,
    text: &str,
    added: &[super::autoitems::AddedCommand],
    rights: &super::rights::FormRights,
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let explicit = explicit_standard(&bar.children, &item_props(text));
    let items = super::autoitems::processor_form_bar(
        cfg,
        !bar.children.is_empty(),
        added,
        rights,
        saves_values_in_list(text),
    );
    super::autoitems::without_explicit(items, &explicit).map_err(|c| {
        DescrError::Unobserved(format!(
            "a button of the standard command {c} in the command bar of a form without a main attribute"
        ))
    })
}

fn explicit_object_commands(
    cfg: &Configuration,
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
    main: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    for it in items {
        if it.kind == ItemKind::CommandBar {
            continue;
        }
        let prop = |tag: &str| {
            xml.get(&it.name)
                .and_then(|p| p.iter().find(|(t, _)| t == tag))
                .map(|(_, v)| v.as_str())
        };
        let on_object = it
            .props
            .data_path
            .as_deref()
            .or_else(|| prop("DataPath"))
            .and_then(|p| p.split_once('.'))
            .is_some_and(|(a, f)| a == main && matches!(f, "Ref" | "Ссылка"));
        if it.kind == ItemKind::Button
            && on_object
            && prop("CommandUniqueness") != Some("false")
            && let Some(c) = it
                .props
                .command_name
                .as_deref()
                .or_else(|| prop("CommandName"))
        {
            let based = match c.split('.').collect::<Vec<_>>().as_slice() {
                [kind, object, "StandardCommand", "CreateBasedOn"] => cfg_object(cfg, kind, object)
                    .map(|o| format!("{}:{}", super::autoitems::based_on_cmd_index(o.kind), o.id)),
                _ => None,
            };
            out.extend(based.or_else(|| global_command_id(cfg, c).map(|id| format!("0:{id}"))));
        }
        out.extend(explicit_object_commands(cfg, &it.children, xml, main));
    }
    out
}

fn explicit_standard_commands(
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
    main_kind: &str,
    item_ids: &std::collections::HashMap<String, i32>,
    spreadsheets: &std::collections::HashMap<String, i32>,
) -> Vec<String> {
    let mut out = Vec::new();
    for it in items {
        if matches!(it.kind, ItemKind::CommandBar) {
            continue;
        }
        if matches!(it.kind, ItemKind::Button) {
            let unique = xml
                .get(&it.name)
                .and_then(|p| p.iter().find(|(t, _)| t == "CommandUniqueness"))
                .is_none_or(|(_, v)| v != "false");
            if unique
                && let Some(c) = it.props.command_name.as_deref().or_else(|| {
                    xml.get(&it.name)
                        .and_then(|p| p.iter().find(|(t, _)| t == "CommandName"))
                        .map(|(_, v)| v.as_str())
                })
            {
                if let Some(name) = c.strip_prefix("Form.StandardCommand.") {
                    if let Some(uuid) = excluded_command_id(name, main_kind).or_else(|| {
                        (name == "WriteAndClose" && main_kind == "cfg:ConstantsSet")
                            .then_some("32df4349-2607-4c2b-a4b9-bca4a1a28bd7")
                    }) {
                        out.push(format!("0:{uuid}"));
                    }
                } else if let Some(rest) = c.strip_prefix("Form.Item.")
                    && let Some((item_name, cmd_name)) = rest.split_once(".StandardCommand.")
                    && let Some(&field_id) = item_ids.get(item_name)
                {
                    let uuid = if spreadsheets.contains_key(item_name) {
                        SPREADSHEET_COMMANDS
                            .iter()
                            .find(|(n, _)| *n == cmd_name)
                            .map(|(_, u)| *u)
                    } else {
                        None
                    }
                    .or_else(|| {
                        ITEM_COMMANDS
                            .iter()
                            .find(|(n, _)| *n == cmd_name)
                            .map(|(_, u)| *u)
                    });
                    if let Some(uuid) = uuid {
                        out.push(format!("{field_id}:{uuid}"));
                    }
                }
            }
        }
        out.extend(explicit_standard_commands(
            &it.children,
            xml,
            main_kind,
            item_ids,
            spreadsheets,
        ));
    }
    out
}

fn menu_items(items: &[Item], in_menu: bool, out: &mut std::collections::HashSet<String>) {
    for it in items {
        if in_menu {
            out.insert(it.name.clone());
        }
        let menu = in_menu || matches!(it.kind, ItemKind::ContextMenu);
        menu_items(&it.children, menu, out);
        menu_items(&it.parts, menu, out);
    }
}

fn has_explicit_global_group(
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
) -> bool {
    for it in items {
        if matches!(it.kind, ItemKind::CommandBar) {
            continue;
        }
        if xml.get(&it.name).is_some_and(|p| {
            p.iter()
                .any(|(t, v)| t == "CommandSource" && v == "FormCommandPanelGlobalCommands")
        }) {
            return true;
        }
        if has_explicit_global_group(&it.children, xml) {
            return true;
        }
    }
    false
}

#[allow(clippy::type_complexity)]
fn source_bar_items(
    cfg: &Configuration,
    id: brace::Guid,
    desc: &FormDesc,
    text: &str,
    rights: &super::rights::FormRights,
) -> Result<
    (
        Vec<(String, bool, Vec<super::autoitems::AutoItem>)>,
        bool,
        std::collections::HashSet<String>,
    ),
    DescrError,
> {
    let xml = item_props(text);
    fn walk_post<'i>(items: &'i [Item], in_part: bool, out: &mut Vec<(&'i Item, bool)>) {
        for it in items {
            walk_post(&it.children, in_part, out);
            walk_post(&it.parts, true, out);
            out.push((it, in_part));
        }
    }
    let mut all = Vec::new();
    walk_post(&desc.items, false, &mut all);
    let auto_bar = desc
        .auto_command_bar
        .as_ref()
        .filter(|b| b.props.autofill == Some(false));
    if let Some(b) = auto_bar
        && form_group_items(cfg, desc, text, rights)?.is_none()
    {
        walk_post(&b.children, false, &mut all);
    }
    let mut holders = desc.items.clone();
    holders.extend(auto_bar.cloned());
    let taken_groups = table_groups(cfg, desc, text, rights)?;
    let mut in_menus = std::collections::HashSet::new();
    menu_items(&desc.items, false, &mut in_menus);
    let bars: Vec<(&Item, bool)> = all
        .into_iter()
        .filter(|(it, in_part)| {
            matches!(it.kind, ItemKind::CommandBar)
                || (matches!(it.kind, ItemKind::ButtonGroup)
                    && (!in_part
                        || (!in_menus.contains(&it.name)
                            && !taken_groups.iter().any(|g| g.name == it.name))))
        })
        .map(|(it, _)| it)
        .filter_map(|it| {
            let src = xml
                .get(&it.name)
                .and_then(|p| p.iter().find(|(t, _)| t == "CommandSource"))
                .map(|(_, v)| v.as_str())?;
            match src {
                "Form" => Some((it, false)),
                "FormCommandPanelGlobalCommands" => Some((it, true)),
                _ => None,
            }
        })
        .collect();
    if bars.is_empty() {
        return Ok((Vec::new(), false, std::collections::HashSet::new()));
    }
    let mut taken = std::collections::HashSet::new();
    fn collect_names(items: &[Item], out: &mut std::collections::HashSet<String>) {
        for it in items {
            if !it.name.is_empty() {
                out.insert(bsl_prim::fold_name(&it.name));
            }
            collect_names(&it.children, out);
            collect_names(&it.parts, out);
        }
    }
    collect_names(&desc.items, &mut taken);
    if let Some(b) = &desc.auto_command_bar {
        collect_names(std::slice::from_ref(b), &mut taken);
    }
    let mut item_ids = std::collections::HashMap::new();
    fn collect_ids(items: &[Item], out: &mut std::collections::HashMap<String, i32>) {
        for it in items {
            out.insert(it.name.clone(), it.id);
            collect_ids(&it.children, out);
            collect_ids(&it.parts, out);
        }
    }
    collect_ids(&desc.items, &mut item_ids);
    let spreadsheets = fields_of_kind(&desc.items, "SpreadSheetDocumentField");
    let main_kind_full = command_kind(desc);
    let added = added_commands(text);
    let owner = cfg
        .objects
        .iter()
        .find(|o| o.forms.iter().any(|f| f.id == id))
        .or_else(|| super::generated::of_pseudo(cfg, id).map(|g| g.object));
    let own_object = owner
        .filter(|o| {
            let object_type = match o.kind {
                MdKind::Catalog => format!("cfg:CatalogObject.{}", o.name),
                MdKind::ChartOfCharacteristicTypes => {
                    format!("cfg:ChartOfCharacteristicTypesObject.{}", o.name)
                }
                MdKind::ChartOfAccounts => format!("cfg:ChartOfAccountsObject.{}", o.name),
                MdKind::Document => format!("cfg:DocumentObject.{}", o.name),
                MdKind::InformationRegister => {
                    format!("cfg:InformationRegisterRecordManager.{}", o.name)
                }
                _ => String::new(),
            };
            !object_type.is_empty()
                && desc
                    .attributes
                    .iter()
                    .any(|a| a.main && a.ty.types.iter().any(|t| t == &object_type))
        })
        .or_else(|| {
            let ty = desc
                .attributes
                .iter()
                .find(|a| a.main)
                .and_then(|a| a.ty.types.first())?;
            let (prefix, name) = ty.split_once('.')?;
            let kind = match prefix {
                "cfg:CatalogObject" => MdKind::Catalog,
                "cfg:ChartOfCharacteristicTypesObject" => MdKind::ChartOfCharacteristicTypes,
                "cfg:ChartOfAccountsObject" => MdKind::ChartOfAccounts,
                "cfg:DocumentObject" => MdKind::Document,
                "cfg:InformationRegisterRecordManager" => MdKind::InformationRegister,
                _ => return None,
            };
            cfg.find(kind, name)
        });
    let constants = desc
        .attributes
        .iter()
        .any(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:ConstantsSet"));
    let customizable = form_prop(text, "Customizable").as_deref() != Some("false");
    let main = desc
        .attributes
        .iter()
        .find(|a| a.main)
        .map(|a| a.name.as_str());
    let folder = super::generated::of_pseudo(cfg, id)
        .is_some_and(|g| g.kind == super::generated::GenKind::Folder);
    let object_globals = |o: &md_model::MdObject| -> Vec<super::autoitems::AutoItem> {
        let items = super::autoitems::object_form_bar(cfg, o, false, &added, main, folder, rights)
            .unwrap_or_default();
        let tail = items.iter().position(|a| a.name == "ФормаСправка");
        tail.map_or_else(Vec::new, |t| items[t + 1..].to_vec())
    };
    let mut has_auto_default = false;
    let mut out = Vec::with_capacity(bars.len());
    for (bar, global_only) in bars {
        let own = !bar.children.is_empty();
        if global_only {
            let mut items = match list_global_items(cfg, desc, text, &added, rights) {
                Some(mut global) => {
                    let explicit = explicit_global_commands(
                        cfg,
                        container_of(&holders, &bar.name).unwrap_or(bar),
                        &xml,
                        form_model::stdcmd::main_table(desc).map_or("", |t| t.name.as_str()),
                    );
                    super::autoitems::without_explicit_globals(&mut global, &explicit);
                    global
                }
                None => match own_object {
                    Some(o) => {
                        let explicit = main.map_or_else(Vec::new, |m| {
                            let holder = container_of(&holders, &bar.name).unwrap_or(bar);
                            explicit_object_commands(cfg, &holder.children, &xml, m)
                        });
                        super::autoitems::object_bar_without_explicit(object_globals(o), &explicit)
                    }
                    None => super::autoitems::global_form_bar(cfg, own, &added, rights),
                },
            };
            super::autoitems::dedup_names(&mut items, &mut taken);
            out.push((bar.name.clone(), true, items));
            continue;
        }
        let scope = if matches!(bar.kind, ItemKind::ButtonGroup | ItemKind::Popup) {
            container_of(&holders, &bar.name).map_or(&bar.children, |c| &c.children)
        } else {
            &bar.children
        };
        let explicit_cmds =
            explicit_standard_commands(scope, &xml, &main_kind_full, &item_ids, &spreadsheets);
        let skip_global = has_explicit_global_group(scope, &xml);
        let need_default = !has_auto_default;
        let mut items = if constants {
            super::autoitems::without_explicit_commands(
                super::autoitems::constants_form_bar(cfg, own, &added, rights),
                &explicit_cmds,
            )
        } else if let Some(o) = own_object {
            let raw = super::autoitems::object_form_bar(cfg, o, own, &added, main, folder, rights)
                .unwrap_or_default();
            super::autoitems::without_explicit_commands(raw, &explicit_cmds)
        } else if is_report_form(desc) {
            report_bar_with(
                cfg,
                desc,
                bar,
                text,
                &added,
                rights,
                &explicit_cmds,
                need_default,
            )?
        } else if is_settings_form(desc) {
            super::autoitems::without_explicit_commands(
                super::autoitems::settings_form_bar(cfg, &added, rights),
                &explicit_cmds,
            )
        } else if let Some(items) = processor_bar(cfg, desc, bar, text, &added, rights, true) {
            super::autoitems::without_explicit_commands(items, &explicit_cmds)
        } else if let Ok(Some(mut items)) = list_bar(
            cfg,
            desc,
            own,
            &added,
            folders_choice_text(text).is_some(),
            &[],
            false,
            rights,
        ) {
            super::autoitems::with_save_values(
                &mut items,
                form_prop(text, "SaveDataInSettings").as_deref() == Some("UseList"),
            );
            if let Some(e) = main_list_object(cfg, desc).and_then(|o| access_of(&rights.list, o)) {
                super::autoitems::drop_denied(&mut items, &["Форма".to_string()], &e.denied);
            }
            drop_fixed_rows(&mut items, desc);
            super::autoitems::without_explicit_commands(items, &explicit_cmds)
        } else {
            let raw = super::autoitems::processor_form_bar(
                cfg,
                own,
                &added,
                rights,
                saves_values_in_list(text),
            );
            super::autoitems::without_explicit_commands(raw, &explicit_cmds)
        };
        if !customizable {
            items
                .retain(|a| a.command.as_deref() != Some("0:198ea630-fda2-4cda-8a23-f999f4c67ee6"));
        }
        if skip_global {
            let global = match own_object.filter(|_| !constants) {
                Some(o) => Some(object_globals(o)),
                None => list_global_items(cfg, desc, text, &added, rights),
            };
            items = match global {
                Some(global) => {
                    items.retain(|a| !global.iter().any(|g| g.name == a.name));
                    items
                }
                None => super::autoitems::without_global_menus(items),
            };
        }
        if !need_default {
            super::autoitems::clear_default_button(&mut items);
        } else if super::autoitems::has_default_button(&items) {
            has_auto_default = true;
        }
        super::autoitems::dedup_names(&mut items, &mut taken);
        hide_excluded(&mut items, &list_excluded(text, &main_kind_full));
        out.push((bar.name.clone(), false, items));
    }
    Ok((out, has_auto_default, taken))
}

fn menu_global_groups(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    rights: &super::rights::FormRights,
    taken: &mut std::collections::HashSet<String>,
) -> Result<Vec<(String, String, Vec<super::autoitems::AutoItem>)>, DescrError> {
    let xml = item_props(text);
    let global = |name: &str| {
        xml.get(name).is_some_and(|p| {
            p.iter()
                .any(|(t, v)| t == "CommandSource" && v == "FormCommandPanelGlobalCommands")
        })
    };
    fn tables<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for it in items {
            if matches!(it.kind, ItemKind::Table) {
                out.push(it);
            }
            tables(&it.children, out);
        }
    }
    fn nested<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for it in items {
            out.push(it);
            nested(&it.children, out);
        }
    }
    let mut all = Vec::new();
    tables(&desc.items, &mut all);
    let added = added_commands(text);
    let mut out = Vec::new();
    for table in all {
        for menu in table
            .parts
            .iter()
            .filter(|p| matches!(p.kind, ItemKind::ContextMenu))
        {
            let mut groups = Vec::new();
            nested(&menu.children, &mut groups);
            for g in groups.into_iter().filter(|g| global(&g.name)) {
                let Some(items) = list_global_items(cfg, desc, text, &added, rights) else {
                    return Err(DescrError::Unobserved(format!(
                        "the group {} of the global commands in a context menu of a form not of a dynamic list",
                        g.name
                    )));
                };
                let explicit = explicit_global_commands(cfg, menu, &xml, &table.name);
                let mut items = items;
                super::autoitems::without_explicit_globals(&mut items, &explicit);
                super::autoitems::dedup_names(&mut items, taken);
                out.push((table.name.clone(), g.name.clone(), items));
            }
        }
    }
    Ok(out)
}

fn global_command_id(cfg: &Configuration, cmd: &str) -> Option<brace::Guid> {
    if let Some(name) = cmd.strip_prefix("CommonCommand.") {
        return cfg
            .objects
            .iter()
            .find(|o| o.kind == MdKind::CommonCommand && o.name == name)
            .map(|o| o.id);
    }
    let [kind, object, "Command", command] = cmd.split('.').collect::<Vec<_>>()[..] else {
        return None;
    };
    if kind == "Form" {
        return None;
    }
    cfg_object(cfg, kind, object)?
        .children
        .iter()
        .find(|ch| ch.tag == md_model::ChildTag::Command && ch.name == command)
        .map(|ch| ch.id)
}

fn list_global_items(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    added: &[super::autoitems::AddedCommand],
    rights: &super::rights::FormRights,
) -> Option<Vec<super::autoitems::AutoItem>> {
    let items = list_bar(
        cfg,
        desc,
        false,
        added,
        folders_choice_text(text).is_some(),
        &[],
        true,
        rights,
    )
    .ok()??;
    let tail = items.iter().position(|a| a.name == "ФормаСправка")?;
    Some(items[tail + 1..].to_vec())
}

fn container_of<'i>(items: &'i [Item], name: &str) -> Option<&'i Item> {
    fn find<'i>(
        items: &'i [Item],
        name: &str,
        holder: Option<&'i Item>,
    ) -> Option<Option<&'i Item>> {
        for it in items {
            if it.name == name {
                return Some(holder);
            }
            let me = matches!(
                it.kind,
                ItemKind::CommandBar | ItemKind::ContextMenu | ItemKind::AutoCommandBar
            )
            .then_some(it)
            .or(holder);
            if let Some(found) = find(&it.children, name, me).or_else(|| find(&it.parts, name, me))
            {
                return Some(found);
            }
        }
        None
    }
    find(items, name, None).flatten()
}

fn explicit_global_commands(
    cfg: &Configuration,
    container: &Item,
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
    table: &str,
) -> Vec<String> {
    fn walk(
        cfg: &Configuration,
        items: &[Item],
        xml: &std::collections::HashMap<String, Vec<(String, String)>>,
        table: &str,
        out: &mut Vec<String>,
    ) {
        for it in items {
            let prop = |tag: &str| {
                xml.get(&it.name)
                    .and_then(|p| p.iter().find(|(t, _)| t == tag))
                    .map(|(_, v)| v.as_str())
            };
            if matches!(it.kind, ItemKind::Button)
                && prop("CommandUniqueness") != Some("false")
                && let Some(cmd) = it
                    .props
                    .command_name
                    .as_deref()
                    .or_else(|| prop("CommandName"))
                && matches_table_current_data(prop("DataPath").unwrap_or(""), table)
            {
                if let [kind, object, "StandardCommand", "CreateBasedOn"] =
                    cmd.split('.').collect::<Vec<_>>().as_slice()
                    && let Some(o) = cfg_object(cfg, kind, object)
                {
                    out.push(format!(
                        "{}:{}",
                        super::autoitems::based_on_cmd_index(o.kind),
                        o.id
                    ));
                }
                let id = if let Some(name) = cmd.strip_prefix("CommonCommand.") {
                    cfg.objects
                        .iter()
                        .find(|o| o.kind == MdKind::CommonCommand && o.name == name)
                        .map(|o| o.id)
                } else if let [kind, object, "Command", command] =
                    cmd.split('.').collect::<Vec<_>>().as_slice()
                    && *kind != "Form"
                    && let Some(o) = cfg_object(cfg, kind, object)
                {
                    o.children
                        .iter()
                        .find(|ch| ch.tag == md_model::ChildTag::Command && ch.name == *command)
                        .map(|ch| ch.id)
                } else {
                    None
                };
                if let Some(id) = id {
                    out.push(format!("0:{id}"));
                }
            }
            walk(cfg, &it.children, xml, table, out);
        }
    }
    let mut out = Vec::new();
    walk(cfg, &container.children, xml, table, &mut out);
    out
}

fn drop_fixed_rows(items: &mut Vec<super::autoitems::AutoItem>, desc: &FormDesc) {
    let dynamic = desc
        .attributes
        .iter()
        .find(|a| a.main)
        .is_some_and(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    if dynamic
        && form_model::stdcmd::main_table(desc)
            .is_some_and(|t| t.props.change_row_set == Some(false))
    {
        super::autoitems::drop_denied(items, &["Форма".to_string()], super::autoitems::FIXED_ROWS);
    }
}

fn list_rights_kind(word: &str) -> Option<MdKind> {
    match word {
        "DocumentJournal" | "ЖурналДокументов" => Some(MdKind::DocumentJournal),
        _ => list_kind(word).map(|(kind, _)| kind),
    }
}

fn main_list_object<'c>(cfg: &'c Configuration, desc: &FormDesc) -> Option<&'c md_model::MdObject> {
    let main = desc.attributes.iter().find(|a| a.main)?;
    if !main.ty.types.iter().any(|t| t == "cfg:DynamicList") {
        return None;
    }
    let mut parts = main.main_table.as_deref()?.split('.');
    let kind = list_rights_kind(parts.next()?)?;
    let name = parts.next()?;
    cfg.objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
}

fn table_list_denied<'c>(cx: &'c Ctx<'_>, table: &str) -> Option<&'c [&'static str]> {
    let list = cx.prop(table, "DataPath")?;
    let (_, main) = cx.lists.iter().find(|(n, _)| n == list)?;
    let mut parts = main.split('.');
    let kind = list_rights_kind(parts.next()?)?;
    let name = parts.next()?;
    cx.rights
        .list
        .iter()
        .find(|e| e.kind == kind && e.name == name)
        .map(|e| e.denied.as_slice())
}

fn list_access<'r>(
    cfg: &Configuration,
    data: &super::autoitems::TableData,
    rights: &'r ListRights,
) -> Option<&'r ListAccess> {
    match data {
        super::autoitems::TableData::DynamicList {
            object: Some(object),
            ..
        } => cfg.objects.get(*object).and_then(|o| access_of(rights, o)),
        _ => None,
    }
}

fn refuse_common(
    cfg: &Configuration,
    added: &[super::autoitems::AddedCommand],
    object_bar: bool,
) -> Result<(), DescrError> {
    for a in added.iter().filter(|a| !a.auto) {
        let Some(name) = a.command.strip_prefix(super::autoitems::COMMON_COMMAND) else {
            continue;
        };
        let why = if a.group != super::autoitems::IMPORTANT_GROUP {
            format!("the group {}", a.group)
        } else if !object_bar {
            "the bar of a form that is not an object form".to_string()
        } else if super::fo::covering(cfg, &a.command).is_empty() {
            "no functional option".to_string()
        } else if takes_parameter(cfg, name) {
            "a parameter of the command".to_string()
        } else {
            continue;
        };
        return Err(DescrError::Unobserved(format!(
            "the common command {name} added to the command bar of the form ({why})"
        )));
    }
    Ok(())
}

fn takes_parameter(cfg: &Configuration, name: &str) -> bool {
    cfg.objects
        .iter()
        .find(|o| o.kind == MdKind::CommonCommand && o.name == name)
        .is_some_and(|o| match o.prop("CommandParameterType") {
            Some(md_model::Value::Type(t)) => !t.types.is_empty(),
            Some(md_model::Value::Xml(x)) => !x.children.is_empty(),
            _ => false,
        })
}

#[allow(clippy::too_many_arguments)]
fn list_bar(
    cfg: &Configuration,
    desc: &FormDesc,
    own: bool,
    added: &[super::autoitems::AddedCommand],
    folders: bool,
    explicit: &[String],
    full_global: bool,
    rights: &super::rights::FormRights,
) -> Result<Option<Vec<super::autoitems::AutoItem>>, String> {
    let Some(main) = desc.attributes.iter().find(|a| a.main) else {
        return Ok(None);
    };
    if !main.ty.types.iter().any(|t| t == "cfg:DynamicList") {
        return Ok(None);
    }
    let v85 = super::session::window_interface(cfg) == "Версия8_5";
    let choice =
        form_model::stdcmd::main_table(desc).is_some_and(|t| t.props.choice_mode == Some(true));
    let Some(table) = main.main_table.as_deref() else {
        if v85 {
            return super::autoitems::list_form_bar_85(
                cfg,
                None,
                choice,
                own,
                added,
                folders,
                explicit,
                full_global,
                rights,
            )
            .map(Some);
        }
        return Ok(Some(super::autoitems::free_list_form_bar(
            cfg, own, added, rights,
        )));
    };
    list_bar_of(
        cfg,
        desc,
        own,
        added,
        folders,
        explicit,
        table,
        choice,
        v85,
        full_global,
        rights,
    )
}

#[allow(clippy::too_many_arguments)]
fn list_bar_of(
    cfg: &Configuration,
    desc: &FormDesc,
    own: bool,
    added: &[super::autoitems::AddedCommand],
    folders: bool,
    explicit: &[String],
    table: &str,
    choice: bool,
    v85: bool,
    full_global: bool,
    rights: &super::rights::FormRights,
) -> Result<Option<Vec<super::autoitems::AutoItem>>, String> {
    let Some((kind, rest)) = table.split_once('.') else {
        return Ok(None);
    };
    let name = rest.split('.').next().unwrap_or(rest);
    let kind = match kind {
        "Catalog" | "Справочник" => MdKind::Catalog,
        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => {
            MdKind::ChartOfCharacteristicTypes
        }
        "ChartOfAccounts" | "ПланСчетов" => MdKind::ChartOfAccounts,
        "ChartOfCalculationTypes" | "ПланВидовРасчета" => {
            MdKind::ChartOfCalculationTypes
        }
        "Document" | "Документ" => MdKind::Document,
        "DocumentJournal" | "ЖурналДокументов" => MdKind::DocumentJournal,
        "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
        "AccumulationRegister" | "РегистрНакопления" => {
            MdKind::AccumulationRegister
        }
        "AccountingRegister" | "РегистрБухгалтерии" => MdKind::AccountingRegister,
        "CalculationRegister" | "РегистрРасчета" => MdKind::CalculationRegister,
        "FilterCriterion" | "КритерийОтбора" => MdKind::FilterCriterion,
        "BusinessProcess" | "БизнесПроцесс" => MdKind::BusinessProcess,
        "Task" | "Задача" => MdKind::Task,
        "ExchangePlan" | "ПланОбмена" => MdKind::ExchangePlan,
        _ if v85 => return Err(format!("a list of {table}")),
        _ => return Ok(None),
    };
    let Some(o) = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)
    else {
        return Ok(None);
    };
    if v85 {
        return super::autoitems::list_form_bar_85(
            cfg,
            Some(o),
            choice,
            own,
            added,
            folders,
            explicit,
            full_global,
            rights,
        )
        .map(Some);
    }
    let table = form_model::stdcmd::main_table(desc).map(|t| (t.name.as_str(), t.id));
    let journal_rights;
    let rights = if o.kind == MdKind::DocumentJournal {
        let placed = form_based_on(cfg, &desc.items);
        let mut r = rights.clone();
        r.based_on_denied.extend(
            super::autoitems::based_on_candidates(cfg, o)
                .into_iter()
                .filter(|id| !placed.contains(id)),
        );
        journal_rights = r;
        &journal_rights
    } else {
        rights
    };
    let items = super::autoitems::list_form_bar(cfg, o, choice, own, added, table, folders, rights);
    Ok(items.map(|list| {
        if explicit.is_empty() {
            return list;
        }
        let main_kind = command_kind(desc);
        let cmds: Vec<String> = explicit
            .iter()
            .filter_map(|n| standard_form_command(n, &main_kind))
            .map(|u| format!("0:{u}"))
            .collect();
        if cmds.is_empty() {
            list
        } else {
            super::autoitems::without_explicit_commands(list, &cmds)
        }
    }))
}

fn form_based_on(cfg: &Configuration, items: &[Item]) -> Vec<brace::Guid> {
    let mut out = Vec::new();
    for it in items {
        if let Some(c) = it.props.command_name.as_deref()
            && let [kind, name, "StandardCommand", "CreateBasedOn"] =
                c.split('.').collect::<Vec<_>>().as_slice()
            && let Some(o) = cfg_object(cfg, kind, name)
        {
            out.push(o.id);
        }
        out.extend(form_based_on(cfg, &it.children));
        for part in &it.parts {
            out.extend(form_based_on(cfg, std::slice::from_ref(part)));
        }
    }
    out
}

fn report_props(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    form_id: &str,
    form: brace::Guid,
) -> Result<String, DescrError> {
    let full_name = description_report_name(cfg, desc, form_id);
    let (variant, presentation) = ("Основной", "Основной");
    let mut out = String::from("<lf:addProps>");
    let stored = super::descr::stored_form(cfg, form);
    let prop = |out: &mut String, id: u32, val: &str| -> Result<(), DescrError> {
        let kept = match stored
            .as_deref()
            .filter(|_| matches!(id, 8..=19 | 22))
            .and_then(|s| s.bag.iter().find(|(k, _)| *k == id))
        {
            Some((_, v)) => Some(stored_prop_val(id, v)?),
            None => None,
        };
        out.push_str(&format!(
            "<lf:prop><lf:id>{id}</lf:id>{}</lf:prop>",
            kept.as_deref().unwrap_or(val)
        ));
        Ok(())
    };
    let path = |name: &str| -> String {
        match form_prop(text, name).and_then(|n| desc.attributes.iter().find(|a| a.name == n)) {
            Some(a) => {
                let mut v = format!(
                    "<lf:val xsi:type=\"lf:LFEDataPathRuntimeValue\"><lf:dataPath>{}</lf:dataPath><lf:stringDataPath>",
                    a.id
                );
                escape(&a.name, &mut v);
                v.push_str("</lf:stringDataPath></lf:val>");
                v
            }
            None => "<lf:val xsi:type=\"lf:LFEDataPathRuntimeValue\"/>".to_string(),
        }
    };
    let ent = |ty: &str, v: &str| {
        format!(
            "<lf:val xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\" xsi:type=\"d4p1:{ty}\">{v}</lf:val>"
        )
    };
    let string = |v: &str| {
        let mut x = String::from("<lf:val xsi:type=\"xs:string\">");
        escape(v, &mut x);
        x.push_str("</lf:val>");
        x
    };
    prop(&mut out, 5, &path("ReportResult"))?;
    prop(&mut out, 6, &path("DetailsData"))?;
    let form_type = form_prop(text, "ReportFormType").unwrap_or_else(|| "Main".into());
    prop(
        &mut out,
        7,
        &format!("<lf:val xsi:type=\"lf:ReportFormType\">{form_type}</lf:val>"),
    )?;
    for (id, md) in [(8, 14), (9, 13), (10, 16), (11, 15)] {
        prop(
            &mut out,
            id,
            &string(&format!("urn:form:md:{md}:{}", cfg.id)),
        )?;
    }
    prop(&mut out, 12, &string(&full_name))?;
    prop(&mut out, 13, &string(variant))?;
    prop(
        &mut out,
        14,
        "<lf:val xsi:type=\"xs:boolean\">false</lf:val>",
    )?;
    prop(&mut out, 15, "<lf:val xsi:nil=\"true\"/>")?;
    prop(
        &mut out,
        16,
        "<lf:val xsi:type=\"xs:boolean\">false</lf:val>",
    )?;
    let mut list = String::from(
        "<lf:val xsi:type=\"v8:ValueListType\"><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">0</v8:lastId>\
<v8:item><v8:value xsi:type=\"xs:string\">",
    );
    escape(variant, &mut list);
    list.push_str("</v8:value><v8:presentation>");
    escape(presentation, &mut list);
    list.push_str("</v8:presentation><v8:id xsi:type=\"xs:decimal\">0</v8:id></v8:item></lf:val>");
    prop(&mut out, 17, &list)?;
    prop(&mut out, 18, &string(presentation))?;
    prop(&mut out, 19, "<lf:val xsi:type=\"xs:string\"/>")?;
    prop(&mut out, 20, &path("VariantAppearance"))?;
    let auto = |name: &str| form_prop(text, name).unwrap_or_else(|| "Auto".into());
    prop(
        &mut out,
        21,
        &ent("AutoShowStateMode", &auto("AutoShowState")),
    )?;
    prop(
        &mut out,
        22,
        "<lf:val xsi:type=\"xs:string\">00000000-0000-0000-0000-000000000000</lf:val>",
    )?;
    let folder = u8::from(form_prop(text, "CustomSettingsFolder").is_some_and(|f| !f.is_empty()));
    prop(
        &mut out,
        23,
        &format!("<lf:val xsi:type=\"xs:decimal\">{folder}</lf:val>"),
    )?;
    prop(
        &mut out,
        27,
        &ent("ReportResultViewMode", &auto("ReportResultViewMode")),
    )?;
    prop(
        &mut out,
        29,
        &ent(
            "ViewModeApplicationOnSetReportResult",
            &auto("ViewModeApplicationOnSetReportResult"),
        ),
    )?;
    out.push_str("</lf:addProps>");
    Ok(out)
}

fn stored_prop_val(id: u32, v: &mdconf::forms::StoredProp) -> Result<String, DescrError> {
    use mdconf::forms::StoredProp as P;
    let mut x = String::new();
    match v {
        P::Str(t) if t.is_empty() => x.push_str("<lf:val xsi:type=\"xs:string\"/>"),
        P::Str(t) => {
            x.push_str("<lf:val xsi:type=\"xs:string\">");
            escape(t, &mut x);
            x.push_str("</lf:val>");
        }
        P::Bool(b) => x.push_str(&format!("<lf:val xsi:type=\"xs:boolean\">{b}</lf:val>")),
        P::Num(n) => {
            x.push_str("<lf:val xsi:type=\"xs:decimal\">");
            escape(n, &mut x);
            x.push_str("</lf:val>");
        }
        P::Undefined => x.push_str("<lf:val xsi:nil=\"true\"/>"),
        P::StrList(items) => {
            x.push_str(&format!(
                "<lf:val xsi:type=\"v8:ValueListType\"><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
                items.len() as i64 - 1
            ));
            for (k, (value, presentation)) in items.iter().enumerate() {
                x.push_str("<v8:item><v8:value xsi:type=\"xs:string\">");
                escape(value, &mut x);
                x.push_str("</v8:value><v8:presentation>");
                escape(presentation, &mut x);
                x.push_str(&format!(
                    "</v8:presentation><v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
                ));
            }
            x.push_str("</lf:val>");
        }
        P::Other => {
            return Err(DescrError::Unobserved(format!(
                "the stored property {id} of the report form"
            )));
        }
    }
    Ok(x)
}

pub(crate) fn stored_report_prop(
    cfg: &Configuration,
    form_id: &str,
    id: u32,
) -> Option<mdconf::forms::StoredProp> {
    let (form, _, _) = locate(cfg, form_id).ok()?;
    super::descr::stored_form(cfg, form)?
        .bag
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, v)| v.clone())
}

fn is_settings_form(desc: &FormDesc) -> bool {
    desc.attributes
        .iter()
        .filter(|a| a.main)
        .flat_map(|a| a.ty.types.iter())
        .any(|t| t == "dcsset:SettingsComposer")
}

fn settings_props(text: &str) -> String {
    let folder = u8::from(form_prop(text, "CustomSettingsFolder").is_some_and(|f| !f.is_empty()));
    format!(
        "<lf:addProps><lf:prop><lf:id>12</lf:id><lf:val xsi:type=\"xs:string\"/></lf:prop><lf:prop><lf:id>16</lf:id>\
<lf:val xsi:type=\"xs:boolean\">false</lf:val></lf:prop><lf:prop><lf:id>23</lf:id><lf:val xsi:type=\"xs:decimal\">{folder}\
</lf:val></lf:prop><lf:prop><lf:id>28</lf:id><lf:val xsi:type=\"xs:boolean\">false</lf:val></lf:prop></lf:addProps>"
    )
}

pub(crate) fn description_report_name(
    cfg: &Configuration,
    desc: &FormDesc,
    form_id: &str,
) -> String {
    let report_name = desc
        .attributes
        .iter()
        .filter(|a| a.main)
        .flat_map(|a| a.ty.types.iter())
        .find_map(|t| t.strip_prefix("cfg:ReportObject."))
        .map(str::to_string)
        .or_else(|| {
            let (kind, uuid) = form_id.strip_prefix("urn:form:md:")?.split_once(':')?;
            cfg.objects
                .iter()
                .filter(|o| o.kind == MdKind::Report)
                .find(|o| {
                    if kind == "0" {
                        o.forms.iter().any(|f| f.id.to_string() == uuid)
                    } else {
                        o.id.to_string() == uuid
                    }
                })
                .map(|o| o.name.clone())
        });
    report_name
        .map(|n| format!("Отчет.{n}"))
        .unwrap_or_default()
}

fn is_report_form(desc: &FormDesc) -> bool {
    desc.attributes
        .iter()
        .filter(|a| a.main)
        .flat_map(|a| a.ty.types.iter())
        .any(|t| t == "cfg:ReportObject" || t.starts_with("cfg:ReportObject."))
}

fn report_bar(
    cfg: &Configuration,
    desc: &FormDesc,
    bar: &Item,
    text: &str,
    added: &[super::autoitems::AddedCommand],
    rights: &super::rights::FormRights,
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let explicit_cmds = if bar.children.is_empty() {
        Vec::new()
    } else {
        let mut item_ids = std::collections::HashMap::new();
        fn collect_ids(items: &[Item], out: &mut std::collections::HashMap<String, i32>) {
            for it in items {
                out.insert(it.name.clone(), it.id);
                collect_ids(&it.children, out);
                collect_ids(&it.parts, out);
            }
        }
        collect_ids(&desc.items, &mut item_ids);
        explicit_standard_commands(
            &bar.children,
            &item_props(text),
            &command_kind(desc),
            &item_ids,
            &fields_of_kind(&desc.items, "SpreadSheetDocumentField"),
        )
    };
    report_bar_with(cfg, desc, bar, text, added, rights, &explicit_cmds, true)
}

#[allow(clippy::too_many_arguments)]
fn report_bar_with(
    cfg: &Configuration,
    desc: &FormDesc,
    bar: &Item,
    text: &str,
    added: &[super::autoitems::AddedCommand],
    rights: &super::rights::FormRights,
    explicit_cmds: &[String],
    need_default: bool,
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let result = xml_tree::parse(text).ok().and_then(|d| {
        d.root_element()
            .children()
            .find(|c| c.has_tag_name("ReportResult"))
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    });
    fn by_path(items: &[Item], path: &str) -> Option<i32> {
        items.iter().find_map(|i| {
            if i.props.data_path.as_deref() == Some(path) {
                Some(i.id)
            } else {
                by_path(&i.children, path)
            }
        })
    }
    match form_prop(text, "ReportFormType").as_deref() {
        Some("Settings") => {
            return Ok(super::autoitems::without_explicit_commands(
                super::autoitems::report_settings_form_bar(cfg, added, rights),
                explicit_cmds,
            ));
        }
        Some("Variant") => {
            return Ok(super::autoitems::without_explicit_commands(
                super::autoitems::variant_form_bar(cfg, added, rights),
                explicit_cmds,
            ));
        }
        _ => {}
    }
    let id = result.as_deref().and_then(|r| by_path(&desc.items, r));
    let mut items = super::autoitems::report_form_bar_with(
        cfg,
        id,
        !bar.children.is_empty(),
        added,
        rights,
        explicit_cmds,
        need_default,
    );
    hide_excluded(&mut items, &list_excluded(text, "cfg:ReportObject"));
    Ok(items)
}

fn processor_bar(
    cfg: &Configuration,
    desc: &FormDesc,
    bar: &Item,
    text: &str,
    added: &[super::autoitems::AddedCommand],
    rights: &super::rights::FormRights,
    source_bar: bool,
) -> Option<Vec<super::autoitems::AutoItem>> {
    let processor = desc
        .attributes
        .iter()
        .filter(|a| a.main)
        .flat_map(|a| a.ty.types.iter())
        .any(|t| t == "cfg:DataProcessorObject" || t.starts_with("cfg:DataProcessorObject."));
    let no_main = source_bar && !desc.attributes.iter().any(|a| a.main);
    if !(processor || no_main) {
        return None;
    }
    let mut items = super::autoitems::processor_form_bar(
        cfg,
        !bar.children.is_empty(),
        added,
        rights,
        saves_values_in_list(text),
    );
    let explicit = explicit_standard(&bar.children, &item_props(text));
    items.retain(|a| {
        !(a.name == "ФормаСохранитьЗначения" && explicit.iter().any(|c| c == "SaveValues")
            || a.name == "ФормаВосстановитьЗначения"
                && explicit.iter().any(|c| c == "RestoreValues"))
    });
    Some(items)
}

fn saves_values_in_list(text: &str) -> bool {
    form_prop(text, "SaveDataInSettings").as_deref() == Some("UseList")
}

pub(crate) fn added_commands(text: &str) -> Vec<super::autoitems::AddedCommand> {
    interface_entries(text, "CommandBar")
}

fn interface_entries(text: &str, part: &str) -> Vec<super::autoitems::AddedCommand> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Vec::new();
    };
    let child_text = |n: roxmltree::Node, name: &str| {
        n.children()
            .find(|c| c.tag_name().name() == name)
            .and_then(|c| c.text())
            .map(|t| t.trim().to_string())
    };
    let title_of = |command: &str| -> String {
        let name = command.strip_prefix("Form.Command.").unwrap_or(command);
        doc.descendants()
            .filter(|n| n.tag_name().name() == "Command" && n.attribute("name") == Some(name))
            .find_map(|n| n.children().find(|c| c.tag_name().name() == "Title"))
            .and_then(|t| {
                t.descendants()
                    .filter(|i| i.tag_name().name() == "item")
                    .find(|i| child_text(*i, "lang").as_deref() == Some("ru"))
                    .and_then(|i| child_text(i, "content"))
            })
            .unwrap_or_else(|| name.to_string())
    };
    let Some(bar) = doc
        .descendants()
        .find(|n| n.tag_name().name() == "CommandInterface")
        .and_then(|ci| ci.children().find(|c| c.tag_name().name() == part))
    else {
        return Vec::new();
    };
    bar.children()
        .filter(|n| n.tag_name().name() == "Item")
        .filter_map(|n| {
            let auto = match child_text(n, "Type").as_deref() {
                Some("Added") => false,
                Some("Auto") => true,
                _ => return None,
            };
            let command = child_text(n, "Command")?;
            let group = match child_text(n, "CommandGroup") {
                Some(g) => g,
                None if auto => String::new(),
                None => return None,
            };
            let visible_node = n.children().find(|c| c.tag_name().name() == "Visible");
            let by_roles =
                visible_node.is_some_and(|v| v.children().any(|c| c.tag_name().name() == "Value"));
            let common_visible = visible_node
                .filter(|_| !by_roles)
                .and_then(|v| v.children().find(|c| c.tag_name().name() == "Common"))
                .and_then(|c| c.text())
                .map(|t| t.trim() == "true");
            let default_visible = child_text(n, "DefaultVisible").as_deref() != Some("false");
            let visible = if group.is_empty() || !default_visible {
                common_visible
            } else {
                None
            };
            let index = child_text(n, "Index")
                .and_then(|i| i.parse().ok())
                .unwrap_or(0);
            let title = title_of(&command);
            let form_id = command.strip_prefix("Form.Command.").and_then(|name| {
                doc.descendants()
                    .find(|c| c.tag_name().name() == "Command" && c.attribute("name") == Some(name))
                    .and_then(|c| c.attribute("id"))
                    .map(str::to_string)
            });
            Some(super::autoitems::AddedCommand {
                command,
                group,
                index,
                title,
                form_id,
                auto,
                visible,
            })
        })
        .collect()
}

fn elements_body(
    cfg: &Configuration,
    desc: &FormDesc,
    descr: &Descr,
    kind: Option<MdKind>,
    commands: &[(String, i32)],
    added: Added<'_>,
) -> Result<String, DescrError> {
    let Added {
        bar: auto,
        tables,
        user_settings,
        reserved,
        xml,
        generated,
        record_form,
        folder,
        text,
        manual,
        form_group,
        source_bars,
        table_groups,
        platform,
        row_actions,
        form_id,
        form,
        rights,
    } = added;
    let mut out = String::from(PROLOG);
    out.push_str(
        "<response xmlns=\"http://v8.1c.ru/8.2/mngsrv/ws\" xmlns:cfg=\"http://v8.1c.ru/8.1/data/enterprise/current-config\" \
xmlns:lf=\"http://v8.1c.ru/8.2/managed-application/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"",
    );
    let generated_object = generated
        && desc.attributes.iter().any(|a| {
            a.main
                && a.ty.types.iter().any(|t| {
                    t.starts_with("cfg:CatalogObject.")
                        || t.starts_with("cfg:ChartOfCharacteristicTypesObject.")
                        || t.starts_with("cfg:InformationRegisterRecordManager.")
                        || (t == "cfg:DynamicList"
                            && a.main_table
                                .as_deref()
                                .is_some_and(|m| m.starts_with("ChartOfCharacteristicTypes.")))
                })
        });
    if generated_object
        || (generated && form_prop(text, "WindowOpeningMode").as_deref() == Some("LockOwner"))
    {
        out.push_str(" lockMode=\"LockOwner\"");
    }
    if !generated || platform {
        let header = form_header(text);
        if is_settings_form(desc)
            || matches!(
                form_prop(text, "ReportFormType").as_deref(),
                Some("Settings" | "Variant")
            )
        {
            let header = header
                .replace(" commandBarLocation=\"Bottom\"", "")
                .replace(" convRepresentation=\"DontShow\"", "");
            out.push_str(&header);
            if is_settings_form(desc) && super::session::compat_code(cfg) < 80320 {
                out.push_str(" commandBarLocation=\"Bottom\" showCommandBar=\"true\"");
            }
        } else {
            out.push_str(&header);
            if super::session::window_interface(cfg) == "Версия8_5"
                && !header.contains(" showCommandBar=")
            {
                if header.contains(" commandBarLocation=\"None\"") {
                    out.push_str(" showCommandBar=\"false\"");
                } else if header.contains(" commandBarLocation=\"Top\"")
                    || header.contains(" commandBarLocation=\"Bottom\"")
                {
                    out.push_str(" showCommandBar=\"true\"");
                }
            }
        }
    }
    out.push_str(" clearEvents=\"true\">");
    let ext_layers = (!generated && !platform)
        .then(|| super::adopted::layers(cfg, form))
        .flatten();
    if let Some(layers) = ext_layers.as_deref()
        && layers.iter().any(|l| !l.events.is_empty())
    {
        type EventSlot = Vec<(String, &'static str)>;
        let mut by_id: std::collections::BTreeMap<String, (String, Vec<EventSlot>)> =
            std::collections::BTreeMap::new();
        for (event, handler) in &desc.events {
            if let Some(id) = event_id(event, kind) {
                by_id.insert(id.to_string(), (handler.clone(), Vec::new()));
            }
        }
        for layer in layers {
            let mut layer_map: std::collections::BTreeMap<String, Vec<(String, &'static str)>> =
                std::collections::BTreeMap::new();
            for ev in &layer.events {
                let raw_id = ev.event_guid.to_string();
                let ev_id = event_name_by_guid(&raw_id)
                    .and_then(|name| event_id(name, kind))
                    .map(str::to_string)
                    .unwrap_or(raw_id);
                layer_map.entry(ev_id).or_default().push((
                    ev.handler.clone(),
                    super::adopted::call_type_str(ev.call_type),
                ));
            }
            for (ev_id, handlers) in layer_map {
                let entry = by_id
                    .entry(ev_id)
                    .or_insert_with(|| (String::new(), Vec::new()));
                entry.1.push(handlers);
            }
        }
        for (id, (base_handler, slots)) in by_id {
            open(&mut out, "lf:event", &[("id", id.as_str())], false);
            out.push_str("<lf:handlers>");
            leaf(
                &mut out,
                "lf:handler",
                &[
                    ("handlerName", base_handler.as_str()),
                    ("callType", "Before"),
                ],
                "",
            );
            out.push_str("</lf:handlers>");
            for slot in slots {
                out.push_str("<lf:handlers>");
                for (h, ct) in slot {
                    leaf(
                        &mut out,
                        "lf:handler",
                        &[("handlerName", h.as_str()), ("callType", ct)],
                        "",
                    );
                }
                out.push_str("</lf:handlers>");
            }
            end(&mut out, "lf:event");
        }
    } else {
        for (event, handler) in &desc.events {
            let Some(id) = event_id(event, kind) else {
                continue;
            };
            open(&mut out, "lf:event", &[("id", id)], false);
            out.push_str("<lf:handlers>");
            leaf(
                &mut out,
                "lf:handler",
                &[("handlerName", handler), ("callType", "Before")],
                "",
            );
            out.push_str("</lf:handlers>");
            end(&mut out, "lf:event");
        }
    }
    let main = desc.attributes.iter().find(|a| a.main);
    let document_form = main.is_some_and(|a| {
        a.ty.types
            .iter()
            .any(|t| t.starts_with("cfg:DocumentObject."))
    });
    let object_form = main.is_some_and(|a| {
        a.ty.types.iter().any(|t| {
            t.starts_with("cfg:CatalogObject.")
                || t.starts_with("cfg:ChartOfCharacteristicTypesObject.")
                || t.starts_with("cfg:DocumentObject.")
        })
    });
    let list_form = main.is_some_and(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    let document_props = (document_form && !generated)
        .then(|| document_add_props(text))
        .flatten();
    if let Some(p) = document_props {
        out.push_str(&p);
    } else if main.is_some_and(|a| {
        a.ty.types
            .iter()
            .any(|t| t.starts_with("cfg:ChartOfAccountsObject."))
    }) {
        out.push_str(
            "<lf:addProps><lf:prop><lf:id>24</lf:id><lf:val xsi:type=\"xs:boolean\">false</lf:val></lf:prop>\
<lf:prop><lf:id>25</lf:id><lf:val xsi:nil=\"true\"/></lf:prop><lf:prop><lf:id>26</lf:id>\
<lf:val xsi:type=\"xs:boolean\">true</lf:val></lf:prop></lf:addProps>",
        );
    } else if object_form {
        let usage = if folder { "Folders" } else { "Items" };
        out.push_str(&format!("<lf:addProps><lf:prop><lf:id>0</lf:id><lf:val xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\" \
xsi:type=\"d4p1:FoldersAndItemsUse\">{usage}</lf:val></lf:prop><lf:prop><lf:id>24</lf:id><lf:val xsi:type=\"xs:boolean\">false</lf:val>\
</lf:prop><lf:prop><lf:id>25</lf:id><lf:val xsi:nil=\"true\"/></lf:prop><lf:prop><lf:id>26</lf:id>\
<lf:val xsi:type=\"xs:boolean\">true</lf:val></lf:prop></lf:addProps>"));
    } else if list_form {
        out.push_str("<lf:addProps><lf:prop><lf:id>1</lf:id><lf:val xsi:type=\"xs:decimal\">0</lf:val></lf:prop></lf:addProps>");
        if folders_choice_text(text).is_some() {
            out.push_str("<lf:commands><lf:uuid>4f834c38-add1-45e4-a9f3-cefe3efac5c9</lf:uuid></lf:commands>");
        }
    } else if is_report_form(desc) {
        out.push_str(&report_props(cfg, desc, text, form_id, form)?);
    } else if is_settings_form(desc) {
        out.push_str(&settings_props(text));
    }
    if !generated {
        let main_kind = command_kind(desc);
        let known = matches!(
            main_kind.as_str(),
            "cfg:DynamicList:Catalog"
                | "cfg:DynamicList:Document"
                | "cfg:DynamicList:DocumentJournal"
                | "cfg:DynamicList:InformationRegister"
                | "cfg:DynamicList:ChartOfCharacteristicTypes"
                | "cfg:DynamicList:ChartOfAccounts"
        );
        let mut ids: Vec<&str> = Vec::new();
        for n in excluded_form_commands(text) {
            match excluded_command_id(&n, &main_kind) {
                Some(id) => ids.push(id),
                None if !known => {}
                None => {
                    return Err(DescrError::Unobserved(format!(
                        "the standard command {n} the form excludes (its main attribute {main_kind})"
                    )));
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        if !ids.is_empty() {
            out.push_str("<lf:commands>");
            for id in ids {
                leaf(&mut out, "lf:uuid", &[], id);
            }
            out.push_str("</lf:commands>");
        }
        if let Some(t) = desc.title.as_ref().and_then(|l| l.any()) {
            leaf(&mut out, "lf:title", &[], t);
        }
        mobile_bar_content(&mut out, desc, text)?;
    }
    let mut top = max_id(&desc.items)
        .max(
            desc.auto_command_bar
                .as_ref()
                .map_or(0, |b| max_id(std::slice::from_ref(b))),
        )
        .max(reserved);
    if !generated && !platform {
        top += count_fields(&desc.items) as i32;
        top += 8 * count_tables(&desc.items) as i32;
    }
    let mut user_hidden = user_hidden_items(desc);
    for n in &rights.user_shown_items {
        user_hidden.remove(n);
    }
    user_hidden.extend(rights.user_hidden_items.iter().cloned());
    let cx = Ctx {
        form,
        form_pictures: platform.then(|| (form_id.to_string(), super::session::config_token(cfg))),
        user_hidden,
        rights,
        cfg,
        platform,
        descr,
        commands,
        next_id: std::cell::Cell::new(top + 1),
        row_actions,
        tables,
        user_settings,
        xml,
        generated,
        main_kind: desc
            .attributes
            .iter()
            .find(|a| a.main)
            .and_then(|a| a.ty.types.first())
            .map(|t| t.split('.').next().unwrap_or(t).to_string())
            .unwrap_or_default(),
        main_list_attr: desc
            .attributes
            .iter()
            .find(|a| a.main && a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
            .map(|a| a.name.clone()),
        form_hide_command_bar: form_prop(text, "ShowCommandBar").as_deref() == Some("false")
            || form_prop(text, "CommandBarLocation").as_deref() == Some("None"),
        item_ids: {
            fn walk(items: &[Item], out: &mut std::collections::HashMap<String, i32>) {
                for it in items {
                    out.insert(it.name.clone(), it.id);
                    walk(&it.children, out);
                    walk(&it.parts, out);
                }
            }
            let mut ids = std::collections::HashMap::new();
            walk(&desc.items, &mut ids);
            ids
        },
        record_form,
        main_denied: match main_list_object(cfg, desc) {
            Some(o) => access_of(&rights.list, o)
                .map(|e| e.denied.clone())
                .unwrap_or_default(),
            None => rights.object_denied.clone(),
        },
        lists: desc
            .attributes
            .iter()
            .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
            .filter_map(|a| {
                Some((
                    a.name.clone(),
                    super::dlist::list_attr(text, &a.name).main_table?,
                ))
            })
            .collect(),
        form_excluded: excluded_form_commands(text),
        table_excluded: table_xml_props(text)
            .into_iter()
            .filter(|t| !t.excluded.is_empty())
            .map(|t| (t.name, t.excluded))
            .collect(),
        list_fields: desc
            .attributes
            .iter()
            .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
            .filter_map(|a| {
                let attr = super::dlist::list_attr(text, &a.name);
                let t = super::dlist::main_table(cfg, attr.main_table.as_deref()?).ok()?;
                let used = super::dlist::used_fields(
                    &t,
                    &desc.items,
                    &a.name,
                    &attr.use_always,
                    !generated,
                    super::descr::stored_field_map(cfg, form, &a.name)
                        .ok()?
                        .as_deref(),
                )
                .ok()?;
                Some((a.name.clone(), used))
            })
            .collect(),
        own_query: desc
            .attributes
            .iter()
            .filter(|a| super::dlist::list_attr(text, &a.name).manual_query)
            .map(|a| a.name.clone())
            .collect(),
        manual,
        formatted: formatted_fields(&desc.items),
        spreadsheets: fields_of_kind(&desc.items, "SpreadSheetDocumentField"),
        free_additions: free_additions(
            &desc
                .items
                .iter()
                .chain(desc.auto_command_bar.iter())
                .cloned()
                .collect::<Vec<_>>(),
            xml,
        ),
        radio: radio_fields(text),
        links: choice_links(text),
        params: choice_params(text),
        table_of: tables_of_items(text),
        values: choice_lists(text),
        form_group,
        source_bars,
        table_groups,
        source_starts: std::cell::RefCell::new(std::collections::HashMap::new()),
        group_starts: std::cell::RefCell::new(std::collections::HashMap::new()),
        free_search: std::cell::RefCell::new(std::collections::HashMap::new()),
        free_written: std::cell::RefCell::new(std::collections::HashSet::new()),
        free_before: std::cell::RefCell::new(std::collections::HashSet::new()),
        source_groups: std::cell::RefCell::new(std::collections::HashMap::new()),
        value_types: value_list_types(text),
        refused: std::cell::RefCell::new(None),
        depth: std::cell::Cell::new(1),
    };
    let mut items = String::new();
    for it in &desc.items {
        write_item(&mut items, &cx, it);
    }
    let mut bar_text = String::new();
    let write_bar = |bar_text: &mut String| {
        if let Some(bar) = desc.auto_command_bar.as_ref() {
            match auto {
                Some(a) => write_form_bar(bar_text, &cx, bar, a),
                None if cx.platform || bar.props.autofill == Some(false) => {
                    write_form_bar(bar_text, &cx, bar, &[])
                }
                None => write_item(bar_text, &cx, bar),
            }
        }
    };
    let sources_in_bar = desc.auto_command_bar.as_ref().is_some_and(|b| {
        fn any(items: &[Item], names: &[&str]) -> bool {
            items
                .iter()
                .any(|i| names.contains(&i.name.as_str()) || any(&i.children, names))
        }
        let names: Vec<&str> = source_bars.iter().map(|(n, _, _)| n.as_str()).collect();
        any(&b.children, &names)
    });
    let bar_first = form_group.is_some() || sources_in_bar;
    if bar_first {
        write_bar(&mut bar_text);
    }
    write_navigator(
        &mut out,
        &cx,
        navigator_goto(cfg, main, text, folder, rights)?,
        navigator_groups(cfg, main, text, folder, rights),
    );
    if !bar_first {
        write_bar(&mut bar_text);
    }
    out.push_str(&bar_text);
    out.push_str(&items);
    out.push_str("</response>");
    if let Some(why) = cx.refused.borrow_mut().take() {
        return Err(DescrError::Unobserved(why));
    }
    Ok(out)
}

fn mobile_bar_content(out: &mut String, desc: &FormDesc, text: &str) -> Result<(), DescrError> {
    let Ok(doc) = xml_tree::parse(text) else {
        return Ok(());
    };
    let Some(content) = doc
        .root_element()
        .children()
        .find(|n| n.has_tag_name("MobileDeviceCommandBarContent"))
    else {
        return Ok(());
    };
    let names: Vec<&str> = content
        .descendants()
        .filter(|n| n.has_tag_name("Value"))
        .filter_map(|n| n.text())
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    let [name] = names.as_slice() else {
        return Err(DescrError::Unobserved(format!(
            "the content of the command bar on a mobile device of {} items",
            names.len()
        )));
    };
    fn find(items: &[Item], name: &str) -> Option<i32> {
        items.iter().find_map(|it| {
            (it.name == name)
                .then_some(it.id)
                .or_else(|| find(&it.children, name))
                .or_else(|| find(&it.parts, name))
        })
    }
    let id = find(&desc.items, name)
        .or_else(|| {
            desc.auto_command_bar
                .as_ref()
                .and_then(|b| find(std::slice::from_ref(b), name))
        })
        .ok_or_else(|| {
            DescrError::Unobserved(format!(
                "the item {name} of the command bar on a mobile device"
            ))
        })?;
    out.push_str(&format!(
        "<lf:mdcbc><v8:valueType/><v8:lastId xsi:type=\"xs:decimal\">0</v8:lastId><v8:item>\
<v8:value xsi:type=\"xs:decimal\">{id}</v8:value><v8:id xsi:type=\"xs:decimal\">0</v8:id></v8:item></lf:mdcbc>"
    ));
    Ok(())
}

fn choice_off_tables(items: &mut [Item], off: &std::collections::BTreeSet<String>) {
    for it in items {
        if matches!(it.kind, ItemKind::Table) && off.contains(&it.name) {
            it.props.choice_mode = Some(false);
        }
        choice_off_tables(&mut it.children, off);
    }
}

const ADDED_COLUMN_ID: i32 = 1_000_000;
const ADDED_COLUMN_NAME: &str = "КолонкаДобавленнаяКодом";

fn added_column_name(k: usize) -> String {
    format!("{ADDED_COLUMN_NAME}{k}")
}

pub(crate) fn without_added_columns(items: &[Item]) -> Vec<Item> {
    items
        .iter()
        .filter(|it| it.id < ADDED_COLUMN_ID || !it.name.starts_with(ADDED_COLUMN_NAME))
        .map(|it| Item {
            children: without_added_columns(&it.children),
            ..it.clone()
        })
        .collect()
}

pub(crate) fn add_list_column(items: &mut [Item], path: &str, k: usize) -> bool {
    let list = path.split('.').next().unwrap_or(path);
    items.iter_mut().any(|it| {
        if matches!(it.kind, ItemKind::Table)
            && let Some(own) = it.props.data_path.clone()
            && crate::names::same(&own, list)
        {
            let path = format!("{own}{}", &path[list.len()..]);
            it.children.push(Item {
                id: ADDED_COLUMN_ID + i32::try_from(k).unwrap_or(0) * 3,
                name: added_column_name(k),
                kind: ItemKind::LabelField,
                props: form_model::Props {
                    data_path: Some(path),
                    ..Default::default()
                },
                children: Vec::new(),
                parts: Vec::new(),
            });
            return true;
        }
        add_list_column(&mut it.children, path, k)
    })
}

pub(crate) fn list_columns(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form_id: &str,
    paths: &[String],
    values: &[(String, bsl_vm::Value)],
) -> Vec<Option<String>> {
    let manual = manual_columns_with(cfg, ex, form_id, paths, values);
    let rights = super::rights::FormRights {
        added_columns: paths.to_vec(),
        ..Default::default()
    };
    let body = match elements_with(cfg, form_id, &manual, &rights) {
        Ok(b) => b,
        Err(e) => {
            eprintln!(
                "yellowcode: the columns the code added to {} are not described: {e:?}",
                paths.join(", ")
            );
            return vec![None; paths.len()];
        }
    };
    (0..paths.len())
        .map(|k| {
            let at = body.find(&format!(" name=\"{}\"", added_column_name(k)))?;
            let field = &body[at..at + body[at..].find("</lf:field>")?];
            let from = field.find("<lf:prop>")?;
            let to = field.find("</lf:tdp>")? + "</lf:tdp>".len();
            field.get(from..to).map(str::to_string)
        })
        .collect()
}

pub(crate) fn last_id(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form_id: &str,
) -> Option<i32> {
    let role_form = super::query::common_of_role(cfg, form_id);
    let form_id = role_form.as_deref().unwrap_or(form_id);
    let manual = manual_columns(cfg, ex, form_id);
    let body = elements_with(cfg, form_id, &manual, &super::rights::FormRights::default()).ok()?;
    body.split(" id=\"")
        .skip(1)
        .filter_map(|r| r.split('"').next()?.parse::<i32>().ok())
        .max()
}

pub(crate) fn manual_columns(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form_id: &str,
) -> ManualColumns {
    manual_columns_with(cfg, ex, form_id, &[], &[])
}

fn note_columns(added: &[String], list: &str, why: &super::query::QueryError) {
    if added.iter().any(|p| {
        p.split('.')
            .next()
            .is_some_and(|l| crate::names::same(l, list))
    }) {
        eprintln!("yellowcode: the columns of the list {list} are not described: {why:?}");
    }
}

fn manual_columns_with(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form_id: &str,
    added: &[String],
    values: &[(String, bsl_vm::Value)],
) -> ManualColumns {
    let Ok((id, _, _)) = locate(cfg, form_id) else {
        return Vec::new();
    };
    let Some(desc) = form_desc(cfg, id) else {
        return Vec::new();
    };
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let mut items = desc.items.clone();
    for (k, p) in added.iter().enumerate() {
        add_list_column(&mut items, p, k);
    }
    let mut out = Vec::new();
    for a in desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
    {
        let value = values.iter().find(|(n, _)| *n == a.name).map(|(_, v)| v);
        let attr =
            super::dlist::with_runtime_text(ex, &super::dlist::list_attr(&text, &a.name), value);
        if attr.table_own {
            let Some(main) = attr.main_table.as_deref() else {
                continue;
            };
            let Ok(mut t) = super::dlist::main_table(cfg, main) else {
                continue;
            };
            if let Err(e) = super::dlist::with_own_query(ex, &mut t, &attr) {
                note_columns(added, &a.name, &e);
                continue;
            }
            let Ok(stored) = super::descr::stored_field_map(cfg, id, &a.name) else {
                continue;
            };
            let numbers: Vec<(String, u32)> = match stored {
                Some(map) => map,
                None => match super::dlist::used_fields_with_rights(
                    &t,
                    &desc.items,
                    &a.name,
                    &attr.use_always,
                    true,
                    None,
                    &super::rights::FormRights::default(),
                ) {
                    Ok(used) => used.iter().map(|f| (f.ru.clone(), f.id)).collect(),
                    Err(_) => continue,
                },
            };
            let mut columns = Vec::new();
            for (c, ty) in t.own_types.iter().chain(t.computed.iter()) {
                let known = stored_number(&numbers, super::dlist::standard_pair(&t, c), c);
                let shown = |p: &String| {
                    p.split_once('.').is_some_and(|(l, f)| {
                        crate::names::same(l, &a.name) && crate::names::same(f, c)
                    })
                };
                let Some(number) = known.or_else(|| {
                    let asked = added.iter().any(shown);
                    asked.then(|| super::dlist::unmapped_number(&numbers, &t, c))?
                }) else {
                    continue;
                };
                let has = |p: &str| ty.types.iter().any(|r| r.name.to_string() == p);
                let own = md_model::TypeDescription {
                    types: ty.types.clone(),
                    number: ty.number.filter(|_| has("xs:decimal")),
                    string: ty.string.filter(|_| has("xs:string")),
                    date: ty.date.filter(|_| has("xs:dateTime")),
                    binary: None,
                };
                columns.push((c.clone(), md_tdp(cfg, &own), number));
            }
            out.push((a.name.clone(), columns));
            continue;
        }
        if !attr.manual_query {
            continue;
        }
        if super::dlist::keyless::is_keyless(&attr) {
            let (Ok(cols), Ok(Some(map))) = (
                super::dlist::keyless::columns(ex, &attr),
                super::descr::stored_field_map(cfg, id, &a.name),
            ) else {
                continue;
            };
            let mut columns = Vec::new();
            for (c, t) in &cols {
                let Some((_, number)) = map.iter().find(|(n, _)| n == c) else {
                    continue;
                };
                let has = |p: &str| t.types.iter().any(|r| r.name.to_string() == p);
                let own = md_model::TypeDescription {
                    types: t.types.clone(),
                    number: t.number.filter(|_| has("xs:decimal")),
                    string: t.string.filter(|_| has("xs:string")),
                    date: t.date.filter(|_| has("xs:dateTime")),
                    binary: None,
                };
                columns.push((c.clone(), md_tdp(cfg, &own), *number));
            }
            out.push((a.name.clone(), columns));
            continue;
        }
        let mut l = match super::dlist::manual_list(ex, cfg, &items, &text, &a.name, value) {
            Ok(l) => l,
            Err(e) => {
                note_columns(added, &a.name, &e);
                continue;
            }
        };
        let Ok(stored) = super::descr::stored_field_map(cfg, id, &a.name) else {
            continue;
        };
        l.stored = stored;
        let ids = l.ids();
        let mut columns = Vec::new();
        for (i, c) in l.shown.iter().enumerate() {
            let Some((_, t)) = l.columns.iter().find(|(n, _)| n == c) else {
                continue;
            };
            let has = |p: &str| t.types.iter().any(|r| r.name.to_string() == p);
            let own = md_model::TypeDescription {
                types: t.types.clone(),
                number: t.number.filter(|_| has("xs:decimal")),
                string: t.string.filter(|_| has("xs:string")),
                date: t.date.filter(|_| has("xs:dateTime")),
                binary: None,
            };
            let (used, number) = ids
                .get(i)
                .map_or((c.as_str(), 0), |(n, id)| (n.as_str(), *id));
            let tdp = md_tdp(cfg, &own);
            if used != c {
                columns.push((used.to_string(), tdp.clone(), number));
            }
            columns.push((c.clone(), tdp, number));
        }
        if let Some(pf) = &l.picture_field
            && !columns.iter().any(|(c, ..)| crate::names::same(c, pf))
            && let Some((_, number)) =
                (l.used_fields().into_iter()).find(|(n, _)| crate::names::same(n, pf))
        {
            columns.push((pf.clone(), String::new(), number));
        }
        out.push((a.name.clone(), columns));
    }
    out
}
