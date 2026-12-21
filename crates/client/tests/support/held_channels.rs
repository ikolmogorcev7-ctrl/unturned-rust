// Offline shader probe. Runtime module tests live in the binary target.
pub const PROBE: &str = concat!(
    include_str!("../../src/character_capture/held_material/sample.wgsl"),
    include_str!("../../src/character_capture/held_mips/level.wgsl"),
    include_str!("../../src/character_capture/held_channels/sample.wgsl"),
    r#"
@group(0) @binding(0) var page: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> rects: array<vec4<u32>>;
@fragment
fn fs_main(@location(0) uv: vec2<f32>,
           @location(1) @interpolate(flat) address: vec4<u32>,
           @location(2) @interpolate(flat) size: vec2<u32>,
           @location(3) @interpolate(flat) emission: vec3<f32>) -> @location(0) vec4<f32> {
    let level = held_channel_level(address, dpdx(uv), dpdy(uv));
    if address.w == 0u { return vec4<f32>(0.0); }
    let s = held_channel_sample(page, address, rects[level], size, uv, true, emission);
    if address.w == 1u { return vec4<f32>(s.metallic, s.smoothness, 0.0, 1.0); }
    return vec4<f32>(s.emission, 1.0);
}
"#
);
