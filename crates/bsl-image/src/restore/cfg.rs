use super::OP_END;
use crate::image::{Instr, ModuleImage, ProcImage};
use crate::ops::ArgKind;
use crate::{ListingError, RestoreError};

pub(crate) const OP_LINE: u16 = 1;

pub(crate) struct ProcCfg<'a> {
    pub img: &'a ModuleImage,
    pub proc: &'a ProcImage,
    pub start: usize,
    pub end: usize,
}

impl<'a> ProcCfg<'a> {
    pub(crate) fn new(img: &'a ModuleImage, index: usize) -> Result<Self, RestoreError> {
        let p = img.procs.get(index).ok_or(RestoreError::Unsupported {
            what: "no such procedure",
        })?;
        if p.external {
            return Err(RestoreError::Unsupported {
                what: "global method reference",
            });
        }
        if p.start >= img.cmd.len() {
            return Err(ListingError::BadProcStart {
                name: p.name.clone(),
                start: p.start,
            }
            .into());
        }
        let end = img.cmd[p.start..]
            .iter()
            .position(|i| i.op == OP_END)
            .map(|k| p.start + k)
            .ok_or(RestoreError::Unsupported {
                what: "procedure without end",
            })?;
        for l in &p.labels {
            if l.addr < p.start || l.addr > end {
                return Err(ListingError::BadLabel {
                    name: l.name.clone(),
                    addr: l.addr,
                }
                .into());
            }
        }
        Ok(ProcCfg {
            img,
            proc: p,
            start: p.start,
            end,
        })
    }

    pub(crate) fn ins(&self, addr: usize) -> Option<Instr> {
        self.img.cmd.get(addr).copied()
    }

    pub(crate) fn op(&self, addr: usize) -> Option<u16> {
        self.ins(addr).map(|i| i.op)
    }

    pub(crate) fn target(&self, addr: usize) -> Result<usize, RestoreError> {
        let arg = self.img.cmd[addr].arg;
        usize::try_from(arg)
            .ok()
            .filter(|t| (self.start..=self.end).contains(t))
            .ok_or(RestoreError::ControlFlow {
                addr,
                op: "jump out of the procedure",
            })
    }

    pub(crate) fn returns_to_end(&self, t: usize) -> bool {
        (self.start..=self.end).contains(&t)
            && self.img.cmd[t..self.end].iter().all(|i| i.op == OP_LINE)
    }

    pub(crate) fn bad(&self, addr: usize, kind: ArgKind, index: i64) -> RestoreError {
        RestoreError::Listing(ListingError::BadIndex { addr, kind, index })
    }
}
