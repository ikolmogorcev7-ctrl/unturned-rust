//! One-shot notifications only. No replay on repaint, mode change or retry.
use super::*;

#[derive(Default)]
pub(super) struct Pending {
    pub(super) events: Vec<ItemEvent>,
}

impl Pending {
    pub fn queue(&mut self, kind: DefinitionId, cue: Cue) {
        // At most one device queue worth of transient requests between draws.
        if self.events.len() < 128 {
            self.events.push(ItemEvent { kind, cue });
        }
    }
}

impl Panel {
    pub(super) fn stop_drag(&mut self) -> Option<Drag> {
        let drag = self.drag.take()?;
        if let Some(item) = self
            .state
            .item(drag.id)
            .or_else(|| self.state.ground_item(drag.id))
        {
            self.sounds.queue(item.kind, Cue::Inventory);
        }
        Some(drag)
    }
}

impl Dashboard {
    pub fn drain_sounds(
        &mut self,
        mut audio: Option<&mut crate::audio::Playback>,
        listener: [f32; 3],
        feet: [f32; 3],
    ) {
        if let Some((panel, _)) = self.active.as_deref_mut() {
            for event in panel.sounds.events.drain(..) {
                if let Some(out) = audio.as_deref_mut() {
                    out.item(event, listener, feet);
                }
            }
        }
    }
}
