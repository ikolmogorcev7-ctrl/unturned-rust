//! Two timestamp queries reused by the renderer's single frame in flight.
//! Query results are read after the existing draw fence; no WAIT flag, extra
//! fence, host query reset, submission, allocation or idle wait is introduced.
use super::{DeviceContext, Result};
use ash::vk;

pub(super) struct GpuTiming {
    device: ash::Device,
    pool: vk::QueryPool,
    valid_bits: u32,
    period_ns: f64,
    pending: bool,
    last_completed_ms: Option<f64>,
    unread_ms: Option<f64>,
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
            pending: false,
            last_completed_ms: None,
            unread_ms: None,
        }))
    }

    /// Caller has waited for the fence associated with the last successful
    /// draw submission, before resetting or re-recording that command buffer.
    pub unsafe fn collect_completed(&mut self) -> Result<()> {
        if !std::mem::take(&mut self.pending) {
            return Ok(());
        }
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
            Ok(()) => {
                let elapsed = elapsed_ms(timestamps, self.valid_bits, self.period_ns);
                self.last_completed_ms = elapsed;
                self.unread_ms = elapsed;
                Ok(())
            }
            // Never wait or reuse an earlier value as a fresh sample.
            Err(vk::Result::NOT_READY) => {
                self.unread_ms = None;
                Ok(())
            }
            Err(error) => Err(error.into()),
        }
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

    /// Called only after queue_submit succeeds, never for a failed recording,
    /// acquisition, or submission. That submission uses the renderer's fence.
    pub fn submitted(&mut self) {
        self.pending = true;
    }

    /// Swapchain recreation already waits idle. Discard its pending sample so
    /// a pre-recreation result cannot be counted against the new swapchain.
    pub fn discard(&mut self) {
        self.pending = false;
        self.unread_ms = None;
    }

    pub fn last_completed_ms(&self) -> Option<f64> {
        self.last_completed_ms
    }

    pub fn take_completed_ms(&mut self) -> Option<f64> {
        self.unread_ms.take()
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
    use super::elapsed_ms;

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
