// Instanced item batches and the single-instance focus mask share the
// complete position and texture path, including any transparent cutouts.
struct Camera {
    view_projection: mat4x4<f32>,
    light: vec4<f32>, // direction and ambient. A negative ambient selects the mask.
}
var<push_constant> camera: Camera;
@group(0) @binding(0) var textures: texture_2d_array<f32>;
@group(0) @binding(1) var texture_sampler: sampler;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) layer: i32,
    @location(3) relative_position: vec3<f32>,
    @location(4) @interpolate(flat) light: vec4<f32>,
}

@vertex
fn vs_main(
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) texture_index: f32,
    @location(4) origin: vec3<f32>,
    @location(5) rotation: vec4<f32>,
) -> VertexOut {
    let twice_cross = 2.0 * cross(rotation.xyz, position);
    let relative = position + rotation.w * twice_cross + cross(rotation.xyz, twice_cross);
    let clip = camera.view_projection * vec4<f32>(origin + relative, 1.0);
    return VertexOut(clip, color, uv, i32(texture_index), relative, camera.light);
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let face = cross(dpdy(in.relative_position), dpdx(in.relative_position));
    var color = in.color;
    if in.layer >= 0 {
        let texel = textureSampleLevel(textures, texture_sampler, in.uv, in.layer, 0.0);
        if texel.a < 0.5 { discard; }
        color *= texel.rgb;
    }
    if in.light.w < 0.0 { return vec4<f32>(1.0); }
    let size = dot(face, face);
    var direct = 0.0;
    if size >= 1.1754944e-38 && size <= 3.4028234e38 {
        direct = max(dot(face * inverseSqrt(size), in.light.xyz), 0.0);
    }
    return vec4<f32>(color * (in.light.w + (1.0 - in.light.w) * direct), 1.0);
}
