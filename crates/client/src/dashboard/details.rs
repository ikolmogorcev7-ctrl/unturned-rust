//! Item selection, shortcuts and shared pointer geometry. SDK c8f74c43
//! PlayerDashboardInventoryUI.cs:551-666 and PlayerEquipment.cs:2968-3012.
use super::*;
use layout::rect;
use winit::keyboard::KeyCode;

// Verified static description extensions. They never authorize an action
// or modify simulated effects. Dynamic values still come from the item.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CardNote {
    pub text: String,
    #[serde(default)]
    pub warning: bool,
    #[serde(default)]
    pub gap_after: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Details {
    #[serde(default)]
    pub notes: Vec<CardNote>,
    pub category: String,
    pub description: String,
    pub usable: bool,
    #[serde(default)]
    pub show_quality: Option<bool>,
    pub fill_label: Option<String>,
    pub water: u8,
    pub health: u8,
    pub food: u8,
    pub bleeding: bool,
    pub bones: bool,
    pub spoilage_warning: Option<String>,
    pub treatment: Option<medical::Treatment>,
    pub refill: Option<refill::Actions>,
}
impl Details {
    pub(super) fn warmth_seconds(&self) -> u32 {
        self.treatment
            .as_ref()
            .map_or(0, |t| (t.warmth as f32 / 12.5).round_ties_even() as u32)
    }

    // The automatic English card sorts within the beneficial and harmful
    // groups. It shows definition values, never the projected change.
    pub(super) fn stats(&self, quality: u8) -> impl Iterator<Item = (&str, u8, bool)> {
        let t = self.treatment.as_ref();
        let mold = quality < 50 && (self.food > 0 || self.water > 0);
        [
            ("Fixes bones.", 0, false, self.bones),
            ("Stops bleeding.", 0, false, self.bleeding),
            ("Restores Food: ", self.food, false, false),
            ("Restores Health: ", self.health, false, false),
            (
                "Restores Immunity: ",
                t.map_or(0, |t| t.disinfectant),
                false,
                false,
            ),
            ("Restores Oxygen: ", t.map_or(0, |t| t.oxygen), false, false),
            (
                "Restores Stamina: ",
                t.map_or(0, |t| t.energy),
                false,
                false,
            ),
            ("Restores Water: ", self.water, false, false),
            (
                self.spoilage_warning.as_deref().unwrap_or(""),
                0,
                true,
                mold,
            ),
            ("Infection Damage: ", t.map_or(0, |t| t.virus), true, false),
        ]
        .into_iter()
        .filter_map(|(label, value, bad, enabled)| {
            (!label.is_empty() && (value > 0 || enabled)).then_some((label, value, bad))
        })
    }

    pub fn valid(&self) -> bool {
        self.refill.as_ref().is_none_or(|clips| {
            self.usable
                && self.treatment.is_none()
                && self.fill_label.is_none()
                && self.show_quality != Some(true)
                && self.water == 0
                && self.food == 0
                && self.health == 0
                && !self.bleeding
                && !self.bones
                && clips.valid()
        }) && self.treatment.as_ref().is_none_or(|t| {
            self.usable
                && !t.action.is_empty()
                && t.ticks > 0
                && (self.health > 0
                    || self.bleeding
                    || self.bones
                    || self.food > 0
                    || self.water > 0
                    || t.virus > 0
                    || t.disinfectant > 0
                    || t.energy > 0
                    || t.vision > 0
                    || t.warmth > 0
                    || t.oxygen > 0)
        }) && self.spoilage_warning.as_ref().is_none_or(|s| {
            !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
        }) && self.fill_label.as_ref().is_none_or(|s| {
            !s.trim().is_empty() && s.len() <= 32 && !s.chars().any(char::is_control)
        }) && self.notes.len() <= 16
            && self.notes.iter().all(|note| {
                !note.text.trim().is_empty()
                    && note.text.len() <= 128
                    && !note.text.chars().any(char::is_control)
            })
            && self.category.len() <= 32
            && self.description.len() <= 256
            && !self
                .description
                .chars()
                .chain(self.category.chars())
                .any(char::is_control)
    }
}
const KEYS: [&str; 8] = ["3", "4", "5", "6", "7", "8", "9", "0"];
pub(super) fn digit(key: KeyCode) -> Option<usize> {
    use KeyCode::*;
    [
        Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    ]
    .iter()
    .position(|k| *k == key)
}

#[derive(Default)]
pub(super) struct QuickSlots {
    items: [Option<ItemId>; KEYS.len()],
    pub(super) selected: Option<ItemId>,
    weapons: [Option<ItemId>; 2],
}
impl QuickSlots {
    pub fn bindings(&self) -> impl Iterator<Item = (&'static str, ItemId)> + '_ {
        ["1", "2"]
            .into_iter()
            .chain(KEYS)
            .zip(self.weapons.iter().chain(&self.items))
            .filter_map(|(label, id)| Some((label, (*id)?)))
    }
    pub fn key(&self, id: ItemId) -> Option<&'static str> {
        if let Some(i) = self.weapons.iter().position(|v| *v == Some(id)) {
            return Some(["1", "2"][i]);
        }
        self.items
            .iter()
            .position(|v| *v == Some(id))
            .map(|n| KEYS[n])
    }
    pub fn assign(&mut self, index: usize, id: ItemId) {
        self.unbind(id);
        self.items[index] = Some(id);
    }
    pub(super) fn unbind(&mut self, id: ItemId) {
        for slot in &mut self.items {
            if *slot == Some(id) {
                *slot = None;
            }
        }
    }
    pub(super) fn replace_consumed(&mut self, spent: ItemId, replacement: ItemId) {
        if let Some(index) = self.items.iter().position(|v| *v == Some(spent)) {
            self.assign(index, replacement);
        }
    }
    pub fn clear(&mut self, index: usize) {
        self.items[index] = None;
    }
    pub(super) fn swapped(&mut self, state: &Inventory, a: ItemId, b: ItemId) {
        // SDK hotkeys 3–0 refer to a definition at an address. After
        // exchanging identical copies that address contains the other ID.
        let same = state
            .item(a)
            .zip(state.item(b))
            .is_some_and(|(x, y)| x.kind == y.kind);
        for key in &mut self.items {
            if *key == Some(a) {
                *key = same.then_some(b);
            } else if *key == Some(b) {
                *key = same.then_some(a);
            }
        }
        if self.selected == Some(a) || self.selected == Some(b) {
            self.selected = None;
        }
    }
    pub fn reconcile(&mut self, state: &Inventory) {
        self.weapons = std::array::from_fn(|i| state.weapon(i as u8).map(|w| w.id));
        for slot in &mut self.items {
            *slot = slot.filter(|id| {
                state
                    .item(*id)
                    .and_then(|i| i.place)
                    .is_some_and(|p| p.page >= 2 && p.page != state.nearby().page)
            });
        }
        self.selected = self.selected.filter(|id| {
            state.item(*id).is_some_and(|i| {
                i.place.is_some_and(|p| {
                    p.page != state.nearby().page
                        && state.definition(i.kind).unwrap().slot.allows(p.page)
                })
            })
        });
    }
    pub fn choose(&mut self, key: KeyCode) -> bool {
        let item = match key {
            KeyCode::Digit1 => self.weapons[0],
            KeyCode::Digit2 => self.weapons[1],
            _ => {
                let Some(i) = digit(key) else {
                    return false;
                };
                self.items[i]
            }
        };
        if let Some(id) = item {
            self.selected = (self.selected != Some(id)).then_some(id);
        }
        true
    }
}

pub(super) struct Card {
    pub panel: Rect,
    pub preview: Rect,
    pub info: Rect,
    pub actions: Rect,
    pub buttons: [Rect; 2],
}
impl Card {
    pub fn new(layout: &Layout, [x, y]: [f32; 2], size: Size) -> Self {
        let wide = size[0] > size[1];
        let (w, h) = if wide { (530., 390.) } else { (490., 330.) };
        let [sw, sh] = layout.size;
        let s = layout.scale.min(sw / w).min(sh / h);
        let x = (x - w * s * 0.5).clamp(0., (sw - w * s).max(0.));
        let y = (y - h * s * 0.5).clamp(0., (sh - h * s).max(0.));
        let make = |a: f32, b: f32, c: f32, d: f32| rect(x + a * s, y + b * s, c * s, d * s);
        let (preview, info, bx, by) = if wide {
            (
                make(10., 10., 510., 210.),
                make(10., 230., 250., 150.),
                270.,
                230.,
            )
        } else {
            (
                make(10., 10., 210., 310.),
                make(230., 10., 250., 150.),
                230.,
                170.,
            )
        };
        Self {
            panel: make(0., 0., w, h),
            preview,
            info,
            actions: make(bx, by, w - 280., 150.),
            // The action column keeps its 280-unit width offset in both layouts.
            buttons: [by, by + 40.].map(|top| make(bx, top, w - 280., 30.)),
        }
    }
}

impl Panel {
    pub(super) fn bindable(&self, id: ItemId) -> bool {
        self.state.item(id).is_some_and(|i| {
            i.place
                .is_some_and(|p| p.page >= 2 && p.page != self.state.nearby().page)
                && self.catalog[&i.kind]
                    .definition
                    .slot
                    .allows(self.state.hands().page)
                && self.catalog[&i.kind].details.usable
        })
    }
    // PlayerDashboardInventoryUI.cs:643–666. Hotkey_Unset in the English
    // locale omits 0 even though the last quick slot accepts it.
    pub(super) fn hotkey_hint(&self, id: ItemId) -> Option<&'static str> {
        self.quick
            .key(id)
            .or_else(|| self.bindable(id).then_some("[3-9]"))
    }

    pub(super) fn quick_transfer(&self, id: ItemId) -> Action {
        let page = self.state.item(id).unwrap().place.unwrap().page;
        Action::Transfer(
            id,
            if page == self.state.nearby().page {
                self.state.hands().page
            } else {
                self.state.nearby().page
            },
        )
    }
    pub(super) fn actions(&self, id: ItemId) -> [Option<CardAction>; 2] {
        use CardAction::*;
        let item = self
            .state
            .item(id)
            .expect("selection references a live item");
        if item
            .place
            .is_some_and(|p| p.page == self.state.nearby().page)
        {
            return [Some(Take), None];
        }
        let entry = &self.catalog[&item.kind];
        let primary = if entry.definition.storage.is_some() {
            Wear
        } else if !entry.details.usable || !entry.definition.slot.allows(item.place.unwrap().page) {
            return [Some(Drop), None];
        } else if self.quick.selected == Some(id) {
            Dequip
        } else {
            Equip
        };
        [Some(primary), Some(Drop)]
    }
    pub(super) fn selection_card(&self, id: ItemId, pos: [f32; 2]) -> Card {
        let e = &self.catalog[&self.state.item(id).unwrap().kind];
        let mut card = Card::new(&self.layout, pos, e.definition.size);
        let actions = self.card_scroll.views[1];
        let width = actions.area(card.actions).mask.width;
        for button in &mut card.buttons {
            button.width = width;
            button.y -= actions.offset * self.layout.scale;
        }
        card
    }
    pub(super) fn card_click(&mut self, id: ItemId, pos: [f32; 2], cursor: [f32; 2]) {
        let card = self.selection_card(id, pos);
        if !self.card_scroll.views[1]
            .area(card.actions)
            .mask
            .contains(cursor)
        {
            return;
        }
        let Some(n) = card.buttons.iter().position(|b| b.contains(cursor)) else {
            return;
        };
        // A carried item closes its card on removal, not on request.
        // Nearby closes the card even when a pickup fails.
        let revision = self.state.revision();
        match self.actions(id)[n] {
            Some(CardAction::Equip) => self.try_draw(id),
            Some(CardAction::Dequip) => {
                self.check_action(id);
                if self.quick.selected != Some(id) {
                    self.context = None;
                }
            }
            Some(CardAction::Wear) => self.apply(revision, Action::Wear(id)),
            Some(CardAction::Take) => {
                self.context = None;
                self.apply(revision, self.quick_transfer(id));
            }
            Some(CardAction::Drop) => self.apply(revision, self.quick_transfer(id)),
            None => {}
        }
        if self.state.revision() != revision {
            self.context = None;
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CardAction {
    Take,
    Drop,
    Wear,
    Equip,
    Dequip,
}
impl CardAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Take => "Take",
            Self::Drop => "Drop",
            Self::Wear => "Wear",
            Self::Equip => "Equip",
            Self::Dequip => "Dequip",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supplemental_lines_are_bounded_and_display_only() {
        let mut d = Details::default();
        for _ in 0..16 {
            d.notes.push(CardNote {
                text: "A".repeat(128),
                warning: true,
                gap_after: false,
            });
        }
        assert!(d.valid());
        assert_eq!(d.stats(0).count(), 0);
        d.notes.push(CardNote {
            text: "line".into(),
            warning: false,
            gap_after: true,
        });
        assert!(!d.valid());
        d.notes.pop();
        for text in ["  ".into(), "x\ny".into(), "è".repeat(65)] {
            d.notes[0].text = text;
            assert!(!d.valid());
        }
    }

    #[test]
    fn card_order_and_mold_follow_the_definition_even_when_the_penalty_rounds_to_zero() {
        let mut d = Details {
            food: 55,
            health: 10,
            spoilage_warning: Some("warning".into()),
            ..Default::default()
        };
        assert_eq!(
            d.stats(49).collect::<Vec<_>>(),
            [
                ("Restores Food: ", 55, false),
                ("Restores Health: ", 10, false),
                ("warning", 0, true)
            ]
        );
        assert_eq!(d.stats(50).count(), 2);
        d.food = 0;
        d.health = 75;
        d.bones = true;
        d.bleeding = true;
        assert_eq!(
            d.stats(0).collect::<Vec<_>>(),
            [
                ("Fixes bones.", 0, false),
                ("Stops bleeding.", 0, false),
                ("Restores Health: ", 75, false)
            ]
        );
    }
}
