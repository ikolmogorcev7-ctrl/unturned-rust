//! Hand and gesture arbitration spans movement. Only tick inputs and
//! gameplay state enter here. A missing view cannot suppress a transition.
use crate::{
    Player, PlayerStance,
    gestures::{Change, HeldActions},
    ground::{Aim, WaterVolume},
    inventory::{
        actor::{Actor, Buttons, TickEvents},
        refill::Hit,
    },
    life::Life,
    player::MotionState,
};

/// A player's inventory and button latches have one lifetime. The owner can
/// move between drivers without an open menu, a model or a pending UI event.
pub struct InventoryPlayer {
    pub inventory: Actor,
    pub buttons: Buttons,
    waters: Option<std::sync::Arc<[WaterVolume]>>,
}

impl From<Actor> for InventoryPlayer {
    fn from(actor: Actor) -> Self {
        Self {
            waters: actor.rules().water_sources(),
            inventory: actor,
            buttons: Buttons::default(),
        }
    }
}
impl std::ops::Deref for InventoryPlayer {
    type Target = Actor;
    fn deref(&self) -> &Actor {
        &self.inventory
    }
}
impl InventoryPlayer {
    /// Numeric profile data is authoritative even when the map has no renderer.
    /// Older profiles can supply scene-local water volumes.
    pub fn hands<'a>(&'a mut self, fallback: &'a [WaterVolume], input_enabled: bool) -> Hands<'a> {
        Hands {
            actor: &mut self.inventory,
            buttons: &mut self.buttons,
            waters: self.waters.as_deref().unwrap_or(fallback),
            input_enabled,
        }
    }
}

/// Input can be gated (e.g. while a menu is open). Completion and selection
/// still run. The same bundle can be borrowed from an offline or network peer.
pub struct Hands<'a> {
    pub actor: &'a mut Actor,
    pub buttons: &'a mut Buttons,
    pub waters: &'a [WaterVolume],
    pub input_enabled: bool,
}
impl Hands<'_> {
    /// Resolve held buttons after inventory commands and before the life
    /// clock advances. Opening a menu only gates new input. A caller of
    /// the standalone hands adapter pairs this with one step after the
    /// life clock advances. Session::advance_player handles both itself.
    pub fn begin_tick(&mut self, life: &Life) {
        self.buttons
            .begin_tick(self.actor.ready_target(life), life, self.input_enabled);
    }

    pub fn step(
        &mut self,
        life: &mut Life,
        tick: u64,
        climbing: bool,
        aim: Option<Aim<'_>>,
    ) -> TickEvents {
        self.step_with(life, tick, climbing, |waters| {
            aim.and_then(|a| a.hit(waters))
        })
    }

    fn step_with(
        &mut self,
        life: &mut Life,
        tick: u64,
        climbing: bool,
        mut refill: impl FnMut(&[WaterVolume]) -> Option<Hit<'static>>,
    ) -> TickEvents {
        self.actor.step(
            self.buttons,
            life,
            tick,
            climbing,
            self.input_enabled,
            || refill(self.waters),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GestureEvent {
    /// A death also ends any playing one-shot. Idle hands alone do not.
    pub reset: bool,
    pub change: Option<Change>,
    pub busy: bool,
}

/// Resolve queued input before the controller chooses a posture. Resolve the
/// held gesture only after movement, life and equipment have all committed.
#[must_use]
pub struct ActionStart {
    event: GestureEvent,
    pub requested: Option<PlayerStance>,
}

/// Two ordered transitions for a local consumer. A remote consumer only
/// needs the resolved change after a conflicting hand action has won.
pub struct GestureEvents {
    pub before: GestureEvent,
    pub after: GestureEvent,
    pub gesture: Option<Change>,
}
/// Committed action events for one tick, without clip names, audio sources
/// or presentation callbacks. The renderer can drop the whole frame. A peer
/// can instead consume just the final gesture and the equipment transition.
#[must_use]
pub struct ActionEvents {
    pub hands: TickEvents,
    pub gestures: GestureEvents,
}

impl ActionStart {
    /// Resolve hands before the final gesture. Climbing is the actual result
    /// of movement, not an input request or the current animation.
    pub fn commit(
        self,
        tick: u64,
        hands: &mut Hands<'_>,
        gestures: &mut HeldActions,
        motion: &MotionState,
        life: &mut Life,
        refill: impl FnMut(&[WaterVolume]) -> Option<Hit<'static>>,
    ) -> ActionEvents {
        let items = hands.step_with(
            life,
            tick,
            motion.mode == crate::player::MotionMode::Climb,
            refill,
        );
        let gestures = self.finish(gestures, motion, life, hands.actor.hands_busy());
        ActionEvents {
            hands: items,
            gestures,
        }
    }

    pub fn begin(
        gestures: &mut HeldActions,
        player: &mut Player,
        alive: bool,
        hands_busy: bool,
        desired: PlayerStance,
    ) -> Self {
        let mut change = None;
        let mut requested = None;
        if alive {
            change = gestures.begin(player.stance(), hands_busy);
            requested = gestures.requested_stance(player);
            player.request_stance(requested.unwrap_or(desired));
        }
        Self {
            event: GestureEvent {
                reset: false,
                change,
                busy: gestures.busy(),
            },
            requested,
        }
    }

    pub fn finish(
        self,
        gestures: &mut HeldActions,
        motion: &MotionState,
        life: &Life,
        hands_busy: bool,
    ) -> GestureEvents {
        let allowed = !hands_busy && life.alive();
        let change = gestures.after_motion(motion, allowed);
        GestureEvents {
            before: self.event,
            after: GestureEvent {
                reset: !life.alive(),
                change,
                busy: gestures.busy(),
            },
            gesture: if allowed {
                change.or(self.event.change)
            } else {
                None
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gestures::{Command, Hold, RequiredStance};

    #[test]
    fn hand_claim_during_motion_prevents_a_stale_gesture_start() {
        for hold in [
            None,
            Some(Hold {
                stance: Some(RequiredStance::Stand),
                level_view: false,
            }),
        ] {
            for claimed in [false, true] {
                let mut g = HeldActions::new(vec![hold]);
                let mut player = Player::spawn([0.; 3]);
                assert!(g.queue(Command::Select(0)));
                let start =
                    ActionStart::begin(&mut g, &mut player, true, false, PlayerStance::Stand);
                let motion = player.motion_state(Default::default());
                let changes = start.finish(&mut g, &motion, &Life::default(), claimed);
                assert_eq!(changes.before.busy, hold.is_some());
                assert_eq!(
                    changes.before.change,
                    hold.is_none().then_some(Change::Start(0))
                );
                assert_eq!(changes.after.busy, !claimed && hold.is_some());
                assert_eq!(
                    changes.after.change,
                    changes.after.busy.then_some(Change::Start(0))
                );
                assert_eq!(changes.gesture, (!claimed).then_some(Change::Start(0)));
                assert_eq!(g.active_slot(), changes.after.busy.then_some(0));
            }
        }
    }
}
