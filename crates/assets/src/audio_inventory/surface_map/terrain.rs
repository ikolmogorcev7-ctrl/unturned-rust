//! Offline cooking of terrain physical names into a scene-bound native field.
//! Runtime lookup needs neither Unity formats nor source definitions/weights.

mod compiler;

use super::import::{source_catalog, verify_sources, verify_subset};
use crate::{
    cache::{
        SceneCache, SourceFile,
        surfaces::{
            SceneBinding,
            terrain::{MAX_JSON_BYTES, TerrainMaterial, TerrainSurfaces},
        },
    },
    import_map, registry, source_io,
    surface_import::{TerrainMaterialSource, effective::parse_redirects},
    terrain_effective::{
        DEFAULT_MATERIAL_GUID, EffectiveTerrainStatus, TerrainContext, TerrainEffective,
    },
    tutorial::{LANDSCAPE_TILE_SIZE, SPLATMAP_RESOLUTION},
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
};

const SDK: &str = "c8f74c43e229e0510f246b17c0650c050ae0d203";
const LANDSCAPE_KIND: &str = "SDG.Unturned.LandscapeMaterialAsset";
const MAX_DEFINITION_BYTES: u64 = 1024 * 1024;
const MAX_ALL_DEFINITION_BYTES: u64 = 32 * 1024 * 1024;

/// Cook the explicit normal-runtime/no-holiday/no-editor Tutorial scenario.
/// Map inputs must match the scene provenance. Additional semantic dependencies
/// are allowed only for a definition actually requested by authored slots or the
/// SDK's omitted-slot0 constructor default. All inputs are rehashed before/after.
pub fn import_tutorial_terrain(
    installation: &Path,
    scene_bytes: &[u8],
) -> Result<TerrainSurfaces, String> {
    let root = source_io::plain_directory(installation)?;
    let binding = SceneBinding::from_cache_bytes(scene_bytes)?;
    if binding.map() != "Tutorial" || binding.sdk_revision() != SDK {
        return Err("Terrain surface cooking requires the pinned Tutorial scene".into());
    }
    let SceneCache {
        sources: scene_sources,
        ..
    } = serde_json::from_slice(scene_bytes).map_err(text_error)?;
    let expected = source_catalog(&scene_sources)?;
    verify_sources(&root, &expected)?;
    let input = import_map::load_tutorial(&source_io::checked_input(&root, "Maps/Tutorial")?)
        .map_err(text_error)?;
    verify_subset(&expected, &input.sources)?;
    let mut requested = BTreeSet::new();
    for tile in &input.tiles {
        for guid in tile.material_guids.iter().flatten() {
            requested.insert(
                crate::source::canonical_guid(guid).ok_or("Invalid authored terrain GUID")?,
            );
        }
        if tile.material_guids.is_empty() {
            requested.insert(DEFAULT_MATERIAL_GUID.into());
        }
    }
    if requested.len() > 4096 {
        return Err("Terrain material request exceeds4096definitions".into());
    }
    let registry = registry::resolve_tutorial_definitions(
        &root,
        &requested.iter().cloned().collect::<Vec<_>>(),
    )
    .map_err(text_error)?;
    let registry_catalog = source_catalog(&registry.sources)?;
    verify_sources(&root, &registry_catalog)?;
    let mut definition_sources = BTreeMap::new();
    let mut redirects = BTreeMap::new();
    let mut read_bytes = 0u64;
    for source in &registry.sources {
        read_bytes = read_bytes
            .checked_add(source.bytes)
            .filter(|&bytes| bytes <= MAX_ALL_DEFINITION_BYTES)
            .ok_or("Terrain definition reads exceed32MiB")?;
        let bytes = import_map::read_regular_file(&root, &source.path, MAX_DEFINITION_BYTES)
            .map_err(text_error)?;
        if format!("{:x}", Sha256::digest(&bytes)) != source.sha256 {
            return Err("Terrain definition changed before parsed provenance binding".into());
        }
        let guid = definition_guid(&bytes)?;
        verify_definition_input(&expected, source, guid.as_deref(), &requested)?;
        if let Some(guid) = guid {
            if definition_sources
                .insert(guid.clone(), source.clone())
                .is_some()
            {
                return Err("Duplicate terrain definition GUID provenance".into());
            }
            redirects.insert(guid, parse_redirects(&bytes)?);
        }
    }
    let mut material_sources = Vec::new();
    for definition in registry
        .assets
        .iter()
        .filter(|definition| definition.kind.split(',').next() == Some(LANDSCAPE_KIND))
    {
        material_sources.push(TerrainMaterialSource {
            guid: definition.guid.clone(),
            asset_name: definition.name.clone(),
            raw_physics_material: definition.physics_material.clone(),
            source: definition_sources
                .remove(&definition.guid)
                .ok_or("Landscape definition has no verified source file")?,
            redirects: redirects
                .remove(&definition.guid)
                .ok_or("Landscape definition redirect metadata was not parsed")?,
        });
    }
    let dependencies = merge_dependencies(&input.sources, &registry.sources)?;
    let borrowed: Vec<_> = material_sources
        .iter()
        .map(TerrainMaterialSource::redirects)
        .collect();
    let cooked = compiler::compile(
        binding,
        &input.tiles,
        &input.splatmaps,
        &registry.assets,
        &borrowed,
        &dependencies,
    )?;
    // Validate the actual native lookup against the existing source resolver at
    // every source-cell centre. This is bounded offline work, never per frame.
    let reference = TerrainEffective::new(
        &input.tiles,
        &input.splatmaps,
        &registry.assets,
        &borrowed,
        TerrainContext::normal_runtime_no_holiday(),
    )
    .map_err(text_error)?;
    verify_cooked(&cooked, &reference)?;
    verify_sources(&root, &expected)?;
    verify_sources(&root, &source_catalog(&dependencies)?)?;
    Ok(cooked)
}

/// Create-new compact JSON publication. A source-root/existing output is refused
/// before import work, and the same bounded bytes are written without overwrite.
pub fn write_tutorial_terrain(
    installation: &Path,
    scene_bytes: &[u8],
    output: &Path,
) -> Result<TerrainSurfaces, String> {
    let root = source_io::plain_directory(installation)?;
    source_io::checked_output(&root, output)?;
    let cooked = import_tutorial_terrain(&root, scene_bytes)?;
    publish(&root, &cooked, output)?;
    Ok(cooked)
}

fn publish(root: &Path, cooked: &TerrainSurfaces, output: &Path) -> Result<(), String> {
    let output = source_io::checked_output(root, output)?;
    let bytes = cooked.to_json()?;
    if bytes.len() > MAX_JSON_BYTES {
        return Err("Terrain surface JSON exceeds32MiB".into());
    }
    let mut temp =
        tempfile::NamedTempFile::new_in(output.parent().ok_or("Terrain output needs a parent")?)
            .map_err(text_error)?;
    temp.write_all(&bytes).map_err(text_error)?;
    temp.flush().map_err(text_error)?;
    temp.as_file().sync_all().map_err(text_error)?;
    temp.persist_noclobber(output).map_err(text_error)?;
    Ok(())
}

fn definition_guid(bytes: &[u8]) -> Result<Option<String>, String> {
    let text = std::str::from_utf8(bytes).map_err(text_error)?;
    let document = native_dat::parse(text.trim_start_matches('\u{feff}')).map_err(text_error)?;
    let raw = document
        .root
        .get("Metadata")
        .and_then(native_dat::Value::as_object)
        .and_then(|metadata| metadata.get_str("GUID"))
        .or_else(|| document.root.get_str("GUID"));
    raw.map(|raw| {
        crate::source::canonical_guid(raw).ok_or_else(|| "Invalid definition GUID spelling".into())
    })
    .transpose()
}

fn verify_definition_input(
    expected: &BTreeMap<String, &SourceFile>,
    source: &SourceFile,
    guid: Option<&str>,
    requested: &BTreeSet<String>,
) -> Result<(), String> {
    if let Some(previous) = expected.get(&source.path.to_ascii_lowercase()) {
        if source.sha256 != previous.sha256 || source.bytes != previous.bytes {
            return Err("Terrain definition differs from bound scene provenance".into());
        }
    } else if !guid.is_some_and(|guid| requested.contains(guid)) {
        return Err("Additional terrain dependency is not a requested semantic definition".into());
    }
    Ok(())
}

fn merge_dependencies(a: &[SourceFile], b: &[SourceFile]) -> Result<Vec<SourceFile>, String> {
    source_catalog(a)?;
    source_catalog(b)?;
    let mut merged: BTreeMap<String, &SourceFile> = BTreeMap::new();
    for source in a.iter().chain(b) {
        let key = source.path.to_ascii_lowercase();
        if let Some(previous) = merged.get(&key) {
            if previous.path != source.path
                || previous.sha256 != source.sha256
                || previous.bytes != source.bytes
            {
                return Err("Conflicting terrain dependency provenance".into());
            }
        } else {
            merged.insert(key, source);
        }
    }
    let result: Vec<_> = merged.into_values().cloned().collect();
    source_catalog(&result)?;
    Ok(result)
}

fn verify_cooked(cooked: &TerrainSurfaces, reference: &TerrainEffective<'_>) -> Result<(), String> {
    for tile in cooked.tiles() {
        for z in 0..SPLATMAP_RESOLUTION {
            for x in 0..SPLATMAP_RESOLUTION {
                let unity = [
                    tile.coord[0] as f32 * LANDSCAPE_TILE_SIZE + (x as f32 + 0.5) * 4.,
                    tile.coord[1] as f32 * LANDSCAPE_TILE_SIZE + (z as f32 + 0.5) * 4.,
                ];
                let source = reference.sample(unity).map_err(text_error)?;
                let native = cooked.sample_native([unity[0], -unity[1]])?;
                if native.tile != tile.coord || native.cell != [x, z] {
                    return Err(
                        "Native terrain lookup differs from source coordinate convention".into(),
                    );
                }
                let expected_name = (source.status == EffectiveTerrainStatus::Resolved)
                    .then_some(source.effective_physical_name)
                    .flatten();
                let actual_name = match native.material {
                    Some(TerrainMaterial::Resolved { name, .. }) => Some(name.as_str()),
                    Some(TerrainMaterial::Pending { .. }) | None => None,
                };
                if expected_name != actual_name {
                    return Err("Cooked terrain physical name differs from source resolver".into());
                }
                if let Some(TerrainMaterial::Resolved { material_guid, .. }) = native.material {
                    let expected_guid = source
                        .effective_guid
                        .and_then(crate::source::canonical_guid);
                    if expected_guid.as_deref() != Some(material_guid.as_str()) {
                        return Err("Cooked terrain GUID differs from source resolver".into());
                    }
                }
            }
        }
    }
    Ok(())
}

fn text_error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> SourceFile {
        SourceFile {
            path: path.into(),
            sha256: "a".repeat(64),
            bytes: 1,
        }
    }

    #[test]
    fn extra_semantic_dependencies_require_requested_guid_and_existing_sources_cannot_drift() {
        let source = file("material.dat");
        let old = vec![source.clone()];
        let catalog = source_catalog(&old).unwrap();
        let requested = BTreeSet::from([DEFAULT_MATERIAL_GUID.to_string()]);
        assert!(verify_definition_input(&catalog, &source, None, &requested).is_ok());
        let extra = file("extra-default.dat");
        assert!(
            verify_definition_input(&catalog, &extra, Some(DEFAULT_MATERIAL_GUID), &requested)
                .is_ok()
        );
        assert!(verify_definition_input(&catalog, &extra, None, &requested).is_err());
        assert!(
            verify_definition_input(&catalog, &extra, Some("unrequested"), &requested).is_err()
        );
        let mut changed = source.clone();
        changed.bytes = 2;
        assert!(
            verify_definition_input(&catalog, &changed, Some(DEFAULT_MATERIAL_GUID), &requested)
                .is_err()
        );
        assert_eq!(merge_dependencies(&old, &old).unwrap().len(), 1);
        assert!(merge_dependencies(&old, &[changed]).is_err());
        assert!(merge_dependencies(&old, &[file("Material.dat")]).is_err());
    }

    #[test]
    fn definition_identity_uses_dat_metadata_precedence_and_validated_guid() {
        assert_eq!(
            definition_guid(format!("GUID {DEFAULT_MATERIAL_GUID}\n").as_bytes())
                .unwrap()
                .as_deref(),
            Some(DEFAULT_MATERIAL_GUID)
        );
        assert_eq!(definition_guid(format!("Metadata\n{{\nGUID {DEFAULT_MATERIAL_GUID}\n}}\nGUID 11111111111111111111111111111111\n").as_bytes()).unwrap().as_deref(),Some(DEFAULT_MATERIAL_GUID));
        assert_eq!(definition_guid(b"Name Something\n").unwrap(), None);
        assert!(definition_guid(b"GUID wrong\n").is_err());
    }

    #[test]
    #[ignore = "requires explicit original Tutorial root and isolated Agent1 output directories"]
    fn original_terrain_surface_cache_matches_all_source_cells_and_native_patch() {
        use std::{fs, io::Read, path::PathBuf};
        let root = PathBuf::from(
            std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("explicit source root"),
        );
        let scene =
            PathBuf::from(std::env::var_os("UNTURNED_SCENE_CACHE").expect("explicit native scene"));
        let outputs = PathBuf::from(
            std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("isolated Agent1 outputs"),
        );
        let name = std::env::var("UNTURNED_TERRAIN_SURFACE_NAME").expect("create-new cache name");
        assert!(
            !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.ends_with(['.', ' '])
        );
        let mut bytes = Vec::new();
        fs::File::open(&scene)
            .unwrap()
            .take(crate::cache::MAX_CACHE_BYTES + 1)
            .read_to_end(&mut bytes)
            .unwrap();
        let output = outputs.join(name);
        let cooked = write_tutorial_terrain(&root, &bytes, &output).unwrap();
        assert_eq!(
            cooked.binding().scene_sha256(),
            "a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771"
        );
        assert_eq!(cooked.tiles().len(), 4);
        assert!(
            cooked
                .palette()
                .iter()
                .all(|m| matches!(m, TerrainMaterial::Resolved { .. }))
        );
        assert_eq!(
            cooked.tiles().iter().map(|t| t.cells.len()).sum::<usize>(),
            262144
        );
        let saved = fs::read(&output).unwrap();
        let loaded = TerrainSurfaces::from_json(&saved).unwrap();
        assert_eq!(cooked.to_json().unwrap(), loaded.to_json().unwrap());
        assert!(write_tutorial_terrain(&root, &bytes, &output).is_err());
        assert_eq!(saved, fs::read(&output).unwrap());
        assert!(
            write_tutorial_terrain(&root, &bytes, &root.join("forbidden-terrain-surfaces.json"))
                .is_err()
        );
        println!(
            "TERRAIN_SURFACE_CACHE_JSON={}",
            serde_json::json!({"tiles":cooked.tiles().len(),"cells":262144,"palette":cooked.palette().len(),"source_cells_validated":262144,"scene_sha256":cooked.binding().scene_sha256(),"dependencies":cooked.dependencies().len(),"bytes":saved.len(),"sha256":format!("{:x}",Sha256::digest(&saved)),"context":"normal_runtime_no_holiday_no_editor","gameplay_audio":false,"output":output})
        );
    }
}
