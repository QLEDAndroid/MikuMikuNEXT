// MikuMikuNEXT Lightweight HDR Bloom & ACES Filmic Tonemapping Post-Process (MIT License).
// Designed for fast execution on integrated GPUs with half-res separable Gaussian bloom.

struct PostUniform {
    // xy = 1.0 / source_size, z = bloom_intensity, w = bloom_threshold
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> post: PostUniform;
@group(0) @binding(1) var src_tex: texture_2d<f32>;
@group(0) @binding(2) var tex_sampler: sampler;

@group(0) @binding(3) var bloom_tex: texture_2d<f32>;

struct FullscreenOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_fullscreen(@builtin(vertex_index) idx: u32) -> FullscreenOut {
    var out: FullscreenOut;
    let x = f32((idx << 1u) & 2u);
    let y = f32(idx & 2u);
    out.clip_pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y);
    return out;
}

@fragment
fn fs_bright_extract(in: FullscreenOut) -> @location(0) vec4<f32> {
    let hdr = max(textureSample(src_tex, tex_sampler, in.uv).rgb, vec3<f32>(0.0));
    let luma = dot(hdr, vec3<f32>(0.2126, 0.7152, 0.0722));
    let threshold = post.params.w;
    let knee = 0.20;
    let soft = clamp(luma - threshold + knee, 0.0, 2.0 * knee);
    let contrib = (soft * soft) / (4.0 * knee + 1e-4);
    let weight = max(luma - threshold, contrib) / max(luma, 1e-4);
    return vec4<f32>(hdr * weight, 1.0);
}

@fragment
fn fs_blur_h(in: FullscreenOut) -> @location(0) vec4<f32> {
    let step = vec2<f32>(post.params.x * 1.5, 0.0);
    var sum = textureSample(src_tex, tex_sampler, in.uv).rgb * 0.227027;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 1.0).rgb * 0.1945946;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 1.0).rgb * 0.1945946;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 2.0).rgb * 0.1216216;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 2.0).rgb * 0.1216216;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 3.0).rgb * 0.054054;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 3.0).rgb * 0.054054;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 4.0).rgb * 0.016216;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 4.0).rgb * 0.016216;
    return vec4<f32>(sum, 1.0);
}

@fragment
fn fs_blur_v(in: FullscreenOut) -> @location(0) vec4<f32> {
    let step = vec2<f32>(0.0, post.params.y * 1.5);
    var sum = textureSample(src_tex, tex_sampler, in.uv).rgb * 0.227027;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 1.0).rgb * 0.1945946;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 1.0).rgb * 0.1945946;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 2.0).rgb * 0.1216216;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 2.0).rgb * 0.1216216;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 3.0).rgb * 0.054054;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 3.0).rgb * 0.054054;
    sum += textureSample(src_tex, tex_sampler, in.uv + step * 4.0).rgb * 0.016216;
    sum += textureSample(src_tex, tex_sampler, in.uv - step * 4.0).rgb * 0.016216;
    return vec4<f32>(sum, 1.0);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn fxaa_hdr_sample(uv: vec2<f32>, texel: vec2<f32>) -> vec3<f32> {
    let luma_w = vec3<f32>(0.299, 0.587, 0.114);
    let c = max(textureSample(src_tex, tex_sampler, uv).rgb, vec3<f32>(0.0));
    let nw = max(textureSample(src_tex, tex_sampler, uv + vec2<f32>(-1.0, -1.0) * texel).rgb, vec3<f32>(0.0));
    let ne = max(textureSample(src_tex, tex_sampler, uv + vec2<f32>( 1.0, -1.0) * texel).rgb, vec3<f32>(0.0));
    let sw = max(textureSample(src_tex, tex_sampler, uv + vec2<f32>(-1.0,  1.0) * texel).rgb, vec3<f32>(0.0));
    let se = max(textureSample(src_tex, tex_sampler, uv + vec2<f32>( 1.0,  1.0) * texel).rgb, vec3<f32>(0.0));

    let lc = dot(c, luma_w);
    let lnw = dot(nw, luma_w);
    let lne = dot(ne, luma_w);
    let lsw = dot(sw, luma_w);
    let lse = dot(se, luma_w);
    let lmin = min(lc, min(min(lnw, lne), min(lsw, lse)));
    let lmax = max(lc, max(max(lnw, lne), max(lsw, lse)));
    if (lmax - lmin) < max(0.0312, lmax * 0.125) {
        return c;
    }

    var dir = vec2<f32>(
        -((lnw + lne) - (lsw + lse)),
        ((lnw + lsw) - (lne + lse))
    );
    let dir_reduce = max((lnw + lne + lsw + lse) * (0.25 * 0.125), 1.0 / 128.0);
    let rcp_min = 1.0 / (min(abs(dir.x), abs(dir.y)) + dir_reduce);
    dir = clamp(dir * rcp_min, vec2<f32>(-4.0), vec2<f32>(4.0)) * texel;

    let a = 0.5 * (
        max(textureSample(src_tex, tex_sampler, uv + dir * (1.0 / 3.0 - 0.5)).rgb, vec3<f32>(0.0)) +
        max(textureSample(src_tex, tex_sampler, uv + dir * (2.0 / 3.0 - 0.5)).rgb, vec3<f32>(0.0))
    );
    let b = a * 0.5 + 0.25 * (
        max(textureSample(src_tex, tex_sampler, uv - dir * 0.5).rgb, vec3<f32>(0.0)) +
        max(textureSample(src_tex, tex_sampler, uv + dir * 0.5).rgb, vec3<f32>(0.0))
    );
    let lb = dot(b, luma_w);
    return select(b, a, lb < lmin || lb > lmax);
}

@fragment
fn fs_composite(in: FullscreenOut) -> @location(0) vec4<f32> {
    let hdr = fxaa_hdr_sample(in.uv, post.params.xy);
    let bloom = max(textureSample(bloom_tex, tex_sampler, in.uv).rgb, vec3<f32>(0.0));
    let combined = hdr + bloom * post.params.z;
    let mapped = aces_filmic(combined);
    return vec4<f32>(mapped, 1.0);
}
