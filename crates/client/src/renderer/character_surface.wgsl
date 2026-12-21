// The position stream is deformed each frame. UV0 stays in bind vertex order.
struct Push {
    mvp: mat4x4<f32>,
    reserved_tint: vec4<f32>,
}
var<push_constant> push: Push;
@group(0) @binding(0) var colour: texture_2d_array<f32>;
@group(0) @binding(1) var colour_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(2) @interpolate(flat) layer: u32,
}

@vertex
fn vs_main(@location(0) position: vec3<f32>, @location(1) uv: vec2<f32>,
           @builtin(instance_index) layer: u32) -> VertexOut {
    return VertexOut(push.mvp * vec4<f32>(position, 1.0), uv, layer);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    // The single selected sRGB layer decodes to linear RGB during sampling.
    var uv = in.uv;
    var layer = in.layer;
    // Outfit pages have a body tile above a shared face bank and swatches.
    if (layer & 0x1000000u) != 0u {
        let face_id = (layer >> 2u) & 31u;
        let origin = vec2<f32>(f32((layer >> 7u) & 127u),f32((layer >> 14u) & 127u));
        let local = uv * 128.0 - origin;
        uv.y *= 0.5;
        if all(local >= vec2<f32>(0.0)) && all(local < vec2<f32>(16.0)) {
            let tile = vec2<f32>(f32(face_id % 8u), f32(face_id / 8u) + 8.0);
            uv = (tile * 16.0 + local) / vec2<f32>(128.0,256.0);
        }
        layer &= 3u;
        let width = f32(textureDimensions(colour, 0).x);
        if in.uv.x >= 2.0 && width == 384.0 {
            let at = in.uv - vec2<f32>(2.0,0.0);
            let page = floor(at / 256.0);
            layer = u32(page.x + page.y * 2.0);
            uv = (vec2<f32>(128.0,0.0) + at - page * 256.0) / vec2<f32>(width,256.0);
        } else {
            uv.x *= 128.0 / width;
        }
    }
    let texel = textureSampleLevel(colour, colour_sampler, uv, i32(layer), 0.0);
    if texel.a < 0.5 { discard; }
    return vec4<f32>(texel.rgb, 1.0);
}
