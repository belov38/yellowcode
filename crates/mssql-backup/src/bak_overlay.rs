use std::collections::BTreeMap;

use crate::{
    bak_bytes::u16_at,
    bak_checksum::PAGE_SIZE,
    bak_pagemap::{self, PageOrigin},
    bak_read::{FIRST_FILE, PageBytes, PageSource},
};

const PFS_INTERVAL: u32 = 8_088;
const PAGES_PER_EXTENT: u64 = 8;
const PFS_ALLOCATED: u8 = 0x40;
const PFS_RECORD: usize = 4 + PFS_INTERVAL as usize;
const HEADER_SIZE: usize = 96;

#[derive(Debug, Clone)]
struct Laid {
    bytes: Box<PageBytes>,
    origin: Option<PageOrigin>,
}

#[derive(Debug)]
pub struct PageOverlay<S> {
    source: S,
    pages: BTreeMap<u32, Laid>,
    reached: u64,
}

impl<S: PageSource> PageOverlay<S> {
    pub fn new(source: S) -> PageOverlay<S> {
        PageOverlay {
            source,
            pages: BTreeMap::new(),
            reached: 0,
        }
    }

    pub fn insert(&mut self, page: u32, bytes: Box<PageBytes>, origin: Option<PageOrigin>) {
        self.pages.insert(page, Laid { bytes, origin });
    }

    pub fn reach(&mut self, pages: u64) {
        self.reached = self.reached.max(pages);
    }

    pub fn page(&self, page: u32) -> Option<&PageBytes> {
        self.pages.get(&page).map(|laid| &*laid.bytes)
    }

    pub fn pages(&self) -> impl ExactSizeIterator<Item = u32> + '_ {
        self.pages.keys().copied()
    }

    pub fn len(&self) -> usize {
        self.pages.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }

    pub fn source(&self) -> &S {
        &self.source
    }

    pub fn into_source(self) -> S {
        self.source
    }
}

fn pfs_byte(pfs: &PageBytes, page: u32) -> Result<u8, bak_pagemap::Error> {
    let bad =
        || bak_pagemap::Error::Inconsistent("a PFS page of the replay is not what a PFS page is");
    if u16_at(pfs, 22) != Some(1) {
        return Err(bad());
    }
    let at = usize::from(u16_at(pfs, PAGE_SIZE - 2).ok_or_else(bad)?);
    let length = usize::from(u16_at(pfs, at.checked_add(2).ok_or_else(bad)?).ok_or_else(bad)?);
    if at < HEADER_SIZE || length != PFS_RECORD || at + length > PAGE_SIZE - 2 {
        return Err(bad());
    }
    let offset = usize::try_from(page % PFS_INTERVAL).map_err(|_| bad())?;
    pfs.get(at + 4 + offset).copied().ok_or_else(bad)
}

impl<S: PageSource> PageSource for PageOverlay<S> {
    fn read_page(
        &mut self,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        match self.pages.get(&page) {
            Some(laid) => {
                *out = *laid.bytes;
                Ok(Some(laid.origin.unwrap_or(PageOrigin::Region1)))
            }
            None => self.source.read_page(page, out),
        }
    }

    fn is_allocated(&mut self, page: u32) -> Result<bool, bak_pagemap::Error> {
        if u64::from(page) >= self.file_pages() {
            return Ok(false);
        }
        let base = page / PFS_INTERVAL * PFS_INTERVAL;
        let pfs = if base == 0 { 1 } else { base };
        match self.pages.get(&pfs) {
            Some(laid) => Ok(pfs_byte(&laid.bytes, page)? & PFS_ALLOCATED != 0),
            None if u64::from(page) < self.source.file_pages() => self.source.is_allocated(page),
            None => {
                let mut bytes = Box::new([0_u8; PAGE_SIZE]);
                match self.source.read_page(pfs, &mut bytes)? {
                    Some(_) => Ok(pfs_byte(&bytes, page)? & PFS_ALLOCATED != 0),
                    None => Err(bak_pagemap::Error::Inconsistent(
                        "a page past the end of the file has no PFS page in the backup or the replay",
                    )),
                }
            }
        }
    }

    fn file_pages(&self) -> u64 {
        let laid_end = self.pages.keys().next_back().map_or(0, |page| {
            (u64::from(*page) + 1).next_multiple_of(PAGES_PER_EXTENT)
        });
        self.source.file_pages().max(laid_end).max(self.reached)
    }

    fn read_page_in(
        &mut self,
        file: u16,
        page: u32,
        out: &mut PageBytes,
    ) -> Result<Option<PageOrigin>, bak_pagemap::Error> {
        if file == FIRST_FILE {
            self.read_page(page, out)
        } else {
            self.source.read_page_in(file, page, out)
        }
    }

    fn is_allocated_in(&mut self, file: u16, page: u32) -> Result<bool, bak_pagemap::Error> {
        if file == FIRST_FILE {
            self.is_allocated(page)
        } else {
            self.source.is_allocated_in(file, page)
        }
    }

    fn file_pages_in(&self, file: u16) -> u64 {
        if file == FIRST_FILE {
            self.file_pages()
        } else {
            self.source.file_pages_in(file)
        }
    }
}
