//! Read-only AudioClip/OneShot source graph. Resource lookup never opens a path.
mod effects;
use super::*;
use crate::audio_inventory::definitions::safe_path;
pub(crate) use effects::EffectAudio;
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, Serialize)]
pub struct Identity {
    pub serialized_file: String,
    pub path_id: String,
    pub class_id: i32,
    pub object_bytes: u64,
    pub object_sha256: String,
}
#[derive(Debug, Serialize)]
pub struct ClipLink {
    pub ordinal: usize,
    pub file_id: i32,
    pub path_id: String,
    pub target: Option<Identity>,
    pub status: &'static str,
    pub diagnostic: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Definition {
    pub requested_path: String,
    pub source: Identity,
    pub script: Identity,
    pub volume_multiplier: f64,
    pub min_pitch: f64,
    pub max_pitch: f64,
    pub selection_outcome: &'static str,
    pub clips: Vec<ClipLink>,
}
#[derive(Debug, Serialize)]
pub struct Clip {
    pub source: Identity,
    pub name: String,
    pub load_type: i64,
    pub load_type_name: Option<&'static str>,
    /// External resource storage does not imply runtime Streaming load type.
    pub streaming_declared: Option<bool>,
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub duration_seconds: f64,
    pub subsound_index: i64,
    pub preload_audio: bool,
    pub load_in_background: bool,
    pub legacy_3d: bool,
    pub compression_format_raw: i64,
    pub resource_source: String,
    pub resource_resolved: String,
    pub resource_offset: u64,
    pub resource_bytes: u64,
    pub payload_sha256: String,
}
pub(crate) fn hash_region(region: &Region) -> ImportResult<String> {
    let mut hash = Sha256::new();
    let mut cursor = region.cursor();
    let mut buffer = [0; 65536];
    loop {
        let n = cursor.read(&mut buffer).map_err(text_error)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn unique<'a>(tree: &'a TypeValue, name: &str) -> ImportResult<&'a TypeValue> {
    let TypeValue::Object(fields) = tree else {
        return Err("Expected audio metadata object".into());
    };
    let mut matches = fields.iter().filter(|field| field.name == name);
    let value = &matches
        .next()
        .ok_or_else(|| format!("Missing audio field {name}"))?
        .value;
    if matches.next().is_some() {
        return Err(format!("Duplicate audio field {name}"));
    }
    Ok(value)
}
fn integer(tree: &TypeValue, name: &str) -> ImportResult<i64> {
    integer_value(unique(tree, name)?).ok_or_else(|| format!("Invalid integer audio field {name}"))
}
fn audio_pointer(value: &TypeValue) -> ImportResult<ObjectReference> {
    Ok(ObjectReference {
        file_id: i32::try_from(integer(value, "m_FileID")?).map_err(text_error)?,
        path_id: integer(value, "m_PathID")?,
    })
}
fn unsigned(tree: &TypeValue, name: &str) -> ImportResult<u64> {
    match unique(tree, name)? {
        TypeValue::Unsigned(value) => Ok(*value),
        TypeValue::Signed(value) => u64::try_from(*value).map_err(text_error),
        _ => Err(format!("Invalid unsigned audio field {name}")),
    }
}
fn float(tree: &TypeValue, name: &str) -> ImportResult<f64> {
    let value = unique(tree, name)?
        .as_f64()
        .ok_or_else(|| format!("Invalid float audio field {name}"))?;
    if !value.is_finite() {
        return Err(format!("Non-finite audio field {name}"));
    }
    Ok(value)
}
fn text(tree: &TypeValue, name: &str) -> ImportResult<String> {
    match unique(tree, name)? {
        TypeValue::String(value) if value.len() <= 1024 => Ok(value.clone()),
        _ => Err(format!("Invalid/oversized audio field {name}")),
    }
}
fn boolean(tree: &TypeValue, name: &str) -> ImportResult<bool> {
    match unique(tree, name)? {
        TypeValue::Boolean(value) => Ok(*value),
        _ => Err(format!("Invalid bool audio field {name}")),
    }
}
// Unity2022.3 AudioClipLoadType: UnityCsReference Modules/Audio/Public/
// ScriptBindings/Audio.bindings.cs. Unknown raw values stay explicitly unmapped.
fn load_type_name(value: i64) -> Option<&'static str> {
    match value {
        0 => Some("DecompressOnLoad"),
        1 => Some("CompressedInMemory"),
        2 => Some("Streaming"),
        _ => None,
    }
}
/// Accept exact logical archive path, then one unambiguous archive basename.
/// Reject traversal before considering aliases; no filesystem lookup occurs.
fn resource_name(value: &str) -> ImportResult<&str> {
    let path = value.strip_prefix("archive:/").unwrap_or(value);
    safe_path(path)?;
    Ok(path)
}
fn resource_index(resources: &[LoadedResource], requested: &str) -> ImportResult<usize> {
    logical_index(
        resources.iter().map(|resource| resource.path.as_str()),
        requested,
    )
}
fn logical_index<'a>(paths: impl Iterator<Item = &'a str>, requested: &str) -> ImportResult<usize> {
    let requested = resource_name(requested)?;
    let mut exact = Vec::new();
    let mut aliases = Vec::new();
    for (i, path) in paths.enumerate() {
        let candidate = resource_name(path)?;
        if candidate.eq_ignore_ascii_case(requested) {
            exact.push(i);
        }
        if candidate
            .rsplit('/')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(requested.rsplit('/').next().unwrap_or(""))
        {
            aliases.push(i);
        }
    }
    let candidates = if exact.is_empty() { aliases } else { exact };
    match candidates.as_slice() {
        [index] => Ok(*index),
        [] => Err(format!("Missing internal audio resource {requested}")),
        _ => Err(format!("Ambiguous internal audio resource {requested}")),
    }
}
impl BundleReader {
    fn audio_reference(&self, source_file: usize, ptr: ObjectReference) -> ImportResult<Key> {
        if ptr.is_null() {
            return Err("Explicit null audio object reference".into());
        }
        let fi = if ptr.file_id == 0 {
            source_file
        } else {
            let external_index = usize::try_from(
                ptr.file_id
                    .checked_sub(1)
                    .ok_or("Invalid external file ID")?,
            )
            .map_err(text_error)?;
            let source = self
                .collection
                .serialized_files()
                .get(source_file)
                .ok_or("Missing source serialized file")?;
            let external = source
                .file
                .externals
                .get(external_index)
                .ok_or("Missing external serialized file reference")?;
            logical_index(
                self.collection
                    .serialized_files()
                    .iter()
                    .map(|loaded| loaded.path.as_str()),
                &external.path,
            )?
        };
        let key = (fi, ptr.path_id);
        self.locate(key)?;
        Ok(key)
    }
    fn audio_identity(&self, key: Key) -> ImportResult<Identity> {
        let (fi, oi) = self.locate(key)?;
        let loaded = &self.collection.serialized_files()[fi];
        let object = &loaded.file.objects[oi];
        if object.byte_size > 64 * 1024 {
            return Err("Audio object exceeds64KiB metadata budget".into());
        }
        Ok(Identity {
            serialized_file: loaded.path.clone(),
            path_id: object.path_id.to_string(),
            class_id: object.class_id,
            object_bytes: object.byte_size,
            object_sha256: hash_region(&loaded.file.object_region(oi).map_err(text_error)?)?,
        })
    }
    fn audio_tree(&self, key: Key) -> ImportResult<TypeValue> {
        let (fi, oi) = self.locate(key)?;
        let file = &self.collection.serialized_files()[fi].file;
        if file.objects[oi].byte_size > 64 * 1024 {
            return Err("Audio object exceeds64KiB metadata budget".into());
        }
        file.read_type_tree_value_with_limits(
            oi,
            TypeTreeReadLimits {
                maximum_depth: 16,
                maximum_values: 4096,
                maximum_array_elements: 128,
                maximum_string_bytes: 1024,
                maximum_byte_array_bytes: 4096,
                maximum_typeless_bytes: 4096,
                maximum_materialized_bytes: 256 * 1024,
            },
        )
        .map_err(text_error)
    }
    pub(crate) fn movement_audio_definition(&self, path: &str) -> ImportResult<Definition> {
        safe_path(path)?;
        let key = self.container(path, 114)?;
        let source = self.audio_identity(key)?;
        let tree = self.audio_tree(key)?;
        let script_pointer = audio_pointer(unique(&tree, "m_Script")?)?;
        let script_key = self.audio_reference(key.0, script_pointer)?;
        let script = self.audio_identity(script_key)?;
        if script.class_id != 115 {
            return Err("Audio definition script is not MonoScript".into());
        }
        let script_tree = self.audio_tree(script_key)?;
        if text(&script_tree, "m_ClassName")? != "OneShotAudioDefinition"
            || text(&script_tree, "m_Namespace")? != "SDG.Unturned"
        {
            return Err(
                "Requested movement definition is not pinned OneShotAudioDefinition".into(),
            );
        }
        let TypeValue::Array(values) = unique(&tree, "clips")? else {
            return Err("Audio clips must be an array".into());
        };
        if values.len() > 128 {
            return Err("Audio definition exceeds128 clip entries".into());
        }
        let mut clips = Vec::new();
        for (ordinal, value) in values.iter().enumerate() {
            let ptr = audio_pointer(value)?;
            let resolved = if ptr.is_null() {
                Err("Explicit null AudioClip reference".into())
            } else {
                self.audio_reference(key.0, ptr)
                    .and_then(|target| self.audio_identity(target))
            };
            let (target, diagnostic) = match resolved {
                Ok(identity) if identity.class_id == 83 => (Some(identity), None),
                Ok(_) => (
                    None,
                    Some("Reference does not identify AudioClip class83".into()),
                ),
                Err(error) => (None, Some(error)),
            };
            clips.push(ClipLink {
                ordinal,
                file_id: ptr.file_id,
                path_id: ptr.path_id.to_string(),
                target,
                status: if ptr.is_null() {
                    "authored_null"
                } else if diagnostic.is_some() {
                    "unresolved"
                } else {
                    "resolved"
                },
                diagnostic: if ptr.is_null() { None } else { diagnostic },
            });
        }
        Ok(Definition {
            requested_path: path.into(),
            source,
            script,
            volume_multiplier: float(&tree, "volumeMultiplier")?,
            min_pitch: float(&tree, "minPitch")?,
            max_pitch: float(&tree, "maxPitch")?,
            selection_outcome: if clips.is_empty() {
                "no_authored_clips_returns_null"
            } else {
                "authored_clip_slots"
            },
            clips,
        })
    }
    pub(crate) fn movement_audio_clip(
        &self,
        identity: &Identity,
        remaining_payload_bytes: u64,
    ) -> ImportResult<(Clip, Region)> {
        let mut files = self
            .collection
            .serialized_files()
            .iter()
            .enumerate()
            .filter(|(_, file)| file.path == identity.serialized_file);
        let fi = files.next().ok_or("Audio serialized file absent")?.0;
        if files.next().is_some() {
            return Err("Duplicate logical serialized audio file".into());
        }
        let key = (fi, identity.path_id.parse::<i64>().map_err(text_error)?);
        let tree = self.audio_tree(key)?;
        if identity.class_id != 83 {
            return Err("Expected AudioClip class83".into());
        }
        let rate = u32::try_from(integer(&tree, "m_Frequency")?).map_err(text_error)?;
        let channels = u16::try_from(integer(&tree, "m_Channels")?).map_err(text_error)?;
        let duration = float(&tree, "m_Length")?;
        let load_type = integer(&tree, "m_LoadType")?;
        if !(8000..=96000).contains(&rate)
            || !(1..=2).contains(&channels)
            || duration <= 0.
            || duration > 10.
        {
            return Err(format!(
                "AudioClip metadata outside movement scope: rate={rate},channels={channels},duration={duration}; limits rate8000..96000/channels1..2/duration0..10s"
            ));
        }
        let resource = unique(&tree, "m_Resource")?;
        let resource_source = text(resource, "m_Source")?;
        let offset = unsigned(resource, "m_Offset")?;
        let length = unsigned(resource, "m_Size")?;
        if length == 0 || length > 4 * 1024 * 1024 || length > remaining_payload_bytes {
            return Err(format!(
                "Audio payload length={length},remaining_aggregate={remaining_payload_bytes}; limits1..4MiB per-clip /64MiB aggregate"
            ));
        }
        let index = resource_index(self.collection.resources(), &resource_source)?;
        let loaded = &self.collection.resources()[index];
        offset
            .checked_add(length)
            .filter(|end| *end <= loaded.region.len())
            .ok_or("Audio resource offset/length is outside container")?;
        let payload = loaded
            .region
            .subregion(offset, length)
            .map_err(text_error)?;
        Ok((
            Clip {
                source: identity.clone(),
                name: text(&tree, "m_Name")?,
                load_type,
                load_type_name: load_type_name(load_type),
                streaming_declared: match load_type {
                    0 | 1 => Some(false),
                    2 => Some(true),
                    _ => None,
                },
                channels,
                sample_rate: rate,
                bits_per_sample: u16::try_from(integer(&tree, "m_BitsPerSample")?)
                    .map_err(text_error)?,
                duration_seconds: duration,
                subsound_index: integer(&tree, "m_SubsoundIndex")?,
                preload_audio: boolean(&tree, "m_PreloadAudioData")?,
                load_in_background: boolean(&tree, "m_LoadInBackground")?,
                legacy_3d: boolean(&tree, "m_Legacy3D")?,
                compression_format_raw: integer(&tree, "m_CompressionFormat")?,
                resource_source,
                resource_resolved: loaded.path.clone(),
                resource_offset: offset,
                resource_bytes: length,
                payload_sha256: hash_region(&payload)?,
            },
            payload,
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn resource(path: &str) -> LoadedResource {
        LoadedResource {
            path: path.into(),
            region: Region::from_bytes(vec![0; 16]),
        }
    }
    #[test]
    fn resource_lookup_rejects_traversal_missing_duplicates_and_basename_ambiguity() {
        let resources = [resource("a/clip.resource"), resource("b/clip.resource")];
        assert_eq!(
            resource_index(&resources, "archive:/b/clip.resource").unwrap(),
            1
        );
        for path in [
            "../clip.resource",
            "archive:/a/../clip.resource",
            "C:/clip.resource",
            "a\\clip.resource",
            "missing.resource",
            "clip.resource",
        ] {
            assert!(resource_index(&resources, path).is_err());
        }
        assert!(
            resource_index(
                &[resource("clip.resource"), resource("CLIP.RESOURCE")],
                "clip.resource"
            )
            .is_err()
        );
    }
    #[test]
    fn region_ranges_cannot_wrap_or_escape_payload() {
        let region = Region::from_bytes(vec![0; 16]);
        assert!(region.subregion(u64::MAX, 8).is_err());
        assert!(region.subregion(8, 9).is_err());
        assert_eq!(
            hash_region(&region).unwrap(),
            hash_region(&region.subregion(0, 16).unwrap()).unwrap()
        );
    }
    #[test]
    fn external_serialized_references_never_pick_first_basename_match() {
        let files = ["first/CAB-shared", "second/CAB-shared"];
        assert!(logical_index(files.into_iter(), "CAB-shared").is_err());
        assert_eq!(
            logical_index(files.into_iter(), "archive:/second/CAB-shared").unwrap(),
            1
        );
        assert!(logical_index(files.into_iter(), "archive:/../CAB-shared").is_err());
        assert!(logical_index(files.into_iter(), "CAB-absent").is_err());
    }
    #[test]
    fn clip_pointers_preserve_full_i64_and_refuse_duplicate_or_malformed_fields() {
        use unity_rs_core::type_tree::TypeField;
        let pointer = |fields: Vec<(&str, TypeValue)>| {
            TypeValue::Object(
                fields
                    .into_iter()
                    .map(|(name, value)| TypeField {
                        name: name.into(),
                        value,
                    })
                    .collect(),
            )
        };
        let valid = pointer(vec![
            ("m_FileID", TypeValue::Signed(0)),
            ("m_PathID", TypeValue::Signed(i64::MIN + 1)),
        ]);
        assert_eq!(audio_pointer(&valid).unwrap().path_id, i64::MIN + 1);
        let duplicate = pointer(vec![
            ("m_FileID", TypeValue::Signed(0)),
            ("m_PathID", TypeValue::Signed(1)),
            ("m_PathID", TypeValue::Signed(2)),
        ]);
        assert!(audio_pointer(&duplicate).is_err());
        assert!(audio_pointer(&pointer(vec![("m_FileID", TypeValue::Signed(0))])).is_err());
    }
    #[test]
    fn streaming_interpretation_is_explicit_and_unknown_values_are_not_guessed() {
        assert_eq!(load_type_name(0), Some("DecompressOnLoad"));
        assert_eq!(load_type_name(1), Some("CompressedInMemory"));
        assert_eq!(load_type_name(2), Some("Streaming"));
        assert_eq!(load_type_name(-1), None);
        assert_eq!(load_type_name(3), None);
    }
}
