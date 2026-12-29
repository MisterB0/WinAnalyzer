//! Scans Windows directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod batch;
mod boxes;
mod branches;
mod cloud;
mod detail;
mod file_type;
mod layout;
mod queue;
mod scan;
mod scene;
mod search;
mod tree;
#[allow(unsafe_code)]
mod win;

pub use batch::{DirBatch, EntryKind, EntryRef, ReadStatus};
pub use boxes::layout_boxes;
pub use branches::layout_tree;
pub use cloud::layout_cloud;
pub use file_type::FileType;
pub use scan::{ScanError, ScanOptions, ScanResult, ScanStats, normalize_root, scan};
pub use scene::{LabelText, PointKey, Scene, SceneBox, SceneLabel, ScenePoint, View, ViewOptions};
pub use search::{SearchResult, search};
pub use tree::{DirTotals, NodeId, Tree};
pub use win::{
    Drive, animations_enabled, drives, prefers_german, read_drive, show_error, volume_used,
};
