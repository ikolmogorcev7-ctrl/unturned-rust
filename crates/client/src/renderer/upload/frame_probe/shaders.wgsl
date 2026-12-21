// One 4x4 pixel cell per instance. Pixel-aligned edges never cross sample centers.
struct Packet { first: u32, frame: u32, dense: u32, columns: u32 }
var<push_constant> packet: Packet;

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) rgb: vec3<u32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> Varyings {
    let id = packet.first + index;
    let cell = vec2<u32>(id % packet.columns, id / packet.columns);
    let code = id ^ packet.frame;
    let axes = select(vec2<u32>(1, 2), vec2<u32>(2, 1), (code & 1u) != 0u);
    let extent = axes + vec2<u32>(2u * packet.dense);
    let anchor = vec2<u32>((code >> 1u) & 1u, (cell.y ^ packet.frame) & 1u);
    let corner = vec2<u32>(vertex & 1u, vertex >> 1u);
    let pixel = cell * 4u + anchor * (vec2<u32>(4) - extent) + corner * extent;
    // Naga applies the Vulkan Y flip. A positive viewport starts at top left.
    var result: Varyings;
    result.position = vec4<f32>(vec2<f32>(pixel) * vec2<f32>(2.0/256.0, -2.0/128.0)
                                + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    result.rgb = vec3<u32>(id & 255u, 1u + (id >> 8u) + packet.dense * 16u, packet.frame);
    return result;
}

@fragment
fn fs_main(v: Varyings) -> @location(0) vec4<f32> {
    return vec4<f32>(vec3<f32>(v.rgb) / 255.0, 1.0);
}
