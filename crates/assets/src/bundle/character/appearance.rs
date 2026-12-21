//! CONTENT-013 authored prefab material associations, before HumanClothes override.
use super::*;
mod fingerprint;
#[cfg(test)]
mod fixtures;
pub mod identity;
mod joins;
pub mod material;
mod source;
#[cfg(test)]
mod tests;
pub use geometry::GeometryError as AppearanceError;
pub type AppearanceResult<T> = Result<T, AppearanceError>;
pub use source::{
    AppearanceCounters, AppearanceMaterial, AppearanceReport, AuthoredBatching,
    RendererMaterialSlots, SourceCharacterAppearance,
};
pub(super) use source::{capture, finish};

pub fn audit_original_character_appearance(
    root: &Path,
    scratch: &Path,
) -> AppearanceResult<SourceCharacterAppearance> {
    super::import::audit_character_appearance(root, scratch)
}
pub fn write_original_character_appearance(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> AppearanceResult<SourceCharacterAppearance> {
    let root = crate::source_io::plain_directory(root).map_err(AppearanceError::Invalid)?;
    let output =
        crate::source_io::checked_output(&root, output).map_err(AppearanceError::Invalid)?;
    with_complete_audit(
        || audit_original_character_appearance(&root, scratch),
        |result| {
            crate::source_io::save_json_new(&result.report(), &root, &output, 2 * 1024 * 1024)
                .map_err(AppearanceError::Invalid)
        },
    )
}
fn with_complete_audit<T>(
    capture: impl FnOnce() -> AppearanceResult<T>,
    publish: impl FnOnce(&T) -> AppearanceResult<()>,
) -> AppearanceResult<T> {
    let result = capture()?;
    publish(&result)?;
    Ok(result)
}
