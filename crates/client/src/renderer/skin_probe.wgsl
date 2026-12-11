// GPU-012 synthetic native position skinning; test-only, not a game pipeline.
// Private VERSION1 ABI: separate readonly header16, palette64, vertex48,
// output16 with fixed capacity1024. No push constants or optional f16/f64.
struct SkinHeader {
    version: u32,
    vertex_count: u32,
    palette_count: u32,
    reserved: u32,
}
struct SkinVertex {
    position: vec4<f32>,
    indices: vec4<u32>,
    weights: vec4<f32>,
}
@group(0) @binding(0) var<storage, read> header: SkinHeader;
@group(0) @binding(1) var<storage, read> palette: array<mat4x4<f32>>;
@group(0) @binding(2) var<storage, read> vertices: array<SkinVertex>;
@group(0) @binding(3) var<storage, read_write> output: array<vec4<f32>>;

@compute @workgroup_size(64, 1, 1)
fn cs_main(@builtin(global_invocation_id) invocation: vec3<u32>) {
    // Host rejects malformed inputs before any Vulkan allocation. These guards
    // additionally ensure no vertex or output access for an inactive invocation.
    if header.version != 1u || header.reserved != 0u ||
       header.vertex_count == 0u || header.vertex_count > 1024u ||
       header.palette_count == 0u || header.palette_count > 256u {
        return;
    }
    let index = invocation.x;
    if index >= header.vertex_count {
        return;
    }
    let vertex = vertices[index];
    // Wire position.w is padding+0, NOT homogeneous W. The geometric W is one.
    let geometric = vec4<f32>(vertex.position.xyz, 1.0);
    var result = vec3<f32>(0.0);
    for (var lane = 0u; lane < 4u; lane = lane + 1u) {
        let weight = vertex.weights[lane];
        // Includes authored -0. This branch is BEFORE index lookup/palette load.
        // A zero-weight index65535 is valid; eager select would not guard a load.
        if weight == 0.0 {
            continue;
        }
        let matrix = palette[vertex.indices[lane]];
        // Frozen left-associated affine products/sums, with permitted f32 FMA
        // contraction. Four influence lanes accumulate in their original order.
        let transformed = ((matrix[0].xyz * geometric.x + matrix[1].xyz * geometric.y)
            + matrix[2].xyz * geometric.z) + matrix[3].xyz * geometric.w;
        result = result + transformed * weight;
    }
    // No divide, clamp, weight normalization, basis reflection or normal matrix.
    output[index] = vec4<f32>(result, 0.0);
}
