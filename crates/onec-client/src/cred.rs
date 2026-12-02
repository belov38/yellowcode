use aes::Aes256;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};
use base64::Engine;
use sha2::{Digest, Sha256};
use v8users::password::{self, Algorithm};

const CRED_IV: [u8; 16] = hex16("8e716cb23d487a0628bb6569209a7b9d");
const R1_KEY: [u8; 32] = hex32("a3aeb390acbc1580aebf118dd5629be42e0e07adb134356a831053c5718109cd");
const R1_IV: [u8; 16] = hex16("143a95ee632fd5c0c525dc1f36cc5a8e");
const R1_INC: [u8; 16] = hex16("fe301afcbc4759814ba64577c29298a1");
const EPH_MASK: [u8; 16] = hex16("130af692542dc12e2ec12d5492f60a13");

#[derive(Debug, thiserror::Error)]
pub enum CredError {
    #[error("credAns4 too short: {0} bytes, need at least 49")]
    Ans4TooShort(usize),
}

const fn hex16(s: &str) -> [u8; 16] {
    let b = s.as_bytes();
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = (hex_nibble(b[i * 2]) << 4) | hex_nibble(b[i * 2 + 1]);
        i += 1;
    }
    out
}

const fn hex32(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (hex_nibble(b[i * 2]) << 4) | hex_nibble(b[i * 2 + 1]);
        i += 1;
    }
    out
}

const fn hex_nibble(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        b'A'..=b'F' => c - b'A' + 10,
        _ => 0,
    }
}

fn aes_cbc_encrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    debug_assert_eq!(data.len() % 16, 0, "CBC input must be block-aligned");
    let cipher = Aes256::new(key.into());
    let mut prev = *iv;
    let mut out = Vec::with_capacity(data.len());
    let (blocks, _) = data.as_chunks::<16>();
    for chunk in blocks {
        let mut block = *chunk;
        for i in 0..16 {
            block[i] ^= prev[i];
        }
        cipher.encrypt_block((&mut block).into());
        prev = block;
        out.extend_from_slice(&block);
    }
    out
}

fn aes_cbc_decrypt(key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Vec<u8> {
    debug_assert_eq!(data.len() % 16, 0, "CBC input must be block-aligned");
    let cipher = Aes256::new(key.into());
    let mut prev = *iv;
    let mut out = Vec::with_capacity(data.len());
    let (blocks, _) = data.as_chunks::<16>();
    for chunk in blocks {
        let mut block = *chunk;
        let cipher_block = block;
        cipher.decrypt_block((&mut block).into());
        for i in 0..16 {
            block[i] ^= prev[i];
        }
        prev = cipher_block;
        out.extend_from_slice(&block);
    }
    out
}

fn step_iv(iv: &[u8; 16], inc: &[u8; 16]) -> [u8; 16] {
    let mut out = [0u8; 16];
    let mut carry = 0u16;
    for i in 0..16 {
        let s = iv[i] as u16 + inc[i] as u16 + carry;
        out[i] = (s & 0xFF) as u8;
        carry = s >> 8;
    }
    out
}

pub fn unmask(x: &[u8]) -> Vec<u8> {
    let mut out = x.to_vec();
    for i in 0..16.min(out.len()) {
        out[i] ^= EPH_MASK[i];
    }
    out
}

pub fn pwkey(password: &str, strong: bool) -> [u8; 32] {
    login_key(password, strong, Algorithm::Sha1, &[])
}

pub fn login_key(password: &str, strong: bool, algorithm: Algorithm, salt: &[u8]) -> [u8; 32] {
    let material = if strong {
        password.to_string()
    } else {
        password::upper(password)
    };
    let salt = base64::engine::general_purpose::STANDARD.encode(salt);
    server::stored_key(&password::stored_hash(algorithm, &material, &salt))
}

pub fn hash_algorithm(hash_type: u8) -> Option<Algorithm> {
    Algorithm::from_code(u32::from(hash_type))
}

fn tail_pad(data: &[u8], tail: &[u8; 16]) -> Vec<u8> {
    let mut n = 16 - (data.len() % 16);
    if n == 0 {
        n = 16;
    }
    let mut out = data.to_vec();
    out.extend_from_slice(&tail[..n - 1]);
    out.push(n as u8);
    out
}

fn crc32_le(data: &[u8]) -> [u8; 4] {
    crc32fast::hash(data).to_le_bytes()
}

pub fn build_cred_req1(username: &str, noise: &[u8; 16], pad_tail: &[u8; 16]) -> Vec<u8> {
    let name = username.as_bytes();
    let mut body = Vec::with_capacity(6 + 16 + name.len() + 4);
    body.push(0x01);
    body.push(0x10);
    body.extend_from_slice(noise);
    body.extend_from_slice(&(name.len() as u32).to_le_bytes());
    body.extend_from_slice(name);
    let crc = crc32_le(&body);
    body.extend_from_slice(&crc);
    let iv = step_iv(&R1_IV, &R1_INC);
    aes_cbc_encrypt(&R1_KEY, &iv, &tail_pad(&body, pad_tail))
}

pub fn build_cred_req3(rc: &[u8; 32], key: &[u8; 32], pad_tail: &[u8; 16]) -> Vec<u8> {
    let erc = aes_cbc_encrypt(key, &CRED_IV, &tail_pad(&unmask(rc), pad_tail));
    let mut head = Vec::with_capacity(2 + erc.len() + 4);
    head.push(0x03);
    head.push(erc.len() as u8);
    head.extend_from_slice(&erc);
    let crc = crc32_le(&head);
    head.extend_from_slice(&crc);
    head
}

pub fn recover_rs(ans4: &[u8], rc: &[u8; 32]) -> Result<[u8; 32], CredError> {
    if ans4.len() < 1 + 48 {
        return Err(CredError::Ans4TooShort(ans4.len()));
    }
    let ers: [u8; 48] = ans4[1..49]
        .try_into()
        .map_err(|_| CredError::Ans4TooShort(ans4.len()))?;
    let dec = aes_cbc_decrypt(rc, &CRED_IV, &ers);
    let unmasked = unmask(&dec[..32]);
    let mut rs = [0u8; 32];
    rs.copy_from_slice(&unmasked[..32]);
    Ok(rs)
}

pub fn build_cred_req5(
    rs: &[u8; 32],
    session_key: &[u8; 32],
    password: &str,
    pad_tail: &[u8; 16],
) -> Vec<u8> {
    let pw = password.as_bytes();
    let mut body = Vec::with_capacity(1 + 32 + 4 + pw.len() + 4);
    body.push(0x20);
    body.extend_from_slice(session_key);
    body.extend_from_slice(&(pw.len() as u32).to_le_bytes());
    body.extend_from_slice(pw);
    let crc = crc32_le(&body);
    body.extend_from_slice(&crc);
    let mut iv_rev = CRED_IV;
    iv_rev.reverse();
    aes_cbc_encrypt(rs, &iv_rev, &tail_pad(&body, pad_tail))
}

pub fn cred_blob(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn cred_from_json(body: &[u8]) -> Result<Vec<u8>, String> {
    let body = body.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(body);
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }
    let json =
        crate::json::parse(body).map_err(|e| format!("{} at byte {}", e.message, e.offset))?;
    let crate::json::Json::Object(members) = json else {
        return Err(format!("{} instead of an object", json.kind()));
    };
    if members.is_empty() {
        return Ok(Vec::new());
    }
    let mut creds = members.iter().filter(|(k, _)| k == "cred");
    let Some((_, cred)) = creds.next() else {
        return Err("no cred in the answer".into());
    };
    if creds.next().is_some() {
        return Err("cred is given more than once".into());
    }
    let crate::json::Json::String(text) = cred else {
        return Err(format!("cred is {}, not a string", cred.kind()));
    };
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|e| format!("cred is not base64: {e}"))
}

pub fn cred_json(blob: &[u8]) -> String {
    format!("{{\r\n\"cred\": \"{}\"\r\n}}", cred_blob(blob))
}

#[derive(Clone, PartialEq, Eq)]
pub struct Ans2 {
    pub noise: [u8; 16],
    pub hash_type: u8,
    pub salt: Vec<u8>,
    pub strong: bool,
}

impl std::fmt::Debug for Ans2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ans2")
            .field("hash_type", &self.hash_type)
            .field("salt_len", &self.salt.len())
            .field("strong", &self.strong)
            .finish_non_exhaustive()
    }
}

fn open_round1(blob: &[u8]) -> Option<Vec<u8>> {
    if !blob.len().is_multiple_of(16) || blob.len() > MAX_BLOB {
        return None;
    }
    let iv = step_iv(&R1_IV, &R1_INC);
    let plain = aes_cbc_decrypt(&R1_KEY, &iv, blob);
    unpad(plain)
}

const MAX_BLOB: usize = 4096;

fn unpad(mut plain: Vec<u8>) -> Option<Vec<u8>> {
    let pad = usize::from(*plain.last()?);
    if pad == 0 || pad > 16 {
        return None;
    }
    plain.truncate(plain.len().saturating_sub(pad));
    Some(plain)
}

fn take<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if rest.len() < n {
        return None;
    }
    let (head, tail) = rest.split_at(n);
    *rest = tail;
    Some(head)
}

fn crc_follows(plain: &[u8], body_len: usize) -> bool {
    match (plain.get(..body_len), plain.get(body_len..)) {
        (Some(body), Some(crc)) => crc == crc32_le(body),
        _ => false,
    }
}

pub fn parse_cred_ans2(blob: &[u8]) -> Option<Ans2> {
    let plain = open_round1(blob)?;
    let mut rest = plain.as_slice();
    let noise_len = *take(&mut rest, 1)?.first()?;
    let noise: [u8; 16] = take(&mut rest, usize::from(noise_len))?.try_into().ok()?;
    let hash_type = *take(&mut rest, 1)?.first()?;
    let salt_len = *take(&mut rest, 1)?.first()?;
    let salt = take(&mut rest, usize::from(salt_len))?.to_vec();
    let strong = *take(&mut rest, 1)?.first()? != 0;
    let body_len = plain.len() - rest.len();
    (rest.len() == 4 && crc_follows(&plain, body_len)).then_some(Ans2 {
        noise,
        hash_type,
        salt,
        strong,
    })
}

pub mod server {
    use super::*;

    pub fn stored_key(stored_hash: &str) -> [u8; 32] {
        Sha256::digest(stored_hash.as_bytes()).into()
    }

    pub fn parse_cred_req1(blob: &[u8]) -> Option<String> {
        let plain = open_round1(blob)?;
        let mut rest = plain.as_slice();
        if take(&mut rest, 1)? != [0x01] || take(&mut rest, 1)? != [0x10] {
            return None;
        }
        take(&mut rest, 16)?;
        let len: [u8; 4] = take(&mut rest, 4)?.try_into().ok()?;
        let name = take(&mut rest, usize::try_from(u32::from_le_bytes(len)).ok()?)?;
        let name = std::str::from_utf8(name).ok()?.to_owned();
        let body_len = plain.len() - rest.len();
        (rest.len() == 4 && crc_follows(&plain, body_len)).then_some(name)
    }

    pub fn build_cred_ans2(
        noise: &[u8; 16],
        hash_type: u8,
        salt: &[u8],
        strong: bool,
        pad_tail: &[u8; 16],
    ) -> Vec<u8> {
        let mut body = Vec::with_capacity(4 + 16 + salt.len() + 4);
        body.push(0x10);
        body.extend_from_slice(noise);
        body.push(hash_type);
        body.push(u8::try_from(salt.len()).unwrap_or(u8::MAX));
        body.extend_from_slice(salt.get(..usize::from(u8::MAX)).unwrap_or(salt));
        body.push(u8::from(strong));
        let crc = crc32_le(&body);
        body.extend_from_slice(&crc);
        let iv = step_iv(&R1_IV, &R1_INC);
        aes_cbc_encrypt(&R1_KEY, &iv, &tail_pad(&body, pad_tail))
    }

    pub fn open_cred_req3(blob: &[u8], key: &[u8; 32]) -> Option<[u8; 32]> {
        if blob.len() != 54 || blob.first() != Some(&0x03) || blob.get(1) != Some(&0x30) {
            return None;
        }
        if blob.get(50..) != Some(&crc32_le(blob.get(..50)?)[..]) {
            return None;
        }
        let dec = aes_cbc_decrypt(key, &CRED_IV, blob.get(2..50)?);
        if dec.last() != Some(&0x10) {
            return None;
        }
        unmask(dec.get(..32)?).try_into().ok()
    }

    pub fn build_cred_ans4(rc: &[u8; 32], rs: &[u8; 32], pad_tail: &[u8; 16]) -> Vec<u8> {
        let ers = aes_cbc_encrypt(rc, &CRED_IV, &tail_pad(&unmask(rs), pad_tail));
        let mut out = Vec::with_capacity(1 + ers.len() + 1 + 4);
        out.push(0x30);
        out.extend_from_slice(&ers);
        out.push(0x30);
        let crc = crc32_le(&out);
        out.extend_from_slice(&crc);
        out
    }

    pub fn open_cred_req5(blob: &[u8], rs: &[u8; 32]) -> Option<String> {
        if !blob.len().is_multiple_of(16) || blob.len() > MAX_BLOB {
            return None;
        }
        let mut iv_rev = CRED_IV;
        iv_rev.reverse();
        let plain = unpad(aes_cbc_decrypt(rs, &iv_rev, blob))?;
        let mut rest = plain.as_slice();
        if take(&mut rest, 1)? != [0x20] {
            return None;
        }
        take(&mut rest, 32)?;
        let len: [u8; 4] = take(&mut rest, 4)?.try_into().ok()?;
        let password = take(&mut rest, usize::try_from(u32::from_le_bytes(len)).ok()?)?;
        let password = std::str::from_utf8(password).ok()?.to_owned();
        let body_len = plain.len() - rest.len();
        (rest.len() == 4 && crc_follows(&plain, body_len)).then_some(password)
    }
}
