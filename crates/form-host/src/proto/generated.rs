use md_model::{Configuration, MdKind, MdObject, Value};
use sha2::{Digest, Sha256};

use super::xml::escape;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GenKind {
    Object,
    List,
    Choice,
    Folder,
}

impl GenKind {
    pub(crate) fn md(self) -> u8 {
        match self {
            GenKind::Object => 0,
            GenKind::Folder => 1,
            GenKind::List => 4,
            GenKind::Choice => 5,
        }
    }

    pub(crate) fn words(self) -> (&'static str, &'static str) {
        match self {
            GenKind::Object => ("ObjectForm", "ФормаОбъекта"),
            GenKind::List => ("ListForm", "ФормаСписка"),
            GenKind::Choice => ("ChoiceForm", "ФормаВыбора"),
            GenKind::Folder => ("FolderForm", "ФормаГруппы"),
        }
    }

    fn from_word(word: &str) -> Option<GenKind> {
        match word {
            "ФормаОбъекта" | "ObjectForm" => Some(GenKind::Object),
            "ФормаСписка" | "ListForm" => Some(GenKind::List),
            "ФормаВыбора" | "ChoiceForm" => Some(GenKind::Choice),
            "ФормаГруппы" | "FolderForm" => Some(GenKind::Folder),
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

impl Generated<'_> {
    pub(crate) fn reserved(&self) -> i32 {
        let fields = fields(self.object, self.kind).len() as i32;
        match self.kind {
            GenKind::Object | GenKind::Folder => 4 * fields,
            GenKind::List | GenKind::Choice => 23 + 4 * fields,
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
        GenKind::Object | GenKind::List => o.kind == MdKind::Catalog,
        GenKind::Folder => {
            o.kind == MdKind::Catalog
                && hierarchical(o)
                && hierarchy_type(o) != Some("HierarchyOfItems")
        }
        GenKind::Choice => o.kind == MdKind::ChartOfCharacteristicTypes,
    }
}

pub(crate) fn of_urn<'c>(cfg: &'c Configuration, urn: &str) -> Option<Generated<'c>> {
    let rest = urn.strip_prefix("urn:form:md:")?;
    let (k, uuid) = rest.split_once(':')?;
    let kind = match k {
        "0" => GenKind::Object,
        "1" => GenKind::Folder,
        "4" => GenKind::List,
        "5" => GenKind::Choice,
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
        [
            GenKind::Object,
            GenKind::List,
            GenKind::Choice,
            GenKind::Folder,
        ]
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
    let kind = GenKind::from_word(word)?;
    if !served(object, kind) {
        return None;
    }
    Some(Generated {
        object,
        kind,
        pseudo: pseudo_id(object.id, kind),
    })
}

pub(crate) fn refusal(object: &MdObject, kind: GenKind) -> Option<String> {
    if object.kind == MdKind::ChartOfCharacteristicTypes && hierarchical(object) {
        return Some(format!(
            "the generated form of the hierarchical chart of characteristic types {}",
            object.name
        ));
    }
    let len = |name: &str, default: u32| match object.prop(name) {
        Some(Value::Text(t)) => t.trim().parse().unwrap_or(default),
        _ => default,
    };
    let why = if len("CodeLength", 9) == 0 || len("DescriptionLength", 25) == 0 {
        "without a code or a description"
    } else if object.tabular_sections().next().is_some() {
        "with tabular sections"
    } else if hierarchical(object) && hierarchy_type(object) == Some("HierarchyOfItems") {
        "with a hierarchy of items"
    } else if object.attributes().any(|a| !for_items(a)) {
        "with attributes of folders"
    } else if has_owners(object) && (kind != GenKind::Object || hierarchical(object)) {
        "subordinate to an owner"
    } else {
        return None;
    };
    Some(format!(
        "the generated form of the catalog {} {why}",
        object.name
    ))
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

fn is_boolean(c: &md_model::Child) -> bool {
    c.type_desc().is_some_and(|t| {
        t.types.len() == 1 && t.types.iter().all(|x| x.name.to_string() == "xs:boolean")
    })
}

fn fields(o: &MdObject, kind: GenKind) -> Vec<Field> {
    let std = |name: &str, en: &str| Field {
        name: name.to_string(),
        path: en.to_string(),
        boolean: false,
    };
    let mut out = match kind {
        GenKind::List => vec![std("Наименование", "Description"), std("Код", "Code")],
        GenKind::Choice => return vec![std("Код", "Code"), std("Наименование", "Description")],
        GenKind::Folder => {
            return vec![
                std("Код", "Code"),
                std("Наименование", "Description"),
                std("Родитель", "Parent"),
            ];
        }
        GenKind::Object => {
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
        out.push(Field {
            name: a.name.clone(),
            path: a.name.clone(),
            boolean: is_boolean(a),
        });
    }
    out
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

pub(crate) fn form_xml(g: &Generated) -> Result<String, String> {
    if let Some(r) = refusal(g.object, g.kind) {
        return Err(r);
    }
    let o = g.object;
    let mut items = String::new();
    let attributes = match g.kind {
        GenKind::Object | GenKind::Folder => {
            let mut id = 1;
            for f in fields(o, g.kind) {
                let tag = if f.boolean {
                    "CheckBoxField"
                } else {
                    "InputField"
                };
                items.push_str(&format!(
                    "<{tag} name=\"{n}\" id=\"{id}\"><DataPath>Объект.{p}</DataPath>{}</{tag}>",
                    parts(&f.name, id),
                    n = text(&f.name),
                    p = text(&f.path),
                ));
                id += 4;
            }
            format!(
                "<Attribute name=\"Объект\" id=\"1\"><Type><v8:Type>cfg:CatalogObject.{}</v8:Type></Type>\
<MainAttribute>true</MainAttribute><SavedData>true</SavedData></Attribute>",
                text(&o.name)
            )
        }
        GenKind::List | GenKind::Choice => {
            let hier = hierarchical(o);
            let choice = if g.kind == GenKind::Choice {
                "<ChoiceMode>true</ChoiceMode>"
            } else {
                ""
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
            for (k, f) in fields(o, g.kind).iter().enumerate() {
                let tag = if f.boolean {
                    "CheckBoxField"
                } else {
                    "LabelField"
                };
                let def = if k == 0 || g.kind == GenKind::Choice {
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
            let representation = if hier {
                ""
            } else {
                "<Representation>List</Representation>"
            };
            let drag = if hier {
                "<EnableDrag>true</EnableDrag>"
            } else {
                ""
            };
            items.push_str(&format!(
                "<Table name=\"Список\" id=\"3\">{representation}{choice}<CommandBarLocation>None</CommandBarLocation>\
<DefaultItem>true</DefaultItem><InitialTreeView>ExpandTopLevel</InitialTreeView><EnableStartDrag>true</EnableStartDrag>{drag}\
<DataPath>Список</DataPath><RowPictureDataPath>Список.DefaultPicture</RowPictureDataPath>\
<AutoRefresh>false</AutoRefresh><AutoRefreshPeriod>60</AutoRefreshPeriod>\
<Period><v8:variant xsi:type=\"v8:StandardPeriodVariant\">Custom</v8:variant><v8:startDate>0001-01-01T00:00:00</v8:startDate>\
<v8:endDate>0001-01-01T00:00:00</v8:endDate></Period><ChoiceFoldersAndItems>Items</ChoiceFoldersAndItems>\
<RestoreCurrentRow>false</RestoreCurrentRow><TopLevelParent xsi:nil=\"true\"/><ShowRoot>true</ShowRoot>\
<AllowRootChoice>false</AllowRootChoice><UpdateOnDataChange>Auto</UpdateOnDataChange>\
<UserSettingsGroup>СписокКомпоновщикНастроекПользовательскиеНастройки</UserSettingsGroup>\
<AllowGettingCurrentRowURL>true</AllowGettingCurrentRowURL>\
<ContextMenu name=\"СписокКонтекстноеМеню\" id=\"4\"/>\
<AutoCommandBar name=\"СписокКоманднаяПанель\" id=\"5\"><Autofill>false</Autofill></AutoCommandBar>\
<ExtendedTooltip name=\"СписокРасширеннаяПодсказка\" id=\"6\"/>\
<SearchStringAddition name=\"СписокСтрокаПоиска\" id=\"7\"><AdditionSource><Item>Список</Item><Type>SearchStringRepresentation</Type></AdditionSource>\
<ContextMenu name=\"СписокСтрокаПоискаКонтекстноеМеню\" id=\"8\"/><ExtendedTooltip name=\"СписокСтрокаПоискаРасширеннаяПодсказка\" id=\"9\"/></SearchStringAddition>\
<ViewStatusAddition name=\"СписокСостояниеПросмотра\" id=\"10\"><AdditionSource><Item>Список</Item><Type>ViewStatusRepresentation</Type></AdditionSource>\
<ContextMenu name=\"СписокСостояниеПросмотраКонтекстноеМеню\" id=\"11\"/><ExtendedTooltip name=\"СписокСостояниеПросмотраРасширеннаяПодсказка\" id=\"12\"/></ViewStatusAddition>\
<SearchControlAddition name=\"СписокУправлениеПоиском\" id=\"13\"><AdditionSource><Item>Список</Item><Type>SearchControl</Type></AdditionSource>\
<ContextMenu name=\"СписокУправлениеПоискомКонтекстноеМеню\" id=\"14\"/><ExtendedTooltip name=\"СписокУправлениеПоискомРасширеннаяПодсказка\" id=\"15\"/></SearchControlAddition>\
<ChildItems>{columns}</ChildItems></Table>"
            ));
            format!(
                "<Attribute name=\"Список\" id=\"1\"><Type><v8:Type>cfg:DynamicList</v8:Type></Type>\
<MainAttribute>true</MainAttribute><Settings xsi:type=\"DynamicList\"><ManualQuery>false</ManualQuery>\
<DynamicDataRead>true</DynamicDataRead><MainTable>{}.{}</MainTable><ListSettings>{LIST_SETTINGS}</ListSettings>\
</Settings></Attribute>",
                if g.kind == GenKind::Choice {
                    "ChartOfCharacteristicTypes"
                } else {
                    "Catalog"
                },
                text(&o.name)
            )
        }
    };
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">\
<AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"/><ChildItems>{items}</ChildItems>\
<Attributes>{attributes}</Attributes></Form>"
    ))
}
