use crate::Application;
use crate::changes::{ChangeTable, NodeTable, node_arg, plans_of};
use crate::model::{ObjId, ObjKind};
use crate::txn::CallTxn;
use crate::values::refs::{RefValue, as_ref, ref_value};
use bsl_prim::{Number, Str};
use bsl_vm::{
    Arg, CallError, CallResult, Execution, HostError, HostObject, MemberId, ObjRef, TypeId, Value,
};
use ibschema::fields::FieldValue;
use ibschema::names::StdField;
use ibschema::storage::IndexId;
use ibschema::store::{Direction, RowHandle, WriteTxn};
use ibschema::values::RefId;
use ibschema::{Numeric, Row};
use platform_catalog::TypeIdx;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::ops::Bound;
use std::rc::Rc;
use std::sync::Arc;

const NS: &str = "http://v8.1c.ru/messages";
const PREFIX: &str = "v8msg";

const WRITER: &str = "ЗаписьСообщенияОбмена";
const READER: &str = "ЧтениеСообщенияОбмена";
const SELECTION: &str = "ВыборкаДанных";
const MANAGER: &str = "ПланыОбменаМенеджер";

fn internal(text: &str) -> HostError {
    HostError::text(&format!("internal: {text}"), &format!("internal: {text}"))
}

fn refusal(type_name: &str, what: &str) -> HostError {
    HostError::not_implemented(type_name, what)
}

fn catalog_type(name: &str) -> Result<TypeIdx, HostError> {
    platform_catalog::catalog()
        .find_type(name)
        .ok_or_else(|| internal(&format!("the catalog has no type {name}")))
}

fn member_ru(ty: TypeIdx, m: MemberId) -> String {
    crate::meta::member_name(platform_catalog::catalog(), ty, m)
        .map_or_else(|| m.0.to_string(), |(_, ru, _)| ru.to_string())
}

fn check_writer(
    ex: &mut Execution,
    app: &Application,
    type_name: &str,
    method: &str,
) -> CallResult<()> {
    if app.options().read_only_scope.is_some() {
        return Err(refusal(
            type_name,
            &format!("{method}: приложение только для чтения (read_scope)"),
        )
        .into());
    }
    if !crate::session::call_ctx(ex).is_some_and(|c| c.sess.user().no_users) {
        return Err(HostError::not_implemented("P6", "application write security provider").into());
    }
    Ok(())
}

struct NodeRow {
    id: RefId,
    code: String,
    sent: u64,
    received: u64,
    this: bool,
}

struct Nodes {
    plan: ObjId,
    t: NodeTable,
    code: usize,
    sent: usize,
    received: usize,
}

impl Nodes {
    fn of(app: &Application, plan: ObjId) -> Result<Nodes, HostError> {
        let t = NodeTable::of(app, plan)?;
        let ti = app
            .store()
            .storage()
            .try_table(t.table)
            .ok_or_else(|| internal("no table of the nodes"))?;
        let col = |f: StdField| {
            ti.field_by_std(f)
                .map(|id| usize::from(id.0))
                .ok_or_else(|| internal("a column of the table of the nodes"))
        };
        Ok(Nodes {
            plan,
            code: col(StdField::Code)?,
            sent: col(StdField::SentNo)?,
            received: col(StdField::ReceivedNo)?,
            t,
        })
    }

    fn parse(&self, row: &Row) -> Option<NodeRow> {
        let Some(FieldValue::Ref { id, .. }) = row.get(self.t.id) else {
            return None;
        };
        let code = match row.get(self.code) {
            Some(FieldValue::String(s)) => s.trim_end_matches(' ').to_string(),
            _ => String::new(),
        };
        Some(NodeRow {
            id: *id,
            code,
            sent: row.get(self.sent).and_then(cell_number).unwrap_or(0),
            received: row.get(self.received).and_then(cell_number).unwrap_or(0),
            this: crate::changes::is_this_node(row.get(self.t.predefined)),
        })
    }

    fn rows(&self, ex: &mut Execution, app: &Application) -> CallResult<Vec<NodeRow>> {
        let txn = CallTxn::of_call(ex);
        let mut view = crate::read::read_view(ex, txn.as_deref(), app)?;
        let rd = view.txn();
        let mut out = Vec::new();
        let rows = rd
            .scan(self.t.table)
            .map_err(|e| crate::read::store_call_error(ex, e))?;
        for item in rows {
            ex.charge(1)?;
            let (_, row) = item.map_err(|e| crate::read::store_call_error(ex, e))?;
            if let Some(n) = self.parse(&row) {
                out.push(n);
            }
        }
        Ok(out)
    }

    fn set_number(
        &self,
        ex: &mut Execution,
        app: &Application,
        id: RefId,
        sent: bool,
        n: u64,
    ) -> CallResult<()> {
        let col = if sent { self.sent } else { self.received };
        let key = [FieldValue::Ref {
            table: self.t.number,
            id,
        }];
        let value = FieldValue::Number(numeric(n)?);
        let node = RefValue { obj: self.plan, id };
        in_level(ex, app, Some(node), |w| {
            let found = {
                let mut it = w.range(
                    self.t.table,
                    IndexId::Id,
                    Bound::Included(&key[..]),
                    Bound::Included(&key[..]),
                    Direction::Forward,
                )?;
                it.next().transpose()?
            };
            if let Some((h, mut row)) = found
                && let Some(slot) = row.get_mut(col)
            {
                *slot = value.clone();
                w.update(self.t.table, h, &row)?;
            }
            Ok(())
        })
    }
}

fn cell_number(v: &FieldValue) -> Option<u64> {
    let FieldValue::Number(n) = v else {
        return None;
    };
    if n.is_negative() {
        return None;
    }
    let digits = n.digits();
    let int_len = digits.len().checked_sub(n.scale() as usize)?;
    let (int, frac) = digits.split_at(int_len);
    if frac.iter().any(|&d| d != 0) {
        return None;
    }
    int.iter().try_fold(0u64, |acc, &d| {
        acc.checked_mul(10)?.checked_add(u64::from(d))
    })
}

fn numeric(n: u64) -> Result<Numeric, HostError> {
    i64::try_from(n)
        .map(Numeric::from_i64)
        .map_err(|_| internal("a message number out of range"))
}

fn number_value(n: u64) -> Value {
    Value::Number(Number::from_i64(i64::try_from(n).unwrap_or(i64::MAX)))
}

fn arg_count(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.to_i64().and_then(|i| u64::try_from(i).ok()),
        _ => None,
    }
}

fn in_level(
    ex: &mut Execution,
    app: &Application,
    object: Option<RefValue>,
    f: impl FnOnce(&mut dyn WriteTxn) -> ibschema::store::StoreResult<()>,
) -> CallResult<()> {
    let txn =
        CallTxn::of_call(ex).ok_or_else(|| internal("a write of the exchange outside a call"))?;
    txn.check().map_err(|e| e.host())?;
    txn.begin();
    if let Some(r) = object {
        crate::commit_guard::guard(app, &txn, r.obj);
    }
    let logged = match txn.with_write(app, f) {
        Ok(()) => match object {
            Some(r) => crate::values::refs::ref_value(app, r)
                .map_err(Into::into)
                .and_then(|v| {
                    crate::event_log::data_event(ex, app, "_$Data$_.Update", r.obj, Some(v), None)
                }),
            None => {
                txn.no_data_event();
                Ok(())
            }
        },
        Err(e) => Err(e.call_error(ex)),
    };
    match logged {
        Ok(()) => txn.commit(app).map(drop).map_err(|e| e.call_error(ex)),
        Err(e) => {
            txn.note_failure(ex, &e);
            let _ = txn.rollback(app);
            Err(e)
        }
    }
}

fn call(ex: &mut Execution, obj: &Value, name: &str, args: Vec<Value>) -> CallResult<Value> {
    let mut args: Vec<Arg> = args.into_iter().map(Arg::Val).collect();
    Ok(ex.call_method(obj, name, &mut args, true)?)
}

fn proc_call(ex: &mut Execution, obj: &Value, name: &str, args: Vec<Value>) -> CallResult<()> {
    let mut args: Vec<Arg> = args.into_iter().map(Arg::Val).collect();
    ex.call_method(obj, name, &mut args, false)?;
    Ok(())
}

fn text(s: &str) -> Value {
    Value::String(Str::from(s))
}

fn start(ex: &mut Execution, xml: &Value, local: &str) -> CallResult<()> {
    proc_call(
        ex,
        xml,
        "ЗаписатьНачалоЭлемента",
        vec![text(&format!("{PREFIX}:{local}"))],
    )
}

fn element(ex: &mut Execution, xml: &Value, local: &str, value: &str) -> CallResult<()> {
    start(ex, xml, local)?;
    proc_call(ex, xml, "ЗаписатьТекст", vec![text(value)])?;
    proc_call(ex, xml, "ЗаписатьКонецЭлемента", vec![])
}

struct XmlNode {
    kind: String,
    local: String,
    ns: String,
    value: String,
}

fn string_member(ex: &mut Execution, xml: &Value, name: &str) -> CallResult<String> {
    match ex.get_member(xml, name)? {
        Value::String(s) => Ok(s.to_string_lossy()),
        _ => Ok(String::new()),
    }
}

fn current(ex: &mut Execution, xml: &Value) -> CallResult<XmlNode> {
    let kind = ex.get_member(xml, "ТипУзла")?;
    let kind = bsl_stdlib::enums::as_enum_value(&kind)
        .map(|e| e.name_en().to_string())
        .unwrap_or_default();
    let local = string_member(ex, xml, "ЛокальноеИмя")?;
    let ns = string_member(ex, xml, "URIПространстваИмен")?;
    let value = if kind == "Text" {
        string_member(ex, xml, "Значение")?
    } else {
        String::new()
    };
    Ok(XmlNode {
        kind,
        local,
        ns,
        value,
    })
}

fn next(ex: &mut Execution, xml: &Value) -> CallResult<Option<XmlNode>> {
    loop {
        if !matches!(call(ex, xml, "Прочитать", vec![])?, Value::Bool(true)) {
            return Ok(None);
        }
        let n = current(ex, xml)?;
        if !matches!(
            n.kind.as_str(),
            "Whitespace"
                | "Comment"
                | "XMLDeclaration"
                | "ProcessingInstruction"
                | "DocumentTypeDefinition"
        ) {
            return Ok(Some(n));
        }
    }
}

fn message_error(ru: &str, en: &str) -> CallError {
    HostError::text(ru, en).into()
}

struct Writing {
    xml: Value,
    plan: ObjId,
    node: RefId,
    number: u64,
    received: u64,
}

pub(crate) struct MessageWriter {
    app: Arc<Application>,
    ty: TypeIdx,
    writing: RefCell<Option<Writing>>,
    finished: Cell<bool>,
}

pub(crate) fn create_writer(app: &Arc<Application>) -> CallResult<Value> {
    Ok(Value::Object(Rc::new(MessageWriter {
        app: app.clone(),
        ty: catalog_type(WRITER)?,
        writing: RefCell::new(None),
        finished: Cell::new(false),
    })))
}

impl MessageWriter {
    fn begin(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        check_writer(ex, &self.app, WRITER, "НачатьЗапись")?;
        if self.writing.borrow().is_some() && !self.finished.get() {
            return Err(refusal(WRITER, "НачатьЗапись: запись не закончена").into());
        }
        let xml = crate::meta::arg_value(ex, args, 0)?;
        if xml.as_object().is_none() {
            return Err(crate::meta::type_mismatch(1).into());
        }
        let node_v = crate::meta::arg_value(ex, args, 1)?;
        let Some(r) = as_ref(&node_v) else {
            return Err(crate::meta::type_mismatch(2).into());
        };
        let app = &self.app;
        if app.model().obj(r.obj).kind != ObjKind::ExchangePlan {
            return Err(crate::meta::type_mismatch(2).into());
        }
        if r.id.is_nil() {
            return Err(refusal(WRITER, "НачатьЗапись: пустой узел").into());
        }
        let nodes = Nodes::of(app, r.obj)?;
        let rows = nodes.rows(ex, app)?;
        let Some(to) = rows.iter().find(|n| n.id == r.id) else {
            return Err(refusal(WRITER, "НачатьЗапись: узел, которого нет в базе").into());
        };
        if to.this {
            return Err(refusal(WRITER, "НачатьЗапись: этот узел").into());
        }
        let from = rows.iter().find(|n| n.this).ok_or_else(|| {
            refusal(
                WRITER,
                "НачатьЗапись: в таблице плана нет строки этого узла",
            )
        })?;
        if from.code.is_empty() {
            return Err(message_error(
                "Код узла не может быть пустым",
                "Node code cannot be empty",
            ));
        }
        if to.code.is_empty() {
            return Err(refusal(WRITER, "НачатьЗапись: пустой код получателя").into());
        }
        let number = to.sent.saturating_add(1);
        let plan_name = app.model().obj(r.obj).name.clone();
        start(ex, &xml, "Message")?;
        proc_call(
            ex,
            &xml,
            "ЗаписатьСоответствиеПространстваИмен",
            vec![text(PREFIX), text(NS)],
        )?;
        start(ex, &xml, "Header")?;
        element(ex, &xml, "ExchangePlan", &plan_name)?;
        element(ex, &xml, "To", &to.code)?;
        element(ex, &xml, "From", &from.code)?;
        element(ex, &xml, "MessageNo", &number.to_string())?;
        element(ex, &xml, "ReceivedNo", &to.received.to_string())?;
        proc_call(ex, &xml, "ЗаписатьКонецЭлемента", vec![])?;
        start(ex, &xml, "Body")?;
        *self.writing.borrow_mut() = Some(Writing {
            xml,
            plan: r.obj,
            node: r.id,
            number,
            received: to.received,
        });
        self.finished.set(false);
        Ok(())
    }

    fn end(&self, ex: &mut Execution) -> CallResult<()> {
        check_writer(ex, &self.app, WRITER, "ЗакончитьЗапись")?;
        let (xml, plan, node, number) = match &*self.writing.borrow() {
            Some(w) if !self.finished.get() => (w.xml.clone(), w.plan, w.node, w.number),
            _ => return Err(refusal(WRITER, "ЗакончитьЗапись: запись не начата").into()),
        };
        proc_call(ex, &xml, "ЗаписатьКонецЭлемента", vec![])?;
        proc_call(ex, &xml, "ЗаписатьКонецЭлемента", vec![])?;
        let nodes = Nodes::of(&self.app, plan)?;
        nodes.set_number(ex, &self.app, node, true, number)?;
        self.finished.set(true);
        Ok(())
    }

    fn started(&self) -> Option<ObjId> {
        if self.finished.get() {
            return None;
        }
        self.writing.borrow().as_ref().map(|w| w.plan)
    }
}

impl HostObject for MessageWriter {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            TypeId::of_catalog(self.ty),
        )))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_ru(self.ty, m);
        let w = self.writing.borrow();
        let Some(w) = w.as_ref() else {
            return Err(refusal(WRITER, &format!("{name}: до НачатьЗапись")).into());
        };
        match name.as_str() {
            "НомерСообщения" => Ok(number_value(w.number)),
            "НомерПринятого" => Ok(number_value(w.received)),
            "Получатель" => Ok(ref_value(
                &self.app,
                RefValue {
                    obj: w.plan,
                    id: w.node,
                },
            )?),
            "ЗаписьXML" => Ok(w.xml.clone()),
            _ => Err(refusal(WRITER, &name).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refusal(WRITER, &member_ru(self.ty, m)).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_ru(self.ty, m).as_str() {
            "НачатьЗапись" => self.begin(ex, args)?,
            "ЗакончитьЗапись" => self.end(ex)?,
            other => return Err(refusal(WRITER, other).into()),
        }
        Ok(Value::Undefined)
    }
}

struct Reading {
    xml: Value,
    plan: ObjId,
    sender: RefId,
    number: u64,
    received: u64,
}

pub(crate) struct MessageReader {
    app: Arc<Application>,
    ty: TypeIdx,
    reading: RefCell<Option<Reading>>,
    finished: Cell<bool>,
}

pub(crate) fn create_reader(app: &Arc<Application>) -> CallResult<Value> {
    Ok(Value::Object(Rc::new(MessageReader {
        app: app.clone(),
        ty: catalog_type(READER)?,
        reading: RefCell::new(None),
        finished: Cell::new(false),
    })))
}

fn bad_format() -> CallError {
    message_error("Неправильный формат сообщения", "Invalid message format")
}

fn expect_start(n: Option<XmlNode>, local: &str) -> CallResult<()> {
    match n {
        Some(n) if n.kind == "StartElement" && n.local == local && n.ns == NS => Ok(()),
        _ => Err(bad_format()),
    }
}

impl MessageReader {
    fn begin(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<()> {
        check_writer(ex, &self.app, READER, "НачатьЧтение")?;
        if self.reading.borrow().is_some() && !self.finished.get() {
            return Err(refusal(READER, "НачатьЧтение: чтение не закончено").into());
        }
        if !matches!(crate::meta::arg_value(ex, args, 1)?, Value::Undefined) {
            return Err(refusal(READER, "НачатьЧтение: ДопустимыйНомерСообщения").into());
        }
        let xml = crate::meta::arg_value(ex, args, 0)?;
        if xml.as_object().is_none() {
            return Err(crate::meta::type_mismatch(1).into());
        }
        expect_start(next(ex, &xml)?, "Message")?;
        expect_start(next(ex, &xml)?, "Header")?;
        let mut header: Vec<(String, String)> = Vec::new();
        loop {
            let Some(n) = next(ex, &xml)? else {
                return Err(bad_format());
            };
            if n.kind == "EndElement" && n.local == "Header" && n.ns == NS {
                break;
            }
            if n.kind != "StartElement" || n.ns != NS {
                return Err(bad_format());
            }
            let name = n.local;
            let mut value = String::new();
            loop {
                let Some(inner) = next(ex, &xml)? else {
                    return Err(bad_format());
                };
                match inner.kind.as_str() {
                    "Text" => value.push_str(&inner.value),
                    "EndElement" => break,
                    _ => return Err(bad_format()),
                }
            }
            header.push((name, value));
        }
        let field = |name: &str| {
            header
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        };
        let (Some(plan_name), Some(to), Some(from), Some(number), Some(received)) = (
            field("ExchangePlan"),
            field("To"),
            field("From"),
            field("MessageNo").and_then(|v| v.trim().parse::<u64>().ok()),
            field("ReceivedNo").and_then(|v| v.trim().parse::<u64>().ok()),
        ) else {
            return Err(bad_format());
        };
        let folded = bsl_prim::fold_name(plan_name);
        let app = &self.app;
        let plan = app
            .model()
            .objects
            .iter()
            .find(|o| o.kind == ObjKind::ExchangePlan && bsl_prim::fold_name(&o.name) == folded)
            .map(|o| o.id)
            .ok_or_else(|| {
                refusal(
                    READER,
                    "НачатьЧтение: план обмена, которого нет в конфигурации",
                )
            })?;
        let nodes = Nodes::of(app, plan)?;
        let rows = nodes.rows(ex, app)?;
        let this = rows.iter().find(|n| n.this).ok_or_else(|| {
            refusal(
                READER,
                "НачатьЧтение: в таблице плана нет строки этого узла",
            )
        })?;
        if this.code != to.trim_end_matches(' ') {
            return Err(message_error("Неизвестный получатель", "Unknown recipient"));
        }
        let from = from.trim_end_matches(' ');
        let Some(sender) = rows.iter().find(|n| !n.this && n.code == from) else {
            return Err(refusal(READER, "НачатьЧтение: неизвестный отправитель").into());
        };
        if number <= sender.received {
            return Err(message_error(
                "Номер сообщения меньше или равен номеру ранее принятого сообщения",
                "The message number is less than or equal to the number of the previously received message",
            ));
        }
        expect_start(next(ex, &xml)?, "Body")?;
        if next(ex, &xml)?.is_none() {
            return Err(bad_format());
        }
        *self.reading.borrow_mut() = Some(Reading {
            xml,
            plan,
            sender: sender.id,
            number,
            received,
        });
        self.finished.set(false);
        Ok(())
    }

    fn end(&self, ex: &mut Execution) -> CallResult<()> {
        check_writer(ex, &self.app, READER, "ЗакончитьЧтение")?;
        let (xml, plan, sender, number) = match &*self.reading.borrow() {
            Some(r) if !self.finished.get() => (r.xml.clone(), r.plan, r.sender, r.number),
            _ => return Err(refusal(READER, "ЗакончитьЧтение: чтение не начато").into()),
        };
        let mut n = current(ex, &xml)?;
        if n.kind == "Whitespace" {
            n = next(ex, &xml)?.ok_or_else(bad_format)?;
        }
        if !(n.kind == "EndElement" && n.local == "Body" && n.ns == NS) {
            return Err(refusal(
                READER,
                "ЗакончитьЧтение: чтение не дошло до конца тела сообщения",
            )
            .into());
        }
        let nodes = Nodes::of(&self.app, plan)?;
        let rows = nodes.rows(ex, &self.app)?;
        let received = rows
            .iter()
            .find(|r| r.id == sender)
            .map(|r| r.received)
            .ok_or_else(|| refusal(READER, "ЗакончитьЧтение: отправитель удалён"))?;
        if number > received {
            nodes.set_number(ex, &self.app, sender, false, number)?;
        }
        self.finished.set(true);
        Ok(())
    }
}

impl HostObject for MessageReader {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            TypeId::of_catalog(self.ty),
        )))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        let name = member_ru(self.ty, m);
        let r = self.reading.borrow();
        let Some(r) = r.as_ref() else {
            return Err(refusal(READER, &format!("{name}: до НачатьЧтение")).into());
        };
        match name.as_str() {
            "НомерСообщения" => Ok(number_value(r.number)),
            "НомерПринятого" => Ok(number_value(r.received)),
            "Отправитель" => Ok(ref_value(
                &self.app,
                RefValue {
                    obj: r.plan,
                    id: r.sender,
                },
            )?),
            "ЧтениеXML" => Ok(r.xml.clone()),
            _ => Err(refusal(READER, &name).into()),
        }
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refusal(READER, &member_ru(self.ty, m)).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match member_ru(self.ty, m).as_str() {
            "НачатьЧтение" => self.begin(ex, args)?,
            "ЗакончитьЧтение" => self.end(ex)?,
            other => return Err(refusal(READER, other).into()),
        }
        Ok(Value::Undefined)
    }
}

pub(crate) fn write_changes(
    ex: &mut Execution,
    app: &Arc<Application>,
    args: &[Arg],
) -> CallResult<Value> {
    let w = crate::meta::arg_value(ex, args, 0)?;
    let Some(writer) = w
        .as_object()
        .and_then(|o| o.as_any().downcast_ref::<MessageWriter>())
    else {
        return Err(crate::meta::type_mismatch(1).into());
    };
    let Some(plan) = writer.started() else {
        return Err(refusal(MANAGER, "ЗаписатьИзменения: запись сообщения не начата").into());
    };
    let model = app.model();
    let distributed = model
        .config
        .object(model.obj(plan).md)
        .is_none_or(|md| {
            !matches!(md.prop("DistributedInfoBase"), Some(md_model::Value::Bool(false)))
                && !matches!(md.prop("DistributedInfoBase"), Some(md_model::Value::Text(t)) if t == "false")
        });
    if distributed {
        return Err(refusal(
            MANAGER,
            "ЗаписатьИзменения: план обмена распределённой базы",
        )
        .into());
    }
    Err(message_error(
        "Узел не является узлом распределенной ИБ",
        "The node is not a node of a distributed infobase",
    ))
}

fn content(app: &Application, plan: ObjId) -> Vec<ObjId> {
    let model = app.model();
    let Some(items) = model
        .config
        .object(model.obj(plan).md)
        .and_then(|o| o.exchange_content())
    else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|i| {
            let md = i.object.id?;
            model.objects.iter().find(|o| o.md == md).map(|o| o.id)
        })
        .filter(|o| plans_of(app, *o).iter().any(|(p, _)| *p == plan))
        .collect()
}

pub(crate) fn delete_numbered(
    ex: &mut Execution,
    app: &Arc<Application>,
    plan: ObjId,
    node: (u32, RefId),
    n: &Value,
) -> CallResult<Value> {
    let Some(limit) = arg_count(n) else {
        return Err(crate::changes::refusal(
            "УдалитьРегистрациюИзменений: номер сообщения не целое неотрицательное число",
        )
        .into());
    };
    let objs = content(app, plan);
    let mut tables = Vec::new();
    for o in objs {
        if let Some(t) = ChangeTable::of(app, o)?
            && !tables.iter().any(|x: &ChangeTable<'_>| x.table == t.table)
        {
            tables.push(t);
        }
    }
    in_level(ex, app, None, |w| {
        for t in &tables {
            let mut doomed: Vec<RowHandle> = Vec::new();
            for item in w.scan(t.table)? {
                let (h, row) = item?;
                if !is_node(row.get(t.node), node) {
                    continue;
                }
                if row
                    .get(t.msg)
                    .and_then(cell_number)
                    .is_some_and(|m| m <= limit)
                {
                    doomed.push(h);
                }
            }
            for h in doomed {
                w.delete(t.table, h)?;
            }
        }
        Ok(())
    })?;
    Ok(Value::Undefined)
}

fn is_node(cell: Option<&FieldValue>, node: (u32, RefId)) -> bool {
    matches!(cell, Some(FieldValue::Ref { table, id }) if (*table, *id) == node)
}

pub(crate) fn select_changes(
    ex: &mut Execution,
    app: &Arc<Application>,
    args: &[Arg],
) -> CallResult<Value> {
    const METHOD: &str = "ВыбратьИзменения";
    check_writer(ex, app, MANAGER, METHOD)?;
    let node_v = crate::meta::arg_value(ex, args, 0)?;
    let (plan, node) = node_arg(ex, app, METHOD, &node_v)?;
    let number_v = crate::meta::arg_value(ex, args, 1)?;
    let Some(number) = arg_count(&number_v) else {
        return Err(crate::changes::refusal(&format!(
            "{METHOD}: номер сообщения не целое неотрицательное число"
        ))
        .into());
    };
    let all = content(app, plan);
    let filter = crate::meta::arg_value(ex, args, 2)?;
    let objs: Vec<ObjId> = match &filter {
        Value::Undefined => all,
        v => {
            let mut wanted = Vec::new();
            let mut push = |v: &Value| -> CallResult<()> {
                match crate::meta::key_of(v) {
                    Some(crate::meta::MdKey::Path(crate::model::MdPath::Object(o)))
                        if all.contains(&o) =>
                    {
                        wanted.push(o);
                        Ok(())
                    }
                    _ => {
                        Err(crate::changes::refusal(&format!("{METHOD}: фильтр этого вида")).into())
                    }
                }
            };
            match bsl_stdlib::array_items(v) {
                Some(items) => {
                    for i in &items {
                        push(i)?;
                    }
                }
                None => push(v)?,
            }
            all.into_iter().filter(|o| wanted.contains(o)).collect()
        }
    };
    let mut tables: Vec<(ObjId, ChangeTable<'_>)> = Vec::new();
    for o in objs {
        let kind = app.model().obj(o).kind;
        if !matches!(
            kind,
            ObjKind::Catalog | ObjKind::Document | ObjKind::Constant | ObjKind::InformationRegister
        ) {
            return Err(crate::changes::refusal(&format!(
                "{METHOD}: данные вида {}",
                kind.name(platform_catalog::messages::Lang::Ru)
            ))
            .into());
        }
        if let Some(t) = ChangeTable::of(app, o)? {
            tables.push((o, t));
        }
    }
    let msg = FieldValue::Number(numeric(number)?);
    let mut items: Vec<(ObjId, Row)> = Vec::new();
    in_level(ex, app, None, |w| {
        for (o, t) in &tables {
            let mut fresh: Vec<(RowHandle, Row)> = Vec::new();
            for item in w.scan(t.table)? {
                let (h, row) = item?;
                if !is_node(row.get(t.node), node) {
                    continue;
                }
                if matches!(row.get(t.msg), Some(FieldValue::Null) | None) {
                    fresh.push((h, row.clone()));
                }
                items.push((*o, row));
            }
            for (h, mut row) in fresh {
                if let Some(slot) = row.get_mut(t.msg) {
                    *slot = msg.clone();
                }
                w.update(t.table, h, &row)?;
            }
        }
        Ok(())
    })?;
    crate::read_budget::reserve(
        ex,
        crate::read_budget::slots::<(ObjId, Row)>(items.len()).saturating_add(
            items
                .iter()
                .map(|(_, r)| crate::read_budget::slots::<FieldValue>(r.len()))
                .sum(),
        ),
    )?;
    let selection = ChangeSelection {
        app: app.clone(),
        ty: catalog_type(SELECTION)?,
        items,
        at: Cell::new(None),
    };
    Ok(Value::Object(Rc::new(selection) as ObjRef))
}

struct ChangeSelection {
    app: Arc<Application>,
    ty: TypeIdx,
    items: Vec<(ObjId, Row)>,
    at: Cell<Option<usize>>,
}

impl ChangeSelection {
    fn get_data(&self, ex: &mut Execution) -> CallResult<Value> {
        let Some(i) = self.at.get() else {
            return Err(refusal(SELECTION, "Получить: до Следующий").into());
        };
        let Some((obj, row)) = self.items.get(i) else {
            return Err(refusal(SELECTION, "Получить: после конца выборки").into());
        };
        let app = &self.app;
        let def = app.model().obj(*obj);
        let t = ChangeTable::of(app, *obj)?
            .ok_or_else(|| internal("a selected object without a table of changes"))?;
        match def.kind {
            ObjKind::Catalog | ObjKind::Document => {
                let id = t
                    .key_columns()
                    .find_map(|(i, _)| match row.get(i) {
                        Some(FieldValue::Ref { id, .. }) => Some(*id),
                        _ => None,
                    })
                    .ok_or_else(|| internal("a row of changes without a reference"))?;
                let r = ref_value(app, RefValue { obj: *obj, id })?;
                let o = call(ex, &r, "ПолучитьОбъект", vec![])?;
                if matches!(o, Value::Undefined) {
                    return Err(refusal(SELECTION, "Получить: удаление объекта").into());
                }
                Ok(o)
            }
            ObjKind::Constant => {
                let m = crate::managers::constants::ValueManager::create(ex, app, *obj)?;
                proc_call(ex, &m, "Прочитать", vec![])?;
                Ok(m)
            }
            ObjKind::InformationRegister => {
                if def.behavior.write_mode != Some(crate::model::InfoRegWriteMode::Independent) {
                    return Err(
                        refusal(SELECTION, "Получить: регистр, подчинённый регистратору").into(),
                    );
                }
                let mut key = Vec::new();
                for (i, f) in t.key_columns() {
                    let fd = def
                        .fields
                        .iter()
                        .find(|d| match f.std {
                            Some(StdField::Period) => d.std == Some(crate::model::StdAttr::Period),
                            _ => f.md.is_some() && d.md == f.md,
                        })
                        .ok_or_else(|| {
                            refusal(SELECTION, &format!("Получить: поле ключа {}", f.name))
                        })?;
                    if fd.types.single().is_none() {
                        return Err(refusal(SELECTION, "Получить: составной тип поля ключа").into());
                    }
                    let cell = row
                        .get(i)
                        .ok_or_else(|| internal("a short row of changes"))?;
                    key.push((
                        fd.name.clone(),
                        crate::values::field::from_field(app, fd, cell)?,
                    ));
                }
                let set = crate::recordset::create_set(ex, app, *obj)?;
                let filter = ex.get_member(&set, "Отбор")?;
                for (name, v) in key {
                    let item = ex.get_member(&filter, &name)?;
                    proc_call(ex, &item, "Установить", vec![v])?;
                }
                proc_call(ex, &set, "Прочитать", vec![])?;
                Ok(set)
            }
            other => Err(refusal(
                SELECTION,
                &format!(
                    "Получить: данные вида {}",
                    other.name(platform_catalog::messages::Lang::Ru)
                ),
            )
            .into()),
        }
    }
}

impl HostObject for ChangeSelection {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ty)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn presentation(&self, ex: &mut Execution) -> CallResult<Option<Str>> {
        Ok(Some(crate::managers::kind_manager_string(
            ex,
            TypeId::of_catalog(self.ty),
        )))
    }

    fn get(&self, _ex: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(refusal(SELECTION, &member_ru(self.ty, m)).into())
    }

    fn set(&self, _ex: &mut Execution, m: MemberId, _v: Value) -> CallResult<()> {
        Err(refusal(SELECTION, &member_ru(self.ty, m)).into())
    }

    fn call(&self, ex: &mut Execution, m: MemberId, _args: &mut [Arg]) -> CallResult<Value> {
        match member_ru(self.ty, m).as_str() {
            "Следующий" => {
                let next = self.at.get().map_or(0, |i| i.saturating_add(1));
                let more = next < self.items.len();
                self.at.set(Some(next.min(self.items.len())));
                Ok(Value::Bool(more))
            }
            "Получить" => self.get_data(ex),
            "Сбросить" => {
                self.at.set(None);
                Ok(Value::Undefined)
            }
            other => Err(refusal(SELECTION, other).into()),
        }
    }
}
