//! Carries points and boxes from one scene to the next.
//!
//! Positions are `f32` relative to the opened folder: `(world - origin) / scale`.
//! The shader evaluates the same motion as [`Animation::point_at`].

use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use winanalyzer_core::{NodeId, PointKey, Scene, View};

use crate::cull::{Blocks, Window};

/// One point as the graphics card sees it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PointInstance {
    pub from: [f32; 3],
    pub from_radius: f32,
    pub to: [f32; 3],
    pub to_radius: f32,
    /// Seconds after the start of the animation.
    pub delay: f32,
    /// Random number from 0 to 1 that bends the path.
    pub seed: f32,
    pub file_type: u32,
    pub dimmed: u32,
    /// Speed at the start, per second. Lets a point change its course without stopping.
    pub velocity: [f32; 3],
}

impl PointInstance {
    /// How far a point can get away from the straight line, at most.
    pub fn detour(&self, duration: f32) -> f32 {
        let speed = self.velocity.map(f32::abs).into_iter().sum::<f32>();
        BEND * self.distance() * 1.8 + speed * duration * 0.15
    }

    fn distance(&self) -> f32 {
        (0..3)
            .map(|i| (self.to[i] - self.from[i]).powi(2))
            .sum::<f32>()
            .sqrt()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct BoxInstance {
    pub from_center: [f32; 3],
    pub from_brightness: f32,
    pub to_center: [f32; 3],
    pub to_brightness: f32,
    pub from_half: [f32; 3],
    pub to_half: [f32; 3],
    pub center_velocity: [f32; 3],
    pub half_velocity: [f32; 3],
}

/// Where new points come from while scanning. Relative to the opened folder's size.
#[derive(Clone, Copy, Debug)]
pub struct Disc {
    /// Facing the viewer instead of lying flat.
    pub upright: bool,
    pub height: f32,
    pub inner: f32,
    pub outer: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Motion {
    /// Seconds each point is on its way.
    pub duration: f32,
    /// Points set off at random times within this many seconds.
    pub spread: f32,
    /// Lower places are filled first, like a growing tree.
    pub rising: bool,
    pub source: Option<Disc>,
}

type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<IdHasher>>;

/// Height of the arc in which points fly, relative to the distance.
const BEND: f32 = 0.13;

#[derive(Clone)]
pub struct Animation {
    pub origin: [f64; 3],
    pub scale: f64,
    pub started: f64,
    pub duration: f32,
    scene: Option<Arc<Scene>>,
    points: Vec<PointInstance>,
    boxes: Vec<BoxInstance>,
    /// Set aside so that only visible points are drawn.
    blocks: Blocks,
    end: f64,
}

impl Animation {
    pub fn new() -> Animation {
        Animation {
            origin: [0.0; 3],
            scale: 1.0,
            started: 0.0,
            duration: 1.0,
            scene: None,
            points: Vec::new(),
            boxes: Vec::new(),
            blocks: Blocks::default(),
            end: 0.0,
        }
    }

    pub fn scene(&self) -> Option<&Arc<Scene>> {
        self.scene.as_ref()
    }

    /// The points of the scene in their order, followed by points on their way out.
    pub fn instances(&self) -> &[PointInstance] {
        &self.points
    }

    /// The boxes of the scene in their order, then the unread area, then fading boxes.
    pub fn boxes(&self) -> &[BoxInstance] {
        &self.boxes
    }

    pub fn is_moving(&self, now: f64) -> bool {
        now < self.end
    }

    /// Position in the world and radius.
    pub fn point_at(&self, index: usize, now: f64) -> ([f64; 3], f64) {
        let p = &self.points[index];
        let (local, radius) = self.local_point(p, now);
        (self.to_world(local), f64::from(radius) * self.scale)
    }

    /// Must match `point_vertex` in the shader.
    fn local_point(&self, p: &PointInstance, now: f64) -> ([f32; 3], f32) {
        let t = self.progress(now, p.delay);
        // Most points rest most of the time.
        if t <= 0.0 {
            return (p.from, p.from_radius);
        }
        if t >= 1.0 {
            return (p.to, p.to_radius);
        }
        let e = ease(t);
        let wave = (std::f32::consts::PI * t).sin();
        let bend = wave * wave * BEND * p.distance();
        let direction = [
            (p.seed * 6.0).sin(),
            (p.seed * 17.0).cos(),
            (p.seed * 31.0).sin(),
        ];
        let carry = carry(t) * self.duration;
        (
            std::array::from_fn(|i| {
                p.from[i] + (p.to[i] - p.from[i]) * e + direction[i] * bend + p.velocity[i] * carry
            }),
            p.from_radius + (p.to_radius - p.from_radius) * e,
        )
    }

    /// Ranges of points that may be seen within a part of the canvas.
    pub fn points_within(
        &self,
        matrix: &[[f32; 4]; 4],
        window: &Window,
        now: f64,
    ) -> Vec<Range<u32>> {
        self.blocks.within(matrix, window, self.is_moving(now))
    }

    /// Center and half size in the world.
    pub fn box_at(&self, index: usize, now: f64) -> ([f64; 3], [f64; 3]) {
        let b = &self.boxes[index];
        let t = self.progress(now, 0.0);
        let (e, carry) = (ease(t), carry(t) * self.duration);
        let mix = |a: [f32; 3], b: [f32; 3], velocity: [f32; 3]| -> [f32; 3] {
            std::array::from_fn(|i| a[i] + (b[i] - a[i]) * e + velocity[i] * carry)
        };
        (
            self.to_world(mix(b.from_center, b.to_center, b.center_velocity)),
            mix(b.from_half, b.to_half, b.half_velocity).map(|h| f64::from(h) * self.scale),
        )
    }

    /// Heads for a new scene from wherever everything is at the moment.
    pub fn retarget(&mut self, scene: Arc<Scene>, now: f64, motion: &Motion) {
        let (origin, scale) = (scene.center, scene.size);
        let local = |p: [f64; 3]| -> [f32; 3] {
            std::array::from_fn(|i| ((p[i] - origin[i]) / scale) as f32)
        };
        let length = |v: f64| (v / scale) as f32;
        // Difference between two moments, as the speed at the later one.
        const MOMENT: f64 = 0.004;
        let speed = |now: [f64; 3], before: [f64; 3]| -> [f32; 3] {
            std::array::from_fn(|i| ((now[i] - before[i]) / MOMENT / scale) as f32)
        };

        let old = self.scene.take();
        // Another view is another world. Carry over the picture instead of world positions.
        let replaced = old.as_ref().is_some_and(|old| is_other_world(old, &scene));
        let before = (self.origin, self.scale);
        if replaced {
            (self.origin, self.scale) = (origin, scale);
        }
        let old_index: HashMap<PointKey, usize> = old
            .iter()
            .flat_map(|s| s.points.iter().enumerate().map(|(i, p)| (p.key, i)))
            .collect();
        let mut old_homes = Homes::new(old.as_deref());
        if replaced {
            for place in old_homes.places.values_mut() {
                *place = std::array::from_fn(|i| {
                    origin[i] + (place[i] - before.0[i]) / before.1 * scale
                });
            }
        }
        let new_homes = Homes::new(Some(&scene));

        let mut points = Vec::with_capacity(scene.points.len());
        let mut latest = 0.0f32;
        let mut kept = vec![false; old_index.len()];
        for p in &scene.points {
            let seed = random(p.key);
            let mut delay = motion.spread
                * if motion.rising {
                    (local(p.pos)[1] + 0.5).clamp(0.0, 1.0) * 0.8 + seed * 0.2
                } else {
                    seed
                };
            let mut from_radius = length(p.radius);
            let mut velocity = [0.0; 3];
            let from = if let Some(&i) = old_index.get(&p.key) {
                kept[i] = true;
                let (pos, radius) = self.point_at(i, now);
                from_radius = length(radius);
                // Points still waiting to set off must not start waiting anew.
                let waiting = self.started + f64::from(self.points[i].delay) - now;
                if waiting > 0.0 {
                    delay = waiting as f32;
                } else if motion.source.is_some() {
                    // During a scan the next scene comes before a second wait would be over.
                    delay = 0.0;
                }
                if delay == 0.0 {
                    velocity = speed(pos, self.point_at(i, now - MOMENT).0);
                }
                local(pos)
            } else if let Some(disc) = motion.source.filter(|_| !p.dimmed) {
                let angle = random((p.key, 1u32)) * std::f32::consts::TAU;
                let distance =
                    disc.inner + (disc.outer - disc.inner) * random((p.key, 2u32)).sqrt();
                let height = disc.height + 0.04 * (random((p.key, 3u32)) - 0.5);
                let [x, z] = [angle.cos() * distance, angle.sin() * distance];
                if disc.upright {
                    [x, z, 0.0]
                } else {
                    [x, height, z]
                }
            } else {
                from_radius = 0.0;
                local(old_homes.nearest(p.dir, &new_homes).unwrap_or(p.pos))
            };
            latest = latest.max(delay);
            points.push(PointInstance {
                from,
                from_radius,
                to: local(p.pos),
                to_radius: length(p.radius),
                delay,
                seed,
                file_type: p.file_type as u32,
                dimmed: p.dimmed.into(),
                velocity,
            });
        }
        if let Some(old) = &old {
            for (i, p) in old.points.iter().enumerate() {
                if kept[i] {
                    continue;
                }
                let (pos, radius) = self.point_at(i, now);
                let home = new_homes.nearest(p.dir, &old_homes).unwrap_or(pos);
                points.push(PointInstance {
                    from: local(pos),
                    from_radius: length(radius),
                    to: local(home),
                    to_radius: 0.0,
                    delay: 0.0,
                    seed: random(p.key),
                    file_type: p.file_type as u32,
                    dimmed: p.dimmed.into(),
                    velocity: speed(pos, self.point_at(i, now - MOMENT).0),
                });
            }
        }

        let old_boxes: HashMap<NodeId, usize> = old
            .iter()
            .flat_map(|s| s.boxes.iter().enumerate().map(|(i, b)| (b.dir, i)))
            .collect();
        let mut boxes = Vec::with_capacity(scene.boxes.len() + 1);
        for b in &scene.boxes {
            let to_brightness = if scene.view == View::Boxes {
                let size = b.half[0].min(b.half[2]) / scale;
                brightness(b.level, b.dir == scene.focus, size)
            } else {
                0.0
            };
            let ((center, half), from_brightness, before) = match old_boxes.get(&b.dir) {
                Some(&i) => (
                    self.box_at(i, now),
                    self.brightness_at(i, now),
                    self.box_at(i, now - MOMENT),
                ),
                None => ((b.center, b.half), 0.0, (b.center, b.half)),
            };
            boxes.push(BoxInstance {
                from_center: local(center),
                from_brightness,
                to_center: local(b.center),
                to_brightness,
                from_half: half.map(length),
                to_half: b.half.map(length),
                center_velocity: speed(center, before.0),
                half_velocity: speed(half, before.1),
            });
        }
        if let Some((center, half)) = scene.unread {
            let old_unread = old
                .as_ref()
                .filter(|s| s.unread.is_some())
                .map(|s| s.boxes.len());
            let (from_center, from_half) =
                old_unread.map_or((center, half), |i| self.box_at(i, now));
            let before = old_unread.map_or((center, half), |i| self.box_at(i, now - MOMENT));
            boxes.push(BoxInstance {
                from_center: local(from_center),
                from_brightness: 0.5,
                to_center: local(center),
                to_brightness: 0.5,
                from_half: from_half.map(length),
                to_half: half.map(length),
                center_velocity: speed(from_center, before.0),
                half_velocity: speed(from_half, before.1),
            });
        }
        if let Some(old) = &old {
            let kept: std::collections::HashSet<NodeId> =
                scene.boxes.iter().map(|b| b.dir).collect();
            for (i, b) in old.boxes.iter().enumerate() {
                if kept.contains(&b.dir) {
                    continue;
                }
                let (center, half) = self.box_at(i, now);
                boxes.push(BoxInstance {
                    from_center: local(center),
                    from_brightness: self.brightness_at(i, now),
                    to_center: local(center),
                    to_brightness: 0.0,
                    from_half: half.map(length),
                    to_half: half.map(length),
                    center_velocity: [0.0; 3],
                    half_velocity: [0.0; 3],
                });
            }
        }

        let duration = motion.duration.max(1e-3);
        *self = Animation {
            blocks: Blocks::new(&points, scene.points.len(), duration),
            origin,
            scale,
            started: now,
            duration,
            scene: Some(scene),
            points,
            boxes,
            end: now + f64::from(motion.duration + latest),
        };
    }

    fn brightness_at(&self, index: usize, now: f64) -> f32 {
        let b = &self.boxes[index];
        b.from_brightness + (b.to_brightness - b.from_brightness) * ease(self.progress(now, 0.0))
    }

    /// From 0 to 1.
    fn progress(&self, now: f64, delay: f32) -> f32 {
        (((now - self.started) as f32 - delay) / self.duration).clamp(0.0, 1.0)
    }

    fn to_world(&self, p: [f32; 3]) -> [f64; 3] {
        std::array::from_fn(|i| self.origin[i] + f64::from(p[i]) * self.scale)
    }
}

/// Starts and ends at rest.
fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// How much of the initial speed is still felt. Together with [`ease`] this makes a smooth curve.
fn carry(t: f32) -> f32 {
    t * (1.0 - t) * (1.0 - t)
}

/// Whether positions in the two scenes have nothing to do with each other.
pub fn is_other_world(a: &Scene, b: &Scene) -> bool {
    a.view != b.view || (a.view == View::Tree && a.flat != b.flat)
}

/// How clearly the outline of a box is drawn. `size` is relative to the opened folder.
fn brightness(level: i32, is_focus: bool, size: f64) -> f32 {
    // Hundreds of tiny outlines would add up to a gray wall that hides the points.
    let visible = (size as f32 / 0.03).min(1.0).powi(2);
    match level {
        _ if is_focus => 0.75,
        1 => 0.25 + 0.75 * visible,
        2 => 0.4 * visible,
        l if l > 2 => 0.13 * visible,
        _ => 0.16,
    }
}

/// Finds the place of a folder's summary point.
struct Homes {
    places: HashMap<NodeId, [f64; 3]>,
    parents: HashMap<NodeId, Option<NodeId>>,
}

impl Homes {
    fn new(scene: Option<&Scene>) -> Homes {
        let mut places: HashMap<_, _> = HashMap::default();
        let mut parents = HashMap::default();
        if let Some(scene) = scene {
            for b in &scene.boxes {
                places.insert(b.dir, b.center);
                parents.insert(b.dir, b.parent);
            }
            for p in &scene.points {
                if let PointKey::Rest(dir) = p.key {
                    places.insert(dir, p.pos);
                }
            }
        }
        Homes { places, parents }
    }

    /// The place of `dir` or of the closest folder around it, going up through `other`.
    fn nearest(&self, dir: NodeId, other: &Homes) -> Option<[f64; 3]> {
        let mut dir = Some(dir);
        while let Some(d) = dir {
            if let Some(place) = self.places.get(&d) {
                return Some(*place);
            }
            dir = other.parents.get(&d).copied().flatten();
        }
        None
    }
}

/// The same number from 0 to 1 every time for the same value.
fn random(value: impl Hash) -> f32 {
    let mut hasher = IdHasher::default();
    value.hash(&mut hasher);
    (hasher.finish() >> 40) as f32 / (1u64 << 24) as f32
}

/// Mixes small integers. Scenes hold 100,000 of them, for which the default hasher takes long
/// enough to be noticed. Nobody can choose the ids to cause collisions on purpose.
#[derive(Default)]
struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(byte.into());
        }
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(n.into());
    }

    fn write_isize(&mut self, n: isize) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        let mixed = (self.0 ^ (self.0 >> 32)).wrapping_mul(0xd6e8_feb8_6659_fd93);
        mixed ^ (mixed >> 32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winanalyzer_core::{DirBatch, EntryKind, Tree, ViewOptions, layout_boxes, layout_cloud};

    fn tree() -> Tree {
        let mut t = Tree::new(std::path::Path::new(r"\\?\C:\"));
        let entry = |b: &mut DirBatch, name: &str, kind, bytes| {
            b.push(
                &name.encode_utf16().collect::<Vec<_>>(),
                kind,
                bytes,
                bytes,
                0,
            )
        };
        let mut b = DirBatch::new();
        entry(&mut b, "a", EntryKind::Dir, 0);
        entry(&mut b, "b", EntryKind::Dir, 0);
        t.insert(Tree::ROOT, &b);
        for dir in t.children(Tree::ROOT).collect::<Vec<_>>() {
            let mut b = DirBatch::new();
            for i in 0..40 {
                entry(&mut b, &format!("{i}.rs"), EntryKind::File, 1000 + i);
            }
            t.insert(dir, &b);
        }
        t
    }

    fn scene(tree: &Tree, focus: NodeId, budget: usize) -> Arc<Scene> {
        let options = ViewOptions {
            budget,
            unread: 0,
            finished: true,
            flat: false,
            now: 0,
        };
        Arc::new(layout_boxes(tree, focus, &options))
    }

    fn first_dir(tree: &Tree) -> NodeId {
        tree.children(Tree::ROOT).next().unwrap()
    }

    const MOVE: Motion = Motion {
        duration: 1.0,
        spread: 0.5,
        rising: false,
        source: None,
    };

    fn close(a: [f64; 3], b: [f64; 3], tolerance: f64) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < tolerance)
    }

    #[test]
    fn points_arrive_at_their_place() {
        let t = tree();
        let s = scene(&t, Tree::ROOT, 1000);
        let mut a = Animation::new();
        a.retarget(s.clone(), 5.0, &MOVE);
        assert!(a.is_moving(5.1) && !a.is_moving(6.6));
        for (i, p) in s.points.iter().enumerate() {
            assert!(close(a.point_at(i, 6.6).0, p.pos, 1e-4));
        }
    }

    #[test]
    fn retarget_midflight_does_not_jump() {
        let t = tree();
        let root = scene(&t, Tree::ROOT, 1000);
        let inner = scene(&t, first_dir(&t), 1000);
        let mut a = Animation::new();
        a.retarget(root.clone(), 0.0, &MOVE);
        a.retarget(inner.clone(), 0.6, &MOVE);
        let key = |s: &Scene, i: usize| s.points[i].key;
        let before: Vec<_> = (0..inner.points.len())
            .map(|i| (key(&inner, i), a.point_at(i, 0.9)))
            .collect();
        a.retarget(root.clone(), 0.9, &MOVE);
        let mut compared = 0;
        for i in 0..root.points.len() {
            if let Some((_, old)) = before.iter().find(|(k, _)| *k == key(&root, i)) {
                assert!(close(a.point_at(i, 0.9).0, old.0, 1e-3));
                compared += 1;
            }
        }
        assert_eq!(compared, 40);
    }

    #[test]
    fn changing_the_view_keeps_the_picture() {
        let t = tree();
        let boxes = scene(&t, first_dir(&t), 1000);
        let options = ViewOptions {
            budget: 1000,
            unread: 0,
            finished: true,
            flat: false,
            now: 0,
        };
        let cloud = Arc::new(layout_cloud(&t, first_dir(&t), &options));
        let mut a = Animation::new();
        a.retarget(boxes.clone(), 0.0, &MOVE);
        let old: Vec<_> = a.instances().to_vec();
        a.retarget(cloud.clone(), 9.0, &MOVE);
        let mut compared = 0;
        for (i, p) in cloud.points.iter().enumerate() {
            if let Some(k) = boxes.points.iter().position(|q| q.key == p.key) {
                let (from, to) = (a.instances()[i].from, old[k].to);
                assert!((0..3).all(|i| (from[i] - to[i]).abs() < 1e-4));
                compared += 1;
            }
        }
        assert_eq!(compared, 40);
        assert!(a.boxes().iter().all(|b| b.to_brightness == 0.0));
    }

    #[test]
    fn points_arrive_although_scenes_keep_coming() {
        let t = tree();
        let s = scene(&t, Tree::ROOT, 1000);
        for rising in [false, true] {
            let during_scan = Motion {
                duration: 1.0,
                spread: 1.0,
                rising,
                source: Some(Disc {
                    upright: false,
                    height: 0.5,
                    inner: 0.2,
                    outer: 0.4,
                }),
            };
            let mut a = Animation::new();
            for step in 0..5 {
                a.retarget(s.clone(), f64::from(step), &during_scan);
            }
            for (i, p) in s.points.iter().enumerate() {
                assert!(close(a.point_at(i, 5.0).0, p.pos, s.size * 0.01));
            }
        }
    }

    #[test]
    fn rising_points_fill_from_below() {
        let t = tree();
        let mut a = Animation::new();
        let rising = Motion {
            rising: true,
            spread: 1.0,
            ..MOVE
        };
        a.retarget(scene(&t, Tree::ROOT, 1000), 0.0, &rising);
        for p in a.instances() {
            let expected = (p.to[1] + 0.5) * 0.8;
            assert!((expected..expected + 0.21).contains(&p.delay));
        }
    }

    #[test]
    fn points_do_not_stop_at_every_new_scene() {
        let t = tree();
        let root = scene(&t, Tree::ROOT, 1000);
        let inner = scene(&t, first_dir(&t), 1000);
        let together = Motion {
            spread: 0.0,
            ..MOVE
        };
        let mut a = Animation::new();
        a.retarget(root.clone(), 0.0, &together);
        a.retarget(inner, 2.0, &together);
        let speed = |a: &Animation, i: usize, now: f64| {
            let (p, q) = (a.point_at(i, now - 0.005).0, a.point_at(i, now + 0.005).0);
            (0..3).map(|k| (q[k] - p[k]).powi(2)).sum::<f64>().sqrt()
        };
        let index = |a: &Animation, key| {
            let scene = a.scene().unwrap();
            scene.points.iter().position(|p| p.key == key).unwrap()
        };
        let fastest = (0..a.scene().unwrap().points.len())
            .max_by(|&i, &k| speed(&a, i, 2.5).total_cmp(&speed(&a, k, 2.5)))
            .unwrap();
        let key = a.scene().unwrap().points[fastest].key;
        let before = speed(&a, fastest, 2.49);
        a.retarget(
            root,
            2.5,
            &Motion {
                source: MOVE.source,
                ..together
            },
        );
        let after = speed(&a, index(&a, key), 2.51);
        assert!(
            before > 0.0 && (after / before - 1.0).abs() < 0.35,
            "{before} {after}"
        );
    }

    #[test]
    fn vanished_point_flies_home() {
        let t = tree();
        let all = scene(&t, Tree::ROOT, 1000);
        let few = scene(&t, Tree::ROOT, 6);
        let mut a = Animation::new();
        a.retarget(all.clone(), 0.0, &MOVE);
        a.retarget(few.clone(), 3.0, &MOVE);
        // The vanished points follow after those of the scene.
        assert_eq!(
            a.instances().len(),
            all.points.len()
                + few
                    .points
                    .iter()
                    .filter(|p| { !all.points.iter().any(|q| q.key == p.key) })
                    .count()
        );
        let last = a.instances().len() - 1;
        let (pos, radius) = a.point_at(last, 5.0);
        assert_eq!(radius, 0.0);
        let homes: Vec<_> = few
            .points
            .iter()
            .filter(|p| matches!(p.key, PointKey::Rest(_)))
            .collect();
        assert!(homes.iter().any(|p| close(p.pos, pos, 1e-3)));
    }

    #[test]
    fn new_points_start_on_the_disc_while_scanning() {
        let t = tree();
        let mut a = Animation::new();
        let motion = Motion {
            source: Some(Disc {
                upright: false,
                height: 0.5,
                inner: 0.2,
                outer: 0.4,
            }),
            ..MOVE
        };
        let s = scene(&t, Tree::ROOT, 1000);
        a.retarget(s, 0.0, &motion);
        for i in 0..a.instances().len() {
            let p = a.instances()[i].from;
            assert!((p[1] - 0.5).abs() < 0.1);
            assert!((0.19..=0.41).contains(&p[0].hypot(p[2])));
        }
    }

    #[test]
    fn small_boxes_are_drawn_faintly() {
        assert!(brightness(2, false, 0.002) < 0.01);
        assert!(brightness(2, false, 0.1) > 0.3);
        assert!(brightness(1, false, 0.002) > 0.2);
        assert_eq!(brightness(0, true, 0.5), 0.75);
    }

    #[test]
    fn deep_zoom_keeps_precision() {
        let t = tree();
        let mut s = (*scene(&t, first_dir(&t), 1000)).clone();
        // The same scene, a billion times smaller and far from the origin.
        let shrink = |v: &mut [f64; 3], offset: f64| *v = v.map(|x| x * 1e-9 + offset);
        for b in &mut s.boxes {
            shrink(&mut b.center, 40.0);
            shrink(&mut b.half, 0.0);
        }
        shrink(&mut s.center, 40.0);
        s.size *= 1e-9;
        for p in &mut s.points {
            shrink(&mut p.pos, 40.0);
        }
        let mut a = Animation::new();
        a.retarget(Arc::new(s.clone()), 0.0, &MOVE);
        let b = s.boxes.iter().find(|b| b.dir == s.focus).unwrap();
        for (i, p) in s.points.iter().enumerate().filter(|(_, p)| !p.dimmed) {
            assert!(close(a.point_at(i, 9.0).0, p.pos, b.half[0] * 1e-4));
        }
    }

    #[test]
    #[ignore = "measurement"]
    fn retarget_speed() {
        let mut t = Tree::new(std::path::Path::new(r"\\?\C:\"));
        let mut b = DirBatch::new();
        for i in 0..1000 {
            let name: Vec<u16> = format!("d{i}").encode_utf16().collect();
            b.push(&name, EntryKind::Dir, 0, 0, 0);
        }
        t.insert(Tree::ROOT, &b);
        for dir in t.children(Tree::ROOT).collect::<Vec<_>>() {
            let mut b = DirBatch::new();
            for i in 0..150u64 {
                let name: Vec<u16> = format!("{i}.rs").encode_utf16().collect();
                b.push(&name, EntryKind::File, 1000 + i, 1000 + i, 0);
            }
            t.insert(dir, &b);
        }
        let scenes = [
            scene(&t, Tree::ROOT, 100_000),
            scene(&t, Tree::ROOT, 50_000),
        ];
        let mut a = Animation::new();
        for i in 0..6 {
            let next = scenes[i % 2].clone();
            let started = std::time::Instant::now();
            a.retarget(next, i as f64, &MOVE);
            eprintln!("{} points: {:?}", a.instances().len(), started.elapsed());
        }
    }
}
