//! CCD Inverse Kinematics (IK) solver matching MMD/PMX chain & angle-limit semantics.

use glam::{EulerRot, Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::skeleton::{Skeleton, SkeletonState};

/// One link in an IK chain with optional Euler angle limits (radians, XYZ).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IkLink {
    pub bone: usize,
    pub limits: Option<(Vec3, Vec3)>,
}

/// PMX-style CCD IK chain definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IkChain {
    /// Target bone whose world position the effector tries to reach.
    pub ik_bone: usize,
    /// End-effector bone attached to the end of the chain (e.g., ankle).
    pub effector_bone: usize,
    /// Maximum CCD solver iterations.
    pub loop_count: u32,
    /// Maximum rotation angle (radians) applied per link per iteration.
    pub limit_radians: f32,
    /// Links ordered from child-most (nearest effector) to root-most.
    pub links: Vec<IkLink>,
}

/// Solves a single [`IkChain`] using Cyclic Coordinate Descent (CCD),
/// updating `state.local_rotations`, `state.world_matrices`, and `state.skin_matrices`.
pub fn solve_ik_chain(skeleton: &Skeleton, chain: &IkChain, state: &mut SkeletonState) {
    let bone_count = skeleton.len();
    if chain.ik_bone >= bone_count || chain.effector_bone >= bone_count {
        return;
    }

    let target_pos = state.world_position(chain.ik_bone);
    let max_step = chain.limit_radians.max(1e-4);

    // Precompute top-down bone paths from each link to `effector_bone` so inner CCD
    // iterations only update the 2..6 bones along the chain instead of all 400+ bones.
    let bones = skeleton.bones();
    let chain_paths: Vec<Option<Vec<usize>>> = chain
        .links
        .iter()
        .map(|link| {
            if link.bone >= bone_count {
                return None;
            }
            let mut path = Vec::with_capacity(8);
            let mut cur = Some(chain.effector_bone);
            let mut steps = 0usize;
            while let Some(b) = cur {
                path.push(b);
                if b == link.bone {
                    path.reverse();
                    return Some(path);
                }
                cur = bones[b].parent;
                steps += 1;
                if steps > bone_count {
                    break;
                }
            }
            None
        })
        .collect();

    let mut any_modified = false;
    for _ in 0..chain.loop_count {
        let eff_pos = state.world_position(chain.effector_bone);
        if eff_pos.distance_squared(target_pos) < 1e-8 {
            break;
        }

        for (link_idx, link) in chain.links.iter().enumerate() {
            if link.bone >= bone_count {
                continue;
            }
            let link_pos = state.world_position(link.bone);
            let eff_pos = state.world_position(chain.effector_bone);

            let to_eff = eff_pos - link_pos;
            let to_target = target_pos - link_pos;
            let len_eff = to_eff.length();
            let len_target = to_target.length();
            if len_eff < 1e-6 || len_target < 1e-6 {
                continue;
            }

            let dir_eff = to_eff / len_eff;
            let dir_target = to_target / len_target;

            let delta_world = clamped_rotation_arc(dir_eff, dir_target, max_step);
            let parent_rot = bones[link.bone].parent.map_or(Quat::IDENTITY, |p| {
                let (_, rot, _) = state.world_matrices[p].to_scale_rotation_translation();
                rot.normalize()
            });
            let delta_local = (parent_rot.inverse() * delta_world * parent_rot).normalize();
            let mut next_local = (delta_local * state.local_rotations[link.bone]).normalize();

            if let Some((min_rad, max_rad)) = link.limits {
                let (ex, ey, ez) = next_local.to_euler(EulerRot::XYZ);
                let cx = safe_clamp(ex, min_rad.x, max_rad.x);
                let cy = safe_clamp(ey, min_rad.y, max_rad.y);
                let cz = safe_clamp(ez, min_rad.z, max_rad.z);
                next_local = Quat::from_euler(EulerRot::XYZ, cx, cy, cz).normalize();
            }

            state.local_rotations[link.bone] = next_local;
            any_modified = true;
            if let Some(path) = &chain_paths[link_idx] {
                skeleton.update_world_chain(path, state);
            } else {
                skeleton.update_world_from(link.bone, state);
            }
        }
    }

    // Propagate once from the root-most link(s) so non-chain children (e.g. toes) stay updated.
    if any_modified {
        if let Some(root_most) = chain.links.last() {
            if root_most.bone < bone_count {
                skeleton.update_world_from(root_most.bone, state);
            }
        }
    }
}

/// Solves a single [`IkChain`] with FABRIK (Forward And Backward Reaching IK).
///
/// Joint positions are solved first, then converted to local rotations by
/// aligning each segment. Per-link angle limits are not applied. Degenerate
/// chains (empty, zero total length, non-finite) are left untouched.
#[allow(clippy::needless_range_loop)]
pub fn solve_fabrik_chain(skeleton: &Skeleton, chain: &IkChain, state: &mut SkeletonState) {
    let bone_count = skeleton.len();
    if chain.ik_bone >= bone_count
        || chain.effector_bone >= bone_count
        || chain.links.is_empty()
        || chain.links.iter().any(|l| l.bone >= bone_count)
    {
        return;
    }

    let joints: Vec<usize> = chain
        .links
        .iter()
        .rev()
        .map(|l| l.bone)
        .chain(std::iter::once(chain.effector_bone))
        .collect();
    let mut pos: Vec<Vec3> = joints.iter().map(|&b| state.world_position(b)).collect();
    let target = state.world_position(chain.ik_bone);
    if !target.is_finite() || pos.iter().any(|p| !p.is_finite()) {
        return;
    }
    let n = pos.len();
    let lens: Vec<f32> = pos.windows(2).map(|w| w[0].distance(w[1])).collect();
    let total: f32 = lens.iter().sum();
    if total < 1e-6 {
        return;
    }

    let root = pos[0];
    if root.distance(target) >= total {
        for i in 0..n - 1 {
            let dir = (target - pos[i]).normalize_or_zero();
            pos[i + 1] = pos[i] + dir * lens[i];
        }
    } else {
        for _ in 0..chain.loop_count.max(1) {
            if pos[n - 1].distance(target) < 1e-5 {
                break;
            }
            pos[n - 1] = target;
            for i in (0..n - 1).rev() {
                let dir = (pos[i] - pos[i + 1]).normalize_or_zero();
                pos[i] = pos[i + 1] + dir * lens[i];
            }
            pos[0] = root;
            for i in 0..n - 1 {
                let dir = (pos[i + 1] - pos[i]).normalize_or_zero();
                pos[i + 1] = pos[i] + dir * lens[i];
            }
        }
    }

    for i in 0..n - 1 {
        let bone = joints[i];
        let cur = state.world_position(joints[i + 1]) - state.world_position(bone);
        let want = pos[i + 1] - pos[i];
        let (cl, wl) = (cur.length(), want.length());
        if cl < 1e-6 || wl < 1e-6 {
            continue;
        }
        let delta_world = Quat::from_rotation_arc(cur / cl, want / wl);
        let parent_rot = skeleton.bones()[bone].parent.map_or(Quat::IDENTITY, |p| {
            let (_, rot, _) = state.world_matrices[p].to_scale_rotation_translation();
            rot.normalize()
        });
        let delta_local = (parent_rot.inverse() * delta_world * parent_rot).normalize();
        let next = (delta_local * state.local_rotations[bone]).normalize();
        if next.is_finite() {
            state.local_rotations[bone] = next;
            skeleton.update_world_from(bone, state);
        }
    }
}

/// Solves all IK chains in order.
pub fn solve_all_ik(skeleton: &Skeleton, chains: &[IkChain], state: &mut SkeletonState) {
    for chain in chains {
        solve_ik_chain(skeleton, chain, state);
    }
}

/// `f32::clamp` panics when `min > max` or either bound is NaN; IK limits come
/// from untrusted model files, so this variant never panics.
#[inline]
fn safe_clamp(value: f32, lo: f32, hi: f32) -> f32 {
    if lo.is_nan() || hi.is_nan() || lo > hi {
        return value;
    }
    value.clamp(lo, hi)
}

#[inline]
fn clamped_rotation_arc(from: Vec3, to: Vec3, max_angle: f32) -> Quat {
    let q = Quat::from_rotation_arc(from, to);
    let (axis, angle) = q.to_axis_angle();
    if angle.abs() < 1e-6 {
        Quat::IDENTITY
    } else if angle > max_angle {
        Quat::from_axis_angle(axis, max_angle)
    } else {
        q
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skeleton::{BoneDef, BonePose};
    use std::f32::consts::PI;

    fn leg_skeleton() -> Skeleton {
        // 0: hip (0, 10, 0), 1: knee (0, 5, 0), 2: ankle (0, 0, 0), 3: ik_target (0, 2, 2)
        Skeleton::new(vec![
            BoneDef::new("hip", None, Vec3::new(0.0, 10.0, 0.0)),
            BoneDef::new("knee", Some(0), Vec3::new(0.0, 5.0, 0.0)),
            BoneDef::new("ankle", Some(1), Vec3::new(0.0, 0.0, 0.0)),
            BoneDef::new("ik_target", None, Vec3::new(0.0, 0.0, 0.0)),
        ])
        .unwrap()
    }

    #[test]
    fn two_bone_ik_reaches_reachable_target() {
        let skel = leg_skeleton();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.0, 2.0, 3.0);
        let mut state = skel.evaluate_fk(&poses, true).unwrap();

        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 40,
            limit_radians: 0.5,
            links: vec![
                IkLink {
                    bone: 1,
                    limits: Some((Vec3::new(-PI, 0.0, 0.0), Vec3::new(0.0, 0.0, 0.0))),
                },
                IkLink {
                    bone: 0,
                    limits: None,
                },
            ],
        };

        solve_ik_chain(&skel, &chain, &mut state);
        let eff = state.world_position(2);
        let target = state.world_position(3);
        assert!(
            eff.distance(target) < 1e-2,
            "expected effector {eff:?} near target {target:?}"
        );
    }

    #[test]
    fn fabrik_reaches_reachable_target_within_1e_3() {
        let skel = leg_skeleton();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.0, 2.0, 3.0);
        let mut state = skel.evaluate_fk(&poses, true).unwrap();
        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 64,
            limit_radians: 0.5,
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
        solve_fabrik_chain(&skel, &chain, &mut state);
        let eff = state.world_position(2);
        let target = state.world_position(3);
        assert!(
            eff.distance(target) < 1e-3,
            "effector {eff:?} target {target:?}"
        );
    }

    #[test]
    fn fabrik_degenerate_chains_stay_finite() {
        // All bones coincident: zero-length chain.
        let skel = Skeleton::new(vec![
            BoneDef::new("a", None, Vec3::ZERO),
            BoneDef::new("b", Some(0), Vec3::ZERO),
            BoneDef::new("c", Some(1), Vec3::ZERO),
            BoneDef::new("t", None, Vec3::new(1.0, 1.0, 1.0)),
        ])
        .unwrap();
        let poses = vec![BonePose::default(); 4];
        let mut state = skel.evaluate_fk(&poses, true).unwrap();
        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 8,
            limit_radians: 0.5,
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
        solve_fabrik_chain(&skel, &chain, &mut state);
        // Empty chain and out-of-range indices are no-ops.
        let empty = IkChain {
            links: vec![],
            ..chain.clone()
        };
        solve_fabrik_chain(&skel, &empty, &mut state);
        let oob = IkChain {
            effector_bone: 99,
            ..chain
        };
        solve_fabrik_chain(&skel, &oob, &mut state);
        for i in 0..4 {
            assert!(state.world_position(i).is_finite());
            assert!(state.local_rotations[i].is_finite());
        }
    }

    #[test]
    fn inverted_or_nan_limits_do_not_panic() {
        let skel = leg_skeleton();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.0, 2.0, 3.0);
        let mut state = skel.evaluate_fk(&poses, true).unwrap();
        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 4,
            limit_radians: 0.5,
            links: vec![
                IkLink {
                    bone: 1,
                    limits: Some((Vec3::splat(1.0), Vec3::splat(-1.0))),
                },
                IkLink {
                    bone: 0,
                    limits: Some((Vec3::splat(f32::NAN), Vec3::ZERO)),
                },
            ],
        };
        solve_ik_chain(&skel, &chain, &mut state);
        assert!(state.world_position(2).is_finite());
    }

    #[test]
    fn knee_angle_limits_are_enforced() {
        let skel = leg_skeleton();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(0.0, 2.0, -3.0);
        let mut state = skel.evaluate_fk(&poses, true).unwrap();

        let min_lim = Vec3::new(-2.5, 0.0, 0.0);
        let max_lim = Vec3::new(-0.1, 0.0, 0.0);
        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 20,
            limit_radians: 0.5,
            links: vec![
                IkLink {
                    bone: 1,
                    limits: Some((min_lim, max_lim)),
                },
                IkLink {
                    bone: 0,
                    limits: None,
                },
            ],
        };

        solve_ik_chain(&skel, &chain, &mut state);
        let (ex, ey, ez) = state.local_rotations[1].to_euler(EulerRot::XYZ);
        assert!(ex >= min_lim.x - 1e-4 && ex <= max_lim.x + 1e-4);
        assert!(ey.abs() < 1e-4);
        assert!(ez.abs() < 1e-4);
    }

    #[test]
    fn unreachable_target_extends_toward_goal_without_nan() {
        let skel = leg_skeleton();
        let mut poses = vec![BonePose::default(); 4];
        poses[3].translation = Vec3::new(15.0, 10.0, 0.0);
        let mut state = skel.evaluate_fk(&poses, true).unwrap();

        let chain = IkChain {
            ik_bone: 3,
            effector_bone: 2,
            loop_count: 30,
            limit_radians: 0.5,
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

        solve_ik_chain(&skel, &chain, &mut state);
        let eff = state.world_position(2);
        assert!(eff.is_finite());
        // Total leg length is 10.0 from hip (0, 10, 0); effector should extend along +X.
        assert!((eff - Vec3::new(10.0, 10.0, 0.0)).length() < 0.2);
    }
}
