use super::{Interrupt, Result};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const POLL: Duration = Duration::from_millis(25);
const REMOVALS: u32 = 20;

pub(super) fn publish_staged<T>(output: &Path, work: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    publish_staged_with(
        output,
        process_containment::interrupt::requested,
        |kind, left| {
            match left {
                None => eprintln!(
                    "yellowcode: interrupted ({}); the temporary files are removed, no result is written",
                    kind.name()
                ),
                Some(directory) => eprintln!(
                    "yellowcode: interrupted ({}); no result is written; the directory of the temporary files could not be removed, delete it: {}",
                    kind.name(),
                    directory.display()
                ),
            }
            process_containment::interrupt::end_process(kind)
        },
        work,
    )
}

fn publish_staged_with<T>(
    output: &Path,
    requested: impl Fn() -> Option<Interrupt> + Send + 'static,
    end: impl FnOnce(Interrupt, Option<&Path>) + Send + 'static,
    work: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    let Some((staging, staged)) = staging_for(output) else {
        return work(output);
    };
    let sweeper = Sweeper::start(staging.path().to_path_buf(), requested, end)?;
    let done = work(&staged);
    drop(sweeper);
    let done = done?;
    infobase::restore::publish(&staged, output).map_err(|error| -> crate::Error {
        if std::fs::symlink_metadata(output).is_ok() {
            mssql_backup::bak_direct::Error::OutputExists(output.to_path_buf()).into()
        } else {
            format!("cannot publish the result as {}: {error}", output.display()).into()
        }
    })?;
    Ok(done)
}

fn staging_for(output: &Path) -> Option<(tempfile::TempDir, PathBuf)> {
    let absent = std::fs::symlink_metadata(output)
        .is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    let text = output.as_os_str().to_string_lossy();
    let last = text.rsplit(std::path::is_separator).next()?;
    if !absent || matches!(last, "" | "." | "..") {
        return None;
    }
    let name = output.file_name()?;
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staging = tempfile::Builder::new()
        .prefix(".yellowcode-")
        .tempdir_in(parent)
        .ok()?;
    let staged = staging.path().join(name);
    Some((staging, staged))
}

struct Sweeper {
    done: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Sweeper {
    fn start(
        directory: PathBuf,
        requested: impl Fn() -> Option<Interrupt> + Send + 'static,
        end: impl FnOnce(Interrupt, Option<&Path>) + Send + 'static,
    ) -> io::Result<Self> {
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let thread = thread::Builder::new()
            .name("bak-staging".into())
            .stack_size(256 << 10)
            .spawn(move || {
                loop {
                    if let Some(kind) = requested() {
                        let gone = remove(&directory);
                        return end(kind, (!gone).then_some(directory.as_path()));
                    }
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    thread::park_timeout(POLL);
                }
            })?;
        Ok(Self {
            done,
            thread: Some(thread),
        })
    }
}

impl Drop for Sweeper {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _joined = thread.join();
        }
    }
}

fn remove(directory: &Path) -> bool {
    for _ in 0..REMOVALS {
        if std::fs::remove_dir_all(directory).is_err() {
            clear(directory);
        }
        if std::fs::symlink_metadata(directory)
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            return true;
        }
        thread::sleep(POLL);
    }
    false
}

fn clear(directory: &Path) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            clear(&path);
            let _ = std::fs::remove_dir(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}
