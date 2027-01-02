//! Persistent item particles, with a mutable stream per frame slot.
//! Only the pipeline and descriptors depend on the compatible render pass.
use super::{Renderer, Result, Textures};
use crate::{
    item_billboards::Quad,
    item_particle_draw::ParticleDraw,
    item_particle_stream::{Frame, ParticleStream},
    item_particles::ParticleBank,
};
use ash::vk;

const VS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/item_billboards_vs_main.spv"));
const FS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/item_billboards_fs_main.spv"));

pub(super) struct ParticleGpu {
    // Drop descriptors before the image view to which they refer.
    draw: Option<ParticleDraw>,
    streams: Vec<(ParticleStream, super::allocations::Charge)>,
    image: Textures,
    totals: Submitted,
}

#[derive(Default, serde::Serialize)]
pub(crate) struct Submitted {
    ground: Count,
    third_person: Count,
    first_person: Count,
    portrait: Count,
}
#[derive(Default, serde::Serialize)]
struct Count {
    draws: u64,
    quads: u64,
}

impl Renderer {
    pub(crate) fn particle_submissions(&self) -> Option<&Submitted> {
        self.particles.as_ref().map(|state| &state.totals)
    }

    pub(crate) fn install_particles(&mut self, bank: Option<&ParticleBank>) -> Result<()> {
        super::submission::FrameGuard::check(&self.submission_failed)?;
        let Some(bank) = bank else {
            return self.replace_particles(None);
        };
        // Image + staging. Staging is freed before the stream is created.
        // Old owners remain in the live count until the entire swap succeeds.
        self.allocation_room(2)?;
        let image = Textures::particle(&self.ctx, bank.size(), bank.rgba())?;
        let ctx = &self.ctx;
        let mut streams = Vec::with_capacity(ctx.frame_slots);
        for slot in 0..ctx.frame_slots {
            let mut charge = None;
            // SAFETY: this renderer owns the device through idle and destruction.
            // The memory selector uses the physical device from the same context.
            let stream = unsafe {
                ParticleStream::new(&ctx.device, |req, flags| {
                    self.allocation_room(image.live_memory_allocation_count() + slot as u32 + 1)?;
                    let index = ctx.memory_type(req.memory_type_bits, flags)?;
                    charge = Some(ctx.ledger.reserve(index, req.size)?);
                    Ok(index)
                })?
            };
            streams.push((stream, charge.ok_or("Missing particle stream allocation")?));
        }
        let mut candidate = ParticleGpu {
            draw: None,
            streams,
            image,
            totals: Submitted::default(),
        };
        candidate.recreate(&ctx.device, self.render_pass)?;
        self.replace_particles(Some(candidate))
    }

    fn replace_particles(&mut self, next: Option<ParticleGpu>) -> Result<()> {
        if let Some(old) = self.particles.take() {
            if self.particles_used {
                // Publication is atomic. Even a rejected retirement must put
                // the in-flight owner back before we return the error.
                if let Err((err, old)) = self.retired_particles.push(self.last_submit, old) {
                    self.particles = Some(old);
                    return Err(err.into());
                }
            } else {
                // SAFETY: this bank has no outstanding graphics submission.
                // Its texture upload was completed before it became current.
                unsafe {
                    old.release_completed();
                }
            }
        }
        self.particles = next;
        self.particles_used = false;
        Ok(())
    }
}

impl ParticleGpu {
    /// # Safety
    /// The bank must have no outstanding use, or the device must be lost.
    pub(super) unsafe fn release_completed(mut self) {
        // SAFETY: the owner is consumed and the last use is complete. The
        // draw and stream fields are destroyed before their texture.
        unsafe {
            self.image.mark_complete();
        }
    }
    pub(super) fn note_ground(&mut self, quads: usize) {
        if quads > 0 {
            self.totals.ground.draws += 1;
            self.totals.ground.quads += quads as u64;
        }
    }
    pub(super) fn note_submission(&mut self, first: bool, quads: usize, portrait: usize) {
        if portrait > 0 {
            self.totals.portrait.draws += 1;
            self.totals.portrait.quads += portrait as u64;
        }
        // Count only nonempty draw commands after a successful queue submit.
        if quads == 0 {
            return;
        }
        let count = if first {
            &mut self.totals.first_person
        } else {
            &mut self.totals.third_person
        };
        count.draws += 1;
        count.quads += quads as u64;
    }
    pub(super) fn allocations(&self) -> u32 {
        self.image.live_memory_allocation_count() + self.streams.len() as u32
    }
    pub(super) fn release(&mut self) {
        self.draw.take();
    }
    pub(super) fn recreate(&mut self, device: &ash::Device, pass: vk::RenderPass) -> Result<()> {
        // SAFETY: the upload completed with shader-read layout, and this
        // exact single-layer image outlives the pass-dependent pipeline.
        self.draw =
            Some(unsafe { ParticleDraw::new(device, pass, self.image.particle_view(), VS, FS)? });
        Ok(())
    }

    /// The caller has waited for the sole previous frame fence.
    pub(super) unsafe fn stage(
        &self,
        slot: usize,
        world: &[Quad],
        hands: &[Quad],
        portrait: &[Quad],
    ) -> Result<Prepared<'_>> {
        let draw = self.draw.as_ref().ok_or("Missing particle pipeline")?;
        let stream = &self.streams[slot].0;
        // SAFETY: the selected slot fence has completed. No other slot
        // uses this buffer. The frame retains the mapping across all passes.
        let frame = unsafe { stream.upload(world, hands, portrait)? };
        Ok(Prepared {
            draw,
            frame,
            buffer: stream.buffer(),
        })
    }
}

pub(super) struct Prepared<'a> {
    draw: &'a ParticleDraw,
    frame: Frame<'a>,
    buffer: vk::Buffer,
}

impl Prepared<'_> {
    pub(super) fn host_dependency(&self, device: &ash::Device, cmd: vk::CommandBuffer) {
        let barrier = vk::BufferMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::HOST_WRITE)
            .dst_access_mask(vk::AccessFlags::INDEX_READ | vk::AccessFlags::VERTEX_ATTRIBUTE_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(self.buffer)
            .size(vk::WHOLE_SIZE);
        // SAFETY: same command buffer and live stream, before the scene pass.
        unsafe {
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::HOST,
                vk::PipelineStageFlags::VERTEX_INPUT,
                vk::DependencyFlags::empty(),
                &[],
                &[barrier],
                &[],
            )
        };
    }

    pub(super) fn record(&self, cmd: vk::CommandBuffer, hands: bool) -> Result<()> {
        let b = if hands {
            self.frame.hands()
        } else {
            self.frame.world()
        };
        self.record_batch(cmd, b)
    }

    pub(super) fn record_portrait(&self, cmd: vk::CommandBuffer) -> Result<()> {
        self.record_batch(cmd, self.frame.portrait())
    }

    fn record_batch(
        &self,
        cmd: vk::CommandBuffer,
        b: &crate::item_particle_stream::Batch,
    ) -> Result<()> {
        if b.quads == 0 {
            return Ok(());
        }
        // SAFETY: immediately after the matching opaque camera in subpass 0,
        // before any depth clear or change of viewport, after host_dependency.
        unsafe { self.draw.record(cmd, b.vertices, b.indices, b.quads)? };
        Ok(())
    }
}
