//! The "boxes" view: folders as nested boxes, files as points inside them.

use std::cmp::Reverse;

use crate::batch::EntryKind;
use crate::detail::{Folder, Limits, choose, files_below, main_type, path_to, spread};
use crate::layout::{Rect, split_ordered, squarify};
use crate::scene::{PointKey, Scene, SceneBox, ScenePoint, View, ViewOptions};
use crate::tree::{NodeId, Tree};

/// Size of the root box in world units.
const WORLD: Rect = Rect {
    x: -50.0,
    z: -34.0,
    w: 100.0,
    d: 68.0,
};
/// Height of the opened folder's box, relative to the square root of its area.
const HEIGHT: f64 = 0.2;
/// Height of a box relative to the one around it.
const LEVEL_HEIGHT: f64 = 0.86;
/// Gap between neighbouring boxes and between a box and its contents.
const GAP: f64 = 0.015;
/// Folders narrower than this share of the opened folder are not drawn on their own.
const MIN_VISIBLE: f64 = 0.004;
/// In a finished tree, only this many subfolders per folder get an area of their own.
const MAX_SUBFOLDERS: usize = 400;
const MAX_FOLDERS: usize = 4_000;
const MAX_SURROUNDING: usize = 200;
const MAX_LABELS: usize = 40;

/// Lays out `focus`, which must be a directory, and hints at its surroundings.
///
/// The floor plan depends only on the tree and `options`, not on `focus`.
pub fn layout_boxes(tree: &Tree, focus: NodeId, options: &ViewOptions) -> Scene {
    let budget = options.budget.max(1);
    let mut boxes = Vec::new();
    let mut points = Vec::new();

    let path = path_to(tree, focus);

    // Walk down to the opened folder first: heights depend on its size.
    let mut area = WORLD;
    let mut unread = None;
    let mut surroundings = Vec::new();
    for (i, &dir) in path.iter().enumerate() {
        let level = i as i32 - (path.len() - 1) as i32;
        if dir == focus {
            break;
        }
        let plan = FloorPlan::new(tree, dir, area, options);
        unread = unread.or(plan.unread);
        surroundings.push((dir, area, level));
        let next = path[i + 1];
        let mut siblings: Vec<_> = plan.dirs.iter().filter(|(d, _)| *d != next).collect();
        siblings.sort_by_key(|(d, _)| Reverse((tree.allocated(*d), *d)));
        for &&(sibling, rect) in siblings.iter().take(MAX_SURROUNDING) {
            surroundings.push((sibling, rect, level + 1));
        }
        area = plan
            .dirs
            .iter()
            .find(|(d, _)| *d == next)
            .map(|(_, rect)| *rect)
            .filter(|r| r.min_side() > 0.0)
            // Folders too small for the plan belong to the area of the files. Empty ones get a
            // little space there too, so that they can be opened.
            .unwrap_or_else(|| {
                let share = tree.allocated(next) as f64 / plan.file_bytes.max(1) as f64;
                let side = share.sqrt().clamp(0.01, 0.9);
                let (w, d) = (plan.files.w * side, plan.files.d * side);
                Rect {
                    x: plan.files.x + (plan.files.w - w) / 2.0,
                    z: plan.files.z + (plan.files.d - d) / 2.0,
                    w,
                    d,
                }
            });
    }

    let space = Space::new(area, tree.allocated(focus));
    let mut surrounding_points = budget / 10;
    for (dir, rect, level) in surroundings {
        boxes.push(space.folder(tree, dir, rect, level));
        let bytes = tree.allocated(dir);
        if !path.contains(&dir) && surrounding_points > 0 && bytes > 0 {
            surrounding_points -= 1;
            let mut point = space.rest(tree, dir, rect, level, bytes, files_below(tree, dir));
            point.dimmed = true;
            points.push(point);
        }
    }

    let min_side = area.min_side() * MIN_VISIBLE;
    let limits = Limits {
        points: budget.saturating_sub(points.len()).max(1),
        folders: (budget / 20).clamp(1, MAX_FOLDERS),
    };
    let start = Place { area, files: area };
    let folders = choose(
        tree,
        focus,
        start,
        &limits,
        None,
        |dir, place: &mut Place| {
            let plan = FloorPlan::new(tree, dir, place.area, options);
            unread = unread.or(plan.unread);
            place.files = plan.files;
            plan.dirs
                .into_iter()
                .filter(|(_, area)| area.min_side() >= min_side)
                .map(|(dir, area)| (dir, Place { area, files: area }))
                .collect()
        },
    );
    for folder in &folders {
        boxes.push(space.folder(tree, folder.dir, folder.place.area, folder.level));
        space.points(tree, folder, &mut points);
    }

    let mut labels: Vec<&mut SceneBox> = boxes.iter_mut().filter(|b| b.level == 1).collect();
    labels.sort_by_key(|b| Reverse((b.bytes, b.dir)));
    for b in labels.into_iter().take(MAX_LABELS) {
        b.label = Some(tree.name(b.dir).to_string_lossy().into_owned());
    }

    Scene {
        view: View::Boxes,
        flat: options.flat,
        focus,
        center: space.block(area, 0).0,
        size: space.size,
        labels: Vec::new(),
        points,
        boxes,
        unread: unread.map(|rect| space.block(rect, 1 - (path.len() - 1) as i32)),
    }
}

struct Place {
    area: Rect,
    /// Part of the area that the folder's own files share.
    files: Rect,
}

/// Areas for the contents of one folder.
struct FloorPlan {
    dirs: Vec<(NodeId, Rect)>,
    /// Shared by the folder's own files and everything without an area.
    files: Rect,
    /// Bytes represented by `files`.
    file_bytes: u64,
    unread: Option<Rect>,
}

impl FloorPlan {
    fn new(tree: &Tree, dir: NodeId, area: Rect, options: &ViewOptions) -> FloorPlan {
        let inside = area.inset(GAP);
        let total = tree.allocated(dir);
        let mut known = inside;
        let mut unread = None;
        if dir == Tree::ROOT && !options.finished && options.unread > 0 {
            let parts = split_ordered(&[total as f64, options.unread as f64], inside);
            known = parts[0];
            unread = Some(parts[1].inset(GAP));
        }

        let mut dirs: Vec<NodeId> = tree
            .children(dir)
            .filter(|&c| tree.kind(c) == EntryKind::Dir)
            .collect();
        if options.finished {
            dirs.retain(|&d| tree.allocated(d) > 0);
            dirs.sort_by_key(|&d| (Reverse(tree.allocated(d)), d));
            dirs.truncate(MAX_SUBFOLDERS);
        }
        let mut weights: Vec<f64> = dirs.iter().map(|&d| tree.allocated(d) as f64).collect();
        let in_dirs: u64 = dirs.iter().map(|&d| tree.allocated(d)).sum();
        let own = (total - in_dirs) as f64;
        let own_index = if options.finished {
            weights.partition_point(|&w| w >= own)
        } else {
            weights.len()
        };
        weights.insert(own_index, own);

        let mut rects = if options.finished {
            squarify(&weights, known)
        } else {
            split_ordered(&weights, known)
        };
        let own_rect = rects.remove(own_index);
        FloorPlan {
            dirs: dirs
                .into_iter()
                .zip(rects.into_iter().map(|r| r.inset(GAP)))
                .collect(),
            file_bytes: total - in_dirs,
            files: if own_rect.min_side() > 0.0 {
                own_rect.inset(GAP)
            } else {
                known
            },
            unread,
        }
    }
}

/// Places things in three dimensions, relative to the size of the opened folder.
struct Space {
    size: f64,
    bytes: f64,
}

impl Space {
    fn new(focus: Rect, bytes: u64) -> Space {
        Space {
            size: (focus.w * focus.d).sqrt(),
            bytes: bytes.max(1) as f64,
        }
    }

    /// All levels share the same middle, so nothing moves up or down when a folder opens.
    fn block(&self, rect: Rect, level: i32) -> ([f64; 3], [f64; 3]) {
        let height = HEIGHT * LEVEL_HEIGHT.powi(level) * self.size;
        (
            [rect.x + rect.w / 2.0, 0.0, rect.z + rect.d / 2.0],
            [rect.w / 2.0, height / 2.0, rect.d / 2.0],
        )
    }

    fn folder(&self, tree: &Tree, dir: NodeId, rect: Rect, level: i32) -> SceneBox {
        let (center, half) = self.block(rect, level);
        SceneBox {
            dir,
            parent: tree.parent(dir),
            level,
            center,
            half,
            bytes: tree.allocated(dir),
            label: None,
        }
    }

    fn points(&self, tree: &Tree, folder: &Folder<Place>, points: &mut Vec<ScenePoint>) {
        let area = folder.place.files;
        let (center, half) = self.block(area, folder.level);
        for &file in folder.shown() {
            let bytes = tree.allocated(file);
            // A file keeps its place while its folder grows.
            let share = spread(file);
            points.push(ScenePoint {
                key: PointKey::File(file),
                dir: folder.dir,
                file_type: tree.file_type(file),
                bytes,
                count: 1,
                pos: std::array::from_fn(|i| center[i] + half[i] * 0.88 * (2.0 * share[i] - 1.0)),
                radius: self.radius(bytes, area),
                dimmed: false,
            });
        }
        let (bytes, files) = folder.rest(tree);
        if files > 0 {
            points.push(self.rest(tree, folder.dir, area, folder.level, bytes, files));
        }
    }

    fn radius(&self, bytes: u64, area: Rect) -> f64 {
        let share = (bytes as f64 / self.bytes).min(1.0);
        let wanted = self.size * (0.0013 + 0.03 * share.cbrt());
        wanted.min(area.min_side() * 0.4)
    }

    fn rest(
        &self,
        tree: &Tree,
        dir: NodeId,
        area: Rect,
        level: i32,
        bytes: u64,
        count: u64,
    ) -> ScenePoint {
        ScenePoint {
            key: PointKey::Rest(dir),
            dir,
            file_type: main_type(tree, dir),
            bytes,
            count,
            pos: self.block(area, level).0,
            radius: self.radius(bytes, area),
            dimmed: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::DirBatch;
    use std::path::Path;

    const DONE: ViewOptions = ViewOptions {
        budget: 1000,
        unread: 0,
        finished: true,
        flat: false,
        now: 0,
    };

    fn insert(tree: &mut Tree, dir: NodeId, entries: &[(&str, EntryKind, u64)]) {
        let mut batch = DirBatch::new();
        for &(name, kind, bytes) in entries {
            let name: Vec<u16> = name.encode_utf16().collect();
            batch.push(&name, kind, bytes, bytes, 0);
        }
        tree.insert(dir, &batch);
    }

    fn child(tree: &Tree, dir: NodeId, name: &str) -> NodeId {
        tree.children(dir).find(|&c| tree.name(c) == name).unwrap()
    }

    /// Two folders with 30 files each, one of them with a subfolder, and one file at the top.
    fn sample() -> Tree {
        use EntryKind::*;
        let mut t = Tree::new(Path::new(r"\\?\C:\"));
        insert(
            &mut t,
            Tree::ROOT,
            &[("a", Dir, 0), ("b", Dir, 0), ("top.mp4", File, 500)],
        );
        for (name, scale) in [("a", 10), ("b", 30)] {
            let dir = child(&t, Tree::ROOT, name);
            let names: Vec<String> = (0..30).map(|i| format!("f{i}.rs")).collect();
            let mut entries: Vec<_> = names
                .iter()
                .enumerate()
                .map(|(i, n)| (n.as_str(), File, (i as u64 + 1) * scale))
                .collect();
            entries.push(("sub", Dir, 0));
            insert(&mut t, dir, &entries);
            let sub = child(&t, dir, "sub");
            insert(
                &mut t,
                sub,
                &[("x.zip", File, 100 * scale), ("empty", File, 0)],
            );
        }
        t
    }

    fn all_finite(scene: &Scene) -> bool {
        let boxes = scene
            .boxes
            .iter()
            .flat_map(|b| b.center.iter().chain(&b.half));
        let points = scene
            .points
            .iter()
            .flat_map(|p| p.pos.iter().chain([&p.radius]));
        boxes.chain(points).all(|v| v.is_finite())
    }

    #[test]
    fn children_lie_inside_parent() {
        let t = sample();
        for finished in [true, false] {
            let s = layout_boxes(
                &t,
                Tree::ROOT,
                &ViewOptions {
                    finished,
                    unread: 900,
                    ..DONE
                },
            );
            assert_eq!(s.boxes.len(), 5);
            for b in &s.boxes {
                let Some(parent) = b.parent else { continue };
                let p = s.boxes.iter().find(|p| p.dir == parent).unwrap();
                for i in 0..3 {
                    assert!((b.center[i] - p.center[i]).abs() + b.half[i] <= p.half[i] + 1e-9);
                }
            }
            for p in &s.points {
                let b = s.boxes.iter().find(|b| b.dir == p.dir).unwrap();
                for i in 0..3 {
                    assert!((p.pos[i] - b.center[i]).abs() <= b.half[i]);
                }
            }
        }
    }

    #[test]
    fn everything_is_shown_when_it_fits() {
        let s = layout_boxes(&sample(), Tree::ROOT, &DONE);
        assert_eq!(s.points.len(), 1 + 2 * (30 + 2));
        assert!(s.points.iter().all(|p| p.count == 1 && !p.dimmed));
    }

    #[test]
    fn budget_is_respected() {
        let t = sample();
        for budget in [1, 5, 20, 40, 64] {
            for focus in [Tree::ROOT, child(&t, Tree::ROOT, "a")] {
                let s = layout_boxes(&t, focus, &ViewOptions { budget, ..DONE });
                assert!(s.points.len() <= budget, "{} > {budget}", s.points.len());
                assert!(!s.points.is_empty());
            }
        }
    }

    #[test]
    fn every_byte_is_represented() {
        let t = sample();
        for budget in [1, 5, 20, 40, 1000] {
            for focus in [Tree::ROOT, child(&t, Tree::ROOT, "b")] {
                let s = layout_boxes(&t, focus, &ViewOptions { budget, ..DONE });
                let bright = || s.points.iter().filter(|p| !p.dimmed);
                assert_eq!(bright().map(|p| p.bytes).sum::<u64>(), t.allocated(focus));
                assert_eq!(
                    bright().map(|p| p.count).sum::<u64>(),
                    t.totals(focus).unwrap().files
                );
            }
        }
    }

    #[test]
    fn largest_files_become_points_first() {
        let t = sample();
        let a = child(&t, Tree::ROOT, "a");
        let s = layout_boxes(&t, a, &ViewOptions { budget: 20, ..DONE });
        let shown: Vec<u64> = s
            .points
            .iter()
            .filter(|p| p.dir == a && matches!(p.key, PointKey::File(_)))
            .map(|p| p.bytes)
            .collect();
        assert!(shown.len() >= 10);
        assert_eq!(
            *shown.iter().min().unwrap(),
            300 - 10 * (shown.len() as u64 - 1)
        );
    }

    #[test]
    fn floor_plan_does_not_depend_on_focus() {
        let t = sample();
        let b = child(&t, Tree::ROOT, "b");
        let from_root = layout_boxes(&t, Tree::ROOT, &DONE);
        let from_b = layout_boxes(&t, b, &DONE);
        assert_eq!(from_b.focus, b);
        let place = |s: &Scene, key| {
            let p = s.points.iter().find(|p| p.key == key).unwrap();
            [p.pos[0], p.pos[2]]
        };
        for p in from_b.points.iter().filter(|p| !p.dimmed) {
            assert_eq!(place(&from_root, p.key), [p.pos[0], p.pos[2]]);
        }
        let level = |s: &Scene, dir| s.boxes.iter().find(|x| x.dir == dir).unwrap().level;
        assert_eq!((level(&from_root, b), level(&from_b, b)), (1, 0));
        assert_eq!(level(&from_b, Tree::ROOT), -1);
    }

    #[test]
    fn surroundings_are_dimmed() {
        let t = sample();
        let (a, b) = (child(&t, Tree::ROOT, "a"), child(&t, Tree::ROOT, "b"));
        let s = layout_boxes(&t, b, &DONE);
        let outside: Vec<_> = s.points.iter().filter(|p| p.dimmed).collect();
        assert_eq!(outside.len(), 1);
        assert_eq!(
            (outside[0].key, outside[0].bytes),
            (PointKey::Rest(a), t.allocated(a))
        );
    }

    #[test]
    fn centers_do_not_move_when_a_folder_opens() {
        let t = sample();
        let b = child(&t, Tree::ROOT, "b");
        let center = |focus| {
            let s = layout_boxes(&t, focus, &DONE);
            s.boxes.iter().find(|x| x.dir == b).unwrap().center
        };
        assert_eq!(center(Tree::ROOT), center(b));
    }

    #[test]
    fn small_folder_beyond_the_limit_does_not_cover_others() {
        let mut t = Tree::new(Path::new(r"\\?\C:\"));
        let names: Vec<String> = (0..500).map(|i| format!("d{i:03}")).collect();
        let entries: Vec<_> = names
            .iter()
            .map(|n| (n.as_str(), EntryKind::Dir, 0))
            .collect();
        insert(&mut t, Tree::ROOT, &entries);
        for (i, name) in names.iter().enumerate() {
            let dir = child(&t, Tree::ROOT, name);
            insert(&mut t, dir, &[("f", EntryKind::File, 10_000 - i as u64)]);
        }
        let last = child(&t, Tree::ROOT, "d450");
        let s = layout_boxes(&t, last, &DONE);
        let own = s.boxes.iter().find(|b| b.dir == last).unwrap();
        assert!(own.half[0] > 0.0);
        for other in s
            .boxes
            .iter()
            .filter(|b| b.parent == Some(Tree::ROOT) && b.dir != last)
        {
            let apart = |i: usize| {
                (own.center[i] - other.center[i]).abs() >= own.half[i] + other.half[i] - 1e-9
            };
            assert!(apart(0) || apart(2), "{own:?} covers {other:?}");
        }
    }

    #[test]
    fn unread_area_shrinks() {
        let t = sample();
        let area = |unread| {
            let options = ViewOptions {
                finished: false,
                unread,
                ..DONE
            };
            let u = layout_boxes(&t, Tree::ROOT, &options).unread;
            u.map_or(0.0, |(_, half)| half[0] * half[2])
        };
        assert!(area(90_000) > area(20_000) && area(20_000) > 0.0);
        assert_eq!(area(0), 0.0);
        assert!(
            layout_boxes(&t, Tree::ROOT, &ViewOptions { unread: 9, ..DONE })
                .unread
                .is_none()
        );
    }

    #[test]
    fn empty_tree_has_no_nan() {
        use EntryKind::*;
        let mut t = Tree::new(Path::new(r"\\?\C:\"));
        for unread in [0, 5] {
            let options = ViewOptions {
                finished: false,
                unread,
                ..DONE
            };
            assert!(all_finite(&layout_boxes(&t, Tree::ROOT, &options)));
        }
        insert(
            &mut t,
            Tree::ROOT,
            &[("d", Dir, 0), ("f", File, 0), ("l", Link, 0)],
        );
        for focus in [Tree::ROOT, child(&t, Tree::ROOT, "d")] {
            for finished in [true, false] {
                let s = layout_boxes(&t, focus, &ViewOptions { finished, ..DONE });
                assert!(all_finite(&s));
                assert!(s.boxes.iter().any(|b| b.dir == focus && b.half[0] > 0.0));
            }
        }
    }

    #[test]
    fn same_input_same_scene() {
        let t = sample();
        let options = ViewOptions { budget: 30, ..DONE };
        let make = || format!("{:?}", layout_boxes(&t, Tree::ROOT, &options));
        assert_eq!(make(), make());
    }

    #[test]
    fn huge_flat_folder() {
        use EntryKind::*;
        let mut t = Tree::new(Path::new(r"\\?\C:\"));
        let names: Vec<String> = (0..100_000).map(|i| i.to_string()).collect();
        let entries: Vec<_> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), if i % 2 == 0 { File } else { Dir }, i as u64))
            .collect();
        insert(&mut t, Tree::ROOT, &entries);
        for finished in [true, false] {
            let s = layout_boxes(
                &t,
                Tree::ROOT,
                &ViewOptions {
                    budget: 10_000,
                    finished,
                    unread: 0,
                    ..DONE
                },
            );
            assert!(s.points.len() <= 10_000 && s.points.len() > 4_000);
            assert!(all_finite(&s));
        }
    }
}
