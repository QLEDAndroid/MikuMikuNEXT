//! Adapter mapping PMX rigid bodies and 6-DOF spring joints into [`JoltPhysicsWorld`]
//! and synchronizing transforms with [`mmn_core::SkeletonState`].

use glam::{EulerRot, Mat4, Quat, Vec3};
use mmn_core::{
    jolt_to_mmd_position, mmd_to_jolt_position, Skeleton, SkeletonState, MMD_TO_METERS,
};
use mmn_formats::pmx::{
    PmxJoint, PmxRigidBody, RIGID_BODY_SHAPE_BOX, RIGID_BODY_SHAPE_CAPSULE, RIGID_BODY_SHAPE_SPHERE,
};

use crate::types::{
    BodyHandle, BodyMode, ColliderShape, Joint6DofConfig, PhysicsError, RigidBodyConfig,
};
use crate::JoltPhysicsWorld;

/// Converts PMX/Bullet per-second retention damping `d` (`(1 - d)^dt` semantics)
/// into Jolt's continuous exponential damping rate `-ln(1 - d)`, capped at `6.0`
/// for calm, weighted MMD-like damping without freezing hair/scarf tails horizontally.
#[inline]
pub fn pmx_damping_to_jolt(d: f32) -> f32 {
    if !d.is_finite() {
        return 0.0;
    }
    (-(1.0 - d.clamp(0.0, 0.998)).ln()).clamp(0.0, 6.0)
}

/// Converts an MMD left-handed quaternion into Jolt right-handed space (Z-mirrored).
#[inline]
pub fn mmd_quat_to_jolt(q: Quat) -> Quat {
    Quat::from_xyzw(-q.x, -q.y, q.z, q.w).normalize()
}

/// Converts a Jolt right-handed quaternion back into MMD left-handed space (Z-mirrored).
#[inline]
pub fn jolt_quat_to_mmd(q: Quat) -> Quat {
    Quat::from_xyzw(-q.x, -q.y, q.z, q.w).normalize()
}

/// Converts MMD Euler angles `(rx, ry, rz)` in radians to a Jolt quaternion.
#[inline]
pub fn mmd_euler_to_jolt_quat(euler_rad: [f32; 3]) -> Quat {
    let q_mmd = Quat::from_euler(EulerRot::YXZ, euler_rad[1], euler_rad[0], euler_rad[2]);
    mmd_quat_to_jolt(q_mmd)
}

#[derive(Debug, Clone, Copy)]
struct BoundRigidBody {
    handle: BodyHandle,
    bone_index: Option<usize>,
    mode: BodyMode,
    body_in_bone: Mat4,
    bone_in_body: Mat4,
}

#[derive(Debug, Clone, Copy)]
struct LockedJointAnchor {
    joint_index: usize,
    body_a: BodyHandle,
    body_b: BodyHandle,
    anchor_in_a: Vec3,
    anchor_in_b: Vec3,
    body_b_is_dynamic: bool,
}

/// Bound PMX rigid-body and joint rig inside a [`JoltPhysicsWorld`].
#[derive(Debug, Default)]
pub struct PmxPhysicsRig {
    bodies: Vec<BoundRigidBody>,
    locked_joints: Vec<LockedJointAnchor>,
    joint_count: usize,
    topo_order: Vec<usize>,
    bone_to_body: Vec<Option<usize>>,
    updated_scratch: Vec<bool>,
}

/// Returns skeleton bone indices in parent-before-child topological order.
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

impl PmxPhysicsRig {
    /// Creates all PMX rigid bodies and 6-DOF spring joints in `world`.
    pub fn from_pmx(
        world: &mut JoltPhysicsWorld,
        pmx_bodies: &[PmxRigidBody],
        pmx_joints: &[PmxJoint],
        skeleton: &Skeleton,
    ) -> Result<Self, PhysicsError> {
        let mut bodies = Vec::with_capacity(pmx_bodies.len());

        for rb in pmx_bodies {
            let shape = match rb.shape {
                RIGID_BODY_SHAPE_SPHERE => ColliderShape::Sphere {
                    radius: rb.size[0] * MMD_TO_METERS,
                },
                RIGID_BODY_SHAPE_BOX => ColliderShape::Box {
                    half_extents: Vec3::from_array(rb.size) * MMD_TO_METERS,
                },
                RIGID_BODY_SHAPE_CAPSULE => ColliderShape::Capsule {
                    radius: rb.size[0] * MMD_TO_METERS,
                    half_height: rb.size[1] * 0.5 * MMD_TO_METERS,
                },
                _ => return Err(PhysicsError::InvalidBody),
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

            let cfg = RigidBodyConfig {
                shape,
                position: mmd_to_jolt_position(mmd_pos),
                rotation: mmd_quat_to_jolt(mmd_rot),
                mode,
                mass: rb.mass,
                linear_damping: pmx_damping_to_jolt(rb.linear_damping).min(1.8),
                angular_damping: pmx_damping_to_jolt(rb.angular_damping).min(3.0),
                restitution: rb.restitution,
                friction: rb.friction,
                collision_group: rb.group,
                collision_mask: rb.non_collision_mask,
            };

            let handle = world.add_rigid_body(&cfg)?;

            let bone_index = rb
                .bone
                .map(|idx| idx as usize)
                .filter(|&i| i < skeleton.len());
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

            bodies.push(BoundRigidBody {
                handle,
                bone_index,
                mode,
                body_in_bone,
                bone_in_body,
            });
        }

        let mut joint_count = 0usize;
        let mut locked_joints = Vec::new();
        for (joint_index, j) in pmx_joints.iter().enumerate() {
            let a = j.rigid_body_a as usize;
            let b = j.rigid_body_b as usize;
            if a >= bodies.len() || b >= bodies.len() || a == b {
                continue;
            }
            if bodies[a].mode == BodyMode::Kinematic && bodies[b].mode == BodyMode::Kinematic {
                continue;
            }

            let joint_pos_jolt = mmd_to_jolt_position(Vec3::from_array(j.position));
            let joint_cfg = Joint6DofConfig {
                body_a: bodies[a].handle,
                body_b: bodies[b].handle,
                position: joint_pos_jolt,
                rotation: mmd_euler_to_jolt_quat(j.rotation),
                position_min: Vec3::new(
                    j.position_min[0] * MMD_TO_METERS,
                    j.position_min[1] * MMD_TO_METERS,
                    -j.position_max[2] * MMD_TO_METERS,
                ),
                position_max: Vec3::new(
                    j.position_max[0] * MMD_TO_METERS,
                    j.position_max[1] * MMD_TO_METERS,
                    -j.position_min[2] * MMD_TO_METERS,
                ),
                rotation_min: Vec3::new(-j.rotation_max[0], -j.rotation_max[1], j.rotation_min[2]),
                rotation_max: Vec3::new(-j.rotation_min[0], -j.rotation_min[1], j.rotation_max[2]),
                position_spring: Vec3::from_array(j.position_spring),
                rotation_spring: Vec3::from_array(j.rotation_spring),
            };

            if world.add_joint_6dof(&joint_cfg).is_ok() {
                joint_count += 1;
                let linear_locked = (0..3).all(|axis| {
                    (j.position_max[axis] - j.position_min[axis]).abs() < 1e-5
                        && j.position_min[axis].abs() < 1e-5
                });
                if linear_locked {
                    if let (Ok((pa, ra)), Ok((pb, rb))) = (
                        world.get_body_transform(bodies[a].handle),
                        world.get_body_transform(bodies[b].handle),
                    ) {
                        locked_joints.push(LockedJointAnchor {
                            joint_index,
                            body_a: bodies[a].handle,
                            body_b: bodies[b].handle,
                            anchor_in_a: ra.inverse() * (joint_pos_jolt - pa),
                            anchor_in_b: rb.inverse() * (joint_pos_jolt - pb),
                            body_b_is_dynamic: bodies[b].mode == BodyMode::Dynamic,
                        });
                    }
                }
            }
        }

        world.optimize_broadphase();

        let bone_count = skeleton.len();
        let topo_order = bone_topo_order(skeleton);
        let mut bone_to_body = vec![None; bone_count];
        for (body_idx, body) in bodies.iter().enumerate() {
            if body.mode == BodyMode::Kinematic {
                continue;
            }
            if let Some(bone_idx) = body.bone_index {
                if bone_idx < bone_count {
                    bone_to_body[bone_idx] = Some(body_idx);
                }
            }
        }
        let updated_scratch = vec![false; bone_count];

        Ok(Self {
            bodies,
            locked_joints,
            joint_count,
            topo_order,
            bone_to_body,
            updated_scratch,
        })
    }

    /// Number of bound rigid bodies.
    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }

    /// Number of active 6-DOF joints created.
    pub fn joint_count(&self) -> usize {
        self.joint_count
    }

    /// Computes the maximum anchor separation (in MMD units) across all linear-locked 6-DOF joints.
    pub fn locked_joint_max_stretch(&self, world: &JoltPhysicsWorld) -> f32 {
        self.locked_joint_max_stretch_detail(world).0
    }

    /// Computes `(max_stretch_mmd, worst_pmx_joint_index)` across all linear-locked 6-DOF joints.
    pub fn locked_joint_max_stretch_detail(
        &self,
        world: &JoltPhysicsWorld,
    ) -> (f32, Option<usize>) {
        let mut max_stretch = 0.0f32;
        let mut worst_joint = None;
        for j in &self.locked_joints {
            let (Ok((pa, ra)), Ok((pb, rb))) = (
                world.get_body_transform(j.body_a),
                world.get_body_transform(j.body_b),
            ) else {
                continue;
            };
            let wa = pa + ra * j.anchor_in_a;
            let wb = pb + rb * j.anchor_in_b;
            let sep_mmd = (wa - wb).length() / MMD_TO_METERS;
            if sep_mmd.is_finite() && sep_mmd > max_stretch {
                max_stretch = sep_mmd;
                worst_joint = Some(j.joint_index);
            }
        }
        (max_stretch, worst_joint)
    }

    /// Projects dynamic bodies on linear-locked joints back toward body A's anchor
    /// when fast VMD drops/cuts cause separation exceeding `0.65` MMD units.
    pub fn clamp_locked_joints(&self, world: &mut JoltPhysicsWorld) {
        let max_sep_m = 0.65 * MMD_TO_METERS;
        let target_sep_m = 0.50 * MMD_TO_METERS;
        for j in &self.locked_joints {
            if !j.body_b_is_dynamic {
                continue;
            }
            let (Ok((pa, ra)), Ok((pb, rb))) = (
                world.get_body_transform(j.body_a),
                world.get_body_transform(j.body_b),
            ) else {
                continue;
            };
            let wa = pa + ra * j.anchor_in_a;
            let wb = pb + rb * j.anchor_in_b;
            let delta = wb - wa;
            let dist = delta.length();
            if dist.is_finite() && dist > max_sep_m && dist > 1e-6 {
                let new_pb = wa + (delta / dist) * target_sep_m - rb * j.anchor_in_b;
                if new_pb.is_finite() {
                    let _ = world.set_body_transform(j.body_b, new_pb, rb);
                }
            }
        }
    }

    /// Returns the opaque handle of body `index`, if in bounds.
    pub fn body_handle(&self, index: usize) -> Option<BodyHandle> {
        self.bodies.get(index).map(|b| b.handle)
    }

    /// Returns an iterator of `(handle, bone_index, mode)` for all bound bodies.
    pub(crate) fn bound_bodies(
        &self,
    ) -> impl Iterator<Item = (BodyHandle, Option<usize>, BodyMode)> + '_ {
        self.bodies.iter().map(|b| (b.handle, b.bone_index, b.mode))
    }

    /// Teleports all rigid bodies to match `state` and zeros their velocities.
    ///
    /// Prevents timeline-scrub or pose-jump explosions.
    pub fn reset_to_pose(&self, world: &mut JoltPhysicsWorld, state: &SkeletonState) {
        for body in &self.bodies {
            let Some(bone_idx) = body.bone_index else {
                continue;
            };
            if bone_idx >= state.world_matrices.len() {
                continue;
            }
            let body_mmd_world = state.world_matrices[bone_idx] * body.body_in_bone;
            if !body_mmd_world.is_finite() {
                continue;
            }
            let (_, rot_mmd, pos_mmd) = body_mmd_world.to_scale_rotation_translation();
            let _ = world.reset_body_transform(
                body.handle,
                mmd_to_jolt_position(pos_mmd),
                mmd_quat_to_jolt(rot_mmd),
            );
        }
    }

    /// Pushes kinematic body targets via `MoveKinematic` over `world.config().fixed_dt()`.
    pub fn sync_before_physics(&self, world: &mut JoltPhysicsWorld, state: &SkeletonState) {
        let dt = world.config().fixed_dt();
        self.sync_before_physics_with_dt(world, state, dt);
    }

    /// Pushes kinematic body targets via `MoveKinematic` over `dt_seconds`.
    ///
    /// Only `BodyMode::Kinematic` bodies are driven before stepping; `Dynamic` and
    /// `DynamicBonePos` bodies evolve freely under gravity and joint constraints.
    pub fn sync_before_physics_with_dt(
        &self,
        world: &mut JoltPhysicsWorld,
        state: &SkeletonState,
        dt_seconds: f32,
    ) {
        let dt = dt_seconds.max(1e-4);
        for body in &self.bodies {
            if body.mode != BodyMode::Kinematic {
                continue;
            }
            let Some(bone_idx) = body.bone_index else {
                continue;
            };
            if bone_idx >= state.world_matrices.len() {
                continue;
            }
            let body_mmd_world = state.world_matrices[bone_idx] * body.body_in_bone;
            if !body_mmd_world.is_finite() {
                continue;
            }
            let (_, rot_mmd, pos_mmd) = body_mmd_world.to_scale_rotation_translation();
            let target_pos = mmd_to_jolt_position(pos_mmd);
            let target_rot = mmd_quat_to_jolt(rot_mmd);
            let is_jump_cut = world
                .get_body_transform(body.handle)
                .is_ok_and(|(cur_pos, _)| (target_pos - cur_pos).length() > 4.0 * MMD_TO_METERS);
            if is_jump_cut {
                let _ = world.reset_body_transform(body.handle, target_pos, target_rot);
            } else {
                let _ = world.move_kinematic(body.handle, target_pos, target_rot, dt);
            }
        }
    }

    /// Pulls dynamic rigid-body transforms from Jolt into `state` after stepping physics.
    ///
    /// Walks precomputed parent-before-child topological order with zero per-frame heap
    /// allocations. Anchors [`BodyMode::DynamicBonePos`] bones to their updated parent
    /// and writes the anchored position back into Jolt. For [`BodyMode::Dynamic`] bones,
    /// clamps separation from their parent to `<= 1.05 * rest_bone_length` and writes back
    /// to Jolt when clamped to prevent rubber-band stretching. Propagates updated transforms
    /// to non-physics child bones so scarf/hair tips follow their physics parent.
    pub fn sync_after_physics(
        &mut self,
        world: &mut JoltPhysicsWorld,
        skeleton: &Skeleton,
        state: &mut SkeletonState,
    ) {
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
                let Ok((jolt_pos, jolt_rot)) = world.get_body_transform(body.handle) else {
                    continue;
                };
                let body_mmd_pos = jolt_to_mmd_position(jolt_pos);
                let body_mmd_rot = jolt_quat_to_mmd(jolt_rot);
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
                        let anchored_body_pos =
                            (bone_mmd_world * body.body_in_bone).w_axis.truncate();
                        if anchored_body_pos.is_finite() {
                            let _ = world.set_body_transform(
                                body.handle,
                                mmd_to_jolt_position(anchored_body_pos),
                                jolt_rot,
                            );
                        }
                    }
                } else if body.mode == BodyMode::Dynamic {
                    if let Some(parent_idx) = bones[bone_idx].parent {
                        if parent_idx < state.world_matrices.len() {
                            let parent_pos = state.world_matrices[parent_idx].w_axis.truncate();
                            let child_pos = bone_mmd_world.w_axis.truncate();
                            let rest_len = (bones[bone_idx].bind_position
                                - bones[parent_idx].bind_position)
                                .length();
                            let max_len = rest_len * 1.05;
                            let delta = child_pos - parent_pos;
                            let dist = delta.length();
                            if rest_len > 1e-4 && dist.is_finite() && dist > max_len {
                                let clamped_pos = parent_pos + delta * (max_len / dist);
                                bone_mmd_world.w_axis = clamped_pos.extend(1.0);
                                let clamped_body_pos =
                                    (bone_mmd_world * body.body_in_bone).w_axis.truncate();
                                if clamped_body_pos.is_finite() {
                                    let _ = world.set_body_transform(
                                        body.handle,
                                        mmd_to_jolt_position(clamped_body_pos),
                                        jolt_rot,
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
                let bind_pos = bones[bone_idx].bind_position;
                state.skin_matrices[bone_idx] = bone_mmd_world * Mat4::from_translation(-bind_pos);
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
                    let bind_pos = bones[bone_idx].bind_position;
                    state.skin_matrices[bone_idx] =
                        bone_mmd_world * Mat4::from_translation(-bind_pos);
                    self.updated_scratch[bone_idx] = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pmx_damping_converts_to_jolt_continuous_rate() {
        assert!((pmx_damping_to_jolt(0.0) - 0.0).abs() < 1e-6);
        assert!((pmx_damping_to_jolt(0.5) - std::f32::consts::LN_2).abs() < 1e-4);
        assert!(pmx_damping_to_jolt(0.95) > 2.9);
        assert!(pmx_damping_to_jolt(1.0) <= 6.0);
        assert_eq!(pmx_damping_to_jolt(f32::NAN), 0.0);
    }
}
