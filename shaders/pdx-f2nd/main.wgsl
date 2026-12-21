// MikuMikuNEXT Standalone Shader Pack: pdx-f2nd (MIT License)
// Half-Lambert diffuse, fake SSS skin/hair tint, soft rim light, and gentle emissive glow.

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
    return mix(1.0, vis, clamp(raycast.params.y * 0.65, 0.0, 1.0));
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
    let env_mode = i32(material.ambient_env.w + 0.5);
    var lightmap_add = vec3<f32>(0.0);
    if env_mode == 1 || env_mode == 2 {
        let vn = safe_norm((camera.view * vec4<f32>(n, 0.0)).xyz);
        let suv = clamp(vec2<f32>(vn.x * 0.5 + 0.5, -vn.y * 0.5 + 0.5), vec2<f32>(0.01), vec2<f32>(0.99));
        let srgb = textureSample(sphere_tex, tex_sampler, suv).rgb;
        if env_mode == 1 {
            albedo = albedo * srgb;
        } else {
            lightmap_add = srgb * 0.35;
        }
    }

    // Half-Lambert wrap diffuse.
    let ndotl = dot(n, l);
    let hl = pow(clamp(ndotl * 0.5 + 0.5, 0.0, 1.0), 1.15);
    let vis = sample_shadow(in.world_pos);

    // Warm fake SSS near terminator (stronger on Skin & Hair).
    let sss_band = exp(-pow((ndotl + 0.12) * 3.2, 2.0));
    let sss_weight = select(0.18, 0.36, cls == 1 || cls == 2);
    let sss = vec3<f32>(1.0, 0.58, 0.44) * sss_band * sss_weight;

    // Soft pastel rim light.
    let fres = pow(clamp(1.0 - max(dot(n, v), 0.0), 0.0, 1.0), 2.6);
    let rim = vec3<f32>(0.92, 0.88, 1.0) * fres * raycast.params.z * 0.85;

    // Specular sheen.
    let spec_pow = max(material.specular_power.w, 12.0);
    let spec = max(material.specular_power.xyz, vec3<f32>(0.08)) * pow(max(dot(n, h), 0.0), spec_pow) * 0.42 * vis;

    // Subtle emissive lift for luminous console aesthetic.
    let emissive = albedo * 0.08;
    let ambient = albedo * material.ambient_env.rgb * 0.55;
    let lit = albedo * (vec3<f32>(hl) * raycast.params.x * 0.72 * vis + sss) + ambient + spec + rim + lightmap_add + emissive;
    let out_rgb = clamp(lit * raycast.params.w, vec3<f32>(0.0), vec3<f32>(1.0));
    return vec4<f32>(out_rgb, alpha);
}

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

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return material.edge_color;
}
