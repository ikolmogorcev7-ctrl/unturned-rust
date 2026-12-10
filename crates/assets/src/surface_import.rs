//! Callable source metadata import for the existing Tutorial slice. This is not
//! a persisted scene schema or an audio/physics runtime surface resolver.
use crate::{
    bundle::{
        BundleReader,
        surfaces::{ColliderSurface, MaterialStatus},
    },
    cache::SourceFile,
    import_map, registry, source_io,
    terrain_effective::{
        DEFAULT_MATERIAL_GUID, EditorContext, EffectiveTerrainStatus, Holiday, TerrainContext,
        TerrainEffective,
    },
    terrain_surfaces::{
        PhysicalNameNormalization, SOURCE_LAYER_CONTEXT, TerrainSurfaceSample,
        TerrainSurfaceStatus, TerrainSurfaces,
    },
};
pub mod effective;
use effective::{EffectiveTerrainReport, OwnedMaterialRedirects};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::Path,
};

const MAX_REPORT_BYTES: usize = 8 * 1024 * 1024;
#[derive(Debug, Serialize)]
pub struct PrefabSurfaceImport {
    pub asset_guid: String,
    pub asset_name: String,
    pub prefab_path: String,
    pub box_count: usize,
    pub triangle_count: usize,
    pub ladder_query_volumes: usize,
    pub use_placement_scale: bool,
    pub import_diagnostics: Vec<String>,
    pub collider_surfaces: Vec<ColliderSurface>,
    pub collider_queries: Vec<crate::bundle::surfaces::query::ColliderQueryRecord>,
}
#[derive(Debug, Serialize)]
pub struct TerrainMaterialSource {
    pub guid: String,
    pub asset_name: String,
    pub raw_physics_material: Option<String>,
    pub source: SourceFile,
    pub redirects: OwnedMaterialRedirects,
}
fn definition_guid(bytes: &[u8]) -> Result<Option<String>, String> {
    let text = std::str::from_utf8(bytes).map_err(|error| error.to_string())?;
    let document = native_dat::parse(text.trim_start_matches('\u{feff}'))
        .map_err(|error| error.to_string())?;
    let raw = document
        .root
        .get("Metadata")
        .and_then(native_dat::Value::as_object)
        .and_then(|metadata| metadata.get_str("GUID"))
        .or_else(|| document.root.get_str("GUID"));
    raw.map(|raw| {
        crate::source::canonical_guid(raw).ok_or_else(|| "Invalid source definition GUID".into())
    })
    .transpose()
}
#[derive(Debug, Serialize)]
pub struct SurfaceInstance {
    pub instance_id: u32,
    pub asset_guid: String,
    pub unity_position: [f32; 3],
    pub unity_euler_degrees: [f32; 3],
    pub source_scale: [f32; 3],
}
#[derive(Debug, Serialize)]
pub struct TerrainSurfacePoint {
    pub unity_world_xz: [f32; 2],
    pub selection: OwnedTerrainSelection,
}
#[derive(Debug, Serialize)]
pub struct OwnedTerrainSelection {
    pub context: &'static str,
    pub tile_coord: [i32; 2],
    pub cell_xz: [usize; 2],
    pub sdk_splatmap_coord: [usize; 2],
    pub raw_weights: Option<[u8; 8]>,
    pub selected_layer: Option<usize>,
    pub selected_weight: Option<u8>,
    pub material_guid: Option<String>,
    pub raw_physics_material: Option<String>,
    pub source_physical_name: Option<String>,
    pub normalization: Option<PhysicalNameNormalization>,
    pub status: TerrainSurfaceStatus,
}
impl From<TerrainSurfaceSample<'_>> for OwnedTerrainSelection {
    fn from(sample: TerrainSurfaceSample<'_>) -> Self {
        Self {
            context: sample.context,
            tile_coord: sample.tile_coord,
            cell_xz: sample.cell_xz,
            sdk_splatmap_coord: sample.sdk_splatmap_coord,
            raw_weights: sample.raw_weights,
            selected_layer: sample.selected_layer,
            selected_weight: sample.selected_weight,
            material_guid: sample.material_guid.map(str::to_owned),
            raw_physics_material: sample.raw_physics_material.map(str::to_owned),
            source_physical_name: sample.source_physical_name.map(str::to_owned),
            normalization: sample.normalization,
            status: sample.status,
        }
    }
}
#[derive(Debug, Serialize)]
pub struct OwnedTerrainTile {
    pub context: &'static str,
    pub coord: [i32; 2],
    pub material_guids: Vec<Option<String>>,
    pub splatmap_present: bool,
    pub raw_weight_cells: usize,
    pub resolution: usize,
    pub layers_per_cell: usize,
    pub raw_weight_layout: &'static str,
}
#[derive(Debug, Serialize)]
pub struct TutorialSurfaceImport {
    pub schema: u32,
    pub scope: &'static str,
    pub sdk_revision: &'static str,
    pub source_version: String,
    pub rights_status: &'static str,
    pub sources_verified_unchanged: bool,
    /// Full compressed container fingerprint scopes every logical collider/material ID.
    pub container: SourceFile,
    pub sources: Vec<SourceFile>,
    pub collision_range_space: &'static str,
    pub terrain_context: &'static str,
    pub tag_catalog: crate::bundle::surfaces::tags::TagCatalog,
    pub effective_terrain: Option<EffectiveTerrainReport>,
    pub prefab_surfaces: Vec<PrefabSurfaceImport>,
    pub instances: Vec<SurfaceInstance>,
    pub terrain_tiles: Vec<OwnedTerrainTile>,
    pub terrain_materials: Vec<TerrainMaterialSource>,
    pub terrain_points: Vec<TerrainSurfacePoint>,
    pub source_surface_names: Vec<String>,
    pub blockers: Vec<String>,
}
struct MetadataBudget {
    remaining: usize,
}
impl Write for MetadataBudget {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::Error::other(
                "Tutorial surface serialized/work budget exceeds8MiB",
            ));
        }
        self.remaining -= bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl MetadataBudget {
    fn charge(&mut self, value: &impl Serialize) -> Result<(), String> {
        serde_json::to_writer(self, value).map_err(|error| error.to_string())
    }
}

/// Import the same inclusive 256m patch and selected prefab types as the legacy
/// preview. Collider ranges index ImportedPrefab arrays, not SceneCache world
/// contacts; a future adapter must carry them through placement/box triangulation.
pub fn import_tutorial_surfaces(
    installation: &Path,
    scratch: &Path,
    source_version: &str,
) -> Result<TutorialSurfaceImport, String> {
    import_tutorial_surfaces_inner(installation, scratch, source_version, None)
}
/// Separate explicit scenario. This does not infer a holiday from the date or
/// claim that source GameObject flags equal the runtime state after SDK repair.
pub fn import_tutorial_surfaces_with_context(
    installation: &Path,
    scratch: &Path,
    source_version: &str,
    context: TerrainContext<'_>,
) -> Result<TutorialSurfaceImport, String> {
    import_tutorial_surfaces_inner(installation, scratch, source_version, Some(context))
}
fn import_tutorial_surfaces_inner(
    installation: &Path,
    scratch: &Path,
    source_version: &str,
    context: Option<TerrainContext<'_>>,
) -> Result<TutorialSurfaceImport, String> {
    // This source harness proves the TASKS normal-runtime scenario. Holiday
    // or editor sessions must pass a complete definition catalog to the pure
    // TerrainEffective API; do not turn an unscanned installed target into a
    // misleading missing-target report.
    if let Some(context) = context
        && (context.should_use_holiday_redirects
            || context.holiday != Holiday::None
            || !matches!(context.editor, EditorContext::Disabled))
    {
        return Err("Tutorial file harness supports only explicit normal runtime/no-holiday/no-editor; use TerrainEffective with complete caller-supplied target definitions for other contexts".into());
    }
    if source_version.is_empty() || source_version.len() > 256 {
        return Err("Surface source version requires1..256bytes".into());
    }
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Surface scratch must be outside original installation".into());
    }
    let map = source_io::checked_input(&root, "Maps/Tutorial")?;
    let input = import_map::load_tutorial(&map).map_err(|error| error.to_string())?;
    let [columns, rows] = input.terrain.dimensions;
    let point_count = columns
        .checked_mul(rows)
        .filter(|count| *count <= 8192)
        .ok_or("Surface sampling exceeds8192patch points")?;
    if columns == 0 || rows == 0 {
        return Err("Empty Tutorial terrain patch".into());
    }
    let min = input.terrain.origin;
    let max = [
        min[0] + (columns - 1) as f32 * input.terrain.spacing,
        min[1] + (rows - 1) as f32 * input.terrain.spacing,
    ];
    let mut selected = Vec::new();
    for placement in input.placements.objects.iter().filter(|placement| {
        (min[0]..=max[0]).contains(&placement.point[0])
            && (min[1]..=max[1]).contains(&placement.point[2])
    }) {
        if selected.len() == 4096 {
            return Err("Surface slice exceeds4096 object instances before retention".into());
        }
        selected.push(placement);
    }
    let mut guids = BTreeSet::new();
    for placement in &selected {
        guids.insert(
            placement
                .guid
                .clone()
                .ok_or("Selected surface placement has no GUID")?,
        );
    }
    let object_guids = guids.clone();
    if object_guids.len() > 128 {
        return Err("Surface slice exceeds128 prefabs".into());
    }
    guids.extend(
        input
            .tiles
            .iter()
            .flat_map(|tile| tile.material_guids.iter().flatten().cloned()),
    );
    if context.is_some()
        && input
            .tiles
            .iter()
            .any(|tile| tile.material_guids.is_empty())
    {
        guids.insert(DEFAULT_MATERIAL_GUID.into());
    }
    let registry =
        registry::resolve_tutorial_definitions(&root, &guids.into_iter().collect::<Vec<_>>())
            .map_err(|error| error.to_string())?;
    let terrain = TerrainSurfaces::new(&input.tiles, &input.splatmaps, &registry.assets)
        .map_err(|error| error.to_string())?;
    let mut definition_sources = BTreeMap::new();
    let mut budget = MetadataBudget {
        remaining: MAX_REPORT_BYTES,
    };
    let landscape_guids: BTreeSet<_> = registry
        .assets
        .iter()
        .filter(|d| d.kind.split(',').next() == Some("SDG.Unturned.LandscapeMaterialAsset"))
        .map(|d| d.guid.as_str())
        .collect();
    let mut definition_redirects = BTreeMap::new();
    let mut definition_bytes = 0_u64;
    if registry.sources.len() > 4096 {
        return Err("Surface definition provenance exceeds4096files".into());
    }
    for source in &registry.sources {
        definition_bytes = definition_bytes
            .checked_add(source.bytes)
            .filter(|bytes| *bytes <= 32 * 1024 * 1024)
            .ok_or("Surface definition provenance read exceeds32MiB")?;
        let bytes = import_map::read_regular_file(&root, &source.path, 1024 * 1024)
            .map_err(|error| error.to_string())?;
        if format!("{:x}", Sha256::digest(&bytes)) != source.sha256 {
            return Err("Definition changed before surface provenance binding".into());
        }
        if let Some(guid) = definition_guid(&bytes)? {
            if landscape_guids.contains(guid.as_str()) {
                let redirects = effective::parse_redirects(&bytes)?;
                budget.charge(&redirects)?;
                definition_redirects.insert(guid.clone(), redirects);
            }
            if definition_sources.insert(guid, source.clone()).is_some() {
                return Err("Duplicate GUID in surface definition provenance".into());
            }
        }
    }
    let mut terrain_materials = Vec::new();
    for definition in registry.assets.iter().filter(|definition| {
        definition.kind.split(',').next() == Some("SDG.Unturned.LandscapeMaterialAsset")
    }) {
        let material = TerrainMaterialSource {
            guid: definition.guid.clone(),
            asset_name: definition.name.clone(),
            raw_physics_material: definition.physics_material.clone(),
            source: definition_sources
                .get(&definition.guid)
                .ok_or("Landscape material source GUID not uniquely bound")?
                .clone(),
            redirects: definition_redirects
                .remove(&definition.guid)
                .ok_or("Terrain definition redirect facts unavailable")?,
        };
        budget.charge(&material)?;
        terrain_materials.push(material);
    }
    let container = source_io::fingerprint(&root, "Bundles/core.masterbundle", 512 * 1024 * 1024)?;
    let tags = source_io::fingerprint(&root, "Unturned_Data/globalgamemanagers", 8 * 1024 * 1024)?;
    crate::bundle::verify_ladder_contract(&source_io::checked_input(&root, &tags.path)?)?;
    let tag_catalog = crate::bundle::surfaces::tags::read_tag_catalog(&source_io::checked_input(
        &root, &tags.path,
    )?)?;
    let mut reader =
        BundleReader::open(&source_io::checked_input(&root, &container.path)?, &scratch)?;
    let definitions: BTreeMap<_, _> = registry
        .assets
        .iter()
        .map(|definition| (definition.guid.as_str(), definition))
        .collect();
    let mut prefabs = Vec::new();
    let mut blockers = BTreeSet::new();
    let mut names = BTreeSet::new();
    for guid in object_guids {
        let definition = definitions
            .get(guid.as_str())
            .ok_or("Selected prefab definition unavailable")?;
        let path = definition
            .prefab_path
            .as_deref()
            .ok_or("Selected surface object lacks prefab path")?;
        let mut prefab = reader.import_level_object_prefab(path, definition.rubble_destroy)?;
        for surface in &mut prefab.collider_queries {
            surface.query.bind_tags(&tag_catalog);
        }
        for surface in &prefab.collider_queries {
            use crate::bundle::surfaces::{
                query::{FactStatus, HierarchyStatus, ReferenceStatus},
                tags::TagNameStatus,
            };
            let query = &surface.query;
            if query.owner.status != ReferenceStatus::Resolved
                || query.owner_matches_traversed_game_object != Some(true)
                || query.layer.status != FactStatus::Present
                || query.tag_id.status != FactStatus::Present
                || query.is_trigger.status != FactStatus::Present
                || query.enabled.status != FactStatus::Present
                || !matches!(
                    query.tag_name.status,
                    TagNameStatus::BuiltIn | TagNameStatus::InstalledCustom
                )
                || query.hierarchy.status != HierarchyStatus::CompleteToPrefabRoot
                || query.hierarchy.authored_active_in_prefab.is_none()
            {
                blockers.insert(format!("{} collider{}: source query facts incomplete; inspect owner/raw flags/hierarchy",definition.name,surface.collider.path_id));
            }
        }
        for surface in &prefab.collider_surfaces {
            if let Some(name) = &surface.material.name {
                names.insert(name.clone());
            }
            if !matches!(
                surface.material.status,
                MaterialStatus::Resolved | MaterialStatus::AuthoredNull
            ) {
                blockers.insert(format!(
                    "{} collider{}: {:?}: {}",
                    definition.name,
                    surface.collider.path_id,
                    surface.material.status,
                    surface
                        .material
                        .diagnostic
                        .as_deref()
                        .unwrap_or("unresolved source material")
                ));
            }
        }
        let record = PrefabSurfaceImport {
            asset_guid: guid,
            asset_name: definition.name.clone(),
            prefab_path: path.into(),
            box_count: prefab.boxes.len(),
            triangle_count: prefab.triangles.len(),
            ladder_query_volumes: prefab.ladders.len(),
            use_placement_scale: prefab.use_placement_scale,
            import_diagnostics: prefab.diagnostics,
            collider_surfaces: prefab.collider_surfaces,
            collider_queries: prefab.collider_queries,
        };
        budget.charge(&record)?;
        prefabs.push(record);
    }
    let mut instances = Vec::new();
    for placement in selected {
        let record = SurfaceInstance {
            instance_id: placement.instance_id,
            asset_guid: placement
                .guid
                .clone()
                .ok_or("Selected placement GUID disappeared")?,
            unity_position: placement.point,
            unity_euler_degrees: placement.euler_degrees,
            source_scale: placement.scale,
        };
        budget.charge(&record)?;
        instances.push(record);
    }
    let mut terrain_tiles = Vec::new();
    for tile in terrain.tile_summaries() {
        budget.charge(&tile)?;
        terrain_tiles.push(OwnedTerrainTile {
            context: tile.context,
            coord: tile.coord,
            material_guids: tile.material_guids.to_vec(),
            splatmap_present: tile.splatmap_present,
            raw_weight_cells: tile.raw_weight_cells,
            resolution: tile.resolution,
            layers_per_cell: tile.layers_per_cell,
            raw_weight_layout: tile.raw_weight_layout,
        });
    }
    let mut terrain_points = Vec::new();
    for z in 0..rows {
        for x in 0..columns {
            let world = [
                min[0] + x as f32 * input.terrain.spacing,
                min[1] + z as f32 * input.terrain.spacing,
            ];
            let sample = terrain.sample(world).map_err(|error| error.to_string())?;
            budget.charge(&sample)?;
            if let Some(name) = sample.source_physical_name {
                names.insert(name.into());
            }
            if !matches!(
                sample.status,
                TerrainSurfaceStatus::SourcePhysicalName
                    | TerrainSurfaceStatus::LegacyNoPhysicalName
                    | TerrainSurfaceStatus::EmptyPhysicsMaterialName
            ) {
                blockers.insert(format!(
                    "terrain tile{:?} layer{:?}: {:?}",
                    sample.tile_coord, sample.selected_layer, sample.status
                ));
            }
            let record = TerrainSurfacePoint {
                unity_world_xz: world,
                selection: sample.into(),
            };
            terrain_points.push(record);
        }
    }
    if terrain_points.len() != point_count {
        return Err("Surface terrain point count changed".into());
    }
    let effective_terrain = if let Some(context) = context {
        let redirects: Vec<_> = terrain_materials
            .iter()
            .map(TerrainMaterialSource::redirects)
            .collect();
        let effective = TerrainEffective::new(
            &input.tiles,
            &input.splatmaps,
            &registry.assets,
            &redirects,
            context,
        )
        .map_err(|e| e.to_string())?;
        let mut layers = Vec::new();
        for tile in &input.tiles {
            for layer in 0..8 {
                let resolved = effective
                    .resolve_layer(tile.coord, layer)
                    .map_err(|e| e.to_string())?;
                budget.charge(&resolved)?;
                if !matches!(
                    resolved.status,
                    EffectiveTerrainStatus::Resolved
                        | EffectiveTerrainStatus::ResolvedNoPhysicalName
                ) {
                    blockers.insert(format!(
                        "effective terrain tile{:?} layer{layer}: {:?}: {}",
                        tile.coord,
                        resolved.status,
                        resolved.diagnostic.unwrap_or("unresolved explicit context")
                    ));
                }
                layers.push(resolved.into());
            }
        }
        Some(EffectiveTerrainReport {
            context: context.summary(),
            selection_link: "terrain_points.selection.tile_coord/selected_layer -> effective_terrain.layers.tile_coord/layer",
            layers,
        })
    } else {
        None
    };
    let mut sources = input.sources;
    sources.extend(registry.sources);
    sources.push(container.clone());
    sources.push(tags);
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    if sources.len() > 4096 {
        return Err("Surface provenance exceeds4096files".into());
    }
    let mut paths = BTreeSet::new();
    for source in &sources {
        if !paths.insert(&source.path) {
            return Err("Duplicate source provenance path".into());
        }
        let after = source_io::fingerprint(&root, &source.path, 512 * 1024 * 1024)?;
        if after.sha256 != source.sha256 || after.bytes != source.bytes {
            return Err(format!(
                "Source changed during surface import: {}",
                source.path
            ));
        }
    }
    let report = TutorialSurfaceImport {
        schema: 2,
        scope: "Tutorial_source_physical_surfaces_metadata_not_runtime_cache",
        sdk_revision: "c8f74c43e229e0510f246b17c0650c050ae0d203",
        source_version: source_version.into(),
        rights_status: "not_assessed-local-audit-only",
        sources_verified_unchanged: true,
        container,
        sources,
        collision_range_space: "ImportedPrefab boxes/triangles before map placement and rotated-box-to-world-triangle conversion",
        terrain_context: SOURCE_LAYER_CONTEXT,
        tag_catalog,
        effective_terrain,
        prefab_surfaces: prefabs,
        instances,
        terrain_tiles,
        terrain_materials,
        terrain_points,
        source_surface_names: names.into_iter().collect(),
        blockers: blockers.into_iter().collect(),
    };
    MetadataBudget {
        remaining: MAX_REPORT_BYTES,
    }
    .charge(&report)?;
    Ok(report)
}
/// Opt-in publication for harnesses and future CLI routing owned by Agent1.
pub fn write_tutorial_surface_report(
    installation: &Path,
    scratch: &Path,
    output: &Path,
    source_version: &str,
) -> Result<TutorialSurfaceImport, String> {
    let root = source_io::plain_directory(installation)?;
    let output = source_io::checked_output(&root, output)?;
    let report = import_tutorial_surfaces(&root, scratch, source_version)?;
    source_io::save_json_new(&report, &root, &output, MAX_REPORT_BYTES)?;
    Ok(report)
}
/// Opt-in publication of the separate explicit effective terrain scenario.
pub fn write_tutorial_surface_report_with_context(
    installation: &Path,
    scratch: &Path,
    output: &Path,
    source_version: &str,
    context: TerrainContext<'_>,
) -> Result<TutorialSurfaceImport, String> {
    let root = source_io::plain_directory(installation)?;
    let output = source_io::checked_output(&root, output)?;
    let report = import_tutorial_surfaces_with_context(&root, scratch, source_version, context)?;
    source_io::save_json_new(&report, &root, &output, MAX_REPORT_BYTES)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_harness_refuses_unscanned_seasonal_context_instead_of_claiming_missing_target() {
        let context = TerrainContext {
            should_use_holiday_redirects: true,
            holiday: Holiday::Christmas,
            editor: EditorContext::Disabled,
        };
        let error = import_tutorial_surfaces_with_context(
            Path::new("missing-synthetic-root"),
            Path::new("scratch"),
            "synthetic",
            context,
        )
        .unwrap_err();
        assert!(error.contains("normal runtime/no-holiday/no-editor"));
        let error = effective::parse_redirects(
            format!("Christmas_Redirect {}\n", "x".repeat(1025)).as_bytes(),
        )
        .unwrap_err();
        assert!(error.contains("1024"));
    }
    #[test]
    fn publication_refuses_source_or_existing_output_before_loading_originals() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("source");
        let scratch = temp.path().join("scratch");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&scratch).unwrap();
        let protected = root.join("keep.json");
        std::fs::write(&protected, b"source").unwrap();
        assert!(write_tutorial_surface_report(&root, &scratch, &protected, "synthetic").is_err());
        assert_eq!(std::fs::read(&protected).unwrap(), b"source");
        let existing = temp.path().join("existing.json");
        std::fs::write(&existing, b"keep").unwrap();
        assert!(write_tutorial_surface_report(&root, &scratch, &existing, "synthetic").is_err());
        assert_eq!(std::fs::read(&existing).unwrap(), b"keep");
        assert!(import_tutorial_surfaces(&root, &root, "synthetic").is_err());
    }
    #[test]
    fn metadata_budget_checks_writes_without_reserving_the_declared_output() {
        let mut budget = MetadataBudget { remaining: 8 };
        assert!(budget.charge(&"0123456789").is_err());
        assert!(budget.remaining <= 8);
        let mut budget = MetadataBudget { remaining: 64 };
        budget.charge(&[0_u8; 8]).unwrap();
        assert!(budget.remaining < 64);
    }
    #[test]
    fn terrain_guid_provenance_handles_both_definition_layouts_without_filename_guessing() {
        let guid = "11111111111111111111111111111111";
        assert_eq!(
            definition_guid(format!("GUID {guid}\n").as_bytes())
                .unwrap()
                .as_deref(),
            Some(guid)
        );
        assert_eq!(
            definition_guid(format!("Metadata\n{{\nGUID {guid}\n}}\n").as_bytes())
                .unwrap()
                .as_deref(),
            Some(guid)
        );
        assert_eq!(
            definition_guid(b"Asset_Bundle_Name core.masterbundle\n").unwrap(),
            None
        );
        assert!(definition_guid(b"GUID invalid\n").is_err());
    }
}
