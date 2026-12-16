// Render copies two framebuffer pixels from the selected silhouette.
// The depth buffer is read-only. The ordinary mesh restores the interior.
struct Camera { view_projection: mat4x4<f32>, offset: vec2<f32> }
var<push_constant> camera: Camera;
@group(0) @binding(0) var textures: texture_2d_array<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) texture_index: i32,
}
@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) color: vec3<f32>,
           @location(2) uv: vec2<f32>, @location(3) texture_index: f32,
           @builtin(instance_index) index: u32) -> VertexOut {
    let offsets = array<vec2<f32>, 8>(
        vec2(1.0,0.0), vec2(-1.0,0.0), vec2(0.0,1.0), vec2(0.0,-1.0),
        vec2(0.707,0.707), vec2(-0.707,0.707), vec2(-0.707,-0.707), vec2(0.707,-0.707));
    let clip = camera.view_projection * vec4(position, 1.0);
    var out: VertexOut;
    out.position = vec4(clip.xy + offsets[index] * camera.offset * clip.w, clip.zw);
    out.uv = uv;
    out.texture_index = i32(texture_index);
    return out;
}
@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    if in.texture_index >= 0 {
        if textureSample(textures, texture_sampler, in.uv, in.texture_index).a < 0.5 { discard; }
    }
    return vec4(0.0, 1.0, 0.0, 1.0);
}
