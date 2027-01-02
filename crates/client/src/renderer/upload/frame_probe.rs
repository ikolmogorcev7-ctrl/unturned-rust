//! Headless frame-slot comparison. One queue and one recording thread in both modes.
#[path = "frame_probe/commands.rs"]
mod commands;
#[path = "frame_probe/pipeline.rs"]
mod pipeline;
#[path = "frame_probe/secondary.rs"]
mod secondary;

use super::{Context, Device, Result, select_memory, vk};
use serde_json::json;
use std::{
    hash::{DefaultHasher, Hasher},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 256,
    height: 128,
};
const BYTES: usize = 256 * 128 * 4;
const INSTANCES: u32 = 2048;
const ABBA: [usize; 4] = [1, 2, 2, 1];

fn slot_for(submission: usize, slots: usize) -> usize {
    submission % slots
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Profile {
    warm: usize,
    measured: usize,
    rounds: usize,
}
const SMOKE: Profile = Profile {
    warm: 2,
    measured: 4,
    rounds: 1,
};
const FULL: Profile = Profile {
    warm: 4,
    measured: 32,
    rounds: 4,
};

impl Profile {
    fn check(self, count: usize) -> Result<()> {
        if !matches!(self, SMOKE | FULL) || !(1..=2).contains(&count) {
            return Err("GPU076 unsupported profile or slot count".into());
        }
        Ok(())
    }
    fn measured_range(self) -> std::ops::Range<usize> {
        self.warm..self.warm + self.measured
    }
    fn frames(self) -> usize {
        self.warm + self.measured + 3
    }

    fn frame(self, work: Frame, i: usize) -> Frame {
        if i < self.warm {
            return Frame {
                tag: 128 + i as u32,
                ..work
            };
        }
        let n = i - self.warm;
        if n < self.measured {
            return Frame {
                tag: 1 + n as u32,
                ..work
            };
        }
        // After the timed drain, change coverage then restore the first
        // measured frame. Its bytes must survive both slot rotations.
        if n == self.measured + 1 {
            Frame {
                dense: !work.dense,
                ..work
            }
        } else {
            work
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Frame {
    packets: u32,
    dense: bool,
    tag: u32,
}
impl Frame {
    fn instances(self) -> Result<u32> {
        if !matches!(self.packets, 4 | 1024) || !(1..=255).contains(&self.tag) {
            return Err("GPU076 invalid draw parameters".into());
        }
        Ok(INSTANCES / self.packets)
    }
    fn params(self, first: u32) -> [u32; 4] {
        [first, self.tag, u32::from(self.dense), EXTENT.width / 4]
    }

    // Reference works backwards from the pixel to its nearest selected
    // cell corner. It does not consume any draw constants or vertex outputs.
    fn pixel(self, x: usize, y: usize) -> [u8; 4] {
        let row = y / 4;
        let cell = row * 64 + x / 4;
        let t = self.tag as usize;
        let right = (cell / 2 + t / 2) % 2 == 1;
        let bottom = (row + t) % 2 == 1;
        let dx = if right { 3 - x % 4 } else { x % 4 };
        let dy = if bottom { 3 - y % 4 } else { y % 4 };
        let (short, long) = if (cell + t).is_multiple_of(2) {
            (dx, dy)
        } else {
            (dy, dx)
        };
        let base = if self.dense { 3 } else { 1 };
        if short < base && long <= base {
            [
                cell as u8,
                (row / 4) as u8 + if self.dense { 17 } else { 1 },
                self.tag as u8,
                255,
            ]
        } else {
            [0; 4]
        }
    }
}

fn verify(profile: Profile, work: Frame, data: &[u8]) -> Result<u64> {
    if data.len() != profile.frames() * BYTES {
        return Err("GPU076 wrong readback length".into());
    }
    for (i, pixels) in data.as_chunks::<BYTES>().0.iter().enumerate() {
        let frame = profile.frame(work, i);
        for (index, rgba) in pixels.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (index % 256, index / 256);
            let expected = frame.pixel(x, y);
            if *rgba != expected {
                return Err(format!(
                    "GPU076 frame {i} {frame:?} at ({x},{y}) expected {expected:?}, got {rgba:?}"
                )
                .into());
            }
        }
    }
    let get = |i: usize| &data[i * BYTES..(i + 1) * BYTES];
    let last = profile.frames() - 1;
    if get(profile.warm) != get(last - 2)
        || get(last) == get(last - 1)
        || get(last) != get(last - 2)
    {
        return Err("GPU076 replay mismatch".into());
    }
    // Secondary cross-run check only. Pass/fail above covers every byte.
    let mut digest = DefaultHasher::new();
    digest.write(data);
    Ok(digest.finish())
}

fn elapsed_ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}
fn gpu_ns(start: u64, end: u64, bits: u32, period: f64) -> u64 {
    let mask = u64::MAX >> (64 - bits);
    ((end.wrapping_sub(start) & mask) as f64 * period).round() as u64
}
struct Sample {
    wait: u64,
    prepare: u64,
    submit: u64,
    wall: u64,
    gpu: Option<u64>,
}
struct Series {
    samples: Vec<Sample>,
    series_ns: u64,
    drain_ns: u64,
    digest: u64,
    readback: u64,
    peak: u64,
}

fn percentiles(values: impl Iterator<Item = u64>) -> Option<[u64; 3]> {
    let mut v: Vec<_> = values.collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable();
    Some([50, 95, 99].map(|p| v[(p * v.len()).div_ceil(100) - 1]))
}

fn summarize(runs: &[Series], slots: usize) -> serde_json::Value {
    let frames = || runs.iter().flat_map(|r| &r.samples);
    json!({
        "slots":slots,"allocations":slots+1,"peak_bytes":runs[0].peak,"readback_bytes":runs[0].readback,
        "series":runs.len(),"frames":frames().count(),
        "prepare_ns":percentiles(frames().map(|s|s.prepare)),
        "wait_ns":percentiles(frames().map(|s|s.wait)),
        "queue_submit_ns":percentiles(frames().map(|s|s.submit)),
        "host_frame_ns":percentiles(frames().map(|s|s.wall)),
        "gpu_ns":percentiles(frames().filter_map(|s|s.gpu)),
        "final_wait_ns":percentiles(runs.iter().map(|r|r.drain_ns)),
        "series_ns":percentiles(runs.iter().map(|r|r.series_ns)),
    })
}

fn check_validation(issues: &AtomicUsize) -> Result<()> {
    let count = issues.load(Ordering::Relaxed);
    if count != 0 {
        return Err(format!("GPU076 validation warnings/errors: {count}").into());
    }
    Ok(())
}

fn compare(p: &pipeline::Pipeline<'_>, profile: Profile, issues: &AtomicUsize) -> Result<()> {
    commands::rollback(p, profile)?;
    check_validation(issues)?;
    for dense in [false, true] {
        let mut signature = None;
        for packets in [4, 1024] {
            let frame = Frame {
                dense,
                packets,
                tag: 1,
            };
            let mut runs: [Vec<Series>; 2] = [Vec::new(), Vec::new()];
            let mut pairs = Vec::new();
            for _ in 0..profile.rounds {
                let mut times = [0; 4];
                for (i, slots) in ABBA.into_iter().enumerate() {
                    let run = commands::measure(p, profile, frame, slots)?;
                    check_validation(issues)?;
                    if run.digest != *signature.get_or_insert(run.digest) {
                        return Err("GPU076 output differs with packet count or slot order".into());
                    }
                    times[i] = run.series_ns;
                    runs[slots - 1].push(run);
                }
                pairs.push(json!({"abba_ns":times,"two_minus_one_ns":[
                    times[1] as i64-times[0] as i64,times[2] as i64-times[3] as i64
                ]}));
            }
            let one = &runs[0][0];
            let extra = one.peak - one.readback;
            for (i, series) in runs.iter().enumerate() {
                if series
                    .iter()
                    .any(|r| r.readback != one.readback || r.peak != one.peak + i as u64 * extra)
                {
                    return Err("GPU076 inconsistent allocation requirements".into());
                }
            }
            eprintln!(
                "GPU076_SERIES={}",
                json!({
                    "packets":packets,"instances":INSTANCES,"dense":dense,"readback_hash":signature,
                    "percentiles":[50,95,99],"pairs":pairs,"extra_slot_bytes":extra,
                    "one":summarize(&runs[0],1),"two":summarize(&runs[1],2)
                })
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "GPU-076 headless Vulkan, requires -Gpu and sync validation"]
fn compare_slots() -> Result<()> {
    // Use a non-matching libtest exclusion as a child marker. Ambient
    // environment variables cannot silently turn off the watchdog.
    const CHILD: &str = "--skip=GPU076_ISOLATED_CHILD";
    const RECEIPT: &str = "GPU076_VERIFIED_AFTER_TEARDOWN";
    if std::env::args_os().any(|a| a == CHILD) {
        let profile = match std::env::var("GPU076_PROFILE") {
            Err(std::env::VarError::NotPresent) => SMOKE,
            Ok(v) if v == "full" => FULL,
            _ => return Err("GPU076_PROFILE must be absent or full".into()),
        };
        let issues = AtomicUsize::new(0);
        {
            let context = Context::new(&issues, vk::API_VERSION_1_0)?;
            pipeline::exercise(&context, profile)?;
        }
        check_validation(&issues)?;
        println!("{RECEIPT}");
        return Ok(());
    }
    let path = module_path!()
        .split_once("::")
        .ok_or("GPU076 module path")?
        .1;
    let name = format!("{path}::compare_slots");
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--ignored",
            "--exact",
            &name,
            CHILD,
            "--nocapture",
            "--test-threads=1",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_secs(180) => {
                std::thread::sleep(Duration::from_millis(25))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("GPU076 child timeout or poll failure {result:?}").into());
            }
        }
    }
    // Only the small libtest summary and completion marker use stdout.
    // Timing data and validation messages stream directly to stderr.
    let output = child.wait_with_output()?;
    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || text.matches(RECEIPT).count() != 1 {
        return Err(format!("GPU076 missing successful receipt {} {text}", output.status).into());
    }
    println!("{RECEIPT}");
    Ok(())
}

#[test]
fn bounded_schedule_reuses_only_completed_slots_and_returns_to_first_input() {
    for profile in [SMOKE, FULL] {
        let work = Frame {
            dense: false,
            packets: 4,
            tag: 1,
        };
        let frames: Vec<_> = (0..profile.frames())
            .map(|i| profile.frame(work, i))
            .collect();
        let range = profile.measured_range();
        assert_eq!(frames[range.start], work);
        assert!(
            frames[..range.end]
                .iter()
                .enumerate()
                .all(|(i, f)| !frames[..i].contains(f))
        );
        assert_eq!(
            &frames[range.end..],
            &[
                work,
                Frame {
                    dense: true,
                    ..work
                },
                work
            ]
        );
        assert_eq!(ABBA, [1, 2, 2, 1]);
        for slots in ABBA {
            profile.check(slots).unwrap();
            let mut active = [None; 2];
            let mut completed = Vec::new();
            for interval in [0..range.start, range.clone(), range.end..frames.len()] {
                for i in interval {
                    if let Some(old) = active[slot_for(i, slots)].replace(i) {
                        assert_eq!(old + slots, i);
                        completed.push(old);
                    }
                }
                completed.extend(active.iter_mut().filter_map(Option::take));
            }
            completed.sort_unstable();
            assert!(completed.into_iter().eq(0..frames.len()));
        }
    }
    for n in [0, 3, usize::MAX] {
        assert!(FULL.check(n).is_err());
    }
    assert!(
        Profile {
            measured: usize::MAX,
            ..FULL
        }
        .check(2)
        .is_err()
    );
    let bad = Frame {
        packets: 0,
        tag: 1,
        dense: false,
    };
    assert!(bad.instances().is_err());
    assert!(
        Frame {
            packets: 4,
            tag: 256,
            ..bad
        }
        .instances()
        .is_err()
    );
}

// Forward CPU raster of the packet rectangles, independent of pixel().
fn paint(frame: Frame, pixels: &mut [u8]) {
    let count = frame.instances().unwrap();
    for batch in 0..frame.packets {
        let [first, tag, dense, columns] = frame.params(batch * count);
        for id in first..first + count {
            let (col, row) = (id % columns, id / columns);
            let mut w = 1 + 2 * dense;
            let mut h = w + 1;
            if (id ^ tag) & 1 != 0 {
                std::mem::swap(&mut w, &mut h);
            }
            let x0 = 4 * col + (((id ^ tag) >> 1) & 1) * (4 - w);
            let y0 = 4 * row + ((row ^ tag) & 1) * (4 - h);
            for y in y0..y0 + h {
                for x in x0..x0 + w {
                    let i = 4 * (y * EXTENT.width + x) as usize;
                    pixels[i..i + 4].copy_from_slice(&[
                        id as u8,
                        (1 + (id >> 8) + dense * 16) as u8,
                        tag as u8,
                        255,
                    ]);
                }
            }
        }
    }
}

#[test]
fn exact_reference_accepts_both_batches_rejects_stale_flipped_and_corrupt_data() {
    for dense in [false, true] {
        let mut signature = None;
        for packets in [4, 1024] {
            let work = Frame {
                dense,
                packets,
                tag: 1,
            };
            let mut images = vec![0u8; BYTES * SMOKE.frames()];
            for (i, pixels) in images.as_chunks_mut::<BYTES>().0.iter_mut().enumerate() {
                let frame = SMOKE.frame(work, i);
                paint(frame, pixels);
                let covered = pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[3] == 255)
                    .count();
                assert_eq!(covered, if frame.dense { 24576 } else { 4096 });
            }
            let digest = verify(SMOKE, work, &images).unwrap();
            assert_eq!(digest, *signature.get_or_insert(digest));
            assert!(verify(SMOKE, work, &images[4..]).is_err());
            let mut bad = images.clone();
            bad.copy_within(0..BYTES, BYTES);
            assert!(verify(SMOKE, work, &bad).is_err());
            bad.copy_from_slice(&images);
            for y in 0..128 {
                bad[y * 1024..(y + 1) * 1024]
                    .copy_from_slice(&images[(127 - y) * 1024..(128 - y) * 1024]);
            }
            assert!(verify(SMOKE, work, &bad).is_err());
            *images.last_mut().unwrap() ^= 1;
            assert!(verify(SMOKE, work, &images).is_err());
        }
    }
}

#[test]
fn statistics_handle_unsupported_timestamps_wrap_and_small_samples() {
    assert_eq!(gpu_ns(u64::MAX - 2, 4, 64, 1.), 7);
    assert_eq!(gpu_ns(u32::MAX as u64, 3, 32, 2.5), 10);
    assert_eq!(percentiles(std::iter::empty()), None);
    assert_eq!(percentiles((1..=100).rev()), Some([50, 95, 99]));
    assert_eq!(percentiles([4, 1, 2, 3].into_iter()), Some([2, 4, 4]));
}
