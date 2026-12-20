// Device-only comparison fixture, no window or surface.
struct Parameters { bounds: vec4<f32>, color: vec4<f32> }
var<push_constant> params: Parameters;
@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u));
    return vec4<f32>(params.bounds.xy + xy * params.bounds.zw, 0.0, 1.0);
}
@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return params.color;
}
