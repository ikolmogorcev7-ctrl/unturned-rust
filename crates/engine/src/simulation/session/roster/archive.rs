//! One checkpoint owns the world and every instance. Seat order survives
//! a change of endpoint order because it decides both claims and physics.
use super::super::archive::{SavedButtons, valid_controller};
use super::*;
use std::collections::BTreeSet;

/// Command::valid permits one of these requests per turn. Both
/// successes and refusals occupy that turn. Only successful requests
/// imply allocation, and even then the item may have changed owner.
/// The archive knows the group allocator. A personal observation knows
/// only which instance numbers could ever have been allocated.
pub(super) fn valid_receipts(
    tick: u64,
    ack: Option<(u64, ItemId, bool)>,
    actor: &InventoryPlayer,
    issued: impl Fn(ItemId) -> bool,
) -> bool {
    ack.is_none_or(|(t, id, ok)| (1..=tick).contains(&t) && id != 0 && (!ok || issued(id)))
        && actor.last_binding().is_none_or(
            |crate::simulation::BindingAck(turn, _, id, rejection)| {
                (1..=tick).contains(&turn)
                    && ack.is_none_or(|(t, _, _)| t != turn)
                    && (rejection.is_some() || id.is_none_or(issued))
            },
        )
}

/// Stable identity assigned by the operator. This is not a network credential.
pub type PlayerId = std::num::NonZeroU64;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RosterSave {
    // Live archives cannot shed the region requirement on an intermediate
    // restore. The file decoder verifies the external manifest before restore.
    #[serde(skip)]
    regional: Option<bool>,
    first: PlayerId,
    game: SessionSave,
    guests: Vec<CarriedSeat>,
    // Optional for groups using explicit mouse edges. Historical v5
    // sessions store neither camera angles nor connection information.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    views: Option<Vec<SeatView>>,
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

pub(super) fn check_ids(ids: &[PlayerId]) -> Result<(), Reject> {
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
        Self::prepare(world, scenario, order.len(), order)?.start(None)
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
            regional: Some(self.uses_regions()),
            first: ids[0],
            game: self.game.freeze(),
            guests,
            views: self.views.clone(),
        })
    }
}

impl RosterSave {
    pub fn world(&self) -> &World {
        self.game.world()
    }

    pub fn restore(self, scenario: &Scenario) -> Result<Roster, Reject> {
        self.restore_in(scenario, None)
    }

    /// The caller loads the region union for these positions before
    /// attempting to rebuild collision state. No geometry comes from peers.
    pub fn positions(&self) -> impl Iterator<Item = [f32; 3]> + '_ {
        std::iter::once(self.game.player_position())
            .chain(self.guests.iter().map(|g| g.player.position))
    }

    pub fn restore_in(
        self,
        scenario: &Scenario,
        window: Option<&crate::regions::Window>,
    ) -> Result<Roster, Reject> {
        use Reject::InvalidData;
        if self
            .regional
            .is_some_and(|active| active != window.is_some())
        {
            return Err(InvalidData);
        }
        if let Some(w) = window
            && Some(w.centers()) != crate::regions::Centers::for_players(self.positions())
        {
            return Err(InvalidData);
        }

        if self.guests.len() >= MAX_PLAYERS {
            return Err(InvalidData);
        }
        let ids = std::iter::once(self.first)
            .chain(self.guests.iter().map(|g| g.id))
            .collect::<Vec<_>>();
        check_ids(&ids)?;
        if self
            .views
            .as_ref()
            .is_some_and(|views| self.world().tick == 0 || views.len() != ids.len())
        {
            return Err(InvalidData);
        }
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
        if !valid_receipts(tick, game.loose.ack, &game.actor, issued) {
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
            if !valid_receipts(tick, g.ack, &actor, issued)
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
        if let Some(views) = &self.views {
            let seats = std::iter::once((&game.player, &game.gestures))
                .chain(others.iter().map(|g| (&g.player, &g.gestures)));
            if views
                .iter()
                .zip(seats)
                .any(|(v, (player, gestures))| !v.valid_at(player, gestures))
            {
                return Err(InvalidData);
            }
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
        let movement = window.map(|w| w.query(crate::regions::Mask::PLAYER));
        let world = DropWorld {
            boxes: movement
                .as_ref()
                .map_or(&game.world.obstacles as &dyn crate::BoxSource, |q| q),
            terrain: map.map(|m| &m.terrain),
            triangles: map.map(|m| &m.triangles),
        };
        if players.any(|p| {
            (world.terrain.is_none()
                && (p.position[1] < 0.
                    || (window.is_none() && !crate::simulation::Movement::on_demo_floor(p))))
                || !p.valid_saved_pose(world, map.map_or(&[], |m| m.ladders.as_slice()))
        }) || match window {
            Some(w) => !w.matches(&game.world.obstacles) || !game.ready_ground(w),
            None => !game.loose.bodies.supported_on_map(world),
        } {
            return Err(InvalidData);
        }
        Ok(Roster {
            game,
            others,
            identities: Some(ids),
            views: self.views,
            complete: true,
            region: window.map(|w| w.centers()),
        })
    }
}
