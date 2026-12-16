// The position stream is deformed each frame. UV0 stays in bind vertex order.
struct Push {
    mvp: mat4x4<f32>,
    reserved_tint: vec4<f32>,
}
var<push_constant> push: Push;
@group(0) @binding(0) var colour: texture_2d_array<f32>;
@group(0) @binding(1) var colour_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(2) @interpolate(flat) layer: u32,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>,
           @builtin(instance_index) layer: u32) -> VertexOut {
    return VertexOut(push.mvp * vec4<f32>(position, 1.0), uv, layer);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // The single selected sRGB layer decodes to linear RGB during sampling.
    let texel = textureSample(colour, colour_sampler, in.uv, i32(in.layer));
    return vec4<f32>(texel.rgb, 1.0);
}
