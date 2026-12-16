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

// A compact, smooth kernel with radius five source texels (~10 screen
// pixels). Both the weight and its derivative vanish at the boundary.
fn kernel(d: vec2<f32>) -> vec2<f32> {
    let v = max(vec2<f32>(0.0), vec2<f32>(1.0) - d * d * (1.0 / 25.0));
    return v * v;
}

struct Pair {
    uv: vec2<f32>,
    weight: vec2<f32>,
}

// For each axis combine two adjacent texels into a single linear sample.
// Each pair has at least one member strictly inside the kernel. Recompute
// the split for the actual fractional position, including on odd extents.
fn pair(origin: vec2<f32>, phase: vec2<f32>, i: f32, inv: vec2<f32>) -> Pair {
    let d = vec2<f32>(i) - phase;
    let b = kernel(d + vec2<f32>(1.0));
    let w = kernel(d) + b;
    return Pair((origin + vec2<f32>(i) + b / w) * inv, w);
}

fn row(y: f32, a: Pair, b: Pair, c: Pair, d: Pair, e: Pair) -> vec4<f32> {
    return textureSampleLevel(scene, linear_sampler, vec2<f32>(a.uv.x, y), 0.0) * a.weight.x
         + textureSampleLevel(scene, linear_sampler, vec2<f32>(b.uv.x, y), 0.0) * b.weight.x
         + textureSampleLevel(scene, linear_sampler, vec2<f32>(c.uv.x, y), 0.0) * c.weight.x
         + textureSampleLevel(scene, linear_sampler, vec2<f32>(d.uv.x, y), 0.0) * d.weight.x
         + textureSampleLevel(scene, linear_sampler, vec2<f32>(e.uv.x, y), 0.0) * e.weight.x;
}

@fragment
fn fs_main(in: Screen) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(scene, 0));
    let inv = vec2<f32>(1.0) / size;
    let p = in.uv * size - vec2<f32>(0.5);
    let origin = floor(p) + vec2<f32>(0.5);
    let phase = fract(p);
    let a = pair(origin, phase, -4.0, inv);
    let b = pair(origin, phase, -2.0, inv);
    let c = pair(origin, phase,  0.0, inv);
    let d = pair(origin, phase,  2.0, inv);
    let e = pair(origin, phase,  4.0, inv);
    let sum = a.weight + b.weight + c.weight + d.weight + e.weight;
    let color = row(a.uv.y, a, b, c, d, e) * a.weight.y
              + row(b.uv.y, a, b, c, d, e) * b.weight.y
              + row(c.uv.y, a, b, c, d, e) * c.weight.y
              + row(d.uv.y, a, b, c, d, e) * d.weight.y
              + row(e.uv.y, a, b, c, d, e) * e.weight.y;
    return color / (sum.x * sum.y);
}
