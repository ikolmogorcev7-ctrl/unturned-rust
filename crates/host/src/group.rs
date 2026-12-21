//! Explicit loopback seats. Seat order determines the winner of simultaneous
//! claims, independently of datagram arrival order or worker count.
use super::{Args, Inbox, Instant, Scenario, Simulator, SocketAddr, Udp, World};
use native_engine::simulation::{Command, Roster, clock};

pub(super) fn parse(text: &str) -> Result<(SocketAddr, SocketAddr), String> {
    let (a, b) = text.split_once('=').ok_or("expected LISTEN=PEER")?;
    Ok((
        a.parse().map_err(|_| "invalid listen endpoint")?,
        b.parse().map_err(|_| "invalid peer endpoint")?,
    ))
}

pub(super) fn run(
    args: &Args,
    sim: &Simulator,
    rules: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let first = args.listen.zip(args.peer).ok_or("missing first seat")?;
    let addresses: Vec<_> = std::iter::once(first)
        .chain(args.extra_seat.iter().copied())
        .collect();
    let scenario = Scenario::load_detailed(rules)
        .map_err(|e| format!("Invalid profile {}: {e}", args.rules.display()))?;
    let n = addresses.len();
    let mut group = Roster::new(World::demo(42, 0), &scenario, n)
        .map_err(|e| format!("Invalid seats or missing ground rules {e:?}"))?;
    let snapshots = |g: &Roster| {
        (0..n)
            .map(|i| g.snapshot(i).expect("configured seat"))
            .collect::<Vec<_>>()
    };
    let mut udp = Udp::group(&addresses, &snapshots(&group))?;
    let mut queues: Vec<Inbox> = (0..n).map(|_| Inbox::default()).collect();
    let mut commands = vec![Command::default(); n];
    let start = Instant::now();
    for tick in 1..=args.ticks {
        std::thread::sleep(
            (start + clock::deadline(tick)).saturating_duration_since(Instant::now()),
        );
        for ((peer, inbox), command) in udp.peers().iter().zip(&mut queues).zip(&mut commands) {
            peer.drain(group.tick(), inbox);
            *command = inbox.take(tick);
        }
        group
            .step(sim, tick, &commands)
            .map_err(|e| format!("Tick {tick} rejected {e:?}"))?;
        if tick < args.ticks {
            for (i, peer) in udp.peers().iter().enumerate() {
                peer.publish(&group.snapshot(i).expect("configured seat"));
            }
        }
    }
    let final_frames = snapshots(&group);
    let output = serde_json::to_string(&final_frames)?;
    udp.finish_all(final_frames)?;
    for (i, (peer, q)) in udp.peers().iter().zip(&queues).enumerate() {
        peer.report(i, q);
    }
    println!("{output}");
    Ok(())
}
