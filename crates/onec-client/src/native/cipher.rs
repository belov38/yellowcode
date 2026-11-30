use std::collections::VecDeque;

use des::TdesEde3;
use des::cipher::generic_array::GenericArray;
use des::cipher::{BlockDecrypt, BlockEncrypt, KeyInit};

use super::NativeError;
use super::keyx::ChannelKey;

const BLOCK: usize = 8;

pub struct ChannelCipher {
    level: u8,
    key: TdesEde3,
    step: [u8; BLOCK],
    send_iv: [u8; BLOCK],
    recv_iv: [u8; BLOCK],
    pad: u64,
}

fn bad(m: impl std::fmt::Display) -> NativeError {
    NativeError::Crypto(format!("channel cipher: {m}"))
}

pub fn advance(iv: &mut [u8; BLOCK], step: &[u8; BLOCK]) {
    let mut carry = 0u16;
    for (a, b) in iv.iter_mut().zip(step) {
        let s = u16::from(*a) + u16::from(*b) + carry;
        *a = s as u8;
        carry = s >> 8;
    }
}

impl ChannelCipher {
    pub fn new(channel: &ChannelKey, seed: u64) -> Result<Self, NativeError> {
        let key = TdesEde3::new_from_slice(&channel.key).map_err(|_| bad("bad key length"))?;
        let iv: [u8; BLOCK] = channel
            .iv
            .as_slice()
            .try_into()
            .map_err(|_| bad("bad IV length"))?;
        let step: [u8; BLOCK] = channel
            .iv_step
            .as_slice()
            .try_into()
            .map_err(|_| bad("bad IV step length"))?;
        Ok(Self {
            level: channel.level,
            key,
            step,
            send_iv: iv,
            recv_iv: iv,
            pad: seed | 1,
        })
    }

    pub fn level(&self) -> u8 {
        self.level
    }

    fn digit(&self) -> u8 {
        b'0' + self.level
    }

    fn pad_byte(&mut self) -> u8 {
        let mut x = self.pad;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.pad = x;
        (x >> 24) as u8
    }

    pub fn seal(&mut self, payload: &[u8]) -> Vec<u8> {
        advance(&mut self.send_iv, &self.step);
        let mut plain = Vec::with_capacity(payload.len() + 1 + BLOCK);
        plain.push(self.digit());
        plain.extend_from_slice(payload);
        let n = BLOCK - plain.len() % BLOCK;
        for _ in 1..n {
            let b = self.pad_byte();
            plain.push(b);
        }
        plain.push(n as u8);
        let mut prev = self.send_iv;
        for chunk in plain.as_chunks_mut::<BLOCK>().0 {
            for (c, p) in chunk.iter_mut().zip(prev) {
                *c ^= p;
            }
            let mut block = GenericArray::from(*chunk);
            self.key.encrypt_block(&mut block);
            chunk.copy_from_slice(&block);
            prev = *chunk;
        }
        plain
    }

    pub fn open(&mut self, data: &[u8]) -> Result<Vec<u8>, NativeError> {
        let mut d = self.opener();
        d.feed(data);
        d.finish()?;
        Ok(d.out.into_iter().collect())
    }

    pub fn opener(&mut self) -> Opener {
        advance(&mut self.recv_iv, &self.step);
        Opener {
            key: self.key.clone(),
            prev: self.recv_iv,
            part: Vec::with_capacity(BLOCK),
            held: None,
            out: VecDeque::new(),
            digit: Some(self.digit()),
            bad_first: None,
            fed: 0,
        }
    }
}

pub struct Opener {
    key: TdesEde3,
    prev: [u8; BLOCK],
    part: Vec<u8>,
    held: Option<[u8; BLOCK]>,
    pub out: VecDeque<u8>,
    digit: Option<u8>,
    bad_first: Option<u8>,
    fed: u64,
}

impl Opener {
    pub fn feed(&mut self, mut data: &[u8]) {
        self.fed += data.len() as u64;
        while !data.is_empty() {
            let k = (BLOCK - self.part.len()).min(data.len());
            self.part.extend_from_slice(&data[..k]);
            data = &data[k..];
            if self.part.len() < BLOCK {
                break;
            }
            let chunk: [u8; BLOCK] = self.part[..].try_into().unwrap_or([0; BLOCK]);
            self.part.clear();
            let mut block = GenericArray::from(chunk);
            self.key.decrypt_block(&mut block);
            let mut plain = [0u8; BLOCK];
            for (i, b) in plain.iter_mut().enumerate() {
                *b = block[i] ^ self.prev[i];
            }
            self.prev = chunk;
            if let Some(h) = self.held.replace(plain) {
                self.out.extend(h);
            }
        }
        self.check_digit_lazily();
    }

    fn check_digit_lazily(&mut self) {
        if let Some(want) = self.digit
            && let Some(first) = self.out.front().copied()
        {
            self.digit = None;
            if first == want {
                self.out.pop_front();
            } else {
                self.bad_first = Some(first);
            }
        }
    }

    pub fn error(&self) -> Option<NativeError> {
        self.bad_first.map(|b| {
            bad(format!(
                "the message does not start with the digit of the channel level (byte {b:#04x})"
            ))
        })
    }

    pub fn finish(&mut self) -> Result<(), NativeError> {
        if !self.part.is_empty() || self.held.is_none() {
            return Err(bad(format!(
                "{} bytes is not a whole number of blocks",
                self.fed
            )));
        }
        let last = self.held.take().unwrap_or([0; BLOCK]);
        let pad = usize::from(last[BLOCK - 1]);
        if pad == 0 || pad > BLOCK {
            return Err(bad(format!("bad padding count {pad}")));
        }
        self.out.extend(&last[..BLOCK - pad]);
        self.check_digit_lazily();
        if self.digit.is_some() {
            return Err(bad("a message without the level digit"));
        }
        self.error().map_or(Ok(()), Err)
    }
}
