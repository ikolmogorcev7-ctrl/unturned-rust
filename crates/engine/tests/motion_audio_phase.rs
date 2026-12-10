//! Cross-module checks for geometry -> source query phase -> sound requests.
//! Query-time feet and emission-time position deliberately differ. These tests
//! do not establish Unity/PhysX equivalence or original runtime eligibility.

use native_engine::{
    Aabb, PlayerStance,
    collision::StaticTriangleScene,
    motion_audio::{
        MotionMode, MotionSoundKind, MotionSoundSample, MotionSoundTracker,
        ground::{GroundKind, probe},
        phase::{GroundPhaseOutcome, GroundSample, NormalBranch, SourceGroundState},
    },
};

fn query(
    feet: [f32; 3],
    boxes: &[Aabb],
    names: &[Option<&'static str>],
    mesh: &StaticTriangleScene,
    controller_override: bool,
) -> GroundSample<&'static str> {
    let hit = probe(feet, boxes, mesh, None).unwrap();
    let material = hit.and_then(|hit| match hit.kind {
        GroundKind::Box { index } => names[index],
        _ => panic!("this fixture contains boxes only"),
    });
    GroundSample::from_cast(feet, hit.is_some(), material, controller_override).unwrap()
}

fn sound_sample(
    outcome: &GroundPhaseOutcome<&str>,
    position: [f32; 3],
    move_velocity_y: f32,
) -> MotionSoundSample {
    MotionSoundSample {
        now: 2.0,
        nominal_speed: 2.1,
        requested_moving: true,
        stance: PlayerStance::Stand,
        sprinting: false,
        mode: MotionMode::Ground,
        grounded: outcome.current.grounded(),
        landing_impact: outcome.landing.map(|_| move_velocity_y),
        is_resimulating: false,
        sneaky_mastery: 0.0,
        position,
    }
}

fn adjacent_floors() -> [Aabb; 2] {
    [
        Aabb {
            min: [-4.0, -1.0, -4.0],
            max: [-0.5, 0.0, 4.0],
        },
        Aabb {
            min: [0.5, -1.0, -4.0],
            max: [4.0, 0.0, 4.0],
        },
    ]
}

#[test]
fn grounded_step_uses_pre_move_material_at_the_later_emission_position() {
    let mesh = StaticTriangleScene::new(vec![]).unwrap();
    let boxes = adjacent_floors();
    let names = [Some("Tile"), Some("Wood")];
    let before = [-2.0, 0.02, 0.0];
    let after = [2.0, 0.02, 0.0];
    let mut state = SourceGroundState::new();
    state.record_single_check(query(before, &boxes, &names, &mesh, false));

    let phase = state.begin(query(before, &boxes, &names, &mesh, false));
    assert!(!phase.needs_post_query(NormalBranch::MoveAndLanding));
    let outcome = phase.finish(NormalBranch::MoveAndLanding, None).unwrap();
    assert_eq!(outcome.current.query_feet(), before);
    assert_eq!(outcome.current.material(), Some("Tile"));
    assert_eq!(
        query(after, &boxes, &names, &mesh, false).material(),
        Some("Wood")
    );

    let mut requests = Vec::new();
    MotionSoundTracker::new(0.0)
        .unwrap()
        .advance(sound_sample(&outcome, after, -4.0), |event| {
            requests.push((event.kind, outcome.current.material(), event.position));
            true
        })
        .unwrap();
    assert_eq!(
        requests,
        [(MotionSoundKind::FootstepWalk, Some("Tile"), after)]
    );
}

#[test]
fn cold_query_hit_still_rechecks_and_lands_on_the_post_move_material() {
    let mesh = StaticTriangleScene::new(vec![]).unwrap();
    let boxes = adjacent_floors();
    let names = [Some("Tile"), Some("Wood")];
    let before = [-2.0, 0.02, 0.0];
    let after = [2.0, 0.02, 0.0];
    let mut state = SourceGroundState::new();
    let pre = query(before, &boxes, &names, &mesh, false);
    assert!(pre.grounded());
    let phase = state.begin(pre);
    assert!(!phase.was_grounded());
    assert!(phase.needs_post_query(NormalBranch::MoveAndLanding));
    let post = query(after, &boxes, &names, &mesh, false);
    let outcome = phase
        .finish(NormalBranch::MoveAndLanding, Some(post))
        .unwrap();
    assert_eq!(outcome.landing.unwrap().material(), Some("Wood"));

    let mut tracker = MotionSoundTracker::new(0.0).unwrap();
    let mut requests = Vec::new();
    // The source audio guard uses abs(velocity.y), not a descending-only native
    // collision edge. A selected clip acknowledges land and resets cadence.
    tracker
        .advance(sound_sample(&outcome, after, 2.0), |event| {
            requests.push((event.kind, outcome.current.material()));
            true
        })
        .unwrap();
    assert_eq!(requests, [(MotionSoundKind::Land, Some("Wood"))]);
    assert_eq!(tracker.stats().footstep_requests, 0);
    assert!(state.cached_grounded());
}

#[test]
fn nearest_unknown_material_does_not_select_the_audible_floor_below() {
    let mesh = StaticTriangleScene::new(vec![]).unwrap();
    let boxes = [
        Aabb {
            min: [-4.0, -0.02, -4.0],
            max: [4.0, 0.0, 4.0],
        },
        Aabb {
            min: [-4.0, -1.0, -4.0],
            max: [4.0, -0.06, 4.0],
        },
    ];
    let feet = [0.0, 0.02, 0.0];
    let sample = query(feet, &boxes, &[None, Some("Tile")], &mesh, false);
    assert!(sample.grounded());
    assert_eq!(sample.material(), None);
    assert_eq!(
        probe(feet, &boxes, &mesh, None).unwrap().unwrap().kind,
        GroundKind::Box { index: 0 }
    );
    let mut state = SourceGroundState::new();
    let outcome = state
        .begin(sample)
        .finish(NormalBranch::MoveAndLanding, Some(sample))
        .unwrap();
    let mut accepted = Vec::new();
    MotionSoundTracker::new(0.0)
        .unwrap()
        .advance(sound_sample(&outcome, feet, -4.0), |event| {
            if let Some(name) = outcome.current.material() {
                accepted.push((event.kind, name));
                true
            } else {
                false
            }
        })
        .unwrap();
    assert!(accepted.is_empty());
}

#[test]
fn controller_grounding_after_a_cast_miss_clears_the_previous_material() {
    let mesh = StaticTriangleScene::new(vec![]).unwrap();
    let mut state = SourceGroundState::new();
    state.record_single_check(GroundSample::new([0.0; 3], true, Some("Tile")).unwrap());
    let feet = [0.0, 5.0, 0.0];
    let sample = query(feet, &[], &[], &mesh, true);
    let outcome = state
        .begin(sample)
        .finish(NormalBranch::MoveAndLanding, None)
        .unwrap();
    assert!(outcome.current.grounded());
    assert_eq!(outcome.current.material(), None);
    assert!(outcome.landing.is_none());
    assert_eq!(state.current().unwrap().material(), None);
}
