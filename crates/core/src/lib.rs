//! Scans Windows directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod batch;
mod file_type;
mod tree;
#[allow(unsafe_code)]
mod win;

pub use batch::{DirBatch, EntryKind, EntryRef, ReadStatus};
pub use file_type::FileType;
pub use tree::{DirTotals, NodeId, Tree};
pub use win::volume_used;
