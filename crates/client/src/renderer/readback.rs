//! Explicit screenshot transfer and CPU readback.
use super::*;

impl Renderer {
    pub(super) fn record_capture(&self, image_index: u32) {
        // SAFETY: the acquired image is owned by this frame. Its color writes precede
        // transfer reads; copy completion is made visible to the host before mapping.
        unsafe {
            let d = &self.ctx.device;
            let to_transfer = [vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .new_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.images[image_index as usize])
                .subresource_range(color_range())];
            d.cmd_pipeline_barrier(
                self.frame.command,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &to_transfer,
            );
            let region = [vk::BufferImageCopy::default()
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(vk::ImageAspectFlags::COLOR)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: self.extent.width,
                    height: self.extent.height,
                    depth: 1,
                })];
            d.cmd_copy_image_to_buffer(
                self.frame.command,
                self.images[image_index as usize],
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                self.readback,
                &region,
            );
            let host_read = [vk::BufferMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::HOST_READ)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .buffer(self.readback)
                .offset(0)
                .size(vk::WHOLE_SIZE)];
            d.cmd_pipeline_barrier(
                self.frame.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &host_read,
                &[],
            );
            let to_present = [vk::ImageMemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::TRANSFER_READ)
                .old_layout(vk::ImageLayout::TRANSFER_SRC_OPTIMAL)
                .new_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                .image(self.images[image_index as usize])
                .subresource_range(color_range())];
            d.cmd_pipeline_barrier(
                self.frame.command,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &to_present,
            );
        }
    }

    pub(super) fn write_capture(&self, path: &Path) -> Result<()> {
        let bytes = u64::from(self.extent.width) * u64::from(self.extent.height) * 4;
        let length = usize::try_from(bytes)?;
        let mut pixels = vec![0_u8; length];
        // SAFETY: fence completion covers the transfer and HOST_READ barrier.
        // HOST_COHERENT memory needs no invalidate. Always unmap before fallible I/O.
        unsafe {
            let d = &self.ctx.device;
            d.wait_for_fences(&[self.frame.fence], true, u64::MAX)?;
            let mapped =
                d.map_memory(self.readback_memory, 0, bytes, vk::MemoryMapFlags::empty())?;
            ptr::copy_nonoverlapping(mapped.cast::<u8>(), pixels.as_mut_ptr(), length);
            d.unmap_memory(self.readback_memory);
        }
        if matches!(
            self.format,
            vk::Format::B8G8R8A8_SRGB | vk::Format::B8G8R8A8_UNORM
        ) {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        let file = std::fs::File::create_new(path)?;
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(file),
            self.extent.width,
            self.extent.height,
        );
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&pixels)?;
        writer.finish()?;
        Ok(())
    }
}
