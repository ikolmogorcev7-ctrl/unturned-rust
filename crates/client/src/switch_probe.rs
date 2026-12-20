//! Bounded window probe. Separate the gameplay holster interval from the
//! frames spent waiting for a matching mesh and a sampled hand pose.
use super::{Preview, dashboard::Dashboard, renderer::Renderer};
use native_engine::inventory::ItemId;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Switches {
    pending: Option<Pending>,
    samples: Vec<Sample>,
    dropped: usize,
}

struct Pending {
    id: ItemId,
    kind: u16,
    paged: bool,
    requested: u64,
    applied: Option<(u64, Instant)>,
    pose: Option<(u64, Instant)>,
}

#[derive(serde::Serialize)]
struct Sample {
    kind: u16,
    first_person: bool,
    request: u64,
    apply: u64,
    pose: u64,
    available: u64,
    pose_us: u128,
    available_us: u128,
}

impl Switches {
    pub fn tick(
        &mut self,
        panel: &mut Dashboard,
        tick: u64,
        frame: u64,
    ) -> Result<(), &'static str> {
        if !tick.is_multiple_of(80) {
            return Ok(());
        }
        // Regular hotkeys 3, 0, 3, 6 (paged food, water, paged food, flask).
        let slot = [2, 9, 2, 5][(tick / 80 % 4) as usize];
        let (id, kind, paged) = panel.switch_slot(slot).ok_or("Missing switch probe slot")?;
        if self.pending.is_some() {
            self.dropped += 1;
        }
        self.pending = Some(Pending {
            id,
            kind,
            paged,
            requested: frame,
            applied: None,
            pose: None,
        });
        Ok(())
    }
    pub fn applied(&mut self, panel: &Dashboard, frame: u64) {
        if let Some(p) = &mut self.pending
            && p.applied.is_none()
            && panel.hand_instance() == Some(p.id)
        {
            p.applied = Some((frame, Instant::now()));
        }
    }
    pub fn sampled(&mut self, preview: &Preview, frame: u64) {
        if let Some(p) = &mut self.pending
            && p.applied.is_some()
            && p.pose.is_none()
            && preview.inspect_availability().0
        {
            p.pose = Some((frame, Instant::now()));
        }
    }
    pub fn submitted(&mut self, preview: &Preview, r: &Renderer, frame: u64) {
        let Some(p) = &self.pending else { return };
        let (Some((apply, at)), Some((pose, ready)), Some(view)) =
            (p.applied, p.pose, preview.current_view())
        else {
            return;
        };
        if p.paged && !r.hand_page_available(p.kind) {
            return;
        }
        if self.samples.len() < 512 {
            self.samples.push(Sample {
                kind: p.kind,
                first_person: !view.show_body,
                request: p.requested,
                apply,
                pose,
                available: frame,
                pose_us: ready.duration_since(at).as_micros(),
                available_us: at.elapsed().as_micros(),
            });
        } else {
            self.dropped += 1;
        }
        self.pending = None;
    }
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({"samples":self.samples, "unfinished":self.pending.is_some(),"dropped":self.dropped})
    }
}
