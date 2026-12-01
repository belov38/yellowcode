use crate::bind::arg_value;
use crate::collections::{
    ctor_not_implemented, method_name, not_implemented, property_name, property_ru, type_name_ru,
};
use crate::enums::{as_enum_value, enum_value, type_by_id};
use crate::serial::codec::{InternalReader, InternalWriter, ValueCodec};
use brace::Node;
use bsl_prim::{BslDate, Str};
use bsl_vm::{
    Arg, CallResult, Exception, Execution, HostError, HostObject, MemberId, ObjRef, Registry,
    TypeId, TypeImpl, Value,
};
use platform_catalog::TypeIdx;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

struct Types {
    message: TypeIdx,
    addresses: TypeIdx,
    address: TypeIdx,
    texts: TypeIdx,
    text: TypeIdx,
    attachments: TypeIdx,
    attachment: TypeIdx,
    text_type: TypeIdx,
    importance: TypeIdx,
    non_ascii: TypeIdx,
    parse_status: TypeIdx,
    attachment_mode: TypeIdx,
}

fn types() -> Option<&'static Types> {
    static T: OnceLock<Option<Types>> = OnceLock::new();
    T.get_or_init(|| {
        Some(Types {
            message: type_by_id("InternetMailMessage")?,
            addresses: type_by_id("InternetMailAddresses")?,
            address: type_by_id("InternetMailAddress")?,
            texts: type_by_id("InternetMailTexts")?,
            text: type_by_id("InternetMailText")?,
            attachments: type_by_id("InternetMailAttachments")?,
            attachment: type_by_id("InternetMailAttachment")?,
            text_type: type_by_id("InternetMailTextType")?,
            importance: type_by_id("InternetMailMessageImportance")?,
            non_ascii: type_by_id("InternetMailMessageNonASCIISymbolsEncodingMode")?,
            parse_status: type_by_id("InternetMailMessageParseStatus")?,
            attachment_mode: type_by_id("InternetMailAttachmentEncodingMode")?,
        })
    })
    .as_ref()
}

fn refuse(t: TypeIdx, what: &str) -> HostError {
    HostError::not_implemented(type_name_ru(t), what)
}

fn type_name(t: TypeIdx) -> CallResult<Option<Str>> {
    Ok(Some(Str::from(type_name_ru(t))))
}

fn text_of(t: TypeIdx, prop: &str, v: Value) -> CallResult<Str> {
    match v {
        Value::String(s) => Ok(s),
        _ => Err(refuse(t, &format!("{prop}: значение не строка")).into()),
    }
}

fn the_enum(t: TypeIdx, name: &str) -> CallResult<Value> {
    enum_value(t, name).ok_or_else(|| refuse(t, name).into())
}

struct Fields {
    subject: Str,
    sender_name: Str,
    organization: Str,
    encoding: Str,
    importance: Option<Value>,
    non_ascii: Option<Value>,
    delivery_receipt: bool,
    read_receipt: bool,
}

#[derive(Default)]
struct Nest {
    attached: Cell<bool>,
    holds_message: Cell<bool>,
}

struct Message {
    t: &'static Types,
    nest: Rc<Nest>,
    fields: RefCell<Fields>,
    sender: RefCell<Value>,
    to: Value,
    cc: Value,
    bcc: Value,
    reply_to: Value,
    read_receipt_addresses: Value,
    texts: Value,
    attachments: Value,
    uid: Value,
}

impl HostObject for Message {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.message)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let f = self.fields.borrow();
        let s = |s: &Str| Ok(Value::String(s.clone()));
        let empty = || Ok(Value::from(""));
        match property_name(self.t.message, m) {
            Some("Subject") => s(&f.subject),
            Some("SenderName") => s(&f.sender_name),
            Some("Organization") => s(&f.organization),
            Some("Encoding") => s(&f.encoding),
            Some("Categories" | "MessageID" | "Header") => empty(),
            Some("From") => Ok(self.sender.borrow().clone()),
            Some("To") => Ok(self.to.clone()),
            Some("Cc") => Ok(self.cc.clone()),
            Some("Bcc") => Ok(self.bcc.clone()),
            Some("ReplyTo") => Ok(self.reply_to.clone()),
            Some("ReadReceiptAddresses") => Ok(self.read_receipt_addresses.clone()),
            Some("DeliveryReceiptAddresses") => Ok(Value::Undefined),
            Some("Texts") => Ok(self.texts.clone()),
            Some("Attachments") => Ok(self.attachments.clone()),
            Some("UID") => Ok(self.uid.clone()),
            Some("PostingDate" | "DateReceived") => Ok(Value::Date(BslDate::EMPTY)),
            Some("Size" | "PostingDateOffset") => Ok(Value::from(0i64)),
            Some("RequestDeliveryReceipt") => Ok(Value::Bool(f.delivery_receipt)),
            Some("RequestReadReceipt") => Ok(Value::Bool(f.read_receipt)),
            Some("Partial") => Ok(Value::Bool(false)),
            Some("Importance") => match &f.importance {
                Some(v) => Ok(v.clone()),
                None => the_enum(self.t.importance, "Normal"),
            },
            Some("NonASCIISymbolsEncodingMode") => match &f.non_ascii {
                Some(v) => Ok(v.clone()),
                None => the_enum(self.t.non_ascii, "MIME"),
            },
            Some("ParseStatus") => the_enum(self.t.parse_status, "ErrorsNotDetected"),
            _ => Err(not_implemented(self.t.message, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let t = self.t;
        let of_enum = |e: TypeIdx, v: &Value| as_enum_value(v).is_some_and(|x| x.type_idx() == e);
        let name = property_name(t.message, m);
        match name {
            Some("From") => {
                if matches!(&v, Value::Object(o) if o.as_any().is::<Address>()) {
                    *self.sender.borrow_mut() = v;
                } else if let Some(o) = self.sender.borrow().as_object()
                    && let Some(a) = o.as_any().downcast_ref::<Address>()
                {
                    a.parse(&string_or_empty(&v));
                }
                return Ok(());
            }
            Some("Importance") if of_enum(t.importance, &v) => {
                self.fields.borrow_mut().importance = Some(v);
                return Ok(());
            }
            Some("NonASCIISymbolsEncodingMode") if of_enum(t.non_ascii, &v) => {
                self.fields.borrow_mut().non_ascii = Some(v);
                return Ok(());
            }
            Some("RequestDeliveryReceipt" | "RequestReadReceipt") => {
                let Value::Bool(b) = v else {
                    return Err(not_implemented(t.message, m).into());
                };
                let mut f = self.fields.borrow_mut();
                if name == Some("RequestDeliveryReceipt") {
                    f.delivery_receipt = b;
                } else {
                    f.read_receipt = b;
                }
                return Ok(());
            }
            _ => {}
        }
        let (prop, ru) = match name {
            Some(p @ ("Subject" | "SenderName" | "Organization" | "Encoding")) => {
                (p, property_ru(t.message, m))
            }
            _ => return Err(not_implemented(t.message, m).into()),
        };
        let s = text_of(t.message, ru, v)?;
        let mut f = self.fields.borrow_mut();
        match prop {
            "Subject" => f.subject = s,
            "SenderName" => f.sender_name = s,
            "Organization" => f.organization = s,
            _ => f.encoding = s,
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(self.t.message, m).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        type_name(self.t.message)
    }
}

fn new_message(ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
    let Some(t) = types() else {
        return Err(HostError::not_implemented("ИнтернетПочтовоеСообщение", "Новый").into());
    };
    if !args.is_empty() {
        return Err(ctor_not_implemented(t.message).into());
    }
    ex.charge(1)?;
    let nest = Rc::new(Nest::default());
    let coll = |ct: TypeIdx| -> Value {
        Value::Object(Rc::new(Collection {
            t,
            ct,
            items: RefCell::new(Vec::new()),
            nest: nest.clone(),
        }))
    };
    Ok(Value::Object(Rc::new(Message {
        t,
        nest: nest.clone(),
        fields: RefCell::new(Fields {
            subject: Str::new(),
            sender_name: Str::new(),
            organization: Str::new(),
            encoding: Str::from("utf-8"),
            importance: None,
            non_ascii: None,
            delivery_receipt: false,
            read_receipt: false,
        }),
        sender: RefCell::new(new_address(t, "")),
        to: coll(t.addresses),
        cc: coll(t.addresses),
        bcc: coll(t.addresses),
        reply_to: coll(t.addresses),
        read_receipt_addresses: coll(t.addresses),
        texts: coll(t.texts),
        attachments: coll(t.attachments),
        uid: crate::collections::new_array(Vec::new()),
    })))
}

fn string_or_empty(v: &Value) -> String {
    match v {
        Value::String(s) => s.to_string_lossy(),
        _ => String::new(),
    }
}

#[derive(Default)]
struct AddressFields {
    user: Str,
    server: Str,
    display_name: Str,
    encoding: Str,
}

struct Address {
    t: &'static Types,
    fields: RefCell<AddressFields>,
}

fn new_address(t: &'static Types, text: &str) -> Value {
    let a = Address {
        t,
        fields: RefCell::new(AddressFields::default()),
    };
    a.parse(text);
    Value::Object(Rc::new(a))
}

impl Address {
    fn parse(&self, text: &str) {
        let mut parts = text.split('@');
        let user = parts.next().unwrap_or_default();
        let server = parts.next().unwrap_or_default();
        let mut f = self.fields.borrow_mut();
        f.user = Str::from(user);
        f.server = Str::from(server);
    }

    fn address(&self) -> Str {
        let f = self.fields.borrow();
        if f.user.is_empty() || f.server.is_empty() {
            return Str::new();
        }
        Str::from(
            format!(
                "{}@{}",
                f.user.to_string_lossy(),
                f.server.to_string_lossy()
            )
            .as_str(),
        )
    }
}

impl HostObject for Address {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.address)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let f = self.fields.borrow();
        match property_name(self.t.address, m) {
            Some("Address") => {
                drop(f);
                Ok(Value::String(self.address()))
            }
            Some("User") => Ok(Value::String(f.user.clone())),
            Some("Server") => Ok(Value::String(f.server.clone())),
            Some("DisplayName") => Ok(Value::String(f.display_name.clone())),
            Some("Encoding") => Ok(Value::String(f.encoding.clone())),
            _ => Err(not_implemented(self.t.address, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let t = self.t.address;
        let name = property_name(t, m);
        let ru = property_ru(t, m);
        match name {
            Some("Address") => {
                let s = text_of(t, ru, v)?;
                self.parse(&s.to_string_lossy());
            }
            Some("User") => self.fields.borrow_mut().user = text_of(t, ru, v)?,
            Some("Server") => self.fields.borrow_mut().server = text_of(t, ru, v)?,
            Some("DisplayName") => self.fields.borrow_mut().display_name = text_of(t, ru, v)?,
            Some("Encoding") => self.fields.borrow_mut().encoding = text_of(t, ru, v)?,
            _ => return Err(not_implemented(t, m).into()),
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(self.t.address, m).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        type_name(self.t.address)
    }
}

struct Collection {
    t: &'static Types,
    ct: TypeIdx,
    items: RefCell<Vec<Value>>,
    nest: Rc<Nest>,
}

impl Collection {
    fn add(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let item = if self.ct == self.t.texts {
            self.new_text(ex, args)?
        } else if self.ct == self.t.attachments {
            self.new_attachment(ex, args)?
        } else {
            if args.len() > 1 {
                return Err(refuse(self.ct, "Добавить: второй параметр").into());
            }
            let text = match args.first() {
                None | Some(Arg::Omitted) => String::new(),
                Some(_) => string_or_empty(&arg_value(ex, args.first())?),
            };
            new_address(self.t, &text)
        };
        ex.charge(1)?;
        self.items.borrow_mut().push(item.clone());
        Ok(item)
    }

    fn new_text(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let html = match args.get(1) {
            None | Some(Arg::Omitted) => None,
            Some(_) => {
                let v = arg_value(ex, args.get(1))?;
                if !as_enum_value(&v).is_some_and(|e| e.type_idx() == self.t.text_type) {
                    return Err(refuse(self.ct, "Добавить: тип текста").into());
                }
                Some(v)
            }
        };
        let s = match args.first() {
            None | Some(Arg::Omitted) => Str::new(),
            Some(_) => match arg_value(ex, args.first())? {
                Value::String(s) => s,
                _ => return Err(refuse(self.ct, "Добавить: значение не строка").into()),
            },
        };
        let units = s.units();
        let (cr, lf) = (u16::from(b'\r'), u16::from(b'\n'));
        let lone_cr = units
            .iter()
            .enumerate()
            .any(|(i, &u)| u == cr && units.get(i + 1) != Some(&lf));
        if lone_cr {
            return Err(refuse(self.ct, "Добавить: текст с возвратом каретки").into());
        }
        let added = units.iter().filter(|u| **u == lf).count();
        ex.reserve(
            (units.len() as u64)
                .saturating_add(added as u64)
                .saturating_mul(2),
        )?;
        let mut out = Vec::with_capacity(units.len() + added);
        for (i, &u) in units.iter().enumerate() {
            if u == lf && (i == 0 || units.get(i - 1) != Some(&cr)) {
                out.push(cr);
            }
            out.push(u);
        }
        Ok(Value::Object(Rc::new(Text {
            t: self.t,
            text: Str::from_vec(out),
            text_type: RefCell::new(html),
        })))
    }

    fn new_attachment(&self, ex: &mut Execution, args: &mut [Arg]) -> CallResult<Value> {
        let data = arg_value(ex, args.first())?;
        let binary = crate::values::binary_data_bytes(&data).is_some();
        let inner = match &data {
            Value::Object(o) => o.as_any().downcast_ref::<Message>().map(|m| m.nest.clone()),
            _ => None,
        };
        if !binary && inner.is_none() {
            return Err(refuse(self.ct, "Добавить: значение не двоичные данные").into());
        }
        if let Some(inner) = &inner {
            let nested = Rc::ptr_eq(inner, &self.nest)
                || inner.holds_message.get()
                || self.nest.attached.get();
            if nested {
                return Err(refuse(self.ct, "Добавить: вложенность сообщений").into());
            }
        }
        let name = match args.get(1) {
            None | Some(Arg::Omitted) => Str::new(),
            Some(_) => match arg_value(ex, args.get(1))? {
                Value::String(s) => s,
                _ => return Err(refuse(self.ct, "Добавить: имя не строка").into()),
            },
        };
        if args.len() > 2 {
            return Err(refuse(self.ct, "Добавить: третий параметр").into());
        }
        if let Some(inner) = &inner {
            inner.attached.set(true);
            self.nest.holds_message.set(true);
        }
        Ok(Value::Object(Rc::new(Attachment {
            t: self.t,
            data,
            fields: RefCell::new(AttachmentFields {
                name: name.clone(),
                file_name: name,
                ..AttachmentFields::default()
            }),
        })))
    }

    fn position(&self, ex: &mut Execution, args: &[Arg]) -> CallResult<usize> {
        let v = arg_value(ex, args.first())?;
        let items = self.items.borrow();
        let at = match &v {
            Value::Number(n) => n.to_i64().and_then(|i| usize::try_from(i).ok()),
            Value::Object(o) => items
                .iter()
                .position(|x| matches!(x, Value::Object(y) if Rc::ptr_eq(o, y))),
            _ => None,
        };
        at.filter(|i| *i < items.len()).ok_or_else(|| {
            HostError::key(crate::bind::msg::INDEX_OFFBOUND)
                .raw()
                .into()
        })
    }
}

impl HostObject for Collection {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.ct)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        Err(not_implemented(self.ct, m).into())
    }
    fn set(&self, _: &mut Execution, m: MemberId, _: Value) -> CallResult<()> {
        Err(not_implemented(self.ct, m).into())
    }
    fn call(&self, ex: &mut Execution, m: MemberId, args: &mut [Arg]) -> CallResult<Value> {
        match method_name(self.ct, m) {
            Some("Count") => Ok(Value::from(self.items.borrow().len() as i64)),
            Some("Add") => self.add(ex, args),
            Some("Get") => {
                let v = arg_value(ex, args.first())?;
                let item = match v {
                    Value::Number(n) => n
                        .to_i64()
                        .and_then(|i| usize::try_from(i).ok())
                        .and_then(|i| self.items.borrow().get(i).cloned()),
                    _ => return Err(refuse(self.ct, "Получить: индекс не число").into()),
                };
                Ok(item.unwrap_or(Value::Undefined))
            }
            Some("Delete") => {
                let at = self.position(ex, args)?;
                self.items.borrow_mut().remove(at);
                Ok(Value::Undefined)
            }
            Some("Clear") => {
                self.items.borrow_mut().clear();
                Ok(Value::Undefined)
            }
            _ => Err(not_implemented(self.ct, m).into()),
        }
    }
    fn iter_len(&self, _: &mut Execution) -> Option<usize> {
        Some(self.items.borrow().len())
    }
    fn iter_get(&self, _: &mut Execution, i: usize) -> CallResult<Value> {
        self.items.borrow().get(i).cloned().ok_or_else(|| {
            HostError::key(crate::bind::msg::INDEX_OFFBOUND)
                .raw()
                .into()
        })
    }
    fn index_get(&self, _: &mut Execution, key: &Value) -> CallResult<Value> {
        let Value::Number(n) = key else {
            return Err(refuse(self.ct, "Получить по индексу: индекс не число").into());
        };
        n.to_i64()
            .and_then(|i| usize::try_from(i).ok())
            .and_then(|i| self.items.borrow().get(i).cloned())
            .ok_or_else(|| {
                HostError::key(crate::bind::msg::INDEX_OFFBOUND)
                    .raw()
                    .into()
            })
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        type_name(self.ct)
    }
}

struct Text {
    t: &'static Types,
    text: Str,
    text_type: RefCell<Option<Value>>,
}

impl HostObject for Text {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.text)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        match property_name(self.t.text, m) {
            Some("Text") => Ok(Value::String(self.text.clone())),
            Some("TextType") => match &*self.text_type.borrow() {
                Some(v) => Ok(v.clone()),
                None => the_enum(self.t.text_type, "PlainText"),
            },
            Some("Encoding" | "CustomTextType") => Ok(Value::from("")),
            _ => Err(not_implemented(self.t.text, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let of_type = as_enum_value(&v).is_some_and(|e| e.type_idx() == self.t.text_type);
        match property_name(self.t.text, m) {
            Some("TextType") if of_type => {
                *self.text_type.borrow_mut() = Some(v);
                Ok(())
            }
            _ => Err(not_implemented(self.t.text, m).into()),
        }
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(self.t.text, m).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        Err(refuse(self.t.text, "Строка").into())
    }
}

#[derive(Default)]
struct AttachmentFields {
    name: Str,
    file_name: Str,
    id: Str,
    mime_type: Str,
    encoding: Str,
}

struct Attachment {
    t: &'static Types,
    data: Value,
    fields: RefCell<AttachmentFields>,
}

impl HostObject for Attachment {
    fn type_id(&self) -> TypeId {
        TypeId::of_catalog(self.t.attachment)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn get(&self, _: &mut Execution, m: MemberId) -> CallResult<Value> {
        let f = self.fields.borrow();
        match property_name(self.t.attachment, m) {
            Some("Data") => Ok(self.data.clone()),
            Some("Name") => Ok(Value::String(f.name.clone())),
            Some("FileName") => Ok(Value::String(f.file_name.clone())),
            Some("CID") => Ok(Value::String(f.id.clone())),
            Some("MIMEType") => Ok(Value::String(f.mime_type.clone())),
            Some("Encoding") => Ok(Value::String(f.encoding.clone())),
            Some("EncodingMode") => the_enum(self.t.attachment_mode, "MIME"),
            _ => Err(not_implemented(self.t.attachment, m).into()),
        }
    }
    fn set(&self, _: &mut Execution, m: MemberId, v: Value) -> CallResult<()> {
        let t = self.t.attachment;
        let ru = property_ru(t, m);
        let mut f = self.fields.borrow_mut();
        match property_name(t, m) {
            Some("Name") => f.name = text_of(t, ru, v)?,
            Some("FileName") => f.file_name = text_of(t, ru, v)?,
            Some("CID") => f.id = text_of(t, ru, v)?,
            Some("MIMEType") => f.mime_type = text_of(t, ru, v)?,
            Some("Encoding") => f.encoding = text_of(t, ru, v)?,
            _ => return Err(not_implemented(t, m).into()),
        }
        Ok(())
    }
    fn call(&self, _: &mut Execution, m: MemberId, _: &mut [Arg]) -> CallResult<Value> {
        Err(not_implemented(self.t.attachment, m).into())
    }
    fn presentation(&self, _: &mut Execution) -> CallResult<Option<Str>> {
        type_name(self.t.attachment)
    }
}

struct NoInternal(TypeIdx);

impl ValueCodec for NoInternal {
    fn internal_write(
        &self,
        ex: &mut Execution,
        _v: &ObjRef,
        _w: &mut InternalWriter,
    ) -> Result<Option<Vec<Node>>, Exception> {
        Err(ex.error(refuse(self.0, "ЗначениеВСтрокуВнутр")))
    }

    fn internal_read(
        &self,
        ex: &mut Execution,
        _items: &[Node],
        _r: &mut InternalReader,
    ) -> Result<Value, Exception> {
        Err(ex.error(refuse(self.0, "ЗначениеИзСтрокиВнутр")))
    }
}

pub(crate) fn codecs() -> Vec<(TypeIdx, Arc<dyn ValueCodec>)> {
    let Some(t) = types() else {
        return Vec::new();
    };
    [
        t.message,
        t.addresses,
        t.address,
        t.texts,
        t.text,
        t.attachments,
        t.attachment,
    ]
    .into_iter()
    .map(|x| (x, Arc::new(NoInternal(x)) as Arc<dyn ValueCodec>))
    .collect()
}

pub(crate) fn register(reg: &mut Registry) {
    if let Some(t) = types() {
        reg.type_impl(
            t.message,
            TypeImpl {
                ctor: Some(Arc::new(new_message)),
            },
        );
    }
}
