// Optional static material stream for characters carrying an authored item.
// The image holds four 640x256 pages. The last 256 columns of each page
// are quadrants of a single sRGB 512x512 sheet shared by all outfits.
struct Push {
    mvp: mat4x4<f32>,
    light: vec4<f32>,
}
var<push_constant> push: Push;
@group(0) @binding(0) var colour: texture_2d_array<f32>;
@group(0) @binding(1) var colour_sampler: sampler;

struct Table {
    guard: array<vec4<u32>,4>,
    header: vec4<u32>,
    rows: array<vec4<u32>>,
}
@group(1) @binding(0) var<storage, read> table: Table;

fn item_texel(sheet: texture_2d_array<f32>, xy: vec2<i32>) -> vec4<f32> {
    let page = xy / vec2<i32>(256);
    return textureLoad(sheet, vec2<i32>(384, 0) + xy - page*256, page.x+2*page.y, 0);
}

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_position: vec3<f32>,
    @location(2) @interpolate(flat) layer: u32,
    @location(3) @interpolate(flat) material: u32,
    @location(4) color: vec4<f32>,
    @location(5) normal: vec3<f32>,
}

@vertex
fn vs_main(v: HeldVertexInput, @location(4) normal: vec4<f32>, @builtin(instance_index) layer: u32) -> Out {
    let item = held_vertex(v, push.mvp);
    return Out(item.clip, item.uv_px, item.local_position, layer, item.material, item.color, normal.xyz);
}

fn outfit(uv0: vec2<f32>, selection: u32) -> vec4<f32> {
    let origin = vec2<f32>(f32((selection >> 7u) & 127u), f32((selection >> 14u) & 127u));
    let local = uv0 * 128.0 - origin;
    var at = uv0 * 128.0;
    var layer = selection & 3u;
    if uv0.x >= 2.0 {
        let p = uv0 - vec2<f32>(2.0,0.0);
        let page = floor(p / 256.0);
        layer = u32(page.x + page.y * 2.0);
        at = vec2<f32>(128.0,0.0) + p - page * 256.0;
    } else if all(local >= vec2<f32>(0.0)) && all(local < vec2<f32>(16.0)) {
        let face = (selection >> 2u) & 31u;
        at = vec2<f32>(f32(face % 8u), f32(face / 8u) + 8.0) * 16.0 + local;
    }
    return textureSampleLevel(colour, colour_sampler, at / vec2<f32>(640.0,256.0), i32(layer), 0.0);
}

@fragment
fn fs_main(in: Out) -> @location(0) vec4<f32> {
    let dx = dpdx(in.uv);
    let dy = dpdy(in.uv);
    let plane = cross(dpdy(in.local_position), dpdx(in.local_position));
    // Atlas-backed equipment shares the body material but has zero normals.
    let skinned = in.material == 0xffffffffu && dot(in.normal,in.normal) > 1e-8;
    let face = select(plane, in.normal, skinned);
    var albedo: vec3<f32>;
    if in.material == 0xffffffffu {
        let base = outfit(in.uv, in.layer);
        if base.a < 0.5 { discard; }
        albedo = base.rgb;
    } else {
        let start = 3u * in.material;
        let info = table.rows[start+2u];
        let mat = HeldMaterial(table.rows[start], bitcast<vec4<f32>>(table.rows[start+1u]),
                               info.x, info.y, bitcast<f32>(info.z), info.w);
        let directory = table.header.x * 3u;
        let mip = held_mip_index(table.rows[directory+in.material], dx, dy);
        let s = held_sample_level(colour, mat, table.rows[directory+mip], in.uv, in.color, true);
        if !s.known || s.clipped { discard; }
        albedo = s.rgba.rgb;
    }
    let len2 = dot(face, face);
    var direct = 0.0;
    if len2 >= 1.1754944e-38 && len2 <= 3.4028234e38 {
        direct = max(dot(face * inverseSqrt(len2), push.light.xyz), 0.0);
    }
    let ambient = push.light.w;
    return vec4<f32>(albedo * (ambient + (1.0 - ambient) * direct), 1.0);
}
