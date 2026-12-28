use super::*;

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
