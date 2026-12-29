//! Explicit loopback seats. Seat order determines the winner of simultaneous
//! claims, independently of datagram arrival order or worker count.
use super::{Args, Inbox, Instant, Simulator, SocketAddr, Udp};
use native_engine::simulation::{Command, PlayerId, Roster, clock};
use native_host::{
    outputs::Plan,
    save::Writer,
    session_save::group::{Active, Binding},
};
use std::path::Path;

mod live;

type Address = (SocketAddr, SocketAddr);

/// Return endpoints in saved turn order. Never silently give a newly
/// connected peer the previous occupant's items by position alone.
fn route(
    saved: &[PlayerId],
    requested: &[PlayerId],
    addresses: &[Address],
) -> std::io::Result<Vec<Address>> {
    let mismatch = || std::io::Error::other("group player ids do not match the checkpoint");
    if saved.len() != requested.len() || requested.len() != addresses.len() {
        return Err(mismatch());
    }
    saved
        .iter()
        .map(|id| {
            requested
                .iter()
                .position(|v| v == id)
                .map(|pos| addresses[pos])
                .ok_or_else(mismatch)
        })
        .collect()
}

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
    plan: Plan,
) -> Result<(), Box<dyn std::error::Error>> {
    let first = args.listen.zip(args.peer).ok_or("missing first seat")?;
    let addresses: Vec<_> = std::iter::once(first)
        .chain(args.extra_seat.iter().copied())
        .collect();
    let n = addresses.len();
    let dest = args.checkpoint.as_deref().or(args.save.as_deref());
    if (args.resume.is_some() || dest.is_some() || !args.player_id.is_empty())
        && args.player_id.len() != n
    {
        return Err("group persistence requires exactly one --player-id per seat".into());
    }
    let binding = Binding::new(rules)?;
    let mut group = match args.resume.as_deref() {
        Some(path) => binding.open_in(path, args.regions.as_deref())?,
        None => binding.start_in(&args.player_id, n, args.regions.as_deref())?,
    };
    let addresses = match group.game().player_ids() {
        Some(order) => route(order, &args.player_id, &addresses)?,
        None => addresses,
    };
    let mut writer = Writer::from_plan(plan);
    group.game().checked_end_tick(args.ticks)?;
    let snapshots = |g: &Roster| {
        (0..n)
            .map(|i| g.snapshot(i).expect("configured seat"))
            .collect::<Vec<_>>()
    };
    if let Some(timeout) = args.local_room {
        let mut group = live::run(args, sim, group, &addresses, timeout, |g, step| {
            autosave(g, step, args, &binding, &mut writer)
        })
        .map_err(|error| crate::finish_previous(error, &mut writer))?;
        let output = serde_json::to_string(&snapshots(group.game()))?;
        finish(Ok(()), &mut writer, &binding, dest, &mut group)?;
        println!("{output}");
        return Ok(());
    }
    let mut udp = Udp::group(&addresses, &snapshots(group.game()))?;
    let mut queues: Vec<Inbox> = (0..n).map(|_| Inbox::default()).collect();
    let mut commands = vec![Command::default(); n];
    let start = Instant::now();
    for step in 1..=args.ticks {
        let tick = group.game().tick() + 1;
        std::thread::sleep(
            (start + clock::deadline(step)).saturating_duration_since(Instant::now()),
        );
        for ((peer, inbox), command) in udp.peers().iter().zip(&mut queues).zip(&mut commands) {
            peer.drain(group.game().tick(), inbox);
            *command = inbox.take(tick);
        }
        if let Err(error) = group.step(sim, tick, &commands) {
            let failure = super::rejected(error, finish_regions(&mut group));
            return Err(crate::finish_previous(failure, &mut writer).into());
        }
        autosave(&group, step, args, &binding, &mut writer)?;
        if step < args.ticks {
            for (i, peer) in udp.peers().iter().enumerate() {
                peer.publish(&group.game().snapshot(i).expect("configured seat"));
            }
        }
    }
    let final_frames = snapshots(group.game());
    let output = serde_json::to_string(&final_frames)?;
    let network = udp.finish_all(final_frames);
    for (i, (peer, q)) in udp.peers().iter().zip(&queues).enumerate() {
        peer.report(i, q);
    }
    finish(network, &mut writer, &binding, dest, &mut group)?;
    println!("{output}");
    Ok(())
}

fn autosave(
    group: &Active,
    step: u64,
    args: &Args,
    binding: &Binding,
    writer: &mut Writer,
) -> std::io::Result<()> {
    if let Some(path) = args.checkpoint.as_deref().or(args.save.as_deref())
        && step < args.ticks
        && step.is_multiple_of(args.checkpoint_interval)
        && !writer.busy()
    {
        group.submit(binding, writer, path.to_owned())?;
    }
    Ok(())
}

fn finish_regions(group: &mut Active) -> std::io::Result<()> {
    let result = group.finish();
    if let Some((stats, work)) = group.region_stats() {
        super::log_region_io(stats, work);
    }
    result
}

fn finish(
    network: std::io::Result<()>,
    writer: &mut Writer,
    binding: &Binding,
    dest: Option<&Path>,
    group: &mut Active,
) -> Result<(), Box<dyn std::error::Error>> {
    let regions = finish_regions(group);
    let publish = (|| {
        writer.finish()?;
        if let Some(path) = dest {
            group.submit(binding, writer, path.to_owned())?;
        }
        writer.finish()
    })();
    super::report_shutdown(network, regions, publish)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use serde_json::json;
    use std::{fs, io};

    fn people() -> [PlayerId; 2] {
        [500, 101].map(|i| PlayerId::new(i).unwrap())
    }
    fn pairs() -> [Address; 2] {
        [
            "127.0.0.1:8000=127.0.0.1:8001",
            "127.0.0.1:8002=127.0.0.1:8003",
        ]
        .map(|s| parse(s).unwrap())
    }
    fn rules() -> Vec<u8> {
        serde_json::to_vec(&json!({"schema":1,"hands":{"page":2,"size":[3,1]},"nearby":{"page":8,"size":[8,3]},
            "catalog":[{"definition":{"id":13,"size":[1,1]},"usable":false,
                        "ground":{"half":[0.05,0.05,0.05],"center":[0,0,0],"height":0.18,"pivot":[0,0,0]}}],
            "items":[{"id":1,"kind":13,"place":{"page":2,"cell":[0,0]}}],
            "shortcuts":[null,null,null,null,null,null,null,null]})).unwrap()
    }
    #[test]
    fn addresses_follow_the_saved_players_not_the_current_endpoint_order() {
        let ids = people();
        let endpoints = pairs();
        assert_eq!(route(&ids, &ids, &endpoints).unwrap(), endpoints);
        let mut swapped = ids;
        swapped.reverse();
        assert_eq!(
            route(&ids, &swapped, &endpoints).unwrap(),
            [endpoints[1], endpoints[0]]
        );
        for request in [
            vec![],
            vec![ids[0]],
            vec![ids[0]; 2],
            vec![ids[0], PlayerId::new(1).unwrap()],
        ] {
            assert!(route(&ids, &request, &endpoints).is_err());
        }
    }

    #[test]
    fn missing_ids_do_not_open_a_group_slot_or_start_the_server() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("group.json");
        let sim = Simulator::new(1).unwrap();
        for flag in ["--save", "--resume", "--checkpoint"] {
            for ids in [vec![], vec!["500"], vec!["500", "101", "900"]] {
                let args = Args::try_parse_from(
                    [
                        "host",
                        "--rules",
                        "rules.json",
                        "--listen",
                        "127.0.0.1:1000",
                        "--peer",
                        "127.0.0.1:1001",
                        "--extra-seat",
                        "127.0.0.1:1002=127.0.0.1:1003",
                        flag,
                        path.to_str().unwrap(),
                    ]
                    .into_iter()
                    .chain(ids.into_iter().flat_map(|id| ["--player-id", id])),
                )
                .unwrap();
                let err = run(&args, &sim, &rules(), Plan::default())
                    .unwrap_err()
                    .to_string();
                assert!(err.contains("one --player-id"), "{err}");
                assert!(!path.exists());
            }
        }
        assert!(
            Args::try_parse_from(["host", "--rules", "rules.json", "--player-id", "0"]).is_err()
        );
    }
    #[test]
    fn last_udp_failure_keeps_a_recoverable_group_or_reports_both_errors() {
        let temp = tempfile::tempdir().unwrap();
        let sim = Simulator::new(1).unwrap();
        let binding = Binding::new(&rules()).unwrap();
        let mut r = binding.start_in(&people(), 2, None).unwrap();
        r.step(&sim, 1, &[Command::default(); 2]).unwrap();
        for collision in [false, true] {
            let path = temp.path().join(collision.to_string());
            if collision {
                fs::write(&path, b"other").unwrap();
            }
            let err = finish(
                Err(io::Error::other("udp stopped")),
                &mut Writer::default(),
                &binding,
                Some(&path),
                &mut r,
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("UDP: udp stopped"), "{err}");
            assert_eq!(err.contains("save:"), collision, "{err}");
            if collision {
                assert_eq!(fs::read(path).unwrap(), b"other");
            } else {
                let opened = binding.open(&path).unwrap();
                assert_eq!(opened.tick(), 1);
                assert_eq!(opened.player_ids(), Some(people().as_slice()));
            }
        }
    }
}
