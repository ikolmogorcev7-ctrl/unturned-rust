//! CONTENT-012 immutable source geometry. No native conversion or runtime readiness.
use super::*;
pub mod attributes;
mod budget;
mod fingerprint;
pub mod influences;
pub(super) mod source;
use super::import::SkinBinding;
pub use source::CharacterGeometryReport;
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod joins_tests;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "snake_case")]
pub enum GeometryError {
    Unsupported(String),
    Invalid(String),
    Budget(String),
}
impl std::fmt::Display for GeometryError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(s) => write!(out, "Unsupported: {s}"),
            Self::Invalid(s) => write!(out, "Invalid: {s}"),
            Self::Budget(s) => write!(out, "Budget: {s}"),
        }
    }
}
impl std::error::Error for GeometryError {}
pub type GeometryResult<T> = Result<T, GeometryError>;
impl From<raw_mesh::PreflightError> for GeometryError {
    fn from(e: raw_mesh::PreflightError) -> Self {
        match e {
            raw_mesh::PreflightError::Unsupported(s) => Self::Unsupported(s),
            raw_mesh::PreflightError::Invalid(s) => Self::Invalid(s),
            raw_mesh::PreflightError::Budget(s) => Self::Budget(s),
        }
    }
}
impl From<curves::CurveError> for GeometryError {
    fn from(e: curves::CurveError) -> Self {
        match e {
            curves::CurveError::Unsupported(s) => Self::Unsupported(s),
            curves::CurveError::Invalid(s) => Self::Invalid(s),
            curves::CurveError::Budget(s) => Self::Budget(s),
        }
    }
}

/// Authored submesh order and source fields, without index rebase or winding changes.
pub struct SourceSubMesh {
    ordinal: usize,
    raw: raw_mesh::RawSubMesh,
    indices: Vec<u32>,
}
impl SourceSubMesh {
    pub fn ordinal(&self) -> usize {
        self.ordinal
    }
    pub fn source(&self) -> &raw_mesh::RawSubMesh {
        &self.raw
    }
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }
}

/// Arrays are owned once and exposed only by shared references. No raw serialization.
pub struct SourceSkinnedMesh {
    renderer: CharacterIdentity,
    mesh: CharacterIdentity,
    graph: String,
    palette: Vec<usize>,
    raw: preflight::BoundMeshPreflight,
    attributes: attributes::RetainedAttributes,
    sub_meshes: Vec<SourceSubMesh>,
    influences: influences::AuthoredInfluences,
    old_geometry: String,
    payload: String,
    numeric_bytes: u64,
}
impl SourceSkinnedMesh {
    pub fn renderer(&self) -> &CharacterIdentity {
        &self.renderer
    }
    pub fn mesh(&self) -> &CharacterIdentity {
        &self.mesh
    }
    pub fn graph_fingerprint(&self) -> &str {
        &self.graph
    }
    pub fn bone_palette(&self) -> &[usize] {
        &self.palette
    }
    pub fn preflight(&self) -> &preflight::BoundMeshPreflight {
        &self.raw
    }
    pub fn attributes(&self) -> &attributes::RetainedAttributes {
        &self.attributes
    }
    pub fn sub_meshes(&self) -> &[SourceSubMesh] {
        &self.sub_meshes
    }
    pub fn influences(&self) -> &influences::AuthoredInfluences {
        &self.influences
    }
    pub fn legacy_geometry_sha256(&self) -> &str {
        &self.old_geometry
    }
    pub fn payload_fingerprint(&self) -> &str {
        &self.payload
    }
    pub fn numeric_bytes(&self) -> u64 {
        self.numeric_bytes
    }
}

#[derive(Debug, Default, Serialize)]
pub struct GeometryCounters {
    pub raw_capture_bytes: u64,
    pub geometry_decoder_calls: u64,
    pub legacy_mesh_decoder_calls: u64,
    pub decoded_numeric_bytes: u64,
    pub decoded_fixed4_skin_bytes: u64,
    pub legacy_uv0_duplicate_bytes: u64,
    pub resident_vertex_source_bytes: u64,
    pub decoded_source_index_buffer_bytes: u64,
    pub authored_influence_copy_bytes: u64,
    pub retained_numeric_bytes: u64,
    pub transferred_attribute_index_bytes: u64,
    pub retained_identity_string_bytes: u64,
    pub retained_vertices: u64,
    pub retained_indices: u64,
    pub retained_sub_meshes: u64,
    pub retained_bind_references: u64,
    pub retained_influence_pairs: u64,
}
pub struct CharacterGeometryImport {
    legacy: curves::CharacterCurvesImport,
    meshes: Vec<SourceSkinnedMesh>,
    counters: GeometryCounters,
    generation: String,
    c011: CanonicalFingerprint,
}
#[derive(Debug, Serialize)]
pub struct CanonicalFingerprint {
    pub bytes: u64,
    pub sha256: String,
}
impl CharacterGeometryImport {
    pub fn legacy(&self) -> &curves::CharacterCurvesImport {
        &self.legacy
    }
    pub fn meshes(&self) -> &[SourceSkinnedMesh] {
        &self.meshes
    }
    pub fn counters(&self) -> &GeometryCounters {
        &self.counters
    }
    pub fn payload_generation(&self) -> &str {
        &self.generation
    }
    pub fn report(&self) -> CharacterGeometryReport<'_> {
        source::CharacterGeometryReport(self)
    }
}

pub fn audit_original_character_geometry(
    root: &Path,
    scratch: &Path,
) -> GeometryResult<CharacterGeometryImport> {
    super::import::audit_character_geometry(root, scratch)
}
/// Only metadata is published. Both meshes must succeed before create-new output.
pub fn write_original_character_geometry(
    root: &Path,
    scratch: &Path,
    output: &Path,
) -> GeometryResult<CharacterGeometryImport> {
    let root = crate::source_io::plain_directory(root).map_err(GeometryError::Invalid)?;
    let output = crate::source_io::checked_output(&root, output).map_err(GeometryError::Invalid)?;
    let value = audit_original_character_geometry(&root, scratch)?;
    crate::source_io::save_json_new(&value.report(), &root, &output, 2 * 1024 * 1024)
        .map_err(GeometryError::Invalid)?;
    Ok(value)
}
