mod common;

use std::fs;
use std::num::NonZeroUsize;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use common::{Locked, junction, verbatim};
use tempfile::tempdir;
use winanalyzer_core::{
    EntryKind, NodeId, ReadStatus, ScanError, ScanOptions, ScanResult, Tree, scan,
};

fn scan_with(root: &Path, threads: usize) -> Result<ScanResult, ScanError> {
    let options = ScanOptions {
        threads: NonZeroUsize::new(threads).unwrap(),
        background: true,
    };
    scan(root, &options, &AtomicBool::new(false), &mut |_, _| None)
}

fn find(tree: &Tree, dir: NodeId, name: &str) -> NodeId {
    tree.children(dir).find(|&c| tree.name(c) == name).unwrap()
}

fn fill(dir: &Path, depth: usize) {
    for i in 0..5 {
        fs::write(dir.join(format!("f{i}")), [0; 100]).unwrap();
    }
    if depth > 0 {
        for i in 0..3 {
            let sub = dir.join(format!("d{i}"));
            fs::create_dir(&sub).unwrap();
            fill(&sub, depth - 1);
        }
    }
}

#[test]
fn finds_everything() {
    let tmp = tempdir().unwrap();
    fill(tmp.path(), 4);
    let dirs = 3 + 9 + 27 + 81;
    let files = (1 + dirs) * 5;
    let mut allocated = Vec::new();
    for threads in [1, 8] {
        let result = scan_with(tmp.path(), threads).unwrap();
        let totals = result.tree.totals(Tree::ROOT).unwrap();
        assert_eq!(
            (totals.files, totals.dirs, totals.logical),
            (files, dirs, files * 100)
        );
        assert!(result.stats.complete);
        allocated.push(totals.allocated);
    }
    assert_eq!(allocated[0], allocated[1]);
}

#[test]
fn junction_loop_terminates() {
    let tmp = tempdir().unwrap();
    fs::write(tmp.path().join("f"), "x").unwrap();
    fs::create_dir(tmp.path().join("sub")).unwrap();
    junction(&tmp.path().join("sub").join("up"), tmp.path());
    let result = scan_with(tmp.path(), 4).unwrap();
    assert_eq!(result.stats.links, 1);
    assert_eq!(result.tree.totals(Tree::ROOT).unwrap().files, 1);
}

#[test]
fn junction_as_root_is_scanned() {
    let tmp = tempdir().unwrap();
    let target = tmp.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("f"), "x").unwrap();
    let link = tmp.path().join("link");
    junction(&link, &target);
    let result = scan_with(&link, 2).unwrap();
    assert_eq!(result.tree.totals(Tree::ROOT).unwrap().files, 1);
}

#[test]
fn denied_folder_does_not_stop_scan() {
    let tmp = tempdir().unwrap();
    for name in ["locked", "open"] {
        fs::create_dir(tmp.path().join(name)).unwrap();
        fs::write(tmp.path().join(name).join("f"), "x").unwrap();
    }
    let _locked = Locked::new(&tmp.path().join("locked"));
    let result = scan_with(tmp.path(), 2).unwrap();
    let locked = find(&result.tree, Tree::ROOT, "locked");
    assert_eq!(result.tree.status(locked), Some(ReadStatus::AccessDenied));
    assert_eq!(result.tree.totals(Tree::ROOT).unwrap().files, 1);
    assert_eq!(result.stats.denied, 1);
    assert!(result.stats.complete);
}

#[test]
fn long_paths() {
    let tmp = tempdir().unwrap();
    let mut dir = verbatim(tmp.path());
    for _ in 0..12 {
        dir.push("a".repeat(40));
    }
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("deep.txt"), "x").unwrap();

    let tree = scan_with(tmp.path(), 2).unwrap().tree;
    let mut node = Tree::ROOT;
    while let Some(child) = tree.children(node).next() {
        node = child;
    }
    assert_eq!(tree.kind(node), EntryKind::File);
    assert_eq!(tree.path(node), dir.join("deep.txt"));
    assert!(tree.path(node).as_os_str().len() > 260);
}

#[test]
fn cancel_returns_partial_result() {
    let tmp = tempdir().unwrap();
    fill(tmp.path(), 4);
    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let options = ScanOptions {
        threads: NonZeroUsize::new(4).unwrap(),
        background: true,
    };
    let result = scan(tmp.path(), &options, &cancel, &mut |_, _| {
        cancel.store(true, Ordering::Relaxed);
        None
    })
    .unwrap();
    assert!(!result.stats.complete);
    assert_eq!(result.tree.children(Tree::ROOT).count(), 8);
    assert!(result.tree.totals(Tree::ROOT).unwrap().files < 605);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn requested_folder_is_read_first() {
    let tmp = tempdir().unwrap();
    for i in 0..60 {
        let dir = tmp.path().join(format!("d{i:02}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("f"), "x").unwrap();
    }
    // Whichever end of the list is read first, one of these two is far from it.
    for wanted in ["d00", "d59"] {
        let options = ScanOptions {
            threads: NonZeroUsize::MIN,
            background: true,
        };
        let never = AtomicBool::new(false);
        let tree = scan(tmp.path(), &options, &never, &mut |tree, _| {
            Some(find(tree, Tree::ROOT, wanted))
        })
        .unwrap()
        .tree;
        // Entries are numbered in the order they are read.
        let file_in = |dir| tree.children(dir).next().unwrap();
        let file = file_in(find(&tree, Tree::ROOT, wanted));
        let earlier = tree.children(Tree::ROOT).filter(|&d| file_in(d) < file);
        let earlier = earlier.count();
        // The reader may already be a few folders ahead when the request arrives.
        assert!(earlier < 15, "{wanted} came after {earlier} others");
    }
}

#[test]
fn cancelled_before_start() {
    let tmp = tempdir().unwrap();
    let result = scan(
        tmp.path(),
        &ScanOptions::default(),
        &AtomicBool::new(true),
        &mut |_, _| None,
    )
    .unwrap();
    assert!(!result.stats.complete);
}

#[test]
fn bad_roots() {
    let tmp = tempdir().unwrap();
    let file = tmp.path().join("file");
    fs::write(&file, "x").unwrap();
    let locked = tmp.path().join("locked");
    fs::create_dir(&locked).unwrap();
    let _locked = Locked::new(&locked);

    assert!(matches!(
        scan_with(&tmp.path().join("missing"), 1),
        Err(ScanError::NotFound(_))
    ));
    assert!(matches!(
        scan_with(&file, 1),
        Err(ScanError::NotADirectory(_))
    ));
    assert!(matches!(
        scan_with(&locked, 1),
        Err(ScanError::RootUnreadable(_, ReadStatus::AccessDenied))
    ));
    assert!(matches!(
        scan_with(Path::new(""), 1),
        Err(ScanError::InvalidPath(_))
    ));
}
