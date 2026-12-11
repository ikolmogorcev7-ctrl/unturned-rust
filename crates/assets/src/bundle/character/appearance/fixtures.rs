//! Handwritten source writers and PUBLIC reader/resolver fixtures only.
//! No original numeric data, private decoder, texture header or pixel reader.
use crate::bundle::{BundleReader, character::CharacterIdentity};
use sha2::{Digest, Sha256};
use std::io::Read;
use unity_rs_core::{
    loader::{AssetCollection, LoadedSerializedFile},
    material::{Material, MaterialReadLimits, read_material},
    renderer::{RendererReadLimits, SkinnedMeshRenderer, read_skinned_mesh_renderer},
    serialized::{ObjectReference, SerializedFile},
    source::Region,
};

pub(crate) fn ptr(file_id: i32, path_id: i64) -> ObjectReference {
    ObjectReference { file_id, path_id }
}

#[derive(Clone, Debug)]
pub(crate) struct TextureSpec {
    pub name: Vec<u8>,
    pub texture: ObjectReference,
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}
#[derive(Clone, Debug)]
pub(crate) struct MaterialSpec {
    pub name: Vec<u8>,
    pub shader: ObjectReference,
    pub valid_keywords: Vec<Vec<u8>>,
    pub invalid_keywords: Vec<Vec<u8>>,
    pub lightmap_flags: u32,
    pub instancing: bool,
    /// Actual2022 field skipped by core's align4, NOT returned in Material DTO.
    pub double_sided_gi: bool,
    pub queue: i32,
    pub tags: Vec<(Vec<u8>, Vec<u8>)>,
    pub disabled_passes: Vec<Vec<u8>>,
    pub textures: Vec<TextureSpec>,
    pub integers: Vec<(Vec<u8>, i32)>,
    pub floats: Vec<(Vec<u8>, f32)>,
    pub colors: Vec<(Vec<u8>, [f32; 4])>,
    pub tail: Vec<u8>,
}
impl Default for MaterialSpec {
    fn default() -> Self {
        Self {
            name: b"HandwrittenMaterial".to_vec(),
            shader: ptr(0, 501),
            valid_keywords: vec![b"K_A".to_vec(), b"K_A".to_vec(), b"K_B".to_vec()],
            invalid_keywords: vec![b"INVALID".to_vec(), b"INVALID".to_vec()],
            lightmap_flags: u32::MAX,
            instancing: false,
            double_sided_gi: true,
            queue: i32::MIN,
            tags: vec![
                (b"RenderType".to_vec(), b"Opaque".to_vec()),
                (b"RenderType".to_vec(), b"Cutout".to_vec()),
            ],
            disabled_passes: vec![
                b"ShadowCaster".to_vec(),
                b"DepthOnly".to_vec(),
                b"ShadowCaster".to_vec(),
            ],
            textures: vec![
                TextureSpec {
                    name: b"_Repeated".to_vec(),
                    texture: ptr(0, 901),
                    scale: [2.0, -0.5],
                    offset: [-0.0, 0.25],
                },
                TextureSpec {
                    name: b"_Null".to_vec(),
                    texture: ptr(0, 0),
                    scale: [1.0, 1.0],
                    offset: [0.0, -0.0],
                },
                TextureSpec {
                    name: b"_Repeated".to_vec(),
                    texture: ptr(1, -901),
                    scale: [-1.25, 3.0],
                    offset: [0.125, -0.875],
                },
            ],
            integers: vec![
                (b"_Repeated".to_vec(), i32::MIN),
                (b"_Repeated".to_vec(), i32::MAX),
            ],
            floats: vec![
                (b"_Repeated".to_vec(), -0.0),
                (b"_Repeated".to_vec(), 0.375),
                (b"_Finite".to_vec(), f32::from_bits(0x3f80_0001)),
            ],
            colors: vec![
                (b"_Repeated".to_vec(), [0.125, -0.0, 0.75, 1.0]),
                (b"_Repeated".to_vec(), [-1.5, 2.25, 3.5, -4.75]),
            ],
            // Opaque unparsed newer bytes; no BuildTextureStacks interpretation.
            tail: vec![0x13, 0x37, 0x80, 0xff],
        }
    }
}

pub(crate) struct MaterialOffsets {
    pub name_length: usize,
    pub valid_keyword_count: usize,
    pub texture_count: usize,
    pub texture_references: Vec<usize>,
    pub texture_scales: Vec<usize>,
    pub float_values: Vec<usize>,
    pub double_sided_gi: usize,
    pub tail: usize,
}
pub(crate) fn material(spec: &MaterialSpec) -> (Vec<u8>, MaterialOffsets) {
    let mut out = Vec::new();
    let name_length = out.len();
    string(&mut out, &spec.name);
    pptr(&mut out, spec.shader);
    let valid_keyword_count = out.len();
    strings(&mut out, &spec.valid_keywords);
    strings(&mut out, &spec.invalid_keywords);
    u32(&mut out, spec.lightmap_flags);
    out.push(u8::from(spec.instancing));
    let double_sided_gi = out.len();
    out.push(u8::from(spec.double_sided_gi));
    align(&mut out, 4);
    i32(&mut out, spec.queue);
    u32(&mut out, spec.tags.len() as u32);
    for (name, value) in &spec.tags {
        string(&mut out, name);
        string(&mut out, value);
    }
    strings(&mut out, &spec.disabled_passes);
    let texture_count = out.len();
    u32(&mut out, spec.textures.len() as u32);
    let mut texture_references = Vec::new();
    let mut texture_scales = Vec::new();
    for value in &spec.textures {
        string(&mut out, &value.name);
        texture_references.push(out.len());
        pptr(&mut out, value.texture);
        texture_scales.push(out.len());
        floats(&mut out, &value.scale);
        floats(&mut out, &value.offset);
    }
    u32(&mut out, spec.integers.len() as u32);
    for (name, value) in &spec.integers {
        string(&mut out, name);
        i32(&mut out, *value);
    }
    u32(&mut out, spec.floats.len() as u32);
    let mut float_values = Vec::new();
    for (name, value) in &spec.floats {
        string(&mut out, name);
        float_values.push(out.len());
        floats(&mut out, &[*value]);
    }
    u32(&mut out, spec.colors.len() as u32);
    for (name, value) in &spec.colors {
        string(&mut out, name);
        floats(&mut out, value);
    }
    let tail = out.len();
    out.extend_from_slice(&spec.tail);
    (
        out,
        MaterialOffsets {
            name_length,
            valid_keyword_count,
            texture_count,
            texture_references,
            texture_scales,
            float_values,
            double_sided_gi,
            tail,
        },
    )
}
pub(crate) fn material_limits() -> MaterialReadLimits {
    MaterialReadLimits {
        maximum_object_bytes: 256 * 1024,
        maximum_string_bytes: 1024,
        maximum_total_string_bytes: 64 * 1024,
        maximum_array_elements: 512,
    }
}
pub(crate) fn read_material_fixture(payload: &[u8]) -> Material {
    read_material(&file(21, -21, payload), 0, material_limits()).unwrap()
}
pub(crate) fn parsed_material() -> Material {
    read_material_fixture(&material(&MaterialSpec::default()).0)
}

#[derive(Clone, Debug)]
pub(crate) struct RendererSpec {
    pub owner: ObjectReference,
    pub materials: Vec<ObjectReference>,
    pub mesh: ObjectReference,
    pub bones: Vec<ObjectReference>,
    pub blend_weights: Vec<f32>,
    pub static_batch_first: u16,
    pub static_batch_count: u16,
    pub static_batch_root: ObjectReference,
    pub root_bone: ObjectReference,
    pub center: [f32; 3],
    pub extent: [f32; 3],
    pub dirty_aabb_raw: u8,
    pub padding: [u8; 3],
}
impl Default for RendererSpec {
    fn default() -> Self {
        Self {
            owner: ptr(0, 11),
            materials: vec![ptr(0, 21)],
            mesh: ptr(0, 50),
            bones: vec![ptr(0, 61), ptr(0, -62), ptr(0, 63), ptr(0, 64)],
            blend_weights: vec![],
            static_batch_first: 0,
            static_batch_count: 0,
            static_batch_root: ptr(0, 0),
            root_bone: ptr(0, 61),
            center: [1.25, -2.5, -0.0],
            extent: [0.5, 0.75, 1.125],
            dirty_aabb_raw: 1,
            padding: [0xa1, 0xb2, 0xc3],
        }
    }
}
pub(crate) fn renderer(spec: &RendererSpec) -> Vec<u8> {
    let mut out = Vec::new();
    pptr(&mut out, spec.owner);
    out.extend_from_slice(&[1, 2, 1, 0, 1, 3, 2, 1, 0, 1]);
    align(&mut out, 4);
    u32(&mut out, u32::MAX);
    i32(&mut out, i32::MIN);
    out.extend_from_slice(&3_u16.to_le_bytes());
    out.extend_from_slice(&5_u16.to_le_bytes());
    floats(&mut out, &[1.25, 2.5, -0.0, -0.25]);
    floats(&mut out, &[-0.5, 0.75, 1.0, 0.0]);
    u32(&mut out, spec.materials.len() as u32);
    for ptr in &spec.materials {
        pptr(&mut out, *ptr);
    }
    out.extend_from_slice(&spec.static_batch_first.to_le_bytes());
    out.extend_from_slice(&spec.static_batch_count.to_le_bytes());
    pptr(&mut out, spec.static_batch_root);
    pptr(&mut out, ptr(0, 0));
    pptr(&mut out, ptr(0, 0));
    i32(&mut out, i32::MIN + 17);
    out.extend_from_slice(&i16::MIN.to_le_bytes());
    out.extend_from_slice(&i16::MAX.to_le_bytes());
    align(&mut out, 4);
    i32(&mut out, 1);
    out.extend_from_slice(&[0, 1]);
    align(&mut out, 4);
    pptr(&mut out, spec.mesh);
    u32(&mut out, spec.bones.len() as u32);
    for ptr in &spec.bones {
        pptr(&mut out, *ptr);
    }
    u32(&mut out, spec.blend_weights.len() as u32);
    floats(&mut out, &spec.blend_weights);
    align(&mut out, 4);
    pptr(&mut out, spec.root_bone);
    floats(&mut out, &spec.center);
    floats(&mut out, &spec.extent);
    out.push(spec.dirty_aabb_raw);
    out.extend_from_slice(&spec.padding);
    out
}
pub(crate) fn renderer_limits() -> RendererReadLimits {
    RendererReadLimits {
        maximum_object_bytes: 64 * 1024,
        maximum_materials: 32,
        maximum_bones: 256,
        maximum_blend_shape_weights: 256,
        maximum_reference_bytes: 16 * 1024,
    }
}
pub(crate) fn read_renderer_fixture(payload: &[u8]) -> SkinnedMeshRenderer {
    read_skinned_mesh_renderer(&file(137, -137, payload), 0, renderer_limits()).unwrap()
}

/// Single-class convenience. Multi-object fixtures may deliberately contain
/// duplicate scoped IDs so the NEW strict resolver can reject ambiguous inputs.
pub(crate) fn file(class: i32, path: i64, payload: &[u8]) -> SerializedFile {
    scoped_file(&[(class, path, payload.to_vec())], &[])
}
pub(crate) fn scoped_file(objects: &[(i32, i64, Vec<u8>)], externals: &[&str]) -> SerializedFile {
    let mut classes = Vec::new();
    for (class, _, _) in objects {
        if !classes.contains(class) {
            classes.push(*class);
        }
    }
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for (_, _, payload) in objects {
        align(&mut data, 16);
        offsets.push(data.len());
        data.extend_from_slice(payload);
    }
    let mut metadata = b"2022.3.62f3\0".to_vec();
    u32(&mut metadata, 19);
    metadata.push(0);
    u32(&mut metadata, classes.len() as u32);
    for class in &classes {
        i32(&mut metadata, *class);
        metadata.push(0);
        metadata.extend_from_slice(&(-1_i16).to_le_bytes());
        if *class == 114 {
            metadata.extend_from_slice(&[0; 16]);
        }
        metadata.extend_from_slice(&type_hash(*class));
    }
    u32(&mut metadata, objects.len() as u32);
    for ((class, path, payload), offset) in objects.iter().zip(offsets) {
        align(&mut metadata, 4);
        metadata.extend_from_slice(&path.to_le_bytes());
        metadata.extend_from_slice(&(offset as i64).to_le_bytes());
        u32(&mut metadata, payload.len() as u32);
        i32(
            &mut metadata,
            classes.iter().position(|c| c == class).unwrap() as i32,
        );
    }
    u32(&mut metadata, 0);
    u32(&mut metadata, externals.len() as u32);
    for external in externals {
        metadata.push(0);
        metadata.extend_from_slice(&[0; 16]);
        i32(&mut metadata, 0);
        metadata.extend_from_slice(external.as_bytes());
        metadata.push(0);
    }
    u32(&mut metadata, 0);
    metadata.push(0);
    let start = (48 + metadata.len()).div_ceil(16) * 16;
    let end = start + data.len();
    let mut out = vec![0; 48];
    out[8..12].copy_from_slice(&22_u32.to_be_bytes());
    out[20..24].copy_from_slice(&(metadata.len() as u32).to_be_bytes());
    out[24..32].copy_from_slice(&(end as i64).to_be_bytes());
    out[32..40].copy_from_slice(&(start as i64).to_be_bytes());
    out.extend_from_slice(&metadata);
    out.resize(start, 0);
    out.extend_from_slice(&data);
    SerializedFile::open(Region::from_bytes(out)).unwrap()
}
fn type_hash(class: i32) -> [u8; 16] {
    if class == 137 {
        [
            0x3b, 0x77, 0xc1, 0x8a, 0xc0, 0xa8, 0xbc, 0xe8, 0xb6, 0x98, 0x03, 0xdb, 0x72, 0xf9,
            0x6b, 0x7f,
        ]
    } else {
        [class as u8; 16]
    } // Synthetic opaque type metadata, NOT original evidence.
}
pub(crate) fn collection<P: Into<String>>(files: Vec<(P, SerializedFile)>) -> AssetCollection {
    AssetCollection::from_loaded_parts(
        files
            .into_iter()
            .map(|(path, file)| LoadedSerializedFile {
                path: path.into(),
                file,
            })
            .collect(),
        vec![],
    )
}
/// In-memory source collection for strict identity/resolver tests. No container,
/// texture payload or decoded resource is introduced. Temp ownership follows the
/// test runner's Agent1/2 TEMP (tools/dev.ps1), never the source installation.
pub(crate) fn bundle(files: Vec<(String, SerializedFile)>) -> BundleReader {
    let collection = collection(files);
    let object_count = collection
        .serialized_files()
        .iter()
        .map(|f| f.file.objects.len())
        .sum();
    BundleReader {
        collection,
        containers: Default::default(),
        textures: Default::default(),
        decoded_texture_bytes: 0,
        _scratch: tempfile::NamedTempFile::new_in(std::env::temp_dir()).unwrap(),
        unity_version: "2022.3.62f3".into(),
        object_count,
        expanded_bytes: 0,
    }
}
pub(crate) fn identity(file: &SerializedFile, index: usize, filename: &str) -> CharacterIdentity {
    let object = &file.objects[index];
    let mut cursor = file.object_region(index).unwrap().cursor();
    let mut remaining = object.byte_size;
    let mut buffer = [0; 4096];
    let mut hash = Sha256::new();
    while remaining != 0 {
        let count = remaining.min(buffer.len() as u64) as usize;
        cursor.read_exact(&mut buffer[..count]).unwrap();
        hash.update(&buffer[..count]);
        remaining -= count as u64;
    }
    CharacterIdentity {
        serialized_file: filename.into(),
        path_id: object.path_id.to_string(),
        class_id: object.class_id,
        object_bytes: object.byte_size,
        object_sha256: format!("{:x}", hash.finalize()),
    }
}
pub(crate) fn set_u32(payload: &mut [u8], offset: usize, value: u32) {
    payload[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
pub(crate) fn set_f32(payload: &mut [u8], offset: usize, value: f32) {
    set_u32(payload, offset, value.to_bits());
}
fn u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn floats(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        u32(out, value.to_bits());
    }
}
fn pptr(out: &mut Vec<u8>, value: ObjectReference) {
    i32(out, value.file_id);
    out.extend_from_slice(&value.path_id.to_le_bytes());
}
fn string(out: &mut Vec<u8>, value: &[u8]) {
    u32(out, value.len() as u32);
    out.extend_from_slice(value);
    align(out, 4);
}
fn strings(out: &mut Vec<u8>, values: &[Vec<u8>]) {
    u32(out, values.len() as u32);
    for value in values {
        string(out, value);
    }
}
fn align(out: &mut Vec<u8>, n: usize) {
    while !out.len().is_multiple_of(n) {
        out.push(0);
    }
}

#[test]
fn public_material_reader_preserves_occurrences_options_bits_and_tail_boundary() {
    let (payload, offsets) = material(&MaterialSpec::default());
    let parsed = read_material_fixture(&payload);
    assert_eq!(parsed.path_id, -21);
    assert_eq!(parsed.legacy_shader_keywords.len(), 0);
    assert_eq!(parsed.valid_keywords, ["K_A", "K_A", "K_B"]);
    assert_eq!(parsed.invalid_keywords, ["INVALID", "INVALID"]);
    assert_eq!(parsed.lightmap_flags, Some(u32::MAX));
    assert_eq!(parsed.enable_instancing_variants, Some(false));
    assert_eq!(parsed.custom_render_queue, Some(i32::MIN));
    assert_eq!(parsed.string_tags.len(), 2);
    assert_eq!(
        parsed.disabled_shader_passes,
        ["ShadowCaster", "DepthOnly", "ShadowCaster"]
    );
    let sheet = &parsed.saved_properties;
    assert_eq!(
        sheet.integers.iter().map(|p| p.value).collect::<Vec<_>>(),
        [i32::MIN, i32::MAX]
    );
    assert_eq!(sheet.texture_environments[0].name, sheet.integers[0].name);
    assert_eq!(sheet.integers[0].name, sheet.floats[0].name);
    assert_eq!(sheet.floats[0].name, sheet.colors[0].name);
    assert_eq!(
        sheet.texture_environments[2].name,
        sheet.texture_environments[0].name
    );
    assert_eq!(
        sheet.texture_environments[0].value.scale.map(f32::to_bits),
        [2.0_f32.to_bits(), (-0.5_f32).to_bits()]
    );
    assert_eq!(
        sheet.texture_environments[0].value.offset[0].to_bits(),
        0x8000_0000
    );
    assert_eq!(sheet.texture_environments[1].value.texture, ptr(0, 0));
    assert_eq!(sheet.texture_environments[2].value.texture, ptr(1, -901));
    assert_eq!(sheet.floats[0].value.to_bits(), 0x8000_0000);
    assert_eq!(sheet.colors[0].value[1].to_bits(), 0x8000_0000);
    assert_eq!(parsed.trailing_bytes, 4);
    assert_eq!(
        read_material_fixture(&payload[..offsets.tail]).trailing_bytes,
        0
    );
    assert_eq!(
        read_material_fixture(&payload[..offsets.tail + 2]).trailing_bytes,
        2
    );
    let mut absent = MaterialSpec::default();
    absent.textures.clear();
    assert!(
        read_material_fixture(&material(&absent).0)
            .saved_properties
            .texture_environments
            .is_empty()
    );
    assert_eq!(parsed_material().name, "HandwrittenMaterial");
}

#[test]
fn public_reader_unavailable_double_sided_gi_is_not_a_saved_field_or_tail() {
    let (a, offsets) = material(&MaterialSpec::default());
    let mut b = a.clone();
    b[offsets.double_sided_gi] ^= 1;
    assert_eq!(read_material_fixture(&a), read_material_fixture(&b));
    assert_ne!(Sha256::digest(&a), Sha256::digest(&b));
    assert_eq!(read_material_fixture(&a).trailing_bytes, 4);
}

#[test]
fn public_material_parser_limits_and_semantic_boundary_are_distinct() {
    let (source, offsets) = material(&MaterialSpec::default());
    for (offset, value) in [
        (offsets.name_length, 1025),
        (offsets.valid_keyword_count, 513),
        (offsets.texture_count, 513),
    ] {
        let mut payload = source.clone();
        set_u32(&mut payload, offset, value);
        assert!(read_material(&file(21, -21, &payload), 0, material_limits()).is_err());
    }
    let mut semantic = source.clone();
    set_f32(&mut semantic, offsets.float_values[0], f32::INFINITY);
    assert!(
        read_material_fixture(&semantic).saved_properties.floats[0]
            .value
            .is_infinite()
    );
    let utf8 = MaterialSpec {
        name: vec![0xff],
        ..Default::default()
    };
    assert!(
        read_material_fixture(&material(&utf8).0)
            .name
            .contains('\u{fffd}')
    );
    let mut changed = source;
    set_f32(&mut changed, offsets.texture_scales[0], -0.0);
    set_u32(&mut changed, offsets.texture_references[0], u32::MAX);
    let parsed = read_material_fixture(&changed);
    assert_eq!(
        parsed.saved_properties.texture_environments[0]
            .value
            .texture
            .file_id,
        -1
    );
    assert_eq!(
        parsed.saved_properties.texture_environments[0].value.scale[0].to_bits(),
        0x8000_0000
    );
}

#[test]
fn public_renderer_reads_ordered_alias_null_slots_and_known_newer_tail() {
    let spec = RendererSpec {
        materials: vec![ptr(0, -21), ptr(0, 0), ptr(0, -21)],
        blend_weights: vec![-0.0, 0.75],
        ..RendererSpec::default()
    };
    let payload = renderer(&spec);
    let parsed = read_renderer_fixture(&payload);
    assert_eq!(parsed.renderer.component.game_object, spec.owner);
    assert_eq!(parsed.renderer.materials, spec.materials);
    assert_eq!(parsed.mesh, spec.mesh);
    assert_eq!(parsed.bones, spec.bones);
    assert_eq!(parsed.blend_shape_weights[0].to_bits(), 0x8000_0000);
    assert_eq!(parsed.trailing_bytes, 40);
    let expected_prefix =
        148 + 12 * spec.materials.len() + 12 * spec.bones.len() + 4 * spec.blend_weights.len();
    assert_eq!(payload.len(), expected_prefix + 40);
    assert_eq!(
        identity(&file(137, -137, &payload), 0, "renderer.assets").path_id,
        "-137"
    );
    assert!(
        read_material(
            &file(28, 1, &material(&MaterialSpec::default()).0),
            0,
            material_limits()
        )
        .is_err()
    );
}

#[test]
fn material_references_use_material_file_scope_and_keep_same_path_different_file() {
    use unity_rs_core::scene::resolve_object_reference;
    let renderer = renderer(&RendererSpec {
        materials: vec![ptr(1, 21)],
        ..RendererSpec::default()
    });
    let material = material(&MaterialSpec::default()).0;
    let a = scoped_file(
        &[(137, 137, renderer), (28, 901, vec![0xaa])],
        &["folder/materials.assets"],
    );
    let b = scoped_file(
        &[
            (21, 21, material),
            (28, 901, vec![0xbb]),
            (48, 501, vec![0xcc]),
        ],
        &["textures.assets"],
    );
    let c = scoped_file(&[(28, -901, vec![0xdd])], &[]);
    let collection = collection(vec![
        ("renderers.assets", a),
        ("materials.assets", b),
        ("textures.assets", c),
    ]);
    let mat = resolve_object_reference(&collection, 0, ptr(1, 21))
        .unwrap()
        .unwrap();
    assert_eq!(mat.file_index, 1);
    let material = read_material(mat.file, mat.object_index, material_limits()).unwrap();
    let local = resolve_object_reference(
        &collection,
        mat.file_index,
        material.saved_properties.texture_environments[0]
            .value
            .texture,
    )
    .unwrap()
    .unwrap();
    assert_eq!(local.file_index, 1);
    assert_eq!(local.object.class_id, 28);
    assert_eq!(local.object.path_id, 901);
    let same_id_wrong_file = resolve_object_reference(&collection, 0, ptr(0, 901))
        .unwrap()
        .unwrap();
    assert_eq!(same_id_wrong_file.file_index, 0);
    assert_ne!(
        identity(local.file, local.object_index, local.file_path),
        identity(
            same_id_wrong_file.file,
            same_id_wrong_file.object_index,
            same_id_wrong_file.file_path
        )
    );
    let external = resolve_object_reference(
        &collection,
        mat.file_index,
        material.saved_properties.texture_environments[2]
            .value
            .texture,
    )
    .unwrap()
    .unwrap();
    assert_eq!(external.file_index, 2);
    assert_eq!(external.object.path_id, -901);
    assert!(
        resolve_object_reference(&collection, mat.file_index, ptr(0, 0))
            .unwrap()
            .is_none()
    );
    let owner = bundle(vec![("local.assets".into(), file(28, -7, &[1, 2, 3]))]);
    assert_eq!(
        owner.collection.serialized_files()[0].file.objects[0].path_id,
        -7
    );
}
