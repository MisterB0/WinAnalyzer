//! Leaves out what the camera cannot see.
//!
//! Points come sorted by place, so neighbours in the list are neighbours in the scene. Blocks of
//! them can be judged at once: only blocks in view are drawn, and only blocks under the pointer
//! are searched for the point the user means.

use std::ops::Range;

use crate::anim::PointInstance;

const BLOCK: usize = 256;

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: [f32; 3],
    max: [f32; 3],
}

#[derive(Clone, Debug)]
struct Block {
    points: Range<u32>,
    /// Contains the points at all times.
    moving: Bounds,
    /// Contains them once they have arrived. `None` if they vanish.
    settled: Option<Bounds>,
}

#[derive(Clone, Debug, Default)]
pub struct Blocks(Vec<Block>);

/// Part of the canvas from -1 to 1, with y pointing up.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

impl Bounds {
    const EMPTY: Bounds = Bounds {
        min: [f32::INFINITY; 3],
        max: [f32::NEG_INFINITY; 3],
    };

    fn include(&mut self, point: [f32; 3], margin: f32) {
        for ((min, max), at) in self.min.iter_mut().zip(&mut self.max).zip(point) {
            *min = min.min(at - margin);
            *max = max.max(at + margin);
        }
    }

    /// May say yes for boxes just outside, but never no for something visible.
    fn is_in(&self, matrix: &[[f32; 4]; 4], window: &Window) -> bool {
        // How many corners are beyond each of the planes around the visible space.
        let mut beyond = [0; 5];
        for corner in 0..8 {
            let p: [f32; 3] = std::array::from_fn(|i| {
                if corner >> i & 1 == 1 {
                    self.max[i]
                } else {
                    self.min[i]
                }
            });
            let clip: [f32; 4] = std::array::from_fn(|row| {
                (0..3).map(|i| matrix[i][row] * p[i]).sum::<f32>() + matrix[3][row]
            });
            let [x, y, z, w] = clip;
            for (count, outside) in beyond.iter_mut().zip([
                x < window.min[0] * w,
                x > window.max[0] * w,
                y < window.min[1] * w,
                y > window.max[1] * w,
                z < 0.0,
            ]) {
                *count += usize::from(outside);
            }
        }
        beyond.iter().all(|&count| count < 8)
    }
}

impl Blocks {
    /// The points from `leaving` on are about to vanish.
    pub fn new(points: &[PointInstance], leaving: usize, duration: f32) -> Blocks {
        let block = |points: &[PointInstance], start: usize, stays: bool| {
            let (mut moving, mut settled) = (Bounds::EMPTY, Bounds::EMPTY);
            for p in points {
                let detour = p.detour(duration);
                moving.include(p.from, detour);
                moving.include(p.to, detour);
                settled.include(p.to, 0.0);
            }
            Block {
                points: start as u32..(start + points.len()) as u32,
                moving,
                settled: stays.then_some(settled),
            }
        };
        let (staying, vanishing) = points.split_at(leaving);
        let mut blocks = Vec::with_capacity(points.len() / BLOCK + 2);
        for (i, part) in staying.chunks(BLOCK).enumerate() {
            blocks.push(block(part, i * BLOCK, true));
        }
        for (i, part) in vanishing.chunks(BLOCK).enumerate() {
            blocks.push(block(part, leaving + i * BLOCK, false));
        }
        Blocks(blocks)
    }

    /// Ranges of points that may appear within `window`.
    pub fn within(
        &self,
        matrix: &[[f32; 4]; 4],
        window: &Window,
        is_moving: bool,
    ) -> Vec<Range<u32>> {
        let mut ranges: Vec<Range<u32>> = Vec::new();
        for block in &self.0 {
            let bounds = if is_moving {
                Some(&block.moving)
            } else {
                block.settled.as_ref()
            };
            if !bounds.is_some_and(|b| b.is_in(matrix, window)) {
                continue;
            }
            match ranges.last_mut() {
                Some(last) if last.end == block.points.start => last.end = block.points.end,
                _ => ranges.push(block.points.clone()),
            }
        }
        ranges
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Pose};

    /// A grid of 40 x 40 x 10 points, sorted by place.
    fn grid() -> Vec<PointInstance> {
        let mut points = Vec::new();
        for i in 0..16_000 {
            let at = [i / 400, i / 10 % 40, i % 10].map(|v| v as f32 / 40.0 - 0.5);
            points.push(PointInstance {
                from: at,
                to: at,
                ..bytemuck::Zeroable::zeroed()
            });
        }
        points.sort_by_key(|p| p.to.map(|v| ((v + 0.5) * 5.0) as i32));
        points
    }

    fn count(ranges: &[Range<u32>]) -> usize {
        ranges.iter().map(|r| r.len()).sum()
    }

    #[test]
    fn nothing_visible_is_left_out() {
        let points = grid();
        let blocks = Blocks::new(&points, points.len(), 1.0);
        let mut drawn = Vec::new();
        for pose in [Pose::SOLID, Pose::FLAT] {
            for (span, target) in [(1.5, [0.0; 3]), (0.1, [0.3, 0.2, -0.4]), (0.02, [0.5; 3])] {
                let mut camera = Camera::new(Pose {
                    span,
                    target,
                    ..pose
                });
                camera.size = [800.0, 600.0];
                let matrix = camera.matrix([0.0; 3], 1.0);
                let all = Window {
                    min: [-1.0; 2],
                    max: [1.0; 2],
                };
                let ranges = blocks.within(&matrix, &all, false);
                for (i, p) in points.iter().enumerate() {
                    let seen = camera.project(p.to.map(f64::from)).is_some_and(|at| {
                        (0.0..800.0).contains(&at.x) && (0.0..600.0).contains(&at.y)
                    });
                    assert!(!seen || ranges.iter().any(|r| r.contains(&(i as u32))));
                }
                drawn.push(count(&ranges));
            }
        }
        // The flat camera sees all of it from afar, and only a small part from close up.
        assert_eq!(drawn[3], points.len());
        assert!(drawn[4] < points.len() / 2, "{drawn:?}");
    }

    #[test]
    fn vanishing_points_are_dropped_once_settled() {
        let points = grid();
        let blocks = Blocks::new(&points, 1000, 1.0);
        let mut camera = Camera::new(Pose {
            span: 2.0,
            ..Pose::SOLID
        });
        camera.size = [800.0, 600.0];
        let matrix = camera.matrix([0.0; 3], 1.0);
        let all = Window {
            min: [-1.0; 2],
            max: [1.0; 2],
        };
        assert_eq!(count(&blocks.within(&matrix, &all, true)), 16_000);
        assert_eq!(count(&blocks.within(&matrix, &all, false)), 1000);
    }
}
