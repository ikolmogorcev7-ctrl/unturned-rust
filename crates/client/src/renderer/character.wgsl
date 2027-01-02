// GPU-014: explicit opaque diagnostic tint; CPU-deformed native mesh-local
// positions. This is not a source material or a GPU skinning implementation.
struct Push {
    mvp: mat4x4<f32>,
    linear_tint: vec4<f32>,
}
var<push_constant> push: Push;

@vertex fn vs_main(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return push.mvp * vec4<f32>(position, 1.0);
}

@fragment fn fs_main() -> @location(0) vec4<f32> {
    // The SRGB target encodes RGB once. Alpha was required to be exactly one.
    return push.linear_tint;
}
