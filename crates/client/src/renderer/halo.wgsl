// Source and destination are distinct. Only the top-left portion of a
// texture is in use while the menu renders its half-resolution background.
@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(1) @binding(0) var silhouette: texture_2d<f32>;
struct Params {
    active_size: vec2<f32>,
    offset: f32,
    weight: f32,
    ink: vec4<f32>,
}
var<push_constant> filter_params: Params;
struct Screen {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Screen {
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Screen(vec4<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0, 1.0), uv);
}
fn tap(centre: vec2<f32>) -> f32 {
    let half_texel = vec2<f32>(0.5);
    let at = clamp(centre, half_texel, filter_params.active_size - half_texel);
    return textureSampleLevel(source, linear_sampler, at / vec2<f32>(textureDimensions(source)), 0.0).r;
}
@fragment
fn fs_main(in: Screen) -> @location(0) vec4<f32> {
    let centre = in.uv * filter_params.active_size;
    let d = filter_params.offset;
    // Negative offset selects the final composite. Suppress the solid interior.
    if d < 0.0 {
        let mask = textureLoad(silhouette, vec2<i32>(in.position.xy), 0).r;
        return vec4<f32>(filter_params.ink.rgb, tap(centre) * (1.0 - mask) * filter_params.weight);
    }
    if d == 0.0 { return vec4<f32>(tap(centre)); }
    let a = vec2<f32>(d, d);
    let b = vec2<f32>(d, -d);
    let sum = tap(centre + a) + tap(centre - a) + tap(centre + b) + tap(centre - b);
    return vec4<f32>(sum * filter_params.weight);
}
