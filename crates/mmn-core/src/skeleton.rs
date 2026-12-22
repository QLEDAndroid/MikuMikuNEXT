//! Runtime skeleton hierarchy, forward kinematics (FK), and bone append/grant evaluation.

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Error returned when constructing or evaluating a [`Skeleton`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkeletonError {
    /// A bone references a parent or inherit source index outside `0..bones.len()`.
    IndexOutOfBounds {
        bone: usize,
        referenced: usize,
        len: usize,
    },
    /// A bone hierarchy contains a cycle.
    CycleDetected { bone: usize },
    /// Pose slice length does not match `skeleton.len()`.
    PoseLengthMismatch { expected: usize, actual: usize },
}

impl fmt::Display for SkeletonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IndexOutOfBounds {
                bone,
                referenced,
                len,
            } => write!(
                f,
                "bone {bone} references out-of-bounds bone {referenced} (len {len})"
            ),
            Self::CycleDetected { bone } => {
                write!(f, "cycle detected in bone hierarchy at bone {bone}")
            }
            Self::PoseLengthMismatch { expected, actual } => {
                write!(f, "pose length mismatch: expected {expected}, got {actual}")
            }
        }
    }
}

impl std::error::Error for SkeletonError {}

/// Rotation/translation inheritance ("Bone Append" / "Grant") matching PMX semantics.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BoneInherit {
    pub parent: usize,
    pub weight: f32,
    pub rotate: bool,
    pub translate: bool,
    pub local: bool,
}

/// Static bone definition in MMD model-local space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoneDef {
    pub name: String,
    pub parent: Option<usize>,
    pub bind_position: Vec3,
    pub deform_layer: i32,
    pub deform_after_physics: bool,
    pub inherit: Option<BoneInherit>,
}

impl BoneDef {
    /// Creates a basic bone with no inheritance, layer 0, before physics.
    pub fn new(name: impl Into<String>, parent: Option<usize>, bind_position: Vec3) -> Self {
        Self {
            name: name.into(),
            parent,
            bind_position,
            deform_layer: 0,
            deform_after_physics: false,
            inherit: None,
        }
    }
}

/// Per-frame local pose input for a single bone.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BonePose {
    pub translation: Vec3,
    pub rotation: Quat,
    pub morph_translation: Vec3,
    pub morph_rotation: Quat,
}

impl Default for BonePose {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            morph_translation: Vec3::ZERO,
            morph_rotation: Quat::IDENTITY,
        }
    }
}

/// Evaluated world and skinning matrices for a [`Skeleton`].
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonState {
    pub local_translations: Vec<Vec3>,
    pub local_rotations: Vec<Quat>,
    pub world_matrices: Vec<Mat4>,
    pub skin_matrices: Vec<Mat4>,
}

impl SkeletonState {
    /// Allocates identity buffers for `bone_count` bones.
    pub fn new(bone_count: usize) -> Self {
        Self {
            local_translations: vec![Vec3::ZERO; bone_count],
            local_rotations: vec![Quat::IDENTITY; bone_count],
            world_matrices: vec![Mat4::IDENTITY; bone_count],
            skin_matrices: vec![Mat4::IDENTITY; bone_count],
        }
    }

    /// Returns the world-space position of `bone`.
    #[inline]
    pub fn world_position(&self, bone: usize) -> Vec3 {
        self.world_matrices[bone].w_axis.truncate()
    }
}

/// Validated bone hierarchy with precomputed MMD deform evaluation order.
#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    bones: Vec<BoneDef>,
    rest_offsets: Vec<Vec3>,
    inv_bind_matrices: Vec<Mat4>,
    order_before_physics: Vec<usize>,
    order_after_physics: Vec<usize>,
}

impl Skeleton {
    /// Validates bone indices, detects cycles, and computes deform-layer topological order.
    pub fn new(bones: Vec<BoneDef>) -> Result<Self, SkeletonError> {
        let len = bones.len();
        for (i, bone) in bones.iter().enumerate() {
            if let Some(p) = bone.parent {
                if p >= len {
                    return Err(SkeletonError::IndexOutOfBounds {
                        bone: i,
                        referenced: p,
                        len,
                    });
                }
            }
            if let Some(inh) = bone.inherit {
                if inh.parent >= len {
                    return Err(SkeletonError::IndexOutOfBounds {
                        bone: i,
                        referenced: inh.parent,
                        len,
                    });
                }
            }
        }

        // Compute hierarchy depth to detect cycles and ensure parents precede children.
        let mut depths = vec![0usize; len];
        let mut state = vec![0u8; len]; // 0 = unvisited, 1 = visiting, 2 = done
        for i in 0..len {
            compute_depth(i, &bones, &mut state, &mut depths)?;
        }

        let rest_offsets = bones
            .iter()
            .map(|b| match b.parent {
                Some(p) => b.bind_position - bones[p].bind_position,
                None => b.bind_position,
            })
            .collect();

        let inv_bind_matrices = bones
            .iter()
            .map(|b| Mat4::from_translation(-b.bind_position))
            .collect();

        let mut order_before_physics = Vec::new();
        let mut order_after_physics = Vec::new();
        for (i, bone) in bones.iter().enumerate() {
            if bone.deform_after_physics {
                order_after_physics.push(i);
            } else {
                order_before_physics.push(i);
            }
        }

        let sort_key = |&idx: &usize| (bones[idx].deform_layer, depths[idx], idx);
        order_before_physics.sort_by_key(sort_key);
        order_after_physics.sort_by_key(sort_key);

        Ok(Self {
            bones,
            rest_offsets,
            inv_bind_matrices,
            order_before_physics,
            order_after_physics,
        })
    }

    pub fn len(&self) -> usize {
        self.bones.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }

    pub fn bones(&self) -> &[BoneDef] {
        &self.bones
    }

    pub fn order_before_physics(&self) -> &[usize] {
        &self.order_before_physics
    }

    pub fn order_after_physics(&self) -> &[usize] {
        &self.order_after_physics
    }

    /// Allocates a new [`SkeletonState`] and evaluates FK + Bone Append/Grant.
    pub fn evaluate_fk(
        &self,
        poses: &[BonePose],
        include_after_physics: bool,
    ) -> Result<SkeletonState, SkeletonError> {
        let mut state = SkeletonState::new(self.bones.len());
        self.evaluate_fk_into(poses, &mut state, include_after_physics)?;
        Ok(state)
    }

    /// Evaluates FK + Bone Append/Grant into an existing [`SkeletonState`].
    pub fn evaluate_fk_into(
        &self,
        poses: &[BonePose],
        state: &mut SkeletonState,
        include_after_physics: bool,
    ) -> Result<(), SkeletonError> {
        if poses.len() != self.bones.len() {
            return Err(SkeletonError::PoseLengthMismatch {
                expected: self.bones.len(),
                actual: poses.len(),
            });
        }
        if state.world_matrices.len() != self.bones.len() {
            *state = SkeletonState::new(self.bones.len());
        }

        for &idx in &self.order_before_physics {
            self.evaluate_single_bone(idx, poses, state);
        }
        if include_after_physics {
            for &idx in &self.order_after_physics {
                self.evaluate_single_bone(idx, poses, state);
            }
        }
        Ok(())
    }

    /// Evaluates FK + Bone Append/Grant interleaved with IK chains by `deform_layer`.
    ///
    /// Matches MMD's layer-by-layer evaluation order so models with multi-layer arm/twist/sleeve
    /// IK helpers inherit solved IK rotations instead of identity.
    pub fn evaluate_fk_and_ik_into(
        &self,
        poses: &[BonePose],
        chains: &[crate::ik::IkChain],
        state: &mut SkeletonState,
        include_after_physics: bool,
    ) -> Result<(), SkeletonError> {
        if poses.len() != self.bones.len() {
            return Err(SkeletonError::PoseLengthMismatch {
                expected: self.bones.len(),
                actual: poses.len(),
            });
        }
        if state.world_matrices.len() != self.bones.len() {
            *state = SkeletonState::new(self.bones.len());
        }
        if chains.is_empty() {
            return self.evaluate_fk_into(poses, state, include_after_physics);
        }
        self.eval_order_with_ik(&self.order_before_physics, false, poses, chains, state);
        if include_after_physics {
            self.eval_order_with_ik(&self.order_after_physics, true, poses, chains, state);
        }
        Ok(())
    }

    /// Evaluates only `transform_after_physics` bones (and their IK/grant) after rigid-body sync.
    pub fn evaluate_after_physics_into(
        &self,
        poses: &[BonePose],
        chains: &[crate::ik::IkChain],
        state: &mut SkeletonState,
    ) {
        if self.order_after_physics.is_empty()
            || poses.len() != self.bones.len()
            || state.world_matrices.len() != self.bones.len()
        {
            return;
        }
        if chains.is_empty() {
            for &idx in &self.order_after_physics {
                self.evaluate_single_bone(idx, poses, state);
            }
        } else {
            self.eval_order_with_ik(&self.order_after_physics, true, poses, chains, state);
        }
    }

    fn eval_order_with_ik(
        &self,
        order: &[usize],
        after_physics: bool,
        poses: &[BonePose],
        chains: &[crate::ik::IkChain],
        state: &mut SkeletonState,
    ) {
        let mut cursor = 0usize;
        while cursor < order.len() {
            let layer_start = cursor;
            let layer = self.bones[order[cursor]].deform_layer;
            while cursor < order.len() && self.bones[order[cursor]].deform_layer == layer {
                self.evaluate_single_bone(order[cursor], poses, state);
                cursor += 1;
            }
            let mut ran_ik = false;
            for chain in chains {
                if chain.ik_bone < self.bones.len() {
                    let ik_bone = &self.bones[chain.ik_bone];
                    if ik_bone.deform_after_physics == after_physics
                        && ik_bone.deform_layer == layer
                    {
                        crate::ik::solve_ik_chain(self, chain, state);
                        ran_ik = true;
                    }
                }
            }
            if ran_ik {
                // Re-evaluate grant/append bones (e.g. 左足D/右足D/左ひざD) and propagate
                // world/skin matrices in topological order after IK updates link bones.
                for &idx in &order[layer_start..cursor] {
                    if self.bones[idx].inherit.is_some() {
                        self.evaluate_single_bone(idx, poses, state);
                    } else if let Some(p) = self.bones[idx].parent {
                        let local_mat = Mat4::from_rotation_translation(
                            state.local_rotations[idx],
                            self.rest_offsets[idx] + state.local_translations[idx],
                        );
                        let world_mat = state.world_matrices[p] * local_mat;
                        state.world_matrices[idx] = world_mat;
                        state.skin_matrices[idx] = world_mat * self.inv_bind_matrices[idx];
                    }
                }
            }
        }
    }

    /// Recomputes world and skinning matrices for a bone and its descendants
    /// after an external local rotation/translation update (such as IK).
    pub fn update_world_from(&self, root_idx: usize, state: &mut SkeletonState) {
        if root_idx >= self.bones.len() || state.world_matrices.len() != self.bones.len() {
            return;
        }
        let parent_world = self.bones[root_idx]
            .parent
            .map_or(Mat4::IDENTITY, |p| state.world_matrices[p]);
        let local_mat = Mat4::from_rotation_translation(
            state.local_rotations[root_idx],
            self.rest_offsets[root_idx] + state.local_translations[root_idx],
        );
        let world_mat = parent_world * local_mat;
        state.world_matrices[root_idx] = world_mat;
        state.skin_matrices[root_idx] = world_mat * self.inv_bind_matrices[root_idx];

        // Propagate to all bones that descend from root_idx in deform order.
        for &idx in self
            .order_before_physics
            .iter()
            .chain(self.order_after_physics.iter())
        {
            if idx == root_idx {
                continue;
            }
            if let Some(p) = self.bones[idx].parent {
                if p == root_idx || self.is_descendant(p, root_idx) {
                    let lm = Mat4::from_rotation_translation(
                        state.local_rotations[idx],
                        self.rest_offsets[idx] + state.local_translations[idx],
                    );
                    let wm = state.world_matrices[p] * lm;
                    state.world_matrices[idx] = wm;
                    state.skin_matrices[idx] = wm * self.inv_bind_matrices[idx];
                }
            }
        }
    }

    /// Updates `world_matrices` and `skin_matrices` ONLY along an ordered top-down bone chain.
    /// Used inside CCD IK inner iterations to avoid full-skeleton traversal.
    pub fn update_world_chain(&self, chain_top_down: &[usize], state: &mut SkeletonState) {
        let bone_count = self.bones.len();
        if state.world_matrices.len() != bone_count {
            return;
        }
        for &idx in chain_top_down {
            if idx >= bone_count {
                continue;
            }
            let parent_world = self.bones[idx]
                .parent
                .map_or(Mat4::IDENTITY, |p| state.world_matrices[p]);
            let local_mat = Mat4::from_rotation_translation(
                state.local_rotations[idx],
                self.rest_offsets[idx] + state.local_translations[idx],
            );
            let world_mat = parent_world * local_mat;
            state.world_matrices[idx] = world_mat;
            state.skin_matrices[idx] = world_mat * self.inv_bind_matrices[idx];
        }
    }

    fn is_descendant(&self, mut bone: usize, ancestor: usize) -> bool {
        while let Some(p) = self.bones[bone].parent {
            if p == ancestor {
                return true;
            }
            bone = p;
        }
        false
    }

    fn evaluate_single_bone(&self, idx: usize, poses: &[BonePose], state: &mut SkeletonState) {
        let bone = &self.bones[idx];
        let pose = &poses[idx];

        let mut local_rot = (pose.rotation * pose.morph_rotation).normalize();
        let mut local_trans = pose.translation + pose.morph_translation;

        if let Some(inh) = bone.inherit {
            if inh.rotate && inh.weight != 0.0 {
                let src_rot = if inh.local {
                    poses[inh.parent].rotation
                } else {
                    state.local_rotations[inh.parent]
                };
                let grant = scale_quat(src_rot, inh.weight);
                local_rot = (local_rot * grant).normalize();
            }
            if inh.translate && inh.weight != 0.0 {
                let src_trans = if inh.local {
                    poses[inh.parent].translation
                } else {
                    state.local_translations[inh.parent]
                };
                local_trans += src_trans * inh.weight;
            }
        }

        state.local_rotations[idx] = local_rot;
        state.local_translations[idx] = local_trans;

        let local_mat =
            Mat4::from_rotation_translation(local_rot, self.rest_offsets[idx] + local_trans);
        let parent_world = bone
            .parent
            .map_or(Mat4::IDENTITY, |p| state.world_matrices[p]);
        let world_mat = parent_world * local_mat;
        state.world_matrices[idx] = world_mat;
        state.skin_matrices[idx] = world_mat * self.inv_bind_matrices[idx];
    }
}

fn compute_depth(
    idx: usize,
    bones: &[BoneDef],
    state: &mut [u8],
    depths: &mut [usize],
) -> Result<usize, SkeletonError> {
    match state[idx] {
        2 => return Ok(depths[idx]),
        1 => return Err(SkeletonError::CycleDetected { bone: idx }),
        _ => {}
    }
    state[idx] = 1;
    let d = match bones[idx].parent {
        Some(p) => compute_depth(p, bones, state, depths)? + 1,
        None => 0,
    };
    state[idx] = 2;
    depths[idx] = d;
    Ok(d)
}

/// Scales a unit quaternion's rotation angle by `weight` (supports negative and >1 weights).
#[inline]
pub(crate) fn scale_quat(q: Quat, weight: f32) -> Quat {
    let q = q.normalize();
    let (axis, angle) = q.to_axis_angle();
    if angle.abs() < 1e-6 {
        Quat::IDENTITY
    } else {
        Quat::from_axis_angle(axis, angle * weight).normalize()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn grant_bone_inherits_solved_ik_rotation_in_same_layer() {
        use crate::ik::{IkChain, IkLink};

        let mut d_thigh = BoneDef::new("left_thigh_d", None, Vec3::new(0.0, 10.0, 0.0));
        d_thigh.inherit = Some(BoneInherit {
            parent: 0,
            weight: 1.0,
            rotate: true,
            translate: false,
            local: false,
        });
        let bones = vec![
            BoneDef::new("left_thigh", None, Vec3::new(0.0, 10.0, 0.0)),
            BoneDef::new("left_knee", Some(0), Vec3::new(0.0, 5.0, 0.0)),
            BoneDef::new("left_ankle", Some(1), Vec3::new(0.0, 0.0, 0.0)),
            BoneDef::new("left_ik", None, Vec3::new(0.0, 0.0, 0.0)),
            d_thigh,
        ];
        let skel = Skeleton::new(bones).unwrap();
        let mut poses = vec![BonePose::default(); 5];
        // Pre-rotate thigh +90 deg forward (Project Diva X HD VMD convention).
        poses[0].rotation = Quat::from_rotation_x(FRAC_PI_2);
        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 40,
            limit_radians: 1.0,
            links: vec![
                IkLink {
                    bone: 1,
                    limits: None,
                },
                IkLink {
                    bone: 0,
                    limits: None,
                },
            ],
        };
        let mut state = SkeletonState::new(5);
        skel.evaluate_fk_and_ik_into(&poses, &[chain], &mut state, true)
            .unwrap();
        // D-bone must match the IK-solved thigh rotation, NOT the raw +90 deg FK pose.
        let dot = state.local_rotations[4].dot(state.local_rotations[0]).abs();
        assert!(
            dot > 0.9999,
            "D-bone did not inherit IK rotation (dot={dot})"
        );
    }

    #[test]
    fn fk_hierarchy_and_skin_matrix() {
        let bones = vec![
            BoneDef::new("root", None, Vec3::new(0.0, 10.0, 0.0)),
            BoneDef::new("child", Some(0), Vec3::new(0.0, 15.0, 0.0)),
        ];
        let skel = Skeleton::new(bones).unwrap();
        let mut poses = vec![BonePose::default(); 2];
        poses[0].rotation = Quat::from_rotation_z(-FRAC_PI_2);

        let state = skel.evaluate_fk(&poses, true).unwrap();
        let child_pos = state.world_position(1);
        assert!((child_pos - Vec3::new(5.0, 10.0, 0.0)).length() < 1e-4);

        // Transforming child's bind position by skin_matrix yields its new world position.
        let skinned = state.skin_matrices[1].transform_point3(Vec3::new(0.0, 15.0, 0.0));
        assert!((skinned - child_pos).length() < 1e-4);
    }

    #[test]
    fn bone_append_grant_rotation_and_translation() {
        let mut follower = BoneDef::new("follower", None, Vec3::ZERO);
        follower.inherit = Some(BoneInherit {
            parent: 0,
            weight: 0.5,
            rotate: true,
            translate: true,
            local: false,
        });
        let skel = Skeleton::new(vec![BoneDef::new("driver", None, Vec3::ZERO), follower]).unwrap();

        let mut poses = vec![BonePose::default(); 2];
        poses[0].rotation = Quat::from_rotation_y(FRAC_PI_2);
        poses[0].translation = Vec3::new(4.0, 0.0, 0.0);

        let state = skel.evaluate_fk(&poses, true).unwrap();
        assert!((state.local_translations[1] - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-5);
        let expected_rot = Quat::from_rotation_y(FRAC_PI_2 * 0.5);
        assert!(state.local_rotations[1].angle_between(expected_rot) < 1e-4);
    }

    #[test]
    fn deform_layer_and_after_physics_ordering() {
        let mut b0 = BoneDef::new("late_layer", None, Vec3::ZERO);
        b0.deform_layer = 2;
        let mut b1 = BoneDef::new("after_phys", None, Vec3::ZERO);
        b1.deform_after_physics = true;
        let b2 = BoneDef::new("early_layer", None, Vec3::ZERO);

        let skel = Skeleton::new(vec![b0, b1, b2]).unwrap();
        assert_eq!(skel.order_before_physics(), &[2, 0]);
        assert_eq!(skel.order_after_physics(), &[1]);
    }

    #[test]
    fn rejects_cycle_and_oob_parent() {
        let oob = Skeleton::new(vec![BoneDef::new("a", Some(3), Vec3::ZERO)]);
        assert!(matches!(oob, Err(SkeletonError::IndexOutOfBounds { .. })));

        let cyc = Skeleton::new(vec![
            BoneDef::new("a", Some(1), Vec3::ZERO),
            BoneDef::new("b", Some(0), Vec3::ZERO),
        ]);
        assert!(matches!(cyc, Err(SkeletonError::CycleDetected { .. })));
    }
}
