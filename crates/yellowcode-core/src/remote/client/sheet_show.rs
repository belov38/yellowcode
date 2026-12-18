use std::any::Any;
use std::rc::Rc;

use bsl_vm::{Arg, CallResult, Execution, HostObject, MemberId, TypeId, Value as VmValue};

const FORM: &str = "sysForm:SpreadsheetDocumentForm";
const FORM_85: &str = "sysForm:SpreadsheetDocumentForm85";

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

const BUTTONS: [(&str, Look); 6] = [
    ("SpreadsheetDocumentBold", Look::Bold),
    ("SpreadsheetDocumentItalic", Look::Italic),
    ("SpreadsheetDocumentUnderline", Look::Underline),
    ("SpreadsheetDocumentAlignLeft", Look::Align("Left")),
    ("SpreadsheetDocumentAlignCenter", Look::Align("Center")),
    ("SpreadsheetDocumentAlignRight", Look::Align("Right")),
];

#[derive(Clone, Copy)]
enum Look {
    Bold,
    Italic,
    Underline,
    Align(&'static str),
}

impl ShownDoc {
    fn check_buttons(&self, ex: &mut Execution, form: &VmValue) {
        let Some(sheet) = sheet_doc::sheet_of(&VmValue::Object(self.inner.clone())) else {
            return;
        };
        let look = sheet.cell_look(0, 0);
        let Some(k) = form
            .as_object()
            .and_then(|o| o.as_any().downcast_ref::<super::form::FormObject>())
            .map(super::form::FormObject::index)
        else {
            return;
        };
        let Some(d) = super::host_data(ex) else {
            return;
        };
        let mut b = d.bridge.borrow_mut();
        let bb = &mut *b;
        if bb.session.is_interface_85() {
            return;
        }
        let run = match k {
            0 => &mut bb.run,
            _ => match bb.ui.forms.get_mut(k - 1) {
                Some(f) => &mut f.run,
                None => return,
            },
        };
        if bb.session.form_items(run).is_err() {
            return;
        }
        for (name, what) in BUTTONS {
            let on = match what {
                Look::Bold => look.bold,
                Look::Italic => look.italic,
                Look::Underline => look.underline,
                Look::Align(a) => look.align.as_deref() == Some(a),
            };
            let _ = run.set_item_local(
                name,
                onec_client::ItemProp::Check,
                onec_client::PropValue::Bool(on),
            );
        }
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
        let form_key =
            if super::host_data(ex).is_some_and(|d| d.bridge.borrow().session.is_interface_85()) {
                FORM_85
            } else {
                FORM
            };
        let form = super::windows::open_form_named(ex, form_key)?;
        if !matches!(form, VmValue::Undefined) {
            ex.set_member(&form, "Заголовок", VmValue::from(TITLE))?;
            self.check_buttons(ex, &form);
        }
        Ok(VmValue::Undefined)
    }
    fn find_member(&self, name: &str) -> Option<MemberId> {
        self.inner.find_member(name)
    }
}
