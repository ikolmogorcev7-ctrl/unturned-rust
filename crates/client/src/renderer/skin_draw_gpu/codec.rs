//! GPU-013 private draw wire validation. Skin validation is delegated unchanged
//! to the accepted GPU-012 codec through a thin parent wrapper. No skin formula.

use super::super::skin_probe_gpu;
use native_engine::rig::Affine;

pub(super) const WIDTH: u32 = 64;
pub(super) const HEIGHT: u32 = 64;
pub(super) const MAX_SCENES: usize = 4;
pub(super) const MAX_VERTICES: usize = 1024;
pub(super) const MAX_TRIANGLES: usize = 2048;
pub(super) const STATIC_STRIDE: usize = 32;
pub(super) const UNIFORM_BYTES: usize = 128;
pub(super) const MODE_BYTES: usize = 16;
pub(super) const PASSES: usize = 3;
pub(super) const FRAMES: usize = 4;
pub(super) const POSITION_CAPACITY_BYTES: usize = 1024 * 16;
pub(super) const IMAGE_BYTES: usize = 64 * 64 * 16;
pub(super) const MAX_READBACK_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(super) struct FrameInput {
    pub header: Vec<u8>,
    pub palette: Vec<u8>,
    pub vertices: Vec<u8>,
}

/// Encoded private test wire, not a second numeric fixture or a runtime cache.
#[derive(Clone, Debug)]
pub(super) struct DrawScene {
    pub name: String,
    pub frames: [FrameInput; 2],
    pub static_attrs: Vec<u8>,
    pub indices: Vec<u8>,
    pub uniform: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Attribute {
    pub uv: [f32; 2],
    pub color: [f32; 3],
}

#[derive(Clone, Debug)]
pub(super) struct ValidatedScene {
    pub vertex_count: usize,
    pub palette_count: usize,
    pub triangle_count: usize,
    pub attrs: Vec<Attribute>,
    pub indices: Vec<u32>,
    pub renderer_world: [f32; 16],
    pub view_projection: [f32; 16],
}

#[derive(Clone, Debug, serde::Serialize)]
pub(super) struct PlanBytes {
    pub scene_count: usize,
    pub frame_count: usize,
    pub draw_count: usize,
    pub raster_bytes: usize,
    pub position_bytes: usize,
    pub total_readback_bytes: usize,
    pub static_payload_bytes: usize,
    pub index_payload_bytes: usize,
    pub uniform_payload_bytes: usize,
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
fn scalar(bytes: &[u8], offset: usize) -> f32 {
    f32::from_bits(word(bytes, offset))
}
pub(super) fn checked_bytes(count: usize, stride: usize) -> Result<usize, String> {
    count
        .checked_mul(stride)
        .ok_or_else(|| "draw byte product overflow".into())
}

pub(super) fn encode_static(attrs: &[Attribute]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(attrs.len().saturating_mul(STATIC_STRIDE));
    for attr in attrs {
        for value in attr.uv {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        for value in attr.color {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&0u32.to_le_bytes());
    }
    bytes
}
pub(super) fn encode_indices(indices: &[u32]) -> Vec<u8> {
    indices
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}
pub(super) fn encode_uniform(renderer: [f32; 16], vp: [f32; 16]) -> Vec<u8> {
    renderer
        .into_iter()
        .chain(vp)
        .flat_map(f32::to_le_bytes)
        .collect()
}
pub(super) fn mode_bytes(mode: u32) -> Result<[u8; MODE_BYTES], String> {
    if mode >= PASSES as u32 {
        return Err("draw diagnostic mode outside0..2".into());
    }
    let mut bytes = [0u8; MODE_BYTES];
    bytes[..4].copy_from_slice(&mode.to_le_bytes());
    Ok(bytes)
}
pub(super) fn validate_mode(bytes: &[u8]) -> Result<u32, String> {
    if bytes.len() != MODE_BYTES {
        return Err("draw mode exact16byte length".into());
    }
    let mode = word(bytes, 0);
    if mode >= PASSES as u32 || bytes[4..].iter().any(|&v| v != 0) {
        return Err("draw mode/reserved words".into());
    }
    Ok(mode)
}

fn matrices(bytes: &[u8]) -> Result<([f32; 16], [f32; 16]), String> {
    if bytes.len() != UNIFORM_BYTES {
        return Err("graphics uniform exact128byte length".into());
    }
    let renderer = std::array::from_fn(|i| scalar(bytes, i * 4));
    let vp = std::array::from_fn(|i| scalar(bytes, 64 + i * 4));
    // Domain is applied to transmitted f32, including the affine row. Signed
    // matrix zero is accepted exactly as by the native Affine API.
    for (index, value) in renderer.iter().copied().enumerate() {
        let maximum = if index / 4 == 3 { 8.0 } else { 4.0 };
        if !value.is_finite()
            || (value != 0.0
                && (!value.is_normal() || value.abs() < 2.0f32.powi(-16) || value.abs() > maximum))
        {
            return Err("renderer matrix draw domain".into());
        }
    }
    Affine::from_cols(renderer).map_err(|e| format!("native renderer Affine policy: {e}"))?;
    for value in vp {
        if !value.is_finite()
            || (value != 0.0
                && (!value.is_normal() || value.abs() < 2.0f32.powi(-16) || value.abs() > 8.0))
        {
            return Err("VP matrix draw domain".into());
        }
    }
    Ok((renderer, vp))
}

pub(super) fn validate_scene(scene: &DrawScene) -> Result<ValidatedScene, String> {
    if scene.name.is_empty() || scene.name.len() > 128 {
        return Err("draw scene name limit".into());
    }
    if scene.width != WIDTH || scene.height != HEIGHT {
        return Err("draw extent must be64x64".into());
    }
    for frame in &scene.frames {
        skin_probe_gpu::draw_validate(&frame.header, &frame.palette, &frame.vertices)?;
    }
    let first = &scene.frames[0];
    let second = &scene.frames[1];
    if first.header != second.header
        || first.vertices != second.vertices
        || first.palette.len() != second.palette.len()
    {
        return Err(
            "A/B must preserve header/source positions/weights/indices and palette counts".into(),
        );
    }
    if first.palette == second.palette {
        return Err(
            "A/B palettes must differ; geometric discrimination is checked by the oracle".into(),
        );
    }
    let vertex_count = word(&first.header, 4) as usize;
    let palette_count = word(&first.header, 8) as usize;
    if !(3..=MAX_VERTICES).contains(&vertex_count) {
        return Err("draw vertex count outside3..1024".into());
    }
    if scene.static_attrs.len() != checked_bytes(vertex_count, STATIC_STRIDE)? {
        return Err("draw static/source exact count/stride mismatch".into());
    }
    if scene.indices.is_empty() || !scene.indices.len().is_multiple_of(12) {
        return Err("indexed triangles exact u32x3 length".into());
    }
    let triangle_count = scene.indices.len() / 12;
    if triangle_count > MAX_TRIANGLES {
        return Err("draw triangle count exceeds2048".into());
    }
    for bytes in scene.static_attrs.as_chunks::<STATIC_STRIDE>().0 {
        if [8, 12, 28]
            .into_iter()
            .any(|offset| word(bytes, offset) != 0)
        {
            return Err("static padding must be canonical+0".into());
        }
        for offset in [0, 4] {
            let value = scalar(bytes, offset);
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                return Err("static UV finite[0,1]".into());
            }
        }
        for offset in [16, 20, 24] {
            let value = scalar(bytes, offset);
            if !value.is_finite() || !(0.0..=2.0).contains(&value) {
                return Err("static linear RGB finite[0,2]".into());
            }
        }
    }
    for bytes in scene.indices.as_chunks::<4>().0 {
        if word(bytes, 0) as usize >= vertex_count {
            return Err("draw index outside vertex count".into());
        }
    }
    let (renderer_world, view_projection) = matrices(&scene.uniform)?;
    // Only after every raw field is valid do we retain decoded new draw arrays.
    let attrs = scene
        .static_attrs
        .as_chunks::<STATIC_STRIDE>()
        .0
        .iter()
        .map(|bytes| Attribute {
            uv: [scalar(bytes, 0), scalar(bytes, 4)],
            color: [scalar(bytes, 16), scalar(bytes, 20), scalar(bytes, 24)],
        })
        .collect();
    let indices = scene
        .indices
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| word(bytes, 0))
        .collect();
    Ok(ValidatedScene {
        vertex_count,
        palette_count,
        triangle_count,
        attrs,
        indices,
        renderer_world,
        view_projection,
    })
}

pub(super) fn validate_plan(scenes: &[DrawScene]) -> Result<PlanBytes, String> {
    if scenes.is_empty() || scenes.len() > MAX_SCENES {
        return Err("draw plan scene limit1..4".into());
    }
    let mut names = std::collections::BTreeSet::new();
    let mut static_payload_bytes = 0usize;
    let mut index_payload_bytes = 0usize;
    for scene in scenes {
        validate_scene(scene)?;
        if !names.insert(&scene.name) {
            return Err("duplicate draw scene name".into());
        }
        static_payload_bytes = static_payload_bytes
            .checked_add(scene.static_attrs.len())
            .ok_or("static plan overflow")?;
        index_payload_bytes = index_payload_bytes
            .checked_add(scene.indices.len())
            .ok_or("index plan overflow")?;
    }
    let frame_count = checked_bytes(scenes.len(), FRAMES)?;
    let draw_count = checked_bytes(frame_count, PASSES)?;
    let raster_bytes = checked_bytes(draw_count, IMAGE_BYTES)?;
    let position_bytes = checked_bytes(frame_count, POSITION_CAPACITY_BYTES)?;
    let total_readback_bytes = raster_bytes
        .checked_add(position_bytes)
        .ok_or("draw total readback overflow")?;
    if total_readback_bytes > MAX_READBACK_BYTES {
        return Err("draw complete readback budget exceeds4MiB before Vulkan".into());
    }
    Ok(PlanBytes {
        scene_count: scenes.len(),
        frame_count,
        draw_count,
        raster_bytes,
        position_bytes,
        total_readback_bytes,
        static_payload_bytes,
        index_payload_bytes,
        uniform_payload_bytes: checked_bytes(scenes.len(), UNIFORM_BYTES)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> DrawScene {
        let identity = Affine::IDENTITY.to_cols();
        let mut moved = identity;
        moved[12] = 0.5;
        let pos = vec![[-1., -1., 0.], [1., -1., 0.], [0., 1., 0.]];
        let indices = vec![[0, 65535, 65535, 65535]; 3];
        let weights = vec![[1., 0., 0., 0.]; 3];
        let a = skin_probe_gpu::draw_pack(&[identity], &pos, &indices, &weights).unwrap();
        let b = skin_probe_gpu::draw_pack(&[moved], &pos, &indices, &weights).unwrap();
        let frame = |v: [Vec<u8>; 3]| {
            let [header, palette, vertices] = v;
            FrameInput {
                header,
                palette,
                vertices,
            }
        };
        DrawScene {
            name: "codec-only".into(),
            frames: [frame(a), frame(b)],
            width: WIDTH,
            height: HEIGHT,
            static_attrs: encode_static(
                &[Attribute {
                    uv: [0.25, 0.75],
                    color: [1.5, 0.5, 0.25],
                }; 3],
            ),
            indices: encode_indices(&[2, 0, 1]),
            uniform: encode_uniform(identity, identity),
        }
    }
    fn replace(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn draw_wire_offsets_and_full_plan_are_exact() {
        let scene = example();
        let value = validate_scene(&scene).unwrap();
        assert_eq!(
            (
                value.vertex_count,
                value.palette_count,
                value.triangle_count
            ),
            (3, 1, 1)
        );
        assert_eq!(scene.static_attrs.len(), 96);
        assert_eq!(scene.indices.len(), 12);
        assert_eq!(scene.uniform.len(), 128);
        assert_eq!(word(&scene.static_attrs, 0), 0.25f32.to_bits());
        assert_eq!(word(&scene.static_attrs, 16), 1.5f32.to_bits());
        assert_eq!(value.indices, [2, 0, 1]);
        assert_eq!(value.attrs[0].uv, [0.25, 0.75]);
        assert_eq!(value.attrs[0].color, [1.5, 0.5, 0.25]);
        assert_eq!(value.renderer_world, Affine::IDENTITY.to_cols());
        assert_eq!(value.view_projection, Affine::IDENTITY.to_cols());
        let plan = validate_plan(std::slice::from_ref(&scene)).unwrap();
        assert_eq!(plan.total_readback_bytes, 851968);
        let mut four = vec![scene; 4];
        for (i, scene) in four.iter_mut().enumerate() {
            scene.name = format!("scene{i}");
        }
        let plan = validate_plan(&four).unwrap();
        assert_eq!(plan.raster_bytes, 3145728);
        assert_eq!(plan.position_bytes, 262144);
        assert_eq!(plan.total_readback_bytes, 3407872);
        assert_eq!(
            (plan.scene_count, plan.frame_count, plan.draw_count),
            (4, 16, 48)
        );
        assert_eq!(
            (
                plan.static_payload_bytes,
                plan.index_payload_bytes,
                plan.uniform_payload_bytes
            ),
            (384, 48, 512)
        );
    }

    #[test]
    fn malformed_draw_wire_and_modes_fail_before_vulkan() {
        let source = example();
        let reject = |scene: DrawScene| assert!(validate_scene(&scene).is_err());
        for width in [0, 63, 128, u32::MAX] {
            let mut s = source.clone();
            s.width = width;
            reject(s);
        }
        let mut s = source.clone();
        s.frames[0].header.pop();
        reject(s);
        let mut s = source.clone();
        s.frames[1].palette = source.frames[0].palette.clone();
        reject(s);
        let mut s = source.clone();
        replace(&mut s.frames[1].vertices, 0, 0.5f32.to_bits());
        reject(s);
        let mut s = source.clone();
        s.static_attrs.pop();
        reject(s);
        let mut s = source.clone();
        s.static_attrs.push(0);
        reject(s);
        for padding in [8, 12, 28] {
            let mut s = source.clone();
            replace(&mut s.static_attrs, padding, (-0.0f32).to_bits());
            reject(s);
        }
        for (offset, values) in [
            (0, vec![f32::NAN, f32::INFINITY, -0.1, 1.1]),
            (16, vec![f32::NAN, f32::NEG_INFINITY, -0.1, 2.1]),
        ] {
            for value in values {
                let mut s = source.clone();
                replace(&mut s.static_attrs, offset, value.to_bits());
                reject(s);
            }
        }
        let mut s = source.clone();
        s.indices.pop();
        reject(s);
        let mut s = source.clone();
        s.indices.clear();
        reject(s);
        let mut s = source.clone();
        replace(&mut s.indices, 0, 3);
        reject(s);
        let mut s = source.clone();
        s.indices = encode_indices(&vec![0; 2049 * 3]);
        reject(s);
        let mut s = source.clone();
        s.uniform.pop();
        reject(s);
        let mut s = source.clone();
        s.uniform.push(0);
        reject(s);
        for (offset, values) in [
            (0, vec![f32::NAN, f32::INFINITY, 4.1, 2.0f32.powi(-17)]),
            (48, vec![8.1]),
            (64, vec![f32::NAN, f32::INFINITY, 8.1, 2.0f32.powi(-17)]),
        ] {
            for value in values {
                let mut s = source.clone();
                replace(&mut s.uniform, offset, value.to_bits());
                reject(s);
            }
        }
        let mut s = source.clone();
        replace(&mut s.uniform, 12, 0.25f32.to_bits());
        reject(s);
        assert!(validate_plan(&[]).is_err());
        assert!(validate_plan(&vec![source.clone(); 5]).is_err());
        assert!(validate_plan(&[source.clone(), source]).is_err());
        assert!(checked_bytes(usize::MAX, 32).is_err());
        for mode in 0..3 {
            let bytes = mode_bytes(mode).unwrap();
            assert_eq!(validate_mode(&bytes).unwrap(), mode);
        }
        assert!(mode_bytes(3).is_err());
        assert!(validate_mode(&[0; 15]).is_err());
        let mut bytes = mode_bytes(0).unwrap();
        replace(&mut bytes, 4, u32::MAX);
        assert!(validate_mode(&bytes).is_err());
    }
}
