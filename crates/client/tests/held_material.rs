// The offline Naga probe includes this file without compiling the game.
// Naga is a build dependency only. No extra dev-dependency or device is needed.
#[cfg(test)]
#[path = "../src/character_capture/held_material.rs"]
pub mod held_material;
#[cfg(test)]
#[path = "../src/character_capture/held_parts.rs"]
pub mod held_parts;
#[cfg(test)]
#[path = "../src/character_capture/held_surface.rs"]
pub mod held_surface;

pub const PROBE: &str = concat!(
    include_str!("../src/character_capture/held_material/sample.wgsl"),
    r#"
@group(0) @binding(0) var sheet: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> materials: array<HeldMaterial>;

@fragment
fn fs_main(@location(0) uv_px: vec2<f32>,
           @location(1) @interpolate(flat) index: u32,
           @location(2) vertex_color: vec4<f32>) -> @location(0) vec4<f32> {
    let s = held_sample(sheet, materials[index], uv_px, vertex_color, true);
    if !s.known || s.clipped { discard; }
    return vec4<f32>(s.rgba.rgb, 1.0);
}
"#
);
