// 128 bytes shared with the host. Geometry uses top-left framebuffer pixels.
struct Item {
    rect: vec4<f32>,         // x, y, width, height
    color: vec4<f32>,        // straight linear RGBA
    settings: vec4<f32>,     // viewport width, height, radius, glyph scale or sprite mode
    glyphs: array<vec4<u32>, 5>,
}
// Preserve the raw bits of the packed flags, UVs and text. The first
// instance lives in the command, so the one-packet damage tint never
// aliases a subsequent dashboard upload in the same submission.
struct Words {
    a: vec4<u32>,
    b: vec4<u32>,
    c: vec4<u32>,
    d: vec4<u32>,
    e: vec4<u32>,
    f: vec4<u32>,
    g: vec4<u32>,
    h: vec4<u32>,
}
var<push_constant> head: Words;
var<private> item: Item;
fn unpack(p: Words) -> Item {
    return Item(bitcast<vec4<f32>>(p.a), bitcast<vec4<f32>>(p.b),
                bitcast<vec4<f32>>(p.c), array<vec4<u32>,5>(p.d,p.e,p.f,p.g,p.h));
}
@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

// The static page follows the dashboard and font on the left of the atlas.
// Coordinates inside it are identical to the hand material page.
fn item_texel(sheet: texture_2d_array<f32>, xy: vec2<i32>) -> vec4<f32> {
    return textureLoad(sheet, xy + vec2<i32>(0, i32(item.rect.w)), 0, 0);
}

fn inspect_rect(index: u32) -> vec4<u32> {
    if index == 0u {
        return vec4<u32>(0u);
    }
    let base = vec2<i32>(i32(index % 64u) * 8, i32(item.rect.w) + 512 + i32(index / 64u));
    var rect: vec4<u32>;
    for (var i = 0; i < 4; i++) {
        let p = base + vec2<i32>(2 * i, 0);
        let lo = u32(round(textureLoad(atlas, p, 0, 0).a * 255.0));
        let hi = u32(round(textureLoad(atlas, p + vec2<i32>(1, 0), 0, 0).a * 255.0));
        rect[i] = lo + 256u * hi;
    }
    return rect;
}

fn inspect_sample(uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> HeldSample {
    let code = item.glyphs[3].w;
    let group = (code >> 25u) & 3u;
    let family = select(45u + group, 0x802du, group == 2u);
    let mat = HeldMaterial(item.glyphs[4], item.color, code & 63u, (code >> 24u) & 1u, item.rect.z, family);
    let header = vec4<u32>((code >> 6u) & 16383u, (code >> 20u) & 15u, 0u, 0u);
    let level = held_mip_index(header, dx, dy);
    return held_sample_level(atlas, mat, inspect_rect(level), uv, vec4<f32>(1.0), true);
}

// A dashboard mesh uses three [clip x, clip y, clip w, u] vertices,
// one vector of v coordinates and the selected face region. This separate
// depth-tested draw shares the overlay atlas and the existing 128-byte ABI.
struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) a: vec4<u32>,
    @location(2) @interpolate(flat) b: vec4<u32>,
    @location(3) @interpolate(flat) c: vec4<u32>,
    @location(4) @interpolate(flat) d: vec4<u32>,
    @location(5) @interpolate(flat) e: vec4<u32>,
    @location(6) @interpolate(flat) f: vec4<u32>,
    @location(7) @interpolate(flat) g: vec4<u32>,
    @location(8) @interpolate(flat) h: vec4<u32>,
    @location(9) illumination: f32,
}

fn output_vertex(p: vec4<f32>, uv: vec2<f32>, raw: Words) -> Vertex {
    return Vertex(p, uv, raw.a, raw.b, raw.c, raw.d, raw.e, raw.f, raw.g, raw.h, 1.0);
}

@vertex
fn vs_main(
    @builtin(vertex_index) index: u32,
    @builtin(instance_index) instance: u32,
    @location(0) a: vec4<u32>,
    @location(1) b: vec4<u32>,
    @location(2) c: vec4<u32>,
    @location(3) d: vec4<u32>,
    @location(4) e: vec4<u32>,
    @location(5) f: vec4<u32>,
    @location(6) g: vec4<u32>,
    @location(7) h: vec4<u32>,
) -> Vertex {
    var raw = Words(a, b, c, d, e, f, g, h);
    if instance == 0u { raw = head; }
    item = unpack(raw);
    if item.settings.w == -3.0 || item.settings.w == -8.0 {
        // Camera::wgsl_matrix and a square viewport. No division on the
        // host, even for an edge crossing the eye. Naga negates Y once.
        let i = min(index,2u);
        let v = bitcast<vec4<f32>>(item.glyphs[i]);
        let uv = vec2<f32>(v.w,bitcast<vec4<f32>>(item.glyphs[3])[i]);
        let w = v.z;
        var vertex = output_vertex(vec4<f32>(v.xy, (w - 0.01) * (16.0 / 15.99), w), uv, raw);
        vertex.illumination = abs(item.settings.z);
        if item.settings.z >= 2.0 {
            vertex.illumination = unpack4x8unorm(raw.c.z)[i];
        }
        return vertex;
    }
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    var p = item.rect.xy + corner * item.rect.zw;
    // A slanted distance glyph has the same atlas bounds and advance.
    // Word 17 is the horizontal top-to-bottom offset in screen pixels.
    if item.settings.w == -4.0 {
        p.x += corner.y * bitcast<f32>(item.glyphs[1].y);
    }
    if item.settings.w == -5.0 {
        // The compact atlas keeps just the inner part of the SDF.
        // Expand only tooltip geometry, without changing its UV bounds.
        let margin = item.settings.z * 0.75;
        p += (2.0 * corner - vec2<f32>(1.0)) * margin;
    }
    let uv = p / item.settings.xy;
    let xy = vec2<f32>(2.0 * uv.x - 1.0, 1.0 - 2.0 * uv.y);
    return output_vertex(vec4<f32>(xy, 0.0, 1.0), vec2<f32>(0.0), raw);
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

// Signed distance to the contour, in framebuffer pixels. Beyond the
// packed glyph, extend the distance from the edge and a second sample
// three texels inward. Use squared distances to preserve round corners.
// Both taps stay inside the glyph even when two atlas entries touch.
fn tooltip_distance(offset: vec2<f32>) -> f32 {
    let span = 1.41421356 * item.settings.z;
    let bounds = bitcast<vec4<f32>>(item.glyphs[0]);
    let texel = item.rect.zw / ((bounds.zw - bounds.xy) * 512.0);
    let edge = clamp(offset, 0.5 * texel, item.rect.zw - 0.5 * texel);
    let d = (0.5 - textureSampleLevel(atlas, atlas_sampler, sprite_uv(edge), 0, 0.0).a) * span;
    let delta = offset - edge;
    let r = length(delta);
    if r < 0.0001 {
        return d;
    }
    let h = 3.0 * texel.x;
    let inner = edge - delta * (h / r);
    let q = (0.5 - textureSampleLevel(atlas, atlas_sampler, sprite_uv(inner), 0, 0.0).a) * span;
    let projection = clamp((d*d - q*q + h*h) / (2.0*h), 0.0, max(d, 0.0));
    return sqrt(d*d + r*(r + 2.0*projection));
}

// Font_Tooltip uses equal face dilation and outline width, so the
// inner edge stays at distance zero. The underlay has its own softness.
fn tooltip_color(offset: vec2<f32>) -> vec4<f32> {
    let scale = item.settings.z;
    let span = 1.41421356 * scale;
    let ratio_a = 40.0 / 41.0;
    let ratio_c = 30.0 / 41.0;
    let d = tooltip_distance(offset);
    let width = 0.2 * ratio_a * scale;
    let face = 1.0 - saturate(0.5 + d * 0.70710678) * sqrt(min(1.0, width));
    let outline = saturate(0.5 + width - d * 0.70710678);
    // Colorful backdrops use Font_Outline. Its 25% edge and hard,
    // offset 75% underlay differ from the opaque tooltip material.
    if item.glyphs[1].x == 1u {
        let shifted = tooltip_distance(offset - vec2<f32>(0.0, 0.075 * ratio_c * span));
        let shadow = 0.75 * saturate(0.5 + 0.1 * ratio_a * scale - shifted * 0.70710678);
        let edge_alpha = mix(0.25, 1.0, face) * outline;
        let coverage = edge_alpha + (1.0 - edge_alpha) * shadow;
        let color = item.color.rgb * (face * outline / max(coverage, 0.00001));
        return vec4<f32>(color, item.color.a * coverage);
    }
    let shift = vec2<f32>(0.0, 0.05 * ratio_c * span);
    let shadow_d = tooltip_distance(offset - shift);
    let bias = (0.1 * ratio_a + 0.05 * ratio_c) * scale;
    let shadow = saturate(0.5 + (bias - shadow_d * 0.70710678) / (1.0 + 0.7 * ratio_c * scale));
    let coverage = outline + (1.0 - outline) * shadow;
    // The overlay pipeline expects straight alpha and blends in linear light.
    let color = item.color.rgb * (face * outline / max(coverage, 0.00001));
    return vec4<f32>(color, item.color.a * coverage);
}

@fragment
fn fs_main(input: Vertex) -> @location(0) vec4<f32> {
    item = unpack(Words(input.a, input.b, input.c, input.d, input.e, input.f, input.g, input.h));
    // Material flags are now per-instance. Evaluate derivatives before
    // branching, including at the boundary between two portrait materials.
    let dx = dpdx(input.uv);
    let dy = dpdy(input.uv);
    let pixel = input.position;
    if item.settings.w == -3.0 || item.settings.w == -8.0 {
        var rgb = item.color.rgb;
        // Rigid equipment uses sheet pixels. Legacy solid attachments use (0,0).
        if (item.glyphs[3].w & 0x80000000u) != 0u {
            let held = inspect_sample(input.uv, dx, dy);
            if !held.known || held.clipped { discard; }
            rgb = held.rgba.rgb;
        } else if item.settings.z < 0.0 && (input.uv.y >= 512.0 || item.settings.w == -8.0) {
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
        return vec4<f32>(rgb*input.illumination,1.0);
    }
    let offset_px = pixel.xy - item.rect.xy;
    if item.settings.w == -6.0 {
        // The right side of the atlas contains the icon pages, followed by
        // a directory of 16-bit block indices in linear alpha and 8x8 tiles.
        let size = item.glyphs[1].xy;
        let xy = min(vec2<u32>(max(offset_px / item.rect.zw, vec2<f32>(0.0)) * vec2<f32>(size)), size - vec2<u32>(1u));
        let base = item.glyphs[0];
        let id = base.x + (xy.y / 8u) * ((size.x + 7u) / 8u) + xy.x / 8u;
        let loc = vec2<i32>(i32(512u + 2u * (id % 256u)), i32(base.y + id / 256u));
        let lo = u32(round(textureLoad(atlas, loc, 0, 0).a * 255.0));
        let hi = u32(round(textureLoad(atlas, loc + vec2<i32>(1, 0), 0, 0).a * 255.0));
        let block = lo + 256u * hi;
        let pix = vec2<u32>(512u + (block % 64u) * 8u, base.z + (block / 64u) * 8u) + xy % vec2<u32>(8u);
        return textureLoad(atlas, vec2<i32>(pix), 0, 0) * item.color;
    }
    // Signed distance in alpha (linear even on the sRGB atlas). The host
    // supplies the screen-space gradient and optional shadow expansion.
    if item.settings.w == -5.0 {
        return tooltip_color(offset_px);
    }
    if item.settings.w == -4.0 {
        let skew = bitcast<f32>(item.glyphs[1].y) * (offset_px.y / item.rect.w);
        let sample_px = vec2<f32>(offset_px.x - skew, offset_px.y);
        let distance = textureSampleLevel(atlas, atlas_sampler, sprite_uv(sample_px), 0, 0.0).a;
        let edge = distance - 0.5 + bitcast<f32>(item.glyphs[1].x);
        let opacity = clamp(edge * item.settings.z + 0.5, 0.0, 1.0);
        return vec4<f32>(item.color.rgb, item.color.a * opacity);
    }
    if item.settings.w == -1.0 || item.settings.w == -2.0 || item.settings.w == -7.0 {
        let uv = sprite_uv(offset_px);
        // ItemTool icons use point sampling. Leave existing artwork filtered.
        if bitcast<f32>(item.glyphs[0].x) >= 1.0 || item.settings.w == -7.0 {
            let pos = vec2<i32>(uv * vec2<f32>(textureDimensions(atlas, 0)));
            return textureLoad(atlas, pos, 0, 0) * item.color;
        }
        let texel = textureSampleLevel(atlas, atlas_sampler, uv, 0, 0.0);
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
