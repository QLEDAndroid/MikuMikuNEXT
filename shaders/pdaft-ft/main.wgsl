// MikuMikuNEXT Standalone Shader Pack: pdaft-ft (MIT License)
// High-contrast arcade PBR/NPR hybrid with Kajiya-Kay hair ring, glossy Fresnel, & warm SSS.

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    eye_edge: vec4<f32>,
    light_dir_pad: vec4<f32>,
};

struct RaycastUniform {
    light_view_proj: mat4x4<f32>,
    params: vec4<f32>,       // x=light_intensity, y=shadow_strength, z=rim_strength, w=exposure
    sky_color: vec4<f32>,    // rgb=sky, w=shadow_bias
    ground_color: vec4<f32>, // rgb=ground, w=shadow_inv_res
};

struct MaterialUniform {
    diffuse: vec4<f32>,
    specular_power: vec4<f32>,
    ambient_env: vec4<f32>,      // rgb=ambient, w=sphere_mode
    edge_color: vec4<f32>,
    flags_edge_scale: vec4<f32>, // x=edge_scale, y=draw_edge, z=has_sphere, w=material_class_id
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

fn arcade_tonemap(x: vec3<f32>) -> vec3<f32> {
    let y = max(x * 1.15, vec3<f32>(0.0));
    let ac = clamp((y * (2.51 * y + 0.03)) / (y * (2.43 * y + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
    // Punchy arcade stage S-curve contrast.
    return pow(ac, vec3<f32>(1.18));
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
    // Dramatic 3/4 arcade stage key light from upper-right-front.
    let l = safe_norm(vec3<f32>(0.62, 0.58, -0.52));
    let v = safe_norm(camera.eye_edge.xyz - in.world_pos);
    let h = safe_norm(l + v);
    let ndotl_raw = dot(n, l);
    let ndotl = max(ndotl_raw, 0.0);
    let ndotv = max(dot(n, v), 0.001);
    let ndoth = max(dot(n, h), 0.0);
    let cls = i32(material.flags_edge_scale.w + 0.5);

    var albedo = clamp(tex.rgb * material.diffuse.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let env_mode = i32(material.ambient_env.w + 0.5);
    var sphere_add = vec3<f32>(0.0);
    if env_mode == 1 || env_mode == 2 {
        let vn = safe_norm((camera.view * vec4<f32>(n, 0.0)).xyz);
        let suv = clamp(vec2<f32>(vn.x * 0.5 + 0.5, -vn.y * 0.5 + 0.5), vec2<f32>(0.01), vec2<f32>(0.99));
        let srgb = textureSample(sphere_tex, tex_sampler, suv).rgb;
        if env_mode == 1 {
            albedo = albedo * srgb;
        } else {
            sphere_add = srgb * 0.40;
        }
    }

    let vis = sample_shadow(in.world_pos, n, l);
    let cool_shadow = vec3<f32>(0.18, 0.24, 0.42);
    let key_col = vec3<f32>(1.26, 1.18, 1.06) * max(raycast.params.x * 0.90, 0.95);
    let lit_term = clamp(ndotl * vis, 0.0, 1.0);

    var diffuse = albedo * mix(cool_shadow, key_col, smoothstep(0.04, 0.58, lit_term));
    var spec = vec3<f32>(0.0);
    let fres = pow(clamp(1.0 - ndotv, 0.0, 1.0), 2.2);
    let rim_gate = smoothstep(-0.15, 0.50, ndotl_raw) * vis;
    var rim = vec3<f32>(0.42, 0.88, 1.0) * fres * rim_gate * max(raycast.params.z, 0.28) * 2.4;

    if cls == 1 {
        // Skin: smooth warm rose-coral SSS terminator without muddy self-shadow blotches.
        let skin_vis = 0.68 + 0.32 * vis;
        let wrap = clamp((ndotl_raw + 0.46) / 1.46, 0.0, 1.0) * skin_vis;
        let sss = vec3<f32>(1.0, 0.36, 0.32) * exp(-pow((ndotl_raw + 0.04) * 3.0, 2.0)) * 0.52;
        diffuse = albedo * mix(vec3<f32>(0.68, 0.46, 0.50), key_col * 0.92, wrap) + albedo * sss;
        spec = vec3<f32>(0.14) * pow(ndoth, 20.0) * skin_vis;
        rim = vec3<f32>(1.0, 0.72, 0.66) * fres * rim_gate * 0.58;
    } else if cls == 2 {
        // Hair: bright luminous curved Kajiya-Kay angel-ring halo preserving vivid hair hue.
        let tangent = safe_norm(cross(n, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(0.0, 0.35, 0.0));
        let th = dot(tangent, h);
        let sin_th = sqrt(max(1.0 - th * th, 0.0));
        let angel_ring = pow(sin_th, 16.0) * smoothstep(-0.08, 0.28, ndotl_raw);
        spec = mix(albedo, vec3<f32>(0.78, 1.0, 1.0), 0.72) * (angel_ring * 0.82 + pow(ndoth, 40.0) * 0.24) * vis;
        rim = vec3<f32>(0.42, 0.96, 1.0) * fres * rim_gate * 1.45;
    } else if cls == 4 || cls == 6 {
        // Tights / Boots / Metal: glossy clearcoat arcade vinyl sheen + crisp Fresnel rim.
        spec = mix(albedo, vec3<f32>(0.92, 0.98, 1.0), 0.58) * (pow(ndoth, 28.0) * 0.48 + fres * 0.38) * (0.55 + 0.45 * vis);
        rim = vec3<f32>(0.68, 0.92, 1.0) * fres * rim_gate * 1.35;
    } else if cls == 5 {
        // Eye: preserve vivid iris clarity + sparkling corneal glint.
        diffuse = albedo * 1.25;
        spec = vec3<f32>(0.95) * pow(ndoth, 88.0);
        rim = vec3<f32>(0.0);
    } else {
        // Cloth: crisp satin clearcoat highlight on pleated skirts/sleeves.
        let sp = clamp(material.specular_power.w, 12.0, 32.0);
        spec = max(material.specular_power.xyz, vec3<f32>(0.22)) * (pow(ndoth, sp) * 0.34 + fres * 0.20) * vis;
    }

    // Procedural HDR studio/stage IBL (cool overhead softbox + warm floor bounce).
    let softbox = pow(max(dot(n, safe_norm(vec3<f32>(0.22, 0.90, -0.36))), 0.0), 4.0) * vec3<f32>(0.24, 0.26, 0.30);
    let hemi_ibl = mix(raycast.ground_color.rgb * 1.06, raycast.sky_color.rgb * 1.12, clamp(n.y * 0.5 + 0.5, 0.0, 1.0)) + softbox;
    let stage_fill = select(albedo * hemi_ibl * 0.18, vec3<f32>(0.0), cls == 5);
    // Output linear HDR (bloom + ACES filmic tonemapping run in bloom_post.wgsl).
    var color = max((diffuse + stage_fill + spec + rim + sphere_add) * raycast.params.w, vec3<f32>(0.0));
    if cls == 0 || cls == 1 || cls == 3 {
        // Gentle highlight roll-off keeps fold detail on bright white coats/shirts.
        color = color / (vec3<f32>(1.0) + max(color - vec3<f32>(0.85), vec3<f32>(0.0)) * 0.48);
    }
    return vec4<f32>(color, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * 0.85 * max(clip_base.w, 0.01);
    let extruded = v.pos_edge.xyz + safe_norm(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return vec4<f32>(material.edge_color.rgb * 0.35, material.edge_color.a);
}
