//! Read-only original Tutorial replay into a collision-only native companion.
//! Authored query facts use the verified installed tag catalog. Effective runtime
//! eligibility and terrain routing remain separate adapter responsibilities.

use super::{PlacementInput, build_companion};
use crate::{
    bundle::{BundleReader, surfaces::tags::read_tag_catalog, verify_ladder_contract},
    cache::{
        SceneCache, SourceFile,
        surfaces::{CollisionSurfaces, MAX_JSON_BYTES, SceneBinding},
    },
    import_map, registry, source_io,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const SDK: &str = "c8f74c43e229e0510f246b17c0650c050ae0d203";
const MAX_SOURCES: usize = 4096;
const MAX_SOURCE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;

/// Hashes/validates exact scene bytes, verifies their source files before and
/// after importing, then checks every replayed world collider bit against them.
/// No source bytes or the existing scene are written. The scratch directory
/// must be a plain directory outside the selected original installation.
pub fn import_tutorial_companion(
    installation: &Path,
    scratch: &Path,
    scene_bytes: &[u8],
) -> Result<CollisionSurfaces, String> {
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Surface scratch must be outside original installation".into());
    }
    let binding = SceneBinding::from_cache_bytes(scene_bytes)?;
    if binding.map() != "Tutorial" || binding.sdk_revision() != SDK {
        return Err("Surface replay requires the pinned Tutorial scene".into());
    }
    let scene: SceneCache = serde_json::from_slice(scene_bytes).map_err(|e| e.to_string())?;
    let expected = source_catalog(&scene.sources)?;
    verify_sources(&root, &expected)?;
    let input = import_map::load_tutorial(&source_io::checked_input(&root, "Maps/Tutorial")?)
        .map_err(|e| e.to_string())?;
    verify_subset(&expected, &input.sources)?;
    let [columns, rows] = input.terrain.dimensions;
    if columns < 2 || rows < 2 {
        return Err("Empty source Tutorial terrain patch".into());
    }
    let min = input.terrain.origin;
    let max = [
        min[0] + (columns - 1) as f32 * input.terrain.spacing,
        min[1] + (rows - 1) as f32 * input.terrain.spacing,
    ];
    let mut selected = Vec::new();
    let mut guids = BTreeSet::new();
    for placement in input.placements.objects.iter().filter(|placement| {
        (min[0]..=max[0]).contains(&placement.point[0])
            && (min[1]..=max[1]).contains(&placement.point[2])
    }) {
        if selected.len() == 4096 {
            return Err("Surface replay exceeds4096placements".into());
        }
        guids.insert(
            placement
                .guid
                .clone()
                .ok_or("Surface placement has no GUID")?,
        );
        selected.push(placement);
    }
    if guids.len() > 128 {
        return Err("Surface replay exceeds128prefabs".into());
    }
    let registry =
        registry::resolve_tutorial_definitions(&root, &guids.into_iter().collect::<Vec<_>>())
            .map_err(|e| e.to_string())?;
    verify_subset(&expected, &registry.sources)?;
    let bundle_source = expected
        .get("bundles/core.masterbundle")
        .ok_or("Scene is missing original bundle provenance")?;
    let tags = expected
        .get("unturned_data/globalgamemanagers")
        .ok_or("Scene is missing TagManager provenance")?;
    verify_ladder_contract(&source_io::checked_input(&root, &tags.path)?)?;
    let tag_catalog = read_tag_catalog(&source_io::checked_input(&root, &tags.path)?)?;
    let mut reader = BundleReader::open(
        &source_io::checked_input(&root, &bundle_source.path)?,
        &scratch,
    )?;
    let mut prefabs = BTreeMap::new();
    for definition in &registry.assets {
        if !selected
            .iter()
            .any(|p| p.guid.as_deref() == Some(definition.guid.as_str()))
        {
            continue;
        }
        let path = definition
            .prefab_path
            .as_deref()
            .ok_or("Selected definition has no prefab path")?;
        let mut prefab = reader.import_level_object_prefab(path, definition.rubble_destroy)?;
        for query in &mut prefab.collider_queries {
            query.query.bind_tags(&tag_catalog);
        }
        if prefabs.insert(definition.guid.clone(), prefab).is_some() {
            return Err("Duplicate selected prefab definition".into());
        }
    }
    let ids: Vec<_> = selected
        .iter()
        .map(|p| format!("original/Tutorial/{}", p.instance_id))
        .collect();
    let mut placements = Vec::with_capacity(selected.len());
    for (index, placement) in selected.iter().enumerate() {
        let guid = placement.guid.as_deref().ok_or("Missing selected GUID")?;
        placements.push(PlacementInput {
            instance_id: &ids[index],
            asset_guid: guid,
            position: placement.point,
            euler_degrees: placement.euler_degrees,
            scale: placement.scale,
            prefab: prefabs
                .get(guid)
                .ok_or("Selected prefab was not imported")?,
        });
    }
    let companion = build_companion(scene_bytes, &placements, &bundle_source.sha256)?;
    companion.validate_binding(&binding)?;
    // Repeat the pure replay with the same verified prefabs. This checks stable
    // metadata order without decompressing the container a second time.
    if companion.to_json()?
        != build_companion(scene_bytes, &placements, &bundle_source.sha256)?.to_json()?
    {
        return Err("Surface companion replay is nondeterministic".into());
    }
    verify_sources(&root, &expected)?;
    Ok(companion)
}

/// Create-new publication uses the shared bounded writer and refuses source-root
/// outputs before doing any import work. The binding is to the existing scene;
/// publishing this companion never rewrites that scene.
pub fn write_tutorial_companion(
    installation: &Path,
    scratch: &Path,
    scene_bytes: &[u8],
    output: &Path,
) -> Result<CollisionSurfaces, String> {
    let root = source_io::plain_directory(installation)?;
    source_io::checked_output(&root, output)?;
    let companion = import_tutorial_companion(&root, scratch, scene_bytes)?;
    source_io::save_json_new(&companion, &root, output, MAX_JSON_BYTES)?;
    Ok(companion)
}

pub(super) fn source_catalog(
    sources: &[SourceFile],
) -> Result<BTreeMap<String, &SourceFile>, String> {
    if sources.len() > MAX_SOURCES {
        return Err("Surface provenance exceeds4096sources".into());
    }
    let mut bytes = 0u64;
    let mut catalog = BTreeMap::new();
    for source in sources {
        bytes = bytes
            .checked_add(source.bytes)
            .ok_or("Surface source bytes overflow")?;
        if bytes > MAX_SOURCE_BYTES || source.bytes > MAX_FILE_BYTES {
            return Err("Surface source fingerprint budget exceeded".into());
        }
        if catalog
            .insert(source.path.to_ascii_lowercase(), source)
            .is_some()
        {
            return Err("Duplicate source provenance path, including case aliases".into());
        }
    }
    Ok(catalog)
}
pub(super) fn verify_sources(
    root: &Path,
    expected: &BTreeMap<String, &SourceFile>,
) -> Result<(), String> {
    for source in expected.values() {
        let actual = source_io::fingerprint(root, &source.path, MAX_FILE_BYTES)?;
        if actual.bytes != source.bytes || actual.sha256 != source.sha256 {
            return Err(format!(
                "Original source differs from bound scene: {}",
                source.path
            ));
        }
    }
    Ok(())
}
pub(super) fn verify_subset(
    expected: &BTreeMap<String, &SourceFile>,
    actual: &[SourceFile],
) -> Result<(), String> {
    let actual = source_catalog(actual)?;
    for (key, source) in actual {
        let original = expected
            .get(&key)
            .ok_or("Imported source absent from scene provenance")?;
        if source.sha256 != original.sha256 || source.bytes != original.bytes {
            return Err(format!(
                "Imported source fingerprint differs from scene: {}",
                source.path
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source(path: &str) -> SourceFile {
        SourceFile {
            path: path.into(),
            sha256: "a".repeat(64),
            bytes: 1,
        }
    }
    #[test]
    fn source_subset_allows_unselected_scene_dependencies_but_rejects_ambiguity_and_drift() {
        let sources = vec![source("Bundles/core.masterbundle"), source("Extra.dat")];
        let catalog = source_catalog(&sources).unwrap();
        assert!(verify_subset(&catalog, &[sources[0].clone()]).is_ok());
        assert!(verify_subset(&catalog, &[source("Unknown.dat")]).is_err());
        let mut changed = sources[0].clone();
        changed.bytes += 1;
        assert!(verify_subset(&catalog, &[changed]).is_err());
        assert!(source_catalog(&[source("a.dat"), source("A.dat")]).is_err());
        let mut huge = source("huge");
        huge.bytes = MAX_FILE_BYTES + 1;
        assert!(source_catalog(&[huge]).is_err());
    }

    #[test]
    #[ignore = "requires explicit original installation, scene and Agent1 directories on D"]
    fn original_tutorial_collision_companion_replay_and_create_new() {
        use crate::cache::surfaces::{PhysicalMaterial, QueryFacts};
        use std::{fs, io::Read, path::PathBuf};
        let root = PathBuf::from(
            std::env::var_os("UNTURNED_ORIGINAL_ROOT").expect("explicit source root"),
        );
        let scene =
            PathBuf::from(std::env::var_os("UNTURNED_SCENE_CACHE").expect("explicit native scene"));
        let outputs = PathBuf::from(
            std::env::var_os("UNTURNED_AGENT_OUTPUTS").expect("isolated Agent1 outputs"),
        );
        let scratch = PathBuf::from(std::env::var_os("TEMP").expect("isolated Agent1 temp"));
        let name = std::env::var("UNTURNED_COLLISION_REPORT_NAME").expect("create-new report name");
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
        let companion = write_tutorial_companion(&root, &scratch, &bytes, &output).unwrap();
        assert_eq!(
            companion.binding().scene_sha256(),
            "a7232e7e0946bf18a8ce8fcb681b855520acf2c176d0ec23c94a4b4a1074c771"
        );
        assert_eq!(companion.binding().box_count(), 23);
        assert_eq!(companion.binding().triangle_count(), 1664);
        let mut names = BTreeSet::new();
        for collider in companion.colliders() {
            match &collider.query {
                QueryFacts::Resolved {
                    layer,
                    tag,
                    enabled,
                    active,
                    trigger,
                } => {
                    assert!(*enabled && *active && !*trigger);
                    assert!(matches!(
                        (*layer, tag.as_str()),
                        (15, "Large") | (16, "Medium") | (17, "Small") | (21, "Clip")
                    ));
                }
                QueryFacts::Pending { reason } => panic!("unexpected authored query gap: {reason}"),
            }
            match &collider.material {
                PhysicalMaterial::Resolved { name, .. } => {
                    names.insert(name.as_str());
                }
                PhysicalMaterial::Pending { reason } => {
                    panic!("unexpected original material gap: {reason}")
                }
            }
        }
        assert_eq!(
            names.into_iter().collect::<Vec<_>>(),
            [
                "Cloth_Dynamic",
                "Metal_Dynamic",
                "Metal_Static",
                "Tile_Static",
                "Wood_Static"
            ]
        );
        let decoded = CollisionSurfaces::from_json(&fs::read(&output).unwrap()).unwrap();
        assert_eq!(decoded.to_json().unwrap(), companion.to_json().unwrap());
        let saved = fs::read(&output).unwrap();
        assert!(write_tutorial_companion(&root, &scratch, &bytes, &output).is_err());
        assert_eq!(saved, fs::read(&output).unwrap());
        assert!(
            write_tutorial_companion(
                &root,
                &scratch,
                &bytes,
                &root.join("forbidden-collision-surfaces.json")
            )
            .is_err()
        );
        println!(
            "COLLISION_COMPANION_JSON={}",
            serde_json::json!({"scene_sha256":companion.binding().scene_sha256(),"source_colliders_placed":companion.colliders().len(),"boxes":23,"triangles":1664,"source_materials":5,"query_facts":"resolved_authored_not_runtime","terrain_mapping":false,"sources_rehashed_before_after":true,"pure_replays":2,"output":output})
        );
    }
}
