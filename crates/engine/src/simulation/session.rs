//! One player, one input sample per tick. The driver supplies time and a validated
//! scene. Commands contain intentions only, never resulting positions or item effects.
mod archive;
mod buttons;
pub use archive::{CommittedInput, CompletedSeat, OfflineSeat, SessionSave};
pub use buttons::Presses;
pub(super) mod items;
use items::{ItemCommand, ItemView};
mod loose;
#[cfg(test)]
mod overflow;
pub(super) mod roster;
use super::{InventoryPlayer, TurnActions, TurnInput};
use crate::{
    Player, PlayerStance, Simulator, World,
    ground::{DropWorld, WaterVolume},
    inventory::{
        ItemId, Reject, TurnRules,
        actor::{Actor, AfterPlacement, Buttons, Control, Edit, Scenario},
        equipment::Change,
        use_action::Outcome,
    },
    ladder::LadderVolume,
    life::{Life, Vitals},
};
use glam::Vec3;
pub use loose::GroundSnapshot;
use serde::{Deserialize, Serialize};

/// Fixed-size wire-safe controls. All orientation fields are in hundredths of degrees.
/// Axes are thousandths of full deflection. Slot indices start at zero.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Command {
    pub axes: [i16; 2],
    pub yaw: i16,
    pub pitch: i16,
    #[serde(skip_serializing_if = "is_false")]
    pub third_person: bool,
    /// Omitted in first person. Live third person starts on the right.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shoulder: Option<crate::camera::Shoulder>,
    /// Current held side. Both keys down are resolved as no lean.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lean: Option<crate::camera::Shoulder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ladder_target: Option<u16>,
    pub stance: PlayerStance,
    pub sprint: bool,
    pub jump: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub respawn: bool,
    /// Explicit idle input for a connected seat. The roster resolves
    /// the actual stance and view on the turn that accepts this sample.
    #[serde(skip_serializing_if = "is_false")]
    pub keep_pose: bool,
    pub primary: bool,
    pub secondary: bool,
    /// When present, primary/secondary are final physical levels. New
    /// down edges (including a press and release between ticks) are separate.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presses: Option<Presses>,
    pub slot: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inventory: Option<Edit>,
    /// Dragging to an empty weapon slot can submit the placement
    /// without a follow-up equip if the pictured hand was not ready.
    #[serde(skip_serializing_if = "is_false")]
    pub store_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground: Option<crate::ground::GroundRequest>,
    /// Alternative to a drag or quickslot. Must match the carried revision.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<(u64, Control)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gesture: Option<crate::gestures::Command>,
}
fn is_false(value: &bool) -> bool {
    !*value
}
impl Command {
    /// Game input is sampled on the pictured hand and checked again
    /// on the host's actual turn. Preserve any simultaneous movement,
    /// click or personal drag. A remembered address can also send an
    /// activation. Do not suppress unrelated interactions such as Wear.
    pub fn filter_equipment_input(&mut self, actor: &Actor) {
        self.filter_selection(actor);
        // Only the issuing screen can omit the follow-up equip. At
        // execution the transfer itself can first remove the old hand.
        if self.moves_to_weapon_slot() && !actor.can_request_equip() {
            self.store_only = true;
        }
    }

    fn filter_selection(&mut self, actor: &Actor) {
        use crate::inventory::actor::Interaction;
        if actor.can_request_equip() {
            return;
        }
        self.slot = None;
        if let Some((_, Control::Activate(id))) = self.control
            && matches!(
                actor.interaction(id),
                Some(Interaction::Equip | Interaction::Stow)
            )
        {
            self.control = None;
        }
    }

    fn moves_to_weapon_slot(&self) -> bool {
        matches!(self.inventory, Some(Edit{action:crate::inventory::Action::Move(_,place),..}) if place.page < 2)
    }

    /// Release physical levels while retaining the last actual view
    /// and stance. Only explicit cancellation also forgets pending
    /// clicks and stops a held gesture. A lost packet is neither.
    pub fn pause_input(cancel: bool) -> Self {
        Self {
            keep_pose: true,
            presses: Some(Presses {
                cancel,
                ..Default::default()
            }),
            gesture: cancel.then_some(crate::gestures::Command::Cancel),
            ..Default::default()
        }
    }

    /// A single-player replay has no per-seat camera history. Admission
    /// and replay must agree before the journal accepts another run.
    pub fn valid_single(self) -> bool {
        !self.keep_pose && self.valid()
    }

    pub fn valid(self) -> bool {
        if self.keep_pose {
            return self
                .presses
                .is_some_and(|p| self == Self::pause_input(p.cancel));
        }
        if self.respawn {
            return self
                == Self {
                    respawn: true,
                    ..Self::default()
                };
        }
        (self.ladder_target.is_none()
            || (self.ground.is_none()
                && self.inventory.is_none()
                && self.control.is_none()
                && self.slot.is_none()))
            && (self.third_person || self.shoulder.is_none())
            && self
                .presses
                .is_none_or(|v| v.valid(self.primary, self.secondary))
            && self.axes.into_iter().all(|v| v.unsigned_abs() <= 1000)
            && self.yaw.unsigned_abs() <= 18000
            && self.pitch.unsigned_abs() <= 9000
            && self.slot.is_none_or(|n| n < 10)
            && self.ground.is_none_or(|g| {
                g.id != 0
                    && g.action.valid(self.presses.is_some())
                    && self.inventory.is_none()
                    && self.control.is_none()
                    && self.slot.is_none()
            })
            && self.inventory.is_none_or(Edit::valid)
            && (!self.store_only || self.moves_to_weapon_slot() && self.slot.is_none())
            && self.control.is_none_or(|(_, choice)| {
                self.inventory.is_none() && self.slot.is_none() && choice.valid()
            })
            && !matches!(self.gesture, Some(crate::gestures::Command::Select(n)) if n > usize::from(u8::MAX))
    }
    fn input(self, player: &Player, gestures: &crate::gestures::HeldActions) -> TurnInput {
        self.decode(TurnInput::pitch_limits(
            player.stance(),
            player.is_climbing(),
            gestures.level_view(),
        ))
    }

    fn decode(self, [min, max]: [f32; 2]) -> TurnInput {
        TurnInput::from_axes(
            (f32::from(self.yaw) * 0.01).to_radians(),
            (f32::from(self.pitch) * 0.01).to_radians().clamp(min, max),
            self.axes.map(|v| f32::from(v) * 0.001),
            self.sprint,
            self.jump,
        )
    }

    fn has_inventory_request(self) -> bool {
        self.inventory.is_some()
            || self.control.is_some()
            || self.slot.is_some()
            || self.ground.is_some_and(|request| !request.action.aimed())
    }
}

#[derive(Clone, Copy, Default)]
pub struct Scene<'a> {
    pub regions: Option<&'a crate::regions::Window>,
    pub terrain: Option<&'a crate::terrain::HeightField>,
    pub triangles: Option<&'a crate::collision::StaticTriangleScene>,
    pub ladders: &'a [LadderVolume],
    pub waters: &'a [WaterVolume],
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Snapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<BindingAck>,
    pub tick: u64,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub stance: PlayerStance,
    pub climbing: bool,
    pub vitals: Vitals,
    pub revision: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground: Option<GroundSnapshot>,
    pub held: Option<ItemId>,
    pub using: Option<ItemId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gesture: Option<u8>,
}

/// Repeated in subsequent snapshots, including after a lost UDP reply.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BindingAck(pub u64, pub u8, pub Option<ItemId>, pub Option<Reject>);
#[derive(Debug)]
pub struct Events {
    pub respawned: bool,
    pub binding: Option<BindingAck>,
    /// An unavailable or busy item ignores the request. A rejected edit
    /// leaves movement and other valid intentions for this tick intact.
    pub inventory: Option<Result<crate::inventory::actor::MoveResult, Reject>>,
    pub pickup: Option<items::Pickup>,
    /// A ground command processed on this turn, including rejection.
    pub ground_request: Option<ItemId>,
    /// Did the edit itself change the layout? A use can finish later on
    /// the same turn, after a no-op drag or repeated wear was accepted.
    pub edit_changed: bool,
    pub stow: Option<Result<(), Reject>>,
    pub draw_requested: bool,
    /// Camera heading after a possible manual ladder alignment, and pitch
    /// after both posture limits, in radians. A respawn has no look input.
    pub look: [f32; 2],
    pub jumped: bool,
    pub fractured: bool,
    pub started: bool,
    pub outcome: Outcome,
    pub equipment: Change,
    pub gesture: Option<crate::gestures::Change>,
}

enum Driver<'a> {
    Single,
    Group(&'a mut roster::Batch),
    JournalV1,
    JournalV2,
}

pub struct Session {
    map: Option<super::geometry::Map>,
    world: World,
    loose: loose::Loose,
    actor: InventoryPlayer,
    player: Player,
    life: Life,
    gestures: crate::gestures::HeldActions,
}
/// Bind base geometry before the host prepares regional colliders. A
/// prepared session cannot be stepped or observed until its drops exist.
pub struct PreparedSession(Session);
impl PreparedSession {
    pub fn spawn(&self) -> [f32; 3] {
        self.0.player.position
    }
    pub fn obstacles(&self) -> &crate::Obstacles {
        &self.0.world.obstacles
    }
    pub fn start(self, region: Option<&crate::regions::Window>) -> Result<Session, Reject> {
        if region.is_some_and(|w| !w.matches(self.obstacles()) || !w.active(self.spawn())) {
            return Err(Reject::InvalidData);
        }
        let mut game = self.0;
        let movement = region.map(|w| w.query(crate::regions::Mask::PLAYER));
        super::geometry::validate_spawn(
            &game.player,
            movement
                .as_ref()
                .map_or(&game.world.obstacles as &dyn crate::BoxSource, |q| q),
            game.map.as_ref().map(|m| &m.triangles),
        )
        .map_err(|_| Reject::InvalidData)?;
        let query = region.map(|w| w.query(crate::regions::Mask::ITEM));
        let initial = DropWorld {
            boxes: query
                .as_ref()
                .map_or(&game.world.obstacles as &dyn crate::BoxSource, |q| q),
            terrain: game.map.as_ref().map(|m| &m.terrain),
            triangles: game.map.as_ref().map(|m| &m.triangles),
        };
        game.loose.initialize(
            &mut game.actor.inventory,
            game.player.position.into(),
            initial,
            region.is_none(),
        )?;
        Ok(game)
    }
}
impl Session {
    const SPAWN: [f32; 3] = [0.; 3];
    pub fn new(world: World, scenario: &Scenario) -> Result<Self, Reject> {
        Self::prepare(world, scenario)?.start(None)
    }
    pub fn prepare(mut world: World, scenario: &Scenario) -> Result<PreparedSession, Reject> {
        let mut map = scenario
            .geometry()
            .cloned()
            .map(|m| m.build())
            .transpose()
            .map_err(|_| Reject::InvalidData)?;
        let player = if let Some(m) = &mut map {
            if world.obstacles.is_empty() && !m.boxes.is_empty() {
                world.obstacles = m.boxes.clone();
            } else {
                if world.obstacles != m.boxes {
                    return Err(Reject::InvalidData);
                }
                // A stream created during restore already shares the saved
                // base. Retain its identity after this single full comparison.
                m.boxes = world.obstacles.clone();
            }
            Player::spawn_on_terrain(m.spawn, &m.terrain)
        } else {
            Player::spawn(Self::SPAWN)
        };
        world.validate().map_err(|_| Reject::InvalidData)?;
        let actor = scenario.spawn()?;
        let loose = loose::Loose::empty(&actor);
        Ok(PreparedSession(Self {
            world,
            loose,
            actor: actor.into(),
            player,
            map,
            life: Life::default(),
            gestures: crate::gestures::HeldActions::from_definitions(
                scenario.rules().gestures().unwrap_or_default(),
            ),
        }))
    }
    fn spawn_point(&self) -> [f32; 3] {
        self.map.as_ref().map_or(Self::SPAWN, |m| m.spawn)
    }
    /// Startup diagnostic for hosts that rely on the standalone floor.
    /// No implicit plane is imposed on maps with authored terrain.
    pub fn item_below_standalone_floor(&self) -> Option<ItemId> {
        if self.map.is_some() {
            return None;
        }
        self.loose.bodies.below_plane()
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
        self.snapshot_for(
            &self.actor,
            &self.player,
            &self.life,
            &self.gestures,
            self.loose.ack,
        )
    }
    fn snapshot_for(
        &self,
        actor: &Actor,
        player: &Player,
        life: &Life,
        gestures: &crate::gestures::HeldActions,
        ack: Option<(u64, ItemId, bool)>,
    ) -> Snapshot {
        Snapshot {
            binding: actor.last_binding(),
            tick: self.world.tick,
            position: player.position,
            velocity: player.velocity,
            stance: player.stance(),
            climbing: player.is_climbing(),
            vitals: life.vitals(),
            revision: actor.state.gameplay_revision(),
            ground: self
                .loose
                .snapshot(&self.actor, ack, self.world.tick, player.position.into()),
            held: actor.held(),
            using: actor.using.as_ref().map(|u| u.id()),
            gesture: gestures.active_slot().and_then(|i| u8::try_from(i).ok()),
        }
    }

    /// Authoritative position and prefetch velocity for this tick. An exclusive
    /// respawn replaces the dead body before physics or interaction queries.
    pub fn region_request(&self, command: Command) -> ([f32; 3], [f32; 3]) {
        self.region_request_for(&self.player, &self.life, command)
    }
    fn region_request_for(
        &self,
        player: &Player,
        life: &Life,
        command: Command,
    ) -> ([f32; 3], [f32; 3]) {
        if command.respawn && !life.alive() && command.valid() {
            (
                self.map.as_ref().map_or(Self::SPAWN, |m| {
                    Player::spawn_on_terrain(m.spawn, &m.terrain).position
                }),
                [0.; 3],
            )
        } else {
            (player.position, player.velocity)
        }
    }

    /// Clear gestures and transient hand state on the retained inventory
    /// only after validating the player's destination. The spawn is local
    /// scene data, never a position accepted from a remote player.
    pub fn respawn_player(
        player: &mut Player,
        life: &mut Life,
        gestures: &mut crate::gestures::HeldActions,
        spawn: [f32; 3],
        world: DropWorld<'_>,
        actor: Option<&mut InventoryPlayer>,
    ) -> Result<bool, Reject> {
        if !super::respawn_in(player, life, spawn, world)? {
            return Ok(false);
        }
        gestures.cancel();
        if let Some(actor) = actor {
            actor.buttons = Buttons::default();
            actor.inventory.respawn(life);
        }
        Ok(true)
    }

    /// Reject the whole input before changing any counter, latch, world or inventory.
    pub fn step(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
    ) -> Result<Events, Reject> {
        self.turn(sim, tick, command, scene, Driver::Single)
    }

    /// Import already recorded commands only. Schema 1 used the full wire
    /// range for aim. The next live step always uses the current pose.
    pub fn replay_journal_v1(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
    ) -> Result<Events, Reject> {
        self.replay_old_turn(sim, tick, command, scene, Driver::JournalV1)
    }
    /// Schema 2 applied the current pitch limits but cast from the eyes
    /// in both perspectives. Only the authenticated old prefix uses it.
    pub fn replay_journal_v2(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
    ) -> Result<Events, Reject> {
        self.replay_old_turn(sim, tick, command, scene, Driver::JournalV2)
    }

    /// Schema 3 used the live camera but kept a replacement in its
    /// previous list position, including a shortcut on the old cell.
    pub fn replay_journal_v3(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
    ) -> Result<Events, Reject> {
        self.replay_old_turn(sim, tick, command, scene, Driver::Single)
    }

    fn replay_old_turn(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
        driver: Driver<'_>,
    ) -> Result<Events, Reject> {
        if command.store_only
            || matches!(
                command.control,
                Some((
                    _,
                    Control::Holster(_) | Control::Draw(_) | Control::CancelDraw(_)
                ))
            )
        {
            return Err(Reject::InvalidData);
        }
        self.journal_turn(sim, tick, command, scene, driver, TurnRules::ThroughV3)
    }

    /// Schema 4 already supported the current equipment commands, but
    /// required a free Nearby cell even when dropping a physical body.
    pub fn replay_journal_v4(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
    ) -> Result<Events, Reject> {
        self.journal_turn(
            sim,
            tick,
            command,
            scene,
            Driver::Single,
            TurnRules::JournalV4,
        )
    }

    fn journal_turn(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
        driver: Driver<'_>,
        rules: TurnRules,
    ) -> Result<Events, Reject> {
        self.actor.inventory.view.state.turn_rules = rules;
        let result = self.turn(sim, tick, command, scene, driver);
        self.actor.inventory.view.state.turn_rules = TurnRules::Grid;
        result
    }

    fn turn(
        &mut self,
        sim: &Simulator,
        tick: u64,
        command: Command,
        scene: &Scene<'_>,
        driver: Driver<'_>,
    ) -> Result<Events, Reject> {
        let spawn = self.spawn_point();
        let geometry;
        let scene = if let Some(map) = &self.map {
            if scene.terrain.is_some() || scene.triangles.is_some() || !scene.ladders.is_empty() {
                return Err(Reject::InvalidData);
            }
            geometry = Scene {
                terrain: Some(&map.terrain),
                triangles: Some(&map.triangles),
                ladders: &map.ladders,
                regions: scene.regions,
                waters: scene.waters,
            };
            &geometry
        } else {
            scene
        };
        if self.world.checked_end_tick(1) != Ok(tick)
            || !command.valid_single()
            || !scene.ready_for(&self.world, self.region_request(command).0)
        {
            return Err(Reject::InvalidData);
        }
        let from_eyes = matches!(driver, Driver::JournalV1 | Driver::JournalV2);
        if from_eyes
            && (command.shoulder.is_some() || command.lean.is_some() || command.presses.is_some())
        {
            return Err(Reject::InvalidData);
        }
        let (input, batch) = match driver {
            Driver::JournalV1 => (
                command.decode([-std::f32::consts::FRAC_PI_2, std::f32::consts::FRAC_PI_2]),
                None,
            ),
            Driver::Single | Driver::JournalV2 => {
                (command.input(&self.player, &self.gestures), None)
            }
            Driver::Group(group) => (command.input(&self.player, &self.gestures), Some(group)),
        };
        let movement_query = scene.regions.map(|w| w.query(crate::regions::Mask::PLAYER));
        let aim_query = scene.regions.map(|w| w.query(crate::regions::Mask::AIM));
        let world = scene.geometry(&self.world, movement_query.as_ref());
        let respawned = command.respawn
            && Self::respawn_player(
                &mut self.player,
                &mut self.life,
                &mut self.gestures,
                spawn,
                world,
                Some(&mut self.actor),
            )?;
        let sight = scene.geometry(&self.world, aim_query.as_ref());
        // Build the camera only on a targeted request. Neither a keyboard
        // move nor a Nearby projection needs a sphere sweep for the boom.
        let targeted =
            command.ladder_target.is_some() || command.ground.is_some_and(|r| r.action.aimed());
        let lens = scene
            .regions
            .filter(|_| targeted && !from_eyes)
            .map(|w| w.query(crate::regions::Mask::CAMERA));
        let side = command
            .third_person
            .then_some(command.shoulder.unwrap_or_default());
        let controls = input.aiming(
            &self.life,
            side,
            command.lean,
            scene.geometry(&self.world, lens.as_ref()),
        );
        let controls = if from_eyes {
            controls.recorded(command.third_person)
        } else {
            controls
        };
        let ground_revision = self.actor.ground_revision();
        let mut binding = None;
        let mut inventory = None;
        let mut pickup = None;
        let mut ground_request = None;
        let before_edit = self.actor.state.gameplay_revision();
        let mut stow = None;
        let mut draw_requested = false;
        let actions = TurnActions::new(
            self.life.alive(),
            respawned,
            command.has_inventory_request(),
            Some(&self.actor),
        );
        // Mouse edges belong to the hand before the queued inventory
        // changes, irrespective of the order of the number and mouse keys.
        if actions.active()
            && let Some(edges) = command.presses
        {
            edges.apply(
                &mut self.actor,
                &self.life,
                command.primary,
                command.secondary,
            );
        }
        let after_placement = if command.store_only {
            AfterPlacement::StoreOnly
        } else if batch.is_some() {
            AfterPlacement::CheckHand
        } else {
            // A standalone session also replays existing command journals.
            AfterPlacement::Recorded
        };
        // Command::valid excludes a simultaneous edit, ground action or slot.
        // A dead player still receives an explicit binding rejection.
        if let Some((revision, action)) = command.control {
            let events = self.actor.item_command_with(
                self.loose.enabled.then_some(&mut self.loose.bodies),
                ItemCommand::Control {
                    tick,
                    alive: actions.active(),
                    revision,
                    action,
                },
                after_placement,
            );
            inventory = events.response.edit;
            stow = events.response.stow;
            draw_requested = events.response.draw_requested;
            binding = events.binding;
        }
        if actions.active() {
            if let Some(intent) = command.ground {
                inventory = if !self.loose.recent.accepts(intent.id) {
                    // Apply backpressure before ownership changes, never after.
                    Some(Err(Reject::Full))
                } else if (intent.action.aimed() && !actions.can_interact())
                    || scene.regions.is_some_and(|w| {
                        self.loose
                            .bodies
                            .get(intent.id)
                            .is_some_and(|b| !b.covered_by(w))
                    })
                {
                    Some(Err(Reject::InvalidData))
                } else {
                    let event = self.actor.item_command(
                        self.loose.enabled.then_some(&mut self.loose.bodies),
                        ItemCommand::Ground(
                            intent,
                            Some(if intent.action.aimed() {
                                ItemView::aimed(&self.player, controls, scene.ladders, sight)
                            } else {
                                ItemView::nearby(&self.player, sight)
                            }),
                        ),
                    );
                    pickup = event.pickup;
                    event.response.edit
                };
                ground_request = Some(intent.id);
                self.loose.ack = Some((tick, intent.id, matches!(inventory, Some(Ok(_)))));
            }
            if let Some(edit) = command.inventory {
                inventory = self
                    .actor
                    .item_command_with(
                        self.loose.enabled.then_some(&mut self.loose.bodies),
                        ItemCommand::Carried(edit, command.slot.map(usize::from)),
                        after_placement,
                    )
                    .response
                    .edit;
            } else if let Some(slot) = command.slot {
                self.actor
                    .item_command(None, ItemCommand::Slot(usize::from(slot)));
            }
            if let Some(intent) = command.gesture {
                // A wire-valid slot may be absent from this profile. Ignore only
                // that intention so unrelated controls still execute on this tick.
                self.gestures.queue(intent);
            }
            if command.presses.is_none() {
                self.actor.buttons.diagnostic_levels(
                    command.primary,
                    command.secondary,
                    self.actor.held(),
                );
            }
        }
        let edit_changed = self.actor.state.gameplay_revision() != before_edit;
        let entry_yaw = if let (Some(index), Some(terrain), Some(triangles)) =
            (command.ladder_target, scene.terrain, scene.triangles)
        {
            let reach = super::reach::Reach {
                sight: sight.boxes,
                terrain,
                triangles,
                ladders: scene.ladders,
                boxes: world.boxes,
            };
            if actions.can_interact() {
                controls.enter_ladder(
                    &mut self.player,
                    index.into(),
                    &reach,
                    self.loose.enabled.then_some(&self.loose.bodies),
                )
            } else {
                None
            }
        } else {
            None
        };
        let attached = entry_yaw.is_some();
        let yaw = input.yaw;
        let ground = (self.loose.enabled && batch.is_none()).then_some(items::GroundTick {
            bodies: &mut self.loose.bodies,
            yaw,
            legacy: None,
            updates: None,
        });
        let done = Self::advance_seat(
            super::PlayerTick {
                lean: command.lean,
                tick,
                input: input.movement,
                ladder: input.ladder,
                desired: command.stance,
                direction: input.direction,
                world: &mut self.world,
                simulator: sim,
                scene: *scene,
                attached,
            }
            .for_respawn(respawned),
            &mut self.player,
            &mut self.life,
            &mut self.gestures,
            Some(self.actor.hands(scene.waters, true)),
            ground,
            batch.is_none(),
        )?;
        let moved = done.movement;
        let hands = done.hands.expect("session has hands");
        let equipment = hands.equipment;
        let use_events = hands.action;
        let gesture = done.gestures.gesture;
        let [lo, hi] = TurnInput::pitch_limits(
            self.player.stance(),
            self.player.is_climbing(),
            self.gestures.level_view(),
        );
        let events = Events {
            respawned,
            look: [entry_yaw.unwrap_or(input.yaw), input.pitch.clamp(lo, hi)],
            pickup,
            ground_request,
            edit_changed,
            binding,
            inventory,
            stow,
            draw_requested,
            gesture,
            jumped: moved.jumped,
            fractured: moved.fractured,
            started: use_events.started,
            outcome: use_events.outcome,
            equipment,
        };
        if self.loose.enabled {
            let feet = Vec3::from_array(self.player.position);
            let moved = events.inventory.as_ref().and_then(|r| r.as_ref().ok());
            if let Some(item) = moved.filter(|m| m.picked_up || m.sent_to_ground) {
                self.loose.changed(item.id);
            }
            let changed = self.actor.ground_revision() != ground_revision;
            if let Some(group) = batch {
                // Use the first player's completed movement, just as a solo
                // step does. Exchanging seats must not replace this origin.
                let focus = *group.first_feet.get_or_insert(feet);
                let manual = moved
                    .filter(|m| m.sent_to_ground && self.loose.bodies.take_manual(m.id))
                    .map(|m| m.id);
                if changed {
                    group.changed = true;
                    for item in self.actor.state.ground_items() {
                        if self.loose.bodies.get(item.id).is_none() {
                            group.drops.entry(item.id).or_insert((
                                feet,
                                yaw,
                                manual,
                                self.actor.state.gameplay_revision(),
                            ));
                        }
                    }
                }
                if !group.last {
                    return Ok(events);
                }
                let item_query = scene.regions.map(|w| w.query(crate::regions::Mask::ITEM));
                let items = scene.geometry(&self.world, item_query.as_ref());
                self.loose
                    .bodies
                    .physics
                    .step_in(Some(sim), items, focus, scene.regions, |_| {});
                if group.changed {
                    self.loose.bodies.physics.reconcile_sources(
                        &self.actor.state,
                        |id| {
                            let &(p, a, m, r) = group.drops.get(&id)?;
                            Some((p, a, m == Some(id), r))
                        },
                        |kind| self.loose.rules.get(kind)?.ground?.shape().ok(),
                        |a, b, r| items.settle(a, b, r),
                        Some(crate::ground::ReleaseScene { tick, world: items }),
                        |_, _, _| {},
                    )?;
                }
                scene.finish_world(sim, &mut self.world);
            }
            self.loose.advance();
        }
        Ok(events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session_rules() -> Scenario {
        Scenario::load(
            br#"{
 "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
 "gestures":[{"id":"wave"},{"id":"rest","hold":{"stance":"crouch"}}],
 "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":30,
 "action":{"consume":{"ticks":322,"effect":{"food":55}}}}],
 "items":[{"kind":13,"id":1,"place":{"page":2,"cell":[0,0]}}],
 "shortcuts":[1,null,null,null,null,null,null,null]}"#,
        )
        .unwrap()
    }
    fn session() -> Session {
        Session::new(World::demo(11, 1024), &session_rules()).unwrap()
    }
    #[test]
    fn completed_inventory_without_physics_preserves_the_existing_reader() {
        let sim = Simulator::new(1).unwrap();
        let rules = session_rules();
        let mut game = Session::new(World::demo(7, 0), &rules).unwrap();
        let cmd = Command {
            slot: Some(2),
            ..Default::default()
        };
        game.step(&sim, 1, cmd, &Scene::default()).unwrap();
        let online = game.completed();
        assert!(online.ground().is_none());
        let local = CompletedSeat::offline(
            online.world(),
            online.player(),
            online.life(),
            online.gestures(),
            online.actor(),
            None,
        )
        .unwrap();
        assert!(local.valid_controller(0));
        let bytes = serde_json::to_vec(&local.freeze()).unwrap();
        assert_eq!(bytes, serde_json::to_vec(&game.freeze()).unwrap());
        let mut restored = serde_json::from_slice::<SessionSave>(&bytes)
            .unwrap()
            .restore(&rules)
            .unwrap();
        for session in [&mut restored, &mut game] {
            session
                .step(&sim, 2, Command::default(), &Scene::default())
                .unwrap();
        }
        assert_eq!(
            serde_json::to_vec(&restored.freeze()).unwrap(),
            serde_json::to_vec(&game.freeze()).unwrap()
        );
    }

    #[test]
    fn control_feedback_is_sticky_and_per_seat() {
        let sim = Simulator::new(1).unwrap();
        let mut game = session();
        for (t, rev, item, reason) in [
            (1, 0, Some(1), None),
            (2, 0, Some(999), Some(Reject::UnknownItem)),
            (3, 1, None, Some(Reject::Stale)),
            (4, 0, None, None),
        ] {
            let command = Command {
                control: Some((rev, Control::Bind { index: 4, item })),
                ..Default::default()
            };
            let event = game.step(&sim, t, command, &Scene::default()).unwrap();
            let expected = Some(BindingAck(t, 4, item, reason));
            assert_eq!(event.binding, expected);
            assert_eq!(game.snapshot().binding, expected);
            assert_eq!(
                game.actor().quick.iter().nth(6).unwrap(),
                (t != 4).then_some(1)
            );
        }
        let rules=Scenario::load(br#"{"schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},"catalog":[{"definition":{"id":13,"size":[1,1]},"usable":true,"equip_ticks":1,"ground":{"half":[0.18,0.18,0.18],"center":[0.0,0.18,0.0],"pivot":[0.0,0.0,0.0],"height":0.18}}],"shortcuts":[null,null,null,null,null,null,null,null],"items":[]}"#).unwrap();
        let mut group = roster::Roster::new(World::demo(1, 0), &rules, 2).unwrap();
        let command = Command {
            control: Some((
                0,
                Control::Bind {
                    index: 4,
                    item: Some(999),
                },
            )),
            ..Default::default()
        };
        group.step(&sim, 1, &[Command::default(), command]).unwrap();
        group.step(&sim, 2, &[Command::default(); 2]).unwrap();
        assert_eq!(group.snapshot(0).unwrap().binding, None);
        assert_eq!(
            group.snapshot(1).unwrap().binding,
            Some(BindingAck(1, 4, Some(999), Some(Reject::UnknownItem)))
        );
    }

    #[test]
    fn respawn_is_exclusive_uses_server_spawn_and_cannot_heal_a_live_player() {
        let sim = Simulator::new(1).unwrap();
        let mut s = session();
        let scene = Scene::default();
        let command = Command {
            respawn: true,
            ..Command::default()
        };
        s.life.damage(37, false);
        s.step(&sim, 1, command, &scene).unwrap();
        assert_eq!(s.snapshot().vitals.health, 63);
        s.life.damage(100, false);
        s.player.position[0] = 10.;
        let before = s.snapshot();
        assert!(
            s.step(
                &sim,
                2,
                Command {
                    primary: true,
                    ..command
                },
                &scene
            )
            .is_err()
        );
        assert_eq!(s.snapshot(), before);
        s.step(&sim, 2, command, &scene).unwrap();
        let after = s.snapshot();
        assert_eq!(after.vitals.health, 100);
        assert!(after.position[0].abs() < 1.);
        assert_eq!(after.revision, before.revision);
    }
    #[test]
    fn respawn_between_ticks_cancels_the_old_use_without_refunding_it() {
        let flask = Scenario::load(
            br#"{
            "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
            "catalog":[{"definition":{"id":337,"size":[1,1],"flask":{"clean_water":35}},
              "usable":true,"equip_ticks":28,"action":{"flask":{"drink":138,"transfer":78}}}],
            "items":[{"kind":337,"water":2,"id":1,"place":{"page":2,"cell":[0,0]}}],
            "shortcuts":[1,null,null,null,null,null,null,null]}"#,
        )
        .unwrap();
        let sim = Simulator::new(1).unwrap();
        let wall = vec![crate::Aabb {
            min: [-1., 0., -1.],
            max: [1., 3., 1.],
        }];
        for rules in [flask, session_rules()] {
            let mut world = World::demo(11, 0);
            world.obstacles.clear();
            let mut game = Session::new(world, &rules).unwrap();
            for tick in 1..=39 {
                let cmd = Command {
                    slot: (tick == 1).then_some(2),
                    primary: tick == 36,
                    ..Default::default()
                };
                let result = game.step(&sim, tick, cmd, &Scene::default()).unwrap();
                assert_eq!(result.started, tick == 39);
            }
            assert_eq!(game.snapshot().using, Some(1));
            let item = game.actor().state.item(1).unwrap();
            assert_eq!(item.water, crate::life::WaterKind::Empty);
            game.life.damage(100, false);
            let before = serde_json::to_value(game.freeze()).unwrap();
            let blocked = DropWorld {
                boxes: &wall,
                ..Default::default()
            };
            assert_eq!(
                Session::respawn_player(
                    &mut game.player,
                    &mut game.life,
                    &mut game.gestures,
                    [0.; 3],
                    blocked,
                    Some(&mut game.actor)
                ),
                Err(Reject::InvalidData)
            );
            assert_eq!(serde_json::to_value(game.freeze()).unwrap(), before);
            assert!(
                Session::respawn_player(
                    &mut game.player,
                    &mut game.life,
                    &mut game.gestures,
                    [0.; 3],
                    DropWorld::default(),
                    Some(&mut game.actor)
                )
                .unwrap()
            );
            assert!(game.actor().using.is_none(), "old action survived respawn");
            let mut resumed = game.freeze().restore(&rules).unwrap();
            for tick in 40..=400 {
                for current in [&mut game, &mut resumed] {
                    let result = current
                        .step(&sim, tick, Command::default(), &Scene::default())
                        .unwrap();
                    assert!(!result.started && matches!(result.outcome, Outcome::Waiting));
                    assert_eq!(current.actor().state.item(1), Some(item));
                }
                assert_eq!(game.snapshot(), resumed.snapshot());
            }
            assert_eq!(
                game.freeze().restore(&rules).unwrap().snapshot(),
                game.snapshot()
            );
        }
    }

    fn gesturing_session(standing: bool) -> (Session, Scenario, Simulator) {
        use crate::gestures::Command as Intent;
        let rules = if standing {
            Scenario::load(
                br#"{
                "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
                "gestures":[{"id":"wave"},{"id":"rest","hold":{"stance":"stand"}}],
                "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false}],
                "items":[],"shortcuts":[null,null,null,null,null,null,null,null]}"#,
            )
            .unwrap()
        } else {
            session_rules()
        };
        let sim = Simulator::new(1).unwrap();
        let mut world = World::demo(7, 0);
        world.obstacles.clear();
        let mut game = Session::new(world, &rules).unwrap();
        game.step(&sim, 1, Command::default(), &Scene::default())
            .unwrap();
        game.step(
            &sim,
            2,
            Command {
                gesture: Some(Intent::Select(1)),
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        assert_eq!(game.snapshot().gesture, Some(1));
        assert_eq!(
            game.player.stance(),
            if standing {
                PlayerStance::Stand
            } else {
                PlayerStance::Crouch
            }
        );
        (game, rules, sim)
    }

    #[test]
    fn respawn_removes_crouched_and_queued_gestures_only_on_success() {
        for queued in [false, true] {
            let (mut game, rules, _) = gesturing_session(false);
            if queued {
                game.gestures.cancel();
                assert_eq!(game.gestures.select(1), None);
                assert!(game.gestures.busy());
                assert!(game.gestures.queue(crate::gestures::Command::Select(0)));
            }
            let reset = |game: &mut Session, world| {
                Session::respawn_player(
                    &mut game.player,
                    &mut game.life,
                    &mut game.gestures,
                    [0.; 3],
                    world,
                    Some(&mut game.actor),
                )
            };
            let wall = vec![crate::Aabb {
                min: [-1., 0., -1.],
                max: [1., 3., 1.],
            }];
            let before = serde_json::to_value(game.freeze()).unwrap();
            assert_eq!(reset(&mut game, DropWorld::default()), Ok(false));
            assert_eq!(before, serde_json::to_value(game.freeze()).unwrap());
            game.life.damage(100, false);
            let before = serde_json::to_value(game.freeze()).unwrap();
            assert_eq!(
                reset(
                    &mut game,
                    DropWorld {
                        boxes: &wall,
                        ..Default::default()
                    }
                ),
                Err(Reject::InvalidData)
            );
            assert_eq!(before, serde_json::to_value(game.freeze()).unwrap());
            assert_eq!(reset(&mut game, DropWorld::default()), Ok(true));
            let restored = game
                .freeze()
                .restore(&rules)
                .expect("respawn must yield a restorable pose");
            assert!(!game.gestures.busy());
            assert_eq!(restored.snapshot().gesture, None);
        }
    }

    #[test]
    fn respawn_does_not_keep_a_hold_even_when_the_new_posture_matches() {
        let (mut game, rules, sim) = gesturing_session(true);
        let cmd = Command {
            respawn: true,
            ..Default::default()
        };
        game.step(&sim, 3, cmd, &Scene::default()).unwrap();
        assert_eq!(game.snapshot().gesture, Some(1));
        game.life.damage(100, false);
        game.step(&sim, 4, cmd, &Scene::default()).unwrap();
        assert_eq!(game.snapshot().gesture, None);
        let mut restored = game.freeze().restore(&rules).unwrap();
        restored
            .step(
                &sim,
                5,
                Command {
                    gesture: Some(crate::gestures::Command::Select(1)),
                    ..Default::default()
                },
                &Scene::default(),
            )
            .unwrap();
        assert_eq!(restored.snapshot().gesture, Some(1));
    }

    #[test]
    fn wire_aim_uses_actual_stance_before_the_requested_change() {
        for (pose, limit) in [
            (PlayerStance::Crouch, 7000_i16),
            (PlayerStance::Prone, 3000),
        ] {
            let mut s = session();
            s.player
                .try_set_stance(pose, &s.world.obstacles, None, None);
            assert_eq!(s.player.stance(), pose);
            for sign in [-1, 1] {
                for difference in [-1, 0, 1] {
                    let pitch = sign * (limit + difference);
                    let command = Command {
                        pitch,
                        stance: PlayerStance::Stand,
                        ..Default::default()
                    };
                    let input = command.input(&s.player, &s.gestures);
                    let angle = (f32::from(pitch.clamp(-limit, limit)) * 0.01).to_radians();
                    let expected = Vec3::new(0., angle.sin(), -angle.cos());
                    assert!(
                        input.direction.abs_diff_eq(expected, 1e-6),
                        "{pose:?}, pitch {pitch}"
                    );
                }
            }
        }
    }

    #[test]
    fn gesture_commands_run_without_render_or_animation_data() {
        use crate::gestures::{Change as Gesture, Command as Intent};
        let sim = Simulator::new(1).unwrap();
        let scene = Scene::default();
        let mut s = session();
        let input = |intent| Command {
            gesture: Some(intent),
            ..Command::default()
        };
        let single = s.step(&sim, 1, input(Intent::Select(0)), &scene).unwrap();
        assert_eq!(single.gesture, Some(Gesture::Start(0)));
        assert_eq!(s.snapshot().gesture, None);
        let hold = s.step(&sim, 2, input(Intent::Select(1)), &scene).unwrap();
        assert_eq!(hold.gesture, Some(Gesture::Start(1)));
        assert_eq!(s.snapshot().gesture, Some(1));
        assert_eq!(s.snapshot().stance, PlayerStance::Crouch);
        let before = s.snapshot();
        assert!(s.step(&sim, 3, input(Intent::Select(256)), &scene).is_err());
        assert_eq!(s.snapshot(), before);
        // The default command requests standing, which independently
        // cancels the hold. Keep crouching while testing the unknown slot.
        let unknown = Command {
            stance: PlayerStance::Crouch,
            ..input(Intent::Select(2))
        };
        let absent = s.step(&sim, 3, unknown, &scene).unwrap();
        assert_eq!(absent.gesture, None);
        assert_eq!(s.snapshot().gesture, Some(1));
        assert_eq!(s.snapshot().tick, 3);
        let end = s
            .step(
                &sim,
                4,
                Command {
                    stance: PlayerStance::Crouch,
                    ..input(Intent::Cancel)
                },
                &scene,
            )
            .unwrap();
        assert_eq!(end.gesture, Some(Gesture::Stop));
        assert_eq!(s.snapshot().gesture, None);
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
    #[test]
    fn same_commands_at_different_presentation_rates_and_without_redraws() {
        use crate::simulation::clock;
        use std::time::Duration;
        let mut baseline = None;
        let sim = Simulator::new(1).unwrap();
        for fps in [60_u64, 144, 30, 7, 0] {
            let mut owner = session();
            // The test compares commands at the same tick. The zero case
            // delivers time once, then drains the outstanding bounded batches.
            let mut trace = Vec::new();
            for frame in 1..=(8 * fps).max(1) {
                let elapsed = (frame * 1_000_000_000)
                    .checked_div(fps)
                    .map(Duration::from_nanos)
                    .unwrap_or(Duration::from_secs(8));
                loop {
                    let batch = clock::due(elapsed, owner.world().tick, 8);
                    for _ in 0..batch.steps {
                        let tick = owner.world().tick + 1;
                        let cmd = Command {
                            axes: [0, 250],
                            slot: (tick == 1).then_some(2),
                            jump: tick == 15,
                            primary: (61..=65).contains(&tick),
                            ..Command::default()
                        };
                        let event = owner.step(&sim, tick, cmd, &Scene::default()).unwrap();
                        trace.push((
                            owner.snapshot(),
                            event.started,
                            matches!(event.outcome, Outcome::Consumed(_)),
                        ));
                    }
                    if batch.steps < 8 {
                        break;
                    }
                }
            }
            assert_eq!(trace.len(), 480);
            assert_eq!(trace.iter().filter(|row| row.1).count(), 1);
            assert_eq!(trace.iter().filter(|row| row.2).count(), 1);
            if let Some(first) = &baseline {
                assert!(first == &trace, "divergence at {fps} Hz");
            } else {
                baseline = Some(trace);
            }
        }
    }
    #[test]
    fn spawn_checks_the_actual_player_mask_before_start_and_respawn() {
        use crate::{
            Aabb, RegionCoordinate,
            regions::{Collider, Mask, Region, Window},
        };
        let rules = session_rules();
        let key = RegionCoordinate::checked([0.; 3]).unwrap();
        let wall = Aabb {
            min: [0., -1., 0.],
            max: [1., 3., 1.],
        };
        let mut world = World::demo(7, 0);
        world.obstacles = vec![wall.clone()].into_iter().collect();
        assert!(Session::new(world, &rules).is_err());
        let sim = Simulator::new(1).unwrap();
        for (mask, top, blocked) in [
            (Mask::PLAYER, 3., true),
            (Mask::ITEM, 3., false),
            (Mask::AIM, 3., false),
            (Mask::PLAYER, 0., false),
        ] {
            let area = Region {
                schema: 1,
                key,
                colliders: vec![Collider {
                    id: 1,
                    mask,
                    bounds: Aabb {
                        max: [1., top, 1.],
                        ..wall.clone()
                    },
                }],
            };
            let prepared = Session::prepare(World::demo(7, 0), &rules).unwrap();
            let window = Window::new(key, prepared.obstacles(), [&area]).unwrap();
            assert_eq!(prepared.start(Some(&window)).is_err(), blocked);
            let mut game = Session::new(World::demo(7, 0), &rules).unwrap();
            game.step(
                &sim,
                1,
                Command {
                    slot: Some(2),
                    ..Default::default()
                },
                &Scene::default(),
            )
            .unwrap();
            game.player.position = [8., 0., 0.];
            game.life.damage(100, false);
            let before = serde_json::to_value(game.freeze()).unwrap();
            let mut game = game.freeze().restore(&rules).unwrap();
            let frame = Scene {
                regions: Some(&window),
                ..Default::default()
            };
            assert_eq!(
                game.step(
                    &sim,
                    2,
                    Command {
                        respawn: true,
                        ..Default::default()
                    },
                    &frame
                )
                .is_err(),
                blocked
            );
            if blocked {
                assert_eq!(serde_json::to_value(game.freeze()).unwrap(), before);
            } else {
                assert!(game.life.alive());
                game.freeze().restore(&rules).unwrap();
            }
        }
    }

    #[test]
    fn respawn_across_regions_requires_the_destination_window_and_preserves_a_failed_tick() {
        let sim = Simulator::new(1).unwrap();
        let mut game = session();
        game.world.bodies.clear();
        game.world.obstacles = Default::default();
        game.player.position = [300., 0., 0.];
        let make = |pos| {
            crate::regions::Window::new(
                crate::RegionCoordinate::checked(pos).unwrap(),
                &game.world.obstacles,
                [],
            )
            .unwrap()
        };
        let here = make(game.player.position);
        let spawn = make([0.; 3]);
        let scene = |w| Scene {
            regions: Some(w),
            ..Default::default()
        };
        let intent = Command {
            respawn: true,
            ..Default::default()
        };
        game.life.damage(30, false);
        game.step(&sim, 1, intent, &scene(&here)).unwrap();
        assert_eq!(game.snapshot().vitals.health, 70);
        game.life.damage(100, false);
        let before = game.snapshot();
        assert!(game.step(&sim, 2, intent, &scene(&here)).is_err());
        assert_eq!(before, game.snapshot());
        game.step(&sim, 2, intent, &scene(&spawn)).unwrap();
        assert!(spawn.active(game.snapshot().position));
        assert_eq!(game.snapshot().vitals.health, 100);
        assert_eq!(game.snapshot().revision, before.revision);
        game.step(&sim, 3, Command::default(), &scene(&spawn))
            .unwrap();
    }
    #[test]
    fn regional_floor_allows_crossing_cells_while_demo_floor_stays_bounded() {
        let sim = Simulator::new(1).unwrap();
        let input = Command {
            axes: [1000, 0],
            ..Default::default()
        };
        let mut game = session();
        game.world.bodies.clear();
        game.world.obstacles = Default::default();
        let mut demo = session();
        demo.world = game.world.clone();
        let mut previous = None;
        let mut window = None;
        let mut changes = 0;
        for tick in 1..=2000 {
            let at = crate::RegionCoordinate::checked(game.player.position).unwrap();
            if previous != Some(at) {
                window = Some(crate::regions::Window::new(at, &game.world.obstacles, []).unwrap());
                previous = Some(at);
                changes += 1;
            }
            game.step(
                &sim,
                tick,
                input,
                &Scene {
                    regions: window.as_ref(),
                    ..Default::default()
                },
            )
            .unwrap();
            demo.step(&sim, tick, input, &Scene::default()).unwrap();
        }
        assert!(changes >= 2, "{:?}", game.player.position);
        assert!(game.player.position[0] > crate::REGION_SIZE);
        assert_eq!(demo.player.position[0], 31.);
    }
    #[test]
    fn pickup_order_and_consumed_replacement_ignore_projection_history() {
        use crate::inventory::Action;
        let sim = Simulator::new(1).unwrap();
        let mut baseline = None;
        for project in [false, true] {
            let mut game = session();
            let state = &mut game.actor.inventory.view.state;
            let older = state.spawn_ground(0, 13, 20, 0).unwrap();
            let first = state.spawn_ground(1, 13, 100, 0).unwrap();
            if project {
                assert!(state.refresh_nearby(|_| true).unwrap());
            }
            for id in [first, older] {
                game.actor
                    .inventory
                    .apply(
                        game.actor.inventory.state.revision(),
                        Action::Pickup(id),
                        false,
                    )
                    .unwrap()
                    .unwrap();
            }
            for tick in 1..=433 {
                game.step(
                    &sim,
                    tick,
                    Command {
                        slot: (tick == 1).then_some(2),
                        primary: (61..=65).contains(&tick),
                        ..Default::default()
                    },
                    &Scene::default(),
                )
                .unwrap();
            }
            let chosen = game.actor.inventory.quick.iter().nth(2).unwrap().unwrap();
            let result = (
                game.snapshot(),
                chosen,
                game.actor.inventory.state.item(chosen).unwrap().quality,
            );
            assert_eq!(chosen, first);
            assert_eq!(result.2, 100);
            if let Some(expected) = &baseline {
                assert_eq!(expected, &result);
            }
            baseline = Some(result);
        }
    }

    #[test]
    fn headless_crafting_replays_and_rejects_repeated_revision_on_every_worker_count() {
        let rules = Scenario::load(
            br#"{
           "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
           "catalog":[{"definition":{"id":200,"size":[1,1]},"usable":false},
           {"definition":{"id":201,"size":[1,1]},"usable":true,"equip_ticks":18}],
           "recipes":[{"product":201,"material":200,"count":2,"operation":"combine"}],
           "items":[{"kind":200,"id":1,"place":{"page":2,"cell":[0,0]}},
                    {"kind":200,"id":2,"place":{"page":2,"cell":[1,0]}}],
           "shortcuts":[null,null,null,null,null,null,null,null]}"#,
        )
        .unwrap();
        let mut baseline = None;
        for workers in [1, 2, 4, 8] {
            let sim = Simulator::new(workers).unwrap();
            let mut s = Session::new(World::demo(11, 1024), &rules).unwrap();
            let command = Command {
                control: Some((
                    0,
                    Control::Craft {
                        product: 201,
                        all: true,
                    },
                )),
                ..Default::default()
            };
            let scene = Scene::default();
            let accepted = s.step(&sim, 1, command, &scene).unwrap();
            assert_eq!(accepted.inventory.unwrap().unwrap().id, 3);
            let retry = s.step(&sim, 2, command, &scene).unwrap();
            assert!(matches!(retry.inventory, Some(Err(Reject::Stale))));
            for t in 3..=128 {
                s.step(&sim, t, Command::default(), &scene).unwrap();
            }
            assert_eq!(s.actor.inventory.state.items().len(), 1);
            assert_eq!(s.actor.inventory.state.item(3).unwrap().kind, 201);
            assert_eq!(s.actor.inventory.quick.selected, Some(3));
            let result = (s.snapshot(), s.actor.inventory.view.state);
            if let Some(expected) = &baseline {
                assert_eq!(expected, &result);
            }
            baseline = Some(result);
        }
    }

    #[test]
    fn controls_are_checked_against_carried_revision_without_ui() {
        let sim = Simulator::new(1).unwrap();
        let mut game = session();
        let at = |revision, choice| Command {
            control: Some((revision, choice)),
            ..Default::default()
        };
        let bind = |index| Control::Bind {
            index,
            item: Some(1),
        };
        let scene = Scene::default();
        assert!(game.step(&sim, 1, at(0, bind(8)), &scene).is_err());
        assert!(
            game.step(
                &sim,
                1,
                Command {
                    slot: Some(0),
                    ..at(0, bind(2))
                },
                &scene
            )
            .is_err()
        );
        let stale = game.step(&sim, 1, at(1, bind(7)), &scene).unwrap();
        assert!(matches!(stale.inventory, Some(Err(Reject::Stale))));
        assert_eq!(game.actor.inventory.quick.iter().nth(9), Some(None));
        game.step(&sim, 2, at(0, bind(7)), &scene).unwrap();
        assert_eq!(game.actor.inventory.quick.iter().nth(9), Some(Some(1)));
        game.step(&sim, 3, at(0, Control::Activate(1)), &scene)
            .unwrap();
        assert_eq!(game.actor.inventory.quick.selected, Some(1));
        game.step(&sim, 4, at(0, Control::Stow), &scene).unwrap();
        assert_eq!(game.actor.inventory.quick.selected, None);
        game.actor
            .inventory
            .view
            .state
            .spawn_ground(0, 13, 100, 0)
            .unwrap();
        game.actor
            .inventory
            .view
            .state
            .refresh_nearby(|_| true)
            .unwrap();
        let denied = game
            .step(&sim, 5, at(1, Control::Activate(2)), &scene)
            .unwrap();
        assert!(matches!(denied.inventory, Some(Err(Reject::InvalidData))));
        assert!(game.actor.inventory.state.ground_item(2).is_some());
    }

    #[test]
    fn personal_commands_reject_ground_items_even_without_a_nearby_projection() {
        use crate::inventory::{Action, Place};
        let sim = Simulator::new(1).unwrap();
        let place = Place {
            page: 2,
            cell: [2, 0],
            turn: 0,
        };
        for project in [false, true] {
            let mut game = session();
            let state = &mut game.actor.inventory.view.state;
            state.spawn_ground(0, 13, 100, 0).unwrap();
            if project {
                state.refresh_nearby(|_| true).unwrap();
            }
            let before = state.clone();
            for (revision, id, expected) in [
                (1, 2, Reject::InvalidData),
                (1, 999, Reject::UnknownItem),
                (0, 2, Reject::Stale),
            ] {
                for action in [
                    None,
                    Some(Action::Move(id, place)),
                    Some(Action::Swap {
                        moving: 1,
                        other: id,
                        turn: 0,
                    }),
                    Some(Action::Swap {
                        moving: id,
                        other: 1,
                        turn: 0,
                    }),
                ] {
                    let mut cmd = Command::default();
                    if let Some(action) = action {
                        cmd.inventory = Some(Edit { revision, action });
                    } else {
                        cmd.control = Some((revision, Control::Activate(id)));
                    }
                    let events = game
                        .step(&sim, game.snapshot().tick + 1, cmd, &Scene::default())
                        .unwrap();
                    assert_eq!(
                        events.inventory.map(|r| r.unwrap_err()),
                        Some(expected),
                        "projected={project} id={id} action={action:?}"
                    );
                    assert!(events.pickup.is_none());
                    assert_eq!(game.actor.inventory.state, before);
                }
            }
        }
    }

    #[test]
    fn opening_nearby_only_invalidates_the_local_drag() {
        use crate::inventory::{Action, Place};
        let sim = Simulator::new(1).unwrap();
        let mut closed = session();
        let mut opened = session();
        for game in [&mut opened, &mut closed] {
            game.actor
                .inventory
                .view
                .state
                .spawn_ground(0, 13, 100, 0)
                .unwrap();
        }
        let action = Action::Move(
            1,
            Place {
                page: 2,
                cell: [2, 0],
                turn: 0,
            },
        );
        let state = &mut opened.actor.inventory.view.state;
        let local = state.revision();
        assert!(state.refresh_nearby(|_| true).unwrap());
        assert_eq!(state.gameplay_revision(), 1);
        assert!(matches!(
            opened.actor.inventory.drag(local, action, false),
            Some(Err(Reject::Stale))
        ));
        assert_eq!(opened.snapshot(), closed.snapshot());
        let command = Command {
            inventory: Some(Edit {
                revision: 1,
                action,
            }),
            ..Command::default()
        };
        for game in [&mut opened, &mut closed] {
            let result = game.step(&sim, 1, command, &Scene::default()).unwrap();
            assert_eq!(result.inventory.unwrap().unwrap().id, 1);
        }
        assert!(
            opened
                .actor
                .inventory
                .view
                .state
                .refresh_nearby(|_| false)
                .unwrap()
        );
        assert_eq!(opened.actor.inventory.state.revision(), 4);
        assert_eq!(opened.actor.inventory.state.gameplay_revision(), 2);
        assert_eq!(opened.snapshot(), closed.snapshot());
        assert_eq!(
            opened.actor.inventory.state.item(1),
            closed.actor.inventory.state.item(1)
        );
    }

    #[test]
    fn inventory_commands_are_atomic_and_require_an_authorized_source() {
        use crate::inventory::{Action, Place};
        let sim = Simulator::new(1).unwrap();
        let mut game = session();
        let scene = Scene::default();
        let at = Place {
            page: 2,
            cell: [2, 0],
            turn: 0,
        };
        let cmd = |revision, action| Command {
            inventory: Some(Edit { revision, action }),
            ..Command::default()
        };
        let before = game.snapshot();
        for action in [Action::Give(13), Action::Pickup(1)] {
            assert!(game.step(&sim, 1, cmd(0, action), &scene).is_err());
            assert_eq!(game.snapshot(), before);
        }
        let moved = game
            .step(&sim, 1, cmd(0, Action::Move(1, at)), &scene)
            .unwrap();
        assert_eq!(moved.inventory.unwrap().unwrap().id, 1);
        assert_eq!(game.actor().state.item(1).unwrap().place, Some(at));
        let earlier = game.actor().state.clone();
        let stale = game
            .step(&sim, 2, cmd(0, Action::Transfer(1, 8)), &scene)
            .unwrap();
        assert!(matches!(stale.inventory, Some(Err(Reject::Stale))));
        assert_eq!(game.actor().state, earlier);
        let dropped = game
            .step(&sim, 3, cmd(1, Action::Transfer(1, 8)), &scene)
            .unwrap();
        assert!(matches!(dropped.inventory, Some(Err(Reject::InvalidData))));
        assert_eq!(game.actor().state, earlier);
        // Only the local, spatially validated path may touch Nearby.
        game.actor
            .inventory
            .apply(1, Action::Transfer(1, 8), false)
            .unwrap()
            .unwrap();
        let dropped = game.actor().state.clone();
        for action in [Action::Transfer(1, 2), Action::Move(1, at), Action::Wear(1)] {
            let edit = Edit {
                revision: 2,
                action,
            };
            assert!(matches!(
                game.actor.inventory.edit_carried(edit),
                Some(Err(Reject::InvalidData))
            ));
            assert_eq!(game.actor().state, dropped);
        }
    }
}
