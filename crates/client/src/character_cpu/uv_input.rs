//! Read the standalone UV stream only against an independently pinned position cache.
use super::{PositionOnlyCharacterCache, open_regular, read_bounded};
use native_assets::{surface_payload, uv_stream};
use serde::Serialize;
use std::path::Path;

// UVPAIR01: header, up to two mesh headers, 100000 pairs, trailer.
// Keep this gate ahead of reading and allocating an untrusted file.
const FILE_LIMIT: usize = 44 + 2 * 8 + 100_000 * 8 + 32;

#[derive(Serialize)]
pub(super) struct UvReport {
    vertex_counts: Vec<usize>,
    logical_bytes: usize,
}

fn read_uv(path: &Path) -> Result<Vec<u8>, String> {
    let (file, len) = open_regular(path, "UV")?;
    read_bounded(file, len, 44 + 8 + 32, FILE_LIMIT, "UV")
}

/// Decode and hash the same immutable bytes. The callback can retain an owned
/// upload payload but never a reference into either temporary input file.
pub(crate) fn with_surface<T>(
    cache: &PositionOnlyCharacterCache,
    uv: &Path,
    colour: &Path,
    expected_colour: [u8; 32],
    consume: impl FnOnce(&native_assets::character_surface::CharacterSurface<'_>) -> Result<T, String>,
) -> Result<T, String> {
    let bytes = read_uv(uv)?;
    let decoded = uv_stream::decode(&bytes, cache, *cache.generation())
        .map_err(|e| format!("Character UV: {e}"))?;
    let uv_key = surface_payload::uv_sha256(&bytes);
    drop(bytes);
    let (file, len) = open_regular(colour, "colour")?;
    let pixels = read_bounded(
        file,
        len,
        76 + 44 + 4,
        surface_payload::MAX_PAYLOAD_BYTES,
        "colour",
    )?;
    let payload = surface_payload::decode(&pixels, &decoded, expected_colour, uv_key)
        .map_err(|e| format!("Character colour: {e}"))?;
    let surface = payload
        .validate()
        .map_err(|e| format!("Character surface: {e}"))?;
    consume(&surface)
}

pub(super) fn inspect(
    path: &Path,
    cache: &PositionOnlyCharacterCache,
    expected: [u8; 32],
) -> Result<UvReport, String> {
    let bytes = read_uv(path)?;
    let decoded =
        uv_stream::decode(&bytes, cache, expected).map_err(|e| format!("Character UV: {e}"))?;
    drop(bytes);
    let mut vertex_counts = Vec::new();
    vertex_counts
        .try_reserve_exact(decoded.skin_count())
        .map_err(|_| "Cannot reserve UV mesh counts")?;
    let mut logical_bytes = 0;
    for ordinal in 0..decoded.skin_count() {
        let skin = decoded.skin(ordinal).ok_or("Missing decoded UV mesh")?;
        vertex_counts.push(skin.uv.len());
        logical_bytes += std::mem::size_of_val(skin.uv);
    }
    Ok(UvReport {
        vertex_counts,
        logical_bytes,
    })
}
