// Binding 0: XYZ f32 (12 bytes). Binding 1: GPU-055 static (16 bytes).
// The caller binds the two vertex buffers at independent byte offsets.
struct HeldVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv_px: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) material: u32,
}

struct HeldVaryings {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv_px: vec2<f32>,
    @location(1) @interpolate(flat) material: u32,
    @location(2) color: vec4<f32>,
    @location(3) local_position: vec3<f32>,
}

fn held_vertex(v: HeldVertexInput, mvp: mat4x4<f32>) -> HeldVaryings {
    return HeldVaryings(mvp * vec4<f32>(v.position, 1.0), v.uv_px, v.material, v.color, v.position);
}
