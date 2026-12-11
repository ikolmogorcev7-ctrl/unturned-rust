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

var<push_constant> header: ProbeHeader;
@group(0) @binding(0) var<storage, read> inputs: array<ProbeInput>;
@group(0) @binding(1) var<storage, read_write> outputs: array<ProbeOutput>;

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
    outputs[index] = evaluate_brdf(input);
}
