use crate::runtime::{InputError, RawRequest, decode_request, read_raw_request};
use std::collections::HashMap;
use std::io::{self, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use yellowcode_core::service::thin as codec;
use yellowcode_server::front::{Front, Raw, cookie_tag};
use yellowcode_server::service::wire::{Unimplemented, WireResponse};
use yellowcode_server::service::{RequestData, ResponseData};
use yellowcode_server::thin::{
    Encoding, ThinConfig, ThinServer, negotiate, open_process_at, seance_of,
};

const MAX_BODY: u64 = 64 * 1024 * 1024;

pub struct Config {
    pub base: std::path::PathBuf,
    pub listen: SocketAddr,
    pub alias: Option<String>,
    pub idle: Duration,
    pub max_connections: usize,
    pub restore_modules: Option<Arc<yellowcode_core::plain::restored::ReplicaRestorer>>,
    pub on_listening: Option<Box<dyn FnOnce() + Send>>,
    pub failure_bodies: Option<std::path::PathBuf>,
}

pub fn run(mut config: Config, err: &mut dyn Write) -> Result<(), String> {
    let restorer = config
        .restore_modules
        .clone()
        .map(|r| r as Arc<dyn mdconf::ModuleRestorer>);
    yellowcode_core::platform::warm_catalog_in_background();
    let mut base = codec::FileBase::open_restoring(&config.base, restorer)?;
    if let Some(warning) = base.configuration_warning() {
        writeln!(err, "yellowcode: warning: {warning}").map_err(|e| e.to_string())?;
    }
    if let Some(restorer) = &config.restore_modules {
        let restored = restorer.restored();
        if !restored.is_empty() {
            writeln!(
                err,
                "yellowcode: warning: {} modules of the configuration are stored without their source text and run from texts restored from their images (--no-restore-modules to refuse them):",
                restored.len()
            )
            .map_err(|e| e.to_string())?;
            for path in &restored {
                writeln!(err, "yellowcode: warning:   {path}").map_err(|e| e.to_string())?;
            }
        }
        let unrestored = restorer.unrestored();
        if !unrestored.is_empty() {
            writeln!(
                err,
                "yellowcode: warning: {} modules of the configuration are stored without their source text and have no text; a use of one is refused by its name:",
                unrestored.len()
            )
            .map_err(|e| e.to_string())?;
            for path in &unrestored {
                writeln!(err, "yellowcode: warning:   {path}").map_err(|e| e.to_string())?;
            }
        }
        for line in restorer.warnings() {
            writeln!(err, "yellowcode: warning: {line}").map_err(|e| e.to_string())?;
        }
        base.set_unrestored_modules(unrestored);
    }
    let alias = config.alias.clone().unwrap_or_else(|| {
        let p = if config.base.is_dir() {
            config.base.as_path()
        } else {
            config.base.parent().unwrap_or(&config.base)
        };
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "base".to_owned())
    });
    let listener = TcpListener::bind(config.listen).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let process = open_process_at(&base, &alias, Some(address))?;
    process.on_notice(Arc::new(|text: &str| {
        let _ = writeln!(io::stderr(), "yellowcode: {text}");
    }));
    let server = ThinServer::new(
        Arc::clone(&process),
        ThinConfig {
            alias,
            locale: base.locale(),
        },
    )
    .map_err(|r| r.to_string());
    match &server {
        Ok(server) => writeln!(
            err,
            "yellowcode: the server listens on http://{address} (confver {}): the thin client, /hs and /ws",
            server.model().confver
        ),
        Err(reason) => writeln!(
            err,
            "yellowcode: the server listens on http://{address}: /hs and /ws; the thin client is not served: {reason}"
        ),
    }
    .map_err(|e| e.to_string())?;
    if let Ok(server) = &server {
        for (what, reason) in server.model().refusals() {
            writeln!(
                err,
                "yellowcode: the thin client is served without {what}: {reason}"
            )
            .map_err(|e| e.to_string())?;
        }
    }
    if let Some(on_listening) = config.on_listening.take() {
        on_listening();
    }
    let seed = std::fs::canonicalize(&config.base).unwrap_or_else(|_| config.base.clone());
    let front = Front::new(
        Arc::clone(&process),
        server,
        address.port(),
        cookie_tag(seed.to_string_lossy().as_bytes()),
    );
    let stop = Arc::new(AtomicBool::new(false));
    let result = serve(
        Arc::new(front),
        listener,
        &config,
        &stop,
        Arc::new(StderrLog),
    );
    process.stop();
    drop(base);
    result.map_err(|e| e.to_string())
}

pub trait Log: Send + Sync {
    fn line(&self, text: &str);
}

struct StderrLog;

impl Log for StderrLog {
    fn line(&self, text: &str) {
        let _ = writeln!(io::stderr(), "{text}");
    }
}

pub const REASON_CHARS: usize = 200;

pub const SILENT_AFTER_LOGIN: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Logins {
    silent: Mutex<HashMap<String, Instant>>,
    dumps: Option<Dumps>,
}

pub const FAILURES_KEPT: usize = 200;

struct Dumps {
    dir: std::path::PathBuf,
    files: Mutex<(u64, std::collections::VecDeque<std::path::PathBuf>)>,
}

impl Dumps {
    fn open(dir: std::path::PathBuf) -> io::Result<Dumps> {
        std::fs::create_dir_all(&dir)?;
        let mut found: Vec<(u64, std::path::PathBuf)> = std::fs::read_dir(&dir)?
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                let (n, rest) = name.split_once('-')?;
                (rest.ends_with(".txt") && n.len() == 8)
                    .then(|| n.parse().ok())
                    .flatten()
                    .map(|n| (n, e.path()))
            })
            .collect();
        found.sort();
        let next = found.last().map_or(1, |(n, _)| n + 1);
        Ok(Dumps {
            dir,
            files: Mutex::new((next, found.into_iter().map(|(_, p)| p).collect())),
        })
    }

    fn write(
        &self,
        number: u64,
        request: &RequestData,
        response: &ResponseData,
    ) -> io::Result<String> {
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let name = format!("{:08}-c{number}-{}.txt", files.0, response.status);
        files.0 += 1;
        std::fs::write(self.dir.join(&name), dump_text(request, response))?;
        files.1.push_back(self.dir.join(&name));
        while files.1.len() > FAILURES_KEPT {
            if let Some(old) = files.1.pop_front() {
                let _ = std::fs::remove_file(old);
            }
        }
        Ok(name)
    }
}

fn dump_text(request: &RequestData, response: &ResponseData) -> Vec<u8> {
    let login = matches!(
        request.path.as_str(),
        "/e1cib/login" | "/e1cib/additionalAuthSettings"
    );
    let mut out = Vec::new();
    let query: Vec<String> = request
        .query
        .iter()
        .map(|(k, v)| {
            if v.is_empty() {
                k.clone()
            } else {
                format!("{k}={v}")
            }
        })
        .collect();
    let target = if query.is_empty() || login {
        request.path.clone()
    } else {
        format!("{}?{}", request.path, query.join("&"))
    };
    out.extend_from_slice(format!("{} {target}\n", request.method).as_bytes());
    for (k, v) in &request.headers {
        if k.eq_ignore_ascii_case("Authorization") || k.eq_ignore_ascii_case("Cookie") {
            continue;
        }
        out.extend_from_slice(format!("{k}: {v}\n").as_bytes());
    }
    out.push(b'\n');
    if login {
        out.extend_from_slice("<тело входа не записывается>".as_bytes());
    } else {
        out.extend_from_slice(&request.body);
    }
    out.extend_from_slice(format!("\n\n--- {}\n", response.status).as_bytes());
    for (k, v) in &response.headers {
        out.extend_from_slice(format!("{k}: {v}\n").as_bytes());
    }
    out.push(b'\n');
    out.extend_from_slice(&response.body);
    out.push(b'\n');
    out
}

impl Logins {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Instant>> {
        self.silent.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn heard(&self, seance: &str) {
        self.lock().remove(seance);
    }

    fn logged_in(&self, seance: String) {
        self.lock().insert(seance, Instant::now());
    }

    fn silent(&self, after: Duration) -> Vec<String> {
        let mut map = self.lock();
        let gone: Vec<String> = map
            .iter()
            .filter(|(_, at)| at.elapsed() >= after)
            .map(|(s, _)| s.clone())
            .collect();
        for s in &gone {
            map.remove(s);
        }
        gone
    }
}

pub fn serve(
    server: Arc<Front>,
    listener: TcpListener,
    config: &Config,
    stop: &Arc<AtomicBool>,
    log: Arc<dyn Log>,
) -> io::Result<()> {
    let dumps = match &config.failure_bodies {
        Some(dir) => Some(Dumps::open(dir.clone())?),
        None => None,
    };
    let logins = Arc::new(Logins {
        dumps,
        ..Logins::default()
    });
    let watching = Arc::new(AtomicBool::new(true));
    {
        let (logins, watching, log) =
            (Arc::clone(&logins), Arc::clone(&watching), Arc::clone(&log));
        let _ = std::thread::Builder::new()
            .name("yellowcode-thin-logins".to_owned())
            .spawn(move || {
                while watching.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(500));
                    for seance in logins.silent(SILENT_AFTER_LOGIN) {
                        log.line(&format!(
                            "thin-silent: сеанс {seance}: после login нет запросов {} с",
                            SILENT_AFTER_LOGIN.as_secs()
                        ));
                    }
                }
            });
    }
    let served = accept(server, listener, config, stop, log, &logins);
    watching.store(false, Ordering::SeqCst);
    served
}

fn accept(
    server: Arc<Front>,
    listener: TcpListener,
    config: &Config,
    stop: &Arc<AtomicBool>,
    log: Arc<dyn Log>,
    logins: &Arc<Logins>,
) -> io::Result<()> {
    let open = Arc::new(AtomicUsize::new(0));
    let origin = format!("http://{}", listener.local_addr()?);
    let mut number = 0u64;
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let stream = match stream {
            Ok(s) => s,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        number += 1;
        if open.fetch_add(1, Ordering::SeqCst) >= config.max_connections {
            open.fetch_sub(1, Ordering::SeqCst);
            log.line(&format!(
                "thin c{number}: refused, {} connections",
                config.max_connections
            ));
            crate::close_gracefully(&stream);
            continue;
        }
        let (server, counter, log, origin, idle, logins) = (
            Arc::clone(&server),
            Arc::clone(&open),
            Arc::clone(&log),
            origin.clone(),
            config.idle,
            Arc::clone(logins),
        );
        let spawned = std::thread::Builder::new()
            .name(format!("yellowcode-thin-c{number}"))
            .stack_size(memory_budget::OWNER_WORKER_STACK_BYTES)
            .spawn(move || {
                connection(&server, &stream, &origin, idle, number, &*log, &logins);
                crate::close_gracefully(&stream);
                counter.fetch_sub(1, Ordering::SeqCst);
            });
        if spawned.is_err() {
            open.fetch_sub(1, Ordering::SeqCst);
        }
    }
    Ok(())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

fn connection(
    server: &Front,
    stream: &TcpStream,
    origin: &str,
    idle: Duration,
    number: u64,
    log: &dyn Log,
    logins: &Logins,
) {
    if stream.set_read_timeout(Some(idle)).is_err() || stream.set_write_timeout(Some(idle)).is_err()
    {
        return;
    }
    let mut reader = stream;
    loop {
        match stream.peek(&mut [0u8; 1]) {
            Ok(n) if n > 0 => {}
            _ => return,
        }
        let raw = match read_raw_request(&mut reader) {
            Ok(r) => r,
            Err(InputError::Io(_)) => return,
            Err(e) => {
                let _ = write(stream, &plain(e.status()), None);
                return;
            }
        };
        let keep = if Front::is_thin(&raw.target) {
            thin_request(server, stream, raw, origin, number, log, logins)
        } else {
            service_request(server, stream, &raw, number, log)
        };
        if !keep {
            return;
        }
    }
}

fn thin_request(
    server: &Front,
    stream: &TcpStream,
    raw: RawRequest,
    origin: &str,
    number: u64,
    log: &dyn Log,
    logins: &Logins,
) -> bool {
    let mut request = match decode_request(raw, origin) {
        Ok(r) => r,
        Err(e) => {
            let _ = write(stream, &plain(e.status()), None);
            return false;
        }
    };
    let cmd = request
        .query
        .iter()
        .find(|(k, _)| k == "cmd")
        .map(|(_, v)| format!("?cmd={v}"))
        .unwrap_or_default();
    let sent = request.body.len();
    if let Some(seance) = header(&request.headers, "vrs-session").and_then(seance_of) {
        logins.heard(&seance);
    }
    let response = match decode(&request.headers, &request.body) {
        Ok(body) => {
            request.body = body;
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| server.thin(&request)))
                .unwrap_or_else(|_| plain(500))
        }
        Err(status) => plain(status),
    };
    let encoding = negotiate(header(&request.headers, "Accept-Encoding"));
    let written = write(stream, &response, Some(encoding));
    let sync = header(&request.headers, "Pragma")
        .and_then(|p| p.split(',').find_map(|x| x.trim().strip_prefix("sync=")))
        .filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
        .map(|n| format!(" sync={n}"))
        .unwrap_or_default();
    log.line(&format!(
        "thin c{number}: {} {}{cmd} {sent} -> {} {}{sync}",
        request.method,
        request.path,
        response.status,
        response.body.len()
    ));
    if let Some(line) = journal_line(number, &request.method, &request.path, &cmd, &response) {
        log.line(&line);
    }
    if response.status >= 400
        && let Some(dumps) = &logins.dumps
    {
        match dumps.write(number, &request, &response) {
            Ok(name) => log.line(&format!("thin-dump c{number}: {name}")),
            Err(e) => log.line(&format!("thin-dump c{number}: не записан: {e}")),
        }
    }
    if request.method == "POST"
        && request.path == "/e1cib/login"
        && response.status == 200
        && let Some(seance) = header(&response.headers, "vrs-session").and_then(seance_of)
    {
        logins.logged_in(seance);
    }
    written.is_ok()
}

fn journal_line(
    number: u64,
    method: &str,
    path: &str,
    cmd: &str,
    response: &ResponseData,
) -> Option<String> {
    let at = format!("c{number}: {method} {path}{cmd} -> {}", response.status);
    if response.status >= 400 {
        let (reason, text) = failure_reason(response);
        let reason = reason.map(|r| format!(" reason={r}")).unwrap_or_default();
        return Some(format!("thin-fail {at}{reason} {text}"));
    }
    let mut marks = Vec::new();
    if header(&response.headers, "vrs-messages") == Some("1") {
        marks.push("messages");
    }
    if cmd == "?cmd=synchException" {
        marks.push("synchException");
    }
    if contains(&response.body, b"<exception ") || contains(&response.body, b"Exception\"") {
        marks.push("exception");
    }
    (!marks.is_empty()).then(|| format!("thin-mark {at} {}", marks.join(",")))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn failure_reason(response: &ResponseData) -> (Option<String>, String) {
    let body = String::from_utf8_lossy(&response.body);
    let body = body.trim_start_matches('\u{feff}');
    if body.is_empty() {
        return (None, "без тела".to_owned());
    }
    if body.contains("<exception") {
        let reason = attribute(body, "reason");
        let mut texts = Vec::new();
        let mut rest = body;
        while let Some(at) = rest.find("<descr") {
            let after = &rest[at..];
            let (Some(open), Some(close)) = (after.find('>'), after.find("</descr>")) else {
                break;
            };
            if open < close {
                texts.push(unescape(&after[open + 1..close]));
            }
            rest = &after[close + "</descr>".len()..];
        }
        if !texts.is_empty() {
            return (reason, short(&texts.join(" / ")));
        }
        return (reason, format!("тело {} байт", response.body.len()));
    }
    let plain = header(&response.headers, "Content-Type")
        .is_some_and(|t| t.starts_with("text/plain"))
        || !body.trim_start().starts_with('<');
    if plain {
        return (None, short(body));
    }
    (None, format!("тело {} байт", response.body.len()))
}

fn attribute(body: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let at = body.find(&key)? + key.len();
    let len = body[at..].find('"')?;
    Some(body[at..at + len].to_owned())
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#xA;", "\n")
        .replace("&#xD;", "")
        .replace("&amp;", "&")
}

fn short(text: &str) -> String {
    let mut out = String::new();
    let mut quote: Option<char> = None;
    for c in text.trim().chars() {
        match quote {
            Some(end) => {
                if c == end {
                    quote = None;
                    out.push_str("…»");
                }
            }
            None => match c {
                '«' => {
                    quote = Some('»');
                    out.push('«');
                }
                '"' => {
                    quote = Some('"');
                    out.push('«');
                }
                '\r' => {}
                '\n' => out.push_str(" | "),
                c if c.is_control() => out.push(' '),
                c => out.push(c),
            },
        }
    }
    if quote.is_some() {
        out.push_str("…»");
    }
    let out = out.trim();
    match out.char_indices().nth(REASON_CHARS) {
        Some((cut, _)) => format!("{}…", &out[..cut]),
        None => out.to_owned(),
    }
}

fn service_request(
    server: &Front,
    stream: &TcpStream,
    raw: &RawRequest,
    number: u64,
    log: &dyn Log,
) -> bool {
    let peer = stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_owned());
    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        server.wire(&Raw {
            method: &raw.method,
            target: &raw.target,
            headers: &raw.headers,
            body: &raw.body,
            peer: &peer,
        })
    }))
    .unwrap_or(Err(Unimplemented("an internal error of the replica")));
    let path = raw.target.split('?').next().unwrap_or_default();
    let (status, size, written, close) = match answer {
        Ok(response) => {
            let close = response.headers.iter().any(|(k, v)| {
                k.eq_ignore_ascii_case("Connection") && v.eq_ignore_ascii_case("close")
            });
            let size = response.body.as_ref().map_or(0, Vec::len);
            (response.status, size, write_wire(stream, &response), close)
        }
        Err(refusal) => {
            let response = ResponseData {
                status: 501,
                headers: vec![(
                    "Content-Type".to_owned(),
                    "text/plain; charset=utf-8".to_owned(),
                )],
                body: format!("yellowcode: {refusal}").into_bytes(),
            };
            log.line(&format!("http c{number}: {refusal}"));
            (
                501,
                response.body.len(),
                write(stream, &response, None),
                false,
            )
        }
    };
    log.line(&format!(
        "http c{number}: {} {path} {} -> {status} {size}",
        raw.method,
        raw.body.len()
    ));
    written.is_ok() && !close
}

fn plain(status: u16) -> ResponseData {
    ResponseData {
        status,
        headers: vec![],
        body: vec![],
    }
}

fn decode(headers: &[(String, String)], body: &[u8]) -> Result<Vec<u8>, u16> {
    match header(headers, "Content-Encoding") {
        None => Ok(body.to_vec()),
        Some(e) if e.eq_ignore_ascii_case("zstd") || e.eq_ignore_ascii_case("deflate") => {
            codec::decode_bounded(body, Some(e), MAX_BODY).map_err(|_| 400)
        }
        Some(_) => Err(415),
    }
}

fn compressible(headers: &[(String, String)]) -> bool {
    header(headers, "Content-Type").is_some_and(|t| {
        t.starts_with("application/xml")
            || t.starts_with("text/")
            || t.starts_with("application/json")
    })
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

pub fn wire(response: &ResponseData, encoding: Option<Encoding>) -> io::Result<Vec<u8>> {
    let mut body = response.body.clone();
    let mut coded = None;
    if !body.is_empty()
        && !matches!(response.status, 400 | 402 | 404)
        && compressible(&response.headers)
    {
        match encoding {
            Some(Encoding::Zstd) => {
                body = codec::zstd_compress(&body);
                coded = Encoding::Zstd.name();
            }
            Some(Encoding::Deflate) => {
                body = codec::deflate_compress(&body)?;
                coded = Encoding::Deflate.name();
            }
            _ => {}
        }
    }
    let mut out = format!(
        "HTTP/1.1 {} {}\r\nConnection: Keep-Alive\r\n",
        response.status,
        reason(response.status)
    );
    if let Some(name) = coded {
        out.push_str(&format!("Content-Encoding: {name}\r\n"));
    }
    for (k, v) in &response.headers {
        if k.contains(['\r', '\n', ':']) || v.contains(['\r', '\n']) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad header"));
        }
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(&body);
    Ok(bytes)
}

pub fn wire_bytes(response: &WireResponse) -> io::Result<Vec<u8>> {
    let mut out = format!("HTTP/1.1 {} {}\r\n", response.status, response.reason);
    for (k, v) in &response.headers {
        if k.contains(['\r', '\n', ':']) || v.contains(['\r', '\n']) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "bad header"));
        }
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    if let Some(body) = &response.body {
        bytes.extend_from_slice(body);
    }
    Ok(bytes)
}

fn write_wire(mut stream: &TcpStream, response: &WireResponse) -> io::Result<()> {
    let bytes = wire_bytes(response)?;
    stream.write_all(&bytes)?;
    stream.flush()
}

fn write(
    mut stream: &TcpStream,
    response: &ResponseData,
    encoding: Option<Encoding>,
) -> io::Result<()> {
    let bytes = wire(response, encoding)?;
    stream.write_all(&bytes)?;
    stream.flush()
}
