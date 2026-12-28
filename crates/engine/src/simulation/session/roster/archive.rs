//! One checkpoint owns the world and every instance. Seat order survives
//! a change of endpoint order because it decides both claims and physics.
use super::super::archive::{SavedButtons, valid_controller};
use super::*;
use std::collections::BTreeSet;

/// Stable identity assigned by the operator. This is not a network credential.
pub type PlayerId = std::num::NonZeroU64;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RosterSave {
    first: PlayerId,
    game: SessionSave,
    guests: Vec<CarriedSeat>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CarriedSeat {
    id: PlayerId,
    player: Player,
    life: Life,
    gestures: crate::gestures::HeldActions,
    kit: crate::inventory::actor::Kit,
    buttons: SavedButtons,
    ack: Option<(u64, ItemId, bool)>,
}

fn check_ids(ids: &[PlayerId]) -> Result<(), Reject> {
    if !(2..=MAX_PLAYERS).contains(&ids.len())
        || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
    {
        return Err(Reject::InvalidData);
    }
    Ok(())
}

impl Roster {
    pub fn identified(
        world: World,
        scenario: &Scenario,
        order: &[PlayerId],
    ) -> Result<Self, Reject> {
        check_ids(order)?;
        let mut group = Self::new(world, scenario, order.len())?;
        group.identities = Some(order.to_vec());
        Ok(group)
    }
    pub fn checked_end_tick(&self, steps: u64) -> Result<u64, &'static str> {
        self.game.world.checked_end_tick(steps)
    }
    pub fn rules_sha256(&self) -> Option<[u8; 32]> {
        self.game.actor.rules().source_sha256()
    }
    pub fn player_ids(&self) -> Option<&[PlayerId]> {
        self.identities.as_deref()
    }

    pub fn freeze(&self) -> Result<RosterSave, Reject> {
        let ids = self.player_ids().ok_or(Reject::InvalidData)?;
        if !self.complete || ids.len() != self.others.len() + 1 {
            return Err(Reject::InvalidData);
        }
        let cursor = self.game.actor.state.pending_id();
        let guests = self
            .others
            .iter()
            .zip(&ids[1..])
            .map(|(g, &id)| CarriedSeat {
                id,
                player: g.player.clone(),
                life: g.life.clone(),
                gestures: g.gestures.clone(),
                kit: g.actor.freeze().with_cursor(cursor),
                buttons: SavedButtons::capture(&g.actor),
                ack: g.ack,
            })
            .collect();
        Ok(RosterSave {
            first: ids[0],
            game: self.game.freeze(),
            guests,
        })
    }
}

impl RosterSave {
    pub fn world(&self) -> &World {
        self.game.world()
    }

    pub fn restore(self, scenario: &Scenario) -> Result<Roster, Reject> {
        use Reject::InvalidData;
        if self.guests.len() >= MAX_PLAYERS {
            return Err(InvalidData);
        }
        let ids = std::iter::once(self.first)
            .chain(self.guests.iter().map(|g| g.id))
            .collect::<Vec<_>>();
        check_ids(&ids)?;
        let game = self.game.rebuild(scenario, false)?;
        let tick = game.world.tick;
        let primary = &game.actor.state;
        if !game.loose.enabled
            || primary
                .items()
                .iter()
                .any(|i| i.place.is_some_and(|p| p.page == primary.nearby().page))
        {
            return Err(InvalidData);
        }
        let cursor = primary.pending_id();
        let allocation = scenario.group_issued(self.guests.len(), cursor, tick)?;
        let issued = |id| allocation.issued(id);
        if !game.loose.valid_delivery(tick, &issued) {
            return Err(InvalidData);
        }
        // A rejected request may legitimately name an unknown target. Only
        // a successful receipt is evidence that the ID was ever allocated.
        let valid_receipts = |ack: Option<(u64, ItemId, bool)>, actor: &InventoryPlayer| {
            ack.is_none_or(|(t, id, ok)| (1..=tick).contains(&t) && id != 0 && (!ok || issued(id)))
                && actor.last_binding().is_none_or(|a| {
                    (1..=tick).contains(&a.0) && (a.3.is_some() || a.2.is_none_or(issued))
                })
        };
        if !valid_receipts(game.loose.ack, &game.actor) {
            return Err(InvalidData);
        }
        let mut instances = primary
            .items()
            .iter()
            .map(|i| i.id)
            .chain(primary.ground_items().map(|i| i.id))
            .collect::<BTreeSet<_>>();
        if !instances.iter().copied().all(&issued) {
            return Err(InvalidData);
        }
        let mut others = Vec::with_capacity(self.guests.len());
        let ladders = game.map.as_ref().map_or(0, |m| m.ladders.len());
        for g in self.guests {
            if !g.life.valid_at(tick) {
                return Err(InvalidData);
            }
            let mut actor: InventoryPlayer = scenario.spawn()?.into();
            g.buttons.install(&mut actor, g.kit, tick, &g.life, false)?;
            let mut gestures = crate::gestures::HeldActions::from_definitions(
                scenario.rules().gestures().unwrap_or_default(),
            );
            gestures.restore(g.gestures)?;
            if !valid_receipts(g.ack, &actor)
                || !valid_controller(tick, &g.player, &g.life, &gestures, &actor, ladders)
                || actor.state.pending_id() != cursor
                || actor.state.ground_items().next().is_some()
                || actor
                    .state
                    .items()
                    .iter()
                    .any(|i| !issued(i.id) || !instances.insert(i.id))
                || instances.len() > crate::inventory::MAX_LOCAL_ITEMS
            {
                return Err(InvalidData);
            }
            others.push(Guest {
                actor,
                life: g.life,
                player: g.player,
                gestures,
                ack: g.ack,
            });
        }
        let items = primary
            .items()
            .iter()
            .copied()
            .chain(primary.ground_items())
            .chain(
                others
                    .iter()
                    .flat_map(|g| g.actor.state.items().iter().copied()),
            );
        if !allocation.fits(items) {
            return Err(InvalidData);
        }
        let mut players = std::iter::once(&game.player).chain(others.iter().map(|g| &g.player));
        let map = game.map.as_ref();
        let world = DropWorld {
            boxes: &game.world.obstacles,
            terrain: map.map(|m| &m.terrain),
            triangles: map.map(|m| &m.triangles),
        };
        if players.any(|p| {
            (world.terrain.is_none() && !crate::simulation::Movement::on_demo_floor(p))
                || !p.valid_saved_pose(world, map.map_or(&[], |m| m.ladders.as_slice()))
        }) || !game.loose.bodies.supported_on_map(world)
        {
            return Err(InvalidData);
        }
        Ok(Roster {
            game,
            others,
            identities: Some(ids),
            complete: true,
        })
    }
}
