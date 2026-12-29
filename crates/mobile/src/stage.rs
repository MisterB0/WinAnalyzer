//! The picture on the screen: moves points from one scene to the next and projects them.

use std::collections::{HashMap, HashSet};

use winanalyzer_core::{FileType, LabelText, NodeId, PointKey, Scene, View};

use crate::{MAX_LABELS, MAX_LINES, MAX_POINTS};

type Vec3 = [f64; 3];

/// Seconds from one arrangement to the next.
const DURATION: f64 = 0.9;
const FOV: f64 = 0.6;
/// Middle and radius of the ball in the image that the app draws for each point.
pub const BALL_MIDDLE: f32 = 16.0;
pub const BALL_RADIUS: f32 = 15.0;
/// How far from a point, in logical pixels, a finger may be.
const REACH: f32 = 24.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub width: f32,
    pub height: f32,
    /// Seconds since the last frame.
    pub seconds: f32,
    /// Movement of one finger.
    pub turn_x: f32,
    pub turn_y: f32,
    /// Movement of two fingers, and the point between them.
    pub pan_x: f32,
    pub pan_y: f32,
    pub zoom: f32,
    pub focal_x: f32,
    pub focal_y: f32,
    /// File type to emphasize, or 8 for all.
    pub highlight: i32,
    /// 1 to jump to the new picture, for people who have turned off animations.
    pub still: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Output {
    pub points: i32,
    /// Lines of the opened folder and its direct subfolders come first.
    pub bright_lines: i32,
    pub lines: i32,
    pub labels: i32,
    /// 1 as long as something moves on its own.
    pub moving: i32,
    /// Which scene this is.
    pub version: i32,
}

pub struct Buffers<'a> {
    /// Scale, 0, left and top of the image of a ball for each point, farthest first.
    pub transforms: &'a mut [f32],
    pub colors: &'a mut [i32],
    pub lines: &'a mut [f32],
    /// Not a number for those behind the camera.
    pub labels: &'a mut [f32],
}

struct Point {
    key: u64,
    hit: Hit,
    file_type: FileType,
    dimmed: bool,
    from: (Vec3, f64),
    to: (Vec3, f64),
    delay: f64,
}

struct Frame {
    dir: NodeId,
    bright: bool,
    from: (Vec3, Vec3),
    to: (Vec3, Vec3),
}

/// What is under a finger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    File(NodeId),
    /// Small files that share a point stand for their folder.
    Folder(NodeId),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Pose {
    target: Vec3,
    /// Half of the visible height at the target.
    span: f64,
    yaw: f64,
    pitch: f64,
}

impl Pose {
    fn axes(&self) -> [Vec3; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [
            [cy, 0.0, -sy],
            [-sy * sp, cp, -cy * sp],
            [-sy * cp, -sp, -cy * cp],
        ]
    }
}

pub struct Stage {
    points: Vec<Point>,
    frames: Vec<Frame>,
    labels: Vec<Vec3>,
    time: f64,
    pose: Pose,
    goal: Pose,
    /// Corners of the picture, to fit it into the screen once its size is known.
    fit: Option<Vec<Vec3>>,
    selected: HashSet<NodeId>,
    version: i32,
    /// Position, radius and index of the points as they were drawn last.
    drawn: Vec<(f32, f32, f32, u32)>,
    order: Vec<(f32, u32)>,
}

impl Default for Stage {
    fn default() -> Self {
        let pose = Pose {
            target: [0.0; 3],
            span: 60.0,
            yaw: 0.0,
            pitch: 0.5,
        };
        Stage {
            points: Vec::new(),
            frames: Vec::new(),
            labels: Vec::new(),
            time: DURATION,
            pose,
            goal: pose,
            fit: None,
            selected: HashSet::new(),
            version: 0,
            drawn: Vec::new(),
            order: Vec::new(),
        }
    }
}

fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn mix(a: Vec3, b: Vec3, t: f64) -> Vec3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

fn ease(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

impl Stage {
    /// Replaces the picture. `key` names a file in a way that stays the same between scenes.
    /// `turn` is false while a scan adds to the same picture: the view stays as the user left it.
    pub fn set(&mut self, scene: &Scene, key: impl Fn(PointKey) -> u64, turn: bool) {
        let now = self.time;
        let old: HashMap<u64, (Vec3, f64)> =
            self.points.iter().map(|p| (p.key, place(p, now))).collect();
        let old_frames: HashMap<NodeId, (Vec3, Vec3)> = self
            .frames
            .iter()
            .map(|f| (f.dir, frame_at(f, now)))
            .collect();

        let shift = closer(scene);
        // Few files deserve larger points.
        let grow = if scene.view == View::Cloud { 1.5 } else { 1.0 };
        self.points = scene
            .points
            .iter()
            .take(MAX_POINTS)
            .enumerate()
            .map(|(i, p)| {
                let key = key(p.key);
                let mut pos = p.pos;
                pos[0] += shift[p.file_type as usize];
                Point {
                    key,
                    hit: match p.key {
                        PointKey::File(id) => Hit::File(id),
                        PointKey::Rest(id) => Hit::Folder(id),
                    },
                    file_type: p.file_type,
                    dimmed: p.dimmed,
                    // New points grow where they belong.
                    from: old.get(&key).copied().unwrap_or((pos, 0.0)),
                    to: (pos, p.radius * grow),
                    delay: 0.25 * (i % 97) as f64 / 97.0,
                }
            })
            .collect();

        let shown = scene.view == View::Boxes;
        let mut frames: Vec<Frame> = scene
            .boxes
            .iter()
            .filter(|_| shown)
            .map(|b| Frame {
                dir: b.dir,
                bright: b.dir == scene.focus || b.parent == Some(scene.focus),
                from: *old_frames.get(&b.dir).unwrap_or(&(b.center, [0.0; 3])),
                to: (b.center, b.half),
            })
            .collect();
        frames.sort_by_key(|f| !f.bright);
        self.frames = frames;
        self.labels = label_places(scene).map(|(_, _, pos)| pos).collect();
        self.time = 0.0;
        self.version += 1;

        if turn {
            // The side from which each view explains itself.
            (self.goal.yaw, self.goal.pitch) = match scene.view {
                View::Boxes => (0.5, 0.8),
                View::Cloud => (0.3, 0.22),
                View::Tree => (0.4, 0.12),
            };
            self.fit = Some(corners(scene));
        }
    }

    pub fn select(&mut self, ids: HashSet<NodeId>) {
        self.selected = ids;
    }

    pub fn frame(&mut self, input: &Input, out: Buffers) -> Output {
        if !(input.width > 0.0 && input.height > 0.0) {
            return Output {
                version: self.version,
                ..Output::default()
            };
        }
        let seconds = f64::from(input.seconds).clamp(0.0, 0.1);
        self.time = if input.still != 0 {
            DURATION
        } else {
            (self.time + seconds).min(DURATION)
        };
        let size = [f64::from(input.width), f64::from(input.height)];
        let gliding = self.move_camera(input, size, seconds);

        let axes = self.pose.axes();
        let distance = self.pose.span / (FOV / 2.0).tan();
        let zoom = size[1] / 2.0 / (FOV / 2.0).tan();
        let target = self.pose.target;
        let project = |p: Vec3| -> Option<(f64, f64, f64, f64)> {
            let offset = std::array::from_fn(|i| p[i] - target[i]);
            let depth = dot(offset, axes[2]) + distance;
            (depth > distance * 0.02).then(|| {
                let scale = zoom / depth;
                (
                    size[0] / 2.0 + dot(offset, axes[0]) * scale,
                    size[1] / 2.0 - dot(offset, axes[1]) * scale,
                    depth,
                    scale,
                )
            })
        };

        self.drawn.clear();
        self.order.clear();
        for (i, p) in self.points.iter().enumerate() {
            let (pos, radius) = place(p, self.time);
            let Some((x, y, depth, scale)) = project(pos) else {
                continue;
            };
            let radius = (radius * scale).clamp(0.9, 15.0);
            let outside = |v: f64, size: f64| v < -radius || v > size + radius;
            if outside(x, size[0]) || outside(y, size[1]) {
                continue;
            }
            self.order.push((depth as f32, self.drawn.len() as u32));
            self.drawn
                .push((x as f32, y as f32, radius as f32, i as u32));
        }
        // Without a depth buffer, what is in front has to be drawn last.
        self.order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        for (slot, &(_, drawn)) in self.order.iter().enumerate() {
            let (x, y, radius, index) = self.drawn[drawn as usize];
            let p = &self.points[index as usize];
            let selected = matches!(p.hit, Hit::File(id) if self.selected.contains(&id));
            let radius = if selected { radius.max(5.0) } else { radius };
            let scale = radius / BALL_RADIUS;
            let (left, top) = (x - scale * BALL_MIDDLE, y - scale * BALL_MIDDLE);
            out.transforms[4 * slot..4 * slot + 4].copy_from_slice(&[scale, 0.0, left, top]);
            let other_type = (0..FileType::COUNT as i32).contains(&input.highlight)
                && p.file_type as i32 != input.highlight;
            out.colors[slot] = color(p.file_type, p.dimmed || other_type, selected);
        }

        let (mut lines, mut bright_lines) = (0, 0);
        for f in &self.frames {
            let (center, half) = frame_at(f, self.time);
            let corner = |n: usize| {
                let p = std::array::from_fn(|i| {
                    center[i] + if n >> i & 1 == 1 { half[i] } else { -half[i] }
                });
                project(p)
            };
            let corners: [_; 8] = std::array::from_fn(corner);
            for (a, axis) in (0..8).flat_map(|a| (0..3).map(move |axis| (a, axis))) {
                let b = a | 1 << axis;
                if let (true, Some(a), Some(b), true) =
                    (a != b, corners[a], corners[b], lines < MAX_LINES)
                {
                    let ends = [a.0 as f32, a.1 as f32, b.0 as f32, b.1 as f32];
                    out.lines[4 * lines..4 * lines + 4].copy_from_slice(&ends);
                    lines += 1;
                }
            }
            if f.bright {
                bright_lines = lines;
            }
        }

        for (i, &pos) in self.labels.iter().enumerate() {
            let (x, y) = project(pos).map_or((f64::NAN, f64::NAN), |p| (p.0, p.1));
            out.labels[2 * i..2 * i + 2].copy_from_slice(&[x as f32, y as f32]);
        }
        Output {
            points: self.order.len() as i32,
            bright_lines: bright_lines as i32,
            lines: lines as i32,
            labels: self.labels.len() as i32,
            moving: i32::from(gliding || self.time < DURATION),
            version: self.version,
        }
    }

    /// Follows the fingers at once, and glides to a new picture. Returns whether it still moves.
    fn move_camera(&mut self, input: &Input, size: [f64; 2], seconds: f64) -> bool {
        if let Some(corners) = self.fit.take() {
            fit(&mut self.goal, &corners, size);
            if self.version <= 1 || input.still != 0 {
                self.pose = self.goal;
            }
        }
        let share = 1.0 - (-seconds * 8.0).exp();
        let goal = self.goal;
        let pose = &mut self.pose;
        pose.target = mix(pose.target, goal.target, share);
        pose.span *= (goal.span / pose.span).powf(share);
        pose.yaw += (goal.yaw - pose.yaw) * share;
        pose.pitch += (goal.pitch - pose.pitch) * share;

        let pixels = |v: f32| f64::from(v);
        let zoom = if input.zoom > 0.0 {
            f64::from(input.zoom).clamp(0.2, 5.0)
        } else {
            1.0
        };
        let [right, up, _] = self.pose.axes();
        for pose in [&mut self.pose, &mut self.goal] {
            pose.yaw -= pixels(input.turn_x) * 0.008;
            pose.pitch = (pose.pitch + pixels(input.turn_y) * 0.008).clamp(-0.4, 1.5);
            // The place between the fingers stays between the fingers.
            let unit = 2.0 * pose.span / size[1];
            let from = [
                pixels(input.focal_x) - size[0] / 2.0,
                size[1] / 2.0 - pixels(input.focal_y),
            ];
            let after = unit / zoom;
            let shift = [
                from[0] * (unit - after) - pixels(input.pan_x) * after,
                from[1] * (unit - after) + pixels(input.pan_y) * after,
            ];
            if zoom != 1.0 || input.pan_x != 0.0 || input.pan_y != 0.0 {
                for (i, target) in pose.target.iter_mut().enumerate() {
                    *target += right[i] * shift[0] + up[i] * shift[1];
                }
            }
            pose.span = (pose.span / zoom).clamp(1e-4, 400.0);
        }
        let (pose, goal) = (&self.pose, &self.goal);
        let arrived = (0..3).all(|i| (goal.target[i] - pose.target[i]).abs() < goal.span * 1e-3)
            && (goal.span / pose.span).ln().abs() < 1e-3
            && (goal.yaw - pose.yaw).abs() < 1e-3
            && (goal.pitch - pose.pitch).abs() < 1e-3;
        !arrived
    }

    /// What was drawn closest to a place on the screen, within reach of a finger.
    pub fn pick(&self, x: f32, y: f32) -> Option<Hit> {
        self.drawn
            .iter()
            .map(|&(px, py, radius, i)| ((px - x).hypot(py - y) - radius, i))
            .filter(|&(distance, i)| distance <= REACH && !self.points[i as usize].dimmed)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| self.points[i as usize].hit)
    }
}

/// How far the clusters of the cloud move towards the middle: phones are narrower than desks.
fn closer(scene: &Scene) -> [f64; FileType::COUNT] {
    let mut shift = [0.0; FileType::COUNT];
    for label in &scene.labels {
        if let LabelText::Type(t) = label.text {
            shift[t as usize] = -0.4 * label.pos[0];
        }
    }
    if scene.view == View::Cloud {
        shift
    } else {
        [0.0; FileType::COUNT]
    }
}

/// Text, size and place of everything that is named in the picture.
pub fn label_places(scene: &Scene) -> impl Iterator<Item = (LabelText, u64, Vec3)> + '_ {
    let folders = scene.boxes.iter().filter_map(|b| {
        let name = b.label.clone()?;
        let top = [b.center[0], b.center[1] + b.half[1], b.center[2]];
        Some((LabelText::Folder(b.dir, name), b.bytes, top))
    });
    let shift = closer(scene);
    let others = scene.labels.iter().map(move |l| {
        let mut pos = l.pos;
        match l.text {
            LabelText::Type(t) => pos[0] += shift[t as usize],
            LabelText::New | LabelText::Old => pos[1] *= 0.8,
            LabelText::Folder(..) => {}
        }
        (l.text.clone(), l.bytes, pos)
    });
    let mut all: Vec<_> = folders.chain(others).collect();
    // Where names would overlap, the first one is shown.
    all.sort_by_key(|(_, bytes, _)| std::cmp::Reverse(*bytes));
    all.truncate(MAX_LABELS);
    all.into_iter()
}

fn progress(time: f64, delay: f64) -> f64 {
    ((time - delay) / (DURATION - 0.25)).clamp(0.0, 1.0)
}

fn place(p: &Point, time: f64) -> (Vec3, f64) {
    let t = ease(progress(time, p.delay));
    (mix(p.from.0, p.to.0, t), p.from.1 + (p.to.1 - p.from.1) * t)
}

fn frame_at(f: &Frame, time: f64) -> (Vec3, Vec3) {
    let t = ease(progress(time, 0.0));
    (mix(f.from.0, f.to.0, t), mix(f.from.1, f.to.1, t))
}

fn corners(scene: &Scene) -> Vec<Vec3> {
    if scene.view == View::Boxes
        && let Some(b) = scene.boxes.iter().find(|b| b.dir == scene.focus)
    {
        return (0..8usize)
            .map(|n| {
                std::array::from_fn(|i| {
                    b.center[i]
                        + if n >> i & 1 == 1 {
                            b.half[i]
                        } else {
                            -b.half[i]
                        }
                })
            })
            .collect();
    }
    let shift = closer(scene);
    let points = scene.points.iter().filter(|p| !p.dimmed).map(|p| {
        let mut pos = p.pos;
        pos[0] += shift[p.file_type as usize];
        pos
    });
    points.chain(label_places(scene).map(|l| l.2)).collect()
}

fn fit(goal: &mut Pose, corners: &[Vec3], size: [f64; 2]) {
    let [right, up, forward] = goal.axes();
    let range = |axis: Vec3| {
        corners
            .iter()
            .map(|&c| dot(c, axis))
            .fold((f64::MAX, f64::MIN), |r, v| (r.0.min(v), r.1.max(v)))
    };
    let (x, y, z) = (range(right), range(up), range(forward));
    if corners.is_empty() {
        return;
    }
    let middle = [(x.0 + x.1) / 2.0, (y.0 + y.1) / 2.0, (z.0 + z.1) / 2.0];
    goal.target =
        std::array::from_fn(|i| right[i] * middle[0] + up[i] * middle[1] + forward[i] * middle[2]);
    // From how far away each corner is inside the screen, with a little room at the edge.
    let slope = (FOV / 2.0).tan() * 0.92;
    let distance = corners
        .iter()
        .map(|&c| {
            let offset = std::array::from_fn(|i| c[i] - goal.target[i]);
            let across = dot(offset, right).abs() * size[1] / size[0];
            across.max(dot(offset, up).abs()) / slope - dot(offset, forward)
        })
        .fold(1e-3, f64::max);
    goal.span = distance * (FOV / 2.0).tan();
}

fn color(file_type: FileType, dimmed: bool, selected: bool) -> i32 {
    let rgb: [u8; 3] = if selected {
        [0xff; 3]
    } else {
        // The same as in the Windows app.
        match file_type {
            FileType::Video => [0xf0, 0x44, 0x7a],
            FileType::Image => [0xff, 0xb3, 0x1a],
            FileType::Game => [0x4f, 0x7d, 0xff],
            FileType::Code => [0x1f, 0xc7, 0xa4],
            FileType::Document => [0xb5, 0x6c, 0xf0],
            FileType::Audio => [0xff, 0x7a, 0x3d],
            FileType::Archive => [0xc9, 0xe0, 0x4a],
            FileType::Other => [0xa3, 0xb1, 0xbb],
        }
    };
    let rgb = rgb.map(|c| {
        if dimmed && !selected {
            (f32::from(c) * 0.25) as u8
        } else {
            c
        }
    });
    i32::from_be_bytes([0xff, rgb[0], rgb[1], rgb[2]])
}
