//! Offline physics-to-VMD baking for dynamic and `DynamicBonePos` bones.

use std::collections::HashSet;

use glam::{Mat4, Vec3};
use mmn_core::{BonePose, Skeleton, SkeletonState};
use mmn_formats::pmx::{PmxJoint, PmxRigidBody};
use mmn_formats::vmd::{VmdBoneFrame, VmdModel, MODEL_NAME_BYTES};

use crate::types::{BodyMode, PhysicsConfig, PhysicsError};
use crate::{JoltPhysicsWorld, PmxPhysicsRig};

/// Configuration for offline physics-to-VMD baking.
#[derive(Debug, Clone, Copy)]
pub struct BakeConfig {
    /// Number of 30 fps animation frames to bake (`0..frames`).
    pub frames: u32,
    /// Physics simulation rate in Hz (default: `120` Hz = 4 substeps per 30 fps frame).
    pub physics_hz: u32,
    /// Gravity along Y in m/s^2 (default: `-9.81`).
    pub gravity_y: f32,
}

impl Default for BakeConfig {
    fn default() -> Self {
        Self {
            frames: 120,
            physics_hz: 120,
            gravity_y: -9.81,
        }
    }
}

/// Standard MMD linear Bezier interpolation grid (`(20, 20) -> (107, 107)`).
fn default_vmd_interpolation() -> [u8; 64] {
    let mut grid = [0u8; 64];
    for (i, byte) in grid.iter_mut().enumerate() {
        *byte = match i % 4 {
            0 | 1 => 20,
            _ => 107,
        };
    }
    grid
}

/// Truncates `text` on a valid UTF-8 character boundary so its Shift-JIS encoding
/// is at most `max_bytes` bytes.
fn truncate_shift_jis(text: &str, max_bytes: usize) -> String {
    let mut end = 0usize;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&text[..next]);
        if had_errors || encoded.len() > max_bytes {
            break;
        }
        end = next;
    }
    text[..end].to_owned()
}

/// Steps `0..config.frames` at `config.physics_hz` and bakes dynamic bone transforms
/// into a [`VmdModel`].
///
/// When `input_motion` is provided, all non-physics bone keyframes and all morph,
/// camera, light, self-shadow, and IK keyframes for frames `< config.frames` are
/// preserved alongside the newly baked physics bone keyframes.
pub fn bake_physics_to_vmd<F>(
    model_name: impl Into<String>,
    skeleton: &Skeleton,
    pmx_bodies: &[PmxRigidBody],
    pmx_joints: &[PmxJoint],
    config: BakeConfig,
    input_motion: Option<&VmdModel>,
    mut pose_at_frame: F,
) -> Result<VmdModel, PhysicsError>
where
    F: FnMut(u32) -> Vec<BonePose>,
{
    let phys_cfg = PhysicsConfig {
        fixed_timestep_hz: config.physics_hz.max(30),
        gravity_y: config.gravity_y,
        enable_soft_body: false,
    };
    let mut world = JoltPhysicsWorld::new(phys_cfg)?;
    world.set_solver_iterations(12, 8);
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, pmx_bodies, pmx_joints, skeleton)?;

    let substeps_per_frame = (phys_cfg.fixed_timestep_hz / 30).max(1);
    let mut state = SkeletonState::new(skeleton.len());
    let mut bone_frames = Vec::new();
    let mut physics_bone_names = HashSet::new();
    let interp = default_vmd_interpolation();

    for frame in 0..config.frames {
        let mut poses = pose_at_frame(frame);
        if poses.len() != skeleton.len() {
            poses.resize(skeleton.len(), BonePose::default());
        }
        let _ = skeleton.evaluate_fk_into(&poses, &mut state, true);

        if frame == 0 {
            rig.reset_to_pose(&mut world, &state);
        }
        rig.sync_before_physics_with_dt(&mut world, &state, 1.0 / 30.0);
        for _ in 0..substeps_per_frame {
            world.step_single();
        }
        rig.sync_after_physics(&mut world, skeleton, &mut state);

        let mut emitted_bones = HashSet::new();
        for (_, bone_opt, mode) in rig.bound_bodies() {
            if mode == BodyMode::Kinematic {
                continue;
            }
            let Some(bone_idx) = bone_opt else {
                continue;
            };
            if bone_idx >= skeleton.len() || !emitted_bones.insert(bone_idx) {
                continue;
            }

            let bone_def = &skeleton.bones()[bone_idx];
            physics_bone_names.insert(bone_def.name.clone());
            let parent_world = bone_def
                .parent
                .map_or(Mat4::IDENTITY, |p| state.world_matrices[p]);
            let local_mat = parent_world.inverse() * state.world_matrices[bone_idx];
            if !local_mat.is_finite() {
                continue;
            }
            let (_, local_rot, local_pos) = local_mat.to_scale_rotation_translation();
            let rest_offset = bone_def.parent.map_or(bone_def.bind_position, |p| {
                bone_def.bind_position - skeleton.bones()[p].bind_position
            });
            let translation = if mode == BodyMode::DynamicBonePos {
                Vec3::ZERO
            } else {
                local_pos - rest_offset
            };

            if !translation.is_finite() || !local_rot.is_finite() {
                continue;
            }

            bone_frames.push(VmdBoneFrame {
                name: bone_def.name.clone(),
                frame,
                position: translation.to_array(),
                rotation: local_rot.normalize().to_array(),
                interpolation: interp,
            });
        }
    }

    let (morph_frames, camera_frames, light_frames, self_shadow_frames, ik_frames) =
        if let Some(src) = input_motion {
            for kf in &src.bone_frames {
                if kf.frame < config.frames && !physics_bone_names.contains(&kf.name) {
                    bone_frames.push(kf.clone());
                }
            }
            (
                src.morph_frames
                    .iter()
                    .filter(|kf| kf.frame < config.frames)
                    .cloned()
                    .collect(),
                src.camera_frames
                    .iter()
                    .filter(|kf| kf.frame < config.frames)
                    .cloned()
                    .collect(),
                src.light_frames
                    .iter()
                    .filter(|kf| kf.frame < config.frames)
                    .cloned()
                    .collect(),
                src.self_shadow_frames
                    .iter()
                    .filter(|kf| kf.frame < config.frames)
                    .cloned()
                    .collect(),
                src.ik_frames
                    .iter()
                    .filter(|kf| kf.frame < config.frames)
                    .cloned()
                    .collect(),
            )
        } else {
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new())
        };

    bone_frames.sort_by(|a, b| a.frame.cmp(&b.frame).then_with(|| a.name.cmp(&b.name)));

    let raw_name: String = model_name.into();
    Ok(VmdModel {
        model_name: truncate_shift_jis(&raw_name, MODEL_NAME_BYTES),
        bone_frames,
        morph_frames,
        camera_frames,
        light_frames,
        self_shadow_frames,
        ik_frames,
    })
}
