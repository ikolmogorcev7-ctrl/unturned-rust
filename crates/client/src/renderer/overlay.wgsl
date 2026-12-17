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

// A dashboard mesh uses three [pixel x, pixel y, depth, u] vertices,
// one vector of v coordinates and the selected face region. This separate
// depth-tested draw shares the overlay atlas and the existing 128-byte ABI.
struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    var p:vec2<f32>;
    var tex = vec2<f32>(0.0);
    var depth = 0.0;
    if item.settings.w == -3.0 {
        let v = bitcast<vec4<f32>>(item.glyphs[min(index,2u)]);
        p = item.rect.xy + v.xy;
        depth = v.z;
        tex = vec2<f32>(v.w,bitcast<vec4<f32>>(item.glyphs[3])[min(index,2u)]);
    } else {
        let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
        p = item.rect.xy + corner * item.rect.zw;
    }
    let uv = p / item.settings.xy;
    // Naga flips clip-space Y when emitting SPIR-V for the positive-height viewport.
    return Vertex(vec4<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y, depth, 1.0),tex);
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
    var local = offset_px / item.rect.zw;
    switch item.glyphs[3].x {
        case 1u: {local=vec2<f32>(local.y,1.0-local.x);}
        case 2u: {local=vec2<f32>(1.0)-local;}
        case 3u: {local=vec2<f32>(1.0-local.y,local.x);}
        default: {}
    }
    var uv = mix(bounds.xy, bounds.zw, local);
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
    // The second 512x512 tile is optional. Existing sprite UVs use the base tile.
    let half_texel = vec2<f32>(0.5 / 512.0);
    let center = 0.5 * (bounds.xy + bounds.zw);
    let radius = max(vec2<f32>(0.0), 0.5 * abs(bounds.zw - bounds.xy) - half_texel);
    return clamp(uv, center - radius, center + radius) * (vec2<f32>(512.0)/vec2<f32>(textureDimensions(atlas,0)));
}

@fragment
fn fs_main(input: Vertex) -> @location(0) vec4<f32> {
    let pixel = input.position;
    if item.settings.w == -3.0 {
        var rgb = item.color.rgb;
        // Rigid equipment uses sheet pixels. Legacy solid attachments use (0,0).
        if item.settings.z < 0.0 && input.uv.y >= 512.0 {
            let sample = textureLoad(atlas, vec2<i32>(input.uv), 0, 0);
            if sample.a < 0.5 { discard; }
            rgb = sample.rgb;
        } else if item.settings.z > 0.0 {
            let at = vec2<i32>(clamp(input.uv, vec2<f32>(0.0), vec2<f32>(0.99999))*128.0);
            let origin = vec2<i32>(item.glyphs[4].xy);
            let face = at-origin;
            if all(face>=vec2<i32>(0)) && all(face<vec2<i32>(16)) {
                let mark=textureLoad(atlas,vec2<i32>(item.glyphs[4].zw)+face,0,0);
                rgb=mix(rgb,mark.rgb,mark.a);
            }
            let layers = vec4<i32>(vec4<f32>(item.rect.zw,item.color.a,bitcast<f32>(item.glyphs[3].w)));
            if layers.y>0 {
                let shirt=textureLoad(atlas,layers.xy+at,0,0);
                rgb=mix(rgb,shirt.rgb,shirt.a);
            }
            if layers.w>0 {
                let pants=textureLoad(atlas,layers.zw+at,0,0);
                rgb=mix(rgb,pants.rgb,pants.a);
            }
        }
        return vec4<f32>(rgb*abs(item.settings.z),1.0);
    }
    let offset_px = pixel.xy - item.rect.xy;
    // Signed distance in alpha (linear even on the sRGB atlas). The host
    // supplies the screen-space gradient and optional shadow expansion.
    if item.settings.w == -4.0 {
        let distance = textureSampleLevel(atlas, atlas_sampler, sprite_uv(offset_px), 0, 0.0).a;
        let edge = distance - 0.5 + bitcast<f32>(item.glyphs[1].x);
        let opacity = clamp(edge * item.settings.z + 0.5, 0.0, 1.0);
        return vec4<f32>(item.color.rgb, item.color.a * opacity);
    }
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
