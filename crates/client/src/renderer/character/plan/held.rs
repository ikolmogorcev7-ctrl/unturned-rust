//! Positions end in one reusable range. Indices and texture coordinates
//! retain a separate immutable range per selectable model. A frame may
//! reference only one of the ranges validated here, never a raw offset.
use super::{CharacterError as Error, CharacterFrame, CharacterPlan, MAX_VERTICES};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::renderer::character) struct Draw {
    pub first_index: u32,
    pub count: u32,
    pub first_position: u32,
    pub first_uv: u32,
}

pub(super) struct Selections {
    draws: Vec<Draw>,
    uv_vertices: usize,
}

impl CharacterPlan {
    /// Each pair describes local vertex and index counts in upload order.
    /// The non-selectable mesh prefix cannot reference the shared tail.
    pub(crate) fn set_held_ranges(&mut self, sizes: &[[usize; 2]]) -> Result<(), Error> {
        if sizes.is_empty() {
            return Ok(());
        }
        if self.held.is_some()
            || sizes.len() > native_assets::cache::MAX_HELD_MODELS
            || self.mesh_count() != 1
        {
            return Err(Error::Budget);
        }
        let mesh = &self.meshes()[0];
        let indices = mesh.indices();
        let mut largest = 0;
        let mut first_index = indices.len();
        for &[vertices, count] in sizes {
            if vertices == 0 || count == 0 || !count.is_multiple_of(3) {
                return Err(Error::IndexCount { mesh: 0 });
            }
            largest = largest.max(vertices);
            first_index = first_index.checked_sub(count).ok_or(Error::Budget)?;
        }
        let base = mesh
            .vertex_count()
            .checked_sub(largest)
            .ok_or(Error::Budget)?;
        if base < 3 || first_index < 3 || self.normal_count > base {
            return Err(Error::Budget);
        }
        let validate = |start: usize, stop: usize, length: usize| {
            if let Some(i) = indices[start..stop]
                .iter()
                .position(|&n| n as usize >= length)
            {
                return Err(Error::IndexRange {
                    mesh: 0,
                    element: start + i,
                });
            }
            Ok(())
        };
        validate(0, first_index, base)?;
        let mut draws = Vec::new();
        draws
            .try_reserve_exact(sizes.len())
            .map_err(|_| Error::Allocation)?;
        let mut uv_vertices = base;
        for &[vertices, count] in sizes {
            let end = first_index + count;
            validate(first_index, end, vertices)?;
            draws.push(Draw {
                first_index: first_index as u32,
                count: count as u32,
                first_position: base as u32,
                first_uv: uv_vertices as u32,
            });
            first_index = end;
            uv_vertices = uv_vertices
                .checked_add(vertices)
                .filter(|n| *n <= MAX_VERTICES)
                .ok_or(Error::Budget)?;
        }
        self.bytes.retained_mesh_metadata_bytes += draws.capacity() * size_of::<Draw>();
        self.held = Some(Selections { draws, uv_vertices });
        Ok(())
    }

    pub(super) fn held_vertex_start(&self) -> usize {
        self.held.as_ref().map_or_else(
            || self.meshes()[0].vertex_count(),
            |s| s.draws[0].first_position as usize,
        )
    }

    pub(in crate::renderer::character) fn has_selections(&self) -> bool {
        self.held.is_some()
    }

    pub(in crate::renderer::character) fn primary_indices(&self, mesh: usize) -> usize {
        self.held.as_ref().map_or_else(
            || self.meshes()[mesh].indices().len(),
            |s| s.draws[0].first_index as usize,
        )
    }

    pub(in crate::renderer::character) fn uv_count(&self) -> usize {
        self.held
            .as_ref()
            .map_or_else(|| self.meshes()[0].vertex_count(), |s| s.uv_vertices)
    }
}

impl CharacterFrame<'_> {
    pub(crate) fn with_held(mut self, slot: Option<usize>) -> Result<Self, Error> {
        self.held = match slot {
            None => None,
            Some(i) => Some(
                *self
                    .handle
                    .plan
                    .held
                    .as_ref()
                    .and_then(|s| s.draws.get(i))
                    .ok_or(Error::IndexCount { mesh: 0 })?,
            ),
        };
        Ok(self)
    }
    pub(in crate::renderer::character) fn held_draw(&self) -> Option<Draw> {
        self.held
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::renderer::{CharacterHandle, CharacterMeshInput};
    use glam::Mat4;
    use native_engine::rig::Affine;
    use std::sync::Arc;

    fn plan(indices: &[u32]) -> CharacterPlan {
        CharacterPlan::new(
            [1; 32],
            &[CharacterMeshInput {
                vertex_count: 7,
                indices,
                tint: [1.; 4],
            }],
        )
        .unwrap()
    }
    #[test]
    fn one_pose_range_keeps_local_indices_and_distinct_uv_offsets() {
        let mut p = plan(&[0, 1, 2, 0, 1, 2, 0, 2, 1, 3, 2, 0]);
        p.set_held_ranges(&[[3, 3], [4, 6]]).unwrap();
        assert_eq!(p.primary_indices(0), 3);
        assert_eq!(p.uv_count(), 10);
        assert!(p.set_held_ranges(&[[4, 6]]).is_err());
        let h = CharacterHandle::installed(Arc::new(p));
        let positions: &[&[[f32; 3]]] = &[&[[0.; 3]; 7]];
        let worlds = [Affine::from_trs([0.; 3], [0., 0., 0., 1.], [1.; 3]).unwrap()];
        let frame = || h.frame(1, positions, &worlds).unwrap();
        assert_eq!(frame().held_draw(), None);
        assert!(frame().with_held(Some(2)).is_err());
        assert!(frame().with_viewmodel(Mat4::IDENTITY, 6).is_err());
        for (i, start, count, uv) in [(0, 3, 3, 3), (1, 6, 6, 6), (0, 3, 3, 3)] {
            let selected = frame()
                .with_viewmodel(Mat4::IDENTITY, 3)
                .unwrap()
                .with_held(Some(i))
                .unwrap();
            assert_eq!(
                selected.held_draw(),
                Some(Draw {
                    first_index: start,
                    count,
                    first_position: 3,
                    first_uv: uv
                })
            );
            assert_eq!(selected.with_held(None).unwrap().held_draw(), None);
        }
    }

    #[test]
    fn normal_prefix_cannot_overwrite_the_held_range_in_either_order() {
        let make = || {
            CharacterPlan::new_lit_surface(
                [1; 32],
                &[CharacterMeshInput {
                    vertex_count: 7,
                    indices: &[0, 1, 2, 0, 1, 2, 0, 2, 3],
                    tint: [1.; 4],
                }],
            )
            .unwrap()
        };
        let mut p = make();
        p.set_normal_count(4).unwrap();
        assert!(p.set_held_ranges(&[[4, 6]]).is_err());
        assert!(!p.has_selections());
        p.set_normal_count(3).unwrap();
        p.set_held_ranges(&[[4, 6]]).unwrap();

        let mut p = make();
        p.set_held_ranges(&[[4, 6]]).unwrap();
        assert!(p.set_normal_count(4).is_err());
        p.set_normal_count(3).unwrap();
    }

    #[test]
    fn reject_cross_range_indices_and_unbounded_or_partial_tails() {
        for (bad, i) in [
            ([0, 1, 3, 0, 1, 2, 0, 2, 3], 2),
            ([0, 1, 2, 0, 1, 3, 0, 2, 3], 5),
            ([0, 1, 2, 0, 1, 2, 4, 2, 3], 6),
        ] {
            let mut p = plan(&bad);
            assert_eq!(
                p.set_held_ranges(&[[3, 3], [4, 3]]),
                Err(Error::IndexRange {
                    mesh: 0,
                    element: i
                })
            );
            assert!(!p.has_selections());
        }
        for size in [
            [0, 3],
            [4, 0],
            [4, 4],
            [4, 9],
            [5, 3],
            [usize::MAX, 3],
            [4, usize::MAX],
        ] {
            let mut p = plan(&[0, 1, 2, 0, 1, 2, 0, 1, 2]);
            assert!(p.set_held_ranges(&[size]).is_err());
            assert_eq!(p.primary_indices(0), 9);
            assert_eq!(p.uv_count(), 7);
        }
    }
}
