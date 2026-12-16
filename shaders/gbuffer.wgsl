// Milestone M2/M4 G-Buffer vertex & fragment shader stub.
struct GBufferOut {
    @location(0) albedo_roughness: vec4<f32>,
    @location(1) normal_metallic: vec4<f32>,
    @location(2) sss_material_id: vec4<f32>,
};

@fragment
fn fs_main() -> GBufferOut {
    var out: GBufferOut;
    out.albedo_roughness = vec4<f32>(0.8, 0.8, 0.8, 0.5);
    out.normal_metallic = vec4<f32>(0.0, 1.0, 0.0, 0.0);
    out.sss_material_id = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    return out;
}
