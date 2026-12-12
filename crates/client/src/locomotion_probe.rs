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
        if tick < 30 || (120..150).contains(&tick) || tick >= move_ticks + 30 {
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
