//! Scans directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod batch;
mod boxes;
mod branches;
mod cloud;
mod detail;
mod file_type;
#[cfg(windows)]
mod guard;
mod layout;
mod path;
mod queue;
mod scan;
mod scene;
mod search;
#[cfg(windows)]
mod survey;
mod tree;
#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
#[allow(unsafe_code)]
mod win;

pub use batch::{DirBatch, EntryKind, EntryRef, ReadStatus};
pub use boxes::layout_boxes;
pub use branches::layout_tree;
pub use cloud::layout_cloud;
pub use file_type::FileType;
#[cfg(windows)]
pub use guard::{Guard, Risk};
pub use scan::{ScanError, ScanOptions, ScanResult, ScanStats, normalize_root, scan};
pub use scene::{LabelText, PointKey, Scene, SceneBox, SceneLabel, ScenePoint, View, ViewOptions};
pub use search::{SearchResult, search};
#[cfg(windows)]
pub use survey::{Survey, survey};
pub use tree::{DirTotals, NodeId, Tree};
#[cfg(windows)]
pub use win::{
    Deletion, Drive, animations_enabled, delete, drives, is_dangerous, open_link, open_path,
    opens_links, prefers_german, read_drive, show_error, volume_used,
};

#[cfg(all(test, windows))]
#[path = "../tests/common/mod.rs"]
mod common;
