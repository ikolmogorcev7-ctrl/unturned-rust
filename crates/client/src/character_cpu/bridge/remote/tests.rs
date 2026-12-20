use super::*;

fn actor(id: u64) -> Request {
    Request {
        id,
        version: 1,
        visible: true,
        distance: 100.,
        local: false,
        exact: false,
    }
}

fn run(s: &mut Scheduler, tick: u64, input: &[Request], budget: usize) -> (Vec<u64>, Vec<u64>) {
    let mut plan = s.select(tick, input, budget, Mode::Sparse).unwrap();
    let ids = |indices: &[usize]| indices.iter().map(|&i| input[i].id).collect();
    for &i in plan.updates {
        assert!(!plan.usable(i));
        plan.confirm(i).unwrap();
        assert!(plan.usable(i));
    }
    for &i in plan.unavailable {
        assert!(input[i].visible && !plan.usable(i));
    }
    (ids(plan.updates), ids(plan.unavailable))
}

#[test]
fn absolute_tick_no_catchup_and_inclusive_near_boundary() {
    let mut s = Scheduler::new(4, 10., 4).unwrap();
    let mut a = [actor(5), actor(3), actor(1), actor(7)];
    a[0].distance = 10.;
    a[1].distance = f32::from_bits(10f32.to_bits() + 1);
    a[2].distance = 0.;
    a[3].visible = false;
    assert_eq!(run(&mut s, 9, &a, 4).0, [1, 3, 5]);
    assert_eq!(run(&mut s, 12, &a, 4).0, [1, 5]);
    assert_eq!(run(&mut s, 13, &a, 4).0, [1, 3, 5]);
    assert_eq!(run(&mut s, u64::MAX - 1, &a, 4).0, [1, 3, 5]);
    assert_eq!(run(&mut s, u64::MAX, &a, 4).0, [1, 5]);
    a[1].distance = 1.;
    assert_eq!(run(&mut s, u64::MAX, &a, 4).0, [1, 3, 5]);
}

#[test]
fn mandatory_even_when_invisible_and_on_repeated_tick() {
    let mut s = Scheduler::new(3, 10., 20).unwrap();
    let mut a = [actor(3), actor(1), actor(2)];
    a[0].local = true;
    a[2].exact = true;
    a[2].visible = false;
    assert_eq!(
        s.select(9, &a, 1, Mode::Sparse).unwrap_err(),
        Error::Budget { required: 2 }
    );
    assert_eq!(
        s.select(9, &a, 2, Mode::Full).unwrap_err(),
        Error::Budget { required: 3 }
    );
    assert_eq!(run(&mut s, 8, &a, 2), (vec![3, 2], vec![1]));
    assert_eq!(run(&mut s, 8, &a, 2), (vec![3, 2], vec![1]));
    assert_eq!(run(&mut s, 8, &a, 3).0, [1, 2, 3]);
    assert_eq!(run(&mut s, 8, &a, 3).0, [2, 3]);
    assert_eq!(s.select(8, &a, 3, Mode::Full).unwrap().updates, [1, 2, 0]);
}

#[test]
fn disappearing_returning_and_replaced_actors_must_reacquire_a_pose() {
    let mut s = Scheduler::new(2, 1., 1000).unwrap();
    let mut a = [actor(u64::MAX), actor(0)];
    assert_eq!(run(&mut s, 1, &a, 0).1, [0, u64::MAX]);
    run(&mut s, 2, &a, 2);
    a[0].visible = false;
    assert_eq!(run(&mut s, 3, &a, 0), (vec![], vec![]));
    a[0].visible = true;
    assert_eq!(run(&mut s, 4, &a, 0).1, [u64::MAX]);
    assert_eq!(run(&mut s, 5, &a, 2).0, [u64::MAX]);
    a[1].version = 2;
    assert_eq!(run(&mut s, 6, &a, 0).1, [0]);
    assert_eq!(run(&mut s, 7, &a, 1).0, [0]);
    run(&mut s, 8, &a[1..], 0);
    assert_eq!(run(&mut s, 9, &a, 1).0, [u64::MAX]);
    run(&mut s, 10, &[], 0);
    assert!(s.previous.is_empty());
    assert_eq!(run(&mut s, 11, &a, 2).0, [0, u64::MAX]);
}

#[test]
fn failed_first_refresh_and_replacement_are_never_reusable() {
    let mut s = Scheduler::new(2, 1., 4).unwrap();
    let mut a = [actor(8), actor(7)];
    {
        let mut p = s.select(1, &a, 2, Mode::Sparse).unwrap();
        p.confirm(1).unwrap();
        assert_eq!(p.confirm(1), Err(Error::NotScheduled));
        assert_eq!(p.confirm(usize::MAX), Err(Error::NotScheduled));
        assert!(!p.usable(0) && !p.usable(usize::MAX));
        // Actor 8 failed, so it is deliberately not confirmed.
    }
    assert_eq!(run(&mut s, 1, &a, 2).0, [8]);
    assert_eq!(run(&mut s, 2, &a, 0), (vec![], vec![]));
    {
        let mut p = s.select(5, &a, 1, Mode::Sparse).unwrap();
        assert_eq!(p.updates, [1]);
        assert!(p.usable(0) && !p.usable(1));
        assert_eq!(p.confirm(0), Err(Error::NotScheduled));
    }
    assert_eq!(run(&mut s, 5, &a, 1).0, [7]);
    a[1].version = 7;
    {
        let mut p = s.select(5, &a, 2, Mode::Sparse).unwrap();
        assert_eq!(p.updates, [1, 0]);
        p.confirm(0).unwrap();
        assert!(p.usable(0) && !p.usable(1));
    }
    assert_eq!(run(&mut s, 5, &a, 0).1, [7]);
    assert_eq!(run(&mut s, 5, &a, 2).0, [7]);
    // Early exit before either actor is confirmed invalidates both.
    assert_eq!(s.select(9, &a, 2, Mode::Sparse).unwrap().updates.len(), 2);
    assert_eq!(run(&mut s, 9, &a, 0).1, [7, 8]);
    assert_eq!(run(&mut s, 9, &a, 2).0, [7, 8]);
}

#[test]
fn bad_snapshot_is_transactional_and_counters_do_not_wrap() {
    for (n, d, k) in [
        (0, 1., 2),
        (usize::MAX, 1., 2),
        (1, -1., 2),
        (1, f32::NAN, 1),
        (1, 1., 0),
    ] {
        assert!(matches!(Scheduler::new(n, d, k), Err(Error::Config)));
    }
    let mut s = Scheduler::new(2, 1., u64::MAX).unwrap();
    let a = [actor(5), actor(8)];
    run(&mut s, 10, &a, 2);
    for distance in [f32::NAN, f32::INFINITY, -1.] {
        let bad = Request {
            distance,
            ..actor(4)
        };
        assert_eq!(
            s.select(12, &[bad], 1, Mode::Sparse).unwrap_err(),
            Error::Distance
        );
    }
    assert_eq!(
        s.select(9, &a, 2, Mode::Sparse).unwrap_err(),
        Error::TimeReversed
    );
    assert_eq!(
        s.select(12, &[a[0]; 2], 2, Mode::Sparse).unwrap_err(),
        Error::Duplicate(5)
    );
    assert_eq!(
        s.select(12, &[a[0]; 3], 2, Mode::Sparse).unwrap_err(),
        Error::Capacity
    );
    assert_eq!(run(&mut s, 11, &a, usize::MAX), (vec![], vec![]));
    s.turn = u64::MAX;
    assert_eq!(
        s.select(12, &a, 2, Mode::Sparse).unwrap_err(),
        Error::Exhausted
    );
    assert_eq!(s.tick, 11);
}

#[test]
fn permutation_invariant_with_continuous_version_churn_and_one_free_slot() {
    let mut left = Scheduler::new(8, 100., 2).unwrap();
    let mut right = Scheduler::new(8, 100., 2).unwrap();
    let mut a: Vec<_> = (0..8).map(actor).collect();
    a[0].local = true;
    let mut last = [0; 8];
    for frame in 1..=512 {
        a[1].version = frame;
        a[2].id = frame + 1000;
        let mut permuted = a.clone();
        permuted.rotate_left(frame as usize % 8);
        permuted.reverse();
        let decision = run(&mut left, 0, &a, 2);
        assert_eq!(decision, run(&mut right, 0, &permuted, 2));
        assert_eq!(decision.0.len(), 2);
        assert_eq!(decision.0[0], 0);
        let id = decision.0[1] as usize;
        if id < last.len() {
            last[id] = frame;
        }
        for &sampled in &last[3..] {
            assert!(frame - sampled <= 16);
        }
    }
}

#[test]
fn ordinary_contention_rotates_and_reuses_all_buffers_at_capacity() {
    let n = MAX_INSTANCES;
    let mut s = Scheduler::new(n, 100., 4).unwrap();
    let input: Vec<_> = (0..n as u64).rev().map(actor).collect();
    let capacities = |s: &Scheduler| {
        [
            s.previous.capacity(),
            s.next.capacity(),
            s.order.capacity(),
            s.lookup.capacity(),
            s.updates.capacity(),
            s.unavailable.capacity(),
        ]
    };
    let initial = capacities(&s);
    let mut seen = vec![0; n];
    for frame in 0..64 {
        for id in run(&mut s, frame, &input, 128).0 {
            seen[id as usize] += 1;
        }
    }
    assert!(seen.iter().all(|n| *n == 2));
    assert_eq!(initial, capacities(&s));
}
