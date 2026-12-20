//! Renderer-thread upload batches. The queue owns staging and command
//! resources, while Textures keeps the exclusive destination images alive.
#![allow(
    dead_code,
    reason = "GPU-073: DeviceContext and Textures integration is lead-owned"
)]

#[cfg(test)]
#[path = "upload/device_tests.rs"]
mod device_tests;
#[path = "upload/plan.rs"]
mod plan;
#[path = "upload/staging.rs"]
mod staging;
#[path = "upload/sync.rs"]
mod sync;
#[cfg(test)]
#[path = "upload/tests.rs"]
mod tests;

use super::Result;
use ash::vk;
use plan::{Job, Layout};
use staging::Staging;
use std::sync::atomic::{AtomicU64, Ordering};
use sync::Commands;

#[derive(Clone, Copy, Debug)]
pub(super) struct Queue {
    pub handle: vk::Queue,
    pub family: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Config {
    pub graphics: Queue,
    pub transfer: Option<Queue>,
    /// Vulkan 1.2 core calls AND timelineSemaphore enabled at device creation.
    pub timeline: bool,
    pub slots: usize,
    pub bytes_per_slot: u64,
    /// Remaining actual staging budget including padding, capped at 128 MiB.
    pub budget_bytes: u64,
    pub available_allocations: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Image<'a> {
    pub image: vk::Image,
    pub format: vk::Format,
    pub width: u32,
    pub height: u32,
    pub layers: u32,
    pub mip_levels: u32,
    /// Tightly packed by level then layer, identical to RectMipChain::bytes.
    pub bytes: &'a [u8],
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Stats {
    pub allocation_bytes: u64,
    pub pools: usize,
    pub images: u64,
    pub bytes: u64,
    pub submits: u64,
    pub batches: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Token {
    owner: u64,
    slot: usize,
    value: u64,
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    #[default]
    Free,
    Open,
    Released,
    Submitted,
}

#[derive(Default)]
struct Progress {
    phase: Phase,
    value: u64,
}

impl Progress {
    fn next(&self) -> Result<u64> {
        self.value
            .checked_add(2)
            .ok_or_else(|| "Upload timeline exhausted".into())
    }

    fn pending(&self) -> Option<u64> {
        match self.phase {
            Phase::Released => Some(self.value - 1),
            Phase::Submitted => Some(self.value),
            Phase::Free | Phase::Open => None,
        }
    }

    /// A failed acquire submit must retain the successful transfer's value.
    /// Retrying flush issues only the still-missing acquire.
    fn submit(
        &mut self,
        split: bool,
        submits: &mut u64,
        mut send: impl FnMut(bool, u64) -> ash::prelude::VkResult<()>,
    ) -> ash::prelude::VkResult<()> {
        if self.phase == Phase::Open {
            send(false, self.value - u64::from(split))?;
            self.phase = if split {
                Phase::Released
            } else {
                Phase::Submitted
            };
            *submits = submits.saturating_add(1);
        }
        if self.phase == Phase::Released {
            send(true, self.value)?;
            self.phase = Phase::Submitted;
            *submits = submits.saturating_add(1);
        }
        Ok(())
    }

    fn ready(
        &mut self,
        value: u64,
        query: impl FnOnce(u64) -> ash::prelude::VkResult<bool>,
    ) -> Result<bool> {
        if value == 0 || value > self.value || value & 1 != 0 {
            return Err("Invalid upload token generation".into());
        }
        // A slot can only advance after retirement. Old tokens remain valid
        // without keeping unbounded history or querying a recycled fence.
        if value < self.value || self.phase == Phase::Free {
            return Ok(true);
        }
        if self.phase != Phase::Submitted || !query(value)? {
            return Ok(false);
        }
        self.phase = Phase::Free;
        Ok(true)
    }
}

struct Slot {
    state: Progress,
    commands: Commands,
    jobs: Vec<Job>,
    used: u64,
}
impl Slot {
    fn complete(&mut self, value: u64, timeout: Option<u64>) -> Result<bool> {
        let ready = self
            .state
            .ready(value, |v| self.commands.completed(v, timeout))?;
        if self.state.phase == Phase::Free {
            self.jobs.clear();
            self.used = 0;
        }
        Ok(ready)
    }
}

pub(super) struct Uploads {
    owner: u64,
    config: Config,
    limits: vk::PhysicalDeviceLimits,
    layout: Layout,
    slots: Vec<Slot>,
    staging: Staging,
    open: Option<usize>,
    stats: Stats,
}

impl Uploads {
    /// # Safety
    /// Keep the device and dispatch alive until drop. Provide its physical
    /// properties, remaining allocation allowance, enabled core 1.2 feature
    /// state, graphics queue and optional transfer-capable queue with their
    /// true family indices. Externally serialize all uses of these queues.
    pub(super) unsafe fn new(
        device: &ash::Device,
        memory: &vk::PhysicalDeviceMemoryProperties,
        limits: &vk::PhysicalDeviceLimits,
        config: Config,
    ) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // Unique across uploaders even after a device is recreated.
        let mut owner = NEXT.load(Ordering::Relaxed);
        loop {
            let next = owner.checked_add(1).ok_or("Upload owner IDs exhausted")?;
            match NEXT.compare_exchange_weak(owner, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(actual) => owner = actual,
            }
        }
        let layout = Layout::new(config, limits)?;
        let mut slots = Vec::new();
        slots.try_reserve_exact(config.slots)?;
        let staging = Staging::new(device, memory, layout)?;
        for _ in 0..config.slots {
            let mut jobs = Vec::new();
            jobs.try_reserve_exact(plan::MAX_IMAGES)?;
            let commands = Commands::new(device, layout.copy, config.graphics, config.timeline)?;
            slots.push(Slot {
                state: Progress::default(),
                commands,
                jobs,
                used: 0,
            });
        }
        let stats = Stats {
            allocation_bytes: staging.allocation,
            pools: config.slots * (1 + usize::from(layout.split)),
            ..Stats::default()
        };
        Ok(Self {
            owner,
            config,
            limits: *limits,
            layout,
            slots,
            staging,
            open: None,
            stats,
        })
    }

    pub(super) fn stats(&self) -> Stats {
        self.stats
    }

    /// Copies the bytes immediately. Images in the open batch share a token.
    /// None means flush the current batch or poll outstanding work and retry.
    /// A single image too large for a slot is an error, never backpressure.
    ///
    /// # Safety
    /// Supply a fresh bound 2D RGBA8 image with exclusive sharing, one sample,
    /// optimal tiling, UNDEFINED layout, TRANSFER_DST | SAMPLED usage and
    /// matching supported dimensions, layers and levels on this device.
    /// No aliasing, destruction or use until poll/wait returns true or this
    /// uploader has dropped, including on partial submission errors. After a
    /// successful token, sample on the given graphics queue in fragment shaders.
    pub(super) unsafe fn enqueue(&mut self, src: Image<'_>) -> Result<Option<Token>> {
        let mut job = Job::checked(&src, &self.limits, self.config.bytes_per_slot)?;
        let index = if let Some(i) = self.open {
            if self.slots[i].state.phase == Phase::Released {
                return Err("Retry pending upload acquire".into());
            }
            i
        } else {
            let mut free = None;
            for (i, s) in self.slots.iter_mut().enumerate() {
                if s.state.phase == Phase::Free || s.complete(s.state.value, None)? {
                    free = Some(i);
                    break;
                }
            }
            let Some(i) = free else { return Ok(None) };
            i
        };
        if self
            .slots
            .iter()
            .any(|s| s.jobs.iter().any(|j| j.image == job.image))
        {
            return Err("Duplicate destination in outstanding uploads".into());
        }
        let s = &mut self.slots[index];
        let n = src.bytes.len() as u64;
        let Some(end) = plan::append(s.used, n, s.jobs.len(), self.config.bytes_per_slot) else {
            return Ok(None);
        };
        let value = if self.open.is_some() {
            s.state.value
        } else {
            s.state.next()?
        };
        job.offset = index as u64 * self.layout.stride + s.used;
        self.staging.write(job.offset, src.bytes)?;
        s.jobs.push(job);
        s.used = end;
        s.state = Progress {
            phase: Phase::Open,
            value,
        };
        self.open = Some(index);
        self.stats.images = self.stats.images.saturating_add(1);
        self.stats.bytes = self.stats.bytes.saturating_add(n);
        Ok(Some(Token {
            owner: self.owner,
            slot: index,
            value,
        }))
    }

    /// Nonblocking. A failed submission does not publish any image. On
    /// recoverable allocation errors retry flush, or retire the uploader and
    /// discard unpublished destinations. Treat device loss as terminal.
    pub(super) fn flush(&mut self) -> Result<Option<Token>> {
        let Some(i) = self.open else { return Ok(None) };
        let s = &mut self.slots[i];
        let cmd = &s.commands;
        if s.state.phase == Phase::Open {
            self.staging.flush(i, s.used)?;
            cmd.record(&s.jobs, self.staging.buffer)?;
        }
        s.state.submit(
            self.layout.split,
            &mut self.stats.submits,
            |acquire, value| {
                if acquire {
                    cmd.send_acquire(value)
                } else {
                    cmd.send_copy(value)
                }
            },
        )?;
        self.stats.batches = self.stats.batches.saturating_add(1);
        self.open = None;
        Ok(Some(Token {
            owner: self.owner,
            slot: i,
            value: s.state.value,
        }))
    }

    pub(super) fn poll(&mut self, token: Token) -> Result<bool> {
        self.check(token, None)
    }

    /// A finite timeout applies only to submitted work. Unflushed tokens
    /// return false immediately. No queue-wide wait is needed.
    pub(super) fn wait(&mut self, token: Token, timeout_ns: u64) -> Result<bool> {
        self.check(token, Some(timeout_ns))
    }

    fn check(&mut self, t: Token, timeout: Option<u64>) -> Result<bool> {
        if t.owner != self.owner {
            return Err("Foreign upload token".into());
        }
        self.slots
            .get_mut(t.slot)
            .ok_or("Unknown upload slot")?
            .complete(t.value, timeout)
    }
}

impl Drop for Uploads {
    fn drop(&mut self) {
        for s in &self.slots {
            if let Some(value) = s.state.pending() {
                // Retire only submissions that succeeded. Unflushed batches
                // have no GPU readers. Reuse the renderer's device-loss guard:
                // an unknown completion must never lead to a use-after-free.
                loop {
                    match s.commands.completed(value, Some(u64::MAX)) {
                        Ok(true) => break,
                        Ok(false) => continue,
                        Err(e) => {
                            super::character::idle_before_cleanup(Err(e));
                            break;
                        }
                    }
                }
            }
        }
    }
}
