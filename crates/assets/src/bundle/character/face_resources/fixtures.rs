//! Handwritten serialized22 writers exercised through the public core readers.
//! The class28 payloads are opaque synthetic bytes; no texture decoder is used.
use unity_rs_core::{
    loader::{AssetCollection, LoadedSerializedFile},
    serialized::{ObjectReference, SerializedFile},
    source::Region,
};

#[derive(Clone, Copy)]
pub(super) struct Entry<'a> {
    pub key: &'a str,
    pub file_id: i32,
    pub path_id: i64,
    pub preload_index: i32,
    pub preload_size: i32,
}
impl<'a> Entry<'a> {
    pub fn new(key: &'a str, file_id: i32, path_id: i64) -> Self {
        Self {
            key,
            file_id,
            path_id,
            preload_index: 0,
            preload_size: 0,
        }
    }
}

pub(super) struct Offsets {
    pub object_name: usize,
    pub preload_count: usize,
    pub container_count: usize,
    pub keys: Vec<usize>,
    pub dependency_count: usize,
}

pub(super) fn bundle(entries: &[Entry<'_>]) -> (Vec<u8>, Offsets) {
    bundle_with(entries, &[], &[])
}

pub(super) fn bundle_with(
    entries: &[Entry<'_>],
    preload: &[ObjectReference],
    dependencies: &[&str],
) -> (Vec<u8>, Offsets) {
    let mut out = Vec::new();
    let object_name = out.len();
    string(&mut out, "handwritten bundle");
    let preload_count = out.len();
    i32(&mut out, preload.len().try_into().unwrap());
    for reference in preload {
        pptr(&mut out, reference.file_id, reference.path_id);
    }
    let container_count = out.len();
    i32(&mut out, entries.len().try_into().unwrap());
    let mut keys = Vec::new();
    for entry in entries {
        keys.push(out.len());
        string(&mut out, entry.key);
        i32(&mut out, entry.preload_index);
        i32(&mut out, entry.preload_size);
        pptr(&mut out, entry.file_id, entry.path_id);
    }
    // Main asset preload range and PPtr, then runtime compatibility.
    i32(&mut out, 0);
    i32(&mut out, 0);
    pptr(&mut out, 0, 0);
    i32(&mut out, 0);
    string(&mut out, "handwritten core");
    let dependency_count = out.len();
    i32(&mut out, dependencies.len().try_into().unwrap());
    for dependency in dependencies {
        string(&mut out, dependency);
    }
    out.push(0); // is_streamed_scene_asset_bundle
    (
        out,
        Offsets {
            object_name,
            preload_count,
            container_count,
            keys,
            dependency_count,
        },
    )
}

pub(super) fn set_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

pub(super) fn file(objects: &[(i32, i64, Vec<u8>)], externals: &[&str]) -> SerializedFile {
    SerializedFile::open(Region::from_bytes(file_bytes(objects, externals))).unwrap()
}

pub(super) fn file_bytes(objects: &[(i32, i64, Vec<u8>)], externals: &[&str]) -> Vec<u8> {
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
    i32(&mut metadata, 19); // StandaloneWindows64
    metadata.push(0); // TypeTree disabled
    i32(&mut metadata, classes.len().try_into().unwrap());
    for class in &classes {
        i32(&mut metadata, *class);
        metadata.push(0); // native, non-stripped type
        metadata.extend_from_slice(&(-1_i16).to_le_bytes());
        if *class == 114 {
            metadata.extend_from_slice(&[0; 16]);
        }
        // Synthetic opaque type hash, never presented as original provenance.
        metadata.extend_from_slice(&[*class as u8; 16]);
    }
    i32(&mut metadata, objects.len().try_into().unwrap());
    for ((class, path, payload), offset) in objects.iter().zip(offsets) {
        align(&mut metadata, 4);
        metadata.extend_from_slice(&path.to_le_bytes());
        metadata.extend_from_slice(&(offset as i64).to_le_bytes());
        i32(&mut metadata, payload.len().try_into().unwrap());
        i32(
            &mut metadata,
            classes
                .iter()
                .position(|candidate| candidate == class)
                .unwrap() as i32,
        );
    }
    i32(&mut metadata, 0); // script types
    i32(&mut metadata, externals.len().try_into().unwrap());
    for external in externals {
        metadata.push(0);
        metadata.extend_from_slice(&[0; 16]);
        i32(&mut metadata, 0);
        metadata.extend_from_slice(external.as_bytes());
        metadata.push(0);
    }
    i32(&mut metadata, 0); // reference types
    metadata.push(0); // user info
    let start = (48 + metadata.len()).div_ceil(16) * 16;
    let end = start + data.len();
    let mut bytes = vec![0; 48];
    bytes[8..12].copy_from_slice(&22_u32.to_be_bytes());
    bytes[20..24].copy_from_slice(&(metadata.len() as u32).to_be_bytes());
    bytes[24..32].copy_from_slice(&(end as i64).to_be_bytes());
    bytes[32..40].copy_from_slice(&(start as i64).to_be_bytes());
    bytes.extend_from_slice(&metadata);
    bytes.resize(start, 0);
    bytes.extend_from_slice(&data);
    bytes
}

pub(super) fn collection(files: Vec<(&str, SerializedFile)>) -> AssetCollection {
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

fn i32(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}
fn pptr(bytes: &mut Vec<u8>, file_id: i32, path_id: i64) {
    i32(bytes, file_id);
    bytes.extend_from_slice(&path_id.to_le_bytes());
}
fn string(bytes: &mut Vec<u8>, value: &str) {
    i32(bytes, value.len().try_into().unwrap());
    bytes.extend_from_slice(value.as_bytes());
    align(bytes, 4);
}
fn align(bytes: &mut Vec<u8>, alignment: usize) {
    bytes.resize(bytes.len().div_ceil(alignment) * alignment, 0);
}
