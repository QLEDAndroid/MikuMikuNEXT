use glam::{Mat4, Vec3};
use mmn_core::BezierCurve;
use mmn_formats::vmd::VmdCameraFrame;

/// Left-handed Y-up orbit camera matching MMD model space.
#[derive(Debug, Clone, Copy)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub fov_y_radians: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 10.0, 0.0),
            distance: 45.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov_y_radians: 30.0_f32.to_radians(),
            aspect: 1.0,
            near: 0.1,
            far: 1000.0,
        }
    }
}

impl OrbitCamera {
    /// Frames an axis-aligned bounding box from the front (`-Z` looking toward `+Z`).
    pub fn frame_bounds(min: Vec3, max: Vec3, aspect: f32) -> Self {
        let center = (min + max) * 0.5;
        let extent = (max - min).length().max(1.0);
        let fov = 30.0_f32.to_radians();
        let distance = (extent * 0.65) / (fov * 0.5).tan();
        Self {
            target: center,
            distance: distance.max(2.0),
            aspect: aspect.max(0.01),
            fov_y_radians: fov,
            ..Default::default()
        }
    }

    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        let offset = Vec3::new(
            self.distance * cos_p * self.yaw.sin(),
            self.distance * self.pitch.sin(),
            -self.distance * cos_p * self.yaw.cos(),
        );
        self.target + offset
    }

    pub fn view_matrix(&self) -> Mat4 {
        let base = if self.distance.abs() < 1e-4 {
            // Free/zero-distance VMD camera: eye sits at `target`, looking along forward vector.
            let cos_p = self.pitch.cos();
            let forward = Vec3::new(
                -cos_p * self.yaw.sin(),
                -self.pitch.sin(),
                cos_p * self.yaw.cos(),
            );
            Mat4::look_at_lh(self.target, self.target + forward, Vec3::Y)
        } else {
            Mat4::look_at_lh(self.eye_position(), self.target, Vec3::Y)
        };
        if self.roll.abs() > 1e-6 {
            Mat4::from_rotation_z(-self.roll) * base
        } else {
            base
        }
    }

    pub fn proj_matrix(&self) -> Mat4 {
        Mat4::perspective_lh(
            self.fov_y_radians,
            self.aspect.max(0.01),
            self.near,
            self.far,
        )
    }

    pub fn view_proj(&self) -> Mat4 {
        self.proj_matrix() * self.view_matrix()
    }

    pub fn orbit(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.yaw += delta_yaw;
        let limit = std::f32::consts::FRAC_PI_2 - 0.02;
        self.pitch = (self.pitch + delta_pitch).clamp(-limit, limit);
    }

    pub fn zoom(&mut self, factor: f32) {
        self.distance = (self.distance * factor).clamp(0.5, 500.0);
    }

    pub fn pan(&mut self, right: f32, up: f32) {
        let view = self.view_matrix();
        let cam_right = Vec3::new(view.x_axis.x, view.y_axis.x, view.z_axis.x);
        let cam_up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
        self.target += cam_right * right + cam_up * up;
    }
}

/// Sorted MMD VMD camera track supporting Bezier easing and instant 1-frame cuts.
#[derive(Debug, Clone, Default)]
pub struct VmdCameraTrack {
    keys: Vec<VmdCameraFrame>,
}

impl VmdCameraTrack {
    pub fn from_frames(mut frames: Vec<VmdCameraFrame>) -> Self {
        frames.sort_by_key(|k| k.frame);
        Self { keys: frames }
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn max_frame(&self) -> u32 {
        self.keys.last().map_or(0, |k| k.frame)
    }

    /// Evaluates the camera track at fractional 30fps VMD frame `frame_f`.
    pub fn sample(&self, frame_f: f32, aspect: f32, fallback: OrbitCamera) -> OrbitCamera {
        if self.keys.is_empty() {
            return fallback;
        }
        let pos = self.keys.partition_point(|k| (k.frame as f32) <= frame_f);
        let (k0, k1, raw_t) = if pos == 0 {
            (&self.keys[0], &self.keys[0], 0.0)
        } else if pos >= self.keys.len() {
            let last = &self.keys[self.keys.len() - 1];
            (last, last, 0.0)
        } else {
            let a = &self.keys[pos - 1];
            let b = &self.keys[pos];
            // Instant 1-frame camera cut: snap cleanly to `a` with no interpolation.
            if b.frame <= a.frame.saturating_add(1) {
                (a, a, 0.0)
            } else {
                let t = ((frame_f - a.frame as f32) / (b.frame - a.frame) as f32).clamp(0.0, 1.0);
                (a, b, t)
            }
        };

        let eval = |channel_offset: usize, v0: f32, v1: f32| -> f32 {
            if raw_t <= 0.0 || k0.frame == k1.frame {
                return v0;
            }
            let ip = &k1.interpolation;
            // MMD VMD camera interpolation byte order per channel: [x1, x2, y1, y2]
            let curve = BezierCurve::from_vmd_bytes(
                ip[channel_offset],
                ip[channel_offset + 2],
                ip[channel_offset + 1],
                ip[channel_offset + 3],
            );
            let e = curve.evaluate(raw_t);
            v0 + (v1 - v0) * e
        };

        let tx = eval(0, k0.position[0], k1.position[0]);
        let ty = eval(4, k0.position[1], k1.position[1]);
        let tz = eval(8, k0.position[2], k1.position[2]);
        let rx = eval(12, k0.rotation[0], k1.rotation[0]);
        let ry = eval(12, k0.rotation[1], k1.rotation[1]);
        let rz = eval(12, k0.rotation[2], k1.rotation[2]);
        let dist = eval(16, k0.distance, k1.distance);
        let fov_deg = eval(20, k0.fov as f32, k1.fov as f32);

        OrbitCamera {
            target: Vec3::new(tx, ty, tz),
            distance: if dist.abs() < 1e-4 { 0.0 } else { dist.abs() },
            yaw: ry,
            // MMD VMD camera pitch (`rx`) uses opposite sign to OrbitCamera's elevation angle:
            // negative `rx` raises the eye above target (looking down), positive `rx` lowers it.
            pitch: (-rx).clamp(-1.55, 1.55),
            roll: rz,
            fov_y_radians: fov_deg.clamp(10.0, 120.0).to_radians(),
            aspect: aspect.max(0.01),
            near: fallback.near,
            far: fallback.far,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam_key(frame: u32, x: f32, dist: f32, fov: u32) -> VmdCameraFrame {
        let mut interpolation = [0u8; 24];
        for c in 0..6 {
            interpolation[c * 4] = 20;
            interpolation[c * 4 + 1] = 107;
            interpolation[c * 4 + 2] = 20;
            interpolation[c * 4 + 3] = 107;
        }
        VmdCameraFrame {
            frame,
            distance: dist,
            position: [x, 10.0, 0.0],
            rotation: [0.0, 0.0, 0.0],
            interpolation,
            fov,
            perspective: 0,
        }
    }

    #[test]
    fn vmd_camera_interpolates_and_snaps_one_frame_cuts() {
        let track = VmdCameraTrack::from_frames(vec![
            cam_key(0, 0.0, -40.0, 30),
            cam_key(10, 10.0, -20.0, 45),
            cam_key(11, 100.0, -50.0, 60),
        ]);
        let mid = track.sample(5.0, 16.0 / 9.0, OrbitCamera::default());
        assert!((mid.target.x - 5.0).abs() < 0.25, "mid x={}", mid.target.x);
        assert!((mid.distance - 30.0).abs() < 0.5, "mid d={}", mid.distance);

        // 1-frame cut between f10 and f11 must snap cleanly without blending.
        let cut = track.sample(10.5, 16.0 / 9.0, OrbitCamera::default());
        assert!((cut.target.x - 10.0).abs() < 1e-4, "cut x={}", cut.target.x);
        let after = track.sample(11.0, 16.0 / 9.0, OrbitCamera::default());
        assert!(
            (after.target.x - 100.0).abs() < 1e-4,
            "after x={}",
            after.target.x
        );
    }

    #[test]
    fn vmd_camera_pitch_sign_matches_mmd_convention() {
        let mut down_key = cam_key(0, 0.0, -40.0, 30);
        down_key.rotation = [-0.5, 0.0, 0.0]; // MMD: negative rx looks down from above
        let down_cam = VmdCameraTrack::from_frames(vec![down_key]).sample(
            0.0,
            16.0 / 9.0,
            OrbitCamera::default(),
        );
        assert!(
            down_cam.eye_position().y > down_cam.target.y,
            "negative rx should place eye above target, got eye.y={} target.y={}",
            down_cam.eye_position().y,
            down_cam.target.y
        );

        let mut up_key = cam_key(0, 0.0, -40.0, 30);
        up_key.rotation = [0.5, 0.0, 0.0]; // MMD: positive rx looks up from below
        let up_cam = VmdCameraTrack::from_frames(vec![up_key]).sample(
            0.0,
            16.0 / 9.0,
            OrbitCamera::default(),
        );
        assert!(
            up_cam.eye_position().y < up_cam.target.y,
            "positive rx should place eye below target, got eye.y={} target.y={}",
            up_cam.eye_position().y,
            up_cam.target.y
        );
    }

    #[test]
    fn vmd_camera_zero_distance_produces_finite_view_matrix() {
        let mut f0 = cam_key(0, -29.05, 0.0, 30);
        f0.position = [-29.05, 4.51, 19.08];
        f0.rotation = [6.1_f32.to_radians(), (-51.2_f32).to_radians(), 0.0];
        let mut f179 = cam_key(179, 23.61, 0.0, 30);
        f179.position = [23.61, 8.82, 44.87];
        f179.rotation = [36.6_f32.to_radians(), (-178.8_f32).to_radians(), 0.0];
        let track = VmdCameraTrack::from_frames(vec![f0, f179]);

        let c0 = track.sample(0.0, 16.0 / 9.0, OrbitCamera::default());
        assert_eq!(c0.distance, 0.0);
        assert!(c0.view_matrix().is_finite());

        let c179 = track.sample(179.0, 16.0 / 9.0, OrbitCamera::default());
        assert_eq!(c179.distance, 0.0);
        assert!(c179.view_matrix().is_finite());
    }
}
