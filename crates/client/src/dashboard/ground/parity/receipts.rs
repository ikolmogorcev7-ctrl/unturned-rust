//! Compare queued offline cues with committed private results from Room.
//! The preview and audio device are absent. The hand gate is checked at Apply.
use super::*;
use crate::dashboard::tests::peer::{Pair, neutral};
use native_engine::inventory::equipment::Change;
use native_host::network::{Effect, Notice, PanelFeed, PanelState, SeatImage, Transfer};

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
}

impl Trial {
    fn new(seat: usize) -> Self {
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
                {"id":1,"kind":23,"quality":83,"fill_percent":91,"place":{"page":8,"cell":[0,0]}},
                {"id":2,"kind":22,"quality":67,"fill_percent":43,"place":{"page":8,"cell":[2,0]}},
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
        for (id, kind, quality, fill, x) in
            [(1, 23, 83, 91, 0), (2, 22, 67, 43, 2), (3, 22, 54, 26, 3)]
        {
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
        show_nearby(p);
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

fn spill_and_drop(seat: usize, blocked: bool, gap: Gap) -> Trial {
    let mut t = Trial::new(seat);
    t.take(1, PickupTarget::Nearby, None, None);
    let inside = cell(3, 0, 0);
    t.take(2, PickupTarget::Cell(inside), Some(inside), None);
    let occupied = cell(2, 1, 1);
    if blocked {
        t.take(3, PickupTarget::Cell(occupied), Some(occupied), None);
    }
    let removed = if blocked { 4 } else { 3 };
    assert_eq!(t.panel.state.item(2).unwrap().place, Some(inside));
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
    // The local removal places the contents first. A simultaneous
    // arrival in NearbyGrid places the lower ID (the bag) first.
    let mut local = nearby([1, 0, 3]);
    let mut peer = nearby([0, 2, 3]);
    let (id, kind) = if blocked {
        local[2] = Some(occupied);
        peer[2] = Some(occupied);
        (3, 22)
    } else {
        local[0] = Some(cell(2, 0, 0));
        peer = local;
        (1, 23)
    };
    assert_eq!(places(&t.panel.state), local);
    let mut expected = Vec::new();
    match gap {
        Gap::None => t.present(&[silent], peer),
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
    // A continuous view must preserve every other address across Drop.
    let index = (id - 1) as usize;
    local[index] = Some(cell(8, if blocked { 3 } else { 1 }, 0));
    peer[index] = local[index];
    assert_eq!(places(&t.panel.state), local);
    t.present(&expected, peer);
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
fn counterexample_simultaneous_spill_orders_the_bag_and_contents_differently() {
    for seat in 0..2 {
        spill_and_drop(seat, true, Gap::None);
    }
}

#[test]
fn counterexample_reopening_keeps_the_offline_spill_order_on_the_same_tick() {
    use winit::keyboard::KeyCode::Tab;
    for seat in 0..2 {
        let mut t = spill_and_drop(seat, true, Gap::None);
        let image = t.feed.image().unwrap().clone();
        assert_eq!(image.local().tick, 5);
        let p = &mut t.panel;
        p.key(Tab, None, false);
        assert_eq!(p.mode, Mode::Closed);
        show_nearby(p);
        let hidden = t.feed.present(&image, None, |_, _| true).unwrap();
        assert!(hidden.actor.state.items().is_empty());
        assert_eq!(
            (hidden.notices().len(), hidden.missed(), hidden.suppressed()),
            (0, 0, 0)
        );
        assert!(p.open_key(Tab));
        show_nearby(p);
        assert_eq!(p.mode, Mode::Inventory);
        assert!(p.sounds.events.is_empty() && !p.pickup_gesture);
        assert_eq!(places(&p.state), nearby([1, 0, 3]));
        let shown = show(&mut t.feed, &image, &[]);
        t.check_bodies(&image);
        t.compare(&shown, nearby([0, 2, 3]));
        let first = PanelFeed::default()
            .present(&image, Some(eyes()), |_, _| true)
            .unwrap();
        assert!(first.reset);
        assert_eq!(
            (first.notices().len(), first.missed(), first.suppressed()),
            (0, 0, 5)
        );
        t.compare(&first, nearby([0, 2, 3]));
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
