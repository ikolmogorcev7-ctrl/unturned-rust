//! Logical numeric/retained memory limits. Counts are charged before Vec clones.
use super::{ImportedPrimitive, ImportedVertexChannels, MAX_PREFAB_VERTICES, MAX_TEXTURE_ID_BYTES};
use std::mem::size_of;
use unity_rs_core::mesh::{Mesh, MeshGeometry};

const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;
const MAX_RETAINED_BYTES: usize = 32 * 1024 * 1024;
// ImportedMaterial name + shader, each independently limited to4096 source bytes.
const MATERIAL_STRING_RESERVE: usize = 8192 + MAX_TEXTURE_ID_BYTES;

#[derive(Default)]
pub(super) struct GeometryBudget {
    vertices: usize,
    primitive_vertices: usize,
    decoded: usize,
    retained: usize,
}
struct Usage {
    vertices: usize,
    submeshes: usize,
    decoded: usize,
    authored_floats: usize,
    has_normals: bool,
    has_derived_tangents: bool,
    indices: usize,
    name_bytes: usize,
}
fn add(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b)
        .ok_or_else(|| "Mesh byte/count budget overflow".into())
}
fn mul(a: usize, b: usize) -> Result<usize, String> {
    a.checked_mul(b)
        .ok_or_else(|| "Mesh byte/count budget overflow".into())
}

impl GeometryBudget {
    pub(super) fn charge_collider(&mut self, mesh: &Mesh) -> Result<(), String> {
        let mut bytes = mul(mesh.vertices.len(), 12)?;
        bytes = add(bytes, mul(mesh.normals.as_ref().map_or(0, Vec::len), 12)?)?;
        bytes = add(bytes, mul(mesh.uv0.as_ref().map_or(0, Vec::len), 8)?)?;
        bytes = add(bytes, mul(mesh.bind_poses.len(), 64)?)?;
        bytes = add(bytes, mul(mesh.bone_name_hashes.len(), 4)?)?;
        bytes = add(
            bytes,
            mul(
                mesh.skin.as_ref().map_or(0, Vec::len),
                size_of::<unity_rs_core::mesh::MeshBoneWeight>(),
            )?,
        )?;
        for sub in &mesh.sub_meshes {
            bytes = add(bytes, mul(sub.indices.len(), 4)?)?;
        }
        if let Some(shapes) = &mesh.blend_shapes {
            bytes = add(
                bytes,
                mul(
                    shapes.vertices.len(),
                    size_of::<unity_rs_core::mesh::MeshBlendShapeVertex>(),
                )?,
            )?;
            bytes = add(
                bytes,
                mul(
                    shapes.frames.len(),
                    size_of::<unity_rs_core::mesh::MeshBlendShapeFrame>(),
                )?,
            )?;
            bytes = add(
                bytes,
                mul(
                    shapes.channels.len(),
                    size_of::<unity_rs_core::mesh::MeshBlendShapeChannel>(),
                )?,
            )?;
            bytes = add(bytes, mul(shapes.full_weights.len(), 4)?)?;
            for channel in &shapes.channels {
                bytes = add(bytes, channel.name.len())?;
            }
        }
        self.charge_decoded(bytes)
    }

    fn charge_decoded(&mut self, bytes: usize) -> Result<(), String> {
        let decoded = add(self.decoded, bytes)?;
        if decoded > MAX_DECODED_BYTES {
            return Err("Prefab cumulative render/collider decoded geometry exceeds64MiB".into());
        }
        self.decoded = decoded;
        Ok(())
    }
    pub(super) fn charge(
        &mut self,
        geometry: &MeshGeometry,
        name_bytes: usize,
    ) -> Result<usize, String> {
        let mesh = &geometry.mesh;
        let channels = &geometry.channels;
        let mut decoded = mul(mesh.vertices.len(), size_of::<[f32; 3]>())?;
        decoded = add(
            decoded,
            mul(
                mesh.normals.as_ref().map_or(0, Vec::len),
                size_of::<[f32; 3]>(),
            )?,
        )?;
        decoded = add(
            decoded,
            mul(mesh.uv0.as_ref().map_or(0, Vec::len), size_of::<[f32; 2]>())?,
        )?;
        let mut authored_floats = 0;
        for attribute in channels
            .tangents
            .iter()
            .chain(channels.colors.iter())
            .chain(channels.uvs.iter().flatten())
        {
            decoded = add(decoded, mul(attribute.values.len(), size_of::<f32>())?)?;
        }
        for attribute in channels
            .tangents
            .iter()
            .chain(channels.colors.iter())
            .chain(channels.uvs[..2].iter().flatten())
        {
            authored_floats = add(authored_floats, attribute.values.len())?;
        }
        let mut indices = 0;
        for sub in &mesh.sub_meshes {
            if sub
                .indices
                .iter()
                .any(|i| *i as usize >= mesh.vertices.len())
                || sub.indices.len() % 3 != 0
            {
                return Err("Invalid source submesh indices".into());
            }
            indices = add(indices, sub.indices.len())?;
            decoded = add(decoded, mul(sub.indices.len(), size_of::<u32>())?)?;
        }
        decoded = add(decoded, mul(mesh.bind_poses.len(), size_of::<[f32; 16]>())?)?;
        decoded = add(decoded, mul(mesh.bone_name_hashes.len(), size_of::<u32>())?)?;
        decoded = add(
            decoded,
            mul(
                mesh.skin.as_ref().map_or(0, Vec::len),
                size_of::<unity_rs_core::mesh::MeshBoneWeight>(),
            )?,
        )?;
        if let Some(shapes) = &mesh.blend_shapes {
            decoded = add(
                decoded,
                mul(
                    shapes.vertices.len(),
                    size_of::<unity_rs_core::mesh::MeshBlendShapeVertex>(),
                )?,
            )?;
            decoded = add(
                decoded,
                mul(
                    shapes.frames.len(),
                    size_of::<unity_rs_core::mesh::MeshBlendShapeFrame>(),
                )?,
            )?;
            decoded = add(
                decoded,
                mul(
                    shapes.channels.len(),
                    size_of::<unity_rs_core::mesh::MeshBlendShapeChannel>(),
                )?,
            )?;
            decoded = add(decoded, mul(shapes.full_weights.len(), size_of::<f32>())?)?;
            for channel in &shapes.channels {
                decoded = add(decoded, channel.name.len())?;
            }
        }
        let derived_tangents = channels.tangents.is_some() && mesh.normals.is_some();
        let retained_authored = add(
            mul(authored_floats, 4)?,
            if derived_tangents {
                mul(mesh.vertices.len(), 16)?
            } else {
                0
            },
        )?;
        self.charge_usage(Usage {
            vertices: mesh.vertices.len(),
            submeshes: mesh.sub_meshes.len(),
            decoded,
            authored_floats,
            has_normals: mesh.normals.is_some(),
            has_derived_tangents: derived_tangents,
            indices,
            name_bytes: add(add(name_bytes, mesh.name.len())?, 1)?,
        })?;
        Ok(retained_authored)
    }

    fn charge_usage(&mut self, usage: Usage) -> Result<(), String> {
        let source_vertices = add(self.vertices, usage.vertices)?;
        let primitive_vertices = add(
            self.primitive_vertices,
            mul(usage.vertices, usage.submeshes)?,
        )?;
        let decoded = add(self.decoded, usage.decoded)?;
        let normal_bytes = if usage.has_normals {
            size_of::<[f32; 3]>()
        } else {
            0
        };
        let legacy_vertex_bytes =
            size_of::<[f32; 3]>() + normal_bytes + size_of::<[f32; 2]>() + size_of::<[f32; 4]>();
        let clone_bytes = mul(mul(usage.vertices, legacy_vertex_bytes)?, usage.submeshes)?;
        let mut retained = add(self.retained, clone_bytes)?;
        retained = add(retained, mul(usage.authored_floats, size_of::<f32>())?)?;
        if usage.has_derived_tangents {
            retained = add(retained, mul(usage.vertices, size_of::<[f32; 4]>())?)?;
        }
        // Arc allocation is shared by all material submeshes; count its headers once.
        retained = add(
            retained,
            size_of::<ImportedVertexChannels>() + 2 * size_of::<usize>(),
        )?;
        retained = add(retained, mul(usage.indices, size_of::<u32>())?)?;
        let primitive_header = add(
            add(size_of::<ImportedPrimitive>(), usage.name_bytes)?,
            MATERIAL_STRING_RESERVE,
        )?;
        retained = add(retained, mul(usage.submeshes, primitive_header)?)?;
        if source_vertices > MAX_PREFAB_VERTICES || primitive_vertices > MAX_PREFAB_VERTICES {
            return Err("Prefab source/material primitive vertex budget exceeded".into());
        }
        if decoded > MAX_DECODED_BYTES {
            return Err("Prefab cumulative decoded geometry exceeds64MiB".into());
        }
        if retained > MAX_RETAINED_BYTES {
            return Err("Prefab retained geometry exceeds32MiB before submesh copies".into());
        }
        *self = Self {
            vertices: source_vertices,
            primitive_vertices,
            decoded,
            retained,
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn usage() -> Usage {
        Usage {
            vertices: 10,
            submeshes: 2,
            decoded: 1000,
            authored_floats: 160,
            has_normals: true,
            has_derived_tangents: true,
            indices: 60,
            name_bytes: 32,
        }
    }
    #[test]
    fn budgets_fail_before_submesh_replication_and_do_not_partially_charge() {
        let mut budget = GeometryBudget::default();
        budget.charge_usage(usage()).unwrap();
        let before = budget.retained;
        let mut large = usage();
        large.submeshes = usize::MAX;
        assert!(budget.charge_usage(large).is_err());
        assert_eq!(budget.retained, before);
        let mut large = usage();
        large.vertices = MAX_PREFAB_VERTICES;
        large.submeshes = 2;
        assert!(budget.charge_usage(large).is_err());
        let mut large = usage();
        large.indices = MAX_RETAINED_BYTES;
        assert!(budget.charge_usage(large).is_err());
        let mut large = usage();
        large.decoded = MAX_DECODED_BYTES;
        assert!(budget.charge_usage(large).is_err());
        let mut large = usage();
        large.authored_floats = usize::MAX;
        assert!(budget.charge_usage(large).is_err());
    }
    #[test]
    fn authored_data_is_charged_once_and_zero_vertex_primitives_still_cost_memory() {
        let mut one = GeometryBudget::default();
        let mut two = GeometryBudget::default();
        let mut a = usage();
        a.submeshes = 1;
        one.charge_usage(a).unwrap();
        two.charge_usage(usage()).unwrap();
        let expected =
            10 * (12 + 12 + 8 + 16) + size_of::<ImportedPrimitive>() + 32 + MATERIAL_STRING_RESERVE;
        assert_eq!(two.retained - one.retained, expected);
        let mut empty = usage();
        empty.vertices = 0;
        empty.submeshes = 5000;
        assert!(GeometryBudget::default().charge_usage(empty).is_err());
    }

    #[test]
    fn colliders_share_cumulative_decoded_budget_with_render_geometry() {
        let mut budget = GeometryBudget::default();
        budget.charge_usage(usage()).unwrap();
        budget.charge_decoded(MAX_DECODED_BYTES - 1000).unwrap();
        assert_eq!(budget.decoded, MAX_DECODED_BYTES);
        assert!(budget.charge_decoded(1).is_err());
        assert_eq!(budget.decoded, MAX_DECODED_BYTES);
        assert!(budget.charge_usage(usage()).is_err());
        assert_eq!(budget.decoded, MAX_DECODED_BYTES);
        assert!(budget.charge_decoded(usize::MAX).is_err());
    }
}
