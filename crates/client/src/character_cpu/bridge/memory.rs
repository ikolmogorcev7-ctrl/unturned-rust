use super::{Affine, Influences, NativeMesh, Result, SkinBinding, SkinOutput, SkinReport};
use native_assets::cache::character::{CacheInput, MAX_FILE_BYTES, MAX_OWNED_BYTES};
use serde::Serialize;
use std::{mem::size_of, sync::Arc};

const BRIDGE_LIMIT: usize = 8 * 1024 * 1024;

fn bytes(count: usize, element: usize) -> Result<usize> {
    count
        .checked_mul(element)
        .ok_or_else(|| "Character bridge byte count overflow".into())
}

fn add(left: usize, right: usize) -> Result<usize> {
    left.checked_add(right)
        .ok_or_else(|| "Character bridge size overflow".into())
}

fn limited(total: usize, additional: usize) -> Result<usize> {
    let total = add(total, additional)?;
    if total > BRIDGE_LIMIT {
        return Err("Character bridge cumulative capacity limit exceeded".into());
    }
    Ok(total)
}

#[derive(Default)]
pub(super) struct Budget {
    requested: usize,
    charged: usize,
}

impl Budget {
    // All bridge-owned Vecs use this path exactly once, never growing after fill.
    // A temporary stays charged after drop. Engine buffers have separate owners.
    pub(super) fn reserve<T>(&mut self, count: usize) -> Result<Vec<T>> {
        let requested = bytes(count, size_of::<T>())?;
        limited(self.charged, requested)?;
        let mut result = Vec::new();
        result
            .try_reserve_exact(count)
            .map_err(|_| "Character bridge reservation failed")?;
        self.charged = limited(self.charged, bytes(result.capacity(), size_of::<T>())?)?;
        self.requested = add(self.requested, requested)?;
        Ok(result)
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Memory {
    file_input_limit_bytes: usize,
    cache_retained_capacity_limit_bytes: usize,
    bridge_cumulative_limit_bytes: usize,
    pub(super) bridge_cumulative_requested_bytes: usize,
    pub(super) bridge_cumulative_capacity_bytes: usize,
    prepared_skin_logical_bytes: usize,
    output_and_scratch_logical_bytes: usize,
    temporary_influences_largest_skin_bytes: usize,
    temporary_positions_largest_skin_bytes: usize,
    reflected_triangle_logical_bytes: usize,
    instance_matrices_logical_bytes: usize,
    temporary_sampling_pose_logical_bytes: usize,
    definition_locals_logical_bytes: usize,
    immutable_binding_affines_logical_bytes: usize,
    skeleton_topology_logical_bytes: usize,
    binding_palette_nodes_logical_bytes: usize,
    skeleton_construction_scratch_logical_bytes: usize,
    temporary_parents_logical_bytes: usize,
    temporary_palette_nodes_largest_skin_bytes: usize,
    temporary_binds_largest_skin_bytes: usize,
    selected_frames_stack_bytes: usize,
}

#[derive(Default)]
pub(super) struct Shape {
    nodes: usize,
    skins: usize,
    palettes: usize,
    largest_palette: usize,
    vertices: usize,
    largest_mesh: usize,
    indices: usize,
}

impl Shape {
    pub(super) fn checked(data: &CacheInput) -> Result<Memory> {
        let mut shape = Self {
            nodes: data.nodes.len(),
            skins: data.skins.len(),
            ..Self::default()
        };
        if !(1..=256).contains(&shape.nodes) || !(1..=2).contains(&shape.skins) {
            return Err("Character native node or skin count outside bridge limits".into());
        }
        for skin in &data.skins {
            let vertices = skin.positions_bits.len();
            let indices = skin.triangle_indices.len();
            let palette = skin.palette_nodes.len();
            if !(3..=50_000).contains(&vertices)
                || !(3..=150_000).contains(&indices)
                || !(1..=256).contains(&palette)
                || !(1..=8).contains(&skin.submeshes.len())
                || !matches!(skin.influence_dimension, 2 | 4)
            {
                return Err("Character native mesh counts outside bridge limits".into());
            }
            shape.vertices = add(shape.vertices, vertices)?;
            shape.indices = add(shape.indices, indices)?;
            shape.palettes = add(shape.palettes, palette)?;
            shape.largest_mesh = shape.largest_mesh.max(vertices);
            shape.largest_palette = shape.largest_palette.max(palette);
        }
        if shape.vertices > 100_000 || shape.indices > 300_000 {
            return Err("Character aggregate geometry outside bridge limits".into());
        }
        shape.logical()
    }

    fn logical(&self) -> Result<Memory> {
        let matrix = size_of::<Affine>();
        let pointer = size_of::<usize>();
        let parent = size_of::<Option<usize>>();
        let local = bytes(self.nodes, matrix)?;
        let binds = bytes(self.palettes, matrix)?;
        let indices = bytes(self.indices, size_of::<u32>())?;
        let prepared = bytes(
            self.vertices,
            size_of::<[f32; 3]>() + size_of::<Influences>(),
        )?;
        let parents = bytes(self.nodes, parent)?;
        let palette_nodes = bytes(self.palettes, pointer)?;
        let outer = bytes(
            self.skins,
            size_of::<Arc<SkinBinding>>()
                + size_of::<NativeMesh>()
                + size_of::<SkinOutput>()
                + size_of::<SkinReport>(),
        )?;
        let request = [
            local,
            binds,
            indices,
            prepared,
            parents,
            palette_nodes,
            outer,
        ]
        .into_iter()
        .try_fold(0, limited)?;
        Ok(Memory {
            file_input_limit_bytes: MAX_FILE_BYTES,
            cache_retained_capacity_limit_bytes: MAX_OWNED_BYTES,
            bridge_cumulative_limit_bytes: BRIDGE_LIMIT,
            bridge_cumulative_requested_bytes: request,
            bridge_cumulative_capacity_bytes: 0,
            prepared_skin_logical_bytes: prepared,
            output_and_scratch_logical_bytes: bytes(self.vertices, 2 * size_of::<[f32; 3]>())?,
            temporary_influences_largest_skin_bytes: bytes(
                self.largest_mesh,
                size_of::<Influences>(),
            )?,
            temporary_positions_largest_skin_bytes: bytes(
                self.largest_mesh,
                size_of::<[f32; 3]>(),
            )?,
            reflected_triangle_logical_bytes: indices,
            instance_matrices_logical_bytes: add(
                bytes(add(self.nodes, self.palettes)?, 4 * matrix)?,
                bytes(self.skins, 2 * matrix)?,
            )?,
            temporary_sampling_pose_logical_bytes: 0, // Reuse the pending rig pose.
            definition_locals_logical_bytes: local,
            immutable_binding_affines_logical_bytes: binds,
            skeleton_topology_logical_bytes: bytes(self.nodes, parent + pointer)?,
            binding_palette_nodes_logical_bytes: palette_nodes,
            skeleton_construction_scratch_logical_bytes: bytes(self.nodes, 1 + pointer)?,
            temporary_parents_logical_bytes: parents,
            temporary_palette_nodes_largest_skin_bytes: bytes(self.largest_palette, pointer)?,
            temporary_binds_largest_skin_bytes: bytes(self.largest_palette, matrix)?,
            selected_frames_stack_bytes: size_of::<[usize; 2]>(),
        })
    }
}

impl Memory {
    pub(super) fn extend(&mut self, f: impl FnOnce(&mut Budget) -> Result<()>) -> Result<()> {
        let mut budget = Budget {
            requested: self.bridge_cumulative_requested_bytes,
            charged: self.bridge_cumulative_capacity_bytes,
        };
        f(&mut budget)?;
        self.bridge_cumulative_requested_bytes = budget.requested;
        self.bridge_cumulative_capacity_bytes = budget.charged;
        Ok(())
    }

    pub(super) fn finish(mut self, budget: Budget) -> Result<Self> {
        if self.bridge_cumulative_requested_bytes != budget.requested {
            return Err("Character bridge reservation disagrees with preflight".into());
        }
        self.bridge_cumulative_capacity_bytes = budget.charged;
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_shape_maxima_separate_native_owner_payloads() {
        let shape = Shape {
            nodes: 256,
            skins: 2,
            palettes: 512,
            largest_palette: 256,
            vertices: 100_000,
            largest_mesh: 50_000,
            indices: 300_000,
        };
        let memory = shape.logical().unwrap();
        assert_eq!(memory.instance_matrices_logical_bytes, 196_864);
        assert_eq!(memory.temporary_sampling_pose_logical_bytes, 0);
        assert_eq!(memory.selected_frames_stack_bytes, 2 * size_of::<usize>());
        assert_eq!(memory.prepared_skin_logical_bytes, 3_600_000);
        assert_eq!(memory.output_and_scratch_logical_bytes, 2_400_000);
        assert_eq!(memory.reflected_triangle_logical_bytes, 1_200_000);
        assert_eq!(memory.temporary_influences_largest_skin_bytes, 1_200_000);
        assert_eq!(memory.temporary_positions_largest_skin_bytes, 600_000);
        assert!(memory.bridge_cumulative_requested_bytes < 5 * 1024 * 1024);
    }

    #[test]
    fn charges_capacity_after_temporary_drop_and_rejects_overflow_before_allocation() {
        let mut budget = Budget::default();
        let vector = budget.reserve::<u64>(7).unwrap();
        assert_eq!(budget.charged, vector.capacity() * 8);
        drop(vector);
        assert!(
            budget
                .reserve::<u8>(BRIDGE_LIMIT - budget.charged + 1)
                .is_err()
        );
        assert!(budget.reserve::<u64>(usize::MAX).is_err());
        assert_eq!(limited(BRIDGE_LIMIT, 0).unwrap(), BRIDGE_LIMIT);
        assert!(limited(usize::MAX, 1).is_err());
    }
}
