pub(crate) enum Init {
    Bool(bool),
    Str(&'static str),
    Undef,
    Num(i64),
    Field,
    Param,
    Enum(&'static str, &'static str),
    Child(&'static str),
    Structure,
    Types,
    Flag(bool),
}

pub(crate) struct Prop {
    pub en: &'static str,
    pub init: Init,
}

#[derive(Clone, Copy)]
pub(crate) enum Preset {
    Num(i64),
    Str(&'static str),
    Bool(bool),
    Unknown,
}

#[derive(Clone, Copy)]
pub(crate) struct Items {
    pub elems: &'static [&'static str],
    pub default: Option<&'static str>,
}

pub(crate) struct Spec {
    pub key: &'static str,
    pub id: &'static str,
    pub props: &'static [Prop],
    pub items: Option<Items>,
    pub element: bool,
    pub methods: &'static [&'static str],
    pub predefined: &'static [&'static str],
    pub presets: &'static [Preset],
    pub preset_item: &'static str,
    pub find: Option<&'static str>,
}

const fn p(en: &'static str, init: Init) -> Prop {
    Prop { en, init }
}

const VIEW: &str = "DataCompositionSettingsItemViewMode";
const USE: &str = "DataCompositionConditionalAppearanceUse";

const fn coll(
    id: &'static str,
    elems: &'static [&'static str],
    default: Option<&'static str>,
) -> Spec {
    Spec {
        key: id,
        id,
        props: &[],
        items: Some(Items { elems, default }),
        element: false,
        methods: &[],
        predefined: &[],
        presets: &[],
        preset_item: "",
        find: None,
    }
}

const fn obj(id: &'static str, props: &'static [Prop]) -> Spec {
    Spec {
        key: id,
        id,
        props,
        items: None,
        element: false,
        methods: &[],
        predefined: &[],
        presets: &[],
        preset_item: "",
        find: None,
    }
}

const fn elem(id: &'static str, props: &'static [Prop]) -> Spec {
    Spec {
        key: id,
        id,
        props,
        items: None,
        element: true,
        methods: &[],
        predefined: &[],
        presets: &[],
        preset_item: "",
        find: None,
    }
}

pub(crate) const NAMED_ITEMS: &[&str] = &[
    "DataCompositionSchemaParameters",
    "DataCompositionSchemaDataSets",
    "DataCompositionSchemaDataSources",
    "DataCompositionSettingsVariants",
];

pub(crate) const STRING_ONLY: &[&str] = &[
    "DataCompositionSchemaDataSetFieldFolder",
    "DataCompositionSchemaNestedDataSet",
    "DataCompositionSchemaDataSource",
    "DataCompositionSchemaDataSetQuery",
    "DataCompositionSchemaDataSetObject",
    "DataCompositionSchemaDataSetUnion",
    "DataCompositionSchemaDataSetField",
    "DataCompositionSchemaCalculatedField",
    "DataCompositionSchemaTotalField",
    "DataCompositionSchemaParameter",
    "DataCompositionSettingsVariant",
];

pub(crate) const CONSTRUCTIBLE: &[&str] = &[
    "DataCompositionSettings",
    "DataCompositionSettingsComposer",
    "DataCompositionSchema",
];

const PARAM_METHODS: &[&str] = &["SetParameterValue", "FindParameterValue"];

const FILTER_ELEMS: &[&str] = &[
    "DataCompositionFilterItem",
    "DataCompositionFilterItemGroup",
];

pub(crate) const APPEARANCE_PARAMS: &[&str] = &[
    "ЦветФона",
    "ЦветТекста",
    "ЦветВДиаграмме",
    "ЦветГраницы",
    "СтильГраницы",
    "Шрифт",
    "Отступ",
    "АвтоОтступ",
    "ГоризонтальноеПоложение",
    "ВертикальноеПоложение",
    "Размещение",
    "ОриентацияТекста",
    "Формат",
    "ВыделятьОтрицательные",
    "ОтметкаНезаполненного",
    "МинимальнаяШирина",
    "МаксимальнаяШирина",
    "РастягиватьПоГоризонтали",
    "ВесовойКоэффициентШирины",
    "МинимальнаяВысота",
    "МаксимальнаяВысота",
    "Текст",
    "Видимость",
    "Доступность",
    "ТолькоПросмотр",
    "Отображать",
    "ОтображатьГрафическоеПредставлениеДанныхВЛегендеДиаграммы",
    "ОтображатьГрафическоеПредставлениеДанныхВДиаграмме",
    "ЛинииТрендаВДиаграмме",
    "ЛинияВДиаграмме",
    "МаркерВДиаграмме",
    "ИндикаторВДиаграмме",
    "ИнформационнаяЛинияВДиаграмме",
    "ИнформационныйИнтервалВДиаграмме",
    "ВыводитьКартинку",
    "РазмерКартинки",
    "ПоложениеТекстаОтносительноКартинки",
    "ВертикальноеПоложениеКартинки",
    "ГоризонтальноеПоложениеКартинки",
    "ТипГрафическогоПредставленияВДиаграмме",
    "ТипНакопленияВДиаграмме",
    "ИспользуемаяОсьЗначенийВДиаграмме",
    "Картинка",
    "РазделительМножественныхЗначений",
    "ОтступСлева",
    "ОтступСправа",
    "ОтступСверху",
    "ОтступСнизу",
    "ТипОтметки",
    "ЦветОтметки",
    "РежимПодсветки",
    "НаправлениеСортировки",
];
const PN: Preset = Preset::Num(0);
const PS: Preset = Preset::Str("");
const PT: Preset = Preset::Bool(true);
const PF: Preset = Preset::Bool(false);
const PU: Preset = Preset::Unknown;

pub(crate) const FIELD_APPEARANCE_PRESETS: &[Preset] = &[
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    PN,
    PN,
    PU,
    PU,
    PU,
    PN,
    PS,
    PF,
    PF,
    PN,
    PN,
    PF,
    PN,
    PN,
    PN,
    PS,
    PT,
    PT,
    PF,
    PT,
    PU,
    PU,
    PU,
    PU,
    PU,
    PF,
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    PU,
    Preset::Str(", "),
    PN,
    PN,
    PN,
    PN,
    PU,
    PU,
    PU,
    PU,
];

pub(crate) const EDIT_PARAMS: &[&str] = &[
    "Маска",
    "СвязиПараметровВыбора",
    "ПараметрыВыбора",
    "СвязьПоТипу",
    "ФормаВыбора",
    "ФорматРедактирования",
    "БыстрыйВыбор",
    "ВыборГруппИЭлементов",
];
pub(crate) const EDIT_PRESETS: &[Preset] = &[PS, PU, PU, PU, PS, PS, PF, PU];

pub(crate) const OUTPUT_PARAMS: &[&str] = &[
    "МакетОформления",
    "РасположениеИтогов",
    "РасположениеПолейГруппировки",
    "РасположениеГруппировки",
    "РасположениеРеквизитов",
    "РасположениеРесурсов",
    "ГоризонтальноеРасположениеОбщихИтогов",
    "ВертикальноеРасположениеОбщихИтогов",
    "ТипЗаголовкаПолей",
    "ТипДиаграммы",
    "ВыводитьЗаголовок",
    "Заголовок",
    "ВыводитьПараметрыДанных",
    "ВыводитьОтбор",
    "АвтоПозицияРесурсов",
    "ФиксацияСлева",
    "ФиксацияСверху",
    "ТребуемаяАктуальностьДанных",
    "ТребуемоеВремяАктуальностиДанных",
    "ВыводитьАктуальностьДанных",
    "ВыводитьКопиюБазыДанных",
    "ИспользованиеКопийБазыДанных",
    "ИспользуемыеКопииБазыДанных",
    "ПлотностьСохраняемыхКартинок",
    "ВыводитьСортировку",
    "АвтоКомпоновкаРезультатаПриОткрытии",
    "АвтоКомпоновкаРезультатаПриИзмененииНастроек",
];

pub(crate) const CHART_OUTPUT_PARAMS: &[&str] = &["ТипДиаграммы", "ВыводитьЗаголовок", "Заголовок"];
pub(crate) const CHART_GROUP_OUTPUT_PARAMS: &[&str] = &["КоличествоЗаписей", "ПроцентЗаписей"];

pub(crate) const TABLE_OUTPUT_PARAMS: &[&str] = &[
    "МакетОформления",
    "РасположениеИтогов",
    "РасположениеПолейГруппировки",
    "РасположениеГруппировки",
    "РасположениеРеквизитов",
    "РасположениеРесурсов",
    "ГоризонтальноеРасположениеОбщихИтогов",
    "ВертикальноеРасположениеОбщихИтогов",
    "ТипЗаголовкаПолей",
    "ВыводитьЗаголовок",
    "Заголовок",
    "АвтоПозицияРесурсов",
    "ВыводитьСортировку",
];
pub(crate) const TABLE_GROUP_OUTPUT_PARAMS: &[&str] = &[
    "МакетОформления",
    "КоличествоЗаписей",
    "ПроцентЗаписей",
    "РасположениеИтогов",
    "РасположениеПолейГруппировки",
    "РасположениеГруппировки",
    "РасположениеРеквизитов",
    "РасположениеРесурсов",
    "РасположениеОбщихИтогов",
    "ТипЗаголовкаПолей",
    "ВыводитьЗаголовок",
    "Заголовок",
    "ВыводитьОтбор",
    "АвтоПозицияРесурсов",
    "ВариантИспользованияГруппировки",
    "ВыводитьСортировку",
];

static SPECS: &[Spec] = &[
    obj(
        "DataCompositionSettings",
        &[
            p("Selection", Init::Child("DataCompositionSelectedFields")),
            p("Filter", Init::Child("DataCompositionFilter")),
            p("Order", Init::Child("DataCompositionOrder")),
            p(
                "DataParameters",
                Init::Child("DataCompositionDataParameterValues"),
            ),
            p(
                "OutputParameters",
                Init::Child("DataCompositionOutputParameterValues"),
            ),
            p(
                "ConditionalAppearance",
                Init::Child("DataCompositionConditionalAppearance"),
            ),
            p(
                "Structure",
                Init::Child("DataCompositionSettingStructureItemCollection"),
            ),
            p("AdditionalProperties", Init::Structure),
            p("Parent", Init::Undef),
            p(
                "SelectionAvailableFields",
                Init::Child("DataCompositionAvailableFields"),
            ),
            p(
                "FilterAvailableFields",
                Init::Child("DataCompositionAvailableFields"),
            ),
            p(
                "OrderAvailableFields",
                Init::Child("DataCompositionAvailableFields"),
            ),
            p(
                "GroupAvailableFields",
                Init::Child("DataCompositionAvailableFields"),
            ),
        ],
    ),
    Spec {
        methods: &["FindField"],
        ..obj(
            "DataCompositionAvailableFields",
            &[p(
                "Items",
                Init::Child("DataCompositionAvailableFieldCollection"),
            )],
        )
    },
    coll("DataCompositionAvailableFieldCollection", &[], None),
    obj(
        "DataCompositionTypeLink",
        &[p("Field", Init::Field), p("LinkItem", Init::Num(0))],
    ),
    coll("DataCompositionChoiceParameters", &[], None),
    coll("DataCompositionChoiceParameterLinks", &[], None),
    obj(
        "DataCompositionFilter",
        &[
            p("Items", Init::Child("DataCompositionFilterItemCollection")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    coll("DataCompositionFilterItemCollection", FILTER_ELEMS, None),
    elem(
        "DataCompositionFilterItem",
        &[
            p("Use", Init::Bool(true)),
            p("LeftValue", Init::Undef),
            p(
                "ComparisonType",
                Init::Enum("DataCompositionComparisonType", "Equal"),
            ),
            p("RightValue", Init::Undef),
            p("Presentation", Init::Str("")),
            p(
                "Application",
                Init::Enum("DataCompositionFilterApplicationType", "Items"),
            ),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    elem(
        "DataCompositionFilterItemGroup",
        &[
            p("Use", Init::Bool(true)),
            p(
                "GroupType",
                Init::Enum("DataCompositionFilterItemsGroupType", "AndGroup"),
            ),
            p("Items", Init::Child("DataCompositionFilterItemCollection")),
            p("Presentation", Init::Str("")),
            p(
                "Application",
                Init::Enum("DataCompositionFilterApplicationType", "Items"),
            ),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    obj(
        "DataCompositionOrder",
        &[
            p("Items", Init::Child("DataCompositionOrderItemCollection")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    coll(
        "DataCompositionOrderItemCollection",
        &["DataCompositionOrderItem", "DataCompositionAutoOrderItem"],
        None,
    ),
    elem(
        "DataCompositionOrderItem",
        &[
            p("Use", Init::Bool(true)),
            p("Field", Init::Field),
            p(
                "OrderType",
                Init::Enum("DataCompositionSortDirection", "Asc"),
            ),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    elem(
        "DataCompositionAutoOrderItem",
        &[p("Use", Init::Bool(true))],
    ),
    obj(
        "DataCompositionSelectedFields",
        &[
            p(
                "Items",
                Init::Child("DataCompositionSelectedFieldCollection"),
            ),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    coll(
        "DataCompositionSelectedFieldCollection",
        &[
            "DataCompositionSelectedField",
            "DataCompositionSelectedFieldGroup",
            "DataCompositionAutoSelectedField",
        ],
        None,
    ),
    elem(
        "DataCompositionSelectedField",
        &[
            p("Use", Init::Bool(true)),
            p("Field", Init::Field),
            p("Title", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    elem(
        "DataCompositionSelectedFieldGroup",
        &[
            p("Use", Init::Bool(true)),
            p("Field", Init::Field),
            p("Title", Init::Str("")),
            p(
                "Items",
                Init::Child("DataCompositionSelectedFieldCollection"),
            ),
            p(
                "Placement",
                Init::Enum("DataCompositionFieldPlacement", "Auto"),
            ),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    elem(
        "DataCompositionAutoSelectedField",
        &[p("Use", Init::Bool(true))],
    ),
    Spec {
        methods: PARAM_METHODS,
        ..obj(
            "DataCompositionDataParameterValues",
            &[p(
                "Items",
                Init::Child("DataCompositionParameterValueCollection"),
            )],
        )
    },
    coll(
        "DataCompositionParameterValueCollection",
        &[
            "DataCompositionSettingsParameterValue",
            "DataCompositionParameterValue",
        ],
        Some("DataCompositionSettingsParameterValue"),
    ),
    elem(
        "DataCompositionSettingsParameterValue",
        &[
            p("Parameter", Init::Param),
            p("Value", Init::Undef),
            p("Use", Init::Bool(false)),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    elem(
        "DataCompositionParameterValue",
        &[
            p("Parameter", Init::Param),
            p("Value", Init::Undef),
            p("Use", Init::Bool(false)),
        ],
    ),
    Spec {
        methods: PARAM_METHODS,
        predefined: OUTPUT_PARAMS,
        ..obj(
            "DataCompositionOutputParameterValues",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    Spec {
        key: "AppearanceValueCollection",
        ..coll(
            "DataCompositionParameterValueCollection",
            &["DataCompositionParameterValue"],
            Some("DataCompositionParameterValue"),
        )
    },
    obj(
        "DataCompositionConditionalAppearance",
        &[
            p(
                "Items",
                Init::Child("DataCompositionConditionalAppearanceItemCollection"),
            ),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    coll(
        "DataCompositionConditionalAppearanceItemCollection",
        &["DataCompositionConditionalAppearanceItem"],
        Some("DataCompositionConditionalAppearanceItem"),
    ),
    elem(
        "DataCompositionConditionalAppearanceItem",
        &[
            p("Use", Init::Bool(true)),
            p("Fields", Init::Child("DataCompositionAppearanceFields")),
            p("Filter", Init::Child("DataCompositionFilter")),
            p("Appearance", Init::Child("DataCompositionAppearance")),
            p("Presentation", Init::Str("")),
            p("UseInGroup", Init::Enum(USE, "Use")),
            p("UseInHierarchicalGroup", Init::Enum(USE, "Use")),
            p("UseInOverall", Init::Enum(USE, "Use")),
            p("UseInFieldsHeader", Init::Enum(USE, "Use")),
            p("UseInHeader", Init::Enum(USE, "Use")),
            p("UseInParameters", Init::Enum(USE, "Use")),
            p("UseInFilter", Init::Enum(USE, "Use")),
            p("UseInOverallHeader", Init::Enum(USE, "Use")),
            p("UseInResourceFieldsHeader", Init::Enum(USE, "Use")),
            p("UseInOverallResourceFieldsHeader", Init::Enum(USE, "Use")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    obj(
        "DataCompositionAppearanceFields",
        &[p(
            "Items",
            Init::Child("DataCompositionAppearanceFieldCollection"),
        )],
    ),
    coll(
        "DataCompositionAppearanceFieldCollection",
        &["DataCompositionAppearanceField"],
        Some("DataCompositionAppearanceField"),
    ),
    elem(
        "DataCompositionAppearanceField",
        &[p("Use", Init::Bool(true)), p("Field", Init::Field)],
    ),
    Spec {
        methods: PARAM_METHODS,
        predefined: APPEARANCE_PARAMS,
        ..obj(
            "DataCompositionAppearance",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    Spec {
        props: &[
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
        ..coll(
            "DataCompositionSettingStructureItemCollection",
            &[
                "DataCompositionGroup",
                "DataCompositionChart",
                "DataCompositionTable",
            ],
            None,
        )
    },
    elem(
        "DataCompositionTable",
        &[
            p("Use", Init::Bool(true)),
            p("Name", Init::Str("")),
            p("ID", Init::Str("")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
            p(
                "Columns",
                Init::Child("DataCompositionTableStructureItemCollection"),
            ),
            p(
                "Rows",
                Init::Child("DataCompositionTableStructureItemCollection"),
            ),
            p("Selection", Init::Child("DataCompositionSelectedFields")),
            p(
                "ConditionalAppearance",
                Init::Child("DataCompositionConditionalAppearance"),
            ),
            p(
                "OutputParameters",
                Init::Child("DataCompositionTableOutputParameterValues"),
            ),
        ],
    ),
    Spec {
        props: &[
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
        ..coll(
            "DataCompositionTableStructureItemCollection",
            &["DataCompositionTableGroup"],
            Some("DataCompositionTableGroup"),
        )
    },
    elem(
        "DataCompositionTableGroup",
        &[
            p("Use", Init::Bool(true)),
            p("Name", Init::Str("")),
            p("ID", Init::Str("")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
            p(
                "State",
                Init::Enum("DataCompositionSettingsItemState", "Enabled"),
            ),
            p("GroupFields", Init::Child("DataCompositionGroupFields")),
            p("Filter", Init::Child("DataCompositionFilter")),
            p("Order", Init::Child("DataCompositionOrder")),
            p("Selection", Init::Child("DataCompositionSelectedFields")),
            p(
                "ConditionalAppearance",
                Init::Child("DataCompositionConditionalAppearance"),
            ),
            p(
                "OutputParameters",
                Init::Child("DataCompositionTableGroupOutputParameterValues"),
            ),
            p(
                "Structure",
                Init::Child("DataCompositionTableStructureItemCollection"),
            ),
        ],
    ),
    Spec {
        methods: PARAM_METHODS,
        predefined: TABLE_OUTPUT_PARAMS,
        ..obj(
            "DataCompositionTableOutputParameterValues",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    Spec {
        methods: PARAM_METHODS,
        predefined: TABLE_GROUP_OUTPUT_PARAMS,
        ..obj(
            "DataCompositionTableGroupOutputParameterValues",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    elem(
        "DataCompositionGroup",
        &[
            p("Use", Init::Bool(true)),
            p("Name", Init::Str("")),
            p("GroupFields", Init::Child("DataCompositionGroupFields")),
            p("Selection", Init::Child("DataCompositionSelectedFields")),
            p("Filter", Init::Child("DataCompositionFilter")),
            p("Order", Init::Child("DataCompositionOrder")),
            p(
                "ConditionalAppearance",
                Init::Child("DataCompositionConditionalAppearance"),
            ),
            p(
                "OutputParameters",
                Init::Child("DataCompositionOutputParameterValues"),
            ),
            p(
                "Structure",
                Init::Child("DataCompositionSettingStructureItemCollection"),
            ),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
    ),
    obj(
        "DataCompositionGroupFields",
        &[p(
            "Items",
            Init::Child("DataCompositionGroupFieldCollection"),
        )],
    ),
    coll(
        "DataCompositionGroupFieldCollection",
        &["DataCompositionGroupField", "DataCompositionAutoGroupField"],
        None,
    ),
    elem(
        "DataCompositionGroupField",
        &[
            p("Use", Init::Bool(true)),
            p("Field", Init::Field),
            p("GroupType", Init::Enum("DataCompositionGroupType", "Items")),
            p(
                "AdditionType",
                Init::Enum("DataCompositionPeriodAdditionType", "None"),
            ),
            p("BeginOfPeriod", Init::Undef),
            p("EndOfPeriod", Init::Undef),
        ],
    ),
    elem(
        "DataCompositionAutoGroupField",
        &[p("Use", Init::Bool(true))],
    ),
    elem(
        "DataCompositionChart",
        &[
            p("Use", Init::Bool(true)),
            p("Name", Init::Str("")),
            p("ID", Init::Str("")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
            p(
                "Points",
                Init::Child("DataCompositionChartStructureItemCollection"),
            ),
            p(
                "Series",
                Init::Child("DataCompositionChartStructureItemCollection"),
            ),
            p("Selection", Init::Child("DataCompositionSelectedFields")),
            p(
                "ConditionalAppearance",
                Init::Child("DataCompositionConditionalAppearance"),
            ),
            p(
                "OutputParameters",
                Init::Child("DataCompositionChartOutputParameterValues"),
            ),
        ],
    ),
    Spec {
        props: &[
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
        ],
        ..coll(
            "DataCompositionChartStructureItemCollection",
            &["DataCompositionChartGroup"],
            Some("DataCompositionChartGroup"),
        )
    },
    elem(
        "DataCompositionChartGroup",
        &[
            p("Use", Init::Bool(true)),
            p("Name", Init::Str("")),
            p("ID", Init::Str("")),
            p("UserSettingID", Init::Str("")),
            p("UserSettingPresentation", Init::Str("")),
            p("ViewMode", Init::Enum(VIEW, "QuickAccess")),
            p(
                "State",
                Init::Enum("DataCompositionSettingsItemState", "Enabled"),
            ),
            p("GroupFields", Init::Child("DataCompositionGroupFields")),
            p("Filter", Init::Child("DataCompositionFilter")),
            p("Order", Init::Child("DataCompositionOrder")),
            p("Selection", Init::Child("DataCompositionSelectedFields")),
            p(
                "ConditionalAppearance",
                Init::Child("DataCompositionConditionalAppearance"),
            ),
            p(
                "OutputParameters",
                Init::Child("DataCompositionChartGroupOutputParameterValues"),
            ),
            p(
                "Structure",
                Init::Child("DataCompositionChartStructureItemCollection"),
            ),
        ],
    ),
    Spec {
        methods: PARAM_METHODS,
        predefined: CHART_OUTPUT_PARAMS,
        ..obj(
            "DataCompositionChartOutputParameterValues",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    Spec {
        methods: PARAM_METHODS,
        predefined: CHART_GROUP_OUTPUT_PARAMS,
        ..obj(
            "DataCompositionChartGroupOutputParameterValues",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    Spec {
        methods: &[
            "LoadSettings",
            "LoadFixedSettings",
            "GetSettings",
            "Initialize",
            "LoadUserSettings",
        ],
        ..obj(
            "DataCompositionSettingsComposer",
            &[
                p("Settings", Init::Child("DataCompositionSettings")),
                p("UserSettings", Init::Child("DataCompositionUserSettings")),
                p("FixedSettings", Init::Child("DataCompositionSettings")),
            ],
        )
    },
    Spec {
        methods: &["GetIDByObject", "GetObjectByID"],
        ..obj(
            "DataCompositionUserSettings",
            &[
                p(
                    "Items",
                    Init::Child("DataCompositionUserSettingsItemCollection"),
                ),
                p("AdditionalProperties", Init::Structure),
            ],
        )
    },
    coll("DataCompositionUserSettingsItemCollection", &[], None),
    obj("DataCompositionAvailableSettingsSource", &[]),
    obj(
        "DataCompositionSchema",
        &[
            p(
                "DataSources",
                Init::Child("DataCompositionSchemaDataSources"),
            ),
            p("DataSets", Init::Child("DataCompositionSchemaDataSets")),
            p(
                "CalculatedFields",
                Init::Child("DataCompositionSchemaCalculatedFields"),
            ),
            p(
                "TotalFields",
                Init::Child("DataCompositionSchemaTotalFields"),
            ),
            p("Parameters", Init::Child("DataCompositionSchemaParameters")),
            p(
                "SettingVariants",
                Init::Child("DataCompositionSettingsVariants"),
            ),
            p("DefaultSettings", Init::Child("DataCompositionSettings")),
        ],
    ),
    Spec {
        find: Some("Name"),
        ..coll(
            "DataCompositionSchemaDataSources",
            &["DataCompositionSchemaDataSource"],
            Some("DataCompositionSchemaDataSource"),
        )
    },
    obj(
        "DataCompositionSchemaDataSource",
        &[
            p("Name", Init::Str("")),
            p("DataSourceType", Init::Str("")),
            p("ConnectionString", Init::Str("")),
        ],
    ),
    Spec {
        find: Some("Name"),
        ..coll(
            "DataCompositionSchemaDataSets",
            &[
                "DataCompositionSchemaDataSetQuery",
                "DataCompositionSchemaDataSetObject",
                "DataCompositionSchemaDataSetUnion",
            ],
            None,
        )
    },
    obj(
        "DataCompositionSchemaDataSetQuery",
        &[
            p("Name", Init::Str("")),
            p("Query", Init::Str("")),
            p("DataSource", Init::Str("")),
            p("AutoFillAvailableFields", Init::Bool(true)),
            p("UseQueryGroupIfPossible", Init::Bool(true)),
            p("Fields", Init::Child("DataCompositionSchemaDataSetFields")),
        ],
    ),
    obj(
        "DataCompositionSchemaDataSetObject",
        &[
            p("Name", Init::Str("")),
            p("ObjectName", Init::Str("")),
            p("DataSource", Init::Str("")),
            p("Fields", Init::Child("DataCompositionSchemaDataSetFields")),
        ],
    ),
    obj(
        "DataCompositionSchemaDataSetUnion",
        &[
            p("Name", Init::Str("")),
            p("Fields", Init::Child("DataCompositionSchemaDataSetFields")),
            p("Items", Init::Child("DataCompositionSchemaDataSets")),
        ],
    ),
    Spec {
        find: Some("DataPath"),
        ..coll(
            "DataCompositionSchemaDataSetFields",
            &[
                "DataCompositionSchemaDataSetField",
                "DataCompositionSchemaDataSetFieldFolder",
                "DataCompositionSchemaNestedDataSet",
            ],
            None,
        )
    },
    obj(
        "DataCompositionSchemaDataSetFieldFolder",
        &[
            p("DataPath", Init::Str("")),
            p("Title", Init::Str("")),
            p(
                "UseRestriction",
                Init::Child("DataCompositionSchemaFieldUseRestriction"),
            ),
        ],
    ),
    obj(
        "DataCompositionSchemaNestedDataSet",
        &[
            p("DataPath", Init::Str("")),
            p("Field", Init::Str("")),
            p("Title", Init::Str("")),
        ],
    ),
    obj(
        "DataCompositionSchemaDataSetField",
        &[
            p("DataPath", Init::Str("")),
            p("Field", Init::Str("")),
            p("Title", Init::Str("")),
            p("PresentationExpression", Init::Str("")),
            p("ValueType", Init::Types),
            p(
                "UseRestriction",
                Init::Child("DataCompositionSchemaFieldUseRestriction"),
            ),
            p(
                "AttributeUseRestriction",
                Init::Child("DataCompositionSchemaFieldUseRestriction"),
            ),
            p("Appearance", Init::Child("FieldAppearance")),
            p(
                "EditParameters",
                Init::Child("DataCompositionEditParameters"),
            ),
        ],
    ),
    Spec {
        key: "FieldAppearance",
        methods: PARAM_METHODS,
        predefined: APPEARANCE_PARAMS,
        presets: FIELD_APPEARANCE_PRESETS,
        preset_item: "DataCompositionSettingsParameterValue",
        ..obj(
            "DataCompositionAppearance",
            &[p("Items", Init::Child("FieldAppearanceValueCollection"))],
        )
    },
    Spec {
        key: "FieldAppearanceValueCollection",
        ..coll(
            "DataCompositionParameterValueCollection",
            &["DataCompositionSettingsParameterValue"],
            Some("DataCompositionSettingsParameterValue"),
        )
    },
    Spec {
        methods: PARAM_METHODS,
        predefined: EDIT_PARAMS,
        presets: EDIT_PRESETS,
        ..obj(
            "DataCompositionEditParameters",
            &[p("Items", Init::Child("AppearanceValueCollection"))],
        )
    },
    obj(
        "DataCompositionSchemaFieldUseRestriction",
        &[
            p("Field", Init::Flag(false)),
            p("Condition", Init::Flag(false)),
            p("Group", Init::Flag(false)),
            p("Order", Init::Flag(false)),
        ],
    ),
    Spec {
        find: Some("DataPath"),
        ..coll(
            "DataCompositionSchemaCalculatedFields",
            &["DataCompositionSchemaCalculatedField"],
            Some("DataCompositionSchemaCalculatedField"),
        )
    },
    obj(
        "DataCompositionSchemaCalculatedField",
        &[
            p("DataPath", Init::Str("")),
            p("Expression", Init::Str("")),
            p("Title", Init::Str("")),
            p("PresentationExpression", Init::Str("")),
            p("ValueType", Init::Types),
            p(
                "UseRestriction",
                Init::Child("DataCompositionSchemaFieldUseRestriction"),
            ),
            p("Appearance", Init::Child("FieldAppearance")),
            p(
                "EditParameters",
                Init::Child("DataCompositionEditParameters"),
            ),
        ],
    ),
    Spec {
        find: Some("DataPath"),
        ..coll(
            "DataCompositionSchemaTotalFields",
            &["DataCompositionSchemaTotalField"],
            Some("DataCompositionSchemaTotalField"),
        )
    },
    obj(
        "DataCompositionSchemaTotalField",
        &[p("DataPath", Init::Str("")), p("Expression", Init::Str(""))],
    ),
    Spec {
        find: Some("Name"),
        ..coll(
            "DataCompositionSchemaParameters",
            &["DataCompositionSchemaParameter"],
            Some("DataCompositionSchemaParameter"),
        )
    },
    Spec {
        methods: &["GetAvailableValues", "SetAvailableValues"],
        ..obj(
            "DataCompositionSchemaParameter",
            &[
                p("Name", Init::Str("")),
                p("Title", Init::Str("")),
                p("Value", Init::Undef),
                p("Use", Init::Enum("DataCompositionParameterUse", "Auto")),
                p("Expression", Init::Str("")),
                p("IncludeInAvailableFields", Init::Bool(true)),
                p("ValueListAllowed", Init::Bool(false)),
                p("DenyIncompleteValues", Init::Bool(false)),
                p("UseRestriction", Init::Bool(false)),
                p("FunctionalOptionsParameter", Init::Str("")),
                p("ValueType", Init::Types),
            ],
        )
    },
    coll(
        "DataCompositionSettingsVariants",
        &["DataCompositionSettingsVariant"],
        Some("DataCompositionSettingsVariant"),
    ),
    obj(
        "DataCompositionSettingsVariant",
        &[
            p("Name", Init::Str("")),
            p("Presentation", Init::Str("")),
            p("Settings", Init::Child("DataCompositionSettings")),
        ],
    ),
];

pub(crate) fn find(id: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|s| s.key == id)
}
