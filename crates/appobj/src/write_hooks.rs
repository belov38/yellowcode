use crate::events::{self, Event};
use crate::objects::ObjectInstance;
use bsl_vm::{Arg, CallResult, Execution, Value};
use std::rc::Rc;

pub(crate) struct WriteCtx<'a> {
    pub(crate) inst: &'a Rc<ObjectInstance>,
    pub(crate) is_new: bool,
    pub(crate) loading: bool,
    pub(crate) document: Option<DocumentModes>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DocWrite {
    Write,
    Post,
    Unpost,
    Mark(bool),
}

pub(crate) struct DocumentModes {
    pub(crate) write: Value,
    pub(crate) posting: Value,
    pub(crate) op: DocWrite,
}

impl DocumentModes {
    pub(crate) fn post(&self) -> bool {
        self.op == DocWrite::Post
    }

    pub(crate) fn real_time(&self) -> bool {
        self.post()
            && bsl_stdlib::enums::as_enum_value(&self.posting)
                .is_some_and(|e| e.name_ru() == "Оперативный")
    }

    pub(crate) fn unposts(&self) -> bool {
        self.op == DocWrite::Unpost || self.op == DocWrite::Mark(true)
    }

    pub(crate) fn undoing(op: DocWrite) -> Result<DocumentModes, bsl_vm::HostError> {
        let value = |t: &str, v: &str| {
            bsl_stdlib::api::system_enum_value(t, v).ok_or_else(|| {
                bsl_vm::HostError::text(
                    &format!("internal: no system enumeration value {t}.{v}"),
                    &format!("internal: no system enumeration value {t}.{v}"),
                )
            })
        };
        Ok(DocumentModes {
            write: value("РежимЗаписиДокумента", "ОтменаПроведения")?,
            posting: value("РежимПроведенияДокумента", "Неоперативный")?,
            op,
        })
    }

    fn left(
        &self,
        inst: &ObjectInstance,
        [write, posting]: [Value; 2],
    ) -> CallResult<Option<DocumentModes>> {
        let refuse = |what: &str| -> bsl_vm::CallError {
            bsl_vm::HostError::not_implemented(&inst.type_name(), &format!("Записать: {what}"))
                .into()
        };
        let same_posting = events::same_enum_value(Some(&posting), &self.posting);
        let posting_known = || {
            bsl_stdlib::enums::as_enum_value(&posting)
                .is_some_and(|e| Some(e.type_idx()) == mode_type(&self.posting))
        };
        if events::same_enum_value(Some(&write), &self.write) {
            if same_posting || !self.post() {
                return Ok(None);
            }
            if !posting_known() {
                return Err(refuse(
                    "РежимПроведения в ПередЗаписью не РежимПроведенияДокумента",
                ));
            }
            return Ok(Some(DocumentModes {
                write,
                posting,
                op: self.op,
            }));
        }
        let op = match bsl_stdlib::enums::as_enum_value(&write) {
            Some(e) if Some(e.type_idx()) == mode_type(&self.write) => match e.name_ru() {
                "Запись" => DocWrite::Write,
                "Проведение" => DocWrite::Post,
                "ОтменаПроведения" => DocWrite::Unpost,
                other => return Err(refuse(&format!("РежимЗаписиДокумента.{other}"))),
            },
            _ => return Err(refuse("РежимЗаписи в ПередЗаписью не РежимЗаписиДокумента")),
        };
        if op == DocWrite::Post && !same_posting && !posting_known() {
            return Err(refuse(
                "РежимПроведения в ПередЗаписью не РежимПроведенияДокумента",
            ));
        }
        Ok(Some(DocumentModes { write, posting, op }))
    }
}

fn mode_type(mode: &Value) -> Option<platform_catalog::TypeIdx> {
    bsl_stdlib::enums::as_enum_value(mode).map(|e| e.type_idx())
}

pub(crate) fn post(
    ex: &mut Execution,
    ctx: &WriteCtx<'_>,
    r: crate::values::refs::RefValue,
) -> CallResult<Vec<Value>> {
    match &ctx.document {
        Some(m) if m.post() => crate::posting::post(ex, ctx.inst, &m.posting, r, ctx.is_new),
        _ => Ok(Vec::new()),
    }
}

pub(crate) fn before_write(ex: &mut Execution, ctx: &mut WriteCtx<'_>) -> CallResult<()> {
    match &ctx.document {
        Some(m) => {
            let left = events::writing_document(
                ex,
                ctx.inst,
                Event::BeforeWrite,
                &m.write,
                &m.posting,
                ctx.is_new,
            )?;
            if let Some(modes) = m.left(ctx.inst, left)? {
                crate::write::admit_changed_modes(ex, ctx.inst, &modes)?;
                ctx.document = Some(modes);
            }
            Ok(())
        }
        None => events::writing(ex, ctx.inst, Event::BeforeWrite),
    }
}

pub(crate) fn assign_code(ex: &mut Execution, ctx: &WriteCtx<'_>) -> CallResult<()> {
    if ctx.document.is_some() {
        return crate::codes::assign_number(ex, ctx);
    }
    if ctx.inst.app.model().obj(ctx.inst.obj).kind == crate::model::ObjKind::Task {
        crate::codes::check_task_date(ex, ctx)?;
        return crate::codes::assign_task_number(ex, ctx);
    }
    let layout = crate::codes::Layout::of(&ctx.inst.app, ctx.inst.obj)?;
    crate::write_checks::check_predefined_name(ex, ctx, &layout)?;
    crate::codes::assign(ex, ctx)
}

pub(crate) fn check_write(ex: &mut Execution, ctx: &WriteCtx<'_>) -> CallResult<()> {
    if ctx.document.is_some() {
        crate::write_checks::check_document_date(ex, ctx)?;
        return crate::codes::check_unique_number(ex, ctx);
    }
    if ctx.inst.app.model().obj(ctx.inst.obj).kind == crate::model::ObjKind::BusinessProcess {
        crate::write_checks::check_document_date(ex, ctx)?;
    }
    if ctx.inst.app.model().obj(ctx.inst.obj).kind == crate::model::ObjKind::Task {
        crate::codes::check_unique_task_number(ex, ctx)?;
    }
    let layout = crate::codes::Layout::of(&ctx.inst.app, ctx.inst.obj)?;
    crate::codes::check_unique(ex, ctx)?;
    crate::write_checks::check_owner(ex, ctx, &layout)?;
    crate::write_checks::check_hierarchy(ex, ctx, &layout)
}

pub(crate) fn on_write(ex: &mut Execution, ctx: &WriteCtx<'_>) -> CallResult<()> {
    match &ctx.document {
        Some(m) => events::writing_document(
            ex,
            ctx.inst,
            Event::OnWrite,
            &m.write,
            &m.posting,
            ctx.is_new,
        )
        .map(drop),
        None => events::writing(ex, ctx.inst, Event::OnWrite),
    }
}

pub(crate) fn after_copy(
    ex: &mut Execution,
    copy: &Rc<ObjectInstance>,
    source: &ObjectInstance,
) -> CallResult<()> {
    events::on_copy(ex, copy, &source.rc()?)
}

pub(crate) fn delete(
    ex: &mut Execution,
    inst: &ObjectInstance,
    member: &str,
    args: &[Arg],
) -> CallResult<Value> {
    if member == "Удалить" {
        crate::delete::delete(ex, inst)
    } else {
        crate::delete::set_mark(ex, inst, args)
    }
}
