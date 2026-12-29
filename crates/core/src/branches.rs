//! The "tree" view: folders as branches that consist of nothing but their files.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};

use crate::batch::EntryKind;
use crate::detail::{Folder, Limits, choose, main_type, path_to, spread};
use crate::file_type::FileType;
use crate::scene::{
    LabelText, PointKey, Scene, SceneBox, SceneLabel, ScenePoint, View, ViewOptions,
};
use crate::tree::{NodeId, Tree};

/// Where the trunk leaves the ground.
const GROUND: [f64; 3] = [0.0, -30.0, 0.0];
const TRUNK_LENGTH: f64 = 21.0;
const TRUNK_RADIUS: f64 = 2.8;
/// Limits the length of branches level by level, so that the tree stays finite at any depth.
const REACH: f64 = 26.0;
const REACH_PER_LEVEL: f64 = 0.74;
/// Extremely deep folders would otherwise shrink below what numbers can tell apart.
const MIN_LENGTH: f64 = 1e-3;
/// The fan of the flat tree: trunk length, radius it never quite reaches, and stretch in x.
const FAN_TRUNK: f64 = 18.0;
const FAN_RADIUS: f64 = 48.0;
const FAN_WIDTH: f64 = 1.04;
const FAN_PER_LEVEL: f64 = 0.68;
/// How far the fan reaches below the horizontal on both sides.
const FAN_DROOP: f64 = 0.12;
/// Thickness of the flat tree in z, relative to its thickness in the plane.
const FLAT_DEPTH: f64 = 0.3;

/// The golden angle keeps neighbouring branches apart, however many there are.
const GOLDEN_ANGLE: f64 = 2.399_963_229_728_653;
/// Part of the radius that a branch loses towards its end.
const TAPER: f64 = 0.3;
/// How much wider the trunk is where it touches the ground.
const FLARE: f64 = 0.9;
/// Turn of the coloured strands from one end of a branch to the other.
const TWIST: f64 = 2.6;
/// Chance that a file stays at a folder on the way down to its own.
const STAY: f64 = 0.18;

/// In a finished tree, only this many subfolders per folder get a branch.
const MAX_SUBFOLDERS: usize = 60;
/// Branches shorter than this share of the opened folder's branch are not drawn.
const MIN_VISIBLE: f64 = 0.004;
const MAX_FOLDERS: usize = 4_000;
const MAX_SURROUNDING: usize = 2_000;
const MAX_LABELS: usize = 40;

/// Lays out `focus`, which must be a directory, and hints at the rest of the tree.
///
/// The branches depend only on the tree and `options`, not on `focus`.
pub fn layout_tree(tree: &Tree, focus: NodeId, options: &ViewOptions) -> Scene {
    let budget = options.budget.max(1);
    let grower = Grower { tree, options };
    let path = path_to(tree, focus);
    let branches = grower.along(&path);
    let focus_branch = branches[branches.len() - 1].clone();
    let trunk = branches[0].clone();

    let inside = if focus == Tree::ROOT {
        budget
    } else {
        (budget * 3 / 4).max(1)
    };
    let min_length = focus_branch.length * MIN_VISIBLE;
    let bright = grower.choose(focus, focus_branch, inside, MAX_FOLDERS, None, min_length);
    // An almost empty folder leaves more points for its surroundings.
    let left = budget - point_count(tree, &bright);
    let dimmed = if focus == Tree::ROOT || left == 0 {
        Vec::new()
    } else {
        let min_length = trunk.length * MIN_VISIBLE;
        let skip = Some(focus);
        grower.choose(Tree::ROOT, trunk, left, MAX_SURROUNDING, skip, min_length)
    };

    let boxes = bounding_boxes(tree, &path, &branches, &dimmed, &bright, options.flat);
    let own = boxes.iter().find(|b| b.dir == focus);
    let (center, half) = own.map_or((GROUND, [1.0; 3]), |b| (b.center, b.half));
    let size = 2.0 * half[0].max(half[1]);

    let brush = Brush {
        tree,
        flat: options.flat,
        size,
        bytes: tree.allocated(focus).max(1) as f64,
    };
    let mut points = Vec::with_capacity(budget.min(tree_files(tree) + bright.len()));
    brush.points(&dimmed, true, &mut points);
    brush.points(&bright, false, &mut points);

    Scene {
        view: View::Tree,
        flat: options.flat,
        focus,
        center,
        size,
        labels: labels(tree, &bright),
        points,
        boxes,
        unread: None,
    }
}

fn tree_files(tree: &Tree) -> usize {
    tree.totals(Tree::ROOT).map_or(0, |t| t.files as usize)
}

fn point_count(tree: &Tree, folders: &[Folder<Branch>]) -> usize {
    let rests = folders.iter().filter(|f| f.rest(tree).1 > 0).count();
    rests + folders.iter().map(|f| f.shown().len()).sum::<usize>()
}

/// Where a folder is in space.
#[derive(Clone, Debug, PartialEq)]
struct Branch {
    start: [f64; 3],
    end: [f64; 3],
    /// Unit vector from start to end.
    axis: [f64; 3],
    length: f64,
    /// Thickness at the start, without the flare of the trunk.
    radius: f64,
    /// Radius of the ball of files around the end, if the folder has one.
    crown: f64,
    /// 0 for the trunk.
    level: i32,
    /// Angles that the flat tree has for this folder and everything inside of it.
    fan: (f64, f64),
}

impl Branch {
    fn new(
        start: [f64; 3],
        axis: [f64; 3],
        length: f64,
        share: f64,
        level: i32,
        fan: (f64, f64),
    ) -> Branch {
        // Neither hairlines nor discs, whatever the sizes are.
        let radius = (TRUNK_RADIUS * share.sqrt()).clamp(length * 0.012, length * 0.16);
        Branch {
            start,
            end: std::array::from_fn(|i| start[i] + axis[i] * length),
            axis,
            length,
            radius,
            crown: (0.4 + 7.0 * share.cbrt())
                .min(length * 0.45)
                .max(radius * 1.2),
            level,
            fan,
        }
    }
}

/// Derives branches from the tree alone, so that they stay in place when folders open.
struct Grower<'a> {
    tree: &'a Tree,
    options: &'a ViewOptions,
}

impl Grower<'_> {
    fn trunk(&self) -> Branch {
        let fan = (-FAN_DROOP, PI + FAN_DROOP);
        let length = if self.options.flat {
            FAN_TRUNK
        } else {
            TRUNK_LENGTH
        };
        Branch::new(GROUND, [0.0, 1.0, 0.0], length, 1.0, 0, fan)
    }

    /// The branches of a path that starts at the root.
    fn along(&self, path: &[NodeId]) -> Vec<Branch> {
        let mut branches = vec![self.trunk()];
        for step in path.windows(2) {
            let parent = &branches[branches.len() - 1];
            let next = self
                .children(step[0], parent)
                .into_iter()
                .find(|(dir, _)| *dir == step[1])
                .map_or_else(|| self.twig(step[1], parent), |(_, branch)| branch);
            branches.push(next);
        }
        branches
    }

    fn choose(
        &self,
        start: NodeId,
        branch: Branch,
        points: usize,
        max_folders: usize,
        skip: Option<NodeId>,
        min_length: f64,
    ) -> Vec<Folder<Branch>> {
        let limits = Limits {
            points,
            folders: (points / 20).clamp(1, max_folders),
        };
        choose(self.tree, start, branch, &limits, skip, |dir, branch| {
            let mut children = self.children(dir, branch);
            children.retain(|(d, b)| b.length >= min_length && self.tree.allocated(*d) > 0);
            children
        })
    }

    /// Branches for the subfolders of `dir`.
    fn children(&self, dir: NodeId, parent: &Branch) -> Vec<(NodeId, Branch)> {
        let tree = self.tree;
        let mut dirs: Vec<NodeId> = tree
            .children(dir)
            .filter(|&c| tree.kind(c) == EntryKind::Dir)
            .collect();
        if self.options.finished {
            dirs.retain(|&d| tree.allocated(d) > 0);
            let by_size = |&d: &NodeId| (Reverse(tree.allocated(d)), d);
            if dirs.len() > MAX_SUBFOLDERS {
                dirs.select_nth_unstable_by_key(MAX_SUBFOLDERS, by_size);
                dirs.truncate(MAX_SUBFOLDERS);
            }
            dirs.sort_unstable_by_key(by_size);
        }
        if self.options.flat {
            return self.fan_out(dir, parent, dirs);
        }
        let count = dirs.len() as f64;
        let place = |(i, d): (usize, NodeId)| {
            let turn = i as f64 * GOLDEN_ANGLE + spread(dir)[0] * TAU;
            let tilt = 0.42 + 0.72 * ((i as f64 + 0.5) / count).sqrt();
            let at = 1.0 - 0.32 * i as f64 / count;
            (d, self.sprout(d, parent, at, turn, tilt, 1.0))
        };
        dirs.into_iter().enumerate().map(place).collect()
    }

    /// Divides the angles of `parent` by size.
    fn fan_out(
        &self,
        dir: NodeId,
        parent: &Branch,
        mut dirs: Vec<NodeId>,
    ) -> Vec<(NodeId, Branch)> {
        if self.options.finished {
            // From the outside to the middle and back, so that the largest are in the middle.
            let odd = dirs.iter().skip(1).step_by(2).rev();
            dirs = odd.chain(dirs.iter().step_by(2)).copied().collect();
        }
        let total = self.tree.allocated(dir).max(1) as f64;
        // Folders that have not been read yet need some room as well.
        let weight = |d: NodeId| (self.tree.allocated(d) as f64 / total).powf(0.45) + 0.02;
        let sum: f64 = dirs.iter().map(|&d| weight(d)).sum();
        let (mut from, to) = parent.fan;
        let per_weight = (to - from) / sum;
        let place = |d: NodeId| {
            let fan = (from, from + weight(d) * per_weight);
            from = fan.1;
            (d, self.ray(d, parent, fan))
        };
        dirs.into_iter().map(place).collect()
    }

    /// A small branch for a folder that is opened although it is not among the largest.
    fn twig(&self, dir: NodeId, parent: &Branch) -> Branch {
        let [at, turn, tilt] = spread(dir);
        if self.options.flat {
            let (from, to) = parent.fan;
            let width = (to - from) * 0.05;
            let from = from + (to - from - width) * at;
            return self.ray(dir, parent, (from, from + width));
        }
        self.sprout(
            dir,
            parent,
            0.5 + 0.4 * at,
            turn * TAU,
            0.8 + 0.4 * tilt,
            0.5,
        )
    }

    /// A branch in space that leaves `parent` at the fraction `at` of its length.
    fn sprout(
        &self,
        dir: NodeId,
        parent: &Branch,
        at: f64,
        turn: f64,
        tilt: f64,
        scale: f64,
    ) -> Branch {
        let (u, v) = across(parent.axis);
        let mut axis: [f64; 3] = std::array::from_fn(|i| {
            parent.axis[i] * tilt.cos() + (u[i] * turn.cos() + v[i] * turn.sin()) * tilt.sin()
        });
        // Towards the light, and never far below the horizontal: otherwise deep folders
        // would grow into the ground.
        axis[1] = (axis[1] + 0.16).max(-0.25);
        let bytes = self.tree.allocated(dir) as f64;
        let around = self.tree.parent(dir).map_or(0, |p| self.tree.allocated(p));
        let level = parent.level + 1;
        let length = (parent.length * (0.62 + 0.3 * (bytes / around.max(1) as f64).sqrt()))
            .min(REACH * REACH_PER_LEVEL.powi(level));
        Branch::new(
            std::array::from_fn(|i| parent.start[i] + parent.axis[i] * parent.length * at),
            unit(axis),
            (length * scale).max(MIN_LENGTH),
            self.share(dir),
            level,
            parent.fan,
        )
    }

    /// A branch of the flat tree, in the middle of the angles `fan`.
    fn ray(&self, dir: NodeId, parent: &Branch, fan: (f64, f64)) -> Branch {
        let level = parent.level + 1;
        let angle = (fan.0 + fan.1) / 2.0;
        let radius = fan_radius(level);
        let hub = GROUND[1] + FAN_TRUNK;
        let end = [
            -angle.cos() * radius * FAN_WIDTH,
            hub + angle.sin() * radius,
            0.0,
        ];
        let way: [f64; 3] = std::array::from_fn(|i| end[i] - parent.end[i]);
        // Levels move closer together. Without a limit, the subfolders of a wide folder deep
        // down would lie along a circle instead of pointing outwards.
        let gap = fan_radius(level + 1) - radius;
        let half = ((fan.1 - fan.0) / 2.0).min(2.2 * gap / radius);
        Branch::new(
            parent.end,
            unit(way),
            norm(way),
            self.share(dir),
            level,
            (angle - half, angle + half),
        )
    }

    /// Part of everything that is in `dir`.
    fn share(&self, dir: NodeId) -> f64 {
        self.tree.allocated(dir) as f64 / self.tree.allocated(Tree::ROOT).max(1) as f64
    }
}

/// Distance from the top of the trunk to the ends of the branches of a level.
fn fan_radius(level: i32) -> f64 {
    FAN_RADIUS * (1.0 - FAN_PER_LEVEL.powi(level)) + MIN_LENGTH * f64::from(level)
}

fn norm(v: [f64; 3]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// `v` must not be zero.
fn unit(v: [f64; 3]) -> [f64; 3] {
    let length = norm(v);
    v.map(|x| x / length)
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Two directions at right angles to `axis`. In the flat tree, the first lies in the plane.
fn across(axis: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let other = if axis[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = unit(cross(axis, other));
    (u, cross(axis, u))
}

/// One box per folder around its branch and everything drawn that grows out of it.
fn bounding_boxes(
    tree: &Tree,
    path: &[NodeId],
    branches: &[Branch],
    dimmed: &[Folder<Branch>],
    bright: &[Folder<Branch>],
    flat: bool,
) -> Vec<SceneBox> {
    let focus_level = path.len() as i32 - 1;
    let on_path = path.iter().zip(branches).map(|(&dir, b)| (dir, b, false));
    let around = dimmed.iter().map(|f| (f.dir, &f.place, !f.has_folders));
    let inside = bright.iter().map(|f| (f.dir, &f.place, !f.has_folders));

    // Parents come before their subfolders.
    let mut drawn: Vec<(NodeId, i32, Bounds)> = Vec::new();
    let mut index = HashMap::new();
    for (i, (dir, branch, has_crown)) in on_path.chain(around).chain(inside).enumerate() {
        let bounds = Bounds::of(branch, has_crown, flat);
        // Only what is inside of the opened folder may have a positive level.
        let is_inside = i >= path.len() + dimmed.len();
        let level = branch.level - focus_level;
        let level = if is_inside { level } else { level.min(0) };
        let known = *index.entry(dir).or_insert(drawn.len());
        match drawn.get_mut(known) {
            Some(b) => b.2.include(&bounds),
            None => drawn.push((dir, level, bounds)),
        }
    }
    for i in (1..drawn.len()).rev() {
        let parent = tree.parent(drawn[i].0).and_then(|p| index.get(&p));
        if let Some(&parent) = parent {
            let bounds = drawn[i].2.clone();
            drawn[parent].2.include(&bounds);
        }
    }
    let to_box = |(dir, level, bounds): (NodeId, i32, Bounds)| SceneBox {
        dir,
        parent: tree.parent(dir),
        level,
        center: std::array::from_fn(|i| (bounds.min[i] + bounds.max[i]) / 2.0),
        half: std::array::from_fn(|i| (bounds.max[i] - bounds.min[i]) / 2.0),
        bytes: tree.allocated(dir),
        label: None,
    };
    drawn.into_iter().map(to_box).collect()
}

#[derive(Clone)]
struct Bounds {
    min: [f64; 3],
    max: [f64; 3],
}

impl Bounds {
    fn of(branch: &Branch, has_crown: bool, flat: bool) -> Bounds {
        let flare = if branch.level == 0 { 1.0 + FLARE } else { 1.0 };
        let around = |center: [f64; 3], radius: f64| {
            let reach = [radius, radius, radius * if flat { FLAT_DEPTH } else { 1.0 }];
            Bounds {
                min: std::array::from_fn(|i| center[i] - reach[i]),
                max: std::array::from_fn(|i| center[i] + reach[i]),
            }
        };
        let mut bounds = around(branch.start, branch.radius * flare);
        let crown = if has_crown { branch.crown } else { 0.0 };
        bounds.include(&around(branch.end, branch.radius.max(crown)));
        bounds
    }

    fn include(&mut self, other: &Bounds) {
        for i in 0..3 {
            self.min[i] = self.min[i].min(other.min[i]);
            self.max[i] = self.max[i].max(other.max[i]);
        }
    }
}

fn labels(tree: &Tree, folders: &[Folder<Branch>]) -> Vec<SceneLabel> {
    // The largest folders come first already.
    let direct = folders.iter().filter(|f| f.level == 1).take(MAX_LABELS);
    let to_label = |f: &Folder<Branch>| SceneLabel {
        text: LabelText::Folder(f.dir, tree.name(f.dir).to_string_lossy().into_owned()),
        bytes: tree.allocated(f.dir),
        pos: f.place.end,
    };
    direct.map(to_label).collect()
}

/// A branch with what is needed to put many files on it.
struct Host<'a> {
    branch: &'a Branch,
    across: ([f64; 3], [f64; 3]),
    /// Where each type starts on the way around the branch, from 0 to 1.
    sectors: [f64; FileType::COUNT + 1],
}

impl<'a> Host<'a> {
    fn new(tree: &Tree, folder: &'a Folder<Branch>) -> Host<'a> {
        let by_type = tree
            .totals(folder.dir)
            .map_or([0; FileType::COUNT], |t| t.allocated_by_type);
        let total: u64 = by_type.iter().sum();
        let mut sectors = [0.0; FileType::COUNT + 1];
        let mut before = 0;
        for (i, bytes) in by_type.into_iter().enumerate() {
            before += bytes;
            sectors[i + 1] = if total > 0 {
                before as f64 / total as f64
            } else {
                // Only empty files: no type is larger than another.
                (i + 1) as f64 / FileType::COUNT as f64
            };
        }
        Host {
            branch: &folder.place,
            across: across(folder.place.axis),
            sectors,
        }
    }

    /// A place on the surface.
    fn surface(&self, file: NodeId, file_type: FileType, flat: bool) -> [f64; 3] {
        let [along, side, depth] = spread(file);
        let b = self.branch;
        let sector = file_type as usize;
        let (from, to) = (self.sectors[sector], self.sectors[sector + 1]);
        let around = from + (to - from) * side;
        let radius = thickness(b, along) * (0.86 + 0.14 * depth);
        let (x, z) = if flat {
            // Only one side can be seen, so all types share it.
            let x = 2.0 * around - 1.0;
            (x, (1.0 - x * x).max(0.0).sqrt() * FLAT_DEPTH)
        } else {
            let (sin, cos) = (around * TAU + along * TWIST).sin_cos();
            (cos, sin)
        };
        let (u, v) = self.across;
        std::array::from_fn(|i| {
            b.start[i] + b.axis[i] * b.length * along + (u[i] * x + v[i] * z) * radius
        })
    }

    /// A place in the ball around the end.
    fn crown(&self, file: NodeId, flat: bool) -> [f64; 3] {
        let [height, turn, distance] = spread(file);
        let y = 1.0 - 2.0 * height;
        let ring = (1.0 - y * y).max(0.0).sqrt();
        let (sin, cos) = (turn * TAU).sin_cos();
        let z = ring * sin * if flat { FLAT_DEPTH } else { 1.0 };
        let radius = self.branch.crown * distance.cbrt();
        let end = self.branch.end;
        [
            end[0] + ring * cos * radius,
            end[1] + y * radius,
            end[2] + z * radius,
        ]
    }
}

/// Radius of a branch at a fraction of its length.
fn thickness(branch: &Branch, along: f64) -> f64 {
    let flare = if branch.level == 0 {
        1.0 + FLARE * (1.0 - along).powi(5)
    } else {
        1.0
    };
    branch.radius * (1.0 - TAPER * along) * flare
}

/// Turns folders into points.
struct Brush<'a> {
    tree: &'a Tree,
    flat: bool,
    size: f64,
    /// Of the opened folder.
    bytes: f64,
}

impl Brush<'_> {
    /// `folders` start with the one that all others are in.
    fn points(&self, folders: &[Folder<Branch>], dimmed: bool, points: &mut Vec<ScenePoint>) {
        let hosts: Vec<Host> = folders.iter().map(|f| Host::new(self.tree, f)).collect();
        let index: HashMap<NodeId, usize> = folders
            .iter()
            .enumerate()
            .map(|(i, f)| (f.dir, i))
            .collect();
        let mut chain = Vec::new();
        for (own, folder) in folders.iter().enumerate() {
            chain.clear();
            chain.push(own);
            let mut dir = folder.dir;
            while let Some(&i) = self.tree.parent(dir).and_then(|p| index.get(&p)) {
                chain.push(i);
                dir = folders[i].dir;
            }
            chain.reverse();
            for &file in folder.shown() {
                let bytes = self.tree.allocated(file);
                let file_type = self.tree.file_type(file);
                let [walk, half] = chances(file);
                let host = &hosts[chain[stop(walk, chain.len())]];
                let in_crown = !folder.has_folders && std::ptr::eq(host, &hosts[own]) && half < 0.5;
                let (pos, room) = if in_crown {
                    (host.crown(file, self.flat), host.branch.crown * 0.3)
                } else {
                    let pos = host.surface(file, file_type, self.flat);
                    (pos, host.branch.radius * 0.5)
                };
                points.push(ScenePoint {
                    key: PointKey::File(file),
                    dir: folder.dir,
                    file_type,
                    bytes,
                    count: 1,
                    pos,
                    radius: self.radius(bytes, room),
                    dimmed,
                });
            }
            let (bytes, count) = folder.rest(self.tree);
            if count > 0 {
                points.push(ScenePoint {
                    key: PointKey::Rest(folder.dir),
                    dir: folder.dir,
                    file_type: main_type(self.tree, folder.dir),
                    bytes,
                    count,
                    pos: folder.place.end,
                    radius: self.radius(bytes, folder.place.radius),
                    dimmed,
                });
            }
        }
    }

    fn radius(&self, bytes: u64, room: f64) -> f64 {
        let share = (bytes as f64 / self.bytes).min(1.0);
        (self.size * (0.0014 + 0.012 * share.cbrt())).min(room)
    }
}

/// Where a file ends up on its way down through `folders` folders, the last being its own.
fn stop(chance: f64, folders: usize) -> usize {
    // Staying with the same probability everywhere is a geometric distribution.
    let passed = (1.0 - chance).ln() / (1.0 - STAY).ln();
    (passed as usize).min(folders - 1)
}

/// Two numbers from 0 to below 1 that are unrelated to [`spread`], which decides the place:
/// otherwise the files on a branch would leave gaps.
fn chances(id: NodeId) -> [f64; 2] {
    // The finalizer of SplitMix64.
    let mut x = (id.index() as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    [x >> 32, x & 0xFFFF_FFFF].map(|half| half as f64 / 4_294_967_296.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::batch::DirBatch;
    use EntryKind::{Dir, File, Link};
    use std::collections::HashSet;
    use std::path::Path;

    const DONE: ViewOptions = ViewOptions {
        budget: 1000,
        unread: 0,
        finished: true,
        flat: false,
        now: 0,
    };

    /// All combinations of what changes the shape of the tree.
    fn shapes(budget: usize) -> [ViewOptions; 4] {
        [(true, false), (true, true), (false, false), (false, true)].map(|(finished, flat)| {
            ViewOptions {
                budget,
                finished,
                flat,
                ..DONE
            }
        })
    }

    fn new_tree() -> Tree {
        Tree::new(Path::new(r"\\?\C:\"))
    }

    fn insert<S: AsRef<str>>(tree: &mut Tree, dir: NodeId, entries: &[(S, EntryKind, u64)]) {
        let mut batch = DirBatch::new();
        for (name, kind, bytes) in entries {
            let name: Vec<u16> = name.as_ref().encode_utf16().collect();
            batch.push(&name, *kind, *bytes, *bytes, 0);
        }
        tree.insert(dir, &batch);
    }

    fn child(tree: &Tree, dir: NodeId, name: &str) -> NodeId {
        tree.children(dir).find(|&c| tree.name(c) == name).unwrap()
    }

    /// Three levels of four folders each, with files of several types everywhere.
    fn sample() -> Tree {
        let mut t = new_tree();
        let mut waiting = vec![(Tree::ROOT, 3, 1)];
        while let Some((dir, depth, scale)) = waiting.pop() {
            let mut entries = Vec::new();
            for i in 0..12_u64 {
                let end = ["mp4", "rs", "zip"][i as usize % 3];
                entries.push((format!("f{i}.{end}"), File, (i + 1) * scale * 100));
            }
            entries.push(("empty".to_owned(), File, 0));
            entries.push(("link".to_owned(), Link, 0));
            if depth > 0 {
                entries.extend((0..4).map(|i| (format!("d{i}"), Dir, 0)));
            }
            insert(&mut t, dir, &entries);
            for i in 0..if depth > 0 { 4 } else { 0 } {
                let sub = child(&t, dir, &format!("d{i}"));
                waiting.push((sub, depth - 1, scale * (i + 1)));
            }
        }
        t
    }

    fn below(tree: &Tree, names: &[&str]) -> NodeId {
        names.iter().fold(Tree::ROOT, |d, n| child(tree, d, n))
    }

    fn some_folders(tree: &Tree) -> [NodeId; 4] {
        [
            Tree::ROOT,
            below(tree, &["d3"]),
            below(tree, &["d0", "d2"]),
            below(tree, &["d1", "d3", "d0"]),
        ]
    }

    fn box_of(scene: &Scene, dir: NodeId) -> &SceneBox {
        scene.boxes.iter().find(|b| b.dir == dir).unwrap()
    }

    fn contains(b: &SceneBox, pos: [f64; 3]) -> bool {
        (0..3).all(|i| (pos[i] - b.center[i]).abs() <= b.half[i] + 1e-9)
    }

    /// What has to be true for every scene.
    fn check(tree: &Tree, focus: NodeId, options: &ViewOptions) -> Scene {
        let s = layout_tree(tree, focus, options);
        assert_eq!((s.view, s.flat, s.focus), (View::Tree, options.flat, focus));
        assert!(s.points.len() <= options.budget);
        assert!(s.size > 0.0 && s.size.is_finite());
        let boxes = s.boxes.iter().flat_map(|b| b.center.iter().chain(&b.half));
        let points = s
            .points
            .iter()
            .flat_map(|p| p.pos.iter().chain([&p.radius]));
        let labels = s.labels.iter().flat_map(|l| &l.pos);
        let numbers = boxes.chain(points).chain(labels).chain(&s.center);
        assert!({ numbers }.all(|v| v.is_finite()));

        let bright = || s.points.iter().filter(|p| !p.dimmed);
        assert_eq!(
            bright().map(|p| p.bytes).sum::<u64>(),
            tree.allocated(focus)
        );
        assert_eq!(
            bright().map(|p| p.count).sum::<u64>(),
            tree.totals(focus).unwrap().files
        );
        let own = box_of(&s, focus);
        assert_eq!(own.level, 0);
        assert!(bright().all(|p| contains(own, p.pos)));

        let keys: HashSet<_> = s.points.iter().map(|p| p.key).collect();
        assert_eq!(keys.len(), s.points.len());
        let dirs: HashSet<_> = s.boxes.iter().map(|b| b.dir).collect();
        assert_eq!(dirs.len(), s.boxes.len());
        assert!(s.points.iter().all(|p| dirs.contains(&p.dir)));
        assert!(path_to(tree, focus).iter().all(|d| dirs.contains(d)));
        for p in &s.points {
            assert!(p.radius > 0.0 && p.count > 0);
            if let PointKey::File(file) = p.key {
                assert_eq!(tree.parent(file), Some(p.dir));
            }
        }
        for b in &s.boxes {
            let is_inside = path_to(tree, b.dir).contains(&focus);
            assert_eq!(b.level > 0, is_inside && b.dir != focus);
        }
        s
    }

    #[test]
    fn budget_is_respected_and_nothing_is_lost() {
        let t = sample();
        for budget in [1, 2, 5, 20, 100, 100_000] {
            for options in shapes(budget) {
                for focus in some_folders(&t) {
                    check(&t, focus, &options);
                }
            }
        }
    }

    #[test]
    fn everything_is_shown_when_it_fits() {
        let t = sample();
        for options in shapes(100_000) {
            for focus in some_folders(&t) {
                let s = check(&t, focus, &options);
                assert_eq!(s.points.len() as u64, t.totals(Tree::ROOT).unwrap().files);
                assert!(s.points.iter().all(|p| p.count == 1));
                let all: u64 = s.points.iter().map(|p| p.bytes).sum();
                assert_eq!(all, t.allocated(Tree::ROOT));
            }
        }
    }

    #[test]
    fn branches_do_not_move_when_a_folder_opens() {
        let t = sample();
        for options in shapes(100_000) {
            let from_root = layout_tree(&t, Tree::ROOT, &options);
            for focus in some_folders(&t) {
                let s = layout_tree(&t, focus, &options);
                assert_eq!(s.boxes.len(), from_root.boxes.len());
                for b in &s.boxes {
                    let before = box_of(&from_root, b.dir);
                    assert_eq!((b.center, b.half), (before.center, before.half));
                }
                let grower = Grower {
                    tree: &t,
                    options: &options,
                };
                assert!(!s.labels.is_empty() || !t.children(focus).any(|c| t.kind(c) == Dir));
                for l in &s.labels {
                    let LabelText::Folder(dir, _) = l.text else {
                        panic!("unexpected {l:?}");
                    };
                    let branches = grower.along(&path_to(&t, dir));
                    assert_eq!(branches.last().unwrap().end, l.pos);
                }
            }
        }
    }

    #[test]
    fn budget_does_not_move_branches() {
        let t = sample();
        for options in shapes(30) {
            let few = layout_tree(&t, Tree::ROOT, &options);
            let many = layout_tree(
                &t,
                Tree::ROOT,
                &ViewOptions {
                    budget: 5000,
                    ..options
                },
            );
            for p in few.points {
                let PointKey::Rest(dir) = p.key else { continue };
                let grower = Grower {
                    tree: &t,
                    options: &options,
                };
                assert_eq!(grower.along(&path_to(&t, dir)).last().unwrap().end, p.pos);
                assert!(contains(box_of(&many, dir), p.pos));
            }
        }
    }

    #[test]
    fn boxes_contain_their_subfolders() {
        let t = sample();
        for options in shapes(2000) {
            let s = layout_tree(&t, below(&t, &["d2"]), &options);
            for b in &s.boxes {
                let Some(parent) = b.parent else { continue };
                let p = box_of(&s, parent);
                for i in 0..3 {
                    assert!((b.center[i] - p.center[i]).abs() + b.half[i] <= p.half[i] + 1e-9);
                }
            }
        }
    }

    #[test]
    fn surroundings_are_dimmed_and_the_trunk_is_filled() {
        let t = sample();
        let focus = below(&t, &["d3"]);
        let s = check(&t, focus, &DONE);
        for p in &s.points {
            assert_eq!(p.dimmed, !path_to(&t, p.dir).contains(&focus));
        }
        assert!(s.points.iter().any(|p| p.dimmed));
        // Files of subfolders lie along the trunk, below all other branches.
        let whole = check(&t, Tree::ROOT, &DONE);
        let low = |p: &&ScenePoint| p.pos[1] < GROUND[1] + 10.0;
        let from_below = whole
            .points
            .iter()
            .filter(low)
            .filter(|p| p.dir != Tree::ROOT);
        assert!(from_below.count() > 50);
    }

    #[test]
    fn largest_folders_are_labelled() {
        let t = sample();
        let s = layout_tree(&t, Tree::ROOT, &DONE);
        let names: Vec<_> = s.labels.iter().map(|l| l.text.clone()).collect();
        let wanted = ["d3", "d2", "d1", "d0"]
            .map(|n| LabelText::Folder(child(&t, Tree::ROOT, n), n.to_owned()));
        assert_eq!(names, wanted);
        assert_eq!(s.labels[0].bytes, t.allocated(below(&t, &["d3"])));
    }

    /// Several folders next to each other, some of which are still waiting to be read.
    fn growing(extra: u64) -> Tree {
        let mut t = new_tree();
        let folders: Vec<_> = (0..9).map(|i| (format!("d{i}"), Dir, 0)).collect();
        insert(&mut t, Tree::ROOT, &folders);
        for i in 0..6 {
            let dir = child(&t, Tree::ROOT, &format!("d{i}"));
            insert(
                &mut t,
                dir,
                &[("a.mp4", File, 1000 * (7 - i)), ("s", Dir, 0)],
            );
        }
        let last = below(&t, &["d5", "s"]);
        insert(&mut t, last, &[("b.zip", File, extra)]);
        t
    }

    #[test]
    fn branches_stay_in_place_during_a_scan() {
        // The last folder overtakes the one before it, which would change an order by size.
        let (before, after) = (growing(900), growing(1100));
        for flat in [false, true] {
            let options = ViewOptions {
                finished: false,
                flat,
                ..DONE
            };
            let ends = |t: &Tree| -> Vec<[f64; 3]> {
                let grower = Grower {
                    tree: t,
                    options: &options,
                };
                let children = grower.children(Tree::ROOT, &grower.trunk());
                assert_eq!(children.len(), 9);
                children.iter().map(|(_, b)| b.end).collect()
            };
            for (a, b) in ends(&before).into_iter().zip(ends(&after)) {
                let moved = norm(std::array::from_fn(|i| a[i] - b[i]));
                assert!(moved < 1.0, "{moved}");
            }
        }
    }

    #[test]
    fn largest_folders_are_in_the_middle_of_the_fan() {
        let t = sample();
        let options = ViewOptions { flat: true, ..DONE };
        let s = layout_tree(&t, Tree::ROOT, &options);
        let x = |i: usize| s.labels[i].pos[0].abs();
        assert!(x(0).max(x(1)) < x(2).min(x(3)));
    }

    #[test]
    fn flat_tree_is_thin() {
        let t = sample();
        for focus in some_folders(&t) {
            let options = ViewOptions { flat: true, ..DONE };
            let s = layout_tree(&t, focus, &options);
            assert!(s.points.iter().all(|p| p.pos[2].abs() < 2.5));
            assert!(s.boxes.iter().all(|b| b.half[2] < 2.5));
        }
    }

    #[test]
    fn same_input_same_scene() {
        let t = sample();
        for options in shapes(300) {
            for focus in some_folders(&t) {
                let make = || format!("{:?}", layout_tree(&t, focus, &options));
                assert_eq!(make(), make());
            }
        }
    }

    #[test]
    fn types_form_strands() {
        let mut t = new_tree();
        let ends = ["mp4", "jpg", "rs", "zip"];
        let files: Vec<_> = (0..20_000)
            .map(|i| (format!("{i}.{}", ends[i % 4]), File, 100))
            .collect();
        insert(&mut t, Tree::ROOT, &files);
        let options = ViewOptions {
            budget: 100_000,
            ..DONE
        };
        let s = layout_tree(&t, Tree::ROOT, &options);
        // A thin slice of the trunk, away from the crown at its end.
        let mut slice: Vec<(f64, FileType)> = s
            .points
            .iter()
            .filter(|p| (p.pos[1] - GROUND[1] - 6.0).abs() < 0.2)
            .map(|p| (p.pos[2].atan2(p.pos[0]), p.file_type))
            .collect();
        assert!(slice.len() > 50);
        slice.sort_by(|a, b| a.0.total_cmp(&b.0));
        let next = slice.iter().cycle().skip(1);
        let changes = slice.iter().zip(next).filter(|(a, b)| a.1 != b.1).count();
        // The slice has some height, so that a few points can cross the border.
        assert!((4..=8).contains(&changes), "{changes}");
    }

    #[test]
    fn empty_and_unread_folders() {
        let mut t = new_tree();
        for options in shapes(10) {
            assert!(check(&t, Tree::ROOT, &options).points.is_empty());
        }
        insert(
            &mut t,
            Tree::ROOT,
            &[("d", Dir, 0), ("e", Dir, 0), ("f", File, 0), ("l", Link, 0)],
        );
        let d = child(&t, Tree::ROOT, "d");
        insert(&mut t, d, &[("zero", File, 0), ("unread", Dir, 0)]);
        for focus in [
            Tree::ROOT,
            d,
            below(&t, &["e"]),
            below(&t, &["d", "unread"]),
        ] {
            for options in shapes(10) {
                check(&t, focus, &options);
            }
        }
    }

    /// Folders inside of each other, with a file in each.
    fn chain(depth: usize) -> (Tree, NodeId) {
        let mut t = new_tree();
        let mut dir = Tree::ROOT;
        for _ in 0..depth {
            insert(&mut t, dir, &[("d", Dir, 0), ("f.rs", File, 10)]);
            dir = child(&t, dir, "d");
        }
        insert(&mut t, dir, &[("last.mp4", File, 1_000_000)]);
        (t, dir)
    }

    #[test]
    fn deep_folders_stay_in_view() {
        for depth in [25, 300] {
            let (t, last) = chain(depth);
            for options in shapes(1000) {
                for focus in [Tree::ROOT, last, t.parent(last).unwrap()] {
                    let s = check(&t, focus, &options);
                    for b in &s.boxes {
                        let far = (0..3).map(|i| b.center[i].abs() + b.half[i]);
                        assert!(far.fold(0.0, f64::max) < 75.0, "{b:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn small_folder_beyond_the_limit_gets_a_branch() {
        let mut t = new_tree();
        let folders: Vec<_> = (0..200).map(|i| (format!("d{i}"), Dir, 0)).collect();
        insert(&mut t, Tree::ROOT, &folders);
        for i in 0..200 {
            let dir = child(&t, Tree::ROOT, &format!("d{i}"));
            insert(&mut t, dir, &[("f", File, 10_000 - i), ("s", Dir, 0)]);
        }
        let inner = below(&t, &["d150", "s"]);
        insert(&mut t, inner, &[("g.zip", File, 5)]);
        for options in shapes(1000) {
            for focus in [below(&t, &["d150"]), inner] {
                let s = check(&t, focus, &options);
                assert!(box_of(&s, focus).half.iter().all(|&h| h > 0.0));
                assert!(s.size < 30.0);
                let dimmed = s.points.iter().filter(|p| p.dimmed);
                assert_eq!(
                    dimmed.map(|p| p.bytes).sum::<u64>(),
                    t.allocated(Tree::ROOT) - t.allocated(focus)
                );
            }
        }
        let finished = layout_tree(&t, Tree::ROOT, &DONE);
        assert!(finished.boxes.len() <= 1 + MAX_SUBFOLDERS);
        assert_eq!(finished.labels.len(), MAX_LABELS);
    }

    #[test]
    fn huge_flat_folder() {
        let mut t = new_tree();
        let entries: Vec<_> = (0..100_000)
            .map(|i| (i.to_string(), if i % 2 == 0 { File } else { Dir }, i))
            .collect();
        insert(&mut t, Tree::ROOT, &entries);
        for options in shapes(10_000) {
            let s = check(&t, Tree::ROOT, &options);
            assert!(s.points.len() > 9_000);
            check(&t, below(&t, &["99999"]), &options);
        }
    }

    #[test]
    fn stops_are_distributed_along_the_path() {
        assert_eq!(stop(0.0, 5), 0);
        assert_eq!(stop(0.17, 5), 0);
        assert_eq!(stop(0.19, 5), 1);
        assert_eq!(stop(0.999_999_999_9, 5), 4);
        assert_eq!(stop(0.999_999_999_9, 1), 0);
    }

    #[test]
    #[ignore = "measures time, only meaningful in release"]
    fn speed() {
        let mut t = new_tree();
        let ends = ["mp4", "jpg", "rs", "zip", "txt"];
        let mut entries: Vec<_> = (0..100_000_u64)
            .map(|i| {
                (
                    format!("{i}.{}", ends[i as usize % 5]),
                    File,
                    i * 7919 % 100_003,
                )
            })
            .collect();
        entries.extend((0..20_000).map(|i| (format!("d{i}"), Dir, 0)));
        insert(&mut t, Tree::ROOT, &entries);
        let folders: Vec<_> = t.children(Tree::ROOT).skip(100_000).collect();
        for (i, &dir) in folders.iter().enumerate() {
            let files: Vec<_> = (0..5)
                .map(|k| (format!("{k}.rs"), File, k * i as u64))
                .collect();
            insert(&mut t, dir, &files);
        }
        for options in shapes(100_000) {
            for focus in [Tree::ROOT, folders[19_999]] {
                let mut times: Vec<_> = (0..9)
                    .map(|_| {
                        let started = std::time::Instant::now();
                        assert!(layout_tree(&t, focus, &options).points.len() > 90_000);
                        started.elapsed()
                    })
                    .collect();
                times.sort();
                println!(
                    "finished {} flat {} root {}: {:?}, at most {:?}",
                    options.finished,
                    options.flat,
                    focus == Tree::ROOT,
                    times[4],
                    times[8]
                );
            }
        }
    }
}
