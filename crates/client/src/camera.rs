//! Presentation between fixed simulation snapshots. Never feeds positions back
//! into physics or predicts a position beyond the most recent collision result.
use glam::Vec3;

pub struct CameraMotion {
    previous: Vec3,
    current: Vec3,
}

impl CameraMotion {
    pub fn new(position: [f32; 3]) -> Self {
        Self {
            previous: Vec3::from_array(position),
            current: Vec3::from_array(position),
        }
    }
    pub fn record_tick(&mut self, position: [f32; 3]) {
        self.previous = self.current;
        self.current = Vec3::from_array(position);
    }
    pub fn sample(&self, alpha: f64) -> Vec3 {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0., 1.) as f32
        } else {
            1.
        };
        self.previous.lerp(self.current, alpha)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_at_144_and_240_hz_has_no_fixed_tick_plateaus() {
        for hz in [144, 240] {
            let mut motion = CameraMotion::new([0.; 3]);
            let mut ticks = 0;
            let mut previous = 0.;
            let step = 1. / 60.;
            for frame in 1..=hz {
                let time = frame as f64 / hz as f64;
                let due = (time / step + 1e-10).floor() as u32;
                while ticks < due {
                    ticks += 1;
                    motion.record_tick([ticks as f32 * 7. / 60., 0., 0.]);
                }
                let sample = motion.sample((time - ticks as f64 * step) / step).x;
                let expected = (7. * (time - step)).max(0.) as f32;
                assert!(
                    (sample - expected).abs() < 0.00001,
                    "{hz}Hz frame {frame}: {sample} vs {expected}"
                );
                if time > step + 1. / hz as f64 {
                    assert!(
                        (sample - previous - 7. / hz as f32).abs() < 0.00001,
                        "A rendered frame stalled or jumped at {hz}Hz"
                    );
                }
                previous = sample;
            }
            assert_eq!(
                ticks, 60,
                "render frequency must not change simulation speed"
            );
        }
    }

    #[test]
    fn presentation_stops_at_collision_result_and_never_extrapolates() {
        let mut motion = CameraMotion::new([0., 5., 0.]);
        motion.record_tick([0.1, 5., 0.]);
        for alpha in [-1., 0., 0.5, 1., 2., f64::NAN] {
            let p = motion.sample(alpha);
            assert!((0. ..=0.1).contains(&p.x));
            assert_eq!(p.y, 5.);
        }
        motion.record_tick([0.1, 5., 0.]);
        assert_eq!(motion.sample(0.5), Vec3::new(0.1, 5., 0.));
    }
}
