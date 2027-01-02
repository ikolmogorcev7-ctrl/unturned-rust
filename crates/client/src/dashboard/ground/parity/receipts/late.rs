//! The local queue owns the issuing screen. Room only reports committed effects.
use super::*;
use crate::dashboard::details::CardAction;
use native_engine::{
    inventory::actor::{Control, ShortcutAddresses, ShortcutCell},
    simulation::BindingAck,
};
use winit::{
    event::MouseButton::{Left, Right},
    keyboard::KeyCode::{Digit3, Escape, Tab},
};

const FIRST: [f32; 2] = [465., 175.];
const SECOND: [f32; 2] = [515., 175.];

fn profile() -> serde_json::Value {
    json!({
        "schema":1,"hands":{"page":2,"size":[2,1]},"nearby":{"page":8,"size":[8,3]},
        "catalog":[{"definition":{"id":22,"size":[1,1]},"usable":true,
            "equip_ticks":6,"action":{"consume":{"ticks":12,"effect":{"food":3}}},
            "ground":{"half":[0.18,0.18,0.18],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.18}}],
        "loot_seed":7,"spawns":[],
        "items":[{"kind":22,"id":1,"place":{"page":2,"cell":[0,0]}},
                 {"kind":22,"id":2,"place":{"page":2,"cell":[1,0]}},
                 {"kind":22,"id":3,"place":{"page":8,"cell":[0,0]}}],
        "shortcuts":[null,null,null,null,null,null,null,null]
    })
}

fn assigned() -> serde_json::Value {
    let mut profile = profile();
    profile["shortcuts"][0] = json!(1);
    profile
}

struct Screen {
    p: Panel,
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

impl Screen {
    fn new(seat: usize, profile: serde_json::Value) -> Self {
        let mut pair = Pair::new(&serde_json::to_vec(&profile).unwrap());
        let (_, mut p, _) = from_ground_profile(profile);
        let player = Player::spawn([0.; 3]);
        p.initialize_ground(&player, DropWorld::default()).unwrap();
        p.layout = Layout::new([3440, 1440], 1., &p.state);
        let mut feed = PanelFeed::default();
        let mut observer = PanelFeed::default();
        let initial = show(&mut feed, &pair.receive(seat), &[]);
        assert!(initial.reset);
        assert!(show(&mut observer, &pair.receive(1 - seat), &[]).reset);
        assert_eq!(initial.actor.state.gameplay_revision(), 0);
        assert_eq!(p.state.gameplay_revision(), 0);
        Self {
            p,
            player,
            life: Life::default(),
            gestures: HeldActions::default(),
            world: empty_world(),
            sim: Simulator::new(1).unwrap(),
            pair,
            seat,
            feed,
            observer,
        }
    }

    // Guest carried IDs can differ. Match the actual occupant, never its kind alone.
    fn remote(&self, id: ItemId) -> ItemId {
        let item = self.p.state.item(id).unwrap();
        let state = &self.feed.image().unwrap().local().actor().state;
        let other = state
            .items()
            .iter()
            .find(|i| i.place == item.place)
            .unwrap();
        assert_eq!(
            *other,
            Item {
                id: other.id,
                ..item
            }
        );
        other.id
    }

    fn open(&mut self) {
        assert_eq!(self.p.mode, Mode::Closed);
        assert!(self.p.open_key(Tab));
        self.p
            .motion
            .advance(Instant::now() + Duration::from_secs(1), true);
        show_nearby(&mut self.p);
        self.card(None);
    }

    fn card(&self, expected: Option<(ItemId, [f32; 2])>) {
        assert_eq!(self.p.mode, Mode::Inventory);
        assert_eq!(self.p.context, expected);
    }

    fn right(&mut self, id: ItemId, at: [f32; 2]) {
        self.card(None);
        self.p.cursor = Some(at);
        assert_eq!(self.p.hover(), Some(id));
        self.p.mouse(Right, true);
        self.card(None);
        self.p.mouse(Right, false);
        self.card(Some((id, at)));
    }

    fn reopen(&mut self) {
        let (id, at) = self.p.context.unwrap();
        self.p.key(Escape, None, false);
        self.right(id, at);
        assert!(self.p.pending_item.is_some());
    }

    fn action(&mut self, expected: CardAction) {
        let (id, at) = self.p.context.unwrap();
        assert_eq!(self.p.actions(id)[0], Some(expected));
        let button = [at[0] + 90., 195.];
        assert!(self.p.selection_card(id, at).buttons[0].contains(button));
        self.p.cursor = Some(button);
        self.p.mouse(Left, true);
        self.card(Some((id, at)));
        assert!(self.p.pending_item.is_none());
        self.p.mouse(Left, false);
        assert!(self.p.pending_item.is_some());
    }

    fn commit(&mut self, queued: bool) {
        assert_eq!(self.p.pending_item.is_some(), queued);
        assert_eq!(
            self.p.commit_item_input(
                self.world.tick + 1,
                true,
                &self.player,
                DropWorld::default()
            ),
            queued
        );
        assert!(self.p.pending_item.is_none());
    }

    fn advance(&mut self, cmd: Command, expected: Option<Effect>) -> PanelState {
        let tick = self.world.tick + 1;
        move_local(
            &mut self.p,
            &mut self.player,
            &mut self.life,
            &mut self.gestures,
            (&self.sim, &mut self.world, DropWorld::default()),
            tick,
            cmd,
        );
        self.pair.play(self.seat, cmd);
        self.pair.step();
        let image = self.pair.receive(self.seat);
        assert_eq!(image.local().tick, tick);
        let notice = expected.map(|effect| Notice { tick, effect });
        let frame = show(&mut self.feed, &image, notice.as_slice());
        assert!(!frame.reset);
        assert_eq!(
            frame.actor.state.gameplay_revision(),
            self.p.state.gameplay_revision()
        );
        let other = show(&mut self.observer, &self.pair.receive(1 - self.seat), &[]);
        assert!(other.actor.last_binding().is_none());
        frame
    }

    fn idle_to(&mut self, tick: u64) -> PanelState {
        assert!(tick > self.world.tick);
        for _ in self.world.tick + 1..tick {
            self.commit(false);
            self.advance(neutral(), None);
        }
        self.commit(false);
        self.advance(neutral(), None)
    }

    fn draw(&mut self) -> ItemId {
        let remote = self.remote(1);
        assert!(self.p.select_key(Digit3));
        self.commit(true);
        let frame = self.advance(
            Command {
                slot: Some(2),
                ..neutral()
            },
            None,
        );
        assert_eq!(self.p.held(), Some(1));
        assert_eq!(frame.actor.held(), Some(remote));
        assert!(!self.p.equip_complete && !frame.actor.equip_complete);
        remote
    }
}

fn control(action: Control) -> Command {
    Command {
        control: Some((0, action)),
        ..neutral()
    }
}

#[test]
fn early_equip_closes_only_the_issuing_bag_without_a_draw_notice() {
    for seat in 0..2 {
        for reopen in [false, true] {
            let mut s = Screen::new(seat, assigned());
            let first = s.draw();
            let second = s.remote(2);
            assert_eq!((first, second), [(1, 2), (4, 5)][seat]);
            s.open();
            s.right(2, SECOND);
            s.action(CardAction::Equip);
            s.card(Some((2, SECOND)));
            if reopen {
                s.reopen();
            }
            s.commit(true);
            let frame = s.advance(control(Control::Activate(second)), None);
            assert_eq!((s.p.selected(), s.p.held()), (Some(1), Some(1)));
            assert_eq!(
                (frame.actor.selected(), frame.actor.held()),
                (Some(first), Some(first))
            );
            assert_eq!(s.p.state.gameplay_revision(), 0);
            if reopen {
                s.card(Some((2, SECOND)));
            } else {
                assert_eq!(s.p.mode, Mode::Closed);
                assert!(s.p.context.is_none());
            }
            // Refusal must not turn into a delayed switch once the first draw finishes.
            let ready = s.idle_to(12);
            assert_eq!(s.p.holster_target(), Some(1));
            assert_eq!(ready.actor.holster_target(), Some(first));
        }
    }
}

#[test]
fn dequip_waits_for_a_ready_hand_and_preserves_a_reopened_card() {
    for seat in 0..2 {
        for tick in [2, 12] {
            for reopen in [false, true] {
                let mut s = Screen::new(seat, assigned());
                let hand = s.draw();
                let ready = tick == 12;
                if ready {
                    s.idle_to(tick - 1);
                }
                assert_eq!(s.p.holster_target(), ready.then_some(1));
                s.open();
                s.right(1, FIRST);
                s.action(CardAction::Dequip);
                s.card(Some((1, FIRST)));
                if reopen {
                    s.reopen();
                }
                s.commit(true);
                let frame = s.advance(
                    control(Control::Activate(hand)),
                    ready.then_some(Effect::Stowed(hand)),
                );
                assert_eq!(s.world.tick, tick);
                assert_eq!(s.p.selected(), (!ready).then_some(1));
                assert_eq!(frame.actor.selected(), (!ready).then_some(hand));
                assert_eq!(s.p.held(), Some(1));
                assert_eq!(frame.actor.held(), Some(hand));
                assert_eq!((s.p.changing, frame.actor.changing), (ready, ready));
                let card = (reopen || !ready).then_some((1, FIRST));
                s.card(card);
                if ready {
                    let end = s.idle_to(tick + 12);
                    assert_eq!((s.p.held(), end.actor.held()), (None, None));
                    s.card(card);
                }
            }
        }
    }
}

const LOOSE: [f32; 2] = [1960., 175.];

fn bind(item: Option<ItemId>) -> Command {
    control(Control::Bind { index: 0, item })
}

fn binding(item: Option<ItemId>, error: Option<Reject>) -> Effect {
    Effect::Binding {
        index: 0,
        item,
        error,
    }
}

#[test]
fn bind_again_refreshes_the_address_and_only_closes_the_issuing_card() {
    for seat in 0..2 {
        for reopen in [false, true] {
            let mut s = Screen::new(seat, profile());
            let id = s.remote(1);
            let mut delayed = PanelFeed::default();
            show(&mut delayed, s.feed.image().unwrap(), &[]);
            s.open();
            s.right(1, FIRST);
            s.p.key(Digit3, None, false);
            s.card(Some((1, FIRST)));
            if reopen {
                s.reopen();
            }
            assert!(s.p.quick().key(1).is_none());
            assert!(s.p.addresses.get(0).is_none());
            let address = Some(ShortcutCell {
                kind: 22,
                page: 2,
                cell: [0, 0],
            });
            let success = binding(Some(id), None);
            for tick in 1..=2 {
                if tick == 2 {
                    if !reopen {
                        s.right(1, FIRST);
                    }
                    // Exercise OS repeat after the queue is empty, not its deduplication.
                    s.p.key(Digit3, None, true);
                    assert!(s.p.pending_item.is_none());
                    s.card(Some((1, FIRST)));
                    s.p.key(Digit3, None, false);
                    assert_eq!(s.p.quick().key(1), Some("3"));
                    if reopen {
                        // Only in this branch, clear the display cache after input to
                        // distinguish a fresh local write from the identical old value.
                        assert_eq!(std::mem::take(&mut s.p.addresses).get(0), address);
                    }
                }
                s.commit(true);
                let frame = s.advance(bind(Some(id)), Some(success));
                assert_eq!(
                    s.p.actor.last_binding(),
                    Some(BindingAck(tick, 0, Some(1), None))
                );
                assert_eq!(
                    frame.actor.last_binding(),
                    Some(BindingAck(tick, 0, Some(id), None))
                );
                s.card((reopen && tick == 1).then_some((1, FIRST)));
                assert_eq!(s.p.quick().key(1), Some("3"));
                assert_eq!(s.p.visible_keys().key(1), Some("3"));
                assert_eq!(s.p.addresses.get(0), address);
                assert_eq!(frame.actor.quick().key(id), Some("3"));
                assert_eq!(s.p.state.gameplay_revision(), 0);
                // The old address compares equal. A fresh reader must see a new write.
                let mut fresh = ShortcutAddresses::default();
                frame.update_shortcuts(&mut fresh);
                assert_eq!(fresh.get(0), address);
                let image = s.feed.image().unwrap().clone();
                let mut duplicate = ShortcutAddresses::default();
                show(&mut s.feed, &image, &[]).update_shortcuts(&mut duplicate);
                assert_eq!(duplicate.get(0), None);
            }
            let image = s.feed.image().unwrap();
            show(
                &mut delayed,
                image,
                &[1, 2].map(|tick| Notice {
                    tick,
                    effect: success,
                }),
            );
            show(&mut delayed, image, &[]);
            // A held digit must not clear the assignment once its card has closed.
            s.p.key(Digit3, None, true);
            s.commit(false);
            let idle = s.advance(neutral(), None);
            assert_eq!(
                idle.actor.last_binding(),
                Some(BindingAck(2, 0, Some(id), None))
            );
            assert_eq!(
                s.p.actor.last_binding(),
                Some(BindingAck(2, 0, Some(1), None))
            );
            assert_eq!(s.p.addresses.get(0), address);
            s.card(None);
            let mut keys = s.p.addresses;
            s.p.key(Digit3, None, false);
            s.commit(true);
            let cleared = s.advance(bind(None), Some(binding(None, None)));
            cleared.update_shortcuts(&mut keys);
            assert_eq!(keys.get(0), None);
            assert_eq!(s.p.actor.last_binding(), Some(BindingAck(4, 0, None, None)));
            assert_eq!(
                cleared.actor.last_binding(),
                Some(BindingAck(4, 0, None, None))
            );
            assert!(cleared.actor.quick().key(id).is_none());
            assert!(s.p.quick().key(1).is_none() && s.p.visible_keys().key(1).is_none());
            assert_eq!(s.p.addresses.get(0), None);
            s.card(None);
        }
    }
}

#[test]
fn refused_binding_leaves_the_ground_card_open_and_the_digit_free() {
    for seat in 0..2 {
        for reopen in [false, true] {
            let mut s = Screen::new(seat, profile());
            s.open();
            s.right(3, LOOSE);
            s.p.key(Digit3, None, false);
            if reopen {
                s.reopen();
            }
            s.commit(true);
            let why = Some(Reject::InvalidData);
            let frame = s.advance(bind(Some(3)), Some(binding(Some(3), why)));
            let ack = Some(BindingAck(1, 0, Some(3), why));
            assert_eq!(s.p.actor.last_binding(), ack);
            assert_eq!(frame.actor.last_binding(), ack);
            s.card(Some((3, LOOSE)));
            assert_eq!(s.p.overlay_message(false), Some("Cannot bind this item"));
            assert!(s.p.sounds.events.is_empty() && !s.p.pickup_gesture);
            assert!(s.p.quick().key(3).is_none() && frame.actor.quick().key(3).is_none());
            assert_eq!(s.p.addresses.get(0), None);
            assert_eq!(s.p.state.gameplay_revision(), 0);
            assert!(s.p.ground.as_ref().unwrap().bodies.get(3).is_some());
        }
    }
}

#[test]
fn take_dismisses_on_left_release_before_full_and_a_new_right_click() {
    for seat in 0..2 {
        for reopen in [false, true] {
            let mut s = Screen::new(seat, profile());
            s.open();
            let original = s.p.state.clone();
            let request = s.feed.image().unwrap().ground()[&3].take(0, PickupTarget::Nearby);
            s.right(3, LOOSE);
            s.action(CardAction::Take);
            s.card(None);
            if reopen {
                s.right(3, LOOSE);
            }
            s.commit(true);
            assert!(s.p.sounds.events.is_empty() && !s.p.pickup_gesture);
            let frame = s.advance(
                Command {
                    ground: Some(request),
                    ..neutral()
                },
                Some(Effect::Ground {
                    id: 3,
                    result: Transfer::Rejected(Reject::Full),
                }),
            );
            assert_eq!(s.p.state, original);
            assert_eq!(frame.actor.state.gameplay_revision(), 0);
            assert_eq!(frame.actor.state.item(3), original.item(3));
            assert!(s.p.ground.as_ref().unwrap().bodies.get(3).is_some());
            assert!(s.feed.image().unwrap().ground().contains_key(&3));
            assert_eq!(s.p.overlay_message(false), Some("Missing Space"));
            assert!(s.p.sounds.events.is_empty() && !s.p.pickup_gesture);
            s.card(reopen.then_some((3, LOOSE)));
        }
    }
}

#[test]
fn finishing_a_meal_does_not_make_an_unchanged_or_blocked_wear_a_change() {
    use native_engine::inventory::refill::Button;
    for seat in 0..2 {
        for inside in [false, true] {
            let mut profile = assigned();
            profile["hands"]["size"] = json!([5, 3]);
            profile["catalog"].as_array_mut().unwrap().push(json!({
                "definition":{"id":23,"size":[2,2],"storage":{"page":3,"size":[7,4]}},
                "usable":false,
                "ground":{"half":[0.23,0.31,0.16],"center":[0.,0.,0.],"pivot":[0.,0.,0.],"height":0.16}
            }));
            let source = if inside { cell(3, 1, 1) } else { cell(2, 4, 2) };
            profile["items"] = json!([
                {"id":1,"kind":22,"place":source},
                {"id":2,"kind":23,"place":null},
                {"id":5,"kind":22,"place":{"page":3,"cell":[1,0]}}
            ]);
            let mut s = Screen::new(seat, profile);
            let bag = s.remote(2);
            let meal = s.draw();
            assert_eq!((meal, bag), [(1, 2), (6, 7)][seat]);
            for tick in 2..=28 {
                let mut cmd = neutral();
                let press = cmd.presses.as_mut().unwrap();
                press.hand = Some(meal);
                if tick == 11 {
                    s.p.button(Button::Primary, true, &s.life);
                    s.p.button(Button::Primary, false, &s.life);
                    press.primary = true;
                    press.primary_released = true;
                }
                s.commit(false);
                s.advance(cmd, None);
            }
            let before = s.feed.image().unwrap().local().actor();
            assert_eq!(before.using.as_ref().unwrap().id(), meal);
            assert_eq!(before.state.item(meal).unwrap().place, Some(source));
            assert_eq!(before.state.gameplay_revision(), 0);
            assert_eq!(s.p.using.as_ref().unwrap().id(), 1);
            assert_eq!(s.p.state.item(1).unwrap().place, Some(source));
            let original = s.p.state.clone();
            assert_eq!(original.gameplay_revision(), 0);
            assert_eq!(original.item(2).unwrap().place, None);
            assert_eq!(before.state.item(bag).unwrap().place, None);
            assert_eq!(s.p.actions(2), [None; 3]);
            // Worn items have no Wear button. Submit the edit through the normal queue.
            let wear = Action::Wear(2);
            assert_eq!(s.p.blocked_by_use(wear), inside);
            s.p.apply(original.revision(), wear);
            s.commit(true);
            assert_eq!(s.p.state, original);
            assert!(s.p.sounds.events.is_empty() && !s.p.pickup_gesture);
            assert_eq!(s.p.using.as_ref().unwrap().id(), 1);

            let mut cmd = neutral();
            cmd.presses.as_mut().unwrap().hand = Some(meal);
            cmd.inventory = Some(Edit {
                revision: 0,
                action: Action::Wear(bag),
            });
            let after = s.advance(cmd, (!inside).then_some(Effect::Unchanged(bag)));
            assert_eq!(s.world.tick, 29);
            assert_eq!(after.actor.state.gameplay_revision(), 1);
            assert_eq!(s.p.state.revision(), original.revision() + 1);
            assert_eq!(s.p.state.gameplay_revision(), 1);
            assert!(after.actor.using.is_none() && s.p.using.is_none());
            assert!(after.actor.state.item(meal).is_none() && s.p.state.item(1).is_none());
            assert_eq!(s.p.state.item(2), original.item(2));
            assert_eq!(after.actor.state.item(bag).unwrap().place, None);
            assert!(s.p.sounds.events.is_empty() && !s.p.pickup_gesture);
        }
    }
}
