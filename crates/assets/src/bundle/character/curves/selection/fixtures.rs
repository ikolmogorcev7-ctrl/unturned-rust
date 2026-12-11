//! Handwritten synthetic scene-prefix WRITER for the public core0.6.3 readers.
//! No second binary reader, original asset payload or private-core field hack.
//! Scene layout is the existing scene.rs platform19 GameObject/Transform prefix.
use super::super::*;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use unity_rs_core::source::Source;

pub(super) const OWNER: Key = (0, 3);
pub(super) const OWNER_TF: Key = (0, 4);
#[derive(Clone, Default)]
pub(super) struct ReadSpy(Arc<AtomicUsize>);
impl ReadSpy {
    pub fn reset(&self) {
        self.0.store(0, Ordering::Relaxed);
    }
    pub fn reads(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}
struct CountedMemory {
    bytes: Vec<u8>,
    data_start: u64,
    spy: ReadSpy,
}
impl Source for CountedMemory {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_exact_at(&self, offset: u64, output: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset)
            .map_err(|_| io::Error::other("Fixture source offset overflow"))?;
        let end = start
            .checked_add(output.len())
            .ok_or_else(|| io::Error::other("Fixture read end overflow"))?;
        let data = self
            .bytes
            .get(start..end)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "Fixture source bounds"))?;
        if !output.is_empty() && end as u64 > self.data_start {
            self.spy.0.fetch_add(1, Ordering::Relaxed);
        }
        output.copy_from_slice(data);
        Ok(())
    }
}
pub(super) struct Object {
    pub path: i64,
    pub class: i32,
    pub payload: Vec<u8>,
}
pub(super) struct SceneFixture {
    pub objects: Vec<Object>,
    pub resource_root: i64,
}
impl SceneFixture {
    pub fn new() -> Self {
        let mut fixture = Self {
            objects: vec![],
            resource_root: 1,
        };
        fixture.set_game_object(1, "Root", &[2]);
        fixture.set_transform(2, 1, 0, &[4]);
        fixture.set_game_object(3, "Third", &[4, 3480]);
        fixture.set_transform(4, 3, 2, &[]);
        fixture.set_game_object(5, "OtherRoot", &[6]);
        fixture.set_transform(6, 5, 0, &[8]);
        fixture.set_game_object(7, "Third", &[8, 3481]);
        fixture.set_transform(8, 7, 6, &[]);
        fixture.replace(3480, 111, animation_prefix(3));
        fixture.replace(3481, 111, animation_prefix(7));
        fixture
    }
    fn replace(&mut self, path: i64, class: i32, payload: Vec<u8>) {
        if let Some(object) = self.objects.iter_mut().find(|object| object.path == path) {
            object.class = class;
            object.payload = payload;
        } else {
            self.objects.push(Object {
                path,
                class,
                payload,
            });
        }
    }
    pub fn object(&mut self, path: i64) -> &mut Object {
        self.objects
            .iter_mut()
            .find(|object| object.path == path)
            .unwrap()
    }
    pub fn set_game_object(&mut self, path: i64, name: &str, components: &[i64]) {
        let mut out = Vec::new();
        u32(&mut out, components.len() as u32);
        for &component in components {
            pptr(&mut out, component);
        }
        u32(&mut out, 0);
        string(&mut out, name.as_bytes());
        self.replace(path, 1, out);
    }
    pub fn set_transform(&mut self, path: i64, owner: i64, father: i64, children: &[i64]) {
        let mut out = Vec::new();
        pptr(&mut out, owner);
        for value in [0_f32, 0., 0., 1., 0., 0., 0., 1., 1., 1.] {
            out.extend_from_slice(&value.to_le_bytes());
        }
        u32(&mut out, children.len() as u32);
        for &child in children {
            pptr(&mut out, child);
        }
        pptr(&mut out, father);
        self.replace(path, 4, out);
    }
    pub fn bundle(self) -> (BundleReader, ReadSpy) {
        let object_count = self.objects.len();
        let mut classes: BTreeMap<i32, usize> = BTreeMap::new();
        for object in &self.objects {
            let next = classes.len();
            classes.entry(object.class).or_insert(next);
        }
        let mut metadata = b"2022.3.62f3\0".to_vec();
        u32(&mut metadata, 19);
        metadata.push(0);
        u32(&mut metadata, classes.len() as u32);
        let mut ordered: Vec<_> = classes.iter().collect();
        ordered.sort_by_key(|(_, index)| **index);
        for (&class, _) in ordered {
            u32(&mut metadata, class as u32);
            metadata.push(0);
            metadata.extend_from_slice(&(-1_i16).to_le_bytes());
            metadata.extend_from_slice(&[0; 16]);
        }
        u32(&mut metadata, self.objects.len() as u32);
        align4(&mut metadata);
        let mut payloads = Vec::new();
        for object in &self.objects {
            align4(&mut payloads);
            metadata.extend_from_slice(&object.path.to_le_bytes());
            metadata.extend_from_slice(&(payloads.len() as i64).to_le_bytes());
            u32(&mut metadata, object.payload.len() as u32);
            u32(&mut metadata, classes[&object.class] as u32);
            payloads.extend_from_slice(&object.payload);
        }
        u32(&mut metadata, 0);
        u32(&mut metadata, 0);
        u32(&mut metadata, 0);
        metadata.push(0);
        let start = (48 + metadata.len()).div_ceil(16) * 16;
        let end = start + payloads.len();
        let mut bytes = vec![0; 48];
        bytes[8..12].copy_from_slice(&22_u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&(metadata.len() as u32).to_be_bytes());
        bytes[24..32].copy_from_slice(&(end as i64).to_be_bytes());
        bytes[32..40].copy_from_slice(&(start as i64).to_be_bytes());
        bytes.extend_from_slice(&metadata);
        bytes.resize(start, 0);
        bytes.extend_from_slice(&payloads);
        let spy = ReadSpy::default();
        let length = bytes.len() as u64;
        let source = CountedMemory {
            bytes,
            data_start: start as u64,
            spy: spy.clone(),
        };
        let file = SerializedFile::open(Region::new(Arc::new(source), 0, length).unwrap()).unwrap();
        let mut collection = AssetCollection::from_loaded_parts(
            vec![LoadedSerializedFile {
                path: "fixture.assets".into(),
                file,
            }],
            vec![],
        );
        collection
            .rebuild_reference_index(AssetLoadLimits::default())
            .unwrap();
        let containers = HashMap::from([(
            "characters/player_client".into(),
            vec![(0, self.resource_root)],
        )]);
        let bundle = BundleReader {
            collection,
            containers,
            textures: HashMap::new(),
            decoded_texture_bytes: 0,
            _scratch: tempfile::NamedTempFile::new_in(std::env::temp_dir()).unwrap(),
            unity_version: "2022.3.62f3".into(),
            object_count,
            expanded_bytes: length,
        };
        spy.reset();
        (bundle, spy)
    }
}
fn animation_prefix(owner: i64) -> Vec<u8> {
    let mut out = Vec::new();
    pptr(&mut out, owner);
    out.push(1);
    align4(&mut out);
    pptr(&mut out, 0);
    u32(&mut out, 0);
    out
}
fn pptr(out: &mut Vec<u8>, path: i64) {
    u32(out, 0);
    out.extend_from_slice(&path.to_le_bytes());
}
fn u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn string(out: &mut Vec<u8>, value: &[u8]) {
    u32(out, value.len() as u32);
    out.extend_from_slice(value);
    align4(out);
}
fn align4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}
