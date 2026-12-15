use std::any::Any;
use std::rc::Rc;

use bsl_prim::Str;
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, MemberKind, TypeId,
    Value as VmValue,
};
use onec_client::Value;

use super::values::arg_value;
use super::{WeakShared, host_data, items, stop, value_list};

pub(crate) const HELP_TOPIC_PREFIX: &str = "v8mnghelp://help/topics/";

pub(crate) const FALLBACK_TOPIC: &str = "v8help/frame/form_common";

pub(crate) fn convert_link(link: &str, for_show: bool) -> String {
    if for_show {
        if link.contains("://") {
            link.to_string()
        } else {
            format!("{HELP_TOPIC_PREFIX}{link}")
        }
    } else if let Some(rest) = link.strip_prefix(HELP_TOPIC_PREFIX) {
        rest.to_string()
    } else if let Some((scheme, rest)) = link.split_once("://") {
        format!("{scheme}/{rest}")
    } else {
        link.to_string()
    }
}

pub(super) fn value(bridge: &WeakShared, ty: TypeId) -> VmValue {
    VmValue::Object(Rc::new(HelpExtObj {
        bridge: bridge.clone(),
        ty,
    }))
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Method {
    InitializeContent,
    LoadSettings,
    ShowTopic,
    ConvertLink,
    StoreSettings,
}

const METHODS: &[(&str, Method, bool, u16, u16)] = &[
    ("initializecontent", Method::InitializeContent, false, 1, 1),
    ("loadsettings", Method::LoadSettings, false, 2, 2),
    ("showtopic", Method::ShowTopic, true, 1, 1),
    ("convertlink", Method::ConvertLink, true, 2, 2),
    ("storesettings", Method::StoreSettings, false, 2, 2),
];

struct HelpExtObj {
    bridge: WeakShared,
    ty: TypeId,
}

impl HelpExtObj {
    fn method(m: MemberId) -> Option<Method> {
        METHODS.get(usize::try_from(m.0).ok()?).map(|x| x.1)
    }
}

impl HostObject for HelpExtObj {
    fn type_id(&self) -> TypeId {
        self.ty
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn find_member_guarded(
        &self,
        ex: &mut Execution,
        name: &str,
    ) -> Result<Option<MemberId>, bsl_vm::Exception> {
        let folded = name.to_lowercase();
        match METHODS.iter().position(|(n, ..)| *n == folded) {
            Some(i) => Ok(Some(MemberId(u32::try_from(i).unwrap_or(u32::MAX)))),
            None => Err(stop(
                ex,
                &format!(
                    "HelpExtObj.{name}: this method of the help helper is not supported on this client (not implemented)"
                ),
                false,
            )),
        }
    }

    fn member_kind(&self, m: MemberId) -> Option<MemberKind> {
        let &(_, _, is_function, min_args, max_args) = METHODS.get(usize::try_from(m.0).ok()?)?;
        Some(MemberKind::Method {
            is_function,
            min_args,
            max_args: Some(max_args),
        })
    }

    fn get(&self, ex: &mut Execution, _: MemberId) -> CallResult<VmValue> {
        Err(CallError::Exc(stop(
            ex,
            "HelpExtObj: properties are not supported on this client",
            false,
        )))
    }

    fn set(&self, ex: &mut Execution, _: MemberId, _: VmValue) -> CallResult<()> {
        Err(CallError::Exc(stop(
            ex,
            "HelpExtObj: properties are not supported on this client",
            false,
        )))
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        let Some(method) = Self::method(m) else {
            return Err(HostError::text("Нет метода", "No method").into());
        };
        match method {
            Method::InitializeContent => {
                let bridge = self
                    .bridge
                    .upgrade()
                    .ok_or_else(|| HostError::text("Форма закрыта", "The form is closed"))?;
                let _ = bridge.borrow_mut().session.help_contents();
                Ok(VmValue::Undefined)
            }
            Method::LoadSettings => {
                for a in args.iter().take(2) {
                    let v = arg_value(ex, a)?;
                    if let VmValue::Object(o) = v {
                        items::clear_choice_list(&*o)?;
                    }
                }
                let bridge = self
                    .bridge
                    .upgrade()
                    .ok_or_else(|| HostError::text("Форма закрыта", "The form is closed"))?;
                let _ = bridge.borrow_mut().session.help_load_settings();
                Ok(VmValue::Undefined)
            }
            Method::ShowTopic => {
                let v = match args.first() {
                    Some(a) => arg_value(ex, a)?,
                    None => VmValue::Undefined,
                };
                let links: Vec<String> = match v {
                    VmValue::Object(o) => match value_list::list_of(&*o) {
                        Some(Value::ValueList(l)) => l
                            .items()
                            .iter()
                            .filter_map(|it| match &it.value {
                                Value::String(s) if !s.is_empty() => Some(s.clone()),
                                _ => None,
                            })
                            .collect(),
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                let bridge = self
                    .bridge
                    .upgrade()
                    .ok_or_else(|| HostError::text("Форма закрыта", "The form is closed"))?;
                for link in links {
                    let fetched = bridge.borrow_mut().session.help_topic(&link).map_err(|e| {
                        CallError::Exc(stop(ex, &format!("HelpExtObj.ShowTopic: {e}"), false))
                    })?;
                    if let Some(html) = fetched {
                        if let Some(d) = host_data(ex) {
                            d.help_topics.insert(link.clone(), html);
                        }
                        return Ok(VmValue::String(Str::from(link.as_str())));
                    }
                }
                Ok(VmValue::String(Str::from("")))
            }
            Method::ConvertLink => {
                let link = match args.first() {
                    Some(a) => match arg_value(ex, a)? {
                        VmValue::String(s) => s.to_string_lossy(),
                        _ => String::new(),
                    },
                    None => String::new(),
                };
                let for_show = match args.get(1) {
                    Some(a) => matches!(arg_value(ex, a)?, VmValue::Bool(true)),
                    None => false,
                };
                let out = convert_link(&link, for_show);
                Ok(VmValue::String(Str::from(out.as_str())))
            }
            Method::StoreSettings => Ok(VmValue::Undefined),
        }
    }
}
