//! Translate authored posture restrictions to the simulation contract.
//! Clip durations and fade times stay in the animation bank.
pub(crate) use native_engine::gestures::{Change, Command, HeldActions, gestures_allowed};

impl From<crate::animation_set::Hold> for native_engine::gestures::Hold {
    fn from(hold: crate::animation_set::Hold) -> Self {
        Self {
            stance: hold.stance,
            level_view: hold.level_view,
        }
    }
}

/// Pinned rules describe postures independently of visual resources. A
/// legacy profile may instead carry its restrictions on the animation list.
pub(crate) fn bind(
    rules: Option<&[native_engine::gestures::Definition]>,
    preview: Option<&mut crate::Preview>,
) -> Result<HeldActions, &'static str> {
    let Some(preview) = preview else {
        return Ok(HeldActions::from_definitions(rules.unwrap_or_default()));
    };
    let actions = preview.take_gesture_controller();
    match (rules, actions) {
        (Some(rules), Some(actions)) => {
            if !preview
                .gesture_ids()
                .iter()
                .map(String::as_str)
                .eq(rules.iter().map(|r| r.id.as_str()))
                || !actions.matches(rules)
            {
                return Err("Gesture bindings do not match simulation rules");
            }
            Ok(actions)
        }
        (Some(rules), None) => Ok(HeldActions::from_definitions(rules)),
        (None, actions) => Ok(actions.unwrap_or_default()),
    }
}
