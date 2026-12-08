use std::any::Any;
use std::rc::Rc;

use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, TypeId, Value as VmValue};

const FORM: &str = "sysForm:SpreadsheetDocumentForm";

const TITLE: &str = "Таблица";

pub(super) fn shown_document(inner: VmValue) -> VmValue {
    match &inner {
        VmValue::Object(o) => VmValue::Object(Rc::new(ShownDoc { inner: o.clone() })),
        _ => inner,
    }
}

struct ShownDoc {
    inner: Rc<dyn HostObject>,
}

impl ShownDoc {
    fn method_name(&self, m: MemberId) -> &'static str {
        let catalog = platform_catalog::catalog();
        let Some(t) = catalog.find_type("SpreadsheetDocument") else {
            return "";
        };
        let info = catalog.type_info(t);
        usize::try_from(m.0)
            .ok()
            .and_then(|i| i.checked_sub(info.properties.len()))
            .and_then(|i| info.methods.get(i))
            .map_or("", |x| x.name_en.as_str())
    }
}

impl HostObject for ShownDoc {
    fn type_id(&self) -> TypeId {
        HostObject::type_id(&*self.inner)
    }
    fn as_any(&self) -> &dyn Any {
        self.inner.as_any()
    }
    fn get(&self, ex: &mut Execution, m: MemberId) -> CallResult<VmValue> {
        self.inner.get(ex, m)
    }
    fn set(&self, ex: &mut Execution, m: MemberId, v: VmValue) -> CallResult<()> {
        self.inner.set(ex, m, v)
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<VmValue> {
        if self.method_name(m) != "Show" {
            return self.inner.call(ex, m, args);
        }
        let mut given = false;
        for i in 0..args.len() {
            given |= !matches!(super::ui::arg(ex, args, i)?, VmValue::Undefined);
        }
        if given {
            return Err(super::refused(ex, "ТабличныйДокумент", "Показать (параметры)").into());
        }
        let form = super::windows::open_form_named(ex, FORM)?;
        if !matches!(form, VmValue::Undefined) {
            ex.set_member(&form, "Заголовок", VmValue::from(TITLE))?;
        }
        Ok(VmValue::Undefined)
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.inner.find_member(name)
    }
}
