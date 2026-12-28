//! Carry only the two fixed-step blends and gait spring across windows.
//! The clip data is provided again by the verified character preview.
use super::{Cycles, GroundMotion, Preview, Result};
use native_host::session_save::imported::MotionPhase;

impl Preview {
    pub(crate) fn motion_phase(&self, tick: u64, held: Option<u32>) -> Option<MotionPhase> {
        let body = match self.ground.as_ref()? {
            Cycles::Configured(c) => c.phase(),
            Cycles::Ground(g) => g.phase(GroundMotion::ALL.len()),
            Cycles::WithClimb(g) => g.phase(GroundMotion::WITH_CLIMB.len()),
        };
        Some(MotionPhase {
            preview: self.preview_sha256,
            body,
            hands: self
                .first_track
                .as_ref()
                .map(|h| h.phase(body.slots.into())),
            sway: self.viewmodel.as_ref().map(|v| v.sway_phase()),
            held: held.and_then(|id| self.controls.as_ref()?.layer.held_phase(tick, id)),
        })
    }

    pub(crate) fn resume_motion(
        &mut self,
        world_tick: u64,
        phase: Option<&MotionPhase>,
    ) -> Result<()> {
        self.mesh.resume_cycles(world_tick);
        let Some(phase) = phase else { return Ok(()) };
        if phase.preview != self.preview_sha256
            || phase.sway.is_some() != self.viewmodel.is_some()
            || phase.hands.is_some() != self.first_track.is_some()
        {
            return Err("Saved motion does not match the character preview".into());
        }
        match self
            .ground
            .as_mut()
            .ok_or("Missing saved character cycles")?
        {
            Cycles::Configured(c) => c.resume_phase(&phase.body)?,
            Cycles::Ground(g) => g.resume_phase(&phase.body, GroundMotion::ALL.len())?,
            Cycles::WithClimb(g) => g.resume_phase(&phase.body, GroundMotion::WITH_CLIMB.len())?,
        }
        if let (Some(track), Some(hands)) = (&mut self.first_track, &phase.hands) {
            track.resume_phase(hands, phase.body.slots.into())?;
        }
        if let Some(h) = &phase.held {
            self.controls
                .as_mut()
                .ok_or("Missing saved hand controls")?
                .layer
                .resume_held_phase(h)?;
        }
        if let (Some(vm), Some(sway)) = (&mut self.viewmodel, &phase.sway) {
            vm.resume_sway(sway);
        }
        Ok(())
    }
}
