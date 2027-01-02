//! Accepted short movement pulses can miss every source cadence deadline.
//! This tests real native movement, geometry, phase and sound requests together;
//! it does not simulate keyboard delivery, a sound device or Unity timing.

use native_engine::{
    Aabb, FIXED_DT, Player, PlayerInput, PlayerStance,
    collision::StaticTriangleScene,
    motion_audio::{
        MotionMode, MotionSoundKind, MotionSoundSample, MotionSoundTracker,
        ground::{GroundKind, probe},
        phase::{GroundSample, NormalBranch, SourceGroundState},
    },
};

const MATERIAL: &str = "Wood_Static";

#[derive(Debug, PartialEq)]
struct Request {
    tick: u32,
    kind: MotionSoundKind,
    material: Option<&'static str>,
}

struct Trace {
    player: Player,
    floor: [Aabb; 1],
    meshes: StaticTriangleScene,
    source: SourceGroundState<&'static str>,
    tracker: MotionSoundTracker,
    requests: Vec<Request>,
    moving_ticks: u32,
    horizontal_distance: f32,
}

fn query(
    player: &Player,
    floor: &[Aabb],
    meshes: &StaticTriangleScene,
) -> GroundSample<&'static str> {
    let hit = probe(player.position, floor, meshes, None).unwrap();
    // The AABB is above the demo's infinite floor. Grounding and the material
    // must come from this actual geometry query, not CCT grounding alone.
    assert_eq!(hit.unwrap().kind, GroundKind::Box { index: 0 });
    GroundSample::from_cast(player.position, true, Some(MATERIAL), player.grounded).unwrap()
}

impl Trace {
    fn new() -> Self {
        let player = Player::spawn([0.0, 1.0, 0.0]);
        let floor = [Aabb {
            min: [-8.0, -1.0, -8.0],
            max: [8.0, 1.0, 8.0],
        }];
        let meshes = StaticTriangleScene::new(vec![]).unwrap();
        let mut source = SourceGroundState::new();
        // Same initial blocked-loading observation as the native client. It
        // installs a geometry-proven surface without creating a landing cue.
        source
            .begin(query(&player, &floor, &meshes))
            .finish(NormalBranch::LocalLoadingBlocked, None)
            .unwrap();
        Self {
            player,
            floor,
            meshes,
            source,
            tracker: MotionSoundTracker::new(0.0).unwrap(),
            requests: Vec::new(),
            moving_ticks: 0,
            horizontal_distance: 0.0,
        }
    }

    fn tick(&mut self, tick: u32, moving: bool) {
        let input = PlayerInput {
            wish_direction: if moving { [0.0, -1.0] } else { [0.0; 2] },
            sprint: false,
            jump: false,
        };
        let before = self.player.position;
        let pre = query(&self.player, &self.floor, &self.meshes);
        let phase = self.source.begin(pre);
        self.player.step(input, &self.floor);
        let post = phase
            .needs_post_query(NormalBranch::MoveAndLanding)
            .then(|| query(&self.player, &self.floor, &self.meshes));
        let outcome = phase.finish(NormalBranch::MoveAndLanding, post).unwrap();

        assert_eq!(self.player.stance(), PlayerStance::Stand);
        assert!(self.player.grounded);
        assert!(outcome.current.grounded());
        assert_eq!(outcome.current.material(), Some(MATERIAL));
        self.moving_ticks += u32::from(moving);
        self.horizontal_distance +=
            (self.player.position[0] - before[0]).hypot(self.player.position[2] - before[2]);

        // The accepted movement input is also the sound observer's input.
        // Sampling at these instants has no dependence on render partitions.
        let sample = MotionSoundSample {
            now: f64::from(tick) * f64::from(FIXED_DT),
            nominal_speed: self.player.stance().speed(input.sprint),
            requested_moving: input.wish_direction.iter().any(|v| v.abs() > 0.1),
            stance: self.player.stance(),
            sprinting: false,
            mode: MotionMode::Ground,
            grounded: outcome.current.grounded(),
            landing_impact: outcome.landing.and(self.player.move_vertical_velocity()),
            is_resimulating: false,
            sneaky_mastery: 0.0,
            position: self.player.position,
        };
        let requests = &mut self.requests;
        self.tracker
            .advance(sample, |event| {
                requests.push(Request {
                    tick,
                    kind: event.kind,
                    material: outcome.current.material(),
                });
                true // A known material/non-null clip is logically acknowledged.
            })
            .unwrap();
    }
}

fn between_deadlines() -> Trace {
    let mut trace = Trace::new();
    for tick in 1..=112 {
        trace.tick(tick, tick % 14 == 2);
    }
    trace
}

fn assert_eight_real_taps(trace: &Trace) {
    assert_eq!(PlayerStance::Stand.speed(false), 4.5);
    assert_eq!(trace.moving_ticks, 8);
    assert!((trace.horizontal_distance - 0.6).abs() < 0.0001);
    assert!((trace.player.position[2] + 0.6).abs() < 0.0001);
    assert_eq!(trace.tracker.stats().due_checks, 4);
    assert_eq!(trace.tracker.stats().landing_requests, 0);
}

#[test]
fn accepted_taps_between_deadlines_move_silently_until_a_later_held_step() {
    let mut trace = between_deadlines();
    assert_eight_real_taps(&trace);
    assert_eq!(trace.tracker.stats().footstep_requests, 0);
    assert_eq!(trace.tracker.stats().logically_handled, 0);
    assert!(trace.requests.is_empty());

    // No reset when motion restarts. The idle deadline at112 already consumed
    // that period; holding W emits once at the next ordinary deadline,140.
    for tick in 113..140 {
        trace.tick(tick, true);
        assert!(trace.requests.is_empty());
    }
    trace.tick(140, true);
    assert_eq!(trace.tracker.stats().due_checks, 5);
    assert_eq!(trace.tracker.stats().footstep_requests, 1);
    assert_eq!(trace.tracker.stats().landing_requests, 0);
    assert_eq!(trace.tracker.stats().logically_handled, 1);
    assert_eq!(
        trace.requests,
        [Request {
            tick: 140,
            kind: MotionSoundKind::FootstepWalk,
            material: Some(MATERIAL),
        }]
    );
}

#[test]
fn equal_accepted_distance_with_deadline_aligned_taps_emits_four_steps() {
    let silent = between_deadlines();
    let mut audible = Trace::new();
    for tick in 1..=112 {
        // Two moving ticks per28-tick cycle, including every cadence deadline.
        // Total accepted movement remains eight ticks, exactly like silent.
        audible.tick(tick, matches!(tick % 28, 27 | 0));
    }
    assert_eight_real_taps(&silent);
    assert_eight_real_taps(&audible);
    assert!((silent.horizontal_distance - audible.horizontal_distance).abs() < 0.0001);
    assert!((silent.player.position[2] - audible.player.position[2]).abs() < 0.0001);
    assert_eq!(silent.tracker.stats().footstep_requests, 0);
    assert_eq!(audible.tracker.stats().footstep_requests, 4);
    assert_eq!(audible.tracker.stats().logically_handled, 4);
    assert_eq!(
        audible.requests,
        [28, 56, 84, 112].map(|tick| Request {
            tick,
            kind: MotionSoundKind::FootstepWalk,
            material: Some(MATERIAL),
        })
    );
}
