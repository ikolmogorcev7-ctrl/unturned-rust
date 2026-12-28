//! A group resumes as one unit. Operators supply stable seat identities
//! again, with their current loopback addresses. Addresses never enter a save.
use super::{File, Writer, invalid, save};
use native_engine::{
    World,
    inventory::actor::Scenario,
    simulation::{PlayerId, Roster, RosterSave},
};
use serde::{Deserialize, Serialize};
use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

mod active;
pub use active::Active;

const SCHEMA: u32 = 5;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    schema: u32,
    rules: [u8; 32],
    regions: Option<[u8; 32]>,
    state: RosterSave,
}

#[derive(Clone)]
pub struct Binding {
    rules: Arc<Scenario>,
    digest: [u8; 32],
}

impl Binding {
    pub fn new(bytes: &[u8]) -> io::Result<Self> {
        let rules = Scenario::load_detailed(bytes)
            .map_err(|why| invalid(&format!("invalid gameplay rules: {why}")))?;
        Ok(Self {
            digest: rules
                .rules()
                .source_sha256()
                .ok_or_else(|| invalid("missing group rules source"))?,
            rules: Arc::new(rules),
        })
    }

    pub fn start(&self, ids: &[PlayerId], count: usize) -> io::Result<Roster> {
        self.start_in(ids, count, None).map(Active::into_standalone)
    }

    pub fn start_in(
        &self,
        ids: &[PlayerId],
        count: usize,
        index: Option<&Path>,
    ) -> io::Result<Active> {
        let ready = Roster::prepare(World::demo(42, 0), &self.rules, count, ids)
            .map_err(|why| invalid(&format!("Invalid seats or missing ground rules {why:?}")))?;
        Active::start(ready, index)
    }

    pub fn open(&self, path: &Path) -> io::Result<Roster> {
        self.open_in(path, None).map(Active::into_standalone)
    }

    pub fn open_in(&self, path: &Path, index: Option<&Path>) -> io::Result<Active> {
        let bytes = save::read_bounded(path, save::MAX_SAVE)?;
        let file = serde_json::from_slice(&bytes)?;
        drop(bytes);
        self.restore_in(file, index)
    }

    #[cfg(test)]
    fn restore(&self, file: File<Image>) -> io::Result<Roster> {
        self.restore_in(file, None).map(Active::into_standalone)
    }

    fn restore_in(&self, file: File<Image>, index: Option<&Path>) -> io::Result<Active> {
        let File { session, sha256 } = file;
        if session.schema != SCHEMA
            || self.digest != session.rules
            || save::digest(&session)? != sha256
        {
            return Err(invalid("group integrity, schema or rules mismatch"));
        }
        save::validate(session.state.world())?;
        Active::resume(session, &self.rules, index)
    }
    pub fn submit(&self, writer: &mut Writer, path: PathBuf, group: &Roster) -> io::Result<()> {
        self.publish(writer, path, group, None)
    }

    fn publish(
        &self,
        writer: &mut Writer,
        path: PathBuf,
        group: &Roster,
        regions: Option<(PathBuf, [u8; 32])>,
    ) -> io::Result<()> {
        if writer.busy() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        writer.finish()?;
        if group.uses_regions() != regions.is_some() {
            return Err(invalid("group region manifest mismatch"));
        }
        if group.rules_sha256() != Some(self.digest) {
            return Err(invalid("group rules mismatch before save"));
        }
        let state = group
            .freeze()
            .map_err(|why| invalid(&format!("cannot save group: {why:?}")))?;
        let binding = self.clone();
        writer.job(move |slot| {
            let session = Image {
                schema: SCHEMA,
                rules: binding.digest,
                regions: regions.as_ref().map(|(_, digest)| *digest),
                state,
            };
            let sha256 = save::digest(&session)?;
            save::save_checked(slot, &path, File { session, sha256 }, |staged| {
                let index = regions.as_ref().map(|(p, _)| p.as_path());
                binding
                    .restore_in(serde_json::from_reader(staged)?, index)?
                    .finish()
            })
        })
    }
}

#[cfg(test)]
mod tests;
