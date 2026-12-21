// MikuMikuNEXT Standalone Shader Pack: pdaft-ft (MIT License)
// Arcade-stage PBR/NPR hybrid shader with split MaterialClass shading.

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
    let bias = raycast.sky_color.w + (1.0 - max(dot(n, l), 0.0)) * 0.0025;
    let dref = ndc.z - bias;
    let t = raycast.ground_color.w;
    var vis = 0.0;
    vis += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2<f32>(-t, -t), dref);
    vis += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2<f32>(t, -t), dref);
    vis += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2<f32>(-t, t), dref);
    vis += textureSampleCompareLevel(shadow_map, shadow_sampler, uv + vec2<f32>(t, t), dref);
    return mix(1.0, vis * 0.25, clamp(raycast.params.y, 0.0, 1.0));
}

fn arcade_tonemap(x: vec3<f32>) -> vec3<f32> {
    let y = max(x, vec3<f32>(0.0));
    return clamp((y * (2.51 * y + 0.03)) / (y * (2.43 * y + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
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
    let ndotl = max(dot(n, l), 0.0);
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
            sphere_add = srgb * 0.5;
        }
    }

    let toon_v = clamp(0.5 - 0.5 * dot(n, l), 0.01, 0.99);
    let toon = textureSample(toon_tex, tex_sampler, vec2<f32>(0.5, toon_v)).rgb;
    let vis = sample_shadow(in.world_pos, n, l);
    let hemi = mix(raycast.ground_color.rgb, raycast.sky_color.rgb, clamp(n.y * 0.5 + 0.5, 0.0, 1.0));
    let light_col = vec3<f32>(1.0, 0.97, 0.93) * raycast.params.x;

    var diffuse = albedo * mix(vec3<f32>(ndotl), toon, 0.35) * light_col * vis;
    var spec = vec3<f32>(0.0);
    var rim = vec3<f32>(0.0);
    let fres = pow(clamp(1.0 - ndotv, 0.0, 1.0), 3.0);

    if cls == 1 {
        // Skin: soft wrap lighting + warm terminator SSS.
        let wrap = clamp((dot(n, l) + 0.45) / 1.45, 0.0, 1.0);
        diffuse = albedo * mix(vec3<f32>(0.96, 0.62, 0.52), light_col, wrap) * (0.5 + 0.5 * vis);
        spec = vec3<f32>(0.10) * pow(ndoth, 18.0) * vis;
        rim = vec3<f32>(1.0, 0.85, 0.78) * fres * raycast.params.z * 0.45;
    } else if cls == 2 {
        // Hair: anisotropic-style specular ribbon along view/tangent direction.
        let aniso_band = pow(clamp(1.0 - abs(dot(n, h) - 0.88) * 3.5, 0.0, 1.0), 4.0);
        spec = mix(albedo, vec3<f32>(1.0), 0.6) * (aniso_band * 0.55 + pow(ndoth, 40.0) * 0.25) * vis;
        rim = mix(albedo, vec3<f32>(0.85, 0.95, 1.0), 0.5) * fres * raycast.params.z * 0.95;
    } else if cls == 4 {
        // Tights: subtle grazing-angle sheen over dark nylon base.
        spec = vec3<f32>(0.42) * pow(ndoth, 28.0) * vis + albedo * fres * 0.32;
        rim = vec3<f32>(0.75, 0.80, 0.92) * fres * raycast.params.z * 0.75;
    } else if cls == 5 {
        // Eye: preserve crisp iris clarity + bright glossy corneal highlight.
        diffuse = albedo * (0.95 + 0.25 * light_col);
        spec = vec3<f32>(1.0) * pow(ndoth, 96.0) * 0.7;
    } else if cls == 6 {
        // Metal: crisp high-intensity specular + strong Fresnel edge.
        let f_metal = pow(clamp(1.0 - ndotv, 0.0, 1.0), 2.2);
        diffuse = albedo * ndotl * light_col * vis * 0.65;
        spec = mix(albedo, vec3<f32>(1.0), 0.55) * (pow(ndoth, 64.0) * 1.1 + f_metal * 0.35) * vis;
        rim = vec3<f32>(0.88, 0.94, 1.0) * f_metal * raycast.params.z * 0.85;
    } else {
        // Cloth / Default: crisp arcade satin shading.
        let sp = max(material.specular_power.w, 8.0);
        spec = material.specular_power.xyz * pow(ndoth, sp) * 0.45 * vis;
        rim = vec3<f32>(0.80, 0.88, 1.0) * fres * raycast.params.z * 0.65;
    }

    let ambient = albedo * (hemi * 0.55 + material.ambient_env.rgb * 0.45);
    let color = arcade_tonemap((diffuse + ambient + spec + rim + sphere_add) * raycast.params.w);
    return vec4<f32>(color, alpha);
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
