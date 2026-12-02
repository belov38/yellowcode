use crate::runtime::{InputError, read_request};
use std::io::{self, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;
use yellowcode_core::service::thin as codec;
use yellowcode_server::service::ResponseData;
use yellowcode_server::thin::{Encoding, ThinConfig, ThinServer, negotiate, open_process};

const MAX_BODY: u64 = 64 * 1024 * 1024;

pub struct Config {
    pub base: std::path::PathBuf,
    pub listen: SocketAddr,
    pub alias: Option<String>,
    pub idle: Duration,
    pub max_connections: usize,
}

pub fn run(config: Config, err: &mut dyn Write) -> Result<(), String> {
    let base = codec::FileBase::open(&config.base)?;
    let process = open_process(&base)?;
    process.on_notice(Arc::new(|text: &str| {
        let _ = writeln!(io::stderr(), "yellowcode: {text}");
    }));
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
    let server = ThinServer::new(
        Arc::clone(&process),
        ThinConfig {
            alias,
            locale: base.locale(),
        },
    )
    .map_err(|r| format!("the configuration is not served yet: {r}"))?;
    let listener = TcpListener::bind(config.listen).map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    writeln!(
        err,
        "yellowcode: the server of the thin client listens on http://{address} (confver {})",
        server.model().confver
    )
    .map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let result = serve(
        Arc::new(server),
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
    server: Arc<ThinServer>,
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
    server: &ThinServer,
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
        let mut request = match read_request(&mut reader, origin) {
            Ok(r) => r,
            Err(InputError::Io(_)) => return,
            Err(e) => {
                let _ = write(stream, &plain(e.status()), None);
                return;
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
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| server.handle(&request)))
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
        if written.is_err() {
            return;
        }
    }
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
    if !body.is_empty() && compressible(&response.headers) {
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

fn write(
    mut stream: &TcpStream,
    response: &ResponseData,
    encoding: Option<Encoding>,
) -> io::Result<()> {
    let bytes = wire(response, encoding)?;
    stream.write_all(&bytes)?;
    stream.flush()
}
