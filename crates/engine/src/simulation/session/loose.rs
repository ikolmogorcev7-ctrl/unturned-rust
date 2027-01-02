//! Numeric, replayable map drops. One rotating record per snapshot keeps
//! packet size independent of map size, including while many bodies fall.
use super::items::ItemSession;
use super::{Actor, DropWorld, ItemId, Reject, Vec3};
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
#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub id: ItemId,
    pub kind: u16,
    pub quality: u8,
    pub fill_percent: u8,
    pub water: crate::life::WaterKind,
    pub base: [f32; 3],
    pub rotation: [f32; 4],
}
impl Sample {
    pub(super) fn from_body(item: crate::inventory::Item, b: &crate::ground::Body) -> Self {
        debug_assert_eq!(item.id, b.id);
        Self {
            id: item.id,
            kind: item.kind,
            quality: item.quality,
            fill_percent: item.fill_percent,
            water: item.water,
            base: b.base.to_array(),
            rotation: b.rotation.to_array(),
        }
    }
}
/// One outstanding position per ID, with a bound independent of elapsed
/// session time. A new state for the same ID replaces its pending repeats.
#[derive(Default)]
pub(super) struct Changes {
    order: std::collections::VecDeque<ItemId>,
    remaining: std::collections::BTreeMap<ItemId, u8>,
}
impl Changes {
    const LIMIT: usize = crate::inventory::MAX_LOCAL_ITEMS;
    pub(super) fn accepts(&self, id: ItemId) -> bool {
        self.order.len() < Self::LIMIT || self.remaining.contains_key(&id)
    }
    fn publish(&mut self, id: ItemId) {
        debug_assert!(self.accepts(id));
        if self.remaining.insert(id, 3).is_none() {
            self.order.push_back(id);
        }
    }
    fn advance(&mut self) -> Option<ItemId> {
        let id = self.order.pop_front()?;
        let n = self.remaining.get_mut(&id).expect("queued change");
        if *n > 1 {
            *n -= 1;
            self.order.push_back(id);
        } else {
            self.remaining.remove(&id);
        }
        Some(id)
    }
    pub(super) fn freeze(&self) -> std::collections::VecDeque<(ItemId, u8)> {
        self.order
            .iter()
            .map(|&id| (id, self.remaining[&id]))
            .collect()
    }
    pub(super) fn resume(data: std::collections::VecDeque<(ItemId, u8)>) -> Result<Self, Reject> {
        if data.len() > Self::LIMIT {
            return Err(Reject::InvalidData);
        }
        let mut result = Self::default();
        for (id, n) in data {
            if id == 0 || !(1..=3).contains(&n) || result.remaining.insert(id, n).is_some() {
                return Err(Reject::InvalidData);
            }
            result.order.push_back(id);
        }
        Ok(result)
    }
}

pub(super) struct Loose {
    pub enabled: bool,
    pub rules: crate::inventory::actor::Rules,
    pub bodies: ItemSession,
    pub(super) cursor: ItemId,
    pub(super) recent: Changes,
    pub(super) changed_id: Option<ItemId>,
    pub ack: Option<(u64, ItemId, bool)>,
}
impl Loose {
    pub fn empty(actor: &Actor) -> Self {
        Self {
            bodies: ItemSession::default(),
            enabled: actor.rules().physical_ground(),
            rules: actor.rules().clone(),
            cursor: 0,
            recent: Default::default(),
            changed_id: None,
            ack: None,
        }
    }

    pub fn initialize(
        &mut self,
        actor: &mut Actor,
        feet: Vec3,
        world: DropWorld<'_>,
        complete_map: bool,
    ) -> Result<(), Reject> {
        let rules = &self.rules;
        let mut rng = crate::random::Rng::new(rules.loot_seed().unwrap_or_default());
        for &entry in rules.spawns().unwrap_or_default() {
            let shape = rules
                .get(entry.kind)
                .and_then(|r| r.ground)
                .ok_or(Reject::InvalidData)?
                .shape()?;
            self.bodies.place(actor, entry, shape, &mut rng)?;
        }
        if self.enabled {
            self.bodies.initialize_in(
                actor,
                feet,
                world,
                complete_map,
                |id| actor.rules().get(id)?.ground?.shape().ok(),
                |_, _| {},
            )?;
        }
        self.advance();
        Ok(())
    }
    /// Repeat recent ownership changes without interrupting the rotating
    /// baseline. A drop followed by a pickup supersedes the older notice.
    pub fn changed(&mut self, id: ItemId) {
        self.recent.publish(id);
    }
    pub fn advance(&mut self) {
        self.changed_id = self.recent.advance();
        self.cursor = self.bodies.following(self.cursor).map_or(0, |b| b.id);
    }
    /// The rotating sample must point at a live body. Changes may refer
    /// to removed bodies, but never to numbers the allocator skipped.
    pub(super) fn valid_delivery(&self, tick: u64, issued: &impl Fn(ItemId) -> bool) -> bool {
        let sample = if self.bodies.is_empty() {
            self.cursor == 0
        } else {
            self.bodies.get(self.cursor).is_some()
        };
        sample
            && match self.changed_id {
                None => self.recent.order.is_empty(),
                Some(id) => {
                    tick != 0 && issued(id) && self.recent.order.iter().copied().all(issued)
                }
            }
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
                Some(Sample::from_body(item, b))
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
    fn aimed_pickup_follows_the_current_player_even_with_unchanged_id_and_revision() {
        use crate::{
            Player,
            simulation::{ItemCommand, ItemView, TurnInput},
        };
        let mut data = profile();
        data["spawns"].as_array_mut().unwrap().truncate(1);
        data["spawns"][0]["position"] = json!([0., 0.82, -10.]);
        let sc = Scenario::load(&serde_json::to_vec(&data).unwrap()).unwrap();
        let mut world = World::demo(42, 0);
        world.obstacles.clear();
        let mut g = Session::new(world, &sc).unwrap();
        let revision = g.actor.state.gameplay_revision();
        let request = GroundRequest {
            id: 1,
            revision,
            action: GroundAction::Pick,
        };
        let scene = DropWorld::default();
        let input = TurnInput::looking(0., 0.);
        let original = Player::spawn([0., 0., -8.]);
        let controls = input.aiming(&g.life, None, None, scene);
        let sample = |player| {
            controls.sight(player).view.item(
                g.loose.bodies.candidates(Vec3::from_array(player.position)),
                None,
                |_, _| true,
            )
        };
        assert_eq!(sample(&original), Some(1));
        let far = Player::spawn([0.; 3]);
        assert_eq!(sample(&far), None);
        // Keep the original controls after moving. No mutating API accepts
        // a previously sampled ray or an externally supplied eye.
        let mut take = |player: &Player| {
            g.actor.item_command(
                Some(&mut g.loose.bodies),
                ItemCommand::Ground(request, Some(ItemView::aimed(player, controls, &[], scene))),
            )
        };
        assert!(take(&far).pickup.is_none());
        let other = Player::spawn(original.position);
        let picked = take(&other);
        assert!(picked.pickup.is_some());
        assert!(g.loose.bodies.get(1).is_none());
        assert!(g.actor.state.item(1).is_some());
        assert_eq!(g.actor.state.gameplay_revision(), revision + 1);
    }

    #[test]
    fn commits_do_not_depend_on_consuming_the_presentation_receipt() {
        use crate::simulation::{ItemCommand, ItemView};
        let mut game = session();
        let id = 1;
        let feet = Vec3::ZERO;
        let sight = DropWorld::default();
        let before = *game.loose.bodies.get(id).unwrap();
        let revision = game.actor.state.gameplay_revision();
        let take = |revision| {
            ItemCommand::Ground(
                GroundRequest {
                    id,
                    revision,
                    action: GroundAction::Nearby,
                },
                Some(ItemView::nearby(&game.player, sight)),
            )
        };
        let mut run = |cmd| game.actor.item_command(Some(&mut game.loose.bodies), cmd);
        let refused = run(take(revision + 1));
        assert!(matches!(refused.response.edit, Some(Err(Reject::Stale))));
        assert!(refused.pickup.is_none());
        let accepted = run(take(revision));
        assert_eq!(accepted.pickup.unwrap().anchor, before.anchor);
        let retry = run(take(revision));
        assert!(matches!(retry.response.edit, Some(Err(Reject::Stale))));
        assert!(retry.pickup.is_none());
        assert!(game.loose.bodies.get(id).is_none());
        assert!(game.actor.state.item(id).is_some());
        // Ignore the drop receipt completely, as a headless client may do.
        let release = GroundRequest {
            revision: game.actor.state.gameplay_revision(),
            id,
            action: GroundAction::Drop,
        };
        game.actor.item_command(
            Some(&mut game.loose.bodies),
            ItemCommand::Ground(release, None),
        );
        let sim = Simulator::new(1).unwrap();
        let passes = game.loose.bodies.reconciliations;
        crate::simulation::GroundTick {
            bodies: &mut game.loose.bodies,
            yaw: 0.,
            legacy: None,
            updates: None,
        }
        .finish(1, &game.actor, feet, &sim, sight, None)
        .unwrap();
        assert_eq!(game.loose.bodies.reconciliations, passes + 1);
        let dropped = *game.loose.bodies.get(id).unwrap();
        assert_eq!(game.loose.bodies.len(), 2);
        let (offset, _) =
            crate::ground::scatter(id, game.actor.state.gameplay_revision(), 0., false);
        assert_eq!(dropped.anchor, sight.settle(feet, offset, 0.18));
        assert_eq!(game.actor.state.ground_item(id).unwrap().quality, 47);
        let mut updates = vec![crate::simulation::BodyUpdate::Reset];
        crate::simulation::GroundTick {
            bodies: &mut game.loose.bodies,
            yaw: 1.,
            legacy: None,
            updates: Some(&mut updates),
        }
        .finish(2, &game.actor, Vec3::X, &sim, sight, None)
        .unwrap();
        assert_eq!(game.loose.bodies.reconciliations, passes + 1);
        assert!(!updates.is_empty());
        assert!(
            updates
                .iter()
                .all(|u| matches!(u, crate::simulation::BodyUpdate::Moved { .. }))
        );
        assert_eq!(game.loose.bodies.get(id).unwrap().anchor, dropped.anchor);
        assert_eq!(dropped.appeared, 1);
        assert_eq!(game.loose.bodies.get(id).unwrap().appeared, 1);
    }

    #[test]
    fn regional_edge_drop_and_older_escaped_flight_keep_the_same_pickable_item() {
        let sim = Simulator::new(1).unwrap();
        for (origin, spawn, sign, half) in [
            (-4095.875, -4095.45, -1., 0.05),
            (4093.875, 4095.45, 1., 0.01),
            (0., 1.55, 1., 0.01),
            (0., 0.45, -1., 0.05),
        ] {
            let mut data = profile();

            data["spawns"] = json!([]);
            data["items"] = json!([{"id":2,"kind":13,"place":{"page":2,"cell":[0,0]}}]);
            data["catalog"][0]["ground"] =
                json!({"half":[half,half,half],"center":[0,0,0],"height":0.05,"pivot":[0,0,0]});
            data["geometry"] = json!({"spawn":[spawn,0.,1.],
                 "terrain":{"origin":[origin,0.],"spacing":1.,"dimensions":[3,3],"heights":vec![0.;9]},
                 "box_colliders":[],"triangle_colliders":[],"ladders":[]});
            let sc = Scenario::load(&serde_json::to_vec(&data).unwrap()).unwrap();
            let prepared = Session::prepare(World::demo(42, 0), &sc).unwrap();
            let key = crate::RegionCoordinate::checked(prepared.spawn()).unwrap();
            let window = crate::regions::Window::new(key, prepared.obstacles(), []).unwrap();
            let scene = Scene {
                regions: Some(&window),
                ..Default::default()
            };
            let mut game = prepared.start(Some(&window)).unwrap();
            let mut drop = cmd(2, game.snapshot().revision, GroundAction::Drop);
            drop.yaw = if sign > 0. { 9000 } else { -9000 };
            game.step(&sim, 1, drop, &scene)
                .unwrap()
                .inventory
                .unwrap()
                .unwrap();
            let saved = serde_json::to_value(game.freeze()).unwrap();
            for (old, parked) in [(false, false), (true, false), (true, true)] {
                let mut value = saved.clone();
                if old {
                    for field in ["center", "anchor"] {
                        value["physics"]["active"][0]["fall"][field][0] =
                            json!(spawn + sign * 0.625);
                    }
                }
                if parked {
                    let physics = &mut value["physics"];
                    let mut motion = physics["active"].as_array_mut().unwrap().remove(0);
                    let turn: glam::Quat =
                        serde_json::from_value(motion["fall"]["turn"].clone()).unwrap();
                    let extent = (glam::Mat3::from_quat(turn).abs() * glam::Vec3::splat(half)).y;
                    motion["asleep"] = json!(true);
                    motion["fall"]["center"][1] = json!(-crate::POSITION_LIMITS[1] + extent);
                    motion["fall"]["velocity"] = json!([0., 0., 0.]);
                    motion["fall"]["quiet"] = json!(18);
                    physics["sleeping"] = json!([motion]);
                }
                let snapshot: crate::simulation::SessionSave =
                    serde_json::from_value(value).unwrap();
                let mut loaded = snapshot.restore(&sc).unwrap();
                let before = loaded.snapshot().ground.unwrap().sample.unwrap();
                assert!(window.supports_item(before.base));
                loaded.step(&sim, 2, Command::default(), &scene).unwrap();
                let after = loaded.snapshot().ground.unwrap().sample.unwrap().base[1];
                if parked {
                    assert!(after.abs() < 0.25);
                } else {
                    assert!(after < before.base[1]);
                }
                for t in 3..=600 {
                    loaded.step(&sim, t, Command::default(), &scene).unwrap();
                    if t == 180 || t == 600 {
                        let drop = loaded.snapshot().ground.unwrap().sample.unwrap();
                        assert!(drop.base[1].abs() < 0.25, "{drop:?} at {t}");
                    }
                }
                let pick = cmd(2, loaded.snapshot().revision, GroundAction::Nearby);
                loaded
                    .step(&sim, 601, pick, &scene)
                    .unwrap()
                    .inventory
                    .unwrap()
                    .unwrap();
                assert_eq!(loaded.actor().state.item(2).unwrap().kind, 13);
            }
        }
    }

    #[test]
    fn oversized_nearby_skips_only_the_unrepresentable_drop_and_preserves_ray_pickup() {
        let mut p = profile();
        p["hands"]["size"] = json!([10, 10]);
        p["nearby"]["size"] = json!([8, 3]);
        p["catalog"][0]["definition"]["size"] = json!([9, 9]);
        for (kind, size) in [(14, [9, 1]), (15, [8, 8]), (16, [1, 1])] {
            let mut row = p["catalog"][0].clone();
            row["definition"] = json!({"id":kind,"size":size});
            p["catalog"].as_array_mut().unwrap().push(row);
            let mut spawn = p["spawns"][1].clone();
            spawn["kind"] = json!(kind);
            p["spawns"].as_array_mut().unwrap().push(spawn);
        }
        p["spawns"].as_array_mut().unwrap().remove(1);
        let rules = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
        let actor = &mut game.actor.inventory;
        let rev = actor.state.gameplay_revision();
        let all = [1, 2, 3, 4].into_iter().collect();
        assert!(actor.project_nearby(&all).unwrap());
        assert!(actor.state.item(1).is_none());
        assert!(actor.state.ground_item(1).is_some());
        assert!(game.loose.bodies.get(1).is_some());
        assert_eq!(actor.state.item(2).unwrap().place.unwrap().turn, 1);
        assert!(actor.state.item(3).is_some() && actor.state.item(4).is_some());
        assert!(!actor.project_nearby(&all).unwrap());
        assert!(actor.project_nearby(&[1, 4].into_iter().collect()).unwrap());
        assert!(actor.state.item(2).is_none() && actor.state.item(3).is_none());
        assert!(actor.state.item(4).is_some());
        assert_eq!(actor.state.gameplay_revision(), rev);
        game.step(
            &Simulator::new(1).unwrap(),
            1,
            cmd(1, rev, GroundAction::Pick),
            &Scene::default(),
        )
        .unwrap()
        .inventory
        .unwrap()
        .unwrap();
        assert_eq!(game.actor().state.item(1).unwrap().place.unwrap().page, 2);
        assert!(game.loose.bodies.get(1).is_none());
    }
    #[test]
    fn both_shoulders_stop_at_six_metres_on_an_intersecting_ray() {
        use crate::camera::Shoulder::{Left, Right};
        let sim = Simulator::new(1).unwrap();
        for shoulder in [Left, Right] {
            // Centre line at yaw=pitch=0. The spawn includes a small
            // initial tumble, so measure the near face on the real body.
            for (x, z, expected) in [(0.717173, -4.590964, true), (0.713686, -4.630812, false)] {
                let mut p = profile();
                p["spawns"].as_array_mut().unwrap().truncate(1);
                p["spawns"][0]["position"] = json!([x * shoulder.side(), 1.129721, z]);
                p["catalog"][0]["ground"]["center"] = json!([0., 0., 0.]);
                let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
                let mut world = World::demo(42, 0);
                world.obstacles.clear();
                let mut g = Session::new(world, &sc).unwrap();
                let view = crate::simulation::TurnInput::looking(0., 0.)
                    .sight(
                        &g.player,
                        &g.life,
                        Some(shoulder),
                        None,
                        DropWorld::default(),
                    )
                    .view;
                let distance = g
                    .loose
                    .bodies
                    .get(1)
                    .unwrap()
                    .hit(view.eye, view.direction, 8.)
                    .unwrap();
                assert!((distance - 6.).abs() < 0.04);
                assert_eq!(distance <= 6., expected, "{shoulder:?} {distance}");
                let take = Command {
                    third_person: true,
                    shoulder: Some(shoulder),
                    ..cmd(1, g.snapshot().revision, GroundAction::Pick)
                };
                let receipt = g.step(&sim, 1, take, &Scene::default()).unwrap();
                assert_eq!(
                    receipt.pickup.is_some(),
                    expected,
                    "{shoulder:?} {distance}"
                );
                assert_eq!(
                    g.snapshot().ground.unwrap().last_request,
                    Some((1, 1, expected))
                );
            }
        }
    }

    #[test]
    fn ray_results_are_identical_for_local_and_wire_aim() {
        let sim = Simulator::new(1).unwrap();
        use crate::camera::Shoulder::{Left, Right};
        for (legacy, shoulder) in [
            (true, None),
            (false, None),
            (false, Some(Right)),
            (false, Some(Left)),
        ] {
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
                let side = third.then_some(shoulder.unwrap_or_default());
                // With a two-metre boom the centre ray reaches z=-3 in
                // 4.56 m. The former eyes-only endpoint z=-5 is out of range.
                let (x, y, z) = if third && !legacy {
                    (
                        side.unwrap().side() * 0.84,
                        1.13,
                        if z == -5. { -3. } else { z },
                    )
                } else {
                    (0., eyes - 0.75, z)
                };
                drop["position"] = json!([x, y, z]);
                p["spawns"] = json!([drop]);
                p["catalog"][0]["ground"]["center"] = json!([0., 0., 0.]);
                let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
                let mut world = World::demo(42, 0);
                world.obstacles.clear();
                if wall {
                    world.obstacles.push(Aabb {
                        min: [-1.4, 0., -2.],
                        max: [1.4, 4., -1.],
                    })
                }
                let mut g = Session::new(world, &sc).unwrap();
                let scene = crate::ground::DropWorld {
                    boxes: &g.world.obstacles,
                    ..Default::default()
                };
                let ray = if legacy {
                    crate::ground::InteractionRay::from_player(&g.player, glam::Vec3::NEG_Z, third)
                } else {
                    crate::simulation::TurnInput::looking(0., 0.)
                        .sight(&g.player, &g.life, side, None, scene)
                        .view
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
                    shoulder: shoulder.filter(|_| third),
                    ..cmd(id, g.snapshot().revision, GroundAction::Pick)
                };
                let accepted = if legacy {
                    g.replay_journal_v2(&sim, 1, pick, &Scene::default())
                } else {
                    g.step(&sim, 1, pick, &Scene::default())
                }
                .unwrap()
                .inventory
                .unwrap()
                .is_ok();
                assert_eq!(accepted, expected);
            }
        }
    }

    #[test]
    fn standalone_recovers_submerged_spawns_but_negative_terrain_is_real_ground() {
        let sim = Simulator::new(1).unwrap();
        let mut p = profile();
        p["spawns"].as_array_mut().unwrap().truncate(1);
        p["spawns"][0]["position"] = json!([0., -5., -2.]);
        let sc = Scenario::load_detailed(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut game = Session::new(World::demo(42, 0), &sc).unwrap();
        assert_eq!(game.item_below_standalone_floor(), Some(1));
        for t in 1..=600 {
            if t == 1 || t == 30 {
                game = game.freeze().restore(&sc).unwrap();
            }
            game.step(&sim, t, Command::default(), &Scene::default())
                .unwrap();
        }
        assert_eq!(game.item_below_standalone_floor(), None);
        assert_eq!(game.loose.bodies.awake(), 0);
        let y = game.loose.bodies.get(1).unwrap().base.y;
        assert!((-0.1..0.2).contains(&y), "{y}");
        let request = cmd(1, game.snapshot().revision, GroundAction::Nearby);
        game.step(&sim, 601, request, &Scene::default())
            .unwrap()
            .inventory
            .unwrap()
            .unwrap();
        assert_eq!(game.actor().state.item(1).unwrap().place.unwrap().page, 2);
        p["geometry"] = json!({"spawn":[0.,-5.,0.],
            "terrain":{"origin":[-8.,-8.],"spacing":1.,"dimensions":[17,17],"heights":vec![-5.;289]},
            "box_colliders":[],"triangle_colliders":[],"ladders":[]});
        let sc = Scenario::load_detailed(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut game = Session::new(World::demo(42, 0), &sc).unwrap();
        for t in 1..=600 {
            game.step(&sim, t, Command::default(), &Scene::default())
                .unwrap();
        }
        assert_eq!(game.loose.bodies.awake(), 0);
        let y = game.loose.bodies.get(1).unwrap().base.y;
        assert!((-5.1..-4.8).contains(&y), "{y}");
    }

    #[test]
    fn region_item_contacts_wait_for_loaded_geometry_and_use_the_item_mask() {
        use crate::regions::{Collider, Mask, Region, Window};
        let sim = Simulator::new(1).unwrap();
        for mask in [Mask::ITEM, Mask::PLAYER] {
            let mut p = profile();
            let mut spawn = p["spawns"][0].clone();
            spawn["position"] = json!([520., 4., 8.]);
            p["catalog"][0]["ground"]["center"] = json!([0., 0., 0.]);
            p["spawns"] = json!([spawn]);
            let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
            let mut g = Session::new(World::demo(42, 0), &sc).unwrap();
            let key = crate::RegionCoordinate::checked([520., 0., 8.]).unwrap();
            let home = Window::new(
                crate::RegionCoordinate::checked([0.; 3]).unwrap(),
                &g.world.obstacles,
                [],
            )
            .unwrap();
            let platform = Region {
                schema: 1,
                key,
                colliders: vec![Collider {
                    id: 1,
                    mask,
                    bounds: Aabb {
                        min: [515., 1., 3.],
                        max: [525., 3., 13.],
                    },
                }],
            };
            let away = Window::new(key, &g.world.obstacles, [&platform]).unwrap();
            let height = |g: &Session| g.loose.bodies.values().next().unwrap().base.y;
            let mut y = height(&g);
            for t in 1..=370 {
                let loaded = t == 121 || t > 241;
                if t == 121 || t == 242 {
                    g.player.position = [522., 0., 12.];
                }
                if t == 122 {
                    g.player.position = [0.; 3];
                }
                let scene = Scene {
                    regions: Some(if loaded { &away } else { &home }),
                    ..Default::default()
                };
                g.step(&sim, t, Command::default(), &scene).unwrap();
                if !loaded {
                    assert_eq!(height(&g), y);
                }
                if t == 121 {
                    assert!(height(&g) < y);
                    y = height(&g);
                }
            }
            assert_eq!(height(&g) > 3., mask == Mask::ITEM, "{}", height(&g));
        }
    }

    #[test]
    fn ladder_command_rechecks_nearer_items_sight_and_capsule() {
        use crate::regions::{Collider, Mask, Region, Window};
        let sim = Simulator::new(1).unwrap();
        let terrain =
            crate::terrain::HeightField::new([0.; 2], 1., [21, 21], vec![0.; 441]).unwrap();
        let triangles = crate::collision::StaticTriangleScene::new(vec![]).unwrap();
        let ladders = [crate::ladder::LadderVolume::new(
            [5., 2., 5.],
            [5., 2., 5.],
            [0.575, 0.075, 2.],
            [[1., 0., 0.], [0., 0., 1.], [0., 1., 0.]],
        )
        .unwrap()];
        for (blocked, mask, attaches) in [
            (false, Mask::ITEM, true),
            (true, Mask::ITEM, false),
            (false, Mask::AIM, false),
            (false, Mask::PLAYER, false),
        ] {
            let mut p = profile();
            let mut drop = p["spawns"][0].clone();
            drop["position"] = json!([5., crate::Player::spawn([0.; 3]).eye_height() - 0.75, 6.]);
            p["spawns"] = if blocked { json!([drop]) } else { json!([]) };
            p["catalog"][0]["ground"]["center"] = json!([0., 0., 0.]);
            let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
            let mut g = Session::new(World::demo(42, 0), &sc).unwrap();
            g.player = crate::Player::spawn_on_terrain([5., 0., 8.], &terrain);
            let key = crate::RegionCoordinate::checked(g.player.position).unwrap();
            let wall = Region {
                schema: 1,
                key,
                colliders: vec![Collider {
                    id: 1,
                    mask,
                    bounds: Aabb {
                        min: [4., 0., 6.5],
                        max: [6., 3., 7.],
                    },
                }],
            };
            let window = Window::new(key, &g.world.obstacles, [&wall]).unwrap();
            let scene = Scene {
                regions: Some(&window),
                terrain: Some(&terrain),
                triangles: Some(&triangles),
                ladders: &ladders,
                ..Default::default()
            };
            g.step(
                &sim,
                1,
                Command {
                    ladder_target: Some(0),
                    ..Default::default()
                },
                &scene,
            )
            .unwrap();
            assert_eq!(g.player.is_climbing(), attaches, "{mask:?} {blocked}");
        }
    }

    #[test]
    fn initial_nearby_uses_the_mapped_spawn_instead_of_the_origin() {
        let mut p = profile();
        p["spawns"] = json!([]);
        p["items"] = json!([{"id":7,"kind":13,"place":{"page":8,"cell":[0,0]}}]);
        p["geometry"] = json!({"spawn":[100.,4.,100.],
            "terrain":{"origin":[90.,90.],"spacing":1.,"dimensions":[21,21],"heights":vec![4.;441]},
            "box_colliders":[],"triangle_colliders":[],"ladders":[]});
        let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
        let g = Session::new(World::demo(42, 0), &sc).unwrap();
        let drop = g.loose.bodies.get(7).unwrap();
        assert!(drop.anchor.distance(g.player.position.into()) < 2.);
        assert!(drop.anchor.y >= 4.);
    }
    #[test]
    fn observer_sees_all_removals_across_a_burst_of_real_pickups() {
        let sim = Simulator::new(1).unwrap();
        let mut p = profile();
        let spawn = p["spawns"][0].clone();
        p["spawns"] = json!(vec![spawn; 32]);
        let sc = Scenario::load(&serde_json::to_vec(&p).unwrap()).unwrap();
        let mut group = crate::simulation::Roster::new(World::demo(42, 0), &sc, 8).unwrap();
        let mut notices = std::collections::BTreeMap::new();
        // Seat 7 is a pure observer and never receives a personal acknowledgement.
        let mut next = 1;
        for tick in 1..=96 {
            let mut commands = [Command::default(); 8];
            for (seat, command) in commands[..7].iter_mut().enumerate() {
                if next <= 32 {
                    *command = cmd(
                        next,
                        group.snapshot(seat).unwrap().revision,
                        GroundAction::Nearby,
                    );
                    next += 1;
                }
            }
            group.step(&sim, tick, &commands).unwrap();
            let ground = group.snapshot(7).unwrap().ground.unwrap();
            assert!(ground.last_request.is_none());
            assert_eq!(ground.count, 33 - next as usize);
            let (id, removed) = ground.change.unwrap();
            assert!(removed.is_none());
            *notices.entry(id).or_insert(0) += 1;
        }
        assert_eq!(notices.len(), 32);
        assert!(notices.values().all(|n| *n == 3));
    }

    #[test]
    fn bursts_from_eight_seats_never_discard_pending_removals() {
        let mut g = session();
        let mut notices = std::collections::BTreeMap::new();
        for tick in 0..96 {
            if tick < 4 {
                for seat in 0..8 {
                    g.loose.changed(100 + tick * 8 + seat);
                }
            }
            if tick == 4 {
                g.loose.recent = Changes::resume(g.loose.recent.freeze()).unwrap();
            }
            g.loose.advance();
            let (id, removed) = g.snapshot().ground.unwrap().change.unwrap();
            assert!(removed.is_none());
            *notices.entry(id).or_insert(0) += 1;
        }
        assert_eq!(notices.len(), 32);
        assert!(notices.values().all(|n| *n == 3));
        assert!(g.loose.recent.order.is_empty());
        for id in 1..=Changes::LIMIT as u32 {
            g.loose.changed(id);
        }
        assert!(!g.loose.recent.accepts(u32::MAX));
        assert!(g.loose.recent.accepts(1));
        g.loose.changed(1);
        assert_eq!(g.loose.recent.order.len(), Changes::LIMIT);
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
