//! Moving fixtures for the real on-foot Follow camera, in metres and seconds.
use super::{
    Aabb, Follow, Frame, HeightField, KeyCode, PlayerStance, Start, StaticTriangleScene, Vec3, View,
};

mod near_plane;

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

        // Bracket both crossings to 0.1 mm outside the counted interval.
        // A steady position in the band must not bring the body back on a timer.
        assert!(at(0.6201));
        assert!(!at(0.6199));
        for _ in 0..hz {
            assert!(!at(0.6499));
        }
        assert!(at(0.6501));
        assert!(at(0.6201));
    }
    assert_eq!(
        changes, [1; 3],
        "only the first inward crossing may hide the body"
    );
}

fn check_return(view: View, side: f32) {
    assert!(view.show_body && !view.constrained, "{view:?}");
    assert!((view.distance - 2.).abs() < 0.001, "{view:?}");
    assert!((view.shoulder - side).abs() < 1e-5, "{view:?}");
}

#[test]
fn thin_triangle_wall_limits_the_eye_through_the_seam_and_releases_at_the_edge() {
    // A finite sheet at z=0. The closest point can be on a face or a vertical edge.
    let a = [-2., 0., 0.];
    let b = [2., 0., 0.];
    let c = [2., 3., 0.];
    let d = [-2., 3., 0.];
    let wall = StaticTriangleScene::new(vec![[a, b, c], [a, c, d]]).unwrap();
    let sheet = Aabb { min: a, max: c };
    for hz in RATES {
        let mut camera = Follow::new(Start::Right);
        let mut min_gap = f32::INFINITY;
        let mut previous = 2.;
        let mut recovering = false;
        for i in 0..=4 * hz {
            let x = -5. + 2.5 * i as f32 / hz as f32;
            let v = camera.update(Frame {
                yaw: 5_f32.to_radians(),
                triangles: Some(&wall),
                ..frame(hz, Vec3::new(x, 0., -1.24), PlayerStance::Stand)
            });
            assert!(v.show_body && v.shoulder == 1.);
            min_gap = min_gap.min(clearance(v, &sheet));
            if x.abs() <= 1. {
                // Same distance on either side of the triangle diagonal.
                let length = (1.24 - 0.39) * 53_f32.sqrt() / 6. - 0.002;
                assert!(v.constrained && v.eye.z < -0.39);
                assert!((v.distance - length).abs() < 1e-5);
            }
            if x > 1. {
                assert!(v.distance >= previous - 1e-5);
                recovering |= !v.constrained && v.distance > previous && v.distance < 1.99;
            }
            if i == 4 * hz {
                check_return(v, 1.);
            }
            previous = v.distance;
        }
        assert!(recovering && min_gap < 0.393);
        eprintln!("sheet hz={hz} gap={min_gap:.6} end={previous:.6}");
    }
}

#[test]
fn turning_in_an_inside_corner_changes_limiting_wall_while_switching_shoulders() {
    let walls = [
        Aabb {
            min: [-6., 0., 0.],
            max: [0.02, 3., 0.02],
        },
        Aabb {
            min: [0., 0., -6.],
            max: [0.02, 3., 0.02],
        },
    ];
    for hz in RATES {
        let mut camera = Follow::new(Start::Right);
        let mut gaps = [f32::INFINITY; 2];
        for i in 0..=5 * hz {
            let t = i as f32 / hz as f32;
            // Approach along the first wall, round a quarter circle, follow
            // the second wall and finally move out into open space.
            let turn = (t - 1.).clamp(0., 1.) * std::f32::consts::FRAC_PI_2;
            let x = -1.6 + 0.5 * turn.sin() - 2. * (1. - t).max(0.) - 2.5 * (t - 3.).clamp(0., 1.);
            let z = -1.6 + 0.5 * turn.cos() - 2. * (t - 2.).clamp(0., 1.);
            if i == hz {
                camera.press(KeyCode::KeyQ);
            }
            let v = camera.update(Frame {
                yaw: -turn,
                obstacles: &walls,
                ..frame(hz, Vec3::new(x, 0., z), PlayerStance::Stand)
            });
            assert!(
                v.show_body && v.eye.x < -0.39 && v.eye.z < -0.39,
                "{hz} {i} {v:?}"
            );
            for (gap, wall) in gaps.iter_mut().zip(&walls) {
                *gap = gap.min(clearance(v, wall));
            }
            let expected = if i < hz {
                1.
            } else {
                -1. + 2. * (1. - 8. / hz as f64).powi((i - hz + 1) as i32)
            };
            assert!((f64::from(v.shoulder) - expected).abs() < 2e-6);
            if i == 0 {
                assert!(v.constrained && v.eye.z > -0.393);
            }
            if i == 3 * hz {
                assert!(v.constrained && v.eye.x > -0.393);
            }
            if i == 5 * hz {
                check_return(v, -1.);
                eprintln!("corner hz={hz} gaps={gaps:.6?} end={:.6}", v.distance);
            }
        }
    }
}

#[test]
fn automatic_fallback_keeps_the_requested_shoulder_and_respects_manual_first_person() {
    let wall = [Aabb {
        min: [-5., 0., 0.],
        max: [5., 3., 0.01],
    }];
    for hz in RATES {
        let mut camera = Follow::new(Start::Right);
        // Hiding the body due to the wall must still allow Q to select left.
        for i in 0..hz {
            if i == 1 {
                camera.press(KeyCode::KeyQ);
            }
            let feet = Vec3::new(i as f32 / hz as f32, 0., -0.60);
            let v = camera.update(Frame {
                obstacles: &wall,
                ..frame(hz, feet, PlayerStance::Stand)
            });
            assert!(!v.show_body && v.constrained && v.distance == 0.);
            clearance(v, &wall[0]);
        }
        camera.press(KeyCode::KeyH);
        camera.press(KeyCode::KeyE);
        for i in 1..=hz {
            let feet = Vec3::new(1., 0., -0.60 - 3. * i as f32 / hz as f32);
            let v = camera.update(Frame {
                obstacles: &wall,
                ..frame(hz, feet, PlayerStance::Stand)
            });
            assert!(!v.show_body && !v.constrained && v.shoulder < -0.99);
            assert_eq!(v.eye, feet + Vec3::Y * 1.75);
        }
        camera.press(KeyCode::KeyH);
        let mut returns = 0;
        let mut shown = false;
        for i in 1..=hz {
            let v = camera.update(frame(hz, Vec3::Z * -3.60, PlayerStance::Stand));
            returns += usize::from(v.show_body != shown);
            shown = v.show_body;
            if i == hz {
                check_return(v, -1.);
            }
        }
        assert_eq!(returns, 1);
    }
}

#[test]
fn low_stances_travel_under_a_thin_roof_then_return_to_standing() {
    for hz in RATES {
        for (stance, roof) in [(PlayerStance::Crouch, 1.30), (PlayerStance::Prone, 0.90)] {
            let solids = [
                Aabb {
                    min: [-2., roof, -3.],
                    max: [2., roof + 0.01, 3.],
                },
                Aabb {
                    min: [-8., -0.1, -3.],
                    max: [8., 0., 3.],
                },
            ];
            let mut camera = Follow::new(Start::Right);
            let mut min_gap = f32::INFINITY;
            let mut hidden = 0;
            let mut changes = 0;
            let mut visible = true;
            for i in 0..=5 * hz {
                // Shrink at the entrance. Initially the old pivot is above the
                // thin roof. Rise again only after both feet and camera clear it.
                let x = -2. + 1.5 * i as f32 / hz as f32;
                let pose = if x < 2.5 { stance } else { PlayerStance::Stand };
                let feet = Vec3::X * x;
                let (eye, _) = crate::camera::eye_position(feet, pose.eye_height(), &solids, None);
                let v = camera.update(Frame {
                    eye,
                    obstacles: &solids,
                    ..frame(hz, feet, pose)
                });
                clearance(v, &solids[1]);
                let gap = clearance(v, &solids[0]);
                if v.show_body {
                    min_gap = min_gap.min(gap);
                } else {
                    assert!(v.constrained && v.eye == eye);
                    hidden += 1;
                }
                changes += usize::from(v.show_body != visible);
                visible = v.show_body;
                if x <= 1. {
                    assert!(v.eye.y < roof, "crossed roof at {x} {v:?}");
                }
                if i == hz {
                    assert!(v.show_body && v.constrained && v.distance < 1.);
                }
                if i == 5 * hz {
                    check_return(v, 1.);
                    eprintln!(
                        "roof {stance:?} hz={hz} gap={min_gap:.6} hidden={hidden} switches={changes} end={:.6}",
                        v.distance
                    );
                }
            }
            assert!(hidden > 0 && min_gap < 0.393);
            assert_eq!(changes, 2);
        }
    }
}

#[test]
fn uphill_path_and_pitch_sweep_keep_perpendicular_clearance_on_a_slope() {
    // All triangles share y=z/2. Keep the rounded sole tangent to that plane.
    let heights = (0..17).flat_map(|z| [0.25 * z as f32 - 2.; 17]).collect();
    let terrain = HeightField::new([-4., -4.], 0.5, [17, 17], heights).unwrap();
    let normal_scale = 1.25_f32.sqrt();
    for hz in RATES {
        let mut camera = Follow::new(Start::Left);
        let mut min_gap = f32::INFINITY;
        for i in 0..=4 * hz {
            let t = i as f32 / hz as f32;
            let z = -1. + 0.5 * t;
            let feet = Vec3::new(t - 2., 0.5 * z + 0.4 * (normal_scale - 1.), z);
            let pitch = 0.95 * t.min(1.).min((3. - t).max(0.));
            let v = camera.update(Frame {
                yaw: -5_f32.to_radians(),
                pitch,
                terrain: Some(&terrain),
                ..frame(hz, feet, PlayerStance::Stand)
            });
            assert!(v.show_body && v.shoulder == -1.);
            let gap = (v.eye.y - 0.5 * v.eye.z) / normal_scale;
            assert!(gap >= 0.39 - 1e-5, "{hz} {i} {gap}");
            min_gap = min_gap.min(gap);
            if (hz..=2 * hz).contains(&i) {
                assert!(v.constrained && gap < 0.393);
            }
            if i == 4 * hz {
                check_return(v, -1.);
                eprintln!("slope hz={hz} gap={min_gap:.6} end={:.6}", v.distance);
            }
        }
    }
}
