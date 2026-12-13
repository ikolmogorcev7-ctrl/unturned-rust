//! One-shot CPU diagnostic using an already exported native character cache.
mod bridge;
pub(crate) use bridge::{CaptureMesh, SwingSpec};
#[cfg(test)]
mod tests;

use native_assets::cache::character::{self, PositionOnlyCharacterCache};
use serde::Serialize;
use std::{
    fs::File,
    io::{self, Cursor, Read, Write},
    path::Path,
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

fn read_cache(
    mut reader: impl Read,
    len: u64,
    expected: Option<[u8; 32]>,
) -> Result<PositionOnlyCharacterCache, String> {
    if !(HEADER_BYTES..=character::MAX_FILE_BYTES as u64).contains(&len) {
        return Err("Character cache file length outside supported bounds".into());
    }
    let len = usize::try_from(len).map_err(|_| "Character cache length is not representable")?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(len)
        .map_err(|_| "Unable to reserve cache input")?;
    if bytes.capacity() > character::MAX_FILE_BYTES {
        return Err("Character cache input capacity exceeds the file budget".into());
    }
    bytes.resize(len, 0);
    reader
        .read_exact(&mut bytes)
        .map_err(|e| format!("Reading character cache: {e}"))?;
    match reader.read_exact(&mut [0]) {
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {}
        Err(e) => return Err(format!("Checking character cache length: {e}")),
        Ok(()) => return Err("Character cache grew during read".into()),
    }
    character::from_bytes(&bytes, expected)
}

fn load(path: &Path, expected: Option<[u8; 32]>) -> Result<PositionOnlyCharacterCache, String> {
    // Reject ordinary special paths (including FIFOs) before a blocking open;
    // use the actual opened handle for the type and length used by the reader.
    if !path
        .metadata()
        .map_err(|e| format!("Inspecting character cache: {e}"))?
        .is_file()
    {
        return Err("Character cache must be a regular file".into());
    }
    let file = File::open(path).map_err(|e| format!("Opening character cache: {e}"))?;
    let metadata = file
        .metadata()
        .map_err(|e| format!("Inspecting open character cache: {e}"))?;
    if !metadata.is_file() {
        return Err("Character cache must be a regular file".into());
    }
    read_cache(file, metadata.len(), expected)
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
    output: impl Write,
) -> Result<(), String> {
    let cache = load(path, expected)?;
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

pub(crate) fn prepare_world(
    path: &Path,
    root: u16,
    expected_generation: [u8; 32],
    skin_ordinal: usize,
    swing: Option<SwingSpec>,
) -> Result<CaptureMesh, String> {
    let cache = load(path, Some(expected_generation))?;
    bridge::select_for_world(&cache, root, skin_ordinal, swing)
}
