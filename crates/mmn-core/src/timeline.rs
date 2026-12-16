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

    /// Evaluates `y(x)` for `x in [0, 1]` using binary search on cubic Bezier `x(t)`.
    pub fn evaluate(&self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..16 {
            let mid = 0.5 * (lo + hi);
            let bx = Self::cubic(mid, self.x1, self.x2);
            if bx < x {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        Self::cubic(0.5 * (lo + hi), self.y1, self.y2)
    }

    #[inline]
    fn cubic(t: f32, p1: f32, p2: f32) -> f32 {
        let u = 1.0 - t;
        3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_curve_endpoints_and_midpoint() {
        let c = BezierCurve::LINEAR;
        assert!((c.evaluate(0.0) - 0.0).abs() < 1e-4);
        assert!((c.evaluate(0.5) - 0.5).abs() < 1e-3);
        assert!((c.evaluate(1.0) - 1.0).abs() < 1e-4);
    }
}
