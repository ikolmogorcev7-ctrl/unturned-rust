//! CONTENT-016: fresh pinned source metadata and independently admitted mip zero.
use super::{CharacterIdentity, FaceRequest, Inspection, Outcome};
use crate::{cache::SourceFile, source_io};
use serde::Serialize;
use std::path::{Path, PathBuf};
use unity_rs_core::{
    loader::AssetCollection, scene::resolve_object_reference, serialized::ObjectReference,
};
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod io_tests;
mod metadata;
mod pixels;
#[cfg(test)]
mod tests;

const MAX_OBJECT: u64 = 16 * 1024;
const PIN_FILE: &str = "CAB-13bab8a01683773dc7e9ece82d58bc7a";
const PIN_TARGET: &str = "70a7efa429ef9245f0e917567035fbb6b0870884e7a0b20f1d8c65d117e8778f";
const PIN_BUNDLE: &str = "f56882bf9fffc433dd0cb5b65ca1201f179429ab395d627811dd1c2751d2ee13";

struct FreshSource {
    root: PathBuf,
    sources: [SourceFile; 2],
    opened: super::source::OpenedSource,
    inspection: Inspection,
    selected: Selected,
}
struct Selected {
    file: usize,
    object: usize,
    identity: CharacterIdentity,
}

/// A report is an observation of this call, never a deserializable source token.
pub struct Face0Texture0Metadata {
    report: Texture0Report,
}
impl Face0Texture0Metadata {
    pub const fn report(&self) -> &Texture0Report {
        &self.report
    }
    pub fn identity(&self) -> &CharacterIdentity {
        &self.report.identity
    }
    pub fn requests(&self) -> &[FaceRequest; 2] {
        &self.report.requests
    }
}
pub struct Face0Texture0Pixels {
    metadata: Face0Texture0Metadata,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}
impl Face0Texture0Pixels {
    pub const fn width(&self) -> u32 {
        self.width
    }
    pub const fn height(&self) -> u32 {
        self.height
    }
    pub fn rgba8(&self) -> &[u8] {
        &self.rgba
    }
    pub const fn report(&self) -> &Texture0Report {
        &self.metadata.report
    }
}
#[derive(Serialize)]
pub struct Texture0Report {
    schema: &'static str,
    sdk_pin: &'static str,
    scope: &'static str,
    sources: [SourceFile; 2],
    requests: [FaceRequest; 2],
    closure_complete: bool,
    source_stats: super::source::SourceStats,
    container_stats: super::MetadataStats,
    identity: CharacterIdentity,
    raw: metadata::RawMetadata,
    pixel_status: &'static str,
    pixels: Option<pixels::PixelReport>,
}

pub fn audit_original_face0_texture0_metadata(
    installation: &Path,
    scratch: &Path,
) -> Result<Face0Texture0Metadata, String> {
    let source = fresh_source(installation, scratch)?;
    let file = &source.opened.collection.serialized_files()[source.selected.file].file;
    let raw = metadata::read(file, source.selected.object)?;
    finish(source, raw, None)
}
pub fn read_original_face0_texture0(
    installation: &Path,
    scratch: &Path,
) -> Result<Face0Texture0Pixels, String> {
    // A previous metadata result or JSON is deliberately not an input here.
    let source = fresh_source(installation, scratch)?;
    let file = &source.opened.collection.serialized_files()[source.selected.file].file;
    let raw = metadata::read(file, source.selected.object)?;
    let decoded = pixels::read(
        &source.opened.collection,
        file,
        source.selected.object,
        &raw,
    )?;
    let metadata = finish(source, raw, Some(decoded.report))?;
    Ok(Face0Texture0Pixels {
        metadata,
        width: decoded.image.width,
        height: decoded.image.height,
        rgba: decoded.image.pixels,
    })
}
pub fn write_original_face0_texture0_metadata(
    installation: &Path,
    scratch: &Path,
    output: &Path,
) -> Result<Face0Texture0Metadata, String> {
    let root = source_io::plain_directory(installation)?;
    let output = source_io::checked_output(&root, output)?;
    let metadata = audit_original_face0_texture0_metadata(&root, scratch)?;
    source_io::save_json_new(metadata.report(), &root, &output, 128 * 1024)?;
    Ok(metadata)
}
fn finish(
    source: FreshSource,
    raw: metadata::RawMetadata,
    pixels: Option<pixels::PixelReport>,
) -> Result<Face0Texture0Metadata, String> {
    unchanged(&source)?;
    let report = Texture0Report {
        schema: "FACE0_TEXTURE0_SOURCE_V1",
        sdk_pin: super::SDK_PIN,
        scope: "Offline source metadata/basepixels only; no runtime appearance, encoding/sampling/gamma/defaults, Unity or native/cache/instance admission. Boolean values are public-reader logical u8!=0, not raw source bytes.",
        sources: source.sources,
        requests: source.inspection.requests,
        closure_complete: false,
        source_stats: source.opened.stats,
        container_stats: source.inspection.stats,
        identity: source.selected.identity,
        raw,
        pixel_status: if pixels.is_some() {
            "DecodedInlineMip0"
        } else {
            "PixelNotAttempted"
        },
        pixels,
    };
    super::check_report_size(&report)?;
    Ok(Face0Texture0Metadata { report })
}

fn select(
    collection: &AssetCollection,
    requests: &[FaceRequest; 2],
    pins: bool,
) -> Result<Selected, String> {
    let first = &requests[0];
    if first.requested_key != super::REQUEST_KEYS[0]
        || first.outcome != Outcome::UniqueTexture2D
        || first.occurrences.len() != 1
    {
        return Err(format!(
            "Texture0 discovery requires one unique first target; outcome={:?}, occurrences={}",
            first.outcome,
            first.occurrences.len()
        ));
    }
    let occurrence = &first.occurrences[0];
    let source_file = collection
        .serialized_files()
        .iter()
        .position(|f| f.path == occurrence.class142.serialized_file)
        .ok_or("Texture0 source occurrence file missing")?;
    let ptr = ObjectReference {
        file_id: occurrence.raw_file_id,
        path_id: occurrence.raw_path_id,
    };
    if ptr.file_id < 0 || ptr.path_id == 0 {
        return Err("Texture0 raw reference is negative/null".into());
    }
    let resolved = resolve_object_reference(collection, source_file, ptr)
        .map_err(super::err)?
        .ok_or("Texture0 target unresolved")?;
    if resolved.object.class_id != 28 || resolved.object.byte_size > MAX_OBJECT {
        return Err(format!(
            "Texture0 object gate before tree/texture reader: class={},bytes={},cap={MAX_OBJECT}",
            resolved.object.class_id, resolved.object.byte_size
        ));
    }
    let identity = super::identity(
        collection,
        resolved.file_index,
        resolved.object_index,
        &mut 0,
        MAX_OBJECT,
        MAX_OBJECT,
    )?;
    if Some(&identity) != first.target.as_ref() {
        return Err(
            "Texture0 discovered identity differs from SAME collection re-resolution/hash".into(),
        );
    }
    if pins
        && (identity.serialized_file != PIN_FILE
            || identity.path_id != "-4814103724627405627"
            || identity.object_bytes != 1488
            || identity.object_sha256 != PIN_TARGET
            || occurrence.class142.serialized_file != PIN_FILE
            || occurrence.class142.path_id != "1"
            || occurrence.class142.class_id != 142
            || occurrence.class142.object_bytes != 3073988
            || occurrence.class142.object_sha256 != PIN_BUNDLE
            || occurrence.ordinal != 3604
            || ptr.file_id != 0
            || ptr.path_id != -4814103724627405627
            || occurrence.preload_index != 33075
            || occurrence.preload_size != 1
            || requests[1].requested_key != super::REQUEST_KEYS[1]
            || requests[1].outcome != Outcome::MissingContainer
            || !requests[1].occurrences.is_empty()
            || requests[1].target.is_some())
    {
        return Err("Texture0 exact post-discovery pins/EmissionMissing boundary mismatch".into());
    }
    Ok(Selected {
        file: resolved.file_index,
        object: resolved.object_index,
        identity,
    })
}
fn fresh_source(installation: &Path, scratch: &Path) -> Result<FreshSource, String> {
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Texture0 scratch must be outside installation".into());
    }
    let sources = [
        source_io::fingerprint(&root, "Bundles/MasterBundle.dat", super::MAX_CONFIG)?,
        source_io::fingerprint(&root, "Bundles/core.masterbundle", super::MAX_CORE)?,
    ];
    let config = super::config::parse(&super::verified_config(&root, &sources[0])?)?;
    config
        .asset_prefix
        .len()
        .checked_mul(4)
        .and_then(|n| n.checked_add(8192))
        .filter(|n| *n <= super::MAX_SELECTED)
        .ok_or("Selected request/prefix cap before formatting")?;
    let formatted = [
        config.formatted(super::REQUEST_KEYS[0])?,
        config.formatted(super::REQUEST_KEYS[1])?,
    ];
    let opened = super::source::open(&root, &scratch, &sources[1])?;
    let inspection = super::inspect(&opened.collection, &formatted)?;
    let selected = select(&opened.collection, &inspection.requests, true)?;
    if sources[0].bytes != 571
        || sources[0].sha256 != "e60f7b1280180944951b33f0754c4a5523add5794421ec9dea40a168206bf181"
        || sources[1].bytes != 117317144
        || sources[1].sha256 != "a3c7fc77448f7136f01fc0c9d996045a919436d308b57fef734988d3af7e58cf"
        || config.generation != 6
        || config.asset_prefix != "Assets/CoreMasterBundle"
    {
        return Err("Texture0 config/core generation pins mismatch after discovery".into());
    }
    Ok(FreshSource {
        root,
        sources,
        opened,
        inspection,
        selected,
    })
}
fn unchanged(source: &FreshSource) -> Result<(), String> {
    for (expected, limit) in source
        .sources
        .iter()
        .zip([super::MAX_CONFIG, super::MAX_CORE])
    {
        let actual = source_io::fingerprint(&source.root, &expected.path, limit)?;
        if actual.bytes != expected.bytes || actual.sha256 != expected.sha256 {
            return Err(format!("Texture0 source changed: {}", expected.path));
        }
    }
    Ok(())
}

#[cfg(test)]
mod probe {
    use super::*;
    #[test]
    #[ignore = "Explicit fresh source metadata-only layout discovery on own Agent2 D"]
    fn original_texture0_layout_probe() {
        assert_eq!(std::env::var("UNTURNED_TEXTURE0_PROBE").unwrap(), "1");
        let installation = std::env::var_os("UNTURNED_TEXTURE0_INSTALLATION").unwrap();
        let scratch = std::env::var_os("UNTURNED_AGENT_CACHE").unwrap();
        let outputs = std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap();
        let source = fresh_source(Path::new(&installation), Path::new(&scratch)).unwrap();
        let file = &source.opened.collection.serialized_files()[source.selected.file].file;
        let tree = file.object_type_tree(source.selected.object).unwrap();
        assert!(tree.nodes.len() <= 512);
        let names: usize = tree
            .nodes
            .iter()
            .map(|n| n.type_name.len() + n.field_name.len())
            .sum();
        assert!(names + tree.string_buffer.len() <= 32768);
        let rows: Vec<_> = tree
            .nodes
            .iter()
            .map(|n| {
                (
                    &n.type_name,
                    &n.field_name,
                    n.level,
                    n.byte_size,
                    n.meta_flags,
                )
            })
            .collect();
        unchanged(&source).unwrap();
        let out = Path::new(&outputs).join("content016-layout-discovery.json");
        source_io::save_json_new(&serde_json::json!({"task":"CONTENT-016","scope":"embedded schema only; no dynamic values/pixels","target":source.selected.identity,"nodes":rows}),&source.root,&out,131072).unwrap();
        println!(
            "CONTENT016 embedded layout nodes={} names_bytes={names}",
            tree.nodes.len()
        );
    }
    #[test]
    #[ignore = "Explicit fresh metadata-only measurement before codec admission"]
    fn original_texture0_metadata_probe() {
        assert_eq!(std::env::var("UNTURNED_TEXTURE0_PROBE").unwrap(), "1");
        let installation = std::env::var_os("UNTURNED_TEXTURE0_INSTALLATION").unwrap();
        let scratch = std::env::var_os("UNTURNED_AGENT_CACHE").unwrap();
        let outputs = std::env::var_os("UNTURNED_AGENT_OUTPUTS").unwrap();
        let metadata = write_original_face0_texture0_metadata(
            Path::new(&installation),
            Path::new(&scratch),
            &Path::new(&outputs).join("content016-metadata-discovery.json"),
        )
        .unwrap();
        println!(
            "CONTENT016 measured metadata format={} width={} height={} encoded={}",
            metadata.report.raw.integer("m_TextureFormat").unwrap(),
            metadata.report.raw.integer("m_Width").unwrap(),
            metadata.report.raw.integer("m_Height").unwrap(),
            metadata.report.raw.image.size
        );
    }
}
