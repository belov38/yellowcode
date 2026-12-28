const FORM: &[&str] = &[
    "Title",
    "Width",
    "Height",
    "WindowOpeningMode",
    "EnterKeyBehavior",
    "AutoSaveDataInSettings",
    "SaveDataInSettings",
    "SaveWindowSettings",
    "SettingsStorage",
    "AutoTitle",
    "AutoURL",
    "Group",
    "ChildrenAlign",
    "HorizontalSpacing",
    "VerticalSpacing",
    "HorizontalAlign",
    "VerticalAlign",
    "ChildItemsWidth",
    "ChildItemsTitleLocation",
    "AutoFillCheck",
    "Customizable",
    "Enabled",
    "ReadOnly",
    "CommandBarLocation",
    "VerticalScroll",
    "ScalingMode",
    "Scale",
    "ScaleVariant",
    "ConversationsRepresentation",
    "MobileDeviceCommandBarContent",
    "CommandSet",
    "ShowTitle",
    "ShowCloseButton",
    "CollapseItemsByImportanceVariant",
    "CreateButtonsGroupTitle",
    "CreateButtonsGroupPicture",
    "WindowViewMode",
    "ShowCommandBar",
    "UseForFoldersAndItems",
    "GroupList",
    "AutoTime",
    "UsePostingMode",
    "RepostOnWrite",
    "ReportResult",
    "DetailsData",
    "ReportFormType",
    "VariantAppearance",
    "AutoShowState",
    "CustomSettingsFolder",
    "ReportResultViewMode",
    "ViewModeApplicationOnSetReportResult",
];

const FIELD: &[&str] = &[
    "DisplayImportance",
    "DataPath",
    "Visible",
    "UserVisible",
    "DefaultItem",
    "Enabled",
    "ReadOnly",
    "SkipOnInput",
    "Title",
    "TitleTextColor",
    "TitleBackColor",
    "TitleFont",
    "TitleLocation",
    "TitleHeight",
    "ToolTip",
    "ToolTipRepresentation",
    "WarningOnEditRepresentation",
    "WarningOnEdit",
    "Shortcut",
    "CommandSet",
    "HorizontalAlign",
    "VerticalAlign",
    "GroupHorizontalAlign",
    "GroupVerticalAlign",
    "EditMode",
    "FixingInTable",
    "CellHyperlink",
    "AutoCellHeight",
    "ShowInHeader",
    "HeaderPicture",
    "HeaderHorizontalAlign",
    "ShowInFooter",
    "FooterDataPath",
    "FooterText",
    "FooterTextColor",
    "FooterBackColor",
    "FooterFont",
    "FooterPicture",
    "FooterHorizontalAlign",
    "OnMainServerUnavalableBehavior",
    "ShowInCard",
    "FixInCard",
    "MarkRequiredComplete",
    "CellMark",
    "AutoEditMode",
    "AppearanceInCard",
    "ShowTitleInCard",
    "WidthInCard",
    "AutoWidthInTable",
    "CellHyperlinkRepresentation",
    "CellHyperlinkDisplayVariant",
];

const INPUT_FIELD: &[&str] = &[
    "Width",
    "AutoMaxWidth",
    "MaxWidth",
    "MinWidth",
    "Height",
    "AutoMaxHeight",
    "MaxHeight",
    "HorizontalStretch",
    "VerticalStretch",
    "Wrap",
    "PasswordMode",
    "MultiLine",
    "ExtendedEdit",
    "MarkNegatives",
    "DropListButton",
    "ChoiceButton",
    "ChoiceButtonRepresentation",
    "ClearButton",
    "SpinButton",
    "OpenButton",
    "CreateButton",
    "Mask",
    "ListChoiceMode",
    "MultipleValuesFont",
    "MultipleValuesTextColor",
    "MultipleValuesBackColor",
    "AllowInputEmptyMultipleValues",
    "AllowMultipleValuesDuplicates",
    "ExtendedEditMultipleValues",
    "MultipleValuePictureSize",
    "MultipleValuePictureShape",
    "ShowCheckBoxesInDropList",
    "MultipleValuesHyperlink",
    "MultipleValuesPicture",
    "MultipleValueDataPath",
    "MultipleValuePictureDataPath",
    "MultipleValuePresentDataPath",
    "AutoChoiceIncomplete",
    "QuickChoice",
    "ChoiceFoldersAndItems",
    "Format",
    "EditFormat",
    "AutoMarkIncomplete",
    "ChooseType",
    "IncompleteChoiceMode",
    "TypeDomainEnabled",
    "TextEdit",
    "EditTextUpdate",
    "MinValue",
    "MaxValue",
    "ChoiceButtonPicture",
    "ChoiceForm",
    "ChoiceParameterLinks",
    "ChoiceParameters",
    "AvailableTypes",
    "ChoiceList",
    "ChoiceListButton",
    "ChoiceListHeight",
    "DropListWidth",
    "TextColor",
    "BackColor",
    "BorderColor",
    "Font",
    "TypeLink",
    "HeightControlVariant",
    "AutoShowClearButtonMode",
    "AutoShowOpenButtonMode",
    "AutoCorrectionOnTextInput",
    "SpellCheckingOnTextInput",
    "AutoCapitalizationOnTextInput",
    "SpecialTextInputMode",
    "AutofillHint",
    "OnScreenKeyboardReturnKeyText",
    "InputHint",
    "ChoiceHistoryOnInput",
    "DropListHint",
    "Picture",
    "ChoiceButtonTitle",
    "TimeChoiceMode",
    "TextSize",
];

const GROUP: &[&str] = &[
    "DisplayImportance",
    "Visible",
    "UserVisible",
    "Enabled",
    "ReadOnly",
    "EnableContentChange",
    "Title",
    "TitleTextColor",
    "TitleFont",
    "ToolTip",
    "ToolTipRepresentation",
    "Shortcut",
    "Width",
    "Height",
    "HorizontalStretch",
    "VerticalStretch",
    "GroupHorizontalAlign",
    "GroupVerticalAlign",
];

const COLUMN_GROUP: &[&str] = &[
    "Group",
    "ShowTitle",
    "TitleBackColor",
    "ShowInHeader",
    "HeaderDataPath",
    "HeaderHorizontalAlign",
    "HeaderPicture",
    "HeaderFormat",
    "FixingInTable",
    "ShowInCard",
    "FixInCard",
    "ShowTitleInCard",
];

const USUAL_GROUP: &[&str] = &[
    "Group",
    "ChildrenAlign",
    "HorizontalSpacing",
    "VerticalSpacing",
    "HorizontalAlign",
    "VerticalAlign",
    "Behavior",
    "CollapsedRepresentationTitle",
    "CollapsedRepresentationItem",
    "Collapsed",
    "ControlRepresentation",
    "Representation",
    "ShowLeftMargin",
    "United",
    "ChildItemsWidth",
    "ChildItemsTitleLocation",
    "Format",
    "ShowTitle",
    "TitleDataPath",
    "BackColor",
    "HiddenStateTitleBackColor",
    "ThroughAlign",
    "CurrentRowUse",
    "AssociatedTableElementId",
    "ShowAsCard",
    "BackPictureEffect",
    "CardRepresentationType",
    "Hyperlink",
    "BackPicture",
    "ScrollOnCompress",
];

const DECORATION: &[&str] = &[
    "DisplayImportance",
    "Visible",
    "UserVisible",
    "Enabled",
    "Width",
    "AutoMaxWidth",
    "MaxWidth",
    "MinWidth",
    "Height",
    "AutoMaxHeight",
    "MaxHeight",
    "HorizontalStretch",
    "VerticalStretch",
    "SkipOnInput",
    "TextColor",
    "Font",
    "Shortcut",
    "Title",
    "ToolTip",
    "ToolTipRepresentation",
    "GroupHorizontalAlign",
    "GroupVerticalAlign",
    "OnMainServerUnavalableBehavior",
    "Hyperlink",
    "HorizontalAlign",
    "VerticalAlign",
    "TitleHeight",
    "BackColor",
    "BorderColor",
    "Border",
];

fn sequences(ctx: &str) -> [&'static [&'static str]; 2] {
    match ctx {
        "Form" => [FORM, &[]],
        "InputField" => [FIELD, INPUT_FIELD],
        "ColumnGroup" => [GROUP, COLUMN_GROUP],
        "UsualGroup" => [GROUP, USUAL_GROUP],
        "LabelDecoration" => [DECORATION, &[]],
        c if c.ends_with("/ExtendedTooltip") => [DECORATION, &[]],
        c if c.ends_with("Field") && !c.contains('/') => [FIELD, &[]],
        _ => [&[], &[]],
    }
}

fn rank(ctx: &str, prop: &str) -> Option<usize> {
    let [a, b] = sequences(ctx);
    a.iter().chain(b.iter()).position(|p| *p == prop)
}

pub(crate) fn reorder<'a>(ctx: &str, mut order: Vec<&'a str>) -> Vec<&'a str> {
    let mut ranked: Vec<(usize, &'a str)> = order
        .iter()
        .filter_map(|p| rank(ctx, p).map(|r| (r, *p)))
        .collect();
    ranked.sort_by_key(|(r, _)| *r);
    let mut next = ranked.into_iter();
    for slot in order.iter_mut() {
        if rank(ctx, slot).is_some()
            && let Some((_, p)) = next.next()
        {
            *slot = p;
        }
    }
    order
}

pub(crate) fn form_order(mut order: Vec<&str>) -> Vec<&str> {
    const STORAGE: &str = "SettingsStorage";
    if !order.contains(&STORAGE) {
        let at = order
            .iter()
            .position(|p| *p == "SaveWindowSettings")
            .map_or(0, |i| i.saturating_add(1));
        order.insert(at, STORAGE);
    }
    reorder("Form", order)
}

pub(crate) fn with_tooltip_color<'a>(ctx: &str, mut order: Vec<&'a str>) -> Vec<&'a str> {
    if !ctx.ends_with("/ExtendedTooltip") || order.contains(&"TextColor") {
        return order;
    }
    let at = order
        .iter()
        .position(|p| rank(ctx, p).is_some_and(|r| rank(ctx, "TextColor").is_some_and(|t| r > t)))
        .unwrap_or(order.len());
    order.insert(at, "TextColor");
    order
}

pub(crate) fn with_user_visible<'a>(ctx: &str, mut order: Vec<&'a str>) -> Vec<&'a str> {
    const NAME: &str = "UserVisible";
    if order.contains(&NAME) {
        return order;
    }
    let after = order
        .iter()
        .position(|p| *p == "Visible")
        .map(|i| i.saturating_add(1));
    let before = || {
        let own = rank(ctx, NAME)?;
        order
            .iter()
            .position(|p| rank(ctx, p).is_some_and(|r| r > own))
    };
    let at = after.or_else(before).unwrap_or(0);
    order.insert(at, NAME);
    order
}
