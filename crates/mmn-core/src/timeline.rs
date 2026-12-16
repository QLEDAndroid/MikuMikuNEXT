use serde::{Deserialize, Serialize};

/// Timeline frame index (MMD native is 30 FPS; engine supports arbitrary playback rates).
pub type FrameNumber = u32;

/// Cubic Bezier interpolation curve matching MMD VMD byte parameters (0..=127).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BezierCurve {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl Default for BezierCurve {
    fn default() -> Self {
        Self::LINEAR
    }
}

impl BezierCurve {
    pub const LINEAR: Self = Self {
        x1: 20.0 / 127.0,
        y1: 20.0 / 127.0,
        x2: 107.0 / 127.0,
        y2: 107.0 / 127.0,
    };

    pub fn from_vmd_bytes(x1: u8, y1: u8, x2: u8, y2: u8) -> Self {
        Self {
            x1: f32::from(x1) / 127.0,
            y1: f32::from(y1) / 127.0,
            x2: f32::from(x2) / 127.0,
            y2: f32::from(y2) / 127.0,
        }
    }

    /// Evaluates `y(x)` for `x in [0, 1]` using bracketed Newton-Raphson with
    /// bisection fallback on cubic Bezier `x(t)`, accurate within `<= 1e-4`.
    pub fn evaluate(&self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }

        let target_x = f64::from(x);
        let x1 = f64::from(self.x1.clamp(0.0, 1.0));
        let x2 = f64::from(self.x2.clamp(0.0, 1.0));
        let y1 = f64::from(self.y1);
        let y2 = f64::from(self.y2);

        let mut lo = 0.0_f64;
        let mut hi = 1.0_f64;
        let mut t = target_x;

        for _ in 0..24 {
            let bx = Self::cubic(t, x1, x2);
            let err = bx - target_x;
            if err.abs() < 1e-7 {
                break;
            }
            if err < 0.0 {
                lo = t;
            } else {
                hi = t;
            }

            let dx = Self::cubic_derivative(t, x1, x2);
            if dx.abs() > 1e-6 {
                let next = t - err / dx;
                if next > lo && next < hi {
                    t = next;
                    continue;
                }
            }
            t = 0.5 * (lo + hi);
        }

        Self::cubic(t, y1, y2) as f32
    }

    #[inline]
    fn cubic(t: f64, p1: f64, p2: f64) -> f64 {
        let u = 1.0 - t;
        3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
    }

    #[inline]
    fn cubic_derivative(t: f64, p1: f64, p2: f64) -> f64 {
        let u = 1.0 - t;
        3.0 * u * u * p1 + 6.0 * u * t * (p2 - p1) + 3.0 * t * t * (1.0 - p2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_matches_parametric_truth(curve: BezierCurve) {
        let x1 = f64::from(curve.x1);
        let y1 = f64::from(curve.y1);
        let x2 = f64::from(curve.x2);
        let y2 = f64::from(curve.y2);

        for step in 0..=100 {
            let t = f64::from(step) / 100.0;
            let expected_x = BezierCurve::cubic(t, x1, x2) as f32;
            let expected_y = BezierCurve::cubic(t, y1, y2) as f32;
            let actual_y = curve.evaluate(expected_x);
            let diff = (actual_y - expected_y).abs();
            assert!(
                diff <= 1e-4,
                "curve {curve:?} at t={t} (x={expected_x}): expected {expected_y}, got {actual_y} (diff={diff})"
            );
        }
    }

    #[test]
    fn linear_curve_endpoints_and_midpoint() {
        let c = BezierCurve::LINEAR;
        assert!((c.evaluate(-0.5) - 0.0).abs() < 1e-6);
        assert!((c.evaluate(0.0) - 0.0).abs() < 1e-6);
        assert!((c.evaluate(0.5) - 0.5).abs() < 1e-4);
        assert!((c.evaluate(1.0) - 1.0).abs() < 1e-6);
        assert!((c.evaluate(1.5) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn golden_vmd_curves_accurate_within_1e_4() {
        let golden = [
            BezierCurve::LINEAR,
            // Ease-in
            BezierCurve::from_vmd_bytes(80, 0, 127, 127),
            // Ease-out
            BezierCurve::from_vmd_bytes(0, 0, 47, 127),
            // S-curve (ease-in-out)
            BezierCurve::from_vmd_bytes(64, 0, 64, 127),
            // Steep vertical-ish curve
            BezierCurve::from_vmd_bytes(0, 127, 127, 0),
            // Inflection with dx/dt == 0 at t = 0.5 (exercises bisection fallback)
            BezierCurve::from_vmd_bytes(127, 0, 0, 127),
        ];

        for curve in golden {
            assert_matches_parametric_truth(curve);
        }
    }
}
