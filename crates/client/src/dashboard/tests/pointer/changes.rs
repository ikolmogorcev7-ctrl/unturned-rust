//! Only the received hand or the installed actor is synthetic. All clicks go
//! through Panel::mouse and the regular, once-per-tick item queue.
use super::*;

mod received;
use crate::dashboard::{details::CardAction, pointer::Control};
use native_engine::{Player, life::Life};

const A: ItemId = 2;
const B: ItemId = 1;
const BOTTLE: [f32; 2] = [615., 175.];
const BOX: [f32; 2] = [465., 175.];
const BUTTON: [f32; 2] = [705., 195.];
const HEADER: [f32; 2] = [560., 110.];
const IMAGE: [f32; 2] = [225., 680.];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hand {
    selected: Option<ItemId>,
    held: Option<ItemId>,
}

const EMPTY: Hand = Hand {
    selected: None,
    held: None,
};
const READY_A: Hand = Hand {
    selected: Some(A),
    held: Some(A),
};
const READY_B: Hand = Hand {
    selected: Some(B),
    held: Some(B),
};
const SWITCHING: Hand = Hand {
    selected: Some(B),
    held: Some(A),
};

fn hand(p: &Panel) -> Hand {
    Hand {
        selected: p.selected(),
        held: p.held(),
    }
}

fn install(p: &mut Panel, next: Hand) {
    let actor = &mut p.actor.inventory;
    actor.fixture_select(next.selected);
    actor.fixture_hand(next.held);
    actor.fixture_mut().equip_complete = next.held.is_some();
    // Sample just after the selection change, before the next equipment step.
    assert!(!actor.changing);
    p.layout.refresh_open(&p.actor.state);
    p.cancel_obsolete_drag();
    assert_eq!(hand(p), next);
    assert_eq!(p.mode, Mode::Inventory);
    assert_eq!((p.state.revision(), p.state.gameplay_revision()), (0, 0));
}

fn inventory(initial: Hand) -> Panel {
    let mut p = panel_with(|entries| {
        entries[0].details.usable = true;
        entries[1].details.usable = true;
    });
    install(&mut p, initial);
    p
}

fn tick(p: &mut Panel, n: u64) -> bool {
    let queued = p.pending_item.is_some();
    let used = p.commit_item_input(n, true, &Player::spawn([0.; 3]), Default::default());
    assert_eq!(queued, used, "tick {n}");
    assert!(p.pending_item.is_none());
    used
}

fn open_card(p: &mut Panel, id: ItemId, point: [f32; 2]) {
    p.cursor = Some(point);
    assert_eq!(p.hover(), Some(id));
    p.mouse(Right, true);
    p.mouse(Right, false);
}

fn check_card(p: &Panel, selected: Option<ItemId>) {
    assert_eq!(p.context, Some((A, BOTTLE)));
    let first = p.selection_card(A, BOTTLE).buttons[0];
    assert_eq!(
        [first.x, first.y, first.width, first.height],
        [600., 180., 210., 30.]
    );
    assert!(first.contains(BUTTON));
    let expected = if selected == Some(A) {
        CardAction::Dequip
    } else {
        CardAction::Equip
    };
    assert_eq!(p.actions(A)[0], Some(expected));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Card,
    Hands,
    Drag,
    Blank,
}

impl Target {
    fn prepare(self, p: &mut Panel) -> [f32; 2] {
        let point = match self {
            Self::Card => {
                open_card(p, A, BOTTLE);
                check_card(p, p.selected());
                BUTTON
            }
            Self::Hands => {
                assert!(p.layout.sections[0].header.contains(HEADER));
                HEADER
            }
            Self::Drag | Self::Blank => {
                assert!(p.on_image(IMAGE));
                assert!(p.portrait.is_none());
                if self == Self::Drag {
                    click_before_tick(p, BOTTLE[0], BOTTLE[1]);
                    assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((A, 0)));
                }
                IMAGE
            }
        };
        assert!(!tick(p, 1));
        point
    }
}

// A fresh press on tick 4 uses the same update as the interrupted click.
fn run(target: Target, before: Hand, after: Hand, fresh: bool) -> (Panel, bool) {
    let mut p = inventory(before);
    let unchanged = p.state.clone();
    let [x, y] = target.prepare(&mut p);
    if !fresh {
        down(&mut p, x, y);
        if target == Target::Card {
            assert_eq!(p.control_sprite(Control::Action(A, 0), false), 2);
        }
    }
    assert!(!tick(&mut p, 2));
    assert_eq!(hand(&p), before);
    install(&mut p, after);
    if target == Target::Card {
        check_card(&p, after.selected);
    }
    if target == Target::Drag {
        assert_eq!(p.drag.map(|d| (d.id, d.revision)), Some((A, 0)));
    }
    assert!(!tick(&mut p, 3));
    assert_eq!(hand(&p), after);
    if fresh {
        down(&mut p, x, y);
    }
    assert!(p.pending_item.is_none());
    p.mouse(Left, false);
    assert_eq!(hand(&p), after);
    let used = tick(&mut p, 4);
    let result = hand(&p);
    p.mouse(Left, false);
    assert!(!tick(&mut p, 5));
    assert_eq!(hand(&p), result);
    assert_eq!(p.state, unchanged);
    assert_eq!(
        p.sounds.events.len(),
        if target == Target::Drag {
            1 + usize::from(p.drag.is_none())
        } else {
            0
        }
    );
    assert!(
        p.sounds
            .events
            .iter()
            .all(|e| e.kind == 22 && e.cue == Cue::Inventory)
    );
    (p, used)
}

fn check_current_action(target: Target, before: Hand, after: Hand, fresh: bool) {
    let (p, used) = run(target, before, after, fresh);
    assert_eq!(
        used,
        target != Target::Blank,
        "{target:?}: {before:?} -> {after:?}, fresh={fresh}"
    );
    let selected = match target {
        Target::Blank => after.selected,
        Target::Hands if after == SWITCHING => Some(B),
        Target::Hands => None,
        Target::Drag | Target::Card if after.selected == Some(A) => None,
        Target::Drag | Target::Card => Some(A),
    };
    assert_eq!(
        hand(&p),
        Hand {
            selected,
            held: after.held
        },
        "{target:?}: {before:?} -> {after:?}, fresh={fresh}"
    );
    let equip = matches!(target, Target::Card | Target::Drag) && selected == Some(A);
    assert_eq!(p.mode, if equip { Mode::Closed } else { Mode::Inventory });
    assert!(p.context.is_none() && p.drag.is_none());
}

const SWITCHES: [(Hand, Hand); 3] = [(READY_A, READY_B), (READY_B, READY_A), (READY_A, SWITCHING)];
const TOGGLES: [(Hand, Hand); 2] = [(EMPTY, READY_A), (READY_A, EMPTY)];

#[test]
fn unchanged_panels_and_new_presses_use_the_action_current_at_press() {
    for target in [Target::Card, Target::Hands, Target::Drag, Target::Blank] {
        for same in [EMPTY, READY_A, READY_B, SWITCHING] {
            check_current_action(target, same, same, false);
        }
        for (from, to) in SWITCHES.into_iter().chain(TOGGLES) {
            check_current_action(target, from, to, true);
        }
    }
}

#[test]
fn a_blank_portrait_does_not_issue_a_command_when_the_hand_changes() {
    for (from, to) in SWITCHES {
        check_current_action(Target::Blank, from, to, false);
    }
}

// Reject the interrupted click even if the widget ID, pointer, inventory
// and item count are unchanged. A new click on that widget still works.
fn interrupted(target: Target, before: Hand, after: Hand) {
    let (p, used) = run(target, before, after, false);
    assert!(!used, "{target:?} {before:?} -> {after:?}");
    assert_eq!(hand(&p), after);
    assert_eq!(p.mode, Mode::Inventory);
    assert_eq!(p.drag.map(|d| d.id), (target == Target::Drag).then_some(A));
    assert_eq!(p.context, (target == Target::Card).then_some((A, BOTTLE)));
    if target == Target::Card {
        assert_eq!(p.control_sprite(Control::Action(A, 0), false), 0);
    }
}

#[test]
fn the_same_card_button_cannot_reverse_equip_and_dequip_on_release() {
    for (from, to) in TOGGLES.into_iter().chain(SWITCHES) {
        interrupted(Target::Card, from, to);
    }
}

#[test]
fn the_hands_header_cannot_cancel_another_selection_on_release() {
    for (from, to) in SWITCHES {
        interrupted(Target::Hands, from, to);
    }
}

#[test]
fn a_portrait_press_with_a_drag_keeps_its_original_intent() {
    for (from, to) in SWITCHES.into_iter().chain(TOGGLES) {
        interrupted(Target::Drag, from, to);
    }
}

#[test]
fn a_return_to_the_same_action_cannot_revive_a_cancelled_press() {
    for target in [Target::Card, Target::Hands, Target::Drag] {
        let mut p = inventory(READY_A);
        let [x, y] = target.prepare(&mut p);
        down(&mut p, x, y);
        install(&mut p, READY_B);
        install(&mut p, READY_A);
        p.mouse(Left, false);
        assert!(!tick(&mut p, 4));
        assert_eq!(hand(&p), READY_A);
        // Same cursor, no need to reopen or grab the item again.
        down(&mut p, x, y);
        p.mouse(Left, false);
        assert!(tick(&mut p, 5));
        assert_eq!(p.selected(), None);
        p.mouse(Left, false);
        assert!(!tick(&mut p, 6));
    }
}

#[test]
fn a_right_click_can_open_the_card_but_a_stale_control_click_cannot_equip() {
    for control in [false, true] {
        let mut p = inventory(READY_A);
        p.cursor = Some(BOTTLE);
        p.control = control;
        p.mouse(Right, true);
        install(&mut p, READY_B);
        p.mouse(Right, false);
        assert!(!tick(&mut p, 2));
        assert_eq!(p.context, (!control).then_some((A, BOTTLE)));
        assert_eq!(hand(&p), READY_B);
        if control {
            p.mouse(Right, true);
            p.mouse(Right, false);
            assert!(tick(&mut p, 3));
            assert_eq!(p.selected(), Some(A));
        }
    }
}

// A real consume completion clears the originating card locally. A replacement
// may install precisely the same inventory without delivering that UI receipt.
fn consuming() -> Panel {
    let mut p = panel_with(|entries| {
        entries[0].details.usable = true;
        let d = &mut entries[1].details;
        d.usable = true;
        d.health = 10;
        d.treatment = Some(medical::Treatment {
            action: "apply".into(),
            ticks: 1,
            ..Default::default()
        });
    });
    install(&mut p, READY_A);
    p.actor.inventory.fixture_mut().using = p.actor.fixture_treatment(0);
    assert!(p.using.is_some());
    p
}

fn finish(p: &mut Panel) {
    let mut life = Life::default();
    for _ in 0..5 {
        life.begin_tick(Default::default(), Default::default());
        life.finish_tick(false, false, None);
        p.advance_use(&mut life);
    }
    assert!(p.using.is_none());
    assert!(p.state.item(A).is_none());
    assert_eq!((p.state.revision(), p.state.gameplay_revision()), (1, 1));
}

fn card_during_use() -> Panel {
    let mut p = consuming();
    Target::Card.prepare(&mut p);
    down(&mut p, BUTTON[0], BUTTON[1]);
    assert!(!tick(&mut p, 2));
    p
}

#[test]
fn unchanged_busy_card_receives_one_command_without_interrupting_use() {
    let mut p = card_during_use();
    assert!(!tick(&mut p, 3));
    p.mouse(Left, false);
    assert!(tick(&mut p, 4));
    assert!(!tick(&mut p, 5));
    assert_eq!(hand(&p), READY_A);
    assert_eq!(p.using.as_ref().unwrap().id(), A);
    check_card(&p, Some(A));
}

fn release_after_removal(p: &mut Panel) {
    assert!(!tick(p, 3));
    assert_eq!(hand(p), EMPTY);
    assert_eq!(p.actions(A), [None; 3]);
    assert!(!p.selection_card(A, BOTTLE).panel.contains(BUTTON));
    p.mouse(Left, false);
    assert!(!tick(p, 4));
    open_card(p, B, BOX);
    assert!(!tick(p, 5));
    assert_eq!(hand(p), EMPTY);
    assert_eq!(p.mode, Mode::Inventory);
    assert!(p.sounds.events.is_empty());
}

#[test]
fn local_completion_removes_the_card_and_allows_the_next_click_on_b() {
    let mut p = card_during_use();
    finish(&mut p);
    assert!(p.context.is_none());
    release_after_removal(&mut p);
    assert_eq!(p.context, Some((B, BOX)));
}

#[test]
fn installing_an_actor_after_consumption_lets_the_next_item_open_immediately() {
    let mut p = card_during_use();
    let mut next = consuming();
    finish(&mut next);
    p.actor = next.actor;
    p.layout.refresh_open(&p.actor.state);
    p.cancel_obsolete_drag();
    assert!(p.context.is_none());
    release_after_removal(&mut p);
    assert_eq!(p.context, Some((B, BOX)));
}
