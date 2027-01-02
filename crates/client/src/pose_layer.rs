//! One animation timeline shared by the body and its first-person view.
//! No input, UI, capture, mesh or renderer dependencies.
mod resume;
use crate::gesture_clock::{GestureClock, GestureTime};
use crate::{
    animation_set::{HandBase, OverlayRole},
    held_actions::{Change, HeldActions},
};
use native_engine::player::MotionState;
use native_host::session_save::imported::Stride;

#[derive(PartialEq)]
enum Playback {
    EquipOrSprint,
    Using,
    Holding,
}

/// A transition may already be in progress at local tick zero. Keep the
/// elapsed part separate so later transitions use the ordinary local clock.
#[derive(Clone, Copy)]
struct ClipStart {
    tick: u64,
    age: u32,
}

impl ClipStart {
    fn at(tick: u64) -> Self {
        Self { tick, age: 0 }
    }

    // At local zero there is no previous interval to interpolate from.
    fn fraction(self, ticks: u64, alpha: f32) -> f32 {
        if ticks == 0 && self.age > 0 {
            1.
        } else {
            alpha
        }
    }

    fn elapsed(self, tick: u64) -> u64 {
        tick.saturating_sub(self.tick)
            .saturating_add(u64::from(self.age))
    }
}

/// Equipment owns one upper-body overlay. Sprint clips are a reversible
/// pair authored from the last draw pose. Release blends the arm branches
/// back to the moving base while the rigid prop retains its socket rotation.
struct Equipment {
    draw_slot: usize,
    playback: Playback,
    slot: usize,
    since: ClipStart,
    drawn: ClipStart,
    sprint: Option<[usize; 2]>,
    running: bool,
    hook: usize,
    release: Option<ClipStart>,
    last_stride: Option<(ClipStart, [f32; 2])>,
}
impl Equipment {
    fn start_use(&mut self, slot: usize, since: ClipStart) {
        self.slot = slot;
        self.since = since;
        self.playback = Playback::Using;
    }
}

use native_engine::inventory::equipment::RELEASE_TICKS;
const BLEND_IN: f32 = 6.;

pub(super) struct PoseLayer {
    // Standalone captures own their controller. The live client takes it
    // during setup and delivers events, never reading stance back from clips.
    pub(super) held: Option<HeldActions>,
    externally_busy: bool,
    roles: Vec<OverlayRole>,
    gesture_count: usize,
    stance: native_engine::PlayerStance,
    durations: Vec<u32>,
    clock: GestureClock<usize>,
    equipment: Option<Equipment>,
}

impl PoseLayer {
    pub(super) fn new(roles: Vec<OverlayRole>, durations: Vec<u32>) -> Result<Self, &'static str> {
        if roles.len() != durations.len() {
            return Err("Missing overlay duration");
        }
        let mut holds = Vec::new();
        for (i, role) in roles.iter().enumerate() {
            match *role {
                OverlayRole::Gesture(hold) => {
                    if holds.len() != i {
                        return Err("Gestures must precede action clips");
                    }
                    holds.push(hold.map(Into::into));
                }
                OverlayRole::Action { hands: Some(h), .. }
                    if roles.get(h) != Some(&OverlayRole::Hands)
                        || durations[i] != durations[h] =>
                {
                    return Err("Action requires a matching first-person clip duration");
                }
                _ => {}
            }
        }
        Ok(Self {
            gesture_count: holds.len(),
            stance: native_engine::PlayerStance::Stand,
            held: Some(HeldActions::new(holds)),
            externally_busy: false,
            roles,
            durations,
            clock: GestureClock::new(),
            equipment: None,
        })
    }

    pub(super) fn gesture_count(&self) -> usize {
        self.gesture_count
    }

    pub(super) fn is_action(&self, slot: usize) -> bool {
        matches!(self.roles.get(slot), Some(OverlayRole::Action { .. }))
    }

    /// Reports are written after playback, when only the sampled physical slot remains.
    pub(super) fn action_owner(&self, slot: usize) -> Option<usize> {
        match self.roles.get(slot)? {
            OverlayRole::Gesture(_) => None,
            OverlayRole::Action { .. } => Some(slot),
            OverlayRole::Hands => self.roles.iter().position(
                |role| matches!(role, OverlayRole::Action { hands: Some(i), .. } if *i == slot),
            ),
        }
    }

    pub(super) fn select_gesture(&mut self, slot: usize, ticks: u64) -> Result<(), &'static str> {
        if slot >= self.gesture_count {
            return Err("Gesture is not installed");
        }
        // Also gate direct bindings. An existing one-shot keeps its timeline.
        if !crate::held_actions::gestures_allowed(self.stance, self.equipment.is_some()) {
            return Ok(());
        }
        let event = self
            .held
            .as_mut()
            .ok_or("Gesture input belongs to simulation")?
            .select(slot);
        self.present(event, false, ticks)
    }

    pub(super) fn observe(
        &mut self,
        event: native_engine::simulation::GestureEvent,
        looping: bool,
        ticks: u64,
    ) -> Result<(), &'static str> {
        if event.reset {
            self.reset_life();
            return Ok(());
        }
        self.externally_busy = event.busy;
        self.present(event.change, looping, ticks)
    }

    fn present(
        &mut self,
        event: Option<Change>,
        looping: bool,
        ticks: u64,
    ) -> Result<(), &'static str> {
        match event {
            Some(Change::Start(i)) if i >= self.gesture_count => return Ok(()),
            Some(Change::Start(i)) if looping => {
                self.clock.start(i, ticks, self.durations[i], true)?
            }
            Some(Change::Start(i)) => self.clock.play(i, ticks, self.durations[i])?,
            Some(Change::Stop) => self.clock.cancel(ticks)?,
            None => {}
        }
        Ok(())
    }

    /// The caller resolves the logical action once. A pending or accepted
    /// posture owns the layer until it is released by the character controller.
    pub(super) fn play_action(&mut self, slot: usize, ticks: u64) -> Result<bool, &'static str> {
        if !self.is_action(slot) {
            return Err("Action is not installed");
        }
        if self
            .held
            .as_ref()
            .map_or(self.externally_busy, HeldActions::busy)
        {
            return Ok(false);
        }
        self.clock.play(slot, ticks, self.durations[slot])?;
        Ok(true)
    }

    /// Opposite movement keys can cancel for a few ticks during a strafe
    /// reversal. Keep the sprint pose and step clock together for at most
    /// 50ms. Releasing sprint or changing equipment clears the history.
    pub(super) fn hand_motion(
        &mut self,
        mut motion: MotionState,
        mut wish: [f32; 2],
        ticks: u64,
    ) -> (MotionState, [f32; 2]) {
        if let Some(e) = &mut self.equipment {
            if !motion.sprinting {
                e.last_stride = None;
            } else if motion.requested_moving {
                e.last_stride = Some((ClipStart::at(ticks), wish));
            } else if let Some((last, direction)) = e.last_stride
                && last.elapsed(ticks) <= u64::from(Stride::HOLD_TICKS)
            {
                motion.requested_moving = true;
                wish = direction;
            }
        }
        (motion, wish)
    }

    pub(super) fn resolve(&mut self, state: &MotionState, ticks: u64) -> Result<(), &'static str> {
        self.stance = state.stance;
        if let Some(e) = &mut self.equipment
            && e.playback != Playback::Using
            && let Some([start, stop]) = e.sprint
        {
            let wants = state.sprinting && state.requested_moving;
            let duration = u64::from(self.durations[e.slot]);
            let elapsed = if e.playback == Playback::Holding {
                duration
            } else {
                e.since.elapsed(ticks)
            };
            if e.running != wants
                && (elapsed >= duration || [start, stop].contains(&e.slot))
                && e.release.is_none()
            {
                // A reversal just after loading can point before local zero.
                e.since = ClipStart {
                    tick: ticks,
                    age: duration.saturating_sub(elapsed) as u32,
                };
                e.playback = Playback::EquipOrSprint;
                e.slot = if wants { start } else { stop };
                e.running = wants;
            }
        }
        let change = self.held.as_mut().and_then(|held| held.resolve(state));
        self.present(change, true, ticks)
    }

    pub(super) fn cancel(&mut self, ticks: u64) -> Result<(), &'static str> {
        self.clock.cancel(ticks)?;
        if let Some(held) = &mut self.held {
            held.cancel();
        }
        self.externally_busy = false;
        Ok(())
    }

    pub(super) fn reset(&mut self) {
        if let Some(held) = &mut self.held {
            held.cancel();
        }
        self.externally_busy = false;
        self.clock.reset();
    }

    /// A death can interrupt a use without changing item ID. Restore the
    /// last draw pose without re-equipping, replaying audio or undoing release.
    pub(super) fn reset_life(&mut self) {
        self.reset();
        if let Some(e) = &mut self.equipment {
            e.slot = e.draw_slot;
            e.playback = Playback::Holding;
            e.running = false;
            e.last_stride = None;
        }
    }

    /// One clock for hands and body. Hold the last sample until the instance changes.
    pub(super) fn equip(
        &mut self,
        slot: Option<usize>,
        ticks: u64,
        hook: usize,
        sprint: Option<[usize; 2]>,
    ) -> Result<(), &'static str> {
        if let Some(i) = slot {
            if !self.is_action(i) {
                return Err("Expected an equipment action");
            }
            self.cancel(ticks)?;
        }
        if let Some([a, b]) = sprint
            && (!self.is_action(a) || !self.is_action(b) || self.durations[a] != self.durations[b])
        {
            return Err("Invalid sprint pair");
        }
        self.equipment = slot.map(|slot| Equipment {
            draw_slot: slot,
            playback: Playback::EquipOrSprint,
            slot,
            since: ClipStart::at(ticks),
            drawn: ClipStart::at(ticks),
            sprint,
            running: false,
            hook,
            release: None,
            last_stride: None,
        });
        Ok(())
    }

    /// Queried when a new instance is equipped, before any use or sprint.
    #[cfg(test)]
    pub(super) fn held_duration(&self) -> Option<u32> {
        self.equipment.as_ref().map(|e| self.durations[e.slot])
    }

    /// Simulation has already checked the Equip deadline on its input clock.
    /// Keep both cameras on one timeline without a second 60 Hz deadline.
    pub(super) fn use_held(&mut self, slot: usize, tick: u64) -> bool {
        let Some(e) = self.equipment.as_mut() else {
            return false;
        };
        if e.release.is_some() || tick < e.since.tick {
            return false;
        }
        e.start_use(slot, ClipStart::at(tick));
        true
    }

    pub(super) fn cancel_release(&mut self) {
        if let Some(e) = &mut self.equipment {
            e.release = None;
        }
    }

    pub(super) fn releasing(&mut self, tick: u64) -> bool {
        let Some(e) = &mut self.equipment else {
            return false;
        };
        let start = e.release.get_or_insert(ClipStart::at(tick));
        start.elapsed(tick) < RELEASE_TICKS
    }

    pub(super) fn arm_weight(&self, ticks: u64, alpha: f32) -> Option<(usize, f32)> {
        let e = self.equipment.as_ref()?;
        let since = |start: ClipStart| {
            (start.elapsed(ticks) as f32 - 1. + start.fraction(ticks, alpha)).max(0.)
        };
        let smooth = |v: f32| {
            let a = v.clamp(0., 1.);
            a * a * (3. - 2. * a)
        };
        let enter = smooth(since(e.drawn) / BLEND_IN);
        let exit = e
            .release
            .map_or(1., |start| 1. - smooth(since(start) / RELEASE_TICKS as f32));
        Some((e.hook, enter * exit))
    }

    pub(super) fn hand_base(&self, ticks: u64) -> Result<HandBase, &'static str> {
        Ok(
            match self.sample(ticks, 1., false)?.map(|t| self.roles[t.id]) {
                Some(OverlayRole::Gesture(_)) => HandBase::Idle,
                Some(OverlayRole::Action { base, .. }) => base,
                _ => HandBase::Motion,
            },
        )
    }

    pub(super) fn sample(
        &self,
        ticks: u64,
        alpha: f32,
        first_person: bool,
    ) -> Result<Option<GestureTime<usize>>, &'static str> {
        let mut time = self.clock.sample(ticks, alpha)?;
        if let Some(e) = &self.equipment {
            let (id, start) = (e.slot, e.since);
            let end = u64::from(self.durations[id]);
            let (elapsed, alpha) = if e.playback == Playback::Holding {
                (end, 1.)
            } else {
                (start.elapsed(ticks), start.fraction(ticks, alpha))
            };
            time = Some(GestureTime {
                id,
                ticks: elapsed.min(end),
                alpha: if elapsed > end { 1. } else { alpha },
            });
        }
        // Resolve after interpolation so the previous interval also uses its own variant.
        if first_person
            && let Some(t) = &mut time
            && let OverlayRole::Action { hands: Some(h), .. } = self.roles[t.id]
        {
            t.id = h;
        }
        Ok(time)
    }

    pub(super) fn duration(&self, i: usize) -> u32 {
        self.durations[i]
    }
    #[cfg(test)]
    pub(super) fn stop(&mut self, i: usize, ticks: u64) -> Result<(), &'static str> {
        self.clock.stop(i, ticks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation_set::Hold;
    use OverlayRole::{Action, Gesture, Hands};
    use native_engine::{Player, PlayerInput};

    pub(super) fn layer() -> PoseLayer {
        PoseLayer::new(
            vec![
                Gesture(None),
                Gesture(Some(Hold {
                    fade_ticks: 0,
                    stance: None,
                    level_view: false,
                })),
                Hands,
                Action {
                    hands: Some(2),
                    base: HandBase::Motion,
                },
                Action {
                    hands: None,
                    base: HandBase::Idle,
                },
            ],
            vec![8, 12, 9, 9, 6],
        )
        .unwrap()
    }

    #[test]
    fn one_clock_drives_both_views_even_at_replacement_and_end() {
        let mut p = layer();
        assert!(p.play_action(3, 10).unwrap());
        for (tick, alpha) in [(10, 1.), (12, 0.375), (19, 1.), (20, 0.)] {
            let body = p.sample(tick, alpha, false).unwrap().unwrap();
            let hands = p.sample(tick, alpha, true).unwrap().unwrap();
            assert_eq!((body.id, hands.id), (3, 2));
            assert_eq!((body.ticks, body.alpha), (hands.ticks, hands.alpha));
        }
        assert!(p.sample(20, 0.25, true).unwrap().is_none());
        assert_eq!(p.hand_base(12).unwrap(), HandBase::Motion);
        p.play_action(3, 21).unwrap();
        p.play_action(4, 25).unwrap();
        assert_eq!(p.sample(25, 0.75, true).unwrap().unwrap().id, 2);
        assert_eq!(p.sample(25, 1., true).unwrap().unwrap().id, 4);
        assert_eq!(p.hand_base(25).unwrap(), HandBase::Idle);
        assert_eq!(
            p.sample(27, 1., true).unwrap(),
            p.sample(27, 1., false).unwrap()
        );
        p.cancel(28).unwrap();
        assert_eq!(p.hand_base(28).unwrap(), HandBase::Motion);
        assert!(p.sample(28, 1., false).unwrap().is_none());
    }

    #[test]
    fn respawn_ends_a_live_loop_in_both_views_and_preserves_equipment() {
        use native_engine::{
            Simulator, World,
            ground::DropWorld,
            life::Life,
            simulation::{PlayerTick, Session},
        };
        let mut layer = layer();
        let mut held = layer.held.take().unwrap();
        let mut life = Life::default();
        let mut player = Player::spawn([0.; 3]);
        let mut world = World::demo(7, 0);
        world.obstacles.clear();
        let sim = Simulator::new(1).unwrap();
        for tick in 1..=22 {
            match tick {
                2 => assert!(held.queue(native_engine::gestures::Command::Select(1))),
                4 => {
                    life.damage(100, false);
                }
                5 => assert!(
                    Session::respawn_player(
                        &mut player,
                        &mut life,
                        &mut held,
                        [0.; 3],
                        DropWorld::default(),
                        None
                    )
                    .unwrap()
                ),
                20 => assert!(held.queue(native_engine::gestures::Command::Select(0))),
                22 => {
                    layer.equip(Some(3), tick - 1, 0, None).unwrap();
                    life.damage(100, false);
                }
                _ => {}
            }
            let turn = PlayerTick {
                lean: None,
                tick,
                input: Default::default(),
                ladder: Default::default(),
                desired: Default::default(),
                direction: glam::Vec3::NEG_Z,
                world: &mut world,
                simulator: &sim,
                scene: Default::default(),
                attached: false,
            }
            .for_respawn(tick == 5);
            let result =
                Session::advance_player(turn, &mut player, &mut life, &mut held, None, None)
                    .unwrap();
            let g = result.gestures;
            layer.observe(g.before, false, tick - 1).unwrap();
            layer.observe(g.after, true, tick).unwrap();
            layer.resolve(&result.movement.motion, tick).unwrap();
            if tick == 2 {
                assert_eq!(g.after.change, Some(Change::Start(1)));
            }
            if tick == 4 {
                assert!(!held.busy());
            }
            for first in [false, true] {
                let pose = layer.sample(tick, 1., first).unwrap().map(|t| t.id);
                match tick {
                    2..=3 => assert_eq!(pose, Some(1)),
                    4..=19 => assert_eq!(pose, None, "old loop at tick {tick}"),
                    20..=21 => assert_eq!(pose, Some(0), "one-shot needs no busy flag"),
                    22 => assert_eq!(pose, Some(if first { 2 } else { 3 })),
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn respawn_stops_use_and_holds_the_same_equipped_pose_without_restarting_it() {
        let mut layer = layer();
        layer.equip(Some(3), 1, 29, None).unwrap();
        let samples = |layer: &PoseLayer, tick| {
            [false, true].map(|first| layer.sample(tick, 1., first).unwrap().unwrap())
        };
        let held = samples(&layer, 15);
        assert!(layer.use_held(4, 16));
        assert_ne!(samples(&layer, 16), held);
        layer
            .observe(
                native_engine::simulation::GestureEvent {
                    change: None,
                    busy: false,
                    reset: true,
                },
                true,
                17,
            )
            .unwrap();
        assert_eq!(samples(&layer, 18), held);
        assert_eq!(layer.arm_weight(18, 1.), Some((29, 1.)));
        assert!(layer.use_held(4, 19));
    }

    #[test]
    fn respawn_recovers_sprint_clips_but_focus_loss_does_not_cancel_use() {
        let role = Action {
            hands: None,
            base: HandBase::Idle,
        };
        let mut layer = PoseLayer::new(vec![role; 4], vec![28, 8, 8, 138]).unwrap();
        let sprint = Player::spawn([0.; 3]).motion_state(PlayerInput {
            wish_direction: [0., -1.],
            sprint: true,
            jump: false,
        });
        layer.equip(Some(0), 0, 29, Some([1, 2])).unwrap();
        layer.resolve(&sprint, 30).unwrap();
        assert_eq!(layer.sample(30, 1., false).unwrap().unwrap().id, 1);
        assert!(layer.use_held(3, 31));
        layer.reset();
        layer.resolve(&sprint, 32).unwrap();
        assert_eq!(layer.sample(32, 1., false).unwrap().unwrap().id, 3);
        layer.reset_life();
        let held = layer.sample(33, 0.5, false).unwrap().unwrap();
        assert_eq!((held.id, held.ticks, held.alpha), (0, 28, 1.));
        layer.resolve(&sprint, 34).unwrap();
        assert_eq!(layer.sample(34, 1., false).unwrap().unwrap().id, 1);
    }

    #[test]
    fn pending_and_active_postures_cannot_be_displaced_by_an_action() {
        let mut p = layer();
        p.select_gesture(1, 1).unwrap();
        assert!(!p.play_action(3, 1).unwrap());
        p.resolve(
            &Player::spawn([0.; 3]).motion_state(PlayerInput::default()),
            2,
        )
        .unwrap();
        assert!(!p.play_action(4, 3).unwrap());
        assert_eq!(p.sample(50, 1., true).unwrap().unwrap().id, 1);
        p.select_gesture(1, 51).unwrap();
        assert!(p.play_action(3, 51).unwrap());
        assert!(p.select_gesture(3, 52).is_err());
        assert!(p.play_action(2, 52).is_err());
        assert!(p.play_action(0, 52).is_err());
        assert_eq!(p.sample(52, 1., true).unwrap().unwrap().id, 2);
        p.reset();
        assert!(p.sample(52, 1., true).unwrap().is_none());
    }

    #[test]
    fn prone_blocks_new_gestures_without_restarting_a_running_clip() {
        let mut p = layer();
        let mut state = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        p.select_gesture(0, 0).unwrap();
        state.stance = native_engine::PlayerStance::Prone;
        p.resolve(&state, 1).unwrap();
        p.select_gesture(0, 2).unwrap();
        assert_eq!(p.sample(3, 1., false).unwrap().unwrap().ticks, 3);
        p.reset();
        p.select_gesture(0, 4).unwrap();
        p.select_gesture(1, 4).unwrap();
        assert!(!p.held.as_ref().unwrap().busy());
        assert!(p.sample(4, 1., true).unwrap().is_none());
        state.stance = native_engine::PlayerStance::Stand;
        p.resolve(&state, 5).unwrap();
        p.select_gesture(0, 6).unwrap();
        assert!(p.sample(6, 1., true).unwrap().is_some());
    }

    #[test]
    fn invalid_variants_and_missing_or_unequal_durations_fail_at_load() {
        let action = Action {
            hands: Some(0),
            base: HandBase::Motion,
        };
        assert!(PoseLayer::new(vec![Hands, action], vec![4, 5]).is_err());
        assert!(PoseLayer::new(vec![Gesture(None), action], vec![4, 4]).is_err());
        assert!(PoseLayer::new(vec![Hands, action], vec![4]).is_err());
        assert!(PoseLayer::new(vec![action, Gesture(None)], vec![4, 4]).is_err());
    }

    #[test]
    fn gear_blocks_direct_and_held_gestures_through_release_without_queueing() {
        let mut p = layer();
        let state = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        p.equip(Some(3), 1, 29, None).unwrap();
        for tick in [1, 14, 16] {
            if tick == 16 {
                assert!(p.releasing(tick));
            }
            p.select_gesture(0, tick).unwrap();
            p.select_gesture(1, tick).unwrap();
            p.resolve(&state, tick).unwrap();
            assert!(!p.held.as_ref().unwrap().busy());
            assert_eq!(p.sample(tick, 1., false).unwrap().unwrap().id, 3);
            assert_eq!(p.sample(tick, 1., true).unwrap().unwrap().id, 2);
        }
        p.equip(None, 28, 29, None).unwrap();
        assert!(p.sample(28, 1., false).unwrap().is_none());
        p.select_gesture(0, 29).unwrap();
        assert_eq!(p.sample(29, 1., false).unwrap().unwrap().id, 0);
    }

    #[test]
    fn held_action_clamps_without_changing_view_or_repeating_equip() {
        let mut p = PoseLayer::new(
            vec![
                Action {
                    hands: Some(1),
                    base: HandBase::Idle,
                },
                Hands,
            ],
            vec![28, 28],
        )
        .unwrap();
        p.equip(Some(0), 100, 29, None).unwrap();
        for (tick, expected) in [(100, 0), (114, 14), (128, 28), (129, 28), (800, 28)] {
            for first in [false, true] {
                let t = p.sample(tick, 0.5, first).unwrap().unwrap();
                assert_eq!((t.id, t.ticks), (usize::from(first), expected));
                if tick > 128 {
                    assert_eq!(t.alpha, 1.);
                }
            }
        }
        p.equip(None, 801, 29, None).unwrap();
        assert!(p.sample(801, 1., false).unwrap().is_none());
        assert!(p.equip(Some(1), 802, 29, None).is_err());
    }

    #[test]
    fn short_strafe_gap_neither_restarts_sprint_nor_stalls_the_step() {
        let role = Action {
            hands: None,
            base: HandBase::Idle,
        };
        let mut p = PoseLayer::new(vec![role; 3], vec![48, 18, 18]).unwrap();
        p.equip(Some(0), 0, 29, Some([1, 2])).unwrap();
        let player = Player::spawn([0.; 3]);
        for (tick, right, sprint, expected, slot) in [
            (48, -1., true, -1., 1),
            (49, 0., true, -1., 1),
            (51, 0., true, -1., 1),
            (52, 1., true, 1., 1),
            (56, 0., true, 0., 2),
            (60, 1., true, 1., 1),
            (61, 0., false, 0., 2),
            (62, 0., true, 0., 2),
        ] {
            let wish = [right, 0.];
            let state = player.motion_state(PlayerInput {
                sprint,
                wish_direction: wish,
                ..Default::default()
            });
            let (visual, direction) = p.hand_motion(state, wish, tick);
            assert_eq!(direction, [expected, 0.]);
            assert_eq!(visual.requested_moving, expected != 0.);
            p.resolve(&visual, tick).unwrap();
            let sample = p.sample(tick, 1., true).unwrap().unwrap();
            assert_eq!(sample.id, slot);
            if tick == 52 {
                assert_eq!(sample.ticks, 4);
            }
        }
    }

    #[test]
    fn sprint_waits_for_draw_and_reverses_at_the_current_phase() {
        let role = Action {
            hands: None,
            base: HandBase::Idle,
        };
        let mut p = PoseLayer::new(vec![role; 3], vec![48, 18, 18]).unwrap();
        p.equip(Some(0), 100, 29, Some([1, 2])).unwrap();
        let player = Player::spawn([0.; 3]);
        let state = |sprint| {
            player.motion_state(PlayerInput {
                sprint,
                wish_direction: [1., 0.],
                ..Default::default()
            })
        };
        for (tick, want, id, phase) in [
            (147, true, 0, 47),
            (148, true, 1, 0),
            (155, true, 1, 7),
            (155, false, 2, 11),
            (162, false, 2, 18),
            (250, true, 1, 0),
        ] {
            p.resolve(&state(want), tick).unwrap();
            let t = p.sample(tick, 1., true).unwrap().unwrap();
            assert_eq!((t.id, t.ticks), (id, phase));
        }
        assert!(p.releasing(251));
        assert_eq!(p.arm_weight(257, 1.), Some((29, 0.5)));
        assert!(!p.releasing(263));
        assert_eq!(p.arm_weight(263, 1.), Some((29, 0.)));
    }
}
