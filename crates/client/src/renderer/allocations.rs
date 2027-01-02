//! Per-device reservations for explicit VkDeviceMemory allocations.
//! Heap sizes are physical bounds, not measurements of available memory.

#[path = "allocations/retire.rs"]
mod retire;
#[cfg(test)]
#[path = "allocations/tests.rs"]
mod tests;

pub(crate) use retire::Retire;
#[cfg(test)]
pub(crate) use retire::RetireError;

use ash::vk;
use serde::{Serialize, Serializer};
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    InvalidHeaps,
    InvalidTypes,
    InvalidHeapIndex,
    UnknownMemoryType,
    ZeroSize,
    Overflow,
    CountLimit,
    TotalLimit,
    HeapLimit,
    DriverBudget,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Vulkan allocation accounting: {self:?}")
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Usage {
    pub current_bytes: u64,
    pub peak_bytes: u64,
    pub current_count: u32,
    pub peak_count: u32,
    /// Rejected reservations. Driver errors are reported by the caller.
    pub errors: u64,
}

impl Usage {
    fn adding(mut self, bytes: u64) -> Result<Self, Error> {
        self.current_bytes = self
            .current_bytes
            .checked_add(bytes)
            .ok_or(Error::Overflow)?;
        self.current_count = self.current_count.checked_add(1).ok_or(Error::Overflow)?;
        self.peak_bytes = self.peak_bytes.max(self.current_bytes);
        self.peak_count = self.peak_count.max(self.current_count);
        Ok(self)
    }

    fn release(&mut self, bytes: u64) {
        // Only a unique charge can call this, exactly once after admission.
        self.current_bytes -= bytes;
        self.current_count -= 1;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Heap {
    pub size: u64,
    pub device_local: bool,
    pub usage: Usage,
    /// Absent when VK_EXT_memory_budget is unavailable. The estimates belong
    /// to the last driver query, even on a post-destruction ledger snapshot.
    pub driver: Option<DriverBudget>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct DriverBudget {
    pub budget_bytes: u64,
    pub usage_bytes: u64,
    pub available_bytes: u64,
    pub peak_observed_usage_bytes: u64,
    pub min_observed_available_bytes: u64,
    pub samples: u64,
    #[serde(skip)]
    charged_at_query: u64,
}

impl Heap {
    fn observe(&mut self, budget: u64, usage: u64) {
        let available = budget.saturating_sub(usage);
        self.driver = Some(DriverBudget {
            budget_bytes: budget,
            usage_bytes: usage,
            available_bytes: available,
            peak_observed_usage_bytes: self
                .driver
                .map_or(usage, |p| usage.max(p.peak_observed_usage_bytes)),
            min_observed_available_bytes: self
                .driver
                .map_or(available, |p| available.min(p.min_observed_available_bytes)),
            samples: self.driver.map_or(1, |p| p.samples.saturating_add(1)),
            charged_at_query: self.usage.current_bytes,
        });
    }
}

/// Heap index is the Vulkan heap index. Keep unused array entries private
/// and omit them from JSON without a heap allocation on each snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Heaps {
    len: usize,
    entries: [Heap; vk::MAX_MEMORY_HEAPS],
}

impl std::ops::Deref for Heaps {
    type Target = [Heap];

    fn deref(&self) -> &Self::Target {
        &self.entries[..self.len]
    }
}

impl Serialize for Heaps {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self[..].serialize(serializer)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Snapshot {
    pub max_count: u32,
    pub total_limit: Option<u64>,
    pub total: Usage,
    /// Simultaneous reservations across device-local heaps. The driver
    /// observations are separate and may include other memory.
    pub device_local: Usage,
    /// Optional target sets downgraded or skipped after allocation failure.
    pub effect_fallbacks: u64,
    pub heaps: Heaps,
}

impl Snapshot {
    pub(crate) fn released(&self) -> bool {
        let empty = |u: &Usage| u.current_bytes == 0 && u.current_count == 0;
        empty(&self.total)
            && empty(&self.device_local)
            && self.heaps.iter().all(|h| empty(&h.usage))
    }

    fn admit(&mut self, heap: usize, bytes: u64) -> Result<(), Error> {
        if bytes == 0 {
            return Err(Error::ZeroSize);
        }
        let total = self.total.adding(bytes)?;
        if total.current_count > self.max_count {
            return Err(Error::CountLimit);
        }
        if self
            .total_limit
            .is_some_and(|limit| total.current_bytes > limit)
        {
            return Err(Error::TotalLimit);
        }
        let target = &mut self.heaps.entries[heap];
        let usage = target.usage.adding(bytes)?;
        if usage.current_bytes > target.size {
            return Err(Error::HeapLimit);
        }

        // The driver already includes resident allocations. Charge only
        // the growth since the query and never spend a projected release.
        if target.driver.is_some_and(|d| {
            d.available_bytes == 0
                || usage.current_bytes.saturating_sub(d.charged_at_query) > d.available_bytes
        }) {
            return Err(Error::DriverBudget);
        }
        // Only simultaneous reservations can contribute to a peak. Two
        // heaps can reach their individual maximum at different times.
        if target.device_local {
            self.device_local = self.device_local.adding(bytes)?;
        }
        target.usage = usage;
        self.total = total;
        Ok(())
    }
}

#[derive(Debug)]
struct DeviceBudget {
    heap_for_type: [u32; vk::MAX_MEMORY_TYPES],
    type_count: u32,
    state: Mutex<Snapshot>,
}

impl DeviceBudget {
    fn lock(&self) -> MutexGuard<'_, Snapshot> {
        // No driver calls, user callbacks or serialization inside this lock.
        self.state.lock().expect("allocation accounting invariant")
    }
}

/// Clones share a single device budget. A different new() creates an
/// independent budget, even for identical vk memory properties.
#[derive(Clone, Debug)]
pub(crate) struct Ledger(Arc<DeviceBudget>);

impl Ledger {
    pub(crate) fn new(
        props: &vk::PhysicalDeviceMemoryProperties,
        max_count: u32,
        total_limit: Option<u64>,
    ) -> Result<Self, Error> {
        let len = props.memory_heap_count as usize;
        if !(1..=vk::MAX_MEMORY_HEAPS).contains(&len) {
            return Err(Error::InvalidHeaps);
        }
        let types = props.memory_type_count as usize;
        if !(1..=vk::MAX_MEMORY_TYPES).contains(&types) {
            return Err(Error::InvalidTypes);
        }
        let mut heaps = Heaps {
            len,
            entries: [Heap::default(); vk::MAX_MEMORY_HEAPS],
        };
        for (i, h) in props.memory_heaps[..len].iter().enumerate() {
            if h.size == 0 {
                return Err(Error::InvalidHeaps);
            }
            heaps.entries[i] = Heap {
                size: h.size,
                device_local: h.flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL),
                usage: Usage::default(),
                driver: None,
            };
        }
        let mut heap_for_type = [0; vk::MAX_MEMORY_TYPES];
        for (i, ty) in props.memory_types[..types].iter().enumerate() {
            if ty.heap_index >= props.memory_heap_count {
                return Err(Error::InvalidHeapIndex);
            }
            heap_for_type[i] = ty.heap_index;
        }
        Ok(Self(Arc::new(DeviceBudget {
            heap_for_type,
            type_count: props.memory_type_count,
            state: Mutex::new(Snapshot {
                max_count,
                total_limit,
                total: Usage::default(),
                device_local: Usage::default(),
                effect_fallbacks: 0,
                heaps,
            }),
        })))
    }

    fn observe(&self, estimate: &vk::PhysicalDeviceMemoryBudgetPropertiesEXT<'_>) {
        let mut state = self.0.lock();
        for i in 0..state.heaps.len {
            state.heaps.entries[i].observe(estimate.heap_budget[i], estimate.heap_usage[i]);
        }
    }

    /// Reserve the actual allocationSize immediately before allocation.
    /// On allocation failure the local charge drops. On success move it
    /// into the memory owner before attempting further fallible operations.
    pub(crate) fn reserve(&self, memory_type_index: u32, size: u64) -> Result<Charge, Error> {
        let mut state = self.0.lock();
        if memory_type_index >= self.0.type_count {
            state.total.errors = state.total.errors.saturating_add(1);
            return Err(Error::UnknownMemoryType);
        }
        let heap = self.0.heap_for_type[memory_type_index as usize] as usize;
        if let Err(e) = state.admit(heap, size) {
            state.total.errors = state.total.errors.saturating_add(1);
            if state.heaps.entries[heap].device_local {
                state.device_local.errors = state.device_local.errors.saturating_add(1);
            }
            let usage = &mut state.heaps.entries[heap].usage;
            usage.errors = usage.errors.saturating_add(1);
            return Err(e);
        }
        Ok(Charge {
            device: Arc::clone(&self.0),
            heap,
            size,
        })
    }

    /// Publish the handle and receipt as a pair. A driver failure immediately
    /// releases the reservation even if the swapchain owner survives the error.
    pub(super) fn allocate(
        &self,
        info: &vk::MemoryAllocateInfo<'_>,
        driver: impl FnOnce() -> Result<vk::DeviceMemory, vk::Result>,
    ) -> super::Result<(vk::DeviceMemory, Charge)> {
        let receipt = self.reserve(info.memory_type_index, info.allocation_size)?;
        Ok((driver()?, receipt))
    }

    /// The caller builds an isolated, RAII-owned set. A failed candidate is
    /// already destroyed before any lower-resolution attempt. Never hide
    /// validation, programming, or lost-device errors behind a quality change.
    pub(super) fn optional<T>(&self, result: super::Result<Option<T>>) -> super::Result<Option<T>> {
        match result {
            Err(e)
                if matches!(
                    e.downcast_ref::<Error>(),
                    Some(
                        Error::HeapLimit
                            | Error::TotalLimit
                            | Error::CountLimit
                            | Error::DriverBudget
                    )
                ) || matches!(
                    e.downcast_ref::<vk::Result>().copied(),
                    Some(
                        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
                            | vk::Result::ERROR_OUT_OF_HOST_MEMORY
                            | vk::Result::ERROR_TOO_MANY_OBJECTS
                    )
                ) =>
            {
                let mut state = self.0.lock();
                state.effect_fallbacks = state.effect_fallbacks.saturating_add(1);
                Ok(None)
            }
            other => other,
        }
    }

    pub(crate) fn snapshot(&self) -> Snapshot {
        *self.0.lock()
    }
}

/// Keep this non-cloneable receipt alongside the memory, including during
/// retirement. Dropping it only updates accounting and cannot free a handle.
#[must_use = "retain a successful allocation's charge until after free_memory"]
#[derive(Debug)]
pub(crate) struct Charge {
    device: Arc<DeviceBudget>,
    heap: usize,
    size: u64,
}

impl Drop for Charge {
    fn drop(&mut self) {
        let mut state = self.device.lock();
        state.heaps.entries[self.heap].usage.release(self.size);
        if state.heaps.entries[self.heap].device_local {
            state.device_local.release(self.size);
        }
        state.total.release(self.size);
    }
}

/// Owned by the render thread. No Vulkan handles escape into the shared
/// allocation ledger, which remains readable after instance destruction.
pub(super) struct Monitor {
    last: std::time::Instant,
}
impl Monitor {
    pub(super) fn start(
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        ledger: &Ledger,
    ) -> Self {
        Self::sample(instance, physical, ledger);
        Self {
            last: std::time::Instant::now(),
        }
    }
    fn sample(instance: &ash::Instance, physical: vk::PhysicalDevice, ledger: &Ledger) {
        let mut budget = vk::PhysicalDeviceMemoryBudgetPropertiesEXT::default();
        let mut info = vk::PhysicalDeviceMemoryProperties2::default().push_next(&mut budget);
        // SAFETY: created only for a live physical device on the same instance
        // with core >= 1.1 and VK_EXT_memory_budget. The chain is stack-local.
        unsafe {
            instance.get_physical_device_memory_properties2(physical, &mut info);
        }
        ledger.observe(&budget);
    }
    pub(super) fn refresh(
        &mut self,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        ledger: &Ledger,
        force: bool,
    ) {
        if force || self.last.elapsed() >= std::time::Duration::from_secs(1) {
            Self::sample(instance, physical, ledger);
            self.last = std::time::Instant::now();
        }
    }
}
