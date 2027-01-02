// Bind the shared RGBA8_SRGB image as a sampled 2D image. Explicit
// texel load implements point + clamp. Linear RGB, straight alpha.
@group(0) @binding(0) var particle_image: texture_2d<f32>;

struct FragmentInput {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
}

@vertex
fn vs_main(@location(0) clip: vec4<f32>,
           @location(1) uv: vec2<f32>,
           @location(2) color: vec4<f32>) -> FragmentInput {
    return FragmentInput(clip, uv, color);
}

@fragment
fn fs_main(in: FragmentInput) -> @location(0) vec4<f32> {
    let size = textureDimensions(particle_image, 0);
    let uv = clamp(in.uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let pixel = min(vec2<u32>(floor(uv * vec2<f32>(size))), size - vec2<u32>(1u));
    return textureLoad(particle_image, vec2<i32>(pixel), 0) * in.color;
}
