//! Runs a scan: reader threads list directories, the calling thread builds the tree.

use std::fmt;
use std::io;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use crate::batch::{DirBatch, EntryKind, ReadStatus};
use crate::path::{SEPARATOR, to_units};
use crate::queue::{Job, JobQueue};
use crate::tree::{NodeId, Tree};
#[cfg(not(windows))]
use crate::unix::{DirReader, lower_thread_priority};
#[cfg(windows)]
use crate::win::{DirReader, lower_thread_priority};

const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const CANCEL_CHECK_INTERVAL: Duration = Duration::from_millis(50);

/// More threads than this only cost memory.
const MAX_THREADS: usize = 256;

#[derive(Clone, Debug)]
pub struct ScanOptions {
    /// Number of reader threads. Values above 256 are treated as 256.
    pub threads: NonZeroUsize,
    /// Leave computing time to other threads, such as a user interface.
    pub background: bool,
}

impl Default for ScanOptions {
    fn default() -> Self {
        const MAX: NonZeroUsize = NonZeroUsize::new(16).unwrap();
        ScanOptions {
            threads: thread::available_parallelism().map_or(NonZeroUsize::MIN, |n| n.min(MAX)),
            background: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ScanStats {
    /// Directories that could not be read for lack of rights.
    pub denied: u64,
    /// Directories deleted while the scan was running.
    pub vanished: u64,
    /// Directories that could not be read for any other reason.
    pub failed: u64,
    /// Symlinks, junctions and mount points, which are not followed.
    pub links: u64,
    /// `false` while running and after cancelling. Unreadable directories do not affect it.
    pub complete: bool,
    pub elapsed: Duration,
}

#[derive(Debug)]
pub struct ScanResult {
    pub tree: Tree,
    pub stats: ScanStats,
}

#[derive(Debug)]
pub enum ScanError {
    NotFound(PathBuf),
    NotADirectory(PathBuf),
    RootUnreadable(PathBuf, ReadStatus),
    InvalidPath(io::Error),
    /// Windows refused to start even one reader thread.
    NoThreads(io::Error),
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ScanError::NotFound(path) => write!(f, "{} does not exist", path.display()),
            ScanError::NotADirectory(path) => write!(f, "{} is not a folder", path.display()),
            ScanError::RootUnreadable(path, ReadStatus::AccessDenied) => {
                write!(f, "access to {} was denied", path.display())
            }
            ScanError::RootUnreadable(path, ReadStatus::Failed(code)) => {
                write!(f, "cannot read {} (error {code})", path.display())
            }
            ScanError::RootUnreadable(path, _) => write!(f, "cannot read {}", path.display()),
            ScanError::InvalidPath(error) => write!(f, "invalid path: {error}"),
            ScanError::NoThreads(error) => write!(f, "cannot start reader threads: {error}"),
        }
    }
}

impl std::error::Error for ScanError {}

/// Scans everything below `root` and blocks until done or `cancel` is set.
///
/// The calling thread owns the tree. `on_progress` runs on it after the first directory,
/// then at most every 100 ms, and once at the end. The folder it returns is read first,
/// together with everything below it.
pub fn scan(
    root: &Path,
    options: &ScanOptions,
    cancel: &AtomicBool,
    on_progress: &mut dyn FnMut(&Tree, &ScanStats) -> Option<NodeId>,
) -> Result<ScanResult, ScanError> {
    let started = Instant::now();
    let full = normalize_root(root).map_err(ScanError::InvalidPath)?;
    match std::fs::metadata(&full) {
        Ok(meta) if !meta.is_dir() => return Err(ScanError::NotADirectory(root.to_owned())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Err(ScanError::NotFound(root.to_owned()));
        }
        // Anything else is reported by reading the directory itself.
        _ => {}
    }

    let mut tree = Tree::new(&full);
    let mut stats = ScanStats::default();
    let queue = JobQueue::default();
    queue.push_all(vec![Job {
        dir: Tree::ROOT,
        path: to_units(full.as_os_str()),
    }]);

    thread::scope(|scope| {
        // Created before the first worker: on every way out of this closure the queue closes
        // and the receiver is dropped before the scope joins, so no worker can stay blocked.
        let _close = CloseOnDrop(&queue);
        let threads = options.threads.get().min(MAX_THREADS);
        let (sender, receiver) = mpsc::sync_channel(threads * 4);
        let mut workers = Vec::with_capacity(threads);
        for _ in 0..threads {
            let sender = sender.clone();
            let queue = &queue;
            let worker = thread::Builder::new().spawn_scoped(scope, move || {
                if options.background {
                    lower_thread_priority();
                }
                let mut reader = DirReader::new();
                while let Some(job) = queue.pop() {
                    let mut batch = DirBatch::new();
                    reader.read(&job.path, &mut batch);
                    if sender.send((job, batch)).is_err() {
                        break;
                    }
                }
            });
            match worker {
                Ok(worker) => workers.push(worker),
                Err(error) if workers.is_empty() => return Err(ScanError::NoThreads(error)),
                // Fewer threads are slower, but the result is the same.
                Err(_) => break,
            }
        }

        let mut outstanding = 1usize;
        let mut last_progress: Option<Instant> = None;
        while outstanding > 0 && !cancel.load(Ordering::Relaxed) {
            let message = match receiver.recv_timeout(CANCEL_CHECK_INTERVAL) {
                Ok(message) => Some(message),
                // Workers only finish early by panicking. Leave, and the scope passes it on.
                Err(RecvTimeoutError::Timeout) if workers.iter().any(|w| w.is_finished()) => break,
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            if let Some((job, batch)) = message {
                outstanding -= 1;
                if job.dir == Tree::ROOT && batch.is_empty() && batch.status != ReadStatus::Complete
                {
                    return Err(ScanError::RootUnreadable(root.to_owned(), batch.status));
                }
                stats.count(&batch);
                tree.insert(job.dir, &batch);

                let jobs: Vec<Job> = tree
                    .children(job.dir)
                    .filter(|&child| tree.kind(child) == EntryKind::Dir)
                    .map(|child| Job {
                        dir: child,
                        path: join(&job.path, tree.name_units(child)),
                    })
                    .collect();
                outstanding += jobs.len();
                queue.push_all(jobs);
            }

            // Also ask while a slow folder holds everything up: the answer may have changed.
            let root_read = tree.status(Tree::ROOT) != Some(ReadStatus::Pending);
            if root_read && last_progress.is_none_or(|t| t.elapsed() >= PROGRESS_INTERVAL) {
                stats.elapsed = started.elapsed();
                let first = on_progress(&tree, &stats).filter(|&dir| dir != Tree::ROOT);
                queue.prioritize(first.map(|dir| tree.path_units(dir)));
                last_progress = Some(Instant::now());
            }
        }
        stats.complete = outstanding == 0;
        Ok(())
    })?;

    stats.elapsed = started.elapsed();
    on_progress(&tree, &stats);
    Ok(ScanResult { tree, stats })
}

impl ScanStats {
    fn count(&mut self, batch: &DirBatch) {
        match batch.status {
            ReadStatus::AccessDenied => self.denied += 1,
            ReadStatus::Vanished => self.vanished += 1,
            ReadStatus::Failed(_) => self.failed += 1,
            ReadStatus::Pending | ReadStatus::Complete => {}
        }
        self.links += batch.iter().filter(|e| e.kind == EntryKind::Link).count() as u64;
    }
}

struct CloseOnDrop<'a>(&'a JobQueue);

impl Drop for CloseOnDrop<'_> {
    fn drop(&mut self) {
        self.0.close();
    }
}

fn join(dir: &[u16], name: &[u16]) -> Vec<u16> {
    let mut path = Vec::with_capacity(dir.len() + 1 + name.len());
    path.extend_from_slice(dir);
    if path.last() != Some(&SEPARATOR) {
        path.push(SEPARATOR);
    }
    path.extend_from_slice(name);
    path
}

#[cfg(not(windows))]
pub fn normalize_root(root: &Path) -> io::Result<PathBuf> {
    std::path::absolute(root)
}

/// Makes a path absolute and gives it the `\\?\` prefix, which lifts the 260 character limit.
#[cfg(windows)]
pub fn normalize_root(root: &Path) -> io::Result<PathBuf> {
    let units = to_units(root.as_os_str());
    // Windows reads a bare "C:" as the current folder on that drive. People mean the drive.
    let absolute = if units.len() == 2 && units[1] == u16::from(b':') {
        let mut drive = root.as_os_str().to_owned();
        drive.push(r"\");
        PathBuf::from(drive)
    } else {
        std::path::absolute(root)?
    };

    let units = to_units(absolute.as_os_str());
    let starts_with = |prefix: &str| {
        units.len() >= prefix.len()
            && prefix
                .encode_utf16()
                .eq(units[..prefix.len()].iter().copied())
    };
    let (prefix, rest) = if starts_with(r"\\?\") || starts_with(r"\\.\") {
        ("", &units[..])
    } else if starts_with(r"\\") {
        (r"\\?\UNC\", &units[2..])
    } else {
        (r"\\?\", &units[..])
    };
    let mut full = std::ffi::OsString::from(prefix);
    full.push(crate::path::from_units(rest));
    Ok(PathBuf::from(full))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_roots() {
        for (input, want) in [
            ("C:", r"\\?\C:\"),
            (r"C:\", r"\\?\C:\"),
            (r"C:\a\..\b", r"\\?\C:\b"),
            (r"\\srv\share\x", r"\\?\UNC\srv\share\x"),
            (r"\\?\C:\x", r"\\?\C:\x"),
        ] {
            let got = normalize_root(Path::new(input)).unwrap();
            assert_eq!(got.as_os_str(), want, "{input}");
        }
        let relative = normalize_root(Path::new("some_dir")).unwrap();
        assert!(relative.is_absolute() && relative.ends_with("some_dir"));
        assert!(relative.as_os_str().to_str().unwrap().starts_with(r"\\?\"));
    }
}
