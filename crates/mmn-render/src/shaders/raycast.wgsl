// Built-in Lite Raycast PBR + anime/NPR hybrid WGSL pipeline (ADR-006, ADR-011).
// Zero external dependencies; designed for both hardware GPUs and headless CI software adapters.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    eye_edge: vec4<f32>,
    light_dir_pad: vec4<f32>,
};

struct RaycastUniform {
    light_view_proj: mat4x4<f32>,
    // x = light_intensity, y = shadow_strength, z = rim_strength, w = exposure
    params: vec4<f32>,
    // rgb = hemisphere sky color, w = shadow_bias
    sky_color: vec4<f32>,
    // rgb = hemisphere ground color, w = 1.0 / shadow_resolution
    ground_color: vec4<f32>,
};

struct MaterialUniform {
    diffuse: vec4<f32>,
    specular_power: vec4<f32>,
    ambient_env: vec4<f32>,
    edge_color: vec4<f32>,
    flags_edge_scale: vec4<f32>,
    pbr_params: vec4<f32>, // x=normal_strength, y=emissive_intensity, z=roughness_override, w=metalness_override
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
@group(1) @binding(5) var normal_tex: texture_2d<f32>;
@group(1) @binding(6) var roughness_tex: texture_2d<f32>;
@group(1) @binding(7) var metallic_tex: texture_2d<f32>;
@group(1) @binding(8) var ao_tex: texture_2d<f32>;
@group(1) @binding(9) var emissive_tex: texture_2d<f32>;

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

const PI: f32 = 3.14159265359;

fn safe_normalize(v: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if len_sq > 1e-8 {
        return v * inverseSqrt(len_sq);
    }
    return vec3<f32>(0.0, 1.0, 0.0);
}

// Clean-room screen-space cotangent frame for tangent-space normal mapping (zero vertex format change).
fn perturb_normal(n: vec3<f32>, world_pos: vec3<f32>, uv: vec2<f32>, map_rgb: vec3<f32>, strength: f32) -> vec3<f32> {
    let dp1 = dpdx(world_pos);
    let dp2 = dpdy(world_pos);
    let duv1 = dpdx(uv);
    let duv2 = dpdy(uv);
    let dp2perp = cross(dp2, n);
    let dp1perp = cross(n, dp1);
    let t = dp2perp * duv1.x + dp1perp * duv2.x;
    let b = dp2perp * duv1.y + dp1perp * duv2.y;
    let invmax = inverseSqrt(max(max(dot(t, t), dot(b, b)), 1e-8));
    let tbn = mat3x3<f32>(t * invmax, b * invmax, n);
    var mn = map_rgb * 2.0 - 1.0;
    mn = vec3<f32>(mn.xy * strength, mn.z);
    return safe_normalize(tbn * mn);
}

fn distribution_ggx(ndoth: f32, roughness: f32) -> f32 {
    let a = roughness * roughness;
    let a2 = a * a;
    let denom = ndoth * ndoth * (a2 - 1.0) + 1.0;
    return a2 / max(PI * denom * denom, 1e-5);
}

fn geometry_schlick_ggx(ndotx: f32, roughness: f32) -> f32 {
    let r = roughness + 1.0;
    let k = (r * r) * 0.125;
    return ndotx / max(ndotx * (1.0 - k) + k, 1e-5);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn sample_shadow_pcf(world_pos: vec3<f32>, normal: vec3<f32>, light_dir: vec3<f32>) -> f32 {
    let light_clip = raycast.light_view_proj * vec4<f32>(world_pos, 1.0);
    if light_clip.w <= 1e-5 {
        return 1.0;
    }
    let ndc = light_clip.xyz / light_clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }

    let slope = clamp(1.0 - max(dot(normal, light_dir), 0.0), 0.0, 1.0);
    let bias = raycast.sky_color.w + slope * 0.0020;
    let depth_ref = ndc.z - bias;
    let texel = raycast.ground_color.w;

    // 9-tap 3x3 PCF via textureSampleCompareLevel (valid in non-uniform control flow).
    var vis = 0.0;
    for (var y = -1; y <= 1; y += 1) {
        for (var x = -1; x <= 1; x += 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel;
            vis += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + offset, depth_ref);
        }
    }
    return mix(1.0, vis * (1.0 / 9.0), clamp(raycast.params.y, 0.0, 1.0));
}

fn aces_tonemap(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

@vertex
fn vs_shadow(v: VertexIn) -> @builtin(position) vec4<f32> {
    return raycast.light_view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
}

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

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let tex_color = textureSample(diffuse_tex, tex_sampler, in.uv);
    let alpha = tex_color.a * material.diffuse.a;
    if alpha < 0.01 {
        discard;
    }

    let n_geo = safe_normalize(in.world_normal);
    let n_map = textureSample(normal_tex, tex_sampler, in.uv).rgb;
    let n = select(n_geo, perturb_normal(n_geo, in.world_pos, in.uv, n_map, material.pbr_params.x), material.pbr_params.x > 0.001);
    let l = safe_normalize(-camera.light_dir_pad.xyz);
    let v = safe_normalize(camera.eye_edge.xyz - in.world_pos);
    let h = safe_normalize(l + v);

    let ndotl_raw = dot(n, l);
    let ndotl = max(ndotl_raw, 0.0);
    let ndotv = max(dot(n, v), 0.001);
    let ndoth = max(dot(n, h), 0.0);
    let hdotv = max(dot(h, v), 0.0);

    // Derive perceptual roughness & metalness from overrides or MMD material, modulated by PBR maps.
    let spec_pow = max(material.specular_power.w, 1.0);
    let auto_rough = clamp(1.0 / (sqrt(spec_pow) + 1.0), 0.08, 0.96);
    let base_rough = select(auto_rough, material.pbr_params.z, material.pbr_params.z >= 0.0);
    let r_map = textureSample(roughness_tex, tex_sampler, in.uv).g;
    let roughness = clamp(base_rough * r_map, 0.04, 1.0);
    let auto_metal = clamp(
        (material.specular_power.x + material.specular_power.y + material.specular_power.z) * 0.12,
        0.0,
        0.85,
    );
    let base_metal = select(auto_metal, material.pbr_params.w, material.pbr_params.w >= 0.0);
    let m_map = textureSample(metallic_tex, tex_sampler, in.uv).b;
    let metalness = clamp(base_metal * m_map, 0.0, 1.0);
    let ao_val = textureSample(ao_tex, tex_sampler, in.uv).r;
    let emissive = textureSample(emissive_tex, tex_sampler, in.uv).rgb * material.pbr_params.y;

    var albedo = clamp(tex_color.rgb * material.diffuse.rgb, vec3<f32>(0.0), vec3<f32>(1.0));

    // Preserve MMD sphere map highlights/tints.
    let env_mode = i32(material.ambient_env.w + 0.5);
    var sphere_add = vec3<f32>(0.0);
    if env_mode == 1 || env_mode == 2 {
        let view_n = safe_normalize((camera.view * vec4<f32>(n, 0.0)).xyz);
        let sphere_uv = clamp(
            vec2<f32>(view_n.x * 0.5 + 0.5, -view_n.y * 0.5 + 0.5),
            vec2<f32>(0.01),
            vec2<f32>(0.99),
        );
        let sphere_rgb = textureSample(sphere_tex, tex_sampler, sphere_uv).rgb;
        if env_mode == 1 {
            albedo = albedo * sphere_rgb;
        } else {
            sphere_add = sphere_rgb * 0.45;
        }
    }

    // Anime/NPR toon ramp blend (hybrid PBR + Raycast look).
    let cls = i32(material.flags_edge_scale.w + 0.5);
    let toon_v = clamp(0.5 - 0.5 * ndotl_raw, 0.01, 0.99);
    let toon_ramp = textureSample(toon_tex, tex_sampler, vec2<f32>(0.5, toon_v)).rgb;
    let shadow_vis_raw = sample_shadow_pcf(in.world_pos, n, l);
    let shadow_vis = select(shadow_vis_raw, 0.65 + 0.35 * shadow_vis_raw, cls == 1);
    let npr_factor = mix(vec3<f32>(ndotl), toon_ramp * (0.45 + 0.55 * ndotl), 0.55);

    // Cook-Torrance specular BRDF.
    let f0 = mix(vec3<f32>(0.04), max(material.specular_power.xyz, vec3<f32>(0.04)), metalness);
    let f = fresnel_schlick(hdotv, f0);
    let d = distribution_ggx(ndoth, roughness);
    let g = geometry_schlick_ggx(ndotv, roughness) * geometry_schlick_ggx(max(ndotl, 0.001), roughness);
    let spec_brdf = (d * g * f) / max(4.0 * ndotv * max(ndotl, 0.001), 0.001);

    let kd = (vec3<f32>(1.0) - f) * (1.0 - metalness);
    let light_intensity = raycast.params.x * 1.28;
    let direct_color = vec3<f32>(1.0, 0.975, 0.94) * light_intensity;
    let diffuse_direct = kd * albedo / PI * npr_factor * direct_color * shadow_vis * PI;
    let specular_direct = spec_brdf * max(ndotl, 0.0) * direct_color * shadow_vis * 0.58;

    // Material-class-aware subsurface scattering (warm wrap lighting near terminator).
    let sss_wrap = clamp((ndotl_raw + 0.42) / 1.42, 0.0, 1.0) * (1.0 - ndotl);
    let sss_strength = select(0.18, 0.34, cls == 1);
    let sss_tint = select(vec3<f32>(1.0, 0.40, 0.28), vec3<f32>(1.0, 0.46, 0.34), cls == 1);
    let sss = albedo * sss_tint * sss_wrap * sss_strength * (0.35 + 0.65 * shadow_vis);

    // Anisotropic-style hair angel-ring sheen band (`cls == 2`).
    let hair_band = exp(-pow((h.y - 0.52) / 0.22, 2.0)) * smoothstep(-0.1, 0.6, ndotl_raw);
    let hair_sheen = select(
        vec3<f32>(0.0),
        albedo * vec3<f32>(1.15, 1.12, 1.10) * hair_band * 0.28 * (0.4 + 0.6 * shadow_vis),
        cls == 2,
    );

    // Vivid procedural HDR sky + multi-softbox GGX studio reflections.
    let refl = reflect(-v, n);
    let hemi_t = clamp(n.y * 0.5 + 0.5, 0.0, 1.0);
    let softbox_top = pow(max(dot(refl, safe_normalize(vec3<f32>(0.22, 0.90, -0.36))), 0.0), 8.0) * vec3<f32>(0.42, 0.48, 0.58);
    let softbox_side = pow(max(dot(refl, safe_normalize(vec3<f32>(-0.78, 0.34, -0.52))), 0.0), 10.0) * vec3<f32>(0.36, 0.26, 0.20);
    let ibl_spec = (softbox_top + softbox_side) * (1.0 - roughness * 0.72) * f * (0.4 + 0.6 * ao_val);
    let ibl_ambient = mix(raycast.ground_color.rgb * 0.85, raycast.sky_color.rgb * 1.18, hemi_t);
    // Analytic ground-contact ambient occlusion (cheap SSAO-like darkening near floor & overhangs).
    let contact_ao = mix(0.68, 1.0, smoothstep(0.0, 2.5, max(in.world_pos.y, 0.0)));
    let cavity_ao = mix(0.84, 1.0, hemi_t);
    let final_ao = ao_val * contact_ao * cavity_ao;
    let ambient = albedo * (ibl_ambient * 0.50 + material.ambient_env.rgb * 0.20) * final_ao + ibl_spec;

    // Light-gated view-dependent Fresnel rim reflection.
    let rim_gate = smoothstep(-0.15, 0.55, ndotl_raw) * shadow_vis;
    let rim_term = pow(clamp(1.0 - ndotv, 0.0, 1.0), 3.0) * rim_gate;
    let rim_tint = mix(raycast.sky_color.rgb * 1.25, albedo, 0.22);
    let rim = rim_tint * rim_term * raycast.params.z * 1.15;

    // Output linear HDR (bloom + ACES filmic tonemapping run in bloom_post.wgsl).
    let hdr = max((diffuse_direct + specular_direct + sss + hair_sheen + ambient + rim + sphere_add + emissive) * raycast.params.w, vec3<f32>(0.0));
    return vec4<f32>(hdr, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * max(clip_base.w, 0.01);
    let extruded = v.pos_edge.xyz + safe_normalize(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return material.edge_color;
}
