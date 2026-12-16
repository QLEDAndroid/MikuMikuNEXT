//! Physics abstraction for MikuMikuNEXT.
//! Milestone M3 wires `JoltBackend` via C-API FFI to `vendor/joltphysics`.
//! Milestone M6 adds soft-body/cloth simulation via Jolt `SoftBodyCreationSettings`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PhysicsConfig {
    pub fixed_timestep_hz: u32,
    pub gravity_y: f32,
    pub enable_soft_body: bool,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            fixed_timestep_hz: 120,
            gravity_y: -9.81,
            enable_soft_body: false,
        }
    }
}

/// Backend-agnostic physics simulation contract.
pub trait PhysicsWorld {
    fn step(&mut self, dt_seconds: f32);
    fn reset(&mut self);
    fn backend_name(&self) -> &'static str;
}

/// Deterministic no-op placeholder used in M0–M2 before Jolt C-API bridge (M3).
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
        "null-placeholder (Jolt wired in M3)"
    }
}
