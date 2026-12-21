// MikuMikuNEXT Standalone Shader Pack: pdx-f2nd (MIT License)
// Bright lifted studio fill, warm peach skin glow, luminous pastel shading, golden-white rim.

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
    let l = safe_norm(vec3<f32>(0.35, 0.72, -0.60));
    let v = safe_norm(camera.eye_edge.xyz - in.world_pos);
    let h = safe_norm(l + v);
    let cls = i32(material.flags_edge_scale.w + 0.5);

    var albedo = clamp(tex.rgb * material.diffuse.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    // Soft pastel lift blending slightly toward warm ivory.
    albedo = mix(albedo, vec3<f32>(1.0, 0.96, 0.90), 0.14);

    // Very soft Half-Lambert wrap with lifted warm studio fill.
    let ndotl = dot(n, l);
    let hl = pow(clamp(ndotl * 0.5 + 0.5, 0.0, 1.0), 0.75);
    let warm_fill = vec3<f32>(0.92, 0.78, 0.72);
    let key_tint = vec3<f32>(1.28, 1.18, 1.06);
    var lit = albedo * mix(warm_fill, key_tint, hl);

    // Warm peach skin glow.
    if cls == 1 {
        let sss = vec3<f32>(1.0, 0.62, 0.48) * pow(clamp(1.0 - max(ndotl, 0.0), 0.0, 1.0), 1.6) * 0.32;
        lit = lit + albedo * sss;
    }

    // Soft glowing golden-white rim & gentle specular bloom.
    let fres = pow(clamp(1.0 - max(dot(n, v), 0.0), 0.0, 1.0), 1.9);
    let rim = vec3<f32>(1.0, 0.94, 0.80) * fres * 0.75;
    let spec = vec3<f32>(1.0, 0.96, 0.88) * pow(max(dot(n, h), 0.0), 16.0) * 0.35;
    let emissive = albedo * 0.16;

    let out_rgb = clamp((lit + rim + spec + emissive) * max(raycast.params.w, 1.0), vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(out_rgb, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * 0.6 * max(clip_base.w, 0.01);
    let extruded = v.pos_edge.xyz + safe_norm(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return vec4<f32>(0.34, 0.24, 0.22, material.edge_color.a);
}
