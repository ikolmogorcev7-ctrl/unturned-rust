// The offline Naga checker imports PROBE without compiling a client.
#[cfg(test)]
#[path = "../src/character_capture/held_material.rs"]
pub mod held_material;
#[cfg(test)]
#[path = "../src/character_capture/held_mips.rs"]
pub mod held_mips;
#[cfg(test)]
#[path = "../src/character_capture/held_parts.rs"]
pub mod held_parts;
#[cfg(test)]
#[path = "../src/character_capture/held_surface.rs"]
pub mod held_surface;

pub const PROBE: &str = concat!(
    include_str!("../src/character_capture/held_material/sample.wgsl"),
    include_str!("../src/character_capture/held_mips/level.wgsl"),
    r#"
@group(0) @binding(0) var sheet: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> materials: array<HeldMaterial>;
@group(0) @binding(2) var<storage, read> addresses: array<vec4<u32>>;

@fragment
fn fs_main(@location(0) uv_px: vec2<f32>,
           @location(1) @interpolate(flat) index: u32,
           @location(2) vertex_color: vec4<f32>) -> @location(0) vec4<f32> {
    let addr = held_mip_index(addresses[index], dpdx(uv_px), dpdy(uv_px));
    let s = held_sample_level(sheet, materials[index], addresses[addr], uv_px, vertex_color, true);
    if !s.known || s.clipped { discard; }
    return vec4<f32>(s.rgba.rgb, 1.0);
}
"#
);
