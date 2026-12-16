use glam::{Mat4, Vec3};

/// Left-handed Y-up orbit camera matching MMD model space.
#[derive(Debug, Clone, Copy)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y_radians: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            target: Vec3::new(0.0, 10.0, 0.0),
            distance: 32.0,
            yaw: 0.0,
            pitch: 0.08,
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
        Mat4::look_at_lh(self.eye_position(), self.target, Vec3::Y)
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
