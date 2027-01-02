//! Compare queued offline cues with committed private results from Room.
//! The preview and audio device are absent. The hand gate is checked at Apply.
use super::*;
use crate::dashboard::tests::peer::{Pair, neutral};
use native_engine::inventory::equipment::Change;
use native_host::network::{Effect, Notice, PanelFeed, PanelState, SeatImage, Transfer};

mod late;

fn cell(page: u8, x: u32, y: u32) -> Place {
    Place {
        page,
        cell: [x, y],
        turn: 0,
    }
}

fn sound(kind: DefinitionId, cue: Cue) -> ItemEvent {
    ItemEvent { kind, cue }
}

fn eyes() -> [f32; 3] {
    [0., Player::spawn([0.; 3]).eye_height(), 0.]
}

fn show(feed: &mut PanelFeed, image: &SeatImage, expected: &[Notice]) -> PanelState {
    let frame = feed.present(image, Some(eyes()), |_, _| true).unwrap();
    assert_eq!(frame.notices().copied().collect::<Vec<_>>(), expected);
    assert_eq!((frame.missed(), frame.suppressed()), (0, 0));
    frame
}

struct Trial {
    panel: Panel,
    player: Player,
    life: Life,
    gestures: HeldActions,
    world: World,
    sim: Simulator,
    pair: Pair,
    seat: usize,
    feed: PanelFeed,
    observer: PanelFeed,
    omit_next_view: bool,
}

impl Trial {
    fn new(seat: usize) -> Self {
        Self::with_ids(seat, 1, 2)
    }

    fn with_ids(seat: usize, bag_id: ItemId, loose_id: ItemId) -> Self {
        let (bx, lx) = if bag_id < loose_id { (0, 2) } else { (1, 0) };
        // No carried templates to renumber for the guest. Map spawns would
        // advance only one personal revision before the first release.
        let profile = json!({
            "schema":1,"hands":{"page":2,"size":[2,2]},"nearby":{"page":8,"size":[8,3]},
            "catalog":[
                {"definition":{"id":22,"size":[1,1]},"usable":true,"equip_ticks":28,
                 "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}},
                {"definition":{"id":23,"size":[2,2],"storage":{"page":3,"size":[7,4]}},"usable":false,
                 "ground":{"half":[0.23,0.31,0.16],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.16}}
            ],
            "loot_seed":7,"spawns":[],"shortcuts":[null,null,null,null,null,null,null,null],
            "items":[
                {"id":bag_id,"kind":23,"quality":83,"fill_percent":91,"place":{"page":8,"cell":[bx,0]}},
                {"id":loose_id,"kind":22,"quality":67,"fill_percent":43,"place":{"page":8,"cell":[lx,0]}},
                {"id":3,"kind":22,"quality":54,"fill_percent":26,"place":{"page":8,"cell":[3,0]}}
            ]
        });
        let pair = Pair::new(&serde_json::to_vec(&profile).unwrap());
        let (_, mut panel, _) = from_ground_profile(profile);
        let bag = panel
            .actor
            .rules()
            .get(23)
            .unwrap()
            .ground
            .unwrap()
            .shape()
            .unwrap();
        panel.ground.as_mut().unwrap().shapes.insert(23, bag);
        let player = Player::spawn([0.; 3]);
        panel
            .initialize_ground(&player, DropWorld::default())
            .unwrap();
        panel.set_mode(Mode::Inventory);
        show_nearby(&mut panel);
        for (id, kind, quality, fill, x) in [
            (bag_id, 23, 83, 91, bx),
            (loose_id, 22, 67, 43, lx),
            (3, 22, 54, 26, 3),
        ] {
            let item = panel.state.item(id).unwrap();
            assert_eq!(
                (item.kind, item.quality, item.fill_percent, item.place),
                (kind, quality, fill, Some(cell(8, x, 0)))
            );
        }
        assert_eq!(panel.state.gameplay_revision(), 0);
        let mut trial = Self {
            panel,
            player,
            life: Life::default(),
            gestures: HeldActions::default(),
            world: empty_world(),
            sim: Simulator::new(1).unwrap(),
            pair,
            seat,
            feed: PanelFeed::default(),
            observer: PanelFeed::default(),
            omit_next_view: false,
        };
        trial.present(&[], places(&trial.panel.state));
        trial.observe();
        assert!(trial.panel.sounds.events.is_empty());
        trial
    }

    fn body(&self, id: ItemId) -> &Body {
        self.panel.ground.as_ref().unwrap().bodies.get(id).unwrap()
    }

    fn observe(&mut self) {
        let other = self.pair.receive(1 - self.seat);
        let frame = show(&mut self.observer, &other, &[]);
        self.check_bodies(&other);
        assert_eq!(frame.actor.state.gameplay_revision(), 0);
        if self.world.tick == 0 {
            self.compare(&frame, places(&self.panel.state));
        }
    }

    fn check_bodies(&self, image: &SeatImage) {
        let p = &self.panel;
        assert_eq!(image.local().tick, self.world.tick);
        assert_eq!(image.ground().len(), p.state.ground_items().count());
        for id in 1..=3 {
            if let Some(item) = image.ground().get(&id) {
                let body = self.body(id);
                let local = p.state.ground_item(id).unwrap();
                assert_eq!(
                    Item {
                        place: local.place,
                        ..item.item(8)
                    },
                    local
                );
                assert_eq!(item.pose.base, body.base.to_array());
                assert_eq!(item.pose.rotation, body.rotation.to_array());
                assert_eq!(item.anchor, body.anchor.to_array());
                assert_eq!(
                    item.take(0, PickupTarget::Nearby),
                    body.take(0, PickupTarget::Nearby)
                );
            } else {
                assert!(p.ground.as_ref().unwrap().bodies.get(id).is_none());
            }
        }
    }

    fn compare(&self, frame: &PanelState, layout: [Option<Place>; 3]) {
        let p = &self.panel;
        assert_eq!(
            frame.actor.state.gameplay_revision(),
            p.state.gameplay_revision()
        );
        assert_eq!(
            (frame.actor.selected(), frame.actor.held()),
            (p.selected(), p.held())
        );
        assert_eq!(frame.actor.state.items().len(), 3);
        for (id, place) in [1, 2, 3].into_iter().zip(layout) {
            let item = p.state.item(id).unwrap();
            // Only page 8 has independent per-display placement.
            if place != item.place {
                assert_eq!((item.place.unwrap().page, place.unwrap().page), (8, 8));
            }
            assert_eq!(frame.actor.state.item(id), Some(Item { place, ..item }));
        }
    }

    fn present(&mut self, expected: &[Notice], layout: [Option<Place>; 3]) {
        let image = self.pair.receive(self.seat);
        let frame = show(&mut self.feed, &image, expected);
        assert_eq!(frame.reset, self.world.tick == 0);
        self.check_bodies(&image);
        self.compare(&frame, layout);
        let repeat = show(&mut self.feed, &image, &[]);
        assert!(!repeat.reset);
        self.compare(&repeat, layout);
    }

    fn step(&mut self, cmd: Command, pickup: bool, hand: Option<ItemId>) -> Vec<ItemEvent> {
        let tick = self.world.tick + 1;
        let p = &mut self.panel;
        assert_eq!(p.state.gameplay_revision(), tick - 1);
        assert!(p.mode == Mode::Inventory && p.sounds.events.is_empty() && !p.pickup_gesture);
        self.pair.play(self.seat, cmd);
        self.pair.step();
        assert!(p.commit_item_input(tick, true, &self.player, DropWorld::default()));
        let input = PlayerTick {
            tick,
            input: Default::default(),
            desired: cmd.stance,
            ladder: LadderInput::default(),
            direction: Vec3::NEG_Z,
            lean: None,
            world: &mut self.world,
            simulator: &self.sim,
            scene: Scene::default(),
            attached: false,
        };
        let hands = p
            .advance_player(
                input,
                &mut self.player,
                &mut self.life,
                &mut self.gestures,
                0.,
            )
            .unwrap()
            .hands
            .unwrap();
        assert_eq!(p.pickup_gesture, pickup);
        assert_eq!(
            (p.selected(), p.held(), p.hands_busy()),
            (hand, hand, hand.is_some())
        );
        if pickup {
            assert_eq!(hands.equipment, Change::Apply);
        }
        Dashboard::present_equipment(
            p,
            None,
            tick,
            hands.was_changing,
            hands.previous_hand,
            hands.equipment,
        )
        .unwrap();
        if !std::mem::take(&mut self.omit_next_view) {
            show_nearby(p);
        }
        assert_eq!(p.state.gameplay_revision(), tick);
        assert!(!p.pickup_gesture && p.mode == Mode::Inventory);
        let cues = std::mem::take(&mut p.sounds.events);
        self.observe();
        cues
    }

    fn edit(&mut self, action: Action) -> Vec<ItemEvent> {
        self.panel.apply(self.panel.state.revision(), action);
        let inventory = Some(Edit {
            revision: self.world.tick,
            action,
        });
        self.step(
            Command {
                inventory,
                ..neutral()
            },
            false,
            None,
        )
    }

    fn take(
        &mut self,
        id: ItemId,
        target: PickupTarget,
        place: Option<Place>,
        hand: Option<ItemId>,
    ) {
        let image = self.feed.image().unwrap();
        let request =
            image.ground()[&id].take(image.local().actor().state.gameplay_revision(), target);
        let anchor = self.body(id).anchor;
        let p = &mut self.panel;
        let kind = p.state.item(id).unwrap().kind;
        let revision = p.state.revision();
        match target {
            PickupTarget::Nearby => p.apply(revision, p.quick_transfer(id)),
            PickupTarget::Cell(to) => p.commit_drag(Edit {
                revision,
                action: Action::Move(id, to),
            }),
            PickupTarget::Aim => unreachable!(),
        }
        let world = sound(kind, Cue::World(anchor));
        let ground = Some(request);
        let cues = self.step(
            Command {
                ground,
                ..neutral()
            },
            true,
            hand,
        );
        if place.is_none() {
            assert_eq!(cues, [sound(kind, Cue::Wear), world]);
        } else if hand == Some(id) {
            assert_eq!(cues, [world, sound(kind, Cue::Equip)]);
        } else {
            assert_eq!(cues, [world]);
        }
        assert_eq!(self.panel.state.item(id).unwrap().place, place);
        let result = Transfer::Pickup {
            kind,
            appeared: 0,
            anchor: anchor.to_array(),
            gesture: hand.is_none(),
            worn: place.is_none(),
        };
        let notice = Notice {
            tick: self.world.tick,
            effect: Effect::Ground { id, result },
        };
        self.present(&[notice], places(&self.panel.state));
    }
}

#[test]
fn automatic_wear_follows_the_pickup_gesture_gate_on_both_seats() {
    for seat in 0..2 {
        for hand in [None, Some(3)] {
            let mut t = Trial::new(seat);
            if hand.is_some() {
                t.take(3, PickupTarget::Nearby, Some(cell(2, 0, 0)), hand);
            }
            t.take(1, PickupTarget::Nearby, None, hand);
        }
    }
}

#[test]
fn a_cell_take_leaves_wear_for_a_separate_turn() {
    for seat in 0..2 {
        let mut t = Trial::new(seat);
        let to = cell(2, 0, 0);
        t.take(1, PickupTarget::Cell(to), Some(to), None);
        assert_eq!(t.edit(Action::Wear(1)), [sound(23, Cue::Wear)]);
        assert_eq!(t.panel.state.item(1).unwrap().place, None);
        let effect = Effect::Changed {
            id: 1,
            wear: Some(23),
            draw_requested: false,
        };
        t.present(&[Notice { tick: 2, effect }], places(&t.panel.state));
    }
}

#[derive(Clone, Copy, Debug)]
enum Gap {
    None,
    SkipDisplay,
    SkipDelivery,
}

fn places(state: &Inventory) -> [Option<Place>; 3] {
    [1, 2, 3].map(|id| state.item(id).unwrap().place)
}

fn nearby(xs: [u32; 3]) -> [Option<Place>; 3] {
    xs.map(|x| Some(cell(8, x, 0)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BagSpace {
    Blocked,
    Free,
    FreeAfterReopen,
}

fn reopen(t: &mut Trial, expected: [Option<Place>; 3]) {
    use winit::keyboard::KeyCode::Tab;
    let image = t.feed.image().unwrap().clone();
    let tick = image.local().tick;
    let p = &mut t.panel;
    p.key(Tab, None, false);
    assert_eq!(p.mode, Mode::Closed);
    show_nearby(p);
    let hidden = t.feed.present(&image, None, |_, _| true).unwrap();
    assert!(
        hidden
            .actor
            .state
            .items()
            .iter()
            .all(|i| i.place.is_none_or(|place| place.page != 8))
    );
    assert_eq!(
        (hidden.notices().len(), hidden.missed(), hidden.suppressed()),
        (0, 0, 0)
    );
    assert!(p.open_key(Tab));
    show_nearby(p);
    assert_eq!(p.mode, Mode::Inventory);
    assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
    assert_eq!(places(&p.state), expected);
    assert_eq!(p.state.gameplay_revision(), tick);
    let shown = show(&mut t.feed, &image, &[]);
    t.check_bodies(&image);
    t.compare(&shown, expected);
}

fn spill_and_drop(seat: usize, blocked: bool, gap: Gap) -> Trial {
    spill_views(
        seat,
        if blocked {
            BagSpace::Blocked
        } else {
            BagSpace::Free
        },
        gap,
        false,
    )
}

fn spill_views(seat: usize, space: BagSpace, gap: Gap, omit_local: bool) -> Trial {
    let blocked = space == BagSpace::Blocked;
    let moved = space == BagSpace::FreeAfterReopen;
    let mut t = Trial::new(seat);
    t.take(1, PickupTarget::Nearby, None, None);
    let inside = cell(3, 0, 0);
    t.take(2, PickupTarget::Cell(inside), Some(inside), None);
    if moved {
        assert_eq!(
            places(&t.panel.state),
            [None, Some(inside), Some(cell(8, 3, 0))]
        );
        reopen(&mut t, [None, Some(inside), Some(cell(8, 0, 0))]);
    }
    let occupied = cell(2, 1, 1);
    if blocked {
        t.take(3, PickupTarget::Cell(occupied), Some(occupied), None);
    }
    let removed = if blocked { 4 } else { 3 };
    assert_eq!(t.panel.state.item(2).unwrap().place, Some(inside));
    t.omit_next_view = omit_local;
    assert!(t.edit(Action::Remove(1)).is_empty());
    assert_eq!(t.world.tick, removed);
    let silent = Notice {
        tick: removed,
        effect: Effect::Changed {
            id: 1,
            wear: None,
            draw_requested: false,
        },
    };
    let spilled = if blocked { &[1, 2][..] } else { &[2][..] };
    for &id in spilled {
        assert!(t.panel.state.ground_item(id).is_some());
        assert_eq!(t.observer.image().unwrap().ground()[&id].appeared, removed);
    }
    // Already listed items stay put. Slot order for new visible items
    // must not depend on the order in which the equipment was emptied.
    let mut layout = nearby([0, 2, 3]);
    let (id, kind) = if blocked {
        layout[2] = Some(occupied);
        (3, 22)
    } else {
        layout[0] = Some(cell(2, 0, 0));
        layout[1] = Some(cell(8, u32::from(moved), 0));
        if moved {
            layout[2] = Some(cell(8, 0, 0));
        }
        (1, 23)
    };
    if !omit_local {
        assert_eq!(places(&t.panel.state), layout);
    }
    let mut expected = Vec::new();
    match gap {
        Gap::None => t.present(&[silent], layout),
        Gap::SkipDisplay => {
            let unseen = t.pair.receive(seat);
            t.check_bodies(&unseen);
            assert_eq!(unseen.local().actor().state.gameplay_revision(), removed);
            expected.push(silent);
        }
        Gap::SkipDelivery => expected.push(silent),
    }
    // The following command addresses a carried ID, never a projected cell.
    assert_eq!(t.panel.state.gameplay_revision(), removed);
    t.panel
        .apply(t.panel.state.revision(), t.panel.quick_transfer(id));
    let ground = Some(GroundRequest {
        revision: removed,
        id,
        action: GroundAction::Drop,
    });
    let cues = t.step(
        Command {
            ground,
            ..neutral()
        },
        false,
        None,
    );
    let anchor = t.body(id).anchor;
    assert_eq!(cues, [sound(kind, Cue::World(anchor))]);
    let result = Transfer::Drop {
        kind,
        anchor: anchor.to_array(),
    };
    expected.push(Notice {
        tick: removed + 1,
        effect: Effect::Ground { id, result },
    });
    // If the player saw the contents fall first, the separate bag
    // release must keep that place. A single display of both starts
    // with the lower ID. Neither choice changes the two receipts.
    let ordered = |together| {
        nearby(match (space, together) {
            (BagSpace::FreeAfterReopen, true) => [1, 3, 0],
            (BagSpace::FreeAfterReopen, false) => [2, 1, 0],
            (BagSpace::Free, false) => [1, 0, 3],
            _ => [0, 2, 3],
        })
    };
    let offline = ordered(omit_local);
    let received = ordered(!matches!(gap, Gap::None));
    assert_eq!(places(&t.panel.state), offline);
    t.present(&expected, received);
    let stable = t.panel.state.clone();
    show_nearby(&mut t.panel);
    assert_eq!(t.panel.state, stable);
    assert!(t.panel.sounds.events.is_empty() && !t.panel.pickup_gesture);
    let ground = t.feed.image().unwrap().ground();
    assert_eq!(ground[&id].appeared, removed + 1);
    for &loose in spilled {
        assert_eq!(ground[&loose].appeared, removed);
    }
    t
}

#[test]
fn only_the_contents_fall_when_the_bag_fits_in_hands() {
    for seat in 0..2 {
        spill_and_drop(seat, false, Gap::None);
    }
}

#[test]
fn simultaneous_spill_orders_the_same_visible_batch_on_both_panels() {
    for seat in 0..2 {
        spill_and_drop(seat, true, Gap::None);
    }
}

#[test]
fn reopening_the_same_tick_packs_both_displays_without_replaying_the_spill() {
    for seat in 0..2 {
        for blocked in [true, false] {
            let mut t = spill_and_drop(seat, blocked, Gap::None);
            let image = t.feed.image().unwrap().clone();
            let turns = if blocked { 5 } else { 4 };
            assert_eq!(image.local().tick, turns);
            assert_eq!(
                places(&t.panel.state),
                nearby(if blocked { [0, 2, 3] } else { [1, 0, 3] })
            );
            reopen(&mut t, nearby([0, 2, 3]));
            let first = PanelFeed::default()
                .present(&image, Some(eyes()), |_, _| true)
                .unwrap();
            assert!(first.reset);
            assert_eq!(
                (first.notices().len(), first.missed(), first.suppressed()),
                (0, 0, turns)
            );
            t.compare(&first, nearby([0, 2, 3]));
        }
    }
}

#[test]
fn skipping_a_frame_or_delivery_preserves_order_without_replaying_the_spill() {
    for seat in 0..2 {
        for gap in [Gap::SkipDisplay, Gap::SkipDelivery] {
            spill_and_drop(seat, true, gap);
        }
    }
}

#[test]
fn the_lower_id_can_belong_to_the_contents_instead_of_the_bag() {
    for seat in 0..2 {
        let mut t = Trial::with_ids(seat, 2, 1);
        t.take(2, PickupTarget::Nearby, None, None);
        for (id, to) in [(1, cell(3, 0, 0)), (3, cell(2, 1, 1))] {
            t.take(id, PickupTarget::Cell(to), Some(to), None);
        }
        assert!(t.edit(Action::Remove(2)).is_empty());
        let positions = [
            Some(cell(8, 0, 0)),
            Some(cell(8, 1, 0)),
            Some(cell(2, 1, 1)),
        ];
        assert_eq!(places(&t.panel.state), positions);
        t.present(
            &[Notice {
                tick: 4,
                effect: Effect::Changed {
                    id: 2,
                    wear: None,
                    draw_requested: false,
                },
            }],
            positions,
        );
        let before = t.panel.state.clone();
        show_nearby(&mut t.panel);
        assert_eq!(t.panel.state, before);
        assert_eq!(t.panel.state.gameplay_revision(), 4);
        assert!(t.panel.sounds.events.is_empty());
    }
}

#[test]
fn the_same_display_history_places_distinct_releases_together_or_on_separate_turns() {
    for seat in 0..2 {
        for gap in [Gap::None, Gap::SkipDisplay, Gap::SkipDelivery] {
            for space in [BagSpace::Free, BagSpace::Blocked] {
                for skip_local in [true, false] {
                    spill_views(seat, space, gap, skip_local);
                }
            }
        }
    }
}

#[test]
fn an_existing_item_at_the_front_stays_there_until_the_next_visit() {
    for seat in 0..2 {
        for gap in [Gap::None, Gap::SkipDisplay, Gap::SkipDelivery] {
            let together = !matches!(gap, Gap::None);
            let mut t = spill_views(seat, BagSpace::FreeAfterReopen, gap, together);
            assert_eq!(
                places(&t.panel.state),
                nearby(if together { [1, 3, 0] } else { [2, 1, 0] })
            );
            reopen(&mut t, nearby([0, 2, 3]));
        }
    }
}
