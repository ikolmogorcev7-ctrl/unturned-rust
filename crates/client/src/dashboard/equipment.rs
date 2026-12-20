//! Adapt fixed-tick selection changes to optional character presentation.
use super::*;
use native_engine::{inventory::equipment::Change, life::Life};

impl Dashboard {
    pub fn step_equipment(
        &mut self,
        preview: Option<&mut crate::Preview>,
        tick: u64,
        life: &Life,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some((panel, _)) = self.active.as_deref_mut() else {
            return Ok(());
        };
        let change = self.selection.step(
            tick,
            panel.state.revision(),
            panel.quick.selected,
            panel.climbing,
        );
        let was_changing = panel.changing;
        panel.changing = change == Change::Releasing;
        if change == Change::Apply {
            if panel.in_hand != panel.quick.selected {
                let duration = panel
                    .quick
                    .selected
                    .and_then(|id| panel.state.item(id))
                    .and_then(|item| self.equip_ticks.get(&item.kind).copied());
                self.primary.equip(life, tick, duration);
            }
            panel.commit_selection(Instant::now());
        }
        panel.equip_complete = self.primary.ready(life);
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
                let entry = |item: Item| (item.id, item.kind);
                view.set_loadout(
                    crate::character_capture::equipment::Loadout {
                        held: panel.in_hand.and_then(|id| panel.state.item(id)).map(entry),
                        weapons: std::array::from_fn(|i| panel.state.weapon(i as u8).map(entry)),
                    },
                    tick,
                    was_changing,
                )?;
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
