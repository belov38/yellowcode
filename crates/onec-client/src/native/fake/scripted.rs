use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;

use base64::Engine as _;
use des::cipher::{BlockEncrypt, KeyInit};

use crate::native::cipher::ChannelCipher;
use crate::native::keyx::{ChannelKey, offer_letter};
use crate::native::rsa::RsaKey;
use crate::native::stream::{self, GREETING, MessageStream};
use crate::native::{BOM, NativeError};

pub(crate) fn des3_cbc_encrypt_raw(key: &[u8], iv: &[u8], plain: &[u8]) -> Vec<u8> {
    let cipher = des::TdesEde3::new_from_slice(key).unwrap();
    let mut prev: [u8; 8] = iv.try_into().unwrap();
    let mut out = Vec::new();
    let (blocks, rest) = plain.as_chunks::<8>();
    assert!(rest.is_empty());
    for chunk in blocks {
        let x: [u8; 8] = std::array::from_fn(|i| chunk[i] ^ prev[i]);
        let mut block = des::cipher::generic_array::GenericArray::from(x);
        cipher.encrypt_block(&mut block);
        prev.copy_from_slice(&block);
        out.extend_from_slice(&block);
    }
    out
}

pub(crate) fn des3_cbc_encrypt(key: &[u8], iv: &[u8], data: &[u8], fill: u8) -> Vec<u8> {
    let pad = 8 - data.len() % 8;
    let mut plain = data.to_vec();
    plain.extend(std::iter::repeat_n(fill, pad - 1));
    plain.push(pad as u8);
    des3_cbc_encrypt_raw(key, iv, &plain)
}

pub(crate) fn text(s: &str) -> Vec<u8> {
    [BOM, s.as_bytes()].concat()
}

pub(crate) fn channel_key(level: u8) -> ChannelKey {
    ChannelKey {
        level,
        key: vec![0x31; 24],
        iv: vec![0x52; 8],
        iv_step: vec![0x63; 8],
    }
}

pub(crate) fn key_answer_at(request: &[u8], reply: &str, level: u8) -> Vec<u8> {
    let len = usize::from(u16::from_le_bytes([request[0], request[1]]));
    let head = std::str::from_utf8(&request[2..2 + len]).unwrap();
    let b64 = head
        .split("{#base64:")
        .nth(1)
        .unwrap()
        .split('}')
        .next()
        .unwrap();
    let n = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .unwrap();
    let ChannelKey {
        key: k,
        iv,
        iv_step: step,
        ..
    } = channel_key(level);
    let e = base64::engine::general_purpose::STANDARD;
    let blk = format!(
        "\u{feff}\"{}\",{{#base64:{}}},{{#base64:{}}},{{#base64:{}}}",
        offer_letter(level),
        e.encode(&k),
        e.encode(&iv),
        e.encode(&step)
    );
    let mut plain = (blk.len() as u16).to_le_bytes().to_vec();
    plain.extend_from_slice(blk.as_bytes());
    let rsa_block = RsaKey::from_parts(&n, &[1]).encrypt_pkcs1(&plain, 0x77);
    let enc = e.encode(&rsa_block);
    let wrapped: Vec<&str> = enc
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    let shead = format!("\u{feff}{{#base64:{}}}", wrapped.join("\r\r\n"));
    let mut out = (shead.len() as u16).to_le_bytes().to_vec();
    out.extend_from_slice(shead.as_bytes());
    out.extend(des3_cbc_encrypt(&k, &iv, &text(reply), 0x01));
    out
}

pub enum Incoming<'a> {
    Key(&'a str),
    PlainFirst(&'a str),
    Text(&'a str),
    Binary(&'a [u8]),
}

pub enum Scripted {
    Text(String),
    Binary(Vec<u8>),
    Drop,
    Partial(Vec<u8>),
    EmptyKey,
}

pub type Handler = Arc<dyn Fn(bool, Incoming<'_>) -> Scripted + Send + Sync>;

pub fn spawn_scripted(handler: Handler) -> u16 {
    spawn_scripted_at(handler, 0)
}

pub fn spawn_scripted_at(handler: Handler, level: u8) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming() {
            let Ok(s) = s else { return };
            let handler = handler.clone();
            std::thread::spawn(move || {
                let _ = serve_scripted(s, &handler, level);
            });
        }
    });
    port
}

fn serve_scripted(s: TcpStream, handler: &Handler, level: u8) -> Result<(), NativeError> {
    let mut w = s.try_clone()?;
    w.write_all(&GREETING)?;
    let mut st = MessageStream::new(s);
    let first = st.read_message()?;
    let plain = first.strip_prefix(BOM);
    let call = match plain {
        Some(t) => String::from_utf8_lossy(t).to_string(),
        None => {
            let len = usize::from(u16::from_le_bytes([first[0], first[1]]));
            String::from_utf8_lossy(&first[2 + len..]).to_string()
        }
    };
    let call = call.trim_start_matches('\u{feff}');
    let manager = call.contains("RegMngrCntxt:RegMngrCntxt");
    let incoming = if plain.is_some() {
        Incoming::PlainFirst(call)
    } else {
        Incoming::Key(call)
    };
    match (handler(manager, incoming), plain.is_some()) {
        (Scripted::Text(t), false) => {
            st.send_message(&key_answer_at(&first, &t, level))?;
            if level > 0 {
                st.set_cipher(ChannelCipher::new(&channel_key(level), 0x5eed)?);
            }
        }
        (Scripted::Text(t), true) => st.send_message(&text(&t))?,
        (Scripted::EmptyKey, _) => {
            let mut wire = stream::M3.to_vec();
            wire.extend_from_slice(&[0x5a; 16]);
            wire.extend_from_slice(&stream::M1);
            w.write_all(&wire)?;
            return Ok(());
        }
        (Scripted::Binary(_) | Scripted::Drop | Scripted::Partial(_), _) => return Ok(()),
    }
    loop {
        let msg = st.read_message()?;
        let answer = match msg.strip_prefix(BOM) {
            Some(t) => handler(manager, Incoming::Text(&String::from_utf8_lossy(t))),
            None => handler(manager, Incoming::Binary(&msg)),
        };
        match answer {
            Scripted::Text(t) => st.send_message(&text(&t))?,
            Scripted::Binary(b) => st.send_message(&b)?,
            Scripted::Partial(b) => {
                w.write_all(&b)?;
                return Ok(());
            }
            Scripted::Drop | Scripted::EmptyKey => return Ok(()),
        }
    }
}
