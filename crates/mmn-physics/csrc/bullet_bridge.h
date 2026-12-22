#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct MmnBulletWorld MmnBulletWorld;

enum {
    MMN_BT_SHAPE_SPHERE = 0,
    MMN_BT_SHAPE_BOX = 1,
    MMN_BT_SHAPE_CAPSULE = 2,
};

enum {
    MMN_BT_MOTION_KINEMATIC = 0,
    MMN_BT_MOTION_DYNAMIC = 1,
};

typedef struct MmnBulletBodyDesc {
    int32_t shape_type;
    float size[3];
    float position[3];
    float rotation_xyzw[4];
    int32_t motion_type;
    float mass;
    float linear_damping;
    float angular_damping;
    float restitution;
    float friction;
    uint8_t collision_group;
    uint16_t collision_mask;
} MmnBulletBodyDesc;

typedef struct MmnBulletJointDesc {
    int32_t body_a;
    int32_t body_b;
    float position[3];
    float rotation_xyzw[4];
    float position_min[3];
    float position_max[3];
    float rotation_min[3];
    float rotation_max[3];
    float position_spring[3];
    float rotation_spring[3];
} MmnBulletJointDesc;

MmnBulletWorld *mmn_bullet_world_create(float gravity_y);
void mmn_bullet_world_destroy(MmnBulletWorld *world);
int32_t mmn_bullet_world_add_body(MmnBulletWorld *world, const MmnBulletBodyDesc *desc);
bool mmn_bullet_world_add_joint_6dof(MmnBulletWorld *world, const MmnBulletJointDesc *desc);
void mmn_bullet_world_set_kinematic_transform(
    MmnBulletWorld *world,
    int32_t body_index,
    const float position[3],
    const float rotation_xyzw[4]
);
void mmn_bullet_world_set_body_transform(
    MmnBulletWorld *world,
    int32_t body_index,
    const float position[3],
    const float rotation_xyzw[4],
    bool zero_velocity
);
void mmn_bullet_world_translate_all_dynamic(
    MmnBulletWorld *world,
    const float delta[3],
    bool zero_velocity
);
void mmn_bullet_world_transform_all_dynamic(
    MmnBulletWorld *world,
    const float pivot_old[3],
    const float pivot_new[3],
    const float delta_rot_xyzw[4],
    bool zero_velocity
);
bool mmn_bullet_world_get_body_transform(
    const MmnBulletWorld *world,
    int32_t body_index,
    float out_position[3],
    float out_rotation_xyzw[4]
);
void mmn_bullet_world_step(
    MmnBulletWorld *world,
    float dt_seconds,
    int32_t max_sub_steps,
    float fixed_dt
);

#ifdef __cplusplus
} // extern "C"
#endif
