use super::*;
use crate::{
    bundle::{
        surfaces::{
            ColliderMaterial, ColliderSurface, CollisionRange, MaterialStatus, RawMaterialPointer,
            query::{
                ActivityNode, ColliderQuery, ColliderQueryRecord, HierarchyActivity,
                HierarchyStatus, ReferenceStatus, SourceLink,
            },
        },
        witness::{
            ChildWitness, ColliderWitnessBinding, ComponentInventory, ComponentWitness,
            NameSelection, WitnessLimits, WitnessUsage,
        },
    },
    cache::{
        Instance, RenderVertex, Terrain,
        surfaces::{ColliderRecord, GeometryRange, PhysicalMaterial},
    },
    surface_witness::DefinitionWitness,
};

const CONTAINER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const CAB: &str = "CAB-synthetic-runtime";

struct Fixture {
    scene: SceneCache,
    report: TutorialWitnessReport,
    definition: Vec<u8>,
}
impl Fixture {
    fn new(profile: Profile) -> Self {
        let guid = match profile {
            Profile::Tutorial => "71cd03bd5f6344e993a6abfe364b2e0e",
            Profile::Table => "87806c2130bc4bd8b4f3276edf2222a6",
            Profile::Ladder => "bd1554d0c8564890a852dd34932d16d3",
            Profile::Poster => "2c7cff9158b445b2a7ac437a3ac38806",
            Profile::Camera => "daa453b1ed27491ea396a67fb2c0503f",
            Profile::Tank => "e0cb5fc3d4ef44e6a01fec03dcdf45da",
        };
        let (layer, tag) = profile.layer_tag();
        let mut text = format!("GUID {guid}\nType {tag}\nID 1\nHas_Clip_Prefab false\n");
        if profile.rubble() {
            text.push_str("Rubble Destroy\nRubble_Health 1\n");
        }
        if profile == Profile::Camera {
            text.push_str("Is_Clutter true\n");
        }
        if profile == Profile::Tank {
            text.push_str("Interactability Fuel\n");
        }
        let definition = text.into_bytes();
        let source = SourceFile {
            path: "Bundles/Objects/Synthetic.dat".into(),
            sha256: digest(&definition),
            bytes: definition.len() as u64,
        };
        let container = SourceFile {
            path: "Bundles/core.masterbundle".into(),
            sha256: CONTAINER.into(),
            bytes: 1,
        };
        let tags_source = SourceFile {
            path: "Unturned_Data/globalgamemanagers".into(),
            sha256: "b".repeat(64),
            bytes: 2,
        };
        let sources = vec![source.clone(), container.clone(), tags_source];
        let mut nodes = vec![node(0, "Object", layer, tag_id(tag))];
        let mut parents = vec![None];
        if profile.model() {
            add_child(&mut nodes, &mut parents, "Model_0", layer, tag_id(tag));
        }
        let alive = if profile.rubble() {
            Some(add_child(
                &mut nodes,
                &mut parents,
                "Alive",
                layer,
                tag_id(tag),
            ))
        } else {
            None
        };
        if profile == Profile::Camera {
            add_child(&mut nodes, &mut parents, "Dead", layer, tag_id(tag));
        }
        let block = if profile == Profile::Tank {
            Some(add_child(
                &mut nodes,
                &mut parents,
                "Block",
                21,
                tag_id("Clip"),
            ))
        } else {
            None
        };
        let mut surfaces = Vec::new();
        let owner = if profile == Profile::Poster {
            alive.unwrap()
        } else {
            0
        };
        let root_box = matches!(profile, Profile::Poster | Profile::Camera);
        add_collider(&mut nodes, &mut surfaces, owner, root_box);
        if let Some(block) = block {
            add_collider(&mut nodes, &mut surfaces, block, true);
        }
        let named_links = ["Model_0", "Decal", "Alive", "Dead", "Sections"]
            .into_iter()
            .map(|name| {
                let matches: Vec<_> = nodes[0]
                    .children
                    .iter()
                    .filter_map(|child| {
                        let i = child.node.unwrap();
                        (nodes[i].name.value.as_deref() == Some(name)).then_some(i)
                    })
                    .collect();
                NameSelection {
                    parent_node: 0,
                    name: name.into(),
                    status: if matches.is_empty() {
                        NameSelectionStatus::Absent
                    } else {
                        NameSelectionStatus::Unique
                    },
                    matches,
                }
            })
            .collect();
        let bindings = surfaces
            .iter()
            .map(|surface| {
                let owner =
                    nodes
                        .iter()
                        .position(|node| {
                            node.components.entries.iter().any(|entry| {
                                entry.component.target.as_ref().is_some_and(|target| {
                                    target.path_id == surface.collider.path_id
                                })
                            })
                        })
                        .unwrap();
                ColliderWitnessBinding {
                    collider: surface.collider.clone(),
                    collision: surface.collision.clone(),
                    owner_to_root: if owner == 0 { vec![0] } else { vec![owner, 0] },
                    status: WitnessStatus::Resolved,
                    diagnostic: None,
                }
            })
            .collect();
        let witness = PrefabRuntimeWitness {
            schema: 1,
            context: WITNESS_CONTEXT,
            root_node: 0,
            usage: WitnessUsage {
                nodes: nodes.len(),
                links: 0,
                metadata_bytes: 0,
                work_units: 0,
                hashed_bytes: 0,
            },
            nodes,
            named_links,
            colliders: bindings,
            diagnostics: vec![],
            limits: WitnessLimits::default(),
        };
        let box_count = surfaces
            .iter()
            .filter(|s| matches!(s.collision, CollisionRange::Box { .. }))
            .count();
        let triangle_count = surfaces.len() - box_count;
        let prefab = PrefabWitnessImport {
            asset_guid: guid.into(),
            asset_name: "synthetic".into(),
            prefab_path: "Assets/Synthetic.prefab".into(),
            definition: DefinitionWitness {
                source,
                facts: parse_definition_facts(&definition).unwrap(),
            },
            box_count,
            triangle_count,
            ladder_query_volumes: 0,
            use_placement_scale: false,
            collider_surfaces: surfaces,
            collider_queries: vec![],
            witness,
        };
        let floor = [
            [0., 0., 0.],
            [0., 0., 4.],
            [4., 0., 4.],
            [0., 0., 0.],
            [4., 0., 4.],
            [4., 0., 0.],
        ];
        let scene = SceneCache {
            schema: crate::cache::SCHEMA,
            map: "Tutorial".into(),
            sdk_revision: SDK.into(),
            source_version: "synthetic".into(),
            rights_status: "synthetic".into(),
            sources: sources.clone(),
            terrain: Terrain {
                origin: [0., 0.],
                spacing: 4.,
                dimensions: [2, 2],
                heights: vec![0.; 4],
            },
            spawn: [0., 1., 0.],
            yaw_degrees: 0.,
            vertices: floor
                .into_iter()
                .map(|position| RenderVertex {
                    position,
                    color: [1.; 3],
                    uv: [0.; 2],
                    texture: -1,
                })
                .collect(),
            terrain_vertices: 6,
            texture_side: 1,
            textures: vec![],
            instances: vec![Instance {
                id: "original/Tutorial/0".into(),
                asset_guid: guid.into(),
                asset_name: "synthetic".into(),
                vertices: [6, 6],
            }],
            box_colliders: vec![[[1., 0., 1.], [2., 1., 2.]]; box_count],
            triangle_colliders: vec![[[1., 0., 1.], [2., 0., 1.], [1., 0., 2.]]; triangle_count],
            ladders: vec![],
            diagnostics: vec![],
        };
        let report = TutorialWitnessReport {
            schema: 1,
            scope: REPORT_SCOPE,
            sdk_revision: SDK,
            source_version: "synthetic".into(),
            rights_status: "synthetic",
            sources_verified_unchanged: true,
            container,
            sources,
            tag_catalog: catalog(),
            selected_placement_count: 1,
            runtime_parent_context: PARENT_CONTEXT,
            runtime_mutation_context: MUTATION_CONTEXT,
            prefabs: vec![prefab],
            blockers: vec![],
        };
        let mut result = Self {
            scene,
            report,
            definition,
        };
        result.sync_queries();
        result
    }
    fn sync_queries(&mut self) {
        let prefab = &mut self.report.prefabs[0];
        prefab.collider_queries = prefab
            .collider_surfaces
            .iter()
            .zip(&prefab.witness.colliders)
            .map(|(surface, binding)| {
                let owner = &prefab.witness.nodes[binding.owner_to_root[0]];
                let hierarchy: Vec<_> = binding
                    .owner_to_root
                    .iter()
                    .map(|&i| {
                        let node = &prefab.witness.nodes[i];
                        ActivityNode {
                            game_object: surface_object(&node.game_object),
                            active_self: node.active_self.clone(),
                            transform: query_link(node.transform.as_ref().unwrap()),
                            parent_transform: node.parent_transform.as_ref().map(query_link),
                        }
                    })
                    .collect();
                ColliderQueryRecord {
                    collider: surface.collider.clone(),
                    collision: surface.collision.clone(),
                    query: ColliderQuery {
                        owner: query_link(&link(&owner.game_object)),
                        owner_matches_traversed_game_object: Some(true),
                        layer: owner.layer.clone(),
                        tag_id: owner.tag_id.clone(),
                        tag_name: self.report.tag_catalog.resolve(owner.tag_id.value),
                        is_trigger: bool_fact(false),
                        enabled: bool_fact(true),
                        hierarchy: HierarchyActivity {
                            authored_active_in_prefab: Some(
                                hierarchy.iter().all(|n| n.active_self.value == Some(true)),
                            ),
                            owner_to_root: hierarchy,
                            status: HierarchyStatus::CompleteToPrefabRoot,
                            diagnostic: None,
                            inclusion_context: "synthetic",
                        },
                        block_collision_layer_member: Some(true),
                    },
                }
            })
            .collect();
    }
    fn scene_bytes(&self) -> Vec<u8> {
        self.scene.validate().unwrap();
        serde_json::to_vec(&self.scene).unwrap()
    }
    fn records(&self) -> Vec<ColliderRecord> {
        let prefab = &self.report.prefabs[0];
        let mut boxes = 0;
        let mut triangles = 0;
        let mut result = Vec::new();
        for instance in &self.scene.instances {
            for (surface, query) in prefab
                .collider_surfaces
                .iter()
                .zip(&prefab.collider_queries)
            {
                let geometry = match surface.collision {
                    CollisionRange::Box { .. } => {
                        let index = boxes;
                        boxes += 1;
                        GeometryRange::Box { index }
                    }
                    CollisionRange::Mesh {
                        triangles: [start, end],
                    } => {
                        let first = triangles;
                        triangles += end - start;
                        GeometryRange::Triangles {
                            range: [first, triangles],
                        }
                    }
                };
                result.push(ColliderRecord {
                    instance_id: instance.id.clone(),
                    source_collider: super::super::super::source_object(
                        &surface.collider,
                        CONTAINER,
                    )
                    .unwrap(),
                    collider_object_sha256: surface.collider.object_sha256.clone(),
                    source_kind: if surface.collider.class_id == 65 {
                        ColliderKind::Box
                    } else {
                        ColliderKind::Mesh
                    },
                    geometry,
                    material: super::super::super::physical_material(surface, CONTAINER),
                    query: super::super::super::query::authored_query_facts(&query.query),
                });
            }
        }
        result
    }
    fn collision_bytes(&self) -> Vec<u8> {
        CollisionSurfaces::new(
            SceneBinding::from_cache_bytes(&self.scene_bytes()).unwrap(),
            self.records(),
        )
        .unwrap()
        .to_json()
        .unwrap()
    }
    fn run(&self) -> Result<EffectiveSurfaces, String> {
        compile(
            &self.scene_bytes(),
            &self.collision_bytes(),
            &self.report,
            &[DefinitionInput {
                source: &self.report.prefabs[0].definition.source,
                bytes: &self.definition,
            }],
        )
    }
    fn replace_definition(&mut self, text: String) {
        self.definition = text.into_bytes();
        let source = &mut self.report.prefabs[0].definition.source;
        source.sha256 = digest(&self.definition);
        source.bytes = self.definition.len() as u64;
        for item in self
            .scene
            .sources
            .iter_mut()
            .chain(&mut self.report.sources)
        {
            if item.path == source.path {
                *item = source.clone();
            }
        }
        self.report.prefabs[0].definition.facts = parse_definition_facts(&self.definition).unwrap();
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn tag_id(tag: &str) -> u16 {
    20000
        + ["Large", "Medium", "Small", "Clip"]
            .iter()
            .position(|&s| s == tag)
            .unwrap() as u16
}
fn catalog() -> TagCatalog {
    let mut layers = vec![String::new(); 32];
    for (index, name) in [
        (15, "Large"),
        (16, "Medium"),
        (17, "Small"),
        (20, "Ground"),
        (21, "Clip"),
    ] {
        layers[index] = name.into();
    }
    TagCatalog {
        sdk_revision: SDK,
        sdk_tag_manager_sha256: TAG_SDK_SHA,
        unity_version: "synthetic".into(),
        serialized_format: 22,
        endianness: 0,
        target_platform: 19,
        object_path_id: "3".into(),
        object_bytes: 64,
        object_class_id: 78,
        object_sha256: "d".repeat(64),
        custom_tags: ["Large", "Medium", "Small", "Clip"]
            .map(str::to_owned)
            .to_vec(),
        layers,
        numeric_mapping_evidence: "synthetic",
    }
}
fn object_fixture(id: usize, class: i32) -> WitnessObject {
    WitnessObject {
        serialized_file: CAB.into(),
        path_id: id.to_string(),
        class_id: class,
        object_bytes: 64,
        object_sha256: Some(digest(format!("synthetic:{id}:{class}").as_bytes())),
        status: WitnessStatus::Resolved,
        diagnostic: None,
    }
}
fn surface_object(object: &WitnessObject) -> SurfaceObject {
    SurfaceObject {
        serialized_file: object.serialized_file.clone(),
        path_id: object.path_id.clone(),
        class_id: object.class_id,
        object_bytes: object.object_bytes,
        object_sha256: object.object_sha256.clone().unwrap(),
    }
}
fn link(object: &WitnessObject) -> WitnessLink {
    WitnessLink {
        raw: Some(RawMaterialPointer {
            file_id: 0,
            path_id: object.path_id.clone(),
        }),
        status: WitnessStatus::Resolved,
        target: Some(object.clone()),
        diagnostic: None,
    }
}
fn null_link() -> WitnessLink {
    WitnessLink {
        raw: Some(RawMaterialPointer {
            file_id: 0,
            path_id: "0".into(),
        }),
        status: WitnessStatus::AuthoredNull,
        target: None,
        diagnostic: None,
    }
}
fn query_link(link: &WitnessLink) -> SourceLink {
    SourceLink {
        raw: link.raw.clone(),
        status: if link.status == WitnessStatus::AuthoredNull {
            ReferenceStatus::AuthoredNull
        } else {
            ReferenceStatus::Resolved
        },
        target: link.target.as_ref().map(surface_object),
        diagnostic: None,
    }
}
fn bool_fact(value: bool) -> SourceFact<bool> {
    SourceFact {
        status: FactStatus::Present,
        raw: Some(RawScalar::Boolean(value)),
        value: Some(value),
        diagnostic: None,
    }
}
fn int_fact<T: Copy + Into<u64>>(value: T) -> SourceFact<T> {
    SourceFact {
        status: FactStatus::Present,
        raw: Some(RawScalar::Unsigned(value.into().to_string())),
        value: Some(value),
        diagnostic: None,
    }
}
fn name_fact(value: &str) -> SourceFact<String> {
    SourceFact {
        status: FactStatus::Present,
        raw: Some(RawScalar::String(value.into())),
        value: Some(value.into()),
        diagnostic: None,
    }
}
fn node(index: usize, name: &str, layer: u8, tag: u16) -> NodeWitness {
    let game_object = object_fixture(100 * index + 1, 1);
    let transform = object_fixture(100 * index + 2, 4);
    NodeWitness {
        game_object: game_object.clone(),
        name: name_fact(name),
        active_self: bool_fact(true),
        layer: int_fact(layer),
        tag_id: int_fact(tag),
        components: ComponentInventory {
            status: WitnessStatus::Resolved,
            entries: vec![ComponentWitness {
                ordinal: 0,
                component: link(&transform),
                owner: Some(link(&game_object)),
                owner_matches_node: Some(true),
            }],
            rigidbody_presence: RigidbodyPresence::ConfirmedAbsent,
            rigidbody_ordinals: vec![],
            diagnostic: None,
        },
        transform: Some(link(&transform)),
        parent_transform: Some(null_link()),
        children_status: WitnessStatus::Resolved,
        children: vec![],
        diagnostic: None,
    }
}
fn add_child(
    nodes: &mut Vec<NodeWitness>,
    parents: &mut Vec<Option<usize>>,
    name: &str,
    layer: u8,
    tag: u16,
) -> usize {
    let index = nodes.len();
    let mut child = node(index, name, layer, tag);
    let parent_transform = nodes[0]
        .transform
        .as_ref()
        .unwrap()
        .target
        .as_ref()
        .unwrap()
        .clone();
    child.parent_transform = Some(link(&parent_transform));
    let ordinal = nodes[0].children.len();
    nodes[0].children.push(ChildWitness {
        ordinal,
        transform: child.transform.clone().unwrap(),
        game_object: Some(link(&child.game_object)),
        parent_transform: Some(link(&parent_transform)),
        node: Some(index),
        status: WitnessStatus::Resolved,
        diagnostic: None,
    });
    nodes.push(child);
    parents.push(Some(0));
    index
}
fn add_collider(
    nodes: &mut [NodeWitness],
    surfaces: &mut Vec<ColliderSurface>,
    owner: usize,
    is_box: bool,
) {
    let class = if is_box { 65 } else { 64 };
    let object = object_fixture(100 * owner + 10 + surfaces.len(), class);
    let node = &mut nodes[owner];
    let ordinal = node.components.entries.len();
    node.components.entries.push(ComponentWitness {
        ordinal,
        component: link(&object),
        owner: Some(link(&node.game_object)),
        owner_matches_node: Some(true),
    });
    let collision = if is_box {
        CollisionRange::Box {
            ordinal: surfaces
                .iter()
                .filter(|s| matches!(s.collision, CollisionRange::Box { .. }))
                .count(),
        }
    } else {
        CollisionRange::Mesh { triangles: [0, 1] }
    };
    surfaces.push(ColliderSurface {
        collider: surface_object(&object),
        collision,
        material: ColliderMaterial {
            raw: None,
            status: MaterialStatus::Resolved,
            target: Some(surface_object(&object_fixture(900, 134))),
            name: Some("Synthetic_Static".into()),
            diagnostic: None,
        },
    });
}

#[test]
fn static_queries_keep_c1_geometry_unknown_material_and_exact_writer_fingerprint() {
    let mut f = Fixture::new(Profile::Tutorial);
    f.report.prefabs[0].collider_surfaces[0].material.status = MaterialStatus::AuthoredNull;
    let result = f.run().unwrap();
    assert!(result.records()[0].included());
    assert!(matches!(
        result.collision().colliders()[0].material,
        PhysicalMaterial::Pending { .. }
    ));
    assert_eq!(result.records()[0].geometry(), &f.records()[0].geometry);
    let mut pretty = serde_json::to_vec_pretty(&f.report).unwrap();
    pretty.push(b'\n');
    assert_eq!(result.witness_sha256(), digest(&pretty));
    assert!(result.terrain().included());
    assert_eq!(
        result.terrain().query.hit_transform,
        HitTransform::ColliderOwner
    );
}

#[test]
fn intact_poster_activation_is_explicit_and_never_authored_activity() {
    let mut f = Fixture::new(Profile::Poster);
    f.report.prefabs[0].witness.nodes[1].active_self = bool_fact(false);
    f.sync_queries();
    let result = f.run().unwrap();
    assert!(matches!(
        result.collision().colliders()[0].query,
        QueryFacts::Resolved { active: false, .. }
    ));
    assert!(result.records()[0].query().active);
    assert!(result.records()[0].included());
    let text = String::from_utf8(f.definition.clone())
        .unwrap()
        .replace("Rubble_Health 1", "Rubble_Health 0");
    f.replace_definition(text);
    assert!(f.run().unwrap_err().contains("positive source health"));
}

#[test]
fn camera_layer17_is_excluded_and_tank_clip21_survives_no_op_repairs() {
    let camera = Fixture::new(Profile::Camera).run().unwrap();
    assert_eq!(camera.records().len(), 1);
    assert!(!camera.records()[0].included());
    assert_eq!(camera.records()[0].query().layer, 17);
    let tank = Fixture::new(Profile::Tank).run().unwrap();
    assert_eq!(tank.records().len(), 2);
    assert!(tank.records().iter().all(EffectiveRecord::included));
    assert_eq!(tank.records()[1].query().layer, 21);
    assert_eq!(tank.records()[1].query().tag, "Clip");
    assert_eq!(
        tank.records()[1].source_collider(),
        &tank.collision().colliders()[1].source_collider
    );
}

#[test]
fn source_hash_raw_definition_and_unknown_behavior_are_separate_failures() {
    let mut f = Fixture::new(Profile::Table);
    f.definition.push(b' ');
    assert!(f.run().unwrap_err().contains("fingerprint"));
    let mut f = Fixture::new(Profile::Tutorial);
    f.replace_definition(format!(
        "{}Conditions 0\n",
        String::from_utf8(f.definition.clone()).unwrap()
    ));
    assert!(f.run().unwrap_err().contains("unsupported field"));
    let mut f = Fixture::new(Profile::Tutorial);
    let text = String::from_utf8(f.definition.clone())
        .unwrap()
        .replace("Type Large", "Type NPC");
    f.replace_definition(text);
    assert!(f.run().unwrap_err().contains("Type/clip-prefab"));
}

#[test]
fn unresolved_inventory_false_absence_bad_owners_and_cycles_are_rejected() {
    let mut f = Fixture::new(Profile::Tutorial);
    f.report.prefabs[0].witness.nodes[0].components.status = WitnessStatus::Unresolved;
    assert!(f.run().is_err());
    let mut f = Fixture::new(Profile::Tutorial);
    let n = &mut f.report.prefabs[0].witness.nodes[0];
    n.components.entries.push(ComponentWitness {
        ordinal: 2,
        component: link(&object_fixture(500, 54)),
        owner: Some(link(&n.game_object)),
        owner_matches_node: Some(true),
    });
    assert!(f.run().is_err());
    let mut f = Fixture::new(Profile::Tutorial);
    f.report.prefabs[0].witness.nodes[0].components.entries[0].owner =
        Some(link(&object_fixture(999, 1)));
    assert!(f.run().is_err());
    let mut f = Fixture::new(Profile::Tank);
    f.report.prefabs[0].witness.nodes[0].children[0].node = Some(0);
    assert!(f.run().is_err());
}

#[test]
fn model_repair_and_query_owner_joins_must_be_proved_no_ops() {
    let mut f = Fixture::new(Profile::Ladder);
    f.report.prefabs[0].witness.nodes[1].layer = int_fact(17_u8);
    assert!(f.run().unwrap_err().contains("Model_0"));
    let mut f = Fixture::new(Profile::Tank);
    f.report.prefabs[0].collider_queries.swap(0, 1);
    assert!(f.run().is_err());
    let mut f = Fixture::new(Profile::Tutorial);
    f.report.prefabs[0].collider_queries[0].query.layer = int_fact(16_u8);
    assert!(f.run().is_err());
}

#[test]
fn every_placed_record_joins_its_instance_and_unchanged_c1_bytes() {
    let mut f = Fixture::new(Profile::Tutorial);
    let mut second = f.scene.instances[0].clone();
    second.id = "original/Tutorial/1".into();
    f.scene.instances.push(second);
    f.scene
        .triangle_colliders
        .push(f.scene.triangle_colliders[0]);
    f.report.selected_placement_count = 2;
    let result = f.run().unwrap();
    assert_eq!(result.records().len(), 2);
    assert_eq!(
        result.records()[1].geometry(),
        &GeometryRange::Triangles { range: [1, 2] }
    );
    let scene = f.scene_bytes();
    let mut records = f.records();
    records[1].instance_id = "unknown-instance".into();
    let collision =
        CollisionSurfaces::new(SceneBinding::from_cache_bytes(&scene).unwrap(), records)
            .unwrap()
            .to_json()
            .unwrap();
    assert!(
        compile(
            &scene,
            &collision,
            &f.report,
            &[DefinitionInput {
                source: &f.report.prefabs[0].definition.source,
                bytes: &f.definition
            }]
        )
        .is_err()
    );
    let old_collision = f.collision_bytes();
    f.scene.yaw_degrees = 1.;
    assert!(
        compile(
            &f.scene_bytes(),
            &old_collision,
            &f.report,
            &[DefinitionInput {
                source: &f.report.prefabs[0].definition.source,
                bytes: &f.definition
            }]
        )
        .is_err()
    );
}

#[test]
fn c1_hash_query_material_and_report_context_cannot_be_substituted() {
    let f = Fixture::new(Profile::Tutorial);
    let scene = f.scene_bytes();
    for fault in 0..3 {
        let mut records = f.records();
        match fault {
            0 => records[0].collider_object_sha256 = "f".repeat(64),
            1 => {
                records[0].query = QueryFacts::Resolved {
                    layer: 16,
                    tag: "Medium".into(),
                    enabled: true,
                    active: true,
                    trigger: false,
                }
            }
            _ => {
                records[0].material = PhysicalMaterial::Pending {
                    reason: "unrelated".into(),
                }
            }
        }
        let collision =
            CollisionSurfaces::new(SceneBinding::from_cache_bytes(&scene).unwrap(), records)
                .unwrap()
                .to_json()
                .unwrap();
        assert!(
            compile(
                &scene,
                &collision,
                &f.report,
                &[DefinitionInput {
                    source: &f.report.prefabs[0].definition.source,
                    bytes: &f.definition
                }]
            )
            .is_err()
        );
    }
    let mut f = Fixture::new(Profile::Tutorial);
    f.report.sources_verified_unchanged = false;
    assert!(f.run().is_err());
}
