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
    let knee = 0.25;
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

@fragment
fn fs_composite(in: FullscreenOut) -> @location(0) vec4<f32> {
    let hdr = max(textureSample(src_tex, tex_sampler, in.uv).rgb, vec3<f32>(0.0));
    let bloom = max(textureSample(bloom_tex, tex_sampler, in.uv).rgb, vec3<f32>(0.0));
    let combined = hdr + bloom * post.params.z;
    let mapped = aces_filmic(combined);
    return vec4<f32>(mapped, 1.0);
}
