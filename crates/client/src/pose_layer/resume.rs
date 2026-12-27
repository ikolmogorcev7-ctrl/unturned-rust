//! Rebase the equipped overlay once. No inventory or input state lives here.
use super::*;

impl PoseLayer {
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
