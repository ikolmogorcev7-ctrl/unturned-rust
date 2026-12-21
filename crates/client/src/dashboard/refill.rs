//! A water volume classifies a real surface hit. Its invisible boundary
//! never stops the ray, and the camera's smoothing is not part of player aim.
use super::*;
#[cfg(test)]
use glam::Vec3;
#[cfg(test)]
pub(crate) use native_engine::ground::Aim;
pub(crate) use native_engine::ground::WaterVolume;
use native_engine::life::WaterKind;
#[cfg(test)]
use native_engine::{
    inventory::refill::{Button, Hit},
    life::Life,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Clip {
    pub action: String,
    pub ticks: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Actions {
    pub drink: Clip,
    pub refill: Clip,
}

impl Actions {
    pub fn valid(&self) -> bool {
        [&self.drink, &self.refill]
            .iter()
            .all(|c| !c.action.trim().is_empty() && c.ticks > 0)
    }
}

pub(super) fn label(water: WaterKind) -> &'static str {
    match water {
        WaterKind::Empty => "Empty",
        WaterKind::Clean => "Clean",
        WaterKind::Salty => "Salty",
        WaterKind::Dirty => "Dirty",
    }
}

impl Panel {
    pub(super) fn flask_equipped(&self) -> bool {
        self.held()
            .and_then(|id| self.state.item(id))
            .is_some_and(|i| self.catalog[&i.kind].details.refill.is_some())
    }

    #[cfg(test)]
    pub(super) fn try_flask(&mut self, button: Button, hit: Option<Hit<'_>>, life: &Life) -> bool {
        let Some(rule) = self
            .held()
            .and_then(|id| self.state.item(id))
            .and_then(|i| self.catalog[&i.kind].action())
        else {
            return false;
        };
        let Some(water) = self.actor.inventory.try_flask(rule, button, hit, life) else {
            return false;
        };
        if let Some(water) = water {
            self.present_start(Some(water));
        }
        true
    }
}

#[cfg(test)]
mod tests;
