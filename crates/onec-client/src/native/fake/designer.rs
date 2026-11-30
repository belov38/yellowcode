use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use brace::Guid;

use super::scripted::{Incoming, Scripted, spawn_scripted_at};
use crate::native::binary::call::{
    Answer, Kind, Op, Param, Reply, Request, ServerException, ValueReply,
};
use crate::native::binary::value::{FileStat, FileValue, Value};
use crate::native::binary::wire::{self, Atom, Item, Node};
use crate::native::binary::{
    CTX_DESIGNER, IFACE_DATABASE_EX, IFACE_FILE, IFACE_FILE_HOST, IFACE_INFOBASE, T_SDBL_RESULT,
};
use crate::native::extinfo::{EXTENSIONS_QUERY, ExtensionsInfoRow};
use crate::native::transport::NativeTarget;
use crate::native::{IFACE_REGMNGR, T_ADDR, T_OBJREF};

pub const MANAGER_OBJ: &str = "7705cd9d-e1ab-40d4-9d2e-0123456789ab";
pub const SESSION: &str = "bd05d3cb-8256-4348-af19-8ea6d22c38d6";
pub const HOST: &str = "25ecfc73-6882-4bc7-ad63-426b4b99f926";
pub const INFOBASE: &str = "dsg";

pub const TEXT_NOT_FOUND: &str = "Информационная база не обнаружена";
pub const TEXT_LOGIN_FAILED: &str = "Пользователь ИБ не идентифицирован";
pub const TEXT_WRONG_PASSWORD: &str = "Неверно указан пользователь или пароль";
pub const TEXT_ACCESS_DENIED: &str = "Нарушение прав доступа!";

pub const LATE: std::time::Duration = std::time::Duration::from_millis(700);

const TABLES: [&str; 8] = [
    "Params",
    "Profile",
    "Files",
    "DepotFiles",
    "Config",
    "ConfigSave",
    "ConfigCAS",
    "ConfigCASSave",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RefuseIn {
    #[default]
    Manager,
    Connect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    pub name: String,
    pub password: String,
    pub admin: bool,
}

impl User {
    pub fn new(name: &str, password: &str, admin: bool) -> User {
        User {
            name: name.into(),
            password: password.into(),
            admin,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub created: u64,
    pub modified: u64,
    pub data: Vec<u8>,
}

impl File {
    pub fn new(name: &str, created: u64, modified: u64, data: &[u8]) -> File {
        File {
            name: name.into(),
            created,
            modified,
            data: data.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stand {
    pub build: Option<String>,
    pub refuse_in: RefuseIn,
    pub refuse_always: bool,
    pub missing: bool,
    pub users: Vec<User>,
    pub finish_fails: bool,
    pub late: Option<u32>,
    pub wrong_id: Option<u32>,
    pub silent: Option<u32>,
    pub keyless: bool,
    pub tables: BTreeMap<String, Vec<File>>,
    pub refused_tables: BTreeMap<String, String>,
    pub gone: Vec<String>,
    pub cut: usize,
    pub deny_non_admin: bool,
    pub drop_on_read: Option<String>,
    pub busy: bool,
    pub dump_size: usize,
    pub dump_cut: Option<usize>,
    pub dump_plain: bool,
    pub dump_two_files: bool,
    pub extensions: Vec<ExtensionsInfoRow>,
    pub extensions_refused: Option<String>,
    pub database_methods: u32,
    pub sql_marks: bool,
    pub level: u8,
    pub worker_resets: bool,
    pub bind_resets: bool,
}

impl Stand {
    pub fn with_table(mut self, table: &str, files: Vec<File>) -> Stand {
        self.tables.insert(table.into(), files);
        self
    }
}

pub struct Fake {
    pub port: u16,
    events: Arc<Mutex<Vec<String>>>,
    objects: Arc<Mutex<Objects>>,
}

impl Fake {
    pub fn events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }

    pub fn live(&self) -> Vec<String> {
        self.objects
            .lock()
            .unwrap()
            .live
            .values()
            .map(Obj::to_string)
            .collect()
    }

    pub fn address(&self) -> String {
        format!("Srvr=\"127.0.0.1:{}\";Ref=\"{INFOBASE}\";", self.port)
    }

    pub fn target(&self) -> NativeTarget {
        NativeTarget::parse(&self.address()).unwrap()
    }
}

#[derive(Debug, Clone)]
enum Obj {
    Host(String),
    Stat(String),
    File(String, String),
    Database,
}

impl std::fmt::Display for Obj {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Obj::Host(t) => write!(f, "host {t}"),
            Obj::Stat(t) => write!(f, "stat {t}"),
            Obj::File(t, n) => write!(f, "file {t}/{n}"),
            Obj::Database => f.write_str("database"),
        }
    }
}

#[derive(Default)]
struct Objects {
    next: u64,
    live: BTreeMap<Guid, Obj>,
}

impl Objects {
    fn create(&mut self, obj: Obj) -> Guid {
        let n = self.next;
        self.next += 1;
        let guid = Guid::parse(&format!(
            "25ecfc73-6882-4bc7-ad63-{:012x}",
            0x426b_4b99_f926 + n
        ))
        .unwrap();
        self.live.insert(guid, obj);
        guid
    }
}

fn ref_guid(id: &[u8; 16]) -> Guid {
    let mut b = [0u8; 16];
    b[..4].copy_from_slice(&id[12..]);
    b[4..6].copy_from_slice(&id[10..12]);
    b[6..8].copy_from_slice(&id[8..10]);
    b[8..].copy_from_slice(&id[..8]);
    Guid::from_bytes(b)
}

fn database_methods(stand: &Stand) -> u32 {
    if stand.database_methods == 0 {
        57
    } else {
        stand.database_methods
    }
}

pub fn extensions_value(rows: &[ExtensionsInfoRow]) -> Value {
    extensions_table(rows, false)
}

pub fn extensions_value_sql(rows: &[ExtensionsInfoRow]) -> Value {
    extensions_table(rows, true)
}

fn extensions_table(rows: &[ExtensionsInfoRow], sql: bool) -> Value {
    let mark = |c: &str| Node::Atom(Atom::str(c));
    let int = |v: i64| Node::Atom(Atom::int(i128::from(v)));
    let text = |t: &str| Node::Atom(Atom::str(t));
    let columns = [
        "ID",
        "ExtensionOrder",
        "ExtName",
        "UpdateTime",
        "ExtensionUsePurpose",
        "ExtensionScope",
        "ExtensionZippedInfo",
        "MasterNode",
        "UsedInDistributedInfoBase",
        "Version",
    ];
    let mut t = vec![
        mark("T"),
        int(2),
        int(1),
        mark("S"),
        text(""),
        mark("T"),
        int(rows.len() as i64 + 1),
        int(columns.len() as i64),
    ];
    for c in columns {
        t.extend([mark("S"), text(c)]);
    }
    for r in rows {
        t.extend([
            mark("R"),
            int(r.id_table),
            Node::Atom(Atom::guid(ref_guid(&r.id))),
            mark("N"),
            int(r.order),
            mark("S"),
            text(&r.name),
            mark("D"),
            int(r.update_time),
            mark("N"),
            int(r.purpose),
            mark("N"),
            int(r.scope),
        ]);
        let version = r.version.to_be_bytes();
        if sql {
            t.extend([
                mark("B"),
                int(r.zipped_info.len() as i64),
                Node::Atom(Atom::bytes(&r.zipped_info)),
            ]);
        } else {
            t.extend([
                mark("H"),
                Node::List(wire::seq([Node::Atom(Atom::bytes(&r.zipped_info))])),
            ]);
        }
        t.extend([
            mark("S"),
            text(&r.master_node),
            mark("L"),
            int(i64::from(r.used_in_distributed_infobase)),
        ]);
        if sql {
            t.extend([mark("B"), int(8), Node::Atom(Atom::bytes(&version))]);
        } else {
            t.extend([mark("V"), int(r.version)]);
        }
    }
    Value::Typed {
        ty: Guid::parse(T_SDBL_RESULT).unwrap(),
        rest: wire::seq([Node::Atom(Atom::int(1)), Node::List(wire::seq(t))]),
    }
}

pub const BUSY: &str = "Ошибка исключительной блокировки информационной базы. База данных заблокирована: \
                        компьютер: hea, пользователь: adm, сеанс : 4, начат: 28.11.2026 в 16:38:27, \
                        приложение: Тонкий клиент";

pub fn dt(n: usize) -> Vec<u8> {
    let mut d: Vec<u8> = (0..n).map(|i| (i * 7 % 251) as u8).collect();
    let k = n.min(9);
    d[..k].copy_from_slice(&b"1CIBDmpF3"[..k]);
    d
}

pub fn dump_answer(req: &Request, data: &[u8]) -> Vec<u8> {
    Answer {
        reply: Reply::Value {
            id: req.answer_id(),
            value: ValueReply {
                ret_kind: 3,
                ret: None,
                params: vec![Param {
                    kind: Kind::InOut,
                    value: Some(Value::File(FileValue::with_data([0, 0, 0, 1], data))),
                }],
                tail: vec![Item::atom(true, Atom::int(0))],
            },
        },
        after: Vec::new(),
        early_close: None,
    }
    .encode()
}

fn two_files(req: &Request) -> Vec<u8> {
    let file = || Param {
        kind: Kind::InOut,
        value: Some(Value::File(FileValue::with_data(
            [0, 0, 0, 1],
            &dt(100_000),
        ))),
    };
    Answer {
        reply: Reply::Value {
            id: req.answer_id(),
            value: ValueReply {
                ret_kind: 3,
                ret: None,
                params: vec![file(), file()],
                tail: vec![Item::atom(true, Atom::int(0))],
            },
        },
        after: Vec::new(),
        early_close: None,
    }
    .encode()
}

pub fn exception(text: &str) -> Vec<u8> {
    Answer {
        reply: Reply::Exception(ServerException {
            class: Guid::parse("a01f465c-ed70-442e-ada5-847668d7a41c").unwrap(),
            body: vec![Item::list(true, vec![Item::atom(false, Atom::str(text))])],
        }),
        after: Vec::new(),
        early_close: None,
    }
    .encode()
}

pub fn in_param() -> Param {
    Param {
        kind: Kind::In,
        value: None,
    }
}

pub fn value_with(req: &Request, ret: Option<Value>, params: Vec<Param>) -> Vec<u8> {
    let Op::Call(c) = &req.op else {
        panic!("not a call")
    };
    Answer {
        reply: Reply::Value {
            id: req.answer_id(),
            value: ValueReply {
                ret_kind: c.ret_kind,
                ret,
                params,
                tail: Vec::new(),
            },
        },
        after: Vec::new(),
        early_close: None,
    }
    .encode()
}

pub fn value(req: &Request, ret: Option<Value>) -> Vec<u8> {
    value_with(req, ret, Vec::new())
}

fn quoted(call: &str, i: usize) -> String {
    call.split("{\"S\",\"")
        .nth(i + 1)
        .and_then(|x| x.split('"').next())
        .unwrap_or("")
        .to_string()
}

fn last_guidref(call: &str) -> Option<String> {
    let g = call.rsplit("{1,").next()?.split('}').next()?;
    Guid::parse(g)
        .filter(|g| !g.is_nil())
        .map(|g| g.to_string())
}

fn binary(answer: Vec<u8>) -> Scripted {
    Scripted::Binary(answer)
}

pub fn spawn(stand: Stand) -> Fake {
    let level = stand.level;
    let stand = Arc::new(stand);
    let events = Arc::new(Mutex::new(Vec::new()));
    let objects = Arc::new(Mutex::new(Objects::default()));
    let (ev, objs) = (events.clone(), objects.clone());
    let port = Arc::new(OnceLock::<u16>::new());
    let p = port.clone();
    let denied = Arc::new(Mutex::new(false));
    let authed = Arc::new(Mutex::new(false));
    let update = Arc::new(Mutex::new(false));
    let kind = Arc::new(Mutex::new(None::<String>));
    let handler = move |manager: bool, m: Incoming<'_>| -> Scripted {
        let log = |e: String| ev.lock().unwrap().push(e);
        let refused = |client: &str| match &stand.build {
            Some(b) => stand.refuse_always || client != b,
            None => false,
        };
        let refusal = |client: &str| {
            format!(
                "Различаются версии клиента и сервера ({client} - {}), клиентское приложение: Конфигуратор",
                stand.build.as_deref().unwrap_or("?")
            )
        };
        let m = match m {
            Incoming::Key(_) if stand.keyless => {
                log(format!(
                    "{} empty key answer",
                    if manager { "manager" } else { "worker" }
                ));
                return Scripted::EmptyKey;
            }
            Incoming::PlainFirst(call) => {
                log(format!(
                    "{} plain first call",
                    if manager { "manager" } else { "worker" }
                ));
                Incoming::Key(call)
            }
            m => m,
        };
        match (manager, m) {
            (true, Incoming::Key(call)) => {
                let version = quoted(call, 3);
                log(format!(
                    "manager key app={} version={version}",
                    quoted(call, 1)
                ));
                if stand.refuse_in == RefuseIn::Manager && refused(&version) {
                    log(format!("manager refused {version}"));
                    return Scripted::Text(format!("{{2,{{\"#\",x,\"{}\"}}}}", refusal(&version)));
                }
                Scripted::Text(format!(
                    "{{1,100,1,\r\n{{\"#\",{T_OBJREF},{{{MANAGER_OBJ}}}}},{{\"B\",1}}}}"
                ))
            }
            (true, Incoming::Text(t)) if t.contains(&format!(",1,{IFACE_REGMNGR}}}")) => {
                Scripted::Text("{1,101,1}".into())
            }
            (true, Incoming::Text(t)) if t.contains(IFACE_REGMNGR) => {
                log(format!(
                    "lookup ib={} app={} kind={}",
                    quoted(t, 2),
                    quoted(t, 3),
                    {
                        let k = last_guidref(t);
                        *kind.lock().unwrap() = k.clone();
                        k.is_some()
                    }
                ));
                if stand.missing {
                    return Scripted::Text(format!("{{2,{{\"#\",x,\"{TEXT_NOT_FOUND}\"}}}}"));
                }
                let port = p.get().unwrap();
                Scripted::Text(format!(
                    "{{1,102,3,9,0,0,0,0,0,{{\"S\",\"tcp://127.0.0.1:{port}\"}},0,{{\"#\",{T_ADDR},{{1,\"tcp://127.0.0.1:{port}\"}}}}}}"
                ))
            }
            (true, _) => {
                log("manager release".into());
                Scripted::Text("{1,103}".into())
            }
            (false, Incoming::Key(call)) => {
                log(format!(
                    "worker key ctx={} kind={} ticket={}",
                    call.contains(&format!("{{1,{CTX_DESIGNER}}}")),
                    last_guidref(call).is_some() && last_guidref(call) == *kind.lock().unwrap(),
                    call.contains("VjhJbnRyb1RpY2tldFJlc")
                ));
                Scripted::Text("{1,200,1,\r\n{\"S\",\"V8IntroTicketAck\"}}".into())
            }
            (false, Incoming::Text(t)) if t.contains("TlRMTVNTUAABAAAA") => {
                if stand.worker_resets {
                    log("worker reset".into());
                    return Scripted::Drop;
                }
                Scripted::Text("{1,201,1,\r\n{\"U\"},11,0}".into())
            }
            (false, Incoming::Text(t)) if t.contains("TlRMTVNTUAADAAAA") => {
                Scripted::Text(format!(
                    "{{1,202,1,\r\n{{\"#\",{T_OBJREF},{{{SESSION}}}}},{{\"B\",1}},11,\"{INFOBASE}\"}}"
                ))
            }
            (false, Incoming::Text(t))
                if t.contains(&format!("{SESSION},")) && t.contains(IFACE_INFOBASE) =>
            {
                if stand.bind_resets {
                    log("bind reset".into());
                    return Scripted::Drop;
                }
                log("bind IServerInfoBase".into());
                Scripted::Text("{1,203,189}".into())
            }
            (_, Incoming::PlainFirst(_)) => unreachable!("mapped to Key above"),
            (false, Incoming::Text(t)) => {
                log(format!("unexpected text {t}"));
                Scripted::Drop
            }
            (false, Incoming::Binary(b)) => {
                let req = Request::decode(b).unwrap();
                let mut objects = objs.lock().unwrap();
                match &req.op {
                    Op::Release => {
                        log(format!("release {}", req.object));
                        objects.live.remove(&req.object);
                        binary(
                            Answer {
                                reply: Reply::Released {
                                    id: req.answer_id(),
                                },
                                after: Vec::new(),
                                early_close: None,
                            }
                            .encode(),
                        )
                    }
                    Op::Bind { iface } => {
                        log(format!("bind {iface}"));
                        let methods = match objects.live.get(&req.object) {
                            Some(Obj::File(..)) => 6,
                            Some(Obj::Stat(_)) => 3,
                            Some(Obj::Database) => database_methods(&stand),
                            _ => 7,
                        };
                        binary(
                            Answer {
                                reply: Reply::Bound {
                                    id: req.answer_id(),
                                    methods,
                                },
                                after: Vec::new(),
                                early_close: None,
                            }
                            .encode(),
                        )
                    }
                    Op::Call(c) if stand.silent == Some(c.method) => {
                        log(format!("silent {}", c.method));
                        drop(objects);
                        std::thread::sleep(std::time::Duration::from_secs(20));
                        Scripted::Drop
                    }
                    Op::Call(c) if stand.wrong_id == Some(c.method) => {
                        log(format!("wrong id {}", c.method));
                        let mut other = req.clone();
                        other.seq = other.seq.wrapping_add(7);
                        if c.method == 26 {
                            return binary(dump_answer(&other, &dt(16)));
                        }
                        binary(value(&other, Some(Value::Undefined)))
                    }
                    Op::Call(c) => {
                        if stand.late == Some(c.method) {
                            log(format!("late {}", c.method));
                            std::thread::sleep(LATE);
                        }
                        let s = |i: usize| {
                            c.params[i]
                                .value
                                .as_ref()
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        let int =
                            |i: usize| c.params[i].value.as_ref().and_then(Value::as_int).unwrap();
                        let iface = c.iface;
                        let target = objects.live.get(&req.object).cloned();
                        if iface == Guid::parse(IFACE_FILE_HOST).unwrap() {
                            let Some(Obj::Host(table)) = target else {
                                log(format!("file host call on {}", req.object));
                                return Scripted::Drop;
                            };
                            let files = stand.tables.get(&table).cloned().unwrap_or_default();
                            return match c.method {
                                1 => {
                                    log(format!("find {table} {:?} {:?}", s(0), s(1)));
                                    let stat = objects.create(Obj::Stat(table));
                                    let entries = files
                                        .iter()
                                        .map(|f| FileStat {
                                            name: f.name.clone(),
                                            created: f.created,
                                            modified: f.modified,
                                            size: f.data.len() as u64,
                                            attributes: 0,
                                        })
                                        .collect();
                                    binary(value_with(
                                        &req,
                                        Some(Value::ObjectRef(stat)),
                                        vec![
                                            in_param(),
                                            in_param(),
                                            Param {
                                                kind: Kind::Out,
                                                value: Some(Value::FileStat(entries)),
                                            },
                                        ],
                                    ))
                                }
                                0 => {
                                    let name = s(0);
                                    log(format!("open {table}/{name} {}", int(1)));
                                    let known = files.iter().any(|f| f.name == name);
                                    if !known || stand.gone.contains(&format!("{table}/{name}")) {
                                        return binary(exception(&format!(
                                            "Файл не обнаружен {name}"
                                        )));
                                    }
                                    let file = objects.create(Obj::File(table, name));
                                    binary(value(&req, Some(Value::ObjectRef(file))))
                                }
                                m => {
                                    log(format!("unexpected file host method {m}"));
                                    Scripted::Drop
                                }
                            };
                        }
                        if iface == Guid::parse(IFACE_FILE).unwrap() {
                            let Some(Obj::File(table, name)) = target else {
                                log(format!("file call on {}", req.object));
                                return Scripted::Drop;
                            };
                            if c.method != 1 {
                                log(format!("unexpected file method {}", c.method));
                                return Scripted::Drop;
                            }
                            let (offset, size) = (int(0), int(2));
                            log(format!("read {table}/{name} {offset} {size}"));
                            if stand.drop_on_read.as_deref() == Some(&format!("{table}/{name}")) {
                                log("dropped".into());
                                return Scripted::Drop;
                            }
                            let data = stand
                                .tables
                                .get(&table)
                                .and_then(|fs| fs.iter().find(|f| f.name == name))
                                .map(|f| f.data.clone())
                                .unwrap_or_default();
                            let mut n = usize::try_from(size).unwrap();
                            if stand.cut > 0 {
                                n = n.min(stand.cut);
                            }
                            let at = usize::try_from(offset).unwrap().min(data.len());
                            let block = data[at..(at + n).min(data.len())].to_vec();
                            return binary(value_with(
                                &req,
                                Some(Value::number(block.len() as i128)),
                                vec![
                                    in_param(),
                                    Param {
                                        kind: Kind::Out,
                                        value: Some(Value::Binary(block)),
                                    },
                                    in_param(),
                                ],
                            ));
                        }
                        if iface == Guid::parse(IFACE_DATABASE_EX).unwrap() {
                            let index = match database_methods(&stand) {
                                57 => Some(53),
                                59 => Some(55),
                                _ => None,
                            };
                            if !matches!(target, Some(Obj::Database)) || Some(c.method) != index {
                                log(format!(
                                    "unexpected database call {} on {}",
                                    c.method, req.object
                                ));
                                return Scripted::Drop;
                            }
                            let known = s(0) == EXTENSIONS_QUERY;
                            log(format!("executeSDBLEx_SOS extensions={known}"));
                            if !known {
                                return binary(exception("Синтаксическая ошибка"));
                            }
                            if let Some(text) = &stand.extensions_refused {
                                return binary(exception(text));
                            }
                            return binary(value_with(
                                &req,
                                Some(if stand.sql_marks {
                                    extensions_value_sql(&stand.extensions)
                                } else {
                                    extensions_value(&stand.extensions)
                                }),
                                vec![
                                    in_param(),
                                    Param {
                                        kind: Kind::Out,
                                        value: Some(Value::Typed {
                                            ty: Guid::parse("17a0f8d6-cba0-4d22-92b4-8650d239201b")
                                                .unwrap(),
                                            rest: Vec::new(),
                                        }),
                                    },
                                    Param {
                                        kind: Kind::Out,
                                        value: Some(Value::number(0)),
                                    },
                                ],
                            ));
                        }
                        match c.method {
                            1 => {
                                let version = s(3);
                                let number = int(11);
                                log(format!("connect {version} {number} {}", s(0)));
                                if stand.refuse_in == RefuseIn::Connect && refused(&version) {
                                    return binary(exception(&refusal(&version)));
                                }
                                binary(value(&req, Some(Value::Undefined)))
                            }
                            44 => {
                                log("startServerSeance".into());
                                binary(value(&req, Some(Value::Undefined)))
                            }
                            4 => {
                                let (user, password) = (s(0), s(1));
                                log(format!("authenticate {user}"));
                                let found = if stand.users.is_empty() {
                                    (user.is_empty() && password.is_empty()).then_some(true)
                                } else {
                                    stand
                                        .users
                                        .iter()
                                        .find(|u| u.name == user && u.password == password)
                                        .map(|u| u.admin)
                                };
                                match found {
                                    Some(admin) => {
                                        *denied.lock().unwrap() = !admin;
                                        *authed.lock().unwrap() = true;
                                        binary(value(&req, None))
                                    }
                                    None => binary(exception(TEXT_WRONG_PASSWORD)),
                                }
                            }
                            45 => {
                                log("finishServerSeance".into());
                                if stand.finish_fails {
                                    return binary(exception("Сеанс не найден"));
                                }
                                binary(value(&req, None))
                            }
                            0 if iface == Guid::parse(IFACE_INFOBASE).unwrap() => {
                                let table = s(0);
                                log(format!("getServerFileHost {table}"));
                                if stand.deny_non_admin && *denied.lock().unwrap() {
                                    return binary(exception(TEXT_ACCESS_DENIED));
                                }
                                if let Some(text) = stand.refused_tables.get(&table) {
                                    return binary(exception(text));
                                }
                                if !TABLES.contains(&table.as_str()) {
                                    return binary(value(&req, Some(Value::Undefined)));
                                }
                                let host = objects.create(Obj::Host(table));
                                binary(value(&req, Some(Value::ObjectRef(host))))
                            }
                            110 => {
                                let on = matches!(c.params[0].value, Some(Value::Bool(true)));
                                log(format!("setServerDataBaseUpdateMode {on}"));
                                if !*authed.lock().unwrap() {
                                    return binary(exception(TEXT_LOGIN_FAILED));
                                }
                                let was = std::mem::replace(&mut *update.lock().unwrap(), on);
                                binary(value_with(
                                    &req,
                                    None,
                                    vec![
                                        in_param(),
                                        in_param(),
                                        in_param(),
                                        Param {
                                            kind: Kind::Out,
                                            value: Some(Value::Bool(was)),
                                        },
                                    ],
                                ))
                            }
                            21 => {
                                log("getServerDataBase".into());
                                if !*update.lock().unwrap() {
                                    return binary(value(&req, Some(Value::Undefined)));
                                }
                                let db = objects.create(Obj::Database);
                                binary(value(&req, Some(Value::ObjectRef(db))))
                            }
                            26 => {
                                log("dump".into());
                                if !*authed.lock().unwrap() {
                                    return binary(exception(TEXT_LOGIN_FAILED));
                                }
                                if *denied.lock().unwrap() {
                                    return binary(exception(TEXT_ACCESS_DENIED));
                                }
                                if stand.busy {
                                    return binary(exception(BUSY));
                                }
                                if stand.dump_plain {
                                    return binary(value(&req, Some(Value::Undefined)));
                                }
                                if stand.dump_two_files {
                                    return binary(two_files(&req));
                                }
                                let answer = dump_answer(&req, &dt(stand.dump_size));
                                match stand.dump_cut {
                                    Some(n) => Scripted::Partial(
                                        crate::native::stream::escape(&answer)[..n].to_vec(),
                                    ),
                                    None => binary(answer),
                                }
                            }
                            m => {
                                log(format!("unexpected method {m}"));
                                Scripted::Drop
                            }
                        }
                    }
                }
            }
        }
    };
    let fake_port = spawn_scripted_at(Arc::new(handler), level);
    port.set(fake_port).unwrap();
    Fake {
        port: fake_port,
        events,
        objects,
    }
}
