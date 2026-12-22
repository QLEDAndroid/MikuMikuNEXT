// MikuMikuNEXT Standalone Shader Pack: pjsk-sekai (MIT License)
// Vivid bright anime saturation, clean lavender shadow band, crisp hair halo, cyan-white rim.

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

fn sample_shadow(world_pos: vec3<f32>, n: vec3<f32>, l: vec3<f32>) -> f32 {
    let lc = raycast.light_view_proj * vec4<f32>(world_pos, 1.0);
    if lc.w <= 1e-5 {
        return 1.0;
    }
    let ndc = lc.xyz / lc.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    let slope = clamp(1.0 - max(dot(n, l), 0.0), 0.0, 1.0);
    let bias = raycast.sky_color.w + slope * 0.0020;
    let dref = ndc.z - bias;
    let t = raycast.ground_color.w;
    var vis = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * t;
            vis += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, dref);
        }
    }
    return mix(1.0, vis * (1.0 / 9.0), clamp(raycast.params.y * 1.15, 0.0, 1.0));
}

fn boost_saturation(rgb: vec3<f32>, amount: f32) -> vec3<f32> {
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(luma), rgb, amount), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn soft_rolloff(x: vec3<f32>) -> vec3<f32> {
    let p = max(x, vec3<f32>(0.0));
    return clamp(p / (vec3<f32>(1.0) + max(p - vec3<f32>(0.70), vec3<f32>(0.0)) * 1.25), vec3<f32>(0.0), vec3<f32>(1.0));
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
    let l = safe_norm(vec3<f32>(0.45, 0.65, -0.60));
    let v = safe_norm(camera.eye_edge.xyz - in.world_pos);
    let h = safe_norm(l + v);
    let cls = i32(material.flags_edge_scale.w + 0.5);

    // Balanced anime saturation (vibrant teal hair, gentle on skin/blouses to preserve detail).
    let sat_amount = select(select(1.12, 1.28, cls == 2), 1.04, cls == 1);
    var albedo = boost_saturation(tex.rgb * material.diffuse.rgb, sat_amount);
    let env_mode = i32(material.ambient_env.w + 0.5);
    var sphere_add = vec3<f32>(0.0);
    if env_mode == 1 || env_mode == 2 {
        let vn = safe_norm((camera.view * vec4<f32>(n, 0.0)).xyz);
        let suv = clamp(vec2<f32>(vn.x * 0.5 + 0.5, -vn.y * 0.5 + 0.5), vec2<f32>(0.01), vec2<f32>(0.99));
        let srgb = textureSample(sphere_tex, tex_sampler, suv).rgb;
        if env_mode == 1 {
            albedo = albedo * srgb;
        } else {
            sphere_add = srgb * 0.28;
        }
    }

    // UV2 shadow-hint modulation (defaults to 0 when UV2 is absent).
    let has_uv2 = abs(in.uv2.x) + abs(in.uv2.y) > 1e-4;
    let uv2_bias = select(0.0, clamp(in.uv2.x - 0.5, -0.3, 0.3), has_uv2);

    // Distinct lavender cloth shadow (~0.62 luma) & subtle warm-peach cheek/chin skin cel shading.
    let vis = sample_shadow(in.world_pos, n, l);
    let ndotl_raw = dot(n, l);
    let eff_vis = select(vis, 0.68 + 0.32 * vis, cls == 1);
    let ndotl = ndotl_raw * eff_vis + uv2_bias;
    let ndoth = max(dot(n, h), 0.0);
    let cel_cloth = smoothstep(-0.04, 0.08, ndotl);
    let cel_skin = smoothstep(-0.08, 0.22, ndotl);
    let cel = select(cel_cloth, cel_skin, cls == 1);
    let cloth_shadow = select(vec3<f32>(0.41, 0.40, 0.58), vec3<f32>(0.38, 0.42, 0.60), cls == 2);
    let shadow_col = select(cloth_shadow, vec3<f32>(0.64, 0.48, 0.50), cls == 1);
    let lit_col = select(vec3<f32>(0.70, 0.73, 0.77), vec3<f32>(0.75, 0.70, 0.68), cls == 1);
    let skin_cheek_wrap = select(vec3<f32>(0.0), vec3<f32>(0.08, 0.03, 0.025) * smoothstep(0.65, 0.05, max(ndotl_raw, 0.0)), cls == 1);
    let shade = select(mix(shadow_col, lit_col, cel) - skin_cheek_wrap, vec3<f32>(1.0), cls == 5);

    // Kajiya-Kay hair ring, soft satin sheen on boots/tights/cloth (no jagged chrome stripes), corneal glint on eyes.
    let tangent = safe_norm(cross(n, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(0.0, 0.35, 0.0));
    let th = dot(tangent, h);
    let sin_th = sqrt(max(1.0 - th * th, 0.0));
    let angel_ring = pow(sin_th, 24.0) * smoothstep(-0.05, 0.35, ndotl_raw) * vis * 0.60;
    let spec_cloth = mix(albedo, vec3<f32>(0.90, 0.96, 1.0), 0.35) * pow(ndoth, select(12.0, 20.0, cls == 6)) * select(0.14, 0.38, cls == 6) * vis;
    let spec_tights = mix(albedo, vec3<f32>(0.85, 0.90, 1.0), 0.28) * pow(ndoth, 10.0) * 0.14 * vis;
    let spec_hair = vec3<f32>(0.78, 1.0, 1.0) * angel_ring;
    let spec_non_eye = select(select(spec_cloth, spec_tights, cls == 4), spec_hair, cls == 2);
    let spec = select(spec_non_eye, vec3<f32>(1.0) * pow(ndoth, 96.0) * 0.45, cls == 5);

    // Light-gated cyan-white rim light + procedural HDR studio/stage IBL bounce (disabled on eyes).
    let softbox = pow(max(dot(n, safe_norm(vec3<f32>(0.22, 0.90, -0.36))), 0.0), 4.0) * vec3<f32>(0.22, 0.25, 0.30);
    let hemi_ibl = mix(raycast.ground_color.rgb * 1.05, raycast.sky_color.rgb * 1.12, clamp(n.y * 0.5 + 0.5, 0.0, 1.0)) + softbox;
    let stage_fill = select(albedo * hemi_ibl * 0.16, vec3<f32>(0.0), cls == 5);
    let rim_gate = smoothstep(-0.15, 0.55, ndotl_raw) * vis;
    let ndotv_inv = clamp(1.0 - max(dot(n, v), 0.0), 0.0, 1.0);
    let rim_default = smoothstep(0.50, 0.66, ndotv_inv) * rim_gate * 0.52;
    let rim_tights = pow(ndotv_inv, 3.0) * rim_gate * 0.22;
    let rim_term = select(rim_default, rim_tights, cls == 4);
    let rim = select(mix(vec3<f32>(0.52, 0.98, 1.0), raycast.sky_color.rgb, 0.30) * rim_term, vec3<f32>(0.0), cls == 5);

    // Output linear HDR (bloom + ACES filmic tonemapping run in bloom_post.wgsl).
    let out_rgb = max((albedo * shade + stage_fill + spec + rim + sphere_add) * raycast.params.w, vec3<f32>(0.0));
    return vec4<f32>(out_rgb, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = clamp(v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * 1.15 * max(clip_base.w, 0.01), 0.0, 0.03);
    let extruded = v.pos_edge.xyz + safe_norm(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return vec4<f32>(material.diffuse.rgb * 0.35, material.edge_color.a);
}
