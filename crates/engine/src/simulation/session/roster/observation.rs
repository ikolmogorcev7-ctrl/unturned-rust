//! One completed group tick as seen by one playing seat. This is a
//! projection, never a checkpoint, allocator, or input to host physics.
use super::super::archive::{SavedButtons, valid_controller};
use super::super::loose::Sample;
use super::*;
use crate::{RegionCoordinate, gestures::HeldActions};

/// The sound anchor is independent of the current rigid pose. Retaining
/// the anchor never triggers audio. Appearance, retries and reopening are
/// state synchronization, not new pickup or drop events.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VisibleItem {
    pub pose: Sample,
    pub anchor: [f32; 3],
    #[serde(default, skip_serializing_if = "initial_drop")]
    pub appeared: u64,
}
fn initial_drop(tick: &u64) -> bool {
    *tick == 0
}
impl VisibleItem {
    /// A physical item outside the open grid has no chosen cell. The
    /// panel allocates that cell separately, only if it is in reach.
    pub fn item(&self, nearby: crate::inventory::Page) -> crate::inventory::Item {
        use crate::inventory::{Item, Place};
        let entry = &self.pose;
        Item {
            id: entry.id,
            kind: entry.kind,
            quality: entry.quality,
            water: entry.water,
            fill_percent: entry.fill_percent,
            place: Some(Place {
                page: nearby,
                cell: [0, 0],
                turn: 0,
            }),
        }
    }

    /// Capture this value at pointer down, even if a newer image arrives.
    pub fn take(
        &self,
        revision: u64,
        target: crate::ground::PickupTarget,
    ) -> crate::ground::GroundRequest {
        crate::ground::GroundRequest {
            revision,
            id: self.pose.id,
            action: crate::ground::GroundAction::Take {
                appeared: self.appeared,
                target,
            },
        }
    }

    fn from_body(item: crate::inventory::Item, b: &crate::ground::Body) -> Self {
        Self {
            pose: Sample::from_body(item, b),
            anchor: b.anchor.to_array(),
            appeared: b.appeared,
        }
    }
    pub fn body(
        &self,
        rules: &crate::inventory::actor::Rules,
    ) -> Result<crate::ground::Body, Reject> {
        use Reject::InvalidData;
        let s = &self.pose;
        let def = rules.get(s.kind).ok_or(Reject::UnknownDefinition)?;
        let shape = def.ground.ok_or(InvalidData)?.shape()?;
        let base = Vec3::from_array(s.base);
        let turn = glam::Quat::from_array(s.rotation);
        let anchor = Vec3::from_array(self.anchor);
        if !possible_instance(s.id)
            || s.quality > 100
            || s.fill_percent > 100
            || (s.water != crate::life::WaterKind::Empty && def.definition.flask.is_none())
            || !base.is_finite()
            || !anchor.is_finite()
            || !turn.is_finite()
            || !turn.is_normalized()
        {
            return Err(InvalidData);
        }
        let mut body = shape.placed(s.id, base, turn);
        body.anchor = anchor;
        body.appeared = self.appeared;
        // The collider can extend above the highest playable surface. Allow
        // the player lift, the 0.75 m release, an offset pivot and a rotated
        // extent, as well as a tick straddling the lower world boundary.
        // This is a conservative envelope, not a reconstruction of contacts.
        let margin = 4.0 + (shape.center - shape.pivot).length() + shape.half.length();
        let limit = crate::POSITION_LIMITS[1] + margin;
        if body.published_center()[1].abs() > limit
            || anchor.y.abs() > limit
            || anchor.x.abs() > crate::POSITION_LIMITS[0] + margin
            || anchor.z.abs() > crate::POSITION_LIMITS[2] + margin
        {
            return Err(InvalidData);
        }
        Ok(body)
    }
}

/// The public appearance of one visible peer. In particular no instance
/// ID, condition, inventory revision, gesture queue, life timers or buttons.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Avatar {
    pub id: PlayerId,
    pub feet: [f32; 3],
    pub velocity: [f32; 3],
    pub stance: PlayerStance,
    pub climbing: bool,
    pub alive: bool,
    pub yaw: i16,
    pub pitch: i16,
    pub lean: Option<crate::camera::Shoulder>,
    pub gesture: Option<usize>,
    pub held_kind: Option<u16>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Personal {
    pub tick: u64,
    pub id: PlayerId,
    player: Player,
    life: Life,
    gestures: HeldActions,
    kit: crate::inventory::actor::Kit,
    buttons: SavedButtons,
    ack: Option<(u64, ItemId, bool)>,
    view: SeatView,
    peers: Vec<Avatar>,
}

/// The ground is a complete, sorted subset, independent of the diagnostic
/// rotating sample and the notification queue used by older drivers.
pub struct Observation {
    pub personal: Personal,
    pub ground: BTreeMap<ItemId, VisibleItem>,
}

/// Validated private state. Remote avatars and visible bodies never
/// acquire a local gameplay controller or a place in the player inventory.
pub struct LocalSeat {
    pub tick: u64,
    pub id: PlayerId,
    pub player: Player,
    pub life: Life,
    pub gestures: HeldActions,
    pub ack: Option<(u64, ItemId, bool)>,
    pub peers: Vec<Avatar>,
    actor: InventoryPlayer,
    view: SeatView,
}

impl LocalSeat {
    /// Two observations can both be alive despite a death and respawn
    /// between them. The elapsed input clock must agree within one life.
    pub fn continues_live_input(&self, before: &Self) -> bool {
        self.id == before.id
            && self.tick >= before.tick
            && self.life.alive()
            && before.life.alive()
            && self.life.frames_ago(self.tick - before.tick) == Some(before.life.input_frame())
    }

    /// Compare doses since the previous complete view of this seat. The
    /// life clock can reset during a single connection. A frozen clock on
    /// a dead player does not by itself prove a respawn.
    pub fn accepts_vision_since(&self, old: &Self, activations: u64) -> bool {
        if old.id != self.id || old.tick >= self.tick {
            return false;
        }
        let gap = self.tick - old.tick;
        let before = old.life.vision();
        let now = self.life.vision();
        let reset = self.life.alive() && !self.continues_live_input(old);
        if gap == 1 && reset {
            return !old.life.alive() && activations == 0 && now == Default::default();
        }
        let same_life = self.life.alive() && !reset;
        let samples = self
            .life
            .input_frame()
            .saturating_sub(old.life.input_frame());
        if same_life && activations > samples {
            return false;
        }
        // A use can only start on an equipment sample. Completion takes
        // at least one further sample, so a dose at the only boundary
        // must come from the already active item. Over multiple turns
        // its absence alone is not proof: cancellation may precede a move.
        if same_life && (gap == 1 || (samples == 1 && activations == 1)) {
            use crate::inventory::use_action::Completion;
            let mut amount = 0;
            if let Some(active) = old.actor().using.as_ref()
                && let Completion::Consume(effect, _) = active.completion()
                && effect.vision != 0
                && self.actor().state.item(active.id()).is_none()
            {
                if samples != 1 || self.life.input_frame() < active.finish_frame() {
                    return false;
                }
                amount = effect.vision;
            }
            return activations == u64::from(amount != 0)
                && self.life.matches_vision_after(&old.life, amount);
        }
        // Each activation can expire once. On a new life no active dose
        // or notification count carries over from the previous one.
        let prior = if reset { Default::default() } else { before };
        let ceiling = u128::from(prior.revision)
            + 2 * u128::from(activations)
            + u128::from(prior.remaining != 0);
        if same_life && activations == 0 {
            return self.life.matches_vision_after(&old.life, 0);
        }
        let count = now.revision.wrapping_sub(prior.revision);
        if u128::from(now.revision) + u128::from(now.remaining != 0) > ceiling
            || (same_life && count < activations)
            || (gap == 1 && activations != 0)
            || activations > gap
        {
            return false;
        }
        activations > 0
            || (now.remaining <= prior.remaining
                && (now.remaining == 0 || now.revision == prior.revision))
    }

    pub(super) fn orientation(&self) -> SeatView {
        self.view
    }
    /// Derive the panel from the installed character and a spatially
    /// selected subset of the same image. Never run a second item turn.
    pub fn projected(
        &self,
        history: &mut crate::inventory::NearbyGrid,
        ground: &BTreeMap<ItemId, VisibleItem>,
        seen: &std::collections::BTreeSet<ItemId>,
    ) -> Result<InventoryPlayer, Reject> {
        let mut visible = BTreeMap::new();
        let page = self.actor.state.nearby().page;
        if seen.len() > crate::inventory::MAX_LOCAL_ITEMS
            || self
                .actor
                .state
                .items()
                .iter()
                .any(|i| seen.contains(&i.id))
        {
            return Err(Reject::InvalidData);
        }
        for &id in seen {
            let item = ground.get(&id).ok_or(Reject::UnknownItem)?;
            if id != item.pose.id || item.appeared > self.tick {
                return Err(Reject::InvalidData);
            }
            item.body(self.actor.rules())?;
            visible.insert(id, (item.item(page), item.appeared));
        }
        let mut actor = self.actor.inventory.for_display();
        history.arrange(&mut actor.view.state, visible)?;
        let mut projected = InventoryPlayer::from(actor);
        projected.buttons = self.actor.buttons.clone();
        Ok(projected)
    }

    pub fn actor(&self) -> &InventoryPlayer {
        &self.actor
    }
    /// Persistent orientation only. Acknowledging a snapshot does not
    /// synthesize another command or retry its buttons.
    pub fn view(&self) -> Command {
        self.view.command()
    }
}

/// Every allocated instance has a strictly larger successor cursor.
/// The private view cannot know the host's cursor or previous owners.
/// Check successful assignments and actual instances, never rejected requests.
pub fn possible_instance(id: ItemId) -> bool {
    (1..ItemId::MAX).contains(&id)
}

fn cell(position: [f32; 3]) -> Result<RegionCoordinate, Reject> {
    RegionCoordinate::checked(position).ok_or(Reject::InvalidData)
}

impl Avatar {
    fn valid(&self, here: RegionCoordinate, scenario: &Scenario) -> bool {
        let c = Command {
            yaw: self.yaw,
            pitch: self.pitch,
            lean: self.lean,
            ..Command::default()
        };
        if self.climbing
            && (self.held_kind.is_some()
                || !Player::valid_climb(self.stance, self.velocity)
                || scenario.geometry().is_none_or(|m| m.ladders.is_empty()))
        {
            return false;
        }
        let level = if let Some(slot) = self.gesture {
            use crate::player::MotionMode;
            let Some(hold) = scenario
                .rules()
                .gestures()
                .and_then(|g| g.get(slot))
                .and_then(|g| g.hold)
            else {
                return false;
            };
            let mode = if self.climbing {
                MotionMode::Climb
            } else {
                MotionMode::Ground
            };
            // The public pose carries no private sprint intent. Require a
            // hold that is possible for at least one such intent.
            if !self.alive || self.held_kind.is_some() || !hold.permits(mode, self.stance, false) {
                return false;
            }
            hold.level_view
        } else {
            false
        };
        SeatView::valid_aim(c, self.stance, self.climbing, level)
            && Player::valid_position(self.feet)
            && self.velocity.into_iter().all(Player::valid_speed)
            && cell(self.feet).is_ok_and(|at| here.distance(at) <= 1)
            && self
                .held_kind
                .is_none_or(|k| scenario.rules().get(k).is_some_and(|r| r.usable))
    }
}

impl Personal {
    /// Validate against the agreed local definitions, not definitions
    /// reconstructed from the wire. No other player's inventory is needed.
    pub fn install(self, scenario: &Scenario) -> Result<LocalSeat, Reject> {
        use Reject::InvalidData;
        let Self {
            tick,
            id,
            player,
            life,
            gestures,
            kit,
            buttons,
            ack,
            view,
            peers,
        } = self;
        let here = cell(player.position)?;
        if !kit.is_carried()
            || !life.valid_at(tick)
            || peers.len() >= MAX_PLAYERS
            || peers.iter().enumerate().any(|(i, p)| {
                p.id == id || peers[..i].iter().any(|q| q.id == p.id) || !p.valid(here, scenario)
            })
        {
            return Err(InvalidData);
        }
        let mut actor: InventoryPlayer = scenario.for_observation()?.into();
        buttons.install(&mut actor, kit, tick, &life, false)?;
        let mut verified =
            HeldActions::from_definitions(scenario.rules().gestures().unwrap_or_default());
        verified.restore(gestures)?;
        let ladders = scenario.geometry().map_or(0, |m| m.ladders.len());
        if !player.valid_climb_motion()
            || !super::archive::valid_receipts(tick, ack, &actor, possible_instance)
            || !valid_controller(tick, &player, &life, &verified, &actor, ladders)
            || actor.state.ground_items().next().is_some()
            || !view.valid_at(&player, &verified)
        {
            return Err(InvalidData);
        }
        Ok(LocalSeat {
            tick,
            id,
            player,
            life,
            gestures: verified,
            actor,
            ack,
            view,
            peers,
        })
    }
}

impl LocalSeat {
    /// A complete update is installed atomically. Check even unchanged
    /// bodies because the observing player may have changed regions.
    pub fn check_ground(&self, ground: &BTreeMap<ItemId, VisibleItem>) -> Result<(), Reject> {
        let here = cell(self.player.position)?;
        if ground.len().saturating_add(self.actor.state.items().len())
            > crate::inventory::MAX_LOCAL_ITEMS
        {
            return Err(Reject::Full);
        }
        if self
            .actor
            .state
            .items()
            .iter()
            .any(|item| ground.contains_key(&item.id))
        {
            return Err(Reject::InvalidData);
        }
        for (&id, s) in ground {
            if id != s.pose.id
                || s.appeared > self.tick
                || cell(s.body(self.actor.rules())?.published_center())?.distance(here) > 1
            {
                return Err(Reject::InvalidData);
            }
        }
        Ok(())
    }
}

struct Seat<'a> {
    id: PlayerId,
    player: &'a Player,
    actor: &'a InventoryPlayer,
    life: &'a Life,
    gestures: &'a HeldActions,
    ack: Option<(u64, ItemId, bool)>,
    view: SeatView,
}

impl Seat<'_> {
    fn avatar(&self) -> Avatar {
        let aim = self.view.command();
        Avatar {
            id: self.id,
            feet: self.player.position,
            velocity: self.player.velocity,
            stance: self.player.stance(),
            climbing: self.player.is_climbing(),
            alive: self.life.alive(),
            yaw: aim.yaw,
            pitch: aim.pitch,
            lean: aim.lean,
            gesture: self.gestures.active_slot(),
            held_kind: self
                .actor
                .held()
                .and_then(|i| self.actor.state.item(i))
                .map(|item| item.kind),
        }
    }
}

impl Roster {
    fn observation_seat(&self, index: usize, id: PlayerId) -> Seat<'_> {
        let view = self
            .views
            .as_ref()
            .map_or_else(SeatView::default, |v| v[index]);
        if index == 0 {
            let g = &self.game;
            Seat {
                id,
                player: &g.player,
                actor: &g.actor,
                life: &g.life,
                gestures: &g.gestures,
                ack: g.loose.ack,
                view,
            }
        } else {
            let g = &self.others[index - 1];
            Seat {
                id,
                player: &g.player,
                actor: &g.actor,
                life: &g.life,
                gestures: &g.gestures,
                ack: g.ack,
                view,
            }
        }
    }
    /// Borrow the committed actor for a binding observation. Neither a
    /// scene-wide copy nor a speculative command is needed to read a cell.
    pub fn seat_inventory(&self, player: PlayerId) -> Option<&crate::inventory::actor::Actor> {
        let seat = self.player_ids()?.iter().position(|&id| id == player)?;
        self.complete
            .then(|| &self.observation_seat(seat, player).actor.inventory)
    }

    /// A manual release is placed after all seats finish. Its original
    /// sound anchor is not the body's interpolated or resting position.
    pub fn just_released(&self, id: ItemId) -> Option<VisibleItem> {
        if !self.complete {
            return None;
        }
        let body = self.game.loose.bodies.get(id)?;
        if body.appeared != self.tick() {
            return None;
        }
        let item = self.game.actor.state.ground_item(id)?;
        Some(VisibleItem::from_body(item, body))
    }

    /// The connection needs to observe each completed dose, even while
    /// an older image is in flight. No inventory or ground is copied here.
    pub fn seat_vision(&self, player: PlayerId) -> Option<crate::life::Vision> {
        let seat = self.player_ids()?.iter().position(|&id| id == player)?;
        self.complete
            .then(|| self.observation_seat(seat, player).life.vision())
    }

    /// In roster order for players and by ID for items. This projection
    /// does not advance physics, inventory revision or the delivery cursor.
    pub fn observation(&self, id: PlayerId) -> Result<Observation, Reject> {
        use Reject::InvalidData;
        let ids = self
            .player_ids()
            .filter(|_| self.complete)
            .ok_or(InvalidData)?;
        let seat = ids.iter().position(|&i| i == id).ok_or(InvalidData)?;
        let seen = self.observation_seat(seat, id);
        let here = cell(seen.player.position)?;
        let mut peers = Vec::with_capacity(ids.len() - 1);
        for (i, &other) in ids.iter().enumerate() {
            if i != seat {
                let guest = self.observation_seat(i, other);
                if here.distance(cell(guest.player.position)?) <= 1 {
                    peers.push(guest.avatar());
                }
            }
        }
        let personal = Personal {
            tick: self.tick(),
            id,
            player: seen.player.clone(),
            life: seen.life.clone(),
            gestures: seen.gestures.clone(),
            kit: seen.actor.carried(),
            buttons: SavedButtons::capture(seen.actor),
            ack: seen.ack,
            view: seen.view,
            peers,
        };
        let inventory = &self.game.actor.state;
        let ground = self
            .game
            .loose
            .bodies
            .visible_bodies(here)
            .map(|body| {
                let item = inventory.ground_item(body.id).ok_or(InvalidData)?;
                Ok((body.id, VisibleItem::from_body(item, body)))
            })
            .collect::<Result<_, Reject>>()?;
        Ok(Observation { personal, ground })
    }
}
