//! Prediction sees a jump on turn 45 that never reaches the host.
//! The existing fragmented route decides when the first correction arrives.
use super::*;
use native_engine::simulation::Snapshot;
use native_host::network::Prediction;
const LOST: u64 = 45;
const RETRY: u64 = 80;

pub(super) struct Track {
    prediction: Prediction,
    correction: Option<(u64, [f32; 3])>,
    last_diff: Option<[f32; 3]>,
    gap_seen: bool,
    next_jump: bool,
    trace: bool,
}

impl Track {
    pub(super) fn new(c: &Connection, m: &Mirror, trace: bool) -> Self {
        Self {
            prediction: Prediction::new(c, m, None).unwrap(),
            correction: None,
            last_diff: None,
            gap_seen: false,
            next_jump: false,
            trace,
        }
    }

    pub(super) fn send(&mut self, c: &Connection, tick: u64, cmd: &mut Command) -> bool {
        if (75..=120).contains(&tick) {
            cmd.axes = [0, 1000];
            cmd.sprint = true;
            cmd.yaw = 9000;
        }
        cmd.jump = matches!(tick, LOST | RETRY);
        let sent = c.play(tick, *cmd).unwrap();
        assert!(self.prediction.record(c, sent).unwrap());
        if cmd.jump {
            assert!(!self.prediction.record(c, sent).unwrap());
        }
        tick != LOST
    }

    pub(super) fn advance(&mut self, c: &Connection, m: &Mirror, now: u64, host: &Snapshot) {
        let result = self.prediction.update(c, m, now).unwrap();
        assert_eq!(result.installed, m.local().unwrap().tick);
        assert!(!result.waiting);
        assert_eq!((result.through, result.displayed), (now, now));
        let p = self.prediction.shown(c).unwrap();
        assert_eq!(p.tick(), host.tick);
        if self.trace && (30..=130).contains(&now) {
            // One short numeric trace for review with --nocapture. It
            // distinguishes the authority, the latest assembled pose,
            // and the projection on the current simulation turn.
            println!(
                "motion-trace {}",
                json!({
                    "tick":now, "installed":result.installed, "clock":c.host_tick(),
                    "replayed":result.simulated, "correction":result.displacement,
                    "received": m.local().unwrap().player.position,
                    "host":host.position, "predicted":p.player().position,
                })
            );
        }
        if now >= LOST && result.installed < LOST {
            assert_ne!(p.player().position, host.position);
            self.gap_seen = true;
        } else {
            assert_eq!(p.player().position, host.position);
            assert_eq!(p.player().velocity, host.velocity);
            assert_eq!(p.life().vitals(), host.vitals);
            if now == RETRY {
                assert!(host.velocity[1] > 0.);
                self.next_jump = true;
            }
        }
        if result.installed >= LOST && self.correction.is_none() {
            // The new prediction is compared to the last displayed tick,
            // not the later host location on this tick.
            let delta = self.last_diff.unwrap();
            assert!(delta.iter().any(|d| *d != 0.));
            assert_eq!(result.displacement, Some(delta));
            self.correction = Some((now, delta));
        } else {
            assert!(result.displacement.is_none_or(|d| d == [0.; 3]));
        }
        self.last_diff = Some(std::array::from_fn(|i| {
            host.position[i] - p.player().position[i]
        }));
    }

    pub(super) fn finish(mut self, end: u64) -> (u64, [f32; 3]) {
        assert!(self.gap_seen && self.next_jump);
        assert_eq!(self.prediction.pending_ticks().next(), None);
        self.prediction.finish().unwrap();
        let fix = self.correction.unwrap();
        assert!(fix.0 > LOST && fix.0 < RETRY && fix.0 < end);
        fix
    }
}
