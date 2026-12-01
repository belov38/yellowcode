#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum K {
    Planner,
    Item,
    Action,
    Dimension,
    DimItem,
    Interval,
    Period,
    Scale,
    Level,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum C {
    Items,
    Actions,
    Dimensions,
    DimItems,
    Intervals,
    Periods,
    Levels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lk {
    Bool,
    Num,
    Date,
    Str,
    Enum(&'static str),
    Bwa,
    Fmt,
    Ui(Leaf),
    Text,
    Id,
    Raw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaf {
    Color,
    Font,
    Border,
    Line,
    Picture,
    Formatted,
    Any,
    Map,
}

pub(crate) struct Prop {
    pub ru: &'static str,
    pub xml: &'static str,
    pub lk: Lk,
    pub def: &'static str,
    pub ro: bool,
    pub optional: bool,
}

const fn p(ru: &'static str, xml: &'static str, lk: Lk, def: &'static str) -> Prop {
    Prop {
        ru,
        xml,
        lk,
        def,
        ro: false,
        optional: false,
    }
}

const fn ro(ru: &'static str, xml: &'static str, lk: Lk, def: &'static str) -> Prop {
    Prop {
        ru,
        xml,
        lk,
        def,
        ro: true,
        optional: false,
    }
}

const fn opt(ru: &'static str, xml: &'static str, lk: Lk) -> Prop {
    Prop {
        ru,
        xml,
        lk,
        def: "",
        ro: false,
        optional: true,
    }
}

pub(crate) const AUTO: &str = "<d>auto</d>";
const AUTO_FONT: &str = r#"<d kind="AutoFont"/>"#;
const SINGLE: &str =
    r#"<d width="1"><v8ui:style xsi:type="v8ui:ControlBorderType">Single</v8ui:style></d>"#;
const NO_BORDER: &str =
    r#"<d width="0"><v8ui:style xsi:type="v8ui:ControlBorderType">WithoutBorder</v8ui:style></d>"#;
const EMPTY_DATE: &str = "<d>0001-01-01T00:00:00</d>";
const EMPTY: &str = "<d/>";
const TRUE: &str = "<d>true</d>";
const FALSE: &str = "<d>false</d>";
const ZERO: &str = "<d>0</d>";
const NIL: &str = r#"<d xsi:nil="true"/>"#;

use Leaf as L;
use Lk::*;

const UNIT: &str = "ТипЕдиницыШкалыВремени";

pub(crate) static PLANNER: &[Prop] = &[
    p("ЦветРамки", "borderColor", Ui(L::Color), AUTO),
    p("ЦветФона", "backColor", Ui(L::Color), AUTO),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    p("ЦветЛиний", "lineColor", Ui(L::Color), AUTO),
    p("Шрифт", "font", Ui(L::Font), AUTO_FONT),
    p(
        "НачалоПериодаОтображения",
        "beginOfRepresentationPeriod",
        Date,
        EMPTY_DATE,
    ),
    p(
        "КонецПериодаОтображения",
        "endOfRepresentationPeriod",
        Date,
        EMPTY_DATE,
    ),
    p(
        "ВыравниватьГраницыЭлементовПоШкалеВремени",
        "alignElementsOfTimeScale",
        Bool,
        TRUE,
    ),
    p(
        "ОтображатьПеренесенныеЗаголовкиШкалыВремени",
        "displayTimeScaleWrapHeaders",
        Bool,
        TRUE,
    ),
    p(
        "ОтображатьПеренесенныеЗаголовки",
        "displayWrapHeaders",
        Bool,
        TRUE,
    ),
    p(
        "ФорматПеренесенныхЗаголовковШкалыВремени",
        "timeScaleWrapHeadersFormat",
        Fmt,
        r#"<d><v8:item><v8:lang>#</v8:lang><v8:content>DLF="DD"</v8:content></v8:item><v8:item><v8:lang>ru</v8:lang><v8:content>DLF="DD"</v8:content></v8:item></d>"#,
    ),
    p(
        "ЕдиницаПериодическогоВарианта",
        "periodicVariantUnit",
        Enum(UNIT),
        "<d>Day</d>",
    ),
    p(
        "КратностьПериодическогоВарианта",
        "periodicVariantRepetition",
        Num,
        "<d>1</d>",
    ),
    p(
        "ОтступСНачалаПереносаШкалыВремени",
        "timeScaleWrapBeginIndent",
        Num,
        ZERO,
    ),
    p(
        "ОтступСКонцаПереносаШкалыВремени",
        "timeScaleWrapEndIndent",
        Num,
        ZERO,
    ),
    p("ОтображатьТекущуюДату", "displayCurrentDate", Bool, TRUE),
    p(
        "ОтображениеВремениЭлементов",
        "itemsTimeRepresentation",
        Enum("ОтображениеВремениЭлементовПланировщика"),
        "<d>BeginTime</d>",
    ),
    p(
        "ПоведениеЭлементовПриНедостаткеМеста",
        "itemsBehaviorWhenSpaceInsufficient",
        Enum("ПоведениеЭлементовПланировщикаПриНедостаткеМеста"),
        "<d>CollapseItems</d>",
    ),
    p(
        "АвтоМинимальнаяШиринаКолонки",
        "autoMinColumnWidth",
        Bool,
        TRUE,
    ),
    p(
        "АвтоМинимальнаяВысотаСтроки",
        "autoMinRowHeight",
        Bool,
        TRUE,
    ),
    p("МинимальнаяШиринаКолонки", "minColumnWidth", Num, ZERO),
    p("МинимальнаяВысотаСтроки", "minRowHeight", Num, ZERO),
    p(
        "ФиксироватьЗаголовокИзмерений",
        "fixDimensionsHeader",
        Bwa,
        AUTO,
    ),
    p(
        "ФиксироватьЗаголовокШкалыВремени",
        "fixTimeScaleHeader",
        Bwa,
        AUTO,
    ),
    p("Рамка", "border", Ui(L::Border), SINGLE),
    p(
        "ТипТекстаНовыхЭлементов",
        "newItemsTextType",
        Enum("ТипТекстаНовыхЭлементовПланировщика"),
        "<d>String</d>",
    ),
];

pub(crate) static ITEM: &[Prop] = &[
    p("Значение", "value", Ui(L::Any), NIL),
    opt("Картинка", "picture", Ui(L::Picture)),
    p("Текст", "text", Text, EMPTY),
    p("Подсказка", "tooltip", Str, EMPTY),
    p("Начало", "begin", Date, EMPTY_DATE),
    p("Конец", "end", Date, EMPTY_DATE),
    p("ЦветРамки", "borderColor", Ui(L::Color), AUTO),
    p("ЦветФона", "backColor", Ui(L::Color), AUTO),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    p("Шрифт", "font", Ui(L::Font), AUTO_FONT),
    opt("Расписание", "schedule", Raw),
    p("ЗначенияИзмерений", "dimensionValues", Ui(L::Map), EMPTY),
    ro("ДатаЗамещения", "replacementDate", Date, EMPTY_DATE),
    p("Удаленный", "deleted", Bool, FALSE),
    ro("", "id", Id, EMPTY),
    ro("", "textFormatted", Bool, FALSE),
    p("Рамка", "border", Ui(L::Border), SINGLE),
    p(
        "РежимРазрешенияРедактирования",
        "editMode",
        Enum("РежимРазрешенияРедактированияЭлементаПланировщика"),
        "<d>EnableEdit</d>",
    ),
];

pub(crate) static ACTION: &[Prop] = &[
    p("Значение", "value", Ui(L::Any), NIL),
    p("Доступность", "enabled", Bool, TRUE),
    p("Видимость", "visible", Bool, TRUE),
    opt("Картинка", "picture", Ui(L::Picture)),
    p("Текст", "text", Text, EMPTY),
    ro("", "textFormatted", Bool, FALSE),
    p("Подсказка", "tooltip", Str, EMPTY),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    p("Шрифт", "font", Ui(L::Font), AUTO_FONT),
    p(
        "Положение",
        "location",
        Enum("ПоложениеДействияЭлементаПланировщика"),
        "<d>EndOfText</d>",
    ),
];

pub(crate) static DIMENSION: &[Prop] = &[
    p("Значение", "value", Ui(L::Any), NIL),
    p("Текст", "text", Text, EMPTY),
    p("ЦветРамки", "borderColor", Ui(L::Color), AUTO),
    p("ЦветФона", "backColor", Ui(L::Color), AUTO),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    p("Шрифт", "font", Ui(L::Font), AUTO_FONT),
    ro("", "textFormatted", Bool, FALSE),
];

pub(crate) static DIM_ITEM: &[Prop] = &[
    p("Значение", "value", Ui(L::Any), NIL),
    p("Текст", "text", Text, EMPTY),
    p("ЦветРамки", "borderColor", Ui(L::Color), AUTO),
    p("ЦветФона", "backColor", Ui(L::Color), AUTO),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    p("Шрифт", "font", Ui(L::Font), AUTO_FONT),
    p(
        "ОтображатьОбластьЭлементовТолькоДляПодчиненных",
        "showOnlySubordinatesAreas",
        Bool,
        FALSE,
    ),
    ro("", "textFormatted", Bool, FALSE),
];

pub(crate) static INTERVAL: &[Prop] = &[
    p("Начало", "begin", Date, EMPTY_DATE),
    p("Конец", "end", Date, EMPTY_DATE),
    p("Цвет", "color", Ui(L::Color), AUTO),
    p("ЗначенияИзмерений", "dimensionValues", Ui(L::Map), EMPTY),
    p("ЦветРамки", "borderColor", Ui(L::Color), AUTO),
    p("Рамка", "border", Ui(L::Border), NO_BORDER),
];

pub(crate) static PERIOD: &[Prop] = &[
    p("Начало", "begin", Date, EMPTY_DATE),
    p("Конец", "end", Date, EMPTY_DATE),
];

pub(crate) static SCALE: &[Prop] = &[
    p(
        "Положение",
        "placement",
        Enum("ПоложениеШкалыВремени"),
        "<d>Left</d>",
    ),
    p("ПрозрачныйФон", "transparent", Bool, FALSE),
    p("ЦветФона", "backColor", Ui(L::Color), AUTO),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    ro("", "currentLevel", Num, ZERO),
];

pub(crate) static LEVEL: &[Prop] = &[
    p("Единица", "measure", Enum(UNIT), "<d>Hour</d>"),
    p("Кратность", "interval", Num, "<d>1</d>"),
    p("Видимость", "show", Bool, TRUE),
    p(
        "ЛинииДелений",
        "line",
        Ui(L::Line),
        r#"<d width="1" gap="false"><v8ui:style xsi:type="v8ui:ChartLineType">Solid</v8ui:style></d>"#,
    ),
    p("ЦветЛиний", "scaleColor", Ui(L::Color), AUTO),
    p(
        "ФорматДня",
        "dayFormatRule",
        Enum("ФорматДняШкалыВремени"),
        "<d>MonthDayWeekDay</d>",
    ),
    p(
        "Формат",
        "format",
        Fmt,
        r#"<d><v8:item><v8:lang>#</v8:lang><v8:content>DF="HH:mm"</v8:content></v8:item><v8:item><v8:lang>ru</v8:lang><v8:content>DF="HH:mm"</v8:content></v8:item></d>"#,
    ),
    ro("", "labels", Raw, "<d><ticks>0</ticks></d>"),
    p("ЦветФона", "backColor", Ui(L::Color), AUTO),
    p("ЦветТекста", "textColor", Ui(L::Color), AUTO),
    p(
        "ОтображатьПериодическиеМетки",
        "showPereodicalLabels",
        Bool,
        TRUE,
    ),
];

pub(crate) static ADDED_LEVEL: &[(&str, &str)] = &[
    (
        "line",
        r#"<d width="1" gap="false"><v8ui:style xsi:type="v8ui:ChartLineType">Dotted</v8ui:style></d>"#,
    ),
    ("scaleColor", "<d>#C0C0C0</d>"),
    ("format", EMPTY),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum El {
    Prop(&'static str),
    Coll(C),
    Scale,
}

use El::{Coll as Co, Prop as Pr};

pub(crate) static PLANNER_LAYOUT: &[El] = &[
    Co(C::Items),
    Co(C::Dimensions),
    Pr("borderColor"),
    Pr("backColor"),
    Pr("textColor"),
    Pr("lineColor"),
    Pr("font"),
    Pr("beginOfRepresentationPeriod"),
    Pr("endOfRepresentationPeriod"),
    Pr("alignElementsOfTimeScale"),
    Pr("displayTimeScaleWrapHeaders"),
    Pr("displayWrapHeaders"),
    Pr("timeScaleWrapHeadersFormat"),
    Pr("periodicVariantUnit"),
    Pr("periodicVariantRepetition"),
    Pr("timeScaleWrapBeginIndent"),
    Pr("timeScaleWrapEndIndent"),
    El::Scale,
    Co(C::Periods),
    Co(C::Intervals),
    Pr("displayCurrentDate"),
    Pr("itemsTimeRepresentation"),
    Pr("itemsBehaviorWhenSpaceInsufficient"),
    Pr("autoMinColumnWidth"),
    Pr("autoMinRowHeight"),
    Pr("minColumnWidth"),
    Pr("minRowHeight"),
    Pr("fixDimensionsHeader"),
    Pr("fixTimeScaleHeader"),
    Pr("border"),
    Pr("newItemsTextType"),
];

pub(crate) static ITEM_LAYOUT: &[El] = &[
    Pr("value"),
    Pr("picture"),
    Pr("text"),
    Pr("tooltip"),
    Pr("begin"),
    Pr("end"),
    Pr("borderColor"),
    Pr("backColor"),
    Pr("textColor"),
    Pr("font"),
    Pr("schedule"),
    Pr("dimensionValues"),
    Pr("replacementDate"),
    Pr("deleted"),
    Pr("id"),
    Pr("textFormatted"),
    Pr("border"),
    Co(C::Actions),
    Pr("editMode"),
];

pub(crate) static ACTION_LAYOUT: &[El] = &[
    Pr("value"),
    Pr("enabled"),
    Pr("visible"),
    Pr("picture"),
    Pr("text"),
    Pr("textFormatted"),
    Pr("tooltip"),
    Pr("textColor"),
    Pr("font"),
    Pr("location"),
];

pub(crate) static DIMENSION_LAYOUT: &[El] = &[
    Pr("value"),
    Pr("text"),
    Pr("borderColor"),
    Pr("backColor"),
    Pr("textColor"),
    Pr("font"),
    Co(C::DimItems),
    Pr("textFormatted"),
];

pub(crate) static DIM_ITEM_LAYOUT: &[El] = &[
    Pr("value"),
    Pr("text"),
    Pr("borderColor"),
    Pr("backColor"),
    Pr("textColor"),
    Pr("font"),
    Co(C::DimItems),
    Pr("showOnlySubordinatesAreas"),
    Pr("textFormatted"),
];

pub(crate) static INTERVAL_LAYOUT: &[El] = &[
    Pr("begin"),
    Pr("end"),
    Pr("color"),
    Pr("dimensionValues"),
    Pr("borderColor"),
    Pr("border"),
];

pub(crate) static PERIOD_LAYOUT: &[El] = &[Pr("begin"), Pr("end")];

pub(crate) static SCALE_LAYOUT: &[El] = &[
    Pr("placement"),
    Co(C::Levels),
    Pr("transparent"),
    Pr("backColor"),
    Pr("textColor"),
    Pr("currentLevel"),
];

pub(crate) static LEVEL_LAYOUT: &[El] = &[
    Pr("measure"),
    Pr("interval"),
    Pr("show"),
    Pr("line"),
    Pr("scaleColor"),
    Pr("dayFormatRule"),
    Pr("format"),
    Pr("labels"),
    Pr("backColor"),
    Pr("textColor"),
    Pr("showPereodicalLabels"),
];

pub(crate) const NS_PLANNER: &str = "http://v8.1c.ru/8.3/data/planner";
pub(crate) const NS_CHART: &str = "http://v8.1c.ru/8.2/data/chart";

impl K {
    pub fn props(self) -> &'static [Prop] {
        match self {
            K::Planner => PLANNER,
            K::Item => ITEM,
            K::Action => ACTION,
            K::Dimension => DIMENSION,
            K::DimItem => DIM_ITEM,
            K::Interval => INTERVAL,
            K::Period => PERIOD,
            K::Scale => SCALE,
            K::Level => LEVEL,
        }
    }

    pub fn layout(self) -> &'static [El] {
        match self {
            K::Planner => PLANNER_LAYOUT,
            K::Item => ITEM_LAYOUT,
            K::Action => ACTION_LAYOUT,
            K::Dimension => DIMENSION_LAYOUT,
            K::DimItem => DIM_ITEM_LAYOUT,
            K::Interval => INTERVAL_LAYOUT,
            K::Period => PERIOD_LAYOUT,
            K::Scale => SCALE_LAYOUT,
            K::Level => LEVEL_LAYOUT,
        }
    }

    pub fn ns(self) -> &'static str {
        match self {
            K::Scale | K::Level => NS_CHART,
            _ => NS_PLANNER,
        }
    }

    pub fn type_ru(self) -> &'static str {
        match self {
            K::Planner => "Планировщик",
            K::Item => "ЭлементПланировщика",
            K::Action => "ДействиеЭлементаПланировщика",
            K::Dimension => "ИзмерениеПланировщика",
            K::DimItem => "ЭлементИзмеренияПланировщика",
            K::Interval => "ИнтервалФонаПланировщика",
            K::Period => "ПериодОтображенияПланировщика",
            K::Scale => "ШкалаВремени",
            K::Level => "ЭлементШкалыВремени",
        }
    }

    pub fn colls(self) -> &'static [C] {
        match self {
            K::Planner => &[C::Items, C::Dimensions, C::Periods, C::Intervals],
            K::Item => &[C::Actions],
            K::Dimension | K::DimItem => &[C::DimItems],
            K::Scale => &[C::Levels],
            K::Action | K::Interval | K::Period | K::Level => &[],
        }
    }

    pub fn prop(self, xml: &str) -> Option<usize> {
        self.props().iter().position(|p| p.xml == xml)
    }
}

impl C {
    pub fn node(self) -> K {
        match self {
            C::Items => K::Item,
            C::Actions => K::Action,
            C::Dimensions => K::Dimension,
            C::DimItems => K::DimItem,
            C::Intervals => K::Interval,
            C::Periods => K::Period,
            C::Levels => K::Level,
        }
    }

    pub fn xml(self) -> &'static str {
        match self {
            C::Items | C::DimItems => "item",
            C::Actions => "action",
            C::Dimensions => "dimension",
            C::Intervals => "backInterval",
            C::Periods => "period",
            C::Levels => "level",
        }
    }

    pub fn prop_ru(self) -> &'static str {
        match self {
            C::Items | C::DimItems | C::Levels => "Элементы",
            C::Actions => "Действия",
            C::Dimensions => "Измерения",
            C::Intervals => "ИнтервалыФона",
            C::Periods => "ТекущиеПериодыОтображения",
        }
    }

    pub fn type_ru(self) -> &'static str {
        match self {
            C::Items => "КоллекцияЭлементовПланировщика",
            C::Actions => "КоллекцияДействийЭлементаПланировщика",
            C::Dimensions => "КоллекцияИзмеренийПланировщика",
            C::DimItems => "КоллекцияЭлементовИзмеренияПланировщика",
            C::Intervals => "КоллекцияИнтерваловФонаПланировщика",
            C::Periods => "КоллекцияТекущихПериодовОтображенияПланировщика",
            C::Levels => "ЭлементыШкалыВремени",
        }
    }
}
