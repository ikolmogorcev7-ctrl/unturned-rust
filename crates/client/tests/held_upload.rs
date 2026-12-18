// Integration fixture only. The standalone Naga checker imports PROBE.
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
#[cfg(test)]
#[path = "../src/character_capture/held_upload.rs"]
pub mod held_upload;

pub const PROBE: &str = concat!(
    include_str!("../src/character_capture/held_material/sample.wgsl"),
    include_str!("../src/character_capture/held_mips/level.wgsl"),
    include_str!("../src/character_capture/held_upload/vertex.wgsl"),
    r#"
@group(0) @binding(0) var sheet: texture_2d<f32>;
@group(0) @binding(1) var<storage, read> materials: array<HeldMaterial>;
@group(0) @binding(2) var<storage, read> addresses: array<vec4<u32>>;
@group(0) @binding(3) var<uniform> mvp: mat4x4<f32>;

@vertex
fn vs_main(input: HeldVertexInput) -> HeldVaryings {
    return held_vertex(input, mvp);
}

@fragment
fn fs_main(v: HeldVaryings) -> @location(0) vec4<f32> {
    let addr = held_mip_index(addresses[v.material], dpdx(v.uv_px), dpdy(v.uv_px));
    let s = held_sample_level(sheet, materials[v.material], addresses[addr], v.uv_px, v.color, true);
    if !s.known || s.clipped { discard; }
    return vec4<f32>(s.rgba.rgb, 1.0);
}
"#
);

#[test]
fn probe_reuses_vertex_and_material_modules() {
    assert!(PROBE.contains(held_upload::VERTEX_WGSL));
    assert!(PROBE.contains(held_material::SAMPLE_WGSL));
    assert!(PROBE.contains(held_mips::LEVEL_WGSL));
}
