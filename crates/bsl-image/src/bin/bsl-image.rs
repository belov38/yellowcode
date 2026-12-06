use bsl_image::{parse_image, print_listing, restore};
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "usage: bsl-image listing <image> | restore <image> | compare <a> <b>";

fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let cmd = args.first().and_then(|a| a.to_str());
    let files: Vec<&Path> = args.iter().skip(1).map(Path::new).collect();
    match (cmd, files.as_slice()) {
        (Some("listing"), [image]) => listing(image, true),
        (Some("restore"), [image]) => listing(image, false),
        (Some("compare"), [a, b]) => compare(a, b),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn read(path: &Path) -> Result<Vec<u8>, ExitCode> {
    std::fs::read(path).map_err(|e| {
        eprintln!("{}: {e}", path.display());
        ExitCode::from(2)
    })
}

fn write_out(text: &str) -> ExitCode {
    let mut out = std::io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("stdout: {e}");
            ExitCode::from(2)
        }
    }
}

fn refused(kind: &str, detail: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("refused: {kind}\n{detail}");
    ExitCode::from(1)
}

fn listing(path: &Path, listing: bool) -> ExitCode {
    let bytes = match read(path) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let img = match parse_image(&bytes) {
        Ok(img) => img,
        Err(e) => return refused(&e.kind(), &e),
    };
    if listing {
        match print_listing(&img) {
            Ok(text) => write_out(&text),
            Err(e) => refused(&e.kind(), &e),
        }
    } else {
        match restore(&img) {
            Ok(text) => write_out(&text),
            Err(e) => refused(&e.kind(), &e),
        }
    }
}

fn compare(a: &Path, b: &Path) -> ExitCode {
    let (x, y) = match (read(a), read(b)) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(code), _) | (_, Err(code)) => return code,
    };
    if x == y {
        return write_out("equal\n");
    }
    let byte = x
        .iter()
        .zip(&y)
        .position(|(p, q)| p != q)
        .unwrap_or(x.len().min(y.len()));
    let mut line = format!("differ at byte {byte}");
    if let (Ok(p), Ok(q)) = (parse_image(&x), parse_image(&y))
        && p.cmd != q.cmd
    {
        let k = p
            .cmd
            .iter()
            .zip(&q.cmd)
            .position(|(i, j)| i != j)
            .unwrap_or(p.cmd.len().min(q.cmd.len()));
        line.push_str(&format!(", instruction {k}"));
    }
    line.push('\n');
    let code = write_out(&line);
    if code == ExitCode::SUCCESS {
        ExitCode::from(1)
    } else {
        code
    }
}
