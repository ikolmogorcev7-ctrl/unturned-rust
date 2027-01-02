//! Adapt fixed-tick selection changes to optional character presentation.
mod resume;
use super::*;
use native_engine::inventory::equipment::Change;
#[cfg(test)]
use native_engine::life::Life;

/// Hints never select an item or advance its animation. A paged skin and
/// its shared animation template have distinct identities and lifetimes.
fn hints(ids: impl Iterator<Item = DefinitionId>) -> [Option<DefinitionId>; 2] {
    let mut ids = ids;
    let first = ids.next();
    [first, ids.find(|k| Some(*k) != first)]
}

impl Panel {
    /// Share the visual projection only. Applying a selection also produces
    /// notifications and may consume a pickup gesture. Resuming does neither.
    fn install_loadout(
        &self,
        view: &mut crate::Preview,
        tick: u64,
        restart: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let held = self.held().and_then(|id| self.state.item(id));
        let weapons = [0, 1].map(|slot| self.state.weapon(slot));
        let model = |item: Item| (item.id, self.catalog[&item.kind].art_id());
        view.equip(self.equipped());
        view.set_loadout(
            crate::character_capture::equipment::Loadout {
                held: held.map(model),
                weapons: weapons.map(|weapon| weapon.map(model)),
            },
            tick,
            restart,
        )?;
        let page = |item: Item| self.catalog[&item.kind].paged.then_some(item.kind);
        view.page_ids([held, weapons[0], weapons[1]].map(|item| item.and_then(page)));
        Ok(())
    }

    fn candidates(&self) -> impl Iterator<Item = &Entry> {
        self.actor
            .selected()
            .into_iter()
            .chain(self.actor.quick().iter().skip(2).flatten())
            .filter_map(|id| self.actor.state.item(id))
            .filter_map(|item| self.catalog.get(&item.kind))
    }
    fn templates(&self) -> [Option<DefinitionId>; 2] {
        hints(
            self.candidates()
                .map(Entry::art_id)
                .filter(|id| self.animated.contains(id)),
        )
    }
}

impl Dashboard {
    pub(crate) fn page_hints(&self) -> [Option<DefinitionId>; 2] {
        self.active.as_deref().map_or([None; 2], |(panel, _)| {
            hints(
                panel
                    .candidates()
                    .filter(|e| e.paged)
                    .map(|e| e.definition.id),
            )
        })
    }
}

#[cfg(test)]
#[test]
fn hints_keep_selected_priority_and_skip_duplicate_templates() {
    assert_eq!(
        hints([13, 13, 13, 14, 15].into_iter()),
        [Some(13), Some(14)]
    );
    assert_eq!(hints([13, 13].into_iter()), [Some(13), None]);
    assert_eq!(hints(std::iter::empty()), [None; 2]);
}

impl Dashboard {
    pub(crate) fn switch_slot(&mut self, slot: usize) -> Option<(ItemId, DefinitionId, bool)> {
        let p = &mut self.active.as_deref_mut()?.0;
        if !p.item_command(ItemCommand::Slot(slot)).slot_changed {
            return None;
        }
        p.dirty = true;
        let item = p.actor.state.item(p.actor.selected()?)?;
        Some((item.id, item.kind, p.catalog[&item.kind].paged))
    }
    pub(crate) fn hand_instance(&self) -> Option<ItemId> {
        self.active.as_deref()?.0.held()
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
        let old = panel.held();
        let change = panel
            .actor
            .inventory
            .step_equipment(&mut panel.actor.buttons, life, tick);
        Self::present_equipment(panel, preview, tick, was_changing, old, change)
    }

    pub(super) fn present_equipment(
        panel: &mut Panel,
        mut preview: Option<&mut crate::Preview>,
        tick: u64,
        was_changing: bool,
        old: Option<ItemId>,
        change: Change,
    ) -> Result<(), Box<dyn std::error::Error>> {
        panel.reconcile_pointer();
        if let Some(view) = preview.as_deref_mut() {
            view.prefetch_held(panel.templates());
        }
        if change == Change::Apply {
            panel.show_selection(Instant::now(), old != panel.held());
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
                // Applying the same instance cancels its release in the
                // actor. Its original draw clock and ready frame survive.
                let returning = was_changing && old.is_some() && old == panel.held();
                if returning {
                    view.cancel_release();
                }
                // Moving the hand to another weapon slot dequips the old
                // cell before the new draw. Its ID and artwork can be
                // identical to the last frame still held by the preview.
                // A change elsewhere in the bag keeps the old clock.
                let restart = old != panel.held() || (was_changing && !returning);
                panel.install_loadout(view, tick, restart)?;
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

pub(super) fn initial_hints(
    panel: &Panel,
    shortcuts: [Option<ItemId>; 8],
) -> [Option<DefinitionId>; 2] {
    hints(
        shortcuts
            .into_iter()
            .flatten()
            .filter_map(|id| panel.actor.state.item(id))
            .filter_map(|item| panel.catalog.get(&item.kind))
            .map(Entry::art_id)
            .filter(|id| panel.animated.contains(id)),
    )
}
