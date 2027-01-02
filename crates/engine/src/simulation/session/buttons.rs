//! A network tick can end at the same levels as its predecessor even
//! after a release and a new press. Preserve the observed instance and
//! feed the same edge handler as the local panel, once per button.
use super::{InventoryPlayer, ItemId, Life};
use crate::inventory::refill::Button;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Presses {
    /// Actual item in hand at the start of the command, not the selection.
    pub hand: Option<ItemId>,
    /// A loss of focus clears pending commands. Releasing a key does not.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub cancel: bool,
    pub primary: bool,
    pub secondary: bool,
    /// Optional explicit up edges disambiguate more than one click in a
    /// single tick. An observed falling level also supplies a Stop.
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub primary_released: bool,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub secondary_released: bool,
}

impl Presses {
    pub(super) fn valid(self, primary: bool, secondary: bool) -> bool {
        // An up edge cannot end at a high level without another down
        // in this tick. Reject the impossible transition before any turn.
        if self.cancel {
            return !primary
                && !secondary
                && self
                    == Self {
                        cancel: true,
                        ..Self::default()
                    };
        }
        self.hand != Some(0)
            && (!primary || !self.primary_released || self.primary)
            && (!secondary || !self.secondary_released || self.secondary)
    }

    pub(super) fn apply(
        self,
        actor: &mut InventoryPlayer,
        life: &Life,
        primary: bool,
        secondary: bool,
    ) {
        let buttons = &mut actor.buttons;
        if self.cancel {
            buttons.cancel();
            return;
        }
        if self.hand != actor.inventory.held() {
            // A stale event cannot fall through to a newly equipped item.
            // Previously accepted actions still have their own target.
            buttons.levels(false, false, None);
            return;
        }
        // A down edge while already held implies an intervening release.
        // Set levels without generating implicit presses. Both latches are
        // independent and a release keeps any legitimately queued click.
        buttons.levels(primary && !self.primary, secondary && !self.secondary, None);
        for (button, pressed) in [
            (Button::Primary, self.primary),
            (Button::Secondary, self.secondary),
        ] {
            if pressed {
                buttons.edge(button, true, &actor.inventory, life, true);
            }
        }
        buttons.levels(primary, secondary, None);
        buttons.release(self.primary_released, self.secondary_released);
    }
}

#[test]
fn button_fields_are_explicit_and_cancel_does_not_double_as_another_action() {
    use super::Command;
    let cancel = Presses {
        cancel: true,
        ..Default::default()
    };
    let command = |v: Presses| Command {
        presses: Some(v),
        ..Default::default()
    };
    assert!(command(cancel).valid());
    for bad in [
        command(Presses {
            hand: Some(0),
            ..Default::default()
        }),
        command(Presses {
            hand: Some(1),
            ..cancel
        }),
        command(Presses {
            primary_released: true,
            ..cancel
        }),
        command(Presses {
            secondary_released: true,
            ..cancel
        }),
        command(Presses {
            primary: true,
            ..cancel
        }),
        command(Presses {
            secondary: true,
            ..cancel
        }),
        Command {
            primary: true,
            ..command(cancel)
        },
        Command {
            secondary: true,
            ..command(cancel)
        },
        Command {
            respawn: true,
            ..command(cancel)
        },
    ] {
        assert!(!bad.valid());
    }
    for invalid in [
        r#"{"hand":1,"primary":true}"#,
        r#"{"primary":false,"secondary":true,"other":0}"#,
        r#"{"primary":false,"secondary":true,"hand":1,"hand":1}"#,
    ] {
        assert!(serde_json::from_str::<Presses>(invalid).is_err());
    }
}
