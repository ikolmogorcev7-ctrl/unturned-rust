//! Bounded, read-only mapping from authored Landscape splats to source physical names.
//!
//! Derived from U3 SDK c8f74c43e229e0510f246b17c0650c050ae0d203:
//! Framework/Landscapes/{Landscape,LandscapeTile,LandscapeCoord,SplatmapCoord}.cs,
//! Unturned/Bundles/LandscapeMaterialAsset.cs, and Unturned/Tools/
//! {EPhysicsMaterial,PhysicsTool}.cs under Assets/Runtime/Assembly-CSharp.
//! See LICENSE.txt and THIRDPARTYNOTICES.txt. This module performs no file I/O.
//!
//! Layers are the unredirected source GUIDs. Runtime holiday/editor redirects,
//! missing-slot constructor defaults, PhysicsMaterial assets, and audio fallback
//! are deliberately not inferred. A source physical name is not proof of the
//! effective runtime surface. Successful sampling allocates no heap memory.

use crate::{
    registry::ResolvedDefinition,
    tutorial::{
        LANDSCAPE_TILE_SIZE, MapError, SPLATMAP_LAYERS, SPLATMAP_RESOLUTION, SplatmapTile,
        TileDefinition,
    },
};
use serde::Serialize;
use std::collections::BTreeMap;

pub const SOURCE_LAYER_CONTEXT: &str =
    "unredirected_source_layers_runtime_redirect_context_not_applied";
pub const MAX_TILES: usize = 64;
pub const MAX_MATERIAL_DEFINITIONS: usize = 4096;
pub const MAX_BORROWED_SPLAT_BYTES: usize = 32 * 1024 * 1024;
/// No comma-containing value is silently treated as an authored surface name.
pub const COMPOSITE_ENUM_UNSUPPORTED: &str =
    "comma-separated Enum.TryParse forms are explicitly unsupported; no custom-name fallback";
const MAX_NAME_BYTES: usize = 1024;
const CELL_COUNT: usize = SPLATMAP_RESOLUTION * SPLATMAP_RESOLUTION;
const LANDSCAPE_MATERIAL_KIND: &str = "SDG.Unturned.LandscapeMaterialAsset";
const RAW_WEIGHT_LAYOUT: &str = "weights[z * 256 + x][layer]; eight u8 weights per cell";

/// A name is resolved only against authored, unredirected Landscape material data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TerrainSurfaceStatus {
    SourcePhysicalName,
    MissingTileDefinition,
    MissingSplatmap,
    MissingAuthoredLayer,
    AuthoredNullGuid,
    MissingLandscapeMaterial,
    MissingPhysicsMaterialName,
    EmptyPhysicsMaterialName,
    LegacyNoPhysicalName,
    NormalizationPending,
}

/// Which bounded part of the SDK's case-sensitive Enum.TryParse was confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PhysicalNameNormalization {
    MissingProperty,
    EmptyProperty,
    LegacyEnumName,
    LegacyInteger,
    AuthoredName,
    CompositeEnumPending,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TerrainSurfaceSample<'a> {
    pub context: &'static str,
    /// Unity X/Z tile coordinates, each obtained with floor(world / 1024).
    pub tile_coord: [i32; 2],
    /// Cell X/Z, each in 0..256; flattened as Z * 256 + X.
    pub cell_xz: [usize; 2],
    /// SDK SplatmapCoord uses the transposed convention: x = cell Z, y = cell X.
    pub sdk_splatmap_coord: [usize; 2],
    pub raw_weights: Option<[u8; SPLATMAP_LAYERS]>,
    pub selected_layer: Option<usize>,
    pub selected_weight: Option<u8>,
    /// The original selected slot spelling, not a redirected/effective GUID.
    pub material_guid: Option<&'a str>,
    pub raw_physics_material: Option<&'a str>,
    pub source_physical_name: Option<&'a str>,
    pub normalization: Option<PhysicalNameNormalization>,
    pub status: TerrainSurfaceStatus,
}

impl TerrainSurfaceSample<'_> {
    /// Explicit unsupported result for all comma forms, including unknown names.
    /// No guessed OR value or custom-string fallback is exposed as resolved.
    pub fn normalization_diagnostic(&self) -> Option<&'static str> {
        (self.normalization == Some(PhysicalNameNormalization::CompositeEnumPending))
            .then_some(COMPOSITE_ENUM_UNSUPPORTED)
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct TerrainTileSummary<'a> {
    pub context: &'static str,
    pub coord: [i32; 2],
    pub material_guids: &'a [Option<String>],
    pub splatmap_present: bool,
    pub raw_weight_cells: usize,
    pub resolution: usize,
    pub layers_per_cell: usize,
    pub raw_weight_layout: &'static str,
}

#[derive(Debug, Clone, Copy)]
struct Tile<'a> {
    definition: &'a TileDefinition,
    splatmap: Option<&'a SplatmapTile>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Material<'a> {
    pub(crate) raw: Option<&'a str>,
    pub(crate) name: Option<&'a str>,
    pub(crate) normalization: PhysicalNameNormalization,
    pub(crate) status: TerrainSurfaceStatus,
}

/// Small deterministic indexes borrow all large raw arrays and source strings.
#[derive(Debug)]
pub struct TerrainSurfaces<'a> {
    tiles: BTreeMap<[i32; 2], Tile<'a>>,
    materials: BTreeMap<[u8; 16], Material<'a>>,
}

impl<'a> TerrainSurfaces<'a> {
    pub fn new(
        tiles: &'a [TileDefinition],
        splatmaps: &'a [SplatmapTile],
        materials: &'a [ResolvedDefinition],
    ) -> Result<Self, MapError> {
        // Check caller-owned collection bounds before allocating either index.
        if tiles.len() > MAX_TILES || splatmaps.len() > MAX_TILES {
            return Err(MapError("terrain surface tile budget exceeds 64".into()));
        }
        if materials.len() > MAX_MATERIAL_DEFINITIONS {
            return Err(MapError(
                "terrain material definition budget exceeds 4096".into(),
            ));
        }
        if materials
            .iter()
            .any(|material| material.kind.len() > MAX_NAME_BYTES)
        {
            return Err(MapError("terrain material type exceeds 1024 bytes".into()));
        }
        let mut borrowed_bytes = 0usize;
        for splatmap in splatmaps {
            if splatmap.weights.len() != CELL_COUNT {
                return Err(MapError(
                    "terrain splatmap must contain exactly 256 * 256 cells".into(),
                ));
            }
            borrowed_bytes = splatmap
                .weights
                .len()
                .checked_mul(SPLATMAP_LAYERS)
                .and_then(|bytes| borrowed_bytes.checked_add(bytes))
                .filter(|bytes| *bytes <= MAX_BORROWED_SPLAT_BYTES)
                .ok_or_else(|| {
                    MapError("terrain splatmap borrowed byte budget exceeds 32 MiB".into())
                })?;
        }
        for tile in tiles {
            if tile.material_guids.len() > SPLATMAP_LAYERS {
                return Err(MapError(
                    "terrain tile has more than eight authored layers".into(),
                ));
            }
            for guid in tile.material_guids.iter().flatten() {
                guid_key(guid)?;
            }
        }
        // Other registry categories may be present; only LandscapeMaterialAsset
        // entries participate in this index or physical-name validation.
        for material in materials.iter().filter(|material| is_landscape(material)) {
            guid_key(&material.guid)?;
            if material
                .physics_material
                .as_ref()
                .is_some_and(|name| name.len() > MAX_NAME_BYTES || name.contains('\0'))
            {
                return Err(MapError(
                    "terrain physical name/type exceeds bounded text scope".into(),
                ));
            }
        }

        let mut tile_index = BTreeMap::new();
        for definition in tiles {
            if tile_index
                .insert(
                    definition.coord,
                    Tile {
                        definition,
                        splatmap: None,
                    },
                )
                .is_some()
            {
                return Err(MapError(
                    "duplicate terrain tile definition coordinate".into(),
                ));
            }
        }
        for splatmap in splatmaps {
            let tile = tile_index.get_mut(&splatmap.coord).ok_or_else(|| {
                MapError("splatmap has no authored terrain tile definition".into())
            })?;
            if tile.splatmap.replace(splatmap).is_some() {
                return Err(MapError("duplicate terrain splatmap coordinate".into()));
            }
        }
        let mut material_index = BTreeMap::new();
        for material in materials.iter().filter(|material| is_landscape(material)) {
            if material_index
                .insert(
                    guid_key(&material.guid)?,
                    normalize_name(material.physics_material.as_deref()),
                )
                .is_some()
            {
                return Err(MapError("duplicate LandscapeMaterialAsset GUID".into()));
            }
        }
        Ok(Self {
            tiles: tile_index,
            materials: material_index,
        })
    }

    /// Samples in the SDK's Unity frame. Native Z reflection belongs to the caller.
    pub fn sample(&self, world_xz: [f32; 2]) -> Result<TerrainSurfaceSample<'a>, MapError> {
        let mut tile_coord = [0; 2];
        let mut cell_xz = [0; 2];
        for axis in 0..2 {
            let world = world_xz[axis];
            if !world.is_finite() {
                return Err(MapError("terrain surface coordinate must be finite".into()));
            }
            // Retain SDK single-precision operations, including the final clamp.
            // Check in f64 because i32::MAX rounded to f32 would permit 2^31.
            let tile = (world / LANDSCAPE_TILE_SIZE).floor();
            if f64::from(tile) < f64::from(i32::MIN) || f64::from(tile) > f64::from(i32::MAX) {
                return Err(MapError(
                    "terrain surface tile coordinate is outside i32 range".into(),
                ));
            }
            tile_coord[axis] = tile as i32;
            let local = world - tile * LANDSCAPE_TILE_SIZE;
            let cell = (local / LANDSCAPE_TILE_SIZE * SPLATMAP_RESOLUTION as f32)
                .floor()
                .clamp(0.0, (SPLATMAP_RESOLUTION - 1) as f32);
            // The finite world/tile checks and clamp bound this cast to 0..255.
            cell_xz[axis] = cell as usize;
        }
        self.sample_cell(tile_coord, cell_xz)
    }

    /// Explicit X/Z cell access to the unchanged eight source weights.
    pub fn sample_cell(
        &self,
        tile_coord: [i32; 2],
        cell_xz: [usize; 2],
    ) -> Result<TerrainSurfaceSample<'a>, MapError> {
        if cell_xz.iter().any(|cell| *cell >= SPLATMAP_RESOLUTION) {
            return Err(MapError("terrain surface cell is outside 0..256".into()));
        }
        let mut sample = TerrainSurfaceSample {
            context: SOURCE_LAYER_CONTEXT,
            tile_coord,
            cell_xz,
            sdk_splatmap_coord: [cell_xz[1], cell_xz[0]],
            raw_weights: None,
            selected_layer: None,
            selected_weight: None,
            material_guid: None,
            raw_physics_material: None,
            source_physical_name: None,
            normalization: None,
            status: TerrainSurfaceStatus::MissingTileDefinition,
        };
        let Some(tile) = self.tiles.get(&tile_coord) else {
            return Ok(sample);
        };
        let Some(splatmap) = tile.splatmap else {
            sample.status = TerrainSurfaceStatus::MissingSplatmap;
            return Ok(sample);
        };
        let weights = splatmap.weights[cell_xz[1] * SPLATMAP_RESOLUTION + cell_xz[0]];
        // SDK highest starts below zero and updates only on strict greater-than.
        // All-zero and tied cells therefore both select the earliest layer.
        let mut selected = 0;
        for layer in 1..SPLATMAP_LAYERS {
            if weights[layer] > weights[selected] {
                selected = layer;
            }
        }
        sample.raw_weights = Some(weights);
        sample.selected_layer = Some(selected);
        sample.selected_weight = Some(weights[selected]);
        let Some(guid) = tile.definition.material_guids.get(selected) else {
            sample.status = TerrainSurfaceStatus::MissingAuthoredLayer;
            return Ok(sample);
        };
        let Some(guid) = guid.as_deref() else {
            sample.status = TerrainSurfaceStatus::AuthoredNullGuid;
            return Ok(sample);
        };
        sample.material_guid = Some(guid);
        let Some(material) = self.materials.get(&guid_key(guid)?) else {
            sample.status = TerrainSurfaceStatus::MissingLandscapeMaterial;
            return Ok(sample);
        };
        sample.raw_physics_material = material.raw;
        sample.source_physical_name = material.name;
        sample.normalization = Some(material.normalization);
        sample.status = material.status;
        Ok(sample)
    }

    /// Sorted metadata summaries borrow the original GUID slots without padding.
    pub fn tile_summaries(&self) -> impl Iterator<Item = TerrainTileSummary<'a>> + '_ {
        self.tiles.values().map(|tile| TerrainTileSummary {
            context: SOURCE_LAYER_CONTEXT,
            coord: tile.definition.coord,
            material_guids: &tile.definition.material_guids,
            splatmap_present: tile.splatmap.is_some(),
            raw_weight_cells: tile.splatmap.map_or(0, |splatmap| splatmap.weights.len()),
            resolution: SPLATMAP_RESOLUTION,
            layers_per_cell: SPLATMAP_LAYERS,
            raw_weight_layout: RAW_WEIGHT_LAYOUT,
        })
    }
}

pub(crate) fn is_landscape(material: &ResolvedDefinition) -> bool {
    material.kind.split(',').next() == Some(LANDSCAPE_MATERIAL_KIND)
}

pub(crate) fn guid_key(text: &str) -> Result<[u8; 16], MapError> {
    if text.len() != 32 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(MapError(
            "terrain material GUID requires 32 hexadecimal characters".into(),
        ));
    }
    let mut key = [0; 16];
    for (out, pair) in key.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
        let digit = |byte: u8| match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => unreachable!("GUID characters were validated"),
        };
        *out = digit(pair[0]) * 16 + digit(pair[1]);
    }
    if key == [0; 16] {
        return Err(MapError(
            "non-null terrain material GUID must be nonzero".into(),
        ));
    }
    Ok(key)
}

pub(crate) fn normalize_name(raw: Option<&str>) -> Material<'_> {
    let Some(raw) = raw else {
        return Material {
            raw: None,
            name: None,
            normalization: PhysicalNameNormalization::MissingProperty,
            status: TerrainSurfaceStatus::MissingPhysicsMaterialName,
        };
    };
    if raw.is_empty() {
        return Material {
            raw: Some(raw),
            name: Some(raw),
            normalization: PhysicalNameNormalization::EmptyProperty,
            status: TerrainSurfaceStatus::EmptyPhysicsMaterialName,
        };
    }
    let trimmed = raw.trim();
    // Enum.TryParse is case-sensitive. Preserve arbitrary authored names verbatim.
    // Compound enum parsing requires a separate confirmed Mono compatibility slice.
    if trimmed.contains(',') {
        return Material {
            raw: Some(raw),
            name: None,
            normalization: PhysicalNameNormalization::CompositeEnumPending,
            status: TerrainSurfaceStatus::NormalizationPending,
        };
    }
    let legacy = LEGACY_NAMES
        .iter()
        .position(|name| *name == trimmed)
        .map(|id| (id as i32, PhysicalNameNormalization::LegacyEnumName))
        .or_else(|| {
            trimmed
                .parse::<i32>()
                .ok()
                .map(|id| (id, PhysicalNameNormalization::LegacyInteger))
        });
    if let Some((id, normalization)) = legacy {
        let name = match id {
            1 | 2 => Some("Cloth"),
            3 | 4 => Some("Tile"),
            5 | 6 => Some("Concrete"),
            7 => Some("Flesh"),
            8 | 9 => Some("Gravel"),
            10..=12 => Some("Metal"),
            13 | 14 => Some("Wood"),
            15 | 16 => Some("Foliage"),
            17 => Some("Snow"),
            18 => Some("Ice"),
            19 => Some("Water"),
            20 => Some("Alien"),
            21 => Some("Sand"),
            _ => None,
        };
        return Material {
            raw: Some(raw),
            name,
            normalization,
            status: if name.is_some() {
                TerrainSurfaceStatus::SourcePhysicalName
            } else {
                TerrainSurfaceStatus::LegacyNoPhysicalName
            },
        };
    }
    Material {
        raw: Some(raw),
        name: Some(raw),
        normalization: PhysicalNameNormalization::AuthoredName,
        status: TerrainSurfaceStatus::SourcePhysicalName,
    }
}

const LEGACY_NAMES: [&str; 22] = [
    "NONE",
    "CLOTH_DYNAMIC",
    "CLOTH_STATIC",
    "TILE_DYNAMIC",
    "TILE_STATIC",
    "CONCRETE_DYNAMIC",
    "CONCRETE_STATIC",
    "FLESH_DYNAMIC",
    "GRAVEL_DYNAMIC",
    "GRAVEL_STATIC",
    "METAL_DYNAMIC",
    "METAL_STATIC",
    "METAL_SLIP",
    "WOOD_DYNAMIC",
    "WOOD_STATIC",
    "FOLIAGE_STATIC",
    "FOLIAGE_DYNAMIC",
    "SNOW_STATIC",
    "ICE_STATIC",
    "WATER_STATIC",
    "ALIEN_DYNAMIC",
    "SAND_STATIC",
];

#[cfg(test)]
mod tests {
    use super::*;

    const GRASS: &str = "0123456789abcdef0123456789abcdef";
    const STONE: &str = "abcdef0123456789abcdef0123456789";

    #[test]
    fn every_composite_enum_shape_is_explicitly_unsupported_without_string_fallback() {
        for raw in [
            "CLOTH_DYNAMIC,TILE_STATIC",
            "1,2",
            "Grass,Snow",
            "NONE,",
            ",",
            "cloth_dynamic, TILE_STATIC",
        ] {
            let result = normalize_name(Some(raw));
            assert_eq!(result.raw, Some(raw));
            assert_eq!(result.name, None);
            assert_eq!(result.status, TerrainSurfaceStatus::NormalizationPending);
            assert_eq!(
                result.normalization,
                PhysicalNameNormalization::CompositeEnumPending
            );
        }
    }

    fn definition(guid: &str, name: Option<&str>) -> ResolvedDefinition {
        ResolvedDefinition {
            guid: guid.into(),
            name: "synthetic".into(),
            kind: format!("{LANDSCAPE_MATERIAL_KIND}, Assembly-CSharp"),
            legacy_id: None,
            prefab_path: None,
            texture_path: None,
            mask_path: None,
            physics_material: name.map(str::to_owned),
            rubble_destroy: false,
        }
    }
    fn tile(coord: [i32; 2], guids: &[Option<&str>]) -> TileDefinition {
        TileDefinition {
            coord,
            material_guids: guids.iter().map(|guid| guid.map(str::to_owned)).collect(),
        }
    }
    fn splat(coord: [i32; 2], weights: [u8; 8]) -> SplatmapTile {
        SplatmapTile {
            coord,
            weights: vec![weights; CELL_COUNT],
        }
    }

    #[test]
    fn weights_keep_axes_order_and_strict_ties_including_all_zero() {
        let tiles = [tile([0, 0], &[Some(GRASS), Some(STONE)])];
        let materials = [
            definition(GRASS, Some("Grass")),
            definition(STONE, Some("CONCRETE_STATIC")),
        ];
        let mut splats = [splat([0, 0], [0; 8])];
        splats[0].weights[3 * 256 + 2] = [1, 200, 0, 0, 0, 0, 0, 0];
        splats[0].weights[2 * 256 + 3] = [200, 1, 0, 0, 0, 0, 0, 0];
        splats[0].weights[4] = [20, 20, 0, 0, 0, 0, 0, 0];
        let surfaces = TerrainSurfaces::new(&tiles, &splats, &materials).unwrap();
        let sample = surfaces.sample([8.0, 12.0]).unwrap();
        assert_eq!(sample.cell_xz, [2, 3]);
        assert_eq!(sample.sdk_splatmap_coord, [3, 2]);
        assert_eq!(sample.raw_weights, Some([1, 200, 0, 0, 0, 0, 0, 0]));
        assert_eq!(sample.selected_layer, Some(1));
        assert_eq!(sample.source_physical_name, Some("Concrete"));
        assert_eq!(
            surfaces.sample([12.0, 8.0]).unwrap().material_guid,
            Some(GRASS)
        );
        for cell in [[4, 0], [0, 0]] {
            let sample = surfaces.sample_cell([0, 0], cell).unwrap();
            assert_eq!(sample.selected_layer, Some(0));
            assert_eq!(sample.source_physical_name, Some("Grass"));
        }
        let summary = surfaces.tile_summaries().next().unwrap();
        assert_eq!(summary.material_guids, tiles[0].material_guids);
        assert_eq!(summary.raw_weight_cells, 65536);
        assert_eq!(summary.context, SOURCE_LAYER_CONTEXT);
        let json = serde_json::to_value(sample).unwrap();
        assert_eq!(json["status"], "source_physical_name");
        assert!(json.get("weights").is_none());
    }

    #[test]
    fn negative_coordinates_tile_edges_and_floor_do_not_wrap() {
        let coords = [[-1, -1], [0, -1], [-1, 0], [0, 0], [1, 0]];
        let tiles: Vec<_> = coords
            .into_iter()
            .map(|coord| tile(coord, &[Some(GRASS)]))
            .collect();
        let splats: Vec<_> = coords
            .into_iter()
            .map(|coord| splat(coord, [1, 0, 0, 0, 0, 0, 0, 0]))
            .collect();
        let materials = [definition(GRASS, Some("Grass"))];
        let surfaces = TerrainSurfaces::new(&tiles, &splats, &materials).unwrap();
        for (world, expected_tile, expected_cell) in [
            ([-0.001, -0.001], [-1, -1], [255, 255]),
            ([-1024.0, -1024.0], [-1, -1], [0, 0]),
            ([0.0, -4.0], [0, -1], [0, 255]),
            ([-4.0, 0.0], [-1, 0], [255, 0]),
            ([1023.999, 0.0], [0, 0], [255, 0]),
            ([1024.0, 0.0], [1, 0], [0, 0]),
            ([-f32::EPSILON, 0.0], [-1, 0], [255, 0]),
            ([-0.0, 0.0], [0, 0], [0, 0]),
        ] {
            let sample = surfaces.sample(world).unwrap();
            assert_eq!(sample.tile_coord, expected_tile);
            assert_eq!(sample.cell_xz, expected_cell);
            assert_eq!(sample.status, TerrainSurfaceStatus::SourcePhysicalName);
        }
    }

    #[test]
    fn missing_tile_splats_layers_nulls_and_materials_are_distinct_without_fallback() {
        let tiles = [
            tile([0, 0], &[Some(GRASS), None]),
            tile([1, 0], &[Some(STONE)]),
        ];
        let mut splats = [splat([0, 0], [0; 8])];
        splats[0].weights[0] = [10, 20, 0, 0, 0, 0, 0, 0];
        splats[0].weights[1] = [10, 0, 30, 0, 0, 0, 0, 0];
        let surfaces = TerrainSurfaces::new(&tiles, &splats, &[]).unwrap();
        assert_eq!(
            surfaces.sample_cell([0, 0], [0, 0]).unwrap().status,
            TerrainSurfaceStatus::AuthoredNullGuid
        );
        assert_eq!(
            surfaces.sample_cell([0, 0], [1, 0]).unwrap().status,
            TerrainSurfaceStatus::MissingAuthoredLayer
        );
        let missing = surfaces.sample_cell([0, 0], [2, 0]).unwrap();
        assert_eq!(
            missing.status,
            TerrainSurfaceStatus::MissingLandscapeMaterial
        );
        assert_eq!(missing.material_guid, Some(GRASS));
        assert_eq!(missing.selected_layer, Some(0));
        assert_eq!(
            surfaces.sample([1024.0, 0.0]).unwrap().status,
            TerrainSurfaceStatus::MissingSplatmap
        );
        assert_eq!(
            surfaces.sample([2048.0, 0.0]).unwrap().status,
            TerrainSurfaceStatus::MissingTileDefinition
        );
        assert_eq!(
            surfaces.tile_summaries().nth(1).unwrap().raw_weight_cells,
            0
        );
        assert!(TerrainSurfaces::new(&[tile([2, 0], &[])], &[], &[]).is_ok());
    }

    #[test]
    fn physical_names_keep_case_null_empty_raw_and_legacy_default_semantics() {
        for (raw, expected, status, normalization) in [
            (
                None,
                None,
                TerrainSurfaceStatus::MissingPhysicsMaterialName,
                PhysicalNameNormalization::MissingProperty,
            ),
            (
                Some(""),
                Some(""),
                TerrainSurfaceStatus::EmptyPhysicsMaterialName,
                PhysicalNameNormalization::EmptyProperty,
            ),
            (
                Some("NONE"),
                None,
                TerrainSurfaceStatus::LegacyNoPhysicalName,
                PhysicalNameNormalization::LegacyEnumName,
            ),
            (
                Some("  +21  "),
                Some("Sand"),
                TerrainSurfaceStatus::SourcePhysicalName,
                PhysicalNameNormalization::LegacyInteger,
            ),
            (
                Some("-1"),
                None,
                TerrainSurfaceStatus::LegacyNoPhysicalName,
                PhysicalNameNormalization::LegacyInteger,
            ),
            (
                Some("2147483647"),
                None,
                TerrainSurfaceStatus::LegacyNoPhysicalName,
                PhysicalNameNormalization::LegacyInteger,
            ),
            (
                Some("cloth_dynamic"),
                Some("cloth_dynamic"),
                TerrainSurfaceStatus::SourcePhysicalName,
                PhysicalNameNormalization::AuthoredName,
            ),
            (
                Some(" My Surface "),
                Some(" My Surface "),
                TerrainSurfaceStatus::SourcePhysicalName,
                PhysicalNameNormalization::AuthoredName,
            ),
            (
                Some("  "),
                Some("  "),
                TerrainSurfaceStatus::SourcePhysicalName,
                PhysicalNameNormalization::AuthoredName,
            ),
            (
                Some("CLOTH_DYNAMIC, TILE_STATIC"),
                None,
                TerrainSurfaceStatus::NormalizationPending,
                PhysicalNameNormalization::CompositeEnumPending,
            ),
        ] {
            let material = normalize_name(raw);
            assert_eq!(material.raw, raw);
            assert_eq!(material.name, expected);
            assert_eq!(material.status, status);
            assert_eq!(material.normalization, normalization);
        }
        let expected = [
            None,
            Some("Cloth"),
            Some("Cloth"),
            Some("Tile"),
            Some("Tile"),
            Some("Concrete"),
            Some("Concrete"),
            Some("Flesh"),
            Some("Gravel"),
            Some("Gravel"),
            Some("Metal"),
            Some("Metal"),
            Some("Metal"),
            Some("Wood"),
            Some("Wood"),
            Some("Foliage"),
            Some("Foliage"),
            Some("Snow"),
            Some("Ice"),
            Some("Water"),
            Some("Alien"),
            Some("Sand"),
        ];
        for (id, name) in LEGACY_NAMES.iter().enumerate() {
            assert_eq!(normalize_name(Some(name)).name, expected[id]);
            assert_eq!(normalize_name(Some(&id.to_string())).name, expected[id]);
        }
    }

    #[test]
    fn constructor_checks_shapes_duplicates_guids_and_text_before_sampling() {
        let base = tile([0, 0], &[Some(GRASS)]);
        let splats = [splat([0, 0], [0; 8])];
        let mut object = definition(GRASS, Some("ignored"));
        object.kind = "Large".into();
        let material = definition(GRASS, None);
        assert!(
            TerrainSurfaces::new(
                std::slice::from_ref(&base),
                &splats,
                &[object.clone(), material.clone()]
            )
            .is_ok()
        );
        let materials = [object];
        let tiles = [base.clone()];
        let surfaces = TerrainSurfaces::new(&tiles, &splats, &materials).unwrap();
        assert_eq!(
            surfaces.sample([0.0, 0.0]).unwrap().status,
            TerrainSurfaceStatus::MissingLandscapeMaterial
        );
        assert!(TerrainSurfaces::new(&[base.clone(), base.clone()], &[], &[]).is_err());
        assert!(TerrainSurfaces::new(&[], &splats, &[]).is_err());
        assert!(
            TerrainSurfaces::new(
                std::slice::from_ref(&base),
                &[splats[0].clone(), splats[0].clone()],
                &[]
            )
            .is_err()
        );
        assert!(
            TerrainSurfaces::new(
                std::slice::from_ref(&base),
                &[SplatmapTile {
                    coord: [0, 0],
                    weights: vec![]
                }],
                &[]
            )
            .is_err()
        );
        assert!(TerrainSurfaces::new(&[tile([0, 0], &[Some(GRASS); 9])], &[], &[]).is_err());
        assert!(
            TerrainSurfaces::new(
                &[tile([0, 0], &[Some("00000000000000000000000000000000")])],
                &[],
                &[]
            )
            .is_err()
        );
        assert!(TerrainSurfaces::new(&[tile([0, 0], &[Some("bad")])], &[], &[]).is_err());
        let mut uppercase = material.clone();
        uppercase.guid = GRASS.to_ascii_uppercase();
        assert!(TerrainSurfaces::new(&[], &[], &[material, uppercase]).is_err());
        assert!(
            TerrainSurfaces::new(&[], &[], &[definition(GRASS, Some(&"x".repeat(1025)))]).is_err()
        );
        assert!(TerrainSurfaces::new(&[], &[], &[definition(GRASS, Some("bad\0name"))]).is_err());
        let uppercase_tiles = [tile([0, 0], &[Some(&GRASS.to_ascii_uppercase())])];
        let materials = [definition(GRASS, Some("Grass"))];
        let surfaces = TerrainSurfaces::new(&uppercase_tiles, &splats, &materials).unwrap();
        assert_eq!(
            surfaces.sample([0.0, 0.0]).unwrap().source_physical_name,
            Some("Grass")
        );
    }

    #[test]
    fn collection_and_coordinate_budgets_reject_before_unchecked_casts_or_indices() {
        assert!(TerrainSurfaces::new(&vec![tile([0, 0], &[]); 65], &[], &[]).is_err());
        assert!(
            TerrainSurfaces::new(
                &[],
                &vec![
                    SplatmapTile {
                        coord: [0, 0],
                        weights: vec![]
                    };
                    65
                ],
                &[]
            )
            .is_err()
        );
        assert!(TerrainSurfaces::new(&[], &[], &vec![definition(GRASS, None); 4097]).is_err());
        assert_eq!(
            MAX_TILES * CELL_COUNT * SPLATMAP_LAYERS,
            MAX_BORROWED_SPLAT_BYTES
        );
        let surfaces = TerrainSurfaces::new(&[], &[], &[]).unwrap();
        for world in [
            [f32::NAN, 0.0],
            [0.0, f32::INFINITY],
            [f32::NEG_INFINITY, 0.0],
            [f32::MAX, 0.0],
            [-f32::MAX, 0.0],
            [2147483648.0 * 1024.0, 0.0],
        ] {
            assert!(surfaces.sample(world).is_err());
        }
        assert!(surfaces.sample_cell([0, 0], [256, 0]).is_err());
        assert!(surfaces.sample_cell([0, 0], [0, usize::MAX]).is_err());
        assert_eq!(
            surfaces
                .sample([i32::MIN as f32 * 1024.0, 0.0])
                .unwrap()
                .status,
            TerrainSurfaceStatus::MissingTileDefinition
        );
    }
}
