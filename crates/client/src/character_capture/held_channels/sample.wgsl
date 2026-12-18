// Append to GPU-053 SAMPLE_WGSL and GPU-054 LEVEL_WGSL. The caller supplies
// a flat address and a checked page-relative rectangle. Capture derivatives
// before divergent control flow. Skip the lookup entirely when kind == 0.
fn held_channel_level(address: vec4<u32>, dx_px: vec2<f32>, dy_px: vec2<f32>) -> u32 {
    let relative = held_mip_index(vec4<u32>(1u, address.y, 0u, 0u), dx_px, dy_px);
    return address.x + relative;
}

struct HeldChannelsSample {
    metallic: f32,
    smoothness: f32,
    emission: vec3<f32>,
}

// For a combined page translate rect.xy once at installation. base_size is
// the main material's rect.zw. Supply an explicit finite linear emission RGB.
fn held_channel_sample(sheet: texture_2d<f32>, address: vec4<u32>,
                       rect: vec4<u32>, base_size: vec2<u32>, uv_px: vec2<f32>,
                       srgb_view: bool, emission_linear: vec3<f32>) -> HeldChannelsSample {
    let bounds = vec2<f32>(base_size);
    let uv = clamp(uv_px, vec2<f32>(0.0), bounds) * (vec2<f32>(rect.zw) / bounds);
    let m = HeldMaterial(rect, vec4<f32>(1.0), address.z, 0u, 0.0, 0u);
    let texel = held_level_zero(sheet, m, uv, srgb_view);
    if address.w == 1u {
        return HeldChannelsSample(texel.r, texel.a, vec3<f32>(0.0));
    }
    return HeldChannelsSample(0.0, 0.0, texel.rgb * emission_linear);
}
