//! Handwritten synthetic fixture WRITER for the public typed parser.
//! Layout checked against the pinned MIT unity-rs-core0.6.3 animation_clip.rs;
//! no binary reader, original payload, packet decoder or evaluator is here.
use super::typed_limits;
use unity_rs_core::{
    animation_clip::{AnimationClip, read_animation_clip},
    serialized::SerializedFile,
    source::Region,
};

pub(crate) const TYPE_HASH: [u8; 16] = [
    0xb4, 0x37, 0x7c, 0x9e, 0xcd, 0xec, 0x90, 0x3d, 0x98, 0x5c, 0xe3, 0xc6, 0x69, 0x30, 0x8f, 0xaa,
];
pub(crate) struct Offsets {
    pub rotation_count: usize,
    pub quaternion_keys: usize,
    pub quaternion_record: usize,
    pub quaternion_trailer: usize,
    pub position_count: usize,
    pub vector_keys: usize,
    pub vector_record: usize,
    pub vector_trailer: usize,
}
pub(crate) fn fixture() -> (Vec<u8>, Offsets) {
    fixture_with_path(b"Hips/Leg")
}
pub(crate) fn fixture_with_path(path: &[u8]) -> (Vec<u8>, Offsets) {
    let mut out = Vec::new();
    string(&mut out, b"FixtureClip");
    out.extend_from_slice(&[1, 0, 1]);
    align(&mut out);
    let rotation_count = out.len();
    u32(&mut out, 1);
    let quaternion_keys = out.len();
    u32(&mut out, 1);
    let quaternion_record = out.len();
    f32(&mut out, -0.0);
    floats(&mut out, &[0.0, 0.0, 0.0, 1.0]);
    floats(&mut out, &[f32::INFINITY, 0.0, 0.0, 0.0]);
    floats(&mut out, &[0.0, 0.0, 0.0, 0.0]);
    out.extend_from_slice(&(-7_i32).to_le_bytes());
    floats(&mut out, &[0.125, 0.25, 0.375, 0.5]);
    floats(&mut out, &[0.625, 0.75, 0.875, 1.0]);
    assert_eq!(out.len() - quaternion_record, 88);
    let quaternion_trailer = out.len();
    trailer(&mut out, [-17, 2, 999]);
    string(&mut out, path);
    u32(&mut out, 0); // compressed rotation list
    u32(&mut out, 0); // Euler list
    let position_count = out.len();
    u32(&mut out, 1);
    let vector_keys = out.len();
    u32(&mut out, 1);
    let vector_record = out.len();
    vector_key(&mut out);
    assert_eq!(out.len() - vector_record, 68);
    let vector_trailer = out.len();
    trailer(&mut out, [3, 4, 5]);
    string(&mut out, path);
    u32(&mut out, 1);
    u32(&mut out, 1);
    vector_key(&mut out);
    trailer(&mut out, [2, 2, 4]);
    string(&mut out, path);
    u32(&mut out, 0);
    u32(&mut out, 0); // float/PPtr lists
    f32(&mut out, 30.0);
    u32(&mut out, 2);
    floats(&mut out, &[0.0; 6]);
    u32(&mut out, 0);
    empty_muscle(&mut out);
    u32(&mut out, 0);
    u32(&mut out, 0); // generic bindings/PPtr mappings
    out.extend_from_slice(&[0, 0]);
    align(&mut out);
    u32(&mut out, 0);
    align(&mut out);
    (
        out,
        Offsets {
            rotation_count,
            quaternion_keys,
            quaternion_record,
            quaternion_trailer,
            position_count,
            vector_keys,
            vector_record,
            vector_trailer,
        },
    )
}
fn vector_key(out: &mut Vec<u8>) {
    f32(out, 0.25);
    floats(out, &[1.0, 2.0, 3.0]);
    floats(out, &[4.0, 5.0, 6.0]);
    floats(out, &[7.0, 8.0, 9.0]);
    u32(out, 3);
    floats(out, &[0.125, 0.25, 0.375]);
    floats(out, &[0.625, 0.75, 0.875]);
}
fn empty_muscle(out: &mut Vec<u8>) {
    // HumanPose: rootXform, look-at, no goals, two empty HandPoses,
    // empty degrees-of-freedom/translation-DoF lists.
    floats(out, &[0.0; 10]);
    floats(out, &[0.0; 7]);
    u32(out, 0);
    for _ in 0..2 {
        floats(out, &[0.0; 10]);
        u32(out, 0);
        floats(out, &[0.0; 4]);
    }
    u32(out, 0);
    u32(out, 0);
    for _ in 0..4 {
        floats(out, &[0.0; 10]);
    }
    floats(out, &[0.0; 3]);
    u32(out, 0);
    u32(out, 0); // streamed words/count (2022 nonsplit)
    u32(out, 0);
    u32(out, 0);
    f32(out, 30.0);
    f32(out, 0.0);
    u32(out, 0); // dense header/no samples
    u32(out, 0); // constant samples
    floats(out, &[0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    u32(out, 0);
    u32(out, 0);
    u32(out, 0); // indices/value deltas/reference pose
    out.extend_from_slice(&[0; 11]);
    align(out);
}
fn trailer(out: &mut Vec<u8>, values: [i32; 3]) {
    for value in values {
        out.extend_from_slice(&value.to_le_bytes());
    }
}
fn u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn floats(out: &mut Vec<u8>, values: &[f32]) {
    for value in values {
        f32(out, *value);
    }
}
fn string(out: &mut Vec<u8>, bytes: &[u8]) {
    u32(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
    align(out);
}
fn align(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}
pub(crate) fn set_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// One synthetic serialized22/LE/platform19/class74 object, ordinary no-TT
/// metadata. Region::from_bytes is public and owns these generated bytes.
pub(crate) fn file(payload: &[u8]) -> SerializedFile {
    let mut metadata = b"2022.3.62f3\0".to_vec();
    u32(&mut metadata, 19);
    metadata.push(0);
    u32(&mut metadata, 1);
    u32(&mut metadata, 74);
    metadata.push(0);
    metadata.extend_from_slice(&(-1_i16).to_le_bytes());
    metadata.extend_from_slice(&TYPE_HASH);
    u32(&mut metadata, 1);
    align(&mut metadata); // absolute metadata base48 is aligned
    metadata.extend_from_slice(&7_i64.to_le_bytes());
    metadata.extend_from_slice(&0_i64.to_le_bytes());
    u32(&mut metadata, payload.len() as u32);
    u32(&mut metadata, 0);
    u32(&mut metadata, 0);
    u32(&mut metadata, 0);
    u32(&mut metadata, 0);
    metadata.push(0);
    let start = (48 + metadata.len()).div_ceil(16) * 16;
    let end = start + payload.len();
    let mut bytes = vec![0; 48];
    bytes[8..12].copy_from_slice(&22_u32.to_be_bytes());
    bytes[20..24].copy_from_slice(&(metadata.len() as u32).to_be_bytes());
    bytes[24..32].copy_from_slice(&(end as i64).to_be_bytes());
    bytes[32..40].copy_from_slice(&(start as i64).to_be_bytes());
    bytes.extend_from_slice(&metadata);
    bytes.resize(start, 0);
    bytes.extend_from_slice(payload);
    SerializedFile::open(Region::from_bytes(bytes)).unwrap()
}
pub(crate) fn parsed() -> AnimationClip {
    let (payload, _) = fixture();
    read_animation_clip(&file(&payload), 0, typed_limits()).unwrap()
}
