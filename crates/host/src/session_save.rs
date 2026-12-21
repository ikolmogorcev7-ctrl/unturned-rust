//! Schema 3 captures a committed tick, independent of session age. The old
//! bounded command journal is supported only as an import format by the CLI.
use crate::{
    checkpoint::Journal,
    regions::Stream,
    save::{self, Writer, invalid},
};
use native_engine::{
    Simulator, World,
    inventory::actor::Scenario,
    simulation::{Session, SessionSave},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io,
    path::{Path, PathBuf},
};
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Image {
    schema: u32,
    rules: [u8; 32],
    regions: Option<[u8; 32]>,
    state: SessionSave,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    session: Image,
    sha256: String,
}
impl Image {
    fn digest(&self) -> io::Result<String> {
        let mut sha = Sha256::new();
        serde_json::to_writer(&mut sha, self)?;
        Ok(format!("{:x}", sha.finalize()))
    }
}

pub fn submit(
    writer: &mut Writer,
    path: PathBuf,
    game: &Session,
    rules: [u8; 32],
    stream: Option<&Stream>,
) -> io::Result<()> {
    if writer.busy() {
        return Err(io::ErrorKind::WouldBlock.into());
    }
    writer.finish()?;
    save::validate(game.world())?;
    let image = Image {
        schema: 3,
        rules,
        regions: stream.map(Stream::digest),
        state: game.freeze(),
    };
    writer.job(move |slot| {
        let sha256 = image.digest()?;
        save::save_json(
            slot,
            &path,
            &File {
                session: image,
                sha256,
            },
        )
    })
}
pub fn open(
    path: Option<&Path>,
    resume: bool,
    rules: &[u8],
    sim: &Simulator,
    index: Option<&Path>,
) -> io::Result<(Session, Option<Stream>)> {
    let scenario = Scenario::load_detailed(rules)
        .map_err(|e| invalid(&format!("invalid gameplay rules: {e}")))?;
    let initial = if let Some(source) = path {
        let bytes = save::read_bounded(source, save::MAX_SAVE)?;
        #[derive(Deserialize)]
        struct Kind {
            #[serde(default)]
            session: Option<serde::de::IgnoredAny>,
            #[serde(default)]
            journal: Option<serde::de::IgnoredAny>,
        }
        let kind = serde_json::from_slice::<Kind>(&bytes)?;
        if kind.session.is_some() {
            let File {
                session: image,
                sha256,
            } = serde_json::from_slice(&bytes)?;
            save::validate(image.state.world())?;
            if image.schema != 3
                || image.rules != <[u8; 32]>::from(Sha256::digest(rules))
                || image.digest()? != sha256
            {
                return Err(invalid("session integrity, schema or rules mismatch"));
            }
            let stream = index
                .map(|p| Stream::open(p, image.state.world().obstacles.clone()))
                .transpose()?;
            if image.regions != stream.as_ref().map(Stream::digest) {
                return Err(invalid("region manifest mismatch"));
            }
            return Ok((
                image
                    .state
                    .restore(&scenario)
                    .map_err(|e| invalid(&format!("invalid session state {e:?}")))?,
                stream,
            ));
        }
        drop(bytes);
        if kind.journal.is_some() {
            let (_, game, stream) = Journal::restore_with_regions(source, rules, sim, index)?;
            return Ok((game, stream));
        }
        if resume {
            return Err(invalid("resume requires a session, use --load for a world"));
        }
        let (world, avatar) = save::load_local(source)?;
        if avatar.is_some() {
            return Err(invalid("client sandbox has no compatible gameplay rules"));
        }
        world
    } else {
        World::demo(42, 0)
    };
    let game = Session::new(initial, &scenario)
        .map_err(|e| invalid(&format!("invalid starting state {e:?}")))?;
    let stream = index
        .map(|p| Stream::open(p, game.world().obstacles.clone()))
        .transpose()?;
    Ok((game, stream))
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::simulation::{Command, Scene};
    #[test]
    fn nearby_inventory_and_physical_profiles_both_round_trip() {
        let sim = Simulator::new(1).unwrap();
        let d = tempfile::tempdir().unwrap();
        for physical in [false, true] {
            let mut profile: serde_json::Value =
                serde_json::from_slice(include_bytes!("../tests/fixtures/rules.json")).unwrap();
            profile["items"][0]["place"]["page"] = 8.into();
            profile["shortcuts"][0] = serde_json::Value::Null;
            if physical {
                profile["catalog"][0]["ground"] = serde_json::json!({"half":[0.18,0.18,0.18],"center":[0,0.18,0],"height":0.18,"pivot":[0,0,0]});
            }
            let rules = serde_json::to_vec(&profile).unwrap();
            let (mut original, _) = open(None, false, &rules, &sim, None).unwrap();
            let file = d.path().join(physical.to_string());
            let mut writer = Writer::default();
            original
                .step(&sim, 1, Command::default(), &Scene::default())
                .unwrap();
            submit(
                &mut writer,
                file.clone(),
                &original,
                Sha256::digest(&rules).into(),
                None,
            )
            .unwrap();
            writer.finish().unwrap();
            let (mut game, _) = open(Some(&file), true, &rules, &sim, None).unwrap();
            for tick in 2..40 {
                game.step(&sim, tick, Command::default(), &Scene::default())
                    .unwrap();
                original
                    .step(&sim, tick, Command::default(), &Scene::default())
                    .unwrap();
                assert_eq!(game.snapshot(), original.snapshot());
                assert_eq!(game.actor().state, original.actor().state);
            }
            let valid = std::fs::read(&file).unwrap();
            for (key, value) in [
                ("/session/state/life/phase", 255),
                ("/session/state/life/last/food", 999),
                ("/session/state/buttons/clock/drawn", 999),
            ] {
                let mut document: serde_json::Value = serde_json::from_slice(&valid).unwrap();
                *document.pointer_mut(key).unwrap() = value.into();
                let mut archive: File = serde_json::from_value(document).unwrap();
                archive.sha256 = archive.session.digest().unwrap();
                std::fs::write(&file, serde_json::to_vec(&archive).unwrap()).unwrap();
                assert!(open(Some(&file), true, &rules, &sim, None).is_err());
            }
        }
    }
}
