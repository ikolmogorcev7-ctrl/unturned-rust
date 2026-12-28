//! An explicit, offline migration. The old bytes are checked and consumed
//! from one immutable read. No session is advanced or rebound in memory.
use super::*;

#[cfg(test)]
mod tests;
use crate::outputs::Plan;
use native_engine::{inventory::actor::MAX_RULES_BYTES, simulation::RosterSave};
use serde::de::DeserializeOwned;

#[derive(Debug, Serialize)]
pub struct MigrationReport {
    pub schema: u32,
    pub tick: u64,
    pub added: usize,
}

#[derive(Deserialize)]
struct Header {
    session: Schema,
}
#[derive(Deserialize)]
struct Schema {
    schema: u32,
}

pub fn migrate_catalog(
    source: &Path,
    destination: &Path,
    from_rules: &Path,
    to_rules: &Path,
    index: Option<&Path>,
) -> io::Result<MigrationReport> {
    let mut plan = Plan::default();
    plan.check(
        Some(destination),
        None,
        &[Some(source), Some(from_rules), Some(to_rules), index],
    )?;
    let (a, b, added) = Scenario::load_catalog_extension(
        &save::read_bounded(from_rules, MAX_RULES_BYTES as u64)?,
        &save::read_bounded(to_rules, MAX_RULES_BYTES as u64)?,
    )
    .map_err(|why| invalid(&format!("incompatible catalog extension: {why}")))?;
    let bytes = save::read_bounded(source, save::MAX_SAVE)?;
    let schema = serde_json::from_slice::<Header>(&bytes)?.session.schema;
    let tick = match schema {
        3 => transfer(plan, destination, bytes, &a, &b, |file: File, rules| {
            let (game, mut stream) = restore_session(file, rules, index)?;
            // v3 normally opens an index lazily. Do not publish a new slot
            // if its first neutral command would lack required cell files.
            crate::regions::scene(stream.as_mut(), &game, Default::default())?;
            if let Some(s) = &mut stream {
                s.finish()?
            }
            Ok((game.world().tick, save::digest(&game.freeze())?))
        })?,
        group::SCHEMA => transfer(
            plan,
            destination,
            bytes,
            &a,
            &b,
            |file: File<Image<RosterSave>>, rules| {
                let mut active = group::restore_group(file, rules, index)?;
                active.finish()?;
                let group = active.game();
                let state = group
                    .freeze()
                    .map_err(|why| invalid(&format!("cannot verify migrated group: {why:?}")))?;
                Ok((group.tick(), save::digest(&state)?))
            },
        )?,
        _ => return Err(invalid("catalog migration requires a v3 or v5 host slot")),
    };
    Ok(MigrationReport {
        schema,
        tick,
        added,
    })
}

fn transfer<T: Serialize + DeserializeOwned>(
    mut plan: Plan,
    destination: &Path,
    bytes: Vec<u8>,
    before: &Scenario,
    after: &Scenario,
    restore: impl Fn(File<Image<T>>, &Scenario) -> io::Result<(u64, String)>,
) -> io::Result<u64> {
    // Use the ordinary restore path, including any required regional files.
    let original = restore(serde_json::from_slice(&bytes)?, before)?;
    // Parse the same bytes again. Re-freezing a restored game can normalise
    // old archives. Keep the saved game itself and change just its binding.
    let mut file: File<Image<T>> = serde_json::from_slice(&bytes)?;
    drop(bytes);
    file.session.rules = after
        .rules()
        .source_sha256()
        .ok_or_else(|| invalid("missing rules source"))?;
    file.sha256 = file.session.digest()?;
    save::save_checked(&mut plan.slot, destination, file, |reader| {
        let migrated = restore(serde_json::from_reader(reader)?, after)?;
        if migrated != original {
            return Err(invalid("catalog migration changed the restored state"));
        }
        Ok(())
    })?;
    Ok(original.0)
}
