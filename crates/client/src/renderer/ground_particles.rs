//! Join an authenticated Item with its ground-only particle record once.
//! During a frame use the same published base and turn as the opaque mesh.
use crate::{
    item_billboards::{Camera, Projection},
    item_emitters::{Group, Key},
    item_particles::{Lod, Node, Source, View, Visibility},
};
use glam::{Mat4, Quat, Vec3, Vec4};
use native_engine::inventory::DefinitionId;

#[cfg(test)]
#[path = "ground_particles/tests.rs"]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Item,
    Mismatch,
    LocalPose,
    WorldPose,
    Camera,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ground particles: {self:?}")
    }
}
impl std::error::Error for Error {}

/// Independent catalog / world-prefab provenance. The optional marker is
/// (full hierarchy path, GameObject PathID), not a Unity export fileID.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    pub id: DefinitionId,
    pub asset_guid: &'a str,
    pub prefab: &'a str,
    pub model_guid: &'a str,
    pub root: i64,
    pub marker: Option<(&'a str, i64)>,
    /// Same native correction as dashboard::ground::Collider (zero if absent).
    pub model_offset: Vec3,
}

/// Ground entry from the same authenticated profile as ParticleBank. Supply
/// the complete root-relative translation, in native coordinates, once.
/// This profile has identity child rotations and unit scales through Effect.
#[derive(Clone, Copy, Debug)]
pub struct Effect<'a> {
    pub source: Source<'a>,
    pub prefab: &'a str,
    pub root: i64,
    pub offset_native: Vec3,
}

#[derive(Clone, Copy, Debug)]
pub struct Binding {
    kind: DefinitionId,
    basis: Quat,
    pivot: Vec3,
    emitter: Vec3,
}

fn guid(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        && s.bytes().any(|c| c != b'0')
}

fn path(s: &str) -> bool {
    s.len() <= 256
        && s.split('/').all(|c| {
            !c.is_empty()
                && !c.ends_with(['.', ' '])
                && c.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.- ".contains(&b))
        })
}

/// Pass GroundModels::local_pose(kind) after installing all world overrides.
/// None is valid only when both inputs agree that the item has no emitter.
/// The caller uses the returned Source for Emitters::attach at model creation.
pub fn bind<'a>(
    item: Item<'_>,
    effect: Option<Effect<'a>>,
    local_pose: Option<(Quat, [f32; 3])>,
) -> Result<Option<(Source<'a>, Binding)>, Error> {
    if item.id == 0
        || !guid(item.asset_guid)
        || !guid(item.model_guid)
        || item.asset_guid == item.model_guid
        || item.root == 0
        || !path(item.prefab)
        || !item
            .prefab
            .rsplit_once('/')
            .is_some_and(|(_, file)| file.eq_ignore_ascii_case("Item.prefab"))
    {
        return Err(Error::Item);
    }
    let (anchor, node, e) = match (item.marker, effect) {
        (None, None) => return Ok(None),
        (Some((anchor, node)), Some(e)) => (anchor, node, e),
        _ => return Err(Error::Mismatch),
    };
    let s = e.source;
    if item.id != s.id
        || item.asset_guid != s.asset_guid
        || item.model_guid != s.model_guid
        || !item.prefab.eq_ignore_ascii_case(e.prefab)
        || item.root != e.root
        || s.view != View::Ground
        || node == 0
        || node == item.root
        || s.node != Node::Item(node)
        || !path(anchor)
        || !anchor.starts_with("Item/")
        || anchor != s.anchor
    {
        return Err(Error::Mismatch);
    }
    let (basis, root) = local_pose.ok_or(Error::LocalPose)?;
    let root = Vec3::from_array(root);
    // Match dashboard's collider correction and the admitted profile domain.
    if !basis.is_finite()
        || !basis.is_normalized()
        || !root.is_finite()
        || !item.model_offset.is_finite()
        || item.model_offset.abs().max_element() > 4.
        || !e.offset_native.is_finite()
        || e.offset_native.abs().max_element() > 1024.
    {
        return Err(Error::LocalPose);
    }
    let pivot = root - basis * item.model_offset;
    let emitter = pivot + basis * e.offset_native;
    if !bounded(pivot) || !bounded(emitter) {
        return Err(Error::LocalPose);
    }
    Ok(Some((
        s,
        Binding {
            kind: item.id,
            basis,
            pivot,
            emitter,
        },
    )))
}

// GPU-061 and GPU-063 accept affine matrices bounded by 1e12.
fn bounded(p: Vec3) -> bool {
    p.is_finite() && p.abs().max_element() <= 1e12
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub world_from_node: Mat4,
    pub world_rotation: Quat,
    item_origin: Vec3,
}

impl Binding {
    /// GroundItem.position is Body.base, not the spawn anchor, collider
    /// centre, visual centre or an already transformed GameObject pivot.
    pub fn pose(
        self,
        kind: DefinitionId,
        position: [f32; 3],
        rotation: Quat,
    ) -> Result<Pose, Error> {
        if self.kind != kind {
            return Err(Error::Mismatch);
        }
        let base = Vec3::from_array(position);
        if !bounded(base) || !rotation.is_finite() || !rotation.is_normalized() {
            return Err(Error::WorldPose);
        }
        let item_origin = base + rotation * self.pivot;
        let point = base + rotation * self.emitter;
        if !bounded(item_origin) || !bounded(point) {
            return Err(Error::WorldPose);
        }
        let world_rotation = (rotation * self.basis).normalize();
        Ok(Pose {
            item_origin,
            world_rotation,
            world_from_node: Mat4::from_rotation_translation(world_rotation, point),
        })
    }
}

/// One depth row per validated camera. Use it for every group in this view.
#[derive(Clone, Copy, Debug)]
pub struct Depth(Vec4);

pub fn camera(
    clip_from_world: Mat4,
    projection: Projection,
    extent: [f32; 2],
) -> Result<(Camera, Depth), Error> {
    let camera = Camera::new(clip_from_world, projection, extent).map_err(|_| Error::Camera)?;
    let row = match projection {
        Projection::Perspective => 3,
        Projection::Orthographic => 2,
    };
    Ok((camera, Depth(clip_from_world.row(row))))
}

impl Pose {
    /// Use the attached instance's Lod. The reference belongs to Item,
    /// not Effect. Visibility and tie-breaking remain caller policy.
    pub fn lod_reference(&self, lod: Lod) -> Result<Vec3, Error> {
        let reference = self.item_origin + self.world_rotation * lod.reference_native;
        if bounded(reference) {
            Ok(reference)
        } else {
            Err(Error::WorldPose)
        }
    }

    /// Match GPU-062's increasing clip W (perspective) or Z (orthographic).
    /// Do not divide by W or use camera distance for transparent ordering.
    pub fn group(&self, key: Key, visibility: Visibility, depth: Depth) -> Result<Group, Error> {
        let value = depth.0.dot(self.world_from_node.w_axis);
        if !value.is_finite() {
            return Err(Error::WorldPose);
        }
        Ok(Group {
            key,
            visibility,
            world_from_node: self.world_from_node,
            depth: value,
        })
    }
}
