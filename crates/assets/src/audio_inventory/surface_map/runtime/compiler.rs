//! Offline C4 producer for the six audited Tutorial object definitions.
//!
//! This is deliberately not a general ObjectAsset/LevelObject evaluator. Inputs
//! are a freshly imported typed C007 report and caller-verified source bytes.
//! The output declares a settled native scene: selected objects are active,
//! conditions are satisfied, rubble is intact, and no external/runtime Rigidbody
//! or later mutations exist. Source graphs alone do not prove those assumptions.

use crate::{
    bundle::{
        surfaces::{
            self, SurfaceObject,
            query::{FactStatus, RawScalar, SourceFact},
            tags::TagCatalog,
        },
        witness::{
            NameSelectionStatus, NodeWitness, PrefabRuntimeWitness, RigidbodyPresence, WitnessLink,
            WitnessObject, WitnessStatus, validate_witness_links,
        },
    },
    cache::{
        SceneCache, SourceFile,
        materials::SourceObjectId,
        surfaces::{
            ColliderKind, CollisionSurfaces, QueryFacts, SceneBinding,
            runtime::{
                EffectiveQuery, EffectiveRecord, EffectiveSurfaces, HitTransform, RuntimeContext,
                TerrainEvidence,
            },
        },
    },
    surface_witness::{
        PrefabWitnessImport, TutorialWitnessReport,
        definition::{DefinitionLayout, FactStatus as DefinitionStatus, parse_definition_facts},
    },
};
use native_dat::Dictionary;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Write},
};

const SDK: &str = "c8f74c43e229e0510f246b17c0650c050ae0d203";
const TAG_SDK_SHA: &str = "866c7e633a8b78234b2cdf7180eaa84b6a0508629ca035d0c846449f50ab7255";
const REPORT_SCOPE: &str = "CONTENT007_Tutorial_source_prefab_witness_not_runtime_eligibility";
const WITNESS_CONTEXT: &str =
    "authored_prefab_only_runtime_repairs_and_external_parent_not_applied";
const PARENT_CONTEXT: &str = "not_supplied_by_caller_no_external_runtime_parent_inferred";
const MUTATION_CONTEXT: &str =
    "not_applied_sdk_repairs_region_clutter_rubble_and_root_rigidbody_removal_owned_by_lead";
const MAX_METADATA: usize = 8 * 1024 * 1024;
const MAX_NODES: usize = 16;

pub(super) struct DefinitionInput<'a> {
    pub source: &'a SourceFile,
    pub bytes: &'a [u8],
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Tutorial,
    Table,
    Ladder,
    Poster,
    Camera,
    Tank,
}
impl Profile {
    fn from_guid(guid: &str) -> Result<Self, String> {
        match guid {
            "71cd03bd5f6344e993a6abfe364b2e0e" => Ok(Self::Tutorial),
            "87806c2130bc4bd8b4f3276edf2222a6" => Ok(Self::Table),
            "bd1554d0c8564890a852dd34932d16d3" => Ok(Self::Ladder),
            "2c7cff9158b445b2a7ac437a3ac38806" => Ok(Self::Poster),
            "daa453b1ed27491ea396a67fb2c0503f" => Ok(Self::Camera),
            "e0cb5fc3d4ef44e6a01fec03dcdf45da" => Ok(Self::Tank),
            _ => Err("C4 supports only the six audited Tutorial object GUIDs".into()),
        }
    }
    fn layer_tag(self) -> (u8, &'static str) {
        match self {
            Self::Tutorial | Self::Tank => (15, "Large"),
            Self::Camera => (17, "Small"),
            Self::Table | Self::Ladder | Self::Poster => (16, "Medium"),
        }
    }
    fn rubble(self) -> bool {
        matches!(self, Self::Poster | Self::Camera)
    }
    fn model(self) -> bool {
        matches!(self, Self::Ladder | Self::Tank)
    }
    fn colliders(self) -> usize {
        if self == Self::Tank { 2 } else { 1 }
    }
}

struct CompiledPrefab<'a> {
    source: &'a PrefabWitnessImport,
    ids: Vec<SourceObjectId>,
    effective: Vec<EffectiveQuery>,
}

/// Compile only the declared settled/static/intact context. The caller supplies
/// a fresh typed report, not arbitrary deserialized JSON certified by its hash.
/// No source is opened here. Source rehashing before/after belongs to the I/O
/// wrapper; DAT bytes are checked against both scene and witness fingerprints.
pub(super) fn compile(
    scene_bytes: &[u8],
    collision_bytes: &[u8],
    report: &TutorialWitnessReport,
    definitions: &[DefinitionInput<'_>],
) -> Result<EffectiveSurfaces, String> {
    let binding = SceneBinding::from_cache_bytes(scene_bytes)?;
    let scene: SceneCache = serde_json::from_slice(scene_bytes).map_err(error)?;
    let collision = CollisionSurfaces::from_json(collision_bytes)?;
    collision.validate_binding(&binding)?;
    require(
        scene.map == "Tutorial" && binding.sdk_revision() == SDK,
        "C4 requires the pinned SDK Tutorial scene",
    )?;
    require(
        report.schema == 1
            && report.scope == REPORT_SCOPE
            && report.sdk_revision == SDK
            && report.sources_verified_unchanged
            && report.blockers.is_empty()
            && report.runtime_parent_context == PARENT_CONTEXT
            && report.runtime_mutation_context == MUTATION_CONTEXT,
        "C007 report schema/source/context is unsupported or incomplete",
    )?;
    require(
        report.source_version == scene.source_version
            && report.selected_placement_count == scene.instances.len()
            && scene.instances.len() <= 4096
            && !report.prefabs.is_empty()
            && report.prefabs.len() <= 6
            && definitions.len() == report.prefabs.len(),
        "C4 scene/report/definition counts or source version disagree",
    )?;
    // Hash the exact pretty JSON + LF emitted by source_io::save_json_new. This
    // bounded streaming pass also caps externally constructed typed metadata.
    let witness_sha = json_digest(report)?;
    let scene_sources = super::super::import::source_catalog(&scene.sources)?;
    super::super::import::verify_subset(&scene_sources, &report.sources)?;
    let witness_sources = super::super::import::source_catalog(&report.sources)?;
    require(
        report.container.path == "Bundles/core.masterbundle",
        "C4 witness must identify the original core masterbundle",
    )?;
    source_member(&report.container, &scene_sources)?;
    source_member(&report.container, &witness_sources)?;
    require(
        witness_sources.contains_key("unturned_data/globalgamemanagers"),
        "C4 witness lacks the installed tag catalog source fingerprint",
    )?;
    validate_catalog(&report.tag_catalog)?;

    let mut definition_sources = BTreeMap::new();
    for input in definitions {
        source_member(input.source, &scene_sources)?;
        source_member(input.source, &witness_sources)?;
        require(
            definition_sources
                .insert(input.source.path.as_str(), input)
                .is_none(),
            "duplicate C4 definition input",
        )?;
    }
    let mut compiled = BTreeMap::new();
    for prefab in &report.prefabs {
        let profile = Profile::from_guid(&prefab.asset_guid)?;
        let input = definition_sources
            .get(prefab.definition.source.path.as_str())
            .ok_or("C4 definition bytes are missing")?;
        require(
            same_source(input.source, &prefab.definition.source),
            "C4 definition source identity differs from witness",
        )?;
        validate_definition(prefab, input.bytes, profile)?;
        let effective = validate_prefab(prefab, profile, &report.tag_catalog)?;
        let ids = prefab
            .collider_surfaces
            .iter()
            .map(|surface| super::super::source_object(&surface.collider, &report.container.sha256))
            .collect::<Result<Vec<_>, _>>()?;
        require(
            compiled
                .insert(
                    prefab.asset_guid.as_str(),
                    CompiledPrefab {
                        source: prefab,
                        ids,
                        effective,
                    },
                )
                .is_none(),
            "duplicate C4 prefab GUID",
        )?;
    }

    let mut instances = BTreeMap::new();
    let mut used_prefabs = BTreeSet::new();
    let mut expected = 0usize;
    for instance in &scene.instances {
        let prefab = compiled
            .get(instance.asset_guid.as_str())
            .ok_or("scene instance has no verified C4 prefab")?;
        require(
            instances.insert(instance.id.as_str(), prefab).is_none(),
            "duplicate C4 scene instance ID",
        )?;
        used_prefabs.insert(instance.asset_guid.as_str());
        expected = expected
            .checked_add(prefab.ids.len())
            .ok_or("C4 record count overflow")?;
    }
    require(
        used_prefabs.len() == compiled.len() && expected == collision.colliders().len(),
        "C4 instance/prefab coverage differs from C1",
    )?;
    let mut records = Vec::new();
    records.try_reserve_exact(expected).map_err(error)?;
    let mut joined = BTreeSet::new();
    for record in collision.colliders() {
        let prefab = instances
            .get(record.instance_id.as_str())
            .ok_or("C1 record references an unknown C4 instance")?;
        let ordinal = prefab
            .ids
            .iter()
            .position(|id| id == &record.source_collider)
            .ok_or("C1 collider identity is not in its instance's C007 prefab")?;
        let surface = &prefab.source.collider_surfaces[ordinal];
        let source_query = &prefab.source.collider_queries[ordinal].query;
        let kind = match surface.collider.class_id {
            64 => ColliderKind::Mesh,
            65 => ColliderKind::Box,
            _ => return Err("unsupported C4 collider class".into()),
        };
        require(
            joined.insert((record.instance_id.as_str(), ordinal))
                && record.source_kind == kind
                && record.collider_object_sha256 == surface.collider.object_sha256
                && record.query == super::super::query::authored_query_facts(source_query)
                && record.material
                    == super::super::physical_material(surface, &report.container.sha256),
            "C1/C007 collider class/hash/query/material join differs",
        )?;
        records.push(EffectiveRecord::from_collision(
            record,
            prefab.effective[ordinal].clone(),
        )?);
    }
    require(
        joined.len() == expected,
        "C4 did not cover all placed source colliders",
    )?;
    EffectiveSurfaces::new(
        collision_bytes,
        witness_sha,
        RuntimeContext::SettledStaticIntact,
        records,
        TerrainEvidence {
            sdk_path: "Assets/Runtime/Assembly-CSharp/Framework/Landscapes/LandscapeTile.cs".into(),
            sdk_sha256: "52d70ccc60852d58c03f9bb9d95d987f2190091ac53cc4ee6250dd0e3c28059a".into(),
            // The source establishes layer/tag. The remaining flags are the
            // declared native frozen context, not observations of Unity state.
            query: EffectiveQuery {
                layer: 20,
                tag: "Ground".into(),
                enabled: true,
                active: true,
                trigger: false,
                hit_transform: HitTransform::ColliderOwner,
            },
        },
    )
}

fn validate_definition(
    prefab: &PrefabWitnessImport,
    bytes: &[u8],
    profile: Profile,
) -> Result<(), String> {
    require(
        bytes.len() <= 64 * 1024
            && bytes.len() as u64 == prefab.definition.source.bytes
            && format!("{:x}", Sha256::digest(bytes)) == prefab.definition.source.sha256,
        "C4 definition bytes differ from the bound source fingerprint",
    )?;
    let facts = parse_definition_facts(bytes)?;
    require(
        facts.layout == DefinitionLayout::LegacyRoot
            && facts.envelope_status == DefinitionStatus::Observed
            && json_digest(&facts)? == json_digest(&prefab.definition.facts)?,
        "C4 requires unchanged, supported legacy-root definition facts",
    )?;
    let text = std::str::from_utf8(bytes)
        .map_err(error)?
        .trim_start_matches('\u{feff}');
    let doc = native_dat::parse_with_options(
        text,
        native_dat::ParseOptions {
            max_input_bytes: 64 * 1024,
            max_depth: 16,
            max_tokens: 16384,
            max_nodes: 4096,
            max_diagnostics: 1,
        },
    )
    .map_err(error)?;
    let body = &doc.root;
    // A positive allowlist makes missing Conditions/Gore/Holiday/redirect and
    // other mutation inputs an actual observation of these exact hashed bytes.
    // New content/keys are Unsupported, rather than guessed SDK defaults.
    for (key, value) in body.entries() {
        let key = key.to_ascii_lowercase();
        let supported = matches!(
            key.as_str(),
            "guid" | "type" | "id" | "has_clip_prefab" | "interactability" | "rubble"
        ) || (profile.rubble()
            && matches!(
                key.as_str(),
                "rubble" | "rubble_reset" | "rubble_health" | "rubble_effect"
            ))
            || (profile == Profile::Camera && key == "is_clutter")
            || (profile == Profile::Tank
                && matches!(
                    key.as_str(),
                    "interactability" | "interactability_reset" | "interactability_resource"
                ));
        require(
            supported && value.as_str().is_some_and(|v| v.len() <= 1024),
            "C4 definition contains an unsupported field or node shape",
        )?;
    }
    require(
        body.get_str("GUID")
            .and_then(crate::source::canonical_guid)
            .as_deref()
            == Some(prefab.asset_guid.as_str()),
        "C4 DAT GUID differs from prefab GUID",
    )?;
    require(
        body.get_str("Type") == Some(profile.layer_tag().1)
            && body
                .get_str("Has_Clip_Prefab")
                .is_some_and(|v| v.eq_ignore_ascii_case("false")),
        "C4 object Type/clip-prefab state is unsupported",
    )?;
    let interact = optional_enum(body, "Interactability", "None")?;
    let rubble = optional_enum(body, "Rubble", "None")?;
    require(
        interact.eq_ignore_ascii_case(if profile == Profile::Tank {
            "Fuel"
        } else {
            "None"
        }) && rubble.eq_ignore_ascii_case(if profile.rubble() { "Destroy" } else { "None" }),
        "C4 object interaction/rubble branch is unsupported",
    )?;
    if profile.rubble() {
        require(
            body.get_str("Rubble_Health")
                .and_then(|v| v.parse::<u16>().ok())
                .is_some_and(|v| v > 0),
            "C4 intact rubble requires explicit positive source health",
        )?;
    }
    if profile == Profile::Camera {
        require(
            body.get_str("Is_Clutter")
                .is_some_and(|v| v.eq_ignore_ascii_case("true")),
            "C4 Camera requires its explicit authored clutter flag",
        )?;
    }
    Ok(())
}

fn optional_enum<'a>(body: &'a Dictionary, key: &str, default: &'a str) -> Result<&'a str, String> {
    match body.get(key) {
        None => Ok(default), // Only audited NONE defaults, in the non-editor context.
        Some(native_dat::Value::String(value)) if !value.is_empty() => Ok(value),
        _ => Err("unsupported C4 enum node; no malformed/default substitution".into()),
    }
}

fn validate_catalog(catalog: &TagCatalog) -> Result<(), String> {
    require(
        catalog.sdk_revision == SDK
            && catalog.sdk_tag_manager_sha256 == TAG_SDK_SHA
            && catalog.object_class_id == 78
            && valid_hash(&catalog.object_sha256)
            && catalog.layers.len() == 32
            && catalog.custom_tags.len() <= 128,
        "C4 installed tag catalog identity/schema is unsupported",
    )?;
    for name in catalog.layers.iter().chain(&catalog.custom_tags) {
        require(
            name.len() <= 128 && !name.chars().any(char::is_control),
            "C4 installed tag catalog text is invalid",
        )?;
    }
    for (layer, name) in [
        (15, "Large"),
        (16, "Medium"),
        (17, "Small"),
        (20, "Ground"),
        (21, "Clip"),
    ] {
        require(
            catalog.layers[layer] == name,
            "C4 installed layer names disagree with pinned SDK",
        )?;
    }
    Ok(())
}

fn validate_prefab(
    prefab: &PrefabWitnessImport,
    profile: Profile,
    tags: &TagCatalog,
) -> Result<Vec<EffectiveQuery>, String> {
    require(
        prefab.collider_surfaces.len() == profile.colliders(),
        "C4 accepted source collider count differs from the audited profile",
    )?;
    surfaces::validate_ranges(
        &prefab.collider_surfaces,
        prefab.box_count,
        prefab.triangle_count,
    )?;
    validate_witness_links(
        &prefab.collider_surfaces,
        &prefab.collider_queries,
        &prefab.witness,
    )?;
    validate_graph(&prefab.witness)?;
    let witness = &prefab.witness;
    let model = selection(witness, 0, "Model_0")?;
    let alive = selection(witness, 2, "Alive")?;
    let dead = selection(witness, 3, "Dead")?;
    require(
        selection(witness, 1, "Decal")?.is_none()
            && selection(witness, 4, "Sections")?.is_none()
            && model.is_some() == profile.model()
            && alive.is_some() == profile.rubble()
            && dead.is_some() == (profile == Profile::Camera),
        "C4 named source branches require unsupported runtime repair/rubble behavior",
    )?;
    let expected = profile.layer_tag();
    require(
        layer_tag(&witness.nodes[0], tags)? == expected,
        "C4 root layer/tag repair is not a proved no-op",
    )?;
    if let Some(model) = model {
        require(
            layer_tag(&witness.nodes[model], tags)? == expected,
            "C4 Model_0 layer/tag repair is not a proved no-op",
        )?;
    }
    let mut result = Vec::with_capacity(prefab.collider_queries.len());
    for (query, binding) in prefab.collider_queries.iter().zip(&witness.colliders) {
        require(
            binding.status == WitnessStatus::Resolved && binding.diagnostic.is_none(),
            "C4 source collider witness binding is unresolved",
        )?;
        let authored = super::super::query::authored_query_facts(&query.query);
        let QueryFacts::Resolved {
            layer,
            ref tag,
            enabled,
            trigger,
            ..
        } = authored
        else {
            return Err("C4 requires complete C1 authored query facts".into());
        };
        let owner = *binding
            .owner_to_root
            .first()
            .ok_or("C4 collider owner chain is empty")?;
        let node = &witness.nodes[owner];
        require(
            layer_tag(node, tags)? == (layer, tag.as_str())
                && integer(&node.tag_id)? == integer(&query.query.tag_id)?,
            "C4 query layer/tag differs from witness owner facts",
        )?;
        for (&index, source) in binding
            .owner_to_root
            .iter()
            .zip(&query.query.hierarchy.owner_to_root)
        {
            let node = &witness.nodes[index];
            let query_transform = source
                .transform
                .target
                .as_ref()
                .ok_or("C4 query Transform target is unavailable")?;
            require(
                boolean(&node.active_self)? == boolean(&source.active_self)?
                    && same_surface(link_object(&node.transform, 4)?, query_transform)
                    && integer(&node.layer)? < 32,
                "C4 query activity/Transform differs from the exact witness node",
            )?;
            if index != 0 {
                let query_parent = source
                    .parent_transform
                    .as_ref()
                    .and_then(|link| link.target.as_ref())
                    .ok_or("C4 query parent Transform is unavailable")?;
                require(
                    same_surface(link_object(&node.parent_transform, 4)?, query_parent),
                    "C4 query parent chain differs from the source child graph",
                )?;
            }
        }
        let owner_name = string(&node.name)?;
        let expected_owner = if profile == Profile::Tank && owner_name == "Block" {
            (21, "Clip")
        } else {
            require(
                if profile == Profile::Poster {
                    Some(owner) == alive
                } else {
                    owner == 0
                },
                "C4 accepted collider owner requires unsupported source behavior",
            )?;
            expected
        };
        require(
            (layer, tag.as_str()) == expected_owner,
            "C4 accepted collider owner layer/tag is unsupported",
        )?;
        let mut active = true;
        for &index in &binding.owner_to_root {
            // Root activation is explicit native context; Alive/Dead state is
            // intact rubble state, independently of authored activeSelf.
            active &= if index == 0 || Some(index) == alive {
                true
            } else if Some(index) == dead {
                false
            } else {
                boolean(&witness.nodes[index].active_self)?
            };
        }
        result.push(EffectiveQuery {
            layer,
            tag: tag.clone(),
            enabled,
            active,
            trigger,
            hit_transform: HitTransform::ColliderOwner,
        });
    }
    Ok(result)
}

fn validate_graph(witness: &PrefabRuntimeWitness) -> Result<(), String> {
    require(
        witness.schema == 1
            && witness.context == WITNESS_CONTEXT
            && witness.root_node == 0
            && !witness.nodes.is_empty()
            && witness.nodes.len() <= MAX_NODES
            && witness.named_links.len() == 5
            && witness.diagnostics.is_empty()
            && witness.usage.nodes == witness.nodes.len()
            && witness.usage.links <= witness.limits.links
            && witness.usage.metadata_bytes <= witness.limits.metadata_bytes
            && witness.usage.hashed_bytes <= witness.limits.hashed_bytes
            && witness.usage.work_units <= witness.limits.work_units,
        "C4 source witness schema/context/graph budgets are unsupported",
    )?;
    let mut parents = vec![None; witness.nodes.len()];
    let mut identities = BTreeSet::new();
    let mut components = BTreeSet::new();
    for (index, node) in witness.nodes.iter().enumerate() {
        object(&node.game_object, 1)?;
        require(
            identities.insert(object_key(&node.game_object))
                && node.diagnostic.is_none()
                && node.children_status == WitnessStatus::Resolved
                && node.children.len() < MAX_NODES,
            "C4 source node identity/children are incomplete",
        )?;
        string(&node.name)?;
        boolean(&node.active_self)?;
        require(integer(&node.layer)? < 32, "C4 source layer is invalid")?;
        integer(&node.tag_id)?;
        let transform = link_object(&node.transform, 4)?;
        let inventory = &node.components;
        require(
            inventory.status == WitnessStatus::Resolved
                && inventory.diagnostic.is_none()
                && inventory.rigidbody_presence == RigidbodyPresence::ConfirmedAbsent
                && inventory.rigidbody_ordinals.is_empty()
                && inventory.entries.len() <= 256,
            "C4 requires complete source Rigidbody absence on every observed node",
        )?;
        let mut transform_count = 0usize;
        for (ordinal, component) in inventory.entries.iter().enumerate() {
            let target = resolved(&component.component)?;
            object(target, target.class_id)?;
            require(
                component.ordinal == ordinal
                    && component.owner_matches_node == Some(true)
                    && components.insert(object_key(target))
                    && matches!(target.class_id, 4 | 23 | 33 | 64 | 65 | 205)
                    && link_object(&component.owner, 1)? == &node.game_object,
                "C4 component inventory is unresolved, duplicated, or contains unsupported behavior/Rigidbody",
            )?;
            if target.class_id == 4 {
                transform_count += 1;
                require(
                    target == transform,
                    "C4 inventory Transform differs from node Transform",
                )?;
            }
        }
        require(
            transform_count == 1,
            "C4 node must have one resolved owned Transform",
        )?;
        for (ordinal, child) in node.children.iter().enumerate() {
            let child_index = child.node.ok_or("C4 source child node is unresolved")?;
            let child_node = witness
                .nodes
                .get(child_index)
                .ok_or("C4 child node index is invalid")?;
            require(
                child_index != 0
                    && child.status == WitnessStatus::Resolved
                    && child.ordinal == ordinal
                    && child.diagnostic.is_none()
                    && parents[child_index].replace(index).is_none()
                    && link_object(&child.game_object, 1)? == &child_node.game_object
                    && resolved(&child.transform)? == link_object(&child_node.transform, 4)?
                    && link_object(&child.parent_transform, 4)? == transform
                    && link_object(&child_node.parent_transform, 4)? == transform,
                "C4 ordered child/parent/Transform links disagree",
            )?;
        }
    }
    let root_parent = witness.nodes[0]
        .parent_transform
        .as_ref()
        .ok_or("C4 source root parent fact is missing")?;
    require(
        root_parent.status == WitnessStatus::AuthoredNull
            && root_parent.target.is_none()
            && root_parent
                .raw
                .as_ref()
                .is_some_and(|p| p.file_id == 0 && p.path_id == "0"),
        "C4 source prefab root has unsupported parent evidence",
    )?;
    for index in 1..parents.len() {
        let mut current = index;
        let mut reached_root = false;
        for _ in 0..parents.len() {
            current = parents[current].ok_or("C4 source node is disconnected from the root")?;
            if current == 0 {
                reached_root = true;
                break;
            }
        }
        require(reached_root, "C4 source child graph contains a cycle")?;
    }
    Ok(())
}

fn selection(
    witness: &PrefabRuntimeWitness,
    ordinal: usize,
    name: &str,
) -> Result<Option<usize>, String> {
    let selection = &witness.named_links[ordinal];
    let mut actual = Vec::new();
    for child in &witness.nodes[0].children {
        let index = child.node.ok_or("C4 named child is unresolved")?;
        if string(&witness.nodes[index].name)? == name {
            actual.push(index);
        }
    }
    require(
        selection.parent_node == 0
            && selection.name == name
            && selection.matches == actual
            && match actual.len() {
                0 => selection.status == NameSelectionStatus::Absent,
                1 => selection.status == NameSelectionStatus::Unique,
                _ => false,
            },
        "C4 ordered named child selection is incomplete or ambiguous",
    )?;
    Ok(actual.first().copied())
}

fn layer_tag<'a>(node: &NodeWitness, tags: &'a TagCatalog) -> Result<(u8, &'a str), String> {
    let layer = integer(&node.layer)?;
    let tag = tags.resolve(Some(integer(&node.tag_id)?));
    let name = tag
        .name
        .ok_or("C4 source tag is not in the verified catalog")?;
    // Return a catalog-borrowed string, never a guessed parent tag. The accepted
    // profiles use installed tags only; built-in Untagged is not a hit owner.
    let name = tags
        .custom_tags
        .iter()
        .find(|candidate| **candidate == name)
        .ok_or("C4 hit owner requires an unsupported built-in tag")?;
    Ok((layer, name.as_str()))
}

fn resolved(link: &WitnessLink) -> Result<&WitnessObject, String> {
    let target = link
        .target
        .as_ref()
        .ok_or("C4 source link target is missing")?;
    require(
        link.status == WitnessStatus::Resolved
            && link.diagnostic.is_none()
            && link
                .raw
                .as_ref()
                .is_some_and(|p| p.file_id >= 0 && p.path_id == target.path_id),
        "C4 source link raw reference is unresolved or inconsistent",
    )?;
    object(target, target.class_id)?;
    Ok(target)
}
fn link_object(link: &Option<WitnessLink>, class: i32) -> Result<&WitnessObject, String> {
    let target = resolved(link.as_ref().ok_or("C4 required source link is missing")?)?;
    object(target, class)?;
    Ok(target)
}
fn object(value: &WitnessObject, class: i32) -> Result<(), String> {
    let id = value.path_id.parse::<i64>().map_err(error)?;
    let path = value
        .serialized_file
        .strip_prefix("archive:/")
        .unwrap_or(&value.serialized_file);
    require(
        value.class_id == class
            && class > 0
            && value.status == WitnessStatus::Resolved
            && value.diagnostic.is_none()
            && value.object_bytes > 0
            && value.object_bytes <= 2 * 1024 * 1024
            && value.object_sha256.as_deref().is_some_and(valid_hash)
            && id != 0
            && id.to_string() == value.path_id
            && !path.is_empty()
            && path.len() <= 1024
            && !path.contains(['\\', ':'])
            && !path.chars().any(char::is_control)
            && path.split('/').all(|part| !matches!(part, "" | "." | "..")),
        "C4 source object class/identity/hash is incomplete",
    )
}
fn same_surface(witness: &WitnessObject, surface: &SurfaceObject) -> bool {
    witness.serialized_file == surface.serialized_file
        && witness.path_id == surface.path_id
        && witness.class_id == surface.class_id
        && witness.object_bytes == surface.object_bytes
        && witness.object_sha256.as_deref() == Some(surface.object_sha256.as_str())
}
fn object_key(object: &WitnessObject) -> (&str, &str) {
    (&object.serialized_file, &object.path_id)
}
fn boolean(fact: &SourceFact<bool>) -> Result<bool, String> {
    let value = fact.value.ok_or("C4 source boolean is unavailable")?;
    require(
        fact.status == FactStatus::Present
            && fact.diagnostic.is_none()
            && matches!(fact.raw, Some(RawScalar::Boolean(raw)) if raw == value),
        "C4 source boolean is malformed or inconsistent",
    )?;
    Ok(value)
}
fn integer<T: Copy + Into<u64>>(fact: &SourceFact<T>) -> Result<T, String> {
    let value = fact.value.ok_or("C4 source integer is unavailable")?;
    let valid_raw = match &fact.raw {
        Some(RawScalar::Unsigned(raw)) => raw.parse::<u64>().ok() == Some(value.into()),
        Some(RawScalar::Signed(raw)) => {
            raw.parse::<i64>().ok().and_then(|v| u64::try_from(v).ok()) == Some(value.into())
        }
        _ => false,
    };
    require(
        fact.status == FactStatus::Present && fact.diagnostic.is_none() && valid_raw,
        "C4 source integer is malformed or inconsistent",
    )?;
    Ok(value)
}
fn string(fact: &SourceFact<String>) -> Result<&str, String> {
    let value = fact
        .value
        .as_deref()
        .ok_or("C4 source name is unavailable")?;
    require(
        fact.status == FactStatus::Present
            && fact.diagnostic.is_none()
            && matches!(&fact.raw, Some(RawScalar::String(raw)) if raw == value)
            && !value.is_empty()
            && value.len() <= 128
            && !value.chars().any(char::is_control),
        "C4 source name is malformed or inconsistent",
    )?;
    Ok(value)
}
fn same_source(a: &SourceFile, b: &SourceFile) -> bool {
    a.path == b.path && a.sha256 == b.sha256 && a.bytes == b.bytes
}
fn source_member(
    source: &SourceFile,
    catalog: &BTreeMap<String, &SourceFile>,
) -> Result<(), String> {
    let found = catalog
        .get(&source.path.to_ascii_lowercase())
        .ok_or("C4 source is absent from bound provenance")?;
    require(
        same_source(source, found),
        "C4 source fingerprint/path differs from bound provenance",
    )
}
fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|v| v.is_ascii_digit() || (b'a'..=b'f').contains(&v))
}
fn require(condition: bool, message: &str) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| message.into())
}
fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

struct HashWriter {
    hash: Sha256,
    bytes: usize,
}
impl Write for HashWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > MAX_METADATA - self.bytes {
            return Err(io::Error::other("C4 source metadata exceeds8MiB"));
        }
        self.hash.update(bytes);
        self.bytes += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn json_digest(value: &impl Serialize) -> Result<String, String> {
    let mut writer = HashWriter {
        hash: Sha256::new(),
        bytes: 0,
    };
    serde_json::to_writer_pretty(&mut writer, value).map_err(error)?;
    writer.write_all(b"\n").map_err(error)?;
    Ok(format!("{:x}", writer.hash.finalize()))
}

#[cfg(test)]
mod tests;
