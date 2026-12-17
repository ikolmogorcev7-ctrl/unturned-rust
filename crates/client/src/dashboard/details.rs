//! Item selection, shortcuts and shared pointer geometry. SDK c8f74c43
//! PlayerDashboardInventoryUI.cs:551-666 and PlayerEquipment.cs:2968-3012.
use super::*;
use layout::rect;
use winit::keyboard::KeyCode;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Details {
    pub category: String,
    pub description: String,
    pub usable: bool,
    pub water: u8,
    pub health: u8,
    pub food: u8,
    pub bleeding: bool,
    pub bones: bool,
}
impl Details {
    pub fn valid(&self) -> bool {
        self.category.len() <= 32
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
    selected: Option<ItemId>,
}
impl QuickSlots {
    pub fn key(&self, id: ItemId) -> Option<&'static str> {
        self.items
            .iter()
            .position(|v| *v == Some(id))
            .map(|n| KEYS[n])
    }
    pub fn assign(&mut self, index: usize, id: ItemId) {
        for slot in &mut self.items {
            if *slot == Some(id) {
                *slot = None;
            }
        }
        self.items[index] = Some(id);
    }
    pub fn clear(&mut self, index: usize) {
        self.items[index] = None;
    }
    pub fn reconcile(&mut self, state: &Inventory) {
        for slot in self.items.iter_mut().chain([&mut self.selected]) {
            *slot = slot.filter(|id| {
                state
                    .item(*id)
                    .and_then(|i| i.place)
                    .is_some_and(|p| p.page != state.nearby().page)
            });
        }
    }
}

pub(super) struct Card {
    pub panel: Rect,
    pub preview: Rect,
    pub info: Rect,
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
            buttons: [make(bx, by, 210., 30.), make(bx, by + 40., 210., 30.)],
        }
    }
}

impl Panel {
    pub(super) fn bindable(&self, id: ItemId) -> bool {
        self.state.item(id).is_some_and(|i| {
            i.place.is_some_and(|p| p.page != self.state.nearby().page)
                && self.catalog[&i.kind].details.usable
        })
    }
    // Drawing already resolved this entry. Scanning every ground item by
    // instance ID for each visible icon would multiply the cost of scrolling.
    pub(super) fn item_quality(&self, id: ItemId, entry: &Entry) -> Option<u8> {
        self.condition.get(&id).copied().or_else(|| {
            (entry.definition.storage.is_some() || entry.details.water != 0).then_some(100)
        })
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
        } else if !entry.details.usable {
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
        Card::new(&self.layout, pos, e.definition.size)
    }
    pub(super) fn card_click(&mut self, id: ItemId, pos: [f32; 2], cursor: [f32; 2]) {
        let card = self.selection_card(id, pos);
        let Some(n) = card.buttons.iter().position(|b| b.contains(cursor)) else {
            return;
        };
        match self.actions(id)[n] {
            // Local selection only. Hand models and use belong to the next stage.
            Some(CardAction::Equip) => self.quick.selected = Some(id),
            Some(CardAction::Dequip) => self.quick.selected = None,
            Some(CardAction::Wear) => self.apply(self.state.revision(), Action::Wear(id)),
            Some(CardAction::Take | CardAction::Drop) => {
                self.apply(self.state.revision(), self.quick_transfer(id))
            }
            None => {}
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
