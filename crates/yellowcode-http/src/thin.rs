use crate::runtime::{InputError, RawRequest, decode_request, read_raw_request};
use std::io::{self, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use yellowcode_core::service::thin as codec;
use yellowcode_server::front::{Front, Raw, cookie_tag};
use yellowcode_server::service::ResponseData;
use yellowcode_server::service::wire::{Unimplemented, WireResponse};
use yellowcode_server::thin::{Encoding, ThinConfig, ThinServer, negotiate, open_process};

const MAX_BODY: u64 = 64 * 1024 * 1024;

pub struct Config {
    pub base: std::path::PathBuf,
    pub listen: SocketAddr,
    pub alias: Option<String>,
    pub idle: Duration,
    pub max_connections: usize,
    pub restore_modules: Option<Arc<yellowcode_core::plain::restored::ReplicaRestorer>>,
    pub platform_data: Option<std::path::PathBuf>,
    pub on_listening: Option<Box<dyn FnOnce() + Send>>,
}

pub fn run(mut config: Config, err: &mut dyn Write) -> Result<(), String> {
    let restorer = config
        .restore_modules
        .clone()
        .map(|r| r as Arc<dyn mdconf::ModuleRestorer>);
    yellowcode_core::platform::warm_catalog_in_background();
    let base = codec::FileBase::open_restoring(&config.base, restorer)?;
    if let Some(restorer) = &config.restore_modules {
        for line in restorer.warnings() {
            writeln!(err, "yellowcode: warning: {line}").map_err(|e| e.to_string())?;
        }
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
    let process = open_process(&base, &alias)?;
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
    let listener = TcpListener::bind(config.listen).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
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
    if let (Ok(server), Some(dir)) = (&server, &config.platform_data) {
        server.set_system_files(crate::platform_files::system_files(dir)?);
    }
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

pub fn serve(
    server: Arc<Front>,
    listener: TcpListener,
    config: &Config,
    stop: &Arc<AtomicBool>,
    log: Arc<dyn Log>,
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
        let (server, counter, log, origin, idle) = (
            Arc::clone(&server),
            Arc::clone(&open),
            Arc::clone(&log),
            origin.clone(),
            config.idle,
        );
        let spawned = std::thread::Builder::new()
            .name(format!("yellowcode-thin-c{number}"))
            .stack_size(memory_budget::OWNER_WORKER_STACK_BYTES)
            .spawn(move || {
                connection(&server, &stream, &origin, idle, number, &*log);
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
            thin_request(server, stream, raw, origin, number, log)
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
    log.line(&format!(
        "thin c{number}: {} {}{cmd} {sent} -> {} {}",
        request.method,
        request.path,
        response.status,
        response.body.len()
    ));
    written.is_ok()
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
