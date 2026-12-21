//! A bounded group of locally connected players sharing one simulation.
//! Each seat owns only its carried items. The sole ground table is lent in
//! seat order for the duration of a command. Physics runs once after all seats.
use super::*;
use std::collections::BTreeMap;

pub const MAX_PLAYERS: usize = 8;
pub(super) struct Batch {
    pub last: bool,
    pub focus: Vec3,
    pub changed: bool,
    pub drops: BTreeMap<ItemId, (Vec3, f32, Option<ItemId>, u64)>,
}

struct Guest {
    actor: InventoryPlayer,
    life: Life,
    player: Player,
    gestures: crate::gestures::HeldActions,
    ack: Option<(u64, ItemId, bool)>,
}
impl Guest {
    fn exchange(&mut self, game: &mut Session) {
        use std::mem::swap;
        game.actor
            .inventory
            .view
            .state
            .lend_ground(&mut self.actor.inventory.view.state);
        swap(&mut game.actor, &mut self.actor);
        swap(&mut game.life, &mut self.life);
        swap(&mut game.player, &mut self.player);
        swap(&mut game.gestures, &mut self.gestures);
        swap(&mut game.loose.ack, &mut self.ack);
    }
}

pub struct Roster {
    game: Session,
    others: Vec<Guest>,
}
impl Roster {
    pub fn new(world: World, scenario: &Scenario, count: usize) -> Result<Self, Reject> {
        if !(1..=MAX_PLAYERS).contains(&count) {
            return Err(Reject::InvalidData);
        }
        let mut game = Session::new(world, scenario)?;
        let mut others = Vec::with_capacity(count - 1);
        if count > 1 {
            if !game.loose.enabled {
                return Err(Reject::InvalidData);
            }
            game.actor.inventory.view.state.unproject_ground();
        }
        let mut total = game.actor.state.instance_count();
        for _ in 1..count {
            let actor = scenario.spawn_guest(&mut game.actor.inventory.view.state)?;
            total += actor.state.instance_count();
            if total > crate::inventory::MAX_LOCAL_ITEMS {
                return Err(Reject::Full);
            }
            let player = game.map.as_ref().map_or_else(
                || Player::spawn(Session::SPAWN),
                |m| Player::spawn_on_terrain(m.spawn, &m.terrain),
            );
            others.push(Guest {
                actor: actor.into(),
                player,
                life: Life::default(),
                ack: None,
                gestures: crate::gestures::HeldActions::from_definitions(
                    scenario.rules.gestures().unwrap_or_default(),
                ),
            });
        }
        Ok(Self { game, others })
    }
    pub fn tick(&self) -> u64 {
        self.game.world.tick
    }
    pub fn snapshot(&self, seat: usize) -> Option<Snapshot> {
        if seat == 0 {
            return Some(self.game.snapshot());
        }
        let other = self.others.get(seat - 1)?;
        Some(self.game.snapshot_for(
            &other.actor,
            &other.player,
            &other.life,
            &other.gestures,
            other.ack,
        ))
    }
    pub fn step(&mut self, sim: &Simulator, tick: u64, commands: &[Command]) -> Result<(), Reject> {
        if commands.len() != self.others.len() + 1 || commands.iter().any(|c| !c.valid()) {
            return Err(Reject::InvalidData);
        }
        let scene = Scene::default();
        if self.others.is_empty() {
            return self.game.step(sim, tick, commands[0], &scene).map(drop);
        }
        let mut batch = Batch {
            last: false,
            focus: Vec3::from_array(self.game.player.position),
            changed: false,
            drops: BTreeMap::new(),
        };
        self.game
            .turn(sim, tick, commands[0], &scene, Some(&mut batch))?;
        for (i, (other, &cmd)) in self.others.iter_mut().zip(&commands[1..]).enumerate() {
            batch.last = i + 2 == commands.len();
            other.exchange(&mut self.game);
            let result = self.game.turn(sim, tick, cmd, &scene, Some(&mut batch));
            other.exchange(&mut self.game);
            result?;
        }
        Ok(())
    }
}
