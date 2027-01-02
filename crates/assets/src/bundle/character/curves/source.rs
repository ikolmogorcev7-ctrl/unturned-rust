//! Orchestration and a borrowed metadata-only report. Raw paths/keys are owned
//! once; serialization never clones their strings or publishes numeric arrays.
use super::*;
use serde::ser::{SerializeSeq, SerializeStruct};
use unity_rs_core::animation_clip::read_animation_clip;

#[derive(Debug, Serialize)]
pub struct CaptureCounters {
    pub metadata_hashed_object_bytes: u64,
    pub metadata_scene_read_bytes: u64,
    pub selection_preflight: layout::GateBudget,
    pub numeric_gate: layout::GateBudget,
    pub numeric_parser_calls: u64,
    pub legacy_selected_clip_reads: usize,
    pub packet_materialize_calls: u64,
    pub packet_decoder_calls: u64,
    pub evaluator_calls: u64,
    pub retained: keys::RetainUsage,
    pub binding: bindings::BindingUsage,
}
#[derive(Debug, Serialize)]
pub struct CanonicalFingerprint {
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Debug, Serialize)]
pub struct LegacyFingerprints {
    pub c008: CanonicalFingerprint,
    pub c009: CanonicalFingerprint,
    pub c010: CanonicalFingerprint,
}
struct ClipCaptureMetadata {
    ordinal: usize,
    object_byte_start: u64,
    object_bytes: u64,
    bindings: bindings::CurveBindingReport,
}
pub(in crate::bundle::character) struct Capture {
    layout: layout::LayoutReference,
    selection: selection::AnimationSelection,
    generation: String,
    raw: Vec<keys::SourceClipKeys>,
    clips: Vec<ClipCaptureMetadata>,
    counters: CaptureCounters,
}

/// Immutable owned source result. Numeric records and the accepted legacy
/// snapshot remain accessible by shared references; only report() is serialized.
pub struct CharacterCurvesImport {
    legacy: root_bone::CharacterBindingsAudit,
    capture: Capture,
    compatibility: LegacyFingerprints,
}
impl CharacterCurvesImport {
    pub fn keys(&self) -> &[keys::SourceClipKeys] {
        &self.capture.raw
    }
    pub fn legacy(&self) -> &root_bone::CharacterBindingsAudit {
        &self.legacy
    }
    pub fn report(&self) -> CharacterCurvesReport<'_> {
        CharacterCurvesReport(self)
    }
    pub fn counters(&self) -> &CaptureCounters {
        &self.capture.counters
    }
    pub fn compatibility(&self) -> &LegacyFingerprints {
        &self.compatibility
    }
    pub fn graph_fingerprint(&self) -> &str {
        &self.capture.generation
    }
    pub fn selection(&self) -> &selection::AnimationSelection {
        &self.capture.selection
    }
    pub fn bindings(&self) -> impl Iterator<Item = &bindings::CurveBindingReport> {
        self.capture.clips.iter().map(|clip| &clip.bindings)
    }
}

pub struct CharacterCurvesReport<'a>(&'a CharacterCurvesImport);
impl Serialize for CharacterCurvesReport<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let value = self.0;
        let capture = &value.capture;
        let mut state = serializer.serialize_struct("CharacterCurvesReport", 12)?;
        state.serialize_field("schema", &1u32)?;
        state.serialize_field(
            "source_version",
            &value.legacy.original.character.source_version,
        )?;
        state.serialize_field("sources", &value.legacy.original.character.sources)?;
        state.serialize_field(
            "sources_verified_unchanged",
            &value.legacy.original.character.sources_verified_unchanged,
        )?;
        state.serialize_field("class74_layout", &capture.layout)?;
        state.serialize_field("animation_selection", &capture.selection)?;
        state.serialize_field("graph_fingerprint", &capture.generation)?;
        state.serialize_field("clips", &ClipsView { capture })?;
        state.serialize_field("counters", &capture.counters)?;
        state.serialize_field("compatibility", &value.compatibility)?;
        state.serialize_field("string_scope", "Decoded public-reader strings; not a lossless raw UTF8 import. U+FFFD names/paths never receive usable bindings")?;
        state.serialize_field("limitations", &[
            "Ordinary authored quaternion/position/scale key bits only; no interpolation/resampling/looping/mixing/evaluator",
            "No coordinate conversion, quaternion normalization/sign fixing, renderer-frame or native bind/pose claim",
            "Graph indices require resolved status and the current exact graph fingerprint; reload/change needs revalidation",
            "C008/C009/C010 projections and limitations stay unchanged; Mesh preflight and exact pins remain required",
            "Nonempty unsupported curve/packet representations abort the new companion; packet materialize/decode/evaluator calls remain0",
            "Legacy build rereads the selected clips under its unchanged limits; new typed parse2MiB/clip and raw retention2MiB aggregate are distinct ceilings; no RSS/benchmark claim",
        ])?;
        state.end()
    }
}
struct ClipsView<'a> {
    capture: &'a Capture,
}
impl Serialize for ClipsView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.capture.raw.len()))?;
        for (raw, metadata) in self.capture.raw.iter().zip(&self.capture.clips) {
            sequence.serialize_element(&ClipView { raw, metadata })?;
        }
        sequence.end()
    }
}
struct ClipView<'a> {
    raw: &'a keys::SourceClipKeys,
    metadata: &'a ClipCaptureMetadata,
}
impl Serialize for ClipView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("SourceClipMetadata", 8)?;
        state.serialize_field("animation_slot", &self.metadata.ordinal)?;
        state.serialize_field("observed_name", self.raw.name())?;
        state.serialize_field("object_byte_start", &self.metadata.object_byte_start)?;
        state.serialize_field("object_bytes", &self.metadata.object_bytes)?;
        // Successful public read_animation_clip enforces exact EOF itself.
        state.serialize_field("public_parser_exact_eof", &true)?;
        state.serialize_field("summary", self.raw.summary())?;
        state.serialize_field("binding_context", &self.metadata.bindings)?;
        state.serialize_field("paths", &PathsView(self.raw))?;
        state.end()
    }
}
struct PathsView<'a>(&'a keys::SourceClipKeys);
impl Serialize for PathsView<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct PathView<'a> {
            group: bindings::CurveGroup,
            ordinal: usize,
            decoded_source_path: &'a str,
        }
        let mut sequence = serializer.serialize_seq(Some(self.0.summary().curves as usize))?;
        for path in self.0.curve_paths() {
            sequence.serialize_element(&PathView {
                group: path.group,
                ordinal: path.ordinal,
                decoded_source_path: path.raw_path,
            })?;
        }
        sequence.end()
    }
}

pub(super) fn preflight(
    bundle: &BundleReader,
    root: &Path,
    scratch: &Path,
) -> CurveResult<selection::Admission> {
    selection::preflight(bundle, root, scratch)
}

pub(super) fn capture(
    bundle: &BundleReader,
    character: &CharacterAudit,
    admission: selection::Admission,
) -> CurveResult<Capture> {
    let selection::Admission {
        proof,
        layout: reference,
        selection,
        gate,
        metadata_hashed_object_bytes,
        metadata_scene_read_bytes,
    } = admission;
    let mut matching = character
        .animations
        .iter()
        .filter(|animation| animation.component == selection.component);
    let animation = matching.next().ok_or_else(|| {
        CurveError::Invalid("Admitted Animation111 missing from selected source graph".into())
    })?;
    if matching.next().is_some() {
        return Err(CurveError::Invalid(
            "Ambiguous admitted Animation111 identity in source graph".into(),
        ));
    }
    let owner_node = selection::validate_source_join(&character.nodes, animation, &selection)?;
    let generation = root_bone::joins::graph_fingerprint(&character.nodes)
        .map_err(|e| CurveError::Invalid(e.to_string()))?;
    let mut retention = keys::RetainBudget::new(keys::RetainLimits::default())?;
    let mut binding_budget =
        bindings::BindingBudget::new(bindings::BindingLimits::default()).map_err(binding_error)?;
    let mut numeric_gate = layout::GateBudget::default();
    let mut parser_calls = 0u64;
    let mut raw = Vec::new();
    let mut clips = Vec::new();
    raw.try_reserve_exact(2)
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    clips
        .try_reserve_exact(2)
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    for selected in &selection.clips {
        let (f, o) = bundle.locate(selected.key).map_err(CurveError::Invalid)?;
        let file = &bundle.collection.serialized_files()[f].file;
        selection::verify_target_tree(file, o, &proof)?;
        let context = selection::context(file, o, &selected.source, &proof)?;
        let region = file
            .object_region(o)
            .map_err(|e| CurveError::Invalid(e.to_string()))?;
        // This is the same FrozenSource file/object whose hash the gate reads.
        let typed = layout::read_bound_clip(
            context,
            &region,
            layout::GateLimits::default(),
            &mut numeric_gate,
            || {
                parser_calls = parser_calls
                    .checked_add(1)
                    .ok_or("Numeric parser call counter overflow")?;
                read_animation_clip(file, o, keys::typed_limits()).map_err(|e| e.to_string())
            },
        )?;
        if typed.path_id.to_string() != selected.source.path_id {
            return Err(CurveError::Invalid(
                "Typed clip pathID differs from admitted immutable source".into(),
            ));
        }
        let source_keys = keys::capture_clip(&typed, &mut retention)?;
        // Drop the per-clip typed DTO before processing the next clip. Its
        // source numeric Regions are never materialized or passed to decoders.
        drop(typed);
        let count = usize::try_from(source_keys.summary().curves)
            .map_err(|e| CurveError::Budget(e.to_string()))?;
        if count > 128 {
            return Err(CurveError::Budget(
                "Path-reference projection exceeds128curves before reserve".into(),
            ));
        }
        let mut paths = Vec::new();
        paths
            .try_reserve_exact(count)
            .map_err(|e| CurveError::Budget(e.to_string()))?;
        paths.extend(source_keys.curve_paths());
        let bound = bindings::bind_curves(
            &character.nodes,
            bindings::BindingOwnerInput {
                component: &selection.component,
                node: owner_node,
                game_object: &selection.game_object,
                transform: &selection.transform,
                graph_fingerprint: &generation,
            },
            &paths,
            &mut binding_budget,
        )
        .map_err(binding_error)?;
        drop(paths);
        clips.push(ClipCaptureMetadata {
            ordinal: selected.ordinal,
            object_byte_start: context.object_byte_start,
            object_bytes: context.object_bytes,
            bindings: bound,
        });
        raw.push(source_keys);
    }
    Ok(Capture {
        layout: reference,
        selection,
        generation,
        raw,
        clips,
        counters: CaptureCounters {
            metadata_hashed_object_bytes,
            metadata_scene_read_bytes,
            selection_preflight: gate,
            numeric_gate,
            numeric_parser_calls: parser_calls,
            legacy_selected_clip_reads: character.clips.len(),
            packet_materialize_calls: 0,
            packet_decoder_calls: 0,
            evaluator_calls: 0,
            retained: retention.usage(),
            binding: binding_budget.usage(),
        },
    })
}
fn binding_error(error: bindings::BindingError) -> CurveError {
    match error {
        bindings::BindingError::Budget(message) => CurveError::Budget(message),
        bindings::BindingError::InvalidGraph(message)
        | bindings::BindingError::InvalidSource(message) => CurveError::Invalid(message),
    }
}

pub(super) fn verify_reference_unchanged(root: &Path, capture: &Capture) -> CurveResult<()> {
    let expected = &capture.layout.source;
    let actual = crate::source_io::fingerprint(root, &expected.path, 128 * 1024 * 1024)
        .map_err(CurveError::Invalid)?;
    if actual.bytes != expected.bytes || actual.sha256 != expected.sha256 {
        return Err(CurveError::Invalid(
            "Class74 reference source changed before publication".into(),
        ));
    }
    Ok(())
}

pub(super) fn finish(
    legacy: root_bone::CharacterBindingsAudit,
    capture: Capture,
) -> CurveResult<CharacterCurvesImport> {
    let compatibility = LegacyFingerprints {
        c008: fingerprint(&legacy.original.character)?,
        c009: fingerprint(&legacy.original)?,
        c010: fingerprint(&legacy)?,
    };
    let result = CharacterCurvesImport {
        legacy,
        capture,
        compatibility,
    };
    let mut metadata = MetadataSink(0);
    serde_json::to_writer_pretty(&mut metadata, &result.report())
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    metadata
        .write_all(b"\n")
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    Ok(result)
}
fn fingerprint(value: &impl Serialize) -> CurveResult<CanonicalFingerprint> {
    let mut sink = FingerprintSink {
        bytes: 0,
        hash: Sha256::new(),
    };
    serde_json::to_writer_pretty(&mut sink, value)
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    sink.write_all(b"\n")
        .map_err(|e| CurveError::Budget(e.to_string()))?;
    Ok(CanonicalFingerprint {
        bytes: sink.bytes,
        sha256: format!("{:x}", sink.hash.finalize()),
    })
}
struct FingerprintSink {
    bytes: u64,
    hash: Sha256,
}
impl Write for FingerprintSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len() as u64)
            .filter(|n| *n <= 32 * 1024 * 1024)
            .ok_or_else(|| std::io::Error::other("Legacy canonical fingerprint exceeds32MiB"))?;
        self.hash.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
struct MetadataSink(usize);
impl Write for MetadataSink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|n| *n <= 2 * 1024 * 1024)
            .ok_or_else(|| {
                std::io::Error::other("C011 metadata report exceeds2MiB before publication")
            })?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
