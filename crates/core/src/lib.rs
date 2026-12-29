//! Scans Windows directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod batch;
mod boxes;
mod branches;
mod cloud;
mod detail;
mod file_type;
mod guard;
mod layout;
mod queue;
mod scan;
mod scene;
mod search;
mod survey;
mod tree;
#[allow(unsafe_code)]
mod win;

pub use batch::{DirBatch, EntryKind, EntryRef, ReadStatus};
pub use boxes::layout_boxes;
pub use branches::layout_tree;
pub use cloud::layout_cloud;
pub use file_type::FileType;
pub use guard::{Guard, Risk};
pub use scan::{ScanError, ScanOptions, ScanResult, ScanStats, normalize_root, scan};
pub use scene::{LabelText, PointKey, Scene, SceneBox, SceneLabel, ScenePoint, View, ViewOptions};
pub use search::{SearchResult, search};
pub use survey::{Survey, survey};
pub use tree::{DirTotals, NodeId, Tree};
pub use win::{
    Deletion, Drive, animations_enabled, delete, drives, is_dangerous, open_link, open_path,
    opens_links, prefers_german, read_drive, show_error, volume_used,
};

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
