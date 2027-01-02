//! A batch owns all destinations until its one completion token retires.
//! Its constructors and submissions run on the renderer thread.
use super::super::upload::{self, Uploads};
use super::{DeviceContext, Result, Sampler, TextureEncoding, Textures, UploadSampling};

pub(super) struct Prepared {
    pub texture: Textures,
    pub format: ash::vk::Format,
    pub data: Vec<u8>,
}

pub(in super::super) struct Batch<'a> {
    ctx: &'a DeviceContext,
    // Drop order matters on every early return: retire in-flight commands
    // before destroying any image that a queue may still reference.
    uploads: Uploads,
    destinations: Vec<Textures>,
    ticket: Option<upload::Token>,
}

impl<'a> Batch<'a> {
    pub(in super::super) fn new(ctx: &'a DeviceContext, bytes: u64, count: usize) -> Result<Self> {
        if !(1..=64).contains(&count) || !(4..=64 << 20).contains(&bytes) {
            return Err("Invalid aggregate image batch".into());
        }
        ctx.retire_upload(true)?;
        let mut destinations = Vec::new();
        destinations.try_reserve_exact(count)?;
        // SAFETY: ctx owns the selected physical device, its queried limits and
        // live logical device. Its renderer thread alone submits to the queues.
        // Ownership may move into ctx until the graphics queue retires the copy.
        let uploads = unsafe {
            let mem = ctx
                .base
                .instance
                .get_physical_device_memory_properties(ctx.physical);
            let limits = ctx
                .base
                .instance
                .get_physical_device_properties(ctx.physical)
                .limits;
            let config = upload::Config {
                graphics: upload::Queue {
                    handle: ctx.queue,
                    family: ctx.family,
                },
                transfer: ctx
                    .transfer
                    .map(|(handle, family)| upload::Queue { handle, family }),
                timeline: ctx.timeline,
                slots: 1,
                bytes_per_slot: bytes,
                // The caller already reserved a staging allocation. Allow
                // device padding without increasing the logical data cap.
                budget_bytes: bytes.checked_add(1 << 20).ok_or("Staging size overflow")?,
                available_allocations: 1,
            };
            Uploads::new(&ctx.device, &mem, &limits, config, &ctx.ledger)?
        };
        Ok(Self {
            ctx,
            uploads,
            destinations,
            ticket: None,
        })
    }

    pub(in super::super) fn material(
        &mut self,
        dimensions: [u32; 2],
        layers: &[&[u8]],
        encoding: TextureEncoding,
        sampler: Option<&Sampler>,
    ) -> Result<()> {
        let sampling = sampler.map_or(UploadSampling::NearestV1, UploadSampling::Explicit);
        self.stage(Textures::prepare_image(
            self.ctx, dimensions, layers, encoding, sampling,
        )?)
    }

    pub(super) fn stage(&mut self, prepared: Prepared) -> Result<()> {
        let Prepared {
            mut texture,
            format,
            data,
        } = prepared;
        if self.ticket.is_some() || self.destinations.len() >= 64 {
            return Err("Batch closed or full".into());
        }
        let src = upload::Image {
            image: texture.image,
            format,
            width: texture.sampling_info.width,
            height: texture.sampling_info.height,
            layers: texture.stats.layers,
            mip_levels: texture.stats.mip_levels,
            bytes: &data,
        };
        // From here the upload queue can reference this image.
        texture.last_use_complete = false;
        self.destinations.push(texture);
        // SAFETY: prepare_image is the only constructor. Its exclusive,
        // freshly bound RGBA images have not left UNDEFINED layout. Their
        // mip chains are contiguous; enqueue copies data before returning.
        // The entire collection stays private until completion, even on error.
        unsafe { self.uploads.enqueue(src)? }.ok_or("Inconsistent texture upload plan")?;
        Ok(())
    }

    pub(in super::super) fn submit(&mut self) -> Result<()> {
        if self.ticket.is_some() {
            return Err("Repeated image batch submission".into());
        }
        self.ticket = Some(self.uploads.flush()?.ok_or("Empty image batch")?);
        Ok(())
    }

    pub(in super::super) fn finish(self) -> Result<Vec<Textures>> {
        self.publish(false)
    }

    pub(super) fn publish(mut self, synchronous: bool) -> Result<Vec<Textures>> {
        let token = self.ticket.ok_or("Missing image batch submission")?;
        let incomplete = !self.uploads.poll(token)?;
        // A particle bank can be retired without a draw or an idle wait.
        // Explicit memory caps keep their existing staging peak guarantee.
        let defer = incomplete && !synchronous && self.ctx.ledger.snapshot().total_limit.is_none();
        if incomplete && !defer && !self.uploads.wait(token, u64::MAX)? {
            return Err("Texture transfer timed out".into());
        }
        let stats = self.uploads.stats();
        if stats.batches != 1 || stats.images != self.destinations.len() as u64 {
            return Err("Texture upload accounting mismatch".into());
        }
        if defer {
            self.ctx.retire_upload(true)?;
        }
        let mut totals = self.ctx.transfers.get();
        totals.images = totals.images.saturating_add(stats.images);
        totals.batches = totals.batches.saturating_add(stats.batches);
        totals.submissions = totals.submissions.saturating_add(stats.submits);
        totals.bytes = totals.bytes.saturating_add(stats.bytes);
        totals.max_command_pools = totals.max_command_pools.max(stats.pools);
        totals.max_staging_bytes = totals.max_staging_bytes.max(stats.allocation_bytes);
        totals.deferred += u64::from(defer);
        totals.waits += u64::from(incomplete && !defer);
        if defer {
            self.ctx.pending_upload.replace(Some((self.uploads, token)));
        }
        self.ctx.transfers.set(totals);
        #[cfg(test)]
        for t in &mut self.destinations {
            t.uploads += 1;
        }
        Ok(self.destinations)
    }
}
