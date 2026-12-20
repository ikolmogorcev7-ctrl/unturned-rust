//! The health pass shares the scene target machinery with menu blur.
//! Keep the tint separate from cached overlay packets and portrait ranges.
use super::{
    Pass, Renderer, Result,
    blur::{Background, Effect},
};

#[derive(Default)]
pub(super) struct Health {
    target: Option<Background>,
    unavailable: bool,
    pub(super) blend: f32,
    pub(super) tint: Option<[u32; 32]>,
}

impl Health {
    pub(super) fn active(&self) -> Option<&Background> {
        self.target.as_ref().filter(|_| self.blend > 0.)
    }

    pub(super) fn allocations(&self) -> u32 {
        u32::from(self.target.is_some())
    }
}

impl Renderer {
    pub(crate) fn set_health_effects(&mut self, blend: f32, tint: Option<[u32; 32]>) -> Result<()> {
        // Allocate on first need, reuse across healing and subsequent hits.
        // Dropped with the swapchain before destroying the shared depth view.
        if blend > 0. && self.health.target.is_none() && !self.health.unavailable {
            if let Some(mut target) = Background::target(self, self.extent, Pass::Scene)? {
                target.prepare_pipeline(&self.ctx.programs, self.render_pass, Effect::Grayscale)?;
                self.health.target = Some(target);
            } else {
                self.health.unavailable = true;
                eprintln!("Health grayscale unavailable for {:?}", self.format);
            }
        }
        self.health.blend = blend;
        self.health.tint = tint;
        Ok(())
    }
}
