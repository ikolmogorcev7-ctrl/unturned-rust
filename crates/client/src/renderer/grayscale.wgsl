// Full-resolution colour after the last gameplay camera. No HUD or portrait.
@group(0) @binding(0) var source: texture_2d<f32>;
var<push_constant> blend: f32;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - vec2<f32>(1.0), 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let color = textureLoad(source, vec2<i32>(pos.xy), 0);
    // Installed shader 1915, linear variant. The camera has a null ramp,
    // zero offset. Approximate the built-in grayscaleRamp by an identity ramp.
    let intensity = dot(color.rgb, vec3<f32>(0.0396819152, 0.45802179, 0.00609653955));
    return vec4<f32>(mix(color.rgb, vec3<f32>(intensity), blend), color.a);
}
