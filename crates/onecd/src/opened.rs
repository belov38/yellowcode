use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::ifile::IFile;
use crate::index::read::BranchCache;
use crate::table::Stored;

const KEPT_BYTES: usize = 64 << 20;
const ENTRY_OVERHEAD: usize = 512;

#[derive(Debug, Clone, Default)]
pub(crate) struct KeptBytes(Arc<AtomicUsize>);

impl KeptBytes {
    pub fn add(&self, n: usize) {
        self.0.fetch_add(n, Ordering::Relaxed);
    }
    fn get(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Debug, Clone)]
pub(crate) struct OpenIndex {
    pub file: Arc<IFile>,
    pub root: u32,
    pub branches: Arc<Mutex<BranchCache>>,
}

#[derive(Debug)]
pub(crate) struct OpenTable {
    pub files: Stored,
    indexes: Mutex<Vec<(usize, OpenIndex)>>,
    kept: KeptBytes,
}

fn map_bytes(f: &IFile) -> usize {
    (f.data_pages.len())
        .saturating_add(f.alloc_pages.len())
        .saturating_mul(size_of::<u32>())
}

impl OpenTable {
    pub fn index(&self, pos: usize) -> Option<OpenIndex> {
        let list = self.indexes.lock().unwrap_or_else(PoisonError::into_inner);
        list.iter()
            .find(|(p, _)| *p == pos)
            .map(|(_, ix)| ix.clone())
    }

    pub fn keep_index(&self, pos: usize, ix: OpenIndex) {
        let mut list = self.indexes.lock().unwrap_or_else(PoisonError::into_inner);
        if list.iter().any(|(p, _)| *p == pos) {
            return;
        }
        self.kept
            .add(map_bytes(&ix.file).saturating_add(ENTRY_OVERHEAD));
        (ix.branches.lock().unwrap_or_else(PoisonError::into_inner)).count_in(self.kept.clone());
        list.push((pos, ix));
    }
}

#[derive(Default)]
struct State {
    tables: HashMap<String, (usize, Arc<OpenTable>)>,
    kept: KeptBytes,
}

#[derive(Default)]
pub(crate) struct OpenedTables(Mutex<State>);

impl OpenedTables {
    pub fn get(&self, name: &str) -> Option<(usize, Arc<OpenTable>)> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if state.kept.get() > KEPT_BYTES {
            *state = State::default();
        }
        state.tables.get(name).cloned()
    }

    pub fn keep(&self, name: &str, position: usize, files: Stored) -> Arc<OpenTable> {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = files.files().map(map_bytes).sum::<usize>();
        let table = Arc::new(OpenTable {
            files,
            indexes: Mutex::default(),
            kept: state.kept.clone(),
        });
        state.kept.add(bytes.saturating_add(ENTRY_OVERHEAD));
        (state.tables).insert(name.to_owned(), (position, Arc::clone(&table)));
        table
    }
}
