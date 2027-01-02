use super::*;
use crate::{
    network::{
        Request, Room,
        tests::{ids, neutral, rules},
    },
    protocol::DATAGRAM,
    session_save::group::Binding,
};
use native_engine::{Simulator, inventory::actor::Scenario, simulation::Presses};
use serde_json::json;

struct Play {
    room: Room,
    sim: Simulator,
    peer: Participant,
    seat: usize,
    shared: Shared,
    sent: Vec<(u64, Command)>,
    corrections: Corrections,
    skip: Option<u64>,
}

impl Play {
    fn new(source: &[u8], seat: usize, lease: u64) -> Self {
        let active = Binding::new(source)
            .unwrap()
            .start_in(&ids(), 2, None)
            .unwrap();
        Self {
            room: Room::new(active, lease.try_into().unwrap()).unwrap(),
            sim: Simulator::new(1).unwrap(),
            peer: Participant::new(ids()[seat], Arc::new(Scenario::load(source).unwrap()), None)
                .unwrap(),
            seat,
            shared: Shared::new(),
            sent: Vec::new(),
            corrections: Corrections::default(),
            skip: None,
        }
    }

    fn image(&self) -> SeatImage {
        let Status::Playing(f) = &self.shared.status else {
            panic!("expected a playable frame")
        };
        f.image.clone()
    }
    fn submit(&mut self, now: u64, cmd: Command) {
        self.shared.submit(&self.image(), cmd, now).unwrap();
    }
    fn poll(&mut self, now: u64) {
        self.poll_at(now, now);
    }
    fn poll_at(&mut self, after_receive: u64, taking_input: u64) {
        self.poll_filtered(after_receive, taking_input, true);
    }
    fn poll_filtered(&mut self, after_receive: u64, taking_input: u64, request_state: bool) {
        let now = self.shared.input.plan_at(after_receive);
        let mut packets = Vec::new();
        let at = self.peer.mirror().and_then(|m| m.respawned_at());
        self.peer
            .dispatch(
                now,
                |_, view| self.shared.next(now, taking_input, view, at),
                |b| {
                    packets.push(b.to_vec());
                    Ok(())
                },
            )
            .unwrap();
        for packet in packets {
            let request = Request::decode(&packet);
            // Drop entire pulls before the host starts a frozen transfer.
            // Keep the command clock and acknowledgements running.
            if !request_state && request.is_none() {
                continue;
            }
            if let Some(Request::Play { tick, command, .. }) = request {
                assert!(command.valid_explicit());
                self.sent.push((tick, command));
                if Some(tick) == self.skip {
                    continue;
                }
            }
            let mut answer = [0; DATAGRAM];
            let n = self
                .room
                .datagram(ids()[self.seat], &packet, &mut answer)
                .unwrap()
                .unwrap();
            self.peer.receive(&answer[..n]).unwrap();
        }
        let correction = self.peer.project().unwrap();
        self.corrections.record(correction);
        self.shared
            .publish(Shared::frame(&self.peer, correction, self.corrections));
    }
    fn step(&mut self, now: u64) {
        self.poll(now);
        self.room.step(&self.sim).unwrap();
    }
    fn finish(mut self) {
        self.peer.finish().unwrap();
        self.room.finish().unwrap();
    }
}

#[test]
fn one_clock_per_connection_keeps_motion_and_a_single_jump_under_slow_or_fast_presentation() {
    for rate in [8, 10, 12, 15, 20, 30, 60, 144] {
        let mut play = Play::new(&rules(), 0, 2);
        let mut at = 0_u64;
        let mut jumps = 0;
        let mut running = false;
        for now in 0..=210 {
            while at * 60 <= now * rate {
                if now >= 30 {
                    let moving = at >= rate && at < 3 * rate;
                    let jump = at == 2 * rate;
                    play.submit(
                        now,
                        Command {
                            axes: [0, if moving { 1000 } else { 0 }],
                            jump,
                            ..neutral()
                        },
                    );
                }
                at += 1;
            }
            play.step(now);
            if now >= 30 {
                assert!(play.peer.ready_for_input(), "{rate} Hz tick {now}");
            }
            let img = play.room.active().game().snapshot(0).unwrap();
            let airborne = img.position[1] > 0.001;
            if airborne && !running {
                jumps += 1;
            }
            running = airborne;
        }
        assert_eq!(jumps, 1, "{rate} Hz");
        let moves: Vec<_> = play
            .sent
            .iter()
            .filter_map(|(t, c)| (c.axes == [0, 1000]).then_some(*t))
            .collect();
        let pressed: Vec<_> = play
            .sent
            .iter()
            .filter_map(|(t, c)| c.jump.then_some(*t))
            .collect();
        assert_eq!(moves, (65..185).collect::<Vec<_>>(), "{rate} Hz");
        assert_eq!(pressed, [125]);
        let stats = play.peer.delivery();
        assert_eq!((stats.late, stats.early, stats.duplicate), (0, 0, 0));
        assert!(stats.accepted >= 195);
        assert!(play.room.active().game().snapshot(0).unwrap().position[2] < -8.);
        play.finish();
    }
}

#[test]
fn a_short_press_survives_two_polls_with_no_new_command_date() {
    let mut p = Play::new(&rules(), 0, 60);
    for now in 0..=52 {
        if now % 4 == 0 || now > 36 {
            p.poll(now);
        }
        if now == 36 {
            assert_eq!(p.peer.last_command(), Some(41));
            // Three presentation passes can land on the same connection
            // tick. Neither extra pass has a new date to spend yet.
            for sample in [
                Command {
                    primary: true,
                    jump: true,
                    ..neutral()
                },
                neutral(),
            ] {
                p.submit(now, sample);
                p.poll(now);
                assert_eq!(p.peer.last_command(), Some(41));
            }
        }
        p.room.step(&p.sim).unwrap();
    }
    let changes: Vec<_> = p
        .sent
        .iter()
        .filter_map(|(t, c)| {
            let e = c.presses.unwrap();
            (c.jump || e.primary || e.primary_released || c.primary).then_some((
                *t,
                c.jump,
                e.primary,
                e.primary_released,
                c.primary,
            ))
        })
        .collect();
    assert_eq!(changes, [(42, true, true, true, false)]);
    assert!(p.room.active().game().snapshot(0).unwrap().position[1] > 0.1);
    p.finish();
}

fn flasks() -> Vec<u8> {
    let mut profile: serde_json::Value = serde_json::from_slice(&rules()).unwrap();
    profile["items"] = json!([
        {"id":2,"kind":337,"quality":51,"water":1,"place":{"page":2,"cell":[0,0]}},
        {"id":7,"kind":337,"quality":87,"water":2,"place":{"page":2,"cell":[2,0]}}
    ]);
    profile["shortcuts"] = json!([null, 2, 7, null, null, null, null, null]);
    serde_json::to_vec(&profile).unwrap()
}

fn switched(seat: usize) -> (Play, SeatImage, SeatImage) {
    let mut p = Play::new(&flasks(), seat, 60);
    for t in 0..=55 {
        if t == 15 {
            p.submit(
                t,
                Command {
                    slot: Some(3),
                    ..neutral()
                },
            );
        }
        p.step(t);
    }
    let first = p.image();
    for t in 56..115 {
        if t == 56 {
            p.submit(
                t,
                Command {
                    slot: Some(4),
                    ..neutral()
                },
            );
        }
        p.step(t);
    }
    let second = p.image();
    let expected = [[2, 7], [8, 9]][seat];
    for (state, id) in [(&first, expected[0]), (&second, expected[1])] {
        let seat = state.local();
        assert_eq!(seat.actor().ready_target(&seat.life), Some(id));
    }
    (p, first, second)
}

#[test]
fn a_tap_uses_the_rendered_hand_even_if_multiple_new_images_have_arrived() {
    for seat in 0..2 {
        let (mut p, a, b) = switched(seat);
        let first = a.local().actor().held().unwrap();
        let second = b.local().actor().held().unwrap();
        let down = Command {
            primary: true,
            ..neutral()
        };
        p.shared.submit(&a, down, 115).unwrap();
        p.shared.submit(&a, neutral(), 115).unwrap();
        for now in 115..=300 {
            if now == 140 {
                p.submit(now, down);
                p.submit(now, neutral());
            }
            p.step(now);
            let host = p.room.active().game().snapshot(seat).unwrap();
            assert_eq!(host.revision, u64::from(now + 1 >= 149));
            assert_eq!(
                host.using,
                (149..288).contains(&(now + 1)).then_some(second)
            );
            assert_eq!(
                p.room.active().game().snapshot(1 - seat).unwrap().revision,
                0
            );
        }
        let taps: Vec<_> = p
            .sent
            .iter()
            .filter_map(|(t, cmd)| {
                let e = cmd.presses.unwrap();
                e.primary
                    .then_some((*t, e.hand, e.primary_released, cmd.primary))
            })
            .collect();
        assert_eq!(
            taps,
            [
                (120, Some(first), true, false),
                (145, Some(second), true, false)
            ]
        );
        assert_eq!(a.local().actor().held(), Some(first));
        assert_eq!(b.local().actor().state.item(second).unwrap().quality, 87);
        assert_eq!(
            p.image()
                .local()
                .actor()
                .state
                .item(second)
                .unwrap()
                .quality,
            100
        );
        p.finish();
    }
}

mod actions;
mod edges;
mod focus;
mod ground;
mod life;
mod live;
mod timing;

#[test]
fn the_input_waits_for_a_new_date_while_clock_probes_confirm_a_stopped_host() {
    for primary in [true, false] {
        let mut p = Play::new(&rules(), 0, 60);
        for t in 0..36 {
            p.step(t);
        }
        p.poll(36);
        let at = p.peer.last_command();
        assert_eq!(at, Some(41));
        p.submit(
            42,
            Command {
                primary,
                secondary: !primary,
                jump: true,
                ..neutral()
            },
        );
        p.poll(42);
        assert_eq!(p.peer.last_command(), at);
        p.submit(
            43,
            Command {
                yaw: 100,
                ..neutral()
            },
        );
        p.poll(43);
        assert_eq!(p.peer.last_command(), at);
        assert_eq!(p.room.active().game().tick(), 36);
        for t in 44..=70 {
            p.step(t);
        }
        let edges: Vec<_> = p
            .sent
            .iter()
            .filter_map(|(tick, cmd)| {
                let e = cmd.presses.unwrap();
                (cmd.jump || e.primary || e.primary_released || e.secondary || e.secondary_released)
                    .then_some((*tick, *cmd))
            })
            .collect();
        assert_eq!(edges.len(), 1);
        let (tick, c) = edges[0];
        assert!(tick > 41);
        assert!(c.jump && !c.primary && !c.secondary);
        assert_eq!(c.presses, actions::tap(primary).presses);
        assert_eq!(c.yaw, 0);
        assert_eq!(p.sent.last().unwrap().1.yaw, 100);
        assert!(p.room.active().game().snapshot(0).unwrap().position[1] > 0.3);
        assert_eq!(p.peer.delivery().late, 0);
        p.finish();
    }
}

#[test]
fn the_connection_counts_a_lost_jump_once_even_if_the_display_misses_or_repeats_a_frame() {
    let mut p = Play::new(&rules(), 0, 60);
    p.skip = Some(45);
    let mut corrected = Vec::new();
    let mut distance = 0.;
    let mut frames = vec![];
    for now in 0..135 {
        if now >= 30 {
            p.submit(
                now,
                Command {
                    jump: now == 40,
                    ..neutral()
                },
            );
        }
        p.step(now);
        if let Status::Playing(f) = &p.shared.status {
            if let Some([x, y, z]) = f.correction.and_then(|c| c.displacement)
                && [x, y, z] != [0.; 3]
            {
                assert_eq!([x, z], [0.; 2]);
                assert!((y + 0.7303387).abs() < 1e-6);
                corrected.push(now);
                distance = x.hypot(y).hypot(z);
            }
            assert_eq!(f.corrections.count, u64::from(now >= 47));
            assert_eq!(f.corrections.max_distance, distance);
            frames.push((now, Arc::clone(f)));
        }
    }
    assert_eq!(corrected, [47]);
    let at = corrected[0];
    for visits in [0, 1, 3] {
        let mut counters = Corrections::default();
        for (now, f) in &frames {
            for _ in 0..if *now == at { visits } else { 1 } {
                counters = f.corrections;
            }
        }
        assert_eq!(
            counters,
            Corrections {
                count: 1,
                max_distance: distance
            }
        );
    }
    println!("single lost jump, correction on {at}, distance {distance}");
    p.finish();
}

mod digits;
