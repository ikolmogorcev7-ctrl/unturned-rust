//! Rebase the equipped overlay once. No inventory or input state lives here.
use super::*;
use native_host::session_save::imported::{HeldPhase, SprintPhase};

impl PoseLayer {
    pub(crate) fn held_phase(&self, ticks: u64, id: u32) -> Option<HeldPhase> {
        let e = self.equipment.as_ref()?;
        let sprint = e.sprint.and_then(|pair| {
            (e.playback == Playback::EquipOrSprint && e.slot == pair[usize::from(!e.running)]).then(
                || SprintPhase {
                    running: e.running,
                    duration: self.durations[e.slot],
                    age: e
                        .since
                        .elapsed(ticks)
                        .min(u64::from(self.durations[e.slot])) as u32,
                },
            )
        });
        let stride = e.last_stride.and_then(|(start, direction)| {
            let age = start.elapsed(ticks);
            (age < u64::from(Stride::HOLD_TICKS)).then_some(Stride {
                age: age as u8,
                direction,
            })
        });
        (sprint.is_some() || stride.is_some()).then_some(HeldPhase { id, sprint, stride })
    }

    /// The actor has already installed the correct instance, draw, release
    /// and use. Resolve the saved direction with this binding's sprint pair.
    pub(crate) fn resume_held_phase(&mut self, phase: &HeldPhase) -> Result<(), &'static str> {
        let e = self
            .equipment
            .as_mut()
            .ok_or("Missing equipment for saved stride")?;
        if let Some(s) = phase.sprint {
            let pair = e.sprint.ok_or("Missing sprint clips for saved item")?;
            let slot = pair[usize::from(!s.running)];
            if e.playback != Playback::Holding
                || s.duration != self.durations[slot]
                || s.age > s.duration
            {
                return Err("Invalid saved sprint transition");
            }
            e.running = s.running;
            e.slot = slot;
            e.playback = Playback::EquipOrSprint;
            e.since = ClipStart {
                tick: 0,
                age: s.age,
            };
        }
        e.last_stride = phase.stride.map(|s| {
            (
                ClipStart {
                    tick: 0,
                    age: u32::from(s.age),
                },
                s.direction,
            )
        });
        Ok(())
    }

    pub(crate) fn resume(
        &mut self,
        gesture: Option<usize>,
        draw_age: Option<u32>,
        release_age: Option<u32>,
        using: Option<(usize, u32)>,
    ) -> Result<(), &'static str> {
        let Some(e) = self.equipment.as_mut() else {
            if let Some(slot) = gesture {
                if !matches!(self.roles.get(slot), Some(OverlayRole::Gesture(Some(_)))) {
                    return Err("Restored gesture is not a hold");
                }
                self.clock.start(slot, 0, self.durations[slot], true)?;
                self.externally_busy = true;
            }
            return Ok(());
        };

        // set_loadout has just bound the correct instance at local tick zero.
        // Holstering can overlap an unfinished draw, with independent weights.
        e.drawn.age = draw_age.unwrap_or(BLEND_IN as u32);
        e.since = e.drawn;
        if draw_age.is_none() {
            e.playback = Playback::Holding;
        }
        e.release = release_age.map(|age| ClipStart { tick: 0, age });
        if let Some((slot, age)) = using {
            if draw_age.is_some() || e.release.is_some() {
                return Err("Use cannot overlap an equipment transition");
            }
            e.start_use(slot, ClipStart { tick: 0, age });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::layer, *};
    use native_engine::{Player, PlayerInput};

    fn load() -> PoseLayer {
        let mut p = layer();
        p.equip(Some(3), 0, 29, None).unwrap();
        p
    }

    #[test]
    fn ready_is_fully_drawn_on_the_first_frame_and_new_actions_use_local_time() {
        let mut p = load();
        p.resume(Some(1), None, None, None).unwrap();
        for (first, id) in [(false, 3), (true, 2)] {
            let time = p.sample(0, 0., first).unwrap().unwrap();
            assert_eq!((time.id, time.ticks, time.alpha), (id, 9, 1.));
        }
        assert_eq!(p.arm_weight(0, 0.), Some((29, 1.)));
        assert!(p.use_held(4, 1));
        assert_eq!(p.sample(3, 1., true).unwrap().unwrap().ticks, 2);
        assert!(p.releasing(4));
        assert_eq!(p.arm_weight(10, 1.), Some((29, 0.5)));
        p.equip(Some(3), 16, 29, None).unwrap();
        assert_eq!(p.arm_weight(16, 1.), Some((29, 0.)));
    }

    #[test]
    fn resumed_draw_release_and_use_match_uninterrupted_samples_in_both_views() {
        for (age, release, using) in [
            (0u64, None, None),
            (3, None, None),
            (4, Some(2), None),
            (20, Some(11), None),
            (20, None, Some(3)),
        ] {
            let mut reference = load();
            let mut p = load();
            if let Some(start) = release {
                assert!(reference.releasing(age - start));
            }
            if let Some(start) = using {
                assert!(reference.use_held(4, age - start));
            }
            p.resume(
                None,
                (age < 9).then_some(age as u32),
                release.map(|n| n as u32),
                using.map(|n| (4, n as u32)),
            )
            .unwrap();
            for tick in 0..=13 {
                for alpha in [0., 0.5, 1.] {
                    let fraction = if tick == 0 { 1. } else { alpha };
                    assert_eq!(
                        p.arm_weight(tick, alpha),
                        reference.arm_weight(age + tick, fraction)
                    );
                    for first in [false, true] {
                        let time = p.sample(tick, alpha, first).unwrap().unwrap();
                        let expected = reference
                            .sample(age + tick, fraction, first)
                            .unwrap()
                            .unwrap();
                        assert_eq!((time.id, time.ticks), (expected.id, expected.ticks));
                        if time.ticks != 0 {
                            assert_eq!(time.alpha, expected.alpha);
                        }
                    }
                }
            }
            if let Some(n) = release {
                assert!(p.releasing(RELEASE_TICKS - n - 1));
                assert!(!p.releasing(RELEASE_TICKS - n));
                assert!(!p.use_held(4, 12));
            }
        }
    }

    #[test]
    fn resumed_draw_allows_sprint_on_the_original_boundary() {
        let role = OverlayRole::Action {
            hands: None,
            base: HandBase::Idle,
        };
        let mut p = PoseLayer::new(vec![role; 3], vec![48, 18, 18]).unwrap();
        p.equip(Some(0), 0, 29, Some([1, 2])).unwrap();
        p.resume(None, Some(46), None, None).unwrap();
        let sprint = Player::spawn([0.; 3]).motion_state(PlayerInput {
            sprint: true,
            wish_direction: [1., 0.],
            ..Default::default()
        });
        for (tick, id, ticks) in [(0, 0, 46), (1, 0, 47), (2, 1, 0)] {
            p.resolve(&sprint, tick).unwrap();
            let time = p.sample(tick, 1., true).unwrap().unwrap();
            assert_eq!((time.id, time.ticks), (id, ticks));
        }
        let idle = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        p.resolve(&idle, 3).unwrap();
        let stop = p.sample(3, 1., true).unwrap().unwrap();
        assert_eq!((stop.id, stop.ticks), (2, 17));
    }

    fn sprint_layer() -> PoseLayer {
        let role = OverlayRole::Action {
            hands: None,
            base: HandBase::Idle,
        };
        let mut p = PoseLayer::new(vec![role; 3], vec![48, 18, 18]).unwrap();
        p.equip(Some(0), 0, 29, Some([1, 2])).unwrap();
        p
    }

    #[test]
    fn resumed_sprint_keeps_both_directions_and_their_reversal_time() {
        let sprint = Player::spawn([0.; 3]).motion_state(PlayerInput {
            sprint: true,
            wish_direction: [1., 0.],
            ..Default::default()
        });
        let idle = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        let mut errors = Vec::new();
        for stop_at in [None, Some(52)] {
            for next in [sprint, idle] {
                let mut live = sprint_layer();
                for tick in 1..=54 {
                    let motion = if stop_at.is_some_and(|t| tick >= t) {
                        &idle
                    } else {
                        &sprint
                    };
                    live.resolve(motion, tick).unwrap();
                }
                let mut loaded = sprint_layer();
                loaded.resume(None, None, None, None).unwrap();
                let phase = live.held_phase(54, 7).unwrap();
                loaded.resume_held_phase(&phase).unwrap();
                assert_eq!(loaded.held_phase(0, 7), Some(phase));
                let mut invalid = phase;
                invalid.sprint.as_mut().unwrap().age = 19;
                let mut wrong = sprint_layer();
                wrong.resume(None, None, None, None).unwrap();
                assert!(wrong.resume_held_phase(&invalid).is_err());
                let mut drawing = sprint_layer();
                drawing.resume(None, Some(3), None, None).unwrap();
                assert!(drawing.resume_held_phase(&phase).is_err());
                for i in 1..=24 {
                    let state = if i < 10 {
                        &next
                    } else if next.sprinting {
                        &idle
                    } else {
                        &sprint
                    };
                    live.resolve(state, 54 + i).unwrap();
                    loaded.resolve(state, i).unwrap();
                    for first in [false, true] {
                        let time = |p: &PoseLayer, tick| {
                            let s = p.sample(tick, 1., first).unwrap().unwrap();
                            (s.id, s.ticks)
                        };
                        let uninterrupted = time(&live, 54 + i);
                        if i == 1 && stop_at.is_none() {
                            assert_eq!(
                                uninterrupted,
                                if next.sprinting { (1, 7) } else { (2, 11) }
                            );
                        }
                        if time(&loaded, i) != uninterrupted {
                            errors.push((
                                stop_at,
                                next.sprinting,
                                first,
                                time(&loaded, i),
                                uninterrupted,
                            ));
                        }
                    }
                }
            }
        }
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn restored_stride_expires_on_its_original_tick_even_without_a_sprint_pair() {
        let moving = Player::spawn([0.; 3]).motion_state(PlayerInput {
            sprint: true,
            wish_direction: [0.6, -0.8],
            ..Default::default()
        });
        let paused = MotionState {
            requested_moving: false,
            ..moving
        };
        for age in 0..=4 {
            let mut live = load();
            let wish = [0.6, -0.8];
            live.hand_motion(moving, wish, 12);
            for t in 1..=age {
                live.hand_motion(paused, [0.; 2], 12 + t);
            }
            let mut loaded = load();
            loaded.resume(None, None, None, None).unwrap();
            let phase = live.held_phase(12 + age, 7);
            assert_eq!(phase.is_some(), age < 3);
            if let Some(p) = phase {
                assert!(p.sprint.is_none());
                assert_eq!(p.stride.unwrap().age as u64, age);
                loaded.resume_held_phase(&p).unwrap();
            }
            for t in 1..=5 {
                let (a, d) = live.hand_motion(paused, [0.; 2], 12 + age + t);
                let (b, e) = loaded.hand_motion(paused, [0.; 2], t);
                assert_eq!((a.requested_moving, d), (b.requested_moving, e));
                assert_eq!(b.requested_moving, t + age <= 3);
            }
            loaded.hand_motion(moving, wish, 8);
            loaded.hand_motion(
                MotionState {
                    sprinting: false,
                    ..paused
                },
                [0.; 2],
                9,
            );
            assert!(loaded.held_phase(9, 7).is_none());
        }
    }

    #[test]
    fn cancelling_holster_preserves_original_age_and_restores_arm_weight() {
        for end in [15, 54] {
            let mut live = sprint_layer();
            assert!(live.releasing(end - 12));
            assert!(live.arm_weight(end - 1, 1.).unwrap().1 < 0.1);
            live.cancel_release();
            let mut restored = sprint_layer();
            restored
                .resume(None, (end < 48).then_some(end as u32), None, None)
                .unwrap();
            for offset in 0..=6 {
                for first in [false, true] {
                    assert_eq!(
                        live.sample(end + offset, 1., first).unwrap(),
                        restored.sample(offset, 1., first).unwrap()
                    );
                }
                assert_eq!(
                    live.arm_weight(end + offset, 1.),
                    restored.arm_weight(offset, 1.)
                );
                assert_eq!(live.arm_weight(end + offset, 1.).unwrap().1, 1.);
            }
        }
    }

    #[test]
    fn free_hands_keep_only_the_committed_loop_until_the_next_stop() {
        let mut p = layer();
        let mut owner = p.held.take().unwrap();
        p.resume(owner.active_slot(), None, None, None).unwrap();
        assert_eq!(p.sample(0, 1., false).unwrap(), None);
        assert_eq!(owner.select(1), None);
        let state = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        assert_eq!(owner.resolve(&state), Some(Change::Start(1)));
        p.resume(owner.active_slot(), None, None, None).unwrap();
        assert_eq!(owner.resolve(&state), None);
        assert!(!p.play_action(3, 1).unwrap());
        for first in [false, true] {
            assert_eq!(p.sample(30, 1., first).unwrap().unwrap().id, 1);
        }
        p.observe(
            native_engine::simulation::GestureEvent {
                reset: false,
                change: owner.select(1),
                busy: owner.busy(),
            },
            true,
            31,
        )
        .unwrap();
        assert_eq!(p.sample(31, 1., false).unwrap(), None);
        assert!(p.play_action(3, 32).unwrap());
        assert!(p.resume(Some(0), None, None, None).is_err());
    }
}
