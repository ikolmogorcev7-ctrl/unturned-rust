//! Deterministic metadata-only movement audio inventory. No runtime playback.
mod decode;
mod playback;
pub mod surface_map;
pub use decode::{DecodedAudit, EncodedInfo};
pub use playback::{BankImportSummary, import_bank};
pub(crate) mod definitions;

use crate::{
    bundle::{
        BundleReader,
        audio_audit::{Clip, Definition, EffectAudio, Identity},
    },
    cache::SourceFile,
    import_map, source_io,
};
use definitions::{AudioReference, Binding, Surface};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const MAX_SOURCE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;
#[derive(Debug, Serialize)]
pub struct ClipAudit {
    pub identity: Identity,
    pub metadata: Option<Clip>,
    pub encoded: Option<decode::EncodedInfo>,
    pub decoded: Option<decode::DecodedAudit>,
    pub status: String,
    pub diagnostics: Vec<String>,
}
#[derive(Debug, Serialize)]
pub struct UnresolvedDefinition {
    pub reference: AudioReference,
    pub diagnostic: String,
}
#[derive(Debug, Serialize)]
pub struct RelatedEffectAudit {
    pub event: &'static str,
    pub sdk_effect_guid: &'static str,
    pub definition_source: &'static str,
    pub prefab: Option<EffectAudio>,
    pub diagnostic: Option<String>,
}
const BONES_DEFINITION: &str = "Bundles/Effects/General/Bones/Bones.dat";
const BONES_GUID: &str = "663158e0a71346068947b29978818ef7";
fn bones_definition(bytes: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
    let document = native_dat::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|error| error.to_string())?;
    let identity = document
        .root
        .get_str("GUID")
        .and_then(crate::source::canonical_guid);
    if identity.as_deref() != Some(BONES_GUID)
        || document.root.get_str("Type") != Some("Effect")
        || document.root.get_str("ID") != Some("31")
    {
        return Err(
            "Selected Bones.dat does not match SDK BonesRef GUID / Effect / legacyID31".into(),
        );
    }
    if document.root.get("OneShotAudio").is_some() {
        return Err("Bones.dat now authors OneShotAudio; an additional AudioReference traversal is required".into());
    }
    Ok(())
}
#[derive(Serialize)]
pub struct MovementAudioInventory {
    pub schema: u32,
    pub scope: &'static str,
    pub sdk_revision: &'static str,
    pub source_version: String,
    pub rights_status: &'static str,
    pub sources_verified_unchanged: bool,
    pub decode_attempts: u8,
    pub sources: Vec<SourceFile>,
    /// Every logical serialized/resource identity in this report belongs here.
    pub container: SourceFile,
    pub event_evidence: Vec<serde_json::Value>,
    pub surfaces: Vec<Surface>,
    pub bindings: Vec<Binding>,
    pub definitions: Vec<Definition>,
    pub unresolved_definitions: Vec<UnresolvedDefinition>,
    pub related_effects: Vec<RelatedEffectAudit>,
    pub clips: Vec<ClipAudit>,
    pub blockers: Vec<String>,
}
fn files(root: &Path) -> Result<Vec<String>, String> {
    let relative = "Bundles/Assets/PhysicsMaterials";
    let directory = source_io::checked_input(root, relative)?;
    let mut files = Vec::new();
    let mut entries = 0;
    for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
        entries += 1;
        if entries > 256 {
            return Err("Physics-material directory exceeds256 entries".into());
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let metadata = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        if import_map::is_link(&metadata) || !metadata.is_file() {
            return Err("Physics-material scope must contain only regular files".into());
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "Physics-material filename must be UTF8")?;
        definitions::safe_path(&name)?;
        if name.to_ascii_lowercase().ends_with(".asset") {
            files.push(format!("{relative}/{name}"));
        }
    }
    files.sort();
    if files.is_empty() || files.len() > 128 {
        return Err("Physics-material scope requires1..128 definitions".into());
    }
    Ok(files)
}
fn configuration(bytes: &[u8]) -> Result<(String, String), String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let doc = native_dat::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let name = doc
        .root
        .get_str("Asset_Bundle_Name")
        .ok_or("Missing core bundle name")?;
    let prefix = doc
        .root
        .get_str("Asset_Prefix")
        .ok_or("Missing core bundle prefix")?;
    definitions::safe_path(name)?;
    definitions::safe_path(prefix)?;
    let version = doc
        .root
        .get_str("Master_Bundle_Version")
        .or_else(|| doc.root.get_str("Asset_Bundle_Version"));
    if !name.eq_ignore_ascii_case("core.masterbundle") || version != Some("6") {
        return Err("Movement audio inventory supports explicitly selected official core bundle generation6".into());
    }
    Ok((name.into(), prefix.into()))
}
/// Official default PhysicsMaterials only. No Workshop/load-order inference.
/// A report is metadata-only, create-new and independent of runtime cache DTOs.
pub fn inventory(
    installation: &Path,
    scratch: &Path,
    output: &Path,
    source_version: &str,
    decode_one: bool,
) -> Result<MovementAudioInventory, String> {
    if source_version.is_empty() || source_version.len() > 256 {
        return Err("Source version must contain1..256 bytes".into());
    }
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    let output = source_io::checked_output(&root, output)?;
    if source_io::within(&scratch, &root) {
        return Err("Scratch must be outside original installation".into());
    }
    let before_files = files(&root)?;
    for relative in [
        "Bundles/Assets/MasterBundle.dat",
        "Bundles/Assets/PhysicsMaterials/MasterBundle.dat",
    ] {
        match fs::symlink_metadata(root.join(relative)) {
            Ok(_) => {
                return Err(format!(
                    "Nested master bundle configuration is outside selected default scope: {relative}"
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    let mut sources = Vec::new();
    let mut read_metadata = |relative: &str| -> Result<Vec<u8>, String> {
        let source = source_io::fingerprint(&root, relative, 64 * 1024)?;
        let bytes =
            import_map::read_regular_file(&root, relative, 64 * 1024).map_err(|e| e.to_string())?;
        if format!("{:x}", Sha256::digest(&bytes)) != source.sha256 {
            return Err("Metadata changed after fingerprint".into());
        }
        sources.push(source);
        Ok(bytes)
    };
    let (bundle_name, prefix) = configuration(&read_metadata("Bundles/MasterBundle.dat")?)?;
    let mut surfaces = Vec::new();
    let mut total_metadata = 0;
    for file in &before_files {
        let bytes = read_metadata(file)?;
        total_metadata += bytes.len();
        if total_metadata > 4 * 1024 * 1024 {
            return Err("Physics-material metadata exceeds4MiB aggregate".into());
        }
        surfaces.push(definitions::parse(file, &bytes, &bundle_name)?);
    }
    // Pinned PlayerLife.BonesRef is an indirect landing/injury dependency,
    // separate from surface BipedLand. Keep its failure visible independently.
    let bones_input=read_metadata(BONES_DEFINITION).and_then(|bytes|{
        bones_definition(&bytes)?;
        for relative in ["Bundles/Effects/MasterBundle.dat","Bundles/Effects/General/MasterBundle.dat","Bundles/Effects/General/Bones/MasterBundle.dat"] {
            match fs::symlink_metadata(root.join(relative)) {
                Ok(_)=>return Err(format!("BonesRef nested master bundle configuration is outside selected scope: {relative}")),
                Err(error) if error.kind()==std::io::ErrorKind::NotFound=>{},
                Err(error)=>return Err(error.to_string()),
            }
        }
        Ok(())
    });
    let bindings = definitions::resolve(&surfaces);
    let mut blockers = BTreeSet::new();
    for binding in &bindings {
        for diagnostic in &binding.diagnostics {
            blockers.insert(format!(
                "{} / {}: {diagnostic}",
                binding.surface_source, binding.event
            ));
        }
    }
    let references: BTreeSet<_> = bindings
        .iter()
        .filter_map(|binding| {
            binding
                .reference
                .as_ref()
                .filter(|reference| !reference.declared_null)
                .cloned()
        })
        .collect();
    if references.len() > 128 {
        return Err("Movement inventory exceeds128 referenced definitions".into());
    }
    let source = source_io::fingerprint(&root, "Bundles/core.masterbundle", MAX_SOURCE_BYTES)?;
    let reader = BundleReader::open(
        &source_io::checked_input(&root, "Bundles/core.masterbundle")?,
        &scratch,
    )?;
    let container = source.clone();
    sources.push(source);
    let mut definitions = Vec::new();
    let mut unresolved_definitions = Vec::new();
    let mut targets = BTreeMap::new();
    for reference in references {
        let result = if reference.bundle.eq_ignore_ascii_case(&bundle_name) {
            reader.movement_audio_definition(&format!("{prefix}/{}", reference.asset_path))
        } else {
            Err(format!(
                "Referenced master bundle {:?} is outside selected official core scope",
                reference.bundle
            ))
        };
        match result {
            Ok(definition) => {
                for link in &definition.clips {
                    if let Some(identity) = &link.target {
                        targets.insert(
                            (identity.serialized_file.clone(), identity.path_id.clone()),
                            identity.clone(),
                        );
                        if targets.len() > 1024 {
                            return Err("Movement inventory exceeds1024 distinct AudioClips".into());
                        }
                    }
                    if let Some(error) = &link.diagnostic {
                        blockers.insert(format!(
                            "{} / clip{}: {error}",
                            reference.asset_path, link.ordinal
                        ));
                    }
                }
                definitions.push(definition);
            }
            Err(error) => {
                blockers.insert(format!("{}: {error}", reference.asset_path));
                unresolved_definitions.push(UnresolvedDefinition {
                    reference,
                    diagnostic: error,
                });
            }
        }
    }
    let mut ordered_targets: Vec<_> = targets.values().cloned().collect();
    let mut related = RelatedEffectAudit {
        event: "landing_leg_break_effect",
        sdk_effect_guid: BONES_GUID,
        definition_source: BONES_DEFINITION,
        prefab: None,
        diagnostic: None,
    };
    let bones = bones_input.and_then(|()| {
        reader.movement_effect_audio(&format!("{prefix}/Effects/General/Bones/Effect.prefab"))
    });
    match bones {
        Ok(effect) => {
            for audio in &effect.audio_sources {
                if let Some(identity) = &audio.clip.target {
                    let key = (identity.serialized_file.clone(), identity.path_id.clone());
                    targets.entry(key).or_insert_with(|| {
                        ordered_targets.push(identity.clone());
                        identity.clone()
                    });
                    if targets.len() > 1024 {
                        return Err("Movement/related effects exceed1024 AudioClips".into());
                    }
                }
                if let Some(error) = &audio.clip.diagnostic {
                    blockers.insert(format!(
                        "Bones effect AudioSource {}: {error}",
                        audio.source.path_id
                    ));
                }
            }
            related.prefab = Some(effect);
        }
        Err(error) => {
            blockers.insert(format!("BonesRef related landing effect: {error}"));
            related.diagnostic = Some(error);
        }
    }
    let mut clips = Vec::new();
    let mut hashed_payload = 0;
    let mut decode_attempts = 0;
    let mut decoded_one = false;
    for identity in ordered_targets {
        let mut audit = ClipAudit {
            identity: identity.clone(),
            metadata: None,
            encoded: None,
            decoded: None,
            status: "metadata_blocked".into(),
            diagnostics: vec![],
        };
        match reader.movement_audio_clip(&identity, MAX_PAYLOAD_BYTES - hashed_payload) {
            Err(error) => {
                blockers.insert(format!(
                    "AudioClip {}:{}: {error}",
                    identity.serialized_file, identity.path_id
                ));
                audit.diagnostics.push(error);
            }
            Ok((metadata, payload)) => {
                hashed_payload += metadata.resource_bytes;
                match decode::inspect(&payload) {
                    Ok(encoded) => {
                        if encoded.sample_rate != metadata.sample_rate
                            || encoded.channels != metadata.channels
                            || (encoded.duration_seconds - metadata.duration_seconds).abs()
                                > 0.001 + 1.0 / f64::from(metadata.sample_rate)
                        {
                            audit.status = "metadata_mismatch".into();
                            audit.diagnostics.push("Unity AudioClip rate/channels/duration differ from encoded payload".into());
                            blockers
                                .insert(format!("{}: metadata/payload mismatch", metadata.name));
                        } else if metadata.load_type_name.is_none() {
                            audit.status = "load_type_unsupported".into();
                            audit
                                .diagnostics
                                .push(format!("Unmapped Unity load type{}", metadata.load_type));
                            blockers.insert(format!(
                                "{}: unmapped load type{}",
                                metadata.name, metadata.load_type
                            ));
                        } else if metadata.subsound_index != 0 {
                            audit.status = "selector_unsupported".into();
                            audit.diagnostics.push(format!(
                                "Nonzero subsound index{} cannot select this single-subsound bank",
                                metadata.subsound_index
                            ));
                            blockers.insert(format!(
                                "{}: unsupported subsound selector{}",
                                metadata.name, metadata.subsound_index
                            ));
                        } else if encoded.codec.ends_with("_unsupported") {
                            audit.status = "codec_unsupported".into();
                            audit.diagnostics.push(format!(
                                "{} requires an audited native decoder",
                                encoded.codec
                            ));
                            blockers.insert(format!("{}: {}", metadata.name, encoded.codec));
                        } else {
                            audit.status = "metadata_verified".into();
                        }
                        audit.encoded = Some(encoded);
                    }
                    Err(error) => {
                        audit.status = "codec_or_payload_blocked".into();
                        blockers.insert(format!("{}: {error}", metadata.name));
                        audit.diagnostics.push(error);
                    }
                }
                if decode_one
                    && !decoded_one
                    && decode_attempts < 8
                    && audit.status == "metadata_verified"
                {
                    decode_attempts += 1;
                    let result = if metadata.subsound_index == 0 {
                        decode::audit(
                            &payload,
                            Some(metadata.bits_per_sample),
                            metadata.sample_rate,
                            metadata.channels,
                            metadata.duration_seconds,
                        )
                    } else {
                        Err(format!(
                            "Nonzero subsound index{} requires an audited selector",
                            metadata.subsound_index
                        ))
                    };
                    match result {
                        Ok(decoded) => {
                            decoded_one = true;
                            audit.status = "decode_verified".into();
                            audit.decoded = Some(decoded);
                        }
                        Err(error) => {
                            audit.status = "decode_blocked".into();
                            blockers.insert(format!("{}: {error}", metadata.name));
                            audit.diagnostics.push(error);
                        }
                    }
                }
                audit.metadata = Some(metadata);
            }
        }
        clips.push(audit);
    }
    if decode_one && !clips.iter().any(|clip| clip.decoded.is_some()) {
        blockers.insert(
            "Requested bounded decode: no source clip was verified; inspect per-clip blockers"
                .into(),
        );
    }
    for source in &sources {
        let after = source_io::fingerprint(&root, &source.path, MAX_SOURCE_BYTES)?;
        if after.bytes != source.bytes || after.sha256 != source.sha256 {
            return Err(format!(
                "Source changed during audio inventory: {}",
                source.path
            ));
        }
    }
    if files(&root)? != before_files {
        return Err("Physics-material directory changed during audio inventory".into());
    }
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    let report = MovementAudioInventory {
        schema: 1,
        scope: "official_default_physics_material_movement_audio_metadata_not_playback",
        sdk_revision: "c8f74c43e229e0510f246b17c0650c050ae0d203",
        source_version: source_version.into(),
        rights_status: "not_assessed-local-audit-only",
        sources_verified_unchanged: true,
        decode_attempts,
        sources,
        container,
        event_evidence: vec![
            serde_json::json!({"events":["FootstepWalk","FootstepRun","BipedLand"],"source":"Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs","source_sha256":"4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4","selection":"PhysicMaterialCustomData.GetAudioDef; fallback by GUID; first declared event wins even if missing clip","evidence":"docs/agents/agent-2/CONTENT-004-SDK.md"}),
            serde_json::json!({"event":"Jump","status":"no_direct_clip_reference_in_pinned_PlayerMovement_jump_branch","source":"Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerMovement.cs:1308-1315","source_sha256":"4c05367ddfc99f08700c4b851a43b766d0981627bd737d6bd9d47c137420c7b4","scope":"velocity/stamina branch; not a claim that injury/swim/mods are silent"}),
            serde_json::json!({"event":"landing_leg_break_effect","effect_guid":BONES_GUID,"source":"Assets/Runtime/Assembly-CSharp/Unturned/Player/PlayerLife.cs:2370-2468","source_sha256":"f6dba26156e651aa7e2c0b95c6f473e1d9df1792c3d15f0ef60d6d50bf20c884","scope":"indirect EffectAsset when shouldBreakLegs; not a direct jump clip"}),
        ],
        surfaces,
        bindings,
        definitions,
        unresolved_definitions,
        related_effects: vec![related],
        clips,
        blockers: blockers.into_iter().collect(),
    };
    source_io::save_json_new(&report, &root, &output, 4 * 1024 * 1024)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_source_output_existing_output_and_source_scratch_before_reading_bundle() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("source");
        let scratch = temp.path().join("scratch");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&scratch).unwrap();
        let protected = root.join("keep.json");
        fs::write(&protected, b"original").unwrap();
        assert!(inventory(&root, &scratch, &protected, "synthetic", false).is_err());
        assert_eq!(fs::read(&protected).unwrap(), b"original");
        let existing = temp.path().join("existing.json");
        fs::write(&existing, b"keep").unwrap();
        assert!(inventory(&root, &scratch, &existing, "synthetic", false).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
        let output = temp.path().join("new.json");
        assert!(inventory(&root, &root, &output, "synthetic", false).is_err());
        assert!(!output.exists());
    }
    #[test]
    fn metadata_discovery_is_sorted_and_refuses_nested_or_linked_sources() {
        let temp = tempfile::tempdir().unwrap();
        let root = source_io::plain_directory(temp.path()).unwrap();
        let directory = root.join("Bundles/Assets/PhysicsMaterials");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("z.asset"), b"z").unwrap();
        fs::write(directory.join("a.asset"), b"a").unwrap();
        let list = files(&root).unwrap();
        assert!(list[0].ends_with("a.asset"));
        assert!(list[1].ends_with("z.asset"));
        fs::create_dir(directory.join("nested")).unwrap();
        assert!(files(&root).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn resource_reparse_or_symlink_ancestors_are_never_followed() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let root = temp.path().join("source");
        fs::create_dir(&root).unwrap();
        symlink(&outside, root.join("Bundles")).unwrap();
        assert!(files(&root).is_err());
        let output = outside.join("new.json");
        assert!(inventory(&root, &outside, &output, "synthetic", false).is_err());
        assert!(!output.exists());
    }
    #[test]
    fn core_config_requires_explicit_generation_and_safe_prefix() {
        let valid=b"Asset_Bundle_Name core.masterbundle\nAsset_Prefix Assets/CoreMasterBundle\nAsset_Bundle_Version 6\n";
        assert_eq!(configuration(valid).unwrap().1, "Assets/CoreMasterBundle");
        for text in [
            "Asset_Bundle_Name core.masterbundle\nAsset_Prefix ../escape\nAsset_Bundle_Version 6\n",
            "Asset_Bundle_Name foreign.masterbundle\nAsset_Prefix Assets/Core\nAsset_Bundle_Version 6\n",
            "Asset_Bundle_Name core.masterbundle\nAsset_Prefix Assets/Core\nAsset_Bundle_Version 7\n",
        ] {
            assert!(configuration(text.as_bytes()).is_err());
        }
    }
    #[test]
    fn related_landing_effect_requires_exact_sdk_guid_type_and_legacy_id() {
        let valid = format!("GUID {BONES_GUID}\nType Effect\nID 31\n");
        bones_definition(valid.as_bytes()).unwrap();
        for invalid in [
            valid.replace(BONES_GUID, "11111111111111111111111111111111"),
            valid.replace("Type Effect", "Type Item"),
            valid.replace("ID 31", "ID 32"),
        ] {
            assert!(bones_definition(invalid.as_bytes()).is_err());
        }
        assert!(bones_definition(format!("{valid}OneShotAudio new.asset\n").as_bytes()).is_err());
    }
}
