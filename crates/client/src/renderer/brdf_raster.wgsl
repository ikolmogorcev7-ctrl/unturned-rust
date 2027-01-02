// GPU-011: controlled offscreen raster calibration, not a scene material shader.
// BRDF arithmetic is supplied once by brdf_shared.wgsl, also used by compute.
// Coordinates: NativeWorld; Naga's default SPIR-V options flip clip Y once.
// Host uses a positive-height viewport. No additional shader Y/Z reflection.

// 160 bytes: column-major matrix, then six aligned vec4<f32> values.
struct RasterUniforms {
    view_projection: mat4x4<f32>,
    eye: vec4<f32>,
    albedo: vec4<f32>,
    specular_smoothness: vec4<f32>,
    light_direction: vec4<f32>,
    light_rgb: vec4<f32>,
    indirect_diffuse: vec4<f32>,
}

// Four diagnostic passes reuse the same RGBA32_SFLOAT attachment.
struct RasterPass {
    mode: u32,
    reserved0: u32,
    reserved1: u32,
    reserved2: u32,
}

@group(0) @binding(0) var<uniform> uniforms: RasterUniforms;
var<push_constant> diagnostic: RasterPass;

struct RasterVertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

struct RasterVarying {
    @builtin(position) clip: vec4<f32>,
    @location(0) @interpolate(perspective, center) world_position: vec3<f32>,
    @location(1) @interpolate(perspective, center) authored_normal: vec3<f32>,
}

@vertex
fn vs_main(vertex: RasterVertex) -> RasterVarying {
    var output: RasterVarying;
    output.clip = uniforms.view_projection * vec4<f32>(vertex.position, 1.0);
    output.world_position = vertex.position;
    output.authored_normal = vertex.normal;
    return output;
}

@fragment
fn fs_main(fragment: RasterVarying) -> @location(0) vec4<f32> {
    // Both vectors are normalized AFTER perspective-correct interpolation.
    // Positive fixtures reject singular N, V and half-vectors on the host.
    let unit_normal = normalize(fragment.authored_normal);
    let unit_view = normalize(uniforms.eye.xyz - fragment.world_position);
    if diagnostic.mode == 1u {
        return vec4<f32>(fragment.world_position, 1.0);
    }
    if diagnostic.mode == 2u {
        return vec4<f32>(unit_normal, 1.0);
    }
    if diagnostic.mode == 3u {
        return vec4<f32>(unit_view, 1.0);
    }

    var input: ProbeInput;
    input.normal = vec4<f32>(unit_normal, 0.0);
    input.light_direction = uniforms.light_direction;
    input.view_direction = vec4<f32>(unit_view, 0.0);
    input.albedo = uniforms.albedo;
    input.specular_smoothness = uniforms.specular_smoothness;
    input.light_rgb = uniforms.light_rgb;
    input.indirect_diffuse = uniforms.indirect_diffuse;
    let trace = evaluate_brdf(input);
    // Source linear HDR RGB is preserved, including values above one.
    // Explicit opaque alpha does not depend on material alpha or discard.
    return vec4<f32>(trace.fields[18].xyz, 1.0);
}
