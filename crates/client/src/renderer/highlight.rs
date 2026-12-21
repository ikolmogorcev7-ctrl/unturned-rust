//! Optional screen-space outline. The mask and two alternating R8 targets
//! live for one swapchain. The quality setting belongs to the launch profile.
use super::{
    Renderer, Result,
    blur::{Background, Effect},
};
use crate::highlight::Filter;
use ash::vk;

#[derive(Clone, Copy)]
pub(super) enum Pass {
    Scene,
    Pause,
    Mask,
    Filter,
    Resume,
}
impl Pass {
    pub fn format(self, scene: vk::Format) -> vk::Format {
        match self {
            Self::Mask | Self::Filter => vk::Format::R8_UNORM,
            _ => scene,
        }
    }
}

fn reduced(size: vk::Extent2D, factor: u32) -> vk::Extent2D {
    vk::Extent2D {
        width: (size.width / factor).max(1),
        height: (size.height / factor).max(1),
    }
}

pub(super) struct Halo {
    device: ash::Device,
    pub mask: Background,
    work: [Background; 2],
    filter: Filter,
    pub pause: vk::RenderPass,
    resume: vk::RenderPass,
    resume_menu: vk::RenderPass,
}
impl Halo {
    pub const ALLOCATION_COUNT: u32 = 3;
    pub fn new(renderer: &Renderer, filter: Filter) -> Result<Option<Self>> {
        renderer.allocation_room(Self::ALLOCATION_COUNT)?;
        let small = reduced(renderer.extent, filter.factor);
        let Some(mut mask) = Background::target(renderer, renderer.extent, Pass::Mask)? else {
            return Ok(None);
        };
        let Some(mut a) = Background::target(renderer, small, Pass::Filter)? else {
            return Ok(None);
        };
        let Some(b) = Background::target(renderer, small, Pass::Filter)? else {
            return Ok(None);
        };
        mask.prepare_pipeline(
            &renderer.ctx.programs,
            renderer.render_pass,
            Effect::Composite,
        )?;
        a.prepare_pipeline(&renderer.ctx.programs, a.pass, Effect::Filter)?;
        let color = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        let mut halo = Self {
            device: renderer.ctx.device.clone(),
            mask,
            work: [a, b],
            filter,
            pause: renderer.create_pass(Pass::Pause, color)?,
            resume: vk::RenderPass::null(),
            resume_menu: vk::RenderPass::null(),
        };
        halo.resume = renderer.create_pass(Pass::Resume, vk::ImageLayout::PRESENT_SRC_KHR)?;
        halo.resume_menu = renderer.create_pass(Pass::Resume, color)?;
        Ok(Some(halo))
    }
    pub fn resume(&self, menu: bool) -> vk::RenderPass {
        if menu { self.resume_menu } else { self.resume }
    }
    /// Input and output never alias. The first draw reduces the mask only
    /// when needed. The filter keeps offsets in units of the smaller image.
    pub fn blur(
        &self,
        cmd: vk::CommandBuffer,
        extent: vk::Extent2D,
        begin: impl Fn(vk::RenderPass, vk::Framebuffer, vk::Extent2D, [f32; 4]),
    ) -> vk::DescriptorSet {
        let f = self.filter;
        let small = reduced(extent, f.factor);
        self.mask.make_readable(cmd);
        let mut source = self.mask.set;
        let mut next = 0;
        let mut step = |size: vk::Extent2D, offset: f32| {
            let dst = &self.work[next];
            begin(dst.pass, dst.framebuffer, small, [0.; 4]);
            self.work[0].sample(
                cmd,
                &[source, self.mask.set],
                Some([
                    size.width as f32,
                    size.height as f32,
                    offset,
                    f.intensity,
                    0.,
                    0.,
                    0.,
                    0.,
                ]),
            );
            // SAFETY: begin entered this compatible pass on the same command buffer.
            unsafe {
                self.device.cmd_end_render_pass(cmd);
            }
            dst.make_readable(cmd);
            source = dst.set;
            next ^= 1;
        };
        if extent != small {
            step(extent, 0.);
        }
        for i in 0..f.passes {
            step(small, f.offset(i));
        }
        source
    }
    pub fn composite(
        &self,
        cmd: vk::CommandBuffer,
        extent: vk::Extent2D,
        blurred: vk::DescriptorSet,
        alpha: f32,
        [r, g, b]: [f32; 3],
    ) {
        let size = reduced(extent, self.filter.factor);
        self.mask.sample(
            cmd,
            &[blurred, self.mask.set],
            Some([
                size.width as f32,
                size.height as f32,
                -1.,
                alpha,
                r,
                g,
                b,
                0.,
            ]),
        );
    }
}
impl Drop for Halo {
    fn drop(&mut self) {
        // SAFETY: no pending commands reference these passes at swapchain
        // teardown. Partially constructed owners never submitted work.
        unsafe {
            for pass in [self.pause, self.resume, self.resume_menu] {
                self.device.destroy_render_pass(pass, None);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_is_nonempty_and_preserves_full_resolution_at_ultra() {
        for (i, f, o) in [
            (1, 4, 1),
            (3, 4, 1),
            (1919, 4, 479),
            (3440, 2, 1720),
            (3440, 1, 3440),
        ] {
            assert_eq!(
                reduced(
                    vk::Extent2D {
                        width: i,
                        height: 1
                    },
                    f
                ),
                vk::Extent2D {
                    width: o,
                    height: 1
                }
            );
        }
    }
}
