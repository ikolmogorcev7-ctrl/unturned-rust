// Offscreen game colour only. HUD packets and the system cursor come later.
@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

struct Screen {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Screen {
    // One oversized triangle. Naga flips clip-space Y for Vulkan.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    return Screen(vec4<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0, 1.0), uv);
}

@fragment
fn fs_main(in: Screen) -> @location(0) vec4<f32> {
    // A normalized 5x5 binomial kernel folded into nine bilinear taps.
    // 1,4,6,4,1 gives the pair at distance 6/5 on each side.
    let step = vec2<f32>(1.2) / vec2<f32>(textureDimensions(scene, 0));
    let x = vec2<f32>(step.x, 0.0);
    let y = vec2<f32>(0.0, step.y);
    let axes = textureSampleLevel(scene, linear_sampler, in.uv-x, 0.0)
             + textureSampleLevel(scene, linear_sampler, in.uv+x, 0.0)
             + textureSampleLevel(scene, linear_sampler, in.uv-y, 0.0)
             + textureSampleLevel(scene, linear_sampler, in.uv+y, 0.0);
    let corners = textureSampleLevel(scene, linear_sampler, in.uv-x-y, 0.0)
                + textureSampleLevel(scene, linear_sampler, in.uv+x-y, 0.0)
                + textureSampleLevel(scene, linear_sampler, in.uv-x+y, 0.0)
                + textureSampleLevel(scene, linear_sampler, in.uv+x+y, 0.0);
    let center = textureSampleLevel(scene, linear_sampler, in.uv, 0.0);
    return (36.0*center + 30.0*axes + 25.0*corners) / 256.0;
}
