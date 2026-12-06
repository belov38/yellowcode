use super::lower::Lines;
use super::{Anchor, OP_END};
use crate::RestoreError;
use crate::image::ModuleImage;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Brk {
    Head,
    Cont { space: bool },
    Free { sticky: bool, own: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Seg {
    pub text: String,
    pub anchors: Vec<Anchor>,
    pub brk: Brk,
    pub depth: usize,
}

#[derive(Default)]
pub(crate) struct Out {
    pub segs: Vec<Seg>,
    pending: Vec<Anchor>,
    depth: usize,
}

impl Out {
    pub fn push(&mut self, s: &str) {
        if !self.pending.is_empty() {
            let anchors = std::mem::take(&mut self.pending);
            match self.segs.last_mut() {
                Some(last) if last.text.is_empty() => last.anchors.extend(anchors),
                _ => self.segs.push(Seg {
                    text: String::new(),
                    anchors,
                    brk: Brk::Cont { space: false },
                    depth: self.depth,
                }),
            }
        }
        match self.segs.last_mut() {
            Some(last) => last.text.push_str(s),
            None => self.segs.push(Seg {
                text: s.to_owned(),
                anchors: Vec::new(),
                brk: Brk::Cont { space: false },
                depth: self.depth,
            }),
        }
    }

    pub fn mark(&mut self, a: Anchor) {
        self.pending.push(a);
    }

    pub fn head(&mut self, depth: usize, anchor: Option<Anchor>) {
        self.depth = depth;
        self.segs.push(Seg {
            text: String::new(),
            anchors: anchor.into_iter().collect(),
            brk: Brk::Head,
            depth,
        });
    }

    pub fn keyword(&mut self, word: &str, anchor: Option<Anchor>) {
        self.segs.push(Seg {
            text: word.to_owned(),
            anchors: anchor.into_iter().collect(),
            brk: Brk::Cont { space: true },
            depth: self.depth,
        });
    }

    pub fn free(&mut self, text: String, depth: usize, sticky: bool, own: bool) {
        self.segs.push(Seg {
            text,
            anchors: Vec::new(),
            brk: Brk::Free { sticky, own },
            depth,
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Start {
    pub line: u32,
    pub fresh: bool,
}

pub(crate) fn start_of(img: &ModuleImage, index: usize) -> Result<Start, RestoreError> {
    let start = img.procs.get(index).map_or(0, |p| p.start);
    let Some(prev) = img
        .procs
        .iter()
        .filter(|p| !p.external && p.start < start)
        .max_by_key(|p| p.start)
    else {
        return Ok(Start {
            line: 1,
            fresh: true,
        });
    };
    let end = img
        .cmd
        .get(prev.start..)
        .and_then(|c| c.iter().position(|i| i.op == OP_END))
        .map(|k| prev.start + k)
        .ok_or(RestoreError::Unsupported {
            what: "procedure without end",
        })?;
    let line = end
        .checked_sub(1)
        .and_then(|a| img.cmd.get(a))
        .filter(|i| i.op == super::cfg::OP_LINE)
        .and_then(|i| u32::try_from(i.arg).ok())
        .ok_or(RestoreError::Placement { addr: end })?;
    Ok(Start { line, fresh: false })
}

pub(crate) fn layout(
    segs: &[Seg],
    wanted: &Lines,
    start: Start,
) -> Result<(String, BTreeMap<Anchor, u32>), RestoreError> {
    let mut w = Writer {
        text: String::new(),
        cur: start.line,
        fresh: start.fresh,
    };
    let mut actual = BTreeMap::new();
    let target = |s: &Seg| {
        s.anchors
            .iter()
            .filter_map(|a| wanted.get(a))
            .map(|l| l.0)
            .max()
    };
    let mut free: Vec<Option<u32>> = Vec::new();
    let mut i = 0;
    while i < segs.len() {
        let seg = &segs[i];
        let line = if let Brk::Free { .. } = seg.brk {
            if free.is_empty() {
                let n = segs[i..]
                    .iter()
                    .take_while(|s| matches!(s.brk, Brk::Free { .. }))
                    .count();
                free = w.free_lines(&segs[i..i + n], segs.get(i + n).and_then(target))?;
                free.reverse();
            }
            free.pop().flatten()
        } else {
            target(seg)
        };
        w.place(seg, line);
        for a in &seg.anchors {
            actual.insert(*a, w.cur);
        }
        w.write(&seg.text, seg.depth + 1);
        i += 1;
    }
    Ok((w.text, actual))
}

struct Writer {
    text: String,
    cur: u32,
    fresh: bool,
}

impl Writer {
    fn place(&mut self, seg: &Seg, line: Option<u32>) {
        let indent = match seg.brk {
            Brk::Cont { .. } => seg.depth + 1,
            Brk::Head | Brk::Free { .. } => seg.depth,
        };
        match line {
            Some(l) if l > self.cur => {
                let kept = self.text.trim_end_matches([' ', '\t']).len();
                self.text.truncate(kept);
                for _ in self.cur..l {
                    self.text.push('\n');
                }
                self.cur = l;
                self.tabs(indent);
            }
            _ if self.fresh => self.tabs(indent),
            _ => match seg.brk {
                Brk::Cont { space: false } => {}
                _ => self.text.push(' '),
            },
        }
        self.fresh = false;
    }

    fn tabs(&mut self, n: usize) {
        self.text.extend(std::iter::repeat_n('\t', n));
    }

    fn write(&mut self, s: &str, indent: usize) {
        for (k, part) in s.split('\n').enumerate() {
            if k > 0 {
                self.text.push('\n');
                self.cur = self.cur.saturating_add(1);
                self.tabs(indent);
            }
            self.text.push_str(part);
        }
    }

    fn free_lines(
        &self,
        group: &[Seg],
        next: Option<u32>,
    ) -> Result<Vec<Option<u32>>, RestoreError> {
        let g = group.len();
        let Some(next) = next else {
            return Ok(vec![None; g]);
        };
        let first_own = if self.fresh {
            self.cur
        } else {
            self.cur.saturating_add(1)
        };
        let avail = usize::try_from(next.saturating_sub(first_own)).unwrap_or(usize::MAX);
        let sticky = |s: &Seg| matches!(s.brk, Brk::Free { sticky: true, .. });
        let gn = group.iter().filter(|s| !sticky(s)).count();
        let own_lines = |count: usize| next - u32::try_from(count).unwrap_or(u32::MAX);
        if avail >= g {
            let first = own_lines(g);
            return Ok((0..g)
                .map(|k| Some(first + u32::try_from(k).unwrap_or(0)))
                .collect());
        }
        if avail >= gn && group.first().is_some_and(|s| !sticky(s)) {
            let mut line = own_lines(gn);
            let mut out = Vec::with_capacity(g);
            for (k, s) in group.iter().enumerate() {
                if k > 0 && !sticky(s) {
                    line += 1;
                }
                out.push(Some(line));
            }
            return Ok(out);
        }
        if group
            .iter()
            .any(|s| matches!(s.brk, Brk::Free { own: true, .. }))
        {
            return Err(RestoreError::Unrepresentable {
                addr: 0,
                what: "no line of its own for an annotation",
            });
        }
        let line = (next > self.cur || self.fresh).then_some(next);
        Ok(vec![line; g])
    }
}
