//! A bounded group of locally connected players sharing one simulation.
//! Each seat owns only its carried items. The sole ground table is lent in
//! seat order for the duration of a command. Physics runs once after all seats.
use super::*;
use std::collections::BTreeMap;

mod archive;
mod continuity;
pub(in crate::simulation) mod observation;
pub(in crate::simulation) mod prediction;
pub use archive::{PlayerId, RosterSave};
pub use continuity::MissingInput;
use continuity::SeatView;

pub const MAX_PLAYERS: usize = 8;
pub(super) struct Batch {
    pub last: bool,
    pub first_feet: Option<Vec3>,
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
    identities: Option<Vec<PlayerId>>,
    views: Option<Vec<SeatView>>,
    complete: bool,
    region: Option<crate::regions::Centers>,
}
impl Session {
    fn ready_ground(&self, w: &crate::regions::Window) -> bool {
        let map = self.map.as_ref();
        self.loose.bodies.ready_in(
            w,
            DropWorld {
                boxes: &w.query(crate::regions::Mask::ITEM),
                terrain: map.map(|m| &m.terrain),
                triangles: map.map(|m| &m.triangles),
            },
        )
    }
}

/// Prepare the initial map before opening a group's collision windows.
/// No Nearby item is placed until the correct ITEM masks are available.
pub struct PreparedRoster<'a> {
    session: PreparedSession,
    scenario: &'a Scenario,
    count: usize,
    ids: Option<Vec<PlayerId>>,
}
impl PreparedRoster<'_> {
    pub fn obstacles(&self) -> &crate::Obstacles {
        self.session.obstacles()
    }
    pub fn spawn(&self) -> [f32; 3] {
        self.session.spawn()
    }
    pub fn start(self, window: Option<&crate::regions::Window>) -> Result<Roster, Reject> {
        let Self {
            session,
            scenario,
            count,
            ids,
        } = self;
        if window.is_some_and(|w| {
            Some(w.centers()) != crate::regions::Centers::for_players([session.spawn()])
        }) {
            return Err(Reject::InvalidData);
        }
        let mut game = session.start(window)?;
        if window.is_some_and(|w| !game.ready_ground(w)) {
            return Err(Reject::InvalidData);
        }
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
                    scenario.rules().gestures().unwrap_or_default(),
                ),
            });
        }
        Ok(Roster {
            game,
            others,
            identities: ids,
            views: None,
            complete: true,
            region: window.map(|w| w.centers()),
        })
    }
}
impl Roster {
    pub fn prepare<'a>(
        world: World,
        scenario: &'a Scenario,
        count: usize,
        ids: &[PlayerId],
    ) -> Result<PreparedRoster<'a>, Reject> {
        if !(1..=MAX_PLAYERS).contains(&count) {
            return Err(Reject::InvalidData);
        }
        let ids = if !ids.is_empty() {
            archive::check_ids(ids)?;
            if ids.len() != count {
                return Err(Reject::InvalidData);
            }
            Some(ids.to_vec())
        } else {
            None
        };
        let session = Session::prepare(world, scenario)?;
        Ok(PreparedRoster {
            session,
            scenario,
            count,
            ids,
        })
    }
    pub fn new(world: World, scenario: &Scenario, count: usize) -> Result<Self, Reject> {
        Self::prepare(world, scenario, count, &[])?.start(None)
    }
    pub fn region_request(&self, seat: usize, cmd: Command) -> Option<([f32; 3], [f32; 3])> {
        if !self.complete {
            return None;
        }
        if seat == 0 {
            return Some(self.game.region_request(cmd));
        }
        let g = self.others.get(seat - 1)?;
        Some(self.game.region_request_for(&g.player, &g.life, cmd))
    }
    pub fn uses_regions(&self) -> bool {
        self.region.is_some()
    }
    pub fn tick(&self) -> u64 {
        self.game.world.tick
    }
    pub fn snapshot(&self, seat: usize) -> Option<Snapshot> {
        if !self.complete {
            return None;
        }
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
        self.step_in(sim, tick, commands, None)
    }

    pub fn step_in(
        &mut self,
        sim: &Simulator,
        tick: u64,
        commands: &[Command],
        window: Option<&crate::regions::Window>,
    ) -> Result<(), Reject> {
        self.step_with_events(sim, tick, commands, window).map(drop)
    }

    /// The caller can present the committed results of each seat once.
    /// No result escapes a failed turn, even if a previous seat succeeded.
    pub fn step_with_events(
        &mut self,
        sim: &Simulator,
        tick: u64,
        commands: &[Command],
        window: Option<&crate::regions::Window>,
    ) -> Result<[Option<Events>; MAX_PLAYERS], Reject> {
        let mut events = [const { None }; MAX_PLAYERS];
        if !self.complete
            || self.region.is_some() != window.is_some()
            || self.game.world.checked_end_tick(1) != Ok(tick)
            || commands.len() != self.others.len() + 1
            || commands.iter().any(|c| !c.valid())
        {
            return Err(Reject::InvalidData);
        }
        let inputs = self.resolve_controls(commands);
        let commands = inputs.as_ref();
        let scene = Scene {
            regions: window,
            ..Default::default()
        };
        if let Some(window) = window {
            // Check the whole union before exchanging or advancing any seat.
            let seats = commands.iter().enumerate().map(|(i, &cmd)| {
                self.region_request(i, cmd)
                    .expect("validated roster and command count")
                    .0
            });
            if !window.matches(&self.game.world.obstacles)
                || Some(window.centers()) != crate::regions::Centers::for_players(seats)
                || (Some(window.centers()) != self.region && !self.game.ready_ground(window))
            {
                return Err(Reject::InvalidData);
            }
        }
        if self.others.is_empty() {
            let done = self.game.step(sim, tick, commands[0], &scene)?;
            self.commit_views(commands, &[done.look]);
            self.region = window.map(|w| w.centers());
            events[0] = Some(done);
            return Ok(events);
        }
        // A later seat can fail to respawn. Check the shared destination
        // before any player changes state or lends out the ground.
        if commands
            .iter()
            .zip(std::iter::once(&self.game.life).chain(self.others.iter().map(|g| &g.life)))
            .any(|(c, life)| c.respawn && !life.alive())
        {
            let map = self.game.map.as_ref();
            let movement = window.map(|w| w.query(crate::regions::Mask::PLAYER));
            super::super::respawn_position(
                self.game.spawn_point(),
                DropWorld {
                    boxes: movement
                        .as_ref()
                        .map_or(&self.game.world.obstacles as &dyn crate::BoxSource, |q| q),
                    terrain: map.map(|m| &m.terrain),
                    triangles: map.map(|m| &m.triangles),
                },
            )?;
        }
        self.region = window.map(|w| w.centers());
        self.complete = false;
        let mut batch = Batch {
            last: false,
            first_feet: None,
            changed: false,
            drops: BTreeMap::new(),
        };
        let mut angles = [[0.; 2]; MAX_PLAYERS];
        let first = self
            .game
            .turn(sim, tick, commands[0], &scene, Driver::Group(&mut batch))?;
        angles[0] = first.look;
        events[0] = Some(first);
        for (i, (other, &cmd)) in self.others.iter_mut().zip(&commands[1..]).enumerate() {
            batch.last = i + 2 == commands.len();
            other.exchange(&mut self.game);
            let result = self
                .game
                .turn(sim, tick, cmd, &scene, Driver::Group(&mut batch));
            other.exchange(&mut self.game);
            let done = result?;
            angles[i + 1] = done.look;
            events[i + 1] = Some(done);
        }
        self.commit_views(commands, &angles[..commands.len()]);
        self.complete = true;
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    mod checkpoint;
    use super::*;
    use crate::{
        ground::{GroundAction, GroundRequest},
        inventory::{Action, Place},
    };
    use serde_json::json;

    #[test]
    fn restoring_dense_nearby_does_not_scan_each_item_for_every_body_or_cell() {
        use crate::inventory::restore_work as work;
        let mut results = Vec::new();
        for n in [1_000usize, 10_000] {
            let profile = physical_scenario(n);
            let mut session = Session::new(World::demo(42, 0), &profile).unwrap();
            let ids = session.actor.state.ground_items().map(|i| i.id).collect();
            assert!(session.actor.inventory.project_nearby(&ids).unwrap());
            assert_eq!(session.actor.state.items().len(), n + 1);
            let saved = session.freeze();
            work::take();
            let resumed = saved.restore(&profile).unwrap();
            let cost = work::take();
            assert_eq!(resumed.actor.state.items(), session.actor.state.items());
            assert_eq!(resumed.actor.state.ground_items().count(), n);
            println!("Nearby {n}: lookups, placements, row updates, binary comparisons = {cost:?}");
            results.push((n, cost));
        }
        for (n, cost) in results {
            // One carried item can require a constant number of full scans.
            // Every ground entry here is 1x1 and has a corresponding body.
            assert!(cost[work::ITEM] + cost[work::PLACEMENT] <= 8 * n);
            assert_eq!(cost[work::ROW], n);
            assert!((n..=n * (n.ilog2() as usize + 2)).contains(&cost[work::SEARCH]));
        }
    }

    fn physical_scenario(n: usize) -> Scenario {
        scenario_at(vec![[64., 0., 32.]; n])
    }

    fn scenario_at(positions: Vec<[f32; 3]>) -> Scenario {
        let spawns: Vec<_> = positions.into_iter().map(|position|
            json!({"kind":13,"position":position,"yaw":0.,"quality":80,"fill_percent":100})
        ).collect();
        let p = json!({"schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
            "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false,
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"pivot":[0.,0.,0.],"height":0.18}}],
            "items":[{"id":1,"kind":13,"place":{"page":2,"cell":[0,0]}}],
            "shortcuts":[null,null,null,null,null,null,null,null],"spawns":spawns});
        Scenario::load_detailed(&serde_json::to_vec(&p).unwrap()).unwrap()
    }

    #[test]
    fn first_ground_batch_uses_seat_zero_after_movement_for_every_roster_size() {
        let sim = Simulator::new(2).unwrap();
        // Of 97 spawns, only 96 start falling on the first tick. The last
        // two are equidistant until seat zero moves towards negative Z.
        let mut positions = vec![[0.; 3]; 95];
        positions.extend([[0., 0., 2.], [0., 0., -2.]]);
        let rules = scenario_at(positions);
        let traces = [1, 2, MAX_PLAYERS].map(|seats| {
            let mut world = World::demo(7, 0);
            world.obstacles.clear();
            let mut group = Roster::new(world, &rules, seats).unwrap();
            let mut commands = vec![Command::default(); seats];
            commands[0].axes = [0, 1000];
            let poses = |g: &Roster| {
                [97, 98].map(|id| {
                    let b = g.game.loose.bodies.get(id).unwrap();
                    (b.base, b.rotation)
                })
            };
            let initial = poses(&group);
            assert_eq!(
                [97, 98].map(|id| group.game.loose.bodies.get(id).unwrap().anchor.z),
                [2., -2.]
            );
            group.step(&sim, 1, &commands).unwrap();
            let feet = group.snapshot(0).unwrap().position;
            assert!(feet[2] < 0.);
            let first = poses(&group);
            assert_eq!(group.game.loose.bodies.waiting(), 1);
            commands[0] = Command::default();
            group.step(&sim, 2, &commands).unwrap();
            let second = poses(&group);
            assert_eq!(group.game.loose.bodies.waiting(), 0);
            (feet, initial, first, second)
        });
        let falling = |a: [(Vec3, glam::Quat); 2], b: [(Vec3, glam::Quat); 2]| {
            [0, 1].map(|i| b[i].0.y < a[i].0.y)
        };
        assert_eq!(
            traces.map(|(_, initial, first, second)| (
                falling(initial, first),
                falling(first, second)
            )),
            [([false, true], [true, true]); 3],
        );
        let (_, initial, first, _) = traces[0];
        assert_eq!(first[0], initial[0]);
        assert_eq!(traces[0], traces[1]);
        assert_eq!(traces[0], traces[2]);
    }

    #[test]
    fn one_world_step_per_tick_regardless_of_seat_count() {
        let sim = Simulator::new(2).unwrap();
        let rules = physical_scenario(1);
        for seats in [1, 2, MAX_PLAYERS] {
            let mut reference = World::demo(7, 65);
            reference.tick = 137;
            let mut group = Roster::new(reference.clone(), &rules, seats).unwrap();
            let commands = vec![Command::default(); seats];
            for tick in 138..=227 {
                group.step(&sim, tick, &commands).unwrap();
                Simulator::step_serial(&mut reference);
                assert_eq!(group.game.world(), &reference, "{seats} seats, tick {tick}");
            }
        }
    }

    fn check_reconciliation(n: usize, seats: usize) {
        let rules = physical_scenario(n);
        let mut group = Roster::new(World::demo(7, 0), &rules, seats).unwrap();
        let sim = Simulator::new(4).unwrap();
        let bodies = &mut group.game.loose.bodies;
        for _ in 0..1800 {
            if bodies.waiting() + bodies.awake() == 0 {
                break;
            }
            bodies.step(Some(&sim), DropWorld::default(), Vec3::ZERO, |_| {});
        }
        assert_eq!((bodies.len(), bodies.awake(), bodies.waiting()), (n, 0, 0));
        let initial = bodies.reconciliations;
        let mut commands = vec![Command::default(); seats];
        let seat = seats - 1;
        let id = if seats == 1 { 1 } else { n as u32 + 2 };
        for tick in 1..=4 {
            commands[seat] = Command {
                inventory: Some(Edit {
                    revision: group.snapshot(seat).unwrap().revision,
                    action: Action::Move(
                        id,
                        Place {
                            page: 2,
                            cell: [(tick % 2) as u32, 0],
                            turn: 0,
                        },
                    ),
                }),
                ..Default::default()
            };
            group.step(&sim, tick, &commands).unwrap();
            let actor = if seats == 1 {
                &group.game.actor
            } else {
                &group.others[0].actor
            };
            assert_eq!(
                actor.state.item(id).unwrap().place.unwrap().cell,
                [(tick % 2) as u32, 0]
            );
        }
        let moves = group.game.loose.bodies.reconciliations - initial;
        commands[seat] = Command {
            ground: Some(GroundRequest {
                revision: group.snapshot(seat).unwrap().revision,
                id,
                action: GroundAction::Drop,
            }),
            ..Default::default()
        };
        group.step(&sim, 5, &commands).unwrap();
        let bodies = &group.game.loose.bodies;
        assert!(bodies.get(id).is_some());
        let drops = bodies.reconciliations - initial - moves;
        eprintln!("sleepers={n} seats={seats} personal={moves} drops={drops}");
        assert_eq!((moves, drops), (0, 1));
    }

    #[test]
    fn only_a_real_ground_change_reconciles_sleeping_items() {
        for seats in [1, 2] {
            check_reconciliation(8, seats);
        }
    }
    #[test]
    #[ignore = "large sleeping-ground stress case"]
    fn personal_move_ground_scaling() {
        check_reconciliation(1000, 1);
        check_reconciliation(10000, 2);
    }
}
