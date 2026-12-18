//! Offline live-source export with bounded create-new binary publication.
//! The file's integrity remains cache validation, not a persisted source proof.
use crate::{
    cache::character::{self, PositionOnlyCharacterCache, Result},
    source_io,
};
use std::path::Path;

/// Admit one live pair, project source bits unchanged, and publish UPOSCHR1.
/// Existing/inside-source/invalid destinations fail before the expensive reader.
/// Both source skins must pass before any final output is published. No window,
/// engine, native conversion, runtime pose selection or GPU operation is involved.
pub fn write_original_position_cache(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> Result<PositionOnlyCharacterCache> {
    let root = source_io::plain_directory(root)?;
    let output = source_io::checked_output(&root, output)?;
    let pair = super::from_audit::read_original_with_geometry(&root, scratch)?;
    let cache = super::position_cache::from_live_pair(&pair)?;
    drop(pair);
    source_io::save_new_with(&root, &output, character::MAX_FILE_BYTES, |writer| {
        character::write_to(&cache, writer)
    })?;
    Ok(cache)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_output_is_refused_before_empty_source_reader() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let output = target.path().join("character.bin");
        std::fs::write(&output, b"sentinel").unwrap();
        let error = write_original_position_cache(source.path(), scratch.path(), &output)
            .err()
            .expect("Existing destination must fail");
        assert!(error.contains("Output already exists"));
        assert_eq!(std::fs::read(output).unwrap(), b"sentinel");
        assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 0);
    }

    #[test]
    fn source_destination_is_refused_before_empty_source_reader() {
        let source = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let output = source.path().join("character.bin");
        let error = write_original_position_cache(source.path(), scratch.path(), &output)
            .err()
            .expect("Source destination must fail");
        assert!(error.contains("outside the source root"));
        assert!(!output.exists());
        assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 0);
    }
}
