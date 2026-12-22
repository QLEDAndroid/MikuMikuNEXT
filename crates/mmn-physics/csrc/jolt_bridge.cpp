#include "jolt_bridge.h"

#include <Jolt/Jolt.h>
#include <Jolt/RegisterTypes.h>
#include <Jolt/Core/Factory.h>
#include <Jolt/Core/JobSystemThreadPool.h>
#include <Jolt/Core/TempAllocator.h>
#include <Jolt/Physics/Body/BodyCreationSettings.h>
#include <Jolt/Physics/Body/BodyInterface.h>
#include <Jolt/Physics/Body/BodyLockMulti.h>
#include <Jolt/Physics/Collision/BroadPhase/BroadPhaseLayer.h>
#include <Jolt/Physics/Collision/GroupFilter.h>
#include <Jolt/Physics/Collision/ObjectLayer.h>
#include <Jolt/Physics/Collision/Shape/BoxShape.h>
#include <Jolt/Physics/Collision/Shape/CapsuleShape.h>
#include <Jolt/Physics/Collision/Shape/SphereShape.h>
#include <Jolt/Physics/Constraints/SixDOFConstraint.h>
#include <Jolt/Physics/PhysicsSettings.h>
#include <Jolt/Physics/PhysicsSystem.h>

#include <algorithm>
#include <cmath>
#include <mutex>
#include <thread>
#include <vector>

namespace {

namespace Layers {
static constexpr JPH::ObjectLayer NON_MOVING = 0;
static constexpr JPH::ObjectLayer MOVING = 1;
static constexpr JPH::ObjectLayer NUM_LAYERS = 2;
} // namespace Layers

namespace BroadPhaseLayers {
static constexpr JPH::BroadPhaseLayer NON_MOVING(0);
static constexpr JPH::BroadPhaseLayer MOVING(1);
static constexpr JPH::uint NUM_LAYERS = 2;
} // namespace BroadPhaseLayers

class ObjectLayerPairFilterImpl final : public JPH::ObjectLayerPairFilter {
public:
    bool ShouldCollide(JPH::ObjectLayer inObject1, JPH::ObjectLayer inObject2) const override {
        switch (inObject1) {
        case Layers::NON_MOVING:
            return inObject2 == Layers::MOVING;
        case Layers::MOVING:
            return true;
        default:
            return false;
        }
    }
};

class BroadPhaseLayerInterfaceImpl final : public JPH::BroadPhaseLayerInterface {
public:
    BroadPhaseLayerInterfaceImpl() {
        mObjectToBroadPhase[Layers::NON_MOVING] = BroadPhaseLayers::NON_MOVING;
        mObjectToBroadPhase[Layers::MOVING] = BroadPhaseLayers::MOVING;
    }

    JPH::uint GetNumBroadPhaseLayers() const override {
        return BroadPhaseLayers::NUM_LAYERS;
    }

    JPH::BroadPhaseLayer GetBroadPhaseLayer(JPH::ObjectLayer inLayer) const override {
        return mObjectToBroadPhase[inLayer];
    }

#if defined(JPH_EXTERNAL_PROFILE) || defined(JPH_PROFILE_ENABLED)
    const char *GetBroadPhaseLayerName(JPH::BroadPhaseLayer inLayer) const override {
        switch (static_cast<JPH::BroadPhaseLayer::Type>(inLayer)) {
        case 0:
            return "NON_MOVING";
        case 1:
            return "MOVING";
        default:
            return "UNKNOWN";
        }
    }
#endif

private:
    JPH::BroadPhaseLayer mObjectToBroadPhase[Layers::NUM_LAYERS];
};

class ObjectVsBroadPhaseLayerFilterImpl final : public JPH::ObjectVsBroadPhaseLayerFilter {
public:
    bool ShouldCollide(JPH::ObjectLayer inLayer1, JPH::BroadPhaseLayer inLayer2) const override {
        switch (inLayer1) {
        case Layers::NON_MOVING:
            return inLayer2 == BroadPhaseLayers::MOVING;
        case Layers::MOVING:
            return true;
        default:
            return false;
        }
    }
};

class MmdGroupFilter final : public JPH::GroupFilter {
public:
    static constexpr uint32_t kMaxMatrixBodies = 512;
    static constexpr uint32_t kStrideWords = kMaxMatrixBodies / 64;

    // Flat 512x512 bit-matrix (32 KB, L1-cache resident), read-only during simulation step.
    std::vector<uint64_t> disabled_matrix;

    MmdGroupFilter()
        : disabled_matrix(static_cast<size_t>(kMaxMatrixBodies) * kStrideWords, 0ULL) {}

    void disable_pair(uint32_t group_a, uint32_t group_b) {
        if (group_a == 0 || group_b == 0
            || group_a > kMaxMatrixBodies || group_b > kMaxMatrixBodies) {
            return;
        }
        const uint32_t ia = group_a - 1;
        const uint32_t ib = group_b - 1;
        disabled_matrix[static_cast<size_t>(ia) * kStrideWords + (ib >> 6)] |= (1ULL << (ib & 63));
        disabled_matrix[static_cast<size_t>(ib) * kStrideWords + (ia >> 6)] |= (1ULL << (ia & 63));
    }

    bool CanCollide(
        const JPH::CollisionGroup &inGroup1,
        const JPH::CollisionGroup &inGroup2
    ) const override {
        const uint32_t ga = inGroup1.GetGroupID();
        const uint32_t gb = inGroup2.GetGroupID();
        // World floor (group_id == 0) always collides with dynamic bodies regardless of PMX mask.
        if (ga == 0 || gb == 0) {
            return true;
        }
        const uint32_t s1 = inGroup1.GetSubGroupID();
        const uint32_t s2 = inGroup2.GetSubGroupID();
        const uint16_t g1 = static_cast<uint16_t>(s1 & 0xFu);
        const uint16_t mask1 = static_cast<uint16_t>((s1 >> 4) & 0xFFFFu);
        const uint16_t g2 = static_cast<uint16_t>(s2 & 0xFu);
        const uint16_t mask2 = static_cast<uint16_t>((s2 >> 4) & 0xFFFFu);
        if (((mask1 & (1u << g2)) == 0u) || ((mask2 & (1u << g1)) == 0u)) {
            return false;
        }
        if (ga > 0 && gb > 0 && ga <= kMaxMatrixBodies && gb <= kMaxMatrixBodies) {
            const uint32_t ia = ga - 1;
            const uint32_t ib = gb - 1;
            const uint64_t word = disabled_matrix[static_cast<size_t>(ia) * kStrideWords + (ib >> 6)];
            if ((word & (1ULL << (ib & 63))) != 0ULL) {
                return false;
            }
        }
        return true;
    }
};

std::once_flag g_jolt_init_once;

void ensure_jolt_initialized() {
    std::call_once(g_jolt_init_once, []() {
        JPH::RegisterDefaultAllocator();
        JPH::Factory::sInstance = new JPH::Factory();
        JPH::RegisterTypes();
    });
}

JPH::Quat to_jolt_quat(const float xyzw[4]) {
    JPH::Quat q(xyzw[0], xyzw[1], xyzw[2], xyzw[3]);
    if (q.LengthSq() < 1e-12f) {
        return JPH::Quat::sIdentity();
    }
    return q.Normalized();
}

bool is_finite3(const float v[3]) {
    return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]);
}

bool is_finite4(const float v[4]) {
    return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]) && std::isfinite(v[3]);
}

} // namespace

struct MmnJoltWorld {
    // Declared before physics_system so physics_system is destroyed first.
    JPH::TempAllocatorImpl temp_allocator;
    JPH::JobSystemThreadPool job_system;
    BroadPhaseLayerInterfaceImpl broad_phase_layer_interface;
    ObjectVsBroadPhaseLayerFilterImpl object_vs_broad_phase_filter;
    ObjectLayerPairFilterImpl object_layer_pair_filter;
    JPH::Ref<MmdGroupFilter> group_filter;
    JPH::PhysicsSystem physics_system;
    std::vector<JPH::BodyID> dynamic_bodies;
    uint32_t next_group_id = 1;

    explicit MmnJoltWorld(float gravity_y)
        : temp_allocator(2 * 1024 * 1024)
        , job_system(
              JPH::cMaxPhysicsJobs,
              JPH::cMaxPhysicsBarriers,
              std::clamp<int>(static_cast<int>(std::thread::hardware_concurrency()) - 1, 2, 8)
          )
        , group_filter(new MmdGroupFilter()) {
        constexpr JPH::uint cMaxBodies = 1024;
        constexpr JPH::uint cNumBodyMutexes = 0;
        constexpr JPH::uint cMaxBodyPairs = 2048;
        constexpr JPH::uint cMaxContactConstraints = 2048;

        physics_system.Init(
            cMaxBodies,
            cNumBodyMutexes,
            cMaxBodyPairs,
            cMaxContactConstraints,
            broad_phase_layer_interface,
            object_vs_broad_phase_filter,
            object_layer_pair_filter
        );
        JPH::PhysicsSettings phys_settings;
        phys_settings.mNumVelocitySteps = 6;
        phys_settings.mNumPositionSteps = 2;
        phys_settings.mBaumgarte = 0.40f;
        phys_settings.mPenetrationSlop = 0.004f;
        phys_settings.mSpeculativeContactDistance = 0.015f;
        physics_system.SetPhysicsSettings(phys_settings);
        physics_system.SetGravity(JPH::Vec3(0.0f, gravity_y, 0.0f));

        // Built-in y = -0.08 static floor collider (group_id == 0 bypasses PMX bitmask filter).
        // Slightly below 0.0 so thick cape/hem colliders starting near y=0 never wedge upward.
        JPH::BodyCreationSettings floor_settings(
            new JPH::BoxShape(JPH::Vec3(100.0f, 0.5f, 100.0f)),
            JPH::RVec3(0.0, -0.58, 0.0),
            JPH::Quat::sIdentity(),
            JPH::EMotionType::Static,
            Layers::NON_MOVING
        );
        floor_settings.mFriction = 0.15f;
        floor_settings.mRestitution = 0.0f;
        floor_settings.mCollisionGroup = JPH::CollisionGroup(group_filter.GetPtr(), 0, 0);
        physics_system.GetBodyInterface().CreateAndAddBody(
            floor_settings,
            JPH::EActivation::DontActivate
        );
    }
};

extern "C" {

MmnJoltWorld *mmn_jolt_world_create(float gravity_y) {
    ensure_jolt_initialized();
    const float gy = std::isfinite(gravity_y) ? gravity_y : -9.81f;
    return new MmnJoltWorld(gy);
}

void mmn_jolt_world_destroy(MmnJoltWorld *world) {
    delete world;
}

void mmn_jolt_world_set_gravity(MmnJoltWorld *world, float gravity_y) {
    if (!world || !std::isfinite(gravity_y)) {
        return;
    }
    world->physics_system.SetGravity(JPH::Vec3(0.0f, gravity_y, 0.0f));
}

void mmn_jolt_world_set_solver_iterations(
    MmnJoltWorld *world,
    int32_t velocity_steps,
    int32_t position_steps
) {
    if (!world) {
        return;
    }
    JPH::PhysicsSettings phys_settings = world->physics_system.GetPhysicsSettings();
    phys_settings.mNumVelocitySteps = std::clamp<int>(velocity_steps, 1, 32);
    phys_settings.mNumPositionSteps = std::clamp<int>(position_steps, 1, 16);
    world->physics_system.SetPhysicsSettings(phys_settings);
}

bool mmn_jolt_world_add_body(
    MmnJoltWorld *world,
    const MmnJoltBodyDesc *desc,
    uint32_t *out_body_id
) {
    if (!world || !desc || !out_body_id) {
        return false;
    }
    if (!is_finite3(desc->size) || !is_finite3(desc->position) || !is_finite4(desc->rotation_xyzw)
        || !std::isfinite(desc->mass) || !std::isfinite(desc->linear_damping)
        || !std::isfinite(desc->angular_damping) || !std::isfinite(desc->restitution)
        || !std::isfinite(desc->friction)) {
        return false;
    }

    JPH::RefConst<JPH::Shape> shape;
    float max_dim = 0.08f;
    switch (desc->shape_type) {
    case MMN_SHAPE_SPHERE: {
        const float r = std::max(desc->size[0], 1e-4f);
        max_dim = r;
        shape = new JPH::SphereShape(r);
        break;
    }
    case MMN_SHAPE_BOX: {
        const JPH::Vec3 half(
            std::max(desc->size[0], 1e-4f),
            std::max(desc->size[1], 1e-4f),
            std::max(desc->size[2], 1e-4f)
        );
        max_dim = half.ReduceMax();
        shape = new JPH::BoxShape(half, std::min(0.005f, half.ReduceMin() * 0.25f));
        break;
    }
    case MMN_SHAPE_CAPSULE: {
        const float r = std::max(desc->size[0], 1e-4f);
        const float hh = std::max(desc->size[1], 1e-4f);
        max_dim = std::max(r, hh);
        shape = new JPH::CapsuleShape(hh, r);
        break;
    }
    default:
        return false;
    }

    const bool is_dynamic = (desc->motion_type == MMN_MOTION_DYNAMIC);
    const JPH::EMotionType motion = is_dynamic ? JPH::EMotionType::Dynamic : JPH::EMotionType::Kinematic;
    // Keep both Dynamic and Kinematic bodies in Layers::MOVING to avoid thrashing NON_MOVING broadphase.
    const JPH::ObjectLayer layer = Layers::MOVING;

    const JPH::RVec3 pos(desc->position[0], desc->position[1], desc->position[2]);
    const JPH::Quat rot = to_jolt_quat(desc->rotation_xyzw);

    JPH::BodyCreationSettings settings(shape, pos, rot, motion, layer);
    settings.mLinearDamping = std::clamp(desc->linear_damping, 0.0f, 2.2f);
    settings.mAngularDamping = std::clamp(desc->angular_damping, 0.0f, 3.6f);
    settings.mRestitution = std::clamp(desc->restitution, 0.0f, 1.0f);
    settings.mFriction = is_dynamic
        ? std::clamp(desc->friction, 0.0f, 0.35f)
        : std::max(0.0f, desc->friction);
    settings.mMaxLinearVelocity = 12.0f;
    settings.mMaxAngularVelocity = 4.2f;
    settings.mAllowSleeping = false;

    if (is_dynamic) {
        // Clamp extreme PMX masses (e.g., 0.01g bangs or 200kg skirt hems) so joints stay stable.
        // Modestly scale rotational inertia for tiny 0.08-scaled hair-tip capsules without
        // introducing spin-lag across the face/chest on fast turns.
        const float mass = std::clamp(desc->mass, 0.25f, 10.0f);
        settings.mOverrideMassProperties = JPH::EOverrideMassProperties::CalculateInertia;
        settings.mMassPropertiesOverride.mMass = mass;
        settings.mInertiaMultiplier = std::clamp(0.05f / std::max(max_dim, 0.015f), 1.0f, 2.5f);
    }

    const uint32_t sub_group =
        (static_cast<uint32_t>(desc->collision_group & 0x0Fu))
        | (static_cast<uint32_t>(desc->collision_mask) << 4);
    const uint32_t unique_group_id = world->next_group_id++;
    settings.mCollisionGroup = JPH::CollisionGroup(
        world->group_filter.GetPtr(),
        unique_group_id,
        sub_group
    );

    JPH::BodyInterface &bi = world->physics_system.GetBodyInterface();
    const JPH::BodyID id = bi.CreateAndAddBody(
        settings,
        is_dynamic ? JPH::EActivation::Activate : JPH::EActivation::DontActivate
    );
    if (id.IsInvalid()) {
        return false;
    }

    if (is_dynamic) {
        world->dynamic_bodies.push_back(id);
    }

    *out_body_id = id.GetIndexAndSequenceNumber();
    return true;
}

bool mmn_jolt_world_add_joint_6dof(
    MmnJoltWorld *world,
    const MmnJoltJointDesc *desc
) {
    if (!world || !desc) {
        return false;
    }
    if (!is_finite3(desc->position) || !is_finite4(desc->rotation_xyzw)
        || !is_finite3(desc->position_min) || !is_finite3(desc->position_max)
        || !is_finite3(desc->rotation_min) || !is_finite3(desc->rotation_max)
        || !is_finite3(desc->position_spring) || !is_finite3(desc->rotation_spring)) {
        return false;
    }

    const JPH::BodyID id_a(desc->body_a);
    const JPH::BodyID id_b(desc->body_b);
    if (id_a.IsInvalid() || id_b.IsInvalid() || id_a == id_b) {
        return false;
    }

    JPH::SixDOFConstraintSettings settings;
    settings.mSpace = JPH::EConstraintSpace::WorldSpace;
    const JPH::RVec3 pos(desc->position[0], desc->position[1], desc->position[2]);
    const JPH::Quat rot = to_jolt_quat(desc->rotation_xyzw);
    const JPH::Vec3 axis_x = rot * JPH::Vec3::sAxisX();
    const JPH::Vec3 axis_y = rot * JPH::Vec3::sAxisY();

    settings.mPosition1 = pos;
    settings.mAxisX1 = axis_x;
    settings.mAxisY1 = axis_y;
    settings.mPosition2 = pos;
    settings.mAxisX2 = axis_x;
    settings.mAxisY2 = axis_y;
    settings.mSwingType = JPH::ESwingType::Pyramid;

    using EAxis = JPH::SixDOFConstraintSettings::EAxis;
    for (int i = 0; i < 3; ++i) {
        const auto axis = static_cast<EAxis>(EAxis::TranslationX + i);
        float lo = desc->position_min[i];
        float hi = desc->position_max[i];
        if (lo > hi) {
            std::swap(lo, hi);
        }
        if (std::abs(hi - lo) < 1e-6f && std::abs(lo) < 1e-6f) {
            settings.MakeFixedAxis(axis);
        } else if (std::abs(hi - lo) < 1e-6f) {
            settings.SetLimitedAxis(axis, lo, lo);
        } else {
            settings.SetLimitedAxis(axis, lo, hi);
            if (desc->position_spring[i] > 0.0f) {
                const float freq = std::clamp(desc->position_spring[i] * 0.25f, 0.2f, 6.0f);
                settings.mLimitsSpringSettings[i] = JPH::SpringSettings(
                    JPH::ESpringMode::FrequencyAndDamping,
                    freq,
                    0.70f
                );
            }
        }
    }

    float mid_euler[3] = { 0.0f, 0.0f, 0.0f };
    bool has_asymmetric = false;
    for (int i = 0; i < 3; ++i) {
        const auto axis = static_cast<EAxis>(EAxis::RotationX + i);
        float lo = std::clamp(desc->rotation_min[i], -JPH::JPH_PI, JPH::JPH_PI);
        float hi = std::clamp(desc->rotation_max[i], -JPH::JPH_PI, JPH::JPH_PI);
        if (lo > hi) {
            std::swap(lo, hi);
        }
        const bool is_zero_locked = (std::abs(hi - lo) < 1e-6f && std::abs(lo) < 1e-6f);
        if (is_zero_locked && desc->rotation_spring[i] <= 0.0f) {
            settings.MakeFixedAxis(axis);
        } else if (is_zero_locked) {
            // In PMX/Bullet, zero angular limits with nonzero spring stiffness act as a
            // flexible spring joint. Scale slack inversely with sqrt(rspr) so structural
            // joints hold shape while soft skirt/hair springs drape cleanly without clipping.
            const float base = (desc->rotation_spring[i] <= 100.0f) ? 0.62f : 0.55f;
            const float lim = std::clamp(
                base / std::sqrt(1.0f + desc->rotation_spring[i] * 0.01f),
                0.30f,
                base
            );
            settings.SetLimitedAxis(axis, -lim, lim);
        } else {
            const float mid = 0.5f * (lo + hi);
            const float half = 0.5f * (hi - lo);
            if (std::abs(mid) > 1e-4f) {
                mid_euler[i] = mid;
                has_asymmetric = true;
                settings.SetLimitedAxis(axis, -half, half);
            } else {
                settings.SetLimitedAxis(axis, lo, hi);
            }
        }
        if (desc->rotation_spring[i] > 0.0f) {
            // Keep PMX angular restoring springs soft and well-damped relative to gravity
            // so hair/skirts drape calmly without whipping outward or curling upward on floors.
            const float freq = std::clamp(std::sqrt(desc->rotation_spring[i]) * 0.022f, 0.015f, 0.28f);
            JPH::MotorSettings ms(
                JPH::ESpringMode::FrequencyAndDamping,
                freq,
                0.90f
            );
            // Cap angular motor torque so floor-resting capes/cloth flatten under 1g gravity
            // while still allowing skirt panels to recover from thigh pushes.
            ms.SetTorqueLimit(0.65f);
            settings.mMotorSettings[axis] = ms;
        }
    }

    JPH::Quat q_mid = JPH::Quat::sIdentity();
    if (has_asymmetric) {
        // Rotate Body 2's swing reference frame to (rmin + rmax) / 2 so Jolt's pyramid
        // swing cone centers accurately on asymmetric PMX skirt/hem limits.
        q_mid = JPH::Quat::sEulerAngles(JPH::Vec3(mid_euler[0], mid_euler[1], mid_euler[2]));
        const JPH::Quat frame2 = rot * q_mid;
        settings.mAxisX2 = frame2 * JPH::Vec3::sAxisX();
        settings.mAxisY2 = frame2 * JPH::Vec3::sAxisY();
    }

    JPH::Ref<JPH::TwoBodyConstraint> constraint;
    uint32_t group_id_a = 0;
    uint32_t group_id_b = 0;
    {
        const JPH::BodyID ids[2] = { id_a, id_b };
        JPH::BodyLockMultiWrite lock(world->physics_system.GetBodyLockInterface(), ids, 2);
        JPH::Body *b1 = lock.GetBody(0);
        JPH::Body *b2 = lock.GetBody(1);
        if (!b1 || !b2 || (!b1->IsDynamic() && !b2->IsDynamic())) {
            return false;
        }
        group_id_a = b1->GetCollisionGroup().GetGroupID();
        group_id_b = b2->GetCollisionGroup().GetGroupID();
        constraint = settings.Create(*b1, *b2);
    }

    if (!constraint) {
        return false;
    }

    world->group_filter->disable_pair(group_id_a, group_id_b);

    auto *six_dof = static_cast<JPH::SixDOFConstraint *>(constraint.GetPtr());
    for (int i = 0; i < 3; ++i) {
        if (desc->rotation_spring[i] > 0.0f) {
            six_dof->SetMotorState(
                static_cast<EAxis>(EAxis::RotationX + i),
                JPH::EMotorState::Position
            );
        }
    }
    // Keep motor target at the true rest pose (undoing q_mid shift on Body 2's frame).
    six_dof->SetTargetOrientationCS(has_asymmetric ? q_mid.Conjugated() : JPH::Quat::sIdentity());

    world->physics_system.AddConstraint(constraint);
    return true;
}

void mmn_jolt_world_set_body_transform(
    MmnJoltWorld *world,
    uint32_t body_id,
    const float position[3],
    const float rotation_xyzw[4]
) {
    if (!world || !position || !rotation_xyzw || !is_finite3(position) || !is_finite4(rotation_xyzw)) {
        return;
    }
    const JPH::BodyID id(body_id);
    JPH::BodyInterface &bi = world->physics_system.GetBodyInterface();
    if (id.IsInvalid() || !bi.IsAdded(id)) {
        return;
    }
    bi.SetPositionAndRotation(
        id,
        JPH::RVec3(position[0], position[1], position[2]),
        to_jolt_quat(rotation_xyzw),
        JPH::EActivation::Activate
    );
    if (bi.GetMotionType(id) == JPH::EMotionType::Dynamic) {
        // Damp residual linear velocity when anchoring/clamping so spin clamps never
        // inject sudden snap-back velocity into child hair or skirt strands.
        bi.SetLinearVelocity(id, bi.GetLinearVelocity(id) * 0.5f);
    }
}

void mmn_jolt_world_move_kinematic(
    MmnJoltWorld *world,
    uint32_t body_id,
    const float position[3],
    const float rotation_xyzw[4],
    float dt_seconds
) {
    if (!world || !position || !rotation_xyzw || !is_finite3(position) || !is_finite4(rotation_xyzw)
        || !std::isfinite(dt_seconds) || dt_seconds <= 0.0f) {
        return;
    }
    const JPH::BodyID id(body_id);
    JPH::BodyInterface &bi = world->physics_system.GetBodyInterface();
    if (id.IsInvalid() || !bi.IsAdded(id)) {
        return;
    }
    bi.MoveKinematic(
        id,
        JPH::RVec3(position[0], position[1], position[2]),
        to_jolt_quat(rotation_xyzw),
        dt_seconds
    );
}

void mmn_jolt_world_reset_body_transform(
    MmnJoltWorld *world,
    uint32_t body_id,
    const float position[3],
    const float rotation_xyzw[4]
) {
    if (!world || !position || !rotation_xyzw || !is_finite3(position) || !is_finite4(rotation_xyzw)) {
        return;
    }
    const JPH::BodyID id(body_id);
    JPH::BodyInterface &bi = world->physics_system.GetBodyInterface();
    if (id.IsInvalid() || !bi.IsAdded(id)) {
        return;
    }
    bi.SetPositionAndRotation(
        id,
        JPH::RVec3(position[0], position[1], position[2]),
        to_jolt_quat(rotation_xyzw),
        JPH::EActivation::Activate
    );
    bi.SetLinearAndAngularVelocity(id, JPH::Vec3::sZero(), JPH::Vec3::sZero());
}

bool mmn_jolt_world_get_body_transform(
    const MmnJoltWorld *world,
    uint32_t body_id,
    float out_position[3],
    float out_rotation_xyzw[4]
) {
    if (!world || !out_position || !out_rotation_xyzw) {
        return false;
    }
    const JPH::BodyID id(body_id);
    const JPH::BodyInterface &bi = world->physics_system.GetBodyInterface();
    if (id.IsInvalid() || !bi.IsAdded(id)) {
        return false;
    }
    JPH::RVec3 pos;
    JPH::Quat rot;
    bi.GetPositionAndRotation(id, pos, rot);
    out_position[0] = static_cast<float>(pos.GetX());
    out_position[1] = static_cast<float>(pos.GetY());
    out_position[2] = static_cast<float>(pos.GetZ());
    out_rotation_xyzw[0] = rot.GetX();
    out_rotation_xyzw[1] = rot.GetY();
    out_rotation_xyzw[2] = rot.GetZ();
    out_rotation_xyzw[3] = rot.GetW();
    return true;
}

void mmn_jolt_world_optimize_broadphase(MmnJoltWorld *world) {
    if (!world) {
        return;
    }
    world->physics_system.OptimizeBroadPhase();
}

void mmn_jolt_world_step(MmnJoltWorld *world, float dt_seconds, int32_t collision_steps) {
    if (!world || !std::isfinite(dt_seconds) || dt_seconds <= 0.0f) {
        return;
    }
    const int steps = std::clamp<int32_t>(collision_steps, 1, 16);
    world->physics_system.Update(dt_seconds, steps, &world->temp_allocator, &world->job_system);

    // Gentle upward-velocity and high-speed hair whip damper so light outer strands
    // do not whip straight up into the air during spins while hanging naturally under 1g.
    // Safe to use NoLock right after single-threaded Update() finishes.
    JPH::BodyInterface &bi = world->physics_system.GetBodyInterfaceNoLock();
    for (const JPH::BodyID id : world->dynamic_bodies) {
        if (id.IsInvalid() || !bi.IsAdded(id)) {
            continue;
        }
        JPH::Vec3 v = bi.GetLinearVelocity(id);
        bool modified = false;
        if (v.GetY() > 0.8f) {
            v.SetY(0.8f + (v.GetY() - 0.8f) * 0.50f);
            modified = true;
        }
        const float speed_sq = v.LengthSq();
        if (speed_sq > 25.0f) {
            const float speed = std::sqrt(speed_sq);
            const float target = 5.0f + (speed - 5.0f) * 0.75f;
            v *= (target / speed);
            modified = true;
        }
        if (modified) {
            bi.SetLinearVelocity(id, v);
        }

        // Gently damp high rotational whip so twin-tails/capes settle behind the torso
        // instead of wrapping across shoulders or curling upward off the floor.
        JPH::Vec3 w = bi.GetAngularVelocity(id);
        const float ang_sq = w.LengthSq();
        if (ang_sq > 6.25f) {
            const float ang = std::sqrt(ang_sq);
            const float target = 2.5f + (ang - 2.5f) * 0.70f;
            w *= (target / ang);
            bi.SetAngularVelocity(id, w);
        }
    }
}

} // extern "C"
