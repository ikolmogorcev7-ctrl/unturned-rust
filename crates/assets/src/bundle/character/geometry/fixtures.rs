//! Handwritten synthetic Mesh source WRITER. Decoding is exclusively the public
//! pinned core reader; no original payload or private channel reader is copied.
use crate::bundle::character::{CharacterIdentity, raw_mesh, skin_read_limits};
use sha2::{Digest, Sha256};
use unity_rs_core::{
    mesh::{MeshGeometry, read_mesh_geometry},
    serialized::SerializedFile,
    source::Region,
};

pub(crate) const PATH_ID: i64 = -17;
pub(crate) const TYPE_HASH: [u8; 16] = [
    0xc1, 0x8f, 0xd5, 0x29, 0xf7, 0x1d, 0xbf, 0xc0, 0xf9, 0xb3, 0xcd, 0xbf, 0xb9, 0x8e, 0xa7, 0xcd,
];
pub(crate) const POSITIONS: [[f32; 3]; 3] =
    [[-0.0, 1.25, -2.5], [3.5, -4.75, 5.125], [-6.25, 7.5, 8.75]];
pub(crate) const NORMALS: [[f32; 3]; 3] = [
    [0.25, -0.5, 0.75],
    [-0.125, 0.375, -0.625],
    [0.5, 0.25, -0.0],
];
pub(crate) const TANGENTS: [[f32; 4]; 3] = [
    [1.25, -2.5, 3.75, -1.0],
    [-4.5, 5.25, -6.125, 1.0],
    [0.125, -0.25, 0.5, 0.25],
];
pub(crate) const COLORS: [[u8; 4]; 3] = [[0, 17, 129, 255], [203, 5, 80, 127], [1, 254, 64, 33]];
pub(crate) const UV0: [[f32; 4]; 3] = [
    [0.125, 0.875, 7.0, -9.25],
    [0.375, -0.25, -4.5, 2.75],
    [1.5, -0.0, 11.25, -3.125],
];
pub(crate) const UV1: [[f32; 4]; 3] = [
    [-1.25, 2.5, 3.75, -4.125],
    [5.5, -6.25, 7.125, 8.5],
    [-0.0, 9.75, -10.5, 11.25],
];
pub(crate) const PALETTE_INDICES: [[u32; 4]; 3] = [[3, 1, 2, 0], [0, 2, 1, 3], [2, 3, 0, 1]];

#[derive(Clone, Copy, Debug)]
pub(crate) struct Options {
    pub weight_dimension: usize,
    pub index_dimension: usize,
    /// Zero means absent; other dimensions exercise explicit profile rejection.
    pub normal_dimension: usize,
    pub tangent_dimension: usize,
    pub color_dimension: usize,
    pub uv0_dimension: usize,
    pub uv1_dimension: usize,
    pub submeshes: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            weight_dimension: 2,
            index_dimension: 2,
            normal_dimension: 3,
            tangent_dimension: 4,
            color_dimension: 4,
            uv0_dimension: 2,
            uv1_dimension: 0,
            submeshes: 1,
        }
    }
}

pub(crate) struct Offsets {
    pub submesh_count: usize,
    pub submeshes: Vec<usize>,
    pub bind_poses: usize,
    pub compression: usize,
    pub index_format: usize,
    pub index_bytes: usize,
    pub index_data: usize,
    pub vertex_count: usize,
    pub channel_count: usize,
    pub channels: usize,
    pub vertex_bytes: usize,
    pub vertex_data: usize,
    /// Absolute offsets in the raw object, not the VertexData-relative offsets.
    pub stream_starts: [usize; 3],
    pub stream_strides: [usize; 3],
    pub weights: Option<usize>,
    pub indices: Option<usize>,
    pub packed_num_items: [usize; 10],
    pub packed_payload_lengths: [usize; 10],
    pub packed_bit_sizes: [usize; 10],
    pub stream_offset: usize,
    pub stream_size: usize,
    pub stream_path_length: usize,
}

pub(crate) fn fixture(n: usize) -> (Vec<u8>, Offsets) {
    fixture_with(Options {
        weight_dimension: n,
        index_dimension: n,
        ..Options::default()
    })
}

/// Writes only the confirmed2022 resident layout. Alternative attribute/skin
/// dimensions are synthetic inputs for admission tests, not accepted profiles.
pub(crate) fn fixture_with(options: Options) -> (Vec<u8>, Offsets) {
    assert!(options.weight_dimension <= 4 && options.index_dimension <= 4);
    assert!(options.normal_dimension <= 3 && options.tangent_dimension <= 4);
    assert!(
        options.color_dimension <= 4 && options.uv0_dimension <= 4 && options.uv1_dimension <= 4
    );
    assert!((1..=32).contains(&options.submeshes));
    let mut out = Vec::new();
    string(&mut out, b"HandwrittenMesh");
    let submesh_count = out.len();
    u32(&mut out, options.submeshes as u32);
    let mut submeshes = Vec::new();
    for ordinal in 0..options.submeshes {
        submeshes.push(out.len());
        for value in [(ordinal * 6) as u32, 3, 0, 0, 0, 3] {
            u32(&mut out, value);
        }
        floats(&mut out, &[0.0; 6]);
    }
    for _ in 0..4 {
        u32(&mut out, 0);
    } // Empty blend shape arrays.
    u32(&mut out, 4);
    let bind_poses = out.len();
    for bone in 0..4 {
        let mut matrix = [0.0; 16];
        for diagonal in [0, 5, 10, 15] {
            matrix[diagonal] = 1.0;
        }
        matrix[12] = bone as f32 + 0.25;
        matrix[13] = -(bone as f32) - 0.5;
        matrix[14] = bone as f32 * 0.125;
        floats(&mut out, &matrix);
    }
    u32(&mut out, 4);
    for hash in [0x1001, 0x2002, 0x3003, 0x4004] {
        u32(&mut out, hash);
    }
    u32(&mut out, 0x1234_5678); // Mesh name hash is not a renderer rootBone PPtr.
    u32(&mut out, 4);
    floats(&mut out, &[0.0; 24]); // Four bone AABBs.
    u32(&mut out, 0); // No variable bone weights;2022 has no legacy skin block.
    let compression = out.len();
    out.extend_from_slice(&[0, 1, 0, 1]);
    let index_format = out.len();
    u32(&mut out, 0);
    let index_bytes = out.len();
    u32(&mut out, (options.submeshes * 6) as u32);
    let index_data = out.len();
    for ordinal in 0..options.submeshes {
        for value in if ordinal % 2 == 0 {
            [2_u16, 0, 1]
        } else {
            [1_u16, 2, 0]
        } {
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
    align(&mut out, 4);
    let vertex_count = out.len();
    u32(&mut out, 3);
    let channel_count = out.len();
    u32(&mut out, 14);
    let channels = out.len();
    channel(&mut out, 0, 0, 0, 3);
    channel(&mut out, 0, 12, 0, options.normal_dimension);
    channel(
        &mut out,
        0,
        12 + options.normal_dimension * 4,
        0,
        options.tangent_dimension,
    );
    channel(&mut out, 1, 0, 2, options.color_dimension);
    channel(
        &mut out,
        1,
        options.color_dimension,
        0,
        options.uv0_dimension,
    );
    channel(
        &mut out,
        1,
        options.color_dimension + options.uv0_dimension * 4,
        0,
        options.uv1_dimension,
    );
    for _ in 6..12 {
        out.extend_from_slice(&[0; 4]);
    }
    channel(&mut out, 2, 0, 0, options.weight_dimension);
    channel(
        &mut out,
        2,
        options.weight_dimension * 4,
        10,
        options.index_dimension,
    );

    let strides = [
        12 + options.normal_dimension * 4 + options.tangent_dimension * 4,
        options.color_dimension + (options.uv0_dimension + options.uv1_dimension) * 4,
        (options.weight_dimension + options.index_dimension) * 4,
    ];
    let mut data = Vec::new();
    let mut starts = [0; 3];
    for vertex in 0..3 {
        floats(&mut data, &POSITIONS[vertex]);
        floats(&mut data, &NORMALS[vertex][..options.normal_dimension]);
        floats(&mut data, &TANGENTS[vertex][..options.tangent_dimension]);
    }
    align(&mut data, 16);
    starts[1] = data.len();
    for vertex in 0..3 {
        data.extend_from_slice(&COLORS[vertex][..options.color_dimension]);
        floats(&mut data, &UV0[vertex][..options.uv0_dimension]);
        floats(&mut data, &UV1[vertex][..options.uv1_dimension]);
    }
    align(&mut data, 16);
    starts[2] = data.len();
    for (vertex, indices) in PALETTE_INDICES.iter().enumerate() {
        floats(
            &mut data,
            &weights(options.weight_dimension, vertex)[..options.weight_dimension],
        );
        for index in &indices[..options.index_dimension] {
            u32(&mut data, *index);
        }
    }
    let vertex_bytes = out.len();
    u32(&mut out, data.len() as u32);
    let vertex_data = out.len();
    out.extend_from_slice(&data);
    align(&mut out, 4);
    let mut packed_num_items = [0; 10];
    let mut packed_payload_lengths = [0; 10];
    let mut packed_bit_sizes = [0; 10];
    for index in 0..10 {
        packed_num_items[index] = out.len();
        u32(&mut out, 0);
        if [0, 1, 2, 3, 7].contains(&index) {
            floats(&mut out, &[0.0, 0.0]);
        }
        packed_payload_lengths[index] = out.len();
        u32(&mut out, 0);
        packed_bit_sizes[index] = out.len();
        out.push(0);
        align(&mut out, 4);
    }
    u32(&mut out, 0);
    floats(&mut out, &[0.0; 6]);
    for _ in 0..4 {
        u32(&mut out, 0);
    } // Usage/cooking/empty convex+triangle blobs.
    floats(&mut out, &[0.0, 0.0]);
    align(&mut out, 4);
    let stream_offset = out.len();
    out.extend_from_slice(&0_i64.to_le_bytes());
    let stream_size = out.len();
    u32(&mut out, 0);
    let stream_path_length = out.len();
    string(&mut out, b"");
    let stream_starts = starts.map(|offset| vertex_data + offset);
    (
        out,
        Offsets {
            submesh_count,
            submeshes,
            bind_poses,
            compression,
            index_format,
            index_bytes,
            index_data,
            vertex_count,
            channel_count,
            channels,
            vertex_bytes,
            vertex_data,
            stream_starts,
            stream_strides: strides,
            weights: (options.weight_dimension != 0).then_some(stream_starts[2]),
            indices: (options.index_dimension != 0)
                .then_some(stream_starts[2] + options.weight_dimension * 4),
            packed_num_items,
            packed_payload_lengths,
            packed_bit_sizes,
            stream_offset,
            stream_size,
            stream_path_length,
        },
    )
}

fn weights(dimension: usize, vertex: usize) -> [f32; 4] {
    match dimension {
        0 => [0.0; 4],
        1 => [1.0, 0.0, 0.0, 0.0],
        2 => [
            [0.25, 0.75, 0.0, 0.0],
            [0.625, 0.375, 0.0, 0.0],
            [1.0, -0.0, 0.0, 0.0],
        ][vertex],
        3 => [0.25, 0.5, 0.25, 0.0],
        4 => [
            [0.125, 0.25, 0.5, 0.125],
            [0.5, 0.25, 0.125, 0.125],
            [0.0, 0.75, 0.25, -0.0],
        ][vertex],
        _ => unreachable!(),
    }
}
fn channel(out: &mut Vec<u8>, stream: u8, offset: usize, format: u8, dimension: usize) {
    out.extend_from_slice(&[
        stream,
        u8::try_from(offset).unwrap(),
        format,
        u8::try_from(dimension).unwrap(),
    ]);
}
fn u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn floats(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        out.extend_from_slice(&value.to_bits().to_le_bytes());
    }
}
fn align(out: &mut Vec<u8>, alignment: usize) {
    while !out.len().is_multiple_of(alignment) {
        out.push(0);
    }
}
fn string(out: &mut Vec<u8>, value: &[u8]) {
    u32(out, value.len() as u32);
    out.extend_from_slice(value);
    align(out, 4);
}
pub(crate) fn set_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
pub(crate) fn set_f32(bytes: &mut [u8], offset: usize, value: f32) {
    set_u32(bytes, offset, value.to_bits());
}

/// Public SerializedFile parser over a handwritten format22 envelope. Metadata
/// is class43/native/LE/platform19/exact source profile; object data is generated.
pub(crate) fn file(payload: &[u8]) -> SerializedFile {
    let mut metadata = b"2022.3.62f3\0".to_vec();
    u32(&mut metadata, 19);
    metadata.push(0);
    u32(&mut metadata, 1);
    u32(&mut metadata, 43);
    metadata.push(0);
    metadata.extend_from_slice(&(-1_i16).to_le_bytes());
    metadata.extend_from_slice(&TYPE_HASH);
    u32(&mut metadata, 1);
    align(&mut metadata, 4);
    metadata.extend_from_slice(&PATH_ID.to_le_bytes());
    metadata.extend_from_slice(&0_i64.to_le_bytes());
    u32(&mut metadata, payload.len() as u32);
    u32(&mut metadata, 0);
    for _ in 0..3 {
        u32(&mut metadata, 0);
    }
    metadata.push(0);
    let start = (48 + metadata.len()).div_ceil(16) * 16;
    let end = start + payload.len();
    let mut out = vec![0; 48];
    out[8..12].copy_from_slice(&22_u32.to_be_bytes());
    out[20..24].copy_from_slice(&(metadata.len() as u32).to_be_bytes());
    out[24..32].copy_from_slice(&(end as i64).to_be_bytes());
    out[32..40].copy_from_slice(&(start as i64).to_be_bytes());
    out.extend_from_slice(&metadata);
    out.resize(start, 0);
    out.extend_from_slice(payload);
    SerializedFile::open(Region::from_bytes(out)).unwrap()
}
pub(crate) fn layout(file: &SerializedFile) -> raw_mesh::RawMeshLayout<'_> {
    let object = &file.objects[0];
    let kind = &file.types[object.serialized_type_index.unwrap()];
    raw_mesh::RawMeshLayout {
        unity_version: &file.unity_version.full_version,
        serialized_version: file.header.version.0,
        endianness: file.header.endianness,
        target_platform: file.target_platform,
        class_id: object.class_id,
        serialized_type_class_id: kind.class_id,
        object_byte_start: object.byte_start,
        old_type_hash: kind.old_type_hash,
        is_stripped_type: kind.is_stripped_type,
        script_type_index: kind.script_type_index,
        script_id: kind.script_id,
        type_tree_enabled: file.type_tree_enabled,
    }
}
pub(crate) fn identity(payload: &[u8], file: &SerializedFile) -> CharacterIdentity {
    CharacterIdentity {
        serialized_file: "fixture.assets".into(),
        path_id: file.objects[0].path_id.to_string(),
        class_id: file.objects[0].class_id,
        object_bytes: file.objects[0].byte_size,
        object_sha256: format!("{:x}", Sha256::digest(payload)),
    }
}
pub(crate) fn proof(payload: &[u8]) -> Result<raw_mesh::RawMeshEvidence, raw_mesh::PreflightError> {
    raw_mesh::preflight_bytes(
        payload,
        layout(&file(payload)),
        raw_mesh::RawMeshLimits::default(),
    )
}
pub(crate) fn decode(payload: &[u8]) -> MeshGeometry {
    read_mesh_geometry(&file(payload), 0, skin_read_limits()).unwrap()
}
pub(crate) fn parsed(n: usize) -> (MeshGeometry, raw_mesh::RawMeshEvidence) {
    let (payload, _) = fixture(n);
    (decode(&payload), proof(&payload).unwrap())
}

#[test]
fn public_geometry_reader_keeps_source_bits_and_metadata_for_both_skin_widths() {
    for n in [2, 4] {
        let (payload, offsets) = fixture(n);
        let file = file(&payload);
        let geometry = decode(&payload);
        let raw = proof(&payload).unwrap();
        assert_eq!(geometry.mesh.path_id, PATH_ID);
        assert_eq!(layout(&file).old_type_hash, Some(TYPE_HASH));
        assert_eq!(raw.consumed_bytes, payload.len() as u64);
        assert_eq!(raw.channels.len(), 14);
        assert_eq!(raw.skin.weight_components, Some(n as u8));
        assert_eq!(raw.skin.index_components, Some(n as u8));
        assert_eq!(raw.skin.weight_value_count, 3 * n as u64);
        assert_eq!(geometry.mesh.vertices[0][0].to_bits(), 0x8000_0000);
        assert_eq!(geometry.mesh.vertices[1], [3.5, -4.75, 5.125]);
        assert_eq!(
            geometry.mesh.normals.as_ref().unwrap()[2][2].to_bits(),
            0x8000_0000
        );
        assert_eq!(
            geometry.channels.tangents.as_ref().unwrap().values[11].to_bits(),
            0.25_f32.to_bits()
        );
        assert_eq!(geometry.channels.uvs[0].as_ref().unwrap().dimension, 2);
        assert_eq!(
            geometry.channels.uvs[0].as_ref().unwrap().values[5].to_bits(),
            0x8000_0000
        );
        assert!(geometry.channels.uvs[1..].iter().all(Option::is_none));
        assert_eq!(
            geometry.channels.colors.as_ref().unwrap().values[2].to_bits(),
            (129.0_f32 / 255.0).to_bits()
        );
        assert_eq!(geometry.mesh.sub_meshes[0].indices, [2, 0, 1]);
        let skin = geometry.mesh.skin.as_ref().unwrap();
        assert_eq!(&skin[0].bone_indices[..n], &[3, 1, 2, 0][..n]);
        if n == 2 {
            assert_eq!(skin[2].weights[1].to_bits(), 0x8000_0000);
            assert_eq!(
                skin[0].weights[2..]
                    .iter()
                    .map(|n| n.to_bits())
                    .collect::<Vec<_>>(),
                [0, 0]
            );
            assert_eq!(skin[0].bone_indices[2..], [0, 0]);
        }
        assert_eq!(offsets.stream_strides, [40, 12, 8 * n]);
    }
}

#[test]
fn public_fixture_exposes_full_uv_rgb_absence_and_submesh_order() {
    let (payload, _) = fixture_with(Options {
        uv0_dimension: 4,
        uv1_dimension: 3,
        color_dimension: 3,
        submeshes: 2,
        ..Options::default()
    });
    let geometry = decode(&payload);
    assert_eq!(geometry.channels.uvs[0].as_ref().unwrap().dimension, 4);
    assert_eq!(geometry.channels.uvs[0].as_ref().unwrap().values[3], -9.25);
    assert_eq!(geometry.channels.uvs[1].as_ref().unwrap().dimension, 3);
    assert_eq!(geometry.channels.uvs[1].as_ref().unwrap().values[2], 3.75);
    assert_eq!(geometry.channels.colors.as_ref().unwrap().dimension, 3);
    assert_eq!(geometry.mesh.uv0.as_ref().unwrap()[0], [0.125, 0.875]);
    assert_eq!(geometry.mesh.sub_meshes[1].first_byte, 6);
    assert_eq!(geometry.mesh.sub_meshes[1].indices, [1, 2, 0]);
    let (payload, _) = fixture_with(Options {
        normal_dimension: 0,
        tangent_dimension: 0,
        color_dimension: 0,
        uv0_dimension: 0,
        ..Options::default()
    });
    let geometry = decode(&payload);
    assert!(geometry.mesh.normals.is_none());
    assert!(geometry.mesh.uv0.is_none());
    assert!(geometry.channels.tangents.is_none());
    assert!(geometry.channels.colors.is_none());
}

#[test]
fn correct_sha_raw_synthetic_still_cannot_authorize_original_decoder_pin() {
    use std::cell::Cell;
    let (payload, _) = fixture(2);
    let file = file(&payload);
    let identity = identity(&payload, &file);
    assert!(proof(&payload).is_ok());
    let calls = Cell::new(0);
    let result = crate::bundle::character::preflight::before_decoder(
        &payload,
        &identity,
        layout(&file),
        raw_mesh::RawMeshLimits::default(),
        || {
            calls.set(calls.get() + 1);
            read_mesh_geometry(&file, 0, skin_read_limits()).map_err(|e| e.to_string())
        },
    );
    assert!(matches!(
        result,
        Err(raw_mesh::PreflightError::Unsupported(_))
    ));
    assert_eq!(calls.get(), 0);
}

#[test]
fn correct_sha_packed_limits_fail_before_original_pin_or_decoder_callback() {
    use std::cell::Cell;
    for (packet, count, expected_budget) in [(4, u32::MAX, true), (9, 1, false)] {
        let (mut payload, offsets) = fixture(2);
        // Empty payload/BitSize0 remain authored in both cases. The huge count
        // must hit expanded limits; a small nonempty zero-bit packet is invalid.
        set_u32(&mut payload, offsets.packed_num_items[packet], count);
        let file = file(&payload);
        let identity = identity(&payload, &file); // Correct hash AFTER mutation.
        let calls = Cell::new(0);
        let result = crate::bundle::character::preflight::before_decoder(
            &payload,
            &identity,
            layout(&file),
            raw_mesh::RawMeshLimits::default(),
            || {
                calls.set(calls.get() + 1);
                read_mesh_geometry(&file, 0, skin_read_limits()).map_err(|e| e.to_string())
            },
        );
        if expected_budget {
            assert!(matches!(result, Err(raw_mesh::PreflightError::Budget(_))));
        } else {
            assert!(matches!(result, Err(raw_mesh::PreflightError::Invalid(_))));
        }
        assert_eq!(calls.get(), 0);
    }
}

#[test]
fn zero_weight_source_index_outside_bind_count_stops_before_decoder() {
    use std::cell::Cell;
    let (mut payload, offsets) = fixture(2);
    // Vertex2/slot1 has authored -0 weight. Source admission still forbids
    // index4 with bind_count4; native zero-weight sentinels are unrelated.
    let at = offsets.indices.unwrap() + 2 * offsets.stream_strides[2] + 4;
    set_u32(&mut payload, at, 4);
    let file = file(&payload);
    let identity = identity(&payload, &file);
    let calls = Cell::new(0);
    let result = crate::bundle::character::preflight::before_decoder(
        &payload,
        &identity,
        layout(&file),
        raw_mesh::RawMeshLimits::default(),
        || {
            calls.set(calls.get() + 1);
            read_mesh_geometry(&file, 0, skin_read_limits()).map_err(|e| e.to_string())
        },
    );
    assert!(matches!(result, Err(raw_mesh::PreflightError::Invalid(_))));
    assert_eq!(calls.get(), 0);
}

#[test]
fn shared_index_slices_charge_both_output_arrays_before_geometry_callback() {
    use super::{
        GeometryError, GeometryResult,
        budget::{Budget, RetainLimits, plan_raw},
    };
    use std::cell::Cell;
    let (mut payload, offsets) = fixture_with(Options {
        submeshes: 2,
        ..Options::default()
    });
    set_u32(&mut payload, offsets.submeshes[1], 0); // Both slices start at index0.
    // Replace two source triangles by one six-byte source triangle + align4.
    // This is a writer operation: following fields shift by a multiple of4.
    payload.drain(offsets.index_data + 6..offsets.index_data + 12);
    payload.splice(offsets.index_data + 6..offsets.index_data + 6, [0, 0]);
    set_u32(&mut payload, offsets.index_bytes, 6);
    let raw = proof(&payload).unwrap();
    assert_eq!(raw.index_count, 3);
    assert_eq!(raw.sub_meshes.iter().map(|s| s.index_count).sum::<u32>(), 6);
    let plan = plan_raw(&raw).unwrap();
    assert_eq!(plan.indices, 6);
    let insufficient = plan.retained - 3 * 4;
    let mut budget = Budget::new(RetainLimits {
        numeric_bytes: insufficient,
        ..RetainLimits::default()
    })
    .unwrap();
    let calls = Cell::new(0);
    let attempt = (|| -> GeometryResult<()> {
        budget.charge(raw.object_bytes, 0, plan)?;
        calls.set(calls.get() + 1);
        let _ = decode(&payload);
        Ok(())
    })();
    assert!(matches!(attempt, Err(GeometryError::Budget(_))));
    assert_eq!(calls.get(), 0);
    assert_eq!(budget.counters.retained_indices, 0);
    // Independently establish that the generated shared-slice source is valid
    // for the public reader; it really creates two ordered output arrays.
    let geometry = decode(&payload);
    assert_eq!(geometry.mesh.sub_meshes.len(), 2);
    assert_eq!(geometry.mesh.sub_meshes[0].indices, [2, 0, 1]);
    assert_eq!(geometry.mesh.sub_meshes[1].indices, [2, 0, 1]);
}

#[test]
fn raw_boundaries_return_the_raw_error_before_original_pins_or_callback() {
    use std::cell::Cell;
    for case in 0..9 {
        let (mut payload, offsets) = fixture(2);
        match case {
            0 => set_u32(&mut payload, offsets.submesh_count, u32::MAX),
            1 => set_f32(&mut payload, offsets.bind_poses, f32::NAN),
            2 => payload[offsets.compression] = 1,
            3 => set_u32(&mut payload, offsets.index_format, 2),
            4 => set_u32(&mut payload, offsets.vertex_bytes, 4 * 1024 * 1024 + 1),
            5 => set_u32(
                &mut payload,
                offsets.packed_payload_lengths[0],
                4 * 1024 * 1024 + 1,
            ),
            6 => payload[offsets.packed_bit_sizes[0]] = 33,
            7 => payload[offsets.stream_offset..offsets.stream_offset + 8]
                .copy_from_slice(&(-1_i64).to_le_bytes()),
            8 => {
                set_u32(&mut payload, offsets.stream_path_length, 1);
                payload.extend_from_slice(b"x\0\0\0");
            }
            _ => unreachable!(),
        }
        let raw_error = proof(&payload).unwrap_err();
        match case {
            0 | 1 | 7 => assert!(matches!(raw_error, raw_mesh::PreflightError::Invalid(_))),
            4 | 5 => assert!(matches!(raw_error, raw_mesh::PreflightError::Budget(_))),
            _ => assert!(matches!(
                raw_error,
                raw_mesh::PreflightError::Unsupported(_)
            )),
        }
        let file = file(&payload);
        let identity = identity(&payload, &file); // SHA recomputed AFTER mutation.
        let calls = Cell::new(0);
        let result = crate::bundle::character::preflight::before_decoder(
            &payload,
            &identity,
            layout(&file),
            raw_mesh::RawMeshLimits::default(),
            || {
                calls.set(calls.get() + 1);
                read_mesh_geometry(&file, 0, skin_read_limits()).map_err(|e| e.to_string())
            },
        );
        // Even Unsupported must originate from the raw shape validation, not
        // merely the unrelated original-payload pin which rejects all fixtures.
        assert_eq!(
            result.unwrap_err().to_string(),
            raw_error.to_string(),
            "case{case}"
        );
        assert_eq!(calls.get(), 0);
    }
}
