//! Helpers for tests on real temporary directories.
#![allow(dead_code)] // not every test binary uses every helper

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Creates a junction, which unlike a symlink needs no special rights.
pub fn junction(link: &Path, target: &Path) {
    let output = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([link, target])
        .output()
        .unwrap();
    assert!(output.status.success(), "mklink failed: {output:?}");
}

/// A directory nobody may list until this value is dropped.
pub struct Locked(PathBuf);

impl Locked {
    pub fn new(dir: &Path) -> Self {
        let locked = Locked(dir.to_owned());
        // An explicit ban, for everyone (S-1-1-0), also holds for administrators.
        icacls(dir, &["/deny", "*S-1-1-0:(RD)"]);
        assert!(std::fs::read_dir(dir).is_err(), "directory still readable");
        locked
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        icacls(&self.0, &["/reset"]);
    }
}

fn icacls(dir: &Path, action: &[&str]) {
    let output = Command::new("icacls")
        .arg(dir)
        .args(action)
        .output()
        .unwrap();
    assert!(output.status.success(), "icacls failed: {output:?}");
}

/// Turns an absolute path into its `\\?\` form.
pub fn verbatim(path: &Path) -> PathBuf {
    let mut s = OsString::from(r"\\?\");
    s.push(path);
    PathBuf::from(s)
}
