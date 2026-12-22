use glam::{Quat, Vec3};
use mmn_core::{BoneDef, BonePose, Skeleton};
use mmn_formats::pmx::{PmxJoint, PmxRigidBody, RIGID_BODY_SHAPE_BOX, RIGID_BODY_SHAPE_SPHERE};

use crate::{
    BodyMode, ColliderShape, Joint6DofConfig, JoltPhysicsWorld, PhysicsConfig, PhysicsWorld,
    PmxPhysicsRig, RigidBodyConfig,
};

#[test]
fn gravity_free_fall_produces_finite_downward_motion() {
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let body = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.2 },
            position: Vec3::new(0.0, 5.0, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            ..Default::default()
        })
        .unwrap();
    world.optimize_broadphase();

    for _ in 0..60 {
        world.step_single();
    }

    let (pos, rot) = world.get_body_transform(body).unwrap();
    assert!(pos.is_finite());
    assert!(rot.is_finite());
    // Under -9.81 m/s^2 for 1s, y drops significantly below 5.0m (rests near 0.2m on floor).
    assert!(pos.y < 1.5, "expected sphere to fall, got y={}", pos.y);
}

#[test]
fn collision_group_and_mask_filtering() {
    // World A: non-colliding groups (sphere group 1, mask excludes 0; floor group 0).
    let mut world_pass = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let _floor_pass = world_pass
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Box {
                half_extents: Vec3::new(5.0, 0.2, 5.0),
            },
            position: Vec3::new(0.0, 5.0, 0.0),
            mode: BodyMode::Kinematic,
            restitution: 0.8,
            collision_group: 0,
            collision_mask: 0xFFFF,
            ..Default::default()
        })
        .unwrap();
    let sphere_pass = world_pass
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.25 },
            position: Vec3::new(0.0, 6.0, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            restitution: 0.8,
            collision_group: 1,
            // Bit 0 cleared -> ignore group 0.
            collision_mask: 0xFFFE,
            ..Default::default()
        })
        .unwrap();
    world_pass.optimize_broadphase();

    // World B: colliding groups (sphere group 1, mask includes 0).
    let mut world_hit = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let _floor_hit = world_hit
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Box {
                half_extents: Vec3::new(5.0, 0.2, 5.0),
            },
            position: Vec3::new(0.0, 5.0, 0.0),
            mode: BodyMode::Kinematic,
            restitution: 0.8,
            collision_group: 0,
            collision_mask: 0xFFFF,
            ..Default::default()
        })
        .unwrap();
    let sphere_hit = world_hit
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.25 },
            position: Vec3::new(0.0, 6.0, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            restitution: 0.8,
            collision_group: 1,
            collision_mask: 0xFFFF,
            ..Default::default()
        })
        .unwrap();
    world_hit.optimize_broadphase();

    for _ in 0..60 {
        world_pass.step_single();
        world_hit.step_single();
    }

    let (pos_pass, _) = world_pass.get_body_transform(sphere_pass).unwrap();
    let (pos_hit, _) = world_hit.get_body_transform(sphere_hit).unwrap();
    assert!(
        pos_pass.y < 4.0,
        "non-colliding sphere should pass through floor at y=5, got y={}",
        pos_pass.y
    );
    assert!(
        pos_hit.y >= 5.2,
        "colliding sphere should stay above/bounce on floor at y=5, got y={}",
        pos_hit.y
    );
}

#[test]
fn six_dof_spring_joint_pendulum_is_bounded_and_finite() {
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let anchor = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.05 },
            position: Vec3::new(0.0, 2.0, 0.0),
            mode: BodyMode::Kinematic,
            ..Default::default()
        })
        .unwrap();
    let bob = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.1 },
            position: Vec3::new(0.5, 1.5, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            linear_damping: 0.1,
            angular_damping: 0.1,
            ..Default::default()
        })
        .unwrap();

    world
        .add_joint_6dof(&Joint6DofConfig {
            body_a: anchor,
            body_b: bob,
            position: Vec3::new(0.0, 2.0, 0.0),
            rotation: Quat::IDENTITY,
            position_min: Vec3::ZERO,
            position_max: Vec3::ZERO,
            rotation_min: Vec3::splat(-0.8),
            rotation_max: Vec3::splat(0.8),
            position_spring: Vec3::ZERO,
            rotation_spring: Vec3::splat(10.0),
        })
        .unwrap();
    world.optimize_broadphase();

    for _ in 0..120 {
        world.step_single();
        let (pos, rot) = world.get_body_transform(bob).unwrap();
        assert!(pos.is_finite() && rot.is_finite());
        let dist = (pos - Vec3::new(0.0, 2.0, 0.0)).length();
        assert!(
            dist < 1.5,
            "pendulum bob drifted too far from anchor: dist={dist}"
        );
    }
}

#[test]
fn determinism_two_fresh_worlds_match() {
    fn run_sim() -> (Vec3, Quat) {
        let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
        let anchor = world
            .add_rigid_body(&RigidBodyConfig {
                shape: ColliderShape::Box {
                    half_extents: Vec3::splat(0.1),
                },
                position: Vec3::new(0.0, 3.0, 0.0),
                mode: BodyMode::Kinematic,
                ..Default::default()
            })
            .unwrap();
        let link = world
            .add_rigid_body(&RigidBodyConfig {
                shape: ColliderShape::Capsule {
                    radius: 0.05,
                    half_height: 0.2,
                },
                position: Vec3::new(0.25, 2.5, 0.1),
                mode: BodyMode::Dynamic,
                mass: 0.5,
                ..Default::default()
            })
            .unwrap();
        world
            .add_joint_6dof(&Joint6DofConfig {
                body_a: anchor,
                body_b: link,
                position: Vec3::new(0.0, 3.0, 0.0),
                rotation: Quat::IDENTITY,
                position_min: Vec3::ZERO,
                position_max: Vec3::ZERO,
                rotation_min: Vec3::splat(-0.6),
                rotation_max: Vec3::splat(0.6),
                position_spring: Vec3::ZERO,
                rotation_spring: Vec3::splat(5.0),
            })
            .unwrap();
        world.optimize_broadphase();

        for i in 0..120 {
            let x = (i as f32 * 0.05).sin() * 0.2;
            world
                .set_body_transform(anchor, Vec3::new(x, 3.0, 0.0), Quat::IDENTITY)
                .unwrap();
            world.step_single();
        }
        world.get_body_transform(link).unwrap()
    }

    let (p1, r1) = run_sim();
    let (p2, r2) = run_sim();
    assert!((p1 - p2).length() < 1e-5, "pos mismatch: {p1} vs {p2}");
    assert!(r1.dot(r2).abs() > 1.0 - 1e-5, "rot mismatch: {r1} vs {r2}");
}

#[test]
fn pmx_rig_sync_before_and_after_physics() {
    let skeleton = Skeleton::new(vec![
        BoneDef::new("head", None, Vec3::new(0.0, 15.0, 0.0)),
        BoneDef::new("hair", Some(0), Vec3::new(0.0, 12.0, 0.0)),
    ])
    .unwrap();

    let pmx_bodies = vec![
        PmxRigidBody {
            name_local: "head_rb".into(),
            name_universal: "head_rb".into(),
            bone: Some(0),
            group: 0,
            non_collision_mask: 0xFFFF,
            shape: RIGID_BODY_SHAPE_SPHERE,
            size: [1.0, 0.0, 0.0],
            position: [0.0, 15.0, 0.0],
            rotation: [0.0, 0.0, 0.0],
            mass: 1.0,
            linear_damping: 0.1,
            angular_damping: 0.1,
            restitution: 0.0,
            friction: 0.5,
            mode: 0, // Kinematic
        },
        PmxRigidBody {
            name_local: "hair_rb".into(),
            name_universal: "hair_rb".into(),
            bone: Some(1),
            group: 1,
            non_collision_mask: 0xFFFF,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [0.5, 1.0, 0.5],
            position: [2.0, 12.0, 0.0],
            rotation: [0.0, 0.0, 0.0],
            mass: 1.0,
            linear_damping: 0.1,
            angular_damping: 0.1,
            restitution: 0.0,
            friction: 0.5,
            mode: 2, // DynamicBonePos
        },
    ];

    let pmx_joints = vec![PmxJoint {
        name_local: "hair_joint".into(),
        name_universal: "hair_joint".into(),
        joint_type: 0,
        rigid_body_a: 0,
        rigid_body_b: 1,
        position: [0.0, 15.0, 0.0],
        rotation: [0.0, 0.0, 0.0],
        position_min: [0.0; 3],
        position_max: [0.0; 3],
        rotation_min: [-0.5; 3],
        rotation_max: [0.5; 3],
        position_spring: [0.0; 3],
        rotation_spring: [5.0; 3],
    }];

    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();
    assert_eq!(rig.body_count(), 2);
    assert_eq!(rig.joint_count(), 1);

    let poses = vec![
        BonePose {
            translation: Vec3::new(1.0, 0.0, 0.0),
            ..Default::default()
        },
        BonePose::default(),
    ];
    let mut state = skeleton.evaluate_fk(&poses, true).unwrap();
    let expected_hair_pos = state.world_matrices[1].w_axis;

    rig.sync_before_physics(&mut world, &state);
    world.step(1.0 / 30.0);
    rig.sync_after_physics(&mut world, &skeleton, &mut state);

    assert!(state.world_matrices[1].is_finite());
    assert!(state.skin_matrices[1].is_finite());
    // DynamicBonePos preserves FK world translation on the hair bone.
    assert!((state.world_matrices[1].w_axis - expected_hair_pos).length() < 1e-5);
}

#[test]
fn thousand_frame_skirt_and_twintail_stress_test() {
    // 4 kinematic anchors (pelvis, head, hair_l_root, hair_r_root) + 20 dynamic links = 24 bodies, 20 joints.
    let mut bones = vec![
        BoneDef::new("pelvis", None, Vec3::new(0.0, 10.0, 0.0)),
        BoneDef::new("head", Some(0), Vec3::new(0.0, 16.0, 0.0)),
        BoneDef::new("hair_l_root", Some(1), Vec3::new(-1.5, 16.0, 0.0)),
        BoneDef::new("hair_r_root", Some(1), Vec3::new(1.5, 16.0, 0.0)),
    ];
    let mut pmx_bodies = Vec::with_capacity(24);
    let mut pmx_joints = Vec::with_capacity(20);

    for (idx, b) in bones.iter().enumerate() {
        pmx_bodies.push(PmxRigidBody {
            name_local: format!("{}_rb", b.name),
            name_universal: format!("{}_rb", b.name),
            bone: Some(idx as u32),
            group: 0,
            non_collision_mask: 0xFFFF,
            shape: RIGID_BODY_SHAPE_SPHERE,
            size: [0.8, 0.0, 0.0],
            position: b.bind_position.to_array(),
            rotation: [0.0; 3],
            mass: 1.0,
            linear_damping: 0.1,
            angular_damping: 0.1,
            restitution: 0.0,
            friction: 0.5,
            mode: 0,
        });
    }

    // 2 twintail chains x 4 dynamic links = 8 bodies, 8 joints.
    for (side, root_idx, x_pos) in [("l", 2usize, -1.5f32), ("r", 3usize, 1.5f32)] {
        let mut parent_bone = root_idx;
        let mut parent_rb = root_idx;
        for link in 0..4 {
            let y = 14.5 - link as f32 * 1.5;
            let bone_idx = bones.len();
            let rb_idx = pmx_bodies.len();
            bones.push(BoneDef::new(
                format!("hair_{side}_{link}"),
                Some(parent_bone),
                Vec3::new(x_pos, y, 0.0),
            ));
            pmx_bodies.push(PmxRigidBody {
                name_local: format!("hair_{side}_{link}_rb"),
                name_universal: format!("hair_{side}_{link}_rb"),
                bone: Some(bone_idx as u32),
                group: 1,
                non_collision_mask: 0xFFFD,
                shape: RIGID_BODY_SHAPE_BOX,
                size: [0.4, 0.7, 0.4],
                position: [x_pos, y, 0.0],
                rotation: [0.0; 3],
                mass: 0.5,
                linear_damping: 0.2,
                angular_damping: 0.2,
                restitution: 0.0,
                friction: 0.5,
                mode: 2,
            });
            pmx_joints.push(PmxJoint {
                name_local: format!("hair_{side}_{link}_j"),
                name_universal: format!("hair_{side}_{link}_j"),
                joint_type: 0,
                rigid_body_a: parent_rb as u32,
                rigid_body_b: rb_idx as u32,
                position: [x_pos, y + 0.75, 0.0],
                rotation: [0.0; 3],
                position_min: [0.0; 3],
                position_max: [0.0; 3],
                rotation_min: [-0.6, -0.4, -0.6],
                rotation_max: [0.6, 0.4, 0.6],
                position_spring: [0.0; 3],
                rotation_spring: [8.0; 3],
            });
            parent_bone = bone_idx;
            parent_rb = rb_idx;
        }
    }

    // 4 skirt chains x 3 dynamic links = 12 bodies, 12 joints.
    let skirt_offsets = [
        ("f", 0.0f32, -1.2f32),
        ("b", 0.0, 1.2),
        ("l", -1.2, 0.0),
        ("r", 1.2, 0.0),
    ];
    for (dir, sx, sz) in skirt_offsets {
        let mut parent_bone = 0usize;
        let mut parent_rb = 0usize;
        for link in 0..3 {
            let y = 8.8 - link as f32 * 1.2;
            let bone_idx = bones.len();
            let rb_idx = pmx_bodies.len();
            bones.push(BoneDef::new(
                format!("skirt_{dir}_{link}"),
                Some(parent_bone),
                Vec3::new(sx, y, sz),
            ));
            pmx_bodies.push(PmxRigidBody {
                name_local: format!("skirt_{dir}_{link}_rb"),
                name_universal: format!("skirt_{dir}_{link}_rb"),
                bone: Some(bone_idx as u32),
                group: 2,
                non_collision_mask: 0xFFFB,
                shape: RIGID_BODY_SHAPE_BOX,
                size: [0.5, 0.6, 0.5],
                position: [sx, y, sz],
                rotation: [0.0; 3],
                mass: 0.6,
                linear_damping: 0.25,
                angular_damping: 0.25,
                restitution: 0.0,
                friction: 0.5,
                mode: 1,
            });
            pmx_joints.push(PmxJoint {
                name_local: format!("skirt_{dir}_{link}_j"),
                name_universal: format!("skirt_{dir}_{link}_j"),
                joint_type: 0,
                rigid_body_a: parent_rb as u32,
                rigid_body_b: rb_idx as u32,
                position: [sx, y + 0.6, sz],
                rotation: [0.0; 3],
                position_min: [0.0; 3],
                position_max: [0.0; 3],
                rotation_min: [-0.7, -0.4, -0.7],
                rotation_max: [0.7, 0.4, 0.7],
                position_spring: [0.0; 3],
                rotation_spring: [10.0; 3],
            });
            parent_bone = bone_idx;
            parent_rb = rb_idx;
        }
    }

    assert_eq!(pmx_bodies.len(), 24);
    assert_eq!(pmx_joints.len(), 20);

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::offline_120hz()).unwrap();
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();
    assert_eq!(rig.body_count(), 24);
    assert_eq!(rig.joint_count(), 20);

    let mut poses = vec![BonePose::default(); skeleton.len()];
    let mut state = skeleton.evaluate_fk(&poses, true).unwrap();
    rig.reset_to_pose(&mut world, &state);

    for frame in 0..1000u32 {
        let t = frame as f32 / 30.0;
        poses[0].translation = Vec3::new((t * 4.0).sin() * 2.0, (t * 6.0).sin() * 0.5, 0.0);
        poses[0].rotation = Quat::from_rotation_y((t * 3.0).sin() * 0.5);
        poses[1].rotation = Quat::from_rotation_z((t * 5.0).cos() * 0.25);

        skeleton.evaluate_fk_into(&poses, &mut state, true).unwrap();
        if frame == 500 {
            rig.reset_to_pose(&mut world, &state);
        }
        rig.sync_before_physics_with_dt(&mut world, &state, 1.0 / 30.0);
        for _ in 0..4 {
            world.step_single();
        }
        rig.sync_after_physics(&mut world, &skeleton, &mut state);

        let pelvis_pos = state.world_position(0);
        for (i, wm) in state.world_matrices.iter().enumerate() {
            assert!(
                wm.is_finite(),
                "non-finite world matrix at frame {frame} bone {i}"
            );
            let dist = (wm.w_axis.truncate() - pelvis_pos).length();
            assert!(
                dist < 30.0,
                "bone {i} exploded at frame {frame}: dist={dist}"
            );
        }
    }
}

#[test]
fn bake_physics_to_vmd_round_trip() {
    let skeleton = Skeleton::new(vec![
        BoneDef::new("head", None, Vec3::new(0.0, 15.0, 0.0)),
        BoneDef::new("hair", Some(0), Vec3::new(0.0, 12.0, 0.0)),
    ])
    .unwrap();
    let pmx_bodies = vec![
        PmxRigidBody {
            name_local: "head_rb".into(),
            name_universal: "head_rb".into(),
            bone: Some(0),
            group: 0,
            non_collision_mask: 0xFFFF,
            shape: RIGID_BODY_SHAPE_SPHERE,
            size: [1.0, 0.0, 0.0],
            position: [0.0, 15.0, 0.0],
            rotation: [0.0; 3],
            mass: 1.0,
            linear_damping: 0.1,
            angular_damping: 0.1,
            restitution: 0.0,
            friction: 0.5,
            mode: 0,
        },
        PmxRigidBody {
            name_local: "hair_rb".into(),
            name_universal: "hair_rb".into(),
            bone: Some(1),
            group: 1,
            non_collision_mask: 0xFFFF,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [0.5, 1.0, 0.5],
            position: [0.5, 12.0, 0.0],
            rotation: [0.0; 3],
            mass: 1.0,
            linear_damping: 0.1,
            angular_damping: 0.1,
            restitution: 0.0,
            friction: 0.5,
            mode: 2,
        },
    ];
    let pmx_joints = vec![PmxJoint {
        name_local: "hair_j".into(),
        name_universal: "hair_j".into(),
        joint_type: 0,
        rigid_body_a: 0,
        rigid_body_b: 1,
        position: [0.0, 15.0, 0.0],
        rotation: [0.0; 3],
        position_min: [0.0; 3],
        position_max: [0.0; 3],
        rotation_min: [-0.6; 3],
        rotation_max: [0.6; 3],
        position_spring: [0.0; 3],
        rotation_spring: [6.0; 3],
    }];

    let baked = crate::bake_physics_to_vmd(
        "TestModel",
        &skeleton,
        &pmx_bodies,
        &pmx_joints,
        crate::BakeConfig {
            frames: 30,
            physics_hz: 120,
            gravity_y: -9.81,
        },
        None,
        |frame| {
            vec![
                BonePose {
                    rotation: Quat::from_rotation_z((frame as f32 * 0.1).sin() * 0.3),
                    ..Default::default()
                },
                BonePose::default(),
            ]
        },
    )
    .unwrap();

    assert_eq!(baked.bone_frames.len(), 30);
    let bytes = mmn_formats::vmd::write(&baked).unwrap();
    let reparsed = mmn_formats::vmd::parse(&bytes, &mmn_formats::Limits::default()).unwrap();
    assert_eq!(reparsed.bone_frames.len(), 30);
    for kf in &reparsed.bone_frames {
        assert_eq!(kf.name, "hair");
        assert!(Vec3::from_array(kf.position).is_finite());
        assert!(Quat::from_array(kf.rotation).is_finite());
    }
}

#[test]
fn ffi_invalid_handles_and_non_finite_inputs_are_safe() {
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let bad_handle = crate::BodyHandle(0xFFFF_FFFE);
    assert!(world.get_body_transform(bad_handle).is_err());
    assert!(world
        .set_body_transform(bad_handle, Vec3::NAN, Quat::IDENTITY)
        .is_err());
    assert!(world
        .add_rigid_body(&RigidBodyConfig {
            position: Vec3::INFINITY,
            ..Default::default()
        })
        .is_err());
    // Zero/negative dimensions and mass clamp cleanly instead of panicking.
    let clamped = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Capsule {
                radius: -1.0,
                half_height: 0.0,
            },
            mass: -5.0,
            ..Default::default()
        })
        .unwrap();
    world.step_single();
    let (pos, rot) = world.get_body_transform(clamped).unwrap();
    assert!(pos.is_finite() && rot.is_finite());
}

#[test]
fn bake_physics_truncates_long_shift_jis_model_name() {
    let skeleton = Skeleton::new(vec![
        BoneDef::new("head", None, Vec3::new(0.0, 15.0, 0.0)),
        BoneDef::new("hair", Some(0), Vec3::new(0.0, 12.0, 0.0)),
    ])
    .unwrap();
    let pmx_bodies = vec![PmxRigidBody {
        name_local: "hair_rb".into(),
        name_universal: "hair_rb".into(),
        bone: Some(1),
        group: 1,
        non_collision_mask: 0xFFFF,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.5, 0.0, 0.0],
        position: [0.0, 12.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.1,
        angular_damping: 0.1,
        restitution: 0.0,
        friction: 0.5,
        mode: 1,
    }];

    // "YYB式初音ミク_10th_v1.02" is > 20 Shift-JIS bytes.
    let baked = crate::bake_physics_to_vmd(
        "YYB式初音ミク_10th_v1.02",
        &skeleton,
        &pmx_bodies,
        &[],
        crate::BakeConfig {
            frames: 5,
            physics_hz: 120,
            gravity_y: -9.81,
        },
        None,
        |_| vec![BonePose::default(); 2],
    )
    .unwrap();

    let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(&baked.model_name);
    assert!(!had_errors);
    assert!(encoded.len() <= mmn_formats::vmd::MODEL_NAME_BYTES);

    // Must serialize and parse back cleanly without TextTooLong.
    let bytes = mmn_formats::vmd::write(&baked).unwrap();
    let reparsed = mmn_formats::vmd::parse(&bytes, &mmn_formats::Limits::default()).unwrap();
    assert_eq!(reparsed.bone_frames.len(), 5);
}

#[test]
fn four_link_chain_locked_joints_do_not_stretch() {
    let mut bones = vec![BoneDef::new("waist", None, Vec3::new(0.0, 10.0, 0.0))];
    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "waist_rb".into(),
        name_universal: "waist_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xFFFF,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.6, 0.0, 0.0],
        position: [0.0, 10.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.1,
        angular_damping: 0.1,
        restitution: 0.0,
        friction: 0.5,
        mode: 0,
    }];
    let mut pmx_joints = Vec::new();
    let link_len = 1.5f32;

    for i in 0..4usize {
        let y = 10.0 - (i as f32 + 0.5) * link_len;
        let anchor_y = 10.0 - (i as f32) * link_len;
        bones.push(BoneDef::new(
            format!("skirt_{i}"),
            Some(i),
            Vec3::new(0.0, anchor_y, 0.0),
        ));
        pmx_bodies.push(PmxRigidBody {
            name_local: format!("skirt_{i}_rb"),
            name_universal: format!("skirt_{i}_rb"),
            bone: Some((i + 1) as u32),
            group: 1,
            non_collision_mask: 0xFFFC,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [0.3, link_len * 0.5, 0.3],
            position: [0.0, y, 0.0],
            rotation: [0.0; 3],
            mass: 0.5,
            linear_damping: 0.2,
            angular_damping: 0.2,
            restitution: 0.0,
            friction: 0.5,
            mode: 1,
        });
        pmx_joints.push(PmxJoint {
            name_local: format!("skirt_{i}_j"),
            name_universal: format!("skirt_{i}_j"),
            joint_type: 0,
            rigid_body_a: i as u32,
            rigid_body_b: (i + 1) as u32,
            position: [0.0, anchor_y, 0.0],
            rotation: [0.0; 3],
            position_min: [0.0; 3],
            position_max: [0.0; 3],
            rotation_min: [-0.6, -0.3, -0.6],
            rotation_max: [0.6, 0.3, 0.6],
            position_spring: [0.0; 3],
            rotation_spring: [8.0; 3],
        });
    }

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::offline_120hz()).unwrap();
    let rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();
    let state = skeleton
        .evaluate_fk(&vec![BonePose::default(); 5], true)
        .unwrap();
    rig.reset_to_pose(&mut world, &state);

    for _ in 0..120 {
        world.step_single();
    }

    let half_link_m = link_len * 0.5 * mmn_core::MMD_TO_METERS;
    for i in 0..4usize {
        let (pa, ra) = world
            .get_body_transform(rig.body_handle(i).unwrap())
            .unwrap();
        let (pb, rb) = world
            .get_body_transform(rig.body_handle(i + 1).unwrap())
            .unwrap();
        let anchor_a = if i == 0 {
            pa
        } else {
            pa + ra * Vec3::new(0.0, -half_link_m, 0.0)
        };
        let anchor_b = pb + rb * Vec3::new(0.0, half_link_m, 0.0);
        let sep_mmd = (anchor_a - anchor_b).length() / mmn_core::MMD_TO_METERS;
        assert!(
            sep_mmd < 0.05,
            "joint {i} stretched by {sep_mmd} MMD units (> 0.05)"
        );
    }
}

#[test]
fn bake_physics_to_vmd_preserves_input_motion() {
    let skeleton = Skeleton::new(vec![
        BoneDef::new("arm_l", None, Vec3::new(2.0, 14.0, 0.0)),
        BoneDef::new("hair", Some(0), Vec3::new(2.0, 12.0, 0.0)),
    ])
    .unwrap();
    let pmx_bodies = vec![PmxRigidBody {
        name_local: "hair_rb".into(),
        name_universal: "hair_rb".into(),
        bone: Some(1),
        group: 1,
        non_collision_mask: 0xFFFF,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.5, 0.0, 0.0],
        position: [2.0, 12.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.1,
        angular_damping: 0.1,
        restitution: 0.0,
        friction: 0.5,
        mode: 1,
    }];

    let input_motion = mmn_formats::vmd::VmdModel {
        model_name: "Miku".into(),
        bone_frames: vec![
            mmn_formats::vmd::VmdBoneFrame {
                name: "arm_l".into(),
                frame: 0,
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.2, 0.98],
                interpolation: [20; 64],
            },
            mmn_formats::vmd::VmdBoneFrame {
                name: "arm_l".into(),
                frame: 20, // >= frames (10), should be excluded
                position: [0.0; 3],
                rotation: [0.0, 0.0, 0.0, 1.0],
                interpolation: [20; 64],
            },
        ],
        morph_frames: vec![mmn_formats::vmd::VmdMorphFrame {
            name: "wink".into(),
            frame: 3,
            weight: 0.75,
        }],
        camera_frames: Vec::new(),
        light_frames: Vec::new(),
        self_shadow_frames: Vec::new(),
        ik_frames: Vec::new(),
    };

    let baked = crate::bake_physics_to_vmd(
        "Miku",
        &skeleton,
        &pmx_bodies,
        &[],
        crate::BakeConfig {
            frames: 10,
            physics_hz: 120,
            gravity_y: -9.81,
        },
        Some(&input_motion),
        |_| vec![BonePose::default(); 2],
    )
    .unwrap();

    assert_eq!(baked.morph_frames.len(), 1);
    assert_eq!(baked.morph_frames[0].name, "wink");
    let arm_frames: Vec<_> = baked
        .bone_frames
        .iter()
        .filter(|kf| kf.name == "arm_l")
        .collect();
    assert_eq!(arm_frames.len(), 1);
    assert_eq!(arm_frames[0].frame, 0);
    let hair_frames: Vec<_> = baked
        .bone_frames
        .iter()
        .filter(|kf| kf.name == "hair")
        .collect();
    assert_eq!(hair_frames.len(), 10);
}

#[test]
fn spinning_dancing_root_dynamic_and_dynamic_bone_pos_chains_stay_bounded() {
    let mut bones = vec![BoneDef::new("waist", None, Vec3::new(0.0, 10.0, 0.0))];
    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "waist_rb".into(),
        name_universal: "waist_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xFFFC,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.6, 0.0, 0.0],
        position: [0.0, 10.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.1,
        angular_damping: 0.1,
        restitution: 0.0,
        friction: 0.5,
        mode: 0,
    }];
    let mut pmx_joints = Vec::new();

    // Chain A: 3 Dynamic (mode 1) links; Chain B: 3 DynamicBonePos (mode 2) links.
    for (chain_idx, (x_off, mode)) in [(-1.0f32, 1u8), (1.0f32, 2u8)].iter().enumerate() {
        let mut parent_bone = 0usize;
        let mut parent_rb = 0usize;
        for link in 0..3usize {
            let y = 9.0 - link as f32 * 1.2;
            let bone_idx = bones.len();
            let rb_idx = pmx_bodies.len();
            bones.push(BoneDef::new(
                format!("skirt_{chain_idx}_{link}"),
                Some(parent_bone),
                Vec3::new(*x_off, y + 0.6, 0.0),
            ));
            pmx_bodies.push(PmxRigidBody {
                name_local: format!("skirt_{chain_idx}_{link}_rb"),
                name_universal: format!("skirt_{chain_idx}_{link}_rb"),
                bone: Some(bone_idx as u32),
                group: 1,
                non_collision_mask: 0xFFFC,
                shape: RIGID_BODY_SHAPE_BOX,
                size: [0.3, 0.6, 0.3],
                position: [*x_off, y, 0.0],
                rotation: [0.0; 3],
                mass: 0.5,
                linear_damping: 0.2,
                angular_damping: 0.2,
                restitution: 0.0,
                friction: 0.5,
                mode: *mode,
            });
            pmx_joints.push(PmxJoint {
                name_local: format!("skirt_{chain_idx}_{link}_j"),
                name_universal: format!("skirt_{chain_idx}_{link}_j"),
                joint_type: 0,
                rigid_body_a: parent_rb as u32,
                rigid_body_b: rb_idx as u32,
                position: [*x_off, y + 0.6, 0.0],
                rotation: [0.0; 3],
                position_min: [0.0; 3],
                position_max: [0.0; 3],
                rotation_min: [-0.7, -0.4, -0.7],
                rotation_max: [0.7, 0.4, 0.7],
                position_spring: [0.0; 3],
                rotation_spring: [100.0; 3], // Extreme PMX spring value -> must clamp cleanly
            });
            parent_bone = bone_idx;
            parent_rb = rb_idx;
        }
    }

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();

    let mut poses = vec![BonePose::default(); skeleton.len()];
    let mut state = skeleton.evaluate_fk(&poses, true).unwrap();
    rig.reset_to_pose(&mut world, &state);

    for frame in 0..300u32 {
        let t = frame as f32 / 30.0;
        poses[0].translation = Vec3::new((t * 5.0).sin() * 3.0, (t * 6.0).sin() * 0.8, 0.0);
        poses[0].rotation = Quat::from_rotation_y(t * 4.0);
        skeleton
            .evaluate_fk_into(&poses, &mut state, false)
            .unwrap();

        rig.sync_before_physics(&mut world, &state);
        for _ in 0..2 {
            world.step_single();
        }
        rig.sync_after_physics(&mut world, &skeleton, &mut state);

        let root_pos = state.world_position(0);
        for (i, wm) in state.world_matrices.iter().enumerate() {
            assert!(
                wm.is_finite(),
                "non-finite transform at frame {frame} bone {i}"
            );
            let dist = (wm.w_axis.truncate() - root_pos).length();
            assert!(
                dist < 8.0,
                "bone {i} exploded/stretched at frame {frame}: dist={dist}"
            );
        }
    }
}

#[test]
fn hanging_dynamic_chain_settles_downward_after_horizontal_impulse() {
    // Root at (0, 10, 0); 3 dynamic links start horizontally along +X and must drape downward.
    let mut bones = vec![BoneDef::new("root", None, Vec3::new(0.0, 10.0, 0.0))];
    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "root_rb".into(),
        name_universal: "root_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xFFFC,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.5, 0.0, 0.0],
        position: [0.0, 10.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.1,
        angular_damping: 0.1,
        restitution: 0.0,
        friction: 0.5,
        mode: 0,
    }];
    let mut pmx_joints = Vec::new();
    let link_len = 1.5f32;

    for i in 0..3usize {
        let x = (i as f32 + 0.5) * link_len;
        let anchor_x = (i as f32) * link_len;
        bones.push(BoneDef::new(
            format!("tail_{i}"),
            Some(i),
            Vec3::new(anchor_x, 10.0, 0.0),
        ));
        pmx_bodies.push(PmxRigidBody {
            name_local: format!("tail_{i}_rb"),
            name_universal: format!("tail_{i}_rb"),
            bone: Some((i + 1) as u32),
            group: 1,
            non_collision_mask: 0xFFFC,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [link_len * 0.5, 0.25, 0.25],
            position: [x, 10.0, 0.0],
            rotation: [0.0; 3],
            mass: 0.8,
            linear_damping: 0.2,
            angular_damping: 0.2,
            restitution: 0.0,
            friction: 0.5,
            mode: 1,
        });
        pmx_joints.push(PmxJoint {
            name_local: format!("tail_{i}_j"),
            name_universal: format!("tail_{i}_j"),
            joint_type: 0,
            rigid_body_a: i as u32,
            rigid_body_b: (i + 1) as u32,
            position: [anchor_x, 10.0, 0.0],
            rotation: [0.0; 3],
            position_min: [0.0; 3],
            position_max: [0.0; 3],
            rotation_min: [-2.0; 3],
            rotation_max: [2.0; 3],
            position_spring: [0.0; 3],
            rotation_spring: [5.0; 3],
        });
    }

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();
    let state = skeleton
        .evaluate_fk(&vec![BonePose::default(); 4], true)
        .unwrap();
    rig.reset_to_pose(&mut world, &state);

    for _ in 0..180 {
        world.step_single();
    }

    let (root_pos, _) = world
        .get_body_transform(rig.body_handle(0).unwrap())
        .unwrap();
    let (tip_pos, _) = world
        .get_body_transform(rig.body_handle(3).unwrap())
        .unwrap();
    let dir = (tip_pos - root_pos).normalize();
    // Angle from -Y (downward) must be < 25 deg => dir.dot(-Y) = -dir.y > cos(25 deg) = 0.9063
    let cos_angle = -dir.y;
    assert!(
        cos_angle > 25.0_f32.to_radians().cos(),
        "chain stayed suspended instead of draping downward: dir={dir}, cos_angle={cos_angle}"
    );
}

#[test]
fn pmx_collision_mask_polarity_and_joint_pair_disable() {
    // 1. group=9, mask=0xFDAF (bit 9 = 0, bit 0 = 1):
    //    - passes through another group=9, mask=0xFDAF body
    //    - collides with group=0, mask=0xFFFF
    // 2. mask=0x0000 collides with nothing
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let leg = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Box {
                half_extents: Vec3::new(2.0, 0.2, 2.0),
            },
            position: Vec3::new(0.0, 5.0, 0.0),
            mode: BodyMode::Kinematic,
            collision_group: 0,
            collision_mask: 0xFFFF,
            ..Default::default()
        })
        .unwrap();
    let skirt_a = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.25 },
            position: Vec3::new(0.0, 6.0, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            collision_group: 9,
            collision_mask: 0xFDAF,
            ..Default::default()
        })
        .unwrap();
    // Static/kinematic group-9 blocker at y=5.5 directly above `leg` — skirt_a must pass through it!
    let _skirt_blocker = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Box {
                half_extents: Vec3::new(2.0, 0.1, 2.0),
            },
            position: Vec3::new(0.0, 5.6, 0.0),
            mode: BodyMode::Kinematic,
            collision_group: 9,
            collision_mask: 0xFDAF,
            ..Default::default()
        })
        .unwrap();
    // mask=0x0000 body must pass through both skirt_blocker and leg!
    let ghost = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.25 },
            position: Vec3::new(0.5, 6.0, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            collision_group: 0,
            collision_mask: 0x0000,
            ..Default::default()
        })
        .unwrap();

    // Overlapping bodies connected by a 6-DOF joint must NOT push each other apart.
    // Place at x=1.2 (still inside leg's [-2, 2] X span, away from skirt_a at x=0).
    let joint_b = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.5 },
            position: Vec3::new(1.2, 5.1, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            collision_group: 0,
            collision_mask: 0xFFFF,
            ..Default::default()
        })
        .unwrap();
    world
        .add_joint_6dof(&Joint6DofConfig {
            body_a: leg,
            body_b: joint_b,
            position: Vec3::new(1.2, 5.1, 0.0),
            rotation: Quat::IDENTITY,
            position_min: Vec3::ZERO,
            position_max: Vec3::ZERO,
            rotation_min: Vec3::splat(-0.5),
            rotation_max: Vec3::splat(0.5),
            position_spring: Vec3::ZERO,
            rotation_spring: Vec3::ZERO,
        })
        .unwrap();

    world.optimize_broadphase();
    for _ in 0..60 {
        world.step_single();
    }

    let (pos_skirt, _) = world.get_body_transform(skirt_a).unwrap();
    let (pos_ghost, _) = world.get_body_transform(ghost).unwrap();
    let (pos_joint_b, _) = world.get_body_transform(joint_b).unwrap();

    // skirt_a passed through y=5.6 blocker (group 9) and rested on y=5.2 top of leg (group 0).
    assert!(
        pos_skirt.y < 5.6 && pos_skirt.y > 5.2,
        "skirt_a should pass group-9 blocker and rest on group-0 leg, got y={}",
        pos_skirt.y
    );
    // ghost (mask=0x0000) fell straight through both test platforms (stopped by world floor at y=0.25).
    assert!(
        pos_ghost.y < 4.0,
        "mask=0x0000 body should pass through test platforms, got y={}",
        pos_ghost.y
    );
    // joint_b stayed pinned near y=5.1 without being ejected by overlapping leg.
    assert!(
        (pos_joint_b.y - 5.1).abs() < 0.1,
        "joint-connected overlapping body should not collide with leg, got y={}",
        pos_joint_b.y
    );
}

#[test]
fn dynamic_bone_pos_chain_hangs_downward_and_stays_anchored() {
    // Horizontal scarf chain of 3 DynamicBonePos (mode 2) links + 1 non-physics tip bone.
    let link_len = 1.5f32;
    let mut bones = vec![BoneDef::new("neck", None, Vec3::new(0.0, 12.0, 0.0))];
    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "neck_rb".into(),
        name_universal: "neck_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xFFFC,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.5, 0.0, 0.0],
        position: [0.0, 12.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.1,
        angular_damping: 0.1,
        restitution: 0.0,
        friction: 0.5,
        mode: 0, // Kinematic
    }];
    let mut pmx_joints = Vec::new();

    for i in 0..3usize {
        let anchor_x = i as f32 * link_len;
        let center_x = (i as f32 + 0.5) * link_len;
        bones.push(BoneDef::new(
            format!("scarf_{i}"),
            Some(i),
            Vec3::new(anchor_x, 12.0, 0.0),
        ));
        pmx_bodies.push(PmxRigidBody {
            name_local: format!("scarf_{i}_rb"),
            name_universal: format!("scarf_{i}_rb"),
            bone: Some((i + 1) as u32),
            group: 1,
            non_collision_mask: 0xFFFC,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [link_len * 0.5, 0.25, 0.25],
            position: [center_x, 12.0, 0.0],
            rotation: [0.0; 3],
            mass: 0.8,
            linear_damping: 0.2,
            angular_damping: 0.2,
            restitution: 0.0,
            friction: 0.5,
            mode: 2, // DynamicBonePos
        });
        pmx_joints.push(PmxJoint {
            name_local: format!("scarf_{i}_j"),
            name_universal: format!("scarf_{i}_j"),
            joint_type: 0,
            rigid_body_a: i as u32,
            rigid_body_b: (i + 1) as u32,
            position: [anchor_x, 12.0, 0.0],
            rotation: [0.0; 3],
            position_min: [0.0; 3],
            position_max: [0.0; 3],
            rotation_min: [-2.0; 3],
            rotation_max: [2.0; 3],
            position_spring: [0.0; 3],
            rotation_spring: [5.0; 3],
        });
    }
    // Non-physics tip child bone must follow scarf_2 after physics.
    bones.push(BoneDef::new(
        "scarf_tip",
        Some(3),
        Vec3::new(3.0 * link_len, 12.0, 0.0),
    ));

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();

    let poses = vec![BonePose::default(); skeleton.len()];
    let mut state = skeleton.evaluate_fk(&poses, true).unwrap();
    let root_initial = state.world_position(0);
    rig.reset_to_pose(&mut world, &state);

    for _ in 0..180 {
        rig.sync_before_physics(&mut world, &state);
        world.step_single();
        rig.sync_after_physics(&mut world, &skeleton, &mut state);
    }

    // Root must not drift downward; scarf_0 must stay anchored at neck.
    let root_pos = state.world_position(0);
    let scarf0_pos = state.world_position(1);
    assert!(
        (root_pos - root_initial).length() < 1e-4,
        "root drifted: {root_initial} -> {root_pos}"
    );
    assert!(
        (scarf0_pos - root_pos).length() < 1e-4,
        "scarf_0 unanchored from parent: {scarf0_pos} vs {root_pos}"
    );

    // Every child link and non-physics tip must preserve exact parent-to-child bind length.
    for child in 2..skeleton.len() {
        let seg_len = (state.world_position(child) - state.world_position(child - 1)).length();
        assert!(
            (seg_len - link_len).abs() < 1e-3,
            "bone {child} stretched/collapsed: len={seg_len} expected={link_len}"
        );
    }

    // Non-physics tip must hang downward under gravity rather than freezing sideways.
    let tip_pos = state.world_position(4);
    let dir = (tip_pos - root_pos).normalize();
    let cos_angle = -dir.y;
    assert!(
        tip_pos.y < root_pos.y - 2.0 && cos_angle > 25.0_f32.to_radians().cos(),
        "DynamicBonePos scarf did not hang downward: root={root_pos}, tip={tip_pos}, cos={cos_angle}"
    );
}

#[test]
fn fast_kinematic_spin_keeps_mixed_chain_bounded_without_stretching() {
    // 180-degree spin in 3 frames over a 4-link mixed Dynamic + DynamicBonePos chain.
    let link_len = 1.5f32;
    let mut bones = vec![BoneDef::new("head", None, Vec3::new(0.0, 15.0, 0.0))];
    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "head_rb".into(),
        name_universal: "head_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xFFFC,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.6, 0.0, 0.0],
        position: [0.0, 15.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.2,
        angular_damping: 0.2,
        restitution: 0.0,
        friction: 0.5,
        mode: 0, // Kinematic
    }];
    let mut pmx_joints = Vec::new();

    // Links 0, 2: DynamicBonePos (mode 2); Links 1, 3: Dynamic (mode 1).
    for i in 0..4usize {
        let mode = if i % 2 == 0 { 2u8 } else { 1u8 };
        let y = 15.0 - (i as f32 + 1.0) * link_len;
        let anchor_y = 15.0 - i as f32 * link_len;
        bones.push(BoneDef::new(
            format!("strand_{i}"),
            Some(i),
            Vec3::new(0.0, y, 0.0),
        ));
        pmx_bodies.push(PmxRigidBody {
            name_local: format!("strand_{i}_rb"),
            name_universal: format!("strand_{i}_rb"),
            bone: Some((i + 1) as u32),
            group: 1,
            non_collision_mask: 0xFFFC,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [0.25, link_len * 0.5, 0.25],
            position: [0.0, y + link_len * 0.5, 0.0],
            rotation: [0.0; 3],
            mass: 0.5,
            linear_damping: 0.8,
            angular_damping: 0.8,
            restitution: 0.0,
            friction: 0.5,
            mode,
        });
        pmx_joints.push(PmxJoint {
            name_local: format!("strand_{i}_j"),
            name_universal: format!("strand_{i}_j"),
            joint_type: 0,
            rigid_body_a: i as u32,
            rigid_body_b: (i + 1) as u32,
            position: [0.0, anchor_y, 0.0],
            rotation: [0.0; 3],
            position_min: [0.0; 3],
            position_max: [0.0; 3],
            rotation_min: [-0.8, -0.5, -0.8],
            rotation_max: [0.8, 0.5, 0.8],
            position_spring: [0.0; 3],
            rotation_spring: [6.0; 3],
        });
    }

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();

    let mut poses = vec![BonePose::default(); skeleton.len()];
    let mut state = skeleton.evaluate_fk(&poses, true).unwrap();
    rig.reset_to_pose(&mut world, &state);

    for frame in 0..30u32 {
        // 180 deg spin over frames 0..3, then hold/settle.
        let yaw = if frame < 3 {
            std::f32::consts::PI * ((frame + 1) as f32 / 3.0)
        } else {
            std::f32::consts::PI
        };
        poses[0].rotation = Quat::from_rotation_y(yaw);
        skeleton
            .evaluate_fk_into(&poses, &mut state, false)
            .unwrap();
        rig.sync_before_physics_with_dt(&mut world, &state, 1.0 / 60.0);
        world.step_single();
        rig.sync_after_physics(&mut world, &skeleton, &mut state);

        for i in 1..skeleton.len() {
            let wm = state.world_matrices[i];
            assert!(wm.is_finite(), "non-finite bone {i} at frame {frame}");
            let seg_len = (state.world_position(i) - state.world_position(i - 1)).length();
            assert!(
                seg_len <= link_len * 1.08,
                "bone {i} stretched at frame {frame}: len={seg_len} > {}",
                link_len * 1.08
            );
        }
    }
}

#[test]
fn skirt_ring_zero_locked_spring_joints_drape_downward_without_flaring() {
    // Models YYB-style skirt panels: rmin=rmax=0 with rspr>0 around a pelvis collider.
    // Must flex downward under gravity instead of staying welded in a flared umbrella pose.
    let mut bones = vec![BoneDef::new("pelvis", None, Vec3::new(0.0, 12.0, 0.0))];
    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "pelvis_rb".into(),
        name_universal: "pelvis_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xF9F7,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.8, 0.0, 0.0],
        position: [0.0, 12.0, 0.0],
        rotation: [0.0; 3],
        mass: 1.0,
        linear_damping: 0.5,
        angular_damping: 0.5,
        restitution: 0.0,
        friction: 0.5,
        mode: 0, // Kinematic
    }];
    let mut pmx_joints = Vec::new();
    let link_len = 1.5f32;

    for panel in 0..4usize {
        let angle = panel as f32 * std::f32::consts::FRAC_PI_2;
        let dx = angle.cos();
        let dz = angle.sin();
        let root_x = dx * 1.2;
        let root_z = dz * 1.2;
        let mut parent_bone = 0usize;
        let mut parent_rb = 0usize;

        for row in 0..2usize {
            let r_dist = (row as f32 + 0.5) * link_len;
            let anchor_dist = row as f32 * link_len;
            let bx = root_x + dx * r_dist;
            let bz = root_z + dz * r_dist;
            let ax = root_x + dx * anchor_dist;
            let az = root_z + dz * anchor_dist;
            let bone_idx = bones.len();
            let rb_idx = pmx_bodies.len();
            bones.push(BoneDef::new(
                format!("skirt_{panel}_{row}"),
                Some(parent_bone),
                Vec3::new(ax, 12.0, az),
            ));
            pmx_bodies.push(PmxRigidBody {
                name_local: format!("skirt_{panel}_{row}_rb"),
                name_universal: format!("skirt_{panel}_{row}_rb"),
                bone: Some(bone_idx as u32),
                group: 9,
                non_collision_mask: 0xFDAF,
                shape: RIGID_BODY_SHAPE_BOX,
                size: [0.3, 0.3, 0.3],
                position: [bx, 12.0, bz],
                rotation: [0.0; 3],
                mass: 0.6,
                linear_damping: 0.5,
                angular_damping: 0.5,
                restitution: 0.0,
                friction: 0.5,
                mode: 1, // Dynamic
            });
            pmx_joints.push(PmxJoint {
                name_local: format!("skirt_{panel}_{row}_j"),
                name_universal: format!("skirt_{panel}_{row}_j"),
                joint_type: 0,
                rigid_body_a: parent_rb as u32,
                rigid_body_b: rb_idx as u32,
                position: [ax, 12.0, az],
                rotation: [0.0; 3],
                position_min: [0.0; 3],
                position_max: [0.0; 3],
                rotation_min: [0.0; 3],
                rotation_max: [0.0; 3],
                position_spring: [0.0; 3],
                rotation_spring: [1.0, 10.0, 10.0],
            });
            parent_bone = bone_idx;
            parent_rb = rb_idx;
        }
    }

    let skeleton = Skeleton::new(bones).unwrap();
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let mut rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();
    let mut state = skeleton
        .evaluate_fk(&vec![BonePose::default(); skeleton.len()], true)
        .unwrap();
    rig.reset_to_pose(&mut world, &state);

    for _ in 0..120 {
        rig.sync_before_physics(&mut world, &state);
        world.step_single();
        rig.sync_after_physics(&mut world, &skeleton, &mut state);
    }

    let stretch = rig.locked_joint_max_stretch(&world);
    assert!(stretch <= 0.65, "skirt ring stretch too high: {stretch}");
    for panel in 0..4usize {
        let tip_rb = 1 + panel * 2 + 1;
        let (tip_pos, _) = world
            .get_body_transform(rig.body_handle(tip_rb).unwrap())
            .unwrap();
        let tip_mmd = mmn_core::jolt_to_mmd_position(tip_pos);
        assert!(tip_mmd.is_finite(), "non-finite skirt panel {panel}");
        assert!(
            tip_mmd.y < 11.0,
            "skirt panel {panel} stayed flared horizontally: y={}",
            tip_mmd.y
        );
    }
}

#[test]
fn static_floor_collider_stops_falling_body_at_zero() {
    let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
    let body = world
        .add_rigid_body(&RigidBodyConfig {
            shape: ColliderShape::Sphere { radius: 0.25 },
            position: Vec3::new(0.0, 2.0, 0.0),
            mode: BodyMode::Dynamic,
            mass: 1.0,
            // Even with mask=0x0000, the built-in floor (group_id=0) must catch it.
            collision_group: 5,
            collision_mask: 0x0000,
            ..Default::default()
        })
        .unwrap();
    world.optimize_broadphase();

    for _ in 0..120 {
        world.step_single();
    }

    let (pos, _) = world.get_body_transform(body).unwrap();
    assert!(pos.is_finite());
    assert!(
        pos.y >= -0.08 && pos.y < 0.5,
        "expected body to rest on y=-0.08 floor, got y={}",
        pos.y
    );
}

#[test]
fn zero_locked_spring_limits_tighter_for_high_stiffness() {
    fn run_with_spring(rspr: f32) -> f32 {
        let mut world = JoltPhysicsWorld::new(PhysicsConfig::live_60hz()).unwrap();
        let anchor = world
            .add_rigid_body(&RigidBodyConfig {
                shape: ColliderShape::Sphere { radius: 0.1 },
                position: Vec3::new(0.0, 5.0, 0.0),
                mode: BodyMode::Kinematic,
                ..Default::default()
            })
            .unwrap();
        let arm = world
            .add_rigid_body(&RigidBodyConfig {
                shape: ColliderShape::Box {
                    half_extents: Vec3::new(0.5, 0.1, 0.1),
                },
                position: Vec3::new(0.5, 5.0, 0.0),
                mode: BodyMode::Dynamic,
                mass: 1.0,
                linear_damping: 0.2,
                angular_damping: 0.2,
                ..Default::default()
            })
            .unwrap();
        world
            .add_joint_6dof(&Joint6DofConfig {
                body_a: anchor,
                body_b: arm,
                position: Vec3::new(0.0, 5.0, 0.0),
                rotation: Quat::IDENTITY,
                position_min: Vec3::ZERO,
                position_max: Vec3::ZERO,
                rotation_min: Vec3::ZERO,
                rotation_max: Vec3::ZERO,
                position_spring: Vec3::ZERO,
                rotation_spring: Vec3::splat(rspr),
            })
            .unwrap();
        world.optimize_broadphase();
        for _ in 0..90 {
            world.step_single();
        }
        let (pos, _) = world.get_body_transform(arm).unwrap();
        5.0 - pos.y
    }

    let soft_drop = run_with_spring(1.0);
    let stiff_drop = run_with_spring(500.0);
    assert!(
        soft_drop > stiff_drop,
        "soft spring (drop={soft_drop}) should flex further than stiff spring (drop={stiff_drop})"
    );
}

#[test]
fn bullet_root_teleport_100_units_preserves_chain() {
    let bones = vec![
        BoneDef::new("root", None, Vec3::new(0.0, 10.0, 0.0)),
        BoneDef::new("cloth_0", Some(0), Vec3::new(0.0, 8.5, 0.0)),
        BoneDef::new("cloth_1", Some(1), Vec3::new(0.0, 7.0, 0.0)),
        BoneDef::new("cloth_2", Some(2), Vec3::new(0.0, 5.5, 0.0)),
    ];
    let skeleton = Skeleton::new(bones).unwrap();

    let mut pmx_bodies = vec![PmxRigidBody {
        name_local: "root_rb".into(),
        name_universal: "root_rb".into(),
        bone: Some(0),
        group: 0,
        non_collision_mask: 0xFFFF,
        shape: RIGID_BODY_SHAPE_SPHERE,
        size: [0.8, 0.0, 0.0],
        position: [0.0, 10.0, 0.0],
        rotation: [0.0; 3],
        mass: 0.0,
        linear_damping: 0.0,
        angular_damping: 0.0,
        restitution: 0.0,
        friction: 0.5,
        mode: 0,
    }];
    let mut pmx_joints = Vec::new();
    for i in 0..3usize {
        let y = 8.5 - i as f32 * 1.5;
        pmx_bodies.push(PmxRigidBody {
            name_local: format!("cloth_{i}_rb"),
            name_universal: format!("cloth_{i}_rb"),
            bone: Some((i + 1) as u32),
            group: 1,
            non_collision_mask: 0xFFFD,
            shape: RIGID_BODY_SHAPE_BOX,
            size: [0.5, 0.6, 0.2],
            position: [0.0, y, 0.0],
            rotation: [0.0; 3],
            mass: 0.4,
            linear_damping: 0.2,
            angular_damping: 0.2,
            restitution: 0.0,
            friction: 0.3,
            mode: 1,
        });
        pmx_joints.push(PmxJoint {
            name_local: format!("cloth_{i}_j"),
            name_universal: format!("cloth_{i}_j"),
            joint_type: 0,
            rigid_body_a: i as u32,
            rigid_body_b: (i + 1) as u32,
            position: [0.0, y + 0.75, 0.0],
            rotation: [0.0; 3],
            position_min: [0.0; 3],
            position_max: [0.0; 3],
            rotation_min: [-0.6, -0.3, -0.6],
            rotation_max: [0.6, 0.3, 0.6],
            position_spring: [0.0; 3],
            rotation_spring: [10.0; 3],
        });
    }

    let mut rig = crate::BulletPhysicsRig::from_pmx(&pmx_bodies, &pmx_joints, &skeleton).unwrap();
    let mut max_stretch = 0.0f32;
    for frame in 0..40u32 {
        let z = if frame < 10 { -303.0 } else { -203.0 };
        let poses = vec![
            BonePose {
                translation: Vec3::new(0.0, 0.0, z),
                ..Default::default()
            },
            BonePose::default(),
            BonePose::default(),
            BonePose::default(),
        ];
        let mut state = skeleton.evaluate_fk(&poses, true).unwrap();
        rig.sync_before_physics(&state);
        rig.step(1.0 / 60.0);
        rig.sync_after_physics(&skeleton, &mut state);
        for m in &state.world_matrices {
            assert!(m.is_finite(), "non-finite bone matrix at frame {frame}");
        }
        let (s, _) = rig.locked_joint_max_stretch_detail();
        assert!(s.is_finite(), "non-finite stretch at frame {frame}");
        max_stretch = max_stretch.max(s);
    }
    assert!(
        max_stretch < 0.5,
        "100-unit teleport stretched locked chain: max_stretch={max_stretch}"
    );
}
