#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)
)]

pub mod answer;
pub mod auth;
pub mod body;
pub mod choice;
pub mod client_notify;
pub mod cred;
pub mod dcs;
pub mod dlist;
pub mod drilldown;
pub mod enums;
pub mod eventlog;
pub mod extmd;
pub mod files;
pub mod formcall;
pub mod formdescr;
pub mod forms;
pub mod gsearch;
pub mod info;
mod json;
pub mod mark;
pub mod metadata;
pub mod modules;
pub mod native;
pub mod navcmd;
pub mod notification_poll;
pub mod object;
pub mod picture_lib;
pub mod recipe;
pub mod record;
pub mod refs;
pub mod report;
pub mod session;
pub mod sheetfile;
pub mod spreadsheet;
pub(crate) mod spreadsheet_common;
pub mod tabular;
mod tls;
pub mod transport;
mod trdata;
pub mod url_refs;
pub mod user_settings;
pub mod value;
pub mod wire;
pub mod write;
pub mod xml;

pub use auth::{AuthSettings, AuthSettingsError};
pub use dcs::{
    Available, Change, DcsError, DcsForm, DetailsItem, DetailsValue, SettingKind, SettingValue,
    UserSetting, Variant,
};
pub use dlist::{ListError, ListQuery, ListView, TablePeriod};
pub use enums::{EnumPresentation, EnumPresentations};
pub use eventlog::{
    Column as EventLogColumn, ColumnValues, Event, EventFilter, EventLog, EventLogError,
    EventLogQuery, Level as EventLevel, TransactionStatus,
};
pub use formcall::{
    AddedItem, AttrValue, AvailableField, CallOutcome, CallbackKind, Called, Changed,
    ChoiceParamLink, ClickedPages, ClientEvent, ClientOutcome, ClientRun, Coll, CommandRun,
    Current, CurrentView, DcsAvailableSettings, DrawnRows, EventHandler, EventHandlerSlot,
    EventPlan, FormAction, FormAttr, FormCommand, FormError, FormEvent, FormEventChain,
    FormExtModule, FormItem, FormLayout, FormModule, FormRequest, FormRun, FormStep, FormTarget,
    FormValue, FormView, HandlerCallType, HandlerPlace, ItemEvent, ItemProp,
    LIST_SETTINGS_COMPOSER, ListSettingsEdit, ListSource, MethodPlace, Opening, Period, Plan,
    PropValue, Ran, ReportHint, ServerMethod, SetValue, TableCurrent, TableView, bar_shows_button,
    child_fields_of, command_bar_alone, composer_of, current_item_valid, first_input,
    initial_current, ordered_user_settings, read_form_event_chains, read_form_events,
    settings_element, user_setting_value, user_settings_of, view_mode_command,
};
pub use formdescr::{FieldType, FormData, FormField, FormKind, FormTable};
pub use info::{InfoError, Member, MemberKind, ServerInfo};
pub use metadata::Metadata;
pub use modules::{
    FormMethod, FormModuleIds, ModuleDef, ModuleDefs, ModuleId, ModuleKind, ModuleSource,
    ModulesError,
};
pub use native::transport::{NativeOptions, NativeTarget, NativeTransport};
pub use object::{Cell, ObjectData, ObjectError, ObjectField, ObjectTable};
pub use recipe::{Recipe, RecipeFinder, RecipePoll};
pub use record::RecordAddress;
pub use refs::{Presentation, Presentations};
pub use report::{FormAttribute, OpenedForm, ReportError};
pub use roxmltree;
pub use session::{
    CallResult, CommandHandler, Credentials, DcsOptions, DcsView, DrillDownOptions, FormCall,
    InfoOptions, InfoView, MetadataOptions, MetadataView, PendingReport, PendingSlot, Poll,
    ReportOptions, ReportSheet, ReportView, Session, SessionError, SheetFileOptions, Step,
};
pub use sheetfile::{Paper, SheetFileError, SheetFileType};
pub use spreadsheet::{Details, Merge, Sheet, SheetError, SheetLimits};
pub use tabular::{
    AllowedLength, AllowedSign, Column, DateFractions, DateQualifiers, ListItem, NumberQualifiers,
    Picture, StringQualifiers, TreeRow, TypeDescription, ValueList, ValueTable, ValueTree,
};
pub use transport::{HttpTransport, TransportError};
pub use value::{
    Array, Date, Decimal, EnumRef, Kind, Map, Ref, Structure, TypeName, UiPart, Uuid, Value,
    ValueError,
};
pub use wire::Wire;
pub use write::{
    Applied, Assign, Input, ObjectChange, Outcome, RowEdit, TableEdit, Target, UserMessage,
    WriteMode, WriteRequest, WriteResult,
};
pub use xml::{
    CallValues, ExceptionInfo, RawValue, ServerError, error_category, parse_server_error,
    write_enum,
};
pub use xml_tree;
