//! Physics abstraction and deterministic Jolt Physics backend for MikuMikuNEXT.
//! Milestone M3 wires [`JoltPhysicsWorld`] via C-API FFI to `vendor/joltphysics`.
//! Milestone M6 adds soft-body/cloth simulation via Jolt `SoftBodyCreationSettings`.

pub mod bake;
mod ffi;
pub mod pmx_adapter;
pub mod types;
pub mod world;

#[cfg(test)]
mod tests;

pub use bake::{bake_physics_to_vmd, BakeConfig};

pub use pmx_adapter::{jolt_quat_to_mmd, mmd_euler_to_jolt_quat, mmd_quat_to_jolt, PmxPhysicsRig};
pub use types::{
    BodyHandle, BodyMode, ColliderShape, Joint6DofConfig, PhysicsConfig, PhysicsError,
    RigidBodyConfig,
};
pub use world::JoltPhysicsWorld;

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
