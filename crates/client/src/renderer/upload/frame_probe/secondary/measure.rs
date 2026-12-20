//! Same targets, pipeline, worker pool, frame tags and copies across ABBA.
//! Only the way draw commands are recorded changes. No timestamp queries.
use super::super::{check_validation, elapsed_ns, percentiles, select_memory, slot_for, verify};
use super::{
    BYTES, Frame, ORDER, PACKETS, Path, Plan, Profile, Result, SLOTS, WIDTHS, Workers,
    commands::Slot, pipeline::Pipeline, vk,
};
use crate::renderer::allocations::{Charge, Ledger};
use serde_json::json;
use std::{sync::atomic::AtomicUsize, time::Instant};

const LIMIT: u64 = 16 << 20;

pub(super) struct Readback<'a> {
    d: &'a ash::Device,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    charge: Option<Charge>,
    frames: usize,
    coherent: bool,
}

impl<'a> Readback<'a> {
    fn new(p: &Pipeline<'a>, ledger: &Ledger, profile: Profile) -> Result<Self> {
        profile.check(SLOTS)?;
        let d = p.device;
        let mut dst = Self {
            d,
            buffer: vk::Buffer::null(),
            memory: vk::DeviceMemory::null(),
            charge: None,
            frames: profile.frames(),
            coherent: false,
        };
        // SAFETY: bounded by the two GPU-076 profiles. Keep every successful
        // handle even if a subsequent allocation, bind or mapping fails.
        unsafe {
            dst.buffer = d.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size((dst.frames * BYTES) as u64)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )?;
            let req = d.get_buffer_memory_requirements(dst.buffer);
            let (ty, coherent) = select_memory(&p.memory, req.memory_type_bits)?;
            dst.coherent = coherent;
            dst.charge = Some(ledger.reserve(ty, req.size)?);
            dst.memory = d.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(ty),
                None,
            )?;
            d.bind_buffer_memory(dst.buffer, dst.memory, 0)?;
        }
        Ok(dst)
    }

    pub(super) fn range(&self, index: usize) -> Result<(vk::Buffer, u64)> {
        if index >= self.frames {
            return Err("GPU077 readback capacity exceeded".into());
        }
        Ok((self.buffer, (index * BYTES) as u64))
    }

    fn mapped<T>(&mut self, f: impl FnOnce(*mut u8, usize) -> Result<T>) -> Result<T> {
        // SAFETY: only called at a drained series boundary. The mapped
        // allocation covers the whole buffer, including the final atom.
        unsafe {
            let ptr =
                self.d
                    .map_memory(self.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?;
            let result = f(ptr.cast(), self.frames * BYTES);
            self.d.unmap_memory(self.memory);
            result
        }
    }

    fn poison(&mut self) -> Result<()> {
        let (d, memory, coherent) = (self.d, self.memory, self.coherent);
        self.mapped(|ptr, len| {
            // SAFETY: exclusive host access before any submissions in this
            // series. Poison alpha cannot match any valid pixel (0 or 255).
            unsafe {
                ptr.write_bytes(0xa5, len);
                if !coherent {
                    d.flush_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(memory)
                        .size(vk::WHOLE_SIZE)])?;
                }
            }
            Ok(())
        })
    }

    fn check(&mut self, profile: Profile, frame: Frame) -> Result<u64> {
        let (d, memory, coherent) = (self.d, self.memory, self.coherent);
        self.mapped(|ptr, len| {
            // SAFETY: transfer-to-host dependencies and both fences have
            // completed. Inspect only initialized bytes within this mapping.
            unsafe {
                if !coherent {
                    d.invalidate_mapped_memory_ranges(&[vk::MappedMemoryRange::default()
                        .memory(memory)
                        .size(vk::WHOLE_SIZE)])?;
                }
                verify(profile, frame, std::slice::from_raw_parts(ptr, len))
            }
        })
    }
}

impl Drop for Readback<'_> {
    fn drop(&mut self) {
        // SAFETY: slots drop first. No command still uses this allocation.
        unsafe {
            self.d.destroy_buffer(self.buffer, None);
            self.d.free_memory(self.memory, None);
        }
    }
}

struct Sample {
    wait: u64,
    record: u64,
    submit: u64,
    wall: u64,
}

struct Series {
    samples: Vec<Sample>,
    total: u64,
    drain: u64,
}

impl Series {
    fn record(&self) -> u64 {
        self.samples.iter().map(|s| s.record).sum()
    }
}

// Declaration order protects readback even if a worker fails or panics.
struct Run<'a> {
    slots: [Slot<'a>; SLOTS],
    target: Readback<'a>,
    workers: &'a Workers,
    plan: Plan,
    profile: Profile,
    frame: Frame,
}

impl Run<'_> {
    fn drain(&mut self) -> Result<()> {
        for slot in &mut self.slots {
            slot.wait()?;
        }
        Ok(())
    }

    fn one(&mut self, path: Path, index: usize) -> Result<Sample> {
        let start = Instant::now();
        let frame = self.profile.frame(self.frame, index);
        let slot = &mut self.slots[slot_for(index, SLOTS)];
        let before_wait = Instant::now();
        slot.wait()?;
        let wait = elapsed_ns(before_wait);
        let (record, submit) =
            slot.record_submit(path, self.workers, self.plan, frame, &self.target, index)?;
        Ok(Sample {
            wait,
            record,
            submit,
            wall: elapsed_ns(start),
        })
    }

    fn series(&mut self, path: Path, expected: u64) -> Result<Series> {
        let profile = self.profile;
        let mut samples = Vec::with_capacity(profile.measured);
        self.target.poison()?;
        for i in 0..profile.warm {
            self.one(path, i)?;
        }
        self.drain()?;
        let start = Instant::now();
        for i in profile.measured_range() {
            samples.push(self.one(path, i)?);
        }
        let end = Instant::now();
        self.drain()?;
        let drain = elapsed_ns(end);
        let total = elapsed_ns(start);
        for i in profile.measured_range().end..profile.frames() {
            self.one(path, i)?;
        }
        self.drain()?;
        if self.target.check(profile, self.frame)? != expected {
            return Err("GPU077 cross-series digest mismatch".into());
        }
        Ok(Series {
            samples,
            total,
            drain,
        })
    }
}

fn reference(profile: Profile, frame: Frame) -> Result<u64> {
    profile.check(SLOTS)?;
    frame.instances()?;
    let mut bytes = vec![0; profile.frames() * BYTES];
    for (i, dst) in bytes.as_chunks_mut::<BYTES>().0.iter_mut().enumerate() {
        super::super::paint(profile.frame(frame, i), dst);
    }
    verify(profile, frame, &bytes)
}

fn summary(runs: &[Series]) -> serde_json::Value {
    let frames = || runs.iter().flat_map(|run| &run.samples);
    json!({
        "measured_frames":frames().count(),
        "record_ns":percentiles(frames().map(|s|s.record)),
        "wait_ns":percentiles(frames().map(|s|s.wait)),
        "reset_fence_and_submit_ns":percentiles(frames().map(|s|s.submit)),
        "host_frame_ns":percentiles(frames().map(|s|s.wall)),
        "final_wait_ns":percentiles(runs.iter().map(|r|r.drain)),
        "series_with_drain_ns":percentiles(runs.iter().map(|r|r.total)),
    })
}

fn pairs(abba: [u64; 4]) -> [i64; 2] {
    [
        abba[1] as i64 - abba[0] as i64,
        abba[2] as i64 - abba[3] as i64,
    ]
}

pub(super) fn compare(p: &Pipeline<'_>, profile: Profile, issues: &AtomicUsize) -> Result<()> {
    profile.check(SLOTS)?;
    check_validation(issues)?;
    let mut signature = None;
    for packets in PACKETS {
        let frame = Frame {
            packets,
            dense: true,
            tag: 1,
        };
        let expected = reference(profile, frame)?;
        if *signature.get_or_insert(expected) != expected {
            return Err("GPU077 direct input differs between workloads".into());
        }
        for width in WIDTHS {
            let workers = Workers::new(width)?;
            let plan = Plan::new(frame, width)?;
            let ledger = Ledger::new(&p.memory, 3, Some(LIMIT))?;
            let mut run = Run {
                slots: [Slot::new(p, &ledger, plan)?, Slot::new(p, &ledger, plan)?],
                target: Readback::new(p, &ledger, profile)?,
                workers: &workers,
                plan,
                profile,
                frame,
            };
            let live = ledger.snapshot().total;
            let mut direct = Vec::new();
            let mut secondary = Vec::new();
            let mut rounds = Vec::new();
            for _ in 0..profile.rounds {
                let mut record = [0; 4];
                let mut total = [0; 4];
                for (i, path) in ORDER.into_iter().enumerate() {
                    let series = run.series(path, expected)?;
                    check_validation(issues)?;
                    record[i] = series.record();
                    total[i] = series.total;
                    match path {
                        Path::Direct => direct.push(series),
                        Path::Secondary => secondary.push(series),
                    }
                }
                rounds.push(json!({
                    "record_abba_ns":record, "record_delta_ns":pairs(record),
                    "total_abba_ns":total, "total_delta_ns":pairs(total),
                }));
            }
            drop(run);
            check_validation(issues)?;
            let released = ledger.snapshot().total;
            if live.current_count != 3
                || live.errors != 0
                || released.current_count != 0
                || released.current_bytes != 0
                || released.errors != 0
            {
                return Err("GPU077 allocation accounting mismatch".into());
            }
            eprintln!(
                "GPU077_SERIES={}",
                json!({
                    "packets":packets, "instances_per_draw":plan.instances,
                    "workers":width, "sections":plan.parts, "slots":SLOTS,
                    "pools":SLOTS*(1+plan.parts), "peak_bytes":released.peak_bytes,
                    "digest":format!("{expected:016x}"), "percentiles":[50,95,99],
                    "timestamps_available":p.timestamps.is_some(),
                    "direct":summary(&direct), "secondary":summary(&secondary), "rounds":rounds,
                })
            );
        }
    }
    Ok(())
}

#[test]
fn profiles_keep_the_same_input_and_bound_all_submissions() -> Result<()> {
    for profile in [super::SMOKE, super::FULL] {
        let mut first = None;
        for packets in PACKETS {
            let frame = Frame {
                packets,
                dense: true,
                tag: 1,
            };
            let digest = reference(profile, frame)?;
            assert_eq!(digest, *first.get_or_insert(digest));
            assert_eq!(
                profile.frame(frame, profile.warm),
                profile.frame(frame, profile.frames() - 1)
            );
        }
        assert_eq!(profile.measured_range().len(), profile.measured);
        assert!(profile.frames() * BYTES <= 39 * BYTES);
        let submissions =
            profile.frames() * profile.rounds * ORDER.len() * WIDTHS.len() * PACKETS.len();
        assert_eq!(
            submissions,
            if profile == super::SMOKE { 288 } else { 4992 }
        );
    }
    assert_eq!(pairs([19, 16, 22, 17]), [-3, 5]);
    assert!(
        reference(
            Profile {
                warm: usize::MAX,
                ..super::FULL
            },
            Frame {
                packets: 4,
                dense: true,
                tag: 1
            }
        )
        .is_err()
    );
    Ok(())
}
