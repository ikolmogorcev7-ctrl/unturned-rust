//! CONTENT-010: separate source renderer rootBone companion. Legacy reports stay unchanged.
use super::*;
pub mod joins;
#[cfg(test)]
mod probe;
mod source;
pub mod tail;

pub use source::{RendererRootBone, RootBoneAudit};

#[derive(Debug, Serialize)]
pub struct CharacterBindingsAudit {
    pub schema: u32,
    /// Byte-compatible C009 report, including the unchanged C008 projection.
    pub original: CharacterMeshPreflightAudit,
    pub root_bones: RootBoneAudit,
}

pub fn audit_original_character_bindings(
    root: &Path,
    scratch: &Path,
) -> ImportResult<CharacterBindingsAudit> {
    super::import::audit_character_bindings(root, scratch)
}

pub fn write_original_character_bindings(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> ImportResult<CharacterBindingsAudit> {
    let root = crate::source_io::plain_directory(root)?;
    let output = crate::source_io::checked_output(&root, output)?;
    let report = audit_original_character_bindings(&root, scratch)?;
    crate::source_io::save_json_new(&report, &root, &output, 32 * 1024 * 1024)?;
    Ok(report)
}

pub(super) fn build(
    bundle: &BundleReader,
    character: &CharacterAudit,
    root: &Path,
    scratch: &Path,
) -> ImportResult<RootBoneAudit> {
    source::build(bundle, character, root, scratch)
}
