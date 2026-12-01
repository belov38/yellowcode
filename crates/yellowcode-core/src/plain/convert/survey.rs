use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufReader, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use dtfile::{DtReader, Event, Source};

pub const HEAD_BYTES: usize = 256;
pub const WINDOW_SIDE: usize = 64;

const CAPTURE_LIMIT: u64 = 1 << 30;
const RING_BYTES: usize = 1 << 20;
const MAX_ELEMENTS: usize = 256;
const READ_LIMIT: u64 = 1 << 40;
const ROW_NODES: u64 = 1 << 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Prefix,
    Full { compressed: Option<u64> },
}

#[derive(Debug, Default)]
pub struct Survey {
    pub dt: Option<DtSurvey>,
    pub infobase: Option<InfobaseSurvey>,
    pub schema_failure: Option<SchemaFailure>,
    pub error: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Default)]
pub struct DtSurvey {
    pub file_bytes: u64,
    pub format: u8,
    pub ev: bool,
    pub compatibility_mode: Option<i64>,
    pub elements: Vec<DtElement>,
    pub more_elements: u64,
    pub database_tables: u64,
    pub extension_schemas: u64,
    pub complete: bool,
    pub stopped_inflated: u64,
    pub stopped_compressed: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtElement {
    pub kind: &'static str,
    pub name: Option<String>,
    pub schema_id: Option<u32>,
    pub offset: u64,
    pub len: Option<u64>,
    pub compressed_at: u64,
}

#[derive(Debug, Default)]
pub struct InfobaseSurvey {
    pub file_bytes: u64,
    pub version: [u8; 4],
    pub page_size: u32,
    pub pages: u32,
    pub free_pages: u32,
    pub service_tables: Vec<(String, Option<u32>)>,
    pub data_tables: u64,
    pub table_errors: u64,
}

#[derive(Debug)]
pub struct SchemaFailure {
    pub record: Record,
    pub what: &'static str,
    pub at: String,
    pub why: String,
    pub element_offset: Option<u64>,
    pub record_offset: Option<u64>,
    pub node_offset: Option<u64>,
    pub head: Vec<u8>,
    pub window_offset: u64,
    pub window: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Record {
    DtSchema,
    SchemaStorage { schema_id: Option<u32> },
    DbNames,
    DbSchema,
}

pub fn dt(path: &Path, reach: Reach) -> Survey {
    let started = Instant::now();
    let mut survey = Survey::default();
    if let Err(error) = dt_into(path, reach, &mut survey) {
        survey.error = Some(error);
    }
    survey.elapsed_ms = elapsed_ms(started);
    survey
}

pub fn infobase(path: &Path) -> Survey {
    let started = Instant::now();
    let mut survey = Survey::default();
    if let Err(error) = infobase_into(path, &mut survey) {
        survey.error = Some(error);
    }
    survey.elapsed_ms = elapsed_ms(started);
    survey
}

fn elapsed_ms(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

struct Counted<R> {
    r: R,
    read: Arc<AtomicU64>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.r.read(buf)?;
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

fn source_kind(source: &Source) -> &'static str {
    match source {
        Source::Folder(_) => "folder",
        Source::Users => "users",
        Source::UsersSpr => "users_spr",
        Source::PasswordPolicies => "password_policies",
        Source::CompromisedPasswords => "compromised_passwords",
        Source::DataBase => "database_table",
        Source::SchemaStorage => "schemastorage",
        Source::Extension(_) => "extension_table",
    }
}

struct Elements<'a> {
    dt: &'a mut DtSurvey,
    open: Option<usize>,
}

impl Elements<'_> {
    fn start(&mut self, element: DtElement) {
        self.close_open(element.offset);
        if self.dt.elements.len() < MAX_ELEMENTS {
            self.dt.elements.push(element);
            self.open = Some(self.dt.elements.len() - 1);
        } else {
            self.dt.more_elements += 1;
            self.open = None;
        }
    }

    fn close_open(&mut self, at: u64) {
        if let Some(i) = self.open.take()
            && let Some(element) = self.dt.elements.get_mut(i)
        {
            element.len = Some(at.saturating_sub(element.offset));
        }
    }
}

fn dt_into(path: &Path, reach: Reach, survey: &mut Survey) -> Result<(), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let file_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
    let read = Arc::new(AtomicU64::new(0));
    let counted = Counted {
        r: BufReader::new(file),
        read: Arc::clone(&read),
    };
    let mut reader = DtReader::open(counted).map_err(|e| e.to_string())?;
    reader.set_read_limits(brace::binary::ReadLimits {
        atom_bytes: READ_LIMIT,
        retained_bytes: READ_LIMIT,
        nodes: READ_LIMIT,
    });
    let header = reader.header();
    let dt = survey.dt.insert(DtSurvey {
        file_bytes,
        format: match header.version {
            dtfile::container::DtVersion::F2 => 2,
            dtfile::container::DtVersion::F3 => 3,
        },
        ev: header.ev,
        ..DtSurvey::default()
    });
    let mut elements = Elements { dt, open: None };
    let mut storage: Vec<(Option<onecd::Numeric>, Vec<u8>)> = Vec::new();
    let mut in_storage = false;
    let mut database_at = 0u64;
    let mut stop_error = None;
    loop {
        let at = reader.offset();
        let compressed_at = read.load(Ordering::Relaxed);
        if let Reach::Full {
            compressed: Some(limit),
        } = reach
            && compressed_at > limit
        {
            break;
        }
        let event = match reader.next_event() {
            Ok(Some(event)) => event,
            Ok(None) => {
                elements.close_open(at);
                elements.dt.complete = true;
                break;
            }
            Err(dtfile::Error::Schema(ibschema::Error::Parse {
                what,
                at: place,
                why,
            })) => {
                if database_at == 0 && !place.contains("SCHEMASTORAGE") {
                    elements.start(DtElement {
                        kind: "database",
                        name: None,
                        schema_id: None,
                        offset: at,
                        len: None,
                        compressed_at,
                    });
                    elements.open = None;
                }
                let failure = schema_failure(
                    path,
                    &storage,
                    what,
                    place,
                    why,
                    at,
                    database_at,
                    elements.dt.extension_schemas,
                );
                survey.schema_failure = Some(failure);
                break;
            }
            Err(error) => {
                stop_error = Some(error.to_string());
                break;
            }
        };
        let element = |kind, name: Option<String>, schema_id| DtElement {
            kind,
            name,
            schema_id,
            offset: at,
            len: None,
            compressed_at,
        };
        match event {
            Event::CompatibilityMode(mode) => {
                elements.dt.compatibility_mode = Some(mode);
                elements.start(element("compatibility_mode", None, None));
            }
            Event::CustomFlag { name, .. } => {
                elements.start(element("custom_flag", Some(name), None));
            }
            Event::Unknown { name, .. } => elements.start(element("unknown", Some(name), None)),
            Event::TableStart(head) => {
                match &head.source {
                    Source::Folder(name) => {
                        elements.start(element("folder", Some(name.clone()), None));
                    }
                    Source::DataBase => elements.dt.database_tables += 1,
                    Source::SchemaStorage => {
                        in_storage = true;
                        elements.start(element("schemastorage", None, None));
                        continue;
                    }
                    Source::Extension(_) => {}
                    other => elements.start(element(source_kind(other), None, None)),
                }
                reader
                    .skip_table_rows(ROW_NODES, &mut || Ok(()))
                    .map_err(|e| e.to_string())?;
            }
            Event::Row(values) if in_storage => {
                let id = match values.first() {
                    Some(ibschema::values::ColumnValue::Number(n)) => Some(n.clone()),
                    _ => None,
                };
                if let Some(ibschema::values::ColumnValue::Bytes(bytes)) = values.get(2) {
                    storage.push((id, bytes.clone()));
                }
            }
            Event::Row(_) => {}
            Event::TableEnd => in_storage = false,
            Event::DataBaseStart(_) => {
                database_at = at;
                elements.start(element("database", None, None));
                if reach == Reach::Prefix {
                    elements.open = None;
                    break;
                }
            }
            Event::ExtensionStart { schema_id, .. } => {
                elements.dt.extension_schemas += 1;
                elements.start(element("extension", None, Some(schema_id)));
            }
            Event::ExtensionsStart
            | Event::ExtensionEnd
            | Event::ExtensionsEnd
            | Event::DataBaseEnd => {}
        }
    }
    elements.dt.stopped_inflated = reader.offset();
    elements.dt.stopped_compressed = read.load(Ordering::Relaxed);
    match stop_error {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[allow(clippy::too_many_arguments)]
fn schema_failure(
    path: &Path,
    storage: &[(Option<onecd::Numeric>, Vec<u8>)],
    what: &'static str,
    place: String,
    why: String,
    at: u64,
    database_at: u64,
    extensions_before: u64,
) -> SchemaFailure {
    let (bare, note) = match place.split_once(" (") {
        Some((bare, note)) => (bare.to_owned(), note.trim_end_matches(')')),
        None => (place.clone(), ""),
    };
    if let Some(rest) = note.strip_prefix("SCHEMASTORAGE ") {
        let schema_id = rest.split(' ').next().and_then(|id| id.parse::<u32>().ok());
        let wanted = schema_id.map(|id| onecd::Numeric::from_i64(i64::from(id)));
        let bytes = storage
            .iter()
            .find(|(id, _)| match (id, &wanted) {
                (Some(id), Some(wanted)) => id.eq_value(wanted),
                _ => false,
            })
            .map(|(_, b)| b.as_slice())
            .or_else(|| {
                usize::try_from(extensions_before)
                    .ok()
                    .and_then(|i| storage.get(i))
                    .map(|(_, b)| b.as_slice())
            })
            .unwrap_or_default();
        let mut failure = text_failure(
            Record::SchemaStorage { schema_id },
            what,
            bare,
            why,
            bytes,
            ibschema::logical::node_path,
        );
        failure.element_offset = Some(at);
        return failure;
    }
    let element_at = if database_at > 0 { database_at } else { at };
    let mut failure = SchemaFailure {
        record: Record::DtSchema,
        what,
        at: bare.clone(),
        why,
        element_offset: Some(element_at),
        record_offset: None,
        node_offset: None,
        head: Vec::new(),
        window_offset: 0,
        window: Vec::new(),
    };
    let target = ibschema::logical::node_path(&bare);
    if let Ok(capture) = capture_dt_schema(path, element_at, target.as_deref()) {
        failure.element_offset = Some(capture.element);
        failure.record_offset = Some(capture.record);
        failure.head = capture.head;
        failure.node_offset = capture.node;
        failure.window_offset = capture.window_offset;
        failure.window = capture.window;
    }
    failure
}

struct Capture {
    element: u64,
    record: u64,
    head: Vec<u8>,
    node: Option<u64>,
    window_offset: u64,
    window: Vec<u8>,
}

#[derive(Default)]
struct Kept {
    pos: u64,
    prefix_from: Option<u64>,
    prefix: Vec<u8>,
    ring: VecDeque<u8>,
}

impl Kept {
    fn keep(&mut self, got: &[u8]) {
        if self.prefix_from.is_some() {
            let room = (HEAD_BYTES * 4).saturating_sub(self.prefix.len());
            self.prefix
                .extend_from_slice(got.get(..room.min(got.len())).unwrap_or_default());
        }
        for &b in got {
            if self.ring.len() == RING_BYTES {
                self.ring.pop_front();
            }
            self.ring.push_back(b);
        }
        self.pos += got.len() as u64;
    }

    fn arm(&mut self, from: u64) {
        let mut prefix = self.range(from, self.pos);
        prefix.truncate(HEAD_BYTES * 4);
        self.prefix = prefix;
        self.prefix_from = Some(from);
    }

    fn range(&self, from: u64, to: u64) -> Vec<u8> {
        let first = self.pos.saturating_sub(self.ring.len() as u64);
        let from = from.max(first);
        let to = to.min(self.pos);
        if from >= to {
            return Vec::new();
        }
        let skip = usize::try_from(from - first).unwrap_or(usize::MAX);
        let take = usize::try_from(to - from).unwrap_or(0);
        self.ring.iter().skip(skip).take(take).copied().collect()
    }

    fn head(&self, from: u64, to: u64) -> Vec<u8> {
        let Some(base) = self.prefix_from else {
            return Vec::new();
        };
        let lo = usize::try_from(from.saturating_sub(base)).unwrap_or(usize::MAX);
        let hi = usize::try_from(to.saturating_sub(base))
            .unwrap_or(0)
            .min(self.prefix.len());
        self.prefix.get(lo..hi).unwrap_or_default().to_vec()
    }
}

struct Tap<R> {
    r: R,
    kept: std::rc::Rc<std::cell::RefCell<Kept>>,
}

impl<R: Read> Read for Tap<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.r.read(buf)?;
        self.kept
            .borrow_mut()
            .keep(buf.get(..n).unwrap_or_default());
        Ok(n)
    }
}

fn discard_rest<R: Read>(reader: &mut brace::binary::Reader<R>) -> Result<(), String> {
    loop {
        match reader.peek_event().map_err(|e| e.to_string())? {
            Some(brace::binary::Event::Close) => {
                reader.next_event().map_err(|e| e.to_string())?;
                return Ok(());
            }
            Some(_) => {
                reader.discard_value().map_err(|e| e.to_string())?;
            }
            None => return Err("the stream ends inside an element".into()),
        }
    }
}

fn capture_dt_schema(
    path: &Path,
    element_at: u64,
    target: Option<&[usize]>,
) -> Result<Capture, String> {
    let mut file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    dtfile::container::read_header(&mut file).map_err(|e| e.to_string())?;
    let inflated = dtfile::container::inflate_reader(file).map_err(|e| e.to_string())?;
    let kept = std::rc::Rc::new(std::cell::RefCell::new(Kept::default()));
    let mut reader = brace::binary::Reader::new(Tap {
        r: inflated.take(element_at.saturating_add(CAPTURE_LIMIT)),
        kept: std::rc::Rc::clone(&kept),
    });
    let element = loop {
        let start = reader.offset();
        match reader.next_event().map_err(|e| e.to_string())? {
            Some(brace::binary::Event::Open) => {}
            Some(_) => continue,
            None => return Err("the stream has no DataBase element".into()),
        }
        let is_database = match reader.next_event().map_err(|e| e.to_string())? {
            Some(brace::binary::Event::Atom(name)) => name
                .as_str()
                .is_some_and(|n| n.eq_ignore_ascii_case("DataBase")),
            Some(brace::binary::Event::Close) => continue,
            Some(brace::binary::Event::Open) => {
                discard_rest(&mut reader)?;
                false
            }
            None => return Err("the stream ends inside an element".into()),
        };
        if is_database {
            break start;
        }
        discard_rest(&mut reader)?;
    };
    kept.borrow_mut().arm(element);
    let root_target = vec![1, 0];
    let mut full = root_target.clone();
    full.extend(target.unwrap_or_default());
    let mut cur: Vec<usize> = vec![1];
    let mut record = None;
    let mut node = None;
    let mut window = None;
    let mut end = None;
    loop {
        let pos = reader.offset();
        if cur == root_target && record.is_none() {
            record = Some(pos);
        }
        if target.is_some() && cur == full && node.is_none() {
            node = Some(pos);
        }
        if let (Some(n), None) = (node, &window)
            && pos >= n + WINDOW_SIDE as u64
        {
            window = Some(
                kept.borrow()
                    .range(n.saturating_sub(WINDOW_SIDE as u64), n + WINDOW_SIDE as u64),
            );
        }
        let event = match reader.next_event() {
            Ok(Some(event)) => event,
            Ok(None) | Err(_) => break,
        };
        match event {
            brace::binary::Event::Open => cur.push(0),
            brace::binary::Event::Atom(_) => {
                if let Some(last) = cur.last_mut() {
                    *last += 1;
                }
            }
            brace::binary::Event::Close => {
                cur.pop();
                if let Some(last) = cur.last_mut() {
                    *last += 1;
                }
            }
        }
        if record.is_some() && (cur.len() < 2 || cur.get(..2) == Some(&[1, 1][..])) {
            end = Some(reader.offset());
            break;
        }
    }
    let record = record.ok_or("the schema of DataBase was not found")?;
    let end = end.unwrap_or_else(|| reader.offset());
    let kept = kept.borrow();
    let head = kept.head(record, end.min(record + HEAD_BYTES as u64));
    let (window_offset, window) = match node {
        Some(n) => {
            let start = n.saturating_sub(WINDOW_SIDE as u64);
            let from = start.max(record);
            let to = (n + WINDOW_SIDE as u64).min(end);
            let bytes = match window {
                Some(bytes) => {
                    let skip = usize::try_from(from - start).unwrap_or(0);
                    let take = usize::try_from(to.saturating_sub(from)).unwrap_or(0);
                    bytes.into_iter().skip(skip).take(take).collect()
                }
                None => kept.range(from, to),
            };
            (from - record, bytes)
        }
        None => (0, Vec::new()),
    };
    Ok(Capture {
        element,
        record,
        head,
        node: node.map(|n| n - record),
        window_offset,
        window,
    })
}

fn text_failure(
    record: Record,
    what: &'static str,
    at: String,
    why: String,
    bytes: &[u8],
    locate: fn(&str) -> Option<Vec<usize>>,
) -> SchemaFailure {
    let head = bytes
        .get(..HEAD_BYTES.min(bytes.len()))
        .unwrap_or_default()
        .to_vec();
    let node = locate(&at).and_then(|path| text_node_offset(bytes, &path));
    let (window_offset, window) = match node {
        Some(n) => {
            let from = n.saturating_sub(WINDOW_SIDE);
            let to = (n + WINDOW_SIDE).min(bytes.len());
            (
                from as u64,
                bytes.get(from..to).unwrap_or_default().to_vec(),
            )
        }
        None => (0, Vec::new()),
    };
    SchemaFailure {
        record,
        what,
        at,
        why,
        element_offset: None,
        record_offset: None,
        node_offset: node.map(|n| n as u64),
        head,
        window_offset,
        window,
    }
}

fn text_node_offset(bytes: &[u8], path: &[usize]) -> Option<usize> {
    let mut cur: Vec<usize> = Vec::new();
    let mut i = 0;
    let mut started = false;
    while i < bytes.len() {
        let b = *bytes.get(i)?;
        if b.is_ascii_whitespace() || b == b',' || (!started && b >= 0x80) {
            i += 1;
            continue;
        }
        if b == b'}' {
            cur.pop();
            if cur.is_empty() {
                return None;
            }
            if let Some(last) = cur.last_mut() {
                *last += 1;
            }
            i += 1;
            continue;
        }
        if started && cur == path || !started && path.is_empty() {
            return Some(i);
        }
        started = true;
        match b {
            b'{' => {
                cur.push(0);
                i += 1;
                continue;
            }
            b'"' => {
                i += 1;
                while i < bytes.len() {
                    if bytes.get(i) == Some(&b'"') {
                        if bytes.get(i + 1) == Some(&b'"') {
                            i += 2;
                            continue;
                        }
                        i += 1;
                        break;
                    }
                    i += 1;
                }
            }
            _ => {
                while i < bytes.len() && !matches!(bytes.get(i), Some(b',' | b'}')) {
                    i += 1;
                }
            }
        }
        if let Some(last) = cur.last_mut() {
            *last += 1;
        }
    }
    None
}

fn dbnames_node_path(at: &str) -> Option<Vec<usize>> {
    if at == "file" {
        return Some(Vec::new());
    }
    let i: usize = at
        .strip_prefix("entries[")?
        .strip_suffix(']')?
        .parse()
        .ok()?;
    Some(vec![1, i.checked_add(1)?])
}

fn infobase_into(path: &Path, survey: &mut Survey) -> Result<(), String> {
    let file_bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let mut opts = onecd::OpenOptions::read_only();
    opts.locking = onecd::Locking::None;
    let raw = infobase::raw::RawIb::open_with(path, opts).map_err(|e| e.to_string())?;
    let info = raw.db().info();
    let mut base = InfobaseSurvey {
        file_bytes,
        version: info.version,
        page_size: info.page_size,
        pages: info.pages,
        free_pages: info.free_pages,
        table_errors: raw.db().table_errors().len() as u64,
        ..InfobaseSurvey::default()
    };
    {
        let txn = raw.db().read();
        for name in &info.tables {
            if name.starts_with('_') {
                base.data_tables += 1;
            } else {
                let slots = txn.table(name).ok().map(|t| t.num_slots());
                base.service_tables.push((name.clone(), slots));
            }
        }
    }
    survey.infobase = Some(base);
    let names = raw.dbnames_text().map_err(|e| e.to_string())?;
    if let Err(ibschema::Error::Parse { what, at, why }) = ibschema::dbnames::DbNames::parse(&names)
    {
        survey.schema_failure = Some(text_failure(
            Record::DbNames,
            what,
            at,
            why,
            &names,
            dbnames_node_path,
        ));
        return Ok(());
    }
    let schema = raw.dbschema_text().map_err(|e| e.to_string())?;
    if let Err(ibschema::Error::Parse { what, at, why }) =
        ibschema::logical::LogicalSchema::from_text(&schema)
    {
        survey.schema_failure = Some(text_failure(
            Record::DbSchema,
            what,
            at,
            why,
            &schema,
            ibschema::logical::node_path,
        ));
    }
    Ok(())
}
