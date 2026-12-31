use super::xml::escape;

const NAMESPACES: &str = "xmlns=\"http://v8.1c.ru/8.3/xcf/logform\" xmlns:v8=\"http://v8.1c.ru/8.1/data/core\" \
xmlns:xr=\"http://v8.1c.ru/8.3/xcf/readable\" xmlns:xs=\"http://www.w3.org/2001/XMLSchema\" \
xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\"";

const VARIANT_MODULE: &str = "6f1d2b0c-8a3e-5c47-9b12-0c12a7e5d912";
const MODULE_PROPERTY: &str = "cc423ad5-7989-4cd4-9c57-40c6bc40a53b";

pub(crate) fn variant_module_id(ext: u32) -> String {
    format!("urn:module:sysform:{VARIANT_MODULE}@property='{MODULE_PROPERTY}';ext='{ext}'")
}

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

fn report_props(kind: &str) -> String {
    format!(
        "<ReportFormType>{kind}</ReportFormType><AutoShowState>Auto</AutoShowState>\
<ReportResultViewMode>Auto</ReportResultViewMode><ViewModeApplicationOnSetReportResult>Auto</ViewModeApplicationOnSetReportResult>"
    )
}

fn report_attribute(report: &str) -> String {
    format!(
        "<Attribute name=\"Отчет\" id=\"1\"><Type><v8:Type>cfg:ReportObject.{}</v8:Type></Type>\
<MainAttribute>true</MainAttribute></Attribute>",
        text(report)
    )
}

pub(crate) fn settings_form_xml(report: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">{}\
<CustomSettingsFolder>КомпоновщикНастроекПользовательскиеНастройки</CustomSettingsFolder>\
<VerticalScroll>useIfNecessary</VerticalScroll><CommandBarLocation>Bottom</CommandBarLocation>\
<ConversationsRepresentation>DontShow</ConversationsRepresentation>\
<AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"><HorizontalAlign>Right</HorizontalAlign>\
<AppearanceMode>UsualGroup</AppearanceMode></AutoCommandBar>\
<ChildItems><UsualGroup name=\"КомпоновщикНастроекПользовательскиеНастройки\" id=\"1\">{}<Group>Vertical</Group>\
<Behavior>Auto</Behavior><Representation>None</Representation><ShowTitle>false</ShowTitle>\
<ExtendedTooltip name=\"КомпоновщикНастроекПользовательскиеНастройкиРасширеннаяПодсказка\" id=\"2\"/></UsualGroup>\
</ChildItems><Attributes>{}</Attributes></Form>",
        report_props("Settings"),
        title("Пользовательские настройки"),
        report_attribute(report),
    )
}

pub(crate) const SETTINGS_RESERVED: i32 = 2;

pub(crate) const VARIANT_RESERVED: i32 = 1216;

struct LocalPart {
    page: i32,
    off: i32,
    inaccessible: i32,
    names: [&'static str; 10],
    titles: [&'static str; 9],
    picture: &'static str,
    two_tables: bool,
}

const LOCAL_PARTS: [LocalPart; 5] = [
    LocalPart {
        page: 123,
        off: 175,
        inaccessible: 183,
        names: [
            "СтраницаПолейВыбора",
            "ЛокальныеВыбранныеПоля",
            "СтраницыПолейВыбора",
            "НастройкиВыбранныхПолей",
            "ОтключенныеНастройкиВыбранныхПолей",
            "НедоступныеНастройкиВыбранныхПолей",
            "НадписьЛокальныхВыбранныхПолей",
            "ПереходКВыбраннымПолямОтчета",
            "НадписьНедоступныхВыбранныхПолей",
            "ПереходКВыбраннымПолямОтчетаОтНедоступныхВыбранныхПолей",
        ],
        titles: [
            "Поля",
            "Текущий элемент имеет собственные настройки выбранных полей (для детальной настройки элемента)",
            "Страницы полей",
            "Страница полей",
            "Страница отключенных полей",
            "Страница недоступных полей",
            "Выбранные поля для текущего элемента будут автоматически формироваться на основании выбранных полей всего \
отчета.\nВыберите в дереве структуры элемент - отчет для редактирования его выбранных полей.\nЕсли необходимо, чтобы \
текущий элемент имел выбранные поля, отличные от выбранных полей отчета, установите флажок, расположенный над этим текстом.",
            "Нажмите здесь для перехода к выбранным полям отчета.",
            "У текущего элемента не могут быть установлены выбранные поля.\nВыберите в дереве структуры элемент - отчет для \
редактирования его выбранных полей.",
        ],
        picture: "DataCompositionSelection",
        two_tables: true,
    },
    LocalPart {
        page: 191,
        off: 243,
        inaccessible: 251,
        names: [
            "СтраницаОтбора",
            "ЛокальныйОтбор",
            "СтраницыОтбора",
            "НастройкиОтбора",
            "ОтключенныеНастройкиОтбора",
            "НедоступныеНастройкиОтбора",
            "НадписьЛокальногоОтбора",
            "ПереходКОтборуОтчета",
            "НадписьНедоступногоОтбора",
            "ПереходКОтборуОтчетаОтНедоступногоОтбора",
        ],
        titles: [
            "Отбор",
            "Текущий элемент имеет собственный отбор (для фильтрации записей, выводимых в элементе)",
            "Страницы отбора",
            "Страница полей",
            "Страница отключенного отбора",
            "Страница недоступного отбора",
            "В текущем элементе отбор не установлен.\nВыберите в дереве структуры отчет для редактирования отбора отчета в \
целом.\nЕсли необходимо, чтобы текущий элемент имел собственный отбор, установите флажок, расположенный над этим текстом.",
            "Нажмите здесь для перехода к отбору отчета.",
            "У текущего элемента не может быть установлен отбор.\nВыберите в дереве структуры отчет для редактирования отбора \
отчета в целом.",
        ],
        picture: "DataCompositionFilter",
        two_tables: true,
    },
    LocalPart {
        page: 259,
        off: 311,
        inaccessible: 319,
        names: [
            "СтраницаПорядка",
            "ЛокальныйПорядок",
            "СтраницыПорядка",
            "НастройкиПорядка",
            "ОтключенныеНастройкиПорядка",
            "НедоступныеНастройкиПорядка",
            "НадписьЛокальногоПорядка",
            "ПереходКПорядкуОтчета",
            "НадписьНедоступногоПорядка",
            "ПереходКПорядкуОтчетаОтНедоступногоПорядка",
        ],
        titles: [
            "Сортировка",
            "Текущий элемент имеет собственную сортировку (для  упорядочивания записей, выводимых в элементе)",
            "Страницы сортировки",
            "Страница сортировки",
            "Страница отключенной сортировки",
            "Страница недоступной сортировки",
            "В текущем элементе сортировка не установлена.\nВыберите в дереве структуры отчет для редактирования сортировки \
отчета в целом.\nЕсли необходимо, чтобы текущий элемент имел собственную сортировку, установите флажок, расположенный \
над этим текстом.",
            "Нажмите здесь для перехода к сортировке отчета.",
            "У текущего элемента не может быть установлена сортировка.\nВыберите в дереве структуры отчет для редактирования \
сортировки отчета в целом.",
        ],
        picture: "DataCompositionOrder",
        two_tables: true,
    },
    LocalPart {
        page: 327,
        off: 358,
        inaccessible: 366,
        names: [
            "СтраницаУсловногоОформления",
            "ЛокальноеУсловноеОформление",
            "СтраницыУсловногоОформления",
            "НастройкиУсловногоОформления",
            "ОтключенныеНастройкиУсловногоОформления",
            "НедоступныеНастройкиУсловногоОформления",
            "НадписьЛокальногоУсловногоОформления",
            "ПереходКУсловномуОформлениюОтчета",
            "НадписьНедоступногоУсловногоОформления",
            "ПереходКУсловномуОформлениюОтчетаОтНедоступногоУсловногоОформления",
        ],
        titles: [
            "Условное оформление",
            "Текущий элемент имеет собственное условное оформление (для оформления записей, выводимых в элементе)",
            "Страницы условного оформления",
            "Страница условного оформления",
            "Страница отключенного условного оформления",
            "Страница недоступного условного оформления",
            "В текущем элементе условное оформление не установлено.\nВыберите в дереве структуры отчет для редактирования \
условного оформления отчета в целом.\nЕсли необходимо, чтобы текущий элемент имел собственное условное оформление, \
установите флажок, расположенный над этим текстом.",
            "Нажмите здесь для перехода к условному оформлению отчета.",
            "У текущего элемента не может быть установлено условное оформление.\nВыберите в дереве структуры отчет для \
редактирования условного оформления отчета в целом.",
        ],
        picture: "DataCompositionConditionalAppearance",
        two_tables: false,
    },
    LocalPart {
        page: 374,
        off: 405,
        inaccessible: 413,
        names: [
            "СтраницаПараметровВывода",
            "ЛокальныеПараметрыВывода",
            "СтраницыПараметровВывода",
            "НастройкиПараметровВывода",
            "ОтключенныеНастройкиПараметровВывода",
            "НедоступныеНастройкиПараметровВывода",
            "НадписьЛокальныхПараметровВывода",
            "ПереходКПараметрамВыводаОтчета",
            "НадписьНедоступныхПараметровВывода",
            "ПереходКПараметрамВыводаОтчетаОтНедоступныхПараметровВывода",
        ],
        titles: [
            "Дополнительные настройки",
            "Текущий элемент имеет собственные дополнительные настройки",
            "Страницы дополнительных настроек",
            "Страница дополнительных настроек",
            "Страница отключенных дополнительных настроек",
            "Страница недоступных дополнительных настроек",
            "В текущем элементе дополнительные настройки не установлены.\nВыберите в дереве структуры отчет для \
редактирования дополнительных настроек отчета в целом.\nЕсли необходимо, чтобы текущий элемент имел собственные \
дополнительные настройки, установите флажок, расположенный над этим текстом.",
            "Нажмите здесь для перехода к дополнительным настройкам отчета.",
            "У текущего элемента не могут быть установлены дополнительные настройки.\nВыберите в дереве структуры отчет для \
редактирования дополнительных настроек отчета в целом.",
        ],
        picture: "DataCompositionOutputParameters",
        two_tables: false,
    },
];

fn page(
    name: &str,
    id: i32,
    caption: &str,
    group: &str,
    picture: Option<&str>,
    children: &str,
) -> String {
    let group = if group == TWO_TABLES {
        "<Group>AlwaysHorizontal</Group><ChildItemsWidth>LeftNarrowest</ChildItemsWidth>"
            .to_string()
    } else {
        format!("<Group>{group}</Group>")
    };
    let picture = picture
        .map(|p| {
            format!("<Picture><xr:Ref>StdPicture.{p}</xr:Ref><xr:LoadTransparent>true</xr:LoadTransparent></Picture>")
        })
        .unwrap_or_default();
    format!(
        "<Page name=\"{name}\" id=\"{id}\">{}{group}{picture}\
<ExtendedTooltip name=\"{name}РасширеннаяПодсказка\" id=\"{}\"/><ChildItems>{children}</ChildItems></Page>",
        title(caption),
        id + 1,
    )
}

fn pages(name: &str, id: i32, caption: &str, children: &str) -> String {
    format!(
        "<Pages name=\"{name}\" id=\"{id}\">{}<PagesRepresentation>None</PagesRepresentation>\
<ExtendedTooltip name=\"{name}РасширеннаяПодсказка\" id=\"{}\"/><ChildItems>{children}</ChildItems></Pages>",
        title(caption),
        id + 1,
    )
}

fn label(name: &str, id: i32, caption: &str, height: Option<u32>) -> String {
    let props = match height {
        Some(h) => format!(
            "<Height>{h}</Height><HorizontalStretch>true</HorizontalStretch><VerticalStretch>false</VerticalStretch>"
        ),
        None => "<Hyperlink>true</Hyperlink>".to_string(),
    };
    let events = if height.is_none() {
        "<Events><Event name=\"Click\">ПерейтиКОтчету</Event></Events>"
    } else {
        ""
    };
    format!(
        "<LabelDecoration name=\"{name}\" id=\"{id}\">{}{props}\
<ContextMenu name=\"{name}КонтекстноеМеню\" id=\"{}\"/><ExtendedTooltip name=\"{name}РасширеннаяПодсказка\" id=\"{}\"/>\
{events}</LabelDecoration>",
        title(caption),
        id + 1,
        id + 2,
    )
}

fn local_part(p: &LocalPart) -> String {
    let [
        page_n,
        switch,
        pages_n,
        on,
        off,
        inaccessible,
        off_label,
        off_link,
        in_label,
        in_link,
    ] = p.names;
    let [
        page_t,
        switch_t,
        pages_t,
        on_t,
        off_t,
        in_t,
        off_text,
        link_t,
        in_text,
    ] = p.titles;
    let check = format!(
        "<CheckBoxField name=\"{switch}\" id=\"{}\"><DataPath>{switch}</DataPath>{}<TitleLocation>Right</TitleLocation>\
<ContextMenu name=\"{switch}КонтекстноеМеню\" id=\"{}\"/><ExtendedTooltip name=\"{switch}РасширеннаяПодсказка\" id=\"{}\"/>\
<Events><Event name=\"OnChange\">{switch}ПриИзменении</Event></Events></CheckBoxField>",
        p.page + 2,
        title(switch_t),
        p.page + 3,
        p.page + 4,
    );
    let grouping = if p.two_tables {
        TWO_TABLES
    } else {
        "AlwaysHorizontal"
    };
    let on_page = page(on, p.page + 8, on_t, grouping, None, "");
    let off_page = page(
        off,
        p.off,
        off_t,
        "Vertical",
        None,
        &(label(off_label, p.off + 2, off_text, Some(3))
            + &label(off_link, p.off + 5, link_t, None)),
    );
    let in_page = page(
        inaccessible,
        p.inaccessible,
        in_t,
        "Vertical",
        None,
        &(label(in_label, p.inaccessible + 2, in_text, Some(2))
            + &label(in_link, p.inaccessible + 5, link_t, None)),
    );
    let inner = pages(
        pages_n,
        p.page + 6,
        pages_t,
        &(on_page + &off_page + &in_page),
    );
    page(
        page_n,
        p.page,
        page_t,
        "Vertical",
        Some(p.picture),
        &(check + &inner),
    )
}

const TWO_TABLES: &str = "two tables";

pub(crate) fn variant_form_xml(report: &str) -> String {
    let group_fields = page(
        "СтраницаПолейГруппировки",
        70,
        "Группируемые поля",
        "Vertical",
        Some("DataCompositionGroupFields"),
        &pages(
            "СтраницыПолейГруппировки",
            72,
            "Страницы группируемых полей",
            &(page(
                "НастройкиПолейГруппировки",
                74,
                "Страница группируемых полей",
                TWO_TABLES,
                None,
                "",
            ) + &page(
                "НедоступныеНастройкиПолейГруппировки",
                118,
                "Страница недоступных группируемых полей",
                "Vertical",
                None,
                &label(
                    "НадписьНедоступныхПолейГруппировки",
                    120,
                    "Текущий элемент не может содержать поля группировки.\nВыберите в дереве структуры группировку, \
для которой требуется просмотреть или изменить состав полей группировки.",
                    Some(2),
                ),
            )),
        ),
    );
    let mut children = page(
        "СтраницаПараметровДанных",
        24,
        "Параметры",
        "Vertical",
        Some("DataCompositionDataParameters"),
        "",
    );
    children.push_str(&page(
        "СтраницаПользовательскихПолей",
        47,
        "Пользовательские поля",
        "AlwaysHorizontal",
        Some("DataCompositionUserFields"),
        "",
    ));
    children.push_str(&group_fields);
    for p in &LOCAL_PARTS {
        children.push_str(&local_part(p));
    }
    let settings = format!(
        "<Pages name=\"СтраницыНастроек\" id=\"22\">{}<ExtendedTooltip name=\"СтраницыНастроекРасширеннаяПодсказка\" id=\"23\"/>\
<ChildItems>{children}</ChildItems></Pages>",
        title("Группа настроек"),
    );
    let mut attributes = report_attribute(report);
    for (k, p) in LOCAL_PARTS.iter().enumerate() {
        attributes.push_str(&format!(
            "<Attribute name=\"{}\" id=\"{}\"><Type><v8:Type>xs:boolean</v8:Type></Type></Attribute>",
            p.names[1],
            k + 2
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Form {NAMESPACES} version=\"2.21\">{}\
<CommandBarLocation>Bottom</CommandBarLocation><ConversationsRepresentation>DontShow</ConversationsRepresentation>\
<CollapseItemsByImportanceVariant>DontUse</CollapseItemsByImportanceVariant>\
<AutoCommandBar name=\"ФормаКоманднаяПанель\" id=\"-1\"><HorizontalAlign>Right</HorizontalAlign></AutoCommandBar>\
<Events><Event name=\"OnCreateAtServer\">ПриСозданииНаСервере</Event></Events>\
<ChildItems>{settings}</ChildItems><Attributes>{attributes}</Attributes></Form>",
        report_props("Variant"),
    )
}

pub(crate) const PARAMS: &[&str] = &[
    "Вариант",
    "ИсточникДоступныхНастроек",
    "КлючВарианта",
    "КлючПользовательскихНастроек",
    "ПользовательскиеНастройки",
    "ПредставлениеВарианта",
    "ПредставлениеПользовательскихНастроек",
];

fn standalone(val: roxmltree::Node, text: &str) -> String {
    let raw = &text[val.range()];
    let head_end = raw.find('>').unwrap_or(raw.len());
    let head = &raw[..head_end];
    let mut decls = String::new();
    for ns in val.namespaces() {
        let decl = match ns.name() {
            Some(p) => format!("xmlns:{p}="),
            None => "xmlns=".to_string(),
        };
        if !head.contains(&decl) {
            decls.push(' ');
            decls.push_str(&decl);
            decls.push('"');
            escape(ns.uri(), &mut decls);
            decls.push('"');
        }
    }
    let name_end = raw[1..]
        .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
        .map_or(raw.len(), |i| i + 1);
    format!("{}{decls}{}", &raw[..name_end], &raw[name_end..])
}

pub(crate) struct Opening {
    pub(crate) variant: Option<String>,
    pub(crate) user: Option<String>,
    pub(crate) key: String,
    pub(crate) presentation: String,
}

fn kid<'a, 'i>(n: roxmltree::Node<'a, 'i>, name: &str) -> Option<roxmltree::Node<'a, 'i>> {
    n.children()
        .find(|c| c.is_element() && c.tag_name().name() == name)
}

pub(crate) fn opening(body: &[u8]) -> Result<Opening, super::query::QueryError> {
    opening_of(body, false)
}

pub(crate) fn opening_of(body: &[u8], own: bool) -> Result<Opening, super::query::QueryError> {
    let refuse = |w: String| super::query::QueryError::Unobserved(w);
    let text = std::str::from_utf8(body)
        .map_err(|_| super::query::QueryError::Request("query: not UTF-8".into()))?
        .trim_start_matches('\u{feff}');
    let doc = xml_tree::parse(text)
        .map_err(|e| super::query::QueryError::Request(format!("query: {e}")))?;
    let mut out = Opening {
        variant: None,
        user: None,
        key: String::new(),
        presentation: String::new(),
    };
    let Some(prms) = kid(doc.root_element(), "prms") else {
        return Ok(out);
    };
    for p in prms.children().filter(|c| c.is_element()) {
        let name = kid(p, "name").and_then(|n| n.text()).unwrap_or("");
        let Some(val) = kid(p, "val") else {
            return Err(refuse(format!("the parameter {name} without a value")));
        };
        let nil =
            val.attribute(("http://www.w3.org/2001/XMLSchema-instance", "nil")) == Some("true");
        let ty = val
            .attribute(("http://www.w3.org/2001/XMLSchema-instance", "type"))
            .unwrap_or("");
        let local = ty.rsplit(':').next().unwrap_or("");
        match name {
            "Вариант" if local == "Settings" => out.variant = Some(standalone(val, text)),
            "ПользовательскиеНастройки" if local == "UserSettings" => {
                out.user = Some(standalone(val, text));
            }
            "ИсточникДоступныхНастроек"
                if local == "AvailableSettingsSource"
                    && val.attribute("behaviour") == Some("0")
                    && kid(val, "sourceID")
                        .is_some_and(|s| s.children().filter(|c| c.is_element()).count() == 2) => {}
            "КлючВарианта" if !nil => out.key = val.text().unwrap_or("").to_string(),
            "ПредставлениеВарианта" if !nil => {
                out.presentation = val.text().unwrap_or("").to_string();
            }
            "КлючПользовательскихНастроек" | "ПредставлениеПользовательскихНастроек" if own =>
                {}
            "КлючПользовательскихНастроек" if nil => {}
            "ПредставлениеПользовательскихНастроек" if val.text().is_none_or(str::is_empty) =>
                {}
            _ if own && !PARAMS.contains(&name) => {}
            _ => {
                return Err(refuse(format!(
                    "the parameter {name} of the settings or the variant form of a report as given"
                )));
            }
        }
    }
    Ok(out)
}

pub(crate) fn window_opener(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body)
        .ok()?
        .trim_start_matches('\u{feff}');
    if !text.contains("AvailableSettingsSource") {
        return None;
    }
    let doc = xml_tree::parse(text).ok()?;
    let root = doc.root_element();
    let named = |tag: &str| kid(root, tag).and_then(|n| n.text()).map(str::trim);
    let window = named("id")
        .is_some_and(|i| i.starts_with("urn:form:md:9:") || i.starts_with("urn:form:md:12:"))
        || named("key")
            .and_then(|k| k.rsplit('.').next())
            .is_some_and(|w| {
                matches!(
                    w,
                    "ФормаНастроек" | "ФормаВарианта" | "SettingsForm" | "VariantForm"
                )
            });
    if !window {
        return None;
    }
    let prms = kid(root, "prms")?;
    let source = prms
        .children()
        .filter(|p| kid(*p, "name").and_then(|n| n.text()) == Some("ИсточникДоступныхНастроек"))
        .find_map(|p| kid(kid(p, "val")?, "sourceID"))?;
    source
        .children()
        .filter(|c| c.is_element())
        .nth(1)
        .and_then(|c| c.text())
        .map(|t| t.trim().to_lowercase())
}

pub(crate) fn user_items(
    cfg: &md_model::Configuration,
    o: &Opening,
    schema: &[u8],
) -> Result<Vec<super::dcs::UserItem>, super::query::QueryError> {
    use super::dcs::{Part, UserItem};
    let refuse = |w: String| super::query::QueryError::Unobserved(w);
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let (Some(user), Some(variant)) = (&o.user, &o.variant) else {
        return Err(refuse(
            "the settings form of a report without its settings or its user settings".into(),
        ));
    };
    fn parse(t: &str) -> Result<roxmltree::Document<'_>, super::query::QueryError> {
        xml_tree::parse(t).map_err(|e| super::query::QueryError::Request(format!("query: {e}")))
    }
    fn text<'a>(n: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
        kid(n, name).and_then(|c| c.text()).unwrap_or("")
    }
    let user = parse(user)?;
    let variant = parse(variant)?;
    let local = |n: roxmltree::Node| {
        n.attribute((XSI, "type"))
            .unwrap_or("")
            .rsplit(':')
            .next()
            .unwrap_or("")
            .to_string()
    };
    let own = |id: &str| {
        variant
            .descendants()
            .find(|n| {
                n.is_element() && n.tag_name().name() == "userSettingID" && n.text() == Some(id)
            })
            .and_then(|n| n.parent())
    };
    let mut items = Vec::new();
    for item in user.root_element().children().filter(|c| c.is_element()) {
        let kind = local(item);
        let id = text(item, "userSettingID");
        let mine = own(id);
        let presentation = mine
            .and_then(|m| kid(m, "userSettingPresentation"))
            .map(|p| {
                p.descendants()
                    .find(|c| c.tag_name().name() == "content")
                    .and_then(|c| c.text())
                    .or_else(|| p.text())
                    .unwrap_or("")
                    .to_string()
            });
        if presentation.is_some()
            && !matches!(
                kind.as_str(),
                "FilterItemComparison"
                    | "SettingsParameterValue"
                    | "StructureItemGroup"
                    | "SettingStructure"
            )
        {
            return Err(refuse(format!(
                "the settings form of a report with a presentation of the user setting {kind}"
            )));
        }
        items.push(match kind.as_str() {
            "SettingsParameterValue" => {
                let name = text(item, "parameter");
                let p = super::report_cd::parameter_info(schema, name)?.ok_or_else(|| {
                    refuse(format!(
                        "the user setting of the parameter {name} not in the schema"
                    ))
                })?;
                let beginning = kid(item, "value")
                    .and_then(|v| v.attribute((XSI, "type")))
                    .is_some_and(|t| t.rsplit(':').next() == Some("StandardBeginningDate"));
                UserItem {
                    part: Part::Parameter {
                        always: p.always,
                        mark: p.mark,
                        beginning,
                    },
                    title: presentation.clone().unwrap_or(p.title),
                    choice: String::new(),
                }
            }
            "FilterItemComparison" => {
                let left = mine.map(|m| text(m, "left")).unwrap_or("");
                let (title, choice) = super::report_fields::filter_field(cfg, schema, left)?
                    .ok_or_else(|| {
                        refuse(format!(
                            "the user setting of the filter of the field {left}"
                        ))
                    })?;
                UserItem {
                    part: Part::Comparison,
                    title: presentation.unwrap_or(title),
                    choice: choice.unwrap_or_default(),
                }
            }
            "Selection" => UserItem::of(Part::Selection),
            "SettingStructure" => {
                let of_table = |tag: &str| {
                    variant.descendants().any(|n| {
                        n.is_element() && n.tag_name().name() == tag && n.text() == Some(id)
                    })
                };
                let key = if of_table("rowsUserSettingID") {
                    "dcscore:IDS_PRESENTATION_ROWS"
                } else if of_table("columnsUserSettingID") {
                    "dcscore:IDS_PRESENTATION_COLUMNS"
                } else {
                    return Err(refuse(
                        "the settings form of a report with a structure other than of a table"
                            .into(),
                    ));
                };
                UserItem {
                    part: Part::Structure,
                    title: presentation.unwrap_or_else(|| {
                        super::hippo::platform_text(key).unwrap_or(key).to_string()
                    }),
                    choice: String::new(),
                }
            }
            "Filter" => UserItem::of(Part::Filter),
            "Order" => UserItem::of(Part::Order),
            "ConditionalAppearance" => UserItem::of(Part::Appearance),
            "StructureItemGroup" if item.children().filter(|c| c.is_element()).count() == 1 => {
                match presentation {
                    Some(title) => UserItem {
                        part: Part::GroupUse,
                        title,
                        choice: String::new(),
                    },
                    None => UserItem::of(Part::None),
                }
            }
            _ => {
                return Err(refuse(format!(
                    "the settings form of a report with the user setting {kind}"
                )));
            }
        });
    }
    Ok(items)
}

pub(crate) fn apply(
    ex: &mut bsl_vm::Execution,
    report: &bsl_vm::Value,
    o: &Opening,
) -> Result<(), super::query::QueryError> {
    let failed = |e: bsl_vm::Exception| {
        super::query::QueryError::Unobserved(format!(
            "the settings given to the form of a report: {}",
            super::exc_text(&e)
        ))
    };
    let composer = ex
        .get_member(report, "КомпоновщикНастроек")
        .map_err(failed)?;
    if let Some(v) = &o.variant {
        let settings = match dcs_objects::settings_from_xml(ex, v.as_bytes()) {
            Ok(s) => s,
            Err(e) => return Err(failed(ex.call_error(e))),
        };
        ex.call_method(
            &composer,
            "ЗагрузитьНастройки",
            &mut [bsl_vm::Arg::Val(settings)],
            false,
        )
        .map_err(failed)?;
    }
    if let Some(u) = &o.user
        && let Err(e) = dcs_objects::apply_user_settings_xml(ex, &composer, u)
    {
        return Err(failed(ex.call_error(e)));
    }
    Ok(())
}

const VARIANT_CLIENT_MODULE: &str = "\u{feff}&НаКлиенте\r\n\
Процедура НеРеализовано(Что)\r\n\
\tВызватьИсключение \"Не реализовано в реплике: \" + Что;\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ЛокальныеВыбранныеПоляПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"собственные выбранные поля элемента структуры\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ЛокальныйОтборПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"собственный отбор элемента структуры\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ЛокальныйПорядокПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"собственная сортировка элемента структуры\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ЛокальноеУсловноеОформлениеПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"собственное условное оформление элемента структуры\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ЛокальныеПараметрыВыводаПриИзменении(Элемент)\r\n\
\tНеРеализовано(\"собственные дополнительные настройки элемента структуры\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура ПерейтиКОтчету(Элемент)\r\n\
\tНеРеализовано(\"переход к настройкам отчета\");\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура КомпоновщикНастроекНастройкиПриАктивизацииСтроки(Элемент)\r\n\
КонецПроцедуры\r\n\
\r\n\
&НаКлиенте\r\n\
Процедура КомпоновщикНастроекНастройкиПриАктивизацииПоля(Элемент)\r\n\
КонецПроцедуры\r\n";

const MODULE_WOC: &str = "\u{feff}\r\n";

pub(crate) fn module_src(id: &str) -> Option<Vec<u8>> {
    let base = id.split(";version=").next().unwrap_or(id);
    if base == variant_module_id(3) {
        Some(VARIANT_CLIENT_MODULE.as_bytes().to_vec())
    } else if base == variant_module_id(4) {
        Some(MODULE_WOC.as_bytes().to_vec())
    } else {
        None
    }
}
