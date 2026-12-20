//! Numeric, replayable map drops. One rotating record per snapshot keeps
//! packet size independent of map size, including while many bodies fall.
use super::{Actor, DropWorld, ItemId, Reject, Vec3};
use crate::ground::{Dynamics, Release};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct GroundSnapshot {
    pub count: usize,
    pub sample: Option<Sample>,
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
    cursor: ItemId,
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
            bodies.place(&mut actor.state, spawn, shape)?;
        }
        let mut result = Self {
            enabled,
            rules,
            bodies,
            cursor: 0,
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
    pub fn advance(&mut self) {
        self.cursor = self.bodies.following(self.cursor).map_or(0, |b| b.id);
    }
    pub fn snapshot(&self, actor: &Actor) -> Option<GroundSnapshot> {
        if self.bodies.is_empty() && self.ack.is_none() {
            return None;
        }
        let sample = self.bodies.get(self.cursor).and_then(|b| {
            let item = actor.state.ground_item(b.id)?;
            Some(Sample {
                id: item.id,
                kind: item.kind,
                quality: item.quality,
                fill_percent: item.fill_percent,
                base: b.base.to_array(),
                rotation: b.rotation.to_array(),
            })
        });
        Some(GroundSnapshot {
            count: self.bodies.len(),
            sample,
            last_request: self.ack,
        })
    }
}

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
}
