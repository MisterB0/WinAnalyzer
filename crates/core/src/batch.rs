//! What a directory reader hands to the tree: one directory's worth of entries.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryKind {
    File,
    Dir,
    /// Symlink, junction or mount point. Shown, but never followed.
    Link,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadStatus {
    /// Not read yet.
    Pending,
    Complete,
    AccessDenied,
    /// Deleted between being listed and being read.
    Vanished,
    /// Any other failure, with the error code of the system.
    Failed(u32),
}

/// The entries of one directory. Names share one buffer to avoid an allocation per file.
#[derive(Debug)]
pub struct DirBatch {
    names: Vec<u16>,
    entries: Vec<Entry>,
    pub status: ReadStatus,
}

#[derive(Debug)]
struct Entry {
    name_start: usize,
    name_len: u16,
    kind: EntryKind,
    logical: u64,
    allocated: u64,
    modified: u32,
}

/// A borrowed view of one entry.
#[derive(Clone, Copy, Debug)]
pub struct EntryRef<'a> {
    pub name: &'a [u16],
    pub kind: EntryKind,
    pub logical: u64,
    pub allocated: u64,
    /// Seconds since 1970, UTC.
    pub modified: u32,
}

impl DirBatch {
    pub fn new() -> Self {
        DirBatch {
            names: Vec::new(),
            entries: Vec::new(),
            status: ReadStatus::Pending,
        }
    }

    /// Adds an entry. NTFS limits names to 255 UTF-16 units, so the length always fits.
    pub fn push(
        &mut self,
        name: &[u16],
        kind: EntryKind,
        logical: u64,
        allocated: u64,
        modified: u32,
    ) {
        let name_len = u16::try_from(name.len()).expect("file name longer than 65535 units");
        self.entries.push(Entry {
            name_start: self.names.len(),
            name_len,
            kind,
            logical,
            allocated,
            modified,
        });
        self.names.extend_from_slice(name);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = EntryRef<'_>> {
        self.entries.iter().map(|e| EntryRef {
            name: &self.names[e.name_start..e.name_start + usize::from(e.name_len)],
            kind: e.kind,
            logical: e.logical,
            allocated: e.allocated,
            modified: e.modified,
        })
    }
}

impl Default for DirBatch {
    fn default() -> Self {
        Self::new()
    }
}
