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
];

const COMMAND_CLASS: &str = "409b9a53-7f7e-4178-86c1-33176c7c7a7a";

fn event_id(name: &str, kind: Option<MdKind>) -> Option<&'static str> {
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

fn steps_fields<'d>(d: &'d Descr, path: &str) -> Option<Vec<&'d Field>> {
    let mut fields = Vec::new();
    let mut structure = "root".to_string();
    for step in path.split('.') {
        let st = d.structure(&structure)?;
        let f = st
            .fields
            .iter()
            .find(|f| f.name.as_deref() == Some(step) || f.name_ru.as_deref() == Some(step))?;
        structure = match &f.ty {
            FieldKind::Object(next) if d.structure(next).is_some() => next.clone(),
            FieldKind::Object(next) => format!("{next}.item"),
            FieldKind::Value(_) => String::new(),
        };
        fields.push(f);
    }
    Some(fields)
}

fn path_ids(d: &Descr, path: &str) -> Option<Vec<String>> {
    let mut ids: Vec<String> = path_fields(d, path)?.iter().map(|f| f.id.clone()).collect();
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
        .map(|(f, step)| f.name.as_deref().unwrap_or(step).to_string())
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

fn path_is_collection(d: &Descr, path: &str) -> bool {
    path_fields(d, path)
        .and_then(|f| f.last().copied())
        .is_some_and(|f| matches!(&f.ty, FieldKind::Object(p) if d.collection(p).is_some()))
}

fn write_tdp(out: &mut String, cfg: &Configuration, t: &super::descr::FieldType) {
    use super::descr::{BOOLEAN, DATE, NUMBER, STRING};
    let mut types = String::new();
    for id in &t.ids {
        let name = match id.as_str() {
            STRING => "xs:string".to_string(),
            NUMBER => "xs:decimal".to_string(),
            BOOLEAN => "xs:boolean".to_string(),
            DATE => "xs:dateTime".to_string(),
            other => match super::call::ref_type_name(cfg, other) {
                Some(n) => {
                    let (word, name) = n.split_once('.').unwrap_or(("", ""));
                    let en = match word {
                        "СправочникСсылка" => "CatalogRef",
                        "ДокументСсылка" => "DocumentRef",
                        "ПеречислениеСсылка" => "EnumRef",
                        _ => return,
                    };
                    format!("cfg:{en}.{name}")
                }
                None => return,
            },
        };
        leaf(&mut types, "v8:Type", &[], &name);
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
            "<v8:StringQualifiers><v8:Length>{}</v8:Length><v8:AllowedLength>Variable</v8:AllowedLength></v8:StringQualifiers>",
            t.length.unwrap_or(0)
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

fn md_tdp(t: &md_model::TypeDescription) -> String {
    let mut out = String::from("<lf:tdp>");
    for r in &t.types {
        leaf(&mut out, "v8:Type", &[], &r.name.to_string());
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
        let (alias, tdp, id) = columns.iter().find(|(a, _, _)| a == field)?;
        return Some((
            vec![list_id, id.to_string()],
            tdp.clone(),
            format!("{list}.{alias}"),
        ));
    }
    let (_, main) = cx.lists.iter().find(|(n, _)| n == list)?;
    let t = super::dlist::main_table(cx.cfg, main).ok()?;
    let f = t
        .fields
        .iter()
        .find(|f| f.en == Some(field) || f.ru == field)?;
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
        Some("Code") => string(len("CodeLength")?),
        Some("Description") => string(len("DescriptionLength")?),
        Some("Date") if matches!(o.kind, MdKind::Document | MdKind::DocumentJournal) => {
            "<lf:tdp><v8:Type>xs:dateTime</v8:Type><v8:DateQualifiers><v8:DateFractions>DateTime</v8:DateFractions></v8:DateQualifiers></lf:tdp>".to_string()
        }
        Some("Number") if o.kind == MdKind::Document => string(len("NumberLength")?),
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
        Some("Posted" | "DeletionMark")
            if matches!(o.kind, MdKind::Document | MdKind::DocumentJournal) =>
        {
            "<lf:tdp><v8:Type>xs:boolean</v8:Type></lf:tdp>".to_string()
        }
        Some("Ref") if o.kind == MdKind::DocumentJournal => {
            let docs = super::dlist::journal_documents(cx.cfg, o);
            let mut out = String::from("<lf:tdp>");
            for d in docs {
                leaf(&mut out, "v8:Type", &[], &format!("cfg:DocumentRef.{}", d.name));
            }
            out.push_str("</lf:tdp>");
            out
        }
        Some(_) => return None,
        None if o.kind == MdKind::DocumentJournal => {
            md_tdp(&super::dlist::journal_column_type(cx.cfg, o, &f.ru)?)
        }
        None => md_tdp(o.attributes().find(|a| a.name == f.ru)?.type_desc()?),
    };
    let name = format!("{list}.{}", f.en.unwrap_or(&f.ru));
    Some((vec![list_id, f.id.to_string()], tdp, name))
}

fn through_ref(cx: &Ctx<'_>, path: &str) -> Option<(Vec<String>, String, String)> {
    if path_fields(cx.descr, path).is_some() {
        return None;
    }
    let (head, last) = path.rsplit_once('.')?;
    let fields = path_fields(cx.descr, head)?;
    let FieldKind::Value(t) = &fields.last()?.ty else {
        return None;
    };
    let [clsid] = t.ids.as_slice() else {
        return None;
    };
    let o = cx.cfg.objects.iter().find(|o| {
        matches!(o.kind, MdKind::Catalog | MdKind::Document)
            && o.generated_types
                .iter()
                .any(|g| g.category == "Ref" && g.type_id.to_string() == *clsid)
    })?;
    let a = o.attributes().find(|a| a.name == last)?;
    let id = format!("0:{}", a.id);
    let mut ids: Vec<String> = fields.iter().map(|f| f.id.clone()).collect();
    ids.push(id.clone());
    let name = format!("{}.{id}", path_names(cx.descr, head)?);
    Some((ids, md_tdp(a.type_desc()?), name))
}

struct Ctx<'a> {
    cfg: &'a Configuration,
    descr: &'a Descr,
    commands: &'a [(String, i32)],
    next_id: std::cell::Cell<i32>,
    tables: &'a [(String, super::autoitems::TableItems)],
    xml: &'a std::collections::HashMap<String, Vec<(String, String)>>,
    generated: bool,
    lists: Vec<(String, String)>,
    own_query: Vec<String>,
    radio: std::collections::HashMap<String, String>,
    links: std::collections::HashMap<String, Vec<ChoiceLink>>,
    user_hidden: std::collections::BTreeSet<String>,
    manual: &'a ManualColumns,
    formatted: std::collections::HashMap<String, i32>,
    free_additions: std::collections::HashMap<String, FreeAddition>,
    form_group: Option<&'a (String, Vec<super::autoitems::AutoItem>)>,
    source_bar: Option<&'a (String, Vec<super::autoitems::AutoItem>)>,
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
    fn walk(items: &[Item], out: &mut std::collections::HashMap<String, i32>) {
        for it in items {
            if it.kind.xml() == "FormattedDocumentField" {
                out.insert(it.name.clone(), it.id);
            }
            walk(&it.children, out);
            walk(&it.parts, out);
        }
    }
    let mut out = std::collections::HashMap::new();
    walk(items, &mut out);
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
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    for n in doc.descendants().filter(|n| n.is_element()) {
        let Some(name) = n.attribute("name") else {
            continue;
        };
        if n.parent_element().is_some_and(|p| {
            p.tag_name().name() == "Attributes" || p.tag_name().name() == "Commands"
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
                } else {
                    c.text()?
                };
                Some((c.tag_name().name().to_string(), text.trim().to_string()))
            })
            .collect();
        let mut props = props;
        for a in n.attributes() {
            if !matches!(a.name(), "name" | "id") {
                props.push((format!("@{}", a.name()), a.value().to_string()));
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
    put("commandBarLocation", p("CommandBarLocation"));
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
    put("choiceMode", p("ChoiceMode").filter(|v| *v == "true"));
    put("rowsSelection", p("SelectionMode"));
    put("rowSelection", p("RowSelectionMode"));
    put("showHeader", p("Header").filter(|v| *v == "false"));
    put("showHorLinesBWA", p("HorizontalLinesBWA"));
    put("showVerLinesBWA", p("VerticalLinesBWA"));
    put("useAltRowColorBWA", p("UseAlternationRowColorBWA"));
    put("autoInsert", p("AutoInsertNewRow").filter(|v| *v == "true"));
    put("initTreeView", p("InitialTreeView"));
    put("startDrag", p("EnableStartDrag").filter(|v| *v == "true"));
    put("drag", p("EnableDrag").filter(|v| *v == "true"));
    put("initListView", p("InitialListView"));
    put("verStretch", p("VerticalStretch").filter(|v| *v == "false"));
    put("useOutput", p("Output"));
    put(
        "searchStringLocation",
        p("SearchStringLocation").filter(|v| *v == "None"),
    );
    put(
        "viewStatusLocation",
        p("ViewStatusLocation").filter(|v| *v == "None"),
    );
    put(
        "searchControlLocation",
        p("SearchControlLocation").filter(|v| *v == "None"),
    );
    put("clearEvents", Some("true"));
    put("currentRowUse", p("CurrentRowUse"));
    put("fileDragMode", p("FileDragMode"));
    put(
        "showCommandBarNeedDereferenced",
        (!cx.generated).then_some("false"),
    );
    match p("CommandBarLocation") {
        Some("None") => put("showCommandBar", Some("false")),
        Some("Bottom") => put("showCommandBar", Some("true")),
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
    put("hAlign", p("HorizontalAlign"));
    put("skipOnInput", p("SkipOnInput").filter(|v| *v == "true"));
    put("titleLocation", p("TitleLocation"));
    put("defItem", p("DefaultItem").filter(|v| *v == "true"));
    put(
        "enabled",
        (it.props.enabled == Some(false)).then_some("false"),
    );
    put("fixedInTable", p("FixedInTable"));
    put(
        "readOnly",
        (it.props.read_only == Some(true)).then_some("true"),
    );
    put("showInHeader", p("ShowInHeader").filter(|v| *v == "false"));
    put("showInFooter", p("ShowInFooter").filter(|v| *v == "false"));
    put("titleRowsCount", p("TitleHeight"));
    put("tooltipRepres", p("ToolTipRepresentation"));
    put(
        "userVisible",
        cx.user_hidden.contains(name).then_some("false"),
    );
    put(
        "visible",
        (it.props.visible == Some(false)).then_some("false"),
    );
    put(
        "warningOnEditRepresentation",
        p("WarningOnEditRepresentation"),
    );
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
}

fn list_table_props(out: &mut String, cx: &Ctx, name: &str) {
    let b = |tag: &str, default: &str| cx.prop(name, tag).unwrap_or(default).to_string();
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
            "<lf:val xmlns:d5p1=\"http://v8.1c.ru/8.1/data/enterprise\" xsi:type=\"d5p1:FoldersAndItemsUse\">{}</lf:val>",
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
            "<lf:val xmlns:d5p1=\"http://v8.1c.ru/8.1/data/enterprise\" xsi:type=\"d5p1:UpdateOnDataChange\">{}</lf:val>",
            b("UpdateOnDataChange", "Auto")
        ),
    );
    prop(out, "15", "<lf:val xsi:nil=\"true\"/>");
    prop(out, "16", "<lf:val xsi:type=\"xs:decimal\">1</lf:val>");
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
        if a.default_button {
            attrs.push(("buttonImportance", "Main"));
        }
        if a.search {
            attrs.push(("locationInCommandBar", "InCommandBarAndInAdditionalSubmenu"));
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
                out.push_str("<lf:prop>");
                leaf(
                    out,
                    "lf:id",
                    &[],
                    &format!("{table}:{}", super::autoitems::CURRENT_DATA),
                );
                out.push_str("</lf:prop>");
                leaf(
                    out,
                    "lf:propName",
                    &[],
                    &format!("ITEMS.{t}.CURRENTDATA").to_uppercase(),
                );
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
                    write_tdp(out, cx.cfg, t);
                }
            }
        }
        None if a.untitled => {}
        None => leaf(out, "lf:title", &[], &a.title),
    }
    if let Some(t) = a.tooltip {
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
    if a.cmd_groups.is_some() || a.picture.is_some() {
        out.push_str("<lf:subMenuData>");
        match a.picture {
            Some(p) if a.picture_offset => {
                leaf(out, "lf:pic", &[("tx", "0"), ("ty", "0"), ("url", p)], "")
            }
            Some(p) => leaf(out, "lf:pic", &[("url", p)], ""),
            None => {}
        }
        if let Some(g) = a.cmd_groups {
            leaf(out, "lf:cmdGroups", &[], g);
        }
        out.push_str("</lf:subMenuData>");
    }
    for c in &a.children {
        write_auto(out, cx, c);
    }
    end(out, tag);
}

fn write_navigator(out: &mut String, cx: &Ctx, goto: Vec<super::autoitems::AutoItem>) {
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
    out.push_str(
        "<lf:navigator id=\"0\" name=\"Navigator\" kind=\"Navigator\"><lf:predefined>\
<lf:extTooltipRef id=\"0\" name=\"NavigatorExtendedTooltip\"/></lf:predefined>",
    );
    let mut goto = Some(goto);
    for (name, title, tooltip, picture, groups) in GROUPS {
        let children = if name == "ПерейтиNavigator" {
            goto.take().unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut g = super::autoitems::AutoItem::group(name.to_string(), "Popup", title, children);
        g.tooltip = Some(tooltip);
        g.picture = Some(picture);
        g.picture_offset = true;
        g.cmd_groups = Some(groups);
        write_auto(out, cx, &g);
    }
    out.push_str("</lf:navigator>");
}

fn navigator_goto(
    cfg: &Configuration,
    main: Option<&form_model::Attribute>,
    text: &str,
    folder: bool,
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let Some(main) = main else {
        return Ok(Vec::new());
    };
    let Some(cat) = main
        .ty
        .types
        .iter()
        .find_map(|t| t.strip_prefix("cfg:CatalogObject."))
    else {
        return Ok(Vec::new());
    };
    let hidden = navigator_hidden(text);
    let owner_ref = format!("Catalog.{cat}");
    let ref_type = format!("cfg:CatalogRef.{cat}");
    let ref_type = ref_type.as_str();
    let data_path = format!("{}.Ссылка", main.name);

    let mut catalogs: Vec<&md_model::MdObject> = cfg
        .objects
        .iter()
        .filter(|o| {
            o.kind == MdKind::Catalog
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
        .filter(|o| o.kind == MdKind::InformationRegister)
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

    let mut out = Vec::with_capacity(catalogs.len() + registers.len());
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
        out.push(b);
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
        out.push(b);
    }
    Ok(out)
}

fn navigator_hidden(text: &str) -> Vec<String> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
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
    let id = bar.id.to_string();
    open(
        out,
        "lf:autoCommandBar",
        &[("id", &id), ("name", &bar.name), ("kind", "AutoCommandBar")],
        false,
    );
    write_filled(out, cx, &bar.children, auto);
    end(out, "lf:autoCommandBar");
}

fn write_filled(out: &mut String, cx: &Ctx, own: &[Item], auto: &[super::autoitems::AutoItem]) {
    for a in auto {
        if a.name.is_empty() {
            for c in own {
                write_item(out, cx, c);
            }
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

fn max_id(items: &[Item]) -> i32 {
    items
        .iter()
        .map(|i| i.id.max(max_id(&i.children)).max(max_id(&i.parts)))
        .max()
        .unwrap_or(0)
}

fn form_prop(text: &str, name: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(text).ok()?;
    doc.root_element()
        .children()
        .find(|n| n.tag_name().name() == name)
        .and_then(|n| n.text())
        .map(|t| t.trim().to_string())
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
    })
}

fn not_made(cx: &Ctx, it: &Item) -> bool {
    if missing_field(cx, it) {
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
    let parts: Vec<&str> = c.split('.').collect();
    let [kind, object, "Command", command] = parts.as_slice() else {
        return false;
    };
    if *kind == "Form" || it.props.data_path.is_some() {
        return false;
    }
    let Some(o) = cfg_object(cx.cfg, kind, object) else {
        return false;
    };
    o.children
        .iter()
        .find(|ch| ch.name == *command)
        .and_then(|ch| ch.prop("CommandParameterType"))
        .is_some_and(|v| match v {
            md_model::Value::Type(t) => !t.types.is_empty(),
            md_model::Value::Xml(x) => !x.children.is_empty(),
            _ => false,
        })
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
        _ => return None,
    };
    cfg.objects.iter().find(|o| o.kind == k && o.name == name)
}

fn write_item(out: &mut String, cx: &Ctx, it: &Item) {
    if not_made(cx, it) {
        return;
    }
    let _deeper = Deeper::new(cx);
    let free = cx.free_additions.get(&it.name);
    let (tag, kind) = match free {
        Some(f) => ("lf:addition", Some(f.kind.to_string())),
        None => tag_of(it),
    };
    let id = it.id.to_string();
    let mut attrs: Vec<(&str, &str)> = vec![("id", &id), ("name", &it.name)];
    if let Some(k) = &kind {
        attrs.push(("kind", k));
    }
    let field = tag == "lf:field" && !cx.generated;
    if field {
        field_attrs(cx, it, &mut attrs);
    } else if cx.user_hidden.contains(&it.name) {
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
        && !in_list
        && matches!(it.kind, ItemKind::InputField | ItemKind::CheckBoxField)
    {
        attrs.push(("columnEditMode", "EnterOnInput"));
    }
    if tag == "lf:group" {
        if let Some(v) = cx.prop(&it.name, "HorizontalStretch") {
            attrs.push(("horStretch", v));
        }
        if let Some(v) = cx.prop(&it.name, "Width") {
            attrs.push(("width", v));
        }
        if let Some(v) = cx.prop(&it.name, "@DisplayImportance") {
            attrs.push(("displayImportance", v));
        }
    }
    if matches!(it.kind, ItemKind::UsualGroup)
        && cx.prop(&it.name, "VerticalStretch") == Some("false")
    {
        attrs.push(("verStretch", "false"));
    }
    let table = tag == "lf:table";
    let mut value_list_table = false;
    if table {
        table_attrs(cx, it, &mut attrs);
    }
    let default_item = cx.prop(&it.name, "DefaultItem") == Some("true");
    if default_item && !table && !field {
        attrs.push(("defItem", "true"));
    }
    if !table && !field {
        if it.props.visible == Some(false) {
            attrs.push(("visible", "false"));
        }
        if it.props.enabled == Some(false) {
            attrs.push(("enabled", "false"));
        }
        if it.props.read_only == Some(true) {
            attrs.push(("readOnly", "true"));
        }
    }
    if tag == "lf:field" && !field {
        attrs.push(("clearEvents", "true"));
    }
    if tag.ends_with("Ref") {
        leaf(out, tag, &attrs, "");
        return;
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
        });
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
    {
        if let Some(ids) = path_ids(cx.descr, p) {
            out.push_str("<lf:prop>");
            for i in ids {
                leaf(out, "lf:id", &[], &i);
            }
            out.push_str("</lf:prop>");
        }
        let name = path_names(cx.descr, p).unwrap_or_else(|| p.to_string());
        leaf(out, "lf:propName", &[], &name.to_uppercase());
        if list_table {
            out.push_str("<lf:tdp><v8:Type xmlns:dl=\"http://v8.1c.ru/8.2/managed-application/dynamic-list\">dl:DynamicList</v8:Type></lf:tdp>");
            if cx
                .prop(&it.name, "RowPictureDataPath")
                .is_some_and(|r| r.ends_with(".DefaultPicture"))
            {
                out.push_str("<lf:rowsPicProp><lf:id>10000000</lf:id></lf:rowsPicProp><lf:rowsPicPropName>DEFAULTPICTURE</lf:rowsPicPropName>");
            }
            table_border(out, cx, &it.name);
            list_table_props(out, cx, &it.name);
        } else if table
            && path_type(cx.descr, p)
                .is_some_and(|t| t.ids.iter().any(|i| i == super::descr::VALUE_LIST))
        {
            out.push_str("<lf:tdp><v8:Type>v8:ValueListType</v8:Type></lf:tdp>");
            if cx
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
            table_border(out, cx, &it.name);
            out.push_str("<lf:addProps><lf:prop><lf:id>13</lf:id><lf:val xsi:nil=\"true\"/></lf:prop><lf:prop><lf:id>19</lf:id>\
<lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>");
        } else if let Some(t) = path_type(cx.descr, p) {
            write_tdp(out, cx.cfg, t);
        }
    }
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let Some(name) = c.strip_prefix("Form.Command.")
        && let Some((_, cid)) = cx.commands.iter().find(|(n, _)| n == name)
    {
        leaf(out, "lf:command", &[], &format!("{cid}:{COMMAND_CLASS}"));
        out.push_str("<lf:commandParam xsi:nil=\"true\"/>");
    }
    if tag == "lf:button"
        && let Some(c) = it.props.command_name.as_deref()
        && let Some(uuid) = c
            .strip_prefix("Form.StandardCommand.")
            .and_then(|n| match n {
                "CustomizeForm" => Some("198ea630-fda2-4cda-8a23-f999f4c67ee6"),
                "Help" => Some("39bb0fe9-771d-4dd5-8a6e-2d16984523af"),
                "Cancel" => Some("679b62d9-ff72-4329-bf3a-c0c32b311dd2"),
                _ => None,
            })
    {
        leaf(out, "lf:command", &[], &format!("0:{uuid}"));
        out.push_str("<lf:commandParam xsi:nil=\"true\"/>");
    }
    if tag == "lf:button" && !cx.generated {
        let n = cx.depth.get() + 1;
        for (prop, el) in [
            ("BackColor", "lf:bkClr"),
            ("TextColor", "lf:txtClr"),
            ("BorderColor", "lf:brdClr"),
        ] {
            if let Some(style) = cx
                .prop(&it.name, prop)
                .and_then(|c| c.strip_prefix("style:"))
            {
                out.push_str(&format!(
                    "<{el} xmlns:d{n}p1=\"http://v8.1c.ru/8.1/data/ui/style\">d{n}p1:{style}</{el}>"
                ));
            }
        }
    }
    if let Some(t) = it.props.title.as_ref().and_then(|t| t.any()) {
        if tag == "lf:decoration" {
            out.push_str("<lf:title><lf:str>");
            escape(t, out);
            out.push_str("</lf:str>");
            if cx.prop(&it.name, "Title#formatted").is_some() {
                out.push_str("<lf:formatted>true</lf:formatted>");
            }
            out.push_str("</lf:title>");
        } else {
            leaf(out, "lf:title", &[], t);
        }
    }
    if value_list_table {
        out.push_str("<lf:addProps><lf:prop><lf:id>19</lf:id><lf:val xsi:type=\"xs:string\"/></lf:prop></lf:addProps>");
    }
    if matches!(tag, "lf:group" | "lf:field")
        && let Some(t) = it.props.tooltip.as_ref().and_then(|t| t.any())
    {
        leaf(out, "lf:tooltip", &[], t);
    }
    for (event, handler) in &it.props.events {
        let own = match tag {
            "lf:table" => TABLE_EVENTS,
            _ => &[],
        };
        let Some((_, id)) = ITEM_EVENTS.iter().chain(own).find(|(n, _)| n == event) else {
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
    if let Some((_, t)) = cx.tables.iter().find(|(n, _)| *n == it.name) {
        write_section_table(out, cx, it, t);
        end(out, tag);
        return;
    }
    for p in &it.parts {
        let _predefined = Deeper::new(cx);
        out.push_str("<lf:predefined>");
        write_item(out, cx, p);
        out.push_str("</lf:predefined>");
    }
    if matches!(it.kind, ItemKind::UsualGroup) {
        let p = |tag: &str| cx.prop(&it.name, tag);
        let mut a: Vec<(&str, &str)> = Vec::new();
        for (attr, v) in [
            ("repres", p("Representation")),
            ("bhv", p("Behavior")),
            ("mngRepres", p("ControlRepresentation")),
            ("collapsed", p("Collapsed").filter(|v| *v == "true")),
            ("throughAlign", p("ThroughAlign")),
            ("showTitle", p("ShowTitle")),
            ("grouping", p("Group")),
            ("childrenWidth", p("ChildItemsWidth")),
            ("united", p("United")),
        ] {
            if let Some(v) = v {
                a.push((attr, v));
            }
        }
        leaf(out, "lf:usualData", &a, "");
    }
    if let Some(f) = free {
        out.push_str(&format!(
            "<lf:source><lf:elementId>{}</lf:elementId><lf:additionId>{}</lf:additionId></lf:source>",
            f.table, f.addition
        ));
        if matches!(it.kind, ItemKind::SearchControlAddition)
            && let Some((_, t)) = cx.tables.iter().find(|(n, _)| *n == f.table_name)
        {
            for a in &t.search_control {
                write_auto(out, cx, a);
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
    if matches!(it.kind, ItemKind::CommandBar)
        && let Some(field) = cx
            .prop(&it.name, "CommandSource")
            .and_then(|s| s.strip_prefix("Item."))
        && let Some(field_id) = cx.formatted.get(field)
    {
        out.push_str("<lf:menuData>");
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
    }
    match cx.source_bar.filter(|(b, _)| *b == it.name) {
        Some((_, auto)) => write_filled(out, cx, &it.children, auto),
        None => {
            for c in &it.children {
                write_item(out, cx, c);
            }
        }
    }
    if matches!(it.kind, ItemKind::RadioButtonField)
        && let Some(list) = cx.radio.get(&it.name)
    {
        out.push_str(list);
    }
    if matches!(it.kind, ItemKind::InputField) && !cx.generated {
        if let Some(multiple) = multiple_values(cx, &it.name) {
            out.push_str(&multiple);
        } else if cx.prop(&it.name, "ChoiceFoldersAndItems") == Some("Folders") {
            out.push_str("<lf:inputData choice=\"Folders\" extendedEditMultipleValues=\"false\" clearEvents=\"true\"/>");
        } else {
            out.push_str(&input_data(cx, it));
        }
    }
    end(out, tag);
}

struct ChoiceLink {
    name: String,
    path: String,
    mode: String,
}

fn choice_links(text: &str) -> std::collections::HashMap<String, Vec<ChoiceLink>> {
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(text) else {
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

fn attribute_links(cx: &Ctx, path: &str) -> Vec<ChoiceLink> {
    let Some(fields) = path_fields(cx.descr, path) else {
        return Vec::new();
    };
    let Some(uuid) = fields.last().and_then(|f| f.id.strip_prefix("0:")) else {
        return Vec::new();
    };
    let Some((object, attr)) = cx.cfg.objects.iter().find_map(|o| {
        o.attributes()
            .find(|a| a.id.to_string() == uuid)
            .map(|a| (o, a))
    }) else {
        return Vec::new();
    };
    let Some(md_model::Value::Xml(links)) = attr.prop("ChoiceParameterLinks") else {
        return Vec::new();
    };
    let prefix = path.rsplit_once('.').map_or("", |(p, _)| p);
    let mut out = Vec::new();
    for l in &links.children {
        let text_of = |tag: &str| {
            l.children
                .iter()
                .find(|c| c.name.rsplit(':').next() == Some(tag))
                .and_then(|c| c.text.clone())
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let data = text_of("DataPath");
        let mut steps = data.split('.');
        let (Some(_), Some(owner), Some("Attribute"), Some(other), None) = (
            steps.next(),
            steps.next(),
            steps.next(),
            steps.next(),
            steps.next(),
        ) else {
            continue;
        };
        if owner != object.name || prefix.is_empty() {
            continue;
        }
        out.push(ChoiceLink {
            name: text_of("Name"),
            path: format!("{prefix}.{other}"),
            mode: text_of("ValueChange"),
        });
    }
    out
}

fn column_attribute_links(cx: &Ctx, path: &str) -> Vec<ChoiceLink> {
    let Some(fields) = path_fields(cx.descr, path) else {
        return Vec::new();
    };
    let Some(uuid) = fields.last().and_then(|f| f.id.strip_prefix("0:")) else {
        return Vec::new();
    };
    let Some((object, attr)) = cx.cfg.objects.iter().find_map(|o| {
        o.tabular_sections()
            .flat_map(|t| t.children.iter())
            .find(|a| a.id.to_string() == uuid)
            .map(|a| (o, a))
    }) else {
        return Vec::new();
    };
    let Some(md_model::Value::Xml(links)) = attr.prop("ChoiceParameterLinks") else {
        return Vec::new();
    };
    let Some(root) = path.split('.').next() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for l in &links.children {
        let text_of = |tag: &str| {
            l.children
                .iter()
                .find(|c| c.name.rsplit(':').next() == Some(tag))
                .and_then(|c| c.text.clone())
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        let data = text_of("DataPath");
        let mut steps = data.split('.');
        let (Some(_), Some(owner), Some("Attribute"), Some(other), None) = (
            steps.next(),
            steps.next(),
            steps.next(),
            steps.next(),
            steps.next(),
        ) else {
            continue;
        };
        if owner != object.name {
            continue;
        }
        out.push(ChoiceLink {
            name: text_of("Name"),
            path: format!("{root}.{other}"),
            mode: text_of("ValueChange"),
        });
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
    put("horStretch", p("HorizontalStretch"));
    put("mask", p("Mask").filter(|v| !v.is_empty()));
    put("mlt", p("MultiLine").filter(|v| *v == "true"));
    put("rowsCount", p("Height"));
    put("width", p("Width"));
    put("autoMaxWidth", p("AutoMaxWidth").filter(|v| *v == "false"));
    put("maxWidth", p("MaxWidth"));
    put("wrap", p("Wrap").filter(|v| *v == "false"));
    put(
        "choiceListBtn",
        p("ChoiceListButton").filter(|v| *v == "true"),
    );
    put("dropListBtn", p("DropListButton"));
    put("choiceBtn", p("ChoiceButton"));
    put("choiceBtnRepresentation", p("ChoiceButtonRepresentation"));
    put("clearBtn", p("ClearButton"));
    put("editTextUpdateMode", p("EditTextUpdate"));
    put("listChoice", p("ListChoiceMode").filter(|v| *v == "true"));
    put("quickChoice", p("QuickChoice").filter(|v| *v == "false"));
    put("spinBtn", p("SpinButton").filter(|v| *v == "true"));
    put("inputFormat", p("EditFormat").filter(|v| !v.is_empty()));
    put("textEdit", p("TextEdit").filter(|v| *v == "false"));
    put(
        "typeDomainEnabled",
        p("TypeDomainEnabled").filter(|v| *v == "false"),
    );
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
    let own = it
        .props
        .data_path
        .as_deref()
        .map(|p| attribute_links(cx, p))
        .unwrap_or_default();
    links.extend(own.iter());
    let column = it
        .props
        .data_path
        .as_deref()
        .map(|p| column_attribute_links(cx, p))
        .unwrap_or_default();
    links.extend(column.iter());
    let mut items = String::new();
    for l in links {
        let (Some(ids), Some(names)) = (path_ids(cx.descr, &l.path), path_names(cx.descr, &l.path))
        else {
            continue;
        };
        items.push_str("<item xmlns=\"http://v8.1c.ru/8.2/managed-application/core\">");
        leaf(&mut items, "name", &[], &l.name);
        leaf(&mut items, "mode", &[], &l.mode);
        for i in ids {
            leaf(&mut items, "pathItem", &[], &i);
        }
        leaf(&mut items, "webDataPath", &[], &names.to_uppercase());
        leaf(&mut items, "strPath", &[], &l.path);
        items.push_str("</item>");
    }
    let choice_form = cx
        .xml
        .get(&it.name)
        .and_then(|p| p.iter().find(|(t, _)| t == "ChoiceForm"))
        .and_then(|(_, f)| choice_form_id(cx.cfg, f));
    let spin = input_attrs(cx, &it.name);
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
    if items.is_empty() && choice_form.is_none() && min.is_empty() && border.is_empty() {
        return format!(
            "<lf:inputData{spin} extendedEditMultipleValues=\"false\" clearEvents=\"true\"/>"
        );
    }
    let mut data =
        format!("<lf:inputData{spin} extendedEditMultipleValues=\"false\" clearEvents=\"true\">");
    data.push_str(&border);
    data.push_str(&min);
    if let Some(id) = choice_form {
        leaf(&mut data, "lf:choiceFormId", &[], &id);
    }
    if !items.is_empty() {
        data.push_str(&format!(
            "<lf:choiceParamLinks>{items}</lf:choiceParamLinks>"
        ));
    }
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

fn radio_lists(text: &str) -> std::collections::HashMap<String, String> {
    enum Variant {
        Enum(String, String),
        Text(String, String),
    }
    let mut out = std::collections::HashMap::new();
    let Ok(doc) = roxmltree::Document::parse(text) else {
        return out;
    };
    fn local(n: &roxmltree::Node, name: &str) -> bool {
        n.is_element() && n.tag_name().name() == name
    }
    fn child<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
        n.children().find(|c| local(c, name))
    }
    fn xsi_type(n: roxmltree::Node) -> String {
        n.attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            .unwrap_or("")
            .to_string()
    }
    for f in doc.descendants().filter(|n| local(n, "RadioButtonField")) {
        let (Some(name), Some(list)) = (f.attribute("name"), child(f, "ChoiceList")) else {
            continue;
        };
        let mut values = Vec::new();
        let observed = list.children().filter(|c| c.is_element()).all(|item| {
            if child(item, "Presentation").is_some_and(|p| p.has_children()) {
                return false;
            }
            let Some(v) = child(item, "Value") else {
                return false;
            };
            let Some(r) = child(v, "Value") else {
                return false;
            };
            let shown = child(v, "Presentation").and_then(|p| {
                p.children()
                    .filter(|c| local(c, "item"))
                    .find(|c| child(*c, "lang").and_then(|l| l.text()) == Some("ru"))
                    .and_then(|c| child(c, "content"))
                    .map(|c| c.text().unwrap_or("").to_string())
            });
            let t = r.text().unwrap_or("").trim();
            let ty = xsi_type(r);
            let variant = if ty.ends_with(":DesignTimeRef") && shown.is_none() {
                t.strip_prefix("Enum.")
                    .and_then(|x| x.split_once(".EnumValue."))
                    .map(|(e, v)| Variant::Enum(e.to_string(), v.to_string()))
            } else if ty == "xs:string" {
                shown.map(|p| Variant::Text(r.text().unwrap_or("").to_string(), p))
            } else {
                None
            };
            match variant {
                Some(v) => {
                    values.push(v);
                    true
                }
                None => false,
            }
        });
        if !observed || values.is_empty() {
            continue;
        }
        let mut x = String::from("<lf:radioData");
        if let Some(c) = child(f, "ColumnsCount").and_then(|c| c.text()) {
            x.push_str(" colsCount=\"");
            super::xml::escape(c.trim(), &mut x);
            x.push('"');
        }
        x.push_str("><lf:valList><v8:valueType/>");
        x.push_str(&format!(
            "<v8:lastId xsi:type=\"xs:decimal\">{}</v8:lastId>",
            values.len() - 1
        ));
        for (k, v) in values.iter().enumerate() {
            match v {
                Variant::Enum(e, v) => {
                    x.push_str("<v8:item><v8:value xsi:type=\"cfg:EnumRef.");
                    super::xml::escape(e, &mut x);
                    x.push_str("\">");
                    super::xml::escape(v, &mut x);
                    x.push_str("</v8:value>");
                }
                Variant::Text(v, p) => {
                    x.push_str("<v8:item><v8:value xsi:type=\"xs:string\">");
                    super::xml::escape(v, &mut x);
                    x.push_str("</v8:value><v8:presentation>");
                    super::xml::escape(p, &mut x);
                    x.push_str("</v8:presentation>");
                }
            }
            x.push_str(&format!(
                "<v8:id xsi:type=\"xs:decimal\">{k}</v8:id></v8:item>"
            ));
        }
        x.push_str("</lf:valList></lf:radioData>");
        out.insert(name.to_string(), x);
    }
    out
}

fn multiple_values(cx: &Ctx, name: &str) -> Option<String> {
    if cx.prop(name, "ExtendedEditMultipleValues") != Some("true") {
        return None;
    }
    let path = cx.prop(name, "MultipleValueDataPath")?;
    let id = path_ids(cx.descr, path)?.pop()?;
    let column = path_names(cx.descr, path)?
        .rsplit('.')
        .next()?
        .to_uppercase();
    let mut out = String::from("<lf:inputData");
    if cx.prop(name, "MultipleValuesHyperlink") == Some("true") {
        out.push_str(" multipleValuesHyperlink=\"true\"");
    }
    out.push_str(" clearEvents=\"true\"><lf:multipleValueDataPath>");
    out.push_str(&format!(
        "<lf:id>{id}</lf:id></lf:multipleValueDataPath><lf:multipleValueDataPathName>"
    ));
    escape(&column, &mut out);
    out.push_str("</lf:multipleValueDataPathName></lf:inputData>");
    Some(out)
}

fn write_section_table(out: &mut String, cx: &Ctx, it: &Item, t: &super::autoitems::TableItems) {
    for c in &it.children {
        write_item(out, cx, c);
    }
    for p in &it.parts {
        out.push_str("<lf:predefined>");
        let id = p.id.to_string();
        let attrs = [("id", id.as_str()), ("name", p.name.as_str())];
        match p.kind {
            ItemKind::ContextMenu | ItemKind::AutoCommandBar => {
                let (tag, kind, auto) = if matches!(p.kind, ItemKind::ContextMenu) {
                    ("lf:contextMenu", "ContextMenu", &t.context_menu)
                } else {
                    ("lf:autoCommandBar", "AutoCommandBar", &t.bar)
                };
                open(out, tag, &[attrs[0], attrs[1], ("kind", kind)], false);
                if t.no_std_bar && matches!(p.kind, ItemKind::AutoCommandBar) {
                    out.push_str("<lf:autoMenuData fillStd=\"false\"/>");
                }
                for a in auto {
                    write_auto(out, cx, a);
                }
                for c in &p.children {
                    write_item(out, cx, c);
                }
                end(out, tag);
            }
            ItemKind::SearchStringAddition
            | ItemKind::ViewStatusAddition
            | ItemKind::SearchControlAddition => {
                write_item(out, cx, p);
                if matches!(p.kind, ItemKind::SearchControlAddition) {
                    for a in &t.search_control {
                        write_auto(out, cx, a);
                    }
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
}

fn locate<'c>(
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
    if let Some(g) = super::generated::of_urn(cfg, form_id) {
        super::generated::form_xml(&g).map_err(DescrError::Unobserved)?;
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
    elements_with(cfg, form_id, &Vec::new())
}

pub(crate) type ManualColumns = Vec<(String, Vec<(String, String, u32)>)>;

pub(crate) fn elements_with(
    cfg: &Configuration,
    form_id: &str,
    manual: &ManualColumns,
) -> Result<String, DescrError> {
    let (id, kind, summary) = locate(cfg, form_id)?;
    let desc = form_desc(cfg, id)
        .ok_or_else(|| DescrError::Unobserved("the description of the form is not read".into()))?;
    let descr = descr_of(cfg, form_id)?;
    let commands: Vec<(String, i32)> = summary
        .map(|s| {
            s.commands
                .iter()
                .map(|c| (c.name.clone(), c.id as i32))
                .collect()
        })
        .unwrap_or_default();
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let props = item_props(&text);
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
    let shown_bar = form_prop(&text, "CommandBarLocation").as_deref() != Some("None");
    let auto = auto_items(cfg, id, &desc, &text)?;
    let group = form_group_items(cfg, &desc, &text)?;
    let source = source_bar_items(cfg, &desc, &text, shown_bar)?;
    let tables = table_items(cfg, &desc, &text);
    elements_body(
        cfg,
        &desc,
        &descr,
        kind,
        &commands,
        shown_bar,
        Added {
            bar: auto.as_deref(),
            tables: &tables,
            reserved: super::generated::of_urn(cfg, form_id).map_or(0, |g| g.reserved()),
            xml: &props,
            generated: super::generated::of_urn(cfg, form_id).is_some(),
            folder: super::generated::of_urn(cfg, form_id)
                .is_some_and(|g| g.kind == super::generated::GenKind::Folder),
            text: &text,
            manual,
            form_group: group.as_ref(),
            source_bar: source.as_ref(),
        },
    )
}

pub(crate) fn user_hidden(
    cfg: &Configuration,
    form_id: &str,
) -> std::collections::BTreeSet<String> {
    match locate(cfg, form_id) {
        Ok((id, _, _)) => {
            form_desc(cfg, id).map_or_else(Default::default, |d| user_hidden_items(&d.items))
        }
        Err(_) => Default::default(),
    }
}

fn user_hidden_items(items: &[Item]) -> std::collections::BTreeSet<String> {
    fn walk(items: &[Item], out: &mut std::collections::BTreeSet<String>) {
        for it in items {
            if matches!(it.kind, ItemKind::Table) {
                continue;
            }
            if it.props.user_visible_common == Some(false)
                && matches!(
                    it.kind,
                    ItemKind::InputField
                        | ItemKind::LabelField
                        | ItemKind::CheckBoxField
                        | ItemKind::PictureField
                        | ItemKind::RadioButtonField
                )
            {
                out.insert(it.name.clone());
            }
            walk(&it.children, out);
        }
    }
    let mut out = std::collections::BTreeSet::new();
    walk(items, &mut out);
    out
}

pub(crate) fn field_titles(cfg: &Configuration, form_id: &str) -> Vec<(String, String)> {
    let Ok((id, _, _)) = locate(cfg, form_id) else {
        return Vec::new();
    };
    let Some(desc) = form_desc(cfg, id) else {
        return Vec::new();
    };
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let object_of = |attr: &str| -> Option<&md_model::MdObject> {
        let a = desc.attributes.iter().find(|a| a.name == attr)?;
        let full = match a.ty.types.iter().find_map(|t| t.strip_prefix("cfg:")) {
            Some("DynamicList") => super::dlist::list_attr(&text, attr).main_table?,
            Some(t) => {
                let (kind, name) = t.split_once('.')?;
                format!("{}.{name}", kind.strip_suffix("Object")?)
            }
            None => return None,
        };
        let (kind, name) = full.split_once('.')?;
        let kind = match kind {
            "Catalog" | "Справочник" => MdKind::Catalog,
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
    let title = |it: &Item| -> Option<String> {
        if !matches!(
            it.kind,
            ItemKind::InputField | ItemKind::LabelField | ItemKind::CheckBoxField
        ) {
            return None;
        }
        if let Some(t) = it.props.title.as_ref().and_then(|t| t.any()) {
            return Some(t.to_string());
        }
        let path = it.props.data_path.as_deref()?;
        match path.split_once('.') {
            Some((attr, field)) => {
                let list = super::dlist::list_attr(&text, attr);
                if list.manual_query {
                    let (column, standard) = match field {
                        "Code" => ("Код", true),
                        "Description" => ("Наименование", true),
                        "Parent" => ("Родитель", true),
                        f => (f, false),
                    };
                    let main = list.query_text.as_deref().zip(object_of(attr));
                    let Some(((_, o), f)) = main.and_then(|(q, o)| {
                        Some((
                            (q, o),
                            super::dlist::same_named_attribute(q, &o.name, column)?,
                        ))
                    }) else {
                        return Some(field.to_string());
                    };
                    if standard {
                        return Some(column.to_string());
                    }
                    let own = o
                        .attributes()
                        .find(|a| bsl_prim::fold_name(&a.name) == bsl_prim::fold_name(&f));
                    return Some(own.map_or_else(
                        || field.to_string(),
                        |a| ru(&a.synonym).unwrap_or_else(|| a.name.clone()),
                    ));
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
                let o = object_of(attr)?;
                let a = o.attributes().find(|a| a.name == field)?;
                Some(ru(&a.synonym).unwrap_or_else(|| a.name.clone()))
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
    walk(&desc.items, &mut out, &title);
    out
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
    if let Ok(Some(auto)) = auto_items(cfg, id, &desc, &text) {
        flat(&auto, &mut out);
    }
    if let Ok(Some((_, auto))) = form_group_items(cfg, &desc, &text) {
        flat(&auto, &mut out);
    }
    let shown_bar = form_prop(&text, "CommandBarLocation").as_deref() != Some("None");
    if let Ok(Some((_, auto))) = source_bar_items(cfg, &desc, &text, shown_bar) {
        flat(&auto, &mut out);
    }
    for (_, t) in table_items(cfg, &desc, &text) {
        out.extend(t.all().map(|a| (a.name.clone(), a.title.clone())));
    }
    out
}

struct Added<'a> {
    bar: Option<&'a [super::autoitems::AutoItem]>,
    tables: &'a [(String, super::autoitems::TableItems)],
    reserved: i32,
    xml: &'a std::collections::HashMap<String, Vec<(String, String)>>,
    generated: bool,
    folder: bool,
    text: &'a str,
    manual: &'a ManualColumns,
    form_group: Option<&'a (String, Vec<super::autoitems::AutoItem>)>,
    source_bar: Option<&'a (String, Vec<super::autoitems::AutoItem>)>,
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
) -> Vec<(String, super::autoitems::TableItems)> {
    use super::autoitems::{TableData, TableShape};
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
                    let main = super::dlist::list_attr(text, &a.name).main_table?;
                    let (kind, name) = main.split_once('.')?;
                    let name = name.split('.').next().unwrap_or(name);
                    let kind = match kind {
                        "Catalog" | "Справочник" => MdKind::Catalog,
                        "ChartOfCharacteristicTypes" | "ПланВидовХарактеристик" => {
                            MdKind::ChartOfCharacteristicTypes
                        }
                        "Document" | "Документ" => MdKind::Document,
                        "DocumentJournal" | "ЖурналДокументов" => MdKind::DocumentJournal,
                        "InformationRegister" | "РегистрСведений" => MdKind::InformationRegister,
                        _ => return None,
                    };
                    let object = cfg
                        .objects
                        .iter()
                        .position(|o| o.kind == kind && o.name == name)?;
                    let o = &cfg.objects[object];
                    if kind == MdKind::InformationRegister
                        && matches!(o.prop("WriteMode"), Some(md_model::Value::Text(t)) if t == "RecorderSubordinate")
                    {
                        return None;
                    }
                    Some(TableData::DynamicList { object, main: a.main })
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
    fn walk(
        cfg: &Configuration,
        items: &[Item],
        data_of: &dyn Fn(&str) -> Option<TableData>,
        xml: &[TableXml],
        search_first: &[String],
        out: &mut Vec<(String, super::autoitems::TableItems)>,
    ) {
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
                let (single_row, excluded, menu_own) = xml
                    .iter()
                    .find(|(n, _, _, _)| *n == it.name)
                    .map(|(_, s, e, m)| (*s, e.clone(), m.clone()))
                    .unwrap_or_default();
                let shape = TableShape {
                    data,
                    menu: fills(|k| matches!(k, ItemKind::ContextMenu)),
                    bar: fills(|k| matches!(k, ItemKind::AutoCommandBar)),
                    change_row_set: it.props.change_row_set != Some(false),
                    change_row_order: it.props.change_row_order != Some(false),
                    single_row,
                    check: it
                        .children
                        .iter()
                        .any(|c| c.props.data_path.as_deref() == Some(check.as_str())),
                    excluded,
                    menu_own,
                    choice: it.props.choice_mode == Some(true),
                    search_first: search_first.contains(&it.name),
                };
                out.push((
                    it.name.clone(),
                    super::autoitems::table_items(cfg, &it.name, it.id, &shape),
                ));
            }
            walk(cfg, &it.children, data_of, xml, search_first, out);
        }
    }
    let search_first = search_controls_first(&desc.items, &item_props(text));
    let mut out = Vec::new();
    walk(cfg, &desc.items, &data_of, &xml, &search_first, &mut out);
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

type TableXml = (String, bool, Vec<String>, Vec<String>);

fn table_xml_props(text: &str) -> Vec<TableXml> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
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
            let single = child("SelectionMode").and_then(|c| c.text()) == Some("SingleRow");
            let excluded = child("CommandSet")
                .map(|cs| {
                    cs.children()
                        .filter(|c| c.has_tag_name("ExcludedCommand"))
                        .filter_map(|c| c.text().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let own = format!("Form.Item.{name}.StandardCommand.");
            let menu_own = child("ContextMenu")
                .map(|m| {
                    m.descendants()
                        .filter(|c| c.has_tag_name("CommandName"))
                        .filter_map(|c| c.text()?.strip_prefix(own.as_str()).map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            Some((name, single, excluded, menu_own))
        })
        .collect()
}

fn auto_items(
    cfg: &Configuration,
    id: brace::Guid,
    desc: &FormDesc,
    text: &str,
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
                let object_type = format!(
                    "cfg:{}Object.{}",
                    match o.kind {
                        MdKind::Catalog => "Catalog",
                        MdKind::Document => "Document",
                        _ => "",
                    },
                    o.name
                );
                desc.attributes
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
                return Ok(Some(super::autoitems::constants_form_bar(cfg, &added)));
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
                    super::autoitems::object_form_bar(cfg, o, own, &added, main, folder)
                }
                None => match list_bar(cfg, desc, own, &added)
                    .or_else(|| processor_bar(cfg, desc, bar, &added))
                {
                    Some(a) => Some(a),
                    None if !desc.attributes.iter().any(|a| a.main) => {
                        Some(no_main_bar(cfg, bar, text, &added)?)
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
    if groups.len() > 1 {
        return refuse("two such groups");
    }
    if !matches!(group.kind, ItemKind::ButtonGroup) || depth > 0 {
        return refuse("not a button group right in the bar");
    }
    if !group.children.is_empty() {
        return refuse("items of its own");
    }
    let added = added_commands(text);
    let Some(items) = list_bar(cfg, desc, false, &added) else {
        return refuse("a form whose main attribute is not a dynamic list");
    };
    let explicit = explicit_standard(&bar.children, &xml);
    match super::autoitems::form_group(items, &explicit) {
        Ok(items) => Ok(Some((group.name.clone(), items))),
        Err(c) => refuse(&format!("a button of the standard command {c} in the bar")),
    }
}

fn explicit_standard(
    items: &[Item],
    xml: &std::collections::HashMap<String, Vec<(String, String)>>,
) -> Vec<String> {
    let mut out = Vec::new();
    for it in items {
        if let Some(c) = xml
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
) -> Result<Vec<super::autoitems::AutoItem>, DescrError> {
    let explicit = explicit_standard(&bar.children, &item_props(text));
    let items = super::autoitems::processor_form_bar(cfg, !bar.children.is_empty(), added);
    super::autoitems::without_explicit(items, &explicit).map_err(|c| {
        DescrError::Unobserved(format!(
            "a button of the standard command {c} in the command bar of a form without a main attribute"
        ))
    })
}

fn source_bar_items(
    cfg: &Configuration,
    desc: &FormDesc,
    text: &str,
    shown_bar: bool,
) -> Result<Option<(String, Vec<super::autoitems::AutoItem>)>, DescrError> {
    let xml = item_props(text);
    fn walk<'i>(items: &'i [Item], out: &mut Vec<&'i Item>) {
        for it in items {
            out.push(it);
            walk(&it.children, out);
            walk(&it.parts, out);
        }
    }
    let mut all = Vec::new();
    walk(&desc.items, &mut all);
    let bars: Vec<&Item> = all
        .into_iter()
        .filter(|it| matches!(it.kind, ItemKind::CommandBar))
        .filter(|it| {
            xml.get(&it.name)
                .is_some_and(|p| p.iter().any(|(t, v)| t == "CommandSource" && v == "Form"))
        })
        .collect();
    let Some(bar) = bars.first() else {
        return Ok(None);
    };
    let refuse = |why: &str| {
        Err(DescrError::Unobserved(format!(
            "the command bar {} whose command source is the form ({why})",
            bar.name
        )))
    };
    if bars.len() > 1 {
        return refuse("two such bars");
    }
    if shown_bar {
        return refuse("the command bar of the form shown too");
    }
    if bar.props.autofill == Some(false) {
        return refuse("not filled");
    }
    let added = added_commands(text);
    let Some(items) = processor_bar(cfg, desc, bar, &added) else {
        return refuse("a form not of a data processor");
    };
    match super::autoitems::without_explicit(items, &explicit_standard(&bar.children, &xml)) {
        Ok(items) => Ok(Some((bar.name.clone(), items))),
        Err(c) => refuse(&format!("a button of the standard command {c}")),
    }
}

fn refuse_common(
    cfg: &Configuration,
    added: &[super::autoitems::AddedCommand],
    object_bar: bool,
) -> Result<(), DescrError> {
    for a in added {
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
        .is_some_and(|o| matches!(o.prop("CommandParameterType"), Some(md_model::Value::Type(t)) if !t.types.is_empty()))
}

fn list_bar(
    cfg: &Configuration,
    desc: &FormDesc,
    own: bool,
    added: &[super::autoitems::AddedCommand],
) -> Option<Vec<super::autoitems::AutoItem>> {
    let main = desc.attributes.iter().find(|a| a.main)?;
    if !main.ty.types.iter().any(|t| t == "cfg:DynamicList") {
        return None;
    }
    let Some(table) = main.main_table.as_deref() else {
        return Some(super::autoitems::free_list_form_bar(cfg, own, added));
    };
    let (kind, rest) = table.split_once('.')?;
    let name = rest.split('.').next().unwrap_or(rest);
    let kind = match kind {
        "Catalog" => MdKind::Catalog,
        "ChartOfCharacteristicTypes" => MdKind::ChartOfCharacteristicTypes,
        "Document" => MdKind::Document,
        "DocumentJournal" => MdKind::DocumentJournal,
        "InformationRegister" => MdKind::InformationRegister,
        "AccumulationRegister" => MdKind::AccumulationRegister,
        _ => return None,
    };
    let o = cfg
        .objects
        .iter()
        .find(|o| o.kind == kind && o.name == name)?;
    let choice =
        form_model::stdcmd::main_table(desc).is_some_and(|t| t.props.choice_mode == Some(true));
    let table = form_model::stdcmd::main_table(desc).map(|t| (t.name.as_str(), t.id));
    super::autoitems::list_form_bar(cfg, o, choice, own, added, table)
}

fn processor_bar(
    cfg: &Configuration,
    desc: &FormDesc,
    bar: &Item,
    added: &[super::autoitems::AddedCommand],
) -> Option<Vec<super::autoitems::AutoItem>> {
    desc.attributes
        .iter()
        .filter(|a| a.main)
        .flat_map(|a| a.ty.types.iter())
        .any(|t| t.starts_with("cfg:DataProcessorObject."))
        .then(|| super::autoitems::processor_form_bar(cfg, !bar.children.is_empty(), added))
}

pub(crate) fn added_commands(text: &str) -> Vec<super::autoitems::AddedCommand> {
    let Ok(doc) = roxmltree::Document::parse(text) else {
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
        .and_then(|ci| ci.children().find(|c| c.tag_name().name() == "CommandBar"))
    else {
        return Vec::new();
    };
    bar.children()
        .filter(|n| n.tag_name().name() == "Item")
        .filter(|n| child_text(*n, "Type").as_deref() == Some("Added"))
        .filter_map(|n| {
            let command = child_text(n, "Command")?;
            let group = child_text(n, "CommandGroup")?;
            let index = child_text(n, "Index")
                .and_then(|i| i.parse().ok())
                .unwrap_or(0);
            let title = title_of(&command);
            Some(super::autoitems::AddedCommand {
                command,
                group,
                index,
                title,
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
    shown_bar: bool,
    added: Added<'_>,
) -> Result<String, DescrError> {
    let Added {
        bar: auto,
        tables,
        reserved,
        xml,
        generated,
        folder,
        text,
        manual,
        form_group,
        source_bar,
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
                        || (t == "cfg:DynamicList"
                            && a.main_table
                                .as_deref()
                                .is_some_and(|m| m.starts_with("ChartOfCharacteristicTypes.")))
                })
        });
    if generated_object {
        out.push_str(" lockMode=\"LockOwner\"");
    }
    out.push_str(" clearEvents=\"true\">");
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
    let main = desc.attributes.iter().find(|a| a.main);
    let object_form = main.is_some_and(|a| {
        a.ty.types
            .iter()
            .any(|t| t.starts_with("cfg:CatalogObject.") || t.starts_with("cfg:DocumentObject."))
    });
    let list_form = main.is_some_and(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"));
    if object_form {
        let usage = if folder { "Folders" } else { "Items" };
        out.push_str(&format!("<lf:addProps><lf:prop><lf:id>0</lf:id><lf:val xmlns:d4p1=\"http://v8.1c.ru/8.1/data/enterprise\" \
xsi:type=\"d4p1:FoldersAndItemsUse\">{usage}</lf:val></lf:prop><lf:prop><lf:id>24</lf:id><lf:val xsi:type=\"xs:boolean\">false</lf:val>\
</lf:prop><lf:prop><lf:id>25</lf:id><lf:val xsi:nil=\"true\"/></lf:prop><lf:prop><lf:id>26</lf:id>\
<lf:val xsi:type=\"xs:boolean\">true</lf:val></lf:prop></lf:addProps>"));
    } else if list_form && generated {
        out.push_str("<lf:addProps><lf:prop><lf:id>1</lf:id><lf:val xsi:type=\"xs:decimal\">0</lf:val></lf:prop></lf:addProps>");
    }
    let mut top = max_id(&desc.items)
        .max(
            desc.auto_command_bar
                .as_ref()
                .map_or(0, |b| max_id(std::slice::from_ref(b))),
        )
        .max(reserved);
    if !generated {
        top += count_fields(&desc.items) as i32;
    }
    let cx = Ctx {
        user_hidden: user_hidden_items(&desc.items),
        cfg,
        descr,
        commands,
        next_id: std::cell::Cell::new(top + 1),
        tables,
        xml,
        generated,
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
        own_query: desc
            .attributes
            .iter()
            .filter(|a| super::dlist::list_attr(text, &a.name).manual_query)
            .map(|a| a.name.clone())
            .collect(),
        manual,
        formatted: formatted_fields(&desc.items),
        free_additions: free_additions(&desc.items, xml),
        radio: radio_lists(text),
        links: choice_links(text),
        form_group,
        source_bar,
        refused: std::cell::RefCell::new(None),
        depth: std::cell::Cell::new(1),
    };
    let mut items = String::new();
    for it in &desc.items {
        write_item(&mut items, &cx, it);
    }
    let mut bar_text = String::new();
    let write_bar = |bar_text: &mut String| {
        if let Some(bar) = desc.auto_command_bar.as_ref().filter(|_| shown_bar) {
            match auto {
                Some(a) => write_form_bar(bar_text, &cx, bar, a),
                None => write_item(bar_text, &cx, bar),
            }
        }
    };
    if form_group.is_some() {
        write_bar(&mut bar_text);
    }
    write_navigator(&mut out, &cx, navigator_goto(cfg, main, text, folder)?);
    if form_group.is_none() {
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

pub(crate) fn last_id(
    cfg: &Configuration,
    ex: &mut bsl_vm::Execution,
    form_id: &str,
) -> Option<i32> {
    let manual = manual_columns(cfg, ex, form_id);
    let body = elements_with(cfg, form_id, &manual).ok()?;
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
    let Ok((id, _, _)) = locate(cfg, form_id) else {
        return Vec::new();
    };
    let Some(desc) = form_desc(cfg, id) else {
        return Vec::new();
    };
    let text = super::descr::form_xml_text(cfg, id).unwrap_or_default();
    let mut out = Vec::new();
    for a in desc
        .attributes
        .iter()
        .filter(|a| a.ty.types.iter().any(|t| t == "cfg:DynamicList"))
    {
        if !super::dlist::list_attr(&text, &a.name).manual_query {
            continue;
        }
        let Ok(l) = super::dlist::manual_list(ex, cfg, &desc.items, &text, &a.name, None) else {
            continue;
        };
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
            columns.push((c.clone(), md_tdp(&own), u32::try_from(i + 1).unwrap_or(0)));
        }
        out.push((a.name.clone(), columns));
    }
    out
}
