//! Numeric, replayable map drops. One rotating record per snapshot keeps
//! packet size independent of map size, including while many bodies fall.
use super::{Actor, DropWorld, ItemId, Reject, Vec3};
use crate::ground::{Dynamics, Release};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GroundSnapshot {
    pub count: usize,
    pub sample: Option<Sample>,
    /// None inside the pair means the instance left the ground.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change: Option<(ItemId, Option<Sample>)>,
    pub last_request: Option<(u64, ItemId, bool)>,
}
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Sample {
    pub id: ItemId,
    pub kind: u16,
    pub quality: u8,
    pub fill_percent: u8,
    pub base: [f32; 3],
    pub rotation: [f32; 4],
}
pub(super) struct Loose {
    pub enabled: bool,
    pub rules: crate::inventory::actor::Rules,
    pub bodies: Dynamics,
    pub(super) cursor: ItemId,
    pub(super) recent: std::collections::VecDeque<(ItemId, u8)>,
    pub(super) changed_id: Option<ItemId>,
    pub ack: Option<(u64, ItemId, bool)>,
}
impl Loose {
    pub fn new(actor: &mut Actor) -> Result<Self, Reject> {
        let mut bodies = Dynamics::standalone();
        let enabled = actor.rules().entries().all(|r| r.ground.is_some());
        let rules = actor.rules().clone();
        let mut rng = crate::random::Rng::new(rules.loot_seed().unwrap_or_default());
        for &entry in rules.spawns().unwrap_or_default() {
            let spawn = entry.resolve(&mut rng)?;
            let shape = rules
                .get(spawn.kind)
                .and_then(|r| r.ground)
                .ok_or(Reject::InvalidData)?
                .shape()?;
            actor.place_map_item(&mut bodies, spawn, shape)?;
        }
        let mut result = Self {
            enabled,
            rules,
            bodies,
            cursor: 0,
            recent: Default::default(),
            changed_id: None,
            ack: None,
        };
        if enabled {
            result.sync(actor, Vec3::ZERO, 0., None, DropWorld::default())?;
        }
        result.advance();
        Ok(result)
    }
    pub fn sync(
        &mut self,
        actor: &Actor,
        feet: Vec3,
        yaw: f32,
        manual: Option<ItemId>,
        world: DropWorld<'_>,
    ) -> Result<(), Reject> {
        self.bodies.reconcile(
            &actor.state,
            Release {
                feet,
                yaw,
                manual: &|id| manual == Some(id),
            },
            |id| actor.rules().get(id)?.ground?.shape().ok(),
            |a, b, r| world.settle(a, b, r),
            |_, _, _| {},
        )
    }
    /// Repeat recent ownership changes without interrupting the rotating
    /// baseline. A drop followed by a pickup supersedes the older notice.
    pub fn changed(&mut self, id: ItemId) {
        self.recent.retain(|(old, _)| *old != id);
        if self.recent.len() >= super::roster::MAX_PLAYERS * 3 {
            self.recent.pop_back();
        }
        self.recent.push_front((id, 3));
    }
    pub fn advance(&mut self) {
        self.changed_id = self.recent.pop_front().map(|(id, repeats)| {
            if repeats > 1 {
                self.recent.push_back((id, repeats - 1));
            }
            id
        });
        self.cursor = self.bodies.following(self.cursor).map_or(0, |b| b.id);
    }
    pub fn snapshot(
        &self,
        actor: &Actor,
        ack: Option<(u64, ItemId, bool)>,
        tick: u64,
        feet: Vec3,
    ) -> Option<GroundSnapshot> {
        if self.bodies.is_empty() && ack.is_none() && self.changed_id.is_none() {
            return None;
        }
        let sample = |id| {
            self.bodies.get(id).and_then(|b| {
                let item = actor.state.ground_item(b.id)?;
                Some(Sample {
                    id: item.id,
                    kind: item.kind,
                    quality: item.quality,
                    fill_percent: item.fill_percent,
                    base: b.base.to_array(),
                    rotation: b.rotation.to_array(),
                })
            })
        };
        // Repeat a nearby pose on an otherwise idle change channel.
        // Never skip the baseline or delay a drop/removal. Per-seat and
        // independent of how many snapshots are read in this tick.
        let priority = self.changed_id.or_else(|| {
            if self.bodies.len() <= 60 || !matches!(tick % 15, 0 | 7) {
                return None;
            }
            // Interleave nearest updates with a full round-robin of the
            // local neighbourhood. Cell and within-cell order are stable.
            // Neither pass queues every item or scans the global map.
            const COUNT: usize = 8;
            if tick % 15 == 7 {
                let local = || {
                    self.bodies
                        .candidates(feet)
                        .filter(|b| b.pivot.distance_squared(feet) <= 16. * 16.)
                };
                let n = local().count();
                if n <= COUNT {
                    return None;
                }
                let id = local().nth(((tick / 15) % n as u64) as usize)?.id;
                return (id != self.cursor).then_some(id);
            }
            let mut nearest = [(f32::INFINITY, 0); COUNT];
            let mut n = 0;
            for body in self.bodies.candidates(feet) {
                let distance = body.pivot.distance_squared(feet);
                if distance > 16. * 16. {
                    continue;
                }
                let key = (distance, body.id);
                let i = nearest[..n].partition_point(|p| *p < key);
                if i < COUNT {
                    nearest.copy_within(i..n.min(COUNT - 1), i + 1);
                    nearest[i] = key;
                    n = (n + 1).min(COUNT);
                }
            }
            if n == 0 {
                return None;
            }
            let i = ((tick / 15) % n as u64) as usize;
            (0..n)
                .map(|offset| nearest[(i + offset) % n].1)
                .find(|&id| id != self.cursor)
        });
        Some(GroundSnapshot {
            count: self.bodies.len(),
            sample: sample(self.cursor),
            change: priority.map(|id| (id, sample(id))),
            last_request: ack,
        })
    }
}

#[cfg(test)]
mod load;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Aabb, Simulator, World,
        ground::{GroundAction, GroundRequest},
        inventory::actor::Scenario,
        simulation::{Command, Scene, Session},
    };
    use serde_json::json;
    fn profile() -> serde_json::Value {
        json!({"schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
  "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":11,
    "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.18,0.],"pivot":[0.,0.,0.],"height":0.18}}],
   "items":[], "shortcuts":[null,null,null,null,null,null,null,null],
   "spawns":[{"kind":13,"quality":47,"fill_percent":62,"yaw":0.0,"position":[0.,0.82,-2.]},
   {"kind":13,"quality":100,"fill_percent":100,"yaw":0.0,"position":[0.,0.82,-3.]}]})
    }
    fn session() -> Session {
        let sc = Scenario::load(&serde_json::to_vec(&profile()).unwrap()).unwrap();
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        Session::new(world, &sc).unwrap()
    }
    fn cmd(id: ItemId, revision: u64, action: GroundAction) -> Command {
        Command {
            ground: Some(GroundRequest {
                id,
                revision,
                action,
            }),
            ..Command::default()
        }
    }
    #[test]
    fn ray_results_are_identical_for_local_and_wire_aim() {
        let sim = Simulator::new(1).unwrap();
        for (z, third, wall, expected) in [
            (-3., false, false, true),
            (-5., false, false, false),
            (-5., true, false, true),
            (-5., true, true, false),
            (-7., true, false, false),
        ] {
            let mut p = profile();
            let eyes = crate::Player::spawn([0.; 3]).eye_height();
            let mut drop = p["spawns"][0].clone();
            // The initial fall starts 0.75 m above the spawn anchor.
            drop["position"] = json!([0., eyes - 0.75, z]);
            p["spawns"] = json!([drop]);
            p["catalog"][0]["ground"]["center"] = json!([0., 0., 0.]);
            let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
            let mut world = World::demo(42, 0);
            world.obstacles.clear();
            if wall {
                world.obstacles.push(Aabb {
                    min: [-1., 0., -2.],
                    max: [1., 4., -1.],
                })
            }
            let mut g = Session::new(world, &sc).unwrap();
            let ray =
                crate::ground::InteractionRay::from_player(&g.player, glam::Vec3::NEG_Z, third);
            let scene = crate::ground::DropWorld {
                boxes: &g.world.obstacles,
                ..Default::default()
            };
            let local = ray.item(g.loose.bodies.candidates(ray.eye), None, |a, b| {
                scene.visible(a, b)
            });
            let id = g.snapshot().ground.unwrap().sample.unwrap().id;
            assert_eq!(
                local,
                expected.then_some(id),
                "z={z} third={third} wall={wall}"
            );
            let pick = Command {
                third_person: third,
                ..cmd(id, g.snapshot().revision, GroundAction::Pick)
            };
            let accepted = g
                .step(&sim, 1, pick, &Scene::default())
                .unwrap()
                .inventory
                .unwrap()
                .is_ok();
            assert_eq!(accepted, expected);
        }
    }

    #[test]
    fn priority_pose_does_not_starve_baseline_or_displace_real_changes() {
        let mut p = profile();
        let mut far = p["spawns"][0].clone();
        far["position"] = json!([100., 0., 0.]);
        let mut many = vec![far; 988];
        for i in 0..12 {
            let mut item = p["spawns"][0].clone();
            item["position"] = json!([0., 0., -(13 - i)]);
            many.push(item);
        }
        p["spawns"] = json!(many);
        let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut g = Session::new(World::demo(42, 0), &sc).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        let mut earliest = None;
        let mut near = std::collections::BTreeSet::new();
        for t in 0..2000 {
            g.world.tick = t;
            let burst = g.snapshot().ground.unwrap();
            if (t % 1000 != 0 && t != 7) || t >= 1000 {
                seen.insert(burst.sample.unwrap().id);
                if let Some((id, Some(_))) = burst.change
                    && id > 988
                {
                    if t <= 240 {
                        near.insert(id);
                    }
                    earliest.get_or_insert(t);
                }
            }
            if t == 29 {
                g.loose.changed(2);
            }
            if t == 30 {
                assert_eq!(burst.change.unwrap().0, 2);
            }
            g.loose.advance();
        }
        assert_eq!(earliest, Some(15));
        assert_eq!(near.len(), 12);
        assert_eq!(seen.len(), 1000);
    }
    #[test]
    fn visibility_identity_and_revision_are_owned_by_the_tick() {
        let sim = Simulator::new(1).unwrap();
        let mut g = session();
        let scene = Scene::default();
        let before = g.snapshot();
        let revision = before.revision;
        let first = before.ground.unwrap().sample.unwrap();
        let id = first.id;
        let pick = cmd(id, revision, GroundAction::Pick);
        assert!(
            !Command {
                slot: Some(0),
                ..pick
            }
            .valid()
        );
        assert!(matches!(
            g.step(&sim, 1, cmd(id + 1, revision, GroundAction::Pick), &scene)
                .unwrap()
                .inventory,
            Some(Err(_))
        ));
        g.world.obstacles.push(Aabb {
            min: [-1., 0., -1.1],
            max: [1., 3., -0.9],
        });
        for (tick, intent) in [(2, pick), (3, cmd(id, revision, GroundAction::Nearby))] {
            assert!(matches!(
                g.step(&sim, tick, intent, &scene).unwrap().inventory,
                Some(Err(_))
            ));
        }
        assert_eq!(g.snapshot().revision, revision);
        g.world.obstacles.clear();
        assert!(
            g.step(&sim, 4, pick, &scene)
                .unwrap()
                .inventory
                .unwrap()
                .unwrap()
                .picked_up
        );
        let item = g.actor.state.item(id).unwrap();
        assert_eq!((item.quality, item.fill_percent), (47, 62));
        assert_eq!(g.snapshot().ground.unwrap().count, 1);
        assert!(matches!(
            g.step(&sim, 5, pick, &scene).unwrap().inventory,
            Some(Err(Reject::Stale))
        ));
        assert!(
            g.step(&sim, 6, cmd(id, revision + 1, GroundAction::Drop), &scene)
                .unwrap()
                .inventory
                .unwrap()
                .unwrap()
                .sent_to_ground
        );
        assert_eq!(g.loose.bodies.len(), 2);
        for t in 7..=300 {
            g.step(&sim, t, Command::default(), &scene).unwrap();
        }
        let released = g.loose.bodies.get(id).unwrap();
        assert!(released.base.y.abs() < 0.5);
        assert!(
            g.step(
                &sim,
                301,
                cmd(id, revision + 2, GroundAction::Nearby),
                &scene
            )
            .unwrap()
            .inventory
            .unwrap()
            .unwrap()
            .picked_up
        );
        assert_eq!(g.actor.state.item(id).unwrap().quality, 47);
    }
    #[test]
    fn cannot_take_from_outside_reach_or_behind_the_player() {
        let sim = Simulator::new(1).unwrap();
        let mut g = session();
        let snap = g.snapshot();
        let id = snap.ground.unwrap().sample.unwrap().id;
        for (i, (z, yaw, a)) in [
            (0., 18000, GroundAction::Pick),
            (10., 0, GroundAction::Pick),
            (10., 0, GroundAction::Nearby),
        ]
        .into_iter()
        .enumerate()
        {
            g.player.position[2] = z;
            let request = Command {
                yaw,
                ..cmd(id, snap.revision, a)
            };
            assert!(matches!(
                g.step(&sim, i as u64 + 1, request, &Scene::default())
                    .unwrap()
                    .inventory,
                Some(Err(_))
            ));
            assert_eq!(g.snapshot().revision, snap.revision);
        }
    }
    #[test]
    fn all_map_poses_match_across_worker_counts_while_falling_and_at_rest() {
        let mut data = profile();
        let base = data["spawns"][0].clone();
        data["spawns"] = serde_json::Value::Array(
            (0..160)
                .map(|i| {
                    let mut s = base.clone();
                    s["position"] = json!([i % 16, i % 7 + 1, i / 16]);
                    s
                })
                .collect(),
        );
        let scenario = Scenario::load(&serde_json::to_vec(&data).unwrap()).unwrap();
        let run = |workers| {
            let sim = Simulator::new(workers).unwrap();
            let mut g = Session::new(World::demo(42, 0), &scenario).unwrap();
            let mut positions = Vec::new();
            for tick in 1..=240 {
                g.step(&sim, tick, Command::default(), &Scene::default())
                    .unwrap();
                if [1, 32, 90, 240].contains(&tick) {
                    positions.extend(g.loose.bodies.values().map(|b| (b.id, b.base, b.rotation)));
                }
            }
            assert_eq!(positions.len(), 640);
            positions
        };
        let single = run(1);
        for n in [2, 4, 8] {
            assert_eq!(single, run(n));
        }
    }
    #[test]
    fn malformed_map_rejected_before_publication() {
        for (field, value) in [
            ("kind", json!(777)),
            ("quality", json!(101)),
            ("position", json!([0, 0, 500000])),
        ] {
            let mut doc = profile();
            doc["spawns"][0][field] = value;
            assert!(Scenario::load(&serde_json::to_vec(&doc).unwrap()).is_err())
        }
    }

    #[test]
    fn one_owner_and_one_physics_step_even_with_eight_simultaneous_claims() {
        use crate::simulation::{MAX_PLAYERS, Roster};
        let sc = Scenario::load(&serde_json::to_vec(&profile()).unwrap()).unwrap();
        let make = |n| Roster::new(World::demo(42, 0), &sc, n);
        assert!(make(0).is_err() && make(MAX_PLAYERS + 1).is_err());
        let mut reference = None;
        for workers in [1, 2, 4, 8] {
            let sim = Simulator::new(workers).unwrap();
            for n in [2, 8] {
                let mut g = make(n).unwrap();
                let mut solo = session();
                let id = g.snapshot(0).unwrap().ground.unwrap().sample.unwrap().id;
                assert!(g.snapshot(n).is_none());
                let mut cmds: Vec<_> = (0..n)
                    .map(|i| cmd(id, g.snapshot(i).unwrap().revision, GroundAction::Pick))
                    .collect();
                assert!(g.step(&sim, 1, &cmds[..n - 1]).is_err());
                assert_eq!(g.tick(), 0);
                g.step(&sim, 1, &cmds).unwrap();
                solo.step(&sim, 1, cmds[0], &Scene::default()).unwrap();
                for i in 0..n {
                    let ground = g.snapshot(i).unwrap().ground.unwrap();
                    assert_eq!(ground.last_request, Some((1, id, i == 0)));
                    assert_eq!(ground.count, 1);
                    assert_eq!(ground.sample, solo.snapshot().ground.unwrap().sample);
                }
                cmds.fill(Command::default());
                for i in [1, 0] {
                    let tick = g.tick() + 1;
                    cmds[i] = cmd(id, g.snapshot(i).unwrap().revision, GroundAction::Drop);
                    g.step(&sim, tick, &cmds).unwrap();
                    let ground = g.snapshot(i).unwrap().ground.unwrap();
                    assert_eq!(ground.last_request, Some((tick, id, i == 0)));
                    assert_eq!(ground.count, if i == 0 { 2 } else { 1 });
                    cmds[i] = Command::default();
                }
                let mut seen = false;
                for t in 4..=120 {
                    g.step(&sim, t, &cmds).unwrap();
                    let item = g.snapshot(1).unwrap().ground.unwrap().sample.unwrap();
                    if item.id == id {
                        assert_eq!((item.quality, item.fill_percent), (47, 62));
                        seen = true;
                    }
                }
                assert!(seen);
                let final_state = (g.snapshot(0), g.snapshot(1));
                assert_eq!(
                    reference.get_or_insert_with(|| final_state.clone()),
                    &final_state
                );
            }
        }
    }

    #[test]
    fn numeric_map_drives_spawn_sight_and_physics_without_render_assets() {
        let mut data = profile();
        data["geometry"] = json!({"terrain":{"dimensions":[2,2],"heights":[3,3,3,3],"origin":[-8,-8],"spacing":16},
            "spawn":[0,3,0],"ladders":[],"box_colliders":[[[-1,3,-1.2],[1,6,-0.8]]],"triangle_colliders":[]});
        for s in data["spawns"].as_array_mut().unwrap() {
            s["position"][1] = json!(3.82);
        }
        let make = |data: &serde_json::Value| {
            let scenario = Scenario::load(&serde_json::to_vec(data).unwrap())?;
            Session::new(World::demo(42, 0), &scenario)
        };
        let sim = Simulator::new(1).unwrap();
        let mut g = make(&data).unwrap();
        assert_eq!(g.snapshot().position, [0., 3., 0.]);
        let id = g.snapshot().ground.unwrap().sample.unwrap().id;
        assert!(
            g.step(
                &sim,
                1,
                cmd(id, g.snapshot().revision, GroundAction::Pick),
                &Scene::default()
            )
            .unwrap()
            .inventory
            .unwrap()
            .is_err()
        );
        data["geometry"]["box_colliders"] = json!([]);
        let mut g = make(&data).unwrap();
        assert!(
            g.step(
                &sim,
                1,
                cmd(id, g.snapshot().revision, GroundAction::Pick),
                &Scene::default()
            )
            .unwrap()
            .inventory
            .unwrap()
            .unwrap()
            .picked_up
        );
        for bad in [
            json!({"terrain":{"heights":[]}}),
            json!({"spawn":[0,0,500]}),
            json!({"box_colliders":[[[-1,3,-1],[1,5,1]]]}),
        ] {
            let mut corrupted = data.clone();
            for (key, value) in bad.as_object().unwrap() {
                corrupted["geometry"][key] = value.clone();
            }
            assert!(make(&corrupted).is_err());
        }
    }

    #[test]
    fn guest_quick_slots_refer_to_fresh_instances_and_drop_sources_stay_separate() {
        let mut data = profile();
        data["items"] = json!([{"id":7,"kind":13,"place":{"page":2,"cell":[0,0]}}]);
        data["shortcuts"][0] = json!(7);
        let scenario = Scenario::load(&serde_json::to_vec(&data).unwrap()).unwrap();
        let mut group = crate::simulation::Roster::new(World::demo(42, 0), &scenario, 2).unwrap();
        let sim = Simulator::new(1).unwrap();
        let slot = Command {
            slot: Some(2),
            ..Command::default()
        };
        group.step(&sim, 1, &[slot, slot]).unwrap();
        let a = group.snapshot(0).unwrap();
        let b = group.snapshot(1).unwrap();
        assert_eq!(a.held, Some(7));
        let other = b.held.unwrap();
        assert!(other > 9);
        let drop0 = cmd(7, a.revision, GroundAction::Drop);
        let drop1 = cmd(other, b.revision, GroundAction::Drop);
        group.step(&sim, 2, &[drop1, drop0]).unwrap();
        for i in 0..2 {
            let item = group.snapshot(i).unwrap().ground.unwrap();
            assert_eq!(item.count, 2);
            assert!(!item.last_request.unwrap().2);
        }
        group.step(&sim, 3, &[drop0, drop1]).unwrap();
        let mut notices = Vec::new();
        for tick in 3..=8 {
            if tick > 3 {
                group.step(&sim, tick, &[Command::default(); 2]).unwrap();
            }
            let ground = group.snapshot(0).unwrap().ground.unwrap();
            assert_eq!(ground.count, 4);
            let (id, update) = ground.change.unwrap();
            assert_eq!(update.unwrap().id, id);
            notices.push(id);
        }
        notices.sort_unstable();
        assert_eq!(notices, [7, 7, 7, other, other, other]);
    }
}
