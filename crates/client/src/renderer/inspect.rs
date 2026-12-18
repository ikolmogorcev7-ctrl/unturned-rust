//! Keep the Inspect attachment with its exact list of opaque triangles.
//! Its simulation continues even when another overlay owns the window.
use super::{
    Renderer, Result,
    portrait_particles::{Placement, Run},
};
use crate::{inspect_projection, item_billboards::Camera, item_emitters::Key};
use ash::vk;
use glam::Mat4;

#[derive(Clone, Copy)]
pub(crate) struct InspectSource {
    pub key: Key,
    pub mesh_from_node: Mat4,
}

pub(crate) struct PortraitRun {
    pub source: Option<InspectSource>,
    pub camera: inspect_projection::Camera,
    pub mesh: Run,
}

pub(super) struct Cached {
    source: Option<InspectSource>,
    place: Placement,
}

pub(super) struct ViewportLimits {
    dimensions: [u32; 2],
    bounds: [f32; 2],
}

impl ViewportLimits {
    pub(super) fn new(limits: &vk::PhysicalDeviceLimits) -> Self {
        Self {
            dimensions: limits.max_viewport_dimensions,
            bounds: limits.viewport_bounds_range,
        }
    }

    fn accepts(&self, [x, y, w, h]: [f32; 4]) -> bool {
        let [lo, hi] = self.bounds;
        let [mw, mh] = self.dimensions;
        w > 0.
            && w <= mw as f32
            && h > 0.
            && h <= mh as f32
            && x >= lo
            && y >= lo
            && x + w <= hi
            && y + h <= hi
    }
}

impl Renderer {
    pub(crate) fn finish_dashboard(
        &mut self,
        pass: Option<PortraitRun>,
        dy: f32,
        clips: super::overlay_clip::Clips,
    ) -> Result<()> {
        // overlay_items() invalidated both caches. Publish them together
        // only after checking ranges against this list and target extent.
        let mut portrait = None;
        let mut triangles = None;
        if let Some(pass) = pass {
            let place =
                pass.mesh
                    .finish(&self.overlay_items, &pass.camera, dy, self.dimensions())?;
            triangles = pass.mesh.triangles();
            if let Some(place) = place {
                if !self.ctx.viewport_limits.accepts(place.viewport()) {
                    return Err("Inspect viewport beyond device limits".into());
                }
                portrait = Some(Cached {
                    source: pass.source,
                    place,
                });
            }
        }
        let plan = clips.prepare(self.overlay_items.len(), self.dimensions(), triangles)?;
        self.overlay_plan = Some(plan);
        self.portrait = portrait;
        Ok(())
    }

    pub(crate) fn portrait_camera(&self) -> Option<(InspectSource, &Camera)> {
        let pose = self.portrait.as_ref()?;
        Some((pose.source?, pose.place.camera()))
    }

    pub(super) fn portrait_end(&self, count: usize) -> Result<Option<usize>> {
        if count == 0 {
            return Ok(None);
        }
        let cached = self.portrait.as_ref().ok_or("Missing Inspect attachment")?;
        if cached.source.is_none()
            || self.overlay.is_none()
            || cached.place.triangles().end > self.overlay_items.len()
        {
            return Err("Stale Inspect overlay".into());
        }
        Ok(cached.place.after(count)?)
    }
}

#[test]
fn partial_slide_uses_the_full_viewport_within_device_bounds() {
    let limits = ViewportLimits {
        dimensions: [820, 820],
        bounds: [-1600., 1600.],
    };
    assert!(limits.accepts([-185., 270., 820., 820.]));
    assert!(limits.accepts([-1600., 780., 820., 820.]));
    assert!(!limits.accepts([-1601., 780., 820., 820.]));
    assert!(!limits.accepts([0., 781., 820., 820.]));
    assert!(!limits.accepts([0., 0., 821., 821.]));
    assert!(!limits.accepts([0., f32::NAN, 40., 40.]));
}
