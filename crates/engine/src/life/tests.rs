use super::*;

fn ticks(l: &mut Life, n: usize, sprint: bool, submerged: bool) {
    for _ in 0..n {
        let input = l.begin_tick(
            PlayerInput {
                sprint,
                ..Default::default()
            },
            Environment {
                breathability: if submerged { -1. } else { 1. },
                ..Default::default()
            },
        );
        l.finish_tick(input.sprint, false, None);
    }
}
#[test]
fn the_input_clock_counts_only_the_steps_between_checkpoints() {
    // A loaded game has a known phase, but its old spawn turn need not
    // be available on this connection. Cover every position in a frame.
    for phase in 0..INPUT_STEP {
        let start = Life {
            phase,
            ..Life::default()
        };
        assert!(start.valid_at(5));
        let mut current = start.clone();
        for elapsed in 1..=25 {
            ticks(&mut current, 1, false, false);
            assert!(current.continues_clock(&start, elapsed));
            assert!(!current.continues_clock(&start, elapsed + 1));
            assert!(!start.continues_clock(&current, elapsed));
            let mut off = current.clone();
            off.phase = (off.phase + 1) % INPUT_STEP;
            assert!(!off.continues_clock(&start, elapsed));

            let mut frozen = current.clone();
            frozen.damage(100, false);
            let death = frozen.clone();
            ticks(&mut frozen, 7, false, false);
            assert_eq!(frozen, death);
            assert!(frozen.continues_clock(&start, elapsed));
            assert!(frozen.continues_clock(&start, elapsed + 7));
            assert!(!frozen.continues_clock(&start, elapsed - 1));
            assert!(frozen.continues_clock(&death, 7));
            assert!(!current.continues_clock(&death, 7));
            if phase == 0 {
                assert!(current.valid_since_spawn(elapsed));
                assert!(frozen.valid_since_spawn(elapsed + 7));
                assert!(!frozen.valid_since_spawn(elapsed - 1));
            }
        }
    }
}

fn until(l: &mut Life, frame: u64) {
    while l.frame < frame {
        ticks(l, 1, false, false);
    }
}
#[test]
fn normal_timing_uses_strict_frame_thresholds_without_skill_bonuses() {
    let mut l = Life::default();
    assert_eq!(l.vitals(), Vitals::default());
    ticks(&mut l, 1300, false, false);
    assert_eq!((l.frame, l.stats.water, l.stats.food), (270, 100, 100));
    ticks(&mut l, 1, false, false);
    assert_eq!(l.stats.water, 99);
    until(&mut l, 300);
    assert_eq!(l.stats.food, 100);
    until(&mut l, 301);
    assert_eq!(l.stats.food, 99);
    until(&mut l, 3010);
    assert_eq!((l.stats.food, l.stats.water, l.stats.health), (90, 89, 100));
}

#[test]
fn empty_stores_share_their_own_consumption_clocks_and_cannot_revive() {
    let mut l = Life::default();
    l.apply(Effect {
        food: -100,
        water: -100,
        immunity: -100,
        ..Default::default()
    });
    until(&mut l, 15);
    assert_eq!(l.stats.health, 100);
    for (frame, hp) in [(16, 99), (21, 98), (26, 97), (32, 96)] {
        until(&mut l, frame);
        assert_eq!(l.stats.health, hp);
    }
    ticks(&mut l, 5000, false, false);
    assert!(!l.alive());
    l.apply(Effect {
        health: 100,
        ..Default::default()
    });
    let i = l.begin_tick(
        PlayerInput {
            wish_direction: [1., 0.],
            sprint: true,
            jump: true,
        },
        Environment::default(),
    );
    assert_eq!(i.wish_direction, [0., 0.]);
    assert!(!i.jump && !i.sprint && !l.alive());
}

#[test]
fn regeneration_uses_both_strict_thresholds_and_stops_while_bleeding() {
    let mut l = Life::default();
    l.apply(Effect {
        health: -10,
        food: -10,
        ..Default::default()
    });
    until(&mut l, 61);
    assert_eq!(l.stats.health, 90);
    l.apply(Effect {
        food: 1,
        water: -10,
        ..Default::default()
    });
    until(&mut l, 62);
    assert_eq!(l.stats.health, 90);
    l.apply(Effect {
        water: 1,
        ..Default::default()
    });
    until(&mut l, 63);
    assert_eq!(l.stats.health, 91);
    until(&mut l, 123);
    assert_eq!(l.stats.health, 91);
    until(&mut l, 124);
    assert_eq!(l.stats.health, 92);
    l.apply(Effect {
        bleeding: Some(true),
        ..Default::default()
    });
    until(&mut l, 190);
    assert_eq!(l.stats.health, 86);
}

#[test]
fn injury_respects_threshold_and_prevents_jump_and_sprint_until_recovery() {
    let mut l = Life::default();
    l.finish_tick(false, false, Some(-22.));
    assert_eq!(l.stats.health, 100);
    l.finish_tick(false, false, Some(-22.6));
    let raw = PlayerInput {
        jump: true,
        sprint: true,
        ..Default::default()
    };
    let i = l.begin_tick(raw, Environment::default());
    assert!(l.stats.broken && l.stats.bleeding && !i.jump && !i.sprint);
    until(&mut l, 10);
    assert_eq!(l.stats.health, 77);
    until(&mut l, 11);
    assert_eq!(l.stats.health, 76);
    until(&mut l, 750);
    assert!(l.stats.broken && l.stats.bleeding);
    until(&mut l, 751);
    assert!(!l.stats.broken && !l.stats.bleeding);
    assert_eq!(l.stats.health, 9);
    until(&mut l, 752);
    assert_eq!(l.stats.health, 10);
    let i = l.begin_tick(raw, Environment::default());
    assert!(i.jump && i.sprint);
}

#[test]
fn stamina_debits_resolved_motion_and_recovers_after_a_delay() {
    let mut l = Life::default();
    ticks(&mut l, 9, true, false);
    assert_eq!(l.stats.stamina, 100);
    ticks(&mut l, 1, true, false);
    assert_eq!(l.stats.stamina, 99);
    l.finish_tick(false, true, None);
    assert_eq!(l.stats.stamina, 89);
    until(&mut l, 34);
    assert_eq!(l.stats.stamina, 89);
    until(&mut l, 35);
    assert_eq!(l.stats.stamina, 90);
    until(&mut l, 37);
    assert_eq!(l.stats.stamina, 91);
    l.apply(Effect {
        stamina: -81,
        ..Default::default()
    });
    let raw = PlayerInput {
        jump: true,
        sprint: true,
        ..Default::default()
    };
    assert!(l.begin_tick(raw, Environment::default()).jump);
    l.finish_tick(false, true, None);
    let i = l.begin_tick(raw, Environment::default());
    assert!(!i.jump && !i.sprint && l.stats.stamina == 0);
}

#[test]
fn breath_and_immunity_are_independent() {
    let mut l = Life::default();
    l.apply(Effect {
        immunity: -50,
        ..Default::default()
    });
    ticks(&mut l, 960, false, true);
    assert_eq!(
        (l.frame, l.stats.oxygen, l.stats.health, l.stats.immunity),
        (200, 0, 100, 50)
    );
    l.apply(Effect {
        immunity: -1,
        ..Default::default()
    });
    ticks(&mut l, 48, false, true);
    assert_eq!((l.stats.immunity, l.stats.health), (48, 100));
    ticks(&mut l, 5, false, true);
    assert_eq!(l.stats.health, 90);
    ticks(&mut l, 5, false, false);
    assert_eq!(l.stats.oxygen, 1);
    l.apply(Effect {
        health: i16::MAX,
        water: i16::MAX,
        food: i16::MIN,
        oxygen: i16::MIN,
        ..Default::default()
    });
    assert_eq!(
        (l.stats.health, l.stats.water, l.stats.food, l.stats.oxygen),
        (100, 100, 0, 0)
    );
}

#[test]
fn wounds_are_per_hit_and_a_repeat_refreshes_timers_without_a_second_snap() {
    let mut l = Life::default();
    l.damage(19, true);
    l.damage(19, true);
    l.damage(20, false);
    assert!(!l.stats.bleeding);
    l.damage(20, true);
    assert!(l.stats.bleeding && !l.stats.broken);
    let mut l = Life::default();
    assert!(l.finish_tick(false, false, Some(-23.)));
    assert_eq!(l.stats.health, 77);
    until(&mut l, 10);
    assert!(!l.finish_tick(false, false, Some(-24.)));
    until(&mut l, 20);
    assert_eq!(l.stats.health, 53);
    until(&mut l, 21);
    assert_eq!(l.stats.health, 52);
    l.apply(Effect {
        bleeding: Some(false),
        ..Default::default()
    });
    until(&mut l, 760);
    assert!(l.stats.broken && !l.stats.bleeding);
    until(&mut l, 761);
    assert!(!l.stats.broken);
}

#[test]
fn sprint_debit_precedes_jump_eligibility() {
    let mut l = Life::default();
    l.apply(Effect {
        stamina: -90,
        ..Default::default()
    });
    ticks(&mut l, 9, true, false);
    let i = l.begin_tick(
        PlayerInput {
            jump: true,
            sprint: true,
            ..Default::default()
        },
        Default::default(),
    );
    assert_eq!(l.vitals().stamina, 9);
    assert!(i.sprint && !i.jump);
}

#[test]
fn measured_controller_landings_trigger_once_without_sound_or_renderer() {
    use crate::Player;
    for (height, injury) in [(0., false), (6., false), (12., true), (23., true)] {
        let mut p = Player::spawn([0., height, 0.]);
        let mut l = Life::default();
        let mut events = 0;
        for tick in 0..100 {
            let cmd = l.begin_tick(
                PlayerInput {
                    jump: tick == 0 && height == 0.,
                    ..Default::default()
                },
                Default::default(),
            );
            p.step(cmd, &[]);
            events += u32::from(l.finish_tick(false, cmd.jump, p.landing_impact()));
        }
        assert!(p.grounded);
        assert_eq!(events, u32::from(injury));
        assert_eq!(l.vitals().bleeding, injury);
        assert_eq!(l.vitals().broken, injury);
        assert_eq!(l.vitals().health < 100, injury);
    }
}

#[test]
fn altitude_delays_oxygen_and_neutral_air_preserves_the_previous_flag() {
    let mut l = Life::default();
    for (n, height, oxygen, warning) in [
        (2, 989., 100, true),
        (3, 989., 99, true),
        (4, 512., 99, true),
        (5, 35., 100, false),
    ] {
        l.frame = n;
        l.simulate(Environment::from_height(height, 0.));
        assert_eq!((l.stats.oxygen, l.stats.asphyxiating), (oxygen, warning));
    }
    l.apply(Effect {
        oxygen: -5,
        ..Default::default()
    });
    for (n, oxygen) in [(6, 95), (7, 95), (8, 96)] {
        l.frame = n;
        l.simulate(Environment::from_height(35., 0.));
        assert_eq!(l.stats.oxygen, oxygen);
    }
    assert_eq!(Environment::from_height(35., 36.), Environment::default());
}

#[test]
fn older_doses_need_time_to_complete_before_a_new_life() {
    let fresh = Life::default();
    let mut previous = Life::default();
    for phase in 0..INPUT_STEP {
        previous.phase = phase;
        for ticks in 0..=50_u64 {
            let previous_samples = (u64::from(phase) + 5 * ticks) / 24;
            for doses in [previous_samples, previous_samples + 1] {
                assert_eq!(
                    fresh.vision_since_spawn(Some(&previous), ticks, doses, None),
                    doses == previous_samples,
                );
            }
        }
    }
    previous.damage(100, false);
    for ticks in 0..=222_u64 {
        let possible = (5 * ticks / 24).saturating_sub(1);
        assert!(fresh.vision_since_spawn(Some(&previous), ticks, possible, None));
        assert!(!fresh.vision_since_spawn(Some(&previous), ticks, possible + 1, None));
    }
    assert!(fresh.vision_since_spawn(Some(&previous), 222, 1, None));
    assert!(fresh.vision_since_spawn(None, 0, 1, None));
    assert!(!fresh.vision_since_spawn(None, 0, 2, None));
}

#[test]
fn one_known_dose_matches_the_countdown_across_a_skipped_interval() {
    // Include a restored timer due on the first new sample. Compare the
    // constant-time check with actual one-frame updates at every position.
    for old_amount in [0, 1, 3, 7, 255] {
        for age in [0, 6, 12, 13, 26] {
            let mut old = Life::default();
            old.dose(old_amount, 0);
            old.frame = age;
            for amount in [1, 2, 7, 255] {
                for delay in 1..=28 {
                    let mut current = old.clone();
                    for t in 1..=56 {
                        current.frame += 1;
                        current.advance_exposure(Environment::default());
                        if t == delay {
                            current.dose(amount, 0);
                        }
                        if t >= delay {
                            assert!(current.matches_one_dose(&old, amount, age + 1));
                        }
                    }
                }
            }
        }
    }
}
