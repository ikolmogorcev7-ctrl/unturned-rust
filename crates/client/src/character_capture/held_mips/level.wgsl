// Append to GPU-053 SAMPLE_WGSL. dx_px and dy_px are the screen derivatives
// of unwrapped, local, level-zero pixel coordinates. Compute them before
// divergent control flow. This is an isotropic nearest-level policy.
fn held_mip_index(header: vec4<u32>, dx_px: vec2<f32>, dy_px: vec2<f32>) -> u32 {
    if header.y == 0u {
        return 0u;
    }
    let rho2 = max(dot(dx_px, dx_px), dot(dy_px, dy_px));
    // Squared half-level thresholds are exactly 2, 8, 32, ... .
    // Equality chooses the coarser of the two levels.
    var threshold = 2.0;
    var level = 0u;
    while level < header.y && rho2 >= threshold {
        level += 1u;
        threshold *= 4.0;
    }
    if level == 0u {
        return 0u;
    }
    return header.x + level - 1u;
}

// Pass addresses[held_mip_index(addresses[material_index], dx_px, dy_px)].
// The zero index returns a header (zero width), never an image rectangle.
fn held_sample_level(sheet: texture_2d<f32>, m: HeldMaterial, rect: vec4<u32>,
                     uv_px: vec2<f32>, vertex_color: vec4<f32>, srgb_view: bool) -> HeldSample {
    if rect.z == 0u {
        return held_sample(sheet, m, uv_px, vertex_color, srgb_view);
    }
    var selected = m;
    selected.rect = rect;
    let scale = vec2<f32>(rect.zw) / vec2<f32>(m.rect.zw);
    return held_sample(sheet, selected, uv_px * scale, vertex_color, srgb_view);
}
