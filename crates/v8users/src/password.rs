use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use sha1::{Digest as _, Sha1};
use sha2::{Sha256, Sha512};
use subtle::ConstantTimeEq as _;

pub fn sha1_b64(s: &str) -> String {
    STANDARD.encode(Sha1::digest(s.as_bytes()))
}

pub fn upper(s: &str) -> String {
    s.to_uppercase()
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Hashes {
    pub plain: String,
    pub upper: String,
}

impl fmt::Debug for Hashes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let hide = |s: &str| if s.is_empty() { "" } else { "<redacted>" };
        f.debug_struct("Hashes")
            .field("plain", &hide(&self.plain))
            .field("upper", &hide(&self.upper))
            .finish()
    }
}

pub fn hashes(password: &str) -> Hashes {
    Hashes {
        plain: sha1_b64(password),
        upper: sha1_b64(&upper(password)),
    }
}

pub fn stored_value(h: &Hashes) -> String {
    format!("{},{}", h.plain, h.upper)
}

pub fn login_matches(stored_upper: &str, password: &str) -> bool {
    let mut stored = [0u8; 20];
    if stored_upper.len() != 28
        || STANDARD.decode_slice(stored_upper, &mut stored) != Ok(stored.len())
    {
        return false;
    }
    let candidate = Sha1::digest(upper(password).as_bytes());
    bool::from(candidate.as_slice().ct_eq(&stored))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
    Pbkdf2Sha256,
}

impl Algorithm {
    pub fn from_code(code: u32) -> Option<Algorithm> {
        match code {
            0 => Some(Algorithm::Sha1),
            1 => Some(Algorithm::Sha256),
            2 => Some(Algorithm::Sha512),
            3 => Some(Algorithm::Pbkdf2Sha256),
            _ => None,
        }
    }

    pub fn code(self) -> u8 {
        match self {
            Algorithm::Sha1 => 0,
            Algorithm::Sha256 => 1,
            Algorithm::Sha512 => 2,
            Algorithm::Pbkdf2Sha256 => 3,
        }
    }
}

pub fn stored_hash(algorithm: Algorithm, material: &str, salt: &str) -> String {
    match algorithm {
        Algorithm::Sha1 => sha1_b64(material),
        Algorithm::Sha256 => STANDARD.encode(
            Sha256::new()
                .chain_update(material)
                .chain_update(salt)
                .finalize(),
        ),
        Algorithm::Sha512 => STANDARD.encode(
            Sha512::new()
                .chain_update(material)
                .chain_update(salt)
                .finalize(),
        ),
        Algorithm::Pbkdf2Sha256 => {
            let mut password = Vec::with_capacity(material.len() + salt.len());
            password.extend_from_slice(material.as_bytes());
            password.extend_from_slice(salt.as_bytes());
            STANDARD.encode(pbkdf2_sha256(&password, b"", PBKDF2_ROUNDS))
        }
    }
}

pub fn salt_text(salt: &[u8; 32]) -> String {
    STANDARD.encode(salt)
}

const PBKDF2_ROUNDS: u32 = 16_000;

fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    let mut block = [0u8; 64];
    let hashed;
    let key = if key.len() > block.len() {
        hashed = Sha256::digest(key);
        hashed.as_slice()
    } else {
        key
    };
    for (to, from) in block.iter_mut().zip(key) {
        *to = *from;
    }
    let pad = |x: u8| block.map(|b| b ^ x);
    let inner = Sha256::new()
        .chain_update(pad(0x36))
        .chain_update(message)
        .finalize();
    Sha256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

fn pbkdf2_sha256(password: &[u8], salt: &[u8], rounds: u32) -> [u8; 64] {
    let mut out = [0u8; 64];
    for (index, chunk) in (1u32..).zip(out.chunks_mut(32)) {
        let mut first = Vec::with_capacity(salt.len() + 4);
        first.extend_from_slice(salt);
        first.extend_from_slice(&index.to_be_bytes());
        let mut u = hmac_sha256(password, &first);
        let mut t = u;
        for _ in 1..rounds {
            u = hmac_sha256(password, &u);
            for (a, b) in t.iter_mut().zip(u) {
                *a ^= b;
            }
        }
        chunk.copy_from_slice(&t);
    }
    out
}

pub fn login_matches_with(
    algorithm: Algorithm,
    stored_upper: &str,
    salt: &str,
    password: &str,
) -> bool {
    if algorithm == Algorithm::Sha1 {
        return login_matches(stored_upper, password);
    }
    let candidate = stored_hash(algorithm, &upper(password), salt);
    candidate.len() == stored_upper.len()
        && bool::from(candidate.as_bytes().ct_eq(stored_upper.as_bytes()))
}
