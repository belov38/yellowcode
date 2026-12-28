use std::io::Read;
use std::path::PathBuf;
use std::sync::OnceLock;

use yellowcode_core::service::thin::{Digest, Sha256};

pub(crate) fn build_id() -> &'static [u8; 32] {
    static ID: OnceLock<[u8; 32]> = OnceLock::new();
    ID.get_or_init(|| {
        executable()
            .and_then(std::fs::File::open)
            .and_then(hash_of)
            .unwrap_or_else(|_| {
                let started = std::time::SystemTime::now();
                Sha256::digest(format!("{} {started:?}", env!("CARGO_PKG_VERSION"))).into()
            })
    })
}

fn executable() -> std::io::Result<PathBuf> {
    if cfg!(target_os = "linux") {
        return Ok(PathBuf::from("/proc/self/exe"));
    }
    std::env::current_exe()
}

fn hash_of(mut from: impl Read) -> std::io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut block = vec![0; 1 << 20];
    loop {
        match from.read(&mut block)? {
            0 => return Ok(hash.finalize().into()),
            n => hash.update(block.get(..n).unwrap_or_default()),
        }
    }
}
