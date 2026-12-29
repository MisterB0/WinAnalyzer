//! The "cloud" view: a cluster for each file type, new files in front and old ones behind.

use std::cmp::Reverse;
use std::f64::consts::TAU;

use crate::batch::EntryKind;
use crate::detail::{Limits, choose, main_type, path_to, spread};
use crate::file_type::FileType;
use crate::scene::{
    LabelText, PointKey, Scene, SceneBox, SceneLabel, ScenePoint, View, ViewOptions,
};
use crate::tree::{NodeId, Tree};

/// Middle of the cluster of each file type.
const CENTERS: [[f64; 2]; FileType::COUNT] = [
    [-36.0, 15.0],  // Video
    [-11.0, 18.0],  // Image
    [14.0, 15.0],   // Game
    [37.0, 10.0],   // Code
    [-24.0, -13.0], // Document
    [0.0, -11.0],   // Audio
    [18.0, -17.0],  // Archive
    [38.0, -16.0],  // Other
];
/// Half of the space from the newest to the oldest files.
const DEPTH: f64 = 21.0;
const HALF: [f64; 3] = [52.0, 35.0, 24.0];
/// Files older than this all count as old.
const OLDEST_DAYS: f64 = 3650.0;
const MAX_SUBFOLDERS: usize = 400;
const MAX_FOLDERS: usize = 4_000;

/// Lays out `focus`, which must be a directory. Its surroundings are left out.
pub fn layout_cloud(tree: &Tree, focus: NodeId, options: &ViewOptions) -> Scene {
    let size = (HALF[0] * HALF[1]).sqrt() * 2.0;
    let limits = Limits {
        points: options.budget.max(1),
        folders: (options.budget / 20).clamp(1, MAX_FOLDERS),
    };
    let folders = choose(tree, focus, (), &limits, None, |dir, ()| largest(tree, dir));

    let total = tree.allocated(focus).max(1) as f64;
    let by_type = tree
        .totals(focus)
        .map_or([0; FileType::COUNT], |t| t.allocated_by_type);
    let radius_of = |t: FileType| {
        let share = by_type[t as usize] as f64 / total;
        (15.0 * share.cbrt()).max(1.5)
    };
    let point_radius = |bytes: u64| size * (0.0013 + 0.03 * (bytes as f64 / total).cbrt());

    let mut points = Vec::new();
    let mut boxes = Vec::new();
    for folder in &folders {
        // Files from the same subfolder stay together within their cluster.
        let angle = spread(top_folder(tree, folder.dir, focus))[0] * TAU;
        let place = |t: FileType, offset: [f64; 2], depth: f64| {
            let center = CENTERS[t as usize];
            let radius = radius_of(t);
            [
                center[0] + radius * (0.42 * angle.cos() + offset[0]),
                center[1] + radius * (0.42 * angle.sin() + offset[1]),
                depth * DEPTH,
            ]
        };
        for &file in folder.shown() {
            let file_type = tree.file_type(file);
            let bytes = tree.allocated(file);
            let [a, b, c] = spread(file);
            // Dense in the middle, thin at the edge.
            let distance = 0.55 * a.powf(0.7);
            let offset = [(b * TAU).cos() * distance, (b * TAU).sin() * distance];
            let age = age(tree.modified(file), options.now);
            points.push(ScenePoint {
                key: PointKey::File(file),
                dir: folder.dir,
                file_type,
                bytes,
                count: 1,
                pos: place(file_type, offset, 1.0 - 2.0 * age + 0.08 * (c - 0.5)),
                radius: point_radius(bytes),
                dimmed: false,
            });
        }
        let (bytes, count) = folder.rest(tree);
        if count > 0 {
            let file_type = main_type(tree, folder.dir);
            points.push(ScenePoint {
                key: PointKey::Rest(folder.dir),
                dir: folder.dir,
                file_type,
                bytes,
                count,
                pos: place(file_type, [0.0, 0.0], 0.0),
                radius: point_radius(bytes),
                dimmed: false,
            });
        }
        boxes.push(whole(tree, folder.dir, folder.level));
    }
    let path = path_to(tree, focus);
    for (i, &dir) in path.iter().rev().enumerate().skip(1) {
        boxes.push(whole(tree, dir, -(i as i32)));
    }

    let mut labels: Vec<SceneLabel> = FileType::ALL
        .into_iter()
        .filter(|&t| by_type[t as usize] > 0)
        .map(|t| {
            let [x, y] = CENTERS[t as usize];
            SceneLabel {
                text: LabelText::Type(t),
                bytes: by_type[t as usize],
                pos: [x, y + radius_of(t) + 1.0, 0.0],
            }
        })
        .collect();
    // Where names would overlap, the first one is shown.
    labels.sort_by_key(|l| Reverse(l.bytes));
    if !options.flat && !labels.is_empty() {
        for (text, z) in [(LabelText::New, DEPTH), (LabelText::Old, -DEPTH)] {
            labels.push(SceneLabel {
                text,
                bytes: 0,
                pos: [0.0, -HALF[1], z],
            });
        }
    }
    Scene {
        view: View::Cloud,
        flat: options.flat,
        focus,
        center: [0.0; 3],
        size,
        points,
        boxes,
        labels,
        unread: None,
    }
}

/// Clusters mix all folders, so each folder is given the whole space.
fn whole(tree: &Tree, dir: NodeId, level: i32) -> SceneBox {
    SceneBox {
        dir,
        parent: tree.parent(dir),
        level,
        center: [0.0; 3],
        half: HALF,
        bytes: tree.allocated(dir),
        label: None,
    }
}

fn largest(tree: &Tree, dir: NodeId) -> Vec<(NodeId, ())> {
    let mut dirs: Vec<NodeId> = tree
        .children(dir)
        .filter(|&c| tree.kind(c) == EntryKind::Dir && tree.allocated(c) > 0)
        .collect();
    if dirs.len() > MAX_SUBFOLDERS {
        dirs.select_nth_unstable_by_key(MAX_SUBFOLDERS, |&d| (Reverse(tree.allocated(d)), d));
        dirs.truncate(MAX_SUBFOLDERS);
    }
    dirs.into_iter().map(|d| (d, ())).collect()
}

/// The direct subfolder of `focus` that contains `dir`.
fn top_folder(tree: &Tree, dir: NodeId, focus: NodeId) -> NodeId {
    let mut top = dir;
    while let Some(parent) = tree.parent(top).filter(|_| top != focus) {
        if parent == focus {
            break;
        }
        top = parent;
    }
    top
}

/// 0 for new files, 1 for old ones and those without a date. The first days count most.
fn age(modified: u32, now: u32) -> f64 {
    if modified == 0 {
        return 1.0;
    }
    let days = f64::from(now.saturating_sub(modified)) / 86_400.0;
    (days.ln_1p() / OLDEST_DAYS.ln_1p()).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::{DirBatch, EntryKind};

    const NOW: u32 = 1_800_000_000;
    const DAY: u32 = 86_400;
    const OPTIONS: ViewOptions = ViewOptions {
        budget: 1000,
        unread: 0,
        finished: true,
        flat: false,
        now: NOW,
    };

    fn insert(tree: &mut Tree, dir: NodeId, entries: &[(&str, EntryKind, u64, u32)]) {
        let mut batch = DirBatch::new();
        for &(name, kind, bytes, modified) in entries {
            let name: Vec<u16> = name.encode_utf16().collect();
            batch.push(&name, kind, bytes, bytes, modified);
        }
        tree.insert(dir, &batch);
    }

    fn sample() -> Tree {
        use EntryKind::*;
        let mut t = Tree::new(std::path::Path::new("root"));
        insert(
            &mut t,
            Tree::ROOT,
            &[
                ("a", Dir, 0, 0),
                ("empty", Dir, 0, 0),
                ("new.mp4", File, 900, NOW - DAY),
                ("old.mp4", File, 700, NOW - 2000 * DAY),
                ("future.zip", File, 50, NOW + 500 * DAY),
                ("undated.zip", File, 60, 0),
            ],
        );
        let a = t.children(Tree::ROOT).next().unwrap();
        let names: Vec<String> = (0..80).map(|i| format!("{i}.rs")).collect();
        let files: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), File, i as u64, NOW - i as u32 * 40 * DAY))
            .collect();
        insert(&mut t, a, &files);
        t
    }

    fn point<'a>(tree: &Tree, scene: &'a Scene, name: &str) -> &'a ScenePoint {
        let is_it = |p: &&ScenePoint| matches!(p.key, PointKey::File(f) if tree.name(f) == name);
        scene.points.iter().find(is_it).unwrap()
    }

    #[test]
    fn newer_files_are_in_front() {
        let t = sample();
        let s = layout_cloud(&t, Tree::ROOT, &OPTIONS);
        let z = |name| point(&t, &s, name).pos[2];
        assert!(z("new.mp4") > z("old.mp4") + 15.0);
        assert!(z("future.zip") > z("undated.zip") + 30.0);
        assert!(s.points.iter().all(|p| p.pos[2].abs() < 30.0));
    }

    #[test]
    fn types_form_separate_clusters() {
        let t = sample();
        let s = layout_cloud(&t, Tree::ROOT, &OPTIONS);
        let label = |t| {
            let of_type = |l: &&SceneLabel| l.text == LabelText::Type(t);
            s.labels.iter().find(of_type).unwrap()
        };
        assert_eq!(s.labels[0].text, LabelText::Type(FileType::Code));
        assert_eq!(label(FileType::Video).bytes, 1600);
        assert!(
            !s.labels
                .iter()
                .any(|l| l.text == LabelText::Type(FileType::Audio))
        );
        for p in s.points.iter().filter(|p| p.file_type == FileType::Code) {
            let to = |c: [f64; 2]| (p.pos[0] - c[0]).hypot(p.pos[1] - c[1]);
            let own = to(CENTERS[FileType::Code as usize]);
            assert!(CENTERS.iter().all(|&c| own <= to(c)), "{p:?}");
        }
    }

    #[test]
    fn every_byte_is_represented_within_the_budget() {
        let t = sample();
        let a = t.children(Tree::ROOT).next().unwrap();
        for focus in [Tree::ROOT, a] {
            for budget in [1, 5, 30, 1000] {
                let s = layout_cloud(&t, focus, &ViewOptions { budget, ..OPTIONS });
                assert!(s.points.len() <= budget);
                assert_eq!(
                    s.points.iter().map(|p| p.bytes).sum::<u64>(),
                    t.allocated(focus)
                );
                let files = t.totals(focus).unwrap().files;
                assert_eq!(s.points.iter().map(|p| p.count).sum::<u64>(), files);
                assert!(
                    s.points
                        .iter()
                        .all(|p| s.boxes.iter().any(|b| b.dir == p.dir))
                );
            }
        }
    }

    #[test]
    fn empty_folder_has_only_finite_numbers() {
        let t = sample();
        let empty = t.children(Tree::ROOT).nth(1).unwrap();
        let unread = Tree::new(std::path::Path::new("root"));
        for (tree, focus) in [(&t, empty), (&unread, Tree::ROOT)] {
            let s = layout_cloud(tree, focus, &ViewOptions { now: 0, ..OPTIONS });
            assert!(s.points.is_empty());
            assert!(s.size > 0.0);
            assert!(s.boxes.iter().any(|b| b.dir == focus && b.level == 0));
        }
    }

    #[test]
    fn points_stay_when_other_files_are_found() {
        let t = sample();
        let during = ViewOptions {
            finished: false,
            ..OPTIONS
        };
        let place = |o| point(&t, &layout_cloud(&t, Tree::ROOT, o), "3.rs").pos;
        assert_eq!(place(&during), place(&OPTIONS));
    }
}
