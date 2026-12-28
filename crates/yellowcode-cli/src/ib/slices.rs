use appobj::totals::{repair_slices, slice_differences};
use appobj::{AppOpen, AppOptions, Application, DataArea};
use infobase::{Infobase, OpenMode, OpenOptions};
use std::path::Path;
use std::sync::Arc;
use yellowcode_core::plain::ib_check::{Counted, SliceSource, Slices, StaleSlice};

pub(super) struct Registers;

fn application(
    database: &Path,
    mode: OpenMode,
) -> Result<Option<(Infobase, Arc<Application>)>, String> {
    let options = OpenOptions {
        load_profile: mdconf::LoadProfile::Query,
        locking: onecd::Locking::None,
        ..OpenOptions::mode(mode)
    };
    let base = Infobase::open(database, options).map_err(|e| e.to_string())?;
    let Some(config) = base.configuration() else {
        return Ok(None);
    };
    let app = Application::open(AppOpen {
        store: base.store(),
        config,
        catalog: platform_catalog::catalog(),
        event_sink: Arc::new(evlog::NullSink),
        options: AppOptions {
            data_area: DataArea::zero_from_schema(base.storage()).ok(),
            ..AppOptions::default()
        },
    })
    .map_err(|e| e.to_string())?;
    Ok(Some((base, app)))
}

impl SliceSource for Registers {
    fn find(&mut self, database: &Path) -> Result<Slices, String> {
        let Some((_, app)) = application(database, OpenMode::ReadOnly)? else {
            return Ok(Slices::default());
        };
        let report = slice_differences(&app);
        Ok(Slices {
            found: (report.found.into_iter())
                .map(|f| StaleSlice {
                    register: f.register,
                    first: f.first,
                    keys: f.keys,
                })
                .collect(),
            refused: report.refused,
        })
    }

    fn repair(&mut self, copy: &Path) -> Result<Counted, String> {
        let Some((_, app)) = application(copy, OpenMode::ReadWrite)? else {
            return Err("в копии нет конфигурации".into());
        };
        let report = repair_slices(&app);
        Ok(Counted {
            tables: report.written,
            refused: report.refused,
        })
    }
}
