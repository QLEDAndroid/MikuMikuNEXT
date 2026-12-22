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

struct LockedJointClamp {
    int32_t body_a;
    int32_t body_b;
    btVector3 anchor_in_a;
    btVector3 anchor_in_b;
    btScalar max_sep;
};

constexpr btScalar kMaxLinearSpeed = 80.0f;  // MMD units/s (~6.4 m/s)
constexpr btScalar kMaxAngularSpeed = 20.0f; // rad/s
constexpr btScalar kLockedJointMaxSep = 0.35f; // MMD units (~2.8 cm)

void clamp_velocities_tick_callback(btDynamicsWorld *world, btScalar /*timeStep*/) {
    const int count = world->getNumCollisionObjects();
    for (int i = 0; i < count; ++i) {
        btRigidBody *body = btRigidBody::upcast(world->getCollisionObjectArray()[i]);
        if (!body || body->isStaticOrKinematicObject()) {
            continue;
        }
        btVector3 lv = body->getLinearVelocity();
        if (!std::isfinite(lv.x()) || !std::isfinite(lv.y()) || !std::isfinite(lv.z())) {
            body->setLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
        } else if (lv.length2() > kMaxLinearSpeed * kMaxLinearSpeed) {
            body->setLinearVelocity(lv * (kMaxLinearSpeed / lv.length()));
        }
        btVector3 av = body->getAngularVelocity();
        if (!std::isfinite(av.x()) || !std::isfinite(av.y()) || !std::isfinite(av.z())) {
            body->setAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        } else if (av.length2() > kMaxAngularSpeed * kMaxAngularSpeed) {
            body->setAngularVelocity(av * (kMaxAngularSpeed / av.length()));
        }
    }
}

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
    std::vector<LockedJointClamp> locked_joints;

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
        info.m_numIterations = 20;
        info.m_splitImpulse = true;
        info.m_splitImpulsePenetrationThreshold = -0.02f;
        world->setInternalTickCallback(clamp_velocities_tick_callback, this, false);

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
    } else {
        // Enable CCD on thin fast-moving hair/cloth bodies to prevent tunneling.
        float min_dim = std::max(desc->size[0], 1e-4f);
        if (desc->shape_type == MMN_BT_SHAPE_BOX) {
            min_dim = std::min({
                std::max(desc->size[0], 1e-4f),
                std::max(desc->size[1], 1e-4f),
                std::max(desc->size[2], 1e-4f),
            });
        } else if (desc->shape_type == MMN_BT_SHAPE_CAPSULE) {
            min_dim = std::min(std::max(desc->size[0], 1e-4f), std::max(desc->size[1], 1e-4f));
        }
        if (min_dim < 0.8f) {
            const float thresh = std::max(min_dim * 0.5f, 0.05f);
            body->setCcdMotionThreshold(thresh);
            body->setCcdSweptSphereRadius(thresh * 0.5f);
        }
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
            c->setStiffness(i + 3, std::min(desc->rotation_spring[i], 30.0f));
            c->setDamping(i + 3, 0.5f);
        }
    }
    c->setEquilibriumPoint();

    // Disable collisions between directly linked bodies (matches Jolt behavior) so adjacent
    // skirt/waist panels never pinch-eject backward through thighs during fast motion.
    world->world->addConstraint(c.get(), true);
    world->constraints.push_back(std::move(c));

    // Record EVERY dynamic joint for universal post-step tether clamping so no
    // vest/skirt/tie body can ever shoot far away or spike DBVT broadphase.
    bool all_locked = true;
    float max_lin_limit = 0.0f;
    for (int i = 0; i < 3; ++i) {
        const float span = std::abs(desc->position_max[i] - desc->position_min[i]);
        const float abs_lim = std::max(std::abs(desc->position_min[i]), std::abs(desc->position_max[i]));
        if (span >= 1e-4f || std::abs(desc->position_min[i]) >= 1e-4f) {
            all_locked = false;
        }
        max_lin_limit = std::max(max_lin_limit, abs_lim);
    }
    LockedJointClamp lc;
    lc.body_a = desc->body_a;
    lc.body_b = desc->body_b;
    lc.anchor_in_a = frame_a.getOrigin();
    lc.anchor_in_b = frame_b.getOrigin();
    lc.max_sep = all_locked ? kLockedJointMaxSep : (max_lin_limit + 0.8f);
    world->locked_joints.push_back(lc);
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

void mmn_bullet_world_translate_all_dynamic(
    MmnBulletWorld *world,
    const float delta[3],
    bool zero_velocity
) {
    if (!world || !delta || !is_finite3(delta)) {
        return;
    }
    const btVector3 d(delta[0], delta[1], delta[2]);
    for (auto &body : world->bodies) {
        if (!body || body->isStaticOrKinematicObject()) {
            continue;
        }
        btTransform tf = body->getCenterOfMassTransform();
        tf.setOrigin(tf.getOrigin() + d);
        body->setCenterOfMassTransform(tf);
        body->setWorldTransform(tf);
        body->setInterpolationWorldTransform(tf);
        if (body->getMotionState()) {
            body->getMotionState()->setWorldTransform(tf);
        }
        if (zero_velocity) {
            body->setLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
            body->setAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        }
    }
}

void mmn_bullet_world_transform_all_dynamic(
    MmnBulletWorld *world,
    const float pivot_old[3],
    const float pivot_new[3],
    const float delta_rot_xyzw[4],
    bool zero_velocity
) {
    if (!world || !pivot_old || !pivot_new || !delta_rot_xyzw
        || !is_finite3(pivot_old) || !is_finite3(pivot_new) || !is_finite4(delta_rot_xyzw)) {
        return;
    }
    const btVector3 p_old(pivot_old[0], pivot_old[1], pivot_old[2]);
    const btVector3 p_new(pivot_new[0], pivot_new[1], pivot_new[2]);
    const btQuaternion q_delta = to_bt_quat(delta_rot_xyzw);
    const btMatrix3x3 m_delta(q_delta);

    for (auto &body : world->bodies) {
        if (!body || body->isStaticOrKinematicObject()) {
            continue;
        }
        btTransform tf = body->getCenterOfMassTransform();
        const btVector3 rel = tf.getOrigin() - p_old;
        tf.setOrigin(p_new + m_delta * rel);
        btQuaternion q_new = q_delta * tf.getRotation();
        if (q_new.length2() > 1e-12f) {
            q_new.normalize();
        } else {
            q_new = btQuaternion::getIdentity();
        }
        tf.setRotation(q_new);
        body->setCenterOfMassTransform(tf);
        body->setWorldTransform(tf);
        body->setInterpolationWorldTransform(tf);
        if (body->getMotionState()) {
            body->getMotionState()->setWorldTransform(tf);
        }
        if (zero_velocity) {
            body->setLinearVelocity(btVector3(0.0f, 0.0f, 0.0f));
            body->setAngularVelocity(btVector3(0.0f, 0.0f, 0.0f));
        }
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
    const float clamped_dt = std::min(dt_seconds, 1.0f / 30.0f);
    const int sub = std::clamp<int>(max_sub_steps, 1, 2);
    const float fdt = (std::isfinite(fixed_dt) && fixed_dt > 1e-5f) ? fixed_dt : (1.0f / 60.0f);
    world->world->stepSimulation(clamped_dt, sub, fdt);

    // Post-step locked-joint distance clamp to prevent pinch-ejection spikes.
    for (int pass = 0; pass < 2; ++pass) {
        for (const auto &lc : world->locked_joints) {
            btRigidBody *ba = world->bodies[static_cast<size_t>(lc.body_a)].get();
            btRigidBody *bb = world->bodies[static_cast<size_t>(lc.body_b)].get();
            if (!ba || !bb) {
                continue;
            }
            const bool a_dyn = !ba->isStaticOrKinematicObject();
            const bool b_dyn = !bb->isStaticOrKinematicObject();
            if (!a_dyn && !b_dyn) {
                continue;
            }
            btTransform ta = ba->getCenterOfMassTransform();
            btTransform tb = bb->getCenterOfMassTransform();
            const btVector3 wa = ta * lc.anchor_in_a;
            const btVector3 wb = tb * lc.anchor_in_b;
            const btVector3 diff = wb - wa;
            const btScalar dist2 = diff.length2();
            if (!std::isfinite(dist2) || dist2 <= lc.max_sep * lc.max_sep) {
                continue;
            }
            const btScalar dist = std::sqrt(dist2);
            const btVector3 dir = diff / dist;
            const btVector3 excess = dir * (dist - lc.max_sep);

            const btScalar inv_a = a_dyn ? ba->getInvMass() : 0.0f;
            const btScalar inv_b = b_dyn ? bb->getInvMass() : 0.0f;
            const btScalar inv_sum = inv_a + inv_b;
            if (inv_sum <= 1e-8f) {
                continue;
            }
            if (a_dyn) {
                const btVector3 corr_a = excess * (inv_a / inv_sum);
                ta.setOrigin(ta.getOrigin() + corr_a);
                ba->setCenterOfMassTransform(ta);
                ba->setWorldTransform(ta);
                if (ba->getMotionState()) {
                    ba->getMotionState()->setWorldTransform(ta);
                }
                const btScalar vn = ba->getLinearVelocity().dot(dir);
                if (vn < 0.0f) {
                    ba->setLinearVelocity(ba->getLinearVelocity() - dir * (vn * 0.8f));
                }
            }
            if (b_dyn) {
                const btVector3 corr_b = excess * (inv_b / inv_sum);
                tb.setOrigin(tb.getOrigin() - corr_b);
                bb->setCenterOfMassTransform(tb);
                bb->setWorldTransform(tb);
                if (bb->getMotionState()) {
                    bb->getMotionState()->setWorldTransform(tb);
                }
                const btScalar vn = bb->getLinearVelocity().dot(dir);
                if (vn > 0.0f) {
                    bb->setLinearVelocity(bb->getLinearVelocity() - dir * (vn * 0.8f));
                }
            }
        }
    }
}

} // extern "C"
