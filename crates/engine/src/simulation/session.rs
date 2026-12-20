//! One player, one input sample per tick. The driver supplies time and a validated
//! scene. Commands contain intentions only, never resulting positions or item effects.
use super::Movement;
use crate::{
    Player, PlayerInput, PlayerStance, Simulator, World,
    ground::{Aim, DropWorld, WaterVolume},
    inventory::{
        ItemId, Reject,
        actor::{Actor, Buttons, Scenario},
        equipment::Change,
        use_action::Outcome,
    },
    ladder::{LadderInput, LadderVolume},
    life::{Environment, Life, Vitals},
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

/// Fixed-size wire-safe controls. All orientation fields are in hundredths of degrees.
/// Axes are thousandths of full deflection. Slot indices start at zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Command {
    pub axes: [i16; 2],
    pub yaw: i16,
    pub pitch: i16,
    pub stance: PlayerStance,
    pub sprint: bool,
    pub jump: bool,
    pub primary: bool,
    pub secondary: bool,
    pub slot: Option<u8>,
}
impl Command {
    pub fn valid(self) -> bool {
        self.axes.into_iter().all(|v| v.unsigned_abs() <= 1000)
            && self.yaw.unsigned_abs() <= 18000
            && self.pitch.unsigned_abs() <= 9000
            && self.slot.is_none_or(|n| n < 10)
    }
    fn direction(self) -> (PlayerInput, LadderInput, Vec3) {
        let yaw = (f32::from(self.yaw) * 0.01).to_radians();
        let pitch = (f32::from(self.pitch) * 0.01).to_radians();
        let (s, c) = yaw.sin_cos();
        let [right, forward] = self.axes.map(|v| f32::from(v) * 0.001);
        let input = PlayerInput {
            wish_direction: [right * c + forward * s, right * s - forward * c],
            sprint: self.sprint,
            jump: self.jump,
        };
        let ladder = LadderInput {
            view_forward: [s, -c],
            forward,
        };
        (
            input,
            ladder,
            Vec3::new(s * pitch.cos(), pitch.sin(), -c * pitch.cos()),
        )
    }
}

#[derive(Default)]
pub struct Scene<'a> {
    pub regions: Option<&'a crate::regions::Window>,
    pub terrain: Option<&'a crate::terrain::HeightField>,
    pub triangles: Option<&'a crate::collision::StaticTriangleScene>,
    pub ladders: &'a [LadderVolume],
    pub waters: &'a [WaterVolume],
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Snapshot {
    pub tick: u64,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub stance: PlayerStance,
    pub climbing: bool,
    pub vitals: Vitals,
    pub revision: u64,
    pub held: Option<ItemId>,
    pub using: Option<ItemId>,
}

#[derive(Debug)]
pub struct Events {
    pub jumped: bool,
    pub fractured: bool,
    pub started: bool,
    pub outcome: Outcome,
    pub equipment: Change,
}

pub struct Session {
    world: World,
    actor: Actor,
    player: Player,
    life: Life,
    buttons: Buttons,
}
impl Session {
    pub fn new(world: World, scenario: &Scenario) -> Result<Self, Reject> {
        world.validate().map_err(|_| Reject::InvalidData)?;
        Ok(Self {
            world,
            actor: scenario.spawn()?,
            player: Player::spawn([0.; 3]),
            life: Life::default(),
            buttons: Buttons::default(),
        })
    }
    pub fn actor(&self) -> &Actor {
        &self.actor
    }
    pub fn into_world(self) -> World {
        self.world
    }
    pub fn world(&self) -> &World {
        &self.world
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            tick: self.world.tick,
            position: self.player.position,
            velocity: self.player.velocity,
            stance: self.player.stance(),
            climbing: self.player.is_climbing(),
            vitals: self.life.vitals(),
            revision: self.actor.state.revision(),
            held: self.actor.in_hand,
            using: self.actor.using.as_ref().map(|u| u.id()),
        }
    }

    /// Reject the whole input before changing any counter, latch, world or inventory.
    pub fn step(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
    ) -> Result<Events, Reject> {
        if self.world.tick >= u64::MAX - 1
            || tick != self.world.tick + 1
            || !command.valid()
            || scene.regions.is_some_and(|window| {
                !window.active(self.player.position) || !window.matches(&self.world.obstacles)
            })
            || scene.triangles.is_some() != scene.terrain.is_some()
        {
            return Err(Reject::InvalidData);
        }
        let (input, ladder, dir) = command.direction();
        if self.life.alive() {
            if let Some(slot) = command.slot
                && self.actor.can_select()
            {
                self.actor.quick.toggle(usize::from(slot));
            }
            self.player.request_stance(command.stance);
            let target = self.actor.equipped_target();
            self.buttons.input(command.primary, target, &self.life);
            self.buttons
                .secondary(command.secondary, target, &self.life);
        }
        let environment = Environment::from_height(self.player.position[1], 0.);
        let movement = Movement::begin(&mut self.life, &self.player, input, environment);
        let movement_query = scene.regions.map(|w| w.query(crate::regions::Mask::PLAYER));
        let aim_query = scene.regions.map(|w| w.query(crate::regions::Mask::AIM));
        let world = DropWorld {
            boxes: movement_query
                .as_ref()
                .map_or(&self.world.obstacles as &dyn crate::BoxSource, |q| q),
            terrain: scene.terrain,
            triangles: scene.triangles,
        };
        movement.advance(
            &mut self.player,
            world,
            ladder,
            if self.actor.using.is_some() {
                &[]
            } else {
                scene.ladders
            },
        );
        if scene.terrain.is_none() {
            Movement::constrain_floor(&mut self.player);
        }
        let moved = movement.finish(&mut self.life, &self.player);
        self.actor.set_climbing(self.player.is_climbing());
        let use_events = self
            .buttons
            .step(&mut self.actor, &mut self.life, tick, true, || {
                Aim {
                    world: DropWorld {
                        boxes: aim_query.as_ref().map_or(world.boxes, |q| q),
                        ..world
                    },
                    origin: Vec3::from_array(self.player.position)
                        + Vec3::Y * self.player.eye_height(),
                    direction: dir,
                }
                .hit(scene.waters)
            });
        let equipment = self
            .actor
            .step_equipment(&mut self.buttons, &self.life, tick);
        if let Some(window) = scene.regions {
            sim.step_active(&mut self.world, window);
        } else {
            sim.step(&mut self.world);
        }
        Ok(Events {
            jumped: moved.jumped,
            fractured: moved.fractured,
            started: use_events.started,
            outcome: use_events.outcome,
            equipment,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session() -> Session {
        let rules = Scenario::load(
            br#"{
 "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
 "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":30,
 "action":{"consume":{"ticks":322,"effect":{"food":55}}}}],
 "items":[{"kind":13,"id":1,"place":{"page":2,"cell":[0,0]}}],
 "shortcuts":[1,null,null,null,null,null,null,null]}"#,
        )
        .unwrap();
        Session::new(World::demo(11, 1024), &rules).unwrap()
    }
    #[test]
    fn invalid_inputs_never_partially_commit() {
        let sim = Simulator::new(1).unwrap();
        let mut owner = session();
        let before = owner.snapshot();
        let checksum = owner.world().checksum();
        for (tick, cmd) in [
            (0, Command::default()),
            (2, Command::default()),
            (
                1,
                Command {
                    slot: Some(10),
                    ..Default::default()
                },
            ),
            (
                1,
                Command {
                    pitch: i16::MIN,
                    ..Default::default()
                },
            ),
            (
                1,
                Command {
                    axes: [0, 1001],
                    ..Default::default()
                },
            ),
        ] {
            assert!(owner.step(&sim, tick, cmd, &Scene::default()).is_err());
            assert_eq!(owner.snapshot(), before);
            assert_eq!(checksum, owner.world().checksum());
        }
    }
    #[test]
    fn independent_server_commands_match_across_workers_and_snapshots() {
        let mut baseline = None;
        for n in [1, 2, 4, 8] {
            let mut owner = session();
            let sim = Simulator::new(n).unwrap();
            let mut starts = Vec::new();
            let mut ends = Vec::new();
            let mut trace = Vec::new();
            for tick in 1..=433 {
                let cmd = Command {
                    slot: (tick == 1).then_some(2),
                    axes: [0, 250],
                    jump: tick == 15,
                    primary: (61..=65).contains(&tick),
                    ..Default::default()
                };
                let events = owner.step(&sim, tick, cmd, &Scene::default()).unwrap();
                if events.started {
                    starts.push(tick)
                }
                if matches!(events.outcome, Outcome::Consumed(_)) {
                    ends.push(tick)
                }
                if tick % 7 == 0 {
                    trace.push((owner.snapshot(), owner.world().checksum()));
                }
            }
            assert_eq!((starts.len(), ends.len()), (1, 1));
            assert!(ends[0] > starts[0] + 322);
            assert!(owner.actor().state.items().is_empty());
            assert!(owner.snapshot().position[2] < 0.);
            if let Some(b) = &baseline {
                assert_eq!(b, &trace)
            } else {
                baseline = Some(trace)
            }
        }
    }
}
