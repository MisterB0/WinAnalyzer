//! Scans Windows directory trees in parallel and aggregates their sizes.
#![deny(unsafe_code)]

mod file_type;

pub use file_type::FileType;
