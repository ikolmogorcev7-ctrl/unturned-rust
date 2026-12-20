struct Camera { view_projection: mat4x4<f32> }
var<push_constant> camera: Camera;
@group(0) @binding(0) var textures: texture_2d_array<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) texture_index: i32,
}
@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>, @location(3) texture_index: f32) -> VertexOut {
    var out: VertexOut;
    out.position = camera.view_projection * vec4<f32>(position, 1.0);
    out.color = color;
    out.uv = uv;
    out.texture_index = i32(texture_index);
    return out;
}
// This path uses one immutable unit cube. Keep the same transform,
// per-face illumination and depth order as the expanded triangle lists.
@vertex
fn vs_body(@location(0) position: vec3<f32>, @location(1) light: vec3<f32>,
    @location(2) uv: vec2<f32>, @location(3) texture_index: f32,
    @location(4) origin: vec3<f32>, @location(5) tint: vec3<f32>) -> VertexOut {
    var out: VertexOut;
    out.position = camera.view_projection * vec4<f32>(origin + position, 1.0);
    out.color = tint * light;
    out.uv = uv;
    out.texture_index = i32(texture_index);
    return out;
}
@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if in.texture_index >= 0 {
        let texel = textureSample(textures, texture_sampler, in.uv, in.texture_index);
        if texel.a < 0.5 { discard; }
        return vec4<f32>(in.color * texel.rgb, 1.0);
    }
    return vec4<f32>(in.color, 1.0);
}
