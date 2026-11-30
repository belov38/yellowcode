use bsl_syntax::ExecContext;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueryHit {
    pub text: String,
    pub module: String,
    pub line: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnitCoverage {
    pub lines: HashMap<(String, ExecContext), BTreeSet<u32>>,
    pub queries: Vec<QueryHit>,
}

#[derive(Debug, Default)]
struct Current {
    lines: HashMap<String, HashMap<ExecContext, BTreeSet<u32>>>,
    queries: Vec<QueryHit>,
}

#[derive(Debug, Default)]
pub struct CoverageSink {
    unit: Mutex<Current>,
}

impl CoverageSink {
    pub fn new() -> Arc<CoverageSink> {
        Arc::new(CoverageSink::default())
    }

    fn lock(&self) -> MutexGuard<'_, Current> {
        self.unit.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin_unit(&self) {
        *self.lock() = Current::default();
    }

    pub fn take_unit(&self) -> UnitCoverage {
        let cur = std::mem::take(&mut *self.lock());
        let mut out = UnitCoverage {
            queries: cur.queries,
            ..UnitCoverage::default()
        };
        for (module, by_context) in cur.lines {
            for (context, lines) in by_context {
                out.lines.insert((module.clone(), context), lines);
            }
        }
        out
    }

    pub(crate) fn hit(&self, module: &str, context: ExecContext, line: u32) {
        let mut u = self.lock();
        if let Some(by_context) = u.lines.get_mut(module) {
            by_context.entry(context).or_default().insert(line);
        } else {
            u.lines.insert(
                module.to_string(),
                HashMap::from([(context, BTreeSet::from([line]))]),
            );
        }
    }

    pub(crate) fn query(&self, hit: QueryHit) {
        self.lock().queries.push(hit);
    }
}
