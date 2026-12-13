use crate::bind::msg;
use crate::collections::not_implemented;
use crate::ui::formatted::{escape, new_formatted};
use bsl_prim::Str;
use bsl_vm::{
    Arg, CallResult, Category, ErrorInfo, Execution, HostError, HostObject, MemberId, Registry,
    TypeId, TypeIdx, Value, error_info_of,
};
use platform_catalog::catalog;
use platform_catalog::messages::{Lang, text_key};
use std::any::Any;
use std::rc::Rc;
use std::sync::Arc;

const TYPE: &str = "МенеджерОбработкиОшибок";
const UNEXPECTED: &str = "backbas:IDS_ERRORINFO_UNEXPECTEDERROR";
const NOT_ON_SERVER: &str = "mngcore:IDS_ERRORPROCESSINGMANAGER_METHODNOTAVAILABLEONSERVER";

const USER: [Category; 20] = [
    Category::AccessViolation,
    Category::InvalidPassword,
    Category::NoPermissionToUseFunctionality,
    Category::ExternalDataSourceError,
    Category::LocalFileAccessError,
    Category::ConfigurationError,
    Category::DatabaseCopyError,
    Category::DataCompositionSettingsError,
    Category::GotoUrlError,
    Category::FullTextSearchError,
    Category::DocumentConversionError,
    Category::SignatureVerificationError,
    Category::PrinterError,
    Category::SpeechProcessingError,
    Category::SessionError,
    Category::NetworkError,
    Category::CollaborationSystemError,
    Category::MultimediaToolsError,
    Category::DatabaseTablespaceError,
    Category::StoredDataError,
];

pub(crate) fn register(reg: &mut Registry) {
    let Some(ty) = catalog().find_type(TYPE) else {
        return;
    };
    reg.global_prop(
        "ОбработкаОшибок",
        "ErrorProcessing",
        Arc::new(move |_| Ok(Value::Object(Rc::new(Manager { ty })))),
    );
    reg.type_impl(
        ty,
        bsl_vm::TypeImpl {
            ctor: Some(Arc::new(move |_, args| {
                if !args.is_empty() {
                    return Err(HostError::not_implemented(TYPE, "Новый: с параметрами").into());
                }
                Ok(Value::Object(Rc::new(Manager { ty })))
            })),
        },
    );
}

pub fn brief_text(info: &ErrorInfo, lang: Lang) -> String {
    let text = info.brief();
    if text.is_empty() {
        return text_key(UNEXPECTED, lang).unwrap_or_default().to_string();
    }
    text
}

struct Manager {
    ty: TypeIdx,
}

impl Manager {
    fn member_name(&self, m: MemberId) -> Option<&'static str> {
        let info = catalog().types().get(usize::from(self.ty.0))?;
        let k = usize::try_from(m.0).ok()?;
        match k.checked_sub(info.properties.len()) {
            None => info.properties.get(k).map(|p| p.name_ru.as_str()),
            Some(j) => info.methods.get(j).map(|x| x.name_ru.as_str()),
        }
    }

    fn refuse(&self, what: &str) -> HostError {
        HostError::not_implemented(TYPE, what)
    }

    fn user_category(&self, info: &ErrorInfo, member: &str) -> CallResult<Category> {
        let raised = info
            .categories
            .contains(Category::ExceptionRaisedFromScript);
        let in_cause = |c: Category| {
            let mut cur = info.cause.as_deref();
            while let Some(x) = cur {
                if x.categories.contains(c) {
                    return true;
                }
                cur = x.cause.as_deref();
            }
            false
        };
        let own: Vec<Category> = USER
            .iter()
            .copied()
            .filter(|c| info.categories.contains(*c) && !(raised && in_cause(*c)))
            .collect();
        match own.as_slice() {
            [one] => return Ok(*one),
            [] => {}
            _ => {
                return Err(self
                    .refuse(&format!("{member}: несколько категорий"))
                    .into());
            }
        }
        if info.description.is_empty() {
            return Ok(Category::OtherError);
        }
        if raised {
            return Ok(Category::ExceptionRaisedFromScript);
        }
        let mut cause = info.cause.as_deref();
        while let Some(c) = cause {
            if USER.iter().any(|u| c.categories.contains(*u)) {
                return Err(self.refuse(&format!("{member}: категория причины")).into());
            }
            cause = c.cause.as_deref();
        }
        Ok(Category::OtherError)
    }

    fn user_texts(
        &self,
        info: &ErrorInfo,
        lang: Lang,
        member: &str,
    ) -> CallResult<(String, Option<&'static str>)> {
        let category = self.user_category(info, member)?;
        let described = || {
            let mut out = String::new();
            escape(&info.description.to_string_lossy(), &mut out);
            out
        };
        let unexpected = || {
            let mut out = String::new();
            escape(text_key(UNEXPECTED, lang).unwrap_or_default(), &mut out);
            out
        };
        let template = |key: &str| text_key(key, lang);
        Ok(match category {
            Category::ExceptionRaisedFromScript => (described(), None),
            Category::NetworkError => (
                described(),
                template("backbas:IDS_ERRORINFO_INET_MESSAGETEMPLATE"),
            ),
            Category::AccessViolation => (
                described(),
                template("backbas:IDS_ERRORINFO_RIGHTS_MESSAGETEMPLATE"),
            ),
            Category::SessionError => (
                described(),
                template("backbas:IDS_ERRORINFO_SEANCE_MESSAGETEMPLATE"),
            ),
            Category::LocalFileAccessError => (
                described(),
                template("backbas:IDS_ERRORINFO_LOCALFILE_MESSAGETEMPLATE"),
            ),
            Category::ConfigurationError | Category::OtherError => (
                unexpected(),
                template("backbas:IDS_ERRORINFO_OTHER_MESSAGETEMPLATE"),
            ),
            other => {
                return Err(self
                    .refuse(&format!("{member}: категория {}", other.name_ru()))
                    .into());
            }
        })
    }
}

fn info_arg(ex: &mut Execution, args: &[Arg]) -> CallResult<Rc<ErrorInfo>> {
    let v = crate::bind::arg_value(ex, args.first())?;
    error_info_of(&v).ok_or_else(|| crate::bind::type_mismatch(1).into())
}

impl HostObject for Manager {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(self.ty, m).into())
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        let info = catalog().type_info(self.ty);
        Ok(Some(Str::from(match ex.script_variant() {
            Lang::Ru => info.name_ru.as_str(),
            Lang::En => info.name_en.as_str(),
        })))
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        let name = self.member_name(m).unwrap_or_default();
        Err(HostError::key(msg::PROP_NOT_FOUND)
            .with_arg(name)
            .raw()
            .into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        let lang = ex.lang();
        match self.member_name(m) {
            Some("КраткоеПредставлениеОшибки") => {
                let info = info_arg(ex, args)?;
                Ok(Value::String(Str::from(brief_text(&info, lang))))
            }
            Some("ПодробноеПредставлениеОшибки") => {
                let info = info_arg(ex, args)?;
                let mut text = info.detailed(ex.env().compat(), lang);
                if text.is_empty() {
                    text = text_key(UNEXPECTED, lang).unwrap_or_default().to_string();
                }
                Ok(Value::String(Str::from(text)))
            }
            Some(member @ "КатегорияОшибкиДляПользователя") => {
                let info = info_arg(ex, args)?;
                let c = self.user_category(&info, member)?;
                Ok(bsl_vm::category_value(c))
            }
            Some(member @ "ПредставлениеОшибкиДляПользователя") =>
            {
                let info = info_arg(ex, args)?;
                let (text, _) = self.user_texts(&info, lang, member)?;
                Ok(new_formatted(text))
            }
            Some(member @ "СообщениеОбОшибкеДляПользователя") => {
                let info = info_arg(ex, args)?;
                let (text, template) = self.user_texts(&info, lang, member)?;
                Ok(new_formatted(match template {
                    Some(t) => t.replace("{param}", &text),
                    None => text,
                }))
            }
            Some(member @ ("ПолучитьНастройкиПользователя" | "ПолучитьОбщиеНастройки")) =>
            {
                if !args.is_empty() {
                    return Err(self.refuse(&format!("{member}: с параметрами")).into());
                }
                crate::errproc_settings::new_settings().ok_or_else(|| self.refuse(member).into())
            }
            Some("ПоказатьИнформациюОбОшибке") => {
                Err(HostError::key(NOT_ON_SERVER).into())
            }
            _ => Err(not_implemented(self.ty, m).into()),
        }
    }
}
