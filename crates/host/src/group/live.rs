//! One operator-assigned loopback socket per saved player. This finite
//! runner publishes turns by request. The final result goes to the slot
//! and stdout after shutdown, without an extra simulation step.
use super::{Active, Address, Args, Instant, Simulator, clock, finish_regions};
use native_host::network::{LocalHost, Room, Route, Traffic};
use std::{io, num::NonZeroU64};

pub(super) fn run(
    args: &Args,
    sim: &Simulator,
    group: Active,
    addresses: &[Address],
    timeout: u64,
    mut checkpoint: impl FnMut(&Active, u64) -> io::Result<()>,
) -> io::Result<Active> {
    let ids = group
        .game()
        .player_ids()
        .ok_or_else(|| io::Error::other("missing group identity"))?;
    let routes: Vec<_> = ids
        .iter()
        .copied()
        .zip(addresses)
        .map(|(player, &(listen, peer))| Route {
            player,
            listen,
            peer,
        })
        .collect();
    let timeout =
        NonZeroU64::new(timeout).ok_or_else(|| io::Error::other("missing local timeout"))?;
    let mut socket = LocalHost::bind(Room::new(group, timeout)?, &routes)?;
    let bound = routes
        .iter()
        .map(|r| socket.local_addr(r.player).map(|local| (r.player, local)))
        .collect::<io::Result<Vec<_>>>()?;
    let tick = socket.room().active().game().tick();
    eprintln!(
        "local-room {}",
        serde_json::json!({"tick":tick,"end":tick+args.ticks,"seats":bound})
    );
    let start = Instant::now();
    let mut sum = Traffic::default();
    let play = (|| -> io::Result<()> {
        for step in 1..=args.ticks {
            std::thread::sleep(
                (start + clock::deadline(step)).saturating_duration_since(Instant::now()),
            );
            let catching_up = clock::due(start.elapsed(), step - 1, 2).steps > 1;
            let net = socket.poll_before_step(catching_up)?;
            sum.received += net.received;
            sum.malformed += net.malformed;
            sum.replies += net.replies;
            sum.lost += net.lost;
            socket.step(sim)?;
            checkpoint(socket.room().active(), step)?;
        }
        Ok(())
    })();
    let mut group = socket.into_active();
    if let Err(error) = play {
        return Err(crate::rejected(error, finish_regions(&mut group)));
    }
    eprintln!(
        "local-traffic {}",
        serde_json::json!({
            "received":sum.received, "replies":sum.replies, "malformed":sum.malformed, "lost":sum.lost
        })
    );
    Ok(group)
}
