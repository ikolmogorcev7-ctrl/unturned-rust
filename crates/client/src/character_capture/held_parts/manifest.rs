//! Version 1 wire types. No unbounded maps, nested arrays or JSON value trees.
use super::{Action, Hook};
use serde::{
    Deserialize, Deserializer,
    de::{self, MapAccess, SeqAccess, Visitor},
};
use std::{fmt, marker::PhantomData, ops::Deref};

pub(super) const NODES: usize = 64;
pub(super) const ITEMS: usize = 512;
pub(super) const KEYS: usize = 1024;
pub(super) const TABLE: usize = 1024;

#[derive(Debug)]
pub(super) struct List<T, const MAX: usize>(pub Vec<T>);
impl<T, const MAX: usize> Deref for List<T, MAX> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

// serde_json supplies no trusted length for arrays. Bound growth while
// decoding, including the first element beyond the cap (skip, never build).
fn push<T, E: de::Error>(v: &mut Vec<T>, value: T, max: usize) -> std::result::Result<(), E> {
    if v.len() == v.capacity() {
        v.try_reserve_exact(v.len().max(4).min(max - v.len()))
            .map_err(E::custom)?;
    }
    v.push(value);
    Ok(())
}
struct Limited<T, const MAX: usize>(PhantomData<T>);
impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Limited<T, MAX> {
    type Value = List<T, MAX>;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "up to {MAX} elements")
    }
    fn visit_seq<A: SeqAccess<'de>>(
        self,
        mut seq: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut v = Vec::new();
        while v.len() < MAX {
            let Some(entry) = seq.next_element()? else {
                return Ok(List(v));
            };
            push(&mut v, entry, MAX)?;
        }
        if seq.next_element::<de::IgnoredAny>()?.is_some() {
            return Err(de::Error::custom("array limit"));
        }
        Ok(List(v))
    }
}
impl<'de, T: Deserialize<'de>, const MAX: usize> Deserialize<'de> for List<T, MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_seq(Limited::<T, MAX>(PhantomData))
    }
}

pub(super) struct Table<T>(pub Vec<(String, T)>);
impl<T> Table<T> {
    pub fn find(&self, key: &str) -> Option<&T> {
        self.0
            .binary_search_by(|(id, _)| id.as_str().cmp(key))
            .ok()
            .map(|n| &self.0[n].1)
    }
}
impl<'de, T: Deserialize<'de>> Visitor<'de> for Table<T> {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bounded resource table")
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> std::result::Result<Self, A::Error> {
        while let Some(k) = map.next_key::<String>()? {
            if self.0.len() == TABLE || k.len() > 32 {
                return Err(de::Error::custom("table limit"));
            }
            push(&mut self.0, (k, map.next_value()?), TABLE)?;
        }
        self.0.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        if self.0.windows(2).any(|p| p[0].0 == p[1].0) {
            return Err(de::Error::custom("duplicate resource"));
        }
        Ok(self)
    }
}
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Table<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_map(Table(Vec::new()))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Index {
    pub schema: u8,
    pub tick_rate: u8,
    pub catalog_sha256: String,
    pub items: List<Item, ITEMS>,
    pub models: Table<FileRef>,
    pub meshes: Table<FileRef>,
    pub materials: Table<Surface>,
    pub textures: Table<Image>,
    pub clips: Table<FileRef>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FileRef {
    pub file: String,
    pub bytes: usize,
    pub sha256: String,
    pub source_sha256: String,
    pub path_id: Option<String>,
    pub guid: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Image {
    pub file: String,
    pub bytes: usize,
    pub sha256: String,
    pub source_sha256: String,
    pub width: usize,
    pub height: usize,
    #[serde(rename = "enableMipMap")]
    pub mip: u8,
    #[serde(rename = "sRGBTexture")]
    pub srgb: u8,
    #[serde(rename = "filterMode")]
    pub filter: u8,
    #[serde(rename = "wrapU")]
    pub wrap_u: u8,
    #[serde(rename = "wrapV")]
    pub wrap_v: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Surface {
    #[serde(deserialize_with = "Option::deserialize")]
    pub texture: Option<String>,
    pub color: [f32; 4],
    pub scale: [f32; 2],
    pub offset: [f32; 2],
    pub mode: u8,
    pub cutoff: f32,
    pub shader: String,
    pub source_sha256: String,
    pub forward: Option<ForwardCutout>,
}

/// Issued by the offline material audit. Bare shader names and export GUIDs
/// cannot identify a program or its keyword variant.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ForwardCutout {
    pub shader_id: String,
    pub shader_sha256: String,
    pub keywords: [String; 1],
    pub source_sha256: String,
}

impl ForwardCutout {
    pub fn applies_to(&self, m: &Surface) -> bool {
        // GPU-056 checked the serialized shader object and all 328 payloads.
        // This permits only the Forward base-color and alpha-test operation.
        self.shader_id == "2648795551334219967"
            && self.shader_sha256
                == "9a4ab7bb4d73cf790077bdf6f4ec500bd0b27ff231e48503f32ea0ec8b865487"
            && self.keywords[0] == "_ALPHATEST_ON"
            && self.source_sha256 == m.source_sha256
            && m.shader == "{fileID: 4800000, guid: eac0bacdd4b6eae4aadd007a332fc67f, type: 3}"
            && m.mode == 1
            && m.texture.is_some()
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    pub id: u16,
    pub guid: String,
    pub r#type: String,
    pub kind: String,
    pub model: String,
    pub instance_name: String,
    pub hook: Hook,
    pub inertia: bool,
    pub animation_source: String,
    pub animation_path_id: String,
    pub actions: List<Slot, 4>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Slot {
    pub name: Action,
    pub enabled: bool,
    pub slot: u8,
    pub clip: String,
    pub duration_ticks: u16,
    pub bindings: List<Option<u8>, NODES>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tree {
    pub nodes: List<Node, NODES>,
    pub empty_lod_slots: u8,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Node {
    pub name: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub parent: Option<u8>,
    pub t: [f32; 3],
    pub r: [f32; 4],
    pub s: [f32; 3],
    #[serde(deserialize_with = "Option::deserialize")]
    pub mesh: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub material: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub lod: Option<u8>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub threshold: Option<f32>,
    #[serde(rename = "particle_anchor")]
    pub _particle_anchor: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shape {
    pub vertices: List<[f32; 3], 8192>,
    pub uv: List<[f32; 2], 8192>,
    pub indices: List<u32, 24576>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub colors_unorm8: Option<List<[u8; 4], 8192>>,
}

pub(super) fn label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}
pub(super) fn bounded<const N: usize>(v: &[f32; N], cap: f32) -> bool {
    v.iter().all(|x| x.abs() <= cap)
}
pub(super) fn unit(q: &[f32; 4]) -> bool {
    (glam::Quat::from_array(*q).length_squared() - 1.).abs() < 1e-4
}
