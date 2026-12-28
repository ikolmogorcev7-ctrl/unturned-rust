//! Cross-profile conversion has its own entry point. The usual writer
//! remains bound to one exact profile and to live engine state.
use super::*;
use crate::{outputs::Plan, session_save::MigrationReport};

impl Binding {
    /// Copy an original, bound, imported save to a new name. The window
    /// validates the actual new presentation from the bytes about to be
    /// published. It can stop publication but cannot edit those bytes.
    pub fn migrate_to(
        &self,
        next: &Self,
        source: &Path,
        destination: &Path,
        preview: [u8; 32],
        check: impl FnOnce(OfflineSeat, View) -> io::Result<()>,
    ) -> io::Result<MigrationReport> {
        let mut plan = Plan::default();
        plan.check(Some(destination), None, &[Some(source)])?;
        if self.content.scene != next.content.scene
            || self.content.inventory == next.content.inventory
        {
            return Err(invalid(
                "scene migration needs the same map and an extended inventory",
            ));
        }
        let (_, _, added) = Scenario::load_catalog_extension(&self.rules, &next.rules)
            .map_err(|why| invalid(&format!("incompatible catalog extension: {why}")))?;
        let bytes = save::read_bounded(source, save::MAX_SAVE)?;
        let tick = {
            let (seat, view) = self.restore(serde_json::from_slice(&bytes)?)?;
            if view.motion.and_then(|m| m.preview) != Some(preview) {
                return Err(invalid(
                    "scene migration requires the saved character preview",
                ));
            }
            seat.world.tick
        };
        let mut file: File<Image> = serde_json::from_slice(&bytes)?;
        drop(bytes);
        file.session.content = next.content;
        file.sha256 = save::digest(&file.session)?;
        let expected = file.sha256.clone();
        save::save_checked(&mut plan.slot, destination, file, |reader| {
            let staged: File<Image> = serde_json::from_reader(reader)?;
            if staged.sha256 != expected {
                return Err(invalid("unexpected staged scene"));
            }
            let (seat, view) = next.restore(staged)?;
            check(seat, view)
        })?;
        Ok(MigrationReport {
            schema: SCHEMA,
            tick,
            added,
        })
    }
}
