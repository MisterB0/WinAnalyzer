//! Scans Windows directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod batch;
mod file_type;
mod tree;

pub use batch::{DirBatch, EntryKind, EntryRef, ReadStatus};
pub use file_type::FileType;
pub use tree::{DirTotals, NodeId, Tree};
