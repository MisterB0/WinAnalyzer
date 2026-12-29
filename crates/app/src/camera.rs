//! Orbiting camera with smooth motion. Works in `f64` so that deep zooming stays exact.

use std::f64::consts::{FRAC_PI_2, TAU};

pub type Vec3 = [f64; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub target: Vec3,
    /// Half of the visible height at the target.
    pub span: f64,
    pub yaw: f64,
    pub pitch: f64,
    /// Vertical field of view. Close to zero, the picture becomes flat.
    pub fov: f64,
}

impl Pose {
    pub const SOLID: Pose = Pose {
        target: [0.0; 3],
        span: 60.0,
        yaw: 0.5,
        pitch: 0.72,
        fov: 0.66,
    };
    /// Straight from above and almost without perspective.
    pub const FLAT: Pose = Pose {
        yaw: 0.0,
        pitch: FRAC_PI_2,
        fov: 0.03,
        ..Pose::SOLID
    };

    /// Right, up and forward.
    fn axes(&self) -> [Vec3; 3] {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        [
            [cos_yaw, 0.0, -sin_yaw],
            [-sin_yaw * sin_pitch, cos_pitch, -cos_yaw * sin_pitch],
            [-sin_yaw * cos_pitch, -sin_pitch, -cos_yaw * cos_pitch],
        ]
    }

    fn distance(&self) -> f64 {
        self.span / (self.fov / 2.0).tan()
    }

    fn rebased(self, from: (Vec3, f64), to: (Vec3, f64)) -> Pose {
        let ratio = to.1 / from.1;
        Pose {
            target: std::array::from_fn(|i| to.0[i] + (self.target[i] - from.0[i]) * ratio),
            span: self.span * ratio,
            ..self
        }
    }
}

pub fn dot(a: Vec3, b: Vec3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// A world position on screen.
#[derive(Clone, Copy, Debug)]
pub struct Projected {
    pub x: f64,
    pub y: f64,
    pub depth: f64,
    /// Pixels per world unit at this depth.
    pub scale: f64,
}

pub struct Camera {
    pub pose: Pose,
    pub goal: Pose,
    /// Width and height of the canvas. Any unit, `Projected` uses the same.
    pub size: [f64; 2],
}

impl Camera {
    pub fn new(pose: Pose) -> Camera {
        Camera {
            pose,
            goal: pose,
            size: [1.0, 1.0],
        }
    }

    /// Moves towards the goal. Returns `false` once it has arrived.
    pub fn advance(&mut self, seconds: f64) -> bool {
        let share = 1.0 - (-seconds * 10.0).exp();
        let (pose, goal) = (&mut self.pose, &self.goal);
        for i in 0..3 {
            pose.target[i] += (goal.target[i] - pose.target[i]) * share;
        }
        // Equal steps in ratio make zooming feel even at any depth.
        pose.span *= (goal.span / pose.span).powf(share);
        pose.yaw += (goal.yaw - pose.yaw) * share;
        pose.pitch += (goal.pitch - pose.pitch) * share;
        pose.fov += (goal.fov - pose.fov) * share;

        let arrived = (0..3).all(|i| (goal.target[i] - pose.target[i]).abs() < goal.span * 1e-4)
            && (goal.span / pose.span).ln().abs() < 1e-4
            && (goal.yaw - pose.yaw).abs() < 1e-4
            && (goal.pitch - pose.pitch).abs() < 1e-4
            && (goal.fov - pose.fov).abs() < 1e-5;
        if arrived {
            self.pose = self.goal;
        }
        !arrived
    }

    pub fn project(&self, p: Vec3) -> Option<Projected> {
        let [right, up, forward] = self.pose.axes();
        let offset = std::array::from_fn(|i| p[i] - self.pose.target[i]);
        let distance = self.pose.distance();
        let depth = dot(offset, forward) + distance;
        if depth < distance * NEAR {
            return None;
        }
        let scale = self.size[1] / 2.0 / (self.pose.fov / 2.0).tan() / depth;
        Some(Projected {
            x: self.size[0] / 2.0 + dot(offset, right) * scale,
            y: self.size[1] / 2.0 - dot(offset, up) * scale,
            depth,
            scale,
        })
    }

    /// Clip space matrix, by columns, for points given as `(world - origin) / scale`.
    pub fn matrix(&self, origin: Vec3, scale: f64) -> [[f32; 4]; 4] {
        let [right, up, forward] = self.pose.axes();
        let tan = (self.pose.fov / 2.0).tan();
        let distance = self.pose.distance() / scale;
        let offset = std::array::from_fn(|i| (origin[i] - self.pose.target[i]) / scale);
        let x = self.size[1] / self.size[0] / tan;
        let y = 1.0 / tan;
        let column = |v: Vec3, w: f64| {
            let depth = dot(v, forward) + w * distance;
            // There is no far plane: depth approaches 1 at infinity.
            [
                (dot(v, right) * x) as f32,
                (dot(v, up) * y) as f32,
                (depth - w * distance * NEAR) as f32,
                depth as f32,
            ]
        };
        [
            column([1.0, 0.0, 0.0], 0.0),
            column([0.0, 1.0, 0.0], 0.0),
            column([0.0, 0.0, 1.0], 0.0),
            column(offset, 1.0),
        ]
    }

    pub fn rotate(&mut self, dx: f64, dy: f64) {
        // Without delay: the scene should stick to the pointer.
        for pose in [&mut self.pose, &mut self.goal] {
            pose.yaw -= dx * 0.006;
            pose.pitch = (pose.pitch + dy * 0.006).clamp(-0.3, 1.55);
        }
    }

    /// Moves the picture by the given distance on screen, without delay.
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let per_pixel = 2.0 * self.pose.span / self.size[1];
        let [right, up, _] = self.pose.axes();
        for i in 0..3 {
            let step = (up[i] * dy - right[i] * dx) * per_pixel;
            self.goal.target[i] += step;
            self.pose.target[i] += step;
        }
    }

    /// Zooms towards a place, which stays where it is on screen.
    pub fn zoom_to(&mut self, factor: f64, spot: Vec3) {
        // Shrinking everything around a point does not change where that point appears.
        for (target, spot) in self.goal.target.iter_mut().zip(spot) {
            *target = spot + (*target - spot) * factor;
        }
        self.goal.span *= factor;
    }

    /// The place under the pointer, on a plane through `anchor`.
    pub fn spot(&self, at: [f64; 2], anchor: Vec3, plane: Plane) -> Vec3 {
        let goal = &self.goal;
        let [right, up, forward] = goal.axes();
        let per_pixel = 2.0 * goal.span / self.size[1];
        let dx = (at[0] - self.size[0] / 2.0) * per_pixel;
        let dy = (self.size[1] / 2.0 - at[1]) * per_pixel;
        let beside: Vec3 = std::array::from_fn(|i| goal.target[i] + right[i] * dx + up[i] * dy);
        let distance = goal.distance();
        let eye: Vec3 = std::array::from_fn(|i| goal.target[i] - forward[i] * distance);
        let ray: Vec3 = std::array::from_fn(|i| beside[i] - eye[i]);
        let normal = match plane {
            Plane::Floor => [0.0, 1.0, 0.0],
            Plane::Facing => forward,
        };
        let steps = dot(std::array::from_fn(|i| anchor[i] - eye[i]), normal) / dot(ray, normal);
        let spot = std::array::from_fn(|i| eye[i] + ray[i] * steps);
        let offset: Vec3 = std::array::from_fn(|i| spot[i] - goal.target[i]);
        // Looking along the plane, the pointer meets it far away or never.
        if steps > 0.0 && dot(offset, offset).sqrt() < goal.span * 10.0 {
            spot
        } else {
            beside
        }
    }

    /// Keeps the picture while the world is replaced: what was around `from` is now around `to`.
    pub fn rebase(&mut self, from: (Vec3, f64), to: (Vec3, f64)) {
        self.pose = self.pose.rebased(from, to);
        self.goal = self.goal.rebased(from, to);
    }

    /// Like [`Camera::rebase`], but moves there smoothly.
    pub fn follow(&mut self, from: (Vec3, f64), to: (Vec3, f64)) {
        self.goal = self.goal.rebased(from, to);
    }

    /// Looks from the direction of `pose`, but keeps the place and the distance.
    pub fn turn_to(&mut self, pose: Pose) {
        // Take the short way around.
        let turns = ((self.goal.yaw - pose.yaw) / TAU).round() * TAU;
        self.pose.yaw -= turns;
        self.goal = Pose {
            target: self.goal.target,
            span: self.goal.span,
            ..pose
        };
    }

    /// Makes a box fill the canvas, leaving out margins at the top and bottom.
    pub fn frame(&mut self, center: Vec3, half: Vec3, top: f64, bottom: f64) {
        let [right, up, forward] = self.goal.axes();
        let extent = |axis: Vec3| (0..3).map(|i| (axis[i] * half[i]).abs()).sum::<f64>();
        // Parts closer to the camera look larger.
        let nearer = 1.0 + extent(forward) * (self.goal.fov / 2.0).tan() / extent(up).max(1e-300);
        let nearer = nearer.min(1.25);
        let (top, bottom) = (top / self.size[1], bottom / self.size[1]);
        let free = (1.0 - top - bottom).max(0.2);
        let by_height = extent(up) * nearer / free;
        let by_width = extent(right) * nearer * 1.05 * self.size[1] / self.size[0];
        self.goal.span = by_height.max(by_width).max(1e-12);
        self.goal.target =
            std::array::from_fn(|i| center[i] + up[i] * self.goal.span * (top - bottom));
    }
}

/// Where the pointer is looked up in depth.
#[derive(Clone, Copy, Debug)]
pub enum Plane {
    /// Horizontal, for scenes that lie flat.
    Floor,
    /// Facing the viewer.
    Facing,
}

/// Distance of the near plane, relative to the distance of the target.
const NEAR: f64 = 0.04;

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(pose: Pose) -> Camera {
        Camera {
            size: [800.0, 600.0],
            ..Camera::new(Pose {
                target: [3.0, 1.0, -2.0],
                span: 5.0,
                ..pose
            })
        }
    }

    #[test]
    fn matrix_agrees_with_project() {
        for pose in [Pose::SOLID, Pose::FLAT] {
            let c = camera(pose);
            let (origin, scale, p) = ([2.0, 0.0, -1.0], 0.5, [4.0, 2.0, -2.5]);
            let m = c.matrix(origin, scale);
            let q: [f64; 3] = std::array::from_fn(|i| (p[i] - origin[i]) / scale);
            let clip: [f64; 4] = std::array::from_fn(|r| {
                (0..3).map(|k| f64::from(m[k][r]) * q[k]).sum::<f64>() + f64::from(m[3][r])
            });
            let want = c.project(p).unwrap();
            assert!((400.0 * (1.0 + clip[0] / clip[3]) - want.x).abs() < 0.01);
            assert!((300.0 * (1.0 - clip[1] / clip[3]) - want.y).abs() < 0.01);
            assert!((0.0..1.0).contains(&(clip[2] / clip[3])));
        }
    }

    #[test]
    fn zoom_keeps_point_under_cursor() {
        for pose in [Pose::SOLID, Pose::FLAT] {
            let mut c = camera(pose);
            let p = [4.5, 0.0, -3.0];
            let before = c.project(p).unwrap();
            c.zoom_to(0.3, c.spot([before.x, before.y], [0.0; 3], Plane::Floor));
            c.pose = c.goal;
            let after = c.project(p).unwrap();
            assert!((before.x - after.x).abs() < 1e-6 && (before.y - after.y).abs() < 1e-6);
            assert!(after.scale > before.scale * 3.0);
        }
    }

    #[test]
    fn zooming_far_in_reaches_the_spot() {
        let p = [6.0, 0.0, 1.0];
        for (plane, anchor) in [(Plane::Floor, [0.0; 3]), (Plane::Facing, p)] {
            let mut c = camera(Pose::SOLID);
            for _ in 0..200 {
                c.pose = c.goal;
                let at = c.project(p).unwrap();
                c.zoom_to(0.9, c.spot([at.x, at.y], anchor, plane));
            }
            assert!(c.goal.span < 1e-8);
            assert!((0..3).all(|i| (c.goal.target[i] - p[i]).abs() < 1e-6));
        }
    }

    #[test]
    fn rebase_keeps_the_picture() {
        let mut c = camera(Pose::SOLID);
        let (from, to) = (([1.0, 2.0, 3.0], 4.0), ([-7.0, 0.0, 1.0], 0.001));
        let local = [0.3, -0.2, 0.1];
        let at = |b: (Vec3, f64)| std::array::from_fn(|i| b.0[i] + local[i] * b.1);
        let before = c.project(at(from)).unwrap();
        c.rebase(from, to);
        let after = c.project(at(to)).unwrap();
        assert!((before.x - after.x).abs() < 1e-6 && (before.y - after.y).abs() < 1e-6);
    }

    #[test]
    fn turning_takes_the_short_way() {
        let mut c = camera(Pose::SOLID);
        c.goal.yaw = 20.0;
        c.pose = c.goal;
        c.turn_to(Pose::SOLID);
        assert!((c.pose.yaw - c.goal.yaw).abs() < 3.2);
    }

    #[test]
    fn zoom_works_when_looking_along_the_plane() {
        for pitch in [-0.3, 0.0, 1e-9] {
            let mut c = camera(Pose {
                pitch,
                ..Pose::SOLID
            });
            c.goal.target[1] = 0.0;
            c.zoom_to(0.5, c.spot([700.0, 20.0], [0.0; 3], Plane::Floor));
            assert!(c.goal.target.iter().all(|v| v.abs() < 60.0), "{:?}", c.goal);
        }
    }

    #[test]
    fn frame_fits_box() {
        for pose in [Pose::SOLID, Pose::FLAT] {
            for half in [[50.0, 8.0, 34.0], [1.0, 8.0, 60.0], [1e-9, 1e-10, 2e-9]] {
                let mut c = camera(pose);
                let center = [1.0, 2.0, 3.0];
                c.frame(center, half, 120.0, 60.0);
                c.pose = c.goal;
                for i in 0..8 {
                    let corner = std::array::from_fn(|k| {
                        center[k] + if i >> k & 1 == 1 { half[k] } else { -half[k] }
                    });
                    let p = c.project(corner).unwrap();
                    assert!((0.0..=800.0).contains(&p.x), "{p:?}");
                    assert!((90.0..=560.0).contains(&p.y), "{p:?}");
                }
            }
        }
    }

    #[test]
    fn advance_arrives() {
        let mut c = camera(Pose::SOLID);
        c.goal = camera(Pose::FLAT).goal;
        c.goal.span = 1e-6;
        let steps = (0..1000).take_while(|_| c.advance(1.0 / 60.0)).count();
        assert!(steps < 200, "{steps}");
        assert_eq!(c.pose, c.goal);
    }
}
