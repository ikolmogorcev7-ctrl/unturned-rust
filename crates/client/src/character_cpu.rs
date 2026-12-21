//! CPU pose preparation shared by live characters and offline diagnostics.
mod bridge;
pub(crate) mod uv_input;
pub(crate) use bridge::{CaptureMesh, SwingSpec};
#[cfg(test)]
mod tests;

use native_assets::cache::character::{self, PositionOnlyCharacterCache};
use serde::Serialize;
use std::{
    fs::File,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

const HEADER_BYTES: u64 = 48;
const MAX_REPORT_BYTES: usize = 8192;

#[derive(Debug, Clone, Copy)]
pub(crate) struct FrameNodes {
    nodes: [u16; 2],
    len: usize,
}

impl FromStr for FrameNodes {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        const INVALID: &str = "expected one or two comma-separated node indices in 0..255";
        if value.len() > 7 {
            return Err(INVALID);
        }
        let mut frames = FrameNodes {
            nodes: [0; 2],
            len: 0,
        };
        for token in value.split(',') {
            if token.is_empty()
                || (token.len() > 1 && token.starts_with('0'))
                || !token.bytes().all(|b| b.is_ascii_digit())
            {
                return Err(INVALID);
            }
            let slot = frames.nodes.get_mut(frames.len).ok_or(INVALID)?;
            *slot = u16::from(token.parse::<u8>().map_err(|_| INVALID)?);
            frames.len += 1;
        }
        Ok(frames)
    }
}

pub(crate) fn parse_generation(value: &str) -> Result<[u8; 32], &'static str> {
    const INVALID: &str = "expected exactly 64 lowercase hexadecimal digits";
    let pairs = value.as_bytes();
    if pairs.len() != 64 {
        return Err(INVALID);
    }
    let digit = |byte| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(INVALID),
    };
    let mut generation = [0; 32];
    for (out, &[high, low]) in generation.iter_mut().zip(pairs.as_chunks::<2>().0) {
        *out = digit(high)? << 4 | digit(low)?;
    }
    Ok(generation)
}

fn read_bounded(
    mut reader: impl Read,
    len: u64,
    min: u64,
    max: usize,
    kind: &str,
) -> Result<Vec<u8>, String> {
    if !(min..=max as u64).contains(&len) {
        return Err(format!(
            "Character {kind} file length outside supported bounds"
        ));
    }
    let len = usize::try_from(len)
        .map_err(|_| format!("Character {kind} length is not representable"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| format!("Unable to reserve {kind} input"))?;
    if bytes.capacity() > max {
        return Err(format!(
            "Character {kind} input capacity exceeds the file budget"
        ));
    }
    bytes.resize(len, 0);
    reader
        .read_exact(&mut bytes)
        .map_err(|e| format!("Reading character {kind}: {e}"))?;
    match reader.read_exact(&mut [0]) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {}
        Err(e) => return Err(format!("Checking character {kind} length: {e}")),
        Ok(()) => return Err(format!("Character {kind} grew during read")),
    }
    Ok(bytes)
}

fn read_cache(
    reader: impl Read,
    len: u64,
    expected: Option<[u8; 32]>,
) -> Result<PositionOnlyCharacterCache, String> {
    let bytes = read_bounded(
        reader,
        len,
        HEADER_BYTES,
        character::MAX_FILE_BYTES,
        "cache",
    )?;
    character::from_bytes(&bytes, expected)
}

pub(crate) fn open_regular(path: &Path, kind: &str) -> Result<(File, u64), String> {
    // Reject ordinary special paths (including FIFOs) before a blocking open;
    // use the actual opened handle for the type and length used by the reader.
    if !path
        .metadata()
        .map_err(|e| format!("Inspecting character {kind}: {e}"))?
        .is_file()
    {
        return Err(format!("Character {kind} must be a regular file"));
    }
    let file = File::open(path).map_err(|e| format!("Opening character {kind}: {e}"))?;
    let metadata = file
        .metadata()
        .map_err(|e| format!("Inspecting open character {kind}: {e}"))?;
    if !metadata.is_file() {
        return Err(format!("Character {kind} must be a regular file"));
    }
    Ok((file, metadata.len()))
}

pub(crate) fn load(
    path: &Path,
    expected: Option<[u8; 32]>,
) -> Result<PositionOnlyCharacterCache, String> {
    let (file, len) = open_regular(path, "cache")?;
    read_cache(file, len, expected)
}

pub(crate) fn hex(key: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for &byte in key {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    text
}

#[derive(Serialize)]
struct DiagnosticReport {
    schema: u32,
    mode: &'static str,
    evidence: Evidence,
    cache_generation: String,
    declared_rig_content: String,
    declared_graph: String,
    declared_geometry: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    uv_pair: Option<uv_input::UvReport>,
    #[serde(flatten)]
    native: bridge::NativeReport,
}

#[derive(Serialize)]
struct Evidence {
    cache_validated: bool,
    expected_key_matched: bool,
}

fn write_report(report: &impl Serialize, mut output: impl Write) -> io::Result<()> {
    let mut bytes = [0; MAX_REPORT_BYTES];
    let mut buffer = Cursor::new(bytes.as_mut_slice());
    serde_json::to_writer(&mut buffer, report)?;
    buffer.write_all(b"\n")?;
    let len = buffer.position() as usize;
    output.write_all(&bytes[..len])?;
    output.flush()
}

pub(crate) fn run(
    path: &Path,
    frames: FrameNodes,
    expected: Option<[u8; 32]>,
    uv_path: Option<&Path>,
    output: impl Write,
) -> Result<(), String> {
    let cache = load(path, expected)?;
    let uv_pair = uv_path
        .map(|path| uv_input::inspect(path, &cache, expected.ok_or("Missing UV generation")?))
        .transpose()?;
    let native = bridge::evaluate(&cache, &frames.nodes[..frames.len])?;
    let provenance = &cache.data().provenance;
    let report = DiagnosticReport {
        schema: 1,
        mode: "character_cpu",
        evidence: Evidence {
            cache_validated: true,
            expected_key_matched: expected.is_some(),
        },
        cache_generation: hex(cache.generation()),
        declared_rig_content: hex(&provenance.rig_content),
        declared_graph: hex(&provenance.graph),
        declared_geometry: hex(&provenance.geometry),
        uv_pair,
        native,
    };
    write_report(&report, output).map_err(|e| format!("Writing character CPU report: {e}"))
}

/// Evaluate the complete pinned cache before handing one mesh to a capture caller.
pub(crate) fn prepare_capture(
    path: &Path,
    frames: FrameNodes,
    expected_generation: [u8; 32],
    skin_ordinal: usize,
) -> Result<CaptureMesh, String> {
    let cache = load(path, Some(expected_generation))?;
    bridge::select_for_capture(&cache, &frames.nodes[..frames.len], skin_ordinal)
}

/// Hash and decode the same bounded input. Explicit legacy clips use their
/// internal generation only. Descriptor clips also pin the exact file bytes.
pub(crate) fn read_input(
    path: &Path,
    kind: &str,
    limit: usize,
    expected: Option<[u8; 32]>,
) -> Result<Vec<u8>, String> {
    let (file, len) = open_regular(path, kind)?;
    let bytes = read_bounded(file, len, 1, limit, kind)?;
    if expected.is_some_and(|key| native_assets::source::sha256(&bytes) != hex(&key)) {
        return Err(format!("Character {kind} SHA-256 mismatch"));
    }
    Ok(bytes)
}

pub(crate) struct ClipFile {
    pub path: PathBuf,
    pub sha256: Option<[u8; 32]>,
}

impl ClipFile {
    fn read(&self, role: &str) -> Result<Vec<u8>, String> {
        read_input(
            &self.path,
            if self.sha256.is_some() { role } else { "clip" },
            bridge::clip::MAX_BYTES,
            self.sha256,
        )
    }
}

// Optional ladder cycles append to the existing order. U3 SDK c8f74c43,
// PlayerAnimator.cs:936–938,994–996. See LICENSE.txt and THIRDPARTYNOTICES.txt.
const GROUND_ROLES: [&str; 9] = [
    "idle",
    "walk",
    "run",
    "crouch idle",
    "crouch move",
    "prone idle",
    "prone move",
    "climb idle",
    "climb move",
];

fn check_ground_count(count: usize) -> Result<(), String> {
    if count != 7 && count != GROUND_ROLES.len() {
        return Err("Expected seven ground cycles with an optional pair of climb cycles".into());
    }
    Ok(())
}

pub(crate) fn prepare_set(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    set: &crate::animation_set::AnimationSet,
) -> Result<CaptureMesh, String> {
    let bytes = set
        .clips
        .iter()
        .zip(set.controller.names())
        .map(|(f, name)| f.read(name))
        .collect::<Result<Vec<_>, _>>()?;
    let mut mesh = bridge::select_cycles(
        cache,
        root,
        skin_ordinal,
        &bytes,
        set.controller.initial_slot(),
    )?;
    if let Some(node) = set.lean_joint {
        mesh.bind_lean(node)?;
    }
    if let Some(joints) = set.look {
        mesh.bind_look(cache, joints)?;
    }
    Ok(mesh)
}

pub(crate) fn prepare_ground(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    clips: &[ClipFile],
) -> Result<CaptureMesh, String> {
    check_ground_count(clips.len())?;
    let bytes = clips
        .iter()
        .zip(GROUND_ROLES)
        .map(|(clip, role)| clip.read(role))
        .collect::<Result<Vec<_>, _>>()?;
    bridge::select_for_ground(cache, root, skin_ordinal, &bytes)
}

pub(crate) fn prepare_world(
    cache: &PositionOnlyCharacterCache,
    root: u16,
    skin_ordinal: usize,
    swing: Option<SwingSpec>,
    clip: Option<&ClipFile>,
    walk: Option<&ClipFile>,
    run: Option<&ClipFile>,
) -> Result<CaptureMesh, String> {
    if let Some(idle) = clip {
        if swing.is_some() {
            return Err("Cannot combine joint clip and swing".into());
        }
        let bytes = idle.read("idle")?;
        let second = walk.map(|file| file.read("walk")).transpose()?;
        if let Some(run) = run {
            let walk_bytes = second.as_deref().ok_or("Run clip requires a walk clip")?;
            let run_bytes = run.read("run")?;
            return bridge::select_for_locomotion(
                cache,
                root,
                skin_ordinal,
                &bytes,
                walk_bytes,
                &run_bytes,
            );
        }
        return bridge::select_for_clip(cache, root, skin_ordinal, &bytes, second.as_deref());
    }
    if run.is_some() {
        return Err("Run clip requires idle and walk clips".into());
    }
    if walk.is_some() {
        return Err("Walk clip requires an idle clip".into());
    }
    bridge::select_for_world(cache, root, skin_ordinal, swing)
}
