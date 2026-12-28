//! Rebuild the projection of a committed actor, without processing input.
use super::*;
use native_engine::gestures::HeldActions;

impl Dashboard {
    /// Called once after loading the actor and binding its gesture controller.
    /// Ages are elapsed world ticks, never input frames or local deadlines.
    pub(crate) fn resume_presentation(
        &self,
        preview: Option<&mut crate::Preview>,
        gestures: &HeldActions,
        draw_age: Option<u32>,
        release_age: Option<u32>,
        use_age: Option<u32>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(view) = preview else {
            return Ok(());
        };
        let gesture = gestures.active_slot().filter(|_| !self.hands_busy());
        let Some((panel, _)) = self.active.as_deref() else {
            view.clear_pose_action();
            return view.resume_pose(gesture, None, None, None);
        };
        if panel.changing != release_age.is_some()
            || release_age.is_some_and(|age| {
                u64::from(age) >= native_engine::inventory::equipment::RELEASE_TICKS
            })
        {
            return Err("Release age does not match held selection".into());
        }
        let using = panel.resume_use(use_age)?;
        view.clear_pose_action();
        view.prefetch_held(panel.templates());
        panel.install_loadout(view, 0, true)?;
        view.resume_pose(gesture, draw_age, release_age, using)
    }
}

impl Panel {
    fn resume_use(&self, age: Option<u32>) -> Result<Option<(&str, u32)>, &'static str> {
        match (&self.using, age) {
            (None, None) => Ok(None),
            (Some(action), Some(age))
                if self.equipped_target() == Some(action.id())
                    && self
                        .state
                        .item(action.id())
                        .is_some_and(|i| i.kind == action.kind()) =>
            {
                Ok(Some((
                    self.use_clip().ok_or("Missing restored use clip")?,
                    age,
                )))
            }
            _ => Err("Use age or owner does not match held instance"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presentation_is_optional() {
        Dashboard::default()
            .resume_presentation(None, &HeldActions::default(), Some(2), None, None)
            .unwrap();
    }
}
