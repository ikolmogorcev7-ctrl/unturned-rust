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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Args, KeyCode};
    use clap::Parser;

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
