use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::coll::{ExecCollation, Keys, infallible};
use bsl_prim::{Collation, Strength};
use query_ir::{ExecError, QValue};

use crate::model::{block, hash_inserts_peak, vec_block, vec_pushes_peak};

use super::fold::{LONGEST, fold};
use super::{code_points, push_units};

const MASK_CACHE: usize = 4096;

enum Item {
    Any,
    Lit(u32),
    Set(CharSet),
}

struct CharSet {
    negated: bool,
    singles: HashSet<u32>,
    ranges: Vec<(Vec<u8>, Vec<u8>)>,
}

impl CharSet {
    fn contains(&self, cp: u32, key: &[u8]) -> bool {
        let hit = self.singles.contains(&cp)
            || self
                .ranges
                .iter()
                .any(|(lo, hi)| lo.as_slice() <= key && key <= hi.as_slice());
        hit != self.negated
    }
}

pub struct LikePattern {
    items: Vec<Item>,
    lits: HashMap<u32, Vec<usize>>,
    any: Vec<usize>,
    sets: Vec<usize>,
    star: Vec<u64>,
    words: usize,
    cache: Mutex<HashMap<u32, Arc<[u64]>>>,
}

fn key_of_cp<C: Keys>(cp: u32, c: C) -> Result<Vec<u8>, C::Error> {
    let mut u = Vec::with_capacity(2);
    push_units(cp, &mut u);
    c.key(Strength::Tertiary, &u)
}

trait Sink {
    fn star(&mut self);
    fn any(&mut self);
    fn lit(&mut self, cp: u32);
    fn set_begin(&mut self, negated: bool);
    fn single(&mut self, cp: u32);
    fn range(&mut self, a: u32, b: u32);
    fn set_end(&mut self);
}

fn parse(p: &[u32], esc: Option<u32>, sink: &mut impl Sink) {
    let mut i = 0;
    while i < p.len() {
        let ch = p.get(i).copied().unwrap_or(0);
        let next = p.get(i + 1).copied();
        if Some(ch) == esc
            && let Some(nx) = next
        {
            sink.lit(nx);
            i += 2;
            continue;
        }
        i += 1;
        match ch {
            0x25 => sink.star(),
            0x5F => sink.any(),
            0x5B if i < p.len() => i += parse_set(p.get(i..).unwrap_or(&[]), esc, sink),
            _ => sink.lit(ch),
        }
    }
}

fn parse_set(p: &[u32], esc: Option<u32>, sink: &mut impl Sink) -> usize {
    let negated = p.first() == Some(&0x5E);
    let mut j = usize::from(negated);
    sink.set_begin(negated);
    while let Some((member, next)) = member(p, j, esc) {
        j = next;
        match member {
            Member::End => break,
            Member::Single(ch) => sink.single(ch),
            Member::Range(a, b) => sink.range(a, b),
        }
    }
    sink.set_end();
    j
}

pub(crate) fn escape_of(esc: Option<char>) -> Option<u32> {
    esc.filter(|c| !matches!(c, '%' | '_' | '[')).map(u32::from)
}

pub(crate) enum Member {
    End,
    Single(u32),
    Range(u32, u32),
}

pub(crate) fn member(p: &[u32], j: usize, esc: Option<u32>) -> Option<(Member, usize)> {
    let one = |j: usize| -> Option<(u32, bool, usize)> {
        let ch = *p.get(j)?;
        match p.get(j + 1) {
            Some(&nx) if Some(ch) == esc => Some((nx, true, j + 2)),
            _ => Some((ch, false, j + 1)),
        }
    };
    let (a, escaped, next) = one(j)?;
    if a == 0x5D && !escaped {
        return Some((Member::End, next));
    }
    if let Some((0x2D, false, high)) = one(next)
        && let Some((b, escaped, after)) = one(high)
        && (b != 0x5D || escaped)
    {
        return Some((Member::Range(a, b), after));
    }
    Some((Member::Single(a), next))
}

struct Build<C: Keys> {
    c: C,
    items: Vec<Item>,
    stars: Vec<usize>,
    set: Option<CharSet>,
    error: Option<C::Error>,
}

impl<C: Keys> Build<C> {
    fn key(&mut self, cp: u32) -> Option<Vec<u8>> {
        if self.error.is_some() {
            return None;
        }
        match key_of_cp(cp, self.c) {
            Ok(key) => Some(key),
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }
}

impl<C: Keys> Sink for Build<C> {
    fn star(&mut self) {
        self.stars.push(self.items.len());
    }

    fn any(&mut self) {
        self.items.push(Item::Any);
    }

    fn lit(&mut self, cp: u32) {
        self.items.push(Item::Lit(cp));
    }

    fn set_begin(&mut self, negated: bool) {
        self.set = Some(CharSet {
            negated,
            singles: HashSet::new(),
            ranges: Vec::new(),
        });
    }

    fn single(&mut self, cp: u32) {
        if let Some(set) = &mut self.set {
            set.singles.insert(cp);
        }
    }

    fn range(&mut self, a: u32, b: u32) {
        if self.set.is_some()
            && let (Some(a), Some(b)) = (self.key(a), self.key(b))
            && let Some(set) = &mut self.set
        {
            set.ranges.push(if a <= b { (a, b) } else { (b, a) });
        }
    }

    fn set_end(&mut self) {
        if let Some(set) = self.set.take() {
            self.items.push(Item::Set(set));
        }
    }
}

#[derive(Default)]
struct Shape {
    items: usize,
    lits: usize,
    any: usize,
    sets: usize,
    stars: usize,
    set_keys: usize,
    set_bytes: u64,
    singles: usize,
    ranges: usize,
}

impl Sink for Shape {
    fn star(&mut self) {
        self.stars += 1;
    }

    fn any(&mut self) {
        self.items += 1;
        self.any += 1;
    }

    fn lit(&mut self, _cp: u32) {
        self.items += 1;
        self.lits += 1;
    }

    fn set_begin(&mut self, _negated: bool) {
        self.singles = 0;
        self.ranges = 0;
    }

    fn single(&mut self, _cp: u32) {
        self.singles += 1;
    }

    fn range(&mut self, _a: u32, _b: u32) {
        self.ranges += 1;
        self.set_keys += 2;
    }

    fn set_end(&mut self) {
        self.items += 1;
        self.sets += 1;
        self.set_bytes += hash_inserts_peak(self.singles, size_of::<u32>() as u64)
            + vec_pushes_peak(self.ranges, size_of::<(Vec<u8>, Vec<u8>)>());
    }
}

impl LikePattern {
    pub fn compile(pat: &[u16], esc: Option<char>, c: &dyn Collation) -> LikePattern {
        infallible(Self::compile_with(pat, esc, c))
    }

    pub fn try_compile(
        pat: &[u16],
        esc: Option<char>,
        c: ExecCollation<'_>,
    ) -> Result<LikePattern, ExecError> {
        Self::compile_with(pat, esc, c)
    }

    fn compile_with<C: Keys>(
        pat: &[u16],
        esc: Option<char>,
        c: C,
    ) -> Result<LikePattern, C::Error> {
        let mut p: Vec<u32> = Vec::with_capacity(LONGEST * pat.len());
        p.extend(code_points(pat).flat_map(fold));
        let mut build = Build {
            c,
            items: Vec::new(),
            stars: Vec::new(),
            set: None,
            error: None,
        };
        parse(&p, escape_of(esc), &mut build);
        let Build {
            items,
            stars,
            error,
            ..
        } = build;
        if let Some(error) = error {
            return Err(error);
        }
        let k = items.len();
        let words = (k + 1).div_ceil(64);
        let mut star = vec![0u64; words];
        for s in stars {
            if let Some(w) = star.get_mut(s / 64) {
                *w |= 1 << (s % 64);
            }
        }
        let mut lits: HashMap<u32, Vec<usize>> = HashMap::new();
        let (mut any, mut sets) = (Vec::new(), Vec::new());
        for (j, it) in items.iter().enumerate() {
            match it {
                Item::Any => any.push(j),
                Item::Lit(cp) => lits.entry(*cp).or_default().push(j),
                Item::Set(_) => sets.push(j),
            }
        }
        Ok(LikePattern {
            items,
            lits,
            any,
            sets,
            star,
            words,
            cache: Mutex::new(HashMap::new()),
        })
    }

    fn mask<C: Keys>(&self, cp: u32, c: C) -> Result<Arc<[u64]>, C::Error> {
        if let Ok(cache) = self.cache.lock()
            && let Some(m) = cache.get(&cp)
        {
            return Ok(m.clone());
        }
        let ranged = self
            .sets
            .iter()
            .any(|&j| matches!(self.items.get(j), Some(Item::Set(s)) if !s.ranges.is_empty()));
        let key = match ranged {
            true => key_of_cp(cp, c)?,
            false => Vec::new(),
        };
        let mut m = vec![0u64; self.words];
        let mut set_bit = |j: usize| {
            if let Some(w) = m.get_mut(j / 64) {
                *w |= 1 << (j % 64);
            }
        };
        for &j in &self.any {
            set_bit(j);
        }
        if let Some(js) = self.lits.get(&cp) {
            for &j in js {
                set_bit(j);
            }
        }
        for &j in &self.sets {
            if let Some(Item::Set(s)) = self.items.get(j)
                && s.contains(cp, &key)
            {
                set_bit(j);
            }
        }
        let m: Arc<[u64]> = m.into();
        if let Ok(mut cache) = self.cache.lock()
            && cache.len() < MASK_CACHE
        {
            cache.insert(cp, m.clone());
        }
        Ok(m)
    }

    pub fn matches(&self, text: &[u16], c: &dyn Collation) -> bool {
        infallible(self.matches_with(text, c))
    }

    pub fn try_matches(&self, text: &[u16], c: ExecCollation<'_>) -> Result<bool, ExecError> {
        self.matches_with(text, c)
    }

    fn matches_with<C: Keys>(&self, text: &[u16], c: C) -> Result<bool, C::Error> {
        let k = self.items.len();
        let mut cur = vec![0u64; self.words];
        let mut next = vec![0u64; self.words];
        if let Some(w) = cur.first_mut() {
            *w = 1;
        }
        let mut local: HashMap<u32, Arc<[u64]>> = HashMap::new();
        for cp in code_points(text).flat_map(fold) {
            let m = match local.get(&cp) {
                Some(m) => m.clone(),
                None => {
                    let m = self.mask(cp, c)?;
                    local.insert(cp, m.clone());
                    m
                }
            };
            let mut carry = 0u64;
            let mut live = 0u64;
            for (((n, &s), &mk), &st) in next.iter_mut().zip(&cur).zip(m.iter()).zip(&self.star) {
                crate::probe::hit();
                let a = s & mk;
                *n = (a << 1) | carry | (s & st);
                carry = a >> 63;
                live |= *n;
            }
            if live == 0 {
                return Ok(false);
            }
            std::mem::swap(&mut cur, &mut next);
        }
        Ok(cur.get(k / 64).is_some_and(|w| w >> (k % 64) & 1 == 1))
    }
}

pub const LIKE_CP_KEY: u64 = 64;
const LIKE_COUNT_UNITS: usize = 4096;
const LIKE_FIXED: u64 = 1024;

fn pattern_bytes(units: usize, sh: &Shape, words: usize) -> u64 {
    let usize_ = size_of::<usize>();
    let key = block(LIKE_CP_KEY);
    let keys = (sh.set_keys + 1) as u64 * key;
    let positions = sh.lits as u64 * vec_block(4, usize_) + vec_pushes_peak(sh.lits, usize_);
    vec_block(LONGEST * units, size_of::<u32>())
        + vec_pushes_peak(sh.items, size_of::<Item>())
        + vec_pushes_peak(sh.stars, usize_)
        + vec_block(words, size_of::<u64>())
        + keys
        + sh.set_bytes
        + hash_inserts_peak(sh.lits, size_of::<(u32, Vec<usize>)>() as u64)
        + positions
        + vec_pushes_peak(sh.any, usize_)
        + vec_pushes_peak(sh.sets, usize_)
}

fn match_bytes(distinct: usize, words: usize) -> u64 {
    let slot = size_of::<(u32, Arc<[u64]>)>() as u64;
    let state = vec_block(words, size_of::<u64>());
    3 * state
        + (distinct as u64).saturating_mul(block(16 + 8 * words as u64))
        + hash_inserts_peak(distinct, slot)
        + hash_inserts_peak(distinct.min(MASK_CACHE), slot)
}

pub fn like_cost(
    s: &QValue,
    pat: &QValue,
    esc: Option<char>,
    charge: &mut dyn FnMut(u64) -> Result<(), ExecError>,
) -> Result<u64, ExecError> {
    let (QValue::String(s), QValue::String(p)) = (s, pat) else {
        return Ok(0);
    };
    let mut total = 0u64;
    let distinct = if s.0.len() > LIKE_COUNT_UNITS {
        let bits = block((0x11_0000 / 64) * 8);
        charge(bits)?;
        total += bits;
        let mut seen = vec![0u64; 0x11_0000 / 64];
        let mut d = 0usize;
        for cp in code_points(&s.0).flat_map(fold) {
            let (w, b) = ((cp / 64) as usize, cp % 64);
            if let Some(word) = seen.get_mut(w)
                && *word & (1 << b) == 0
            {
                *word |= 1 << b;
                d += 1;
            }
        }
        d
    } else {
        LONGEST * s.0.len()
    };
    let cps = vec_block(LONGEST * p.0.len(), size_of::<u32>());
    charge(cps)?;
    total += cps;
    let mut cp: Vec<u32> = Vec::with_capacity(LONGEST * p.0.len());
    cp.extend(code_points(&p.0).flat_map(fold));
    let mut sh = Shape::default();
    parse(&cp, escape_of(esc), &mut sh);
    drop(cp);
    let words = (sh.items + 1).div_ceil(64);
    let rest = LIKE_FIXED + pattern_bytes(p.0.len(), &sh, words) + match_bytes(distinct, words);
    charge(rest)?;
    total += rest;
    Ok(total)
}

pub fn like(s: &QValue, pat: &QValue, esc: Option<char>, c: &dyn Collation) -> Option<bool> {
    infallible(like_with(s, pat, esc, c))
}

pub fn try_like(
    s: &QValue,
    pat: &QValue,
    esc: Option<char>,
    c: ExecCollation<'_>,
) -> Result<Option<bool>, ExecError> {
    like_with(s, pat, esc, c)
}

fn like_with<C: Keys>(
    s: &QValue,
    pat: &QValue,
    esc: Option<char>,
    c: C,
) -> Result<Option<bool>, C::Error> {
    match (s, pat) {
        (QValue::String(s), QValue::String(p)) => Ok(Some(
            LikePattern::compile_with(&p.0, esc, c)?.matches_with(&s.0, c)?,
        )),
        _ => Ok(None),
    }
}
