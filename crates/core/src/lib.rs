//! Scans Windows directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod batch;
mod boxes;
mod file_type;
mod layout;
mod queue;
mod scan;
mod tree;
#[allow(unsafe_code)]
mod win;

pub use batch::{DirBatch, EntryKind, EntryRef, ReadStatus};
pub use boxes::{BoxOptions, BoxScene, PointKey, SceneBox, ScenePoint, layout_boxes};
pub use file_type::FileType;
pub use scan::{ScanError, ScanOptions, ScanResult, ScanStats, normalize_root, scan};
pub use tree::{DirTotals, NodeId, Tree};
pub use win::{animations_enabled, show_error, volume_used};
