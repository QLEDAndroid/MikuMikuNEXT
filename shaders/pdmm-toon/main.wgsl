// MikuMikuNEXT Standalone Shader Pack: pdmm-toon (MIT License)
// Sharp hard-edged 2-band cel shading, cool tinted shadows, bold specular cut, thick ink outline.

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

fn soft_rolloff(x: vec3<f32>) -> vec3<f32> {
    let p = max(x, vec3<f32>(0.0));
    return clamp(p / (vec3<f32>(1.0) + max(p - vec3<f32>(0.72), vec3<f32>(0.0)) * 1.15), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn boost_saturation(rgb: vec3<f32>, amount: f32) -> vec3<f32> {
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    return clamp(mix(vec3<f32>(luma), rgb, amount), vec3<f32>(0.0), vec3<f32>(1.0));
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
    // Bold graphic side-light so the hard cel terminator splits the figure unmistakably.
    let l = safe_norm(vec3<f32>(-0.72, 0.42, -0.55));
    let v = safe_norm(camera.eye_edge.xyz - in.world_pos);
    let h = safe_norm(l + v);
    let cls = i32(material.flags_edge_scale.w + 0.5);

    let sat_amount = select(select(1.04, 1.22, cls == 2), 1.03, cls == 1);
    var albedo = boost_saturation(clamp(tex.rgb * material.diffuse.rgb, vec3<f32>(0.0), vec3<f32>(1.0)), sat_amount);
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

    // Distinct cool cloth cel shadow (~0.62 luma so white blouse folds read clearly) & smooth warm-peach skin shadow.
    let vis = sample_shadow(in.world_pos, n, l);
    let ndotl_raw = dot(n, l);
    let eff_vis = select(vis, 0.68 + 0.32 * vis, cls == 1);
    let ndotl = ndotl_raw * eff_vis;
    let ndoth = max(dot(n, h), 0.0);
    let cel_cloth = smoothstep(-0.04, 0.10, ndotl);
    let cel_skin = smoothstep(-0.26, 0.30, ndotl);
    let cel = select(cel_cloth, cel_skin, cls == 1);
    let cloth_shadow = select(vec3<f32>(0.38, 0.42, 0.58), vec3<f32>(0.36, 0.44, 0.58), cls == 2);
    let shadow_tint = select(cloth_shadow, vec3<f32>(0.68, 0.54, 0.52), cls == 1);
    let lit_tint = select(vec3<f32>(0.70, 0.72, 0.75), vec3<f32>(0.76, 0.71, 0.68), cls == 1);
    let skin_chin_wrap = select(vec3<f32>(0.0), vec3<f32>(0.07, 0.03, 0.025) * smoothstep(0.60, 0.0, max(ndotl_raw, 0.0)), cls == 1);
    let shade = select(mix(shadow_tint, lit_tint, cel) - skin_chin_wrap, vec3<f32>(1.0), cls == 5);

    // Soft satin sheen on boots/sleeves/shirt (no hard white chrome stripe), curved Kajiya-Kay hair ring, corneal glint.
    let tangent = safe_norm(cross(n, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(0.0, 0.35, 0.0));
    let th = dot(tangent, h);
    let sin_th = sqrt(max(1.0 - th * th, 0.0));
    let angel_ring = pow(sin_th, 20.0) * smoothstep(-0.05, 0.35, ndotl_raw) * vis * 0.58;
    let spec_cloth = mix(albedo, vec3<f32>(0.96, 0.96, 0.98), 0.32) * pow(ndoth, select(14.0, 22.0, cls == 6)) * select(0.14, 0.36, cls == 6) * vis;
    let spec_tights = mix(albedo, vec3<f32>(0.85, 0.90, 1.0), 0.28) * pow(ndoth, 14.0) * 0.14 * vis;
    let spec_hair = mix(albedo, vec3<f32>(0.88, 0.98, 1.0), 0.60) * angel_ring;
    let spec_non_eye = select(select(spec_cloth, spec_tights, cls == 4), spec_hair, cls == 2);
    let spec = select(spec_non_eye, vec3<f32>(1.0) * pow(ndoth, 96.0) * 0.45, cls == 5);

    // Procedural HDR studio/stage IBL (cool overhead softbox + warm floor bounce + crisp rim).
    let hemi_t = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let softbox = pow(max(dot(n, safe_norm(vec3<f32>(0.20, 0.92, -0.34))), 0.0), 4.0) * vec3<f32>(0.22, 0.25, 0.30);
    let hemi_ibl = mix(raycast.ground_color.rgb * 1.05, raycast.sky_color.rgb * 1.12, hemi_t) + softbox;
    let stage_fill = select(albedo * hemi_ibl * 0.16, vec3<f32>(0.0), cls == 5);
    let rim_gate = smoothstep(-0.15, 0.55, ndotl_raw) * vis;
    let rim_mask = smoothstep(0.62, 0.72, 1.0 - max(dot(n, v), 0.0)) * rim_gate;
    let rim = select(mix(vec3<f32>(0.55, 0.88, 1.0), raycast.sky_color.rgb, 0.35) * rim_mask * 0.46, vec3<f32>(0.0), cls == 5);

    // Output linear HDR (bloom + ACES filmic tonemapping run in bloom_post.wgsl).
    let lit = max((albedo * shade + stage_fill + spec + rim + sphere_add) * raycast.params.w, vec3<f32>(0.0));
    return vec4<f32>(lit, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    // Bold crisp ink outline with clamped extrusion scale.
    let scale = clamp(v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * 2.2 * max(clip_base.w, 0.01), 0.0, 0.03);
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
