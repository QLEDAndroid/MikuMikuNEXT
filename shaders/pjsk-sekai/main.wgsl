// MikuMikuNEXT Standalone Shader Pack: pjsk-sekai (MIT License)
// Clean bright anime look with UV2 shadow-hint modulation, _H-style shadow tint, and crisp rim.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    eye_edge: vec4<f32>,
    light_dir_pad: vec4<f32>,
};

struct RaycastUniform {
    light_view_proj: mat4x4<f32>,
    params: vec4<f32>,
    sky_color: vec4<f32>,
    ground_color: vec4<f32>,
};

struct MaterialUniform {
    diffuse: vec4<f32>,
    specular_power: vec4<f32>,
    ambient_env: vec4<f32>,
    edge_color: vec4<f32>,
    flags_edge_scale: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var<uniform> raycast: RaycastUniform;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;

@group(1) @binding(0) var<uniform> material: MaterialUniform;
@group(1) @binding(1) var diffuse_tex: texture_2d<f32>;
@group(1) @binding(2) var toon_tex: texture_2d<f32>;
@group(1) @binding(3) var sphere_tex: texture_2d<f32>;
@group(1) @binding(4) var tex_sampler: sampler;

struct VertexIn {
    @location(0) pos_edge: vec4<f32>,
    @location(1) normal_pad: vec4<f32>,
    @location(2) uv_pad: vec4<f32>,
};

struct VertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) uv2: vec2<f32>,
};

fn safe_norm(v: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    if l2 > 1e-8 {
        return v * inverseSqrt(l2);
    }
    return vec3<f32>(0.0, 1.0, 0.0);
}

fn sample_shadow(world_pos: vec3<f32>) -> f32 {
    let lc = raycast.light_view_proj * vec4<f32>(world_pos, 1.0);
    if lc.w <= 1e-5 {
        return 1.0;
    }
    let ndc = lc.xyz / lc.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    let vis = textureSampleCompareLevel(shadow_map, shadow_sampler, uv, ndc.z - raycast.sky_color.w);
    return mix(1.0, vis, clamp(raycast.params.y * 0.5, 0.0, 1.0));
}

@vertex
fn vs_shadow(v: VertexIn) -> @builtin(position) vec4<f32> {
    return raycast.light_view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
}

@vertex
fn vs_main(v: VertexIn) -> VertexOut {
    var out: VertexOut;
    let wp = v.pos_edge.xyz;
    out.clip_pos = camera.view_proj * vec4<f32>(wp, 1.0);
    out.world_pos = wp;
    out.world_normal = v.normal_pad.xyz;
    out.uv = v.uv_pad.xy;
    out.uv2 = v.uv_pad.zw;
    return out;
}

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
    let h = safe_norm(l + v);
    let cls = i32(material.flags_edge_scale.w + 0.5);

    var albedo = clamp(tex.rgb * material.diffuse.rgb, vec3<f32>(0.0), vec3<f32>(1.0));

    // UV2 shadow-hint modulation (gracefully defaults to 1.0 when UV2 is unused/zero).
    let has_uv2 = abs(in.uv2.x) + abs(in.uv2.y) > 1e-4;
    let uv2_bias = select(0.0, clamp(in.uv2.x - 0.5, -0.35, 0.35), has_uv2);

    // _H-style shadow/skin mask modulation driven by toon ramp lookup.
    let toon_v = clamp(0.5 - 0.5 * dot(n, l) - uv2_bias, 0.01, 0.99);
    let h_mask = textureSample(toon_tex, tex_sampler, vec2<f32>(0.5, toon_v)).r;

    let ndotl = dot(n, l) * sample_shadow(in.world_pos) + uv2_bias;
    let cel = smoothstep(-0.08, 0.08, ndotl) * mix(0.78, 1.0, h_mask);

    // Bright pastel shadow hues matching mobile-anime presentation.
    let shadow_col = select(vec3<f32>(0.76, 0.78, 0.94), vec3<f32>(0.97, 0.76, 0.78), cls == 1);
    let shade = mix(shadow_col, vec3<f32>(1.08, 1.07, 1.05), cel);

    // Crisp wide rim light.
    let rim_term = smoothstep(0.52, 0.66, 1.0 - max(dot(n, v), 0.0));
    let rim_col = mix(vec3<f32>(0.72, 0.96, 1.0), albedo, 0.35);
    let rim = rim_col * rim_term * raycast.params.z * 1.15;

    // Soft highlight for hair/eyes.
    let spec_mask = select(0.14, 0.48, cls == 2 || cls == 5);
    let spec = vec3<f32>(1.0) * smoothstep(0.88, 0.94, max(dot(n, h), 0.0)) * spec_mask * cel;

    let out_rgb = clamp((albedo * shade * (0.85 + 0.15 * raycast.params.x) + spec + rim) * raycast.params.w, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(out_rgb, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * 1.15 * max(clip_base.w, 0.01);
    let extruded = v.pos_edge.xyz + safe_norm(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    // Stylized tinted brown-violet outline rather than pure black.
    return vec4<f32>(mix(material.edge_color.rgb, vec3<f32>(0.18, 0.14, 0.24), 0.65), material.edge_color.a);
}
