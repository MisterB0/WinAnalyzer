//! Reads directories on phones (and everything else that is not Windows).

use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use crate::batch::{DirBatch, EntryKind, ReadStatus};
use crate::path::{from_units, to_units};

pub(crate) struct DirReader;

impl DirReader {
    pub(crate) fn new() -> Self {
        DirReader
    }

    /// Appends the entries of `path` to `batch` and sets its status.
    pub(crate) fn read(&mut self, path: &[u16], batch: &mut DirBatch) {
        batch.status = match read_entries(&PathBuf::from(from_units(path)), batch) {
            Ok(()) => ReadStatus::Complete,
            Err(e) => match e.kind() {
                io::ErrorKind::PermissionDenied => ReadStatus::AccessDenied,
                io::ErrorKind::NotFound => ReadStatus::Vanished,
                _ => ReadStatus::Failed(e.raw_os_error().unwrap_or(0).unsigned_abs()),
            },
        };
    }
}

fn read_entries(path: &std::path::Path, batch: &mut DirBatch) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        // Does not follow links. Files that vanish in between are left out.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let kind = if meta.is_dir() {
            EntryKind::Dir
        } else if meta.is_file() {
            EntryKind::File
        } else {
            EntryKind::Link
        };
        batch.push(
            &to_units(&entry.file_name()),
            kind,
            meta.len(),
            meta.blocks() * 512,
            u32::try_from(meta.mtime().max(0)).unwrap_or(u32::MAX),
        );
    }
    Ok(())
}

/// Phones already give the threads of the visible app what they need.
pub(crate) fn lower_thread_priority() {}
