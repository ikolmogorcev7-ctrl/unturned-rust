//! Offline projection of one immutable live rig/geometry pair into UPOSCHR1.
//!
//! The caller retains the live source separately. Cache admission never grants
//! source authority, runtime selection, an evaluated pose or native readiness.
mod budget;
mod payload;
mod preflight;
mod view;

use super::{ObjectIdentity, SourceBinding};
use crate::cache::character::{
    CacheInput, DeclaredProvenance, ManifestInput, NodeInput, PositionOnlyCharacterCache, Result,
    SkinInput, SubmeshInput,
};
use budget::Ledger;
use view::PairView;

/// Export only a pair admitted by the live source reader. All source joins and
/// both payloads are checked before allocating any target skin numeric array.
pub fn from_live_pair(
    pair: &super::from_audit::CharacterSourcePair,
) -> Result<PositionOnlyCharacterCache> {
    produce(&PairView::from_live(pair)?)
}

fn produce(view: &PairView<'_>) -> Result<PositionOnlyCharacterCache> {
    let plan = preflight::validate(view)?;
    let mut ledger = Ledger::new();
    let mut sources = ledger.vec::<ManifestInput>(plan.source_count)?;
    for source in plan.sources.iter().flatten() {
        sources.push(ManifestInput {
            path: ledger.string(&source.path)?,
            bytes: source.bytes,
            sha256: preflight::digest(&source.sha256)?,
        });
    }
    let mut nodes = ledger.vec::<NodeInput>(view.nodes.len())?;
    for node in view.nodes {
        nodes.push(NodeInput {
            transform: copy_identity(&node.transform, &mut ledger)?,
            owner: copy_identity(&node.owner, &mut ledger)?,
            parent: node.parent.map(narrow).transpose()?,
            translation_bits: node.translation.map(f32::to_bits),
            rotation_bits: node.rotation_xyzw.map(f32::to_bits),
            scale_bits: node.scale.map(f32::to_bits),
        });
    }
    let mut skins = ledger.vec::<SkinInput>(view.bindings.len())?;
    for (binding, mesh_index) in view.bindings.iter().zip(plan.mesh_indices) {
        let mesh = view.meshes[mesh_index]
            .as_ref()
            .ok_or("Missing validated mesh view")?;
        skins.push(copy_skin(binding, mesh, &mut ledger)?);
    }
    PositionOnlyCharacterCache::try_new(CacheInput {
        provenance: DeclaredProvenance {
            rig_content: *view.content_generation,
            graph: *view.graph_generation,
            geometry: preflight::digest(view.payload_generation)?,
        },
        sources,
        nodes,
        skins,
    })
}

fn narrow(value: usize) -> Result<u32> {
    u32::try_from(value).map_err(|_| "Character cache ordinal overflow".into())
}

fn copy_identity(id: &ObjectIdentity, ledger: &mut Ledger) -> Result<ObjectIdentity> {
    Ok(ObjectIdentity {
        serialized_file: ledger.string(&id.serialized_file)?,
        path_id: id.path_id,
        class_id: id.class_id,
        object_bytes: id.object_bytes,
        object_sha256: id.object_sha256,
    })
}

fn copy_skin(
    binding: &SourceBinding,
    mesh: &view::MeshView<'_>,
    ledger: &mut Ledger,
) -> Result<SkinInput> {
    let mut palette_nodes = ledger.vec::<u32>(binding.palette_nodes.len())?;
    let mut bind_rows_bits = ledger.vec::<[u32; 16]>(binding.bind_rows.len())?;
    let mut positions_bits = ledger.vec::<[u32; 3]>(mesh.attributes.positions.len())?;
    let mut weight_bits = ledger.vec::<u32>(mesh.influences.weights.len())?;
    let mut palette_slots = ledger.vec::<u32>(mesh.influences.slots.len())?;
    let mut triangle_indices = ledger.vec::<u32>(mesh.flat_index_count()?)?;
    let mut submeshes = ledger.vec::<SubmeshInput>(mesh.submeshes.len())?;
    // Test instrumentation counts entry into actual target bulk filling; all
    // reservations above are fallible and share the target allocation ledger.
    #[cfg(test)]
    BULK_COPIES.with(|count| count.set(count.get() + 1));
    for &node in &binding.palette_nodes {
        palette_nodes.push(narrow(node)?);
    }
    bind_rows_bits.extend(binding.bind_rows.iter().map(|row| row.map(f32::to_bits)));
    positions_bits.extend(
        mesh.attributes
            .positions
            .iter()
            .map(|p| p.map(f32::to_bits)),
    );
    weight_bits.extend_from_slice(mesh.influences.weights);
    palette_slots.extend_from_slice(mesh.influences.slots);
    for ordinal in 0..mesh.submeshes.len() {
        let sub = mesh.submeshes.get(ordinal);
        let raw = sub.raw;
        submeshes.push(SubmeshInput {
            ordinal: narrow(sub.ordinal)?,
            output_start: narrow(triangle_indices.len())?,
            output_count: narrow(sub.indices.len())?,
            first_byte: raw.first_byte,
            index_count: raw.index_count,
            topology: raw.topology,
            base_vertex: raw.base_vertex,
            first_vertex: raw.first_vertex,
            vertex_count: raw.vertex_count,
        });
        triangle_indices.extend_from_slice(sub.indices);
    }
    Ok(SkinInput {
        renderer: copy_identity(&binding.renderer, ledger)?,
        mesh: copy_identity(&binding.mesh, ledger)?,
        renderer_node: narrow(binding.renderer_node)?,
        root_bone_node: narrow(binding.root_bone_node)?,
        palette_nodes,
        bind_rows_bits,
        positions_bits,
        influence_dimension: u8::try_from(mesh.influences.dimension)
            .map_err(|_| "Character influence dimension overflow")?,
        weight_bits,
        palette_slots,
        source_index_count: u32::try_from(mesh.raw.raw.index_count)
            .map_err(|_| "Character source index count overflow")?,
        triangle_indices,
        submeshes,
    })
}

#[cfg(test)]
thread_local! {
    static BULK_COPIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
