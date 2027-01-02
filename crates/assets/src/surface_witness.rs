//! CONTENT-007 metadata-only witness report. Existing C006 report/API is unchanged.
pub mod definition;
use crate::{
    bundle::{
        BundleReader,
        surfaces::{ColliderSurface, query::ColliderQueryRecord, tags::TagCatalog},
        witness::{PrefabRuntimeWitness, WitnessLimits, WitnessStatus},
    },
    cache::SourceFile,
    import_map, registry, source_io,
};
use definition::{DefinitionFacts, parse_definition_facts};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
    path::Path,
};
const MAX_REPORT: usize = 8 * 1024 * 1024;
const SDK: &str = "c8f74c43e229e0510f246b17c0650c050ae0d203";
#[derive(Debug, Serialize)]
pub struct DefinitionWitness {
    pub source: SourceFile,
    pub facts: DefinitionFacts,
}
#[derive(Debug, Serialize)]
pub struct PrefabWitnessImport {
    pub asset_guid: String,
    pub asset_name: String,
    pub prefab_path: String,
    pub definition: DefinitionWitness,
    pub box_count: usize,
    pub triangle_count: usize,
    pub ladder_query_volumes: usize,
    pub use_placement_scale: bool,
    pub collider_surfaces: Vec<ColliderSurface>,
    pub collider_queries: Vec<ColliderQueryRecord>,
    pub witness: PrefabRuntimeWitness,
}
#[derive(Debug, Serialize)]
pub struct TutorialWitnessReport {
    pub schema: u32,
    pub scope: &'static str,
    pub sdk_revision: &'static str,
    pub source_version: String,
    pub rights_status: &'static str,
    pub sources_verified_unchanged: bool,
    pub container: SourceFile,
    pub sources: Vec<SourceFile>,
    pub tag_catalog: TagCatalog,
    pub selected_placement_count: usize,
    pub runtime_parent_context: &'static str,
    pub runtime_mutation_context: &'static str,
    pub prefabs: Vec<PrefabWitnessImport>,
    pub blockers: Vec<String>,
}
struct Count {
    bytes: usize,
}
impl Write for Count {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(data.len())
            .filter(|n| *n <= MAX_REPORT)
            .ok_or_else(|| io::Error::other("Tutorial witness metadata exceeds8MiB"))?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Count {
    fn charge(&mut self, value: &impl Serialize) -> Result<(), String> {
        serde_json::to_writer(self, value).map_err(|e| e.to_string())
    }
}
fn definition_guid(bytes: &[u8]) -> Result<Option<String>, String> {
    let text = std::str::from_utf8(bytes).map_err(|e| e.to_string())?;
    let doc = native_dat::parse(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let raw = doc
        .root
        .get("Metadata")
        .and_then(native_dat::Value::as_object)
        .and_then(|d| d.get_str("GUID"))
        .or_else(|| doc.root.get_str("GUID"));
    raw.map(|raw| {
        crate::source::canonical_guid(raw)
            .ok_or_else(|| "Invalid witness source definition GUID".into())
    })
    .transpose()
}
/// Same selected 256m Tutorial slice as C005/C006, with a separate report format.
/// Source definitions are bound by actual GUID bytes and fingerprints, never name.
pub fn import_tutorial_witness(
    installation: &Path,
    scratch: &Path,
    source_version: &str,
) -> Result<TutorialWitnessReport, String> {
    if source_version.is_empty() || source_version.len() > 256 {
        return Err("Witness source version requires1..256bytes".into());
    }
    let root = source_io::plain_directory(installation)?;
    let scratch = source_io::plain_directory(scratch)?;
    if source_io::within(&scratch, &root) {
        return Err("Witness scratch must be outside source installation".into());
    }
    let input = import_map::load_tutorial(&source_io::checked_input(&root, "Maps/Tutorial")?)
        .map_err(|e| e.to_string())?;
    let [columns, rows] = input.terrain.dimensions;
    if columns == 0 || rows == 0 {
        return Err("Empty witness slice".into());
    }
    let min = input.terrain.origin;
    let max = [
        min[0] + (columns - 1) as f32 * input.terrain.spacing,
        min[1] + (rows - 1) as f32 * input.terrain.spacing,
    ];
    let mut guids = BTreeSet::new();
    let mut placement_count = 0_usize;
    for placement in input.placements.objects.iter().filter(|p| {
        (min[0]..=max[0]).contains(&p.point[0]) && (min[1]..=max[1]).contains(&p.point[2])
    }) {
        placement_count = placement_count
            .checked_add(1)
            .filter(|n| *n <= 4096)
            .ok_or("Witness slice exceeds4096placements")?;
        guids.insert(
            placement
                .guid
                .clone()
                .ok_or("Witness placement missing GUID")?,
        );
        if guids.len() > 128 {
            return Err("Witness slice exceeds128prefabs before retention".into());
        }
    }
    let registry =
        registry::resolve_tutorial_definitions(&root, &guids.into_iter().collect::<Vec<_>>())
            .map_err(|e| e.to_string())?;
    if registry.sources.len() > 4096 {
        return Err("Witness definition source count exceeds4096".into());
    }
    let mut definitions = BTreeMap::new();
    let mut source_bytes = 0_u64;
    let mut budget = Count { bytes: 0 };
    for source in &registry.sources {
        source_bytes = source_bytes
            .checked_add(source.bytes)
            .filter(|n| *n <= 8 * 1024 * 1024)
            .ok_or("Witness definition reads exceed8MiB")?;
        let bytes = import_map::read_regular_file(&root, &source.path, 64 * 1024)
            .map_err(|e| e.to_string())?;
        if bytes.len() as u64 != source.bytes
            || format!("{:x}", Sha256::digest(&bytes)) != source.sha256
        {
            return Err("Witness definition changed before binding".into());
        }
        if let Some(guid) = definition_guid(&bytes)? {
            let record = DefinitionWitness {
                source: source.clone(),
                facts: parse_definition_facts(&bytes)?,
            };
            budget.charge(&record)?;
            if definitions.insert(guid, record).is_some() {
                return Err("Duplicate witness definition GUID".into());
            }
        }
    }
    let container = source_io::fingerprint(&root, "Bundles/core.masterbundle", 512 * 1024 * 1024)?;
    let tag_source =
        source_io::fingerprint(&root, "Unturned_Data/globalgamemanagers", 8 * 1024 * 1024)?;
    crate::bundle::verify_ladder_contract(&source_io::checked_input(&root, &tag_source.path)?)?;
    let tag_catalog = crate::bundle::surfaces::tags::read_tag_catalog(&source_io::checked_input(
        &root,
        &tag_source.path,
    )?)?;
    let mut reader =
        BundleReader::open(&source_io::checked_input(&root, &container.path)?, &scratch)?;
    let mut prefabs = Vec::new();
    let mut blockers = BTreeSet::new();
    for asset in registry.assets {
        let path = asset
            .prefab_path
            .as_deref()
            .ok_or("Selected witness object lacks prefab path")?;
        let mut prefab = reader.import_level_object_prefab(path, asset.rubble_destroy)?;
        for query in &mut prefab.collider_queries {
            query.query.bind_tags(&tag_catalog);
        }
        let witness = reader.prefab_runtime_witness(path, &prefab, WitnessLimits::default())?;
        for binding in &witness.colliders {
            if binding.status != WitnessStatus::Resolved {
                blockers.insert(format!(
                    "{} collider{} witness join {:?}",
                    asset.name, binding.collider.path_id, binding.status
                ));
            }
        }
        for node in &witness.nodes {
            if node.name.status != crate::bundle::surfaces::query::FactStatus::Present
                || node.components.status != WitnessStatus::Resolved
                || node.children_status != WitnessStatus::Resolved
            {
                blockers.insert(format!(
                    "{} node{} source facts incomplete: components={:?}, children={:?}",
                    asset.name,
                    node.game_object.path_id,
                    node.components.status,
                    node.children_status
                ));
            }
        }
        for diagnostic in &witness.diagnostics {
            blockers.insert(format!("{}: {diagnostic}", asset.name));
        }
        let record = PrefabWitnessImport {
            asset_guid: asset.guid.clone(),
            asset_name: asset.name,
            prefab_path: path.into(),
            definition: definitions
                .remove(&asset.guid)
                .ok_or("Witness definition GUID not uniquely bound")?,
            box_count: prefab.boxes.len(),
            triangle_count: prefab.triangles.len(),
            ladder_query_volumes: prefab.ladders.len(),
            use_placement_scale: prefab.use_placement_scale,
            collider_surfaces: prefab.collider_surfaces,
            collider_queries: prefab.collider_queries,
            witness,
        };
        budget.charge(&record)?;
        prefabs.push(record);
    }
    let mut sources = input.sources;
    sources.extend(registry.sources);
    sources.push(container.clone());
    sources.push(tag_source);
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    if sources.len() > 4096 {
        return Err("Witness source provenance exceeds4096files".into());
    }
    let mut paths = BTreeSet::new();
    for before in &sources {
        if !paths.insert(&before.path) {
            return Err("Duplicate witness source provenance path".into());
        }
        let after = source_io::fingerprint(&root, &before.path, 512 * 1024 * 1024)?;
        if before.bytes != after.bytes || before.sha256 != after.sha256 {
            return Err(format!(
                "Source changed during witness import: {}",
                before.path
            ));
        }
    }
    let result = TutorialWitnessReport {
        schema: 1,
        scope: "CONTENT007_Tutorial_source_prefab_witness_not_runtime_eligibility",
        sdk_revision: SDK,
        source_version: source_version.into(),
        rights_status: "not_assessed-local-audit-only",
        sources_verified_unchanged: true,
        container,
        sources,
        tag_catalog,
        selected_placement_count: placement_count,
        runtime_parent_context: "not_supplied_by_caller_no_external_runtime_parent_inferred",
        runtime_mutation_context: "not_applied_sdk_repairs_region_clutter_rubble_and_root_rigidbody_removal_owned_by_lead",
        prefabs,
        blockers: blockers.into_iter().collect(),
    };
    Count { bytes: 0 }.charge(&result)?;
    Ok(result)
}
pub fn write_tutorial_witness_report(
    installation: &Path,
    scratch: &Path,
    output: &Path,
    source_version: &str,
) -> Result<TutorialWitnessReport, String> {
    let root = source_io::plain_directory(installation)?;
    let output = source_io::checked_output(&root, output)?;
    let report = import_tutorial_witness(&root, scratch, source_version)?;
    source_io::save_json_new(&report, &root, &output, MAX_REPORT)?;
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn witness_publication_protects_sources_and_existing_files_before_loading() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("source");
        let scratch = dir.path().join("scratch");
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(&scratch).unwrap();
        let source = root.join("keep.json");
        std::fs::write(&source, b"source").unwrap();
        let outside = dir.path().join("existing.json");
        std::fs::write(&outside, b"keep").unwrap();
        for target in [&source, &outside] {
            assert!(write_tutorial_witness_report(&root, &scratch, target, "synthetic").is_err());
        }
        assert_eq!(std::fs::read(&source).unwrap(), b"source");
        assert_eq!(std::fs::read(&outside).unwrap(), b"keep");
        assert!(import_tutorial_witness(&root, &root, "synthetic").is_err());
    }
    #[test]
    fn witness_definition_join_uses_guid_not_filename_and_writer_is_bounded() {
        let guid = "11111111111111111111111111111111";
        for text in [
            format!("GUID {guid}\n"),
            format!("Metadata\n{{\nGUID {guid}\n}}\n"),
        ] {
            assert_eq!(
                definition_guid(text.as_bytes()).unwrap().as_deref(),
                Some(guid)
            );
        }
        assert!(definition_guid(b"GUID invalid\n").is_err());
        assert!(
            definition_guid(
                b"GUID 11111111111111111111111111111111\nGUID 22222222222222222222222222222222\n"
            )
            .is_err()
        );
        let mut budget = Count {
            bytes: MAX_REPORT - 1,
        };
        assert!(budget.charge(&"x").is_err());
        assert!(budget.bytes <= MAX_REPORT);
    }
}
