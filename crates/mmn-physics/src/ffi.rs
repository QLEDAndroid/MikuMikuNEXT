//! Raw C-API bindings to `csrc/jolt_bridge.h`.
//! Kept strictly crate-private; public API exposes only safe RAII wrappers.

#![allow(dead_code)]

use std::ffi::c_void;

pub const MMN_SHAPE_SPHERE: u32 = 0;
pub const MMN_SHAPE_BOX: u32 = 1;
pub const MMN_SHAPE_CAPSULE: u32 = 2;

pub const MMN_MOTION_KINEMATIC: u32 = 0;
pub const MMN_MOTION_DYNAMIC: u32 = 1;

#[repr(C)]
pub struct MmnJoltWorld {
    _private: [u8; 0],
    _marker: core::marker::PhantomData<(*mut u8, core::marker::PhantomPinned)>,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MmnJoltBodyDesc {
    pub shape_type: u32,
    pub size: [f32; 3],
    pub position: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub motion_type: u32,
    pub mass: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub restitution: f32,
    pub friction: f32,
    pub collision_group: u8,
    pub collision_mask: u16,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct MmnJoltJointDesc {
    pub body_a: u32,
    pub body_b: u32,
    pub position: [f32; 3],
    pub rotation_xyzw: [f32; 4],
    pub position_min: [f32; 3],
    pub position_max: [f32; 3],
    pub rotation_min: [f32; 3],
    pub rotation_max: [f32; 3],
    pub position_spring: [f32; 3],
    pub rotation_spring: [f32; 3],
}

extern "C" {
    pub fn mmn_jolt_world_create(gravity_y: f32) -> *mut MmnJoltWorld;
    pub fn mmn_jolt_world_destroy(world: *mut MmnJoltWorld);
    pub fn mmn_jolt_world_set_gravity(world: *mut MmnJoltWorld, gravity_y: f32);
    pub fn mmn_jolt_world_set_solver_iterations(
        world: *mut MmnJoltWorld,
        velocity_steps: i32,
        position_steps: i32,
    );

    pub fn mmn_jolt_world_add_body(
        world: *mut MmnJoltWorld,
        desc: *const MmnJoltBodyDesc,
        out_body_id: *mut u32,
    ) -> bool;

    pub fn mmn_jolt_world_add_joint_6dof(
        world: *mut MmnJoltWorld,
        desc: *const MmnJoltJointDesc,
    ) -> bool;

    pub fn mmn_jolt_world_set_body_transform(
        world: *mut MmnJoltWorld,
        body_id: u32,
        position: *const f32,
        rotation_xyzw: *const f32,
    );

    pub fn mmn_jolt_world_move_kinematic(
        world: *mut MmnJoltWorld,
        body_id: u32,
        position: *const f32,
        rotation_xyzw: *const f32,
        dt_seconds: f32,
    );

    pub fn mmn_jolt_world_reset_body_transform(
        world: *mut MmnJoltWorld,
        body_id: u32,
        position: *const f32,
        rotation_xyzw: *const f32,
    );

    pub fn mmn_jolt_world_get_body_transform(
        world: *const MmnJoltWorld,
        body_id: u32,
        out_position: *mut f32,
        out_rotation_xyzw: *mut f32,
    ) -> bool;

    pub fn mmn_jolt_world_optimize_broadphase(world: *mut MmnJoltWorld);
    pub fn mmn_jolt_world_step(world: *mut MmnJoltWorld, dt_seconds: f32, collision_steps: i32);
}

// Keep clippy/unused warnings clean if c_void is unused.
const _: Option<*mut c_void> = None;
