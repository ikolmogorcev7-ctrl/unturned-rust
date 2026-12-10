//! Scene-bound cooked terrain materials, independent of collision and heightfield cells.
//!
//! The producer selects a source splat layer once per cell using its explicit
//! normal-runtime context. This format stores that result, including Pending,
//! rather than weights, defaults, or a guessed second-best layer. A validated
//! cache is immutable; successful sampling allocates nothing and performs no I/O.
//!
//! Coordinates repeat terrain_surfaces::TerrainSurfaces::sample's f32 arithmetic
//! (U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203), after reflecting native Z
//! exactly once. These 256x256 source splat cells are not native heightfield cells.
//! See LICENSE.txt and THIRDPARTYNOTICES.txt for the original SDK notices.

use super::{BindingWire, SceneBinding};
use crate::cache::SourceFile;
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};
use std::{collections::BTreeSet, fmt, io, marker::PhantomData};

pub const FORMAT: &str = "native-terrain-surfaces";
pub const SCHEMA: u32 = 1;
pub const MAX_JSON_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_TILES: usize = 64;
pub const MAX_PALETTE: usize = 128;
pub const RESOLUTION: usize = 256;
pub const CELL_COUNT: usize = RESOLUTION * RESOLUTION;
pub const MAX_DEPENDENCIES: usize = 4096;
pub const MAX_SOURCE_BYTES: u64 = 1024 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
const TILE_SIZE: f32 = 1024.;
const MAX_TEXT: usize = 1024;
type Result<T> = std::result::Result<T, String>;

/// No calendar, editor state, or holiday redirect is inferred while loading.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainContext {
    NormalRuntimeNoHoliday,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum TerrainMaterial {
    Resolved {
        name: String,
        material_guid: String,
        definition: SourceFile,
    },
    Pending {
        reason: String,
    },
}

impl PartialEq for TerrainMaterial {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Pending { reason: a }, Self::Pending { reason: b }) => a == b,
            (
                Self::Resolved {
                    name: an,
                    material_guid: ag,
                    definition: ad,
                },
                Self::Resolved {
                    name: bn,
                    material_guid: bg,
                    definition: bd,
                },
            ) => an == bn && ag == bg && same_source(ad, bd),
            _ => false,
        }
    }
}
impl Eq for TerrainMaterial {}

/// Row-major source X/Z cells, indexed as z * 256 + x. Values are palette indices.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TerrainTile {
    pub coord: [i32; 2],
    #[serde(deserialize_with = "bounded::<_, _, CELL_COUNT>")]
    pub cells: Vec<u8>,
}

#[derive(Clone, Copy, Debug)]
pub struct TerrainSample<'a> {
    pub tile: [i32; 2],
    pub cell: [usize; 2],
    /// Stable palette index for callers retaining a small token rather than a borrow.
    pub material_index: Option<usize>,
    /// None means the source tile is absent. A selected unknown material remains
    /// Some(Pending), so callers cannot confuse it with an absent tile.
    pub material: Option<&'a TerrainMaterial>,
}

/// Construct only through new/from_json. Borrowed getters cannot invalidate the
/// geometry binding, palette links, complete cell shapes, or dependency manifest.
#[derive(Clone, Debug, Serialize)]
pub struct TerrainSurfaces {
    format: &'static str,
    schema: u32,
    binding: SceneBinding,
    context: TerrainContext,
    palette: Vec<TerrainMaterial>,
    tiles: Vec<TerrainTile>,
    dependencies: Vec<SourceFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    format: String,
    schema: u32,
    binding: BindingWire,
    context: TerrainContext,
    #[serde(deserialize_with = "bounded::<_, _, MAX_PALETTE>")]
    palette: Vec<TerrainMaterial>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_TILES>")]
    tiles: Vec<TerrainTile>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_DEPENDENCIES>")]
    dependencies: Vec<SourceFile>,
}

impl TerrainSurfaces {
    pub fn new(
        mut binding: SceneBinding,
        context: TerrainContext,
        mut palette: Vec<TerrainMaterial>,
        mut tiles: Vec<TerrainTile>,
        mut dependencies: Vec<SourceFile>,
    ) -> Result<Self> {
        binding.validate()?;
        match context {
            TerrainContext::NormalRuntimeNoHoliday => (),
        }
        require(
            palette.len() <= MAX_PALETTE,
            "terrain palette exceeds 128 entries",
        )?;
        require(tiles.len() <= MAX_TILES, "terrain tile count exceeds 64")?;
        validate_dependencies(&dependencies)?;
        dependencies.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        for (index, material) in palette.iter().enumerate() {
            require(
                !palette[..index].contains(material),
                "duplicate terrain palette entry",
            )?;
            match material {
                TerrainMaterial::Pending { reason } => text(reason)?,
                TerrainMaterial::Resolved {
                    name,
                    material_guid,
                    definition,
                } => {
                    text(name)?;
                    hex(material_guid, 32)?;
                    require(
                        material_guid.bytes().any(|byte| byte != b'0'),
                        "resolved terrain material GUID must be nonzero",
                    )?;
                    validate_source(definition)?;
                    let dependency = dependencies
                        .binary_search_by(|source| source.path.cmp(&definition.path))
                        .ok()
                        .map(|index| &dependencies[index]);
                    require(
                        dependency.is_some_and(|source| same_source(source, definition)),
                        "terrain definition is absent from the exact dependency manifest",
                    )?;
                }
            }
        }

        tiles.sort_unstable_by_key(|tile| tile.coord);
        let mut used = [false; MAX_PALETTE];
        let mut previous_coord = None;
        for tile in &tiles {
            require(
                previous_coord != Some(tile.coord),
                "duplicate terrain tile coordinate",
            )?;
            previous_coord = Some(tile.coord);
            require(
                tile.cells.len() == CELL_COUNT,
                "terrain tile requires exactly 65536 cells",
            )?;
            for &index in &tile.cells {
                require(
                    usize::from(index) < palette.len(),
                    "terrain cell palette index out of bounds",
                )?;
                used[usize::from(index)] = true;
            }
        }
        require(
            used[..palette.len()].iter().all(|used| *used),
            "unused terrain palette entry",
        )?;

        // Discard caller-reserved excess capacity before retaining validated data.
        binding.map.shrink_to_fit();
        binding.sdk_revision.shrink_to_fit();
        binding.scene_sha256.shrink_to_fit();
        for source in &mut dependencies {
            compact_source(source);
        }
        dependencies.shrink_to_fit();
        for material in &mut palette {
            match material {
                TerrainMaterial::Pending { reason } => reason.shrink_to_fit(),
                TerrainMaterial::Resolved {
                    name,
                    material_guid,
                    definition,
                } => {
                    name.shrink_to_fit();
                    material_guid.shrink_to_fit();
                    compact_source(definition);
                }
            }
        }
        palette.shrink_to_fit();
        for tile in &mut tiles {
            tile.cells.shrink_to_fit();
        }
        tiles.shrink_to_fit();
        let cache = Self {
            format: FORMAT,
            schema: SCHEMA,
            binding,
            context,
            palette,
            tiles,
            dependencies,
        };
        serde_json::to_writer(BudgetWriter::default(), &cache).map_err(error_text)?;
        Ok(cache)
    }

    pub fn binding(&self) -> &SceneBinding {
        &self.binding
    }
    pub fn context(&self) -> TerrainContext {
        self.context
    }
    pub fn palette(&self) -> &[TerrainMaterial] {
        &self.palette
    }
    pub fn tiles(&self) -> &[TerrainTile] {
        &self.tiles
    }
    pub fn dependencies(&self) -> &[SourceFile] {
        &self.dependencies
    }

    pub fn validate_binding(&self, expected: &SceneBinding) -> Result<()> {
        require(
            self.binding == *expected,
            "terrain surfaces belong to different scene bytes",
        )
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        require(
            bytes.len() <= MAX_JSON_BYTES,
            "terrain surface JSON exceeds 32 MiB",
        )?;
        let wire: Wire = serde_json::from_slice(bytes).map_err(error_text)?;
        require(
            wire.format == FORMAT && wire.schema == SCHEMA,
            "unsupported terrain surface format/schema",
        )?;
        Self::new(
            wire.binding.try_into()?,
            wire.context,
            wire.palette,
            wire.tiles,
            wire.dependencies,
        )
    }

    pub fn to_json(&self) -> Result<Vec<u8>> {
        let mut writer = VecWriter(Vec::new());
        serde_json::to_writer(&mut writer, self).map_err(error_text)?;
        Ok(writer.0)
    }

    /// Reflect native Z once, then use C5's exact single-precision tile/cell
    /// operations. A valid query allocates nothing; invalid inputs return a
    /// diagnostic String. Missing tiles never select a fallback surface.
    pub fn sample_native(&self, native_xz: [f32; 2]) -> Result<TerrainSample<'_>> {
        let world_xz = [native_xz[0], -native_xz[1]];
        let mut tile_coord = [0; 2];
        let mut cell_xz = [0; 2];
        for axis in 0..2 {
            let world = world_xz[axis];
            require(
                world.is_finite(),
                "terrain surface coordinate must be finite",
            )?;
            let tile = (world / TILE_SIZE).floor();
            require(
                f64::from(tile) >= f64::from(i32::MIN) && f64::from(tile) <= f64::from(i32::MAX),
                "terrain surface tile coordinate is outside i32 range",
            )?;
            tile_coord[axis] = tile as i32;
            let local = world - tile * TILE_SIZE;
            let cell = (local / TILE_SIZE * RESOLUTION as f32)
                .floor()
                .clamp(0., (RESOLUTION - 1) as f32);
            cell_xz[axis] = cell as usize;
        }
        let material_index = self
            .tiles
            .binary_search_by_key(&tile_coord, |tile| tile.coord)
            .ok()
            .map(|index| {
                usize::from(self.tiles[index].cells[cell_xz[1] * RESOLUTION + cell_xz[0]])
            });
        let material = material_index.map(|index| &self.palette[index]);
        Ok(TerrainSample {
            tile: tile_coord,
            cell: cell_xz,
            material_index,
            material,
        })
    }
}

fn same_source(a: &SourceFile, b: &SourceFile) -> bool {
    a.path == b.path && a.sha256 == b.sha256 && a.bytes == b.bytes
}
fn compact_source(source: &mut SourceFile) {
    source.path.shrink_to_fit();
    source.sha256.shrink_to_fit();
}
/// Shared producer preflight, before cloning source metadata or allocating
/// cooked tiles. This validates references, not the contents of source files.
pub(crate) fn validate_dependencies(dependencies: &[SourceFile]) -> Result<()> {
    require(
        dependencies.len() <= MAX_DEPENDENCIES,
        "terrain dependency count exceeds 4096",
    )?;
    let mut paths = BTreeSet::new();
    let mut total_bytes = 0u64;
    for source in dependencies {
        validate_source(source)?;
        // Preserve spelling, but reject case aliases of a source reference.
        require(
            paths.insert(source.path.to_lowercase()),
            "duplicate terrain dependency path",
        )?;
        total_bytes = total_bytes
            .checked_add(source.bytes)
            .filter(|&bytes| bytes <= MAX_SOURCE_BYTES)
            .ok_or("terrain dependency bytes exceed 1 GiB")?;
    }
    Ok(())
}
fn validate_source(source: &SourceFile) -> Result<()> {
    text(&source.path)?;
    require(
        !source.path.contains(['\\', ':'])
            && source.path.split('/').all(|part| {
                !matches!(part, "" | "." | "..")
                    && !part.ends_with(['.', ' '])
                    && !part.contains(['<', '>', '"', '|', '?', '*'])
            }),
        "invalid canonical relative terrain source path",
    )?;
    hex(&source.sha256, 64)?;
    require(
        source.bytes <= MAX_FILE_BYTES,
        "terrain source exceeds 512 MiB",
    )
}
fn text(value: &str) -> Result<()> {
    require(
        !value.is_empty() && value.len() <= MAX_TEXT && !value.chars().any(char::is_control),
        "invalid bounded terrain surface text",
    )
}
fn hex(value: &str, len: usize) -> Result<()> {
    require(
        value.len() == len
            && value
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "invalid lowercase terrain source GUID/hash",
    )
}
fn require(valid: bool, message: &str) -> Result<()> {
    valid.then_some(()).ok_or_else(|| message.into())
}
fn error_text(error: impl fmt::Display) -> String {
    error.to_string()
}

/// Reject collection excess before deserializing the extra typed element or
/// growing the retained vector beyond its cap. All growth remains fallible.
fn bounded<'de, D, T, const MAX: usize>(deserializer: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const MAX: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Bounded<T, MAX> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "at most {MAX} elements")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut seq: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            if seq.size_hint().is_some_and(|size| size > MAX) {
                return Err(A::Error::custom("terrain collection budget exceeded"));
            }
            let mut values = Vec::new();
            while values.len() < MAX {
                let Some(value) = seq.next_element()? else {
                    return Ok(values);
                };
                if values.len() == values.capacity() {
                    values
                        .try_reserve_exact(values.capacity().max(4).min(MAX - values.len()))
                        .map_err(A::Error::custom)?;
                }
                values.push(value);
            }
            if seq.next_element::<serde::de::IgnoredAny>()?.is_some() {
                return Err(A::Error::custom("terrain collection budget exceeded"));
            }
            Ok(values)
        }
    }
    deserializer.deserialize_seq(Bounded::<T, MAX>(PhantomData))
}

#[derive(Default)]
struct BudgetWriter {
    written: usize,
}
impl io::Write for BudgetWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES - self.written {
            return Err(io::Error::other("terrain surface JSON exceeds 32 MiB"));
        }
        self.written += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
struct VecWriter(Vec<u8>);
impl io::Write for VecWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_JSON_BYTES - self.0.len() {
            return Err(io::Error::other("terrain surface JSON exceeds 32 MiB"));
        }
        if bytes.len() > self.0.capacity() - self.0.len() {
            let extra = bytes
                .len()
                .max(self.0.capacity().max(4096))
                .min(MAX_JSON_BYTES - self.0.len());
            self.0.try_reserve_exact(extra).map_err(io::Error::other)?;
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests;
