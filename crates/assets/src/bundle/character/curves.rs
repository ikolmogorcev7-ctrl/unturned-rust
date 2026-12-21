//! CONTENT-011: source ordinary keyframes and owner-relative bindings only.
//! No evaluator, pose conversion or shared persistence contract.
use super::*;
pub mod bindings;
pub mod keys;
pub mod layout;
mod selection;
mod source;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum CurveError {
    Unsupported(String),
    Invalid(String),
    Budget(String),
}
impl std::fmt::Display for CurveError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(message) => write!(out, "Unsupported: {message}"),
            Self::Invalid(message) => write!(out, "Invalid: {message}"),
            Self::Budget(message) => write!(out, "Budget: {message}"),
        }
    }
}
impl std::error::Error for CurveError {}
pub type CurveResult<T> = Result<T, CurveError>;
impl From<layout::LayoutError> for CurveError {
    fn from(error: layout::LayoutError) -> Self {
        match error {
            layout::LayoutError::Unsupported(message) => Self::Unsupported(message),
            layout::LayoutError::Invalid(message) => Self::Invalid(message),
            layout::LayoutError::Budget(message) => Self::Budget(message),
        }
    }
}
impl From<keys::KeysError> for CurveError {
    fn from(error: keys::KeysError) -> Self {
        match error {
            keys::KeysError::Unsupported(message) => Self::Unsupported(message),
            keys::KeysError::Invalid(message) => Self::Invalid(message),
            keys::KeysError::Budget(message) => Self::Budget(message),
        }
    }
}

pub use selection::{AnimationSelection, RawClipReference, SelectedClip};
pub use source::{CharacterCurvesImport, CharacterCurvesReport};

pub(super) fn preflight(
    bundle: &BundleReader,
    root: &Path,
    scratch: &Path,
) -> CurveResult<selection::Admission> {
    source::preflight(bundle, root, scratch)
}
pub(super) fn capture(
    bundle: &BundleReader,
    character: &CharacterAudit,
    admission: selection::Admission,
) -> CurveResult<source::Capture> {
    source::capture(bundle, character, admission)
}
pub(super) fn verify_reference_unchanged(
    root: &Path,
    capture: &source::Capture,
) -> CurveResult<()> {
    source::verify_reference_unchanged(root, capture)
}
pub(super) fn finish(
    legacy: root_bone::CharacterBindingsAudit,
    capture: source::Capture,
) -> CurveResult<CharacterCurvesImport> {
    source::finish(legacy, capture)
}

pub fn audit_original_character_curves(
    root: &Path,
    scratch: &Path,
) -> CurveResult<CharacterCurvesImport> {
    super::import::audit_character_curves(root, scratch)
}
/// Writes metadata only; numeric source keys remain in the returned immutable
/// owned result. A failure never publishes a partial successful report.
pub fn write_original_character_curves(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> CurveResult<CharacterCurvesImport> {
    let root = crate::source_io::plain_directory(root).map_err(CurveError::Invalid)?;
    let output = crate::source_io::checked_output(&root, output).map_err(CurveError::Invalid)?;
    let result = audit_original_character_curves(&root, scratch)?;
    crate::source_io::save_json_new(&result.report(), &root, &output, 32 * 1024 * 1024)
        .map_err(CurveError::Invalid)?;
    Ok(result)
}
