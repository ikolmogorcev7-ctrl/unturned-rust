//! Read-only map data derived from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203.
//! Sources: Framework/Landscapes/{Landscape,LandscapeTile}.cs and
//! Unturned/{Level/{LevelObjects,LevelPlayers},Files/River}.cs under
//! Assets/Runtime/Assembly-CSharp. See LICENSE.txt and THIRDPARTYNOTICES.txt.
//!
//! Coordinates and Euler angles retain the SDK's left-handed Unity frame.
//! The caller performs one explicit conversion to the renderer's frame. This
//! module neither opens files nor writes to the original game installation.
use serde::Serialize;
use std::{collections::HashSet, fmt};

pub const HEIGHTMAP_RESOLUTION: usize = 257;
pub const LANDSCAPE_SPACING: f32 = 4.0;
pub const LANDSCAPE_TILE_SIZE: f32 = 1024.0;
pub const LANDSCAPE_TILE_HEIGHT: f32 = 2048.0;
pub const SPLATMAP_RESOLUTION: usize = 256;
pub const SPLATMAP_LAYERS: usize = 8;
const MAX_MAP_BYTES: usize = 16 * 1024 * 1024;
const MAX_OBJECTS: usize = 100_000;
const MAX_PATCH_SAMPLES: usize = 263_169; // At most a 513 by 513 sample patch.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapError(pub String);
impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for MapError {}

#[derive(Debug, Clone)]
pub struct HeightmapTile {
    pub coord: [i32; 2],
    /// World Y, indexed row * 257 + column. Rows follow Z; columns follow X.
    pub heights: Vec<f32>,
}
impl HeightmapTile {
    pub fn parse(coord: [i32; 2], bytes: &[u8]) -> Result<Self, MapError> {
        let expected = HEIGHTMAP_RESOLUTION * HEIGHTMAP_RESOLUTION * 2;
        if bytes.len() != expected {
            return Err(MapError(format!(
                "heightmap requires exactly {expected} bytes, got {}",
                bytes.len()
            )));
        }
        let heights = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                let raw = u16::from_be_bytes([pair[0], pair[1]]);
                raw as f32 / u16::MAX as f32 * LANDSCAPE_TILE_HEIGHT - LANDSCAPE_TILE_HEIGHT / 2.0
            })
            .collect();
        Ok(Self { coord, heights })
    }

    pub fn height(&self, row: usize, column: usize) -> Option<f32> {
        if row >= HEIGHTMAP_RESOLUTION || column >= HEIGHTMAP_RESOLUTION {
            return None;
        }
        self.heights
            .get(row * HEIGHTMAP_RESOLUTION + column)
            .copied()
    }

    pub fn world_position(&self, row: usize, column: usize) -> Option<[f32; 3]> {
        Some([
            self.coord[0] as f32 * LANDSCAPE_TILE_SIZE + column as f32 * LANDSCAPE_SPACING,
            self.height(row, column)?,
            self.coord[1] as f32 * LANDSCAPE_TILE_SIZE + row as f32 * LANDSCAPE_SPACING,
        ])
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TerrainPatch {
    pub origin: [f32; 2],
    pub spacing: f32,
    /// Columns, rows. Height storage follows Z * columns + X.
    pub dimensions: [usize; 2],
    pub heights: Vec<f32>,
}

/// Extracts inclusive global sample coordinates, each four meters apart.
/// For example [-24,-24]..[40,40] covers world XZ [-96,-96]..[160,160].
/// Samples on a shared edge must agree; mismatches are rejected rather than
/// hidden by order-dependent selection or averaging the original terrain.
pub fn extract_patch(
    tiles: &[HeightmapTile],
    grid_min: [i32; 2],
    grid_max: [i32; 2],
) -> Result<TerrainPatch, MapError> {
    let columns = i64::from(grid_max[0]) - i64::from(grid_min[0]) + 1;
    let rows = i64::from(grid_max[1]) - i64::from(grid_min[1]) + 1;
    if columns < 2 || rows < 2 || columns > 513 || rows > 513 {
        return Err(MapError(
            "patch dimensions must each be 2..513 samples".into(),
        ));
    }
    let dimensions = [columns as usize, rows as usize];
    let count = dimensions[0] * dimensions[1];
    if count > MAX_PATCH_SAMPLES || tiles.len() > 64 {
        return Err(MapError("landscape patch work budget exceeded".into()));
    }
    let mut coordinates = HashSet::new();
    for tile in tiles {
        if tile.heights.len() != HEIGHTMAP_RESOLUTION * HEIGHTMAP_RESOLUTION
            || tile.heights.iter().any(|height| !height.is_finite())
            || !coordinates.insert(tile.coord)
        {
            return Err(MapError("invalid or duplicate landscape tile".into()));
        }
    }
    let mut heights = Vec::with_capacity(count);
    for row in 0..dimensions[1] {
        for column in 0..dimensions[0] {
            let grid_x = i64::from(grid_min[0]) + column as i64;
            let grid_z = i64::from(grid_min[1]) + row as i64;
            let mut height = None;
            for tile in tiles {
                let local_x = grid_x - i64::from(tile.coord[0]) * 256;
                let local_z = grid_z - i64::from(tile.coord[1]) * 256;
                if (0..=256).contains(&local_x) && (0..=256).contains(&local_z) {
                    let candidate =
                        tile.heights[local_z as usize * HEIGHTMAP_RESOLUTION + local_x as usize];
                    if height.is_some_and(|previous: f32| previous.to_bits() != candidate.to_bits())
                    {
                        return Err(MapError(format!(
                            "landscape seam differs at grid {grid_x},{grid_z}"
                        )));
                    }
                    height = Some(candidate);
                }
            }
            heights.push(height.ok_or_else(|| {
                MapError(format!("missing landscape tile for grid {grid_x},{grid_z}"))
            })?);
        }
    }
    Ok(TerrainPatch {
        origin: [
            grid_min[0] as f32 * LANDSCAPE_SPACING,
            grid_min[1] as f32 * LANDSCAPE_SPACING,
        ],
        spacing: LANDSCAPE_SPACING,
        dimensions,
        heights,
    })
}

#[derive(Debug, Clone)]
pub struct SplatmapTile {
    pub coord: [i32; 2],
    /// Per-cell eight layer weights, row-major. SDK stores these bytes directly.
    pub weights: Vec<[u8; SPLATMAP_LAYERS]>,
}
impl SplatmapTile {
    pub fn parse(coord: [i32; 2], bytes: &[u8]) -> Result<Self, MapError> {
        let expected = SPLATMAP_RESOLUTION * SPLATMAP_RESOLUTION * SPLATMAP_LAYERS;
        if bytes.len() != expected {
            return Err(MapError(format!(
                "splatmap requires exactly {expected} bytes"
            )));
        }
        let weights = bytes
            .as_chunks::<SPLATMAP_LAYERS>()
            .0
            .iter()
            .map(|raw| {
                let mut weights = [0; SPLATMAP_LAYERS];
                weights.copy_from_slice(raw);
                weights
            })
            .collect();
        Ok(Self { coord, weights })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TileDefinition {
    pub coord: [i32; 2],
    pub material_guids: Vec<Option<String>>,
}

/// The modern Landscape entry in the SDK's text Level.hierarchy tree.
/// Unrelated hierarchy objects remain outside this reader's implemented scope.
pub fn parse_landscape_hierarchy(text: &str) -> Result<Vec<TileDefinition>, MapError> {
    let document = native_dat::parse(text).map_err(|error| MapError(error.to_string()))?;
    let items = document
        .root
        .get("Items")
        .and_then(native_dat::Value::as_list)
        .ok_or_else(|| MapError("hierarchy missing Items array".into()))?;
    let mut definitions = Vec::new();
    let mut coordinates = HashSet::new();
    for item in items {
        let item = item
            .as_object()
            .ok_or_else(|| MapError("hierarchy item is not an object".into()))?;
        let Some(type_name) = item.get_str("Type") else {
            continue;
        };
        if type_name.split(',').next() != Some("SDG.Framework.Landscapes.Landscape") {
            continue;
        }
        let tiles = item
            .get("Item")
            .and_then(native_dat::Value::as_object)
            .and_then(|item| item.get("Tiles"))
            .and_then(native_dat::Value::as_list)
            .ok_or_else(|| MapError("Landscape hierarchy missing Tiles".into()))?;
        for tile in tiles {
            if definitions.len() >= 64 {
                return Err(MapError("landscape hierarchy exceeds 64 tiles".into()));
            }
            let tile = tile
                .as_object()
                .ok_or_else(|| MapError("tile is not an object".into()))?;
            let coord = tile
                .get("Coord")
                .and_then(native_dat::Value::as_object)
                .ok_or_else(|| MapError("tile missing Coord".into()))?;
            let parse_coord = |key| {
                coord
                    .get_str(key)
                    .and_then(|text| text.parse::<i32>().ok())
                    .ok_or_else(|| MapError(format!("tile missing/invalid coordinate {key}")))
            };
            let coord = [parse_coord("X")?, parse_coord("Y")?];
            if !coordinates.insert(coord) {
                return Err(MapError("duplicate hierarchy tile coordinate".into()));
            }
            let materials = tile
                .get("Materials")
                .and_then(native_dat::Value::as_list)
                .ok_or_else(|| MapError("tile missing Materials".into()))?;
            if materials.len() > SPLATMAP_LAYERS {
                return Err(MapError("tile has more than eight materials".into()));
            }
            let material_guids = materials
                .iter()
                .map(|material| {
                    let guid = material
                        .as_object()
                        .and_then(|object| object.get_str("GUID"))
                        .ok_or_else(|| MapError("material missing GUID".into()))?;
                    canonical_guid(guid)
                })
                .collect::<Result<Vec<_>, _>>()?;
            definitions.push(TileDefinition {
                coord,
                material_guids,
            });
        }
    }
    if definitions.is_empty() {
        return Err(MapError("no Landscape tiles found in hierarchy".into()));
    }
    Ok(definitions)
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayerSpawn {
    pub point: [f32; 3],
    pub yaw_degrees: f32,
    pub is_alternate: bool,
}

pub fn parse_player_spawns(bytes: &[u8]) -> Result<Vec<PlayerSpawn>, MapError> {
    let mut reader = RiverReader::new(bytes)?;
    let version = reader.u8()?;
    if !(1..=4).contains(&version) {
        return Err(MapError(format!(
            "unsupported Players.dat version {version}"
        )));
    }
    if version == 2 {
        reader.take(8)?;
    } // Legacy Steam ID.
    let count = reader.u8()?;
    let mut spawns = Vec::with_capacity(count as usize);
    for _ in 0..count {
        spawns.push(PlayerSpawn {
            point: reader.vec3()?,
            yaw_degrees: reader.u8()? as f32 * 2.0,
            is_alternate: version >= 4 && reader.boolean()?,
        });
    }
    reader.finish()?;
    Ok(spawns)
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectPlacement {
    pub region: [u8; 2],
    pub point: [f32; 3],
    /// River serializes Quaternion.eulerAngles as three floats, not four components.
    pub euler_degrees: [f32; 3],
    pub scale: [f32; 3],
    pub legacy_id: u16,
    pub guid: Option<String>,
    pub placement_origin: u8,
    /// Original stable ID from Objects.dat, scoped to this source map.
    pub instance_id: u32,
    pub material_palette_guid: Option<String>,
    pub material_index: i32,
    pub owned_culling_volume_allowed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ObjectPlacements {
    pub version: u8,
    pub available_instance_id: u32,
    pub objects: Vec<ObjectPlacement>,
}

/// Modern Objects.dat versions with original persistent instance identifiers.
/// Legacy versions 1..8, holiday redirects and generated foliage are not applied.
pub fn parse_objects(bytes: &[u8]) -> Result<ObjectPlacements, MapError> {
    let mut reader = RiverReader::new(bytes)?;
    let version = reader.u8()?;
    if !(9..=12).contains(&version) {
        return Err(MapError(format!(
            "unsupported Objects.dat version {version}; expected 9..12"
        )));
    }
    let available_instance_id = reader.u32()?;
    let mut objects = Vec::new();
    let mut instance_ids = HashSet::new();
    for x in 0..64 {
        for z in 0..64 {
            let count = reader.u16()?;
            if objects.len() + count as usize > MAX_OBJECTS {
                return Err(MapError("map exceeds 100000 object work budget".into()));
            }
            for _ in 0..count {
                let point = reader.vec3()?;
                let euler_degrees = reader.vec3()?;
                let scale = reader.vec3()?;
                let legacy_id = reader.u16()?;
                if version == 9 {
                    let count = reader.u8()?;
                    let name = reader.take(count as usize)?;
                    std::str::from_utf8(name)
                        .map_err(|_| MapError("invalid object name UTF-8".into()))?;
                }
                let guid = reader.guid()?;
                let placement_origin = reader.u8()?;
                if placement_origin > 2 {
                    return Err(MapError("unknown object placement origin".into()));
                }
                let instance_id = reader.u32()?;
                if instance_id == 0 || !instance_ids.insert(instance_id) {
                    return Err(MapError("zero or duplicate object instance ID".into()));
                }
                let material_palette_guid = if version >= 11 { reader.guid()? } else { None };
                let material_index = if version >= 11 { reader.i32()? } else { -1 };
                let owned_culling_volume_allowed = version < 12 || reader.boolean()?;
                objects.push(ObjectPlacement {
                    region: [x, z],
                    point,
                    euler_degrees,
                    scale,
                    legacy_id,
                    guid,
                    placement_origin,
                    instance_id,
                    material_palette_guid,
                    material_index,
                    owned_culling_volume_allowed,
                });
            }
        }
    }
    reader.finish()?;
    Ok(ObjectPlacements {
        version,
        available_instance_id,
        objects,
    })
}

fn canonical_guid(text: &str) -> Result<Option<String>, MapError> {
    if text.len() != 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(MapError(
            "GUID must contain 32 hexadecimal characters".into(),
        ));
    }
    Ok((!text.bytes().all(|byte| byte == b'0')).then(|| text.to_ascii_lowercase()))
}

struct RiverReader<'a> {
    bytes: &'a [u8],
    offset: usize,
}
impl<'a> RiverReader<'a> {
    fn new(bytes: &'a [u8]) -> Result<Self, MapError> {
        if bytes.len() > MAX_MAP_BYTES {
            return Err(MapError("map input exceeds 16 MiB budget".into()));
        }
        Ok(Self { bytes, offset: 0 })
    }
    fn take(&mut self, count: usize) -> Result<&'a [u8], MapError> {
        let end = self
            .offset
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| MapError(format!("truncated map at byte {}", self.offset)))?;
        let bytes = &self.bytes[self.offset..end];
        self.offset = end;
        Ok(bytes)
    }
    fn u8(&mut self) -> Result<u8, MapError> {
        Ok(self.take(1)?[0])
    }
    fn boolean(&mut self) -> Result<bool, MapError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(MapError("map boolean must be 0 or 1".into())),
        }
    }
    fn u16(&mut self) -> Result<u16, MapError> {
        let raw = self.take(2)?;
        Ok(u16::from_le_bytes([raw[0], raw[1]]))
    }
    fn u32(&mut self) -> Result<u32, MapError> {
        let raw = self.take(4)?;
        Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }
    fn i32(&mut self) -> Result<i32, MapError> {
        Ok(self.u32()? as i32)
    }
    fn vec3(&mut self) -> Result<[f32; 3], MapError> {
        let value = [
            f32::from_bits(self.u32()?),
            f32::from_bits(self.u32()?),
            f32::from_bits(self.u32()?),
        ];
        if value.iter().any(|component| !component.is_finite()) {
            return Err(MapError("map contains a non-finite vector".into()));
        }
        Ok(value)
    }
    fn guid(&mut self) -> Result<Option<String>, MapError> {
        if self.u16()? != 16 {
            return Err(MapError("River GUID byte-array length must be 16".into()));
        }
        let raw = self.take(16)?;
        // .NET Guid's first uint32 and two uint16 fields are little-endian.
        let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
        let mut text = String::with_capacity(32);
        use std::fmt::Write;
        for index in order {
            write!(&mut text, "{:02x}", raw[index])
                .map_err(|_| MapError("GUID formatting failed".into()))?;
        }
        canonical_guid(&text)
    }
    fn finish(&self) -> Result<(), MapError> {
        if self.offset == self.bytes.len() {
            Ok(())
        } else {
            Err(MapError(format!(
                "unexpected {} trailing map bytes",
                self.bytes.len() - self.offset
            )))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile_bytes(raw: u16) -> Vec<u8> {
        raw.to_be_bytes()
            .repeat(HEIGHTMAP_RESOLUTION * HEIGHTMAP_RESOLUTION)
    }

    #[test]
    fn heightmap_preserves_byte_order_axis_and_range() {
        let mut raw = tile_bytes(0);
        raw[(2 * 257 + 3) * 2..(2 * 257 + 3) * 2 + 2].copy_from_slice(&u16::MAX.to_be_bytes());
        let tile = HeightmapTile::parse([-1, 2], &raw).unwrap();
        assert_eq!(tile.world_position(2, 3), Some([-1012.0, 1024.0, 2056.0]));
        assert_eq!(tile.height(3, 2), Some(-1024.0));
        assert_eq!(tile.height(257, 0), None);
        assert!(HeightmapTile::parse([0, 0], &raw[..raw.len() - 1]).is_err());
        raw.push(0);
        assert!(HeightmapTile::parse([0, 0], &raw).is_err());
    }

    #[test]
    fn patch_crosses_four_tiles_without_transposing_or_cracking() {
        let tiles = [[-1, -1], [-1, 0], [0, -1], [0, 0]]
            .into_iter()
            .map(|coord| {
                let mut bytes = Vec::new();
                for row in 0..257 {
                    for col in 0..257 {
                        let x = coord[0] * 256 + col;
                        let z = coord[1] * 256 + row;
                        let raw = (32000 + x * 2 + z * 3) as u16;
                        bytes.extend_from_slice(&raw.to_be_bytes());
                    }
                }
                HeightmapTile::parse(coord, &bytes).unwrap()
            })
            .collect::<Vec<_>>();
        let patch = extract_patch(&tiles, [-2, -3], [4, 5]).unwrap();
        assert_eq!(patch.origin, [-8.0, -12.0]);
        assert_eq!(patch.dimensions, [7, 9]);
        for row in 0..9 {
            for col in 0..7 {
                let raw = 32000 + (col as i32 - 2) * 2 + (row as i32 - 3) * 3;
                let expected = raw as f32 / 65535.0 * 2048.0 - 1024.0;
                assert_eq!(patch.heights[row * 7 + col], expected);
            }
        }
        let mut broken = tiles.clone();
        broken[0].heights[256 * 257 + 256] += 1.0;
        assert!(
            extract_patch(&broken, [-2, -3], [4, 5])
                .unwrap_err()
                .0
                .contains("seam")
        );
        assert!(extract_patch(&tiles[..1], [-2, -3], [4, 5]).is_err());
        assert!(extract_patch(&tiles, [i32::MIN, 0], [i32::MAX, 1]).is_err());
        assert!(extract_patch(&tiles, [0, 0], [513, 513]).is_err());
    }

    #[test]
    fn malformed_tiles_are_rejected_before_sampling() {
        let tile = HeightmapTile::parse([0, 0], &tile_bytes(32000)).unwrap();
        assert!(extract_patch(&[tile.clone(), tile.clone()], [0, 0], [1, 1]).is_err());
        let mut broken = tile;
        broken.heights[0] = f32::NAN;
        assert!(extract_patch(&[broken], [0, 0], [1, 1]).is_err());
    }

    #[test]
    fn spawns_are_little_endian_and_versioned() {
        let mut bytes = vec![4, 1];
        for value in [1.25_f32, 2.5, -4.0] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        bytes.extend_from_slice(&[81, 1]);
        let spawns = parse_player_spawns(&bytes).unwrap();
        assert_eq!(spawns[0].point, [1.25, 2.5, -4.0]);
        assert_eq!(spawns[0].yaw_degrees, 162.0);
        assert!(spawns[0].is_alternate);
        for length in 0..bytes.len() {
            assert!(parse_player_spawns(&bytes[..length]).is_err());
        }
        bytes.push(0);
        assert!(parse_player_spawns(&bytes).is_err());
        bytes[0] = 5;
        assert!(parse_player_spawns(&bytes).is_err());
    }

    fn object_bytes(version: u8, ids: &[u32]) -> Vec<u8> {
        let mut bytes = vec![version];
        bytes.extend_from_slice(&99_u32.to_le_bytes());
        for x in 0..64 {
            for z in 0..64 {
                let here = if x == 31 && z == 32 { ids } else { &[] };
                bytes.extend_from_slice(&(here.len() as u16).to_le_bytes());
                for id in here {
                    for value in [2.0_f32, 3.0, 4.0, 0.0, 90.0, 0.0, 1.0, 2.0, -1.0] {
                        bytes.extend_from_slice(&value.to_le_bytes());
                    }
                    bytes.extend_from_slice(&42_u16.to_le_bytes());
                    if version == 9 {
                        bytes.extend_from_slice(&[4, b't', b'e', b's', b't']);
                    }
                    bytes.extend_from_slice(&16_u16.to_le_bytes());
                    bytes.extend_from_slice(&[
                        0x67, 0x45, 0x23, 0x01, 0xab, 0x89, 0xef, 0xcd, 0x10, 0x32, 0x54, 0x76,
                        0x98, 0xba, 0xdc, 0xfe,
                    ]);
                    bytes.push(2);
                    bytes.extend_from_slice(&id.to_le_bytes());
                    if version >= 11 {
                        bytes.extend_from_slice(&16_u16.to_le_bytes());
                        bytes.extend_from_slice(&[0; 16]);
                        bytes.extend_from_slice(&(-1_i32).to_le_bytes());
                    }
                    if version >= 12 {
                        bytes.push(0);
                    }
                }
            }
        }
        bytes
    }

    #[test]
    fn objects_keep_original_instance_guid_euler_and_material_fields() {
        for version in 9..=12 {
            let objects = parse_objects(&object_bytes(version, &[7])).unwrap();
            assert_eq!(objects.version, version);
            assert_eq!(objects.available_instance_id, 99);
            let object = &objects.objects[0];
            assert_eq!(object.region, [31, 32]);
            assert_eq!(object.point, [2.0, 3.0, 4.0]);
            assert_eq!(object.euler_degrees, [0.0, 90.0, 0.0]);
            assert_eq!(object.scale, [1.0, 2.0, -1.0]);
            assert_eq!(
                object.guid.as_deref(),
                Some("0123456789abcdef1032547698badcfe")
            );
            assert_eq!(object.instance_id, 7);
            assert_eq!(object.material_palette_guid, None);
            assert_eq!(object.material_index, -1);
            assert_eq!(object.owned_culling_volume_allowed, version < 12);
        }
    }

    #[test]
    fn object_identity_truncation_and_versions_are_checked() {
        assert!(parse_objects(&object_bytes(12, &[1, 1])).is_err());
        assert!(parse_objects(&object_bytes(12, &[0])).is_err());
        let mut bytes = object_bytes(12, &[1]);
        for len in [0, 1, 4, 10, 100, bytes.len() - 1] {
            assert!(parse_objects(&bytes[..len]).is_err());
        }
        bytes.push(1);
        assert!(parse_objects(&bytes).is_err());
        bytes[0] = 13;
        assert!(parse_objects(&bytes).is_err());
    }

    #[test]
    fn hierarchy_resolves_material_guids_by_tile_and_layer() {
        let text = r#""Items"
[
{
"Type" "SDG.Framework.Landscapes.Landscape, Assembly-CSharp"
"Item"
{
"Tiles"
[
{
"Coord"
{
"X" "-1"
"Y" "0"
}
"Materials"
[
{ "GUID" "0123456789ABCDEF1032547698BADCFE" }
{ "GUID" "00000000000000000000000000000000" }
]
}
]
}
}
]"#;
        let tiles = parse_landscape_hierarchy(text).unwrap();
        assert_eq!(tiles[0].coord, [-1, 0]);
        assert_eq!(
            tiles[0].material_guids[0].as_deref(),
            Some("0123456789abcdef1032547698badcfe")
        );
        assert_eq!(tiles[0].material_guids[1], None);
        assert!(
            parse_landscape_hierarchy(&text.replace("0123456789ABCDEF1032547698BADCFE", "bad"))
                .is_err()
        );
    }

    #[test]
    fn splatmap_keeps_eight_byte_layer_order() {
        let mut bytes = vec![0; 256 * 256 * 8];
        bytes[(3 * 256 + 2) * 8 + 6] = 255;
        let tile = SplatmapTile::parse([0, 0], &bytes).unwrap();
        assert_eq!(tile.weights[3 * 256 + 2], [0, 0, 0, 0, 0, 0, 255, 0]);
        assert!(SplatmapTile::parse([0, 0], &bytes[..bytes.len() - 1]).is_err());
    }
}
