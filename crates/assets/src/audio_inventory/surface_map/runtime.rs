//! Offline cooking for the explicit settled/static/intact Tutorial context.
//! Runtime consumers read native caches only; original files stay read-only.

mod compiler;

use super::import::{import_tutorial_companion, source_catalog, verify_sources, verify_subset};
use crate::{
    cache::{
        SceneCache,
        surfaces::{CollisionSurfaces, runtime::EffectiveSurfaces},
    },
    import_map, source_io, surface_witness,
};
use std::{io::Write, path::Path};

/// Repeat the existing collision replay before accepting supplied C1 bytes,
/// then cook effective facts from a fresh, source-verified C007 reader result.
pub fn import_tutorial_effective(
    installation: &Path,
    scratch: &Path,
    scene_bytes: &[u8],
    collision_bytes: &[u8],
) -> Result<EffectiveSurfaces, String> {
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Effective surface scratch must be outside original installation".into());
    }
    let original = import_tutorial_companion(&root, &scratch, scene_bytes)?;
    let supplied = CollisionSurfaces::from_json(collision_bytes)?;
    if original.to_json()? != supplied.to_json()? {
        return Err("Supplied collision facts differ from fresh original replay".into());
    }
    let scene: SceneCache = serde_json::from_slice(scene_bytes).map_err(error_text)?;
    let report = surface_witness::import_tutorial_witness(&root, &scratch, &scene.source_version)?;
    let expected = source_catalog(&scene.sources)?;
    verify_subset(&expected, &report.sources)?;
    verify_sources(&root, &expected)?;
    let mut definition_bytes = Vec::new();
    for prefab in &report.prefabs {
        definition_bytes.push(
            import_map::read_regular_file(&root, &prefab.definition.source.path, 64 * 1024)
                .map_err(error_text)?,
        );
    }
    let definitions: Vec<_> = report
        .prefabs
        .iter()
        .zip(&definition_bytes)
        .map(|(prefab, bytes)| compiler::DefinitionInput {
            source: &prefab.definition.source,
            bytes,
        })
        .collect();
    let result = compiler::compile(scene_bytes, collision_bytes, &report, &definitions)?;
    verify_sources(&root, &expected)?;
    verify_sources(&root, &source_catalog(&report.sources)?)?;
    Ok(result)
}

/// Create-new compact native publication; refuse source-root/existing outputs
/// before costly reads and again before publishing the complete checked bytes.
pub fn write_tutorial_effective(
    installation: &Path,
    scratch: &Path,
    scene_bytes: &[u8],
    collision_bytes: &[u8],
    output: &Path,
) -> Result<EffectiveSurfaces, String> {
    let root = source_io::plain_directory(installation)?;
    source_io::checked_output(&root, output)?;
    let result = import_tutorial_effective(&root, scratch, scene_bytes, collision_bytes)?;
    let output = source_io::checked_output(&root, output)?;
    let bytes = result.to_json()?;
    let mut temp =
        tempfile::NamedTempFile::new_in(output.parent().ok_or("Effective output requires parent")?)
            .map_err(error_text)?;
    temp.write_all(&bytes).map_err(error_text)?;
    temp.flush().map_err(error_text)?;
    temp.as_file().sync_all().map_err(error_text)?;
    temp.persist_noclobber(output).map_err(error_text)?;
    Ok(result)
}

fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_or_source_output_is_refused_before_any_original_import() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("source");
        std::fs::create_dir(&root).unwrap();
        let outside = dir.path().join("keep.json");
        std::fs::write(&outside, b"keep").unwrap();
        for output in [outside.clone(), root.join("forbidden.json")] {
            assert!(write_tutorial_effective(&root, dir.path(), &[], &[], &output).is_err());
        }
        assert_eq!(std::fs::read(outside).unwrap(), b"keep");
        assert!(!root.join("forbidden.json").exists());
    }
}
