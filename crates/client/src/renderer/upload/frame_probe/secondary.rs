//! Headless GPU-077. The caller owns the queue and both primary buffers.
//! Each job exclusively borrows one secondary pool for the current slot.
#[path = "secondary/commands.rs"]
mod commands;
#[path = "secondary/measure.rs"]
mod measure;
// Reuse the GPU-076 builder verbatim. Its private constructor enters
// super::compare, which selects this probe's workload in this module.
#[expect(
    clippy::duplicate_mod,
    reason = "The frozen GPU-076 builder calls super::compare directly, with no injectable callback"
)]
#[path = "pipeline.rs"]
mod pipeline;

use super::{BYTES, Context, Device, EXTENT, FORMAT, FULL, Frame, Profile, Result, SMOKE, vk};
use measure::compare;
use native_engine::workers::Workers;
use std::{
    ffi::OsStr,
    ops::Range,
    process::{Command, Stdio},
    sync::atomic::AtomicUsize,
    time::{Duration, Instant},
};

const WIDTHS: [usize; 4] = [1, 2, 4, 8];
const SLOTS: usize = 2;
const PACKETS: [u32; 2] = [4, 1024];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Path {
    Direct,
    Secondary,
}
const ORDER: [Path; 4] = [Path::Direct, Path::Secondary, Path::Secondary, Path::Direct];

#[derive(Clone, Copy, Debug)]
struct Plan {
    width: usize,
    packets: u32,
    instances: u32,
    parts: usize,
}

impl Plan {
    fn new(frame: Frame, width: usize) -> Result<Self> {
        if !WIDTHS.contains(&width) {
            return Err("GPU077 invalid worker count".into());
        }
        let instances = frame.instances()?;
        Ok(Self {
            width,
            packets: frame.packets,
            instances,
            parts: width.min(frame.packets as usize),
        })
    }

    fn range(self, index: usize) -> Range<u32> {
        let edge = |i: usize| (self.packets as usize * i / self.parts) as u32;
        edge(index)..edge(index + 1)
    }

    fn dispatch<T: Send>(
        self,
        workers: &Workers,
        chunks: &mut [T],
        visit: impl Fn(Range<u32>, &mut T) + Sync + Send,
    ) -> Result<()> {
        if chunks.len() != self.parts || workers.count() != self.width {
            return Err("GPU077 recording plan mismatch".into());
        }
        workers.for_each_indexed(chunks, 2, 1, |i, chunk| visit(self.range(i), chunk));
        Ok(())
    }
}

fn profile(value: Option<&OsStr>) -> Result<Profile> {
    match value {
        None => Ok(SMOKE),
        Some(v) if v == "full" => Ok(FULL),
        _ => Err("GPU077_PROFILE must be absent or full".into()),
    }
}

#[test]
#[ignore = "GPU-077 headless Vulkan, requires -Gpu and sync validation"]
fn compare_recording() -> Result<()> {
    const CHILD: &str = "--skip=GPU077_ISOLATED_CHILD";
    const RECEIPT: &str = "GPU077_VERIFIED_AFTER_TEARDOWN";
    let profile = profile(std::env::var_os("GPU077_PROFILE").as_deref())?;
    if std::env::args_os().any(|a| a == CHILD) {
        let issues = AtomicUsize::new(0);
        {
            let context = Context::new(&issues, vk::API_VERSION_1_0)?;
            pipeline::exercise(&context, profile)?;
        }
        super::check_validation(&issues)?;
        println!("{RECEIPT}");
        return Ok(());
    }

    // Bound the entire driver lifetime, including creation and teardown.
    // Debug CI runs the same short schedule under software Vulkan.
    let seconds = if profile == FULL {
        180
    } else if cfg!(debug_assertions) {
        60
    } else {
        10
    };
    let (_, path) = module_path!().split_once("::").ok_or("GPU077 test path")?;
    let start = Instant::now();
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            &format!("{path}::compare_recording"),
            CHILD,
            "--test-threads=1",
            "--nocapture",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(seconds) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    format!("GPU077 child timeout or poll error {seconds}s {result:?}").into(),
                );
            }
        }
    }
    // Only the receipt and libtest's small summary go to stdout.
    let output = child.wait_with_output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || text.matches(RECEIPT).count() != 1 {
        return Err(format!(
            "GPU077 child failed or missing receipt {} {text}",
            output.status
        )
        .into());
    }
    println!("{RECEIPT}");
    Ok(())
}

#[test]
fn jobs_cover_the_direct_stream_once_in_execution_order() -> Result<()> {
    for width in WIDTHS {
        let workers = Workers::new(width)?;
        for packets in PACKETS {
            let frame = Frame {
                packets,
                dense: true,
                tag: 1,
            };
            let plan = Plan::new(frame, width)?;
            let mut chunks = vec![Vec::new(); plan.parts];
            plan.dispatch(&workers, &mut chunks, |range, out| {
                for packet in range {
                    let first = frame.params(packet * plan.instances)[0];
                    out.extend(first..first + plan.instances);
                }
            })?;
            assert!(chunks.iter().all(|c| !c.is_empty()));
            assert!(chunks.iter().flatten().copied().eq(0..super::INSTANCES));
            if chunks.len() > 1 {
                chunks.swap(0, 1);
                assert!(!chunks.iter().flatten().copied().eq(0..super::INSTANCES));
            }
        }
    }
    Ok(())
}

#[test]
fn reject_invalid_work_before_dispatch() -> Result<()> {
    assert_eq!(profile(None)?, SMOKE);
    assert_eq!(profile(Some(OsStr::new("full")))?, FULL);
    for value in ["", "smoke", "FULL"] {
        assert!(profile(Some(OsStr::new(value))).is_err());
    }
    let frame = Frame {
        packets: 4,
        dense: true,
        tag: 1,
    };
    for width in [0, 3, 5, 9, usize::MAX] {
        assert!(Plan::new(frame, width).is_err());
    }
    for packets in [0, 1, 5, 1025, u32::MAX] {
        assert!(Plan::new(Frame { packets, ..frame }, 1).is_err());
    }
    for tag in [0, 256] {
        assert!(Plan::new(Frame { tag, ..frame }, 2).is_err());
    }
    let wide = Plan::new(frame, 8)?;
    assert!(
        wide.dispatch(&Workers::new(4)?, &mut [(); 4], |_, _| unreachable!())
            .is_err()
    );
    let plan = Plan::new(frame, 2)?;
    let workers = Workers::new(2)?;
    for n in [0, 1, 3] {
        assert!(
            plan.dispatch(&workers, &mut vec![(); n], |_, _| unreachable!())
                .is_err()
        );
    }
    assert!(
        plan.dispatch(&Workers::new(1)?, &mut [(); 2], |_, _| unreachable!())
            .is_err()
    );
    Ok(())
}

#[test]
fn push_constants_match_before_and_after_parallel_recording() -> Result<()> {
    for width in WIDTHS {
        let workers = Workers::new(width)?;
        for packets in PACKETS {
            let frame = Frame {
                packets,
                dense: true,
                tag: 1,
            };
            let plan = Plan::new(frame, width)?;
            let mut chunks = vec![Vec::new(); plan.parts];
            for profile in [SMOKE, FULL] {
                for i in 0..profile.frames() {
                    let input = profile.frame(frame, i);
                    let direct = || commands::stream(input, plan.instances, 0..packets);
                    let before: Vec<_> = direct().collect();
                    plan.dispatch(&workers, &mut chunks, |range, out| {
                        out.clear();
                        out.extend(commands::stream(input, plan.instances, range));
                    })?;
                    assert!(chunks.iter().flatten().copied().eq(before.iter().copied()));
                    assert!(direct().eq(before.iter().copied()));
                    let mut first = 0;
                    for params in before {
                        assert_eq!(params, [first, input.tag, u32::from(input.dense), 64]);
                        first += plan.instances;
                    }
                    assert_eq!(first, 2048);
                }
            }
        }
    }
    Ok(())
}
