// Append a fragment entry point with its own bindings. Bind the matching
// read-only array<HeldMaterial> and use a flat, validated material index.
struct HeldMaterial {
    rect: vec4<u32>,
    color: vec4<f32>,
    flags: u32,
    mode: u32,
    cutoff: f32,
    family: u32,
}

const HELD_TEXTURED: u32 = 1u;
const HELD_SRGB: u32 = 2u;
const HELD_BILINEAR: u32 = 4u;
const HELD_CLAMP_U: u32 = 8u;
const HELD_CLAMP_V: u32 = 16u;
// Bit 32 records mip import intent. Only the base level exists on this sheet.

struct HeldSample {
    // Surface alpha before rejection, not the opaque pass output alpha.
    rgba: vec4<f32>,
    // Preserved separately. Standard's base color does not use COLOR.
    vertex_color: vec4<f32>,
    known: bool,
    clipped: bool,
}

fn held_decode(rgb: vec3<f32>) -> vec3<f32> {
    let high = pow((rgb + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, rgb / 12.92, rgb <= vec3<f32>(0.04045));
}

fn held_fetch(sheet: texture_2d<f32>, m: HeldMaterial, p: vec2<i32>, decode: bool) -> vec4<f32> {
    let size = vec2<i32>(m.rect.zw);
    let bounded = clamp(p, vec2<i32>(0), size - vec2<i32>(1));
    let rem = p % size;
    let repeated = select(rem, rem + size, rem < vec2<i32>(0));
    let axes = vec2<bool>((m.flags & HELD_CLAMP_U) != 0u, (m.flags & HELD_CLAMP_V) != 0u);
    let xy = vec2<i32>(m.rect.xy) + select(repeated, bounded, axes);
    let texel = textureLoad(sheet, xy, 0);
    if decode {
        return vec4<f32>(held_decode(texel.rgb), texel.a);
    }
    return texel;
}

// Pixel coordinates are local, unwrapped, and perspective-interpolated.
// The host verifies positive extents and that every region fits the sheet.
fn held_level_zero(sheet: texture_2d<f32>, m: HeldMaterial, uv_px: vec2<f32>, srgb_view: bool) -> vec4<f32> {
    if (m.flags & HELD_TEXTURED) == 0u {
        return vec4<f32>(1.0);
    }
    let decode = !srgb_view && (m.flags & HELD_SRGB) != 0u;
    if (m.flags & HELD_BILINEAR) == 0u {
        return held_fetch(sheet, m, vec2<i32>(floor(uv_px)), decode);
    }
    let centered = uv_px - vec2<f32>(0.5);
    let base = vec2<i32>(floor(centered));
    let f = fract(centered);
    let a = held_fetch(sheet, m, base, decode);
    let b = held_fetch(sheet, m, base + vec2<i32>(1, 0), decode);
    let c = held_fetch(sheet, m, base + vec2<i32>(0, 1), decode);
    let d = held_fetch(sheet, m, base + vec2<i32>(1, 1), decode);
    return mix(mix(a, b, f.x), mix(c, d, f.x), f.y);
}

// A true srgb_view means the image view already linearizes RGB per fetch.
// Pass a linear uniform color. Route unknown families separately on the host.
// Their raw inputs remain available for inspection without inferring coverage.
fn held_sample(sheet: texture_2d<f32>, m: HeldMaterial, uv_px: vec2<f32>,
               vertex_color: vec4<f32>, srgb_view: bool) -> HeldSample {
    let rgba = held_level_zero(sheet, m, uv_px, srgb_view) * m.color;
    let decal = m.family == 0x802du && m.mode == 1u && (m.flags & HELD_TEXTURED) != 0u;
    let known = m.family == 45u || m.family == 46u || decal;
    return HeldSample(rgba, vertex_color, known, known && m.mode == 1u && rgba.a < m.cutoff);
}
