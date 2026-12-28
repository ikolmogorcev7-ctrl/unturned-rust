//! Deterministic stance traversal for GPU/real-map regression runs. This does
//! not replace keyboard input and is available only through hidden CLI flags.
use native_engine::stance::PlayerStance;

#[derive(Clone, Copy, clap::ValueEnum)]
pub enum StanceProbe {
    Crouch,
    Prone,
}

impl StanceProbe {
    pub fn desired(self, tick: u64, move_ticks: u64) -> PlayerStance {
        if tick < 30 || (120..150).contains(&tick) || tick >= move_ticks.saturating_add(30) {
            PlayerStance::Stand
        } else {
            match self {
                Self::Crouch => PlayerStance::Crouch,
                Self::Prone => PlayerStance::Prone,
            }
        }
    }

    pub fn moving(tick: u64, move_ticks: u64) -> bool {
        (30..move_ticks).contains(&tick)
    }
}

/// Tick is the number of completed steps in this run.
pub(super) fn axis(tick: u64, moving: bool, leg: Option<std::num::NonZeroU64>) -> f32 {
    if !moving {
        0.
    } else if leg.is_some_and(|span| !(tick / span.get()).is_multiple_of(2)) {
        -1.
    } else {
        1.
    }
}

/// Measured motion uses the same local tick boundary as the CPU profile.
/// Counts the actual displacement separately from the input sent to movement.
#[derive(Clone, Copy, Default, serde::Serialize)]
pub(super) struct Travel {
    first_jump_tick: Option<u64>,
    driven_ticks: u64,
    backward_ticks: u64,
    reversals: u64,
    first_reversal_tick: Option<u64>,
    last_reversal_tick: Option<u64>,
    #[serde(skip)]
    previous_backward: Option<bool>,
    sprint_ticks: u64,
    moved_ticks: u64,
    distance_m: f32,
    longest_stop: u64,
    #[serde(skip)]
    stop: u64,
}

impl Travel {
    pub(super) fn record(
        &mut self,
        tick: u64,
        input: native_engine::player::PlayerInput,
        facing: [f32; 2],
        distance: f32,
        jumped: bool,
    ) {
        if jumped && self.first_jump_tick.is_none() {
            self.first_jump_tick = Some(tick);
        }
        if tick <= native_metrics::WARMUP {
            return;
        }
        let driven = input.wish_direction != [0., 0.];
        // Observe the accepted world-space wish against the actual view.
        // Reading the requested leg length here would conceal a wrong input.
        if driven {
            let [x, z] = input.wish_direction;
            let backward = x * facing[0] + z * facing[1] < 0.;
            self.backward_ticks += u64::from(backward);
            if self.previous_backward.replace(backward) == Some(!backward) {
                self.reversals += 1;
                self.first_reversal_tick.get_or_insert(tick);
                self.last_reversal_tick = Some(tick);
            }
        }
        self.driven_ticks += u64::from(driven);
        self.sprint_ticks += u64::from(driven && input.sprint);
        self.distance_m += distance;
        // Less than a millimeter over a tick is stationary for this probe.
        if distance >= 0.001 {
            self.moved_ticks += 1;
            self.stop = 0;
        } else {
            self.stop += 1;
            self.longest_stop = self.longest_stop.max(self.stop);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Args, KeyCode};
    use clap::Parser;

    #[test]
    fn scripted_walk_reverses_without_rest_or_a_change_to_normal_input() {
        let span = std::num::NonZeroU64::new(64);
        for tick in 0..1054 {
            assert_eq!(
                axis(tick, true, span),
                if tick % 128 < 64 { 1. } else { -1. }
            );
            assert_eq!(axis(tick, false, span), 0.);
            assert_eq!(axis(tick, true, None), 1.);
        }
        let base = [
            "client",
            "--frames",
            "1054",
            "--player-smoke",
            "--smoke-move-ticks",
            "1054",
            "--scene",
            "scene",
            "--player-view",
            "first",
            "--character-live",
            "--character-preview",
            "preview",
            "--character-preview-sha256",
            "36777fa1adaaf10b5ea627a9281b54dfed0f067c4e15085c78940b5dbf43b27b",
        ];
        let parse = |extra: &[&str]| Args::try_parse_from(base.iter().chain(extra));
        assert!(parse(&["--smoke-shuttle-ticks", "64"]).is_err());
        assert!(parse(&["--smoke-walk", "--smoke-shuttle-ticks", "0"]).is_err());
        let args = parse(&["--smoke-walk", "--smoke-shuttle-ticks", "64"]).unwrap();
        assert_eq!(args.smoke_shuttle_ticks, span);
    }

    #[test]
    fn accepted_motion_distinguishes_two_routes_with_the_same_length() {
        for (span, turns) in [(64, 16), (32, 32)] {
            let mut travel = Travel::default();
            for tick in 1..=1054 {
                let forward = axis(tick - 1, true, std::num::NonZeroU64::new(span));
                let controls = native_engine::simulation::TurnInput::from_axes(
                    1.24,
                    0.1,
                    [0., forward],
                    false,
                    false,
                );
                travel.record(
                    tick,
                    controls.movement,
                    controls.ladder.view_forward,
                    0.075,
                    false,
                );
            }
            assert_eq!(travel.driven_ticks, 1024);
            assert_eq!(travel.backward_ticks, 512);
            assert_eq!(travel.reversals, turns);
            assert_eq!(travel.first_reversal_tick, Some(span + 1));
            assert_eq!(travel.last_reversal_tick, Some(1025));
        }
    }

    #[test]
    fn scripted_travel_distinguishes_input_motion_and_rest_after_warmup() {
        let mut travel = Travel::default();
        let drive = native_engine::player::PlayerInput {
            wish_direction: [0., -1.],
            sprint: true,
            jump: false,
        };
        let start = native_metrics::WARMUP;
        travel.record(start, drive, [0., -1.], 2., false);
        travel.record(start + 1, drive, [0., -1.], 0.125, true);
        travel.record(start + 2, drive, [0., -1.], 0., false);
        travel.record(start + 3, drive, [0., -1.], 0.0005, false);
        travel.record(start + 4, Default::default(), [0., -1.], 0.25, false);
        travel.record(start + 5, Default::default(), [0., -1.], 0., true);
        assert_eq!(travel.first_jump_tick, Some(start + 1));
        assert_eq!((travel.driven_ticks, travel.sprint_ticks), (3, 3));
        assert_eq!((travel.moved_ticks, travel.longest_stop), (2, 2));
        assert!((travel.distance_m - 0.3755).abs() < 1e-6);
    }

    #[test]
    fn prolonged_traversal_is_not_capped_at_sixty_thousand_ticks() {
        let args = Args::try_parse_from([
            "client",
            "--frames",
            "1100000",
            "--player-smoke",
            "--smoke-move-ticks",
            "1050000",
        ])
        .unwrap();
        assert!(StanceProbe::moving(
            1_000_001,
            args.smoke_move_ticks.unwrap()
        ));
        assert_eq!(
            StanceProbe::Prone.desired(1_000_001, u64::MAX),
            PlayerStance::Prone
        );
    }

    #[test]
    fn smoke_never_accepts_live_stance_or_camera_keys() {
        let mut args = Args::try_parse_from(["client", "--frames", "180"]).unwrap();
        let keys = [
            KeyCode::KeyX,
            KeyCode::KeyZ,
            KeyCode::KeyO,
            KeyCode::Space,
            KeyCode::ArrowLeft,
            KeyCode::ArrowUp,
        ];
        assert!(keys.iter().all(|&key| args.accepts_key(key)));
        assert_eq!(args.scripted_stance(40, 90), None);
        args.player_smoke = true;
        for realtime in [false, true] {
            args.realtime_player_smoke = realtime;
            assert!(keys.iter().all(|&key| !args.accepts_key(key)));
            assert!(args.accepts_key(KeyCode::F3) && args.accepts_key(KeyCode::Escape));
            assert_eq!(args.scripted_stance(40, 90), Some(PlayerStance::Stand));
        }
    }

    #[test]
    fn scripted_click_keeps_the_accepted_stance() {
        let mut args =
            Args::try_parse_from(["client", "--frames", "60", "--player-smoke"]).unwrap();
        args.gesture_menu_smoke = Some(crate::gesture_menu::Probe::Pick);
        assert!(args.scripted_stance(6, 1).is_none());
        assert!(!args.accepts_key(KeyCode::KeyX));
    }

    #[test]
    fn explicit_stance_probes_still_drive_scripted_movement() {
        for (name, expected) in [
            ("crouch", PlayerStance::Crouch),
            ("prone", PlayerStance::Prone),
        ] {
            let args = Args::try_parse_from([
                "client",
                "--frames",
                "180",
                "--player-smoke",
                "--stance-smoke",
                name,
            ])
            .unwrap();
            assert_eq!(args.scripted_stance(29, 90), Some(PlayerStance::Stand));
            assert_eq!(args.scripted_stance(30, 90), Some(expected));
            assert_eq!(args.scripted_stance(120, 90), Some(PlayerStance::Stand));
        }
    }
}
