// 128 bytes shared with the host. Geometry uses top-left framebuffer pixels.
struct Item {
    rect: vec4<f32>,         // x, y, width, height
    color: vec4<f32>,        // straight linear RGBA
    settings: vec4<f32>,     // viewport width, height, radius, glyph scale or sprite mode
    glyphs: array<vec4<u32>, 5>,
}
var<push_constant> item: Item;
@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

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

// A short target proportionally compresses both borders. A zero border
// or collapsed centre never becomes a denominator.
fn slice_axis(
    pixel: f32, extent: f32, ends: vec2<f32>,
    inset_px: vec2<f32>, inset_uv: vec2<f32>,
) -> f32 {
    let span = abs(ends.y - ends.x);
    if extent <= 0.0 || span == 0.0 {
        return ends.x;
    }
    let edges = max(inset_px, vec2<f32>(0.0));
    let px = edges * (extent / max(extent, edges.x + edges.y));
    let margins = max(inset_uv, vec2<f32>(0.0));
    let uv = margins * (span / max(span, margins.x + margins.y)) * sign(ends.y - ends.x);
    let pos = clamp(pixel, 0.0, extent);
    if pos < px.x {
        return ends.x + (pos / px.x) * uv.x;
    }
    if extent - pos < px.y {
        return ends.y - ((extent - pos) / px.y) * uv.y;
    }
    let middle = extent - px.x - px.y;
    if middle <= 0.0 {
        return ends.x + uv.x;
    }
    return mix(ends.x + uv.x, ends.y - uv.y, (pos - px.x) / middle);
}

fn sprite_uv(offset_px: vec2<f32>) -> vec2<f32> {
    // Words 12..15 are the outer UV edges of the sprite. Nine-slice adds
    // left/top/right/bottom borders in pixels and normalized atlas units.
    let bounds = bitcast<vec4<f32>>(item.glyphs[0]);
    var uv = mix(bounds.xy, bounds.zw, offset_px / item.rect.zw);
    if item.settings.w == -2.0 {
        let px = bitcast<vec4<f32>>(item.glyphs[1]);
        let margins = bitcast<vec4<f32>>(item.glyphs[2]);
        uv = vec2<f32>(
            slice_axis(offset_px.x, item.rect.z, bounds.xz, px.xz, margins.xz),
            slice_axis(offset_px.y, item.rect.w, bounds.yw, px.yw, margins.yw),
        );
    }
    // Bilinear sampling must stop at the edge texel centres of this sprite,
    // even when an adjacent icon occupies the next texel in the same layer.
    let half_texel = vec2<f32>(0.5) / vec2<f32>(textureDimensions(atlas, 0));
    let center = 0.5 * (bounds.xy + bounds.zw);
    let radius = max(vec2<f32>(0.0), 0.5 * abs(bounds.zw - bounds.xy) - half_texel);
    return clamp(uv, center - radius, center + radius);
}

@fragment
fn fs_main(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let offset_px = pixel.xy - item.rect.xy;
    if item.settings.w == -1.0 || item.settings.w == -2.0 {
        let texel = textureSampleLevel(atlas, atlas_sampler, sprite_uv(offset_px), 0, 0.0);
        return texel * item.color;
    }
    var coverage: f32;
    if item.settings.w > 0.0 {
        coverage = glyph_coverage(offset_px, item.settings.w);
    } else {
        coverage = rectangle_coverage(offset_px);
    }
    return vec4<f32>(item.color.rgb, item.color.a * coverage);
}
