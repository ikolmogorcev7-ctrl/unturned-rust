//! Prepare an authored surface outside the frame loop.
//! The caller supplies all paths and trusted keys. Cache source names are data only.

use clap::Parser;
use native_assets::{
    cache::character,
    character_surface::{CharacterSurface, SrgbTopLeftRgba8, TextureInput},
    surface_encoder,
    surface_layers::{self, ClothingLayer, ComposedTexture},
    surface_payload, uv_stream,
};
use serde::Serialize;
use std::{
    env, fs,
    io::{self, Read, Write},
    ops::RangeInclusive,
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

#[cfg(test)]
#[path = "compose_surface/tests.rs"]
mod tests;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const ATLAS_SIDE: u32 = 128;
const FACE_SIDE: usize = 16;
const FACE_ROW_BYTES: usize = FACE_SIDE * 4;
const FACE_BYTES: usize = FACE_SIDE * FACE_ROW_BYTES;

#[derive(Parser)]
#[command(about = "Compose an opaque SURFRG01 surface for an authored preview")]
struct Args {
    /// UPOSCHR1 positions.bin for one mesh, or two with --shared-atlas.
    #[arg(long)]
    positions: PathBuf,
    /// Confirm that both meshes use the same atlas. Requires exactly two meshes.
    #[arg(long)]
    shared_atlas: bool,
    /// Expected position generation, 64 lowercase hex digits.
    #[arg(long, value_parser = parse_key)]
    generation: [u8; 32],
    /// UVPAIR01 mesh.uv in the same vertex order.
    #[arg(long)]
    uv: PathBuf,
    /// Expected SHA-256 of mesh.uv including its trailer.
    #[arg(long, value_parser = parse_key)]
    uv_sha256: [u8; 32],
    #[arg(long)]
    width: u32,
    #[arg(long)]
    height: u32,
    /// Opaque raw RGBA8 sRGB, tightly packed top row first.
    #[arg(long)]
    base: PathBuf,
    /// Raw 16x16 RGBA8 sRGB, straight alpha, top row first. Requires a 128x128 base.
    /// Placed over the skin at (96, 0), under all clothing.
    #[arg(long)]
    face: Option<PathBuf>,
    /// Face input starts with the bottom row. Base and clothing remain top row first.
    #[arg(long, requires = "face")]
    face_bottom_up: bool,
    /// Same-size raw RGBA8 sRGB with straight alpha, last on top.
    /// Up to four layers without --face, or three with --face.
    #[arg(long = "layer")]
    layers: Vec<PathBuf>,
    /// Existing direct child of UNTURNED_AGENT_OUTPUTS, name only. Writes a new colour.rgba.
    #[arg(long)]
    output_dir: String,
}

#[derive(Debug, Serialize)]
struct Report {
    colour_sha256: String,
    image_sha256: String,
    width: u32,
    height: u32,
    layers: usize,
}

fn parse_key(value: &str) -> std::result::Result<[u8; 32], &'static str> {
    const INVALID: &str = "expected exactly 64 lowercase hexadecimal digits";
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(INVALID);
    }
    let mut key = [0; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[2 * i..2 * i + 2], 16).map_err(|_| INVALID)?;
    }
    Ok(key)
}

fn hex(key: [u8; 32]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in key {
        write!(out, "{byte:02x}").expect("writing to a String cannot fail");
    }
    out
}

struct Input {
    file: fs::File,
    len: usize,
}

impl Input {
    fn open(path: &Path, bounds: RangeInclusive<usize>) -> Result<Self> {
        // Avoid opening e.g. a FIFO, then bound the actual handle we will read.
        if !path.metadata()?.is_file() {
            return Err(format!("Expected a regular file: {}", path.display()).into());
        }
        let file = fs::File::open(path)?;
        let metadata = file.metadata()?;
        let len = usize::try_from(metadata.len())?;
        if !metadata.is_file() || !bounds.contains(&len) {
            return Err(format!(
                "Invalid length {len} for {}, expected {bounds:?}",
                path.display()
            )
            .into());
        }
        Ok(Self { file, len })
    }

    fn read(mut self) -> Result<Vec<u8>> {
        let mut bytes = zeroed(self.len)?;
        self.file.read_exact(&mut bytes)?;
        match self.file.read_exact(&mut [0]) {
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(bytes),
            Err(e) => Err(e.into()),
            Ok(()) => Err("File grew during read".into()),
        }
    }
}

fn zeroed(len: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len)?;
    if bytes.capacity() > len {
        return Err("File buffer exceeds its budget".into());
    }
    bytes.resize(len, 0);
    Ok(bytes)
}

fn expand_face(input: Input, bottom_up: bool) -> Result<Vec<u8>> {
    const STRIDE: usize = ATLAS_SIDE as usize * 4;
    // StandardClothes.shader: faceUV = uv * 8 - (6, 7).
    // Texel centres in a top-first atlas select tile (6, 0) in an 8x8 grid.
    let face = input.read()?;
    let mut overlay = zeroed(STRIDE * ATLAS_SIDE as usize)?;
    for (row, pixels) in face.as_chunks::<FACE_ROW_BYTES>().0.iter().enumerate() {
        let y = if bottom_up { FACE_SIDE - 1 - row } else { row };
        let start = y * STRIDE + 6 * FACE_ROW_BYTES;
        overlay[start..start + FACE_ROW_BYTES].copy_from_slice(pixels);
    }
    Ok(overlay)
}

// The raw source budget includes each layer once. SURFRG01 stores one full
// copy per mesh even when both inputs borrow the same composed pixels.
fn image_bytes(width: u32, height: u32, layers: usize, shared_atlas: bool) -> Result<usize> {
    const LIMIT: usize = 32 * 1024 * 1024;
    if layers > 4 || width == 0 || height == 0 {
        return Err("Expected nonzero dimensions and at most four layers".into());
    }
    let bytes = usize::try_from(width)?
        .checked_mul(usize::try_from(height)?)
        .and_then(|n| n.checked_mul(4))
        .ok_or("RGBA8 size overflow")?;
    if bytes > LIMIT / (layers + 1) {
        return Err("Combined RGBA8 inputs exceed 32 MiB".into());
    }
    if shared_atlas && bytes > LIMIT / 2 {
        return Err("Combined atlas records exceed 32 MiB".into());
    }
    Ok(bytes)
}

fn compose(args: &Args, len: usize) -> Result<ComposedTexture> {
    let base = Input::open(&args.base, len..=len)?;
    let face = args
        .face
        .as_deref()
        .map(|path| Input::open(path, FACE_BYTES..=FACE_BYTES))
        .transpose()?;
    let files = args
        .layers
        .iter()
        .map(|path| Input::open(path, len..=len))
        .collect::<Result<Vec<_>>>()?;
    // Even the last layer must have the right length before allocating pixel buffers.
    let face = face
        .map(|input| expand_face(input, args.face_bottom_up))
        .transpose()?;
    let pixels = base.read()?;
    let buffers = files
        .into_iter()
        .map(Input::read)
        .collect::<Result<Vec<_>>>()?;
    let (width, height) = (args.width, args.height);
    let base = SrgbTopLeftRgba8 {
        width,
        height,
        pixels: &pixels,
    };
    // Compose once so translucent clothing blends with the unrounded face result.
    let layers: Vec<_> = face
        .iter()
        .chain(&buffers)
        .map(|pixels| ClothingLayer {
            width,
            height,
            pixels,
        })
        .collect();
    Ok(surface_layers::compose(base, &layers)?)
}

fn output_directory(root: &Path, name: &str) -> Result<PathBuf> {
    if !root.is_absolute()
        || root.components().any(|c| c == Component::ParentDir)
        || name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(
            "Expected an absolute outputs root and a single directory name [A-Za-z0-9_-]+".into(),
        );
    }
    let dir = root.join(name);
    for path in dir.ancestors() {
        let metadata = path.symlink_metadata()?;
        if !metadata.is_dir() || metadata.is_symlink() {
            return Err("Output directories must not traverse links".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if metadata.file_attributes() & 0x400 != 0 {
                return Err("Output reparse points are not allowed".into());
            }
        }
    }
    let dir = dir.canonicalize()?;
    if dir.parent() != Some(root.canonicalize()?.as_path()) {
        return Err("Output directory escaped the outputs root".into());
    }
    Ok(dir)
}

fn run(args: &Args, outputs: &Path) -> Result<Report> {
    if args.face.is_some() && (args.width, args.height) != (ATLAS_SIDE, ATLAS_SIDE) {
        return Err("--face requires a 128x128 atlas".into());
    }
    let len = image_bytes(
        args.width,
        args.height,
        args.layers.len() + usize::from(args.face.is_some()),
        args.shared_atlas,
    )?;
    let positions = Input::open(&args.positions, 48..=character::MAX_FILE_BYTES)?;
    let cache = character::from_bytes(&positions.read()?, Some(args.generation))?;
    let skins = &cache.data().skins;
    match (args.shared_atlas, skins.len()) {
        (false, 1) | (true, 2) => {}
        (true, _) => return Err("--shared-atlas requires exactly two meshes".into()),
        (false, _) => return Err("Mesh pairs are unsupported without --shared-atlas".into()),
    }
    // UV_PAIR_STREAM_V1: header, trailer, and one length-delimited record per mesh.
    let uv_len = skins
        .iter()
        .try_fold(44_usize + 32, |size, skin| {
            size.checked_add(8)?
                .checked_add(skin.positions_bits.len().checked_mul(8)?)
        })
        .ok_or("UV file size overflow")?;
    let uv = Input::open(&args.uv, uv_len..=uv_len)?.read()?;
    if surface_payload::uv_sha256(&uv) != args.uv_sha256 {
        return Err("UV file SHA-256 mismatch".into());
    }
    let decoded = uv_stream::decode(&uv, &cache, args.generation)?;
    let texture = compose(args, len)?;
    let inputs: Vec<_> = skins
        .iter()
        .enumerate()
        .map(|(ordinal, skin)| TextureInput {
            ordinal,
            renderer: &skin.renderer,
            mesh: &skin.mesh,
            image: texture.image(),
            expected_sha256: texture.sha256(),
        })
        .collect();
    let surface = CharacterSurface::validate(&decoded, args.generation, &inputs)?;
    let encoded = surface_encoder::encode(&surface, &uv, &cache)?;
    let report = Report {
        colour_sha256: hex(encoded.sha256()),
        image_sha256: hex(texture.sha256()),
        width: args.width,
        height: args.height,
        layers: args.layers.len(),
    };

    // Publish only a complete file. Never follow or replace an existing destination.
    let dir = output_directory(outputs, &args.output_dir)?;
    let mut pending = NamedTempFile::new_in(&dir)?;
    pending.write_all(encoded.bytes())?;
    pending.as_file().sync_all()?;
    if output_directory(outputs, &args.output_dir)? != dir {
        return Err("Output directory changed".into());
    }
    pending.persist_noclobber(dir.join("colour.rgba"))?;
    Ok(report)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let outputs = env::var_os("UNTURNED_AGENT_OUTPUTS").ok_or("Missing UNTURNED_AGENT_OUTPUTS")?;
    let report = run(&args, Path::new(&outputs))?;
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
}
