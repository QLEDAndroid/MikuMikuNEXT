// MikuMikuNEXT Community Starter Shader Pack (MIT License)
// Copy this folder to start a new standalone WGSL shader pack.
// Full specification: docs/SHADER_PACK_SPEC.md

// -----------------------------------------------------------------------------
// Group 0: Per-frame camera, directional shadow map, and controller morphs
// -----------------------------------------------------------------------------
struct CameraUniform {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    eye_edge: vec4<f32>,      // xyz = camera world pos, w = outline width factor
    light_dir_pad: vec4<f32>, // xyz = normalized light direction (traveling toward scene)
};

struct RaycastUniform {
    light_view_proj: mat4x4<f32>,
    params: vec4<f32>,       // x = light_intensity, y = shadow_strength, z = rim_strength, w = exposure
    sky_color: vec4<f32>,    // rgb = hemisphere sky color, w = shadow depth bias
    ground_color: vec4<f32>, // rgb = hemisphere ground color, w = 1.0 / shadow_map_res
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var<uniform> raycast: RaycastUniform;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;

// -----------------------------------------------------------------------------
// Group 1: Per-material uniforms and textures (mapped from canonical MmnMaterial)
// -----------------------------------------------------------------------------
struct MaterialUniform {
    diffuse: vec4<f32>,          // linear RGBA diffuse
    specular_power: vec4<f32>,   // rgb = specular tint, w = Blinn-Phong exponent
    ambient_env: vec4<f32>,      // rgb = linear ambient, w = sphere mode (0=off, 1=mul, 2=add)
    edge_color: vec4<f32>,       // linear RGBA outline color
    // x = edge_scale, y = draw_edge (0/1), z = has_sphere (0/1),
    // w = MaterialClass ID (0=Default, 1=Skin, 2=Hair, 3=Cloth, 4=Tights, 5=Eye, 6=Metal)
    flags_edge_scale: vec4<f32>,
};

@group(1) @binding(0) var<uniform> material: MaterialUniform;
@group(1) @binding(1) var diffuse_tex: texture_2d<f32>;
@group(1) @binding(2) var toon_tex: texture_2d<f32>;
@group(1) @binding(3) var sphere_tex: texture_2d<f32>;
@group(1) @binding(4) var tex_sampler: sampler;

// -----------------------------------------------------------------------------
// Skinned vertex input (produced by mmn-render GPU compute skinning pass)
// -----------------------------------------------------------------------------
struct VertexIn {
    @location(0) pos_edge: vec4<f32>,   // xyz = skinned world pos, w = per-vertex edge scale
    @location(1) normal_pad: vec4<f32>, // xyz = skinned world normal
    @location(2) uv_pad: vec4<f32>,     // xy = primary UV, zw = secondary UV2
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv2: vec2<f32>,
};

// Safe normalize avoids NaNs on degenerate zero-length normals.
fn safe_norm(v: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    if l2 > 1e-8 {
        return v * inverseSqrt(l2);
    }
    return vec3<f32>(0.0, 1.0, 0.0);
}

// Required shadow-map vertex entry point.
@vertex
fn vs_shadow(v: VertexIn) -> @builtin(position) vec4<f32> {
    return raycast.light_view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
}

// Main vertex shader.
@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    let world_pos = v.pos_edge.xyz;
    out.clip_pos = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.world_pos = world_pos;
    out.world_normal = v.normal_pad.xyz;
    out.uv = v.uv_pad.xy;
    out.uv2 = v.uv_pad.zw;
    return out;
}

// Main fragment shader (returns linear HDR/LDR color; target format applies sRGB).
@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let tex = textureSample(diffuse_tex, tex_sampler, in.uv);
    let alpha = tex.a * material.diffuse.a;
    if alpha < 0.01 {
        discard;
    }

    let n = safe_norm(in.world_normal);
    let l = safe_norm(-camera.light_dir_pad.xyz);
    let v = safe_norm(camera.eye_edge.xyz - in.world_pos);
    let ndotl = max(dot(n, l), 0.0);

    let albedo = tex.rgb * material.diffuse.rgb;
    let hemi = mix(raycast.ground_color.rgb, raycast.sky_color.rgb, clamp(n.y * 0.5 + 0.5, 0.0, 1.0));
    let rim = pow(clamp(1.0 - max(dot(n, v), 0.0), 0.0, 1.0), 3.0) * raycast.params.z;

    let lit = albedo * (ndotl * raycast.params.x + hemi * 0.45) + vec3<f32>(rim * 0.5);
    return vec4<f32>(clamp(lit * raycast.params.w, vec3<f32>(0.0), vec3<f32>(1.0)), alpha);
}

// Inverted-hull outline vertex shader.
@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * max(clip_base.w, 0.01);
    let extruded = v.pos_edge.xyz + safe_norm(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

// Inverted-hull outline fragment shader.
@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return material.edge_color;
}
