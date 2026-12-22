//! Safe RAII wrapper around the Jolt Physics C-API bridge.

use std::ptr::NonNull;

use glam::{Quat, Vec3};

use crate::ffi;
use crate::types::{
    BodyHandle, BodyMode, ColliderShape, Joint6DofConfig, PhysicsConfig, PhysicsError,
    RigidBodyConfig,
};
use crate::PhysicsWorld;

const MAX_SUBSTEPS_PER_CALL: u32 = 16;

/// Deterministic Jolt Physics world with RAII cleanup and NaN/Inf transform guards.
pub struct JoltPhysicsWorld {
    ptr: NonNull<ffi::MmnJoltWorld>,
    config: PhysicsConfig,
    accumulator: f32,
    collision_steps: i32,
}

// SAFETY: `MmnJoltWorld` is exclusively owned by `JoltPhysicsWorld` and not shared across threads.
unsafe impl Send for JoltPhysicsWorld {}

impl JoltPhysicsWorld {
    /// Creates a new Jolt physics world with the given configuration.
    pub fn new(config: PhysicsConfig) -> Result<Self, PhysicsError> {
        // SAFETY: `mmn_jolt_world_create` initializes Jolt once and returns a newly allocated pointer.
        let raw = unsafe { ffi::mmn_jolt_world_create(config.gravity_y) };
        let ptr = NonNull::new(raw).ok_or(PhysicsError::WorldAllocationFailed)?;
        Ok(Self {
            ptr,
            config,
            accumulator: 0.0,
            collision_steps: 1,
        })
    }

    /// Returns the active physics configuration.
    pub fn config(&self) -> PhysicsConfig {
        self.config
    }

    /// Updates world gravity in m/s^2 along Y.
    pub fn set_gravity(&mut self, gravity_y: f32) {
        self.config.gravity_y = gravity_y;
        // SAFETY: `self.ptr` is valid for the lifetime of `self`.
        unsafe { ffi::mmn_jolt_world_set_gravity(self.ptr.as_ptr(), gravity_y) };
    }

    /// Configures Jolt velocity and position solver iterations (`6/2` live, `12/8` offline).
    pub fn set_solver_iterations(&mut self, velocity_steps: i32, position_steps: i32) {
        // SAFETY: `self.ptr` is valid for the lifetime of `self`.
        unsafe {
            ffi::mmn_jolt_world_set_solver_iterations(
                self.ptr.as_ptr(),
                velocity_steps,
                position_steps,
            );
        }
    }

    /// Adds a rigid body to the world and returns its opaque [`BodyHandle`].
    pub fn add_rigid_body(&mut self, desc: &RigidBodyConfig) -> Result<BodyHandle, PhysicsError> {
        if !desc.position.is_finite() || !desc.rotation.is_finite() {
            return Err(PhysicsError::NonFiniteTransform);
        }

        let (shape_type, size) = match desc.shape {
            ColliderShape::Sphere { radius } => (ffi::MMN_SHAPE_SPHERE, [radius, 0.0, 0.0]),
            ColliderShape::Box { half_extents } => (ffi::MMN_SHAPE_BOX, half_extents.to_array()),
            ColliderShape::Capsule {
                radius,
                half_height,
            } => (ffi::MMN_SHAPE_CAPSULE, [radius, half_height, 0.0]),
        };

        let motion_type = match desc.mode {
            BodyMode::Kinematic => ffi::MMN_MOTION_KINEMATIC,
            BodyMode::Dynamic | BodyMode::DynamicBonePos => ffi::MMN_MOTION_DYNAMIC,
        };

        let c_desc = ffi::MmnJoltBodyDesc {
            shape_type,
            size,
            position: desc.position.to_array(),
            rotation_xyzw: desc.rotation.normalize().to_array(),
            motion_type,
            mass: desc.mass,
            linear_damping: desc.linear_damping,
            angular_damping: desc.angular_damping,
            restitution: desc.restitution,
            friction: desc.friction,
            collision_group: desc.collision_group & 0x0F,
            collision_mask: desc.collision_mask,
        };

        let mut body_id = 0u32;
        // SAFETY: `self.ptr`, `c_desc`, and `body_id` are valid pointers.
        let ok = unsafe { ffi::mmn_jolt_world_add_body(self.ptr.as_ptr(), &c_desc, &mut body_id) };
        if !ok {
            return Err(PhysicsError::InvalidBody);
        }
        Ok(BodyHandle(body_id))
    }

    /// Adds a 6-DOF spring joint between two rigid bodies.
    pub fn add_joint_6dof(&mut self, joint: &Joint6DofConfig) -> Result<(), PhysicsError> {
        if !joint.position.is_finite() || !joint.rotation.is_finite() {
            return Err(PhysicsError::NonFiniteTransform);
        }

        let c_desc = ffi::MmnJoltJointDesc {
            body_a: joint.body_a.0,
            body_b: joint.body_b.0,
            position: joint.position.to_array(),
            rotation_xyzw: joint.rotation.normalize().to_array(),
            position_min: joint.position_min.to_array(),
            position_max: joint.position_max.to_array(),
            rotation_min: joint.rotation_min.to_array(),
            rotation_max: joint.rotation_max.to_array(),
            position_spring: joint.position_spring.to_array(),
            rotation_spring: joint.rotation_spring.to_array(),
        };

        // SAFETY: `self.ptr` and `c_desc` are valid pointers.
        let ok = unsafe { ffi::mmn_jolt_world_add_joint_6dof(self.ptr.as_ptr(), &c_desc) };
        if !ok {
            return Err(PhysicsError::InvalidJoint);
        }
        Ok(())
    }

    /// Optimizes the broadphase acceleration structure after bulk body insertion.
    pub fn optimize_broadphase(&mut self) {
        // SAFETY: `self.ptr` is valid for the lifetime of `self`.
        unsafe { ffi::mmn_jolt_world_optimize_broadphase(self.ptr.as_ptr()) };
    }

    /// Moves a kinematic (or static) body to the given world-space transform.
    pub fn set_body_transform(
        &mut self,
        handle: BodyHandle,
        position: Vec3,
        rotation: Quat,
    ) -> Result<(), PhysicsError> {
        if !position.is_finite() || !rotation.is_finite() {
            return Err(PhysicsError::NonFiniteTransform);
        }
        let pos = position.to_array();
        let rot = rotation.normalize().to_array();
        // SAFETY: `self.ptr`, `pos`, and `rot` are valid.
        unsafe {
            ffi::mmn_jolt_world_set_body_transform(
                self.ptr.as_ptr(),
                handle.0,
                pos.as_ptr(),
                rot.as_ptr(),
            );
        }
        Ok(())
    }

    /// Moves a kinematic body over `dt_seconds` so Jolt computes linear and angular velocity.
    pub fn move_kinematic(
        &mut self,
        handle: BodyHandle,
        position: Vec3,
        rotation: Quat,
        dt_seconds: f32,
    ) -> Result<(), PhysicsError> {
        if !position.is_finite() || !rotation.is_finite() || !dt_seconds.is_finite() {
            return Err(PhysicsError::NonFiniteTransform);
        }
        let pos = position.to_array();
        let rot = rotation.normalize().to_array();
        // SAFETY: `self.ptr`, `pos`, and `rot` are valid.
        unsafe {
            ffi::mmn_jolt_world_move_kinematic(
                self.ptr.as_ptr(),
                handle.0,
                pos.as_ptr(),
                rot.as_ptr(),
                dt_seconds.max(1e-4),
            );
        }
        Ok(())
    }

    /// Moves a body to the given world-space transform and zeros linear/angular velocities.
    ///
    /// Used when scrubbing or jumping on the timeline so physics does not explode.
    pub fn reset_body_transform(
        &mut self,
        handle: BodyHandle,
        position: Vec3,
        rotation: Quat,
    ) -> Result<(), PhysicsError> {
        if !position.is_finite() || !rotation.is_finite() {
            return Err(PhysicsError::NonFiniteTransform);
        }
        let pos = position.to_array();
        let rot = rotation.normalize().to_array();
        // SAFETY: `self.ptr`, `pos`, and `rot` are valid.
        unsafe {
            ffi::mmn_jolt_world_reset_body_transform(
                self.ptr.as_ptr(),
                handle.0,
                pos.as_ptr(),
                rot.as_ptr(),
            );
        }
        Ok(())
    }

    /// Reads the world-space transform of `handle`, guarding against NaN/Inf.
    pub fn get_body_transform(&self, handle: BodyHandle) -> Result<(Vec3, Quat), PhysicsError> {
        let mut pos = [0.0f32; 3];
        let mut rot = [0.0f32; 4];
        // SAFETY: `self.ptr`, `pos`, and `rot` are valid.
        let ok = unsafe {
            ffi::mmn_jolt_world_get_body_transform(
                self.ptr.as_ptr(),
                handle.0,
                pos.as_mut_ptr(),
                rot.as_mut_ptr(),
            )
        };
        if !ok {
            return Err(PhysicsError::InvalidBodyHandle(handle));
        }
        let position = Vec3::from_array(pos);
        let rotation = Quat::from_array(rot);
        if !position.is_finite() || !rotation.is_finite() {
            return Err(PhysicsError::NonFiniteTransform);
        }
        Ok((position, rotation.normalize()))
    }

    /// Steps the simulation by `dt_seconds` using a fixed-timestep accumulator.
    /// Returns the number of fixed physics substeps executed.
    pub fn step_fixed(&mut self, dt_seconds: f32) -> u32 {
        if !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return 0;
        }
        let fixed_dt = self.config.fixed_dt();
        self.accumulator += dt_seconds;
        let mut steps = 0u32;
        while self.accumulator >= fixed_dt && steps < MAX_SUBSTEPS_PER_CALL {
            // SAFETY: `self.ptr` is valid and `fixed_dt > 0.0`.
            unsafe {
                ffi::mmn_jolt_world_step(self.ptr.as_ptr(), fixed_dt, self.collision_steps);
            }
            self.accumulator -= fixed_dt;
            steps += 1;
        }
        if steps == MAX_SUBSTEPS_PER_CALL && self.accumulator >= fixed_dt {
            // Clamp spiral-of-death backlog.
            self.accumulator = 0.0;
        }
        steps
    }

    /// Executes exactly one fixed timestep (`1.0 / fixed_timestep_hz`).
    pub fn step_single(&mut self) {
        let fixed_dt = self.config.fixed_dt();
        // SAFETY: `self.ptr` is valid and `fixed_dt > 0.0`.
        unsafe {
            ffi::mmn_jolt_world_step(self.ptr.as_ptr(), fixed_dt, self.collision_steps);
        }
    }

    /// Steps once with explicit `dt_seconds` and Jolt internal `collision_steps`.
    pub fn step_with_collision_steps(&mut self, dt_seconds: f32, collision_steps: i32) {
        if !dt_seconds.is_finite() || dt_seconds <= 0.0 {
            return;
        }
        // SAFETY: `self.ptr` is valid and `dt_seconds > 0.0`.
        unsafe {
            ffi::mmn_jolt_world_step(self.ptr.as_ptr(), dt_seconds, collision_steps);
        }
    }
}

impl PhysicsWorld for JoltPhysicsWorld {
    fn step(&mut self, dt_seconds: f32) {
        let _ = self.step_fixed(dt_seconds);
    }

    fn reset(&mut self) {
        self.accumulator = 0.0;
        // SAFETY: `mmn_jolt_world_create` returns a fresh world; old pointer is destroyed cleanly.
        let fresh = unsafe { ffi::mmn_jolt_world_create(self.config.gravity_y) };
        if let Some(new_ptr) = NonNull::new(fresh) {
            let old_ptr = std::mem::replace(&mut self.ptr, new_ptr);
            unsafe { ffi::mmn_jolt_world_destroy(old_ptr.as_ptr()) };
        }
    }

    fn backend_name(&self) -> &'static str {
        "jolt-physics (JPH_CROSS_PLATFORM_DETERMINISTIC)"
    }
}

impl Drop for JoltPhysicsWorld {
    fn drop(&mut self) {
        // SAFETY: `self.ptr` is uniquely owned and has not been destroyed yet.
        unsafe { ffi::mmn_jolt_world_destroy(self.ptr.as_ptr()) };
    }
}
