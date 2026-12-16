// 128 bytes shared with the host. Geometry uses top-left framebuffer pixels.
struct Item {
    rect: vec4<f32>,         // x, y, width, height
    color: vec4<f32>,        // straight linear RGBA
    settings: vec4<f32>,     // viewport width, height, radius, glyph scale
    glyphs: array<vec4<u32>, 5>,
}
var<push_constant> item: Item;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let px = item.rect.xy + corner * item.rect.zw;
    let uv = px / item.settings.xy;
    // Naga flips clip-space Y when emitting SPIR-V for the positive-height viewport.
    return vec4<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, 0.0, 1.0);
}

fn glyph_coverage(offset_px: vec2<f32>, scale: f32) -> f32 {
    let cell = vec2<u32>(floor(offset_px / scale));
    let column = cell.x % 6u;
    if cell.x >= 60u || cell.y >= 7u || column == 5u {
        return 0.0;
    }
    // Two words per glyph. Byte zero is the first row in each word.
    let word = (cell.x / 6u) * 2u + cell.y / 4u;
    let row_bits = item.glyphs[word / 4u][word % 4u];
    let bit = (cell.y % 4u) * 8u + (4u - column);
    return f32((row_bits >> bit) & 1u);
}

fn rectangle_coverage(offset_px: vec2<f32>) -> f32 {
    let half_size = item.rect.zw * 0.5;
    let radius = min(item.settings.z, min(half_size.x, half_size.y));
    if radius <= 0.0 {
        return 1.0;
    }
    // Signed distance to the rounded boundary, softened across one pixel.
    let q = abs(offset_px - half_size) - half_size + vec2<f32>(radius);
    let distance_px = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
    return clamp(0.5 - distance_px, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let offset_px = pixel.xy - item.rect.xy;
    var coverage: f32;
    if item.settings.w > 0.0 {
        coverage = glyph_coverage(offset_px, item.settings.w);
    } else {
        coverage = rectangle_coverage(offset_px);
    }
    return vec4<f32>(item.color.rgb, item.color.a * coverage);
}
