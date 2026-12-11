// GPU-010: test-only numeric BRDF1 compute probe, not a scene material shader.
// Formulas adapted from Unity 2022.3.62f3 built-in shaders (MIT).
// Copyright (c) 2016 Unity Technologies. Full notice retained at
// docs/agents/agent-3/gpu008/UNITY-BUILTIN-SHADERS-LICENSE.txt.
// Exact sources/branches: docs/agents/agent-3/gpu009/SOURCE_MANIFEST.md.
// Wire layout: docs/contracts/BRDF_PROBE_V1.md (root VERSION1 codec).

struct ProbeHeader {
    count: u32,
    version: u32,
    reserved0: u32,
    reserved1: u32,
}

// Seven aligned vec4<f32>: 112-byte input stride, no prefixed header.
struct ProbeInput {
    normal: vec4<f32>,
    light_direction: vec4<f32>,
    view_direction: vec4<f32>,
    albedo: vec4<f32>,
    specular_smoothness: vec4<f32>,
    light_rgb: vec4<f32>,
    indirect_diffuse: vec4<f32>,
}

// Twenty aligned vec4<f32>: 320-byte stride. Every inactive lane is +0 bits.
struct ProbeOutput {
    fields: array<vec4<f32>, 20>,
}

var<push_constant> header: ProbeHeader;
@group(0) @binding(0) var<storage, read> inputs: array<ProbeInput>;
@group(0) @binding(1) var<storage, read_write> outputs: array<ProbeOutput>;

// Preserve the two independent source decimal literals (UnityCG.cginc:6,9).
// Both are explicitly rounded to f32; there is no f16 extension or arithmetic.
const SOURCE_PI: f32 = 3.14159265359;
const SOURCE_INV_PI: f32 = 0.31830988618;

fn pow5(x: f32) -> f32 {
    return x*x * x*x * x;
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let index = invocation.x;
    // Must precede all storage access: batches 1/28 leave the tail untouched.
    if index >= header.count {
        return;
    }
    // The host root codec performs full validation. These checks only prevent
    // executing a different/oversized protocol through this fixed ABI shader.
    if header.version != 1u || header.reserved0 != 0u || header.reserved1 != 0u || header.count > 64u {
        return;
    }
    let input = inputs[index];
    // Inputs have already passed f64 policy and f32 quantization on the host.
    // Do not renormalize them or infer scene/source texture conventions here.
    let normal = input.normal.xyz;
    let light_direction = input.light_direction.xyz;
    let view_direction = input.view_direction.xyz;
    let albedo = input.albedo.xyz;
    let specular = input.specular_smoothness.xyz;
    let smoothness = input.specular_smoothness.w;
    let light_rgb = input.light_rgb.xyz;
    let indirect_diffuse = input.indirect_diffuse.xyz;

    // SpecularSetup + default high-target monochrome energy conservation.
    let strength = max(max(specular.r, specular.g), specular.b);
    let one_minus_reflectivity = 1.0 - strength;
    let diffuse_color = albedo * one_minus_reflectivity;

    // UnityStandardBRDF.cginc:211-214,240: preserve multiply-by-rsqrt.
    // Near-opposite L/V can produce non-unit H; exact opposite produces H=0.
    let half_sum = light_direction + view_direction;
    let half_direction = half_sum * inverseSqrt(max(0.001, dot(half_sum, half_sum)));
    let nv = abs(dot(normal, view_direction));
    let nl = clamp(dot(normal, light_direction), 0.0, 1.0);
    let nh = clamp(dot(normal, half_direction), 0.0, 1.0);
    let lh = clamp(dot(light_direction, half_direction), 0.0, 1.0);

    let perceptual_roughness = 1.0 - smoothness;
    let academic_roughness = perceptual_roughness * perceptual_roughness;
    let roughness = max(academic_roughness, 0.002);

    // DisneyDiffuse:99-106,269. Zero specular does not replace this by Lambert.
    let fd90 = 0.5 + 2.0 * lh * lh * perceptual_roughness;
    let light_scatter = 1.0 + (fd90 - 1.0) * pow5(1.0 - nl);
    let view_scatter = 1.0 + (fd90 - 1.0) * pow5(1.0 - nv);
    let disney_diffuse = light_scatter * view_scatter;
    let diffuse_term = disney_diffuse * nl;

    // Active SmithJoint approximation (#else), non-Switch epsilon:149-158.
    let lambda_v = nl * (nv * (1.0 - roughness) + roughness);
    let lambda_l = nv * (nl * (1.0 - roughness) + roughness);
    let visibility = 0.5 / (lambda_v + lambda_l + 1e-5);
    // GGXTerm:163-168. Retain the source cancellation-sensitive expression;
    // do not rewrite it as a different algebraic form or remove its epsilon.
    let a2 = roughness * roughness;
    let d = (nh * a2 - nh) * nh + 1.0;
    let distribution = SOURCE_INV_PI * a2 / (d * d + 1e-7);

    // BRDF1 linear/highlightsON:287-308; no gamma sqrt or output saturation.
    var specular_term = visibility * distribution * SOURCE_PI;
    specular_term = max(0.0, specular_term * nl);
    specular_term *= select(0.0, 1.0, any(specular != vec3<f32>(0.0)));
    // FresnelTerm:81-85, with L.H as its cosine (not N.V).
    let fresnel = specular + (vec3<f32>(1.0) - specular) * pow5(1.0 - lh);

    let direct_diffuse = diffuse_color * light_rgb * diffuse_term;
    let direct_specular = specular_term * light_rgb * fresnel;
    let indirect = diffuse_color * indirect_diffuse;
    // BRDF1:311-315 grouping. Indirect specular is explicitly zero in this
    // controlled scenario; it is not inferred from null textures or keywords.
    let rgb = diffuse_color * (indirect_diffuse + light_rgb * diffuse_term) + direct_specular;

    // Root Trace declaration order. Scalars occupy x; vectors xyz. Explicitly
    // write all padding as positive zero, including vector w and scalar yzw.
    var trace: ProbeOutput;
    trace.fields[0] = vec4<f32>(half_direction, 0.0);
    trace.fields[1] = vec4<f32>(one_minus_reflectivity, 0.0, 0.0, 0.0);
    trace.fields[2] = vec4<f32>(diffuse_color, 0.0);
    trace.fields[3] = vec4<f32>(perceptual_roughness, 0.0, 0.0, 0.0);
    trace.fields[4] = vec4<f32>(roughness, 0.0, 0.0, 0.0);
    trace.fields[5] = vec4<f32>(nv, 0.0, 0.0, 0.0);
    trace.fields[6] = vec4<f32>(nl, 0.0, 0.0, 0.0);
    trace.fields[7] = vec4<f32>(nh, 0.0, 0.0, 0.0);
    trace.fields[8] = vec4<f32>(lh, 0.0, 0.0, 0.0);
    trace.fields[9] = vec4<f32>(disney_diffuse, 0.0, 0.0, 0.0);
    trace.fields[10] = vec4<f32>(diffuse_term, 0.0, 0.0, 0.0);
    trace.fields[11] = vec4<f32>(visibility, 0.0, 0.0, 0.0);
    trace.fields[12] = vec4<f32>(distribution, 0.0, 0.0, 0.0);
    trace.fields[13] = vec4<f32>(fresnel, 0.0);
    trace.fields[14] = vec4<f32>(specular_term, 0.0, 0.0, 0.0);
    trace.fields[15] = vec4<f32>(direct_diffuse, 0.0);
    trace.fields[16] = vec4<f32>(direct_specular, 0.0);
    trace.fields[17] = vec4<f32>(indirect, 0.0);
    trace.fields[18] = vec4<f32>(rgb, 0.0);
    trace.fields[19] = vec4<f32>(1.0, 0.0, 0.0, 0.0);
    outputs[index] = trace;
}
