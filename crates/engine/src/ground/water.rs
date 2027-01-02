use super::DropWorld;
use crate::{
    inventory::refill::{Hit, REACH},
    life::WaterKind,
};
use glam::Vec3;
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WaterVolume {
    pub center: [f32; 3],
    pub size: [f32; 3],
    pub water: WaterKind,
}

impl WaterVolume {
    pub fn valid(&self) -> bool {
        let size = Vec3::from_array(self.size);
        let center = Vec3::from_array(self.center);
        let bounds = Vec3::from_array(crate::POSITION_LIMITS);
        self.water != WaterKind::Empty
            && size.cmpgt(Vec3::ZERO).all()
            && size.cmple(bounds * 2.).all()
            && center.abs().cmple(bounds).all()
    }

    pub fn contains(&self, point: Vec3) -> bool {
        (point - Vec3::from_array(self.center))
            .abs()
            .cmplt(Vec3::from_array(self.size) * 0.5)
            .all()
    }
}

#[derive(Clone, Copy)]
pub struct Aim<'a> {
    pub origin: Vec3,
    pub direction: Vec3,
    pub world: DropWorld<'a>,
}

impl Aim<'_> {
    pub fn hit(self, waters: &[WaterVolume]) -> Option<Hit<'static>> {
        if waters.is_empty() {
            return None;
        }
        let distance = self
            .world
            .first_surface(self.origin, self.direction, REACH)?;
        let point = self.origin + self.direction * distance;
        let submerged = waters
            .iter()
            .find(|v| v.contains(point))
            .map_or(WaterKind::Empty, |v| v.water);
        // Current Tutorial contains fuel tanks but no water reserves.
        Some(Hit {
            distance,
            submerged,
            reserve: None,
        })
    }
}
