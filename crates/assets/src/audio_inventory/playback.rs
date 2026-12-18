//! Offline bridge from verified source definitions to a bounded native PCM bank.
//! The game never opens the source installation or invokes a container decoder.
use super::*;
use crate::cache::audio::{
    AudioBank, BankMetadata, Binding as BankBinding, BindingStatus, ClipRecord, DefinitionRecord,
    MAX_CLIPS, MAX_PCM_BYTES, SurfaceRecord,
};

#[derive(Debug, Serialize)]
pub struct BankImportSummary {
    pub surfaces: usize,
    pub definitions: usize,
    pub clips: usize,
    pub pcm_bytes: usize,
    pub sources_verified_unchanged: bool,
}

fn object_id(identity: &Identity) -> String {
    format!("{}:{}", identity.serialized_file, identity.path_id)
}

/// Import every movement definition/slot in the selected official surface scope.
/// Related injury effects remain inventory evidence, rather than ordinary steps.
pub fn import_bank(
    installation: &Path,
    scratch: &Path,
    output: &Path,
    source_version: &str,
) -> Result<BankImportSummary, String> {
    if output
        .file_name()
        .and_then(|name| name.to_str())
        .is_none_or(|name| name.ends_with(['.', ' ']) || name.contains(':'))
    {
        return Err("Audio output filename is ambiguous".into());
    }
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    let output = source_io::checked_output(&root, output)?;
    if source_io::within(&scratch, &root) {
        return Err("Audio scratch must be outside the original installation".into());
    }
    let scope_files = files(&root)?;
    let private = tempfile::Builder::new()
        .prefix("native-audio-bank-")
        .tempdir_in(&scratch)
        .map_err(|error| error.to_string())?;
    // Reuse the audited source graph and its strict reference/codec checks.
    // Metadata audit releases its reader before the decode pass opens another.
    let report = inventory(
        &root,
        &scratch,
        &private.path().join("inventory.json"),
        source_version,
        false,
    )?;
    if !report.blockers.is_empty() {
        return Err(format!(
            "Source audio inventory has {} blockers: {}",
            report.blockers.len(),
            report.blockers[0]
        ));
    }
    let config_bytes = import_map::read_regular_file(&root, "Bundles/MasterBundle.dat", 65536)
        .map_err(|error| error.to_string())?;
    let (bundle_name, prefix) = configuration(&config_bytes)?;
    let config_source = report
        .sources
        .iter()
        .find(|source| source.path == "Bundles/MasterBundle.dat")
        .ok_or("Audited master bundle configuration is missing")?;
    if format!("{:x}", Sha256::digest(&config_bytes)) != config_source.sha256 {
        return Err("Audio configuration changed after inventory".into());
    }
    let mut definition_indices = BTreeMap::new();
    let mut targets = BTreeSet::new();
    for (index, definition) in report.definitions.iter().enumerate() {
        let index = u16::try_from(index).map_err(|_| "Too many audio definitions")?;
        if definition_indices
            .insert(definition.requested_path.clone(), index)
            .is_some()
        {
            return Err("Duplicate source audio definition path".into());
        }
        for link in &definition.clips {
            if let Some(error) = &link.diagnostic {
                return Err(error.clone());
            }
            if let Some(target) = &link.target {
                targets.insert(object_id(target));
            }
        }
    }
    if targets.is_empty() || targets.len() > MAX_CLIPS {
        return Err(
            "Movement audio needs 1..512 unique clips; no slot truncation is permitted".into(),
        );
    }
    let selected: Vec<_> = report
        .clips
        .iter()
        .filter(|clip| targets.contains(&object_id(&clip.identity)))
        .collect();
    if selected.len() != targets.len() {
        return Err("A source definition refers to an uninventoried clip".into());
    }
    let mut expected_bytes = 0u64;
    for clip in &selected {
        if clip.status != "metadata_verified" {
            return Err(format!(
                "Clip is not verified: {}",
                object_id(&clip.identity)
            ));
        }
        let encoded = clip
            .encoded
            .as_ref()
            .ok_or("Missing encoded audio metadata")?;
        expected_bytes = encoded
            .frames
            .checked_mul(u64::from(encoded.channels))
            .and_then(|samples| samples.checked_mul(4))
            .and_then(|bytes| expected_bytes.checked_add(bytes))
            .ok_or("PCM bank estimate overflow")?;
        if expected_bytes > MAX_PCM_BYTES as u64 {
            return Err(
                "Complete source movement bank exceeds 32MiB; no clips were omitted".into(),
            );
        }
    }
    let mut samples = Vec::new();
    samples
        .try_reserve_exact(usize::try_from(expected_bytes / 4).map_err(|_| "PCM size overflow")?)
        .map_err(|error| error.to_string())?;
    let reader = BundleReader::open(
        &source_io::checked_input(&root, &report.container.path)?,
        &scratch,
    )?;
    let mut clips = Vec::new();
    let mut clip_indices = BTreeMap::new();
    let mut hashed_payload = 0u64;
    for audited in selected {
        let (metadata, payload) =
            reader.movement_audio_clip(&audited.identity, MAX_PAYLOAD_BYTES - hashed_payload)?;
        hashed_payload += metadata.resource_bytes;
        let source = audited
            .metadata
            .as_ref()
            .ok_or("Missing audited AudioClip metadata")?;
        // The reader's identity carries audited object metadata. The complete
        // container fingerprint below verifies those bytes again; this fresh
        // read independently checks the encoded payload range.
        if metadata.payload_sha256 != source.payload_sha256 {
            return Err("Source clip changed between inventory and decode".into());
        }
        let (audit, pcm) = decode::decode(
            &payload,
            Some(metadata.bits_per_sample),
            metadata.sample_rate,
            metadata.channels,
            metadata.duration_seconds,
        )?;
        let next_samples = samples
            .len()
            .checked_add(pcm.samples.len())
            .ok_or("PCM size overflow")?;
        if next_samples > MAX_PCM_BYTES / 4 {
            return Err("Decoded movement bank exceeds 32MiB; no clips were omitted".into());
        }
        let mut hash = Sha256::new();
        for sample in &pcm.samples {
            hash.update(sample.to_le_bytes());
        }
        let id = object_id(&audited.identity);
        clip_indices.insert(
            id.clone(),
            u16::try_from(clips.len()).map_err(|_| "Clip index overflow")?,
        );
        clips.push(ClipRecord {
            id,
            sample_rate: pcm.sample_rate,
            channels: pcm.channels,
            frames: audit.frames,
            pcm_offset: (samples.len() as u64) * 4,
            pcm_sha256: format!("{:x}", hash.finalize()),
            source_pcm_sha256: audit.pcm_sha256,
            encoded_sha256: metadata.payload_sha256,
            source_object_sha256: metadata.source.object_sha256,
        });
        samples.extend_from_slice(&pcm.samples);
    }
    let definitions = report
        .definitions
        .iter()
        .map(|definition| {
            Ok(DefinitionRecord {
                id: object_id(&definition.source),
                volume: definition.volume_multiplier as f32,
                min_pitch: definition.min_pitch as f32,
                max_pitch: definition.max_pitch as f32,
                clips: definition
                    .clips
                    .iter()
                    .map(|link| {
                        link.target
                            .as_ref()
                            .map(|identity| {
                                clip_indices
                                    .get(&object_id(identity))
                                    .copied()
                                    .ok_or("Missing decoded clip")
                            })
                            .transpose()
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let surfaces = report
        .surfaces
        .iter()
        .map(|surface| {
            let binding = |event: &str| -> Result<BankBinding, String> {
                let found = report
                    .bindings
                    .iter()
                    .find(|binding| binding.surface_guid == surface.guid && binding.event == event)
                    .ok_or("Missing audited surface event")?;
                match found.status.as_str() {
                    "no_authored_definition" => Ok(BankBinding {
                        status: BindingStatus::Absent,
                        definition: None,
                    }),
                    "authored_null_definition" => Ok(BankBinding {
                        status: BindingStatus::DeclaredNull,
                        definition: None,
                    }),
                    "authored_reference" => {
                        let reference =
                            found.reference.as_ref().ok_or("Missing audio reference")?;
                        if reference.declared_null
                            || !reference.bundle.eq_ignore_ascii_case(&bundle_name)
                        {
                            return Err("Unsupported or null resolved audio reference".into());
                        }
                        let path = format!("{prefix}/{}", reference.asset_path);
                        let index = *definition_indices
                            .get(&path)
                            .ok_or("Missing decoded audio definition")?;
                        Ok(BankBinding {
                            status: BindingStatus::Resolved,
                            definition: Some(index),
                        })
                    }
                    _ => Err("Blocked source binding cannot be published for playback".into()),
                }
            };
            Ok(SurfaceRecord {
                guid: surface.guid.clone(),
                unity_names: surface.unity_names.clone(),
                walk: binding("FootstepWalk")?,
                run: binding("FootstepRun")?,
                land: binding("BipedLand")?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    for source in &report.sources {
        let after = source_io::fingerprint(&root, &source.path, MAX_SOURCE_BYTES)?;
        if after.sha256 != source.sha256 || after.bytes != source.bytes {
            return Err(format!("Source changed during PCM import: {}", source.path));
        }
    }
    if files(&root)? != scope_files {
        return Err("Source surface list changed during PCM import".into());
    }
    let summary = BankImportSummary {
        surfaces: surfaces.len(),
        definitions: definitions.len(),
        clips: clips.len(),
        pcm_bytes: samples.len() * 4,
        sources_verified_unchanged: true,
    };
    let bank = AudioBank::new(
        BankMetadata {
            schema: 1,
            sdk_revision: report.sdk_revision.into(),
            source_version: report.source_version,
            rights_status: "local-import-only".into(),
            sources: report.sources,
            clips,
            definitions,
            surfaces,
        },
        samples,
    )?;
    bank.save_new(&output)?;
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_source_output_existing_output_and_source_scratch_before_import() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("source");
        let scratch = temp.path().join("scratch");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&scratch).unwrap();
        let existing = temp.path().join("keep.bank");
        fs::write(&existing, b"keep").unwrap();
        assert!(import_bank(&root, &scratch, &existing, "synthetic").is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");
        assert!(import_bank(&root, &scratch, &root.join("new.bank"), "synthetic").is_err());
        assert!(import_bank(&root, &root, &temp.path().join("new.bank"), "synthetic").is_err());
    }
}
