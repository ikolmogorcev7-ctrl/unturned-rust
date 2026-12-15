//! Moving fixtures for the real on-foot Follow camera, in metres and seconds.
use super::{Aabb, Follow, Frame, PlayerStance, Start, Vec3, View};

const RATES: [usize; 3] = [30, 60, 144];

fn frame(hz: usize, feet: Vec3, stance: PlayerStance) -> Frame<'static> {
    Frame {
        feet,
        eye: feet + Vec3::Y * stance.eye_height(),
        yaw: 0.,
        pitch: 0.,
        stance,
        dt: 1. / hz as f32,
        obstacles: &[],
        triangles: None,
        terrain: None,
    }
}

// Minimum Euclidean clearance from the returned eye to a closed solid.
// The caller supplies the first-person eye when the third-person body is hidden.
fn clearance(v: View, solid: &Aabb) -> f32 {
    let point = v
        .eye
        .clamp(Vec3::from_array(solid.min), Vec3::from_array(solid.max));
    let distance = v.eye.distance(point);
    let radius = if v.show_body { 0.39 } else { 0.25 };
    assert!(distance >= radius - 1e-5, "gap {distance}, {v:?}");
    distance
}

#[test]
fn small_oscillations_at_the_body_limit_do_not_toggle_the_view_repeatedly() {
    let wall = [Aabb {
        min: [-4., 0., 0.],
        max: [4., 3., 0.01],
    }];
    let mut changes = [0; 3];
    for (count, hz) in changes.iter_mut().zip(RATES) {
        let mut camera = Follow::new(Start::Right);
        // Cancel the right shoulder's -5 degrees. At zero pitch the unit
        // direction is (4,1,6)/sqrt(53). Place the feet for a known length
        // after sphere contact and the client's 2 mm pull-in along the ray.
        let mut at = |length: f32| {
            let z = -(0.39 + (length + 0.002) * 6. / 53_f32.sqrt());
            let feet = Vec3::Z * z;
            let v = camera.update(Frame {
                yaw: 5_f32.to_radians(),
                obstacles: &wall,
                ..frame(hz, feet, PlayerStance::Stand)
            });
            assert!(v.constrained && v.shoulder == 1.);
            assert!((camera.distance - length).abs() < 1e-5);
            clearance(v, &wall[0]);
            if !v.show_body {
                assert_eq!(v.eye, feet + Vec3::Y * 1.75);
                assert_eq!(v.distance, 0.);
            }
            v.show_body
        };
        let mut visible = at(0.63);
        assert!(visible);
        // Four complete cycles over two seconds at every frame rate.
        for i in 1..=2 * hz {
            let phase = std::f32::consts::TAU * 2. * i as f32 / hz as f32;
            let length = 0.62 + 0.01 * phase.cos();
            let next = at(length);
            if length < 0.61999 {
                assert!(!next, "delayed pull-in at {length}");
            }
            *count += usize::from(next != visible);
            visible = next;
        }
        assert!(at(0.66), "room to return while still near the wall");
        eprintln!("oscillation hz={hz} switches={count}");
    }
    assert_eq!(
        changes, [1; 3],
        "only the first inward crossing may hide the body"
    );
}
