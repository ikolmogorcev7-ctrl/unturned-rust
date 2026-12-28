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
        let world = World::demo(42, 0);
        let result = if ids.is_empty() {
            Roster::new(world, &self.rules, count)
        } else if ids.len() == count {
            Roster::identified(world, &self.rules, ids)
        } else {
            return Err(invalid("expected one player id for every address"));
        };
        result.map_err(|why| invalid(&format!("Invalid seats or missing ground rules {why:?}")))
    }

    pub fn open(&self, path: &Path) -> io::Result<Roster> {
        let file = serde_json::from_slice(&save::read_bounded(path, save::MAX_SAVE)?)?;
        self.restore(file)
    }

    fn restore(&self, file: File<Image>) -> io::Result<Roster> {
        let File { session, sha256 } = file;
        if session.schema != SCHEMA
            || self.digest != session.rules
            || session.regions.is_some()
            || save::digest(&session)? != sha256
        {
            return Err(invalid("group integrity, schema or rules mismatch"));
        }
        save::validate(session.state.world())?;
        session
            .state
            .restore(&self.rules)
            .map_err(|why| invalid(&format!("invalid group state: {why:?}")))
    }

    pub fn submit(&self, writer: &mut Writer, path: PathBuf, group: &Roster) -> io::Result<()> {
        if writer.busy() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        writer.finish()?;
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
                regions: None,
                state,
            };
            let sha256 = save::digest(&session)?;
            save::save_checked(slot, &path, File { session, sha256 }, |staged| {
                binding.restore(serde_json::from_reader(staged)?).map(drop)
            })
        })
    }
}

#[cfg(test)]
mod tests;
