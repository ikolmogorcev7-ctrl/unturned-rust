use super::*;
use crate::session_save::tests::bad_climb;

#[test]
fn restored_capsule_must_fit_the_scene_before_publication() {
    let mut profile: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    profile["geometry"]["box_colliders"] =
        json!([[[1., 3., 1.], [3., 8., 3.]], [[-3., 5., 1.], [-1., 8., 3.]]]);
    profile["geometry"]["ladders"] = json!([{
        "anchor":[0.,6.,-0.65],"center":[0.,6.,-0.65],"half_extents":[0.6,0.05,2.],
        "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]
    }]);
    let bytes = serde_json::to_vec(&profile).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
    let binding = Binding::new([1; 32], [2; 32], bytes.clone());
    let saved = serde_json::to_value(offline(&game).freeze()).unwrap();
    let check = |position: [f32; 3], stance: PlayerStance| {
        let mut data = saved.clone();
        data["player"]["position"] = json!(position);
        data["player"]["stance"] = json!(stance);
        data["player"]["grounded"] = json!(position[1] != 7.);
        let session = Image {
            schema: SCHEMA,
            content: binding.content,
            view: controls(),
            state: serde_json::from_value(data).unwrap(),
        };
        let sha256 = save::digest(&session).unwrap();
        binding.restore(File { session, sha256 }).is_ok()
    };
    let stand = PlayerStance::Stand;
    assert!(check([0., 4., 0.], stand));
    assert!(check([0., 7., 0.], stand));
    assert!(check([2., 8., 2.], stand));
    assert!(check([-2., 4., 2.], PlayerStance::Prone));
    let map = rules.geometry.as_ref().unwrap().clone().build().unwrap();
    let edge = native_engine::Player::spawn_on_terrain([4., 4., 0.], &map.terrain);
    assert!(check(edge.position, stand));
    let invalid = [
        [8., 4., 0.],
        [0., 0., 0.],
        [2., 4., 2.],
        [-2., 4., 2.],
        [3.75, 4., 0.],
    ];
    assert_eq!(invalid.map(|p| check(p, stand)), [false; 5]);

    let sim = Simulator::new(1).unwrap();
    game.step(&sim, 1, Command::default(), &Scene::default())
        .unwrap();
    assert!(game.snapshot().climbing);
    let mut view = controls();
    view.pitch = 0.;
    let session = Image {
        schema: SCHEMA,
        content: binding.content,
        view,
        state: offline(&game).freeze(),
    };
    let sha256 = save::digest(&session).unwrap();
    assert!(
        binding
            .restore(File { session, sha256 })
            .unwrap()
            .0
            .player
            .is_climbing()
    );

    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("slot");
    checkpoint(&path, &setup(), controls()).unwrap();
    let old = std::fs::read(&path).unwrap();
    let mut plan = Plan::default();
    plan.check(Some(&path), Some(&path), &[]).unwrap();
    let mut writer = Writer::from_plan(plan);
    let mut broken = saved;
    broken["player"]["position"] = json!([2., 4., 2.]);
    let state = serde_json::from_value(broken).unwrap();
    binding
        .submit(&mut writer, path.clone(), state, controls())
        .unwrap();
    assert!(writer.finish().is_err());
    assert_eq!(std::fs::read(&path).unwrap(), old);
}

#[test]
fn saved_ladder_impulse_must_belong_to_a_climb_and_fire_only_on_departure() {
    let mut invalid = serde_json::to_value(offline(&setup()).freeze()).unwrap();
    invalid["player"]["pending_ladder_boost"] = json!([60., 0.]);
    let sim = Simulator::new(1).unwrap();
    if let Ok(escaped) = verify(&binding(), invalid.clone()) {
        let state = CompletedSeat::offline(
            &escaped.world,
            &escaped.player,
            &escaped.life,
            &escaped.gestures,
            &escaped.actor,
            escaped.ground.as_ref(),
        )
        .unwrap()
        .freeze();
        let mut game = state.restore(&Scenario::load(&profile()).unwrap()).unwrap();
        game.step(&sim, 1, Command::default(), &Scene::default())
            .unwrap();
        panic!(
            "boost without ladder moved player to {:?}",
            game.snapshot().position
        );
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slot");
    let mut writer = Writer::default();
    binding()
        .submit(
            &mut writer,
            path.clone(),
            serde_json::from_value(invalid).unwrap(),
            controls(),
        )
        .unwrap();
    assert!(writer.finish().is_err());
    assert!(!path.exists());

    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["geometry"]["ladders"] = json!([{
        "anchor":[0.,6.,-0.65],"center":[0.,6.,-0.65],"half_extents":[0.6,0.05,2.],
        "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]
    }]);
    let bytes = serde_json::to_vec(&p).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let binding = Binding::new([1; 32], [2; 32], bytes);
    let mut live = Session::new(World::demo(42, 0), &rules).unwrap();
    let up = Command {
        axes: [0, 1000],
        ..Default::default()
    };
    for tick in 1..=12 {
        live.step(&sim, tick, up, &Scene::default()).unwrap();
    }
    assert!(live.snapshot().climbing);
    let state = serde_json::to_value(offline(&live).freeze()).unwrap();
    let boost = state["player"]["pending_ladder_boost"][1].as_f64().unwrap();
    assert!((boost + 0.5).abs() < 0.00001);
    for (field, v) in [
        ("grounded", json!(true)),
        ("pending_ladder_boost", json!([0.5, 0.5])),
        (
            "ladder_exit",
            json!({"origin":[0.,4.,0.],"forward":[0.,-1.]}),
        ),
    ] {
        let mut bad = state.clone();
        bad["player"][field] = v;
        assert!(verify(&binding, bad).is_err(), "{field}");
    }
    reject_player_edits(
        &binding,
        &state,
        [
            ("velocity", json!([60., 0., 0.])),
            ("velocity", json!([0., 60., 0.])),
            ("velocity", json!([0., 0., -0.01])),
            ("blocked_drive", json!([1., 0.])),
        ],
    );

    for (field, v) in bad_climb() {
        let mut old = state.clone();
        old["player"][field] = v;
        assert!(
            serde_json::from_value::<SessionSave>(old)
                .unwrap()
                .restore(&rules)
                .is_ok(),
            "old v3 {field}"
        );
    }
    reject_player_edits(&binding, &state, bad_climb());
    // Descent, idle and a normal exit may legitimately leave distinct
    // velocities. Start each path on the same real ladder tick.
    for (cmd, vertical) in [
        (
            Command {
                axes: [0, -1000],
                ..Default::default()
            },
            Some(-native_engine::ladder::CLIMB_SPEED),
        ),
        (Command::default(), Some(0.)),
        (
            Command {
                yaw: 18000,
                ..Default::default()
            },
            None,
        ),
    ] {
        let mut game = offline(&live).freeze().restore(&rules).unwrap();
        game.step(&sim, 13, cmd, &Scene::default()).unwrap();
        let probe = offline(&game);
        assert_eq!(probe.player().is_climbing(), vertical.is_some());
        if let Some(y) = vertical {
            assert_eq!(probe.player().velocity, [0., y, 0.]);
        }
        let image = serde_json::to_value(probe.freeze()).unwrap();
        assert!(verify(&binding, image).is_ok());
    }
    let seat = verify(&binding, state).unwrap();
    let mut reader = CompletedSeat::offline(
        &seat.world,
        &seat.player,
        &seat.life,
        &seat.gestures,
        &seat.actor,
        seat.ground.as_ref(),
    )
    .unwrap()
    .freeze()
    .restore(&rules)
    .unwrap();
    for tick in 13..=120 {
        live.step(&sim, tick, up, &Scene::default()).unwrap();
        reader.step(&sim, tick, up, &Scene::default()).unwrap();
        assert_eq!(live.snapshot(), reader.snapshot(), "tick {tick}");
        let after = serde_json::to_value(offline(&reader).freeze()).unwrap();
        assert!(verify(&binding, after).is_ok(), "tick {tick}");
    }
    assert!(!live.snapshot().climbing);
}

#[test]
fn grounded_state_requires_actual_support_and_no_climb_or_vertical_impulse() {
    let mut profile: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    profile["geometry"]["triangle_colliders"] = json!([[[1., 5., 1.], [2., 5., 3.], [3., 5., 1.]]]);
    profile["geometry"]["ladders"] = json!([{
        "anchor":[0.,6.,-0.65],"center":[0.,6.,-0.65],"half_extents":[0.6,0.05,2.],
        "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]
    }]);
    let bytes = serde_json::to_vec(&profile).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let game = Session::new(World::demo(42, 0), &rules).unwrap();
    let binding = || Binding::new([1; 32], [2; 32], bytes.clone());
    let saved = serde_json::to_value(offline(&game).freeze()).unwrap();
    assert_eq!(saved["player"]["grounded"], true);
    let mut supported = saved.clone();
    supported["player"]["position"] = json!([2., 5., 2.]);
    assert!(verify(&binding(), supported).is_ok());

    reject_player_edits(
        &binding(),
        &saved,
        [
            ("velocity", json!([0., 60., 0.])),
            ("position", json!([0., 7., 0.])),
            ("blocked_drive", json!([1., 0.])),
            (
                "ladder_exit",
                json!({"origin":[0.,4.,0.],"forward":[0.,-1.]}),
            ),
        ],
    );
}

fn reject_player_edits<const N: usize>(
    binding: &Binding,
    saved: &serde_json::Value,
    edits: [(&str, serde_json::Value); N],
) {
    let dir = tempfile::tempdir().unwrap();
    for (i, (field, v)) in edits.into_iter().enumerate() {
        let mut bad = saved.clone();
        bad["player"][field] = v;
        let path = dir.path().join(i.to_string());
        assert!(verify(binding, bad.clone()).is_err(), "{field}");
        let mut writer = Writer::default();
        Binding {
            content: binding.content,
            rules: binding.rules.clone(),
        }
        .submit(
            &mut writer,
            path.clone(),
            serde_json::from_value(bad).unwrap(),
            controls(),
        )
        .unwrap();
        assert!(writer.finish().is_err(), "{field}");
        assert!(!path.exists());
    }
}

#[test]
fn overhead_contact_can_stop_a_climb_without_detaching_the_player() {
    let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
    p["geometry"]["ladders"] = json!([{
        "anchor":[0.,6.,-0.65],"center":[0.,6.,-0.65],"half_extents":[0.6,0.05,2.],
        "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]
    }]);
    let ceiling = 4. + native_engine::Player::spawn([0.; 3]).height() + 0.13;
    p["geometry"]["box_colliders"] = json!([[[-1., ceiling, -1.], [1., ceiling + 0.1, 1.]]]);
    let bytes = serde_json::to_vec(&p).unwrap();
    let rules = Scenario::load(&bytes).unwrap();
    let b = Binding::new([1; 32], [2; 32], bytes);
    let mut game = Session::new(World::demo(42, 0), &rules).unwrap();
    let sim = Simulator::new(1).unwrap();
    for tick in 1..=12 {
        game.step(
            &sim,
            tick,
            Command {
                axes: [0, 1000],
                ..Default::default()
            },
            &Scene::default(),
        )
        .unwrap();
        assert!(
            verify(&b, serde_json::to_value(offline(&game).freeze()).unwrap()).is_ok(),
            "tick {tick}"
        );
    }
    assert!(game.snapshot().climbing);
    assert_eq!(game.snapshot().velocity, [0.; 3]);
}

#[test]
fn climb_boost_faces_the_ladder_including_an_oblique_or_blocked_ascent() {
    let sim = Simulator::new(1).unwrap();
    // Hit the opposite faces at normal and oblique incidence. At the
    // ceiling horizontal intent survives a blocked vertical step.
    for (yaw, normal, ceiling) in [
        (0, 1., false),
        (18000, -1., false),
        (2500, 1., false),
        (15500, -1., false),
        (0, 1., true),
    ] {
        let mut p: serde_json::Value = serde_json::from_slice(&profile()).unwrap();
        p["spawns"] = json!([]);
        let z = -0.65 * normal;
        p["geometry"]["ladders"] = json!([{
          "anchor":[0.,6.,z],"center":[0.,6.,z],"half_extents":[0.6,0.05,2.],
          "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]
        }]);
        if ceiling {
            p["geometry"]["box_colliders"] = json!([[[-2., 6.12, -2.], [2., 7., 2.]]]);
        }
        let bytes = serde_json::to_vec(&p).unwrap();
        let rules = Scenario::load(&bytes).unwrap();
        let binding = Binding::new([1; 32], [2; 32], bytes);
        for y in [100, 101, 1000] {
            let mut g = Session::new(World::demo(42, 0), &rules).unwrap();
            let cmd = Command {
                yaw,
                axes: [0, y],
                ..Default::default()
            };
            for t in 1..=12 {
                g.step(&sim, t, cmd, &Scene::default()).unwrap();
            }
            let state = serde_json::to_value(offline(&g).freeze()).unwrap();
            let a = &state["player"];
            assert!(g.snapshot().climbing, "{yaw} {y}");
            assert_eq!(a["climb_normal"][2], normal);
            let x = a["pending_ladder_boost"][0].as_f64().unwrap();
            let z = a["pending_ladder_boost"][1].as_f64().unwrap();
            if y > 100 {
                assert!(z * normal < 0.);
                if matches!(yaw, 2500 | 15500) {
                    assert!(x.abs() > 0.1);
                }
            } else {
                assert_eq!([x, z], [0.; 2]);
            }
            if ceiling && y == 1000 {
                assert_eq!(a["velocity"][1], 0.);
            }
            let mut wrong = state.clone();
            wrong["player"]["pending_ladder_boost"] = json!([0., 0.5 * normal]);
            assert!(verify(&binding, state).is_ok(), "{yaw} {y} {ceiling}");
            assert!(
                verify(&binding, wrong).is_err(),
                "reversed {yaw} {y} {ceiling}"
            );
        }
    }
}
