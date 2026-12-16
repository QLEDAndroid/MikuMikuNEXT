//! Safe public configuration and handle types for `mmn-physics`.

use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by physics world operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PhysicsError {
    #[error("failed to allocate Jolt physics world")]
    WorldAllocationFailed,
    #[error("invalid rigid body configuration or Jolt body limit reached")]
    InvalidBody,
    #[error("invalid 6-DOF joint configuration or body handles")]
    InvalidJoint,
    #[error("body handle {0:?} not found or invalid")]
    InvalidBodyHandle(BodyHandle),
    #[error("non-finite (NaN or Inf) transform encountered")]
    NonFiniteTransform,
}

/// Simulation configuration.
///
/// Defaults to 60 Hz live simulation per ADR-011; use [`PhysicsConfig::offline_120hz`]
/// or [`PhysicsConfig::offline_240hz`] for offline baking/export.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PhysicsConfig {
    pub fixed_timestep_hz: u32,
    pub gravity_y: f32,
    pub enable_soft_body: bool,
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self::live_60hz()
    }
}

impl PhysicsConfig {
    /// Lightweight 60 Hz live viewport default (ADR-011).
    pub fn live_60hz() -> Self {
        Self {
            fixed_timestep_hz: 60,
            gravity_y: -9.81,
            enable_soft_body: false,
        }
    }

    /// High-precision 120 Hz offline bake/export preset (ADR-011).
    pub fn offline_120hz() -> Self {
        Self {
            fixed_timestep_hz: 120,
            gravity_y: -9.81,
            enable_soft_body: false,
        }
    }

    /// Ultra-precision 240 Hz offline bake/export preset.
    pub fn offline_240hz() -> Self {
        Self {
            fixed_timestep_hz: 240,
            gravity_y: -9.81,
            enable_soft_body: false,
        }
    }

    /// Fixed timestep duration in seconds.
    #[inline]
    pub fn fixed_dt(&self) -> f32 {
        1.0 / (self.fixed_timestep_hz.max(1) as f32)
    }
}

/// Opaque safe handle to a rigid body inside a [`crate::JoltPhysicsWorld`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BodyHandle(pub(crate) u32);

/// Collider geometry in Jolt meters (right-handed Y-up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColliderShape {
    Sphere { radius: f32 },
    Box { half_extents: Vec3 },
    Capsule { radius: f32, half_height: f32 },
}

/// PMX rigid-body simulation mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyMode {
    /// Driven by bone animation (PMX mode 0).
    Kinematic,
    /// Driven by physics simulation (PMX mode 1).
    Dynamic,
    /// Driven by physics rotation while preserving FK bone translation (PMX mode 2).
    DynamicBonePos,
}

/// Rigid body creation parameters in Jolt right-handed Y-up meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RigidBodyConfig {
    pub shape: ColliderShape,
    pub position: Vec3,
    pub rotation: Quat,
    pub mode: BodyMode,
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    /// MMD collision group (`0..=15`).
    pub collision_group: u8,
    /// 16-bit collision mask where bit `i == 1` means collide with group `i`
    /// and `0` means ignore group `i` (matches PMX/Bullet on-disk mask bits).
    pub collision_mask: u16,
}

impl Default for RigidBodyConfig {
    fn default() -> Self {
        Self {
            shape: ColliderShape::Sphere { radius: 0.1 },
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            mode: BodyMode::Dynamic,
            mass: 1.0,
            linear_damping: 0.05,
            angular_damping: 0.05,
            restitution: 0.0,
            friction: 0.5,
            collision_group: 0,
            collision_mask: 0xFFFF,
        }
    }
}

/// 6-DOF spring joint configuration in Jolt right-handed Y-up meters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joint6DofConfig {
    pub body_a: BodyHandle,
    pub body_b: BodyHandle,
    pub position: Vec3,
    pub rotation: Quat,
    pub position_min: Vec3,
    pub position_max: Vec3,
    pub rotation_min: Vec3,
    pub rotation_max: Vec3,
    pub position_spring: Vec3,
    pub rotation_spring: Vec3,
}
