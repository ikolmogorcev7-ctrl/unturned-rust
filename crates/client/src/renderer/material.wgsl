// GPU-004 template native.synthetic.opaque-unlit-base-color v1.
// Linear tint multiplies the sampled linear value. Image/view and target
// formats perform color transfer; opaque alpha is written without discard.
struct Push {
    view_projection: mat4x4<f32>,
    uv_scale_offset: vec4<f32>,
    linear_tint: vec4<f32>,
    parameters: vec4<f32>, // layer, reflect-V-after-transform, reserved, reserved
}
var<push_constant> push: Push;
@group(0) @binding(0) var base_map: texture_2d_array<f32>;
@group(0) @binding(1) var base_sampler: sampler;
struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}
@vertex fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>) -> Output {
    var output: Output;
    output.position = push.view_projection * vec4<f32>(position, 1.0);
    output.uv = uv;
    return output;
}
@fragment fn fs_main(input: Output) -> @location(0) vec4<f32> {
    var uv = input.uv * push.uv_scale_offset.xy + push.uv_scale_offset.zw;
    if push.parameters.y != 0.0 { uv.y = 1.0 - uv.y; }
    return textureSample(base_map, base_sampler, uv, i32(push.parameters.x)) * push.linear_tint;
}
