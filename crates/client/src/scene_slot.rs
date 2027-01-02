//! Window adapter for imported saves. The only per-tick copy is the
//! small part of input that another OS event could change before close.
use crate::{App, camera::third::Follow, dashboard::Dashboard};
use native_engine::{
    World,
    simulation::{CommittedInput, CompletedSeat, SessionSave, geometry::Map, vision::VisionInput},
};
use native_host::{
    save::{LocalPlayer, Writer},
    session_save::imported::{Binding, View},
};
use std::{
    error::Error,
    path::{Path, PathBuf},
};

pub(super) struct Loaded {
    pub world: World,
    pub map: Map,
    pub player: LocalPlayer,
    pub vision: VisionInput,
    pub aim: Follow,
}

pub(super) fn load(
    binding: &Binding,
    path: &Path,
    requested_seed: Option<u64>,
    dashboard: &mut Dashboard,
    preview: Option<&mut crate::Preview>,
) -> Result<Loaded, Box<dyn Error>> {
    let (seat, view) = binding.open(path)?;
    install(seat, view, requested_seed, dashboard, preview)
}

pub(super) fn install(
    seat: native_engine::simulation::OfflineSeat,
    view: View,
    requested_seed: Option<u64>,
    dashboard: &mut Dashboard,
    mut preview: Option<&mut crate::Preview>,
) -> Result<Loaded, Box<dyn Error>> {
    if requested_seed.is_some() && requested_seed != view.loot_seed {
        return Err("--loot-seed conflicts with the saved scene".into());
    }
    let map = seat
        .map
        .ok_or("Scene save requires matching physical geometry")?;
    let ages = seat
        .actor
        .equipment_ages(seat.world.tick, &seat.life)
        .map_err(|why| format!("Invalid equipment position: {why:?}"))?;
    dashboard.resume_items(seat.actor, seat.ground, view.loot_seed)?;
    dashboard.update_vitals(seat.life.vitals());
    if let Some(viewport) = preview.as_deref_mut() {
        viewport.restore_follow(Follow::resume(view.third_person, view.left_shoulder))?;
    }
    dashboard.resume_presentation(
        preview.as_deref_mut(),
        &seat.gestures,
        ages.draw,
        ages.release,
        ages.using,
    )?;
    if let Some(viewport) = preview {
        viewport.resume_motion(seat.world.tick, view.motion.as_ref())?;
    }
    let aim = Follow::resume(view.third_person, view.left_shoulder);
    Ok(Loaded {
        world: seat.world,
        map,
        player: LocalPlayer {
            player: seat.player,
            desired: view.desired,
            life: seat.life,
            gestures: seat.gestures,
            yaw: view.yaw,
            pitch: view.pitch,
        },
        vision: view.vision,
        aim,
    })
}

pub(super) struct Boundary {
    input: CommittedInput,
    view: View,
}

pub(super) struct Pending {
    binding: Binding,
    state: SessionSave,
    view: View,
}

impl Pending {
    pub(super) fn submit(self, writer: &mut Writer, path: PathBuf) -> std::io::Result<()> {
        self.binding.submit(writer, path, self.state, self.view)
    }
}

impl Boundary {
    fn capture(
        seat: CompletedSeat<'_>,
        desired: crate::PlayerStance,
        look: [f32; 2],
        camera: &Follow,
        loot_seed: Option<u64>,
        vision: &VisionInput,
    ) -> Self {
        Self {
            input: seat.committed_input(),
            view: View {
                desired,
                yaw: look[0],
                pitch: look[1],
                loot_seed,
                third_person: camera.third_person(),
                left_shoulder: camera.left_shoulder(),
                vision: vision.clone(),
                motion: None,
            },
        }
    }

    fn finish(self, binding: Binding, seat: CompletedSeat<'_>) -> Result<Pending, Box<dyn Error>> {
        let state = seat
            .freeze_offline(self.input)
            .map_err(|why| format!("Incomplete scene tick: {why:?}"))?;
        Ok(Pending {
            binding,
            state,
            view: self.view,
        })
    }
}

impl App {
    fn completed_scene(&self) -> Result<CompletedSeat<'_>, Box<dyn Error>> {
        self.dashboard
            .completed(&self.world, &self.player, &self.life, &self.gestures)?
            .ok_or_else(|| "Missing scene inventory".into())
    }

    pub(super) fn remember_scene_tick(&mut self) -> Result<(), Box<dyn Error>> {
        if self.args.scene.is_some() && self.args.save.is_some() {
            let mut mark = Boundary::capture(
                self.completed_scene()?,
                self.stance_controls.desired(),
                [self.yaw.radians(), self.pitch],
                self.interaction_aim
                    .follow()
                    .ok_or("Scene save requires a player camera")?,
                self.dashboard.loot_seed,
                &self.vision,
            );
            mark.view.motion = self
                .preview
                .as_ref()
                .and_then(|v| v.motion_phase(self.player_ticks, self.dashboard.hand_instance()));
            self.committed_scene = Some(mark);
        }
        Ok(())
    }

    pub(super) fn take_scene_save(
        &mut self,
        binding: Option<Binding>,
    ) -> Result<Option<Pending>, Box<dyn Error>> {
        if self.args.save.is_none() || self.args.scene.is_none() {
            return Ok(None);
        }
        let mark = self
            .committed_scene
            .take()
            .ok_or("Missing completed scene tick")?;
        Ok(Some(mark.finish(
            binding.ok_or("Missing scene identity")?,
            self.completed_scene()?,
        )?))
    }
}

#[cfg(test)]
mod tests;
