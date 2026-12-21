//! Immutable collision snapshots for the active region and its guard band.
//! A region key is stable across eviction. Local IDs come from the file,
//! never from the filtered list or the order in which the disk finished.
use crate::{
    Aabb, BoxSource, BoxView, Obstacles, REGION_SIZE, RegionCoordinate, region_origin,
    try_region_coordinate,
};
use serde::{Deserialize, Serialize};

pub const REGION_BOX_LIMIT: usize = 512;
// The maximum 10,000 m/s body sweeps 167 m in one 60 Hz tick.
pub const GUARD: u8 = 2;
pub const BASE_LIMIT: usize = 65536;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Mask(u8);
impl Mask {
    pub const PLAYER: Self = Self(1);
    pub const BODY: Self = Self(2);
    pub const ITEM: Self = Self(4);
    pub const AIM: Self = Self(8);
    pub const CAMERA: Self = Self(16);
    pub const ALL: Self = Self(31);

    pub fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}
impl std::ops::BitOr for Mask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}
impl TryFrom<u8> for Mask {
    type Error = &'static str;
    fn try_from(v: u8) -> Result<Self, Self::Error> {
        if v == 0 || v & !Self::ALL.0 != 0 {
            Err("invalid collision mask")
        } else {
            Ok(Self(v))
        }
    }
}
impl From<Mask> for u8 {
    fn from(v: Mask) -> u8 {
        v.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum ColliderId {
    Base(usize),
    Regional(RegionCoordinate, u16),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Collider {
    pub id: u16,
    pub bounds: Aabb,
    pub mask: Mask,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Region {
    pub schema: u8,
    pub key: RegionCoordinate,
    pub colliders: Vec<Collider>,
}
impl RegionCoordinate {
    pub fn checked(point: [f32; 3]) -> Option<Self> {
        try_region_coordinate(point).filter(|k| k.valid())
    }
    pub fn valid(self) -> bool {
        self.x < crate::WORLD_SIZE && self.y < crate::WORLD_SIZE
    }
    pub fn distance(self, other: Self) -> u8 {
        self.x.abs_diff(other.x).max(self.y.abs_diff(other.y))
    }
}
impl Region {
    pub fn valid(&self) -> bool {
        let Some([x, _, z]) = region_origin([self.key.x.into(), self.key.y.into()]) else {
            return false;
        };
        self.schema == 1
            && self.colliders.len() <= REGION_BOX_LIMIT
            && self.colliders.windows(2).all(|p| p[0].id < p[1].id)
            && self.colliders.iter().all(|c| {
                let b = &c.bounds;
                std::slice::from_ref(b).view().within_world()
                    && b.min[0] >= x
                    && b.max[0] <= x + REGION_SIZE
                    && b.min[2] >= z
                    && b.max[2] <= z + REGION_SIZE
            })
    }
}

/// One generation, built off-thread. The caller publishes it only at a tick
/// boundary. Long colliders spanning cells are stored in the stationary base.
pub struct Window {
    pub(crate) center: RegionCoordinate,
    base: Obstacles,
    obstacles: Obstacles,
    masks: Vec<Mask>,
    ids: Vec<ColliderId>,
}
impl Window {
    pub fn new<'a>(
        center: RegionCoordinate,
        base: &Obstacles,
        regions: impl IntoIterator<Item = &'a Region>,
    ) -> Option<Self> {
        if !center.valid() || base.len() > BASE_LIMIT || !base.view().within_world() {
            return None;
        }
        let mut boxes = base.to_vec();
        let mut masks = vec![Mask::ALL; base.len()];
        let mut ids: Vec<_> = (0..base.len()).map(ColliderId::Base).collect();
        let mut last = None;
        for r in regions {
            if r.key.distance(center) > GUARD || !r.valid() || last.is_some_and(|k| k >= r.key) {
                return None;
            }
            last = Some(r.key);
            for c in &r.colliders {
                boxes.push(c.bounds.clone());
                masks.push(c.mask);
                ids.push(ColliderId::Regional(r.key, c.id));
            }
        }
        let obstacles: Obstacles = boxes.into();
        obstacles.view(); // build the index before publication
        Some(Self {
            center,
            base: base.clone(),
            obstacles,
            masks,
            ids,
        })
    }
    pub(crate) fn matches(&self, base: &Obstacles) -> bool {
        self.base == *base
    }
    pub fn center(&self) -> RegionCoordinate {
        self.center
    }
    pub fn id(&self, ordinal: usize) -> Option<ColliderId> {
        self.ids.get(ordinal).copied()
    }
    pub fn query(&self, mask: Mask) -> Query<'_> {
        Query { window: self, mask }
    }
    /// Loose objects may straddle a region seam within interaction range.
    /// Keep the outer guard row for contact queries across their own edges.
    pub(crate) fn supports_item(&self, position: [f32; 3]) -> bool {
        RegionCoordinate::checked(position).is_some_and(|c| c.distance(self.center) < GUARD)
    }
    pub fn active(&self, position: [f32; 3]) -> bool {
        RegionCoordinate::checked(position) == Some(self.center)
    }
}
pub struct Query<'a> {
    window: &'a Window,
    mask: Mask,
}
impl BoxSource for Query<'_> {
    fn view(&self) -> BoxView<'_> {
        self.window
            .obstacles
            .view()
            .filtered(&self.window.masks, self.mask)
    }
}

#[cfg(test)]
mod tests;
