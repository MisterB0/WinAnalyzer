//! Divides rectangles into parts whose areas match given weights.

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f64,
    pub z: f64,
    pub w: f64,
    pub d: f64,
}

impl Rect {
    pub(crate) fn min_side(self) -> f64 {
        self.w.min(self.d)
    }

    /// Shrinks by a share of the shorter side on every edge.
    pub(crate) fn inset(self, share: f64) -> Rect {
        let by = self.min_side() * share;
        Rect {
            x: self.x + by,
            z: self.z + by,
            w: self.w - 2.0 * by,
            d: self.d - 2.0 * by,
        }
    }

    /// Cuts off the first `share` of the longer side.
    fn cut(self, share: f64) -> (Rect, Rect) {
        if self.w >= self.d {
            let w = self.w * share;
            (
                Rect { w, ..self },
                Rect {
                    x: self.x + w,
                    w: self.w - w,
                    ..self
                },
            )
        } else {
            let d = self.d * share;
            (
                Rect { d, ..self },
                Rect {
                    z: self.z + d,
                    d: self.d - d,
                    ..self
                },
            )
        }
    }
}

/// Squarified treemap: parts come out close to square. Expects descending weights.
pub(crate) fn squarify(weights: &[f64], area: Rect) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(weights.len());
    let mut free = area;
    let mut left: f64 = weights.iter().sum();
    while rects.len() < weights.len() {
        let rest = &weights[rects.len()..];
        if left <= 0.0 || rest[0] <= 0.0 {
            // Only empty parts remain.
            rects.resize(
                weights.len(),
                Rect {
                    w: 0.0,
                    d: 0.0,
                    ..free
                },
            );
            break;
        }
        // Extend the row as long as its worst aspect ratio improves.
        let side = free.min_side();
        let scale = free.w * free.d / left;
        let worst = |sum: f64, largest: f64, smallest: f64| {
            let thickness = sum * scale / side;
            let ratio = |weight: f64| {
                let length = weight * scale / thickness;
                (length / thickness).max(thickness / length)
            };
            ratio(largest).max(ratio(smallest))
        };
        let mut sum = rest[0];
        let mut count = 1;
        while count < rest.len()
            && rest[count] > 0.0
            && worst(sum + rest[count], rest[0], rest[count])
                <= worst(sum, rest[0], rest[count - 1])
        {
            sum += rest[count];
            count += 1;
        }
        // `cut` splits the longer side, so the row runs along the shorter one.
        let (row, remaining) = free.cut((sum / left).min(1.0));
        let along_z = free.w >= free.d;
        let mut offset = 0.0;
        for weight in &rest[..count] {
            let share = weight / sum;
            rects.push(if along_z {
                Rect {
                    z: row.z + offset * row.d,
                    d: row.d * share,
                    ..row
                }
            } else {
                Rect {
                    x: row.x + offset * row.w,
                    w: row.w * share,
                    ..row
                }
            });
            offset += share;
        }
        free = remaining;
        left -= sum;
    }
    rects
}

/// Halves the list again and again. Parts keep their neighbours while their weights change,
/// which keeps the picture calm during a scan.
pub(crate) fn split_ordered(weights: &[f64], area: Rect) -> Vec<Rect> {
    fn go(weights: &[f64], area: Rect, out: &mut Vec<Rect>) {
        match weights {
            [] => {}
            [weight] if *weight > 0.0 => out.push(area),
            _ => {
                let (a, b) = weights.split_at(weights.len() / 2);
                let (sum_a, sum_b) = (a.iter().sum::<f64>(), b.iter().sum::<f64>());
                if sum_a + sum_b <= 0.0 {
                    let nothing = Rect {
                        w: 0.0,
                        d: 0.0,
                        ..area
                    };
                    out.resize(out.len() + weights.len(), nothing);
                    return;
                }
                let (area_a, area_b) = area.cut(sum_a / (sum_a + sum_b));
                go(a, area_a, out);
                go(b, area_b, out);
            }
        }
    }
    let mut rects = Vec::with_capacity(weights.len());
    go(weights, area, &mut rects);
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect {
        x: -3.0,
        z: 2.0,
        w: 9.0,
        d: 4.0,
    };
    const WEIGHTS: [f64; 7] = [40.0, 25.0, 12.0, 12.0, 6.0, 0.5, 0.0];

    fn both() -> [Vec<Rect>; 2] {
        [squarify(&WEIGHTS, AREA), split_ordered(&WEIGHTS, AREA)]
    }

    #[test]
    fn areas_match_weights() {
        let total: f64 = WEIGHTS.iter().sum();
        for rects in both() {
            assert_eq!(rects.len(), WEIGHTS.len());
            for (r, weight) in rects.iter().zip(WEIGHTS) {
                assert!((r.w * r.d - weight / total * 36.0).abs() < 1e-9, "{r:?}");
            }
        }
    }

    #[test]
    fn rects_stay_inside() {
        for r in both().iter().flatten() {
            assert!(r.x >= AREA.x - 1e-9 && r.x + r.w <= AREA.x + AREA.w + 1e-9);
            assert!(r.z >= AREA.z - 1e-9 && r.z + r.d <= AREA.z + AREA.d + 1e-9);
        }
    }

    #[test]
    fn squarify_avoids_slivers() {
        for r in squarify(&[1.0; 12], AREA) {
            assert!(r.w.max(r.d) / r.w.min(r.d) < 2.0, "{r:?}");
        }
    }

    #[test]
    fn split_keeps_topology_when_weights_grow() {
        let before = split_ordered(&[5.0, 5.0, 5.0, 5.0], AREA);
        let after = split_ordered(&[5.0, 5.2, 5.0, 5.4], AREA);
        for (b, a) in before.iter().zip(&after) {
            assert!((b.x - a.x).abs() < 0.5 && (b.z - a.z).abs() < 0.5);
        }
    }

    #[test]
    fn zero_and_single_weights() {
        for f in [squarify, split_ordered] {
            assert!(f(&[], AREA).is_empty());
            assert_eq!(f(&[7.0], AREA), [AREA]);
            for r in f(&[0.0, 0.0], AREA) {
                assert_eq!(r.w * r.d, 0.0);
                assert!(r.x.is_finite() && r.z.is_finite());
            }
        }
    }
}
