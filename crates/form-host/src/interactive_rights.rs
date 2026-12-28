use bsl_vm::error::{Category, CategorySet};
use bsl_vm::{Exception, Execution, HostError, Value};

use crate::form::ServerFormObject;
use crate::open::{PostingAsked, PostingMode};

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    pub reason: &'static str,
    pub text: &'static str,
}

static NO_NEW: Refused = Refused {
    reason: "-26",
    text: "Недостаточно прав для создания",
};
static NO_EDIT: Refused = Refused {
    reason: "-27",
    text: "Недостаточно прав для редактирования",
};
static NO_UNPOST: Refused = Refused {
    reason: "-28",
    text: "Недостаточно прав для отмены проведения",
};
static NO_POSTED: Refused = Refused {
    reason: "-29",
    text: "Недостаточно прав для изменения проведенных",
};
static NO_POST: Refused = Refused {
    reason: "-30",
    text: "Недостаточно прав для проведения",
};
static NO_REGULAR: Refused = Refused {
    reason: "-31",
    text: "Недостаточно прав для неоперативного проведения",
};

impl Refused {
    pub(crate) fn by_text(text: &str) -> Option<&'static Refused> {
        [
            &NO_NEW,
            &NO_EDIT,
            &NO_UNPOST,
            &NO_POSTED,
            &NO_POST,
            &NO_REGULAR,
        ]
        .into_iter()
        .find(|r| r.text == text)
    }

    pub(crate) fn error(&self) -> HostError {
        let mut e = HostError::text(self.text, self.text);
        e.categories = Some(CategorySet::of(&[Category::AccessViolation]));
        e
    }
}

pub(crate) fn given(ex: &mut Execution, md: &Value, right: &str) -> Result<bool, Exception> {
    appobj::unhindered(ex, md, right).map_err(|e| ex.call_error(e))
}

pub(crate) fn of_form_write(
    ex: &mut Execution,
    form: &ServerFormObject,
    object: &Value,
    (new, record_set, record): (bool, bool, bool),
    mode: Option<&str>,
    asked: PostingAsked,
) -> Result<Option<&'static Refused>, Exception> {
    let of_object = crate::data::applied_name(ex, object).is_some_and(|n| n.contains("Объект."));
    if record || !(of_object || record_set) {
        return Ok(None);
    }
    let md = ex.call_method(object, "Метаданные", &mut [], true)?;
    if new && !record_set {
        if !given(ex, &md, "ИнтерактивноеДобавление")? {
            return Ok(Some(&NO_NEW));
        }
    } else {
        if !given(ex, &md, "Редактирование")? {
            return Ok(Some(&NO_EDIT));
        }
        if mode.is_some()
            && matches!(ex.get_member(object, "Проведен"), Ok(Value::Bool(true)))
            && !given(ex, &md, "ИнтерактивноеИзменениеПроведенных")?
        {
            return Ok(Some(&NO_POSTED));
        }
    }
    match mode {
        Some("Posting") => {
            if !given(ex, &md, "ИнтерактивноеПроведение")? {
                return Ok(Some(&NO_POST));
            }
            if crate::open::allows_real_time(ex, object)? == Some(true)
                && matches!(
                    crate::open::posting_mode(ex, form, object, asked)?,
                    PostingMode::Regular
                )
                && !given(ex, &md, "ИнтерактивноеПроведениеНеОперативное")?
            {
                return Ok(Some(&NO_REGULAR));
            }
        }
        Some("UndoPosting") if !given(ex, &md, "ИнтерактивнаяОтменаПроведения")? =>
        {
            return Ok(Some(&NO_UNPOST));
        }
        _ => {}
    }
    Ok(None)
}

pub(crate) fn of_list_posting(
    ex: &mut Execution,
    reference: &Value,
    post: bool,
) -> Result<Option<&'static Refused>, Exception> {
    let md = ex.call_method(reference, "Метаданные", &mut [], true)?;
    let (right, refusal) = if post {
        ("ИнтерактивноеПроведение", &NO_POST)
    } else {
        ("ИнтерактивнаяОтменаПроведения", &NO_UNPOST)
    };
    Ok((!given(ex, &md, right)?).then_some(refusal))
}

pub(crate) fn of_list_regular(
    ex: &mut Execution,
    reference: &Value,
) -> Result<Option<&'static Refused>, Exception> {
    let md = ex.call_method(reference, "Метаданные", &mut [], true)?;
    Ok((!given(ex, &md, "ИнтерактивноеПроведениеНеОперативное")?).then_some(&NO_REGULAR))
}
