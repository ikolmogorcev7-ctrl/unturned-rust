//! Camera angles in radians and the signed hundredths of a degree in Command.
use super::TurnInput;
use std::f64::consts::{PI, TAU};

impl TurnInput {
    /// Quantize a view for one command. Stance limits belong to pitch_limits.
    /// Keep the continuous camera angles separately from this rounded sample.
    pub fn wire_angles(yaw: f32, pitch: f32) -> Option<[i16; 2]> {
        if !yaw.is_finite() || !pitch.is_finite() || pitch.abs() > std::f32::consts::FRAC_PI_2 {
            return None;
        }

        // Keep both signed f32 endpoints. Beyond them, recover the direction
        // without accumulating the error of one rounded f32 turn per revolution.
        let angle = if yaw.abs() <= std::f32::consts::PI {
            f64::from(yaw)
        } else {
            let (sin, cos) = f64::from(yaw).sin_cos();
            sin.atan2(cos)
        };
        let hundredths = |radians: f64| (radians.to_degrees() * 100.).round() as i16;
        Some([hundredths(angle), hundredths(f64::from(pitch))])
    }

    /// Lift a confirmed direction to the nearest revolution of the current yaw.
    /// At exactly half a turn, keep the sign of target minus current.
    /// This does not reapply any mouse input pending since the command.
    pub fn nearest_yaw(current: f32, wire: i16) -> Option<f32> {
        if !current.is_finite() || wire.unsigned_abs() > 18_000 {
            return None;
        }

        let current = f64::from(current);
        let target = (f64::from(wire) / 100.).to_radians();
        let mut delta = (target - current) % TAU;
        if delta.abs() > PI {
            delta -= TAU.copysign(delta);
        }
        Some((current + delta) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::TurnInput;
    use crate::simulation::Command;
    use std::f32::consts::{FRAC_PI_2, PI};

    #[test]
    fn every_command_angle_round_trips_including_both_endpoints() {
        for yaw in -18_000_i16..=18_000 {
            // This visits every legal pitch as well, including both poles.
            let pitch = yaw / 2;
            let command = Command {
                yaw,
                pitch,
                ..Command::default()
            };
            assert!(command.valid());
            // Use the scaling in Command::decode before any stance limits.
            let decode = |v| (f32::from(v) * 0.01).to_radians();
            let angles = [yaw, pitch];
            let [y, p] = angles.map(decode);
            assert_eq!(TurnInput::wire_angles(y, p), Some(angles));

            let nearest = TurnInput::nearest_yaw(0., yaw).unwrap();
            assert_eq!(TurnInput::wire_angles(nearest, p), Some(angles));
            let exact = f64::from(yaw) * std::f64::consts::PI / 18_000.;
            assert!((f64::from(nearest) - exact).abs() <= 1.2e-7);
        }
    }

    #[test]
    fn signed_endpoints_half_turn_ties_and_neighbors() {
        for sign in [-1_i16, 1] {
            let side = f32::from(sign);
            let edge = sign * 18_000;
            assert_eq!(TurnInput::nearest_yaw(0., edge), Some(side * PI));
            assert_eq!(
                TurnInput::wire_angles(side * PI, side * FRAC_PI_2),
                Some([edge, sign * 9000])
            );
            assert_eq!(
                TurnInput::wire_angles(side * PI.next_down(), 0.),
                Some([edge, 0])
            );
            assert_eq!(
                TurnInput::wire_angles(side * PI.next_up(), 0.),
                Some([-edge, 0])
            );
            assert_eq!(TurnInput::nearest_yaw(side * PI, -edge), Some(side * PI));
        }
    }

    #[test]
    fn crossing_the_seam_in_both_directions_preserves_nearby_revolutions() {
        for sign in [-1_i16, 1] {
            let side = f32::from(sign);
            for (degrees, expected) in [(179., 17_900), (181., -17_900), (541., -17_900)] {
                let yaw = (side * degrees).to_radians();
                assert_eq!(TurnInput::wire_angles(yaw, 0.), Some([sign * expected, 0]));
            }
            for (from, wire, to) in [
                (179., -17_900, 181.),
                (181., 17_900, 179.),
                (539., -17_900, 541.),
                (541., -17_900, 541.),
                (541., 17_900, 539.),
                (1259.98, -17_999, 1260.01),
                (1260.01, 17_998, 1259.98),
            ] {
                let current = (side * from).to_radians();
                let actual = TurnInput::nearest_yaw(current, sign * wire).unwrap();
                let degrees = f64::from(actual).to_degrees();
                assert!(
                    (degrees - f64::from(side) * to).abs() < 0.00006,
                    "{degrees}"
                );
            }
        }
    }

    #[test]
    fn direction_agrees_on_both_sides_of_rounding_boundaries_after_many_turns() {
        // Exact f32 inputs. Reducing these by f32::TAU gives 0 and 47 instead.
        for (bits, degrees, expected) in [
            (0x40c9_1092, 0.005009716, 1),
            (0x449d_14a7, 0.476947617, 48),
        ] {
            for sign in [-1_i16, 1] {
                let yaw = f32::from(sign) * f32::from_bits(bits);
                let view = TurnInput::looking(yaw, 0.).direction;
                let measured = f64::from(view.x).atan2(-f64::from(view.z)).to_degrees();
                assert!((measured - f64::from(sign) * degrees).abs() < 1e-6);
                assert_eq!(TurnInput::wire_angles(yaw, 0.), Some([sign * expected, 0]));
            }
        }
    }

    #[test]
    fn fractional_motion_is_visible_even_when_commands_match() {
        let pitch = (-13.003_f32).to_radians();
        let a = TurnInput::looking(30.001_f32.to_radians(), pitch);
        let b = TurnInput::looking(30.004_f32.to_radians(), pitch);
        for view in [a, b] {
            assert_eq!(
                TurnInput::wire_angles(view.yaw, view.pitch),
                Some([3000, -1300])
            );
        }
        assert!(a.direction.distance(b.direction) > 0.00005);
        assert!(b.yaw > TurnInput::nearest_yaw(b.yaw, 3000).unwrap());
        for sign in [-1_i16, 1] {
            let yaw = f32::from(sign) * 30.006_f32.to_radians();
            assert_eq!(
                TurnInput::wire_angles(yaw, -yaw),
                Some([sign * 3001, -sign * 3001])
            );
        }
    }

    #[test]
    fn invalid_inputs_are_rejected_before_rounding_or_narrowing() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(TurnInput::wire_angles(bad, 0.), None);
            assert_eq!(TurnInput::wire_angles(0., bad), None);
            assert_eq!(TurnInput::nearest_yaw(bad, 0), None);
        }
        for pitch in [FRAC_PI_2.next_up(), -FRAC_PI_2.next_up()] {
            assert_eq!(TurnInput::wire_angles(0., pitch), None);
        }
        for wire in [i16::MIN, -18_001, 18_001, i16::MAX] {
            assert_eq!(TurnInput::nearest_yaw(0., wire), None);
        }
    }

    #[test]
    fn large_finite_yaw_is_bounded_but_cannot_recover_lost_precision() {
        let step = (2048_f32.next_up() - 2048.).to_degrees();
        assert!(step > 0.01);
        for yaw in [f32::MIN, f32::MAX] {
            let [wire, _] = TurnInput::wire_angles(yaw, 0.).unwrap();
            assert!(wire.unsigned_abs() <= 18_000);
            assert_eq!(TurnInput::nearest_yaw(yaw, 0), Some(yaw));
        }
    }
}
