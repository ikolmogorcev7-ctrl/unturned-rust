// Two fullscreen passes. Shared fragment push block in the same order as Plan::push.
struct Params {
    turns: f32,
    vignette: f32,
    n: f32,
    aspect: f32,
}
var<push_constant> params: Params;

@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var linear_clamp: sampler;
@group(1) @binding(0) var strip: texture_2d<f32>;

struct Screen {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32) -> Screen {
    // Naga adjusts clip Y once. Positive viewport height, UV zero at top left.
    let uv = vec2<f32>(select(0.0, 2.0, vertex == 1u), select(0.0, 2.0, vertex == 2u));
    let clip = uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return Screen(vec4<f32>(clip, 0.0, 1.0), uv);
}

const LOG_A = 5.555556;
const LOG_B = 0.047996;
const LOG_C = 0.244161;
const LOG_D = 0.386036;
const LOG2_10 = 3.321928094887362;

// GPU-070 neutral HDR profile, no tonemapping. Decode before applying
// the folded default D65 transform. Only then bound negative channels.
fn balanced(code: vec3<f32>) -> vec3<f32> {
    let v = (exp2((code - LOG_D) * (LOG2_10 / LOG_C)) - LOG_B) / LOG_A;
    let r = dot(v, vec3<f32>(1.000000161252, -3.028844e-8, -1.740379e-8));
    let g = dot(v, vec3<f32>(4.984718e-8, 0.999998834274, 1.107033e-10));
    let b = dot(v, vec3<f32>(2.306444e-7, 1.545515e-6, 1.000006789894));
    return max(vec3<f32>(r, g, b), vec3<f32>(0.0));
}

fn rotate(rgb: vec3<f32>) -> vec3<f32> {
    let peak = max(rgb.r, max(rgb.g, rgb.b));
    let span = peak - min(rgb.r, min(rgb.g, rgb.b));
    let denominator = 6.0 * span + 0.0001;
    let from_b = 2.0 / 3.0 + (rgb.r - rgb.g) / denominator;
    let from_g = 1.0 / 3.0 + (rgb.b - rgb.r) / denominator;
    let from_r = (rgb.g - rgb.b) / denominator;
    let hue = select(select(from_b, from_g, peak == rgb.g), from_r, peak == rgb.r);
    let sector = fract(hue + params.turns) * 6.0;
    let distance = abs(sector - vec3<f32>(0.0, 2.0, 4.0));
    let loss = saturate(min(distance, 6.0 - distance) - 1.0);
    return peak * (1.0 - loss * (span / (peak + 0.0001)));
}

@fragment
fn fs_bake(screen: Screen) -> @location(0) vec4<f32> {
    // One texel per node. Red varies along a row, green down a column,
    // blue selects the tile. The viewport covers exactly N*N by N.
    let n = params.n;
    let pixel = floor(screen.uv * vec2<f32>(n * n, n));
    let slice = floor(pixel.x / n);
    let node = vec3<f32>(pixel.x - slice * n, pixel.y, slice);
    let rgb = rotate(balanced(node / (n - 1.0)));
    return vec4<f32>(rgb, 1.0);
}

@fragment
fn fs_apply(screen: Screen) -> @location(0) vec4<f32> {
    let src = textureSampleLevel(scene, linear_clamp, screen.uv, 0.0);
    let delta = (screen.uv - 0.5) * (3.0 * params.vignette) * vec2<f32>(params.aspect, 1.0);
    let factor = max(0.0, 1.0 - dot(delta, delta));
    let rgb = max(src.rgb, vec3<f32>(0.0)) * factor;
    let code = saturate(log2(rgb * LOG_A + LOG_B) * (LOG_C / LOG2_10) + LOG_D);

    let n = params.n;
    let grid = code * (n - 1.0);
    let lo = floor(grid.b);
    let hi = min(lo + 1.0, n - 1.0);
    // Clamp-to-edge protects the whole image, not the inner tile edges.
    // Correct only an overshoot in the normalized f32 center round-trip.
    let first = vec2<f32>(lo, hi) * n + 0.5;
    let u = (first + grid.r) / (n * n);
    let x = u * (n * n);
    let bits = bitcast<vec2<u32>>(u);
    let lower = select(bits, bits + 1u, x < first);
    let safe = bitcast<vec2<f32>>(select(lower, bits - 1u, x > first + (n - 1.0)));
    let v = (grid.g + 0.5) / n;
    let uv0 = vec2<f32>(safe.x, v);
    let uv1 = vec2<f32>(safe.y, v);
    let a = textureSampleLevel(strip, linear_clamp, uv0, 0.0).rgb;
    let b = textureSampleLevel(strip, linear_clamp, uv1, 0.0).rgb;
    return vec4<f32>(mix(a, b, grid.b - lo), mix(1.0, src.a, factor));
}
