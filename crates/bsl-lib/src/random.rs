use sha2::{Digest, Sha256};

const SEEDLEN: usize = 55;
const BLOCK: usize = 256;
const H_CARRY_BYTES: usize = 33;
const RESEED_INTERVAL: u64 = 1 << 48;

pub struct Generator {
    v: [u8; SEEDLEN],
    c: [u8; SEEDLEN],
    reseed_counter: u64,
    seed: Option<(u32, u32)>,
    block: [u8; BLOCK],
    left: usize,
}

fn hash(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

fn hash_df(input: &[&[u8]]) -> [u8; SEEDLEN] {
    let bits = ((SEEDLEN * 8) as u32).to_le_bytes();
    let mut out = [0u8; SEEDLEN];
    for (i, chunk) in out.chunks_mut(32).enumerate() {
        let counter = [(i + 1) as u8];
        let mut parts: Vec<&[u8]> = vec![&counter, &bits];
        parts.extend_from_slice(input);
        let d = hash(&parts);
        chunk.copy_from_slice(&d[..chunk.len()]);
    }
    out
}

fn add_be(a: &mut [u8; SEEDLEN], b: &[u8]) {
    add_be_low(a, b, SEEDLEN);
}

fn add_be_low(a: &mut [u8; SEEDLEN], b: &[u8], width: usize) {
    let mut carry = 0u16;
    let mut bi = b.iter().rev();
    for x in a.iter_mut().rev().take(width) {
        let s = u16::from(*x) + u16::from(*bi.next().unwrap_or(&0)) + carry;
        *x = s as u8;
        carry = s >> 8;
    }
}

fn seed_input(word: u32, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    v[..4].copy_from_slice(&word.to_le_bytes());
    v
}

impl Generator {
    pub fn seeded(seed: u32) -> Generator {
        let mut g = Generator::instantiate(&seed_input(seed, 32), &seed_input(seed, 16));
        g.seed = Some((seed, seed));
        g
    }

    pub fn from_entropy(entropy: [u8; 32], nonce: [u8; 16]) -> Generator {
        Generator::instantiate(&entropy, &nonce)
    }

    fn instantiate(entropy: &[u8], nonce: &[u8]) -> Generator {
        let v = hash_df(&[entropy, nonce]);
        let c = hash_df(&[&[0u8], &v]);
        Generator {
            v,
            c,
            reseed_counter: 1,
            seed: None,
            block: [0; BLOCK],
            left: 0,
        }
    }

    fn reseed(&mut self, entropy: [u8; 32]) {
        let input = match &mut self.seed {
            Some((e, n)) => {
                *e = ((u64::from(*e) + 1) % u64::from(u32::MAX)) as u32;
                *n = ((u64::from(*n) + 2) % u64::from(u32::MAX)) as u32;
                seed_input(*e, 32)
            }
            None => entropy.to_vec(),
        };
        self.v = hash_df(&[&[1u8], &self.v, &input]);
        self.c = hash_df(&[&[0u8], &self.v]);
        self.reseed_counter = 1;
    }

    fn refill(&mut self, entropy: impl FnOnce() -> [u8; 32]) {
        if self.reseed_counter > RESEED_INTERVAL {
            self.reseed(entropy());
        }
        let mut data = self.v;
        for chunk in self.block.chunks_mut(32) {
            chunk.copy_from_slice(&hash(&[&data]));
            add_be(&mut data, &[1]);
        }
        let h = hash(&[&[3u8], &self.v]);
        let counter = self.reseed_counter.to_be_bytes();
        add_be(&mut self.v, &counter);
        let c = self.c;
        add_be(&mut self.v, &c);
        add_be_low(&mut self.v, &h, H_CARRY_BYTES);
        self.reseed_counter += 1;
        self.left = BLOCK;
    }

    pub fn word(&mut self, entropy: impl FnOnce() -> [u8; 32]) -> u32 {
        if self.left < 4 {
            self.refill(entropy);
        }
        let i = self.left - 4;
        self.left = i;
        u32::from_le_bytes([
            self.block[i],
            self.block[i + 1],
            self.block[i + 2],
            self.block[i + 3],
        ])
    }

    pub fn number(&mut self, lo: u32, hi: u32, mut entropy: impl FnMut() -> [u8; 32]) -> u32 {
        let (lo, hi) = if hi > lo {
            (lo, hi)
        } else if lo - hi <= 1 {
            return lo;
        } else {
            (hi + 1, lo - 1)
        };
        let span = hi - lo;
        let shift = 32 - (32 - span.leading_zeros());
        loop {
            let w = self.word(&mut entropy);
            let v = w.checked_shr(shift).unwrap_or(0);
            if v <= span {
                return v + lo;
            }
        }
    }
}
