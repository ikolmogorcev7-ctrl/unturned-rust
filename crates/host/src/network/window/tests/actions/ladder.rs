//! F is aimed from the predicted eye. The host chooses whether to turn
//! the player towards the ladder, while the window has already sent W.
use super::*;
use native_engine::{
    ground::DropWorld,
    ladder::{LadderVolume, target_ladder},
    simulation::{LocalSeat, TurnInput},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Absolute,
    Aligned,
    LostF,
    ShortStep,
    Gap,
}

const START: f32 = 0.7445508;
const SIDE: [i16; 2] = [1000, 0];
const WALK: [i16; 2] = [0, 1000];

fn profile() -> Vec<u8> {
    let mut profile: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    profile["geometry"] = json!({"spawn":[START,0.,1.075],
        "terrain":{"origin":[-4.,-4.],"spacing":1.,"dimensions":[9,9],"heights":vec![0.;81]},
        "box_colliders":[],"triangle_colliders":[],
        "ladders":[{"anchor":[0.,2.,0.],"center":[0.,2.,0.],"half_extents":[0.575,0.075,2.],
            "axes":[[1.,0.,0.],[0.,0.,1.],[0.,1.,0.]]}]});
    serde_json::to_vec(&profile).unwrap()
}

fn host(p: &Play, scenario: &Scenario) -> LocalSeat {
    p.room
        .active()
        .game()
        .observation(ids()[p.seat])
        .unwrap()
        .personal
        .install(scenario)
        .unwrap()
}

fn frame(p: &Play) -> &Frame {
    let Status::Playing(f) = &p.shared.status else {
        panic!("no playing frame")
    };
    f
}

fn close(got: [f32; 3], want: [f32; 3]) {
    assert!(
        got.into_iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5),
        "{got:?} != {want:?}"
    );
}

fn aim(pose: &PredictedMotion, ladders: &[LadderVolume]) -> Option<u16> {
    let ray = TurnInput::looking(-60_f32.to_radians(), 0.)
        .sight(pose.player(), pose.life(), None, None, DropWorld::default())
        .view;
    close(ray.direction.to_array(), [-0.8660254, 0., -0.5]);
    let hit = target_ladder(
        ladders,
        ray.eye.to_array(),
        ray.direction.to_array(),
        ray.reach(),
    )?;
    close(hit.point, [-0.5375, 1.75, 0.075]);
    Some(hit.ladder_index.try_into().unwrap())
}

// Distances per tick on the flat floor and in free fall. Six W commands
// never reach the air speed cap. Each air impulse contributes 0.01 m on
// its own turn and on each subsequent turn, including after a change of yaw.
fn expected(case: Case, turn: bool, tick: u64) -> ([f32; 3], i16, bool) {
    let n = (tick - 148) as f32;
    let delta = if turn && tick >= 150 { 500 } else { 0 };
    if case == Case::Aligned {
        return ([0., 1.15 + 0.0375 * n, 0.5], delta, true);
    }
    let yaw = -6000 + delta;
    let advance = |[x, y, z]: [f32; 3], distance: f32, degrees: f32| {
        let (s, c) = degrees.to_radians().sin_cos();
        [x + distance * s, y, z - distance * c]
    };
    let degrees = f32::from(yaw) / 100.;
    if matches!(case, Case::LostF | Case::ShortStep) {
        let x = if case == Case::LostF {
            1.1945508
        } else {
            1.1195508
        };
        let start = [x, 0., 1.075];
        if tick == 148 {
            // Missing F keeps the previous D view. Rejected F still turns.
            return (start, if case == Case::LostF { 0 } else { -6000 }, false);
        }
        let first = advance(start, 0.075, -60.);
        return (advance(first, 0.075 * (n - 1.), degrees), yaw, false);
    }

    // Characterization of the current bug. Replace this branch after
    // correcting the look carried by W across a successful attachment.
    let gap = case == Case::Gap;
    if tick == 148 || (gap && tick == 149) {
        return ([0., 1.15, 0.5], 0, true);
    }
    let falling = if gap { n - 1. } else { n };
    let sum = falling * (falling + 1.) * 0.5;
    let first = if gap { 0. } else { falling };
    let feet = [0., 1.15 - (29.43 / 3600.) * sum, 0.5];
    let from = advance(feet, first * 0.01, -60.);
    (advance(from, (sum - first) * 0.01, degrees), yaw, false)
}

fn check_pose(pose: &PredictedMotion, case: Case, turn: bool) {
    let (position, yaw, climbing) = expected(case, turn, pose.tick());
    let look = pose.view();
    assert_eq!(
        (
            look.yaw,
            look.pitch,
            look.third_person,
            pose.player().is_climbing()
        ),
        (yaw, 0, false, climbing),
        "{case:?} turn={turn} tick={}",
        pose.tick()
    );
    close(pose.player().position, position);
}

fn check_delivery(p: &Play, case: Case, turn: bool, before: u64) {
    // All copies are recorded by Play before it drops a selected date.
    let lost = u64::from(p.skip.is_some());
    let delivery = p.peer.delivery();
    assert_eq!(delivery.accepted - before, 13 - lost);
    assert_eq!(
        (delivery.late, delivery.early, delivery.duplicate),
        (0, 0, 0)
    );
    for tick in 142..=154 {
        let mut copies = p.sent.iter().filter(|(t, _)| *t == tick).map(|(_, c)| c);
        let first = copies.next().unwrap();
        let yaw = if case == Case::Aligned { 0 } else { -6000 };
        let want = match tick {
            142..=147 => (SIDE, 0, None),
            148 => ([0, 0], -6000, Some(0)),
            _ => (WALK, yaw + if turn && tick >= 150 { 500 } else { 0 }, None),
        };
        assert_eq!(
            (first.axes, first.yaw, first.ladder_target),
            want,
            "command {tick}"
        );
        let mut count = 1;
        for retry in copies {
            assert_eq!(retry, first);
            count += 1;
        }
        assert_eq!(
            count,
            if p.skip == Some(tick) { 6 } else { 1 },
            "copies {tick}"
        );
    }
}

fn approach(p: &mut Play, ladders: &[LadderVolume]) -> u64 {
    for now in 0..137 {
        p.step(now);
    }
    assert_eq!(p.peer.last_command(), Some(141));
    let before = p.peer.delivery().accepted;
    p.submit(
        137,
        Command {
            axes: SIDE,
            ..neutral()
        },
    );
    for now in 137..=142 {
        p.step(now);
    }
    let shown = frame(p);
    let pose = shown.motion.as_ref().unwrap();
    let image = shown.image.clone();
    assert_eq!(
        (image.local().id, image.local().tick, pose.tick()),
        (ids()[p.seat], 140, 147)
    );
    assert_eq!(pose.view().yaw, 0);
    close(image.local().player.position, [START, 0., 1.075]);
    close(pose.player().position, [1.1945508, 0., 1.075]);
    assert_eq!(aim(&image.local().motion(), ladders), None);
    let ladder_target = aim(pose, ladders);
    assert_eq!(ladder_target, Some(0));

    p.shared
        .submit(
            &image,
            Command {
                yaw: wire(-60_f32.to_radians()),
                ladder_target,
                ..neutral()
            },
            143,
        )
        .unwrap();
    before
}

fn wire(angle: f32) -> i16 {
    TurnInput::wire_angles(angle, 0.).unwrap()[0]
}

fn check_execution(
    p: &Play,
    scenario: &Scenario,
    ladders: &[LadderVolume],
    case: Case,
    turn: bool,
    tick: u64,
) {
    let actual = host(p, scenario);
    assert_eq!((actual.id, actual.tick), (ids()[p.seat], tick));
    if tick == 147 {
        // At z=0.075 the oblique ray crosses x=-0.5375 after six
        // steps or x=-0.6125 after five. The left edge is x=-0.575.
        let short = case == Case::ShortStep;
        let x = if short { 1.1195508 } else { 1.1945508 };
        close(actual.player.position, [x, 0., 1.075]);
        assert_eq!(actual.view().yaw, 0);
        assert!(!actual.player.is_climbing());
        assert_eq!(aim(&actual.motion(), ladders).is_some(), !short);
        return;
    }
    check_pose(&actual.motion(), case, turn);
    if matches!(tick, 148..=150 | 154) {
        let f = frame(p);
        let projected = f.motion.as_ref().unwrap();
        println!(
            concat!(
                "id={:?} {:?} turn={} t={} host={:?} yaw={} climb={} ",
                "image={} prediction={} at={:?} yaw={} climb={}"
            ),
            actual.id,
            case,
            turn,
            tick,
            actual.player.position,
            actual.view().yaw,
            actual.player.is_climbing(),
            f.image.local().tick,
            projected.tick(),
            projected.player().position,
            projected.view().yaw,
            projected.player().is_climbing()
        );
    }
}

fn run(seat: usize, case: Case, turn: bool) {
    let source = profile();
    let scenario = Scenario::load(&source).unwrap();
    let map = scenario.geometry().unwrap().clone().build().unwrap();
    let mut p = Play::new(&source, seat, 60);
    p.skip = match case {
        Case::ShortStep => Some(147),
        Case::LostF => Some(148),
        Case::Gap => Some(149),
        _ => None,
    };
    let before = approach(&mut p, &map.ladders);
    let mut angle = -60_f32.to_radians();
    for now in 143..154 {
        // Press W once. A later relative turn is an actual new sample.
        // Aligned is the control with the correct facing already supplied.
        if now == 144 || (now == 145 && turn) {
            assert_eq!(p.image().local().tick, 142);
            if now == 144 && case == Case::Aligned {
                angle = 0.;
            }
            if now == 145 {
                angle += 5_f32.to_radians();
            }
            p.submit(
                now,
                Command {
                    axes: WALK,
                    yaw: wire(angle),
                    ..neutral()
                },
            );
        }
        p.step(now);
        let f = frame(&p);
        assert_eq!(f.submitted, Some(now + 5));
        let projected = f.motion.as_ref().unwrap();
        assert_eq!(projected.tick(), now + 5);
        if now < 149 {
            assert_eq!(
                f.image.local().tick,
                [142, 142, 144, 144, 146, 146][(now - 143) as usize]
            );
            let steps = (now - 143) as f32;
            // Manual entry is not predicted. W starts along the local look.
            let initial = if case == Case::Aligned {
                0_f32
            } else {
                -60_f32
            }
            .to_radians();
            let first = steps.min(1.);
            let straight = |a: f32, b: f32| 0.075 * (first * a + (steps - first) * b);
            close(
                projected.player().position,
                [
                    1.1945508 + straight(initial.sin(), angle.sin()),
                    0.,
                    1.075 - straight(initial.cos(), angle.cos()),
                ],
            );
            assert!(!projected.player().is_climbing());
            assert_eq!(projected.view().yaw, wire(angle));
        }
        if now == 149 {
            check_delivery(&p, case, turn, before);
            assert_eq!(f.image.local().tick, 148);
            check_pose(&f.image.local().motion(), case, turn);
            // At the first confirmed F, prediction still has W149 even
            // when its last retry went missing. The host can lag one step.
            let replay = if case == Case::Gap {
                Case::Absolute
            } else {
                case
            };
            check_pose(projected, replay, turn);
        }
        if now >= 146 {
            check_execution(&p, &scenario, &map.ladders, case, turn, now + 1);
        }
    }
    p.step(154);
    p.poll(155);
    assert_eq!(p.image().local().tick, 154);
    check_pose(&p.image().local().motion(), case, turn);
    p.finish();
}

#[test]
fn absolute_look_sent_before_confirmation_breaks_climb_on_the_first_walk() {
    for seat in 0..2 {
        for turn in [false, true] {
            run(seat, Case::Absolute, turn);
        }
    }
}

#[test]
fn a_gap_preserves_the_entry_until_the_next_absolute_walk() {
    for seat in 0..2 {
        for turn in [false, true] {
            run(seat, Case::Gap, turn);
        }
    }
}

#[test]
fn an_aligned_walk_keeps_climbing() {
    for seat in 0..2 {
        for turn in [false, true] {
            run(seat, Case::Aligned, turn);
        }
    }
}

#[test]
fn lost_or_missed_entry_does_not_align_the_next_walk() {
    for seat in 0..2 {
        for turn in [false, true] {
            run(seat, Case::LostF, turn);
            run(seat, Case::ShortStep, turn);
        }
    }
}
mod angles;
