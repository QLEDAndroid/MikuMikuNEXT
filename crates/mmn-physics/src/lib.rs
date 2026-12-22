//! Physics abstraction and deterministic Jolt Physics backend for MikuMikuNEXT.
//! Milestone M3 wires [`JoltPhysicsWorld`] via C-API FFI to `vendor/joltphysics`.
//! Milestone M6 adds soft-body/cloth simulation via Jolt `SoftBodyCreationSettings`.

pub mod bake;
pub mod bullet_adapter;
mod ffi;
pub mod pmx_adapter;
pub mod types;
pub mod world;

#[cfg(test)]
mod tests;

pub use bake::{bake_physics_to_vmd, BakeConfig};
pub use bullet_adapter::BulletPhysicsRig;

pub use pmx_adapter::{jolt_quat_to_mmd, mmd_euler_to_jolt_quat, mmd_quat_to_jolt, PmxPhysicsRig};
pub use types::{
    BodyHandle, BodyMode, ColliderShape, Joint6DofConfig, PhysicsConfig, PhysicsError,
    RigidBodyConfig,
};
pub use world::JoltPhysicsWorld;

/// Selectable rigid-body backend (`bullet` is default for exact stock-MMD parity).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PhysicsBackend {
    #[default]
    Bullet,
    Jolt,
}

impl PhysicsBackend {
    pub fn parse_flag(raw: &str) -> Result<Option<Self>, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bullet" | "bt" | "true" | "1" | "on" => Ok(Some(Self::Bullet)),
            "jolt" => Ok(Some(Self::Jolt)),
            "none" | "off" | "false" | "0" => Ok(None),
            other => Err(format!(
                "invalid --physics value `{other}` (expected bullet, jolt, or false)"
            )),
        }
    }
}

/// Unified runtime holding either the default Bullet3 backend or the Jolt backend.
pub enum PmxPhysicsSession {
    Bullet(BulletPhysicsRig),
    Jolt {
        world: JoltPhysicsWorld,
        rig: PmxPhysicsRig,
    },
}

impl PmxPhysicsSession {
    pub fn from_pmx(
        backend: PhysicsBackend,
        pmx_bodies: &[mmn_formats::pmx::PmxRigidBody],
        pmx_joints: &[mmn_formats::pmx::PmxJoint],
        skeleton: &mmn_core::Skeleton,
        hz: u32,
    ) -> Result<Self, PhysicsError> {
        match backend {
            PhysicsBackend::Bullet => Ok(Self::Bullet(BulletPhysicsRig::from_pmx(
                pmx_bodies, pmx_joints, skeleton,
            )?)),
            PhysicsBackend::Jolt => {
                let mut world = JoltPhysicsWorld::new(PhysicsConfig {
                    fixed_timestep_hz: hz.max(30),
                    gravity_y: -9.81,
                    enable_soft_body: false,
                })?;
                let rig = PmxPhysicsRig::from_pmx(&mut world, pmx_bodies, pmx_joints, skeleton)?;
                Ok(Self::Jolt { world, rig })
            }
        }
    }

    pub fn backend_name(&self) -> &'static str {
        match self {
            Self::Bullet(_) => "bullet3",
            Self::Jolt { .. } => "jolt",
        }
    }

    pub fn reset_to_pose(&mut self, state: &mmn_core::SkeletonState) {
        match self {
            Self::Bullet(rig) => rig.reset_to_pose(state),
            Self::Jolt { world, rig } => rig.reset_to_pose(world, state),
        }
    }

    pub fn step_and_sync(
        &mut self,
        skeleton: &mmn_core::Skeleton,
        state: &mut mmn_core::SkeletonState,
        dt_seconds: f32,
        collision_steps: i32,
    ) {
        match self {
            Self::Bullet(rig) => {
                rig.sync_before_physics(state);
                rig.step(dt_seconds);
                rig.sync_after_physics(skeleton, state);
            }
            Self::Jolt { world, rig } => {
                rig.sync_before_physics_with_dt(world, state, dt_seconds);
                world.step_with_collision_steps(dt_seconds, collision_steps);
                rig.clamp_locked_joints(world);
                rig.sync_after_physics(world, skeleton, state);
            }
        }
    }

    pub fn locked_joint_max_stretch_detail(&self) -> (f32, Option<usize>) {
        match self {
            Self::Bullet(rig) => rig.locked_joint_max_stretch_detail(),
            Self::Jolt { world, rig } => rig.locked_joint_max_stretch_detail(world),
        }
    }
}

/// Backend-agnostic physics simulation contract.
pub trait PhysicsWorld {
    fn step(&mut self, dt_seconds: f32);
    fn reset(&mut self);
    fn backend_name(&self) -> &'static str;
}

/// Deterministic no-op placeholder retained for lightweight headless tests.
#[derive(Debug, Default)]
pub struct NullPhysicsWorld {
    pub steps: u64,
}

impl PhysicsWorld for NullPhysicsWorld {
    fn step(&mut self, _dt_seconds: f32) {
        self.steps += 1;
    }
    fn reset(&mut self) {
        self.steps = 0;
    }
    fn backend_name(&self) -> &'static str {
        "null-placeholder"
    }
}
