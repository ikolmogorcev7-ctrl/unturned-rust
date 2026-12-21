//! Two timestamp queries per renderer slot, recycled after its fence.
//! Read only after the slot fence or swapchain idle. No query WAIT, extra
//! submission or new wait in the frame loop.
use super::{DeviceContext, Result};
use crate::profiling::Samples;
use ash::vk;

struct Reading {
    presented_frame: u64,
    ms: Option<f64>,
}

/// Moves with the query pool when the renderer swaps slots. On a given
/// draw we can have both the previous result and a new outstanding query.
#[derive(Default)]
pub(super) struct FrameTimes {
    pending: Option<u64>,
    unread: Option<Reading>,
}

impl FrameTimes {
    pub fn note_present(&mut self, count: &mut u64, presented: bool) {
        debug_assert!(self.pending.is_none());
        if presented {
            // Successful presentations are bounded by the checked submit serial.
            *count += 1;
            self.pending = Some(*count);
        }
    }

    pub fn pending(&self) -> bool {
        self.pending.is_some()
    }

    fn complete(&mut self, read: impl FnOnce() -> Result<Option<f64>>) -> Result<()> {
        if let Some(presented_frame) = self.pending.take() {
            self.unread = Some(Reading {
                presented_frame,
                ms: read()?,
            });
        }
        Ok(())
    }

    // Both fences may complete together on a transition. Drain exactly once,
    // in presentation order regardless of which slot was active last.
    pub fn drain(&mut self, other: Option<&mut Self>, samples: &mut Samples) {
        let mut pair = [self.unread.take(), other.and_then(|t| t.unread.take())];
        if let [Some(a), Some(b)] = &pair
            && a.presented_frame > b.presented_frame
        {
            pair.swap(0, 1);
        }
        for reading in pair.into_iter().flatten() {
            samples.gpu_frame(reading.presented_frame, reading.ms);
        }
    }

    // The isolated single-slot benchmark uses its own warmup per block.
    #[cfg(test)]
    pub fn take_raw_ms(&mut self) -> Option<f64> {
        self.unread.take()?.ms
    }
}

pub(super) struct GpuTiming {
    device: ash::Device,
    pool: vk::QueryPool,
    valid_bits: u32,
    period_ns: f64,
    pub frames: FrameTimes,
}

impl GpuTiming {
    pub fn new(ctx: &DeviceContext) -> Result<Option<Self>> {
        // SAFETY: immutable properties of the physical device from this live
        // instance. The chosen family owns the renderer's command pool/queue.
        let (valid_bits, period_ns) = unsafe {
            let families = ctx
                .base
                .instance
                .get_physical_device_queue_family_properties(ctx.physical);
            let properties = ctx
                .base
                .instance
                .get_physical_device_properties(ctx.physical);
            (
                families[ctx.family as usize].timestamp_valid_bits,
                f64::from(properties.limits.timestamp_period),
            )
        };
        if !(1..=64).contains(&valid_bits) || !period_ns.is_finite() || period_ns <= 0.0 {
            return Ok(None);
        }
        // SAFETY: timestamps require no enabled device feature when the queue
        // family advertises nonzero timestampValidBits. The handle is owned by
        // this object and destroyed after the renderer's existing idle wait.
        let pool = unsafe {
            ctx.device.create_query_pool(
                &vk::QueryPoolCreateInfo::default()
                    .query_type(vk::QueryType::TIMESTAMP)
                    .query_count(2),
                None,
            )?
        };
        Ok(Some(Self {
            device: ctx.device.clone(),
            pool,
            valid_bits,
            period_ns,
            frames: FrameTimes::default(),
        }))
    }

    /// Caller has waited for this slot's fence or for device idle, before
    /// resetting or re-recording the associated command buffer.
    pub unsafe fn collect_completed(&mut self) -> Result<()> {
        self.frames.complete(|| {
            let mut timestamps = [0_u64; 2];
            // SAFETY: the matching submission completed, the two queries were
            // reset and written there, and this array has room for both u64 values.
            let result = unsafe {
                self.device.get_query_pool_results(
                    self.pool,
                    0,
                    &mut timestamps,
                    vk::QueryResultFlags::TYPE_64,
                )
            };
            match result {
                Ok(()) => Ok(elapsed_ms(timestamps, self.valid_bits, self.period_ns)),
                // Account for an unavailable result without waiting or reusing an old value.
                Err(vk::Result::NOT_READY) => Ok(None),
                Err(error) => Err(error.into()),
            }
        })
    }

    /// Records outside the render pass, after the previous submission's fence
    /// completed. Reset stays in the same queue submission as its query writes.
    pub unsafe fn begin(&self, command: vk::CommandBuffer) {
        // SAFETY: a recording command buffer from the supported family; this
        // pool is no longer in use and both indices are within its two queries.
        unsafe {
            self.device.cmd_reset_query_pool(command, self.pool, 0, 2);
            self.device.cmd_write_timestamp(
                command,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                self.pool,
                0,
            );
        }
    }

    pub unsafe fn end(&self, command: vk::CommandBuffer) {
        // SAFETY: same recording command buffer/pool; query 1 was reset by
        // begin. BOTTOM_OF_PIPE timestamps completion of preceding draw work.
        unsafe {
            self.device.cmd_write_timestamp(
                command,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                self.pool,
                1,
            );
        }
    }
}

impl Drop for GpuTiming {
    fn drop(&mut self) {
        // SAFETY: Renderer drops this child after its idle wait, and before
        // destroying the device. Query-pool ownership is unique.
        unsafe { self.device.destroy_query_pool(self.pool, None) };
    }
}

/// Only the advertised low bits are meaningful. Masked wrapping subtraction
/// handles one wrap without shifting by 64 or trusting undefined upper bits.
/// As with Vulkan timestamp timing generally, the measured interval must be
/// shorter than a full counter period; multiple wraps are not distinguishable.
fn elapsed_ms([start, end]: [u64; 2], valid_bits: u32, period_ns: f64) -> Option<f64> {
    if !(1..=64).contains(&valid_bits) || !period_ns.is_finite() || period_ns <= 0.0 {
        return None;
    }
    let mask = u64::MAX >> (64 - valid_bits);
    let ticks = end.wrapping_sub(start) & mask;
    Some(ticks as f64 * period_ns / 1_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::super::slots;
    use super::{FrameTimes, Samples, elapsed_ms};

    // The fake query contains only a time. Its origin is assigned by the
    // production presentation path, independent of when the fake fence fires.
    #[derive(Default)]
    struct FakeSlot {
        times: FrameTimes,
        query: Option<f64>,
    }

    impl FakeSlot {
        fn retire(&mut self) {
            self.times
                .complete(|| Ok(Some(self.query.take().expect("query read twice"))))
                .unwrap();
        }
    }

    #[derive(Default)]
    struct Probe {
        current: FakeSlot,
        other: Option<FakeSlot>,
        presented: u64,
        samples: Samples,
    }

    impl Probe {
        fn new(two: bool) -> Self {
            Self {
                other: two.then(FakeSlot::default),
                ..Self::default()
            }
        }

        fn drain(&mut self) {
            self.current
                .times
                .drain(self.other.as_mut().map(|s| &mut s.times), &mut self.samples);
        }

        fn draw(&mut self, overlap: bool, ms: f64, success: bool) {
            if let Some(other) = slots::select(&mut self.current, self.other.as_mut(), overlap) {
                other.retire();
            }
            self.current.retire();
            // A failed present still wrote a timestamp. Never count that image.
            self.current.query = Some(ms);
            self.current
                .times
                .note_present(&mut self.presented, success);
            self.drain();
        }

        fn idle(&mut self) {
            self.current.retire();
            if let Some(other) = &mut self.other {
                other.retire();
            }
            self.drain();
        }
    }

    fn value(n: u64) -> f64 {
        match n {
            29 => 90.,
            30 => 80.,
            31.. => (n - 30) as f64,
            _ => 100.,
        }
    }

    #[test]
    fn warmup_and_tail_use_the_presented_frame_in_both_slot_modes() {
        for two in [false, true] {
            for n in [0_u64, 1, 29, 30, 31, 32, 33, 90] {
                let mut p = Probe::new(two);
                for i in 1..=n {
                    p.draw(two && i > 2, value(i), true);
                }
                assert_eq!(p.current.times.pending(), n > 0);
                assert_eq!(
                    p.other.as_ref().is_some_and(|s| s.times.pending()),
                    two && n > 2
                );
                p.idle();
                p.idle();
                let stats = p.samples.finish();
                let expected = n.saturating_sub(30);
                assert_eq!(
                    (stats.count, stats.dropped),
                    (expected, 0),
                    "two={two} n={n}"
                );
                assert_eq!(
                    stats.mean_ms,
                    (expected > 0).then_some((expected + 1) as f64 / 2.)
                );
                assert_eq!(stats.p99_ms, (expected > 0).then_some(expected as f64));
            }
        }
    }

    #[test]
    fn resize_and_serial_transitions_retain_both_slots_without_restarting_warmup() {
        for two in [false, true] {
            for boundary in 28..=35 {
                let mut p = Probe::new(two);
                for n in 1..=36 {
                    // Enter serial mode on 33 while 31 and 32 are outstanding.
                    p.draw(
                        two && n > 2 && !matches!(n, 33 | 34) && n != boundary + 1,
                        value(n),
                        true,
                    );
                    if n == boundary {
                        p.idle();
                        p.idle();
                    }
                }
                p.idle();
                let stats = p.samples.finish();
                assert_eq!(
                    (stats.count, stats.dropped),
                    (6, 0),
                    "two={two} resize={boundary}"
                );
                assert_eq!(
                    (stats.mean_ms, stats.p50_ms, stats.max_ms),
                    (Some(3.5), Some(3.), Some(6.))
                );
            }
        }
    }

    #[test]
    fn rejected_presents_never_advance_the_origin_or_replace_a_completed_sample() {
        for two in [false, true] {
            let mut p = Probe::new(two);
            for n in 1..=32 {
                if matches!(n, 30..=32) {
                    p.draw(two, 999., false);
                    assert!(!p.current.times.pending());
                    assert_eq!(p.presented, n - 1);
                    p.idle();
                }
                p.draw(two && n > 2, value(n), true);
            }
            // Out-of-date acquire: retire prior work but submit no new image.
            p.current.retire();
            p.drain();
            p.idle();
            let stats = p.samples.finish();
            assert_eq!(
                (stats.count, stats.dropped, stats.mean_ms),
                (2, 0, Some(1.5))
            );
        }
    }

    #[test]
    fn unread_results_survive_an_empty_poll_and_missing_times_are_never_replayed() {
        let mut slot = FrameTimes::default();
        let mut samples = Samples::default();
        let mut count = 29;
        slot.note_present(&mut count, true);
        slot.complete(|| Ok(Some(80.))).unwrap();
        assert_eq!(slot.take_raw_ms(), Some(80.));
        assert_eq!(slot.take_raw_ms(), None);
        for result in [Some(1.), None, Some(0.)] {
            slot.note_present(&mut count, true);
            slot.complete(|| Ok(result)).unwrap();
            slot.complete(|| panic!("read without pending work"))
                .unwrap();
            slot.drain(None, &mut samples);
            slot.drain(None, &mut samples);
        }
        let stats = samples.finish();
        assert_eq!(
            (stats.count, stats.dropped, stats.mean_ms),
            (2, 1, Some(0.5))
        );
    }

    #[test]
    fn timestamp_period_converts_ticks_to_milliseconds() {
        assert_eq!(elapsed_ms([10, 4_000_010], 64, 0.5), Some(2.0));
        assert_eq!(elapsed_ms([19, 19], 64, 1.0), Some(0.0));
    }

    #[test]
    fn counter_wrap_and_undefined_upper_bits_do_not_corrupt_elapsed_time() {
        let wrap = 1_u64 << 36;
        assert_eq!(elapsed_ms([wrap - 7, 5], 36, 1_000.0), Some(0.012));
        assert_eq!(elapsed_ms([u64::MAX - 7, 4], 64, 1_000.0), Some(0.012));
        assert_eq!(
            elapsed_ms(
                [0xf000_0000_0000_000au64, 0x1000_0000_0000_001e],
                36,
                1_000.0
            ),
            Some(0.02),
        );
    }

    #[test]
    fn unsupported_or_invalid_timestamp_properties_are_not_samples() {
        for bits in [0, 65, u32::MAX] {
            assert_eq!(elapsed_ms([0, 1], bits, 1.0), None);
        }
        for period in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(elapsed_ms([0, 1], 64, period), None);
        }
    }
}
