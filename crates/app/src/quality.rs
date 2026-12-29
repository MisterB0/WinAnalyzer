//! Lowers the number of points when the computer cannot keep up.

/// What the point budget starts with.
pub const FULL: usize = 100_000;
pub const LEAST: usize = 20_000;
/// Frames that have to be seen before judging.
const FRAMES: usize = 40;
/// More than 28 frames per second are fine.
const TOO_SLOW: f64 = 0.036;

/// Watches how long frames take while something is moving.
pub struct Quality {
    budget: usize,
    frames: Vec<f64>,
    /// The user has decided.
    is_fixed: bool,
}

impl Quality {
    /// Finds out what the computer can handle, unless the number of points is given.
    pub fn new(points: Option<usize>) -> Quality {
        Quality {
            is_fixed: points.is_some(),
            budget: points.unwrap_or(FULL),
            frames: Vec::with_capacity(FRAMES),
        }
    }

    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Adds the duration of one frame in seconds. Returns `true` if the budget was lowered.
    ///
    /// The median decides, so single hiccups do not matter.
    pub fn frame(&mut self, seconds: f64) -> bool {
        if self.is_fixed {
            return false;
        }
        self.frames.push(seconds);
        if self.frames.len() < FRAMES {
            return false;
        }
        self.frames.sort_by(f64::total_cmp);
        let median = self.frames[FRAMES / 2];
        self.frames.clear();
        if median <= TOO_SLOW || self.budget == LEAST {
            return false;
        }
        self.budget = (self.budget * 3 / 5).max(LEAST);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(quality: &mut Quality, frames: usize, seconds: f64) -> usize {
        (0..frames).filter(|_| quality.frame(seconds)).count()
    }

    #[test]
    fn fast_computers_keep_everything() {
        let mut q = Quality::new(None);
        assert_eq!(run(&mut q, 1000, 1.0 / 30.0), 0);
        assert_eq!(q.budget(), FULL);
    }

    #[test]
    fn slow_computers_get_fewer_points_step_by_step() {
        let mut q = Quality::new(None);
        assert_eq!(run(&mut q, 40, 0.05), 1);
        assert_eq!(q.budget(), 60_000);
        assert_eq!(run(&mut q, 1000, 0.05), 3);
        assert_eq!(q.budget(), 20_000);
    }

    #[test]
    fn hiccups_do_not_count() {
        let mut q = Quality::new(None);
        for i in 0..1000 {
            assert!(!q.frame(if i % 4 == 0 { 0.5 } else { 0.016 }));
        }
    }

    #[test]
    fn fixed_numbers_stay() {
        let mut q = Quality::new(Some(50_000));
        assert_eq!(run(&mut q, 1000, 0.5), 0);
        assert_eq!(q.budget(), 50_000);
    }
}
