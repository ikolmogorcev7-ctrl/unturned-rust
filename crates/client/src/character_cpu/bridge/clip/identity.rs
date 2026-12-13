//! A grouped track may pin its joint to exact object identities instead of a
//! cache ordinal. All lookups finish before any curves are sampled.
use super::{PositionOnlyCharacterCache, Record, Result, VectorKind, rotation, vector};
use native_assets::{
    animation_targets::NodeIdentity,
    joint_targets::{self, JointGroup, JointGroupKind},
    rig_source::ObjectIdentity,
};
use serde::{Deserialize, Deserializer, de::Error};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Object {
    serialized_file: String,
    path_id: i64,
    class_id: i32,
    object_bytes: u64,
    object_sha256: String,
}

struct Id(ObjectIdentity);

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let Record(obj) = Record::<Object>::deserialize(d)?;
        let object_sha256 =
            crate::character_cpu::parse_generation(&obj.object_sha256).map_err(D::Error::custom)?;
        Ok(Self(ObjectIdentity {
            serialized_file: obj.serialized_file,
            path_id: obj.path_id,
            class_id: obj.class_id,
            object_bytes: obj.object_bytes,
            object_sha256,
        }))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    transform: Id,
    owner: Id,
}
impl Pair {
    fn identity(&self) -> NodeIdentity<'_> {
        NodeIdentity {
            transform: &self.transform.0,
            owner: &self.owner.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    joint: Record<Pair>,
    parent: Record<Pair>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Node {
    Index(u8),
    Identity(Box<Record<Target>>),
}

pub(super) fn resolve(
    cache: &PositionOnlyCharacterCache,
    generation: [u8; 32],
    rotations: &[Record<rotation::Input>],
    vectors: &[Record<vector::Input>],
) -> Result<[u8; super::MAX_TRACKS]> {
    let mut resolved = [0; super::MAX_TRACKS];
    let mut indices = [0; super::MAX_TRACKS];
    let mut groups = Vec::new();
    let count = rotations.len() + vectors.len();
    let rotations = rotations
        .iter()
        .map(|Record(r)| (&r.node, JointGroupKind::RotationXyzw));
    let vectors = vectors.iter().map(|Record(v)| {
        (
            &v.node,
            match v.kind {
                VectorKind::Translation => JointGroupKind::TranslationXyz,
                VectorKind::Scale => JointGroupKind::ScaleXyz,
            },
        )
    });
    if count > resolved.len() {
        return Err("Too many joint targets".into());
    }
    for (i, (node, kind)) in rotations.chain(vectors).enumerate() {
        match node {
            Node::Index(n) => resolved[i] = *n,
            Node::Identity(target) => {
                if groups.is_empty() {
                    groups
                        .try_reserve_exact(count)
                        .map_err(|_| "Cannot reserve identity targets")?;
                }
                indices[groups.len()] = i;
                let Record(target) = target.as_ref();
                groups.push(JointGroup {
                    node: target.joint.0.identity(),
                    parent: Some(target.parent.0.identity()),
                    kind,
                });
            }
        }
    }
    if !groups.is_empty() {
        let bound = joint_targets::bind(cache, generation, &groups).map_err(|e| e.to_string())?;
        for (i, &original) in indices[..bound.group_count()].iter().enumerate() {
            resolved[original] = bound.get(i).ok_or("Missing resolved joint")?.node;
        }
    }
    // Mixed index/identity duplicates are checked by BoundClip after resolution.
    Ok(resolved)
}
