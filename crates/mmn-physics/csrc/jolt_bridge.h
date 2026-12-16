#ifndef MMN_JOLT_BRIDGE_H
#define MMN_JOLT_BRIDGE_H

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MmnJoltWorld MmnJoltWorld;

typedef enum MmnJoltShapeType {
    MMN_SHAPE_SPHERE = 0,
    MMN_SHAPE_BOX = 1,
    MMN_SHAPE_CAPSULE = 2
} MmnJoltShapeType;

typedef enum MmnJoltMotionType {
    MMN_MOTION_KINEMATIC = 0,
    MMN_MOTION_DYNAMIC = 1
} MmnJoltMotionType;

typedef struct MmnJoltBodyDesc {
    uint32_t shape_type;
    float size[3];
    float position[3];
    float rotation_xyzw[4];
    uint32_t motion_type;
    float mass;
    float linear_damping;
    float angular_damping;
    float restitution;
    float friction;
    uint8_t collision_group;
    uint16_t collision_mask;
} MmnJoltBodyDesc;

typedef struct MmnJoltJointDesc {
    uint32_t body_a;
    uint32_t body_b;
    float position[3];
    float rotation_xyzw[4];
    float position_min[3];
    float position_max[3];
    float rotation_min[3];
    float rotation_max[3];
    float position_spring[3];
    float rotation_spring[3];
} MmnJoltJointDesc;

MmnJoltWorld *mmn_jolt_world_create(float gravity_y);
void mmn_jolt_world_destroy(MmnJoltWorld *world);
void mmn_jolt_world_set_gravity(MmnJoltWorld *world, float gravity_y);
void mmn_jolt_world_set_solver_iterations(
    MmnJoltWorld *world,
    int32_t velocity_steps,
    int32_t position_steps
);

bool mmn_jolt_world_add_body(
    MmnJoltWorld *world,
    const MmnJoltBodyDesc *desc,
    uint32_t *out_body_id
);

bool mmn_jolt_world_add_joint_6dof(
    MmnJoltWorld *world,
    const MmnJoltJointDesc *desc
);

void mmn_jolt_world_set_body_transform(
    MmnJoltWorld *world,
    uint32_t body_id,
    const float position[3],
    const float rotation_xyzw[4]
);

void mmn_jolt_world_move_kinematic(
    MmnJoltWorld *world,
    uint32_t body_id,
    const float position[3],
    const float rotation_xyzw[4],
    float dt_seconds
);

void mmn_jolt_world_reset_body_transform(
    MmnJoltWorld *world,
    uint32_t body_id,
    const float position[3],
    const float rotation_xyzw[4]
);

bool mmn_jolt_world_get_body_transform(
    const MmnJoltWorld *world,
    uint32_t body_id,
    float out_position[3],
    float out_rotation_xyzw[4]
);

void mmn_jolt_world_optimize_broadphase(MmnJoltWorld *world);
void mmn_jolt_world_step(MmnJoltWorld *world, float dt_seconds, int32_t collision_steps);

#ifdef __cplusplus
}
#endif

#endif // MMN_JOLT_BRIDGE_H
