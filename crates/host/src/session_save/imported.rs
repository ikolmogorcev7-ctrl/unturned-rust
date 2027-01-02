//! Imported scene slots keep the same gameplay snapshot as the host.
//! Asset caches, pages and OS input are not persisted. A save is tied to
//! the bytes actually verified at startup, never to a later file lookup.
use super::{File, SessionSave, Writer, invalid, save};
use native_engine::{
    PlayerStance,
    inventory::actor::Scenario,
    simulation::{OfflineSeat, TurnInput, vision::VisionInput},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};

mod migration;
mod motion;
pub use motion::{BlendPhase, HeldPhase, MotionPhase, SprintPhase, Stride, SwayPhase};

const SCHEMA: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    scene: [u8; 32],
    inventory: [u8; 32],
    rules: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub desired: PlayerStance,
    pub yaw: f32,
    pub pitch: f32,
    pub loot_seed: Option<u64>,
    pub third_person: bool,
    pub left_shoulder: bool,
    pub vision: VisionInput,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<MotionPhase>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    schema: u32,
    content: Identity,
    view: View,
    state: SessionSave,
}

pub struct Binding {
    content: Identity,
    rules: Vec<u8>,
}

impl Binding {
    pub fn new(scene: [u8; 32], inventory: [u8; 32], rules: Vec<u8>) -> Self {
        Self {
            content: Identity {
                scene,
                inventory,
                rules: Sha256::digest(&rules).into(),
            },
            rules,
        }
    }

    pub fn open(&self, path: &Path) -> io::Result<(OfflineSeat, View)> {
        let bytes = save::read_bounded(path, save::MAX_SAVE)?;
        let file = serde_json::from_slice(&bytes)?;
        drop(bytes);
        self.restore(file)
    }

    fn restore(&self, file: File<Image>) -> io::Result<(OfflineSeat, View)> {
        let File { session, sha256 } = file;
        if session.schema != SCHEMA || session.content != self.content {
            return Err(invalid(
                "saved scene, inventory profile, rules or schema mismatch",
            ));
        }
        if save::digest(&session)? != sha256 {
            return Err(invalid("imported scene save checksum mismatch"));
        }
        save::validate(session.state.world())?;
        let rules = Scenario::load_detailed(&self.rules)
            .map_err(|why| invalid(&format!("invalid gameplay rules: {why}")))?;
        if rules.geometry().is_none() {
            return Err(invalid(
                "imported slot requires the physical map in gameplay rules",
            ));
        }
        let seat = session
            .state
            .restore_offline(&rules)
            .map_err(|why| invalid(&format!("invalid saved scene state: {why:?}")))?;
        let view = session.view;
        // The hand layer can restore a sprint transition only on a
        // holding pose. A new draw may reuse the same item ID. Stride
        // and the independent release clock remain valid in that case.
        if view
            .motion
            .and_then(|m| m.held)
            .and_then(|h| h.sprint)
            .is_some()
        {
            let ages = seat
                .actor
                .equipment_ages(seat.world.tick, &seat.life)
                .map_err(|why| invalid(&format!("invalid saved hand clock: {why:?}")))?;
            if ages.draw.is_some() || ages.using.is_some() {
                return Err(invalid("saved sprint overlaps draw or use"));
            }
        }
        let [lo, hi] = TurnInput::pitch_limits(
            seat.player.stance(),
            seat.player.is_climbing(),
            seat.gestures.level_view(),
        );
        if !view.yaw.is_finite()
            || !(lo..=hi).contains(&view.pitch)
            || rules
                .rules()
                .loot_seed()
                .is_some_and(|s| view.loot_seed != Some(s))
            || !view.vision.valid_for(seat.life.vision())
            || view
                .motion
                .as_ref()
                .is_some_and(|p| !p.valid(seat.world.tick, seat.actor.held()))
        {
            return Err(invalid("invalid saved scene controls"));
        }
        Ok((seat, view))
    }

    pub fn submit(
        self,
        writer: &mut Writer,
        path: PathBuf,
        state: SessionSave,
        view: View,
    ) -> io::Result<()> {
        writer.job(move |slot| {
            let bound = state.rules_sha256();
            if bound.is_some_and(|id| id != self.content.rules) {
                return Err(invalid("scene rules mismatch before save"));
            }
            save::validate(state.world())?;
            let session = Image {
                schema: SCHEMA,
                content: self.content,
                view,
                state,
            };
            let sha256 = save::digest(&session)?;
            save::save_checked(slot, &path, File { session, sha256 }, |staged| {
                self.restore(serde_json::from_reader(staged)?)?;
                // Bare deserialized states have no trustworthy origin.
                // Keep payload validation independent of this last guard.
                bound
                    .map(drop)
                    .ok_or_else(|| invalid("missing live scene rules"))
            })
        })
    }
}

#[cfg(test)]
mod tests;
