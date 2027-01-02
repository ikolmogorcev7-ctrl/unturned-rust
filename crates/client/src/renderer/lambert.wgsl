// GPU-007 controlled synthetic Lambert template. Positions/normals are already
// NativeWorld. This shader does not implement original Standard/source lighting.
struct Push {
    view_projection: mat4x4<f32>,
    uv_scale_offset: vec4<f32>,
    linear_tint: vec4<f32>,
    parameters: vec4<f32>, // layer, reflect-V-after-transform, reserved, reserved
}
struct LightRecord {
    direction: vec4<f32>, // toward the light
    rgb: vec4<f32>,
}
struct Lighting {
    ambient: vec4<f32>,
    counts: vec4<u32>,
    directionals: array<LightRecord, 8>,
}
var<push_constant> push: Push;
@group(0) @binding(0) var base_map: texture_2d_array<f32>;
@group(0) @binding(1) var base_sampler: sampler;
@group(1) @binding(0) var<uniform> lighting: Lighting;
struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) normal: vec3<f32>,
}
@vertex fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) normal: vec3<f32>,
) -> Output {
    var output: Output;
    output.position = push.view_projection * vec4<f32>(position, 1.0);
    output.uv = uv;
    output.normal = normal;
    return output;
}
@fragment fn fs_main(input: Output) -> @location(0) vec4<f32> {
    var uv = input.uv * push.uv_scale_offset.xy + push.uv_scale_offset.zw;
    if push.parameters.y != 0.0 { uv.y = 1.0 - uv.y; }
    let sampled = textureSample(base_map, base_sampler, uv, i32(push.parameters.x));
    var irradiance = lighting.ambient.xyz;
    let normal_length_squared = dot(input.normal, input.normal);
    // Branch before inverseSqrt: zero/near-zero interpolated normals contribute
    // ambient only. Normalizing at the vertex instead would produce a different
    // Lambert result when distinct normals interpolate across a primitive.
    if normal_length_squared > 1e-12 {
        let normal = input.normal * inverseSqrt(normal_length_squared);
        for (var index = 0u; index < 8u; index = index + 1u) {
            if index >= lighting.counts.x { break; }
            let light = lighting.directionals[index];
            let direction_length_squared = dot(light.direction.xyz, light.direction.xyz);
            if direction_length_squared > 1e-12 {
                let direction = light.direction.xyz * inverseSqrt(direction_length_squared);
                irradiance = irradiance + light.rgb.xyz * max(dot(normal, direction), 0.0);
            }
        }
    }
    // Color conversion belongs to image/view/attachment formats. Lighting never
    // modifies alpha; the opaque path writes alpha zero without discard/blend.
    return vec4<f32>(sampled.rgb * push.linear_tint.rgb * irradiance,
        sampled.a * push.linear_tint.a);
}
