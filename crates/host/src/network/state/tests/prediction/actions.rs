use super::*;

#[test]
fn a_delayed_meal_cannot_rewind_an_already_displayed_turn_or_issue_a_second_container() {
    let source = overflow::meal();
    let sim = Simulator::new(1).unwrap();
    let mut r = room(&source, 60);
    let mut a = Peer::join(&mut r, &source, 0);
    let mut b = Peer::join(&mut r, &source, 1);
    let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
    let mut old = None;
    let mut finish = None;
    let mut already_shown = None;
    for tick in 1..=31 {
        let mut cmd = Command {
            slot: (tick == 1).then_some(2),
            ..input(&r, 0)
        };
        if tick > 10 {
            cmd.axes = [0, 1000];
            if tick == 11 {
                let press = cmd.presses.as_mut().unwrap();
                press.primary = true;
                press.primary_released = true;
            }
            p.record(&a.c, a.c.play(tick, cmd).unwrap()).unwrap();
        }
        // Lose only one movement turn so that the later correction
        // has a measurable displacement at a common simulation time.
        if tick != 18 {
            a.play(&mut r, cmd);
        }
        r.step(&sim).unwrap();
        if tick == 10 {
            assert!(a.sync(&mut r).full);
            p.update(&a.c, &a.m, 10).unwrap();
        } else if tick > 10 {
            let info = p.update(&a.c, &a.m, tick).unwrap();
            assert_eq!(info.through, tick);
            if tick == 31 {
                already_shown = Some(p.shown(&a.c).unwrap().player().position);
            }
        }
        if tick == 20 {
            let parts = a.parts(&mut r);
            assert_eq!(r.active().game().snapshot(0).unwrap().using, Some(1));
            for packet in &parts[1..] {
                assert_eq!(a.receive(packet), Progress::Unchanged);
            }
            old = Some(parts[0].clone());
        }
        if tick > 20 && finish.is_none() && r.active().game().snapshot(0).unwrap().using.is_none() {
            finish = Some(tick);
        }
    }
    let finish = finish.unwrap();
    assert!(finish < 31);
    let shown = already_shown.unwrap();
    assert_eq!(a.m.local().unwrap().tick, 10);
    let last = a.pull(&mut r, 0);
    assert_eq!(a.installed(&last).tick, 20);
    assert_eq!(a.c.host_tick(), Some(31));
    let game_before = frozen(&r);
    let prior = p.update(&a.c, &a.m, 31).unwrap();
    assert!(prior.waiting);
    assert_eq!(prior.simulated, finish - 20);
    assert_eq!((prior.through, prior.displayed), (finish, 31));
    // through is the reconstructed boundary, displayed is the independent
    // drawing cursor. A partial correction must not appear on screen.
    assert_eq!(p.shown(&a.c).unwrap().tick(), 31);
    assert_eq!(p.shown(&a.c).unwrap().player().position, shown);
    assert_eq!(prior.displacement, None);
    assert_eq!(a.receive(&old.unwrap()), Progress::Unchanged);
    let repeat = p.update(&a.c, &a.m, 32).unwrap();
    assert!(repeat.waiting);
    assert_eq!(repeat.displayed, 31);
    assert_eq!(
        (repeat.simulated, repeat.through, repeat.displacement),
        (0, finish, None)
    );
    assert_eq!(p.shown(&a.c).unwrap().tick(), 31);
    assert_eq!(frozen(&r), game_before);
    assert!(a.m.ground().is_empty());
    assert_eq!(a.m.local().unwrap().actor().held(), Some(1));
    let done = a.sync(&mut r);
    assert_eq!((done.tick, done.changed), (31, vec![3]));
    let corrected = p.update(&a.c, &a.m, 31).unwrap();
    assert!(!corrected.waiting);
    let expected = r.active().game().snapshot(0).unwrap().position;
    assert_ne!(shown, expected);
    assert_eq!(
        corrected.displacement,
        Some(std::array::from_fn(|i| expected[i] - shown[i]))
    );
    assert_eq!(b.sync(&mut r).changed, [3]);
    assert_eq!(a.m.ground(), b.m.ground());
    assert_eq!(a.m.ground()[&3].pose.kind, 45);
    assert_eq!(frozen(&r), game_before);
    matches_owner(&p, &a, &r, &source);
    assert_eq!(p.pending_ticks().count(), 0);
    println!(
        "confirmed at 20, consumed at {finish}, held 31, correction {:?}",
        corrected.displacement
    );
}

#[test]
fn the_last_drinking_turn_still_blocks_automatic_ladder_attachment() {
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[0.,0.,0.],
        "terrain":{"origin":[-5.,-5.],"spacing":1.,"dimensions":[11,11],"heights":vec![0.;121]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,4.,-0.65],"center":[0.,4.,-0.65],"half_extents":[0.6,0.05,4.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]});
    let source = serde_json::to_vec(&profile).unwrap();
    let mut r = room(&source, 300);
    let mut a = Peer::join(&mut r, &source, 0);
    let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
    let sim = Simulator::new(1).unwrap();
    let mut pending = None;
    let mut starts = Vec::new();
    let mut was_using = false;
    for tick in 1..=175 {
        let mut command = input(&r, 0);
        command.yaw = if tick < 35 { -9000 } else { 0 };
        if tick == 1 {
            command.slot = Some(3);
        }
        if tick == 30 {
            let edges = command.presses.as_mut().unwrap();
            edges.primary = true;
            edges.primary_released = true;
        }
        let request = a.c.play(tick, command).unwrap();
        if tick > 50 {
            p.record(&a.c, request).unwrap();
        }
        a.play(&mut r, command);
        r.step(&sim).unwrap();
        let state = r.active().game().snapshot(0).unwrap();
        if !was_using && state.using == Some(2) {
            starts.push(tick);
        }
        was_using = state.using.is_some();
        assert_eq!(was_using, (34..173).contains(&tick));
        assert_eq!(state.climbing, tick >= 174, "tick {tick}");
        if tick == 50 {
            let parts = a.parts(&mut r);
            for packet in &parts[1..] {
                assert_eq!(a.receive(packet), Progress::Unchanged);
            }
            pending = Some(parts[0].clone());
        }
        if tick == 80 {
            assert_eq!(a.installed(&pending.take().unwrap()).tick, 50);
            assert!(a.m.local().unwrap().actor().using.is_some());
        }
        if tick >= 80 {
            let info = p.update(&a.c, &a.m, tick).unwrap();
            assert_eq!(info.simulated, if tick == 80 { 30 } else { 1 });
            assert!(!info.waiting);
            matches_owner(&p, &a, &r, &source);
        }
    }
    assert_eq!(starts, [34]);
    assert_eq!(a.m.local().unwrap().tick, 50);
    assert!(a.m.local().unwrap().actor().using.is_some());
    let latest = a.sync(&mut r);
    assert_eq!(latest.tick, 175);
    assert!(latest.changed.is_empty() && latest.removed.is_empty());
    assert!(a.m.local().unwrap().actor().using.is_none());
    assert_eq!(
        p.update(&a.c, &a.m, 175).unwrap().displacement,
        Some([0.; 3])
    );
    matches_owner(&p, &a, &r, &source);
}

#[test]
fn a_confirmed_ladder_alignment_replaces_the_oblique_input_during_a_gap() {
    let mut profile: Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[1.7320508,0.,1.075],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]});
    let source = serde_json::to_vec(&profile).unwrap();
    let sim = Simulator::new(1).unwrap();
    for seat in 0..2 {
        let mut r = room(&source, 60);
        let mut a = Peer::join(&mut r, &source, seat);
        let mut p = Prediction::new(&a.c, &a.m, None).unwrap();
        assert_eq!(a.sync(&mut r).tick, 0);
        let enter = Command {
            yaw: -6000,
            ladder_target: Some(0),
            ..neutral()
        };
        let request = a.c.play(1, enter).unwrap();
        assert!(p.record(&a.c, request).unwrap());
        send(&mut a, &mut r, request, 1);
        p.update(&a.c, &a.m, 2).unwrap();
        // Manual entry is an authoritative interaction. The local
        // motion path does not choose a ladder or rotate the camera.
        let preview = p.shown(&a.c).unwrap();
        assert_eq!(preview.view().yaw, -6000);
        assert!(!preview.player().is_climbing());
        let before = preview.player().position;
        r.step(&sim).unwrap();
        let parts = a.parts(&mut r);
        for packet in &parts[1..] {
            assert_eq!(a.receive(packet), Progress::Unchanged);
        }
        r.step(&sim).unwrap();
        let missing = a.pull(&mut r, 0);
        assert_eq!(a.installed(&missing).tick, 1);
        assert_eq!(a.c.host_tick(), Some(2));
        let fix = p.update(&a.c, &a.m, 2).unwrap();
        assert_eq!((fix.installed, fix.through, fix.simulated), (1, 2, 1));
        let aligned = p.shown(&a.c).unwrap();
        assert!(aligned.player().is_climbing());
        assert_eq!(aligned.view().yaw, 0);
        assert!((aligned.player().position[2] - 0.5).abs() < 0.001);
        assert_eq!(
            fix.displacement,
            Some(std::array::from_fn(
                |i| aligned.player().position[i] - before[i]
            ))
        );
        matches_owner(&p, &a, &r, &source);
        assert_eq!(a.receive(&parts[0]), Progress::Unchanged);
        let request =
            a.c.play(
                3,
                Command {
                    axes: [0, 1000],
                    ..neutral()
                },
            )
            .unwrap();
        assert!(p.record(&a.c, request).unwrap());
        send(&mut a, &mut r, request, 3);
        assert_eq!(p.update(&a.c, &a.m, 3).unwrap().simulated, 1);
        r.step(&sim).unwrap();
        matches_owner(&p, &a, &r, &source);
        assert!(p.shown(&a.c).unwrap().player().velocity[1] > 0.);
    }
}
