//! Clean-room Bullet3 adapter matching stock-MMD Bullet semantics (saba / three.js MMDPhysics parity).
//! Runs in raw MMD units (`gravity = (0, -98.0, 0)`) with a single Z-mirror handedness boundary.

use std::ptr::NonNull;

use glam::{EulerRot, Mat4, Quat, Vec3};
use mmn_core::{Skeleton, SkeletonState};
use mmn_formats::pmx::{
    PmxJoint, PmxRigidBody, RIGID_BODY_SHAPE_BOX, RIGID_BODY_SHAPE_CAPSULE, RIGID_BODY_SHAPE_SPHERE,
};

use crate::types::{BodyMode, PhysicsError};

#[repr(C)]
struct MmnBulletWorld {
    _private: [u8; 0],
}

#[repr(C)]
struct MmnBulletBodyDesc {
    shape_type: i32,
    size: [f32; 3],
    position: [f32; 3],
    rotation_xyzw: [f32; 4],
    motion_type: i32,
    mass: f32,
    linear_damping: f32,
    angular_damping: f32,
    restitution: f32,
    friction: f32,
    collision_group: u8,
    collision_mask: u16,
}

#[repr(C)]
struct MmnBulletJointDesc {
    body_a: i32,
    body_b: i32,
    position: [f32; 3],
    rotation_xyzw: [f32; 4],
    position_min: [f32; 3],
    position_max: [f32; 3],
    rotation_min: [f32; 3],
    rotation_max: [f32; 3],
    position_spring: [f32; 3],
    rotation_spring: [f32; 3],
}

extern "C" {
    fn mmn_bullet_world_create(gravity_y: f32) -> *mut MmnBulletWorld;
    fn mmn_bullet_world_destroy(world: *mut MmnBulletWorld);
    fn mmn_bullet_world_add_body(world: *mut MmnBulletWorld, desc: *const MmnBulletBodyDesc)
        -> i32;
    fn mmn_bullet_world_add_joint_6dof(
        world: *mut MmnBulletWorld,
        desc: *const MmnBulletJointDesc,
    ) -> bool;
    fn mmn_bullet_world_set_kinematic_transform(
        world: *mut MmnBulletWorld,
        body_index: i32,
        position: *const f32,
        rotation_xyzw: *const f32,
    );
    fn mmn_bullet_world_set_body_transform(
        world: *mut MmnBulletWorld,
        body_index: i32,
        position: *const f32,
        rotation_xyzw: *const f32,
        zero_velocity: bool,
    );
    fn mmn_bullet_world_transform_all_dynamic(
        world: *mut MmnBulletWorld,
        pivot_old: *const f32,
        pivot_new: *const f32,
        delta_rot_xyzw: *const f32,
        zero_velocity: bool,
    );
    fn mmn_bullet_world_get_body_transform(
        world: *const MmnBulletWorld,
        body_index: i32,
        out_position: *mut f32,
        out_rotation_xyzw: *mut f32,
    ) -> bool;
    fn mmn_bullet_world_step(
        world: *mut MmnBulletWorld,
        dt_seconds: f32,
        max_sub_steps: i32,
        fixed_dt: f32,
    );
}

#[inline]
fn mmd_to_bt_pos(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, -p.z)
}

#[inline]
fn bt_to_mmd_pos(p: Vec3) -> Vec3 {
    Vec3::new(p.x, p.y, -p.z)
}

#[inline]
fn mmd_to_bt_quat(q: Quat) -> Quat {
    Quat::from_xyzw(-q.x, -q.y, q.z, q.w).normalize()
}

#[inline]
fn bt_to_mmd_quat(q: Quat) -> Quat {
    Quat::from_xyzw(-q.x, -q.y, q.z, q.w).normalize()
}

struct BoundBody {
    bt_idx: i32,
    bone_index: Option<usize>,
    mode: BodyMode,
    body_in_bone: Mat4,
    bone_in_body: Mat4,
}

struct LockedAnchor {
    joint_index: usize,
    body_a: i32,
    body_b: i32,
    anchor_in_a: Vec3,
    anchor_in_b: Vec3,
}

fn bone_topo_order(skeleton: &Skeleton) -> Vec<usize> {
    let bones = skeleton.bones();
    let n = bones.len();
    let mut order = Vec::with_capacity(n);
    let mut visited = vec![false; n];
    fn visit(i: usize, bones: &[mmn_core::BoneDef], visited: &mut [bool], order: &mut Vec<usize>) {
        if visited[i] {
            return;
        }
        visited[i] = true;
        if let Some(p) = bones[i].parent {
            if p < bones.len() {
                visit(p, bones, visited, order);
            }
        }
        order.push(i);
    }
    for i in 0..n {
        visit(i, bones, &mut visited, &mut order);
    }
    order
}

/// Stock-MMD-compatible Bullet3 physics simulation bound to a PMX skeleton.
pub struct BulletPhysicsRig {
    world: NonNull<MmnBulletWorld>,
    bodies: Vec<BoundBody>,
    locked_joints: Vec<LockedAnchor>,
    topo_order: Vec<usize>,
    bone_to_body: Vec<Option<usize>>,
    updated_scratch: Vec<bool>,
    prev_kinematic_tf: Vec<Option<(Vec3, Quat)>>,
    is_root_kinematic: Vec<bool>,
    initialized_pose: bool,
}

// SAFETY: `MmnBulletWorld` is exclusively owned by `BulletPhysicsRig` and not shared across threads.
unsafe impl Send for BulletPhysicsRig {}

impl Drop for BulletPhysicsRig {
    fn drop(&mut self) {
        unsafe { mmn_bullet_world_destroy(self.world.as_ptr()) };
    }
}

impl BulletPhysicsRig {
    /// Creates a Bullet3 world in raw MMD units (`gravity_y = -98.0`) and binds all PMX bodies/joints.
    pub fn from_pmx(
        pmx_bodies: &[PmxRigidBody],
        pmx_joints: &[PmxJoint],
        skeleton: &Skeleton,
    ) -> Result<Self, PhysicsError> {
        let raw_world = unsafe { mmn_bullet_world_create(-98.0) };
        let world = NonNull::new(raw_world).ok_or(PhysicsError::WorldAllocationFailed)?;

        let mut bodies = Vec::with_capacity(pmx_bodies.len());
        let mut bt_indices = Vec::with_capacity(pmx_bodies.len());

        for rb in pmx_bodies {
            let (shape_type, size) = match rb.shape {
                RIGID_BODY_SHAPE_SPHERE => (0, [rb.size[0], 0.0, 0.0]),
                RIGID_BODY_SHAPE_BOX => (1, rb.size),
                RIGID_BODY_SHAPE_CAPSULE => (2, [rb.size[0], rb.size[1] * 0.5, 0.0]),
                _ => {
                    unsafe { mmn_bullet_world_destroy(world.as_ptr()) };
                    return Err(PhysicsError::InvalidBody);
                }
            };
            let mode = match rb.mode {
                0 => BodyMode::Kinematic,
                1 => BodyMode::Dynamic,
                2 => BodyMode::DynamicBonePos,
                _ => BodyMode::Dynamic,
            };
            let mmd_pos = Vec3::from_array(rb.position);
            let mmd_rot = Quat::from_euler(
                EulerRot::YXZ,
                rb.rotation[1],
                rb.rotation[0],
                rb.rotation[2],
            );
            let bt_pos = mmd_to_bt_pos(mmd_pos);
            let bt_rot = mmd_to_bt_quat(mmd_rot);
            let desc = MmnBulletBodyDesc {
                shape_type,
                size,
                position: bt_pos.to_array(),
                rotation_xyzw: bt_rot.to_array(),
                motion_type: if mode == BodyMode::Kinematic { 0 } else { 1 },
                mass: rb.mass,
                linear_damping: rb.linear_damping,
                angular_damping: rb.angular_damping,
                restitution: rb.restitution,
                friction: rb.friction,
                collision_group: rb.group,
                collision_mask: rb.non_collision_mask,
            };
            let bt_idx = unsafe { mmn_bullet_world_add_body(world.as_ptr(), &desc) };
            if bt_idx < 0 {
                unsafe { mmn_bullet_world_destroy(world.as_ptr()) };
                return Err(PhysicsError::InvalidBody);
            }
            bt_indices.push(bt_idx);

            let bone_index = rb.bone.map(|i| i as usize).filter(|&i| i < skeleton.len());
            let (body_in_bone, bone_in_body) = if let Some(bi) = bone_index {
                let bone_bind = Mat4::from_translation(skeleton.bones()[bi].bind_position);
                let body_bind = Mat4::from_rotation_translation(mmd_rot, mmd_pos);
                (
                    bone_bind.inverse() * body_bind,
                    body_bind.inverse() * bone_bind,
                )
            } else {
                (Mat4::IDENTITY, Mat4::IDENTITY)
            };
            bodies.push(BoundBody {
                bt_idx,
                bone_index,
                mode,
                body_in_bone,
                bone_in_body,
            });
        }

        let mut locked_joints = Vec::new();
        for (joint_index, j) in pmx_joints.iter().enumerate() {
            let (ai, bi) = (j.rigid_body_a as usize, j.rigid_body_b as usize);
            if ai >= bt_indices.len() || bi >= bt_indices.len() || ai == bi {
                continue;
            }
            let bt_a = bt_indices[ai];
            let bt_b = bt_indices[bi];
            let mmd_pos = Vec3::from_array(j.position);
            let mmd_rot =
                Quat::from_euler(EulerRot::YXZ, j.rotation[1], j.rotation[0], j.rotation[2]);
            let bt_pos = mmd_to_bt_pos(mmd_pos);
            let bt_rot = mmd_to_bt_quat(mmd_rot);

            // Z-mirror linear & angular limits cleanly.
            let pmin = Vec3::new(j.position_min[0], j.position_min[1], -j.position_max[2]);
            let pmax = Vec3::new(j.position_max[0], j.position_max[1], -j.position_min[2]);
            let rmin = Vec3::new(-j.rotation_max[0], -j.rotation_max[1], j.rotation_min[2]);
            let rmax = Vec3::new(-j.rotation_min[0], -j.rotation_min[1], j.rotation_max[2]);
            let desc = MmnBulletJointDesc {
                body_a: bt_a,
                body_b: bt_b,
                position: bt_pos.to_array(),
                rotation_xyzw: bt_rot.to_array(),
                position_min: pmin.to_array(),
                position_max: pmax.to_array(),
                rotation_min: rmin.to_array(),
                rotation_max: rmax.to_array(),
                position_spring: j.position_spring,
                rotation_spring: j.rotation_spring,
            };
            let ok = unsafe { mmn_bullet_world_add_joint_6dof(world.as_ptr(), &desc) };
            if ok {
                let locked =
                    (pmax - pmin).abs().max_element() < 1e-4 && pmin.abs().max_element() < 1e-4;
                if locked {
                    if let (Some((pa, ra)), Some((pb, rb))) = (
                        get_transform(world.as_ptr(), bt_a),
                        get_transform(world.as_ptr(), bt_b),
                    ) {
                        locked_joints.push(LockedAnchor {
                            joint_index,
                            body_a: bt_a,
                            body_b: bt_b,
                            anchor_in_a: ra.inverse() * (bt_pos - pa),
                            anchor_in_b: rb.inverse() * (bt_pos - pb),
                        });
                    }
                }
            }
        }

        let bone_count = skeleton.len();
        let topo_order = bone_topo_order(skeleton);
        let mut bone_to_body = vec![None; bone_count];
        for (i, b) in bodies.iter().enumerate() {
            if b.mode == BodyMode::Kinematic {
                continue;
            }
            if let Some(bi) = b.bone_index {
                if bi < bone_count {
                    bone_to_body[bi] = Some(i);
                }
            }
        }
        let prev_kinematic_tf = vec![None; bodies.len()];
        let bones = skeleton.bones();
        let is_root_kinematic: Vec<bool> = bodies
            .iter()
            .map(|b| {
                if b.mode != BodyMode::Kinematic {
                    return false;
                }
                let Some(bi) = b.bone_index else {
                    return false;
                };
                if bi >= bones.len() {
                    return false;
                }
                let name = bones[bi].name.as_str();
                name.contains("全ての親")
                    || name.contains("全ての親2")
                    || name.contains("センター")
                    || name.contains("グルーブ")
                    || name.contains("腰")
                    || name.contains("下半身")
                    || name.eq_ignore_ascii_case("waist")
                    || name.eq_ignore_ascii_case("groove")
                    || bones[bi].parent.is_none()
            })
            .collect();
        Ok(Self {
            world,
            bodies,
            locked_joints,
            topo_order,
            bone_to_body,
            updated_scratch: vec![false; bone_count],
            prev_kinematic_tf,
            is_root_kinematic,
            initialized_pose: false,
        })
    }

    pub fn reset_to_pose(&mut self, state: &SkeletonState) {
        for (i, body) in self.bodies.iter().enumerate() {
            let Some(bi) = body.bone_index else { continue };
            if bi >= state.world_matrices.len() {
                continue;
            }
            let bw = state.world_matrices[bi] * body.body_in_bone;
            if !bw.is_finite() {
                continue;
            }
            let (_, rot_mmd, pos_mmd) = bw.to_scale_rotation_translation();
            let bp = mmd_to_bt_pos(pos_mmd).to_array();
            let br = mmd_to_bt_quat(rot_mmd).to_array();
            if body.mode == BodyMode::Kinematic {
                self.prev_kinematic_tf[i] = Some((pos_mmd, rot_mmd.normalize()));
            }
            unsafe {
                mmn_bullet_world_set_body_transform(
                    self.world.as_ptr(),
                    body.bt_idx,
                    bp.as_ptr(),
                    br.as_ptr(),
                    true,
                );
            }
        }
        self.initialized_pose = true;
    }

    pub fn sync_before_physics(&mut self, state: &SkeletonState) {
        // First frame after load: snap all dynamic + kinematic bodies with zero velocity
        // so off-origin stage spawns (e.g. z = -303) never inject a blast impulse.
        if !self.initialized_pose {
            self.reset_to_pose(state);
            return;
        }

        // Detect single-frame full rigid teleports (|delta_pos| > 3.0 OR |delta_rot| > 60 deg)
        // preferring root/center/pelvis kinematic bodies so dynamic cloth/hair carries cleanly.
        const POS_THRESH: f32 = 3.0;
        const ROT_THRESH_RAD: f32 = 60.0_f32 * std::f32::consts::PI / 180.0;
        let has_roots = self.is_root_kinematic.iter().any(|&f| f);
        let mut teleport: Option<(Vec3, Vec3, Quat)> = None;
        let mut best_score = 0.0f32;

        for (i, body) in self.bodies.iter().enumerate() {
            if body.mode != BodyMode::Kinematic {
                continue;
            }
            if has_roots && !self.is_root_kinematic[i] {
                continue;
            }
            let Some(bi) = body.bone_index else { continue };
            if bi >= state.world_matrices.len() {
                continue;
            }
            let bw = state.world_matrices[bi] * body.body_in_bone;
            if !bw.is_finite() {
                continue;
            }
            let (_, rot_mmd, pos_mmd) = bw.to_scale_rotation_translation();
            let rot_n = rot_mmd.normalize();
            if let Some((prev_pos, prev_rot)) = self.prev_kinematic_tf[i] {
                let d_pos = (pos_mmd - prev_pos).length();
                let d_rot = rot_n * prev_rot.inverse();
                let angle = d_rot.angle_between(Quat::IDENTITY);
                if (d_pos.is_finite() && d_pos > POS_THRESH)
                    || (angle.is_finite() && angle > ROT_THRESH_RAD)
                {
                    let score = d_pos + angle * 3.0;
                    if score > best_score {
                        best_score = score;
                        teleport = Some((prev_pos, pos_mmd, d_rot.normalize()));
                    }
                }
            }
        }

        if let Some((old_pos, new_pos, d_rot_mmd)) = teleport {
            let p_old = mmd_to_bt_pos(old_pos).to_array();
            let p_new = mmd_to_bt_pos(new_pos).to_array();
            let q_delta = mmd_to_bt_quat(d_rot_mmd).to_array();
            unsafe {
                mmn_bullet_world_transform_all_dynamic(
                    self.world.as_ptr(),
                    p_old.as_ptr(),
                    p_new.as_ptr(),
                    q_delta.as_ptr(),
                    true,
                );
            }
        }

        let is_teleport = teleport.is_some();
        for (i, body) in self.bodies.iter().enumerate() {
            if body.mode != BodyMode::Kinematic {
                continue;
            }
            let Some(bi) = body.bone_index else { continue };
            if bi >= state.world_matrices.len() {
                continue;
            }
            let bw = state.world_matrices[bi] * body.body_in_bone;
            if !bw.is_finite() {
                continue;
            }
            let (_, rot_mmd, pos_mmd) = bw.to_scale_rotation_translation();
            let rot_n = rot_mmd.normalize();
            let bp = mmd_to_bt_pos(pos_mmd).to_array();
            let br = mmd_to_bt_quat(rot_n).to_array();
            self.prev_kinematic_tf[i] = Some((pos_mmd, rot_n));
            unsafe {
                if is_teleport {
                    mmn_bullet_world_set_body_transform(
                        self.world.as_ptr(),
                        body.bt_idx,
                        bp.as_ptr(),
                        br.as_ptr(),
                        true,
                    );
                } else {
                    mmn_bullet_world_set_kinematic_transform(
                        self.world.as_ptr(),
                        body.bt_idx,
                        bp.as_ptr(),
                        br.as_ptr(),
                    );
                }
            }
        }
    }

    /// Steps Bullet3 with fixed `1/60s` substeps (exact 1:1 real time at both 30fps and 60fps
    /// with `max_sub_steps = 2`, preventing half-time thigh-through-skirt tunneling).
    pub fn step(&mut self, dt_seconds: f32) {
        let clamped_dt = dt_seconds.clamp(0.0, 1.0 / 30.0);
        unsafe { mmn_bullet_world_step(self.world.as_ptr(), clamped_dt, 2, 1.0 / 60.0) };
    }

    pub fn locked_joint_max_stretch_detail(&self) -> (f32, Option<usize>) {
        let mut max_sep = 0.0f32;
        let mut worst = None;
        for j in &self.locked_joints {
            let (Some((pa, ra)), Some((pb, rb))) = (
                get_transform(self.world.as_ptr(), j.body_a),
                get_transform(self.world.as_ptr(), j.body_b),
            ) else {
                continue;
            };
            let wa = pa + ra * j.anchor_in_a;
            let wb = pb + rb * j.anchor_in_b;
            let sep = (wa - wb).length();
            if sep.is_finite() && sep > max_sep {
                max_sep = sep;
                worst = Some(j.joint_index);
            }
        }
        (max_sep, worst)
    }

    pub fn sync_after_physics(&mut self, skeleton: &Skeleton, state: &mut SkeletonState) {
        let bone_count = skeleton.len();
        if self.updated_scratch.len() < bone_count {
            self.updated_scratch.resize(bone_count, false);
        }
        self.updated_scratch[..bone_count].fill(false);

        let bones = skeleton.bones();
        for &bone_idx in &self.topo_order {
            if bone_idx >= state.world_matrices.len() || bone_idx >= bone_count {
                continue;
            }
            if let Some(body_idx) = self.bone_to_body.get(bone_idx).copied().flatten() {
                let body = &self.bodies[body_idx];
                let Some((bp, br)) = get_transform(self.world.as_ptr(), body.bt_idx) else {
                    continue;
                };
                let body_mmd_pos = bt_to_mmd_pos(bp);
                let body_mmd_rot = bt_to_mmd_quat(br);
                let mut bone_mmd_world =
                    Mat4::from_rotation_translation(body_mmd_rot, body_mmd_pos) * body.bone_in_body;

                if body.mode == BodyMode::DynamicBonePos {
                    if let Some(parent_idx) = bones[bone_idx].parent {
                        if parent_idx < state.world_matrices.len() {
                            let local_bind_offset =
                                bones[bone_idx].bind_position - bones[parent_idx].bind_position;
                            let anchored = state.world_matrices[parent_idx]
                                * Mat4::from_translation(local_bind_offset);
                            bone_mmd_world.w_axis = anchored.w_axis;
                        }
                    } else {
                        bone_mmd_world.w_axis = state.world_matrices[bone_idx].w_axis;
                    }
                    if bone_mmd_world.is_finite() {
                        let abp =
                            mmd_to_bt_pos((bone_mmd_world * body.body_in_bone).w_axis.truncate());
                        if abp.is_finite() {
                            let pa = abp.to_array();
                            let ra = br.to_array();
                            unsafe {
                                mmn_bullet_world_set_body_transform(
                                    self.world.as_ptr(),
                                    body.bt_idx,
                                    pa.as_ptr(),
                                    ra.as_ptr(),
                                    false,
                                );
                            }
                        }
                    }
                } else if let Some(parent_idx) = bones[bone_idx].parent {
                    // Hard parent-bone drift guard for `mode == 1` dynamic bones:
                    // prevents orphan, unlinked, or pinched vest/skirt/tie bodies from
                    // ever stretching across the screen after teleports or fast spins.
                    if parent_idx < state.world_matrices.len() {
                        let local_bind_offset =
                            bones[bone_idx].bind_position - bones[parent_idx].bind_position;
                        let anchored = state.world_matrices[parent_idx]
                            * Mat4::from_translation(local_bind_offset);
                        let bone_pos = bone_mmd_world.w_axis.truncate();
                        let anchored_pos = anchored.w_axis.truncate();
                        let max_drift = (local_bind_offset.length() * 0.6 + 1.8).max(2.2);
                        if !bone_pos.is_finite() || (bone_pos - anchored_pos).length() > max_drift {
                            bone_mmd_world.w_axis = anchored.w_axis;
                            let clamped_body = bone_mmd_world * body.body_in_bone;
                            if clamped_body.is_finite() {
                                let pa = mmd_to_bt_pos(clamped_body.w_axis.truncate()).to_array();
                                let ra = br.to_array();
                                unsafe {
                                    mmn_bullet_world_set_body_transform(
                                        self.world.as_ptr(),
                                        body.bt_idx,
                                        pa.as_ptr(),
                                        ra.as_ptr(),
                                        true,
                                    );
                                }
                            }
                        }
                    }
                }

                if !bone_mmd_world.is_finite() {
                    continue;
                }
                state.world_matrices[bone_idx] = bone_mmd_world;
                state.skin_matrices[bone_idx] =
                    bone_mmd_world * Mat4::from_translation(-bones[bone_idx].bind_position);
                self.updated_scratch[bone_idx] = true;
            } else if let Some(parent_idx) = bones[bone_idx].parent {
                if parent_idx < bone_count
                    && self.updated_scratch[parent_idx]
                    && parent_idx < state.world_matrices.len()
                {
                    let local_bind_offset =
                        bones[bone_idx].bind_position - bones[parent_idx].bind_position;
                    let local_pos = state
                        .local_translations
                        .get(bone_idx)
                        .copied()
                        .unwrap_or(Vec3::ZERO);
                    let local_rot = state
                        .local_rotations
                        .get(bone_idx)
                        .copied()
                        .unwrap_or(Quat::IDENTITY);
                    let bone_mmd_world = state.world_matrices[parent_idx]
                        * Mat4::from_rotation_translation(local_rot, local_bind_offset + local_pos);
                    if !bone_mmd_world.is_finite() {
                        continue;
                    }
                    state.world_matrices[bone_idx] = bone_mmd_world;
                    state.skin_matrices[bone_idx] =
                        bone_mmd_world * Mat4::from_translation(-bones[bone_idx].bind_position);
                    self.updated_scratch[bone_idx] = true;
                }
            }
        }
    }
}

fn get_transform(world: *const MmnBulletWorld, body_index: i32) -> Option<(Vec3, Quat)> {
    let mut pos = [0.0f32; 3];
    let mut rot = [0.0f32; 4];
    let ok = unsafe {
        mmn_bullet_world_get_body_transform(world, body_index, pos.as_mut_ptr(), rot.as_mut_ptr())
    };
    if !ok {
        return None;
    }
    let p = Vec3::from_array(pos);
    let q = Quat::from_array(rot);
    if !p.is_finite() || !q.is_finite() {
        return None;
    }
    Some((p, q.normalize()))
}
