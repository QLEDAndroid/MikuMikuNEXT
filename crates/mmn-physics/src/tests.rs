use glam::{Quat, Vec3};
use mmn_core::{BoneDef, BonePose, Skeleton};
use mmn_formats::pmx::{
    PmxJoint, PmxRigidBody, RIGID_BODY_SHAPE_BOX, RIGID_BODY_SHAPE_SPHERE,
};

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
    // Under -9.81 m/s^2 for 1s, y should drop significantly below 5.0m (around ~0.1-0.4m).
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
            position: Vec3::new(0.0, 0.0, 0.0),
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
            position: Vec3::new(0.0, 1.0, 0.0),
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
            position: Vec3::new(0.0, 0.0, 0.0),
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
            position: Vec3::new(0.0, 1.0, 0.0),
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
        pos_pass.y < -1.0,
        "non-colliding sphere should pass through floor, got y={}",
        pos_pass.y
    );
    assert!(
        pos_hit.y >= 0.2,
        "colliding sphere should stay above/bounce on floor, got y={}",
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
    let rig = PmxPhysicsRig::from_pmx(&mut world, &pmx_bodies, &pmx_joints, &skeleton).unwrap();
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
    rig.sync_after_physics(&world, &skeleton, &mut state);

    assert!(state.world_matrices[1].is_finite());
    assert!(state.skin_matrices[1].is_finite());
    // DynamicBonePos preserves FK world translation on the hair bone.
    assert!((state.world_matrices[1].w_axis - expected_hair_pos).length() < 1e-5);
}
