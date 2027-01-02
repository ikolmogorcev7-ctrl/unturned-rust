// GPU-013: test-only graphics consumption of accepted GPU012 output positions.
// Position binding0 is xyz/stride16; padding+0 is NOT geometric W.
// Native renderer_world is applied ONCE, then the explicit view-projection.
// Naga default SPIR-V options flip clipY once; host viewport height is positive.
struct DrawUniform {
    renderer_world: mat4x4<f32>,
    view_projection: mat4x4<f32>,
}
struct DrawMode {
    mode: u32,
    reserved0: u32,
    reserved1: u32,
    reserved2: u32,
}
@group(0) @binding(0) var<uniform> uniforms: DrawUniform;
var<push_constant> diagnostic: DrawMode;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec3<f32>,
}
struct Varying {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(perspective, center) world_position: vec3<f32>,
    @location(1) @interpolate(perspective, center) uv: vec2<f32>,
    @location(2) @interpolate(perspective, center) color: vec3<f32>,
}
@vertex
fn vs_main(vertex: VertexInput) -> Varying {
    var output: Varying;
    let world = (uniforms.renderer_world * vec4<f32>(vertex.position, 1.0)).xyz;
    output.position = uniforms.view_projection * vec4<f32>(world, 1.0);
    output.world_position = world;
    output.uv = vertex.uv;
    output.color = vertex.color;
    return output;
}
@fragment
fn fs_main(fragment: Varying) -> @location(0) vec4<f32> {
    if diagnostic.mode == 0u {
        return vec4<f32>(fragment.world_position, 1.0);
    }
    if diagnostic.mode == 1u {
        // Fragment builtin Z is the depth0..1 raster value; perspective
        // interpolation of a separately exported NDC Z would be incorrect.
        return vec4<f32>(fragment.uv, fragment.position.z, 1.0);
    }
    // Explicit linear HDR vertex RGB, with no transfer/clamp/lighting/default.
    return vec4<f32>(fragment.color, 1.0);
}
