//! The health pass shares the scene target machinery with menu blur.
//! Keep the tint separate from cached overlay packets and portrait ranges.
use super::{
    Pass, Renderer, Result,
    blur::{Background, Effect},
};

#[derive(Default)]
pub(super) struct Health {
    target: Option<Background>,
    pub(super) retry: super::effect_retry::Retry,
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
        if blend > 0. && self.health.target.is_none() && self.health.retry.ready(self.last_submit) {
            let candidate =
                Background::target(self, self.extent, Pass::Scene).and_then(|mut bg| {
                    if let Some(target) = &mut bg {
                        target.prepare_pipeline(
                            &self.ctx.programs,
                            self.render_pass,
                            Effect::Grayscale,
                        )?;
                    }
                    Ok(bg)
                });
            let pressure = candidate.is_err();
            self.health.target = self.ctx.ledger.optional(candidate)?;
            if self.health.target.is_none() {
                self.health
                    .retry
                    .failed(self.last_submit, pressure, "Health grayscale");
            } else {
                self.health.retry.recovered("Health grayscale");
            }
        }
        self.health.blend = blend;
        self.health.tint = tint;
        Ok(())
    }
}
