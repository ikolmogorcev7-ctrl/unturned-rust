//! Private borrowed adapter. Author fixtures exercise the same checks without
//! constructing SourceRig, CharacterSourcePair or any sealed source proof.
use super::payload::{AttributeView, InfluenceView};
use crate::{
    bundle::character::{
        CharacterIdentity,
        geometry::{SourceSkinnedMesh, SourceSubMesh},
        hierarchy::BoneNode,
        preflight::{BoundMeshPreflight, DecodedMeshPreflight},
        raw_mesh::RawSubMesh,
        root_bone::RendererRootBone,
        skin::BindPose,
    },
    cache::{SourceFile, character::Result},
    rig_source::{SourceBinding, SourceNode, from_audit::CharacterSourcePair},
};

pub(super) struct PairView<'a> {
    pub schemas: [u32; 4],
    pub sources_unchanged: bool,
    pub layout_unchanged: bool,
    pub sources: &'a [SourceFile],
    pub layout_source: &'a SourceFile,
    pub layout_fingerprint: &'a str,
    pub content_generation: &'a [u8; 32],
    pub graph_generation: &'a [u8; 32],
    pub payload_generation: &'a str,
    pub graph_label: &'a str,
    pub root_graph_label: &'a str,
    pub nodes: &'a [SourceNode],
    pub original_nodes: &'a [BoneNode],
    pub bindings: &'a [SourceBinding],
    pub skins: [Option<LegacySkinView<'a>>; 2],
    pub preflights: &'a [DecodedMeshPreflight],
    pub roots: &'a [RendererRootBone],
    pub meshes: [Option<MeshView<'a>>; 2],
}
pub(super) struct LegacySkinView<'a> {
    pub renderer: &'a CharacterIdentity,
    pub mesh: &'a CharacterIdentity,
    pub node: usize,
    pub palette: &'a [usize],
    pub bind_count: Option<usize>,
    pub binds: &'a [BindPose],
}
pub(super) struct MeshView<'a> {
    pub renderer: &'a CharacterIdentity,
    pub mesh: &'a CharacterIdentity,
    pub graph: &'a str,
    pub palette: &'a [usize],
    pub raw: &'a BoundMeshPreflight,
    pub attributes: AttributeView<'a>,
    pub influences: InfluenceView<'a>,
    pub submeshes: Submeshes<'a>,
    pub legacy_digest: &'a str,
    pub payload_digest: &'a str,
}
pub(super) struct SubmeshView<'a> {
    pub ordinal: usize,
    pub raw: &'a RawSubMesh,
    pub indices: &'a [u32],
}
pub(super) enum Submeshes<'a> {
    Live(&'a [SourceSubMesh]),
    #[cfg(test)]
    Authored(&'a [super::fixtures::Submesh]),
}
impl Submeshes<'_> {
    pub fn len(&self) -> usize {
        match self {
            Self::Live(values) => values.len(),
            #[cfg(test)]
            Self::Authored(values) => values.len(),
        }
    }
    pub fn get(&self, index: usize) -> SubmeshView<'_> {
        match self {
            Self::Live(values) => {
                let value = &values[index];
                SubmeshView {
                    ordinal: value.ordinal(),
                    raw: value.source(),
                    indices: value.indices(),
                }
            }
            #[cfg(test)]
            Self::Authored(values) => {
                let value = &values[index];
                SubmeshView {
                    ordinal: value.ordinal,
                    raw: &value.raw,
                    indices: &value.indices,
                }
            }
        }
    }
}
impl MeshView<'_> {
    pub fn flat_index_count(&self) -> Result<usize> {
        let mut total = 0usize;
        for i in 0..self.submeshes.len() {
            total = total
                .checked_add(self.submeshes.get(i).indices.len())
                .ok_or("Character flattened index count overflow")?;
        }
        Ok(total)
    }
}
impl<'a> MeshView<'a> {
    fn from_live(mesh: &'a SourceSkinnedMesh) -> Self {
        Self {
            renderer: mesh.renderer(),
            mesh: mesh.mesh(),
            graph: mesh.graph_fingerprint(),
            palette: mesh.bone_palette(),
            raw: mesh.preflight(),
            attributes: AttributeView::from_live(mesh.attributes()),
            influences: InfluenceView::from_live(mesh.influences()),
            submeshes: Submeshes::Live(mesh.sub_meshes()),
            legacy_digest: mesh.legacy_geometry_sha256(),
            payload_digest: mesh.payload_fingerprint(),
        }
    }
}
impl<'a> PairView<'a> {
    pub fn from_live(pair: &'a CharacterSourcePair) -> Result<Self> {
        let rig = pair.rig();
        let geometry = pair.geometry();
        let legacy = geometry.legacy().legacy();
        let character = &legacy.original.character;
        // Check inventory counts before building even bounded borrowed adapters.
        let count = rig.bindings().len();
        if !(1..=2).contains(&count)
            || character.skins.len() != count
            || geometry.meshes().len() != count
            || legacy.root_bones.bindings.len() != count
            || legacy.original.mesh_preflights.len() != count
        {
            return Err("Character live inventories have invalid counts".into());
        }
        let layout = legacy
            .root_bones
            .layout
            .as_ref()
            .ok_or("Missing live layout reference")?;
        let mut skins = [None, None];
        let mut meshes = [None, None];
        for (i, skin) in character.skins.iter().enumerate() {
            let evidence = skin.evidence.as_ref().ok_or("Missing live bind evidence")?;
            skins[i] = Some(LegacySkinView {
                renderer: &skin.renderer,
                mesh: &skin.mesh,
                node: skin.node,
                palette: &skin.bone_palette,
                bind_count: evidence.bind_pose_count,
                binds: &evidence.bind_poses,
            });
            meshes[i] = Some(MeshView::from_live(&geometry.meshes()[i]));
        }
        Ok(Self {
            schemas: [
                legacy.schema,
                legacy.original.schema,
                character.schema,
                legacy.root_bones.schema,
            ],
            sources_unchanged: character.sources_verified_unchanged,
            layout_unchanged: layout.sources_verified_unchanged,
            sources: &character.sources,
            layout_source: &layout.source,
            layout_fingerprint: &layout.fingerprint,
            content_generation: rig.content_generation(),
            graph_generation: rig.graph_generation(),
            payload_generation: geometry.payload_generation(),
            graph_label: geometry.legacy().graph_fingerprint(),
            root_graph_label: &legacy.root_bones.graph_fingerprint,
            nodes: rig.nodes(),
            original_nodes: &character.nodes,
            bindings: rig.bindings(),
            skins,
            preflights: &legacy.original.mesh_preflights,
            roots: &legacy.root_bones.bindings,
            meshes,
        })
    }
}
