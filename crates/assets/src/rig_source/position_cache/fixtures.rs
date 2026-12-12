//! Entirely author-created owned data for the private borrowed-view checks.
//! This does not construct a live pair, SourceRig, sealed proof or decoder input.

use super::{
    payload::{AttributeView, ExtraView, InfluenceView},
    view::{LegacySkinView, MeshView, PairView, Submeshes},
};
use crate::{
    bundle::character::{
        CharacterIdentity,
        geometry::{
            attributes::{
                AttributeMetadata, AttributePresence, DecodedRepresentation, SourceDescriptor,
            },
            influences::InfluenceMetadata,
        },
        hierarchy::BoneNode,
        preflight::{BoundMeshPreflight, DecodedMeshPreflight},
        raw_mesh::{
            BlendShapeCounts, LayoutEvidence, RawChannel, RawMeshEvidence, RawMeshLimits,
            RawMeshUsage, RawSkinPresence, RawStream, RawSubMesh,
        },
        root_bone::{
            RendererRootBone,
            joins::{self, RootBoneJoin, RootBoneJoinStatus, RootBonePointer},
            tail::{PrefixFacts, RawAabb, RawPPtr, TailEvidence},
        },
        skin::{BindPose, BindPoseStorage},
    },
    cache::SourceFile,
    rig_source::{ObjectIdentity, SourceBinding, SourceNode},
};

pub(super) struct Fixture {
    pub(super) schemas: [u32; 4],
    pub(super) sources_unchanged: bool,
    pub(super) layout_unchanged: bool,
    pub(super) sources: Vec<SourceFile>,
    pub(super) layout_source: SourceFile,
    pub(super) layout_fingerprint: String,
    pub(super) content_generation: [u8; 32],
    pub(super) graph_generation: [u8; 32],
    pub(super) payload_generation: String,
    pub(super) graph_label: String,
    pub(super) root_graph_label: String,
    pub(super) nodes: Vec<SourceNode>,
    pub(super) original_nodes: Vec<BoneNode>,
    pub(super) bindings: Vec<SourceBinding>,
    pub(super) skins: Vec<LegacySkin>,
    pub(super) preflights: Vec<DecodedMeshPreflight>,
    pub(super) roots: Vec<RendererRootBone>,
    pub(super) meshes: Vec<Mesh>,
}

pub(super) struct LegacySkin {
    pub(super) renderer: CharacterIdentity,
    pub(super) mesh: CharacterIdentity,
    pub(super) node: usize,
    pub(super) palette: Vec<usize>,
    pub(super) bind_count: Option<usize>,
    pub(super) binds: Vec<BindPose>,
}

pub(super) struct Mesh {
    pub(super) renderer: CharacterIdentity,
    pub(super) mesh: CharacterIdentity,
    pub(super) graph: String,
    pub(super) palette: Vec<usize>,
    pub(super) raw: BoundMeshPreflight,
    pub(super) attributes: Attributes,
    pub(super) influences: Influences,
    pub(super) submeshes: Vec<Submesh>,
    pub(super) legacy_digest: String,
    pub(super) payload_digest: String,
}

pub(super) struct Attributes {
    pub(super) positions: Vec<[f32; 3]>,
    pub(super) normals: Option<Vec<[f32; 3]>>,
    pub(super) extras: [Option<Extra>; 10],
    pub(super) metadata: [AttributeMetadata; 12],
    pub(super) normalization_applied: bool,
    pub(super) numeric_bytes: u64,
}

pub(super) struct Extra {
    pub(super) dimension: usize,
    pub(super) values: Vec<f32>,
    pub(super) source: SourceDescriptor,
    pub(super) representation: DecodedRepresentation,
}

pub(super) struct Influences {
    pub(super) vertex_count: usize,
    pub(super) dimension: usize,
    pub(super) weights: Vec<u32>,
    pub(super) slots: Vec<u32>,
    pub(super) metadata: InfluenceMetadata,
}

#[derive(Clone)]
pub(super) struct Submesh {
    pub(super) ordinal: usize,
    pub(super) raw: RawSubMesh,
    pub(super) indices: Vec<u32>,
}

impl Fixture {
    pub(super) fn new() -> Self {
        let original_nodes = vec![
            node(0, None, 0, vec![1, 2]),
            node(1, Some(0), 0, vec![]),
            node(2, Some(0), 1, vec![]),
        ];
        let graph_label = joins::graph_fingerprint(&original_nodes).unwrap();
        let nodes = original_nodes
            .iter()
            .map(|node| SourceNode {
                transform: object(&node.transform),
                owner: object(&node.game_object),
                parent: node.parent,
                translation: node.local_position,
                rotation_xyzw: node.local_rotation_xyzw,
                scale: node.local_scale,
            })
            .collect();
        let layout_fingerprint = "5".repeat(64);
        let mut bindings = Vec::new();
        let mut skins = Vec::new();
        let mut preflights = Vec::new();
        let mut roots = Vec::new();
        let mut meshes = Vec::new();
        for (skin_index, dimension) in [2, 4].into_iter().enumerate() {
            let renderer = identity(137, 300 + skin_index as i64);
            let mesh_id = identity(43, 400 + skin_index as i64);
            let renderer_node = skin_index + 1;
            let root_bone_node = if skin_index == 0 { 2 } else { 0 };
            let palette = vec![2, 0];
            let rows = bind_rows();
            let binds = rows
                .iter()
                .map(|row| BindPose {
                    values: row.map(f64::from),
                    storage: BindPoseStorage::CoreFlatSerializedOrder,
                    source_width_mask: 1,
                    nonsingular: true,
                    determinant: Some(2.25),
                })
                .collect();
            bindings.push(SourceBinding {
                renderer: object(&renderer),
                mesh: object(&mesh_id),
                renderer_node,
                root_bone_node,
                palette_nodes: palette.clone(),
                bind_rows: rows,
            });
            skins.push(LegacySkin {
                renderer: renderer.clone(),
                mesh: mesh_id.clone(),
                node: renderer_node,
                palette: palette.clone(),
                bind_count: Some(palette.len()),
                binds,
            });
            let raw = raw_mesh(mesh_id.object_bytes, dimension);
            let attributes = attributes(&raw);
            let influences = influences(&raw, dimension);
            let legacy_digest = if skin_index == 0 { "7" } else { "8" }.repeat(64);
            let payload_digest = if skin_index == 0 { "9" } else { "a" }.repeat(64);
            preflights.push(DecodedMeshPreflight {
                preflight: BoundMeshPreflight {
                    object: mesh_id.clone(),
                    raw: raw.clone(),
                },
                exact_pin_guard_retained: true,
                decoder_calls: 1,
                geometry_sha256: legacy_digest.clone(),
                decoded_vertices: 3,
                decoded_indices: 3,
            });
            roots.push(root(
                &renderer,
                renderer_node,
                root_bone_node,
                &palette,
                &original_nodes,
                &graph_label,
                &layout_fingerprint,
            ));
            meshes.push(Mesh {
                renderer,
                mesh: mesh_id.clone(),
                graph: graph_label.clone(),
                palette,
                submeshes: vec![Submesh {
                    ordinal: 0,
                    raw: raw.sub_meshes[0].clone(),
                    indices: vec![2, 0, 1],
                }],
                raw: BoundMeshPreflight {
                    object: mesh_id,
                    raw,
                },
                attributes,
                influences,
                legacy_digest,
                payload_digest,
            });
        }
        Self {
            schemas: [1; 4],
            sources_unchanged: true,
            layout_unchanged: true,
            sources: vec![
                source("resources.assets", 1024, '1'),
                source("globalgamemanagers.assets", 2048, '2'),
                source("globalgamemanagers", 4096, '3'),
            ],
            layout_source: source("Bundles/core.masterbundle", 8192, '4'),
            layout_fingerprint,
            content_generation: [0x33; 32],
            graph_generation: super::preflight::digest(&graph_label).unwrap(),
            payload_generation: "6".repeat(64),
            root_graph_label: graph_label.clone(),
            graph_label,
            nodes,
            original_nodes,
            bindings,
            skins,
            preflights,
            roots,
            meshes,
        }
    }

    pub(super) fn view(&self) -> PairView<'_> {
        PairView {
            schemas: self.schemas,
            sources_unchanged: self.sources_unchanged,
            layout_unchanged: self.layout_unchanged,
            sources: &self.sources,
            layout_source: &self.layout_source,
            layout_fingerprint: &self.layout_fingerprint,
            content_generation: &self.content_generation,
            graph_generation: &self.graph_generation,
            payload_generation: &self.payload_generation,
            graph_label: &self.graph_label,
            root_graph_label: &self.root_graph_label,
            nodes: &self.nodes,
            original_nodes: &self.original_nodes,
            bindings: &self.bindings,
            skins: std::array::from_fn(|i| {
                self.skins.get(i).map(|skin| LegacySkinView {
                    renderer: &skin.renderer,
                    mesh: &skin.mesh,
                    node: skin.node,
                    palette: &skin.palette,
                    bind_count: skin.bind_count,
                    binds: &skin.binds,
                })
            }),
            preflights: &self.preflights,
            roots: &self.roots,
            meshes: std::array::from_fn(|i| self.meshes.get(i).map(Mesh::view)),
        }
    }
}

impl Mesh {
    pub(super) fn view(&self) -> MeshView<'_> {
        MeshView {
            renderer: &self.renderer,
            mesh: &self.mesh,
            graph: &self.graph,
            palette: &self.palette,
            raw: &self.raw,
            attributes: AttributeView {
                positions: &self.attributes.positions,
                normals: self.attributes.normals.as_deref(),
                extras: std::array::from_fn(|i| {
                    self.attributes.extras[i].as_ref().map(|extra| ExtraView {
                        dimension: extra.dimension,
                        values: &extra.values,
                        source: &extra.source,
                        representation: extra.representation,
                    })
                }),
                metadata: &self.attributes.metadata,
                normalization_applied: self.attributes.normalization_applied,
                numeric_bytes: self.attributes.numeric_bytes,
            },
            influences: InfluenceView {
                vertex_count: self.influences.vertex_count,
                dimension: self.influences.dimension,
                weights: &self.influences.weights,
                slots: &self.influences.slots,
                metadata: &self.influences.metadata,
            },
            submeshes: Submeshes::Authored(&self.submeshes),
            legacy_digest: &self.legacy_digest,
            payload_digest: &self.payload_digest,
        }
    }
}

fn source(path: &str, bytes: u64, hash: char) -> SourceFile {
    SourceFile {
        path: path.into(),
        bytes,
        sha256: hash.to_string().repeat(64),
    }
}
fn identity(class_id: i32, path_id: i64) -> CharacterIdentity {
    CharacterIdentity {
        serialized_file: "resources.assets".into(),
        path_id: path_id.to_string(),
        class_id,
        object_bytes: match class_id {
            43 => 512,
            // Prefix148 + one material12 + two bones24 + authored tail40.
            137 => 224,
            _ => 256,
        },
        object_sha256: "b".repeat(64),
    }
}
fn object(id: &CharacterIdentity) -> ObjectIdentity {
    ObjectIdentity {
        serialized_file: id.serialized_file.clone(),
        path_id: id.path_id.parse().unwrap(),
        class_id: id.class_id,
        object_bytes: id.object_bytes,
        object_sha256: super::preflight::digest(&id.object_sha256).unwrap(),
    }
}
fn node(
    index: usize,
    parent: Option<usize>,
    child_ordinal: usize,
    children: Vec<usize>,
) -> BoneNode {
    BoneNode {
        game_object: identity(1, 100 + index as i64),
        transform: identity(4, 200 + index as i64),
        name: format!("author_node_{index}"),
        parent,
        child_ordinal,
        children,
        local_position: [index as f32, -0.0, 0.25],
        local_rotation_xyzw: [-0.0, 0.0, 0.0, 1.0],
        local_scale: [1.0, 2.0, 1.0],
    }
}
fn bind_rows() -> Vec<[f32; 16]> {
    vec![
        [
            2.0, 0.25, -0.0, 3.0, 0.0, 1.5, 0.5, -2.0, -0.0, 0.0, 0.75, 4.0, -0.0, 0.0, 0.0, 1.0,
        ],
        [
            1.0, -0.0, 0.5, -4.0, 0.25, 2.0, 0.0, 3.0, 0.0, 0.0, 1.0, 2.0, 0.0, -0.0, 0.0, 1.0,
        ],
    ]
}

fn raw_mesh(object_bytes: u64, dimension: usize) -> RawMeshEvidence {
    let mut channels: Vec<_> = (0..14)
        .map(|ordinal| RawChannel {
            ordinal,
            stream: 0,
            offset: 0,
            format: 0,
            dimension_raw: 0,
            dimension: 0,
        })
        .collect();
    for (ordinal, stream, offset, format, dim) in [
        (0, 0, 0, 0, 3),
        (1, 0, 12, 0, 3),
        (2, 0, 24, 0, 4),
        (3, 1, 0, 2, 4),
        (4, 1, 4, 0, 2),
        (12, 2, 0, 0, dimension as u8),
        (13, 2, (dimension * 4) as u8, 10, dimension as u8),
    ] {
        channels[ordinal] = RawChannel {
            ordinal,
            stream,
            offset,
            format,
            dimension_raw: dim,
            dimension: dim,
        };
    }
    RawMeshEvidence {
        schema: 1,
        layout: LayoutEvidence {
            unity_version: "2022.3.62f3",
            serialized_version: 22,
            endianness: 0,
            target_platform: 19,
            class_id: 43,
            old_type_hash_hex: "c18fd529f71dbfc0f9b3cdbfb98ea7cd",
            object_byte_start: 4,
            is_stripped_type: false,
            script_type_index: -1,
            type_tree_enabled: false,
        },
        limits: RawMeshLimits::default(),
        name: "author_mesh".into(),
        object_bytes,
        consumed_bytes: object_bytes,
        sub_meshes: vec![RawSubMesh {
            first_byte: 6,
            index_count: 3,
            topology: 0,
            base_vertex: 0,
            first_vertex: 0,
            vertex_count: 3,
        }],
        blend_shapes: BlendShapeCounts::default(),
        bind_pose_count: 2,
        bone_hash_count: 2,
        root_bone_name_hash: 0,
        bone_aabb_count: 0,
        variable_bone_weight_count: 0,
        mesh_compression: 0,
        readability_raw: [0; 3],
        index_format: 0,
        index_count: 6,
        index_bytes: 12,
        vertex_count: 3,
        channels,
        streams: vec![
            RawStream {
                ordinal: 0,
                offset: 0,
                stride: 40,
            },
            RawStream {
                ordinal: 1,
                offset: 128,
                stride: 12,
            },
            RawStream {
                ordinal: 2,
                offset: 176,
                stride: (dimension * 8) as u64,
            },
        ],
        resident_vertex_bytes: (176 + 3 * dimension * 8) as u64,
        skin: RawSkinPresence {
            legacy_skin_serialized: false,
            weights_present: true,
            indices_present: true,
            weight_dimension_raw: Some(dimension as u8),
            index_dimension_raw: Some(dimension as u8),
            weight_components: Some(dimension as u8),
            index_components: Some(dimension as u8),
            weight_value_count: (3 * dimension) as u64,
            index_value_count: (3 * dimension) as u64,
            projection_status: "author_created_fixture",
        },
        packed: vec![],
        uv_info: 0,
        usage_flags: 0,
        cooking_options: 0,
        baked_convex_bytes: 0,
        baked_triangle_bytes: 0,
        stream_offset: 0,
        stream_size: 0,
        stream_path: String::new(),
        usage: RawMeshUsage::default(),
    }
}

fn attributes(raw: &RawMeshEvidence) -> Attributes {
    let metadata = std::array::from_fn(|channel| {
        let source = raw.channels.get(channel).map(SourceDescriptor::from);
        let present = source.is_some_and(|source| source.dimension != 0);
        AttributeMetadata {
            channel,
            source,
            presence: if present {
                AttributePresence::Present
            } else {
                AttributePresence::DeclaredAbsent
            },
            decoded_dimension: source
                .filter(|_| present)
                .map(|source| usize::from(source.dimension)),
            scalar_values: source
                .filter(|_| present)
                .map_or(0, |source| u64::from(source.dimension) * 3),
            decoded_representation: present.then_some(if channel == 3 {
                DecodedRepresentation::Unorm8DecodedF32NotSourceBytes
            } else {
                DecodedRepresentation::SourceFloat32
            }),
        }
    });
    let extra = |channel: usize, values: Vec<f32>| Extra {
        dimension: metadata[channel].decoded_dimension.unwrap(),
        values,
        source: metadata[channel].source.unwrap(),
        representation: metadata[channel].decoded_representation.unwrap(),
    };
    let mut extras = std::array::from_fn(|_| None);
    extras[0] = Some(extra(2, [2.0, -0.0, 0.0, 0.25].repeat(3)));
    extras[1] = Some(extra(3, [0.5, 0.25, 1.0, 1.0].repeat(3)));
    extras[2] = Some(extra(4, [0.25, -0.0].repeat(3)));
    Attributes {
        positions: vec![[-0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        // Deliberately nonunit and zero normals are admitted source diagnostics.
        normals: Some(vec![[0.0, 0.0, 0.0], [2.0, -0.0, 0.0], [0.0, 0.0, 1.0]]),
        extras,
        metadata,
        normalization_applied: false,
        numeric_bytes: 192,
    }
}
fn influences(raw: &RawMeshEvidence, dimension: usize) -> Influences {
    let weights: Vec<f32> = if dimension == 2 {
        [1.0, -0.0].repeat(3)
    } else {
        [0.5, 0.25, 0.25, -0.0].repeat(3)
    };
    let slots = if dimension == 2 {
        [0, 1].repeat(3)
    } else {
        [1, 0, 1, 0].repeat(3)
    };
    Influences {
        vertex_count: 3,
        dimension,
        weights: weights.into_iter().map(f32::to_bits).collect(),
        slots,
        metadata: InfluenceMetadata {
            status: "authored_components_verified_source_only",
            vertex_count: 3,
            dimension,
            weight_scalar_count: 3 * dimension,
            index_scalar_count: 3 * dimension,
            numeric_bytes: 3 * dimension * 8,
            excluded_padding_weight_count: 3 * (4 - dimension),
            excluded_padding_index_count: 3 * (4 - dimension),
            decoded_fixed4_transient_bytes: 96,
            weight_sum_tolerance: 1e-4,
            minimum_weight_sum: 1.0,
            maximum_weight_sum: 1.0,
            maximum_sum_error: 0.0,
            duplicate_palette_slot_vertices: if dimension == 4 { 3 } else { 0 },
            weight_channel: raw.channels[12].clone(),
            index_channel: raw.channels[13].clone(),
            skin_stream: raw.streams[2].clone(),
        },
    }
}

fn root(
    renderer: &CharacterIdentity,
    renderer_node: usize,
    root_node: usize,
    palette: &[usize],
    nodes: &[BoneNode],
    graph: &str,
    layout: &str,
) -> RendererRootBone {
    let target = &nodes[root_node];
    let pointer = target.transform.path_id.parse().unwrap();
    RendererRootBone {
        renderer: renderer.clone(),
        raw: Some(TailEvidence {
            schema: 1,
            layout_fingerprint: layout.into(),
            old_type_hash_hex: "3b77c18ac0a8bce8b69803db72f96b7f",
            object_sha256: renderer.object_sha256.clone(),
            object_byte_start: 4,
            object_bytes: renderer.object_bytes,
            prefix_bytes: renderer.object_bytes - 40,
            tail_bytes: 40,
            consumed_bytes: renderer.object_bytes,
            prefix: PrefixFacts {
                materials: 1,
                bones: palette.len() as u64,
                blend_shape_weights: 0,
                core_trailing_bytes: 40,
            },
            root_bone: RawPPtr {
                file_id: 0,
                path_id: pointer,
            },
            aabb: RawAabb {
                center_bits: [0; 3],
                extent_bits: [1.0_f32.to_bits(); 3],
                finite: true,
                extent_nonnegative: true,
            },
            dirty_aabb_raw: 0,
            padding: [0; 3],
            work_units: 1,
        }),
        join: RootBoneJoin {
            status: RootBoneJoinStatus::Resolved,
            graph_fingerprint: graph.into(),
            renderer: Some(renderer.clone()),
            renderer_node: Some(renderer_node),
            renderer_owner: Some(nodes[renderer_node].game_object.clone()),
            raw: Some(RootBonePointer {
                file_id: 0,
                path_id: target.transform.path_id.clone(),
            }),
            target: Some(target.transform.clone()),
            target_owner: Some(target.game_object.clone()),
            target_parent: target.parent.map(|p| nodes[p].transform.clone()),
            target_children: target
                .children
                .iter()
                .map(|&child| nodes[child].transform.clone())
                .collect(),
            root_bone_node: Some(root_node),
            palette_nodes: palette.to_vec(),
            diagnostic: None,
        },
        diagnostic: None,
    }
}
