struct BaseVertex {
    pos_edge: vec4<f32>,
    normal_pad: vec4<f32>,
    uv_pad: vec4<f32>,
    joints: vec4<u32>,
    weights: vec4<f32>,
};

struct SkinnedVertex {
    pos_edge: vec4<f32>,
    normal_pad: vec4<f32>,
    uv_pad: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> base_vertices: array<BaseVertex>;
@group(0) @binding(1) var<storage, read> morph_deltas: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> bone_matrices: array<mat4x4<f32>>;
@group(0) @binding(3) var<storage, read_write> skinned_vertices: array<SkinnedVertex>;

@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    let count = arrayLength(&base_vertices);
    if idx >= count {
        return;
    }

    let v = base_vertices[idx];
    let delta = morph_deltas[idx].xyz;
    let local_pos = vec4<f32>(v.pos_edge.xyz + delta, 1.0);
    let local_nrm = v.normal_pad.xyz;

    let bone_count = arrayLength(&bone_matrices);
    var skin_mat = mat4x4<f32>(
        vec4<f32>(0.0, 0.0, 0.0, 0.0),
        vec4<f32>(0.0, 0.0, 0.0, 0.0),
        vec4<f32>(0.0, 0.0, 0.0, 0.0),
        vec4<f32>(0.0, 0.0, 0.0, 0.0),
    );
    var total_w = 0.0;

    for (var i = 0u; i < 4u; i = i + 1u) {
        let w = v.weights[i];
        let b = v.joints[i];
        if w > 0.0 && b < bone_count {
            skin_mat = skin_mat + bone_matrices[b] * w;
            total_w = total_w + w;
        }
    }

    if total_w <= 0.0001 {
        skin_mat = mat4x4<f32>(
            vec4<f32>(1.0, 0.0, 0.0, 0.0),
            vec4<f32>(0.0, 1.0, 0.0, 0.0),
            vec4<f32>(0.0, 0.0, 1.0, 0.0),
            vec4<f32>(0.0, 0.0, 0.0, 1.0),
        );
    }

    let world_pos = (skin_mat * local_pos).xyz;
    let nrm_mat = mat3x3<f32>(
        skin_mat[0].xyz,
        skin_mat[1].xyz,
        skin_mat[2].xyz,
    );
    let raw_nrm = nrm_mat * local_nrm;
    let nrm_len = length(raw_nrm);
    let world_nrm = select(vec3<f32>(0.0, 1.0, 0.0), raw_nrm / nrm_len, nrm_len > 1e-5);

    skinned_vertices[idx] = SkinnedVertex(
        vec4<f32>(world_pos, v.pos_edge.w),
        vec4<f32>(world_nrm, 0.0),
        v.uv_pad,
    );
}
