//! A water volume classifies a real surface hit. Its invisible boundary
//! never stops the ray, and the camera's smoothing is not part of player aim.
use super::*;
use glam::Vec3;
use native_engine::{
    ground::DropWorld,
    inventory::refill::{Action as Change, Attempt, Button, Hit, REACH},
    life::{Life, WaterKind},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct WaterVolume {
    center: [f32; 3],
    size: [f32; 3],
    water: WaterKind,
}

impl WaterVolume {
    pub(super) fn valid(&self) -> bool {
        let size = Vec3::from_array(self.size);
        let center = Vec3::from_array(self.center);
        let bounds = Vec3::from_array(native_engine::POSITION_LIMITS);
        self.water != WaterKind::Empty
            && size.cmpgt(Vec3::ZERO).all()
            && size.cmple(bounds * 2.).all()
            && center.abs().cmple(bounds).all()
    }

    fn contains(&self, point: Vec3) -> bool {
        (point - Vec3::from_array(self.center))
            .abs()
            .cmplt(Vec3::from_array(self.size) * 0.5)
            .all()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Aim<'a> {
    pub origin: Vec3,
    pub direction: Vec3,
    pub world: DropWorld<'a>,
}

impl Aim<'_> {
    pub(super) fn hit(self, panel: &Panel) -> Option<Hit<'static>> {
        let ground = panel.ground.as_ref()?;
        if ground.waters.is_empty() {
            return None;
        }
        let distance = self
            .world
            .first_surface(self.origin, self.direction, REACH)?;
        let point = self.origin + self.direction * distance;
        let submerged = ground
            .waters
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
        self.in_hand
            .and_then(|id| self.state.item(id))
            .is_some_and(|i| self.catalog[&i.kind].details.refill.is_some())
    }

    pub(super) fn try_flask<E>(
        &mut self,
        button: Button,
        hit: Option<Hit<'_>>,
        life: &Life,
        play: impl FnOnce(&str) -> Result<bool, E>,
    ) -> Result<bool, E> {
        if self.mode != Mode::Closed
            || self.changing
            || self.climbing
            || self.using.is_some()
            || !life.alive()
            || self.quick.selected != self.in_hand
        {
            return Ok(false);
        }
        let Some(item) = self.in_hand.and_then(|id| self.state.item(id)) else {
            return Ok(false);
        };
        let Some(clips) = &self.catalog[&item.kind].details.refill else {
            return Ok(false);
        };
        let plan = match self.state.plan_refill(item.id, button, hit) {
            Ok(Attempt::Empty) => return Ok(true),
            Ok(Attempt::Start(plan)) => plan,
            _ => return Ok(false),
        };
        let (clip, completion) = match plan.action() {
            Change::Transfer => (&clips.refill, medical::Completion::Transfer),
            Change::Drink { effect, .. } => (&clips.drink, medical::Completion::Drink(effect)),
        };
        if !play(&clip.action)? {
            return Ok(false);
        }
        let water = plan.commit();
        self.start_use(medical::Use::flask(item, life, clip.ticks, completion));
        self.show_message(MessageScope::Equipment, label(water), Instant::now());
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
