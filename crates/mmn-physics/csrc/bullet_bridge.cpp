#include "bullet_bridge.h"

#include <BulletCollision/BroadphaseCollision/btDbvtBroadphase.h>
#include <BulletCollision/CollisionDispatch/btCollisionDispatcher.h>
#include <BulletCollision/CollisionDispatch/btDefaultCollisionConfiguration.h>
#include <BulletCollision/CollisionShapes/btBoxShape.h>
#include <BulletCollision/CollisionShapes/btCapsuleShape.h>
#include <BulletCollision/CollisionShapes/btSphereShape.h>
#include <BulletCollision/CollisionShapes/btStaticPlaneShape.h>
#include <BulletDynamics/ConstraintSolver/btGeneric6DofSpringConstraint.h>
#include <BulletDynamics/ConstraintSolver/btSequentialImpulseConstraintSolver.h>
#include <BulletDynamics/Dynamics/btDiscreteDynamicsWorld.h>
#include <BulletDynamics/Dynamics/btRigidBody.h>
#include <LinearMath/btDefaultMotionState.h>

#include <algorithm>
#include <cmath>
#include <memory>
#include <vector>

namespace {

inline bool is_finite3(const float v[3]) {
    return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]);
}

inline bool is_finite4(const float v[4]) {
    return std::isfinite(v[0]) && std::isfinite(v[1]) && std::isfinite(v[2]) && std::isfinite(v[3]);
}

inline btQuaternion to_bt_quat(const float xyzw[4]) {
    btQuaternion q(xyzw[0], xyzw[1], xyzw[2], xyzw[3]);
    if (q.length2() < 1e-12f) {
        return btQuaternion::getIdentity();
    }
    return q.normalized();
}

inline btTransform to_bt_transform(const float pos[3], const float rot_xyzw[4]) {
    btTransform t;
    t.setIdentity();
    t.setOrigin(btVector3(pos[0], pos[1], pos[2]));
    t.setRotation(to_bt_quat(rot_xyzw));
    return t;
}

class KinematicMotionState final : public btMotionState {
public:
    explicit KinematicMotionState(const btTransform &initial) : m_transform(initial) {}

    void getWorldTransform(btTransform &worldTrans) const override {
        worldTrans = m_transform;
    }

    void setWorldTransform(const btTransform &worldTrans) override {
        m_transform = worldTrans;
    }

    btTransform m_transform;
};

} // namespace

struct MmnBulletWorld {
    std::unique_ptr<btDefaultCollisionConfiguration> config;
    std::unique_ptr<btCollisionDispatcher> dispatcher;
    std::unique_ptr<btDbvtBroadphase> broadphase;
    std::unique_ptr<btSequentialImpulseConstraintSolver> solver;
    std::unique_ptr<btDiscreteDynamicsWorld> world;

    std::vector<std::unique_ptr<btCollisionShape>> shapes;
    std::vector<std::unique_ptr<btMotionState>> motion_states;
    std::vector<std::unique_ptr<btRigidBody>> bodies;
    std::vector<std::unique_ptr<btGeneric6DofSpringConstraint>> constraints;

    // Ground plane matching stock MMD floor (y = 0 in raw MMD units).
    std::unique_ptr<btStaticPlaneShape> floor_shape;
    std::unique_ptr<btDefaultMotionState> floor_state;
    std::unique_ptr<btRigidBody> floor_body;

    explicit MmnBulletWorld(float gravity_y) {
        config = std::make_unique<btDefaultCollisionConfiguration>();
        dispatcher = std::make_unique<btCollisionDispatcher>(config.get());
        broadphase = std::make_unique<btDbvtBroadphase>();
        solver = std::make_unique<btSequentialImpulseConstraintSolver>();
        world = std::make_unique<btDiscreteDynamicsWorld>(
            dispatcher.get(),
            broadphase.get(),
            solver.get(),
            config.get()
        );
        world->setGravity(btVector3(0.0f, gravity_y, 0.0f));
        btContactSolverInfo &info = world->getSolverInfo();
        info.m_numIterations = 10;
        info.m_splitImpulse = true;

        floor_shape = std::make_unique<btStaticPlaneShape>(btVector3(0.0f, 1.0f, 0.0f), 0.0f);
        floor_state = std::make_unique<btDefaultMotionState>(btTransform::getIdentity());
        btRigidBody::btRigidBodyConstructionInfo floor_info(
            0.0f,
            floor_state.get(),
            floor_shape.get(),
            btVector3(0.0f, 0.0f, 0.0f)
        );
        floor_info.m_friction = 0.5f;
        floor_body = std::make_unique<btRigidBody>(floor_info);
        world->addRigidBody(floor_body.get(), 1, static_cast<short>(0xFFFF));
    }

    ~MmnBulletWorld() {
        for (auto &c : constraints) {
            if (world && c) {
                world->removeConstraint(c.get());
            }
        }
        constraints.clear();
        for (auto &b : bodies) {
            if (world && b) {
                world->removeRigidBody(b.get());
            }
        }
        bodies.clear();
        if (world && floor_body) {
            world->removeRigidBody(floor_body.get());
        }
        floor_body.reset();
        motion_states.clear();
        shapes.clear();
    }
};

extern "C" {

MmnBulletWorld *mmn_bullet_world_create(float gravity_y) {
    const float gy = std::isfinite(gravity_y) ? gravity_y : -98.0f;
    return new MmnBulletWorld(gy);
}

void mmn_bullet_world_destroy(MmnBulletWorld *world) {
    delete world;
}

int32_t mmn_bullet_world_add_body(MmnBulletWorld *world, const MmnBulletBodyDesc *desc) {
    if (!world || !desc) {
        return -1;
    }
    if (!is_finite3(desc->size) || !is_finite3(desc->position) || !is_finite4(desc->rotation_xyzw)
        || !std::isfinite(desc->mass) || !std::isfinite(desc->linear_damping)
        || !std::isfinite(desc->angular_damping) || !std::isfinite(desc->restitution)
        || !std::isfinite(desc->friction)) {
        return -1;
    }

    std::unique_ptr<btCollisionShape> shape;
    switch (desc->shape_type) {
    case MMN_BT_SHAPE_SPHERE: {
        const float r = std::max(desc->size[0], 1e-4f);
        shape = std::make_unique<btSphereShape>(r);
        break;
    }
    case MMN_BT_SHAPE_BOX: {
        shape = std::make_unique<btBoxShape>(btVector3(
            std::max(desc->size[0], 1e-4f),
            std::max(desc->size[1], 1e-4f),
            std::max(desc->size[2], 1e-4f)
        ));
        break;
    }
    case MMN_BT_SHAPE_CAPSULE: {
        const float r = std::max(desc->size[0], 1e-4f);
        const float hh = std::max(desc->size[1], 1e-4f);
        shape = std::make_unique<btCapsuleShape>(r, hh * 2.0f);
        break;
    }
    default:
        return -1;
    }

    const bool is_dynamic = (desc->motion_type == MMN_BT_MOTION_DYNAMIC);
    const btScalar mass = is_dynamic ? std::max(desc->mass, 1e-3f) : 0.0f;
    btVector3 local_inertia(0.0f, 0.0f, 0.0f);
    if (is_dynamic) {
        shape->calculateLocalInertia(mass, local_inertia);
    }

    const btTransform initial = to_bt_transform(desc->position, desc->rotation_xyzw);
    std::unique_ptr<btMotionState> ms;
    if (is_dynamic) {
        ms = std::make_unique<btDefaultMotionState>(initial);
    } else {
        ms = std::make_unique<KinematicMotionState>(initial);
    }

    btRigidBody::btRigidBodyConstructionInfo ci(mass, ms.get(), shape.get(), local_inertia);
    ci.m_linearDamping = std::clamp(desc->linear_damping, 0.0f, 1.0f);
    ci.m_angularDamping = std::clamp(desc->angular_damping, 0.0f, 1.0f);
    ci.m_restitution = std::clamp(desc->restitution, 0.0f, 1.0f);
    ci.m_friction = std::max(desc->friction, 0.0f);

    auto body = std::make_unique<btRigidBody>(ci);
    body->setActivationState(DISABLE_DEACTIVATION);
    if (!is_dynamic) {
        body->setCollisionFlags(body->getCollisionFlags() | btCollisionObject::CF_KINEMATIC_OBJECT);
    }
    body->setSleepingThresholds(0.0f, 0.0f);

    const short group_bit = static_cast<short>(1u << (desc->collision_group & 0x0Fu));
    const short mask_bits = static_cast<short>(desc->collision_mask);
    world->world->addRigidBody(body.get(), group_bit, mask_bits);

    const int32_t idx = static_cast<int32_t>(world->bodies.size());
    world->shapes.push_back(std::move(shape));
    world->motion_states.push_back(std::move(ms));
    world->bodies.push_back(std::move(body));
    return idx;
}

bool mmn_bullet_world_add_joint_6dof(MmnBulletWorld *world, const MmnBulletJointDesc *desc) {
    if (!world || !desc) {
        return false;
    }
    if (desc->body_a < 0 || desc->body_b < 0
        || static_cast<size_t>(desc->body_a) >= world->bodies.size()
        || static_cast<size_t>(desc->body_b) >= world->bodies.size()
        || desc->body_a == desc->body_b) {
        return false;
    }
    if (!is_finite3(desc->position) || !is_finite4(desc->rotation_xyzw)
        || !is_finite3(desc->position_min) || !is_finite3(desc->position_max)
        || !is_finite3(desc->rotation_min) || !is_finite3(desc->rotation_max)
        || !is_finite3(desc->position_spring) || !is_finite3(desc->rotation_spring)) {
        return false;
    }

    btRigidBody *ba = world->bodies[static_cast<size_t>(desc->body_a)].get();
    btRigidBody *bb = world->bodies[static_cast<size_t>(desc->body_b)].get();
    const btTransform joint_world = to_bt_transform(desc->position, desc->rotation_xyzw);
    const btTransform frame_a = ba->getCenterOfMassTransform().inverse() * joint_world;
    const btTransform frame_b = bb->getCenterOfMassTransform().inverse() * joint_world;

    // useLinearReferenceFrameA = true matches stock MMD / saba / three.js MMDPhysics.
    auto c = std::make_unique<btGeneric6DofSpringConstraint>(*ba, *bb, frame_a, frame_b, true);
    c->setLinearLowerLimit(btVector3(desc->position_min[0], desc->position_min[1], desc->position_min[2]));
    c->setLinearUpperLimit(btVector3(desc->position_max[0], desc->position_max[1], desc->position_max[2]));
    c->setAngularLowerLimit(btVector3(desc->rotation_min[0], desc->rotation_min[1], desc->rotation_min[2]));
    c->setAngularUpperLimit(btVector3(desc->rotation_max[0], desc->rotation_max[1], desc->rotation_max[2]));

    for (int i = 0; i < 3; ++i) {
        if (std::abs(desc->position_max[i] - desc->position_min[i]) < 1e-4f) {
            c->setParam(BT_CONSTRAINT_STOP_ERP, 0.6f, i);
        }
        if (std::abs(desc->position_spring[i]) > 1e-6f) {
            c->enableSpring(i, true);
            c->setStiffness(i, desc->position_spring[i]);
        }
        if (std::abs(desc->rotation_spring[i]) > 1e-6f) {
            c->enableSpring(i + 3, true);
            c->setStiffness(i + 3, desc->rotation_spring[i]);
        }
    }
    c->setEquilibriumPoint();

    // disableCollisionsBetweenLinkedBodies = false matches stock MMD Bullet semantics.
    world->world->addConstraint(c.get(), false);
    world->constraints.push_back(std::move(c));
    return true;
}

void mmn_bullet_world_set_kinematic_transform(
    MmnBulletWorld *world,
    int32_t body_index,
    const float position[3],
    const float rotation_xyzw[4]
) {
    if (!world || body_index < 0 || static_cast<size_t>(body_index) >= world->bodies.size()) {
        return;
    }
    if (!is_finite3(position) || !is_finite4(rotation_xyzw)) {
        return;
    }
    const btTransform tf = to_bt_transform(position, rotation_xyzw);
    auto *ms = static_cast<KinematicMotionState *>(world->motion_states[static_cast<size_t>(body_index)].get());
    ms->m_transform = tf;
    // Do NOT overwrite body world/interpolation transforms here: Bullet3's
    // btRigidBody::saveKinematicState computes swept linear/angular velocity
    // from (motionState - interpolationWorldTransform) / timeStep.
}

void mmn_bullet_world_set_body_transform(
    MmnBulletWorld *world,
    int32_t body_index,
    const float position[3],
    const float rotation_xyzw[4],
    bool zero_velocity
) {
    if (!world || body_index < 0 || static_cast<size_t>(body_index) >= world->bodies.size()) {
        return;
    }
    if (!is_finite3(position) || !is_finite4(rotation_xyzw)) {
        return;
    }
    const btTransform tf = to_bt_transform(position, rotation_xyzw);
    btRigidBody *body = world->bodies[static_cast<size_t>(body_index)].get();
    body->setCenterOfMassTransform(tf);
    body->setWorldTransform(tf);
    if (zero_velocity) {
        body->setInterpolationWorldTransform(tf);
    }
    if (body->getMotionState()) {
        body->getMotionState()->setWorldTransform(tf);
    }
    if (zero_velocity) {
        body->setLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
        body->setAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
    }
}

bool mmn_bullet_world_get_body_transform(
    const MmnBulletWorld *world,
    int32_t body_index,
    float out_position[3],
    float out_rotation_xyzw[4]
) {
    if (!world || !out_position || !out_rotation_xyzw
        || body_index < 0 || static_cast<size_t>(body_index) >= world->bodies.size()) {
        return false;
    }
    const btRigidBody *body = world->bodies[static_cast<size_t>(body_index)].get();
    const btTransform &tf = body->getCenterOfMassTransform();
    const btVector3 &o = tf.getOrigin();
    const btQuaternion q = tf.getRotation();
    out_position[0] = o.x();
    out_position[1] = o.y();
    out_position[2] = o.z();
    out_rotation_xyzw[0] = q.x();
    out_rotation_xyzw[1] = q.y();
    out_rotation_xyzw[2] = q.z();
    out_rotation_xyzw[3] = q.w();
    return true;
}

void mmn_bullet_world_step(
    MmnBulletWorld *world,
    float dt_seconds,
    int32_t max_sub_steps,
    float fixed_dt
) {
    if (!world || !std::isfinite(dt_seconds) || dt_seconds <= 0.0f) {
        return;
    }
    const int sub = std::clamp<int>(max_sub_steps, 1, 10);
    const float fdt = (std::isfinite(fixed_dt) && fixed_dt > 1e-5f) ? fixed_dt : (1.0f / 120.0f);
    world->world->stepSimulation(dt_seconds, sub, fdt);
}

} // extern "C"
