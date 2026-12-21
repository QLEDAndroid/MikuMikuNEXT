struct CameraUniform {
    view_proj: mat4x4<f32>,
    view: mat4x4<f32>,
    eye_edge: vec4<f32>,
    light_dir_pad: vec4<f32>,
};

struct MaterialUniform {
    diffuse: vec4<f32>,
    specular_power: vec4<f32>,
    ambient_env: vec4<f32>,
    edge_color: vec4<f32>,
    flags_edge_scale: vec4<f32>,
};

@group(0) @binding(0) var<uniform> camera: CameraUniform;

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
    let n = normalize(in.world_normal);
    let l = normalize(-camera.light_dir_pad.xyz);
    let v_dir = normalize(camera.eye_edge.xyz - in.world_pos);

    let tex_color = textureSample(diffuse_tex, tex_sampler, in.uv);
    let alpha = tex_color.a * material.diffuse.a;
    if alpha < 0.01 {
        discard;
    }

    let ndotl = dot(n, l);
    let toon_v = clamp(0.5 - 0.5 * ndotl, 0.01, 0.99);
    let toon_color = textureSample(toon_tex, tex_sampler, vec2<f32>(0.5, toon_v)).rgb;

    let light_color = vec3<f32>(0.604, 0.604, 0.604);
    let base_lit = clamp(
        material.diffuse.rgb * light_color + material.ambient_env.rgb,
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    var lit_rgb = base_lit * tex_color.rgb * toon_color;

    let env_mode = i32(material.ambient_env.w + 0.5);
    if env_mode == 1 || env_mode == 2 {
        let view_n = normalize((camera.view * vec4<f32>(n, 0.0)).xyz);
        let sphere_uv = clamp(
            vec2<f32>(view_n.x * 0.5 + 0.5, -view_n.y * 0.5 + 0.5),
            vec2<f32>(0.01),
            vec2<f32>(0.99),
        );
        let sphere_rgb = textureSample(sphere_tex, tex_sampler, sphere_uv).rgb;
        if env_mode == 1 {
            lit_rgb = lit_rgb * sphere_rgb;
        } else {
            lit_rgb = lit_rgb + sphere_rgb;
        }
    }

    let half_vec = normalize(l + v_dir);
    let ndoth = max(dot(n, half_vec), 0.0);
    let spec_pow = max(material.specular_power.w, 1.0);
    let spec = pow(ndoth, spec_pow) * material.specular_power.xyz;

    return vec4<f32>(lit_rgb + spec, alpha);
}

@vertex
fn vs_edge(v: VertexIn) -> @builtin(position) vec4<f32> {
    if material.flags_edge_scale.y < 0.5 || material.flags_edge_scale.x <= 0.0 || v.pos_edge.w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let clip_base = camera.view_proj * vec4<f32>(v.pos_edge.xyz, 1.0);
    let scale = v.pos_edge.w * material.flags_edge_scale.x * camera.eye_edge.w * max(clip_base.w, 0.01);
    let extruded = v.pos_edge.xyz + normalize(v.normal_pad.xyz) * scale;
    return camera.view_proj * vec4<f32>(extruded, 1.0);
}

@fragment
fn fs_edge() -> @location(0) vec4<f32> {
    if material.edge_color.a < 0.01 {
        discard;
    }
    return material.edge_color;
}
