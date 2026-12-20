//! Adapt fixed-tick selection changes to optional character presentation.
use super::*;
use native_engine::inventory::equipment::Change;
#[cfg(test)]
use native_engine::life::Life;

impl Dashboard {
    pub(crate) fn switch_slot(&mut self, slot: usize) -> Option<(ItemId, DefinitionId, bool)> {
        let p = &mut self.active.as_deref_mut()?.0;
        if !p.actor.choose_slot(slot) {
            return None;
        }
        p.dirty = true;
        let item = p.actor.state.item(p.actor.quick.selected?)?;
        Some((item.id, item.kind, p.catalog[&item.kind].paged))
    }
    pub(crate) fn hand_instance(&self) -> Option<ItemId> {
        self.active.as_deref()?.0.in_hand
    }
    #[cfg(test)]
    pub fn step_equipment(
        &mut self,
        preview: Option<&mut crate::Preview>,
        tick: u64,
        life: &Life,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some((panel, _)) = self.active.as_deref_mut() else {
            return Ok(());
        };
        let was_changing = panel.changing;
        let old = panel.in_hand;
        let change = panel.actor.step_equipment(&mut self.primary, life, tick);
        Self::present_equipment(panel, preview, tick, was_changing, old, change)
    }

    pub(super) fn present_equipment(
        panel: &mut Panel,
        preview: Option<&mut crate::Preview>,
        tick: u64,
        was_changing: bool,
        old: Option<ItemId>,
        change: Change,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if change == Change::Apply {
            panel.show_selection(Instant::now(), old != panel.in_hand);
        }
        if change == Change::Releasing
            && !was_changing
            && let Some(view) = preview
        {
            view.release_held(tick);
            return Ok(());
        }
        if change == Change::Apply {
            let pickup = std::mem::take(&mut panel.pickup_gesture) && !panel.hands_busy();
            if let Some(view) = preview {
                view.equip(panel.equipped());
                let entry = |item: Item| (item.id, panel.catalog[&item.kind].art_id());
                view.set_loadout(
                    crate::character_capture::equipment::Loadout {
                        held: panel.in_hand.and_then(|id| panel.state.item(id)).map(entry),
                        weapons: std::array::from_fn(|i| panel.state.weapon(i as u8).map(entry)),
                    },
                    tick,
                    was_changing,
                )?;
                let page = |item: Item| panel.catalog[&item.kind].paged.then_some(item.kind);
                view.page_ids([
                    panel
                        .in_hand
                        .and_then(|id| panel.state.item(id))
                        .and_then(page),
                    panel.state.weapon(0).and_then(page),
                    panel.state.weapon(1).and_then(page),
                ]);
                if pickup {
                    view.pickup_gesture(tick)?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn sync_equipment(
        &mut self,
        preview: &mut crate::Preview,
        tick: u64,
        life: &Life,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.step_equipment(Some(preview), tick, life)
    }
}
